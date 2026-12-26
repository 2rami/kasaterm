//! 원본 격자는 쓰는 쪽을 따른다(tmux `window-size latest`). 정본 규칙은 docs/mirror-render.md
//! 「원본 크기를 잡는 칸」.
//!
//! PC 거울은 보는 칸 크기로 원본 PTY 를 잡고, 다른 쪽(원본 기기의 사람·다른 거울)이 만지면 비켜 선다. 비켜 선
//! 거울은 이 기기 앞에 사람이 돌아온 신호 — 만지기·창 초점·창 위 포인터·다시 보기·잠깨기 — 로 되찾고, 그동안은
//! 「다른 기기 크기」 표시를 띄운다. 사람이 대화·명령 묶음을 선택한 동안에는 원본 크기를 잡지 않는다.
//! 원본 기기의 칸도 같다 — 다른 기기 거울이 크기를 쥔 이 기기 칸은 같은 계기로 제 크기를 되찾는다(Rex 처럼 보자마자).
//! 옛 호스트는 이 규칙을 몰라 `touch_source` 가 아무것도 안 보낸다.
use super::*;
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use winit::event::{ElementState, MouseButton, WindowEvent};

/// 보고 있던 칸에 잡을 일이 생기면 이만큼 그대로여야 잡는다 — 판정이 잠깐 스친 것으로 원본 화면을 흔들지 않게.
/// 방·기기를 바꿔 막 보이게 된 칸은 기다리지 않는다. 사람이 그것을 보려고 바꿨다.
const SETTLE: Duration = Duration::from_millis(1200);
/// 안 보게 된 뒤에도 이만큼은 크기를 쥐고 있는다 — 방을 오갈 때마다 놓았다 잡으면 원본이 두 번씩 다시 그린다. 그 전에
/// 원본 기기나 다른 거울이 만지면 바로 넘어간다.
const KEEP_UNSEEN: Duration = Duration::from_secs(600);
/// 잡을 때를 기다리는 칸이 있는 동안 다시 보는 사이.
pub(crate) const SETTLE_TICK: Duration = Duration::from_millis(33);
/// 보기 시작한 뒤 이만큼은 「보기 시작」이다 — 셸 통합 여부처럼 늦게 오는 판정도 그 안이면 잡는다.
const VIEW_START: Duration = Duration::from_secs(6);
/// 포인터가 실제로 이만큼 옮겨 가야 사람 손이다 — 제자리에서 떨리는 것은 손이 아니다.
const POINTER_MOVE_PX: f32 = 8.0;
/// 앞에 있지 않은 창에는 이만큼 머물러야 한다 — 다른 창으로 가는 길에 지나는 일이 잦다.
const POINTER_DWELL_BEHIND: Duration = Duration::from_millis(150);
/// 포인터가 이만큼 쉬었다가 움직이면 새로 온 손이다. 빼앗긴 뒤에 새로 온 손은 다른 기기에서 돌아온 사람이라 바로 되찾는다.
const POINTER_PAUSE: Duration = Duration::from_millis(400);
/// 새로 온 손도 빼앗긴 직후 이만큼은 기다린다 — 저쪽의 마지막 움직임과 엇갈리지 않게.
const RETURN_COOLDOWN: Duration = Duration::from_millis(150);
/// 되찾은 것을 이 안에 도로 빼앗기면 사람이 오간 것이 아니라 양쪽에 손이 있는 것이다.
const TWO_HANDS: Duration = Duration::from_millis(700);
/// 빼앗기기 전부터 쉬지 않고 움직이던 포인터는 이만큼 기다린다.
const LOST_COOLDOWN: Duration = Duration::from_millis(600);
/// 쉬지 않고 움직이던 포인터가 되찾은 것을 이 안에 다시 빼앗겼으면 두 사람이 함께 쓰는 중이다 — 다음 되찾기를 `CONTEST_REST` 만큼 늦춘다.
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

