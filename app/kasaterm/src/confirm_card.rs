//! 앱 안 확인 카드 한 모양 — 기기 간 이사·학생 교체·계정 전환·칸 닫기·문서 저장 확인이 함께 쓴다.
//!
//! 단추는 글 대신 아이콘이고 이름은 툴팁으로 남는다. 아이콘과 바탕(`Face`)은 맥의 말풍선·시트와 한 벌이다.
//! 모양은 공용 `native_controls` 를 카드 판을 바탕으로 둔 설정 층(`theme::settings_layer`)에서 그린다. 카드마다 단추를
//! 따로 칠하던 동안 설정 창의 단추 규칙이 바뀌어도 카드는 옛 모양으로 남았다(2026-11-24).

use crate::{gpu, icon_tooltip::Tip, native_controls as controls, theme};

type Rect = (f32, f32, f32, f32);

/// 단추 전체를 칠하는 색 — 닫기·버리기는 빨강, 취소는 파랑이다.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) enum Fill { Red, Blue }

impl Fill {
    fn color(self) -> [u8; 4] {
        match self {
            Self::Red => theme::danger(),
            Self::Blue => {
                let [r, g, b] = theme::ansi16(4);
                [r, g, b, 255]
            }
        }
    }
}

/// 단추의 얼굴 — 아이콘(lucide 이름, 맥은 `app_menus::symbol` 이 SF Symbol 로 바꾼다)과 바탕. 바탕이 없으면 주 동작 단추다.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) struct Face {
    pub(crate) icon: &'static str,
    pub(crate) fill: Option<Fill>,
}

impl Face {
    pub(crate) const CANCEL: Self = Self::filled("undo-2", Fill::Blue);
    pub(crate) const DISCARD: Self = Self::filled("trash-2", Fill::Red);
    pub(crate) const SAVE: Self = Self::plain("save");

    pub(crate) const fn plain(icon: &'static str) -> Self { Self { icon, fill: None } }
    pub(crate) const fn filled(icon: &'static str, fill: Fill) -> Self { Self { icon, fill: Some(fill) } }
    /// 되돌릴 수 없으면 빨강을 채운다.
    pub(crate) const fn risky(icon: &'static str, risky: bool) -> Self {
        if risky { Self::filled(icon, Fill::Red) } else { Self::plain(icon) }
    }
}

pub(crate) struct Button<B> {
    pub(crate) label: &'static str,
    pub(crate) action: B,
    pub(crate) face: Face,
}

pub(crate) struct Card<'a, B> {
    pub(crate) title: &'a str,
    /// 제목 아래 표가 붙는 줄 — 닫으면 멈추는 탭 하나에 한 줄.
    pub(crate) rows: &'a [Row<'a, B>],
    /// 설명 줄과 그 글자색. 줄 다음에 놓인다.
    pub(crate) lines: &'a [(String, [u8; 4])],
    /// 오른쪽부터 놓을 단추.
    pub(crate) buttons: &'a [Button<B>],
    /// Enter 가 누르는 단추 — 포커스 테로 보인다.
    pub(crate) focus: Option<B>,
    pub(crate) min_w: f32,
}

/// 표(얼굴·로고·아이콘) + 이름 + 상태. 이름은 본문색, 상태는 흐린 색이다.
pub(crate) struct Row<'a, B> {
    pub(crate) mark: &'a crate::pane_program::TabMark,
    pub(crate) name: &'a str,
    pub(crate) status: &'a str,
    /// 일하는 중이면 얼굴이 걷고 로고가 움직인다 — 칸 머리 탭과 같은 표시.
    pub(crate) busy: bool,
    /// 줄을 누르면 고르는 것 — 닫지 않고 그 탭을 보러 간다. 끝에 「›」가 붙는다.
    pub(crate) action: Option<B>,
}

/// 크기 한 벌. 가운데 카드와 닫으려는 줄 밑에 붙는 말풍선이 같은 순서로 그리고 크기만 다르다.
struct Metrics {
    pad: f32,
    title: f32,
    title_y: f32,
    body: f32,
    body_y: f32,
    line_h: f32,
    /// 표 줄 높이 — 얼굴(20)이 위아래 줄과 닿지 않게 설명 줄보다 높다.
    row_h: f32,
    /// 마지막 설명 줄과 단추 사이.
    body_gap: f32,
    bottom: f32,
    button_w: f32,
    button_h: f32,
}

