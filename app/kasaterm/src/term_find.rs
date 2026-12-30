//! 터미널 안 찾기(⌘F) — 칸 오른쪽 위의 작은 띠. 글 칸·한글 조합은 웹 칸 찾기(`web_find`)를 그대로 쓰고, 여기는 스크롤백
//! 검색과 그 자리로 가기, 표시만 맡는다.
//!
//! 새것(아래)에서 시작해 Enter 로 옛것(위)으로 간다 — 터미널에서 찾는 것은 대개 방금 지나간 줄이다. 검색은 뒤 스레드가
//! 하고, 그새 다른 말을 치면 앞의 것은 버린다.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kasa_pty::{FIND_MAX, FindHit, ViewerRevision};

use crate::{App, ImeFocus, UserEvent, WebAddrEdit, gpu, theme};

type Rect = (f32, f32, f32, f32);

/// 출력이 흐르는 칸은 이만큼마다 다시 찾는다.
const AGAIN: Duration = Duration::from_millis(400);
const BAR_W: f32 = 320.0;
pub(crate) const BAR_H: f32 = 34.0;
const INSET: f32 = 8.0;
const BTN: f32 = 24.0;

struct Done {
    ticket: u64,
    hits: Vec<FindHit>,
    revision: ViewerRevision,
}

pub(crate) struct TermFind {
    /// 바깥 칸과, 찾는 셸(그 칸의 지금 탭).
    pub(crate) outer: String,
    pid: String,
    /// 글자가 찾기 칸으로 가나. 터미널을 누르면 띠는 남고 글자만 터미널로 돌아간다.
    pub(crate) typing: bool,
    hits: Vec<FindHit>,
    /// 지금 보는 자리.
    at: Option<usize>,
    revision: Option<ViewerRevision>,
    searched: Instant,
    /// 마지막 검색의 번호 — 이보다 낮은 답은 버린다.
    ticket: Arc<AtomicU64>,
    inbox: Arc<Mutex<Option<Done>>>,
    waiting: bool,
    /// 새로 친 말이면 가장 가까운 자리로 간다. 출력이 흘러 다시 찾은 것이면 보던 자리에 머문다.
    jump: bool,
    buttons: Vec<(Button, Rect)>,
    bar: Option<Rect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button { Older, Newer, Close }

/// `line` 이하에서 가장 아래 자리. 없으면 맨 위 것.
fn nearest(hits: &[FindHit], line: i64) -> Option<usize> {
    (!hits.is_empty()).then(|| hits.iter().rposition(|hit| hit.line() <= line).unwrap_or(0))
}

fn step(at: Option<usize>, len: usize, older: bool) -> Option<usize> {
    if len == 0 { return None; }
    Some(match (at, older) {
        (None, _) => len - 1,
        (Some(i), true) => (i.min(len - 1) + len - 1) % len,
        (Some(i), false) => (i + 1) % len,
    })
}

impl App {
    /// ⌘F — 웹 칸이면 페이지 안에서, 터미널이면 스크롤백에서 찾는다. 이미 열렸으면 글 칸으로 돌아가 다 고른다.
    pub(crate) fn open_find(&mut self) {
        if let Some(pid) = self.active_web_pane() {
            self.begin_web_find(&pid);
            return;
        }
        let Some(outer) = self.ws.lock().unwrap().active_pane.clone() else { return };
        let pid = self.ws.lock().unwrap().active_tab_pid(&outer);
        if !self.pty.contains_key(&pid) || self.chat_view_showing(&outer) {
            return;
        }
        if let Some(find) = self.term_find.as_mut().filter(|find| find.pid == pid) {
            find.typing = true;
            if let Some(edit) = self.web_find.as_mut() {
                crate::lineedit::select_all(crate::webpane::WEB_FIND_FIELD, &edit.text, &mut edit.cursor);
            }
        } else {
            self.cancel_web_find();
            self.cancel_web_addr();
            crate::lineedit::forget(crate::webpane::WEB_FIND_FIELD);
            self.web_find = Some(WebAddrEdit { pane: outer.clone(), text: String::new(), cursor: 0 });
            self.term_find = Some(TermFind {
                outer, pid, typing: true, hits: Vec::new(), at: None, revision: None, searched: Instant::now(),
                ticket: Arc::default(), inbox: Arc::default(), waiting: false, jump: true, buttons: Vec::new(), bar: None,
            });
        }
        self.ime_retarget(ImeFocus::WebFind);
        self.redraw_find();
    }

