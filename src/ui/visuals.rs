//! Pure-black AMOLED visuals: EBU R128 Analyzer Card, 10-band EQ curve,
//! Beats Vinyl Hero (echoing your turntable logo), and Click-to-Seek Synced Lyrics.
use crate::audio::analyzer::{SharedAnalyzer, SpectrumAnalyzer};
use crate::audio::decoder::StreamFormat;
use crate::library::db::Track;
use crate::library::lyrics::Lyrics;
use crate::ui::shaper::ShapedTextCache;
use crate::ui::style::{
    ACCENT_RED, ACCENT_WHITE, BG_BLACK, BORDER_HAIRLINE, SURFACE_CARD, SURFACE_PLAYING_ROW,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use egui::{pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Stroke, Ui};

/// Real-time EBU R128 + Signal Format Analyzer Card.
pub fn show_analyzer_card(
    ui: &mut Ui,
    analyzer: &SharedAnalyzer,
    fft: &SpectrumAnalyzer,
    fmt: &StreamFormat,
    track: Option<&Track>,
) {
    crate::ui::style::card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("SIGNAL ANALYZER").monospace().small().color(TEXT_SECONDARY));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let badge = if fmt.lossless {
                    if fmt.sample_rate > 48000 || fmt.bit_depth > 16 {
                        "HI-RES LOSSLESS"
                    } else {
                        "LOSSLESS"
                    }
                } else {
                    "LOSSY"
                };
                ui.label(
                    egui::RichText::new(badge)
                        .monospace()
                        .small()
                        .color(if fmt.lossless { ACCENT_WHITE } else { TEXT_SECONDARY }),
                );
            });
        });
        ui.add_space(6.0);

        let sr_khz = fmt.sample_rate as f32 / 1000.0;
        let codec_line = format!(
            "{}  ·  {:.1} kHz  ·  {}-bit  ·  {} ch",
            if fmt.codec.is_empty() { "—" } else { &fmt.codec },
            sr_khz,
            if fmt.bit_depth > 0 { fmt.bit_depth } else { 16 },
            if fmt.channels > 0 { fmt.channels } else { 2 },
        );
        ui.label(egui::RichText::new(codec_line).monospace().color(TEXT_PRIMARY));
        ui.add_space(6.0);

        let (rms_db, pk_db) = analyzer
            .ring
            .lock()
            .map(|r| fft.levels(&r))
            .unwrap_or(([-90.0; 2], [-90.0; 2]));

        let (mom, short, integ, peak, dr) = analyzer
            .loudness
            .lock()
            .map(|l| (l.momentary, l.short_term, l.integrated(), l.peak_db(), l.dr()))
            .unwrap_or((-70.0, -70.0, None, None, None));

        // L / R level bars
        for (ch, label) in [(0, "L"), (1, "R")] {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(label).monospace().small().color(TEXT_SECONDARY));
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 48.0, 8.0), Sense::hover());
                let p = ui.painter_at(rect);
                p.rect_filled(rect, Rounding::same(2.0), BG_BLACK);
                let norm = ((rms_db[ch] + 60.0) / 60.0).clamp(0.0, 1.0);
                let fill_w = rect.width() * norm;
                let fill_col = if pk_db[ch] > -1.0 { ACCENT_RED } else { ACCENT_WHITE };
                p.rect_filled(
                    Rect::from_min_size(rect.min, vec2(fill_w, rect.height())),
                    Rounding::same(2.0),
                    fill_col,
                );
                ui.label(
                    egui::RichText::new(format!("{:.1}", rms_db[ch].max(-60.0)))
                        .monospace()
                        .small()
                        .color(TEXT_SECONDARY),
                );
            });
        }

        ui.add_space(6.0);
        let integ_v = integ.or_else(|| track.and_then(|t| t.lufs));
        let dr_v = dr.or_else(|| track.and_then(|t| t.dr));
        let pk_v = peak.or_else(|| track.and_then(|t| t.peak));

        egui::Grid::new("analyzer_metrics")
            .num_columns(3)
            .spacing([14.0, 4.0])
            .show(ui, |ui| {
                ui.label(egui::RichText::new(format!("M  {mom:.1} LUFS")).monospace().small().color(TEXT_SECONDARY));
                ui.label(egui::RichText::new(format!("S  {short:.1} LUFS")).monospace().small().color(TEXT_SECONDARY));
                ui.label(
                    egui::RichText::new(match integ_v {
                        Some(v) => format!("I  {v:.1} LUFS"),
                        None => "I  — LUFS".into(),
                    })
                    .monospace()
                    .small()
                    .color(TEXT_PRIMARY),
                );
                ui.end_row();
                ui.label(
                    egui::RichText::new(match pk_v {
                        Some(v) => format!("PEAK  {v:.1} dB"),
                        None => "PEAK  — dB".into(),
                    })
                    .monospace()
                    .small()
                    .color(TEXT_SECONDARY),
                );
                ui.label(
                    egui::RichText::new(match dr_v {
                        Some(v) => format!("DR  {v:.1}"),
                        None => "DR  —".into(),
                    })
                    .monospace()
                    .small()
                    .color(TEXT_PRIMARY),
                );
                ui.end_row();
            });
    });
}

