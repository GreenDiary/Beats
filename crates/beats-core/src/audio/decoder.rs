//! Multi-format audio decoder: Symphonia native decoding + FFmpeg subprocess pipe fallback.
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;
#[cfg(feature = "desktop-subprocesses")]
use std::process::{Child, ChildStderr, ChildStdout, Command, ExitStatus, Stdio};
#[cfg(feature = "desktop-subprocesses")]
use std::sync::{Arc, Mutex};
#[cfg(feature = "desktop-subprocesses")]
use std::thread;
#[cfg(feature = "desktop-subprocesses")]
use std::time::Duration;
use symphonia::core::audio::{Channels, SampleBuffer};
use symphonia::core::codecs::{
    CodecParameters, Decoder, DecoderOptions, CODEC_TYPE_AAC, CODEC_TYPE_NULL, CODEC_TYPE_OPUS,
    CODEC_TYPE_VORBIS,
};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, Packet, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::{Limit, MetadataOptions};
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

#[derive(Debug, Clone, Default)]
pub struct StreamFormat {
    pub codec: String,
    pub sample_rate: u32,
    pub bit_depth: u32,
    pub channels: u16,
    #[allow(dead_code)]
    pub bitrate: u32,
    pub duration: f64,
    pub lossless: bool,
}

pub trait AudioDecoder: Send {
    fn format(&self) -> StreamFormat;
    fn read_frames(&mut self, max_frames: usize) -> Vec<[f32; 2]>;
    fn seek(&mut self, seconds: f64) -> Result<(), String>;
    /// Returns `Some(reason)` if the decoder terminated due to an error (e.g. network drop or HTTP 403)
    /// rather than reaching a clean natural end-of-stream.
    fn failure_reason(&mut self) -> Option<String> {
        None
    }
}

enum InnerDecoder {
    Symphonia(Box<dyn Decoder>),
    Opus {
        dec: opus_pure::OpusDecoder,
        channels: usize,
        gain_lin: f32,
        skip_remaining: usize,
        pcm: Vec<f32>,
    },
    OpusMultiStream {
        dec: opus_pure::OpusMSDecoder,
        channels: usize,
        gain_lin: f32,
        skip_remaining: usize,
        pcm: Vec<f32>,
    },
}

#[inline]
fn sanitize_sample(s: f32) -> f32 {
    if s.is_finite() {
        s.clamp(-4.0, 4.0)
    } else {
        0.0
    }
}

/// Transparent C1-continuous soft-knee peak limiter for multi-channel downmixes:
/// 100% linear (bit-transparent) below 0.88 (-1.1 dBFS), smoothly saturating rare
/// simultaneous multi-channel transients into [0.88, 0.995] with zero hard clipping.
#[inline]
fn soft_limit_downmix(s: f32) -> f32 {
    let s = sanitize_sample(s);
    const KNEE: f32 = 0.88;
    const HEADROOM: f32 = 0.115;
    let a = s.abs();
    if a <= KNEE {
        s
    } else {
        let over = (a - KNEE) / HEADROOM;
        s.signum() * (KNEE + HEADROOM * over.tanh())
    }
}

/// Un-attenuated ITU-R BS.775 / FFmpeg `-ac 2` stereo downmix for RFC 7845 Mapping Family 1
/// (Vorbis channel order). Matches 2-channel stereo perceived loudness on 5.1/6.1/7.1 surround
/// masters (+3.01 dB over RMS-attenuated downmix on 5.1) while `soft_limit_downmix` transparently
/// protects rare simultaneous multi-channel transients from clipping.
///   1ch: [M]
///   2ch: [FL, FR]
///   3ch: [FL, FC, FR]
///   4ch: [FL, FR, RL, RR]
///   5ch: [FL, FC, FR, RL, RR]
///   6ch (5.1): [FL, FC, FR, RL, RR, LFE]
///   7ch (6.1): [FL, FC, FR, SL, SR, BC, LFE]
///   8ch (7.1): [FL, FC, FR, SL, SR, RL, RR, LFE]
#[inline]
fn downmix_vorbis_order_to_stereo(frame: &[f32], gain: f32) -> [f32; 2] {
    const SQRT_HALF: f32 = 0.707_106_78;
    match frame.len() {
        0 => [0.0, 0.0],
        1 => {
            let v = sanitize_sample(frame[0] * gain);
            [v, v]
        }
        2 => [sanitize_sample(frame[0] * gain), sanitize_sample(frame[1] * gain)],
        3 => {
            // FL, FC, FR
            let c = frame[1] * SQRT_HALF;
            [
                soft_limit_downmix((frame[0] + c) * gain),
                soft_limit_downmix((frame[2] + c) * gain),
            ]
        }
        4 => {
            // FL, FR, RL, RR
            [
                soft_limit_downmix((frame[0] + frame[2] * SQRT_HALF) * gain),
                soft_limit_downmix((frame[1] + frame[3] * SQRT_HALF) * gain),
            ]
        }
        5 | 6 => {
            // 5.0: FL, FC, FR, RL, RR | 5.1: FL, FC, FR, RL, RR, LFE (LFE excluded per BS.775)
            let c = frame[1] * SQRT_HALF;
            [
                soft_limit_downmix((frame[0] + c + frame[3] * SQRT_HALF) * gain),
                soft_limit_downmix((frame[2] + c + frame[4] * SQRT_HALF) * gain),
            ]
        }
        7 => {
            // 6.1: FL, FC, FR, SL, SR, BC, LFE
            let c = frame[1] * SQRT_HALF;
            let bc = frame[5] * 0.5;
            [
                soft_limit_downmix((frame[0] + c + frame[3] * SQRT_HALF + bc) * gain),
                soft_limit_downmix((frame[2] + c + frame[4] * SQRT_HALF + bc) * gain),
            ]
        }
        _ => {
            // 7.1+: FL, FC, FR, SL, SR, RL, RR, LFE (0.5 per surround pair keeps 7.1 == 5.1 energy)
            let c = frame[1] * SQRT_HALF;
            [
                soft_limit_downmix((frame[0] + c + (frame[3] + frame[5]) * 0.5) * gain),
                soft_limit_downmix((frame[2] + c + (frame[4] + frame[6]) * 0.5) * gain),
            ]
        }
    }
}

/// Build normalized ITU-R BS.775 stereo downmix weights for Symphonia's ascending-bit channel order.
/// Accurately handles arbitrary channel masks (2.1, 3.0, 3.1, 4.0, 5.0, 5.1 rear/side, 6.1, 7.1, Atmos).
fn build_symphonia_downmix_weights(channels: Channels, ch_count: usize) -> Vec<[f32; 2]> {
    const SQRT_HALF: f32 = 0.707_106_78;
    const HALF_SQRT_HALF: f32 = 0.353_553_39;
    let mut weights: Vec<[f32; 2]> = Vec::with_capacity(ch_count);

    if channels.count() == ch_count && ch_count > 0 {
        for ch_flag in channels.iter() {
            let w = match ch_flag {
                Channels::FRONT_LEFT => [1.0, 0.0],
                Channels::FRONT_RIGHT => [0.0, 1.0],
                Channels::FRONT_CENTRE => [SQRT_HALF, SQRT_HALF],
                Channels::LFE1 | Channels::LFE2 => [0.0, 0.0],
                Channels::REAR_LEFT | Channels::SIDE_LEFT => [SQRT_HALF, 0.0],
                Channels::REAR_RIGHT | Channels::SIDE_RIGHT => [0.0, SQRT_HALF],
                Channels::REAR_CENTRE => [HALF_SQRT_HALF, HALF_SQRT_HALF],
                Channels::FRONT_LEFT_CENTRE => [SQRT_HALF, HALF_SQRT_HALF],
                Channels::FRONT_RIGHT_CENTRE => [HALF_SQRT_HALF, SQRT_HALF],
                Channels::TOP_FRONT_LEFT | Channels::TOP_REAR_LEFT => [HALF_SQRT_HALF, 0.0],
                Channels::TOP_FRONT_RIGHT | Channels::TOP_REAR_RIGHT => [0.0, HALF_SQRT_HALF],
                Channels::TOP_CENTRE | Channels::TOP_FRONT_CENTRE | Channels::TOP_REAR_CENTRE => {
                    [HALF_SQRT_HALF, HALF_SQRT_HALF]
                }
                _ => [HALF_SQRT_HALF, HALF_SQRT_HALF],
            };
            weights.push(w);
        }
    } else {
        // Fallback for containers with an empty/mismatched channel mask: assume SMPTE/WAV order.
        for idx in 0..ch_count {
            let w = match (ch_count, idx) {
                (1, 0) => [1.0, 1.0],
                (_, 0) => [1.0, 0.0],
                (_, 1) => [0.0, 1.0],
                (3, 2) => [SQRT_HALF, SQRT_HALF],          // L, R, C
                (4, 2) => [SQRT_HALF, 0.0],                // FL, FR, BL, BR
                (4, 3) => [0.0, SQRT_HALF],
                (5, 2) => [SQRT_HALF, SQRT_HALF],          // FL, FR, FC, BL, BR
                (5, 3) => [SQRT_HALF, 0.0],
                (5, 4) => [0.0, SQRT_HALF],
                (_, 2) => [SQRT_HALF, SQRT_HALF],          // 5.1/7.1 FC
                (_, 3) => [0.0, 0.0],                      // 5.1/7.1 LFE
                (_, 4) | (_, 6) => [SQRT_HALF, 0.0],       // BL / SL
                (_, 5) | (_, 7) => [0.0, SQRT_HALF],       // BR / SR
                _ => [HALF_SQRT_HALF, HALF_SQRT_HALF],
            };
            weights.push(w);
        }
    }

    // Match un-attenuated ITU-R BS.775 / FFmpeg `-ac 2` loudness (target RMS <= sqrt(2.0) = 1.4142)
    // so 5.1/6.1/7.1 tracks match 2-channel stereo perceived loudness without attenuation, while
    // `soft_limit_downmix` caps rare simultaneous peaks cleanly below 0 dBFS.
    const SURROUND_RMS_CEIL: f32 = 1.414_213_6; // sqrt(2.0): exact un-attenuated 5.1 BS.775 energy
    let rms_l: f32 = weights.iter().map(|w| w[0] * w[0]).sum::<f32>().sqrt();
    let rms_r: f32 = weights.iter().map(|w| w[1] * w[1]).sum::<f32>().sqrt();
    let max_rms = rms_l.max(rms_r);
    if max_rms > SURROUND_RMS_CEIL {
        let inv = SURROUND_RMS_CEIL / max_rms;
        for w in &mut weights {
            w[0] *= inv;
            w[1] *= inv;
        }
    }
    weights
}


/// A seekable `MediaSource` slice starting at a non-zero byte offset inside a `File`.
/// Used to rescue containers (Ogg/Opus, FLAC, WAV, MP4, Matroska) that have prepended
/// ID3v2 tags or garbage bytes before the real container magic header.
struct SeekOffsetFile {
    file: File,
    base: u64,
    len: u64,
    pos: u64,
}

impl SeekOffsetFile {
    fn new(mut file: File, base: u64) -> std::io::Result<Self> {
        let total = file.metadata()?.len();
        let clamped_base = base.min(total);
        let len = total.saturating_sub(clamped_base);
        file.seek(SeekFrom::Start(clamped_base))?;
        Ok(Self {
            file,
            base: clamped_base,
            len,
            pos: 0,
        })
    }
}

impl Read for SeekOffsetFile {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.file.read(buf)?;
        self.pos = self.pos.saturating_add(n as u64);
        Ok(n)
    }
}

impl Seek for SeekOffsetFile {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let target: i128 = match pos {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::Current(d) => self.pos as i128 + d as i128,
            SeekFrom::End(d) => self.len as i128 + d as i128,
        };
        if target < 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "seek before start of container slice",
            ));
        }
        let rel = (target as u64).min(self.len);
        self.file.seek(SeekFrom::Start(self.base + rel))?;
        self.pos = rel;
        Ok(rel)
    }
}

impl MediaSource for SeekOffsetFile {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

fn find_magic_in_slice(buf: &[u8]) -> Option<usize> {
    if buf.len() < 4 {
        return None;
    }
    for i in 0..=buf.len() - 4 {
        let w = &buf[i..i + 4];
        if w == b"OggS"
            || w == b"fLaC"
            || w == b"RIFF"
            || w == b"FORM"
            || w == [0x1A, 0x45, 0xDF, 0xA3]
        {
            return Some(i);
        }
        if i >= 4 && w == b"ftyp" {
            return Some(i - 4);
        }
    }
    None
}

/// Scans past prepended ID3v2 tags or leading garbage bytes to locate the first
/// container magic signature (`OggS`, `fLaC`, `RIFF`, `FORM`, EBML, or MP4 `ftyp`).
/// Returns `Some(offset)` only when `offset > 0`.
fn find_container_magic_offset(file: &mut File) -> Option<u64> {
    file.seek(SeekFrom::Start(0)).ok()?;
    let mut hdr = [0u8; 10];
    let n = file.read(&mut hdr).ok()?;
    if n < 10 {
        return None;
    }
    let mut scan_start: u64 = 0;
    if &hdr[0..3] == b"ID3" && hdr[3] < 0xFF && hdr[4] < 0xFF {
        let syncsafe = (((hdr[6] & 0x7F) as u64) << 21)
            | (((hdr[7] & 0x7F) as u64) << 14)
            | (((hdr[8] & 0x7F) as u64) << 7)
            | ((hdr[9] & 0x7F) as u64);
        let footer = if (hdr[5] & 0x10) != 0 { 10 } else { 0 };
        scan_start = 10 + syncsafe + footer;
    }
    let scan_len: usize = if scan_start > 0 { 65_536 } else { 262_144 };
    file.seek(SeekFrom::Start(scan_start)).ok()?;
    let mut buf = vec![0u8; scan_len];
    let mut filled = 0usize;
    while filled < scan_len {
        match file.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(k) => filled += k,
            Err(_) => break,
        }
    }
    let rel = find_magic_in_slice(&buf[..filled])?;
    let abs = scan_start + rel as u64;
    if abs > 0 { Some(abs) } else { None }
}

