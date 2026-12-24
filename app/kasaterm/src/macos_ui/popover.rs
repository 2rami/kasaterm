//! 맥의 떠 있는 판 — 칸·단추 자리에 붙는 NSPopover 와 그 안의 AppKit 내용.
//!
//! 화면마다 지금 상태에서 `Content` 한 벌을 만들고, `Shown::sync` 가 바뀐 것만 다시 짓는다. 누른 것은
//! `bus` 로 `tag` 만 돌아온다 — 무엇을 할지는 그 화면의 상태 모델이 정한다. 그리는 크기·색은 시스템을 따른다
//! (docs/design.md B 「팝오버·확인」).

use std::cell::Cell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject, NSObjectProtocol};
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSResponder, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::bus;
use crate::confirm_card::Fill;

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub(crate) enum Tone {
    Primary,
    #[default]
    Secondary,
    Danger,
    Success,
    Warning,
}

/// 줄 앞 표. 앱 아이콘은 그림 그대로 두 배로 구워 시스템이 줄이고, 색이 없으면 글자색을 따른다(template).
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(crate) enum Mark {
    Symbol(&'static str),
    Icon { name: &'static str, tint: Option<[u8; 4]> },
    Face(String),
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub(crate) enum Role {
    #[default]
    Normal,
    /// Return 이 누른다 — 시스템 강조색으로 칠해진다.
    Default,
    /// Esc 가 누른다.
    Cancel,
    /// Return·Esc 둘 다 이 단추다(닫기 확인의 처음 기본 단추 「취소」).
    DefaultCancel,
    Destructive,
}

#[derive(Clone, Debug, Default, Hash, PartialEq, Eq)]
pub(crate) struct Button {
    pub(crate) label: String,
    pub(crate) tag: u64,
    pub(crate) role: Role,
    pub(crate) enabled: bool,
    /// Return 이 누를 단추에 강조색 테. 판은 키 창을 가져가지 않아 시스템이 기본 단추를 회색으로 그린다.
    pub(crate) focus: bool,
    /// 글 대신 세울 SF Symbol. 이름은 툴팁과 VoiceOver 로 남는다.
    pub(crate) symbol: Option<&'static str>,
    pub(crate) fill: Option<Fill>,
}

impl Button {
    pub(crate) fn new(label: impl Into<String>, tag: u64) -> Self {
        Self { label: label.into(), tag, role: Role::Normal, enabled: true, focus: false, symbol: None, fill: None }
    }
}

/// 누를 수 있는 줄. 마우스를 올리면 시스템 채움이 깔리고, 누르면 `tag` 가 온다(`tag` 가 없으면 읽기만 하는 줄).
#[derive(Clone, Debug, Default, Hash, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) mark: Option<Mark>,
    pub(crate) name: String,
    /// 이름 옆 흐린 글. `below` 면 이름 아래 둘째 줄이다.
    pub(crate) detail: String,
    pub(crate) detail_tone: Tone,
    pub(crate) below: bool,
    /// 오른쪽 끝 글(사용량·포트 등).
    pub(crate) trailing: Option<(String, Tone)>,
    pub(crate) tag: Option<u64>,
    /// 끝의 「›」 — 닫지 않고 그쪽으로 간다.
    pub(crate) go: bool,
    /// 지금 것 — 이름을 굵게, 앞에 체크.
    pub(crate) current: bool,
    /// 오른쪽 끝 단추들(다시 로그인, 멈춤·삭제 등) — 왼쪽부터.
    pub(crate) buttons: Vec<Button>,
    /// 이름(과 둘째 줄) 아래 작은(11) 글 줄들 — 쪽지 본문, 펼친 클립, 막힌 까닭 등.
    pub(crate) lines: Vec<Line>,
    /// 앞의 체크 상자 — 줄을 눌러도, 상자를 눌러도 같은 tag 가 온다.
    pub(crate) check: Option<Check>,
}

#[derive(Clone, Debug, Default, Hash, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) text: String,
    pub(crate) tone: Tone,
    /// 넘으면 끝을 「…」로 접는다. 0 은 제한 없음.
    pub(crate) max_lines: u8,
}

/// 그림 한 장(터널 QR 등). 같은지 가리는 것은 `key` 뿐이다 — 맞출 때마다 픽셀을 해시하지 않게.
#[derive(Clone, Debug)]
pub(crate) struct Picture {
    pub(crate) key: String,
    pub(crate) rgba: std::sync::Arc<[u8]>,
    pub(crate) w: u32,
    pub(crate) h: u32,
}

impl Hash for Picture {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key.hash(state);
    }
}

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl Eq for Picture {}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) enum Check {
    Off,
    On,
    Mixed,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(crate) enum Item {
    Title(String),
    Text { text: String, tone: Tone, small: bool },
    Row(Row),
    Buttons(Vec<Button>),
    /// 하나를 고르는 칸(제공자 탭 등) — 고르면 그 칸의 tag 가 온다.
    Segments { labels: Vec<String>, tags: Vec<u64>, selected: usize },
    /// 켜고 끄기 — 이름 + 오른쪽 NSSwitch.
    Switch { label: String, on: bool, tag: u64 },
    Separator,
    Progress(Option<u32>),
    /// 한 줄 입력칸 — 글은 AppKit 이 들고(한글 조합도 시스템 IME), 누를 때 `Built::field_text` 로 읽는다.
    Field { placeholder: String, text: String },
    /// 가운데 놓는 그림 — 한 변 `side` pt. `tag` 가 있으면 누를 수 있다.
    Image { picture: Picture, side: u32, tag: Option<u64> },
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(crate) struct Content {
    pub(crate) items: Vec<Item>,
    /// 판 폭 하한·상한(pt). 글이 길면 상한까지 넓히고 넘으면 줄을 바꾼다.
    pub(crate) min_w: u32,
    pub(crate) max_w: u32,
    /// 줄이 많으면 이 높이에서 줄 묶음만 굴린다(pt).
    pub(crate) max_h: u32,
    /// 바깥을 눌러 닫히는가. 닫는 중처럼 결정을 기다리는 판은 거짓이다.
    pub(crate) transient: bool,
}

impl Content {
    pub(crate) fn signature(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.hash(&mut hasher);
        hasher.finish()
    }
}

/// 판 안 여백과 줄 사이 — 시스템 팝오버의 기본 결(제목 13 굵게, 본문 13, 보조 11).
const INSET: f64 = 14.0;
const SPACING: f64 = 8.0;
const ROW_SPACING: f64 = 0.0;
const ROW_PAD: f64 = 6.0;
/// 덮는 스크롤 막대 폭 — 굴러가는 묶음의 줄은 이만큼 좁다.
const SCROLLER: f64 = 12.0;
const ROW_H: f64 = 28.0;
const ROW_H2: f64 = 42.0;
/// 아래 글 줄이 있는 줄의 위아래 여백.
const LINES_PAD: f64 = 6.0;
const MARK_PT: f64 = 16.0;
const FACE_PT: f64 = 20.0;

fn class(name: &std::ffi::CStr) -> &'static AnyClass {
    AnyClass::get(name).unwrap_or_else(|| panic!("AppKit class {name:?}"))
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

/// 떠 있는 판 하나. 놓으면(`close`) 시스템 사라짐 움직임으로 걷힌다.
pub(crate) struct Shown {
    popover: Retained<AnyObject>,
    /// 뿌리 뷰는 판이 열려 있는 동안 그대로 두고 안쪽 내용만 갈아 끼운다 — 뿌리를 갈면 NSPopover 가 크기를 잃었다.
    root: Retained<AnyObject>,
    built: Built,
    delegate: Retained<bus::UiTarget>,
    signature: u64,
    anchor: (i32, i32, i32, i32),
    owner: bus::Owner,
}

impl Shown {
    /// `anchor` 는 그 창 뷰의 좌상단 기준 pt. `edge` 쪽에 붙이고 자리가 없으면 시스템이 반대로 뒤집는다.
    /// `id` 는 이 판의 닫힘을 가리는 값 — 사람이 닫으면 `tag == id` 인 `Kind::Closed` 가 온다.
    pub(crate) fn open(
        window: &winit::window::Window,
        owner: bus::Owner,
        id: u64,
        anchor: (f64, f64, f64, f64),
        edge: Edge,
        content: &Content,
    ) -> Option<Self> {
        let (_, view) = super::host::main_view(window)?;
        let delegate = bus::target(owner, id);
        let built = build(content, owner);
        let root = root(built.root.clone(), &delegate);
        let size = fitting(&built.root);
        unsafe {
            let _: () = msg_send![&*root, setTranslatesAutoresizingMaskIntoConstraints: Bool::YES];
            let _: () = msg_send![&*root, setFrameSize: size];
            let popover: Retained<AnyObject> = msg_send![class(c"NSPopover"), new];
            // NSPopoverBehaviorTransient(1) — 바깥을 누르거나 Esc 면 닫힌다. ApplicationDefined(0) 는 앱이 닫을 때까지.
            let _: () = msg_send![&*popover, setBehavior: if content.transient { 1isize } else { 0isize }];
            let _: () = msg_send![&*popover, setAnimates: Bool::YES];
            let _: () = msg_send![&*popover, setAppearance: &*super::look::appearance()];
            let controller: Retained<AnyObject> = msg_send![class(c"NSViewController"), new];
            let _: () = msg_send![&*controller, setView: &*root];
            let _: () = msg_send![&*popover, setContentViewController: &*controller];
            let _: () = msg_send![&*popover, setContentSize: size];
            let _: () = msg_send![&*popover, setDelegate: &*delegate];
            let _: () = msg_send![&*popover, showRelativeToRect: rect_of(anchor), ofView: &*view, preferredEdge: edge.rect_edge()];
            Some(Self { popover, root, built, delegate, signature: content.signature(), anchor: key(anchor), owner })
        }
    }

    /// 내용이나 자리가 바뀌었으면 그 자리에서 다시 짓는다 — 닫았다 열지 않으니 깜빡이지 않는다.
    pub(crate) fn sync(&mut self, anchor: (f64, f64, f64, f64), content: &Content) {
        let signature = content.signature();
        if signature != self.signature {
            let built = build(content, self.owner);
            let size = fitting(&built.root);
            unsafe {
                let _: () = msg_send![&*self.built.root, removeFromSuperview];
                let _: () = msg_send![&*self.root, addSubview: &*built.root];
                pin(&built.root, &self.root, 0.0);
                let _: () = msg_send![&*self.root, setFrameSize: size];
                let _: () = msg_send![&*self.popover, setContentSize: size];
                let _: () = msg_send![&*self.popover, setBehavior: if content.transient { 1isize } else { 0isize }];
            }
            built.keep_scroll(&self.built);
            self.built = built;
            self.signature = signature;
        }
        if key(anchor) != self.anchor {
            self.anchor = key(anchor);
            unsafe {
                let _: () = msg_send![&*self.popover, setPositioningRect: rect_of(anchor)];
            }
        }
    }

    /// 상태가 먼저 닫혔을 때 판을 걷는다. 델리게이트를 떼고 닫아 「닫혔다」가 다시 오지 않게 한다.
    pub(crate) fn close(self) {
        unsafe {
            let none: *const AnyObject = std::ptr::null();
            let _: () = msg_send![&*self.popover, setDelegate: none];
            let _: () = msg_send![&*self.popover, close];
        }
        drop(self.delegate);
    }
}

/// 판이 붙는 쪽. 자리가 없으면 시스템이 반대쪽으로 뒤집는다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edge {
    Below,
    Above,
}

impl Edge {
    /// NSRectEdge — 뒤집힌(flipped) 본창 뷰에서 MaxY(3)는 아래 변, MinY(1)는 위 변이다.
    fn rect_edge(self) -> usize {
        match self {
            Edge::Below => 3,
            Edge::Above => 1,
        }
    }
}

/// 판의 뿌리 뷰 — 판이 키 창일 때 Esc 를 받아 「닫혔다」를 보낸다. NSPopover 는 Esc 로 스스로 닫지 않았다.
pub(crate) fn root(content: Retained<AnyObject>, closer: &Retained<bus::UiTarget>) -> Retained<AnyObject> {
    let mtm = MainThreadMarker::new().expect("popover on the main thread");
    let root = RootView::new(mtm, unsafe { Retained::cast_unchecked(closer.clone()) });
    unsafe {
        let _: () = msg_send![&*root, addSubview: &*content];
        pin(&content, &root, 0.0);
        Retained::cast_unchecked(root)
    }
}

fn key((x, y, w, h): (f64, f64, f64, f64)) -> (i32, i32, i32, i32) {
    (x.round() as i32, y.round() as i32, w.round() as i32, h.round() as i32)
}

fn rect_of((x, y, w, h): (f64, f64, f64, f64)) -> NSRect {
    // 높이 0 인 자리(칸 윗변)도 화살이 그 변을 가리키게 1pt 를 준다.
    super::host::view_rect(x, y, w.max(1.0), h.max(1.0))
}

pub(crate) fn fitting(view: &AnyObject) -> NSSize {
    unsafe {
        let _: () = msg_send![view, layoutSubtreeIfNeeded];
        msg_send![view, fittingSize]
    }
}

/// 지은 내용 — 뿌리 뷰와, 살려 둬야 하는 타깃, 굴러가는 줄 묶음, 입력칸.
pub(crate) struct Built {
    pub(crate) root: Retained<AnyObject>,
    /// 단추·줄의 타깃은 약한 참조라 판이 들고 있어야 한다 — 읽지 않고 쥐고만 있는다.
    _targets: Vec<Retained<AnyObject>>,
    scroll: Option<Retained<AnyObject>>,
    fields: Vec<Retained<AnyObject>>,
}

impl Built {
    /// 다시 지은 내용이 굴러 있던 자리를 잇는다 — 체크 하나 바꿨다고 목록이 맨 위로 튀지 않게.
    pub(crate) fn keep_scroll(&self, old: &Built) {
        let (Some(new), Some(old)) = (self.scroll.as_ref(), old.scroll.as_ref()) else { return };
        unsafe {
            let old_clip: Retained<AnyObject> = msg_send![&**old, contentView];
            let bounds: NSRect = msg_send![&*old_clip, bounds];
            let clip: Retained<AnyObject> = msg_send![&**new, contentView];
            // 새 목록이 짧아졌으면 그 끝까지만 — 문서 밖으로 굴러가 빈 판이 보이지 않게.
            let document: Retained<AnyObject> = msg_send![&**new, documentView];
            let doc: NSRect = msg_send![&*document, frame];
            let visible: NSRect = msg_send![&*clip, bounds];
            let y = bounds.origin.y.clamp(0.0, (doc.size.height - visible.size.height).max(0.0));
            let _: () = msg_send![&*clip, scrollToPoint: NSPoint::new(0.0, y)];
            let _: () = msg_send![&**new, reflectScrolledClipView: &*clip];
        }
    }

    /// 다시 지은 입력칸에 쓰던 글을 잇고, 쓰던 칸이었으면 초점도 돌려준다 — 파일 목록이 새로 읽혀도 글이 날아가지 않게.
    pub(crate) fn keep_fields(&self, old: &Built) {
        for (new, old) in self.fields.iter().zip(&old.fields) {
            unsafe {
                let text: Retained<NSString> = msg_send![&**old, stringValue];
                let _: () = msg_send![&**new, setStringValue: &*text];
                let editor: Option<Retained<AnyObject>> = msg_send![&**old, currentEditor];
                if editor.is_some() {
                    let window: Option<Retained<AnyObject>> = msg_send![&**old, window];
                    if let Some(window) = window {
                        let _: Bool = msg_send![&*window, makeFirstResponder: &**new];
                    }
                }
            }
        }
    }

    /// `index` 번째 입력칸의 지금 글.
    pub(crate) fn field_text(&self, index: usize) -> Option<String> {
        let field = self.fields.get(index)?;
        unsafe {
            let value: Retained<NSString> = msg_send![&**field, stringValue];
            Some(value.to_string())
        }
    }

    /// 첫 입력칸에 초점을 준다(판이 키 창이 된 뒤).
    pub(crate) fn focus_field(&self) {
        let Some(field) = self.fields.first() else { return };
        unsafe {
            let window: Option<Retained<AnyObject>> = msg_send![&**field, window];
            if let Some(window) = window {
                let _: Bool = msg_send![&*window, makeFirstResponder: &**field];
            }
        }
    }
}

/// 내용 뷰 — 세로 NSStackView. 줄이 많아 `max_h` 를 넘으면 줄 묶음만 NSScrollView 에 넣는다.
pub(crate) fn build(content: &Content, owner: bus::Owner) -> Built {
    let mut targets = Vec::new();
    let mut scroll = None;
    let mut fields = Vec::new();
    let targets = &mut targets;
    let root = unsafe {
        let stack = vstack(SPACING);
        let _: () = msg_send![&*stack, setEdgeInsets: Insets { top: INSET, left: INSET - ROW_PAD.min(INSET), bottom: INSET, right: INSET - ROW_PAD.min(INSET) }];
        let width = content_width(content);
        // 줄은 판 안쪽보다 좌우로 ROW_PAD 씩 넓어 마우스 판이 글자 바깥까지 깔린다. 다른 것은 INSET 에 맞춘다.
        let row_w = width - (INSET - ROW_PAD) * 2.0;
        let inner = width - INSET * 2.0;
        // 이어진 줄은 한 묶음이다 — 묶음 밖 것을 다 놓고도 판이 `max_h` 를 넘으면 그 묶음만 굴린다.
        let mut group: Vec<&Row> = Vec::new();
        for item in &content.items {
            if let Item::Row(row) = item {
                group.push(row);
                continue;
            }
            if !group.is_empty() {
                let list = row_group(&std::mem::take(&mut group), row_w, content, owner, targets, &mut scroll);
                add_width(&stack, &list, row_w);
            }
            let view = match item {
                Item::Title(text) => label(text, 13.0, true, Tone::Primary, inner),
                Item::Text { text, tone, small } => label(text, if *small { 11.0 } else { 13.0 }, false, *tone, inner),
                Item::Buttons(buttons) => buttons_view(buttons, owner, targets),
                Item::Segments { labels, tags, selected } => segments(labels, tags, *selected, owner, targets),
                Item::Switch { label: text, on, tag } => switch_row(text, *on, *tag, owner, targets, inner),
                Item::Separator => {
                    let line: Allocated<AnyObject> = msg_send![class(c"NSBox"), alloc];
                    let line: Retained<AnyObject> = msg_send![line, initWithFrame: NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(inner, 1.0))];
                    // NSBoxSeparator
                    let _: () = msg_send![&*line, setBoxType: 2usize];
                    line
                }
                Item::Progress(value) => progress(*value),
                Item::Field { placeholder, text } => {
                    let field = text_field(placeholder, text);
                    fields.push(field.clone());
                    field
                }
                Item::Image { picture, side, tag } => picture_view(picture, f64::from(*side), *tag, owner, targets, inner),
                Item::Row(_) => unreachable!(),
            };
            add_inset(&stack, &view, inner);
        }
        if !group.is_empty() {
            let list = row_group(&group, row_w, content, owner, targets, &mut scroll);
            add_width(&stack, &list, row_w);
        }
        let anchor: Retained<AnyObject> = msg_send![&*stack, widthAnchor];
        let constraint: Retained<AnyObject> = msg_send![&*anchor, constraintEqualToConstant: width];
        let _: () = msg_send![&*constraint, setActive: Bool::YES];
        stack
    };
    Built { root, _targets: std::mem::take(targets), scroll, fields }
}

