//! macOS Sparkle 자동 업데이트 FFI.
//!
//! Sparkle 은 objc2 바인딩이 없어 raw class lookup(`macos_open.rs` 와 같은 패턴)으로
//! 부른다. `build.rs` 링크 대신 런타임 `dlopen` 을 쓴다 — dev 빌드(`cargo run`)엔
//! Sparkle.framework 가 없어 dlopen 이 실패하고 graceful no-op(업데이터 없이 정상
//! 기동), `.app` 빌드(Contents/Frameworks/Sparkle.framework)에서만 활성화된다.
//!
//! 화면은 앱이 그린다 — 표준 창(SPUStandardUserDriver) 대신 사용자 드라이버(`KasatermUserDriver`)를 넘겨, Sparkle 이
//! 찾고·받고·풀고·설치하는 단계를 앱 안 새 버전 카드(`update_card.rs`)로 보이고 카드의 단추로 답한다. 피드 확인·EdDSA
//! 서명 확인·설치·다시 켜기는 그대로 Sparkle 몫이다.
//!
//! Sparkle 은 받은 버전을 종료 때 설치할 수 있으므로, 자동 받기와 다시 켜기는 앱 설정 「업데이트 자동 받기」의 동의를 따른다.
//! 표준 창일 때는 일반 앱이면 「앱이 다시 활성화될 때」까지
//! 창이 미뤄져 앱 안에 있는 사람에겐 끝내 안 뜨기도 했다(2026-10-02 리그 재현) — 카드는 늘 그 자리에 선다.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject, NSObjectProtocol};
use objc2::{define_class, msg_send, AllocAnyThread, ClassType, DefinedClass};
use objc2_foundation::{NSBundle, NSError, NSString, NSUserDefaults};

use crate::update_card::{self, Action, Stage};
use crate::version::{self, UpdatePolicy};

/// 켠 뒤 첫 확인까지. 창이 서고 세션이 돌아온 뒤에 카드가 서게 한다.
const FIRST_PROBE: Duration = Duration::from_secs(10);
/// 자동 받기를 켠 기기가 새 버전을 보는 사이. 한 시간이던 때는 앱이 새 버전을 모르는 채 최대 한 시간을 보내, 쉬고 있어도 다시 켜지 않았다.
const PROBE_EVERY: Duration = Duration::from_secs(600);
const PROBE_WHILE_BUSY: Duration = Duration::from_secs(30);
/// 찾았거나 받아 둔 버전이 사람이나 쉴 때를 기다리는 동안 더 새 버전을 보는 사이. Sparkle 은 답을 받을 때까지 다음 확인을
/// 열지 않아, 그대로 두면 다시 켠 뒤에야 더 새 버전을 알고 또 다시 켜야 한다.
const NEWER_EVERY: Duration = Duration::from_secs(600);
const RETRY_WHILE_BUSY: Duration = Duration::from_millis(250);

/// `SPUUserUpdateChoice`.
const CHOICE_SKIP: isize = 0;
const CHOICE_INSTALL: isize = 1;
const CHOICE_DISMISS: isize = 2;
/// `SPUUserUpdateStage` — 이미 받은 버전·설치 중인 버전은 받기를 건너뛴다.
const STAGE_DOWNLOADED: isize = 1;
const STAGE_INSTALLING: isize = 2;

static OWNER: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct RelaunchAttempt {
    retry: Option<block2::RcBlock<dyn Fn()>>,
    marker: Option<PathBuf>,
}

thread_local! {
    // Sparkle 의 드라이버 호출은 주 스레드에서 오고, 답(블록)은 사람이 카드를 누를 때 주 스레드에서 부른다.
    static CHOICE: RefCell<Option<block2::RcBlock<dyn Fn(isize)>>> = const { RefCell::new(None) };
    static CANCEL: RefCell<Option<block2::RcBlock<dyn Fn()>>> = const { RefCell::new(None) };
    static RELAUNCH: RefCell<Option<RelaunchAttempt>> = const { RefCell::new(None) };
    /// 받는 버전 — 진행 단계마다 같은 번호를 쓴다.
    static VERSION: RefCell<String> = const { RefCell::new(String::new()) };
    static GOT: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const std::ffi::c_void);
}

unsafe extern "C" {
    fn objc_getProtocol(name: *const std::ffi::c_char) -> *const std::ffi::c_void;
    fn class_addProtocol(cls: *const AnyClass, protocol: *const std::ffi::c_void) -> Bool;
}

pub(crate) fn owns_installation() -> bool { OWNER.load(Ordering::Acquire) }

/// 카드의 단추 — 쥐고 있던 Sparkle 의 답을 부른다. 답할 것이 없으면(이미 답했거나 알림뿐인 단계) 카드만 걷는다.
pub(crate) fn respond(action: Action) {
    let choice = |value: isize| CHOICE.with(|slot| slot.borrow_mut().take()).map(|reply| reply.call((value,))).is_some();
    let answered = match action {
        Action::Download => choice(CHOICE_INSTALL),
        Action::Relaunch => {
            request_relaunch();
            return;
        }
        Action::Skip => choice(CHOICE_SKIP),
        Action::Later => choice(CHOICE_DISMISS),
        Action::Cancel => CANCEL.with(|slot| slot.borrow_mut().take()).map(|cancel| cancel.call(())).is_some(),
        Action::Close => false,
        // 앱이 먼저 받아 처리한다(`App::update_card_act`) — Sparkle 에 답할 것이 없고 카드도 그대로 둔다.
        Action::RelaunchWhenIdle | Action::StopWaiting | Action::Check | Action::Dismiss | Action::Share(_) | Action::Join(_) | Action::Home(_) => return,
    };
    if !answered || matches!(action, Action::Skip | Action::Later | Action::Cancel) {
        update_card::post(None);
    }
}

/// 앱이 직접 읽어 온 피드의 최신 버전.
static NEWEST: Mutex<Option<String>> = Mutex::new(None);
static LOOKING: AtomicBool = AtomicBool::new(false);

fn look_at_feed(rig: Option<String>) {
    if LOOKING.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(move || {
        let parse = crate::win_sparkle::parse_appcast_version;
        let newest = match rig {
            Some(url) => version::read_feed(&url, "http", "8", parse),
            None => version::MAC_STABLE_FEEDS.fetch("8", parse),
        };
        if newest.is_some() {
            update_card::mark_checked();
        }
        if let Ok(mut slot) = NEWEST.lock() {
            *slot = newest;
        }
        LOOKING.store(false, Ordering::Release);
    });
}

