//! 창 위쪽 가운데 새 버전 알림(맥) — `update_card::notice_content` 를 AppKit 부품으로 보인다. Windows 는 같은 내용을
//! wgpu 로 그린다(`update_card::paint_notice`).
//!
//! 사람이 눌러야 할 때만 선다. 앱 아이콘 오른쪽 아래 동그라미는 시스템 진행 표시(도는 바퀴살·차는 원)와 SF Symbol 이다.
//! 나타날 때 위에서 내려오고, 걷힐 때·위로 밀면 위로 올라가며 흐려진다. 단계가 바뀌면 글자·단추 묶음이 제자리에서
//! 교차한다. 길이는 `motion` 토큰(바쁜 쪽 `RESPONSE_ENTER`, 가라앉을 때 `RESPONSE_SETTLE`)이다.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{define_class, msg_send, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSAnimationContext, NSButton, NSColor, NSControlSize, NSEvent, NSFont, NSImage, NSImageView, NSLineBreakMode,
    NSProgressIndicator, NSProgressIndicatorStyle, NSResponder, NSTextField, NSView, NSVisualEffectBlendingMode,
    NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString};
use winit::window::Window;

use super::{bus, focus, host};
use crate::update_card::{Action, Badge, Content};

const H: f64 = 54.0;
const MAX_W: f64 = 540.0;
const ICON: f64 = 26.0;
const BUTTON_H: f64 = 28.0;
/// 위로 이만큼 밀면 숨긴다(pt).
const SWIPE: f64 = 24.0;
/// 닫기(×)의 tag — 단추 tag 는 0 부터 단추 차례다.
const DISMISS_TAG: u64 = 1000;

define_class!(
    // SAFETY: NSVisualEffectView 를 이어받고 Drop 이 없다. 좌상단 기준으로 놓으려 뒤집고, 굴림은 위로 밀기 판정에만 쓴다.
    #[unsafe(super(NSVisualEffectView, NSView, NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermUpdateNotice"]
    #[ivars = Cell<f64>]
    struct NoticeView;

    impl NoticeView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> Bool {
            Bool::YES
        }

        /// 손가락이 위로 가면 쌓는다 — 「자연스러운 스크롤」이면 값의 부호가 뒤집혀 온다.
        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let dy = event.scrollingDeltaY();
            let up = if event.isDirectionInvertedFromDevice() { -dy } else { dy };
            let total = (self.ivars().get() + up).max(0.0);
            if total >= SWIPE {
                self.ivars().set(0.0);
                bus::post(bus::Event { owner: bus::Owner::Update, tag: DISMISS_TAG, kind: bus::Kind::Action });
            } else {
                self.ivars().set(total);
            }
        }

        /// 빈 자리를 누른 것이 아래 터미널로 새지 않게 먹는다.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {}
    }
);

define_class!(
    // SAFETY: NSView 를 이어받고 Drop 이 없다. 글자·단추를 좌상단 기준으로 놓으려 뒤집기만 한다.
    #[unsafe(super(NSView, NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermNoticeBody"]
    struct BodyView;

    impl BodyView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> Bool {
            Bool::YES
        }
    }
);

fn body_frame(mtm: MainThreadMarker, frame: NSRect) -> Retained<NSView> {
    let view: Retained<BodyView> = unsafe { msg_send![BodyView::alloc(mtm), initWithFrame: frame] };
    view.into_super()
}

struct Notice {
    panel: Retained<NoticeView>,
    /// 지금 글자·단추 묶음. 바뀌면 새 묶음이 떠오르고 이 묶음은 `fading` 으로 간다.
    body: Retained<NSView>,
    fading: Vec<(Retained<NSView>, Instant)>,
    badge: Retained<NSView>,
    /// 배지 안 진행 표시 — 받은 양이 늘면 그 자리에서 찬다.
    progress: Option<Retained<NSProgressIndicator>>,
    shown: Content,
    /// 단추 tag(차례) → 동작. 타깃은 약하게 걸리므로 여기서 쥔다.
    actions: Vec<Action>,
    targets: Vec<Retained<bus::UiTarget>>,
    /// 걷히는 중이면 다 걷힐 때.
    leaving: Option<Instant>,
}

thread_local! {
    static NOTICE: RefCell<Option<Notice>> = const { RefCell::new(None) };
}

fn mtm() -> MainThreadMarker {
    MainThreadMarker::new().expect("알림은 메인 스레드에서 그린다")
}

fn key(c: &Content) -> (String, std::mem::Discriminant<Badge>, Vec<&'static str>) {
    (c.title.clone(), std::mem::discriminant(&c.badge), c.buttons.iter().map(|b| b.0).collect())
}

