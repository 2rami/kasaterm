//! 닫으면 멈추는 것 — 확인 카드는 줄마다 누가 무엇을 하던 중인지 보여 준다.
//!
//! 「무엇이 실행 중」 한 줄로는 어느 칸이 왜 걸렸는지 몰라, 탭이 여럿인 칸·방을 닫을 때 첫 프로세스 이름만 보고
//! 결정하게 됐다. 한 줄에 하나씩, 사람 손을 기다리는 것부터 놓는다.
use super::*;
use crate::pane_program::TabMark;

/// 카드에 놓는 차례이기도 하다 — 사람 손을 기다리는 것이 맨 위, 그냥 도는 프로그램이 맨 아래.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum CloseState {
    Waiting,
    Working,
    Unseen,
    Running,
}

#[derive(Clone)]
pub(crate) struct CloseReason {
    pub mark: TabMark,
    pub name: String,
    pub state: CloseState,
}

impl CloseReason {
    /// 표 없이 이름만 있는 줄 — 검사 리그가 카드를 세울 때.
    pub(crate) fn running(name: &str) -> Self {
        Self { mark: TabMark::default(), name: name.into(), state: CloseState::Running }
    }

    pub(crate) fn status(&self) -> &'static str {
        match self.state {
            CloseState::Waiting => "답을 기다리는 중",
            CloseState::Working => "아직 일하는 중",
            CloseState::Unseen => "아직 안 본 답이 있어요",
            CloseState::Running => "실행 중",
        }
    }

    /// 폰 확인 창도 같은 줄을 세운다 — 무엇이 멈추는지는 이 기기만 안다(안 본 답·셸 안에서 도는 프로그램).
    pub(crate) fn to_json(&self) -> serde_json::Value {
        let state = match self.state {
            CloseState::Waiting => "waiting",
            CloseState::Working => "working",
            CloseState::Unseen => "unseen",
            CloseState::Running => "running",
        };
        serde_json::json!({"surface_id": self.mark.tab, "name": self.name, "state": state, "status": self.status()})
    }
}

/// 카드에 이름 줄을 이만큼까지 놓고, 넘치면 마지막 줄을 「외 N개」로 접는다.
pub(crate) const MAX_ROWS: usize = 4;

/// 줄로 놓을 것과 접힌 수.
pub(crate) fn visible(reasons: &[CloseReason]) -> (&[CloseReason], usize) {
    if reasons.len() <= MAX_ROWS {
        (reasons, 0)
    } else {
        (&reasons[..MAX_ROWS - 1], reasons.len() - (MAX_ROWS - 1))
    }
}

impl App {
    /// 탭 하나를 닫으면 멈추는 것. 셸만 떠 있으면 없다.
    pub(crate) fn tab_close_reason(&self, pid: &str) -> Option<CloseReason> {
        let process = self.pty.get(pid)?.active_process_name().filter(|n| !n.is_empty() && !is_shell_name(n))?;
        let agent = self.agent_state(pid);
        let state = if agent.needs_you() {
            CloseState::Waiting
        } else if agent.is_busy() {
            CloseState::Working
        } else if self.unread_panes.contains(pid) {
            CloseState::Unseen
        } else {
            CloseState::Running
        };
        let who = {
            let ws = self.ws.lock().unwrap();
            self.display_tab_char(&ws, pid)
        };
        let harness = self.tab_harness(pid);
        let name = who
            .clone()
            .or_else(|| kasa_pty::AgentKind::from_id(&harness).map(|kind| kind.label().to_string()))
            .unwrap_or(process);
        Some(CloseReason {
            mark: TabMark { icon: self.tab_program_icon(pid), who, harness, tab: pid.to_string(), busy: self.pane_is_busy(pid), loading: false },
            name,
            state,
        })
    }

    /// 여러 탭을 한꺼번에 닫을 때 멈추는 것 전부, 카드에 놓을 차례로.
    pub(crate) fn close_reasons(&self, pids: &[String]) -> Vec<CloseReason> {
        let mut seen = std::collections::HashSet::new();
        let mut reasons: Vec<CloseReason> = pids
            .iter()
            .filter(|pid| seen.insert(pid.as_str()))
            .filter_map(|pid| self.tab_close_reason(pid))
            .collect();
        reasons.sort_by_key(|reason| reason.state);
        reasons
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reason(name: &str) -> CloseReason {
        CloseReason::running(name)
    }

    #[test]
    fn a_long_list_folds_its_last_row() {
        let four: Vec<_> = (0..4).map(|i| reason(&i.to_string())).collect();
        let (rows, more) = visible(&four);
        assert_eq!((rows.len(), more), (4, 0));
        let six: Vec<_> = (0..6).map(|i| reason(&i.to_string())).collect();
        let (rows, more) = visible(&six);
        assert_eq!((rows.len(), more), (3, 3));
    }

    #[test]
    fn the_phone_row_carries_the_same_words() {
        let mut row = reason("vim");
        row.mark.tab = "%7".into();
        row.state = CloseState::Unseen;
        let json = row.to_json();
        assert_eq!((json["surface_id"].as_str(), json["state"].as_str()), (Some("%7"), Some("unseen")));
        assert_eq!(json["status"], "아직 안 본 답이 있어요");
        assert_eq!(json["name"], "vim");
    }

    #[test]
    fn the_person_s_turn_comes_first() {
        let mut states = [CloseState::Running, CloseState::Unseen, CloseState::Waiting, CloseState::Working];
        states.sort();
        assert_eq!(states, [CloseState::Waiting, CloseState::Working, CloseState::Unseen, CloseState::Running]);
    }
}
