//! macOS 알림 **클릭** 처리 — 배너를 누르면 그 pane 으로 간다.
//!
//! `UNUserNotificationCenter` 는 delegate 로만 클릭을 알려준다. delegate 가 없으면
//! 배너를 눌러도 앱이 앞으로 나올 뿐 **어디로 갈지가 없다** — 학생을 여럿 돌리면
//! 알림이 하는 일이 「뭔가 끝났다」에서 끝나고, 어느 자리인지는 사이드바를 눈으로
//! 훑어 찾아야 했다(2026-08-11 조사에서 가장 크게 벌어진 격차).
//!
//! 배선의 절반은 이미 있었다 — `UserEvent::NotifyFocus` 를 받는 쪽은 `SocketFocus`
//! 와 같은 길(방 전환까지 처리)을 탄다. 여기서 하는 일은 클릭을 잡아 그 길에
//! 올려 주는 것뿐이다.
//!
//! ⚠️ **surface id 는 재사용된다.** 알림이 뜬 뒤 그 pane 이 닫히고 번호가 새 셸에
//! 넘어가면 엉뚱한 자리로 간다. 그래서 알림에 그때의 claude 세션 id 를 같이 실어
//! 두고, 받는 쪽에서 같은 세션일 때만 옮긴다 — 못 맞추면 **아무 데도 안 간다**.
//! 엉뚱한 pane 으로 끌려가는 것보다 아무 일도 안 일어나는 편이 낫다.

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol};
use objc2::{define_class, AllocAnyThread, DefinedClass};
use objc2_user_notifications::{
    UNNotification, UNNotificationPresentationOptions, UNNotificationResponse,
    UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use winit::event_loop::EventLoopProxy;

use crate::UserEvent;

struct Ivars {
    proxy: EventLoopProxy<UserEvent>,
}

define_class!(
    // SAFETY:
    // - 상위 NSObject 는 서브클래싱 제약이 없다.
    // - NotifyDelegate 는 Drop 을 구현하지 않는다.
    #[unsafe(super(NSObject))]
    #[name = "KasatermNotifyDelegate"]
    #[ivars = Ivars]
    struct NotifyDelegate;

    unsafe impl NSObjectProtocol for NotifyDelegate {}

    unsafe impl UNUserNotificationCenterDelegate for NotifyDelegate {
        // 다른 학생을 보는 중에도 완료를 알린다. delegate가 없으면 포그라운드
        // 알림은 시스템이 숨기는데, native 모드에서는 자체 배너도 쉬므로 유실된다.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        unsafe fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            completion: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            completion.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }

        /// 배너를 눌렀다(기본 동작·커스텀 액션 모두 여기로 온다).
        ///
        /// completion 을 **반드시** 불러야 시스템이 이 응답을 닫는다 — 안 부르면
        /// 다음 클릭이 씹힌다.
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        unsafe fn did_receive_response(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            completion: &block2::DynBlock<dyn Fn()>,
        ) {
            let ident = response.notification().request().identifier().to_string();
            if let Some((pane, sid)) = crate::chrome::notify_route(&ident) {
                let _ = self
                    .ivars()
                    .proxy
                    .send_event(UserEvent::NotifyFocus { pane, sid, note: crate::chrome::notification_note_id(&ident) });
            }
            completion.call(());
        }
    }
);

/// iPhone과 같은 대화 알림으로 바꿔 완료한 학생 얼굴을 큰 아이콘으로 표시한다.
/// objc2-intents에는 UNNotificationContentProviding 채택 정보가 누락되어 있어
/// 마지막 content 갱신만 Objective-C selector를 직접 부른다.
pub(crate) fn with_character_avatar(
    content: &objc2_user_notifications::UNNotificationContent,
    character: &str,
    thread: &str,
) -> Option<Retained<objc2_user_notifications::UNNotificationContent>> {
    use objc2_foundation::{NSData, NSError, NSString};
    use objc2_intents::{INImage, INInteraction, INInteractionDirection, INOutgoingMessageType,
        INPerson, INPersonHandle, INPersonHandleType, INSendMessageIntent};
    // 앱은 macOS 11도 지원하지만 대화 알림은 macOS 12부터다.
    if !content.respondsToSelector(objc2::sel!(contentByUpdatingWithProvider:error:)) {
        return None;
    }
    let slug = crate::theme::character_slug_any(character)?;
    let remote = crate::mirror_theme::asset(slug, "profile", 0);
    let png = remote.as_deref().or_else(|| crate::render::student_profile_png(slug))?;
    // 대화 알림은 제목 자리에 보낸 사람 이름을 그려 원래 제목을 버린다. 알림 제목이 곧 「학생: 세션 이름」이라 제목을
    // 그대로 이름으로 준다 — 무엇을 알리는지는 본문, 학생이 하는 말이 맡는다(`kasa_agents::ring`). 같은 학생끼리 묶는 건
    // 이름이 아니라 handle, 칸끼리 가르는 건 thread 다.
    let title = content.title().to_string();
    let name = NSString::from_str(if title.is_empty() { character } else { &title });
    let identity = NSString::from_str(&format!("kasaterm:{slug}"));
    let thread = NSString::from_str(thread);
    // SAFETY: all arguments are live Foundation/Intents objects of the declared
    // types; INSendMessageIntent adopts UNNotificationContentProviding on macOS 12+.
    unsafe {
        let avatar = INImage::imageWithImageData(&NSData::with_bytes(png));
        let handle = INPersonHandle::initWithValue_type(
            INPersonHandle::alloc(), Some(&identity), INPersonHandleType::Unknown);
        let sender = INPerson::initWithPersonHandle_nameComponents_displayName_image_contactIdentifier_customIdentifier(
            INPerson::alloc(), &handle, None, Some(&name), Some(&avatar), None, Some(&identity));
        let intent = INSendMessageIntent::initWithRecipients_outgoingMessageType_content_speakableGroupName_conversationIdentifier_serviceName_sender_attachments(
            INSendMessageIntent::alloc(), None, INOutgoingMessageType::OutgoingMessageText,
            Some(&content.body()), None, Some(&thread), None, Some(&sender), None);
        let interaction = INInteraction::initWithIntent_response(INInteraction::alloc(), &intent, None);
        interaction.setDirection(INInteractionDirection::Incoming);
        interaction.donateInteractionWithCompletion(None);
        objc2::msg_send![content, contentByUpdatingWithProvider: &*intent,
            error: std::ptr::null_mut::<*mut NSError>()]
    }
}

/// 서명에 대화 알림 권한이 실렸는지. 실렸으면 시스템이 학생 얼굴을 큰 아이콘으로 그려서,
/// 오른쪽 썸네일까지 달면 같은 얼굴이 두 번 보인다. 권한은 Developer ID 프로파일이 있는
/// 릴리스 서명에만 실리므로(scripts/build-app.sh) 버전마다 다르고, 실행 중엔 바뀌지 않는다.
pub(crate) fn communication_entitled() -> bool {
    use std::ffi::c_void;
    use std::sync::OnceLock;

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        fn SecTaskCreateFromSelf(allocator: *const c_void) -> *const c_void;
        fn SecTaskCopyValueForEntitlement(
            task: *const c_void,
            entitlement: *const c_void,
            error: *mut *const c_void,
        ) -> *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFBooleanTrue: *const c_void;
        fn CFRelease(object: *const c_void);
    }

    static ENTITLED: OnceLock<bool> = OnceLock::new();
    *ENTITLED.get_or_init(|| {
        let key = objc2_foundation::NSString::from_str("com.apple.developer.usernotifications.communication");
        // SAFETY: NSString is toll-free bridged to CFString; both returned objects
        // follow the Create/Copy rule and are released exactly once here.
        unsafe {
            let task = SecTaskCreateFromSelf(std::ptr::null());
            if task.is_null() {
                return false;
            }
            let value = SecTaskCopyValueForEntitlement(
                task,
                Retained::as_ptr(&key).cast(),
                std::ptr::null_mut(),
            );
            let entitled = value == kCFBooleanTrue;
            if !value.is_null() {
                CFRelease(value);
            }
            CFRelease(task);
            entitled
        }
    })
}

