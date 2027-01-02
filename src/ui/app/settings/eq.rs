//! Settings — Modern full-width 10-Band Parametric Equalizer tab (matching Beats Android UI).

use super::super::*;

impl BeatsApp {
    pub(super) fn show_settings_eq(&mut self, ui: &mut Ui, eq_w: f32) -> bool {
        let mut changed = false;
        let excl_on = self.settings.exclusive_mode || self.player.engine.is_exclusive_active();
        let inner_w = eq_w.max(200.0);
        // Pure-black smoked transparent fill (zero white luminance -> zero milky haze over #121212 or ambient glow)
        let card_fill = Color32::from_rgba_premultiplied(0, 0, 0, 68);
        let card_stroke = Stroke::new(0.75_f32, Color32::from_rgba_premultiplied(22, 22, 22, 24));

        ui.set_width(inner_w);
        ui.add_enabled_ui(!excl_on, |ui| {
            let is_flat = self.settings.eq_gains.iter().all(|g| g.abs() < 0.05)
                && self.settings.eq_preamp.abs() < 0.05
                && self.settings.bass_boost.abs() < 0.05;
            let mut reset_eq = false;

            // Header row: Enable toggle + title on the left, Reset Flat pill on the right
            if inner_w >= 340.0 {
                ui.horizontal(|ui| {
                    ui.set_width(inner_w);
                    changed |= beats_toggle(ui, &mut self.settings.eq_enabled).changed();
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("10-Band Parametric EQ")
                            .size(14.5)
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
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("10-Band Parametric EQ")
                            .size(14.5)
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

            ui.add_space(10.0);

            // Full-width smooth frequency response curve (#08080A box with subtle queue-style green fill)
            paint_eq_curve(
                ui,
                &self.settings.eq_gains,
                self.settings.eq_preamp,
                self.settings.bass_boost,
                self.settings.eq_enabled && !excl_on,
            );

            ui.add_space(10.0);

            // Curated preset pills (excluding duplicate "Flat")
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for &(name, gains) in EQ_PRESETS {
                    if name == "Flat" {
                        continue;
                    }
                    if chip_button(ui, name, self.settings.eq_preset == name).clicked() {
                        self.settings.eq_preset = name.into();
                        self.settings.eq_gains = gains;
                        self.settings.eq_enabled = true;
                        changed = true;
                    }
                }
            });

            ui.add_space(10.0);

            // 10 equal-width smoked-transparent vertical fader cards filling 100% of the panel width
            let mut render_bands = |ui: &mut Ui, total_w: f32| {
                ui.scope(|ui| {
                    ui.set_width(total_w);
                    ui.spacing_mut().item_spacing.x = 7.0;
                    ui.columns(10, |cols| {
                        for i in 0..10 {
                            let col_w = cols[i].available_width();
                            egui::Frame::none()
                                .fill(card_fill)
                                .stroke(card_stroke)
                                .rounding(Rounding::same(10.0))
                                .inner_margin(egui::Margin::symmetric(4.0, 8.0))
                                .show(&mut cols[i], |ui| {
                                    ui.set_width((col_w - 8.0).max(30.0));
                                    ui.vertical_centered(|ui| {
                                        let g = self.settings.eq_gains[i];
                                        let db_int = g.round() as i32;
                                        let db_lbl = if db_int > 0 {
                                            format!("+{db_int}")
                                        } else {
                                            format!("{db_int}")
                                        };
                                        ui.label(
                                            RichText::new(db_lbl)
                                                .monospace()
                                                .small()
                                                .color(TEXT_SECONDARY),
                                        );
                                        ui.add_space(3.0);
                                        if beats_vslider(
                                            ui,
                                            &mut self.settings.eq_gains[i],
                                            -12.0..=12.0,
                                            108.0,
                                        )
                                        .changed()
                                        {
                                            self.settings.eq_preset = "Custom".into();
                                            changed = true;
                                        }
                                        ui.add_space(3.0);
                                        ui.label(
                                            RichText::new(EQ_LABELS[i])
                                                .monospace()
                                                .small()
                                                .color(TEXT_SECONDARY),
                                        );
                                    });
                                });
                        }
                    });
                });
            };
            if inner_w >= 540.0 {
                render_bands(ui, inner_w);
            } else {
                ScrollArea::horizontal()
                    .id_salt("eq_bands_scroll")
                    .auto_shrink([false, true])
                    .show(ui, |ui| render_bands(ui, 540.0));
            }

            ui.add_space(10.0);

            // Compact side-by-side full-width Preamp & Bass Boost cards (smoked dark transparent)
            let show_gain_card = |ui: &mut Ui,
                                  title: &str,
                                  val: &mut f32,
                                  range: std::ops::RangeInclusive<f32>|
             -> bool {
                let mut card_changed = false;
                let w = ui.available_width();
                let disp = if val.abs() < 0.05 { 0.0 } else { *val };
                egui::Frame::none()
                    .fill(card_fill)
                    .stroke(card_stroke)
                    .rounding(Rounding::same(10.0))
                    .inner_margin(egui::Margin::symmetric(12.0, 7.0))
                    .show(ui, |ui| {
                        let cw = (w - 24.0).max(100.0);
                        ui.set_width(cw);
                        ui.horizontal(|ui| {
                            ui.set_width(cw);
                            ui.label(RichText::new(title).size(12.5).color(TEXT_SECONDARY));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("{:+.1} dB", disp))
                                        .monospace()
                                        .size(12.5)
                                        .color(TEXT_PRIMARY),
                                );
                            });
                        });
                        ui.add_space(3.0);
                        card_changed |= beats_slider(ui, val, range, cw).changed();
                    });
                card_changed
            };

            if inner_w >= 520.0 {
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.columns(2, |cols| {
                        changed |= show_gain_card(
                            &mut cols[0],
                            "Preamp",
                            &mut self.settings.eq_preamp,
                            -12.0..=12.0,
                        );
                        changed |= show_gain_card(
                            &mut cols[1],
                            "Bass Boost",
                            &mut self.settings.bass_boost,
                            0.0..=12.0,
                        );
                    });
                });
            } else {
                changed |= show_gain_card(ui, "Preamp", &mut self.settings.eq_preamp, -12.0..=12.0);
                ui.add_space(6.0);
                changed |= show_gain_card(ui, "Bass Boost", &mut self.settings.bass_boost, 0.0..=12.0);
            }
        });
        changed
    }
}
