//! 설정 쪽 선언 — 쪽(`Page`)은 묶음(`Group`), 묶음은 행(`Row`), 행은 이름·설명과 부품(`Control`) 하나다.
//! 쪽마다 이 값을 지금 설정에서 만들어 주면(`native_settings/<쪽>_appkit.rs`) `form` 이 진짜 AppKit 부품으로 세운다.
//! 값은 wgpu 설정과 같은 `Snapshot` 에서 읽고, 동작은 wgpu 가 쓰던 `SettingsAction`·`Target` 을 그대로 넣는다.

use objc2::rc::Retained;
use objc2_app_kit::NSImage;

use crate::native_settings::Target;
use crate::{SettingsAction, SettingsInput};

/// 고를 것 하나 — wgpu 설정의 `(이름, 골랐나, 동작)` 셋과 같다.
#[derive(Clone, PartialEq)]
pub(crate) struct Choice {
    pub label: String,
    pub on: bool,
    pub action: SettingsAction,
}

impl Choice {
    pub(crate) fn new(label: impl Into<String>, on: bool, action: SettingsAction) -> Self {
        Self { label: label.into(), on, action }
    }
}

/// 부품에 넣는 그림 — 열쇠와 그 열쇠로 그림을 굽는 함수. 같음은 열쇠로만 따진다(열쇠가 바뀔 때만 다시 굽는다).
#[derive(Clone)]
pub(crate) struct Art {
    pub key: String,
    pub image: fn(&str) -> Option<Retained<NSImage>>,
}

