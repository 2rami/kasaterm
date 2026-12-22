use super::*;
use crate::app_general::{Change, Icon, LoginItem};

/// 맨 위 새 버전 줄 — 앱 아이콘과 그 동그라미, 지금 버전·마지막 확인, 단추가 한 줄이다. 오른쪽 아래 카드·하단바와 같은 말을 한다.
const UPDATE_ROW_H: f32 = 64.0;

pub(super) fn updates(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    use crate::update_card;
    let now = std::time::Instant::now();
    let content = update_card::settings_content(
        update_card::current().as_ref(), &update_card::Facts::here(), update_card::last_checked(), std::time::SystemTime::now(),
    );
    let rect = (x, *y, w, UPDATE_ROW_H);
    let pressed = update_card::with_morph("settings", |morph| {
        morph.update(Some(content), now);
        update_card::paint_row(g, rect, s.app_icon, morph, theme::settings_card(), s.cursor, CTL_H, now)
    });
    for (action, r) in pressed {
        register_clipped(g, hits, Target::Setting(SettingsAction::Update(action)), r, HitCursor::Pointer);
        g.hover_pointer |= contains(r, s.cursor);
    }
    if !card_row(rect) {
        g.rect(x, *y + UPDATE_ROW_H - 1.0, w, 1.0, theme::with_alpha(theme::border(), 45));
    }
    *y += UPDATE_ROW_H;
    let automatic = s.general_update.automatic;
    toggle_row_hint(
        g, s, hits, x, y, w, "업데이트 자동 받기", AUTOMATIC_UPDATE_HINT, automatic,
        SettingsAction::AppGeneral(Change::AutomaticDownload(!automatic)),
    );
    close_card(g);
}

/// 맥만 쉴 때 스스로 다시 켠다 — Windows MSI 는 관리자 확인(UAC)을 사람이 눌러야 끝난다(`update_card::RELAUNCHES_ON_ITS_OWN`).
const AUTOMATIC_UPDATE_HINT: &str = if crate::update_card::RELAUNCHES_ON_ITS_OWN {
    "한 시간마다 확인해 스스로 받고, 창이 안 보이거나 1분 동안 손을 안 대면 다시 켜요"
} else {
    "한 시간마다 확인해 스스로 받아요. 다시 켜기와 관리자 확인은 직접 눌러요"
};

pub(super) fn startup(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    *y += 8.0;
    section_title(g, x, *y, "앱 시작", "");
    *y += 54.0;
    let login = s.login_item;
    if matches!(login, LoginItem::Unavailable) {
        flat_row(g, x, *y, w, "로그인할 때 열기", if cfg!(windows) {
            "Windows 설치 버전에서 시작 프로그램을 설정할 수 있어요"
        } else {
            "macOS 13 이상에서 서명된 앱으로 설정할 수 있어요"
        }, w);
        *y += ROW_H;
    } else {
        #[cfg(target_os = "macos")]
        let hint = if matches!(login, LoginItem::NeedsApproval) {
            "시스템 설정의 일반 › 로그인 항목 및 확장 프로그램에서 허용해 주세요"
        } else {
            ""
        };
        #[cfg(not(target_os = "macos"))]
        let hint = "";
        toggle_row_hint(
            g, s, hits, x, y, w, "로그인할 때 열기", hint, login.requested(),
            SettingsAction::AppGeneral(Change::LoginItem(!login.requested())),
        );
    }
    toggle_row_hint(
        g, s, hits, x, y, w, "켤 때 창 띄우기", "끄면 창 없이 시작해요. 앱 아이콘을 눌러 창을 열어요", s.show_window_on_launch,
        SettingsAction::AppGeneral(Change::ShowWindow(!s.show_window_on_launch)),
    );
}

pub(super) fn app_icon(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    *y += 8.0;
    section_title(g, x, *y, "앱 아이콘", "");
    *y += 54.0;
    #[cfg(target_os = "macos")]
    {
        use crate::app_general::IconLocation;
        let locations = IconLocation::ALL.map(|location| {
            (location.label(), location == s.app_icon_location, SettingsAction::AppGeneral(Change::IconLocation(location)))
        });
        choice_row(g, s, hits, x, y, w, "아이콘 표시 위치", &locations);
        *y += 8.0;
    }
    close_card(g);

    let gap = 8.0;
    let height = 96.0;
    let columns = if w < 336.0 { 2 } else { 4 };
    let width = ((w - gap * (columns - 1) as f32) / columns as f32).min(108.0);
    for (index, icon) in Icon::ALL.into_iter().enumerate() {
        let rect = (
            x + (index % columns) as f32 * (width + gap),
            *y + (index / columns) as f32 * (height + gap),
            width,
            height,
        );
        let selected = icon == s.app_icon;
        choice_card(g, s, hits, rect, selected, Target::Setting(SettingsAction::AppGeneral(Change::Icon(icon))));
        paint_icon_sample(g, icon, rect);
        let text_rect = (rect.0 + 5.0, rect.1 + 69.0, rect.2 - 10.0, 21.0);
        let label = fit(g, &crate::native_strings::text(icon.label()), text_rect.2, 11.0, selected);
        let metrics = g.chrome_text_metrics(&label, 11.0, selected);
        let (tx, ty) = metrics.centered_origin(text_rect, g.scale());
        draw_text(g, tx, ty, &label, 11.0, theme::text(), selected);
    }
    *y += Icon::ALL.len().div_ceil(columns) as f32 * (height + gap) - gap;
}

