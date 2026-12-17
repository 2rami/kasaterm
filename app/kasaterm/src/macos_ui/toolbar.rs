//! 본창 통합 툴바(NSToolbar). 신호등 자리·창 끌기·두 번 눌러 확대는 AppKit 이 맡고,
//! 단추는 `bus` 로 앱에 돌아온다. 툴바 띠의 빈 자리는 AppKit 이 받으므로, 위에 탭을 둔 배치에서만
//! 탭 줄 자리를 winit 뷰로 돌려보내는 얇은 뷰(`Passthrough`)를 띠 위에 얹는다.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSImage, NSToolbar, NSToolbarDelegate, NSToolbarDisplayMode, NSToolbarFlexibleSpaceItemIdentifier,
    NSToolbarItem, NSToolbarItemIdentifier, NSView, NSWindow, NSWindowToolbarStyle,
};
use objc2_foundation::{NSArray, NSCopying, NSPoint, NSRect, NSSize, NSString};
use winit::window::Window;

use super::{bus, host};
use crate::App;
use crate::icon_tooltip::Tip;
use crate::shortcuts::Shortcut;

/// 툴바 띠에 놓는 단추. 순서가 곧 왼쪽부터의 자리다(사이에 늘어나는 빈칸 하나).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Sidebar,
    FileTree,
    Settings,
    Info,
}

const ITEMS: [Item; 4] = [Item::Sidebar, Item::FileTree, Item::Settings, Item::Info];

impl Item {
    fn id(self) -> &'static str {
        match self {
            Item::Sidebar => "kasaterm.sidebar",
            Item::FileTree => "kasaterm.file-tree",
            Item::Settings => "kasaterm.settings",
            Item::Info => "kasaterm.info",
        }
    }

    fn symbol(self) -> &'static str {
        match self {
            Item::Sidebar => "sidebar.left",
            Item::FileTree => "folder",
            Item::Settings => "gearshape",
            Item::Info => "sidebar.right",
        }
    }

    fn tag(self) -> u64 {
        self as u64
    }

    fn from_id(id: &str) -> Option<Self> {
        ITEMS.into_iter().find(|item| item.id() == id)
    }

    fn leading(self) -> bool {
        matches!(self, Item::Sidebar | Item::FileTree)
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and Delegate has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermToolbarDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSToolbarDelegate for Delegate {
        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn item(
            &self, _toolbar: &NSToolbar, identifier: &NSToolbarItemIdentifier, _inserted: bool,
        ) -> Option<Retained<NSToolbarItem>> {
            make_item(self.mtm(), identifier)
        }

        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn defaults(&self, _toolbar: &NSToolbar) -> Retained<NSArray<NSToolbarItemIdentifier>> {
            identifiers(&INITIAL.with(|initial| initial.borrow().clone()))
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn allowed(&self, _toolbar: &NSToolbar) -> Retained<NSArray<NSToolbarItemIdentifier>> {
            identifiers(&ITEMS)
        }
    }
);

define_class!(
    // SAFETY: NSView allows subclassing and Passthrough adds no state or Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermBandPassthrough"]
    struct Passthrough;

    impl Passthrough {
        /// The tab strip under the toolbar band is drawn by wgpu, so its clicks
        /// belong to the winit view rather than to the toolbar's flexible space.
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            passthrough_target(self, point)
        }
    }
);

fn passthrough_target(view: &Passthrough, point: NSPoint) -> Option<Retained<NSView>> {
    if view.isHidden() {
        return None;
    }
    // SAFETY: AppKit calls hitTest on the main thread while the view is in the window.
    let local = view.convertPoint_fromView(point, unsafe { view.superview() }.as_deref());
    let b = view.bounds();
    let inside = local.x >= b.origin.x
        && local.y >= b.origin.y
        && local.x < b.origin.x + b.size.width
        && local.y < b.origin.y + b.size.height;
    if !inside {
        return None;
    }
    view.window()?.contentView()
}

