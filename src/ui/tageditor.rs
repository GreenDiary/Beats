//! Batch Tag Editor viewport: edit metadata, artwork (file/paste/iTunes), auto-number, title case, tags <-> filename, rename.
use crate::library::db::{Library, Track};
use crate::library::lyrics::{lrclib_fetch, save_lyrics};
use crate::library::tags::{
    fetch_itunes_artwork, filename_from_tags, find_folder_art, get_embedded_art,
    get_embedded_lyrics, parse_from_filename, read_tags, write_tags, TagPatch,
};
use crate::ui::art::decode_square_thumb;
use crate::ui::style::{
    card_frame, pill_button, ACCENT_GREEN, ACCENT_RED, ACCENT_WHITE, BG_BLACK, BORDER_HAIRLINE,
    TEXT_SECONDARY,
};
use egui::{Context, TextureHandle, TextureOptions, ViewportBuilder, ViewportId};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

enum AsyncMsg {
    Art(Result<Vec<u8>, String>),
    Lyrics(Option<String>),
}

pub struct TagEditorState {
    pub open: bool,
    pub tracks: Vec<Track>,
    pub title: String,
    pub artist: String,
    pub albumartist: String,
    pub album: String,
    pub genre: String,
    pub year: String,
    pub track_num: String,
    pub track_total: String,
    pub disc_num: String,
    pub disc_total: String,
    pub composer: String,
    pub comment: String,
    pub lyrics: String,
    pub rename_pattern: String,
    pub art_bytes: Option<Vec<u8>>,
    pub art_removed: bool,
    pub art_changed: bool,
    pub art_tex: Option<TextureHandle>,
    pub status: String,
    pub status_is_error: bool,
    tx: Sender<AsyncMsg>,
    rx: Receiver<AsyncMsg>,
}

