//! Automatic analysis of new items.
//!
//! The frontend calls `auto_analyze` whenever items may have been added (Apple
//! Photos sync, phone import, folder sync, album index, startup). After a short
//! settle delay this runs, in order, every per-item pipeline on whatever hasn't
//! had it yet: thumbnails, image-search embeddings, the photo face + pet scan
//! (which re-clusters), and the video scan. Each step is incremental, so a
//! request with nothing new is cheap.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

use crate::t_raw_display::RawDisplayOptions;
use crate::{t_ai, t_config, t_face, t_photos_source, t_sqlite, t_startup, t_utils, t_video_scan};

#[derive(Clone, Copy)]
struct Options {
    faces: bool,
    cluster_epsilon: Option<f32>,
    thumbnail_size: u32,
    raw_display_options: RawDisplayOptions,
}

static PENDING: Mutex<Option<Options>> = Mutex::new(None);
/// Per step, the items still unprocessed after its last run (they failed, e.g. an
/// iCloud original that wouldn't download). A step only reruns when something new
/// appears, so stuck items don't make every sync re-cluster all faces.
static LEFT_OVER: Mutex<(String, [Vec<i64>; 4])> =
    Mutex::new((String::new(), [Vec::new(), Vec::new(), Vec::new(), Vec::new()]));
const THUMBNAILS: usize = 0;
const EMBEDDINGS: usize = 1;
const FACES: usize = 2;
const VIDEOS: usize = 3;

fn current_library() -> String {
    t_config::current_library_id().unwrap_or_default()
}

/// True when `pending` has an item the step hasn't already tried in the active library.
fn has_new(step: usize, pending: &[i64]) -> bool {
    let mut guard = LEFT_OVER.lock().unwrap();
    let library = current_library();
    if guard.0 != library {
        guard.0 = library;
        guard.1 = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    }
    let left = &guard.1[step];
    pending.iter().any(|id| !left.contains(id))
}

fn remember_left_over(step: usize, pending: Vec<i64>) {
    let mut guard = LEFT_OVER.lock().unwrap();
    let library = current_library();
    if guard.0 != library {
        guard.0 = library;
        guard.1 = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    }
    guard.1[step] = pending;
}
static RUNNING: AtomicBool = AtomicBool::new(false);
/// Lets a burst of additions (e.g. several photos sent from the phone) land first.
const SETTLE: Duration = Duration::from_secs(2);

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
    let thumbnail_size = thumbnail_size.unwrap_or(512).clamp(64, 2048);
    let raw_display_options = raw_display_options.unwrap_or_default();
    *PENDING.lock().unwrap() = Some(Options {
        faces,
        cluster_epsilon,
        thumbnail_size,
        raw_display_options,
    });
    if RUNNING.swap(true, Ordering::SeqCst) {
        return; // the running worker picks the request up on its next pass
    }
    std::thread::spawn(move || loop {
        std::thread::sleep(SETTLE);
        let next = PENDING.lock().unwrap().take();
        let Some(options) = next else {
            RUNNING.store(false, Ordering::SeqCst);
            // A request can arrive between take() and store(false); keep it.
            if PENDING.lock().unwrap().is_some() && !RUNNING.swap(true, Ordering::SeqCst) {
                continue;
            }
            break;
        };
        run(&app, options);
    });
}

