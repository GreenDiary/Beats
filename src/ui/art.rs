//! Async cover artwork loader & texture cache for local embedded art, folder art, and stream thumbnails.
use crate::library::db::Track;
use crate::library::tags::{find_folder_art, get_embedded_art};
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

pub struct ArtCache {
    textures: HashMap<i64, TextureHandle>,
    in_flight: HashSet<i64>,
    missing: HashSet<i64>,
    tx: Sender<(i64, Option<ColorImage>)>,
    rx: Receiver<(i64, Option<ColorImage>)>,
}

impl ArtCache {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            textures: HashMap::new(),
            in_flight: HashSet::new(),
            missing: HashSet::new(),
            tx,
            rx,
        }
    }

    pub fn invalidate(&mut self, track_id: i64) {
        self.textures.remove(&track_id);
        self.missing.remove(&track_id);
    }

    pub fn poll(&mut self, ctx: &Context) {
        while let Ok((id, img_opt)) = self.rx.try_recv() {
            self.in_flight.remove(&id);
            if let Some(img) = img_opt {
                let tex = ctx.load_texture(format!("art_{id}"), img, TextureOptions::LINEAR);
                if self.textures.len() > 240 {
                    if let Some(&first_key) = self.textures.keys().next() {
                        self.textures.remove(&first_key);
                    }
                }
                self.textures.insert(id, tex);
            } else {
                self.missing.insert(id);
            }
        }
    }

    pub fn get(&mut self, track: &Track, folder_art_names: &str) -> Option<&TextureHandle> {
        if self.textures.contains_key(&track.id) {
            return self.textures.get(&track.id);
        }
        if !self.in_flight.contains(&track.id) && !self.missing.contains(&track.id) {
            self.in_flight.insert(track.id);
            let id = track.id;
            let path = track.path.clone();
            let source = track.source.clone();
            let thumb = track.thumb.clone();
            let names = folder_art_names.to_string();
            let tx = self.tx.clone();
            thread::spawn(move || {
                let bytes = if source == "local" && !path.is_empty() {
                    let p = Path::new(&path);
                    get_embedded_art(p).or_else(|| {
                        find_folder_art(p, &names).and_then(|fp| std::fs::read(fp).ok())
                    })
                } else {
                    thumb.as_deref().and_then(|u| {
                        reqwest::blocking::get(u)
                            .ok()
                            .and_then(|r| r.bytes().ok())
                            .map(|b| b.to_vec())
                    })
                };
                let color_img = bytes.and_then(|raw| decode_square_thumb(&raw, 256));
                let _ = tx.send((id, color_img));
            });
        }
        None
    }
}

pub fn decode_square_thumb(raw: &[u8], max_dim: u32) -> Option<ColorImage> {
    let img = image::load_from_memory(raw).ok()?;
    let resized = img.thumbnail(max_dim, max_dim).to_rgba8();
    let (w, h) = resized.dimensions();
    Some(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        resized.as_raw(),
    ))
}
