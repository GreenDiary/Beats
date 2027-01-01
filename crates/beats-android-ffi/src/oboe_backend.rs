//! Android Oboe (AAudio / OpenSL ES) real-time output stream pulling lock-free from `SpscAudioRing`.
//! Includes a no-op host stub so `uniffi-bindgen` builds cleanly on Linux/Windows hosts.
use beats_core::audio::ring::SpscAudioRing;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

#[derive(Clone)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub struct OutputSharedState {
    pub ring: Arc<SpscAudioRing>,
    pub paused: Arc<AtomicBool>,
    pub volume_bits: Arc<AtomicU32>,
    pub ducked: Arc<AtomicBool>,
    pub played_frames: Arc<AtomicU64>,
    pub callback_ticks: Arc<AtomicU64>,
    pub stream_error: Arc<AtomicBool>,
}

const PAUSE_FADE_SEC: f32 = 0.180; // 180ms smooth raised-cosine play/pause fade

#[inline]
fn smooth_fade_gain(phase: f32) -> f32 {
    let p = phase.clamp(0.0, 1.0);
    0.5 - 0.5 * (p * std::f32::consts::PI).cos()
}

#[cfg(target_os = "android")]
mod android_impl {
    use super::*;
    use oboe::{
        AudioOutputCallback, AudioOutputStreamSafe, AudioStream, AudioStreamAsync, AudioStreamBase,
        AudioStreamBuilder, AudioStreamSafe, ContentType, DataCallbackResult, Error, Output,
        PerformanceMode, SessionId, SharingMode, Stereo, StreamState, Usage,
    };

    struct RingCallback {
        shared: OutputSharedState,
        local_gen: u64,
        fade_phase: f32,
        fade_step: f32,
        current_vol: f32,
        vol_step: f32,
    }

    impl AudioOutputCallback for RingCallback {
        type FrameType = (f32, Stereo);

        fn on_audio_ready(
            &mut self,
            _stream: &mut dyn AudioOutputStreamSafe,
            frames: &mut [(f32, f32)],
        ) -> DataCallbackResult {
            // Heartbeat so the audio worker can detect silent AAudio/HAL stream stalls.
            self.shared.callback_ticks.fetch_add(1, Ordering::Relaxed);

            // Always sync pending ring flushes even while paused so `head` never lags behind
            // `drop_until` and the producer ring buffer can never stall on seeks/reloads.
            self.shared.ring.sync_flush_head(&mut self.local_gen);

            let is_paused = self.shared.paused.load(Ordering::Relaxed);
            let base_vol = f32::from_bits(self.shared.volume_bits.load(Ordering::Relaxed));
            let duck = if self.shared.ducked.load(Ordering::Relaxed) {
                0.25_f32
            } else {
                1.0_f32
            };
            let target_vol = base_vol * duck;
            let mut played: u64 = 0;

            for out in frames.iter_mut() {
                if is_paused && self.fade_phase <= 0.0001 {
                    *out = (0.0, 0.0);
                    continue;
                }
                let popped = self.shared.ring.pop_stereo(&mut self.local_gen);
                let (l, r) = popped.unwrap_or((0.0, 0.0));
                if popped.is_some() {
                    played += 1;
                }
                if is_paused {
                    self.fade_phase = (self.fade_phase - self.fade_step).max(0.0);
                } else {
                    self.fade_phase = (self.fade_phase + self.fade_step).min(1.0);
                }
                if self.current_vol < target_vol {
                    self.current_vol = (self.current_vol + self.vol_step).min(target_vol);
                } else if self.current_vol > target_vol {
                    self.current_vol = (self.current_vol - self.vol_step).max(target_vol);
                }
                let g = self.current_vol * smooth_fade_gain(self.fade_phase);
                let ol = l * g;
                let or_ = r * g;
                *out = (
                    if ol.is_finite() { ol.clamp(-1.0, 1.0) } else { 0.0 },
                    if or_.is_finite() { or_.clamp(-1.0, 1.0) } else { 0.0 },
                );
            }
            if played > 0 {
                self.shared
                    .played_frames
                    .fetch_add(played, Ordering::Relaxed);
            }
            DataCallbackResult::Continue
        }

        fn on_error_before_close(
            &mut self,
            _audio_stream: &mut dyn AudioOutputStreamSafe,
            _error: Error,
        ) {
            self.shared.stream_error.store(true, Ordering::Release);
        }

        fn on_error_after_close(
            &mut self,
            _audio_stream: &mut dyn AudioOutputStreamSafe,
            _error: Error,
        ) {
            self.shared.stream_error.store(true, Ordering::Release);
        }
    }

    pub struct OboeOutput {
        stream: AudioStreamAsync<Output, RingCallback>,
        sample_rate: u32,
    }