unsafe fn text_field(placeholder: &str, text: &str) -> Retained<AnyObject> {
    unsafe {
        let field: Retained<AnyObject> = msg_send![class(c"NSTextField"), textFieldWithString: &*ns(text)];
        let _: () = msg_send![&*field, setPlaceholderString: &*ns(placeholder)];
        let _: () = msg_send![&*field, setFont: &*font(13.0, false)];
        field
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Insets {
    top: f64,
    left: f64,
    bottom: f64,
    right: f64,
}

unsafe impl objc2::Encode for Insets {
    const ENCODING: objc2::Encoding = objc2::Encoding::Struct(
        "NSEdgeInsets",
        &[f64::ENCODING, f64::ENCODING, f64::ENCODING, f64::ENCODING],
    );
}

fn probe(text: &str, size: f64, bold: bool) -> f64 {
    unsafe {
        let field = label(text, size, bold, Tone::Primary, 0.0);
        let size: NSSize = msg_send![&*field, fittingSize];
        size.width.ceil()
    }
}

fn button_probe(text: &str) -> f64 {
    unsafe {
        let button: Retained<AnyObject> = msg_send![class(c"NSButton"), new];
        let _: () = msg_send![&*button, setTitle: &*ns(text)];
        // NSBezelStylePush
        let _: () = msg_send![&*button, setBezelStyle: 1usize];
        let size: NSSize = msg_send![&*button, fittingSize];
        size.width.ceil()
    }
}

/// 판 폭 — 가장 긴 줄에 맞추되 `min_w..max_w`.
fn content_width(content: &Content) -> f64 {
    let mut widest: f64 = 0.0;
    for item in &content.items {
        let w = match item {
            Item::Title(text) => probe(text, 13.0, true),
            Item::Text { text, small, .. } => probe(text, if *small { 11.0 } else { 13.0 }, false),
            Item::Row(row) => row_width(row) - ROW_PAD * 2.0,
            Item::Buttons(buttons) => {
                let widest = buttons.iter().map(|b| button_probe(&b.label)).fold(0.0, f64::max);
                widest * buttons.len() as f64 + 8.0 * buttons.len().saturating_sub(1) as f64
            }
            Item::Segments { labels, .. } => labels.iter().map(|l| probe(l, 13.0, false) + 24.0).sum(),
            Item::Switch { label: text, .. } => probe(text, 13.0, false) + 12.0 + 40.0,
            Item::Field { .. } => 240.0,
            Item::Image { side, .. } => f64::from(*side),
            _ => 0.0,
        };
        widest = widest.max(w);
    }
    (widest + INSET * 2.0).clamp(f64::from(content.min_w), f64::from(content.max_w.max(content.min_w)))
}

fn row_width(row: &Row) -> f64 {
    let mark_w = if row.mark.is_some() { FACE_PT + 8.0 } else { 0.0 };
    let name_w = probe(&row.name, 13.0, row.current);
    let detail_w = match (row.detail.is_empty(), row.below) {
        (true, _) => 0.0,
        (false, true) => 0.0,
        (false, false) => 8.0 + probe(&row.detail, 13.0, false),
    };
    let text_w = if row.below { name_w.max(probe(&row.detail, 11.0, false)) } else { name_w + detail_w };
    let trailing = row.trailing.as_ref().map_or(0.0, |(t, _)| 12.0 + probe(t, 11.0, false));
    let button: f64 = row.buttons.iter().map(|b| 8.0 + button_probe(&b.label)).sum();
    let check = if row.check.is_some() { 22.0 } else { 0.0 };
    ROW_PAD * 2.0 + check + mark_w + text_w + trailing + button + if row.go { 16.0 } else { 0.0 }
}

unsafe fn vstack(spacing: f64) -> Retained<AnyObject> {
    unsafe {
        let stack: Retained<AnyObject> = msg_send![class(c"NSStackView"), new];
        // NSUserInterfaceLayoutOrientationVertical, NSLayoutAttributeLeading
        let _: () = msg_send![&*stack, setOrientation: 1isize];
        let _: () = msg_send![&*stack, setAlignment: 5isize];
        let _: () = msg_send![&*stack, setSpacing: spacing];
        let _: () = msg_send![&*stack, setTranslatesAutoresizingMaskIntoConstraints: Bool::NO];
        stack
    }
}

unsafe fn hstack(spacing: f64) -> Retained<AnyObject> {
    unsafe {
        let stack: Retained<AnyObject> = msg_send![class(c"NSStackView"), new];
        let _: () = msg_send![&*stack, setOrientation: 0isize];
        // NSLayoutAttributeCenterY
        let _: () = msg_send![&*stack, setAlignment: 10isize];
        let _: () = msg_send![&*stack, setSpacing: spacing];
        let _: () = msg_send![&*stack, setTranslatesAutoresizingMaskIntoConstraints: Bool::NO];
        stack
    }
}

unsafe fn add_width(stack: &AnyObject, view: &AnyObject, width: f64) {
    unsafe {
        let _: () = msg_send![stack, addArrangedSubview: view];
        let _: () = msg_send![view, setTranslatesAutoresizingMaskIntoConstraints: Bool::NO];
        set_width(view, width);
    }
}

/// 줄 묶음보다 안쪽(INSET)에 맞추는 것 — 판 안쪽 여백은 줄 판 여백만큼 덜 잡혀 있어 ROW_PAD 를 더 들인다.
unsafe fn add_inset(stack: &AnyObject, view: &AnyObject, width: f64) {
    unsafe {
        let wrap: Retained<AnyObject> = msg_send![class(c"NSView"), new];
        let _: () = msg_send![&*wrap, setTranslatesAutoresizingMaskIntoConstraints: Bool::NO];
        let _: () = msg_send![&*wrap, addSubview: view];
        let _: () = msg_send![view, setTranslatesAutoresizingMaskIntoConstraints: Bool::NO];
        pin(view, &wrap, ROW_PAD);
        set_width(view, width);
        let _: () = msg_send![stack, addArrangedSubview: &*wrap];
    }
}

unsafe fn pin(view: &AnyObject, parent: &AnyObject, inset: f64) {
    unsafe { pin_inset(view, parent, inset, 0.0) }
}

/// `view` 를 `parent` 네 변에 붙인다 — 좌우 `inset`, 위아래 `vertical` 만큼 띄워.
unsafe fn pin_inset(view: &AnyObject, parent: &AnyObject, inset: f64, vertical: f64) {
    unsafe {
        for (a, b, constant) in [
            (msg_send![view, leadingAnchor], msg_send![parent, leadingAnchor], inset),
            (msg_send![view, topAnchor], msg_send![parent, topAnchor], vertical),
            (msg_send![parent, bottomAnchor], msg_send![view, bottomAnchor], vertical),
            (msg_send![parent, trailingAnchor], msg_send![view, trailingAnchor], inset),
        ] as [(Retained<AnyObject>, Retained<AnyObject>, f64); 4]
        {
            let constraint: Retained<AnyObject> = msg_send![&*a, constraintEqualToAnchor: &*b, constant: constant];
            let _: () = msg_send![&*constraint, setActive: Bool::YES];
        }
    }
}

unsafe fn set_width(view: &AnyObject, width: f64) {
    unsafe {
        let anchor: Retained<AnyObject> = msg_send![view, widthAnchor];
        let constraint: Retained<AnyObject> = msg_send![&*anchor, constraintEqualToConstant: width];
        let _: () = msg_send![&*constraint, setActive: Bool::YES];
    }
}

unsafe fn set_height(view: &AnyObject, height: f64) {
    unsafe {
        let anchor: Retained<AnyObject> = msg_send![view, heightAnchor];
        let constraint: Retained<AnyObject> = msg_send![&*anchor, constraintEqualToConstant: height];
        let _: () = msg_send![&*constraint, setActive: Bool::YES];
    }
}

/// 줄 묶음. 판에 다 들어가면 그대로, 넘치면 NSScrollView 에 넣는다 — 그때는 덮는 스크롤 막대가 줄 끝 글을 가리지 않게
/// 줄을 막대 폭만큼 좁혀 다시 짓는다.
unsafe fn row_group(
    rows: &[&Row],
    width: f64,
    content: &Content,
    owner: bus::Owner,
    targets: &mut Vec<Retained<AnyObject>>,
    kept: &mut Option<Retained<AnyObject>>,
) -> Retained<AnyObject> {
    unsafe {
        let make = |row_w: f64, targets: &mut Vec<Retained<AnyObject>>| {
            let list = vstack(ROW_SPACING);
            for row in rows {
                add_width(&list, &row_view(row, owner, targets), row_w);
            }
            list
        };
        let list = make(width, targets);
        let height = fitting(&list).height;
        // 이 묶음 밖에 선 것(제목·단추·다른 묶음의 줄)만큼 판 높이에서 뺀다.
        let others = content.items.len().saturating_sub(rows.len()) as f64 * 32.0;
        let room = (f64::from(content.max_h) - others - INSET * 2.0).max(ROW_H * 3.0);
        if height <= room {
            return list;
        }
        let list = make(width - SCROLLER, targets);
        let height = fitting(&list).height;
        let scroll: Retained<AnyObject> = msg_send![class(c"NSScrollView"), new];
        let _: () = msg_send![&*scroll, setHasVerticalScroller: Bool::YES];
        let _: () = msg_send![&*scroll, setDrawsBackground: Bool::NO];
        let _: () = msg_send![&*scroll, setAutohidesScrollers: Bool::YES];
        let _: () = msg_send![&*list, setTranslatesAutoresizingMaskIntoConstraints: Bool::YES];
        let _: () = msg_send![&*list, setFrame: NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width - SCROLLER, height))];
        // 문서 뷰를 뒤집힌 뷰로 감싸 굴림 자리 0 이 늘 맨 위가 되게 한다 — 뒤집히지 않은 문서는 처음에 맨 아래가 보였다.
        let document = Flipped::new(MainThreadMarker::new().expect("popover on the main thread"));
        let _: () = msg_send![&*document, setFrame: NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height))];
        let _: () = msg_send![&*document, addSubview: &*list];
        let _: () = msg_send![&*scroll, setDocumentView: &*document];
        set_height(&scroll, room);
        let clip: Retained<AnyObject> = msg_send![&*scroll, contentView];
        let _: () = msg_send![&*clip, scrollToPoint: NSPoint::new(0.0, 0.0)];
        let _: () = msg_send![&*scroll, reflectScrolledClipView: &*clip];
        *kept = Some(scroll.clone());
        scroll
    }
}

