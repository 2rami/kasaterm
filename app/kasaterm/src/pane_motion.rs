//! 칸 나누기·닫기·확대의 움직임. 값과 까닭은 docs/design.md B 「움직임 토큰」.
//!
//! 칸 묶음의 모양이 바뀐 것을 장면과 PTY 크기 맞추기에서 알아챈다 — 나누기·닫기 경로가 여럿이라
//! 그 자리마다 부르지 않는다. 칸은 지난 장면에 그린 자리에서 새 자리로 스프링으로 간다.
//! 새로 보이는 칸은 기준 칸(나눈 칸·확대 칸)의 새 자리를 옛 자리로 옮기는 사상으로 옮겨 기준 칸의 옛 자리
//! 안으로 자른 곳에서 시작한다. 그래서 기준 칸의 끝에서 밀려 들어오고 칸끼리 겹치지 않는다.
//! 확대로 가려지는 칸은 같은 사상을 거꾸로 타고 밖으로 밀려 나간다.
use super::*;
use crate::motion;
use crate::pane_geometry::PaneRect;
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

/// 장면이 멎어(창이 가려짐 등) 끝을 못 본 움직임도 이만큼 지나면 끝난 셈 친다 — 격자가 작은 채 남지 않게.
const STALE: Duration = Duration::from_secs(1);

/// 자리 잡힌 칸 묶음 한 벌. 이것이 바뀌면 움직임을 정한다.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shape {
    pub(crate) room: usize,
    pub(crate) area: PaneRect,
    pub(crate) zoom: Option<String>,
    pub(crate) leaves: Vec<(String, PaneRect)>,
}

#[derive(Debug)]
struct Run {
    begun: Instant,
    start: Option<Instant>,
    response: f32,
    from: HashMap<String, PaneRect>,
    /// 앞뒤에 다 있는 칸의 옛 자리 — 늘어나는 칸의 격자는 끝날 때까지 이 크기를 넘지 않는다.
    grow_from: HashMap<String, PaneRect>,
    /// 확대로 가려지는 칸: 옛 자리 → 밀려 나간 자리.
    leaving: Vec<(String, PaneRect, PaneRect)>,
    capped: Cell<bool>,
}

#[derive(Default)]
pub(crate) struct PaneMotion {
    seen: RefCell<Option<Shape>>,
    drawn: RefCell<HashMap<String, PaneRect>>,
    run: RefCell<Option<Run>>,
}

fn lerp(a: PaneRect, b: PaneRect, s: f32) -> PaneRect {
    let l = |p: f32, q: f32| p + (q - p) * s;
    PaneRect { x: l(a.x, b.x), y: l(a.y, b.y), w: l(a.w, b.w), h: l(a.h, b.h) }
}

/// `r` 을 `src` → `dst` 로 옮기는 축별 사상으로 옮기고 `dst` 안으로 자른다.
fn carry(r: PaneRect, src: PaneRect, dst: PaneRect) -> PaneRect {
    let axis = |p: f32, s0: f32, sw: f32, d0: f32, dw: f32| if sw > 0.0 { d0 + (p - s0) * dw / sw } else { d0 };
    let (l, rr) = (axis(r.x, src.x, src.w, dst.x, dst.w), axis(r.x + r.w, src.x, src.w, dst.x, dst.w));
    let (t, b) = (axis(r.y, src.y, src.h, dst.y, dst.h), axis(r.y + r.h, src.y, src.h, dst.y, dst.h));
    let cl = |v: f32, lo: f32, hi: f32| v.clamp(lo, hi.max(lo));
    let (l, rr) = (cl(l, dst.x, dst.x + dst.w), cl(rr, dst.x, dst.x + dst.w));
    let (t, b) = (cl(t, dst.y, dst.y + dst.h), cl(b, dst.y, dst.y + dst.h));
    PaneRect { x: l, y: t, w: (rr - l).max(0.0), h: (b - t).max(0.0) }
}

fn overlap(a: PaneRect, b: PaneRect) -> f32 {
    let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    w.max(0.0) * h.max(0.0)
}

fn rect_of(leaves: &[(String, PaneRect)], id: &str) -> Option<PaneRect> {
    leaves.iter().find_map(|(l, r)| (l == id).then_some(*r))
}

