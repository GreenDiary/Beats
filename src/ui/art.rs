//! Bounded single-worker async cover artwork loader & true-LRU texture cache
//! (max 50 thumbnails @ 128px ≈ 3.1 MB RGBA; smooth scrolling with zero thread storms).
use crate::library::db::Track;
use crate::library::tags::{find_folder_art, get_embedded_art};
use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

const MAX_CACHED_TEXTURES: usize = 50;
const MAX_PENDING_JOBS: usize = 14;
const MAX_UPLOADS_PER_FRAME: usize = 3;
const MAX_MISSING_ENTRIES: usize = 512;
const REMOTE_RETRY_COOLDOWN: Duration = Duration::from_secs(30);
const THUMB_DIM: u32 = 128;
const HD_DIM: u32 = 512;

fn art_http_client() -> Option<&'static reqwest::blocking::Client> {
    static CLIENT: OnceLock<Option<reqwest::blocking::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::blocking::Client::builder()
                .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(6))
                .build()
                .ok()
        })
        .as_ref()
}

struct ArtJob {
    id: i64,
    path: String,
    source: String,
    thumb: Option<String>,
    folder_art_names: String,
    hd: bool,
}

struct WorkerQueue {
    pending: VecDeque<ArtJob>,
    ctx: Option<Context>,
}

struct CacheEntry {
    tex: TextureHandle,
    ambient: Color32,
    last_used: u64,
}

pub struct ArtCache {
    textures: HashMap<i64, CacheEntry>,
    hd_texture: Option<(i64, TextureHandle)>,
    hd_wanted: Option<i64>,
    hd_in_flight: Option<i64>,
    hd_missing: HashSet<i64>,
    lru_tick: u64,
    in_flight: HashSet<i64>,
    missing: HashSet<i64>,
    remote_retry_after: HashMap<i64, Instant>,
    queue: Arc<(Mutex<WorkerQueue>, Condvar)>,
    rx: Receiver<(i64, bool, bool, Option<(ColorImage, Color32)>)>,
}

impl ArtCache {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let queue = Arc::new((
            Mutex::new(WorkerQueue {
                pending: VecDeque::with_capacity(MAX_PENDING_JOBS),
                ctx: None,
            }),
            Condvar::new(),
        ));
        let worker_q = Arc::clone(&queue);
        let _ = thread::Builder::new()
            .name("beats-art-worker".into())
            .spawn(move || {
                let (lock, cvar) = &*worker_q;
                loop {
                    let (job, wake_ctx) = {
                        let mut q = match lock.lock() {
                            Ok(g) => g,
                            Err(e) => e.into_inner(),
                        };
                        while q.pending.is_empty() {
                            q = match cvar.wait(q) {
                                Ok(g) => g,
                                Err(e) => e.into_inner(),
                            };
                        }
                        // Pop from the back (LIFO) so the most recently visible covers decode first
                        // when the user scrolls rapidly through large libraries.
                        let Some(job) = q.pending.pop_back() else {
                            continue;
                        };
                        (job, q.ctx.clone())
                    };
                    let is_remote = job.source != "local";
                    let decoded = decode_job_thumb(&job);
                    if tx.send((job.id, is_remote, job.hd, decoded)).is_err() {
                        break;
                    }
                    if let Some(ctx) = wake_ctx {
                        ctx.request_repaint();
                    }
                }
            });

