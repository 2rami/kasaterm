//! 원본 격자는 쓰는 쪽을 따른다(tmux `window-size latest`). 정본 규칙은 docs/mirror-render.md
//! 「원본 크기를 잡는 칸」.
//!
//! PC 거울은 보는 칸 크기로 원본 PTY 를 잡고, 다른 쪽(원본 기기의 사람·다른 거울)이 만지면 비켜 선다. 비켜 선
//! 거울은 이 기기 앞에 사람이 돌아온 신호 — 만지기·창 초점·칸 위 포인터·다시 보기·잠깨기 — 로 되찾고, 그동안은
//! 「다른 기기 크기」 표시를 띄운다. 사람이 대화·명령 묶음을 선택한 동안에는 원본 크기를 잡지 않는다.
//! 원본 기기의 칸도 같다 — 다른 기기 거울이 크기를 쥔 이 기기 칸은 같은 계기로 제 크기를 되찾는다(Rex 처럼 보자마자).
//! 옛 호스트는 이 규칙을 몰라 `touch_source` 가 아무것도 안 보낸다.
use super::*;
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use winit::event::{ElementState, MouseButton, WindowEvent};

/// 잡을 일이 생기고 이만큼 그대로여야 잡는다 — 판정이 잠깐 스친 것으로 원본 화면을 흔들지 않게.
const SETTLE: Duration = Duration::from_millis(1200);
/// 보기 시작한 뒤 이만큼은 「보기 시작」이다 — 셸 통합 여부처럼 늦게 오는 판정도 그 안이면 잡는다.
const VIEW_START: Duration = Duration::from_secs(6);
/// 포인터가 실제로 이만큼 움직여야 사람 손이다 — 칸 배치가 바뀌어 커서 밑 칸이 바뀐 것은 손이 아니다.
const POINTER_MOVE_PX: f32 = 8.0;
/// 칸에 들어와 이만큼은 머물러야 한다 — 다른 칸으로 가는 길에 스친 칸의 원본을 흔들지 않게.
const POINTER_DWELL: Duration = Duration::from_millis(150);
/// 앞에 있지 않은 창은 더 머물러야 한다 — 다른 창으로 가는 길에 지나는 일이 잦다.
const POINTER_DWELL_BEHIND: Duration = Duration::from_millis(300);
/// 다른 쪽이 방금 가져갔으면 이만큼은 포인터로 도로 빼앗지 않는다.
const LOST_COOLDOWN: Duration = Duration::from_millis(600);
/// 포인터로 되찾은 것을 이 안에 다시 빼앗기면 두 기기를 오가는 중이다 — 다음 되찾기를 `CONTEST_REST` 만큼 늦춘다.
/// 아주 막지는 않는다: 한 사람이 기기 둘을 오가도 똑같이 보여, 막아 두면 누를 때까지 크기가 안 돌아왔다(2026-12-22).
const CONTEST: Duration = Duration::from_secs(5);
const CONTEST_REST: Duration = Duration::from_millis(2500);
/// 「다른 기기 크기」는 이만큼 그대로일 때 띄우고, 「크기 맞추는 중」은 맞추기가 이만큼 걸릴 때만 띄운다 —
/// 금방 맞춰지는 크기와 탭을 오가는 동안 표시가 깜빡이지 않게.
const BADGE_AFTER: Duration = Duration::from_millis(400);
/// 시스템이 잠들었다 깼다고 볼 벽시계 건너뜀.
const SLEEP_GAP: Duration = Duration::from_secs(10);
const WAKE_TICK: Duration = Duration::from_secs(2);

/// 거울 칸 위에 띄우는 원본 크기 표시.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SourceBadge {
    /// 다른 기기가 원본 격자를 쥐고 있어 이 칸과 크기가 다르다 — 누르면 되찾는다.
    Elsewhere,
    /// 되찾아 원본이 이 칸 크기로 다시 그리는 중.
    Fitting,
}

impl SourceBadge {
    /// 긴 말부터 — 칸이 좁으면 짧은 말로 줄인다.
    fn labels(self) -> &'static [&'static str] {
        match self {
            Self::Elsewhere => &["다른 기기 크기 · 눌러서 맞추기", "다른 기기 크기"],
            Self::Fitting => &["크기 맞추는 중"],
        }
    }
}

const BADGE_H: f32 = 24.0;
const BADGE_FONT: f32 = 12.0;
const BADGE_PAD: f32 = 10.0;
const BADGE_INSET: f32 = 8.0;

/// 거울 칸 본문 오른쪽 위에 표시를 그린다. 원본이 칸보다 작으면 비는 자리고, 크면 글이 왼쪽에 몰려 대개 빈 자리다 —
/// 오른쪽 아래는 원본 TUI 의 입력 줄·상태줄과 겹쳤다. 누름 영역을 돌려준다. 자리가 모자라 안 그렸으면 `None`.
pub(crate) fn paint_badge(g: &mut gpu::GpuRenderer, (x, y, w, h): (f32, f32, f32, f32), badge: SourceBadge) -> Option<(f32, f32, f32, f32)> {
    let room = w - BADGE_INSET * 2.0;
    let (label, text_w) = badge.labels().iter()
        .map(|label| crate::native_strings::text(label).into_owned())
        .map(|label| {
            let width = g.measure_chrome_text(&label, BADGE_FONT, false);
            (label, width)
        })
        .find(|(_, width)| width + BADGE_PAD * 2.0 <= room)?;
    if h < BADGE_H + BADGE_INSET * 2.0 {
        return None;
    }
    let bw = text_w + BADGE_PAD * 2.0;
    let (bx, by) = ((x + w - BADGE_INSET - bw).round(), (y + BADGE_INSET).round());
    crate::panel_rect_outlined(g, bx, by, bw, BADGE_H, theme::radius_sm(), theme::surface_active());
    let color = match badge {
        SourceBadge::Elsewhere => theme::text(),
        SourceBadge::Fitting => theme::text_dim(),
    };
    g.draw_text(bx + BADGE_PAD, by + (BADGE_H - BADGE_FONT) / 2.0, &label,
        gpu::DrawOpts { font_size: BADGE_FONT, color, bold: false, italic: false });
    Some((bx, by, bw, BADGE_H))
}