/// 본창 위의 포인터. 사람이 이 기기 앞에 왔다는 신호라 어느 칸 위인지는 가리지 않는다.
#[derive(Default)]
pub(crate) struct WindowPointer {
    entered: Option<Instant>,
    /// 마지막으로 센 자리 — 여기서 `POINTER_MOVE_PX` 넘게 옮겨 가야 다시 센다. 창을 나가도 남긴다: 덮었던 창이 걷혀
    /// 멈춘 포인터 밑에 다시 드러난 것은 움직임이 아니다.
    from: Option<(f32, f32)>,
    stirred: Option<Instant>,
    /// 지금 움직임이 시작된 때 — `POINTER_PAUSE` 넘게 쉬었다 움직이면 새로 센다.
    began: Option<Instant>,
}

impl WindowPointer {
    /// 창이 바쁘면 OS 가 빠른 움직임을 한 이벤트로 뭉친다 — 들어온 첫 이벤트도 옮겨 온 것이면 센다.
    fn moved(&mut self, at: (f32, f32), now: Instant) {
        self.entered.get_or_insert(now);
        if self.from.is_none_or(|from| (at.0 - from.0).hypot(at.1 - from.1) >= POINTER_MOVE_PX) {
            self.from = Some(at);
            if self.stirred.is_none_or(|last| now.saturating_duration_since(last) >= POINTER_PAUSE) {
                self.began = Some(now);
            }
            self.stirred = Some(now);
        }
    }

    fn left(&mut self) {
        self.entered = None;
        self.stirred = None;
    }
}

