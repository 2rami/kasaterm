//! 「터미널」 쪽의 맥 AppKit 폼. wgpu 그리기(`paint_terminal_page`·`typography::paint`·`paint_cursor`·`paint_terminal_selection`·
//! `notifications::paint_terminal_permissions`)와 같은 값·같은 동작을 쓴다.

use super::*;
use super::appkit_rows::{stepper, switch};
use crate::macos_ui::settings::{Button, Choice, Control, Group, Page, Paint, Ramp, Row};
use crate::terminal_permissions::{self, Mode};
use crate::terminal_preferences::{CURSOR_EFFECTS, OptionAsAlt, SelectionColor, BLINK_SPEEDS};
use crate::terminal_text::{self, Change, Styles};

pub(super) fn appkit_page(s: &Snapshot) -> Page {
    Page { note: None, groups: vec![text(s), advanced(s), cursor_group(s), selection(s), keyboard(s), permissions(s), shell(s)] }
}

fn text(s: &Snapshot) -> Group {
    let (fonts, current) = s.onboarding.terminal_fonts();
    let mut families: Vec<Choice> = terminal_font_families(fonts, current)
        .into_iter()
        .map(|font| Choice::new(font, Some(font) == current, SettingsAction::TerminalFont(font.to_string())))
        .collect();
    if current.is_none() {
        // 시스템 기본으로 되돌리는 동작은 없다 — 이 줄은 고른 것이 없을 때 빈 단추 대신 이름을 보이려는 자리라 다시 골라도 아무것도 안 한다.
        families.insert(0, Choice::new("시스템 기본", true, SettingsAction::FontSizeDelta(0)));
    }
    let size = s.font_size.round() as i32;
    let sizes = (9..=32)
        .map(|n| Choice::new(format!("{n}px"), n == size, SettingsAction::FontSizeDelta((n - size) as i8)))
        .collect();
    let prefs = &s.terminal_text;
    let apply = SettingsAction::TerminalText;
    Group::new(Some("글자"))
        .row(Row::new("터미널 글꼴", "", Some(Control::Popup(families))))
        .row(Row::new("터미널 글자 크기", "", Some(Control::Stepper(sizes))))
        .row(Row::new("", "", Some(Control::Canvas { id: "terminal-sample", height: 96.0 })))
        .row(stepper("줄 높이", prefs.line_height, terminal_text::LINE_HEIGHT.step_by(5), |v| format!("{v}%"),
            |v| apply(Change::LineHeight(v))))
        .row(stepper("글자 간격", prefs.letter_spacing, terminal_text::LETTER_SPACING, |v| format!("{v} px"),
            |v| apply(Change::LetterSpacing(v))))
}

/// wgpu 는 「고급 터미널 글꼴」을 접어 두지만 폼은 묶음 하나로 늘 펼친다 — 시스템 설정처럼 스크롤로 닿는다.
fn advanced(s: &Snapshot) -> Group {
    let prefs = &s.terminal_text;
    let apply = SettingsAction::TerminalText;
    let mut group = Group::new(Some("고급 터미널 글꼴"))
        .row(Row::new("합자", "글꼴이 지원하면 ->, != 같은 글자 조합을 이어서 그려요.", Some(Control::Switch {
            on: prefs.ligatures,
            toggle: apply(Change::Ligatures(!prefs.ligatures)),
        })));
    if let Some(face) = prefs.selected_face(&s.terminal_faces) {
        group.push(Row::new("글꼴 스타일", "", Some(Control::Popup(s.terminal_faces.iter()
            .map(|item| Choice::new(item.style.clone(), item.style == face.style, apply(Change::Face(item.style.clone()))))
            .collect()))));
    }
    if let Some((min, weight, max)) = prefs.weight_control(&s.terminal_faces) {
        let (min, weight, max) = (min.round() as i32, weight.round() as i32, max.round() as i32);
        group.push(stepper("가변 글꼴 굵기", weight, (min..=max).step_by(50).chain([max]), |v| v.to_string(),
            |v| apply(Change::Weight(v))));
    }
    group.push(Row::new("굵게·기울임 그리기", "", Some(Control::Segmented(
        Styles::OPTIONS.map(|(label, style)| Choice::new(label, style == prefs.styles, apply(Change::Styles(style)))).to_vec(),
    ))));
    group.push(switch("굵은 글자에 밝은 색 쓰기", prefs.bold_bright, apply(Change::BrightAnsi(!prefs.bold_bright))));
    group.push(switch("합성 굵게", prefs.fake_bold, apply(Change::SyntheticBold(!prefs.fake_bold))));
    group.push(switch("합성 기울임", prefs.fake_italic, apply(Change::SyntheticItalic(!prefs.fake_italic))));
    for (index, name) in prefs.fallbacks.iter().enumerate() {
        let mut items = Vec::new();
        if index > 0 {
            items.push(Button::new("위로", apply(Change::MoveFallback(name.clone(), -1))));
        }
        if index + 1 < prefs.fallbacks.len() {
            items.push(Button::new("아래로", apply(Change::MoveFallback(name.clone(), 1))));
        }
        items.push(Button::new("빼기", apply(Change::RemoveFallback(name.clone()))));
        group.push(Row::new(name.clone(), "", Some(Control::Menu { title: "순서 편집".into(), items })));
    }
    let addable: Vec<Button> = crate::onboarding::terminal_fallback_fonts().into_iter()
        .filter(|font| !prefs.fallbacks.contains(font))
        .map(|font| Button::new(font.clone(), apply(Change::AddFallback(font))))
        .collect();
    group.push(Row::new("대체 글꼴", "", Some(Control::Menu { title: "글꼴 추가".into(), items: addable })));
    group
}

