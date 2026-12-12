//! Real-time audio analysis: 4096-pt FFT spectrum, waveform, L/R VU meters,
//! EBU R128 / ITU-R BS.1770 LUFS (momentary, short-term, integrated), peak & DR.
use crate::audio::dsp::{Biquad, BiquadKind};
use std::sync::{Arc, Mutex};

pub struct AudioRing {
    buf: Vec<[f32; 2]>,
    write: usize,
}

impl AudioRing {
    pub fn new(size: usize) -> Self {
        Self {
            buf: vec![[0.0, 0.0]; size],
            write: 0,
        }
    }

    pub fn push(&mut self, frames: &[[f32; 2]]) {
        let size = self.buf.len();
        if frames.is_empty() || size == 0 {
            return;
        }
        let slice = if frames.len() >= size {
            &frames[frames.len() - size..]
        } else {
            frames
        };
        let end = self.write + slice.len();
        if end <= size {
            self.buf[self.write..end].copy_from_slice(slice);
        } else {
            let k = size - self.write;
            self.buf[self.write..].copy_from_slice(&slice[..k]);
            self.buf[..slice.len() - k].copy_from_slice(&slice[k..]);
        }
        self.write = end % size;
    }

    pub fn latest(&self, n: usize) -> Vec<[f32; 2]> {
        let size = self.buf.len();
        let count = n.min(size);
        let mut out = Vec::with_capacity(count);
        let start = (self.write + size - count) % size;
        for i in 0..count {
            out.push(self.buf[(start + i) % size]);
        }
        out
    }

    pub fn clear(&mut self) {
        for s in &mut self.buf {
            *s = [0.0, 0.0];
        }
    }

    /// Ultra-lightweight, zero-allocation 3-band (Low / Mid / High) energy estimator
    /// for the reactive 3-bar playing indicator in song/queue lists.
    pub fn mini_eq_bars(&self) -> [f32; 3] {
        let size = self.buf.len();
        if size == 0 {
            return [0.22, 0.34, 0.26];
        }
        let count = 256.min(size);
        let start = (self.write + size - count) % size;
        let mut lp_low = 0.0_f32;
        let mut lp_mid = 0.0_f32;
        let mut prev = 0.0_f32;
        let mut e_low = 0.0_f32;
        let mut e_mid = 0.0_f32;
        let mut e_high = 0.0_f32;

        for i in 0..count {
            let f = self.buf[(start + i) % size];
            let s = 0.5 * (f[0] + f[1]);
            lp_low += 0.06 * (s - lp_low);
            lp_mid += 0.30 * (s - lp_mid);
            let mid = lp_mid - lp_low;
            let high = s - prev;
            prev = s;
            e_low += lp_low * lp_low;
            e_mid += mid * mid;
            e_high += high * high;
        }
        let inv = 1.0 / (count as f32);
        let to_bar = |energy: f32, boost_db: f32| -> f32 {
            let rms = (energy * inv + 1e-10).sqrt();
            let db = 20.0 * rms.log10() + boost_db;
            ((db + 44.0) / 36.0).clamp(0.18, 1.0)
        };
        [
            to_bar(e_low, 4.0),
            to_bar(e_mid, 8.0),
            to_bar(e_high, 11.0),
        ]
    }
}

pub struct SpectrumAnalyzer;

impl SpectrumAnalyzer {
    pub fn new() -> Self {
        Self
    }


    pub fn levels(&self, ring: &AudioRing) -> ([f32; 2], [f32; 2]) {
        let frames = ring.latest(2048);
        if frames.is_empty() {
            return ([-90.0; 2], [-90.0; 2]);
        }
        let mut sum2 = [0.0_f64; 2];
        let mut peak = [0.0_f32; 2];
        for f in &frames {
            sum2[0] += (f[0] as f64) * (f[0] as f64);
            sum2[1] += (f[1] as f64) * (f[1] as f64);
            peak[0] = peak[0].max(f[0].abs());
            peak[1] = peak[1].max(f[1].abs());
        }
        let n = frames.len() as f64;
        let rms_db = [
            20.0 * ((sum2[0] / n + 1e-12).sqrt().log10()) as f32,
            20.0 * ((sum2[1] / n + 1e-12).sqrt().log10()) as f32,
        ];
        let pk_db = [
            20.0 * (peak[0] + 1e-9).log10(),
            20.0 * (peak[1] + 1e-9).log10(),
        ];
        (rms_db, pk_db)
    }
}

