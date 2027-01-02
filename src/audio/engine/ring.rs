//! Lock-free SPSC stereo audio ring buffer and real-time BeatsAudioSource consumer.

use super::{AUDIO_CHUNK_FRAMES, RING_CAP, RING_MASK};
use crate::audio::analyzer::SharedAnalyzer;
use rodio::Source;
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Lock-free, wait-free single-producer single-consumer (SPSC) stereo audio ring buffer.
/// Producer (`beats-audio` thread) only writes `tail` and `drop_until`/`flush_gen`.
/// Consumer (real-time audio callback) only writes `head`.
/// Zero mutexes and zero heap allocations on the real-time audio callback thread.
pub(crate) struct SpscAudioRing {
    buf: Box<[UnsafeCell<[f32; 2]>]>,
    head: AtomicUsize,
    tail: AtomicUsize,
    drop_until: AtomicUsize,
    flush_gen: AtomicU64,
}

// SAFETY: Single producer writes strictly into `[tail .. head + RING_CAP)` and publishes with
// Release ordering. Single consumer reads strictly from `[head .. tail)` after Acquire ordering
// and advances `head` with Release ordering. Disjoint slots are never mutably aliased.
unsafe impl Sync for SpscAudioRing {}
unsafe impl Send for SpscAudioRing {}

impl SpscAudioRing {
    pub(super) fn new() -> Self {
        let mut v = Vec::with_capacity(RING_CAP);
        for _ in 0..RING_CAP {
            v.push(UnsafeCell::new([0.0_f32, 0.0_f32]));
        }
        Self {
            buf: v.into_boxed_slice(),
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            drop_until: AtomicUsize::new(0),
            flush_gen: AtomicU64::new(0),
        }
    }

    /// Approximate number of unplayed frames queued (called from producer thread).
    #[inline]
    pub(super) fn len(&self) -> usize {
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        let du = self.drop_until.load(Ordering::Acquire);
        let eff_head = if du.wrapping_sub(head) <= RING_CAP && tail.wrapping_sub(du) <= RING_CAP {
            du
        } else {
            head
        };
        tail.wrapping_sub(eff_head).min(RING_CAP)
    }

    /// Lock-free flush request (called from producer on Stop/Seek/Load).
    #[inline]
    pub(super) fn request_flush(&self) {
        let tail = self.tail.load(Ordering::Relaxed);
        self.drop_until.store(tail, Ordering::Release);
        self.flush_gen.fetch_add(1, Ordering::Release);
    }

    /// Apply any pending flush synchronously while no consumer backend is running
    /// (called inside `open_output` after stopping both backends).
    #[inline]
    pub(super) fn apply_pending_flush_stopped(&self) {
        let head = self.head.load(Ordering::Relaxed);
        let target = self.drop_until.load(Ordering::Acquire);
        let tail = self.tail.load(Ordering::Acquire);
        if target.wrapping_sub(head) <= RING_CAP && tail.wrapping_sub(target) <= RING_CAP {
            self.head.store(target, Ordering::Release);
        }
    }

    /// Push stereo frames into the ring (producer thread only). Returns number of frames pushed.
    #[inline]
    pub(super) fn push_slice(&self, frames: &[[f32; 2]]) -> usize {
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        let used = tail.wrapping_sub(head);
        let free = RING_CAP.saturating_sub(used);
        let n = frames.len().min(free);
        for (i, &frame) in frames.iter().take(n).enumerate() {
            // SAFETY: Slot is within `[tail .. head + RING_CAP)` owned exclusively by producer.
            unsafe {
                *self.buf[tail.wrapping_add(i) & RING_MASK].get() = frame;
            }
        }
        if n > 0 {
            self.tail.store(tail.wrapping_add(n), Ordering::Release);
        }
        n
    }

    /// Apply any pending producer flush immediately (safe to call even when paused).
    #[inline]
    fn sync_flush(&self, local_buf: &mut Vec<[f32; 2]>, local_pos: &mut usize, local_gen: &mut u64) {
        let cur_gen = self.flush_gen.load(Ordering::Acquire);
        if cur_gen != *local_gen {
            let head = self.head.load(Ordering::Relaxed);
            let target = self.drop_until.load(Ordering::Acquire);
            let tail = self.tail.load(Ordering::Acquire);
            if target.wrapping_sub(head) <= RING_CAP && tail.wrapping_sub(target) <= RING_CAP {
                self.head.store(target, Ordering::Release);
            }
            local_buf.clear();
            *local_pos = 0;
            *local_gen = cur_gen;
        }
    }