    impl OboeOutput {
        pub fn open(preferred_sr: u32, shared: OutputSharedState) -> Result<Self, String> {
            // In Android Shared mode, keep Oboe on a hardware-native rate (44.1 or 48 kHz) so
            // low-rate files (8/11.025/22.05 kHz) never lock the mixer at telephone quality and
            // ultra-high/exotic rates (88.2/176.4/192/384 kHz) never fail open_stream on OEM HALs.
            // Rust LinearResampler cleanly adapts any source sample rate to the actual Oboe rate.
            let sr = if preferred_sr == 44_100 { 44_100 } else { 48_000 };
            let initial_gen = shared.ring.flush_gen().wrapping_sub(1);
            let fade_samples = (sr as f32 * PAUSE_FADE_SEC).max(1.0);
            let vol_samples = (sr as f32 * 0.030).max(1.0); // 30ms zipper-free volume/ducking ramp
            let make_cb = |s: OutputSharedState| RingCallback {
                shared: s,
                local_gen: initial_gen,
                fade_phase: 0.0,
                fade_step: 1.0 / fade_samples,
                current_vol: 1.0,
                vol_step: 1.0 / vol_samples,
            };
            shared.stream_error.store(false, Ordering::Release);
            let shared_fallback = OutputSharedState {
                ring: Arc::clone(&shared.ring),
                paused: Arc::clone(&shared.paused),
                volume_bits: Arc::clone(&shared.volume_bits),
                ducked: Arc::clone(&shared.ducked),
                played_frames: Arc::clone(&shared.played_frames),
                callback_ticks: Arc::clone(&shared.callback_ticks),
                stream_error: Arc::clone(&shared.stream_error),
            };
            // Use PerformanceMode::None (standard music playback path) rather than PowerSaving,
            // which can silently stall on deep-buffer OEM HALs after silence/end-of-queue.
            let first_try = AudioStreamBuilder::default()
                .set_output()
                .set_performance_mode(PerformanceMode::None)
                .set_sharing_mode(SharingMode::Shared)
                .set_usage(Usage::Media)
                .set_content_type(ContentType::Music)
                .set_session_id(SessionId::Allocate)
                .set_format::<f32>()
                .set_channel_count::<Stereo>()
                .set_sample_rate(sr as i32)
                .set_callback(make_cb(shared))
                .open_stream();
            let mut stream = match first_try {
                Ok(s) => s,
                Err(_) => AudioStreamBuilder::default()
                    .set_output()
                    .set_performance_mode(PerformanceMode::None)
                    .set_sharing_mode(SharingMode::Shared)
                    .set_usage(Usage::Media)
                    .set_content_type(ContentType::Music)
                    .set_session_id(SessionId::Allocate)
                    .set_format::<f32>()
                    .set_channel_count::<Stereo>()
                    .set_callback(make_cb(shared_fallback))
                    .open_stream()
                    .map_err(|e: Error| format!("Oboe open_stream failed: {e:?}"))?,
            };

            let actual_sr = stream.get_sample_rate().max(8_000) as u32;
            stream
                .start()
                .map_err(|e: Error| format!("Oboe start failed: {e:?}"))?;
            Ok(Self {
                stream,
                sample_rate: actual_sr,
            })
        }

        pub fn sample_rate(&self) -> u32 {
            self.sample_rate
        }

        pub fn is_healthy(&self) -> bool {
            matches!(
                self.stream.get_state(),
                StreamState::Open | StreamState::Starting | StreamState::Started
            )
        }
    }

    impl Drop for OboeOutput {
        fn drop(&mut self) {
            let _ = self.stream.stop();
        }
    }
}

#[cfg(not(target_os = "android"))]
mod host_stub {
    use super::*;

    pub struct OboeOutput {
        sample_rate: u32,
    }

    impl OboeOutput {
        pub fn open(preferred_sr: u32, _shared: OutputSharedState) -> Result<Self, String> {
            Ok(Self {
                sample_rate: preferred_sr.clamp(8_000, 192_000),
            })
        }

        pub fn sample_rate(&self) -> u32 {
            self.sample_rate
        }

        pub fn is_healthy(&self) -> bool {
            true
        }
    }
}

#[cfg(target_os = "android")]
pub use android_impl::OboeOutput;

#[cfg(not(target_os = "android"))]
pub use host_stub::OboeOutput;


/// Lock-free stereo ring-buffer consumer state used by Android's native `AudioTrack`
/// (`ENCODING_PCM_16BIT`) output bridge. Applies 180 ms smooth raised-cosine pause/resume ramping,
/// focus ducking, and TPDF-dithered `f32 -> i16` quantization with unity full-scale output.
pub struct AudioPullState {
    local_gen: u64,
    fade_phase: f32,
    fade_step: f32,
    current_vol: f32,
    vol_step: f32,
    dither_rng: u32,
}

