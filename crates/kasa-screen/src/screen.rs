//! GUI-agnostic screen snapshot types — the vocabulary every terminal backend
//! (kasa-pty, the legacy tmux bridge) emits and every renderer consumes.

use serde::{Deserialize, Serialize};
use unicode_width::UnicodeWidthChar;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Color {
    Default,
    Idx(u8),
    Rgb(u8, u8, u8),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    /// One glyph per cell. `'\0'` is the blank/wide-char-spacer sentinel.
    /// A single `char` (4 bytes, inline) instead of a `String` avoids a heap
    /// allocation per cell — with millions of cells across scrollback + diff
    /// copies, the per-cell `String` was the dominant RSS cost.
    pub ch: char,
    pub fg: Color,
    pub bg: Color,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
    pub dim: bool,
    /// SGR 8 (conceal) — 글리프를 그리지 않되 텍스트 추출(visible_text 등)에는 남는다.
    /// statusline 이 세션 id 마커(`⟦sid8⟧`)를 화면에 안 보이게 실어 보내는 채널:
    /// kasaterm 은 그리드에서 읽고, 사용자는 못 본다. 구버전 스냅샷 호환 위해 default.
    #[serde(default)]
    pub hidden: bool,
    /// 이 칸에서 줄이 **소프트 랩**됐다(alacritty `WRAPLINE`) — 다음 행 첫 칸이 이
    /// 줄의 이어짐이라는 뜻. 링크 감지가 좁은 창에서 두 줄로 꺾인 주소를 하나로 잇는
    /// 근거다(2026-09-07 지적 「창 좁아지면 링크 인식이 이상하게 된다」). 행의 마지막
    /// 칸에만 선다. 옛 스냅샷·레거시 브리지는 이 표식이 없어 default(false).
    #[serde(default)]
    pub wrapped: bool,
    /// Padding before a wide glyph which wrapped to the next row. This cell
    /// occupies screen space but is not a space from the terminal's text.
    #[serde(default)]
    pub leading_wide_spacer: bool,
    /// OSC 8 하이퍼링크 대상. 하네스가 경로를 숨기고 이름만 보여 주는 링크는 글자만으로 찾을 수 없다.
    /// 원격 거울은 ANSI 로 다시 그려 받으므로 직렬화에 싣지 않는다.
    #[serde(skip)]
    pub link: Option<std::sync::Arc<str>>,
}

impl Cell {
    pub fn blank() -> Self {
        Self {
            ch: ' ',
            fg: Color::Default,
            bg: Color::Default,
            bold: false,
            italic: false,
            underline: false,
            inverse: false,
            dim: false,
            hidden: false,
            wrapped: false,
            leading_wide_spacer: false,
            link: None,
        }
    }
}

pub type Row = Vec<Cell>;

/// OSC 1337 인라인 이미지 한 장의 이번 프레임 뷰포트 배치. PTY 쪽이 내용 절대
/// 줄 앵커를 쥐고 프레임마다 화면 좌표로 환산해 싣는다 — 스크롤 상태의 정본이
/// alacritty Term 이라, GUI 가 따로 계산하면 반드시 어긋난다. GUI 는 받은
/// 자리에 그리기만 한다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InlineImageView {
    /// pane 안에서 안정적인 식별자 — 같은 그림의 재전송(자리 이동)에도 유지돼
    /// GUI 텍스처 캐시가 산다.
    pub id: u64,
    /// 원본 임시 파일(PNG/JPEG). GUI 가 읽어 텍스처로 올린다.
    pub path: String,
    /// 이미지 상단의 뷰포트 행 — 스크롤로 위가 잘리면 음수.
    pub row: i32,
    pub col: u16,
    /// 차지하는 셀 폭·높이(송신측 width=<cells> + 픽셀 비율).
    pub cols: u16,
    pub rows: u16,
    /// kitty 그림이면 상자 안에서 실제로 보이는 칸. 그림은 상자에 비율을 지켜
    /// 맞추고(작으면 키운다) 이 칸 밖은 잘라 낸다 — 글자 칸 자리표시는 글처럼
    /// 일부 줄만 화면에 남거나 다른 글에 덮이므로 상자 전체를 그리면 남의 글을
    /// 가린다. `None` 은 OSC 1337(원본 크기까지만, pane 이 자른다).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<CellClip>,
    /// kitty 놓기의 z. 0 아래면 글자 아래(칸 기본 배경 위)에, 그 밖은 글자 위에 그린다. OSC 1337 은 0.
    #[serde(default, skip_serializing_if = "is_zero_z")]
    pub z: i32,
    /// kitty 그림 내용의 해시. 같은 그림이 id 만 바꿔 다시 오면(학생 얼굴이 답마다 새 id) GUI 가 텍스처 하나를 나눠
    /// 쓴다. 0 은 모름(OSC 1337·이전 버전) — 그때는 id 로 가른다.
    #[serde(default, skip_serializing_if = "is_zero_digest")]
    pub digest: u64,
}

