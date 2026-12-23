//! 배치도 칸 상태 그림의 움직임 — 일이 도는 것만 움직인다. 작업은 시계 바늘이 돌고, 백그라운드는 겹친 장이 차례로 밝아지고,
//! 압축은 위아래 꺾쇠가 모인다. 확인은 한 번씩 콩 뛴다. 쉬거나 멈춘 것은 가만히 있는다. 폰 `mark_motion.dart` 와 같은 박자다.
//!
//! 장마다 SVG 한 벌을 만들어 두고 [`crate::gpu::GpuRenderer::queue_icon`] 이 이름으로 찾는다. 그림이 바뀔 때만 깨우므로
//! 도는 칸이 몇 개든 초당 몇 번이다.

use std::sync::LazyLock;

#[derive(Clone, Copy)]
pub(crate) enum Motion {
    Clock,
    Layers,
    Squeeze,
}

impl Motion {
    const ALL: [Self; 3] = [Self::Clock, Self::Layers, Self::Squeeze];

    /// (이름, 장 수, 한 바퀴 초).
    fn shape(self) -> (&'static str, usize, f32) {
        match self {
            Self::Clock => ("mark-clock", 24, 6.0),
            Self::Layers => ("mark-layers", 12, 1.8),
            Self::Squeeze => ("mark-squeeze", 12, 1.4),
        }
    }

    /// 지금 장의 이름. 동작 줄이기면 멈춘 그림이다.
    pub(crate) fn frame(self) -> &'static str {
        let (_, count, period) = self.shape();
        if crate::motion::reduced() {
            return match self {
                Self::Clock => "clock",
                Self::Layers => "layers",
                Self::Squeeze => "chevrons-down-up",
            };
        }
        let step = period / count as f32;
        let at = crate::sprites::anim_phase_secs().rem_euclid(period);
        crate::sprites::chrome_changes_in((step - at % step) * 1000.0);
        let index = ((at / step) as usize).min(count - 1);
        &FRAMES[Self::ALL[..self as usize].iter().map(|m| m.shape().1).sum::<usize>() + index].0
    }

    fn body(self, t: f32) -> String {
        match self {
            Self::Clock => {
                let hand = |turn: f32, len: f32| {
                    let a = turn * std::f32::consts::TAU;
                    format!("M12 12L{:.2} {:.2}", 12.0 + a.sin() * len, 12.0 - a.cos() * len)
                };
                format!(r#"<circle cx="12" cy="12" r="10"/><path d="{}{}"/>"#, hand(t, 6.2), hand(1.0 / 3.0, 4.2))
            }
            Self::Layers => ["M12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83z",
                "M2 12a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 12",
                "M2 17a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 17"]
                .iter().enumerate().map(|(k, d)| {
                    let away = (t * 3.0 - k as f32).rem_euclid(3.0);
                    let near = (1.0 - away.min(3.0 - away)).max(0.0);
                    format!(r#"<path stroke-opacity="{:.2}" d="{d}"/>"#, 0.38 + 0.62 * near)
                }).collect(),
            Self::Squeeze => {
                let shut = (1.0 - (t * std::f32::consts::TAU).cos()) * 0.5;
                let by = 3.2 * shut - 1.6;
                format!(r#"<path transform="translate(0 {:.2})" d="m7 4 5 5 5-5"/><path transform="translate(0 {:.2})" d="m7 20 5-5 5 5"/>"#, by, -by)
            }
        }
    }
}

static FRAMES: LazyLock<Vec<(String, String)>> = LazyLock::new(|| {
    Motion::ALL.iter().flat_map(|m| {
        let (name, count, _) = m.shape();
        (0..count).map(move |i| (format!("{name}-{i}"), format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{}</svg>"#,
            m.body(i as f32 / count as f32))))
    }).collect()
});

/// `queue_icon` 이 이름으로 묻는 장의 SVG.
pub(crate) fn frame_svg(name: &str) -> Option<&'static str> {
    name.starts_with("mark-").then(|| FRAMES.iter().find(|(n, _)| n == name).map(|(_, svg)| svg.as_str())).flatten()
}

/// 확인 그림이 뛰어오른 높이(px). 1.6초에 한 번 두 번 튀고 나머지는 쉰다 — 쉬는 동안은 깨우지 않는다.
pub(crate) fn hop() -> f32 {
    const PERIOD: f32 = 1.6;
    if crate::motion::reduced() {
        return 0.0;
    }
    let at = crate::sprites::anim_phase_secs().rem_euclid(PERIOD);
    let up = hop_at(at);
    crate::sprites::chrome_changes_in(if at < HOPS { crate::sprites::CHROME_BEAT_MS } else { (PERIOD - at) * 1000.0 });
    up
}

const HOPS: f32 = 0.52;

fn hop_at(at: f32) -> f32 {
    match at {
        t if t < 0.3 => 2.4 * (t / 0.3 * std::f32::consts::PI).sin(),
        t if t < HOPS => 1.1 * ((t - 0.3) / (HOPS - 0.3) * std::f32::consts::PI).sin(),
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_frame_is_a_drawable_svg_found_by_its_name() {
        for (name, svg) in FRAMES.iter() {
            assert_eq!(frame_svg(name), Some(svg.as_str()));
            assert!(resvg::usvg::Tree::from_str(svg, &Default::default()).is_ok(), "{name}");
        }
        assert_eq!(frame_svg("clock"), None);
    }

    #[test]
    fn the_hop_leaves_and_lands_on_its_place() {
        assert_eq!(hop_at(0.0), 0.0);
        assert!(hop_at(0.15) > hop_at(0.41) && hop_at(0.41) > 0.5);
        assert!(hop_at(0.3).abs() < 1e-3 && hop_at(1.0) == 0.0);
    }
}