unsafe fn color(tone: Tone) -> Retained<AnyObject> {
    unsafe {
        match tone {
            Tone::Primary => msg_send![class(c"NSColor"), labelColor],
            Tone::Secondary => msg_send![class(c"NSColor"), secondaryLabelColor],
            Tone::Danger => msg_send![class(c"NSColor"), systemRedColor],
            Tone::Success => msg_send![class(c"NSColor"), systemGreenColor],
            Tone::Warning => msg_send![class(c"NSColor"), systemOrangeColor],
        }
    }
}

unsafe fn font(size: f64, bold: bool) -> Retained<AnyObject> {
    unsafe {
        if bold {
            msg_send![class(c"NSFont"), boldSystemFontOfSize: size]
        } else {
            msg_send![class(c"NSFont"), systemFontOfSize: size]
        }
    }
}

/// 글 한 덩이. `wrap` 폭이 있으면 그 폭에서 줄을 바꾼다.
unsafe fn label(text: &str, size: f64, bold: bool, tone: Tone, wrap: f64) -> Retained<AnyObject> {
    unsafe {
        let field: Retained<AnyObject> = if wrap > 0.0 {
            msg_send![class(c"NSTextField"), wrappingLabelWithString: &*ns(text)]
        } else {
            msg_send![class(c"NSTextField"), labelWithString: &*ns(text)]
        };
        let _: () = msg_send![&*field, setFont: &*font(size, bold)];
        let _: () = msg_send![&*field, setTextColor: &*color(tone)];
        let _: () = msg_send![&*field, setSelectable: Bool::NO];
        if wrap > 0.0 {
            let _: () = msg_send![&*field, setPreferredMaxLayoutWidth: wrap];
        } else {
            // NSLineBreakByTruncatingTail — 한 줄 글은 넘치면 끝을 「…」로 접는다.
            let _: () = msg_send![&*field, setLineBreakMode: 4usize];
            let cell: Retained<AnyObject> = msg_send![&*field, cell];
            let _: () = msg_send![&*cell, setTruncatesLastVisibleLine: Bool::YES];
        }
        field
    }
}