        Self {
            textures: HashMap::with_capacity(MAX_CACHED_TEXTURES),
            hd_texture: None,
            hd_wanted: None,
            hd_in_flight: None,
            hd_missing: HashSet::new(),
            lru_tick: 0,
            in_flight: HashSet::new(),
            missing: HashSet::new(),
            remote_retry_after: HashMap::new(),
            queue,
            rx,
        }
    }

    pub fn invalidate(&mut self, track_id: i64) {
        self.textures.remove(&track_id);
        if self.hd_texture.as_ref().is_some_and(|(id, _)| *id == track_id) {
            self.hd_texture = None;
        }
        if self.hd_wanted == Some(track_id) {
            self.hd_wanted = None;
        }
        if self.hd_in_flight == Some(track_id) {
            self.hd_in_flight = None;
        }
        self.hd_missing.remove(&track_id);
        self.missing.remove(&track_id);
        self.remote_retry_after.remove(&track_id);
    }

    /// Release cached cover textures when minimized/idle, optionally keeping only the active track.
    pub fn trim_to(&mut self, keep_id: Option<i64>) {
        self.textures.retain(|&k, _| Some(k) == keep_id);
        if self.hd_texture.as_ref().is_some_and(|(id, _)| Some(*id) != keep_id) {
            self.hd_texture = None;
        }
        if self.hd_wanted != keep_id {
            self.hd_wanted = None;
        }
        self.hd_in_flight = None;
        self.hd_missing.clear();
        self.missing.clear();
        self.remote_retry_after.clear();
        if let Ok(mut q) = self.queue.0.lock() {
            while let Some(dropped) = q.pending.pop_front() {
                self.in_flight.remove(&dropped.id);
            }
        }
    }

    pub fn poll(&mut self, ctx: &Context) {
        if let Ok(mut q) = self.queue.0.lock() {
            if q.ctx.is_none() {
                q.ctx = Some(ctx.clone());
            }
        }
        let mut uploaded = 0usize;
        while uploaded < MAX_UPLOADS_PER_FRAME {
            let Ok((id, is_remote, is_hd, img_opt)) = self.rx.try_recv() else {
                break;
            };
            if is_hd {
                if self.hd_in_flight == Some(id) {
                    self.hd_in_flight = None;
                }
                if let Some((img, _ambient)) = img_opt {
                    // Drop stale HD decode if user already skipped to another track (0 wasted GPU upload).
                    if self.hd_wanted == Some(id) {
                        uploaded += 1;
                        self.remote_retry_after.remove(&id);
                        // Single-slot HD texture (~1 MB RGBA): replacing drops the previous GPU texture immediately.
                        let tex = ctx.load_texture(format!("art_hd_{id}"), img, TextureOptions::LINEAR);
                        self.hd_texture = Some((id, tex));
                    }
                } else if is_remote {
                    if self.remote_retry_after.len() >= MAX_MISSING_ENTRIES {
                        self.remote_retry_after.clear();
                    }
                    self.remote_retry_after
                        .insert(id, Instant::now() + REMOTE_RETRY_COOLDOWN);
                } else {
                    if self.hd_missing.len() >= MAX_MISSING_ENTRIES {
                        self.hd_missing.clear();
                    }
                    self.hd_missing.insert(id);
                }
                continue;
            }
            self.in_flight.remove(&id);
            if let Some((img, ambient)) = img_opt {
                uploaded += 1;
                self.remote_retry_after.remove(&id);
                let tex = ctx.load_texture(format!("art_{id}"), img, TextureOptions::LINEAR);
                while self.textures.len() >= MAX_CACHED_TEXTURES {
                    let lru_key = self
                        .textures
                        .iter()
                        .min_by_key(|(_, entry)| entry.last_used)
                        .map(|(&k, _)| k);
                    if let Some(lru_key) = lru_key {
                        self.textures.remove(&lru_key);
                    } else {
                        break;
                    }
                }
                self.lru_tick = self.lru_tick.wrapping_add(1);
                self.textures.insert(
                    id,
                    CacheEntry {
                        tex,
                        ambient,
                        last_used: self.lru_tick,
                    },
                );
            } else if is_remote {
                // Transient offline/network failures use a short cooldown instead of permanent blacklisting
                if self.remote_retry_after.len() >= MAX_MISSING_ENTRIES {
                    self.remote_retry_after.clear();
                }
                self.remote_retry_after
                    .insert(id, Instant::now() + REMOTE_RETRY_COOLDOWN);
            } else {
                if self.missing.len() >= MAX_MISSING_ENTRIES {
                    self.missing.clear();
                }
                self.missing.insert(id);
            }
        }
        if uploaded >= MAX_UPLOADS_PER_FRAME {
            ctx.request_repaint();
        }
    }

    /// Return the cover's dominant dark ambient header color (for dynamic cross-fade backgrounds).
    pub fn accent_color(&self, track_id: i64) -> Option<Color32> {
        self.textures.get(&track_id).map(|e| e.ambient)
    }

    pub fn get(&mut self, track: &Track, folder_art_names: &str) -> Option<&TextureHandle> {
        if let Some(entry) = self.textures.get_mut(&track.id) {
            self.lru_tick = self.lru_tick.wrapping_add(1);
            entry.last_used = self.lru_tick;
            return Some(&entry.tex);
        }
        let remote_cooling = self
            .remote_retry_after
            .get(&track.id)
            .is_some_and(|until| Instant::now() < *until);
        if !self.in_flight.contains(&track.id) && !self.missing.contains(&track.id) && !remote_cooling {
            self.remote_retry_after.remove(&track.id);
            let (lock, cvar) = &*self.queue;
            if let Ok(mut q) = lock.lock() {
                // Drop oldest stale off-screen job when the queue is full so scrolling fast
                // never builds an unbounded backlog.
                while q.pending.len() >= MAX_PENDING_JOBS {
                    if let Some(evicted) = q.pending.pop_front() {
                        if evicted.hd {
                            if self.hd_in_flight == Some(evicted.id) {
                                self.hd_in_flight = None;
                            }
                        } else {
                            self.in_flight.remove(&evicted.id);
                        }
                    } else {
                        break;
                    }
                }
                q.pending.push_back(ArtJob {
                    id: track.id,
                    path: track.path.clone(),
                    source: track.source.clone(),
                    thumb: track.thumb.clone(),
                    folder_art_names: folder_art_names.to_string(),
                    hd: false,
                });
                self.in_flight.insert(track.id);
                cvar.notify_one();
            }
        }
        None
    }

    /// High-resolution single-slot cover texture (512px CatmullRom) strictly for the active
    /// Now Playing hero. Falls back instantaneously to the 128px cached thumbnail while decoding
    /// so there is zero blank flash and at most ~1 MB of extra VRAM in use at any time.
    pub fn get_hd(&mut self, track: &Track, folder_art_names: &str) -> Option<&TextureHandle> {
        self.hd_wanted = Some(track.id);
        if self.hd_texture.as_ref().is_some_and(|(id, _)| *id == track.id) {
            return self.hd_texture.as_ref().map(|(_, tex)| tex);
        }
        let remote_cooling = self
            .remote_retry_after
            .get(&track.id)
            .is_some_and(|until| Instant::now() < *until);
        if self.hd_in_flight != Some(track.id)
            && !self.hd_missing.contains(&track.id)
            && !self.missing.contains(&track.id)
            && !remote_cooling
        {
            let (lock, cvar) = &*self.queue;
            if let Ok(mut q) = lock.lock() {
                // Drop any superseded queued HD job so rapid track skipping never piles up HD decodes.
                q.pending.retain(|j| !j.hd);
                while q.pending.len() >= MAX_PENDING_JOBS {
                    if let Some(evicted) = q.pending.pop_front() {
                        if !evicted.hd {
                            self.in_flight.remove(&evicted.id);
                        }
                    } else {
                        break;
                    }
                }
                q.pending.push_back(ArtJob {
                    id: track.id,
                    path: track.path.clone(),
                    source: track.source.clone(),
                    thumb: track.thumb.clone(),
                    folder_art_names: folder_art_names.to_string(),
                    hd: true,
                });
                self.hd_in_flight = Some(track.id);
                cvar.notify_one();
            }
        }
        // Instant 128px fallback while the 512px HD texture finishes decoding (~10-25 ms)
        self.get(track, folder_art_names)
    }
}