#[derive(Debug, Clone, Default)]
pub struct AnalysisSummary {
    pub lufs: Option<f64>,
    pub peak_db: Option<f64>,
    pub dr: Option<f64>,
}

pub struct LoudnessMeter {
    sr: u32,
    k_shelf: Biquad,
    k_hp: Biquad,
    sub_len: usize,
    acc_energy: f64,
    acc_count: usize,
    ms100: Vec<f64>,
    blocks: Vec<f64>,
    peak: f32,
    dr_win: usize,
    dr_count: usize,
    dr_sum2: [f64; 2],
    dr_cur_peak: [f32; 2],
    dr_rms: Vec<[f64; 2]>,
    dr_peak: Vec<[f64; 2]>,
    pub momentary: f64,
    pub short_term: f64,
    pub valid: bool,
}

impl LoudnessMeter {
    pub fn new(sr: u32) -> Self {
        let mut m = Self {
            sr: 44100,
            k_shelf: Biquad::design(BiquadKind::HighShelf, 1681.97, 44100.0, 4.0, 0.7071),
            k_hp: Biquad::design(BiquadKind::HighPass, 38.135, 44100.0, 0.0, 0.5003),
            sub_len: 4410,
            acc_energy: 0.0,
            acc_count: 0,
            ms100: Vec::new(),
            blocks: Vec::new(),
            peak: 0.0,
            dr_win: 44100 * 3,
            dr_count: 0,
            dr_sum2: [0.0; 2],
            dr_cur_peak: [0.0; 2],
            dr_rms: Vec::new(),
            dr_peak: Vec::new(),
            momentary: -70.0,
            short_term: -70.0,
            valid: true,
        };
        m.reset(sr);
        m
    }

    pub fn reset(&mut self, sr: u32) {
        let sr = sr.max(8000);
        self.sr = sr;
        self.k_shelf = Biquad::design(BiquadKind::HighShelf, 1681.97, sr as f64, 4.0, 0.7071);
        self.k_hp = Biquad::design(BiquadKind::HighPass, 38.135, sr as f64, 0.0, 0.5003);
        self.sub_len = (sr as usize / 10).max(1);
        self.acc_energy = 0.0;
        self.acc_count = 0;
        self.ms100.clear();
        self.blocks.clear();
        self.peak = 0.0;
        self.dr_win = (sr as usize * 3).max(1);
        self.dr_count = 0;
        self.dr_sum2 = [0.0; 2];
        self.dr_cur_peak = [0.0; 2];
        self.dr_rms.clear();
        self.dr_peak.clear();
        self.momentary = -70.0;
        self.short_term = -70.0;
        self.valid = true;
    }

    pub fn invalidate(&mut self) {
        self.valid = false;
    }