/// Parses Opus extradata from either an Ogg `OpusHead` (RFC 7845) or an MP4 `dOps` atom.
/// Intentionally does NOT apply negative R128 `output_gain` attenuation so Opus tracks
/// play at full native loudness (matching Musicolet / Android MediaCodec) unless the user
/// explicitly enables ReplayGain / Smart LUFS leveling.
fn parse_opus_extra_data(extra: &[u8], default_ch: usize, default_pre_skip: usize) -> (usize, usize, f32, u8) {
    let mut opus_ch = default_ch.clamp(1, 8);
    let mut pre_skip = default_pre_skip;
    let mut gain_lin = 1.0_f32;
    let mut mapping_family: u8 = if opus_ch > 2 { 1 } else { 0 };

    if extra.len() >= 19 && &extra[0..8] == b"OpusHead" {
        opus_ch = (extra[9] as usize).clamp(1, 8);
        pre_skip = u16::from_le_bytes([extra[10], extra[11]]) as usize;
        let gain_q78 = i16::from_le_bytes([extra[16], extra[17]]) as f32;
        if gain_q78 > 0.0 {
            let db = (gain_q78 / 256.0).min(6.0);
            gain_lin = 10.0_f32.powf(db / 20.0);
        }
        mapping_family = extra[18];
    } else if extra.len() >= 11 && extra[0] == 0 {
        // ISOBMFF MP4 `dOps` box payload (version 0, big-endian)
        opus_ch = (extra[1] as usize).clamp(1, 8);
        pre_skip = u16::from_be_bytes([extra[2], extra[3]]) as usize;
        let gain_q78 = i16::from_be_bytes([extra[8], extra[9]]) as f32;
        if gain_q78 > 0.0 {
            let db = (gain_q78 / 256.0).min(6.0);
            gain_lin = 10.0_f32.powf(db / 20.0);
        }
        mapping_family = extra[10];
    }
    (opus_ch, pre_skip, gain_lin, mapping_family)
}

/// Compact MSB-first bit reader for ISO/IEC 14496-3 `AudioSpecificConfig` parsing.
struct AscBitReader<'a> {
    data: &'a [u8],
    bit_pos: usize,
}

impl<'a> AscBitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, bit_pos: 0 }
    }

    fn bits_left(&self) -> usize {
        self.data.len().saturating_mul(8).saturating_sub(self.bit_pos)
    }

    fn read_bits(&mut self, n: usize) -> Option<u32> {
        if n == 0 {
            return Some(0);
        }
        if n > 32 || self.bits_left() < n {
            return None;
        }
        let mut val = 0u32;
        for _ in 0..n {
            let byte = self.data[self.bit_pos >> 3];
            let shift = 7 - (self.bit_pos & 7);
            val = (val << 1) | u32::from((byte >> shift) & 1);
            self.bit_pos += 1;
        }
        Some(val)
    }

    fn read_aot(&mut self) -> Option<u32> {
        let aot = self.read_bits(5)?;
        if aot == 31 {
            Some(32 + self.read_bits(6)?)
        } else {
            Some(aot)
        }
    }
}

/// Detects HE-AAC v1 (SBR) or HE-AAC v2 (PS) from an ISO/IEC 14496-3 `AudioSpecificConfig`
/// (`esds` / `CodecPrivate` extra_data):
/// - Explicit hierarchical signaling: `audioObjectType == 5` (SBR) or `29` (PS)
/// - Explicit backward-compatible signaling: `syncExtensionType == 0x2b7` with
///   `extensionAudioObjectType == 5` (`sbrPresentFlag == 1`) or `29` (PS), or
///   `syncExtensionType == 0x548` (`psPresentFlag == 1`).
fn is_he_aac_audio_specific_config(extra: &[u8]) -> bool {
    if extra.len() < 2 {
        return false;
    }
    let mut br = AscBitReader::new(extra);
    let Some(aot) = br.read_aot() else {
        return false;
    };
    if aot == 5 || aot == 29 {
        return true;
    }
    let Some(sf_idx) = br.read_bits(4) else {
        return false;
    };
    if sf_idx == 0xF && br.read_bits(24).is_none() {
        return false;
    }
    let Some(ch_cfg) = br.read_bits(4) else {
        return false;
    };

    // GASpecificConfig precedes optional explicit backward-compatible SBR/PS extensions.
    if matches!(aot, 1 | 2 | 3 | 4 | 6 | 7 | 17 | 19 | 20 | 21 | 22 | 23) {
        if br.read_bits(1).is_none() {
            return false;
        }
        let Some(depends_on_core) = br.read_bits(1) else {
            return false;
        };
        if depends_on_core == 1 && br.read_bits(14).is_none() {
            return false;
        }
        if br.read_bits(1).is_none() {
            return false;
        }
        // Only parse trailing sync extensions when channelConfiguration > 0 (no variable-length PCE).
        if ch_cfg > 0 {
            while br.bits_left() >= 12 {
                let Some(sync_ext) = br.read_bits(11) else {
                    break;
                };
                if sync_ext == 0x2b7 {
                    let Some(ext_aot) = br.read_aot() else {
                        break;
                    };
                    if ext_aot == 5 {
                        return br.read_bits(1) == Some(1);
                    } else if ext_aot == 29 {
                        return true;
                    }
                    break;
                } else if sync_ext == 0x548 {
                    return br.read_bits(1) == Some(1);
                } else {
                    break;
                }
            }
        }
    }
    false
}

/// Checks whether a raw ADTS `.aac` file starts with a low-rate (<= 24 kHz) AAC-LC ADTS frame,
/// which is the standard carrier for implicit-SBR HE-AAC/AAC+ streams without an MP4 `esds` box.
fn is_adts_low_rate_he_aac_candidate(path: &Path) -> bool {
    let Ok(mut f) = File::open(path) else {
        return false;
    };
    let mut hdr = [0u8; 10];
    let Ok(n) = f.read(&mut hdr) else {
        return false;
    };
    if n < 7 {
        return false;
    }
    let start_offset: u64 = if n >= 10 && &hdr[0..3] == b"ID3" && hdr[3] < 0xFF && hdr[4] < 0xFF {
        let syncsafe = (((hdr[6] & 0x7F) as u64) << 21)
            | (((hdr[7] & 0x7F) as u64) << 14)
            | (((hdr[8] & 0x7F) as u64) << 7)
            | ((hdr[9] & 0x7F) as u64);
        let footer = if (hdr[5] & 0x10) != 0 { 10 } else { 0 };
        10 + syncsafe + footer
    } else {
        0
    };
    if f.seek(SeekFrom::Start(start_offset)).is_err() {
        return false;
    }
    let mut adts = [0u8; 7];
    if f.read_exact(&mut adts).is_err() {
        return false;
    }
    // ADTS 12-bit syncword 0xFFF, layer == 0, profile == 1 (AAC-LC), sampling_freq_index >= 6 (<= 24 kHz)
    let is_sync = adts[0] == 0xFF && (adts[1] & 0xF6) == 0xF0;
    let profile = (adts[2] >> 6) & 0x03;
    let sf_idx = (adts[2] >> 2) & 0x0F;
    is_sync && profile == 1 && (6..=11).contains(&sf_idx)
}

/// Returns `true` when Symphonia 0.5 would silently decode an HE-AAC/AAC+ stream as base AAC-LC
/// at half sample rate instead of synthesizing SBR/PS high frequencies.
fn is_he_aac_stream(cp: &CodecParameters, path: &Path) -> bool {
    if cp.codec != CODEC_TYPE_AAC {
        return false;
    }
    if let Some(extra) = cp.extra_data.as_deref() {
        if is_he_aac_audio_specific_config(extra) {
            return true;
        }
    } else if cp.sample_rate.map(|sr| sr <= 24_000).unwrap_or(false)
        && is_adts_low_rate_he_aac_candidate(path)
    {
        #[cfg(not(feature = "desktop-subprocesses"))]
        {
            return true;
        }
        #[cfg(feature = "desktop-subprocesses")]
        {
            if find_binary("ffmpeg").is_some() {
                return true;
            }
        }
    }
    false
}

pub struct SymphoniaDecoder {
    reader: Box<dyn FormatReader>,
    decoder: InnerDecoder,
    track_id: u32,
    info: StreamFormat,
    pending: Vec<[f32; 2]>,
    pending_pos: usize,
    sample_buf: Option<SampleBuffer<f32>>,
    eof: bool,
    io_error: Option<String>,
}

impl SymphoniaDecoder {
    pub fn open(path: &Path) -> Result<Self, String> {
        // Lift Symphonia's default 1 MiB metadata / 4 MiB visual caps so tracks with
        // huge embedded cover art (e.g. 15-25 MB PNG/JPEG in Vorbis comments or ID3v2)
        // never fail probing with "limit exceeded" / "unsupported feature".
        let fmt_opts = FormatOptions {
            enable_gapless: true,
            ..Default::default()
        };
        let meta_opts = MetadataOptions {
            limit_metadata_bytes: Limit::None,
            limit_visual_bytes: Limit::None,
        };

        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }

        let file = File::open(path).map_err(|e| format!("open failed: {e}"))?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let first_attempt = symphonia::default::get_probe().format(&hint, mss, &fmt_opts, &meta_opts);

        let probed = match first_attempt {
            Ok(p) => p,
            Err(first_err) => {
                // Retry without extension hint (rescues misnamed files, e.g. Opus in .webm/.mp3).
                let retry_no_hint = File::open(path).ok().and_then(|f| {
                    let mss2 = MediaSourceStream::new(Box::new(f), Default::default());
                    symphonia::default::get_probe()
                        .format(&Hint::new(), mss2, &fmt_opts, &meta_opts)
                        .ok()
                });
                if let Some(p) = retry_no_hint {
                    p
                } else {
                    // Retry after skipping prepended ID3v2 tags or junk bytes to container magic.
                    let retry_resync = File::open(path).ok().and_then(|mut f| {
                        let offset = find_container_magic_offset(&mut f)?;
                        let sliced = SeekOffsetFile::new(f, offset).ok()?;
                        let mss3 = MediaSourceStream::new(Box::new(sliced), Default::default());
                        symphonia::default::get_probe()
                            .format(&Hint::new(), mss3, &fmt_opts, &meta_opts)
                            .ok()
                    });
                    match retry_resync {
                        Some(p) => p,
                        None => return Err(format!("probe failed: {first_err}")),
                    }
                }
            }
        };
        let reader = probed.format;

        let track = reader
            .tracks()
            .iter()
            .find(|t| {
                t.codec_params.codec != CODEC_TYPE_NULL
                    && (t.codec_params.sample_rate.is_some()
                        || t.codec_params.channels.is_some()
                        || t.codec_params.codec == CODEC_TYPE_OPUS)
            })
            .or_else(|| {
                reader
                    .tracks()
                    .iter()
                    .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            })
            .ok_or_else(|| "no supported audio track found".to_string())?;

        let track_id = track.id;
        let cp = track.codec_params.clone();
        if is_he_aac_stream(&cp, path) {
            return Err("HE-AAC / AAC+ (SBR/PS) requires OS MediaCodec or FFmpeg decoder".to_string());
        }
        let is_opus = cp.codec == CODEC_TYPE_OPUS;
        let (decoder, sr, ch) = if is_opus {
            let default_ch = cp.channels.map(|c| c.count()).unwrap_or(2).clamp(1, 8);
            let default_pre_skip = cp.delay.unwrap_or(0) as usize;
            let (opus_ch, pre_skip, gain_lin, mapping_family) =
                if let Some(extra) = cp.extra_data.as_deref() {
                    parse_opus_extra_data(extra, default_ch, default_pre_skip)
                } else {
                    (default_ch, default_pre_skip, 1.0_f32, if default_ch > 2 { 1 } else { 0 })
                };
            let inner = if mapping_family != 0 || opus_ch > 2 {
                let eff_family = if mapping_family == 0 { 1 } else { mapping_family };
                let dec = opus_pure::OpusMSDecoder::new(48_000, opus_ch, eff_family)
                    .map_err(|e| format!("opus multistream ({opus_ch}ch, family {eff_family}) init failed: {e:?}"))?;
                InnerDecoder::OpusMultiStream {
                    dec,
                    channels: opus_ch,
                    gain_lin,
                    skip_remaining: pre_skip,
                    pcm: vec![0.0_f32; opus_pure::MAX_PACKET_SAMPLES * opus_ch],
                }
            } else {
                let dec = opus_pure::OpusDecoder::new(48_000, opus_ch)
                    .map_err(|e| format!("opus init failed: {e:?}"))?;
                InnerDecoder::Opus {
                    dec,
                    channels: opus_ch,
                    gain_lin,
                    skip_remaining: pre_skip,
                    pcm: vec![0.0_f32; opus_pure::MAX_PACKET_SAMPLES * opus_ch],
                }
            };
            (inner, 48_000_u32, opus_ch as u16)
        } else {
            let dec = symphonia::default::get_codecs()
                .make(&cp, &DecoderOptions::default())
                .map_err(|e| format!("codec init failed: {e}"))?;
            (
                InnerDecoder::Symphonia(dec),
                cp.sample_rate.unwrap_or(44100),
                cp.channels.map(|c| c.count() as u16).unwrap_or(2),
            )
        };
        let bd = cp.bits_per_sample.unwrap_or(16);
        let duration = match (cp.n_frames, cp.time_base) {
            (Some(n), Some(tb)) => {
                let t = tb.calc_time(n);
                t.seconds as f64 + t.frac
            }
            (Some(n), None) if sr > 0 => n as f64 / sr as f64,
            _ => 0.0,
        };
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_uppercase();
        let lossless = matches!(ext.as_str(), "FLAC" | "WAV" | "AIFF" | "AIF" | "ALAC" | "WV" | "APE");

