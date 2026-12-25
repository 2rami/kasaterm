//! 명령 팔레트 — ⇧⌘P 는 앱의 모든 동작, ⌘P 는 모든 기기의 방과 칸. 치면 걸러지고 Enter 로 고른다. `>` 로 시작하면 ⌘P 에서도
//! 동작을 찾는다. 글 칸과 한글 조합은 찾기(`web_find`)를 그대로 쓴다.

use winit::event_loop::ActiveEventLoop;

use crate::sidebar_navigation::activity::{Goto, Place};
use crate::{App, ImeFocus, WebAddrEdit, app_actions, gpu, theme};

type Rect = (f32, f32, f32, f32);

const W: f32 = 580.0;
const FIELD_H: f32 = 46.0;
const ROW_H: f32 = 38.0;
const ROWS: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode { Commands, Places }

#[derive(Clone, Debug)]
pub(crate) enum Go {
    Action(&'static str),
    Room(usize),
    RemoteRoom { label: String, window: Option<u64>, room: String },
    Pane(Goto),
}

struct Item {
    title: String,
    sub: String,
    key: String,
    /// 거르기에 쓰는 글(`fold` 를 지난 것) — 제목과, 제목 밖의 것까지.
    head: String,
    hay: String,
    place: Option<Place>,
    icon: &'static str,
    go: Go,
}

pub(crate) struct Palette {
    mode: Mode,
    commands: Vec<Item>,
    places: Vec<Item>,
    /// 지금 줄을 거른 말 — 같은 말이면 고른 줄을 지킨다.
    asked: Option<String>,
    /// 걸러진 줄 — (동작 목록인가, 그 안 번호).
    shown: Vec<(bool, usize)>,
    at: usize,
    first: usize,
    panel: Option<Rect>,
    rows: Vec<(usize, Rect)>,
    wheel: f32,
}

/// 띄어쓰기·대소문자를 가리지 않고 한글은 자모로 푼다 — 조합하는 중의 「ㅋ」·「카」가 「칸」의 앞부분으로 맞는다.
fn fold(text: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    text.nfkd().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect()
}

fn in_order(needle: &str, hay: &str) -> bool {
    let mut chars = hay.chars();
    needle.chars().all(|n| chars.any(|c| c == n))
}

/// 얼마나 잘 맞나 — 작을수록 앞. 낱말마다 다 맞아야 한다.
fn rank(query: &str, head: &str, hay: &str) -> Option<u8> {
    let whole = fold(query);
    if whole.is_empty() || head.starts_with(&whole) {
        return Some(0);
    }
    if head.contains(&whole) {
        return Some(1);
    }
    let words: Vec<String> = query.split_whitespace().map(fold).collect();
    if words.iter().all(|word| hay.contains(word.as_str())) {
        return Some(2);
    }
    (whole.is_ascii() && whole.len() > 1 && in_order(&whole, hay)).then_some(3)
}

fn pick(items: &[Item], query: &str) -> Vec<usize> {
    let mut hits: Vec<(u8, usize)> = items.iter().enumerate().filter_map(|(i, item)| rank(query, &item.head, &item.hay).map(|r| (r, i))).collect();
    hits.sort();
    hits.into_iter().map(|(_, i)| i).collect()
}

fn item(title: String, sub: String, more: &str, icon: &'static str, go: Go) -> Item {
    let head = fold(&title);
    let hay = fold(&format!("{title} {sub} {more}"));
    Item { title, sub, key: String::new(), head, hay, place: None, icon, go }
}

impl App {
    pub(crate) fn toggle_palette(&mut self, mode: Mode) {
        if self.palette.as_ref().is_some_and(|palette| palette.mode == mode) {
            self.cancel_web_find();
            return;
        }
        if self.lite {
            return;
        }
        self.cancel_web_find();
        self.cancel_web_addr();
        crate::lineedit::forget(crate::webpane::WEB_FIND_FIELD);
        let commands = app_actions::ACTIONS.iter().filter(|action| action.offered() && !action.id.starts_with("palette.")).map(|action| {
            let label = crate::native_strings::text(action.label).into_owned();
            let group = app_actions::Group::ALL.iter().find(|(group, _)| *group == action.group).map_or("", |(_, label)| label);
            let mut item = item(label, crate::native_strings::text(group).into_owned(), &format!("{} {}", action.label, action.id), "chevron-right", Go::Action(action.id));
            item.key = app_actions::chord(action.id).map(|chord| chord.label(cfg!(target_os = "macos"))).unwrap_or_default();
            item
        }).collect();
        let mut places: Vec<Item> = self.places().into_iter().map(|place| {
            let mut it = item(place.student.title.clone(), place.place(), &place.student.who, place.icon, Go::Pane(place.goto.clone()));
            it.place = Some(place);
            it
        }).collect();
        for window in self.local_room_navigation() {
            let (name, path) = self.window_labels.get(window).cloned().unwrap_or_default();
            places.push(item(name, path, "방 room", "folder", Go::Room(window)));
        }
        for (label, window, room) in self.remote_room_navigation() {
            let device = crate::render::pane_identity::device_name(&label).to_string();
            let name = room.split(" · ").next().unwrap_or(&room).to_string();
            places.push(item(name, device, "방 room", "folder", Go::RemoteRoom { label, window, room }));
        }
        self.web_find = Some(WebAddrEdit { pane: String::new(), text: String::new(), cursor: 0 });
        self.palette = Some(Palette { mode, commands, places, asked: None, shown: Vec::new(), at: 0, first: 0, panel: None, rows: Vec::new(), wheel: 0.0 });
        self.palette_filter();
        self.ime_retarget(ImeFocus::WebFind);
        self.sync_web_hosts();
        self.redraw_palette();
    }

