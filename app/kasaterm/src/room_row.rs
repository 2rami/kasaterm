//! 방 한 줄 — 얼굴 모둠, 이름, 지금 하는 일. 이 기기 방과 다른 기기 방이 같은 자리와 같은 그림을 쓴다(design.md 「사이드바 방 목록」).
use super::*;
use crate::pane_signal::PaneSignal;

type Rect = (f32, f32, f32, f32);

/// 방에 앉은 칸 하나.
#[derive(Clone, Debug, Default)]
pub(crate) struct Person {
    pub who: String,
    /// 캐릭터가 없는 칸에서 도는 하네스.
    pub agent: String,
    pub pane: String,
    pub icon: &'static str,
    pub title: String,
    pub busy: bool,
    pub secs: Option<u64>,
    pub signal: Option<PaneSignal>,
    /// 뒤에서 도는 일의 이름.
    pub behind: Option<String>,
}

impl Person {
    /// 급한 순서. 하는 중이 뒤에서 도는 일보다, 부르는 것이 하는 중보다 먼저다.
    fn rank(&self) -> u8 {
        match self.signal {
            Some(PaneSignal::Yours) => 0,
            Some(PaneSignal::Trouble) => 1,
            Some(PaneSignal::Done) => 2,
            _ if self.busy => 3,
            Some(_) => 4,
            None => 5,
        }
    }

    pub(crate) fn calls(&self) -> bool { self.rank() < 3 }

    fn is_agent(&self) -> bool { !self.who.is_empty() || !self.agent.is_empty() }

    /// 상태 낱말과 그 뒤의 글. 쉬거나 일하는 것은 얼굴이 말하므로 낱말이 없다.
    fn words(&self) -> (Option<&'static str>, String) {
        let word = match self.signal {
            Some(PaneSignal::Yours) => Some("확인"),
            Some(PaneSignal::Trouble) => Some("오류"),
            Some(PaneSignal::Done) => Some("완료"),
            Some(PaneSignal::Compacting(_)) => Some("압축"),
            _ => None,
        };
        match self.behind.as_ref().filter(|_| self.signal == Some(PaneSignal::Behind)) {
            Some(name) => (None, format!("{name} · {}", self.title)),
            None => (word, self.title.clone()),
        }
    }

    /// 방 아이콘 안의 얼굴 — 부르는 캐릭터는 배치도 칸처럼 손을 흔들거나 만세한다.
    fn paint_in_room(&self, g: &mut gpu::GpuRenderer, (x, y): (f32, f32), size: f32, quiet: bool) {
        let posed = size >= 20.0 && self.signal.is_some_and(|s| s.paint_pose(g, &self.who, (x, y, size), quiet));
        if !posed { self.paint(g, (x, y), size); }
    }

    pub(crate) fn paint(&self, g: &mut gpu::GpuRenderer, (x, y): (f32, f32), size: f32) {
        let phase = crate::sprites::anim_phase_secs();
        let walked = self.busy && size >= 24.0 && crate::sprites::draw_student_walk(g, &self.who, x, y, size, phase);
        if walked || crate::sprites::draw_student_face_anim(g, &self.who, x, y, size, phase) { return; }
        let logo = (size * 0.62).min(20.0);
        let (lx, ly) = (x + (size - logo) * 0.5, y + (size - logo) * 0.5);
        if !crate::sprites::draw_harness_logo(g, &self.agent, &self.pane, crate::sprites::LogoMotion::of(self.busy), lx, ly, logo) {
            g.queue_icon(self.icon, lx, ly, logo, theme::text_dim());
        }
    }
}

/// 그 방에서 지금 할 말이 있는 칸 — 급한 것부터, 셸보다 에이전트가 먼저.
pub(crate) fn lead(people: &[Person]) -> Option<&Person> {
    people.iter().min_by_key(|p| (p.rank(), !p.is_agent()))
}

/// 줄 안의 자리. 그리기와 클릭이 함께 본다.
pub(crate) struct Head {
    pub face: Rect,
    pub text_x: f32,
    pub right: f32,
    /// 둘째 줄과 단축키 번호가 서는 폭인가.
    pub two_lines: bool,
    pub numbered: bool,
    pub fold: Rect,
    pub close: Option<Rect>,
}

