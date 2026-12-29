//! Automatic analysis of new items.
//!
//! The frontend calls `auto_analyze` whenever items may have been added (Apple
//! Photos sync, phone import, folder sync, album index, startup). Thumbnails
//! run on their own fast worker with bounded parallelism so new imports paint
//! right away without waiting behind AI models or face clustering. Heavy
//! per-item analysis (image-search embeddings, the photo face + pet scan with
//! clustering, and the video scan) runs on a separate debounced worker.
//!
//! Each step tracks only items it actually attempted and still failed, so items
//! synced mid-run (e.g. during a multi-photo iPhone upload while face
//! clustering is running) are never mistaken for stuck items and are always
//! picked up on the follow-up pass.
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

use crate::t_raw_display::RawDisplayOptions;
use crate::{t_ai, t_cmds, t_config, t_face, t_photos_source, t_sqlite, t_startup, t_utils, t_video_scan};

#[derive(Clone, Copy)]
struct ThumbOptions {
    thumbnail_size: u32,
    raw_display_options: RawDisplayOptions,
}

#[derive(Clone, Copy)]
struct AnalysisOptions {
    faces: bool,
    cluster_epsilon: Option<f32>,
}

struct Pending<T> {
    options: T,
    first_requested: Instant,
    ready_at: Instant,
}

static THUMB_PENDING: Mutex<Option<Pending<ThumbOptions>>> = Mutex::new(None);
static THUMB_RUNNING: AtomicBool = AtomicBool::new(false);
static ANALYSIS_PENDING: Mutex<Option<Pending<AnalysisOptions>>> = Mutex::new(None);
static ANALYSIS_RUNNING: AtomicBool = AtomicBool::new(false);

/// Per step, the items still unprocessed after an attempt that included them
/// (they failed, e.g. an iCloud original that wouldn't download). A step skips
/// these until a library switch or restart so stuck items don't slow down new
/// imports or make every sync re-cluster all faces.
static LEFT_OVER: Mutex<(String, [Vec<i64>; 4])> =
    Mutex::new((String::new(), [Vec::new(), Vec::new(), Vec::new(), Vec::new()]));
const THUMBNAILS: usize = 0;
const EMBEDDINGS: usize = 1;
const FACES: usize = 2;
const VIDEOS: usize = 3;

const THUMB_SETTLE: Duration = Duration::from_millis(300);
const THUMB_MAX_SETTLE: Duration = Duration::from_secs(1);
const THUMB_WORKERS: usize = 4;
/// Lets a burst of additions (e.g. several photos sent from the phone) settle
/// before running embeddings and full-library face clustering.
const ANALYSIS_SETTLE: Duration = Duration::from_secs(2);
const ANALYSIS_MAX_SETTLE: Duration = Duration::from_secs(10);

const EMBED_PENDING_SQL: &str =
    "SELECT a.id, f.album_id FROM afiles a
     JOIN afolders f ON f.id = a.folder_id
     JOIN albums al ON al.id = f.album_id
     WHERE a.file_type IN (1, 3) AND a.embeds IS NULL
       AND (COALESCE(al.scan_flags, 3) & 1) != 0
     ORDER BY a.id DESC";
// Mirrors Face::get_image_files_for_faces without a rescan.
const FACE_PENDING_SQL: &str =
    "SELECT a.id FROM afiles a
     JOIN afolders f ON f.id = a.folder_id
     JOIN albums al ON al.id = f.album_id
     WHERE a.file_type = 1 AND (a.has_faces IS NULL OR a.has_faces = 0)
       AND (COALESCE(al.scan_flags, 3) & 2) != 0
       AND a.width IS NOT NULL AND a.height IS NOT NULL";

fn current_library() -> String {
    t_config::current_library_id().unwrap_or_default()
}

fn ensure_library<'a>(guard: &'a mut (String, [Vec<i64>; 4])) -> &'a mut [Vec<i64>; 4] {
    let library = current_library();
    if guard.0 != library {
        guard.0 = library;
        guard.1 = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    }
    &mut guard.1
}

