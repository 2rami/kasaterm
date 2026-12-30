//! 배치도 칸에 앉은 탭들을 한 장씩 넘겨 본다 — 폰 `HubCell` 과 같다. 칸 위에서 옆으로 쓸거나 아래 점을 누르면 넘어가고, 칸을 누르면
//! 보고 있던 탭이 열린다. 넘기는 것은 보기만 바꾼다. 원래 칸의 앞 탭은 그대로다.
use super::*;
use crate::chrome::slide::{SwipeTravel, NOTCH};
use crate::motion::Glide;
use crate::pane_signal::PaneSignal;
use crate::room_row::{Person, Seat};
use crate::sidebar_map::Mark;
use std::cell::RefCell;

type Rect = (f32, f32, f32, f32);

/// 탭 하나의 얼굴과 상태.
pub(crate) struct Sheet {
    pub id: String,
    pub person: Person,
    pub mark: Option<Mark>,
}

/// 손으로 넘긴 칸. 원래 칸의 앞 탭이 바뀌면 넘긴 것은 버리고 그 탭을 따라간다.
struct Turned {
    tab: String,
    front: String,
    from: String,
    forward: bool,
    /// 넘긴 수 — 움직임이 가라앉을 목표다.
    turns: u32,
}

/// 이번 장면에 그린, 탭이 여럿인 칸.
struct Spot {
    key: String,
    tabs: Vec<String>,
    /// 넘기지 않았을 때 서는 장과, 원래 칸의 앞 탭. 사람을 부르는 탭이 있으면 그 장이 먼저 선다.
    front: usize,
    real: usize,
    cell: Rect,
    dots: Rect,
}

#[derive(Default)]
pub(crate) struct TabPages {
    turned: HashMap<String, Turned>,
    spots: RefCell<Vec<Spot>>,
    travel: SwipeTravel,
}

/// 넘기지 않았을 때 서는 장 — 앞 탭이 조용한데 뒤 탭이 부르면 그 탭이다. 앞 탭의 얼굴이 뒤 탭의 말을 대신하면 누가 부르는지 틀린다.
pub(crate) fn first(sheets: &[Sheet], real: usize) -> usize {
    let calls = |s: &Sheet| matches!(s.person.signal, Some(PaneSignal::Yours | PaneSignal::Trouble));
    if calls(&sheets[real]) { real } else { sheets.iter().position(calls).unwrap_or(real) }
}

fn inside(r: Rect, at: (f32, f32)) -> bool {
    at.0 >= r.0 && at.0 < r.0 + r.2 && at.1 >= r.1 && at.1 < r.1 + r.3
}

impl TabPages {
    pub(crate) fn begin(&self) { self.spots.borrow_mut().clear(); }

    /// 그 칸에서 지금 보이는 탭의 자리.
    pub(crate) fn shown<'a>(&self, key: &str, tabs: impl Iterator<Item = &'a str>, front: usize) -> usize {
        let tabs: Vec<&str> = tabs.collect();
        self.turned.get(key)
            .filter(|t| tabs.get(front) == Some(&t.front.as_str()))
            .and_then(|t| tabs.iter().position(|tab| *tab == t.tab))
            .unwrap_or(front)
    }

    fn turn(&mut self, key: &str, step: isize) -> bool {
        let Some((tabs, front)) = self.spots.borrow().iter().find(|s| s.key == key).map(|s| (s.tabs.clone(), s.front)) else { return false };
        let at = self.shown(key, tabs.iter().map(String::as_str), front);
        let next = (at as isize + step).rem_euclid(tabs.len() as isize) as usize;
        let turns = self.turned.get(key).map_or(0, |t| t.turns) + 1;
        self.turned.insert(key.to_owned(), Turned {
            tab: tabs[next].clone(), front: tabs[front].clone(), from: tabs[at].clone(), forward: step > 0, turns,
        });
        true
    }

    pub(crate) fn dots_of(&self, key: &str) -> Option<Rect> {
        self.spots.borrow().iter().find(|s| s.key == key).map(|s| s.dots)
    }

    /// 칸에 서 있는 것이 앞 탭이 아니면 그 탭.
    pub(crate) fn peeked(&self, key: &str) -> Option<String> {
        let spots = self.spots.borrow();
        let spot = spots.iter().find(|s| s.key == key)?;
        let at = self.shown(key, spot.tabs.iter().map(String::as_str), spot.front);
        (at != spot.real).then(|| spot.tabs[at].clone())
    }

    /// 탭이 여럿인 칸 하나. `visible` 은 목록에 잘린 자리다.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint(&self, g: &mut gpu::GpuRenderer, glide: &Glide, key: &str, sheets: &[Sheet], real: usize, cell: Rect, visible: Rect, seat: Seat) {
        let front = first(sheets, real);
        let at = self.shown(key, sheets.iter().map(|s| s.id.as_str()), front);
        let turned = self.turned.get(key);
        // 넘기기 전에도 물어 두어야 첫 장부터 미끄러진다.
        let turns = turned.map_or(0, |t| t.turns) as f32;
        let gone = glide.scalar(&format!("page:{key}"), turns) - (turns - 1.0);
        let from = turned.filter(|t| t.tab == sheets[at].id && gone < 1.0)
            .and_then(|t| Some((sheets.iter().find(|s| s.id == t.from)?, if t.forward { 1.0 } else { -1.0 })));
        let (x, y, w, h) = cell;
        match from {
            None => crate::room_row::cell(g, cell, &sheets[at].person, sheets[at].mark.as_ref(), seat),
            Some((old, side)) => {
                let gone = gone.max(0.0);
                // 판과 테두리는 제자리다 — 같이 밀면 모난 판 모서리가 둥근 테두리 밖으로 나온다.
                if let Some(plate) = crate::room_row::plate(&sheets[at].person, seat) { g.round_rect_fill(x, y, w, h, crate::room_row::radius(h), plate); }
                g.push_clip(x + 1.0, y, w - 2.0, h);
                for (sheet, shift) in [(old, -side * w * gone), (&sheets[at], side * w * (1.0 - gone))] {
                    crate::room_row::cell(g, (x + shift, y, w, h), &sheet.person, sheet.mark.as_ref(), Seat { sliding: true, ..seat });
                }
                g.pop_clip();
                crate::room_row::frame(g, cell, seat, theme::rooms_bg());
            }
        }
        let dots = dots(g, cell, sheets, at);
        self.spots.borrow_mut().push(Spot { key: key.to_owned(), tabs: sheets.iter().map(|s| s.id.clone()).collect(), front, real, cell: visible, dots });
    }
}