/// 포인터가 올라 있는 거울 칸.
struct PointerOver {
    tab: String,
    entered: Instant,
    last: (f32, f32),
    /// 이때부터의 움직임만 센다 — 들어온 때, 또는 다른 쪽이 가져가고 기다림이 끝난 때.
    armed: Instant,
    moved: f32,
    /// 이 `armed` 로 이미 되찾았다 — 다시 빼앗기기 전에는 또 안 보낸다.
    claimed: Option<Instant>,
}

/// 보는 동안 원본 격자를 쥐는 거울들(탭 pid).
#[derive(Default)]
pub(crate) struct ViewHold {
    /// 보이는 거울과 보이기 시작한 때.
    seen: HashMap<String, Instant>,
    /// 잡을 일이 생긴 때.
    wanting: HashMap<String, Instant>,
    /// 보는 동안이라 쥔 거울 — 안 보이거나 다시 그릴 수 있게 되면 놓는다.
    holding: HashSet<String>,
    /// 원본 사람이 되찾았거나 저쪽에서 띄운 앱이라 비켜 둔 거울과 비킨 때 — 이 기기 앞에 사람이 돌아온 신호가
    /// 올 때까지 안 잡는다.
    yielded: HashMap<String, Instant>,
    pointer: Option<PointerOver>,
    /// 포인터로 되찾은 때.
    pointer_took: HashMap<String, Instant>,
    /// 사람 손(키·누름·초점)이 닿은 거울 — 입력 길은 `&self` 라 여기 모았다가 `step` 이 다툼 표시를 거둔다.
    touched: RefCell<HashSet<String>>,
    /// 떠 있는 표시와 크기 맞추기를 시작한 때.
    shown: HashMap<String, SourceBadge>,
    fitting: HashMap<String, Instant>,
}

impl ViewHold {
    /// `seen` 은 지금 보이는 거울, `want` 는 그중 원본 크기를 잡아야 하는 것, `focused` 는 초점 탭.
    pub(crate) fn step(&mut self, seen: &HashSet<String>, want: &HashSet<String>, focused: Option<&str>, now: Instant) {
        self.seen.retain(|tab, _| seen.contains(tab));
        for tab in seen {
            self.seen.entry(tab.clone()).or_insert(now);
        }
        // 안 보게 됐다가 다시 보는 것은 다시 보기 시작한 것이다 — 비켜 섰던 것·다툼을 잊는다.
        self.yielded.retain(|tab, _| seen.contains(tab));
        self.pointer_took.retain(|tab, _| seen.contains(tab));
        self.shown.retain(|tab, _| seen.contains(tab));
        self.fitting.retain(|tab, _| seen.contains(tab));
        for tab in self.touched.take() {
            self.pointer_took.remove(&tab);
        }
        self.wanting.retain(|tab, _| want.contains(tab));
        for tab in self.holding.clone() {
            if !want.contains(&tab) {
                kasa_remote::remote::restore_source(&tab);
                self.holding.remove(&tab);
            } else if kasa_remote::remote::held_source_size(&tab).is_none() {
                self.holding.remove(&tab);
                self.yielded.insert(tab, now);
            }
        }
        for tab in want {
            if self.holding.contains(tab) {
                continue;
            }
            // 사람이 이 칸을 만져 이미 쥐었다.
            if kasa_remote::remote::held_source_size(tab).is_some() {
                self.yielded.remove(tab);
                self.holding.insert(tab.clone());
                continue;
            }
            if self.yielded.contains_key(tab) {
                continue;
            }
            if !self.wanting.contains_key(tab) {
                // 한참 보던 칸에 이제야 잡을 일이 생긴 것은 저쪽 사람이 앱을 띄운 것이다 — 여기 초점이 아니면 비킨다.
                let viewing_since = self.seen.get(tab).copied().unwrap_or(now);
                if now.duration_since(viewing_since) > VIEW_START && focused != Some(tab.as_str()) {
                    self.yielded.insert(tab.clone(), now);
                    continue;
                }
                self.wanting.insert(tab.clone(), now);
            }
            if self.wanting.get(tab).is_some_and(|t| now.duration_since(*t) >= SETTLE) && kasa_remote::remote::touch_source(tab) {
                self.holding.insert(tab.clone());
            }
        }
    }

    /// 원본 쪽: `seen` 은 보이는 이 기기 칸, `taken` 은 그중 다른 기기 거울이 크기를 쥔 것. 쥔 것을 처음 본 때를
    /// 빼앗긴 때로 적는다 — 포인터의 기다림과 다툼 판정이 거울 쪽과 같은 시계를 쓴다.
    pub(crate) fn step_source(&mut self, seen: &HashSet<String>, taken: &HashSet<String>, now: Instant) {
        self.seen.retain(|tab, _| seen.contains(tab));
        for tab in seen {
            self.seen.entry(tab.clone()).or_insert(now);
        }
        self.yielded.retain(|tab, _| taken.contains(tab));
        for tab in taken {
            self.yielded.entry(tab.clone()).or_insert(now);
        }
        self.pointer_took.retain(|tab, _| seen.contains(tab));
        self.shown.retain(|tab, _| taken.contains(tab));
        for tab in self.touched.take() {
            self.pointer_took.remove(&tab);
        }
    }

