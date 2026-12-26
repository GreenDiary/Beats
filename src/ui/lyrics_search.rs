//! Online multi-provider lyrics search & preview in-window AMOLED modal with one-click Add Lyrics.
//!
//! Uses blazing-fast true cascading (1. LRCLIB -> 2. Unison):
//! stops on the first provider with hits (milliseconds on LRCLIB), streams live stage status,
//! falls back automatically to Unison when LRCLIB returns zero matches, and renders all regional
//! scripts (Urdu, Arabic, Hindi, Bengali, Tamil, Telugu, CJK, etc.) via `ShapedTextCache`.
use crate::library::db::Track;
use crate::library::lyrics::{
    extract_youtube_video_id, save_lyrics, search_online_lyrics_cascading, LyricsHit,
};
use crate::ui::shaper::{needs_complex_shaping, ShapedTextCache};
use crate::ui::style::{
    card_frame, close_button, is_offline_error, paint_offline_icon, pill_button, ACCENT_RED,
    ACCENT_WHITE, BG_BLACK, BORDER_HAIRLINE, OFFLINE_MSG, SURFACE_CARD, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY,
};
use egui::{Align2, Color32, Context, Key, Layout, Order, Rounding, Sense, Stroke};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

enum SearchMsg {
    Status(u64, String),
    Done(u64, Result<(Vec<LyricsHit>, u8), String>),
}