/// 칸 아래 가운데의 점 — 몇 장 가운데 몇째인지. 사람을 부르거나 끝난 탭의 점은 그 색이라, 안 보이는 장이 불러도 어느 쪽인지 안다. 누를 자리를 돌려준다.
fn dots(g: &mut gpu::GpuRenderer, (x, y, w, h): Rect, sheets: &[Sheet], at: usize) -> Rect {
    const LONG: f32 = 8.0;
    const DOT: f32 = 4.0;
    const GAP: f32 = 3.5;
    let shown = sheets.len().min(((w - 12.0 - LONG) / (DOT + GAP)).max(0.0) as usize + 1);
    let total = LONG + (shown - 1) as f32 * (DOT + GAP);
    let (mut dx, dy) = (x + (w - total) * 0.5, y + h - DOT - 3.0);
    let area = (dx - 10.0, dy - 5.0, total + 20.0, DOT + 8.0);
    let first = (at + 1).saturating_sub(shown);
    for (i, sheet) in sheets.iter().enumerate().skip(first).take(shown) {
        let wide = if i == at { LONG } else { DOT };
        let tone = sheet.person.signal.filter(|s| matches!(s, PaneSignal::Yours | PaneSignal::Trouble | PaneSignal::Done)).map(PaneSignal::tone);
        let ink = match tone {
            Some(tone) => tone,
            None => theme::with_alpha(theme::text(), if i == at { 0xe0 } else { 0x66 }),
        };
        g.round_rect_fill(dx, dy, wide, DOT, DOT * 0.5, ink);
        dx += wide + GAP;
    }
    area
}

impl App {
    /// 앞에 안 나온 탭의 얼굴과 상태. 칸의 상태(`pane_activity`)는 앞 탭 것만 모이므로 판정 허브에 탭마다 묻는다.
    pub(crate) fn hidden_tab(&self, tab: &str, who: Option<&str>, label: &str, quiet: bool) -> Person {
        let sample = crate::sidebar_pulse::fixture_on().then(|| (self.row_student(tab), self.agent_state(tab)));
        let seen = self.collab.hub.resolved(tab);
        let since = seen.as_ref().map(|s| s.since);
        let (who, title, state) = match sample {
            Some((row, state)) => (row.who, row.title, state),
            None => {
                let named = if who.is_some() { crate::sidebar_pulse::row_title(label, "터미널") } else if label.trim().is_empty() { "터미널".into() } else { label.to_owned() };
                (who.unwrap_or_default().to_owned(), named, seen.as_ref().map(|s| s.state.clone()).unwrap_or_default())
            }
        };
        let question = seen.as_ref().and_then(|s| s.questions.first());
        let (busy, waiting) = (state.is_busy(), state.needs_you() || question.is_some());
        let behind = seen.as_ref().is_some_and(|s| s.bg_active);
        Person {
            who,
            agent: self.tab_harness(tab),
            pane: tab.to_owned(),
            icon: "terminal",
            title,
            busy,
            secs: since.filter(|_| busy).map(|at| at.elapsed().as_secs()),
            signal: PaneSignal::of(crate::pane_signal::Facts {
                waiting,
                compacting: matches!(state, crate::agent_state::AgentState::Compacting),
                compact_pct: None,
                busy,
                error: matches!(state, crate::agent_state::AgentState::Error { .. }),
                done: self.unread_panes.contains(tab),
                behind,
            }),
            quiet,
            ask: crate::room_row::Ask::of(&state, since)
                .or_else(|| question.map(|q| crate::room_row::Ask { text: q.prompt.clone(), secs: None }))
                .map(crate::sidebar_pulse::fixture_ask),
            running_behind: behind,
            behind: seen.and_then(|s| s.behind),
        }
    }

