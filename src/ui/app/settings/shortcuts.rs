//! Settings — Keyboard shortcuts reference tab.

use super::super::*;
use super::widgets::*;

impl BeatsApp {
    pub(super) fn show_settings_shortcuts(&mut self, ui: &mut Ui, content_w: f32) {
        settings_card(ui, content_w, "PLAYBACK CONTROLS", |ui| {
            let playback = [
                ("Space", "Play / Pause"),
                ("Ctrl + ← / →", "Previous / Next track"),
                ("← / →  (Shift)", "Seek ±5s (±30s)"),
                ("Ctrl + Up / Down", "Volume up / down"),
                ("M", "Mute / Unmute"),
                ("Ctrl + S / R", "Toggle Shuffle / Cycle Repeat"),
            ];
            for (idx, (k, desc)) in playback.iter().enumerate() {
                if idx > 0 {
                    settings_divider(ui);
                }
                shortcut_row(ui, k, desc);
            }
        });

        ui.add_space(12.0);

        settings_card(ui, content_w, "NAVIGATION & VIEWS", |ui| {
            let nav = [
                ("Ctrl + K", "Global Search"),
                ("Ctrl + Q", "Toggle Queue drawer"),
                ("Ctrl + L", "Toggle Lyrics in Now Playing"),
                ("Ctrl + D", "Toggle Favorite"),
                ("Ctrl + E", "Open Tag Editor for current track"),
                ("F11", "Immersive Fullscreen Now Playing"),
                ("Ctrl + ,", "Open Settings"),
            ];
            for (idx, (k, desc)) in nav.iter().enumerate() {
                if idx > 0 {
                    settings_divider(ui);
                }
                shortcut_row(ui, k, desc);
            }
        });
    }
}
