//! 방 제목과 칸 하나 — 이 기기 방과 다른 기기 방이 같은 자리와 같은 그림을 쓴다(design.md 「사이드바 방 목록」).
use super::*;
use crate::pane_signal::PaneSignal;

type Rect = (f32, f32, f32, f32);

/// 사람에게 묻는 말.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ask {
    pub text: String,
    /// 기다린 지 몇 초.
    pub secs: Option<u64>,
}

impl Ask {
    /// 사람 손을 기다리는 상태만 말한다. 60초 방치는 묻는 것이 아니다.
    pub(crate) fn of(state: &crate::agent_state::AgentState, since: Option<std::time::Instant>) -> Option<Self> {
        let crate::agent_state::AgentState::Waiting { kind, reason } = state else { return None };
        kind.needs_you().then(|| Self::new(*kind, reason, since.map(|at| at.elapsed().as_secs())))
    }

    /// 다른 기기의 줄(`/term/panes`)에서.
    pub(crate) fn of_row(row: &serde_json::Value) -> Option<Self> {
        let kind = crate::agent_state::wait_kind_of_row(row).filter(|kind| kind.needs_you())?;
        Some(Self::new(kind, row["waiting_for"].as_str().unwrap_or(""), row["waiting_secs"].as_u64()))
    }

    fn new(kind: crate::agent_state::WaitKind, reason: &str, secs: Option<u64>) -> Self {
        let line = reason.lines().map(str::trim).find(|line| !line.is_empty());
        Self { text: line.unwrap_or(kind.default_reason()).to_string(), secs }
    }
}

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
    /// 사람이 그 방을 보러 와서 깜빡임을 멈췄다.
    pub quiet: bool,
    pub ask: Option<Ask>,
    /// 뒤에서 도는 일이 있다. 끝남을 아직 못 봤어도 참이다.
    pub running_behind: bool,
    /// 그 일의 이름.
    pub behind: Option<crate::agent_state::Behind>,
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

    /// 상태 그림 곁의 시간 — 묻는 칸은 기다린 시간, 아니면 도는 시간.
    pub(crate) fn activity(&self) -> Option<(String, [u8; 4], bool)> {
        match (self.signal, &self.ask) {
            (Some(PaneSignal::Yours), Some(ask)) => ask.secs.and_then(crate::render::elapsed_label).map(|text| (text, PaneSignal::Yours.tone(), true)),
            _ => crate::render::activity_text(self.secs, self.busy, None),
        }
    }

    pub(crate) fn mark(&self) -> Option<crate::sidebar_map::Mark> {
        crate::sidebar_map::Mark::of(self.signal, self.busy, false, self.activity(), self.behind.as_ref(),
            !self.who.is_empty() || !self.agent.is_empty())
    }
}

/// 그 방에서 지금 할 말이 있는 칸 — 급한 것부터, 셸보다 에이전트가 먼저.
pub(crate) fn lead(people: &[Person]) -> Option<&Person> {
    people.iter().min_by_key(|p| (p.rank(), p.who.is_empty() && p.agent.is_empty()))
}

/// 줄 안의 자리. 그리기와 클릭이 함께 본다.
pub(crate) struct Head {
    pub fold: Option<Rect>,
    pub text_x: f32,
    pub right: f32,
    pub close: Option<Rect>,
}

/// `folds` 면 이름 앞에 접고 펴는 꺾쇠가 선다.
pub(crate) fn head((x, y, w, _): Rect, folds: bool) -> Head {
    let right = x + w - 6.0;
    Head {
        fold: folds.then_some((x, y + 6.0, 16.0, 16.0)),
        text_x: x + if folds { 18.0 } else { 5.0 },
        right,
        close: (w >= 110.0).then_some((right - 14.0, y + 6.0, 16.0, 16.0)),
    }
}

pub(crate) struct Row<'a> {
    pub name: &'a str,
    pub people: &'a [Person],
    pub number: Option<usize>,
}

pub(crate) struct Look<'a> {
    pub active: bool,
    pub hover: bool,
    pub open: bool,
    pub folds: bool,
    pub closable: bool,
    pub cursor: (f32, f32),
    pub rename: Option<&'a crate::lineedit::SingleLine>,
    pub clip: Rect,
}

