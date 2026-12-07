//! LAN receiver that lets an iPhone Shortcut send photos straight into Apple Photos.
//!
//! The Lap iOS app POSTs each asset as the raw request body to `/import` with an
//! `X-Lap-Token` header. A Live Photo sends its still followed by its paired
//! video in one body, with `X-Lap-Photo-Length` marking the split, so the pair
//! is created atomically and Photos keeps it as one Live Photo. Files are streamed to a temp file, de-duplicated by
//! content hash, and handed to PhotoKit; a connected Photos folder in Lap then
//! picks them up through its normal change-notification sync.
use once_cell::sync::Lazy;
use serde::Serialize;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::Emitter;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

pub const PORT: u16 = 47821;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);

static APP: Lazy<Mutex<Option<tauri::AppHandle>>> = Lazy::new(|| Mutex::new(None));
static SERVER: Lazy<Mutex<Option<tauri::async_runtime::JoinHandle<()>>>> = Lazy::new(|| Mutex::new(None));
/// Serializes imports so the hash log and PhotoKit see one file at a time.
static IMPORT_LOCK: Lazy<tokio::sync::Mutex<()>> = Lazy::new(|| tokio::sync::Mutex::new(()));

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneImportInfo {
    enabled: bool,
    running: bool,
    supported: bool,
    port: u16,
    token: String,
    urls: Vec<String>,
}

/// Starts the receiver at launch when the user left it enabled.
pub fn init(app: tauri::AppHandle) {
    if let Ok(mut slot) = APP.lock() {
        *slot = Some(app);
    }
    match crate::t_config::load_app_config() {
        Ok(config) if config.phone_import.enabled => {
            if let Err(error) = start() {
                eprintln!("Failed to start iPhone import receiver: {error}");
            }
        }
        _ => {}
    }
}

fn notify_import_received(id: &str) {
    if let Ok(slot) = APP.lock() {
        if let Some(app) = slot.as_ref() {
            let _ = app.emit("phone-import-received", serde_json::json!({ "id": id }));
        }
    }
}

#[tauri::command]
pub fn get_phone_import_info() -> Result<PhoneImportInfo, String> {
    let token = ensure_token()?;
    let enabled = crate::t_config::load_app_config()?.phone_import.enabled;
    Ok(PhoneImportInfo {
        enabled,
        running: SERVER.lock().map_err(|e| e.to_string())?.is_some(),
        supported: cfg!(target_os = "macos"),
        port: PORT,
        token,
        urls: base_urls(),
    })
}

#[tauri::command]
pub fn set_phone_import_enabled(enabled: bool) -> Result<PhoneImportInfo, String> {
    if !cfg!(target_os = "macos") {
        return Err("Sending photos from iPhone requires macOS.".into());
    }
    if enabled {
        start()?;
    } else {
        stop();
    }
    crate::t_config::update_app_config(|config| {
        config.phone_import.enabled = enabled;
        Ok(())
    })?;
    get_phone_import_info()
}

#[tauri::command]
pub fn regenerate_phone_import_token() -> Result<PhoneImportInfo, String> {
    crate::t_config::update_app_config(|config| {
        config.phone_import.token = Some(new_token());
        Ok(())
    })?;
    get_phone_import_info()
}

fn new_token() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

fn ensure_token() -> Result<String, String> {
    crate::t_config::update_app_config(|config| {
        Ok(config.phone_import.token.get_or_insert_with(new_token).clone())
    })
}

fn current_token() -> Option<String> {
    crate::t_config::load_app_config().ok()?.phone_import.token
}

fn start() -> Result<(), String> {
    let mut server = SERVER.lock().map_err(|e| e.to_string())?;
    if server.is_some() {
        return Ok(());
    }
    ensure_token()?;
    let listener = std::net::TcpListener::bind(("0.0.0.0", PORT))
        .map_err(|e| format!("Could not listen on port {PORT}: {e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let runtime = tauri::async_runtime::handle();
    let _guard = runtime.inner().enter();
    let listener = tokio::net::TcpListener::from_std(listener).map_err(|e| e.to_string())?;
    *server = Some(tauri::async_runtime::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                if let Err(error) = handle_connection(stream).await {
                    eprintln!("iPhone import connection failed: {error}");
                }
            });
        }
    }));
    Ok(())
}