/// Returns the IDs in `pending` that the step hasn't already tried and left
/// behind in the active library.
fn filter_new(step: usize, pending: &[i64]) -> Vec<i64> {
    let mut guard = LEFT_OVER.lock().unwrap();
    let left: HashSet<i64> = ensure_library(&mut guard)[step].iter().copied().collect();
    pending.iter().copied().filter(|id| !left.contains(id)).collect()
}

/// Updates `LEFT_OVER[step]` after a completed (non-cancelled) run that tried
/// `attempted`. Keeps previously left-over items that are still pending plus
/// items from `attempted` that are still pending; items that arrived during the
/// run (in `still_pending` but neither previously left-over nor in `attempted`)
/// are NOT recorded as left-over.
///
/// Returns `true` when `still_pending` contains at least one newly arrived item
/// that still needs another pass.
fn update_left_over(step: usize, attempted: &[i64], still_pending: &[i64]) -> bool {
    let mut guard = LEFT_OVER.lock().unwrap();
    let steps = ensure_library(&mut guard);
    let (next_left, has_new_arrivals) = compute_left_over(&steps[step], attempted, still_pending);
    steps[step] = next_left;
    has_new_arrivals
}

fn compute_left_over(prev_left: &[i64], attempted: &[i64], still_pending: &[i64]) -> (Vec<i64>, bool) {
    let mut tried: HashSet<i64> = prev_left.iter().copied().collect();
    tried.extend(attempted.iter().copied());
    let mut next_left = Vec::new();
    let mut has_new_arrivals = false;
    for &id in still_pending {
        if tried.contains(&id) {
            next_left.push(id);
        } else {
            has_new_arrivals = true;
        }
    }
    (next_left, has_new_arrivals)
}

fn next_deadline(now: Instant, first: Instant, settle: Duration, max_settle: Duration) -> Instant {
    (now + settle).min(first + max_settle)
}

fn queue_pending<T: Copy>(
    slot: &Mutex<Option<Pending<T>>>,
    options: T,
    settle: Duration,
    max_settle: Duration,
) {
    let now = Instant::now();
    let mut guard = slot.lock().unwrap();
    let first = guard.as_ref().map(|p| p.first_requested).unwrap_or(now);
    let ready_at = next_deadline(now, first, settle, max_settle);
    *guard = Some(Pending {
        options,
        first_requested: first,
        ready_at,
    });
}

fn requeue_if_idle<T: Copy>(slot: &Mutex<Option<Pending<T>>>, options: T, settle: Duration) {
    let mut guard = slot.lock().unwrap();
    if guard.is_none() {
        let now = Instant::now();
        *guard = Some(Pending {
            options,
            first_requested: now,
            ready_at: now + settle,
        });
    }
}

fn take_ready_or_stop<T: Copy>(
    slot: &Mutex<Option<Pending<T>>>,
    running: &AtomicBool,
) -> Option<T> {
    loop {
        let sleep_for = {
            let mut guard = slot.lock().unwrap();
            match guard.as_ref() {
                None => {
                    running.store(false, Ordering::SeqCst);
                    return None;
                }
                Some(pending) => {
                    let now = Instant::now();
                    if now >= pending.ready_at {
                        return guard.take().map(|p| p.options);
                    }
                    pending.ready_at - now
                }
            }
        };
        std::thread::sleep(sleep_for);
    }
}