pub(crate) fn paint(g: &mut gpu::GpuRenderer, card: Rect, row: &Row<'_>, look: &Look<'_>) {
    let at = head(card, look.folds);
    let ink = if look.active { theme::text() } else { theme::text_dim() };
    let mut end = at.right;
    if let Some(fold) = at.fold {
        g.queue_icon(if look.open { "chevron-down" } else { "chevron-right" }, fold.0 + 2.5, fold.1 + 2.5, 11.0, theme::text_mute());
    }
    // 접힌 방은 칸 대신 가장 급한 칸의 상태를 줄 끝에 말한다.
    let told = (!look.open && !look.hover).then(|| lead(row.people)).flatten().and_then(|p| Some((p, p.mark()?)));
    if let Some((_, mark)) = told.filter(|(p, _)| p.rank() < 5) {
        let said = mark.width(g).min(card.2 * 0.5);
        mark.paint_at(g, at.right - said, card.1 + 14.0, said);
        end = at.right - said - 6.0;
    } else if let Some(close) = at.close.filter(|_| look.hover && look.closable) {
        let hot = look.cursor.0 >= close.0 && look.cursor.0 < close.0 + close.2 && look.cursor.1 >= close.1 && look.cursor.1 < close.1 + close.3;
        if hot { g.round_rect_fill(close.0, close.1, close.2, close.3, 5.0, theme::surface_hover()); }
        g.queue_icon("x", close.0 + (close.2 - 11.0) * 0.5, close.1 + (close.3 - 11.0) * 0.5, 11.0, if hot { theme::text() } else { theme::text_mute() });
        end = close.0 - 4.0;
    } else if let Some(n) = row.number.filter(|n| *n < 9) {
        let k = format!("\u{2318}{}", n + 1);
        let kw = g.measure_chrome_text(&k, 10.0, false);
        g.draw_text(at.right - kw, card.1 + 9.0, &k, gpu::DrawOpts { font_size: 10.0, color: theme::text_mute(), bold: false, italic: false });
        end = at.right - kw - 6.0;
    }
    let size = crate::pane_options::sidebar_title(13.0);
    let room = (end - at.text_x).max(0.0);
    let y = card.1 + 6.5 + (13.0 - size) * 0.5;
    if let Some(field) = look.rename {
        field.paint(g, (at.text_x - 4.0, y - 3.5, room + 4.0, 22.0), size, true, Some(look.clip));
    } else {
        let name = crate::screenread::clip_px(g, row.name, size, true, room);
        g.draw_text(at.text_x, y, &name, gpu::DrawOpts { font_size: size, color: ink, bold: true, italic: false });
    }
}

/// 비가 내리는 자리를 칸 안쪽으로 들이는 폭 — 네모난 비 바탕이 칸의 둥근 모서리 밖으로 비치지 않게.
pub(crate) const RAIN_INSET: f32 = 3.0;

/// 한 방의 이웃한 칸 사이에 긋는 얇은 선. 조용한 칸은 판이 없어 나란히 서면 어디까지가 한 칸인지 안 갈렸다. 보는 칸은 제
/// 테두리가 경계라 그 옆에는 긋지 않는다 — 두 선이 겹쳐 보인다. `cells` 는 칸 자리와 보는 칸인지.
pub(crate) fn seams(g: &mut gpu::GpuRenderer, cells: &[(Rect, bool)]) {
    let ink = theme::edge_on(theme::rooms_bg());
    for (x, y, w, h) in seam_lines(cells) { g.rect(x, y, w, h, ink); }
}