fn stop() {
    if let Some(handle) = SERVER.lock().ok().and_then(|mut server| server.take()) {
        handle.abort();
    }
}

/// `http://<LocalHostName>.local:PORT` first (stable across DHCP changes), then the LAN IP.
fn base_urls() -> Vec<String> {
    let mut urls = Vec::new();
    #[cfg(target_os = "macos")]
    if let Ok(output) = std::process::Command::new("scutil").args(["--get", "LocalHostName"]).output() {
        let name = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if output.status.success() && !name.is_empty() {
            urls.push(format!("http://{name}.local:{PORT}"));
        }
    }
    // Connecting a UDP socket sends nothing; it just asks the OS which interface routes out.
    if let Ok(socket) = std::net::UdpSocket::bind(("0.0.0.0", 0)) {
        if socket.connect(("192.0.2.1", 80)).is_ok() {
            if let Ok(addr) = socket.local_addr() {
                urls.push(format!("http://{}:{PORT}", addr.ip()));
            }
        }
    }
    urls
}

struct Request {
    method: String,
    path: String,
    token: Option<String>,
    filename: Option<String>,
    content_length: Option<u64>,
    photo_length: Option<u64>,
}

fn parse_head(head: &str) -> Option<Request> {
    let mut lines = head.split("\r\n");
    let mut parts = lines.next()?.split(' ');
    let method = parts.next()?.to_string();
    let target = parts.next()?;
    let path = target.split('?').next().unwrap_or(target).to_string();
    let mut request = Request { method, path, token: None, filename: None, content_length: None, photo_length: None };
    for line in lines {
        let (name, value) = line.split_once(':')?;
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "x-lap-token" => request.token = Some(value.to_string()),
            "x-filename" => {
                let decoded = percent_encoding::percent_decode_str(value).decode_utf8_lossy().into_owned();
                request.filename = Some(decoded);
            }
            "x-lap-photo-length" => request.photo_length = Some(value.parse().ok()?),
            "content-length" => {
                if request.content_length.is_some() {
                    return None;
                }
                request.content_length = Some(value.parse().ok()?);
            }
            // Chunked bodies are not supported; Shortcuts sends Content-Length for files.
            "transfer-encoding" => return None,
            _ => {}
        }
    }
    Some(request)
}

async fn read_head(stream: &mut TcpStream, pending: &mut Vec<u8>) -> io::Result<Option<String>> {
    let mut chunk = [0u8; 4096];
    loop {
        if let Some(end) = pending.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
            let head = std::str::from_utf8(&pending[..end]).ok().map(str::to_owned);
            pending.drain(..end + 4);
            return Ok(head);
        }
        if pending.len() >= MAX_HEADER_BYTES {
            return Ok(None);
        }
        let count = tokio::time::timeout(IDLE_TIMEOUT, stream.read(&mut chunk))
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "header timeout"))??;
        if count == 0 {
            return Ok(None);
        }
        pending.extend_from_slice(&chunk[..count]);
    }
}

async fn respond(stream: &mut TcpStream, status: &str, body: serde_json::Value) -> io::Result<()> {
    let body = body.to_string();
    let response = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.shutdown().await
}

