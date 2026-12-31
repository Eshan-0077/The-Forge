use crate::world::terrain::{
    snap_world_size_pow2, world_grid_and_scale, MAX_WORLD_SIZE_EXP, MIN_WORLD_SIZE_EXP,
};
use egui::{
    Align2, Color32, FontId, Margin, Pos2, Rect, Response, RichText, Rounding, Sense, Stroke, Ui,
    Vec2,
};

/// Visual tone for Minecraft-inspired beveled stone buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McButtonTone {
    /// Classic Minecraft menu stone (`#6E727D`, blue-tint hover)
    Stone,
    /// Minecraft emerald green primary CTA (`#3C8527`)
    Emerald,
    /// Active / selected blue-slate bevel (`#4B63A3`)
    Selected,
    /// Subtle destructive / reset red-slate (`#8B3A3A`)
    Danger,
}

/// Apply a clean, spacious Minecraft-inspired dark slate theme across the entire `egui` context.
pub fn apply_minecraft_theme(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();

    // Generous breathing room so panels never feel cramped or overwhelming
    style.spacing.item_spacing = egui::vec2(8.0, 7.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.window_margin = Margin::same(12.0);
    style.spacing.indent = 14.0;
    style.spacing.slider_width = 180.0;
    style.spacing.combo_width = 165.0;

    let mut v = egui::Visuals::dark();
    v.window_fill = Color32::from_rgb(28, 31, 38);
    v.panel_fill = Color32::from_rgb(23, 26, 32);
    v.faint_bg_color = Color32::from_rgb(34, 38, 47);
    v.extreme_bg_color = Color32::from_rgb(16, 18, 23);
    v.code_bg_color = Color32::from_rgb(19, 22, 28);

    v.window_rounding = Rounding::same(3.0);
    v.menu_rounding = Rounding::same(3.0);
    v.window_stroke = Stroke::new(1.5_f32, Color32::from_rgb(12, 14, 18));

    // Crisp Minecraft-style square-ish widgets
    let r = Rounding::same(2.0);
    v.widgets.noninteractive.rounding = r;
    v.widgets.noninteractive.bg_fill = Color32::from_rgb(32, 36, 44);
    v.widgets.noninteractive.weak_bg_fill = Color32::from_rgb(30, 34, 42);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(52, 57, 68));
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(218, 224, 234));

    v.widgets.inactive.rounding = r;
    v.widgets.inactive.bg_fill = Color32::from_rgb(76, 80, 91);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(54, 58, 68);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(22, 24, 30));
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(240, 243, 248));

    v.widgets.hovered.rounding = r;
    v.widgets.hovered.bg_fill = Color32::from_rgb(92, 114, 172);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(72, 92, 144);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(226, 236, 255));
    v.widgets.hovered.fg_stroke = Stroke::new(1.2_f32, Color32::WHITE);

    v.widgets.active.rounding = r;
    v.widgets.active.bg_fill = Color32::from_rgb(66, 138, 62);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(56, 118, 54);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(165, 240, 175));
    v.widgets.active.fg_stroke = Stroke::new(1.2_f32, Color32::WHITE);

    v.selection.bg_fill = Color32::from_rgb(62, 128, 72);
    v.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(150, 235, 165));

    style.visuals = v;
    ctx.set_style(style);
}

/// Paint a classic Minecraft 3D beveled stone box (dark pixel border + light top/left + deep bottom/right bevel).
fn paint_mc_bevel_box(
    painter: &egui::Painter,
    rect: Rect,
    fill: Color32,
    hi: Color32,
    lo: Color32,
    border: Color32,
) {
    painter.rect_filled(rect, Rounding::ZERO, border);
    let inner = rect.shrink(1.0);
    if inner.width() <= 2.0 || inner.height() <= 2.0 {
        return;
    }
    painter.rect_filled(inner, Rounding::ZERO, fill);

    // Top & Left light stone highlight (2px top, 1.5px left)
    let top_bar = Rect::from_min_max(inner.min, Pos2::new(inner.max.x, (inner.min.y + 2.0).min(inner.max.y)));
    let left_bar = Rect::from_min_max(inner.min, Pos2::new((inner.min.x + 2.0).min(inner.max.x), inner.max.y));
    painter.rect_filled(top_bar, Rounding::ZERO, hi);
    painter.rect_filled(left_bar, Rounding::ZERO, hi);

    // Bottom & Right deep stone shadow (2.5px bottom, 2px right)
    let bot_bar = Rect::from_min_max(Pos2::new(inner.min.x, (inner.max.y - 2.5).max(inner.min.y)), inner.max);
    let right_bar = Rect::from_min_max(Pos2::new((inner.max.x - 2.0).max(inner.min.x), inner.min.y), inner.max);
    painter.rect_filled(bot_bar, Rounding::ZERO, lo);
    painter.rect_filled(right_bar, Rounding::ZERO, lo);
}

