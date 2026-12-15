//! 학생 칸을 그려서 보기(PC, ⋮ 반대편은 「풀스크린으로 보기」) — 터미널 칸과 같은 격자·같은 글꼴로, 대화는 그 칸의 기록(jsonl·rollout)을
//! claude classic 화면 꼴(`classic.rs`)로 칸 폭에 다시 늘어놓고, 입력칸·상태줄·스피너·선택지 창은 진짜
//! 화면 바닥을 그대로 옮겨 붙인다. 그래서 치는 것·한글 조합·`/` 명령·승인 답은 터미널과 똑같이 학생
//! TUI 로 가고, 이 보기가 바꾸는 것은 위쪽 대화 줄뿐이다.
//!
//! 기록에서 그리는 까닭: 풀스크린 claude 는 지난 대화를 앱 안에만 두고 `--resume` 뒤엔 압축 경계 앞을
//! 아예 안 보이며, 거울에서 굴리면 원본 화면까지 같이 구른다. 기록은 처음부터 다 있고 어느 폭으로든 다시 접힌다.
//! 바닥 영역을 못 찾는 화면(`/config` 같은 판)이나 화면 대부분을 차지하는 창은 그동안 진짜 터미널을 보인다.

use super::*;

mod bottom;
pub(crate) mod classic;
mod codex;
pub(crate) mod history;
pub(crate) mod parse;
mod scrollbar;
mod select;

pub(crate) use scrollbar::{paint_scrollbars, BAR_COLS};

use kasa_socket::backend::{HistoryAsk, HistoryPage};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Mutex;

type Rect = (f32, f32, f32, f32);

/// 기록을 읽는 간격. 폰과 같다 — 더 잦으면 긴 턴에서 다시 펴는 값만 늘어난다.
const POLL_EVERY: std::time::Duration = std::time::Duration::from_millis(1000);
/// 처음 읽기가 실패한 칸의 다시 읽기 간격 — 거울의 처음 읽기는 원본이 기록 전체를 걸러 보내는 일이라, 매초 되풀이하면
/// 원본 기기가 수십 MB 를 계속 읽는다.
const RETRY_FAILED: std::time::Duration = std::time::Duration::from_secs(30);
/// 이보다 크게 화면을 덮는 창(편집 승인의 긴 diff 같은)은 진짜 터미널로 본다.
const REGION_MAX: f32 = 0.6;
/// 빈 입력칸에서 Esc 를 이 안에 두 번 치면 claude 는 되감기(Rewind) 창을 연다 — 둘째 것은 삼킨다.
const ESC_TWICE: std::time::Duration = std::time::Duration::from_millis(800);

/// 격리 검증용 자동 조작 한 걸음(`KASATERM_AUTOCHAT`).
enum AutoStep {
    /// 그 칸(없으면 초점 칸)의 대화 보기를 켜고 끈다.
    Toggle(Option<String>),
    OpenAll,
    /// 맨 아래에서 이만큼 줄 위로.
    Scroll(usize),
    /// 그 칸만 확대(⌘⇧+ 와 같은 길) — 배율을 이만큼 더한다.
    Zoom(f32),
    /// ⋮ 메뉴의 대화 보기 칸 위에 커서를 둔다(툴팁 확인).
    HoverMenu,
    /// Info 「내 프롬프트」 n 번째로 옮긴다.
    Jump(usize),
    /// 스크롤바 홈의 그 비율 자리를 눌러 다른 비율까지 끈다.
    Bar(f32, f32),
}

#[derive(Default)]
pub(crate) struct ChatViews {
    /// 대화로 보는 pane(바깥 pane id). 없으면 터미널이다. pane 마다 따로 기억한다.
    panes: HashMap<String, ChatPane>,
    /// 사람이 풀스크린으로 돌려 둔 거울 칸 — 처음 얼굴(`mirror_render`)이 다시 그리지 않는다.
    declined: HashSet<String>,
    /// 이번 프레임에 실제로 대화로 그린 pane. 휠·누름·선택 복사는 이것만 본다 — 판이 떠 진짜 터미널을
    /// 보인 프레임이면 비어 있어 손이 그대로 터미널로 간다.
    drawn: RefCell<HashMap<String, Drawn>>,
    /// `KASATERM_AUTOCHAT="6000:toggle;9000:scroll=40"` — 시각(앱 시작 기준 ms)과 걸음.
    auto: Option<Vec<(Instant, AutoStep)>>,
    /// 스크롤바 손잡이를 끄는 칸과, 손잡이 가운데에서 잡은 자리까지의 거리(px).
    bar_drag: Option<(String, f32)>,
    /// 커서가 올라간 스크롤바의 칸 — 굵게 그린다.
    bar_hover: Option<String>,
}

/// 한 프레임에 그린 대화 칸의 자리.
pub(crate) struct Drawn {
    /// 본문(격자) 자리 — 논리 px.
    rect: Rect,
    cell: (f32, f32),
    /// 위에서부터 이만큼 줄이 대화, 그 아래가 진짜 화면에서 옮긴 바닥이다.
    hist_rows: usize,
    /// 보이는 대화 줄마다 누르면 펼치는 묶음 열쇠.
    toggles: Vec<Option<usize>>,
    /// 그린 판 — 바닥 줄 글을 고를 때·링크를 찾을 때 그 격자를 읽는다.
    frame: Rc<ChatFrame>,
    /// 원본 커서가 이 격자에서 선 칸 — 커서 블록·한글 조합 글자가 여기 선다.
    cursor: Option<(usize, usize)>,
    /// 원본 커서 자리(보이든 말든) — 입력칸을 누르면 여기서부터 화살표를 센다.
    caret: Option<(usize, usize)>,
    /// 이 화면이 보인 대화 줄 범위 — 문서 선택을 화면 칸으로 옮긴다.
    view: select::View,
    /// 맨 위 줄에 붙인 내 말(풀스크린 claude 처럼) — 누르면 그 말로 간다.
    sticky: Option<usize>,
    /// 「Jump to bottom」 알약 (줄, 시작 열, 끝 열) — 누르면 맨 아래로.
    pill: Option<(usize, usize, usize)>,
}

impl Drawn {
    fn rows(&self) -> &[Vec<GridCell>] {
        &self.frame.term.cells
    }
}

/// 렌더가 터미널 합성기에 넘길 이번 프레임의 화면.
pub(crate) struct ChatFrame {
    pub(crate) term: TerminalPane,
    /// (보이는 줄, 얼굴) — 학생 얼굴을 얹을 자리.
    pub(crate) faces: Vec<(usize, classic::Face)>,
    pub(crate) face_slug: Option<&'static str>,
    hist_rows: usize,
    toggles: Vec<Option<usize>>,
    caret: Option<(usize, usize)>,
    view: select::View,
    sticky: Option<usize>,
    pill: Option<(usize, usize, usize)>,
}

pub(crate) struct ChatPane {
    feed: Arc<Mutex<Feed>>,
    open: HashSet<usize>,
    /// 맨 아래에서 위로 올라간 줄 수. 0 이면 새 줄이 오면 따라 내려간다.
    back: Cell<usize>,
    /// 지난 프레임의 총 줄 수 — 올라가 있는 동안 기록이 늘면 보던 자리를 지킨다.
    total: Cell<usize>,
    cache: RefCell<classic::Cache>,
    /// 다음 프레임에 이 칸이 맨 위에 서게 옮긴다(Info 「내 프롬프트」).
    jump: Cell<Option<usize>>,
    polled: Option<Instant>,
    /// 기록을 한 번도 못 받았다 — 빈 대화 대신 진짜 화면을 그리고, 거울이면 원본 크기를 잡는다.
    failed: Cell<bool>,
    /// 위로 올라 받은 쪽 첫머리에 가까워졌다 — 다음 바퀴에 앞 쪽을 받는다.
    want_older: Cell<bool>,
    /// 마지막으로 맞춘 앞머리 바뀜(`Feed::front_changes`)과 그때의 `Feed::head_items`. 안 맞으면 그 판은 아직 안 그린다.
    front_seen: Cell<u64>,
    head_seen: usize,
    /// 앞 쪽이 막 붙었다 — 다음 프레임은 늘어난 줄만큼 올리지 않는다(앞 쪽은 위에 붙어 아래 기준 자리가 그대로다).
    anchor: Cell<bool>,
    painted: Cell<u64>,
    live_tab: Option<String>,
    /// 거울이면 원본 (주소, 칸). 기록을 거기서 받는다.
    remote: Option<(String, String)>,
    esc_at: Option<Instant>,
    /// 맨 아래를 떠날 때 받은 쪽(앞에 붙은 쪽 뺌)의 답 수 — 그 뒤 온 답을 알약이 「N new messages」로 센다.
    left_at: Cell<Option<usize>>,
    /// 진짜 화면에서 본 코덱스 사람 말 칸 바탕 — 그 줄이 화면 밖으로 밀려도 같은 색을 쓴다.
    prompt_bg: RefCell<Option<kasa_bridge::screen::Color>>,
    /// 진짜 화면에서 본 배너 줄 — 첫 말 전 새 세션엔 기록이 없고, 말이 쌓이면 화면 밖으로 밀린다.
    banner: RefCell<Option<Vec<Vec<GridCell>>>>,
    /// 지난 판과 그 열쇠, 그 판이 앞 쪽을 청했는지. 원본 화면·기록·보던 자리가 같으면 판을 다시 쓴다.
    frame: RefCell<Option<(u64, Rc<ChatFrame>, bool)>>,
    /// 트랙패드 휠의 한 줄이 안 된 나머지 px.
    wheel_px: f32,
    /// 고른 글 — 문서 좌표라 굴려도 남는다(`select.rs`).
    sel: Option<select::ChatSel>,
    /// 입력칸 누름이 커서를 옮기는 중 — ↑/↓ 뒤 그 줄에 서면 ←/→ 로 마무리한다.
    caret_goal: Option<select::CaretGoal>,
    /// 본문 밖으로 끌 때 마지막으로 굴린 때.
    drag_tick: Option<Instant>,
}

