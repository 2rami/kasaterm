//! 일하는 claude 칸의 로고 움직임 — claude.ai·Claude 앱이 답을 쓰는 동안 보여 주는 스파크.
//!
//! 공식 그림은 손으로 그린 여덟 장(장마다 90ms)이고, 장마다 이웃한 빛살 서너 개가 몸통 쪽으로 움츠러든다. 움츠러든
//! 자리는 한 바퀴를 여덟 걸음에 시계 방향으로 돈다 — 앞쪽 가장자리는 가파르고(바로 앞 빛살은 제 길이보다 조금 더
//! 뻗는다) 뒤쪽은 세 빛살에 걸쳐 천천히 돌아온다. 그 그림을 옮겨 오지 않고 `claude.svg` 한 장의 빛살을
//! 그 박자·깊이대로 코드에서 줄였다 늘인다. 값은 공식 장을 400px 로 그려 빛살마다 몸통 중심에서 끝까지 잰 것이다.
//!
//! 여덟 장은 아이콘 이름(`claude-spark-N`)으로 등록돼 크기마다 한 번만 래스터된다. 그리는 쪽은 정지 로고와 같은
//! 아이콘 한 장을 놓을 뿐이고 다음 장 시각을 크롬 시계에 적는다 — 칸이 몇 개든 같은 시계라 다시 그리는 횟수는 90ms 에
//! 한 번이다.

use std::sync::LazyLock;

const SOURCE: &str = include_str!("../assets/icons/claude.svg");

/// 공식 장 하나의 길이.
const FRAME_US: u64 = 90_000;

/// 장마다 가장 깊이 움츠러든 방향(도, 화면 좌표 — 오른쪽 0, 아래 90). 고르게 45도씩이 아니다 — 손으로 그린 장이라
/// 걸음이 33~67도로 들쭉날쭉하고, 그 고르지 않음이 「살아 있다」로 읽힌다. 장마다 공식 장과 빛살 길이 차가 가장
/// 작은 방향을 골랐다(평균 3.6%). 여섯째 장만 가장 맞는 340도 대신 320도다 — 공식 장은 그 장에서 움츠러든 폭이
/// 넓게 퍼져 있어 340도로 잡으면 앞뒤 걸음이 87도·13도로 갈려 튄다.
const DIP_DEG: [f32; 8] = [71.0, 122.0, 178.0, 216.0, 253.0, 320.0, 353.0, 35.0];

const NAMES: [&str; 8] = [
    "claude-spark-0",
    "claude-spark-1",
    "claude-spark-2",
    "claude-spark-3",
    "claude-spark-4",
    "claude-spark-5",
    "claude-spark-6",
    "claude-spark-7",
];

/// 몸통에 들어가는 가장 큰 원(viewBox 94 기준). 빛살은 이 원 밖만 줄인다 — 몸통까지 줄이면 별이 통째로 작아져
/// 움츠러듦이 아니라 맥박으로 읽힌다.
const CENTER: (f32, f32) = (50.1, 47.9);
const CORE: f32 = 12.3;
/// 이보다 먼 꼭짓점이 이어지는 동안은 한 빛살이다.
const RAY_FROM: f32 = 22.0;

/// 가장 깊은 자리에서 몸통 밖 길이를 이만큼 줄인다 — 빛살 전체 길이로는 60%.
const DEPTH: f32 = 0.557;
const LEAD_DEG: f32 = 15.0;
const TRAIL_DEG: f32 = 95.0;
/// 움츠러든 자리 바로 앞 빛살은 제 길이보다 조금 더 뻗는다(공식 장 +4~8%).
const SWELL: f32 = 0.07;
const SWELL_AT_DEG: f32 = 38.0;
const SWELL_WIDTH_DEG: f32 = 20.0;

static FRAMES: LazyLock<Vec<String>> = LazyLock::new(build_frames);