fn duration(response: f32) -> f64 {
    // 임계감쇠 스프링이 99.5% 에 이르는 시간에 맞춘다(`motion::spring_done`).
    if crate::motion::reduced() { 0.0 } else { f64::from(response) * 1.18 }
}

/// 알림의 동작 — 앱이 버스로 받은 tag 를 넘긴다.
pub(crate) fn action_for(tag: u64) -> Option<Action> {
    if tag == DISMISS_TAG {
        return Some(Action::Dismiss);
    }
    NOTICE.with(|n| n.borrow().as_ref().and_then(|n| n.actions.get(tag as usize).copied()))
}

/// 이번 장면에 맞춘다. `rect` 는 알림이 설 자리(winit 뷰 좌표), `None` 이면 걷는다.
pub(crate) fn sync(window: &Window, icon: crate::app_general::Icon, next: Option<&Content>, slot: NSRect, bottom: bool) {
    let now = Instant::now();
    NOTICE.with(|cell| {
        let mut cell = cell.borrow_mut();
        if let Some(n) = cell.as_mut() {
            n.fading.retain(|(view, until)| {
                let keep = now < *until;
                if !keep {
                    host::detach(view);
                }
                keep
            });
            if n.leaving.is_some_and(|until| now >= until) {
                host::detach(&n.panel);
                *cell = None;
                focus::restore(window);
                return;
            }
        }
        match (cell.as_mut(), next) {
            (None, None) => {}
            (Some(n), None) => {
                if n.leaving.is_none() {
                    let d = duration(crate::motion::RESPONSE_SETTLE);
                    animate(d, || {
                        set_alpha(&n.panel, 0.0, true);
                        set_frame(&n.panel, outside(slot, bottom), true);
                    });
                    n.leaving = Some(now + Duration::from_secs_f64(d));
                }
            }
            (None, Some(content)) => {
                let Some((_, view)) = host::main_view(window) else { return };
                let n = build(content, slot, icon);
                set_frame(&n.panel, outside(slot, bottom), false);
                set_alpha(&n.panel, 0.0, false);
                host::attach(&view, &n.panel);
                animate(duration(crate::motion::RESPONSE_ENTER), || {
                    set_alpha(&n.panel, 1.0, true);
                    set_frame(&n.panel, slot, true);
                });
                *cell = Some(n);
            }
            (Some(n), Some(content)) => {
                if n.leaving.take().is_some() {
                    animate(duration(crate::motion::RESPONSE_ENTER), || {
                        set_alpha(&n.panel, 1.0, true);
                        set_frame(&n.panel, slot, true);
                    });
                } else {
                    set_frame(&n.panel, slot, false);
                }
                if key(&n.shown) != key(content) {
                    morph(n, content, now);
                } else if n.shown != *content {
                    refresh(n, content);
                }
            }
        }
    });
}

/// 창 가장자리 바깥 — 나타나기 전·걷힌 뒤 자리.
fn outside(slot: NSRect, bottom: bool) -> NSRect {
    let away = slot.size.height + 12.0;
    NSRect::new(NSPoint::new(slot.origin.x, if bottom { slot.origin.y + away } else { slot.origin.y - away }), slot.size)
}

/// 설정한 자리 — 앱 좌표의 창 크기와 제목줄 높이에서 잰다.
pub(crate) fn slot(win: (f32, f32), top: f32, spot: crate::pane_options::Spot) -> (f32, f32, f32, f32) {
    use crate::pane_options::Side;
    let w = (MAX_W as f32).min((win.0 - 24.0).max(240.0));
    let x = match spot.side {
        Side::Left => 12.0,
        Side::Center => ((win.0 - w) / 2.0).round(),
        Side::Right => win.0 - w - 12.0,
    };
    (x, if spot.bottom { win.1 - H as f32 - 12.0 } else { top + 8.0 }, w, H as f32)
}

fn animate(seconds: f64, change: impl FnOnce()) {
    NSAnimationContext::beginGrouping();
    let context = NSAnimationContext::currentContext();
    context.setDuration(seconds);
    change();
    NSAnimationContext::endGrouping();
}

fn proxy(view: &NSView, animated: bool) -> Retained<AnyObject> {
    if animated {
        unsafe { msg_send![view, animator] }
    } else {
        unsafe { Retained::retain(view as *const NSView as *mut AnyObject).expect("살아 있는 뷰") }
    }
}

