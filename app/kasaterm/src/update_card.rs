//! 새 버전 — 찾기·받기·준비·다시 켜기를 앱 안에서 보인다. 설정 「앱 일반」 맨 위 줄(`settings_content`·`paint_row`)이 늘
//! 지금 단계를 말하고, 창 위쪽 가운데 알림(`notice_content`·`paint_notice`)은 사람이 눌러야 할 때만 선다. 하단바는
//! `paint_glyph`. 셋이 같은 단계와 같은 동그라미(앱 아이콘 오른쪽 아래 배지)를 쓴다.
//!
//! 기본은 저절로다 — 뒤에서 받아 두고, 카사텀을 5분 동안 안 썼고 끊길 일이 없을 때 다시 켜서 갈아 끼운다(`unattended`).
//!
//! 업데이터의 표준 창(맥 Sparkle·Windows WinSparkle)은 OS 창이라 앱과 다른 모양이었고, 앱 안에서 누른 사람에게
//! 진행이 안 보이기도 했다. 이제 업데이터는 무엇이 일어나는지만 `post` 로 알리고, 무엇을 할지는 카드의 단추가
//! `App::update_card_act` 로 돌려준다 — 맥은 Sparkle 사용자 드라이버(`macos_sparkle.rs`), Windows 는 자체 받기
//! (`win_update.rs`). 서명 확인·설치는 여전히 그쪽 몫이다.
//!
//! 움직임은 다른 터미널(Rex 1.0.1)의 업데이트 카드를 55fps 로 재어 시간·곡선만 맞췄다(2026-12-17, docs/design.md
//! 「새 버전 카드」). 글자·단추는 제자리에서 교차해 바뀌고 바쁜 쪽으로 갈 때 `RESPONSE_ENTER`, 가라앉을 때
//! `RESPONSE_SETTLE` 스프링을 탄다. 배지는 바쁜 쪽으로 갈 때만 100ms 로 먼저 바뀐다. 그림·코드는 옮기지 않는다.
//!
//! 키보드로는 누를 수 없다 — 타자 중에 Return 이 「다시 켜기」를 누르는 일을 막는다.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crate::motion::{spring, spring_done, RESPONSE_ENTER, RESPONSE_SETTLE};

/// 동작 줄이기면 교차 없이 바로 선다.
fn eased(elapsed: f32, response: f32) -> f32 {
    if crate::motion::reduced() { 1.0 } else { spring(elapsed, response) }
}
use crate::{gpu, native_controls, theme};

type Rect = (f32, f32, f32, f32);

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Stage {
    /// 사람이 누른 확인이 도는 중.
    Checking,
    Found { version: String, note: Option<String> },
    Downloading { version: String, got: u64, total: u64 },
    /// 받은 버전을 푸는 중 — 0.0..=1.0. Sparkle 만 알린다(Windows MSI 는 풀 것이 없다).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Preparing { version: String, progress: f64 },
    /// 받아서 확인을 마쳤다. 다시 켜면 바뀐다.
    Ready { version: String },
    /// 설치는 됐고 다시 켜기만 남았다.
    #[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
    RestartPending { version: String },
    Installing { version: String },
    /// 사람이 누른 확인의 답.
    Latest,
    /// 다시 켜져 새 버전이 됐다.
    Installed { version: String },
    Failed { message: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Download,
    Skip,
    Later,
    Cancel,
    Relaunch,
    /// 돌던 일이 끝나고 아무도 안 만질 때 다시 켠다(맥).
    RelaunchWhenIdle,
    /// 「쉴 때 다시 켜기」를 거둔다.
    StopWaiting,
    /// 설정·하단바의 「지금 확인」과 실패했을 때의 「다시 시도」.
    Check,
    /// 위쪽 알림의 × 나 위로 밀기 — 그 단계 동안 알림을 숨긴다.
    Dismiss,
    Close,
    /// 들어오려는 기기에게 답한다(`join::notice`).
    Join(bool),
    /// 본진을 고를지 답한다(`home_base::notice`).
    Home(bool),
    /// 링크로 보려는 폰에게 답한다(`share::notice`).
    Share(crate::share::Consent),
}

/// 「나중에」가 끌 때 설치하는가 — 맥 Sparkle 은 받은 버전을 종료 때 설치하고, Windows 는 다음 확인 때 다시 묻는다.
pub(crate) const LATER_INSTALLS: bool = cfg!(target_os = "macos");

static UNATTENDED: AtomicBool = AtomicBool::new(cfg!(target_os = "macos"));

/// 사람 없이 새 버전으로 바꿀 수 있는 기기인가. 맥은 늘 그렇고, Windows 는 화면 서비스가 설치를 맡아 줄 때만이다 — 아니면 기기
/// 전체 설치라 관리자 확인(UAC)을 사람이 눌러야 끝난다.
pub(crate) fn unattended() -> bool {
    UNATTENDED.load(Ordering::Relaxed)
}

#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(crate) fn set_unattended(on: bool) {
    UNATTENDED.store(on, Ordering::Relaxed);
}

/// 카사텀을 이만큼 아무도 안 썼으면 「쉴 때」다 — 셸은 앱 밖 프로세스가 쥐어 다시 켜도 그대로라, 보던 화면이 2초쯤 다시 서는 것만 남는다.
#[cfg(any(target_os = "macos", windows, test))]
pub(crate) const UNUSED: Duration = Duration::from_secs(5 * 60);

/// 「업데이트 자동 받기」를 켠 기기(사람의 「내 기기」) — 새 버전을 묻지 않고 받고, 맥은 쉴 때 다시 켠다. 켤 때 한 번 정한다.
static AUTOMATIC: AtomicBool = AtomicBool::new(false);

pub(crate) fn set_automatic(on: bool) {
    AUTOMATIC.store(on, Ordering::Relaxed);
}

pub(crate) fn automatic() -> bool {
    AUTOMATIC.load(Ordering::Relaxed)
}

pub(crate) fn relaunches_on_its_own() -> bool {
    automatic() && unattended()
}

/// 「쉴 때 다시 켜기」를 고른 판. 단계가 그 판의 준비됨을 떠나면 잊는다.
static WHEN_IDLE: Mutex<Option<String>> = Mutex::new(None);

pub(crate) fn relaunch_when_idle() -> Option<String> {
    WHEN_IDLE.lock().ok().and_then(|v| v.clone())
}

pub(crate) fn set_relaunch_when_idle(version: Option<String>) {
    if let Ok(mut v) = WHEN_IDLE.lock() {
        *v = version;
    }
}

/// 업데이터가 알린 지금 단계. 업데이터 스레드(Windows 받기)와 주 스레드(맥 Sparkle) 어디서든 쓴다.
static STAGE: Mutex<Option<Stage>> = Mutex::new(None);
/// 피드를 마지막으로 읽어 낸 때 — 설정 줄의 「3분 전 확인」.
static CHECKED: Mutex<Option<SystemTime>> = Mutex::new(None);

pub(crate) fn post(stage: Option<Stage>) {
    if matches!(stage, Some(Stage::Latest | Stage::Found { .. })) {
        mark_checked();
    }
    if stage.is_none() {
        ASKED.store(false, Ordering::Relaxed);
    }
    if !keeps_waiting(stage.as_ref(), relaunch_when_idle().as_deref()) {
        set_relaunch_when_idle(None);
    }
    if let Ok(mut s) = STAGE.lock() {
        *s = stage;
    }
}

/// 사람이 알림 쪽에서 이 흐름을 시작했나(계정 메뉴의 「업데이트 확인」, 알림의 단추) — 그러면 결과도 알림이 바로 말한다.
/// 설정·하단바 줄에서 누른 것은 그 줄이 결과를 보이니 세지 않는다. 단계가 걷히면 잊는다.
static ASKED: AtomicBool = AtomicBool::new(false);

pub(crate) fn set_asked() {
    ASKED.store(true, Ordering::Relaxed);
    // 다시 물었으면 전에 숨긴 같은 단계도 다시 보여야 한다.
    if let Ok(mut d) = DISMISSED.lock() {
        *d = None;
    }
}

pub(crate) fn asked() -> bool {
    ASKED.load(Ordering::Relaxed)
}

/// 사람이 숨긴 알림 — 같은 단계·같은 판인 동안은 다시 세우지 않는다.
static DISMISSED: Mutex<Option<String>> = Mutex::new(None);

fn stage_key(stage: &Stage) -> String {
    let version = match stage {
        Stage::Found { version, .. } | Stage::Downloading { version, .. } | Stage::Preparing { version, .. }
        | Stage::Ready { version } | Stage::RestartPending { version } | Stage::Installing { version }
        | Stage::Installed { version } => version.as_str(),
        _ => "",
    };
    format!("{:?}:{version}", std::mem::discriminant(stage))
}