impl TagEditorState {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            open: false,
            tracks: Vec::new(),
            title: String::new(),
            artist: String::new(),
            albumartist: String::new(),
            album: String::new(),
            genre: String::new(),
            year: String::new(),
            track_num: String::new(),
            track_total: String::new(),
            disc_num: String::new(),
            disc_total: String::new(),
            composer: String::new(),
            comment: String::new(),
            lyrics: String::new(),
            rename_pattern: "%track% - %artist% - %title%".into(),
            art_bytes: None,
            art_removed: false,
            art_changed: false,
            art_tex: None,
            status: String::new(),
            status_is_error: false,
            tx,
            rx,
        }
    }

    pub fn open_for(&mut self, tracks: Vec<Track>, ctx: &Context) {
        if tracks.is_empty() {
            return;
        }
        self.open = true;
        self.tracks = tracks;
        self.art_changed = false;
        self.art_removed = false;
        self.status.clear();
        self.status_is_error = false;

        let first = &self.tracks[0];
        let multi = self.tracks.len() > 1;
        let same = |f: fn(&Track) -> &str| -> String {
            if !multi || self.tracks.iter().all(|t| f(t) == f(first)) {
                f(first).to_string()
            } else {
                String::new()
            }
        };

        self.title = if multi { String::new() } else { first.title.clone() };
        self.artist = same(|t| &t.artist);
        self.albumartist = same(|t| &t.albumartist);
        self.album = same(|t| &t.album);
        self.genre = same(|t| &t.genre);
        self.composer = same(|t| &t.composer);
        self.comment = same(|t| &t.comment);
        self.year = if first.year > 0 { first.year.to_string() } else { String::new() };
        self.track_num = if !multi && first.track > 0 {
            first.track.to_string()
        } else {
            String::new()
        };
        self.track_total = if first.tracktotal > 0 {
            first.tracktotal.to_string()
        } else {
            String::new()
        };
        self.disc_num = if first.disc > 0 { first.disc.to_string() } else { String::new() };
        self.disc_total = if first.disctotal > 0 {
            first.disctotal.to_string()
        } else {
            String::new()
        };

        self.lyrics = if !multi && first.source == "local" {
            get_embedded_lyrics(Path::new(&first.path)).unwrap_or_default()
        } else {
            String::new()
        };

        self.art_bytes = if first.source == "local" {
            get_embedded_art(Path::new(&first.path))
        } else {
            None
        };
        self.refresh_tex(ctx);
    }

    fn refresh_tex(&mut self, ctx: &Context) {
        self.art_tex = self.art_bytes.as_deref().and_then(|b| {
            decode_square_thumb(b, 256)
                .map(|img| ctx.load_texture("tag_editor_art", img, TextureOptions::LINEAR))
        });
    }

    /// Renders the Tag Editor viewport. Returns `true` if tracks were modified.
    pub fn show(&mut self, ctx: &Context, lib: &Library, folder_art_names: &str) -> bool {
        if !self.open {
            return false;
        }
        let mut modified = false;

        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                AsyncMsg::Art(Ok(bytes)) => {
                    self.art_bytes = Some(bytes);
                    self.art_changed = true;
                    self.art_removed = false;
                    self.refresh_tex(ctx);
                    self.status = "Fetched artwork from iTunes".into();
                    self.status_is_error = false;
                }
                AsyncMsg::Art(Err(e)) => {
                    self.status = format!("Artwork lookup failed: {e}");
                    self.status_is_error = true;
                }
                AsyncMsg::Lyrics(Some(l)) => {
                    self.lyrics = l;
                    self.status = "Fetched lyrics from LRCLIB".into();
                    self.status_is_error = false;
                }
                AsyncMsg::Lyrics(None) => {
                    self.status = "No lyrics found on LRCLIB".into();
                    self.status_is_error = true;
                }
            }
        }

        let title = if self.tracks.len() == 1 {
            format!("Edit Tags — {}", self.tracks[0].title)
        } else {
            format!("Batch Edit Tags — {} tracks", self.tracks.len())
        };

        let builder = ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([720.0, 620.0])
            .with_min_inner_size([600.0, 500.0]);

        ctx.show_viewport_immediate(ViewportId::from_hash_of("beats_tag_editor"), builder, |vctx, _| {
            if vctx.input(|i| i.viewport().close_requested()) {
                self.open = false;
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::none().fill(BG_BLACK).inner_margin(16.0))
                .show(vctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("TAG EDITOR")
                                .monospace()
                                .strong()
                                .color(ACCENT_WHITE),
                        );
                        ui.label(
                            egui::RichText::new(format!("({} selected)", self.tracks.len()))
                                .small()
                                .color(TEXT_SECONDARY),
                        );
                    });
                    ui.add_space(10.0);

                    egui::ScrollArea::vertical().max_height((ui.available_height() - 48.0).max(200.0)).show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            // Left: Artwork column (explicit vertical layout so buttons never stack!)
                            card_frame().show(ui, |ui| {
                                ui.vertical(|ui| {
                                ui.set_width(172.0);
                                if let Some(ref tex) = self.art_tex {
                                    ui.add(
                                        egui::Image::new(tex)
                                            .max_size(egui::vec2(160.0, 160.0))
                                            .rounding(8.0),
                                    );
                                } else {
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::vec2(160.0, 160.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_stroke(
                                        rect,
                                        8.0,
                                        egui::Stroke::new(1.0_f32, BORDER_HAIRLINE),
                                    );
                                    ui.painter().text(
                                        rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        "NO ART",
                                        egui::FontId::monospace(12.0),
                                        TEXT_SECONDARY,
                                    );
                                }
                                ui.add_space(8.0);
                                ui.add_space(4.0);
                                if ui.add_sized(egui::vec2(164.0, 28.0), egui::Button::new("Choose image…")).clicked() {
                                    if let Some(p) = rfd::FileDialog::new()
                                        .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                                        .pick_file()
                                    {
                                        if let Ok(bytes) = std::fs::read(&p) {
                                            self.art_bytes = Some(bytes);
                                            self.art_changed = true;
                                            self.art_removed = false;
                                            self.refresh_tex(vctx);
                                        }
                                    }
                                }
                                ui.add_space(4.0);
                                if ui.add_sized(egui::vec2(164.0, 28.0), egui::Button::new("Paste clipboard")).clicked() {
                                    if let Ok(mut cb) = arboard::Clipboard::new() {
                                        if let Ok(img) = cb.get_image() {
                                            let mut png_bytes = Vec::new();
                                            let rgba = image::RgbaImage::from_raw(
                                                img.width as u32,
                                                img.height as u32,
                                                img.bytes.into_owned(),
                                            );
                                            if let Some(buf) = rgba {
                                                let dyn_img = image::DynamicImage::ImageRgba8(buf);
                                                let mut cursor = std::io::Cursor::new(&mut png_bytes);
                                                if dyn_img.write_to(&mut cursor, image::ImageFormat::Png).is_ok() {
                                                    self.art_bytes = Some(png_bytes);
                                                    self.art_changed = true;
                                                    self.art_removed = false;
                                                    self.refresh_tex(vctx);
                                                    self.status = "Pasted artwork from clipboard".into();
                                                    self.status_is_error = false;
                                                }
                                            }
                                        }
                                    }
                                }
                                ui.add_space(4.0);
                                if ui.add_sized(egui::vec2(164.0, 28.0), egui::Button::new("Use folder art")).clicked() {
                                    if let Some(first) = self.tracks.first() {
                                        if let Some(fp) = find_folder_art(Path::new(&first.path), folder_art_names) {
                                            if let Ok(bytes) = std::fs::read(&fp) {
                                                self.art_bytes = Some(bytes);
                                                self.art_changed = true;
                                                self.art_removed = false;
                                                self.refresh_tex(vctx);
                                                self.status = "Loaded folder artwork".into();
                                                self.status_is_error = false;
                                            }
                                        }
                                    }
                                }
                                ui.add_space(4.0);
                                if ui.add_sized(egui::vec2(164.0, 28.0), egui::Button::new("Fetch online (iTunes)")).clicked() {
                                    let a = self.artist.clone();
                                    let q = if !self.album.is_empty() {
                                        self.album.clone()
                                    } else {
                                        self.title.clone()
                                    };
                                    let tx = self.tx.clone();
                                    self.status = "Searching iTunes…".into();
                                    self.status_is_error = false;
                                    thread::spawn(move || {
                                        let _ = tx.send(AsyncMsg::Art(fetch_itunes_artwork(&a, &q)));
                                    });
                                }
                                ui.add_space(4.0);
                                if ui.add_sized(egui::vec2(164.0, 28.0), egui::Button::new("Remove art")).clicked() {
                                    self.art_bytes = None;
                                    self.art_tex = None;
                                    self.art_changed = true;
                                    self.art_removed = true;
                                }
                                });
                            });

                            ui.add_space(12.0);

                            // Right: Metadata fields
                            ui.vertical(|ui| {
                                egui::Grid::new("tag_fields")
                                    .num_columns(2)
                                    .spacing([10.0, 8.0])
                                    .show(ui, |ui| {
                                        let multi = self.tracks.len() > 1;
                                        if !multi {
                                            ui.label("Title");
                                            ui.add(egui::TextEdit::singleline(&mut self.title).desired_width(360.0));
                                            ui.end_row();
                                        }
                                        ui.label("Artist");
                                        ui.add(egui::TextEdit::singleline(&mut self.artist).desired_width(360.0));
                                        ui.end_row();

                                        ui.label("Album Artist");
                                        ui.add(egui::TextEdit::singleline(&mut self.albumartist).desired_width(360.0));
                                        ui.end_row();

                                        ui.label("Album");
                                        ui.add(egui::TextEdit::singleline(&mut self.album).desired_width(360.0));
                                        ui.end_row();

                                        ui.label("Genre");
                                        ui.add(egui::TextEdit::singleline(&mut self.genre).desired_width(360.0));
                                        ui.end_row();

                                        ui.label("Year / Track");
                                        ui.horizontal(|ui| {
                                            ui.add(egui::TextEdit::singleline(&mut self.year).desired_width(64.0).hint_text("Year"));
                                            ui.add(egui::TextEdit::singleline(&mut self.track_num).desired_width(48.0).hint_text("#"));
                                            ui.label("/");
                                            ui.add(egui::TextEdit::singleline(&mut self.track_total).desired_width(48.0).hint_text("Total"));
                                            ui.label("Disc");
                                            ui.add(egui::TextEdit::singleline(&mut self.disc_num).desired_width(40.0));
                                            ui.label("/");
                                            ui.add(egui::TextEdit::singleline(&mut self.disc_total).desired_width(40.0));
                                        });
                                        ui.end_row();

                                        ui.label("Composer");
                                        ui.add(egui::TextEdit::singleline(&mut self.composer).desired_width(360.0));
                                        ui.end_row();

                                        ui.label("Comment");
                                        ui.add(egui::TextEdit::singleline(&mut self.comment).desired_width(360.0));
                                        ui.end_row();
                                    });

                                ui.add_space(10.0);
                                // Batch tools row
                                ui.horizontal_wrapped(|ui| {
                                    if ui.small_button("Auto-number").clicked() {
                                        let total = self.tracks.len() as i32;
                                        for (i, t) in self.tracks.iter().enumerate() {
                                            let _ = write_tags(
                                                Path::new(&t.path),
                                                &TagPatch {
                                                    track: Some((i + 1) as i32),
                                                    tracktotal: Some(total),
                                                    ..Default::default()
                                                },
                                            );
                                            let rescanned = read_tags(Path::new(&t.path), &t.folder);
                                            let _ = lib.upsert_track(&rescanned);
                                        }
                                        modified = true;
                                        self.status = format!("Auto-numbered {total} tracks");
                                        self.status_is_error = false;
                                    }
                                    if ui.small_button("Title Case").clicked() {
                                        self.title = to_title_case(&self.title);
                                        self.album = to_title_case(&self.album);
                                    }
                                    if ui.small_button("Tags from Filename").clicked() {
                                        if let Some(first) = self.tracks.first() {
                                            let (tr, ar, ti) = parse_from_filename(Path::new(&first.path));
                                            if let Some(n) = tr {
                                                self.track_num = n.to_string();
                                            }
                                            if let Some(a) = ar {
                                                self.artist = a;
                                            }
                                            self.title = ti;
                                        }
                                    }
                                    if ui.small_button("Fetch Lyrics").clicked() {
                                        if let Some(first) = self.tracks.first().cloned() {
                                            let tx = self.tx.clone();
                                            self.status = "Fetching lyrics…".into();
                                            self.status_is_error = false;
                                            thread::spawn(move || {
                                                let _ = tx.send(AsyncMsg::Lyrics(lrclib_fetch(&first)));
                                            });
                                        }
                                    }
                                });

                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("Rename:").small().color(TEXT_SECONDARY));
                                    ui.add(egui::TextEdit::singleline(&mut self.rename_pattern).desired_width(220.0));
                                    if ui.small_button("Rename files").clicked() {
                                        let mut count = 0usize;
                                        for t in &self.tracks {
                                            let p = Path::new(&t.path);
                                            if let (Some(parent), Some(ext)) = (p.parent(), p.extension().and_then(|e| e.to_str())) {
                                                let stem = filename_from_tags(t, &self.rename_pattern);
                                                if !stem.is_empty() {
                                                    let dest = parent.join(format!("{stem}.{ext}"));
                                                    if dest != p && std::fs::rename(p, &dest).is_ok() {
                                                        count += 1;
                                                    }
                                                }
                                            }
                                        }
                                        self.status = format!("Renamed {count} file(s) — rescan folder to refresh");
                                        self.status_is_error = false;
                                    }
                                });
                            });
                        });

                        if self.tracks.len() == 1 {
                            ui.add_space(10.0);
                            ui.label(egui::RichText::new("LYRICS (PLAIN OR .LRC)").monospace().small().color(TEXT_SECONDARY));
                            ui.add(
                                egui::TextEdit::multiline(&mut self.lyrics)
                                    .desired_rows(6)
                                    .desired_width(f32::INFINITY),
                            );
                        }
                    });

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if !self.status.is_empty() {
                            let status_col = if self.status_is_error { ACCENT_RED } else { ACCENT_GREEN };
                            ui.label(egui::RichText::new(&self.status).small().color(status_col));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if pill_button(ui, "Save Tags", true).clicked() {
                                let multi = self.tracks.len() > 1;
                                let mut saved = 0usize;
                                let mut failed = 0usize;
                                let mut last_err: Option<String> = None;
                                for t in &self.tracks {
                                    if t.source != "local" {
                                        continue;
                                    }
                                    let patch = TagPatch {
                                        title: if !multi { Some(self.title.clone()) } else { None },
                                        artist: (!self.artist.is_empty()).then(|| self.artist.clone()),
                                        albumartist: (!self.albumartist.is_empty()).then(|| self.albumartist.clone()),
                                        album: (!self.album.is_empty()).then(|| self.album.clone()),
                                        genre: (!self.genre.is_empty()).then(|| self.genre.clone()),
                                        year: self.year.parse::<i32>().ok(),
                                        track: if !multi { self.track_num.parse::<i32>().ok() } else { None },
                                        tracktotal: self.track_total.parse::<i32>().ok(),
                                        disc: self.disc_num.parse::<i32>().ok(),
                                        disctotal: self.disc_total.parse::<i32>().ok(),
                                        composer: (!self.composer.is_empty()).then(|| self.composer.clone()),
                                        comment: (!self.comment.is_empty()).then(|| self.comment.clone()),
                                        lyrics: if !multi { Some(self.lyrics.clone()) } else { None },
                                        artwork: if self.art_changed {
                                            if self.art_removed {
                                                Some(None)
                                            } else {
                                                Some(self.art_bytes.clone())
                                            }
                                        } else {
                                            None
                                        },
                                    };
                                    match write_tags(Path::new(&t.path), &patch) {
                                        Ok(()) => {
                                            if !multi && !self.lyrics.trim().is_empty() {
                                                let _ = save_lyrics(t, &self.lyrics, "lrc");
                                            }
                                            let rescanned = read_tags(Path::new(&t.path), &t.folder);
                                            let _ = lib.upsert_track(&rescanned);
                                            saved += 1;
                                        }
                                        Err(e) => {
                                            failed += 1;
                                            last_err = Some(e);
                                        }
                                    }
                                }
                                if saved > 0 {
                                    modified = true;
                                }
                                if failed == 0 && saved > 0 {
                                    self.status = format!("Saved {saved} track(s)");
                                    self.status_is_error = false;
                                } else if saved > 0 {
                                    self.status = format!("Saved {saved} track(s), {failed} failed");
                                    self.status_is_error = true;
                                } else {
                                    let reason = last_err.unwrap_or_else(|| "no editable local tracks".into());
                                    self.status = format!("Failed to save tags: {reason}");
                                    self.status_is_error = true;
                                }
                            }
                            if pill_button(ui, "Close", false).clicked() {
                                self.open = false;
                            }
                        });
                    });
                });
        });

        modified
    }
}

fn to_title_case(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
