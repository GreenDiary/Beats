//! Online LRCLIB lyrics search & preview viewport with one-click Add Lyrics.
use crate::library::db::Track;
use crate::library::lyrics::{lrclib_search, save_lyrics, LrcLibHit};
use crate::ui::style::{
    card_frame, is_offline_error, paint_offline_icon, pill_button, ACCENT_RED, ACCENT_WHITE,
    BG_BLACK, OFFLINE_MSG, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use egui::{Context, ViewportBuilder, ViewportId};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

pub struct LyricsSearchState {
    pub open: bool,
    pub track: Option<Track>,
    pub query: String,
    pub results: Vec<LrcLibHit>,
    pub selected: Option<usize>,
    pub searching: bool,
    pub status: String,
    tx: Sender<Result<Vec<LrcLibHit>, String>>,
    rx: Receiver<Result<Vec<LrcLibHit>, String>>,
}

impl LyricsSearchState {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            open: false,
            track: None,
            query: String::new(),
            results: Vec::new(),
            selected: None,
            searching: false,
            status: String::new(),
            tx,
            rx,
        }
    }

    pub fn open_for(&mut self, track: Track) {
        self.query = format!("{} {}", track.artist, track.title).trim().to_string();
        self.track = Some(track);
        self.results.clear();
        self.selected = None;
        self.status.clear();
        self.open = true;
        self.trigger_search();
    }

    fn trigger_search(&mut self) {
        if self.query.trim().is_empty() {
            return;
        }
        self.searching = true;
        self.status = "Searching LRCLIB…".into();
        let q = self.query.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(lrclib_search(&q, "", ""));
        });
    }

    /// Returns `Some(saved_text)` if the user attached lyrics to the track.
    pub fn show(&mut self, ctx: &Context, save_mode: &str) -> Option<String> {
        if !self.open {
            return None;
        }
        let mut applied = None;

        while let Ok(res) = self.rx.try_recv() {
            self.searching = false;
            match res {
                Ok(list) => {
                    self.status = format!("{} match(es)", list.len());
                    self.selected = if list.is_empty() { None } else { Some(0) };
                    self.results = list;
                }
                Err(e) => {
                    self.status = if is_offline_error(&e) {
                        OFFLINE_MSG.to_string()
                    } else {
                        format!("Search error: {e}")
                    };
                }
            }
        }

        let builder = ViewportBuilder::default()
            .with_title("Search Lyrics — LRCLIB")
            .with_inner_size([680.0, 520.0]);

        ctx.show_viewport_immediate(
            ViewportId::from_hash_of("beats_lyrics_search"),
            builder,
            |vctx, _| {
                if vctx.input(|i| i.viewport().close_requested()) {
                    self.open = false;
                }
                egui::CentralPanel::default()
                    .frame(egui::Frame::none().fill(BG_BLACK).inner_margin(16.0))
                    .show(vctx, |ui| {
                        ui.horizontal(|ui| {
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.query)
                                    .desired_width(ui.available_width() - 96.0)
                                    .hint_text("Artist & track title…"),
                            );
                            if (resp.lost_focus() && vctx.input(|i| i.key_pressed(egui::Key::Enter)))
                                || pill_button(ui, "Search", true).clicked()
                            {
                                self.trigger_search();
                            }
                        });
                        ui.add_space(6.0);
                        if self.status == OFFLINE_MSG {
                            ui.horizontal(|ui| {
                                paint_offline_icon(ui, 15.0, ACCENT_RED);
                                ui.label(egui::RichText::new(OFFLINE_MSG).small().strong().color(ACCENT_WHITE));
                            });
                        } else {
                            ui.label(egui::RichText::new(&self.status).small().color(TEXT_SECONDARY));
                        }
                        ui.add_space(8.0);

                        ui.columns(2, |cols| {
                            // Left: hit list
                            egui::ScrollArea::vertical().id_salt("lyr_hits").show(&mut cols[0], |ui| {
                                for (i, hit) in self.results.iter().enumerate() {
                                    let is_sel = self.selected == Some(i);
                                    let has_sync = hit
                                        .synced_lyrics
                                        .as_deref()
                                        .map(|s| !s.trim().is_empty())
                                        .unwrap_or(false);
                                    let badge = if has_sync { "SYNCED" } else { "PLAIN" };
                                    let title = hit.track_name.as_deref().unwrap_or("Unknown");
                                    let artist = hit.artist_name.as_deref().unwrap_or("");
                                    let label = format!("{title}\n{artist}  ·  {badge}");
                                    let fill = if is_sel { ACCENT_WHITE } else { crate::ui::style::SURFACE_CARD };
                                    let fg = if is_sel { BG_BLACK } else { TEXT_PRIMARY };
                                    let btn = egui::Button::new(egui::RichText::new(label).color(fg))
                                        .fill(fill)
                                        .stroke(egui::Stroke::new(
                                            1.0_f32,
                                            if is_sel { ACCENT_WHITE } else { crate::ui::style::BORDER_HAIRLINE },
                                        ))
                                        .rounding(egui::Rounding::same(10.0))
                                        .min_size(egui::vec2(ui.available_width(), 0.0));
                                    if ui.add(btn).clicked() {
                                        self.selected = Some(i);
                                    }
                                    ui.add_space(4.0);
                                }
                            });

                            // Right: preview
                            card_frame().show(&mut cols[1], |ui| {
                                if let Some(idx) = self.selected {
                                    if let Some(hit) = self.results.get(idx) {
                                        let preview = hit
                                            .synced_lyrics
                                            .as_deref()
                                            .filter(|s| !s.trim().is_empty())
                                            .or(hit.plain_lyrics.as_deref())
                                            .unwrap_or("(empty)");
                                        egui::ScrollArea::vertical()
                                            .id_salt("lyr_prev")
                                            .max_height(350.0)
                                            .show(ui, |ui| {
                                                ui.label(
                                                    egui::RichText::new(preview)
                                                        .monospace()
                                                        .small()
                                                        .color(TEXT_SECONDARY),
                                                );
                                            });
                                        ui.add_space(8.0);
                                        if pill_button(ui, "Add Lyrics to Track", true).clicked() {
                                            if let Some(ref tr) = self.track {
                                                match save_lyrics(tr, preview, save_mode) {
                                                    Ok(where_saved) => {
                                                        self.status = format!("Saved to {where_saved}");
                                                        applied = Some(preview.to_string());
                                                        self.open = false;
                                                    }
                                                    Err(e) => {
                                                        self.status = format!("Save failed: {e}");
                                                    }
                                                }
                                            }
                                        }
                                    }
                                } else {
                                    ui.label(
                                        egui::RichText::new("Select a result to preview")
                                            .color(TEXT_MUTED),
                                    );
                                }
                            });
                        });

                        let _ = ACCENT_RED;
                    });
            },
        );
        applied
    }
}
