//! 위를 보는 테두리 선(지금 탭의 윗변, 그 양옆의 머리줄 밑선, 칸 안쪽 바닥)에 고이는 물 — 한 점에서 맺혀 자라고, 옆 방울과 닿으면
//! 합쳐지고, 다 자라면 마른다. 칸 안과 옆 선에는 맺히지 않는다.
//!
//! 그릴 때는 방울을 하나씩 그리지 않고 선을 따라 이어진 물의 두께로 본다([`Rim::shown`]) — 동그라미를 선 위에 하나씩 놓으면
//! 줄에 꿴 구슬로 보였다. 젖은 선은 얇은 물막으로 덮이고, 방울은 그 막이 납작하게 부푼 곳이다.

use std::collections::HashMap;

use super::sim::Rng;

/// 물이 얹히는 가로 선. 자리는 논리 px 다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ledge {
    pub x0: f32,
    pub x1: f32,
    pub y: f32,
}

impl Ledge {
    fn len(&self) -> f32 { (self.x1 - self.x0).max(0.0) }
}

struct Bead {
    s: f32,
    r: f32,
    /// 이보다 커지면 마르기 시작한다.
    hold: f32,
    /// 자라는 빠르기의 몫 — 방울마다 달라야 줄지어 자라지 않는다. 음수면 마르는 중.
    gain: f32,
}

#[derive(Default)]
struct Wet {
    beads: Vec<Bead>,
    /// 물막이 젖은 정도, 0..1.
    damp: f32,
    acc: f32,
    unseen: f32,
}

/// 그릴 때 선을 나누는 길이(논리 px).
const STEP: f32 = 1.5;

/// 그릴 물 한 토막 — 선 위의 두 점과 그 두 점의 두께.
pub(crate) struct Shown {
    pub ends: [[f32; 2]; 2],
    pub thick: [f32; 2],
    /// 두 점에서 두께가 선을 따라 변하는 정도(두께에 대한 비, 1/px) — 토막마다 하나로 두면 겉면이 각져 보인다.
    pub steep: [f32; 2],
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

/// 맺히기 시작하는 크기와, 이보다 작아지면 마른 것이다.
const SEED: f32 = 0.7;
const GONE: f32 = 0.45;

fn volume(r: f32) -> f32 { r * r * r }

impl Rim {
    pub(crate) fn clear(&mut self) { self.lines.clear(); }

    /// `amount` 는 0(비가 그쳤다)~1(폭우).
    pub(crate) fn step(&mut self, dt: f32, lines: &[(u64, u8, Ledge, f32)]) {
        for wet in self.lines.values_mut() {
            wet.unseen += dt;
        }
        for &(key, n, line, amount) in lines {
            let wet = self.lines.entry((key, n)).or_default();
            wet.unseen = 0.0;
            wet.step(&mut self.rng, line.len(), amount, dt);
        }
        self.lines.retain(|_, wet| wet.unseen < 2.0);
    }

    pub(crate) fn shown(&self, lines: &[(u64, u8, Ledge, f32)]) -> Vec<Shown> {
        let mut out = Vec::new();
        for &(key, n, line, _) in lines {
            let Some(wet) = self.lines.get(&(key, n)) else { continue };
            let count = (line.len() / STEP) as usize;
            let swell = wet.profile(line.len(), count);
            let steep = |i: usize| (swell[(i + 1).min(count)] - swell[i.saturating_sub(1)]) / (2.0 * STEP * swell[i].max(0.3));
            for i in (0..count).filter(|i| swell[*i] + swell[i + 1] > 0.5) {
                out.push(Shown {
                    ends: [i, i + 1].map(|i| [line.x0 + i as f32 * STEP, line.y]),
                    thick: [swell[i], swell[i + 1]], steep: [steep(i), steep(i + 1)], key,
                });
            }
        }
        out
    }
}

/// 얹힌 물의 옆모습 — 가운데에서 `t`(반지름 단위) 떨어진 곳의 두께 몫, 0..1. 양옆으로 퍼진 납작한 언덕이다.
fn mound(t: f32) -> f32 { (1.0 - (t / 1.9).powi(2)).max(0.0).powf(0.8) }

impl Wet {
    /// 선을 따라 [`STEP`] 마다 물의 두께.
    fn profile(&self, len: f32, count: usize) -> Vec<f32> {
        // 세제곱을 더해 세제곱근을 내면 겹친 방울이 두꺼운 쪽을 따르면서 목이 매끈하게 이어진다.
        let mut cubes: Vec<f32> = (0..=count).map(|i| {
            // 물막도 고르지 않다.
            let uneven = 0.75 + 0.25 * (i as f32 * 0.21).sin() * (i as f32 * 0.083 + 1.7).sin();
            volume(0.95 * self.damp * uneven)
        }).collect();
        for b in &self.beads {
            let reach = b.r * 1.9;
            let (first, last) = (((b.s - reach) / STEP).max(0.0) as usize, (((b.s + reach) / STEP) as usize + 1).min(count));
            for (i, c) in cubes.iter_mut().enumerate().take(last + 1).skip(first) {
                *c += volume(b.r * 1.05 * mound((i as f32 * STEP - b.s) / b.r));
            }
        }
        // 고인 물이 선 끝에서 잘려 보이지 않게.
        let taper = |s: f32| (s.min(len - s) / 7.0).clamp(0.0, 1.0);
        cubes.into_iter().enumerate().map(|(i, c)| c.cbrt() * taper(i as f32 * STEP)).collect()
    }

