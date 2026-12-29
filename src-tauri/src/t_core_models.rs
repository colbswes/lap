//! Install missing models outside the application bundle, once per model group.
use crate::{t_ai, t_config};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::AsyncWriteExt;

struct Model<'a> {
    name: &'a str,
    url: &'a str,
    sha: &'a str,
}

const SEARCH: &[Model] = &[
    Model {
        name: "tokenizer.json",
        url: "https://huggingface.co/openai/clip-vit-base-patch32/resolve/3d74acf9a28c67741b2f4f2ea7635f0aaf6f0268/tokenizer.json",
        sha: "b556ac8c99757ffb677208af34bc8c6721572114111a6e0aaf5fa69ff0b8d842",
    },
    Model {
        name: "text_model.onnx",
        url: "https://huggingface.co/Xenova/clip-vit-base-patch32/resolve/d15189d7028b43f1d3e65039190477f6af591c2a/onnx/text_model_quantized.onnx",
        sha: "73baab855d406190da9faa498cfedf65f15cf309f4cc7385b7b032e6d08e5c3a",
    },
    Model {
        name: "vision_model.onnx",
        url: "https://huggingface.co/Xenova/clip-vit-base-patch32/resolve/d15189d7028b43f1d3e65039190477f6af591c2a/onnx/vision_model_quantized.onnx",
        sha: "583fd1110a514667812fee7d684952aaf82a99b959760c8d7dca7e0ab9839299",
    },
];
const FACES: &[Model] = &[
    Model {
        name: "det_500m.onnx",
        url: "https://huggingface.co/deepghs/insightface/resolve/4e1f33d3fe0e50a0945f3a53ab94ae8977ae7ddb/buffalo_s/det_500m.onnx?download=true",
        sha: "5e4447f50245bbd7966bd6c0fa52938c61474a04ec7def48753668a9d8b4ea3a",
    },
    Model {
        name: "w600k_mbf.onnx",
        url: "https://huggingface.co/deepghs/insightface/resolve/4e1f33d3fe0e50a0945f3a53ab94ae8977ae7ddb/buffalo_s/w600k_mbf.onnx?download=true",
        sha: "9cc6e4a75f0e2bf0b1aed94578f144d15175f357bdc05e815e5c4a02b319eb4f",
    },
];

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    Search,
    Faces,
}

#[derive(Default, Clone, Serialize)]
pub struct Progress {
    file: String,
    bytes: u64,
    total: u64,
    error: Option<String>,
}

#[derive(Default)]
struct Pack {
    result: tokio::sync::Mutex<Option<Result<(), String>>>,
}

#[derive(Default)]
pub struct Downloads {
    search: Pack,
    faces: Pack,
    progress: Mutex<[Progress; 2]>,
}

fn cache() -> Result<PathBuf, String> {
    Ok(t_config::get_app_data_dir()?.join("models/core"))
}

pub fn path(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    let bundled = t_ai::AiEngine::resource_model_dir(app)?.join(name);
    if bundled.is_file() {
        Ok(bundled)
    } else {
        Ok(cache()?.join(name))
    }
}

async fn install(
    client: &reqwest::Client,
    dir: &Path,
    model: &Model<'_>,
    mut report: impl FnMut(u64, u64),
) -> Result<(), String> {
    let dest = dir.join(model.name);
    if dest.is_file() {
        if t_ai::verify_downloaded_file(&dest, None, model.sha)
            .await
            .is_ok()
        {
            return Ok(());
        }
        tokio::fs::remove_file(&dest)
            .await
            .map_err(|e| e.to_string())?;
    }
    report(0, 0);
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{}.part", model.name));
    let existing = tokio::fs::metadata(&tmp)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    if existing == 0
        || t_ai::verify_downloaded_file(&tmp, None, model.sha)
            .await
            .is_err()
    {
        let (mut response, mut file, total, append) =
            t_ai::open_model_download(client, model.url, &tmp, existing).await?;
        let mut bytes = if append { existing } else { 0 };
        report(bytes, total);
        let mut last = Instant::now();
        while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
            file.write_all(&chunk).await.map_err(|e| e.to_string())?;
            bytes += chunk.len() as u64;
            if last.elapsed() >= Duration::from_millis(150) {
                report(bytes, total);
                last = Instant::now();
            }
        }
        file.flush().await.map_err(|e| e.to_string())?;
        drop(file);
        report(bytes, total);
        if let Err(err) =
            t_ai::verify_downloaded_file(&tmp, (total > 0).then_some(total), model.sha).await
        {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(err);
        }
    }
    tokio::fs::rename(tmp, dest)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn core_model_status(app: AppHandle) -> [Progress; 2] {
    let state = app.state::<Downloads>();
    state.progress.lock().unwrap().clone()
}

