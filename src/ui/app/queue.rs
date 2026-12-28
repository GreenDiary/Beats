//! Right-side playback queue drawer with drag-and-drop reorder and quick actions.

use super::*;

impl BeatsApp {
    pub(super) fn show_queue_drawer(&mut self, ctx: &Context) {
        if !self.show_queue {
            self.last_queue_active = None;
            self.queue_scroll_anim = None;
            self.queue_selected_idx = None;
            self.queue_drag_from = None;
            self.queue_drag_origin = None;
            self.queue_drag_active = false;
            return;
        }
        let q_w = (ctx.screen_rect().width() * 0.30).clamp(232.0, 316.0);
        egui::SidePanel::right("beats_queue_panel")
            .exact_width(q_w)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::none().fill(BG_BLACK).inner_margin(egui::Margin {
                left: 4.0,
                right: 8.0,
                top: 4.0,
                bottom: 8.0,
            }))
            .show(ctx, |ui| {
                panel_frame(12.0, 12.0).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    let q_flash = self.queue_btn_flash;
                    let flash_active = |key: &str| -> bool {
                        q_flash
                            .map(|(k, until)| k == key && Instant::now() < until)
                            .unwrap_or(false)
                    };
                    let mut q_act: Option<&str> = None;
                    let q_inline = ui.available_width() >= 268.0;
                    if q_inline {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("QUEUE").monospace().strong().color(ACCENT_WHITE));
                            ui.label(
                                RichText::new(format!("({})", self.player.queue.len()))
                                    .monospace()
                                    .small()
                                    .color(TEXT_SECONDARY),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if chip_button(ui, "Clear", flash_active("clear")).clicked() {
                                    q_act = Some("clear");
                                }
                                if chip_button(ui, "Shuffle", self.settings.shuffle).clicked() {
                                    q_act = Some("shuffle");
                                }
                                if chip_button(ui, "+Similar", flash_active("similar")).clicked() {
                                    q_act = Some("similar");
                                }
                            });
                        });
                    } else {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("QUEUE").monospace().strong().color(ACCENT_WHITE));
                            ui.label(
                                RichText::new(format!("({})", self.player.queue.len()))
                                    .monospace()
                                    .small()
                                    .color(TEXT_SECONDARY),
                            );
                        });
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                            if chip_button(ui, "+Similar", flash_active("similar")).clicked() {
                                q_act = Some("similar");
                            }
                            if chip_button(ui, "Shuffle", self.settings.shuffle).clicked() {
                                q_act = Some("shuffle");
                            }
                            if chip_button(ui, "Clear", flash_active("clear")).clicked() {
                                q_act = Some("clear");
                            }
                        });
                    }
                    match q_act {
                        Some("clear") => {
                            self.player.clear_upcoming(&self.settings);
                            self.queue_selected_idx = None;
                            self.queue_drag_from = None;
                            self.queue_drag_origin = None;
                            self.queue_drag_active = false;
                            self.queue_btn_flash = Some(("clear", Instant::now() + Duration::from_millis(650)));
                            self.toast("Cleared upcoming queue");
                        }
                        Some("shuffle") => {
                            self.player.toggle_shuffle(&mut self.settings);
                            self.queue_selected_idx = None;
                            self.queue_drag_from = None;
                            self.queue_drag_origin = None;
                            self.queue_drag_active = false;
                            self.toast(if self.settings.shuffle { "Queue Shuffle On" } else { "Queue Shuffle Off" });
                        }
                        Some("similar") => {
                            let n = self.player.add_similar(15, &self.settings);
                            self.queue_btn_flash = Some(("similar", Instant::now() + Duration::from_millis(650)));
                            self.toast(if n > 0 {
                                format!("Queued {n} similar tracks")
                            } else {
                                "No similar tracks found in library".into()
                            });
                        }
                        _ => {}
                    }
                    ui.add_space(10.0);
                    if self.queue_cache_ids != self.player.queue {
                        self.queue_cache_ids = self.player.queue.clone();
                        self.queue_tracks_cache = self.lib.get_tracks_by_ids(&self.player.queue);
                    }
                    let tracks = std::mem::take(&mut self.queue_tracks_cache);
                    let cur_idx = self.player.index;
                    let cur_id = self.player.current.as_ref().map(|t| t.id);
                    let mut play_i: Option<usize> = None;
                    let mut rem_i: Option<usize> = None;
                    let mut menu_action: Option<(usize, TrackMenuAction)> = None;
                    let mut any_q_menu_open = false;
                    let mut any_q_secondary = false;
                    let mut drag_candidate: Option<(usize, Pos2)> = None;
                    let playlists = Arc::clone(&self.playlists_cache);

                    if self.queue_selected_idx.is_some_and(|si| si >= tracks.len()) {
                        self.queue_selected_idx = None;
                    }
                    if self.queue_drag_from.is_some_and(|f| f >= tracks.len()) {
                        self.queue_drag_from = None;
                        self.queue_drag_origin = None;
                        self.queue_drag_active = false;
                    }

                    let dt = ctx.input(|i| i.unstable_dt).clamp(0.001, 0.05);
                    let viewport_rect = ui.available_rect_before_wrap();
                    let view_h = viewport_rect.height().max(1.0);
                    let item_gap = ui.spacing().item_spacing.y;
                    let row_stride = 48.0 + item_gap;
                    let max_scroll = (tracks.len() as f32 * row_stride - view_h).max(0.0);
                    let active_row = cur_idx.or_else(|| {
                        cur_id.and_then(|cid| tracks.iter().position(|t| t.id == cid))
                    });
                    let cur_key = (active_row, cur_id);

                    let (pointer_pos, primary_down, primary_pressed) = ctx.input(|i| {
                        (
                            i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()),
                            i.pointer.primary_down(),
                            i.pointer.primary_pressed(),
                        )
                    });

                    // Activate drag once pointer moves beyond 6 px deadzone
                    if let (Some(_), Some(origin), Some(cur_pos)) = (self.queue_drag_from, self.queue_drag_origin, pointer_pos) {
                        if primary_down && !self.queue_drag_active && origin.distance(cur_pos) > 6.0 {
                            self.queue_drag_active = true;
                            self.queue_scroll_anim = None;
                            self.queue_selected_idx = None;
                        }
                    }

                    let pointer_in_queue = ui.rect_contains_pointer(ui.max_rect());
                    let user_scrolled = pointer_in_queue
                        && ui.input(|i| {
                            i.raw_scroll_delta.y.abs() > 0.5 || i.smooth_scroll_delta.y.abs() > 0.5
                        });
                    if user_scrolled || self.queue_drag_active {
                        self.queue_scroll_anim = None;
                    }

                    if self.last_queue_active != Some(cur_key) {
                        self.last_queue_active = Some(cur_key);
                        if let Some(ci) = active_row {
                            let target = (ci as f32 * row_stride - (view_h - row_stride) * 0.5)
                                .clamp(0.0, max_scroll);
                            let cur_y = self
                                .queue_scroll_anim
                                .map(|(c, _)| c)
                                .unwrap_or(self.queue_scroll_offset)
                                .clamp(0.0, max_scroll);
                            let dist = (target - cur_y).abs();
                            if dist <= 1.0 {
                                self.queue_scroll_anim = None;
                            } else if dist <= view_h * 1.25 {
                                self.queue_scroll_anim = Some((cur_y, target));
                            } else {
                                let dir = (target - cur_y).signum();
                                let start = (target - dir * (row_stride * 3.0)).clamp(0.0, max_scroll);
                                self.queue_scroll_anim = Some((start, target));
                            }
                        } else {
                            self.queue_scroll_anim = None;
                        }
                    }

                    let mut q_scroll = ScrollArea::vertical()
                        .id_salt("queue_drawer_scroll")
                        .drag_to_scroll(false)
                        .auto_shrink([false, false]);

                    // Edge auto-scroll during active drag-and-drop
                    if self.queue_drag_active {
                        if let Some(pos) = pointer_pos {
                            let edge = 40.0_f32;
                            if pos.y < viewport_rect.top() + edge && self.queue_scroll_offset > 0.0 {
                                let factor = ((viewport_rect.top() + edge - pos.y) / edge).clamp(0.0, 1.0);
                                let next = (self.queue_scroll_offset - factor * 420.0 * dt).max(0.0);
                                q_scroll = q_scroll.vertical_scroll_offset(next);
                                ctx.request_repaint();
                            } else if pos.y > viewport_rect.bottom() - edge && self.queue_scroll_offset < max_scroll {
                                let factor = ((pos.y - (viewport_rect.bottom() - edge)) / edge).clamp(0.0, 1.0);
                                let next = (self.queue_scroll_offset + factor * 420.0 * dt).min(max_scroll);
                                q_scroll = q_scroll.vertical_scroll_offset(next);
                                ctx.request_repaint();
                            }
                        }
                    } else if let Some((cur_off, target_off)) = self.queue_scroll_anim {
                        let clamped_target = target_off.clamp(0.0, max_scroll);
                        let next_off = cur_off + (clamped_target - cur_off) * (1.0 - (-dt * 10.0).exp());
                        if (clamped_target - next_off).abs() <= 0.6 {
                            q_scroll = q_scroll.vertical_scroll_offset(clamped_target);
                            self.queue_scroll_anim = None;
                        } else {
                            q_scroll = q_scroll.vertical_scroll_offset(next_off);
                            self.queue_scroll_anim = Some((next_off, clamped_target));
                            ctx.request_repaint();
                        }
                    }

                    let drag_active_now = self.queue_drag_active;
                    let drag_from_now = self.queue_drag_from;
                    let drop_zone_pre = viewport_rect.expand2(vec2(24.0, 24.0));
                    let (hover_slot, pointer_in_drop_zone) = if drag_active_now && !tracks.is_empty() {
                        if let (Some(from), Some(pos)) = (drag_from_now, pointer_pos) {
                            if drop_zone_pre.contains(pos) {
                                let rel_y = (pos.y - viewport_rect.top()) + self.queue_scroll_offset;
                                let slot = ((rel_y / row_stride).floor() as isize)
                                    .clamp(0, (tracks.len() - 1) as isize)
                                    as usize;
                                (Some(slot), true)
                            } else {
                                (Some(from), false)
                            }
                        } else {
                            (drag_from_now, false)
                        }
                    } else {
                        (None, false)
                    };

                    let scroll_out = q_scroll.show_rows(ui, 48.0, tracks.len(), |ui, range| {
                        for vis_i in range {
                            let row_w = ui.available_width();
                            if drag_active_now && hover_slot == Some(vis_i) {
                                let (slot_rect, _) = ui.allocate_exact_size(vec2(row_w, 48.0), Sense::hover());
                                ui.painter().rect(
                                    slot_rect,
                                    Rounding::same(8.0),
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 6),
                                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(30, 215, 96, 95)),
                                );
                                continue;
                            }
                            let i = if let (true, Some(from), Some(hov)) = (drag_active_now, drag_from_now, hover_slot) {
                                if hov > from && vis_i >= from && vis_i < hov {
                                    vis_i + 1
                                } else if hov < from && vis_i > hov && vis_i <= from {
                                    vis_i - 1
                                } else {
                                    vis_i
                                }
                            } else {
                                vis_i
                            };
                            let Some(t) = tracks.get(i) else {
                                continue;
                            };
                            let is_cur = cur_idx == Some(i) || (cur_idx.is_none() && cur_id == Some(t.id));
                            let (row_rect, row_resp) = ui.push_id(i, |ui| {
                                ui.allocate_exact_size(vec2(row_w, 48.0), Sense::click())
                            }).inner;
                            if !drag_active_now && row_resp.secondary_clicked() {
                                self.queue_selected_idx = Some(i);
                                any_q_secondary = true;
                            }
                            let is_q_sel = !drag_active_now && self.queue_selected_idx == Some(i);
                            let hovered = !drag_active_now && ui.rect_contains_pointer(row_rect.intersect(ui.clip_rect()));
                            let bg = if is_cur {
                                if hovered {
                                    SURFACE_PLAYING_ROW_HOVER
                                } else {
                                    SURFACE_PLAYING_ROW
                                }
                            } else if hovered || is_q_sel {
                                SURFACE_HOVER
                            } else {
                                Color32::TRANSPARENT
                            };
                            if bg != Color32::TRANSPARENT {
                                ui.painter().rect_filled(row_rect, Rounding::same(8.0), bg);
                            }
                            if is_q_sel {
                                ui.painter().rect_stroke(
                                    row_rect,
                                    Rounding::same(8.0),
                                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(30, 215, 96, 140)),
                                );
                            }
                            let inner_rect = row_rect.shrink2(vec2(8.0, 5.0));
                            let mut close_clicked = false;
                            let mut thumb_rect_opt: Option<Rect> = None;
                            let mut close_rect_opt: Option<Rect> = None;
                            ui.allocate_new_ui(
                                egui::UiBuilder::new()
                                    .max_rect(inner_rect)
                                    .layout(Layout::left_to_right(Align::Center)),
                                |ui| {
                                    let tex = self.art.get(t, &self.settings.folder_art_names);
                                    let thumb_r = paint_cover_thumb(ui, 36.0, tex, 7.0);
                                    thumb_rect_opt = Some(thumb_r.rect);
                                    if !drag_active_now && (thumb_r.clicked() || thumb_r.double_clicked()) {
                                        play_i = Some(i);
                                    }
                                    if is_cur {
                                        paint_playing_bars(ui, 3.5, self.playing_bars);
                                    }
                                    let max_text_w = (ui.available_width() - 26.0).max(80.0);
                                    ui.vertical(|ui| {
                                        ui.set_max_width(max_text_w);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&t.title)
                                                    .color(if is_cur { ACCENT_GREEN_TITLE } else { TEXT_PRIMARY })
                                                    .strong(),
                                            )
                                            .truncate(),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&t.artist).small().color(TEXT_SECONDARY),
                                            )
                                            .truncate(),
                                        );
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if hovered {
                                            let cr = close_button(ui, 18.0)
                                                .on_hover_text("Remove from queue");
                                            close_rect_opt = Some(cr.rect);
                                            if cr.clicked() {
                                                rem_i = Some(i);
                                                close_clicked = true;
                                            }
                                        } else {
                                            ui.allocate_space(vec2(18.0, 18.0));
                                        }
                                    });
                                },
                            );
                            // Start drag candidate only outside cover art & remove button
                            if primary_pressed && self.queue_drag_from.is_none() {
                                if let Some(pos) = pointer_pos {
                                    let in_thumb = thumb_rect_opt.is_some_and(|r| r.contains(pos));
                                    let in_close = close_rect_opt.is_some_and(|r| r.contains(pos));
                                    if row_rect.contains(pos) && !in_thumb && !in_close {
                                        drag_candidate = Some((i, pos));
                                    }
                                }
                            }
                            if !drag_active_now && row_resp.double_clicked() && !close_clicked {
                                play_i = Some(i);
                            }
                            row_resp.context_menu(|ui| {
                                any_q_menu_open = true;
                                if let Some(act) = show_track_context_menu(ui, t, &playlists, true, None) {
                                    menu_action = Some((i, act));
                                }
                            });
                        }
                    });
                    self.queue_scroll_offset = scroll_out.state.offset.y;

                    if let Some((from_i, pos)) = drag_candidate {
                        if !any_q_menu_open {
                            self.queue_drag_from = Some(from_i);
                            self.queue_drag_origin = Some(pos);
                            self.queue_drag_active = false;
                        }
                    }

                    // Floating dragged card + drop commit/cancel into the blank parking space
                    let mut move_req: Option<(usize, usize)> = None;
                    if let Some(from) = self.queue_drag_from {
                        if self.queue_drag_active {
                            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                            if let (Some(pos), Some(drag_tr)) = (pointer_pos, tracks.get(from)) {
                                let ghost_p = ctx.layer_painter(egui::LayerId::new(
                                    egui::Order::Tooltip,
                                    egui::Id::new("queue_drag_ghost"),
                                ));
                                let font = egui::FontId::proportional(12.5);
                                let galley = ghost_p.layout(
                                    drag_tr.title.clone(),
                                    font,
                                    ACCENT_WHITE,
                                    220.0,
                                );
                                let pill_sz = vec2(galley.size().x + 24.0, galley.size().y + 14.0);
                                let pill_rect = Rect::from_min_size(
                                    pos2(pos.x - pill_sz.x * 0.5, pos.y - pill_sz.y * 0.5),
                                    pill_sz,
                                );
                                ghost_p.rect(
                                    pill_rect,
                                    Rounding::same(8.0),
                                    BG_BLACK,
                                    Stroke::new(1.0_f32, BORDER_HAIRLINE),
                                );
                                ghost_p.galley(
                                    pos2(pill_rect.left() + 12.0, pill_rect.top() + 7.0),
                                    galley,
                                    ACCENT_WHITE,
                                );
                            }
                        }
                        if !primary_down {
                            if self.queue_drag_active && pointer_in_drop_zone {
                                if let Some(to) = hover_slot {
                                    if to != from {
                                        move_req = Some((from, to));
                                    }
                                }
                            }
                            self.queue_drag_from = None;
                            self.queue_drag_origin = None;
                            self.queue_drag_active = false;
                        }
                    }

                    if !any_q_menu_open && !any_q_secondary {
                        self.queue_selected_idx = None;
                    }
                    self.queue_tracks_cache = tracks;

                    if let Some((from, to)) = move_req {
                        self.player.move_queue_item(from, to, &self.settings);
                        self.last_queue_active = Some((
                            self.player.index,
                            self.player.current.as_ref().map(|t| t.id),
                        ));
                        ctx.request_repaint();
                    }
                    if let Some((i, act)) = menu_action {
                        match act {
                            TrackMenuAction::PlayNow => play_i = Some(i),
                            TrackMenuAction::RemoveFromQueue => rem_i = Some(i),
                            other => self.apply_track_menu_action(other, ctx, true),
                        }
                    }
                    if let Some(i) = rem_i {
                        self.player.remove_from_queue(i, &self.settings);
                        if let Some(si) = self.queue_selected_idx {
                            if si == i {
                                self.queue_selected_idx = None;
                            } else if si > i {
                                self.queue_selected_idx = Some(si - 1);
                            }
                        }
                    } else if let Some(i) = play_i {
                        if let Some(&tid) = self.player.queue.get(i) {
                            if self.should_play_row(tid) {
                                self.player.play_index(i, 0.0, true, &self.settings);
                            }
                        }
                    }
                });
            });
    }

}
