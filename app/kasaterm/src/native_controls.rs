use crate::{gpu, theme};
mod probe;

type Rect = (f32, f32, f32, f32);

pub(crate) const CONTROL_HEIGHT: f32 = 32.0;
pub(crate) const COMPACT_HEIGHT: f32 = 26.0;
pub(crate) const FONT_SIZE: f32 = 13.0;
pub(crate) const CONTROL_PADDING_X: f32 = 12.0;
pub(crate) const TOOLBAR_SIZE: f32 = 26.0;
pub(crate) const TOOLBAR_GAP: f32 = 4.0;

pub(crate) const QUOTA_RAIL_HEIGHT: f32 = 34.0;

pub(crate) fn usage_rail(
    g: &mut gpu::GpuRenderer,
    rect: Rect,
    label: &str,
    pct: f32,
    resets_at: Option<u64>,
    stale: bool,
) {
    let (x, y, w, _) = rect;
    let accent = if stale { theme::text_mute() } else if pct >= 90.0 { theme::danger() }
        else if pct >= 70.0 { theme::attention() } else { theme::accent() };
    let percent = format!("{pct:.0}%");
    let pw = g.measure_chrome_text(&percent, 11.5, true);
    let localized = [("5h ", "5시간"), ("7d ", "7일")].into_iter()
        .find_map(|(prefix, duration)| label.strip_prefix(prefix).map(|model| format!("{model} · {duration}")));
    let label = localized.as_deref().unwrap_or(match label {
        "5h" => "5시간",
        "7d" => "7일",
        other => other,
    });
    let label = crate::info::fit_text(g, label, (w - pw - 10.0).max(0.0), 11.5, false);
    let gray = theme::text_dim();
    g.draw_text(x, y, &label, gpu::DrawOpts {
        font_size: 11.5, color: gray, bold: false, italic: false,
    });
    g.draw_text(x + w - pw, y, &percent, gpu::DrawOpts {
        font_size: 11.5, color: theme::enforce_contrast_at(accent, theme::bg(), 4.5), bold: true, italic: false,
    });
    let reset = resets_at.and_then(|at| crate::resets_in_label(Some(at)))
        .map(|at| format!("{at} 뒤 초기화"));
    if !stale {
        if let Some(reset) = reset {
            let reset_width = g.measure_chrome_text(&reset, 10.0, false);
            let label_width = g.measure_chrome_text(&label, 11.5, false);
            if label_width + reset_width + pw + 24.0 <= w {
                g.draw_text(x + w - pw - reset_width - 10.0, y + 1.0, &reset, gpu::DrawOpts {
                    font_size: 10.0, color: gray, bold: false, italic: false,
                });
            }
        }
    }
    g.round_rect_fill(x, y + 19.0, w, 4.0, 2.0, theme::surface_active());
    if pct > 0.0 {
        g.round_rect_fill(x, y + 19.0, w * (pct / 100.0).clamp(0.0, 1.0), 4.0, 2.0, accent);
    }
}

/// 판을 여닫는 맨 윗줄 단추. 열림은 네모 바탕이 아니라 그림이 채워진 것으로 말한다 — 바탕은 마우스를 올린 자리만 쓴다.
pub(crate) fn toolbar_button(g: &mut gpu::GpuRenderer, rect: Rect, cursor: (f32, f32), icon: &str, active: bool) {
    let hover = contains(rect, cursor);
    if hover { g.round_rect_fill(rect.0, rect.1, rect.2, rect.3, theme::radius_sm(), theme::surface_hover()); }
    g.hover_pointer |= hover;
    let size = theme::ICON_SIZE;
    let (x, y) = (rect.0 + (rect.2 - size) / 2.0, rect.1 + (rect.3 - size) / 2.0);
    let unit = size / 24.0;
    let pane = match icon { "panel-left" => Some(4.0), "panel-right" => Some(15.0), _ => None };
    if let Some(px) = pane.filter(|_| active) {
        g.round_rect_fill(x + px * unit, y + 4.0 * unit, 5.0 * unit, 16.0 * unit, unit, theme::with_alpha(theme::text(), 0xd0));
    }
    g.queue_icon(icon, x, y, size, if hover || active { theme::text() } else { theme::text_mute() });
}

#[derive(Clone, Copy)]
pub(crate) struct Style {
    pub primary: bool,
    pub active: bool,
    pub enabled: bool,
    pub danger: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            primary: false,
            active: false,
            enabled: true,
            danger: false,
        }
    }
}