fn is_zero_z(z: &i32) -> bool {
    *z == 0
}

fn is_zero_digest(digest: &u64) -> bool {
    *digest == 0
}

/// 뷰포트 칸 사각형.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CellClip {
    pub row: i32,
    pub col: u16,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorStyle {
    Block,
    Beam,
    Underline,
    HollowBlock,
}

/// Screen diff sent from the flusher thread to consumers.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScreenUpdate {
    /// True only for a frame parsed from live input, never saved history/resize.
    #[serde(default)]
    pub live_output: bool,
    /// External connection epoch, stamped after parsing a complete frame.
    #[serde(default)]
    pub output_generation: u64,
    pub pane_id: String,
    pub rows: u16,
    pub cols: u16,
    /// Only changed rows. On size change this contains every row.
    pub dirty: Vec<(u16, Row)>,
    pub cursor_row: u16,
    pub cursor_col: u16,
    pub cursor_visible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_style: Option<CursorStyle>,
    pub alt_screen: bool,
    /// True when the inner app enabled any xterm mouse-reporting mode
    /// (DECSET 1000/1002/1003/1006). Lets the host translate wheel
    /// events into proper mouse escapes instead of bouncing them off
    /// arrow keys or PgUp/PgDn, which page-jumps in claude TUI.
    pub mouse_enabled: bool,
    /// True when the app requested SGR encoding (DECSET 1006). Without
    /// this we'd have to fall back to the legacy X10 encoding which
    /// claude doesn't parse reliably.
    pub mouse_sgr: bool,
    /// DECSET 1003(any-event) — 버튼을 안 눌러도 움직임을 알려 달라는 앱. 호스트는 이때만
    /// 호버 이동을 보낸다. 1000·1002 만 켠 앱에 이동을 흘리면 받을 준비가 없는 입력이 된다.
    #[serde(default)]
    pub mouse_motion: bool,
    /// True when the inner app enabled DECCKM (application cursor keys,
    /// DECSET 1). In this mode plain arrow keys must be sent as SS3
    /// (`ESC O A`) not CSI (`ESC [ A`) — claude code / vim / readline
    /// turn it on, and a CSI arrow silently no-ops their line navigation.
    pub app_cursor: bool,
    /// True when the inner app enabled bracketed paste (DECSET 2004).
    /// The host must wrap a paste in `ESC[200~ … ESC[201~` **only** then —
    /// an app that never asked for it receives those bytes as literal input
    /// (사용자: `claude auth login` 의 코드 프롬프트가 "Invalid code" 로 튕겼다).
    pub bracketed_paste: bool,
    /// Window title set by shell OSC 0/2 (vt100 parser exposes it).
    pub title: Option<String>,
    /// Sentinel: the PTY reader hit EOF / error (shell or claude exited).
    /// Carries no screen data — it tells the host pump to reap this pane.
    /// Normal frames leave this false.
    pub eof: bool,
    /// Cursor (row, col) at the moment the shell emitted an OSC 133 `B`
    /// mark (prompt end / command-input start), if this frame contained
    /// one. The host uses it as the authoritative start of the editable
    /// command line for inline autosuggestion. `None` on frames without a
    /// fresh mark — the host keeps the last known one until it goes stale.
    pub prompt_end: Option<(u16, u16)>,
    /// OSC 777 `notify;Title;Body` payload captured this frame, if any. The
    /// host pump drains it into `UserEvent::Notify` (desktop alert + pane
    /// flash) and clears it. `None` on normal frames. This is the second
    /// notification entry point alongside the claude-hook → `kasaterm-cli
    /// notify` path — any shell command can fire one via
    /// `printf '\e]777;notify;Title;Body\a'`.
    pub notify: Option<(String, String)>,
    /// 이번 프레임에 뷰포트와 겹치는 인라인 이미지(OSC 1337)들. 셀-흐름 렌더가
    /// 꺼져 있거나(레거시 탭 모드) 그림이 없으면 빈 목록. 구버전 스냅샷(webterm
    /// 미러 등 직렬화 소비자) 호환 위해 default.
    #[serde(default)]
    pub inline_images: Vec<InlineImageView>,
}

