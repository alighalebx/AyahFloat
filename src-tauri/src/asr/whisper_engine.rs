use std::path::{Path, PathBuf};

use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

pub const MODEL_CANDIDATES: &[&str] = &[
    "ggml-quran-base-q8_0.bin",
    "ggml-base-ar-quran.bin",
    "ggml-base.bin",
];

pub fn resolve_model_path(models_dir: &Path) -> Option<PathBuf> {
    for filename in MODEL_CANDIDATES {
        let candidate = models_dir.join(filename);
        if candidate.is_file() {
            if let Ok(meta) = std::fs::metadata(&candidate) {
                if meta.len() > 1_000_000 {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

pub struct WhisperEngine {
    ctx: WhisperContext,
    model_name: String,
}

impl WhisperEngine {
    pub fn load(model_path: &Path) -> Result<Self, String> {
        let path_str = model_path
            .to_str()
            .ok_or_else(|| "Model path contains invalid UTF-8".to_string())?;

        let ctx_params = WhisperContextParameters::default();
        let ctx = WhisperContext::new_with_params(path_str, ctx_params)
            .map_err(|e| format!("Failed to load Whisper model {path_str}: {e}"))?;

        let model_name = model_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("whisper.bin")
            .to_string();

        Ok(Self { ctx, model_name })
    }

    pub fn model_name(&self) -> &str {
        &self.model_name
    }

    /// Runs local Arabic Whisper inference on a 16kHz mono f32 PCM chunk.
    /// The returned text MUST ONLY be used as an internal search pointer for `QuranDb`.
    pub fn transcribe_chunk(&self, pcm_16k_mono: &[f32]) -> Result<String, String> {
        let mut state = self
            .ctx
            .create_state()
            .map_err(|e| format!("Failed to create WhisperState: {e}"))?;

        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().clamp(2, 4) as i32)
            .unwrap_or(2);

        params.set_n_threads(threads);
        params.set_language(Some("ar"));
        params.set_translate(false);
        params.set_no_context(true);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);

        state
            .full(params, pcm_16k_mono)
            .map_err(|e| format!("Whisper inference failed: {e}"))?;

        let mut combined = String::new();
        for segment in state.as_iter() {
            if let Ok(seg) = segment.to_str_lossy() {
                let trimmed = seg.trim();
                if !trimmed.is_empty() {
                    if !combined.is_empty() {
                        combined.push(' ');
                    }
                    combined.push_str(trimmed);
                }
            }
        }

        Ok(combined.trim().to_string())
    }
}