        let info = StreamFormat {
            codec: if ext.is_empty() { "AUDIO".into() } else { ext },
            sample_rate: sr,
            bit_depth: bd,
            channels: ch,
            bitrate: 0,
            duration,
            lossless,
        };

        Ok(Self {
            reader,
            decoder,
            track_id,
            info,
            pending: Vec::new(),
            pending_pos: 0,
            sample_buf: None,
            eof: false,
            io_error: None,
        })
    }

    fn decode_next_packet(&mut self) -> bool {
        let mut consecutive_errors: u32 = 0;
        let mut consecutive_resets: u32 = 0;
        loop {
            let packet = match self.reader.next_packet() {
                Ok(p) => p,
                Err(SymError::IoError(ref io_err))
                    if io_err.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    self.eof = true;
                    return false;
                }
                Err(SymError::IoError(io_err)) => {
                    self.io_error = Some(format!("Audio file read error: {io_err}"));
                    self.eof = true;
                    return false;
                }
                Err(SymError::ResetRequired) => {
                    // Support chained Ogg Vorbis / Opus streams instead of cutting off early.
                    consecutive_resets += 1;
                    if consecutive_resets > 8 {
                        self.eof = true;
                        return false;
                    }
                    match &mut self.decoder {
                        InnerDecoder::Symphonia(sym_dec) => sym_dec.reset(),
                        InnerDecoder::Opus { dec, .. } => {
                            let _ = dec.reset_state();
                        }
                        InnerDecoder::OpusMultiStream { dec, .. } => {
                            let _ = dec.reset_state();
                        }
                    }
                    continue;
                }
                Err(_) => {
                    self.eof = true;
                    return false;
                }
            };
            if packet.track_id() != self.track_id {
                continue;
            }
            match &mut self.decoder {
                InnerDecoder::Opus {
                    dec,
                    channels,
                    gain_lin,
                    skip_remaining,
                    pcm,
                } => {
                    let buf = packet.buf();
                    if buf.is_empty() || buf.starts_with(b"OpusHead") || buf.starts_with(b"OpusTags") {
                        continue;
                    }
                    let ch = *channels;
                    let gain = *gain_lin;
                    match dec.decode(buf, opus_pure::MAX_PACKET_SAMPLES, pcm) {
                        Ok(samples_per_ch) => {
                            consecutive_errors = 0;
                            consecutive_resets = 0;
                            let skip = (*skip_remaining).min(samples_per_ch);
                            *skip_remaining -= skip;
                            self.pending.clear();
                            self.pending_pos = 0;
                            for i in skip..samples_per_ch {
                                let base = i * ch;
                                let (l, r) = if ch == 1 {
                                    let s = sanitize_sample(pcm[base] * gain);
                                    (s, s)
                                } else {
                                    (
                                        sanitize_sample(pcm[base] * gain),
                                        sanitize_sample(pcm[base + 1] * gain),
                                    )
                                };
                                self.pending.push([l, r]);
                            }
                            if !self.pending.is_empty() {
                                return true;
                            }
                            continue;
                        }
                        Err(_) => {
                            consecutive_errors += 1;
                            if consecutive_errors >= 64 {
                                self.eof = true;
                                return false;
                            }
                            continue;
                        }
                    }
                }
                InnerDecoder::OpusMultiStream {
                    dec,
                    channels,
                    gain_lin,
                    skip_remaining,
                    pcm,
                } => {
                    let buf = packet.buf();
                    if buf.is_empty() || buf.starts_with(b"OpusHead") || buf.starts_with(b"OpusTags") {
                        continue;
                    }
                    let ch = *channels;
                    let gain = *gain_lin;
                    match dec.decode(buf, opus_pure::MAX_PACKET_SAMPLES, pcm) {
                        Ok(samples_per_ch) => {
                            consecutive_errors = 0;
                            consecutive_resets = 0;
                            let skip = (*skip_remaining).min(samples_per_ch);
                            *skip_remaining -= skip;
                            self.pending.clear();
                            self.pending_pos = 0;
                            for i in skip..samples_per_ch {
                                let base = i * ch;
                                let frame = &pcm[base..base + ch];
                                self.pending.push(downmix_vorbis_order_to_stereo(frame, gain));
                            }
                            if !self.pending.is_empty() {
                                return true;
                            }
                            continue;
                        }
                        Err(_) => {
                            consecutive_errors += 1;
                            if consecutive_errors >= 64 {
                                self.eof = true;
                                return false;
                            }
                            continue;
                        }
                    }
                }
                InnerDecoder::Symphonia(sym_dec) => match sym_dec.decode(&packet) {
                    Ok(decoded) => {
                        consecutive_errors = 0;
                        consecutive_resets = 0;
                        if decoded.frames() == 0 {
                            continue;
                        }
                        let spec = *decoded.spec();
                        if spec.rate > 0 && spec.rate != self.info.sample_rate {
                            self.info.sample_rate = spec.rate;
                        }
                        let ch = spec.channels.count().max(1);
                        if ch as u16 != self.info.channels {
                            self.info.channels = ch as u16;
                        }
                        let need_new = self
                            .sample_buf
                            .as_ref()
                            .map(|b| b.capacity() < decoded.capacity())
                            .unwrap_or(true);
                        let sb = if need_new {
                            self.sample_buf
                                .insert(SampleBuffer::<f32>::new(decoded.capacity() as u64, spec))
                        } else {
                            self.sample_buf
                                .get_or_insert_with(|| SampleBuffer::<f32>::new(decoded.capacity() as u64, spec))
                        };
                        sb.copy_interleaved_ref(decoded);
                        let samples = sb.samples();
                        self.pending.clear();
                        self.pending_pos = 0;
                        if ch == 1 {
                            for &s in samples {
                                let v = sanitize_sample(s);
                                self.pending.push([v, v]);
                            }
                        } else if ch == 2 {
                            for chunk in samples.chunks_exact(2) {
                                self.pending.push([
                                    sanitize_sample(chunk[0]),
                                    sanitize_sample(chunk[1]),
                                ]);
                            }
                        } else {
                            let weights = build_symphonia_downmix_weights(spec.channels, ch);
                            for chunk in samples.chunks_exact(ch) {
                                let mut l = 0.0_f32;
                                let mut r = 0.0_f32;
                                for (&s, w) in chunk.iter().zip(weights.iter()) {
                                    l += s * w[0];
                                    r += s * w[1];
                                }
                                self.pending.push([soft_limit_downmix(l), soft_limit_downmix(r)]);
                            }
                        }
                        if !self.pending.is_empty() {
                            return true;
                        }
                    }
                    Err(SymError::DecodeError(_)) => {
                        consecutive_errors += 1;
                        if consecutive_errors >= 64 {
                            self.eof = true;
                            return false;
                        }
                        continue;
                    }
                    Err(_) => {
                        self.eof = true;
                        return false;
                    }
                },
            }
        }
    }
}

impl AudioDecoder for SymphoniaDecoder {
    fn format(&self) -> StreamFormat {
        self.info.clone()
    }

    fn read_frames(&mut self, max_frames: usize) -> Vec<[f32; 2]> {
        let mut out = Vec::with_capacity(max_frames);
        while out.len() < max_frames {
            if self.pending_pos < self.pending.len() {
                let avail = self.pending.len() - self.pending_pos;
                let take = (max_frames - out.len()).min(avail);
                out.extend_from_slice(&self.pending[self.pending_pos..self.pending_pos + take]);
                self.pending_pos += take;
            } else if self.eof || !self.decode_next_packet() {
                break;
            }
        }
        out
    }

    fn seek(&mut self, seconds: f64) -> Result<(), String> {
        let sec = seconds.max(0.0);
        let time = Time::new(sec.trunc() as u64, sec.fract());
        self.reader
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time,
                    track_id: Some(self.track_id),
                },
            )
            .map_err(|e| format!("seek failed: {e}"))?;
        match &mut self.decoder {
            InnerDecoder::Symphonia(sym_dec) => sym_dec.reset(),
            InnerDecoder::Opus { dec, skip_remaining, .. } => {
                let _ = dec.reset_state();
                *skip_remaining = 0;
            }
            InnerDecoder::OpusMultiStream { dec, skip_remaining, .. } => {
                let _ = dec.reset_state();
                *skip_remaining = 0;
            }
        }
        self.pending.clear();
        self.pending_pos = 0;
        self.eof = false;
        self.io_error = None;
        Ok(())
    }

    fn failure_reason(&mut self) -> Option<String> {
        self.io_error.clone()
    }
}

#[cfg(feature = "desktop-subprocesses")]
mod desktop_subprocesses {
    use super::*;

    pub fn kill_process_tree(child: &mut Child) {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let pid = child.id().to_string();
            let mut tk = Command::new("taskkill");
            tk.creation_flags(0x08000000)
                .args(["/PID", &pid, "/T", "/F"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let _ = tk.status();
        }
        let _ = child.kill();
        let _ = child.wait();
    }

struct ProbedAudio {
    sample_rate: u32,
    bit_depth: u32,
    channels: u16,
    codec: String,
    lossless: bool,
}

fn parse_ffprobe_output(stdout: &str) -> Option<ProbedAudio> {
    let mut raw_sr: u32 = 0;
    let mut raw_bd: u32 = 0;
    let mut fallback_bd: u32 = 0;
    let mut channels: u16 = 2;
    let mut codec_raw = String::new();

    for line in stdout.lines() {
        let Some((k, v)) = line.trim().split_once('=') else {
            continue;
        };
        let val = v.trim();
        match k.trim() {
            "sample_rate" => {
                if let Ok(n) = val.parse::<u32>() {
                    raw_sr = n;
                }
            }
            "bits_per_raw_sample" => {
                if let Ok(n) = val.parse::<u32>() {
                    raw_bd = n;
                }
            }
            "bits_per_sample" => {
                if let Ok(n) = val.parse::<u32>() {
                    fallback_bd = n;
                }
            }
            "channels" => {
                if let Ok(n) = val.parse::<u16>() {
                    if n > 0 {
                        channels = n;
                    }
                }
            }
            "codec_name" => {
                codec_raw = val.to_ascii_lowercase();
            }
            _ => {}
        }
    }

    if raw_sr == 0 && codec_raw.is_empty() {
        return None;
    }

    let is_dsd = codec_raw.starts_with("dsd_") || raw_sr >= 1_000_000;
    if is_dsd {
        // Map 1-bit DSD cleanly to exact 44.1 kHz-family PCM multiples (no 48 kHz cap)
        let pcm_sr = if raw_sr >= 5_000_000 { 176_400 } else { 88_200 };
        return Some(ProbedAudio {
            sample_rate: pcm_sr,
            bit_depth: 24,
            channels: channels.clamp(1, 2),
            codec: "DSD".into(),
            lossless: true,
        });
    }

    let sample_rate = if raw_sr >= 8000 {
        raw_sr.clamp(8000, 384_000)
    } else {
        48_000
    };
    let lossless = matches!(
        codec_raw.as_str(),
        "flac" | "alac" | "ape" | "wavpack" | "mlp" | "truehd" | "tak" | "tta" | "shorten"
    ) || codec_raw.starts_with("pcm_");

    let bit_depth = if raw_bd > 0 {
        raw_bd
    } else if fallback_bd > 0 {
        fallback_bd
    } else if lossless {
        24
    } else {
        16
    };

    let codec = if codec_raw.is_empty() {
        "FFMPEG".into()
    } else if codec_raw == "wavpack" {
        "WV".into()
    } else {
        codec_raw.to_ascii_uppercase()
    };

    Some(ProbedAudio {
        sample_rate,
        bit_depth,
        channels: channels.clamp(1, 2),
        codec,
        lossless,
    })
}

fn probe_local_audio(path: &str) -> Option<ProbedAudio> {
    let ffprobe = find_binary("ffprobe")?;
    let mut cmd = Command::new(ffprobe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    cmd.args([
        "-v",
        "error",
        "-select_streams",
        "a:0",
        "-show_entries",
        "stream=sample_rate,bits_per_raw_sample,bits_per_sample,channels,codec_name",
        "-of",
        "default=nw=1:nk=0",
        path,
    ])
    .stdin(Stdio::null())
    .stderr(Stdio::null());

    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    parse_ffprobe_output(&text)
}

fn spawn_stderr_drain(
    pipe: Option<ChildStderr>,
    stderr_buf: Arc<Mutex<String>>,
) -> Option<thread::JoinHandle<()>> {
    pipe.map(|mut pipe| {
        thread::spawn(move || {
            let mut tmp = [0u8; 512];
            loop {
                match pipe.read(&mut tmp) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if let Ok(mut buf) = stderr_buf.lock() {
                            if buf.len() < 4096 {
                                buf.push_str(&String::from_utf8_lossy(&tmp[..n]));
                            }
                        }
                    }
                }
            }
        })
    })
}

fn last_stderr_line(stderr_buf: &Mutex<String>) -> String {
    stderr_buf
        .lock()
        .ok()
        .and_then(|g| {
            g.lines()
                .rev()
                .map(|l| l.trim())
                .find(|l| !l.is_empty())
                .map(|l| l.to_string())
        })
        .unwrap_or_default()
}

fn read_pcm_f32le_frames(stdout: &mut Option<ChildStdout>, max_frames: usize) -> Vec<[f32; 2]> {
    let Some(ref mut out_stream) = stdout else {
        return Vec::new();
    };
    let byte_len = max_frames * 8; // 2 channels * 4 bytes f32
    let mut raw = vec![0u8; byte_len];
    let mut total = 0;
    while total < byte_len {
        match out_stream.read(&mut raw[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(_) => break,
        }
    }
    let frames = total / 8;
    let mut res = Vec::with_capacity(frames);
    for i in 0..frames {
        let off = i * 8;
        let l = f32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]);
        let r = f32::from_le_bytes([raw[off + 4], raw[off + 5], raw[off + 6], raw[off + 7]]);
        res.push([l, r]);
    }
    res
}