fn cursor_group(s: &Snapshot) -> Group {
    let everyday = [cursor::CursorShape::Block, cursor::CursorShape::Bar, cursor::CursorShape::Underline];
    let mut shapes: Vec<Choice> = everyday
        .map(|shape| Choice::new(cursor_shape_label(shape), shape == s.cursor_shape, SettingsAction::CursorShape(shape)))
        .to_vec();
    if !everyday.contains(&s.cursor_shape) {
        // 예전에 고른 모양 — wgpu 도 고르기 아래 따로 보인다. 다시 고를 수 있게 남긴다.
        shapes.push(Choice::new(cursor_shape_label(s.cursor_shape), true, SettingsAction::CursorShape(s.cursor_shape)));
    }
    let mut group = Group::new(Some("커서"))
        .row(Row::new("커서 모양", "", Some(Control::Segmented(shapes))))
        .row(Row::new("", "", Some(Control::Canvas { id: "cursor-preview", height: f64::from(CURSOR_PREVIEW_H) })));
    if s.cursor_shape == cursor::CursorShape::Block {
        group.push(Row::new("선 굵기", "블록은 셀 전체를 채워 굵기를 쓰지 않아요", None));
    } else {
        let (min, max) = RangeSetting::CursorWidth.bounds();
        group.push(Row::new("선 굵기", "", Some(Control::Slider {
            min,
            max,
            value: s.cursor_thickness.round() as u32,
            unit: RangeSetting::CursorWidth.unit(),
            action: Ramp(|value| RangeSetting::CursorWidth.action(value)),
        })));
    }
    let prefs = s.terminal_prefs;
    group.push(Row::new("깜빡임 속도", "", Some(Control::Popup(
        BLINK_SPEEDS.map(|(key, label, _)| Choice::new(label, prefs.blink_speed == key, SettingsAction::CursorBlinkSpeed(key))).to_vec(),
    ))));
    if prefs.blink_speed == "custom" {
        group.push(Row::new("깜빡임 간격 (ms)", "", Some(Control::Field {
            field: SettingsInput::CursorBlinkMs,
            value: prefs.blink_interval.to_string(),
            placeholder: String::new(),
        })));
    }
    for (key, label, on) in [
        ("cursor_rounded", "커서 모서리 둥글게", prefs.cursor_rounded),
        ("cursor_force_style", "고른 커서 모양 항상 쓰기", prefs.cursor_force_style),
        ("cursor_smooth_movement", "커서 부드럽게 이동", prefs.cursor_smooth),
    ] {
        group.push(switch(label, on, SettingsAction::TerminalToggle(key, !on)));
    }
    group.push(Row::new("커서 효과", "커서가 자리를 옮길 때 뒤에 남는 그림이에요", Some(Control::Popup(
        CURSOR_EFFECTS.map(|(effect, key, label)| Choice::new(label, prefs.cursor_effect == effect, SettingsAction::CursorEffect(key))).to_vec(),
    ))));
    group.push(Row::new("마우스 포인터", "", Some(Control::Popup(vec![
        Choice::new("화살표", s.mouse_cursor != "ibeam", SettingsAction::MouseCursor("arrow")),
        Choice::new("글자 입력", s.mouse_cursor == "ibeam", SettingsAction::MouseCursor("ibeam")),
    ]))));
    group
}

