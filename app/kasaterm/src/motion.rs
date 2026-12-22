//! 앱 움직임의 길이·곡선 토큰 한곳. 값과 까닭은 docs/design.md B 「움직임 토큰」·「사이드바 움직임」.
//!
//! 칸 묶음은 미끄러지고, 줄·칸·카드는 새 자리로 가라앉고, 생기는 것은 흐림에서 떠오른다.
//! 동작 줄이기가 켜져 있으면 모두 그 자리에 바로 선다.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 상태가 새로 들어설 때(새 판 카드 글자 교차 등) — SwiftUI 기본 스프링을 실측한 값.
pub(crate) const RESPONSE_ENTER: f32 = 0.37;
/// 원래 상태로 돌아갈 때.
pub(crate) const RESPONSE_SETTLE: f32 = 0.55;
/// 칸 나누기 — 새 칸이 기준 칸 끝에서 밀려 들어온다.
pub(crate) const RESPONSE_PANE_SPLIT: f32 = 0.19;
/// 칸 닫기(남은 칸이 메움)·확대·되돌리기.
pub(crate) const RESPONSE_PANE: f32 = 0.18;
/// 사이드바 줄이 비키고 올라오는 자리 — 넣기 0.27·빼기 0.28 실측을 하나로 둔다.
pub(crate) const RESPONSE_ROW: f32 = 0.27;
/// 줄을 넣을 때 새 줄은 자리가 거의 난 뒤에 떠오른다.
pub(crate) const ROW_FADE_DELAY: Duration = Duration::from_millis(130);
/// 줄이 떠오르고 흐려지는 시간.
pub(crate) const ROW_FADE: Duration = Duration::from_millis(60);
/// 완료 알림이 칸 머리·완료 점을 한 번 밝혔다 걷히는 시간.
pub(crate) const NOTIFY_FLASH: Duration = Duration::from_millis(1800);
/// 계정이 바뀐 순간 계정 칩 둘레가 반짝이는 시간. 「무슨 일이 있었다」만 알리면 되어 짧다.
pub(crate) const ACCOUNT_FLASH: Duration = Duration::from_millis(900);
/// 테마 전환의 옛 배경이 픽셀 블록으로 걷히는 시간 — 무엇이 바뀌었는지 읽을 만큼만.
pub(crate) const THEME_MELT: Duration = Duration::from_millis(340);
/// 칸에 학생 배너가 걸어 들어오는 시간.
pub(crate) const STUDENT_ENTRANCE: Duration = Duration::from_millis(1350);
/// OS 동작 줄이기를 다시 읽는 간격.
const REDUCED_REREAD: Duration = Duration::from_secs(2);

/// 임계감쇠 스프링 — 0 에서 시작해 넘치지 않고 1 로 다가간다. `1-(1+ωt)e^(-ωt)`, `ω = 2π/response`.
pub(crate) fn spring(elapsed_s: f32, response_s: f32) -> f32 {
    if response_s <= 0.0 {
        return 1.0;
    }
    let x = std::f32::consts::TAU / response_s * elapsed_s.max(0.0);
    1.0 - (1.0 + x) * (-x).exp()
}

/// 99.5% 에 닿았나 — response 의 약 1.18배. 여기서 끝 값으로 내려 앉힌다.
pub(crate) fn spring_done(elapsed_s: f32, response_s: f32) -> bool {
    spring(elapsed_s, response_s) >= 0.995
}

/// `start` 부터 `now` 까지 간 스프링 정도. 다 왔으면 정확히 1 — 반 픽셀이 남아 떨지 않게.
pub(crate) fn spring_since(start: Instant, now: Instant, response_s: f32) -> f32 {
    let t = now.saturating_duration_since(start).as_secs_f32();
    if spring_done(t, response_s) { 1.0 } else { spring(t, response_s) }
}