fn token_matches(given: Option<&str>, expected: &str) -> bool {
    let Some(given) = given else { return false };
    given.len() == expected.len()
        && given.bytes().zip(expected.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

async fn handle_connection(mut stream: TcpStream) -> io::Result<()> {
    let mut pending = Vec::with_capacity(4096);
    let Some(head) = read_head(&mut stream, &mut pending).await? else {
        return respond(&mut stream, "400 Bad Request", serde_json::json!({ "error": "bad request" })).await;
    };
    let Some(request) = parse_head(&head) else {
        return respond(&mut stream, "400 Bad Request", serde_json::json!({ "error": "bad request" })).await;
    };
    let Some(expected) = current_token() else {
        return respond(&mut stream, "503 Service Unavailable", serde_json::json!({ "error": "not configured" })).await;
    };
    if !token_matches(request.token.as_deref(), &expected) {
        return respond(&mut stream, "401 Unauthorized", serde_json::json!({ "error": "wrong token" })).await;
    }
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/ping") => respond(&mut stream, "200 OK", serde_json::json!({ "ok": true })).await,
        ("POST", "/import") => {
            let (status, body) = match receive(&mut stream, pending, &request).await {
                Ok(body) => ("200 OK", body),
                Err((status, error)) => (status, serde_json::json!({ "error": error })),
            };
            respond(&mut stream, status, body).await
        }
        _ => respond(&mut stream, "404 Not Found", serde_json::json!({ "error": "not found" })).await,
    }
}

type Failure = (&'static str, String);

async fn receive(stream: &mut TcpStream, mut pending: Vec<u8>, request: &Request) -> Result<serde_json::Value, Failure> {
    let length = request.content_length.ok_or(("411 Length Required", "missing Content-Length".to_string()))?;
    if length == 0 || length > MAX_BODY_BYTES {
        return Err(("413 Content Too Large", "empty or oversized file".into()));
    }
    let dir = temp_dir().map_err(internal)?;
    let partial = dir.join(format!("{}.part", uuid::Uuid::new_v4().simple()));
    let result = async {
        let mut file = tokio::fs::File::create(&partial).await.map_err(internal)?;
        let mut hasher = blake3::Hasher::new();
        let mut head = Vec::with_capacity(64);
        let mut remaining = length;
        let mut chunk = vec![0u8; 256 * 1024];
        pending.truncate(pending.len().min(remaining as usize));
        loop {
            let data: &[u8] = if !pending.is_empty() {
                &pending
            } else if remaining == 0 {
                break;
            } else {
                let want = chunk.len().min(remaining as usize);
                let count = tokio::time::timeout(IDLE_TIMEOUT, stream.read(&mut chunk[..want]))
                    .await
                    .map_err(|_| ("408 Request Timeout", "upload stalled".to_string()))?
                    .map_err(internal)?;
                if count == 0 {
                    return Err(("400 Bad Request", "upload ended early".to_string()));
                }
                &chunk[..count]
            };
            if head.len() < 64 {
                head.extend_from_slice(&data[..data.len().min(64 - head.len())]);
            }
            hasher.update(data);
            file.write_all(data).await.map_err(internal)?;
            remaining -= data.len() as u64;
            pending.clear();
        }
        file.flush().await.map_err(internal)?;
        drop(file);

        let hash = hasher.finalize().to_hex().to_string();
        let name = file_stem(request.filename.as_deref()).unwrap_or_else(|| hash[..12].to_string());
        // Photos keeps the file name as the asset's original filename, so each upload
        // gets its own folder and the file keeps exactly the phone's name.
        let item_dir = dir.join(uuid::Uuid::new_v4().simple().to_string());
        tokio::fs::create_dir(&item_dir).await.map_err(internal)?;
        let base = item_dir.join(&name);
        let photo_length = match request.photo_length {
            Some(split) if split == 0 || split >= length => {
                return Err(("400 Bad Request", "bad X-Lap-Photo-Length".to_string()));
            }
            other => other,
        };
        let video = match photo_length {
            Some(split) => {
                let video_partial = base.with_extension("video.part");
                let ext = split_tail(&partial, split, &video_partial).map_err(internal)?;
                let ext = ext.filter(|ext| matches!(*ext, "mov" | "mp4" | "m4v"))
                    .ok_or(("415 Unsupported Media Type", "paired file is not a video".to_string()))?;
                let video = base.with_extension(ext);
                tokio::fs::rename(&video_partial, &video).await.map_err(internal)?;
                Some(video)
            }
            None => None,
        };
        let ext = sniff_extension(&head)
            .or_else(|| extension_of(request.filename.as_deref()))
            .ok_or(("415 Unsupported Media Type", "not a photo or video".to_string()))?;
        let named = base.with_extension(original_case(ext, request.filename.as_deref()));
        tokio::fs::rename(&partial, &named).await.map_err(internal)?;

        let _lock = IMPORT_LOCK.lock().await;
        let cleanup = |named: PathBuf, video: Option<PathBuf>| async move {
            let _ = tokio::fs::remove_file(&named).await;
            if let Some(video) = video {
                let _ = tokio::fs::remove_file(&video).await;
            }
        };
        // The phone deletes its copy after a success, so "duplicate" must mean the
        // earlier import is still in Photos, not just that it was once sent.
        if let Some(id) = imported_asset(&hash) {
            let check = id.clone();
            let exists = tokio::task::spawn_blocking(move || crate::t_photos_source::asset_exists(&check))
                .await
                .map_err(internal)?
                .map_err(|error| ("500 Internal Server Error", error))?;
            if exists {
                cleanup(named, video).await;
                return Ok(serde_json::json!({ "ok": true, "duplicate": true, "id": id }));
            }
        }
        let path = named.to_string_lossy().into_owned();
        let paired = video.as_ref().map(|video| video.to_string_lossy().into_owned());
        let created = tokio::task::spawn_blocking(move || {
            crate::t_photos_source::create_in_photos(&path, paired.as_deref())
        })
        .await
        .map_err(internal)?;
        cleanup(named, video).await;
        let id = created.map_err(|error| ("500 Internal Server Error", error))?;
        remember_imported(&hash, &id);
        notify_import_received(&id);
        Ok(serde_json::json!({ "ok": true, "id": id }))
    }
    .await;
    let _ = tokio::fs::remove_file(&partial).await;
    if let Ok(mut entries) = tokio::fs::read_dir(&dir).await {
        // Item folders are emptied by cleanup above; drop any that are left empty.
        while let Ok(Some(entry)) = entries.next_entry().await {
            if entry.file_type().await.is_ok_and(|t| t.is_dir()) {
                let _ = tokio::fs::remove_dir(entry.path()).await;
            }
        }
    }
    result
}

/// The phone's own spelling of the extension (e.g. `HEIC`) when it names the same type.
fn original_case<'a>(ext: &'a str, filename: Option<&'a str>) -> &'a str {
    filename
        .and_then(|name| Path::new(name).extension()?.to_str())
        .filter(|given| given.eq_ignore_ascii_case(ext) || (ext == "jpg" && given.eq_ignore_ascii_case("jpeg")))
        .unwrap_or(ext)
}

/// Moves bytes after `split` into `tail` and returns the tail's sniffed extension.
fn split_tail(path: &Path, split: u64, tail: &Path) -> io::Result<Option<&'static str>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
    file.seek(SeekFrom::Start(split))?;
    let mut head = [0u8; 64];
    let read = file.read(&mut head)?;
    file.seek(SeekFrom::Start(split))?;
    std::io::copy(&mut file, &mut std::fs::File::create(tail)?)?;
    file.set_len(split)?;
    Ok(sniff_extension(&head[..read]))
}

fn internal(error: impl std::fmt::Display) -> Failure {
    ("500 Internal Server Error", error.to_string())
}

fn temp_dir() -> io::Result<PathBuf> {
    let dir = std::env::temp_dir().join("lap-phone-import");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// File type from magic bytes, so a missing or wrong filename can't mislabel the asset.
fn sniff_extension(head: &[u8]) -> Option<&'static str> {
    if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("jpg");
    }
    if head.starts_with(b"\x89PNG") {
        return Some("png");
    }
    if head.len() >= 12 && &head[4..8] == b"ftyp" {
        return match &head[8..12] {
            b"heic" | b"heix" | b"heim" | b"heis" | b"mif1" | b"msf1" => Some("heic"),
            b"hevc" | b"hevx" => Some("heics"),
            b"avif" => Some("avif"),
            b"qt  " => Some("mov"),
            b"M4V " | b"M4VH" | b"M4VP" => Some("m4v"),
            b"crx " => Some("cr3"),
            _ => Some("mp4"),
        };
    }
    None
}