fn extract_ambient_color(img: &ColorImage) -> Color32 {
    let mut r_sum = 0.0_f64;
    let mut g_sum = 0.0_f64;
    let mut b_sum = 0.0_f64;
    let mut w_sum = 0.0_f64;

    // Sample every 4th pixel for sub-millisecond dominant hue extraction
    for px in img.pixels.iter().step_by(4) {
        let r = px.r() as f64;
        let g = px.g() as f64;
        let b = px.b() as f64;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        if max < 28.0 || min > 235.0 {
            continue;
        }
        let sat = if max > 1.0 { (max - min) / max } else { 0.0 };
        // Prefer vibrant, mid-tone album colors just like Spotify's dynamic header glow
        let weight = 0.25 + sat * sat * 3.0;
        r_sum += r * weight;
        g_sum += g * weight;
        b_sum += b * weight;
        w_sum += weight;
    }

    if w_sum < 1.0 {
        return Color32::from_rgb(42, 42, 46);
    }
    let mut r = r_sum / w_sum;
    let mut g = g_sum / w_sum;
    let mut b = b_sum / w_sum;

    // Slightly boost saturation and normalize brightness into a dark readable header range (~36..86)
    let avg = (r + g + b) / 3.0;
    r = (avg + (r - avg) * 1.25).clamp(0.0, 255.0);
    g = (avg + (g - avg) * 1.25).clamp(0.0, 255.0);
    b = (avg + (b - avg) * 1.25).clamp(0.0, 255.0);

    let peak = r.max(g).max(b).max(1.0);
    let target_peak = 82.0_f64;
    let scale = (target_peak / peak).min(1.1);
    let r = (r * scale).clamp(24.0, 92.0) as u8;
    let g = (g * scale).clamp(24.0, 92.0) as u8;
    let b = (b * scale).clamp(24.0, 92.0) as u8;
    Color32::from_rgb(r, g, b)
}