pub(crate) fn head((x, y, w, _): Rect) -> Head {
    let (narrow, tight) = (w < 110.0, w < 190.0);
    let size = if narrow { 26.0 } else if tight { 30.0 } else { 36.0 };
    let left = x + if narrow { 4.0 } else if tight { 6.0 } else { 8.0 };
    let right = x + w - if narrow { 5.0 } else { 10.0 };
    Head {
        face: (left, y + (SIDEBAR_TAB_H - size) * 0.5, size, size),
        text_x: left + size + if narrow { 5.0 } else { 9.0 },
        right,
        two_lines: !narrow,
        numbered: !tight,
        // 접고 펴기는 늘 보이는 자리다. 닫기는 마우스를 올렸을 때만 번호(좁으면 둘째 줄 끝)를 대신한다.
        fold: (if tight { right - 16.0 } else { right - 42.0 }, if narrow { y + 17.0 } else { y + 8.0 }, 18.0, 18.0),
        close: (!narrow).then_some(if tight { (right - 14.0, y + 28.0, 16.0, 16.0) } else { (right - 14.0, y + 9.0, 16.0, 16.0) }),
    }
}

pub(crate) struct Row<'a> {
    pub name: &'a str,
    /// 이름이 말하지 않은 폴더 — 에이전트가 없는 방의 둘째 줄.
    pub place: &'a str,
    pub people: &'a [Person],
    pub number: Option<usize>,
}

pub(crate) struct Look<'a> {
    pub active: bool,
    pub hover: bool,
    pub open: bool,
    pub foldable: bool,
    pub closable: bool,
    /// 그 방이 사는 기기의 색 — 고른 방과 고른 기기가 같은 색이라 어디에 있는지가 이어져 읽힌다.
    pub tint: [u8; 4],
    pub cursor: (f32, f32),
    pub rename: Option<&'a crate::lineedit::SingleLine>,
    pub clip: Rect,
}

/// 고른 방 카드의 바탕.
pub(crate) fn ground(tint: [u8; 4]) -> [u8; 4] { theme::lerp(theme::panel_bg(), tint, 0.62) }

/// 카드 안에 앉는 칸·줄의 바탕 — 고른 방의 색 위에서는 어둡게 파이고, 펴 둔 다른 방에서는 옅게 뜬다.
pub(crate) fn well(active: bool) -> [u8; 4] {
    if active { theme::lerp(theme::panel_bg(), theme::bg(), 0.6) } else { theme::lerp(theme::panel_bg(), theme::text(), 0.05) }
}

