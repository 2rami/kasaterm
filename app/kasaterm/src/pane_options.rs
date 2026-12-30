use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};
use std::time::Duration;

use serde_json::{Value, json};

use crate::pane_fill::Fill;
use crate::{App, ImeFocus, socket, theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Header {
    Handle,
    Always,
    Hover,
    Hidden,
}

static HEADER: AtomicU8 = AtomicU8::new(Header::Handle as u8);

impl Header {
    pub(crate) const CHOICES: [(Self, &'static str, &'static str); 4] = [
        (Self::Always, "bar", "항상"),
        (Self::Hover, "hover", "마우스를 올릴 때"),
        (Self::Hidden, "hidden", "숨김"),
        (Self::Handle, "handle", "칸을 나눴을 때"),
    ];

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        Self::CHOICES.iter().find(|(_, key, _)| *key == id).map(|(header, _, _)| *header)
    }

    pub(crate) fn id(self) -> &'static str {
        choice_id(self, &Self::CHOICES)
    }

    /// 맨 윗줄 칸의 머리가 제목 띠를 겸하는 동안(맥 본창, 도구 막대를 숨기지 않았을 때)은 늘 서 있어야 해서 고를 것이 없다. 예전에 고른 값도 여기서는 쓰지 않는다.
    pub(crate) fn current() -> Self {
        if crate::rex_band() { return Self::Handle; }
        match HEADER.load(Ordering::Relaxed) {
            1 => Self::Always,
            2 => Self::Hover,
            3 => Self::Hidden,
            _ => Self::Handle,
        }
    }

    pub(crate) fn set(self) -> bool {
        HEADER.swap(self as u8, Ordering::Relaxed) != self as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum FocusColor {
    Automatic,
    Accent,
    Palette,
    Text,
}

impl FocusColor {
    pub(crate) const CHOICES: [(Self, &'static str, &'static str); 4] = [
        (Self::Automatic, "auto", "캐릭터 색"),
        (Self::Accent, "accent", "강조색"),
        (Self::Palette, "palette", "팔레트"),
        (Self::Text, "text", "글자색"),
    ];

    fn color(self, palette_index: u8) -> Option<[u8; 4]> {
        match self {
            Self::Automatic => None,
            Self::Accent => Some(theme::accent()),
            Self::Palette => {
                let [r, g, b] = theme::ansi16(palette_index.into());
                Some([r, g, b, 255])
            }
            Self::Text => Some(theme::fg()),
        }
    }
}

static FOCUS: [AtomicU8; 2] = [AtomicU8::new(0), AtomicU8::new(0)];
/// 지금 보는 칸에 있는 캐릭터의 색(0x00RRGGBB)과 켜짐(최상위 비트). 셸처럼 캐릭터가 없으면 0.
static WATCHED: AtomicU32 = AtomicU32::new(0);

pub(crate) fn set_watched(character: Option<[u8; 4]>) {
    WATCHED.store(character.map_or(0, |c| 1 << 31 | u32::from(c[0]) << 16 | u32::from(c[1]) << 8 | u32::from(c[2])), Ordering::Relaxed);
}

/// 보는 칸을 두르는 색. 창 테두리와 사이드바 배치도 칸이 여기 한 곳에서 받는다 — 따로 정하던 때는 창은 캐릭터 색, 배치도는 흰색이라
/// 같은 칸을 가리키는지 안 읽혔다.
pub(crate) fn focus_tone() -> [u8; 4] {
    let choice = FocusColor::CHOICES.get(usize::from(FOCUS[0].load(Ordering::Relaxed))).map_or(FocusColor::Automatic, |c| c.0);
    let watched = WATCHED.load(Ordering::Relaxed);
    choice.color(FOCUS[1].load(Ordering::Relaxed))
        .or((watched != 0).then_some([(watched >> 16) as u8, (watched >> 8) as u8, watched as u8, 255]))
        .unwrap_or_else(theme::accent)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LastTab {
    Default,
    CloseRoom,
    KeepRoom,
}

impl LastTab {
    pub(crate) const CHOICES: [(Self, &'static str, &'static str); 3] = [
        (Self::Default, "default", "기본"),
        (Self::CloseRoom, "close_room", "방 닫기"),
        (Self::KeepRoom, "keep_room", "방 남기기"),
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side { Left, Center, Right }

/// 창 가장자리의 한 자리 — 앱 안 알림과 접은 떠 있는 창이 설 곳.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Spot {
    pub side: Side,
    pub bottom: bool,
}

impl Spot {
    const fn new(side: Side, bottom: bool) -> Self { Self { side, bottom } }

    pub(crate) const CORNERS: [(Self, &'static str, &'static str); 4] = [
        (Self::new(Side::Right, true), "bottom_right", "오른쪽 아래"),
        (Self::new(Side::Left, true), "bottom_left", "왼쪽 아래"),
        (Self::new(Side::Right, false), "top_right", "오른쪽 위"),
        (Self::new(Side::Left, false), "top_left", "왼쪽 위"),
    ];
    pub(crate) const NOTICE: [(Self, &'static str, &'static str); 6] = [
        (Self::new(Side::Center, false), "top", "가운데 위"),
        (Self::new(Side::Left, false), "top_left", "왼쪽 위"),
        (Self::new(Side::Right, false), "top_right", "오른쪽 위"),
        (Self::new(Side::Left, true), "bottom_left", "왼쪽 아래"),
        (Self::new(Side::Center, true), "bottom", "가운데 아래"),
        (Self::new(Side::Right, true), "bottom_right", "오른쪽 아래"),
    ];
}

/// 어떤 쓸어넘기기로 사이드바를 여닫나.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Swipe { Plain, Option, Off }

impl Swipe {
    pub(crate) const CHOICES: [(Self, &'static str, &'static str); 3] = [
        (Self::Plain, "swipe", "두 손가락"),
        (Self::Option, "option_swipe", "⌥ 누르고"),
        (Self::Off, "off", "끔"),
    ];
}

/// 사이드바의 방·칸 이름 크기.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum SidebarText { Normal, Small, Large, System }

static SIDEBAR_TEXT: AtomicU8 = AtomicU8::new(SidebarText::Normal as u8);

impl SidebarText {
    /// 「시스템 따름」은 시스템 설정의 사이드바 아이콘 크기를 읽는다 — 그 값이 있는 맥에만 둔다.
    pub(crate) const CHOICES: &'static [(Self, &'static str, &'static str)] = &[
        (Self::Normal, "normal", "보통"),
        (Self::Small, "small", "작게"),
        (Self::Large, "large", "크게"),
        #[cfg(target_os = "macos")]
        (Self::System, "system", "시스템 따름"),
    ];

    fn set(self) {
        let shown = if self == Self::System { system_sidebar_text() } else { self };
        SIDEBAR_TEXT.store(shown as u8, Ordering::Relaxed);
    }
}

/// 보통일 때 `base` 인 사이드바 이름의 지금 크기. 글자가 흐려지지 않게 반 포인트 단위로 맞춘다.
pub(crate) fn sidebar_title(base: f32) -> f32 {
    let scale = match SIDEBAR_TEXT.load(Ordering::Relaxed) {
        1 => 0.9,
        2 => 1.14,
        _ => return base,
    };
    (base * scale * 2.0).round() / 2.0
}

fn system_sidebar_text() -> SidebarText {
    #[cfg(target_os = "macos")]
    {
        // 1 작게 · 2 중간 · 3 크게. 고른 적이 없으면 0 이다.
        let key = objc2_foundation::NSString::from_str("NSTableViewDefaultSizeMode");
        match objc2_foundation::NSUserDefaults::standardUserDefaults().integerForKey(&key) {
            1 => return SidebarText::Small,
            3 => return SidebarText::Large,
            _ => {}
        }
    }
    SidebarText::Normal
}

/// 탭의 프로그램 아이콘에 색을 쓸 자리. 얼굴·하네스 로고는 늘 제 색이다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IconColor { Always, FocusedPane, ActiveTab, Never }

impl IconColor {
    pub(crate) const CHOICES: [(Self, &'static str, &'static str); 4] = [
        (Self::Always, "always", "항상"),
        (Self::FocusedPane, "focused_pane", "초점 칸만"),
        (Self::ActiveTab, "active_tab", "지금 탭만"),
        (Self::Never, "never", "안 씀"),
    ];

    /// 예전 설정은 켬·끔이었다.
    fn read(value: &Value) -> Self {
        let id = value.as_str().unwrap_or(if value == true { "always" } else { "never" });
        Self::CHOICES.iter().find(|(_, key, _)| *key == id).map_or(Self::Never, |(item, _, _)| *item)
    }

    pub(crate) fn shows(self, focused_pane: bool, active_tab: bool) -> bool {
        match self {
            Self::Always => true,
            Self::FocusedPane => focused_pane && active_tab,
            Self::ActiveTab => active_tab,
            Self::Never => false,
        }
    }
}

/// 빠른 터미널이 붙을 가장자리.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QuickEdge { None, Top, Left, Right, Bottom }

impl QuickEdge {
    pub(crate) const CHOICES: [(Self, &'static str, &'static str); 5] = [
        (Self::Top, "top", "위"),
        (Self::Left, "left", "왼쪽"),
        (Self::Right, "right", "오른쪽"),
        (Self::Bottom, "bottom", "아래"),
        (Self::None, "none", "가운데에 띄우기"),
    ];
}

/// 빠른 터미널을 띄울 화면.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QuickScreen { Pointer, Window, MenuBar }

impl QuickScreen {
    pub(crate) const CHOICES: [(Self, &'static str, &'static str); 3] = [
        (Self::Pointer, "pointer", "마우스가 있는 화면"),
        (Self::Window, "window", "쓰던 창이 있는 화면"),
        (Self::MenuBar, "menu_bar", "메뉴 막대가 있는 화면"),
    ];
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PaneOptions {
    pub padding_x: u8,
    pub padding_y: u8,
    pub highlight: bool,
    pub focus_color: FocusColor,
    pub focus_palette_index: u8,
    pub focus_opacity: u8,
    pub inactive_dim: u8,
    /// 초점 없는 칸 바탕을 창 바탕 쪽으로 물리는 몫(%).
    pub inactive_surface: u8,
    /// 화면을 통째로 칠하는 프로그램의 바탕을 여백까지 잇는다.
    pub padding_fill: Fill,
    pub padding_fill_header: bool,
    pub sidebar_swipe: Swipe,
    pub sidebar_text: SidebarText,
    pub toolbar: crate::band::Mode,
    pub autobalance: bool,
    pub focus_follows_mouse: bool,
    pub last_tab: LastTab,
    pub close_grace: u16,
    pub tab_icon_color: IconColor,
    /// 탭 하나에 보일 아이콘 수. 위에 선 방 탭은 방 안 칸을 이만큼까지, 칸 안 탭은 하나까지 보인다.
    pub tab_icons: u8,
    pub tabs_fill: bool,
    /// 셸이 정한 제목 대신 도는 프로그램과 폴더로 탭·칸 이름을 짓는다.
    pub generated_titles: bool,
    pub motion: crate::motion::Style,
    /// 칸 밖 바탕에 맥 재질을 깐다. 끄면 테마 색으로 칠한다.
    pub window_material: bool,
    /// 재질 위에 테마 색을 진하게 얹는다.
    pub material_tint: bool,
    /// 보는 기기의 색을 앱에 입히는 정도.
    pub device_tint: crate::device_tint::DeviceTint,
    pub float_corner: Spot,
    pub notice_spot: Spot,
    /// 트랙패드로 오므리고 벌려 칸 글자를 키우고 줄인다.
    pub pinch_zoom: bool,
    /// 활동 보기를 방별로 묶는다(끄면 급한 순).
    pub activity_by_room: bool,
    /// 활동 보기에 쉬는 에이전트 칸도 넣는다.
    pub activity_idle: bool,
    /// 사이드바 이름 줄의 메뉴.
    pub sidebar_menu: crate::sidebar_menu::Menu,
    /// 기기를 이름 뒤에 접지 않고 한 줄로 늘어놓는다.
    pub device_row: bool,
    /// 방을 접고 펼 수 있게 한다. 끄면 모든 방의 칸이 늘 보인다.
    pub rooms_fold: bool,
    /// 맨 윗줄의 사용량 물방울.
    pub sidebar_usage: bool,
    pub quick_edge: QuickEdge,
    pub quick_screen: QuickScreen,
    /// 빠른 터미널만의 바탕 투명도(%). 0 이면 창 투명도를 따른다.
    pub quick_transparency: u8,
    /// 화면에서 차지하는 몫(%).
    pub quick_width: u8,
    pub quick_height: u8,
    pub quick_hide_on_blur: bool,
    /// 화면 공유·녹화·캡처에서 뺀다.
    pub quick_private: bool,
}

impl PaneOptions {
    pub(crate) const COMFORTABLE: (u8, u8) = (6, 0);
    pub(crate) const COMPACT: (u8, u8) = (2, 0);
    pub(crate) const MAX_PADDING: u8 = 32;
    pub(crate) const MAX_GRACE: u16 = 300;
    pub(crate) const MAX_TAB_ICONS: u8 = 5;

    pub(crate) fn load(settings: &Value) -> Self {
        let number = |key: &str, default: u64, max: u64| {
            settings[key].as_u64().unwrap_or(default).min(max)
        };
        let toggle = |key: &str, default| settings[key].as_bool().unwrap_or(default);
        Self {
            padding_x: number("pane_padding_x", Self::COMFORTABLE.0.into(), Self::MAX_PADDING.into()) as u8,
            padding_y: number("pane_padding_y", Self::COMFORTABLE.1.into(), Self::MAX_PADDING.into()) as u8,
            highlight: toggle("pane_focus_highlight", true),
            focus_color: read_choice(settings, "pane_focus_color", &FocusColor::CHOICES),
            focus_palette_index: number("pane_focus_palette_index", 4, 15) as u8,
            focus_opacity: number("pane_focus_opacity", 100, 100) as u8,
            inactive_dim: number("pane_inactive_dim", 30, 100) as u8,
            inactive_surface: number("pane_inactive_surface_dim", 0, 100) as u8,
            padding_fill: read_choice(settings, "pane_padding_fill", &Fill::CHOICES),
            padding_fill_header: toggle("pane_padding_fill_header", false),
            sidebar_swipe: read_choice(settings, "sidebar_swipe", &Swipe::CHOICES),
            sidebar_text: read_choice(settings, "sidebar_text_size", SidebarText::CHOICES),
            toolbar: read_choice(settings, "toolbar_mode", &crate::band::Mode::CHOICES),
            autobalance: toggle("pane_autobalance", true),
            focus_follows_mouse: toggle("pane_focus_follows_mouse", false),
            last_tab: read_choice(settings, "last_tab_action", &LastTab::CHOICES),
            close_grace: number("closed_pane_grace_secs", 10, Self::MAX_GRACE.into()) as u16,
            tab_icon_color: IconColor::read(&settings["tab_icons_color"]),
            tab_icons: number("tab_icons", 1, Self::MAX_TAB_ICONS.into()) as u8,
            tabs_fill: toggle("tabs_fill", false),
            window_material: toggle("window_material", cfg!(target_os = "macos")),
            material_tint: toggle("window_material_tint", true),
            device_tint: crate::device_tint::DeviceTint::load(settings),
            generated_titles: toggle("prefer_generated_titles", false),
            motion: read_choice(settings, "animation_style", &crate::motion::Style::CHOICES),
            float_corner: read_choice(settings, "floating_corner", &Spot::CORNERS),
            notice_spot: read_choice(settings, "notice_position", &Spot::NOTICE),
            pinch_zoom: toggle("pinch_zoom", true),
            activity_by_room: settings["activity_group"] == "room",
            activity_idle: toggle("activity_idle", false),
            sidebar_menu: crate::sidebar_menu::Menu::load(settings),
            device_row: settings["sidebar_device_view"] == "row",
            rooms_fold: settings["sidebar_rooms"] == "fold",
            sidebar_usage: toggle("sidebar_usage", true),
            quick_edge: read_choice(settings, "quick_terminal_edge", &QuickEdge::CHOICES),
            quick_screen: read_choice(settings, "quick_terminal_screen", &QuickScreen::CHOICES),
            quick_transparency: number("quick_terminal_transparency", 0, 100) as u8,
            quick_width: number("quick_terminal_width", 100, 100).max(20) as u8,
            quick_height: number("quick_terminal_height", 45, 100).max(20) as u8,
            quick_hide_on_blur: toggle("quick_terminal_hide_on_blur", true),
            quick_private: toggle("quick_terminal_private", false),
        }
    }

    /// 그리는 곳이 `App` 없이 읽는 값을 세운다.
    pub(crate) fn publish(self) {
        self.motion.set();
        self.sidebar_text.set();
        FOCUS[0].store(self.focus_color as u8, Ordering::Relaxed);
        FOCUS[1].store(self.focus_palette_index, Ordering::Relaxed);
        crate::window_glass::set_tinted(self.material_tint);
        crate::theme::set_device_tint(self.device_tint);
    }

    pub(crate) fn padding(self) -> (f32, f32) {
        (self.padding_x.into(), self.padding_y.into())
    }
}

fn read_choice<T: Copy>(settings: &Value, key: &str, choices: &[(T, &str, &str)]) -> T {
    let id = settings[key].as_str();
    choices.iter().find(|(_, key, _)| Some(*key) == id).unwrap_or(&choices[0]).0
}

fn choice_id<'a, T: PartialEq>(value: T, choices: &[(T, &'a str, &str)]) -> &'a str {
    choices.iter().find(|(item, _, _)| *item == value).unwrap().1
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    PaddingX(u8),
    PaddingY(u8),
    Density(u8, u8),
    Highlight(bool),
    FocusColor(FocusColor),
    FocusPaletteIndex(u8),
    FocusOpacity(u8),
    InactiveDim(u8),
    InactiveSurface(u8),
    PaddingFill(Fill),
    PaddingFillHeader(bool),
    SidebarSwipe(Swipe),
    SidebarText(SidebarText),
    Toolbar(crate::band::Mode),
    Autobalance(bool),
    FocusFollowsMouse(bool),
    LastTab(LastTab),
    CloseGrace(u16),
    TabIconColor(IconColor),
    TabIcons(u8),
    TabsFill(bool),
    GeneratedTitles(bool),
    Motion(crate::motion::Style),
    WindowMaterial(bool),
    MaterialTint(bool),
    TintReach(crate::device_tint::Reach),
    TintDepth(u8),
    TintPane(u8),
    TintLight(u8),
    TintReset,
    FloatCorner(Spot),
    NoticeSpot(Spot),
    PinchZoom(bool),
    ActivityByRoom(bool),
    ActivityIdle(bool),
    SidebarMenu(crate::sidebar_menu::Edit),
    DeviceRow(bool),
    RoomsFold(bool),
    SidebarUsage(bool),
}