/// `faces` mirrors the face-recognition setting; `cluster_epsilon` is the
/// threshold the People view would pass to a manual scan.
#[tauri::command]
pub fn auto_analyze(
    app: AppHandle,
    faces: bool,
    cluster_epsilon: Option<f32>,
    thumbnail_size: Option<u32>,
    raw_display_options: Option<RawDisplayOptions>,
) {
    let thumb_options = ThumbOptions {
        thumbnail_size: thumbnail_size.unwrap_or(512).clamp(64, 2048),
        raw_display_options: raw_display_options.unwrap_or_default(),
    };
    let analysis_options = AnalysisOptions { faces, cluster_epsilon };

    queue_pending(&THUMB_PENDING, thumb_options, THUMB_SETTLE, THUMB_MAX_SETTLE);
    if !THUMB_RUNNING.swap(true, Ordering::SeqCst) {
        let app_for_thumbs = app.clone();
        std::thread::spawn(move || {
            while let Some(options) = take_ready_or_stop(&THUMB_PENDING, &THUMB_RUNNING) {
                match generate_thumbnails(&app_for_thumbs, options) {
                    Ok(true) => requeue_if_idle(&THUMB_PENDING, options, THUMB_SETTLE),
                    Ok(false) => {}
                    Err(error) => eprintln!("Auto analysis: thumbnails: {error}"),
                }
            }
        });
    }

    queue_pending(&ANALYSIS_PENDING, analysis_options, ANALYSIS_SETTLE, ANALYSIS_MAX_SETTLE);
    if !ANALYSIS_RUNNING.swap(true, Ordering::SeqCst) {
        std::thread::spawn(move || {
            while let Some(options) = take_ready_or_stop(&ANALYSIS_PENDING, &ANALYSIS_RUNNING) {
                if run_analysis(&app, options) {
                    requeue_if_idle(&ANALYSIS_PENDING, options, ANALYSIS_SETTLE);
                }
            }
        });
    }
}

fn run_analysis(app: &AppHandle, options: AnalysisOptions) -> bool {
    let mut saw_new_arrivals = false;
    match embed_pending(app) {
        Ok(more) => saw_new_arrivals |= more,
        Err(error) => eprintln!("Auto analysis: embeddings: {error}"),
    }
    if options.faces {
        match scan_faces(app, options.cluster_epsilon) {
            Ok(more) => saw_new_arrivals |= more,
            Err(error) => eprintln!("Auto analysis: faces: {error}"),
        }
    }
    match scan_videos(app) {
        Ok(more) => saw_new_arrivals |= more,
        Err(error) => eprintln!("Auto analysis: videos: {error}"),
    }
    saw_new_arrivals
}

struct PendingThumb {
    file_id: i64,
    path: String,
    file_type: i64,
    orientation: i32,
    album_id: i64,
    duration: Option<u64>,
    prev_error: i64,
}

fn pending_thumbs() -> Result<Vec<PendingThumb>, String> {
    let conn = t_sqlite::open_conn()?;
    Ok(pending_thumbs_on(&conn)?
        .into_iter()
        .filter(|item| {
            t_utils::album_accessible(item.album_id)
                && (t_photos_source::is_photos_path(&item.path)
                    || (!t_utils::is_cloud_only_path(&item.path) && t_utils::content_readable(&item.path)))
        })
        .collect())
}