pub struct LyricsSearchState {
    pub open: bool,
    pub track: Option<Track>,
    pub query: String,
    pub results: Vec<LyricsHit>,
    pub selected: Option<usize>,
    pub searching: bool,
    pub status: String,
    search_id: u64,
    tx: Sender<SearchMsg>,
    rx: Receiver<SearchMsg>,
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
            search_id: 0,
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
        self.search_id = self.search_id.wrapping_add(1);
        let req_id = self.search_id;
        self.searching = true;
        self.status = "Searching LRCLIB…".into();
        let q = self.query.clone();
        let (title_hint, artist_hint, vid) = match &self.track {
            Some(t) => (
                t.title.clone(),
                t.artist.clone(),
                t.url.as_deref().and_then(extract_youtube_video_id),
            ),
            None => (String::new(), String::new(), None),
        };
        let tx = self.tx.clone();
        thread::spawn(move || {
            let tx_status = tx.clone();
            let res = search_online_lyrics_cascading(
                &q,
                &title_hint,
                &artist_hint,
                vid.as_deref(),
                |msg| {
                    let _ = tx_status.send(SearchMsg::Status(req_id, msg.to_string()));
                },
            );
            let _ = tx.send(SearchMsg::Done(req_id, res));
        });
    }

    /// Returns `Some((saved_text, provider_name))` if the user attached lyrics to the track.
    pub fn show(
        &mut self,
        ctx: &Context,
        save_mode: &str,
        shaper: &mut ShapedTextCache,
        mut on_before_embed: impl FnMut(&Track),
    ) -> Option<(String, String)> {
        if !self.open {
            return None;
        }
        let mut applied = None;

        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                SearchMsg::Status(req_id, s) => {
                    if req_id == self.search_id {
                        self.status = s;
                    }
                }
                SearchMsg::Done(req_id, res) => {
                    if req_id != self.search_id {
                        continue;
                    }
                    self.searching = false;
                    shaper.clear();
                    match res {
                        Ok((list, stage)) => {
                            let prov = if stage == 0 { "LRCLIB" } else { "Unison" };
                            self.status = if list.is_empty() {
                                "No matches on LRCLIB or Unison".into()
                            } else {
                                format!("{} match(es) from {prov}", list.len())
                            };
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
            }
        }

        if self.searching {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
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
                    shaper.clear();
                }
            });

        if !self.open {
            return None;
        }

        let modal_w = (screen.width() - 48.0)
            .clamp(340.0, 740.0)
            .min((screen.width() - 20.0).max(320.0));
        let modal_h = (screen.height() - 64.0)
            .clamp(300.0, 560.0)
            .min((screen.height() - 20.0).max(260.0));

        let mut close_now = false;
        egui::Window::new("Search Lyrics")
            .id(egui::Id::new("beats_lyrics_search_modal"))
            .order(Order::Foreground)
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
                        let title_w = (ui.available_width() - 36.0).max(40.0);
                        ui.allocate_ui(egui::vec2(title_w, 20.0), |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!("·  {}", tr.title))
                                        .small()
                                        .color(TEXT_SECONDARY),
                                )
                                .truncate(),
                            );
                        });
                    }
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if close_button(ui, 26.0).on_hover_text("Close (Esc)").clicked() {
                            close_now = true;
                        }
                    });
                });
                ui.add_space(10.0);

                // Search bar row: constant button slot (112 px) and constant input width so
                // clicking Search never shifts the text field or expands the modal width.
                ui.horizontal(|ui| {
                    const SEARCH_BTN_W: f32 = 112.0;
                    let spacing = ui.spacing().item_spacing.x;
                    let input_w = (ui.available_width() - SEARCH_BTN_W - spacing - 12.0).max(140.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.query)
                            .desired_width(input_w)
                            .hint_text("Artist & track title…"),
                    );
                    let enter_pressed =
                        resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
                    let btn = egui::Button::new(
                        egui::RichText::new(if self.searching { "Searching…" } else { "Search" })
                            .strong()
                            .color(if self.searching { TEXT_SECONDARY } else { BG_BLACK }),
                    )
                    .fill(if self.searching { SURFACE_CARD } else { ACCENT_WHITE })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if self.searching { BORDER_HAIRLINE } else { ACCENT_WHITE },
                    ))
                    .rounding(Rounding::same(16.0))
                    .min_size(egui::vec2(SEARCH_BTN_W, 30.0));
                    if self.searching {
                        ui.add_enabled(false, btn);
                    } else if enter_pressed || ui.add(btn).clicked() {
                        self.trigger_search();
                    }
                });
                ui.add_space(6.0);

                // Status / offline banner (automatic LRCLIB -> Unison fallback; no manual provider button)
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
                    ui.horizontal(|ui| {
                        if self.searching {
                            ui.spinner();
                        }
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&self.status).small().color(TEXT_SECONDARY),
                            )
                            .truncate(),
                        );
                    });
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
                                        let badge = if hit.is_synced() { "SYNCED" } else { "PLAIN" };
                                        let prov = hit.provider.to_uppercase();
                                        let label = format!(
                                            "{}\n{}  ·  {}  ·  {}",
                                            hit.track_name, hit.artist_name, prov, badge
                                        );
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
                                            if self.selected != Some(i) {
                                                shaper.clear();
                                            }
                                            self.selected = Some(i);
                                        }
                                        ui.add_space(4.0);
                                    }
                                });

                            card_frame().show(&mut cols[1], |ui| {
                                ui.set_min_height((body_h - 24.0).max(160.0));
                                if let Some(idx) = self.selected {
                                    if let Some(hit) = self.results.get(idx) {
                                        let preview = hit.preview_text();
                                        let has_credit = hit.provider == "Unison";
                                        let credit_reserve = if has_credit { 24.0 } else { 0.0 };
                                        let prev_h = (body_h - 76.0 - credit_reserve).max(110.0);

                                        egui::ScrollArea::vertical()
                                            .id_salt("lyr_prev")
                                            .max_height(prev_h)
                                            .auto_shrink([false, false])
                                            .show(ui, |ui| {
                                                for line in preview.lines() {
                                                    if line.trim().is_empty() {
                                                        ui.add_space(4.0);
                                                        continue;
                                                    }
                                                    if needs_complex_shaping(line) {
                                                        shaper.draw_line(
                                                            ui,
                                                            line,
                                                            12.5,
                                                            false,
                                                            TEXT_SECONDARY,
                                                            false,
                                                            false,
                                                        );
                                                    } else {
                                                        ui.label(
                                                            egui::RichText::new(line)
                                                                .monospace()
                                                                .small()
                                                                .color(TEXT_SECONDARY),
                                                        );
                                                    }
                                                }
                                            });

                                        if has_credit {
                                            ui.add_space(4.0);
                                            ui.horizontal_wrapped(|ui| {
                                                let song_url = hit
                                                    .source_url
                                                    .as_deref()
                                                    .unwrap_or("https://unison.betterlyrics.org");
                                                ui.hyperlink_to(
                                                    egui::RichText::new("Lyrics from Unison")
                                                        .small()
                                                        .color(TEXT_MUTED),
                                                    song_url,
                                                );
                                                if let Some(ref sub) = hit.submitter_name {
                                                    ui.label(
                                                        egui::RichText::new("· by")
                                                            .small()
                                                            .color(TEXT_MUTED),
                                                    );
                                                    if let Some(ref cur) = hit.submitter_url {
                                                        ui.hyperlink_to(
                                                            egui::RichText::new(sub)
                                                                .small()
                                                                .color(TEXT_SECONDARY),
                                                            cur,
                                                        );
                                                    } else {
                                                        ui.label(
                                                            egui::RichText::new(sub)
                                                                .small()
                                                                .color(TEXT_SECONDARY),
                                                        );
                                                    }
                                                }
                                            });
                                        }

                                        ui.add_space(8.0);
                                        if pill_button(ui, "Add Lyrics to Track", true).clicked() {
                                            if let (Some(ref tr), Some(to_save)) =
                                                (&self.track, hit.text_for_save())
                                            {
                                                if save_mode == "embed" {
                                                    on_before_embed(tr);
                                                }
                                                match save_lyrics(tr, &to_save, save_mode) {
                                                    Ok(where_saved) => {
                                                        self.status = format!("Saved to {where_saved}");
                                                        applied = Some((to_save, hit.provider.clone()));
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
            shaper.clear();
        }
        applied
    }
}