async fn ensure(app: &AppHandle, group: Group, retry: bool) -> Result<(), String> {
    let state = app.state::<Downloads>();
    let (pack, models) = match group {
        Group::Search => (&state.search, SEARCH),
        Group::Faces => (&state.faces, FACES),
    };
    prepare(
        pack,
        retry,
        models,
        || t_ai::AiEngine::resource_model_dir(app),
        cache,
        |progress| {
            let mut status = state.progress.lock().unwrap();
            status[group as usize] = progress;
            let _ = app.emit("core-model-progress", status.clone());
        },
    )
    .await
}

async fn prepare(
    pack: &Pack,
    retry: bool,
    models: &[Model<'_>],
    bundle: impl FnOnce() -> Result<PathBuf, String>,
    cache: impl FnOnce() -> Result<PathBuf, String>,
    publish: impl Fn(Progress),
) -> Result<(), String> {
    // Concurrent scans wait for one transfer. A failure stays latched until Retry.
    let mut result = pack.result.lock().await;
    if let Some(previous) = result.as_ref() {
        if previous.is_ok() || !retry {
            return previous.clone();
        }
    }
    let outcome = async {
        let bundle = bundle()?;
        let missing: Vec<_> = models
            .iter()
            .filter(|m| !bundle.join(m.name).is_file())
            .collect();
        if missing.is_empty() {
            return Ok::<(), String>(());
        }
        let dir = cache()?;
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| e.to_string())?;
        for model in missing {
            install(&client, &dir, model, |bytes, total| {
                publish(Progress {
                    file: model.name.into(),
                    bytes,
                    total,
                    error: None,
                })
            })
            .await
            .map_err(|e| format!("{}: {e}", model.name))?;
        }
        Ok(())
    }
    .await;
    publish(Progress {
        error: outcome.clone().err(),
        ..Default::default()
    });
    *result = Some(outcome.clone());
    outcome
}

pub async fn prepare_search(app: &AppHandle) -> Result<(), String> {
    ensure(app, Group::Search, false).await
}

pub fn ensure_search(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<Downloads>();
    if let Ok(result) = state.search.result.try_lock() {
        if let Some(previous) = result.as_ref() {
            return previous.clone();
        }
    }
    tauri::async_runtime::block_on(prepare_search(app))
}

pub async fn ensure_faces(app: &AppHandle) -> Result<(), String> {
    ensure(app, Group::Faces, false).await
}

#[tauri::command]
pub async fn retry_core_models(app: AppHandle, group: Group, model: i64) -> Result<(), String> {
    ensure(&app, group, true).await?;
    if matches!(group, Group::Search) {
        let model = if model == 1 && !t_ai::AiEngine::is_multilingual_model_available(&app) {
            0
        } else {
            model
        };
        crate::t_cmds::set_image_search_model(app, model).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn model_sources_match_the_build_script() {
        let script = include_str!("../../scripts/download_models.sh");
        for model in SEARCH.iter().chain(FACES) {
            assert!(script.contains(&format!("{}|{}|{}", model.url, model.name, model.sha)));
        }
    }

    #[tokio::test]
    async fn bundled_pack_never_requires_a_cache_or_network() {
        let dir = std::env::temp_dir().join(format!("lap-model-bundle-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for model in SEARCH {
            std::fs::write(dir.join(model.name), b"bundled").unwrap();
        }
        prepare(
            &Pack::default(),
            false,
            SEARCH,
            || Ok(dir.clone()),
            || panic!("cache accessed"),
            |_| {},
        )
        .await
        .unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn failed_download_waits_for_retry_and_concurrent_scans_share_verified_files() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let url = format!("http://{address}/vision");
        let dir = std::env::temp_dir().join(format!(
            "lap-model-test-{}-{}",
            std::process::id(),
            address.port()
        ));
        let server = std::thread::spawn(move || {
            for body in ["bad", "abc"] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                assert!(stream.read(&mut request).unwrap() > 0);
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\n{body}"
                )
                .unwrap();
            }
        });
        let models = [Model {
            name: "vision_model.onnx",
            url: &url,
            sha: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        }];
        let pack = Pack::default();
        let events = Mutex::new(Vec::new());
        let run = |retry| {
            prepare(
                &pack,
                retry,
                &models,
                || Ok(dir.join("empty")),
                || Ok(dir.clone()),
                |p| events.lock().unwrap().push(p),
            )
        };
        let error = run(false).await.unwrap_err();
        assert!(error.contains("integrity verification"));
        assert!(!dir.join(models[0].name).exists());
        assert_eq!(run(false).await.unwrap_err(), error);
        let (retry, scan) = tokio::join!(run(true), run(false));
        retry.unwrap();
        scan.unwrap();
        server.join().unwrap();
        assert!(
            events
                .lock()
                .unwrap()
                .iter()
                .any(|p| p.bytes == 3 && p.total == 3)
        );
        assert_eq!(std::fs::read(dir.join(models[0].name)).unwrap(), b"abc");
        // A new process uses the verified cache with the server offline.
        prepare(
            &Pack::default(),
            false,
            &models,
            || Ok(dir.join("empty")),
            || Ok(dir.clone()),
            |p| assert!(p.file.is_empty()),
        )
        .await
        .unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