fn make_item(mtm: MainThreadMarker, identifier: &NSToolbarItemIdentifier) -> Option<Retained<NSToolbarItem>> {
    let item = Item::from_id(&identifier.to_string())?;
    let toolbar_item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), identifier);
    let tip = TIPS.with(|tips| tips.borrow()[item as usize].clone());
    let label = NSString::from_str(&tip);
    toolbar_item.setLabel(&label);
    toolbar_item.setToolTip(Some(&label));
    toolbar_item.setImage(
        NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(item.symbol()), Some(&label))
            .as_deref(),
    );
    toolbar_item.setBordered(true);
    TARGETS.with(|targets| {
        let targets = targets.borrow();
        let target = targets.get(item as usize)?;
        // SAFETY: TARGETS keeps every target alive as long as the toolbar.
        unsafe {
            toolbar_item.setTarget(Some(target));
            toolbar_item.setAction(Some(bus::action()));
        }
        Some(())
    })?;
    Some(toolbar_item)
}

fn identifiers(items: &[Item]) -> Retained<NSArray<NSToolbarItemIdentifier>> {
    let mut ids: Vec<Retained<NSString>> = Vec::with_capacity(items.len() + 1);
    let mut spaced = false;
    for item in items {
        if !item.leading() && !spaced {
            // SAFETY: AppKit's constant is a static NSString.
            ids.push(unsafe { NSToolbarFlexibleSpaceItemIdentifier }.copy());
            spaced = true;
        }
        ids.push(NSString::from_str(item.id()));
    }
    if !spaced {
        // SAFETY: AppKit's constant is a static NSString.
        ids.push(unsafe { NSToolbarFlexibleSpaceItemIdentifier }.copy());
    }
    NSArray::from_retained_slice(&ids)
}

/// Where AppKit placed each button, in winit view points (top-left origin).
#[derive(Clone, Copy, Default)]
struct Placed {
    rects: [Option<(f64, f64, f64, f64)>; 4],
}

struct State {
    window: Retained<NSWindow>,
    view: Retained<NSView>,
    toolbar: Retained<NSToolbar>,
    _delegate: Retained<Delegate>,
    passthrough: Retained<Passthrough>,
    shown: Vec<Item>,
    placed: Placed,
    /// Window width, band and item set the placement was measured for.
    placed_for: Option<(i64, i64, Vec<Item>)>,
    band: f64,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static TARGETS: RefCell<Vec<Retained<bus::UiTarget>>> = const { RefCell::new(Vec::new()) };
    static TIPS: RefCell<[String; 4]> = RefCell::new(Default::default());
    static INITIAL: RefCell<Vec<Item>> = const { RefCell::new(Vec::new()) };
}

/// Height of a unified toolbar window's band before AppKit reports one.
const DEFAULT_BAND: f64 = 52.0;

impl App {
    fn mac_toolbar_items(&self) -> Vec<Item> {
        if self.lite {
            return Vec::new();
        }
        let mut items = Vec::with_capacity(4);
        if !self.tabs_on_top {
            items.push(Item::Sidebar);
        }
        items.push(Item::FileTree);
        items.push(Item::Settings);
        items.push(Item::Info);
        items
    }

    fn mac_toolbar_tips(&self) -> [String; 4] {
        let sidebar = if self.sidebar_visible { "사이드바 접기" } else { "사이드바 열기" };
        let tree = if self.file_tree.visible { "파일 트리 닫기" } else { "파일 트리 열기" };
        let info = if self.git.col_visible { "정보 칼럼 닫기" } else { "정보 칼럼 열기" };
        [
            sidebar.to_string(),
            tree.to_string(),
            Tip::shortcut("설정 열기", Shortcut::Settings).text().into_owned(),
            info.to_string(),
        ]
    }