/// FFmpeg subprocess pipe decoder (used for HTTP streams and exotic local codecs).
pub struct FfmpegPipeDecoder {
    source: String,
    headers: HashMap<String, String>,
    ffmpeg_bin: String,
    target_sr: u32,
    info: StreamFormat,
    child: Option<Child>,
    stdout: Option<ChildStdout>,
    stderr_buf: Arc<Mutex<String>>,
    stderr_thread: Option<thread::JoinHandle<()>>,
    exit_status: Option<ExitStatus>,
}

impl FfmpegPipeDecoder {
    pub fn open(
        source: String,
        headers: HashMap<String, String>,
        ffmpeg_bin: String,
        start_sec: f64,
        duration: f64,
    ) -> Result<Self, String> {
        let is_http = source.starts_with("http://") || source.starts_with("https://");
        let probed = if !is_http {
            probe_local_audio(&source)
        } else {
            None
        };

        let target_sr = probed.as_ref().map(|p| p.sample_rate).unwrap_or(48_000);
        let info = if let Some(p) = probed {
            StreamFormat {
                codec: p.codec,
                sample_rate: p.sample_rate,
                bit_depth: p.bit_depth,
                channels: p.channels,
                bitrate: 0,
                duration,
                lossless: p.lossless,
            }
        } else {
            StreamFormat {
                codec: if is_http {
                    "STREAM".into()
                } else {
                    "FFMPEG".into()
                },
                sample_rate: target_sr,
                bit_depth: 32,
                channels: 2,
                bitrate: 0,
                duration,
                lossless: false,
            }
        };

        let mut dec = Self {
            source,
            headers,
            ffmpeg_bin,
            target_sr,
            info,
            child: None,
            stdout: None,
            stderr_buf: Arc::new(Mutex::new(String::new())),
            stderr_thread: None,
            exit_status: None,
        };
        dec.spawn(start_sec)?;
        Ok(dec)
    }

    fn spawn(&mut self, start_sec: f64) -> Result<(), String> {
        self.kill();
        let mut cmd = Command::new(&self.ffmpeg_bin);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        cmd.args(["-hide_banner", "-loglevel", "error"]);
        if self.source.starts_with("http") {
            cmd.args([
                "-reconnect",
                "1",
                "-reconnect_streamed",
                "1",
                "-reconnect_delay_max",
                "5",
                "-rw_timeout",
                "10000000",
            ]);
            if !self.headers.is_empty() {
                let mut user_agent: Option<String> = None;
                let mut hdr = String::new();
                for (k, v) in &self.headers {
                    let ck = k.replace(['\r', '\n'], "");
                    let cv = v.replace(['\r', '\n'], "");
                    let kl = ck.to_ascii_lowercase();
                    if kl == "user-agent" {
                        user_agent = Some(cv);
                        continue;
                    }
                    // Strip headers that conflict with FFmpeg's HTTP client on googlevideo.com
                    if matches!(kl.as_str(), "accept-encoding" | "host" | "connection" | "content-length") {
                        continue;
                    }
                    hdr.push_str(&ck);
                    hdr.push_str(": ");
                    hdr.push_str(&cv);
                    hdr.push_str("\r\n");
                }
                if let Some(ua) = user_agent {
                    cmd.args(["-user_agent", &ua]);
                }
                if !hdr.is_empty() {
                    cmd.args(["-headers", &hdr]);
                }
            }
        }
        if start_sec > 0.05 {
            cmd.args(["-ss", &format!("{:.3}", start_sec)]);
        }
        let sr_arg = self.target_sr.to_string();
        cmd.args([
            "-i",
            &self.source,
            "-vn",
            "-f",
            "f32le",
            "-ac",
            "2",
            "-ar",
            &sr_arg,
            "pipe:1",
        ]);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to launch ffmpeg ({}): {e}", self.ffmpeg_bin))?;
        self.stdout = child.stdout.take();
        let stderr_pipe = child.stderr.take();
        let stderr_buf = Arc::new(Mutex::new(String::new()));
        self.stderr_buf = Arc::clone(&stderr_buf);
        self.exit_status = None;
        self.stderr_thread = spawn_stderr_drain(stderr_pipe, stderr_buf);
        self.child = Some(child);
        Ok(())
    }

    fn kill(&mut self) {
        self.stdout = None;
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        if let Some(h) = self.stderr_thread.take() {
            let _ = h.join();
        }
        self.exit_status = None;
    }
}

impl Drop for FfmpegPipeDecoder {
    fn drop(&mut self) {
        self.kill();
    }
}

impl AudioDecoder for FfmpegPipeDecoder {
    fn format(&self) -> StreamFormat {
        self.info.clone()
    }

    fn read_frames(&mut self, max_frames: usize) -> Vec<[f32; 2]> {
        read_pcm_f32le_frames(&mut self.stdout, max_frames)
    }

    fn seek(&mut self, seconds: f64) -> Result<(), String> {
        self.spawn(seconds.max(0.0))
    }

    fn failure_reason(&mut self) -> Option<String> {
        if self.exit_status.is_none() {
            if let Some(ref mut c) = self.child {
                for _ in 0..15 {
                    match c.try_wait() {
                        Ok(Some(st)) => {
                            self.exit_status = Some(st);
                            break;
                        }
                        Ok(None) => thread::sleep(Duration::from_millis(10)),
                        Err(_) => break,
                    }
                }
            }
        }
        if self.exit_status.is_some() {
            if let Some(h) = self.stderr_thread.take() {
                let _ = h.join();
            }
        }
        let err_line = last_stderr_line(&self.stderr_buf);

        match self.exit_status {
            Some(st) if st.success() => None,
            Some(_) | None => Some(if err_line.is_empty() {
                "stream connection lost".to_string()
            } else {
                err_line
            }),
        }
    }
}

pub fn find_binary(name: &str) -> Option<String> {
    let exe = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let local = crate::config::bin_dir().join(&exe);
    if local.exists() {
        return Some(local.to_string_lossy().to_string());
    }
    if let Ok(paths) = std::env::var("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(&exe);
            if candidate.exists() {
                return Some(candidate.to_string_lossy().to_string());
            }
        }
    }
    None
}


/// Bulletproof zero-disk streaming decoder: pipes `yt-dlp -o -` directly into `ffmpeg -i pipe:0`
/// purely in RAM so yt-dlp handles SABR, PO tokens, TLS, cookies, and 403 retries natively.
pub struct YtDlpPipeDecoder {
    ytdlp_bin: String,
    ffmpeg_bin: String,
    target: String,
    cookies: String,
    js_runtime: Option<String>,
    info: StreamFormat,
    ytdlp_child: Option<Child>,
    ffmpeg_child: Option<Child>,
    stdout: Option<ChildStdout>,
    stderr_buf: Arc<Mutex<String>>,
    ffmpeg_err_thread: Option<thread::JoinHandle<()>>,
    ytdlp_err_thread: Option<thread::JoinHandle<()>>,
    exit_status: Option<ExitStatus>,
}

impl YtDlpPipeDecoder {
    pub fn open(
        ytdlp_bin: String,
        ffmpeg_bin: String,
        target: String,
        cookies: String,
        js_runtime: Option<String>,
        start_sec: f64,
        duration: f64,
    ) -> Result<Self, String> {
        let info = StreamFormat {
            codec: "STREAM".into(),
            sample_rate: 48_000,
            bit_depth: 32,
            channels: 2,
            bitrate: 0,
            duration,
            lossless: false,
        };
        let mut dec = Self {
            ytdlp_bin,
            ffmpeg_bin,
            target,
            cookies,
            js_runtime,
            info,
            ytdlp_child: None,
            ffmpeg_child: None,
            stdout: None,
            stderr_buf: Arc::new(Mutex::new(String::new())),
            ffmpeg_err_thread: None,
            ytdlp_err_thread: None,
            exit_status: None,
        };
        dec.spawn(start_sec)?;
        Ok(dec)
    }

    fn spawn(&mut self, start_sec: f64) -> Result<(), String> {
        self.kill();
        let mut yt = Command::new(&self.ytdlp_bin);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            yt.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        yt.args([
            "--no-warnings",
            "--no-cache-dir",
            "--no-part",
            "--no-playlist",
            "--retries",
            "3",
            "--fragment-retries",
            "3",
            "-f",
            "bestaudio/best/18",
            "-o",
            "-",
        ]);
        if let Some(ref rt) = self.js_runtime {
            yt.args(["--js-runtimes", rt]);
        }
        if !self.cookies.is_empty() && self.cookies != "none" {
            yt.args(["--cookies-from-browser", &self.cookies]);
        }
        yt.args(["--", &self.target])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut yt_child = yt
            .spawn()
            .map_err(|e| format!("failed to launch yt-dlp pipe: {e}"))?;
        let yt_stdout = yt_child
            .stdout
            .take()
            .ok_or_else(|| "yt-dlp stdout pipe unavailable".to_string())?;
        let yt_stderr = yt_child.stderr.take();

        let mut ff = Command::new(&self.ffmpeg_bin);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            ff.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        ff.args(["-hide_banner", "-loglevel", "error", "-i", "pipe:0"]);
        if start_sec > 0.05 {
            ff.args(["-ss", &format!("{:.3}", start_sec)]);
        }
        ff.args(["-vn", "-f", "f32le", "-ac", "2", "-ar", "48000", "pipe:1"])
            .stdin(Stdio::from(yt_stdout))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut ff_child = match ff.spawn() {
            Ok(c) => c,
            Err(e) => {
                kill_process_tree(&mut yt_child);
                return Err(format!("failed to launch ffmpeg ({}): {e}", self.ffmpeg_bin));
            }
        };

        self.stdout = ff_child.stdout.take();
        let ff_stderr = ff_child.stderr.take();
        let stderr_buf = Arc::new(Mutex::new(String::new()));
        self.stderr_buf = Arc::clone(&stderr_buf);
        self.exit_status = None;

        self.ytdlp_err_thread = spawn_stderr_drain(yt_stderr, Arc::clone(&stderr_buf));
        self.ffmpeg_err_thread = spawn_stderr_drain(ff_stderr, stderr_buf);

        self.ytdlp_child = Some(yt_child);
        self.ffmpeg_child = Some(ff_child);
        Ok(())
    }

    fn kill(&mut self) {
        self.stdout = None;
        if let Some(mut ff) = self.ffmpeg_child.take() {
            let _ = ff.kill();
            let _ = ff.wait();
        }
        if let Some(mut yt) = self.ytdlp_child.take() {
            kill_process_tree(&mut yt);
        }
        if let Some(h) = self.ffmpeg_err_thread.take() {
            let _ = h.join();
        }
        if let Some(h) = self.ytdlp_err_thread.take() {
            let _ = h.join();
        }
        self.exit_status = None;
    }
}

impl Drop for YtDlpPipeDecoder {
    fn drop(&mut self) {
        self.kill();
    }
}

impl AudioDecoder for YtDlpPipeDecoder {
    fn format(&self) -> StreamFormat {
        self.info.clone()
    }

    fn read_frames(&mut self, max_frames: usize) -> Vec<[f32; 2]> {
        read_pcm_f32le_frames(&mut self.stdout, max_frames)
    }

    fn seek(&mut self, seconds: f64) -> Result<(), String> {
        self.spawn(seconds.max(0.0))
    }

