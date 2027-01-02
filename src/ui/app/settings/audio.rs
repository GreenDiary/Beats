//! Settings — Audio output, WASAPI Exclusive, crossfade, and DSP tab.

use super::super::*;
use super::widgets::*;

impl BeatsApp {
    pub(super) fn show_settings_audio(&mut self, ui: &mut Ui, content_w: f32) -> bool {
        if self.last_dev_refresh.elapsed() >= Duration::from_secs(2) {
            self.output_devices = list_output_devices();
            self.last_dev_refresh = Instant::now();
        }
        let mut changed = false;
        let excl_on = self.settings.exclusive_mode || self.player.engine.is_exclusive_active();

        settings_card(ui, content_w, "OUTPUT & BIT-PERFECT", |ui| {
            let row_w = ui.available_width();
            let cur_dev = self
                .settings
                .output_device
                .clone()
                .unwrap_or_else(|| "System Default".into());
            let combo_w = (row_w * 0.48).clamp(180.0, 320.0);
            if row_w >= 480.0 {
                let left_w = (row_w - combo_w - 20.0).max(120.0);
                ui.horizontal(|ui| {
                    ui.set_width(row_w);
                    setting_label_block(
                        ui,
                        left_w,
                        "Output device",
                        Some("Select the playback endpoint for audio output."),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.allocate_ui_with_layout(
                            vec2(combo_w, 26.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                egui::ComboBox::from_id_salt("output_device_combo")
                                    .selected_text(cur_dev.clone())
                                    .width(combo_w)
                                    .show_ui(ui, |ui| {
                                        if chip_button(
                                            ui,
                                            "System Default",
                                            self.settings.output_device.is_none(),
                                        )
                                        .clicked()
                                        {
                                            self.settings.output_device = None;
                                            self.player.engine.set_device(None);
                                            changed = true;
                                        }
                                        for dev in &self.output_devices {
                                            let sel = self
                                                .settings
                                                .output_device
                                                .as_deref()
                                                == Some(dev.as_str());
                                            if chip_button(ui, dev, sel).clicked() {
                                                self.settings.output_device =
                                                    Some(dev.clone());
                                                self.player
                                                    .engine
                                                    .set_device(Some(dev.clone()));
                                                changed = true;
                                            }
                                        }
                                    });
                            },
                        );
                    });
                });
            } else {
                setting_label_block(
                    ui,
                    row_w,
                    "Output device",
                    Some("Select the playback endpoint for audio output."),
                );
                ui.add_space(6.0);
                egui::ComboBox::from_id_salt("output_device_combo")
                    .selected_text(cur_dev)
                    .width(row_w.min(340.0))
                    .show_ui(ui, |ui| {
                        if chip_button(
                            ui,
                            "System Default",
                            self.settings.output_device.is_none(),
                        )
                        .clicked()
                        {
                            self.settings.output_device = None;
                            self.player.engine.set_device(None);
                            changed = true;
                        }
                        for dev in &self.output_devices {
                            let sel = self.settings.output_device.as_deref()
                                == Some(dev.as_str());
                            if chip_button(ui, dev, sel).clicked() {
                                self.settings.output_device = Some(dev.clone());
                                self.player.engine.set_device(Some(dev.clone()));
                                changed = true;
                            }
                        }
                    });
            }

            settings_divider(ui);

            if setting_toggle_row(
                ui,
                "WASAPI Exclusive Mode (Bit-Perfect DAC Output)",
                Some("Bypasses the Windows mixer, DSP, EQ, and crossfade to send bit-perfect PCM at native sample rates to your DAC. Set volume to 100%; falls back to Shared Mode if unsupported."),
                &mut self.settings.exclusive_mode,
            ) {
                self.player.engine.set_exclusive_mode(self.settings.exclusive_mode);
                changed = true;
            }
        });

        ui.add_space(12.0);

        settings_card(ui, content_w, "PLAYBACK & LEVELING", |ui| {
            changed |= setting_toggle_row(
                ui,
                "Gapless playback",
                Some("Eliminate silence gaps between consecutive tracks."),
                &mut self.settings.gapless,
            );

            settings_divider(ui);

            ui.add_enabled_ui(!excl_on, |ui| {
                changed |= setting_slider_row(
                    ui,
                    "Crossfade",
                    Some("Smoothly blend the end of one track into the next."),
                    &mut self.settings.crossfade,
                    0.0..=12.0,
                    |v| format!("{:.1} s", v),
                );

                settings_divider(ui);

                changed |= setting_pills_row(
                    ui,
                    "Loudness leveling",
                    Some("Normalize perceived volume across tracks or albums."),
                    &mut self.settings.leveling,
                    &[
                        ("off", "Off"),
                        ("rg_track", "RG Track"),
                        ("rg_album", "RG Album"),
                        ("smart", "Smart LUFS"),
                    ],
                );
            });
        });

        ui.add_space(12.0);

        settings_card(ui, content_w, "DSP & CHANNELS", |ui| {
            ui.add_enabled_ui(!excl_on, |ui| {
                changed |= setting_toggle_row(
                    ui,
                    "Soft limiter",
                    Some("Prevent digital clipping on loud masters or EQ boosts."),
                    &mut self.settings.limiter,
                );
                settings_divider(ui);
                changed |= setting_toggle_row(
                    ui,
                    "Downmix to Mono",
                    Some("Combine left and right channels into a single mono signal."),
                    &mut self.settings.mono,
                );
                settings_divider(ui);
                changed |= setting_toggle_row(
                    ui,
                    "Swap L / R channels",
                    Some("Reverse left and right stereo audio channels."),
                    &mut self.settings.swap_channels,
                );
                settings_divider(ui);
                changed |= setting_slider_row(
                    ui,
                    "Stereo width",
                    Some("Expand or narrow the perceived stereo soundstage."),
                    &mut self.settings.stereo_width,
                    0.0..=2.0,
                    |v| format!("{:.0}%", v * 100.0),
                );
                settings_divider(ui);
                changed |= setting_slider_row(
                    ui,
                    "Balance",
                    Some("Shift output level toward the left or right channel."),
                    &mut self.settings.balance,
                    -1.0..=1.0,
                    |v| format!("{:+.2}", v),
                );
            });
        });
        changed
    }
}
