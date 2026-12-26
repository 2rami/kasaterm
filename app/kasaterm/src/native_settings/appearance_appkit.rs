//! 「외형」의 AppKit 폼 — wgpu 외형 쪽(`paint_appearance` · 팔레트 · 날씨 · 앱 하단바 · 세부)과 같은 묶음·값·동작이다.

use super::*;
use super::appkit_rows::sketches;
use super::sketches::{art, Bright, Sketch, Work};
use crate::macos_ui::settings::{Art, Button, Choice, Control, Group, Page, Row, RowArt};
use crate::weather::model::{self as wm, Change, Effect, Mood, RainAmount, RainStyle, WeatherTarget};

pub(super) fn appkit_page(s: &Snapshot) -> Page {
    let mut groups = themes(s);
    groups.push(look(s));
    if !crate::lite_mode() {
        groups.push(text(s));
    }
    groups.extend(custom_palette(s));
    let open = s.disclosures.contains("appearance-palette");
    groups.push(Group::new(None).row(fold("세부 색 고치기", "", open, "appearance-palette")));
    if open {
        groups.push(detail_colors(s));
    }
    Page { note: None, groups }
}

pub(super) fn weather_page(s: &Snapshot) -> Page {
    Page { note: None, groups: weather(s) }
}

pub(super) fn statusbar_page(s: &Snapshot) -> Page {
    Page { note: None, groups: statusbar(s) }
}

/// 자주 안 쓰는 묶음을 여닫는 줄.
fn fold(title: &'static str, note: &'static str, open: bool, id: &'static str) -> Row {
    Row::new(title, note, Some(Control::Buttons(vec![Button::target(if open { "접기" } else { "펼치기" }, Target::Disclosure(id))])))
}

fn look(s: &Snapshot) -> Group {
    let accents = theme::ACCENT_PRESETS
        .iter()
        .map(|(name, color)| (Choice::new(preset_label(name), s.accent == *name, SettingsAction::Accent((*name).to_owned())), [color[0], color[1], color[2]]))
        .collect();
    let [r, g, b, _] = theme::accent();
    let mut group = Group::new(Some("강조색과 모서리"))
        .row(Row::new("강조색", "", Some(Control::Swatches(accents))))
        .row(Row::new("직접 고르기", "", Some(Control::Color {
            rgb: [r, g, b],
            set: crate::macos_ui::settings::Paint(|rgb| SettingsAction::Accent(theme::hex_str(rgb))),
            reset: None,
        })));
    if !crate::lite_mode() {
        let shapes = theme::SHAPE_PRESETS.iter().map(|(key, label, _)| (
            Choice::new(preset_label(label), s.shape == *key, SettingsAction::Shape(key)), art(Sketch::Corner(key)),
        )).collect();
        group.push(Row::new("모서리", "", Some(Control::Sketches(shapes))));
    }
    group
}

/// 화면 밝기와 지금 쓰는 밝기의 테마 카드. 다른 밝기의 테마는 이름만 고른다 — 두 줄을 다 늘어놓으면 지금 화면이 어느 줄을 따르는지 헷갈린다.
fn themes(s: &Snapshot) -> Vec<Group> {
    let follow = s.theme == "system";
    let light_now = if follow {
        theme::system_theme_key() == "light"
    } else {
        s.palettes.iter().find(|p| p.key == s.theme).is_some_and(|p| p.light)
    };
    let of = |light: bool| s.palettes.iter().filter(move |p| p.key != "system" && p.light == light);
    let picked = if follow { if light_now { &s.system_light } else { &s.system_dark } } else { &s.theme };
    let cards = |light: bool, picked: &String| Some(Control::Tiles(of(light)
        .map(|p| (
            Choice::new(p.label.clone(), &p.key == picked, SettingsAction::PickTheme(light, p.key.clone())),
            Art { key: format!("palette:{:x}:{}", p.tint, p.key), image: palette_image },
        ))
        .collect()));
    let other = if light_now { &s.system_dark } else { &s.system_light };
    let mut actions = vec![
        Button::new("현재 색으로 복제", SettingsAction::StartCustomTheme),
        Button::new("테마 파일 가져오기", SettingsAction::ImportTheme),
    ];
    if !s.custom_active.is_empty() {
        actions.push(Button::new("색 초기화", SettingsAction::ResetCustomTheme));
    }
    let mut group = Group::new(Some("테마"))
        .row(sketches("화면 밝기", [
            ("시스템", follow, SettingsAction::ThemeMode("system".into()), Sketch::Bright(Bright::System)),
            ("밝게", !follow && light_now, SettingsAction::ThemeMode(s.system_light.clone()), Sketch::Bright(Bright::Light)),
            ("어둡게", !follow && !light_now, SettingsAction::ThemeMode(s.system_dark.clone()), Sketch::Bright(Bright::Dark)),
        ]))
        .row(Row::new("", "", cards(light_now, picked)));
    // 시스템을 따르지 않을 때 고르면 화면 밝기가 바로 뒤집혀, 그때는 위 「화면 밝기」로만 건너간다.
    if follow {
        group.push(Row::new(if light_now { "어두울 때 테마" } else { "밝을 때 테마" }, "", None));
        group.push(Row::new("", "", cards(!light_now, other)));
    }
    group.push(Row::new("새 테마", "", Some(Control::Buttons(actions))).info("Ghostty 테마 파일과 iTerm 색 파일을 읽어요"));
    vec![group]
}

