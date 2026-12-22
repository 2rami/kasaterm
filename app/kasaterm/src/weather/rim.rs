//! 칸 테두리에 맺히는 물 — 선 위의 한 점에서 맺혀 자라고, 옆 방울과 닿으면 합쳐지고, 제 무게를 못 이기면 옆 선을 따라
//! 달려 내려가며 길에 있던 방울을 먹고 잔방울을 흘린다. 칸 안에는 맺히지 않는다.
//!
//! 그릴 때는 방울을 하나씩 그리지 않고 선을 따라 이어진 물의 두께로 본다([`Rim::shown`]) — 동그라미를 선 위에 하나씩 놓으면
//! 줄에 꿴 구슬로 보였다. 젖은 선은 얇은 물막으로 덮이고, 방울은 그 막이 볼록해진 곳이다. 위는 가늘고 아래가 처지며, 가까운
//! 방울끼리는 목이 이어진다.

use std::collections::HashMap;

use super::sim::Rng;

/// 물이 맺히는 선 하나. 자리는 논리 px 다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Line {
    /// 옆 선 — 물이 흘러내린다. `inward` 는 칸 안쪽 방향(왼쪽 선이면 1).
    Side { x: f32, top: f32, bottom: f32, inward: f32, round_top: bool },
    /// 위를 보는 선 — 물이 얹혀 있다 마른다.
    Ledge { x0: f32, x1: f32, y: f32 },
}

const CORNER: f32 = 10.0;

impl Line {
    fn len(&self) -> f32 {
        match *self {
            Self::Side { top, bottom, .. } => (bottom - top).max(0.0),
            Self::Ledge { x0, x1, .. } => (x1 - x0).max(0.0),
        }
    }

    /// 선을 따라 `s` 만큼 간 자리. 둥근 모서리에서는 선이 휘는 만큼 안으로 들어온다.
    fn at(&self, s: f32) -> [f32; 2] {
        match *self {
            Self::Side { x, top, bottom, inward, round_top } => {
                let y = top + s;
                let bend = |left: f32| {
                    let d = (CORNER - left).clamp(0.0, CORNER);
                    CORNER - (CORNER * CORNER - d * d).sqrt()
                };
                let bent = bend(bottom - y).max(if round_top { bend(s) } else { 0.0 });
                [x + inward * bent, y]
            }
            Self::Ledge { x0, y, .. } => [x0 + s, y],
        }
    }
}

struct Bead {
    s: f32,
    r: f32,
    v: f32,
    /// 이보다 커지면 더 못 붙어 있다.
    hold: f32,
    /// 자라는 빠르기의 몫 — 방울마다 달라야 줄지어 자라지 않는다.
    gain: f32,
    /// 다음 잔방울까지 남은 거리.
    shed: f32,
    /// 선 안쪽으로 쏠린 정도, 0..1 — 물은 선 양쪽에 똑같이 붙지 않는다.
    lean: f32,
}

struct Wet {
    beads: Vec<Bead>,
    /// 선을 [`FILM`] px 씩 나눈 칸마다 얼마나 젖었나, 0..1. 물이 지나간 길은 젖었다가 마른다.
    film: Vec<f32>,
    acc: f32,
    unseen: f32,
}

const FILM: f32 = 6.0;
/// 그릴 때 선을 나누는 길이(논리 px).
const STEP: f32 = 1.5;

/// 그릴 물 한 토막 — 선 위의 두 점과, 그 두 점에서 선 안쪽·바깥쪽으로 부푼 두께.
pub(crate) struct Shown {
    pub ends: [[f32; 2]; 2],
    pub inner: [f32; 2],
    pub outer: [f32; 2],
    /// 두 점에서 두께가 선을 따라 변하는 정도(두께에 대한 비, 1/px) — 토막마다 하나로 두면 겉면이 각져 보인다.
    pub steep: [f32; 2],
    /// 안쪽을 가리키는 방향이 진행 방향의 오른쪽이면 1, 왼쪽이면 -1.
    pub hand: f32,
    pub key: u64,
}

pub(crate) struct Rim {
    lines: HashMap<(u64, u8), Wet>,
    rng: Rng,
}

impl Default for Rim {
    fn default() -> Self {
        Self { lines: HashMap::new(), rng: Rng(0xD1B5_4A32_D192_ED03) }
    }
}

const GRAVITY: f32 = 900.0;
/// 맺히기 시작하는 크기와, 이보다 작아지면 마른 것이다.
const SEED: f32 = 0.7;
const GONE: f32 = 0.45;

fn volume(r: f32) -> f32 { r * r * r }