impl ChatPane {
    fn new() -> Self {
        Self {
            feed: Arc::new(Mutex::new(Feed::default())),
            open: HashSet::new(),
            back: Cell::new(0),
            total: Cell::new(0),
            cache: RefCell::new(classic::Cache::default()),
            jump: Cell::new(None),
            polled: None,
            failed: Cell::new(false),
            want_older: Cell::new(false),
            front_seen: Cell::new(0),
            head_seen: 0,
            anchor: Cell::new(false),
            painted: Cell::new(0),
            live_tab: None,
            remote: None,
            esc_at: None,
            left_at: Cell::new(None),
            prompt_bg: RefCell::new(None),
            banner: RefCell::new(None),
            frame: RefCell::new(None),
            wheel_px: 0.0,
            sel: None,
            caret_goal: None,
            drag_tick: None,
        }
    }

    fn use_source(&mut self, tab: &str, remote: Option<&(String, String)>) {
        if self.live_tab.as_deref() == Some(tab) && self.remote.as_ref() == remote {
            return;
        }
        // 진행 중인 이전 읽기가 끝나도 새 탭의 통에는 쓸 수 없어야 한다.
        self.feed = Arc::default();
        self.cache = RefCell::default();
        self.banner = RefCell::default();
        self.live_tab = Some(tab.to_string());
        self.remote = remote.cloned();
        self.polled = None;
        self.failed.set(false);
        self.want_older.set(false);
        self.front_seen.set(0);
        self.head_seen = 0;
        self.anchor.set(false);
        self.painted.set(0);
        self.open.clear();
        self.back.set(0);
        self.total.set(0);
        self.jump.set(None);
        self.sel = None;
        self.caret_goal = None;
    }

    fn scroll_by(&mut self, lines: isize) {
        let next = (self.back.get() as isize + lines).max(0) as usize;
        self.back.set(next);
    }
}

#[derive(Default)]
pub(crate) struct Feed {
    path: Option<std::path::PathBuf>,
    offset: u64,
    /// `offset` 이 가리키는 파일(`TranscriptChunk::source`). 거울의 원본 칸이 다른 파일로 옮겨 가면 다르다.
    source: String,
    /// 받은 기록의 첫 줄 자리 — 0 이면 처음까지 다 받았다. 그 앞은 위로 올리면 한 쪽씩 받는다.
    pub(crate) start: u64,
    /// 받은 걸러 낸 줄 전부 — 앞 쪽이 오면 그 앞에 붙여 대화를 다시 편다.
    text: String,
    /// 대화 앞머리가 바뀐 횟수(앞 쪽을 붙였거나 처음부터 갈렸다) — 칸 번호가 밀린다.
    pub(crate) front_changes: u64,
    /// 앞 쪽이 붙으며 앞에 생긴 칸 수의 합 — 펼친 칸 번호를 그만큼 민다. 처음부터 갈리면 0.
    head_items: usize,
    /// 앞 쪽 받기가 실패한 때 — 위에 머무는 동안 매 프레임 다시 묻지 않는다.
    older_failed: Option<Instant>,
    pub(crate) conv: parse::Conversation,
    /// 바뀔 때마다 오른다 — 화면이 이것만 보고 다시 편다.
    pub(crate) version: u64,
    pub(crate) loaded: bool,
    /// 이 pane 에 묶인 기록이 아직 없다.
    pub(crate) missing: bool,
    pub(crate) error: Option<String>,
    busy: bool,
    /// 끝난 받기 수 — 바뀐 게 없어도 오른다. 누른 뒤 한 번 더 받았는지 보는 쪽(`links/hidden.rs`)이 쓴다.
    pub(crate) polls: u64,
}

/// 기록을 어디서 읽나 — 이 기기 파일, 또는 거울이면 원본 기기의 `/transcript-raw`.
#[derive(Clone)]
pub(crate) enum Source {
    File(std::path::PathBuf),
    Remote(String, String),
}

impl Source {
    fn key(&self) -> std::path::PathBuf {
        match self {
            Source::File(p) => p.clone(),
            Source::Remote(base, rid) => std::path::PathBuf::from(format!("remote:{base}|{rid}")),
        }
    }

    fn read(&self, ask: &HistoryAsk) -> Result<Option<HistoryPage>, String> {
        match self {
            Source::File(p) => history::page(p, ask).map(Some).map_err(|e| e.to_string()),
            Source::Remote(base, rid) => history::remote_page(base, rid, ask).map_err(|e| e.to_string()),
        }
    }
}

/// 앞 쪽 받기가 실패하면 이만큼 쉬었다 다시 받는다.
const OLDER_RETRY: std::time::Duration = std::time::Duration::from_secs(10);

fn parsed(text: &str) -> parse::Conversation {
    let mut conv = parse::Conversation::default();
    conv.apply(text);
    conv
}

/// 기록 한 번 받기. `older` 면 받은 쪽 앞 한 쪽을, 아니면 처음엔 끝 쪽 한 쪽·그 뒤엔 덧붙은 줄을 받는다.
/// 받으러 갔으면 true — 이미 받는 중이거나 더 앞이 없으면 false.
pub(crate) fn poll_feed(feed: Arc<Mutex<Feed>>, source: Option<Source>, proxy: EventLoopProxy<UserEvent>, older: bool) -> bool {
    {
        let Ok(mut f) = feed.lock() else { return false };
        if f.busy {
            return false;
        }
        if older && (f.start == 0 || f.older_failed.is_some_and(|t| t.elapsed() < OLDER_RETRY)) {
            return false;
        }
        if source.is_none() {
            let changed = !f.loaded || !f.missing;
            f.loaded = true;
            f.missing = true;
            if changed {
                f.version += 1;
            }
            return false;
        }
        f.busy = true;
    }
    std::thread::spawn(move || {
        let Some(source) = source else { return };
        let path = source.key();
        let (ask, same) = match feed.lock() {
            Ok(f) => {
                let same = f.path.as_ref() == Some(&path);
                let ask = match (same, older) {
                    (false, _) => HistoryAsk::default(),
                    (true, true) => HistoryAsk { offset: f.offset, before: Some(f.start), held: f.source.clone() },
                    (true, false) => HistoryAsk { offset: f.offset, before: None, held: f.source.clone() },
                };
                (ask, same)
            }
            Err(_) => return,
        };
        let page = source.read(&ask);
        let Ok(mut f) = feed.lock() else { return };
        f.busy = false;
        f.polls += 1;
        let mut changed = !f.loaded || f.missing;
        match page {
            Ok(None) if older => f.older_failed = Some(Instant::now()),
            Ok(None) => {
                // 원본에 묶인 기록이 아직 없다(막 띄운 학생).
                let was = f.missing;
                f.loaded = true;
                f.missing = true;
                f.error = None;
                if !was {
                    f.version += 1;
                    drop(f);
                    let _ = proxy.send_event(UserEvent::Redraw);
                }
                return;
            }
            Ok(Some(HistoryPage { chunk, start })) => {
                if !same || chunk.reset {
                    // 쪽을 모르는 옛 원본은 처음부터 다 보낸다(`start` 없음).
                    f.path = Some(path);
                    f.start = start.unwrap_or(0);
                    f.offset = chunk.offset;
                    f.source = chunk.source;
                    f.conv = parsed(&chunk.raw);
                    f.text = chunk.raw;
                    f.older_failed = None;
                    f.front_changes += 1;
                    f.head_items = 0;
                    changed = true;
                } else if older {
                    if let Some(start) = start {
                        let had = f.conv.items.len();
                        f.start = start;
                        f.text.insert_str(0, &chunk.raw);
                        f.conv = parsed(&f.text);
                        f.head_items += f.conv.items.len().saturating_sub(had);
                        f.front_changes += 1;
                        changed = true;
                    }
                } else if chunk.raw.is_empty() {
                    f.offset = chunk.offset;
                } else if f.conv.apply(&chunk.raw) {
                    f.text.push_str(&chunk.raw);
                    f.offset = chunk.offset;
                    changed = true;
                } else {
                    // 세션이 바뀌었다 — 다음 바퀴가 새 끝 쪽부터 다시 받는다.
                    f.conv = parse::Conversation::default();
                    f.text.clear();
                    f.start = 0;
                    f.offset = 0;
                    f.front_changes += 1;
                    f.head_items = 0;
                    changed = true;
                }
                f.error = None;
            }
            Err(e) => {
                if older {
                    f.older_failed = Some(Instant::now());
                } else if !f.loaded {
                    f.error = Some(format!("기록을 못 읽었어요 · {e}"));
                    changed = true;
                }
            }
        }
        f.loaded = true;
        f.missing = false;
        if changed {
            f.version += 1;
            drop(f);
            let _ = proxy.send_event(UserEvent::Redraw);
        }
    });
    true
}