    fn step(&mut self, rng: &mut Rng, len: f32, amount: f32, dt: f32) {
        if amount > 0.0 && len > 8.0 {
            self.acc += len * (0.005 + 0.012 * amount) * dt;
            while self.acc >= 1.0 {
                self.acc -= 1.0;
                if (self.beads.len() as f32) < len / 9.0 {
                    self.beads.push(Bead { s: rng.range(0.0, len), r: SEED, hold: rng.range(2.2, 3.4), gain: rng.range(0.4, 1.7) });
                }
            }
        }
        let soak = if amount > 0.0 { 0.10 + 0.25 * amount } else { 0.0 };
        self.damp += (soak - self.damp) * (1.0 - (-dt * 0.7).exp());
        for b in &mut self.beads {
            if amount <= 0.0 || b.gain < 0.0 {
                b.r -= 1.4 * dt;
            } else {
                b.r += b.gain * (0.18 + 0.42 * amount) * dt;
                if b.r > b.hold { b.gain = -1.0; }
            }
        }
        self.beads.sort_by(|a, b| a.s.total_cmp(&b.s));
        self.beads.dedup_by(|b, a| {
            let touching = a.r > GONE && b.r > GONE && b.s - a.s < (a.r + b.r) * 0.8;
            if touching {
                let (va, vb) = (volume(a.r), volume(b.r));
                (a.s, a.r) = ((a.s * va + b.s * vb) / (va + vb), (va + vb).cbrt());
            }
            touching
        });
        self.beads.retain(|b| b.r > GONE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEDGE: Ledge = Ledge { x0: 100.0, x1: 700.0, y: 50.0 };

    fn bead(s: f32, r: f32) -> Bead { Bead { s, r, hold: 3.0, gain: 0.0 } }
    fn wet(beads: Vec<Bead>) -> Wet { Wet { beads, ..Default::default() } }

    #[test]
    fn touching_beads_become_one_with_all_their_water() {
        let mut w = wet(vec![bead(300.0, 1.0), bead(101.0, 1.0), bead(100.0, 1.5)]);
        w.step(&mut Rng(7), 600.0, 0.001, 0.0);
        assert_eq!(w.beads.len(), 2);
        assert!((volume(w.beads[0].r) - (volume(1.5) + volume(1.0))).abs() < 1e-3);
    }

    #[test]
    fn puddles_join_their_neighbours_and_thin_out_at_the_ends() {
        let thickness = |gap: f32| {
            let w = wet(vec![bead(300.0, 3.0), bead(300.0 + gap, 3.0)]);
            w.profile(600.0, 400)[((300.0 + gap / 2.0) / STEP) as usize]
        };
        assert!(thickness(7.0) > 0.6, "가까운 방울은 목이 이어진다");
        assert!(thickness(40.0) < 0.05, "먼 방울은 떨어져 있다");
        let end = wet(vec![bead(1.0, 3.0)]).profile(300.0, 200);
        assert!(end[0] == 0.0 && end[4] > 0.5, "고인 물은 선 끝에서 얇아진다");
    }

    #[test]
    fn water_stays_on_the_line_and_dries_up_after_the_rain() {
        let mut rim = Rim::default();
        let raining = [(1, 0, LEDGE, 1.0)];
        for _ in 0..900 { rim.step(1.0 / 30.0, &raining); }
        let shown = rim.shown(&raining);
        assert!(shown.len() > 100 && shown.len() <= 400, "{}", shown.len());
        for piece in &shown {
            assert!(piece.ends.iter().all(|[x, y]| (100.0..=700.0).contains(x) && *y == 50.0), "선을 벗어났다: {:?}", piece.ends);
            assert!(piece.thick.iter().all(|w| *w < 6.0), "글자에 닿을 만큼 부풀었다");
        }
        let dry = [(1, 0, LEDGE, 0.0)];
        for _ in 0..450 { rim.step(1.0 / 30.0, &dry); }
        assert!(rim.shown(&dry).is_empty());
    }
}
