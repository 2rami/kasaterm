//! 설정 쪽을 AppKit 폼으로 세우는 작은 틀 — 쪽(`Page`)은 묶음(`Group`), 묶음은 행(`Row`), 행은
//! 이름·설명과 부품(`Control`) 하나다. 쪽마다 이 값을 지금 설정에서 만들어 주면(`native_settings/<쪽>.rs`)
//! 여기서 NSSwitch·NSPopUpButton 같은 진짜 부품으로 세우고, 사람이 고친 값은 각 부품이 든
//! `SettingsAction` 으로 돌려준다. 저장·적용은 wgpu 설정과 같은 `native_settings_apply` 길이다.

use std::collections::HashMap;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSBox, NSBoxType, NSButton, NSControlSize, NSImageView, NSProgressIndicator, NSProgressIndicatorStyle, NSCellImagePosition, NSColor, NSControl, NSControlStateValueOff,
    NSControlStateValueOn, NSFont, NSImage, NSLayoutAttribute, NSLayoutConstraintOrientation,
    NSPopUpButton, NSScrollView, NSSegmentSwitchTracking, NSSegmentedControl, NSSlider, NSStackView,
    NSStepper, NSSwitch, NSTextField, NSTitlePosition,
    NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSEdgeInsets, NSPoint, NSRect, NSSize, NSString};

use crate::macos_ui::bus;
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