pub(crate) fn bounds(rect: Rect) -> Rect {
    let h = rect.3.min(CONTROL_HEIGHT).max(0.0);
    (
        rect.0,
        rect.1 + ((rect.3 - h) / 2.0).floor(),
        rect.2.max(0.0),
        h,
    )
}

fn contains(rect: Rect, cursor: (f32, f32)) -> bool {
    cursor.0 >= rect.0
        && cursor.0 < rect.0 + rect.2
        && cursor.1 >= rect.1
        && cursor.1 < rect.1 + rect.3
}

pub(crate) fn capsule_radius(rect: Rect) -> f32 {
    rect.2.min(rect.3) * 0.5
}

fn control_radius(rect: Rect) -> f32 {
    if theme::in_settings_layer() && rect.3 <= CONTROL_HEIGHT {
        capsule_radius(rect)
    } else {
        theme::radius_sm()
    }
}

pub(crate) fn focus_ring(g: &mut gpu::GpuRenderer, rect: Rect) {
    if rect.2 > 0.0 && rect.3 > 0.0 {
        g.round_rect_stroke(
            rect.0,
            rect.1,
            rect.2,
            rect.3,
            control_radius(rect),
            theme::border_w().max(2.0),
            theme::enforce_contrast_at(theme::accent(), theme::bg(), 3.0),
        );
        if rect.2 > 8.0 && rect.3 > 8.0 {
            g.round_rect_stroke(
                rect.0 + 2.0,
                rect.1 + 2.0,
                rect.2 - 4.0,
                rect.3 - 4.0,
                (control_radius(rect) - 2.0).max(0.0),
                1.0,
                theme::foreground_on(theme::accent()),
            );
        }
    }
}

/// 색을 채운 단추(`fill`)에서는 강조색 테가 바탕에 묻혀 글자색 테를 두른다.
pub(crate) fn focus_ring_on(g: &mut gpu::GpuRenderer, rect: Rect, fill: Option<[u8; 4]>) {
    if fill.is_none() {
        return focus_ring(g, rect);
    }
    g.round_rect_stroke(rect.0, rect.1, rect.2, rect.3, control_radius(rect), theme::border_w().max(2.0), theme::text());
}

/// 글 대신 아이콘이 서는 단추. `fill` 이 있으면 그 색으로 통째로 칠하고, 없으면 주 동작 단추다.
pub(crate) fn face_button(g: &mut gpu::GpuRenderer, rect: Rect, cursor: (f32, f32), icon: &str, fill: Option<[u8; 4]>) -> Rect {
    let rect = bounds(rect);
    let hover = contains(rect, cursor);
    let (fill, line, ink) = match fill {
        Some(color) => {
            const WHITE: [u8; 4] = [255; 4];
            // 테마마다 빨강·파랑의 밝기가 달라, 흰 그림이 읽히는 밝기(3:1)까지 진하게 한다.
            let fill = theme::enforce_contrast_at(color, WHITE, 3.0);
            let fill = if hover { theme::lerp(fill, [0, 0, 0, 255], 0.12) } else { fill };
            (fill, theme::with_alpha(WHITE, 45), WHITE)
        }
        None => colors(Style { primary: true, ..Default::default() }, hover),
    };
    paint_face(g, rect, fill, line);
    let size = theme::ICON_SIZE;
    g.queue_icon(icon, rect.0 + (rect.2 - size) / 2.0, rect.1 + (rect.3 - size) / 2.0, size, ink);
    g.hover_pointer |= hover;
    g.note_control(rect, hover, true);
    rect
}

fn paint_face(g: &mut gpu::GpuRenderer, rect: Rect, fill: [u8; 4], line: [u8; 4]) {
    let radius = control_radius(rect);
    g.round_rect_fill(rect.0, rect.1, rect.2, rect.3, radius, fill);
    g.round_rect_stroke(rect.0, rect.1, rect.2, rect.3, radius, theme::border_w().max(1.0), line);
}

