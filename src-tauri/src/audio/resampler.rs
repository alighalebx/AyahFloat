use std::collections::VecDeque;

use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};

pub const TARGET_SAMPLE_RATE: usize = 16_000;
pub const CHUNK_SAMPLES: usize = TARGET_SAMPLE_RATE * 4; // 4 seconds = 64,000 samples
pub const OVERLAP_SAMPLES: usize = TARGET_SAMPLE_RATE; // 1 second = 16,000 samples
pub const HOP_SAMPLES: usize = CHUNK_SAMPLES - OVERLAP_SAMPLES; // 3 seconds = 48,000 samples
pub const DEFAULT_VAD_RMS_THRESHOLD: f32 = 0.008;

/// Downmixes interleaved multi-channel f32 PCM samples to mono.
pub fn downmix_interleaved_to_mono(interleaved: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return interleaved.to_vec();
    }
    let frames = interleaved.len() / channels;
    let mut mono = Vec::with_capacity(frames);
    let inv_ch = 1.0 / (channels as f32);

    for frame in interleaved.chunks_exact(channels) {
        let sum: f32 = frame.iter().copied().sum();
        mono.push(sum * inv_ch);
    }
    mono
}

/// Computes root-mean-square energy of an f32 PCM slice.
pub fn compute_rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples.iter().map(|&s| (s as f64) * (s as f64)).sum();
    (sum_sq / samples.len() as f64).sqrt() as f32
}

/// Basic VAD energy gate so silent chunks skip Whisper inference.
pub fn is_speech_active(samples: &[f32], rms_threshold: f32) -> bool {
    compute_rms(samples) >= rms_threshold
}

/// Resamples mono f32 audio from an arbitrary input sample rate to 16kHz mono f32.
pub struct Resampler16k {
    input_rate: usize,
    chunk_size: usize,
    inner: Option<SincFixedIn<f32>>,
    pending_in: Vec<f32>,
}

impl Resampler16k {
    pub fn new(input_rate: usize) -> Result<Self, String> {
        if input_rate == 0 {
            return Err("Input sample rate cannot be 0".to_string());
        }
        if input_rate == TARGET_SAMPLE_RATE {
            return Ok(Self {
                input_rate,
                chunk_size: 1024,
                inner: None,
                pending_in: Vec::new(),
            });
        }

        let chunk_size = 1024;
        let params = SincInterpolationParameters {
            sinc_len: 128,
            f_cutoff: 0.92,
            interpolation: SincInterpolationType::Linear,
            oversampling_factor: 128,
            window: WindowFunction::BlackmanHarris2,
        };

        let ratio = (TARGET_SAMPLE_RATE as f64) / (input_rate as f64);
        let inner = SincFixedIn::<f32>::new(ratio, 1.1, params, chunk_size, 1)
            .map_err(|e| format!("Failed to construct SincFixedIn resampler: {e}"))?;

        Ok(Self {
            input_rate,
            chunk_size,
            inner: Some(inner),
            pending_in: Vec::with_capacity(chunk_size * 2),
        })
    }

    pub fn input_rate(&self) -> usize {
        self.input_rate
    }

    /// Feeds mono samples at `input_rate` and returns 16kHz mono samples.
    pub fn process(&mut self, mono_input: &[f32]) -> Vec<f32> {
        let Some(resampler) = self.inner.as_mut() else {
            return mono_input.to_vec();
        };

        self.pending_in.extend_from_slice(mono_input);
        let mut out = Vec::new();

        while self.pending_in.len() >= self.chunk_size {
            let block: Vec<f32> = self.pending_in.drain(..self.chunk_size).collect();
            if let Ok(resampled) = resampler.process(&[block], None) {
                if let Some(ch0) = resampled.first() {
                    out.extend_from_slice(ch0);
                }
            }
        }

        out
    }
}

/// Rolling ring buffer emitting 4-second (64,000-sample) 16kHz mono chunks
/// with 1-second (16,000-sample) overlap.
pub struct ChunkRingBuffer {
    buf: VecDeque<f32>,
}

impl Default for ChunkRingBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl ChunkRingBuffer {
    pub fn new() -> Self {
        Self {
            buf: VecDeque::with_capacity(CHUNK_SAMPLES * 2),
        }
    }

    pub fn clear(&mut self) {
        self.buf.clear();
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn push_and_drain(&mut self, samples_16k: &[f32]) -> Vec<Vec<f32>> {
        self.buf.extend(samples_16k.iter().copied());
        let mut chunks = Vec::new();

        while self.buf.len() >= CHUNK_SAMPLES {
            let chunk: Vec<f32> = self.buf.iter().take(CHUNK_SAMPLES).copied().collect();
            chunks.push(chunk);
            self.buf.drain(..HOP_SAMPLES);
        }

        chunks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downmixes_stereo_to_mono() {
        let stereo = vec![0.5, -0.5, 0.8, 0.2, -0.4, -0.6];
        let mono = downmix_interleaved_to_mono(&stereo, 2);
        assert_eq!(mono.len(), 3);
        assert!((mono[0] - 0.0).abs() < 1e-6);
        assert!((mono[1] - 0.5).abs() < 1e-6);
        assert!((mono[2] - (-0.5)).abs() < 1e-6);
    }

    #[test]
    fn resamples_48khz_to_16khz() {
        let mut resampler = Resampler16k::new(48_000).expect("resampler");
        // 1 second of 440Hz sine at 48kHz
        let input: Vec<f32> = (0..48_000)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / 48_000.0).sin() * 0.5)
            .collect();
        let output = resampler.process(&input);
        // 48000 / 1024 = 46 full blocks -> ~15,600 samples at 16kHz
        assert!(output.len() > 14_000 && output.len() <= 16_500);
        assert!(compute_rms(&output) > 0.2);
    }

    #[test]
    fn ring_buffer_emits_4s_chunks_with_1s_overlap() {
        let mut rb = ChunkRingBuffer::new();
        let input: Vec<f32> = (0..112_000).map(|i| i as f32).collect();
        let chunks = rb.push_and_drain(&input);
        // Chunk 1: [0..64000], drains 48000 -> remaining starts at 48000
        // Chunk 2: [48000..112000], drains 48000 -> remaining [96000..112000] (16000 = 1s)
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].len(), CHUNK_SAMPLES);
        assert_eq!(chunks[1].len(), CHUNK_SAMPLES);
        assert_eq!(chunks[0][0], 0.0);
        assert_eq!(chunks[1][0], 48_000.0);
        assert_eq!(rb.len(), OVERLAP_SAMPLES);
    }

    #[test]
    fn vad_skips_silence_and_accepts_speech_energy() {
        let silent = vec![0.0001_f32; 16_000];
        let active = vec![0.05_f32; 16_000];
        assert!(!is_speech_active(&silent, DEFAULT_VAD_RMS_THRESHOLD));
        assert!(is_speech_active(&active, DEFAULT_VAD_RMS_THRESHOLD));
    }
}
