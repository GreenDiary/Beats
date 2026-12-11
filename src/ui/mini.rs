//! Redesigned Always-on-top Mini Player (Ctrl+M) and Small Player (Ctrl+Shift+M) native viewports
//! strictly matching the reference UI layouts in pure AMOLED #000000 + #FFFFFF + #D71921 red accents,
//! with native Win32 rounded window regions and zero clipped controls.
use crate::audio::engine::PlaybackState;
use crate::config::Settings;
use crate::platform::windows::apply_rounded_window_region;
use crate::player::Player;
use crate::ui::art::ArtCache;
use crate::ui::style::{
    beats_slider, beats_slider_colored, chip_button, close_button, fmt_time, paint_nothing_text,
    play_pause_icon_button, transport_icon_button, ACCENT_RED, ACCENT_WHITE, BG_BLACK,
    BORDER_HAIRLINE, TEXT_PRIMARY, TEXT_SECONDARY,
};
use egui::{
    pos2, vec2, Align, Color32, Context, IconData, Layout, Rect, Rounding, Sense, Stroke,
    TextureHandle, Ui, ViewportBuilder, ViewportCommand, ViewportId,
};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactMode {
    None,
    Mini,
    Small,
}

fn paint_art_square(ui: &mut Ui, side: f32, tex: Option<&TextureHandle>, rounding: f32) {
    let size = vec2(side, side);
    if let Some(t) = tex {
        let resp = ui.add(
            egui::Image::new(t)
                .fit_to_exact_size(size)
                .rounding(Rounding::same(rounding)),
        );
        ui.painter().rect_stroke(
            resp.rect,
            Rounding::same(rounding),
            Stroke::new(1.0_f32, BORDER_HAIRLINE),
        );
    } else {
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, Rounding::same(rounding), BG_BLACK);
        p.rect_stroke(rect, Rounding::same(rounding), Stroke::new(1.0_f32, BORDER_HAIRLINE));
        let box_s = side * 0.28;
        p.rect_filled(
            Rect::from_center_size(rect.center(), vec2(box_s, box_s)),
            Rounding::same(6.0),
            ACCENT_RED,
        );
    }
}

/// Animated 5-bar waveform indicator (matches Mini Player reference top-right).
fn paint_mini_waveform(ui: &mut Ui, playing: bool, time: f64) {
    let (rect, _) = ui.allocate_exact_size(vec2(26.0, 18.0), Sense::hover());
    let p = ui.painter();
    let heights: [f32; 5] = if playing {
        [
            0.35 + 0.55 * ((time * 5.2).sin().abs() as f32),
            0.55 + 0.45 * ((time * 6.7 + 1.1).sin().abs() as f32),
            0.70 + 0.30 * ((time * 4.8 + 2.3).sin().abs() as f32),
            0.45 + 0.50 * ((time * 6.1 + 0.7).sin().abs() as f32),
            0.30 + 0.45 * ((time * 5.5 + 1.9).sin().abs() as f32),
        ]
    } else {
        [0.25, 0.45, 0.65, 0.45, 0.25]
    };
    let cy = rect.center().y;
    for (i, &h) in heights.iter().enumerate() {
        let x = rect.left() + 3.0 + i as f32 * 5.0;
        let half = (h * rect.height() * 0.46).max(2.0);
        let col = if i == 2 && playing { ACCENT_RED } else { ACCENT_WHITE };
        p.line_segment([pos2(x, cy - half), pos2(x, cy + half)], Stroke::new(2.2_f32, col));
    }
}

/// Minimal vector speaker glyph for the Small Player volume bar.
fn paint_speaker_icon(ui: &mut Ui, loud: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let st = Stroke::new(1.4_f32, TEXT_SECONDARY);
    p.rect_filled(
        Rect::from_center_size(pos2(c.x - 4.0, c.y), vec2(3.5, 5.0)),
        Rounding::same(1.0),
        TEXT_SECONDARY,
    );
    let cone = vec![
        pos2(c.x - 2.5, c.y - 2.5),
        pos2(c.x + 1.5, c.y - 5.2),
        pos2(c.x + 1.5, c.y + 5.2),
        pos2(c.x - 2.5, c.y + 2.5),
    ];
    p.add(egui::Shape::convex_polygon(cone, TEXT_SECONDARY, Stroke::NONE));
    if loud {
        p.line_segment([pos2(c.x + 4.0, c.y - 3.0), pos2(c.x + 4.0, c.y + 3.0)], st);
        p.line_segment([pos2(c.x + 6.5, c.y - 5.0), pos2(c.x + 6.5, c.y + 5.0)], st);
    }
}