fn run(app: &AppHandle, options: Options) {
    if let Err(error) = generate_thumbnails(app, options) {
        eprintln!("Auto analysis: thumbnails: {error}");
    }
    if let Err(error) = embed_pending(app) {
        eprintln!("Auto analysis: embeddings: {error}");
    }
    if options.faces {
        if let Err(error) = scan_faces(app, options.cluster_epsilon) {
            eprintln!("Auto analysis: faces: {error}");
        }
    }
    if let Err(error) = scan_videos(app) {
        eprintln!("Auto analysis: videos: {error}");
    }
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

/// Generates missing (or previously failed) thumbnails so newly imported items
/// paint immediately and downstream embeddings can reuse the cached thumbnail.
fn generate_thumbnails(app: &AppHandle, options: Options) -> Result<(), String> {
    let items = pending_thumbs()?;
    let ids: Vec<i64> = items.iter().map(|item| item.file_id).collect();
    if !has_new(THUMBNAILS, &ids) {
        return Ok(());
    }
    let library_id = current_library();
    let mut failed = 0usize;
    for item in &items {
        let had_error = item.prev_error != 0;
        let result = t_sqlite::AThumb::get_or_create_thumb(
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
        );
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
            _ => failed += 1,
        }
    }
    if failed > 0 {
        eprintln!("Auto analysis: {failed} of {} thumbnails failed", items.len());
    }
    let remaining: Vec<i64> = pending_thumbs()?.into_iter().map(|item| item.file_id).collect();
    remember_left_over(THUMBNAILS, remaining);
    Ok(())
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
fn embed_pending(app: &AppHandle) -> Result<(), String> {
    const SQL: &str = "SELECT id FROM afiles WHERE file_type IN (1, 3) AND embeds IS NULL ORDER BY id DESC";
    let ids = pending_ids(SQL)?;
    if !has_new(EMBEDDINGS, &ids) {
        return Ok(());
    }
    t_startup::ensure_ai(app, None)?;
    let state = app.state::<t_ai::AiState>();
    let mut failed = 0;
    for id in &ids {
        if t_sqlite::AFile::generate_embedding(&state, *id).is_err() {
            failed += 1;
        }
    }
    if failed > 0 {
        eprintln!("Auto analysis: {failed} of {} embeddings failed", ids.len());
    }
    remember_left_over(EMBEDDINGS, pending_ids(SQL)?);
    Ok(())
}

/// Same incremental scan as People → Index faces (faces and pets, then clustering).
fn scan_faces(app: &AppHandle, cluster_epsilon: Option<f32>) -> Result<(), String> {
    // Mirrors Face::get_image_files_for_faces without a rescan.
    const SQL: &str = "SELECT id FROM afiles WHERE file_type = 1 AND (has_faces IS NULL OR has_faces = 0)
                         AND width IS NOT NULL AND height IS NOT NULL";
    if !has_new(FACES, &pending_ids(SQL)?) {
        return Ok(());
    }
    let status = app.state::<t_face::FaceIndexingStatus>().inner().clone();
    t_face::run_face_indexing(
        app.clone(),
        app.state::<t_face::FaceState>().inner().clone(),
        app.state::<t_face::FaceIndexCancellation>().inner().clone(),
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
    remember_left_over(FACES, pending_ids(SQL)?);
    Ok(())
}

fn scan_videos(app: &AppHandle) -> Result<(), String> {
    let pending = t_video_scan::pending_ids()?;
    if !has_new(VIDEOS, &pending) {
        return Ok(());
    }
    let state = app.state::<t_video_scan::VideoScanState>().inner().clone();
    t_video_scan::start(app.clone(), state.clone())?;
    while t_video_scan::status(&state).0 {
        std::thread::sleep(Duration::from_secs(1));
    }
    let _ = app.emit("persons-changed", serde_json::json!({ "source": "auto-analyze" }));
    remember_left_over(VIDEOS, t_video_scan::pending_ids()?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reruns_a_step_only_for_items_it_has_not_tried() {
        remember_left_over(VIDEOS, vec![1, 2]);
        assert!(!has_new(VIDEOS, &[]));
        assert!(!has_new(VIDEOS, &[2, 1]));
        assert!(has_new(VIDEOS, &[1, 3]));
        assert!(has_new(FACES, &[5]));
        remember_left_over(THUMBNAILS, vec![10]);
        assert!(!has_new(THUMBNAILS, &[10]));
        assert!(has_new(THUMBNAILS, &[10, 11]));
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
}