/// 한 줄 — 표 · 이름(과 둘째 줄) · 남는 자리 · 오른쪽 글 · 단추 · 「›」.
unsafe fn row_view(row: &Row, owner: bus::Owner, targets: &mut Vec<Retained<AnyObject>>) -> Retained<AnyObject> {
    unsafe {
        let mtm = MainThreadMarker::new().expect("popover rows on the main thread");
        let target = row.tag.map(|tag| bus::target(owner, tag));
        let view = RowView::new(mtm, target.as_ref().map(|t| Retained::cast_unchecked::<AnyObject>(t.clone())), &row.name);
        if let Some(target) = target {
            targets.push(Retained::cast_unchecked(target));
        }
        let line = hstack(8.0);
        if let Some(check) = row.check {
            let box_target = row.tag.map(|tag| bus::target(owner, tag));
            let button: Retained<AnyObject> = msg_send![class(c"NSButton"), new];
            // NSButtonTypeSwitch — 체크 상자.
            let _: () = msg_send![&*button, setButtonType: 3usize];
            let _: () = msg_send![&*button, setTitle: &*ns("")];
            let _: () = msg_send![&*button, setAllowsMixedState: Bool::YES];
            let state: isize = match check { Check::Off => 0, Check::On => 1, Check::Mixed => -1 };
            let _: () = msg_send![&*button, setState: state];
            if let Some(target) = box_target {
                let _: () = msg_send![&*button, setTarget: &*target];
                let _: () = msg_send![&*button, setAction: bus::action()];
                targets.push(Retained::cast_unchecked(target));
            }
            let _: () = msg_send![&*line, addArrangedSubview: &*button];
        }
        if let Some(image) = row.mark.as_ref().and_then(image_of) {
            let image_view: Retained<AnyObject> = msg_send![class(c"NSImageView"), imageViewWithImage: &*image];
            let _: () = msg_send![&*image_view, setTranslatesAutoresizingMaskIntoConstraints: Bool::NO];
            set_width(&image_view, FACE_PT);
            set_height(&image_view, FACE_PT);
            if matches!(row.mark, Some(Mark::Icon { tint: None, .. }) | Some(Mark::Symbol(_))) {
                let _: () = msg_send![&*image_view, setContentTintColor: &*color(Tone::Secondary)];
            }
            let _: () = msg_send![&*line, addArrangedSubview: &*image_view];
        }
        let name = label(&row.name, 13.0, row.current, Tone::Primary, 0.0);
        if row.below || !row.lines.is_empty() {
            let texts = vstack(1.0);
            let first = if row.below || row.detail.is_empty() {
                name.clone()
            } else {
                let first = hstack(8.0);
                let _: () = msg_send![&*first, setHuggingPriority: 1.0f32, forOrientation: 0isize];
                let _: () = msg_send![&*first, addArrangedSubview: &*name];
                let detail = label(&row.detail, 13.0, false, row.detail_tone, 0.0);
                let _: () = msg_send![&*first, addArrangedSubview: &*detail];
                low_hug(&detail);
                first
            };
            // 묶음 안 글도 모두 먼저 줄어들어야 묶음이 줄 폭 안에 든다(끝이 「…」).
            low_hug(&name);
            let _: () = msg_send![&*texts, addArrangedSubview: &*first];
            if row.below && !row.detail.is_empty() {
                let detail = label(&row.detail, 11.0, false, row.detail_tone, 0.0);
                low_hug(&detail);
                let _: () = msg_send![&*texts, addArrangedSubview: &*detail];
            }
            for extra in &row.lines {
                let text = wrapped_label(&extra.text, extra.tone, extra.max_lines);
                let _: () = msg_send![&*texts, addArrangedSubview: &*text];
            }
            let _: () = msg_send![&*line, addArrangedSubview: &*texts];
            // NSStackView 는 고유 크기가 없어 끌어안기를 스택 쪽 값으로 낮춰야 남는 폭을 먹는다.
            let _: () = msg_send![&*texts, setHuggingPriority: 1.0f32, forOrientation: 0isize];
            low_hug(&texts);
        } else {
            let _: () = msg_send![&*line, addArrangedSubview: &*name];
            if !row.detail.is_empty() {
                let detail = label(&row.detail, 13.0, false, row.detail_tone, 0.0);
                let _: () = msg_send![&*line, addArrangedSubview: &*detail];
                low_hug(&detail);
            } else {
                low_hug(&name);
            }
        }
        if let Some((text, tone)) = &row.trailing {
            let trailing = label(text, 11.0, false, *tone, 0.0);
            let _: () = msg_send![&*line, addArrangedSubview: &*trailing];
        }
        for spec in &row.buttons {
            let button = push_button(spec, owner, targets);
            // NSControlSizeSmall — 줄 안 단추는 줄 높이에 맞춘다.
            let _: () = msg_send![&*button, setControlSize: 1usize];
            let _: () = msg_send![&*line, addArrangedSubview: &*button];
        }
        if row.go {
            if let Some(image) = image_of(&Mark::Symbol("chevron.right")) {
                let go: Retained<AnyObject> = msg_send![class(c"NSImageView"), imageViewWithImage: &*image];
                let _: () = msg_send![&*go, setContentTintColor: &*color(Tone::Secondary)];
                let _: () = msg_send![&*line, addArrangedSubview: &*go];
            }
        }
        let _: () = msg_send![&*view, addSubview: &*line];
        if row.lines.is_empty() {
            pin(&line, &view, ROW_PAD);
            set_height(&view, if row.below && !row.detail.is_empty() { ROW_H2 } else { ROW_H });
        } else {
            // 아래 글 줄이 있으면 높이는 글에 맞추고 위아래로 띄운다 — 줄끼리 글이 맞닿지 않게.
            pin_inset(&line, &view, ROW_PAD, LINES_PAD);
        }
        if row.tag.is_none() {
            let _: () = msg_send![&*view, setEnabled: Bool::NO];
        }
        Retained::cast_unchecked(view)
    }
}