    /// 본창이 선 직후 한 번.
    pub(crate) fn install_mac_toolbar(&mut self, window: &Window) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let Some((ns_window, view)) = host::main_view(window) else { return };
        let Some(frame_view) = (unsafe { view.superview() }) else { return };
        TARGETS.with(|targets| {
            *targets.borrow_mut() = ITEMS.iter().map(|item| bus::target(bus::Owner::Chrome, item.tag())).collect();
        });
        TIPS.with(|tips| *tips.borrow_mut() = self.mac_toolbar_tips());
        let shown = self.mac_toolbar_items();
        INITIAL.with(|initial| *initial.borrow_mut() = shown.clone());
        let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(mtm), init] };
        let toolbar = NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), &NSString::from_str("kasaterm.main"));
        toolbar.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        toolbar.setAllowsUserCustomization(false);
        toolbar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
        ns_window.setToolbar(Some(&toolbar));
        ns_window.setToolbarStyle(NSWindowToolbarStyle::Unified);
        let passthrough: Retained<Passthrough> = unsafe { msg_send![Passthrough::alloc(mtm), init] };
        passthrough.setHidden(true);
        // Added last so it sits above the titlebar views in hit-test order.
        frame_view.addSubview(&passthrough);
        STATE.with(|state| {
            *state.borrow_mut() = Some(State {
                window: ns_window,
                view,
                toolbar,
                _delegate: delegate,
                passthrough,
                shown,
                placed: Placed::default(),
                placed_for: None,
                band: DEFAULT_BAND,
            });
        });
        self.sync_mac_toolbar();
    }

    /// 매 장면 앞에 부른다. 단추 묶음·툴팁·띠 높이·단추 자리를 지금 상태에 맞춘다 — 바뀐 것이 없으면 값 비교뿐이다.
    pub(crate) fn sync_mac_toolbar(&mut self) {
        let shown = self.mac_toolbar_items();
        let tips = self.mac_toolbar_tips();
        let zoom = f64::from(self.ui_zoom.max(0.1));
        let tabs_on_top = self.tabs_on_top;
        let relayout = STATE.with(|state| {
            let mut state = state.borrow_mut();
            let Some(state) = state.as_mut() else { return false };
            if state.shown != shown {
                // Rebuild in order: AppKit packs the flexible space between the two groups.
                while state.toolbar.items().count() > 0 {
                    state.toolbar.removeItemAtIndex(0);
                }
                let ids = identifiers(&shown);
                for (index, id) in ids.iter().enumerate() {
                    state.toolbar.insertItemWithItemIdentifier_atIndex(&id, index as isize);
                }
                state.shown = shown.clone();
                state.placed_for = None;
            }
            let changed_tips = TIPS.with(|current| {
                let mut current = current.borrow_mut();
                let changed: Vec<usize> = (0..4).filter(|&i| current[i] != tips[i]).collect();
                *current = tips.clone();
                changed
            });
            if !changed_tips.is_empty() {
                for item in state.toolbar.items().iter() {
                    let Some(kind) = Item::from_id(&item.itemIdentifier().to_string()) else { continue };
                    if changed_tips.contains(&(kind as usize)) {
                        let label = NSString::from_str(&tips[kind as usize]);
                        item.setLabel(&label);
                        item.setToolTip(Some(&label));
                    }
                }
            }
            let height = state.view.frame().size.height;
            let band = (height - state.window.contentLayoutRect().size.height).max(0.0);
            if band > 1.0 {
                state.band = band;
            }
            let width = state.view.frame().size.width;
            let key = (width.round() as i64, state.band.round() as i64, state.shown.clone());
            if state.placed_for.as_ref() != Some(&key) {
                if !state.toolbar.isVisible() {
                    // 사람이 툴바를 숨기면 띠는 보통 제목줄이 되고 단추가 없다 — 앱의 예전 셈으로 물러난다.
                    state.placed = Placed::default();
                    state.placed_for = Some(key);
                } else if let Some(placed) = measure(&state.view) {
                    state.placed = placed;
                    state.placed_for = Some(key);
                }
            }
            place_passthrough(state, tabs_on_top);
            crate::set_title_h((state.band / zoom) as f32)
        });
        if relayout && self.window.is_some() {
            let (cols, rows) = self.window_cells();
            self.resize_backend(cols, rows);
            self.chrome_dirty = true;
        }
    }

    /// AppKit 이 놓은 단추 자리(앱 단위). 아직 못 쟀으면 `None` — 부르는 쪽은 자기 셈으로 물러난다.
    pub(crate) fn mac_toolbar_rect(&self, item: Item) -> Option<(f32, f32, f32, f32)> {
        let zoom = f64::from(self.ui_zoom.max(0.1));
        STATE.with(|state| {
            let state = state.borrow();
            let (x, y, w, h) = state.as_ref()?.placed.rects[item as usize]?;
            Some(((x / zoom) as f32, (y / zoom) as f32, (w / zoom) as f32, (h / zoom) as f32))
        })
    }

    pub(crate) fn mac_chrome_event(&mut self, event: bus::Event, event_loop: &winit::event_loop::ActiveEventLoop) {
        if event.kind != bus::Kind::Action {
            return;
        }
        match ITEMS.into_iter().find(|item| item.tag() == event.tag) {
            Some(Item::Sidebar) => self.toggle_sidebar(),
            Some(Item::FileTree) => self.toggle_file_tree(),
            Some(Item::Settings) => {
                self.open_settings_window(event_loop, None, None);
            }
            Some(Item::Info) => self.toggle_git_col(),
            None => return,
        }
        self.chrome_dirty = true;
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
    }
}