const CARD: Metrics = Metrics {
    pad: 24.0, title: 15.0, title_y: 28.0, body: 13.0, body_y: 56.0, line_h: 20.0, row_h: 26.0,
    body_gap: 14.0, bottom: 20.0, button_w: 72.0, button_h: controls::CONTROL_HEIGHT,
};
const BUBBLE: Metrics = Metrics {
    pad: 14.0, title: 13.0, title_y: 14.0, body: 12.0, body_y: 38.0, line_h: 18.0, row_h: 24.0,
    body_gap: 10.0, bottom: 14.0, button_w: 56.0, button_h: 26.0,
};

const BUTTON_GAP: f32 = 8.0;
/// 표 칸 폭. 얼굴은 20, 로고·아이콘은 16 이라 넓은 쪽에 맞춘다.
const MARK_W: f32 = crate::render::TAB_FACE;
const MARK_GAP: f32 = 8.0;
const STATUS_GAP: f32 = 8.0;
const ICON: f32 = 16.0;
const GO: f32 = 12.0;
const GO_GAP: f32 = 4.0;
/// 말풍선 꼬리 높이와 줄에서 띄우는 거리.
const TAIL: f32 = 7.0;
const BUBBLE_GAP: f32 = 2.0;
const BUBBLE_MIN_W: f32 = 248.0;
/// 설명 줄(원본 기기 이름·파일 이름)이 들어오면 길어지니 가운데 카드의 최소 폭까지는 넓힌다.
const BUBBLE_MAX_W: f32 = 420.0;
/// 말풍선 뒤는 살짝만 어둡게 — 닫으려는 줄과 그 둘레가 그대로 보여야 무엇을 닫는지 안다.
const BUBBLE_DIM: u8 = 0x1A;

impl Metrics {
    fn height(&self, rows: usize, lines: usize) -> f32 {
        self.body_y + self.row_h * rows as f32 + self.line_h * lines as f32 + self.body_gap + self.button_h + self.bottom
    }
}

/// 화면 가운데 카드.
pub(crate) fn paint<B: Copy + PartialEq>(
    g: &mut gpu::GpuRenderer,
    win: (f32, f32),
    cursor: (f32, f32),
    card: &Card<'_, B>,
) -> Vec<(B, Rect)> {
    g.rect(0.0, 0.0, win.0, win.1, theme::with_alpha([0, 0, 0, 255], 0xB0));
    let w = card_width(g, card, &CARD, card.min_w, win.0 - 48.0);
    let h = CARD.height(card.rows.len(), card.lines.len());
    let origin = (((win.0 - w) / 2.0).round(), ((win.1 - h) / 2.0).round());
    crate::panel_rect_outlined(g, origin.0, origin.1, w, h, theme::radius_md(), theme::surface_active());
    paint_body(g, cursor, card, &CARD, (origin.0, origin.1, w, h), false)
}

/// 닫으려는 줄(`anchor`) 바로 밑에 붙는 말풍선. 줄이 화면 아래쪽이면 위에 붙는다.
pub(crate) fn paint_bubble<B: Copy + PartialEq>(
    g: &mut gpu::GpuRenderer,
    win: (f32, f32),
    cursor: (f32, f32),
    card: &Card<'_, B>,
    anchor: Rect,
) -> Vec<(B, Rect)> {
    spotlight(g, win, anchor);
    let w = card_width(g, card, &BUBBLE, BUBBLE_MIN_W, BUBBLE_MAX_W.min(win.0 - 16.0));
    let h = BUBBLE.height(card.rows.len(), card.lines.len());
    let (x, y, below) = bubble_origin(win, anchor, (w, h));
    let fill = theme::surface_active();
    crate::panel_rect_outlined(g, x, y, w, h, theme::radius_md(), fill);
    let tip_x = (anchor.0 + anchor.2 / 2.0).clamp(x + 18.0, x + w - 18.0);
    tail(g, tip_x, if below { y } else { y + h }, below, fill);
    paint_body(g, cursor, card, &BUBBLE, (x, y, w, h), true)
}