impl PartialEq for Art {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

/// 막대 값을 동작으로 바꾸는 함수. 같은 행이면 같은 함수라 같음에서 뺀다 — 함수 주소 비교는 믿을 수 없다.
#[derive(Clone, Copy)]
pub(crate) struct Ramp(pub fn(u32) -> SettingsAction);

impl PartialEq for Ramp {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// 고른 색을 동작으로 바꾸는 함수(`Ramp` 와 같은 까닭으로 같음에서 뺀다).
#[derive(Clone, Copy)]
pub(crate) struct Paint(pub fn([u8; 3]) -> SettingsAction);

impl PartialEq for Paint {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

#[derive(Clone, PartialEq)]
pub(crate) enum Control {
    /// NSSwitch. `toggle` 은 지금 값을 뒤집는 동작이다.
    Switch { on: bool, toggle: SettingsAction },
    /// NSPopUpButton — 하나를 고르는 목록. 열 개가 넘어도 한 줄이다.
    Popup(Vec<Choice>),
    /// 고를 것이 클릭 대상인 목록 — wgpu `dropdown_row(DropdownId)` 의 `dropdown_items(s, &id)` 를 그대로 넣는다(날씨 상태처럼 화면만 바꾸는 것도).
    Dropdown(Vec<(String, bool, Target)>),
    /// 한 행 오른쪽에 부품 여럿을 8 간격으로(보이기 스위치·색·순서 화살표 같은 것). 전폭 부품·타일·카드는 넣지 않는다.
    Inline(Vec<Control>),
    /// NSSegmentedControl — 둘·셋처럼 한눈에 다 보이는 고르기.
    Segmented(Vec<Choice>),
    /// 글 대신 그림이 선 나눔(기기 아이콘). 이름은 툴팁이고, 그림은 템플릿이라 고른 칸의 글자색을 따른다.
    Glyphs(Vec<(Choice, Art)>),
    /// 여러 칸을 따로 켜고 끄는 NSSegmentedControl — 칸마다 켜짐은 `Choice.on`, 누른 칸의 동작 하나를 적용한다.
    Toggles(Vec<Choice>),
    /// NSStepper — 차례가 있는 값(끔·1초·3초…)을 한 칸씩 옮긴다. 옆에 지금 값 이름을 둔다.
    Stepper(Vec<Choice>),
    /// NSSlider — 놓을 때 한 번 적용한다(wgpu 설정의 끌기 끝 적용과 같다).
    Slider { min: u32, max: u32, value: u32, unit: &'static str, action: Ramp },
    /// NSTextField — 시스템 IME. 글이 바뀔 때마다 그 입력의 버퍼에 올리고, Enter·칸 떠나기에서 wgpu 칸 놓기와 같은 마무리를 한다.
    Field { field: SettingsInput, value: String, placeholder: String },
    /// 비밀번호 칸(NSSecureTextField). 나머지는 `Field` 와 같다.
    Secret { field: SettingsInput, value: String, placeholder: String },
    /// 여러 줄 글 칸(NSTextView) — 행 이름 아래 전폭, `lines` 줄 높이. 버퍼·마무리는 `Field` 와 같다.
    Area { field: SettingsInput, value: String, lines: u16 },
    /// 단축키 칸 — 누르고 새 키를 누르면 `SettingsAction::Shortcut(id, 키)`. `shown` 은 지금 키 글자(없으면 빈 글자).
    Key { id: &'static str, shown: String },
    /// NSButton 하나 이상 — 행 오른쪽에 8 간격(이름·설명 없는 행이면 왼쪽부터).
    Buttons(Vec<Button>),
    /// 값을 고르지 않는 동작 목록(pull-down NSPopUpButton) — `title` 이 단추 글, 고른 항목의 동작 하나.
    Menu { title: String, items: Vec<Button> },
    /// NSColorWell — 고른 색을 `set` 으로 동작으로 바꾼다. `reset` 은 옆에 서는 단추(「팔레트 기본」 같은 것).
    Color { rgb: [u8; 3], set: Paint, reset: Option<Button> },
    /// NSColorWell — 고른 색을 그 색 입력(`PaletteHex`·`StatusbarHex` 같은 것)에 wgpu 색 고르기와 같은 길로 넣는다.
    /// 칸마다 동작을 함수 하나로 못 적는 색(팔레트 열여섯 칸)에 쓴다.
    ColorField { rgb: [u8; 3], field: SettingsInput },
    /// 동그란 색 견본 줄(강조색) — 고른 것에 테를 두른다. 이름은 툴팁.
    Swatches(Vec<(Choice, [u8; 3])>),
    /// 값 이름과 NSStepper — 목록 없이 한 칸씩 내리고 올리는 값(화면 배율·글자 크기). 끝이면 그쪽 동작을 `None` 으로.
    Nudge { value: String, down: Option<SettingsAction>, up: Option<SettingsAction> },
    /// 사용량 막대들 — 행 이름 아래 전폭.
    Meters(Vec<Meter>),
    /// 큰 그림 한 장 — 행 이름 아래 전폭 가운데, 높이 `height`.
    Picture { art: Art, height: f64 },
    /// 비워 둔 자리 — wgpu 페인터가 `id` 의 그림을 그 자리에 그리고 클릭도 받는다(미리보기·견본). 행 이름 아래 전폭.
    Canvas { id: &'static str, height: f64 },
    /// 고르는 것마다 작은 그림(88×56) — 행 이름 아래 전폭, 폭이 모자라면 다음 줄로 넘긴다.
    Sketches(Vec<(Choice, Art)>),
    /// 그림 타일 줄(앱 아이콘 같은 것). 묶음 폭을 넘으면 옆으로 민다. 여러 개가 켜져도 된다.
    Tiles(Vec<(Choice, Art)>),
    /// 캐릭터 명단 — 얼굴을 누르면 고치고, 모서리 체크로 쓸지 고른다. 묶음 폭을 여섯 칸으로 나눈다.
    Roster(Vec<Member>),
    /// 끝난 일의 초록 체크 — 글은 VoiceOver 이름이다.
    Check(&'static str),
    /// 나란히 선 칸들 — 칸마다 그림·이름·단추가 가운데로 서고 사이에 세로 금이 선다. 행 이름 없이 묶음 폭을 다 쓴다.
    Cards(Vec<Card>),
    /// 알림 카드 줄 — 그림과 그 오른쪽 아래 표시, 제목·설명, 오른쪽 단추들(새 버전 줄). 행 이름 없이 묶음 폭을 다 쓴다.
    Notice(Notice),
}

impl Control {
    /// 행 이름 아래 전폭으로 서는 부품.
    pub(super) fn wide(&self) -> bool {
        match self {
            Self::Area { .. } | Self::Meters(_) | Self::Picture { .. } | Self::Canvas { .. } | Self::Sketches(_) => true,
            // 칸이 많은 나눔은 이름 옆에서 글이 잘렸다 — 이름 아래 전폭으로.
            Self::Segmented(choices) | Self::Toggles(choices) => choices.len() > 4,
            _ => false,
        }
    }
}

/// 단추 하나. `Button::new(이름, 동작)`·`Button::target(이름, Target)` 에 `.primary()`·`.destructive()`·`.enabled(false)`·`.symbol("trash")` 를 잇는다.
#[derive(Clone, PartialEq)]
pub(crate) struct Button {
    pub title: String,
    /// 누르면 할 일 — wgpu 설정의 클릭 대상과 같다(`Target::Setting` 이면 설정 동작).
    pub press: Target,
    pub style: ButtonStyle,
    pub enabled: bool,
    /// 있으면 그 SF Symbol 그림 단추 — 이름은 툴팁·접근성 이름이 된다.
    pub symbol: Option<&'static str>,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum ButtonStyle {
    Plain,
    /// 주 단추 — 시스템 강조색.
    Primary,
    /// 지우기·끊기 — 시스템이 위험 단추로 그린다.
    Destructive,
}

impl Button {
    pub(crate) fn new(title: impl Into<String>, action: SettingsAction) -> Self {
        Self::target(title, Target::Setting(action))
    }

    /// 설정 동작이 아닌 클릭 대상(쪽 열기·붙여넣기·펼치기)을 누르는 단추.
    pub(crate) fn target(title: impl Into<String>, press: Target) -> Self {
        Self { title: title.into(), press, style: ButtonStyle::Plain, enabled: true, symbol: None }
    }

    pub(crate) fn primary(mut self) -> Self {
        self.style = ButtonStyle::Primary;
        self
    }

    pub(crate) fn destructive(mut self) -> Self {
        self.style = ButtonStyle::Destructive;
        self
    }

    pub(crate) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub(crate) fn symbol(mut self, name: &'static str) -> Self {
        self.symbol = Some(name);
        self
    }
}

/// 명단의 한 명.
#[derive(Clone, PartialEq)]
pub(crate) struct Member {
    pub name: String,
    pub art: Art,
    pub on: bool,
    pub pick: SettingsAction,
    pub edit: SettingsAction,
}

/// 나란히 선 칸 하나.
#[derive(Clone, PartialEq)]
pub(crate) struct Card {
    /// SF Symbol 이름들 — 한 줄로 선다.
    pub symbols: &'static [&'static str],
    pub title: String,
    /// 제목 아래 흐린 한 줄.
    pub note: String,
    pub button: Button,
}

/// 사용량 막대 하나 — 이름, 0..=1, 오른쪽 글(재설정 시각 같은 것). `stale` 이면 흐리게.
#[derive(Clone, PartialEq)]
pub(crate) struct Meter {
    pub label: String,
    pub pct: f32,
    pub detail: String,
    pub stale: bool,
}

/// 알림 카드 그림의 오른쪽 아래 표시.
#[derive(Clone, PartialEq)]
pub(crate) enum Mark {
    /// 끝을 모르는 진행 — 시스템 바퀴.
    Spin,
    /// 차는 진행(0..=1) — 시스템 원형 막대.
    Fill(f32),
    /// 색 동그라미 위 흰 그림(템플릿으로 칠한다).
    Glyph { art: Art, tone: Tone },
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Tone {
    Success,
    Accent,
    Warning,
}

#[derive(Clone, PartialEq)]
pub(crate) struct Notice {
    pub icon: Art,
    pub mark: Option<Mark>,
    pub title: String,
    pub body: Vec<String>,
    /// 설명 첫 줄을 주의 색으로.
    pub warn: bool,
    /// 마지막이 주 단추다.
    pub buttons: Vec<(String, SettingsAction)>,
    /// 단추를 끄고 그 왼쪽에 바퀴를 둔다.
    pub disabled: bool,
}

/// 행 이름 앞 그림. `RowArt::new(그림, 크기)` 에 `.round()`(동그랗게)·`.template()`(글자색으로 칠함 — 기기 아이콘 SVG) 를 잇는다.
#[derive(Clone, PartialEq)]
pub(crate) struct RowArt {
    pub art: Art,
    pub size: f64,
    pub round: bool,
    pub template: bool,
}

impl RowArt {
    pub(crate) fn new(art: Art, size: f64) -> Self {
        Self { art, size, round: false, template: false }
    }

    pub(crate) fn round(mut self) -> Self {
        self.round = true;
        self
    }

    pub(crate) fn template(mut self) -> Self {
        self.template = true;
        self
    }
}

#[derive(Clone, PartialEq)]
pub(crate) struct Row {
    pub label: String,
    pub hint: String,
    pub control: Option<Control>,
    pub icon: Option<RowArt>,
    /// 설명을 주의(빨강) 색으로 — 로그인 실패·한도 못 읽음 같은 것.
    pub warn: bool,
    /// 이름 옆 ⓘ 뒤에 접어 둔 설명. 늘 보일 것(상태·주소·오류)만 `hint` 에 적는다.
    pub info: &'static str,
    /// 위 행에 딸린 행 — 위 행의 이름과 같은 선에서 시작한다.
    pub inset: bool,
}

impl Row {
    pub(crate) fn new(label: impl Into<String>, hint: impl Into<String>, control: Option<Control>) -> Self {
        Self { label: label.into(), hint: hint.into(), control, icon: None, warn: false, info: "", inset: false }
    }

    pub(crate) fn icon(mut self, icon: RowArt) -> Self {
        self.icon = Some(icon);
        self
    }

    pub(crate) fn info(mut self, text: &'static str) -> Self {
        self.info = text;
        self
    }

    pub(crate) fn warn(mut self) -> Self {
        self.warn = true;
        self
    }

    pub(crate) fn inset(mut self) -> Self {
        self.inset = true;
        self
    }
}

#[derive(Clone, PartialEq, Default)]
pub(crate) struct Group {
    pub title: Option<String>,
    pub rows: Vec<Row>,
    /// 판 아래 11pt 글. 참이면 주의(빨강) 색.
    pub footer: Option<(String, bool)>,
    /// 묶음 이름 옆 ⓘ 뒤에 접어 둔 설명.
    pub info: &'static str,
}

impl Group {
    pub(crate) fn new(title: Option<&str>) -> Self {
        Self { title: title.map(str::to_owned), rows: Vec::new(), footer: None, info: "" }
    }

    pub(crate) fn row(mut self, row: Row) -> Self {
        self.rows.push(row);
        self
    }

    pub(crate) fn push(&mut self, row: Row) {
        self.rows.push(row);
    }

    pub(crate) fn info(mut self, text: &'static str) -> Self {
        self.info = text;
        self
    }

    pub(crate) fn footer(mut self, text: impl Into<String>) -> Self {
        self.footer = Some((text.into(), false));
        self
    }

    pub(crate) fn footer_error(mut self, text: impl Into<String>) -> Self {
        self.footer = Some((text.into(), true));
        self
    }
}

#[derive(Clone, PartialEq, Default)]
pub(crate) struct Page {
    /// 맨 위 안내(init.lua 가 정한 값 같은 것).
    pub note: Option<String>,
    pub groups: Vec<Group>,
}