pub(crate) fn paint(g: &mut gpu::GpuRenderer, card: Rect, row: &Row<'_>, look: &Look<'_>) {
    const CARD_R: f32 = 12.0;
    let (x, y, w, h) = card;
    let at = head(card);
    let base = theme::panel_bg();
    let under = if look.active { ground(look.tint) } else if look.hover { theme::surface_hover() } else { base };
    if look.active {
        g.round_rect_fill(x, y, w, h, CARD_R, under);
    } else {
        if look.open && h > SIDEBAR_TAB_H { g.round_rect_fill(x, y, w, h, CARD_R, theme::lerp(base, theme::text(), 0.025)); }
        if look.hover { g.round_rect_fill(x, y, w, SIDEBAR_TAB_H, CARD_R, under); }
    }
    let ink = if look.active { theme::foreground_on(under) } else { theme::text() };
    let soft = if look.active { theme::with_alpha(ink, 0xc8) } else { theme::text_dim() };
    group(g, row.people, at.face, if look.active { theme::lerp(base, look.tint, 0.25) } else { theme::lerp(base, theme::text(), 0.07) }, under, look);

    let inside = |r: Rect| look.cursor.0 >= r.0 && look.cursor.0 < r.0 + r.2 && look.cursor.1 >= r.1 && look.cursor.1 < r.1 + r.3;
    let button = |g: &mut gpu::GpuRenderer, r: Rect, icon: &str, size: f32| {
        let hot = inside(r);
        if hot { g.round_rect_fill(r.0, r.1, r.2, r.3, 5.0, theme::with_alpha(ink, 0x24)); }
        g.queue_icon(icon, r.0 + (r.2 - size) * 0.5, r.1 + (r.3 - size) * 0.5, size, if hot { ink } else { soft });
    };
    // 첫 줄 오른쪽은 접고 펴기와 단축키 번호다. 마우스를 올리면 번호가 닫기로 바뀐다. 아주 좁으면 접고 펴기도 올렸을 때만 선다.
    let folds = look.foldable && (at.two_lines || look.hover);
    let closing = at.close.filter(|_| look.hover && look.closable);
    let mut name_end = at.right;
    if folds {
        button(g, at.fold, if look.open { "chevron-down" } else { "chevron-right" }, 13.0);
        name_end = at.fold.0 - 2.0;
    }
    if let Some(close) = closing {
        button(g, close, "x", 11.0);
        if at.numbered { name_end = name_end.min(close.0 - 4.0); }
    } else if let Some(n) = row.number.filter(|n| *n < 9 && at.numbered) {
        let k = format!("\u{2318}{}", n + 1);
        let kw = g.measure_chrome_text(&k, 10.5, false);
        g.draw_text(at.right - kw, y + 11.0, &k, gpu::DrawOpts { font_size: 10.5, color: if look.active { soft } else { theme::text_mute() }, bold: false, italic: false });
        name_end = name_end.min(at.right - kw - 6.0);
    }
    // 둘째 줄 오른쪽은 부르는 칸 수나 도는 시간.
    let mut line_end = if at.numbered { at.right } else { closing.map_or(at.right, |c| c.0 - 4.0) };
    let calls = row.people.iter().filter(|p| p.calls()).count();
    let first = lead(row.people);
    if at.two_lines && calls > 0 && line_end == at.right {
        let tone = first.and_then(|p| p.signal).map_or(theme::attention(), PaneSignal::tone);
        let n = calls.to_string();
        let (nw, d) = (g.measure_chrome_text(&n, 10.5, true), 17.0);
        let pill = (nw + 9.0).max(d);
        g.round_rect_fill(at.right - pill, y + 27.0, pill, d, d * 0.5, tone);
        g.draw_text(at.right - (pill + nw) * 0.5, y + 29.5, &n, gpu::DrawOpts { font_size: 10.5, color: theme::foreground_on(tone), bold: true, italic: false });
        line_end -= pill + 6.0;
    } else if let Some((time, _, bold)) = first.filter(|_| at.numbered).and_then(|p| crate::render::elapsed_mark(p.secs, p.busy)) {
        let tw = g.measure_chrome_text(&time, 10.5, bold);
        g.draw_text(at.right - tw, y + 30.0, &time, gpu::DrawOpts { font_size: 10.5, color: soft, bold, italic: false });
        line_end -= tw + 6.0;
    }

    let size = crate::pane_options::sidebar_title(13.5);
    let name_y = if at.two_lines { y + 9.0 } else { y + 18.0 } + (13.5 - size) * 0.5;
    let room = (name_end - at.text_x).max(0.0);
    if let Some(field) = look.rename {
        field.paint(g, (at.text_x - 4.0, name_y - 4.0, room + 4.0, 23.5), size, true, Some(look.clip));
    } else {
        let name = crate::screenread::clip_px(g, row.name, size, true, room);
        g.draw_text(at.text_x, name_y, &name, gpu::DrawOpts { font_size: size, color: ink, bold: true, italic: false });
    }
    if !at.two_lines { return; }
    let (word, text) = match first {
        Some(p) if p.is_agent() || row.place.is_empty() => p.words(),
        _ => (None, row.place.to_string()),
    };
    let mut tx = at.text_x;
    if let Some(word) = word {
        let tone = first.and_then(|p| p.signal).map_or(soft, PaneSignal::tone);
        let color = if look.active { ink } else { theme::enforce_contrast_at(tone, under, 4.5) };
        let word = crate::screenread::clip_px(g, word, 11.5, true, (line_end - tx).max(0.0));
        g.draw_text(tx, y + 29.0, &word, gpu::DrawOpts { font_size: 11.5, color, bold: true, italic: false });
        tx += g.measure_chrome_text(&word, 11.5, true) + 6.0;
    }
    if line_end - tx < 14.0 { return; }
    let text = crate::screenread::clip_px(g, &text, 11.5, false, line_end - tx);
    g.draw_text(tx, y + 29.0, &text, gpu::DrawOpts { font_size: 11.5, color: soft, bold: false, italic: false });
}