/// 보는 동안 원본 격자를 쥐는 거울들(탭 pid).
#[derive(Default)]
pub(crate) struct ViewHold {
    /// 보이는 거울과 보이기 시작한 때.
    seen: HashMap<String, Instant>,
    /// 잡을 일이 생긴 때.
    wanting: HashMap<String, Instant>,
    /// 쥔 거울 — 다시 그릴 수 있게 되면 놓고, 안 보게 되면 `KEEP_UNSEEN` 뒤에 놓는다.
    holding: HashSet<String>,
    /// 쥔 채 안 보게 된 때.
    unseen: HashMap<String, Instant>,
    /// 원본 사람이 되찾았거나 저쪽에서 띄운 앱이라 비켜 둔 거울과 비킨 때 — 이 기기 앞에 사람이 돌아온 신호가
    /// 올 때까지 안 잡는다.
    yielded: HashMap<String, Instant>,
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
            if kasa_remote::remote::held_source_size(&tab).is_none() {
                self.holding.remove(&tab);
                if want.contains(&tab) {
                    let lost = kasa_remote::remote::source_lost_at(&tab).unwrap_or(now);
                    self.yielded.insert(tab, lost);
                }
            } else if !seen.contains(&tab) {
                let since = *self.unseen.entry(tab.clone()).or_insert(now);
                if now.duration_since(since) >= KEEP_UNSEEN {
                    kasa_remote::remote::restore_source(&tab);
                    self.holding.remove(&tab);
                }
            } else if !want.contains(&tab) {
                kasa_remote::remote::restore_source(&tab);
                self.holding.remove(&tab);
            }
        }
        self.unseen.retain(|tab, _| self.holding.contains(tab) && !seen.contains(tab));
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
            if self.wanting.get(tab).is_some_and(|t| now.duration_since(*t) >= self.settle(tab, now)) && kasa_remote::remote::touch_source(tab) {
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
            // 되찾은 것을 이 판정 사이에 도로 빼앗겼으면 새로 빼앗긴 것이다.
            let took = self.pointer_took.get(tab).copied();
            self.yielded.entry(tab.clone())
                .and_modify(|since| if took.is_some_and(|took| took > *since) { *since = now })
                .or_insert(now);
        }
        self.pointer_took.retain(|tab, _| seen.contains(tab));
        self.shown.retain(|tab, _| taken.contains(tab));
        for tab in self.touched.take() {
            self.pointer_took.remove(&tab);
        }
    }

    fn settle(&self, tab: &str, now: Instant) -> Duration {
        if self.seen.get(tab).is_some_and(|since| now.duration_since(*since) <= VIEW_START) { Duration::ZERO } else { SETTLE }
    }

    /// 잡을 때를 기다리는 칸이 있나 — 있는 동안은 판정을 자주 돌린다. 이 규칙을 모르는 옛 기기의 칸은 끝내 못 잡으므로
    /// 보기 시작하는 동안만 그런다.
    pub(crate) fn settling(&self, now: Instant) -> bool {
        self.wanting.iter().any(|(tab, since)| now.duration_since(*since) <= VIEW_START && !self.holding.contains(tab) && !self.yielded.contains_key(tab))
    }

    pub(crate) fn any_yielded(&self) -> bool {
        !self.yielded.is_empty()
    }

    /// 이 기기에서 사람 손이 닿았다 — 포인터 다툼으로 늦춰 둔 것을 푼다.
    pub(crate) fn note_touch(&self, tab: &str) {
        self.touched.borrow_mut().insert(tab.to_owned());
    }

    /// 비켜 선 칸마다 포인터로 되찾아도 되는 때. 비켜 선 뒤로 포인터가 움직이지 않은 칸은 빠진다. 움직인 뒤 멈춘
    /// 포인터는 이벤트를 더 안 내므로, 아직 이르면 그때 다시 물어야 한다(`pointer_deadline`).
    fn pointer_ready(&self, pointer: &WindowPointer, window_focused: bool) -> Vec<(String, Instant)> {
        let (Some(entered), Some(stirred)) = (pointer.entered, pointer.stirred) else { return Vec::new() };
        let settled = if window_focused { entered } else { entered + POINTER_DWELL_BEHIND };
        self.yielded.iter().filter_map(|(tab, since)| {
            let since = kasa_remote::remote::source_lost_at(tab).map_or(*since, |lost| lost.max(*since));
            let took = self.pointer_took.get(tab).copied();
            if stirred <= since || took.is_some_and(|took| took > since && took > entered) {
                return None;
            }
            let held_for = took.filter(|took| since > *took).map(|took| since.duration_since(took));
            let returned = pointer.began.is_some_and(|began| began > since) && held_for.is_none_or(|held| held >= TWO_HANDS);
            let rest = if returned { RETURN_COOLDOWN } else if held_for.is_some_and(|held| held < CONTEST) { CONTEST_REST } else { LOST_COOLDOWN };
            Some((tab.clone(), settled.max(since + rest)))
        }).collect()
    }

    fn pointer_due(&self, pointer: &WindowPointer, window_focused: bool, now: Instant) -> Vec<String> {
        self.pointer_ready(pointer, window_focused).into_iter().filter(|(_, at)| *at <= now).map(|(tab, _)| tab).collect()
    }

    /// 멈춰 있는 포인터로 되찾을 다음 시각.
    pub(crate) fn pointer_deadline(&self, pointer: &WindowPointer, window_focused: bool, now: Instant) -> Option<Instant> {
        self.pointer_ready(pointer, window_focused).into_iter().map(|(_, at)| at).filter(|at| *at > now).min()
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
                crate::refit_hold::expect(surface);
                let _ = session.reclaim_viewer_sizes();
            }
        }
    }

    /// 다른 기기 거울이 쥔 이 기기 칸을 제 크기로 되찾는다. 되찾았으면 `true`.
    fn reclaim_source(&self, tab: &str) -> bool {
        self.pty.get(tab).is_some_and(|s| s.has_viewer_size_control() && {
            crate::refit_hold::expect(tab);
            s.reclaim_viewer_sizes().unwrap_or(false)
        })
    }

    /// 사람이 이 기기 앞에 돌아왔거나(창 초점·잠깨기) 여기서 방·기기를 바꿨다 — 보이는 거울이 다른 기기에 내줬던 원본 크기를 되찾는다.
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

    /// 포인터가 창 안에서 움직였다. 맥은 앞에 있지 않은 창의 움직임을 `macos_ui::hover` 가 넘긴다.
    pub(crate) fn mirror_pointer_moved(&mut self, at: (f32, f32)) {
        self.mirror_views.pointer.moved(at, Instant::now());
        self.reclaim_by_pointer();
    }

    /// 포인터가 창에 와 있으면 창 초점처럼 보이는 칸을 모두 되찾는다 — 다른 쪽이 방금 가져간 칸은 기다린다.
    /// 휙 올리고 멈춘 포인터도 되찾게 이벤트 묶음이 끝날 때마다 다시 본다.
    pub(crate) fn reclaim_by_pointer(&mut self) {
        if !self.mirror_views.anything_yielded() {
            return;
        }
        let now = Instant::now();
        let views = &self.mirror_views;
        let mirrors = views.hold.pointer_due(&views.pointer, self.window_focused, now);
        let local = views.source.pointer_due(&views.pointer, self.window_focused, now);
        if mirrors.is_empty() && local.is_empty() {
            return;
        }
        let (_, want) = self.mirror_view_sets();
        let mut taken = Vec::new();
        for tab in mirrors.into_iter().filter(|tab| want.contains(tab)) {
            if kasa_remote::remote::touch_source(&tab) {
                self.mirror_views.hold.pointer_took.insert(tab.clone(), now);
                taken.push(tab);
            }
        }
        for tab in local {
            if self.reclaim_source(&tab) {
                self.mirror_views.source.pointer_took.insert(tab.clone(), now);
                taken.push(tab);
            }
        }
        if !taken.is_empty() {
            eprintln!("[mirror-reclaim] pointer: {}", taken.join(","));
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
    }

    pub(crate) fn mirror_pointer_left(&mut self) {
        self.mirror_views.pointer.left();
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
        // 원본이 보낸 옛 화면이 아니라 그 뒤의 앱 출력을 다시 그린 것으로 센다.
        source.send_bytes(b"echo drawn\r").unwrap();
        wait("the app's own output counts as redrawn", || kasa_remote::remote::redrawn_after_fit(&local) == Some(true));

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
        use super::{ViewHold, KEEP_UNSEEN, SETTLE, VIEW_START};
        use std::collections::HashSet;
        use std::time::{Duration, Instant};
        let (source, _mirror, local) = linked("hold");
        assert!(kasa_remote::remote::set_viewport(&local, 150, 40));
        let seen: HashSet<String> = [local.clone()].into();
        let none = HashSet::new();
        let mut hold = ViewHold::default();
        let t0 = Instant::now();

        hold.step(&seen, &seen, None, t0);
        assert!(!hold.settling(t0), "taken the moment it is shown");
        wait("held while viewed", || source.size() == (150, 40));

        assert!(source.reclaim_viewer_sizes().unwrap());
        wait("lost notice", || kasa_remote::remote::held_source_size(&local).is_none());
        hold.step(&seen, &seen, None, t0 + SETTLE * 2);
        hold.step(&seen, &seen, None, t0 + SETTLE * 4);
        assert_eq!(source.size(), (32, 23), "the source person took it back; the viewer stands aside");

        assert!(kasa_remote::remote::touch_source(&local));
        wait("a touch here takes it again", || source.size() == (150, 40));
        hold.step(&seen, &seen, None, t0 + SETTLE * 5);
        // 다른 방에 다녀와도 원본은 다시 그릴 일이 없다.
        let away = t0 + SETTLE * 6;
        hold.step(&none, &none, None, away);
        hold.step(&none, &none, None, away + KEEP_UNSEEN - ms(1));
        assert_eq!(kasa_remote::remote::held_source_size(&local), Some((150, 40)), "kept while another room is open");
        hold.step(&seen, &seen, None, away + KEEP_UNSEEN);
        assert_eq!(kasa_remote::remote::held_source_size(&local), Some((150, 40)));
        let gone = away + KEEP_UNSEEN * 2;
        hold.step(&none, &none, None, gone);
        hold.step(&none, &none, None, gone + KEEP_UNSEEN);
        wait("long out of view releases", || source.size() == (32, 23));

        // 다시 보기 시작했지만 한참 셸이었다가 저쪽에서 앱을 띄웠다.
        let t1 = gone + KEEP_UNSEEN * 2;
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

    fn ms(n: u64) -> std::time::Duration {
        std::time::Duration::from_millis(n)
    }

    /// 비켜 선 칸 하나와 창 위의 포인터.
    fn yielded_at(tab: &str, since: std::time::Instant) -> super::ViewHold {
        super::ViewHold { yielded: [(tab.to_string(), since)].into(), ..Default::default() }
    }

    /// 휙 올리고 멈춘 포인터도 되찾는다 — 움직임이 더 안 와도 기다림이 끝나는 때를 알린다.
    #[test]
    fn a_pointer_that_arrives_and_stops_still_reclaims() {
        use super::{WindowPointer, RETURN_COOLDOWN};
        let tab = "flick-fixture";
        let lost = std::time::Instant::now();
        let hold = yielded_at(tab, lost);
        let mut pointer = WindowPointer::default();
        assert_eq!(hold.pointer_deadline(&pointer, true, lost), None);

        // 바쁜 창에는 휙 지나온 움직임이 한 이벤트로 뭉쳐 온다.
        pointer.moved((60.0, 40.0), lost + ms(130));
        assert!(hold.pointer_due(&pointer, true, lost + ms(130)).is_empty(), "the other side just touched");
        let ready = lost + RETURN_COOLDOWN;
        assert_eq!(hold.pointer_deadline(&pointer, true, lost + ms(130)), Some(ready));
        assert_eq!(hold.pointer_due(&pointer, true, ready), [tab]);

        // 오래전에 빼앗긴 칸은 움직이자마자.
        let later = lost + ms(60_000);
        pointer.left();
        assert!(hold.pointer_due(&pointer, true, later).is_empty(), "off the window");
        pointer.moved((60.0, 41.0), later);
        assert!(hold.pointer_due(&pointer, true, later).is_empty(), "uncovered under a still pointer is not a hand");
        pointer.moved((90.0, 41.0), later + ms(8));
        assert_eq!(hold.pointer_due(&pointer, true, later + ms(8)), [tab]);
    }

    /// 빼앗기기 전의 움직임과 제자리 떨림은 사람이 돌아온 것이 아니다. 한 번 되찾았으면 다시 빼앗길 때까지 쉰다.
    #[test]
    fn a_resting_pointer_never_takes_the_size() {
        use super::WindowPointer;
        let tab = "still-fixture";
        let t0 = std::time::Instant::now();
        let mut pointer = WindowPointer::default();
        pointer.moved((10.0, 10.0), t0);
        pointer.moved((90.0, 10.0), t0 + ms(50));
        let lost = t0 + ms(1000);
        let mut hold = yielded_at(tab, lost);
        for n in 0..20u64 {
            pointer.moved((90.0 + (n % 2) as f32 * 3.0, 10.0), lost + ms(1000 + n));
        }
        assert!(hold.pointer_due(&pointer, true, lost + ms(5000)).is_empty());

        pointer.moved((140.0, 10.0), lost + ms(5000));
        assert_eq!(hold.pointer_due(&pointer, true, lost + ms(5000)), [tab]);
        hold.pointer_took.insert(tab.into(), lost + ms(5000));
        pointer.moved((190.0, 10.0), lost + ms(5100));
        assert!(hold.pointer_due(&pointer, true, lost + ms(5100)).is_empty(), "one reclaim until it is taken again");
    }

    /// 앞에 있지 않은 창도 마우스를 올리면 되찾는다 — 스치는 것보다 조금 더 머물 때.
    #[test]
    fn a_window_in_the_back_answers_the_pointer_after_a_short_stay() {
        use super::{WindowPointer, POINTER_DWELL_BEHIND};
        let t0 = std::time::Instant::now();
        let hold = yielded_at("behind", t0);
        let enter = t0 + ms(10_000);
        let mut pointer = WindowPointer::default();
        pointer.moved((10.0, 10.0), enter);
        pointer.moved((40.0, 10.0), enter + ms(20));
        assert!(hold.pointer_due(&pointer, false, enter + ms(20)).is_empty());
        assert_eq!(hold.pointer_deadline(&pointer, false, enter + ms(20)), Some(enter + POINTER_DWELL_BEHIND));
        assert_eq!(hold.pointer_due(&pointer, false, enter + POINTER_DWELL_BEHIND), ["behind"]);
    }

    /// 두 기기를 오가는 한 사람은 기다리지 않는다 — 여기 포인터는 저쪽에 가 있는 동안 쉬었다.
    #[test]
    fn coming_back_from_the_other_device_fits_at_once() {
        use super::{WindowPointer, CONTEST, RETURN_COOLDOWN};
        let tab = "return-fixture";
        let took = std::time::Instant::now();
        let mut pointer = WindowPointer::default();
        pointer.moved((10.0, 10.0), took);
        // 여기서 되찾고 2초 뒤 저쪽 기기로 가서 만졌다가, 1초 뒤 돌아왔다.
        let lost = took + ms(2000);
        assert!(lost - took < CONTEST);
        let mut hold = yielded_at(tab, lost);
        hold.pointer_took.insert(tab.into(), took);
        let back = lost + ms(1000);
        pointer.moved((60.0, 10.0), back);
        assert_eq!(hold.pointer_due(&pointer, true, back), [tab]);
        // 휙 다녀왔어도 엇갈림만 피한다.
        let quick = lost + ms(20);
        let mut pointer = WindowPointer::default();
        pointer.moved((10.0, 10.0), took);
        pointer.moved((60.0, 10.0), quick);
        assert!(hold.pointer_due(&pointer, true, quick).is_empty());
        assert_eq!(hold.pointer_deadline(&pointer, true, quick), Some(lost + RETURN_COOLDOWN));
    }

    /// 양쪽에 손이 있으면 쉬었다 되찾는다 — 크기가 사람 손보다 빠르게 오가며 떨리지 않게.
    #[test]
    fn two_hands_at_once_take_turns_slowly() {
        use super::{WindowPointer, CONTEST_REST, LOST_COOLDOWN, TWO_HANDS};
        let tab = "contest-fixture";
        let took = std::time::Instant::now();
        // 빼앗기기 전부터 쉬지 않고 움직이던 손.
        let stream = |from: std::time::Instant, to: std::time::Instant| {
            let mut pointer = WindowPointer::default();
            let (mut at, mut x) = (from, 10.0);
            while at <= to {
                pointer.moved((x, 10.0), at);
                (at, x) = (at + ms(100), x + 12.0);
            }
            pointer
        };
        let lost = took + ms(1800);
        let mut hold = yielded_at(tab, lost);
        assert_eq!(hold.pointer_ready(&stream(took, lost + ms(300)), true), [(tab.to_string(), lost + LOST_COOLDOWN)]);
        hold.pointer_took.insert(tab.into(), took);
        let ready = lost + CONTEST_REST;
        let pointer = stream(took, lost + ms(300));
        assert!(hold.pointer_due(&pointer, true, ready - ms(1)).is_empty(), "taken back right away: rest first");
        assert_eq!(hold.pointer_due(&pointer, true, ready), [tab], "then it comes back without a click or another move");

        // 되찾자마자 빼앗겼으면 새로 움직인 손이어도 저쪽에 다른 사람이 있다.
        let snatched = took + TWO_HANDS - ms(1);
        let mut hold = yielded_at(tab, snatched);
        hold.pointer_took.insert(tab.into(), took);
        assert_eq!(hold.pointer_ready(&stream(snatched + ms(500), snatched + ms(600)), true), [(tab.to_string(), snatched + CONTEST_REST)]);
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
        use super::{SourceBadge, ViewHold, WindowPointer, BADGE_AFTER, RETURN_COOLDOWN};
        use std::collections::HashSet;
        use std::time::Instant;
        let tab = "source-fixture".to_string();
        let seen: HashSet<String> = [tab.clone()].into();
        let none = HashSet::new();
        let mut hold = ViewHold::default();
        let t0 = Instant::now();
        hold.step_source(&seen, &none, t0);
        assert!(hold.yielded.is_empty());

        let taken = t0 + ms(1000);
        hold.step_source(&seen, &seen, taken);
        hold.step_source(&seen, &seen, taken + ms(500));
        assert_eq!(hold.yielded.get(&tab), Some(&taken), "the time it was taken stays");
        let (mine, theirs) = ((150, 40), (60, 20));
        assert_eq!(hold.badge(&tab, theirs, Some(mine), None, taken + BADGE_AFTER), Some(SourceBadge::Elsewhere));

        let mut pointer = WindowPointer::default();
        pointer.moved((10.0, 10.0), taken + ms(50));
        pointer.moved((40.0, 10.0), taken + ms(100));
        assert!(hold.pointer_due(&pointer, true, taken + ms(100)).is_empty(), "the mirror just took it");
        let after = taken + RETURN_COOLDOWN;
        assert_eq!(hold.pointer_due(&pointer, true, after), [tab.as_str()]);

        // 되찾자마자 다음 판정 전에 도로 빼앗겼다 — 새로 빼앗긴 때부터 다시 센다.
        hold.pointer_took.insert(tab.clone(), after);
        hold.step_source(&seen, &seen, after + ms(300));
        assert_eq!(hold.yielded.get(&tab), Some(&(after + ms(300))));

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
