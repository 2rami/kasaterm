//! 그리기 층. 엔진은 넣은 차례대로 그리므로, 화면 한가운데서 연 메뉴라도 뒤에 넣은 칸 머리·커서에
//! 깔린다. 호스트가 떠 있는 것을 [`GridRenderer::begin_layer`](crate::GridRenderer::begin_layer)로
//! 층에 두면, 장을 내기 직전에 층 차례로 다시 묶는다. 같은 층 안은 넣은 차례를 지킨다.

/// 층이 바뀐 자리. 그림·아이콘은 chrome 과 다른 줄에 쌓이므로 그 줄의 길이도 함께 적어,
/// 층 경계와 같은 워터마크에 걸린 그림이 어느 층 것인지 가른다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Mark {
    pub at: u32,
    pub images: u32,
    pub icons: u32,
    pub z: u8,
}

#[derive(Default)]
pub(crate) struct Layers {
    marks: Vec<Mark>,
    stack: Vec<u8>,
}

impl Layers {
    pub fn clear(&mut self) {
        self.marks.clear();
        self.stack.clear();
    }

    pub fn current(&self) -> u8 {
        self.stack.last().copied().unwrap_or(0)
    }

    pub fn begin(&mut self, z: u8, at: Mark) {
        self.stack.push(z);
        self.note(at);
    }

    pub fn end(&mut self, at: Mark) {
        if self.stack.pop().is_none() {
            eprintln!("[layer] end_layer 가 begin_layer 보다 많다 — 무시한다");
            return;
        }
        self.note(at);
    }

    fn note(&mut self, at: Mark) {
        let z = self.current();
        let here = |m: &Mark| m.at == at.at && m.images == at.images && m.icons == at.icons;
        match self.marks.last_mut() {
            Some(last) if here(last) => last.z = z,
            _ => self.marks.push(Mark { z, ..at }),
        }
        let n = self.marks.len();
        let same = |a: &Mark, b: &Mark| a.z == b.z;
        if n >= 2 && same(&self.marks[n - 1], &self.marks[n - 2]) {
            self.marks.pop();
        }
        if self.marks.len() == 1 && self.marks[0].z == 0 {
            self.marks.clear();
        }
    }

    /// 묶을 것을 넘기고 비운다. 층이 안 닫힌 채 장이 끝나도 적힌 자리까지는 그대로 묶는다.
    pub fn take(&mut self) -> Vec<Mark> {
        if !self.stack.is_empty() {
            eprintln!("[layer] 장이 끝났는데 층 {}개가 안 닫혔다", self.stack.len());
            self.stack.clear();
        }
        std::mem::take(&mut self.marks)
    }
}