// ── 진짜 화면의 바닥 ─────────────────────────────────────────────────────────

fn loading_row(text: &str, cols: usize) -> Vec<GridCell> {
    let mut row = Vec::with_capacity(cols);
    for ch in text.chars() {
        let mut c = GridCell::blank();
        c.ch = ch;
        c.dim = true;
        row.push(c);
        if unicode_width::UnicodeWidthChar::width(ch) == Some(2) {
            let mut spacer = GridCell::blank();
            spacer.ch = '\0';
            row.push(spacer);
        }
    }
    row.resize(cols, GridCell::blank());
    row.truncate(cols);
    row
}

fn row_text(row: &[GridCell]) -> String {
    row.iter().filter(|c| c.ch != '\0').map(|c| c.ch).collect()
}

fn full_rule(row: &[GridCell]) -> bool {
    let t = row_text(row);
    let t = t.trim();
    t.chars().count() >= 8 && t.chars().all(|c| matches!(c, '─' | '━'))
}

/// 진짜 화면에서 바닥에 붙여 옮길 줄의 시작 — 스피너·입력칸·상태줄, 입력칸 대신 선 선택지 창(승인·
/// 질문). 둘 다 못 찾으면 None: 대화 보기가 못 그리는 판이니 진짜 터미널을 보인다.
/// 위로 올려 보는 동안의 두 표시 — 풀스크린 claude 와 같다(2026-11-20 「상단에 친 거랑 jump 그거」). 맨 위 줄에는 지금
/// 보는 턴의 내 말이 화면 위로 밀렸으면 그 첫 줄을 붙이고(넘치면 `…`), 대화 줄 맨 아래 가운데에는 「Jump to bottom ↓」
/// 알약 — 떠난 뒤 답이 왔으면 「N new messages ↓」, 선택지 창이 기다리면 「Waiting for your answer ↓」. 둘 다 그 줄을
/// 덮는다. 고르기·복사는 기록 줄을 읽어 덮인 글도 빠지지 않는다.
#[allow(clippy::too_many_arguments)]
fn overlay_scrolled(
    cache: &classic::Cache,
    prompts: &[usize],
    first: usize,
    fresh: usize,
    asking: bool,
    cells: &mut [Vec<GridCell>],
    toggles: &mut [Option<usize>],
    faces: &mut Vec<(usize, classic::Face)>,
) -> (Option<usize>, Option<(usize, usize, usize)>) {
    let Some(cols) = cells.first().map(Vec::len) else { return (None, None) };
    let width = cols.saturating_sub(scrollbar::BAR_COLS);
    let mut sticky = None;
    if first > 0 {
        let above = prompts.iter().rev().find_map(|&item| cache.line_of(item).filter(|&l| l < first).map(|l| (item, l)));
        if let Some((item, line)) = above {
            let mut row = cache.lines[line].cells.clone();
            row.resize(cols, GridCell::blank());
            let band = row.first().map(|c| c.bg.clone());
            let more = cache.lines.get(line + 1).and_then(|l| l.cells.first()).is_some_and(|c| Some(&c.bg) == band.as_ref());
            if more {
                let last = row[..width].iter().rposition(|c| !matches!(c.ch, ' ' | '\0')).unwrap_or(0);
                let at = (last + 1).min(width.saturating_sub(1));
                let style = row[last].clone();
                row[at] = GridCell { ch: '…', ..style };
            }
            cells[0] = row;
            toggles[0] = None;
            faces.retain(|(r, _)| *r > 0);
            sticky = Some(item);
        }
    }
    let label = if asking {
        "Waiting for your answer".to_string()
    } else if fresh > 0 {
        format!("{fresh} new {}", if fresh == 1 { "message" } else { "messages" })
    } else {
        "Jump to bottom".to_string()
    };
    let pill = classic::pill(&format!("{label} ↓"));
    let row = cells.len().saturating_sub(1);
    if row == 0 || pill.len() > width {
        return (sticky, None);
    }
    let start = (width - pill.len()) / 2;
    let end = start + pill.len();
    let line = &mut cells[row];
    // 넓은 글자의 반만 덮이면 남은 반쪽이 깨져 보인다 — 걸친 글자는 비운다.
    if start > 0 && line[start].ch == '\0' {
        line[start - 1] = GridCell::blank();
    }
    if end < line.len() && line[end].ch == '\0' {
        line[end] = GridCell::blank();
    }
    line[start..end].clone_from_slice(&pill);
    (sticky, Some((row, start, end)))
}

/// 학생이 입력창 위에 설 빈 줄 수. 합성기는 서 있는 그림(`INPUT_STANDING_ROWS` 줄)이 글을 덮으면 세우지 않는데, 그려서
/// 보기는 대화를 칸 폭에 다시 접어 입력창 바로 위까지 글이 차서 쉬는·끝난 학생이 사라졌다(2026-11-20 「안 서 있다」).
/// 바닥 첫 줄이 입력창 테두리면 발 디딜 줄까지 세 줄, 스피너·effort 줄이 발판이면 그 위 두 줄. 맨 아래에 이미 빈
/// 줄이 있으면 그만큼 덜 비운다. 학생 그림이 없는 칸(테마 끔 포함)은 None.
fn stand_room(student: bool, bottom: &[Vec<GridCell>], lines: &[classic::Line], at_bottom: bool) -> Option<usize> {
    if !student {
        return None;
    }
    let need = crate::screenread::INPUT_STANDING_ROWS - usize::from(!bottom.first().is_some_and(|r| full_rule(r)));
    if !at_bottom {
        return Some(need);
    }
    let trailing = lines.iter().rev().take_while(|l| l.cells.iter().all(|c| matches!(c.ch, ' ' | '\0'))).count();
    Some(need.saturating_sub(trailing))
}

/// 대화 판을 짓는 데 드는 것의 열쇠. 짓는 동안 소비되는 옮기기(`jump`)·앞 쪽 붙음(`anchor`)이 걸렸거나 기록이
/// 잠겨 있으면 None — 그 판은 새로 짓는다. 배너·입력칸 바탕처럼 판이 기억해 두는 것은 원본 화면에서 오므로
/// 원본 내용 번호가 덮는다.
fn chat_frame_key(chat: &ChatPane, src: &TerminalPane, name: Option<&str>, cols: usize, rows: usize) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    if chat.jump.get().is_some() || chat.anchor.get() {
        return None;
    }
    let feed = chat.feed.try_lock().ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (src.revision, cols, rows, feed.version, feed.front_changes, feed.start).hash(&mut hasher);
    (chat.front_seen.get(), chat.back.get(), name).hash(&mut hasher);
    let mut open: Vec<usize> = chat.open.iter().copied().collect();
    open.sort_unstable();
    open.hash(&mut hasher);
    (theme::accent(), theme::pane_bg(), theme::fg(), theme::character_appearance()).hash(&mut hasher);
    Some(hasher.finish())
}

pub(crate) fn bottom_region(rows: &[Vec<GridCell>]) -> Option<usize> {
    if let Some(top) = crate::screenread::command_panel_top(rows) {
        return Some(top);
    }
    let top = match crate::screenread::prompt_box(rows) {
        Some(crate::screenread::PromptBox::Bordered { top, .. }) => top,
        Some(crate::screenread::PromptBox::Filled { rows }) => rows.start,
        None => {
            let lines: Vec<String> = rows.iter().map(|r| row_text(r)).collect();
            let first = parse::parse_prompt_menu(&lines)?.first_row;
            // 첫 선택지 위로 가장 가까운 칸막이 가로줄이 창 머리다. 고른 선택지 위에서 찾으면 질문 창의
            // 「Chat about this」 위 칸막이가 잡혀 질문과 보기가 바닥에서 빠졌다. 창이 화면보다 커서 머리가 밀려
            // 올라갔으면(좁은 원본의 승인 창) 화면 맨 위부터가 창이다.
            (first.saturating_sub(40)..first).rev().find(|&r| full_rule(&rows[r])).unwrap_or(0)
        }
    };
    // 일하는 동안의 스피너 줄과 풀스크린의 「◉ effort」 줄은 입력칸 바로 위에 선다.
    let mut top = top;
    if let Some((spin, _)) = crate::screenread::find_claude_spinner(rows) {
        if spin < top && top - spin <= 4 {
            top = spin;
        }
    }
    if top > 0 && row_text(&rows[top - 1]).trim_end().ends_with("/effort") {
        top -= 1;
    }
    // 코덱스의 「• Working (5s • esc to interrupt)」 줄.
    if let Some(r) = (top.saturating_sub(4)..top).find(|&r| row_text(&rows[r]).to_ascii_lowercase().contains("esc to interrupt")) {
        top = r;
    }
    Some(top)
}

