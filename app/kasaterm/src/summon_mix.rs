//! 섞어 부르기가 비교하는 하네스 칸 수 — 이 기기에서 도는 Claude·Codex 칸과, 골라 줬지만 아직 칸에 서지 않은 몫.

use std::time::{Duration, Instant};

use kasa_socket::agent_choice::Running;

/// 골라 준 하네스가 칸에 서기를 기다려 주는 시간. 한꺼번에 부른 소환은 앞 학생의 하네스가 뜨기 전에
/// 계획을 물어서, 그 몫을 세지 않으면 모두 같은 쪽으로 간다. 부팅은 보통 수십 초 안에 끝난다.
const PENDING: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(crate) struct Pending(Vec<(Instant, &'static str, usize)>);

impl Pending {
    /// 몫마다 「고를 때의 칸 수 + 1」을 적어 두고 지금 칸 수와 큰 쪽을 쓴다 — 하네스가 서서 칸 수가
    /// 올라오면 같은 학생을 두 번 세지 않는다.
    pub(crate) fn running(&mut self, live: Running, now: Instant) -> Running {
        self.0.retain(|(at, ..)| now.duration_since(*at) < PENDING);
        let floor = |provider: &str| {
            self.0.iter().filter(|(_, p, _)| *p == provider).map(|(.., n)| *n).max().unwrap_or(0)
        };
        Running { claude: live.claude.max(floor("claude")), codex: live.codex.max(floor("codex")) }
    }

    pub(crate) fn record(&mut self, provider: &'static str, counted: Running, now: Instant) {
        self.0.push((now, provider, counted.of(provider) + 1));
    }
}

/// 원격 칸은 그 기기의 몫이라 세지 않는다 — 원격 기기는 자기 `/agents/plan` 에서 자기 칸을 센다.
pub(crate) fn live() -> Running {
    let mut running = Running::default();
    for surface in kasa_pty::live_sessions() {
        if kasa_remote::remote::is_remote_pane(&surface) {
            continue;
        }
        match kasa_pty::lookup_session(&surface).and_then(|session| session.active_agent()) {
            Some(kasa_pty::AgentKind::Claude) => running.claude += 1,
            Some(kasa_pty::AgentKind::Codex) => running.codex += 1,
            _ => {}
        }
    }
    running
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_issued_together_alternate_and_are_not_counted_twice_once_they_boot() {
        let mut pending = Pending::default();
        let start = Instant::now();
        let none = Running::default();
        let first = pending.running(none, start);
        pending.record("codex", first, start);
        let second = pending.running(none, start);
        assert_eq!(second, Running { claude: 0, codex: 1 }, "the codex just chosen counts before it boots");
        pending.record("claude", second, start);
        let booted = Running { claude: 1, codex: 1 };
        assert_eq!(pending.running(booted, start + Duration::from_secs(5)), booted, "a booted pane replaces its share");
        assert_eq!(pending.running(none, start + PENDING), none, "a launch that never booted stops counting");
    }
}