impl App {
    pub(crate) fn apply_pane_option(&mut self, option: Change) {
        use Change::*;

        let (key, value) = match option {
            PaddingX(px) => ("pane_padding_x", json!(px)),
            PaddingY(px) => ("pane_padding_y", json!(px)),
            Density(x, y) => {
                if let Some(path) = socket::settings_file_path() {
                    let _ = kasa_device::account_sync::local::edit_json(&path, json!({}), |settings| {
                        let settings = settings.as_object_mut().ok_or("settings is not an object")?;
                        settings.insert("pane_padding_x".into(), json!(x));
                        settings.insert("pane_padding_y".into(), json!(y));
                        Ok(())
                    });
                }
                self.reload_pane_options(&socket::read_settings());
                return;
            }
            TintReset => {
                for (key, value) in crate::device_tint::KEYS.into_iter().zip([json!("window"), json!(50), json!(50), json!(50)]) { socket::write_setting(key, value); }
                self.reload_pane_options(&socket::read_settings());
                return;
            }
            SidebarMenu(edit) => {
                for (key, value) in self.pane_options.sidebar_menu.edited(edit).saved() { socket::write_setting(key, value); }
                self.reload_pane_options(&socket::read_settings());
                return;
            }
            DeviceRow(on) => ("sidebar_device_view", json!(if on { "row" } else { "name" })),
            RoomsFold(on) => ("sidebar_rooms", json!(if on { "fold" } else { "all" })),
            SidebarUsage(on) => ("sidebar_usage", json!(on)),
            Highlight(on) => ("pane_focus_highlight", json!(on)),
            FocusColor(color) => ("pane_focus_color", json!(choice_id(color, &self::FocusColor::CHOICES))),
            FocusPaletteIndex(index) => ("pane_focus_palette_index", json!(index)),
            FocusOpacity(percent) => ("pane_focus_opacity", json!(percent)),
            InactiveDim(percent) => ("pane_inactive_dim", json!(percent)),
            InactiveSurface(percent) => ("pane_inactive_surface_dim", json!(percent)),
            PaddingFill(fill) => ("pane_padding_fill", json!(choice_id(fill, &Fill::CHOICES))),
            PaddingFillHeader(on) => ("pane_padding_fill_header", json!(on)),
            SidebarSwipe(swipe) => ("sidebar_swipe", json!(choice_id(swipe, &Swipe::CHOICES))),
            Toolbar(mode) => ("toolbar_mode", json!(choice_id(mode, &crate::band::Mode::CHOICES))),
            SidebarText(size) => ("sidebar_text_size", json!(choice_id(size, self::SidebarText::CHOICES))),
            Autobalance(on) => ("pane_autobalance", json!(on)),
            FocusFollowsMouse(on) => ("pane_focus_follows_mouse", json!(on)),
            LastTab(action) => ("last_tab_action", json!(choice_id(action, &self::LastTab::CHOICES))),
            CloseGrace(secs) => ("closed_pane_grace_secs", json!(secs)),
            TabIconColor(color) => ("tab_icons_color", json!(choice_id(color, &IconColor::CHOICES))),
            TabIcons(count) => ("tab_icons", json!(count)),
            TabsFill(on) => ("tabs_fill", json!(on)),
            WindowMaterial(on) => ("window_material", json!(on)),
            MaterialTint(on) => ("window_material_tint", json!(on)),
            TintReach(reach) => (crate::device_tint::KEYS[0], json!(choice_id(reach, &crate::device_tint::Reach::CHOICES))),
            TintDepth(level) => (crate::device_tint::KEYS[1], json!(level)),
            TintPane(level) => (crate::device_tint::KEYS[2], json!(level)),
            TintLight(level) => (crate::device_tint::KEYS[3], json!(level)),
            GeneratedTitles(on) => ("prefer_generated_titles", json!(on)),
            Motion(style) => ("animation_style", json!(choice_id(style, &crate::motion::Style::CHOICES))),
            FloatCorner(spot) => ("floating_corner", json!(choice_id(spot, &Spot::CORNERS))),
            NoticeSpot(spot) => ("notice_position", json!(choice_id(spot, &Spot::NOTICE))),
            PinchZoom(on) => ("pinch_zoom", json!(on)),
            ActivityByRoom(on) => ("activity_group", json!(if on { "room" } else { "priority" })),
            ActivityIdle(on) => ("activity_idle", json!(on)),
        };
        if matches!(option, Toolbar(_)) {
            self.band_flipped = false;
        }
        socket::write_setting(key, value);
        self.reload_pane_options(&socket::read_settings());
        if key.starts_with("quick_terminal") {
            self.replace_quick_terminal();
        }
    }

