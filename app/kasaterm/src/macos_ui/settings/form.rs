//! 설정 쪽을 AppKit 폼으로 세우는 작은 틀 — 쪽(`Page`)은 묶음(`Group`), 묶음은 행(`Row`), 행은
//! 이름·설명과 부품(`Control`) 하나다. 쪽마다 이 값을 지금 설정에서 만들어 주면(`native_settings/<쪽>.rs`)
//! 여기서 NSSwitch·NSPopUpButton 같은 진짜 부품으로 세우고, 사람이 고친 값은 각 부품이 든
//! `SettingsAction` 으로 돌려준다. 저장·적용은 wgpu 설정과 같은 `native_settings_apply` 길이다.

use std::collections::HashMap;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSBox, NSBoxType, NSButton, NSControlSize, NSImageView, NSProgressIndicator, NSProgressIndicatorStyle, NSCellImagePosition, NSColor, NSControl, NSControlStateValueOff,
    NSControlStateValueOn, NSFont, NSImage, NSLayoutAttribute, NSLayoutConstraintOrientation,
    NSPopUpButton, NSScrollView, NSSegmentSwitchTracking, NSSegmentedControl, NSSlider, NSStackView,
    NSColorSpace, NSColorWell, NSControlTextEditingDelegate, NSEvent, NSSecureTextField, NSStepper, NSSwitch,
    NSTextDelegate, NSTextField, NSTextFieldDelegate, NSTextView, NSTextViewDelegate, NSTitlePosition,
    NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSEdgeInsets, NSNotification, NSPoint, NSRect, NSSize, NSString};

use super::page::*;
use crate::macos_ui::bus;
use crate::native_settings::Target;
use crate::{SettingsAction, SettingsInput};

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

/// 사람이 부품을 만졌을 때 무엇을 할지.
pub(crate) enum Edit {
    /// wgpu 설정의 클릭과 같은 처리(`App::native_settings_press`).
    Press(Target),
    /// 글 칸 — `value` 는 사람이 고친 글(안 고쳤으면 `None` — 비밀번호 가림 글을 버퍼에 다시 쓰지 않는다),
    /// `commit` 이면 wgpu 칸 놓기와 같은 마무리(이름·성격 flush, 로그인 코드 제출)까지.
    Text { field: SettingsInput, value: Option<String>, commit: bool },
}

fn press(action: &SettingsAction) -> Edit {
    Edit::Press(Target::Setting(action.clone()))
}

/// 글 칸 하나 — 한 줄(NSTextField·NSSecureTextField) 또는 여러 줄(NSTextView).
enum Typed {
    Line(Retained<NSTextField>),
    Area(Retained<NSTextView>),
}

impl Typed {
    fn value(&self) -> String {
        match self {
            Self::Line(field) => field.stringValue().to_string(),
            Self::Area(view) => view.string().to_string(),
        }
    }

    fn set(&self, value: &str) {
        match self {
            Self::Line(field) => field.setStringValue(&NSString::from_str(value)),
            Self::Area(view) => view.setString(&NSString::from_str(value)),
        }
    }

    fn editing(&self) -> bool {
        match self {
            Self::Line(field) => field.currentEditor().is_some(),
            Self::Area(view) => view.window().and_then(|window| window.firstResponder()).is_some_and(|responder| {
                let me: &objc2_app_kit::NSResponder = view;
                std::ptr::eq(&*responder, me)
            }),
        }
    }

    fn view(&self) -> Retained<NSView> {
        match self {
            Self::Line(field) => Retained::into_super(Retained::into_super(field.clone())),
            Self::Area(view) => Retained::into_super(Retained::into_super(view.clone())),
        }
    }
}

/// 부품 하나와 그 부품이 든 값. 부품의 `tag` 는 이 목록의 자리 + 1 이다.
enum Binding {
    Switch(Retained<NSSwitch>, bool, SettingsAction),
    Popup(Retained<NSPopUpButton>, Vec<SettingsAction>),
    Segmented(Retained<NSSegmentedControl>, Vec<SettingsAction>),
    Toggles(Retained<NSSegmentedControl>, Vec<bool>, Vec<SettingsAction>),
    Stepper(Retained<NSStepper>, Retained<NSTextField>, Vec<SettingsAction>),
    Slider(Retained<NSSlider>, Retained<NSTextField>, Ramp),
    Text(Typed, SettingsInput, Retained<TextWatch>),
    Button(Retained<NSButton>, Target),
    Menu(Retained<NSPopUpButton>, Vec<Target>),
    Color(Retained<NSColorWell>, Paint),
    Meters(Vec<(Retained<NSProgressIndicator>, Retained<NSTextField>, Retained<NSTextField>)>),
    Picture(Retained<NSImageView>),
    Notice(NoticeView),
}

