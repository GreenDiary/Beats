//! Home page, reusable track table, and track context-menu action dispatcher.

use super::*;

impl BeatsApp {
    pub(super) fn show_track_table(&mut self, ui: &mut Ui, ctx: &Context, title: &str, subtitle: &str, tracks: &[Track], playlist_id: Option<i64>) {
        enum HeaderBtnAction {
            PlayAll,
            Shuffle,
            EditTags,
            Sync(i64, String),
            DownloadAll,
            Delete(i64),
        }

        let has_tracks = !tracks.is_empty();
        let show_edit_tags = has_tracks
            && !matches!(self.page, Page::Songs | Page::Search)
            && tracks.iter().any(|t| t.source == "local");
        let pl_info = playlist_id
            .and_then(|pid| self.playlists_cache.iter().find(|p| p.id == pid).cloned());
        let pl_link = pl_info.as_ref().and_then(|p| p.link.clone());
        let show_download_all = pl_info.is_some() && tracks.iter().any(|t| t.source != "local");

        // Measure title + buttons width so narrow center panes (Sidebar + Queue open) stack
        // the action pills cleanly underneath instead of colliding with the title.
        let mut est_buttons_w = 0.0_f32;
        if has_tracks {
            est_buttons_w += 90.0 + 90.0; // Play All + Shuffle
            if show_edit_tags {
                est_buttons_w += 98.0;
            }
        }
        if pl_info.is_some() {
            if pl_link.is_some() {
                est_buttons_w += 84.0;
            }
            if show_download_all {
                est_buttons_w += 124.0;
            }
            est_buttons_w += 88.0; // Delete
        }
        let editing_this_pl = playlist_id.is_some() && self.rename_playlist_id == playlist_id;
        let avail_w = ui.available_width();
        let title_font_sz = if playlist_id.is_some() { 23.0 } else { 19.0 };
        let title_w = ui.fonts(|f| {
            f.layout_no_wrap(title.to_owned(), egui::FontId::proportional(title_font_sz), ACCENT_WHITE)
                .size()
                .x
        });
        let edit_icon_w = if playlist_id.is_some() { 28.0 } else { 0.0 };
        let left_budget = avail_w - est_buttons_w - 36.0;
        // When renaming inline, require at least 200 px (130 px input + 70 px for TextEdit frame
        // padding and the two compact circular icon buttons) so the editor never collides even at
        // 125%–150% Windows DPI scaling.
        let fits_inline = if editing_this_pl {
            left_budget >= 200.0
        } else {
            avail_w >= title_w + edit_icon_w + est_buttons_w + 36.0
        };
        let inline_edit_w = (left_budget - 68.0).clamp(130.0, 220.0);

        let shuffle_on = self.settings.shuffle;
        let mut header_action: Option<HeaderBtnAction> = None;

        let render_buttons = |ui: &mut Ui, action: &mut Option<HeaderBtnAction>| {
            if has_tracks {
                if header_action_button(ui, "Play All", false, false).clicked() {
                    *action = Some(HeaderBtnAction::PlayAll);
                }
                if header_action_button(ui, "Shuffle", shuffle_on, false).clicked() {
                    *action = Some(HeaderBtnAction::Shuffle);
                }
                if show_edit_tags && header_action_button(ui, "Edit Tags", false, false).clicked() {
                    *action = Some(HeaderBtnAction::EditTags);
                }
            }
            if let Some(ref pl) = pl_info {
                if let Some(ref link) = pl_link {
                    if header_action_button(ui, "Sync", false, false).clicked() {
                        *action = Some(HeaderBtnAction::Sync(pl.id, link.clone()));
                    }
                }
                if show_download_all && header_action_button(ui, "Download All", false, false).clicked() {
                    *action = Some(HeaderBtnAction::DownloadAll);
                }
                if header_action_button(ui, "Delete", false, true).clicked() {
                    *action = Some(HeaderBtnAction::Delete(pl.id));
                }
            }
        };

        let mut commit_rename: Option<(i64, String)> = None;
        let mut cancel_rename = false;
        let mut start_rename: Option<(i64, String)> = None;

        let render_title = |ui: &mut Ui,
                            rename_buf: &mut String,
                            rename_focus: &mut bool,
                            commit: &mut Option<(i64, String)>,
                            cancel: &mut bool,
                            start: &mut Option<(i64, String)>| {
            if editing_this_pl {
                if let Some(pid) = playlist_id {
                    let edit_w = if fits_inline {
                        inline_edit_w
                    } else {
                        (avail_w - 64.0).clamp(120.0, 260.0)
                    };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let r = ui.add(
                            egui::TextEdit::singleline(rename_buf)
                                .desired_width(edit_w)
                                .clip_text(true)
                                .hint_text("Playlist title…"),
                        );
                        if *rename_focus {
                            r.request_focus();
                            *rename_focus = false;
                        }
                        if (r.has_focus() || r.lost_focus()) && ui.input(|i| i.key_pressed(Key::Escape)) {
                            *cancel = true;
                        } else if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            *commit = Some((pid, rename_buf.clone()));
                        }
                        let row_h = r.rect.height().max(22.0);
                        let cy = r.rect.center().y;

                        let (ok_rect, ok_resp) = ui.allocate_exact_size(vec2(22.0, row_h), Sense::click());
                        let ok_resp = ok_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Save playlist title");
                        let ok_center = pos2(ok_rect.center().x, cy);
                        if ok_resp.hovered() {
                            ui.painter().circle_filled(
                                ok_center,
                                10.5,
                                Color32::from_rgba_unmultiplied(255, 255, 255, 14),
                            );
                        }
                        let ok_col = if ok_resp.hovered() {
                            Color32::from_rgb(138, 196, 158)
                        } else {
                            TEXT_SECONDARY
                        };
                        paint_check_circle_icon(ui.painter(), ok_center, 18.0, ok_col);
                        if ok_resp.clicked() {
                            *commit = Some((pid, rename_buf.clone()));
                        }

                        let (cx_rect, cx_resp) = ui.allocate_exact_size(vec2(22.0, row_h), Sense::click());
                        let cx_resp = cx_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Cancel");
                        let cx_center = pos2(cx_rect.center().x, cy);
                        if cx_resp.hovered() {
                            ui.painter().circle_filled(
                                cx_center,
                                10.5,
                                Color32::from_rgba_unmultiplied(255, 255, 255, 14),
                            );
                        }
                        let cx_col = if cx_resp.hovered() {
                            Color32::from_rgb(200, 138, 138)
                        } else {
                            TEXT_SECONDARY
                        };
                        paint_x_circle_icon(ui.painter(), cx_center, 18.0, cx_col);
                        if cx_resp.clicked() {
                            *cancel = true;
                        }
                    });
                    return;
                }
            }
            if fits_inline {
                ui.horizontal(|ui| {
                    if let Some(pid) = playlist_id {
                        let r = ui.label(
                            RichText::new(title).size(23.0).strong().color(ACCENT_WHITE),
                        );
                        let row_h = r.rect.height().max(22.0);
                        let (ic_rect, ic_resp) = ui.allocate_exact_size(vec2(22.0, row_h), Sense::click());
                        let ic_resp = ic_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Edit playlist title");
                        let ic_col = if ic_resp.hovered() { ACCENT_WHITE } else { TEXT_MUTED };
                        paint_edit_title_icon(
                            ui.painter(),
                            pos2(ic_rect.center().x, r.rect.center().y),
                            15.0,
                            ic_col,
                        );
                        if ic_resp.clicked() {
                            *start = Some((pid, title.to_string()));
                        }
                    } else {
                        paint_nothing_text(ui, title, 18.0, ACCENT_WHITE);
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    let max_lbl_w = if playlist_id.is_some() {
                        (avail_w - 30.0).max(80.0)
                    } else {
                        avail_w.max(80.0)
                    };
                    let stacked_title_w = ui.fonts(|f| {
                        f.layout_no_wrap(
                            title.to_owned(),
                            egui::FontId::proportional(18.0),
                            ACCENT_WHITE,
                        )
                        .size()
                        .x
                    });
                    let lbl_box_w = (stacked_title_w + 4.0).min(max_lbl_w);
                    let r = ui
                        .allocate_ui(vec2(lbl_box_w, 24.0), |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(title).size(18.0).strong().color(ACCENT_WHITE),
                                )
                                .truncate(),
                            )
                        })
                        .inner;
                    if let Some(pid) = playlist_id {
                        let row_h = r.rect.height().max(20.0);
                        let (ic_rect, ic_resp) = ui.allocate_exact_size(vec2(20.0, row_h), Sense::click());
                        let ic_resp = ic_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Edit playlist title");
                        let ic_col = if ic_resp.hovered() { ACCENT_WHITE } else { TEXT_MUTED };
                        paint_edit_title_icon(
                            ui.painter(),
                            pos2(ic_rect.center().x, r.rect.center().y),
                            14.0,
                            ic_col,
                        );
                        if ic_resp.clicked() {
                            *start = Some((pid, title.to_string()));
                        }
                    }
                });
            }
        };

        if fits_inline {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    render_title(
                        ui,
                        &mut self.rename_playlist_buf,
                        &mut self.rename_playlist_focus,
                        &mut commit_rename,
                        &mut cancel_rename,
                        &mut start_rename,
                    );
                    ui.label(RichText::new(subtitle).small().color(TEXT_SECONDARY));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    render_buttons(ui, &mut header_action);
                });
            });
        } else {
            ui.vertical(|ui| {
                render_title(
                    ui,
                    &mut self.rename_playlist_buf,
                    &mut self.rename_playlist_focus,
                    &mut commit_rename,
                    &mut cancel_rename,
                    &mut start_rename,
                );
                ui.label(RichText::new(subtitle).small().color(TEXT_SECONDARY));
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    render_buttons(ui, &mut header_action);
                });
            });
        }

        if let Some((pid, cur_name)) = start_rename {
            self.rename_playlist_id = Some(pid);
            self.rename_playlist_buf = cur_name;
            self.rename_playlist_focus = true;
        }
        if cancel_rename {
            self.rename_playlist_id = None;
            self.rename_playlist_buf.clear();
            self.rename_playlist_focus = false;
        } else if let Some((pid, new_name)) = commit_rename {
            let trimmed = new_name.trim();
            if trimmed == title.trim() {
                self.rename_playlist_id = None;
                self.rename_playlist_buf.clear();
                self.rename_playlist_focus = false;
            } else {
                match self.lib.rename_playlist(pid, trimmed) {
                    Ok(()) => {
                        self.playlists_cache = Arc::new(self.lib.list_playlists());
                        self.rename_playlist_id = None;
                        self.rename_playlist_buf.clear();
                        self.rename_playlist_focus = false;
                        self.toast("Playlist renamed");
                    }
                    Err(e) => self.toast(format!("Rename failed: {e}")),
                }
            }
        }

        if let Some(act) = header_action {
            match act {
                HeaderBtnAction::PlayAll => {
                    let ids: Vec<i64> = tracks.iter().map(|t| t.id).collect();
                    self.player.play_tracks(ids, 0, &self.settings);
                }
                HeaderBtnAction::Shuffle => {
                    self.settings.shuffle = !self.settings.shuffle;
                    self.settings.save();
                    if self.settings.shuffle {
                        let ids: Vec<i64> = tracks.iter().map(|t| t.id).collect();
                        self.player.play_tracks(ids, 0, &self.settings);
                    }
                }
                HeaderBtnAction::EditTags => {
                    let q = self.track_filter.trim().to_ascii_lowercase();
                    let batch: Vec<Track> = tracks
                        .iter()
                        .filter(|t| {
                            t.source == "local"
                                && (q.is_empty()
                                    || t.title.to_ascii_lowercase().contains(&q)
                                    || t.artist.to_ascii_lowercase().contains(&q)
                                    || t.album.to_ascii_lowercase().contains(&q))
                        })
                        .cloned()
                        .collect();
                    self.open_tag_editor(batch, ctx);
                }
                HeaderBtnAction::Sync(pid, link) => {
                    let tx = self.bg_tx.clone();
                    let s = self.settings.clone();
                    self.toast("Syncing remote playlist…");
                    thread::spawn(move || {
                        let _ = tx.send(BgResult::PlaylistSynced(pid, fetch_link(&link, &s)));
                    });
                }
                HeaderBtnAction::DownloadAll => {
                    self.downloader.enqueue_many(tracks, &self.settings);
                    self.toast("Queued playlist for offline download");
                }
                HeaderBtnAction::Delete(pid) => {
                    if self.rename_playlist_id == Some(pid) {
                        self.rename_playlist_id = None;
                        self.rename_playlist_buf.clear();
                        self.rename_playlist_focus = false;
                    }
                    self.lib.delete_playlist(pid);
                    self.refresh_caches();
                    self.navigate(Page::Home);
                    return;
                }
            }
        }

        ui.add_space(10.0);
        let filter_avail = ui.available_width();
        let show_sort = matches!(self.page, Page::Songs);
        let sort_inline = !show_sort || filter_avail >= 650.0;
        let filter_box_w = if !show_sort {
            (filter_avail - 24.0).clamp(100.0, 260.0)
        } else if sort_inline {
            (filter_avail - 390.0).clamp(180.0, 260.0)
        } else {
            (filter_avail - 24.0).max(80.0)
        };
        let mut new_sort: Option<&str> = None;
        if sort_inline {
            ui.horizontal(|ui| {
                egui::Frame::none()
                    .fill(SURFACE_CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(egui::Margin::symmetric(12.0, 7.0))
                    .show(ui, |ui| {
                        let filter_resp = ui.add_sized(
                            vec2(filter_box_w, 22.0),
                            egui::TextEdit::singleline(&mut self.track_filter)
                                .frame(false)
                                .hint_text(RichText::new("Filter tracks…").color(TEXT_SECONDARY)),
                        );
                        if filter_resp.changed() {
                            self.selected_track = None;
                        }
                    });
                if show_sort {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        for (key, lbl) in [
                            ("year", "Year"),
                            ("plays", "Plays"),
                            ("added", "Added"),
                            ("album", "Album"),
                            ("title", "Title"),
                            ("artist", "Artist"),
                        ] {
                            let active = self.sort_order == key;
                            if chip_button(ui, lbl, active).clicked() {
                                new_sort = Some(key);
                            }
                        }
                    });
                }
            });
        } else {
            egui::Frame::none()
                .fill(SURFACE_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                .rounding(Rounding::same(10.0))
                .inner_margin(egui::Margin::symmetric(12.0, 7.0))
                .show(ui, |ui| {
                    let filter_resp = ui.add_sized(
                        vec2(filter_box_w, 22.0),
                        egui::TextEdit::singleline(&mut self.track_filter)
                            .frame(false)
                            .hint_text(RichText::new("Filter tracks…").color(TEXT_SECONDARY)),
                    );
                    if filter_resp.changed() {
                        self.selected_track = None;
                    }
                });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                for (key, lbl) in [
                    ("artist", "Artist"),
                    ("title", "Title"),
                    ("album", "Album"),
                    ("added", "Added"),
                    ("plays", "Plays"),
                    ("year", "Year"),
                ] {
                    let active = self.sort_order == key;
                    if chip_button(ui, lbl, active).clicked() {
                        new_sort = Some(key);
                    }
                }
            });
        }
        if let Some(key) = new_sort {
            self.sort_order = key.into();
            self.refresh_page_data();
        }

        ui.add_space(8.0);
        let q = self.track_filter.trim().to_ascii_lowercase();
        let filtered: Vec<&Track> = if q.is_empty() {
            tracks.iter().collect()
        } else {
            tracks
                .iter()
                .filter(|t| {
                    t.title.to_ascii_lowercase().contains(&q)
                        || t.artist.to_ascii_lowercase().contains(&q)
                        || t.album.to_ascii_lowercase().contains(&q)
                })
                .collect()
        };

        let cur_id = self.player.current.as_ref().map(|t| t.id);
        let mut play_idx: Option<usize> = None;
        let mut menu_action: Option<(usize, TrackMenuAction)> = None;
        let playlists = Arc::clone(&self.playlists_cache);

        let mut remove_from_pl: Option<(i64, i64)> = None;
        let mut any_menu_open = false;
        let mut any_secondary_clicked = false;

        ScrollArea::vertical()
            .id_salt(("track_list_scroll", title))
            .auto_shrink([false, false])
            .show_rows(ui, 50.0, filtered.len(), |ui, range| {
                for row_i in range {
                    let t = filtered[row_i];
                    let is_cur = cur_id == Some(t.id);
                    let row_w = ui.available_width();
                    let (row_rect, resp) = ui.push_id(t.id, |ui| {
                        ui.allocate_exact_size(vec2(row_w, 50.0), Sense::click())
                    }).inner;
                    if resp.secondary_clicked() {
                        self.selected_track = Some(t.id);
                        any_secondary_clicked = true;
                    }
                    let is_sel = self.selected_track == Some(t.id);
                    let hovered = ui.rect_contains_pointer(row_rect.intersect(ui.clip_rect()));
                    let row_bg = if hovered {
                        SURFACE_HOVER
                    } else if is_cur {
                        SURFACE_ACTIVE
                    } else if is_sel {
                        SURFACE_HOVER
                    } else {
                        Color32::TRANSPARENT
                    };
                    if row_bg != Color32::TRANSPARENT {
                        ui.painter().rect_filled(row_rect, Rounding::same(8.0), row_bg);
                    }
                    if is_sel {
                        ui.painter().rect_stroke(
                            row_rect,
                            Rounding::same(8.0),
                            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(30, 215, 96, 140)),
                        );
                    }
                    let inner_rect = row_rect.shrink2(vec2(10.0, 6.0));
                    let mut remove_clicked = false;
                    let show_index = is_cur || row_w >= 330.0;
                    let show_badge = row_w >= 380.0;
                    ui.allocate_new_ui(
                        egui::UiBuilder::new()
                            .max_rect(inner_rect)
                            .layout(Layout::left_to_right(Align::Center)),
                        |ui| {
                            ui.set_clip_rect(ui.clip_rect().intersect(inner_rect));
                            // Track index or live audio-reactive playing bars
                            if show_index {
                                if is_cur {
                                    paint_playing_bars(ui, 4.0, self.playing_bars);
                                } else {
                                    ui.label(
                                        RichText::new(format!("{:02}", row_i + 1))
                                            .monospace()
                                            .small()
                                            .color(TEXT_MUTED),
                                    );
                                }
                            }
                            // Cover art thumbnail for EVERY track row
                            let tex = self.art.get(t, &self.settings.folder_art_names);
                            let thumb_r = paint_cover_thumb(ui, 38.0, tex, 8.0);
                            if thumb_r.clicked() || thumb_r.double_clicked() {
                                play_idx = Some(row_i);
                            }
                            ui.add_space(6.0);
                            let base_reserve = if show_badge { 156.0 } else { 62.0 };
                            let fav_reserve = if t.favorite { 20.0 } else { 0.0 };
                            let right_reserve = base_reserve + fav_reserve + if playlist_id.is_some() { 26.0 } else { 0.0 };
                            let max_text_w = (ui.available_width() - right_reserve).max(60.0);
                            ui.vertical(|ui| {
                                ui.set_max_width(max_text_w);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&t.title)
                                            .color(if is_cur { ACCENT_GREEN } else { TEXT_PRIMARY })
                                            .strong(),
                                    )
                                    .truncate(),
                                );
                                let sub = if t.album.is_empty() {
                                    t.artist.clone()
                                } else {
                                    format!("{} · {}", t.artist, t.album)
                                };
                                ui.add(
                                    egui::Label::new(RichText::new(sub).small().color(TEXT_SECONDARY))
                                        .truncate(),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if let Some(pid) = playlist_id {
                                    if hovered {
                                        if close_button(ui, 18.0)
                                            .on_hover_text("Remove from playlist")
                                            .clicked()
                                        {
                                            remove_from_pl = Some((pid, t.id));
                                            remove_clicked = true;
                                        }
                                    } else {
                                        ui.allocate_space(vec2(18.0, 18.0));
                                    }
                                    ui.add_space(6.0);
                                }
                                ui.label(
                                    RichText::new(fmt_time(t.duration))
                                        .monospace()
                                        .small()
                                        .color(TEXT_SECONDARY),
                                );
                                if show_badge {
                                    ui.add_space(10.0);
                                    let badge = if t.is_hires() {
                                        "HI-RES"
                                    } else if t.lossless {
                                        "LOSSLESS"
                                    } else if t.source != "local" {
                                        "STREAM"
                                    } else {
                                        &t.codec
                                    };
                                    ui.label(RichText::new(badge).monospace().small().color(TEXT_MUTED));
                                }
                                if t.favorite {
                                    ui.label(RichText::new("♥").small().color(ACCENT_GREEN));
                                }
                            });
                        },
                    );

                    if !remove_clicked && resp.double_clicked() {
                        play_idx = Some(row_i);
                    }
                    resp.context_menu(|ui| {
                        any_menu_open = true;
                        if let Some(act) = show_track_context_menu(ui, t, &playlists, false, playlist_id) {
                            menu_action = Some((row_i, act));
                        }
                    });
                }
            });

        if !any_menu_open && !any_secondary_clicked {
            self.selected_track = None;
        }
        if let Some((pid, tid)) = remove_from_pl {
            if self.lib.remove_from_playlist(pid, tid) {
                if self.selected_track == Some(tid) {
                    self.selected_track = None;
                }
                self.playlists_cache = Arc::new(self.lib.list_playlists());
                self.refresh_page_data();
                self.toast("Removed from playlist");
            }
        }

        if let Some((i, act)) = menu_action {
            match act {
                TrackMenuAction::PlayNow => play_idx = Some(i),
                TrackMenuAction::RemoveFromQueue => {}
                other => self.apply_track_menu_action(other, ctx, false),
            }
        }
        if let Some(i) = play_idx {
            if let Some(tr) = filtered.get(i) {
                if self.should_play_row(tr.id) {
                    let ids: Vec<i64> = filtered.iter().map(|t| t.id).collect();
                    self.player.play_tracks(ids, i, &self.settings);
                }
            }
        }
    }

    pub(super) fn apply_track_menu_action(&mut self, action: TrackMenuAction, ctx: &Context, refresh_queue: bool) {
        match action {
            TrackMenuAction::PlayNow | TrackMenuAction::RemoveFromQueue => {}
            TrackMenuAction::PlayNext(id) => {
                self.player.play_next(&[id], &self.settings);
                self.toast("Queued next");
            }
            TrackMenuAction::AddToQueue(id) => {
                self.player.add_to_queue(&[id], &self.settings);
                self.toast("Added to queue");
            }
            TrackMenuAction::ToggleFavorite(id) => {
                if let Some(fav) = self.player.toggle_favorite(Some(id)) {
                    let _ = refresh_queue;
                    self.queue_cache_ids.clear();
                    self.refresh_page_data();
                    self.toast(if fav { "Added to Favorites" } else { "Removed from Favorites" });
                }
            }
            TrackMenuAction::EditTags(tr) => {
                self.open_tag_editor(vec![tr], ctx);
            }
            TrackMenuAction::RevealInExplorer(path) => {
                if let Some(parent) = Path::new(&path).parent() {
                    let _ = open::that(parent);
                }
            }
            TrackMenuAction::DownloadOffline(tr) => {
                self.downloader.enqueue(tr, &self.settings);
                self.toast("Queued download");
            }
            TrackMenuAction::AddToPlaylist(pid, tid) => {
                let (added, _) = self.lib.add_to_playlist(pid, &[tid]);
                self.playlists_cache = Arc::new(self.lib.list_playlists());
                if added > 0 {
                    self.toast("Added to playlist");
                } else {
                    self.toast("Already in playlist");
                }
            }
            TrackMenuAction::RemoveFromPlaylist(pid, tid) => {
                if self.lib.remove_from_playlist(pid, tid) {
                    if self.selected_track == Some(tid) {
                        self.selected_track = None;
                    }
                    self.playlists_cache = Arc::new(self.lib.list_playlists());
                    self.refresh_page_data();
                    self.toast("Removed from playlist");
                }
            }
        }
    }

    pub(super) fn show_home(&mut self, ui: &mut Ui) {
        let total_tracks = self.home_total_tracks;
        let greeting = match local_hour() {
            5..=11 => "Good Morning",
            12..=16 => "Good Afternoon",
            17..=20 => "Good Evening",
            _ => "Good Night",
        };

        ScrollArea::vertical().id_salt("home_main_scroll").show(ui, |ui| {
            // 1. Top Filter / Quick-Mix Pills (Spotify-inspired borderless translucent pills)
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if pill_button(ui, "All", self.active_quick_mix.is_none()).clicked() {
                    self.active_quick_mix = None;
                    let tracks = self.lib.all_tracks(&self.sort_order);
                    let ids: Vec<i64> = tracks.into_iter().map(|t| t.id).collect();
                    if ids.is_empty() {
                        self.toast("No tracks in library");
                    } else {
                        self.player.play_tracks(ids, 0, &self.settings);
                    }
                }
                for (lbl, kind) in [
                    ("Discovery", "discovery"),
                    ("Favorites", "favorites"),
                    ("Most Played", "most_played"),
                    ("Lossless", "lossless"),
                    ("Hi-Res", "hires"),
                ] {
                    let is_active = self.active_quick_mix.as_deref() == Some(kind);
                    if pill_button(ui, lbl, is_active).clicked() {
                        self.active_quick_mix = Some(kind.into());
                        let tracks = self.lib.smart_tracks(kind);
                        let ids: Vec<i64> = tracks.into_iter().map(|t| t.id).collect();
                        if ids.is_empty() {
                            self.toast(format!("No tracks in {lbl}"));
                        } else {
                            self.player.play_tracks(ids, 0, &self.settings);
                        }
                    }
                }
            });
            ui.add_space(16.0);

            if total_tracks == 0 {
                card_frame().show(ui, |ui| {
                    ui.label(RichText::new(greeting).size(22.0).strong().color(ACCENT_WHITE));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Add a local music folder or import a Spotify / YouTube playlist to get started.")
                            .color(TEXT_SECONDARY),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if pill_button(ui, "Add Music Folder", true).clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                self.lib.add_folder(&dir.to_string_lossy());
                                self.scanner.refresh_watch(self.settings.watch_folders);
                                self.scanner.scan_all();
                            }
                        }
                        if pill_button(ui, "Import Spotify / YouTube", false).clicked() {
                            self.navigate(Page::Stream { service: "spotify".into() });
                        }
                    });
                });
                return;
            }

            // 2. Compact 4-column Quick-Access Horizontal Tiles (Spotify-style top shortcut grid)
            let starter_cards = self.home_starter_cards.clone();
            let mut open_target: Option<Page> = None;
            if !starter_cards.is_empty() {
                let avail = (ui.available_width() - 4.0).max(260.0);
                let gap = 10.0_f32;
                let cols = if avail >= 720.0 { 4 } else if avail >= 460.0 { 2 } else { 1 };
                let card_w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).floor().max(150.0);
                for row in starter_cards.iter().take(4).collect::<Vec<_>>().chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(gap, 0.0);
                        for card in row {
                            let tex = card
                                .sample_track_id
                                .and_then(|id| self.sample_tracks.get(&id))
                                .and_then(|t| self.art.get(t, &self.settings.folder_art_names));
                            let tile_resp = egui::Frame::none()
                                .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 18))
                                .stroke(Stroke::NONE)
                                .rounding(Rounding::same(6.0))
                                .inner_margin(egui::Margin::ZERO)
                                .show(ui, |ui| {
                                    ui.set_width(card_w);
                                    ui.set_height(48.0);
                                    ui.horizontal_centered(|ui| {
                                        if paint_cover_thumb(ui, 48.0, tex, 6.0).clicked() {
                                            open_target = Some(card.target.clone());
                                        }
                                        ui.add_space(6.0);
                                        let lbl_r = ui.add(
                                            egui::Label::new(
                                                RichText::new(&card.title).strong().size(13.0).color(ACCENT_WHITE),
                                            )
                                            .sense(Sense::click())
                                            .truncate(),
                                        );
                                        if lbl_r.clicked() {
                                            open_target = Some(card.target.clone());
                                        }
                                    });
                                })
                                .response
                                .interact(Sense::click());
                            if tile_resp.clicked() {
                                open_target = Some(card.target.clone());
                            }
                        }
                    });
                    ui.add_space(8.0);
                }
                ui.add_space(16.0);
            }

            // 3. Time-of-day greeting + "To get you started" horizontal playlist & mix cards
            ui.label(RichText::new(greeting).size(28.0).strong().color(ACCENT_WHITE));
            ui.add_space(4.0);
            ui.label(RichText::new("To get you started").size(16.0).color(TEXT_SECONDARY));
            ui.add_space(12.0);
            if !starter_cards.is_empty() {
                ScrollArea::horizontal()
                    .id_salt("home_recent_playlists")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = vec2(16.0, 0.0);
                            let tile_w = 154.0_f32;
                            for card in &starter_cards {
                                let tex = card
                                    .sample_track_id
                                    .and_then(|id| self.sample_tracks.get(&id))
                                    .and_then(|t| self.art.get(t, &self.settings.folder_art_names));
                                ui.allocate_ui_with_layout(
                                    vec2(tile_w, tile_w + 50.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(tile_w);
                                        ui.spacing_mut().item_spacing.y = 3.0;
                                        if paint_frameless_art(ui, tile_w, tex, 8.0).clicked() {
                                            open_target = Some(card.target.clone());
                                        }
                                        ui.add_space(4.0);
                                        let name_r = ui.add(
                                            egui::Label::new(
                                                RichText::new(&card.title).strong().size(13.5).color(TEXT_PRIMARY),
                                            )
                                            .sense(Sense::click())
                                            .truncate(),
                                        );
                                        let sub_r = ui.add(
                                            egui::Label::new(
                                                RichText::new(&card.subtitle).small().color(TEXT_SECONDARY),
                                            )
                                            .sense(Sense::click())
                                            .truncate(),
                                        );
                                        if name_r.clicked() || sub_r.clicked() {
                                            open_target = Some(card.target.clone());
                                        }
                                    },
                                );
                            }
                        });
                    });
                ui.add_space(18.0);
            }
            if let Some(target) = open_target {
                self.navigate(target);
                return;
            }

            ui.add_space(18.0);
            // 4. Recently Played songs list
            let recent = self.home_recent_tracks.clone();
            if !recent.is_empty() {
                ui.label(RichText::new("RECENTLY PLAYED").monospace().small().color(TEXT_SECONDARY));
                ui.add_space(8.0);
                let cur_id = self.player.current.as_ref().map(|t| t.id);
                for (i, t) in recent.iter().take(12).enumerate() {
                    let is_cur = cur_id == Some(t.id);
                    let bg = if is_cur { SURFACE_ACTIVE } else { Color32::TRANSPARENT };
                    egui::Frame::none()
                        .fill(bg)
                        .rounding(Rounding::same(10.0))
                        .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let tex = self.art.get(t, &self.settings.folder_art_names);
                                let thumb_r = paint_cover_thumb(ui, 38.0, tex, 8.0);
                                let mut want_play = thumb_r.clicked() || thumb_r.double_clicked();
                                ui.add_space(6.0);
                                let resp = ui
                                    .vertical(|ui| {
                                        ui.label(RichText::new(&t.title).strong().color(if is_cur { ACCENT_GREEN } else { TEXT_PRIMARY }));
                                        ui.label(RichText::new(&t.artist).small().color(TEXT_SECONDARY));
                                    })
                                    .response
                                    .interact(Sense::click());
                                if resp.double_clicked() {
                                    want_play = true;
                                }
                                if want_play && self.should_play_row(t.id) {
                                    let ids: Vec<i64> = recent.iter().map(|x| x.id).collect();
                                    self.player.play_tracks(ids, i, &self.settings);
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(fmt_time(t.duration)).monospace().small().color(TEXT_MUTED));
                                    if is_cur {
                                        paint_playing_bars(ui, 3.5, self.playing_bars);
                                    }
                                });
                            });
                        });
                    ui.add_space(4.0);
                }
            }
        });
    }

}