    pub(crate) fn reload_pane_options(&mut self, settings: &Value) {
        let next = PaneOptions::load(settings);
        let padding_changed = next.padding() != self.pane_options.padding();
        self.pane_options = next;
        next.publish();
        let focused = self.window.as_ref().is_some_and(|w| w.has_focus());
        self.refresh_main_glass(focused);
        let header = Header::from_id(settings["pane_header"].as_str().unwrap_or("")).unwrap_or(Header::Handle);
        let header_changed = header.set();
        if header_changed {
            self.handle_menu = None;
        }
        if padding_changed || header_changed {
            let (cols, rows) = self.window_cells();
            self.resize_backend(cols, rows);
            self.update_aux_terminal_padding();
        }
        self.refresh_quick_glass();
        self.repaint_all();
    }

    pub(crate) fn focus_hovered_pane(&mut self) {
        if !self.pane_options.focus_follows_mouse || !self.window_focused
            || !self.pressed_pointer_buttons.is_empty() || self.header_drag.is_some() || self.tab_drag.is_some()
            || self.win_tab_drag.is_some() || self.mouse_forward_pane.is_some() || self.drag_anchor.is_some()
            || self.in_preedit || !self.preedit.is_empty()
            || self.ime_focus.as_ref().is_some_and(|focus| !matches!(focus, ImeFocus::Pane(_)))
            || self.main_pointer_modal()
            || self.handle_menu.is_some() || self.statusbar.popover.is_some() || self.account_menu
            || self.file_tree.ctx_menu.is_some() || self.sidebar_menu.is_some()
            || self.info.pane_menu.is_some() || self.info.machine_menu.is_some()
            || self.shell_picker.is_open()
        {
            return;
        }
        if self.pty_layout.as_ref().is_none_or(|tree| tree.leaves().len() < 2) {
            return;
        }
        let (x, y) = self.cursor_px;
        let hit = {
            let ws = self.ws.lock().unwrap();
            self.effective_leaf_rects(&ws).into_iter()
                .find(|(_, card)| card.contains_rounded(x, y, theme::radius_md()))
        };
        if let Some((pane, ..)) = hit {
            if self.ws.lock().unwrap().active_pane.as_deref() != Some(pane.as_str()) {
                self.focus_pane(&pane);
            }
        }
    }

