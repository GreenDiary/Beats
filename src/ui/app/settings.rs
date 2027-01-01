//! Settings tabs (Audio, Equalizer, Library, Lyrics, Streaming, Shortcuts) and About view.

use super::*;

fn settings_card(
    ui: &mut Ui,
    width: f32,
    title: &str,
    badge: Option<(&str, Color32)>,
    body: impl FnOnce(&mut Ui),
) {
    let inner_w = (width - 4.0).max(200.0);
    egui::Frame::none()
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .rounding(Rounding::ZERO)
        .inner_margin(egui::Margin::symmetric(2.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(inner_w);
            ui.horizontal(|ui| {
                ui.set_width(inner_w);
                ui.label(
                    RichText::new(title)
                        .monospace()
                        .small()
                        .strong()
                        .color(TEXT_SECONDARY),
                );
                if let Some((b_text, b_col)) = badge {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        status_badge(ui, b_text, b_col);
                    });
                }
            });
            ui.add_space(6.0);
            let (hdr_rule, _) = ui.allocate_exact_size(vec2(inner_w, 1.0), Sense::hover());
            ui.painter().rect_filled(
                hdr_rule,
                Rounding::ZERO,
                Color32::from_rgba_unmultiplied(255, 255, 255, 26),
            );
            ui.add_space(10.0);
            body(ui);
        });
}

fn settings_divider(ui: &mut Ui) {
    ui.add_space(8.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(
        rect,
        Rounding::ZERO,
        Color32::from_rgba_unmultiplied(255, 255, 255, 18),
    );
    ui.add_space(8.0);
}

fn status_badge(ui: &mut Ui, text: &str, color: Color32) {
    let bg = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 26);
    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        egui::FontId::monospace(10.5),
        color,
    );
    let desired = galley.size() + vec2(18.0, 6.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(rect.height() * 0.5), bg);
    let text_pos = pos2(
        rect.center().x - galley.size().x * 0.5,
        rect.center().y - galley.size().y * 0.5,
    );
    ui.painter().galley(text_pos, galley, color);
}

fn setting_label_block(ui: &mut Ui, width: f32, title: &str, subtitle: Option<&str>) {
    ui.vertical(|ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add(egui::Label::new(RichText::new(title).color(TEXT_PRIMARY)).wrap());
        if let Some(sub) = subtitle {
            ui.add(egui::Label::new(RichText::new(sub).small().color(TEXT_MUTED)).wrap());
        }
    });
}

fn setting_toggle_row(ui: &mut Ui, title: &str, subtitle: Option<&str>, val: &mut bool) -> bool {
    let row_w = ui.available_width();
    let left_w = (row_w - 58.0).max(120.0);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.set_width(row_w);
        setting_label_block(ui, left_w, title, subtitle);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed = beats_toggle(ui, val).changed();
        });
    });
    changed
}

fn setting_slider_row(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    val: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    format_readout: impl FnOnce(f32) -> String,
) -> bool {
    let readout = format_readout(*val);
    let row_w = ui.available_width();
    let mut changed = false;
    if row_w >= 480.0 {
        let ctrl_w = 282.0;
        let left_w = (row_w - ctrl_w - 16.0).max(120.0);
        ui.horizontal(|ui| {
            ui.set_width(row_w);
            setting_label_block(ui, left_w, title, subtitle);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_sized(
                    vec2(64.0, 20.0),
                    egui::Label::new(
                        RichText::new(&readout)
                            .monospace()
                            .small()
                            .color(TEXT_SECONDARY),
                    ),
                );
                ui.add_space(6.0);
                changed = beats_slider(ui, val, range, 200.0).changed();
            });
        });
    } else {
        setting_label_block(ui, row_w, title, subtitle);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let sw = (row_w - 72.0).max(120.0);
            changed = beats_slider(ui, val, range, sw).changed();
            ui.label(
                RichText::new(readout)
                    .monospace()
                    .small()
                    .color(TEXT_SECONDARY),
            );
        });
    }
    changed
}

fn setting_pills_row(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    current: &mut String,
    options: &[(&str, &str)],
) -> bool {
    let row_w = ui.available_width();
    let mut changed = false;
    let min_split = if options.len() >= 5 { 660.0 } else { 580.0 };
    let pills_reserve = if options.len() >= 5 { 380.0 } else { 320.0 };
    if row_w >= min_split {
        let left_w = (row_w - pills_reserve - 16.0).clamp(150.0, 320.0);
        ui.horizontal(|ui| {
            ui.set_width(row_w);
            setting_label_block(ui, left_w, title, subtitle);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for &(k, lbl) in options.iter().rev() {
                    if chip_button(ui, lbl, current.as_str() == k).clicked() {
                        *current = k.into();
                        changed = true;
                    }
                }
            });
        });
    } else {
        setting_label_block(ui, row_w, title, subtitle);
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for &(k, lbl) in options {
                if chip_button(ui, lbl, current.as_str() == k).clicked() {
                    *current = k.into();
                    changed = true;
                }
            }
        });
    }
    changed
}