    fn redraw_palette(&mut self) {
        self.chrome_dirty = true;
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// 조합하는 중인 글자까지 넣어 거른다. 확정만 됐을 뿐 같은 말이면 그대로 둔다 — Enter 가 조합을 확정하며 고른 줄을 맨 위로
    /// 되돌리면 고른 것과 다른 동작이 돈다.
    pub(crate) fn palette_filter(&mut self) {
        let (Some(palette), Some(edit)) = (self.palette.as_mut(), self.web_find.as_ref()) else { return };
        let (mut typed, tail) = crate::lineedit::split(&edit.text, edit.cursor);
        if self.in_preedit {
            typed.push_str(&self.preedit);
        }
        typed.push_str(&tail);
        if palette.asked.as_ref() == Some(&typed) {
            return;
        }
        let query = typed.trim_start();
        let (commands, query) = match query.strip_prefix('>') {
            Some(rest) => (true, rest),
            None => (palette.mode == Mode::Commands, query),
        };
        palette.shown = pick(if commands { &palette.commands } else { &palette.places }, query).into_iter().map(|i| (commands, i)).collect();
        (palette.at, palette.first) = (0, 0);
        palette.asked = Some(typed);
    }

    pub(crate) fn palette_step(&mut self, by: isize) {
        self.palette_filter();
        let Some(palette) = self.palette.as_mut().filter(|palette| !palette.shown.is_empty()) else { return };
        palette.at = (palette.at as isize + by).rem_euclid(palette.shown.len() as isize) as usize;
        palette.first = palette.first.min(palette.at).max((palette.at + 1).saturating_sub(ROWS));
        self.redraw_palette();
    }

    /// 고른 것을 적어 두고 닫는다 — 동작은 이벤트 루프가 있어야 해서 다음 차례(`palette_tick`)에 돈다.
    pub(crate) fn palette_choose(&mut self) {
        self.palette_filter();
        let Some(palette) = self.palette.as_ref() else { return };
        let go = palette.shown.get(palette.at).map(|(commands, i)| if *commands { &palette.commands[*i] } else { &palette.places[*i] }.go.clone());
        if go.is_some() {
            self.palette_pick = go;
            self.cancel_web_find();
        }
    }

    pub(crate) fn palette_tick(&mut self, event_loop: &ActiveEventLoop) {
        match self.palette_pick.take() {
            None => return,
            Some(Go::Action(id)) => self.run_app_action(event_loop, id),
            Some(Go::Room(window)) => self.goto_room(window),
            Some(Go::RemoteRoom { label, window, room }) => {
                if let Err(error) = self.open_remote_room(&label, window, &room, None) {
                    self.set_toast(format!("방을 열 수 없음: {error}"));
                }
            }
            Some(Go::Pane(goto)) => self.go_to(&goto),
        }
        self.redraw_palette();
    }

    /// 팔레트가 떠 있으면 누름은 모두 팔레트 몫이다 — 줄이면 고르고, 판 밖이면 닫는다.
    pub(crate) fn palette_press(&mut self, (x, y): (f32, f32)) -> bool {
        let Some(palette) = self.palette.as_mut() else { return false };
        let inside = |r: Rect| x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3;
        let row = palette.rows.iter().find(|(_, r)| inside(*r)).map(|(at, _)| *at);
        match row {
            Some(at) => {
                palette.at = at;
                self.palette_choose();
            }
            None if !palette.panel.is_some_and(inside) => self.cancel_web_find(),
            None => {}
        }
        self.redraw_palette();
        true
    }

    pub(crate) fn palette_wheel(&mut self, dy: f32) -> bool {
        let Some(palette) = self.palette.as_mut() else { return false };
        palette.wheel += dy;
        let steps = (palette.wheel / ROW_H).trunc();
        if steps != 0.0 {
            palette.wheel -= steps * ROW_H;
            palette.first = (palette.first as f32 - steps).clamp(0.0, palette.shown.len().saturating_sub(ROWS) as f32) as usize;
            // 안 보이는 줄이 Enter 로 돌지 않게, 고른 줄을 보이는 데로 데려온다.
            palette.at = palette.at.clamp(palette.first, palette.first + ROWS - 1).min(palette.shown.len().saturating_sub(1));
            self.redraw_palette();
        }
        true
    }

    pub(crate) fn palette_hover(&mut self, (x, y): (f32, f32)) -> bool {
        let Some(palette) = self.palette.as_mut() else { return false };
        if let Some(at) = palette.rows.iter().find(|(_, r)| x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3).map(|(at, _)| *at) {
            if palette.at != at {
                palette.at = at;
                self.redraw_palette();
            }
        }
        true
    }
}

pub(crate) fn paint(g: &mut gpu::GpuRenderer, palette: Option<&mut Palette>, edit: Option<&WebAddrEdit>, preedit: &str, win: (f32, f32), caret_on: bool) {
    let (Some(palette), Some(edit)) = (palette, edit) else { return };
    palette.rows.clear();
    let w = W.min(win.0 - 48.0).max(240.0);
    let rows = palette.shown.len().clamp(1, ROWS);
    let h = FIELD_H + rows as f32 * ROW_H + 8.0;
    let (x, y) = (((win.0 - w) / 2.0).round(), (win.1 * 0.14).max(crate::title_h() + 12.0).min((win.1 - h - 12.0).max(8.0)).round());
    palette.panel = Some((x, y, w, h));
    crate::panel_rect_outlined(g, x, y, w, h, theme::radius_md(), theme::surface_active());
    g.queue_icon("search", x + 16.0, y + 15.0, 16.0, theme::text_dim());
    let (left, right) = (x + 42.0, x + w - 16.0);
    let line = y + 14.0;
    if edit.text.is_empty() && preedit.is_empty() {
        let hint = crate::native_strings::text(if palette.mode == Mode::Commands { "무엇을 할까요" } else { "어디로 갈까요 — > 로 시작하면 동작" }).into_owned();
        g.draw_text(left, line, &hint, gpu::DrawOpts { font_size: 15.0, color: theme::text_mute(), bold: false, italic: false });
    }
    let (mut head, tail) = crate::lineedit::split(&edit.text, edit.cursor);
    head.push_str(preedit);
    let caret = g.measure_chrome_text(&head, 15.0, false);
    if let Some(range) = crate::lineedit::selection(crate::webpane::WEB_FIND_FIELD, edit.cursor, edit.text.chars().count()).filter(|_| preedit.is_empty()) {
        crate::lineedit::paint_band(g, &edit.text, range, left, line, 15.0, false, right);
    }
    g.draw_text_clipped(left, line, &format!("{head}{tail}"), gpu::DrawOpts { font_size: 15.0, color: theme::text(), bold: false, italic: false }, left, right);
    if caret_on {
        g.rect((left + caret).min(right), line - 1.0, 1.5, 19.0, theme::text());
    }
    g.rect(x + 1.0, y + FIELD_H - 1.0, w - 2.0, 1.0, theme::border());
    if palette.shown.is_empty() {
        let none = crate::native_strings::text("맞는 것이 없어요").into_owned();
        g.draw_text(left, y + FIELD_H + 15.0, &none, gpu::DrawOpts { font_size: 12.5, color: theme::text_mute(), bold: false, italic: false });
        return;
    }
    let phase = crate::sprites::anim_phase_secs();
    for (k, &(commands, i)) in palette.shown.iter().enumerate().skip(palette.first).take(ROWS) {
        let item = if commands { &palette.commands[i] } else { &palette.places[i] };
        let row = (x + 6.0, y + FIELD_H + 4.0 + (k - palette.first) as f32 * ROW_H, w - 12.0, ROW_H);
        if k == palette.at {
            g.round_rect_fill(row.0, row.1, row.2, row.3, theme::radius_sm(), theme::with_alpha(theme::accent(), 0x38));
        }
        g.hover_pointer |= k == palette.at;
        let (ix, iy) = (row.0 + 9.0, row.1 + (ROW_H - 22.0) / 2.0);
        let drawn = item.place.as_ref().is_some_and(|place| place.paint_face(g, ix, iy, 22.0, phase));
        if !drawn {
            g.queue_icon(item.icon, ix + 3.0, iy + 3.0, 16.0, theme::text_dim());
        }
        let mut end = row.0 + row.2 - 12.0;
        if !item.key.is_empty() {
            let kw = g.measure_chrome_text(&item.key, 12.0, false);
            end -= kw;
            g.draw_text(end, row.1 + 12.0, &item.key, gpu::DrawOpts { font_size: 12.0, color: theme::text_dim(), bold: false, italic: false });
            end -= 12.0;
        }
        let tx = ix + 32.0;
        let title = crate::info::fit_text(g, &item.title, (end - tx).max(0.0), 13.0, false);
        g.draw_text(tx, row.1 + 11.5, &title, gpu::DrawOpts { font_size: 13.0, color: theme::text(), bold: false, italic: false });
        let used = g.measure_chrome_text(&title, 13.0, false) + 10.0;
        if !item.sub.is_empty() && end - tx - used > 40.0 {
            let sub = crate::info::fit_text(g, &item.sub, end - tx - used, 11.5, false);
            g.draw_text(tx + used, row.1 + 12.5, &sub, gpu::DrawOpts { font_size: 11.5, color: theme::text_mute(), bold: false, italic: false });
        }
        palette.rows.push((k, row));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(title: &str, more: &str) -> Item {
        item(title.into(), String::new(), more, "x", Go::Room(0))
    }

    #[test]
    fn typing_ranks_the_start_of_a_name_first_and_forgives_spacing() {
        let items = [named("칸 닫기", "Close Pane"), named("닫은 것 다시 열기", "Undo Close"), named("탭 닫기", "Close Tab"), named("사이드바", "Sidebar view.sidebar")];
        assert_eq!(pick(&items, ""), [0, 1, 2, 3]);
        assert_eq!(pick(&items, "닫"), [1, 0, 2], "이름이 그 말로 시작하는 것이 먼저");
        assert_eq!(pick(&items, "칸닫기"), [0]);
        assert_eq!(pick(&items, "close tab"), [2], "영어 이름으로도 찾고 낱말 차례를 안 따진다");
        assert_eq!(pick(&items, "sdbr"), [3]);
        assert!(pick(&items, "없는말").is_empty());
        for composing in ["ㅋ", "카", "칸"] {
            assert_eq!(pick(&items, composing)[0], 0, "조합하는 중에도 같은 줄이 남는다: {composing}");
        }
    }
}