/// 세운 폼. 같은 모양이면 값만 고치고, 모양이 바뀌면(행이 늘고 줄면) 통째로 다시 세운다.
pub(crate) struct Form {
    pub scroll: Retained<NSScrollView>,
    page: Page,
    bindings: Vec<Binding>,
    /// 리그가 이름으로 찾는 부품 — (행 이름(단추·타일은 제 이름), 그 묶음 자리, 부품).
    controls: Vec<(String, usize, Retained<NSControl>)>,
    /// `bindings` 와 같은 자리의 행 이름.
    labels: Vec<String>,
    targets: Vec<Retained<bus::UiTarget>>,
    generation: u64,
    row: String,
    tiles: Vec<Retained<NSBox>>,
    images: HashMap<String, Retained<NSImage>>,
    /// wgpu 가 그릴 자리(`Control::Canvas`).
    canvases: Vec<(&'static str, Retained<NSView>)>,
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

pub(crate) struct WatchState {
    tag: u64,
    /// 사람이 글을 고쳤나 — 안 고쳤으면 마무리 때 버퍼에 다시 쓰지 않는다(비밀번호 가림 글).
    dirty: std::cell::Cell<bool>,
}

define_class!(
    // SAFETY: NSObject 는 서브클래싱 제약이 없고, TextWatch 는 Drop 을 구현하지 않는다.
    #[unsafe(super(objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermSettingsTextWatch"]
    #[ivars = WatchState]
    pub(crate) struct TextWatch;

    unsafe impl NSObjectProtocol for TextWatch {}

    unsafe impl NSControlTextEditingDelegate for TextWatch {
        #[unsafe(method(controlTextDidChange:))]
        fn control_changed(&self, notification: &NSNotification) {
            if let Some(field) = notification.object().and_then(|object| object.downcast::<NSTextField>().ok()) {
                self.changed(field.stringValue().to_string());
            }
        }

        #[unsafe(method(controlTextDidEndEditing:))]
        fn control_ended(&self, _notification: &NSNotification) {
            self.ended();
        }
    }

    unsafe impl NSTextFieldDelegate for TextWatch {}

    unsafe impl NSTextDelegate for TextWatch {
        #[unsafe(method(textDidChange:))]
        fn text_changed(&self, notification: &NSNotification) {
            if let Some(view) = notification.object().and_then(|object| object.downcast::<NSTextView>().ok()) {
                self.changed(view.string().to_string());
            }
        }

        #[unsafe(method(textDidEndEditing:))]
        fn text_ended(&self, _notification: &NSNotification) {
            self.ended();
        }
    }

    unsafe impl NSTextViewDelegate for TextWatch {}
);

impl TextWatch {
    fn new(mtm: MainThreadMarker, tag: u64) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(WatchState { tag, dirty: std::cell::Cell::new(false) });
        unsafe { msg_send![super(this), init] }
    }

    /// 글이 바뀔 때마다 버퍼에 올린다 — 단추는 글 칸 초점을 안 가져가서, 떠날 때만 올리면 「저장」이 빈 글로 돌았다.
    fn changed(&self, text: String) {
        self.ivars().dirty.set(true);
        bus::post(bus::Event { owner: bus::Owner::Settings, tag: self.ivars().tag, kind: bus::Kind::Item(text) });
    }

    fn ended(&self) {
        bus::post(bus::Event { owner: bus::Owner::Settings, tag: self.ivars().tag, kind: bus::Kind::Action });
    }
}

define_class!(
    // SAFETY: NSView 는 서브클래싱 제약이 없고, 이 뷰는 Drop 을 구현하지 않는다.
    #[unsafe(super(NSView, objc2_app_kit::NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermSettingsHoleView"]
    pub(crate) struct HoleView;

    impl HoleView {
        /// 비워 둔 자리는 wgpu 가 그린다 — 누르면 키도 winit 뷰가 받게 첫 응답자를 넘기고, 마우스는 응답자 사슬로 winit 뷰까지 흘린다.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if let (Some(window), Some(host)) = (self.window(), self.window().and_then(|window| window.contentView())) {
                window.makeFirstResponder(Some(&host));
            }
            unsafe { msg_send![super(self), mouseDown: event] }
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }
    }
);