fn extension_of(filename: Option<&str>) -> Option<&'static str> {
    let ext = Path::new(filename?).extension()?.to_str()?.to_ascii_lowercase();
    const KNOWN: &[&str] = &["dng", "gif", "tif", "tiff", "webp", "jpeg", "jpg", "heic", "png", "mov", "mp4"];
    KNOWN.iter().copied().find(|known| *known == ext)
}

fn file_stem(filename: Option<&str>) -> Option<String> {
    let stem = Path::new(filename?).file_stem()?.to_str()?;
    let clean: String = stem
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ' '))
        .take(80)
        .collect();
    let clean = clean.trim().to_string();
    (!clean.is_empty()).then_some(clean)
}

fn hash_log_path() -> Option<PathBuf> {
    Some(crate::t_config::get_app_data_dir().ok()?.join("phone-import-hashes.txt"))
}

/// Photos local identifier of the latest import with this content hash.
fn imported_asset(hash: &str) -> Option<String> {
    let log = std::fs::read_to_string(hash_log_path()?).ok()?;
    find_imported(&log, hash)
}

fn find_imported(log: &str, hash: &str) -> Option<String> {
    log.lines()
        .rev()
        .find_map(|line| line.split_once(' ').filter(|(h, _)| *h == hash).map(|(_, id)| id.to_string()))
}