fn decode_job_thumb(job: &ArtJob) -> Option<(ColorImage, Color32)> {
    let bytes = if job.source == "local" && !job.path.is_empty() {
        let p = Path::new(&job.path);
        get_embedded_art(p).or_else(|| {
            find_folder_art(p, &job.folder_art_names).and_then(|fp| std::fs::read(fp).ok())
        })
    } else {
        job.thumb.as_deref().and_then(|u| {
            art_http_client()?
                .get(u)
                .send()
                .ok()
                .filter(|r| r.status().is_success())
                .and_then(|r| r.bytes().ok())
                .map(|b| b.to_vec())
        })
    }?;
    let img = if job.hd {
        decode_square_hd(&bytes, HD_DIM)?
    } else {
        decode_square_thumb(&bytes, THUMB_DIM)?
    };
    let ambient = if job.hd {
        Color32::TRANSPARENT
    } else {
        extract_ambient_color(&img)
    };
    Some((img, ambient))
}

/// Trim dark letterbox/pillarbox bars on non-square images (e.g. YouTube hqdefault 4:3/16:9/9:16)
/// and center-crop to a clean 1:1 square. Already-square album covers pass through untouched.
fn crop_to_square(img: image::DynamicImage) -> image::DynamicImage {
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 || w == h {
        return img;
    }
    let rgb = img.to_rgb8();
    let is_dark_row = |y: u32| -> bool {
        let step = (w / 32).max(1);
        let mut x = 0;
        while x < w {
            let p = rgb.get_pixel(x, y).0;
            if p[0] > 18 || p[1] > 18 || p[2] > 18 {
                return false;
            }
            x += step;
        }
        true
    };
    let is_dark_col = |x: u32, y0: u32, y1: u32| -> bool {
        let span = y1.saturating_sub(y0);
        let step = (span / 32).max(1);
        let mut y = y0;
        while y < y1 {
            let p = rgb.get_pixel(x, y).0;
            if p[0] > 18 || p[1] > 18 || p[2] > 18 {
                return false;
            }
            y += step;
        }
        true
    };
    let max_trim_y = h / 4;
    let mut top = 0u32;
    while top < max_trim_y && top + 16 < h && is_dark_row(top) {
        top += 1;
    }
    let mut bottom = h;
    while h - bottom < max_trim_y && bottom > top + 16 && is_dark_row(bottom - 1) {
        bottom -= 1;
    }
    let max_trim_x = w / 4;
    let mut left = 0u32;
    while left < max_trim_x && left + 16 < w && is_dark_col(left, top, bottom) {
        left += 1;
    }
    let mut right = w;
    while w - right < max_trim_x && right > left + 16 && is_dark_col(right - 1, top, bottom) {
        right -= 1;
    }

    let cw = right.saturating_sub(left);
    let ch = bottom.saturating_sub(top);
    let trimmed = if cw >= 32 && ch >= 32 && (left > 0 || top > 0 || right < w || bottom < h) {
        img.crop_imm(left, top, cw, ch)
    } else {
        img
    };
    let (tw, th) = (trimmed.width(), trimmed.height());
    let side = tw.min(th);
    if tw != th && side > 0 {
        trimmed.crop_imm((tw - side) / 2, (th - side) / 2, side, side)
    } else {
        trimmed
    }
}