    fn redraw_find(&mut self) {
        self.chrome_dirty = true;
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// 친 말로 다시 찾는다. `jump` 면 답이 왔을 때 가장 가까운 자리로 간다.
    pub(crate) fn term_find_run(&mut self, jump: bool) {
        let (Some(find), Some(edit)) = (self.term_find.as_mut(), self.web_find.as_ref()) else { return };
        let Some(session) = self.pty.get(&find.pid).cloned() else { return };
        let ticket = find.ticket.fetch_add(1, Ordering::AcqRel) + 1;
        find.searched = Instant::now();
        find.jump |= jump;
        if edit.text.is_empty() {
            (find.hits, find.at, find.waiting) = (Vec::new(), None, false);
            find.revision = Some(session.viewer_revision());
            return;
        }
        find.waiting = true;
        let (needle, latest, inbox, proxy) = (edit.text.clone(), find.ticket.clone(), find.inbox.clone(), self.proxy.clone());
        let _ = std::thread::Builder::new().name("kasa-find".into()).spawn(move || {
            let revision = session.viewer_revision();
            if let Some(hits) = session.find_text(&needle, || latest.load(Ordering::Acquire) != ticket) {
                *inbox.lock().unwrap() = Some(Done { ticket, hits, revision });
                let _ = proxy.send_event(UserEvent::Redraw);
            }
        });
    }

    /// Enter·⌘G — 옛것 쪽(위)으로, 되짚으면 새것 쪽으로.
    pub(crate) fn term_find_step(&mut self, older: bool) {
        let Some(find) = self.term_find.as_mut() else { return };
        find.at = step(find.at, find.hits.len(), older);
        self.term_find_show();
    }

    /// 지금 자리가 화면 밖이면 가운데쯤 오게 굴린다.
    fn term_find_show(&mut self) {
        let Some(find) = self.term_find.as_ref() else { return };
        if let (Some(hit), Some(session)) = (find.at.and_then(|i| find.hits.get(i)), self.pty.get(&find.pid)) {
            let (offset, history) = session.view_state();
            let rows = i64::from(session.size().1);
            let top = history as i64 - offset as i64;
            if hit.line() < top || hit.line() >= top + rows {
                session.scroll_to_abs((hit.line() - rows / 2).max(0));
            }
        }
        self.redraw_find();
    }

    /// 틱마다 — 온 답을 들이고, 칸이 사라졌거나 탭이 바뀌었으면 접고, 출력이 흘렀으면 다시 찾는다.
    pub(crate) fn term_find_tick(&mut self) {
        let Some(find) = self.term_find.as_mut() else { return };
        let gone = !self.pty.contains_key(&find.pid) || self.ws.lock().unwrap().active_tab_pid(&find.outer) != find.pid;
        if gone {
            self.cancel_web_find();
            return;
        }
        let arrived = find.inbox.lock().unwrap().take();
        if let Some(done) = arrived.filter(|done| done.ticket == find.ticket.load(Ordering::Acquire)) {
            // 다시 찾은 사이 옛 줄이 밀려 나갔을 수 있다 — 보던 자리는 줄 번호로 다시 찾는다.
            let seen = find.at.and_then(|i| find.hits.get(i)).map(FindHit::line);
            (find.hits, find.revision, find.waiting) = (done.hits, Some(done.revision), false);
            let jump = std::mem::take(&mut find.jump);
            let bottom = self.pty.get(&find.pid).map_or(0, |s| {
                let (offset, history) = s.view_state();
                history as i64 - offset as i64 + i64::from(s.size().1) - 1
            });
            find.at = nearest(&find.hits, seen.filter(|_| !jump).unwrap_or(bottom));
            if jump {
                self.term_find_show();
            }
            self.redraw_find();
            return;
        }
        let moved = !find.waiting && find.searched.elapsed() >= AGAIN
            && self.pty.get(&find.pid).is_some_and(|s| find.revision != Some(s.viewer_revision()));
        if moved {
            self.term_find_run(false);
        }
    }

    /// 지금 화면에 보이는 자리들 — (줄, 첫 칸, 칸 수, 색). 그 칸에 초점이 있을 때만 세운다.
    pub(crate) fn find_marks(&self) -> Vec<(u16, u16, u16, [u8; 4])> {
        let Some(find) = self.term_find.as_ref() else { return Vec::new() };
        if self.ws.lock().unwrap().active_pane.as_deref() != Some(find.outer.as_str()) {
            return Vec::new();
        }
        let Some(session) = self.pty.get(&find.pid) else { return Vec::new() };
        let (offset, history) = session.view_state();
        let top = history as i64 - offset as i64;
        let bottom = top + i64::from(session.size().1);
        let shift = self.pane_view_shift.get(&find.outer);
        let mut out = Vec::new();
        // 감긴 줄은 앞 조각이 화면 위에 있을 수 있다.
        let first = find.hits.partition_point(|hit| hit.spans.last().is_some_and(|span| span.0 < top));
        for (i, hit) in find.hits.iter().enumerate().skip(first).take_while(|(_, hit)| hit.line() < bottom) {
            let color = theme::with_alpha(if find.at == Some(i) { theme::attention() } else { theme::accent() },
                if find.at == Some(i) { 0x90 } else { 0x48 });
            for &(line, col, cells) in hit.spans.iter().filter(|span| span.0 >= top && span.0 < bottom) {
                let (row, col) = ((line - top) as usize, usize::from(col));
                let Some((row, col)) = shift.map_or(Some((row, col)), |shift| shift.display_pos(row, col)) else { continue };
                out.push((row as u16, col as u16, cells, color));
            }
        }
        out
    }

    /// 띠를 누른 것인가. 띠 밖이면 글자를 터미널로 돌려보내고 누름은 제 갈 길로 간다.
    pub(crate) fn term_find_press(&mut self, (x, y): (f32, f32)) -> bool {
        let inside = |r: Rect| x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3;
        let Some(find) = self.term_find.as_mut() else { return false };
        if !find.bar.is_some_and(inside) {
            find.typing = false;
            self.end_find_typing();
            return false;
        }
        let button = find.buttons.iter().find(|(_, r)| inside(*r)).map(|(button, _)| *button);
        match button {
            Some(Button::Close) => self.cancel_web_find(),
            Some(Button::Older) => self.term_find_step(true),
            Some(Button::Newer) => self.term_find_step(false),
            None => {
                find.typing = true;
                self.ime_retarget(ImeFocus::WebFind);
            }
        }
        self.redraw_find();
        true
    }
}

/// `bodies` 는 이 장에 그린 칸들의 본문 자리, `preedit` 는 조합 중인 글.
pub(crate) fn paint(g: &mut gpu::GpuRenderer, find: Option<&mut TermFind>, edit: Option<&WebAddrEdit>, preedit: &str,
    bodies: &[(String, Rect)], cursor: (f32, f32), caret_on: bool) {
    let (Some(find), Some(edit)) = (find, edit) else { return };
    find.buttons.clear();
    find.bar = None;
    let Some(&(_, (bx, by, bw, bh))) = bodies.iter().find(|(id, _)| *id == find.outer) else { return };
    let w = BAR_W.min(bw - INSET * 2.0);
    if w < 160.0 || bh < BAR_H + INSET * 2.0 {
        return;
    }
    let bar = (bx + bw - INSET - w, by + INSET, w, BAR_H);
    find.bar = Some(bar);
    crate::panel_rect_outlined(g, bar.0, bar.1, bar.2, bar.3, theme::radius_md(), theme::surface_active());
    let mid = bar.1 + BAR_H / 2.0;
    let mut right = bar.0 + bar.2 - 5.0;
    for (button, icon, tip) in [(Button::Close, "x", "찾기 닫기"), (Button::Newer, "chevron-down", "아래로"), (Button::Older, "chevron-up", "위로")] {
        right -= BTN;
        let r = (right, mid - BTN / 2.0, BTN, BTN);
        let hover = cursor.0 >= r.0 && cursor.0 < r.0 + r.2 && cursor.1 >= r.1 && cursor.1 < r.1 + r.3;
        if hover {
            g.round_rect_fill(r.0, r.1, r.2, r.3, theme::radius_sm(), theme::surface_hover());
            g.hover_pointer = true;
        }
        g.queue_icon(icon, r.0 + 5.0, r.1 + 5.0, 14.0, if hover { theme::text() } else { theme::text_dim() });
        g.icon_tip(r, crate::icon_tooltip::Tip::name(tip));
        find.buttons.push((button, r));
    }
    let count = if edit.text.is_empty() {
        String::new()
    } else if find.hits.is_empty() {
        if find.waiting { "…".into() } else { crate::native_strings::text("없음").into_owned() }
    } else {
        let total = if find.hits.len() >= FIND_MAX { format!("{FIND_MAX}+") } else { find.hits.len().to_string() };
        // 새것이 1 이다 — Enter 를 누를수록 옛것으로 간다.
        format!("{}/{total}", find.at.map_or(0, |i| find.hits.len() - i))
    };
    let count_w = g.measure_chrome_text(&count, 11.0, false);
    right -= count_w + 6.0;
    let ink = if find.hits.is_empty() && !find.waiting { theme::danger() } else { theme::text_dim() };
    g.draw_text(right, mid - 6.0, &count, gpu::DrawOpts { font_size: 11.0, color: ink, bold: false, italic: false });
    g.queue_icon("search", bar.0 + 10.0, mid - 7.0, 14.0, theme::text_dim());
    let (left, clip) = (bar.0 + 32.0, right - 6.0);
    if edit.text.is_empty() && preedit.is_empty() {
        let hint = crate::native_strings::text("찾기").into_owned();
        g.draw_text(left, mid - 7.0, &hint, gpu::DrawOpts { font_size: 12.5, color: theme::text_mute(), bold: false, italic: false });
    }
    let (mut head, tail) = crate::lineedit::split(&edit.text, edit.cursor);
    if find.typing {
        head.push_str(preedit);
    }
    let caret = g.measure_chrome_text(&head, 12.5, false);
    // 긴 글은 커서가 늘 보이게 왼쪽으로 민다.
    let x = left - (caret + 4.0 - (clip - left)).max(0.0);
    if let Some(range) = crate::lineedit::selection(crate::webpane::WEB_FIND_FIELD, edit.cursor, edit.text.chars().count()).filter(|_| find.typing && preedit.is_empty()) {
        crate::lineedit::paint_band(g, &edit.text, range, x, mid - 7.0, 12.5, false, clip);
    }
    g.draw_text_clipped(x, mid - 7.0, &format!("{head}{tail}"),
        gpu::DrawOpts { font_size: 12.5, color: theme::text(), bold: false, italic: false }, left, clip);
    if find.typing && caret_on {
        g.rect((x + caret).min(clip), mid - 8.0, 1.5, 16.0, theme::text());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: i64) -> FindHit {
        FindHit { spans: vec![(line, 0, 3)] }
    }

    #[test]
    fn it_starts_from_what_just_scrolled_by_and_walks_up() {
        let hits = [at(3), at(10), at(42)];
        assert_eq!(nearest(&hits, 40), Some(1), "화면 아래 끝보다 위에서 가장 가까운 것");
        assert_eq!(nearest(&hits, 1), Some(0));
        assert_eq!(nearest(&[], 40), None);
        assert_eq!(step(Some(1), 3, true), Some(0));
        assert_eq!(step(Some(0), 3, true), Some(2), "끝에서 돈다");
        assert_eq!(step(Some(2), 3, false), Some(0));
        assert_eq!(step(None, 3, true), Some(2));
        assert_eq!(step(Some(5), 0, true), None);
    }
}