impl Color {
    /// SGR 파라미터. `Default` 는 `None` — 호출부가 매 스타일 변경마다 `0`(reset)
    /// 을 먼저 쓰므로 기본색을 명시할 이유가 없다.
    fn sgr(&self, foreground: bool) -> Option<String> {
        let (base, bright, ext) = if foreground { (30, 90, 38) } else { (40, 100, 48) };
        match self {
            Color::Default => None,
            Color::Idx(i) if *i < 8 => Some((base + *i as u16).to_string()),
            Color::Idx(i) if *i < 16 => Some((bright + (*i as u16 - 8)).to_string()),
            Color::Idx(i) => Some(format!("{ext};5;{i}")),
            Color::Rgb(r, g, b) => Some(format!("{ext};2;{r};{g};{b}")),
        }
    }
}

impl Cell {
    /// 이 셀을 그리기 위한 완전한 SGR 시퀀스(항상 reset 으로 시작).
    ///
    /// 차분 갱신(이전 속성에서 바뀐 것만 끄고 켜기)이 더 짧지만, 끄는 코드를
    /// 하나라도 빠뜨리면 그 속성이 화면 끝까지 번진다. 스냅샷은 접속당 한 번만
    /// 나가므로 길이보다 정확성을 산다.
    fn sgr(&self) -> String {
        let mut p = vec!["0".to_string()];
        if self.bold {
            p.push("1".into());
        }
        if self.dim {
            p.push("2".into());
        }
        if self.italic {
            p.push("3".into());
        }
        if self.underline {
            p.push("4".into());
        }
        if self.inverse {
            p.push("7".into());
        }
        if self.hidden {
            p.push("8".into());
        }
        if let Some(c) = self.fg.sgr(true) {
            p.push(c);
        }
        if let Some(c) = self.bg.sgr(false) {
            p.push(c);
        }
        format!("\x1b[{}m", p.join(";"))
    }

    fn same_sgr(&self, previous: &Self) -> bool {
        self.fg == previous.fg
            && self.bg == previous.bg
            && self.bold == previous.bold
            && self.dim == previous.dim
            && self.italic == previous.italic
            && self.underline == previous.underline
            && self.inverse == previous.inverse
            && self.hidden == previous.hidden
    }

    /// 행 끝에서 잘라내도 화면이 같은가. 배경색·밑줄·반전이 걸린 칸은 눈에
    /// 보이므로 남긴다.
    fn is_trailing_blank(&self) -> bool {
        (self.ch == ' ' || self.ch == '\0')
            && self.fg == Color::Default
            && self.bg == Color::Default
            && !self.bold
            && !self.dim
            && !self.italic
            && !self.hidden
            && !self.underline
            && self.link.is_none()
            && !self.inverse
    }
}

impl ScreenUpdate {
    /// 이 스냅샷을 xterm 이 그대로 먹는 ANSI 바이트로 굽는다.
    ///
    /// 원격 미러가 붙는 순간 화면을 채우는 용도다. 받는 쪽은 자기 VT 파서를 가진
    /// 소비자(브라우저 kasaterm.js)라, 셀을 JSON 으로 실어 보내고 렌더러를 새로 짜는
    /// 대신 터미널이 이미 아는 언어로 말한다 — 그래서 클라이언트가 이걸 받는 데
    /// 필요한 코드가 0줄이다.
    ///
    /// `dirty` 에 담긴 행만 그리므로, 화면 전체를 원하면 `force_full` 로 뜬
    /// 스냅샷을 넘겨야 한다.
    pub fn to_ansi(&self) -> Vec<u8> {
        self.to_ansi_with_wide_spacers(&[])
    }