fn seam_lines(cells: &[(Rect, bool)]) -> Vec<Rect> {
    /// 이웃으로 볼 가장 넓은 틈과 선 양 끝을 비우는 길이.
    const REACH: f32 = 12.0;
    const TRIM: f32 = 6.0;
    let turned = |(x, y, w, h): Rect| (y, x, h, w);
    let along = |turn: bool| {
        let mut runs: Vec<(f32, f32, f32)> = Vec::new();
        for (a, a_cur) in cells {
            for (b, b_cur) in cells {
                let ((ax, ay, aw, ah), (bx, by, _, bh)) = if turn { (turned(*a), turned(*b)) } else { (*a, *b) };
                let gap = bx - (ax + aw);
                let (from, to) = (ay.max(by), (ay + ah).min(by + bh));
                if *a_cur || *b_cur || !(-0.5..REACH).contains(&gap) || to - from < 2.0 * TRIM { continue; }
                runs.push((ax + aw + gap * 0.5, from, to));
            }
        }
        runs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        // 한쪽이 위아래로 나뉜 자리는 토막 대신 한 줄로 잇는다.
        let mut lines: Vec<(f32, f32, f32)> = Vec::new();
        for run in runs {
            match lines.last_mut() {
                Some(last) if (last.0 - run.0).abs() < 1.0 && run.1 - last.2 < REACH => last.2 = last.2.max(run.2),
                _ => lines.push(run),
            }
        }
        lines
    };
    let upright = along(false).into_iter().map(|(at, from, to)| ((at - 0.5).round(), from + TRIM, 1.0, to - from - 2.0 * TRIM));
    let level = along(true).into_iter().map(|(at, from, to)| (from + TRIM, (at - 0.5).round(), to - from - 2.0 * TRIM, 1.0));
    upright.chain(level).collect()
}

/// 칸의 놓인 처지.
#[derive(Clone, Copy, Default)]
pub(crate) struct Seat {
    /// 지금 보는 칸.
    pub cur: bool,
    pub hover: bool,
    /// 끌던 칸이 여기 놓인다.
    pub drop: bool,
}

