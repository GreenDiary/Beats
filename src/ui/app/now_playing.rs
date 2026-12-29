//! Full Now Playing showcase (vinyl hero art, synchronized lyrics, and ambient backdrop).

use super::*;

impl BeatsApp {
    pub(super) fn show_now_playing(&mut self, ui: &mut Ui) {
        let cur = self.player.current.clone();
        let playing = self.player.engine.state == PlaybackState::Playing;
        let pos = self.player.engine.position();

        let mut open_lyr_search = false;
        let dt = ui.input(|i| i.unstable_dt).clamp(0.001, 0.05);
        let slide_target = if self.settings.np_lyrics { 1.0_f32 } else { 0.0_f32 };
        if (self.lyrics_search_slide - slide_target).abs() > 0.005 {
            self.lyrics_search_slide += (slide_target - self.lyrics_search_slide) * (1.0 - (-dt * 14.0).exp());
            ui.ctx().request_repaint();
        } else {
            self.lyrics_search_slide = slide_target;
        }
        let slide_t = self.lyrics_search_slide.clamp(0.0, 1.0);

        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // Lyrics subgroup capsule: [Lyrics] on the left, [Search Lyrics Online] slides out to its right
                let btn_sz = 28.0_f32;
                let gap = 4.0_f32;
                let pad_x = 3.0_f32;
                let pad_y = 3.0_f32;
                let cap_h = btn_sz + pad_y * 2.0;
                let cap_w = pad_x * 2.0 + btn_sz + (btn_sz + gap) * slide_t;
                let (cap_rect, _) = ui.allocate_exact_size(vec2(cap_w, cap_h), Sense::hover());
                ui.painter().rect_filled(cap_rect, Rounding::same(cap_h * 0.5), SURFACE_PILL);

                let lyr_center = pos2(cap_rect.left() + pad_x + btn_sz * 0.5, cap_rect.center().y);
                let srch_center = pos2(lyr_center.x + (btn_sz + gap) * slide_t, cap_rect.center().y);

                // Paint Search Lyrics Online first (underneath Lyrics) clipped to the capsule
                if slide_t > 0.05 {
                    let srch_rect = Rect::from_center_size(srch_center, vec2(btn_sz, btn_sz));
                    let srch_sense = if slide_t > 0.35 { Sense::click() } else { Sense::hover() };
                    let srch_resp = ui
                        .interact(srch_rect, ui.id().with("np_search_lyrics_btn"), srch_sense)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Search lyrics online");
                    let clip_p = ui.painter().with_clip_rect(ui.clip_rect().intersect(cap_rect));
                    let alpha = (slide_t * 255.0).round() as u8;
                    if srch_resp.hovered() && slide_t > 0.35 {
                        clip_p.circle_filled(
                            srch_center,
                            btn_sz * 0.5,
                            Color32::from_rgba_unmultiplied(
                                SURFACE_HOVER.r(),
                                SURFACE_HOVER.g(),
                                SURFACE_HOVER.b(),
                                alpha,
                            ),
                        );
                    }
                    let base_fg = if srch_resp.hovered() && slide_t > 0.35 {
                        ACCENT_WHITE
                    } else {
                        TEXT_SECONDARY
                    };
                    let fg = Color32::from_rgba_unmultiplied(base_fg.r(), base_fg.g(), base_fg.b(), alpha);
                    if let Some(tex) = self.action_icons_tex.as_ref() {
                        paint_action_icon(&clip_p, srch_center, 16.0, tex, ActionIcon::SearchLyrics, fg);
                    }
                    if srch_resp.clicked() && slide_t > 0.35 {
                        open_lyr_search = true;
                    }
                }

                // Paint Lyrics button on top (left side of capsule)
                let lyr_rect = Rect::from_center_size(lyr_center, vec2(btn_sz, btn_sz));
                let lyr_resp = ui
                    .interact(lyr_rect, ui.id().with("np_lyrics_toggle_btn"), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Lyrics (Ctrl+L)");
                let (lyr_fill, lyr_fg) = if self.settings.np_lyrics {
                    (ACCENT_WHITE, BG_BLACK)
                } else if lyr_resp.hovered() {
                    (SURFACE_HOVER, ACCENT_WHITE)
                } else {
                    (Color32::TRANSPARENT, TEXT_SECONDARY)
                };
                if lyr_fill != Color32::TRANSPARENT {
                    ui.painter().circle_filled(lyr_center, btn_sz * 0.5, lyr_fill);
                }
                if let Some(tex) = self.action_icons_tex.as_ref() {
                    paint_action_icon(ui.painter(), lyr_center, 16.0, tex, ActionIcon::Lyrics, lyr_fg);
                }
                if lyr_resp.clicked() {
                    self.settings.np_lyrics = !self.settings.np_lyrics;
                    self.settings.save();
                }

                ui.add_space(4.0);
                if action_icon_button(
                    ui,
                    self.action_icons_tex.as_ref(),
                    ActionIcon::Analyzer,
                    self.settings.np_analyzer,
                    34.0,
                    17.0,
                    true,
                )
                .on_hover_text("Signal Analyzer")
                .clicked()
                {
                    self.settings.np_analyzer = !self.settings.np_analyzer;
                    self.settings.save();
                }
            });
        });
        ui.add_space(if self.settings.np_analyzer { 10.0 } else { 4.0 });

        let avail_w = ui.available_width();
        let content_h = ui.available_height().max(220.0);
        let side_by_side = self.settings.np_lyrics && avail_w >= 560.0;
        let mut seek_from_lyr = None;

        ui.allocate_ui_with_layout(
            vec2(avail_w, content_h),
            Layout::top_down(Align::Min),
            |ui| {
                if side_by_side {
                    ui.columns(2, |cols| {
                        let col_w = cols[0].available_width();
                        if self.settings.np_analyzer {
                            // Analyzer ON: preserve existing top-aligned hero + analyzer card layout
                            let hero_sz = (col_w * 0.68).clamp(132.0, 210.0);
                            ScrollArea::vertical()
                                .id_salt("np_left_scroll")
                                .max_height(content_h)
                                .show(&mut cols[0], |ui| {
                                    ui.vertical_centered(|ui| {
                                        let tex = cur
                                            .as_ref()
                                            .and_then(|t| self.art.get_hd(t, &self.settings.folder_art_names));
                                        paint_vinyl_hero(ui, hero_sz, tex, playing, ui.input(|i| i.time));
                                        ui.add_space(10.0);
                                        let title = cur.as_ref().map(|t| t.title.as_str()).unwrap_or("Nothing playing");
                                        let artist = cur.as_ref().map(|t| t.artist.as_str()).unwrap_or("");
                                        let album = cur.as_ref().map(|t| t.album.as_str()).unwrap_or("");
                                        ui.label(RichText::new(title).size(20.0).strong().color(ACCENT_WHITE));
                                        ui.label(RichText::new(format!("{artist} · {album}")).color(TEXT_SECONDARY));
                                        ui.add_space(10.0);
                                        show_analyzer_card(
                                            ui,
                                            &self.player.engine.analyzer,
                                            &self.fft,
                                            &self.player.engine.format,
                                            cur.as_ref(),
                                        );
                                    });
                                });

                            cols[1].allocate_ui(vec2(cols[1].available_width(), content_h), |ui| {
                                seek_from_lyr = show_lyrics_view(
                                    ui,
                                    &self.current_lyrics,
                                    self.lyrics_loading,
                                    pos,
                                    self.settings.lyrics_offset,
                                    self.settings.lyrics_size,
                                    self.settings.lyrics_align == "center",
                                    self.lyrics_no_anim_frames == 0,
                                    &mut self.shaped_text,
                                );
                            });
                        } else {
                            // Analyzer OFF: vertically align artwork + metadata with lyrics column top & bottom
                            let max_hero_h = (content_h - 108.0).clamp(160.0, 340.0);
                            let hero_sz = (col_w * 0.74).clamp(150.0, max_hero_h);
                            let meta_est_h = 84.0_f32;
                            let block_h = (hero_sz + meta_est_h).min(content_h);
                            let pad_y = ((content_h - block_h) * 0.5).max(0.0);

                            cols[0].allocate_ui_with_layout(
                                vec2(col_w, content_h),
                                Layout::top_down(Align::Center),
                                |ui| {
                                    ui.add_space(pad_y);
                                    let tex = cur
                                        .as_ref()
                                        .and_then(|t| self.art.get_hd(t, &self.settings.folder_art_names));
                                    paint_vinyl_hero(ui, hero_sz, tex, playing, ui.input(|i| i.time));
                                    ui.add_space(12.0);
                                    let title = cur.as_ref().map(|t| t.title.as_str()).unwrap_or("Nothing playing");
                                    let artist = cur.as_ref().map(|t| t.artist.as_str()).unwrap_or("");
                                    let album = cur.as_ref().map(|t| t.album.as_str()).unwrap_or("");
                                    ui.label(RichText::new(title).size(20.0).strong().color(ACCENT_WHITE));
                                    ui.add_space(2.0);
                                    ui.label(RichText::new(format!("{artist} · {album}")).color(TEXT_SECONDARY));
                                },
                            );

                            let lyr_w = cols[1].available_width();
                            cols[1].allocate_ui_with_layout(
                                vec2(lyr_w, content_h),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.add_space(pad_y);
                                    ui.allocate_ui(vec2(lyr_w, block_h), |ui| {
                                        seek_from_lyr = show_lyrics_view(
                                            ui,
                                            &self.current_lyrics,
                                            self.lyrics_loading,
                                            pos,
                                            self.settings.lyrics_offset,
                                            self.settings.lyrics_size,
                                            self.settings.lyrics_align == "center",
                                            self.lyrics_no_anim_frames == 0,
                                            &mut self.shaped_text,
                                        );
                                    });
                                },
                            );
                        }
                    });
                } else {
                    // Single-column / narrow snapped layout: stack Cover + Analyzer above Lyrics cleanly
                    let hero_max = if self.settings.np_analyzer { 190.0 } else { 240.0 };
                    let hero_sz = (avail_w * 0.54).clamp(124.0, hero_max);
                    ScrollArea::vertical()
                        .id_salt("np_stacked_scroll")
                        .max_height(content_h)
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                let tex = cur
                                    .as_ref()
                                    .and_then(|t| self.art.get_hd(t, &self.settings.folder_art_names));
                                paint_vinyl_hero(ui, hero_sz, tex, playing, ui.input(|i| i.time));
                                ui.add_space(10.0);
                                let title = cur.as_ref().map(|t| t.title.as_str()).unwrap_or("Nothing playing");
                                let artist = cur.as_ref().map(|t| t.artist.as_str()).unwrap_or("");
                                let album = cur.as_ref().map(|t| t.album.as_str()).unwrap_or("");
                                ui.label(RichText::new(title).size(19.0).strong().color(ACCENT_WHITE));
                                ui.label(RichText::new(format!("{artist} · {album}")).color(TEXT_SECONDARY));
                                ui.add_space(10.0);
                                if self.settings.np_analyzer {
                                    show_analyzer_card(
                                        ui,
                                        &self.player.engine.analyzer,
                                        &self.fft,
                                        &self.player.engine.format,
                                        cur.as_ref(),
                                    );
                                }
                            });
                            if self.settings.np_lyrics {
                                ui.add_space(14.0);
                                ui.allocate_ui(vec2(ui.available_width(), (content_h * 0.55).max(220.0)), |ui| {
                                    seek_from_lyr = show_lyrics_view(
                                        ui,
                                        &self.current_lyrics,
                                        self.lyrics_loading,
                                        pos,
                                        self.settings.lyrics_offset,
                                        self.settings.lyrics_size,
                                        self.settings.lyrics_align == "center",
                                        self.lyrics_no_anim_frames == 0,
                                        &mut self.shaped_text,
                                    );
                                });
                            }
                        });
                }
            },
        );

        if let Some(sec) = seek_from_lyr {
            self.player.seek(sec, &self.settings);
        }
        if open_lyr_search {
            if let Some(t) = cur {
                self.lyrics_search.open_for(t);
            }
        }


    }

}