/// Paint crisp Minecraft-style centered text with a 1px dark pixel drop shadow.
fn paint_shadow_text(
    painter: &egui::Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    color: Color32,
) {
    painter.text(
        pos + egui::vec2(1.0, 1.0),
        align,
        text,
        font.clone(),
        Color32::from_rgba_unmultiplied(10, 12, 16, 220),
    );
    painter.text(pos, align, text, font, color);
}

fn tone_colors(tone: McButtonTone, hovered: bool, pressed: bool, enabled: bool) -> (Color32, Color32, Color32, Color32, Color32) {
    if !enabled {
        return (
            Color32::from_rgb(44, 47, 54),
            Color32::from_rgb(56, 60, 68),
            Color32::from_rgb(30, 32, 38),
            Color32::from_rgb(16, 18, 22),
            Color32::from_rgb(130, 136, 148),
        );
    }
    match tone {
        McButtonTone::Stone => {
            if pressed {
                (
                    Color32::from_rgb(76, 94, 142),
                    Color32::from_rgb(48, 60, 96),
                    Color32::from_rgb(112, 134, 192),
                    Color32::from_rgb(12, 14, 18),
                    Color32::WHITE,
                )
            } else if hovered {
                (
                    Color32::from_rgb(104, 122, 174),
                    Color32::from_rgb(154, 174, 226),
                    Color32::from_rgb(58, 70, 110),
                    Color32::from_rgb(235, 242, 255),
                    Color32::from_rgb(255, 255, 200),
                )
            } else {
                (
                    Color32::from_rgb(102, 106, 118),
                    Color32::from_rgb(144, 149, 162),
                    Color32::from_rgb(58, 61, 70),
                    Color32::from_rgb(14, 16, 20),
                    Color32::from_rgb(245, 247, 252),
                )
            }
        }
        McButtonTone::Emerald => {
            if pressed {
                (
                    Color32::from_rgb(44, 112, 48),
                    Color32::from_rgb(28, 76, 32),
                    Color32::from_rgb(84, 172, 92),
                    Color32::from_rgb(10, 18, 12),
                    Color32::WHITE,
                )
            } else if hovered {
                (
                    Color32::from_rgb(66, 158, 68),
                    Color32::from_rgb(118, 218, 122),
                    Color32::from_rgb(36, 94, 40),
                    Color32::from_rgb(225, 255, 230),
                    Color32::from_rgb(255, 255, 215),
                )
            } else {
                (
                    Color32::from_rgb(54, 134, 58),
                    Color32::from_rgb(96, 192, 102),
                    Color32::from_rgb(30, 82, 34),
                    Color32::from_rgb(12, 20, 14),
                    Color32::WHITE,
                )
            }
        }
        McButtonTone::Selected => {
            if hovered {
                (
                    Color32::from_rgb(92, 124, 202),
                    Color32::from_rgb(146, 176, 245),
                    Color32::from_rgb(48, 70, 128),
                    Color32::from_rgb(225, 238, 255),
                    Color32::WHITE,
                )
            } else {
                (
                    Color32::from_rgb(76, 104, 176),
                    Color32::from_rgb(124, 156, 228),
                    Color32::from_rgb(40, 58, 108),
                    Color32::from_rgb(16, 22, 38),
                    Color32::WHITE,
                )
            }
        }
        McButtonTone::Danger => {
            if hovered {
                (
                    Color32::from_rgb(164, 68, 68),
                    Color32::from_rgb(218, 120, 120),
                    Color32::from_rgb(96, 36, 36),
                    Color32::from_rgb(255, 225, 225),
                    Color32::WHITE,
                )
            } else {
                (
                    Color32::from_rgb(134, 56, 56),
                    Color32::from_rgb(186, 98, 98),
                    Color32::from_rgb(78, 30, 30),
                    Color32::from_rgb(18, 10, 10),
                    Color32::from_rgb(250, 235, 235),
                )
            }
        }
    }
}