impl Rim {
    pub(crate) fn clear(&mut self) { self.lines.clear(); }

    /// `amount` 는 0(비가 그쳤다)~1(폭우).
    pub(crate) fn step(&mut self, dt: f32, lines: &[(u64, u8, Line, f32)]) {
        for wet in self.lines.values_mut() {
            wet.unseen += dt;
        }
        for &(key, n, line, amount) in lines {
            let wet = self.lines.entry((key, n)).or_insert(Wet { beads: Vec::new(), film: Vec::new(), acc: 0.0, unseen: 0.0 });
            wet.unseen = 0.0;
            wet.step(&mut self.rng, line, amount, dt);
        }
        self.lines.retain(|_, wet| wet.unseen < 2.0);
    }

    pub(crate) fn shown(&self, lines: &[(u64, u8, Line, f32)]) -> Vec<Shown> {
        let mut out = Vec::new();
        for &(key, n, line, _) in lines {
            let Some(wet) = self.lines.get(&(key, n)) else { continue };
            let hand = match line {
                Line::Side { inward, .. } => -inward,
                Line::Ledge { .. } => -1.0,
            };
            let count = (line.len() / STEP) as usize;
            let swell = wet.profile(line, count);
            let whole = |i: usize| swell[i.min(count)][0] + swell[i.min(count)][1];
            let steep = |i: usize| (whole(i + 1) - whole(i.saturating_sub(1))) / (2.0 * STEP * whole(i).max(0.3));
            for i in (0..count).filter(|i| whole(*i) + whole(i + 1) > 0.5) {
                let (a, b) = (swell[i], swell[i + 1]);
                out.push(Shown {
                    ends: [line.at(i as f32 * STEP), line.at((i + 1) as f32 * STEP)],
                    inner: [a[0], b[0]], outer: [a[1], b[1]], steep: [steep(i), steep(i + 1)], hand, key,
                });
            }
        }
        out
    }
}

/// 방울이 가장 부푼 곳에서 `t`(반지름 단위, 아래가 양수) 떨어진 곳의 두께 몫, 0..1. 위는 길게 가늘어지고 아래는 처져 둥글다.
fn sag(t: f32, trail: f32) -> f32 {
    if t <= 0.0 { (-(t / trail).powi(2)).exp() } else { (1.0 - (t / 1.05).powi(2)).max(0.0).powf(0.55) }
}

/// 얹힌 물 — 양옆으로 퍼진 납작한 언덕.
fn mound(t: f32) -> f32 { (1.0 - (t / 1.9).powi(2)).max(0.0).powf(0.8) }

impl Wet {
    /// 선을 따라 [`STEP`] 마다 물의 두께 `[안쪽, 바깥쪽]`.
    fn profile(&self, line: Line, count: usize) -> Vec<[f32; 2]> {
        let falls = matches!(line, Line::Side { .. });
        // 세제곱을 더해 세제곱근을 내면 겹친 방울이 두꺼운 쪽을 따르면서 목이 매끈하게 이어진다.
        let mut cubes = vec![[0.0_f32; 2]; count + 1];
        for (i, c) in cubes.iter_mut().enumerate() {
            let at = i as f32 * STEP / FILM;
            let (k, f) = (at as usize, at.fract());
            let wet = |k: usize| self.film.get(k).copied().unwrap_or(0.0);
            let damp = wet(k) * (1.0 - f) + wet(k + 1) * f;
            // 물막도 고르지 않다.
            let uneven = 0.75 + 0.25 * (i as f32 * 0.21).sin() * (i as f32 * 0.083 + 1.7).sin();
            let film = volume(0.95 * damp * uneven);
            *c = if falls { [film, film] } else { [film, 0.0] };
        }
        for b in &self.beads {
            let trail = 1.35 + b.v * 0.0045;
            let (up, down) = if falls { (b.r * trail * 2.2, b.r * 1.1) } else { (b.r * 1.9, b.r * 1.9) };
            let (first, last) = (((b.s - up) / STEP).max(0.0) as usize, (((b.s + down) / STEP) as usize + 1).min(count));
            // 달리는 물은 길어지는 만큼 얇다.
            let thick = b.r / (1.0 + b.v * 0.0007);
            let sides = if falls { [thick * (0.55 + 0.55 * b.lean), thick * (1.1 - 0.55 * b.lean)] } else { [thick * 1.05, 0.0] };
            for (i, c) in cubes.iter_mut().enumerate().take(last + 1).skip(first) {
                let t = (i as f32 * STEP - b.s) / b.r;
                let share = if falls { sag(t, trail) } else { mound(t) };
                c[0] += volume(sides[0] * share);
                c[1] += volume(sides[1] * share);
            }
        }
        // 둥근 모서리에서는 얇아지며 빠진다 — 반지름 10 짜리 굽은 선에 그만큼 두꺼운 물을 두르면 토막이 부채꼴로 벌어진다.
        let len = line.len();
        let bend = |i: usize| match line {
            Line::Side { round_top, .. } => {
                let s = i as f32 * STEP;
                let room = if round_top { (len - s).min(s + CORNER * 0.5) } else { len - s };
                (room / (CORNER * 1.8)).clamp(0.0, 1.0)
            }
            // 고인 물이 선 끝에서 잘려 보이지 않게.
            Line::Ledge { .. } => ((i as f32 * STEP).min(len - i as f32 * STEP) / 7.0).clamp(0.0, 1.0),
        };
        cubes.into_iter().enumerate().map(|(i, c)| c.map(|v| v.cbrt() * bend(i))).collect()
    }