pub(crate) fn dismiss(stage: &Stage) {
    if let Ok(mut d) = DISMISSED.lock() {
        *d = Some(stage_key(stage));
    }
}

pub(crate) fn dismissed(stage: &Stage) -> bool {
    DISMISSED.lock().ok().is_some_and(|d| d.as_deref() == Some(stage_key(stage).as_str()))
}

/// 「쉴 때 다시 켜기」는 고른 그 버전이 준비된 동안만 산다 — 더 새 버전이 오면 다시 고른다.
fn keeps_waiting(stage: Option<&Stage>, waiting: Option<&str>) -> bool {
    match stage {
        Some(Stage::Ready { version } | Stage::RestartPending { version }) => waiting == Some(version.as_str()),
        _ => false,
    }
}

/// 서 있는 단계가 더 새 버전에 자리를 내주나 — 찾기만 했거나 받아만 둔 버전일 때다. 받는 중·설치 중은 끝까지 둔다.
pub(crate) fn gives_way(stage: Option<&Stage>, newer: &str) -> bool {
    match stage {
        None => true,
        Some(Stage::Found { version, .. } | Stage::Ready { version }) => crate::win_sparkle::version_newer(newer, version),
        _ => false,
    }
}

pub(crate) fn current() -> Option<Stage> {
    STAGE.lock().ok().and_then(|s| s.clone())
}

pub(crate) fn mark_checked() {
    if let Ok(mut c) = CHECKED.lock() {
        *c = Some(SystemTime::now());
    }
}

pub(crate) fn last_checked() -> Option<SystemTime> {
    CHECKED.lock().ok().and_then(|c| *c)
}

/// 확인한 지 얼마나 됐나 — 「방금」「3분 전」.
pub(crate) fn ago(at: SystemTime, now: SystemTime) -> String {
    match now.duration_since(at).unwrap_or_default().as_secs() {
        0..60 => "방금".into(),
        s @ 60..3600 => format!("{}분 전", s / 60),
        s @ 3600..86_400 => format!("{}시간 전", s / 3600),
        s => format!("{}일 전", s / 86_400),
    }
}

/// 저절로 걷히는 단계 — 알리기만 하고 할 일이 없다.
fn lingers(stage: &Stage) -> Option<Duration> {
    match stage {
        Stage::Latest => Some(Duration::from_secs(4)),
        Stage::Installed { .. } => Some(Duration::from_secs(6)),
        _ => None,
    }
}

/// 앱 아이콘 오른쪽 아래 동그라미가 말하는 것.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Badge {
    /// 최신·바뀌었어요 — 초록 체크.
    Done,
    /// 끝을 모르는 진행(확인·설치) — 바퀴살이 돈다.
    Spin,
    /// 받는 중·푸는 중 — 원이 12시부터 시계 방향으로 찬다(0..=1).
    Fill(f32),
    /// 새 버전 있음 — 강조색 아래 화살표.
    Found,
    /// 다시 켜면 바뀜 — 강조색 돌림 화살표.
    Ready,
    /// 못 함 — 주의색 느낌표.
    Alert,
    /// 허락을 기다리는 폰.
    Phone,
    /// 허락을 기다리는 컴퓨터.
    Computer,
    /// 손수 구운 버전 — 동그라미가 없다.
    Hidden,
}

impl Badge {
    fn busy(self) -> bool {
        matches!(self, Self::Spin | Self::Fill(_))
    }

    fn kind(self) -> std::mem::Discriminant<Self> {
        std::mem::discriminant(&self)
    }
}

/// 카드·설정 줄에 그릴 것 — 제목·설명 줄·배지·단추(마지막이 주 단추).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Content {
    pub title: String,
    pub body: Vec<String>,
    pub badge: Badge,
    pub buttons: Vec<(&'static str, Action)>,
    /// 설명 첫 줄을 주의 색으로 — 다시 켜면 끊길 일이 있다.
    pub warn: bool,
    /// 단추를 흐리게 두고 누르지 못하게 한다 — 확인하는 동안의 「지금 확인」.
    pub disabled: bool,
}

/// 앱이 재어 둔 지금 사정 — 준비된 동안 2초마다 `App::tick_update_notice` 가 다시 잰다. 카드·설정·하단바가 같은 값을 읽는다.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Facts {
    /// 지금 다시 켜면 끊길 일(`App::update_interrupts_now`).
    pub interrupts: Option<String>,
    /// 저절로 다시 켜지 않는 까닭 — 덮개·화면 잠(`App::update_relaunch_blocker`).
    pub blocker: Option<String>,
    /// 「나중에」가 끌 때 설치되는가(맥 Sparkle).
    pub later_installs: bool,
    /// 쉴 때 저절로 다시 켜는 기기인가.
    pub on_its_own: bool,
    /// 「쉴 때 다시 켜기」를 고른 판.
    pub when_idle: Option<String>,
    /// 「업데이트 자동 받기」를 켠 기기.
    pub automatic: bool,
    /// 창이 안 보였는데 끊길 일 때문에 다시 켜지 못했다 — 사람이 돌아오면 알림으로 묻는다.
    pub missed: bool,
}

static MEASURED: Mutex<(Option<String>, Option<String>, bool)> = Mutex::new((None, None, false));

pub(crate) fn set_measured(interrupts: Option<String>, blocker: Option<String>) {
    if let Ok(mut m) = MEASURED.lock() {
        (m.0, m.1) = (interrupts, blocker);
    }
}

pub(crate) fn set_missed(missed: bool) {
    if let Ok(mut m) = MEASURED.lock() {
        m.2 = missed;
    }
}

impl Facts {
    pub(crate) fn here() -> Facts {
        let (interrupts, blocker, missed) = MEASURED.lock().map(|m| m.clone()).unwrap_or_default();
        Facts {
            interrupts, blocker, missed,
            later_installs: LATER_INSTALLS,
            on_its_own: relaunches_on_its_own(),
            when_idle: relaunch_when_idle(),
            automatic: automatic(),
        }
    }
}