    pub fn push(&mut self, frames: &[[f32; 2]]) {
        for f in frames {
            self.peak = self.peak.max(f[0].abs()).max(f[1].abs());
            let y1 = self.k_shelf.process_frame([f[0] as f64, f[1] as f64]);
            let y2 = self.k_hp.process_frame(y1);
            self.acc_energy += y2[0] * y2[0] + y2[1] * y2[1];
            self.acc_count += 1;
            if self.acc_count >= self.sub_len {
                let mean = self.acc_energy / self.acc_count as f64;
                self.acc_energy = 0.0;
                self.acc_count = 0;
                self.ms100.push(mean);
                if self.ms100.len() >= 4 {
                    let z: f64 = self.ms100[self.ms100.len() - 4..].iter().sum::<f64>() / 4.0;
                    self.momentary = -0.691 + 10.0 * (z + 1e-12).log10();
                    self.blocks.push(z);
                }
                if self.ms100.len() >= 30 {
                    let z: f64 = self.ms100[self.ms100.len() - 30..].iter().sum::<f64>() / 30.0;
                    self.short_term = -0.691 + 10.0 * (z + 1e-12).log10();
                }
                if self.ms100.len() > 40 {
                    self.ms100.remove(0);
                }
            }

            // TT DR 3-second blocks
            self.dr_sum2[0] += (f[0] as f64) * (f[0] as f64);
            self.dr_sum2[1] += (f[1] as f64) * (f[1] as f64);
            self.dr_cur_peak[0] = self.dr_cur_peak[0].max(f[0].abs());
            self.dr_cur_peak[1] = self.dr_cur_peak[1].max(f[1].abs());
            self.dr_count += 1;
            if self.dr_count >= self.dr_win {
                let n = self.dr_count as f64;
                self.dr_rms.push([
                    (2.0 * self.dr_sum2[0] / n).sqrt(),
                    (2.0 * self.dr_sum2[1] / n).sqrt(),
                ]);
                self.dr_peak
                    .push([self.dr_cur_peak[0] as f64, self.dr_cur_peak[1] as f64]);
                self.dr_sum2 = [0.0; 2];
                self.dr_cur_peak = [0.0; 2];
                self.dr_count = 0;
            }
        }
    }

    pub fn integrated(&self) -> Option<f64> {
        let gated1: Vec<f64> = self
            .blocks
            .iter()
            .copied()
            .filter(|&b| -0.691 + 10.0 * (b + 1e-12).log10() > -70.0)
            .collect();
        if gated1.is_empty() {
            return None;
        }
        let mean1 = gated1.iter().sum::<f64>() / gated1.len() as f64;
        let rel = -0.691 + 10.0 * (mean1 + 1e-12).log10() - 10.0;
        let gated2: Vec<f64> = gated1
            .into_iter()
            .filter(|&b| -0.691 + 10.0 * (b + 1e-12).log10() > rel)
            .collect();
        if gated2.is_empty() {
            return None;
        }
        let mean2 = gated2.iter().sum::<f64>() / gated2.len() as f64;
        Some(-0.691 + 10.0 * (mean2 + 1e-12).log10())
    }

    pub fn peak_db(&self) -> Option<f64> {
        if self.peak > 0.0 {
            Some(20.0 * (self.peak as f64).log10())
        } else {
            None
        }
    }

    pub fn dr(&self) -> Option<f64> {
        if self.dr_rms.len() < 2 {
            return None;
        }
        let mut vals = Vec::new();
        for ch in 0..2 {
            let mut rs: Vec<f64> = self.dr_rms.iter().map(|r| r[ch]).collect();
            rs.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
            let top_n = ((rs.len() as f64 * 0.2).round() as usize).max(1);
            let rr = (rs[..top_n].iter().map(|v| v * v).sum::<f64>() / top_n as f64).sqrt();

            let mut ps: Vec<f64> = self.dr_peak.iter().map(|p| p[ch]).collect();
            ps.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
            let pk = if ps.len() > 1 { ps[1] } else { ps[0] };
            if rr > 0.0 && pk > 0.0 {
                vals.push(20.0 * (pk / rr).log10());
            }
        }
        if vals.is_empty() {
            None
        } else {
            Some(vals.iter().sum::<f64>() / vals.len() as f64)
        }
    }

    pub fn summary(&self) -> AnalysisSummary {
        AnalysisSummary {
            lufs: self.integrated(),
            peak_db: self.peak_db(),
            dr: self.dr(),
        }
    }
}

pub struct SharedAnalyzer {
    pub ring: Mutex<AudioRing>,
    pub loudness: Mutex<LoudnessMeter>,
    pub sample_rate: Mutex<u32>,
}

impl SharedAnalyzer {
    pub fn new() -> Self {
        Self {
            ring: Mutex::new(AudioRing::new(8192)),
            loudness: Mutex::new(LoudnessMeter::new(44100)),
            sample_rate: Mutex::new(44100),
        }
    }
}