impl PaneMotion {
    /// 지금 자리 잡힌 칸 묶음을 본다. 처음 보는 모양이면 움직임을 정한다. `still` 이면 바로 선다.
    pub(crate) fn observe(&self, shape: Shape, still: bool, now: Instant) {
        let mut seen = self.seen.borrow_mut();
        let Some(old) = seen.as_ref() else {
            *seen = Some(shape);
            return;
        };
        if *old == shape {
            return;
        }
        let run = if still || old.room != shape.room || old.area != shape.area {
            None
        } else {
            self.plan(old, &shape, now)
        };
        // 칸 수·확대가 그대로인 변화(가르는 선 끌기·도중 크기 맞춤)는 움직이던 것이 있으면 새 목표로 이어 가고,
        // 없으면 손을 그대로 따른다.
        let same = old.zoom == shape.zoom && old.leaves.len() == shape.leaves.len()
            && old.leaves.iter().all(|(id, _)| rect_of(&shape.leaves, id).is_some());
        if run.is_some() || !same || still || old.room != shape.room || old.area != shape.area {
            *self.run.borrow_mut() = run;
        }
        *seen = Some(shape);
    }

    fn plan(&self, old: &Shape, new: &Shape, now: Instant) -> Option<Run> {
        let drawn = self.drawn.borrow();
        let before = |id: &str| drawn.get(id).copied().or_else(|| rect_of(&old.leaves, id));
        let added: Vec<&(String, PaneRect)> = new.leaves.iter().filter(|(id, _)| rect_of(&old.leaves, id).is_none()).collect();
        let removed: Vec<&(String, PaneRect)> = old.leaves.iter().filter(|(id, _)| rect_of(&new.leaves, id).is_none()).collect();
        let (anchor, response) = if old.zoom != new.zoom {
            (new.zoom.clone().or_else(|| old.zoom.clone()), motion::RESPONSE_PANE)
        } else if !added.is_empty() && removed.is_empty() {
            let fresh = added[0].1;
            let split = new.leaves.iter()
                .filter(|(id, _)| rect_of(&old.leaves, id).is_some())
                .filter_map(|(id, _)| Some((id.clone(), overlap(before(id)?, fresh))))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(id, _)| id);
            (split, motion::RESPONSE_PANE_SPLIT)
        } else if added.is_empty() && !removed.is_empty() {
            (None, motion::RESPONSE_PANE)
        } else {
            return None;
        };
        let anchor = anchor.and_then(|id| Some((before(&id)?, rect_of(&new.leaves, &id)?)));
        let mut from = HashMap::new();
        let mut grow_from = HashMap::new();
        for (id, target) in &new.leaves {
            match before(id).filter(|_| rect_of(&old.leaves, id).is_some()) {
                Some(was) => {
                    from.insert(id.clone(), was);
                    grow_from.insert(id.clone(), was);
                }
                None => {
                    let start = anchor.map_or(*target, |(was, now_at)| carry(*target, now_at, was));
                    from.insert(id.clone(), start);
                }
            }
        }
        // 닫힌 칸은 바로 빠진다. 확대로 가려지는 칸만 밖으로 밀려 나간다.
        let leaving = if old.zoom != new.zoom {
            removed.iter().filter_map(|(id, _)| {
                let (was, now_at) = anchor?;
                let at = before(id)?;
                Some((id.clone(), at, carry(at, was, now_at)))
            }).collect()
        } else {
            Vec::new()
        };
        Some(Run { begun: now, start: None, response: motion::paced(response), from, grow_from, leaving, capped: Cell::new(false) })
    }

    /// 이 장면에 그릴 칸 자리. 가려지며 밀려 나가는 칸이 앞에 온다(밑에 깔린다).
    pub(crate) fn frame(&self, now: Instant, targets: Vec<(String, PaneRect)>) -> Vec<(String, PaneRect)> {
        let mut run = self.run.borrow_mut();
        let out = match run.as_mut() {
            None => targets,
            Some(r) => {
                let start = *r.start.get_or_insert(now);
                let s = motion::spring_since(start, now, r.response);
                let mut out: Vec<(String, PaneRect)> = r.leaving.iter()
                    .map(|(id, a, b)| (id.clone(), lerp(*a, *b, s)))
                    .filter(|_| s < 1.0)
                    .collect();
                out.extend(targets.into_iter().map(|(id, t)| {
                    let at = r.from.get(&id).map_or(t, |f| lerp(*f, t, s));
                    (id, at)
                }));
                out
            }
        };
        *self.drawn.borrow_mut() = out.iter().cloned().collect();
        out
    }

    /// 움직임이 끝났으면 거두고, 그동안 격자를 작게 묶어 두었으면 `true` — 부른 쪽이 한 번 맞춘다.
    pub(crate) fn finish(&self, now: Instant) -> bool {
        let mut run = self.run.borrow_mut();
        let Some(r) = run.as_ref() else { return false };
        // 아직 한 장도 안 그렸으면 끝나지 않았다 — 닫기·나누기 뒤 앱이 잠깐 멈춰도 움직임은 첫 장면에서 시작한다.
        let done = r.start.is_some_and(|s| motion::spring_done(now.saturating_duration_since(s).as_secs_f32(), r.response));
        if !done && now.saturating_duration_since(r.begun) < STALE {
            return false;
        }
        let capped = r.capped.get();
        *run = None;
        capped
    }

    /// 늘어나는 칸의 격자는 움직이는 동안 옛 크기에 묶는다 — 줄어드는 칸은 시작에서, 늘어나는 칸은 끝에서 한 번만 맞춘다.
    pub(crate) fn grid_cap(&self, id: &str, now: Instant) -> Option<PaneRect> {
        let run = self.run.borrow();
        let r = run.as_ref().filter(|r| now.saturating_duration_since(r.begun) < STALE)?;
        r.grow_from.get(id).copied()
    }

    pub(crate) fn mark_capped(&self) {
        if let Some(r) = self.run.borrow().as_ref() {
            r.capped.set(true);
        }
    }

    pub(crate) fn moving(&self) -> bool {
        self.run.borrow().is_some()
    }
}