/// 바닥으로 옮길 줄의 끝 — 마지막 글자 줄이나 커서 줄 바로 다음. 대화가 짧은 칸은 상태줄 아래가 빈 줄이라, 그것까지
/// 바닥으로 세면 바닥이 화면 대부분이 되어(`REGION_MAX`) 그려서 보기가 터미널로 돌아갔다(이 기기 칸에서 늘 그랬다).
fn band_end(rows: &[Vec<GridCell>], top: usize, cursor_row: usize) -> usize {
    let last = rows.iter().rposition(|r| r.iter().any(|c| !matches!(c.ch, ' ' | '\0'))).unwrap_or(top);
    (last.max(top).max(cursor_row.min(rows.len().saturating_sub(1))) + 1).min(rows.len())
}

/// 진짜 화면에 보이는 하네스 배너 — claude 로고 세 줄, 코덱스 `>_ OpenAI Codex` 와 폴더 두 줄.
fn screen_banner(rows: &[Vec<GridCell>]) -> Option<Vec<Vec<GridCell>>> {
    let at = rows.iter().position(|r| {
        let t = row_text(r);
        t.contains("▐▛███▛█") || t.contains(">_ OpenAI Codex")
    })?;
    let n = if row_text(&rows[at]).contains("▐▛███▛█") { 3 } else { 2 };
    (at + n <= rows.len()).then(|| rows[at..at + n].to_vec())
}

/// 진짜 화면에 보이는 코덱스 사람 말 칸의 바탕 — 입력칸 밖에서 `›` 로 시작하고 바탕이 칸 끝까지 같은 줄.
fn codex_prompt_bg(rows: &[Vec<GridCell>], input: std::ops::Range<usize>) -> Option<kasa_bridge::screen::Color> {
    rows.iter().enumerate().filter(|(r, _)| !input.contains(r)).find_map(|(_, row)| {
        let first = row.iter().find(|c| !matches!(c.ch, ' ' | '\0'))?;
        (first.ch == '›').then(|| crate::screenread::band_bg(row)).flatten()
    })
}

/// 아직 그 줄을 못 봤을 때 — 코덱스처럼 바탕에 흰색을 16% 섞는다(어두운 바탕 실측 38,44,52 → 72,77,84).
fn codex_prompt_guess() -> kasa_bridge::screen::Color {
    let bg = theme::pane_bg();
    let light = (bg[0] as u32 + bg[1] as u32 + bg[2] as u32) > 384;
    let (top, a) = if light { (0.0, 0.06) } else { (255.0, 0.157) };
    let mix = |c: u8| (c as f32 + (top - c as f32) * a).round() as u8;
    kasa_bridge::screen::Color::Rgb(mix(bg[0]), mix(bg[1]), mix(bg[2]))
}

impl App {
    /// 대화로 볼 수 있는 pane — 지금 학생(claude·codex)이 돌고 있는 터미널 탭. 셸은 숨긴다
    /// (폰의 `_canChat` 과 같은 규칙). 거울은 원본 기기의 판정을 따른다.
    pub(crate) fn pane_can_chat(&self, ws: &Workspace, id: &str) -> bool {
        let Some(pane) = ws.panes.get(id) else { return false };
        if !pane.tabs.get(pane.active_tab).is_some_and(|t| t.term().is_some()) {
            return false;
        }
        let tab = ws.active_tab_pid(id);
        kasa_remote::remote::cached_agent_running(&tab).unwrap_or_else(|| {
            self.pty
                .get(tab.as_str())
                .or_else(|| self.pty.get(id))
                .and_then(|p| p.active_agent())
                .is_some()
        })
    }

    pub(crate) fn chat_view_on(&self, id: &str) -> bool {
        self.chat_view.panes.contains_key(id)
    }

    /// 그려서 보기를 켰지만 기록을 한 번도 못 받은 칸 — 진짜 화면을 대신 그린다.
    pub(crate) fn chat_view_failed(&self, id: &str) -> bool {
        self.chat_view.panes.get(id).is_some_and(|p| p.failed.get())
    }

    /// 이번 프레임에 대화로 그려진 pane 인가 — 휠·선택을 가로챌지의 판정.
    pub(crate) fn chat_view_showing(&self, id: &str) -> bool {
        self.chat_view.drawn.borrow().contains_key(id)
    }

    /// ⋮ 의 보기 전환이 이 칸에서 되나 — 되면 지금 대화로 보는 중인지. 학생 칸만 대화로 본다(셸 칸은 늘 터미널).
    pub(crate) fn pane_view_toggle(&self, ws: &Workspace, id: &str) -> Option<bool> {
        self.pane_can_chat(ws, id).then(|| self.chat_view_on(id))
    }

    pub(crate) fn toggle_pane_view(&mut self, id: &str) {
        let can = {
            let ws = self.ws.lock().unwrap();
            self.pane_can_chat(&ws, id)
        };
        if can {
            self.toggle_chat_view(id);
        }
    }

    pub(crate) fn toggle_chat_view(&mut self, id: &str) {
        if self.chat_view.panes.remove(id).is_some() {
            self.chat_view.drawn.borrow_mut().remove(id);
            self.chat_view.declined.insert(id.to_string());
        } else {
            self.chat_view.declined.remove(id);
            self.chat_view.panes.insert(id.to_string(), ChatPane::new());
            self.focus_pane(id);
        }
        self.selection = None;
        self.drag_anchor = None;
        self.chrome_dirty = true;
    }

    /// 초점은 그대로 두고 그려서 연다 — 거울의 처음 얼굴(`mirror_render`). 풀스크린으로 돌린 칸은 안 연다.
    pub(crate) fn open_chat_view_quietly(&mut self, id: &str) {
        if self.chat_view.declined.contains(id) || self.chat_view.panes.contains_key(id) {
            return;
        }
        self.chat_view.panes.insert(id.to_string(), ChatPane::new());
        self.chrome_dirty = true;
    }

    /// 닫힌 pane 의 대화 상태를 버리고, 대화 pane 마다 기록을 읽는다. 바뀌었으면 다시 그린다.
    pub(crate) fn pump_chat_views(&mut self) {
        if self.chat_view.panes.is_empty() {
            self.chat_view.drawn.borrow_mut().clear();
            return;
        }
        let ids: Vec<String> = self.chat_view.panes.keys().cloned().collect();
        let now = Instant::now();
        for id in ids {
            let (alive, tab) = {
                let ws = self.ws.lock().unwrap();
                (ws.panes.contains_key(&id), ws.active_tab_pid(&id))
            };
            if !alive {
                self.chat_view.panes.remove(&id);
                self.chat_view.drawn.borrow_mut().remove(&id);
                continue;
            }
            let remote = kasa_remote::remote::remote_meta(&tab);
            let path = self.collab.hub.bound.lock().ok().and_then(|b| b.get(&tab).cloned());
            // 격리 검증 — `%1:<jsonl>` 이면 그 칸(가짜 claude)에서만, 기록이 안 묶였을 때 긴 대화 사본을 읽기만 하며 편다.
            let path = path.or_else(|| {
                let spec = std::env::var("KASATERM_CHAT_FIXTURE").ok()?;
                match spec.split_once(':').filter(|(pane, _)| pane.starts_with('%')) {
                    Some((pane, file)) => (pane == id).then(|| std::path::PathBuf::from(file)),
                    None => Some(std::path::PathBuf::from(spec)),
                }
            });
            let source = match &remote {
                Some((base, rid)) => Some(Source::Remote(base.clone(), rid.clone())),
                None => path.map(Source::File),
            };
            let proxy = self.proxy.clone();
            let Some(pane) = self.chat_view.panes.get_mut(&id) else { continue };
            pane.use_source(&tab, remote.as_ref());
            if let Ok(f) = pane.feed.try_lock() {
                if pane.failed.get() != f.error.is_some() {
                    pane.failed.set(f.error.is_some());
                    self.chrome_dirty = true;
                }
                if f.front_changes != pane.front_seen.get() {
                    // 앞에 붙은 칸 수만큼 펼친 칸 번호를 민다. 처음부터 갈렸으면(`head_items` 가 줄었으면) 펼침도 버린다.
                    pane.open = match f.head_items.checked_sub(pane.head_seen) {
                        Some(shift) => pane.open.iter().map(|i| i + shift).collect(),
                        None => HashSet::new(),
                    };
                    pane.sel = None;
                    pane.cache.borrow_mut().forget();
                    pane.front_seen.set(f.front_changes);
                    pane.head_seen = f.head_items;
                    pane.anchor.set(true);
                    self.chrome_dirty = true;
                }
            }
            if pane.want_older.get() && poll_feed(Arc::clone(&pane.feed), source.clone(), proxy.clone(), true) {
                pane.want_older.set(false);
            }
            let every = if pane.failed.get() { RETRY_FAILED } else { POLL_EVERY };
            if pane.polled.is_none_or(|t| now.duration_since(t) >= every) {
                pane.polled = Some(now);
                poll_feed(Arc::clone(&pane.feed), source, proxy, false);
            }
            let version = pane.feed.try_lock().map(|f| f.version).unwrap_or(pane.painted.get());
            if version != pane.painted.get() {
                self.chrome_dirty = true;
            }
            // 고를 때 폭이 바뀌었으면 줄을 다시 펴 줄 번호가 달라졌다.
            let cols = self.chat_view.drawn.borrow().get(&id).map(|d| d.view.cols);
            if let Some(pane) = self.chat_view.panes.get_mut(&id) {
                if pane.sel.as_ref().zip(cols).is_some_and(|(s, cols)| s.cols != cols) {
                    pane.sel = None;
                }
            }
            if self.chat_view.panes.get(&id).is_some_and(|p| p.caret_goal.is_some()) {
                self.pump_chat_caret(&id);
            }
        }
        self.pump_chat_drag_scroll();
    }

