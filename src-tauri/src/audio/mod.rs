pub mod capture;
pub mod processes;
pub mod resampler;

pub use capture::{spawn_capture_thread, CaptureTarget};
pub use processes::{list_audio_processes, resolve_process_root_pid, AudioProcessInfo};
pub use resampler::{compute_rms, downmix_interleaved_to_mono, is_speech_active, ChunkRingBuffer, Resampler16k};