/// 지금 시계(`ANIM_EPOCH` 기준 µs)의 장 이름과 다음 장까지 남은 ms.
pub(crate) fn frame_at(clock_us: u64) -> (&'static str, f32) {
    let step = clock_us / FRAME_US;
    let left_us = FRAME_US - clock_us % FRAME_US;
    (NAMES[(step % NAMES.len() as u64) as usize], left_us as f32 / 1000.0)
}

/// `queue_icon` 이 이름으로 묻는 장의 SVG.
pub(crate) fn frame_svg(name: &str) -> Option<&'static str> {
    let i = NAMES.iter().position(|n| *n == name)?;
    FRAMES.get(i).map(String::as_str)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Seg {
    Move([f32; 2]),
    Line([f32; 2]),
    Cubic([f32; 2], [f32; 2], [f32; 2]),
    Close,
}

impl Seg {
    fn end(self) -> Option<[f32; 2]> {
        match self {
            Self::Move(p) | Self::Line(p) | Self::Cubic(_, _, p) => Some(p),
            Self::Close => None,
        }
    }
}

fn source_path() -> &'static str {
    let start = SOURCE.find(" d=\"").expect("claude.svg has a path") + 4;
    let len = SOURCE[start..].find('"').expect("path closes");
    &SOURCE[start..start + len]
}

/// 절대 좌표 M·L·H·V·C·Z 만 읽는다 — `claude.svg` 가 쓰는 것이 그뿐이고, 모르는 명령이면 버그라 터뜨린다.
fn parse(d: &str) -> Vec<Seg> {
    let mut toks: Vec<Result<char, f32>> = Vec::new();
    let mut num = String::new();
    let flush = |num: &mut String, toks: &mut Vec<Result<char, f32>>| {
        if !num.is_empty() {
            toks.push(Err(num.parse().expect("path number")));
            num.clear();
        }
    };
    for c in d.chars() {
        match c {
            '0'..='9' => num.push(c),
            '.' if num.contains('.') => {
                flush(&mut num, &mut toks);
                num.push(c);
            }
            '.' => num.push(c),
            '-' => {
                flush(&mut num, &mut toks);
                num.push(c);
            }
            c if c.is_ascii_alphabetic() => {
                flush(&mut num, &mut toks);
                toks.push(Ok(c));
            }
            _ => flush(&mut num, &mut toks),
        }
    }
    flush(&mut num, &mut toks);

    let mut segs = Vec::new();
    let mut cur = [0.0f32; 2];
    let mut cmd = 'M';
    let mut it = toks.into_iter().peekable();
    let next = |it: &mut std::iter::Peekable<std::vec::IntoIter<Result<char, f32>>>| match it.next() {
        Some(Err(v)) => v,
        other => panic!("path wants a number, got {other:?}"),
    };
    while let Some(tok) = it.peek().copied() {
        if let Ok(c) = tok {
            cmd = c;
            it.next();
        }
        let seg = match cmd {
            'M' => {
                cmd = 'L';
                Seg::Move([next(&mut it), next(&mut it)])
            }
            'L' => Seg::Line([next(&mut it), next(&mut it)]),
            'H' => Seg::Line([next(&mut it), cur[1]]),
            'V' => Seg::Line([cur[0], next(&mut it)]),
            'C' => Seg::Cubic(
                [next(&mut it), next(&mut it)],
                [next(&mut it), next(&mut it)],
                [next(&mut it), next(&mut it)],
            ),
            'Z' => {
                // Z 뒤에 숫자가 오면 같은 명령이 되풀이돼 끝나지 않는다 — 다음 명령이 없으면 아래에서 터진다.
                cmd = '\0';
                Seg::Close
            }
            other => panic!("claude.svg uses path command {other:?}"),
        };
        if let Some(p) = seg.end() {
            cur = p;
        }
        segs.push(seg);
    }
    segs
}

fn polar(p: [f32; 2]) -> (f32, f32) {
    let (x, y) = (p[0] - CENTER.0, p[1] - CENTER.1);
    (x.hypot(y), y.atan2(x).to_degrees())
}