    /// 대화로 보는 칸의 이번 프레임 화면 — 위는 기록에서 편 대화, 아래는 진짜 화면의 바닥. 판이 떠
    /// 바닥을 못 찾으면 None(진짜 터미널을 그린다).
    ///
    /// 입력이 같으면 지난 판을 그대로 준다 — 장마다 대화 칸마다 바닥 찾기·다시 접기·줄 복사를 새로 해, 일하는
    /// 칸이 하나라도 있으면 쉬는 대화 칸까지 매 장 다시 지었다(거울 26칸 리그에서 메인 스레드 일의 13%).
    pub(crate) fn chat_frame(&self, ws: &Workspace, pane: &PaneState, id: &str, cols: usize, rows: usize) -> Option<Rc<ChatFrame>> {
        let chat = self.chat_view.panes.get(id)?;
        if chat.failed.get() || !self.pane_can_chat(ws, id) || cols < 8 || rows < 4 {
            return None;
        }
        let src = pane.term()?;
        let tab = ws.active_tab_pid(id);
        let name = ws.pane_character.get(&tab).cloned();
        let key = chat_frame_key(chat, src, name.as_deref(), cols, rows);
        if let Some((seen, frame, older)) = chat.frame.borrow().as_ref() {
            if key == Some(*seen) {
                if *older {
                    chat.want_older.set(true);
                }
                return Some(Rc::clone(frame));
            }
        }
        let top = bottom_region(&src.cells)?;
        // 거울은 원본 칸 폭이 이 칸과 다르다 — 바닥도 이 폭으로 다시 짓는다.
        let src_cursor = (src.cursor_row as usize).checked_sub(top).map(|r| (r, src.cursor_col as usize));
        let band = &src.cells[top..band_end(&src.cells, top, src.cursor_row as usize)];
        let bottom = bottom::fit(band, src.cols as usize, src_cursor, cols);
        let region = bottom.rows.len();
        if region == 0 || region as f32 > rows as f32 * REGION_MAX {
            return None;
        }
        let face_slug = name.as_deref().and_then(crate::screenread::student_face_slug);
        if let Some(rows) = screen_banner(&src.cells[..top]) {
            *chat.banner.borrow_mut() = Some(rows);
        }
        let look = classic::Look {
            face: face_slug.is_some(),
            student: name.as_deref().and_then(theme::character_accent_any),
            banner: chat.banner.borrow().clone(),
        };
        let mut cache = chat.cache.borrow_mut();
        let mut older_left = false;
        // 내 말 칸들과 받은 쪽의 답 수 — 캐시를 이 기록으로 지은 판에서만 칸 번호가 캐시와 맞는다.
        let mut prompts: Vec<usize> = Vec::new();
        let mut replies = None;
        if let Ok(f) = chat.feed.try_lock() {
            // 앞머리가 바뀐 판은 `pump_chat_views` 가 펼침·캐시를 맞춘 뒤에 그린다.
            if f.front_changes == chat.front_seen.get() {
                // 마지막 칸은 스크롤바 자리라 대화 줄은 그만큼 좁게 접는다.
                cache.build(&f.conv, f.version, cols - scrollbar::BAR_COLS, &chat.open, &look);
                chat.painted.set(f.version);
                prompts = f.conv.items.iter().enumerate()
                    .filter(|(_, it)| matches!(it, parse::Item::Bubble { user: true, .. }))
                    .map(|(i, _)| i)
                    .collect();
                replies = Some(f.conv.items.iter().skip(f.head_items).filter(|it| matches!(it, parse::Item::Bubble { user: false, .. })).count());
            }
            older_left = f.start > 0;
        }
        let total = cache.lines.len();
        let student = face_slug.is_some() && theme::character_appearance();
        let room = stand_room(student, &bottom.rows, &cache.lines, chat.back.get() == 0)
            .filter(|room| rows >= region + room + 4)
            .unwrap_or(0);
        let hist_rows = rows.saturating_sub(region + room).max(1);
        let max_back = total.saturating_sub(hist_rows);
        let mut back = chat.back.get();
        // 아래에 덧붙은 줄만큼 올려 보던 자리를 지킨다. 앞 쪽은 위에 붙으니 아래 기준 자리가 그대로다.
        if back > 0 && total > chat.total.get() && !chat.anchor.replace(false) {
            back += total - chat.total.get();
        }
        if let Some(line) = chat.jump.take().and_then(|item| cache.line_of(item)) {
            back = total.saturating_sub(line + hist_rows);
        }
        let back = back.min(max_back);
        chat.back.set(back);
        chat.total.set(total);
        let first = total.saturating_sub(hist_rows + back);
        let shown = &cache.lines[first..(first + hist_rows).min(total)];
        let mut cells: Vec<Vec<GridCell>> = Vec::with_capacity(rows);
        let mut toggles = Vec::with_capacity(hist_rows);
        let mut faces = Vec::new();
        for (i, l) in shown.iter().enumerate() {
            let mut row = l.cells.clone();
            row.resize(cols, GridCell::blank());
            cells.push(row);
            toggles.push(l.toggle);
            if let Some(face) = l.face.filter(|f| i + f.rows as usize <= hist_rows) {
                faces.push((i, face));
            }
        }
        while cells.len() < hist_rows {
            cells.push(vec![GridCell::blank(); cols]);
            toggles.push(None);
        }
        // 받은 쪽 첫머리에 두 화면 안으로 다가가면 앞 쪽을 받는다 — 닿기 전에 대개 와 있다.
        let wants_older = older_left && first < hist_rows * 2;
        if wants_older {
            chat.want_older.set(true);
        }
        if older_left && first == 0 {
            cells[0] = loading_row("  ↑ 앞 대화를 불러오는 중…", cols);
            toggles[0] = None;
        }
        let fresh = match (back, replies) {
            (0, _) => {
                chat.left_at.set(None);
                0
            }
            (_, Some(now)) => {
                let at = chat.left_at.get().filter(|&at| at <= now).unwrap_or(now);
                chat.left_at.set(Some(at));
                now - at
            }
            (_, None) => 0,
        };
        let asking = crate::screenread::prompt_box(&src.cells).is_none();
        let (sticky, pill) = if back > 0 {
            overlay_scrolled(&cache, &prompts, first, fresh, asking, &mut cells, &mut toggles, &mut faces)
        } else {
            (None, None)
        };
        // 코덱스 사람 말 칸 바탕은 코덱스가 터미널 바탕에서 섞어 낸 값이다 — 진짜 화면에서 읽어 둔 것을 쓴다.
        if let Some(crate::screenread::PromptBox::Filled { rows: input }) = crate::screenread::prompt_box(&src.cells) {
            if let Some(seen) = codex_prompt_bg(&src.cells, input) {
                *chat.prompt_bg.borrow_mut() = Some(seen);
            }
            let fill = chat.prompt_bg.borrow().clone().unwrap_or_else(codex_prompt_guess);
            let mark = codex::PROMPT_FILL.color();
            for c in cells.iter_mut().flatten().filter(|c| c.bg == mark) {
                c.bg = fill.clone();
            }
        }
        cells.extend(std::iter::repeat_n(vec![GridCell::blank(); cols], room));
        cells.extend(bottom.rows);
        cells.truncate(rows);
        let lift = hist_rows + room;
        let cursor = bottom.cursor.filter(|(r, _)| lift + r < rows).map(|(r, c)| ((lift + r) as u16, c as u16));
        let view = select::View { first, hist: hist_rows, total, bottom: rows.saturating_sub(hist_rows), cols };
        let term = TerminalPane {
            rows: rows as u16,
            cols: cols as u16,
            cells,
            cursor_row: cursor.map_or(0, |c| c.0),
            cursor_col: cursor.map_or(0, |c| c.1),
            cursor_visible: src.cursor_visible && cursor.is_some(),
            cursor_style: src.cursor_style,
            alt_screen: src.alt_screen,
            app_cursor: src.app_cursor,
            bracketed_paste: src.bracketed_paste,
            laid_out: true,
            // 합성 재사용이 같은 판인지를 이 번호로 안다.
            revision: crate::next_term_revision(),
            ..Default::default()
        };
        let caret = cursor.map(|(r, c)| (r as usize, c as usize));
        let frame = Rc::new(ChatFrame { term, faces, face_slug, hist_rows, toggles, caret, view, sticky, pill });
        *chat.frame.borrow_mut() = key.map(|key| (key, Rc::clone(&frame), wants_older));
        Some(frame)
    }

