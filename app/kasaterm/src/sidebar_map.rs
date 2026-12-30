use super::*;
use crate::agent_state::Behind;
use crate::mark_motion::Motion;
use crate::pane_signal::PaneSignal;

type Rect = (f32, f32, f32, f32);
/// 글 없이 얼굴만 서는 칸의 얼굴과, 글이 함께 서는 칸의 얼굴.
const FACE: f32 = 26.0;
const CARD_FACE: f32 = 24.0;
const FONT: f32 = 11.5;
const LINE: f32 = 16.0;
/// 상태 그림의 지름과 상태 낱말의 글자.
const MARK: f32 = 13.0;
const WORD: f32 = 11.5;
/// 도는 일의 이름을 잘라서라도 적을 가장 좁은 폭 — 이보다 좁으면 한두 글자만 남아 그림만 두는 편이 낫다.
const NAME_MIN: f32 = 30.0;

/// 배치도 칸 안의 자리. 넉넉한 칸은 두 줄이다 — 위에 캐릭터와 상태(그림 · 낱말), 아래에 칸 폭을 다 쓰는 이름. 낮은 칸은 한 줄로
/// 줄여 상태를 그림만 남기고, 더 작은 칸은 캐릭터만 선다. 폰·태블릿 지도 칸(`hub.dart _MiniCell`)과 같은 짜임이다.
pub(crate) struct Layout {
    pub face: (f32, f32, f32),
    title: Option<Rect>,
    mark: Option<MarkAt>,
}

#[derive(Clone, Copy)]
enum MarkAt {
    /// 그림 뒤에 낱말까지 — (왼쪽, 세로 가운데, 쓸 수 있는 폭).
    Word(f32, f32, f32),
    /// 그림만 — 왼쪽 위.
    Icon(f32, f32),
}

pub(crate) fn layout((x, y, w, h): Rect) -> Layout {
    if w >= 64.0 && h >= 48.0 {
        let face = CARD_FACE;
        let top = y + (h - face - 4.0 - LINE) * 0.5;
        let after = x + 7.0 + face + 6.0;
        Layout {
            face: (x + 7.0, top, face),
            title: Some((x + 8.0, top + face + 4.0, w - 14.0, LINE)),
            mark: Some(MarkAt::Word(after, top + face * 0.5, x + w - 5.0 - after)),
        }
    } else if w >= 80.0 && h >= 28.0 {
        let face = CARD_FACE.min(h - 6.0);
        let left = x + 6.0 + face + 7.0;
        Layout {
            face: (x + 6.0, y + (h - face) * 0.5, face),
            title: Some((left, y + (h - LINE) * 0.5, x + w - MARK - 11.0 - left, LINE)),
            mark: Some(MarkAt::Icon(x + w - MARK - 6.0, y + (h - MARK) * 0.5)),
        }
    } else {
        let face = FACE.min((w - 12.0).max(0.0)).min((h - 4.0).max(0.0));
        Layout {
            face: (x + (w - face) * 0.5, y + (h - face) * 0.5, face),
            title: None,
            mark: (face >= 18.0).then_some(MarkAt::Icon(x + w - MARK - 3.0, y + 3.0)),
        }
    }
}