pub fn decode_square_thumb(raw: &[u8], max_dim: u32) -> Option<ColorImage> {
    let img = crop_to_square(image::load_from_memory(raw).ok()?);
    let resized = img
        .resize_exact(max_dim, max_dim, image::imageops::FilterType::Triangle)
        .to_rgba8();
    drop(img);
    let (w, h) = resized.dimensions();
    Some(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        resized.as_raw(),
    ))
}

fn decode_square_hd(raw: &[u8], max_dim: u32) -> Option<ColorImage> {
    let img = crop_to_square(image::load_from_memory(raw).ok()?);
    let side = img.width().min(img.height());
    // Avoid upscaling small embedded covers beyond their native resolution (prevents soft haloing).
    let target = side.clamp(THUMB_DIM, max_dim);
    let rgba = if img.width() == target && img.height() == target {
        img.to_rgba8()
    } else {
        img.resize_exact(target, target, image::imageops::FilterType::CatmullRom)
            .to_rgba8()
    };
    drop(img);
    let (w, h) = rgba.dimensions();
    Some(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        rgba.as_raw(),
    ))
}

/// Extract/fetch the active track's cover art and write a lightweight 300x300 JPEG to a single
/// overwritten temp file so Windows SMTC can display live Now Playing artwork with minimal footprint.
pub fn export_smtc_cover(track: &Track, folder_art_names: &str) -> Option<String> {
    let bytes = if track.source == "local" && !track.path.is_empty() {
        let p = Path::new(&track.path);
        get_embedded_art(p).or_else(|| {
            find_folder_art(p, folder_art_names).and_then(|fp| std::fs::read(fp).ok())
        })
    } else {
        track.thumb.as_deref().and_then(|u| {
            art_http_client()?
                .get(u)
                .send()
                .ok()
                .filter(|r| r.status().is_success())
                .and_then(|r| r.bytes().ok())
                .map(|b| b.to_vec())
        })
    }?;
    let img = crop_to_square(image::load_from_memory(&bytes).ok()?);
    let resized = img
        .resize_exact(300, 300, image::imageops::FilterType::Triangle)
        .to_rgb8();
    let tmp_dir = std::env::temp_dir();
    let out_name = format!("beats_smtc_{}.jpg", track.id);
    let out_path = tmp_dir.join(&out_name);
    // Clean up any previous track's SMTC cover file so temp storage stays ~20 KB
    if let Ok(entries) = std::fs::read_dir(&tmp_dir) {
        for e in entries.flatten() {
            let fname = e.file_name();
            let s = fname.to_string_lossy();
            if s.starts_with("beats_smtc_") && s.ends_with(".jpg") && s != out_name {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    resized.save_with_format(&out_path, image::ImageFormat::Jpeg).ok()?;
    // souvlaki strips "file://" and hands the remainder to WinRT StorageFile::GetFileFromPathAsync,
    // which requires a native Windows path with backslashes and no leading slash (file://C:\...).
    #[cfg(windows)]
    {
        Some(format!("file://{}", out_path.display()))
    }
    #[cfg(not(windows))]
    {
        Some(format!("file://{}", out_path.to_string_lossy()))
    }
}

/// Remove any temporary SMTC cover file on application exit so zero temp storage remains.
pub fn cleanup_smtc_covers() {
    let tmp_dir = std::env::temp_dir();
    if let Ok(entries) = std::fs::read_dir(&tmp_dir) {
        for e in entries.flatten() {
            let fname = e.file_name();
            let s = fname.to_string_lossy();
            if s.starts_with("beats_smtc_") && s.ends_with(".jpg") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}