fn setting_input_row(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    hint: &str,
    password: bool,
) -> bool {
    let row_w = ui.available_width();
    let mut changed = false;
    let draw_pill_input = |ui: &mut Ui, val: &mut String, w: f32| -> bool {
        let mut c = false;
        egui::Frame::none()
            .fill(SURFACE_PILL)
            .stroke(Stroke::NONE)
            .rounding(Rounding::same(999.0))
            .inner_margin(egui::Margin::symmetric(14.0, 6.0))
            .show(ui, |ui| {
                let edit = egui::TextEdit::singleline(val)
                    .frame(false)
                    .password(password)
                    .desired_width((w - 28.0).max(120.0))
                    .hint_text(RichText::new(hint).color(TEXT_MUTED));
                c = ui.add(edit).changed();
            });
        c
    };
    if row_w >= 460.0 {
        let input_w = (row_w * 0.56).clamp(220.0, 360.0);
        let left_w = (row_w - input_w - 16.0).max(100.0);
        ui.horizontal(|ui| {
            ui.set_width(row_w);
            ui.vertical(|ui| {
                ui.set_width(left_w);
                ui.label(RichText::new(label).color(TEXT_PRIMARY));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.allocate_ui_with_layout(
                    vec2(input_w, 28.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        changed = draw_pill_input(ui, value, input_w);
                    },
                );
            });
        });
    } else {
        ui.label(RichText::new(label).color(TEXT_PRIMARY));
        ui.add_space(4.0);
        changed = draw_pill_input(ui, value, row_w);
    }
    changed
}

fn shortcut_row(ui: &mut Ui, keys: &str, desc: &str) {
    let row_w = ui.available_width();
    let left_w = (row_w - 156.0).max(120.0);
    ui.horizontal(|ui| {
        ui.set_width(row_w);
        ui.vertical(|ui| {
            ui.set_width(left_w);
            ui.add(egui::Label::new(RichText::new(desc).color(TEXT_PRIMARY)).wrap());
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            egui::Frame::none()
                .fill(SURFACE_PILL)
                .stroke(Stroke::NONE)
                .rounding(Rounding::same(999.0))
                .inner_margin(egui::Margin::symmetric(12.0, 4.0))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(keys)
                            .monospace()
                            .small()
                            .strong()
                            .color(ACCENT_WHITE),
                    );
                });
        });
    });
}

