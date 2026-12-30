//! AppKit 부품의 타깃-액션·델리게이트 콜백을 winit 이벤트 루프로 넘기는 다리.
//!
//! 콜백은 AppKit 이 메인 스레드에서 부르지만 그 자리에는 `&mut App` 이 없고, winit 처리기 안에서 불릴 수도 있다.
//! 그래서 직접 처리하지 않고 `UserEvent::MacUi` 로 실어 보내 다음 틱에 앱 스레드가 받게 한다.
//! NSAlert 시트의 completion 을 정적 칸에 적고 폴링하던 길(`decision_sheet.rs`)과 같은 결인데, 폴링 대신 루프를 깨운다.

use std::cell::Cell;
use std::sync::{Mutex, OnceLock};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, Sel};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSMenuItem, NSPopoverDelegate, NSWindowDelegate};
use objc2_foundation::{MainThreadMarker, NSNotification};
use winit::event_loop::EventLoopProxy;

use crate::UserEvent;

/// 이벤트를 받을 부품 묶음. 앱 쪽은 이 값으로 갈라 각 부품의 처리 함수로 넘긴다(`App::mac_ui_event`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Owner {
    Menu,
    Popover,
    Confirm,
    Settings,
    Update,
    /// 앞에 있지 않은 본창 위의 포인터(`hover.rs`). `tag` 가 자리다.
    Hover,
    /// 어느 앱에서든 듣는 키(`hotkey.rs`).
    HotKey,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// 단추 같은 컨트롤의 타깃-액션.
    Action,
    /// 팝오버·창·메뉴가 닫혔다(`popoverDidClose:`·`windowWillClose:`). 메뉴는 항목을 고르지 않고 닫혔을 때만 온다.
    Closed,
    /// 메뉴 항목을 골랐다 — 메뉴도 함께 닫혔다.
    Item(String),
}

#[derive(Clone, Debug)]
pub(crate) struct Event {
    pub(crate) owner: Owner,
    pub(crate) tag: u64,
    pub(crate) kind: Kind,
}

static PROXY: OnceLock<Mutex<EventLoopProxy<UserEvent>>> = OnceLock::new();

/// 부팅 때 한 번. 그 전에 온 콜백은 버린다 — 부품은 창이 선 뒤에만 생긴다.
pub(crate) fn install(proxy: EventLoopProxy<UserEvent>) {
    let _ = PROXY.set(Mutex::new(proxy));
}

/// 타깃이 아닌 곳(completion 블록 등)에서도 같은 길로 보낸다.
pub(crate) fn post(event: Event) {
    if let Some(proxy) = PROXY.get().and_then(|p| p.lock().ok()) {
        let _ = proxy.send_event(UserEvent::MacUi(event));
    }
}

/// 컨트롤의 `action` 에 줄 셀렉터. 보낸 쪽의 tag 는 보지 않고 타깃 자신의 tag 를 싣는다.
pub(crate) fn action() -> Sel {
    sel!(kasaFire:)
}

/// 움직임마다 오는 동작을 잠깐씩 모아 한 번으로 보낸다. 끄는 동안(이벤트 추적 모드)에는 미뤄져 손을 뗀 뒤에 간다.
pub(crate) fn settled_action() -> Sel {
    sel!(kasaSettle:)
}

const SETTLE_SECS: f64 = 0.1;

pub(crate) struct Ivars {
    owner: Owner,
    tag: u64,
    /// 메뉴 한 번 여는 동안의 항목 id(항목 tag 가 이 번호).
    items: Vec<String>,
    /// 메뉴가 닫히기 전에 고른 항목. 닫힌 뒤 한 번에 `Item` 이나 `Closed` 하나만 보낸다.
    chosen: Cell<Option<usize>>,
    tracking: Cell<bool>,
    /// 모으는 중인 동작이 있다.
    settling: Cell<bool>,
}

