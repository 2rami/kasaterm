//! 셸의 Tab 완성 목록. 후보는 셸(zsh)이 아는 그대로 받고(`shell_edit/complete.zsh`), 여기는 커서 곁에 펴고 치는 대로 좁히고
//! 고른 번호를 돌려준다. 거울 칸이면 원본 기기의 셸이 준다. 목록을 줄 줄 모르는 셸에서는 Tab 을 그대로 보낸다.

use std::collections::HashMap;

use kasa_pty::{ShellCandidate, ShellCompletion};
use winit::event::KeyEvent;
use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::{gpu, theme, App};

type Rect = (f32, f32, f32, f32);

const ROW_H: f32 = 28.0;
const ROWS: usize = 9;
const PAD: f32 = 5.0;
const W_MIN: f32 = 200.0;
const W_MAX: f32 = 560.0;
const WORD_MAX: f32 = 300.0;
const ABOUT_MAX: f32 = 300.0;
const GAP: f32 = 18.0;
const SIZE: f32 = 13.0;
const ABOUT_SIZE: f32 = 11.5;

#[derive(Default)]
pub(crate) struct ShellMenus {
    ticket: u64,
    /// 물어 둔 칸 — 답을 기다린다.
    asked: Option<String>,
    menu: Option<Menu>,
}

struct Menu {
    surface: String,
    found: ShellCompletion,
    /// 물은 뒤에 더 친 글.
    typed: String,
    /// 좁혀 세운 줄 — `found.rows` 의 번호.
    shown: Vec<usize>,
    at: usize,
    first: usize,
    wide: f32,
    /// 가장 긴 낱말 — 설명이 이 뒤에서 한 줄로 선다.
    word_wide: f32,
    panel: Option<Rect>,
    hits: Vec<(usize, Rect)>,
    wheel: f32,
}

/// 커서 칸의 자리와 크기, 그 칸의 몸통.
pub(crate) struct Anchor {
    pub cell: (f32, f32),
    pub size: (f32, f32),
    pub body: Rect,
}

/// 얼마나 잘 맞나 — 작을수록 앞.
fn fits(part: &str, word: &str) -> Option<u8> {
    if word.starts_with(part) { return Some(0); }
    let (part, word) = (part.to_lowercase(), word.to_lowercase());
    if word.starts_with(&part) { return Some(1); }
    if word.contains(&part) { return Some(2); }
    let mut chars = word.chars();
    part.chars().all(|want| chars.any(|c| c == want)).then_some(3)
}

/// 쓰던 차례 → 이름 차례. 셸이 차례를 정해 준 묶음(최근 브랜치 등)은 이름으로 다시 세우지 않는다.
fn arrange(rows: &mut [ShellCandidate], used: &HashMap<String, usize>) {
    rows.sort_by_cached_key(|row| (used.get(&row.word).copied().unwrap_or(usize::MAX), if row.sorted { row.word.to_lowercase() } else { String::new() }));
}

fn narrow(rows: &[ShellCandidate], typed: &str) -> Vec<usize> {
    let mut hits: Vec<(u8, usize)> = rows.iter().enumerate().filter_map(|(i, row)| fits(&format!("{}{typed}", row.part), &row.word).map(|rank| (rank, i))).collect();
    hits.sort_unstable();
    hits.into_iter().map(|(_, i)| i).collect()
}

/// 물은 뒤로 이어 친 글. 낱말을 벗어났거나 앞글이 바뀌었으면 낡은 목록이다.
fn typed_since<'a>(asked: &str, now: &'a str) -> Option<&'a str> {
    now.strip_prefix(asked).filter(|typed| !typed.contains(|c: char| c.is_whitespace() || "/=;|&<>()".contains(c)))
}

impl Menu {
    fn step(&mut self, by: isize) {
        self.at = (self.at as isize + by).rem_euclid(self.shown.len().max(1) as isize) as usize;
        self.first = self.first.min(self.at).max((self.at + 1).saturating_sub(ROWS));
    }

    fn page(&mut self, by: isize) {
        self.at = self.at.saturating_add_signed(by).min(self.shown.len().saturating_sub(1));
        self.step(0);
    }
}

impl App {
    fn redraw_shell_menu(&mut self) {
        self.chrome_dirty = true;
        if let Some(window) = &self.window { window.request_redraw(); }
    }

    pub(crate) fn shell_menu_open(&self) -> bool {
        self.shell_menus.menu.is_some()
    }

    pub(crate) fn close_shell_menu(&mut self) {
        if self.shell_menus.menu.take().is_some() { self.redraw_shell_menu(); }
    }