/// Draw a Minecraft-inspired beveled stone button with automatic or explicit size.
pub fn mc_button_ex(
    ui: &mut Ui,
    label: &str,
    tone: McButtonTone,
    min_size: Vec2,
    enabled: bool,
) -> Response {
    let font = FontId::proportional(13.0);
    let text_galley = ui.fonts(|f| f.layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE));
    let desired = Vec2::new(
        (text_galley.size().x + 22.0).max(min_size.x),
        (text_galley.size().y + 11.0).max(min_size.y),
    );
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(desired, sense);

    if ui.is_rect_visible(rect) {
        let hovered = enabled && resp.hovered();
        let pressed = enabled && resp.is_pointer_button_down_on();
        let (fill, hi, lo, border, txt_col) = tone_colors(tone, hovered, pressed, enabled);
        paint_mc_bevel_box(ui.painter(), rect, fill, hi, lo, border);
        paint_shadow_text(
            ui.painter(),
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            font,
            txt_col,
        );
    }
    resp
}

pub fn mc_button(ui: &mut Ui, label: &str) -> Response {
    mc_button_ex(ui, label, McButtonTone::Stone, Vec2::new(0.0, 28.0), true)
}

pub fn mc_button_full(ui: &mut Ui, label: &str, tone: McButtonTone) -> Response {
    mc_button_ex(
        ui,
        label,
        tone,
        Vec2::new(ui.available_width().max(80.0), 30.0),
        true,
    )
}

pub fn mc_button_primary(ui: &mut Ui, label: &str) -> Response {
    mc_button_ex(ui, label, McButtonTone::Emerald, Vec2::new(0.0, 28.0), true)
}

pub fn mc_tab_button(ui: &mut Ui, selected: bool, label: &str, width: f32) -> Response {
    let tone = if selected {
        McButtonTone::Selected
    } else {
        McButtonTone::Stone
    };
    let resp = mc_button_ex(ui, label, tone, Vec2::new(width, 28.0), true);
    if selected && ui.is_rect_visible(resp.rect) {
        // Subtle emerald bottom indicator strip for active tab clarity
        let r = resp.rect;
        let strip = Rect::from_min_max(
            Pos2::new(r.min.x + 2.0, r.max.y - 3.0),
            Pos2::new(r.max.x - 2.0, r.max.y - 1.0),
        );
        ui.painter()
            .rect_filled(strip, Rounding::ZERO, Color32::from_rgb(108, 224, 128));
    }
    resp
}

/// Draw a clean, spacious collapsible subsection card with a subtle Minecraft stone border.
pub fn mc_section(
    ui: &mut Ui,
    id_salt: &str,
    title: &str,
    subtitle: Option<&str>,
    default_open: bool,
    add_body: impl FnOnce(&mut Ui),
) {
    ui.add_space(4.0);
    egui::Frame::none()
        .fill(Color32::from_rgb(31, 35, 44))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(52, 58, 72)))
        .rounding(Rounding::same(3.0))
        .inner_margin(Margin::symmetric(10.0, 8.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::CollapsingHeader::new(
                RichText::new(title)
                    .strong()
                    .size(13.5)
                    .color(Color32::from_rgb(236, 241, 248)),
            )
            .id_salt(id_salt)
            .default_open(default_open)
            .show(ui, |ui| {
                if let Some(sub) = subtitle {
                    ui.label(
                        RichText::new(sub)
                            .small()
                            .color(Color32::from_rgb(156, 168, 188)),
                    );
                }
                ui.add_space(4.0);
                add_body(ui);
            });
        });
}