define_class!(
    // SAFETY: 상위 NSObject 는 서브클래싱 제약이 없고, UiTarget 은 Drop 을 구현하지 않는다.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermUiTarget"]
    #[ivars = Ivars]
    pub(crate) struct UiTarget;

    unsafe impl NSObjectProtocol for UiTarget {}

    impl UiTarget {
        #[unsafe(method(kasaFire:))]
        fn fire(&self, _sender: Option<&AnyObject>) {
            self.ivars().settling.set(false);
            self.send(Kind::Action);
        }

        #[unsafe(method(kasaSettle:))]
        fn settle(&self, _sender: Option<&AnyObject>) {
            if self.ivars().settling.replace(true) { return; }
            // SAFETY: 셀렉터는 이 클래스의 것이고, 실행 루프가 부를 때까지 타깃을 쥔다.
            unsafe {
                let _: () = msg_send![self, performSelector: sel!(kasaFire:), withObject: Option::<&AnyObject>::None, afterDelay: SETTLE_SECS];
            }
        }

        #[unsafe(method(kasaItem:))]
        fn item(&self, sender: Option<&NSMenuItem>) {
            let Some(index) = sender.and_then(|item| usize::try_from(item.tag()).ok()) else { return };
            if self.ivars().tracking.get() {
                self.ivars().chosen.set(Some(index));
            } else if let Some(id) = self.ivars().items.get(index) {
                // 메뉴가 닫힌 뒤에 동작이 오는 버전이면 그때 바로 보낸다.
                self.send(Kind::Item(id.clone()));
            }
        }
    }

    unsafe impl NSPopoverDelegate for UiTarget {
        #[unsafe(method(popoverDidClose:))]
        fn popover_did_close(&self, _notification: &NSNotification) {
            self.send(Kind::Closed);
        }
    }

    unsafe impl NSWindowDelegate for UiTarget {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            self.send(Kind::Closed);
        }
    }
);

impl UiTarget {
    fn send(&self, kind: Kind) {
        post(Event { owner: self.ivars().owner, tag: self.ivars().tag, kind });
    }

    /// 메뉴 추적이 끝났다 — 고른 항목이 있으면 `Item`, 없으면 `Closed`.
    pub(super) fn finish_menu(&self) {
        self.ivars().tracking.set(false);
        let kind = self
            .ivars()
            .chosen
            .take()
            .and_then(|index| self.ivars().items.get(index).cloned())
            .map_or(Kind::Closed, Kind::Item);
        self.send(kind);
    }

    pub(super) fn begin_menu(&self) {
        self.ivars().tracking.set(true);
    }
}

/// 부품 하나의 타깃. AppKit 은 타깃·델리게이트를 약하게 쥐므로 부품이 이 값을 들고 있어야 한다.
pub(crate) fn target(owner: Owner, tag: u64) -> Retained<UiTarget> {
    make(owner, tag, Vec::new())
}

pub(super) fn menu_target(tag: u64, items: Vec<String>) -> Retained<UiTarget> {
    make(Owner::Menu, tag, items)
}

fn make(owner: Owner, tag: u64, items: Vec<String>) -> Retained<UiTarget> {
    let mtm = MainThreadMarker::new().expect("AppKit 타깃은 메인 스레드에서 만든다");
    let this = UiTarget::alloc(mtm).set_ivars(Ivars {
        owner,
        tag,
        items,
        chosen: Cell::new(None),
        tracking: Cell::new(false), settling: Cell::new(false),
    });
    unsafe { msg_send![super(this), init] }
}

/// 메뉴 기술의 항목 번호를 쓰는 메뉴에 타깃과 셀렉터를 건다.
pub(super) fn wire_item(item: &NSMenuItem, target: &UiTarget, index: usize) {
    unsafe {
        item.setTarget(Some(target));
        item.setAction(Some(sel!(kasaItem:)));
    }
    item.setTag(index as isize);
}
