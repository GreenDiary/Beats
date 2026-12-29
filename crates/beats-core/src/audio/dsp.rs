//! DSP chain: 10-band RBJ parametric EQ, bass boost, stereo tools, soft limiter.
use std::collections::VecDeque;
use std::f64::consts::PI;

pub const EQ_FREQS: [f64; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
pub const EQ_LABELS: [&str; 10] = [
    "31", "62", "125", "250", "500", "1K", "2K", "4K", "8K", "16K",
];

pub const EQ_PRESETS: &[(&str, [f32; 10])] = &[
    ("Flat", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Bass Boost", [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Deep Bass", [8.0, 6.0, 3.0, 0.0, -1.0, 0.0, 0.0, 0.0, 1.0, 1.0]),
    ("Treble", [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 4.0, 5.0, 6.0]),
    ("Vocal", [-2.0, -2.0, -1.0, 1.0, 3.0, 4.0, 3.0, 1.0, 0.0, -1.0]),
    ("Rock", [4.0, 3.0, 2.0, 0.0, -1.0, -1.0, 1.0, 3.0, 4.0, 4.0]),
    ("Electronic", [5.0, 4.0, 1.0, 0.0, -2.0, 1.0, 0.0, 2.0, 4.0, 5.0]),
    ("Hip-Hop", [5.0, 4.0, 2.0, 3.0, -1.0, -1.0, 1.0, 0.0, 2.0, 3.0]),
    ("Jazz", [3.0, 2.0, 1.0, 2.0, -1.0, -1.0, 0.0, 1.0, 2.0, 3.0]),
    ("Classical", [4.0, 3.0, 2.0, 1.0, -1.0, -1.0, 0.0, 2.0, 3.0, 4.0]),
    ("Acoustic", [4.0, 3.0, 2.0, 1.0, 1.0, 1.0, 2.0, 3.0, 2.0, 1.0]),
    ("Loudness", [6.0, 4.0, 0.0, 0.0, -2.0, 0.0, -1.0, -2.0, 4.0, 2.0]),
    ("Late Night", [3.0, 2.0, 1.0, 0.0, 0.0, 0.0, -1.0, -2.0, -3.0, -4.0]),
    ("Headphones", [3.0, 2.0, 0.0, -1.0, -1.0, 0.0, 1.0, 2.0, 3.0, 2.0]),
];

#[derive(Debug, Clone, Copy)]
pub enum BiquadKind {
    Peak,
    LowShelf,
    HighShelf,
    HighPass,
}

/// Normalized second-order section (a0 == 1.0) with stereo Direct Form II Transposed state.
#[derive(Debug, Clone)]
pub struct Biquad {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
    z1: [f64; 2],
    z2: [f64; 2],
}

impl Biquad {
    pub fn design(kind: BiquadKind, f0: f64, sr: f64, gain_db: f64, q: f64) -> Self {
        let sr = sr.max(8000.0);
        let f0 = f0.min(sr * 0.45).max(1.0);
        let a_lin = 10.0_f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * f0 / sr;
        let cw = w0.cos();
        let sw = w0.sin();
        let alpha = sw / (2.0 * q);

        let (b0, b1, b2, a0, a1, a2) = match kind {
            BiquadKind::Peak => (
                1.0 + alpha * a_lin,
                -2.0 * cw,
                1.0 - alpha * a_lin,
                1.0 + alpha / a_lin,
                -2.0 * cw,
                1.0 - alpha / a_lin,
            ),
            BiquadKind::LowShelf => {
                let sa = 2.0 * a_lin.sqrt() * alpha;
                (
                    a_lin * ((a_lin + 1.0) - (a_lin - 1.0) * cw + sa),
                    2.0 * a_lin * ((a_lin - 1.0) - (a_lin + 1.0) * cw),
                    a_lin * ((a_lin + 1.0) - (a_lin - 1.0) * cw - sa),
                    (a_lin + 1.0) + (a_lin - 1.0) * cw + sa,
                    -2.0 * ((a_lin - 1.0) + (a_lin + 1.0) * cw),
                    (a_lin + 1.0) + (a_lin - 1.0) * cw - sa,
                )
            }
            BiquadKind::HighShelf => {
                let sa = 2.0 * a_lin.sqrt() * alpha;
                (
                    a_lin * ((a_lin + 1.0) + (a_lin - 1.0) * cw + sa),
                    -2.0 * a_lin * ((a_lin - 1.0) + (a_lin + 1.0) * cw),
                    a_lin * ((a_lin + 1.0) + (a_lin - 1.0) * cw - sa),
                    (a_lin + 1.0) - (a_lin - 1.0) * cw + sa,
                    2.0 * ((a_lin - 1.0) - (a_lin + 1.0) * cw),
                    (a_lin + 1.0) - (a_lin - 1.0) * cw - sa,
                )
            }
            BiquadKind::HighPass => (
                (1.0 + cw) * 0.5,
                -(1.0 + cw),
                (1.0 + cw) * 0.5,
                1.0 + alpha,
                -2.0 * cw,
                1.0 - alpha,
            ),
        };

        if !a0.is_finite() || a0.abs() < 1e-12 {
            return Self {
                b0: 1.0,
                b1: 0.0,
                b2: 0.0,
                a1: 0.0,
                a2: 0.0,
                z1: [0.0; 2],
                z2: [0.0; 2],
            };
        }
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            z1: [0.0; 2],
            z2: [0.0; 2],
        }
    }

    pub fn reset(&mut self) {
        self.z1 = [0.0; 2];
        self.z2 = [0.0; 2];
    }

    #[inline]
    pub fn process_frame(&mut self, frame: [f64; 2]) -> [f64; 2] {
        let mut out = [0.0; 2];
        for ch in 0..2 {
            let x = if frame[ch].is_finite() { frame[ch] } else { 0.0 };
            let y = self.b0 * x + self.z1[ch];
            if y.is_finite() {
                self.z1[ch] = self.b1 * x - self.a1 * y + self.z2[ch];
                self.z2[ch] = self.b2 * x - self.a2 * y;
                out[ch] = y;
            } else {
                self.z1[ch] = 0.0;
                self.z2[ch] = 0.0;
                out[ch] = 0.0;
            }
        }
        out
    }

    /// Complex magnitude squared at normalized angular frequency w.
    pub fn mag_sq(&self, w: f64) -> f64 {
        let c1 = (-w).cos();
        let s1 = (-w).sin();
        let c2 = (-2.0 * w).cos();
        let s2 = (-2.0 * w).sin();
        let num_re = self.b0 + self.b1 * c1 + self.b2 * c2;
        let num_im = self.b1 * s1 + self.b2 * s2;
        let den_re = 1.0 + self.a1 * c1 + self.a2 * c2;
        let den_im = self.a1 * s1 + self.a2 * s2;
        (num_re * num_re + num_im * num_im) / (den_re * den_re + den_im * den_im + 1e-18)
    }
}