pub(crate) fn settings_button_colors(style: Style, hover: bool) -> ([u8; 4], [u8; 4], [u8; 4]) {
    let base = theme::bg();
    let accent = theme::accent();
    let text = theme::text();
    let emphasis = style.enabled && (style.primary || style.active);
    let tint = if emphasis { accent } else { theme::lerp(text, accent, 0.48) };
    let wash = match (style.enabled, emphasis, hover) {
        (false, _, _) => 0.04,
        (_, true, true) => 0.31,
        (_, true, _) => 0.23,
        (_, _, true) => 0.14,
        _ => 0.08,
    };
    let fill = theme::lerp(base, tint, wash);
    let border = theme::lerp(base, tint, if emphasis { if style.primary { 0.67 } else { 0.52 } } else { wash + 0.09 });
    let ink = if !style.enabled { theme::text_mute() }
        else if emphasis { theme::lerp(text, accent, 0.28) }
        else { text };
    (fill, border, button_ink(ink, fill))
}

fn colors(style: Style, hover: bool) -> ([u8; 4], [u8; 4], [u8; 4]) {
    if theme::in_settings_layer() && !style.danger {
        settings_button_colors(style, hover)
    } else if !style.enabled {
        (theme::surface(), theme::border(), theme::text_mute())
    } else if style.danger {
        let fill = theme::lerp(
            theme::surface(),
            theme::danger(),
            if hover { 0.18 } else { 0.08 },
        );
        (
            fill,
            theme::with_alpha(theme::danger(), 150),
            button_ink(theme::danger(), fill),
        )
    } else if style.primary {
        let fill = if hover {
            theme::lerp(theme::accent(), theme::text(), 0.10)
        } else {
            theme::accent()
        };
        (
            fill,
            theme::with_alpha(theme::foreground_on(fill), 45),
            theme::foreground_on(fill),
        )
    } else if style.active {
        let fill = theme::lerp(
            theme::surface(),
            theme::accent(),
            if hover { 0.18 } else { 0.12 },
        );
        (
            fill,
            theme::with_alpha(theme::accent(), 110),
            button_ink(theme::accent(), fill),
        )
    } else {
        let fill = if hover {
            theme::surface_hover()
        } else {
            theme::lerp(theme::surface(), theme::bg(), 0.16)
        };
        (
            fill,
            theme::with_alpha(theme::edge_on(fill), if hover { 170 } else { 100 }),
            button_ink(theme::text(), fill),
        )
    }
}

pub(crate) fn button_ink(color: [u8; 4], background: [u8; 4]) -> [u8; 4] {
    theme::enforce_contrast_at(color, background, 4.5)
}

pub(crate) fn font_size(height: f32) -> f32 {
    if height >= 30.0 {
        FONT_SIZE
    } else {
        12.0
    }
}
fn horizontal_padding(height: f32) -> f32 {
    if height >= 30.0 {
        CONTROL_PADDING_X
    } else {
        10.0
    }
}

pub(crate) fn button_width(g: &mut gpu::GpuRenderer, label: &str, height: f32, bold: bool) -> f32 {
    (g.chrome_text_metrics(label, font_size(height), bold)
        .width()
        + 2.0 * horizontal_padding(height))
    .ceil()
    .max(height)
}

pub(crate) fn content_button(
    g: &mut gpu::GpuRenderer,
    slot: Rect,
    cursor: (f32, f32),
    label: &str,
    style: Style,
) -> Rect {
    content_button_aligned(
        g,
        slot,
        cursor,
        label,
        style,
        crate::native_layout::Align::Start,
    )
}

pub(crate) fn content_button_aligned(
    g: &mut gpu::GpuRenderer,
    slot: Rect,
    cursor: (f32, f32),
    label: &str,
    style: Style,
    align: crate::native_layout::Align,
) -> Rect {
    let slot = bounds(slot);
    let width = button_width(g, label, slot.3, style.primary || style.active);
    text_button(
        g,
        crate::native_layout::fit_width(slot, width, align),
        cursor,
        label,
        style,
    )
}

pub(crate) fn panel(g: &mut gpu::GpuRenderer, r: Rect, fill: [u8; 4]) {
    let radius = theme::radius_md();
    g.round_rect_fill(r.0, r.1, r.2, r.3, radius, fill);
    g.round_rect_stroke(
        r.0,
        r.1,
        r.2,
        r.3,
        radius,
        theme::border_w().max(1.0),
        theme::with_alpha(theme::edge_on(fill), 75),
    );
}