fn plain(title: impl Into<String>, body: Vec<String>, badge: Badge, buttons: Vec<(&'static str, Action)>) -> Content {
    Content { title: title.into(), body, badge, buttons, warn: false, disabled: false }
}

/// 오른쪽 아래 카드의 내용.
pub(crate) fn content(stage: &Stage, facts: &Facts) -> Content {
    let mb = |b: u64| format!("{:.1}MB", b as f64 / 1_048_576.0);
    match stage {
        Stage::Checking => plain("새 버전을 찾는 중", vec!["잠깐이면 끝나요.".into()], Badge::Spin, vec![("취소", Action::Cancel)]),
        Stage::Found { version, note } => plain(
            format!("새 버전 v{version} 있어요"),
            vec![
                note.clone().unwrap_or_else(|| "받는 동안에도 하던 일은 그대로 할 수 있어요.".into()),
                "받고 나면 언제 다시 켤지 물어요.".into(),
            ],
            Badge::Found,
            vec![("건너뛰기", Action::Skip), ("나중에", Action::Later), ("받기", Action::Download)],
        ),
        Stage::Downloading { version, got, total } => plain(
            format!("새 버전 v{version} 받는 중"),
            vec![if *total > 0 { format!("{} / {}", mb(*got), mb(*total)) } else { mb(*got) }],
            if *total > 0 { Badge::Fill((*got as f32 / *total as f32).clamp(0.0, 1.0)) } else { Badge::Spin },
            vec![("취소", Action::Cancel)],
        ),
        Stage::Preparing { version, progress } => plain(
            format!("새 버전 v{version} 준비하는 중"),
            vec!["받은 버전의 서명을 확인하고 풀고 있어요.".into()],
            Badge::Fill(*progress as f32),
            Vec::new(),
        ),
        Stage::Ready { version } => ready(version, facts),
        Stage::RestartPending { version } => Content {
            title: format!("새 버전 v{version} 다시 켜기 대기 중"),
            body: vec![match &facts.interrupts {
                Some(what) => format!("지금 다시 켜면 끊겨요 · {what}"),
                None if cfg!(windows) => "설치는 끝났어요. 다시 켜면 바뀌어요.".into(),
                None => "앱이 종료되면 업데이트를 마쳐요.".into(),
            }],
            badge: Badge::Ready,
            buttons: vec![("닫기", Action::Close), (if facts.interrupts.is_some() { "그래도 다시 켜기" } else if cfg!(windows) { "다시 켜기" } else { "다시 켜기 재시도" }, Action::Relaunch)],
            warn: facts.interrupts.is_some(),
            disabled: false,
        },
        Stage::Installing { version } => plain(format!("새 버전 v{version} 설치하는 중"), vec!["곧 다시 켜져요.".into()], Badge::Spin, Vec::new()),
        Stage::Latest => plain("최신 버전이에요", vec![format!("지금 쓰는 판 {}", crate::version::label())], Badge::Done, vec![("닫기", Action::Close)]),
        Stage::Installed { version } => plain(
            format!("새 버전 v{version} 으로 바뀌었어요"),
            vec!["창과 탭은 그대로 돌아왔어요.".into()],
            Badge::Done,
            vec![("닫기", Action::Close)],
        ),
        Stage::Failed { message } => plain(
            "업데이트하지 못했어요",
            vec![message.clone(), "다시 시도하면 새 버전을 처음부터 찾아요.".into()],
            Badge::Alert,
            vec![("닫기", Action::Close), ("다시 시도", Action::Check)],
        ),
    }
}

/// 준비된 버전 — 언제 바뀌는지를 기기마다 정확히 말한다. 사람 없이 바꿀 수 있는 기기(`unattended`)는 쉴 때 저절로 켤 수 있고, 아니면
/// 사람이 누르고 관리자 확인(UAC)까지 해야 끝난다.
fn ready(version: &str, facts: &Facts) -> Content {
    if facts.when_idle.as_deref() == Some(version) {
        let wait = match (&facts.interrupts, &facts.blocker) {
            (Some(what), _) => format!("일이 끝나길 기다려요 · {what}"),
            (None, Some(why)) => format!("기다리는 중 · {why}"),
            (None, None) => "5분 동안 안 쓰면 다시 켜요.".into(),
        };
        return plain(
            format!("쉴 때 v{version} 으로 다시 켜요"),
            vec![wait, "창과 탭은 그대로 돌아와요.".into()],
            Badge::Ready,
            vec![("그만 기다리기", Action::StopWaiting), ("지금 다시 켜기", Action::Relaunch)],
        );
    }
    let later = if !unattended() {
        "저절로 다시 켜지 않아요. 나중에 하면 다음 확인 때 다시 알려 드려요."
    } else if facts.on_its_own {
        "5분 동안 안 쓰면 저절로 다시 켜요."
    } else if facts.later_installs {
        "나중에 하면 다음에 끌 때 바뀌어요."
    } else {
        "나중에 하면 다음에 다시 알려 드려요."
    };
    let calm = if unattended() {
        "다시 켜면 바로 바뀌어요. 창과 탭은 그대로 돌아와요."
    } else {
        "다시 켜기 뒤 관리자 확인을 누르면 바뀌어요. 창과 탭은 그대로 돌아와요."
    };
    let mut buttons = vec![("나중에", Action::Later)];
    if unattended() {
        buttons.push(("쉴 때 다시 켜기", Action::RelaunchWhenIdle));
    }
    buttons.push((if facts.interrupts.is_some() { "그래도 다시 켜기" } else { "다시 켜기" }, Action::Relaunch));
    Content {
        title: format!("새 버전 v{version} 준비됐어요"),
        body: match &facts.interrupts {
            Some(what) => vec![format!("지금 다시 켜면 끊겨요 · {what}"), later.into()],
            None => vec![calm.into(), later.into()],
        },
        badge: Badge::Ready,
        buttons,
        warn: facts.interrupts.is_some(),
        disabled: false,
    }
}

/// 설정 「앱 일반」 맨 위 줄 — 아무 일이 없을 때도 지금 판과 마지막 확인을 보인다. 그 밖의 단계는 카드와 같은 말이다.
pub(crate) fn settings_content(stage: Option<&Stage>, facts: &Facts, checked: Option<SystemTime>, now: SystemTime) -> Content {
    let label = crate::version::label();
    let check = vec![("지금 확인", Action::Check)];
    match stage {
        None | Some(Stage::Latest) if crate::version::is_local_build() && !fake_feed() => {
            plain("직접 빌드한 버전이에요", vec![format!("{label} · 릴리스 버전이 아니라서 새 버전을 자동으로 받지 않아요")], Badge::Hidden, check)
        }
        None | Some(Stage::Latest) => match checked {
            Some(at) => plain("최신 버전이에요", vec![format!("{label} · {} 확인", ago(at, now))], Badge::Done, check),
            None => plain(format!("kasaterm {label}"), vec!["아직 새 버전을 확인하지 않았어요".into()], Badge::Hidden, check),
        },
        Some(Stage::Checking) => Content { disabled: true, ..plain("새 버전을 찾는 중…", vec![label], Badge::Spin, check) },
        Some(stage) => content(stage, facts),
    }
}

// ── 동그라미(배지) ──────────────────────────────────────────────────────────

/// 바퀴살 수와 한 바퀴 — Rex 실측: 8살, 한 살 넘어가는 데 약 0.1초, 머리가 가장 밝고 꼬리로 갈수록 흐려진다.
const SPOKES: usize = 8;
const SPIN_PERIOD: f32 = 0.8;
/// 한 바퀴를 몇 장으로 굽나 — 60fps 에서 끊김 없이 돌 만큼.
const SPIN_FRAMES: usize = 48;
/// 차는 물방울을 몇 단계로 굽나.
const FILL_STEPS: usize = 60;
/// 바쁜 쪽으로 넘어갈 때 배지만 먼저 바뀌는 시간(Rex 실측 약 100ms, 거의 선형).
const BADGE_FADE: Duration = Duration::from_millis(100);

/// 살 하나의 밝기 — 막 켜진 머리 1.0 에서 한 살 지날 때마다 0.11 씩 흐려지고, 다음 차례 직전 한 살 동안 다시 차오른다.
fn spoke_alpha(age: f32) -> f32 {
    let age = age.rem_euclid(SPOKES as f32);
    let floor = 1.0 - 0.11 * (SPOKES - 1) as f32;
    if age < (SPOKES - 1) as f32 {
        1.0 - 0.11 * age
    } else {
        floor + (1.0 - floor) * crate::motion::smooth(age - (SPOKES - 1) as f32)
    }
}

fn spin_svg(frame: usize) -> String {
    let head = frame as f32 / SPIN_FRAMES as f32 * SPOKES as f32;
    let mut lines = String::new();
    for k in 0..SPOKES {
        let a = std::f32::consts::TAU * k as f32 / SPOKES as f32;
        let (s, c) = a.sin_cos();
        let alpha = spoke_alpha(head - k as f32);
        lines.push_str(&format!(
            r#"<line x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke-opacity="{alpha:.3}"/>"#,
            12.0 + s * 4.6, 12.0 - c * 4.6, 12.0 + s * 9.8, 12.0 - c * 9.8,
        ));
    }
    format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g stroke="#fff" stroke-width="2.4" stroke-linecap="round">{lines}</g></svg>"##)
}

/// 받는 중은 물방울에 물이 차오른다(`raindrop`) — 단계마다 수면 물결이 밀려 받는 동안 일렁인다.
fn fill_svg(step: usize) -> String {
    crate::raindrop::fill_svg(step as f32 / FILL_STEPS as f32, step as f32 * 0.9, 0.45)
}

const CHECK_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6.8 12.6 L10.4 16 L17.4 8.6" fill="none" stroke="#fff" stroke-width="2.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
const ALERT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 6.4 V13.2" stroke="#fff" stroke-width="2.8" stroke-linecap="round"/><circle cx="12" cy="17.4" r="1.6" fill="#fff"/></svg>"##;

static FRAMES: LazyLock<Vec<(String, String)>> = LazyLock::new(|| {
    let mut frames: Vec<(String, String)> = (0..SPIN_FRAMES).map(|i| (format!("update-spin-{i}"), spin_svg(i))).collect();
    frames.extend((0..=FILL_STEPS).map(|i| (format!("update-fill-{i}"), fill_svg(i))));
    frames.push(("update-check".into(), CHECK_SVG.into()));
    frames.push(("update-alert".into(), ALERT_SVG.into()));
    frames
});

/// `GpuRenderer::queue_icon` 이 이름으로 찾는 배지 그림.
pub(crate) fn frame_svg(name: &str) -> Option<&'static str> {
    if !name.starts_with("update-") {
        return None;
    }
    FRAMES.iter().find(|(n, _)| n == name).map(|(_, svg)| svg.as_str())
}

