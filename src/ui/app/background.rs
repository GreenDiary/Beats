//! Background worker polling, stream item upserting, and global keyboard shortcuts.

use super::*;

impl BeatsApp {
    pub(super) fn poll_background(&mut self, ctx: &Context) {
        for msg in self.player.tick(&self.settings) {
            self.toast(msg);
        }
        if self.player.engine.take_exclusive_fallback() && self.settings.exclusive_mode {
            self.settings.exclusive_mode = false;
            self.settings_dirty_at = Some(Instant::now());
        }
        self.ensure_lyrics_loaded();
        self.art.poll(ctx);

        let suppress_fs = self.downloader.active_count() > 0
            || self
                .suppress_fs_scan_until
                .map(|until| Instant::now() < until)
                .unwrap_or(false);
        if suppress_fs {
            let _ = self.scanner.take_fs_dirty();
        } else if self.scanner.take_fs_dirty() && self.last_fs_scan.elapsed() > Duration::from_secs(3) {
            self.last_fs_scan = Instant::now();
            self.scanner.scan_all();
        }
        for ev in self.scanner.poll_events() {
            match ev {
                ScanEvent::Started => self.scan_status = Some("Scanning library…".into()),
                ScanEvent::Progress { done, total } => {
                    self.scan_status = Some(format!("Scanning {done}/{total}…"));
                }
                ScanEvent::Finished { added, updated } => {
                    self.scan_status = None;
                    if added > 0 || updated > 0 {
                        self.toast(format!("Library updated (+{added} new, {updated} updated)"));
                        self.refresh_caches();
                    }
                }
            }
        }

        for ev in self.downloader.poll() {
            match ev {
                DownloadEvent::Started(title) => {
                    self.active_download_title = Some(title);
                }
                DownloadEvent::Completed {
                    title,
                    stream_path,
                    local_path,
                    tags_incomplete,
                    no_cover_art,
                    ..
                } => {
                    self.settings.downloaded.insert(stream_path, local_path);
                    self.settings.save();
                    self.refresh_caches();
                    self.suppress_fs_scan_until = Some(Instant::now() + Duration::from_secs(6));
                    let _ = self.scanner.take_fs_dirty();
                    if self.downloader.active_count() == 0 {
                        self.active_download_title = None;
                    }
                    if tags_incomplete {
                        self.toast(format!("Downloaded (tags incomplete) · {title}"));
                    } else if no_cover_art {
                        self.toast(format!("Downloaded (no cover art) · {title}"));
                    } else {
                        self.toast(format!("Downloaded · {title}"));
                    }
                }
                DownloadEvent::Updated(_, DownloadStatus::Failed(err)) => {
                    if self.downloader.active_count() == 0 {
                        self.active_download_title = None;
                    }
                    self.toast(format!("Download failed · {err}"));
                }
                _ => {}
            }
        }

        for ev in self.lyrics_batch.poll() {
            match ev {
                BatchLyricsEvent::Progress {
                    done,
                    total,
                    found,
                    current,
                } => {
                    self.batch_progress = Some((done, total, found, current));
                }
                BatchLyricsEvent::Finished {
                    found,
                    total,
                    skipped,
                    cancelled,
                } => {
                    self.batch_progress = None;
                    let note = if cancelled {
                        format!("Lyrics fetch cancelled ({found} saved)")
                    } else {
                        format!("Fetched lyrics: {found} saved, {skipped} already present / {total}")
                    };
                    self.toast(note);
                }
            }
        }

        while let Ok(res) = self.bg_rx.try_recv() {
            match res {
                BgResult::LyricsLoaded(tid, lyr, net_failed) => {
                    if self.lyrics_track_id == Some(tid) {
                        self.current_lyrics = lyr;
                        self.lyrics_loading = false;
                        self.lyrics_network_failed = net_failed;
                        self.lyrics_retry_after = if net_failed {
                            Some(Instant::now() + Duration::from_secs(20))
                        } else {
                            None
                        };
                    }
                }
                BgResult::StreamSearch(r) => {
                    self.stream_busy = false;
                    match r {
                        Ok(items) => {
                            self.stream_collection = None;
                            self.stream_results = items;
                        }
                        Err(e) => self.toast(e),
                    }
                }
                BgResult::StreamImport(r) => {
                    self.stream_busy = false;
                    match r {
                        Ok(col) => {
                            self.stream_results = col.tracks.clone();
                            self.stream_collection = Some(col);
                        }
                        Err(e) => self.toast(e),
                    }
                }
                BgResult::PlaylistSynced(pid, r) => match r {
                    Ok(col) => {
                        let ids = self.upsert_stream_items(&col.tracks);
                        self.lib.replace_playlist_items(pid, &ids);
                        if self.settings.playlist_autodownload {
                            let tracks = self.lib.playlist_tracks(pid);
                            self.downloader.enqueue_many(&tracks, &self.settings);
                        }
                        self.refresh_caches();
                        self.toast(format!("Synced '{}' ({} tracks)", col.name, ids.len()));
                    }
                    Err(e) => self.toast(format!("Sync failed: {e}")),
                },
                BgResult::YtDlpInstall(r) => {
                    self.ytdlp_downloading = false;
                    self.cached_ytdlp = ytdlp_path();
                    match r {
                        Ok(path) => self.toast(format!("Installed yt-dlp at {path}")),
                        Err(e) => self.toast(format!("yt-dlp download failed: {e}")),
                    }
                }
                BgResult::FfmpegInstall(r) => {
                    self.ffmpeg_downloading = false;
                    self.cached_ffmpeg = ffmpeg_path();
                    match r {
                        Ok(path) => self.toast(format!("Installed FFmpeg at {path}")),
                        Err(e) => self.toast(format!("FFmpeg download failed: {e}")),
                    }
                }
                BgResult::DenoInstall(r) => {
                    self.deno_downloading = false;
                    self.cached_js_runtime = js_runtime_path();
                    match r {
                        Ok(path) => self.toast(format!("Installed Deno JS runtime at {path}")),
                        Err(e) => self.toast(format!("Deno download failed: {e}")),
                    }
                }
            }
        }

        for pev in self.platform.poll() {
            match pev {
                PlatformEvent::PlayPause => self.player.toggle(&self.settings),
                PlatformEvent::Play => {
                    if self.player.engine.state != PlaybackState::Playing {
                        self.player.toggle(&self.settings);
                    }
                }
                PlatformEvent::Pause => {
                    if self.player.engine.state == PlaybackState::Playing {
                        self.player.engine.pause();
                    }
                }
                PlatformEvent::Next => self.player.next(&self.settings),
                PlatformEvent::Prev => self.player.prev(&self.settings),
                PlatformEvent::Stop => self.player.engine.stop(),
                PlatformEvent::SeekTo(secs) => {
                    if secs.is_finite() {
                        let dur = self
                            .player
                            .current
                            .as_ref()
                            .map(|t| if t.duration > 0.1 { t.duration } else { self.player.engine.format.duration })
                            .unwrap_or(self.player.engine.format.duration);
                        let target = if dur.is_finite() && dur > 0.1 { secs.clamp(0.0, dur) } else { secs.max(0.0) };
                        self.player.engine.seek(target);
                    }
                }
                PlatformEvent::SeekBy(delta) => {
                    if delta.is_finite() {
                        let dur = self
                            .player
                            .current
                            .as_ref()
                            .map(|t| if t.duration > 0.1 { t.duration } else { self.player.engine.format.duration })
                            .unwrap_or(self.player.engine.format.duration);
                        let cur = self.player.engine.position();
                        let next = (cur + delta).max(0.0);
                        let target = if dur.is_finite() && dur > 0.1 { next.clamp(0.0, dur) } else { next };
                        self.player.engine.seek(target);
                    }
                }
                PlatformEvent::SetVolume(vol) => {
                    if !vol.is_finite() {
                        continue;
                    }
                    self.settings.volume = vol.clamp(0.0, 1.0);
                    if self.settings.volume > 0.0 && self.settings.muted {
                        self.settings.muted = false;
                    }
                    self.player.engine.set_muted(self.settings.muted);
                    self.player.set_user_volume(self.settings.volume);
                    self.settings_dirty_at = Some(Instant::now());
                }
                PlatformEvent::ShowWindow => {
                    restore_and_focus_window();
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                PlatformEvent::Quit => {
                    self.player.save_session(&mut self.settings);
                    self.player.engine.shutdown();
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    std::process::exit(0);
                }
            }
        }
    }

    pub(super) fn upsert_stream_items(&self, items: &[StreamItem]) -> Vec<i64> {
        let mut ids = Vec::new();
        for item in items {
            let key = format!("{}://{}", item.source, item.id);
            if let Some(local_path) = self.settings.downloaded.get(&key) {
                if let Some(t) = self.lib.get_track_by_path(local_path) {
                    ids.push(t.id);
                    continue;
                }
            }
            let t = Track {
                path: key,
                source: item.source.clone(),
                url: item.url.clone(),
                thumb: item.thumb.clone(),
                title: item.title.clone(),
                artist: item.artist.clone(),
                album: item.album.clone(),
                duration: item.duration,
                codec: item.source.to_ascii_uppercase(),
                ..Default::default()
            };
            if let Ok(id) = self.lib.upsert_track(&t) {
                ids.push(id);
            }
        }
        ids
    }

    pub(super) fn handle_shortcuts(&mut self, ctx: &Context) {
        let modal_open = self.tag_editor.open || self.lyrics_search.open;
        let typing = ctx.wants_keyboard_input();
        let mut actions = Vec::new();
        ctx.input(|i| {
            if i.key_pressed(Key::Escape) { actions.push("esc"); }
            if modal_open {
                return;
            }
            let ctrl = i.modifiers.ctrl;
            let shift = i.modifiers.shift;
            if ctrl && i.key_pressed(Key::K) { actions.push("search"); }
            if ctrl && i.key_pressed(Key::Q) { actions.push("queue"); }
            if ctrl && i.key_pressed(Key::L) { actions.push("lyrics"); }
            if ctrl && i.key_pressed(Key::Comma) { actions.push("settings"); }
            if ctrl && i.key_pressed(Key::D) { actions.push("fav"); }
            if ctrl && i.key_pressed(Key::E) { actions.push("tags"); }
            if ctrl && i.key_pressed(Key::S) { actions.push("shuffle"); }
            if ctrl && i.key_pressed(Key::R) { actions.push("repeat"); }
            if i.key_pressed(Key::F11) { actions.push("f11"); }
            if ctrl && i.key_pressed(Key::ArrowRight) { actions.push("next"); }
            if ctrl && i.key_pressed(Key::ArrowLeft) { actions.push("prev"); }
            if ctrl && i.key_pressed(Key::ArrowUp) { actions.push("vol_up"); }
            if ctrl && i.key_pressed(Key::ArrowDown) { actions.push("vol_down"); }
            if !typing && !ctrl {
                if i.key_pressed(Key::Space) { actions.push("toggle"); }
                if i.key_pressed(Key::M) { actions.push("mute"); }
                if i.key_pressed(Key::ArrowRight) {
                    actions.push(if shift { "seek_p30" } else { "seek_p5" });
                }
                if i.key_pressed(Key::ArrowLeft) {
                    actions.push(if shift { "seek_m30" } else { "seek_m5" });
                }
            }
        });

        for a in actions {
            match a {
                "toggle" => self.player.toggle(&self.settings),
                "next" => self.player.next(&self.settings),
                "prev" => self.player.prev(&self.settings),
                "seek_p5" => self.player.seek_rel(5.0),
                "seek_m5" => self.player.seek_rel(-5.0),
                "seek_p30" => self.player.seek_rel(30.0),
                "seek_m30" => self.player.seek_rel(-30.0),
                "vol_up" => {
                    self.settings.volume = (self.settings.volume + 0.05).min(1.0);
                    if self.settings.muted && self.settings.volume > 0.0 {
                        self.settings.muted = false;
                        self.player.engine.set_muted(false);
                    }
                    self.player.set_user_volume(self.settings.volume);
                    self.settings.save();
                }
                "vol_down" => {
                    self.settings.volume = (self.settings.volume - 0.05).max(0.0);
                    self.player.set_user_volume(self.settings.volume);
                    self.settings.save();
                }
                "mute" => {
                    self.settings.muted = !self.settings.muted;
                    self.player.engine.set_muted(self.settings.muted);
                    self.settings.save();
                }
                "shuffle" => self.player.toggle_shuffle(&mut self.settings),
                "repeat" => self.player.cycle_repeat(&mut self.settings),
                "fav" => {
                    if let Some(fav) = self.player.toggle_favorite(None) {
                        self.queue_cache_ids.clear();
                        self.refresh_page_data();
                        self.toast(if fav { "Added to Favorites" } else { "Removed from Favorites" });
                    }
                }
                "queue" => self.show_queue = !self.show_queue,
                "lyrics" => {
                    self.settings.np_lyrics = !self.settings.np_lyrics;
                    self.settings.save();
                }
                "settings" => self.navigate(Page::Settings(SettingsTab::Audio)),
                "search" => {
                    self.navigate(Page::Search);
                    self.focus_search = true;
                }
                "tags" => {
                    if let Some(tid) = self.selected_track {
                        if let Some(tr) = self.track_cache.iter().find(|t| t.id == tid).cloned() {
                            self.open_tag_editor(vec![tr], ctx);
                        } else if let Some(cur) = self.player.current.clone() {
                            self.open_tag_editor(vec![cur], ctx);
                        }
                    } else if let Some(cur) = self.player.current.clone() {
                        self.open_tag_editor(vec![cur], ctx);
                    }
                }
                "f11" => {
                    let t = !self.fullscreen_np;
                    self.request_fullscreen(ctx, t, t);
                }
                "esc" => {
                    if self.tag_editor.open {
                        self.tag_editor.request_close();
                    } else if self.lyrics_search.open {
                        self.lyrics_search.open = false;
                        self.shaped_text.clear();
                    } else if self.queue_drag_from.is_some() {
                        self.queue_drag_from = None;
                        self.queue_drag_origin = None;
                        self.queue_drag_active = false;
                    } else if self.rename_playlist_id.is_some() {
                        self.rename_playlist_id = None;
                        self.rename_playlist_buf.clear();
                        self.rename_playlist_focus = false;
                    } else if self.window_fullscreen || self.fullscreen_np {
                        self.request_fullscreen(ctx, false, false);
                    } else if self.selected_track.is_some() {
                        self.selected_track = None;
                    }
                }
                _ => {}
            }
        }
    }

}