fn remember_imported(hash: &str, id: &str) {
    use std::io::Write;
    let Some(path) = hash_log_path() else { return };
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{hash} {id}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_upload_headers() {
        let request = parse_head(
            "POST /import HTTP/1.1\r\nHost: mac.local\r\nX-Lap-Token: abc\r\nX-Filename: IMG%200001.HEIC\r\nContent-Length: 42",
        )
        .unwrap();
        assert_eq!(request.method, "POST");
        assert_eq!(request.path, "/import");
        assert_eq!(request.token.as_deref(), Some("abc"));
        assert_eq!(request.filename.as_deref(), Some("IMG 0001.HEIC"));
        assert_eq!(request.content_length, Some(42));
        assert_eq!(request.photo_length, None);
        let live = parse_head("POST /import HTTP/1.1\r\nX-Lap-Photo-Length: 7\r\nContent-Length: 9").unwrap();
        assert_eq!(live.photo_length, Some(7));
        assert!(parse_head("POST /import HTTP/1.1\r\nTransfer-Encoding: chunked").is_none());
        assert!(parse_head("POST /import HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2").is_none());
    }

    #[test]
    fn splits_a_live_photo_body() {
        let dir = std::env::temp_dir().join(format!("lap-split-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let body = dir.join("body");
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE1, 1, 2];
        let movie = b"\0\0\0\x14ftypqt  \0\0\0\0moov";
        bytes.extend_from_slice(movie);
        std::fs::write(&body, &bytes).unwrap();
        let tail = dir.join("tail");
        assert_eq!(split_tail(&body, 6, &tail).unwrap(), Some("mov"));
        assert_eq!(std::fs::read(&body).unwrap(), &bytes[..6]);
        assert_eq!(std::fs::read(&tail).unwrap(), movie);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn finds_the_latest_import_for_a_hash() {
        let log = "aaa OLD/L0/001\nbbb X/L0/001\nlegacyhashonly\naaa NEW/L0/001\n";
        assert_eq!(find_imported(log, "aaa").as_deref(), Some("NEW/L0/001"));
        assert_eq!(find_imported(log, "legacyhashonly"), None);
        assert_eq!(find_imported(log, "ccc"), None);
    }

    #[test]
    fn compares_tokens_exactly() {
        assert!(token_matches(Some("abc"), "abc"));
        assert!(!token_matches(Some("abd"), "abc"));
        assert!(!token_matches(Some("ab"), "abc"));
        assert!(!token_matches(None, "abc"));
    }

    #[test]
    fn names_files_from_content_then_filename() {
        assert_eq!(sniff_extension(&[0xFF, 0xD8, 0xFF, 0xE1]), Some("jpg"));
        assert_eq!(sniff_extension(b"\0\0\0\x18ftypheic\0\0\0\0"), Some("heic"));
        assert_eq!(sniff_extension(b"\0\0\0\x14ftypqt  \0\0\0\0"), Some("mov"));
        assert_eq!(sniff_extension(b"GIF89a"), None);
        assert_eq!(extension_of(Some("x.GIF")), Some("gif"));
        assert_eq!(extension_of(Some("x.exe")), None);
        assert_eq!(file_stem(Some("../../IMG_0001.HEIC")).as_deref(), Some("IMG_0001"));
        assert_eq!(file_stem(Some("///")), None);
        assert_eq!(original_case("heic", Some("IMG_0001.HEIC")), "HEIC");
        assert_eq!(original_case("jpg", Some("IMG_0001.JPEG")), "JPEG");
        assert_eq!(original_case("heic", Some("IMG_0001.JPG")), "heic");
        assert_eq!(original_case("mov", None), "mov");
    }
}