/// 칸 하나 — 작은 얼굴, 하는 일, 상태(그림 · 낱말). 조용한 칸에는 판이 없다. 판은 보는 칸과 사람을 부르는 칸에만 서고, 부르는 판은
/// 그 색으로 숨쉰다 — 모든 칸이 판이던 때는 어느 방의 어느 칸을 봐야 하는지 갈리지 않았다.
pub(crate) fn cell(g: &mut gpu::GpuRenderer, (x, y, w, h): Rect, p: &Person, mark: Option<&crate::sidebar_map::Mark>, seat: Seat) {
    const FACE: f32 = 30.0;
    if w < 8.0 || h < 8.0 { return; }
    let base = theme::rooms_bg();
    let calls = matches!(p.signal, Some(PaneSignal::Yours | PaneSignal::Trouble));
    let raised = if seat.cur { 0.12 } else if seat.hover || seat.drop { 0.1 } else { 0.0 };
    let glow = p.signal.and_then(|s| Some((s.tone(), s.glow(p.quiet)?)));
    let mut ground = if raised > 0.0 { theme::seat_ground(raised) } else { base };
    if let Some((tone, amount)) = glow { ground = theme::lerp(ground, tone, amount); }
    let r = 12.0_f32.min(h * 0.3);
    if raised > 0.0 || glow.is_some() { g.round_rect_fill(x, y, w, h, r, ground); }
    // 보는 칸은 창 테두리와 같은 색을 두른다 — 두 곳이 같은 칸을 가리킨다. 기기색으로 두르면 노란 기기가 「확인」과 헷갈린다. 그 칸이 부르거나 뒤에서 돌면 상태의 테는 한 겹 안에 선다.
    let inset = if seat.cur && !seat.drop { 3.0 } else { 0.0 };
    if seat.drop { g.round_rect_stroke(x, y, w, h, r, 1.5, theme::accent()); }
    else {
        if p.running_behind && !p.busy && !calls {
            let (x, y, w, h) = crate::render::snapped(g.scale(), (x + inset, y + inset, w - 2.0 * inset, h - 2.0 * inset));
            let r = (r - inset).max(2.0);
            g.round_rect_stroke(x, y, w, h, r, 1.5, PaneSignal::Behind.tone());
            crate::pane_signal::dash(g, (x, y, w, h), r, 1.5, ground);
        }
        if seat.cur { g.round_rect_stroke(x, y, w, h, r, 2.0, crate::pane_options::focus_tone()); }
    }
    let face = FACE.min(h - 6.0).min(w - 6.0);
    let narrow = w < 74.0;
    let (fx, fy) = (if narrow { x + (w - face) * 0.5 } else { x + 9.0 }, y + (h - face) * 0.5);
    // 하는 중이면 걷는다. 전신 그림이라 얼굴 자리 그대로면 얼굴보다 작아 보여 조금 키운다.
    let walk = (face + 10.0).min(h - 2.0);
    let by = (walk - face) * 0.5;
    let walked = p.busy && p.signal.is_none() && crate::sprites::draw_student_walk(g, &p.who, fx - by, fy - by, walk, crate::sprites::anim_phase_secs());
    let drawn = walked || !p.who.is_empty() && {
        g.round_rect_fill(fx, fy, face, face, face * 0.5, theme::lerp(base, theme::text(), 0.17));
        crate::sprites::draw_student_face(g, &p.who, fx, fy, face)
    };
    if !drawn {
        let logo = face * 0.78;
        let at = ((face - logo) * 0.5 + fx, (face - logo) * 0.5 + fy);
        if !crate::sprites::draw_harness_logo(g, &p.agent, &p.pane, crate::sprites::LogoMotion::of(p.busy), at.0, at.1, logo) {
            g.queue_icon(p.icon, at.0 + logo * 0.08, at.1 + logo * 0.08, logo * 0.84, theme::text_dim());
        }
    }
    if narrow {
        if let Some(mark) = mark { mark.paint_icon(g, x + w - 15.0, y + 3.0); }
        return;
    }
    let left = fx + face + 8.0;
    let right = x + w - 8.0;
    let ink = if p.busy || p.signal.is_some_and(|s| s != PaneSignal::Behind) || seat.cur { theme::text() } else { theme::text_dim() };
    let size = crate::pane_options::sidebar_title(12.5);
    let line_h = size + 3.0;
    let mid = y + h * 0.5;
    let opts = gpu::DrawOpts { font_size: size, color: ink, bold: false, italic: false };
    let ask = p.ask.as_ref().filter(|_| p.signal == Some(PaneSignal::Yours));
    let ask_opts = gpu::DrawOpts { font_size: size - 1.0, color: theme::lerp(ground, theme::text(), 0.86), bold: false, italic: false };
    // 넓고 낮은 칸은 이름과 상태가 한 줄에 선다. 묻는 칸은 그 아래에 무엇을 묻는지 적는다.
    if w >= 176.0 && h < 54.0 {
        let said = mark.map_or(0.0, |m| m.width(g).min(w * 0.42));
        let top = if ask.is_some() { mid - line_h } else { mid - size * 0.5 - 1.0 };
        crate::sidebar_map::with_fitted(g, &p.title, (right - said - 8.0 - left).max(0.0), size, false, 0, |g, fit| {
            for (line, _) in fit { g.draw_text(left, top, line, opts); }
        });
        if let Some(mark) = mark { mark.paint_at(g, right - said, top + size * 0.5 + 1.0, said); }
        if let Some(ask) = ask { ask_line(g, &ask.text, left, mid + 2.0, right - left, ask_opts); }
        return;
    }
    // 나란한 칸은 좁아 한 줄이면 이름이 몇 글자 만에 잘린다 — 자리가 있으면 두 줄로 편다.
    let status = if mark.is_some() { STATUS_H } else { 0.0 };
    let ask = ask.filter(|_| h >= 2.0 * line_h + status + 8.0);
    let told = status + if ask.is_some() { line_h } else { 0.0 };
    let lines = if h >= 2.0 * line_h + told + 8.0 { 2 } else { 1 };
    let below = crate::sidebar_map::with_fitted(g, &p.title, (right - left).max(0.0), size, false, lines, |g, fit| {
        let top = mid - (fit.len() as f32 * line_h + told) * 0.5;
        for (i, (line, _)) in fit.iter().enumerate() { g.draw_text(left, top + i as f32 * line_h, line, opts); }
        top + fit.len() as f32 * line_h
    });
    if let Some(ask) = ask { ask_line(g, &ask.text, left, below, right - left, ask_opts); }
    if let Some(mark) = mark { mark.paint_at(g, left, below + told - STATUS_H * 0.5 + 1.0, right - left); }
}