    fn failure_reason(&mut self) -> Option<String> {
        if self.exit_status.is_none() {
            if let Some(ref mut c) = self.ffmpeg_child {
                for _ in 0..15 {
                    match c.try_wait() {
                        Ok(Some(st)) => {
                            self.exit_status = Some(st);
                            break;
                        }
                        Ok(None) => thread::sleep(Duration::from_millis(10)),
                        Err(_) => break,
                    }
                }
            }
        }
        let yt_failed = if let Some(ref mut yt) = self.ytdlp_child {
            match yt.try_wait() {
                Ok(Some(st)) => !st.success(),
                _ => false,
            }
        } else {
            false
        };
        if self.exit_status.is_some() {
            if let Some(h) = self.ffmpeg_err_thread.take() {
                let _ = h.join();
            }
        }
        let err_line = last_stderr_line(&self.stderr_buf);

        match self.exit_status {
            Some(st) if st.success() && !yt_failed => None,
            _ => Some(if err_line.is_empty() {
                "stream connection lost".to_string()
            } else {
                err_line
            }),
        }
    }
}

pub fn open_ytdlp_pipe_decoder(
    ytdlp_bin: String,
    target: String,
    cookies: String,
    js_runtime: Option<String>,
    start_sec: f64,
    known_duration: f64,
) -> Result<Box<dyn AudioDecoder>, String> {
    let ffmpeg = find_binary("ffmpeg")
        .ok_or_else(|| "FFmpeg not found (needed for streams or exotic codecs)".to_string())?;
    let dec = YtDlpPipeDecoder::open(
        ytdlp_bin,
        ffmpeg,
        target,
        cookies,
        js_runtime,
        start_sec,
        known_duration,
    )?;
    Ok(Box::new(dec))
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffprobe_preserves_hires_wavpack() {
        let out = "codec_name=wavpack\nsample_rate=96000\nchannels=2\nbits_per_raw_sample=24\nbits_per_sample=0\n";
        let p = parse_ffprobe_output(out).expect("should parse wavpack");
        assert_eq!(p.sample_rate, 96000);
        assert_eq!(p.bit_depth, 24);
        assert_eq!(p.codec, "WV");
        assert!(p.lossless);
    }

    #[test]
    fn ffprobe_preserves_192k_ape() {
        let out = "codec_name=ape\nsample_rate=192000\nchannels=2\nbits_per_raw_sample=24\n";
        let p = parse_ffprobe_output(out).expect("should parse ape");
        assert_eq!(p.sample_rate, 192000);
        assert_eq!(p.bit_depth, 24);
        assert_eq!(p.codec, "APE");
        assert!(p.lossless);
    }

    #[test]
    fn ffprobe_maps_dsd_to_44k_family_pcm() {
        let dsd64 = "codec_name=dsd_lsbf_planar\nsample_rate=2822400\nchannels=2\n";
        let p64 = parse_ffprobe_output(dsd64).expect("should parse dsd64");
        assert_eq!(p64.sample_rate, 88200);
        assert_eq!(p64.codec, "DSD");
        assert!(p64.lossless);

        let dsd128 = "codec_name=dsd_msbf\nsample_rate=5644800\nchannels=2\n";
        let p128 = parse_ffprobe_output(dsd128).expect("should parse dsd128");
        assert_eq!(p128.sample_rate, 176400);
        assert!(p128.lossless);
    }
}
}
#[cfg(feature = "desktop-subprocesses")]
pub use desktop_subprocesses::{find_binary, open_ytdlp_pipe_decoder, FfmpegPipeDecoder, YtDlpPipeDecoder};


/// Lightweight, spec-compliant streaming Ogg Opus decoder (RFC 3533 / RFC 7845) that
/// skips arbitrarily large `OpusTags` metadata/cover-art packets without buffering them
/// in RAM. Rescues Ogg Opus files with multi-megabyte embedded artwork that exceed
/// Symphonia's Ogg packet buffer limit and Android MediaExtractor's header buffer cap.
struct StreamingOggOpusDecoder {
    reader: BufReader<File>,
    file_len: u64,
    serial: u32,
    first_audio_offset: u64,
    pre_skip: usize,
    decoder: InnerDecoder,
    info: StreamFormat,
    packet_queue: VecDeque<Vec<u8>>,
    packet_buf: Vec<u8>,
    pending: Vec<[f32; 2]>,
    pending_pos: usize,
    discard_samples: usize,
    eof: bool,
}

struct OggPage {
    header_type: u8,
    granule_pos: u64,
    serial: u32,
    segments: Vec<u8>,
    body: Vec<u8>,
}

fn ogg_read_page_at_current(reader: &mut BufReader<File>, skip_body: bool) -> Result<Option<OggPage>, String> {
        let mut hdr = [0u8; 27];
        match reader.read_exact(&mut hdr) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(format!("ogg io error: {e}")),
        }
        if &hdr[0..4] != b"OggS" || hdr[4] != 0 {
            // Attempt forward resync to next "OggS" page boundary within 64 KiB
            let cur = reader.stream_position().unwrap_or(0);
            let rewind = cur.saturating_sub(26);
            reader.seek(SeekFrom::Start(rewind)).map_err(|e| format!("ogg seek: {e}"))?;
            let mut window = vec![0u8; 65_536];
            let n = reader.read(&mut window).map_err(|e| format!("ogg resync io: {e}"))?;
            if n < 27 {
                return Ok(None);
            }
            let mut found = None;
            for i in 0..=n - 4 {
                if &window[i..i + 4] == b"OggS" && i + 4 < n && window[i + 4] == 0 {
                    found = Some(rewind + i as u64);
                    break;
                }
            }
            let Some(pos) = found else {
                return Ok(None);
            };
            reader.seek(SeekFrom::Start(pos)).map_err(|e| format!("ogg seek: {e}"))?;
            match reader.read_exact(&mut hdr) {
                Ok(()) => {}
                Err(_) => return Ok(None),
            }
            if &hdr[0..4] != b"OggS" || hdr[4] != 0 {
                return Ok(None);
            }
        }
        let header_type = hdr[5];
        let granule_pos = u64::from_le_bytes([
            hdr[6], hdr[7], hdr[8], hdr[9], hdr[10], hdr[11], hdr[12], hdr[13],
        ]);
        let serial = u32::from_le_bytes([hdr[14], hdr[15], hdr[16], hdr[17]]);
        let num_segs = hdr[26] as usize;
        let mut segments = vec![0u8; num_segs];
        if num_segs > 0 {
            reader
                .read_exact(&mut segments)
                .map_err(|e| format!("ogg lacing io: {e}"))?;
        }
        let body_len: usize = segments.iter().map(|&s| s as usize).sum();
        let body = if skip_body {
            if body_len > 0 {
                reader
                    .seek(SeekFrom::Current(body_len as i64))
                    .map_err(|e| format!("ogg skip io: {e}"))?;
            }
            Vec::new()
        } else {
            let mut b = vec![0u8; body_len];
            if body_len > 0 {
                reader
                    .read_exact(&mut b)
                    .map_err(|e| format!("ogg body io: {e}"))?;
            }
            b
        };
        Ok(Some(OggPage {
            header_type,
            granule_pos,
            serial,
            segments,
            body,
        }))
    }

fn ogg_scan_last_granule(reader: &mut BufReader<File>, file_len: u64, serial: u32) -> Option<u64> {
        let scan_start = file_len.saturating_sub(65_536);
        reader.seek(SeekFrom::Start(scan_start)).ok()?;
        let mut buf = Vec::new();
        reader.read_to_end(&mut buf).ok()?;
        let mut last: Option<u64> = None;
        let mut i = 0usize;
        while i + 27 <= buf.len() {
            if &buf[i..i + 4] == b"OggS" && buf[i + 4] == 0 {
                let s = u32::from_le_bytes([buf[i + 14], buf[i + 15], buf[i + 16], buf[i + 17]]);
                let g = u64::from_le_bytes([
                    buf[i + 6], buf[i + 7], buf[i + 8], buf[i + 9], buf[i + 10], buf[i + 11],
                    buf[i + 12], buf[i + 13],
                ]);
                if s == serial && g != u64::MAX {
                    last = Some(g);
                }
                let nsegs = buf[i + 26] as usize;
                if i + 27 + nsegs <= buf.len() {
                    let body: usize = buf[i + 27..i + 27 + nsegs].iter().map(|&x| x as usize).sum();
                    i = i.saturating_add(27 + nsegs + body);
                    continue;
                }
            }
            i += 1;
        }
    last
}

fn ogg_find_page_granule_at(reader: &mut BufReader<File>, serial: u32, offset: u64) -> Option<(u64, u64)> {
    reader.seek(SeekFrom::Start(offset)).ok()?;
    let mut scanned = 0usize;
    while scanned < 64 {
        scanned += 1;
        let page = ogg_read_page_at_current(reader, true).ok()??;
        if page.serial == serial && page.granule_pos != u64::MAX {
            let end_pos = reader.stream_position().ok()?;
            return Some((end_pos, page.granule_pos));
        }
    }
    None
}

impl StreamingOggOpusDecoder {
    const MAX_AUDIO_PACKET_BYTES: usize = 256 * 1024;

    fn open(path: &Path, known_duration: f64) -> Result<Self, String> {
        let mut raw_file = File::open(path).map_err(|e| format!("open failed: {e}"))?;
        let file_len = raw_file.metadata().map(|m| m.len()).unwrap_or(0);
        let start_offset = {
            let mut magic = [0u8; 4];
            let has_ogg_at_zero = raw_file.read_exact(&mut magic).is_ok() && &magic == b"OggS";
            if has_ogg_at_zero {
                0u64
            } else {
                find_container_magic_offset(&mut raw_file).unwrap_or(0)
            }
        };
        raw_file
            .seek(SeekFrom::Start(start_offset))
            .map_err(|e| format!("seek failed: {e}"))?;
        let mut reader = BufReader::with_capacity(64 * 1024, raw_file);

        // Page 0: must contain OpusHead (BOS)
        let first_page = ogg_read_page_at_current(&mut reader, false)?
            .ok_or_else(|| "not an ogg stream".to_string())?;
        if first_page.body.len() < 19 || &first_page.body[0..8] != b"OpusHead" {
            return Err("not an Ogg Opus stream".to_string());
        }
        let serial = first_page.serial;
        let (opus_ch, pre_skip, gain_lin, mapping_family) =
            parse_opus_extra_data(&first_page.body, 2, 0);

        // Stream past packet #1 (OpusTags) without buffering its body into RAM.
        let mut packet_queue: VecDeque<Vec<u8>> = VecDeque::new();
        let mut packet_buf: Vec<u8> = Vec::new();
        let mut skipping_tags = true;
        let mut first_audio_offset = reader.stream_position().unwrap_or(start_offset);

        while skipping_tags {
            let page_start = reader.stream_position().unwrap_or(start_offset);
            let Some(page) = ogg_read_page_at_current(&mut reader, true)? else {
                return Err("unexpected EOF inside OpusTags".to_string());
            };
            if page.serial != serial {
                continue;
            }
            let mut tags_ended_at: Option<usize> = None;
            for (idx, &seg) in page.segments.iter().enumerate() {
                if seg < 255 {
                    tags_ended_at = Some(idx);
                    break;
                }
            }
            if let Some(end_idx) = tags_ended_at {
                skipping_tags = false;
                if end_idx + 1 < page.segments.len() {
                    // Rare muxer placed audio packets on the same page right after OpusTags.
                    let tags_bytes: usize = page.segments[..=end_idx].iter().map(|&s| s as usize).sum();
                    let header_bytes = 27 + page.segments.len();
                    first_audio_offset = page_start;
                    reader
                        .seek(SeekFrom::Start(page_start + (header_bytes + tags_bytes) as u64))
                        .map_err(|e| format!("ogg seek after tags: {e}"))?;
                    for &seg in &page.segments[end_idx + 1..] {
                        let len = seg as usize;
                        if len > 0 {
                            let start = packet_buf.len();
                            packet_buf.resize(start + len, 0);
                            reader
                                .read_exact(&mut packet_buf[start..start + len])
                                .map_err(|e| format!("ogg tail packet io: {e}"))?;
                        }
                        if seg < 255 && !packet_buf.is_empty() {
                            packet_queue.push_back(std::mem::take(&mut packet_buf));
                        }
                    }
                } else {
                    first_audio_offset = reader.stream_position().unwrap_or(page_start);
                }
            }
        }

        let decoder = if mapping_family != 0 || opus_ch > 2 {
            let eff_family = if mapping_family == 0 { 1 } else { mapping_family };
            let dec = opus_pure::OpusMSDecoder::new(48_000, opus_ch, eff_family)
                .map_err(|e| format!("opus multistream ({opus_ch}ch, family {eff_family}) init failed: {e:?}"))?;
            InnerDecoder::OpusMultiStream {
                dec,
                channels: opus_ch,
                gain_lin,
                skip_remaining: pre_skip,
                pcm: vec![0.0_f32; opus_pure::MAX_PACKET_SAMPLES * opus_ch],
            }
        } else {
            let dec = opus_pure::OpusDecoder::new(48_000, opus_ch)
                .map_err(|e| format!("opus init failed: {e:?}"))?;
            InnerDecoder::Opus {
                dec,
                channels: opus_ch,
                gain_lin,
                skip_remaining: pre_skip,
                pcm: vec![0.0_f32; opus_pure::MAX_PACKET_SAMPLES * opus_ch],
            }
        };

        let saved_pos = reader.stream_position().unwrap_or(first_audio_offset);
        let duration = if known_duration > 0.0 {
            known_duration
        } else if let Some(last_g) = ogg_scan_last_granule(&mut reader, file_len, serial) {
            last_g.saturating_sub(pre_skip as u64) as f64 / 48_000.0
        } else {
            0.0
        };
        let _ = reader.seek(SeekFrom::Start(saved_pos));

        let info = StreamFormat {
            codec: "OPUS".to_string(),
            sample_rate: 48_000,
            bit_depth: 16,
            channels: opus_ch as u16,
            bitrate: 0,
            duration,
            lossless: false,
        };

        Ok(Self {
            reader,
            file_len,
            serial,
            first_audio_offset,
            pre_skip,
            decoder,
            info,
            packet_queue,
            packet_buf,
            pending: Vec::new(),
            pending_pos: 0,
            discard_samples: 0,
            eof: false,
        })
    }

