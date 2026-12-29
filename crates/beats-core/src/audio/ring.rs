//! Lock-free single-producer single-consumer (SPSC) stereo f32 audio ring buffer.
//! Shared between Windows WASAPI/Rodio and Android Oboe/AAudio output backends.
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// Power-of-two lock-free SPSC ring capacity: 262,144 stereo frames = 2.0 MB fixed RAM
/// (~5.9s at 44.1 kHz, ~5.5s at 48 kHz, ~2.7s at 96 kHz, ~1.36s at 192 kHz).
pub const RING_CAP: usize = 262_144;
const RING_MASK: usize = RING_CAP - 1;

pub struct SpscAudioRing {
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
    pub fn new() -> Self {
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

    #[inline]
    pub fn flush_gen(&self) -> u64 {
        self.flush_gen.load(Ordering::Acquire)
    }

    /// Approximate number of unplayed frames queued (called from producer thread).
    #[inline]
    pub fn len(&self) -> usize {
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

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Lock-free flush request (called from producer on Stop/Seek/Load).
    #[inline]
    pub fn request_flush(&self) {
        let tail = self.tail.load(Ordering::Relaxed);
        self.drop_until.store(tail, Ordering::Release);
        self.flush_gen.fetch_add(1, Ordering::Release);
    }

    /// Immediately advance `head` to `tail` when no consumer audio stream is running
    /// (e.g. Oboe output is closed while paused) so repeated seeks never fill the ring.
    ///
    /// # Contract
    /// Caller MUST guarantee that no consumer audio callback is concurrently executing
    /// (the output stream has been stopped/dropped). Calling this concurrently with a live
    /// consumer violates SPSC `head` ownership.
    #[inline]
    pub fn clear_when_stopped(&self) {
        let tail = self.tail.load(Ordering::Relaxed);
        self.drop_until.store(tail, Ordering::Release);
        self.head.store(tail, Ordering::Release);
        self.flush_gen.fetch_add(1, Ordering::Release);
    }

    /// Push stereo frames into the ring (producer thread only). Returns number of frames pushed.
    #[inline]
    pub fn push_slice(&self, frames: &[[f32; 2]]) -> usize {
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

    /// Apply any pending producer flush directly to `head` with zero allocations (safe while paused).
    #[inline]
    pub fn sync_flush_head(&self, local_gen: &mut u64) {
        let cur_gen = self.flush_gen.load(Ordering::Acquire);
        if cur_gen != *local_gen {
            let head = self.head.load(Ordering::Relaxed);
            let target = self.drop_until.load(Ordering::Acquire);
            let tail = self.tail.load(Ordering::Acquire);
            if target.wrapping_sub(head) <= RING_CAP && tail.wrapping_sub(target) <= RING_CAP {
                self.head.store(target, Ordering::Release);
            }
            *local_gen = cur_gen;
        }
    }

    /// Apply any pending producer flush immediately (safe to call even when paused).
    #[inline]
    pub fn sync_flush(&self, local_buf: &mut Vec<[f32; 2]>, local_pos: &mut usize, local_gen: &mut u64) {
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
    pub fn pop_into(&self, dst: &mut Vec<[f32; 2]>, max_frames: usize, local_gen: &mut u64) {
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

    /// Pop a single stereo frame if available (returns `None` on underrun) for zero-allocation
    /// real-time audio callbacks so underruns never falsely advance `played_frames`.
    #[inline]
    pub fn pop_stereo(&self, local_gen: &mut u64) -> Option<(f32, f32)> {
        let mut head = self.head.load(Ordering::Relaxed);
        let cur_gen = self.flush_gen.load(Ordering::Acquire);
        if cur_gen != *local_gen {
            let target = self.drop_until.load(Ordering::Acquire);
            let tail = self.tail.load(Ordering::Acquire);
            if target.wrapping_sub(head) <= RING_CAP && tail.wrapping_sub(target) <= RING_CAP {
                head = target;
                self.head.store(head, Ordering::Release);
            }
            *local_gen = cur_gen;
        }
        let tail = self.tail.load(Ordering::Acquire);
        if tail == head {
            return None;
        }
        // SAFETY: Producer published `[head .. tail)` with Release ordering.
        let f = unsafe { *self.buf[head & RING_MASK].get() };
        self.head.store(head.wrapping_add(1), Ordering::Release);
        Some((f[0], f[1]))
    }

    /// Pop a single stereo frame directly for zero-allocation real-time audio callbacks (e.g. Oboe).
    #[inline]
    pub fn pop_stereo_or_silence(&self, local_gen: &mut u64) -> (f32, f32) {
        self.pop_stereo(local_gen).unwrap_or((0.0, 0.0))
    }
}

impl Default for SpscAudioRing {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;

    #[test]
    fn empty_and_full_capacity_bounds() {
        let ring = SpscAudioRing::new();
        let mut local_gen = ring.flush_gen();
        assert!(ring.is_empty());
        assert_eq!(ring.len(), 0);
        assert_eq!(ring.pop_stereo(&mut local_gen), None);

        let batch = vec![[0.25_f32, -0.25_f32]; RING_CAP + 128];
        let pushed = ring.push_slice(&batch);
        assert_eq!(pushed, RING_CAP);
        assert_eq!(ring.len(), RING_CAP);
        assert!(!ring.is_empty());
        assert_eq!(ring.push_slice(&[[1.0, 1.0]]), 0);

        for _ in 0..RING_CAP {
            assert_eq!(ring.pop_stereo(&mut local_gen), Some((0.25, -0.25)));
        }
        assert!(ring.is_empty());
        assert_eq!(ring.pop_stereo(&mut local_gen), None);
    }

    #[test]
    fn wraparound_preserves_exact_fifo_order() {
        let ring = SpscAudioRing::new();
        let mut local_gen = ring.flush_gen();
        let total = RING_CAP * 3 + 1234;
        let chunk = 4096;
        let mut produced = 0usize;
        let mut consumed = 0usize;

        while consumed < total {
            let to_push = chunk.min(total - produced);
            if to_push > 0 {
                let frames: Vec<[f32; 2]> = (produced..produced + to_push)
                    .map(|i| [i as f32, -(i as f32)])
                    .collect();
                let n = ring.push_slice(&frames);
                produced += n;
            }
            for _ in 0..(chunk / 2) {
                if let Some((l, r)) = ring.pop_stereo(&mut local_gen) {
                    assert_eq!(l, consumed as f32);
                    assert_eq!(r, -(consumed as f32));
                    consumed += 1;
                } else {
                    break;
                }
            }
        }
        assert_eq!(produced, total);
        assert_eq!(consumed, total);
        assert!(ring.is_empty());
    }

    #[test]
    fn flush_during_push_and_sync_flush_head() {
        let ring = SpscAudioRing::new();
        let mut local_gen = ring.flush_gen();

        let pre: Vec<[f32; 2]> = (0..1024).map(|i| [i as f32, 0.0]).collect();
        assert_eq!(ring.push_slice(&pre), 1024);
        assert_eq!(ring.len(), 1024);

        ring.request_flush();
        assert_eq!(ring.len(), 0);
        ring.sync_flush_head(&mut local_gen);
        assert_eq!(ring.pop_stereo(&mut local_gen), None);

        let post: Vec<[f32; 2]> = (5000..5064).map(|i| [i as f32, 1.0]).collect();
        assert_eq!(ring.push_slice(&post), 64);
        for i in 5000..5064 {
            assert_eq!(ring.pop_stereo(&mut local_gen), Some((i as f32, 1.0)));
        }
        assert!(ring.is_empty());
    }

    #[test]
    fn clear_when_stopped_allows_repeated_seeks_while_paused() {
        let ring = SpscAudioRing::new();
        let seek_chunk = vec![[0.5_f32, 0.5_f32]; 100_000];
        // 10 seeks * 100k frames = 1,000,000 frames (> RING_CAP) with no consumer running
        for _ in 0..10 {
            ring.clear_when_stopped();
            assert_eq!(ring.push_slice(&seek_chunk), 100_000);
        }
        ring.clear_when_stopped();
        let final_frames = [[0.1_f32, -0.1_f32], [0.2_f32, -0.2_f32]];
        assert_eq!(ring.push_slice(&final_frames), 2);

        let mut local_gen = ring.flush_gen().wrapping_sub(1);
        ring.sync_flush_head(&mut local_gen);
        assert_eq!(ring.pop_stereo(&mut local_gen), Some((0.1, -0.1)));
        assert_eq!(ring.pop_stereo(&mut local_gen), Some((0.2, -0.2)));
        assert_eq!(ring.pop_stereo(&mut local_gen), None);
    }

    #[test]
    fn pop_into_flush_and_batch_read() {
        let ring = SpscAudioRing::new();
        let mut local_gen = ring.flush_gen();
        let frames: Vec<[f32; 2]> = (0..32).map(|i| [i as f32, 2.0]).collect();
        assert_eq!(ring.push_slice(&frames), 32);

        let mut out = Vec::new();
        ring.pop_into(&mut out, 10, &mut local_gen);
        assert_eq!(out.len(), 10);
        assert_eq!(out[9], [9.0, 2.0]);

        ring.request_flush();
        let fresh = [[99.0_f32, 99.0_f32]];
        assert_eq!(ring.push_slice(&fresh), 1);
        ring.pop_into(&mut out, 10, &mut local_gen);
        assert_eq!(out, vec![[99.0, 99.0]]);
    }

    #[test]
    fn two_thread_spsc_stress() {
        let ring = Arc::new(SpscAudioRing::new());
        let ring_prod = Arc::clone(&ring);
        let total_frames: usize = 500_000;

        let producer = thread::spawn(move || {
            let mut next = 1u32;
            let mut buf = Vec::with_capacity(512);
            while (next as usize) <= total_frames {
                buf.clear();
                for _ in 0..512 {
                    if (next as usize) > total_frames {
                        break;
                    }
                    let v = next as f32;
                    buf.push([v, -v]);
                    next += 1;
                }
                let mut offset = 0;
                while offset < buf.len() {
                    let pushed = ring_prod.push_slice(&buf[offset..]);
                    offset += pushed;
                    if offset < buf.len() {
                        thread::yield_now();
                    }
                }
                if next == 120_001 || next == 320_001 {
                    ring_prod.request_flush();
                }
            }
        });

        let mut local_gen = ring.flush_gen();
        let mut last_seen = 0.0_f32;
        let mut seen_final = false;
        while !seen_final {
            if let Some((l, r)) = ring.pop_stereo(&mut local_gen) {
                assert_eq!(l, -r, "stereo pair corruption detected");
                assert!(
                    l > last_seen,
                    "out-of-order frame detected: {l} <= {last_seen}"
                );
                last_seen = l;
                if l as usize == total_frames {
                    seen_final = true;
                }
            } else {
                thread::yield_now();
            }
        }
        producer.join().expect("producer thread panicked");
    }
}