/// 여러 줄 작은 글 — `max_lines` 를 넘으면 끝을 「…」로 접는다(0 은 제한 없음).
unsafe fn wrapped_label(text: &str, tone: Tone, max_lines: u8) -> Retained<AnyObject> {
    unsafe {
        let field: Retained<AnyObject> = msg_send![class(c"NSTextField"), wrappingLabelWithString: &*ns(text)];
        let _: () = msg_send![&*field, setFont: &*font(11.0, false)];
        let _: () = msg_send![&*field, setTextColor: &*color(tone)];
        let _: () = msg_send![&*field, setSelectable: Bool::NO];
        let _: () = msg_send![&*field, setMaximumNumberOfLines: isize::from(max_lines)];
        let cell: Retained<AnyObject> = msg_send![&*field, cell];
        let _: () = msg_send![&*cell, setTruncatesLastVisibleLine: Bool::YES];
        // 줄 폭에 맞춰 줄을 바꾼다 — 넓이를 고집하지 않는다.
        let _: () = msg_send![&*field, setContentCompressionResistancePriority: 250.0f32, forOrientation: 0isize];
        field
    }
}

unsafe fn picture_view(picture: &Picture, side: f64, tag: Option<u64>, owner: bus::Owner, targets: &mut Vec<Retained<AnyObject>>, width: f64) -> Retained<AnyObject> {
    unsafe {
        let wrap: Retained<AnyObject> = msg_send![class(c"NSView"), new];
        let _: () = msg_send![&*wrap, setTranslatesAutoresizingMaskIntoConstraints: Bool::NO];
        set_width(&wrap, width);
        set_height(&wrap, side);
        let Some(image) = png_image(&picture.rgba, picture.w, picture.h, side) else { return wrap };
        let view: Retained<AnyObject> = if let Some(tag) = tag {
            let target = bus::target(owner, tag);
            let button: Retained<AnyObject> = msg_send![class(c"NSButton"), buttonWithImage: &*image, target: &*target, action: bus::action()];
            let _: () = msg_send![&*button, setBordered: Bool::NO];
            targets.push(Retained::cast_unchecked(target));
            button
        } else {
            msg_send![class(c"NSImageView"), imageViewWithImage: &*image]
        };
        let _: () = msg_send![&*view, setTranslatesAutoresizingMaskIntoConstraints: Bool::NO];
        let _: () = msg_send![&*wrap, addSubview: &*view];
        set_width(&view, side);
        set_height(&view, side);
        for (a, b) in [
            (msg_send![&*view, centerXAnchor], msg_send![&*wrap, centerXAnchor]),
            (msg_send![&*view, topAnchor], msg_send![&*wrap, topAnchor]),
        ] as [(Retained<AnyObject>, Retained<AnyObject>); 2]
        {
            let constraint: Retained<AnyObject> = msg_send![&*a, constraintEqualToAnchor: &*b];
            let _: () = msg_send![&*constraint, setActive: Bool::YES];
        }
        wrap
    }
}