    /// Raw-terminal callers can retain leading wide spacers without adding a
    /// field to the screen wire format, which does not represent that flag.
    pub fn to_ansi_with_wide_spacers(&self, leading_wide_rows: &[u16]) -> Vec<u8> {
        let mut out = String::new();
        // 앱이 대체 화면에 있으면 미러도 거기서 시작해야 한다. 안 그러면 앱이
        // 빠져나갈 때 보내는 `?1049l` 이 미러에선 짝이 없는 복귀가 된다.
        if self.alt_screen {
            out.push_str("\x1b[?1049h");
        }
        // 앱이 켜 둔 입력 모드도 다시 켠다. 켜는 바이트는 붙기 전에 지나가 다시 안 온다 — 늦게 붙은 거울은
        // 마우스를 몰라 휠이 원본 앱에 안 가고 거울 안에서만 굴렀다(풀스크린 claude, 2026-10-13).
        for (on, mode) in [
            (self.mouse_enabled, "1000"),
            (self.mouse_motion, "1003"),
            (self.mouse_sgr, "1006"),
            (self.app_cursor, "1"),
            (self.bracketed_paste, "2004"),
        ] {
            if on {
                out.push_str(&format!("\x1b[?{mode}h"));
            }
        }
        out.push_str("\x1b[H\x1b[2J");

        let mut continued_at = None;
        for (row, cells) in &self.dirty {
            let Some(body) = row_ansi(cells) else {
                continue;
            };
            if continued_at != Some(*row) {
                out.push_str(&format!("\x1b[{};1H", row + 1));
            }
            out.push_str(&body);
            continued_at = None;
            if cells.last().is_some_and(|cell| cell.wrapped)
                && cells.len() == self.cols as usize
                && row.saturating_add(1) < self.rows
            {
                // Alacritty's HT at a pending right-margin wrap commits WRAPLINE
                // and moves to the next row without writing a synthetic glyph.
                // This also preserves a wrap into an entirely blank next row.
                // Never do this on the last screen row: scrolling would lose
                // content. Its offscreen continuation cannot affect this view.
                out.push_str(&row_wrap_ansi(cells, leading_wide_rows.contains(row)));
                continued_at = Some(row + 1);
            }
        }

        out.push_str(&format!(
            "\x1b[{};{}H",
            self.cursor_row + 1,
            self.cursor_col + 1
        ));
        if let Some(style) = self.cursor_style {
            out.push_str(match style {
                CursorStyle::Block | CursorStyle::HollowBlock => "\x1b[2 q",
                CursorStyle::Beam => "\x1b[6 q",
                CursorStyle::Underline => "\x1b[4 q",
            });
        }
        out.push_str(if self.cursor_visible {
            "\x1b[?25h"
        } else {
            "\x1b[?25l"
        });
        out.into_bytes()
    }
}

/// Commit a full-width row's soft wrap without leaving any synthetic glyph.
/// A wide glyph at the rightmost column also recreates the leading-wide-spacer
/// flag. Clear its temporary next-row glyph before painting the real next row;
/// overwriting a wide glyph directly would clear that previous-row flag again.
/// Call only when advancing a row is safe (never the bottom visible row).
pub fn row_wrap_ansi(cells: &[Cell], leading_wide: bool) -> String {
    if leading_wide && cells.len() >= 2 {
        let style = cells.last().unwrap().sgr();
        format!("\r\x1b[{}C{style}界\r\x1b[0m\x1b[2K", cells.len() - 1)
    } else {
        "\t".into()
    }
}