    fn step(&mut self, rng: &mut Rng, line: Line, amount: f32, dt: f32) {
        let len = line.len();
        let falls = matches!(line, Line::Side { .. });
        if amount > 0.0 && len > 8.0 {
            self.acc += len * (0.005 + 0.012 * amount) * dt;
            while self.acc >= 1.0 {
                self.acc -= 1.0;
                if (self.beads.len() as f32) < len / 9.0 {
                    let hold = if falls { rng.range(3.2, 4.6) } else { rng.range(2.2, 3.4) };
                    self.beads.push(Bead { s: rng.range(0.0, len), r: SEED, v: 0.0, hold, gain: rng.range(0.4, 1.7), shed: rng.range(14.0, 34.0), lean: rng.f() });
                }
            }
        }
        self.film.resize((len / FILM) as usize + 2, 0.0);
        for damp in &mut self.film {
            let soak = if amount > 0.0 { 0.10 + 0.25 * amount } else { 0.0 };
            *damp += (soak - *damp) * (1.0 - (-dt * 0.7).exp());
        }
        let mut trail = Vec::new();
        let mut swept = Vec::with_capacity(self.beads.len());
        for b in &mut self.beads {
            let before = b.s;
            if amount <= 0.0 || b.gain < 0.0 {
                b.r -= 1.4 * dt;
            } else if b.v == 0.0 {
                b.r += b.gain * (0.18 + 0.42 * amount) * dt;
            }
            if falls && (b.v > 0.0 || b.r > b.hold) {
                b.v = (b.v + GRAVITY * (1.0 - 0.35 * (b.hold / b.r).min(1.5)) * dt).min(260.0 + 140.0 * b.r);
                // 선의 흠에 걸려 멈칫한다.
                if rng.f() < 1.1 * dt {
                    b.v *= 0.06;
                }
                let run = b.v * dt;
                b.s += run;
                let (first, last) = ((before / FILM) as usize, (b.s / FILM) as usize);
                for damp in self.film.iter_mut().take(last + 1).skip(first) { *damp = 1.0; }
                b.shed -= run;
                b.r = (volume(b.r) - run * 0.022).max(0.0).cbrt();
                if b.shed <= 0.0 {
                    let r = rng.range(0.7, 1.4_f32).min(b.r * 0.5);
                    b.shed = rng.range(12.0, 34.0);
                    b.r = (volume(b.r) - volume(r)).max(0.0).cbrt();
                    trail.push(Bead { s: b.s - (b.r + r) * 1.3, r, v: 0.0, hold: rng.range(3.2, 4.6), gain: rng.range(0.4, 1.0), shed: 20.0, lean: rng.f() });
                }
                // 물을 다 흘린 방울은 그 자리에 붙는다.
                if b.r < b.hold * 0.55 {
                    b.v = 0.0;
                }
            } else if !falls && b.r > b.hold {
                b.gain = -1.0;
            }
            swept.push(before);
        }
        // 지나간 길에 있던 방울까지 먹는다 — 한 장에 수십 px 를 달려 닿은 것만 보면 건너뛴다.
        for i in 0..self.beads.len() {
            for j in 0..self.beads.len() {
                let (a, b) = (&self.beads[i], &self.beads[j]);
                if i == j || a.r < GONE || b.r < GONE || (volume(a.r), i) < (volume(b.r), j) {
                    continue;
                }
                let reach = (a.r + b.r) * 0.8;
                if b.s > swept[i].min(a.s) - reach && b.s < a.s + reach {
                    let (va, vb) = (volume(a.r), volume(b.r));
                    let (r, v, s) = ((va + vb).cbrt(), (a.v * va + b.v * vb) / (va + vb), if a.v > 0.0 { a.s } else { (a.s * va + b.s * vb) / (va + vb) });
                    let a = &mut self.beads[i];
                    (a.r, a.v, a.s) = (r, v, s);
                    self.beads[j].r = 0.0;
                }
            }
        }
        self.beads.extend(trail);
        self.beads.retain(|b| b.r > GONE && b.s >= 0.0 && b.s <= len);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDE: Line = Line::Side { x: 100.0, top: 0.0, bottom: 600.0, inward: 1.0, round_top: false };

    fn bead(s: f32, r: f32) -> Bead { Bead { s, r, v: 0.0, hold: 3.0, gain: 0.0, shed: 1e9, lean: 0.5 } }
    fn wet(beads: Vec<Bead>) -> Wet { Wet { beads, film: Vec::new(), acc: 0.0, unseen: 0.0 } }

    #[test]
    fn touching_beads_become_one_with_all_their_water() {
        let mut w = wet(vec![bead(100.0, 1.5), bead(101.0, 1.0), bead(300.0, 1.0)]);
        w.step(&mut Rng(7), SIDE, 0.001, 0.0);
        assert_eq!(w.beads.len(), 2);
        assert!((volume(w.beads[0].r) - (volume(1.5) + volume(1.0))).abs() < 1e-3);
    }

    #[test]
    fn water_hangs_below_its_belly_and_necks_join_neighbours() {
        assert!(sag(-1.0, 1.35) > sag(1.0, 1.35), "위로 길게 가늘어지고 아래는 짧게 끝난다");
        assert_eq!(sag(0.0, 1.35), 1.0);
        let thickness = |gap: f32| {
            let w = wet(vec![bead(300.0, 3.0), bead(300.0 + gap, 3.0)]);
            w.profile(SIDE, 400)[((300.0 + gap / 2.0) / STEP) as usize][0]
        };
        assert!(thickness(7.0) > 0.6, "가까운 방울은 목이 이어진다");
        assert!(thickness(40.0) < 0.05, "먼 방울은 떨어져 있다");
        let puddle = wet(vec![bead(1.0, 3.0)]).profile(Line::Ledge { x0: 0.0, x1: 300.0, y: 0.0 }, 200);
        assert!(puddle[0][0] == 0.0 && puddle[4][0] > 0.5, "고인 물은 선 끝에서 얇아진다");
        let corner = wet(vec![bead(594.0, 4.0)]).profile(SIDE, 400);
        assert!(corner[396][0] < 1.6 && corner[400] == [0.0; 2], "모서리에서는 얇아지며 빠진다: {:?}", corner[396]);
    }

    #[test]
    fn a_heavy_bead_runs_faster_and_faster_and_drinks_what_it_passes() {
        let mut w = wet(vec![bead(10.0, 3.9), bead(200.0, 1.2)]);
        let (mut rng, mut last) = (Rng(3), 0.0);
        for _ in 0..12 {
            w.step(&mut rng, SIDE, 0.0001, 1.0 / 60.0);
            let v = w.beads.iter().map(|b| b.v).fold(0.0, f32::max);
            assert!(v >= last, "물은 떨어지면서 빨라진다");
            last = v;
        }
        for _ in 0..90 { w.step(&mut rng, SIDE, 0.0001, 1.0 / 60.0); }
        assert!(!w.beads.iter().any(|b| (b.s - 200.0).abs() < 1.0 && b.r > 1.1), "길에 있던 방울을 먹었다");
    }

    #[test]
    fn beads_stay_on_the_line_and_dry_up_after_the_rain() {
        let mut rim = Rim::default();
        let ledge = Line::Ledge { x0: 0.0, x1: 400.0, y: 50.0 };
        let raining = [(1, 0, SIDE, 1.0), (1, 1, ledge, 1.0)];
        for _ in 0..900 { rim.step(1.0 / 30.0, &raining); }
        let shown = rim.shown(&raining);
        assert!(shown.len() > 200 && shown.len() < 800, "{}", shown.len());
        for piece in &shown {
            for [x, y] in piece.ends {
                assert!((100.0..=100.0 + CORNER).contains(&x) && (0.0..=600.0).contains(&y) || y == 50.0, "선을 벗어났다: {x} {y}");
            }
            assert!(piece.inner.iter().chain(&piece.outer).all(|w| *w < 6.0), "글자에 닿을 만큼 부풀었다");
        }
        let dry = [(1, 0, SIDE, 0.0), (1, 1, ledge, 0.0)];
        for _ in 0..450 { rim.step(1.0 / 30.0, &dry); }
        assert!(rim.shown(&dry).is_empty());
    }
}
