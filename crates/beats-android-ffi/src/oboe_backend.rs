//! Android Oboe (AAudio / OpenSL ES) real-time output stream pulling lock-free from `SpscAudioRing`.
//! Includes a no-op host stub so `uniffi-bindgen` builds cleanly on Linux/Windows hosts.
use beats_core::audio::ring::SpscAudioRing;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64};
#[cfg(target_os = "android")]
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub struct OutputSharedState {
    pub ring: Arc<SpscAudioRing>,
    pub paused: Arc<AtomicBool>,
    pub volume_bits: Arc<AtomicU32>,
    pub ducked: Arc<AtomicBool>,
    pub played_frames: Arc<AtomicU64>,
    pub callback_ticks: Arc<AtomicU64>,
}

#[cfg(target_os = "android")]
mod android_impl {
    use super::*;
    use oboe::{
        AudioOutputCallback, AudioOutputStreamSafe, AudioStream, AudioStreamAsync, AudioStreamBase,
        AudioStreamBuilder, AudioStreamSafe, ContentType, DataCallbackResult, Error, Output,
        PerformanceMode, SharingMode, Stereo, StreamState, Usage,
    };

    struct RingCallback {
        shared: OutputSharedState,
        local_gen: u64,
        fade_gain: f32,
        fade_step: f32,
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
                if is_paused && self.fade_gain <= 0.0001 {
                    *out = (0.0, 0.0);
                    continue;
                }
                let (l, r) = self.shared.ring.pop_stereo_or_silence(&mut self.local_gen);
                if is_paused {
                    self.fade_gain = (self.fade_gain - self.fade_step).max(0.0);
                } else {
                    self.fade_gain = (self.fade_gain + self.fade_step).min(1.0);
                    played += 1;
                }
                let g = target_vol * self.fade_gain;
                *out = (l * g, r * g);
            }
            if played > 0 {
                self.shared
                    .played_frames
                    .fetch_add(played, Ordering::Relaxed);
            }
            DataCallbackResult::Continue
        }
    }

    pub struct OboeOutput {
        stream: AudioStreamAsync<Output, RingCallback>,
        sample_rate: u32,
    }

    impl OboeOutput {
        pub fn open(preferred_sr: u32, shared: OutputSharedState) -> Result<Self, String> {
            let sr = preferred_sr.clamp(8_000, 192_000);
            let initial_gen = shared.ring.flush_gen().wrapping_sub(1);
            let fade_samples = (sr as f32 * 0.025).max(1.0); // 25ms click-free pause ramp
            let cb = RingCallback {
                shared,
                local_gen: initial_gen,
                fade_gain: 0.0,
                fade_step: 1.0 / fade_samples,
            };
            // Use PerformanceMode::None (standard music playback path) rather than PowerSaving,
            // which can silently stall on deep-buffer OEM HALs after silence/end-of-queue.
            let mut stream = AudioStreamBuilder::default()
                .set_output()
                .set_performance_mode(PerformanceMode::None)
                .set_sharing_mode(SharingMode::Shared)
                .set_usage(Usage::Media)
                .set_content_type(ContentType::Music)
                .set_format::<f32>()
                .set_channel_count::<Stereo>()
                .set_sample_rate(sr as i32)
                .set_callback(cb)
                .open_stream()
                .map_err(|e: Error| format!("Oboe open_stream failed: {e:?}"))?;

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