    /// 렌더가 그린 대화 칸을 적는다 — 다음 입력이 이 자리를 본다.
    pub(crate) fn note_chat_frame(&self, id: &str, frame: &Rc<ChatFrame>, rect: Rect, cell: (f32, f32)) {
        self.chat_view.drawn.borrow_mut().insert(
            id.to_string(),
            Drawn {
                rect,
                cell,
                hist_rows: frame.hist_rows,
                toggles: frame.toggles.clone(),
                frame: Rc::clone(frame),
                cursor: frame.term.cursor_visible.then_some((frame.term.cursor_row as usize, frame.term.cursor_col as usize)),
                caret: frame.caret,
                view: frame.view,
                sticky: frame.sticky,
                pill: frame.pill,
            },
        );
    }

    /// 이번 프레임 그리기 전에 지난 자리를 비운다 — 판이 떠 터미널로 간 칸이 남지 않게.
    pub(crate) fn clear_chat_frames(&self) {
        self.chat_view.drawn.borrow_mut().clear();
    }

    /// 대화 칸이 그린 격자 — 끌어 선택한 글을 복사할 때 터미널 격자 대신 읽는다.
    pub(crate) fn chat_view_rows(&self, id: &str) -> Option<Vec<Vec<GridCell>>> {
        self.chat_view.drawn.borrow().get(id).map(|d| d.rows().to_vec())
    }

    /// 대화 칸에 그린 (커서 칸, 격자 폭) — 원본 격자와 크기·자리가 달라 커서를 따로 옮겨 그린다.
    pub(crate) fn chat_view_cursor(&self, id: &str) -> Option<(Option<(usize, usize)>, usize)> {
        self.chat_view.drawn.borrow().get(id).map(|d| (d.cursor, d.rows().first().map_or(0, Vec::len)))
    }

    /// 대화 칸에 그린 격자에서 그 픽셀의 (칸, 열, 행)과 보이는 격자 — 링크는 원본 글자판이 아니라 이것에서 찾는다.
    pub(crate) fn chat_view_cell(&self, x: f32, y: f32) -> Option<(String, u16, u16, Vec<Vec<GridCell>>)> {
        let drawn = self.chat_view.drawn.borrow();
        drawn.iter().find_map(|(id, d)| {
            let (rx, ry, rw, rh) = d.rect;
            if x < rx || x >= rx + rw || y < ry || y >= ry + rh || d.cell.0 <= 0.0 || d.cell.1 <= 0.0 {
                return None;
            }
            Some((id.clone(), ((x - rx) / d.cell.0) as u16, ((y - ry) / d.cell.1) as u16, d.rows().to_vec()))
        })
    }

    fn chat_view_at(&self, x: f32, y: f32) -> Option<(String, Option<usize>)> {
        let drawn = self.chat_view.drawn.borrow();
        drawn.iter().find_map(|(id, d)| {
            let (rx, ry, rw, rh) = d.rect;
            if x < rx || x >= rx + rw || y < ry || y >= ry + rh || d.cell.1 <= 0.0 {
                return None;
            }
            let row = ((y - ry) / d.cell.1) as usize;
            Some((id.clone(), (row < d.hist_rows).then_some(row)))
        })
    }

    /// 그 픽셀이 대화로 그린 칸 안이면 (칸, 행, 열).
    fn chat_view_hit(&self, x: f32, y: f32) -> Option<(String, usize, usize)> {
        let drawn = self.chat_view.drawn.borrow();
        drawn.iter().find_map(|(id, d)| {
            let (rx, ry, rw, rh) = d.rect;
            if x < rx || x >= rx + rw || y < ry || y >= ry + rh || d.cell.0 <= 0.0 || d.cell.1 <= 0.0 {
                return None;
            }
            let row = (((y - ry) / d.cell.1) as usize).min(d.rows().len().saturating_sub(1));
            let col = (((x - rx) / d.cell.0) as usize).min(d.view.cols.saturating_sub(1));
            Some((id.clone(), row, col))
        })
    }

    /// 리그 — 대화로 그린 격자에서 `text` 가 처음 나오는 칸 가운데 px(넓은 글자 뒤 칸은 건너 센다).
    pub(crate) fn chat_view_text_px(&self, text: &str) -> Option<(f32, f32)> {
        let want: Vec<char> = text.chars().collect();
        let drawn = self.chat_view.drawn.borrow();
        drawn.values().find_map(|d| {
            d.rows().iter().enumerate().find_map(|(r, row)| {
                let line: Vec<(usize, char)> = row.iter().enumerate().filter(|(_, c)| c.ch != '\0').map(|(i, c)| (i, c.ch)).collect();
                let at = line.windows(want.len()).position(|w| w.iter().map(|(_, ch)| *ch).eq(want.iter().copied()))?;
                let col = line[at].0;
                Some((d.rect.0 + (col as f32 + 0.5) * d.cell.0, d.rect.1 + (r as f32 + 0.5) * d.cell.1))
            })
        })
    }

    /// 리그 — `from` 이 든 대화 칸 본문 위(`top`)·아래 밖 px. 끌어 굴리기를 재현한다.
    #[cfg(target_os = "macos")]
    pub(crate) fn chat_view_edge_px(&self, from: (f32, f32), top: bool) -> Option<(f32, f32)> {
        let drawn = self.chat_view.drawn.borrow();
        let d = drawn.values().find(|d| from.0 >= d.rect.0 && from.0 < d.rect.0 + d.rect.2 && from.1 >= d.rect.1 && from.1 < d.rect.1 + d.rect.3)?;
        let y = if top { d.rect.1 - d.cell.1 * 3.0 } else { d.rect.1 + d.view.hist as f32 * d.cell.1 + d.cell.1 * 3.0 };
        Some((from.0, y))
    }

    /// 휠 — 커서 밑이 대화 칸이면 대화 줄을 굴린다(학생 앱으로 넘기지 않는다).
    pub(crate) fn chat_view_wheel(&mut self, delta: MouseScrollDelta) -> bool {
        let (cx, cy) = self.cursor_px;
        let Some((id, _)) = self.chat_view_at(cx, cy) else { return false };
        let cell_h = self.chat_view.drawn.borrow().get(&id).map_or(self.cell.h, |d| d.cell.1).max(1.0);
        let Some(pane) = self.chat_view.panes.get_mut(&id) else { return true };
        let lines = match delta {
            MouseScrollDelta::LineDelta(_, y) => (y * 3.0).round() as isize,
            MouseScrollDelta::PixelDelta(p) => {
                pane.wheel_px += p.y as f32;
                let n = (pane.wheel_px / cell_h).trunc();
                pane.wheel_px -= n * cell_h;
                n as isize
            }
        };
        if lines != 0 {
            pane.scroll_by(lines);
            self.chrome_dirty = true;
        }
        true
    }

    /// 대화 칸이 그려진 pane 의 키. 거의 다 학생 TUI 로 그대로 보낸다(false) — 이 보기가 먹는 것은
    /// 대화 줄 넘기기(PgUp·PgDn·⌥↑↓), 고른 글 늘이기(⇧ 화살표, 고른 글이 있을 때만)와 빈 입력칸의 두 번째 Esc 뿐이다.
    pub(crate) fn chat_view_key(&mut self, event: &KeyEvent) -> bool {
        use winit::keyboard::{Key, NamedKey};
        let Some(id) = self.target_pane().filter(|id| self.chat_view_showing(id)) else { return false };
        if event.state != ElementState::Pressed || crate::input::is_modifier_key(event) {
            return false;
        }
        let (shift, alt) = (self.modifiers.shift_key(), self.modifiers.alt_key());
        let plain = !self.modifiers.super_key() && !self.modifiers.control_key();
        if let (true, Key::Named(arrow @ (NamedKey::ArrowUp | NamedKey::ArrowDown | NamedKey::ArrowLeft | NamedKey::ArrowRight))) =
            (plain, &event.logical_key)
        {
            let step = match arrow {
                NamedKey::ArrowUp | NamedKey::ArrowDown => select::Step::Line(*arrow == NamedKey::ArrowDown),
                _ if alt => select::Step::Word(*arrow == NamedKey::ArrowRight),
                _ => select::Step::Char(*arrow == NamedKey::ArrowRight),
            };
            if shift && self.chat_view_extend(&id, step) {
                return true;
            }
            if alt && !shift && matches!(arrow, NamedKey::ArrowUp | NamedKey::ArrowDown) {
                return self.chat_view_jump_turn(&id, *arrow == NamedKey::ArrowDown);
            }
        }
        let page = self.chat_view.drawn.borrow().get(&id).map_or(10, |d| d.hist_rows.saturating_sub(2).max(1)) as isize;
        let quiet = self.chat_input_empty(&id) && !self.pane_activity.get(&id).is_some_and(|a| a.state.is_busy());
        let Some(pane) = self.chat_view.panes.get_mut(&id) else { return false };
        match &event.logical_key {
            Key::Named(NamedKey::PageUp) => pane.scroll_by(page),
            Key::Named(NamedKey::PageDown) => pane.scroll_by(-page),
            Key::Named(NamedKey::Escape) => {
                let now = Instant::now();
                let twice = pane.esc_at.is_some_and(|t| now.duration_since(t) < ESC_TWICE);
                pane.esc_at = Some(now);
                if !(twice && quiet) {
                    return false;
                }
                pane.esc_at = None;
            }
            _ => {
                // 치기 시작하면 터미널처럼 맨 아래로 돌아온다.
                pane.back.set(0);
                return false;
            }
        }
        self.selection = None;
        self.chrome_dirty = true;
        true
    }

