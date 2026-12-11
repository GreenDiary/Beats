//! Pure-black AMOLED visuals: 5 monochrome+red visualizers, EBU R128 Analyzer Card,
//! Beats Vinyl Hero (echoing your turntable logo), and Click-to-Seek Synced Lyrics.
use crate::audio::analyzer::{SharedAnalyzer, SpectrumAnalyzer};
use crate::audio::decoder::StreamFormat;
use crate::library::db::Track;
use crate::library::lyrics::Lyrics;
use crate::ui::style::{
    ACCENT_RED, ACCENT_WHITE, BG_BLACK, BORDER_HAIRLINE, SURFACE_CARD, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY,
};
use egui::{pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Stroke, Ui};
use std::f32::consts::TAU;

pub const VISUALIZER_STYLES: &[(&str, &str)] = &[
    ("bars", "Bars"),
    ("mirror", "Mirror"),
    ("flow", "Flow"),
    ("radial", "Radial"),
    ("scope", "Scope"),
];

pub struct VisualizerWidget {
    fft: SpectrumAnalyzer,
    smooth: Vec<f32>,
    peaks: Vec<f32>,
}

impl VisualizerWidget {
    pub fn new() -> Self {
        Self {
            fft: SpectrumAnalyzer::new(),
            smooth: Vec::new(),
            peaks: Vec::new(),
        }
    }

    pub fn paint(
        &mut self,
        ui: &mut Ui,
        analyzer: &SharedAnalyzer,
        style_key: &str,
        bands: usize,
        height: f32,
        playing: bool,
    ) {
        let desired = vec2(ui.available_width(), height);
        let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
        let painter = ui.painter_at(rect);

        painter.rect_filled(rect, Rounding::same(10.0), BG_BLACK);
        painter.rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, BORDER_HAIRLINE));

        let sr = analyzer.sample_rate.lock().map(|g| *g).unwrap_or(44100);
        let (raw_bands, waveform) = if let Ok(ring) = analyzer.ring.lock() {
            (
                self.fft.compute_bands(&ring, sr, bands),
                ring.latest(256),
            )
        } else {
            (vec![0.0; bands], vec![[0.0; 2]; 256])
        };

        if self.smooth.len() != raw_bands.len() {
            self.smooth = vec![0.0; raw_bands.len()];
            self.peaks = vec![0.0; raw_bands.len()];
        }
        for i in 0..raw_bands.len() {
            let target = if playing { raw_bands[i] } else { 0.0 };
            let alpha = if target > self.smooth[i] { 0.45 } else { 0.16 };
            self.smooth[i] += (target - self.smooth[i]) * alpha;
            if self.smooth[i] > self.peaks[i] {
                self.peaks[i] = self.smooth[i];
            } else {
                self.peaks[i] = (self.peaks[i] - 0.012).max(0.0);
            }
        }

        let inner = rect.shrink(10.0);
        match style_key {
            "mirror" => paint_mirror(&painter, inner, &self.smooth),
            "flow" => paint_flow(&painter, inner, &self.smooth),
            "radial" => paint_radial(&painter, inner, &self.smooth),
            "scope" => paint_scope(&painter, inner, &waveform),
            _ => paint_bars(&painter, inner, &self.smooth, &self.peaks),
        }
    }
}

fn paint_bars(painter: &egui::Painter, rect: Rect, vals: &[f32], peaks: &[f32]) {
    let n = vals.len().max(1);
    let step = rect.width() / n as f32;
    let bar_w = (step * 0.65).max(2.0);
    for (i, (&v, &pk)) in vals.iter().zip(peaks.iter()).enumerate() {
        let x = rect.left() + i as f32 * step + (step - bar_w) * 0.5;
        let h = (v * rect.height()).max(2.0);
        let bar = Rect::from_min_max(pos2(x, rect.bottom() - h), pos2(x + bar_w, rect.bottom()));
        painter.rect_filled(bar, Rounding::same(1.5), ACCENT_WHITE);
        let py = rect.bottom() - (pk * rect.height()).max(2.0) - 2.0;
        let dot_color = if pk > 0.82 { ACCENT_RED } else { TEXT_SECONDARY };
        painter.rect_filled(
            Rect::from_min_max(pos2(x, py - 2.0), pos2(x + bar_w, py)),
            Rounding::same(1.0),
            dot_color,
        );
    }
}

fn paint_mirror(painter: &egui::Painter, rect: Rect, vals: &[f32]) {
    let n = vals.len().max(1);
    let step = rect.width() / n as f32;
    let bar_w = (step * 0.6).max(2.0);
    let cy = rect.center().y;
    let half = rect.height() * 0.48;
    for (i, &v) in vals.iter().enumerate() {
        let x = rect.left() + i as f32 * step + (step - bar_w) * 0.5;
        let h = (v * half).max(1.5);
        let top = Rect::from_min_max(pos2(x, cy - h), pos2(x + bar_w, cy - 1.0));
        let bot = Rect::from_min_max(pos2(x, cy + 1.0), pos2(x + bar_w, cy + h));
        painter.rect_filled(top, Rounding::same(1.5), ACCENT_WHITE);
        painter.rect_filled(bot, Rounding::same(1.5), Color32::from_gray(95));
    }
}

fn paint_flow(painter: &egui::Painter, rect: Rect, vals: &[f32]) {
    if vals.len() < 2 {
        return;
    }
    let pts: Vec<Pos2> = vals
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let t = i as f32 / (vals.len() - 1) as f32;
            pos2(rect.left() + t * rect.width(), rect.bottom() - v * rect.height())
        })
        .collect();
    painter.add(egui::Shape::line(pts, Stroke::new(2.0_f32, ACCENT_WHITE)));
}