fn detail_colors(s: &Snapshot) -> Group {
    use crate::terminal_text::Change as Text;
    let mut group = Group::new(None);
    for (index, hex) in s.palette_hex.iter().enumerate() {
        let rgb = theme::parse_hex(hex).unwrap_or([0, 0, 0]);
        group.push(Row::new(theme::palette_slot_label(index), "", Some(Control::ColorField { rgb, field: SettingsInput::PaletteHex(index) })));
    }
    let prefs = &s.terminal_text;
    group
        .row(Row::new("Display P3 색 공간", "", Some(Control::Switch {
            on: s.terminal_prefs.wide_color,
            toggle: SettingsAction::TerminalToggle("display_p3", !s.terminal_prefs.wide_color),
        })).info("색을 더 넓은 화면 색으로 읽어 진하게 보여요. 끄면 sRGB예요"))
        .row(Row::new("확장 테마 팔레트", "", Some(Control::Switch {
            on: prefs.extended_palette,
            toggle: SettingsAction::TerminalText(Text::ExtendedPalette(!prefs.extended_palette)),
        })).info("테마의 ANSI 16–255 색을 써요."))
        .row(Row::new("글자에 테마 색 적용", "", Some(Control::Switch {
            on: prefs.force_palette,
            toggle: SettingsAction::TerminalText(Text::ForcePalette(!prefs.force_palette)),
        })).info("RGB·확장 글자색을 가장 가까운 테마 색으로 바꿔요."))
}

fn custom_palette(s: &Snapshot) -> Option<Group> {
    if s.custom_active.is_empty() {
        return None;
    }
    let label = s.custom_themes.iter().find(|custom| custom.slug == s.custom_active).map_or(s.custom_active.as_str(), |custom| custom.label.as_str());
    let value = s.custom_theme_label_edit.as_ref().filter(|(slug, _)| slug == &s.custom_active).map_or(label, |(_, value)| value.as_str());
    Some(Group::new(Some("내 팔레트"))
        .row(Row::new("이름", "", Some(Control::Field { field: SettingsInput::CustomThemeLabel, value: value.to_owned(), placeholder: String::new() })))
        .row(Row::new("", "", Some(Control::Buttons(vec![
            Button::new("팔레트 삭제", SettingsAction::DeleteCustomTheme(s.custom_active.clone())).destructive(),
        ])))))
}

/// 「연결 기기」 쪽이 세운다.
pub(super) fn device_icons(s: &Snapshot) -> Group {
    let mut icons = Group::new(Some("기기 아이콘"));
    for row in s.device_icons.iter() {
        let name = crate::render::pane_identity::device_name(&row.label);
        let name = if row.local { format!("{name} · 이 기기") } else { name };
        let presets = crate::device_icons::PRESETS
            .iter()
            .map(|(key, label)| Choice::new(*label, row.choice == *key, SettingsAction::DeviceIcon(row.label.clone(), key.to_string())))
            .collect();
        let import = if row.choice == "custom" { "SVG 바꾸기" } else { "SVG 가져오기" };
        icons.push(
            Row::new(name, "", Some(Control::Inline(vec![
                Control::Popup(presets),
                Control::Buttons(vec![
                    Button::new(import, SettingsAction::ImportDeviceIcon(row.label.clone())),
                    Button::new("초기화", SettingsAction::DeviceIcon(row.label.clone(), "auto".into())),
                ]),
            ])))
            .icon(RowArt::new(Art { key: format!("device-icon:{}", row.icon), image: device_icon_image }, 18.0).template()),
        );
    }
    if s.device_icons.is_empty() { icons.footer("연결된 기기가 있으면 여기에 보여요") } else { icons }
}