    /// 진짜 화면의 입력칸이 비었나 — 흐린 글(제안)만 있으면 빈 것이다.
    fn chat_input_empty(&self, id: &str) -> bool {
        let Ok(ws) = self.ws.lock() else { return false };
        let Some(t) = ws.panes.get(id).and_then(|p| p.term()) else { return false };
        let Some(pb) = crate::screenread::prompt_box(&t.cells) else { return false };
        pb.rows().all(|r| {
            t.cells[r]
                .iter()
                .skip_while(|c| matches!(c.ch, ' ' | '\0'))
                .skip(1)
                .all(|c| matches!(c.ch, ' ' | '\0' | '\u{a0}') || c.dim)
        })
    }

    /// Info 「내 프롬프트」의 그 질문을 이 보기 맨 위에 세운다. `text` 는 목록 글, `nth` 는 같은 글 중 몇 번째.
    pub(crate) fn chat_view_jump(&mut self, id: &str, text: &str, nth: usize) -> bool {
        let Some(pane) = self.chat_view.panes.get(id) else { return false };
        let item = pane.feed.lock().ok().and_then(|f| {
            let own = crate::info_prompts::own_prompt_items(&f.conv.items);
            own.into_iter().filter(|(_, p)| p.text == text).nth(nth).map(|(i, _)| i)
        });
        let Some(item) = item else { return false };
        pane.jump.set(Some(item));
        self.selection = None;
        self.chrome_dirty = true;
        if let Some(w) = &self.window {
            w.request_redraw();
        }
        true
    }
}

