//! 일하는 codex 칸의 로고 빛줄기 — Codex CLI 가 일하는 동안 「Working」 글자 위로 지나가게 하는 shimmer 를 로고에 옮긴다.
//!
//! Codex 의 규칙(`codex-rs/tui/src/shimmer.rs`): 글자 양옆에 10칸씩 여백을 두고 2초에 한 번 왼쪽에서 오른쪽으로 쓸며,
//! 띠 위치는 한 칸씩 끊어 넘긴다. 띠는 반폭 5칸의 코사인이고 띠 한가운데 글자는 제 색에서 강조색 쪽으로 90% 옮겨 간다.
//! 로고를 「Working」 일곱 글자 폭으로 보고 같은 값을 쓴다. 강조색은 흰색이다 — codex 는 터미널 글자·바탕색을 읽으면 그
//! 둘을 섞지만 카사텀 칸에서는 못 읽고 대체 색(회색 글자 → 흰색)으로 그린다. 칸에서 실제로 지나가는 것이 밝은 줄기라
//! (2026-12-14 실측: 글자 118 → 띠 191) 로고도 같은 쪽으로 밝힌다.
//!
//! 띠 자리마다 로고 모양에 알파만 띠 세기인 덧칠 한 장(`codex-shine-N`)을 만들어 정지 로고 위에 흰색으로 얹는다. 덧칠
//! 알파가 곧 codex 가 섞는 비율이라 결과 색이 codex 와 같고, 장은 크기마다 한 번만 래스터된다. 칸이 몇 개든 같은 시계를
//! 보므로 다시 그리는 횟수는 띠가 한 칸 옮길 때(74ms) 한 번이고, 띠가 로고 밖에 있는 동안은 그리지 않는다.

use std::sync::LazyLock;

const SOURCE: &str = include_str!("../assets/icons/codex.svg");

const WORD_CHARS: u64 = 7;
const PADDING: u64 = 10;
const STEPS: u64 = WORD_CHARS + PADDING * 2;
const SWEEP_US: u64 = 2_000_000;
const BAND_HALF: f32 = 5.0;
const MAX_MIX: f32 = 0.9;
/// 덧칠 색. 위 모듈 설명의 강조색.
pub(crate) const LIGHT: [u8; 4] = [255, 255, 255, 255];

/// 띠가 로고에 걸리는 걸음. 걸음 `s` 의 띠 가운데는 글자 `s - PADDING` 자리이고, 글자 `i` 는 로고 폭의 `[i, i+1)/7`
/// 을 차지한다 — 띠 가운데가 첫 글자 다섯 칸 앞(걸음 5)부터 마지막 글자 다섯 칸 뒤 직전(걸음 21)까지 로고에 닿는다.
const FIRST_LIT: u64 = 5;
const LIT: usize = 17;

static FRAMES: LazyLock<Vec<String>> = LazyLock::new(|| (0..LIT).map(|i| frame(FIRST_LIT + i as u64)).collect());

static NAMES: LazyLock<Vec<String>> = LazyLock::new(|| (0..LIT).map(|i| format!("codex-shine-{i}")).collect());

/// 지금 시계(`ANIM_EPOCH` 기준 µs)에 얹을 덧칠 이름(띠가 로고 밖이면 없음)과 그림이 다음에 바뀌기까지 남은 ms.
pub(crate) fn frame_at(clock_us: u64) -> (Option<&'static str>, f32) {
    let step = clock_us * STEPS / SWEEP_US;
    let at = step % STEPS;
    let lit = (FIRST_LIT..FIRST_LIT + LIT as u64).contains(&at);
    // 띠가 로고 밖이면 다음 쓸기의 첫 걸음까지 깨울 것이 없다.
    let next = if lit { step + 1 } else { step - at + if at < FIRST_LIT { FIRST_LIT } else { STEPS + FIRST_LIT } };
    let left_us = (next * SWEEP_US).div_ceil(STEPS) - clock_us;
    let name = lit.then(|| NAMES[(at - FIRST_LIT) as usize].as_str());
    (name, left_us as f32 / 1000.0)
}

/// `queue_icon` 이 이름으로 묻는 덧칠의 SVG.
pub(crate) fn frame_svg(name: &str) -> Option<&'static str> {
    let i: usize = name.strip_prefix("codex-shine-")?.parse().ok()?;
    FRAMES.get(i).map(String::as_str)
}