fn ask_line(g: &mut gpu::GpuRenderer, text: &str, x: f32, y: f32, room: f32, opts: gpu::DrawOpts) {
    crate::sidebar_map::with_fitted(g, text, room.max(0.0), opts.font_size, false, 0, |g, fit| {
        for (line, _) in fit { g.draw_text(x, y, line, opts); }
    });
}

/// 이름 아래 상태 줄이 먹는 높이.
const STATUS_H: f32 = 16.0;



#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waiting_cell_says_what_it_asks_and_for_how_long() {
        use crate::agent_state::{AgentState, WaitKind};
        let asking = |kind, reason: &str| Ask::of(&AgentState::Waiting { kind, reason: reason.into() }, None).map(|ask| ask.text);
        assert_eq!(asking(WaitKind::Question, "\n 테스트도 고칠까요?\n1. 응").as_deref(), Some("테스트도 고칠까요?"));
        assert_eq!(asking(WaitKind::Permission, "").as_deref(), Some("승인 대기"));
        assert_eq!(asking(WaitKind::Idle, "다음 지시"), None, "쉬는 칸은 묻는 것이 아니다");
        let row = serde_json::json!({"status": "waiting", "attention_kind": "question", "waiting_for": "어느 쪽?", "waiting_secs": 260});
        let person = |ask| Person { signal: Some(PaneSignal::Yours), ask, ..Default::default() };
        let waited = |row: &serde_json::Value| person(Ask::of_row(row)).activity().map(|(text, ..)| text);
        assert_eq!(waited(&row).as_deref(), Some("4분"));
        // 갓 물었거나 시간을 안 주는 이전 버전 기기는 낱말로 부른다.
        let old = serde_json::json!({"status": "waiting", "attention_kind": "question"});
        assert_eq!(waited(&old), None);
    }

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
    fn quiet_neighbours_share_one_line_and_the_seen_cell_needs_none() {
        let (left, top, low) = ((0.0, 0.0, 50.0, 100.0), (56.0, 0.0, 50.0, 47.0), (56.0, 53.0, 50.0, 47.0));
        let lines = |cur: usize| seam_lines(&[left, top, low].iter().enumerate().map(|(i, r)| (*r, i == cur)).collect::<Vec<_>>());
        assert_eq!(lines(9), [(53.0, 6.0, 1.0, 88.0), (62.0, 50.0, 38.0, 1.0)], "세로 한 줄과 오른쪽 둘 사이 한 줄");
        assert_eq!(lines(0), [(62.0, 50.0, 38.0, 1.0)]);
        assert_eq!(lines(1), [(53.0, 59.0, 1.0, 35.0)]);
        assert!(seam_lines(&[(left, false)]).is_empty());
    }

    #[test]
    fn a_folded_room_names_its_background_job() {
        let mut p = person(Some(PaneSignal::Behind), false, "가");
        p.behind = crate::agent_state::Behind::of(["배포 감시".to_string()].iter());
        assert!(p.mark().is_some() && !p.calls());
        assert!(person(None, false, "").mark().is_none(), "쉬는 셸은 할 말이 없다");
    }

    #[test]
    fn nothing_in_the_title_overlaps_at_any_width() {
        for w in [88.0, 112.0, 188.0, 228.0, 500.0] {
            for folds in [false, true] {
                let h = head((10.0, 0.0, w, 200.0), folds);
                assert!(h.fold.is_none_or(|f| f.0 >= 10.0 && f.0 + f.2 <= h.text_x && f.1 + f.3 <= SIDEBAR_TAB_H));
                assert!(h.text_x + 24.0 <= h.close.map_or(h.right, |c| c.0), "{w}: 글 자리가 없다");
                assert!(h.close.is_none_or(|c| c.0 + c.2 <= 10.0 + w && c.1 + c.3 <= SIDEBAR_TAB_H));
            }
        }
    }
}
