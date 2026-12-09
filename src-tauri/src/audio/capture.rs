use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter};
use wasapi::{
    initialize_mta, AudioClient, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat,
};

use super::resampler::{
    compute_rms, downmix_interleaved_to_mono, is_speech_active, ChunkRingBuffer, Resampler16k,
};

#[derive(Debug, Clone)]
pub enum CaptureTarget {
    ProcessTree { name: String, root_pid: u32 },
    DefaultLoopback,
}

pub fn spawn_capture_thread(
    app: AppHandle,
    target: CaptureTarget,
    vad_threshold: f32,
    stop_flag: Arc<AtomicBool>,
    chunk_tx: mpsc::SyncSender<Vec<f32>>,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        if let Err(err) = run_capture_loop(&app, &target, vad_threshold, &stop_flag, &chunk_tx) {
            if !stop_flag.load(Ordering::SeqCst) {
                let _ = app.emit("status-changed", format!("error:{err}"));
            }
        }
    })
}

fn run_capture_loop(
    app: &AppHandle,
    target: &CaptureTarget,
    vad_threshold: f32,
    stop_flag: &AtomicBool,
    chunk_tx: &mpsc::SyncSender<Vec<f32>>,
) -> Result<(), String> {
    let _ = initialize_mta();

    let (mut audio_client, capture_format) = match target {
        CaptureTarget::ProcessTree { root_pid, .. } => {
            let client = AudioClient::new_application_loopback_client(*root_pid, true)
                .map_err(|e| format!("Failed to open process loopback (PID {root_pid}): {e}"))?;
            let fmt = WaveFormat::new(32, 32, &SampleType::Float, 48_000, 2, None);
            (client, fmt)
        }
        CaptureTarget::DefaultLoopback => {
            let enumerator = DeviceEnumerator::new()
                .map_err(|e| format!("Failed to create WASAPI DeviceEnumerator: {e}"))?;
            let device = enumerator
                .get_default_device(&Direction::Render)
                .map_err(|e| format!("No default render audio device found: {e}"))?;
            let client = device
                .get_iaudioclient()
                .map_err(|e| format!("Failed to open default render AudioClient: {e}"))?;
            let fmt = WaveFormat::new(32, 32, &SampleType::Float, 48_000, 2, None);
            (client, fmt)
        }
    };

    let channels = capture_format.get_nchannels() as usize;
    let sample_rate = capture_format.get_samplespersec() as usize;

    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: 200_000, // 20ms
    };

    audio_client
        .initialize_client(&capture_format, &Direction::Capture, &mode)
        .map_err(|e| format!("WASAPI initialize_client failed: {e}"))?;

    let event_handle = audio_client
        .set_get_eventhandle()
        .map_err(|e| format!("WASAPI set_get_eventhandle failed: {e}"))?;

    let capture_client = audio_client
        .get_audiocaptureclient()
        .map_err(|e| format!("WASAPI get_audiocaptureclient failed: {e}"))?;

    audio_client
        .start_stream()
        .map_err(|e| format!("WASAPI start_stream failed: {e}"))?;

    let mut resampler = Resampler16k::new(sample_rate)?;
    let mut ring_buffer = ChunkRingBuffer::new();
    let mut raw_bytes: VecDeque<u8> = VecDeque::with_capacity(32_768);
    let mut last_level_emit = Instant::now();

    while !stop_flag.load(Ordering::SeqCst) {
        // Wait up to 200ms for next WASAPI buffer event so stop_flag is checked promptly.
        let _ = event_handle.wait_for_event(200);
        if stop_flag.load(Ordering::SeqCst) {
            break;
        }

        loop {
            let next_packet = match capture_client.get_next_packet_size() {
                Ok(n) => n.unwrap_or(0),
                Err(_) => break,
            };
            if next_packet == 0 {
                break;
            }

            raw_bytes.clear();
            let info = match capture_client.read_from_device_to_deque(&mut raw_bytes) {
                Ok(info) => info,
                Err(_) => break,
            };

            if raw_bytes.is_empty() {
                continue;
            }

            let contiguous = raw_bytes.make_contiguous();
            let sample_count = contiguous.len() / 4;
            if sample_count == 0 {
                continue;
            }

            let mut interleaved = Vec::with_capacity(sample_count);
            if info.flags.silent {
                interleaved.resize(sample_count, 0.0_f32);
            } else {
                for bytes in contiguous.chunks_exact(4) {
                    interleaved.push(f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
                }
            }

            let mono = downmix_interleaved_to_mono(&interleaved, channels);
            if last_level_emit.elapsed() >= Duration::from_millis(140) {
                let rms = compute_rms(&mono);
                let _ = app.emit("audio-level", rms);
                last_level_emit = Instant::now();
            }

            let mono_16k = resampler.process(&mono);
            if mono_16k.is_empty() {
                continue;
            }

            for chunk in ring_buffer.push_and_drain(&mono_16k) {
                if is_speech_active(&chunk, vad_threshold) {
                    // Non-blocking send so the WASAPI capture thread never stalls
                    let _ = chunk_tx.try_send(chunk);
                }
            }
        }
    }

    let _ = audio_client.stop_stream();
    let _ = app.emit("audio-level", 0.0_f32);
    Ok(())
}