impl App {
    /// 지금 자리 잡힌 칸 묶음을 움직임에 알린다. 창이 없으면(시험·헤드리스) 움직일 화면이 없다.
    pub(crate) fn observe_pane_shape(&self, leaves: &[(String, PaneRect)]) {
        // 크게 보기의 띠가 떼어 간 폭은 창이 바뀐 것이 아니다 — 자리가 바뀐 것으로 보면 확대가 움직임 없이 툭 선다.
        let mut area = self.pane_area().bounds();
        if !self.zoom_hidden().is_empty() { area.w = 0.0; }
        let shape = pane_motion::Shape {
            room: self.active_window,
            area,
            zoom: self.live_zoom().map(str::to_string),
            leaves: leaves.to_vec(),
        };
        let still = self.window.is_none() || motion::still();
        self.pane_motion.observe(shape, still, Instant::now());
    }

    /// 이 장면에 그릴 칸 자리 — 나누기·닫기·확대 중이면 움직이는 자리, 아니면 자리 잡힌 자리.
    /// `seat` 이 있으면 끄는 탭이 그 칸 옆에 설 모양으로 그린다 — 칸이 실제로 갈라져 비켜 선다.
    pub(crate) fn moving_leaf_rects(&self, ws: &Workspace, seat: Option<(&str, DropZone)>) -> Vec<(String, PaneRect)> {
        let leaves = seat.and_then(|(target, zone)| self.seat_leaf_rects(target, zone))
            .unwrap_or_else(|| self.effective_leaf_rects(ws));
        self.observe_pane_shape(&leaves);
        self.pane_motion.frame(Instant::now(), leaves)
    }

    /// 탭을 `target` 옆에 놓으면 설 칸 자리. 트리는 고치지 않는다 — 놓기 전까지 PTY·세션·거울은 이 모양을 모른다.
    fn seat_leaf_rects(&self, target: &str, zone: DropZone) -> Option<Vec<(String, PaneRect)>> {
        if self.live_zoom().is_some() {
            return None;
        }
        let (dir, before) = zone.split()?;
        let mut tree = self.pty_layout.clone()?;
        if !tree.insert_beside(target, dir, before, crate::render::DRAG_SEAT.to_string()) {
            return None;
        }
        let grid = self.window_cells();
        let area = self.pane_area();
        Some(tree.leaf_rects(grid.0, grid.1).into_iter()
            .map(|(id, x, y, w, h)| (id, area.card(grid, (x, y, w, h))))
            .collect())
    }

