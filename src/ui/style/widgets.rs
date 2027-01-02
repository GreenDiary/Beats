//! Core UI widgets: pills, chips, toggles, liquid-glass capsules, sidebar nav, and sliders.

use super::*;
use egui::{
    epaint::{Mesh, Vertex, WHITE_UV},
    pos2, vec2, Color32, FontId, Rect, Response, Rounding, Sense, Stroke, Ui,
};

/// Borderless Spotify-style pill button: solid white + black text when active, #2A2A2A + white text otherwise.
pub fn pill_button(ui: &mut Ui, text: &str, active: bool) -> Response {
    let (fill, fg) = if active {
        (ACCENT_WHITE, BG_BLACK)
    } else {
        (Color32::from_rgba_unmultiplied(255, 255, 255, 22), TEXT_PRIMARY)
    };
    let btn = egui::Button::new(egui::RichText::new(text).color(fg).strong())
        .fill(fill)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(999.0));
    ui.add(btn)
}

/// Uniform header action pill button: identical height, min width, and fill for every button
/// in a track-list or playlist header. Active toggles (e.g. Shuffle) use green text;
/// destructive actions (e.g. Delete) tint red on hover only.
pub fn header_action_button(ui: &mut Ui, label: &str, active: bool, destructive: bool) -> Response {
    let font = FontId::proportional(13.0);
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font.clone(), TEXT_PRIMARY));
    let w = (galley.size().x + 28.0_f32).max(76.0_f32);
    let h = 30.0_f32;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let (fill, fg) = if resp.hovered() && destructive {
        (ACCENT_RED, ACCENT_WHITE)
    } else if resp.hovered() {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, 38),
            if active { ACCENT_GREEN } else { ACCENT_WHITE },
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, 22),
            if active { ACCENT_GREEN } else { TEXT_PRIMARY },
        )
    };
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(999.0), fill);
    p.text(rect.center(), egui::Align2::CENTER_CENTER, label, font, fg);
    resp
}

/// Borderless compact selectable chip.
pub fn chip_button(ui: &mut Ui, text: &str, selected: bool) -> Response {
    let (fill, fg) = if selected {
        (ACCENT_WHITE, BG_BLACK)
    } else {
        (SURFACE_PILL, TEXT_SECONDARY)
    };
    let btn = egui::Button::new(egui::RichText::new(text).small().color(fg).strong())
        .fill(fill)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(999.0));
    ui.add(btn)
}

/// Borderless pill-shaped toggle switch matching Beats's tonal palette (#1ED760 green when active).
pub fn beats_toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let desired = vec2(38.0, 20.0);
    let enabled = ui.is_enabled();
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, mut resp) = ui.allocate_exact_size(desired, sense);
    if enabled && resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, *on, ""));
    let how_on = ui.ctx().animate_bool(resp.id, *on);
    let radius = rect.height() * 0.5;
    let track_col = if !enabled {
        Color32::from_rgb(42, 42, 42)
    } else if *on {
        if resp.hovered() {
            Color32::from_rgb(45, 226, 108)
        } else {
            ACCENT_GREEN
        }
    } else if resp.hovered() {
        Color32::from_rgb(68, 68, 68)
    } else {
        Color32::from_rgb(54, 54, 54)
    };
    let thumb_col = if !enabled {
        Color32::from_rgb(130, 130, 130)
    } else if *on || resp.hovered() {
        ACCENT_WHITE
    } else {
        Color32::from_rgb(214, 214, 214)
    };
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(radius), track_col);
    let cx = (rect.left() + radius) + how_on * ((rect.right() - radius) - (rect.left() + radius));
    p.circle_filled(pos2(cx, rect.center().y), radius - 3.0, thumb_col);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Spotify-style audio-reactive 3-bar vibrant green playing indicator.
pub fn paint_playing_bars(ui: &mut Ui, radius: f32, levels: [f32; 3]) {
    let h = (radius * 3.0).clamp(10.0, 14.0);
    let w = (h * 0.92).max(10.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w + 2.0, h + 2.0), Sense::hover());
    let p = ui.painter();
    let bw = (w * 0.22).max(2.0);
    let gap = (w - bw * 3.0) * 0.5;
    let base_y = rect.bottom() - 1.0;
    for (idx, &frac) in levels.iter().enumerate() {
        let bh = (h * frac.clamp(0.16, 1.0)).max(2.0);
        let x0 = rect.left() + 1.0 + idx as f32 * (bw + gap);
        let r = Rect::from_min_max(pos2(x0, base_y - bh), pos2(x0 + bw, base_y));
        p.rect_filled(r, Rounding::same(1.0), ACCENT_GREEN);
    }
}

