//! 「창과 칸」 쪽의 맥 AppKit 폼. wgpu 그리기(`paint_window_backdrop`·`paint_window_panes`)와 같은 값·같은 동작을 쓴다.

use super::*;
use super::appkit_rows::{sketches, stepper, switch};
use super::sketches::{art, Sketch};
use crate::macos_ui::settings::{Button, Choice, Control, Group, Page, Ramp, Row};
use crate::sidebar_menu::{Edit, Place};
use crate::pane_options::{Change, FocusColor, Header, IconColor, LastTab, PaneOptions, QuickEdge, QuickScreen, SidebarText, Spot, Swipe};
use crate::pane_fill::Fill;
use crate::window_glass::{Backdrop, WindowGlass};

pub(super) fn appkit_page(s: &Snapshot) -> Page {
    let sidebar = Group::new(Some("사이드바"))
        .row(sketches("사이드바 위치", [
            ("왼쪽", !s.tabs_on_top && !s.sidebar_right, SettingsAction::TabPosition("side"), Sketch::Sidebar(Some(false))),
            ("오른쪽", !s.tabs_on_top && s.sidebar_right, SettingsAction::TabPosition("right"), Sketch::Sidebar(Some(true))),
            ("위에 탭으로", s.tabs_on_top, SettingsAction::TabPosition("top"), Sketch::Sidebar(None)),
        ]))
        .row(Row::new("도구 막대", "", Some(Control::Popup(
            crate::band::Mode::CHOICES.map(|(item, _, label)| Choice::new(label, item == s.pane_options.toolbar,
                SettingsAction::PaneOption(Change::Toolbar(item)))).to_vec(),
        ))).info("신호등과 사이드바 단추가 있는 맨 윗줄이에요. 숨기면 보기 메뉴의 「도구 막대」로 불러요"))
        .row(Row::new("사이드바 글자 크기", "", Some(Control::Popup(
            SidebarText::CHOICES.iter().map(|(item, _, label)| Choice::new(*label, *item == s.pane_options.sidebar_text,
                SettingsAction::PaneOption(Change::SidebarText(*item)))).collect(),
        ))))
        .row(sketches("기기 고르기", [
            ("이름을 눌러서", !s.pane_options.device_row, SettingsAction::PaneOption(Change::DeviceRow(false)), Sketch::Devices { row: false }),
            ("한 줄로 나열", s.pane_options.device_row, SettingsAction::PaneOption(Change::DeviceRow(true)), Sketch::Devices { row: true }),
        ]))
        .row(sketches("방의 칸", [
            ("모두 펼치기", !s.pane_options.rooms_fold, SettingsAction::PaneOption(Change::RoomsFold(false)), Sketch::Rooms { fold: false }),
            ("접고 펴기", s.pane_options.rooms_fold, SettingsAction::PaneOption(Change::RoomsFold(true)), Sketch::Rooms { fold: true }),
        ]))
        .row(Row::new("활동 보기 묶기", "", Some(Control::Segmented(vec![
            Choice::new("급한 순", !s.pane_options.activity_by_room, SettingsAction::PaneOption(Change::ActivityByRoom(false))),
            Choice::new("방별", s.pane_options.activity_by_room, SettingsAction::PaneOption(Change::ActivityByRoom(true))),
        ]))).info("사이드바 메뉴의 눈 단추나 ⌘. 로 켜요"))
        .row(switch("활동에 쉬는 칸도 넣기", s.pane_options.activity_idle, SettingsAction::PaneOption(Change::ActivityIdle(!s.pane_options.activity_idle))));
    let change = SettingsAction::PaneOption;
    let mut menu = Group::new(Some("사이드바 메뉴"));
    let last = s.pane_options.sidebar_menu.all().count() - 1;
    for (index, (item, place)) in s.pane_options.sidebar_menu.all().enumerate() {
        menu.push(Row::new(item.label(), "", Some(Control::Inline(vec![
            Control::Segmented(Place::CHOICES.map(|(to, label)| Choice::new(label, to == place, change(Change::SidebarMenu(Edit::Put(item, to))))).to_vec()),
            Control::Buttons(vec![
                Button::new("위로", change(Change::SidebarMenu(Edit::Move(item, false)))).symbol("chevron.up").enabled(index > 0),
                Button::new("아래로", change(Change::SidebarMenu(Edit::Move(item, true)))).symbol("chevron.down").enabled(index < last),
            ]),
        ]))));
    }
    menu.push(switch("맨 아래에 사용량", s.pane_options.sidebar_usage, change(Change::SidebarUsage(!s.pane_options.sidebar_usage))));
    if s.pane_options.sidebar_usage && crate::band_layout() {
        for (id, title) in [("claude", "Claude 사용량"), ("codex", "Codex 사용량")] {
            menu.push(switch(title, !s.statusbar_hidden.contains(id), SettingsAction::ToggleStatusbarItem(id.to_owned())));
        }
    }
    menu.push(Row::new("", "", Some(Control::Buttons(vec![Button::new("기본값으로", change(Change::SidebarMenu(Edit::Reset)))]))));
    let menu = menu.info("위에 있을수록 왼쪽에 서고, 사이드바가 좁으면 아래 것부터 숨어요");
    let p = s.pane_options;
    let change = SettingsAction::PaneOption;
    let backdrop = Backdrop::of(s.window_glass, p.window_material);
    let mut backdrops = Group::new(Some("창 바탕")).row(Row::new("", "", Some(Control::Sketches(
        Backdrop::CHOICES.iter().map(|(item, label)| (
            Choice::new(*label, *item == backdrop, SettingsAction::WindowBackdrop(*item)), art(Sketch::Backdrop(*item)),
        )).collect(),
    ))));
    match backdrop {
        Backdrop::Solid => {}
        Backdrop::Material => backdrops.push(switch("테마 색으로 물들이기", p.material_tint, change(Change::MaterialTint(!p.material_tint)))),
        Backdrop::Clear => {
            let mut clear = slider("비치는 정도", RangeSetting::WindowTransparency, s.window_glass.transparency,
                Ramp(|value| RangeSetting::WindowTransparency.action(value)));
            if let Some(Control::Slider { min, .. }) = clear.control.as_mut() {
                *min = u32::from(WindowGlass::MIN_TRANSPARENCY);
            }
            backdrops.push(clear);
            backdrops.push(slider("뒤를 흐리게", RangeSetting::WindowBlur, s.window_glass.blur,
                Ramp(|value| RangeSetting::WindowBlur.action(value))));
            backdrops.push(slider("뒤를 밝게", RangeSetting::WindowBrightness, s.window_glass.brightness,
                Ramp(|value| RangeSetting::WindowBrightness.action(value))));
            backdrops.push(switch("다른 앱을 쓸 때는 불투명하게", s.window_glass.opaque_inactive, SettingsAction::ToggleOpaqueInactive));
        }
    }
    let header = Header::current();
    let mut shape = Group::new(Some("칸 모양"))
        .row(sketches("칸 밀도", [("편안", PaneOptions::COMFORTABLE, false), ("촘촘", PaneOptions::COMPACT, true)].map(|(label, (px, py), compact)| (
            label, (p.padding_x, p.padding_y) == (px, py), change(Change::Density(px, py)), Sketch::Density { compact },
        ))))
        .row(stepper("칸 가로 여백", p.padding_x, 0..=PaneOptions::MAX_PADDING, |n| format!("{n}px"), |n| change(Change::PaddingX(n))))
        .row(stepper("칸 세로 여백", p.padding_y, 0..=PaneOptions::MAX_PADDING, |n| format!("{n}px"), |n| change(Change::PaddingY(n))))
        .row(Row::new("여백에 프로그램 색 잇기", "", Some(Control::Segmented(
            Fill::CHOICES.map(|(item, _, label)| Choice::new(label, item == p.padding_fill, change(Change::PaddingFill(item)))).to_vec(),
        ))).info("vim처럼 화면을 통째로 칠하는 프로그램의 바탕을 여백까지 이어요"));
    if p.padding_fill != Fill::Off {
        shape.push(switch("칸 머리까지 잇기", p.padding_fill_header, change(Change::PaddingFillHeader(!p.padding_fill_header))));
    }
    let mut shape = shape
        .row(sketches("칸 머리", Header::CHOICES.map(|(item, _, label)| (label, item == header, SettingsAction::PaneHeader(item), Sketch::Header(item)))))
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
    shape.push(stepper("초점 없는 칸 글자 흐리기", p.inactive_dim, (0..=100).step_by(10), |n| format!("{n}%"),
        |n| change(Change::InactiveDim(n))));
    shape.push(stepper("초점 없는 칸 바탕 흐리기", p.inactive_surface, (0..=100).step_by(10), |n| format!("{n}%"),
        |n| change(Change::InactiveSurface(n))));

    let focus = Group::new(Some("나누기와 초점"))
        .row(switch("칸 자동 배치", p.autobalance, change(Change::Autobalance(!p.autobalance))))
        .row(switch("마우스를 따라 초점 이동", p.focus_follows_mouse, change(Change::FocusFollowsMouse(!p.focus_follows_mouse))))
        .row(Row::new("마지막 탭을 닫을 때", "", Some(Control::Popup(
            LastTab::CHOICES.map(|(item, _, label)| Choice::new(label, item == p.last_tab, change(Change::LastTab(item)))).to_vec(),
        ))))
        .row(stepper("닫은 칸 다시 열 수 있는 시간", p.close_grace,
            [0, 1, 2, 5, 10, 15, 30, 60, 120, PaneOptions::MAX_GRACE], |n| format!("{n}초"), |n| change(Change::CloseGrace(n))));

    let tabs = Group::new(Some("탭"))
        .row(stepper("탭에 보일 아이콘", p.tab_icons, 0..=PaneOptions::MAX_TAB_ICONS, icon_count, |n| change(Change::TabIcons(n)))
            .info("위에 선 방 탭은 방 안 칸을 이만큼까지 보여 줘요. 칸 안 탭은 하나예요"))
        .row(Row::new("탭 아이콘에 색 사용", "", Some(Control::Popup(
            IconColor::CHOICES.map(|(item, _, label)| Choice::new(label, item == p.tab_icon_color, change(Change::TabIconColor(item)))).to_vec(),
        ))))
        .row(switch("탭 줄을 가득 채우기", p.tabs_fill, change(Change::TabsFill(!p.tabs_fill))))
        .row(switch("프로그램과 폴더로 이름 짓기", p.generated_titles, change(Change::GeneratedTitles(!p.generated_titles)))
            .info("셸이 정한 제목 대신 도는 프로그램과 그 폴더를 보여요. 직접 붙인 이름과 AI 대화 제목은 그대로예요"));

    let quick_key = crate::app_actions::chord(crate::app_actions::QUICK).map(|chord| chord.label(true)).unwrap_or_default();
    let quick = Group::new(Some("빠른 터미널"))
        .row(Row::new("어디서나 여닫는 키", "", Some(Control::Key { id: crate::app_actions::QUICK, shown: quick_key })).info("다른 앱을 쓰다가도 이 키로 터미널을 불러요"))
        .row(sketches("붙일 곳", QuickEdge::CHOICES.map(|(item, _, label)| (label, item == p.quick_edge, change(Change::QuickEdge(item)), Sketch::Quick(item)))))
        .row(Row::new("띄울 화면", "", Some(Control::Popup(
            QuickScreen::CHOICES.map(|(item, _, label)| Choice::new(label, item == p.quick_screen, change(Change::QuickScreen(item)))).to_vec(),
        ))))
        .row(stepper("너비", p.quick_width, (20..=100).step_by(10), |n| format!("{n}%"), |n| change(Change::QuickWidth(n))))
        .row(stepper("높이", p.quick_height, (20..=100).step_by(5), |n| format!("{n}%"), |n| change(Change::QuickHeight(n))))
        .row(stepper("이 창만의 투명도", p.quick_transparency, (0..=100).step_by(10), |n| if n == 0 { "창 설정대로".into() } else { format!("{n}%") },
            |n| change(Change::QuickTransparency(n))))
        .row(switch("다른 창을 누르면 숨기기", p.quick_hide_on_blur, change(Change::QuickHideOnBlur(!p.quick_hide_on_blur))))
        .row(switch("화면 공유에서 숨기기", p.quick_private, change(Change::QuickPrivate(!p.quick_private))));
    let summon_key = crate::app_actions::chord(crate::app_actions::SUMMON).map(|chord| chord.label(true)).unwrap_or_default();
    let quick = quick.row(Row::new("카사텀을 부르는 키", "",
        Some(Control::Key { id: crate::app_actions::SUMMON, shown: summon_key })).info("어디서나 앱을 앞으로 부르고, 앞에 있으면 숨겨요"));
    let motion = Group::new(Some("움직임과 트랙패드"))
        .row(Row::new("움직임", "", Some(Control::Segmented(
            crate::motion::Style::CHOICES.map(|(item, _, label)| Choice::new(label, item == p.motion, change(Change::Motion(item)))).to_vec(),
        ))))
        .row(switch("벌리고 오므려 글자 크기 바꾸기", p.pinch_zoom, change(Change::PinchZoom(!p.pinch_zoom))))
        .row(Row::new("옆으로 쓸어 사이드바 여닫기", "", Some(Control::Segmented(
            Swipe::CHOICES.map(|(item, _, label)| Choice::new(label, item == p.sidebar_swipe, change(Change::SidebarSwipe(item)))).to_vec(),
        ))));
    let floating = Group::new(Some("떠 있는 창"))
        .row(sketches("접은 창이 설 구석", Spot::CORNERS.map(|(item, _, label)| (label, item == p.float_corner, change(Change::FloatCorner(item)), Sketch::Spot(item)))));

    Page { note: None, groups: vec![sidebar, menu, motion, backdrops, shape, focus, tabs, floating, quick] }
}

fn slider(label: &str, setting: RangeSetting, value: u8, action: Ramp) -> Row {
    let (min, max) = setting.bounds();
    Row::new(label, "", Some(Control::Slider { min, max, value: u32::from(value), unit: setting.unit(), action }))
}