impl AudioPullState {
    pub fn new(sample_rate: u32, initial_gen: u64) -> Self {
        let sr = sample_rate.max(8_000) as f32;
        let fade_samples = (sr * PAUSE_FADE_SEC).max(1.0);
        let vol_samples = (sr * 0.030).max(1.0);
        Self {
            local_gen: initial_gen,
            fade_phase: 0.0,
            fade_step: 1.0 / fade_samples,
            current_vol: 1.0,
            vol_step: 1.0 / vol_samples,
            dither_rng: 0x9E37_79B9,
        }
    }

    pub fn reset(&mut self, sample_rate: u32, initial_gen: u64) {
        let sr = sample_rate.max(8_000) as f32;
        let fade_samples = (sr * PAUSE_FADE_SEC).max(1.0);
        let vol_samples = (sr * 0.030).max(1.0);
        self.local_gen = initial_gen;
        self.fade_phase = 0.0;
        self.fade_step = 1.0 / fade_samples;
        self.current_vol = 1.0;
        self.vol_step = 1.0 / vol_samples;
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        let sr = sample_rate.max(8_000) as f32;
        let fade_samples = (sr * PAUSE_FADE_SEC).max(1.0);
        let vol_samples = (sr * 0.030).max(1.0);
        self.fade_step = 1.0 / fade_samples;
        self.vol_step = 1.0 / vol_samples;
    }

    #[inline]
    fn next_rand_unit(&mut self) -> f32 {
        let mut x = self.dither_rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.dither_rng = if x == 0 { 0x9E37_79B9 } else { x };
        // Scale top 24 bits to [0.0, 1.0)
        ((self.dither_rng >> 8) as f32) * (1.0 / 16_777_216.0)
    }

    #[inline]
    fn quantize_i16_tpdf(&mut self, s: f32) -> i16 {
        let clean = if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 };
        let tpdf = self.next_rand_unit() - self.next_rand_unit(); // [-1.0, 1.0] LSB
        let scaled = (clean * 32_767.0 + tpdf).round().clamp(-32_768.0, 32_767.0);
        scaled as i16
    }

    pub fn pull_pcm_i16_le(&mut self, shared: &OutputSharedState, max_frames: usize) -> Vec<u8> {
        let frames = max_frames.clamp(1, 16_384);
        shared.callback_ticks.fetch_add(1, Ordering::Relaxed);
        shared.ring.sync_flush_head(&mut self.local_gen);

        let is_paused = shared.paused.load(Ordering::Relaxed);
        let base_vol = f32::from_bits(shared.volume_bits.load(Ordering::Relaxed));
        let duck = if shared.ducked.load(Ordering::Relaxed) {
            0.25_f32
        } else {
            1.0_f32
        };
        let target_vol = base_vol * duck;
        let mut played: u64 = 0;
        let mut out = Vec::with_capacity(frames * 4);

        for _ in 0..frames {
            if is_paused && self.fade_phase <= 0.0001 {
                out.extend_from_slice(&[0u8; 4]);
                continue;
            }
            let popped = shared.ring.pop_stereo(&mut self.local_gen);
            let (l, r) = popped.unwrap_or((0.0, 0.0));
            if popped.is_some() {
                played += 1;
            }
            if is_paused {
                self.fade_phase = (self.fade_phase - self.fade_step).max(0.0);
            } else {
                self.fade_phase = (self.fade_phase + self.fade_step).min(1.0);
            }
            if self.current_vol < target_vol {
                self.current_vol = (self.current_vol + self.vol_step).min(target_vol);
            } else if self.current_vol > target_vol {
                self.current_vol = (self.current_vol - self.vol_step).max(target_vol);
            }
            let g = self.current_vol * smooth_fade_gain(self.fade_phase);
            let li = self.quantize_i16_tpdf(l * g);
            let ri = self.quantize_i16_tpdf(r * g);
            out.extend_from_slice(&li.to_le_bytes());
            out.extend_from_slice(&ri.to_le_bytes());
        }

        if played > 0 {
            shared.played_frames.fetch_add(played, Ordering::Relaxed);
        }
        out
    }
}

#[cfg(test)]
mod pull_tests {
    use super::*;

    fn make_shared(paused: bool, ducked: bool) -> OutputSharedState {
        OutputSharedState {
            ring: Arc::new(SpscAudioRing::new()),
            paused: Arc::new(AtomicBool::new(paused)),
            volume_bits: Arc::new(AtomicU32::new(1.0_f32.to_bits())),
            ducked: Arc::new(AtomicBool::new(ducked)),
            played_frames: Arc::new(AtomicU64::new(0)),
            callback_ticks: Arc::new(AtomicU64::new(0)),
            stream_error: Arc::new(AtomicBool::new(false)),
        }
    }