fn bubble_origin(win: (f32, f32), anchor: Rect, (w, h): (f32, f32)) -> (f32, f32, bool) {
    let x = (anchor.0 + anchor.2 / 2.0 - w / 2.0).clamp(8.0, (win.0 - w - 8.0).max(8.0)).round();
    let under = anchor.1 + anchor.3 + BUBBLE_GAP + TAIL;
    let below = under + h + 8.0 <= win.1 || anchor.1 - BUBBLE_GAP - TAIL - h < 8.0;
    let y = if below { under } else { anchor.1 - BUBBLE_GAP - TAIL - h };
    (x, y.round(), below)
}

/// 창 전체를 옅게 덮되 닫으려는 줄만 비워 둔다.
fn spotlight(g: &mut gpu::GpuRenderer, (win_w, win_h): (f32, f32), (ax, ay, aw, ah): Rect) {
    let dim = theme::with_alpha([0, 0, 0, 255], BUBBLE_DIM);
    g.rect(0.0, 0.0, win_w, ay.max(0.0), dim);
    g.rect(0.0, ay + ah, win_w, (win_h - ay - ah).max(0.0), dim);
    g.rect(0.0, ay, ax.max(0.0), ah, dim);
    g.rect(ax + aw, ay, (win_w - ax - aw).max(0.0), ah, dim);
}

/// 줄을 가리키는 꼬리 — 판 테두리색 한 겹 위에 판 색을 칠해 판과 이어 붙인다.
fn tail(g: &mut gpu::GpuRenderer, tip_x: f32, edge_y: f32, below: bool, fill: [u8; 4]) {
    let edge = theme::edge_on(fill);
    let steps = TAIL as usize;
    for i in 0..=steps {
        let half = i as f32;
        let y = if below { edge_y - TAIL + i as f32 } else { edge_y + TAIL - 1.0 - i as f32 };
        g.rect(tip_x - half - 1.0, y, half * 2.0 + 2.0, 1.0, edge);
        if i > 0 {
            g.rect(tip_x - half + 0.0, y, half * 2.0, 1.0, fill);
        }
    }
    g.rect(tip_x - TAIL, if below { edge_y } else { edge_y - 1.0 }, TAIL * 2.0, 1.0, fill);
}

fn card_width<B>(g: &mut gpu::GpuRenderer, card: &Card<'_, B>, m: &Metrics, min_w: f32, max_w: f32) -> f32 {
    let buttons_w = m.button_w * card.buttons.len() as f32 + BUTTON_GAP * card.buttons.len().saturating_sub(1) as f32;
    let mut text_w = g.measure_chrome_text(card.title, m.title, true);
    for (line, _) in card.lines {
        text_w = text_w.max(g.measure_chrome_text(line, m.body, false));
    }
    for row in card.rows {
        let go = if row.action.is_some() { GO_GAP + GO } else { 0.0 };
        let name = g.measure_chrome_text(row.name, m.body, false);
        let status = g.measure_chrome_text(row.status, m.body, false);
        text_w = text_w.max(MARK_W + MARK_GAP + name + STATUS_GAP + status + go);
    }
    // 잰 폭에 2px 를 더 둔다 — 반올림으로 1px 만 모자라도 `fit_text` 가 줄 끝을 「…」로 자른다.
    (text_w.max(buttons_w) + m.pad * 2.0 + 2.0).ceil().max(min_w.min(max_w)).min(max_w.max(1.0))
}