fn selection(s: &Snapshot) -> Group {
    let prefs = s.terminal_prefs;
    let style = prefs.selection_style();
    let rgb = |[r, g, b, _]: [u8; 4]| [r, g, b];
    let color = |label: &str, field: SelectionColor, shown: [u8; 4], set: Paint| {
        Row::new(label, "", Some(Control::Color {
            rgb: rgb(shown),
            set,
            reset: Some(Button::new("팔레트 기본", SettingsAction::SelectionColor(field, None))
                .enabled(prefs.selection_color(field).is_some())),
        }))
    };
    let mut group = Group::new(Some("텍스트 선택"))
        .row(color("선택 글자색", SelectionColor::Foreground, style.foreground.unwrap_or_else(crate::cells::default_fg),
            Paint(|rgb| SettingsAction::SelectionColor(SelectionColor::Foreground, Some(rgb)))))
        .row(color("선택 바탕색", SelectionColor::Background, style.background,
            Paint(|rgb| SettingsAction::SelectionColor(SelectionColor::Background, Some(rgb)))));
    for (key, label, on) in [
        ("selection_rounded", "선택 모서리 둥글게", prefs.selection_rounded),
        ("copy_on_selection", "선택하면 바로 복사", prefs.copy_on_selection),
        ("copy_flash", "복사할 때 반짝이기", prefs.copy_flash),
    ] {
        group.push(switch(label, on, SettingsAction::TerminalToggle(key, !on)));
    }
    group
}

fn keyboard(s: &Snapshot) -> Group {
    Group::new(Some("키보드")).row(Row::new("Option 키를 Alt로", "", Some(Control::Popup(
        OptionAsAlt::CHOICES.map(|(choice, _, label)| Choice::new(label, s.terminal_prefs.option_as_alt == choice, SettingsAction::OptionAsAlt(choice))).to_vec(),
    ))))
}

fn permissions(s: &Snapshot) -> Group {
    use terminal_permissions::Change;
    let prefs = &s.terminal_permissions;
    let modes = |current: Mode, change: fn(Mode) -> Change| {
        Control::Segmented(Mode::ALL.map(|mode| Choice::new(mode.label(), current == mode, SettingsAction::TerminalPermission(change(mode)))).to_vec())
    };
    let schemes = if prefs.trusted_link_schemes.is_empty() {
        "저장된 종류 없음".to_owned()
    } else {
        prefs.trusted_link_schemes.iter().cloned().collect::<Vec<_>>().join(", ")
    };
    let clear = (!prefs.trusted_link_schemes.is_empty()).then(|| {
        Control::Buttons(vec![Button::new("목록 지우기", SettingsAction::TerminalPermission(Change::ClearTrusted))])
    });
    Group::new(Some("터미널 권한"))
        .row(Row::new("클립보드 읽기 (OSC 52)", "", Some(modes(prefs.clipboard_read, Change::Clipboard))))
        .row(Row::new("다른 앱을 여는 링크", "", Some(modes(prefs.external_links, Change::Links))))
        .row(Row::new("항상 여는 링크 종류", schemes, clear))
}

fn shell(s: &Snapshot) -> Group {
    let known = matches!(s.shell.as_str(), "" | "/bin/zsh" | "/bin/bash") || s.onboarding.shell_is_preset(&s.shell);
    let mut presets = vec![
        Choice::new("시스템 기본", s.shell.is_empty(), SettingsAction::ShellPreset(String::new())),
        Choice::new("zsh", s.shell == "/bin/zsh", SettingsAction::ShellPreset("/bin/zsh".into())),
        Choice::new("bash", s.shell == "/bin/bash", SettingsAction::ShellPreset("/bin/bash".into())),
    ];
    if !presets.iter().any(|choice| choice.on) {
        // 아래 「직접 경로」에 적은 셸 — 다시 골라도 그 경로를 그대로 둔다.
        presets.push(Choice::new("직접 지정", true, SettingsAction::ShellPreset(s.shell.clone())));
    }
    Group::new(Some("셸"))
        .row(Row::new("기본 셸", "", Some(Control::Popup(presets))))
        .row(Row::new("직접 경로", "셸 경로에는 실행 파일 하나만 적어요. 옵션은 칸에서 직접 붙여 주세요.", Some(Control::Field {
            field: SettingsInput::Shell,
            value: if known { String::new() } else { s.shell.clone() },
            placeholder: String::new(),
        })))
}
