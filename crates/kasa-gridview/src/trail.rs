//! 커서 효과 — 커서가 자리를 옮길 때 뒤에 남는 그림. 그림은 모두 여기서 도형으로 그린다. 커서 자신은 이미 새 자리에
//! 서 있으므로 효과는 늘 옛 자리에서 새 자리로 따라붙으며 사라진다.

use std::time::{Duration, Instant};

use crate::renderer::GridRenderer;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trail { Off, Afterimage, Comet, Embers, Ripple }

impl Trail {
    fn lasts(self) -> Duration {
        Duration::from_millis(match self {
            Self::Off => 0,
            Self::Afterimage | Self::Comet => 260,
            Self::Embers => 520,
            Self::Ripple => 420,
        })
    }
}

/// 커서 한 칸의 자리(논리 px).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

#[derive(Default)]
pub struct TrailMotion {
    at: Option<Spot>,
    from: (f32, f32),
    start: Option<(Instant, Duration)>,
}

fn ease(t: f32) -> f32 { 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3) }

/// 씨앗마다 늘 같은 0..1 — 불티 하나가 장면마다 다른 데로 튀지 않게.
fn chance(seed: u32) -> f32 {
    let mut n = seed.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995;
    n ^= n >> 15;
    n = n.wrapping_mul(0x85eb_ca6b);
    n ^= n >> 13;
    (n & 0xffff) as f32 / 65535.0
}

fn faded(color: [u8; 4], alpha: f32) -> [u8; 4] {
    [color[0], color[1], color[2], (alpha.clamp(0.0, 1.0) * 255.0) as u8]
}

impl TrailMotion {
    pub fn reset(&mut self) { *self = Self::default(); }

    pub fn animating(&self) -> bool { self.start.is_some() }

    /// 커서가 지금 있는 자리를 알린다. 옮겨 갔으면 남은 꼬리에서 이어 새로 시작한다.
    pub fn follow(&mut self, kind: Trail, spot: Spot, now: Instant) {
        let tail = self.progress(now).map(|t| self.tail(t));
        if let Some(old) = self.at.filter(|old| (old.x, old.y) != (spot.x, spot.y)) {
            self.from = tail.unwrap_or((old.x, old.y));
            self.start = Some((now, kind.lasts()));
        }
        self.at = Some(spot);
        self.settle(now);
    }

    /// 다 지난 효과를 멎게 한다. 커서가 숨은 동안에는 `follow` 가 안 불리므로 이것이 대신 끝낸다 — 안 끝내면 멈춘 화면을
    /// 끝없이 다시 그린다.
    pub fn settle(&mut self, now: Instant) {
        if self.progress(now).is_none() { self.start = None; }
    }

    fn progress(&self, now: Instant) -> Option<f32> {
        let (start, lasts) = self.start?;
        let t = now.saturating_duration_since(start).as_secs_f32() / lasts.as_secs_f32().max(f32::EPSILON);
        (t < 1.0).then_some(t)
    }

    fn tail(&self, t: f32) -> (f32, f32) {
        let to = self.at.map_or(self.from, |s| (s.x, s.y));
        let k = ease(t);
        (self.from.0 + (to.0 - self.from.0) * k, self.from.1 + (to.1 - self.from.1) * k)
    }