/// 판 안 — 제목, 표 줄, 설명 줄, 단추. 말풍선(`fill`)은 단추가 판 폭을 나눠 채운다.
fn paint_body<B: Copy + PartialEq>(
    g: &mut gpu::GpuRenderer,
    cursor: (f32, f32),
    card: &Card<'_, B>,
    m: &Metrics,
    (x0, y0, card_w, card_h): Rect,
    fill: bool,
) -> Vec<(B, Rect)> {
    // 카드 밑에 깔린 단추의 툴팁이 카드 위로 뜨지 않게 걷고 카드의 것만 남긴다.
    g.icon_tooltips.begin_frame();
    let inner = (card_w - m.pad * 2.0).max(0.0);
    let title = crate::info::fit_text(g, card.title, inner, m.title, true);
    g.draw_text(x0 + m.pad, y0 + m.title_y, &title, gpu::DrawOpts { font_size: m.title, color: theme::text(), bold: true, italic: false });
    let body = gpu::DrawOpts { font_size: m.body, color: theme::text(), bold: false, italic: false };
    let mut hits = Vec::new();
    for (i, row) in card.rows.iter().enumerate() {
        let row_y = y0 + m.body_y + i as f32 * m.row_h - (m.row_h - m.body) / 2.0;
        let top = row_y + (m.row_h - m.body) / 2.0 - 1.0;
        let cy = row_y + m.row_h / 2.0;
        let rect = (x0 + m.pad - 6.0, row_y, inner + 12.0, m.row_h);
        let hover = row.action.is_some() && contains(rect, cursor);
        if hover {
            g.round_rect_fill(rect.0, rect.1, rect.2, rect.3, theme::radius_sm(), theme::surface_hover());
            g.hover_pointer = true;
        }
        let mark_w = crate::render::tab_mark_size(Some(row.mark), ICON);
        crate::render::draw_tab_mark(g, Some(row.mark), row.mark.icon, x0 + m.pad + (MARK_W - mark_w) / 2.0, cy, ICON, row.busy, theme::text_dim());
        let text_x = x0 + m.pad + MARK_W + MARK_GAP;
        let go_w = if row.action.is_some() { GO_GAP + GO } else { 0.0 };
        let room = (inner - MARK_W - MARK_GAP - go_w).max(0.0);
        let name = crate::info::fit_text(g, row.name, room, m.body, false);
        g.draw_text(text_x, top, &name, body);
        let status_x = text_x + g.measure_chrome_text(&name, m.body, false) + STATUS_GAP;
        let status = crate::info::fit_text(g, row.status, (x0 + card_w - m.pad - go_w - status_x).max(0.0), m.body, false);
        g.draw_text(status_x, top, &status, gpu::DrawOpts { color: theme::text_dim(), ..body });
        if let Some(action) = row.action {
            let ink = if hover { theme::text() } else { theme::text_mute() };
            let go_x = status_x + g.measure_chrome_text(&status, m.body, false) + GO_GAP;
            g.queue_icon("chevron-right", go_x, cy - GO / 2.0, GO, ink);
            hits.push((action, rect));
        }
    }
    let lines_y = y0 + m.body_y + card.rows.len() as f32 * m.row_h;
    for (i, (line, color)) in card.lines.iter().enumerate() {
        let line = crate::info::fit_text(g, line, inner, m.body, false);
        g.draw_text(x0 + m.pad, lines_y + i as f32 * m.line_h, &line, gpu::DrawOpts { color: *color, ..body });
    }
    let _layer = theme::settings_layer(theme::surface_active());
    let y = y0 + card_h - m.bottom - m.button_h;
    let n = card.buttons.len();
    let w = if fill && n > 0 {
        (inner - BUTTON_GAP * (n - 1) as f32) / n as f32
    } else {
        m.button_w
    };
    let mut right = x0 + card_w - m.pad;
    hits.extend(card.buttons.iter().map(|button| {
        let x = right - w;
        right = x - BUTTON_GAP;
        let color = button.face.fill.map(Fill::color);
        let rect = controls::face_button(g, (x, y, w, m.button_h), cursor, button.face.icon, color);
        g.icon_tip(rect, Tip::name(button.label));
        if card.focus == Some(button.action) {
            controls::focus_ring_on(g, rect, color);
        }
        (button.action, rect)
    }));
    hits
}

fn contains((x, y, w, h): Rect, (cx, cy): (f32, f32)) -> bool {
    cx >= x && cx < x + w && cy >= y && cy < y + h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buttons_sit_below_the_last_line_with_a_gap() {
        for m in [&CARD, &BUBBLE] {
            for rows in 0..4 {
                for lines in 0..4 {
                    let last_line_bottom = m.body_y + m.row_h * rows as f32 + m.line_h * lines as f32;
                    let buttons_top = m.height(rows, lines) - m.bottom - m.button_h;
                    assert!(buttons_top - last_line_bottom >= m.body_gap, "{rows} rows {lines} lines");
                }
            }
        }
    }

    #[test]
    fn the_bubble_hangs_under_its_row_unless_the_row_is_low() {
        let win = (1100.0, 640.0);
        let (_, y, below) = bubble_origin(win, (10.0, 120.0, 240.0, 28.0), (260.0, 150.0));
        assert!(below && y > 148.0);
        let (_, y, below) = bubble_origin(win, (10.0, 560.0, 240.0, 28.0), (260.0, 150.0));
        assert!(!below && y + 150.0 < 560.0);
        let (x, _, _) = bubble_origin(win, (0.0, 120.0, 40.0, 28.0), (260.0, 150.0));
        assert_eq!(x, 8.0);
    }
}
