//! Codex 전체화면 대화(0.177)는 로컬 파일 링크 `[이름](/경로)` 를 이름만 링크색으로 그리고 OSC 8 을 내지 않는다
//! — 그 대상은 Codex 안 문서 사이드바 몫이다(Codex `terminal_hyperlinks.rs` 의 `Document`). 다른 기기를 비추는
//! 거울 칸에서는 그 클릭이 원본 기기의 Codex 로 가 이 기기엔 아무것도 안 열리므로, 누른 이름에 맞는 대상을
//! 원본의 대화 기록에서 찾아 이 기기에서 연다(파일은 `open_terminal_link` 가 원본에서 받는다). 이 기기 칸도
//! 수정키 클릭이면 묶인 기록에서 찾아 연다 — 결과물은 카드와 같은 앱 안 미리보기로 가야 칸마다 열리는 곳이 같다.
//! 일반 클릭은 그대로 Codex 몫이다.

use super::LinkSpan;
use crate::chat_view::{parse, poll_feed, Feed, Source};
use crate::{App, GridCell, Instant};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// 기록을 다시 묻는 간격 — 수정키를 쥐고 링크를 찾는 동안에만 묻는다.
const POLL: Duration = Duration::from_secs(1);
/// 누른 뒤 기록을 한 번 더 받기까지 기다리는 한도.
const WAIT: Duration = Duration::from_secs(8);
/// 이만큼 안 쓴 칸의 기록은 버린다 — 긴 대화는 수 MB 다.
const IDLE: Duration = Duration::from_secs(600);

#[derive(Default)]
pub(crate) struct CodexLinks {
    watches: RefCell<HashMap<String, Watch>>,
    waiting: Option<Waiting>,
}

/// 기록에 아직 없던 이름을 누른 클릭 — 누른 뒤 받기가 한 번 끝나면 다시 찾는다.
#[derive(Clone)]
struct Waiting {
    pane: String,
    tab: String,
    shown: String,
    polls: u64,
    at: Instant,
}

struct Watch {
    feed: Arc<Mutex<Feed>>,
    polled: Option<Instant>,
    version: u64,
    links: Rc<Vec<(String, String)>>,
}

/// 칸 기록에서 읽은 (이름, 대상)과, 끝난 받기 수·받기 실패.
struct Names {
    links: Rc<Vec<(String, String)>>,
    polls: u64,
    failed: bool,
}

/// 누른 칸을 둘러싼 같은 색·밑줄의 글 — Codex 가 링크 이름에 입히는 모양이다. 기본 글자색이면 링크가 아니다.
fn label_run(row: &[GridCell], col: usize) -> Option<(u16, u16, String)> {
    let mut col = col.min(row.len().checked_sub(1)?);
    if row[col].ch == '\0' && col > 0 {
        col -= 1;
    }
    let at = &row[col];
    if at.ch.is_whitespace() || at.ch == '\0' || matches!(at.fg, kasa_bridge::screen::Color::Default) || at.inverse {
        return None;
    }
    let same = |c: &GridCell| c.fg == at.fg && c.underline == at.underline && c.inverse == at.inverse;
    let mut start = col;
    while start > 0 && same(&row[start - 1]) {
        start -= 1;
    }
    let mut end = col + 1;
    while end < row.len() && same(&row[end]) {
        end += 1;
    }
    while start < end && (row[start].ch.is_whitespace() || row[start].ch == '\0') {
        start += 1;
    }
    while end > start && row[end - 1].ch.is_whitespace() {
        end -= 1;
    }
    let text: String = row[start..end].iter().filter(|c| c.ch != '\0').map(|c| c.ch).collect();
    (!text.is_empty()).then_some((start as u16, end as u16, text))
}

