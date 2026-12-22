//! 칸 테두리에 맺히는 물방울 — 선 위의 한 점에서 맺혀 자라고, 옆 방울과 닿으면 합쳐지고, 제 무게를 못 이기면 옆 선을
//! 따라 달려 내려가며 길에 있던 방울을 먹고 잔방울을 흘린다. 칸 안에는 맺히지 않는다.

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
}

struct Wet {
    beads: Vec<Bead>,
    acc: f32,
    unseen: f32,
}

/// 그릴 방울 하나 — 가운데, 반지름(가로·세로), 달리는 만큼 위가 뾰족해지는 정도 0..1.
pub(crate) struct Shown {
    pub at: [f32; 2],
    pub half: [f32; 2],
    pub taper: f32,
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
            let wet = self.lines.entry((key, n)).or_insert(Wet { beads: Vec::new(), acc: 0.0, unseen: 0.0 });
            wet.unseen = 0.0;
            wet.step(&mut self.rng, line, amount, dt);
        }
        self.lines.retain(|_, wet| wet.unseen < 2.0);
    }

    pub(crate) fn shown(&self, lines: &[(u64, u8, Line, f32)]) -> Vec<Shown> {
        lines.iter().flat_map(|&(key, n, line, _)| {
            self.lines.get(&(key, n)).into_iter().flat_map(move |wet| wet.beads.iter().map(move |b| {
                let [x, y] = line.at(b.s);
                let (at, half) = match line {
                    Line::Side { .. } => {
                        let stretch = 1.0 + (b.v * 0.0011).min(0.8);
                        ([x, y], [b.r / stretch.sqrt(), b.r * stretch])
                    }
                    // 얹힌 물은 납작하고 선 위로 올라앉는다.
                    Line::Ledge { .. } => ([x, y - b.r * 0.35], [b.r * 1.12, b.r * 0.82]),
                };
                Shown { at, half, taper: (b.v / 520.0).min(1.0), key }
            }))
        }).collect()
    }
}

impl Wet {
    fn step(&mut self, rng: &mut Rng, line: Line, amount: f32, dt: f32) {
        let len = line.len();
        let falls = matches!(line, Line::Side { .. });
        if amount > 0.0 && len > 8.0 {
            self.acc += len * (0.005 + 0.012 * amount) * dt;
            while self.acc >= 1.0 {
                self.acc -= 1.0;
                if (self.beads.len() as f32) < len / 9.0 {
                    let hold = if falls { rng.range(3.2, 4.6) } else { rng.range(2.2, 3.4) };
                    self.beads.push(Bead { s: rng.range(0.0, len), r: SEED, v: 0.0, hold, gain: rng.range(0.4, 1.7), shed: rng.range(14.0, 34.0) });
                }
            }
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
                b.shed -= run;
                b.r = (volume(b.r) - run * 0.022).max(0.0).cbrt();
                if b.shed <= 0.0 {
                    let r = rng.range(0.7, 1.4_f32).min(b.r * 0.5);
                    b.shed = rng.range(12.0, 34.0);
                    b.r = (volume(b.r) - volume(r)).max(0.0).cbrt();
                    trail.push(Bead { s: b.s - (b.r + r) * 1.3, r, v: 0.0, hold: rng.range(3.2, 4.6), gain: rng.range(0.4, 1.0), shed: 20.0 });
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

    fn bead(s: f32, r: f32) -> Bead { Bead { s, r, v: 0.0, hold: 3.0, gain: 0.0, shed: 1e9 } }
    fn wet(beads: Vec<Bead>) -> Wet { Wet { beads, acc: 0.0, unseen: 0.0 } }

    #[test]
    fn touching_beads_become_one_with_all_their_water() {
        let mut w = wet(vec![bead(100.0, 1.5), bead(101.0, 1.0), bead(300.0, 1.0)]);
        w.step(&mut Rng(7), SIDE, 0.001, 0.0);
        assert_eq!(w.beads.len(), 2);
        assert!((volume(w.beads[0].r) - (volume(1.5) + volume(1.0))).abs() < 1e-3);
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
        assert!(shown.len() > 20 && shown.len() < 150, "{}", shown.len());
        for bead in &shown {
            let [x, y] = bead.at;
            assert!((100.0..=100.0 + CORNER).contains(&x) && (0.0..=600.0).contains(&y) || (y - 50.0).abs() < 2.0, "선을 벗어났다: {x} {y}");
            assert!(bead.half[0] < 7.0, "글자에 닿을 만큼 커졌다");
        }
        let dry = [(1, 0, SIDE, 0.0), (1, 1, ledge, 0.0)];
        for _ in 0..300 { rim.step(1.0 / 30.0, &dry); }
        assert!(rim.shown(&dry).is_empty());
    }
}