// ⚠️ 구식(NSUserNotification) 경로는 시도했고 **막혀 있다** — 다시 시도하지 말 것.
// 새 체계(UN)는 자체 서명 'kasaterm-dev' 번들의 등록 요청을 "Notifications are
// not allowed for this application" 으로 거절하고(2026-08-17 격리 인스턴스 +
// KASATERM_AUTONOTIFY_MS 실측), 구식 센터의 deliverNotification 은 같은 검문에
// **예외도 오류도 없이 조용히 버려진다**(알림 DB 그룹컨테이너 db2 에 기록이 안
// 남는 것으로 실측 — osascript 배달은 scripteditor2 명의로 남는다). 앱 아이콘을
// 알림에 실으려면 애플 발급 인증서 서명 또는 자체 배너 창뿐이다.

/// 알림 클릭 핸들러를 건다. 프로세스당 한 번.
///
/// **알림이 배달되기 전에** 걸려야 한다 — delegate 가 없는 동안 눌린 알림은 그냥
/// 앱만 깨우고 사라진다. 그래서 권한 요청과 같은 자리(부팅 직후)에서 부른다.
///
/// delegate 는 시스템이 약참조로 들고 있으므로 **여기서 leak 해 살려 둔다**. 프로세스
/// 수명과 같아 회수할 일이 없고, 회수하면 그 순간부터 클릭이 조용히 죽는다.
pub(crate) fn install_notification_click_handler(proxy: EventLoopProxy<UserEvent>) {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // ⚠️ **번들 밖에서는 부르면 안 된다.** `currentNotificationCenter` 는 프로세스가
        // 앱 번들 안에 있을 때만 살아서, `cargo run` 의 `target/debug/kasaterm` 에서는
        // `bundleProxyForCurrentProcess is nil` 로 **ObjC 예외를 던지고 프로세스를
        // 죽인다**. Rust panic 이 아니라 `catch_unwind` 로도 못 잡는다 — 부르고 나면
        // 이미 늦으니 **부르기 전에** 갈라야 한다.
        //
        // 이걸 빠뜨려 개발 실행이 부팅 즉시 죽었다(2026-08-11). 이 레포의 자율 테스트가
        // 전부 `cargo run` 위에 서 있어서, 그 사이 모든 pane 이 스크린샷 검증을 못 했다.
        if !crate::chrome::is_bundled() {
            return;
        }
        let this = NotifyDelegate::alloc().set_ivars(Ivars { proxy });
        let this: Retained<NotifyDelegate> = unsafe { objc2::msg_send![super(this), init] };
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let proto = objc2::runtime::ProtocolObject::from_ref(&*this);
        center.setDelegate(Some(proto));
        // 시스템이 약참조로 들고 있으니 우리가 살려 둔다.
        std::mem::forget(this);
    });
}