#[derive(Clone, PartialEq)]
pub(crate) enum Control {
    /// NSSwitch. `toggle` 은 지금 값을 뒤집는 동작이다.
    Switch { on: bool, toggle: SettingsAction },
    /// NSPopUpButton — 하나를 고르는 목록. 열 개가 넘어도 한 줄이다.
    Popup(Vec<Choice>),
    /// NSSegmentedControl — 둘·셋처럼 한눈에 다 보이는 고르기.
    Segmented(Vec<Choice>),
    /// NSStepper — 차례가 있는 값(끔·1초·3초…)을 한 칸씩 옮긴다. 옆에 지금 값 이름을 둔다.
    Stepper(Vec<Choice>),
    /// NSSlider — 놓을 때 한 번 적용한다(wgpu 설정의 끌기 끝 적용과 같다).
    Slider { min: u32, max: u32, value: u32, unit: &'static str, action: Ramp },
    /// NSTextField — 시스템 IME 로 받고, Enter·칸 떠나기에서 그 입력의 버퍼에 쓴다.
    Field { field: SettingsInput, value: String, placeholder: String },
    /// NSButton 하나 이상 — 행 오른쪽에 8 간격으로 선다(이름 없는 행이어도 오른쪽).
    // 연결 기기·계정 쪽이 처음 쓴다 — 그 커밋에서 이 허용을 걷는다.
    #[allow(dead_code)]
    Buttons(Vec<Button>),
    /// 그림 타일 줄(앱 아이콘 같은 것). 행 이름 없이 묶음 폭을 다 쓴다.
    Tiles(Vec<(Choice, Art)>),
    /// 알림 카드 줄 — 그림과 그 오른쪽 아래 표시, 제목·설명, 오른쪽 단추들(새 판 줄). 행 이름 없이 묶음 폭을 다 쓴다.
    Notice(Notice),
}

/// 단추 하나. `Button::new(이름, 동작)` 에 `.primary()`·`.destructive()`·`.enabled(false)` 를 잇는다.
#[derive(Clone, PartialEq)]
pub(crate) struct Button {
    pub title: String,
    pub action: SettingsAction,
    pub style: ButtonStyle,
    pub enabled: bool,
}

#[derive(Clone, Copy, PartialEq)]
#[allow(dead_code)]
pub(crate) enum ButtonStyle {
    Plain,
    /// 주 단추 — 시스템 강조색.
    Primary,
    /// 지우기·끊기 — 시스템이 위험 단추로 그린다.
    Destructive,
}

#[allow(dead_code)]
impl Button {
    pub(crate) fn new(title: impl Into<String>, action: SettingsAction) -> Self {
        Self { title: title.into(), action, style: ButtonStyle::Plain, enabled: true }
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

impl Notice {
    /// 바뀌면 제자리에서 바꿔 끼우며 흐려졌다 나타날 것 — 설명 글·차는 정도만 바뀌면 그냥 바꾼다.
    fn morph_key(&self) -> (String, Option<std::mem::Discriminant<Mark>>, Vec<String>, bool) {
        (self.title.clone(), self.mark.as_ref().map(std::mem::discriminant), self.buttons.iter().map(|(b, _)| b.clone()).collect(), self.disabled)
    }

    fn busy(&self) -> bool {
        matches!(self.mark, Some(Mark::Spin | Mark::Fill(_)))
    }
}

/// 세운 알림 카드 — 안쪽은 바뀔 때마다 다시 세우고, 그 단추의 타깃·이름은 여기서 쥔다.
struct NoticeView {
    holder: Retained<NSView>,
    built: Notice,
    targets: Vec<Retained<bus::UiTarget>>,
    buttons: Vec<(String, Retained<NSButton>)>,
}

#[derive(Clone, PartialEq)]
pub(crate) struct Row {
    pub label: String,
    pub hint: String,
    pub control: Option<Control>,
}

impl Row {
    pub(crate) fn new(label: impl Into<String>, hint: impl Into<String>, control: Option<Control>) -> Self {
        Self { label: label.into(), hint: hint.into(), control }
    }
}

#[derive(Clone, PartialEq, Default)]
pub(crate) struct Group {
    pub title: Option<String>,
    pub rows: Vec<Row>,
}

impl Group {
    pub(crate) fn new(title: Option<&str>) -> Self {
        Self { title: title.map(str::to_owned), rows: Vec::new() }
    }

    pub(crate) fn row(mut self, row: Row) -> Self {
        self.rows.push(row);
        self
    }

    pub(crate) fn push(&mut self, row: Row) {
        self.rows.push(row);
    }
}

#[derive(Clone, PartialEq, Default)]
pub(crate) struct Page {
    /// 맨 위 안내(init.lua 가 정한 값 같은 것).
    pub note: Option<String>,
    pub groups: Vec<Group>,
}

/// 사람이 부품을 만졌을 때 무엇을 할지.
pub(crate) enum Edit {
    Apply(SettingsAction),
    SetField(SettingsInput, String),
}

/// 부품 하나와 그 부품이 든 값. 부품의 `tag` 는 이 목록의 자리 + 1 이다.
enum Binding {
    Switch(Retained<NSSwitch>, bool, SettingsAction),
    Popup(Retained<NSPopUpButton>, Vec<SettingsAction>),
    Segmented(Retained<NSSegmentedControl>, Vec<SettingsAction>),
    Stepper(Retained<NSStepper>, Retained<NSTextField>, Vec<SettingsAction>),
    Slider(Retained<NSSlider>, Retained<NSTextField>, Ramp),
    Field(Retained<NSTextField>, SettingsInput),
    Button(Retained<NSButton>, SettingsAction),
    Press(SettingsAction),
    Notice(NoticeView),
}

/// 세운 폼. 같은 모양이면 값만 고치고, 모양이 바뀌면(행이 늘고 줄면) 통째로 다시 세운다.
pub(crate) struct Form {
    pub scroll: Retained<NSScrollView>,
    page: Page,
    bindings: Vec<Binding>,
    /// `bindings` 와 같은 자리 — 그 부품과 그 행의 이름(그림 타일은 고를 것의 이름).
    controls: Vec<(String, Retained<NSControl>)>,
    targets: Vec<Retained<bus::UiTarget>>,
    generation: u64,
    row: String,
    tiles: Vec<Retained<NSBox>>,
    images: HashMap<String, Retained<NSImage>>,
}

define_class!(
    // SAFETY: NSView 는 서브클래싱 제약이 없고, 이 뷰는 Drop 을 구현하지 않는다.
    #[unsafe(super(NSView, objc2_app_kit::NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermSettingsFlippedView"]
    pub(crate) struct FlippedView;

    impl FlippedView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl FlippedView {
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

fn text(value: &str) -> Retained<NSString> {
    NSString::from_str(&crate::native_strings::text(value))
}

fn label(mtm: MainThreadMarker, value: &str, size: f64, bold: bool, secondary: bool) -> Retained<NSTextField> {
    let field = if secondary {
        NSTextField::wrappingLabelWithString(&text(value), mtm)
    } else {
        NSTextField::labelWithString(&text(value), mtm)
    };
    let font = if bold { NSFont::boldSystemFontOfSize(size) } else { NSFont::systemFontOfSize(size) };
    field.setFont(Some(&font));
    if secondary {
        field.setTextColor(Some(&NSColor::secondaryLabelColor()));
        field.setSelectable(false);
    }
    field
}

fn stack(mtm: MainThreadMarker, vertical: bool, spacing: f64) -> Retained<NSStackView> {
    let stack = NSStackView::new(mtm);
    stack.setOrientation(if vertical {
        NSUserInterfaceLayoutOrientation::Vertical
    } else {
        NSUserInterfaceLayoutOrientation::Horizontal
    });
    stack.setSpacing(spacing);
    stack.setTranslatesAutoresizingMaskIntoConstraints(false);
    stack
}

fn pin(view: &NSView, to: &NSView, inset: NSEdgeInsets) {
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.topAnchor().constraintEqualToAnchor_constant(&to.topAnchor(), inset.top).setActive(true);
    view.leadingAnchor().constraintEqualToAnchor_constant(&to.leadingAnchor(), inset.left).setActive(true);
    to.trailingAnchor().constraintEqualToAnchor_constant(&view.trailingAnchor(), inset.right).setActive(true);
    to.bottomAnchor().constraintEqualToAnchor_constant(&view.bottomAnchor(), inset.bottom).setActive(true);
}

/// 부품 tag 의 아래 24비트는 자리, 그 위는 세운 차례 — 다시 세운 뒤 늦게 온 옛 부품의 이벤트를 새 부품으로 착각하지 않는다.
/// 자리의 아래 16비트가 부품, 그 위 8비트는 한 부품 안 단추 번호(알림 카드).
const SLOT_BITS: u32 = 24;
const PART_BITS: u32 = 16;

fn choices_of(control: &Control) -> Option<&[Choice]> {
    match control {
        Control::Popup(choices) | Control::Segmented(choices) | Control::Stepper(choices) => Some(choices),
        _ => None,
    }
}

/// 위에서 아래로 잇는 자리. 쌓기 뷰(NSStackView)에 맡기면 남는 폭을 이름 앞에 주고 행을 묶음 판보다 넓혀
/// 부품이 판 밖으로 밀려났다 — 제약을 직접 건다.
struct Column<'a> {
    into: &'a NSView,
    last: Option<Retained<NSView>>,
    side: f64,
}

impl<'a> Column<'a> {
    fn new(into: &'a NSView, side: f64) -> Self {
        Self { into, last: None, side }
    }

    /// `full` 이면 좌우를 채우고, 아니면 왼쪽에 붙여 오른쪽을 넘지 않게만 한다.
    fn add(&mut self, view: &NSView, gap: f64, full: bool) {
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        self.into.addSubview(view);
        match &self.last {
            Some(last) => view.topAnchor().constraintEqualToAnchor_constant(&last.bottomAnchor(), gap),
            None => view.topAnchor().constraintEqualToAnchor_constant(&self.into.topAnchor(), gap),
        }
        .setActive(true);
        view.leadingAnchor().constraintEqualToAnchor_constant(&self.into.leadingAnchor(), self.side).setActive(true);
        if full {
            self.into.trailingAnchor().constraintEqualToAnchor_constant(&view.trailingAnchor(), self.side)
        } else {
            self.into.trailingAnchor().constraintGreaterThanOrEqualToAnchor_constant(&view.trailingAnchor(), self.side)
        }
        .setActive(true);
        self.last = Some(view.retain());
    }

    fn close(self, gap: f64) {
        if let Some(last) = self.last {
            self.into.bottomAnchor().constraintEqualToAnchor_constant(&last.bottomAnchor(), gap).setActive(true);
        }
    }
}

fn group_box(mtm: MainThreadMarker) -> Retained<NSBox> {
    let group = NSBox::new(mtm);
    group.setBoxType(NSBoxType::Custom);
    group.setTitlePosition(NSTitlePosition::NoTitle);
    group.setCornerRadius(10.0);
    group.setBorderWidth(0.0);
    // 시스템 설정의 묶음 판처럼 글자색을 아주 옅게 깐다 — 밝기 테마를 따라 저절로 뒤집힌다.
    group.setFillColor(&NSColor::labelColor().colorWithAlphaComponent(0.05));
    group.setContentViewMargins(NSSize::new(0.0, 0.0));
    group.setTranslatesAutoresizingMaskIntoConstraints(false);
    group
}

fn separator(mtm: MainThreadMarker) -> Retained<NSView> {
    let holder = NSView::new(mtm);
    holder.setTranslatesAutoresizingMaskIntoConstraints(false);
    holder.heightAnchor().constraintEqualToConstant(1.0).setActive(true);
    let line = NSBox::new(mtm);
    line.setBoxType(NSBoxType::Custom);
    line.setTitlePosition(NSTitlePosition::NoTitle);
    line.setBorderWidth(0.0);
    line.setFillColor(&NSColor::separatorColor());
    holder.addSubview(&line);
    pin(&line, &holder, NSEdgeInsets { top: 0.0, left: 12.0, bottom: 0.0, right: 12.0 });
    holder
}

impl Form {
    pub(crate) fn new(mtm: MainThreadMarker) -> Self {
        let scroll = NSScrollView::new(mtm);
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
        Self {
            scroll,
            page: Page::default(),
            bindings: Vec::new(),
            controls: Vec::new(),
            targets: Vec::new(),
            generation: 0,
            row: String::new(),
            tiles: Vec::new(),
            images: HashMap::new(),
        }
    }

    /// 쪽을 보인다. 모양이 같으면 부품의 값만 맞춘다 — 그래야 고르던 목록·쓰던 글 칸이 안 날아간다.
    pub(crate) fn show(&mut self, page: &Page) {
        if *page == self.page && !self.bindings.is_empty() {
            return;
        }
        if same_shape(page, &self.page) && !self.bindings.is_empty() {
            self.page = page.clone();
            self.refresh();
            return;
        }
        self.page = page.clone();
        self.rebuild();
    }

    pub(crate) fn clear(&mut self) {
        self.page = Page::default();
        self.bindings.clear();
        self.controls.clear();
        self.targets.clear();
        self.tiles.clear();
        self.scroll.setDocumentView(None);
    }

    /// 그 입력의 글 칸 — 「직접 지정」을 고른 뒤 초점을 옮길 자리.
    pub(crate) fn field(&self, field: SettingsInput) -> Option<Retained<NSTextField>> {
        self.bindings.iter().find_map(|binding| match binding {
            Binding::Field(input, id) if *id == field => Some(input.clone()),
            _ => None,
        })
    }

    /// `tag` 부품을 사람이 만졌다 — 지금 그 부품이 가리키는 값으로 할 일을 돌려준다.
    pub(crate) fn edit(&self, tag: u64) -> Option<Edit> {
        if tag >> SLOT_BITS != self.generation {
            return None;
        }
        let slot = (tag & ((1 << PART_BITS) - 1)) as usize;
        let part = ((tag >> PART_BITS) & 0xff) as usize;
        let binding = self.bindings.get(slot.checked_sub(1)?)?;
        Some(match binding {
            Binding::Switch(control, on, toggle) => {
                let now = control.state() == NSControlStateValueOn;
                if now == *on {
                    return None;
                }
                Edit::Apply(toggle.clone())
            }
            Binding::Popup(control, actions) => {
                Edit::Apply(actions.get(usize::try_from(control.indexOfSelectedItem()).ok()?)?.clone())
            }
            Binding::Segmented(control, actions) => {
                Edit::Apply(actions.get(usize::try_from(control.selectedSegment()).ok()?)?.clone())
            }
            Binding::Stepper(control, _, actions) => {
                Edit::Apply(actions.get(usize::try_from(control.integerValue()).ok()?)?.clone())
            }
            Binding::Slider(control, _, ramp) => Edit::Apply((ramp.0)(control.doubleValue().round() as u32)),
            Binding::Field(control, field) => Edit::SetField(*field, control.stringValue().to_string()),
            Binding::Press(action) | Binding::Button(_, action) => Edit::Apply(action.clone()),
            Binding::Notice(view) => Edit::Apply(view.built.buttons.get(part.checked_sub(1)?)?.1.clone()),
        })
    }

    fn rebuild(&mut self) {
        let mtm = MainThreadMarker::from(&*self.scroll);
        // 다시 세울 때만 보던 자리를 지킨다. 처음엔 시스템이 제목줄 아래로 띄운 자리(음수 원점)를 그대로 둔다.
        let origin = self.scroll.documentView().map(|_| self.scroll.contentView().bounds().origin);
        self.bindings.clear();
        self.controls.clear();
        self.targets.clear();
        self.generation = (self.generation + 1) & ((1 << (64 - SLOT_BITS)) - 1);
        self.tiles.clear();
        let document = FlippedView::new(mtm);
        let mut column = Column::new(&document, 24.0);
        let mut gap = 12.0;
        if let Some(note) = self.page.note.clone() {
            column.add(&label(mtm, &note, 11.0, false, true), gap, true);
            gap = 16.0;
        }
        let groups = self.page.groups.clone();
        for group in &groups {
            if let Some(title) = &group.title {
                column.add(&label(mtm, title, 13.0, true, false), gap, false);
                gap = 8.0;
            }
            if group.rows.is_empty() {
                continue;
            }
            let card = group_box(mtm);
            if let Some(content) = card.contentView() {
                let mut rows = Column::new(&content, 0.0);
                for (index, row) in group.rows.iter().enumerate() {
                    if index > 0 {
                        rows.add(&separator(mtm), 0.0, true);
                    }
                    rows.add(&self.row_view(mtm, row), 0.0, true);
                }
                rows.close(0.0);
            }
            column.add(&card, gap, true);
            gap = 20.0;
        }
        column.close(24.0);
        self.scroll.setDocumentView(Some(&document));
        let clip = self.scroll.contentView();
        document.setTranslatesAutoresizingMaskIntoConstraints(false);
        document.leadingAnchor().constraintEqualToAnchor(&clip.leadingAnchor()).setActive(true);
        document.trailingAnchor().constraintEqualToAnchor(&clip.trailingAnchor()).setActive(true);
        document.topAnchor().constraintEqualToAnchor(&clip.topAnchor()).setActive(true);
        self.scroll.layoutSubtreeIfNeeded();
        if let Some(origin) = origin {
            clip.scrollToPoint(NSPoint::new(0.0, origin.y));
            self.scroll.reflectScrolledClipView(&clip);
        }
    }

    fn bind(&mut self, binding: Binding) -> usize {
        self.bindings.push(binding);
        self.bindings.len()
    }

    /// 부품을 bus 로 잇고 행 이름과 함께 적어 둔다 — 리그가 이름으로 부품을 찾아 누른다.
    fn wire(&mut self, control: &NSControl, slot: usize) {
        let target = bus::target(bus::Owner::Settings, (self.generation << SLOT_BITS) | slot as u64);
        // SAFETY: AppKit 은 타깃을 약하게 쥔다 — 폼이 부품과 함께 쥔다.
        unsafe {
            control.setTarget(Some(&target));
            control.setAction(Some(bus::action()));
        }
        self.targets.push(target);
        self.controls.push((self.row.clone(), control.retain()));
    }

    /// 리그 한 걸음 — 사람이 누른 것과 같은 target/action 길로 부품을 움직인다.
    /// `press:<행>` · `pick:<행>=<고를 것>` · `type:<행>=<글>` · `slide:<행>=<값>` · `scroll:<px>`.
    pub(crate) fn rig(&self, verb: &str, rest: &str) -> bool {
        if verb == "scroll" {
            let clip = self.scroll.contentView();
            let by: f64 = rest.parse().unwrap_or(0.0);
            let y = clip.bounds().origin.y + by;
            clip.scrollToPoint(NSPoint::new(0.0, y));
            self.scroll.reflectScrolledClipView(&clip);
            return true;
        }
        let (row, value) = rest.split_once('=').unwrap_or((rest, ""));
        if verb == "press" {
            let notice_button = self.bindings.iter().find_map(|binding| match binding {
                Binding::Notice(view) => view.buttons.iter().find(|(title, _)| title == row).map(|(_, button)| button.clone()),
                _ => None,
            });
            if let Some(button) = notice_button {
                unsafe { button.performClick(None) };
                return true;
            }
        }
        let Some(index) = self.controls.iter().position(|(name, _)| name == row) else {
            return false;
        };
        let control = &self.controls[index].1;
        match verb {
            "press" => unsafe { control.performClick(None) },
            // 사람이 누른 것처럼 다음 실행 루프에서 연다 — winit 처리기 안에서 부르면 메뉴 추적이 그 처리기를 붙잡는다.
            "open" => unsafe {
                let _: () = msg_send![&**control, performSelector: objc2::sel!(performClick:), withObject: std::ptr::null::<AnyObject>(), afterDelay: 0.0f64];
            },
            "close" => match &self.bindings[index] {
                Binding::Popup(popup, _) => popup.menu().map(|menu| menu.cancelTracking()).unwrap_or(()),
                _ => return false,
            },
            "pick" => {
                let rows = self.page.groups.iter().flat_map(|group| &group.rows);
                let Some(choice) = rows
                    .filter(|line| line.label == row)
                    .find_map(|line| line.control.as_ref().and_then(choices_of))
                    .and_then(|choices| choices.iter().position(|choice| choice.label == value))
                else {
                    return false;
                };
                match &self.bindings[index] {
                    Binding::Popup(popup, _) => popup.selectItemAtIndex(choice as isize),
                    Binding::Segmented(segmented, _) => segmented.setSelectedSegment(choice as isize),
                    Binding::Stepper(stepper, _, _) => stepper.setIntegerValue(choice as isize),
                    _ => return false,
                }
                unsafe { control.sendAction_to(control.action(), control.target().as_deref()) };
            }
            "type" | "slide" => {
                match verb {
                    "type" => control.setStringValue(&NSString::from_str(value)),
                    _ => control.setDoubleValue(value.parse().unwrap_or(0.0)),
                }
                unsafe { control.sendAction_to(control.action(), control.target().as_deref()) };
            }
            _ => return false,
        }
        true
    }

    /// 폼을 한 화면 아래로 — 투어가 긴 쪽을 찍는다. 더 내려갈 데가 없으면 `false`.
    pub(crate) fn scroll_page(&self) -> bool {
        let clip = self.scroll.contentView();
        let Some(document) = self.scroll.documentView() else { return false };
        let visible = clip.bounds();
        let bottom = document.frame().size.height - visible.size.height;
        if visible.origin.y >= bottom - 1.0 {
            return false;
        }
        let step = (visible.size.height - 48.0).max(48.0);
        clip.scrollToPoint(NSPoint::new(0.0, (visible.origin.y + step).min(bottom)));
        self.scroll.reflectScrolledClipView(&clip);
        true
    }

    fn row_view(&mut self, mtm: MainThreadMarker, row: &Row) -> Retained<NSView> {
        self.row = row.label.clone();
        if let Some(Control::Tiles(tiles)) = &row.control {
            return self.tiles_view(mtm, tiles);
        }
        if let Some(Control::Notice(notice)) = &row.control {
            return self.notice_view(mtm, notice);
        }
        // 이름·설명은 왼쪽, 부품은 오른쪽에 붙인다. 쌓기 뷰에 맡기면 남는 폭이 이름 앞으로 가서 글이 오른쪽에 몰렸다.
        let line = NSView::new(mtm);
        line.setTranslatesAutoresizingMaskIntoConstraints(false);
        let words = NSView::new(mtm);
        let mut lines = Column::new(&words, 0.0);
        lines.add(&label(mtm, &row.label, 13.0, false, false), 0.0, false);
        if !row.hint.is_empty() {
            let hint = label(mtm, &row.hint, 11.0, false, true);
            hint.setContentCompressionResistancePriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
            hint.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
            lines.add(&hint, 2.0, true);
        }
        lines.close(0.0);
        words.setTranslatesAutoresizingMaskIntoConstraints(false);
        line.addSubview(&words);
        words.leadingAnchor().constraintEqualToAnchor_constant(&line.leadingAnchor(), 12.0).setActive(true);
        words.centerYAnchor().constraintEqualToAnchor(&line.centerYAnchor()).setActive(true);
        words.topAnchor().constraintGreaterThanOrEqualToAnchor_constant(&line.topAnchor(), 9.0).setActive(true);
        line.bottomAnchor().constraintGreaterThanOrEqualToAnchor_constant(&words.bottomAnchor(), 9.0).setActive(true);
        let trailing = match &row.control {
            Some(control) => {
                let view = self.control_view(mtm, control);
                view.setTranslatesAutoresizingMaskIntoConstraints(false);
                view.setContentCompressionResistancePriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
                line.addSubview(&view);
                line.trailingAnchor().constraintEqualToAnchor_constant(&view.trailingAnchor(), 12.0).setActive(true);
                view.centerYAnchor().constraintEqualToAnchor(&line.centerYAnchor()).setActive(true);
                view.topAnchor().constraintGreaterThanOrEqualToAnchor_constant(&line.topAnchor(), 6.0).setActive(true);
                line.bottomAnchor().constraintGreaterThanOrEqualToAnchor_constant(&view.bottomAnchor(), 6.0).setActive(true);
                view.leadingAnchor()
            }
            None => line.trailingAnchor(),
        };
        trailing.constraintGreaterThanOrEqualToAnchor_constant(&words.trailingAnchor(), 16.0).setActive(true);
        // 설명은 부품 앞까지 다 써서 접는다 — 이 끌림이 없으면 설명이 제 최소 폭으로 접혀 한 줄에 몇 글자만 섰다.
        let reach = trailing.constraintEqualToAnchor_constant(&words.trailingAnchor(), 16.0);
        // 부품이 제 폭을 지키는 힘(250)보다 약하게 — 더 세면 단추가 설명 쪽으로 늘어났다.
        reach.setPriority(240.0);
        reach.setActive(true);
        line.heightAnchor().constraintGreaterThanOrEqualToConstant(40.0).setActive(true);
        line
    }

    fn control_view(&mut self, mtm: MainThreadMarker, control: &Control) -> Retained<NSView> {
        match control {
            Control::Switch { on, toggle } => {
                let switch = NSSwitch::new(mtm);
                switch.setState(if *on { NSControlStateValueOn } else { NSControlStateValueOff });
                let tag = self.bind(Binding::Switch(switch.clone(), *on, toggle.clone()));
                self.wire(&switch, tag);
                Retained::into_super(Retained::into_super(switch))
            }
            Control::Popup(choices) => {
                let popup = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
                for choice in choices {
                    popup.addItemWithTitle(&text(&choice.label));
                }
                popup.selectItemAtIndex(choices.iter().position(|c| c.on).map_or(-1, |i| i as isize));
                let tag = self.bind(Binding::Popup(popup.clone(), choices.iter().map(|c| c.action.clone()).collect()));
                self.wire(&popup, tag);
                Retained::into_super(Retained::into_super(Retained::into_super(popup)))
            }
            Control::Segmented(choices) => {
                let labels: Vec<_> = choices.iter().map(|c| text(&c.label)).collect();
                let segmented = unsafe {
                    NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
                        &NSArray::from_retained_slice(&labels),
                        NSSegmentSwitchTracking::SelectOne,
                        None,
                        None,
                        mtm,
                    )
                };
                segmented.setSelectedSegment(choices.iter().position(|c| c.on).map_or(-1, |i| i as isize));
                let tag = self.bind(Binding::Segmented(segmented.clone(), choices.iter().map(|c| c.action.clone()).collect()));
                self.wire(&segmented, tag);
                Retained::into_super(Retained::into_super(segmented))
            }
            Control::Stepper(choices) => {
                let selected = choices.iter().position(|c| c.on).unwrap_or(0);
                let value = label(mtm, choices.get(selected).map_or("", |c| c.label.as_str()), 13.0, false, false);
                value.setAlignment(objc2_app_kit::NSTextAlignment::Right);
                let stepper = NSStepper::new(mtm);
                stepper.setMinValue(0.0);
                stepper.setMaxValue(choices.len().saturating_sub(1) as f64);
                stepper.setIncrement(1.0);
                stepper.setValueWraps(false);
                stepper.setIntegerValue(selected as isize);
                let tag = self.bind(Binding::Stepper(stepper.clone(), value.clone(), choices.iter().map(|c| c.action.clone()).collect()));
                self.wire(&stepper, tag);
                let pair = stack(mtm, false, 6.0);
                pair.setAlignment(NSLayoutAttribute::CenterY);
                pair.addArrangedSubview(&value);
                pair.addArrangedSubview(&stepper);
                Retained::into_super(pair)
            }
            Control::Slider { min, max, value, unit, action: make } => {
                let slider = unsafe {
                    NSSlider::sliderWithValue_minValue_maxValue_target_action(*value as f64, *min as f64, *max as f64, None, None, mtm)
                };
                slider.setContinuous(false);
                slider.widthAnchor().constraintEqualToConstant(180.0).setActive(true);
                let shown = label(mtm, &format!("{value}{unit}"), 13.0, false, false);
                shown.setAlignment(objc2_app_kit::NSTextAlignment::Right);
                shown.widthAnchor().constraintEqualToConstant(48.0).setActive(true);
                let tag = self.bind(Binding::Slider(slider.clone(), shown.clone(), *make));
                self.wire(&slider, tag);
                let pair = stack(mtm, false, 8.0);
                pair.setAlignment(NSLayoutAttribute::CenterY);
                pair.addArrangedSubview(&slider);
                pair.addArrangedSubview(&shown);
                Retained::into_super(pair)
            }
            Control::Field { field, value, placeholder } => {
                let input = NSTextField::textFieldWithString(&NSString::from_str(value), mtm);
                if !placeholder.is_empty() {
                    input.setPlaceholderString(Some(&text(placeholder)));
                }
                if let Some(cell) = input.cell() {
                    cell.setSendsActionOnEndEditing(true);
                    cell.setScrollable(true);
                }
                input.widthAnchor().constraintGreaterThanOrEqualToConstant(240.0).setActive(true);
                let tag = self.bind(Binding::Field(input.clone(), *field));
                self.wire(&input, tag);
                Retained::into_super(Retained::into_super(input))
            }
            Control::Buttons(buttons) => {
                let line = stack(mtm, false, 8.0);
                line.setAlignment(NSLayoutAttribute::CenterY);
                for button in buttons {
                    let view = unsafe { NSButton::buttonWithTitle_target_action(&text(&button.title), None, None, mtm) };
                    style_button(&view, button);
                    let tag = self.bind(Binding::Button(view.clone(), button.action.clone()));
                    // 리그는 단추 이름으로 누른다(`press:<단추 이름>`).
                    self.row = button.title.clone();
                    self.wire(&view, tag);
                    line.addArrangedSubview(&view);
                }
                Retained::into_super(line)
            }
            Control::Tiles(_) => NSView::new(mtm),
            Control::Notice(_) => NSView::new(mtm),
        }
    }

    fn image(&mut self, art: &Art) -> Option<Retained<NSImage>> {
        if let Some(image) = self.images.get(&art.key) {
            return Some(image.clone());
        }
        let image = (art.image)(&art.key)?;
        image.setSize(NSSize::new(54.0, 54.0));
        self.images.insert(art.key.clone(), image.clone());
        Some(image)
    }

    /// 그림 타일은 한 줄로 늘어서고 묶음 폭을 넘으면 옆으로 민다(앱 아이콘 열다섯 — Rex 의 아이콘 줄과 같은 꼴).
    fn tiles_view(&mut self, mtm: MainThreadMarker, tiles: &[(Choice, Art)]) -> Retained<NSView> {
        let strip = NSScrollView::new(mtm);
        strip.setHasHorizontalScroller(true);
        strip.setHasVerticalScroller(false);
        strip.setAutohidesScrollers(true);
        strip.setDrawsBackground(false);
        strip.setTranslatesAutoresizingMaskIntoConstraints(false);
        strip.heightAnchor().constraintEqualToConstant(122.0).setActive(true);
        let line: Retained<NSView> = Retained::into_super(FlippedView::new(mtm));
        let mut previous: Option<Retained<NSBox>> = None;
        for (choice, art) in tiles {
            let Some(image) = self.image(art) else { continue };
            let button = unsafe {
                NSButton::buttonWithTitle_image_target_action(&text(&choice.label), &image, None, None, mtm)
            };
            button.setImagePosition(NSCellImagePosition::ImageAbove);
            button.setBordered(false);
            button.setFont(Some(&NSFont::systemFontOfSize(11.0)));
            let tag = self.bind(Binding::Press(choice.action.clone()));
            self.row = choice.label.clone();
            self.wire(&button, tag);
            let frame = group_box(mtm);
            paint_tile(&frame, choice.on);
            if let Some(content) = frame.contentView() {
                content.addSubview(&button);
                pin(&button, &content, NSEdgeInsets { top: 8.0, left: 6.0, bottom: 6.0, right: 6.0 });
            }
            line.addSubview(&frame);
            frame.widthAnchor().constraintEqualToConstant(96.0).setActive(true);
            frame.heightAnchor().constraintEqualToConstant(96.0).setActive(true);
            frame.topAnchor().constraintEqualToAnchor_constant(&line.topAnchor(), 12.0).setActive(true);
            line.bottomAnchor().constraintEqualToAnchor_constant(&frame.bottomAnchor(), 12.0).setActive(true);
            match &previous {
                Some(before) => frame.leadingAnchor().constraintEqualToAnchor_constant(&before.trailingAnchor(), 10.0),
                None => frame.leadingAnchor().constraintEqualToAnchor_constant(&line.leadingAnchor(), 12.0),
            }
            .setActive(true);
            self.tiles.push(frame.clone());
            previous = Some(frame);
        }
        if let Some(last) = previous {
            line.trailingAnchor().constraintEqualToAnchor_constant(&last.trailingAnchor(), 12.0).setActive(true);
        }
        strip.setDocumentView(Some(&line));
        let clip = strip.contentView();
        line.setTranslatesAutoresizingMaskIntoConstraints(false);
        line.leadingAnchor().constraintEqualToAnchor(&clip.leadingAnchor()).setActive(true);
        line.topAnchor().constraintEqualToAnchor(&clip.topAnchor()).setActive(true);
        // 타일이 적어 폭이 남으면 문서를 보이는 폭까지 늘린다 — 줄이 왼쪽에서 시작한다.
        line.widthAnchor().constraintGreaterThanOrEqualToAnchor(&clip.widthAnchor()).setActive(true);
        Retained::into_super(strip)
    }

    fn notice_view(&mut self, mtm: MainThreadMarker, notice: &Notice) -> Retained<NSView> {
        let holder = NSView::new(mtm);
        holder.setTranslatesAutoresizingMaskIntoConstraints(false);
        holder.heightAnchor().constraintGreaterThanOrEqualToConstant(60.0).setActive(true);
        let slot = self.bindings.len() + 1;
        let mut view = NoticeView { holder: holder.clone(), built: notice.clone(), targets: Vec::new(), buttons: Vec::new() };
        self.fill_notice(mtm, &mut view, slot);
        self.bindings.push(Binding::Notice(view));
        holder
    }

    /// 알림 카드 안쪽을 (다시) 세운다.
    fn fill_notice(&mut self, mtm: MainThreadMarker, view: &mut NoticeView, slot: usize) {
        for child in view.holder.subviews().iter() {
            child.removeFromSuperview();
        }
        let notice = view.built.clone();
        let holder = &view.holder;
        let icon = self.image(&notice.icon).map(|image| NSImageView::imageViewWithImage(&image, mtm)).unwrap_or_else(|| NSImageView::new(mtm));
        icon.setTranslatesAutoresizingMaskIntoConstraints(false);
        holder.addSubview(&icon);
        icon.widthAnchor().constraintEqualToConstant(40.0).setActive(true);
        icon.heightAnchor().constraintEqualToConstant(40.0).setActive(true);
        icon.leadingAnchor().constraintEqualToAnchor_constant(&holder.leadingAnchor(), 12.0).setActive(true);
        icon.centerYAnchor().constraintEqualToAnchor(&holder.centerYAnchor()).setActive(true);
        if let Some(mark) = &notice.mark {
            let glyph = match mark {
                Mark::Glyph { art, .. } => self.image(art),
                _ => None,
            };
            let badge = badge_view(mtm, mark, glyph);
            holder.addSubview(&badge);
            badge.trailingAnchor().constraintEqualToAnchor_constant(&icon.trailingAnchor(), 4.0).setActive(true);
            badge.bottomAnchor().constraintEqualToAnchor_constant(&icon.bottomAnchor(), 4.0).setActive(true);
        }

        let words = NSView::new(mtm);
        let mut lines = Column::new(&words, 0.0);
        lines.add(&label(mtm, &notice.title, 13.0, true, false), 0.0, false);
        for (index, line) in notice.body.iter().enumerate() {
            let body = label(mtm, line, 11.0, false, true);
            if index == 0 && notice.warn {
                body.setTextColor(Some(&NSColor::systemOrangeColor()));
            }
            body.setContentCompressionResistancePriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
            body.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
            lines.add(&body, 2.0, true);
        }
        lines.close(0.0);
        words.setTranslatesAutoresizingMaskIntoConstraints(false);
        holder.addSubview(&words);
        words.leadingAnchor().constraintEqualToAnchor_constant(&icon.trailingAnchor(), 14.0).setActive(true);
        words.centerYAnchor().constraintEqualToAnchor(&holder.centerYAnchor()).setActive(true);
        words.topAnchor().constraintGreaterThanOrEqualToAnchor_constant(&holder.topAnchor(), 10.0).setActive(true);

        let actions = stack(mtm, false, 8.0);
        actions.setAlignment(NSLayoutAttribute::CenterY);
        if notice.disabled {
            let spinner = NSProgressIndicator::new(mtm);
            spinner.setStyle(NSProgressIndicatorStyle::Spinning);
            spinner.setControlSize(NSControlSize::Small);
            spinner.setIndeterminate(true);
            if !crate::motion::reduced() {
                unsafe { spinner.startAnimation(None) };
            }
            actions.addArrangedSubview(&spinner);
        }
        view.targets.clear();
        view.buttons.clear();
        let last = notice.buttons.len().saturating_sub(1);
        for (index, (title, _)) in notice.buttons.iter().enumerate() {
            let button = unsafe { NSButton::buttonWithTitle_target_action(&text(title), None, None, mtm) };
            if index == last {
                button.setBezelColor(Some(&NSColor::controlAccentColor()));
            }
            button.setEnabled(!notice.disabled);
            let tag = (self.generation << SLOT_BITS) | (((index + 1) as u64) << PART_BITS) | slot as u64;
            let target = bus::target(bus::Owner::Settings, tag);
            unsafe {
                button.setTarget(Some(&target));
                button.setAction(Some(bus::action()));
            }
            actions.addArrangedSubview(&button);
            view.targets.push(target);
            view.buttons.push((title.clone(), button));
        }
        holder.addSubview(&actions);
        holder.trailingAnchor().constraintEqualToAnchor_constant(&actions.trailingAnchor(), 12.0).setActive(true);
        actions.centerYAnchor().constraintEqualToAnchor(&holder.centerYAnchor()).setActive(true);
        actions.leadingAnchor().constraintGreaterThanOrEqualToAnchor_constant(&words.trailingAnchor(), 12.0).setActive(true);
        // 설명이 단추 앞까지 다 써서 접게 — 행(`row_view`)과 같은 끌림.
        let reach = actions.leadingAnchor().constraintEqualToAnchor_constant(&words.trailingAnchor(), 12.0);
        reach.setPriority(240.0);
        reach.setActive(true);
        holder.bottomAnchor().constraintGreaterThanOrEqualToAnchor_constant(&words.bottomAnchor(), 10.0).setActive(true);
    }

    /// 모양이 같은 쪽의 새 값을 부품에 옮긴다. 쓰고 있는 글 칸은 건드리지 않는다.
    fn refresh(&mut self) {
        let controls: Vec<Control> = self.page.groups.iter().flat_map(|group| &group.rows).filter_map(|row| row.control.clone()).collect();
        self.refresh_notices(&controls);
        let mut bindings = self.bindings.iter_mut();
        let mut tiles = self.tiles.iter();
        for control in &controls {
            if let Control::Buttons(buttons) = control {
                for button in buttons {
                    if let Some(Binding::Button(view, action)) = bindings.next() {
                        style_button(view, button);
                        *action = button.action.clone();
                    }
                }
                continue;
            }
            if let Control::Tiles(choices) = control {
                for (choice, _) in choices {
                    let _ = bindings.next();
                    if let Some(frame) = tiles.next() {
                        paint_tile(frame, choice.on);
                    }
                }
                continue;
            }
            let Some(binding) = bindings.next() else { return };
            match (control, binding) {
                (Control::Switch { on, toggle }, Binding::Switch(switch, was, action)) => {
                    switch.setState(if *on { NSControlStateValueOn } else { NSControlStateValueOff });
                    *was = *on;
                    *action = toggle.clone();
                }
                (Control::Popup(choices), Binding::Popup(popup, actions)) => {
                    popup.selectItemAtIndex(choices.iter().position(|c| c.on).map_or(-1, |i| i as isize));
                    *actions = choices.iter().map(|c| c.action.clone()).collect();
                }
                (Control::Segmented(choices), Binding::Segmented(segmented, actions)) => {
                    segmented.setSelectedSegment(choices.iter().position(|c| c.on).map_or(-1, |i| i as isize));
                    *actions = choices.iter().map(|c| c.action.clone()).collect();
                }
                (Control::Stepper(choices), Binding::Stepper(stepper, shown, actions)) => {
                    let selected = choices.iter().position(|c| c.on).unwrap_or(0);
                    stepper.setIntegerValue(selected as isize);
                    shown.setStringValue(&text(choices.get(selected).map_or("", |c| c.label.as_str())));
                    *actions = choices.iter().map(|c| c.action.clone()).collect();
                }
                (Control::Slider { value, unit, .. }, Binding::Slider(slider, shown, _)) => {
                    slider.setDoubleValue(*value as f64);
                    shown.setStringValue(&NSString::from_str(&format!("{value}{unit}")));
                }
                (Control::Field { value, .. }, Binding::Field(input, _)) => {
                    if input.currentEditor().is_none() {
                        input.setStringValue(&NSString::from_str(value));
                    }
                }
                _ => {}
            }
        }
    }

    /// 알림 카드가 바뀌었으면 안쪽을 다시 세운다. 제목·표시 종류·단추가 바뀌면 흐렸다 나타난다 —
    /// 바쁜 쪽으로 갈 때는 `RESPONSE_ENTER`, 돌아올 때는 `RESPONSE_SETTLE`(새 판 카드와 같은 길이).
    fn refresh_notices(&mut self, controls: &[Control]) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let notices: Vec<&Notice> = controls.iter().filter_map(|control| match control {
            Control::Notice(notice) => Some(notice),
            _ => None,
        }).collect();
        let slots: Vec<usize> = self.bindings.iter().enumerate().filter_map(|(index, binding)| matches!(binding, Binding::Notice(_)).then_some(index)).collect();
        for (notice, index) in notices.into_iter().zip(slots) {
            let Binding::Notice(view) = &mut self.bindings[index] else { continue };
            if view.built == *notice {
                continue;
            }
            let morph = view.built.morph_key() != notice.morph_key();
            let entering = notice.busy();
            let placeholder = NoticeView { holder: view.holder.clone(), built: notice.clone(), targets: Vec::new(), buttons: Vec::new() };
            let mut view = std::mem::replace(view, placeholder);
            view.built = notice.clone();
            self.fill_notice(mtm, &mut view, index + 1);
            if morph && !crate::motion::reduced() {
                fade_in(&view.holder, if entering { crate::motion::RESPONSE_ENTER } else { crate::motion::RESPONSE_SETTLE });
            }
            self.bindings[index] = Binding::Notice(view);
        }
    }
}

fn badge_view(mtm: MainThreadMarker, mark: &Mark, glyph: Option<Retained<NSImage>>) -> Retained<NSBox> {
    let badge = group_box(mtm);
    badge.setCornerRadius(10.0);
    badge.widthAnchor().constraintEqualToConstant(20.0).setActive(true);
    badge.heightAnchor().constraintEqualToConstant(20.0).setActive(true);
    let Some(content) = badge.contentView() else { return badge };
    match mark {
        Mark::Glyph { tone, .. } => {
            let fill = match tone {
                Tone::Success => NSColor::systemGreenColor(),
                Tone::Accent => NSColor::controlAccentColor(),
                Tone::Warning => NSColor::systemOrangeColor(),
            };
            badge.setFillColor(&fill);
            if let Some(image) = glyph {
                image.setTemplate(true);
                image.setSize(NSSize::new(12.0, 12.0));
                let view = NSImageView::imageViewWithImage(&image, mtm);
                view.setContentTintColor(Some(&NSColor::whiteColor()));
                view.setTranslatesAutoresizingMaskIntoConstraints(false);
                content.addSubview(&view);
                view.centerXAnchor().constraintEqualToAnchor(&content.centerXAnchor()).setActive(true);
                view.centerYAnchor().constraintEqualToAnchor(&content.centerYAnchor()).setActive(true);
            }
        }
        Mark::Spin | Mark::Fill(_) => {
            badge.setFillColor(&NSColor::windowBackgroundColor());
            let progress = NSProgressIndicator::new(mtm);
            progress.setStyle(NSProgressIndicatorStyle::Spinning);
            progress.setControlSize(NSControlSize::Small);
            if let Mark::Fill(value) = mark {
                progress.setIndeterminate(false);
                progress.setMinValue(0.0);
                progress.setMaxValue(1.0);
                progress.setDoubleValue(f64::from(value.clamp(0.0, 1.0)));
            } else {
                progress.setIndeterminate(true);
                if !crate::motion::reduced() {
                    unsafe { progress.startAnimation(None) };
                }
            }
            progress.setTranslatesAutoresizingMaskIntoConstraints(false);
            content.addSubview(&progress);
            progress.widthAnchor().constraintEqualToConstant(16.0).setActive(true);
            progress.heightAnchor().constraintEqualToConstant(16.0).setActive(true);
            progress.centerXAnchor().constraintEqualToAnchor(&content.centerXAnchor()).setActive(true);
            progress.centerYAnchor().constraintEqualToAnchor(&content.centerYAnchor()).setActive(true);
        }
    }
    badge
}

/// 막 바꿔 끼운 뷰를 투명에서 나타나게 한다. 길이는 움직임 토큰의 스프링 response.
fn fade_in(view: &NSView, response: f32) {
    view.setAlphaValue(0.0);
    let target = view.retain();
    let block = block2::RcBlock::new(move |context: std::ptr::NonNull<objc2_app_kit::NSAnimationContext>| {
        unsafe { context.as_ref() }.setDuration(f64::from(response));
        let animator: Retained<NSView> = unsafe { msg_send![&*target, animator] };
        animator.setAlphaValue(1.0);
    });
    objc2_app_kit::NSAnimationContext::runAnimationGroup(&block);
}

fn style_button(view: &NSButton, button: &Button) {
    view.setEnabled(button.enabled);
    view.setHasDestructiveAction(button.style == ButtonStyle::Destructive);
    view.setBezelColor(if button.style == ButtonStyle::Primary { Some(NSColor::controlAccentColor()) } else { None }.as_deref());
}

fn paint_tile(frame: &NSBox, selected: bool) {
    if selected {
        frame.setBorderWidth(2.0);
        frame.setBorderColor(&NSColor::controlAccentColor());
    } else {
        frame.setBorderWidth(1.0);
        frame.setBorderColor(&NSColor::separatorColor());
    }
}

/// 모양 — 묶음 이름, 행 이름·설명, 부품 종류와 고를 것의 이름. 값(켜짐·고른 자리)은 뺀다.
fn same_shape(a: &Page, b: &Page) -> bool {
    fn kind(control: Option<&Control>) -> String {
        match control {
            None => String::new(),
            Some(Control::Switch { .. }) => "switch".into(),
            Some(Control::Popup(c)) | Some(Control::Segmented(c)) | Some(Control::Stepper(c)) => {
                c.iter().map(|c| c.label.as_str()).collect::<Vec<_>>().join("\u{1f}")
            }
            Some(Control::Slider { min, max, .. }) => format!("slider{min}-{max}"),
            Some(Control::Field { field, .. }) => format!("field{field:?}"),
            Some(Control::Tiles(t)) => t.iter().map(|(c, a)| format!("{}{}", c.label, a.key)).collect(),
            Some(Control::Buttons(b)) => b.iter().map(|b| format!("button{}", b.title)).collect::<Vec<_>>().join("\u{1f}"),
            // 알림 카드는 안쪽을 제자리에서 다시 세운다(`refresh_notices`) — 폼 전체를 다시 세우지 않는다.
            Some(Control::Notice(_)) => "notice".into(),
        }
    }
    a.note == b.note
        && a.groups.len() == b.groups.len()
        && a.groups.iter().zip(&b.groups).all(|(a, b)| {
            a.title == b.title
                && a.rows.len() == b.rows.len()
                && a.rows.iter().zip(&b.rows).all(|(a, b)| {
                    a.label == b.label && a.hint == b.hint && kind(a.control.as_ref()) == kind(b.control.as_ref())
                        && std::mem::discriminant(&a.control) == std::mem::discriminant(&b.control)
                })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(on: bool, extra: bool) -> Page {
        let mut group = Group::new(Some("묶음")).row(Row::new("켜기", "", Some(Control::Switch {
            on,
            toggle: SettingsAction::ToggleFileTree,
        })));
        if extra {
            group.push(Row::new("시작 폴더", "", Some(Control::Field {
                field: SettingsInput::CwdPath,
                value: "/tmp".into(),
                placeholder: String::new(),
            })));
        }
        Page { note: None, groups: vec![group] }
    }

    #[test]
    fn values_keep_the_shape_but_rows_change_it() {
        assert!(same_shape(&page(true, false), &page(false, false)), "값만 바뀌면 부품을 그대로 두고 값만 옮긴다");
        assert!(!same_shape(&page(true, false), &page(true, true)), "행이 늘면 다시 세운다");
    }

    #[test]
    fn buttons_keep_the_shape_when_only_enabled_changes() {
        let row = |enabled| Page {
            note: None,
            groups: vec![Group::new(None).row(Row::new("", "", Some(Control::Buttons(vec![
                Button::new("목록 지우기", SettingsAction::ToggleFileTree).destructive().enabled(enabled),
            ]))))],
        };
        assert!(same_shape(&row(true), &row(false)), "켜고 끄기는 제자리에서 바꾼다");
    }
}