impl BeatsApp {
    pub(super) fn show_settings(&mut self, ui: &mut Ui, tab: SettingsTab) {
        paint_nothing_text(ui, "Settings", 18.0, ACCENT_WHITE);
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            for (t, lbl) in [
                (SettingsTab::Audio, "Audio"),
                (SettingsTab::Eq, "Equalizer"),
                (SettingsTab::Library, "Library"),
                (SettingsTab::Lyrics, "Lyrics"),
                (SettingsTab::Streaming, "Streaming"),
                (SettingsTab::Shortcuts, "Shortcuts"),
            ] {
                if pill_button(ui, lbl, tab == t).clicked() {
                    self.page = Page::Settings(t);
                }
            }
        });
        ui.add_space(14.0);

        let mut changed = false;
        let full_w = (ui.available_width() - 12.0).max(200.0);
        let content_w = full_w.min(860.0);
        let eq_w = full_w.min(960.0);

        ScrollArea::vertical()
            .id_salt("settings_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_min_width(full_w);
                match tab {
                    SettingsTab::Audio => {
                        let excl_on = self.player.engine.is_exclusive_active();
                        let badge = if excl_on {
                            ("WASAPI EXCLUSIVE · BIT-PERFECT", ACCENT_GREEN)
                        } else {
                            ("WASAPI SHARED", TEXT_SECONDARY)
                        };

                        settings_card(ui, content_w, "OUTPUT & BIT-PERFECT", Some(badge), |ui| {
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
                                self.player
                                    .engine
                                    .set_exclusive_mode(self.settings.exclusive_mode);
                                changed = true;
                            }
                        });

                        ui.add_space(12.0);

                        settings_card(ui, content_w, "PLAYBACK & LEVELING", None, |ui| {
                            changed |= setting_toggle_row(
                                ui,
                                "Gapless playback",
                                Some("Eliminate silence gaps between consecutive tracks."),
                                &mut self.settings.gapless,
                            );

                            if excl_on {
                                ui.add_space(8.0);
                                egui::Frame::none()
                                    .fill(Color32::from_rgba_unmultiplied(30, 215, 96, 20))
                                    .stroke(Stroke::NONE)
                                    .rounding(Rounding::same(8.0))
                                    .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new("Crossfade, fade-in/out, leveling, and DSP controls are bypassed in WASAPI Exclusive Mode for true bit-perfect output.")
                                                    .small()
                                                    .color(ACCENT_GREEN),
                                            )
                                            .wrap(),
                                        );
                                    });
                            }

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

                        settings_card(ui, content_w, "DSP & CHANNELS", None, |ui| {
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
                    }
                    SettingsTab::Eq => {
                        let excl_on = self.player.engine.is_exclusive_active();
                        if excl_on {
                            egui::Frame::none()
                                .fill(Color32::from_rgba_unmultiplied(30, 215, 96, 20))
                                .stroke(Stroke::NONE)
                                .rounding(Rounding::same(10.0))
                                .inner_margin(egui::Margin::symmetric(14.0, 10.0))
                                .show(ui, |ui| {
                                    ui.set_width((eq_w - 28.0).max(200.0));
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new("Equalizer bypassed while WASAPI Exclusive Mode (Bit-Perfect) is active.")
                                                .small()
                                                .color(ACCENT_GREEN),
                                        )
                                        .wrap(),
                                    );
                                });
                            ui.add_space(10.0);
                        }

                        let inner_w = (eq_w - 36.0).max(200.0);
                        egui::Frame::none()
                            .fill(SURFACE_CARD)
                            .stroke(Stroke::NONE)
                            .rounding(Rounding::same(12.0))
                            .inner_margin(egui::Margin::symmetric(18.0, 16.0))
                            .show(ui, |ui| {
                                ui.set_width(inner_w);
                                ui.add_enabled_ui(!excl_on, |ui| {
                                    let is_flat = self.settings.eq_gains.iter().all(|g| g.abs() < 0.05)
                                        && self.settings.eq_preamp.abs() < 0.05
                                        && self.settings.bass_boost.abs() < 0.05;
                                    let mut reset_eq = false;

                                    if inner_w >= 340.0 {
                                        ui.horizontal(|ui| {
                                            ui.set_width(inner_w);
                                            changed |= beats_toggle(ui, &mut self.settings.eq_enabled).changed();
                                            ui.add_space(4.0);
                                            ui.label(
                                                RichText::new("10-Band Parametric EQ")
                                                    .strong()
                                                    .color(TEXT_PRIMARY),
                                            );
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                if chip_button(ui, "Reset Flat", is_flat).clicked() {
                                                    reset_eq = true;
                                                }
                                            });
                                        });
                                    } else {
                                        ui.horizontal(|ui| {
                                            changed |= beats_toggle(ui, &mut self.settings.eq_enabled).changed();
                                            ui.add_space(4.0);
                                            ui.label(
                                                RichText::new("10-Band Parametric EQ")
                                                    .strong()
                                                    .color(TEXT_PRIMARY),
                                            );
                                        });
                                        ui.add_space(6.0);
                                        if chip_button(ui, "Reset Flat", is_flat).clicked() {
                                            reset_eq = true;
                                        }
                                    }

                                    if reset_eq {
                                        self.settings.eq_gains = [0.0; 10];
                                        self.settings.eq_preamp = 0.0;
                                        self.settings.bass_boost = 0.0;
                                        self.settings.eq_preset = "Flat".into();
                                        changed = true;
                                    }

                                    ui.add_space(12.0);
                                    paint_eq_curve(
                                        ui,
                                        &self.settings.eq_gains,
                                        self.settings.eq_preamp,
                                        self.settings.bass_boost,
                                    );
                                    ui.add_space(12.0);

                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                        for &(name, gains) in EQ_PRESETS {
                                            if name == "Flat" {
                                                continue;
                                            }
                                            if chip_button(ui, name, self.settings.eq_preset == name)
                                                .clicked()
                                            {
                                                self.settings.eq_preset = name.into();
                                                self.settings.eq_gains = gains;
                                                self.settings.eq_enabled = true;
                                                changed = true;
                                            }
                                        }
                                    });
                                    ui.add_space(12.0);

                                    egui::Frame::none()
                                        .fill(SURFACE_PANEL)
                                        .stroke(Stroke::NONE)
                                        .rounding(Rounding::same(10.0))
                                        .inner_margin(egui::Margin::symmetric(8.0, 12.0))
                                        .show(ui, |ui| {
                                            ScrollArea::horizontal()
                                                .id_salt("eq_bands_scroll")
                                                .auto_shrink([false, true])
                                                .show(ui, |ui| {
                                                    ui.set_min_width(360.0);
                                                    ui.columns(10, |cols| {
                                                for i in 0..10 {
                                                    cols[i].vertical_centered(|ui| {
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "{:+.0}",
                                                                self.settings.eq_gains[i]
                                                            ))
                                                            .monospace()
                                                            .small()
                                                            .color(TEXT_SECONDARY),
                                                        );
                                                        if beats_vslider(
                                                            ui,
                                                            &mut self.settings.eq_gains[i],
                                                            -12.0..=12.0,
                                                            140.0,
                                                        )
                                                        .changed()
                                                        {
                                                            self.settings.eq_preset =
                                                                "Custom".into();
                                                            changed = true;
                                                        }
                                                        ui.label(
                                                            RichText::new(EQ_LABELS[i])
                                                                .monospace()
                                                                .small()
                                                                .color(TEXT_PRIMARY),
                                                        );
                                                    });
                                                }
                                                    });
                                                });
                                        });

                                    settings_divider(ui);

                                    if inner_w >= 620.0 {
                                        ui.columns(2, |cols| {
                                            cols[0].horizontal(|ui| {
                                                ui.label(RichText::new("Preamp").color(TEXT_PRIMARY));
                                                ui.add_space(6.0);
                                                let sw = (ui.available_width() - 78.0).clamp(110.0, 200.0);
                                                changed |= beats_slider(
                                                    ui,
                                                    &mut self.settings.eq_preamp,
                                                    -12.0..=12.0,
                                                    sw,
                                                )
                                                .changed();
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{:+.1} dB",
                                                        self.settings.eq_preamp
                                                    ))
                                                    .monospace()
                                                    .small()
                                                    .color(TEXT_SECONDARY),
                                                );
                                            });
                                            cols[1].horizontal(|ui| {
                                                ui.label(RichText::new("Bass Boost").color(TEXT_PRIMARY));
                                                ui.add_space(6.0);
                                                let sw = (ui.available_width() - 78.0).clamp(110.0, 200.0);
                                                changed |= beats_slider(
                                                    ui,
                                                    &mut self.settings.bass_boost,
                                                    0.0..=12.0,
                                                    sw,
                                                )
                                                .changed();
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{:+.1} dB",
                                                        self.settings.bass_boost
                                                    ))
                                                    .monospace()
                                                    .small()
                                                    .color(TEXT_SECONDARY),
                                                );
                                            });
                                        });
                                    } else {
                                        changed |= setting_slider_row(
                                            ui,
                                            "Preamp",
                                            None,
                                            &mut self.settings.eq_preamp,
                                            -12.0..=12.0,
                                            |v| format!("{:+.1} dB", v),
                                        );
                                        ui.add_space(6.0);
                                        changed |= setting_slider_row(
                                            ui,
                                            "Bass Boost",
                                            None,
                                            &mut self.settings.bass_boost,
                                            0.0..=12.0,
                                            |v| format!("{:+.1} dB", v),
                                        );
                                    }
                                });
                            });
                    }
                    SettingsTab::Library => {
                        settings_card(ui, content_w, "STARTUP & MONITORING", None, |ui| {
                            changed |= setting_toggle_row(
                                ui,
                                "Scan watched folders on startup",
                                Some("Automatically detect new or modified tracks when Beats launches."),
                                &mut self.settings.scan_on_start,
                            );
                            settings_divider(ui);
                            if setting_toggle_row(
                                ui,
                                "Watch folders for live changes",
                                Some("Update your library automatically as files are added or removed."),
                                &mut self.settings.watch_folders,
                            ) {
                                self.scanner.refresh_watch(self.settings.watch_folders);
                                changed = true;
                            }
                            settings_divider(ui);
                            changed |= setting_toggle_row(
                                ui,
                                "Resume playback queue on startup",
                                Some("Restore your previous track and queue when reopening Beats."),
                                &mut self.settings.resume_session,
                            );
                        });

                        ui.add_space(12.0);

                        settings_card(ui, content_w, "MAINTENANCE", None, |ui| {
                            let row_w = ui.available_width();
                            if row_w >= 460.0 {
                                let left_w = (row_w - 190.0).max(120.0);
                                ui.horizontal(|ui| {
                                    ui.set_width(row_w);
                                    setting_label_block(
                                        ui,
                                        left_w,
                                        "Library index",
                                        Some("Rescan all watched folders for new audio files and updated metadata."),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if pill_button(ui, "Rescan All Folders", true).clicked() {
                                            self.scanner.scan_all();
                                        }
                                    });
                                });
                            } else {
                                setting_label_block(
                                    ui,
                                    row_w,
                                    "Library index",
                                    Some("Rescan all watched folders for new audio files and updated metadata."),
                                );
                                ui.add_space(6.0);
                                if pill_button(ui, "Rescan All Folders", true).clicked() {
                                    self.scanner.scan_all();
                                }
                            }

                            settings_divider(ui);

                            if row_w >= 460.0 {
                                let left_w = (row_w - 190.0).max(120.0);
                                ui.horizontal(|ui| {
                                    ui.set_width(row_w);
                                    setting_label_block(
                                        ui,
                                        left_w,
                                        "Play history & stats",
                                        Some("Clear play counts and listening history across your library."),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if header_action_button(ui, "Reset Play Stats", false, true)
                                            .clicked()
                                        {
                                            self.lib.reset_stats();
                                            self.toast("Play counts & history cleared");
                                        }
                                    });
                                });
                            } else {
                                setting_label_block(
                                    ui,
                                    row_w,
                                    "Play history & stats",
                                    Some("Clear play counts and listening history across your library."),
                                );
                                ui.add_space(6.0);
                                if header_action_button(ui, "Reset Play Stats", false, true).clicked()
                                {
                                    self.lib.reset_stats();
                                    self.toast("Play counts & history cleared");
                                }
                            }
                        });
                    }
                    SettingsTab::Lyrics => {
                        settings_card(ui, content_w, "DISPLAY & FETCHING", None, |ui| {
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

                        settings_card(ui, content_w, "STORAGE & BATCH FETCH", None, |ui| {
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
                    }
                    SettingsTab::Streaming => {
                        let ytdlp_ok = self.cached_ytdlp.clone();
                        let ffmpeg_ok = self.cached_ffmpeg.clone();
                        let js_ok = self.cached_js_runtime.clone();
                        let all_ready = ytdlp_ok.is_some() && ffmpeg_ok.is_some() && js_ok.is_some();
                        let tools_badge = if all_ready {
                            ("ALL READY", ACCENT_GREEN)
                        } else {
                            ("SETUP NEEDED", ACCENT_RED)
                        };

                        settings_card(
                            ui,
                            content_w,
                            "EXTERNAL RUNTIME TOOLS",
                            Some(tools_badge),
                            |ui| {
                                let row_w = ui.available_width();

                                let wide_tools = row_w >= 560.0;

                                // yt-dlp row
                                if wide_tools {
                                    ui.horizontal(|ui| {
                                        ui.set_width(row_w);
                                        ui.label(RichText::new("yt-dlp").strong().color(TEXT_PRIMARY));
                                        if ytdlp_ok.is_some() {
                                            status_badge(ui, "INSTALLED", ACCENT_GREEN);
                                        } else {
                                            status_badge(ui, "NOT INSTALLED", ACCENT_RED);
                                        }
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                            if ytdlp_ok.is_none() {
                                                if chip_button(ui, "Official Source", false).clicked() {
                                                    let _ = open::that(YTDLP_OFFICIAL_URL);
                                                }
                                                let lbl = if self.ytdlp_downloading {
                                                    "Downloading…"
                                                } else {
                                                    "Download yt-dlp (Official)"
                                                };
                                                if pill_button(ui, lbl, true).clicked()
                                                    && !self.ytdlp_downloading
                                                {
                                                    self.ytdlp_downloading = true;
                                                    let tx = self.bg_tx.clone();
                                                    self.toast("Downloading official yt-dlp.exe…");
                                                    thread::spawn(move || {
                                                        let _ = tx.send(BgResult::YtDlpInstall(
                                                            download_ytdlp_binary(),
                                                        ));
                                                    });
                                                }
                                            } else {
                                                let lbl = if self.ytdlp_downloading {
                                                    "Updating…"
                                                } else {
                                                    "Update yt-dlp"
                                                };
                                                if chip_button(ui, lbl, false).clicked()
                                                    && !self.ytdlp_downloading
                                                {
                                                    self.ytdlp_downloading = true;
                                                    let tx = self.bg_tx.clone();
                                                    self.toast("Updating yt-dlp.exe to latest release…");
                                                    thread::spawn(move || {
                                                        let _ = tx.send(BgResult::YtDlpInstall(
                                                            download_ytdlp_binary(),
                                                        ));
                                                    });
                                                }
                                            }
                                        });
                                    });
                                } else {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("yt-dlp").strong().color(TEXT_PRIMARY));
                                        if ytdlp_ok.is_some() {
                                            status_badge(ui, "INSTALLED", ACCENT_GREEN);
                                        } else {
                                            status_badge(ui, "NOT INSTALLED", ACCENT_RED);
                                        }
                                    });
                                    ui.add_space(6.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                        if ytdlp_ok.is_none() {
                                            let lbl = if self.ytdlp_downloading {
                                                "Downloading…"
                                            } else {
                                                "Download yt-dlp (Official)"
                                            };
                                            if pill_button(ui, lbl, true).clicked()
                                                && !self.ytdlp_downloading
                                            {
                                                self.ytdlp_downloading = true;
                                                let tx = self.bg_tx.clone();
                                                self.toast("Downloading official yt-dlp.exe…");
                                                thread::spawn(move || {
                                                    let _ = tx.send(BgResult::YtDlpInstall(
                                                        download_ytdlp_binary(),
                                                    ));
                                                });
                                            }
                                            if chip_button(ui, "Official Source", false).clicked() {
                                                let _ = open::that(YTDLP_OFFICIAL_URL);
                                            }
                                        } else {
                                            let lbl = if self.ytdlp_downloading {
                                                "Updating…"
                                            } else {
                                                "Update yt-dlp"
                                            };
                                            if chip_button(ui, lbl, false).clicked()
                                                && !self.ytdlp_downloading
                                            {
                                                self.ytdlp_downloading = true;
                                                let tx = self.bg_tx.clone();
                                                self.toast("Updating yt-dlp.exe to latest release…");
                                                thread::spawn(move || {
                                                    let _ = tx.send(BgResult::YtDlpInstall(
                                                        download_ytdlp_binary(),
                                                    ));
                                                });
                                            }
                                        }
                                    });
                                }
                                if let Some(ref path) = ytdlp_ok {
                                    ui.add_space(3.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(path)
                                                .monospace()
                                                .small()
                                                .color(TEXT_MUTED),
                                        )
                                        .wrap(),
                                    );
                                }

                                settings_divider(ui);

                                // ffmpeg row
                                if wide_tools {
                                    ui.horizontal(|ui| {
                                        ui.set_width(row_w);
                                        ui.label(RichText::new("FFmpeg").strong().color(TEXT_PRIMARY));
                                        if ffmpeg_ok.is_some() {
                                            status_badge(ui, "INSTALLED", ACCENT_GREEN);
                                        } else {
                                            status_badge(ui, "NOT INSTALLED", ACCENT_RED);
                                        }
                                        if ffmpeg_ok.is_none() {
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                                if chip_button(ui, "Official Source", false).clicked() {
                                                    let _ = open::that(FFMPEG_OFFICIAL_URL);
                                                }
                                                let lbl = if self.ffmpeg_downloading {
                                                    "Downloading…"
                                                } else {
                                                    "Download FFmpeg (Official)"
                                                };
                                                if pill_button(ui, lbl, true).clicked()
                                                    && !self.ffmpeg_downloading
                                                {
                                                    self.ffmpeg_downloading = true;
                                                    let tx = self.bg_tx.clone();
                                                    self.toast("Downloading official FFmpeg essentials…");
                                                    thread::spawn(move || {
                                                        let _ = tx.send(BgResult::FfmpegInstall(
                                                            download_ffmpeg_binary(),
                                                        ));
                                                    });
                                                }
                                            });
                                        }
                                    });
                                } else {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("FFmpeg").strong().color(TEXT_PRIMARY));
                                        if ffmpeg_ok.is_some() {
                                            status_badge(ui, "INSTALLED", ACCENT_GREEN);
                                        } else {
                                            status_badge(ui, "NOT INSTALLED", ACCENT_RED);
                                        }
                                    });
                                    if ffmpeg_ok.is_none() {
                                        ui.add_space(6.0);
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                            let lbl = if self.ffmpeg_downloading {
                                                "Downloading…"
                                            } else {
                                                "Download FFmpeg (Official)"
                                            };
                                            if pill_button(ui, lbl, true).clicked()
                                                && !self.ffmpeg_downloading
                                            {
                                                self.ffmpeg_downloading = true;
                                                let tx = self.bg_tx.clone();
                                                self.toast("Downloading official FFmpeg essentials…");
                                                thread::spawn(move || {
                                                    let _ = tx.send(BgResult::FfmpegInstall(
                                                        download_ffmpeg_binary(),
                                                    ));
                                                });
                                            }
                                            if chip_button(ui, "Official Source", false).clicked() {
                                                let _ = open::that(FFMPEG_OFFICIAL_URL);
                                            }
                                        });
                                    }
                                }
                                if let Some(ref path) = ffmpeg_ok {
                                    ui.add_space(3.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(path)
                                                .monospace()
                                                .small()
                                                .color(TEXT_MUTED),
                                        )
                                        .wrap(),
                                    );
                                }

                                settings_divider(ui);

                                // js runtime row
                                if wide_tools {
                                    ui.horizontal(|ui| {
                                        ui.set_width(row_w);
                                        ui.label(
                                            RichText::new("JS Runtime").strong().color(TEXT_PRIMARY),
                                        );
                                        if let Some((ref rt, _)) = js_ok {
                                            status_badge(ui, &rt.to_uppercase(), ACCENT_GREEN);
                                        } else {
                                            status_badge(ui, "NOT INSTALLED", ACCENT_RED);
                                        }
                                        if js_ok.is_none() {
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                                if chip_button(ui, "Official Source", false).clicked() {
                                                    let _ = open::that(DENO_OFFICIAL_URL);
                                                }
                                                let lbl = if self.deno_downloading {
                                                    "Downloading…"
                                                } else {
                                                    "Download Deno (Official)"
                                                };
                                                if pill_button(ui, lbl, true).clicked()
                                                    && !self.deno_downloading
                                                {
                                                    self.deno_downloading = true;
                                                    let tx = self.bg_tx.clone();
                                                    self.toast("Downloading official Deno runtime…");
                                                    thread::spawn(move || {
                                                        let _ = tx.send(BgResult::DenoInstall(
                                                            download_deno_binary(),
                                                        ));
                                                    });
                                                }
                                            });
                                        }
                                    });
                                } else {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new("JS Runtime").strong().color(TEXT_PRIMARY),
                                        );
                                        if let Some((ref rt, _)) = js_ok {
                                            status_badge(ui, &rt.to_uppercase(), ACCENT_GREEN);
                                        } else {
                                            status_badge(ui, "NOT INSTALLED", ACCENT_RED);
                                        }
                                    });
                                    if js_ok.is_none() {
                                        ui.add_space(6.0);
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                            let lbl = if self.deno_downloading {
                                                "Downloading…"
                                            } else {
                                                "Download Deno (Official)"
                                            };
                                            if pill_button(ui, lbl, true).clicked()
                                                && !self.deno_downloading
                                            {
                                                self.deno_downloading = true;
                                                let tx = self.bg_tx.clone();
                                                self.toast("Downloading official Deno runtime…");
                                                thread::spawn(move || {
                                                    let _ = tx.send(BgResult::DenoInstall(
                                                        download_deno_binary(),
                                                    ));
                                                });
                                            }
                                            if chip_button(ui, "Official Source", false).clicked() {
                                                let _ = open::that(DENO_OFFICIAL_URL);
                                            }
                                        });
                                    }
                                }
                                ui.add_space(3.0);
                                let js_sub = js_ok
                                    .as_ref()
                                    .map(|(rt, p)| format!("{rt} ({p})"))
                                    .unwrap_or_else(|| {
                                        "Recommended for YouTube streaming (Deno, Node.js, QuickJS, or Bun)".into()
                                    });
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(js_sub)
                                            .monospace()
                                            .small()
                                            .color(TEXT_MUTED),
                                    )
                                    .wrap(),
                                );

                                ui.add_space(10.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new("YouTube streaming uses yt-dlp + FFmpeg + a JS runtime (auto-detected from PATH or the Beats folder). Local playback uses built-in Symphonia decoders and requires no external tools.")
                                            .small()
                                            .color(TEXT_MUTED),
                                    )
                                    .wrap(),
                                );
                            },
                        );

                        ui.add_space(12.0);

                        settings_card(ui, content_w, "DOWNLOADS & SYNC", None, |ui| {
                            let dl_dir = self.settings.resolved_download_dir();
                            ui.label(RichText::new("Download location").color(TEXT_PRIMARY));
                            ui.add_space(6.0);
                            egui::Frame::none()
                                .fill(SURFACE_PANEL)
                                .stroke(Stroke::NONE)
                                .rounding(Rounding::same(8.0))
                                .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width().max(120.0));
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(dl_dir.to_string_lossy().to_string())
                                                .monospace()
                                                .small()
                                                .color(ACCENT_WHITE),
                                        )
                                        .wrap(),
                                    );
                                });
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                if pill_button(ui, "Choose Folder…", true).clicked() {
                                    if let Some(dir) =
                                        rfd::FileDialog::new().set_directory(&dl_dir).pick_folder()
                                    {
                                        self.settings.download_dir =
                                            dir.to_string_lossy().to_string();
                                        changed = true;
                                        self.toast("Download folder updated");
                                    }
                                }
                                if pill_button(ui, "Open Folder", false).clicked() {
                                    let _ = open::that(&dl_dir);
                                }
                                if !self.settings.download_dir.is_empty()
                                    && pill_button(ui, "Reset Default", false).clicked()
                                {
                                    self.settings.download_dir.clear();
                                    changed = true;
                                    self.toast(r"Download folder reset to Music\Beats Downloads");
                                }
                            });

                            settings_divider(ui);

                            changed |= setting_pills_row(
                                ui,
                                "Download format",
                                Some("Preferred container/codec for offline downloads."),
                                &mut self.settings.download_format,
                                &[
                                    ("m4a", "M4A"),
                                    ("mp3", "MP3"),
                                    ("opus", "OPUS"),
                                    ("flac", "FLAC"),
                                    ("native", "NATIVE"),
                                ],
                            );

                            settings_divider(ui);

                            changed |= setting_pills_row(
                                ui,
                                "Browser cookies",
                                Some("Use browser session cookies for age-restricted or member streams."),
                                &mut self.settings.ytdlp_cookies,
                                &[
                                    ("none", "None"),
                                    ("chrome", "Chrome"),
                                    ("edge", "Edge"),
                                    ("firefox", "Firefox"),
                                    ("brave", "Brave"),
                                ],
                            );

                            settings_divider(ui);

                            changed |= setting_toggle_row(
                                ui,
                                "Auto-download new tracks on playlist sync",
                                Some("Automatically save newly added tracks when syncing external playlists."),
                                &mut self.settings.playlist_autodownload,
                            );
                        });

                        ui.add_space(12.0);

                        settings_card(ui, content_w, "SPOTIFY API (OPTIONAL)", None, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new("Only needed for importing Spotify playlists with more than 100 tracks.")
                                        .small()
                                        .color(TEXT_MUTED),
                                )
                                .wrap(),
                            );
                            ui.add_space(10.0);
                            changed |= setting_input_row(
                                ui,
                                "Client ID",
                                &mut self.settings.spotify_client_id,
                                "Enter Spotify Client ID",
                                false,
                            );
                            ui.add_space(8.0);
                            changed |= setting_input_row(
                                ui,
                                "Client Secret",
                                &mut self.settings.spotify_client_secret,
                                "Enter Spotify Client Secret",
                                true,
                            );
                        });
                    }
                    SettingsTab::Shortcuts => {
                        settings_card(ui, content_w, "PLAYBACK CONTROLS", None, |ui| {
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

                        settings_card(ui, content_w, "NAVIGATION & VIEWS", None, |ui| {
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
                ui.add_space(20.0);
            });

        if changed {
            self.settings_dirty_at = Some(Instant::now());
            self.player.sync_settings(&self.settings);
        }
    }

    pub(super) fn show_about(&mut self, ui: &mut Ui) {
        let upd_status = crate::platform::updater::current_status();
        ScrollArea::vertical().id_salt("about_scroll").auto_shrink([false, false]).show(ui, |ui| {
            let content_w = (ui.available_width() - 12.0).max(200.0);
            ui.vertical_centered(|ui| {
                ui.add_space(16.0);
                if let Some(ref tex) = self.logo_tex {
                    ui.add(egui::Image::new(tex).max_size(vec2(84.0, 84.0)).rounding(18.0));
                }
                ui.add_space(10.0);
                ui.label(RichText::new(APP_NAME).size(26.0).strong().color(ACCENT_WHITE));
                ui.add_space(4.0);
                status_badge(ui, &format!("v{APP_VERSION}"), ACCENT_GREEN);
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let avail = ui.available_width();
                    let row_w = 276.0_f32.min(avail);
                    ui.add_space(((avail - row_w) * 0.5).max(0.0));
                    match &upd_status {
                        crate::platform::updater::UpdateStatus::ReadyToRestart(ver) => {
                            if pill_button(ui, &format!("Restart to Apply {ver}"), true).clicked() {
                                self.settings.save();
                                if let Err(e) = crate::platform::updater::restart_into_updated_app() {
                                    self.toast(e);
                                }
                            }
                        }
                        crate::platform::updater::UpdateStatus::InstallerReady { version, path } => {
                            if pill_button(ui, &format!("Install Update {version}"), true).clicked() {
                                self.settings.save();
                                if let Err(e) = crate::platform::updater::launch_installer_and_exit(path) {
                                    self.toast(e);
                                }
                            }
                        }
                        crate::platform::updater::UpdateStatus::Checking => {
                            ui.label(RichText::new("Checking for updates...").small().color(TEXT_SECONDARY));
                        }
                        crate::platform::updater::UpdateStatus::Downloading(ver) => {
                            ui.label(RichText::new(format!("Downloading {ver}...")).small().color(ACCENT_GREEN));
                        }
                        _ => {
                            if pill_button(ui, "Check for Updates", false).clicked() {
                                crate::platform::updater::trigger_manual_check();
                            }
                        }
                    }
                    ui.add_space(8.0);
                    if pill_button(ui, "Open GitHub", false).clicked() {
                        let _ = open::that(APP_REPO);
                    }
                });
                match &upd_status {
                    crate::platform::updater::UpdateStatus::UpToDate => {
                        ui.add_space(6.0);
                        ui.label(RichText::new(format!("You are on the latest version (v{APP_VERSION}).")).small().color(ACCENT_GREEN));
                    }
                    crate::platform::updater::UpdateStatus::Failed(err) => {
                        ui.add_space(6.0);
                        if is_offline_error(err) {
                            ui.horizontal(|ui| {
                                paint_offline_icon(ui, 13.5, ACCENT_RED);
                                ui.label(RichText::new(OFFLINE_MSG).small().color(ACCENT_RED));
                            });
                        } else {
                            ui.label(RichText::new(format!("Update check failed: {err}")).small().color(TEXT_MUTED));
                        }
                    }
                    _ => {}
                }
            });

            ui.add_space(18.0);
            settings_card(ui, content_w, "LEGAL & LICENSING", Some(("MIT", ACCENT_GREEN)), |ui| {
                let row_w = ui.available_width();
                for (idx, (heading, body)) in [
                    (
                        "Software License",
                        "MIT License — free and open-source software distributed without warranty.",
                    ),
                    (
                        "Audio & UI Engine",
                        "Native Rust audio and interface stack powered by Symphonia, Opus-Pure, Rodio, CPAL, Lofty, RustFFT, SQLite, and egui/eframe.",
                    ),
                    (
                        "External Media Tools",
                        "Beats does not bundle or redistribute yt-dlp or FFmpeg. Optional streaming, format conversion, and offline downloads use binaries installed independently from their official sources.",
                    ),
                    (
                        "Privacy & Storage",
                        "All library databases, playback history, lyrics caches, and preferences remain strictly local on your device. No telemetry or analytics are collected.",
                    ),
                ]
                .iter()
                .enumerate()
                {
                    if idx > 0 {
                        settings_divider(ui);
                    }
                    setting_label_block(ui, row_w, heading, Some(body));
                }
            });

            ui.add_space(14.0);
            settings_card(ui, content_w, "BACKUP & DIAGNOSTICS", Some(("LOCAL JSON", TEXT_SECONDARY)), |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Export or restore settings, favorites, and playlists as JSON, or save a local diagnostics summary.",
                        )
                        .small()
                        .color(TEXT_MUTED),
                    )
                    .wrap(),
                );
                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    if pill_button(ui, "Export Backup", true).clicked() {
                        self.export_backup();
                    }
                    if pill_button(ui, "Import Backup", false).clicked() {
                        self.import_backup();
                    }
                    if pill_button(ui, "Export Diagnostics", false).clicked() {
                        self.export_diagnostics();
                    }
                });
            });
            ui.add_space(12.0);
        });
    }

    fn export_backup(&mut self) {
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

    fn import_backup(&mut self) {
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

    fn export_diagnostics(&mut self) {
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