/// 띠 가운데에서 `dist` 칸 떨어진 글자의 세기(0~1).
fn band(dist: f32) -> f32 {
    if dist.abs() > BAND_HALF {
        return 0.0;
    }
    0.5 * (1.0 + (std::f32::consts::PI * dist / BAND_HALF).cos())
}

/// 로고 모양 그대로 칠을 가로 그라데이션으로 바꾼 한 장. 그라데이션은 패스의 가로 폭에 맞춰지고(기본
/// objectBoundingBox) 한 글자를 네 칸으로 나눠 띠를 부드럽게 잇는다 — codex 는 글자 단위로 끊지만 16px 로고에선
/// 일곱 줄무늬가 띠가 아니라 계단으로 읽힌다.
fn frame(step: u64) -> String {
    let center = step as f32 - PADDING as f32;
    let cells = WORD_CHARS as usize * 4;
    let stops: String = (0..=cells)
        .map(|k| {
            let x = k as f32 / 4.0;
            let alpha = MAX_MIX * band(x - 0.5 - center);
            format!(r#"<stop offset="{:.4}" stop-color="white" stop-opacity="{alpha:.3}"/>"#, k as f32 / cells as f32)
        })
        .collect();
    let gradient = format!(r#"<linearGradient id="codex-shine" x1="0" y1="0" x2="1" y2="0">{stops}</linearGradient>"#);
    SOURCE
        .replace(r#"fill="currentColor""#, r#"fill="url(#codex-shine)""#)
        .replacen("<defs>", &format!("<defs>{gradient}"), 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(step: u64) -> u64 {
        (step * SWEEP_US).div_ceil(STEPS)
    }

    #[test]
    fn sweeps_once_every_two_seconds_in_one_char_steps() {
        assert_eq!(frame_at(at(FIRST_LIT)).0, Some("codex-shine-0"));
        assert_eq!(frame_at(at(FIRST_LIT + 1)).0, Some("codex-shine-1"));
        assert_eq!(frame_at(at(FIRST_LIT + LIT as u64 - 1)).0, Some("codex-shine-16"));
        assert_eq!(frame_at(SWEEP_US + at(FIRST_LIT)).0, Some("codex-shine-0"));
        let (_, left) = frame_at(at(FIRST_LIT));
        assert!((73.0..=74.1).contains(&left), "{left}");
    }

    /// 띠가 로고 밖인 동안은 덧칠이 없고, 다음 쓸기 첫 걸음까지 한 번에 잔다.
    #[test]
    fn sleeps_while_the_band_is_off_the_logo() {
        assert_eq!(frame_at(0).0, None);
        let (_, left) = frame_at(0);
        assert!((left - at(FIRST_LIT) as f32 / 1000.0).abs() < 0.01, "{left}");
        let after = at(FIRST_LIT + LIT as u64);
        assert_eq!(frame_at(after).0, None);
        let (_, left) = frame_at(after);
        assert!(((after + left as u64 * 1000) as f32 - (SWEEP_US + at(FIRST_LIT)) as f32).abs() < 1000.0, "{left}");
    }

    #[test]
    fn band_matches_codex_cosine() {
        assert_eq!(band(0.0), 1.0);
        assert!((band(2.5) - 0.5).abs() < 1e-6);
        assert!(band(5.0).abs() < 1e-6);
        assert_eq!(band(5.1), 0.0);
    }

    /// 덧칠은 띠 자리만 칠한다 — 띠가 왼쪽 끝에 있을 때 오른쪽 반은 비어 있다.
    #[test]
    fn overlay_lights_only_the_band() {
        let px = 64;
        let first = crate::gpu::GpuRenderer::rasterize_icon(frame_svg("codex-shine-3").unwrap(), px).unwrap();
        let alpha_in = |x0: usize, x1: usize| -> u32 {
            (0..px as usize).flat_map(|y| (x0..x1).map(move |x| (y, x))).map(|(y, x)| first[(y * px as usize + x) * 4 + 3] as u32).sum()
        };
        assert!(alpha_in(0, 32) > 0);
        assert_eq!(alpha_in(40, 64), 0);
        for i in 0..LIT {
            assert!(frame_svg(&format!("codex-shine-{i}")).is_some());
        }
        assert!(frame_svg(&format!("codex-shine-{LIT}")).is_none());
    }
}
