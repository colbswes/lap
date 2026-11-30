//! Automatic analysis of new items.
//!
//! The frontend calls `auto_analyze` whenever items may have been added (Apple
//! Photos sync, folder sync, album index, startup). After a short settle delay
//! this runs, in order, every per-item pipeline on whatever hasn't had it yet:
//! image-search embeddings, the photo face + pet scan (which re-clusters), and
//! the video scan. Each step is incremental, so a request with nothing new is cheap.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager};

use crate::{t_ai, t_face, t_sqlite, t_startup, t_video_scan};

#[derive(Clone, Copy)]
struct Options {
    faces: bool,
    cluster_epsilon: Option<f32>,
}

static PENDING: Mutex<Option<Options>> = Mutex::new(None);
/// Per step, the items still unprocessed after its last run (they failed, e.g. an
/// iCloud original that wouldn't download). A step only reruns when something new
/// appears, so stuck items don't make every sync re-cluster all faces.
static LEFT_OVER: Mutex<[Vec<i64>; 3]> = Mutex::new([Vec::new(), Vec::new(), Vec::new()]);
const EMBEDDINGS: usize = 0;
const FACES: usize = 1;
const VIDEOS: usize = 2;

/// True when `pending` has an item the step hasn't already tried.
fn has_new(step: usize, pending: &[i64]) -> bool {
    let left = &LEFT_OVER.lock().unwrap()[step];
    pending.iter().any(|id| !left.contains(id))
}

fn remember_left_over(step: usize, pending: Vec<i64>) {
    LEFT_OVER.lock().unwrap()[step] = pending;
}
static RUNNING: AtomicBool = AtomicBool::new(false);
/// Lets a burst of additions (e.g. several photos sent from the phone) land first.
const SETTLE: Duration = Duration::from_secs(5);

/// `faces` mirrors the face-recognition setting; `cluster_epsilon` is the
/// threshold the People view would pass to a manual scan.
#[tauri::command]
pub fn auto_analyze(app: AppHandle, faces: bool, cluster_epsilon: Option<f32>) {
    *PENDING.lock().unwrap() = Some(Options { faces, cluster_epsilon });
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
    }
}
