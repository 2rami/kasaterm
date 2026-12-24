//! 칸의 상태를 배치도 칸의 테두리로 말한다 — 창 테두리 색은 캐릭터 것이라 상태를 싣지 않는다
//! (docs/design.md 「상태 테두리」). 배치도 칸·목록 줄, 이 기기와 다른 기기가 같은 판정을 쓴다. 창에는 하는 중의 비(`weather`)만 온다.

use crate::{gpu, sprites, theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaneSignal {
    /// 승인·질문 — 사람이 답해야 풀린다.
    Yours,
    /// 오류로 멈췄다.
    Trouble,
    /// 압축 중. 몫을 모르면 `None`.
    Compacting(Option<u8>),
    /// 못 본 끝남.
    Done,
    /// 뒤에서 도는 중.
    Behind,
}

/// 신호를 가르는 재료. 이 기기 칸과 다른 기기 칸이 같은 모양으로 채운다.
#[derive(Clone, Copy, Default)]
pub(crate) struct Facts {
    pub waiting: bool,
    pub compacting: bool,
    pub compact_pct: Option<u8>,
    pub busy: bool,
    pub error: bool,
    pub done: bool,
    pub behind: bool,
}

const SHAKE_SECS: f32 = 0.5;

impl PaneSignal {
    /// 급한 쪽이 이긴다. 하는 중은 비(`weather`)와 걷는 캐릭터가 말해서 `None` 이다.
    pub(crate) fn of(f: Facts) -> Option<Self> {
        if f.waiting {
            Some(Self::Yours)
        } else if f.compacting {
            Some(Self::Compacting(f.compact_pct))
        } else if f.busy {
            None
        } else if f.error {
            Some(Self::Trouble)
        } else if f.done {
            Some(Self::Done)
        } else {
            f.behind.then_some(Self::Behind)
        }
    }

    pub(crate) fn tone(self) -> [u8; 4] {
        match self {
            Self::Yours => theme::attention(),
            Self::Trouble => theme::danger(),
            // 끝남은 「보는 칸」과 같은 강조색이지만 안쪽 판이 함께 차 있어 갈린다.
            Self::Done | Self::Behind => theme::accent(),
            // 다 차면 실선이 된다 — 「보는 칸」의 강조색과 같으면 둘이 안 갈린다.
            Self::Compacting(_) => theme::lerp(theme::accent(), theme::text(), 0.45),
        }
    }

    /// 배치도 칸 테두리. 부르는 상태는 통째로 제 색이고, 압축은 본디 테두리 위에 몫만큼의 선을 얹는다.
    /// 고른 칸(`cur`)이면 초점 실선과 뭉치지 않게 그 안쪽에 긋는다. 뒤에서 도는 칸의 점선은 `map_cell` 이 선 자체를 끊는다. 숨쉬는 것은 안쪽 채움이다 — 테두리까지 흐려지면
    /// 칸의 윤곽이 주기마다 사라져 배치도가 통째로 일렁인다.
    pub(crate) fn solid_edge(self) -> Option<[u8; 4]> {
        matches!(self, Self::Yours | Self::Trouble | Self::Done).then(|| self.tone())
    }

    pub(crate) fn paint_edge(self, g: &mut gpu::GpuRenderer, (x, y, w, h): (f32, f32, f32, f32), cur: bool) {
        const T: f32 = 1.5;
        let by = if cur { 2.5 } else { 0.0 };
        let cell = (x + by, y + by, w - 2.0 * by, h - 2.0 * by);
        match self {
            Self::Compacting(Some(p)) => around(g, cell, corner(cell.2, cell.3), T, f32::from(p.min(100)) / 100.0, self.tone()),
            _ => {}
        }
    }

    /// 방 아이콘(한 변 `size`, 모서리 `r`)의 판과 테두리. 배치도 칸과 같은 말을 작은 판에 옮긴 것이라 색·숨·점선·몫의 뜻이 같다.
    /// `ground` 는 점선을 끊을 판 밖의 색.
    pub(crate) fn paint_plate(self, g: &mut gpu::GpuRenderer, (x, y, size): (f32, f32, f32), r: f32, quiet: bool, ground: [u8; 4]) {
        let t = if size >= 30.0 { 2.0 } else { 1.5 };
        if let Some(fill) = self.fill(quiet) { g.round_rect_fill(x, y, size, size, r, fill); }
        match self {
            Self::Compacting(share) => around(g, (x, y, size, size), r, t, share.map_or(0.0, |p| f32::from(p.min(100)) / 100.0), self.tone()),
            Self::Behind => {
                g.round_rect_stroke(x, y, size, size, r, t, self.tone());
                dash(g, (x, y, size, size), r, t, ground);
            }
            _ => g.round_rect_stroke(x, y, size, size, r, t, self.tone()),
        }
    }

    /// 숨쉬는 주기(초). 내 차례가 끝남보다 두 배 빠르다.
    fn period(self) -> Option<f32> {
        match self {
            Self::Yours => Some(1.0),
            Self::Done => Some(2.0),
            _ => None,
        }
    }

    /// 지금 밝기 `low..=1`. 사람이 그 방을 보러 와 멈춘 칸(`quiet`)은 밝은 채 선다.
    pub(crate) fn level(self, quiet: bool, low: f32) -> f32 {
        match self.period() {
            Some(period) if !quiet => low + (1.0 - low) * sprites::pulse(period),
            _ => 1.0,
        }
    }

    /// 얼굴 대신 서는 몸짓 — 내 차례는 손을 흔들고 끝나면 만세한다. 그림이 없는 테마는 `false` 로 얼굴에 맡긴다.
    pub(crate) fn paint_pose(self, g: &mut gpu::GpuRenderer, who: &str, (fx, fy, face): (f32, f32, f32), quiet: bool) -> bool {
        let motion = match self {
            Self::Yours => "wave",
            Self::Done => "cheer",
            _ => return false,
        };
        // 전신이라 얼굴 상자 그대로면 얼굴보다 훨씬 작아 보인다. 커진 몫은 위아래로 나누고, 칸 테두리를 넘지 않는 데서 그친다.
        let size = (face * 1.12).round();
        sprites::draw_student_pose(g, who, motion, quiet, fx + (face - size) * 0.5, fy + (face - size) * 0.5, size)
    }

    /// 배치도 칸 안쪽에 깔 채움. 테두리만으로는 40px 칸이 멀리서 안 보인다.
    pub(crate) fn fill(self, quiet: bool) -> Option<[u8; 4]> {
        let alpha = match self {
            Self::Yours | Self::Done if quiet => 90.0,
            Self::Yours | Self::Done => 150.0 * self.level(false, 0.2),
            Self::Trouble => 38.0,
            _ => return None,
        };
        Some(theme::with_alpha(self.tone(), alpha as u8))
    }
}

impl crate::App {
    /// 오류로 멈춘 칸마다 그 순간을 적는다. 풀리면 지워 다음 오류가 다시 흔들린다.
    pub(crate) fn note_trouble(&mut self) {
        let stuck = |a: &crate::stream::PaneStatusView| matches!(a.state, crate::agent_state::AgentState::Error { .. });
        let live = &self.pane_activity;
        self.trouble_at.retain(|id, _| live.get(id).is_some_and(stuck));
        for (id, _) in live.iter().filter(|(_, a)| stuck(a)) {
            if !self.trouble_at.contains_key(id) {
                self.trouble_at.insert(id.clone(), std::time::Instant::now());
            }
        }
    }
}

/// 오류로 멈춘 순간의 흔들림(가로 px). 반 초 안에 잦아들고 다시 안 온다.
pub(crate) fn shake(age: f32) -> f32 {
    if !(0.0..SHAKE_SECS).contains(&age) || crate::motion::reduced() {
        return 0.0;
    }
    sprites::chrome_changes_in(16.0);
    (age * std::f32::consts::TAU * 8.0).sin() * 4.0 * (1.0 - age / SHAKE_SECS)
}

/// 칸 모서리의 둥글기. 작은 칸에서는 그만큼 줄인다.
pub(crate) fn corner(w: f32, h: f32) -> f32 {
    6.0_f32.min(w * 0.2).min(h * 0.2)
}

/// 이미 그린 테두리 선을 `gap` 색으로 끊어 점선으로 만든다. 모서리 넷은 둥근 획 하나로 남아 점선이 칸의 윤곽을 그대로 따른다 —
/// 곧은 막대만 얹던 때는 모서리가 비어 점선과 칸이 따로 놀았다.
pub(crate) fn dash(g: &mut gpu::GpuRenderer, (x, y, w, h): (f32, f32, f32, f32), r: f32, t: f32, gap: [u8; 4]) {
    for (at, len) in gaps(w, r) {
        g.rect(x + at, y, len, t, gap);
        g.rect(x + at, y + h - t, len, t, gap);
    }
    for (at, len) in gaps(h, r) {
        g.rect(x, y + at, t, len, gap);
        g.rect(x + w - t, y + at, t, len, gap);
    }
}

/// 길이 `side` 인 변에서 비울 토막 `(시작, 길이)`. 모서리 획이 곧은 자리로 조금 나오고, 그 사이를 같은 간격으로 나눈다.
fn gaps(side: f32, r: f32) -> Vec<(f32, f32)> {
    const ON: f32 = 5.5;
    const OFF: f32 = 4.0;
    let from = r + 1.0;
    let room = side - 2.0 * from;
    if room < OFF {
        return Vec::new();
    }
    let dashes = ((room - OFF) / (ON + OFF)).round().max(0.0);
    let off = (room - dashes * ON) / (dashes + 1.0);
    (0..=dashes as usize).map(|i| (from + i as f32 * (ON + off), off)).collect()
}

/// 왼쪽 위에서 시계 방향으로 둘레의 `share` 만큼 찬 테두리. 나머지는 옅게 남긴다. 둥근 윤곽을 통째로 그리되 찬 몫만 보이게 자른다.
fn around(g: &mut gpu::GpuRenderer, (x, y, w, h): (f32, f32, f32, f32), r: f32, t: f32, share: f32, col: [u8; 4]) {
    g.round_rect_stroke(x, y, w, h, r, t, theme::with_alpha(col, 0x48));
    let mut left = 2.0 * (w + h) * share.clamp(0.0, 1.0);
    let band = r.max(t);
    for (side, len) in [w, h, w, h].into_iter().enumerate() {
        let on = left.clamp(0.0, len);
        left -= len;
        let window = match side {
            0 => (x, y, on, band),
            1 => (x + w - band, y + band, band, on.min(h - band) - band),
            2 => (x + w - on, y + h - band, on, band),
            _ => (x, y + h - on.min(h - band), band, on.min(h - band) - band),
        };
        if window.2 <= 0.0 || window.3 <= 0.0 { continue; }
        g.push_clip(window.0, window.1, window.2, window.3);
        g.round_rect_stroke(x, y, w, h, r, t, col);
        g.pop_clip();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_urgent_state_wins() {
        let all = Facts { waiting: true, compacting: true, compact_pct: Some(40), busy: true, error: true, done: true, behind: true };
        assert_eq!(PaneSignal::of(all), Some(PaneSignal::Yours));
        assert_eq!(PaneSignal::of(Facts { waiting: false, ..all }), Some(PaneSignal::Compacting(Some(40))));
        let working = Facts { waiting: false, compacting: false, ..all };
        assert_eq!(PaneSignal::of(working), None, "도구 하나가 실패해도 도는 중이면 멈춘 오류가 아니다");
        let rest = Facts { busy: false, ..working };
        assert_eq!(PaneSignal::of(rest), Some(PaneSignal::Trouble));
        assert_eq!(PaneSignal::of(Facts { error: false, ..rest }), Some(PaneSignal::Done));
        assert_eq!(PaneSignal::of(Facts { error: false, done: false, ..rest }), Some(PaneSignal::Behind));
        assert_eq!(PaneSignal::of(Facts::default()), None);
    }

    #[test]
    fn your_turn_breathes_faster_than_done() {
        assert!(PaneSignal::Yours.period() < PaneSignal::Done.period());
        assert_eq!(PaneSignal::Trouble.period(), None);
    }

    #[test]
    fn a_full_edge_never_looks_like_the_focused_cell() {
        for s in [PaneSignal::Yours, PaneSignal::Trouble, PaneSignal::Compacting(Some(100))] {
            assert_ne!(s.tone(), theme::accent(), "{s:?}");
        }
        assert!(PaneSignal::Done.fill(true).is_some(), "같은 강조색이라 안쪽 판이 갈라 준다");
        assert_eq!(PaneSignal::Behind.solid_edge(), None, "점선이라 강조색이어도 실선과 갈린다");
    }

    #[test]
    fn dashes_are_even_and_leave_the_corners() {
        for side in [24.0_f32, 40.0, 58.0, 110.0, 333.0] {
            let gaps = gaps(side, 6.0);
            let (first, last) = (gaps[0], gaps[gaps.len() - 1]);
            assert!(first.0 >= 6.0 && (last.0 + last.1 - (side - first.0)).abs() < 0.01, "{side}: 양 끝이 다르다");
            assert!(gaps.iter().all(|g| (g.1 - first.1).abs() < 0.01 && (2.0..=8.0).contains(&g.1)), "{side}: {gaps:?}");
        }
        assert!(gaps(12.0, 6.0).is_empty());
    }
}