fn pending_thumbs_on(conn: &rusqlite::Connection) -> Result<Vec<PendingThumb>, String> {
    const SQL: &str = "SELECT a.id, f.path || '/' || a.name, COALESCE(a.file_type, 0),
                              COALESCE(a.e_orientation, 1), f.album_id, a.duration,
                              COALESCE(t.error_code, 0)
                       FROM afiles a
                       JOIN afolders f ON f.id = a.folder_id
                       LEFT JOIN athumbs t ON t.file_id = a.id
                       WHERE (t.file_id IS NULL OR t.error_code != 0)
                         AND a.file_type IN (1, 2, 3)
                         AND NOT EXISTS (SELECT 1 FROM afiles s WHERE s.live_photo_video_id = a.id)
                       ORDER BY a.id DESC";
    let mut stmt = conn.prepare(SQL).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(PendingThumb {
                file_id: row.get(0)?,
                path: row.get(1)?,
                file_type: row.get(2)?,
                orientation: row.get(3)?,
                album_id: row.get(4)?,
                duration: row.get::<_, Option<i64>>(5)?.and_then(|d| u64::try_from(d).ok()),
                prev_error: row.get(6)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

/// Generates missing (or previously failed) thumbnails concurrently so newly
/// imported items paint quickly and downstream embeddings can reuse the cached
/// thumbnail. Returns `true` if new items arrived while this batch ran.
fn generate_thumbnails(app: &AppHandle, options: ThumbOptions) -> Result<bool, String> {
    let batch = t_utils::AnalysisBatch::start();
    let all_items = pending_thumbs()?;
    let all_ids: Vec<i64> = all_items.iter().map(|item| item.file_id).collect();
    let new_ids: HashSet<i64> = filter_new(THUMBNAILS, &all_ids).into_iter().collect();
    if new_ids.is_empty() {
        return Ok(false);
    }
    let items: Vec<PendingThumb> = all_items
        .into_iter()
        .filter(|item| new_ids.contains(&item.file_id))
        .collect();
    let attempted: Vec<i64> = items.iter().map(|item| item.file_id).collect();
    let library_id = current_library();
    let next_index = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    let workers = THUMB_WORKERS.min(items.len()).max(1);

    std::thread::scope(|scope| {
        for _ in 0..workers {
            let batch = &batch;
            let items = &items;
            let library_id = &library_id;
            let next_index = &next_index;
            let failed = &failed;
            scope.spawn(move || loop {
                let idx = next_index.fetch_add(1, Ordering::Relaxed);
                let Some(item) = items.get(idx) else { break };
                if batch.cancelled(item.album_id) { continue; }
                let had_error = item.prev_error != 0;
                let result = t_cmds::with_current_library(library_id, || {
                    t_sqlite::AThumb::get_or_create_thumb(
                        item.file_id,
                        &item.path,
                        item.file_type,
                        item.orientation,
                        options.thumbnail_size,
                        options.raw_display_options,
                        had_error,
                        item.duration,
                        None,
                        false,
                    )
                });
                match result {
                    Ok(Some(thumb)) if thumb.error_code == 0 => {
                        if item.album_id > 0 {
                            let _ = app.emit(
                                "thumbnail_ready",
                                serde_json::json!({
                                    "library_id": library_id,
                                    "album_id": item.album_id,
                                    "file_ids": [item.file_id],
                                    "invalidate": had_error,
                                    "metadata_changed": false,
                                }),
                            );
                        }
                    }
                    _ => {
                        failed.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
        }
    });

    let failed = failed.load(Ordering::Relaxed);
    if failed > 0 {
        eprintln!("Auto analysis: {failed} of {} thumbnails failed", items.len());
    }
    if current_library() != library_id {
        return Ok(false);
    }
    if failed < items.len() {
        let _ = app.emit("duplicate-inputs-ready", library_id);
    }
    let remaining: Vec<i64> = pending_thumbs()?.into_iter().map(|item| item.file_id).collect();
    Ok(update_left_over(THUMBNAILS, &attempted, &remaining))
}

fn pending_ids(sql: &str) -> Result<Vec<i64>, String> {
    let conn = t_sqlite::open_conn()?;
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let ids = stmt
        .query_map([], |row| row.get(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<i64>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(ids)
}

/// Image-search / smart-tag embeddings for images that don't have one.
fn embed_pending(app: &AppHandle) -> Result<bool, String> {
    let batch = t_utils::AnalysisBatch::start();
    let pending = {
        let conn = t_sqlite::open_conn()?;
        let mut stmt = conn.prepare(EMBED_PENDING_SQL).map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
    };
    let ids = filter_new(EMBEDDINGS, &pending.iter().map(|row| row.0).collect::<Vec<_>>());
    if ids.is_empty() {
        return Ok(false);
    }
    let library_id = current_library();
    t_startup::ensure_ai(app, None)?;
    let state = app.state::<t_ai::AiState>();
    let mut failed = 0;
    let selected: HashSet<_> = ids.iter().copied().collect();
    for (id, album_id) in pending {
        if !selected.contains(&id) || batch.cancelled(album_id) { continue; }
        if current_library() != library_id {
            return Ok(false);
        }
        if t_sqlite::AFile::generate_embedding(&state, id).is_err() {
            failed += 1;
        }
    }
    if failed > 0 {
        eprintln!("Auto analysis: {failed} of {} embeddings failed", ids.len());
    }
    if current_library() != library_id {
        return Ok(false);
    }
    if failed < ids.len() {
        let _ = app.emit("duplicate-inputs-ready", library_id);
    }
    Ok(update_left_over(EMBEDDINGS, &ids, &pending_ids(EMBED_PENDING_SQL)?))
}

/// Same incremental scan as People → Index faces (faces and pets, then clustering).
fn scan_faces(app: &AppHandle, cluster_epsilon: Option<f32>) -> Result<bool, String> {
    let status = app.state::<t_face::FaceIndexingStatus>().inner().clone();
    // If a manual face scan is already running, wait for it before checking what's left.
    while status.0.lock().map(|running| *running).unwrap_or(false) {
        std::thread::sleep(Duration::from_secs(1));
    }
    let attempted = pending_ids(FACE_PENDING_SQL)?;
    if filter_new(FACES, &attempted).is_empty() {
        return Ok(false);
    }
    let library_id = current_library();
    // A download failure must not mark unprocessed photos as failed scan attempts.
    tauri::async_runtime::block_on(crate::t_core_models::ensure_faces(app))?;
    if current_library() != library_id { return Ok(false); }
    let cancel_token = app.state::<t_face::FaceIndexCancellation>().inner().clone();
    t_face::run_face_indexing(
        app.clone(),
        app.state::<t_face::FaceState>().inner().clone(),
        cancel_token.clone(),
        status.clone(),
        app.state::<t_face::FaceIndexProgressState>().inner().clone(),
        cluster_epsilon,
        false,
    )?;
    // Wait so the video scan (which matches against named people) runs after clustering.
    while status.0.lock().map(|running| *running).unwrap_or(false) {
        std::thread::sleep(Duration::from_secs(1));
    }
    let _ = app.emit("persons-changed", serde_json::json!({ "source": "auto-analyze" }));
    if cancel_token.0.lock().map(|cancelled| *cancelled).unwrap_or(false) || current_library() != library_id {
        return Ok(false);
    }
    Ok(update_left_over(FACES, &attempted, &pending_ids(FACE_PENDING_SQL)?))
}

fn scan_videos(app: &AppHandle) -> Result<bool, String> {
    let state = app.state::<t_video_scan::VideoScanState>().inner().clone();
    while t_video_scan::status(&state).0 {
        std::thread::sleep(Duration::from_secs(1));
    }
    let attempted = t_video_scan::pending_ids()?;
    if filter_new(VIDEOS, &attempted).is_empty() {
        return Ok(false);
    }
    let library_id = current_library();
    t_startup::ensure_ai(app, None)?;
    tauri::async_runtime::block_on(crate::t_core_models::ensure_faces(app))?;
    if current_library() != library_id { return Ok(false); }
    t_video_scan::start(app.clone(), state.clone())?;
    while t_video_scan::status(&state).0 {
        std::thread::sleep(Duration::from_secs(1));
    }
    let _ = app.emit("persons-changed", serde_json::json!({ "source": "auto-analyze" }));
    if t_video_scan::was_cancelled(&state) || current_library() != library_id {
        return Ok(false);
    }
    Ok(update_left_over(VIDEOS, &attempted, &t_video_scan::pending_ids()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reruns_a_step_only_for_items_it_has_not_tried() {
        update_left_over(VIDEOS, &[1, 2], &[1, 2]);
        assert!(filter_new(VIDEOS, &[]).is_empty());
        assert!(filter_new(VIDEOS, &[2, 1]).is_empty());
        assert_eq!(filter_new(VIDEOS, &[1, 3]), vec![3]);
        assert_eq!(filter_new(FACES, &[5]), vec![5]);
        update_left_over(THUMBNAILS, &[10], &[10]);
        assert!(filter_new(THUMBNAILS, &[10]).is_empty());
        assert_eq!(filter_new(THUMBNAILS, &[10, 11]), vec![11]);
    }

    #[test]
    fn items_arriving_mid_scan_are_not_marked_as_left_over() {
        // Batch 1 tries items 1..=5; item 2 fails, and items 6..=40 arrive while the
        // scan is running. Only item 2 should be remembered as stuck, and all 35 new
        // arrivals must trigger a follow-up pass.
        let attempted: Vec<i64> = (1..=5).collect();
        let mut still_pending: Vec<i64> = vec![2];
        still_pending.extend(6..=40);

        let (left_over, has_new_arrivals) = compute_left_over(&[], &attempted, &still_pending);
        assert_eq!(left_over, vec![2]);
        assert!(has_new_arrivals);

        // On pass 2, previously stuck item 2 stays remembered, while items 6..=40 are
        // processed and nothing new arrives.
        let (left_over_after, has_more) = compute_left_over(&left_over, &(6..=40).collect::<Vec<_>>(), &[2]);
        assert_eq!(left_over_after, vec![2]);
        assert!(!has_more);

        // Once item 2 is resolved or deleted, it is pruned from left_over.
        let (cleared, has_more) = compute_left_over(&left_over_after, &[], &[]);
        assert!(cleared.is_empty());
        assert!(!has_more);
    }

    #[test]
    fn settle_deadline_debounces_up_to_cap() {
        let start = Instant::now();
        let d1 = next_deadline(start, start, Duration::from_secs(2), Duration::from_secs(10));
        assert_eq!(d1, start + Duration::from_secs(2));
        let d2 = next_deadline(
            start + Duration::from_secs(1),
            start,
            Duration::from_secs(2),
            Duration::from_secs(10),
        );
        assert_eq!(d2, start + Duration::from_secs(3));
        let d_capped = next_deadline(
            start + Duration::from_secs(9),
            start,
            Duration::from_secs(2),
            Duration::from_secs(10),
        );
        assert_eq!(d_capped, start + Duration::from_secs(10));
    }

    #[test]
    fn pending_thumbs_selects_missing_and_failed_but_skips_valid_and_live_motion() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE afolders(id INTEGER PRIMARY KEY, album_id INTEGER, path TEXT);
             CREATE TABLE afiles(id INTEGER PRIMARY KEY, folder_id INTEGER, name TEXT, file_type INTEGER,
                 e_orientation INTEGER, duration INTEGER, live_photo_video_id INTEGER);
             CREATE TABLE athumbs(file_id INTEGER PRIMARY KEY, error_code INTEGER);
             INSERT INTO afolders VALUES (1, 7, '/.lap-apple-photos/library/2026/2026-12');
             INSERT INTO afiles VALUES (1, 1, 'ok.HEIC', 1, 1, NULL, NULL);
             INSERT INTO athumbs VALUES (1, 0);
             INSERT INTO afiles VALUES (2, 1, 'missing.HEIC', 1, 1, NULL, 3);
             INSERT INTO afiles VALUES (3, 1, 'missing.MOV', 2, 1, 3, NULL);
             INSERT INTO afiles VALUES (4, 1, 'failed.HEIC', 1, 1, NULL, NULL);
             INSERT INTO athumbs VALUES (4, 1);
             INSERT INTO afiles VALUES (5, 1, 'clip.MOV', 2, 1, 12, NULL);",
        )
        .unwrap();
        let pending = pending_thumbs_on(&conn).unwrap();
        let summary: Vec<(i64, i64)> = pending.iter().map(|item| (item.file_id, item.prev_error)).collect();
        assert_eq!(summary, vec![(5, 0), (4, 1), (2, 0)]);
    }

    #[test]
    fn pending_analysis_queries_respect_album_scan_flags() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE albums(id INTEGER PRIMARY KEY, scan_flags INTEGER);
             INSERT INTO albums VALUES (1, 3), (2, 1), (3, 2), (4, 0);
             CREATE TABLE afolders(id INTEGER PRIMARY KEY, album_id INTEGER, path TEXT);
             INSERT INTO afolders VALUES (10, 1, '/all'), (20, 2, '/ai-only'), (30, 3, '/faces-only'), (40, 4, '/none');
             CREATE TABLE afiles(id INTEGER PRIMARY KEY, folder_id INTEGER, file_type INTEGER, embeds BLOB, has_faces INTEGER, width INTEGER, height INTEGER);
             INSERT INTO afiles VALUES
                (1, 10, 1, NULL, 0, 1000, 1000),
                (2, 20, 1, NULL, 0, 1000, 1000),
                (3, 30, 1, NULL, 0, 1000, 1000),
                (4, 40, 1, NULL, 0, 1000, 1000);",
        )
        .unwrap();
        let query_ids = |sql: &str| -> Vec<i64> {
            let mut stmt = conn.prepare(sql).unwrap();
            stmt.query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        assert_eq!(query_ids(EMBED_PENDING_SQL), vec![2, 1]);
        assert_eq!(query_ids(FACE_PENDING_SQL), vec![1, 3]);
    }
}