pub(crate) fn field(g: &mut gpu::GpuRenderer, r: Rect, focused: bool) {
    let fill = theme::lerp(theme::surface(), theme::bg(), 0.4);
    g.round_rect_fill(r.0, r.1, r.2, r.3, control_radius(r), fill);
    g.round_rect_stroke(
        r.0,
        r.1,
        r.2,
        r.3,
        control_radius(r),
        if focused { 2.0 } else { 1.0 },
        if focused {
            theme::enforce_contrast_at(theme::accent(), fill, 3.0)
        } else {
            theme::with_alpha(theme::edge_on(fill), 100)
        },
    );
}

pub(crate) fn text_button(
    g: &mut gpu::GpuRenderer,
    rect: Rect,
    cursor: (f32, f32),
    label: &str,
    style: Style,
) -> Rect {
    let rect = bounds(rect);
    let hover = style.enabled && contains(rect, cursor);
    let (fill, line, ink) = colors(style, hover);
    paint_face(g, rect, fill, line);
    let bold = style.primary || style.active;
    let font = font_size(rect.3);
    let shown = crate::info::fit_text(
        g,
        label,
        (rect.2 - 2.0 * horizontal_padding(rect.3)).max(0.0),
        font,
        bold,
    );
    g.centered_chrome_text(
        rect,
        &shown,
        gpu::DrawOpts {
            font_size: font,
            color: ink,
            bold,
            italic: false,
        },
    );
    g.hover_pointer |= hover;
    g.note_control(rect, hover, style.enabled);
    rect
}

pub(crate) fn icon_button(
    g: &mut gpu::GpuRenderer,
    rect: Rect,
    cursor: (f32, f32),
    icon: &str,
    style: Style,
) -> Rect {
    let rect = bounds(rect);
    let hover = style.enabled && contains(rect, cursor);
    let (fill, line, ink) = colors(style, hover);
    let ink = if style.primary && !hover && !style.active {
        button_ink(theme::accent(), theme::bg())
    } else {
        ink
    };
    if hover || style.active {
        hover_plate(g, rect, fill, line);
    }
    g.queue_icon(
        icon,
        rect.0 + (rect.2 - 14.0) / 2.0,
        rect.1 + (rect.3 - 14.0) / 2.0,
        14.0,
        ink,
    );
    g.hover_pointer |= hover;
    g.note_control(rect, hover, style.enabled);
    rect
}

/// 테 없이 글만 있는 단추 — 아이콘 단추 줄에 낄 때. 가리키면 아이콘 단추처럼 바탕이 선다.
pub(crate) fn quiet_text_button(
    g: &mut gpu::GpuRenderer,
    rect: Rect,
    cursor: (f32, f32),
    label: &str,
    style: Style,
) -> Rect {
    let rect = bounds(rect);
    let hover = style.enabled && contains(rect, cursor);
    let (fill, line, ink) = colors(style, hover);
    if hover || style.active {
        hover_plate(g, rect, fill, line);
    }
    let opts = gpu::DrawOpts { font_size: font_size(rect.3), color: ink, bold: false, italic: false };
    g.centered_chrome_text(rect, label, opts);
    g.hover_pointer |= hover;
    g.note_control(rect, hover, style.enabled);
    rect
}

fn hover_plate(g: &mut gpu::GpuRenderer, rect: Rect, fill: [u8; 4], line: [u8; 4]) {
    g.round_rect_fill(rect.0, rect.1, rect.2, rect.3, control_radius(rect), fill);
    g.round_rect_stroke(rect.0, rect.1, rect.2, rect.3, control_radius(rect), theme::border_w().max(1.0), line);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_and_danger_labels_remain_readable_in_every_builtin_palette() {
        for (_, _, palette) in theme::THEME_PRESETS {
            for color in [palette.danger, [122, 162, 247, 255], [255, 240, 120, 255]] {
                let ink = button_ink(color, palette.bg);
                use kasa_gridview::palette::{contrast_of, luminance};
                assert!(contrast_of(luminance(ink), luminance(palette.bg)) >= 4.49);
            }
        }
    }

    #[test]
    fn visual_and_hit_bounds_share_the_same_centered_control() {
        let rect = bounds((10.0, 20.0, 100.0, 40.0));
        assert_eq!(rect, (10.0, 24.0, 100.0, 32.0));
        assert!(!contains(rect, (20.0, 23.0)));
        assert!(contains(rect, (20.0, 28.0)));
        assert!(!contains(rect, (20.0, 56.0)));
    }
}