fn paint_radial(painter: &egui::Painter, rect: Rect, vals: &[f32]) {
    let c = rect.center();
    let r_base = rect.height().min(rect.width()) * 0.24;
    let r_max = rect.height().min(rect.width()) * 0.22;
    painter.circle_stroke(c, r_base, Stroke::new(1.0_f32, BORDER_HAIRLINE));
    painter.circle_filled(c, 4.0, ACCENT_RED);
    let n = vals.len().max(1);
    for (i, &v) in vals.iter().enumerate() {
        let ang = (i as f32 / n as f32) * TAU - std::f32::consts::FRAC_PI_2;
        let p0 = pos2(c.x + ang.cos() * r_base, c.y + ang.sin() * r_base);
        let len = r_base + v * r_max;
        let p1 = pos2(c.x + ang.cos() * len, c.y + ang.sin() * len);
        let col = if v > 0.8 { ACCENT_RED } else { ACCENT_WHITE };
        painter.line_segment([p0, p1], Stroke::new(2.0_f32, col));
    }
}

fn paint_scope(painter: &egui::Painter, rect: Rect, wave: &[[f32; 2]]) {
    if wave.len() < 2 {
        return;
    }
    let cy = rect.center().y;
    let amp = rect.height() * 0.45;
    painter.line_segment(
        [pos2(rect.left(), cy), pos2(rect.right(), cy)],
        Stroke::new(1.0_f32, BORDER_HAIRLINE),
    );
    let pts: Vec<Pos2> = wave
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let t = i as f32 / (wave.len() - 1) as f32;
            let s = ((f[0] + f[1]) * 0.5).clamp(-1.0, 1.0);
            pos2(rect.left() + t * rect.width(), cy - s * amp)
        })
        .collect();
    painter.add(egui::Shape::line(pts, Stroke::new(1.8_f32, ACCENT_WHITE)));
}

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
        // Subtle red live-playing dot in bottom-right corner
        if playing {
            p.circle_filled(pos2(art_rect.right() - 12.0, art_rect.bottom() - 12.0), 5.0, ACCENT_RED);
        }
    } else {
        // Minimalist Nothing/Beats turntable graphic
        p.circle_filled(c, r, ACCENT_WHITE);
        p.circle_filled(c, r * 0.34, BG_BLACK);
        p.circle_filled(c, r * 0.11, ACCENT_RED);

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
pub fn show_lyrics_view(
    ui: &mut Ui,
    lyrics: &Lyrics,
    loading: bool,
    pos_sec: f64,
    offset_sec: f32,
    font_size: f32,
    align_center: bool,
    on_open_search: &mut bool,
) -> Option<f64> {
    let mut seek_to = None;
    ui.horizontal(|ui| {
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
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Search online").clicked() {
                *on_open_search = true;
            }
        });
    });
    ui.add_space(8.0);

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
        .show(ui, |ui| {
            if lyrics.is_synced() {
                for (i, line) in lyrics.synced.iter().enumerate() {
                    let is_act = active == Some(i);
                    let col = if is_act { ACCENT_WHITE } else { TEXT_MUTED };
                    let sz = if is_act { font_size } else { (font_size * 0.82).max(14.0) };
                    let txt = if line.text.is_empty() { "· · ·" } else { &line.text };
                    let rt = egui::RichText::new(txt).size(sz).color(col);
                    let rt = if is_act { rt.strong() } else { rt };

                    let resp = if align_center {
                        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(rt).sense(Sense::click()).wrap())
                        })
                        .inner
                    } else {
                        ui.add(egui::Label::new(rt).sense(Sense::click()).wrap())
                    };
                    if resp.clicked() {
                        seek_to = Some((line.time - offset_sec as f64).max(0.0));
                    }
                    if is_act {
                        resp.scroll_to_me(Some(egui::Align::Center));
                    }
                    ui.add_space(8.0);
                }
            } else {
                for line in lyrics.plain.lines() {
                    let rt = egui::RichText::new(line)
                        .size((font_size * 0.85).max(15.0))
                        .color(TEXT_PRIMARY);
                    if align_center {
                        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                            ui.label(rt);
                        });
                    } else {
                        ui.label(rt);
                    }
                    ui.add_space(4.0);
                }
            }
        });
    seek_to
}

/// Interactive 10-band EQ magnitude response curve painted in pure monochrome + white line.
pub fn paint_eq_curve(ui: &mut Ui, gains: &[f32; 10], preamp: f32, bass: f32) {
    let desired = vec2(ui.available_width(), 120.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, Rounding::same(10.0), BG_BLACK);
    p.rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, BORDER_HAIRLINE));

    let inner = rect.shrink2(vec2(14.0, 12.0));
    let cy = inner.center().y;
    // 0 dB centerline & ±6 dB guide lines
    p.line_segment(
        [pos2(inner.left(), cy), pos2(inner.right(), cy)],
        Stroke::new(1.0_f32, Color32::from_gray(45)),
    );
    for db in [-6.0_f32, 6.0] {
        let y = cy - (db / 15.0) * (inner.height() * 0.5);
        p.line_segment(
            [pos2(inner.left(), y), pos2(inner.right(), y)],
            Stroke::new(1.0_f32, Color32::from_gray(24)),
        );
    }

    let resp = crate::audio::dsp::eq_response(gains, preamp, bass, 48000.0, 120);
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
    p.add(egui::Shape::line(pts, Stroke::new(2.0_f32, ACCENT_WHITE)));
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
