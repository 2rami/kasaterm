//! 「외형」의 그림 고르기 — 테마 띠와 강조색 견본. 첫 실행 마법사도 같은 것을 그린다.

use super::*;

pub(super) const FEATURED_PALETTES: [&str; 4] = ["frost-light", "frost-dark", "graphite", "paper"];

fn palette_strip(x: f32, y: f32, w: f32) -> ([Rect; 4], f32) {
    let columns = if w >= 560.0 { 4 } else { 2 };
    let item_w = (w - (columns - 1) as f32 * 8.0) / columns as f32;
    let rects = std::array::from_fn(|index| {
        (
            x + (index % columns) as f32 * (item_w + 8.0),
            y + (index / columns) as f32 * 104.0,
            item_w,
            96.0,
        )
    });
    (rects, (4 / columns) as f32 * 104.0)
}

pub(super) fn paint_palette_strip(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: f32,
    w: f32,
) -> f32 {
    let (rects, height) = palette_strip(x, y, w);
    for (key, rect) in FEATURED_PALETTES.into_iter().zip(rects) {
        let Some((_, label, palette)) = theme::THEME_PRESETS.iter().find(|(id, _, _)| *id == key)
        else {
            continue;
        };
        let colors = palette.surface_colors();
        let selected = s.theme == key;
        let hover = contains(rect, s.cursor);
        let preview = (rect.0, rect.1, rect.2, 58.0);
        let radius = crate::native_controls::capsule_radius(preview);
        round_rect(g, preview.0, preview.1, preview.2, preview.3, radius, colors.sidebar);
        let line_w = (preview.2 - 44.0).max(0.0).min(84.0);
        for (line, portion) in [1.0, 0.63, 0.82].into_iter().enumerate() {
            let ink = if line == 0 { palette.fg } else { palette.text_dim };
            round_rect(g, preview.0 + 22.0, preview.1 + 17.0 + line as f32 * 9.0, line_w * portion, 3.0, 1.5, ink);
        }
        let edge = if selected {
            theme::enforce_contrast_at(theme::accent(), colors.sidebar, 3.0)
        } else {
            theme::lerp(colors.sidebar, theme::foreground_on(colors.sidebar),
                if hover { 0.44 } else { 0.23 })
        };
        g.round_rect_stroke(preview.0, preview.1, preview.2, preview.3, radius,
            if selected { 2.0 } else { 1.0 }, edge);
        let label = fit(g, label, (rect.2 - 24.0).max(0.0), 12.0, selected);
        draw_text(g, rect.0 + 5.0, rect.1 + 68.0, &label, 12.0, theme::text(), selected);
        if selected {
            g.queue_icon("check", rect.0 + rect.2 - 20.0, rect.1 + 66.0, 14.0,
                theme::enforce_contrast_at(theme::accent(), theme::bg(), 4.5));
        }
        register_clipped(g, hits, Target::Setting(SettingsAction::ThemeMode(key.into())), rect, HitCursor::Pointer);
        g.hover_pointer |= hover;
    }
    height
}

/// `picker` 가 거짓이면 「색 고르기」 없이 견본만 — 첫 실행 마법사에는 색 고르기 판이 없다.
pub(super) fn paint_accents(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: f32,
    w: f32,
    picker: bool,
) -> f32 {
    draw_text(g, x, y, "강조색", 13.0, theme::text(), true);

    let change = "색 고르기";
    let change_w = crate::native_controls::button_width(g, &crate::native_strings::text(change), CTL_H, false);
    let count = theme::ACCENT_PRESETS.len();
    let cell_w = 56.0;
    let columns = ((w / cell_w) as usize).clamp(1, count);
    let top = y + 23.0;
    let row_h = 57.0;
    for (i, (name, color)) in theme::ACCENT_PRESETS.iter().enumerate() {
        let rect = (x + (i % columns) as f32 * cell_w, top + (i / columns) as f32 * row_h, cell_w.min(w), row_h);
        let hot = contains(rect, s.cursor);
        let selected = s.accent == *name;
        let (cx, cy) = (rect.0 + 3.0, rect.1 + 4.0);
        round_rect(g, cx, cy, 36.0, 36.0, 18.0, *color);
        stroke_round(g, (cx, cy, 36.0, 36.0), 18.0,
            theme::lerp(*color, theme::foreground_on(*color), 0.19));
        if selected {
            g.queue_icon("check", cx + 10.0, cy + 10.0, 16.0, theme::foreground_on(*color));
        }
        if selected || hot {
            stroke_round(g, (cx - 3.0, cy - 3.0, 42.0, 42.0), 21.0,
                theme::enforce_contrast_at(*color, theme::bg(), 3.0));
        }
        let label = preset_label(name);
        let width = g.measure_chrome_text(label, 10.5, false);
        draw_text(g, cx + (36.0 - width) * 0.5, rect.1 + 43.0, label, 10.5, theme::text_dim(), false);
        register_clipped(g, hits, Target::AccentPreset(name), rect, HitCursor::Pointer);
        g.hover_pointer |= hot;
    }
    let row_count = count.div_ceil(columns);
    if !picker {
        return top - y + row_count as f32 * row_h + 8.0;
    }
    let used = ((count - 1) % columns + 1) as f32 * cell_w;
    let inline = used + change_w <= w;
    let button_x = if inline { x + used } else { x };
    let button_y = if inline { top + (row_count - 1) as f32 * row_h + 6.0 }
        else { top + row_count as f32 * row_h };
    if s.input != Some(SettingsInput::AccentHex) {
        button(g, s, hits, (button_x, button_y, w.min(change_w), CTL_H), change, Target::OpenAccentPicker, false);
    }
    top - y + row_count as f32 * row_h + if inline || s.input == Some(SettingsInput::AccentHex) { 8.0 } else { CTL_H + 8.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn featured_palettes_use_four_columns_or_two_compact_rows() {
        for width in [280.0, 430.0, 560.0, 800.0] {
            let (rects, height) = palette_strip(20.0, 40.0, width);
            assert_eq!(height, if width >= 560.0 { 104.0 } else { 208.0 });
            for (index, rect) in rects.iter().enumerate() {
                assert!(rect.0 >= 20.0 && rect.0 + rect.2 <= 20.0 + width);
                assert!(rect.1 >= 40.0 && rect.1 + rect.3 <= 40.0 + height);
                for other in rects.iter().skip(index + 1) {
                    let overlap_w = (rect.0 + rect.2).min(other.0 + other.2) - rect.0.max(other.0);
                    let overlap_h = (rect.1 + rect.3).min(other.1 + other.3) - rect.1.max(other.1);
                    assert!(overlap_w <= 0.0 || overlap_h <= 0.0);
                }
            }
        }
    }
}