/// 동작 줄이기 — macOS 「동작 줄이기」·Windows 「애니메이션 효과」 끔·`KASATERM_REDUCE_MOTION=1`.
/// 켜져 있으면 모든 움직임이 바로 서고 계속 도는 것도 멈춘 그림으로 선다. OS 값은 2초마다 다시 읽는다.
pub(crate) fn reduced() -> bool {
    static CACHE: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, still)) = *cache {
        if at.elapsed() < REDUCED_REREAD {
            return still;
        }
    }
    // 환경 값은 격리 검증이 OS 설정을 안 건드리고 같은 길을 타게 한다.
    let still = std::env::var_os("KASATERM_REDUCE_MOTION").is_some_and(|v| v == "1")
        || crate::weather::os_motion().reduce_motion;
    *cache = Some((Instant::now(), still));
    still
}

/// 설정 「움직임」. 칸·사이드바·줄이 자리를 옮기는 빠르기만 정한다 — 도는 표시·깜빡임은 `reduced()` 만 본다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Style { Snappy, Natural, Off }

static STYLE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(Style::Snappy as u8);

impl Style {
    pub(crate) const CHOICES: [(Self, &'static str, &'static str); 3] =
        [(Self::Snappy, "snappy", "빠르게"), (Self::Natural, "natural", "부드럽게"), (Self::Off, "off", "끔")];

    pub(crate) fn set(self) { STYLE.store(self as u8, std::sync::atomic::Ordering::Relaxed); }

    fn current() -> Self {
        match STYLE.load(std::sync::atomic::Ordering::Relaxed) {
            1 => Self::Natural,
            2 => Self::Off,
            _ => Self::Snappy,
        }
    }

    /// 길이에 곱하는 값. 끔은 `still()` 이 먼저 막으므로 여기 오지 않는다.
    fn pace(self) -> f32 { if self == Self::Natural { 1.7 } else { 1.0 } }
}

/// 자리를 옮기는 움직임을 하지 않는가 — OS 동작 줄이기이거나 설정에서 껐다.
pub(crate) fn still() -> bool { Style::current() == Style::Off || reduced() }

/// 설정한 빠르기로 늘인 스프링 길이.
pub(crate) fn paced(response_s: f32) -> f32 { response_s * Style::current().pace() }

fn slide_span() -> Duration { SLIDE.mul_f32(Style::current().pace()) }

/// 사이드바를 여닫을 때 칸 묶음이 미끄러지는 시간.
pub(crate) const SLIDE: Duration = Duration::from_millis(280);
/// 앱을 켠 직후 처음 보는 것은 원래 있던 것이다 — 이 사이에 처음 본 열쇠는 떠오르지 않는다.
const PRIME: Duration = Duration::from_millis(600);
/// 이만큼 안 보인 열쇠는 잊는다. 다시 보이면 새로 생긴 것으로 친다.
const FORGET: Duration = Duration::from_secs(30);

/// 시작이 빠르고 끝에서 길게 가라앉는 곡선. `power` 가 클수록 앞쪽에 몰린다.
pub(crate) fn ease_out(t: f32, power: i32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(power)
}

/// 양끝이 부드러운 곡선 — 흐림에 쓴다. 선형 흐림은 끝에서 툭 끊긴다.
pub(crate) fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn progress(now: Instant, start: Instant, span: Duration) -> f32 {
    if span.is_zero() {
        return 1.0;
    }
    (now.saturating_duration_since(start).as_secs_f32() / span.as_secs_f32()).clamp(0.0, 1.0)
}

/// 사이드바 여닫기 한 번. 도중에 다시 누르면 지금 펴진 정도에서 반대로 간다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Slide {
    pub(crate) opening: bool,
    from: f32,
    start: Instant,
}

impl Slide {
    pub(crate) fn new(opening: bool, from: f32, start: Instant) -> Self {
        Slide { opening, from: from.clamp(0.0, 1.0), start }
    }

    /// 펴진 정도 — 0 닫힘, 1 열림.
    pub(crate) fn open_at(&self, now: Instant) -> f32 {
        let to = if self.opening { 1.0 } else { 0.0 };
        self.from + (to - self.from) * ease_out(progress(now, self.start, slide_span()), 5)
    }

    pub(crate) fn done(&self, now: Instant) -> bool {
        progress(now, self.start, slide_span()) >= 1.0
    }
}