fn epoch() -> Instant {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// 배지 안 그림의 이름(`frame_svg`·`queue_icon` 이 찾는다). 바퀴살은 앱 전체가 같은 시계로 돌아 설정·알림·하단바가
/// 함께 돈다 — 그리는 쪽은 프레임마다 이 이름만 다시 물으면 된다.
pub(crate) fn glyph_name(badge: Badge, now: Instant) -> Option<String> {
    Some(match badge {
        // 동작 줄이기면 도는 바퀴살은 멈춘 한 장으로 선다.
        Badge::Spin if crate::motion::reduced() => "update-spin-0".into(),
        Badge::Spin => {
            let turn = (now.saturating_duration_since(epoch()).as_secs_f32() / SPIN_PERIOD).fract();
            format!("update-spin-{}", ((turn * SPIN_FRAMES as f32) as usize).min(SPIN_FRAMES - 1))
        }
        Badge::Fill(p) => format!("update-fill-{}", (p.clamp(0.0, 1.0) * FILL_STEPS as f32).round() as usize),
        Badge::Done => "update-check".into(),
        Badge::Found => "arrow-down".into(),
        Badge::Ready => "rotate-cw".into(),
        Badge::Alert => "update-alert".into(),
        Badge::Phone => "smartphone".into(),
        Badge::Computer => "monitor".into(),
        Badge::Hidden => return None,
    })
}

/// 배지 바탕과 그림 색. 바쁠 때는 Rex 처럼 바탕보다 살짝 밝은 무채색 원에 글자색 살.
fn badge_colors(badge: Badge, rim: [u8; 4]) -> ([u8; 4], [u8; 4]) {
    let on = |fill: [u8; 4]| (fill, theme::enforce_contrast_at([255, 255, 255, 255], fill, 3.0));
    match badge {
        Badge::Done => on(theme::success()),
        Badge::Found | Badge::Ready | Badge::Phone | Badge::Computer => on(theme::accent()),
        Badge::Alert => on(theme::attention()),
        Badge::Spin | Badge::Fill(_) | Badge::Hidden => {
            let fill = theme::lerp(rim, theme::text(), 0.16);
            (fill, theme::enforce_contrast_at(theme::text(), fill, 4.5))
        }
    }
}

/// 지름 `d` 의 배지 하나. `rim` 은 아래 판의 색 — 아이콘에서 오려 낸 듯 테를 두른다.
pub(crate) fn paint_badge(g: &mut gpu::GpuRenderer, (cx, cy): (f32, f32), d: f32, badge: Badge, rim: [u8; 4], alpha: f32, now: Instant) {
    let Some(name) = glyph_name(badge, now) else { return };
    let mark = g.chrome_mark();
    let ring = d / 2.0 + 1.5;
    g.round_rect_fill(cx - ring, cy - ring, ring * 2.0, ring * 2.0, ring, rim);
    let (fill, ink) = badge_colors(badge, rim);
    g.round_rect_fill(cx - d / 2.0, cy - d / 2.0, d, d, d / 2.0, fill);
    let size = if badge.busy() { d * 0.86 } else { d * 0.72 };
    g.queue_icon(&name, cx - size / 2.0, cy - size / 2.0, size, ink);
    g.fade_since(mark, alpha);
}

/// 바탕 원 없이 그림만 — 하단바 칩처럼 좁은 자리.
pub(crate) fn paint_glyph(g: &mut gpu::GpuRenderer, (x, y): (f32, f32), size: f32, badge: Badge, ink: [u8; 4], now: Instant) {
    if let Some(name) = glyph_name(badge, now) {
        g.queue_icon(&name, x, y, size, ink);
    }
}

/// 앱 아이콘과 그 오른쪽 아래 배지. 배지는 바뀌는 중이면 앞 배지와 교차한다.
fn paint_icon(g: &mut gpu::GpuRenderer, icon: crate::app_general::Icon, (x, y): (f32, f32), size: f32, morph: &Morph, rim: [u8; 4], alpha: f32, now: Instant) {
    let mark = g.chrome_mark();
    icon.queue_image(g, x, y, size);
    let d = (size * 0.5).round();
    let center = (x + size - d / 2.0 + 2.0, y + size - d / 2.0 + 2.0);
    let (from, to, k) = morph.badges(now);
    if let Some(from) = from {
        paint_badge(g, center, d, from, rim, 1.0 - k, now);
    }
    if let Some(to) = to {
        paint_badge(g, center, d, to, rim, if from.is_some() { k } else { 1.0 }, now);
    }
    g.fade_since(mark, alpha);
}

// ── 바뀜(교차) ─────────────────────────────────────────────────────────────

/// 한 자리(설정 줄·모서리 카드·하단바 판)에 보이는 내용과 바로 앞 내용. 제목·배지 종류·단추가 바뀌면 교차한다 —
/// 받은 양처럼 같은 단계 안에서 바뀌는 숫자는 그 자리에서 고쳐 쓴다.
#[derive(Default)]
pub(crate) struct Morph {
    shown: Option<Content>,
    prev: Option<Content>,
    since: Option<Instant>,
    response: f32,
    badge_from: Option<Badge>,
    badge_linear: bool,
    painted: Option<Instant>,
}

fn key(c: &Content) -> (&str, std::mem::Discriminant<Badge>, Vec<&'static str>, bool) {
    (&c.title, c.badge.kind(), c.buttons.iter().map(|b| b.0).collect(), c.disabled)
}

impl Morph {
    pub(crate) fn update(&mut self, next: Option<Content>, now: Instant) {
        let changed = match (&self.shown, &next) {
            (Some(a), Some(b)) => key(a) != key(b),
            (None, None) => false,
            _ => true,
        };
        if changed {
            let into_busy = next.as_ref().is_some_and(|c| c.badge.busy());
            self.badge_from = self.shown.as_ref().map(|c| c.badge)
                .filter(|from| next.as_ref().is_none_or(|to| to.badge.kind() != from.kind()));
            self.badge_linear = into_busy;
            self.prev = self.shown.take();
            self.since = Some(now);
            self.response = if into_busy { RESPONSE_ENTER } else { RESPONSE_SETTLE };
        }
        self.shown = next;
        self.painted = Some(now);
    }

    fn elapsed(&self, now: Instant) -> f32 {
        self.since.map_or(f32::MAX, |at| now.saturating_duration_since(at).as_secs_f32())
    }

    /// 새 내용이 얼마나 떠올랐나(0..=1).
    pub(crate) fn mix(&self, now: Instant) -> f32 {
        if self.settled(now) { 1.0 } else { eased(self.elapsed(now), self.response) }
    }

    fn settled(&self, now: Instant) -> bool {
        crate::motion::reduced()
            || spring_done(self.elapsed(now), self.response) && (!self.badge_linear || self.elapsed(now) >= BADGE_FADE.as_secs_f32())
    }

    /// 앞 배지·지금 배지·지금 배지가 떠오른 정도.
    fn badges(&self, now: Instant) -> (Option<Badge>, Option<Badge>, f32) {
        let to = self.shown.as_ref().map(|c| c.badge);
        if self.settled(now) {
            return (None, to, 1.0);
        }
        let k = if self.badge_linear {
            (self.elapsed(now) / BADGE_FADE.as_secs_f32()).clamp(0.0, 1.0)
        } else {
            self.mix(now)
        };
        (self.badge_from.filter(|_| k < 1.0), to, k)
    }

    pub(crate) fn shown(&self) -> Option<&Content> {
        self.shown.as_ref()
    }

    /// 걷히는 중인 내용까지 — 다 걷히면 `None`.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub(crate) fn visible(&self, now: Instant) -> Option<&Content> {
        self.shown.as_ref().or_else(|| self.prev.as_ref().filter(|_| !self.settled(now)))
    }

    /// 지금 칠할 판의 짝 — (앞 내용, 그 불투명도), (지금 내용, 그 불투명도).
    fn layers(&self, now: Instant) -> [(Option<&Content>, f32); 2] {
        if self.settled(now) {
            return [(None, 0.0), (self.shown.as_ref(), 1.0)];
        }
        let k = self.mix(now);
        [(self.prev.as_ref(), 1.0 - k), (self.shown.as_ref(), k)]
    }

    /// 지금 그림이 움직이는 중인가 — 교차 중이거나 바퀴살이 돈다. 한동안 안 그린 자리(닫힌 설정)는 세지 않는다.
    fn animating(&self, now: Instant) -> bool {
        let live = self.painted.is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(1));
        live && (!self.settled(now) || !crate::motion::reduced() && self.shown.as_ref().is_some_and(|c| c.badge == Badge::Spin))
    }
}