    pub(crate) fn closed_pane_grace(&self) -> Duration {
        let seconds = std::env::var("KASATERM_CLOSED_GRACE_SECS")
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .filter(|s| *s > 0)
            .unwrap_or(self.pane_options.close_grace.into());
        Duration::from_secs(seconds.min(PaneOptions::MAX_GRACE.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pane_settings_keep_previous_defaults_and_bound_dimensions() {
        let defaults = PaneOptions::load(&json!({}));
        assert_eq!(defaults.padding(), (6.0, 0.0));
        assert_eq!(defaults.focus_color, FocusColor::Automatic, "고르지 않으면 보는 칸의 캐릭터 색이다");
        assert!(FocusColor::CHOICES.iter().enumerate().all(|(n, c)| c.0 as usize == n), "`focus_tone` 이 차례로 찾는다");
        assert_eq!(defaults.inactive_dim, 30);
        assert_eq!(defaults.close_grace, 10);
        assert!(defaults.autobalance);
        assert_eq!(Header::from_id("handle"), Some(Header::Handle));
        assert_eq!(Header::from_id("bar"), Some(Header::Always));

        let custom = PaneOptions::load(&json!({
            "pane_padding_x": 1000, "pane_padding_y": 8,
            "pane_focus_color": "palette", "pane_inactive_dim": -1,
            "last_tab_action": "keep_room", "closed_pane_grace_secs": 0,
        }));
        assert_eq!(custom.padding(), (32.0, 8.0));
        assert_eq!(custom.focus_color, FocusColor::Palette);
        assert_eq!(custom.inactive_dim, 30);
        assert_eq!(custom.last_tab, LastTab::KeepRoom);
        assert_eq!(custom.close_grace, 0);
    }

    /// 알림은 가운데 위, 접은 창은 오른쪽 아래, 움직임은 빠르게 — 설정이 없던 사람의 화면이 바뀌지 않는다.
    #[test]
    fn new_placement_options_default_to_what_the_app_already_did() {
        let defaults = PaneOptions::load(&json!({}));
        assert_eq!(defaults.notice_spot, Spot { side: Side::Center, bottom: false });
        assert_eq!(defaults.float_corner, Spot { side: Side::Right, bottom: true });
        assert_eq!(defaults.motion, crate::motion::Style::Snappy);
        assert!(defaults.pinch_zoom);
        assert_eq!((defaults.inactive_surface, defaults.padding_fill, defaults.sidebar_swipe), (0, Fill::Automatic, Swipe::Plain));
        assert_eq!((defaults.tab_icon_color, defaults.tab_icons), (IconColor::Never, 1));
        assert_eq!(PaneOptions::load(&json!({"tab_icons_color": true})).tab_icon_color, IconColor::Always, "켬·끔이던 때의 설정");
        assert_eq!(PaneOptions::load(&json!({"tab_icons_color": "active_tab", "tab_icons": 9})).tab_icons, 5);
        assert!(IconColor::FocusedPane.shows(true, true) && !IconColor::FocusedPane.shows(false, true) && IconColor::ActiveTab.shows(false, true));
        assert_eq!(defaults.sidebar_text, SidebarText::Normal);
        let picked = PaneOptions::load(&json!({"notice_position": "bottom_left", "floating_corner": "top_left", "animation_style": "off"}));
        assert_eq!(picked.notice_spot, Spot { side: Side::Left, bottom: true });
        assert_eq!(picked.float_corner, Spot { side: Side::Left, bottom: false });
        assert_eq!(picked.motion, crate::motion::Style::Off);
    }
}