/// Paint a crisp modern sans-serif section heading.
pub fn paint_nothing_text(ui: &mut Ui, text: &str, height_px: f32, color: Color32) {
    ui.label(
        egui::RichText::new(text)
            .size((height_px * 1.28).clamp(15.0, 28.0))
            .strong()
            .color(color),
    );
}

/// Paint a deep, glossy Obsidian Liquid Glass capsule pill matching Beats Android's bottom nav:
/// rich smoked-obsidian vertical gradient (zero milky haze) with a sub-pixel anti-aliased
/// specular rim border.
pub fn paint_liquid_glass_pill(painter: &egui::Painter, rect: Rect, active: bool) {
    let w = rect.width();
    let h = rect.height();
    if w <= 2.0 || h <= 2.0 {
        return;
    }
    let r = (h * 0.5).min(w * 0.5);
    let lerp_f = |a: f32, b: f32, u: f32| -> f32 { a + (b - a) * u.clamp(0.0, 1.0) };
    let sample_stops = |t: f32, stops: &[(f32, [f32; 4])]| -> Color32 {
        let t = t.clamp(0.0, 1.0);
        for w_pair in stops.windows(2) {
            let (t0, c0) = w_pair[0];
            let (t1, c1) = w_pair[1];
            if t <= t1 {
                let u = if (t1 - t0).abs() > 1e-5 { (t - t0) / (t1 - t0) } else { 0.0 };
                return Color32::from_rgba_unmultiplied(
                    lerp_f(c0[0], c1[0], u).round().clamp(0.0, 255.0) as u8,
                    lerp_f(c0[1], c1[1], u).round().clamp(0.0, 255.0) as u8,
                    lerp_f(c0[2], c1[2], u).round().clamp(0.0, 255.0) as u8,
                    lerp_f(c0[3], c1[3], u).round().clamp(0.0, 255.0) as u8,
                );
            }
        }
        let c = stops.last().unwrap().1;
        Color32::from_rgba_unmultiplied(c[0] as u8, c[1] as u8, c[2] as u8, c[3] as u8)
    };

    // 1. Native anti-aliased obsidian base silhouette so the capsule edge is razor-smooth
    let base_col = if active {
        Color32::from_rgb(24, 24, 26)
    } else {
        Color32::from_rgba_unmultiplied(20, 20, 22, 165)
    };
    painter.rect_filled(rect, Rounding::same(r), base_col);

    // 2. Exact Android BeatsBottomNav vertical gradient (0x36FFFFFF @ 0.0 -> 0x18FFFFFF @ 0.48 -> 0x24FFFFFF @ 1.0 over VoidBlack)
    let fill_rect = rect.shrink(0.5);
    let fh = fill_rect.height().max(1.0);
    let fr = (r - 0.5).max(0.5);
    let active_fill: [(f32, [f32; 4]); 3] = [
        (0.00, [54.0, 54.0, 56.0, 255.0]),
        (0.48, [24.0, 24.0, 26.0, 255.0]),
        (1.00, [36.0, 36.0, 38.0, 255.0]),
    ];
    let hover_fill: [(f32, [f32; 4]); 3] = [
        (0.00, [46.0, 46.0, 49.0, 185.0]),
        (0.48, [20.0, 20.0, 22.0, 165.0]),
        (1.00, [28.0, 28.0, 30.0, 175.0]),
    ];
    const SLICES: usize = 32;
    let mut fill_mesh = Mesh::default();
    for k in 0..=SLICES {
        let frac = 0.5 * (1.0 - (std::f32::consts::PI * (k as f32) / (SLICES as f32)).cos());
        let y = fill_rect.top() + frac * fh;
        let dx = if y < fill_rect.top() + fr {
            let dy = (fill_rect.top() + fr) - y;
            fr - (fr * fr - dy * dy).max(0.0).sqrt()
        } else if y > fill_rect.bottom() - fr {
            let dy = y - (fill_rect.bottom() - fr);
            fr - (fr * fr - dy * dy).max(0.0).sqrt()
        } else {
            0.0
        };
        let x_l = (fill_rect.left() + dx).min(fill_rect.center().x);
        let x_r = (fill_rect.right() - dx).max(fill_rect.center().x);
        let col = if active {
            sample_stops(frac, &active_fill)
        } else {
            sample_stops(frac, &hover_fill)
        };
        fill_mesh.vertices.push(Vertex { pos: pos2(x_l, y), uv: WHITE_UV, color: col });
        fill_mesh.vertices.push(Vertex { pos: pos2(x_r, y), uv: WHITE_UV, color: col });
        if k > 0 {
            let base = ((k - 1) * 2) as u32;
            fill_mesh.add_triangle(base, base + 1, base + 3);
            fill_mesh.add_triangle(base, base + 3, base + 2);
        }
    }
    painter.add(egui::Shape::mesh(fill_mesh));

    // 3. Exact Android 1px specular vertical-gradient rim (0x66FFFFFF @ 0.0 -> 0x1CFFFFFF @ 0.55 -> 0x3DFFFFFF @ 1.0)
    let rim_stops: [(f32, [f32; 4]); 3] = if active {
        [
            (0.00, [255.0, 255.0, 255.0, 102.0]),
            (0.55, [255.0, 255.0, 255.0, 28.0]),
            (1.00, [255.0, 255.0, 255.0, 61.0]),
        ]
    } else {
        [
            (0.00, [255.0, 255.0, 255.0, 51.0]),
            (0.55, [255.0, 255.0, 255.0, 14.0]),
            (1.00, [255.0, 255.0, 255.0, 30.0]),
        ]
    };
    let inner = rect.shrink(0.5);
    let cr = (r - 0.5).max(0.5);
    const ARC_STEPS: usize = 20;
    let corners = [
        (pos2(inner.right() - cr, inner.top() + cr), -std::f32::consts::FRAC_PI_2, 0.0_f32),
        (pos2(inner.right() - cr, inner.bottom() - cr), 0.0_f32, std::f32::consts::FRAC_PI_2),
        (pos2(inner.left() + cr, inner.bottom() - cr), std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
        (pos2(inner.left() + cr, inner.top() + cr), std::f32::consts::PI, std::f32::consts::PI * 1.5),
    ];
    let mut rim_mesh = Mesh::default();
    let mut ring_count: u32 = 0;
    let feather = 0.75_f32;
    for &(center, a_start, a_end) in &corners {
        for s in 0..=ARC_STEPS {
            let a = a_start + (a_end - a_start) * (s as f32 / ARC_STEPS as f32);
            let (sin_a, cos_a) = a.sin_cos();
            let px = center.x + cr * cos_a;
            let py = center.y + cr * sin_a;
            let t = ((py - rect.top()) / h).clamp(0.0, 1.0);
            let col = sample_stops(t, &rim_stops);
            rim_mesh.vertices.push(Vertex {
                pos: pos2(px + feather * cos_a, py + feather * sin_a),
                uv: WHITE_UV,
                color: Color32::TRANSPARENT,
            });
            rim_mesh.vertices.push(Vertex {
                pos: pos2(px, py),
                uv: WHITE_UV,
                color: col,
            });
            rim_mesh.vertices.push(Vertex {
                pos: pos2(px - feather * cos_a, py - feather * sin_a),
                uv: WHITE_UV,
                color: Color32::TRANSPARENT,
            });
            ring_count += 1;
        }
    }
    for i in 0..ring_count {
        let j = (i + 1) % ring_count;
        let i0 = i * 3;
        let j0 = j * 3;
        // Outer feather quad
        rim_mesh.add_triangle(i0, j0, j0 + 1);
        rim_mesh.add_triangle(i0, j0 + 1, i0 + 1);
        // Inner feather quad
        rim_mesh.add_triangle(i0 + 1, j0 + 1, j0 + 2);
        rim_mesh.add_triangle(i0 + 1, j0 + 2, i0 + 2);
    }
    painter.add(egui::Shape::mesh(rim_mesh));
}

/// Liquid Glass capsule sidebar navigation button (matching Beats Android bottom nav glass pill)
/// supporting both expanded and icon-only collapsed modes.
pub fn nothing_nav_button(
    ui: &mut Ui,
    label: &str,
    active: bool,
    compact: bool,
    icon: Option<(&egui::TextureHandle, SidebarIcon)>,
) -> Response {
    let avail_w = ui.available_width();
    if compact {
        let h = 36.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(avail_w, h), Sense::click());
        let fg = if active || resp.hovered() {
            ACCENT_WHITE
        } else {
            TEXT_SECONDARY
        };
        let p = ui.painter();
        if active {
            paint_liquid_glass_pill(p, rect, true);
        } else if resp.hovered() {
            paint_liquid_glass_pill(p, rect, false);
        }
        if let Some((sheet, ic)) = icon {
            let idx = ic as usize;
            let u0 = idx as f32 / SIDEBAR_ICON_COUNT as f32;
            let u1 = (idx + 1) as f32 / SIDEBAR_ICON_COUNT as f32;
            let icon_rect = Rect::from_center_size(rect.center(), vec2(18.0, 18.0));
            p.image(
                sheet.id(),
                icon_rect,
                Rect::from_min_max(pos2(u0, 0.0), pos2(u1, 1.0)),
                if active { ACCENT_WHITE } else { fg },
            );
        } else {
            let ch = label.chars().next().unwrap_or('♪').to_ascii_uppercase().to_string();
            p.text(rect.center(), egui::Align2::CENTER_CENTER, ch, FontId::proportional(13.0), fg);
        }
        return resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(label);
    }

    // Expanded sidebar: uniform-width Obsidian Liquid Glass capsule across all items
    // with PNG icon + label centered together inside the pill.
    let h = 32.0_f32;
    let pad_x = 12.0_f32;
    let icon_size = 15.0_f32;
    let icon_gap = 7.0_f32;
    let icon_block = if icon.is_some() { icon_size + icon_gap } else { 0.0 };
    let pill_w = (avail_w - 4.0).max(36.0);
    let font = FontId::proportional(13.2);
    let max_text_w = (pill_w - pad_x * 2.0 - icon_block).max(24.0);
    let mut display = label.to_string();
    let mut truncated = false;
    let mut final_text_w = ui.painter().layout_no_wrap(display.clone(), font.clone(), ACCENT_WHITE).size().x;
    if final_text_w > max_text_w {
        truncated = true;
        let mut raw = label.to_string();
        while raw.chars().count() > 1 {
            raw.pop();
            let candidate = format!("{raw}\u{2026}");
            let cw = ui.painter().layout_no_wrap(candidate.clone(), font.clone(), ACCENT_WHITE).size().x;
            display = candidate;
            final_text_w = cw;
            if cw <= max_text_w {
                break;
            }
        }
    }
    let (rect, resp) = ui.allocate_exact_size(vec2(pill_w, h), Sense::click());
    let fg = if active || resp.hovered() {
        ACCENT_WHITE
    } else {
        TEXT_SECONDARY
    };
    let p = ui.painter();
    if active {
        paint_liquid_glass_pill(p, rect, true);
    } else if resp.hovered() {
        paint_liquid_glass_pill(p, rect, false);
    }
    let pc = ui.painter_at(rect);
    if let Some((sheet, ic)) = icon {
        let group_w = icon_size + icon_gap + final_text_w;
        let start_x = (rect.center().x - group_w * 0.5).max(rect.left() + pad_x * 0.5);
        let idx = ic as usize;
        let u0 = idx as f32 / SIDEBAR_ICON_COUNT as f32;
        let u1 = (idx + 1) as f32 / SIDEBAR_ICON_COUNT as f32;
        let icon_rect = Rect::from_center_size(
            pos2(start_x + icon_size * 0.5, rect.center().y),
            vec2(icon_size, icon_size),
        );
        pc.image(
            sheet.id(),
            icon_rect,
            Rect::from_min_max(pos2(u0, 0.0), pos2(u1, 1.0)),
            if active { ACCENT_WHITE } else { fg },
        );
        pc.text(
            pos2(start_x + icon_size + icon_gap, rect.center().y),
            egui::Align2::LEFT_CENTER,
            display,
            font,
            fg,
        );
    } else {
        pc.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            display,
            font,
            fg,
        );
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if truncated { resp.on_hover_text(label) } else { resp }
}