    /// 칸 움직임이 끝났으면 늘어난 칸의 격자를 한 번 맞춘다. 장면마다 그리기 전에 부른다.
    pub(crate) fn settle_pane_motion(&mut self, now: Instant) {
        if self.pane_motion.moving() {
            self.chrome_dirty = true;
        }
        self.settle_zoom_strip();
        if self.pane_motion.finish(now) {
            let (cols, rows) = self.window_cells();
            self.resize_backend(cols, rows);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f32, y: f32, w: f32, h: f32) -> PaneRect {
        PaneRect { x, y, w, h }
    }

    fn shape(zoom: Option<&str>, leaves: &[(&str, PaneRect)]) -> Shape {
        Shape {
            room: 0,
            area: r(0.0, 0.0, 1000.0, 600.0),
            zoom: zoom.map(str::to_string),
            leaves: leaves.iter().map(|(id, r)| (id.to_string(), *r)).collect(),
        }
    }

    fn ms(t: Instant, v: u64) -> Instant {
        t + Duration::from_millis(v)
    }

    #[test]
    fn a_split_slides_the_new_pane_in_from_the_far_edge_without_overlap() {
        let m = PaneMotion::default();
        let t0 = Instant::now();
        let full = r(0.0, 0.0, 1000.0, 600.0);
        let (left, right) = (r(0.0, 0.0, 497.0, 600.0), r(503.0, 0.0, 497.0, 600.0));
        m.observe(shape(None, &[("%1", full)]), false, t0);
        m.frame(t0, vec![("%1".into(), full)]);
        m.observe(shape(None, &[("%1", left), ("%2", right)]), false, t0);
        let first = m.frame(t0, vec![("%1".into(), left), ("%2".into(), right)]);
        assert_eq!(first[0].1, full);
        assert_eq!((first[1].1.x, first[1].1.w), (1000.0, 0.0), "새 칸은 기준 칸의 먼 끝에서 시작");
        let mid = m.frame(ms(t0, 60), vec![("%1".into(), left), ("%2".into(), right)]);
        let (a, b) = (mid[0].1, mid[1].1);
        assert!(a.x + a.w <= b.x + 0.01, "겹치지 않는다: {a:?} {b:?}");
        assert!(b.w > 0.0 && b.w < right.w);
        // 줄어드는 기준 칸은 시작에서 격자를 맞추고(묶지 않는다), 새 칸은 묶을 옛 자리가 없다.
        assert_eq!(m.grid_cap("%1", t0), Some(full));
        assert_eq!(m.grid_cap("%2", t0), None);
        assert!(!m.finish(ms(t0, 200)));
        assert!(m.moving());
        let end = m.frame(ms(t0, 240), vec![("%1".into(), left), ("%2".into(), right)]);
        assert_eq!((end[0].1, end[1].1), (left, right));
        m.finish(ms(t0, 240));
        assert!(!m.moving());
    }

    #[test]
    fn closing_lets_the_rest_fill_and_grows_the_grid_at_the_end() {
        let m = PaneMotion::default();
        let t0 = Instant::now();
        let full = r(0.0, 0.0, 1000.0, 600.0);
        let (left, right) = (r(0.0, 0.0, 497.0, 600.0), r(503.0, 0.0, 497.0, 600.0));
        m.observe(shape(None, &[("%1", left), ("%2", right)]), false, t0);
        m.frame(t0, vec![("%1".into(), left), ("%2".into(), right)]);
        m.observe(shape(None, &[("%1", full)]), false, t0);
        assert_eq!(m.grid_cap("%1", t0), Some(left));
        m.mark_capped();
        let at = m.frame(t0, vec![("%1".into(), full)]);
        assert_eq!(at.len(), 1, "닫힌 칸은 바로 빠진다");
        assert_eq!(at[0].1, left);
        assert!(m.finish(ms(t0, 240)), "묶었던 격자는 끝에서 한 번 맞춘다");
    }

    #[test]
    fn zoom_pushes_siblings_out_and_unzoom_brings_them_back_in() {
        let m = PaneMotion::default();
        let t0 = Instant::now();
        let full = r(0.0, 0.0, 1000.0, 600.0);
        let (left, right) = (r(0.0, 0.0, 497.0, 600.0), r(503.0, 0.0, 497.0, 600.0));
        m.observe(shape(None, &[("%1", left), ("%2", right)]), false, t0);
        m.frame(t0, vec![("%1".into(), left), ("%2".into(), right)]);
        m.observe(shape(Some("%2"), &[("%2", full)]), false, t0);
        m.frame(t0, vec![("%2".into(), full)]);
        let mid = m.frame(ms(t0, 50), vec![("%2".into(), full)]);
        assert_eq!(mid.len(), 2, "가려지는 칸도 밀려 나가는 동안 그린다");
        let (out, grow) = (mid[0].1, mid[1].1);
        assert_eq!(out.x, 0.0);
        assert!(out.x + out.w <= grow.x + 0.01, "{out:?} {grow:?}");
        let end = m.frame(ms(t0, 300), vec![("%2".into(), full)]);
        assert_eq!(end, vec![("%2".to_string(), full)]);
        m.finish(ms(t0, 300));
        m.observe(shape(None, &[("%1", left), ("%2", right)]), false, ms(t0, 400));
        let back = m.frame(ms(t0, 400), vec![("%1".into(), left), ("%2".into(), right)]);
        assert_eq!((back[0].1.x, back[0].1.w), (0.0, 0.0), "돌아오는 칸은 바깥 끝에서 들어온다");
        assert_eq!(back[1].1, full);
    }

    #[test]
    fn reduced_motion_and_room_changes_land_at_once() {
        let m = PaneMotion::default();
        let t0 = Instant::now();
        let full = r(0.0, 0.0, 1000.0, 600.0);
        let (left, right) = (r(0.0, 0.0, 497.0, 600.0), r(503.0, 0.0, 497.0, 600.0));
        m.observe(shape(None, &[("%1", full)]), false, t0);
        m.frame(t0, vec![("%1".into(), full)]);
        m.observe(shape(None, &[("%1", left), ("%2", right)]), true, t0);
        assert!(!m.moving());
        let mut other = shape(None, &[("%3", full)]);
        other.room = 1;
        m.observe(other, false, t0);
        assert!(!m.moving());
    }

    #[test]
    fn dragging_a_divider_follows_the_hand() {
        let m = PaneMotion::default();
        let t0 = Instant::now();
        let (left, right) = (r(0.0, 0.0, 497.0, 600.0), r(503.0, 0.0, 497.0, 600.0));
        m.observe(shape(None, &[("%1", left), ("%2", right)]), false, t0);
        m.frame(t0, vec![("%1".into(), left), ("%2".into(), right)]);
        let (l2, r2) = (r(0.0, 0.0, 597.0, 600.0), r(603.0, 0.0, 397.0, 600.0));
        m.observe(shape(None, &[("%1", l2), ("%2", r2)]), false, t0);
        assert!(!m.moving());
    }

    #[test]
    fn a_frozen_scene_does_not_keep_the_grid_small() {
        let m = PaneMotion::default();
        let t0 = Instant::now();
        let full = r(0.0, 0.0, 1000.0, 600.0);
        let left = r(0.0, 0.0, 497.0, 600.0);
        m.observe(shape(None, &[("%1", left), ("%2", r(503.0, 0.0, 497.0, 600.0))]), false, t0);
        m.observe(shape(None, &[("%1", full)]), false, t0);
        assert_eq!(m.grid_cap("%1", ms(t0, 1500)), None);
        assert!(!m.finish(ms(t0, 100)));
        assert!(!m.finish(ms(t0, 400)), "한 장도 안 그렸으면 움직임은 아직 시작 전이다");
        m.mark_capped();
        assert!(m.finish(ms(t0, 1500)));
    }
}