/// 한 행을 SGR 포함 ANSI 로 굽는다(끝은 `\x1b[0m`). 커서 이동은 호출자 몫이라
/// 화면 행(`to_ansi`)과 스크롤백 행(연속 출력으로 흘리는 쪽) 이 같이 쓴다.
/// 기본 스타일의 꼬리 공백은 걷지만, 소프트랩 행은 마지막 칸까지 출력한다.
/// 호출자가 뒤에 HT를 보내면 오른끝의 pending wrap을 글자 추가 없이 확정한다.
pub fn row_ansi(cells: &[Cell]) -> Option<String> {
    let end = if cells.last().is_some_and(|cell| cell.wrapped) {
        cells.len()
    } else {
        cells.iter().rposition(|c| !c.is_trailing_blank()).map_or(0, |i| i + 1)
    };
    if end == 0 {
        return None;
    }
    let mut out = String::new();
    let mut style: Option<&Cell> = None;
    // 거울이 다시 그린 화면에서도 하네스가 숨긴 링크 대상을 열 수 있어야 한다.
    let mut link: Option<std::sync::Arc<str>> = None;
    // 와이드 글자가 먹은 뒷칸을 건너뛰기 위한 표시.
    let mut spacer = false;
    for cell in &cells[..end] {
        // 와이드 글자(한글·CJK)는 두 칸을 차지하고 뒷칸은 스페이서다. 그 칸을
        // 또 쓰면 글자마다 한 칸씩 밀려 자간이 벌어진다.
        //
        // ⚠️ 스페이서를 **문자로는 못 가려낸다** — `convert_cell` 이 alacritty 의
        // `'\0'` 을 공백으로 바꿔 넘기기 때문에 진짜 공백과 똑같이 생겼다. 대신
        // 앞 글자의 폭으로 판정한다: 그리드에서 와이드 글자 다음 칸은 반드시
        // 스페이서이므로(터미널 그리드의 불변식) 이 추론은 항상 맞다.
        if spacer {
            spacer = false;
            continue;
        }
        if style.is_none_or(|previous| !cell.same_sgr(previous)) {
            out.push_str(&cell.sgr());
            style = Some(cell);
        }
        if cell.link != link {
            out.push_str(&format!("\x1b]8;;{}\x1b\\", cell.link.as_deref().unwrap_or_default()));
            link = cell.link.clone();
        }
        // A spacer following a wide glyph was already skipped above. A lone
        // blank sentinel still occupies a column, especially on full-width rows.
        out.push(if cell.ch == '\0' { ' ' } else { cell.ch });
        spacer = UnicodeWidthChar::width(cell.ch).unwrap_or(1) > 1;
    }
    if link.is_some() {
        out.push_str("\x1b]8;;\x1b\\");
    }
    out.push_str("\x1b[0m");
    Some(out)
}

#[cfg(test)]
mod ansi_tests {
    use super::*;

    fn cell(ch: char) -> Cell {
        Cell { ch, ..Cell::blank() }
    }

    fn upd(dirty: Vec<(u16, Row)>) -> ScreenUpdate {
        ScreenUpdate {
            dirty,
            cursor_visible: true,
            ..Default::default()
        }
    }

    fn ansi(s: &ScreenUpdate) -> String {
        String::from_utf8(s.to_ansi()).unwrap()
    }

    #[test]
    fn clears_then_draws_each_row_at_an_absolute_position() {
        let a = ansi(&upd(vec![
            (0, vec![cell('h'), cell('i')]),
            (2, vec![cell('x')]),
        ]));
        assert!(a.starts_with("\x1b[H\x1b[2J"));
        assert!(a.contains("\x1b[1;1Hi") || a.contains("\x1b[1;1H\x1b[0mhi"));
        // 3번째 행은 1-based 로 3 — 중간 행을 건너뛰어도 자리가 밀리면 안 된다.
        assert!(a.contains("\x1b[3;1H"));
    }

    #[test]
    fn trims_trailing_blanks_but_keeps_visible_ones() {
        let a = ansi(&upd(vec![(0, vec![cell('h'), cell(' '), cell(' ')])]));
        assert!(a.contains('h') && !a.contains("h  "));

        // 배경색이 깔린 칸은 눈에 보이므로 살아남아야 한다.
        let painted = Cell {
            bg: Color::Idx(4),
            ..Cell::blank()
        };
        let a = ansi(&upd(vec![(0, vec![cell('h'), painted])]));
        assert!(a.contains("44"), "배경색 칸이 잘려나갔다: {a:?}");
    }

