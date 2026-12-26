//! Main `eframe::App` frame loop (`update`, `clear_color`, and `on_exit`).

use super::*;

impl eframe::App for BeatsApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if !self.update_notified {
            match crate::platform::updater::current_status() {
                crate::platform::updater::UpdateStatus::ReadyToRestart(ver) => {
                    self.update_notified = true;
                    self.toast(format!("Beats {ver} downloaded — open About to restart & apply"));
                }
                crate::platform::updater::UpdateStatus::InstallerReady { version, .. } => {
                    self.update_notified = true;
                    self.toast(format!("Beats {version} ready — open About to install update"));
                }
                _ => {}
            }
        }
        if !self.dwm_applied && apply_dark_rounded_frame() {
            self.dwm_applied = true;
        }

        self.poll_background(ctx);
        if let Some((window, np)) = self.pending_fs {
            if is_borderless_fullscreen() == window {
                self.pending_fs = None;
                if np && !self.fullscreen_np {
                    self.navigate(Page::NowPlaying);
                }
                self.window_fullscreen = window;
                self.fullscreen_np = np;
                self.lyrics_no_anim_frames = 2;
            }
        }
        self.handle_shortcuts(ctx);

        while let Ok((tid, url)) = self.smtc_cover_rx.try_recv() {
            if self.smtc_cover_track_id == Some(tid) {
                self.smtc_cover_url = url;
            }
        }
        if let Some(cur) = self.player.current.clone() {
            if self.last_saved_track_id != Some(cur.id) {
                self.last_saved_track_id = Some(cur.id);
                self.player.save_session(&mut self.settings);
                self.last_session_save = Instant::now();
            }
            let smtc_track_changed = self.smtc_cover_track_id != Some(cur.id);
            let smtc_retry_remote = !smtc_track_changed
                && self.smtc_cover_url.is_none()
                && cur.source != "local"
                && self.player.engine.state == PlaybackState::Playing
                && self
                    .smtc_cover_retry_after
                    .is_some_and(|until| Instant::now() >= until);
            if smtc_track_changed || smtc_retry_remote {
                self.smtc_cover_track_id = Some(cur.id);
                if smtc_track_changed {
                    self.smtc_cover_url = None;
                    if matches!(self.page, Page::Home) || matches!(self.page, Page::Smart(ref k) if k == "recent_played") {
                        self.refresh_page_data();
                    }
                }
                self.smtc_cover_retry_after = if cur.source != "local" {
                    Some(Instant::now() + Duration::from_secs(20))
                } else {
                    None
                };
                let track_clone = cur;
                let names = self.settings.folder_art_names.clone();
                let tx = self.smtc_cover_tx.clone();
                let ctx_wake = ctx.clone();
                std::thread::spawn(move || {
                    let url = export_smtc_cover(&track_clone, &names);
                    let _ = tx.send((track_clone.id, url));
                    ctx_wake.request_repaint();
                });
            }
        } else if self.smtc_cover_track_id.is_some() {
            self.smtc_cover_track_id = None;
            self.smtc_cover_url = None;
            cleanup_smtc_covers();
        }

        let playing = self.player.engine.state == PlaybackState::Playing;
        let stopped = self.player.engine.state == PlaybackState::Stopped;
        {
            let cur = self.player.current.as_ref();
            self.platform.sync_playback(
                playing,
                stopped,
                cur.map(|t| t.title.as_str()),
                cur.map(|t| t.artist.as_str()),
                cur.map(|t| t.album.as_str()),
                self.smtc_cover_url.as_deref(),
                cur.map(|t| if t.duration > 0.1 { t.duration } else { self.player.engine.format.duration }),
                self.player.engine.position(),
            );
        }

        // Poll Tag Editor background workers even while minimized/occluded
        let modified_tag_ids = self.tag_editor.poll_background(ctx);
        let pause_scanner =
            self.tag_editor.busy || self.batch_progress.is_some() || self.downloader.active_count() > 0;
        if pause_scanner != self.was_scanner_paused {
            self.was_scanner_paused = pause_scanner;
            self.scanner.set_paused(pause_scanner);
            if pause_scanner {
                self.scanner.cancel();
            }
        }
        if !modified_tag_ids.is_empty() {
            for id in &modified_tag_ids {
                self.art.invalidate(*id);
            }
            if let Some(ref cur) = self.player.current {
                if modified_tag_ids.contains(&cur.id) {
                    self.player.current = self.lib.get_track(cur.id);
                    self.smtc_cover_track_id = None;
                }
            }
            self.refresh_caches();
        }
        if !self.tag_editor.busy {
            if let Some((tid, pos, was_playing)) = self.tag_edit_resume.take() {
                self.art.invalidate(tid);
                self.smtc_cover_track_id = None;
                self.player.reload_current_at(tid, pos, was_playing, &self.settings);
            }
        }
        // Low-RAM idle / minimized handling: release unused cover textures & trim Windows working set
        if playing && self.last_session_save.elapsed() >= Duration::from_secs(15) {
            self.player.save_session(&mut self.settings);
            self.last_session_save = Instant::now();
        }

        let (minimized, focused) = ctx.input(|i| {
            (
                i.viewport().minimized.unwrap_or(false),
                i.viewport().focused.unwrap_or(true),
            )
        });
        if focused {
            self.window_occluded = false;
        } else if minimized {
            self.window_occluded = true;
        } else if self.was_minimized || self.last_occlusion_check.elapsed() >= Duration::from_millis(250) {
            self.last_occlusion_check = Instant::now();
            self.window_occluded = is_window_occluded();
        }
        let hidden = minimized || self.window_occluded;
        if hidden {
            if !self.was_minimized {
                self.was_minimized = true;
                self.art.trim_to(self.player.current.as_ref().map(|t| t.id));
                self.shaped_text.clear();
                // Trim cold UI/GL pages whenever hidden; active audio buffers stay resident.
                trim_working_set();
            }
            let bg_ms = if self.player.is_sleep_fading() {
                60
            } else if playing || self.scanner.is_running() || self.downloader.active_count() > 0 {
                1000
            } else {
                2000
            };
            ctx.request_repaint_after(Duration::from_millis(bg_ms));
            return;
        } else if self.was_minimized {
            self.was_minimized = false;
            ctx.request_repaint();
        }

        // Flush debounced slider settings writes once movement settles (prevents per-frame C: writes).
        if let Some(dirty_at) = self.settings_dirty_at {
            if dirty_at.elapsed() >= Duration::from_millis(600) {
                self.settings_dirty_at = None;
                self.settings.save();
            }
        }

        // Update live 3-bar audio equalizer levels (non-blocking try_lock on audio ring).
        let target_bars = if playing {
            if let Ok(ring) = self.player.engine.analyzer.ring.try_lock() {
                ring.mini_eq_bars()
            } else {
                self.playing_bars
            }
        } else {
            [0.22, 0.34, 0.26]
        };
        for i in 0..3 {
            let alpha = if target_bars[i] > self.playing_bars[i] { 0.55 } else { 0.22 };
            self.playing_bars[i] += (target_bars[i] - self.playing_bars[i]) * alpha;
        }

        let is_stream_cur = self
            .player
            .current
            .as_ref()
            .is_some_and(|t| t.source != "local");
        let stream_buffering = self.player.engine.state == PlaybackState::Buffering && is_stream_cur;
        if stream_buffering {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else if (playing && self.page == Page::NowPlaying && self.settings.np_analyzer)
            || self.scanner.is_running()
            || self.player.is_sleep_fading()
        {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if playing {
            ctx.request_repaint_after(Duration::from_millis(200));
        } else if !self.toasts.is_empty() || self.downloader.active_count() > 0 {
            ctx.request_repaint_after(Duration::from_millis(500));
        } else {
            ctx.request_repaint_after(Duration::from_millis(1500));
        }

        // Edge-to-edge pure AMOLED #000000 partitions separated by striking white lines.
        // Player bar is placed BEFORE side panels so it spans 100% left-to-right across the bottom.
        if !self.fullscreen_np {
            self.show_titlebar(ctx);
        } else {
            set_max_button_rect(0, 0, 0, 0);
        }
        self.show_player_bar(ctx);
        if !self.fullscreen_np {
            self.show_sidebar(ctx);
            self.show_queue_drawer(ctx);
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG_BLACK).inner_margin(egui::Margin {
                left: if self.fullscreen_np { 8.0 } else { 4.0 },
                right: if self.show_queue && !self.fullscreen_np { 4.0 } else { 8.0 },
                top: 4.0,
                bottom: 8.0,
            }))
            .show(ctx, |ui| {
                panel_frame(22.0, 18.0).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    // Smoothly cross-fade top ambient glow to match the currently playing song's cover art
                    let target = self
                        .player
                        .current
                        .as_ref()
                        .and_then(|t| self.art.accent_color(t.id))
                        .unwrap_or(AMBIENT_GLOW_TOP);
                    let tr = [target.r() as f32, target.g() as f32, target.b() as f32];
                    let mut transitioning = false;
                    for i in 0..3 {
                        let diff = tr[i] - self.ambient_color[i];
                        if diff.abs() > 0.6 {
                            self.ambient_color[i] += diff * 0.12;
                            transitioning = true;
                        } else {
                            self.ambient_color[i] = tr[i];
                        }
                    }
                    if transitioning {
                        ctx.request_repaint_after(Duration::from_millis(33));
                    }
                    let cur_glow = Color32::from_rgb(
                        self.ambient_color[0].clamp(0.0, 255.0) as u8,
                        self.ambient_color[1].clamp(0.0, 255.0) as u8,
                        self.ambient_color[2].clamp(0.0, 255.0) as u8,
                    );
                    paint_panel_crossfade(
                        ui,
                        ui.max_rect().expand2(vec2(22.0, 18.0)),
                        cur_glow,
                        SURFACE_PANEL,
                    );
                    let page = self.page.clone();
                    match page {
                        Page::Home => self.show_home(ui),
                        Page::Songs => {
                            let prev_gen = self.cache_gen;
                            let list = std::mem::take(&mut self.track_cache);
                            self.show_track_table(ui, ctx, "Songs", &format!("{} tracks", list.len()), &list, None);
                            if self.cache_gen == prev_gen {
                                self.track_cache = list;
                            }
                        }
                        Page::Albums => {
                            paint_nothing_text(ui, "Albums", 18.0, ACCENT_WHITE);
                            ui.add_space(14.0);
                            let albums = std::mem::take(&mut self.albums_cache);
                            let mut open_album = None;
                            let mut edit_album = None;
                            let avail = (ui.available_width() - 16.0).max(160.0);
                            let gap = 18.0_f32;
                            let cols = ((avail + gap) / (168.0 + gap)).floor().max(2.0) as usize;
                            let tile_w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).floor().max(120.0);
                            let row_h = tile_w + 54.0 + 18.0;
                            let num_rows = (albums.len() + cols - 1) / cols;
                            ScrollArea::vertical()
                                .id_salt("albums_grid_scroll")
                                .auto_shrink([false, false])
                                .show_rows(ui, row_h, num_rows, |ui, row_range| {
                                    for row_idx in row_range {
                                        let start = row_idx * cols;
                                        let end = (start + cols).min(albums.len());
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(gap, 0.0);
                                            for a in &albums[start..end] {
                                                let tex = self
                                                    .sample_tracks
                                                    .get(&a.sample_track_id)
                                                    .and_then(|t| self.art.get(t, &self.settings.folder_art_names));
                                                ui.allocate_ui_with_layout(
                                                    vec2(tile_w, tile_w + 54.0),
                                                    Layout::top_down(Align::Min),
                                                    |ui| {
                                                        ui.set_width(tile_w);
                                                        ui.spacing_mut().item_spacing.y = 3.0;
                                                        let art_r = paint_frameless_art(ui, tile_w, tex, 8.0);
                                                        if art_r.clicked() {
                                                            open_album = Some((a.album.clone(), a.album_artist.clone()));
                                                        }
                                                        ui.add_space(4.0);
                                                        let title_r = ui.add(
                                                            egui::Label::new(
                                                                RichText::new(&a.album).strong().size(13.0).color(TEXT_PRIMARY),
                                                            )
                                                            .sense(Sense::click())
                                                            .truncate(),
                                                        );
                                                        let sub = format!(
                                                            "{} · {} track{}",
                                                            a.album_artist,
                                                            a.track_count,
                                                            if a.track_count == 1 { "" } else { "s" }
                                                        );
                                                        let sub_r = ui.add(
                                                            egui::Label::new(
                                                                RichText::new(sub).small().color(TEXT_SECONDARY),
                                                            )
                                                            .sense(Sense::click())
                                                            .truncate(),
                                                        );
                                                        if title_r.clicked() || sub_r.clicked() {
                                                            open_album = Some((a.album.clone(), a.album_artist.clone()));
                                                        }
                                                        for r in [&art_r, &title_r, &sub_r] {
                                                            r.context_menu(|ui| {
                                                                if ui.button("Edit tags…").clicked() {
                                                                    edit_album = Some((a.album.clone(), a.album_artist.clone()));
                                                                    ui.close_menu();
                                                                }
                                                            });
                                                        }
                                                    },
                                                );
                                            }
                                        });
                                        ui.add_space(18.0);
                                    }
                                });
                            self.albums_cache = albums;
                            if let Some((album, album_artist)) = edit_album {
                                let trs = self.lib.album_tracks(&album, &album_artist);
                                self.open_tag_editor(trs, ctx);
                            }
                            if let Some((album, album_artist)) = open_album {
                                self.navigate(Page::AlbumDetail { album, album_artist });
                            }
                        }
                        Page::AlbumDetail { album, album_artist } => {
                            let prev_gen = self.cache_gen;
                            let list = std::mem::take(&mut self.track_cache);
                            self.show_track_table(ui, ctx, &album, &album_artist, &list, None);
                            if self.cache_gen == prev_gen {
                                self.track_cache = list;
                            }
                        }
                        Page::Artists => {
                            paint_nothing_text(ui, "Artists", 18.0, ACCENT_WHITE);
                            ui.add_space(14.0);
                            let artists = std::mem::take(&mut self.artists_cache);
                            let mut open_artist = None;
                            let mut edit_artist = None;
                            let avail = (ui.available_width() - 16.0).max(160.0);
                            let gap = 20.0_f32;
                            let cols = ((avail + gap) / (156.0 + gap)).floor().max(2.0) as usize;
                            let tile_w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).floor().max(116.0);
                            let row_h = tile_w + 52.0 + 18.0;
                            let num_rows = (artists.len() + cols - 1) / cols;
                            ScrollArea::vertical()
                                .id_salt("artists_grid_scroll")
                                .auto_shrink([false, false])
                                .show_rows(ui, row_h, num_rows, |ui, row_range| {
                                    for row_idx in row_range {
                                        let start = row_idx * cols;
                                        let end = (start + cols).min(artists.len());
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(gap, 0.0);
                                            for a in &artists[start..end] {
                                                let tex = self
                                                    .sample_tracks
                                                    .get(&a.sample_track_id)
                                                    .and_then(|t| self.art.get(t, &self.settings.folder_art_names));
                                                ui.allocate_ui_with_layout(
                                                    vec2(tile_w, tile_w + 52.0),
                                                    Layout::top_down(Align::Center),
                                                    |ui| {
                                                        ui.set_width(tile_w);
                                                        ui.spacing_mut().item_spacing.y = 3.0;
                                                        let art_r = paint_frameless_art(ui, tile_w, tex, tile_w * 0.5);
                                                        if art_r.clicked() {
                                                            open_artist = Some(a.name.clone());
                                                        }
                                                        ui.add_space(5.0);
                                                        let name_r = ui.add(
                                                            egui::Label::new(
                                                                RichText::new(&a.name).strong().size(13.0).color(TEXT_PRIMARY),
                                                            )
                                                            .sense(Sense::click())
                                                            .truncate(),
                                                        );
                                                        let stats_r = ui.add(
                                                            egui::Label::new(
                                                                RichText::new(format!("{} albums · {} tracks", a.album_count, a.track_count))
                                                                    .small()
                                                                    .color(TEXT_SECONDARY),
                                                            )
                                                            .sense(Sense::click())
                                                            .truncate(),
                                                        );
                                                        if name_r.clicked() || stats_r.clicked() {
                                                            open_artist = Some(a.name.clone());
                                                        }
                                                        for r in [&art_r, &name_r, &stats_r] {
                                                            r.context_menu(|ui| {
                                                                if ui.button("Edit tags…").clicked() {
                                                                    edit_artist = Some(a.name.clone());
                                                                    ui.close_menu();
                                                                }
                                                            });
                                                        }
                                                    },
                                                );
                                            }
                                        });
                                        ui.add_space(18.0);
                                    }
                                });
                            self.artists_cache = artists;
                            if let Some(name) = edit_artist {
                                let trs = self.lib.artist_tracks(&name);
                                self.open_tag_editor(trs, ctx);
                            }
                            if let Some(name) = open_artist {
                                self.navigate(Page::ArtistDetail { name });
                            }
                        }
                        Page::ArtistDetail { name } => {
                            let prev_gen = self.cache_gen;
                            let list = std::mem::take(&mut self.track_cache);
                            self.show_track_table(ui, ctx, &name, &format!("{} tracks", list.len()), &list, None);
                            if self.cache_gen == prev_gen {
                                self.track_cache = list;
                            }
                        }
                        Page::Genres => {
                            paint_nothing_text(ui, "Genres", 18.0, ACCENT_WHITE);
                            ui.add_space(10.0);
                            let genres = self.genres_cache.clone();
                            let mut open_g = None;
                            let mut edit_g = None;
                            ui.horizontal_wrapped(|ui| {
                                for g in &genres {
                                    let resp = pill_button(ui, &format!("{} ({})", g.name, g.track_count), false);
                                    if resp.clicked() {
                                        open_g = Some(g.name.clone());
                                    }
                                    resp.context_menu(|ui| {
                                        if ui.button("Edit tags…").clicked() {
                                            edit_g = Some(g.name.clone());
                                            ui.close_menu();
                                        }
                                    });
                                }
                            });
                            if let Some(name) = edit_g {
                                let trs = self.lib.genre_tracks(&name);
                                self.open_tag_editor(trs, ctx);
                            }
                            if let Some(name) = open_g {
                                self.navigate(Page::GenreDetail { name });
                            }
                        }
                        Page::GenreDetail { name } => {
                            let prev_gen = self.cache_gen;
                            let list = std::mem::take(&mut self.track_cache);
                            self.show_track_table(ui, ctx, &name, &format!("{} tracks", list.len()), &list, None);
                            if self.cache_gen == prev_gen {
                                self.track_cache = list;
                            }
                        }
                        Page::Folders => {
                            let mut folder_act: Option<&str> = None;
                            if ui.available_width() >= 340.0 {
                                ui.horizontal(|ui| {
                                    paint_nothing_text(ui, "Folders", 18.0, ACCENT_WHITE);
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if pill_button(ui, "+ Add Folder", true).clicked() {
                                            folder_act = Some("add");
                                        }
                                        if pill_button(ui, "Rescan All", false).clicked() {
                                            folder_act = Some("rescan");
                                        }
                                    });
                                });
                            } else {
                                paint_nothing_text(ui, "Folders", 18.0, ACCENT_WHITE);
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    if pill_button(ui, "+ Add Folder", true).clicked() {
                                        folder_act = Some("add");
                                    }
                                    if pill_button(ui, "Rescan All", false).clicked() {
                                        folder_act = Some("rescan");
                                    }
                                });
                            }
                            match folder_act {
                                Some("add") => {
                                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                        self.lib.add_folder(&dir.to_string_lossy());
                                        self.scanner.refresh_watch(self.settings.watch_folders);
                                        self.scanner.scan_all();
                                    }
                                }
                                Some("rescan") => self.scanner.scan_all(),
                                _ => {}
                            }
                            ui.add_space(12.0);
                            let mut edit_folder = None;
                            for (path, cnt) in self.lib.list_folders() {
                                card_frame().show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let path_max_w = (ui.available_width() - 165.0).max(80.0);
                                        let info_resp = ui
                                            .vertical(|ui| {
                                                ui.set_max_width(path_max_w);
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(&path).strong().color(TEXT_PRIMARY),
                                                    )
                                                    .truncate(),
                                                );
                                                ui.label(RichText::new(format!("{cnt} tracks")).small().color(TEXT_SECONDARY));
                                            })
                                            .response
                                            .interact(Sense::click());
                                        if cnt > 0 {
                                            info_resp.context_menu(|ui| {
                                                if ui.button("Edit tags…").clicked() {
                                                    edit_folder = Some(path.clone());
                                                    ui.close_menu();
                                                }
                                            });
                                        }
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if chip_button(ui, "Remove", false).clicked() {
                                                self.lib.remove_folder(&path);
                                                self.scanner.refresh_watch(self.settings.watch_folders);
                                                self.refresh_caches();
                                            }
                                            if cnt > 0 && chip_button(ui, "Edit Tags", false).clicked() {
                                                edit_folder = Some(path.clone());
                                            }
                                        });
                                    });
                                });
                                ui.add_space(6.0);
                            }
                            if let Some(folder_path) = edit_folder {
                                let trs = self.lib.folder_tracks(&folder_path);
                                self.open_tag_editor(trs, ctx);
                            }
                        }
                        Page::Smart(kind) => {
                            let prev_gen = self.cache_gen;
                            let list = std::mem::take(&mut self.track_cache);
                            let heading = match kind.as_str() {
                                "recent_played" => "Recently Played",
                                "most_played" => "Most Played",
                                "recent_added" => "Recently Added",
                                "favorites" => "Favorites",
                                "never_played" => "Never Played",
                                "discovery" => "Random Discovery",
                                "lossless" => "Lossless",
                                "hires" => "Hi-Res Audio",
                                _ => "Smart List",
                            };
                            self.show_track_table(ui, ctx, heading, &format!("{} tracks", list.len()), &list, None);
                            if self.cache_gen == prev_gen {
                                self.track_cache = list;
                            }
                        }
                        Page::Playlist(pid) => {
                            let prev_gen = self.cache_gen;
                            let list = std::mem::take(&mut self.track_cache);
                            let name = self
                                .playlists_cache
                                .iter()
                                .find(|p| p.id == pid)
                                .map(|p| p.name.clone())
                                .unwrap_or_else(|| "Playlist".into());
                            self.show_track_table(ui, ctx, &name, &format!("{} tracks", list.len()), &list, Some(pid));
                            if self.cache_gen == prev_gen {
                                self.track_cache = list;
                            }
                        }
                        Page::Search => {
                            let prev_gen = self.cache_gen;
                            let list = std::mem::take(&mut self.track_cache);
                            let sub = format!("Results for '{}'", self.global_search.trim());
                            self.show_track_table(ui, ctx, "Search", &sub, &list, None);
                            if self.cache_gen == prev_gen {
                                self.track_cache = list;
                            }
                        }
                        Page::Stream { service } => self.show_stream_page(ui, &service),
                        Page::NowPlaying => self.show_now_playing(ui),
                        Page::Settings(tab) => self.show_settings(ui, tab),
                        Page::About => self.show_about(ui),
                    }
                });
            });

        let mut lyr_embed_resume: Option<(i64, f64, bool)> = None;
        if let Some((saved_lyr, provider)) = self.lyrics_search.show(
            ctx,
            &self.settings.lyrics_batch_mode,
            &mut self.shaped_text,
            |tr| {
                let is_cur = self
                    .player
                    .current
                    .as_ref()
                    .is_some_and(|c| c.id == tr.id || c.path.eq_ignore_ascii_case(&tr.path));
                if is_cur {
                    let pos = self.player.engine.position();
                    let was_playing = self.player.engine.state == PlaybackState::Playing;
                    lyr_embed_resume = Some((tr.id, pos, was_playing));
                    self.player.engine.release_file_handles();
                } else {
                    self.player.engine.release_preloaded_next();
                }
            },
        ) {
            self.current_lyrics = Lyrics::from_text(&saved_lyr, &provider);
            self.toast(&format!("Lyrics saved ({provider})"));
        }
        if let Some((tid, pos, was_playing)) = lyr_embed_resume {
            self.player.reload_current_at(tid, pos, was_playing, &self.settings);
        }
        self.tag_editor.show(
            ctx,
            &self.lib,
            &self.settings.folder_art_names,
            |targets| {
                let cur_hit = self.player.current.as_ref().and_then(|c| {
                    if targets
                        .iter()
                        .any(|t| t.id == c.id || t.path.eq_ignore_ascii_case(&c.path))
                    {
                        Some(c.id)
                    } else {
                        None
                    }
                });
                if let Some(tid) = cur_hit {
                    if self.tag_edit_resume.is_none() {
                        let pos = self.player.engine.position();
                        let was_playing = self.player.engine.state == PlaybackState::Playing;
                        self.tag_edit_resume = Some((tid, pos, was_playing));
                    }
                    self.player.engine.release_file_handles();
                } else {
                    self.player.engine.release_preloaded_next();
                }
            },
        );

        // Unified non-overlapping AMOLED notification stack (identical borders, wrapping & vertical spacing)
        let now = Instant::now();
        self.toasts.retain(|(_, until)| *until > now);
        let active_dl = self.downloader.active_count();
        if !self.toasts.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        if active_dl > 0 || !self.toasts.is_empty() {
            let max_toast_w = (ctx.screen_rect().width() - 48.0).clamp(240.0, 480.0);
            let active_toasts: Vec<String> = self.toasts.iter().map(|(m, _)| m.clone()).collect();
            egui::Area::new(egui::Id::new("beats_notifications"))
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-18.0, -108.0))
                .show(ctx, |ui| {
                    ui.with_layout(Layout::top_down(Align::Max), |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        let toast_font = egui::TextStyle::Small.resolve(ui.style());
                        let dl_font = egui::FontId::monospace(toast_font.size);
                        let pad_x = 14.0_f32;
                        let pad_y = 8.0_f32;
                        let gap = 8.0_f32;

                        for msg in active_toasts {
                            let is_offline = msg == OFFLINE_MSG;
                            let is_err = is_offline
                                || msg.starts_with("Download failed")
                                || msg.starts_with("Playback error")
                                || msg.starts_with("Sync failed")
                                || msg.contains("failed:");
                            let border_col = if is_err { ACCENT_RED } else { ACCENT_GREEN };
                            let icon_w = if is_offline { 16.0_f32 } else { 8.0_f32 };
                            let text_max_w = (max_toast_w - pad_x * 2.0 - icon_w - gap).max(120.0);
                            let galley = ui.painter().layout(msg, toast_font.clone(), ACCENT_WHITE, text_max_w);
                            let g_size = galley.size();
                            let pill_w = (pad_x * 2.0 + icon_w + gap + g_size.x).ceil();
                            let pill_h = (g_size.y.max(16.0) + pad_y * 2.0).ceil();
                            let (pill_rect, _) = ui.allocate_exact_size(vec2(pill_w, pill_h), Sense::hover());
                            ui.painter().rect(
                                pill_rect,
                                Rounding::same(14.0),
                                BG_BLACK,
                                Stroke::new(1.0_f32, border_col),
                            );
                            let cy = pill_rect.center().y;
                            let icon_left = pill_rect.left() + pad_x;
                            if is_offline {
                                let ic_rect = Rect::from_center_size(pos2(icon_left + 8.0, cy), vec2(16.0, 16.0));
                                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(ic_rect), |ui| {
                                    paint_offline_icon(ui, 16.0, ACCENT_RED);
                                });
                            } else {
                                ui.painter().circle_filled(pos2(icon_left + 4.0, cy), 3.8, border_col);
                            }
                            let text_pos = pos2(icon_left + icon_w + gap, cy - g_size.y * 0.5);
                            ui.painter().galley(text_pos, galley, ACCENT_WHITE);
                        }

                        if active_dl > 0 {
                            let label = match self.active_download_title {
                                Some(ref t) if active_dl > 1 => format!("{t}  (+{} queued)", active_dl - 1),
                                Some(ref t) => t.clone(),
                                None => format!("{active_dl} track(s) in queue"),
                            };
                            let dl_galley = ui.painter().layout_no_wrap(
                                "DOWNLOADING".to_string(),
                                dl_font,
                                ACCENT_GREEN,
                            );
                            let dl_size = dl_galley.size();
                            let dot_w = 8.0_f32;
                            let close_w = 16.0_f32;
                            let fixed_w = pad_x * 2.0 + dot_w + gap + dl_size.x + gap + gap + close_w;
                            let text_max_w = (max_toast_w - fixed_w).max(120.0);
                            let galley = ui.painter().layout(label, toast_font, ACCENT_WHITE, text_max_w);
                            let g_size = galley.size();
                            let pill_w = (fixed_w + g_size.x).ceil();
                            let pill_h = (g_size.y.max(18.0) + pad_y * 2.0).ceil();
                            let (pill_rect, _) = ui.allocate_exact_size(vec2(pill_w, pill_h), Sense::hover());
                            ui.painter().rect(
                                pill_rect,
                                Rounding::same(14.0),
                                BG_BLACK,
                                Stroke::new(1.0_f32, ACCENT_GREEN),
                            );
                            let cy = pill_rect.center().y;
                            let mut x = pill_rect.left() + pad_x;
                            ui.painter().circle_filled(pos2(x + 4.0, cy), 3.8, ACCENT_GREEN);
                            x += dot_w + gap;
                            ui.painter().galley(pos2(x, cy - dl_size.y * 0.5), dl_galley, ACCENT_GREEN);
                            x += dl_size.x + gap;
                            ui.painter().galley(pos2(x, cy - g_size.y * 0.5), galley, ACCENT_WHITE);
                            x += g_size.x + gap;
                            let close_rect = Rect::from_center_size(pos2(x + close_w * 0.5, cy), vec2(close_w, close_w));
                            let mut cancel_clicked = false;
                            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(close_rect), |ui| {
                                if close_button(ui, close_w)
                                    .on_hover_text("Cancel downloads")
                                    .clicked()
                                {
                                    cancel_clicked = true;
                                }
                            });
                            if cancel_clicked {
                                self.downloader.cancel_all();
                                self.active_download_title = None;
                                self.toast("Cancelled downloads");
                            }
                        }
                    });
                });
        }
        if self.lyrics_no_anim_frames > 0 {
            self.lyrics_no_anim_frames -= 1;
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.player.save_session(&mut self.settings);
        self.player.engine.shutdown();
        cleanup_smtc_covers();
    }
}