/// Spinning turntable / cover hero styled directly after the Beats logo.
pub fn paint_vinyl_hero(
    ui: &mut Ui,
    size: f32,
    art: Option<&egui::TextureHandle>,
    playing: bool,
    time_sec: f64,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let p = ui.painter_at(rect);
    let c = rect.center();
    let r = size * 0.44;

    p.rect_filled(rect, Rounding::same(20.0), SURFACE_CARD);
    p.rect_stroke(rect, Rounding::same(20.0), Stroke::new(1.0_f32, BORDER_HAIRLINE));

    if let Some(tex) = art {
        let art_rect = Rect::from_center_size(c, vec2(size * 0.86, size * 0.86));
        p.image(
            tex.id(),
            art_rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );

    } else {
        // Minimalist Nothing/Beats turntable graphic
        p.circle_filled(c, r, ACCENT_WHITE);
        p.circle_filled(c, r * 0.34, BG_BLACK);
        let d = (r * 0.22).max(6.0); p.rect_filled(Rect::from_center_size(c, vec2(d, d)), Rounding::same(2.2), ACCENT_RED);

        // Spinning groove marker
        let ang = if playing { (time_sec as f32) * 1.4 } else { 0.4 };
        let g0 = pos2(c.x + ang.cos() * r * 0.55, c.y + ang.sin() * r * 0.55);
        let g1 = pos2(c.x + ang.cos() * r * 0.82, c.y + ang.sin() * r * 0.82);
        p.line_segment([g0, g1], Stroke::new(2.0_f32, Color32::from_gray(225)));

        // Red tonearm on the right
        let pivot = pos2(rect.right() - size * 0.14, rect.top() + size * 0.20);
        p.circle_filled(pivot, size * 0.055, Color32::from_gray(70));
        let arm_end = pos2(pivot.x, rect.bottom() - size * 0.32);
        let tip = pos2(arm_end.x - size * 0.08, arm_end.y + size * 0.06);
        p.line_segment([pivot, arm_end], Stroke::new(3.0_f32, ACCENT_RED));
        p.line_segment([arm_end, tip], Stroke::new(3.0_f32, ACCENT_RED));
    }
}

/// Interactive click-to-seek synced lyrics viewer. Returns `Some(seek_sec)` when a line is clicked.
#[allow(clippy::too_many_arguments)]
pub fn show_lyrics_view(
    ui: &mut Ui,
    lyrics: &Lyrics,
    loading: bool,
    pos_sec: f64,
    offset_sec: f32,
    font_size: f32,
    align_center: bool,
    animated: bool,
    shaper: &mut ShapedTextCache,
) -> Option<f64> {
    let mut seek_to = None;
    ui.label(
        egui::RichText::new(if lyrics.source.is_empty() {
            "LYRICS".to_string()
        } else {
            format!("LYRICS · {}", lyrics.source.to_uppercase())
        })
        .monospace()
        .small()
        .color(TEXT_SECONDARY),
    );
    ui.add_space(4.0);

    if loading {
        ui.label(egui::RichText::new("Fetching lyrics…").color(TEXT_SECONDARY));
        return None;
    }

    if lyrics.is_empty() {
        ui.add_space(24.0);
        ui.label(egui::RichText::new("No lyrics found for this track.").color(TEXT_MUTED));
        return None;
    }

    let adj_pos = pos_sec + offset_sec as f64;
    let active = lyrics.active_index(adj_pos);

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .animated(animated)
        .show(ui, |ui| {
            if lyrics.is_synced() {
                for (i, line) in lyrics.synced.iter().enumerate() {
                    let is_act = active == Some(i);
                    let col = if is_act { ACCENT_WHITE } else { TEXT_MUTED };
                    let sz = if is_act { font_size } else { (font_size * 0.82).max(14.0) };
                    let txt = if line.text.is_empty() { "· · ·" } else { &line.text };
                    let resp = shaper.draw_line(ui, txt, sz, is_act, col, align_center, true);
                    if resp.clicked() {
                        seek_to = Some((line.time - offset_sec as f64).max(0.0));
                    }
                    if is_act {
                        resp.scroll_to_me(Some(egui::Align::Center));
                    }
                    ui.add_space(8.0);
                }
            } else {
                let plain_sz = (font_size * 0.85).max(15.0);
                for line in lyrics.plain.lines() {
                    if line.trim().is_empty() {
                        ui.add_space(plain_sz * 0.55);
                    } else {
                        shaper.draw_line(ui, line, plain_sz, false, TEXT_PRIMARY, align_center, false);
                    }
                    ui.add_space(4.0);
                }
            }
            if lyrics.source.eq_ignore_ascii_case("unison") || lyrics.source_url.is_some() {
                ui.add_space(16.0);
                ui.horizontal_wrapped(|ui| {
                    let song_url = lyrics
                        .source_url
                        .as_deref()
                        .unwrap_or("https://unison.betterlyrics.org");
                    ui.hyperlink_to(
                        egui::RichText::new("Lyrics from Unison")
                            .small()
                            .color(TEXT_MUTED),
                        song_url,
                    );
                    if let Some(ref name) = lyrics.submitter_name {
                        ui.label(
                            egui::RichText::new("· submitted by")
                                .small()
                                .color(TEXT_MUTED),
                        );
                        if let Some(ref curator_url) = lyrics.submitter_url {
                            ui.hyperlink_to(
                                egui::RichText::new(name)
                                    .small()
                                    .color(TEXT_SECONDARY),
                                curator_url,
                            );
                        } else {
                            ui.label(
                                egui::RichText::new(name)
                                    .small()
                                    .color(TEXT_SECONDARY),
                            );
                        }
                    }
                });
            }
        });
    seek_to
}