enum Glyph {
    /// 확인 느낌표 — 한 번씩 콩 뛴다.
    Bang,
    Check,
    Still(&'static str),
    Moving(Motion),
}

/// 칸이 상태를 말하는 그림과 낱말. 낱말은 명사 하나이고, 뒤에서 도는 칸은 그 일의 이름이다.
pub(crate) struct Mark {
    glyph: Glyph,
    word: String,
    /// 이름 뒤의 「+2」. 이름이 먼저라 자리가 남을 때만 선다.
    more: String,
    tint: [u8; 4],
    ink: [u8; 4],
    strong: bool,
}

impl Mark {
    /// `activity` 는 도는 시간이나 압축 몫([`crate::render::activity_text`]), `stumbled` 는 도는 중에 도구 하나가 실패한 것.
    /// 캐릭터도 하네스도 없는 칸(`agent` 거짓)이 쉬면 말할 것이 없다.
    pub(crate) fn of(signal: Option<PaneSignal>, busy: bool, stumbled: bool, activity: Option<(String, [u8; 4], bool)>, behind: Option<&Behind>, agent: bool) -> Option<Self> {
        let mark = |glyph, word: &str, tint, ink, strong| Some(Self { glyph, word: word.into(), more: String::new(), tint, ink, strong });
        match signal {
            Some(s @ PaneSignal::Yours) => mark(Glyph::Bang, &activity.map_or("확인".into(), |(text, ..)| text), s.tone(), theme::enforce_contrast_at(s.tone(), theme::panel_bg(), 4.5), true),
            Some(s @ PaneSignal::Trouble) => mark(Glyph::Still("triangle-alert"), "오류", s.tone(), theme::enforce_contrast_at(s.tone(), theme::panel_bg(), 4.5), true),
            Some(s @ PaneSignal::Done) => mark(Glyph::Check, "완료", s.tone(), theme::enforce_contrast_at(s.tone(), theme::panel_bg(), 4.5), true),
            Some(s @ PaneSignal::Compacting(_)) => {
                let word = activity.map_or("압축".into(), |(text, ..)| text);
                mark(Glyph::Moving(Motion::Squeeze), &word, s.tone(), s.tone(), true)
            }
            None if busy => {
                // 도는 시간은 초록 하나로 말한다 — 폰과 같은 색이다.
                let word = activity.map_or("작업".into(), |(word, ..)| word);
                let ink = theme::enforce_contrast_at(theme::success(), theme::panel_bg(), 4.5);
                if stumbled {
                    mark(Glyph::Still("triangle-alert"), &word, theme::danger(), ink, false)
                } else {
                    mark(Glyph::Moving(Motion::Clock), &word, ink, ink, false)
                }
            }
            Some(PaneSignal::Behind) => {
                let (name, more) = behind.map_or(("백그라운드", 0), |b| (b.name.as_str(), b.more));
                let more = if more == 0 { String::new() } else { format!(" +{more}") };
                Some(Self { glyph: Glyph::Moving(Motion::Layers), word: name.into(), more, tint: PaneSignal::Behind.tone(), ink: theme::text_dim(), strong: false })
            }
            None if agent => mark(Glyph::Still("moon"), "휴식", theme::text_mute(), theme::text_mute(), false),
            None => None,
        }
    }

    /// 칸의 정해진 자리에 그린다. 낱말이 안 들어가는 폭이면 그림만 선다.
    pub(crate) fn paint(&self, g: &mut gpu::GpuRenderer, cell: Rect) {
        match layout(cell).mark {
            Some(MarkAt::Icon(x, y)) => self.icon(g, x, y),
            Some(MarkAt::Word(x, cy, room)) => {
                self.icon(g, x, cy - MARK * 0.5);
                let left = x + MARK + 4.0;
                let opts = gpu::DrawOpts { font_size: WORD, color: self.ink, bold: self.strong, italic: false };
                let y = cy - WORD * 0.5 + 0.5;
                let room = room - MARK - 4.0;
                let wide = g.measure_chrome_text(&self.word, WORD, self.strong);
                if wide <= room {
                    let more = if wide + g.measure_chrome_text(&self.more, WORD, false) <= room { self.more.as_str() } else { "" };
                    g.draw_text(left, y, &format!("{}{more}", self.word), opts);
                } else if matches!(self.glyph, Glyph::Moving(Motion::Layers)) && room >= NAME_MIN {
                    with_fitted(g, &self.word, room, WORD, false, 0, |g, fit| {
                        for (line, _) in fit { g.draw_text(left, y, line, opts); }
                    });
                }
            }
            None => {}
        }
    }

    pub(crate) fn paint_icon(&self, g: &mut gpu::GpuRenderer, x: f32, y: f32) { self.icon(g, x, y); }

    pub(crate) fn width(&self, g: &mut gpu::GpuRenderer) -> f32 {
        MARK + 4.0 + g.measure_chrome_text(&self.word, WORD, self.strong)
    }

    /// 왼쪽 `x`, 세로 가운데 `cy` 에 그림과 낱말. 모자라면 낱말을 자른다.
    pub(crate) fn paint_at(&self, g: &mut gpu::GpuRenderer, x: f32, cy: f32, room: f32) {
        self.icon(g, x, cy - MARK * 0.5 - 0.5);
        let left = x + MARK + 4.0;
        let opts = gpu::DrawOpts { font_size: WORD, color: self.ink, bold: self.strong, italic: false };
        with_fitted(g, &self.word, (room - MARK - 4.0).max(0.0) + 0.5, WORD, self.strong, 0, |g, fit| {
            for (line, _) in fit { g.draw_text(left, cy - WORD * 0.5 + 0.3, line, opts); }
        });
    }