/// Clean borderless Spotify-style horizontal slider: #4D4D4D rail + white bar turning #1ED760 green on hover/drag.
pub fn beats_slider(
    ui: &mut Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    width: f32,
) -> Response {
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(1e-6);
    let height = 20.0_f32;
    let enabled = ui.is_enabled();
    let sense = if enabled { Sense::click_and_drag() } else { Sense::hover() };
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width.max(40.0), height), sense);

    let pad = 4.0_f32;
    let rail_left = rect.left() + pad;
    let rail_right = rect.right() - pad;
    let rail_w = (rail_right - rail_left).max(1.0);

    if enabled && (resp.dragged() || resp.clicked()) {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - rail_left) / rail_w).clamp(0.0, 1.0);
            let new_val = min + t * span;
            if (new_val - *value).abs() > 1e-5 {
                *value = new_val;
                resp.mark_changed();
            }
        }
    }

    let t = ((*value - min) / span).clamp(0.0, 1.0);
    let cy = rect.center().y;
    let fill_x = rail_left + t * rail_w;
    let active = enabled && (resp.hovered() || resp.dragged());
    let half_h = if active { 2.6 } else { 2.0 };
    let fill_col = if !enabled {
        Color32::from_rgb(96, 96, 96)
    } else if active {
        ACCENT_GREEN
    } else {
        ACCENT_WHITE
    };
    let p = ui.painter();

    let rail_rect = Rect::from_min_max(pos2(rail_left, cy - half_h), pos2(rail_right, cy + half_h));
    p.rect_filled(rail_rect, Rounding::same(half_h), TRACK_RAIL);

    if fill_x > rail_left + 0.5 {
        let fill_rect = Rect::from_min_max(pos2(rail_left, cy - half_h), pos2(fill_x, cy + half_h));
        p.rect_filled(fill_rect, Rounding::same(half_h), fill_col);
    }

    resp
}