pub fn show_compact_viewport(
    ctx: &Context,
    mode: &mut CompactMode,
    pinned: &mut bool,
    seek_drag: &mut Option<f32>,
    player: &mut Player,
    settings: &mut Settings,
    art: &mut ArtCache,
    app_icon: Option<Arc<IconData>>,
) {
    if *mode == CompactMode::None {
        return;
    }
    let is_mini = *mode == CompactMode::Mini;
    let win_title = if is_mini { "Beats Mini" } else { "Beats Player" };
    let size = if is_mini { [468.0, 192.0] } else { [326.0, 548.0] };
    let frame_round: f32 = if is_mini { 26.0 } else { 22.0 };
    let vp_id = if is_mini {
        ViewportId::from_hash_of("beats_mini_player")
    } else {
        ViewportId::from_hash_of("beats_small_player")
    };

    let mut builder = ViewportBuilder::default()
        .with_title(win_title)
        .with_inner_size(size)
        .with_min_inner_size(size)
        .with_max_inner_size(size)
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false);
    if let Some(ico) = app_icon {
        builder = builder.with_icon(ico);
    }
    if *pinned {
        builder = builder.with_always_on_top();
    }

    ctx.show_viewport_immediate(vp_id, builder, |vctx, _| {
        if vctx.input(|i| i.viewport().close_requested()) {
            *mode = CompactMode::None;
        }

        // Clip native OS window region to match the rounded card radius (scaled by DPI)
        let ppp = vctx.pixels_per_point();
        let region_r = (frame_round * ppp).round() as i32;
        apply_rounded_window_region(win_title, region_r);

        let frame_border = if is_mini {
            Stroke::new(1.8_f32, ACCENT_RED)
        } else {
            Stroke::new(1.2_f32, BORDER_HAIRLINE)
        };

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Color32::TRANSPARENT))
            .show(vctx, |ui| {
                egui::Frame::none()
                    .fill(BG_BLACK)
                    .stroke(frame_border)
                    .rounding(Rounding::same(frame_round))
                    .inner_margin(egui::Margin::same(16.0))
                    .show(ui, |ui| {
                        // Register background drag FIRST so interactive controls win hit-testing
                        let bg_drag = ui.interact(
                            ui.max_rect(),
                            ui.id().with("compact_bg_drag"),
                            Sense::drag(),
                        );
                        if bg_drag.dragged() {
                            vctx.send_viewport_cmd(ViewportCommand::StartDrag);
                        }

                        let cur = player.current.clone();
                        let playing = player.engine.state == PlaybackState::Playing;
                        let pos = player.engine.position();
                        let dur = cur
                            .as_ref()
                            .map(|t| if t.duration > 0.1 { t.duration } else { player.engine.format.duration })
                            .unwrap_or(0.0);
                        let title = cur.as_ref().map(|t| t.title.as_str()).unwrap_or("Nothing playing");
                        let artist = cur.as_ref().map(|t| t.artist.as_str()).unwrap_or("Beats");
                        let tex = cur
                            .as_ref()
                            .and_then(|t| art.get(t, &settings.folder_art_names));

                        if is_mini {
                            // Reference Mini Player: centered square art left | title+wave, vector transport, progress right
                            ui.horizontal_centered(|ui| {
                                paint_art_square(ui, 148.0, tex, 18.0);
                                ui.add_space(14.0);
                                ui.vertical(|ui| {
                                    ui.set_min_height(148.0);
                                    // Top row: Title/Artist + animated waveform + PIN + hover-red Close
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.set_max_width(146.0);
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(title)
                                                        .size(14.5)
                                                        .strong()
                                                        .color(TEXT_PRIMARY),
                                                )
                                                .truncate(),
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(artist)
                                                        .small()
                                                        .color(TEXT_SECONDARY),
                                                )
                                                .truncate(),
                                            );
                                        });
                                        ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                                            if close_button(ui, 22.0).clicked() {
                                                *mode = CompactMode::None;
                                            }
                                            if chip_button(ui, if *pinned { "PIN" } else { "Pin" }, *pinned)
                                                .clicked()
                                            {
                                                *pinned = !*pinned;
                                                vctx.send_viewport_cmd(ViewportCommand::WindowLevel(
                                                    if *pinned {
                                                        egui::WindowLevel::AlwaysOnTop
                                                    } else {
                                                        egui::WindowLevel::Normal
                                                    },
                                                ));
                                            }
                                            paint_mini_waveform(ui, playing, vctx.input(|i| i.time));
                                        });
                                    });

                                    ui.add_space(10.0);

                                    // Center row: Prev, big white circular vector Play/Pause, Next
                                    ui.horizontal(|ui| {
                                        let row_w = 126.0_f32;
                                        ui.add_space(((ui.available_width() - row_w) * 0.5).max(0.0));
                                        if transport_icon_button(ui, false, 30.0).clicked() {
                                            player.prev(settings);
                                        }
                                        ui.add_space(6.0);
                                        if play_pause_icon_button(ui, playing, 42.0).clicked() {
                                            player.toggle(settings);
                                        }
                                        ui.add_space(6.0);
                                        if transport_icon_button(ui, true, 30.0).clicked() {
                                            player.next(settings);
                                        }
                                    });

                                    ui.add_space(8.0);

                                    // Bottom row: full-width progress slider + elapsed / -remaining (zero clipping)
                                    let max_d = (dur as f32).max(1.0);
                                    let mut p_val = seek_drag.unwrap_or((pos as f32).clamp(0.0, max_d));
                                    let sw = ui.available_width().max(120.0);
                                    let sresp = beats_slider(ui, &mut p_val, 0.0..=max_d, sw);
                                    if sresp.dragged() {
                                        *seek_drag = Some(p_val);
                                    }
                                    if sresp.drag_stopped() || (sresp.clicked() && !sresp.dragged()) {
                                        player.seek(p_val as f64, settings);
                                        *seek_drag = None;
                                    }
                                    ui.add_space(2.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(fmt_time(p_val as f64))
                                                .monospace()
                                                .small()
                                                .color(TEXT_SECONDARY),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let rem = (dur - p_val as f64).max(0.0);
                                            ui.label(
                                                egui::RichText::new(format!("-{}", fmt_time(rem)))
                                                    .monospace()
                                                    .small()
                                                    .color(TEXT_SECONDARY),
                                            );
                                        });
                                    });
                                });
                            });
                        } else {
                            // Reference Small Player: subtle top bar, symmetrical centered square art,
                            // artist/title + heart, red progress bar, centered transport, red volume bar
                            let inner_w = ui.available_width();
                            ui.horizontal(|ui| {
                                paint_nothing_text(ui, "BEATS", 9.0, TEXT_SECONDARY);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if close_button(ui, 22.0).clicked() {
                                        *mode = CompactMode::None;
                                    }
                                    if chip_button(ui, if *pinned { "PINNED" } else { "PIN" }, *pinned)
                                        .clicked()
                                    {
                                        *pinned = !*pinned;
                                        vctx.send_viewport_cmd(ViewportCommand::WindowLevel(if *pinned {
                                            egui::WindowLevel::AlwaysOnTop
                                        } else {
                                            egui::WindowLevel::Normal
                                        }));
                                    }
                                });
                            });

                            ui.add_space(10.0);

                            // Pixel-symmetrical centered square cover art
                            ui.vertical_centered(|ui| {
                                paint_art_square(ui, 260.0, tex, 18.0);
                            });

                            ui.add_space(14.0);

                            // Artist (small muted) above Title (bold white) + Heart on right
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_max_width((inner_w - 44.0).max(120.0));
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(artist)
                                                .small()
                                                .color(TEXT_SECONDARY),
                                        )
                                        .truncate(),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(title)
                                                .size(17.0)
                                                .strong()
                                                .color(TEXT_PRIMARY),
                                        )
                                        .truncate(),
                                    );
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let fav = cur.as_ref().map(|t| t.favorite).unwrap_or(false);
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new(if fav { "♥" } else { "♡" })
                                                    .size(15.0)
                                                    .color(if fav { ACCENT_RED } else { TEXT_SECONDARY }),
                                            )
                                            .fill(BG_BLACK)
                                            .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                                            .rounding(Rounding::same(999.0)),
                                        )
                                        .clicked()
                                    {
                                        player.toggle_favorite(None);
                                    }
                                });
                            });

                            ui.add_space(12.0);

                            // Red-fill progress slider + timestamps underneath
                            let max_d = (dur as f32).max(1.0);
                            let mut p_val = seek_drag.unwrap_or((pos as f32).clamp(0.0, max_d));
                            let sresp = beats_slider_colored(ui, &mut p_val, 0.0..=max_d, inner_w, ACCENT_RED);
                            if sresp.dragged() {
                                *seek_drag = Some(p_val);
                            }
                            if sresp.drag_stopped() || (sresp.clicked() && !sresp.dragged()) {
                                player.seek(p_val as f64, settings);
                                *seek_drag = None;
                            }
                            ui.add_space(2.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(fmt_time(p_val as f64))
                                        .monospace()
                                        .small()
                                        .color(TEXT_SECONDARY),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        egui::RichText::new(fmt_time(dur))
                                            .monospace()
                                            .small()
                                            .color(TEXT_SECONDARY),
                                    );
                                });
                            });

                            ui.add_space(12.0);

                            // Centered vector transport: Prev, Play/Pause, Next
                            ui.horizontal(|ui| {
                                let row_w = 136.0_f32;
                                ui.add_space(((ui.available_width() - row_w) * 0.5).max(0.0));
                                if transport_icon_button(ui, false, 34.0).clicked() {
                                    player.prev(settings);
                                }
                                ui.add_space(8.0);
                                if play_pause_icon_button(ui, playing, 44.0).clicked() {
                                    player.toggle(settings);
                                }
                                ui.add_space(8.0);
                                if transport_icon_button(ui, true, 34.0).clicked() {
                                    player.next(settings);
                                }
                            });

                            ui.add_space(14.0);

                            // Bottom red-fill volume bar with speaker icons
                            ui.horizontal(|ui| {
                                paint_speaker_icon(ui, false);
                                let mut vol = if settings.muted { 0.0 } else { settings.volume };
                                let vw = (ui.available_width() - 26.0).max(80.0);
                                if beats_slider_colored(ui, &mut vol, 0.0..=1.0, vw, ACCENT_RED).changed() {
                                    settings.volume = vol;
                                    settings.muted = false;
                                    player.engine.set_volume(vol);
                                    player.engine.set_muted(false);
                                    settings.save();
                                }
                                paint_speaker_icon(ui, true);
                            });
                        }
                    });
            });
    });
}
