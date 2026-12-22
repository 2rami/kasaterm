//! 부드러운 스크롤 — 스크롤백은 줄 단위로 옮겨지지만 화면은 새 자리로 미끄러져 간다.
//!
//! 휠이 몇 줄을 굴렸다는 귀띔만 믿지 않고, 새 화면이 옛 화면을 그만큼 민 것과 같은지 글자로 확인한 뒤에만 미끄러진다.
//! 굴리는 사이 출력이 끼어들면 확인이 어긋나 바로 옮긴다 — 엉뚱한 글이 흐르는 것보다 낫다.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Instant;

use crate::GridCell;

type Rows = Arc<Vec<Vec<GridCell>>>;

/// 남은 거리가 1/e 로 주는 시간(초). 트랙패드가 줄을 넘길 때마다 이어 붙어 끊김 없이 흐르는 길이다.
const EASE: f32 = 0.032;
/// 이보다 가까우면 다 온 것이다(줄).
const CLOSE: f32 = 0.02;
/// 한 번에 미끄러질 가장 먼 거리. 훌쩍 건너뛸 때까지 다 훑으면 굼뜨다.
const FARTHEST: f32 = 12.0;

struct Glide {
    /// 지나온 줄들 — 열쇠는 첫 화면의 맨 윗줄을 0 으로 센 줄 번호.
    film: BTreeMap<i64, Vec<GridCell>>,
    top: i64,
    at: f32,
    stepped: Instant,
}

#[derive(Default)]
struct Pane {
    /// 휠이 굴렸다는 줄 수(위로 +). 화면이 따라올 때까지 남는다.
    hint: i32,
    seen: Option<Rows>,
    glide: Option<Glide>,
}

#[derive(Default)]
pub(crate) struct Glides(HashMap<String, Pane>);

/// 새 화면이 옛 화면을 `lines` 줄 민 것인가(위로 굴리면 옛 글이 아래로 내려간다).
fn shifted(old: &[Vec<GridCell>], new: &[Vec<GridCell>], lines: i32) -> bool {
    let k = lines.unsigned_abs() as usize;
    if old.len() != new.len() || k == 0 || k >= new.len() {
        return false;
    }
    if lines > 0 { new[k..] == old[..old.len() - k] } else { new[..new.len() - k] == old[k..] }
}

impl Glides {
    pub(crate) fn note(&mut self, pane: &str, lines: i32) {
        self.0.entry(pane.to_string()).or_default().hint += lines;
    }

    pub(crate) fn moving(&self) -> bool {
        self.0.values().any(|pane| pane.glide.is_some())
    }

    pub(crate) fn forget(&mut self, pane: &str) {
        self.0.remove(pane);
    }

    /// 화면에 없는 칸의 것은 버린다.
    pub(crate) fn keep(&mut self, shown: impl Fn(&str) -> bool) {
        self.0.retain(|pane, _| shown(pane));
    }

    /// 이 장에 그릴 줄과, 그 줄들을 위로 당길 몫(0..1 줄). 멎어 있으면 `None`.
    pub(crate) fn frame(&mut self, pane: &str, rows: &Rows, now: Instant) -> Option<(Rows, f32)> {
        let pane = self.0.entry(pane.to_string()).or_default();
        let old = pane.seen.replace(rows.clone());
        if let Some(old) = old.filter(|old| !Arc::ptr_eq(old, rows) && old != rows) {
            let step = (1..=pane.hint.abs()).rev().map(|k| k * pane.hint.signum()).find(|k| shifted(&old, rows, *k));
            match step {
                Some(step) => {
                    pane.hint -= step;
                    let glide = pane.glide.get_or_insert_with(|| Glide {
                        film: old.iter().cloned().enumerate().map(|(i, row)| (i as i64, row)).collect(),
                        top: 0, at: 0.0, stepped: now,
                    });
                    glide.top -= i64::from(step);
                    glide.film.extend(rows.iter().cloned().enumerate().map(|(i, row)| (glide.top + i as i64, row)));
                    glide.at = glide.at.clamp(glide.top as f32 - FARTHEST, glide.top as f32 + FARTHEST);
                }
                None => (pane.hint, pane.glide) = (0, None),
            }
        }
        let glide = pane.glide.as_mut()?;
        let left = glide.at - glide.top as f32;
        let left = left * (-now.saturating_duration_since(glide.stepped).as_secs_f32() / EASE).exp();
        (glide.at, glide.stepped) = (glide.top as f32 + left, now);
        if left.abs() < CLOSE {
            pane.glide = None;
            return None;
        }
        let first = glide.at.floor();
        let from = first as i64;
        let keep = from.min(glide.top) - FARTHEST as i64..from.max(glide.top) + rows.len() as i64 + FARTHEST as i64;
        glide.film.retain(|line, _| keep.contains(line));
        let shown = (from..=from + rows.len() as i64).map(|line| glide.film.get(&line).cloned().unwrap_or_default()).collect();
        Some((Arc::new(shown), glide.at - first))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn view(top: i32) -> Rows {
        Arc::new((0..5).map(|r| {
            let mut cell = GridCell::blank();
            cell.ch = char::from_u32((top + r) as u32 + 0x100).unwrap();
            vec![cell]
        }).collect())
    }
    fn first(rows: &Rows) -> i32 { rows[0][0].ch as i32 - 0x100 }

    #[test]
    fn a_wheel_step_slides_from_the_old_view_to_the_new_one() {
        let (mut glides, start) = (Glides::default(), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        assert!(glides.frame("p", &view(20), start).is_none());
        glides.note("p", 3);
        assert!(glides.frame("p", &view(20), at(5)).is_none(), "화면이 아직 안 바뀌었으면 기다린다");
        let (rows, pull) = glides.frame("p", &view(17), at(10)).unwrap();
        assert_eq!((first(&rows), pull), (20, 0.0), "첫 장은 옛 자리에 서 있다");
        assert_eq!(rows.len(), 6);
        let (rows, _) = glides.frame("p", &view(17), at(40)).unwrap();
        assert_eq!(first(&rows), 18);
        assert!(glides.frame("p", &view(17), at(400)).is_none() && !glides.moving());
    }

    #[test]
    fn output_in_the_middle_of_a_scroll_jumps_instead_of_sliding() {
        let (mut glides, now) = (Glides::default(), Instant::now());
        glides.frame("p", &view(20), now);
        glides.note("p", 2);
        assert!(glides.frame("p", &view(50), now).is_none(), "민 것이 아니면 바로 옮긴다");
        assert!(glides.frame("p", &view(48), now).is_none(), "낡은 귀띔으로 나중에 미끄러지지 않는다");
    }
}