fn paint_icon_sample(g: &mut gpu::GpuRenderer, icon: Icon, rect: Rect) {
    let size = 54.0_f32.min(rect.2 - 10.0);
    icon.queue_image(g, rect.0 + (rect.2 - size) / 2.0, rect.1 + 10.0, size);
}

/// 「앱 일반」의 AppKit 폼 — 위 wgpu 쪽과 같은 묶음·행·값·동작이다. 글 칸은 시스템 IME 로 받는다.
#[cfg(target_os = "macos")]
pub(super) fn appkit_page(s: &Snapshot) -> crate::macos_ui::settings::Page {
    use crate::app_general::IconLocation;
    use crate::macos_ui::settings::{Choice, Control, Group, Page, Ramp, Row};

    let accent = theme::accent();
    let automatic = s.general_update.automatic;
    let updates = Group::new(None)
        .row(Row::new("", "", Some(Control::Notice(update_notice(s.app_icon, accent)))))
        .row(Row::new("업데이트 자동 받기", AUTOMATIC_UPDATE_HINT, Some(Control::Switch {
            on: automatic,
            toggle: SettingsAction::AppGeneral(Change::AutomaticDownload(!automatic)),
        })));

    let login = s.login_item;
    let login_row = if matches!(login, LoginItem::Unavailable) {
        Row::new("로그인할 때 열기", "macOS 13 이상에서 서명된 앱으로 설정할 수 있어요", None)
    } else {
        let hint = if matches!(login, LoginItem::NeedsApproval) {
            "시스템 설정의 일반 › 로그인 항목 및 확장 프로그램에서 허용해 주세요"
        } else {
            ""
        };
        Row::new("로그인할 때 열기", hint, Some(Control::Switch {
            on: login.requested(),
            toggle: SettingsAction::AppGeneral(Change::LoginItem(!login.requested())),
        }))
    };
    let startup = Group::new(Some("앱 시작")).row(login_row).row(Row::new(
        "켤 때 창 띄우기",
        "끄면 창 없이 시작해요. 앱 아이콘을 눌러 창을 열어요",
        Some(Control::Switch {
            on: s.show_window_on_launch,
            toggle: SettingsAction::AppGeneral(Change::ShowWindow(!s.show_window_on_launch)),
        }),
    ));

    let locations = IconLocation::ALL
        .map(|location| Choice::new(location.label(), location == s.app_icon_location, SettingsAction::AppGeneral(Change::IconLocation(location))))
        .to_vec();
    let tiles = Icon::ALL
        .into_iter()
        .map(|icon| (Choice::new(icon.label(), icon == s.app_icon, SettingsAction::AppGeneral(Change::Icon(icon))), icon_art(icon, accent)))
        .collect();
    let icons = Group::new(Some("앱 아이콘"))
        .row(Row::new("아이콘 표시 위치", "", Some(Control::Popup(locations))))
        .row(Row::new("", "", Some(Control::Tiles(tiles))));

    let custom_cwd = s.cwd_mode != "last" && s.cwd_mode != "home";
    let mut files = Group::new(Some("언어와 파일"))
        .row(Row::new("언어", "", Some(Control::Popup(vec![
            Choice::new("한국어", s.language == "ko", SettingsAction::UiLanguage("ko")),
            Choice::new("English", s.language == "en", SettingsAction::UiLanguage("en")),
        ]))))
        .row(Row::new("새 방의 시작 폴더", "", Some(Control::Popup(vec![
            Choice::new("마지막 위치", s.cwd_mode == "last", SettingsAction::CwdMode("last")),
            Choice::new("홈", s.cwd_mode == "home", SettingsAction::CwdMode("home")),
            Choice::new("직접 지정", custom_cwd, SettingsAction::CwdMode("custom")),
        ]))));
    if custom_cwd {
        files.push(Row::new("시작 폴더", "", Some(Control::Field {
            field: SettingsInput::CwdPath,
            value: s.cwd_mode.clone(),
            placeholder: String::new(),
        })));
    }
    let app_mode = matches!(s.file_open_mode.as_str(), "app" | "system");
    files.push(Row::new("파일을 여는 곳", "", Some(Control::Segmented(vec![
        Choice::new("kasaterm", s.file_open_mode == "builtin", SettingsAction::FileOpenMode("builtin")),
        Choice::new("앱", app_mode, SettingsAction::FileOpenMode("app")),
        Choice::new("터미널", s.file_open_mode == "terminal", SettingsAction::FileOpenMode("terminal")),
    ]))));
    if app_mode {
        let mut apps: Vec<_> = s.open_apps.iter()
            .map(|(name, short)| Choice::new(short.clone(), s.file_open_app == *name, SettingsAction::FileOpenApp(name.clone())))
            .collect();
        apps.push(Choice::new("기본 앱", s.file_open_app.is_empty(), SettingsAction::FileOpenApp(String::new())));
        files.push(Row::new("파일을 여는 앱", "", Some(Control::Popup(apps))));
    }
    if s.file_open_mode == "terminal" {
        files.push(Row::new("편집기 명령", "", Some(Control::Field {
            field: SettingsInput::FileOpenCmd,
            value: s.file_open_cmd.clone(),
            placeholder: String::new(),
        })));
    }
    files.push(Row::new("파일 트리 기본으로 열기", "", Some(Control::Switch {
        on: s.file_tree_default,
        toggle: SettingsAction::ToggleFileTree,
    })));

    let mut autosave: Vec<_> = [(0, "끔"), (1000, "1초"), (3000, "3초"), (10000, "10초")]
        .into_iter()
        .map(|(ms, label)| (ms, Choice::new(label, ms == s.autosave_ms, SettingsAction::AutosaveDelay(ms))))
        .collect();
    if !autosave.iter().any(|(_, choice)| choice.on) {
        autosave.push((s.autosave_ms, Choice::new(format!("{}ms", s.autosave_ms), true, SettingsAction::AutosaveDelay(s.autosave_ms))));
        autosave.sort_by_key(|(ms, _)| *ms);
    }
    let (min, max) = RangeSetting::WheelSpeed.bounds();
    let editing = Group::new(Some("편집과 스크롤"))
        .row(Row::new("편집기 자동 저장", "", Some(Control::Stepper(autosave.into_iter().map(|(_, choice)| choice).collect()))))
        .row(Row::new("휠 스크롤 속도", "", Some(Control::Slider {
            min,
            max,
            value: (s.wheel_gain * 100.0).round() as u32,
            unit: RangeSetting::WheelSpeed.unit(),
            action: Ramp(|value| RangeSetting::WheelSpeed.action(value)),
        })))
        .row(Row::new("부드러운 스크롤", "터미널 지난 줄을 미끄러지듯 넘겨요", Some(Control::Switch {
            on: s.terminal_prefs.smooth_scroll,
            toggle: SettingsAction::TerminalToggle("smooth_scroll", !s.terminal_prefs.smooth_scroll),
        })));

    let mut groups = vec![updates, startup, icons, files, editing];
    if crate::verification_run() && std::env::var_os("KASATERM_AUTOSETTINGS_PARTS").is_some() {
        groups.push(parts_probe(s));
    }
    Page { note: None, groups }
}