    pub fn paint(&self, g: &mut GridRenderer, kind: Trail, color: [u8; 4], now: Instant) {
        let (Some(t), Some(to)) = (self.progress(now), self.at) else { return };
        let tail = self.tail(t);
        let (dx, dy) = (to.x - tail.0, to.y - tail.1);
        let far = dx.hypot(dy);
        let steps = ((far / (to.w * 0.5).max(1.0)) as usize).clamp(1, 36);
        let along = |k: f32| (tail.0 + dx * k, tail.1 + dy * k);
        let mut dot = |x: f32, y: f32, r: f32, color: [u8; 4]| g.round_rect_fill(x - r, y - r, r * 2.0, r * 2.0, r, color);
        match kind {
            Trail::Off => {}
            Trail::Afterimage => for i in 0..steps {
                let k = i as f32 / steps as f32;
                let (x, y) = along(k);
                // 겹쳐 칠할수록 진해지니 한 장은 옅게 둔다.
                g.round_rect_fill(x, y, to.w, to.h, 2.0, faded(color, (0.05 + 0.17 * k) * (1.0 - t)));
            },
            Trail::Comet => {
                let steps = steps * 2;
                for i in 0..=steps {
                    let k = i as f32 / steps as f32;
                    let (x, y) = along(k);
                    dot(x + to.w / 2.0, y + to.h / 2.0, 0.8 + to.h * 0.28 * k * k, faded(color, (0.08 + 0.34 * k) * (1.0 - t * 0.6)));
                }
                for ring in 1..=3 {
                    dot(to.x + to.w / 2.0, to.y + to.h / 2.0, to.h * (0.3 + 0.18 * ring as f32), faded(color, 0.12 * (1.0 - t)));
                }
            }
            Trail::Embers => {
                let travel = (to.x - self.from.0).hypot(to.y - self.from.1);
                let count = 8 + ((travel / to.w.max(1.0) * 1.5) as u32).min(34);
                for i in 0..count {
                    let (place, rise, side, late) = (chance(i * 4 + 1), chance(i * 4 + 2), chance(i * 4 + 3), chance(i * 4 + 4) * 0.35);
                    let life = (t - late) / (1.0 - late);
                    if life <= 0.0 { continue; }
                    let x = self.from.0 + (to.x - self.from.0) * place + to.w * (0.5 + (side - 0.5) * 2.2 * life);
                    let y = self.from.1 + (to.y - self.from.1) * place + to.h * (0.75 - (0.5 + rise) * ease(life));
                    let warm = [255, (214.0 - 118.0 * life) as u8, (122.0 - 80.0 * life) as u8, 255];
                    let r = (1.4 + rise * 1.8) * (1.0 - life * 0.6);
                    dot(x, y, r * 2.6, faded(warm, 0.22 * (1.0 - life)));
                    dot(x, y, r, faded(warm, 1.0 - life * life));
                }
            }
            Trail::Ripple => for ring in 0..2 {
                let life = (t - ring as f32 * 0.22) / (1.0 - ring as f32 * 0.22);
                if life <= 0.0 { continue; }
                let r = to.h * (0.45 + 1.45 * ease(life));
                g.round_rect_stroke(to.x + to.w / 2.0 - r, to.y + to.h / 2.0 - r, r * 2.0, r * 2.0, r, 2.0, faded(color, 1.0 - life));
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trail_starts_on_a_move_and_ends_by_itself() {
        let spot = |x: f32| Spot { x, y: 0.0, w: 8.0, h: 18.0 };
        let (mut trail, start) = (TrailMotion::default(), Instant::now());
        trail.follow(Trail::Comet, spot(0.0), start);
        assert!(!trail.animating(), "처음 선 자리는 옮긴 것이 아니다");
        trail.follow(Trail::Comet, spot(80.0), start);
        assert!(trail.animating());
        let half = start + Duration::from_millis(130);
        trail.follow(Trail::Comet, spot(160.0), half);
        assert!(trail.from.0 > 0.0 && trail.from.0 < 80.0, "도는 중에 또 옮기면 남은 꼬리에서 잇는다");
        trail.follow(Trail::Comet, spot(160.0), half + Trail::Comet.lasts());
        assert!(!trail.animating());
        let hidden = half + Duration::from_secs(1);
        trail.follow(Trail::Comet, spot(0.0), hidden);
        trail.settle(hidden + Duration::from_millis(100));
        assert!(trail.animating());
        trail.settle(hidden + Trail::Comet.lasts());
        assert!(!trail.animating(), "옮긴 직후 커서가 숨어도 제시간에 끝난다");
    }
}