/// Reads where AppKit laid out each button. The viewers are private views, so
/// only public NSView geometry and the `item` accessor (checked first) are used.
fn measure(view: &NSView) -> Option<Placed> {
    let frame_view = unsafe { view.superview() }?;
    let mut placed = Placed::default();
    let mut found = false;
    let mut stack: Vec<Retained<NSView>> = vec![frame_view];
    while let Some(node) = stack.pop() {
        for child in node.subviews().iter() {
            stack.push(child.clone());
        }
        let object: &AnyObject = &node;
        let responds: bool = unsafe { msg_send![object, respondsToSelector: sel!(item)] };
        if !responds || !object.class().name().to_string_lossy().contains("ToolbarItemViewer") {
            continue;
        }
        let item: Option<Retained<NSToolbarItem>> = unsafe { msg_send![object, item] };
        let Some(kind) = item.and_then(|item| Item::from_id(&item.itemIdentifier().to_string())) else { continue };
        let r: NSRect = node.convertRect_toView(node.bounds(), Some(view));
        if r.size.width > 0.0 {
            placed.rects[kind as usize] = Some((r.origin.x, r.origin.y, r.size.width, r.size.height));
            found = true;
        }
    }
    found.then_some(placed)
}

/// With tabs on top, the band between the two button groups goes back to the
/// winit view so the tabs (and dragging the window from between them) keep working.
fn place_passthrough(state: &State, tabs_on_top: bool) {
    let Some(frame_view) = (unsafe { state.view.superview() }) else { return };
    if !tabs_on_top {
        if !state.passthrough.isHidden() {
            state.passthrough.setHidden(true);
        }
        return;
    }
    let width = state.view.frame().size.width;
    let left = ITEMS
        .iter()
        .filter(|item| item.leading())
        .filter_map(|item| state.placed.rects[*item as usize])
        .map(|(x, _, w, _)| x + w)
        .fold(80.0_f64, f64::max);
    let right = ITEMS
        .iter()
        .filter(|item| !item.leading())
        .filter_map(|item| state.placed.rects[*item as usize])
        .map(|(x, ..)| x)
        .fold(width, f64::min);
    let strip = NSRect::new(NSPoint::new(left + 4.0, 0.0), NSSize::new((right - left - 8.0).max(0.0), state.band));
    let frame = frame_view.convertRect_fromView(strip, Some(&state.view));
    if state.passthrough.frame() != frame {
        state.passthrough.setFrame(frame);
    }
    if state.passthrough.isHidden() {
        state.passthrough.setHidden(false);
    }
}