    pub(crate) fn any_yielded(&self) -> bool {
        !self.yielded.is_empty()
    }

    /// 이 기기에서 사람 손이 닿았다 — 포인터 다툼으로 늦춰 둔 것을 푼다.
    pub(crate) fn note_touch(&self, tab: &str) {
        self.touched.borrow_mut().insert(tab.to_owned());
    }

    /// 포인터가 `tab` 거울 칸 위에서 `at` 으로 움직였다(거울 칸이 아니면 `None`).
    fn pointer_moved(&mut self, tab: Option<&str>, at: (f32, f32), lost: Option<Instant>, now: Instant) {
        let Some(tab) = tab else {
            self.pointer = None;
            return;
        };
        let pointer = match &mut self.pointer {
            Some(p) if p.tab == tab => p,
            _ => {
                self.pointer = Some(PointerOver { tab: tab.to_owned(), entered: now, last: at, armed: now, moved: 0.0, claimed: None });
                return;
            }
        };
        let step = ((at.0 - pointer.last.0).powi(2) + (at.1 - pointer.last.1).powi(2)).sqrt();
        pointer.last = at;
        let armed = lost.map_or(pointer.entered, |lost| {
            let snatched = self.pointer_took.get(tab).is_some_and(|took| lost > *took && lost.duration_since(*took) < CONTEST);
            pointer.entered.max(lost + if snatched { CONTEST_REST } else { LOST_COOLDOWN })
        });
        if now < armed {
            return;
        }
        if pointer.armed < armed {
            pointer.armed = armed;
            pointer.moved = 0.0;
        }
        pointer.moved += step;
    }

    /// 포인터가 되찾을 거울 칸. 칸 위에서 실제로 움직였을 때 한 번만 낸다. 앞에 있지 않은 창은 조금 더 머물러야 한다.
    fn pointer_claim(&mut self, window_focused: bool, now: Instant) -> Option<String> {
        let pointer = self.pointer.as_mut()?;
        let dwell = if window_focused { POINTER_DWELL } else { POINTER_DWELL_BEHIND };
        if pointer.claimed == Some(pointer.armed) || pointer.moved < POINTER_MOVE_PX
            || now.duration_since(pointer.entered) < dwell
        {
            return None;
        }
        pointer.claimed = Some(pointer.armed);
        let tab = pointer.tab.clone();
        kasa_remote::remote::held_source_size(&tab).is_none().then_some(tab)
    }

    fn pointer_left(&mut self) {
        self.pointer = None;
    }

    /// 이 거울 칸에 띄울 표시. `size` 는 지금 원본 격자, `target` 은 이 칸이 바라는 크기, `held` 는 쥔 크기.
    pub(crate) fn badge(&mut self, tab: &str, size: (u16, u16), target: Option<(u16, u16)>, held: Option<(u16, u16)>, now: Instant) -> Option<SourceBadge> {
        let fitting = held.is_some_and(|held| held != size);
        let fit_since = if fitting { Some(*self.fitting.entry(tab.to_owned()).or_insert(now)) } else {
            self.fitting.remove(tab);
            None
        };
        let elsewhere = held.is_none()
            && target.is_some_and(|target| target != size)
            && self.yielded.get(tab).is_some_and(|since| now.duration_since(*since) >= BADGE_AFTER);
        let was_shown = self.shown.contains_key(tab);
        let badge = match fit_since {
            Some(since) if was_shown || now.duration_since(since) >= BADGE_AFTER => Some(SourceBadge::Fitting),
            _ if elsewhere => Some(SourceBadge::Elsewhere),
            _ => None,
        };
        match badge {
            Some(badge) => self.shown.insert(tab.to_owned(), badge),
            None => self.shown.remove(tab),
        };
        badge
    }

    pub(crate) fn shown_badge(&self, tab: &str) -> Option<SourceBadge> {
        self.shown.get(tab).copied()
    }

    /// 표시가 바뀔 다음 시각 — 한가한 창도 그때 한 번 더 그려야 빼앗긴 것을 적고 표시를 띄운다.
    pub(crate) fn badge_deadline(&self, now: Instant) -> Option<Instant> {
        let lost = self.holding.iter().any(|tab| kasa_remote::remote::held_source_size(tab).is_none())
            .then(|| now + crate::mirror_render::CHECK_EVERY);
        let unshown = |since: &HashMap<String, Instant>| -> Vec<Instant> {
            since.iter().filter(|(tab, _)| !self.shown.contains_key(*tab)).map(|(_, at)| *at + BADGE_AFTER).collect()
        };
        lost.into_iter().chain(unshown(&self.yielded)).chain(unshown(&self.fitting)).filter(|at| *at > now).min()
    }
}

/// 벽시계가 쉬는 동안 시스템이 잠들었다 깼다(`wake_watch`).
static WOKE: AtomicBool = AtomicBool::new(false);

/// 짧게 자는 스레드가 깰 때마다 벽시계를 본다 — 시스템이 잠들면 스레드도 멈춰서, 깨어난 뒤의 벽시계가 쉰 시간보다
/// 크게 건너뛴다. 맥·Windows·리눅스 어디서나 같은 길이고, 잠든 동안 거울 연결이 끊겨 원본이 다른 쪽 크기로
/// 돌아갔어도 깨어난 기기 앞의 사람이 그 크기를 보게 두지 않는다.
fn wake_watch(proxy: EventLoopProxy<UserEvent>) {
    let _ = std::thread::Builder::new().name("mirror-wake".into()).spawn(move || {
        let mut last = std::time::SystemTime::now();
        loop {
            std::thread::sleep(WAKE_TICK);
            let now = std::time::SystemTime::now();
            if slept(last, now) {
                note_wake();
                let _ = proxy.send_event(UserEvent::Redraw);
            }
            last = now;
        }
    });
}