/// 메신저의 모둠 사진 — 한 명은 크게, 여럿은 나눠 앉는다. 판과 테두리, 모서리 표식은 그 방에서 가장 급한 칸의 상태다.
/// 고른 방은 보고 있는 방이라 숨쉬지 않고 밝은 채 선다. 하는 중은 판을 칠하지 않는다 — 여럿이 일하면 목록이 온통 물들어 부르는 방이 묻힌다.
fn group(g: &mut gpu::GpuRenderer, people: &[Person], (x, y, size, _): Rect, plate: [u8; 4], under: [u8; 4], look: &Look<'_>) {
    let r = size * 0.34;
    let first = lead(people);
    let signal = first.and_then(|p| p.signal);
    g.round_rect_fill(x, y, size, size, r, plate);
    if let Some(signal) = signal { signal.paint_plate(g, (x, y, size), r, look.active, under); }
    let h = size * 0.5;
    let spots: &[(f32, f32, f32)] = match people.len() {
        0 | 1 => &[(1.0, 1.0, size - 2.0)],
        2 => &[(1.0, 1.0, size * 0.6), (size * 0.4 - 1.0, size * 0.4 - 1.0, size * 0.6)],
        3 => &[(h * 0.5, 0.5, h), (0.5, h - 0.5, h), (h - 0.5, h - 0.5, h)],
        _ => &[(0.5, 0.5, h), (h - 0.5, 0.5, h), (0.5, h - 0.5, h), (h - 0.5, h - 0.5, h)],
    };
    for (p, (dx, dy, s)) in people.iter().zip(spots) { p.paint_in_room(g, (x + dx, y + dy), *s, look.active); }
    match signal {
        Some(signal) => corner(g, signal, (x + size - 9.0, y + size - 9.0), under),
        None if first.is_some_and(|p| p.busy) => typing(g, (x + size + 5.0, y + size + 4.0), under),
        None => {}
    }
}

/// 하는 중 — 메신저의 「입력 중」처럼 세 점이 차례로 밝아진다. `(right, bottom)` 은 알약의 오른쪽 아래.
/// 비(`weather`)는 이 크기에서 한두 줄만 보여 쉬는 방과 안 갈렸다.
fn typing(g: &mut gpu::GpuRenderer, (right, bottom): (f32, f32), under: [u8; 4]) {
    const W: f32 = 21.0;
    const H: f32 = 13.0;
    const DOT: f32 = 3.0;
    let (x, y) = (right - W, bottom - H);
    let tone = theme::success();
    g.round_rect_fill(x - 1.5, y - 1.5, W + 3.0, H + 3.0, (H + 3.0) * 0.5, under);
    g.round_rect_fill(x, y, W, H, H * 0.5, tone);
    let ink = theme::foreground_on(tone);
    let lit = crate::sprites::typing_dot();
    for i in 0..3_u8 {
        let on = lit.is_none_or(|n| n == i);
        g.round_rect_fill(x + 3.5 + f32::from(i) * 5.5, y + (H - DOT) * 0.5 - if lit == Some(i) { 1.0 } else { 0.0 }, DOT, DOT, DOT * 0.5,
            if on { ink } else { theme::with_alpha(ink, 0x78) });
    }
}

/// 쉬는 중 — 부르지 않는 상태라 색 없이 흐린 달로 앉는다.
fn resting(g: &mut gpu::GpuRenderer, (x, y): (f32, f32), under: [u8; 4]) {
    const D: f32 = 13.0;
    g.round_rect_fill(x - 1.5, y - 1.5, D + 3.0, D + 3.0, (D + 3.0) * 0.5, under);
    g.round_rect_fill(x, y, D, D, D * 0.5, theme::lerp(under, theme::text(), 0.18));
    g.queue_icon("moon", x + 2.0, y + 2.0, D - 4.0, theme::text_dim());
}

/// 얼굴 모서리의 상태 — 바탕색 테를 둘러 같은 색 머리카락 위에서도 읽힌다.
pub(crate) fn corner(g: &mut gpu::GpuRenderer, signal: PaneSignal, (x, y): (f32, f32), under: [u8; 4]) {
    const D: f32 = 13.0;
    let tone = signal.tone();
    g.round_rect_fill(x - 1.5, y - 1.5, D + 3.0, D + 3.0, (D + 3.0) * 0.5, under);
    g.round_rect_fill(x, y, D, D, D * 0.5, tone);
    let ink = theme::foreground_on(tone);
    match signal {
        PaneSignal::Yours | PaneSignal::Trouble => {
            g.round_rect_fill(x + D * 0.5 - 0.9, y + 2.6, 1.8, 4.7, 0.9, ink);
            g.round_rect_fill(x + D * 0.5 - 0.9, y + 8.6, 1.8, 1.8, 0.9, ink);
        }
        PaneSignal::Done => g.queue_icon("check", x + 2.0, y + 2.0, D - 4.0, ink),
        PaneSignal::Behind => g.queue_icon("layers", x + 2.0, y + 2.0, D - 4.0, ink),
        PaneSignal::Compacting(_) => g.queue_icon("minimize", x + 2.0, y + 2.0, D - 4.0, ink),
    }
}