    fn icon(&self, g: &mut gpu::GpuRenderer, x: f32, y: f32) {
        // 부르는 것과 끝난 것은 같은 색이 깔린 칸 위에 서므로 꽉 찬 동그라미로 띄운다.
        let disc = |g: &mut gpu::GpuRenderer, y: f32| g.round_rect_fill(x, y, MARK, MARK, MARK * 0.5, self.tint);
        match self.glyph {
            Glyph::Bang => {
                let y = y - crate::mark_motion::hop();
                disc(g, y);
                let ink = [38, 26, 12, 255];
                g.round_rect_fill(x + MARK * 0.5 - 0.9, y + 2.5, 1.8, 4.6, 0.9, ink);
                g.round_rect_fill(x + MARK * 0.5 - 0.9, y + 8.0, 1.8, 1.8, 0.9, ink);
            }
            Glyph::Check => {
                disc(g, y);
                g.queue_icon("check", x + 2.0, y + 2.0, MARK - 4.0, theme::foreground_on(self.tint));
            }
            Glyph::Still(icon) => g.queue_icon(icon, x, y, MARK, self.tint),
            Glyph::Moving(motion) => g.queue_icon(motion.frame(), x, y, MARK, self.tint),
        }
    }
}

/// 자른 글 줄과 그 폭. 사이드바 글은 장마다 다시 그리는데, 자를 자리를 찾느라 글자 하나씩 폭을 재서 사용자 앱
/// 사이드바 표본의 약 1/5 이 글자 재기였다(2026-11-18, 칸 이름표·기기 이름·방 이름). 같은 글·폭·크기면 한 번 잰 것을 쓴다.
struct Fitted {
    title: String,
    width: u32,
    size: u32,
    bold: bool,
    lines: usize,
    probe: u32,
    fit: Vec<(String, f32)>,
}

thread_local! {
    static FITTED: std::cell::RefCell<std::collections::HashMap<u64, Fitted>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// 배율·글꼴이 바뀌면 같은 글도 폭이 달라진다 — 두 글자의 폭을 열쇠에 넣어 옛 자르기를 안 쓴다.
const PROBE: &str = "가A";
/// 끌어 넓히는 동안 폭마다 하나씩 쌓이므로 이만큼에서 비운다.
const FITTED_MAX: usize = 512;

/// `width` 에 맞춰 자른 줄들(과 그 폭)로 `draw` 를 부른다. `lines == 0` 이면 [`crate::info::fit_text`] 한 줄,
/// 아니면 [`crate::info::fit_text_lines`] 로 그 줄 수까지.
pub(crate) fn with_fitted<R>(
    g: &mut gpu::GpuRenderer,
    title: &str,
    width: f32,
    size: f32,
    bold: bool,
    lines: usize,
    draw: impl FnOnce(&mut gpu::GpuRenderer, &[(String, f32)]) -> R,
) -> R {
    let probe = g.measure_chrome_text(PROBE, size, bold).to_bits();
    let key = {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (title, width.to_bits(), size.to_bits(), bold, lines, probe).hash(&mut hasher);
        hasher.finish()
    };
    let same = |f: &Fitted| f.title == title && f.width == width.to_bits() && f.size == size.to_bits()
        && f.bold == bold && f.lines == lines && f.probe == probe;
    if !FITTED.with(|kept| kept.borrow().get(&key).is_some_and(same)) {
        let cut = if lines == 0 {
            vec![crate::info::fit_text(g, title, width, size, bold)]
        } else {
            crate::info::fit_text_lines(g, title, width, size, bold, lines, false)
        };
        let fit = cut.into_iter().map(|line| {
            let w = g.measure_chrome_text(&line, size, bold);
            (line, w)
        }).collect();
        FITTED.with(|kept| {
            let mut kept = kept.borrow_mut();
            if kept.len() >= FITTED_MAX {
                kept.clear();
            }
            kept.insert(key, Fitted { title: title.to_string(), width: width.to_bits(), size: size.to_bits(), bold, lines, probe, fit });
        });
    }
    // 쥔 채로 부르면 `draw` 안에서 다른 글을 맞추는 순간 앱이 멈춘다. 그리는 동안만 빼 둔다.
    let taken = FITTED.with(|kept| kept.borrow_mut().get_mut(&key).map(|fitted| std::mem::take(&mut fitted.fit))).unwrap_or_default();
    let drawn = draw(g, &taken);
    FITTED.with(|kept| {
        if let Some(fitted) = kept.borrow_mut().get_mut(&key) { fitted.fit = taken; }
    });
    drawn
}

pub(crate) fn paint_title(g: &mut gpu::GpuRenderer, cell: Rect, title: &str) {
    let Some((x, y, w, _)) = layout(cell).title else { return };
    with_fitted(g, title, w, FONT, false, 0, |g, fit| {
        for (line, _) in fit {
            g.draw_text(x, y + (LINE - FONT) * 0.5, line, gpu::DrawOpts { font_size: FONT, color: theme::text(), bold: false, italic: false });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growing_room_cards_does_not_grow_the_portrait() {
        for width in [120.0, 240.0, 360.0, 520.0] {
            for height in [40.0, 46.0, 64.0, 96.0, 230.0, 600.0] {
                assert_eq!(layout((0.0, 0.0, width, height)).face.2, CARD_FACE);
            }
        }
    }

    #[test]
    fn face_state_and_name_never_share_a_place() {
        for (w, h) in [(200.0, 28.0), (200.0, 40.0), (105.0, 53.0), (109.0, 57.0), (200.0, 70.0), (64.0, 48.0), (100.0, 130.0), (480.0, 400.0)] {
            let at = layout((0.0, 0.0, w, h));
            let (fx, fy, face) = at.face;
            let (x, y, width, height) = at.title.unwrap();
            assert!(fx >= 0.0 && fy >= 0.0 && x + width <= w && y + height <= h, "{w}x{h}: 칸 밖으로 나갔다");
            assert!(x >= fx + face || y >= fy + face, "{w}x{h}: 이름이 캐릭터에 겹쳤다");
            match at.mark.unwrap() {
                MarkAt::Word(mx, cy, room) => assert!(mx >= fx + face && mx + room <= w && cy + MARK * 0.5 <= y, "{w}x{h}: 상태가 겹쳤다"),
                MarkAt::Icon(mx, my) => assert!(mx >= x + width && mx + MARK <= w && my >= 0.0 && my + MARK <= h, "{w}x{h}: 상태가 겹쳤다"),
            }
        }
    }

    #[test]
    fn small_cells_keep_the_face_in_the_middle() {
        for (w, h) in [(30.0, 46.0), (60.0, 62.0), (200.0, 15.0), (8.0, 40.0), (5.0, 5.0)] {
            let at = layout((10.0, 0.0, w, h));
            assert!(at.title.is_none());
            assert_eq!((at.face.0, at.face.1), (10.0 + (w - at.face.2) * 0.5, (h - at.face.2) * 0.5));
        }
    }

    #[test]
    fn every_state_has_one_noun_and_an_idle_shell_has_none() {
        let word = |signal, busy, activity: Option<&str>| Mark::of(signal, busy, false, activity.map(|t| (t.to_string(), [0; 4], false)), None, true).unwrap().word;
        assert_eq!(word(Some(PaneSignal::Yours), false, None), "확인");
        assert_eq!(word(Some(PaneSignal::Trouble), false, None), "오류");
        assert_eq!(word(Some(PaneSignal::Done), false, None), "완료");
        assert_eq!(word(Some(PaneSignal::Behind), false, Some("3시간")), "백그라운드");
        assert_eq!(word(Some(PaneSignal::Compacting(Some(62))), true, Some("62%")), "62%");
        assert_eq!((word(None, true, None), word(None, true, Some("12분"))), ("작업".into(), "12분".into()));
        assert_eq!(word(None, false, None), "휴식");
        assert!(Mark::of(None, false, false, None, None, false).is_none());
        let two = Behind::of(["\n  배포 감시\n자세한 말".to_string(), "빌드".into()].iter()).unwrap();
        let mark = Mark::of(Some(PaneSignal::Behind), false, false, None, Some(&two), true).unwrap();
        assert_eq!((mark.word.as_str(), mark.more.as_str(), two.text().as_str()), ("배포 감시", " +1", "배포 감시 +1"));
    }
}