pub(crate) fn note_wake() {
    WOKE.store(true, Ordering::Release);
}

fn slept(before: std::time::SystemTime, after: std::time::SystemTime) -> bool {
    after.duration_since(before).is_ok_and(|gap| gap >= WAKE_TICK + SLEEP_GAP)
}

/// 사람 손이 닿은 이벤트 한 묶음 — 이벤트 처리가 끝난 뒤(`about_to_wait`) 초점이
/// 어디로 갔는지 보고 판정한다. 이벤트 처리 중에는 초점이 아직 안 옮겨졌다.
#[derive(Clone, Debug, Default)]
pub(crate) struct HumanTouch {
    before: Option<String>,
    click: Option<(f32, f32)>,
}

impl App {
    /// 사람이 이 칸을 만졌다. 다시 그릴 수 없는 거울이면 원본을 이 칸 크기로, 원본이면 뷰어가 쥔 크기를 거둔다.
    pub(crate) fn touch_surface_size(&self, surface: &str) {
        if kasa_remote::remote::is_view_pane(surface) {
            // 대화·명령 묶음은 원본 크기 없이 다시 짓는다 — docs/mirror-render.md. 입력마다 불리는 자리라
            // 판정은 ws 를 기다리지 않는다(쥐고 부른 자리면 판정을 모르는 거울처럼 다룬다).
            let needs = match self.ws.try_lock() {
                Ok(ws) => ws.panes.keys().find(|id| ws.active_tab_pid(id) == surface).is_some_and(|id| self.mirror_needs_source(id, surface)),
                Err(_) => false,
            };
            if needs || self.mirror_kind(surface) == crate::mirror_render::MirrorKind::Grid {
                self.mirror_views.hold.note_touch(surface);
                kasa_remote::remote::touch_source(surface);
            }
        } else if let Some(session) = self.pty.get(surface) {
            self.mirror_views.source.note_touch(surface);
            if session.has_viewer_size_control() {
                let _ = session.reclaim_viewer_sizes();
            }
        }
    }

    /// 다른 기기 거울이 쥔 이 기기 칸을 제 크기로 되찾는다. 되찾았으면 `true`.
    fn reclaim_source(&self, tab: &str) -> bool {
        self.pty.get(tab).is_some_and(|s| s.has_viewer_size_control() && s.reclaim_viewer_sizes().unwrap_or(false))
    }

