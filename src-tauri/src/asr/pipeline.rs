use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;

use futures_util::StreamExt;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::audio::{spawn_capture_thread, CaptureTarget};
use crate::quran::{AyahMatch, QuranDb, RecitationStateMachine};

use super::whisper_engine::{resolve_model_path, WhisperEngine};

pub const QURAN_WHISPER_URL: &str =
    "https://huggingface.co/usamaeltmsah/quran-whisper-base-ggml/resolve/main/ggml-quran-base-q8_0.bin";
pub const BASE_WHISPER_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus {
    pub ready: bool,
    pub model_name: Option<String>,
    pub model_path: Option<String>,
    pub models_dir: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDownloadProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub percent: f64,
    pub status: String,
}

#[derive(Default)]
pub struct AudioAsrPipeline {
    stop_flag: Option<Arc<AtomicBool>>,
    capture_handle: Option<JoinHandle<()>>,
    asr_handle: Option<JoinHandle<()>>,
}

impl AudioAsrPipeline {
    pub fn is_running(&self) -> bool {
        self.stop_flag
            .as_ref()
            .map(|f| !f.load(Ordering::SeqCst))
            .unwrap_or(false)
    }

    pub fn start(
        &mut self,
        app: AppHandle,
        models_dir: PathBuf,
        quran_db: Arc<QuranDb>,
        state_machine: Arc<Mutex<RecitationStateMachine>>,
        last_ayah: Arc<Mutex<Option<AyahMatch>>>,
        target: CaptureTarget,
        vad_threshold: f32,
    ) -> Result<String, String> {
        self.stop(&app, &state_machine);

        let model_path = resolve_model_path(&models_dir).ok_or_else(|| {
            let _ = app.emit("status-changed", "model_missing");
            format!(
                "No Whisper model found in {}. Download the Quran Whisper model in Controls first.",
                models_dir.display()
            )
        })?;

        let engine = WhisperEngine::load(&model_path)?;
        let model_name = engine.model_name().to_string();

        if let Ok(mut sm) = state_machine.lock() {
            sm.reset();
        }

        let stop_flag = Arc::new(AtomicBool::new(false));
        let (chunk_tx, chunk_rx) = mpsc::sync_channel::<Vec<f32>>(2);

        let asr_app = app.clone();
        let asr_stop = stop_flag.clone();
        let asr_db = quran_db;
        let asr_sm = state_machine;
        let asr_last_ayah = last_ayah;

        let asr_handle = std::thread::spawn(move || {
            while !asr_stop.load(Ordering::SeqCst) {
                match chunk_rx.recv_timeout(std::time::Duration::from_millis(250)) {
                    Ok(chunk) => {
                        if asr_stop.load(Ordering::SeqCst) {
                            break;
                        }
                        if let Ok(raw_transcript) = engine.transcribe_chunk(&chunk) {
                            if raw_transcript.is_empty() {
                                continue;
                            }
                            // CRUCIAL: Never emit raw_transcript to the UI; use strictly as search pointer.
                            let matched = {
                                if let Ok(mut sm) = asr_sm.lock() {
                                    sm.process_transcript(&raw_transcript, &asr_db)
                                } else {
                                    None
                                }
                            };
                            if let Some(ayah_match) = matched {
                                if let Ok(mut guard) = asr_last_ayah.lock() {
                                    *guard = Some(ayah_match.clone());
                                }
                                let _ = asr_app.emit("ayah-matched", &ayah_match);
                            }
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });

        let capture_handle =
            spawn_capture_thread(app.clone(), target, vad_threshold, stop_flag.clone(), chunk_tx);

        self.stop_flag = Some(stop_flag);
        self.asr_handle = Some(asr_handle);
        self.capture_handle = Some(capture_handle);

        let _ = app.emit("status-changed", "listening");
        Ok(model_name)
    }

    pub fn stop(&mut self, app: &AppHandle, state_machine: &Arc<Mutex<RecitationStateMachine>>) {
        if let Some(flag) = self.stop_flag.take() {
            flag.store(true, Ordering::SeqCst);
        }
        if let Some(h) = self.capture_handle.take() {
            let _ = h.join();
        }
        if let Some(h) = self.asr_handle.take() {
            let _ = h.join();
        }
        if let Ok(mut sm) = state_machine.lock() {
            sm.reset();
        }
        let _ = app.emit("audio-level", 0.0_f32);
        let _ = app.emit("status-changed", "idle");
    }
}

pub async fn download_whisper_model(
    app: AppHandle,
    models_dir: PathBuf,
    variant: String,
) -> Result<ModelStatus, String> {
    fs::create_dir_all(&models_dir)
        .map_err(|e| format!("Failed to create models directory: {e}"))?;

    let (url, filename) = match variant.as_str() {
        "base" => (BASE_WHISPER_URL, "ggml-base.bin"),
        _ => (QURAN_WHISPER_URL, "ggml-quran-base-q8_0.bin"),
    };

    let dest_path = models_dir.join(filename);
    let part_path = models_dir.join(format!("{filename}.part"));

    let _ = app.emit(
        "model-download-progress",
        ModelDownloadProgress {
            downloaded: 0,
            total: None,
            percent: 0.0,
            status: "downloading".to_string(),
        },
    );

    let client = reqwest::Client::builder()
        .user_agent("AyahFloat/0.1")
        .build()
        .map_err(|e| format!("Failed to create HTTP client: {e}"))?;

    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Failed to download model: {e}"))?;

    if !response.status().is_success() {
        return Err(format!(
            "Model download failed with HTTP status {}",
            response.status()
        ));
    }

    let total = response.content_length();
    let mut file =
        File::create(&part_path).map_err(|e| format!("Failed to create temp model file: {e}"))?;

    let mut stream = response.bytes_stream();
    let mut downloaded: u64 = 0;
    let mut last_percent_emit = -1.0_f64;

    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| format!("Download stream error: {e}"))?;
        file.write_all(&chunk)
            .map_err(|e| format!("Failed writing model file: {e}"))?;
        downloaded += chunk.len() as u64;

        let percent = total
            .map(|t| if t > 0 { (downloaded as f64 / t as f64) * 100.0 } else { 0.0 })
            .unwrap_or(0.0);

        if (percent - last_percent_emit).abs() >= 1.0 || total.map(|t| downloaded == t).unwrap_or(false) {
            last_percent_emit = percent;
            let _ = app.emit(
                "model-download-progress",
                ModelDownloadProgress {
                    downloaded,
                    total,
                    percent,
                    status: "downloading".to_string(),
                },
            );
        }
    }

    file.flush()
        .map_err(|e| format!("Failed flushing model file: {e}"))?;
    drop(file);

    if dest_path.exists() {
        let _ = fs::remove_file(&dest_path);
    }
    fs::rename(&part_path, &dest_path)
        .map_err(|e| format!("Failed to finalize model file: {e}"))?;

    let _ = app.emit(
        "model-download-progress",
        ModelDownloadProgress {
            downloaded,
            total: Some(downloaded),
            percent: 100.0,
            status: "ready".to_string(),
        },
    );

    Ok(ModelStatus {
        ready: true,
        model_name: Some(filename.to_string()),
        model_path: Some(dest_path.display().to_string()),
        models_dir: models_dir.display().to_string(),
    })
}