/// 칸 묶음 안의 가로 구간 `(x, w)` 를 미끄러지는 왼쪽 끝에 맞춰 편다. 오른쪽 끝은 그대로다.
///
/// 격자는 자리 잡힌 칸 크기로 이미 맞춰 두었다. 열 때는 끝 크기(좁은 쪽)로, 닫을 때는 끝난 뒤에
/// 맞추므로 미끄러지는 동안 칸은 늘 글자판보다 넓다 — 글자가 잘리지 않고 다시 감기지도 않는다.
pub(crate) fn stretch_x(x: f32, w: f32, settled_left: f32, right: f32, slid_left: f32) -> (f32, f32) {
    let span = right - settled_left;
    if span <= 0.0 {
        return (x, w);
    }
    let k = (right - slid_left) / span;
    (slid_left + (x - settled_left) * k, w * k)
}

#[derive(Clone, Copy, Debug)]
struct Glider {
    from: [f32; 4],
    to: [f32; 4],
    start: Instant,
    born: Instant,
    fresh: bool,
    seen: Instant,
}

/// 열쇠마다 마지막 목표로 가라앉는 값. 같은 장면에서 같은 목표로 몇 번을 물어도 같은 값을 준다 —
/// 그리기와 클릭 판정이 같은 사각을 봐야 하므로. 배치 계산은 `&self` 로 돌아서 안쪽에서 바꾼다.
#[derive(Default)]
pub(crate) struct Glide {
    items: RefCell<HashMap<String, Glider>>,
    now: Cell<Option<Instant>>,
    first: Cell<Option<Instant>>,
    still: Cell<bool>,
    hold: Cell<bool>,
}

impl Glide {
    /// 장면 하나의 시각을 정한다. 이 장면의 모든 물음이 이 시각을 쓴다.
    pub(crate) fn frame(&self, now: Instant, still: bool) {
        self.now.set(Some(now));
        if self.first.get().is_none() {
            self.first.set(Some(now));
        }
        self.still.set(still);
        self.hold.set(false);
        self.items.borrow_mut().retain(|_, g| now.saturating_duration_since(g.seen) < FORGET);
    }

    /// 손으로 끄는 중(사이드바 폭·방 높이) — 이 장면은 가라앉히지 않고 손을 그대로 따른다.
    pub(crate) fn hold(&self, on: bool) {
        self.hold.set(on);
    }

    /// 이 장면의 시각 — 장면 밖의 클릭 판정도 마지막 장면과 같은 자리를 본다.
    pub(crate) fn now(&self) -> Instant {
        self.now.get().unwrap_or_else(Instant::now)
    }

    fn value(g: &Glider, now: Instant) -> [f32; 4] {
        let e = spring_since(g.start, now, paced(RESPONSE_ROW));
        if e >= 1.0 {
            return g.to;
        }
        std::array::from_fn(|i| g.from[i] + (g.to[i] - g.from[i]) * e)
    }

    /// 새로 생긴 열쇠가 떠오른 정도 — 자리가 거의 난 뒤(`ROW_FADE_DELAY`)부터 `ROW_FADE` 동안.
    fn risen(g: &Glider, now: Instant) -> f32 {
        smooth(progress(now, g.born + ROW_FADE_DELAY, ROW_FADE))
    }

    /// `key` 가 지금 서 있을 자리. 목표가 바뀌면 지금 자리에서 새 목표로 간다.
    pub(crate) fn at(&self, key: &str, target: [f32; 4]) -> [f32; 4] {
        let now = self.now();
        let primed = self.first.get().is_some_and(|f| now.saturating_duration_since(f) >= PRIME);
        // 장면을 한 번도 안 그렸으면(테스트·헤드리스 계산) 움직일 화면이 없다 — 바로 선다.
        let still = self.still.get() || self.now.get().is_none();
        let snap = still || self.hold.get();
        let mut items = self.items.borrow_mut();
        match items.get_mut(key) {
            Some(g) => {
                g.seen = now;
                if g.to != target {
                    g.from = if snap { target } else { Self::value(g, now) };
                    g.to = target;
                    // 장면 밖(누름 판정)에서 먼저 물으면 장면 시각이 낡았을 수 있다 — 앱이 멈췄다 돌아오면 이미 끝난
                    // 움직임이 된다. 시작은 지금보다 앞서지 않는다.
                    g.start = Instant::now().max(now);
                }
                Self::value(g, now)
            }
            None => {
                items.insert(key.to_string(), Glider {
                    from: target,
                    to: target,
                    start: now,
                    born: Instant::now().max(now),
                    fresh: primed && !still,
                    seen: now,
                });
                target
            }
        }
    }