/// 검증 리그(`KASATERM_AUTOSETTINGS_PARTS=1`) — 아직 쪽이 안 쓰는 부품을 한 묶음에 모두 세워 본다. 동작은 리그 설정에만 닿는 것만 쓴다.
#[cfg(target_os = "macos")]
fn parts_probe(s: &Snapshot) -> crate::macos_ui::settings::Group {
    use crate::macos_ui::settings::{Button, Choice, Control, Group, Meter, Paint, Row, RowArt};
    use crate::terminal_preferences::SelectionColor;
    let accent = theme::accent();
    Group::new(Some("부품 시험"))
        .row(Row::new("여러 개 켜기", "칸마다 따로", Some(Control::Toggles(vec![
            Choice::new("파일 트리", s.file_tree_default, SettingsAction::ToggleFileTree),
            Choice::new("3초 저장", s.autosave_ms == 3000, SettingsAction::AutosaveDelay(if s.autosave_ms == 3000 { 0 } else { 3000 })),
        ]))))
        .row(Row::new("비밀 글", "", Some(Control::Secret { field: SettingsInput::DeviceAccountPassword, value: "••••".into(), placeholder: "비밀번호".into() })))
        .row(Row::new("여러 줄 글", "피드백 초안", Some(Control::Area { field: SettingsInput::FeedbackBody, value: s.feedback_body.clone(), lines: 4 })))
        .row(Row::new("동작 목록", "", Some(Control::Menu { title: "고르기".into(), items: vec![
            Button::new("파일 트리 뒤집기", SettingsAction::ToggleFileTree),
            Button::new("끈 항목", SettingsAction::ToggleFileTree).enabled(false),
        ] })))
        .row(Row::new("선택 글자색", "", Some(Control::Color {
            rgb: s.terminal_prefs.selection_color(SelectionColor::Foreground).unwrap_or([200, 200, 200]),
            set: Paint(|rgb| SettingsAction::SelectionColor(SelectionColor::Foreground, Some(rgb))),
            reset: Some(Button::new("팔레트 기본", SettingsAction::SelectionColor(SelectionColor::Foreground, None))),
        })))
        .row(Row::new("사용량", "", Some(Control::Meters(vec![
            Meter { label: "5시간".into(), pct: 0.42, detail: "2시간 뒤 재설정".into(), stale: false },
            Meter { label: "7일".into(), pct: 0.8, detail: "오래된 값".into(), stale: true },
        ]))))
        .row(Row::new("큰 그림", "", Some(Control::Picture { art: icon_art(Icon::Sakura, accent), height: 96.0 })))
        .row(Row::new("글꼴 견본", "", Some(Control::Canvas { id: "terminal-sample", height: 96.0 })))
        .row(Row::new("그림 단추", "주의 설명은 빨강", Some(Control::Buttons(vec![
            Button::new("지우기", SettingsAction::ToggleFileTree).symbol("trash").destructive(),
            Button::target("테마 관리", crate::native_settings::Target::Category(SettingsCat::Theme)).primary(),
        ]))).warn().icon(RowArt::new(icon_art(Icon::Rain, accent), 24.0).round()))
        .footer_error("묶음 아래 글 — 오류면 빨강")
}