    fn next_audio_packet(&mut self) -> Option<Vec<u8>> {
        loop {
            if let Some(pkt) = self.packet_queue.pop_front() {
                return Some(pkt);
            }
            let page = match ogg_read_page_at_current(&mut self.reader, false) {
                Ok(Some(p)) => p,
                _ => {
                    self.eof = true;
                    return None;
                }
            };
            if page.serial != self.serial {
                continue;
            }
            if (page.header_type & 0x01) == 0 {
                self.packet_buf.clear();
            }
            let mut offset = 0usize;
            for &seg in &page.segments {
                let len = seg as usize;
                let end = (offset + len).min(page.body.len());
                if self.packet_buf.len() + (end - offset) <= Self::MAX_AUDIO_PACKET_BYTES {
                    self.packet_buf.extend_from_slice(&page.body[offset..end]);
                } else {
                    self.packet_buf.clear();
                }
                offset = end;
                if seg < 255 {
                    let pkt = std::mem::take(&mut self.packet_buf);
                    if !pkt.is_empty()
                        && !pkt.starts_with(b"OpusHead")
                        && !pkt.starts_with(b"OpusTags")
                    {
                        self.packet_queue.push_back(pkt);
                    }
                }
            }
        }
    }

    fn decode_next_packet(&mut self) -> bool {
        let mut consecutive_errors: u32 = 0;
        loop {
            let Some(buf) = self.next_audio_packet() else {
                self.eof = true;
                return false;
            };
            match &mut self.decoder {
                InnerDecoder::Opus {
                    dec,
                    channels,
                    gain_lin,
                    skip_remaining,
                    pcm,
                } => {
                    let ch = *channels;
                    let gain = *gain_lin;
                    match dec.decode(&buf, opus_pure::MAX_PACKET_SAMPLES, pcm) {
                        Ok(samples_per_ch) => {
                            consecutive_errors = 0;
                            let skip1 = (*skip_remaining).min(samples_per_ch);
                            *skip_remaining -= skip1;
                            let rem = samples_per_ch - skip1;
                            let skip2 = self.discard_samples.min(rem);
                            self.discard_samples -= skip2;
                            let start_i = skip1 + skip2;
                            self.pending.clear();
                            self.pending_pos = 0;
                            for i in start_i..samples_per_ch {
                                let base = i * ch;
                                let (l, r) = if ch == 1 {
                                    let s = sanitize_sample(pcm[base] * gain);
                                    (s, s)
                                } else {
                                    (
                                        sanitize_sample(pcm[base] * gain),
                                        sanitize_sample(pcm[base + 1] * gain),
                                    )
                                };
                                self.pending.push([l, r]);
                            }
                            if !self.pending.is_empty() {
                                return true;
                            }
                        }
                        Err(_) => {
                            consecutive_errors += 1;
                            if consecutive_errors >= 64 {
                                self.eof = true;
                                return false;
                            }
                        }
                    }
                }
                InnerDecoder::OpusMultiStream {
                    dec,
                    channels,
                    gain_lin,
                    skip_remaining,
                    pcm,
                } => {
                    let ch = *channels;
                    let gain = *gain_lin;
                    match dec.decode(&buf, opus_pure::MAX_PACKET_SAMPLES, pcm) {
                        Ok(samples_per_ch) => {
                            consecutive_errors = 0;
                            let skip1 = (*skip_remaining).min(samples_per_ch);
                            *skip_remaining -= skip1;
                            let rem = samples_per_ch - skip1;
                            let skip2 = self.discard_samples.min(rem);
                            self.discard_samples -= skip2;
                            let start_i = skip1 + skip2;
                            self.pending.clear();
                            self.pending_pos = 0;
                            for i in start_i..samples_per_ch {
                                let base = i * ch;
                                let frame = &pcm[base..base + ch];
                                self.pending.push(downmix_vorbis_order_to_stereo(frame, gain));
                            }
                            if !self.pending.is_empty() {
                                return true;
                            }
                        }
                        Err(_) => {
                            consecutive_errors += 1;
                            if consecutive_errors >= 64 {
                                self.eof = true;
                                return false;
                            }
                        }
                    }
                }
                InnerDecoder::Symphonia(_) => {
                    self.eof = true;
                    return false;
                }
            }
        }
    }

    fn find_page_granule_at(&mut self, offset: u64) -> Option<(u64, u64)> {
        ogg_find_page_granule_at(&mut self.reader, self.serial, offset)
    }
}

impl AudioDecoder for StreamingOggOpusDecoder {
    fn format(&self) -> StreamFormat {
        self.info.clone()
    }

    fn read_frames(&mut self, max_frames: usize) -> Vec<[f32; 2]> {
        let mut out = Vec::with_capacity(max_frames);
        while out.len() < max_frames {
            if self.pending_pos < self.pending.len() {
                let avail = self.pending.len() - self.pending_pos;
                let take = (max_frames - out.len()).min(avail);
                out.extend_from_slice(&self.pending[self.pending_pos..self.pending_pos + take]);
                self.pending_pos += take;
            } else if self.eof || !self.decode_next_packet() {
                break;
            }
        }
        out
    }

