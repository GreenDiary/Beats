//! Online LRCLIB lyrics search & preview in-window AMOLED modal with one-click Add Lyrics.
//!
//! Rendered as an in-window overlay instead of a secondary OS `winit` viewport so opening or
//! closing it in borderless fullscreen never triggers a Windows DWM titlebar or taskbar flash.
use crate::library::db::Track;
use crate::library::lyrics::{lrclib_search, save_lyrics, LrcLibHit};
use crate::ui::style::{
    card_frame, close_button, is_offline_error, paint_offline_icon, pill_button, ACCENT_RED,
    ACCENT_WHITE, BG_BLACK, BORDER_HAIRLINE, OFFLINE_MSG, SURFACE_CARD, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY,
};
use egui::{Align2, Color32, Context, Key, Layout, Order, Rounding, Sense, Stroke};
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

        if self.searching {
            ctx.request_repaint_after(std::time::Duration::from_millis(66));
        }

        let screen = ctx.screen_rect();
        // Dimmed backdrop absorbing clicks behind the modal (click outside closes)
        egui::Area::new(egui::Id::new("beats_lyrics_search_backdrop"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(
                    rect,
                    Rounding::ZERO,
                    Color32::from_rgba_unmultiplied(0, 0, 0, 178),
                );
                if resp.clicked() {
                    self.open = false;
                }
            });

        if !self.open {
            return None;
        }

        let modal_w = (screen.width() - 48.0)
            .clamp(340.0, 700.0)
            .min((screen.width() - 20.0).max(320.0));
        let modal_h = (screen.height() - 64.0)
            .clamp(300.0, 540.0)
            .min((screen.height() - 20.0).max(280.0));
        let mut close_now = false;

        egui::Window::new("Search Lyrics — LRCLIB")
            .id(egui::Id::new("beats_lyrics_search_modal"))
            .order(Order::Tooltip)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .fixed_size(egui::vec2(modal_w, modal_h))
            .frame(
                egui::Frame::none()
                    .fill(BG_BLACK)
                    .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                    .rounding(Rounding::same(16.0))
                    .inner_margin(18.0),
            )
            .show(ctx, |ui| {
                // Header row
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("SEARCH LYRICS")
                            .monospace()
                            .strong()
                            .size(13.0)
                            .color(ACCENT_WHITE),
                    );
                    if let Some(ref tr) = self.track {
                        ui.label(
                            egui::RichText::new(format!("·  {}", tr.title))
                                .small()
                                .color(TEXT_SECONDARY),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if close_button(ui, 26.0).on_hover_text("Close (Esc)").clicked() {
                            close_now = true;
                        }
                    });
                });
                ui.add_space(10.0);

                // Search bar row
                ui.horizontal(|ui| {
                    let input_w = (ui.available_width() - 96.0).max(160.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.query)
                            .desired_width(input_w)
                            .hint_text("Artist & track title…"),
                    );
                    if (resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)))
                        || pill_button(ui, "Search", true).clicked()
                    {
                        self.trigger_search();
                    }
                });
                ui.add_space(6.0);

                // Status / offline banner
                if self.status == OFFLINE_MSG {
                    ui.horizontal(|ui| {
                        paint_offline_icon(ui, 15.0, ACCENT_RED);
                        ui.label(
                            egui::RichText::new(OFFLINE_MSG)
                                .small()
                                .strong()
                                .color(ACCENT_WHITE),
                        );
                    });
                } else {
                    ui.label(egui::RichText::new(&self.status).small().color(TEXT_SECONDARY));
                }
                ui.add_space(8.0);

                // Two-column hit list & preview
                let body_h = ui.available_height().max(200.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), body_h),
                    Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.columns(2, |cols| {
                            egui::ScrollArea::vertical()
                                .id_salt("lyr_hits")
                                .max_height(body_h)
                                .auto_shrink([false, false])
                                .show(&mut cols[0], |ui| {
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
                                        let fill = if is_sel { ACCENT_WHITE } else { SURFACE_CARD };
                                        let fg = if is_sel { BG_BLACK } else { TEXT_PRIMARY };
                                        let btn = egui::Button::new(egui::RichText::new(label).color(fg))
                                            .fill(fill)
                                            .stroke(Stroke::new(
                                                1.0_f32,
                                                if is_sel { ACCENT_WHITE } else { BORDER_HAIRLINE },
                                            ))
                                            .rounding(Rounding::same(10.0))
                                            .min_size(egui::vec2(ui.available_width(), 0.0));
                                        if ui.add(btn).clicked() {
                                            self.selected = Some(i);
                                        }
                                        ui.add_space(4.0);
                                    }
                                });

                            card_frame().show(&mut cols[1], |ui| {
                                ui.set_min_height((body_h - 24.0).max(160.0));
                                if let Some(idx) = self.selected {
                                    if let Some(hit) = self.results.get(idx) {
                                        let preview = hit
                                            .synced_lyrics
                                            .as_deref()
                                            .filter(|s| !s.trim().is_empty())
                                            .or(hit.plain_lyrics.as_deref())
                                            .unwrap_or("(empty)");
                                        let prev_h = (body_h - 76.0).max(120.0);
                                        egui::ScrollArea::vertical()
                                            .id_salt("lyr_prev")
                                            .max_height(prev_h)
                                            .auto_shrink([false, false])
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
                                                        close_now = true;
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
                    },
                );
            });

        if close_now {
            self.open = false;
        }
        applied
    }
}