/// 맨 위 새 버전 줄 — wgpu 줄(`updates`)·오른쪽 아래 카드·하단바와 같은 `update_card::settings_content` 를 AppKit 카드로 옮긴다.
/// 동그라미 안 그림은 `update_card::glyph_name`(그 이름의 SVG), 도는 것·차는 것은 시스템 진행 표시다.
#[cfg(target_os = "macos")]
fn update_notice(icon: Icon, accent: [u8; 4]) -> crate::macos_ui::settings::Notice {
    use crate::macos_ui::settings::{Art, Mark, Notice, Tone};
    use crate::update_card::{self, Badge};
    let content = update_card::settings_content(
        update_card::current().as_ref(), &update_card::Facts::here(), update_card::last_checked(), std::time::SystemTime::now(),
    );
    let mark = match content.badge {
        Badge::Hidden => None,
        Badge::Spin => Some(Mark::Spin),
        Badge::Fill(progress) => Some(Mark::Fill(progress)),
        badge => update_card::glyph_name(badge, std::time::Instant::now()).map(|key| Mark::Glyph {
            art: Art { key, image: badge_image },
            tone: match badge {
                Badge::Done => Tone::Success,
                Badge::Alert => Tone::Warning,
                _ => Tone::Accent,
            },
        }),
    };
    Notice {
        icon: icon_art(icon, accent),
        mark,
        title: content.title,
        body: content.body,
        warn: content.warn,
        buttons: content.buttons.into_iter().map(|(label, action)| (label.to_owned(), SettingsAction::Update(action))).collect(),
        disabled: content.disabled,
    }
}

#[cfg(target_os = "macos")]
fn badge_image(key: &str) -> Option<objc2::rc::Retained<objc2_app_kit::NSImage>> {
    use objc2::AnyThread;
    let svg = crate::update_card::frame_svg(key).or_else(|| gpu::GpuRenderer::icon_svg(key))?;
    objc2_app_kit::NSImage::initWithData(objc2_app_kit::NSImage::alloc(), &objc2_foundation::NSData::with_bytes(svg.as_bytes()))
}

#[cfg(target_os = "macos")]
fn icon_art(icon: Icon, accent: [u8; 4]) -> crate::macos_ui::settings::Art {
    let key = if icon == Icon::Accent {
        format!("app-icon-accent:{:02x}{:02x}{:02x}", accent[0], accent[1], accent[2])
    } else {
        format!("app-icon:{}", icon.key())
    };
    crate::macos_ui::settings::Art { key, image: icon_image }
}

#[cfg(target_os = "macos")]
fn icon_image(key: &str) -> Option<objc2::rc::Retained<objc2_app_kit::NSImage>> {
    let (icon, accent) = if let Some(hex) = key.strip_prefix("app-icon-accent:") {
        let rgb = u32::from_str_radix(hex, 16).ok()?;
        (Icon::Accent, [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255])
    } else {
        let name = key.strip_prefix("app-icon:")?;
        (Icon::ALL.into_iter().find(|icon| icon.key() == name)?, [0; 4])
    };
    icon.ns_image(accent)
}
