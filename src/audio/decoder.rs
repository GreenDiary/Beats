//! Multi-format audio decoder: Symphonia native decoding + FFmpeg subprocess pipe fallback.
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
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
}

impl SymphoniaDecoder {
    pub fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("open failed: {e}"))?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        let probed = symphonia::default::get_probe()
            .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
            .map_err(|e| format!("probe failed: {e}"))?;
        let reader = probed.format;

        let track = reader
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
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
        })
    }

    fn decode_next_packet(&mut self) -> bool {
        loop {
            let packet = match self.reader.next_packet() {
                Ok(p) => p,
                Err(SymError::IoError(_)) | Err(SymError::ResetRequired) => {
                    self.eof = true;
                    return false;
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
                    let spec = *decoded.spec();
                    let ch = spec.channels.count().max(1);
                    let need_new = self
                        .sample_buf
                        .as_ref()
                        .map(|b| b.capacity() < decoded.capacity())
                        .unwrap_or(true);
                    if need_new {
                        self.sample_buf =
                            Some(SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
                    }
                    let sb = self.sample_buf.as_mut().unwrap();
                    sb.copy_interleaved_ref(decoded);
                    let samples = sb.samples();
                    self.pending.clear();
                    self.pending_pos = 0;
                    for chunk in samples.chunks(ch) {
                        let l = chunk[0];
                        let r = if ch >= 2 { chunk[1] } else { l };
                        self.pending.push([l, r]);
                    }
                    if !self.pending.is_empty() {
                        return true;
                    }
                }
                Err(SymError::DecodeError(_)) => continue,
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
        Ok(())
    }
}

/// FFmpeg subprocess pipe decoder (used for HTTP streams and exotic local codecs).
pub struct FfmpegPipeDecoder {
    source: String,
    headers: HashMap<String, String>,
    ffmpeg_bin: String,
    info: StreamFormat,
    child: Option<Child>,
    stdout: Option<ChildStdout>,
}

impl FfmpegPipeDecoder {
    pub fn open(
        source: String,
        headers: HashMap<String, String>,
        ffmpeg_bin: String,
        start_sec: f64,
        duration: f64,
    ) -> Result<Self, String> {
        let info = StreamFormat {
            codec: if source.starts_with("http") {
                "STREAM".into()
            } else {
                "FFMPEG".into()
            },
            sample_rate: 48000,
            bit_depth: 32,
            channels: 2,
            bitrate: 0,
            duration,
            lossless: false,
        };
        let mut dec = Self {
            source,
            headers,
            ffmpeg_bin,
            info,
            child: None,
            stdout: None,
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
            cmd.args(["-reconnect", "1", "-reconnect_streamed", "1", "-reconnect_delay_max", "5"]);
            if !self.headers.is_empty() {
                let mut hdr = String::new();
                for (k, v) in &self.headers {
                    let ck = k.replace(['\r', '\n'], "");
                    let cv = v.replace(['\r', '\n'], "");
                    hdr.push_str(&ck);
                    hdr.push_str(": ");
                    hdr.push_str(&cv);
                    hdr.push_str("\r\n");
                }
                cmd.args(["-headers", &hdr]);
            }
        }
        if start_sec > 0.05 {
            cmd.args(["-ss", &format!("{:.3}", start_sec)]);
        }
        cmd.args([
            "-i",
            &self.source,
            "-vn",
            "-f",
            "f32le",
            "-ac",
            "2",
            "-ar",
            "48000",
            "pipe:1",
        ]);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to launch ffmpeg ({}): {e}", self.ffmpeg_bin))?;
        self.stdout = child.stdout.take();
        self.child = Some(child);
        Ok(())
    }

    fn kill(&mut self) {
        self.stdout = None;
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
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
        let Some(ref mut out_stream) = self.stdout else {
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

    fn seek(&mut self, seconds: f64) -> Result<(), String> {
        self.spawn(seconds.max(0.0))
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
