//! Always-on-top Mini Player (Ctrl+M) and Small Player (Ctrl+Shift+M) native viewports.
use crate::audio::engine::PlaybackState;
use crate::config::Settings;
use crate::player::Player;
use crate::ui::art::ArtCache;
use crate::ui::style::{
    fmt_time, pill_button, ACCENT_RED, ACCENT_WHITE, BG_BLACK, BORDER_HAIRLINE, TEXT_PRIMARY,
    TEXT_SECONDARY,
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
    player: &mut Player,
    settings: &mut Settings,
    art: &mut ArtCache,
    viz: &mut VisualizerWidget,
) {
    if *mode == CompactMode::None {
        return;
    }
    let is_mini = *mode == CompactMode::Mini;
    let size = if is_mini { [380.0, 118.0] } else { [420.0, 460.0] };
    let mut builder = ViewportBuilder::default()
        .with_title(if is_mini { "Beats Mini" } else { "Beats Player" })
        .with_inner_size(size)
        .with_decorations(false)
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
                        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                        .rounding(Rounding::same(12.0))
                        .inner_margin(12.0),
                )
                .show(vctx, |ui| {
                    // Draggable mini header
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
                                ui.label(egui::RichText::new("●").small().color(ACCENT_RED));
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("✕").clicked() {
                                    *mode = CompactMode::None;
                                }
                                let pin_lbl = if *pinned { "PINNED" } else { "PIN" };
                                if ui.small_button(pin_lbl).clicked() {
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
                    let dur = cur.as_ref().map(|t| t.duration).unwrap_or(0.0);

                    if is_mini {
                        ui.horizontal(|ui| {
                            let tex = cur
                                .as_ref()
                                .and_then(|t| art.get(t, &settings.folder_art_names));
                            paint_vinyl_hero(ui, 54.0, tex, playing, vctx.input(|i| i.time));
                            ui.add_space(8.0);
                            ui.vertical(|ui| {
                                let title = cur
                                    .as_ref()
                                    .map(|t| t.title.as_str())
                                    .unwrap_or("Nothing playing");
                                let artist = cur.as_ref().map(|t| t.artist.as_str()).unwrap_or("");
                                ui.label(egui::RichText::new(title).strong().color(TEXT_PRIMARY));
                                ui.label(egui::RichText::new(artist).small().color(TEXT_SECONDARY));
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    if ui.small_button("⏮").clicked() {
                                        player.prev(settings);
                                    }
                                    if pill_button(ui, if playing { "Pause" } else { "Play" }, true)
                                        .clicked()
                                    {
                                        player.toggle(settings);
                                    }
                                    if ui.small_button("⏭").clicked() {
                                        player.next(settings);
                                    }
                                    let fav = cur.as_ref().map(|t| t.favorite).unwrap_or(false);
                                    if ui
                                        .button(
                                            egui::RichText::new(if fav { "♥" } else { "♡" })
                                                .color(if fav { ACCENT_RED } else { TEXT_SECONDARY }),
                                        )
                                        .clicked()
                                    {
                                        player.toggle_favorite(None);
                                    }
                                });
                            });
                        });
                    } else {
                        // Small Player: cover + controls + scrub + visualizer
                        ui.vertical_centered(|ui| {
                            let tex = cur
                                .as_ref()
                                .and_then(|t| art.get(t, &settings.folder_art_names));
                            paint_vinyl_hero(ui, 180.0, tex, playing, vctx.input(|i| i.time));
                            ui.add_space(10.0);
                            let title = cur
                                .as_ref()
                                .map(|t| t.title.as_str())
                                .unwrap_or("Nothing playing");
                            let artist = cur.as_ref().map(|t| t.artist.as_str()).unwrap_or("");
                            ui.label(egui::RichText::new(title).size(16.0).strong().color(TEXT_PRIMARY));
                            ui.label(egui::RichText::new(artist).color(TEXT_SECONDARY));
                        });
                        ui.add_space(8.0);
                        let mut p_val = pos as f32;
                        let max_d = (dur as f32).max(1.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(fmt_time(pos)).monospace().small().color(TEXT_SECONDARY));
                            if ui
                                .add(
                                    egui::Slider::new(&mut p_val, 0.0..=max_d)
                                        .show_value(false),
                                )
                                .changed()
                            {
                                player.seek(p_val as f64);
                            }
                            ui.label(egui::RichText::new(fmt_time(dur)).monospace().small().color(TEXT_SECONDARY));
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                if ui.button("⏮").clicked() {
                                    player.prev(settings);
                                }
                                if pill_button(ui, if playing { "Pause" } else { "Play" }, true)
                                    .clicked()
                                {
                                    player.toggle(settings);
                                }
                                if ui.button("⏭").clicked() {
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
                            96.0,
                            playing,
                        );
                    }
                });
        },
    );
}