    fn ask_shell_completion(&mut self, surface: &str, before: &str, again: &str) {
        self.shell_menus.ticket += 1;
        self.shell_menus.asked = Some(surface.to_owned());
        self.send_bytes_to_surface(Some(surface), format!("{before}\x1b[9002~{}{again}\x1b[201~", self.shell_menus.ticket).as_bytes());
    }

    /// 목록이 떠 있으면 고르는 키를, 아니면 셸 입력줄의 Tab 을 받는다.
    pub(crate) fn shell_menu_key(&mut self, event: &KeyEvent) -> bool {
        let plain = self.modifiers.is_empty();
        if let Some(menu) = self.shell_menus.menu.as_mut().filter(|_| self.preedit.is_empty()) {
            let Key::Named(key) = &event.logical_key else { return false };
            match key {
                NamedKey::ArrowDown if plain => menu.step(1),
                NamedKey::ArrowUp if plain => menu.step(-1),
                NamedKey::Tab if self.modifiers == ModifiersState::SHIFT => menu.step(-1),
                NamedKey::PageDown if plain => menu.page(ROWS as isize),
                NamedKey::PageUp if plain => menu.page(-(ROWS as isize)),
                NamedKey::Tab | NamedKey::Enter if plain => {
                    if !event.repeat { self.choose_shell_completion(); }
                    return true;
                }
                NamedKey::Escape if plain => self.shell_menus.menu = None,
                NamedKey::Backspace | NamedKey::Space | NamedKey::Shift | NamedKey::Control | NamedKey::Alt | NamedKey::Super => return false,
                _ => {
                    self.close_shell_menu();
                    return false;
                }
            }
            self.redraw_shell_menu();
            return true;
        }
        if !plain || event.logical_key != Key::Named(NamedKey::Tab) { return false; }
        let Some(surface) = self.active_shell_editor().filter(|id| self.pty.get(id).is_some_and(|pty| pty.shell_completes())) else { return false };
        // 입력줄을 화면에서 못 읽으면 좁히지도 거두지도 못한다.
        if self.selection.is_some() || self.shell_editor_has_selection() || self.shell_prompt_grid(&surface).is_none() { return false; }
        let before = self.hangul.flush().unwrap_or_default();
        self.preedit.clear();
        self.in_preedit = false;
        self.input_buf.clear();
        self.follow_live_tail_now();
        self.ask_shell_completion(&surface, &before, "");
        true
    }

    fn choose_shell_completion(&mut self) {
        let Some(menu) = self.shell_menus.menu.take() else { return };
        if let Some(row) = menu.shown.get(menu.at).map(|&i| &menu.found.rows[i]) {
            let typed: String = menu.typed.bytes().map(|b| format!("{b:02x}")).collect();
            self.send_bytes_to_surface(Some(&menu.surface), format!("\x1b[9003~{};{typed}\x1b[201~", row.id).as_bytes());
            self.input_buf.clear();
        }
        self.redraw_shell_menu();
    }

    /// 그리기 전에 한 번 — 온 답을 펴고, 입력줄이 바뀐 만큼 좁히거나 거둔다.
    pub(crate) fn sync_shell_menu(&mut self) {
        let active = self.target_surface();
        if let Some(surface) = self.shell_menus.asked.clone() {
            let answer = self.pty.get(&surface).and_then(|pty| pty.take_shell_completion()).filter(|found| found.ticket == self.shell_menus.ticket);
            if let Some(mut found) = answer {
                self.shell_menus.asked = None;
                self.shell_menus.menu = None;
                if !found.rows.is_empty() && active.as_deref() == Some(&surface) {
                    let part = found.rows[0].part.clone();
                    let head = found.line.strip_suffix(part.as_str()).unwrap_or(&found.line).to_owned();
                    // 이 기기의 기록은 다른 기기 셸에서 무엇을 자주 쳤는지 모른다.
                    let used = self.pty.get(&surface).filter(|pty| !pty.is_external())
                        .map(|pty| self.autosuggest.words_after(&head, &kasa_git::shell_history::here(pty))).unwrap_or_default();
                    arrange(&mut found.rows, &used);
                    let shown = narrow(&found.rows, "");
                    self.shell_menus.menu = Some(Menu { surface, found, typed: String::new(), shown, at: 0, first: 0, wide: 0.0, word_wide: 0.0, panel: None, hits: Vec::new(), wheel: 0.0 });
                }
            }
        }
        let Some(surface) = self.shell_menus.menu.as_ref().map(|menu| menu.surface.clone()) else { return };
        let line = (active.as_deref() == Some(&surface)).then(|| self.shell_prompt_grid(&surface)).flatten();
        let Some(menu) = self.shell_menus.menu.as_mut() else { return };
        let Some(typed) = line.as_deref().and_then(|line| typed_since(&menu.found.line, line)) else {
            self.shell_menus.menu = None;
            return;
        };
        if menu.typed == typed { return; }
        let cut_short = menu.found.total > menu.found.rows.len() && typed.len() > menu.typed.len();
        menu.typed = typed.to_owned();
        menu.shown = narrow(&menu.found.rows, typed);
        (menu.at, menu.first) = (0, 0);
        if cut_short {
            self.ask_shell_completion(&surface, "", ";list");
        } else if menu.shown.is_empty() {
            self.shell_menus.menu = None;
        }
    }