    /// Pop up to `max_frames` stereo frames into `dst` (consumer audio callback only).
    #[inline]
    fn pop_into(&self, dst: &mut Vec<[f32; 2]>, max_frames: usize, local_gen: &mut u64) {
        let mut head = self.head.load(Ordering::Relaxed);
        let cur_gen = self.flush_gen.load(Ordering::Acquire);
        if cur_gen != *local_gen {
            let target = self.drop_until.load(Ordering::Acquire);
            let tail = self.tail.load(Ordering::Acquire);
            if target.wrapping_sub(head) <= RING_CAP && tail.wrapping_sub(target) <= RING_CAP {
                head = target;
                self.head.store(head, Ordering::Release);
            }
            dst.clear();
            *local_gen = cur_gen;
        }
        let tail = self.tail.load(Ordering::Acquire);
        let avail = tail.wrapping_sub(head);
        let take = avail.min(max_frames);
        if take == 0 {
            return;
        }
        for i in 0..take {
            // SAFETY: Producer published `[head .. tail)` with Release ordering and will not
            // overwrite these slots until `head` is advanced below with Release ordering.
            let f = unsafe { *self.buf[head.wrapping_add(i) & RING_MASK].get() };
            dst.push(f);
        }
        self.head.store(head.wrapping_add(take), Ordering::Release);
    }
}

/// Map linear UI volume slider `[0.0..=1.0]` to a natural perceptual gain curve.
/// Preserves exact `0.0` (silence) and exact `1.0` (bit-perfect unity in Exclusive Mode).
#[inline]
fn perceptual_gain(vol: f32, muted: bool) -> f32 {
    if muted || !vol.is_finite() || vol <= 1e-4 {
        0.0
    } else if vol >= 0.9999 {
        1.0
    } else {
        let v = vol.clamp(0.0, 1.0);
        v * v
    }
}

/// Custom `rodio::Source<Item = f32>` pulling stereo frames from the lock-free SPSC ring
/// in 512-frame batches with zero mutexes on the real-time audio callback thread.
pub struct BeatsAudioSource {
    ring: Arc<SpscAudioRing>,
    played_frames: Arc<AtomicU64>,
    analyzer: Arc<SharedAnalyzer>,
    sample_rate: u32,
    paused: Arc<AtomicBool>,
    exclusive_active: Arc<AtomicBool>,
    volume_bits: Arc<AtomicU32>,
    muted: Arc<AtomicBool>,
    consumer_ticks: Arc<AtomicU64>,
    fade_step: f32,
    fade_gain: f32,
    vol_step: f32,
    cur_vol_gain: f32,
    local_buf: Vec<[f32; 2]>,
    local_pos: usize,
    local_gen: u64,
    pending_r: Option<f32>,
    tap_accum: Vec<[f32; 2]>,
}

impl BeatsAudioSource {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        ring: Arc<SpscAudioRing>,
        played_frames: Arc<AtomicU64>,
        analyzer: Arc<SharedAnalyzer>,
        sample_rate: u32,
        paused: Arc<AtomicBool>,
        exclusive_active: Arc<AtomicBool>,
        volume_bits: Arc<AtomicU32>,
        muted: Arc<AtomicBool>,
        consumer_ticks: Arc<AtomicU64>,
        fade_pause_ms: u32,
    ) -> Self {
        let fade_samples = ((sample_rate as f32) * (fade_pause_ms.max(10) as f32 / 1000.0)).max(1.0);
        let vol_ramp_samples = ((sample_rate as f32) * 0.015).max(1.0);
        let init_vol = perceptual_gain(
            f32::from_bits(volume_bits.load(Ordering::Relaxed)),
            muted.load(Ordering::Relaxed),
        );
        // Any pending flush was already applied synchronously while stopped in `open_output`,
        // so align directly with current `flush_gen` to preserve queued frames on device switches.
        let initial_gen = ring.flush_gen.load(Ordering::Acquire);
        Self {
            ring,
            played_frames,
            analyzer,
            sample_rate,
            paused,
            exclusive_active,
            volume_bits,
            muted,
            consumer_ticks,
            fade_step: 1.0 / fade_samples,
            fade_gain: 0.0,
            vol_step: 1.0 / vol_ramp_samples,
            cur_vol_gain: init_vol,
            local_buf: Vec::with_capacity(AUDIO_CHUNK_FRAMES),
            local_pos: 0,
            local_gen: initial_gen,
            pending_r: None,
            tap_accum: Vec::with_capacity(256),
        }
    }

    #[inline]
    fn pop_frame(&mut self) -> Option<[f32; 2]> {
        let cur_gen = self.ring.flush_gen.load(Ordering::Acquire);
        if cur_gen != self.local_gen || self.local_pos >= self.local_buf.len() {
            self.local_buf.clear();
            self.local_pos = 0;
            self.ring.pop_into(&mut self.local_buf, AUDIO_CHUNK_FRAMES, &mut self.local_gen);
        }
        if self.local_pos < self.local_buf.len() {
            let f = self.local_buf[self.local_pos];
            self.local_pos += 1;
            Some(f)
        } else {
            None
        }
    }
}