thread_local! {
    static MORPHS: RefCell<Vec<(&'static str, Morph)>> = const { RefCell::new(Vec::new()) };
}

/// 자리 이름(「settings」「corner」「statusbar」)마다 하나씩. 그리는 곳은 주 스레드뿐이다.
pub(crate) fn with_morph<R>(surface: &'static str, f: impl FnOnce(&mut Morph) -> R) -> R {
    MORPHS.with(|m| {
        let mut m = m.borrow_mut();
        let i = match m.iter().position(|(s, _)| *s == surface) {
            Some(i) => i,
            None => {
                m.push((surface, Morph::default()));
                m.len() - 1
            }
        };
        f(&mut m[i].1)
    })
}

/// 어느 자리든 움직이는 중이면 펌프가 프레임을 이어 낸다 — 하단바 칩의 바퀴살도 돈다.
pub(crate) fn animating(now: Instant) -> bool {
    let spinning = matches!(current(), Some(Stage::Checking | Stage::Installing { .. } | Stage::Downloading { total: 0, .. }));
    spinning && !crate::motion::reduced()
        || MORPHS.with(|m| m.borrow().iter().any(|(_, morph)| morph.animating(now)))
}

// ── 그리기 ─────────────────────────────────────────────────────────────────

/// 한 장의 글자·단추 — 앞 내용과 지금 내용을 같은 자리에 겹쳐 칠한다. 누름 자리는 지금 내용만 받는다.
struct Ink {
    title: f32,
    body: f32,
    line: f32,
    button_h: f32,
}

fn paint_buttons(g: &mut gpu::GpuRenderer, c: &Content, right: f32, y: f32, left: f32, ink: &Ink, cursor: (f32, f32), live: bool) -> Vec<(Action, Rect)> {
    let mut hits = Vec::new();
    let mut right = right;
    let last = c.buttons.len().saturating_sub(1);
    for (i, (label, action)) in c.buttons.iter().enumerate().rev() {
        let primary = !c.disabled && (i == last && c.buttons.len() > 1 || matches!(action, Action::Relaunch | Action::Download));
        let bw = native_controls::button_width(g, label, ink.button_h, primary);
        let r = (right - bw, y, bw, ink.button_h);
        if r.0 < left {
            break;
        }
        let style = native_controls::Style { primary, enabled: !c.disabled && live, ..Default::default() };
        native_controls::text_button(g, r, if live { cursor } else { (-1.0, -1.0) }, label, style);
        if live && !c.disabled {
            hits.push((*action, r));
        }
        right = r.0 - 8.0;
    }
    hits
}

fn buttons_width(g: &mut gpu::GpuRenderer, c: &Content, h: f32) -> f32 {
    let last = c.buttons.len().saturating_sub(1);
    c.buttons.iter().enumerate().map(|(i, (label, action))| {
        let primary = !c.disabled && (i == last && c.buttons.len() > 1 || matches!(action, Action::Relaunch | Action::Download));
        native_controls::button_width(g, label, h, primary) + 8.0
    }).sum::<f32>()
}

/// 설정 줄·하단바 판의 한 줄: 아이콘(배지) · 제목과 설명 · 오른쪽 단추. `rect` 높이 가운데에 선다.
/// 키보드로는 누르지 못한다 — 누름 자리만 돌려준다.
pub(crate) fn paint_row(
    g: &mut gpu::GpuRenderer,
    rect: Rect,
    icon: crate::app_general::Icon,
    morph: &Morph,
    rim: [u8; 4],
    cursor: (f32, f32),
    button_h: f32,
    now: Instant,
) -> Vec<(Action, Rect)> {
    let (x, y, w, h) = rect;
    let size = 32.0;
    paint_icon(g, icon, (x, y + (h - size) / 2.0), size, morph, rim, 1.0, now);
    let ink = Ink { title: 13.5, body: 11.5, line: 17.0, button_h };
    let text_x = x + size + 14.0;
    let mut hits = Vec::new();
    for (layer, alpha) in morph.layers(now) {
        let Some(c) = layer else { continue };
        if alpha <= 0.0 {
            continue;
        }
        let live = std::ptr::eq(c, morph.shown().map_or(std::ptr::null(), |s| s as *const Content));
        let mark = g.chrome_mark();
        let bw = buttons_width(g, c, button_h);
        let text_w = (x + w - bw - 8.0 - text_x).max(40.0);
        let lines = c.body.len().min(2);
        let block = 19.0 + lines as f32 * ink.line;
        let mut ty = y + (h - block) / 2.0;
        let title = crate::info::fit_text(g, &c.title, text_w, ink.title, true);
        g.draw_text(text_x, ty, &title, gpu::DrawOpts { font_size: ink.title, color: theme::text(), bold: true, italic: false });
        ty += 19.0;
        for (i, line) in c.body.iter().take(lines).enumerate() {
            let color = if i == 0 && c.warn { theme::enforce_contrast_at(theme::attention(), rim, 4.5) } else { theme::text_dim() };
            let shown = crate::info::fit_text(g, line, text_w, ink.body, false);
            g.draw_text(text_x, ty, &shown, gpu::DrawOpts { font_size: ink.body, color, bold: false, italic: false });
            ty += ink.line;
        }
        let pressed = paint_buttons(g, c, x + w, y + (h - button_h) / 2.0, text_x + 40.0, &ink, cursor, live);
        // Rex 처럼 흐려진 단추 곁에서도 돈다 — 무엇을 기다리는지 단추를 보던 눈에 바로 보이게.
        if c.disabled && c.badge == Badge::Spin {
            let s = 16.0;
            paint_glyph(g, (x + w - bw - s, y + (h - s) / 2.0), s, Badge::Spin, theme::text_dim(), now);
        }
        g.fade_since(mark, alpha);
        if live {
            hits = pressed;
        }
    }
    hits
}

// ── 창 위쪽 가운데 알림 ─────────────────────────────────────────────────────
// 무엇을 보일지는 두 OS 가 같다. 그리기는 Windows 만 여기서 하고, 맥은 AppKit 부품(`macos_ui::notice`)이다.

/// 위쪽 알림을 세울 단계인가 — 사람이 눌러야 할 때만. 저절로 받고 저절로 다시 켜는 동안은 설정 줄과 하단바만 말한다.
/// 사람이 시작한 흐름(`asked`)은 결과까지 알림이 말한다. 숨긴 단계(`dismissed`)는 다시 세우지 않는다.
pub(crate) fn notice_content(stage: &Stage, facts: &Facts, asked: bool, dismissed: bool) -> Option<Content> {
    if dismissed {
        return None;
    }
    let show = match stage {
        // 빠른 확인은 「찾는 중」을 번쩍이지 않고 결과를 바로 보인다 — 도는 것은 설정 줄·하단바가 맡는다.
        Stage::Checking => false,
        Stage::Latest => asked,
        Stage::Found { .. } => asked || !facts.automatic,
        Stage::Downloading { .. } | Stage::Preparing { .. } | Stage::Installing { .. } => asked,
        Stage::Ready { version } => {
            let chose = facts.when_idle.as_deref() == Some(version.as_str());
            !unattended() || !chose && (asked || !facts.automatic || facts.missed && facts.interrupts.is_some())
        }
        Stage::RestartPending { .. } | Stage::Installed { .. } | Stage::Failed { .. } => true,
    };
    if !show {
        return None;
    }
    let mut c = content(stage, facts);
    // 「나중에」「닫기」는 ×·위로 밀기가 한다.
    c.buttons.retain(|(_, action)| !matches!(action, Action::Later | Action::Close));
    Some(c)
}

#[cfg(not(target_os = "macos"))]
const NOTICE_MAX_W: f32 = 540.0;
#[cfg(not(target_os = "macos"))]
const NOTICE_H: f32 = 54.0;
/// 제목줄 아래로 띄우는 틈.
#[cfg(not(target_os = "macos"))]
const NOTICE_GAP: f32 = 8.0;
#[cfg(not(target_os = "macos"))]
const NOTICE_BUTTON_H: f32 = 28.0;
#[cfg(not(target_os = "macos"))]
const NOTICE_CLOSE: f32 = 22.0;

/// 이번 장면의 알림 — 단계가 바뀌었으면 교차를 시작한다. 걷히는 중이면 앞 내용으로 자리를 지킨다.
#[cfg(not(target_os = "macos"))]
pub(crate) fn notice_update(next: Option<Content>, now: Instant) -> bool {
    with_morph("notice", |m| {
        m.update(next, now);
        m.visible(now).is_some()
    })
}

/// 알림 자리 — 창 위쪽 가운데, 제목줄 아래. 나타날 때 위에서 내려오고 걷힐 때 위로 밀려 올라간다.
#[cfg(not(target_os = "macos"))]
fn notice_rect(win_w: f32, top: f32) -> Rect {
    let w = NOTICE_MAX_W.min((win_w - 24.0).max(240.0));
    (((win_w - w) / 2.0).round(), top + NOTICE_GAP, w, NOTICE_H)
}

/// 알림을 그린다 — 그린 자리(누름이 그 위에서 멎는다)와 단추 자리. ×는 `Action::Dismiss` 다.
#[cfg(not(target_os = "macos"))]
pub(crate) fn paint_notice(g: &mut gpu::GpuRenderer, win_w: f32, top: f32, icon: crate::app_general::Icon, cursor: (f32, f32), now: Instant) -> Option<(Rect, Vec<(Action, Rect)>)> {
    with_morph("notice", |m| {
        m.visible(now)?;
        let (x, base_y, w, h) = notice_rect(win_w, top);
        let shown = match (&m.prev, &m.shown) {
            (None, Some(_)) | (Some(_), None) if !m.settled(now) => {
                let k = m.mix(now);
                if m.shown.is_some() { k } else { 1.0 - k }
            }
            _ => 1.0,
        };
        let y = base_y - (h + NOTICE_GAP + 4.0) * (1.0 - shown);
        let mark = g.chrome_mark();
        let fill = theme::surface_active();
        // 판 그림자 — 흐림 패스 없이 낮은 농도의 둥근 사각형 두 겹(design.md 공통 배치 계약).
        g.round_rect_fill(x - 1.0, y + 2.0, w + 2.0, h + 2.0, h / 2.0 + 1.0, theme::with_alpha([0, 0, 0, 255], 40));
        crate::panel_rect_outlined(g, x, y, w, h, h / 2.0, fill);
        let size = 26.0;
        paint_icon(g, icon, (x + 14.0, y + (h - size) / 2.0), size, m, fill, 1.0, now);
        let close = (x + w - 12.0 - NOTICE_CLOSE, y + (h - NOTICE_CLOSE) / 2.0, NOTICE_CLOSE, NOTICE_CLOSE);
        let hover = cursor.0 >= close.0 && cursor.0 <= close.0 + close.2 && cursor.1 >= close.1 && cursor.1 <= close.1 + close.3;
        if hover {
            g.round_rect_fill(close.0, close.1, close.2, close.3, close.2 / 2.0, theme::raised_on(fill, true));
        }
        g.queue_icon("x", close.0 + 4.0, close.1 + 4.0, close.2 - 8.0, theme::text_dim());
        let text_x = x + 14.0 + size + 12.0;
        let ink = Ink { title: 13.0, body: 11.5, line: 17.0, button_h: NOTICE_BUTTON_H };
        let mut hits = vec![(Action::Dismiss, close)];
        let both = m.prev.is_some() && m.shown.is_some();
        for (layer, alpha) in m.layers(now) {
            let Some(c) = layer else { continue };
            let alpha = if both { alpha } else { 1.0 };
            if alpha <= 0.0 {
                continue;
            }
            let live = m.shown.as_ref().is_some_and(|s| std::ptr::eq(s, c));
            let layer_mark = g.chrome_mark();
            let bw = buttons_width(g, c, NOTICE_BUTTON_H);
            let right = close.0 - 8.0;
            let text_w = (right - bw - text_x).max(60.0);
            let title = crate::info::fit_text(g, &c.title, text_w, ink.title, true);
            let lines = usize::from(!c.body.is_empty());
            let ty = y + (h - (17.0 + lines as f32 * ink.line)) / 2.0;
            g.draw_text(text_x, ty, &title, gpu::DrawOpts { font_size: ink.title, color: theme::text(), bold: true, italic: false });
            if let Some(line) = c.body.first() {
                let color = if c.warn { theme::enforce_contrast_at(theme::attention(), fill, 4.5) } else { theme::text_dim() };
                let shown = crate::info::fit_text(g, line, text_w, ink.body, false);
                g.draw_text(text_x, ty + 17.0, &shown, gpu::DrawOpts { font_size: ink.body, color, bold: false, italic: false });
            }
            let pressed = paint_buttons(g, c, right, y + (h - NOTICE_BUTTON_H) / 2.0, text_x + 60.0, &ink, cursor, live && shown > 0.5);
            g.fade_since(layer_mark, alpha);
            if live {
                hits.extend(pressed);
            }
        }
        g.fade_since(mark, shown);
        let present = m.shown.is_some() && shown > 0.5;
        Some(((x, y, w, h), if present { hits } else { Vec::new() }))
    })
}

/// 화면에 선 카드 — 그린 자리와 단추, 단계가 바뀐 때(저절로 걷기·리그 누르기가 본다).
#[derive(Default)]
pub(crate) struct Shown {
    pub card: Option<Rect>,
    pub hits: Vec<(Action, Rect)>,
    pub stage: Option<Stage>,
    pub since: Option<Instant>,
    /// 지금 다시 켜면 끊길 일 — 준비된 동안 2초마다 다시 잰다.
    pub interrupts: Option<String>,
    pub interrupts_at: Option<Instant>,
    /// 저절로 다시 켜지 않는 까닭(덮개·화면 잠·전체 화면) — 끊길 일과 같은 박자로 잰다.
    pub blocker: Option<String>,
    /// 창이 하나도 안 보이기 시작한 때 — 저절로 다시 켜기가 본다.
    #[cfg(any(target_os = "macos", windows))]
    pub hidden_since: Option<Instant>,
    /// 알림 위에서 위로 민 거리 — 일정 넘게 밀면 숨긴다.
    pub swipe: f32,
    /// 리그 — 이 단계에서 이미 눌렀다.
    pub pressed: bool,
    pub shots: u32,
    /// 「내 기기」가 묻지 않고 받기 시작한 버전.
    pub fetched_on_its_own: Option<OwnFetch>,
}

/// 같은 버전을 저절로 받아 보는 횟수. 망이 잠깐 끊긴 것은 다음 확인 때 다시 받고, 늘 실패하는 버전은 되풀이해 받지 않는다.
const OWN_FETCHES: u8 = 3;

pub(crate) struct OwnFetch {
    version: String,
    tries: u8,
    failed: bool,
}

impl OwnFetch {
    /// 단계를 보고 저절로 받을지 정한다 — 처음 찾았거나 앞서 받다 실패했을 때만. 사람이 그만둔 버전은 다시 받지 않는다.
    pub(crate) fn due(own: &mut Option<OwnFetch>, stage: Option<&Stage>) -> bool {
        match (stage, own.as_mut()) {
            (Some(Stage::Failed { .. }), Some(own)) => {
                own.failed = true;
                false
            }
            (Some(Stage::Found { version, .. }), Some(own)) if own.version == *version => {
                let again = own.failed && own.tries < OWN_FETCHES;
                if again {
                    own.tries += 1;
                    own.failed = false;
                }
                again
            }
            (Some(Stage::Found { version, .. }), _) => {
                *own = Some(OwnFetch { version: version.clone(), tries: 1, failed: false });
                true
            }
            _ => false,
        }
    }
}

impl Shown {
    /// 단계가 바뀌면 시각을 새로 잡는다. 저절로 걷힐 때가 됐으면 `true`.
    pub(crate) fn observe(&mut self, stage: Option<&Stage>, now: Instant) -> bool {
        if self.stage.as_ref() != stage {
            self.stage = stage.cloned();
            self.since = stage.map(|_| now);
            self.pressed = false;
            // 앞 단계에서 잰 끊길 일로 새 준비 카드가 저절로 다시 켜지 않게 다시 잰다.
            self.interrupts = None;
            self.interrupts_at = None;
            self.blocker = None;
            set_measured(None, None);
            set_missed(false);
        }
        match (stage.and_then(lingers), self.since) {
            (Some(d), Some(at)) => now.duration_since(at) >= d,
            _ => false,
        }
    }

    pub(crate) fn facts(&self) -> Facts {
        Facts { interrupts: self.interrupts.clone(), blocker: self.blocker.clone(), ..Facts::here() }
    }

    pub(crate) fn hit(&self, p: (f32, f32)) -> Option<Action> {
        let inside = |r: &Rect| p.0 >= r.0 && p.0 <= r.0 + r.2 && p.1 >= r.1 && p.1 <= r.1 + r.3;
        self.hits.iter().find(|(_, r)| inside(r)).map(|(a, _)| *a)
    }

    pub(crate) fn covers(&self, p: (f32, f32)) -> bool {
        self.card.is_some_and(|r| p.0 >= r.0 && p.0 <= r.0 + r.2 && p.1 >= r.1 && p.1 <= r.1 + r.3)
    }
}

/// 업데이트 리그(`docs/verify-app.md`) — 단계가 `after` 만큼 그대로면 누를 단추. 이름을 주면 그 단추, 아니면 주 단추.
pub(crate) fn rig_choice(c: &Content, wanted: Option<&str>) -> Option<Action> {
    if let Some(name) = wanted {
        return c.buttons.iter().find(|(label, _)| *label == name).map(|(_, a)| *a);
    }
    c.buttons.last().map(|(_, a)| *a)
}

/// 업데이터 없는 판(dev·검증 리그)에서 카드 흐름을 보는 길 — `KASATERM_FAKE_UPDATE=<버전>` 이면 켠 뒤 한 번 「찾음」을
/// 세우고(`KASATERM_FAKE_UPDATE_QUIET` 면 안 세운다), 단추마다 다음 단계로 넘긴다. 「지금 확인」은 0.5초 찾다가 그 판을 찾는다(`latest` 면 「최신」).
/// 받기는 2초에 걸쳐 차오르고, 다시 켜기는 1.5초 뒤 「바뀌었어요」로 끝난다.
static FAKE: Mutex<Option<(String, Instant)>> = Mutex::new(None);

fn fake_version() -> Option<String> {
    std::env::var("KASATERM_FAKE_UPDATE").ok().filter(|v| !v.is_empty())
}

pub(crate) fn fake_feed() -> bool {
    fake_version().is_some()
}

pub(crate) fn fake_tick() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if !STARTED.swap(true, Ordering::SeqCst) {
        // 가짜 피드도 기기 설정의 자동 받기를 따른다 — 리그가 기본값(켬)과 끈 기기 길을 둘 다 본다.
        if fake_feed() {
            set_automatic(crate::version::update_policy().automatic);
        }
        if let Some(v) = fake_version().filter(|v| v != "latest") {
            if std::env::var_os("KASATERM_FAKE_UPDATE_QUIET").is_none() {
                post(Some(Stage::Found { version: v, note: None }));
            }
        }
        return;
    }
    let Some((version, at)) = FAKE.lock().ok().and_then(|f| f.clone()) else { return };
    let elapsed = at.elapsed();
    match current() {
        Some(Stage::Checking) if elapsed >= Duration::from_millis(500) => post(Some(match fake_version() {
            Some(v) if v != "latest" => Stage::Found { version: v, note: None },
            _ => Stage::Latest,
        })),
        Some(Stage::Downloading { total, .. }) => {
            if elapsed >= Duration::from_secs(2) {
                post(Some(Stage::Ready { version }));
            } else {
                let got = (total as f64 * elapsed.as_secs_f64() / 2.0) as u64;
                post(Some(Stage::Downloading { version, got, total }));
            }
        }
        Some(Stage::Installing { .. }) if elapsed >= Duration::from_millis(1500) => post(Some(Stage::Installed { version })),
        _ => {}
    }
}