    fn seek(&mut self, seconds: f64) -> Result<(), String> {
        let sec = seconds.max(0.0);
        let target_granule = (sec * 48_000.0) as u64 + self.pre_skip as u64;
        // 80 ms Opus pre-roll (3840 samples) so decoder state warms up click-free
        let preroll_target = target_granule.saturating_sub(3840);

        self.packet_queue.clear();
        self.packet_buf.clear();
        self.pending.clear();
        self.pending_pos = 0;
        self.eof = false;
        match &mut self.decoder {
            InnerDecoder::Opus { dec, skip_remaining, .. } => {
                let _ = dec.reset_state();
                *skip_remaining = 0;
            }
            InnerDecoder::OpusMultiStream { dec, skip_remaining, .. } => {
                let _ = dec.reset_state();
                *skip_remaining = 0;
            }
            InnerDecoder::Symphonia(_) => {}
        }

        if sec <= 0.05 {
            self.reader
                .seek(SeekFrom::Start(self.first_audio_offset))
                .map_err(|e| format!("ogg seek start: {e}"))?;
            self.discard_samples = self.pre_skip;
            return Ok(());
        }

        let mut lo = self.first_audio_offset;
        let mut hi = self.file_len;
        let mut best_pos = self.first_audio_offset;
        let mut best_granule: u64 = 0;

        for _ in 0..24 {
            if hi.saturating_sub(lo) <= 8192 {
                break;
            }
            let mid = lo + (hi - lo) / 2;
            match self.find_page_granule_at(mid) {
                Some((page_end, g)) => {
                    if g <= preroll_target {
                        best_pos = page_end;
                        best_granule = g;
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                None => {
                    hi = mid;
                }
            }
        }

        self.reader
            .seek(SeekFrom::Start(best_pos))
            .map_err(|e| format!("ogg seek target: {e}"))?;
        self.discard_samples = target_granule.saturating_sub(best_granule) as usize;
        Ok(())
    }
}


/// Lightweight, spec-compliant streaming Ogg Vorbis decoder (RFC 3533 / Vorbis I) that
/// skips arbitrarily large `\x03vorbis` `VorbisComment` metadata/cover-art packets with
/// zero RAM buffering before feeding clean `\x01vorbis` + `\x05vorbis` headers and audio
/// packets into Symphonia's native Vorbis decoder.
struct StreamingOggVorbisDecoder {
    reader: BufReader<File>,
    file_len: u64,
    serial: u32,
    first_audio_offset: u64,
    sample_rate: u32,
    decoder: Box<dyn Decoder>,
    sample_buf: Option<SampleBuffer<f32>>,
    info: StreamFormat,
    packet_queue: VecDeque<Vec<u8>>,
    packet_buf: Vec<u8>,
    pending: Vec<[f32; 2]>,
    pending_pos: usize,
    discard_samples: usize,
    skip_continued_packet: bool,
    eof: bool,
}

impl StreamingOggVorbisDecoder {
    const MAX_SETUP_PACKET_BYTES: usize = 512 * 1024;
    const MAX_AUDIO_PACKET_BYTES: usize = 256 * 1024;

    fn open(path: &Path, known_duration: f64) -> Result<Self, String> {
        let mut raw_file = File::open(path).map_err(|e| format!("open failed: {e}"))?;
        let file_len = raw_file.metadata().map(|m| m.len()).unwrap_or(0);
        let start_offset = {
            let mut magic = [0u8; 4];
            let has_ogg_at_zero = raw_file.read_exact(&mut magic).is_ok() && &magic == b"OggS";
            if has_ogg_at_zero {
                0u64
            } else {
                find_container_magic_offset(&mut raw_file).unwrap_or(0)
            }
        };
        raw_file
            .seek(SeekFrom::Start(start_offset))
            .map_err(|e| format!("seek failed: {e}"))?;
        let mut reader = BufReader::with_capacity(64 * 1024, raw_file);

        // Page 0: BOS page containing Vorbis I identification header (`\x01vorbis`, 30 bytes)
        let first_page = ogg_read_page_at_current(&mut reader, false)?
            .ok_or_else(|| "not an ogg stream".to_string())?;
        if first_page.body.len() < 30 || &first_page.body[0..7] != b"\x01vorbis" {
            return Err("not an Ogg Vorbis stream".to_string());
        }
        let vorbis_version = u32::from_le_bytes([
            first_page.body[7],
            first_page.body[8],
            first_page.body[9],
            first_page.body[10],
        ]);
        let channels = first_page.body[11] as u16;
        let sample_rate = u32::from_le_bytes([
            first_page.body[12],
            first_page.body[13],
            first_page.body[14],
            first_page.body[15],
        ]);
        if vorbis_version != 0 || channels == 0 || sample_rate == 0 {
            return Err("invalid Ogg Vorbis identification header".to_string());
        }
        let serial = first_page.serial;
        let ident_packet = first_page.body;

        // Stream past packet #1 (`\x03vorbis` VorbisComment + cover art) with 0 RAM buffering,
        // then capture packet #2 (`\x05vorbis` setup header).
        let mut setup_packet: Vec<u8> = Vec::new();
        let mut setup_complete = false;
        let mut packet_queue: VecDeque<Vec<u8>> = VecDeque::new();
        let mut packet_buf: Vec<u8> = Vec::new();
        let mut skipping_comment = true;
        let mut first_audio_offset = reader.stream_position().unwrap_or(start_offset);

        while skipping_comment {
            let page_start = reader.stream_position().unwrap_or(start_offset);
            let Some(page) = ogg_read_page_at_current(&mut reader, true)? else {
                return Err("unexpected EOF inside VorbisComment".to_string());
            };
            if page.serial != serial {
                continue;
            }
            let mut comment_end_idx: Option<usize> = None;
            for (idx, &seg) in page.segments.iter().enumerate() {
                if seg < 255 {
                    comment_end_idx = Some(idx);
                    break;
                }
            }
            if let Some(end_idx) = comment_end_idx {
                skipping_comment = false;
                if end_idx + 1 < page.segments.len() {
                    // Common in Ogg Vorbis: `\x05vorbis` setup starts on the same page right after `\x03vorbis`.
                    let comment_bytes: usize = page.segments[..=end_idx].iter().map(|&s| s as usize).sum();
                    let header_bytes = 27 + page.segments.len();
                    reader
                        .seek(SeekFrom::Start(page_start + (header_bytes + comment_bytes) as u64))
                        .map_err(|e| format!("ogg vorbis seek after comment: {e}"))?;
                    for &seg in &page.segments[end_idx + 1..] {
                        let len = seg as usize;
                        if !setup_complete {
                            if setup_packet.len() + len > Self::MAX_SETUP_PACKET_BYTES {
                                return Err("oversized Vorbis setup header".to_string());
                            }
                            if len > 0 {
                                let start = setup_packet.len();
                                setup_packet.resize(start + len, 0);
                                reader
                                    .read_exact(&mut setup_packet[start..start + len])
                                    .map_err(|e| format!("ogg vorbis setup io: {e}"))?;
                            }
                            if seg < 255 {
                                setup_complete = true;
                                first_audio_offset = reader.stream_position().unwrap_or(page_start);
                            }
                        } else {
                            // Rare muxer placed audio packets on the same page after setup header.
                            first_audio_offset = page_start;
                            if len > 0 {
                                let start = packet_buf.len();
                                packet_buf.resize(start + len, 0);
                                reader
                                    .read_exact(&mut packet_buf[start..start + len])
                                    .map_err(|e| format!("ogg vorbis tail io: {e}"))?;
                            }
                            if seg < 255 && !packet_buf.is_empty() {
                                packet_queue.push_back(std::mem::take(&mut packet_buf));
                            }
                        }
                    }
                    if setup_complete && packet_queue.is_empty() && packet_buf.is_empty() {
                        first_audio_offset = reader.stream_position().unwrap_or(page_start);
                    }
                } else {
                    first_audio_offset = reader.stream_position().unwrap_or(page_start);
                }
            }
        }

        // Finish reading packet #2 (`\x05vorbis` setup header) if it continues onto subsequent page(s).
        while !setup_complete {
            let page_start = reader.stream_position().unwrap_or(start_offset);
            let Some(page) = ogg_read_page_at_current(&mut reader, false)? else {
                return Err("unexpected EOF inside Vorbis setup header".to_string());
            };
            if page.serial != serial {
                continue;
            }
            let mut offset = 0usize;
            for &seg in &page.segments {
                let len = seg as usize;
                let end = (offset + len).min(page.body.len());
                if !setup_complete {
                    if setup_packet.len() + (end - offset) > Self::MAX_SETUP_PACKET_BYTES {
                        return Err("oversized Vorbis setup header".to_string());
                    }
                    setup_packet.extend_from_slice(&page.body[offset..end]);
                    offset = end;
                    if seg < 255 {
                        setup_complete = true;
                        first_audio_offset = reader.stream_position().unwrap_or(page_start);
                    }
                } else {
                    first_audio_offset = page_start;
                    if packet_buf.len() + (end - offset) <= Self::MAX_AUDIO_PACKET_BYTES {
                        packet_buf.extend_from_slice(&page.body[offset..end]);
                    } else {
                        packet_buf.clear();
                    }
                    offset = end;
                    if seg < 255 && !packet_buf.is_empty() {
                        packet_queue.push_back(std::mem::take(&mut packet_buf));
                    }
                }
            }
        }

        if setup_packet.len() < 7 || &setup_packet[0..7] != b"\x05vorbis" {
            return Err("invalid Ogg Vorbis setup header".to_string());
        }

        // Symphonia 0.5's `VorbisDecoder` expects raw `\x01vorbis` + `\x05vorbis` concatenated
        // sequentially in `CodecParameters::extra_data` (dropping `\x03vorbis` completely).
        let mut extra_data = Vec::with_capacity(ident_packet.len() + setup_packet.len());
        extra_data.extend_from_slice(&ident_packet);
        extra_data.extend_from_slice(&setup_packet);

        let mut cp = CodecParameters::new();
        cp.for_codec(CODEC_TYPE_VORBIS)
            .with_sample_rate(sample_rate)
            .with_extra_data(extra_data.into_boxed_slice());

        let decoder = symphonia::default::get_codecs()
            .make(&cp, &DecoderOptions::default())
            .map_err(|e| format!("vorbis codec init failed: {e}"))?;

        let saved_pos = reader.stream_position().unwrap_or(first_audio_offset);
        let duration = if known_duration > 0.0 {
            known_duration
        } else if let Some(last_g) = ogg_scan_last_granule(&mut reader, file_len, serial) {
            last_g as f64 / sample_rate as f64
        } else {
            0.0
        };
        let _ = reader.seek(SeekFrom::Start(saved_pos));

        let info = StreamFormat {
            codec: "OGG".to_string(),
            sample_rate,
            bit_depth: 16,
            channels,
            bitrate: 0,
            duration,
            lossless: false,
        };

        Ok(Self {
            reader,
            file_len,
            serial,
            first_audio_offset,
            sample_rate,
            decoder,
            sample_buf: None,
            info,
            packet_queue,
            packet_buf,
            pending: Vec::new(),
            pending_pos: 0,
            discard_samples: 0,
            skip_continued_packet: false,
            eof: false,
        })
    }

    fn next_audio_packet(&mut self) -> Option<Vec<u8>> {
        loop {
            if let Some(pkt) = self.packet_queue.pop_front() {
                return Some(pkt);
            }
            let page = match ogg_read_page_at_current(&mut self.reader, false) {
                Ok(Some(p)) => p,
                _ => {
                    self.eof = true;
                    return None;
                }
            };
            if page.serial != self.serial {
                continue;
            }
            if (page.header_type & 0x01) == 0 {
                self.packet_buf.clear();
                self.skip_continued_packet = false;
            }
            let mut offset = 0usize;
            for &seg in &page.segments {
                let len = seg as usize;
                let end = (offset + len).min(page.body.len());
                if self.skip_continued_packet {
                    offset = end;
                    if seg < 255 {
                        self.skip_continued_packet = false;
                    }
                    continue;
                }
                if self.packet_buf.len() + (end - offset) <= Self::MAX_AUDIO_PACKET_BYTES {
                    self.packet_buf.extend_from_slice(&page.body[offset..end]);
                } else {
                    self.packet_buf.clear();
                }
                offset = end;
                if seg < 255 {
                    let pkt = std::mem::take(&mut self.packet_buf);
                    if !pkt.is_empty()
                        && !pkt.starts_with(b"\x01vorbis")
                        && !pkt.starts_with(b"\x03vorbis")
                        && !pkt.starts_with(b"\x05vorbis")
                    {
                        self.packet_queue.push_back(pkt);
                    }
                }
            }
        }
    }

    fn decode_next_packet(&mut self) -> bool {
        let mut consecutive_errors: u32 = 0;
        loop {
            let Some(buf) = self.next_audio_packet() else {
                self.eof = true;
                return false;
            };
            let sym_pkt = Packet::new_from_boxed_slice(0, 0, 0, buf.into_boxed_slice());
            match self.decoder.decode(&sym_pkt) {
                Ok(decoded) => {
                    consecutive_errors = 0;
                    if decoded.frames() == 0 {
                        continue;
                    }
                    let spec = *decoded.spec();
                    if spec.rate > 0 && spec.rate != self.info.sample_rate {
                        self.info.sample_rate = spec.rate;
                        self.sample_rate = spec.rate;
                    }
                    let ch = spec.channels.count().max(1);
                    if ch as u16 != self.info.channels {
                        self.info.channels = ch as u16;
                    }
                    let need_new = self
                        .sample_buf
                        .as_ref()
                        .map(|b| b.capacity() < decoded.capacity())
                        .unwrap_or(true);
                    let sb = if need_new {
                        self.sample_buf
                            .insert(SampleBuffer::<f32>::new(decoded.capacity() as u64, spec))
                    } else {
                        self.sample_buf
                            .get_or_insert_with(|| SampleBuffer::<f32>::new(decoded.capacity() as u64, spec))
                    };
                    sb.copy_interleaved_ref(decoded);
                    let samples = sb.samples();
                    let total_frames = samples.len() / ch;
                    let skip = self.discard_samples.min(total_frames);
                    self.discard_samples -= skip;

                    self.pending.clear();
                    self.pending_pos = 0;
                    let slice = &samples[skip * ch..];
                    if ch == 1 {
                        for &s in slice {
                            let v = sanitize_sample(s);
                            self.pending.push([v, v]);
                        }
                    } else if ch == 2 {
                        for chunk in slice.chunks_exact(2) {
                            self.pending.push([
                                sanitize_sample(chunk[0]),
                                sanitize_sample(chunk[1]),
                            ]);
                        }
                    } else {
                        let weights = build_symphonia_downmix_weights(spec.channels, ch);
                        for chunk in slice.chunks_exact(ch) {
                            let mut l = 0.0_f32;
                            let mut r = 0.0_f32;
                            for (&s, w) in chunk.iter().zip(weights.iter()) {
                                l += s * w[0];
                                r += s * w[1];
                            }
                            self.pending.push([soft_limit_downmix(l), soft_limit_downmix(r)]);
                        }
                    }
                    if !self.pending.is_empty() {
                        return true;
                    }
                }
                Err(SymError::DecodeError(_)) => {
                    consecutive_errors += 1;
                    if consecutive_errors >= 64 {
                        self.eof = true;
                        return false;
                    }
                }
                Err(_) => {
                    self.eof = true;
                    return false;
                }
            }
        }
    }
}

impl AudioDecoder for StreamingOggVorbisDecoder {
    fn format(&self) -> StreamFormat {
        self.info.clone()
    }

    fn read_frames(&mut self, max_frames: usize) -> Vec<[f32; 2]> {
        let mut out = Vec::with_capacity(max_frames);
        while out.len() < max_frames {
            if self.pending_pos < self.pending.len() {
                let avail = self.pending.len() - self.pending_pos;
                let take = (max_frames - out.len()).min(avail);
                out.extend_from_slice(&self.pending[self.pending_pos..self.pending_pos + take]);
                self.pending_pos += take;
            } else if self.eof || !self.decode_next_packet() {
                break;
            }
        }
        out
    }

    fn seek(&mut self, seconds: f64) -> Result<(), String> {
        let sec = seconds.max(0.0);
        let sr = self.sample_rate.max(1) as u64;
        let target_granule = (sec * sr as f64) as u64;
        // 100 ms pre-roll so Vorbis MDCT overlap-add warms up click-free
        let preroll_target = target_granule.saturating_sub(sr / 10);

        self.packet_queue.clear();
        self.packet_buf.clear();
        self.pending.clear();
        self.pending_pos = 0;
        self.skip_continued_packet = true;
        self.eof = false;
        self.decoder.reset();

        if sec <= 0.05 {
            self.reader
                .seek(SeekFrom::Start(self.first_audio_offset))
                .map_err(|e| format!("ogg vorbis seek start: {e}"))?;
            self.discard_samples = 0;
            return Ok(());
        }

        let mut lo = self.first_audio_offset;
        let mut hi = self.file_len;
        let mut best_pos = self.first_audio_offset;
        let mut best_granule: u64 = 0;

        for _ in 0..24 {
            if hi.saturating_sub(lo) <= 8192 {
                break;
            }
            let mid = lo + (hi - lo) / 2;
            match ogg_find_page_granule_at(&mut self.reader, self.serial, mid) {
                Some((page_end, g)) => {
                    if g <= preroll_target {
                        best_pos = page_end;
                        best_granule = g;
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                None => {
                    hi = mid;
                }
            }
        }

        self.reader
            .seek(SeekFrom::Start(best_pos))
            .map_err(|e| format!("ogg vorbis seek target: {e}"))?;
        self.discard_samples = target_granule.saturating_sub(best_granule) as usize;
        Ok(())
    }
}

pub fn open_decoder(
    path_or_url: &str,
    headers: HashMap<String, String>,
    start_sec: f64,
    known_duration: f64,
) -> Result<Box<dyn AudioDecoder>, String> {
    let mut symphonia_err: Option<String> = None;
    if !path_or_url.starts_with("http://") && !path_or_url.starts_with("https://") {
        let p = Path::new(path_or_url);
        match SymphoniaDecoder::open(p) {
            Ok(mut dec) => {
                if start_sec > 0.05 {
                    let _ = dec.seek(start_sec);
                }
                return Ok(Box::new(dec));
            }
            Err(e) => {
                if let Ok(mut ogg_dec) = StreamingOggOpusDecoder::open(p, known_duration) {
                    if start_sec > 0.05 {
                        let _ = ogg_dec.seek(start_sec);
                    }
                    return Ok(Box::new(ogg_dec));
                }
                if let Ok(mut vorbis_dec) = StreamingOggVorbisDecoder::open(p, known_duration) {
                    if start_sec > 0.05 {
                        let _ = vorbis_dec.seek(start_sec);
                    }
                    return Ok(Box::new(vorbis_dec));
                }
                symphonia_err = Some(e);
            }
        }
    }
    #[cfg(feature = "desktop-subprocesses")]
    {
        let _ = symphonia_err;
        let ffmpeg = find_binary("ffmpeg")
            .ok_or_else(|| "FFmpeg not found (needed for streams or exotic codecs)".to_string())?;
        let dec = FfmpegPipeDecoder::open(
            path_or_url.to_string(),
            headers,
            ffmpeg,
            start_sec,
            known_duration,
        )?;
        Ok(Box::new(dec))
    }
    #[cfg(not(feature = "desktop-subprocesses"))]
    {
        let _ = (headers, known_duration);
        Err(match symphonia_err {
            Some(e) => format!("Unsupported audio format ({e})"),
            None => "Unsupported audio format (Symphonia could not decode this file)".to_string(),
        })
    }
}

#[cfg(test)]
mod universal_decoder_tests {
    use super::*;

    #[test]
    fn opus_head_does_not_attenuate_negative_r128_gain() {
        // OpusHead with -9.0 dB Q7.8 output_gain (-2304 = 0xF700 LE)
        let mut head = vec![0u8; 19];
        head[0..8].copy_from_slice(b"OpusHead");
        head[8] = 1; // version
        head[9] = 2; // stereo
        head[10..12].copy_from_slice(&312u16.to_le_bytes()); // pre-skip
        head[16..18].copy_from_slice(&(-2304i16).to_le_bytes()); // -9 dB
        head[18] = 0; // mapping family
        let (ch, skip, gain, family) = parse_opus_extra_data(&head, 2, 0);
        assert_eq!(ch, 2);
        assert_eq!(skip, 312);
        assert!((gain - 1.0).abs() < 1e-6, "negative R128 gain should not attenuate: {gain}");
        assert_eq!(family, 0);
    }

    #[test]
    fn opus_dops_mp4_atom_parses_correctly() {
        // MP4 dOps atom: version=0, ch=6, pre_skip=384 (BE), input_sr=48000, gain=0, family=1
        let mut dops = vec![0u8; 11];
        dops[0] = 0;
        dops[1] = 6;
        dops[2..4].copy_from_slice(&384u16.to_be_bytes());
        dops[4..8].copy_from_slice(&48000u32.to_be_bytes());
        dops[8..10].copy_from_slice(&0i16.to_be_bytes());
        dops[10] = 1;
        let (ch, skip, gain, family) = parse_opus_extra_data(&dops, 2, 0);
        assert_eq!(ch, 6);
        assert_eq!(skip, 384);
        assert!((gain - 1.0).abs() < 1e-6);
        assert_eq!(family, 1);
    }

    #[test]
    fn container_magic_scanner_finds_ogg_flac_and_mp4() {
        let mut buf = vec![0u8; 64];
        buf[20..24].copy_from_slice(b"OggS");
        assert_eq!(find_magic_in_slice(&buf), Some(20));

        let mut mp4 = vec![0u8; 64];
        mp4[12..16].copy_from_slice(&[0, 0, 0, 24]);
        mp4[16..20].copy_from_slice(b"ftyp");
        assert_eq!(find_magic_in_slice(&mp4), Some(12));
    }

    fn build_ogg_page(header_type: u8, granule: u64, serial: u32, seq: u32, segments: &[u8], body: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(27 + segments.len() + body.len());
        out.extend_from_slice(b"OggS");
        out.push(0); // version
        out.push(header_type);
        out.extend_from_slice(&granule.to_le_bytes());
        out.extend_from_slice(&serial.to_le_bytes());
        out.extend_from_slice(&seq.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // CRC placeholder
        out.push(segments.len() as u8);
        out.extend_from_slice(segments);
        out.extend_from_slice(body);
        out
    }

    #[test]
    fn streaming_ogg_opus_handles_oversized_opus_tags_packet() {
        let mut data = Vec::new();
        let serial = 0x1234_5678u32;
        let mut seq = 0u32;

        // Page 0: OpusHead (2ch, pre_skip=0, 48kHz, family=0)
        let mut head = vec![0u8; 19];
        head[0..8].copy_from_slice(b"OpusHead");
        head[8] = 1;
        head[9] = 2;
        head[12..16].copy_from_slice(&48_000u32.to_le_bytes());
        data.extend_from_slice(&build_ogg_page(0x02, 0, serial, seq, &[19], &head));
        seq += 1;

        // Pages 1..38: ~2.3 MiB OpusTags packet spanning 37 pages (exceeds Symphonia's max packet buffer)
        let mut first_tags_body = vec![b'A'; 255 * 255];
        first_tags_body[0..8].copy_from_slice(b"OpusTags");
        let full_segs = vec![255u8; 255];
        data.extend_from_slice(&build_ogg_page(0x00, 0, serial, seq, &full_segs, &first_tags_body));
        seq += 1;
        let cont_body = vec![b'B'; 255 * 255];
        for _ in 0..35 {
            data.extend_from_slice(&build_ogg_page(0x01, 0, serial, seq, &full_segs, &cont_body));
            seq += 1;
        }
        // Final OpusTags page terminating packet #1 with segment < 255
        data.extend_from_slice(&build_ogg_page(0x01, 0, serial, seq, &[16], &[0u8; 16]));
        seq += 1;

        // Page 38 & 39: 8 valid RFC 6716 20ms stereo CELT silent Opus frames (7680 samples total)
        let opus_pkt = [0xFCu8, 0xFF, 0xFE];
        let mut audio_body = Vec::new();
        let mut audio_segs = Vec::new();
        for _ in 0..4 {
            audio_segs.push(opus_pkt.len() as u8);
            audio_body.extend_from_slice(&opus_pkt);
        }
        data.extend_from_slice(&build_ogg_page(0x00, 3840, serial, seq, &audio_segs, &audio_body));
        seq += 1;
        data.extend_from_slice(&build_ogg_page(0x04, 7680, serial, seq, &audio_segs, &audio_body));

        let tmp = std::env::temp_dir().join("beats_oversized_opustags_test.opus");
        std::fs::write(&tmp, &data).expect("write temp opus");

        let mut dec = open_decoder(tmp.to_str().unwrap(), HashMap::new(), 0.0, 0.0)
            .expect("open_decoder should rescue oversized OpusTags via StreamingOggOpusDecoder");
        assert_eq!(dec.format().sample_rate, 48_000);
        assert_eq!(dec.format().channels, 2);
        let frames = dec.read_frames(8192);
        assert!(frames.len() >= 3840, "expected decoded frames, got {}", frames.len());
        dec.seek(0.0).expect("seek to 0 should succeed");
        let after_seek = dec.read_frames(1024);
        assert!(!after_seek.is_empty(), "should decode frames after seek");

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn he_aac_audio_specific_config_detection() {
        // Plain AAC-LC (AOT=2, 44.1kHz idx=4, stereo ch=2): 00010 0100 0010 000 -> 0x12, 0x10
        assert!(!is_he_aac_audio_specific_config(&[0x12, 0x10]));

        // Explicit hierarchical HE-AAC v1 (AOT=5 SBR, 24kHz idx=6, stereo ch=2, ext 48kHz idx=3):
        // 00101 0110 0010 0011 -> 0x2B, 0x11, 0x88, 0x00
        assert!(is_he_aac_audio_specific_config(&[0x2B, 0x11, 0x88, 0x00]));

        // Explicit hierarchical HE-AAC v2 (AOT=29 PS, 24kHz idx=6, mono ch=1):
        // 11101 0110 0001 0000 -> 0xEB, 0x08
        assert!(is_he_aac_audio_specific_config(&[0xEB, 0x08]));

        // Explicit backward-compatible SBR (AOT=2, 22.05kHz idx=7, stereo ch=2, GA=000,
        // syncExtensionType=0x2b7 [11b], extAot=5 [5b], sbrPresent=1 [1b], extSfIdx=4 [4b]):
        // 00010 0111 0010 000 01010110111 00101 1 0100 000
        // = 00010011 10010000 01010110 11100101 10100000
        assert!(is_he_aac_audio_specific_config(&[0x13, 0x90, 0x56, 0xE5, 0xA0]));

        // Backward-compatible extension with sbrPresent=0 must NOT be flagged as HE-AAC
        assert!(!is_he_aac_audio_specific_config(&[0x13, 0x90, 0x56, 0xE5, 0x00]));
    }

    struct LsbBitWriter {
        bytes: Vec<u8>,
        cur: u8,
        used: u8,
    }

    impl LsbBitWriter {
        fn new() -> Self {
            Self { bytes: Vec::new(), cur: 0, used: 0 }
        }
        fn write_bits(&mut self, val: u32, n: u8) {
            for i in 0..n {
                let bit = ((val >> i) & 1) as u8;
                self.cur |= bit << self.used;
                self.used += 1;
                if self.used == 8 {
                    self.bytes.push(self.cur);
                    self.cur = 0;
                    self.used = 0;
                }
            }
        }
        fn finish(mut self) -> Vec<u8> {
            if self.used > 0 {
                self.bytes.push(self.cur);
            }
            self.bytes
        }
    }

    fn build_minimal_vorbis_setup_packet() -> Vec<u8> {
        let mut bw = LsbBitWriter::new();
        for &b in b"\x05vorbis" {
            bw.write_bits(b as u32, 8);
        }
        // 1 codebook (count - 1 = 0): sync 0x564342, dim=1, entries=2, ordered lengths=[1,1], lookup=0
        bw.write_bits(0, 8);
        bw.write_bits(0x564342, 24);
        bw.write_bits(1, 16);
        bw.write_bits(2, 24);
        bw.write_bits(1, 1); // ordered = true
        bw.write_bits(0, 5); // current_length = 1
        bw.write_bits(2, 2); // number = 2 (ilog(2 - 0) = 2 bits) -> both entries length 1
        bw.write_bits(0, 4); // lookup_type = 0

        // 1 time domain transform (count - 1 = 0, value = 0)
        bw.write_bits(0, 6);
        bw.write_bits(0, 16);

        // 1 floor (Floor 1, 1 partition, class 0 dim=1 subclasses=0, mult=1, rangebits=1, X=[0,64,1])
        bw.write_bits(0, 6);
        bw.write_bits(1, 16); // floor_type = 1
        bw.write_bits(1, 5);  // partitions = 1
        bw.write_bits(0, 4);  // partition_class_list[0] = 0
        bw.write_bits(0, 3);  // class_dim[0] = 1 (0 + 1)
        bw.write_bits(0, 2);  // class_subclasses[0] = 0
        bw.write_bits(0, 8);  // subclass_book[0][0] = -1 (0 - 1)
        bw.write_bits(0, 2);  // multiplier = 1 (0 + 1)
        bw.write_bits(1, 4);  // rangebits = 1
        bw.write_bits(1, 1);  // X[2] = 1

        // 1 residue (type 0, begin=0, end=64, partition_size=32, classifications=1, classbook=0, cascade=0)
        bw.write_bits(0, 6);
        bw.write_bits(0, 16);
        bw.write_bits(0, 24);
        bw.write_bits(64, 24);
        bw.write_bits(31, 24);
        bw.write_bits(0, 6);
        bw.write_bits(0, 8);
        bw.write_bits(0, 3); // low_bits
        bw.write_bits(0, 1); // bitflag = 0 -> cascade[0] = 0

        // 1 mapping (type 0, submaps=1, coupling=0, reserved=0, time=0, floor=0, residue=0)
        bw.write_bits(0, 6);
        bw.write_bits(0, 16);
        bw.write_bits(0, 1);
        bw.write_bits(0, 1);
        bw.write_bits(0, 2);
        bw.write_bits(0, 8);
        bw.write_bits(0, 8);
        bw.write_bits(0, 8);

        // 1 mode (blockflag=0, windowtype=0, transformtype=0, mapping=0)
        bw.write_bits(0, 6);
        bw.write_bits(0, 1);
        bw.write_bits(0, 16);
        bw.write_bits(0, 16);
        bw.write_bits(0, 8);

        // framing_flag = 1
        bw.write_bits(1, 1);
        bw.finish()
    }

    #[test]
    fn streaming_ogg_vorbis_handles_oversized_vorbis_comment_packet() {
        let mut data = Vec::new();
        let serial = 0x564F_5242u32;
        let mut seq = 0u32;

        // Page 0: Vorbis I identification header (2ch, 44.1 kHz, blocksize_0=256, blocksize_1=256)
        let mut ident = Vec::with_capacity(30);
        ident.extend_from_slice(b"\x01vorbis");
        ident.extend_from_slice(&0u32.to_le_bytes()); // version
        ident.push(2); // stereo
        ident.extend_from_slice(&44_100u32.to_le_bytes()); // sample_rate
        ident.extend_from_slice(&0i32.to_le_bytes()); // bitrate_max
        ident.extend_from_slice(&128_000i32.to_le_bytes()); // bitrate_nom
        ident.extend_from_slice(&0i32.to_le_bytes()); // bitrate_min
        ident.push(0x88); // blocksize_0 = 256, blocksize_1 = 256
        ident.push(1); // framing_flag
        data.extend_from_slice(&build_ogg_page(0x02, 0, serial, seq, &[ident.len() as u8], &ident));
        seq += 1;

        // Pages 1..37: ~2.3 MiB VorbisComment packet (exceeds Symphonia's max Ogg packet buffer)
        let mut first_comment_body = vec![b'C'; 255 * 255];
        first_comment_body[0..7].copy_from_slice(b"\x03vorbis");
        let full_segs = vec![255u8; 255];
        data.extend_from_slice(&build_ogg_page(0x00, 0, serial, seq, &full_segs, &first_comment_body));
        seq += 1;
        let cont_body = vec![b'D'; 255 * 255];
        for _ in 0..35 {
            data.extend_from_slice(&build_ogg_page(0x01, 0, serial, seq, &full_segs, &cont_body));
            seq += 1;
        }

        // Final VorbisComment page sharing the same page with `\x05vorbis` setup header
        let setup = build_minimal_vorbis_setup_packet();
        let mut shared_body = vec![0u8; 16];
        shared_body.extend_from_slice(&setup);
        data.extend_from_slice(&build_ogg_page(
            0x01,
            0,
            serial,
            seq,
            &[16, setup.len() as u8],
            &shared_body,
        ));
        seq += 1;

        // Audio pages: 16 silent Vorbis I packets (first yields 0 overlap frames, remaining 15 yield 128 frames each = 1920 frames)
        let audio_segs = vec![1u8; 8];
        let audio_body = vec![0x00u8; 8];
        data.extend_from_slice(&build_ogg_page(0x00, 896, serial, seq, &audio_segs, &audio_body));
        seq += 1;
        data.extend_from_slice(&build_ogg_page(0x04, 1920, serial, seq, &audio_segs, &audio_body));

        let tmp = std::env::temp_dir().join("beats_oversized_vorbiscomment_test.ogg");
        std::fs::write(&tmp, &data).expect("write temp ogg vorbis");

        let mut dec = open_decoder(tmp.to_str().unwrap(), HashMap::new(), 0.0, 0.0)
            .expect("open_decoder should rescue oversized VorbisComment via StreamingOggVorbisDecoder");
        assert_eq!(dec.format().sample_rate, 44_100);
        assert_eq!(dec.format().channels, 2);
        let frames = dec.read_frames(1024);
        assert!(frames.len() >= 256, "expected decoded vorbis frames, got {}", frames.len());
        dec.seek(0.0).expect("seek to 0 should succeed");
        let after_seek = dec.read_frames(256);
        assert!(!after_seek.is_empty(), "should decode vorbis frames after seek");

        let _ = std::fs::remove_file(&tmp);
    }
}