/// 기기마다 다른 사이드바 색과 하는 중 날씨. 날씨는 「작업 표시」에서 날씨를 골라 둔 때만 내리므로 그때만 고르게 둔다.
pub(super) fn device_looks(s: &Snapshot) -> Group {
    let mut looks = Group::new(Some("기기 배경"));
    let falling = s.weather.enabled && s.weather.style == RainStyle::Showers && s.weather.indicator(crate::weather::indicator::Phase::Working).weather.is_some();
    for row in s.device_icons.iter() {
        let name = crate::render::pane_identity::device_name(&row.label);
        let name = if row.local { format!("{name} · 이 기기") } else { name };
        let mut picks = vec![Control::Popup(super::device_colors(row).into_iter().map(|(label, on, act)| Choice::new(label, on, act)).collect())];
        if falling { picks.push(Control::Popup(super::device_weathers(s, row).into_iter().map(|(label, on, act)| Choice::new(label, on, act)).collect())); }
        looks.push(Row::new(name, "", Some(Control::Inline(picks)))
            .icon(RowArt::new(Art { key: format!("device-icon:{}", row.icon), image: device_icon_image }, 18.0).template()));
    }
    looks.footer(if falling { "고른 색은 그 기기를 볼 때 사이드바와 창 바탕에 번지고, 날씨는 그 기기에서 일하는 칸에 내려요" }
        else { "고른 색은 그 기기를 볼 때 사이드바와 창 바탕에 번져요" })
}

fn text(s: &Snapshot) -> Group {
    let contrasts = theme::CONTRAST_PRESETS
        .iter()
        .map(|(label, value)| Choice::new(preset_label(label), s.min_contrast == *value, SettingsAction::MinContrast(label)))
        .collect();
    Group::new(Some("글꼴과 배율"))
        .row(Row::new("화면 글꼴", "", Some(Control::Dropdown(dropdown_items(s, &DropdownId::UiFont)))))
        .row(Row::new("화면 배율", "", Some(Control::Inline(vec![
            Control::Nudge { value: format!("{:.0}%", s.ui_zoom * 100.0), down: Some(SettingsAction::UiZoomDelta(-1)), up: Some(SettingsAction::UiZoomDelta(1)) },
            Control::Buttons(vec![Button::new("배율 1:1로 되돌리기", SettingsAction::ResetScale)]),
        ]))))
        .row(Row::new("최소 대비", "", Some(Control::Stepper(contrasts))))
}