pub(crate) fn fake_respond(action: Action) {
    if action == Action::Check {
        if let Ok(mut f) = FAKE.lock() {
            *f = Some((String::new(), Instant::now()));
        }
        post(Some(Stage::Checking));
        return;
    }
    let version = match current() {
        Some(Stage::Found { version, .. } | Stage::Ready { version } | Stage::Downloading { version, .. }) => version,
        _ => {
            post(None);
            return;
        }
    };
    if let Ok(mut f) = FAKE.lock() {
        *f = Some((version.clone(), Instant::now()));
    }
    post(match action {
        Action::Download => Some(Stage::Downloading { version, got: 0, total: 24 << 20 }),
        Action::Relaunch => Some(Stage::Installing { version }),
        _ => None,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts { later_installs: true, ..Default::default() }
    }

    #[test]
    fn a_broken_download_is_fetched_again_but_not_forever() {
        let found = |v: &str| Stage::Found { version: v.into(), note: None };
        let failed = Stage::Failed { message: "망이 끊겼어요".into() };
        let mut own = None;
        assert!(OwnFetch::due(&mut own, Some(&found("1.0.0"))));
        assert!(!OwnFetch::due(&mut own, Some(&found("1.0.0"))), "받기를 누른 직후");
        assert!(!OwnFetch::due(&mut own, None));
        assert!(!OwnFetch::due(&mut own, Some(&found("1.0.0"))), "사람이 그만뒀다");
        for _ in 1..OWN_FETCHES {
            assert!(!OwnFetch::due(&mut own, Some(&failed)));
            assert!(OwnFetch::due(&mut own, Some(&found("1.0.0"))));
        }
        assert!(!OwnFetch::due(&mut own, Some(&failed)));
        assert!(!OwnFetch::due(&mut own, Some(&found("1.0.0"))), "늘 실패하는 버전");
        assert!(OwnFetch::due(&mut own, Some(&found("1.0.1"))));
    }

    #[test]
    fn only_a_version_that_is_waiting_gives_way_to_a_newer_one() {
        let held = |version: &str| [Stage::Found { version: version.into(), note: None }, Stage::Ready { version: version.into() }];
        assert!(gives_way(None, "0.2.395"));
        for stage in held("0.2.394") {
            assert!(gives_way(Some(&stage), "0.2.395"));
            assert!(!gives_way(Some(&stage), "0.2.394") && !gives_way(Some(&stage), "0.2.393"));
        }
        for stage in [Stage::Downloading { version: "0.2.394".into(), got: 1, total: 2 }, Stage::Installing { version: "0.2.394".into() },
            Stage::RestartPending { version: "0.2.394".into() }] {
            assert!(!gives_way(Some(&stage), "0.2.395"));
        }
    }

    #[test]
    fn every_stage_says_what_happens_and_offers_a_way_out() {
        let stages = [
            Stage::Checking,
            Stage::Found { version: "0.2.300".into(), note: None },
            Stage::Downloading { version: "0.2.300".into(), got: 5 << 20, total: 20 << 20 },
            Stage::Ready { version: "0.2.300".into() },
            Stage::Latest,
            Stage::Installed { version: "0.2.300".into() },
            Stage::Failed { message: "망이 끊겼어요".into() },
        ];
        for stage in &stages {
            let c = content(stage, &facts());
            assert!(!c.title.is_empty() && !c.body.is_empty(), "{stage:?}");
            assert!(!c.buttons.is_empty(), "누를 것이 없으면 걷을 길도 없다: {stage:?}");
        }
        let down = content(&stages[2], &facts());
        assert_eq!(down.badge, Badge::Fill(0.25));
        assert_eq!(down.body[0], "5.0MB / 20.0MB");
        assert_eq!(content(&stages[0], &facts()).badge, Badge::Spin, "확인 중에는 도는 동그라미");
        assert_eq!(content(&stages[5], &facts()).badge, Badge::Done, "바뀌었으면 체크");
        let unknown = Stage::Downloading { version: "0.2.300".into(), got: 1, total: 0 };
        assert_eq!(content(&unknown, &facts()).badge, Badge::Spin, "끝을 모르면 차는 원 대신 돈다");
    }

    #[test]
    fn ready_names_what_a_relaunch_would_interrupt() {
        let ready = Stage::Ready { version: "0.2.300".into() };
        let calm = content(&ready, &facts());
        assert!(!calm.warn);
        assert_eq!(calm.buttons.last().map(|b| b.1), Some(Action::Relaunch));
        let busy = content(&ready, &Facts { interrupts: Some("일하는 창: 스즈 외 1개".into()), later_installs: false, ..facts() });
        assert!(busy.warn && busy.body[0].contains("스즈 외 1개"));
        assert_eq!(busy.buttons.last().map(|b| b.0), Some("그래도 다시 켜기"));
        if unattended() {
            assert!(busy.body[1].contains("다시 알려"), "끌 때 설치하지 않으면 다시 알린다");
            let alone = content(&ready, &Facts { on_its_own: true, ..facts() });
            assert!(alone.body[1].contains("저절로"), "쉴 때 저절로 다시 켜는 기기는 그렇게 말한다");
            assert!(calm.buttons.iter().any(|b| b.1 == Action::RelaunchWhenIdle));
        } else {
            assert!(calm.body[0].contains("관리자 확인") && calm.body[1].contains("저절로 다시 켜지 않아요"));
            assert!(!calm.buttons.iter().any(|b| b.1 == Action::RelaunchWhenIdle), "Windows 는 사람 없이 끝낼 수 없다");
        }
    }

    #[test]
    fn relaunch_when_idle_waits_for_that_version_and_says_what_it_waits_for() {
        let ready = Stage::Ready { version: "0.2.300".into() };
        let chosen = || Facts { when_idle: Some("0.2.300".into()), ..facts() };
        let waiting = content(&ready, &Facts { interrupts: Some("일하는 창: 스즈".into()), ..chosen() });
        assert!(waiting.title.starts_with("쉴 때") && waiting.body[0].contains("스즈"));
        assert_eq!(waiting.buttons.iter().map(|b| b.1).collect::<Vec<_>>(), [Action::StopWaiting, Action::Relaunch]);
        let blocked = content(&ready, &Facts { blocker: Some("덮개가 닫혔거나 화면이 잠들어 있어요".into()), ..chosen() });
        assert!(blocked.body[0].contains("덮개"));
        assert!(content(&ready, &chosen()).body[0].contains("5분 동안 안 쓰면"), "기다릴 것이 없으면 쉬기만 기다린다");
        assert!(keeps_waiting(Some(&ready), Some("0.2.300")), "같은 판의 준비됨을 다시 알려도 기다림은 남는다");
        assert!(!keeps_waiting(Some(&Stage::Ready { version: "0.2.301".into() }), Some("0.2.300")), "더 새 버전이 오면 다시 고른다");
        assert!(!keeps_waiting(Some(&Stage::Installing { version: "0.2.300".into() }), Some("0.2.300")));
    }

    #[test]
    fn the_notice_only_asks_when_a_person_has_to_act() {
        let auto = Facts { automatic: true, ..facts() };
        let manual = Facts { automatic: false, ..facts() };
        let found = Stage::Found { version: "1.0.0".into(), note: None };
        let ready = Stage::Ready { version: "1.0.0".into() };
        let shown = |stage: &Stage, facts: &Facts, asked: bool| notice_content(stage, facts, asked, false);
        assert!(shown(&Stage::Checking, &auto, true).is_none(), "빠른 확인은 「찾는 중」을 번쩍이지 않는다");
        assert!(shown(&Stage::Latest, &auto, false).is_none());
        assert!(shown(&Stage::Latest, &auto, true).is_some(), "메뉴에서 누른 확인은 결과를 바로 말한다");
        assert!(shown(&found, &auto, false).is_none(), "자동 받기는 묻지 않고 받는다");
        assert!(shown(&found, &manual, false).is_some(), "끈 기기는 받을지 묻는다");
        let downloading = Stage::Downloading { version: "1.0.0".into(), got: 1, total: 2 };
        assert!(shown(&downloading, &auto, false).is_none() && shown(&downloading, &auto, true).is_some());
        if unattended() {
            assert!(shown(&ready, &auto, false).is_none(), "창이 안 보일 때 저절로 다시 켠다");
            let busy = Facts { interrupts: Some("일하는 창: 스즈".into()), ..auto.clone() };
            assert!(shown(&ready, &busy, false).is_none(), "끊길 일만으로는 묻지 않는다 — 안 보일 때 못 켠 뒤에 묻는다");
            let missed = shown(&ready, &Facts { missed: true, ..busy }, false).expect("못 켰으면 묻는다");
            assert!(missed.warn && missed.body[0].contains("스즈"));
            let lid = Facts { blocker: Some("덮개가 닫혔거나 화면이 잠들어 있어요".into()), ..auto.clone() };
            assert!(shown(&ready, &lid, false).is_none(), "덮개·화면 잠은 알림 없이 기다린다");
            assert!(shown(&ready, &manual, false).is_some(), "끈 기기는 다시 켤지 묻는다");
            assert!(shown(&ready, &Facts { when_idle: Some("1.0.0".into()), ..manual.clone() }, false).is_none(), "쉴 때를 골랐으면 숨는다");
        } else {
            assert!(shown(&ready, &auto, false).is_some(), "Windows 는 사람이 누르고 관리자 확인을 해야 끝난다");
        }
        assert!(notice_content(&ready, &manual, false, true).is_none(), "숨긴 알림은 다시 안 선다");
        let done = shown(&Stage::Installed { version: "1.0.0".into() }, &auto, false).expect("바뀌었으면 알린다");
        assert_eq!(done.badge, Badge::Done);
        for stage in [&found, &ready, &Stage::Latest, &Stage::Failed { message: "x".into() }] {
            if let Some(c) = shown(stage, &manual, true) {
                assert!(!c.buttons.iter().any(|b| matches!(b.1, Action::Later | Action::Close)), "닫기는 ×·위로 밀기가 한다: {stage:?}");
            }
        }
    }

    #[test]
    fn a_failed_update_offers_another_try_everywhere_it_is_shown() {
        let failed = Stage::Failed { message: "망이 끊겼어요".into() };
        assert_eq!(content(&failed, &facts()).buttons, [("닫기", Action::Close), ("다시 시도", Action::Check)]);
        let row = settings_content(Some(&failed), &facts(), None, SystemTime::now());
        assert!(row.buttons.contains(&("다시 시도", Action::Check)) && row.body[0].contains("망이 끊겼어요"));
        let notice = notice_content(&failed, &facts(), false, false).expect("실패는 알린다");
        assert_eq!(notice.buttons, [("다시 시도", Action::Check)]);
    }

    #[test]
    fn settings_row_always_shows_the_version_and_when_it_last_looked() {
        let now = SystemTime::now();
        let checked = now - Duration::from_secs(180);
        let row = settings_content(None, &facts(), Some(checked), now);
        if !crate::version::is_local_build() {
            assert_eq!(row.title, "최신 버전이에요");
            assert!(row.body[0].ends_with("3분 전 확인"));
            assert_eq!(row.badge, Badge::Done);
        }
        assert_eq!(row.buttons, [("지금 확인", Action::Check)]);
        let checking = settings_content(Some(&Stage::Checking), &facts(), Some(checked), now);
        assert!(checking.disabled && checking.badge == Badge::Spin, "확인하는 동안 단추는 흐리고 동그라미가 돈다");
        assert_eq!(ago(now, now), "방금");
        assert_eq!(ago(now - Duration::from_secs(7200), now), "2시간 전");
    }

    #[test]
    fn notices_without_a_decision_clear_themselves() {
        let mut shown = Shown::default();
        let t0 = Instant::now();
        assert!(!shown.observe(Some(&Stage::Latest), t0));
        assert!(shown.observe(Some(&Stage::Latest), t0 + Duration::from_secs(5)));
        let found = Stage::Found { version: "1.0.0".into(), note: None };
        assert!(!shown.observe(Some(&found), t0 + Duration::from_secs(5)));
        assert!(!shown.observe(Some(&found), t0 + Duration::from_secs(600)), "결정이 필요한 카드는 기다린다");
    }

    #[test]
    fn the_rig_presses_the_named_or_primary_button() {
        let c = content(&Stage::Found { version: "1.0.0".into(), note: None }, &facts());
        assert_eq!(rig_choice(&c, None), Some(Action::Download));
        assert_eq!(rig_choice(&c, Some("나중에")), Some(Action::Later));
        assert_eq!(rig_choice(&c, Some("없는 단추")), None);
    }

    #[test]
    fn a_stage_change_crossfades_faster_into_work_than_back_to_rest() {
        let t0 = Instant::now();
        let mut m = Morph::default();
        let latest = content(&Stage::Latest, &facts());
        let checking = content(&Stage::Checking, &facts());
        m.update(Some(latest.clone()), t0);
        m.update(Some(checking.clone()), t0 + Duration::from_secs(5));
        assert_eq!(m.response, RESPONSE_ENTER);
        let (from, to, _) = m.badges(t0 + Duration::from_millis(5_050));
        assert_eq!((from, to), (Some(Badge::Done), Some(Badge::Spin)), "배지는 교차한다");
        assert_eq!(m.badges(t0 + Duration::from_millis(5_120)).0, None, "바쁜 쪽 배지는 100ms 에 다 바뀐다");
        m.update(Some(latest), t0 + Duration::from_secs(10));
        assert_eq!(m.response, RESPONSE_SETTLE);
        let mid = t0 + Duration::from_millis(10_150);
        let [(prev, a), (cur, b)] = m.layers(mid);
        assert_eq!((prev.map(|c| c.badge), cur.map(|c| c.badge)), (Some(Badge::Spin), Some(Badge::Done)));
        assert!((a + b - 1.0).abs() < 1e-6 && b > 0.3 && b < 0.7, "150ms 에 절반쯤 — {b}");
        let progress = |got| content(&Stage::Downloading { version: "1.0.0".into(), got, total: 100 }, &facts());
        m.update(Some(progress(10)), t0 + Duration::from_secs(20));
        let started = m.since;
        m.update(Some(progress(50)), t0 + Duration::from_secs(21));
        assert_eq!(m.since, started, "받은 양만 바뀐 것은 교차하지 않는다");
        assert_eq!(m.shown().map(|c| c.badge), Some(Badge::Fill(0.5)));
    }

    #[test]
    fn a_closed_card_fades_out_before_it_gives_up_its_place() {
        let t0 = Instant::now();
        let mut m = Morph::default();
        m.update(Some(content(&Stage::Latest, &facts())), t0);
        m.update(None, t0 + Duration::from_secs(5));
        assert!(m.visible(t0 + Duration::from_millis(5_100)).is_some(), "걷히는 동안 자리를 지킨다");
        assert!(m.visible(t0 + Duration::from_secs(7)).is_none());
    }

    #[test]
    fn badge_frames_cover_every_step_and_the_spinner_head_is_brightest() {
        for i in 0..SPIN_FRAMES {
            assert!(frame_svg(&format!("update-spin-{i}")).is_some());
        }
        for i in 0..=FILL_STEPS {
            assert!(frame_svg(&format!("update-fill-{i}")).is_some());
        }
        assert!(frame_svg("update-check").is_some() && frame_svg("check").is_none());
        assert!((spoke_alpha(0.0) - 1.0).abs() < 1e-6);
        assert!(spoke_alpha(1.0) > spoke_alpha(3.0) && spoke_alpha(3.0) > spoke_alpha(6.0));
        assert!((spoke_alpha(7.999) - 1.0).abs() < 0.01, "다음 차례 직전에 다시 차오른다");
        for i in 0..SPIN_FRAMES {
            let png = gpu::GpuRenderer::rasterize_icon(frame_svg(&format!("update-spin-{i}")).unwrap(), 32);
            assert!(png.is_some_and(|px| px.chunks_exact(4).any(|p| p[3] > 200)), "frame {i}");
        }
    }
}