fn set_alpha(view: &NSView, alpha: f64, animated: bool) {
    let target = proxy(view, animated);
    let _: () = unsafe { msg_send![&*target, setAlphaValue: alpha] };
}

fn set_frame(view: &NSView, frame: NSRect, animated: bool) {
    let target = proxy(view, animated);
    let _: () = unsafe { msg_send![&*target, setFrame: frame] };
}

fn round(view: &NSView, radius: f64, color: Option<&NSColor>) {
    view.setWantsLayer(true);
    unsafe {
        let layer: *mut AnyObject = msg_send![view, layer];
        if layer.is_null() {
            return;
        }
        let _: () = msg_send![layer, setCornerRadius: radius];
        let _: () = msg_send![layer, setMasksToBounds: Bool::YES];
        if let Some(color) = color {
            let cg: *mut std::ffi::c_void = msg_send![color, CGColor];
            let _: () = msg_send![layer, setBackgroundColor: cg];
        }
    }
}

/// 판 가장자리 — 같은 재질이 창 바탕과 비슷해 떠 있는 판으로 읽히게 얇은 테를 두른다.
fn edge(view: &NSView) {
    unsafe {
        let layer: *mut AnyObject = msg_send![view, layer];
        if layer.is_null() {
            return;
        }
        let cg: *mut std::ffi::c_void = msg_send![&*NSColor::separatorColor(), CGColor];
        let _: () = msg_send![layer, setBorderColor: cg];
        let _: () = msg_send![layer, setBorderWidth: 1.0f64];
    }
}

fn build(content: &Content, slot: NSRect, icon: crate::app_general::Icon) -> Notice {
    let mtm = mtm();
    let panel = NoticeView::alloc(mtm).set_ivars(Cell::new(0.0));
    let panel: Retained<NoticeView> = unsafe { msg_send![super(panel), initWithFrame: slot] };
    panel.setMaterial(NSVisualEffectMaterial::Popover);
    panel.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
    panel.setState(NSVisualEffectState::Active);
    round(&panel, H / 2.0, None);
    edge(&panel);
    let icon = app_icon(icon, mtm);
    icon.setFrame(NSRect::new(NSPoint::new(14.0, (H - ICON) / 2.0), NSSize::new(ICON, ICON)));
    panel.addSubview(&icon);
    let (badge, progress) = badge_view(content.badge, mtm);
    place_badge(&badge);
    panel.addSubview(&badge);
    let close_target = bus::target(bus::Owner::Update, DISMISS_TAG);
    let close = symbol_button("xmark", "알림 닫기", &close_target, mtm);
    close.setFrame(NSRect::new(NSPoint::new(slot.size.width - 12.0 - 22.0, (H - 22.0) / 2.0), NSSize::new(22.0, 22.0)));
    unsafe { msg_send![&*close, setAutoresizingMask: 1usize] } // NSViewMinXMargin — 폭이 바뀌어도 오른쪽에 붙는다.
    panel.addSubview(&close);
    let mut targets = vec![close_target];
    let (body, actions) = body_view(content, slot.size.width, &mut targets, mtm);
    panel.addSubview(&body);
    Notice { panel, body, fading: Vec::new(), badge, progress, shown: content.clone(), actions, targets, leaving: None }
}

/// 사용자가 고른 앱 아이콘 — 개발 실행의 Dock 그림(빈 폴더)이 아니라 앱이 가진 그림이다.
fn app_icon(icon: crate::app_general::Icon, mtm: MainThreadMarker) -> Retained<NSImageView> {
    match icon.ns_image(crate::theme::accent()) {
        Some(image) => NSImageView::imageViewWithImage(&image, mtm),
        None => NSImageView::new(mtm),
    }
}

fn symbol(name: &str) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)
}

fn symbol_button(name: &str, label: &str, target: &bus::UiTarget, mtm: MainThreadMarker) -> Retained<NSButton> {
    let image = symbol(name).unwrap_or_else(|| NSImage::new());
    let button = unsafe { NSButton::buttonWithImage_target_action(&image, Some(target), Some(bus::action()), mtm) };
    button.setBordered(false);
    button.setToolTip(Some(&NSString::from_str(label)));
    button.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    button
}

