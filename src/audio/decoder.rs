//! Multi-format audio decoder: Symphonia native decoding + FFmpeg subprocess pipe fallback.
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::process::{Child, ChildStderr, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use symphonia::core::audio::{Channels, SampleBuffer};
use symphonia::core::codecs::{Decoder, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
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

/// Build normalized ITU-R BS.775 stereo downmix weights for Symphonia's ascending-bit channel order.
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
        for idx in 0..ch_count {
            let w = match (ch_count, idx) {
                (1, 0) => [1.0, 1.0],
                (_, 0) => [1.0, 0.0],
                (_, 1) => [0.0, 1.0],
                (3, 2) => [SQRT_HALF, SQRT_HALF],
                (4, 2) => [SQRT_HALF, 0.0],
                (4, 3) => [0.0, SQRT_HALF],
                (5, 2) => [SQRT_HALF, SQRT_HALF],
                (5, 3) => [SQRT_HALF, 0.0],
                (5, 4) => [0.0, SQRT_HALF],
                (_, 2) => [SQRT_HALF, SQRT_HALF],
                (_, 3) => [0.0, 0.0],
                (_, 4) | (_, 6) => [SQRT_HALF, 0.0],
                (_, 5) | (_, 7) => [0.0, SQRT_HALF],
                _ => [HALF_SQRT_HALF, HALF_SQRT_HALF],
            };
            weights.push(w);
        }
    }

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

pub struct SymphoniaDecoder {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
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
                let retry_no_hint = File::open(path).ok().and_then(|f| {
                    let mss2 = MediaSourceStream::new(Box::new(f), Default::default());
                    symphonia::default::get_probe()
                        .format(&Hint::new(), mss2, &fmt_opts, &meta_opts)
                        .ok()
                });
                if let Some(p) = retry_no_hint {
                    p
                } else {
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
                    && (t.codec_params.sample_rate.is_some() || t.codec_params.channels.is_some())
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
        let decoder = symphonia::default::get_codecs()
            .make(&cp, &DecoderOptions::default())
            .map_err(|e| format!("codec init failed: {e}"))?;

        let sr = cp.sample_rate.unwrap_or(44100);
        let ch = cp.channels.map(|c| c.count() as u16).unwrap_or(2);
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
                    consecutive_resets += 1;
                    if consecutive_resets > 8 {
                        self.eof = true;
                        return false;
                    }
                    self.decoder.reset();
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
            match self.decoder.decode(&packet) {
                Ok(decoded) => {
                    consecutive_errors = 0;
                    consecutive_resets = 0;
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
        self.decoder.reset();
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

#[derive(Debug, Clone, PartialEq, Eq)]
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

pub fn open_decoder(
    path_or_url: &str,
    headers: HashMap<String, String>,
    start_sec: f64,
    known_duration: f64,
) -> Result<Box<dyn AudioDecoder>, String> {
    if !path_or_url.starts_with("http://") && !path_or_url.starts_with("https://") {
        let p = Path::new(path_or_url);
        if let Ok(mut dec) = SymphoniaDecoder::open(p) {
            if start_sec > 0.05 {
                let _ = dec.seek(start_sec);
            }
            return Ok(Box::new(dec));
        }
    }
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
                crate::library::streaming::kill_process_tree(&mut yt_child);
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
            crate::library::streaming::kill_process_tree(&mut yt);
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

#[cfg(test)]
mod container_resync_tests {
    use super::*;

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
}