fn weather(s: &Snapshot) -> Vec<Group> {
    let ws = &s.weather;
    let act = SettingsAction::Weather;
    let amounts = |make: &dyn Fn(RainAmount) -> Change, current: RainAmount, label: &dyn Fn(RainAmount) -> &'static str| {
        RainAmount::ALL.into_iter().map(|amount| Choice::new(label(amount), amount == current, act(make(amount)))).collect::<Vec<_>>()
    };
    let work = ws.style == RainStyle::Showers;
    let mark = ws.work_mark();
    let levels = ["없음", "약하게", "보통", "강하게"];
    let mut pick = Group::new(Some("캐릭터가 일하는 동안"))
        .row(sketches("", [
            ("비", mark == Some(wm::WorkMark::Rain), act(Change::WorkMark(wm::WorkMark::Rain)), Sketch::Work(Work::Rain)),
            ("프로세스바", mark == Some(wm::WorkMark::Bar), act(Change::WorkMark(wm::WorkMark::Bar)), Sketch::Work(Work::Bar)),
            ("끔", !ws.enabled, act(Change::Enabled(false)), Sketch::Work(Work::Off)),
        ]));
    if ws.enabled {
        pick.push(Row::new(if work { "세기" } else { "비 양" }, "", Some(Control::Stepper(amounts(
            &Change::Amount,
            ws.amount,
            &|amount| if work { levels[amount.index()] } else { amount.label() },
        )))));
    }
    if mark == Some(wm::WorkMark::Rain) {
        pick.push(Row::new("터미널 글자 뒤에도 내리기", "", Some(Control::Switch { on: ws.behind, toggle: act(Change::Behind(!ws.behind)) })));
    }
    let open = s.disclosures.contains("weather");
    let mut main = Group::new(None).row(Row::new("날씨 표현", "", Some(Control::Segmented(vec![
        Choice::new("작업 날씨", work, act(Change::Style(RainStyle::Showers))),
        Choice::new("리퀴드 비", !work, act(Change::Style(RainStyle::Liquid))),
    ]))));
    let os_off = !ws.ignore_os && ws.enabled && (s.weather_os.reduce_transparency || s.weather_os.reduce_motion);
    if work {
        let phase = s.weather_phase;
        let rule = ws.indicator(phase);
        let edges = [("위", 1), ("아래", 4), ("왼쪽", 8), ("오른쪽", 2)]
            .into_iter()
            .map(|(label, side)| Choice::new(label, rule.edges & side != 0, act(Change::StateEdge(phase, side))))
            .collect();
        main.push(Row::new("상태", "", Some(Control::Dropdown(dropdown_items(s, &DropdownId::WeatherPhase)))));
        main.push(Row::new("날씨 효과", "", Some(Control::Dropdown(dropdown_items(s, &DropdownId::WeatherCondition(phase))))));
        main.push(Row::new("프로세스바 위치", "", Some(Control::Toggles(edges))));
        main.push(Row::new("표면에 물방울 맺힘", "", Some(Control::Switch { on: ws.beads, toggle: act(Change::Beads(!ws.beads)) })));
    }
    if os_off {
        pick = pick.footer(match (s.weather_os.reduce_transparency, cfg!(windows)) {
            (true, false) => "macOS 「투명도 줄이기」가 켜져 있어 날씨를 그리지 않아요. 아래 「OS 설정 무시」로 바꿀 수 있어요",
            (true, true) => "Windows 「투명 효과」가 꺼져 있어 날씨를 그리지 않아요. 아래 「OS 설정 무시」로 바꿀 수 있어요",
            (false, false) => "macOS 「동작 줄이기」가 켜져 있어 날씨가 움직이지 않아요",
            (false, true) => "Windows 「애니메이션 효과」가 꺼져 있어 날씨가 움직이지 않아요",
        });
    }
    if os_off || ws.ignore_os && ws.enabled {
        pick.push(Row::new(
            "OS 설정 무시",
            "",
            Some(Control::Switch { on: ws.ignore_os, toggle: act(Change::IgnoreOs(!ws.ignore_os)) }),
        ).info("켜면 macOS 「동작 줄이기」「투명도 줄이기」를 따르지 않아요"));
    }
    let dir = wm::quarters(ws.wind_dir);
    let dir_text = match dir {
        0 => crate::native_strings::text("없음").into_owned(),
        d if d < 0 => format!("{} {:.2}", crate::native_strings::text("왼쪽"), -d as f32 / 4.0),
        d => format!("{} {:.2}", crate::native_strings::text("오른쪽"), d as f32 / 4.0),
    };
    let strength = (ws.wind_strength * 4.0).round() as u8;
    let tune = Group::new(Some("바람"))
        .row(Row::new("바람 방향", "", Some(Control::Nudge {
            value: dir_text,
            down: (dir > -4).then(|| act(Change::WindDir(dir - 1))),
            up: (dir < 4).then(|| act(Change::WindDir(dir + 1))),
        })))
        .row(Row::new("바람 세기", "", Some(Control::Nudge {
            value: format!("{}%", strength as u32 * 25),
            down: (strength > 0).then(|| act(Change::WindStrength(strength - 1))),
            up: (strength < 4).then(|| act(Change::WindStrength(strength + 1))),
        })));
    if !ws.enabled {
        return vec![pick];
    }
    pick.push(fold("자세히 맞추기", if mark.is_none() { "직접 맞춘 값을 쓰는 중이에요" } else { "" }, open, "weather"));
    if !open {
        return vec![pick];
    }
    let mut groups = vec![pick, main, tune];
    if ws.style == RainStyle::Liquid {
        let targets = WeatherTarget::ALL.iter().map(|&t| Choice::new(t.label(), ws.target == t, act(Change::Target(t)))).collect();
        groups.push(Group::new(Some("어디에"))
            .row(Row::new("비가 오는 곳", "", Some(Control::Segmented(targets))))
            .info("창을 우클릭해 「이 창 날씨」로 창마다 따로 정할 수 있고, 그 값이 여기보다 우선이에요. 「고른 창만」이면 거기서 고른 창에만 비가 와요"));
        let mut effects = Group::new(Some("효과"));
        for e in Effect::ALL {
            let on = e.get(&ws.effects);
            effects.push(Row::new(e.label(), "", Some(Control::Switch { on, toggle: act(Change::Effect(e, !on)) })));
        }
        let at = wm::REWET_STEPS.iter().position(|&v| v >= ws.rewet_secs).unwrap_or(wm::REWET_STEPS.len() - 1);
        effects.push(Row::new("젖는 시간", "", Some(Control::Nudge {
            value: wm::rewet_label(ws.rewet_secs),
            down: (at > 0).then(|| act(Change::Rewet(wm::REWET_STEPS[at - 1]))),
            up: (at + 1 < wm::REWET_STEPS.len()).then(|| act(Change::Rewet(wm::REWET_STEPS[at + 1]))),
        })));
        groups.push(effects);
        let mut status = Group::new(Some("캐릭터 상태")).row(Row::new(
            "캐릭터 상태 날씨",
            "",
            Some(Control::Switch { on: ws.by_status, toggle: act(Change::ByStatus(!ws.by_status)) }),
        ).info("캐릭터가 하는 일에 따라 그 창의 비 양이 바뀌어요"));
        if ws.by_status {
            for m in Mood::ALL {
                status.push(Row::new(m.label(), "", Some(Control::Stepper(amounts(&|a| Change::Status(m, a), m.get(ws), &|amount| amount.label())))));
            }
        }
        groups.push(status);
    }
    groups
}