/// 쥐고 있던 버전을 내려놓는다. 받아 둔 것은 `SKIP` 이라야 설치 예약까지 거둔다 — `DISMISS` 면 끌 때 옛 버전이 깔리고,
/// 다음 확인도 새 버전 대신 그것을 다시 내민다.
fn let_go(stage: &Stage) -> bool {
    let answer = if matches!(stage, Stage::Ready { .. }) { CHOICE_SKIP } else { CHOICE_DISMISS };
    let Some(reply) = CHOICE.with(|slot| slot.borrow_mut().take()) else { return false };
    reply.call((answer,));
    let asked = update_card::asked();
    update_card::post(None);
    if asked {
        update_card::set_asked();
    }
    true
}

fn request_relaunch() {
    let retry = RELAUNCH.with(|slot| {
        let attempt = slot.borrow();
        let attempt = attempt.as_ref()?;
        Some((attempt.retry.clone()?, attempt.marker.clone()))
    });
    if let Some((retry, marker)) = retry {
        if let Some(path) = marker {
            let _ = std::fs::write(path, "");
        }
        retry.call(());
    } else if let Some(reply) = CHOICE.with(|slot| slot.borrow_mut().take()) {
        RELAUNCH.with(|slot| { slot.borrow_mut().get_or_insert_with(RelaunchAttempt::default); });
        reply.call((CHOICE_INSTALL,));
    }
}

fn clear_relaunch_attempt() -> bool {
    let Some(attempt) = RELAUNCH.with(|slot| slot.borrow_mut().take()) else { return false };
    if let Some(path) = attempt.marker {
        let _ = std::fs::remove_file(path);
    }
    true
}

fn clear_responses() {
    CHOICE.with(|slot| slot.borrow_mut().take());
    CANCEL.with(|slot| slot.borrow_mut().take());
}

fn interrupted_relaunch(error: Option<&NSError>) {
    if clear_relaunch_attempt() {
        clear_responses();
        let message = error.map(error_text).unwrap_or_else(|| "다시 켜기가 중단됐어요. 업데이트를 다시 확인해 주세요.".into());
        eprintln!("[sparkle] relaunch interrupted: {message}");
        update_card::post(Some(Stage::Failed { message }));
    }
}

fn version() -> String { VERSION.with(|v| v.borrow().clone()) }

fn installed_app(exe: &Path, home: &Path, verification: bool) -> bool {
    !verification && (exe == home.join("Applications/kasaterm.app/Contents/MacOS/kasaterm")
        || exe == Path::new("/Applications/kasaterm.app/Contents/MacOS/kasaterm"))
}

/// 검증 리그 전용 피드(`docs/verify-app.md` 「업데이트 리그」). 루프백만 받는다 — 리그 번들은 시험 키를
/// 담아 그 키로 서명한 버전만 믿고, 설치된 앱은 이 값이 있어도 운영 키로 서명된 버전밖에 못 받는다.
fn rig_feed(value: Option<&str>) -> Option<String> {
    let feed = value?;
    let port = feed.strip_prefix("http://127.0.0.1:")?.split('/').next()?;
    port.parse::<u16>().ok()?;
    Some(feed.to_string())
}

/// 리그 전용 — Sparkle 창은 AppKit 이라 앱 캡처(wgpu 프레임)에 안 잡히고, 화면 녹화 권한 없이는 밖에서 찍을
/// 길도 없다. 제 창은 권한 없이 창 서버에서 뜰 수 있어(시트 포함) `KASATERM_UPDATE_RIG_SHOTS` 면 달라질
/// 때마다 PNG 로 남기고, `KASATERM_UPDATE_RIG_PRESS_MS` 면 그만큼 그대로인 창의 기본 단추(Return)를 누른다.
pub(crate) fn rig_watch_windows() {
    use std::hash::{Hash, Hasher};
    type CreateImage = unsafe extern "C" fn(objc2_foundation::NSRect, u32, u32, u32) -> *mut AnyObject;
    struct Seen { digest: u64, since: Instant, pressed: bool }
    thread_local! {
        static SEEN: RefCell<(Option<Instant>, std::collections::HashMap<isize, Seen>, u32)> =
            RefCell::new((None, std::collections::HashMap::new(), 0));
    }
    let shots = std::env::var_os("KASATERM_UPDATE_RIG_SHOTS").map(std::path::PathBuf::from);
    let press = std::env::var("KASATERM_UPDATE_RIG_PRESS_MS").ok().and_then(|v| v.parse().ok()).map(Duration::from_millis);
    if shots.is_none() && press.is_none() { return; }
    SEEN.with(|seen| unsafe {
        let mut seen = seen.borrow_mut();
        let now = Instant::now();
        if seen.0.is_some_and(|at| now < at) { return; }
        seen.0 = Some(now + Duration::from_millis(300));
        // SDK 에선 ScreenCaptureKit 로 밀려났지만 제 창 한 장은 이 함수가 권한 없이 뜬다.
        let symbol = libc::dlsym(libc::RTLD_DEFAULT, c"CGWindowListCreateImage".as_ptr());
        if symbol.is_null() { return; }
        let create: CreateImage = std::mem::transmute(symbol);
        let (Some(app_class), Some(dict_class), Some(rep_class)) = (AnyClass::get(c"NSApplication"),
            AnyClass::get(c"NSDictionary"), AnyClass::get(c"NSBitmapImageRep")) else { return };
        let app: *mut AnyObject = msg_send![app_class, sharedApplication];
        let windows: *mut AnyObject = msg_send![app, windows];
        let props: *mut AnyObject = msg_send![dict_class, dictionary];
        let count: usize = msg_send![windows, count];
        for i in 0..count {
            let window: *mut AnyObject = msg_send![windows, objectAtIndex: i];
            let visible: Bool = msg_send![window, isVisible];
            let content: *mut AnyObject = msg_send![window, contentView];
            if !visible.as_bool() || content.is_null() { continue; }
            if (*content).class().name().to_string_lossy().contains("Winit") { continue; }
            let number: isize = msg_send![window, windowNumber];
            let null_rect = objc2_foundation::NSRect::new(
                objc2_foundation::NSPoint::new(f64::INFINITY, f64::INFINITY), objc2_foundation::NSSize::new(0.0, 0.0));
            // kCGWindowListOptionIncludingWindow, kCGWindowImageBoundsIgnoreFraming
            let image = create(null_rect, 8, number as u32, 1);
            if image.is_null() { continue; }
            let rep: *mut AnyObject = msg_send![rep_class, alloc];
            let rep: Option<Retained<AnyObject>> = Retained::from_raw(msg_send![rep, initWithCGImage: image]);
            CFRelease(image.cast());
            let Some(rep) = rep else { continue };
            // NSBitmapImageFileTypePNG
            let data: *mut AnyObject = msg_send![&*rep, representationUsingType: 4usize, properties: props];
            if data.is_null() { continue; }
            let len: usize = msg_send![data, length];
            let bytes: *const u8 = msg_send![data, bytes];
            let png = std::slice::from_raw_parts(bytes, len);
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            png.hash(&mut hasher);
            let digest = hasher.finish();
            if seen.1.get(&number).is_none_or(|old| old.digest != digest) {
                seen.1.insert(number, Seen { digest, since: now, pressed: false });
                seen.2 += 1;
                if let Some(dir) = shots.as_ref() {
                    let _ = std::fs::write(dir.join(format!("{:03}-w{number}.png", seen.2)), png);
                }
                continue;
            }
            let Some(after) = press else { continue };
            let entry = seen.1.get_mut(&number).expect("방금 본 창");
            if entry.pressed || now.duration_since(entry.since) < after { continue; }
            let cell: *mut AnyObject = if crate::verification_run() {
                std::env::var("KASATERM_UPDATE_RIG_BUTTON").ok()
                    .map(|title| rig_button(content, &title)).unwrap_or_else(|| msg_send![window, defaultButtonCell])
            } else { msg_send![window, defaultButtonCell] };
            if cell.is_null() { continue; }
            entry.pressed = true;
            let nil: *mut AnyObject = std::ptr::null_mut();
            let _: () = msg_send![cell, performClick: nil];
            eprintln!("[update-rig] w{number} 기본 단추 누름");
        }
    });
}