/// Non-collapsible spacious Minecraft-styled subsection card.
pub fn mc_card(ui: &mut Ui, title: &str, subtitle: Option<&str>, add_body: impl FnOnce(&mut Ui)) {
    ui.add_space(4.0);
    egui::Frame::none()
        .fill(Color32::from_rgb(31, 35, 44))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(52, 58, 72)))
        .rounding(Rounding::same(3.0))
        .inner_margin(Margin::symmetric(10.0, 9.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.label(
                    RichText::new(title)
                        .strong()
                        .size(13.5)
                        .color(Color32::from_rgb(236, 241, 248)),
                );
            }
            if let Some(sub) = subtitle {
                ui.label(
                    RichText::new(sub)
                        .small()
                        .color(Color32::from_rgb(156, 168, 188)),
                );
            }
            if !title.is_empty() || subtitle.is_some() {
                ui.add_space(5.0);
            }
            add_body(ui);
        });
}

/// Core Minecraft Options-menu full-width slider widget (`[===|===]  Label: Value`).
/// Features a recessed dark stone trough, chunky 14px beveled stone knob, and centered shadowed text.
fn draw_mc_slider_bar(
    ui: &mut Ui,
    t: &mut f32,
    display_text: &str,
    step_t: Option<f32>,
) -> Response {
    let width = ui.available_width().max(120.0);
    let height = 28.0;
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());

    let knob_w = 14.0_f32;
    let track_min_x = rect.min.x + 2.0 + knob_w * 0.5;
    let track_max_x = rect.max.x - 2.0 - knob_w * 0.5;
    let track_span = (track_max_x - track_min_x).max(1.0);

    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let mut nt = ((pos.x - track_min_x) / track_span).clamp(0.0, 1.0);
            if let Some(st) = step_t {
                if st > 0.0 {
                    nt = ((nt / st).round() * st).clamp(0.0, 1.0);
                }
            }
            if (nt - *t).abs() > 1e-6 {
                *t = nt;
                resp.mark_changed();
            }
        }
    }

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let active = resp.hovered() || resp.dragged();

        // Outer obsidian border + recessed dark stone track
        let border = if active {
            Color32::from_rgb(218, 228, 248)
        } else {
            Color32::from_rgb(14, 16, 20)
        };
        painter.rect_filled(rect, Rounding::ZERO, border);
        let inner = rect.shrink(1.0);
        painter.rect_filled(inner, Rounding::ZERO, Color32::from_rgb(22, 25, 31));

        // Subtle recessed inner top shadow
        let top_shadow = Rect::from_min_max(
            inner.min,
            Pos2::new(inner.max.x, (inner.min.y + 2.0).min(inner.max.y)),
        );
        painter.rect_filled(top_shadow, Rounding::ZERO, Color32::from_rgb(13, 15, 19));

        // Subtle emerald/slate progress fill up to the knob
        let knob_cx = track_min_x + (*t).clamp(0.0, 1.0) * track_span;
        let fill_rect = Rect::from_min_max(
            Pos2::new(inner.min.x, inner.min.y + 2.0),
            Pos2::new(knob_cx.clamp(inner.min.x, inner.max.x), inner.max.y),
        );
        painter.rect_filled(
            fill_rect,
            Rounding::ZERO,
            if active {
                Color32::from_rgb(46, 74, 112)
            } else {
                Color32::from_rgb(40, 62, 54)
            },
        );

        // Chunky Minecraft beveled stone handle/knob
        let knob_rect = Rect::from_center_size(
            Pos2::new(knob_cx, rect.center().y),
            Vec2::new(knob_w, height - 2.0),
        );
        let (k_fill, k_hi, k_lo, k_border, _) =
            tone_colors(McButtonTone::Stone, active, resp.dragged(), true);
        paint_mc_bevel_box(painter, knob_rect, k_fill, k_hi, k_lo, k_border);

        // Centered shadowed label right inside the slider bar (classic Minecraft Options UX!)
        let text_col = if active {
            Color32::from_rgb(255, 255, 200)
        } else {
            Color32::from_rgb(242, 245, 250)
        };
        paint_shadow_text(
            painter,
            rect.center(),
            Align2::CENTER_CENTER,
            display_text,
            FontId::proportional(12.5),
            text_col,
        );
    }

    resp
}