    /// 사라진 것을 잊는다 — 닫힌 칸 번호는 곧 다시 쓰여, 기억해 두면 새 줄이 옛 자리에서 미끄러지고 떠오르지 않는다.
    pub(crate) fn forget(&self, key: &str) {
        self.items.borrow_mut().remove(key);
    }

    /// 한 값만 가라앉힌다 — 높이처럼 숫자 하나인 것.
    pub(crate) fn scalar(&self, key: &str, target: f32) -> f32 {
        self.at(key, [target, 0.0, 0.0, 0.0])[0]
    }

    /// `prefix` 뒤에 방 번호를 붙인 열쇠를 새 번호로 옮긴다. 없어진 방(`None`)의 열쇠는 버린다.
    pub(crate) fn remap(&self, prefix: &str, map: impl Fn(usize) -> Option<usize>) {
        let mut items = self.items.borrow_mut();
        let numbered: Vec<(String, usize)> = items.keys()
            .filter_map(|k| Some((k.clone(), k.strip_prefix(prefix)?.parse().ok()?)))
            .collect();
        let moved: Vec<(usize, Glider)> = numbered.into_iter()
            .filter_map(|(k, i)| Some((i, items.remove(&k)?)))
            .collect();
        for (i, g) in moved {
            if let Some(j) = map(i) {
                items.insert(format!("{prefix}{j}"), g);
            }
        }
    }

    /// 새로 생긴 열쇠는 흐림에서 떠오른다 — 0..1. 원래 있던 것은 1.
    pub(crate) fn appear(&self, key: &str) -> f32 {
        match self.items.borrow().get(key) {
            Some(g) if g.fresh => Self::risen(g, self.now()),
            _ => 1.0,
        }
    }

    /// 아직 가라앉는 중이거나 떠오르는 중인 것이 있나 — 있으면 다음 장면을 부른다.
    pub(crate) fn moving(&self) -> bool {
        let now = self.now();
        self.items.borrow().values().any(|g| {
            (g.from != g.to && spring_since(g.start, now, paced(RESPONSE_ROW)) < 1.0) || (g.fresh && Self::risen(g, now) < 1.0)
        })
    }
}

type Rect = (f32, f32, f32, f32);

/// 빠지는 줄 — 사라진 줄을 마지막 자리·모양 그대로 `ROW_FADE` 동안 흐리며 남긴다. 남은 줄은 그사이
/// `Glide` 로 빈자리를 메운다. 줄의 내용(칸 이름·상태)은 칸이 닫히면 같이 사라지므로 지난 장면 것을 쥔다.
pub(crate) struct Leaving<T> {
    last: Vec<(usize, String, Rect, T)>,
    gone: Vec<(Instant, usize, String, Rect, T)>,
    rooms: usize,
}

impl<T> Default for Leaving<T> {
    fn default() -> Self {
        Leaving { last: Vec::new(), gone: Vec::new(), rooms: 0 }
    }
}

impl<T: Clone> Leaving<T> {
    /// 이 장면의 줄을 보고, 흐려지는 중인 빠진 줄을 보이는 정도와 함께 돌려준다. 방 수가 바뀌었거나(방 번호가
    /// 밀린다) `open(방)` 이 거짓인 방(접힘·목록 아님·사이드바 닫힘)의 줄은 흐리지 않고 바로 뺀다.
    pub(crate) fn pass(&mut self, now: Instant, still: bool, rooms: usize, rows: &[(usize, String, Rect)], infos: &[T],
        open: impl Fn(usize) -> bool) -> Vec<(usize, String, Rect, T, f32)> {
        let here = |id: &str| rows.iter().any(|(_, r, _)| r == id);
        if !still && self.rooms == rooms {
            for (wi, id, rect, info) in self.last.drain(..) {
                if !here(&id) && open(wi) {
                    self.gone.push((now, wi, id, rect, info));
                }
            }
        }
        self.rooms = rooms;
        self.gone.retain(|(at, _, id, ..)| !here(id) && progress(now, *at, ROW_FADE) < 1.0 && !still);
        self.last = rows.iter().zip(infos).map(|((wi, id, rect), info)| (*wi, id.clone(), *rect, info.clone())).collect();
        self.gone.iter()
            .map(|(at, wi, id, rect, info)| (*wi, id.clone(), *rect, info.clone(), 1.0 - smooth(progress(now, *at, ROW_FADE))))
            .collect()
    }

