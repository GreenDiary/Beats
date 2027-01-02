//! Settings — Lyrics fetching and display tab.

use super::super::*;
use super::widgets::*;

impl BeatsApp {
    pub(super) fn show_settings_lyrics(&mut self, ui: &mut Ui, content_w: f32) -> bool {
        let mut changed = false;
        settings_card(ui, content_w, "DISPLAY & FETCHING", |ui| {
            changed |= setting_toggle_row(
                ui,
                "Auto-fetch lyrics online",
                Some("Automatically retrieve synced lyrics from LRCLIB · Unison."),
                &mut self.settings.online_lyrics,
            );
            settings_divider(ui);
            changed |= setting_slider_row(
                ui,
                "Font size",
                Some("Adjust the lyric text size in Now Playing."),
                &mut self.settings.lyrics_size,
                16.0..=38.0,
                |v| format!("{:.0} px", v),
            );
            settings_divider(ui);
            changed |= setting_slider_row(
                ui,
                "Sync offset",
                Some("Fine-tune lyric timing ahead or behind audio playback."),
                &mut self.settings.lyrics_offset,
                -5.0..=5.0,
                |v| format!("{:+.1} s", v),
            );
        });

        ui.add_space(12.0);

        settings_card(ui, content_w, "STORAGE & BATCH FETCH", |ui| {
            changed |= setting_pills_row(
                ui,
                "Save mode",
                Some("Choose where fetched lyrics are stored for offline use."),
                &mut self.settings.lyrics_batch_mode,
                &[
                    ("lrc", ".lrc Sidecar"),
                    ("embed", "Embed in File"),
                    ("cache", "Cache Only"),
                ],
            );

            settings_divider(ui);

            let row_w = ui.available_width();
            if let Some((done, total, found, ref cur)) = self.batch_progress {
                let status_line =
                    format!("Fetching {done}/{total} ({found} found) — {cur}");
                if row_w >= 480.0 {
                    let left_w = (row_w - 190.0).max(120.0);
                    ui.horizontal(|ui| {
                        ui.set_width(row_w);
                        setting_label_block(
                            ui,
                            left_w,
                            "Batch lyrics fetch in progress",
                            Some(&status_line),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if pill_button(ui, "Cancel Batch Fetch", false).clicked()
                            {
                                self.lyrics_batch.cancel();
                            }
                        });
                    });
                } else {
                    setting_label_block(
                        ui,
                        row_w,
                        "Batch lyrics fetch in progress",
                        Some(&status_line),
                    );
                    ui.add_space(6.0);
                    if pill_button(ui, "Cancel Batch Fetch", false).clicked() {
                        self.lyrics_batch.cancel();
                    }
                }
            } else if row_w >= 480.0 {
                let left_w = (row_w - 230.0).max(120.0);
                ui.horizontal(|ui| {
                    ui.set_width(row_w);
                    setting_label_block(
                        ui,
                        left_w,
                        "Fetch library lyrics",
                        Some("Download and save lyrics for all tracks in your library using the selected save mode."),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if pill_button(ui, "Fetch All Lyrics for Library", true)
                            .clicked()
                        {
                            let all = self.lib.all_tracks("artist");
                            if !all.is_empty() {
                                self.batch_progress =
                                    Some((0, all.len(), 0, "Starting…".into()));
                                self.was_scanner_paused = true;
                                self.scanner.set_paused(true);
                                self.scanner.cancel();
                            }
                            self.lyrics_batch.start(
                                all,
                                self.settings.lyrics_batch_mode.clone(),
                                true,
                            );
                        }
                    });
                });
            } else {
                setting_label_block(
                    ui,
                    row_w,
                    "Fetch library lyrics",
                    Some("Download and save lyrics for all tracks in your library using the selected save mode."),
                );
                ui.add_space(6.0);
                if pill_button(ui, "Fetch All Lyrics for Library", true).clicked() {
                    let all = self.lib.all_tracks("artist");
                    if !all.is_empty() {
                        self.batch_progress =
                            Some((0, all.len(), 0, "Starting…".into()));
                        self.was_scanner_paused = true;
                        self.scanner.set_paused(true);
                        self.scanner.cancel();
                    }
                    self.lyrics_batch.start(
                        all,
                        self.settings.lyrics_batch_mode.clone(),
                        true,
                    );
                }
            }
        });
        changed
    }
}
