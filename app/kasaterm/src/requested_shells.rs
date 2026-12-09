//! 다른 기기·폰·에이전트가 부탁해 세운 맨 셸을 아무도 안 쓰면 거둔다. 그런 셸이 빈 방으로 쌓였는데 여는 길이
//! 열 곳이 넘어 누가 열었는지 못 짚었다(2026-12-09 모묘모 맥북 빈 방 둘). 그래서 부탁 창구에서 표시하고, 키도
//! 스크롤도 도는 명령도 없이 `IDLE` 이 지나면 닫아 되살리기 목록에 남긴다. 사람이 직접 연 칸은 표시가 없다.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub(crate) const IDLE: Duration = Duration::from_secs(10 * 60);
/// 셸마다 프로세스 표를 보니 집안일 주기(0.1초)마다 돌 일이 아니다.
const SWEEP_EVERY: Duration = Duration::from_secs(30);
/// 세션 저장 leaf 에 싣는 표시 — 업데이트 재시작 뒤에도 거둔다.
pub(crate) const SAVE_KEY: &str = "requested_shell";

/// 표시한 칸 → 마지막으로 바빴던 시각(처음엔 세운 시각).
fn marks() -> &'static Mutex<HashMap<String, Instant>> {
    static MARKS: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    MARKS.get_or_init(Default::default)
}

pub(crate) fn mark(pane: &str) {
    if !pane.is_empty() {
        marks().lock().unwrap().insert(pane.to_string(), Instant::now());
    }
}

pub(crate) fn is_marked(pane: &str) -> bool {
    marks().lock().unwrap().contains_key(pane)
}

pub(crate) fn rekey(old: &str, new: &str) {
    let mut marks = marks().lock().unwrap();
    if let Some(at) = marks.remove(old) {
        marks.insert(new.to_string(), at);
    }
}

fn idle_long_enough(busy_at: Instant, input_quiet: bool, now: Instant) -> bool {
    input_quiet && now.duration_since(busy_at) >= IDLE
}

impl crate::App {
    pub(crate) fn sweep_idle_requested_shells(&mut self) {
        thread_local! {
            static SWEPT: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
        }
        if SWEPT.get().is_some_and(|at| at.elapsed() < SWEEP_EVERY) {
            return;
        }
        SWEPT.set(Some(Instant::now()));
        let now = Instant::now();
        let watched: Vec<(String, Instant)> = marks().lock().unwrap().iter().map(|(id, at)| (id.clone(), *at)).collect();
        for (id, busy_at) in watched {
            let Some(pty) = self.pty.get(&id).cloned() else {
                // 복원은 PTY 를 트리보다 늦게 세울 수 있다 — 자리마저 없을 때만 잊는다.
                if !self.leaf_lingers_anywhere(&id) {
                    marks().lock().unwrap().remove(&id);
                }
                continue;
            };
            // 학생을 띄운 셸은 누가 쓴 것이다. 학생이 끝나 프롬프트로 돌아와도 거두지 않는다.
            if pty.active_agent().is_some() {
                marks().lock().unwrap().remove(&id);
                continue;
            }
            if pty.running_job().is_some() {
                marks().lock().unwrap().insert(id, now);
                continue;
            }
            if !idle_long_enough(busy_at, pty.input_quiet_for(IDLE), now) || self.person_is_on(&id) {
                continue;
            }
            if self.close_idle_requested_shell(&id) {
                marks().lock().unwrap().remove(&id);
            }
        }
    }

    /// 사람이 지금 그 칸에 손을 얹고 있나 — 앞에 띄운 창의 보는 방에서 포커스를 쥔 칸.
    fn person_is_on(&self, pane: &str) -> bool {
        self.window_focused
            && self.window_of_pane(pane) == Some(self.active_window)
            && self.ws.lock().unwrap().active_pane.as_deref() == Some(pane)
    }

    /// 칸 하나만 든 방은 방째 닫는다 — 칸만 닫으면 마지막 칸을 대신할 새 셸이 또 선다. 탭과 마지막 방은 두고
    /// 다음에 다시 본다.
    fn close_idle_requested_shell(&mut self, pane: &str) -> bool {
        let is_tab = self.ws.lock().unwrap().pid_to_pane.get(pane).is_some_and(|outer| outer != pane);
        let Some(room) = self.window_of_pane(pane).filter(|_| !is_tab) else { return false };
        let layout = if room == self.active_window { self.pty_layout.as_ref() } else { self.windows.get(room).and_then(Option::as_ref) };
        let alone = layout.is_some_and(|tree| tree.leaves().len() == 1);
        if alone && self.user_room_count() <= 1 {
            return false;
        }
        eprintln!("[idle-shell] {pane} 부탁받아 연 셸을 {}분 아무도 안 써 닫고 되살리기 목록에 남겼다", IDLE.as_secs() / 60);
        if alone {
            self.record_closed_pane(pane, false, false, None);
            if let Err(e) = self.close_window(room) {
                eprintln!("[idle-shell] {pane} 의 방을 못 닫았다: {e:#}");
                return false;
            }
        } else {
            self.remove_pane(pane);
        }
        self.chrome_dirty = true;
        if let Some(w) = &self.window {
            w.request_redraw();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_requested_shell_goes_only_after_ten_quiet_minutes() {
        let now = Instant::now();
        let opened = now - IDLE;
        assert!(idle_long_enough(opened, true, now));
        assert!(!idle_long_enough(opened, false, now), "그사이 누가 쳤거나 스크롤했으면 둔다");
        assert!(!idle_long_enough(now - Duration::from_secs(60), true, now), "명령이 방금 끝났으면 다시 10분을 센다");
    }

    #[test]
    fn marks_follow_the_pane_when_its_number_changes() {
        mark("%9001");
        rekey("%9001", "%9002");
        assert!(!is_marked("%9001") && is_marked("%9002"));
        mark("");
        assert!(!is_marked(""));
    }
}
