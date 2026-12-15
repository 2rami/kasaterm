use super::*;
use crate::terminal_text::{self, Change, Styles};

pub(super) fn paint(
    g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>,
    x: f32, y: &mut f32, w: f32,
) {
    let prefs = &s.terminal_text;
    let apply = SettingsAction::TerminalText;
    ordered_stepper_row(g, s, hits, x, y, w, "줄 높이", &format!("{}%", prefs.line_height), prefs.line_height,
        terminal_text::LINE_HEIGHT.step_by(5).map(|value| (value, apply(Change::LineHeight(value)))));
    ordered_stepper_row(g, s, hits, x, y, w, "글자 간격", &format!("{} px", prefs.letter_spacing), prefs.letter_spacing,
        terminal_text::LETTER_SPACING.map(|value| (value, apply(Change::LetterSpacing(value)))));
    if !disclosure(g, s, hits, x, y, w, "terminal-typography", "고급 터미널 글꼴") {
        return;
    }

    toggle_row_hint(g, s, hits, x, y, w, "합자", "글꼴이 지원하는 ->, != 같은 글자 조합을 이어서 그립니다.",
        prefs.ligatures, apply(Change::Ligatures(!prefs.ligatures)));

    if let Some(face) = prefs.selected_face(&s.terminal_faces) {
        let styles: Vec<_> = s.terminal_faces.iter().map(|item| (
            item.style.as_str(), item.style == face.style, apply(Change::Face(item.style.clone())),
        )).collect();
        choice_row(g, s, hits, x, y, w, "글꼴 스타일", &styles);
    }
    if let Some((min, weight, max)) = prefs.weight_control(&s.terminal_faces) {
        let step = |value: f32| apply(Change::Weight(value.round() as i32));
        stepper_row(g, s, hits, x, y, w, "가변 글꼴 굵기", &format!("{weight:.0}"),
            (weight > min).then(|| step((weight - 50.0).max(min))),
            (weight < max).then(|| step((weight + 50.0).min(max))));
    }
    let choices = Styles::OPTIONS.map(|(label, style)| (label, style == prefs.styles, apply(Change::Styles(style))));
    seg_row(g, s, hits, x, y, w, "굵게·기울임 그리기", &choices);

    toggle_row(g, s, hits, x, y, w, "굵게 ANSI 밝은 색", prefs.bold_bright, apply(Change::BrightAnsi(!prefs.bold_bright)));
    toggle_row(g, s, hits, x, y, w, "가짜 굵게", prefs.fake_bold, apply(Change::SyntheticBold(!prefs.fake_bold)));
    toggle_row(g, s, hits, x, y, w, "가짜 기울임", prefs.fake_italic, apply(Change::SyntheticItalic(!prefs.fake_italic)));

    for (index, name) in prefs.fallbacks.iter().enumerate() {
        let mut actions = Vec::new();
        if index > 0 {
            actions.push(("위로", false, apply(Change::MoveFallback(name.clone(), -1))));
        }
        if index + 1 < prefs.fallbacks.len() {
            actions.push(("아래로", false, apply(Change::MoveFallback(name.clone(), 1))));
        }
        actions.push(("빼기", false, apply(Change::RemoveFallback(name.clone()))));
        choice_row_with_id(g, s, hits, x, y, w, name, DropdownId::FallbackOrder(name.clone()), "순서 편집", &actions);
    }
    dropdown_row(g, s, hits, x, y, w, "대체 글꼴", "글꼴 추가", DropdownId::FallbackFont);
}

pub(super) fn paint_colors(
    g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>,
    x: f32, y: &mut f32, w: f32,
) {
    let prefs = &s.terminal_text;
    let apply = SettingsAction::TerminalText;
    toggle_row_hint(g, s, hits, x, y, w, "확장 테마 팔레트", "테마의 ANSI 16–255 색을 사용합니다.",
        prefs.extended_palette, apply(Change::ExtendedPalette(!prefs.extended_palette)));
    toggle_row_hint(g, s, hits, x, y, w, "글자에 테마 색 적용", "RGB와 확장 글자색을 가까운 테마 색으로 바꿉니다.",
        prefs.force_palette, apply(Change::ForcePalette(!prefs.force_palette)));
}