    pub(crate) fn fading(&self) -> bool {
        !self.gone.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(base: Instant, v: u64) -> Instant {
        base + Duration::from_millis(v)
    }

    #[test]
    fn spring_is_critically_damped_and_lands_near_one_point_one_eight_response() {
        assert_eq!(spring(0.0, 0.19), 0.0);
        let mut last = 0.0;
        for i in 1..=60 {
            let v = spring(i as f32 / 120.0, 0.19);
            assert!(v > last && v < 1.0, "넘치지 않고 늘 오른다: {v}");
            last = v;
        }
        assert!(!spring_done(0.19 * 1.15, 0.19));
        assert!(spring_done(0.19 * 1.19, 0.19));
        assert_eq!(spring(0.1, 0.0), 1.0);
        let t0 = Instant::now();
        assert_eq!(spring_since(t0, t0 + Duration::from_millis(230), 0.19), 1.0);
    }

    #[test]
    fn slide_starts_fast_and_lands_on_time() {
        let t0 = Instant::now();
        let s = Slide::new(true, 0.0, t0);
        assert_eq!(s.open_at(t0), 0.0);
        // Rex 실측: 닫기·열기 모두 처음 50ms 에 절반 넘게 간다.
        assert!(s.open_at(ms(t0, 50)) > 0.55, "{}", s.open_at(ms(t0, 50)));
        assert!(s.open_at(ms(t0, 140)) > 0.95);
        assert_eq!(s.open_at(ms(t0, 280)), 1.0);
        assert!(s.done(ms(t0, 280)) && !s.done(ms(t0, 200)));
        let back = Slide::new(false, 0.6, t0);
        assert_eq!(back.open_at(t0), 0.6);
        assert_eq!(back.open_at(ms(t0, 400)), 0.0);
    }

    #[test]
    fn stretched_cards_keep_the_right_edge_and_meet_the_sliding_edge() {
        // 칸 둘이 [246, 700] 을 반씩 나눈다. 왼쪽 끝이 6 까지 나갔다.
        let (x0, w0) = stretch_x(246.0, 224.0, 246.0, 700.0, 6.0);
        let (x1, w1) = stretch_x(476.0, 224.0, 246.0, 700.0, 6.0);
        assert_eq!(x0, 6.0);
        assert!((x1 + w1 - 700.0).abs() < 1e-3);
        assert!(w0 > 224.0 && (w0 - w1).abs() < 1e-3);
        assert_eq!(stretch_x(300.0, 50.0, 246.0, 700.0, 246.0), (300.0, 50.0));
    }

    #[test]
    fn glide_moves_from_where_it_stands_and_settles() {
        let t0 = Instant::now();
        let g = Glide::default();
        g.frame(t0, false);
        assert_eq!(g.scalar("h", 100.0), 100.0);
        g.frame(ms(t0, 1000), false);
        assert_eq!(g.scalar("h", 0.0), 100.0);
        assert_eq!(g.scalar("h", 0.0), 100.0, "같은 장면에서 다시 물어도 같은 값");
        g.frame(ms(t0, 1100), false);
        let mid = g.scalar("h", 0.0);
        assert!(mid > 0.0 && mid < 50.0, "{mid}");
        assert!(g.moving());
        // 가는 도중 목표가 바뀌면 지금 자리에서 다시 간다 — 튀지 않는다.
        g.frame(ms(t0, 1150), false);
        let here = g.scalar("h", 0.0);
        assert_eq!(g.scalar("h", 80.0), here);
        g.frame(ms(t0, 1500), false);
        assert_eq!(g.scalar("h", 80.0), 80.0);
        assert!(!g.moving());
    }

    #[test]
    fn only_keys_born_after_launch_fade_in() {
        let t0 = Instant::now();
        let g = Glide::default();
        g.frame(t0, false);
        g.at("old", [0.0; 4]);
        assert_eq!(g.appear("old"), 1.0);
        g.frame(ms(t0, 2000), false);
        g.at("new", [0.0; 4]);
        assert_eq!(g.appear("new"), 0.0);
        // Rex 실측: 자리가 나는 동안(약 130ms)은 비어 있다가 60ms 동안 떠오른다.
        g.frame(ms(t0, 2120), false);
        assert_eq!(g.appear("new"), 0.0);
        g.frame(ms(t0, 2160), false);
        let half = g.appear("new");
        assert!(half > 0.3 && half < 0.7, "{half}");
        assert!(g.moving());
        g.frame(ms(t0, 2190), false);
        assert_eq!(g.appear("new"), 1.0);
        // 잊은 열쇠가 같은 이름으로 다시 오면 새로 생긴 것이다.
        g.forget("new");
        g.frame(ms(t0, 2300), false);
        g.at("new", [0.0; 4]);
        assert_eq!(g.appear("new"), 0.0);
    }

    #[test]
    fn a_removed_row_fades_where_it_stood_and_then_goes() {
        let t0 = Instant::now();
        let mut l: Leaving<&str> = Leaving::default();
        let rect = (0.0, 30.0, 200.0, 30.0);
        let rows = vec![(0, "%1".to_string(), (0.0, 0.0, 200.0, 30.0)), (0, "%2".to_string(), rect)];
        assert!(l.pass(t0, false, 1, &rows, &["a", "b"], |_| true).is_empty());
        let after = vec![rows[0].clone()];
        let gone = l.pass(t0, false, 1, &after, &["a"], |_| true);
        assert_eq!(gone.len(), 1);
        assert_eq!((gone[0].1.as_str(), gone[0].2, gone[0].3, gone[0].4), ("%2", rect, "b", 1.0));
        let mid = l.pass(ms(t0, 30), false, 1, &after, &["a"], |_| true);
        assert!(mid[0].4 > 0.2 && mid[0].4 < 0.8, "{}", mid[0].4);
        assert!(l.pass(ms(t0, 60), false, 1, &after, &["a"], |_| true).is_empty());
        assert!(!l.fading());
        // 접힌 방·방 수가 바뀐 장면·동작 줄이기에서는 바로 뺀다.
        l.pass(ms(t0, 100), false, 1, &rows, &["a", "b"], |_| true);
        assert!(l.pass(ms(t0, 110), false, 1, &after, &["a"], |_| false).is_empty());
        l.pass(ms(t0, 120), false, 1, &rows, &["a", "b"], |_| true);
        assert!(l.pass(ms(t0, 130), false, 2, &after, &["a"], |_| true).is_empty());
        l.pass(ms(t0, 140), false, 2, &rows, &["a", "b"], |_| true);
        assert!(l.pass(ms(t0, 150), true, 2, &after, &["a"], |_| true).is_empty());
    }

    #[test]
    fn reduced_motion_lands_at_once() {
        let t0 = Instant::now();
        let g = Glide::default();
        g.frame(t0, true);
        g.scalar("h", 10.0);
        g.frame(ms(t0, 2000), true);
        assert_eq!(g.scalar("h", 90.0), 90.0);
        g.at("born", [0.0; 4]);
        assert_eq!(g.appear("born"), 1.0);
        assert!(!g.moving());
    }

    #[test]
    fn without_a_scene_values_land_at_once() {
        let g = Glide::default();
        assert_eq!(g.scalar("h", 10.0), 10.0);
        assert_eq!(g.scalar("h", 90.0), 90.0);
        assert!(!g.moving());
    }

    #[test]
    fn a_held_scene_follows_the_hand() {
        let t0 = Instant::now();
        let g = Glide::default();
        g.frame(t0, false);
        g.scalar("h", 10.0);
        g.frame(ms(t0, 2000), false);
        g.hold(true);
        assert_eq!(g.scalar("h", 90.0), 90.0);
        g.frame(ms(t0, 2010), false);
        assert_eq!(g.scalar("h", 90.0), 90.0);
        assert!(!g.moving());
    }
}