/// 아이콘 오른쪽 아래 동그라미 — 지름은 아이콘의 절반, 테는 판 색으로 오려 낸 듯.
fn badge_view(badge: Badge, mtm: MainThreadMarker) -> (Retained<NSView>, Option<Retained<NSProgressIndicator>>) {
    let d = (ICON / 2.0).round();
    let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(d, d)));
    let fill = match badge {
        Badge::Done => NSColor::systemGreenColor(),
        Badge::Found | Badge::Ready | Badge::Phone | Badge::Computer => super::look::accent(),
        Badge::Alert => NSColor::systemOrangeColor(),
        Badge::Spin | Badge::Fill(_) | Badge::Hidden => NSColor::windowBackgroundColor(),
    };
    round(&view, d / 2.0, Some(&fill));
    let inner = NSRect::new(NSPoint::new(1.0, 1.0), NSSize::new(d - 2.0, d - 2.0));
    let mut held = None;
    match badge {
        Badge::Spin | Badge::Fill(_) => {
            let progress = NSProgressIndicator::initWithFrame(NSProgressIndicator::alloc(mtm), inner);
            progress.setStyle(NSProgressIndicatorStyle::Spinning);
            progress.setControlSize(NSControlSize::Mini);
            if let Badge::Fill(p) = badge {
                // 끝을 아는 진행은 같은 동그라미가 시계 방향으로 찬다.
                progress.setIndeterminate(false);
                progress.setMinValue(0.0);
                progress.setMaxValue(1.0);
                progress.setDoubleValue(f64::from(p));
            } else {
                progress.setIndeterminate(true);
                if !crate::motion::reduced() {
                    unsafe { progress.startAnimation(None) };
                }
            }
            view.addSubview(&progress);
            held = Some(progress);
        }
        Badge::Hidden => view.setHidden(true),
        _ => {
            let name = match badge {
                Badge::Done => "checkmark",
                Badge::Found => "arrow.down",
                Badge::Ready => "arrow.clockwise",
                Badge::Phone => "iphone",
                Badge::Computer => "desktopcomputer",
                _ => "exclamationmark",
            };
            let glyph = NSImageView::new(mtm);
            glyph.setImage(symbol(name).as_deref());
            glyph.setContentTintColor(Some(&NSColor::whiteColor()));
            glyph.setFrame(NSRect::new(NSPoint::new(2.5, 2.5), NSSize::new(d - 5.0, d - 5.0)));
            view.addSubview(&glyph);
        }
    }
    (view, held)
}

fn place_badge(badge: &NSView) {
    let d = (ICON / 2.0).round();
    badge.setFrame(NSRect::new(NSPoint::new(14.0 + ICON - d + 2.0, (H - ICON) / 2.0 + ICON - d + 2.0), NSSize::new(d, d)));
}

fn label(text: &str, font: Retained<NSFont>, color: &NSColor, mtm: MainThreadMarker) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    field.setFont(Some(&font));
    field.setTextColor(Some(color));
    field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    field
}

/// 제목·설명 한 줄·단추 묶음. 단추 tag 는 차례이고 그 동작은 함께 돌려준다.
fn body_view(content: &Content, width: f64, targets: &mut Vec<Retained<bus::UiTarget>>, mtm: MainThreadMarker) -> (Retained<NSView>, Vec<Action>) {
    let left = 14.0 + ICON + 12.0;
    let right_edge = width - 12.0 - 22.0 - 8.0;
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, H));
    let body = body_frame(mtm, frame);
    unsafe { msg_send![&*body, setAutoresizingMask: 2usize] } // NSViewWidthSizable
    let mut x = right_edge;
    let mut actions = Vec::new();
    let last = content.buttons.len().saturating_sub(1);
    let mut buttons = Vec::new();
    for (i, (title, action)) in content.buttons.iter().enumerate() {
        let target = bus::target(bus::Owner::Update, i as u64);
        let button = unsafe {
            NSButton::buttonWithTitle_target_action(&NSString::from_str(title), Some(&target), Some(bus::action()), mtm)
        };
        button.setControlSize(NSControlSize::Small);
        button.setEnabled(!content.disabled);
        if i == last && (content.buttons.len() > 1 || matches!(action, Action::Relaunch | Action::Download)) {
            button.setBezelColor(Some(&super::look::accent()));
        }
        button.sizeToFit();
        buttons.push(button);
        actions.push(*action);
        targets.push(target);
    }
    for button in buttons.iter().rev() {
        let size = button.frame().size;
        x -= size.width;
        button.setFrame(NSRect::new(NSPoint::new(x, (H - size.height.max(BUTTON_H - 6.0)) / 2.0), size));
        unsafe { msg_send![&**button, setAutoresizingMask: 1usize] }
        body.addSubview(button);
        x -= 6.0;
    }
    let text_w = (x - 6.0 - left).max(60.0);
    let lines = usize::from(!content.body.is_empty());
    let top = (H - (17.0 + lines as f64 * 16.0)) / 2.0 - 1.0;
    let title = label(&content.title, NSFont::boldSystemFontOfSize(13.0), &NSColor::labelColor(), mtm);
    title.setFrame(NSRect::new(NSPoint::new(left, top), NSSize::new(text_w, 17.0)));
    body.addSubview(&title);
    if let Some(line) = content.body.first() {
        let color = if content.warn { NSColor::systemOrangeColor() } else { NSColor::secondaryLabelColor() };
        let sub = label(line, NSFont::systemFontOfSize(11.5), &color, mtm);
        sub.setFrame(NSRect::new(NSPoint::new(left, top + 18.0), NSSize::new(text_w, 15.0)));
        body.addSubview(&sub);
    }
    (body, actions)
}