/// Interactive 10-band EQ magnitude response curve styled after Beats Android (#08080A canvas,
/// dashed 0 dB centerline, subtle queue-matched emerald area fill when enabled, crisp 2px curve).
pub fn paint_eq_curve(ui: &mut Ui, gains: &[f32; 10], preamp: f32, bass: f32, enabled: bool) {
    let desired = vec2(ui.available_width(), 96.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, Rounding::same(12.0), Color32::from_rgb(8, 8, 10));
    p.rect_stroke(
        rect,
        Rounding::same(12.0),
        Stroke::new(0.75_f32, Color32::from_rgba_premultiplied(22, 22, 22, 24)),
    );

    let inner = rect.shrink2(vec2(14.0, 12.0));
    if inner.width() <= 2.0 || inner.height() <= 2.0 {
        return;
    }
    let cy = inner.center().y;

    // Subtle ±6 dB guide lines
    for db in [-6.0_f32, 6.0] {
        let y = cy - (db / 15.0) * (inner.height() * 0.48);
        p.line_segment(
            [pos2(inner.left(), y), pos2(inner.right(), y)],
            Stroke::new(0.75_f32, Color32::from_rgba_premultiplied(16, 16, 16, 20)),
        );
    }

    // Dashed 0 dB centerline
    let dash_stroke = Stroke::new(1.0_f32, Color32::from_rgba_premultiplied(36, 36, 36, 44));
    let mut x = inner.left();
    while x < inner.right() {
        let x2 = (x + 6.0).min(inner.right());
        p.line_segment([pos2(x, cy), pos2(x2, cy)], dash_stroke);
        x += 12.0;
    }

    let resp = crate::audio::dsp::eq_response(gains, preamp, bass, 48000.0, 128);
    let pts: Vec<Pos2> = resp
        .iter()
        .enumerate()
        .map(|(i, &(_, db))| {
            let t = i as f32 / (resp.len() - 1).max(1) as f32;
            let clamped = (db as f32).clamp(-15.0, 15.0);
            let y = cy - (clamped / 15.0) * (inner.height() * 0.48);
            pos2(inner.left() + t * inner.width(), y)
        })
        .collect();

    // Subtle translucent area fill between response curve and 0 dB centerline
    let fill_col = if enabled {
        SURFACE_PLAYING_ROW
    } else {
        Color32::from_rgba_premultiplied(10, 10, 10, 14)
    };
    let mut mesh = egui::epaint::Mesh::default();
    let push_tri = |m: &mut egui::epaint::Mesh, a: Pos2, b: Pos2, c: Pos2| {
        let base = m.vertices.len() as u32;
        for pos in [a, b, c] {
            m.vertices.push(egui::epaint::Vertex {
                pos,
                uv: egui::epaint::WHITE_UV,
                color: fill_col,
            });
        }
        m.add_triangle(base, base + 1, base + 2);
    };
    for pair in pts.windows(2) {
        let p0 = pair[0];
        let p1 = pair[1];
        let b0 = pos2(p0.x, cy);
        let b1 = pos2(p1.x, cy);
        let d0 = p0.y - cy;
        let d1 = p1.y - cy;
        if d0.abs() < 0.25 && d1.abs() < 0.25 {
            continue;
        }
        if d0 * d1 < 0.0 {
            let frac = d0.abs() / (d0.abs() + d1.abs()).max(1e-6);
            let mid = pos2(p0.x + (p1.x - p0.x) * frac, cy);
            push_tri(&mut mesh, p0, mid, b0);
            push_tri(&mut mesh, mid, p1, b1);
        } else {
            push_tri(&mut mesh, p0, p1, b1);
            push_tri(&mut mesh, p0, b1, b0);
        }
    }
    if !mesh.indices.is_empty() {
        p.add(egui::Shape::mesh(mesh));
    }

    let line_col = if enabled {
        ACCENT_WHITE
    } else {
        Color32::from_rgb(102, 102, 102)
    };
    p.add(egui::Shape::line(pts, Stroke::new(2.0_f32, line_col)));
    p.text(
        pos2(inner.left() + 4.0, inner.top() + 2.0),
        Align2::LEFT_TOP,
        "+12 dB",
        FontId::monospace(10.0),
        TEXT_MUTED,
    );
    p.text(
        pos2(inner.left() + 4.0, inner.bottom() - 2.0),
        Align2::LEFT_BOTTOM,
        "-12 dB",
        FontId::monospace(10.0),
        TEXT_MUTED,
    );
}