/// 남는 폭을 이 뷰가 먹고, 모자라면 이 뷰가 먼저 줄어든다(끝이 「…」로 접힌다).
unsafe fn low_hug(view: &AnyObject) {
    unsafe {
        let _: () = msg_send![view, setContentHuggingPriority: 1.0f32, forOrientation: 0isize];
        let _: () = msg_send![view, setContentCompressionResistancePriority: 250.0f32, forOrientation: 0isize];
    }
}

unsafe fn push_button(spec: &Button, owner: bus::Owner, targets: &mut Vec<Retained<AnyObject>>) -> Retained<AnyObject> {
    unsafe {
        let target = bus::target(owner, spec.tag);
        let image: Option<Retained<AnyObject>> = spec.symbol.and_then(|name| msg_send![
            class(c"NSImage"),
            imageWithSystemSymbolName: &*ns(name),
            accessibilityDescription: &*ns(&spec.label)
        ]);
        let image = image.map(|image| if spec.fill.is_some() { white_symbol(image) } else { image });
        let button: Retained<AnyObject> = match &image {
            Some(image) => {
                let class = if spec.fill.is_some() { <FilledButton as objc2::ClassType>::class() } else { class(c"NSButton") };
                let button: Retained<AnyObject> = msg_send![class, buttonWithImage: &**image, target: &*target, action: bus::action()];
                let _: () = msg_send![&*button, setToolTip: &*ns(&spec.label)];
                button
            }
            None => msg_send![class(c"NSButton"), buttonWithTitle: &*ns(&spec.label), target: &*target, action: bus::action()],
        };
        targets.push(Retained::cast_unchecked(target));
        let key = match spec.role {
            Role::Default | Role::DefaultCancel => "\r",
            Role::Cancel => "\u{1b}",
            _ => "",
        };
        let _: () = msg_send![&*button, setKeyEquivalent: &*ns(key)];
        if let Some(fill) = spec.fill {
            fill_button(&button, fill);
        }
        if spec.focus {
            focus_ring(&button, spec.fill.is_some());
        }
        if spec.role == Role::Destructive {
            let _: () = msg_send![&*button, setHasDestructiveAction: Bool::YES];
        }
        if !spec.enabled {
            let _: () = msg_send![&*button, setEnabled: Bool::NO];
        }
        button
    }
}

define_class!(
    /// 테두리 없는 단추는 심볼마다 다른 정렬 여백을 틀에 더한다 — 바탕을 칠하면 단추끼리 높이가 어긋나 여백을 없앤다.
    #[unsafe(super(objc2_app_kit::NSButton))]
    #[thread_kind = objc2::MainThreadOnly]
    #[name = "KasatermFilledButton"]
    struct FilledButton;

    impl FilledButton {
        #[unsafe(method(alignmentRectInsets))]
        fn alignment_insets(&self) -> objc2_foundation::NSEdgeInsets {
            objc2_foundation::NSEdgeInsets { top: 0.0, left: 0.0, bottom: 0.0, right: 0.0 }
        }
    }
);

/// 채운 단추의 크기 — 시스템 단추와 같다.
const FILLED_HEIGHT: f64 = 24.0;
const FILLED_RADIUS: f64 = 6.0;

/// 색을 채운 단추의 흰 그림. `contentTintColor` 는 macOS 26 부터 테두리 있는 단추에서 무시돼 그림이 검게 남았다.
unsafe fn white_symbol(image: Retained<AnyObject>) -> Retained<AnyObject> {
    unsafe {
        let image: Retained<objc2_app_kit::NSImage> = Retained::cast_unchecked(image);
        Retained::cast_unchecked(super::look::tinted_symbol(&image, &objc2_app_kit::NSColor::whiteColor()))
    }
}

/// 채운 단추. 시스템 테두리의 `bezelColor` 는 앞에 있는 키 창에서만 칠해져 말풍선(키 창이 아니다)과 뒤에 있는 창에서
/// 회색으로 남는다 — 바탕을 직접 칠한다.
unsafe fn fill_button(button: &AnyObject, fill: Fill) {
    unsafe {
        let color: Retained<AnyObject> = match fill {
            Fill::Red => msg_send![class(c"NSColor"), systemRedColor],
            Fill::Blue => msg_send![class(c"NSColor"), systemBlueColor],
        };
        let _: () = msg_send![button, setBordered: Bool::NO];
        let height: Retained<AnyObject> = msg_send![button, heightAnchor];
        let height: Retained<AnyObject> = msg_send![&*height, constraintEqualToConstant: FILLED_HEIGHT];
        let _: () = msg_send![&*height, setActive: Bool::YES];
        let _: () = msg_send![button, setWantsLayer: Bool::YES];
        let layer: *mut AnyObject = msg_send![button, layer];
        if layer.is_null() {
            return;
        }
        let cg: *mut std::ffi::c_void = msg_send![&*color, CGColor];
        let _: () = msg_send![layer, setBackgroundColor: cg];
        let _: () = msg_send![layer, setCornerRadius: FILLED_RADIUS];
    }
}