unsafe fn rig_button(view: *mut AnyObject, title: &str) -> *mut AnyObject {
    if let Some(button) = AnyClass::get(c"NSButton") {
        let matches: Bool = unsafe { msg_send![view, isKindOfClass: button] };
        if matches.as_bool() {
            let label: *mut NSString = unsafe { msg_send![view, title] };
            if !label.is_null() && unsafe { &*label }.to_string() == title { return view; }
        }
    }
    let children: *mut AnyObject = unsafe { msg_send![view, subviews] };
    let count: usize = unsafe { msg_send![children, count] };
    for i in 0..count {
        let child: *mut AnyObject = unsafe { msg_send![children, objectAtIndex: i] };
        let found = unsafe { rig_button(child, title) };
        if !found.is_null() { return found; }
    }
    std::ptr::null_mut()
}

fn writable_install_parent(exe: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Some(parent) = exe.ancestors().nth(4) else { return false };
    let Ok(path) = std::ffi::CString::new(parent.as_os_str().as_bytes()) else { return false };
    unsafe { libc::access(path.as_ptr(), libc::W_OK | libc::X_OK) == 0 }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum FeedAttempt {
    #[default]
    Primary,
    PrimaryLoaded,
    Retry { manual: bool },
    Fallback,
}

struct Appcast {
    primary: Retained<NSString>,
    fallback: Option<Retained<NSString>>,
    attempt: Cell<FeedAttempt>,
}

impl Appcast {
    fn new(primary: &str, fallback: Option<&str>) -> Rc<Self> {
        Rc::new(Self {
            primary: NSString::from_str(primary),
            fallback: fallback.map(NSString::from_str),
            attempt: Cell::default(),
        })
    }

    fn url(&self) -> Retained<NSString> {
        if self.attempt.get() == FeedAttempt::Fallback {
            if let Some(url) = &self.fallback {
                return url.clone();
            }
        }
        self.primary.clone()
    }

    fn can_retry(&self, error: &NSError) -> bool {
        // Sparkle 2.9.3 uses SUDownloadError for both the feed and the archive.
        // After loading a feed or resuming a staged item, errors belong to that update.
        const SU_APPCAST_PARSE_ERROR: isize = 1000;
        const SU_APPCAST_ERROR: isize = 1002;
        const SU_DOWNLOAD_ERROR: isize = 2001;
        self.fallback.is_some()
            && self.attempt.get() == FeedAttempt::Primary
            && matches!(error.code(), SU_APPCAST_PARSE_ERROR | SU_APPCAST_ERROR | SU_DOWNLOAD_ERROR)
            && error.domain().to_string() == "SUSparkleErrorDomain"
    }

    fn loaded_update(&self) {
        if self.attempt.get() == FeedAttempt::Primary {
            self.attempt.set(FeedAttempt::PrimaryLoaded);
        }
    }

    fn complete(&self, manual: bool, error: Option<&NSError>) {
        let attempt = if error.is_some_and(|error| self.can_retry(error)) {
            FeedAttempt::Retry { manual }
        } else {
            FeedAttempt::Primary
        };
        self.attempt.set(attempt);
    }

    fn start_fallback(&self) -> Option<bool> {
        let FeedAttempt::Retry { manual } = self.attempt.get() else { return None };
        self.attempt.set(FeedAttempt::Fallback);
        Some(manual)
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "KasatermUpdateDelegate"]
    #[ivars = Rc<Appcast>]
    struct UpdateDelegate;

    unsafe impl NSObjectProtocol for UpdateDelegate {}

    impl UpdateDelegate {
        #[unsafe(method_id(feedURLStringForUpdater:))]
        fn feed_url(&self, _updater: &AnyObject) -> Retained<NSString> {
            self.ivars().url()
        }

        #[unsafe(method(updater:didFinishLoadingAppcast:))]
        fn loaded_appcast(&self, _updater: &AnyObject, _appcast: &AnyObject) {
            self.ivars().loaded_update();
            update_card::mark_checked();
        }

        #[unsafe(method(updater:didFindValidUpdate:))]
        fn found_update(&self, _updater: &AnyObject, _item: &AnyObject) {
            self.ivars().loaded_update();
        }

        #[unsafe(method(updaterWillRelaunchApplication:))]
        fn will_relaunch(&self, _updater: &AnyObject) {
            let marker = crate::update_notice::mark_relaunch();
            RELAUNCH.with(|slot| slot.borrow_mut().get_or_insert_with(RelaunchAttempt::default).marker = marker);
            eprintln!("[sparkle] requesting relaunch for {}", version());
        }

        #[unsafe(method(updater:didFinishUpdateCycleForUpdateCheck:error:))]
        fn cycle_finished(&self, _updater: &AnyObject, check: isize, error: Option<&NSError>) {
            // Sparkle can finish a cycle without asking the user driver to display an error.
            interrupted_relaunch(error);
            // SPUUpdateCheckUpdates is the user-initiated check.
            self.ivars().complete(check == 0, error);
        }
    }
);

impl UpdateDelegate {
    fn new(appcast: Rc<Appcast>) -> Retained<Self> {
        let delegate = Self::alloc().set_ivars(appcast);
        unsafe { msg_send![super(delegate), init] }
    }
}

/// 받은 버전의 표시 번호(`SUAppcastItem.displayVersionString`). 모르는 물건이면 빈 값.
unsafe fn item_version(item: &AnyObject) -> String {
    let responds: Bool = msg_send![item, respondsToSelector: objc2::sel!(displayVersionString)];
    if !responds.as_bool() { return String::new(); }
    let v: *mut NSString = msg_send![item, displayVersionString];
    if v.is_null() { String::new() } else { (*v).to_string() }
}

unsafe fn update_stage(state: &AnyObject) -> isize {
    let responds: Bool = msg_send![state, respondsToSelector: objc2::sel!(stage)];
    if responds.as_bool() { msg_send![state, stage] } else { 0 }
}

fn error_text(error: &NSError) -> String {
    let text = error.localizedDescription().to_string();
    if text.is_empty() { "업데이터가 까닭을 말하지 않았어요.".into() } else { text }
}

define_class!(
    /// `SPUUserDriver` — Sparkle 이 단계마다 부르는 화면. 런타임에 그 프로토콜을 단다(`init`).
    #[unsafe(super(NSObject))]
    #[name = "KasatermUserDriver"]
    #[ivars = Rc<Appcast>]
    struct UserDriver;

    unsafe impl NSObjectProtocol for UserDriver {}

    impl UserDriver {
        #[unsafe(method(showUpdatePermissionRequest:reply:))]
        fn permission(&self, _request: &AnyObject, reply: &block2::DynBlock<dyn Fn(*mut AnyObject)>) {
            // 수동은 Info.plist 가 자동 확인을 이미 정했고, 자동 받기는 이 프로세스에서만 끈다(`configure_session`).
            // 묻는 창을 띄우지 않고 확인만 켠 채 답한다 — 받기는 늘 사람이 카드에서 고른다.
            unsafe {
                let Some(cls) = AnyClass::get(c"SUUpdatePermissionResponse") else { return };
                let alloc: *mut AnyObject = msg_send![cls, alloc];
                let response: *mut AnyObject = msg_send![alloc, initWithAutomaticUpdateChecks: Bool::YES, sendSystemProfile: Bool::NO];
                reply.call((response,));
                let _ = Retained::from_raw(response);
            }
        }

        #[unsafe(method(showUserInitiatedUpdateCheckWithCancellation:))]
        fn checking(&self, cancellation: &block2::DynBlock<dyn Fn()>) {
            CANCEL.with(|slot| *slot.borrow_mut() = Some(cancellation.copy()));
            update_card::post(Some(Stage::Checking));
        }

        #[unsafe(method(showUpdateFoundWithAppcastItem:state:reply:))]
        fn found(&self, item: &AnyObject, state: &AnyObject, reply: &block2::DynBlock<dyn Fn(isize)>) {
            let (version, stage) = unsafe { (item_version(item), update_stage(state)) };
            if stage == STAGE_INSTALLING {
                eprintln!("[sparkle] staged update {version} is waiting for a relaunch choice");
            }
            VERSION.with(|v| *v.borrow_mut() = version.clone());
            CANCEL.with(|slot| slot.borrow_mut().take());
            CHOICE.with(|slot| *slot.borrow_mut() = Some(reply.copy()));
            update_card::post(Some(match stage {
                // A resumed installer still needs the reply before it can request app termination.
                STAGE_DOWNLOADED | STAGE_INSTALLING => Stage::Ready { version },
                _ => Stage::Found { version, note: None },
            }));
        }

        #[unsafe(method(showUpdateReleaseNotesWithDownloadData:))]
        fn notes(&self, _data: &AnyObject) {}

        #[unsafe(method(showUpdateReleaseNotesFailedToDownloadWithError:))]
        fn notes_failed(&self, _error: &NSError) {}

        #[unsafe(method(showUpdateNotFoundWithError:acknowledgement:))]
        fn not_found(&self, _error: &NSError, ack: &block2::DynBlock<dyn Fn()>) {
            CANCEL.with(|slot| slot.borrow_mut().take());
            update_card::post(Some(Stage::Latest));
            ack.call(());
        }

        #[unsafe(method(showUpdaterError:acknowledgement:))]
        fn failed(&self, error: &NSError, ack: &block2::DynBlock<dyn Fn()>) {
            clear_responses();
            clear_relaunch_attempt();
            if !self.ivars().can_retry(error) {
                let message = error_text(error);
                eprintln!("[sparkle] update failed: {message} ({})", error.code());
                update_card::post(Some(Stage::Failed { message }));
            }
            ack.call(());
        }

        #[unsafe(method(showDownloadInitiatedWithCancellation:))]
        fn download_started(&self, cancellation: &block2::DynBlock<dyn Fn()>) {
            CANCEL.with(|slot| *slot.borrow_mut() = Some(cancellation.copy()));
            GOT.with(|g| g.set((0, 0)));
            update_card::post(Some(Stage::Downloading { version: version(), got: 0, total: 0 }));
        }

        #[unsafe(method(showDownloadDidReceiveExpectedContentLength:))]
        fn download_length(&self, total: u64) {
            GOT.with(|g| g.set((g.get().0, total)));
            update_card::post(Some(Stage::Downloading { version: version(), got: 0, total }));
        }

        #[unsafe(method(showDownloadDidReceiveDataOfLength:))]
        fn download_data(&self, length: u64) {
            let (got, total) = GOT.with(|g| { let (got, total) = g.get(); g.set((got + length, total)); (got + length, total) });
            update_card::post(Some(Stage::Downloading { version: version(), got, total }));
        }

        #[unsafe(method(showDownloadDidStartExtractingUpdate))]
        fn extracting(&self) {
            CANCEL.with(|slot| slot.borrow_mut().take());
            update_card::post(Some(Stage::Preparing { version: version(), progress: 0.0 }));
        }

        #[unsafe(method(showExtractionReceivedProgress:))]
        fn extraction(&self, progress: f64) {
            update_card::post(Some(Stage::Preparing { version: version(), progress: progress.clamp(0.0, 1.0) }));
        }

        #[unsafe(method(showReadyToInstallAndRelaunch:))]
        fn ready(&self, reply: &block2::DynBlock<dyn Fn(isize)>) {
            CHOICE.with(|slot| *slot.borrow_mut() = Some(reply.copy()));
            update_card::post(Some(Stage::Ready { version: version() }));
        }

        #[unsafe(method(showInstallingUpdateWithApplicationTerminated:retryTerminatingApplication:))]
        fn installing(&self, terminated: Bool, retry: &block2::DynBlock<dyn Fn()>) {
            clear_responses();
            let terminated = terminated.as_bool();
            RELAUNCH.with(|slot| {
                let mut slot = slot.borrow_mut();
                slot.get_or_insert_with(RelaunchAttempt::default).retry = (!terminated).then(|| retry.copy());
            });
            update_card::post(Some(if terminated {
                Stage::Installing { version: version() }
            } else {
                // A delayed or denied quit need not produce any further Sparkle callback.
                Stage::RestartPending { version: version() }
            }));
        }

        #[unsafe(method(showUpdateInstalledAndRelaunched:acknowledgement:))]
        fn installed(&self, _relaunched: Bool, ack: &block2::DynBlock<dyn Fn()>) {
            clear_relaunch_attempt();
            update_card::post(Some(Stage::Installed { version: crate::version::CURRENT.to_string() }));
            ack.call(());
        }

        #[unsafe(method(showUpdateInFocus))]
        fn in_focus(&self) {
            let waiting = RELAUNCH.with(|slot| slot.borrow().as_ref().is_some_and(|attempt| attempt.retry.is_some()));
            if waiting && update_card::current().is_none() {
                update_card::post(Some(Stage::RestartPending { version: version() }));
            }
        }

        #[unsafe(method(dismissUpdateInstallation))]
        fn dismiss(&self) {
            clear_responses();
            interrupted_relaunch(None);
            // 알리기만 하는 카드(최신·실패·바뀜)는 제 시간에 걷힌다 — 세션이 끝났다고 바로 지우지 않는다.
            if !matches!(update_card::current(), Some(Stage::Latest | Stage::Failed { .. } | Stage::Installed { .. })) {
                update_card::post(None);
            }
        }
    }
);

impl UserDriver {
    fn new(appcast: Rc<Appcast>) -> Retained<Self> {
        let driver = Self::alloc().set_ivars(appcast);
        unsafe { msg_send![super(driver), init] }
    }
}

pub(crate) struct Updater {
    updater: Retained<AnyObject>,
    // Sparkle only holds weak delegate references.
    _driver: Retained<UserDriver>,
    delegate: Retained<UpdateDelegate>,
    /// 10분마다 확인해 묻지 않고 받고 쉴 때 다시 켠다. 꺼져 있으면 Info.plist 의 하루 주기에 받기는 사람이 고른다.
    automatic: bool,
    next_probe: Cell<Instant>,
    /// 기다리는 버전이 있을 때 피드를 다시 볼 때.
    next_look: Cell<Instant>,
    /// 내려놓은 뒤 Sparkle 이 그 흐름을 접으면 새로 확인할 때.
    recheck: Cell<Option<Instant>>,
    /// 마지막으로 갈아탄 버전.
    traded: RefCell<String>,
    rig: Option<String>,
}

/// 이 프로세스에만 거는 값이다. 자동 받기를 꺼도 사용자 설정에 남지 않는다. 확인 예약은 `tick` 이
/// 하고, 자동 확인이 꺼져 있으면 Sparkle 은 자동 받기도 끈다(`allowsAutomaticUpdates`) — 표준 창의
/// 「앞으로 자동으로 받기」 칸도 그래서 숨는다. 예전 버전이 기기 설정에 남긴 자동 받기 값도 여기서 덮는다.
unsafe fn configure_session(defaults: &NSUserDefaults) -> Option<()> {
    let domain = NSString::from_str("NSArgumentDomain");
    let existing: *mut AnyObject = msg_send![defaults, volatileDomainForName: &*domain];
    let copy: *mut AnyObject = msg_send![existing, mutableCopy];
    let values = Retained::from_raw(copy)?;
    let number = AnyClass::get(c"NSNumber")?;
    for key in ["SUEnableAutomaticChecks", "SUAutomaticallyUpdate"] {
        let value: *mut AnyObject = msg_send![number, numberWithBool: Bool::NO];
        let key = NSString::from_str(key);
        let _: () = msg_send![&*values, setObject: value, forKey: &*key];
    }
    let _: () = msg_send![defaults, setVolatileDomain: &*values, forName: &*domain];
    Some(())
}

/// Sparkle.framework 를 dlopen 해 앱 드라이버를 단 `SPUUpdater` 를 만든다. 반환된 값은 App 에 **보관해야 한다** —
/// 드롭되면 updater 가 정지한다. framework 가 없으면(dev 빌드) `None`.
pub(crate) fn init() -> Option<Updater> {
    let exe = std::env::current_exe().ok()?;
    let home = kasa_socket::home_dir()?;
    let isolated = crate::verification_run() || crate::version::isolated_environment(|key| std::env::var_os(key).is_some());
    let rig = rig_feed(std::env::var("KASATERM_UPDATE_RIG_FEED").ok().as_deref());
    if rig.is_none() && !installed_app(&exe, &home, isolated) { return None; }
    let (policy, appcast) = if let Some(rig) = &rig {
        (UpdatePolicy::resolve(&crate::socket::read_settings()), Appcast::new(rig, None))
    } else {
        let urls = version::MAC_STABLE_FEEDS;
        (version::update_policy(), Appcast::new(urls.primary, Some(urls.fallback)))
    };
    // 스스로 갈아 끼우려면 설치 폴더에 쓸 수 있어야 한다. 못 쓰면 업데이터를 빼지 않고 사람이 받는 길로 둔다.
    let automatic = policy.automatic && writable_install_parent(&exe);
    unsafe {
        // .app/Contents/Frameworks/Sparkle.framework/Versions/B/Sparkle 를 dlopen 해
        // Objective-C 클래스를 런타임에 등록한다. privateFrameworksPath = Contents/Frameworks.
        let fw_dir = NSBundle::mainBundle().privateFrameworksPath()?;
        let dylib = format!("{fw_dir}/Sparkle.framework/Versions/B/Sparkle");
        let c = std::ffi::CString::new(dylib).ok()?;
        if libc::dlopen(c.as_ptr(), libc::RTLD_NOW).is_null() {
            return None; // dev 빌드 — framework 미번들. graceful no-op.
        }
        let cls = AnyClass::get(c"SPUUpdater")?;
        let driver = UserDriver::new(appcast.clone());
        let protocol = objc_getProtocol(c"SPUUserDriver".as_ptr());
        if !protocol.is_null() {
            let _ = class_addProtocol(UserDriver::class(), protocol);
        }
        let delegate = UpdateDelegate::new(appcast);
        if automatic { configure_session(&NSUserDefaults::standardUserDefaults())?; }
        let bundle = NSBundle::mainBundle();
        let alloc: *mut AnyObject = msg_send![cls, alloc];
        if alloc.is_null() { return None; }
        let obj: *mut AnyObject = msg_send![
            alloc,
            initWithHostBundle: &*bundle,
            applicationBundle: &*bundle,
            userDriver: &*driver,
            delegate: &*delegate,
        ];
        let updater = Retained::from_raw(obj)?;
        let mut error: *mut NSError = std::ptr::null_mut();
        let started: Bool = msg_send![&*updater, startUpdater: &mut error];
        if !started.as_bool() { return None; }
        if automatic {
            // Selecting a single writer before the first update cycle also
            // covers a local dist build that finishes after Sparkle stages.
            OWNER.store(true, Ordering::Release);
        }
        Some(Updater {
            updater,
            _driver: driver,
            delegate,
            automatic,
            next_probe: Cell::new(Instant::now() + FIRST_PROBE),
            next_look: Cell::new(Instant::now()),
            recheck: Cell::new(None),
            traded: RefCell::default(),
            rig,
        })
    }
}

impl Updater {
    pub(crate) fn automatic(&self) -> bool {
        self.automatic
    }

    /// 기다리는 버전보다 새것이 나왔으면 그것으로 갈아탄다. 자동 받기를 끈 기기가 받아 둔 것은 사람이 고른 것이라 확인을 누를 때만 본다.
    fn trade_up(&self, now: Instant) {
        if self.recheck.get().is_some_and(|at| now >= at) {
            unsafe {
                let busy: Bool = msg_send![&*self.updater, sessionInProgress];
                if busy.as_bool() {
                    self.recheck.set(Some(now + RETRY_WHILE_BUSY));
                } else {
                    self.recheck.set(None);
                    let _: () = msg_send![&*self.updater, checkForUpdatesInBackground];
                }
            }
            return;
        }
        let Some(stage @ (Stage::Found { .. } | Stage::Ready { .. })) = update_card::current() else { return };
        if let Some(newest) = NEWEST.lock().ok().and_then(|mut slot| slot.take()) {
            // 앱이 읽은 피드와 Sparkle 이 읽은 피드가 어긋나도 같은 버전으로 두 번 갈아타지 않는다.
            if update_card::gives_way(Some(&stage), &newest) && *self.traded.borrow() != newest && let_go(&stage) {
                eprintln!("[sparkle] {} 대신 더 새 버전 {newest}", version());
                self.traded.replace(newest);
                self.recheck.set(Some(now + RETRY_WHILE_BUSY));
            }
            return;
        }
        if now >= self.next_look.get() && (self.automatic || matches!(stage, Stage::Found { .. })) {
            self.look(now);
        }
    }

    fn look(&self, now: Instant) {
        self.next_look.set(now + newer_every());
        look_at_feed(self.rig.clone());
    }

    pub(crate) fn next_probe(&self) -> Option<Instant> {
        if matches!(self.delegate.ivars().attempt.get(), FeedAttempt::Retry { .. }) {
            return Some(Instant::now() + RETRY_WHILE_BUSY);
        }
        self.automatic.then(|| self.next_probe.get())
    }

    fn retry_feed(&self, user_initiated: bool) -> bool {
        let appcast = self.delegate.ivars();
        if !matches!(appcast.attempt.get(), FeedAttempt::Retry { .. }) {
            return false;
        }
        unsafe {
            // Stable Sparkle may still be scheduling its next check as the old cycle ends.
            let busy: Bool = msg_send![&*self.updater, sessionInProgress];
            if !busy.as_bool() {
                if appcast.start_fallback() == Some(true) || user_initiated {
                    let _: () = msg_send![&*self.updater, checkForUpdates];
                } else {
                    let _: () = msg_send![&*self.updater, checkForUpdatesInBackground];
                }
            }
        }
        true
    }
}

fn newer_every() -> Duration {
    if std::env::var_os("KASATERM_UPDATE_RIG_FEED").is_some() { Duration::from_secs(3) } else { NEWER_EVERY }
}

/// 주 스레드 루프 턴마다 — 자동 받기의 시간마다 확인.
pub(crate) fn tick(updater: &Updater) {
    rig_watch_windows();
    if updater.retry_feed(false) { return; }
    let now = Instant::now();
    updater.trade_up(now);
    if !updater.automatic { return; }
    if now < updater.next_probe.get() { return; }
    unsafe {
        let busy: Bool = msg_send![&*updater.updater, sessionInProgress];
        if busy.as_bool() {
            updater.next_probe.set(now + PROBE_WHILE_BUSY);
            return;
        }
        updater.next_probe.set(now + PROBE_EVERY);
        // Sparkle 의 자동 받기는 꺼 두어 찾기만 하고, 찾으면 드라이버의 `found` 로 카드가 서 앱이 받기를 누른다.
        let _: () = msg_send![&*updater.updater, checkForUpdatesInBackground];
    }
}

/// "업데이트 확인" — 찾는 중 카드부터 선다. 받아 둔 버전이 있으면 Sparkle 은 그것을 다시 내밀 뿐이라, 더 새것이 있는지 피드도 본다.
/// Sparkle 이 다른 흐름을 쥐고 있어 새 확인을 못 열면 false.
pub(crate) fn check_for_updates(updater: &Updater) -> bool {
    if updater.retry_feed(true) { return true; }
    if matches!(update_card::current(), Some(Stage::Found { .. } | Stage::Ready { .. })) {
        updater.look(Instant::now());
    }
    unsafe {
        let can: Bool = msg_send![&*updater.updater, canCheckForUpdates];
        if can.as_bool() {
            let _: () = msg_send![&*updater.updater, checkForUpdates];
        }
        can.as_bool()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static CARD_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn development_and_verification_instances_never_start_sparkle() {
        let home = Path::new("/Users/test");
        let installed = home.join("Applications/kasaterm.app/Contents/MacOS/kasaterm");
        assert!(installed_app(&installed, home, false));
        assert!(installed_app(Path::new("/Applications/kasaterm.app/Contents/MacOS/kasaterm"), home, false));
        assert!(!installed_app(&installed, home, true));
        assert!(!installed_app(Path::new("/tmp/rig/kasaterm.app/Contents/MacOS/kasaterm"), home, false));
        assert!(!installed_app(Path::new("/repo/target/debug/kasaterm"), home, false));
    }

    #[test]
    fn rig_feeds_stay_on_loopback() {
        assert_eq!(rig_feed(Some("http://127.0.0.1:54313/appcast.xml")).as_deref(), Some("http://127.0.0.1:54313/appcast.xml"));
        for feed in [None, Some("https://2rami.github.io/kasaterm/appcast-preview.xml"),
            Some("http://127.0.0.1.evil.example/appcast.xml"), Some("http://127.0.0.1:99999/appcast.xml"),
            Some("http://localhost:8000/appcast.xml")] {
            assert!(rig_feed(feed).is_none(), "{feed:?}");
        }
    }

    #[test]
    fn the_delegate_retries_once_on_the_stable_fallback_and_returns_to_central() {
        let dummy = NSObject::new();
        let error = sparkle_error(2001);
        let (primary, fallback) = ("https://update.kasa.page/kasaterm/v2/stable/macos.xml", "https://2rami.github.io/kasaterm/kasaterm/v2/stable/macos.xml");
        for check in [0isize, 1] {
            let urls = version::MAC_STABLE_FEEDS;
            let appcast = Appcast::new(urls.primary, Some(urls.fallback));
            let delegate = UpdateDelegate::new(appcast.clone());
            let feed = || {
                let value: Retained<NSString> = unsafe { msg_send![&*delegate, feedURLStringForUpdater: &*dummy] };
                value.to_string()
            };
            let complete = || unsafe {
                let _: () = msg_send![&*delegate, updater: &*dummy, didFinishUpdateCycleForUpdateCheck: check, error: &*error];
            };
            assert_eq!(feed(), primary);
            complete();
            assert_eq!(appcast.attempt.get(), FeedAttempt::Retry { manual: check == 0 });
            assert_eq!(feed(), primary);
            assert_eq!(appcast.start_fallback(), Some(check == 0));
            assert_eq!(feed(), fallback);
            complete();
            assert_eq!(appcast.start_fallback(), None);
            assert_eq!(feed(), primary);
        }
    }

    fn sparkle_error(code: isize) -> Retained<NSError> {
        unsafe { NSError::errorWithDomain_code_userInfo(&NSString::from_str("SUSparkleErrorDomain"), code, None) }
    }

    #[test]
    fn a_valid_appcast_archive_error_or_rig_never_uses_fallback() {
        let urls = version::MAC_STABLE_FEEDS;
        let appcast = Appcast::new(urls.primary, Some(urls.fallback));
        let delegate = UpdateDelegate::new(appcast.clone());
        let dummy = NSObject::new();
        for code in [1001, 3001, 4005] {
            appcast.complete(true, Some(&sparkle_error(code)));
            assert_eq!(appcast.start_fallback(), None);
        }
        unsafe {
            let _: () = msg_send![&*delegate, updater: &*dummy, didFinishLoadingAppcast: &*dummy];
        }
        appcast.complete(true, Some(&sparkle_error(2001)));
        assert_eq!(appcast.start_fallback(), None);
        unsafe {
            let _: () = msg_send![&*delegate, updater: &*dummy, didFindValidUpdate: &*dummy];
        }
        appcast.complete(true, Some(&sparkle_error(2001)));
        assert_eq!(appcast.start_fallback(), None);
        appcast.complete(true, Some(&sparkle_error(1000)));
        assert_eq!(appcast.start_fallback(), Some(true));

        let rig = Appcast::new("http://127.0.0.1:8080/appcast.xml", None);
        rig.complete(true, Some(&sparkle_error(2001)));
        assert_eq!(rig.start_fallback(), None);
        assert_eq!(rig.url().to_string(), "http://127.0.0.1:8080/appcast.xml");
    }

    /// Sparkle 이 부르는 차례 그대로 — 찾음 → 받기 → 진행 → 준비 → 다시 켜기. 답은 카드의 단추가 부를 때만 간다.
    #[test]
    fn the_card_answers_sparkle_only_when_a_person_presses() {
        let _card = CARD_TEST.lock().unwrap();
        let driver = UserDriver::new(Appcast::new("http://127.0.0.1:8080/appcast.xml", None));
        let dummy = NSObject::new();
        let answered = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = answered.clone();
        let reply = block2::RcBlock::new(move |choice: isize| seen.lock().unwrap().push(choice));
        let _: () = unsafe { msg_send![&*driver, showUpdateFoundWithAppcastItem: &*dummy, state: &*dummy, reply: &*reply] };
        assert!(matches!(update_card::current(), Some(Stage::Found { .. })));
        assert!(answered.lock().unwrap().is_empty(), "찾기만 했다 — 받기는 사람이 누를 때");
        respond(Action::Download);
        assert_eq!(*answered.lock().unwrap(), vec![CHOICE_INSTALL]);

        let cancelled = std::sync::Arc::new(AtomicBool::new(false));
        let flag = cancelled.clone();
        let cancel = block2::RcBlock::new(move || flag.store(true, Ordering::Release));
        let _: () = unsafe { msg_send![&*driver, showDownloadInitiatedWithCancellation: &*cancel] };
        let _: () = unsafe { msg_send![&*driver, showDownloadDidReceiveExpectedContentLength: 4_000u64] };
        let _: () = unsafe { msg_send![&*driver, showDownloadDidReceiveDataOfLength: 1_000u64] };
        assert!(matches!(update_card::current(), Some(Stage::Downloading { got: 1_000, total: 4_000, .. })));
        let _: () = unsafe { msg_send![&*driver, showDownloadDidStartExtractingUpdate] };
        assert!(matches!(update_card::current(), Some(Stage::Preparing { .. })));
        respond(Action::Cancel);
        assert!(!cancelled.load(Ordering::Acquire), "푸는 중엔 받기 취소가 이미 지난 일이다");

        let _: () = unsafe { msg_send![&*driver, showReadyToInstallAndRelaunch: &*reply] };
        assert!(matches!(update_card::current(), Some(Stage::Ready { .. })));
        respond(Action::Later);
        assert_eq!(*answered.lock().unwrap(), vec![CHOICE_INSTALL, CHOICE_DISMISS], "나중에 = 끌 때 설치");
        assert_eq!(update_card::current(), None);
        respond(Action::Relaunch);
        assert_eq!(answered.lock().unwrap().len(), 2, "한 번 답한 블록은 다시 안 부른다");

        let _: () = unsafe { msg_send![&*driver, dismissUpdateInstallation] };
        update_card::post(None);
    }

    /// 받아 둔 것은 설치 예약까지 거둬야 한다 — 미루기만 하면 끌 때 옛 버전이 깔린다.
    #[test]
    fn trading_up_cancels_a_staged_install_but_only_postpones_a_found_one() {
        let _guard = CARD_TEST.lock().unwrap_or_else(|e| e.into_inner());
        for (stage, expected) in [
            (Stage::Ready { version: "0.2.394".into() }, CHOICE_SKIP),
            (Stage::Found { version: "0.2.394".into(), note: None }, CHOICE_DISMISS),
        ] {
            let answer = Rc::new(Cell::new(None));
            let seen = answer.clone();
            let reply = block2::RcBlock::new(move |choice: isize| seen.set(Some(choice)));
            CHOICE.with(|slot| *slot.borrow_mut() = Some(reply));
            update_card::post(Some(stage.clone()));
            update_card::set_asked();
            assert!(let_go(&stage));
            assert_eq!(answer.get(), Some(expected));
            assert!(update_card::current().is_none() && update_card::asked(), "사람이 물은 확인이면 새 결과도 알림이 말한다");
            assert!(!let_go(&stage), "답은 한 번이다");
        }
        update_card::post(None);
    }

    #[test]
    fn a_resumed_installer_can_relaunch_retry_and_report_an_abort() {
        define_class!(
            #[unsafe(super(NSObject))]
            #[name = "KasatermTestResumedUpdate"]
            struct ResumedUpdate;

            impl ResumedUpdate {
                #[unsafe(method(stage))]
                fn stage(&self) -> isize { STAGE_INSTALLING }
            }
        );

        let _card = CARD_TEST.lock().unwrap();
        let appcast = Appcast::new("http://127.0.0.1:8080/appcast.xml", None);
        let driver = UserDriver::new(appcast.clone());
        let delegate = UpdateDelegate::new(appcast);
        let dummy = NSObject::new();
        let state: Retained<ResumedUpdate> = unsafe { msg_send![ResumedUpdate::alloc(), init] };
        let choice = std::rc::Rc::new(Cell::new(None));
        let seen = choice.clone();
        let reply = block2::RcBlock::new(move |answer: isize| seen.set(Some(answer)));
        unsafe {
            let _: () = msg_send![&*driver, showUpdateFoundWithAppcastItem: &*dummy, state: &*state, reply: &*reply];
        }
        assert!(matches!(update_card::current(), Some(Stage::Ready { .. })));
        assert_eq!(choice.get(), None);
        respond(Action::Relaunch);
        assert_eq!(choice.get(), Some(CHOICE_INSTALL));

        let retries = std::rc::Rc::new(Cell::new(0));
        let seen = retries.clone();
        let retry = block2::RcBlock::new(move || seen.set(seen.get() + 1));
        unsafe {
            let _: () = msg_send![&*driver, showInstallingUpdateWithApplicationTerminated: Bool::NO, retryTerminatingApplication: &*retry];
        }
        let pending = update_card::current().unwrap();
        assert!(matches!(pending, Stage::RestartPending { .. }));
        let content = update_card::content(&pending, &update_card::Facts { later_installs: true, on_its_own: true, ..Default::default() });
        assert_eq!(content.badge, update_card::Badge::Ready);
        assert_eq!(update_card::rig_choice(&content, None), Some(Action::Relaunch));

        update_card::post(None);
        let _: () = unsafe { msg_send![&*driver, showUpdateInFocus] };
        assert_eq!(update_card::current(), Some(pending));
        assert_eq!(retries.get(), 0);
        respond(Action::Relaunch);
        assert_eq!(retries.get(), 1);
        let _: () = unsafe { msg_send![&*driver, dismissUpdateInstallation] };
        assert!(matches!(update_card::current(), Some(Stage::Failed { .. })));
        respond(Action::Relaunch);
        assert_eq!(retries.get(), 1);

        // Completion can arrive without a user-driver error callback.
        let _: () = unsafe { msg_send![&*driver, showInstallingUpdateWithApplicationTerminated: Bool::YES, retryTerminatingApplication: &*retry] };
        assert!(matches!(update_card::current(), Some(Stage::Installing { .. })));
        let error = unsafe { NSError::errorWithDomain_code_userInfo(&NSString::from_str("SparkleTest"), 1, None) };
        let message = error_text(&error);
        unsafe {
            let _: () = msg_send![&*delegate, updater: &*dummy, didFinishUpdateCycleForUpdateCheck: 0isize, error: &*error];
        }
        let _: () = unsafe { msg_send![&*driver, dismissUpdateInstallation] };
        assert_eq!(update_card::current(), Some(Stage::Failed { message }));
        update_card::post(None);
    }

    #[test]
    fn session_options_never_persist_and_never_download_on_their_own() {
        let suite = NSString::from_str(&format!("com.kasa.kasaterm.update-session-test.{}", uuid::Uuid::new_v4()));
        let defaults = NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&suite)).unwrap();
        let before = defaults.persistentDomainForName(&suite);
        let checks = NSString::from_str("SUEnableAutomaticChecks");
        let download = NSString::from_str("SUAutomaticallyUpdate");
        unsafe { configure_session(&defaults).unwrap(); }
        assert!(!defaults.boolForKey(&checks) && !defaults.boolForKey(&download));
        assert!(defaults.objectForKey(&checks).is_some(), "값이 없으면 Sparkle 이 자동 확인 허락 창을 띄운다");
        assert_eq!(defaults.persistentDomainForName(&suite), before);
        // 예전 버전의 표준 창에서 켠 「자동으로 받기」가 기기 설정에 남아 있어도 이 프로세스에선 꺼져 있다.
        defaults.setBool_forKey(true, &download);
        assert!(!defaults.boolForKey(&download));
        defaults.removePersistentDomainForName(&suite);
        defaults.removeVolatileDomainForName(&NSString::from_str("NSArgumentDomain"));
    }
}