    /// 목록 안을 누르면 고르고, 밖을 누르면 거두되 누름은 제 갈 길로 보낸다.
    pub(crate) fn shell_menu_press(&mut self, (x, y): (f32, f32)) -> bool {
        let Some(menu) = self.shell_menus.menu.as_mut() else { return false };
        let inside = |r: Rect| x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3;
        if let Some(at) = menu.hits.iter().find(|(_, r)| inside(*r)).map(|(at, _)| *at) {
            menu.at = at;
            self.choose_shell_completion();
            return true;
        }
        let on_panel = menu.panel.is_some_and(inside);
        if !on_panel { self.close_shell_menu(); }
        on_panel
    }

    pub(crate) fn shell_menu_wheel(&mut self, dy: f32) -> bool {
        let (x, y) = self.cursor_px;
        let Some(menu) = self.shell_menus.menu.as_mut().filter(|menu| menu.panel.is_some_and(|r| x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3)) else { return false };
        menu.wheel -= dy;
        let rows = (menu.wheel / ROW_H).trunc();
        menu.wheel -= rows * ROW_H;
        menu.first = menu.first.saturating_add_signed(rows as isize).min(menu.shown.len().saturating_sub(ROWS));
        menu.at = menu.at.clamp(menu.first, (menu.first + ROWS).min(menu.shown.len()).saturating_sub(1).max(menu.first));
        self.redraw_shell_menu();
        true
    }

    pub(crate) fn shell_menu_hover(&mut self, (x, y): (f32, f32)) {
        let Some(menu) = self.shell_menus.menu.as_mut() else { return };
        let over = menu.hits.iter().find(|(_, r)| x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3).map(|(at, _)| *at);
        if let Some(at) = over.filter(|at| *at != menu.at) {
            menu.at = at;
            self.redraw_shell_menu();
        }
    }
}

/// 이미 친 낱말의 첫 글자 아래에 줄 글이 오게 세운다. 아래가 모자라면 입력줄 위로 편다.
fn place(anchor: &Anchor, back: f32, (w, h): (f32, f32)) -> (f32, f32) {
    let (left, top, width, height) = anchor.body;
    let x = (anchor.cell.0 - back).min(left + width - w - 4.0).max(left + 4.0);
    let below = anchor.cell.1 + anchor.size.1 + 3.0;
    let y = if below + h <= top + height { below } else if anchor.cell.1 - 3.0 - h >= top { anchor.cell.1 - 3.0 - h } else { (top + height - h).max(top) };
    (x.round(), y.round())
}