/// 색을 채운 단추에서는 강조색 테가 바탕에 묻혀 글자색 테를 두른다.
unsafe fn focus_ring(button: &AnyObject, filled: bool) {
    unsafe {
        let _: () = msg_send![button, setWantsLayer: Bool::YES];
        let layer: *mut AnyObject = msg_send![button, layer];
        if layer.is_null() {
            return;
        }
        let ring: Retained<AnyObject> = if filled {
            // `labelColor` 의 CGColor 는 판이 아니라 앱 모양으로 풀려 어두운 판에서 검게 나왔다.
            if crate::theme::current_is_light() { msg_send![class(c"NSColor"), blackColor] } else { msg_send![class(c"NSColor"), whiteColor] }
        } else {
            msg_send![class(c"NSColor"), controlAccentColor]
        };
        let cg: *mut std::ffi::c_void = msg_send![&*ring, CGColor];
        let _: () = msg_send![layer, setBorderColor: cg];
        let _: () = msg_send![layer, setBorderWidth: 2.0f64];
        let _: () = msg_send![layer, setCornerRadius: if filled { FILLED_RADIUS } else { 8.0f64 }];
    }
}

/// 단추 줄 — 판 폭을 똑같이 나눈다.
unsafe fn buttons_view(buttons: &[Button], owner: bus::Owner, targets: &mut Vec<Retained<AnyObject>>) -> Retained<AnyObject> {
    unsafe {
        let row = hstack(8.0);
        // NSStackViewDistributionFillEqually
        let _: () = msg_send![&*row, setDistribution: 1isize];
        for spec in buttons {
            let button = push_button(spec, owner, targets);
            let _: () = msg_send![&*row, addArrangedSubview: &*button];
        }
        row
    }
}

unsafe fn segments(labels: &[String], tags: &[u64], selected: usize, owner: bus::Owner, targets: &mut Vec<Retained<AnyObject>>) -> Retained<AnyObject> {
    unsafe {
        let control: Retained<AnyObject> = msg_send![class(c"NSSegmentedControl"), new];
        let _: () = msg_send![&*control, setSegmentCount: labels.len() as isize];
        for (i, text) in labels.iter().enumerate() {
            let _: () = msg_send![&*control, setLabel: &*ns(text), forSegment: i as isize];
        }
        // NSSegmentSwitchTrackingSelectOne, NSSegmentDistributionFillEqually
        let _: () = msg_send![&*control, setTrackingMode: 0usize];
        let _: () = msg_send![&*control, setSegmentDistribution: 2isize];
        let _: () = msg_send![&*control, setSelectedSegment: selected as isize];
        let target = SegmentTarget::new(owner, tags.to_vec());
        let _: () = msg_send![&*control, setTarget: &*target];
        let _: () = msg_send![&*control, setAction: objc2::sel!(pick:)];
        targets.push(Retained::cast_unchecked(target));
        control
    }
}

unsafe fn switch_row(text: &str, on: bool, tag: u64, owner: bus::Owner, targets: &mut Vec<Retained<AnyObject>>, width: f64) -> Retained<AnyObject> {
    unsafe {
        let line = hstack(12.0);
        let name = label(text, 13.0, true, Tone::Primary, 0.0);
        let _: () = msg_send![&*line, addArrangedSubview: &*name];
        low_hug(&name);
        let toggle: Retained<AnyObject> = msg_send![class(c"NSSwitch"), new];
        let _: () = msg_send![&*toggle, setState: if on { 1isize } else { 0isize }];
        let target = bus::target(owner, tag);
        let _: () = msg_send![&*toggle, setTarget: &*target];
        let _: () = msg_send![&*toggle, setAction: bus::action()];
        targets.push(Retained::cast_unchecked(target));
        let _: () = msg_send![&*line, addArrangedSubview: &*toggle];
        set_width(&line, width);
        line
    }
}

unsafe fn progress(value: Option<u32>) -> Retained<AnyObject> {
    unsafe {
        let bar: Retained<AnyObject> = msg_send![class(c"NSProgressIndicator"), new];
        // NSProgressIndicatorStyleBar
        let _: () = msg_send![&*bar, setStyle: 0usize];
        match value {
            Some(percent) => {
                let _: () = msg_send![&*bar, setIndeterminate: Bool::NO];
                let _: () = msg_send![&*bar, setMinValue: 0.0f64];
                let _: () = msg_send![&*bar, setMaxValue: 100.0f64];
                let _: () = msg_send![&*bar, setDoubleValue: f64::from(percent.min(100))];
            }
            None => {
                let _: () = msg_send![&*bar, setIndeterminate: Bool::YES];
                let none: *const AnyObject = std::ptr::null();
                let _: () = msg_send![&*bar, startAnimation: none];
            }
        }
        bar
    }
}

pub(crate) struct RowIvars {
    target: Option<Retained<AnyObject>>,
    label: Retained<NSString>,
    hover: Cell<bool>,
    enabled: Cell<bool>,
    area: Cell<*mut AnyObject>,
}

define_class!(
    /// 판 안의 한 줄. 커서가 올라오면 둥근 채움을 깔고, 눌렀다 안에서 떼면 타깃을 부른다.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermPopoverRow"]
    #[ivars = RowIvars]
    struct RowView;

    impl RowView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&AnyObject>) -> bool {
            true
        }

        #[unsafe(method(setEnabled:))]
        fn set_enabled(&self, enabled: bool) {
            self.ivars().enabled.set(enabled);
        }

        #[unsafe(method(updateTrackingAreas))]
        fn update_tracking_areas(&self) {
            unsafe {
                let old = self.ivars().area.replace(std::ptr::null_mut());
                if !old.is_null() {
                    let _: () = msg_send![self, removeTrackingArea: old];
                    let _ = Retained::from_raw(old);
                }
                // NSTrackingMouseEnteredAndExited | NSTrackingActiveAlways | NSTrackingInVisibleRect
                let options: usize = 0x01 | 0x80 | 0x200;
                let area: Allocated<AnyObject> = msg_send![class(c"NSTrackingArea"), alloc];
                let none: *const AnyObject = std::ptr::null();
                let area: Retained<AnyObject> = msg_send![area, initWithRect: NSRect::ZERO, options: options, owner: self, userInfo: none];
                let _: () = msg_send![self, addTrackingArea: &*area];
                self.ivars().area.set(Retained::into_raw(area));
                let _: () = msg_send![super(self), updateTrackingAreas];
            }
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: Option<&AnyObject>) {
            self.set_hover(true);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: Option<&AnyObject>) {
            self.set_hover(false);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: Option<&AnyObject>) {}

        // VoiceOver·UI 스크립팅에는 줄 하나가 단추 하나다.
        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            self.ivars().target.is_some()
        }

        #[unsafe(method_id(accessibilityRole))]
        fn accessibility_role(&self) -> Retained<NSString> {
            NSString::from_str("AXButton")
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn accessibility_label(&self) -> Retained<NSString> {
            self.ivars().label.clone()
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_press(&self) -> bool {
            self.fire();
            true
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &AnyObject) {
            unsafe {
                let point: NSPoint = msg_send![event, locationInWindow];
                let none: *const AnyObject = std::ptr::null();
                let local: NSPoint = msg_send![self, convertPoint: point, fromView: none];
                let bounds: NSRect = msg_send![self, bounds];
                let inside = local.x >= bounds.origin.x && local.x < bounds.origin.x + bounds.size.width
                    && local.y >= bounds.origin.y && local.y < bounds.origin.y + bounds.size.height;
                if inside {
                    self.fire();
                }
            }
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let ivars = self.ivars();
            if !ivars.hover.get() || !ivars.enabled.get() || ivars.target.is_none() {
                return;
            }
            unsafe {
                let bounds: NSRect = msg_send![self, bounds];
                let fill: Retained<AnyObject> = msg_send![class(c"NSColor"), quaternaryLabelColor];
                let _: () = msg_send![&*fill, setFill];
                let path: Retained<AnyObject> = msg_send![class(c"NSBezierPath"), bezierPathWithRoundedRect: bounds, xRadius: 6.0f64, yRadius: 6.0f64];
                let _: () = msg_send![&*path, fill];
            }
        }
    }
);

