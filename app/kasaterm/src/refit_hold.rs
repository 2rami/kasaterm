//! 원본 크기가 바뀌는 동안 지난 화면을 그대로 둔다. 정본 규칙은 docs/mirror-render.md 「깜빡임 없이 바꾸기」.
//!
//! 크기를 바꾸면 잘리거나 다시 감긴 옛 화면이 먼저 오고, 그 뒤 앱이 지우고 다시 그린 화면이 온다. 오는 대로 보이면 칸이
//! 두세 번 번쩍인다. 앱이 다 그릴 때까지 모아 한 번에 바꾼다.
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 다시 그린 출력이 이만큼 끊기면 다 그린 것이다.
const QUIET: Duration = Duration::from_millis(40);
/// 다시 그리지 않는 앱도 있고 쉬지 않고 쓰는 앱도 있다 — 이보다 오래 지난 화면을 두지 않는다.
const LONGEST: Duration = Duration::from_millis(300);
/// 이 기기 칸은 크기를 되찾고 이 안에 온 새 크기만 모은다. 칸 경계를 끌 때는 오는 대로 보인다.
const EXPECT_FOR: Duration = Duration::from_secs(1);

static EXPECTED: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

/// 이 기기 칸이 곧 제 크기로 돌아온다.
pub(crate) fn expect(tab: &str) {
    let now = Instant::now();
    let mut expected = EXPECTED.lock().unwrap_or_else(|e| e.into_inner());
    let tabs = expected.get_or_insert_default();
    tabs.retain(|_, at| now.duration_since(*at) < EXPECT_FOR);
    tabs.insert(tab.to_owned(), now);
}

/// 새 크기를 모아야 하는 칸인가 — 다른 기기의 칸이거나 방금 크기를 되찾은 이 기기 칸.
pub(crate) fn applies(tab: &str) -> bool {
    kasa_remote::remote::is_view_pane(tab)
        || EXPECTED.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
            .and_then(|tabs| tabs.get(tab)).is_some_and(|at| at.elapsed() < EXPECT_FOR)
}

/// 앱이 새 크기로 다시 그리기 시작했나. `live` 는 이 갱신에 앱 출력이 들었는지다 — 거울에는 원본이 보낸 옛 화면도
/// 출력으로 와서, 연결이 따로 센 것을 본다.
pub(crate) fn redrawn(tab: &str, live: bool) -> bool {
    kasa_remote::remote::redrawn_after_fit(tab).unwrap_or(live)
}

/// 칸 하나의 화면 펌프가 쥔다.
#[derive(Default)]
pub(crate) struct RefitHold {
    shown: Option<(u16, u16)>,
    since: Option<Instant>,
    until: Option<Instant>,
}

impl RefitHold {
    /// 갱신을 받았다. `true` 면 아직 보이지 말고 `left` 만큼 더 기다린다.
    pub(crate) fn arrived(&mut self, size: (u16, u16), applies: impl FnOnce() -> bool, redrawn: impl FnOnce() -> bool, now: Instant) -> bool {
        let refit = self.shown.is_some_and(|shown| shown != size) && (self.since.is_some() || applies());
        if !refit {
            self.show(size);
            return false;
        }
        let end = *self.since.get_or_insert(now) + LONGEST;
        let until = if redrawn() { end.min(now + QUIET) } else { end };
        if until <= now {
            self.show(size);
            return false;
        }
        self.until = Some(until);
        true
    }

    pub(crate) fn left(&self, now: Instant) -> Duration {
        self.until.map_or(Duration::ZERO, |until| until.saturating_duration_since(now))
    }

    pub(crate) fn show(&mut self, size: (u16, u16)) {
        *self = Self { shown: Some(size), ..Self::default() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: (u16, u16) = (150, 40);
    const NEW: (u16, u16) = (90, 30);

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_new_size_waits_until_the_app_has_drawn_it() {
        let t = Instant::now();
        let mut hold = RefitHold::default();
        assert!(!hold.arrived(OLD, || true, || false, t), "the first screen shows at once");
        assert!(!hold.arrived(OLD, || true, || false, t + ms(5)), "plain output is never held");

        let cut = t + ms(1000);
        assert!(hold.arrived(NEW, || true, || false, cut), "the old picture cut to the new size");
        assert_eq!(hold.left(cut), LONGEST);
        assert!(hold.arrived(NEW, || true, || true, cut + ms(50)), "the app cleared and began to draw");
        assert!(hold.arrived(NEW, || true, || true, cut + ms(70)));
        assert_eq!(hold.left(cut + ms(70)), QUIET);
        hold.show(NEW);
        assert!(!hold.arrived(NEW, || true, || true, cut + ms(120)), "after the swap output flows as before");
    }

    #[test]
    fn a_busy_or_silent_app_is_not_held_for_long() {
        let t = Instant::now();
        let mut hold = RefitHold::default();
        hold.show(OLD);
        for n in 0..10 {
            assert!(hold.arrived(NEW, || true, || true, t + ms(n * 29)));
        }
        assert_eq!(hold.left(t + ms(261)), ms(39), "endless output still ends at the longest hold");
        assert!(!hold.arrived(NEW, || true, || true, t + LONGEST));

        assert!(hold.arrived(OLD, || true, || false, t + ms(1000)));
        assert!(!hold.arrived(NEW, || true, || false, t + ms(1010)), "back to the shown size: nothing to hide");
    }

    #[test]
    fn a_pane_resized_here_by_hand_follows_every_step() {
        let mut hold = RefitHold::default();
        hold.show(OLD);
        assert!(!hold.arrived(NEW, || false, || false, Instant::now()));
        assert!(!applies("refit-nobody"));
        expect("refit-back");
        assert!(applies("refit-back"));
    }
}