fn wrap(deg: f32) -> f32 {
    (deg + 180.0).rem_euclid(360.0) - 180.0
}

/// 빛살마다 몸통 밖 길이에 곱할 값. `delta` 는 움츠러든 자리에서 그 빛살까지(양수 = 도는 방향 앞쪽).
fn reach(delta: f32) -> f32 {
    let width = if delta >= 0.0 { LEAD_DEG } else { TRAIL_DEG };
    let dip = (-(delta / width).powi(2)).exp();
    let swell = (-((delta - SWELL_AT_DEG) / SWELL_WIDTH_DEG).powi(2)).exp();
    1.0 - DEPTH * dip + SWELL * swell
}

/// 꼭짓점마다 그것이 속한 빛살의 끝 방향. 몸통 밖으로 이어진 꼭짓점 묶음이 한 빛살이고 그중 가장 먼 것이 끝이다.
/// 빛살 사이 골짜기 꼭짓점은 가장 가까운 끝을 따른다 — 이웃 빛살이 15도까지 붙어 있어 각도만으로 고르면 빛살
/// 밑동의 옆 꼭짓점이 이웃 빛살로 넘어가 꺾인다.
fn ray_of_vertices(ends: &[[f32; 2]]) -> Vec<f32> {
    let pol: Vec<(f32, f32)> = ends.iter().map(|p| polar(*p)).collect();
    let n = pol.len();
    let start = pol.iter().position(|(r, _)| *r < RAY_FROM).expect("claude.svg has a core");
    let mut ray = vec![f32::NAN; n];
    let mut run: Vec<usize> = Vec::new();
    let mut tips = Vec::new();
    let mut close = |run: &mut Vec<usize>, ray: &mut Vec<f32>| {
        if let Some(&far) = run.iter().max_by(|a, b| pol[**a].0.total_cmp(&pol[**b].0)) {
            for &i in run.iter() {
                ray[i] = pol[far].1;
            }
            tips.push(pol[far].1);
        }
        run.clear();
    };
    for k in 0..n {
        let i = (start + k) % n;
        if pol[i].0 >= RAY_FROM {
            run.push(i);
        } else {
            close(&mut run, &mut ray);
        }
    }
    close(&mut run, &mut ray);
    for i in 0..n {
        if ray[i].is_nan() {
            let a = pol[i].1;
            ray[i] = tips.iter().copied().min_by(|x, y| wrap(a - x).abs().total_cmp(&wrap(a - y).abs())).unwrap_or(a);
        }
    }
    ray
}

/// 빛살 축을 따라서만 줄인다 — 옆 두께는 그대로 둬야 움츠러든 빛살이 공식 장처럼 뭉툭한 토막으로 남는다.
fn pull(p: [f32; 2], tip_deg: f32, scale: f32) -> [f32; 2] {
    let (ux, uy) = (tip_deg.to_radians().cos(), tip_deg.to_radians().sin());
    let (x, y) = (p[0] - CENTER.0, p[1] - CENTER.1);
    let along = x * ux + y * uy;
    let (sx, sy) = (x - along * ux, y - along * uy);
    let along = if along > CORE { CORE + (along - CORE) * scale } else { along };
    [CENTER.0 + along * ux + sx, CENTER.1 + along * uy + sy]
}