impl RowView {
    fn new(mtm: MainThreadMarker, target: Option<Retained<AnyObject>>, label: &str) -> Retained<Self> {
        let enabled = target.is_some();
        let this = Self::alloc(mtm).set_ivars(RowIvars {
            target,
            label: ns(label),
            hover: Cell::new(false),
            enabled: Cell::new(enabled),
            area: Cell::new(std::ptr::null_mut()),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        let _: () = unsafe { msg_send![&*this, setTranslatesAutoresizingMaskIntoConstraints: Bool::NO] };
        this
    }

    fn fire(&self) {
        let ivars = self.ivars();
        if let Some(target) = ivars.target.as_ref().filter(|_| ivars.enabled.get()) {
            let _: () = unsafe { msg_send![&**target, kasaFire: self] };
        }
    }

    fn set_hover(&self, hover: bool) {
        if self.ivars().hover.replace(hover) != hover {
            let _: () = unsafe { msg_send![self, setNeedsDisplay: Bool::YES] };
        }
    }
}

impl Drop for RowIvars {
    fn drop(&mut self) {
        let area = self.area.replace(std::ptr::null_mut());
        if !area.is_null() {
            unsafe { drop(Retained::from_raw(area)) };
        }
    }
}

define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermPopoverFlipped"]
    struct Flipped;

    impl Flipped {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl Flipped {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }
}

pub(crate) struct RootIvars {
    closer: Retained<AnyObject>,
}

define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermPopoverRoot"]
    #[ivars = RootIvars]
    struct RootView;

    impl RootView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &AnyObject) -> Bool {
            let code: u16 = unsafe { msg_send![event, keyCode] };
            if code == ESCAPE {
                self.dismiss();
                return Bool::YES;
            }
            unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }

        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _sender: Option<&AnyObject>) {
            self.dismiss();
        }
    }
);

const ESCAPE: u16 = 53;

impl RootView {
    fn new(mtm: MainThreadMarker, closer: Retained<AnyObject>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RootIvars { closer });
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        let _: () = unsafe { msg_send![&*this, setTranslatesAutoresizingMaskIntoConstraints: Bool::NO] };
        this
    }

    fn dismiss(&self) {
        let _: () = unsafe { msg_send![&*self.ivars().closer, kasaFire: self] };
    }
}

pub(crate) struct SegmentIvars {
    owner: bus::Owner,
    tags: Vec<u64>,
}

define_class!(
    /// 고르는 칸의 타깃 — 고른 칸 차례를 그 칸의 tag 로 바꿔 보낸다.
    #[unsafe(super(NSObject))]
    #[name = "KasatermPopoverSegments"]
    #[ivars = SegmentIvars]
    struct SegmentTarget;

    unsafe impl NSObjectProtocol for SegmentTarget {}

    impl SegmentTarget {
        #[unsafe(method(pick:))]
        fn pick(&self, sender: &AnyObject) {
            let index: isize = unsafe { msg_send![sender, selectedSegment] };
            let ivars = self.ivars();
            if let Some(tag) = usize::try_from(index).ok().and_then(|i| ivars.tags.get(i)) {
                bus::post(bus::Event { owner: ivars.owner, tag: *tag, kind: bus::Kind::Action });
            }
        }
    }
);

impl SegmentTarget {
    fn new(owner: bus::Owner, tags: Vec<u64>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(SegmentIvars { owner, tags });
        unsafe { msg_send![super(this), init] }
    }
}

/// 칸 머리 탭 표와 같은 차례 — 캐릭터 얼굴, 없으면 하네스 로고(강조색), 없으면 프로그램 아이콘(글자색).
pub(crate) fn tab_mark(mark: &crate::pane_program::TabMark) -> Option<Mark> {
    if let Some(slug) = mark.who.as_deref().filter(|who| crate::sprites::has_student_face(who)).and_then(crate::theme::character_slug_any) {
        return Some(Mark::Face(slug.to_string()));
    }
    let logo = match mark.harness.as_str() {
        "claude" => Some("claude"),
        "codex" => Some("codex"),
        "agy" => Some("antigravity"),
        _ => None,
    };
    if let Some(name) = logo {
        return Some(Mark::Icon { name, tint: Some(crate::theme::accent()) });
    }
    (!mark.icon.is_empty()).then_some(Mark::Icon { name: mark.icon, tint: None })
}

/// 표 그림. 같은 그림을 줄마다 다시 굽지 않게 담아 둔다.
pub(crate) fn image_of(mark: &Mark) -> Option<Retained<AnyObject>> {
    thread_local! {
        static CACHE: std::cell::RefCell<std::collections::HashMap<Mark, Retained<AnyObject>>> = Default::default();
    }
    if let Some(found) = CACHE.with(|cache| cache.borrow().get(mark).cloned()) {
        return Some(found);
    }
    let image = unsafe { make_image(mark)? };
    CACHE.with(|cache| cache.borrow_mut().insert(mark.clone(), image.clone()));
    Some(image)
}

unsafe fn make_image(mark: &Mark) -> Option<Retained<AnyObject>> {
    unsafe {
        match mark {
            Mark::Symbol(name) => {
                let none: *const AnyObject = std::ptr::null();
                msg_send![class(c"NSImage"), imageWithSystemSymbolName: &*ns(name), accessibilityDescription: none]
            }
            Mark::Icon { name, tint } => {
                let svg = crate::gpu::GpuRenderer::icon_svg(name)?;
                let px = (MARK_PT * 2.0) as u32;
                let mut rgba = crate::gpu::GpuRenderer::rasterize_icon(svg, px)?;
                // 구운 버전은 흰색 premultiplied — 알파만 쓰고 색은 tint 나 시스템 글자색(template)이 준다.
                let [r, g, b, _] = tint.unwrap_or([0, 0, 0, 255]);
                for p in rgba.chunks_exact_mut(4) {
                    p[0] = r;
                    p[1] = g;
                    p[2] = b;
                }
                let image = png_image(&rgba, px, px, MARK_PT)?;
                if tint.is_none() {
                    let _: () = msg_send![&*image, setTemplate: Bool::YES];
                }
                Some(image)
            }
            Mark::Face(slug) => {
                let (rgba, w, h) = crate::sprites::student_profile_rgba(slug)?;
                png_image(&rgba, w, h, FACE_PT)
            }
        }
    }
}

unsafe fn png_image(rgba: &[u8], w: u32, h: u32, points: f64) -> Option<Retained<AnyObject>> {
    let buffer = image::RgbaImage::from_raw(w, h, rgba.to_vec())?;
    let mut png = std::io::Cursor::new(Vec::new());
    buffer.write_to(&mut png, image::ImageFormat::Png).ok()?;
    let bytes = png.into_inner();
    unsafe {
        let data: Retained<AnyObject> = msg_send![class(c"NSData"), dataWithBytes: bytes.as_ptr().cast::<std::ffi::c_void>(), length: bytes.len()];
        let image: Allocated<AnyObject> = msg_send![class(c"NSImage"), alloc];
        let image: Option<Retained<AnyObject>> = msg_send![image, initWithData: &*data];
        let image = image?;
        let _: () = msg_send![&*image, setSize: NSSize::new(points, points)];
        Some(image)
    }
}
