//! 화면의 위아래 차례 정본. 떠 있는 것은 그리는 자리와 상관없이 이 층으로 쌓인다 — 엔진은 넣은 차례로
//! 그려서, 프레임 중간에 그린 셸 선택판·⋮ 메뉴가 뒤에 그린 칸 머리·커서·상태줄에 깔렸다
//! (2026-12-16). 새로 떠 있는 것을 만들면 여기서 층을 고르고 [`with`] 로 감싼다.

use crate::gpu::GpuRenderer;

/// 아래에서 위로. 같은 층 안은 그린 차례다. 층을 열지 않은 그리기(칸·칸 머리·사이드바·칼럼·상태줄·
/// 첫 실행 패널)는 엔진의 0 층으로 맨 아래다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Layer {
    /// 숨긴 도구 막대가 잠깐 떠 있을 때(`band`).
    Band = 1,
    /// 앱 안에서 끌어 옮기는 창: 그림·영상 미리보기.
    Window,
    /// 모서리 카드: 복원 진행·파일 올리기·새 버전.
    Card,
    /// 사람이 방금 연 것: 메뉴·드롭다운·셸 선택판·탭 목록·상태줄 펼침.
    Popup,
    /// 답할 때까지 다른 입력을 막는 것: 확인 카드·복원 고르기·커밋 대화.
    Modal,
    /// 끄는 중인 것을 따라오는 알약.
    Drag,
    /// 툴팁·호버 명단·호버 카드.
    Tooltip,
}

/// 메뉴·선택판·카드가 설 수 있는 세로 자리 `(위, 아래)` — 제목줄 아래부터 상태줄 위까지.
/// 창 전체 높이로 가두던 메뉴들이 상태줄을 덮었다(2026-12-16).
pub(crate) fn float_span(viewport_h: f32, status_h: f32) -> (f32, f32) {
    let top = crate::title_h();
    (top, (viewport_h - status_h).max(top))
}

/// 길이 `len` 을 바라는 자리 `want` 에서 `span` 안으로 민다. 다 안 들어가면 위에 붙인다.
pub(crate) fn clamp_into(want: f32, len: f32, span: (f32, f32)) -> f32 {
    want.min(span.1 - len).max(span.0)
}

/// 상태줄 칩 위로 여는 팝오버의 위 끝 한계 — 제목줄 바로 아래. 넘친 팝오버가 y=8 까지 올라가
/// 제목줄(Windows 창 조작부)을 덮었다.
fn above_top() -> f32 {
    crate::title_h() + 4.0
}

/// 칩 위 6 부터 제목줄 아래까지, 칩 위로 여는 팝오버가 쓸 수 있는 높이.
pub(crate) fn room_above(anchor_top: f32) -> f32 {
    (anchor_top - 6.0 - above_top()).max(1.0)
}

/// 높이 `h` 인 팝오버의 위 끝. 제목줄 아래에서 멈춘다 — 넘칠 높이는 [`room_above`]·[`fit_above`] 로 미리 접는다.
pub(crate) fn top_above(anchor_top: f32, h: f32) -> f32 {
    (anchor_top - h - 6.0).max(above_top())
}

/// 단추 아래 6 부터 창 바닥 8 위까지.
fn room_below(anchor: (f32, f32, f32, f32), viewport_h: f32) -> f32 {
    (viewport_h - 8.0 - anchor.1 - anchor.3 - 6.0).max(1.0)
}

/// 단추 위아래 가운데 넓은 쪽의 높이 — 같은 판이 사이드바 이름 줄에서는 아래로, 맨 아래 줄에서는 위로 열린다.
pub(crate) fn room_beside(anchor: (f32, f32, f32, f32), viewport_h: f32) -> f32 {
    room_above(anchor.1).max(room_below(anchor, viewport_h))
}

/// [`room_beside`] 가 고른 쪽에 선 팝오버의 위 끝.
pub(crate) fn top_beside(anchor: (f32, f32, f32, f32), h: f32, viewport_h: f32) -> f32 {
    if room_above(anchor.1) >= room_below(anchor, viewport_h) { top_above(anchor.1, h) } else { anchor.1 + anchor.3 + 6.0 }
}

/// 칩 위로 여는 팝오버의 `(위 끝, 높이)`. 바라는 높이가 [`room_above`] 를 넘으면 높이를 접고 접힌 만큼은 안에서 굴린다.
/// 높이가 고정이던 터널 팝오버가 450px 보다 낮은 창에서 제목줄(Windows 창 조작부)까지 올라갔다(2026-12-16).
pub(crate) fn fit_above(anchor_top: f32, want: f32) -> (f32, f32) {
    let h = want.min(room_above(anchor_top));
    (top_above(anchor_top, h), h)
}

/// 모서리 카드 한 장이 바라는 높이와, 접어도 제목·진행·단추가 남는 가장 낮은 높이.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CardFit {
    pub want: f32,
    pub min: f32,
}

const CARD_GAP: f32 = 10.0;

/// 오른쪽 아래 모서리 카드가 쌓일 세로 자리 `(위, 아래)` — 제목줄 아래 8 부터 상태줄 위 12 까지.
pub(crate) fn card_span(viewport_h: f32, status_h: f32) -> (f32, f32) {
    let (top, bottom) = float_span(viewport_h, status_h);
    (top + 8.0, (bottom - 12.0).max(top + 8.0))
}