/// 하단바 항목 id 의 'static 이름 — 색 입력(`SettingsInput::StatusbarHex`)이 쥔다.
const STATUSBAR_IDS: [&str; 9] = ["claude", "codex", "ports", "clipboard", "notes", "resources", "tunnel", "devices", "schedules"];

fn statusbar(s: &Snapshot) -> Vec<Group> {
    let mut items = Group::new(Some("앱 하단바")).row(Row::new("앱 하단바 높이", "", Some(Control::Nudge {
        value: format!("{:.0}px", s.status_h),
        down: (s.status_h > socket::STATUS_H_MIN).then(|| SettingsAction::StatusBarH((s.status_h - 2.0).max(socket::STATUS_H_MIN) as u32)),
        up: (s.status_h < socket::STATUS_H_MAX).then(|| SettingsAction::StatusBarH((s.status_h + 2.0).min(socket::STATUS_H_MAX) as u32)),
    })));
    let last = s.statusbar_order.len().saturating_sub(1);
    for (index, id) in s.statusbar_order.iter().enumerate() {
        let visible = !s.statusbar_hidden.contains(id);
        let mut parts = vec![Control::Switch { on: visible, toggle: SettingsAction::ToggleStatusbarItem(id.clone()) }];
        if let Some(field) = STATUSBAR_IDS.iter().find(|known| **known == id.as_str()) {
            let [r, g, b, _] = statusbar_item_color(s, id);
            parts.push(Control::ColorField { rgb: [r, g, b], field: SettingsInput::StatusbarHex(field) });
        }
        parts.push(Control::Buttons(vec![
            Button::new("위로", SettingsAction::MoveStatusbarItem(id.clone(), -1)).symbol("chevron.up").enabled(index > 0),
            Button::new("아래로", SettingsAction::MoveStatusbarItem(id.clone(), 1)).symbol("chevron.down").enabled(index < last),
        ]));
        items.push(Row::new(statusbar_widget_label(id), "", Some(Control::Inline(parts))));
    }
    let items = items.info("스위치는 보이기, 색은 그 항목의 강조색, 화살표는 순서예요");
    let mut usage = Group::new(Some("사용량에 보일 정보"));
    for (provider, title) in [("claude", "Claude"), ("codex", "Codex")] {
        let selected = s.statusbar_usage_fields.get(provider);
        let choices = [("account", "계정 별명"), ("email", "이메일"), ("session", "5시간"), ("weekly", "7일"), ("model", "모델별 한도")]
            .into_iter()
            .map(|(field, label)| Choice::new(
                label,
                selected.is_some_and(|values| values.iter().any(|value| value == field)),
                SettingsAction::ToggleStatusbarUsageField(provider.to_string(), field.to_string()),
            ))
            .collect();
        usage.push(Row::new(title, "", Some(Control::Toggles(choices))));
    }
    let rest = Group::new(Some("구분선과 기본값"))
        .row(Row::new("묶음 사이 구분선", "", Some(Control::Switch {
            on: s.statusbar_separators,
            toggle: SettingsAction::ToggleStatusbarSeparators,
        })).info("계정·작업 정보·기기 상태 묶음 사이에 얇은 선을 넣어요"))
        .row(Row::new("", "", Some(Control::Buttons(vec![Button::new("기본값으로", SettingsAction::ResetStatusbar)]))));
    vec![items, usage, rest]
}