/// Minecraft-styled `f32` slider (`Label: 42.0 suffix`).
pub fn mc_slider_f32(
    ui: &mut Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    label: &str,
    decimals: usize,
    suffix: &str,
) -> Response {
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(1e-6);
    let mut t = ((*value - min) / span).clamp(0.0, 1.0);
    let formatted = if decimals == 0 {
        format!("{label}: {:.0}{suffix}", *value)
    } else if decimals == 1 {
        format!("{label}: {:.1}{suffix}", *value)
    } else {
        format!("{label}: {:.2}{suffix}", *value)
    };
    let resp = draw_mc_slider_bar(ui, &mut t, &formatted, None);
    if resp.changed() {
        *value = (min + t * span).clamp(min, max);
    }
    resp
}

/// Minecraft-styled `usize` slider (`Label: 25,000 suffix`).
pub fn mc_slider_usize(
    ui: &mut Ui,
    value: &mut usize,
    range: std::ops::RangeInclusive<usize>,
    label: &str,
    suffix: &str,
) -> Response {
    let min = *range.start();
    let max = *range.end();
    let span = (max.saturating_sub(min)).max(1) as f32;
    let mut t = ((*value).saturating_sub(min) as f32 / span).clamp(0.0, 1.0);
    let formatted = format!("{label}: {}{suffix}", *value);
    let step_t = if max - min <= 64 {
        Some(1.0 / span)
    } else {
        None
    };
    let resp = draw_mc_slider_bar(ui, &mut t, &formatted, step_t);
    if resp.changed() {
        *value = (min as f32 + t * span).round().clamp(min as f32, max as f32) as usize;
    }
    resp
}

/// Minecraft-styled `i32` slider (`Label: 64 suffix`).
pub fn mc_slider_i32(
    ui: &mut Ui,
    value: &mut i32,
    range: std::ops::RangeInclusive<i32>,
    label: &str,
    suffix: &str,
) -> Response {
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(1) as f32;
    let mut t = ((*value - min) as f32 / span).clamp(0.0, 1.0);
    let formatted = format!("{label}: {}{suffix}", *value);
    let step_t = if max - min <= 64 {
        Some(1.0 / span)
    } else {
        None
    };
    let resp = draw_mc_slider_bar(ui, &mut t, &formatted, step_t);
    if resp.changed() {
        *value = (min as f32 + t * span).round().clamp(min as f32, max as f32) as i32;
    }
    resp
}

/// Minecraft-styled Power-of-Two snapping World Size slider (`128 × 128` .. `32,768 × 32,768`).
/// Dragging snaps cleanly across every power of two (`128, 256, 512, 1024, 2048, 4096, 8192, 16384, 32768`),
/// and an optional quick-type box lets users enter any number (e.g. `30000`) and snap to closest power of two.
pub fn mc_world_size_pow2_slider(ui: &mut Ui, size: &mut usize) -> bool {
    *size = snap_world_size_pow2(*size);
    let exp_span = (MAX_WORLD_SIZE_EXP - MIN_WORLD_SIZE_EXP) as f32;
    let cur_exp = (*size)
        .trailing_zeros()
        .clamp(MIN_WORLD_SIZE_EXP, MAX_WORLD_SIZE_EXP);
    let mut t = (cur_exp - MIN_WORLD_SIZE_EXP) as f32 / exp_span;

    let label = format!("World Size: {} × {}", *size, *size);
    let resp = draw_mc_slider_bar(ui, &mut t, &label, Some(1.0 / exp_span));
    let new_exp = (MIN_WORLD_SIZE_EXP as f32 + (t * exp_span).round()) as u32;
    let new_size = 1usize << new_exp.clamp(MIN_WORLD_SIZE_EXP, MAX_WORLD_SIZE_EXP);
    let changed = new_size != *size;
    *size = new_size;

    let (grid, scale) = world_grid_and_scale(*size);
    let chunks_side = (*size + 15) / 16;
    let regions_side = (chunks_side + 31) / 32;
    let total_regions = regions_side * regions_side;
    let scale_note = if scale == 1 {
        "1:1 native detail".to_string()
    } else {
        format!("{grid}×{grid} live grid @ {scale}× scale")
    };
    ui.label(
        RichText::new(format!(
            "{}×{} chunks ({} region{}) • {}",
            chunks_side,
            chunks_side,
            total_regions,
            if total_regions == 1 { "" } else { "s" },
            scale_note
        ))
        .small()
        .color(Color32::from_rgb(156, 170, 190)),
    );
    resp.changed() || changed
}