impl Iterator for BeatsAudioSource {
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(r) = self.pending_r.take() {
            return Some(r);
        }

        self.consumer_ticks.fetch_add(1, Ordering::Relaxed);
        let is_paused = self.paused.load(Ordering::Relaxed);
        let target_gain = perceptual_gain(
            f32::from_bits(self.volume_bits.load(Ordering::Relaxed)),
            self.muted.load(Ordering::Relaxed),
        );
        if (self.cur_vol_gain - target_gain).abs() <= self.vol_step {
            self.cur_vol_gain = target_gain;
        } else if self.cur_vol_gain < target_gain {
            self.cur_vol_gain += self.vol_step;
        } else {
            self.cur_vol_gain -= self.vol_step;
        }

        let bit_perfect = self.exclusive_active.load(Ordering::Relaxed);
        let mut frame = [0.0_f32, 0.0_f32];
        if is_paused {
            self.ring.sync_flush(&mut self.local_buf, &mut self.local_pos, &mut self.local_gen);
            if bit_perfect {
                self.fade_gain = 0.0;
            } else {
                self.fade_gain = (self.fade_gain - self.fade_step).max(0.0);
                if self.fade_gain > 0.0 {
                    if let Some(f) = self.pop_frame() {
                        frame = [f[0] * self.fade_gain, f[1] * self.fade_gain];
                        self.played_frames.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        } else if bit_perfect {
            self.fade_gain = 1.0;
            if let Some(f) = self.pop_frame() {
                frame = f;
                self.played_frames.fetch_add(1, Ordering::Relaxed);
            }
        } else {
            self.fade_gain = (self.fade_gain + self.fade_step).min(1.0);
            if let Some(f) = self.pop_frame() {
                frame = [f[0] * self.fade_gain, f[1] * self.fade_gain];
                self.played_frames.fetch_add(1, Ordering::Relaxed);
            }
        }

        self.tap_accum.push(frame);
        if self.tap_accum.len() >= 256 {
            if let Ok(mut ring) = self.analyzer.ring.try_lock() {
                ring.push(&self.tap_accum);
            }
            self.tap_accum.clear();
        }

        let g = self.cur_vol_gain;
        let (l, r) = if (g - 1.0).abs() < 1e-6 {
            (frame[0], frame[1])
        } else {
            (frame[0] * g, frame[1] * g)
        };
        let l = if l.is_finite() { l } else { 0.0 };
        let r = if r.is_finite() { r } else { 0.0 };
        self.pending_r = Some(r);
        Some(l)
    }
}

impl Source for BeatsAudioSource {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        2
    }
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spsc_ring_push_pop_and_flush() {
        let ring = SpscAudioRing::new();
        let mut gen = ring.flush_gen.load(Ordering::Acquire);
        let input: Vec<[f32; 2]> = (0..1024).map(|i| [i as f32, -(i as f32)]).collect();
        assert_eq!(ring.push_slice(&input), 1024);
        assert_eq!(ring.len(), 1024);

        let mut out = Vec::new();
        ring.pop_into(&mut out, 512, &mut gen);
        assert_eq!(out.len(), 512);
        assert_eq!(out[0], [0.0, 0.0]);
        assert_eq!(out[511], [511.0, -511.0]);
        assert_eq!(ring.len(), 512);

        // Request lock-free flush and push new frames
        ring.request_flush();
        assert_eq!(ring.len(), 0);
        let fresh = [[42.0_f32, -42.0_f32]; 8];
        assert_eq!(ring.push_slice(&fresh), 8);
        assert_eq!(ring.len(), 8);

        out.clear();
        ring.pop_into(&mut out, 64, &mut gen);
        assert_eq!(out.len(), 8);
        assert_eq!(out[0], [42.0, -42.0]);
        assert_eq!(ring.len(), 0);
    }
}