/// `chrome[base..]` 를 층 차례로 다시 묶고, 그림·아이콘 워터마크와 클립 경계를 새 자리로 옮긴다.
/// 앞쪽 `base` 개(투명 창의 바탕)는 자리를 지킨다.
///
/// 옮긴 묶음마다 앞에 `seam`(아무것도 안 그리는 인스턴스)을 하나 끼운다. 그래야 앞 묶음 끝에
/// 걸린 그림과 뒤 묶음 첫머리에 걸린 그림의 워터마크가 같아지지 않아, 그 둘의 차례가 묶음 차례를
/// 따른다.
///
/// 묶었으면 떠 있는 층(z > 0)이 시작하는 자리를 돌려준다. 바탕의 그림 워터마크는 이 자리까지, 떠 있는 것은 이 자리보다 크다.
pub(crate) fn settle<T: Copy>(
    base: usize,
    marks: &[Mark],
    chrome: &mut Vec<T>,
    seam: T,
    image_wm: &mut [u32],
    icon_wm: &mut [u32],
    clip_runs: &mut Vec<(u32, Option<[u32; 4]>)>,
) -> Option<u32> {
    if !marks.iter().any(|m| m.z != 0) {
        return None;
    }
    struct Seg {
        from: usize,
        to: usize,
        images: (usize, usize),
        icons: (usize, usize),
        z: u8,
    }
    let total = chrome.len();
    let base = base.min(total);
    let end = Mark { at: total as u32, images: image_wm.len() as u32, icons: icon_wm.len() as u32, z: 0 };
    let mut segs = Vec::with_capacity(marks.len() + 1);
    let mut cur = Mark { at: base as u32, images: 0, icons: 0, z: 0 };
    for next in marks.iter().copied().chain(std::iter::once(end)) {
        let from = (cur.at as usize).clamp(base, total);
        let to = (next.at as usize).clamp(from, total);
        let span = |a: u32, b: u32, len: usize| ((a as usize).min(len), (b as usize).clamp(a as usize, len));
        let images = span(cur.images, next.images, image_wm.len());
        let icons = span(cur.icons, next.icons, icon_wm.len());
        if to > from || images.1 > images.0 || icons.1 > icons.0 {
            segs.push(Seg { from, to, images, icons, z: cur.z });
        }
        cur = next;
    }
    segs.sort_by_key(|s| s.z);

    let old_runs = std::mem::take(clip_runs);
    let clip_at = |i: usize| {
        old_runs.iter().take_while(|(at, _)| *at as usize <= i).last().and_then(|(_, c)| *c)
    };
    let mut out = Vec::with_capacity(total + segs.len());
    out.extend_from_slice(&chrome[..base]);
    let mut runs: Vec<(u32, Option<[u32; 4]>)> = Vec::with_capacity(old_runs.len() + segs.len());
    let mut push_run = |at: usize, clip: Option<[u32; 4]>| {
        let at = at as u32;
        if runs.last().is_some_and(|(i, _)| *i == at) {
            runs.pop();
        }
        if runs.last().map_or(clip.is_some(), |(_, c)| *c != clip) {
            runs.push((at, clip));
        }
    };
    let mut raised = None;
    for s in &segs {
        if s.z != 0 {
            raised.get_or_insert(out.len() as u32);
        }
        push_run(out.len(), clip_at(s.from));
        out.push(seam);
        let start = out.len();
        out.extend_from_slice(&chrome[s.from..s.to]);
        for &(at, clip) in old_runs.iter().filter(|(at, _)| (*at as usize) > s.from && (*at as usize) < s.to) {
            push_run(at as usize - s.from + start, clip);
        }
        let shift = |wm: &mut u32| *wm = ((*wm as usize).clamp(s.from, s.to) - s.from + start) as u32;
        image_wm[s.images.0..s.images.1].iter_mut().for_each(shift);
        icon_wm[s.icons.0..s.icons.1].iter_mut().for_each(shift);
    }
    *chrome = out;
    *clip_runs = runs;
    Some(raised.unwrap_or(chrome.len() as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(at: u32, images: u32, icons: u32, z: u8) -> Mark {
        Mark { at, images, icons, z }
    }

    #[test]
    fn layer_opened_early_lands_above_base_drawn_later() {
        // 0,1 바탕 · 2,3 메뉴(z 3) · 4,5 바탕(칸 머리)
        let mut chrome = vec![0, 1, 2, 3, 4, 5];
        let marks = [mark(2, 0, 0, 3), mark(4, 0, 0, 0)];
        let mut runs = Vec::new();
        let raised = settle(0, &marks, &mut chrome, -1, &mut [], &mut [], &mut runs).unwrap() as usize;
        assert!(chrome[..raised].iter().all(|v| ![2, 3].contains(v)) && chrome[raised..] == [-1, 2, 3], "떠 있는 것은 돌려준 자리부터다");
        let drawn: Vec<i32> = chrome.into_iter().filter(|v| *v >= 0).collect();
        assert_eq!(drawn, vec![0, 1, 4, 5, 2, 3]);
    }

    #[test]
    fn same_layer_keeps_queue_order_and_base_prefix_stays() {
        let mut chrome = vec![9, 0, 1, 2, 3];
        let marks = [mark(2, 0, 0, 2), mark(3, 0, 0, 0), mark(4, 0, 0, 2)];
        let mut runs = Vec::new();
        settle(1, &marks, &mut chrome, -1, &mut [], &mut [], &mut runs);
        let drawn: Vec<i32> = chrome.iter().copied().filter(|v| *v >= 0).collect();
        assert_eq!(drawn, vec![9, 0, 2, 1, 3]);
        assert_eq!(chrome[0], 9);
    }

    #[test]
    fn image_at_a_layer_boundary_follows_its_own_layer() {
        // 메뉴 층이 열리자마자 넣은 아이콘(워터마크 2)과 바탕 끝에 넣은 그림(워터마크 4).
        let mut chrome = vec![0, 1, 2, 3];
        let marks = [mark(2, 0, 0, 5), mark(3, 0, 1, 0)];
        let mut images = [4u32];
        let mut icons = [2u32];
        let mut runs = Vec::new();
        let raised = settle(0, &marks, &mut chrome, -1, &mut images, &mut icons, &mut runs).unwrap();
        assert!(images[0] <= raised && raised < icons[0]);
        let pos = |v: i32| chrome.iter().position(|c| *c == v).unwrap() as u32;
        // 아이콘은 메뉴 층 안 제자리(판 2 바로 앞), 그림은 바탕 끝(3) 뒤 — 메뉴 층보다 먼저 그린다.
        assert_eq!(icons[0], pos(2));
        assert!(images[0] > pos(3));
        assert!(images[0] < icons[0]);
    }

    #[test]
    fn clip_follows_each_instance_to_its_new_place() {
        let a = Some([1, 1, 10, 10]);
        let mut chrome = vec![0, 1, 2, 3, 4];
        // 0..2 는 클립 a 안의 바탕, 2..3 은 클립 없는 메뉴, 3.. 은 다시 a.
        let mut runs = vec![(0, a), (2, None), (3, a)];
        let marks = [mark(2, 0, 0, 1), mark(3, 0, 0, 0)];
        settle(0, &marks, &mut chrome, -1, &mut [], &mut [], &mut runs);
        let clip_of = |v: i32| {
            let i = chrome.iter().position(|c| *c == v).unwrap() as u32;
            runs.iter().take_while(|(at, _)| *at <= i).last().and_then(|(_, c)| *c)
        };
        assert_eq!(clip_of(0), a);
        assert_eq!(clip_of(3), a);
        assert_eq!(clip_of(4), a);
        assert_eq!(clip_of(2), None);
    }

    #[test]
    fn nothing_moves_without_a_raised_layer() {
        let mut chrome = vec![0, 1, 2];
        let mut runs = vec![(1, Some([0, 0, 1, 1]))];
        assert_eq!(settle(0, &[], &mut chrome, -1, &mut [], &mut [], &mut runs), None);
        assert_eq!(chrome, vec![0, 1, 2]);
        assert_eq!(runs, vec![(1, Some([0, 0, 1, 1]))]);
    }

    #[test]
    fn nested_layers_restore_the_outer_one() {
        let mut layers = Layers::default();
        let at = |i| mark(i, 0, 0, 0);
        layers.begin(2, at(1));
        layers.begin(4, at(2));
        layers.end(at(3));
        layers.end(at(4));
        assert_eq!(layers.take(), vec![mark(1, 0, 0, 2), mark(2, 0, 0, 4), mark(3, 0, 0, 2), mark(4, 0, 0, 0)]);
    }

    #[test]
    fn empty_layer_leaves_no_marks() {
        let mut layers = Layers::default();
        layers.begin(3, mark(5, 0, 0, 0));
        layers.end(mark(5, 0, 0, 0));
        assert!(layers.take().is_empty());
    }
}