impl HoleView {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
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
        Control::Popup(choices) | Control::Segmented(choices) | Control::Toggles(choices) | Control::Stepper(choices) => Some(choices),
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
            labels: Vec::new(),
            targets: Vec::new(),
            generation: 0,
            row: String::new(),
            tiles: Vec::new(),
            images: HashMap::new(),
            canvases: Vec::new(),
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
        self.labels.clear();
        self.controls.clear();
        self.targets.clear();
        self.tiles.clear();
        self.canvases.clear();
        self.scroll.setDocumentView(None);
    }

    /// wgpu 가 그릴 자리 — (id, 자리, 보이는 칸) 을 `host` 좌표(포인트, 왼쪽 위)로. 폼이 내려가 가려진 부분은 보이는 칸이 자른다.
    pub(crate) fn canvases(&self, host: &NSView) -> Vec<(&'static str, NSRect, NSRect)> {
        let clip = self.scroll.contentView();
        let visible = clip.convertRect_toView(clip.bounds(), Some(host));
        self.canvases.iter().map(|(id, view)| (*id, view.convertRect_toView(view.bounds(), Some(host)), visible)).collect()
    }

    /// 그 입력의 글 칸 — 「직접 지정」을 고른 뒤 초점을 옮길 자리.
    pub(crate) fn field(&self, field: SettingsInput) -> Option<Retained<NSView>> {
        self.bindings.iter().find_map(|binding| match binding {
            Binding::Text(typed, id, _) if *id == field => Some(typed.view()),
            _ => None,
        })
    }

    /// 글 칸의 글이 바뀌었다 — 마무리 없이 버퍼에만 올린다.
    pub(crate) fn text(&self, tag: u64, value: String) -> Option<Edit> {
        match self.binding(tag)?.0 {
            Binding::Text(_, field, _) => Some(Edit::Text { field: *field, value: Some(value), commit: false }),
            _ => None,
        }
    }

    fn binding(&self, tag: u64) -> Option<(&Binding, usize)> {
        if tag >> SLOT_BITS != self.generation {
            return None;
        }
        let slot = (tag & ((1 << PART_BITS) - 1)) as usize;
        let part = ((tag >> PART_BITS) & 0xff) as usize;
        Some((self.bindings.get(slot.checked_sub(1)?)?, part))
    }

    /// `tag` 부품을 사람이 만졌다 — 지금 그 부품이 가리키는 값으로 할 일을 돌려준다.
    pub(crate) fn edit(&self, tag: u64) -> Option<Edit> {
        let (binding, part) = self.binding(tag)?;
        Some(match binding {
            Binding::Switch(control, on, toggle) => {
                let now = control.state() == NSControlStateValueOn;
                if now == *on {
                    return None;
                }
                press(toggle)
            }
            Binding::Popup(control, actions) => press(actions.get(usize::try_from(control.indexOfSelectedItem()).ok()?)?),
            Binding::Segmented(control, actions) => press(actions.get(usize::try_from(control.selectedSegment()).ok()?)?),
            Binding::Toggles(control, on, actions) => {
                let changed = (0..on.len()).find(|&index| control.isSelectedForSegment(index as isize) != on[index])?;
                press(&actions[changed])
            }
            Binding::Stepper(control, _, actions) => press(actions.get(usize::try_from(control.integerValue()).ok()?)?),
            Binding::Slider(control, _, ramp) => press(&(ramp.0)(control.doubleValue().round() as u32)),
            Binding::Text(typed, field, watch) => {
                let value = watch.ivars().dirty.replace(false).then(|| typed.value());
                Edit::Text { field: *field, value, commit: true }
            }
            Binding::Button(_, target) => Edit::Press(target.clone()),
            Binding::Menu(control, targets) => {
                // 끌어내림 목록의 0번은 단추 글이다.
                let index = usize::try_from(control.indexOfSelectedItem()).ok()?.checked_sub(1)?;
                Edit::Press(targets.get(index)?.clone())
            }
            Binding::Color(well, paint) => press(&(paint.0)(srgb(&well.color())?)),
            Binding::Meters(_) | Binding::Picture(_) => return None,
            Binding::Notice(view) => press(&view.built.buttons.get(part.checked_sub(1)?)?.1),
        })
    }

    fn rebuild(&mut self) {
        let mtm = MainThreadMarker::from(&*self.scroll);
        // 다시 세울 때만 보던 자리를 지킨다. 처음엔 시스템이 제목줄 아래로 띄운 자리(음수 원점)를 그대로 둔다.
        let origin = self.scroll.documentView().map(|_| self.scroll.contentView().bounds().origin);
        self.bindings.clear();
        self.labels.clear();
        self.controls.clear();
        self.targets.clear();
        self.canvases.clear();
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
                // 행이 없어도 아래 글은 선다(로그인 전 「폰」 안내) — 판만 없다.
                if let Some((footer, error)) = &group.footer {
                    let note = label(mtm, footer, 11.0, false, true);
                    if *error {
                        note.setTextColor(Some(&NSColor::systemRedColor()));
                    }
                    column.add(&note, gap, true);
                    gap = 20.0;
                }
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
            if let Some((footer, error)) = &group.footer {
                let note = label(mtm, footer, 11.0, false, true);
                if *error {
                    note.setTextColor(Some(&NSColor::systemRedColor()));
                }
                column.add(&note, 6.0, true);
            }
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
        self.labels.push(self.row.clone());
        self.bindings.len()
    }

    fn tag(&self, slot: usize) -> u64 {
        (self.generation << SLOT_BITS) | slot as u64
    }

    /// 부품을 bus 로 잇고 행 이름과 함께 적어 둔다 — 리그가 이름으로 부품을 찾아 누른다.
    fn wire(&mut self, control: &NSControl, slot: usize) {
        let target = bus::target(bus::Owner::Settings, self.tag(slot));
        // SAFETY: AppKit 은 타깃을 약하게 쥔다 — 폼이 부품과 함께 쥔다.
        unsafe {
            control.setTarget(Some(&target));
            control.setAction(Some(bus::action()));
        }
        self.targets.push(target);
        self.controls.push((self.row.clone(), slot - 1, control.retain()));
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
        if verb == "type" {
            // 사람이 친 것처럼 — 글이 바뀌었다고 알리고, 칸을 떠난다.
            let Some((typed, watch)) = self.bindings.iter().zip(&self.labels).find_map(|(binding, name)| match binding {
                Binding::Text(typed, _, watch) if name == row => Some((typed, watch)),
                _ => None,
            }) else {
                return false;
            };
            typed.set(value);
            watch.changed(value.to_owned());
            watch.ended();
            return true;
        }
        let Some(index) = self.controls.iter().position(|(name, _, _)| name == row) else {
            return false;
        };
        let control = &self.controls[index].2;
        match verb {
            "press" => unsafe { control.performClick(None) },
            // 사람이 누른 것처럼 다음 실행 루프에서 연다 — winit 처리기 안에서 부르면 메뉴 추적이 그 처리기를 붙잡는다.
            "open" => unsafe {
                let _: () = msg_send![&**control, performSelector: objc2::sel!(performClick:), withObject: std::ptr::null::<AnyObject>(), afterDelay: 0.0f64];
            },
            "close" => match &self.bindings[self.controls[index].1] {
                Binding::Popup(popup, _) => popup.menu().map(|menu| menu.cancelTracking()).unwrap_or(()),
                _ => return false,
            },
            "pick" => {
                let rows = self.page.groups.iter().flat_map(|group| &group.rows);
                let names: Vec<String> = match rows.filter(|line| line.label == row).find_map(|line| line.control.as_ref()) {
                    Some(Control::Menu { items, .. }) => items.iter().map(|item| item.title.clone()).collect(),
                    Some(other) => choices_of(other).map(|choices| choices.iter().map(|choice| choice.label.clone()).collect()).unwrap_or_default(),
                    None => Vec::new(),
                };
                let Some(choice) = names.iter().position(|name| name == value) else { return false };
                match &self.bindings[self.controls[index].1] {
                    Binding::Popup(popup, _) => popup.selectItemAtIndex(choice as isize),
                    Binding::Menu(popup, _) => popup.selectItemAtIndex(choice as isize + 1),
                    Binding::Segmented(segmented, _) => segmented.setSelectedSegment(choice as isize),
                    Binding::Toggles(segmented, _, _) => {
                        segmented.setSelected_forSegment(!segmented.isSelectedForSegment(choice as isize), choice as isize)
                    }
                    Binding::Stepper(stepper, _, _) => stepper.setIntegerValue(choice as isize),
                    _ => return false,
                }
                unsafe { control.sendAction_to(control.action(), control.target().as_deref()) };
            }
            "slide" => {
                control.setDoubleValue(value.parse().unwrap_or(0.0));
                unsafe { control.sendAction_to(control.action(), control.target().as_deref()) };
            }
            "color" => {
                let Some(Binding::Color(well, _)) = self.bindings.get(self.controls[index].1) else { return false };
                let Some(rgb) = crate::theme::parse_hex(value) else { return false };
                well.setColor(&NSColor::colorWithSRGBRed_green_blue_alpha(f64::from(rgb[0]) / 255.0, f64::from(rgb[1]) / 255.0, f64::from(rgb[2]) / 255.0, 1.0));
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
        let line = NSView::new(mtm);
        line.setTranslatesAutoresizingMaskIntoConstraints(false);
        line.heightAnchor().constraintGreaterThanOrEqualToConstant(40.0).setActive(true);
        let named = !row.label.is_empty() || !row.hint.is_empty();
        let icon = row.icon.as_ref().map(|icon| self.row_icon(mtm, icon));
        if let Some(icon) = &icon {
            line.addSubview(icon);
            icon.leadingAnchor().constraintEqualToAnchor_constant(&line.leadingAnchor(), 12.0).setActive(true);
        }
        // 이름·설명은 왼쪽, 부품은 오른쪽에 붙인다. 쌓기 뷰에 맡기면 남는 폭이 이름 앞으로 가서 글이 오른쪽에 몰렸다.
        let words = named.then(|| {
            let words = NSView::new(mtm);
            let mut lines = Column::new(&words, 0.0);
            lines.add(&label(mtm, &row.label, 13.0, false, false), 0.0, false);
            if !row.hint.is_empty() {
                let hint = label(mtm, &row.hint, 11.0, false, true);
                if row.warn {
                    hint.setTextColor(Some(&NSColor::systemRedColor()));
                }
                hint.setContentCompressionResistancePriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
                hint.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
                lines.add(&hint, 2.0, true);
            }
            lines.close(0.0);
            words.setTranslatesAutoresizingMaskIntoConstraints(false);
            line.addSubview(&words);
            match &icon {
                Some(icon) => words.leadingAnchor().constraintEqualToAnchor_constant(&icon.trailingAnchor(), 10.0),
                None => words.leadingAnchor().constraintEqualToAnchor_constant(&line.leadingAnchor(), 12.0),
            }
            .setActive(true);
            words.topAnchor().constraintGreaterThanOrEqualToAnchor_constant(&line.topAnchor(), 9.0).setActive(true);
            words
        });
        let control = row.control.as_ref().map(|control| (control.wide(), self.control_view(mtm, control)));
        match (words, control) {
            // 전폭 부품은 이름 아래에 선다.
            (words, Some((true, view))) => {
                view.setTranslatesAutoresizingMaskIntoConstraints(false);
                line.addSubview(&view);
                view.leadingAnchor().constraintEqualToAnchor_constant(&line.leadingAnchor(), 12.0).setActive(true);
                line.trailingAnchor().constraintEqualToAnchor_constant(&view.trailingAnchor(), 12.0).setActive(true);
                match &words {
                    Some(words) => {
                        line.trailingAnchor().constraintGreaterThanOrEqualToAnchor_constant(&words.trailingAnchor(), 12.0).setActive(true);
                        view.topAnchor().constraintEqualToAnchor_constant(&words.bottomAnchor(), 8.0)
                    }
                    None => view.topAnchor().constraintEqualToAnchor_constant(&line.topAnchor(), 10.0),
                }
                .setActive(true);
                line.bottomAnchor().constraintEqualToAnchor_constant(&view.bottomAnchor(), 10.0).setActive(true);
                if let Some(icon) = &icon {
                    icon.topAnchor().constraintEqualToAnchor_constant(&line.topAnchor(), 10.0).setActive(true);
                }
            }
            (words, control) => {
                if let Some(icon) = &icon {
                    icon.centerYAnchor().constraintEqualToAnchor(&line.centerYAnchor()).setActive(true);
                }
                if let Some(words) = &words {
                    words.centerYAnchor().constraintEqualToAnchor(&line.centerYAnchor()).setActive(true);
                    line.bottomAnchor().constraintGreaterThanOrEqualToAnchor_constant(&words.bottomAnchor(), 9.0).setActive(true);
                }
                let trailing = match control {
                    Some((_, view)) => {
                        view.setTranslatesAutoresizingMaskIntoConstraints(false);
                        view.setContentCompressionResistancePriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
                        line.addSubview(&view);
                        if words.is_none() && icon.is_none() {
                            // 이름 없는 단추 줄은 왼쪽부터 선다(로그인 방법·약관 단추).
                            view.leadingAnchor().constraintEqualToAnchor_constant(&line.leadingAnchor(), 12.0).setActive(true);
                            line.trailingAnchor().constraintGreaterThanOrEqualToAnchor_constant(&view.trailingAnchor(), 12.0).setActive(true);
                        } else {
                            line.trailingAnchor().constraintEqualToAnchor_constant(&view.trailingAnchor(), 12.0).setActive(true);
                        }
                        view.centerYAnchor().constraintEqualToAnchor(&line.centerYAnchor()).setActive(true);
                        view.topAnchor().constraintGreaterThanOrEqualToAnchor_constant(&line.topAnchor(), 6.0).setActive(true);
                        line.bottomAnchor().constraintGreaterThanOrEqualToAnchor_constant(&view.bottomAnchor(), 6.0).setActive(true);
                        view.leadingAnchor()
                    }
                    None => line.trailingAnchor(),
                };
                if let Some(words) = &words {
                    trailing.constraintGreaterThanOrEqualToAnchor_constant(&words.trailingAnchor(), 16.0).setActive(true);
                    // 설명은 부품 앞까지 다 써서 접는다 — 이 끌림이 없으면 설명이 제 최소 폭으로 접혀 한 줄에 몇 글자만 섰다.
                    let reach = trailing.constraintEqualToAnchor_constant(&words.trailingAnchor(), 16.0);
                    // 부품이 제 폭을 지키는 힘(250)보다 약하게 — 더 세면 단추가 설명 쪽으로 늘어났다.
                    reach.setPriority(240.0);
                    reach.setActive(true);
                }
            }
        }
        line
    }

    fn row_icon(&mut self, mtm: MainThreadMarker, icon: &RowArt) -> Retained<NSImageView> {
        let image = self.image(&icon.art);
        if let Some(image) = &image {
            image.setTemplate(icon.template);
        }
        let view = image.map(|image| NSImageView::imageViewWithImage(&image, mtm)).unwrap_or_else(|| NSImageView::new(mtm));
        view.setImageScaling(objc2_app_kit::NSImageScaling::ScaleProportionallyUpOrDown);
        if icon.template {
            view.setContentTintColor(Some(&NSColor::labelColor()));
        }
        if icon.round {
            view.setWantsLayer(true);
            if let Some(layer) = view.layer() {
                let _: () = unsafe { msg_send![&*layer, setCornerRadius: icon.size / 2.0] };
                let _: () = unsafe { msg_send![&*layer, setMasksToBounds: true] };
            }
        }
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        view.widthAnchor().constraintEqualToConstant(icon.size).setActive(true);
        view.heightAnchor().constraintEqualToConstant(icon.size).setActive(true);
        view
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
            Control::Toggles(choices) => {
                let labels: Vec<_> = choices.iter().map(|c| text(&c.label)).collect();
                let segmented = unsafe {
                    NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
                        &NSArray::from_retained_slice(&labels),
                        NSSegmentSwitchTracking::SelectAny,
                        None,
                        None,
                        mtm,
                    )
                };
                for (index, choice) in choices.iter().enumerate() {
                    segmented.setSelected_forSegment(choice.on, index as isize);
                }
                let on = choices.iter().map(|c| c.on).collect();
                let tag = self.bind(Binding::Toggles(segmented.clone(), on, choices.iter().map(|c| c.action.clone()).collect()));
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
            Control::Field { field, value, placeholder } | Control::Secret { field, value, placeholder } => {
                let input: Retained<NSTextField> = if matches!(control, Control::Secret { .. }) {
                    let secret = NSSecureTextField::new(mtm);
                    secret.setStringValue(&NSString::from_str(value));
                    Retained::into_super(secret)
                } else {
                    NSTextField::textFieldWithString(&NSString::from_str(value), mtm)
                };
                if !placeholder.is_empty() {
                    input.setPlaceholderString(Some(&text(placeholder)));
                }
                if let Some(cell) = input.cell() {
                    cell.setScrollable(true);
                }
                input.widthAnchor().constraintGreaterThanOrEqualToConstant(240.0).setActive(true);
                let slot = self.bindings.len() + 1;
                let watch = TextWatch::new(mtm, self.tag(slot));
                unsafe { input.setDelegate(Some(ProtocolObject::from_ref(&*watch))) };
                self.bind(Binding::Text(Typed::Line(input.clone()), *field, watch));
                self.controls.push((self.row.clone(), slot - 1, Retained::into_super(input.clone())));
                Retained::into_super(Retained::into_super(input))
            }
            Control::Area { field, value, lines } => {
                let scroll = NSTextView::scrollableTextView(mtm);
                let Some(area) = scroll.documentView().and_then(|view| view.downcast::<NSTextView>().ok()) else {
                    return Retained::into_super(scroll);
                };
                area.setString(&NSString::from_str(value));
                area.setFont(Some(&NSFont::systemFontOfSize(13.0)));
                area.setRichText(false);
                area.setAllowsUndo(true);
                scroll.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
                scroll.heightAnchor().constraintEqualToConstant(f64::from((*lines).max(1)) * 18.0 + 10.0).setActive(true);
                let slot = self.bindings.len() + 1;
                let watch = TextWatch::new(mtm, self.tag(slot));
                area.setDelegate(Some(ProtocolObject::from_ref(&*watch)));
                self.bind(Binding::Text(Typed::Area(area), *field, watch));
                Retained::into_super(scroll)
            }
            Control::Buttons(buttons) => {
                let line = stack(mtm, false, 8.0);
                line.setAlignment(NSLayoutAttribute::CenterY);
                for button in buttons {
                    let view = self.button_view(mtm, button);
                    line.addArrangedSubview(&view);
                }
                Retained::into_super(line)
            }
            Control::Menu { title, items } => {
                let popup = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, true);
                popup.addItemWithTitle(&text(title));
                if let Some(menu) = popup.menu() {
                    menu.setAutoenablesItems(false);
                }
                for item in items {
                    popup.addItemWithTitle(&text(&item.title));
                    if let Some(entry) = popup.lastItem() {
                        entry.setEnabled(item.enabled);
                    }
                }
                let tag = self.bind(Binding::Menu(popup.clone(), items.iter().map(|item| item.press.clone()).collect()));
                self.wire(&popup, tag);
                Retained::into_super(Retained::into_super(Retained::into_super(popup)))
            }
            Control::Color { rgb, set, reset } => {
                let well = NSColorWell::new(mtm);
                well.setColor(&color(*rgb));
                well.widthAnchor().constraintEqualToConstant(44.0).setActive(true);
                well.heightAnchor().constraintEqualToConstant(24.0).setActive(true);
                let tag = self.bind(Binding::Color(well.clone(), *set));
                self.wire(&well, tag);
                let pair = stack(mtm, false, 8.0);
                pair.setAlignment(NSLayoutAttribute::CenterY);
                pair.addArrangedSubview(&well);
                if let Some(reset) = reset {
                    let view = self.button_view(mtm, reset);
                    pair.addArrangedSubview(&view);
                }
                Retained::into_super(pair)
            }
            Control::Meters(meters) => {
                let holder = NSView::new(mtm);
                let mut column = Column::new(&holder, 0.0);
                let mut parts = Vec::new();
                for (index, meter) in meters.iter().enumerate() {
                    let (head, name, detail) = meter_head(mtm, meter);
                    column.add(&head, if index == 0 { 0.0 } else { 8.0 }, true);
                    let bar = NSProgressIndicator::new(mtm);
                    bar.setStyle(NSProgressIndicatorStyle::Bar);
                    bar.setIndeterminate(false);
                    bar.setMinValue(0.0);
                    bar.setMaxValue(1.0);
                    bar.setControlSize(NSControlSize::Small);
                    paint_meter(&bar, &name, &detail, meter);
                    column.add(&bar, 3.0, true);
                    parts.push((bar, name, detail));
                }
                column.close(0.0);
                self.bind(Binding::Meters(parts));
                holder
            }
            Control::Picture { art, height } => {
                let view = self.image(art).map(|image| NSImageView::imageViewWithImage(&image, mtm)).unwrap_or_else(|| NSImageView::new(mtm));
                view.setImageScaling(objc2_app_kit::NSImageScaling::ScaleProportionallyUpOrDown);
                view.heightAnchor().constraintEqualToConstant(*height).setActive(true);
                self.bind(Binding::Picture(view.clone()));
                Retained::into_super(Retained::into_super(view))
            }
            Control::Canvas { id, height } => {
                let hole = HoleView::new(mtm);
                hole.heightAnchor().constraintEqualToConstant(*height).setActive(true);
                CANVAS_ON.store(true, std::sync::atomic::Ordering::Relaxed);
                let view: Retained<NSView> = Retained::into_super(hole);
                self.canvases.push((id, view.clone()));
                view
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
        self.images.insert(art.key.clone(), image.clone());
        Some(image)
    }

    fn button_view(&mut self, mtm: MainThreadMarker, button: &Button) -> Retained<NSButton> {
        let image = button.symbol.and_then(|name| NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), Some(&text(&button.title))));
        let view = match image {
            Some(image) => {
                let view = unsafe { NSButton::buttonWithImage_target_action(&image, None, None, mtm) };
                view.setToolTip(Some(&text(&button.title)));
                view
            }
            None => unsafe { NSButton::buttonWithTitle_target_action(&text(&button.title), None, None, mtm) },
        };
        style_button(&view, button);
        let tag = self.bind(Binding::Button(view.clone(), button.press.clone()));
        // 리그는 단추 이름으로 누른다(`press:<단추 이름>`).
        let row = std::mem::replace(&mut self.row, button.title.clone());
        self.wire(&view, tag);
        self.row = row;
        view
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
            image.setSize(NSSize::new(54.0, 54.0));
            let button = unsafe {
                NSButton::buttonWithTitle_image_target_action(&text(&choice.label), &image, None, None, mtm)
            };
            button.setImagePosition(NSCellImagePosition::ImageAbove);
            button.setBordered(false);
            button.setFont(Some(&NSFont::systemFontOfSize(11.0)));
            let row = std::mem::replace(&mut self.row, choice.label.clone());
            let tag = self.bind(Binding::Button(button.clone(), Target::Setting(choice.action.clone())));
            self.wire(&button, tag);
            self.row = row;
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
        self.bind(Binding::Notice(view));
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
        let pictures: Vec<Option<Retained<NSImage>>> = controls
            .iter()
            .filter_map(|control| match control {
                Control::Picture { art, .. } => Some(self.image(art)),
                _ => None,
            })
            .collect();
        let mut pictures = pictures.into_iter();
        let mut bindings = self.bindings.iter_mut();
        let mut tiles = self.tiles.iter();
        let next_button = |bindings: &mut std::slice::IterMut<'_, Binding>, button: &Button| {
            if let Some(Binding::Button(view, press)) = bindings.next() {
                style_button(view, button);
                *press = button.press.clone();
            }
        };
        for control in &controls {
            match control {
                Control::Canvas { .. } => continue,
                Control::Buttons(buttons) => {
                    for button in buttons {
                        next_button(&mut bindings, button);
                    }
                    continue;
                }
                Control::Tiles(choices) => {
                    for (choice, _) in choices {
                        if let Some(Binding::Button(_, press)) = bindings.next() {
                            *press = Target::Setting(choice.action.clone());
                        }
                        if let Some(frame) = tiles.next() {
                            paint_tile(frame, choice.on);
                        }
                    }
                    continue;
                }
                _ => {}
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
                (Control::Toggles(choices), Binding::Toggles(segmented, on, actions)) => {
                    for (index, choice) in choices.iter().enumerate() {
                        segmented.setSelected_forSegment(choice.on, index as isize);
                    }
                    *on = choices.iter().map(|c| c.on).collect();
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
                (Control::Field { value, .. } | Control::Secret { value, .. } | Control::Area { value, .. }, Binding::Text(typed, _, watch)) => {
                    // 쓰는 중인 칸과 사람이 고친 칸은 건드리지 않는다 — 가림 글로 덮으면 친 비밀번호가 사라진다.
                    if !typed.editing() && !watch.ivars().dirty.get() && typed.value() != *value {
                        typed.set(value);
                    }
                }
                (Control::Menu { items, .. }, Binding::Menu(popup, targets)) => {
                    for (index, item) in items.iter().enumerate() {
                        if let Some(entry) = popup.itemAtIndex(index as isize + 1) {
                            entry.setEnabled(item.enabled);
                        }
                    }
                    *targets = items.iter().map(|item| item.press.clone()).collect();
                }
                (Control::Color { rgb, set, reset }, Binding::Color(well, paint)) => {
                    if srgb(&well.color()) != Some(*rgb) {
                        well.setColor(&color(*rgb));
                    }
                    *paint = *set;
                    if let Some(reset) = reset {
                        next_button(&mut bindings, reset);
                    }
                }
                (Control::Meters(meters), Binding::Meters(parts)) => {
                    for (meter, (bar, name, detail)) in meters.iter().zip(parts.iter()) {
                        paint_meter(bar, name, detail, meter);
                    }
                }
                (Control::Picture { .. }, Binding::Picture(view)) => {
                    if let Some(image) = pictures.next().flatten() {
                        view.setImage(Some(&image));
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

/// 비워 둔 자리가 한 번이라도 섰나 — 폼이 내려갈 때 wgpu 를 다시 그리게 할지 정한다(`Shell` 의 스크롤 알림).
pub(crate) static CANVAS_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn color([r, g, b]: [u8; 3]) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0, 1.0)
}

fn srgb(value: &NSColor) -> Option<[u8; 3]> {
    let value = value.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    let byte = |c: f64| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    Some([byte(value.redComponent()), byte(value.greenComponent()), byte(value.blueComponent())])
}

fn meter_head(mtm: MainThreadMarker, meter: &Meter) -> (Retained<NSView>, Retained<NSTextField>, Retained<NSTextField>) {
    let head = NSView::new(mtm);
    let name = label(mtm, &meter.label, 12.0, false, false);
    let detail = label(mtm, &meter.detail, 11.0, false, false);
    detail.setTextColor(Some(&NSColor::secondaryLabelColor()));
    detail.setAlignment(objc2_app_kit::NSTextAlignment::Right);
    for part in [&name, &detail] {
        part.setTranslatesAutoresizingMaskIntoConstraints(false);
        head.addSubview(part);
        part.topAnchor().constraintEqualToAnchor(&head.topAnchor()).setActive(true);
        head.bottomAnchor().constraintGreaterThanOrEqualToAnchor(&part.bottomAnchor()).setActive(true);
    }
    name.leadingAnchor().constraintEqualToAnchor(&head.leadingAnchor()).setActive(true);
    head.trailingAnchor().constraintEqualToAnchor(&detail.trailingAnchor()).setActive(true);
    detail.leadingAnchor().constraintGreaterThanOrEqualToAnchor_constant(&name.trailingAnchor(), 12.0).setActive(true);
    (head, name, detail)
}

fn paint_meter(bar: &NSProgressIndicator, name: &NSTextField, detail: &NSTextField, meter: &Meter) {
    bar.setDoubleValue(f64::from(meter.pct.clamp(0.0, 1.0)));
    // 오래된 값은 흐리게 — 지금 사정이 아님을 숫자보다 먼저 보인다.
    bar.setAlphaValue(if meter.stale { 0.45 } else { 1.0 });
    name.setStringValue(&text(&meter.label));
    detail.setStringValue(&text(&meter.detail));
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
    fn names(choices: &[Choice]) -> String {
        choices.iter().map(|c| c.label.as_str()).collect::<Vec<_>>().join("\u{1f}")
    }
    fn buttons(buttons: &[Button]) -> String {
        buttons.iter().map(|b| format!("{}{:?}", b.title, b.symbol)).collect::<Vec<_>>().join("\u{1f}")
    }
    fn kind(control: Option<&Control>) -> String {
        match control {
            None => String::new(),
            Some(Control::Switch { .. }) => "switch".into(),
            Some(Control::Popup(c)) => format!("popup{}", names(c)),
            Some(Control::Segmented(c)) => format!("segmented{}", names(c)),
            Some(Control::Toggles(c)) => format!("toggles{}", names(c)),
            Some(Control::Stepper(c)) => format!("stepper{}", names(c)),
            Some(Control::Slider { min, max, .. }) => format!("slider{min}-{max}"),
            Some(Control::Field { field, .. }) => format!("field{field:?}"),
            Some(Control::Secret { field, .. }) => format!("secret{field:?}"),
            Some(Control::Area { field, lines, .. }) => format!("area{field:?}{lines}"),
            Some(Control::Buttons(b)) => format!("buttons{}", buttons(b)),
            Some(Control::Menu { title, items }) => format!("menu{title}{}", buttons(items)),
            Some(Control::Color { reset, .. }) => format!("color{}", reset.as_ref().map(|b| b.title.as_str()).unwrap_or_default()),
            Some(Control::Meters(m)) => format!("meters{}", m.len()),
            Some(Control::Picture { height, .. }) => format!("picture{height}"),
            Some(Control::Canvas { id, height }) => format!("canvas{id}{height}"),
            Some(Control::Tiles(t)) => t.iter().map(|(c, a)| format!("{}{}", c.label, a.key)).collect(),
            // 알림 카드는 안쪽을 제자리에서 다시 세운다(`refresh_notices`) — 폼 전체를 다시 세우지 않는다.
            Some(Control::Notice(_)) => "notice".into(),
        }
    }
    a.note == b.note
        && a.groups.len() == b.groups.len()
        && a.groups.iter().zip(&b.groups).all(|(a, b)| {
            a.title == b.title
                && a.footer == b.footer
                && a.rows.len() == b.rows.len()
                && a.rows.iter().zip(&b.rows).all(|(a, b)| {
                    a.label == b.label
                        && a.hint == b.hint
                        && a.warn == b.warn
                        && a.icon == b.icon
                        && kind(a.control.as_ref()) == kind(b.control.as_ref())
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