/// Clean borderless vertical slider for the 10-band Equalizer: #4D4D4D rail + white/green center-anchored bar.
pub fn beats_vslider(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, height: f32) -> Response {
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(1e-6);
    let width = 24.0_f32;
    let enabled = ui.is_enabled();
    let sense = if enabled { Sense::click_and_drag() } else { Sense::hover() };
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, height.max(60.0)), sense);

    let pad = 6.0_f32;
    let top = rect.top() + pad;
    let bottom = rect.bottom() - pad;
    let rail_h = (bottom - top).max(1.0);

    if enabled && (resp.dragged() || resp.clicked()) {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = (1.0 - (pos.y - top) / rail_h).clamp(0.0, 1.0);
            let new_val = min + t * span;
            if (new_val - *value).abs() > 1e-4 {
                *value = new_val;
                resp.mark_changed();
            }
        }
    }

    let t = ((*value - min) / span).clamp(0.0, 1.0);
    let cx = rect.center().x;
    let val_y = bottom - t * rail_h;
    let zero_t = ((0.0 - min) / span).clamp(0.0, 1.0);
    let zero_y = bottom - zero_t * rail_h;
    let active = enabled && (resp.hovered() || resp.dragged());
    let half_w = if active { 3.0 } else { 2.3 };
    let fill_col = if !enabled {
        Color32::from_rgb(96, 96, 96)
    } else if active {
        ACCENT_GREEN
    } else {
        ACCENT_WHITE
    };
    let p = ui.painter();

    let rail_rect = Rect::from_min_max(pos2(cx - half_w, top), pos2(cx + half_w, bottom));
    p.rect_filled(rail_rect, Rounding::same(half_w), TRACK_RAIL);

    let f_top = val_y.min(zero_y);
    let f_bot = val_y.max(zero_y);
    if (f_bot - f_top) > 0.5 {
        p.rect_filled(
            Rect::from_min_max(pos2(cx - half_w, f_top), pos2(cx + half_w, f_bot)),
            Rounding::same(half_w),
            fill_col,
        );
    } else {
        p.rect_filled(
            Rect::from_min_max(pos2(cx - half_w - 1.0, zero_y - 1.0), pos2(cx + half_w + 1.0, zero_y + 1.0)),
            Rounding::same(1.0),
            fill_col,
        );
    }

    resp
}