    /// 사람이 이 기기 앞에 돌아왔다(창 초점·잠깨기) — 보이는 거울이 다른 기기에 내줬던 원본 크기를 되찾는다.
    pub(crate) fn reclaim_visible_mirrors(&mut self, why: &str) {
        let (_, want) = self.mirror_view_sets();
        let (_, local) = self.source_view_sets();
        let mut taken = Vec::new();
        for tab in &want {
            self.mirror_views.hold.note_touch(tab);
            if kasa_remote::remote::touch_source(tab) {
                taken.push(tab.as_str());
            }
        }
        for tab in &local {
            self.mirror_views.source.note_touch(tab);
            if self.reclaim_source(tab) {
                taken.push(tab.as_str());
            }
        }
        if !taken.is_empty() {
            eprintln!("[mirror-reclaim] {why}: {}", taken.join(","));
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
    }

    /// 창이 잠에서 깬 뒤 처음 돈다. 창이 앞에 있을 때만 — 뒤에 깔린 창은 사람이 초점을 줄 때 되찾는다.
    pub(crate) fn reclaim_after_wake(&mut self) {
        static WATCH: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        // 거울을 본 적 없는 앱에는 지켜볼 스레드를 안 띄운다.
        if self.mirror_views.hold.seen.is_empty() && self.mirror_views.source.yielded.is_empty() {
            return;
        }
        WATCH.get_or_init(|| wake_watch(self.proxy.clone()));
        if WOKE.swap(false, Ordering::AcqRel) && self.window_focused {
            self.reclaim_visible_mirrors("wake");
        }
    }

    /// 포인터가 창 안에서 움직였다. 거울 칸 위에서 실제로 움직이면 그 칸을 되찾는다 — 다른 쪽이 방금 가져갔으면
    /// 기다린다. 맥은 앞에 있지 않은 창의 움직임을 `macos_ui::hover` 가 넘긴다.
    pub(crate) fn mirror_pointer_moved(&mut self, at: (f32, f32)) {
        // 비켜 선 칸이 없으면 되찾을 것도 없다 — 마우스가 움직일 때마다 칸 배치를 다시 재지 않는다.
        if !self.mirror_views.anything_yielded() {
            self.mirror_views.hold.pointer = None;
            self.mirror_views.source.pointer = None;
            return;
        }
        let under = {
            let ws = self.ws.lock().unwrap();
            self.effective_leaf_rects(&ws).into_iter()
                .find(|(_, card)| card.contains_rounded(at.0, at.1, theme::radius_md()))
                .map(|(id, _)| ws.active_tab_pid(&id))
        };
        let now = Instant::now();
        self.source_pointer_moved(under.as_deref(), at, now);
        let tab = under.filter(|tab| self.mirror_views.hold.yielded.contains_key(tab));
        let lost = tab.as_deref().and_then(kasa_remote::remote::source_lost_at);
        let hold = &mut self.mirror_views.hold;
        hold.pointer_moved(tab.as_deref(), at, lost, now);
        let Some(tab) = hold.pointer_claim(self.window_focused, now) else { return };
        if kasa_remote::remote::touch_source(&tab) {
            hold.pointer_took.insert(tab.clone(), now);
            eprintln!("[mirror-reclaim] pointer: {tab}");
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
    }

    /// 원본 쪽 포인터 — 다른 기기 거울이 쥔 이 기기 칸 위에서 실제로 움직이면 제 크기로 되찾는다. 기다림·다툼은
    /// 거울 쪽과 같다.
    fn source_pointer_moved(&mut self, under: Option<&str>, at: (f32, f32), now: Instant) {
        let source = &mut self.mirror_views.source;
        let tab = under.filter(|tab| source.yielded.contains_key(*tab));
        let lost = tab.and_then(|tab| source.yielded.get(tab).copied());
        source.pointer_moved(tab, at, lost, now);
        let Some(tab) = source.pointer_claim(self.window_focused, now) else { return };
        if self.reclaim_source(&tab) {
            self.mirror_views.source.pointer_took.insert(tab.clone(), now);
            eprintln!("[mirror-reclaim] pointer: {tab}");
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
    }

    pub(crate) fn mirror_pointer_left(&mut self) {
        self.mirror_views.hold.pointer_left();
        self.mirror_views.source.pointer_left();
    }

    /// 표시를 누르면 그 거울 칸이 원본 크기를 되찾는다. 누른 자리가 표시가 아니면 `false`.
    pub(crate) fn mirror_badge_click(&mut self, at: (f32, f32)) -> bool {
        let Some(tab) = self.mirror_badge_rects.iter()
            .find(|(_, r)| at.0 >= r.0 && at.0 <= r.0 + r.2 && at.1 >= r.1 && at.1 <= r.1 + r.3)
            .map(|(tab, _)| tab.clone())
        else {
            return false;
        };
        let took = if kasa_remote::remote::is_view_pane(&tab) {
            self.mirror_views.hold.note_touch(&tab);
            kasa_remote::remote::touch_source(&tab)
        } else {
            self.mirror_views.source.note_touch(&tab);
            self.reclaim_source(&tab)
        };
        if took {
            eprintln!("[mirror-reclaim] badge: {tab}");
        }
        true
    }

    /// 보이는 거울 칸의 표시 — (칸 id, 거울 탭, 표시). 매 프레임 불리니 `step` 이 0.5초마다 적어 둔 보이는 거울만 본다.
    pub(crate) fn mirror_badges(&mut self, now: Instant) -> Vec<(String, String, SourceBadge)> {
        let tabs: Vec<String> = self.mirror_views.hold.seen.keys().cloned().collect();
        let mut badges = Vec::new();
        for tab in tabs {
            let Some(size) = self.pty.get(&tab).map(|s| s.size()) else { continue };
            let target = kasa_remote::remote::source_target_size(&tab);
            let held = kasa_remote::remote::held_source_size(&tab);
            if let Some(badge) = self.mirror_views.hold.badge(&tab, size, target, held, now) {
                badges.push((tab, badge));
            }
        }
        // 원본 쪽은 제 칸 배치 크기가 바라는 크기다 — 되찾으면 바로 그 크기라 「크기 맞추는 중」은 없다.
        let local: Vec<String> = self.mirror_views.source.yielded.keys().cloned().collect();
        for tab in local {
            let Some((size, gui)) = self.pty.get(&tab).map(|s| (s.size(), s.gui_size())) else { continue };
            if let Some(badge) = self.mirror_views.source.badge(&tab, size, Some(gui), None, now) {
                badges.push((tab, badge));
            }
        }
        if badges.is_empty() {
            return Vec::new();
        }
        let ws = self.ws.lock().unwrap();
        badges.into_iter()
            .filter_map(|(tab, badge)| ws.panes.keys().find(|id| ws.active_tab_pid(id) == tab).map(|pane| (pane.clone(), tab, badge)))
            .collect()
    }

    /// 키·IME·왼클릭을 적어 둔다. 판정은 `apply_human_touch` 가 한다.
    pub(crate) fn note_human_touch(&mut self, event: &WindowEvent) {
        let click = match event {
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => Some(self.cursor_px),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => None,
            WindowEvent::Ime(winit::event::Ime::Commit(_)) => None,
            _ => return,
        };
        let before = self.target_surface();
        let touch = self.human_touch.get_or_insert(HumanTouch { before, click: None });
        touch.click = click.or(touch.click);
    }

    /// 사람 손으로 초점이 옮겨졌거나 초점 칸 안을 눌렀으면 그 칸을 만진 것으로 친다.
    /// 입력 자체는 `send_bytes_to_surface`·`send_mouse_sgr` 가 따로 알린다.
    pub(crate) fn apply_human_touch(&mut self) {
        let Some(touch) = self.human_touch.take() else { return };
        let Some(after) = self.target_surface() else { return };
        let clicked = touch.click.and_then(|(x, y)| self.px_to_pane_cell(x, y))
            .map(|(pane, ..)| self.ws.lock().unwrap().active_tab_pid(&pane));
        if touch.before.as_deref() != Some(after.as_str()) || clicked.as_deref() == Some(after.as_str()) {
            self.touch_surface_size(&after);
        }
    }
}

#[cfg(test)]
mod tests {
    /// 다른 쪽(서버·거울 스레드)이 그 상태에 닿을 때까지 기다린다. 판정은 상태로만 한다 — 시간 한도는 멈춘
    /// 시험을 끊는 울타리일 뿐이라 부하가 걸린 검사 기계에서도 넉넉하게 둔다.
    fn wait(what: &str, mut ok: impl FnMut() -> bool) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !ok() {
            assert!(std::time::Instant::now() < deadline, "timed out: {what}");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// 실제 HTTP·WS 로 원본(32×23 셸)과 거울을 잇는다 — (원본, 거울 연결, 거울 칸 id).
    #[cfg(unix)]
    fn linked(tag: &str) -> (std::sync::Arc<kasa_pty::PtySession>, kasa_remote::remote::RemoteSession, String) {
        use std::sync::Arc;
        let id = format!("{tag}-origin-{}", uuid::Uuid::new_v4());
        let local = format!("{tag}-local-{}", uuid::Uuid::new_v4());
        let source = Arc::new(kasa_pty::PtySession::start(kasa_pty::PtyOptions {
            pane_id: id.clone(), shell: Some("/bin/sh".into()),
            cols: 32, rows: 23, ..Default::default()
        }).unwrap());
        kasa_pty::register_session(&id, &source);
        // 열쇠를 먼저 붙여 거울이 실제 앱처럼 늘 열쇠로 원본을 되찾는 재접속 길을 탄다 — 안 붙이면 보드
        // 수집기가 악수보다 먼저 도느냐에 따라 길이 갈린다(`mirror_host` 머리말).
        kasa_collab::surface_keys::ensure(&id);
        let backend = kasa_backend::standalone::mirror_host::MirrorHost::new(&[&id]);
        let port = kasa_http::spawn_http_server_opts(backend, 0, false).unwrap();
        let mirror = kasa_remote::remote::connect_view(kasa_remote::remote::RemoteSpec {
            base: format!("http://127.0.0.1:{port}"), pane: Some(id),
            cwd: None, token: None, identity: Default::default(),
        }, &local).unwrap();
        wait("latest capability", || kasa_remote::remote::follows_latest(&local));
        (source, mirror, local)
    }

    /// 보기만 하면 원본 격자 그대로, 만지면 뷰어 칸 크기, 칸이 바뀌면 따라가고, 원본에서 사람이 만지면
    /// 되찾아 재접속해도 안 빼앗긴다.
    #[test]
    #[cfg(unix)]
    fn the_latest_toucher_owns_the_source_grid() {
        let (source, mirror, local) = linked("follow");

        // 손대지 않은 거울은 칸 크기를 적어 두기만 하고 아무것도 안 보낸다 — 쥔 크기가 없으니 보낼 길이 없다.
        assert!(kasa_remote::remote::set_viewport(&local, 150, 40));
        assert_eq!(kasa_remote::remote::held_source_size(&local), None);
        assert_eq!(source.viewer_size_owner(), None, "an untouched mirror only reflows locally");
        assert_eq!(source.size(), (32, 23));

        assert!(kasa_remote::remote::touch_source(&local));
        wait("viewer size", || source.size() == (150, 40));
        wait("mirror parser", || mirror.session.size() == (150, 40));
        assert!(!kasa_remote::remote::touch_source(&local), "same size sends nothing per keystroke");

        assert!(kasa_remote::remote::set_viewport(&local, 120, 30));
        wait("follow the pane", || source.size() == (120, 30));

        source.resize(40, 20).unwrap();
        assert_eq!(source.size(), (120, 30), "a source layout change alone is not a touch");
        assert!(source.reclaim_viewer_sizes().unwrap());
        assert_eq!(source.size(), (40, 20));
        // 서버는 같은 연결에 「잃음」을 먼저, 닫기를 그 뒤에 보낸다. 거울은 그 순서대로 쥔 크기를 비우고 다시
        // 붙으므로, 다시 붙는 악수에 되잡기(acquire)를 실을 근거가 없다 — 소유자가 비어 있으면 아무도 안 잡은 것이다.
        wait("lost notice", || kasa_remote::remote::held_source_size(&local).is_none());
        wait("mirror reattached", || mirror.session.size() == (40, 20));
        assert_eq!(kasa_remote::remote::held_source_size(&local), None);
        assert_eq!(source.viewer_size_owner(), None, "reconnect does not steal back the reclaimed grid");
        assert_eq!(source.size(), (40, 20));

        assert!(kasa_remote::remote::touch_source(&local));
        wait("touch again", || source.size() == (120, 30));
        drop(mirror);
        wait("closing the mirror releases", || source.size() == (40, 20));
    }

    /// 다시 그릴 수 없는 거울은 보는 동안만 쥔다 — 보기 시작하면 잡고, 원본 사람이 되찾으면 비켜 두다
    /// 여기서 만지면 다시 잡고, 안 보게 되면 놓는다. 한참 보던 칸에 저쪽이 앱을 띄우면 초점이 없는 한 안 잡는다.
    #[test]
    #[cfg(unix)]
    fn a_viewed_mirror_holds_the_source_only_while_it_is_viewed() {
        use super::{ViewHold, SETTLE, VIEW_START};
        use std::collections::HashSet;
        use std::time::{Duration, Instant};
        let (source, _mirror, local) = linked("hold");
        assert!(kasa_remote::remote::set_viewport(&local, 150, 40));
        let seen: HashSet<String> = [local.clone()].into();
        let none = HashSet::new();
        let mut hold = ViewHold::default();
        let t0 = Instant::now();

        hold.step(&seen, &seen, None, t0);
        assert_eq!(source.size(), (32, 23), "a passing judgement does not shake the source");
        hold.step(&seen, &seen, None, t0 + SETTLE);
        wait("held while viewed", || source.size() == (150, 40));

        assert!(source.reclaim_viewer_sizes().unwrap());
        wait("lost notice", || kasa_remote::remote::held_source_size(&local).is_none());
        hold.step(&seen, &seen, None, t0 + SETTLE * 2);
        hold.step(&seen, &seen, None, t0 + SETTLE * 4);
        assert_eq!(source.size(), (32, 23), "the source person took it back; the viewer stands aside");

        assert!(kasa_remote::remote::touch_source(&local));
        wait("a touch here takes it again", || source.size() == (150, 40));
        hold.step(&seen, &seen, None, t0 + SETTLE * 5);
        hold.step(&none, &none, None, t0 + SETTLE * 6);
        wait("out of view releases", || source.size() == (32, 23));

        // 다시 보기 시작했지만 한참 셸이었다가 저쪽에서 앱을 띄웠다.
        let t1 = t0 + SETTLE * 7;
        hold.step(&seen, &none, None, t1);
        let later = t1 + VIEW_START + Duration::from_secs(1);
        hold.step(&seen, &seen, None, later);
        hold.step(&seen, &seen, None, later + SETTLE);
        assert_eq!(source.size(), (32, 23), "an app launched over there is not grabbed from an unfocused viewer");
        hold.step(&none, &none, None, later + SETTLE * 2);

        // 여기 사람이 초점을 둔 칸이면 띄운 것이 여기서 온 것이다.
        let t2 = later + SETTLE * 3;
        hold.step(&seen, &none, Some(&local), t2);
        let later = t2 + VIEW_START + Duration::from_secs(1);
        hold.step(&seen, &seen, Some(&local), later);
        hold.step(&seen, &seen, Some(&local), later + SETTLE);
        wait("a focused viewer takes it", || source.size() == (150, 40));
    }

    /// 포인터는 거울 칸 위에서 실제로 움직였을 때 한 번만 되찾는다. 다른 쪽이 방금 가져갔으면 기다리고, 가져간 뒤
    /// 기다림이 끝나고 다시 움직이면 또 되찾는다.
    #[test]
    fn the_pointer_reclaims_once_per_arrival_and_waits_after_the_other_side() {
        use super::{ViewHold, LOST_COOLDOWN, POINTER_DWELL};
        use std::time::{Duration, Instant};
        let tab = "pointer-fixture";
        let mut hold = ViewHold::default();
        let t0 = Instant::now();
        let ms = |n: u64| Duration::from_millis(n);

        hold.pointer_moved(Some(tab), (10.0, 10.0), None, t0);
        hold.pointer_moved(Some(tab), (30.0, 10.0), None, t0 + ms(50));
        assert_eq!(hold.pointer_claim(true, t0 + ms(50)), None, "passing over is not arriving");
        hold.pointer_moved(Some(tab), (31.0, 10.0), None, t0 + POINTER_DWELL);
        assert_eq!(hold.pointer_claim(true, t0 + POINTER_DWELL).as_deref(), Some(tab));
        hold.pointer_moved(Some(tab), (60.0, 10.0), None, t0 + ms(400));
        assert_eq!(hold.pointer_claim(true, t0 + ms(400)), None, "one reclaim per arrival");

        // 다른 쪽이 가져갔다 — 기다리는 동안의 움직임은 세지 않는다.
        let lost = t0 + ms(500);
        hold.pointer_moved(Some(tab), (90.0, 10.0), Some(lost), lost + ms(100));
        hold.pointer_moved(Some(tab), (120.0, 10.0), Some(lost), lost + LOST_COOLDOWN - ms(50));
        assert_eq!(hold.pointer_claim(true, lost + LOST_COOLDOWN - ms(50)), None, "the other side just touched");
        hold.pointer_moved(Some(tab), (121.0, 10.0), Some(lost), lost + LOST_COOLDOWN);
        assert_eq!(hold.pointer_claim(true, lost + LOST_COOLDOWN), None, "movement before the wait ended does not count");
        hold.pointer_moved(Some(tab), (140.0, 10.0), Some(lost), lost + LOST_COOLDOWN + ms(100));
        assert_eq!(hold.pointer_claim(true, lost + LOST_COOLDOWN + ms(100)).as_deref(), Some(tab));

        hold.pointer_moved(None, (900.0, 10.0), None, lost + ms(3000));
        assert_eq!(hold.pointer_claim(true, lost + ms(3000)), None, "off the mirror pane");
    }

    /// 앞에 있지 않은 창도 마우스를 올리면 되찾는다 — 스치는 것보다 조금 더 머물 때.
    #[test]
    fn a_window_in_the_back_answers_the_pointer_after_a_longer_stay() {
        use super::{ViewHold, POINTER_DWELL, POINTER_DWELL_BEHIND};
        use std::time::Instant;
        let mut hold = ViewHold::default();
        let t0 = Instant::now();
        hold.pointer_moved(Some("behind"), (10.0, 10.0), None, t0);
        hold.pointer_moved(Some("behind"), (40.0, 10.0), None, t0 + POINTER_DWELL);
        assert_eq!(hold.pointer_claim(false, t0 + POINTER_DWELL), None);
        assert_eq!(hold.pointer_claim(false, t0 + POINTER_DWELL_BEHIND).as_deref(), Some("behind"));
    }

    /// 되찾은 것을 곧 도로 빼앗기면 조금 더 쉬었다 되찾는다 — 두 기기를 오가는 한 사람이 누르지 않아도 되게.
    #[test]
    fn going_back_and_forth_between_devices_only_slows_the_pointer_down() {
        use super::{ViewHold, CONTEST, CONTEST_REST, LOST_COOLDOWN};
        use std::time::{Duration, Instant};
        let tab = "contest-fixture";
        let mut hold = ViewHold::default();
        let t0 = Instant::now();
        let ms = |n: u64| Duration::from_millis(n);
        hold.pointer_moved(Some(tab), (10.0, 10.0), None, t0);
        hold.pointer_moved(Some(tab), (40.0, 10.0), None, t0 + ms(200));
        assert!(hold.pointer_claim(true, t0 + ms(200)).is_some());
        hold.pointer_took.insert(tab.into(), t0 + ms(200));

        let lost = t0 + ms(2000);
        assert!(lost - (t0 + ms(200)) < CONTEST);
        let early = lost + LOST_COOLDOWN + ms(100);
        hold.pointer_moved(Some(tab), (80.0, 10.0), Some(lost), early);
        hold.pointer_moved(Some(tab), (120.0, 10.0), Some(lost), early + ms(100));
        assert_eq!(hold.pointer_claim(true, early + ms(100)), None, "taken back right away: rest first");
        let rested = lost + CONTEST_REST + ms(50);
        hold.pointer_moved(Some(tab), (121.0, 10.0), Some(lost), rested);
        hold.pointer_moved(Some(tab), (150.0, 10.0), Some(lost), rested + ms(50));
        assert_eq!(hold.pointer_claim(true, rested + ms(50)).as_deref(), Some(tab), "then the pointer works again without a click");
    }

    /// 표시는 비켜 선 뒤 조금 그대로일 때 뜨고, 크기가 같으면 안 뜨고, 되찾는 동안 「맞추는 중」으로 이어지다 맞으면 진다.
    #[test]
    fn the_badge_follows_the_yield_without_blinking() {
        use super::{SourceBadge, ViewHold, BADGE_AFTER, VIEW_START};
        use std::collections::HashSet;
        use std::time::{Duration, Instant};
        let tab = "badge-fixture".to_string();
        let seen: HashSet<String> = [tab.clone()].into();
        let mut hold = ViewHold::default();
        let t0 = Instant::now();
        hold.step(&seen, &HashSet::new(), None, t0);
        // 한참 보던 칸이라 저쪽 것으로 보고 비켜 선다.
        let yielded = t0 + VIEW_START + Duration::from_secs(1);
        hold.step(&seen, &seen, None, yielded);
        let (mine, theirs) = ((150, 40), (60, 20));
        assert_eq!(hold.badge(&tab, theirs, Some(mine), None, yielded), None, "not yet — a brief yield does not flash");
        assert_eq!(hold.badge_deadline(yielded), Some(yielded + BADGE_AFTER));
        let shown = yielded + BADGE_AFTER;
        assert_eq!(hold.badge(&tab, mine, Some(mine), None, shown), None, "same size: nothing to fix");
        assert_eq!(hold.badge(&tab, theirs, Some(mine), None, shown), Some(SourceBadge::Elsewhere));
        assert_eq!(hold.badge(&tab, theirs, Some(mine), Some(mine), shown), Some(SourceBadge::Fitting), "a shown badge turns into fitting");
        assert_eq!(hold.badge(&tab, mine, Some(mine), Some(mine), shown), None, "fitted");

        // 보이지 않던 칸의 빠른 맞추기는 아무것도 안 띄운다.
        let quick = "quick-fixture";
        let fit = shown + Duration::from_secs(1);
        assert_eq!(hold.badge(quick, theirs, Some(mine), Some(mine), fit), None);
        assert_eq!(hold.badge(quick, theirs, Some(mine), Some(mine), fit + BADGE_AFTER), Some(SourceBadge::Fitting), "a slow fit says so");
    }

    /// 원본 쪽: 다른 기기 거울이 쥔 이 기기 칸은 비켜 선 거울처럼 적힌다 — 쥔 때를 지키고, 크기가 다르면 표시를
    /// 띄우고, 포인터는 쥔 직후를 기다렸다 되찾고, 놓이면 잊는다.
    #[test]
    fn a_source_pane_taken_by_a_mirror_is_reclaimed_like_a_yielded_mirror() {
        use super::{SourceBadge, ViewHold, BADGE_AFTER, LOST_COOLDOWN, POINTER_DWELL};
        use std::collections::HashSet;
        use std::time::{Duration, Instant};
        let tab = "source-fixture".to_string();
        let seen: HashSet<String> = [tab.clone()].into();
        let none = HashSet::new();
        let mut hold = ViewHold::default();
        let t0 = Instant::now();
        let ms = |n: u64| Duration::from_millis(n);
        hold.step_source(&seen, &none, t0);
        assert!(hold.yielded.is_empty());

        let taken = t0 + ms(1000);
        hold.step_source(&seen, &seen, taken);
        hold.step_source(&seen, &seen, taken + ms(500));
        assert_eq!(hold.yielded.get(&tab), Some(&taken), "the time it was taken stays");
        let (mine, theirs) = ((150, 40), (60, 20));
        assert_eq!(hold.badge(&tab, theirs, Some(mine), None, taken + BADGE_AFTER), Some(SourceBadge::Elsewhere));

        let lost = Some(taken);
        hold.pointer_moved(Some(&tab), (10.0, 10.0), lost, taken + ms(100));
        hold.pointer_moved(Some(&tab), (40.0, 10.0), lost, taken + ms(400));
        assert_eq!(hold.pointer_claim(true, taken + ms(400)), None, "the mirror just took it");
        let after = taken + LOST_COOLDOWN + POINTER_DWELL;
        hold.pointer_moved(Some(&tab), (80.0, 10.0), lost, after);
        hold.pointer_moved(Some(&tab), (120.0, 10.0), lost, after + ms(50));
        assert_eq!(hold.pointer_claim(true, after + ms(50)).as_deref(), Some(tab.as_str()));

        hold.step_source(&seen, &none, after + ms(600));
        assert!(hold.yielded.is_empty(), "back to its own size: nothing to reclaim");
        assert_eq!(hold.shown_badge(&tab), None);
    }

    #[test]
    fn a_wall_clock_jump_over_the_tick_is_a_wake() {
        use std::time::{Duration, SystemTime};
        let t = SystemTime::now();
        assert!(!super::slept(t, t + Duration::from_secs(2)));
        assert!(!super::slept(t, t + Duration::from_secs(9)), "a busy machine is not asleep");
        assert!(super::slept(t, t + Duration::from_secs(60)));
        assert!(!super::slept(t + Duration::from_secs(60), t), "the clock set back is not a wake");
    }
}