    /// 탭이 여럿인 칸 위에서 옆으로 쓸면 그 칸이 넘어간다. 아니면 `false` — 옆 기기로 넘기는 몫이다.
    pub(crate) fn turn_cell_tab(&mut self, delta: &winit::event::MouseScrollDelta, started: bool) -> bool {
        use winit::event::MouseScrollDelta;
        if self.lite || self.tabs_on_top || self.activity.on { return false; }
        let at = self.cursor_px;
        let pages = &mut self.info.navigation.pages;
        let Some(key) = pages.spots.borrow().iter().find(|s| inside(s.cell, at)).map(|s| s.key.clone()) else { return false };
        let by = match delta {
            MouseScrollDelta::PixelDelta(p) => (p.x as f32, p.y as f32),
            MouseScrollDelta::LineDelta(x, y) => {
                let sideways = if self.modifiers.shift_key() && *x == 0.0 { *y } else { *x };
                if sideways == 0.0 { return false; }
                (sideways * NOTCH, 0.0)
            }
        };
        let Some(crossed) = pages.travel.add(by, started, Instant::now()) else { return false };
        if let Some(right) = crossed {
            pages.turn(&key, if right { -1 } else { 1 });
            self.chrome_dirty = true;
        }
        true
    }

    /// 칸 아래 점을 누르면 다음 장. 옆으로 굴릴 수 없는 마우스의 길이다.
    pub(crate) fn tab_dots_click(&mut self, at: (f32, f32)) -> bool {
        if self.lite || self.tabs_on_top || self.activity.on { return false; }
        let pages = &mut self.info.navigation.pages;
        let Some(key) = pages.spots.borrow().iter().find(|s| inside(s.dots, at) && inside(s.cell, at)).map(|s| s.key.clone()) else { return false };
        self.chrome_dirty = true;
        pages.turn(&key, 1)
    }

    /// 배치도 칸을 눌렀다 — 넘겨 보던 탭이 있으면 그 탭을 앞에 세워 연다.
    pub(crate) fn open_cell(&mut self, pane: &str) -> bool {
        let Some(tab) = self.info.navigation.pages.peeked(pane) else { return self.focus_pane(pane) };
        // 셸이 없는 탭(그림·문서·웹)은 번호로 부른다.
        let Some(index) = tab.strip_prefix(NO_SHELL).and_then(|n| n.parse::<usize>().ok()) else { return self.focus_surface(&tab) };
        let opened = self.focus_pane(pane);
        if let Some(cell) = self.ws.lock().unwrap().panes.get_mut(pane).filter(|cell| index < cell.tabs.len()) {
            cell.active_tab = index;
            cell.dirty = true;
        }
        opened
    }
}

/// 셸이 없는 탭의 이름 앞머리.
pub(crate) const NO_SHELL: &str = "tab:";

#[cfg(test)]
mod tests {
    use super::*;

    fn pages(tabs: &[&str], front: usize) -> TabPages {
        let pages = TabPages::default();
        pages.spots.borrow_mut().push(Spot { key: "%1".into(), tabs: tabs.iter().map(|t| t.to_string()).collect(), front, real: front, cell: (0.0, 0.0, 100.0, 48.0), dots: (40.0, 36.0, 20.0, 12.0) });
        pages
    }

    #[test]
    fn turning_wraps_around_and_only_changes_what_is_shown() {
        let mut p = pages(&["%1", "%2", "%3"], 0);
        assert_eq!(p.peeked("%1"), None);
        p.turn("%1", 1);
        assert_eq!(p.peeked("%1").as_deref(), Some("%2"));
        p.turn("%1", -1);
        assert_eq!(p.peeked("%1"), None, "back at the front tab there is nothing special to open");
        p.turn("%1", -1);
        assert_eq!(p.peeked("%1").as_deref(), Some("%3"));
    }

    #[test]
    fn a_calling_tab_behind_a_quiet_one_comes_first() {
        let sheet = |signal| Sheet { id: String::new(), person: Person { signal, ..Default::default() }, mark: None };
        let (quiet, asks, failed) = (None, Some(PaneSignal::Yours), Some(PaneSignal::Trouble));
        assert_eq!(first(&[sheet(quiet), sheet(Some(PaneSignal::Done)), sheet(asks)], 0), 2);
        assert_eq!(first(&[sheet(quiet), sheet(quiet)], 1), 1);
        assert_eq!(first(&[sheet(asks), sheet(failed)], 1), 1, "the front tab speaks for itself");
    }

    #[test]
    fn a_new_front_tab_or_a_closed_one_puts_the_cell_back() {
        let mut p = pages(&["%1", "%2", "%3"], 0);
        p.turn("%1", 1);
        let shown = |tabs: &[&str], front: usize| p.shown("%1", tabs.iter().copied(), front);
        assert_eq!(shown(&["%1", "%2", "%3"], 0), 1);
        assert_eq!(shown(&["%1", "%2", "%3"], 2), 2, "the source moved to another tab");
        assert_eq!(shown(&["%1", "%3"], 0), 0, "the tab being looked at is gone");
    }
}
