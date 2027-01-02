//! Settings/library JSON backup export/import and diagnostics report export.

use super::super::*;

impl BeatsApp {
    pub(super) fn export_backup(&mut self) {
        let Some(dest) = rfd::FileDialog::new()
            .set_file_name("beats_backup.json")
            .add_filter("JSON backup", &["json"])
            .save_file()
        else {
            return;
        };

        let mut settings_snapshot = self.settings.clone();
        settings_snapshot.session = None;
        let favorite_paths: Vec<String> = self
            .lib
            .smart_tracks("favorites")
            .into_iter()
            .map(|t| t.path)
            .collect();
        let playlists: Vec<crate::config::BackupPlaylist> = self
            .lib
            .list_playlists()
            .into_iter()
            .map(|pl| {
                let track_paths = self
                    .lib
                    .playlist_tracks(pl.id)
                    .into_iter()
                    .map(|t| t.path)
                    .collect();
                crate::config::BackupPlaylist {
                    name: pl.name,
                    track_paths,
                }
            })
            .collect();
        let exported_at_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let payload = crate::config::BeatsBackupPayload {
            schema_version: crate::config::BACKUP_SCHEMA_VERSION,
            app_version: APP_VERSION.to_string(),
            platform: "windows".to_string(),
            exported_at_unix,
            settings: settings_snapshot,
            favorite_paths,
            playlists,
        };

        match crate::config::serialize_backup(&payload)
            .and_then(|json| std::fs::write(&dest, json).map_err(|e| format!("Write failed: {e}")))
        {
            Ok(()) => {
                let name = dest
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("beats_backup.json");
                self.toast(format!("Backup exported to {name}"));
            }
            Err(e) => self.toast(format!("Backup export failed: {e}")),
        }
    }

    pub(super) fn import_backup(&mut self) {
        let Some(src) = rfd::FileDialog::new()
            .add_filter("JSON backup", &["json"])
            .pick_file()
        else {
            return;
        };

        let raw = match std::fs::read_to_string(&src) {
            Ok(s) => s,
            Err(e) => {
                self.toast(format!("Could not read backup: {e}"));
                return;
            }
        };
        let payload = match crate::config::parse_backup(&raw) {
            Ok(p) => p,
            Err(e) => {
                self.toast(e);
                return;
            }
        };

        let prev_session = self.settings.session.clone();
        self.settings = payload.settings;
        self.settings.volume = self.settings.volume.clamp(0.0, 1.0);
        self.settings.crossfade = self.settings.crossfade.clamp(0.0, 12.0);
        self.settings.session = prev_session;
        self.settings.first_run = false;
        self.settings.save();
        self.player.sync_settings(&self.settings);

        let mut fav_restored = 0usize;
        for path in &payload.favorite_paths {
            if let Some(track) = self.lib.get_track_by_path(path) {
                self.lib.set_favorite(track.id, true);
                fav_restored += 1;
            }
        }

        let existing_playlists = self.lib.list_playlists();
        let mut pl_restored = 0usize;
        for bp in &payload.playlists {
            let trimmed = bp.name.trim();
            if trimmed.is_empty() {
                continue;
            }
            let track_ids: Vec<i64> = bp
                .track_paths
                .iter()
                .filter_map(|p| self.lib.get_track_by_path(p).map(|t| t.id))
                .collect();
            let pid = if let Some(ex) = existing_playlists
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(trimmed))
            {
                Some(ex.id)
            } else {
                self.lib.create_playlist(trimmed, None, None, None).ok()
            };
            if let Some(id) = pid {
                if !track_ids.is_empty() {
                    let _ = self.lib.add_to_playlist(id, &track_ids);
                }
                pl_restored += 1;
            }
        }

        self.refresh_caches();
        self.toast(format!(
            "Backup imported ({fav_restored} favorites, {pl_restored} playlists)"
        ));
    }

    pub(super) fn export_diagnostics(&mut self) {
        let Some(dest) = rfd::FileDialog::new()
            .set_file_name("beats_diagnostics.txt")
            .add_filter("Text files", &["txt"])
            .save_file()
        else {
            return;
        };

        let stats = self.lib.stats();
        let folders = self.lib.list_folders();
        let playlists = self.lib.list_playlists();
        let out_dev = self
            .settings
            .output_device
            .as_deref()
            .unwrap_or("System Default");
        let ffmpeg_state = if self.cached_ffmpeg.is_some() {
            "available"
        } else {
            "not found"
        };
        let ytdlp_state = if self.cached_ytdlp.is_some() {
            "available"
        } else {
            "not found"
        };

        let report = format!(
            "=== {APP_NAME} Diagnostics ===
             Version: v{APP_VERSION}
             Platform: {} ({})
             Data Dir: {}
             
             --- Library ---
             Tracks: {} (Lossless: {})
             Albums: {} | Artists: {}
             Total Plays: {}
             Watched Folders: {} | Playlists: {}
             
             --- Audio & DSP ---
             Output Device: {}
             Exclusive Mode: {} | Buffer: {} ms
             Gapless: {} | Crossfade: {:.1} s
             Leveling: {} | Mono: {} | Limiter: {}
             EQ Enabled: {} (Preset: {})
             
             --- External Tools ---
             FFmpeg: {}
             yt-dlp: {}
",
            std::env::consts::OS,
            std::env::consts::ARCH,
            crate::config::data_dir().display(),
            stats.total_tracks,
            stats.lossless_count,
            stats.total_albums,
            stats.total_artists,
            stats.total_plays,
            folders.len(),
            playlists.len(),
            out_dev,
            self.settings.exclusive_mode,
            self.settings.buffer_ms,
            self.settings.gapless,
            self.settings.crossfade,
            self.settings.leveling,
            self.settings.mono,
            self.settings.limiter,
            self.settings.eq_enabled,
            self.settings.eq_preset,
            ffmpeg_state,
            ytdlp_state,
        );

        match std::fs::write(&dest, report) {
            Ok(()) => {
                let name = dest
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("beats_diagnostics.txt");
                self.toast(format!("Diagnostics exported to {name}"));
            }
            Err(e) => self.toast(format!("Diagnostics export failed: {e}")),
        }
    }
}
