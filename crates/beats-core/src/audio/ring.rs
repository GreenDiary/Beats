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