/// 이보다 좁은 칸에는 얼굴과 상태만 앉힌다 — 글은 「계정 …」처럼 잘려 아무것도 못 가르고, 무슨 일인지는 방 줄이 말한다.
pub(crate) const CELL_WORDS_W: f32 = 130.0;

/// 좁은 칸의 얼굴. 뒤에서 도는 일은 이름까지 말해야 해서 자리가 되면 얼굴 아래에 적는다. 하는 중과 쉬는 중도 표식을 단다 —
/// 얼굴만 남기면 둘이 안 갈리고 상태를 못 받은 칸처럼 읽힌다. `live` 가 아니면(끊긴 기기) 쉰다고 말하지 않는다.
pub(crate) fn cell_face(g: &mut gpu::GpuRenderer, p: &Person, posed: bool, live: bool, (x, y, w, h): Rect, under: [u8; 4]) {
    let size = cell_face_size((x, y, w, h));
    let caption = p.behind.as_ref().filter(|_| p.signal == Some(PaneSignal::Behind) && h >= size + 24.0 && w >= 56.0);
    let (fx, fy) = (x + (w - size) * 0.5, y + (h - size) * 0.5 - if caption.is_some() { 8.0 } else { 0.0 });
    if !posed { p.paint(g, (fx, fy), size); }
    if size >= 16.0 {
        let at = (fx + size - 9.0, fy + size - 12.0);
        match p.signal {
            Some(signal) => corner(g, signal, at, under),
            None if p.busy => typing(g, (fx + size + 4.0, fy + size + 1.0), under),
            None if live && p.is_agent() => resting(g, at, under),
            None => {}
        }
    }
    if let Some(name) = caption {
        let name = crate::screenread::clip_px(g, name, 10.5, false, w - 10.0);
        let tw = g.measure_chrome_text(&name, 10.5, false);
        g.draw_text(x + (w - tw) * 0.5, fy + size + 4.0, &name, gpu::DrawOpts { font_size: 10.5, color: theme::text_dim(), bold: false, italic: false });
    }
}

pub(crate) fn cell_face_size((_, _, w, h): Rect) -> f32 { (h - 8.0).min(w - 10.0).clamp(8.0, 44.0) }

#[cfg(test)]
mod tests {
    use super::*;

    fn person(signal: Option<PaneSignal>, busy: bool, who: &str) -> Person {
        Person { who: who.into(), title: format!("{who} 일"), signal, busy, ..Default::default() }
    }

    #[test]
    fn the_most_urgent_cell_speaks_for_the_room() {
        let shell = person(None, false, "");
        let idle = person(None, false, "가");
        let busy = person(None, true, "나");
        let done = person(Some(PaneSignal::Done), false, "다");
        let asks = person(Some(PaneSignal::Yours), false, "라");
        let who = |list: &[Person]| lead(list).unwrap().who.clone();
        assert_eq!(who(&[shell.clone(), idle.clone()]), "가");
        assert_eq!(who(&[idle, busy.clone()]), "나");
        assert_eq!(who(&[busy.clone(), done.clone()]), "다");
        assert_eq!(who(&[done, busy, asks.clone(), shell]), "라");
        assert!(asks.calls());
    }

    #[test]
    fn a_background_job_says_its_name() {
        let mut p = person(Some(PaneSignal::Behind), false, "가");
        p.behind = Some("배포 감시".into());
        assert_eq!(p.words(), (None, "배포 감시 · 가 일".into()));
        assert!(!p.calls());
    }

    #[test]
    fn nothing_in_the_row_overlaps_at_any_width() {
        for w in [88.0, 112.0, 150.0, 188.0, 192.0, 228.0, 500.0] {
            let h = head((10.0, 0.0, w, 200.0));
            assert!(h.face.0 >= 10.0 && h.face.0 + h.face.2 < h.text_x);
            assert!(h.face.1 + h.face.3 <= SIDEBAR_TAB_H && h.fold.1 + h.fold.3 <= SIDEBAR_TAB_H);
            assert!(h.text_x + 24.0 <= h.fold.0, "{w}: 글 자리가 없다");
            assert!(h.fold.0 + h.fold.2 <= 10.0 + w);
            if let Some(c) = h.close {
                assert!(h.fold.0 + h.fold.2 <= c.0 || h.fold.1 + h.fold.3 <= c.1, "{w}: 닫기와 접기가 겹쳤다");
                assert!(c.0 + c.2 <= 10.0 + w && c.1 + c.3 <= SIDEBAR_TAB_H);
            }
        }
    }
}
