//! 「창과 칸」 쪽의 맥 AppKit 폼. wgpu 그리기(`paint_window_glass`·`paint_window_panes`)와 같은 값·같은 동작을 쓴다.

use super::*;
use crate::macos_ui::settings::{Choice, Control, Group, Page, Ramp, Row};
use crate::pane_options::{Change, FocusColor, Header, LastTab, PaneOptions};

pub(super) fn appkit_page(s: &Snapshot) -> Page {
    let glass = Group::new(Some("창 투명도"))
        .row(slider("바탕 투명도", RangeSetting::WindowTransparency, s.window_glass.transparency,
            Ramp(|value| RangeSetting::WindowTransparency.action(value))))
        .row(slider("배경 흐림", RangeSetting::WindowBlur, s.window_glass.blur,
            Ramp(|value| RangeSetting::WindowBlur.action(value))))
        .row(slider("배경 밝기", RangeSetting::WindowBrightness, s.window_glass.brightness,
            Ramp(|value| RangeSetting::WindowBrightness.action(value))))
        .row(switch("비활성일 때 불투명", s.window_glass.opaque_inactive, SettingsAction::ToggleOpaqueInactive));

    let p = s.pane_options;
    let change = SettingsAction::PaneOption;
    let density = [("편안", PaneOptions::COMFORTABLE), ("촘촘", PaneOptions::COMPACT)]
        .map(|(label, (px, py))| Choice::new(label, (p.padding_x, p.padding_y) == (px, py), change(Change::Density(px, py))))
        .to_vec();
    let header = Header::current();
    let mut shape = Group::new(Some("칸 모양"))
        .row(Row::new("칸 밀도", "", Some(Control::Popup(density))))
        .row(stepper("칸 가로 여백", p.padding_x, 0..=PaneOptions::MAX_PADDING, |n| format!("{n}px"), |n| change(Change::PaddingX(n))))
        .row(stepper("칸 세로 여백", p.padding_y, 0..=PaneOptions::MAX_PADDING, |n| format!("{n}px"), |n| change(Change::PaddingY(n))))
        .row(Row::new("칸 머리", "", Some(Control::Popup(
            Header::CHOICES.map(|(item, _, label)| Choice::new(label, item == header, SettingsAction::PaneHeader(item))).to_vec(),
        ))))
        .row(switch("초점 칸 테두리", p.highlight, change(Change::Highlight(!p.highlight))));
    if p.highlight {
        shape.push(Row::new("테두리 색", "", Some(Control::Popup(
            FocusColor::CHOICES.map(|(item, _, label)| Choice::new(label, item == p.focus_color, change(Change::FocusColor(item)))).to_vec(),
        ))));
        if p.focus_color == FocusColor::Palette {
            shape.push(Row::new("ANSI 색", "", Some(Control::Popup(
                (0..16).map(|index| Choice::new(format!("ANSI {index}"), p.focus_palette_index == index,
                    change(Change::FocusPaletteIndex(index)))).collect(),
            ))));
        }
        shape.push(stepper("테두리 진하기", p.focus_opacity, (0..=100).step_by(10), |n| format!("{n}%"),
            |n| change(Change::FocusOpacity(n))));
    }
    shape.push(stepper("초점 없는 칸 흐리기", p.inactive_dim, (0..=100).step_by(10), |n| format!("{n}%"),
        |n| change(Change::InactiveDim(n))));

    let focus = Group::new(Some("나누기와 초점"))
        .row(switch("칸 자동 배치", p.autobalance, change(Change::Autobalance(!p.autobalance))))
        .row(switch("마우스를 따라 초점 이동", p.focus_follows_mouse, change(Change::FocusFollowsMouse(!p.focus_follows_mouse))))
        .row(Row::new("마지막 탭을 닫을 때", "", Some(Control::Popup(
            LastTab::CHOICES.map(|(item, _, label)| Choice::new(label, item == p.last_tab, change(Change::LastTab(item)))).to_vec(),
        ))))
        .row(stepper("닫은 칸 다시 열 수 있는 시간", p.close_grace,
            [0, 1, 2, 5, 10, 15, 30, 60, 120, PaneOptions::MAX_GRACE], |n| format!("{n}초"), |n| change(Change::CloseGrace(n))));

    let tabs = Group::new(Some("탭"))
        .row(Row::new("탭 위치", "", Some(Control::Popup(vec![
            Choice::new("위", s.tabs_on_top, SettingsAction::TabPosition("top")),
            Choice::new("옆", !s.tabs_on_top, SettingsAction::TabPosition("side")),
        ]))))
        .row(switch("탭 아이콘에 색 사용", p.tab_icons_color, change(Change::TabIconsColor(!p.tab_icons_color))))
        .row(switch("탭 줄을 가득 채우기", p.tabs_fill, change(Change::TabsFill(!p.tabs_fill))));

    Page { note: None, groups: vec![glass, shape, focus, tabs] }
}

fn switch(label: &str, on: bool, toggle: SettingsAction) -> Row {
    Row::new(label, "", Some(Control::Switch { on, toggle }))
}

fn slider(label: &str, setting: RangeSetting, value: u8, action: Ramp) -> Row {
    let (min, max) = setting.bounds();
    Row::new(label, "", Some(Control::Slider { min, max, value: u32::from(value), unit: setting.unit(), action }))
}

/// 차례 값 — 지금 값이 차례에 없으면(옛 설정·손으로 고친 값) 그 자리에 끼워 지금 값이 보이게 한다.
fn stepper<T: Copy + Ord>(
    label: &str, current: T, values: impl IntoIterator<Item = T>, name: impl Fn(T) -> String, action: impl Fn(T) -> SettingsAction,
) -> Row {
    let mut values: Vec<T> = values.into_iter().collect();
    if !values.contains(&current) {
        values.push(current);
        values.sort();
    }
    let choices = values.into_iter().map(|value| Choice::new(name(value), value == current, action(value))).collect();
    Row::new(label, "", Some(Control::Stepper(choices)))
}