/// 모서리 카드를 아래에서 위로 쌓은 `(위 끝, 높이)` — `cards` 는 아래 카드부터다.
/// 다 안 들어가면 아래 카드부터 `min` 까지 접고(남는 높이는 위 카드부터 돌려준다), 접어도 자리가 없는 카드는
/// 자리가 날 때까지 그리지 않는다(`None`). 카드마다 제목줄 아래에서 멈추기만 하던 때는 작은 창에서 위 카드가
/// 아래 카드를 덮었다(2026-12-16).
pub(crate) fn stack_cards(span: (f32, f32), cards: &[CardFit]) -> Vec<Option<(f32, f32)>> {
    let room = (span.1 - span.0).max(0.0);
    let mut used = 0.0;
    let shown: Vec<bool> = cards.iter().map(|card| {
        let need = card.min + if used > 0.0 { CARD_GAP } else { 0.0 };
        let fits = used + need <= room;
        if fits { used += need; }
        fits
    }).collect();
    let mut spare = room - used;
    let mut heights: Vec<f32> = cards.iter().map(|card| card.min).collect();
    for i in (0..cards.len()).rev().filter(|&i| shown[i]) {
        let grow = (cards[i].want - cards[i].min).max(0.0).min(spare);
        heights[i] += grow;
        spare -= grow;
    }
    let mut bottom = span.1;
    heights.into_iter().zip(shown).map(|(h, shown)| shown.then(|| {
        let top = bottom - h;
        bottom = top - CARD_GAP;
        (top, h)
    })).collect()
}

pub(crate) fn with<R>(g: &mut GpuRenderer, layer: Layer, paint: impl FnOnce(&mut GpuRenderer) -> R) -> R {
    g.begin_layer(layer as u8);
    let out = paint(g);
    g.end_layer();
    out
}

impl crate::App {
    /// 팝업 층에 무엇이 떠 있나. 입력도 그리는 차례를 따라야 해서, 그 아래 층(미리보기 창·모서리 카드)은
    /// 이것이 참인 동안 누름을 가져가지 않는다 — 위에 그린 메뉴가 받고, 밖을 누르면 메뉴가 닫힌다.
    pub(crate) fn popup_open(&self) -> bool {
        self.shell_picker.is_open()
            || self.handle_menu.is_some()
            || self.tab_list.is_some()
            || self.statusbar.popover.is_some()
            || self.account_menu
            || self.file_tree.ctx_menu.is_some()
            || self.sidebar_menu.is_some()
            || self.info.pane_menu.is_some()
            || self.info.machine_menu.is_some()
            || self.info.navigation.room_menu.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menus_stand_between_the_title_bar_and_the_status_bar() {
        let span = float_span(420.0, 24.0);
        assert_eq!(span, (crate::title_h(), 396.0));
        assert_eq!(clamp_into(380.0, 100.0, span), 296.0);
        assert_eq!(clamp_into(0.0, 100.0, span), crate::title_h());
        assert_eq!(clamp_into(200.0, 1000.0, span), crate::title_h());
        assert_eq!(float_span(20.0, 24.0), (crate::title_h(), crate::title_h()));
    }

    #[test]
    fn popovers_that_fit_stay_below_the_title_bar() {
        let anchor = 396.0;
        let room = room_above(anchor);
        assert_eq!(anchor - 6.0 - room, crate::title_h() + 4.0);
        assert_eq!(top_above(anchor, room), crate::title_h() + 4.0);
        assert_eq!(top_above(anchor, 100.0), 290.0);
        assert_eq!(top_above(anchor, 900.0), crate::title_h() + 4.0);
    }

    #[test]
    fn a_popover_opens_toward_the_roomier_side() {
        let (foot, head) = ((8.0, 760.0, 30.0, 28.0), (180.0, 44.0, 25.0, 26.0));
        assert_eq!(top_beside(foot, 200.0, 800.0), top_above(760.0, 200.0));
        assert_eq!(top_beside(head, 200.0, 800.0), 76.0);
        assert_eq!(76.0 + room_beside(head, 800.0), 792.0, "창 바닥 8 위에서 멈춘다");
    }

    #[test]
    fn tall_popovers_fold_below_the_title_bar_in_short_windows() {
        let anchor = 394.0;
        assert_eq!(fit_above(anchor, 100.0), (288.0, 100.0));
        let (top, h) = fit_above(anchor, 404.0);
        assert_eq!(top, crate::title_h() + 4.0);
        assert_eq!(top + h, anchor - 6.0);
    }

    #[test]
    fn corner_cards_stack_without_overlapping() {
        let card = |want, min| CardFit { want, min };
        let cards = [card(132.0, 52.0), card(84.0, 60.0), card(140.0, 108.0)];
        let span = card_span(860.0, 26.0);
        let roomy = stack_cards(span, &cards);
        assert_eq!(roomy[0], Some((span.1 - 132.0, 132.0)));
        assert_eq!(roomy[2].map(|(_, h)| h), Some(140.0));

        for viewport_h in [420.0, 360.0, 300.0, 240.0, 120.0] {
            let span = card_span(viewport_h, 26.0);
            let placed: Vec<(f32, f32)> = stack_cards(span, &cards).into_iter().flatten().collect();
            for (i, (top, h)) in placed.iter().enumerate() {
                assert!(*top >= span.0 && top + h <= span.1, "{viewport_h}: card {i} leaves the span");
                if let Some((next_top, next_h)) = placed.get(i + 1) {
                    assert!(next_top + next_h + CARD_GAP <= *top, "{viewport_h}: cards {i} and {} overlap", i + 1);
                }
            }
        }

        let squeezed = stack_cards(card_span(420.0, 26.0), &cards);
        assert_eq!(squeezed[2].map(|(_, h)| h), Some(140.0), "the top card unfolds first");
        assert!(squeezed[0].is_some_and(|(_, h)| h < 132.0), "the bottom card folds first");
        let tiny = stack_cards(card_span(240.0, 26.0), &cards);
        assert!(tiny[0].is_some() && tiny[2].is_none(), "cards that cannot fold small enough wait for room");
    }
}