/// 답 하나의 마크다운에서 (이름, 대상) — 이 기기 파일 경로만. 웹 주소는 Codex 가 OSC 8 로 싣는다.
fn markdown_links(text: &str) -> Vec<(String, String)> {
    use pulldown_cmark::{Event, Parser, Tag, TagEnd};
    let mut out = Vec::new();
    let mut open: Option<(String, String)> = None;
    for event in Parser::new(text) {
        match event {
            Event::Start(Tag::Link { dest_url, .. }) => open = Some((String::new(), dest_url.to_string())),
            Event::Text(t) | Event::Code(t) => {
                if let Some((label, _)) = open.as_mut() {
                    label.push_str(&t);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some((label, _)) = open.as_mut() {
                    label.push(' ');
                }
            }
            Event::End(TagEnd::Link) => {
                if let Some((label, dest)) = open.take() {
                    let label = squash(&label);
                    if !label.is_empty() && local_target(&dest) {
                        out.push((label, dest));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn local_target(dest: &str) -> bool {
    match url::Url::parse(dest) {
        Ok(url) => url.scheme() == "file" || dest.as_bytes().get(1) == Some(&b':'),
        Err(_) => !dest.is_empty() && !dest.starts_with('#'),
    }
}

fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 눌린 이름의 대상 — 같은 이름이면 가장 최근 답의 것. 이름이 줄바꿈돼 한 행에 조각만 보이면 그 조각을 품은 이름.
fn find(links: &[(String, String)], shown: &str) -> Option<String> {
    let shown = squash(shown);
    if let Some((_, dest)) = links.iter().rev().find(|(label, _)| *label == shown) {
        return Some(dest.clone());
    }
    if shown.chars().count() < 2 {
        return None;
    }
    links.iter().rev().find(|(label, _)| label.contains(&shown)).map(|(_, dest)| dest.clone())
}

fn links_of(conv: &parse::Conversation) -> Vec<(String, String)> {
    conv.items
        .iter()
        .filter_map(|item| match item {
            parse::Item::Bubble { user: false, text, .. } => Some(markdown_links(text)),
            _ => None,
        })
        .flatten()
        .collect()
}

/// 거울로 보는 Codex 칸이면 원본 기록을 읽을 길(주소, 원본 칸).
fn mirrored_codex(tab: &str) -> Option<(String, String)> {
    kasa_remote::remote::remote_info(tab).filter(|info| info.view)?;
    let codex = kasa_remote::remote::cached_pane(tab)
        .is_some_and(|row| row.get("harness").and_then(|h| h.as_str()) == Some("codex"));
    codex.then(|| kasa_remote::remote::remote_meta(tab)).flatten()
}

/// 이 기기 칸에 묶인 기록이 Codex 것인가 — Codex 기록 파일은 `rollout-<시각>-<id>.jsonl` 이다.
fn codex_rollout(path: &std::path::Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("rollout-") && n.ends_with(".jsonl"))
}

impl App {
    /// Codex 칸의 대화 기록 — 거울이면 원본에서, 이 기기 칸이면 묶인 기록 파일에서.
    fn codex_source(&self, tab: &str) -> Option<Source> {
        if let Some((base, rid)) = mirrored_codex(tab) {
            return Some(Source::Remote(base, rid));
        }
        let path = self.collab.hub.bound.lock().ok()?.get(tab).cloned()?;
        codex_rollout(&path).then_some(Source::File(path))
    }

    /// Codex 칸의 기록에 있는 (이름, 대상). 낡았거나(`POLL`) `now` 면 뒤에서 다시 받는다.
    fn codex_link_names(&self, tab: &str, now: bool) -> Option<Names> {
        let source = self.codex_source(tab)?;
        let mut watches = self.codex_links.watches.borrow_mut();
        let watch = watches.entry(tab.to_string()).or_insert_with(|| Watch {
            feed: Arc::default(),
            polled: None,
            version: 0,
            links: Rc::default(),
        });
        if now || watch.polled.is_none_or(|at| at.elapsed() >= POLL) {
            watch.polled = Some(Instant::now());
            poll_feed(Arc::clone(&watch.feed), Some(source), self.proxy.clone(), false);
        }
        let feed = watch.feed.try_lock().ok()?;
        if feed.version != watch.version {
            watch.version = feed.version;
            watch.links = Rc::new(links_of(&feed.conv));
        }
        Some(Names { links: Rc::clone(&watch.links), polls: feed.polls, failed: feed.error.is_some() })
    }

    /// `link_hit` 의 마지막 길 — 글자에도 OSC 8 에도 대상이 없는 Codex 링크 이름.
    pub(super) fn codex_link_in(&self, tab: &str, row: &[GridCell], col: u16, at: u16) -> Option<(Vec<LinkSpan>, String)> {
        let (start, end, shown) = label_run(row, col as usize)?;
        let names = self.codex_link_names(tab, false)?;
        let target = find(&names.links, &shown)?;
        Some((vec![LinkSpan { row: at, col_start: start, col_end: end }], target))
    }

    /// 수정키 클릭이 링크를 못 찾았는데 Codex 칸의 링크색 글이면 클릭을 잡아 두고 기록을 한 번 더 받아 찾는다.
    /// 방금 온 답의 이름은 받아 둔 기록에 아직 없다. 거울에서 원본 Codex 로 넘기면 저쪽 기기에서 열린다.
    pub(crate) fn wait_codex_link(&mut self, x: f32, y: f32) -> bool {
        let Some((pane, col, row)) = self.px_to_pane_cell(x, y) else { return false };
        let (tab, shown) = {
            let ws = self.ws.lock().unwrap();
            let Some(term) = ws.panes.get(&pane).and_then(|p| p.term()) else { return false };
            let line = match self.pane_view_shift.get(&pane) {
                Some(shift) => shift.row(row as usize, &term.cells),
                None => term.cells.get(row as usize),
            };
            let Some((_, _, shown)) = line.and_then(|line| label_run(line, col as usize)) else { return false };
            (ws.active_tab_pid(&pane), shown)
        };
        let polls = match self.codex_link_names(&tab, false) {
            Some(names) => names.polls,
            None if self.codex_source(&tab).is_some() => 0,
            None => return false,
        };
        self.codex_link_names(&tab, true);
        self.codex_links.waiting = Some(Waiting { pane: pane.clone(), tab, shown, polls, at: Instant::now() });
        self.focus_pane(&pane);
        true
    }

    /// 잡아 둔 클릭을 마저 연다 — 누른 뒤 받기가 끝나면 그 이름의 대상, 끝내 못 받으면 알린다.
    pub(crate) fn settle_codex_link(&mut self) {
        {
            let mut watches = self.codex_links.watches.borrow_mut();
            if !watches.is_empty() {
                watches.retain(|_, watch| watch.polled.is_some_and(|at| at.elapsed() < IDLE));
            }
        }
        let Some(wait) = self.codex_links.waiting.clone() else { return };
        let names = self.codex_link_names(&wait.tab, false);
        match names {
            Some(names) if names.polls > wait.polls => {
                self.codex_links.waiting = None;
                match find(&names.links, &wait.shown) {
                    Some(target) => self.open_terminal_link(&wait.pane, &target),
                    None if names.failed => self.set_toast("대화 기록을 받지 못해 링크를 열지 못했어요".to_string()),
                    // 링크가 아니던 색 글이다.
                    None => {}
                }
            }
            _ if wait.at.elapsed() < WAIT => {}
            _ => {
                self.codex_links.waiting = None;
                self.set_toast("대화 기록을 받지 못해 링크를 열지 못했어요".to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kasa_bridge::screen::Color;

    fn styled(text: &str, fg: Color, underline: bool) -> Vec<GridCell> {
        let mut out = Vec::new();
        for ch in text.chars() {
            let mut cell = GridCell::blank();
            cell.ch = ch;
            cell.fg = fg.clone();
            cell.underline = underline;
            out.push(cell.clone());
            if unicode_width::UnicodeWidthChar::width(ch) == Some(2) {
                cell.ch = '\0';
                out.push(cell);
            }
        }
        out
    }

    const LINK: Color = Color::Rgb(137, 180, 250);

    #[test]
    fn only_a_codex_rollout_feeds_name_lookup_in_a_local_pane() {
        let at = |p: &str| codex_rollout(std::path::Path::new(p));
        assert!(at("/Users/u/.codex/sessions/2026/12/21/rollout-2026-12-21T10-00-00-0199.jsonl"));
        assert!(!at("/Users/u/.claude/projects/p/4e6b1301-7cbb.jsonl"));
        assert!(!at("/Users/u/.codex/sessions/rollout-x.json"));
    }

    #[test]
    fn the_run_is_the_colored_name_around_the_press() {
        let mut row = styled("  ", Color::Default, false);
        row.extend(styled("• ", Color::Rgb(148, 226, 213), false));
        row.extend(styled("실제 리깅 영상 14초", LINK, true));
        row.extend(styled("  끝", Color::Default, false));
        for col in [4, 5, 9, 17, 22] {
            let (start, end, text) = label_run(&row, col).unwrap();
            assert_eq!((start, end, text.as_str()), (4, 23, "실제 리깅 영상 14초"), "col {col}");
        }
        assert!(label_run(&row, 0).is_none());
        assert!(label_run(&row, 25).is_none(), "plain text is not a link name");
    }

    #[test]
    fn a_name_without_underline_still_runs_on_its_color() {
        let mut row = styled("  ", Color::Default, false);
        row.extend(styled("영상 정답지와 한 바퀴 비교", LINK, false));
        assert_eq!(label_run(&row, 3).map(|r| r.2), Some("영상 정답지와 한 바퀴 비교".into()));
    }

    #[test]
    fn local_targets_come_from_the_answer_markdown() {
        let text = "요약\n\n- [실제 리깅 영상 14초](</Users/a/out/Salgu-Live2D.mp4>)\n- [`run.py` 보기](src/run.py:12)\n- [웹](https://example.com/x)\n- [파일](file:///tmp/a%20b.txt)";
        assert_eq!(
            markdown_links(text),
            vec![
                ("실제 리깅 영상 14초".to_string(), "/Users/a/out/Salgu-Live2D.mp4".to_string()),
                ("run.py 보기".to_string(), "src/run.py:12".to_string()),
                ("파일".to_string(), "file:///tmp/a%20b.txt".to_string()),
            ]
        );
    }

    #[test]
    fn the_latest_answer_wins_and_a_wrapped_fragment_finds_its_name() {
        let links = vec![
            ("영상 비교".to_string(), "/old.md".to_string()),
            ("정면 원화 · Live2D 모델 다운로드".to_string(), "/a.zip".to_string()),
            ("영상 비교".to_string(), "/new.md".to_string()),
        ];
        assert_eq!(find(&links, "영상  비교").as_deref(), Some("/new.md"));
        assert_eq!(find(&links, "정면 원화 ·").as_deref(), Some("/a.zip"));
        assert_eq!(find(&links, "없음"), None);
        assert_eq!(find(&links, "정"), None, "one character is too little to guess from");
    }
}
