//! 앱 툴팁을 맥에서 시스템 툴팁으로 띄운다. 그리는 쪽은 프레임마다 툴팁 자리(`IconTooltips`)를 모으기만 하고,
//! 창을 그린 뒤 `sync` 가 그 창 뷰의 툴팁 사각형으로 건다. 묶음이 바뀔 때만 다시 건다 — 매 프레임 다시 걸면
//! AppKit 이 머문 시간을 처음부터 다시 재서 툴팁이 영영 뜨지 않는다.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSToolTipTag, NSView};
use objc2_foundation::{NSPoint, NSString};
use winit::window::Window;

type Rect = (f32, f32, f32, f32);

/// 자리 없이 글만 온 툴팁(디스크 카드·사이드바 줄 등)을 걸 커서 둘레.
const HOVER_BOX: (f32, f32) = (80.0, 40.0);

pub(crate) struct OwnerIvars {
    texts: RefCell<Vec<String>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermTipOwner"]
    #[ivars = OwnerIvars]
    pub(crate) struct TipOwner;

    impl TipOwner {
        #[unsafe(method(view:stringForToolTip:point:userData:))]
        fn string_for(&self, _view: &NSView, _tag: NSToolTipTag, _point: NSPoint, data: *mut c_void) -> *mut NSString {
            let texts = self.ivars().texts.borrow();
            let text = NSString::from_str(texts.get(data as usize).map(String::as_str).unwrap_or(""));
            Retained::autorelease_return(text)
        }
    }
);

impl TipOwner {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(OwnerIvars { texts: RefCell::new(Vec::new()) });
        unsafe { msg_send![super(this), init] }
    }
}

struct Registered {
    owner: Retained<TipOwner>,
    tips: Vec<(Rect, String)>,
    hover: Option<(Rect, String)>,
}

thread_local! {
    static VIEWS: RefCell<HashMap<usize, Registered>> = RefCell::new(HashMap::new());
}

/// 그 창의 이번 프레임 툴팁 자리를 뷰에 건다. 창마다 그린 직후 한 번 부른다.
pub(crate) fn sync(window: &Window, gpu: &crate::gpu::GpuRenderer) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some((ns_window, view)) = super::host::main_view(window) else { return };
    let factor = f64::from(gpu.scale()) / window.scale_factor();
    let tips = &gpu.icon_tooltips;
    let mut want: Vec<(Rect, String)> = tips.regions().map(|(rect, text)| (rect, text.into_owned())).collect();
    VIEWS.with(|views| {
        let mut views = views.borrow_mut();
        let key = Retained::as_ptr(&view) as usize;
        let reg = views.entry(key).or_insert_with(|| Registered { owner: TipOwner::new(mtm), tips: Vec::new(), hover: None });
        // 글만 온 툴팁은 처음 뜬 커서 둘레에 고정한다 — 커서를 따라 사각형을 옮기면 묶음이 매번 바뀌어 안 뜬다.
        reg.hover = tips.hover().map(|((cx, cy), text)| {
            let rect = match &reg.hover {
                Some((rect, old)) if old == text => *rect,
                _ => (cx - HOVER_BOX.0 / 2.0, cy - HOVER_BOX.1 / 2.0, HOVER_BOX.0, HOVER_BOX.1),
            };
            (rect, text.to_string())
        });
        want.extend(reg.hover.clone());
        if reg.tips == want {
            return;
        }
        // 그리던 툴팁은 앱이 앞에 없어도 떴다 — 같게 둔다.
        ns_window.setAllowsToolTipsWhenApplicationIsInactive(true);
        view.removeAllToolTips();
        for (index, ((x, y, w, h), _)) in want.iter().enumerate() {
            let rect = super::host::view_rect(
                f64::from(*x) * factor,
                f64::from(*y) * factor,
                f64::from(*w) * factor,
                f64::from(*h) * factor,
            );
            unsafe {
                view.addToolTipRect_owner_userData(rect, &reg.owner, index as *mut c_void);
            }
        }
        *reg.owner.ivars().texts.borrow_mut() = want.iter().map(|(_, text)| text.clone()).collect();
        reg.tips = want;
    });
}

impl crate::App {
    pub(crate) fn mac_sync_tooltips(&self) {
        if let (Some(window), Some(gpu)) = (self.window.as_ref(), self.gpu.as_ref()) {
            sync(window, gpu);
        }
    }
}
