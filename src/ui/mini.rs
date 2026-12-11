//! Always-on-top Mini Player (Ctrl+M) and Small Player (Ctrl+Shift+M) native viewports.
use crate::audio::engine::PlaybackState;
use crate::config::Settings;
use crate::player::Player;
use crate::ui::art::ArtCache;
use crate::ui::style::{
    beats_slider, chip_button, close_button, fmt_time, paint_red_dot, pill_button,
    transport_icon_button, ACCENT_RED, ACCENT_WHITE, BG_BLACK, BORDER_HAIRLINE, SURFACE_CARD,
    TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::visuals::{paint_vinyl_hero, VisualizerWidget};
use egui::{Context, Rounding, Stroke, ViewportBuilder, ViewportCommand, ViewportId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactMode {
    None,
    Mini,
    Small,
}

pub fn show_compact_viewport(
    ctx: &Context,
    mode: &mut CompactMode,
    pinned: &mut bool,
    seek_drag: &mut Option<f32>,
    player: &mut Player,
    settings: &mut Settings,
    art: &mut ArtCache,
    viz: &mut VisualizerWidget,
) {
    if *mode == CompactMode::None {
        return;
    }
    let is_mini = *mode == CompactMode::Mini;
    let size = if is_mini { [400.0, 128.0] } else { [420.0, 480.0] };
    let mut builder = ViewportBuilder::default()
        .with_title(if is_mini { "Beats Mini" } else { "Beats Player" })
        .with_inner_size(size)
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(!is_mini);
    if *pinned {
        builder = builder.with_always_on_top();
    }

    ctx.show_viewport_immediate(
        ViewportId::from_hash_of("beats_compact_player"),
        builder,
        |vctx, _| {
            if vctx.input(|i| i.viewport().close_requested()) {
                *mode = CompactMode::None;
            }
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::none()
                        .fill(BG_BLACK)
                        .stroke(Stroke::new(1.2_f32, BORDER_HAIRLINE))
                        .rounding(Rounding::same(18.0))
                        .inner_margin(14.0),
                )
                .show(vctx, |ui| {
                    // Draggable curved header with red dot, PIN chip, and red Close button
                    let header_resp = ui
                        .horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("BEATS")
                                    .monospace()
                                    .small()
                                    .strong()
                                    .color(ACCENT_WHITE),
                            );
                            if player.engine.state == PlaybackState::Playing {
                                paint_red_dot(ui, 3.5);
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if close_button(ui, 22.0).clicked() {
                                    *mode = CompactMode::None;
                                }
                                let pin_lbl = if *pinned { "PINNED" } else { "PIN" };
                                if chip_button(ui, pin_lbl, *pinned).clicked() {
                                    *pinned = !*pinned;
                                    vctx.send_viewport_cmd(ViewportCommand::WindowLevel(if *pinned {
                                        egui::WindowLevel::AlwaysOnTop
                                    } else {
                                        egui::WindowLevel::Normal
                                    }));
                                }
                            });
                        })
                        .response;
                    if header_resp.interact(egui::Sense::drag()).dragged() {
                        vctx.send_viewport_cmd(ViewportCommand::StartDrag);
                    }

                    ui.add_space(6.0);
                    let cur = player.current.clone();
                    let playing = player.engine.state == PlaybackState::Playing;
                    let pos = player.engine.position();
                    let dur = cur
                        .as_ref()
                        .map(|t| if t.duration > 0.1 { t.duration } else { player.engine.format.duration })
                        .unwrap_or(0.0);

                    if is_mini {
                        ui.horizontal(|ui| {
                            let tex = cur
                                .as_ref()
                                .and_then(|t| art.get(t, &settings.folder_art_names));
                            paint_vinyl_hero(ui, 60.0, tex, playing, vctx.input(|i| i.time));
                            ui.add_space(10.0);
                            ui.vertical(|ui| {
                                let title = cur
                                    .as_ref()
                                    .map(|t| t.title.as_str())
                                    .unwrap_or("Nothing playing");
                                let artist = cur.as_ref().map(|t| t.artist.as_str()).unwrap_or("");
                                ui.add(egui::Label::new(egui::RichText::new(title).strong().color(TEXT_PRIMARY)).truncate());
                                ui.add(egui::Label::new(egui::RichText::new(artist).small().color(TEXT_SECONDARY)).truncate());
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    if transport_icon_button(ui, false, 28.0).clicked() {
                                        player.prev(settings);
                                    }
                                    if pill_button(ui, if playing { "Pause" } else { "Play" }, true)
                                        .clicked()
                                    {
                                        player.toggle(settings);
                                    }
                                    if transport_icon_button(ui, true, 28.0).clicked() {
                                        player.next(settings);
                                    }
                                    let fav = cur.as_ref().map(|t| t.favorite).unwrap_or(false);
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new(if fav { "♥" } else { "♡" })
                                                    .color(if fav { ACCENT_RED } else { TEXT_SECONDARY }),
                                            )
                                            .fill(SURFACE_CARD)
                                            .rounding(Rounding::same(999.0)),
                                        )
                                        .clicked()
                                    {
                                        player.toggle_favorite(None);
                                    }
                                });
                            });
                        });
                    } else {
                        // Small Player: cover + controls + clean red-dot seek slider + visualizer
                        ui.vertical_centered(|ui| {
                            let tex = cur
                                .as_ref()
                                .and_then(|t| art.get(t, &settings.folder_art_names));
                            paint_vinyl_hero(ui, 184.0, tex, playing, vctx.input(|i| i.time));
                            ui.add_space(10.0);
                            let title = cur
                                .as_ref()
                                .map(|t| t.title.as_str())
                                .unwrap_or("Nothing playing");
                            let artist = cur.as_ref().map(|t| t.artist.as_str()).unwrap_or("");
                            ui.add(egui::Label::new(egui::RichText::new(title).size(16.0).strong().color(TEXT_PRIMARY)).truncate());
                            ui.add(egui::Label::new(egui::RichText::new(artist).color(TEXT_SECONDARY)).truncate());
                        });
                        ui.add_space(8.0);

                        let max_d = (dur as f32).max(1.0);
                        let mut p_val = seek_drag.unwrap_or((pos as f32).clamp(0.0, max_d));
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(fmt_time(p_val as f64)).monospace().small().color(TEXT_SECONDARY));
                            let slider_w = (ui.available_width() - 48.0).max(80.0);
                            let sresp = beats_slider(ui, &mut p_val, 0.0..=max_d, slider_w);
                            if sresp.dragged() {
                                *seek_drag = Some(p_val);
                            }
                            if sresp.drag_stopped() || (sresp.clicked() && !sresp.dragged()) {
                                player.seek(p_val as f64, settings);
                                *seek_drag = None;
                            }
                            ui.label(egui::RichText::new(fmt_time(dur)).monospace().small().color(TEXT_SECONDARY));
                        });
                        ui.add_space(6.0);
                        ui.vertical_centered(|ui| {
                            ui.horizontal(|ui| {
                                ui.add_space((ui.available_width() - 150.0).max(0.0) * 0.5);
                                if transport_icon_button(ui, false, 32.0).clicked() {
                                    player.prev(settings);
                                }
                                if pill_button(ui, if playing { "Pause" } else { "Play" }, true)
                                    .clicked()
                                {
                                    player.toggle(settings);
                                }
                                if transport_icon_button(ui, true, 32.0).clicked() {
                                    player.next(settings);
                                }
                            });
                        });
                        ui.add_space(10.0);
                        viz.paint(
                            ui,
                            &player.engine.analyzer,
                            &settings.visualizer_style,
                            40,
                            92.0,
                            playing,
                        );
                    }
                });
        },
    );
}