fn build_frames() -> Vec<String> {
    let path = source_path();
    let segs = parse(path);
    let ends: Vec<[f32; 2]> = segs.iter().filter_map(|s| s.end()).collect();
    let rays = ray_of_vertices(&ends);
    DIP_DEG
        .iter()
        .map(|dip| {
            let mut d = String::with_capacity(path.len());
            let mut k = 0;
            for seg in &segs {
                let Some(_) = seg.end() else {
                    d.push('Z');
                    continue;
                };
                let tip = rays[k];
                k += 1;
                let s = reach(wrap(tip - dip));
                let mut put = |cmd: &str, ps: &[[f32; 2]]| {
                    d.push_str(cmd);
                    let pts: Vec<String> = ps.iter().map(|p| pull(*p, tip, s)).map(|q| format!("{:.2} {:.2}", q[0], q[1])).collect();
                    d.push_str(&pts.join(" "));
                };
                match *seg {
                    Seg::Move(p) => put("M", &[p]),
                    Seg::Line(p) => put("L", &[p]),
                    Seg::Cubic(a, b, c) => put("C", &[a, b, c]),
                    Seg::Close => unreachable!(),
                }
            }
            SOURCE.replacen(path, &d, 1)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tip_reach(svg: &str, tip_deg: f32) -> f32 {
        let start = svg.find(" d=\"").unwrap() + 4;
        let len = svg[start..].find('"').unwrap();
        parse(&svg[start..start + len])
            .iter()
            .filter_map(|s| s.end())
            .map(polar)
            .filter(|(_, a)| wrap(a - tip_deg).abs() < 4.0)
            .map(|(r, _)| r)
            .fold(0.0, f32::max)
    }

    #[test]
    fn source_path_keeps_every_segment() {
        let segs = parse(source_path());
        assert!(matches!(segs.first(), Some(Seg::Move(_))));
        assert!(matches!(segs.last(), Some(Seg::Close)));
        let frame = frame_svg("claude-spark-0").unwrap();
        let start = frame.find(" d=\"").unwrap() + 4;
        let len = frame[start..].find('"').unwrap();
        assert_eq!(parse(&frame[start..start + len]).len(), segs.len());
    }

    #[test]
    fn finds_the_twelve_rays() {
        let ends: Vec<[f32; 2]> = parse(source_path()).iter().filter_map(|s| s.end()).collect();
        let mut tips: Vec<i32> = ray_of_vertices(&ends).iter().map(|a| a.round() as i32).collect();
        tips.sort();
        tips.dedup();
        assert_eq!(tips.len(), 12, "{tips:?}");
    }

    /// 움츠러든 자리의 빛살은 공식 장처럼 60% 남짓으로 줄고, 반대쪽 빛살은 제 길이다.
    #[test]
    fn dip_shrinks_only_the_rays_it_passes() {
        let ends: Vec<[f32; 2]> = parse(source_path()).iter().filter_map(|s| s.end()).collect();
        let mut tips = ray_of_vertices(&ends);
        tips.sort_by(f32::total_cmp);
        tips.dedup();
        let source = SOURCE;
        let frame = frame_svg("claude-spark-0").unwrap();
        let near = *tips.iter().min_by(|a, b| wrap(*a - DIP_DEG[0]).abs().total_cmp(&wrap(*b - DIP_DEG[0]).abs())).unwrap();
        let far = *tips.iter().max_by(|a, b| wrap(*a - DIP_DEG[0]).abs().total_cmp(&wrap(*b - DIP_DEG[0]).abs())).unwrap();
        let ratio = |tip| tip_reach(frame, tip) / tip_reach(source, tip);
        assert!((0.55..0.72).contains(&ratio(near)), "near {}", ratio(near));
        assert!((0.98..1.02).contains(&ratio(far)), "far {}", ratio(far));
    }

    #[test]
    fn every_frame_rasterizes() {
        for name in NAMES {
            let svg = frame_svg(name).unwrap();
            assert!(crate::gpu::GpuRenderer::rasterize_icon(svg, 32).is_some_and(|px| px.chunks(4).any(|p| p[3] > 0)), "{name}");
        }
        assert!(frame_svg("claude-spark-8").is_none());
    }

    #[test]
    fn frames_step_every_ninety_ms() {
        assert_eq!(frame_at(0), ("claude-spark-0", 90.0));
        assert_eq!(frame_at(89_000), ("claude-spark-0", 1.0));
        assert_eq!(frame_at(90_000), ("claude-spark-1", 90.0));
        assert_eq!(frame_at(8 * 90_000 + 45_000), ("claude-spark-0", 45.0));
    }
}