/// 팔레트 견본 — 그 팔레트의 옆 목록 색 판에 글자 줄 셋(wgpu 팔레트 줄과 같은 꼴).
fn palette_image(key: &str) -> Option<objc2::rc::Retained<objc2_app_kit::NSImage>> {
    let (_, key) = key.strip_prefix("palette:")?.split_once(':')?;
    let palette = theme::palette_of(&crate::socket::read_settings(), key)?;
    let colors = palette.surface_colors();
    const SIZE: u32 = 108;
    let mut pixels = image::RgbaImage::new(SIZE, SIZE);
    let inside = |x: f32, y: f32, (left, top, width, height): (f32, f32, f32, f32), radius: f32| {
        let dx = (left + radius - x).max(x - (left + width - radius)).max(0.0);
        let dy = (top + radius - y).max(y - (top + height - radius)).max(0.0);
        (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0)
    };
    let lines = [(1.0, palette.fg), (0.63, palette.text_dim), (0.82, palette.text_dim)];
    for (x, y, pixel) in pixels.enumerate_pixels_mut() {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let mut color = colors.pane;
        let mut alpha = inside(fx, fy, (4.0, 4.0, 100.0, 100.0), 20.0);
        for (index, (portion, ink)) in lines.iter().enumerate() {
            let line = (24.0, 24.0 + index as f32 * 16.0, 60.0 * portion, 6.0);
            let cover = inside(fx, fy, line, 3.0);
            if cover > 0.0 {
                color = theme::lerp(color, *ink, cover);
            }
        }
        for (index, slot) in [1, 3, 2, 6, 4, 5].into_iter().enumerate() {
            let cover = inside(fx, fy, (24.0 + index as f32 * 10.4, 82.0, 8.0, 8.0), 4.0);
            if cover > 0.0 {
                let [r, g, b] = palette.ansi[slot];
                color = theme::lerp(color, [r, g, b, 255], cover);
            }
        }
        alpha *= 255.0;
        *pixel = image::Rgba([color[0], color[1], color[2], alpha.round() as u8]);
    }
    png_image(&pixels)
}

/// 기기 아이콘 — 그 이름의 앱 아이콘 SVG, 없으면 사용자가 가져온 SVG. 템플릿으로 글자색에 칠한다.
fn device_icon_image(key: &str) -> Option<objc2::rc::Retained<objc2_app_kit::NSImage>> {
    use objc2::AnyThread;
    let name = key.strip_prefix("device-icon:")?;
    let svg: std::sync::Arc<str> = match gpu::GpuRenderer::icon_svg(name) {
        Some(svg) => svg.into(),
        None => crate::device_icons::custom_svg(name)?,
    };
    objc2_app_kit::NSImage::initWithData(objc2_app_kit::NSImage::alloc(), &objc2_foundation::NSData::with_bytes(svg.as_bytes()))
}

fn png_image(pixels: &image::RgbaImage) -> Option<objc2::rc::Retained<objc2_app_kit::NSImage>> {
    use objc2::AnyThread;
    let mut png = std::io::Cursor::new(Vec::new());
    pixels.write_to(&mut png, image::ImageFormat::Png).ok()?;
    objc2_app_kit::NSImage::initWithData(objc2_app_kit::NSImage::alloc(), &objc2_foundation::NSData::with_bytes(png.get_ref()))
}