pub(crate) fn paint(g: &mut gpu::GpuRenderer, menus: &mut ShellMenus, anchor: &Anchor) {
    let Some(menu) = menus.menu.as_mut() else { return };
    menu.hits.clear();
    let rows = menu.shown.len().min(ROWS);
    let Some(&top) = menu.shown.first().filter(|_| rows > 0) else { return };
    let with_icon = menu.found.rows.iter().any(|row| row.file || row.folder);
    let text_x = if with_icon { 32.0 } else { 12.0 };
    let window = menu.first..(menu.first + rows).min(menu.shown.len());
    let (mut word_w, mut about_w) = (0.0_f32, 0.0_f32);
    for &i in &menu.shown[window.clone()] {
        let row = &menu.found.rows[i];
        word_w = word_w.max(g.measure_chrome_text(&row.word, SIZE, false));
        if !row.about.is_empty() { about_w = about_w.max(g.measure_chrome_text(&row.about, ABOUT_SIZE, false).min(ABOUT_MAX) + GAP); }
    }
    // 굴리거나 좁히는 동안 폭과 설명 자리가 움직이지 않는다.
    menu.word_wide = menu.word_wide.max(word_w.min(WORD_MAX));
    let wants = PAD * 2.0 + text_x + menu.word_wide + about_w + 11.0;
    menu.wide = menu.wide.max(wants.clamp(W_MIN, W_MAX)).min((anchor.body.2 - 8.0).max(W_MIN));
    let (w, h) = (menu.wide, rows as f32 * ROW_H + PAD * 2.0);
    let written = format!("{}{}", menu.found.rows[top].part, menu.typed);
    let back = kasa_gridview::renderer::cell_cols(&written) as f32 * anchor.size.0 + PAD + text_x;
    let (x, y) = place(anchor, back, (w, h));
    menu.panel = Some((x, y, w, h));
    crate::panel_rect_outlined(g, x, y, w, h, theme::radius_md(), theme::surface_active());
    for at in window {
        let row = &menu.found.rows[menu.shown[at]];
        let hit = (x + PAD, y + PAD + (at - menu.first) as f32 * ROW_H, w - PAD * 2.0, ROW_H);
        if at == menu.at {
            g.round_rect_fill(hit.0, hit.1, hit.2, hit.3, theme::radius_sm(), theme::with_alpha(theme::accent(), 0x38));
        }
        if row.file || row.folder {
            g.queue_icon(if row.folder { "folder" } else { "file" }, hit.0 + 9.0, hit.1 + (ROW_H - 14.0) / 2.0, 14.0, theme::text_dim());
        }
        let (left, right) = (hit.0 + text_x, hit.0 + hit.2 - 11.0);
        let about_x = left + menu.word_wide + GAP;
        let about = !row.about.is_empty() && right - about_x > 40.0;
        let word = crate::info::fit_text(g, &row.word, if about { menu.word_wide } else { right - left }, SIZE, false);
        g.draw_text(left, hit.1 + 6.5, &word, gpu::DrawOpts { font_size: SIZE, color: theme::text(), bold: false, italic: false });
        if about {
            let about = crate::info::fit_text(g, &row.about, right - about_x, ABOUT_SIZE, false);
            g.draw_text(about_x, hit.1 + 7.5, &about, gpu::DrawOpts { font_size: ABOUT_SIZE, color: theme::text_dim(), bold: false, italic: false });
        }
        menu.hits.push((at, hit));
    }
    let hidden = menu.shown.len() - rows;
    if hidden > 0 {
        let track = h - PAD * 2.0;
        let bar = (track * rows as f32 / menu.shown.len() as f32).max(18.0);
        let down = (track - bar) * menu.first as f32 / hidden as f32;
        g.round_rect_fill(x + w - 4.0, y + PAD + down, 2.0, bar, 1.0, theme::with_alpha(theme::text_dim(), 0x90));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(word: &str, part: &str) -> ShellCandidate {
        ShellCandidate { word: word.into(), part: part.into(), sorted: true, ..Default::default() }
    }

    fn words(rows: &[ShellCandidate], typed: &str) -> Vec<String> {
        narrow(rows, typed).into_iter().map(|i| rows[i].word.clone()).collect()
    }

    #[test]
    fn used_words_lead_and_the_shells_own_order_is_kept() {
        let mut rows = vec![row("switch", "s"), row("Stash", "s"), row("status", "s")];
        arrange(&mut rows, &HashMap::from([("switch".to_owned(), 0)]));
        assert_eq!(rows.iter().map(|row| row.word.as_str()).collect::<Vec<_>>(), ["switch", "Stash", "status"]);
        let mut recent: Vec<_> = ["zeta", "alpha"].map(|word| ShellCandidate { sorted: false, ..row(word, "") }).into();
        arrange(&mut recent, &HashMap::new());
        assert_eq!(recent[0].word, "zeta");
    }

    #[test]
    fn typing_narrows_by_start_then_inside_then_letters_in_order() {
        let rows = [row("recheckout", "che"), row("cherry-pick", "che"), row("Checkout", "che"), row("checkout", "che")];
        assert_eq!(words(&rows, ""), ["cherry-pick", "checkout", "Checkout", "recheckout"]);
        assert_eq!(words(&rows, "ck"), ["checkout", "Checkout", "recheckout", "cherry-pick"]);
        assert_eq!(words(&rows, "pk"), ["cherry-pick"]);
        assert!(words(&rows, "zz").is_empty());
    }

    #[test]
    fn a_list_lives_only_while_the_same_word_grows() {
        assert_eq!(typed_since("git che", "git checko"), Some("cko"));
        assert_eq!(typed_since("git che", "git che"), Some(""));
        assert_eq!(typed_since("cd 한", "cd 한글"), Some("글"));
        for now in ["git ch", "git che ", "git che/x", "ls"] { assert_eq!(typed_since("git che", now), None, "{now}"); }
    }

    #[test]
    fn the_list_stays_inside_its_pane_and_flips_above_the_last_line() {
        let body = (100.0, 50.0, 600.0, 400.0);
        let at = |cell| place(&Anchor { cell, size: (8.0, 18.0), body }, 40.0, (240.0, 180.0));
        assert_eq!(at((300.0, 100.0)), (260.0, 121.0));
        assert_eq!(at((690.0, 100.0)).0, 456.0);
        assert_eq!(at((100.0, 100.0)).0, 104.0);
        assert_eq!(at((300.0, 420.0)).1, 237.0);
    }
}