    #[test]
    fn skips_the_cell_a_wide_char_already_took() {
        // ⚠️ 실제 그리드는 스페이서를 **공백으로** 넘긴다(`convert_cell` 이 alacritty 의
        // '\0' 을 ' ' 로 바꾼다). 그래서 문자로는 진짜 공백과 구분이 안 되고, 앞 글자의
        // 폭으로만 판정할 수 있다. 이걸 놓치면 한글마다 한 칸씩 밀려 자간이 벌어진다.
        let a = ansi(&upd(vec![(0, vec![cell('한'), cell(' '), cell('글')])]));
        assert!(a.contains("한글"), "자간이 벌어졌다: {a:?}");

        // 좁은 글자 뒤의 공백은 진짜 공백이라 남아야 한다.
        let a = ansi(&upd(vec![(0, vec![cell('a'), cell(' '), cell('b')])]));
        assert!(a.contains("a b"), "진짜 공백이 먹혔다: {a:?}");

        // vt100 브리지 경로가 넘기는 옛 '\0' 형태도 계속 건너뛴다.
        let a = ansi(&upd(vec![(0, vec![cell('한'), cell('\0'), cell('x')])]));
        assert!(a.contains("한x"));
    }

    #[test]
    fn emits_one_sgr_per_run_not_per_cell() {
        let a = ansi(&upd(vec![(0, vec![cell('a'), cell('b'), cell('c')])]));
        // 같은 스타일 3칸 → 스타일 1회 + 행 끝 리셋 1회.
        assert_eq!(a.matches("\x1b[0m").count(), 2);
    }

    #[test]
    fn switches_style_mid_row() {
        let bold = Cell {
            ch: 'B',
            bold: true,
            ..Cell::blank()
        };
        let a = ansi(&upd(vec![(0, vec![cell('a'), bold])]));
        assert!(a.contains("\x1b[0;1mB"));
    }

    #[test]
    fn enters_alt_screen_when_the_app_is_there() {
        let mut s = upd(vec![(0, vec![cell('x')])]);
        s.alt_screen = true;
        assert!(ansi(&s).starts_with("\x1b[?1049h"));
        // 대체 화면이 아니면 붙이지 않는다 — 짝 없는 복귀를 만들면 안 된다.
        assert!(!ansi(&upd(vec![])).contains("1049"));
    }

    #[test]
    fn replays_the_input_modes_the_app_turned_on() {
        let mut s = upd(vec![(0, vec![cell('x')])]);
        assert!(!ansi(&s).contains("\x1b[?1000h"));
        s.mouse_enabled = true;
        s.mouse_sgr = true;
        s.app_cursor = true;
        s.bracketed_paste = true;
        let a = ansi(&s);
        for mode in ["1000", "1006", "1", "2004"] {
            assert!(a.contains(&format!("\x1b[?{mode}h")), "{mode} missing: {a:?}");
        }
        assert!(!a.contains("\x1b[?1003h"), "motion is only for apps that asked for it");
    }

    #[test]
    fn restores_cursor_position_and_visibility_last() {
        let mut s = upd(vec![(0, vec![cell('x')])]);
        s.cursor_row = 4;
        s.cursor_col = 9;
        let a = ansi(&s);
        assert!(a.contains("\x1b[5;10H"), "커서가 1-based 로 안 나왔다: {a:?}");
        assert!(a.ends_with("\x1b[?25h"));

        s.cursor_visible = false;
        assert!(ansi(&s).ends_with("\x1b[?25l"));
    }
}

#[cfg(test)]
mod leading_wide_spacer_json_tests {
    use super::*;

    #[test]
    fn older_cell_json_defaults_to_real_space() {
        let mut old = serde_json::to_value(Cell::blank()).unwrap();
        old.as_object_mut().unwrap().remove("leading_wide_spacer");
        let decoded: Cell = serde_json::from_value(old).unwrap();
        assert!(!decoded.leading_wide_spacer);
        assert_eq!(decoded.ch, ' ');
    }

    #[test]
    fn snapshot_json_preserves_leading_wide_padding() {
        let mut padding = Cell::blank();
        padding.leading_wide_spacer = true;
        let update = ScreenUpdate {
            dirty: vec![(0, vec![padding.clone(), Cell::blank()])],
            ..Default::default()
        };
        let encoded = serde_json::to_string(&update).unwrap();
        let decoded: ScreenUpdate = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded.dirty[0].1[0], padding);
        assert!(!decoded.dirty[0].1[1].leading_wide_spacer);
    }
}