    #[test]
    fn pull_pcm_i16_reaches_unity_full_scale() {
        let shared = make_shared(false, false);
        let frames: Vec<[f32; 2]> = vec![[0.5, -0.5]; 10_000];
        shared.ring.push_slice(&frames);
        let mut pull = AudioPullState::new(48_000, shared.ring.flush_gen().wrapping_sub(1));
        let bytes = pull.pull_pcm_i16_le(&shared, 10_000);
        assert_eq!(bytes.len(), 10_000 * 4);
        assert_eq!(shared.played_frames.load(Ordering::Relaxed), 10_000);
        // Midpoint of 180ms (4320 frames) raised-cosine fade-in should be ~0.5x (~+8192)
        let mid_idx = 4320 * 4;
        let mid_l = i16::from_le_bytes([bytes[mid_idx], bytes[mid_idx + 1]]);
        assert!((mid_l - 8_192).abs() <= 64, "expected ~8192 at fade midpoint, got {mid_l}");
        // After 180ms (8640 frames) fade-in, sample should be ~+16384 / -16384
        let idx = 9200 * 4;
        let l = i16::from_le_bytes([bytes[idx], bytes[idx + 1]]);
        let r = i16::from_le_bytes([bytes[idx + 2], bytes[idx + 3]]);
        assert!((l - 16_384).abs() <= 4, "expected ~16384, got {l}");
        assert!((r + 16_384).abs() <= 4, "expected ~-16384, got {r}");
    }

    #[test]
    fn pull_pcm_i16_applies_ducking_and_pause_silence() {
        let shared = make_shared(false, true);
        let frames: Vec<[f32; 2]> = vec![[0.8, 0.8]; 20_000];
        shared.ring.push_slice(&frames);
        let mut pull = AudioPullState::new(48_000, shared.ring.flush_gen().wrapping_sub(1));
        let bytes = pull.pull_pcm_i16_le(&shared, 9_600);
        let idx = 9_200 * 4;
        let l = i16::from_le_bytes([bytes[idx], bytes[idx + 1]]);
        // 0.8 * 0.25 * 32767 = ~6553
        assert!((l - 6553).abs() <= 8, "expected ~6553 ducked, got {l}");

        // Pause triggers smooth 180ms (8640 frames) fade-out to exact silence
        shared.paused.store(true, Ordering::Release);
        let fade_bytes = pull.pull_pcm_i16_le(&shared, 9_000);
        let early = i16::from_le_bytes([fade_bytes[1000 * 4], fade_bytes[1000 * 4 + 1]]);
        let mid = i16::from_le_bytes([fade_bytes[4320 * 4], fade_bytes[4320 * 4 + 1]]);
        let late = i16::from_le_bytes([fade_bytes[8900 * 4], fade_bytes[8900 * 4 + 1]]);
        assert!(early > mid && mid > late && late.abs() <= 2, "expected smooth pause fade-out: early={early}, mid={mid}, late={late}");
        let silent = pull.pull_pcm_i16_le(&shared, 64);
        assert!(silent.iter().all(|&b| b == 0), "paused output must be silent");
    }

    #[test]
    fn pull_pcm_i16_smoothly_ramps_volume_without_spike() {
        let shared = make_shared(false, false);
        let frames: Vec<[f32; 2]> = vec![[0.5, 0.5]; 12_000];
        shared.ring.push_slice(&frames);
        let mut pull = AudioPullState::new(48_000, shared.ring.flush_gen().wrapping_sub(1));
        let _warm = pull.pull_pcm_i16_le(&shared, 9_200);

        // Ramp volume down to 0.0 (sleep timer fade-out): samples must monotonically decrease
        shared.volume_bits.store(0.0_f32.to_bits(), Ordering::Relaxed);
        let fade_bytes = pull.pull_pcm_i16_le(&shared, 1600);
        let mut prev_peak = i16::MAX;
        for chunk_idx in 0..8 {
            let start = chunk_idx * 200 * 4;
            let sample = i16::from_le_bytes([fade_bytes[start], fade_bytes[start + 1]]);
            assert!(
                sample <= prev_peak.saturating_add(4),
                "volume fade spiked upward: prev={prev_peak}, cur={sample}"
            );
            prev_peak = sample;
        }
        let end_idx = 1599 * 4;
        let end_l = i16::from_le_bytes([fade_bytes[end_idx], fade_bytes[end_idx + 1]]);
        assert!(end_l.abs() <= 2, "expected silent tail after volume fade, got {end_l}");
    }
}