impl App {
    pub(crate) fn run_pending_autochat(&mut self) {
        if self.chat_view.auto.is_none() {
            let start = Instant::now();
            let plan = std::env::var("KASATERM_AUTOCHAT").unwrap_or_default();
            let steps = plan
                .split(';')
                .filter_map(|part| {
                    let (ms, step) = part.trim().split_once(':')?;
                    let at = start + std::time::Duration::from_millis(ms.trim().parse().ok()?);
                    let (name, arg) = step.split_once('=').unwrap_or((step, ""));
                    let step = match name.trim() {
                        "toggle" => AutoStep::Toggle(Some(arg.trim()).filter(|a| !a.is_empty()).map(str::to_string)),
                        "open" => AutoStep::OpenAll,
                        "scroll" => AutoStep::Scroll(arg.trim().parse().ok()?),
                        "zoom" => AutoStep::Zoom(arg.trim().parse().ok()?),
                        "hovermenu" => AutoStep::HoverMenu,
                        "jump" => AutoStep::Jump(arg.trim().parse().ok()?),
                        "bar" => {
                            let (a, b) = arg.split_once('>')?;
                            AutoStep::Bar(a.trim().parse().ok()?, b.trim().parse().ok()?)
                        }
                        _ => return None,
                    };
                    Some((at, step))
                })
                .collect();
            self.chat_view.auto = Some(steps);
        }
        let now = Instant::now();
        let due: Vec<AutoStep> = match self.chat_view.auto.as_mut() {
            Some(steps) if steps.iter().any(|(at, _)| *at <= now) => {
                let (due, rest): (Vec<_>, Vec<_>) = std::mem::take(steps).into_iter().partition(|(at, _)| *at <= now);
                *steps = rest;
                due.into_iter().map(|(_, s)| s).collect()
            }
            _ => return,
        };
        // 거울 리그에서는 대화로 연 칸이 초점 칸이 아닐 수 있다 — 대화 칸을 먼저 고른다.
        let chat = self.chat_view.panes.keys().min().cloned();
        let Some(id) = self.target_pane().filter(|id| self.chat_view_on(id)).or(chat).or_else(|| self.target_pane()) else { return };
        for step in due {
            match step {
                AutoStep::Toggle(pane) => self.toggle_chat_view(pane.as_deref().unwrap_or(&id)),
                AutoStep::OpenAll => {
                    if let Some(pane) = self.chat_view.panes.get_mut(&id) {
                        let n = pane.feed.lock().map(|f| f.conv.items.len()).unwrap_or(0);
                        pane.open.extend(0..n);
                    }
                }
                AutoStep::Scroll(lines) => {
                    if let Some(pane) = self.chat_view.panes.get(&id) {
                        pane.back.set(lines);
                    }
                }
                AutoStep::Zoom(delta) => self.change_pane_font(delta),
                AutoStep::HoverMenu => {
                    if let Some((_, r)) = self.handle_menu_hits.iter().find(|(a, _)| *a == ActionKind::ChatView) {
                        self.cursor_px = (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0);
                    }
                }
                AutoStep::Jump(n) => {
                    let target = self.chat_view.panes.get(&id).and_then(|p| {
                        let f = p.feed.lock().ok()?;
                        crate::info_prompts::own_prompt_items(&f.conv.items).get(n).map(|(_, p)| p.text.clone())
                    });
                    if let Some(text) = target {
                        self.chat_view_jump(&id, &text, 0);
                    }
                }
                AutoStep::Bar(from, to) => self.chat_bar_auto(from, to),
            }
            eprintln!("[autochat] step on {id}");
        }
        self.chrome_dirty = true;
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 학생이 설 자리 — 서 있는 그림 세 줄이 글을 안 덮게 바닥 위를 비운다. 입력창 테두리가 바닥 첫 줄이면 발판까지 세 줄,
    /// effort·스피너 줄이 발판이면 두 줄, 대화 끝의 빈 줄은 빼고, 올려 보는 동안은 그대로 다 비운다.
    #[test]
    fn the_rows_above_the_input_box_are_kept_clear_for_the_student() {
        let rule = row(&"─".repeat(30));
        let effort = row(&format!("{}◉ xhigh · /effort", " ".repeat(14)));
        let text = classic::Line { cells: row("마지막 답"), toggle: None, face: None };
        let blank = classic::Line { cells: vec![GridCell::blank(); 30], toggle: None, face: None };
        let ends_in_text = [blank.clone(), text.clone()];
        let ends_in_blank = [text.clone(), blank.clone()];
        assert_eq!(stand_room(true, &[rule.clone()], &ends_in_text, true), Some(3));
        assert_eq!(stand_room(true, &[effort.clone(), rule.clone()], &ends_in_text, true), Some(2));
        assert_eq!(stand_room(true, &[rule.clone()], &ends_in_blank, true), Some(2), "끝의 빈 줄만큼 덜");
        assert_eq!(stand_room(true, &[rule.clone()], &ends_in_blank, false), Some(3), "올려 볼 땐 끝 줄이 화면 끝이 아니다");
        assert_eq!(stand_room(false, &[rule], &ends_in_text, true), None, "학생 그림이 없는 칸");
    }

    /// 올려 보는 동안 대화 줄 맨 아래 가운데에 풀스크린 claude 의 알약 — 떠난 뒤 온 답 수·기다리는 선택지가 글을 바꾸고,
    /// 걸친 넓은 글자의 남은 반쪽은 비운다.
    #[test]
    fn a_scrolled_view_puts_the_jump_pill_in_the_middle_of_the_last_row() {
        let cache = classic::Cache::default();
        let text_of = |cells: &[GridCell]| cells.iter().map(|c| c.ch).collect::<String>();
        for (fresh, asking, want) in [
            (0, false, " Jump to bottom ↓ "),
            (1, false, " 1 new message ↓ "),
            (3, false, " 3 new messages ↓ "),
            (3, true, " Waiting for your answer ↓ "),
        ] {
            let mut cells = vec![vec![GridCell::blank(); 41]; 5];
            let (mut toggles, mut faces) = (vec![None; 5], Vec::new());
            let (sticky, pill) = overlay_scrolled(&cache, &[], 0, fresh, asking, &mut cells, &mut toggles, &mut faces);
            assert_eq!(sticky, None, "위에 내 말이 없으면 맨 위 줄은 그대로");
            let (row, a, b) = pill.expect("알약");
            assert_eq!(row, 4);
            assert_eq!(text_of(&cells[4][a..b]), want);
            let room = 41 - scrollbar::BAR_COLS;
            assert_eq!(a, (room - want.chars().count()) / 2, "스크롤바 칸을 뺀 폭의 가운데");
        }
        let mut cells = vec![vec![GridCell::blank(); 41]; 5];
        let start = (41 - scrollbar::BAR_COLS - " Jump to bottom ↓ ".chars().count()) / 2;
        cells[4][start - 1].ch = '한';
        cells[4][start].ch = '\0';
        let (mut toggles, mut faces) = (vec![None; 5], Vec::new());
        overlay_scrolled(&cache, &[], 0, 0, false, &mut cells, &mut toggles, &mut faces);
        assert_eq!(cells[4][start - 1].ch, ' ', "반만 덮인 넓은 글자는 비운다");
    }

    /// 원본 화면·보던 자리가 같은 동안만 지난 판을 다시 쓰고, 짓는 동안 소비되는 옮기기가 걸리면 새로 짓는다.
    #[test]
    fn a_chat_frame_is_reused_only_while_its_inputs_stay() {
        let chat = ChatPane::new();
        let src = TerminalPane { revision: 7, ..Default::default() };
        let key = chat_frame_key(&chat, &src, Some("학생"), 80, 24);
        assert!(key.is_some());
        assert_eq!(key, chat_frame_key(&chat, &src, Some("학생"), 80, 24));
        let moved = TerminalPane { revision: 8, ..Default::default() };
        assert_ne!(key, chat_frame_key(&chat, &moved, Some("학생"), 80, 24), "원본 화면");
        assert_ne!(key, chat_frame_key(&chat, &src, Some("학생"), 80, 30), "칸 크기");
        chat.back.set(3);
        assert_ne!(key, chat_frame_key(&chat, &src, Some("학생"), 80, 24), "보던 자리");
        chat.back.set(0);
        chat.jump.set(Some(1));
        assert_eq!(chat_frame_key(&chat, &src, Some("학생"), 80, 24), None, "옮기기");
    }

    fn row(text: &str) -> Vec<GridCell> {
        let mut out = Vec::new();
        for ch in text.chars() {
            let mut c = GridCell::blank();
            c.ch = ch;
            out.push(c);
            if unicode_width::UnicodeWidthChar::width(ch) == Some(2) {
                let mut spacer = GridCell::blank();
                spacer.ch = '\0';
                out.push(spacer);
            }
        }
        out
    }

    fn screen(lines: &[&str], width: usize) -> Vec<Vec<GridCell>> {
        lines
            .iter()
            .map(|l| {
                let mut r = row(l);
                r.resize(width, GridCell::blank());
                r
            })
            .collect()
    }

    #[test]
    fn the_bottom_starts_at_the_spinner_above_the_input_box() {
        let rule = "─".repeat(40);
        let s = screen(&["⏺ 답", "", "✻ Cogitating… (3s · esc to interrupt)", "", &rule, "❯ ", &rule, "  상태줄"], 40);
        assert_eq!(bottom_region(&s), Some(2));
        let idle = screen(&["⏺ 답", "", "", &rule, "❯ ", &rule, "  상태줄"], 40);
        assert_eq!(bottom_region(&idle), Some(3));
    }

    #[test]
    fn slash_suggestions_above_the_claude_composer_remain_visible() {
        let rule = "─".repeat(60);
        let s = screen(&["answer", "", "  ❯ /model    Switch model",
            "    /effort   Set the model's effort level", &rule, "❯ /mod", &rule, "  auto mode on"], 60);
        assert_eq!(bottom_region(&s), Some(2));
    }

    #[test]
    fn claude_model_and_effort_panels_keep_the_title_and_footer() {
        let rule = "▔".repeat(64);
        for title in ["  Select model", "  Effort"] {
            let rows = ["answer", "", &rule, title, "", "  ❯ 1. Default (recommended)",
                "  s to use this session only · Enter to save · Esc to cancel"];
            let s = screen(&rows, 64);
            let top = bottom_region(&s).unwrap();
            assert_eq!((top, band_end(&s, top, 5)), (2, 7));
        }
    }

    #[test]
    fn a_question_window_in_place_of_the_input_box_is_the_bottom() {
        let rule = "─".repeat(40);
        let s = screen(&["⏺ 답", "", &rule, " ☐ 색", "좋아하는 색?", "❯ 1. 빨강", "  2. 파랑", "Enter to select · Esc to cancel"], 40);
        assert_eq!(bottom_region(&s), Some(2));
    }

    /// 커서가 칸막이 아래 「Chat about this」에 가 있어도 창 머리는 질문 위 가로줄이다. 고른 보기 바로 위 가로줄을
    /// 머리로 잡던 때는 칸막이 아래 두 줄만 옮겨 와 질문과 보기가 사라졌다(2026-11-18 PC 거울).
    #[test]
    fn the_blank_rows_under_a_short_session_are_not_part_of_the_bottom() {
        let rule = "─".repeat(40);
        let mut lines = vec![" ▐▛███▛█   Claude Code", "", &rule, "❯ ", &rule, "  상태줄"];
        lines.extend(std::iter::repeat_n("", 30));
        let s = screen(&lines, 40);
        let top = bottom_region(&s).unwrap();
        assert_eq!((top, band_end(&s, top, 3)), (2, 6));
        assert_eq!(band_end(&s, top, 9), 10, "빈 줄에 선 커서 줄까지는 남긴다");
    }

    #[test]
    fn a_question_window_keeps_its_head_whichever_option_is_current() {
        let rule = "─".repeat(40);
        let options = ["1. [ ] 잘림", "     아래 줄이 잘림", "2. [ ] 다름", "     옛 내용", "3. [ ] Type something", "     Submit"];
        for current in [0usize, 4, 6] {
            let mut lines: Vec<String> = vec!["⏺ 답".into(), "".into(), rule.clone(), " ☐ 이상한 점".into(), "".into(), "어떤 점이 이상한가요?".into(), "".into()];
            for (k, o) in options.iter().enumerate() {
                let mark = if k == current { "❯ " } else { "  " };
                lines.push(if o.starts_with(' ') { o.to_string() } else { format!("{mark}{o}") });
            }
            lines.push(rule.clone());
            lines.push(format!("{}4. Chat about this", if current == 6 { "❯ " } else { "  " }));
            lines.push("".into());
            lines.push("Enter to select · ↑/↓ to navigate · Esc to cancel".into());
            let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
            assert_eq!(bottom_region(&screen(&refs, 40)), Some(2), "current option row {current}");
        }
    }

    #[test]
    fn a_window_taller_than_the_screen_starts_at_the_top() {
        let s = screen(&[" │ mkdir -p", "╌".repeat(40).as_str(), " Do you want to proceed?", " ❯ 1. Yes", "   2. No", "", " Esc to cancel"], 40);
        assert_eq!(bottom_region(&s), Some(0));
    }

    #[test]
    fn a_panel_without_input_or_menu_falls_back_to_the_terminal() {
        let s = screen(&["   Settings  Status   Config", "   ❯ Auto-compact      true", "   Type to filter · Esc to clear"], 40);
        assert_eq!(bottom_region(&s), None);
    }

    #[test]
    fn rules_are_redrawn_across_the_wider_pane_keeping_the_session_label() {
        let label = format!("{} 작업 이름 ─", "─".repeat(20));
        let right = format!("{}◉ xhigh", " ".repeat(25));
        let src = screen(&[&label, &right], 32);
        let fitted = bottom::fit(&src, 32, None, 50);
        let text = row_text(&fitted.rows[0]);
        assert_eq!(fitted.rows[0].len(), 50);
        assert!(text.trim_end().ends_with(" 작업 이름 ─"), "{text}");
        assert!(text.starts_with(&"─".repeat(38)), "{text}");
        assert_eq!(fitted.rows[1].iter().position(|c| c.ch == '◉'), Some(43));
    }

    #[test]
    fn a_fresh_session_shows_the_banner_seen_on_screen() {
        let rule = "─".repeat(40);
        let rows = [" ▐▛███▛█   Claude Code v2.1.299", "▝▜██████▀  Opus 5.5 with xhigh effort", " ▝▝   ▝▝   /w"];
        let s = screen(&[rows[0], rows[1], rows[2], "", "", &rule, "❯ ", &rule], 40);
        let top = bottom_region(&s).unwrap();
        let banner = screen_banner(&s[..top]).unwrap();
        let mut cache = classic::Cache::default();
        let look = classic::Look { face: false, student: None, banner: Some(banner) };
        cache.build(&parse::Conversation::default(), 1, 40, &HashSet::new(), &look);
        let got: Vec<String> = cache.lines.iter().map(|l| row_text(&l.cells).trim_end().to_string()).collect();
        assert_eq!(got, [rows[0], rows[1], rows[2], ""]);
        let codex = screen(&["", "  >_ OpenAI Codex (v0.162.1)", "     /w", ""], 40);
        assert_eq!(screen_banner(&codex).map(|b| b.len()), Some(2));
    }

    #[test]
    fn a_short_transcript_keeps_its_first_line_and_appends_whole_lines() {
        let dir = std::env::temp_dir().join(format!("kasaterm-chat-read-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.jsonl");
        std::fs::write(&path, "{\"a\":1}\n{\"b\":2}\n").unwrap();
        let first = crate::socket::read_incremental(&path, 0).unwrap();
        assert!(first.raw.starts_with("{\"a\":1}"), "{:?}", first.raw);
        std::fs::write(&path, "{\"a\":1}\n{\"b\":2}\n{\"c\":3}\n{\"d\"").unwrap();
        let next = crate::socket::read_incremental(&path, first.offset).unwrap();
        assert_eq!(next.raw, "{\"c\":3}\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