/// 단계가 바뀌었다 — 새 묶음이 떠오르고 앞 묶음은 흐려진 뒤 걷힌다. 배지도 같은 박자로 바꾼다.
fn morph(n: &mut Notice, content: &Content, now: Instant) {
    let mtm = mtm();
    let into_busy = matches!(content.badge, Badge::Spin | Badge::Fill(_));
    let d = duration(if into_busy { crate::motion::RESPONSE_ENTER } else { crate::motion::RESPONSE_SETTLE });
    let width = n.panel.frame().size.width;
    let mut targets = vec![n.targets.remove(0)];
    let (body, actions) = body_view(content, width, &mut targets, mtm);
    set_alpha(&body, 0.0, false);
    n.panel.addSubview(&body);
    let old = std::mem::replace(&mut n.body, body);
    let badge_changed = std::mem::discriminant(&n.shown.badge) != std::mem::discriminant(&content.badge);
    let old_badge = badge_changed.then(|| {
        let (badge, progress) = badge_view(content.badge, mtm);
        place_badge(&badge);
        set_alpha(&badge, 0.0, false);
        n.panel.addSubview(&badge);
        n.progress = progress;
        std::mem::replace(&mut n.badge, badge)
    });
    // 바쁜 쪽으로 갈 때 배지는 먼저 바뀐다(Rex 실측 100ms).
    let badge_d = if into_busy && !crate::motion::reduced() { 0.1 } else { d };
    animate(d, || {
        set_alpha(&old, 0.0, true);
        set_alpha(&n.body, 1.0, true);
    });
    if let Some(old_badge) = old_badge {
        animate(badge_d, || {
            set_alpha(&old_badge, 0.0, true);
            set_alpha(&n.badge, 1.0, true);
        });
        n.fading.push((old_badge, now + Duration::from_secs_f64(badge_d)));
    }
    n.fading.push((old, now + Duration::from_secs_f64(d)));
    n.actions = actions;
    n.targets = targets;
    n.shown = content.clone();
}

/// 같은 단계 안의 숫자(받은 양·차는 정도)만 바뀌었다 — 교차 없이 그 자리에서 고친다.
fn refresh(n: &mut Notice, content: &Content) {
    if let (Badge::Fill(p), Some(progress)) = (content.badge, n.progress.as_ref()) {
        progress.setDoubleValue(f64::from(p));
    }
    if n.shown.body.first() != content.body.first() {
        let mut targets = vec![n.targets.remove(0)];
        let width = n.panel.frame().size.width;
        let (body, actions) = body_view(content, width, &mut targets, mtm());
        n.panel.replaceSubview_with(&n.body, &body);
        n.body = body;
        n.actions = actions;
        n.targets = targets;
    }
    n.shown = content.clone();
}

impl crate::App {
    /// 알림의 단추·닫기·위로 밀기.
    pub(crate) fn mac_update_event(&mut self, event: bus::Event) {
        if event.kind != bus::Kind::Action {
            return;
        }
        let Some(action) = action_for(event.tag) else { return };
        // 알림에서 누른 흐름은 끝까지 알림이 말한다.
        if !matches!(action, Action::Dismiss | Action::Share(_) | Action::Join(_) | Action::Home(_)) {
            crate::update_card::set_asked();
        }
        self.update_card_act(action);
    }
}

#[cfg(test)]
mod slot_tests {
    use super::*;
    use crate::pane_options::Spot;

    #[test]
    fn every_spot_stays_inside_the_window_and_off_the_title_strip() {
        for win in [(1280.0, 760.0), (520.0, 400.0), (260.0, 300.0)] {
            for (spot, id, _) in Spot::NOTICE {
                let (x, y, w, h) = slot(win, 40.0, spot);
                assert!(x >= 0.0 && x + w <= win.0, "{id} {win:?}");
                assert!(y >= 40.0 && y + h <= win.1, "{id} {win:?}");
            }
        }
    }
}