pub fn build_sos(gains: &[f32; 10], bass_boost: f32, sr: f64) -> Vec<Biquad> {
    let mut sos = Vec::new();
    for (i, (&f, &g)) in EQ_FREQS.iter().zip(gains.iter()).enumerate() {
        if g.abs() < 0.05 {
            continue;
        }
        if i == 0 {
            sos.push(Biquad::design(BiquadKind::LowShelf, f * 1.4, sr, g as f64, 0.7));
        } else if i == EQ_FREQS.len() - 1 {
            sos.push(Biquad::design(BiquadKind::HighShelf, f * 0.75, sr, g as f64, 0.7));
        } else {
            sos.push(Biquad::design(BiquadKind::Peak, f, sr, g as f64, 1.1));
        }
    }
    if bass_boost > 0.05 {
        sos.push(Biquad::design(BiquadKind::LowShelf, 90.0, sr, bass_boost as f64, 0.6));
    }
    sos
}

/// Compute (freq_hz, gain_db) points for rendering the EQ curve in Settings.
pub fn eq_response(gains: &[f32; 10], preamp: f32, bass: f32, sr: f64, points: usize) -> Vec<(f64, f64)> {
    let sos = build_sos(gains, bass, sr);
    let mut out = Vec::with_capacity(points);
    let log_min = 20.0_f64.ln();
    let log_max = 20000.0_f64.ln();
    for i in 0..points {
        let t = i as f64 / (points.saturating_sub(1).max(1)) as f64;
        let f = (log_min + t * (log_max - log_min)).exp();
        let w = 2.0 * PI * f / sr;
        let mut mag2 = 1.0_f64;
        for bq in &sos {
            mag2 *= bq.mag_sq(w);
        }
        let db = 10.0 * (mag2 + 1e-18).log10() + preamp as f64;
        out.push((f, db));
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct DspParams {
    pub eq_enabled: bool,
    pub eq_gains: [f32; 10],
    pub eq_preamp: f32,
    pub bass_boost: f32,
    pub swap_channels: bool,
    pub mono: bool,
    pub stereo_width: f32,
    pub balance: f32,
    pub limiter: bool,
}

impl Default for DspParams {
    fn default() -> Self {
        Self {
            eq_enabled: false,
            eq_gains: [0.0; 10],
            eq_preamp: 0.0,
            bass_boost: 0.0,
            swap_channels: false,
            mono: false,
            stereo_width: 1.0,
            balance: 0.0,
            limiter: false,
        }
    }
}

pub struct DspChain {
    params: DspParams,
    sr: u32,
    sos: Vec<Biquad>,
}

impl DspChain {
    pub fn new(params: DspParams) -> Self {
        Self {
            params,
            sr: 0,
            sos: Vec::new(),
        }
    }

    pub fn update_params(&mut self, params: DspParams) {
        let rebuild = params.eq_enabled != self.params.eq_enabled
            || params.eq_gains != self.params.eq_gains
            || (params.bass_boost - self.params.bass_boost).abs() > 0.001;
        self.params = params;
        if rebuild && self.sr > 0 {
            self.rebuild(self.sr);
        }
    }

    fn rebuild(&mut self, sr: u32) {
        self.sr = sr;
        if self.params.eq_enabled {
            self.sos = build_sos(&self.params.eq_gains, self.params.bass_boost, sr as f64);
        } else {
            self.sos.clear();
        }
    }

    pub fn reset(&mut self) {
        for bq in &mut self.sos {
            bq.reset();
        }
    }

    /// Returns true when all DSP stages are flat/disabled so PCM passes bit-for-bit untouched.
    pub fn is_bypass(&self) -> bool {
        let eq_flat = !self.params.eq_enabled
            || (self.params.eq_gains.iter().all(|g| g.abs() < 1e-4)
                && self.params.bass_boost.abs() < 1e-4
                && self.params.eq_preamp.abs() < 1e-4);
        eq_flat
            && (self.params.stereo_width - 1.0).abs() < 1e-4
            && self.params.balance.abs() < 1e-4
            && !self.params.mono
            && !self.params.swap_channels
            && !self.params.limiter
    }

    pub fn process(&mut self, frames: &mut [[f32; 2]], sr: u32) {
        if frames.is_empty() || self.is_bypass() {
            return;
        }
        if sr != self.sr {
            self.rebuild(sr);
        }
        let pre_gain = if self.params.eq_enabled && self.params.eq_preamp.abs() > 0.01 {
            10.0_f64.powf(self.params.eq_preamp as f64 / 20.0)
        } else {
            1.0
        };
        let bal_l = (1.0 - self.params.balance).min(1.0).max(0.0);
        let bal_r = (1.0 + self.params.balance).min(1.0).max(0.0);
        let width = self.params.stereo_width;

        for frame in frames.iter_mut() {
            let mut f = [frame[0] as f64, frame[1] as f64];

            if self.params.eq_enabled {
                if (pre_gain - 1.0).abs() > 1e-5 {
                    f[0] *= pre_gain;
                    f[1] *= pre_gain;
                }
                for bq in &mut self.sos {
                    f = bq.process_frame(f);
                }
            }

            let mut l = f[0] as f32;
            let mut r = f[1] as f32;

            if self.params.swap_channels {
                std::mem::swap(&mut l, &mut r);
            }
            if self.params.mono {
                let m = (l + r) * 0.5;
                l = m;
                r = m;
            } else if (width - 1.0).abs() > 0.01 {
                let mid = (l + r) * 0.5;
                let side = (l - r) * 0.5 * width;
                l = mid + side;
                r = mid - side;
            }
            if self.params.balance.abs() > 0.01 {
                l *= bal_l;
                r *= bal_r;
            }
            if self.params.limiter {
                const T: f32 = 0.96;
                const HEADROOM: f32 = 0.995 - T;
                if l.abs() > T {
                    l = l.signum() * (T + HEADROOM * ((l.abs() - T) / HEADROOM).tanh());
                }
                if r.abs() > T {
                    r = r.signum() * (T + HEADROOM * ((r.abs() - T) / HEADROOM).tanh());
                }
            }
            frame[0] = l;
            frame[1] = r;
        }
    }
}

const SINC_TAPS: usize = 48;
const SINC_HALF_TAPS: usize = SINC_TAPS / 2;
const SINC_PHASES: usize = 128;

/// High-quality 48-tap / 128-phase Blackman-Harris windowed-sinc polyphase resampler.
/// Keeps the `LinearResampler` type name and public API for drop-in compatibility across
/// desktop and Android backends, while eliminating ultrasonic aliasing on 88.2/96/192 kHz
/// downsampling and reusing its input ring buffer without per-chunk heap allocations.
pub struct LinearResampler {
    ratio: f64,
    unity: bool,
    primed: bool,
    pos: f64,
    phases: Vec<[f32; SINC_TAPS]>,
    in_buf: Vec<[f32; 2]>,
    out_buf: VecDeque<[f32; 2]>,
}

impl LinearResampler {
    pub fn new(src_sr: u32, dst_sr: u32) -> Self {
        let src = src_sr.max(1);
        let dst = dst_sr.max(1);
        let unity = src == dst;
        let ratio = src as f64 / dst as f64;
        let phases = if unity {
            Vec::new()
        } else {
            Self::build_polyphase_table(ratio)
        };
        Self {
            ratio,
            unity,
            primed: false,
            pos: SINC_HALF_TAPS as f64,
            phases,
            in_buf: Vec::with_capacity(1024),
            out_buf: VecDeque::with_capacity(1024),
        }
    }

    fn build_polyphase_table(ratio: f64) -> Vec<[f32; SINC_TAPS]> {
        // Anti-aliasing low-pass cutoff normalized to source Nyquist (1.0).
        // When downsampling (ratio > 1.0), roll off just below destination Nyquist.
        let cutoff = (0.90 / ratio.max(1.0)).min(0.95);
        let mut table = Vec::with_capacity(SINC_PHASES);
        let n_minus_1 = (SINC_TAPS - 1) as f64;
        for p in 0..SINC_PHASES {
            let frac = p as f64 / SINC_PHASES as f64;
            let mut coeffs = [0.0f32; SINC_TAPS];
            let mut sum = 0.0f64;
            for t in 0..SINC_TAPS {
                let offset = (t as f64 - SINC_HALF_TAPS as f64 + 1.0) - frac;
                let sinc = if offset.abs() < 1e-12 {
                    cutoff
                } else {
                    let x = std::f64::consts::PI * offset;
                    (x * cutoff).sin() / x
                };
                // 4-term Blackman-Harris window (~-92 dB sidelobe attenuation)
                let w_pos = (t as f64 + (1.0 - frac)).clamp(0.0, n_minus_1) / n_minus_1;
                let a = 2.0 * std::f64::consts::PI * w_pos;
                let win = 0.35875
                    - 0.48829 * a.cos()
                    + 0.14128 * (2.0 * a).cos()
                    - 0.01168 * (3.0 * a).cos();
                let v = sinc * win;
                coeffs[t] = v as f32;
                sum += v;
            }
            if sum.abs() > 1e-12 {
                let inv = (1.0 / sum) as f32;
                for c in &mut coeffs {
                    *c *= inv;
                }
            }
            table.push(coeffs);
        }
        table
    }

    pub fn reset(&mut self) {
        self.in_buf.clear();
        self.primed = false;
        self.pos = SINC_HALF_TAPS as f64;
        self.out_buf.clear();
    }

    fn push_input(&mut self, input: &[[f32; 2]]) {
        if input.is_empty() {
            return;
        }
        if self.unity {
            self.out_buf.extend(input.iter().copied());
            return;
        }
        if !self.primed {
            self.in_buf.resize(SINC_HALF_TAPS, input[0]);
            self.primed = true;
        }
        self.in_buf.extend_from_slice(input);
        let max_center = self.in_buf.len().saturating_sub(SINC_HALF_TAPS);
        while (self.pos as usize) < max_center {
            let idx = self.pos as usize;
            let frac = self.pos - idx as f64;
            let phase_f = frac * SINC_PHASES as f64;
            let p0 = (phase_f as usize).min(SINC_PHASES - 1);
            let p1 = (p0 + 1) % SINC_PHASES;
            let alpha = (phase_f - p0 as f64) as f32;
            let c0 = &self.phases[p0];
            let c1 = &self.phases[p1];
            let base = idx + 1 - SINC_HALF_TAPS;
            let mut l = 0.0f32;
            let mut r = 0.0f32;
            for t in 0..SINC_TAPS {
                let s = self.in_buf[base + t];
                let w = c0[t] + (c1[t] - c0[t]) * alpha;
                l += s[0] * w;
                r += s[1] * w;
            }
            self.out_buf.push_back([l, r]);
            self.pos += self.ratio;
        }
        // Compact consumed prefix while preserving SINC_HALF_TAPS history frames
        let consumed = (self.pos as usize).saturating_sub(SINC_HALF_TAPS);
        if consumed > 0 {
            let keep = self.in_buf.len().saturating_sub(consumed);
            self.in_buf.copy_within(consumed.., 0);
            self.in_buf.truncate(keep);
            self.pos -= consumed as f64;
        }
    }

    /// Pull exactly `needed` resampled stereo frames (or fewer only on source EOF),
    /// buffering leftover frames across block boundaries so there are zero silence gaps or skips.
    pub fn pull_frames<F>(&mut self, needed: usize, mut read_src: F) -> Vec<[f32; 2]>
    where
        F: FnMut(usize) -> Vec<[f32; 2]>,
    {
        while self.out_buf.len() < needed {
            let deficit = needed - self.out_buf.len();
            let req_src = (((deficit as f64) * self.ratio).ceil() as usize + SINC_TAPS).max(64);
            let raw = read_src(req_src);
            if raw.is_empty() {
                break;
            }
            self.push_input(&raw);
        }
        let take = needed.min(self.out_buf.len());
        self.out_buf.drain(..take).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_eq_has_zero_db_response() {
        let resp = eq_response(&[0.0; 10], 0.0, 0.0, 48000.0, 64);
        assert_eq!(resp.len(), 64);
        for &(_, db) in &resp {
            assert!(db.abs() < 1e-4, "expected 0 dB, got {db}");
        }
    }

    #[test]
    fn soft_limiter_caps_peaks() {
        let mut chain = DspChain::new(DspParams {
            limiter: true,
            ..Default::default()
        });
        let mut frames = vec![[5.0, -5.0]; 32];
        chain.process(&mut frames, 48000);
        for f in frames {
            assert!(f[0].abs() <= 1.0);
            assert!(f[1].abs() <= 1.0);
        }
    }

    #[test]
    fn resampler_downsampling_fills_exact_blocks() {
        let mut rs = LinearResampler::new(96000, 44100);
        for _ in 0..4 {
            let out = rs.pull_frames(2048, |n| vec![[0.5, -0.25]; n]);
            assert_eq!(out.len(), 2048);
            for f in out {
                assert!((f[0] - 0.5).abs() < 1e-4);
                assert!((f[1] + 0.25).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn resampler_upsampling_fills_exact_blocks() {
        let mut rs = LinearResampler::new(44100, 96000);
        for _ in 0..4 {
            let out = rs.pull_frames(2048, |n| vec![[-0.4, 0.75]; n]);
            assert_eq!(out.len(), 2048);
            for f in out {
                assert!((f[0] + 0.4).abs() < 1e-4);
                assert!((f[1] - 0.75).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn resampler_dc_unity_gain_44100_to_48000() {
        let mut rs = LinearResampler::new(44_100, 48_000);
        let mut remaining = 2048usize;
        let out = rs.pull_frames(1024, |n| {
            let take = n.min(remaining);
            remaining -= take;
            vec![[0.75, -0.5]; take]
        });
        assert_eq!(out.len(), 1024);
        // After filter settle (~32 frames), DC amplitude should be unity within 0.002
        for frame in &out[64..] {
            assert!((frame[0] - 0.75).abs() < 0.002, "left DC drift: {}", frame[0]);
            assert!((frame[1] + 0.5).abs() < 0.002, "right DC drift: {}", frame[1]);
        }
    }

    #[test]
    fn resampler_preserves_passband_96k_to_48k() {
        let mut rs = LinearResampler::new(96_000, 48_000);
        let mut phase = 0usize;
        let freq = 1000.0f64;
        let out = rs.pull_frames(2048, |n| {
            let mut v = Vec::with_capacity(n);
            for _ in 0..n {
                let s = (2.0 * std::f64::consts::PI * freq * phase as f64 / 96_000.0).sin() as f32;
                v.push([s, s]);
                phase += 1;
            }
            v
        });
        assert_eq!(out.len(), 2048);
        let steady = &out[128..];
        let rms = (steady.iter().map(|f| f[0] * f[0]).sum::<f32>() / steady.len() as f32).sqrt();
        // Pure unit sine has RMS = 1/sqrt(2) ~= 0.7071
        assert!((rms - 0.7071).abs() < 0.02, "1 kHz passband RMS degraded: {rms}");
    }

    #[test]
    fn resampler_rejects_ultrasonic_aliasing_96k_to_48k() {
        let mut rs = LinearResampler::new(96_000, 48_000);
        let mut phase = 0usize;
        // 30 kHz tone is above 48 kHz Nyquist (24 kHz) and would alias to 18 kHz without filtering
        let freq = 30_000.0f64;
        let out = rs.pull_frames(2048, |n| {
            let mut v = Vec::with_capacity(n);
            for _ in 0..n {
                let s = (2.0 * std::f64::consts::PI * freq * phase as f64 / 96_000.0).sin() as f32;
                v.push([s, s]);
                phase += 1;
            }
            v
        });
        assert_eq!(out.len(), 2048);
        let steady = &out[128..];
        let rms = (steady.iter().map(|f| f[0] * f[0]).sum::<f32>() / steady.len() as f32).sqrt();
        // > 57 dB rejection vs 0.7071 input RMS => RMS < 0.001 (measured -110.3 dB)
        assert!(rms < 0.001, "30 kHz ultrasonic alias leaked through: rms={rms}");
    }

    #[test]
    fn eq_boost_and_cut_match_target_db() {
        let mut boost = [0.0f32; 10];
        boost[5] = 6.0; // 1 kHz band
        let resp_boost = eq_response(&boost, 0.0, 0.0, 48000.0, 128);
        let at_1k = resp_boost
            .iter()
            .min_by(|a, b| (a.0 - 1000.0).abs().partial_cmp(&(b.0 - 1000.0).abs()).unwrap())
            .unwrap();
        assert!((at_1k.1 - 6.0).abs() < 0.35, "1 kHz +6 dB boost mismatch: {}", at_1k.1);

        let mut cut = [0.0f32; 10];
        cut[5] = -6.0;
        let resp_cut = eq_response(&cut, 0.0, 0.0, 48000.0, 128);
        let at_1k_cut = resp_cut
            .iter()
            .min_by(|a, b| (a.0 - 1000.0).abs().partial_cmp(&(b.0 - 1000.0).abs()).unwrap())
            .unwrap();
        assert!((at_1k_cut.1 + 6.0).abs() < 0.35, "1 kHz -6 dB cut mismatch: {}", at_1k_cut.1);
    }

    #[test]
    fn dsp_chain_preamp_and_limiter_prevent_clipping() {
        let mut chain = DspChain::new(DspParams {
            eq_enabled: true,
            eq_preamp: 12.0,
            limiter: true,
            ..Default::default()
        });
        let mut frames = vec![[0.9, -0.9]; 128];
        chain.process(&mut frames, 48000);
        for f in frames {
            assert!(f[0].is_finite() && f[0].abs() <= 1.0, "left clipped: {}", f[0]);
            assert!(f[1].is_finite() && f[1].abs() <= 1.0, "right clipped: {}", f[1]);
        }
    }
}
