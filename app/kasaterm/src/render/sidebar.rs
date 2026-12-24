//! 배치와 히트렉트는 GPU 를 빌리기 전에 `sidebar_layout` 이 정한다. 여기서 자리를 다시
//! 계산하면 그린 곳과 눌리는 곳이 갈리므로 같은 숫자로 그리기만 한다.
use super::*;

type Rect = (f32, f32, f32, f32);

#[derive(Clone, Copy)]
pub(super) struct Strip {
    /// 창에서 사이드바가 시작하는 자리 — 오른쪽 배치면 0 이 아니다.
    pub x: f32,
    pub w: f32,
    pub view: (f32, f32),
    pub cursor: (f32, f32),
}

/// `tabs` 를 뺀 나머지는 방 인덱스로 늘어놓은 것이다.
#[derive(Clone, Copy)]
pub(super) struct Rooms<'a> {
    pub rename: Option<(usize, &'a crate::lineedit::SingleLine)>,
    pub tabs: &'a [(usize, Rect)],
    pub labels: &'a [(String, String)],
    pub active: usize,
    pub hover: Option<usize>,
    pub numbers: &'a [Option<usize>],
    pub expand: &'a [Option<Rect>],
    pub open: &'a [bool],
    pub wells: &'a [(usize, Rect)],
    pub people: &'a [Vec<crate::room_row::Person>],
    pub places: &'a [String],
    /// 이 기기의 색 — 고른 방의 바탕이다.
    pub tint: [u8; 4],
    pub closes: &'a [(usize, Rect)],
}

#[derive(Clone, Copy)]
pub(super) struct Panes<'a> {
    pub rows: &'a [(usize, String, Rect)],
    pub row_info: &'a [SidebarRowInfo],
    pub mini: &'a [(usize, String, Rect)],
    pub mini_info: &'a [SidebarRowInfo],
    pub undock: &'a [(usize, String, Rect)],
    pub undock_info: &'a [SidebarRowInfo],
    pub active_pane: Option<&'a str>,
    /// 보는 방 — 그 카드만 기기 색으로 칠해져 칸의 바탕이 다르다.
    pub active_room: usize,
    /// 끌고 있는 줄 `(대상, 자리, 끌리는 줄)`.
    pub row_drop: Option<&'a (String, crate::DropZone, String)>,
}

#[derive(Clone, Copy)]
pub(super) struct Edges<'a> {
    pub tabs: &'a [(usize, Rect)],
    pub plus: Rect,
    pub over_before: bool,
    pub over_after: bool,
    pub scroll: Option<(f32, f32, f32, f32)>,
    pub drag_target: Option<usize>,
    pub menu_open: bool,
    pub tray: Option<&'a crate::chrome::SidebarTray>,
    pub disk: Option<&'a crate::disk_warning::Card>,
}

pub(crate) struct RowMenu<'a> {
    pub anchor: (f32, f32),
    /// 빈 문자열이면 방 메뉴다.
    pub pane: &'a str,
    pub room_is_list: bool,
    pub pulse_label: &'a str,
    pub hidden: bool,
    pub undocked: bool,
    pub weather_on: bool,
    pub weather_now: crate::weather::model::PaneWeather,
}


pub(super) fn paint_rooms(g: &mut gpu::GpuRenderer, s: &Strip, r: &Rooms<'_>) {
    let clip = (s.x, s.view.0, s.w, s.view.1);
    // 카드는 픽셀로 흘러 보이는 곳 끝에 반쯤 걸치는 것이 정상이다. 자르지 않으면 그 반쪽이 제목 띠와 트레이 위로 나온다.
    g.push_clip(clip.0, clip.1, clip.2, clip.3);
    for (i, card) in r.tabs {
        let hover = r.hover == Some(*i);
        g.hover_pointer |= hover;
        let (name, _) = r.labels.get(*i).cloned().unwrap_or_else(|| (format!("방 {}", i + 1), String::new()));
        let fold = r.expand.get(*i).copied().flatten();
        let open = r.open.get(*i).copied().unwrap_or(false);
        let close = r.closes.iter().find(|(ci, _)| ci == i).map(|(_, r)| *r);
        let row = crate::room_row::Row {
            name: &name,
            place: r.places.get(*i).map_or("", String::as_str),
            people: r.people.get(*i).map_or(&[], Vec::as_slice),
            number: r.numbers.get(*i).copied().flatten(),
        };
        crate::room_row::paint(g, *card, &row, &crate::room_row::Look {
            active: *i == r.active,
            hover,
            open,
            foldable: fold.is_some(),
            closable: close.is_some(),
            tint: r.tint,
            cursor: s.cursor,
            rename: r.rename.filter(|(index, _)| *index == *i).map(|(_, field)| field),
            clip,
        });
        for (_, w) in r.wells.iter().filter(|(room, _)| room == i) {
            g.round_rect_fill(w.0, w.1, w.2, w.3, 9.0, crate::room_row::well(*i == r.active));
        }
        if hover {
            if let Some(fold) = fold { g.icon_tip(fold, Tip::name(if open { "방 접기" } else { "방 펼치기" })); }
            if let Some(close) = close { g.icon_tip(close, Tip::name("방 닫기")); }
        }
    }
    g.pop_clip();
}

fn begin_item(g: &mut gpu::GpuRenderer, info: &SidebarRowInfo) -> (usize, usize, usize) {
    if let Some((x, y, w, h)) = info.clip {
        g.push_clip(x, y, w, h);
    }
    g.chrome_mark()
}

fn end_item(g: &mut gpu::GpuRenderer, info: &SidebarRowInfo, mark: (usize, usize, usize)) {
    g.fade_since(mark, info.fade);
    if info.clip.is_some() {
        g.pop_clip();
    }
}

/// 팝업은 여기서 그리지 않고 `(별도창, 배치도)` 로 돌려준다 — 파일트리·git 칼럼이 뒤에
/// 그려져 그 위를 덮으므로 칼럼들 뒤에 한 번 그린다.
pub(super) fn paint_layouts(
    g: &mut gpu::GpuRenderer,
    s: &Strip,
    p: &Panes<'_>,
) -> (Option<(f32, f32, String)>, Option<(f32, f32, Vec<TabPeek>)>) {
    let Strip { x: tab_strip_x, w: tab_strip_w, view: sb_view, cursor: sb_cursor } = *s;
    let Panes {
        mini: sb_mini,
        mini_info: sb_mini_info,
        undock: sb_undock,
        undock_info: sb_undock_info,
        active_pane: sb_active_pane,
        active_room,
        row_drop: sb_row_drop,
        ..
    } = *p;
    // 방 배치도 — 목록보다 **먼저** 그린다(행 hover 판이 위에 와야 한다).
    // 목록은 "누가 있나"만 말하고 어느 칸이 화면 어디인지는 못 말한다.
    // 덱 위에 마우스가 있을 때 펼 명단. 루프 **밖에서** 그린다 — 안에서
    // 그리면 뒤에 오는 칸이 위에 얹혀 팝업이 잘린다.
    let mut deck_tip: Option<(f32, f32, Vec<TabPeek>)> = None;
    // 잘라 그린다 — 픽셀로 흐르니 카드가 칸 경계에 반쯤 걸친 상태가
    // 정상이다. 시저가 없으면 그 반쪽이 타이틀바와 트레이 위로 그대로
    // 삐져나온다(사이드바는 원래 클립을 안 세웠다).
    g.push_clip(tab_strip_x, sb_view.0, tab_strip_w, sb_view.1);
    for ((room, id, r), info) in sb_mini.iter().zip(sb_mini_info.iter()) {
        let ground = crate::room_row::well(*room == active_room);
        let mark = begin_item(g, info);
        let (mx, my, mw, mh) = (r.0 + info.shake, r.1, r.2, r.3);
        let cur = sb_active_pane.as_deref() == Some(id.as_str());
        // 히트 판정은 **레이아웃이 준 칸 그대로** 본다 — 아래에서 덱만큼
        // 줄이는 건 그림일 뿐이고, 클릭/드래그는 `sb_hits` 에 들어간 원래
        // 사각으로 판정된다. 여기만 줄이면 손과 눈이 어긋난다.
        let hov = sb_cursor.0 >= mx
            && sb_cursor.0 <= mx + mw
            && sb_cursor.1 >= my
            && sb_cursor.1 <= my + mh;
        g.hover_pointer |= hov;
        // 색은 「누가 있나」를 한눈에, 명단은 「누가 뭘 하나」를 정확히.
        // 계단에 글자가 안 들어가서 이름은 이쪽으로 뺐다(2026-08-24 지시).
        // 마우스를 못 움직이는 헤드리스 검증에서 이 팝업만은 찍을 길이
        // 없어, env 로 첫 덱 칸의 명단을 펴 둔다(검증 전용).
        static FORCE_TIP: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let force_tip =
            *FORCE_TIP.get_or_init(|| std::env::var("KASATERM_AUTODECKTIP").is_ok());
        if (hov || (force_tip && deck_tip.is_none())) && info.tab_peeks.len() > 1 {
            deck_tip = Some((mx + mw + 6.0, my, info.tab_peeks.clone()));
        }
        // 보는 칸은 글자색 테 — 방 바탕이 기기 색이라 강조색 테는 기기에 따라 묻힌다.
        crate::render::map_cell(g, (mx, my, mw, mh), if cur {
            theme::text()
        } else if hov {
            theme::surface_hover()
        } else {
            ground
        }, ground, cur, info.signal, info.quiet);
        // 칸이 **누구 자리인지** 말한다. 목록을 걷어낸 이상 얼굴이 여기
        // 없으면 사이드바 어디에도 학생이 없다(사용자 2026-08-11: "미니맵은
        // 학생뭔지 보여야해"). 도는 중이면 줄에서 그랬듯 걷는다.
        let spoken = mw >= crate::room_row::CELL_WORDS_W;
        let (fx, fy, face) = if spoken { crate::sidebar_map::layout(*r).face } else {
            let size = crate::room_row::cell_face_size(*r);
            (mx + (mw - size) * 0.5, my + (mh - size) * 0.5, size)
        };
        if spoken { crate::sidebar_map::paint_title(g, *r, &info.student.title); }
        // 얼굴은 어느 상태에서나 남는다 — 누구인지는 얼굴이, 무엇인지는 테두리와 그 옆 그림·낱말이 말한다.
        let posed = info.signal.is_some_and(|s| s.paint_pose(g, &info.who, (fx, fy, face), info.quiet));
        if !spoken {
            crate::room_row::cell_face(g, &info.person(), posed, true, (mx, my, mw, mh), ground);
        } else if !posed {
            let walked = info.busy
                && draw_student_walk(
                    g,
                    &info.who,
                    fx,
                    fy,
                    face,
                    anim_phase_secs(),
                );
            if !walked
                && !draw_student_face_anim(
                    g,
                    &info.who,
                    fx,
                    fy,
                    face,
                    anim_phase_secs(),
                )
            {
                // 학생이 없는 자리 — 빈 칸으로 두면 "여긴 뭐지"가 되므로
                // 그 칸이 무엇인지 말해 둔다(웹=globe · 이미지 · md · 터미널).
                // 테마 없이 claude·codex 가 돌면 그 로고(칸마다 다른 색).
                let isz = face.min(16.0);
                let (ix, iy) = (fx + (face - isz) / 2.0, fy + (face - isz) / 2.0);
                if !crate::sprites::draw_harness_logo(g, &info.agent, &info.pane, crate::sprites::LogoMotion::of(info.busy), ix, iy, isz) {
                    g.queue_icon(info.icon, ix, iy, isz, theme::text_dim());
                }
                crate::sprites::draw_pane_number(g, &info.pane, ix, iy, isz);
            }
        }
        if let Some(mark) = cell_mark(info).filter(|_| spoken) { mark.paint(g, *r); }
        // 탭이 여럿인 pane 은 칸 바닥 왼쪽에 **점 줄** — 몇째 탭이 앞에
        // 나와 있는지. 전엔 뒷장이 우상단으로 계단지는 카드 덱이었는데,
        // 폰 배치도가 점으로 말하게 되면서 데스크톱도 같은 말로 맞췄다
        // (2026-09-08 지시 「점 표시 있으니까 겹침은 빼고 pc 도 모바일처럼」).
        // 명단은 그대로 마우스를 올리면 편다(`deck_tip`).
        let n_tabs = info.tab_peeks.len();
        if n_tabs > 1 && mw > 16.0 && mh > 16.0 {
            let (dot, gap) = (2.5, 1.5);
            let dy = my + mh - dot - 3.0;
            let shown = n_tabs.min(6);
            let mut dx = mx + 8.0;
            for t in info.tab_peeks.iter().take(shown) {
                let w = if t.active { dot * 1.8 } else { dot };
                let col = if t.active {
                    theme::text_dim()
                } else {
                    theme::with_alpha(theme::text_mute(), 0x70)
                };
                round_rect(g, dx, dy, w, dot, dot / 2.0, col);
                dx += w + gap;
            }
        }
        // 끌고 있는 칸이 떨어질 자리 — 대상 칸의 그 모서리에 accent 띠.
        // 목록 줄의 위/아래 선과 같은 말을 네 방향으로 한다.
        if let Some((tid, zone, src)) = sb_row_drop.as_ref() {
            if id == src {
                g.rect(mx, my, mw, mh, theme::with_alpha(theme::bg(), 0x88));
            }
            if id == tid {
                let bar = 3.0_f32.min(mw / 3.0).min(mh / 3.0).max(1.0);
                let (x, y, w, h) = match zone {
                    crate::DropZone::Left => (mx, my, bar, mh),
                    crate::DropZone::Right => (mx + mw - bar, my, bar, mh),
                    crate::DropZone::Up => (mx, my, mw, bar),
                    crate::DropZone::Down | crate::DropZone::Center => {
                        (mx, my + mh - bar, mw, bar)
                    }
                };
                g.rect(x, y, w, h, theme::accent());
            }
        }
        end_item(g, info, mark);
    }
    // 「별도창」 띠 — 별도 OS 창으로 뗀 pane 이 떠나온 방 아래에 앉는다. 배치도 칸과 같은 그림이고 모서리의 나가기 아이콘이
    // 「지금 다른 창에 있다」를 말한다. 점선은 뒤에서 도는 칸의 것이라 여기서는 쓰지 않는다.
    let mut undock_tip: Option<(f32, f32, String)> = None;
    for ((room, id, r), info) in sb_undock.iter().zip(sb_undock_info.iter()) {
        let mark = begin_item(g, info);
        let (mx, my, mw, mh) = *r;
        let hov = sb_cursor.0 >= mx
            && sb_cursor.0 <= mx + mw
            && sb_cursor.1 >= my
            && sb_cursor.1 <= my + mh;
        g.hover_pointer |= hov;
        if hov {
            let who = if info.who.is_empty() { id.as_str() } else { info.who.as_str() };
            undock_tip = Some((mx + mw + 6.0, my, format!("별도창 · {who}")));
        }
        let ground = crate::room_row::well(*room == active_room);
        crate::render::map_cell(g, *r, if hov { theme::surface_hover() } else { ground }, ground, false, info.signal, info.quiet);
        let (fx, fy, face) = crate::sidebar_map::layout(*r).face;
        crate::sidebar_map::paint_title(g, *r, &info.student.title);
        // 얼굴은 어느 상태에서나 남는다 — 누구인지는 얼굴이, 무엇인지는 테두리와 그 옆 그림·낱말이 말한다.
        let posed = info.signal.is_some_and(|s| s.paint_pose(g, &info.who, (fx, fy, face), info.quiet));
        if !posed {
            let walked = info.busy
                && draw_student_walk(
                    g,
                    &info.who,
                    fx,
                    fy,
                    face,
                    anim_phase_secs(),
                );
            if !walked
                && !draw_student_face_anim(g, &info.who, fx, fy, face, anim_phase_secs())
            {
                let isz = face.min(16.0);
                let (ix, iy) = (fx + (face - isz) / 2.0, fy + (face - isz) / 2.0);
                if !crate::sprites::draw_harness_logo(g, &info.agent, &info.pane, crate::sprites::LogoMotion::of(info.busy), ix, iy, isz) {
                    g.queue_icon(info.icon, ix, iy, isz, theme::text_dim());
                }
                crate::sprites::draw_pane_number(g, &info.pane, ix, iy, isz);
            }
        }
        // 좁은 칸은 표식 자리가 하나라, 부르는 상태가 아니면 「별도창」 표시가 쓴다.
        let calls = info.error || info.signal.is_some_and(|s| s.solid_edge().is_some());
        if mw >= 64.0 || calls {
            if let Some(mark) = cell_mark(info) { mark.paint(g, *r); }
        }
        if mw >= 64.0 || (mw >= 22.0 && !calls) {
            g.queue_icon("external-link", mx + mw - 10.0, my + 2.0, 8.0, theme::text_mute());
        }
        end_item(g, info, mark);
    }
    g.pop_clip();
    (undock_tip, deck_tip)
}

/// 칸이 상태를 말하는 그림과 낱말.
fn cell_mark(info: &SidebarRowInfo) -> Option<crate::sidebar_map::Mark> {
    crate::sidebar_map::Mark::of(info.signal, info.busy, info.error && info.busy,
        crate::render::activity_text(info.busy_secs, info.busy || info.bg_active, info.compact_pct),
        info.behind.as_ref(), !info.who.is_empty() || !info.agent.is_empty())
}

/// 펼친 방의 pane 줄. 탭 카드가 그 자리를 이미 비워 뒀으므로(레이아웃이
/// 카드 높이에 목록만큼을 더해 준다) 여기서는 채우기만 한다.
pub(super) fn paint_rows(g: &mut gpu::GpuRenderer, s: &Strip, p: &Panes<'_>) {
    let sb_cursor = s.cursor;
    let Panes { rows: sb_rows, row_info: sb_row_info, row_drop: sb_row_drop, .. } = *p;
    for (k, ((wi, _, r), info)) in sb_rows.iter().zip(sb_row_info.iter()).enumerate() {
        let mark = begin_item(g, info);
        let (who, label, col, is_cur) =
            (&info.who, &info.label, &info.color, info.is_cur);
        let (rx, ry, rw, rh) = *r;
        // 목록 보기의 두 줄 행 — 다른 기기 방과 같은 그림(`sidebar_pulse::paint_row`).
        // 아래 한 줄짜리 그림은 숨긴 pane 꼬리 줄만 쓴다.
        if !info.stashed || Density::sidebar(s.w).is_wide() {
            let hover = sb_cursor.0 >= rx && sb_cursor.0 <= rx + rw
                && sb_cursor.1 >= ry && sb_cursor.1 <= ry + rh;
            crate::sidebar_pulse::paint_row(g, *r, &crate::sidebar_pulse::RowPaint {
                student: &info.student,
                detail: info.stashed.then_some(info.retention_label.unwrap_or("보관됨")),
                icon: info.icon,
                cur: is_cur,
                hover,
                busy: info.busy,
                signal: info.signal,
                quiet: info.quiet,
                compact_pct: info.compact_pct,
                bg_active: info.bg_active,
                behind: info.behind.as_ref(),
                busy_secs: info.busy_secs,
                muted: false,
                trouble: info.trouble.as_deref(),
            });
            end_item(g, info, mark);
            continue;
        }
        // 줄 사이 실선 — 같은 방 안의 칸막이라 방과 방을 가르는
        // 카드 테두리보다 옅어야 한다. 첫 줄 위에는 안 긋는다(카드
        // 머리와 목록은 이미 여백으로 갈려 있다).
        if k > 0
            && sb_rows
                .get(k - 1)
                .map(|(pw, _, _)| pw == wi)
                .unwrap_or(false)
        {
            g.rect(
                rx + 6.0,
                ry,
                rw - 12.0,
                1.0,
                theme::with_alpha(theme::border(), 0x50),
            );
        }
        let row_hover = sb_cursor.0 >= rx
            && sb_cursor.0 <= rx + rw
            && sb_cursor.1 >= ry
            && sb_cursor.1 <= ry + rh;
        if row_hover {
            round_rect(
                g,
                rx,
                ry,
                rw,
                rh,
                theme::radius_sm(),
                theme::surface_hover(),
            );
        }
        // 지금 보고 있는 pane 은 왼쪽 띠로 — 목록이 방을 넘나들어서
        // 표시가 없으면 "내가 있는 곳"을 매번 번호로 대조하게 된다.
        if is_cur {
            g.rect(rx, ry + 3.0, 2.0, rh - 6.0, theme::accent());
        }
        // 도는 중이면 학생이 **걷는다**(2026-08-11 지시: "진행중인거 학생
        // 워크로 나오게하고"). 얼굴 GIF 는 도는 동안에도 가만히 앉아 있어
        // 줄만 봐서는 이 pane 이 일하는지 멈춰 있는지 알 수 없었고, 그걸
        // 대신 말하던 게 카드의 작업 점이었다 — 걷게 하면 그 점이 필요
        // 없어진다. 원본이 256 정사각(전신 + 여백)이라 상자도 정사각이다.
        // 얼굴보다 4px 키우는 건 그 여백 때문 — 같은 크기로 두면 캐릭터가
        // 얼굴 GIF 보다 작아 보여 걷기 시작할 때 줄이 움찔한다.
        let face = rh - 6.0;
        let walked = info.busy
            && draw_student_walk(
                g,
                who,
                rx + 5.0,
                ry + 1.0,
                rh - 2.0,
                anim_phase_secs(),
            );
        let has_face = walked
            || draw_student_face_anim(
                g,
                who,
                rx + 7.0,
                ry + 3.0,
                face,
                anim_phase_secs(),
            );
        let has_face = has_face
            || crate::sprites::draw_harness_logo(g, &info.agent, &info.pane, crate::sprites::LogoMotion::of(info.busy), rx + 7.0, ry + 3.0, face);
        if !has_face {
            if info.icon != "terminal" {
                // 웹·이미지·md pane 줄 — 상태 점 대신 종류 아이콘.
                // 상태는 줄 끝 점이 이미 말한다.
                g.queue_icon(
                    info.icon,
                    rx + 7.0,
                    ry + (rh - 12.0) / 2.0,
                    12.0,
                    theme::text_dim(),
                );
            } else {
                circle_rect(g, rx + 9.0, ry + rh / 2.0 - 3.0, 6.0, *col);
            }
        }
        let name_x = rx + 7.0 + face + 6.0;
        // 경과 시간 — 상태 점 왼쪽. 이 줄에 오는 건 이제 **숨긴 pane**
        // 뿐이다(목록 뷰가 없어졌다). 숨긴 pane 은 트리에 없어 배치도
        // 칸이 아예 없으므로, 여기서 안 말하면 화면 어디에도 없다.
        let elapsed = info
            .busy_secs
            .filter(|_| info.busy || info.bg_active)
            .and_then(elapsed_label)
            .map(|t| {
                let (col, bold) = elapsed_style(info.busy_secs.unwrap_or(0));
                (t, col, bold)
            });
        // 이름 예산을 시간만큼 내준다 — 안 빼면 긴 제목이 시간 위로
        // 그려져 두 글자가 겹친 채 읽힌다(`clip_px` 는 자기 예산만 안다).
        let elapsed_w = elapsed
            .as_ref()
            .map(|(t, _, b)| g.measure_chrome_text(t, 10.0, *b) + 5.0)
            .unwrap_or(0.0);
        if let Some((t, col, bold)) = &elapsed {
            g.draw_text(
                rx + rw - 14.0 - (elapsed_w - 5.0),
                ry + (rh - 10.0) / 2.0,
                t,
                gpu::DrawOpts {
                    font_size: 10.0,
                    color: *col,
                    bold: *bold,
                    italic: false,
                },
            );
        }
        // 원격 pane 은 기계 이름 칩을 이름 앞에 — 얼굴·이름이 로컬과
        // 똑같아서, 이게 없으면 목록만 봐서는 어느 기계에서 도는지 알 수
        // 없다. 이름 예산에서 칩 폭을 미리 뺀다(겹침 방지, elapsed 와 같다).
        let mut name_x = name_x;
        if let Some(m) = info.machine.as_deref() {
            let chip_f = 9.0_f32;
            let cw = g.measure_chrome_text(m, chip_f, false) + 8.0;
            let ch = 13.0_f32;
            let cy = ry + (rh - ch) / 2.0;
            let fill = theme::raised_on(theme::surface(), false);
            crate::panel_rect_outlined(g, name_x, cy, cw, ch, theme::radius_sm(), fill);
            g.draw_text(
                name_x + 4.0,
                cy + (ch - chip_f) / 2.0,
                m,
                gpu::DrawOpts {
                    font_size: chip_f,
                    color: theme::accent(),
                    bold: true,
                    italic: false,
                },
            );
            name_x += cw + 5.0;
        }
        let budget = (rx + rw - 14.0 - elapsed_w - name_x).max(0.0);
        let retained_label = info.retention_label.map(|reason| format!("{reason} · {label}"));
        let txt = clip_px(g, retained_label.as_deref().unwrap_or(label), 11.0, false, budget);
        g.draw_text(
            name_x,
            ry + (rh - 11.0) / 2.0,
            &txt,
            gpu::DrawOpts {
                font_size: 11.0,
                // 숨긴 줄은 한 단 더 낮춘다 — 목록에 남아 있되 「지금 화면에
                // 있는 것」과 한눈에 갈려야 한다.
                color: if info.stashed {
                    theme::text_mute()
                } else if is_cur {
                    theme::text()
                } else {
                    theme::text_dim()
                },
                bold: false,
                italic: false,
            },
        );
        // 줄 끝 상태 점. 손이 필요한 줄에서는 **이 점이 깜빡인다** —
        // 예전엔 줄 전체를 숨쉬게 해서 알렸는데, 넓은 판이 은근히 밝아지는
        // 신호는 22px 줄에서는 배경 얼룩처럼 읽혔고 두 줄이 동시에 서면
        // 목록이 통째로 일렁였다(2026-08-11 지시: "숨쉬기말고 동그라미
        // 깜빡이게"). 점은 이미 그 줄의 상태를 말하던 자리라, 새 표시를
        // 더하는 대신 있던 것을 깜빡이게 하면 목록에 늘어나는 게 없다.
        let dot_x = rx + rw - 6.0;
        let dot_y = ry + rh / 2.0 - 3.0;
        if info.stashed {
            // 숨김 표시가 상태 점 자리를 대신 쓴다. 치워 둔 줄에 상태 점을
            // 그대로 두면 화면에 있는 줄과 구분이 안 된다 — 그리고 어차피
            // 그 상태(도는 중·기다림)는 화면에 없는 pane 의 것이라 지금
            // 손댈 수 있는 신호가 아니다.
            // ⚠️ 이름은 `icon_svg`(gpu.rs)에 **등록된 것**이어야 한다 — 없는
            // 이름은 오류 없이 아무것도 안 그린다(실측: "disabled" 로 두어
            // 표시가 통째로 사라졌고, 흐린 글자만 남아 원인이 안 보였다).
            g.queue_icon("minus", dot_x - 1.5, dot_y - 1.5, 9.0, theme::text_mute());
        } else if info.waiting && info.quiet {
            circle_rect(g, dot_x, dot_y, 6.0, theme::attention());
        } else if info.waiting {
            blink_dot(g, dot_x, dot_y, 6.0, theme::attention(), 1.0);
        } else if info.alert && info.quiet {
            circle_rect(g, dot_x, dot_y, 6.0, theme::accent());
        } else if info.alert {
            blink_dot(g, dot_x, dot_y, 6.0, theme::accent(), 2.0);
        } else {
            circle_rect(g, dot_x, dot_y, 6.0, *col);
        }
        end_item(g, info, mark);
    }
    // 끌고 있는 줄이 떨어질 자리 — 대상 줄의 위/아래 모서리에 긋는다.
    // 끌리는 줄 자신은 옅게 낮춰 "지금 손에 들려 있다"를 남긴다.
    if let Some((tid, zone, src)) = sb_row_drop.as_ref() {
        for (_, id, r) in sb_rows.iter() {
            if id == src {
                g.rect(r.0, r.1, r.2, r.3, theme::with_alpha(theme::bg(), 0x88));
            }
            if id == tid {
                let ly = if *zone == crate::DropZone::Up {
                    r.1
                } else {
                    r.1 + r.3 - 2.0
                };
                g.rect(r.0 + 4.0, ly, r.2 - 8.0, 2.0, theme::accent());
            }
        }
    }
}

pub(super) fn paint_edges(g: &mut gpu::GpuRenderer, s: &Strip, e: &Edges<'_>) {
    let Strip { x: tab_strip_x, w: tab_strip_w, view: sb_view, cursor: sb_cursor } = *s;
    let Edges {
        tabs: sb_tabs,
        plus: sb_plus,
        over_before: sb_over_before,
        over_after: sb_over_after,
        scroll: sb_scroll,
        drag_target: win_drag_target,
        menu_open,
        tray: sidebar_tray,
        disk,
    } = *e;
    // Device creation lives below the shared device list; each device header owns room creation.
    let (px, py, pw, ph) = sb_plus;
    let icon_only = sidebar_tray.is_some_and(|tray| tray.gear.is_some());
    let plus_hover = sb_cursor.0 >= px
        && sb_cursor.0 <= px + pw
        && sb_cursor.1 >= py
        && sb_cursor.1 <= py + ph;
    if plus_hover {
        hover_rect(g, px, py, pw, ph, theme::radius_md());
    }
    let label = if Density::sidebar(tab_strip_w).is_wide() { "기기 추가 · 컴퓨터·폰 연결" } else { "기기 추가" };
    let label_w = g.measure_chrome_text(label, 11.5, false);
    let show_label = !icon_only && pw >= label_w + theme::ICON_SIZE + 24.0;
    let total_w = theme::ICON_SIZE + if show_label { 8.0 + label_w } else { 0.0 };
    let left = px + (pw - total_w) / 2.0;
    g.queue_icon("monitor", left, py + (ph - theme::ICON_SIZE) / 2.0,
        theme::ICON_SIZE, if plus_hover { theme::text() } else { theme::text_dim() });
    g.queue_icon("plus", left + theme::ICON_SIZE - 4.0, py + ph / 2.0 + 1.0,
        8.0, if plus_hover { theme::text() } else { theme::text_dim() });
    if show_label {
        g.draw_text(left + theme::ICON_SIZE + 8.0, py + (ph - 11.5) / 2.0 - 1.0,
            label, gpu::DrawOpts { font_size: 11.5, color: theme::text_dim(), bold: false, italic: false });
    }
    // Overflow chevrons: up in the slot above the first tab, down
    // under the "+" — more windows exist past that edge, wheel
    // over the strip scrolls the run.
    if let Some((_, (ftx, _, ftw, _))) = sb_tabs.first() {
        let cis = 12.0_f32;
        let ccx = ftx + (ftw - cis) / 2.0;
        if sb_over_before {
            g.queue_icon(
                "chevron-up",
                ccx,
                sb_view.0 - 13.0,
                cis,
                theme::text_mute(),
            );
        }
        if sb_over_after {
            g.queue_icon("chevron-down", ccx, py + ph + 4.0, cis, theme::text_mute());
        }
    }
    // 목록이 넘칠 때의 가장자리 표시 — 파일트리 칼럼과 같은 모양이다
    // (흐림 + 올렸을 때만 뜨는 막대). chevron 은 남긴다: 막대가 hover
    // 전용이라, 손을 안 올린 평소엔 저 화살표가 유일한 힌트다.
    if let Some((view_top, viewport_h, content_h, scrolled)) = sb_scroll {
        let view_bottom = view_top + viewport_h;
        let overflow = content_h - viewport_h;
        let fade_h = 28.0_f32;
        let strips = 16;
        let strip_h = fade_h / strips as f32 + 0.5;
        // 칸 쪽 가장자리의 실선 한 픽셀은 흐림으로 덮지 않는다.
        let fade_x = if tab_strip_x > 0.0 { tab_strip_x + 1.0 } else { 0.0 };
        // 위쪽 흐림은 첫 픽셀에 탁 켜지지 않게 `fade_h` 만큼 스크롤하는
        // 동안 서서히 들어온다.
        if scrolled > 0.5 {
            let k = (scrolled / fade_h).min(1.0);
            for i in 0..strips {
                let t = i as f32 / (strips - 1) as f32;
                let a = ((1.0 - t) * 0.92 * k * 255.0) as u8;
                g.rect(
                    fade_x,
                    view_top + t * fade_h,
                    tab_strip_w - 1.0,
                    strip_h,
                    theme::with_alpha(theme::panel_bg(), a),
                );
            }
        }
        if scrolled < overflow - 0.5 {
            let k = ((overflow - scrolled) / fade_h).min(1.0);
            for i in 0..strips {
                let t = i as f32 / (strips - 1) as f32;
                let a = (t * 0.92 * k * 255.0) as u8;
                g.rect(
                    fade_x,
                    view_bottom - fade_h + t * fade_h,
                    tab_strip_w - 1.0,
                    strip_h,
                    theme::with_alpha(theme::panel_bg(), a),
                );
            }
        }
        let over_col = sb_cursor.0 >= tab_strip_x
            && sb_cursor.0 < tab_strip_x + tab_strip_w
            && sb_cursor.1 >= view_top
            && sb_cursor.1 < view_bottom;
        if over_col {
            let thumb_h = (viewport_h * viewport_h / content_h).max(28.0);
            let thumb_y = view_top
                + (viewport_h - thumb_h) * (scrolled / overflow).clamp(0.0, 1.0);
            pill_rect(
                g,
                tab_strip_x + tab_strip_w - 6.0,
                thumb_y,
                3.5,
                thumb_h,
                theme::with_alpha(theme::text(), 0x66),
            );
        }
    }
    // 재배치 드래그 중이면 떨어질 자리에 가로 막대. 마지막 탭 아래로
    // 미는 경우만 끝 모서리에 붙는다(target == 마지막 + 1).
    if let Some(t) = win_drag_target {
        let bar_y = sb_tabs
            .iter()
            .find(|(i, _)| *i == t)
            .map(|(_, r)| r.1 - SIDEBAR_TAB_GAP / 2.0)
            .or_else(|| {
                sb_tabs
                    .last()
                    .filter(|(i, _)| t == i + 1)
                    .map(|(_, r)| r.1 + r.3 + SIDEBAR_TAB_GAP / 2.0)
            });
        if let (Some(by), Some((_, fr))) = (bar_y, sb_tabs.first()) {
            g.rect(fr.0, by - 1.5, fr.2, 3.0, theme::accent());
        }
    }
    // ── 하단 트레이 ── 기기 추가. 목록과 얇은 선으로
    // 갈라 "목록의 마지막 항목"이 아니라 별도 층으로 읽히게 한다.
    // "+" 피커가 열려 있으면 스킵 — 팝업이 이 자리를 덮는데 아이콘
    // 글리프는 rect 위 레이어라 비쳐 올라온다(가려지는 chrome 은 안
    // 그린다는 관례).
    if !menu_open {
        if let Some(tray) = sidebar_tray {
            if let (Some(rect), Some(card)) = (tray.disk, disk) {
                crate::disk_warning::paint_card(g, rect, card, sb_cursor);
            }
            let line_y = tray.line_y;
            if icon_only {
                return;
            }
            g.rect(
                tab_strip_x + SIDEBAR_TAB_INSET,
                line_y,
                (tab_strip_w - SIDEBAR_TAB_INSET * 2.0).max(0.0),
                1.0,
                theme::border(),
            );
        }
    }
}

/// 사이드바 줄·방 메뉴의 항목. 그리는 메뉴와 맥 NSMenu 가 같이 쓴다.
pub(crate) fn row_menu_items<'a>(m: &RowMenu<'a>) -> Vec<(SidebarMenuAction, &'a str)> {
    // pane 이 비면 방 메뉴 — 본문 보기 전환·이름·닫기(2026-09-08 지시).
    if m.pane.is_empty() {
        vec![
            // 문구는 **그 방** 기준이다 — 옆 방이 목록이라고 이 방
            // 메뉴가 「배치도로 보기」로 뜨면 누를 때마다 어긋난다.
            if m.room_is_list {
                (SidebarMenuAction::MapBody, "배치도로 보기")
            } else {
                (SidebarMenuAction::ListBody, "목록으로 보기")
            },
            (SidebarMenuAction::RenameRoom, "이름 바꾸기"),
            (SidebarMenuAction::ResetRoomSize, "미니맵 크기 초기화"),
            (SidebarMenuAction::HideRoom, "방 숨기기"),
            (SidebarMenuAction::CloseRoom, "방 닫기"),
            (SidebarMenuAction::TogglePulse, m.pulse_label),
        ]
    } else if m.hidden {
        // 숨긴 것은 「무엇이었나」부터 궁금하다 — 배치를 안 건드리고 보는
        // 길을 먼저 둔다(2026-09-21 지시 「숨긴건 누르면 미리보기랑 보이기」).
        vec![(SidebarMenuAction::Unhide, "다시 보이기")]
    } else if m.undocked {
        // 별도창 pane 에 「숨기기」를 주면 stash 가 remove_pane 으로 새어
        // 트리 밖 pane 을 죽인다 — 되돌리기 하나만.
        vec![(SidebarMenuAction::Dock, "본창으로 되돌리기")]
    } else {
        // 다른 기기 칸 메뉴(`sidebar_navigation::draw_menu`)와 같은 두 줄이다 — 자리가 같으면
        // 항목도 같아야 누른 사람이 기계마다 다른 것을 외우지 않는다.
        let mut v = vec![
            (SidebarMenuAction::ClosePane, "칸 닫기"),
            (SidebarMenuAction::Hide, "칸 숨기기"),
        ];
        if m.weather_on {
            v.extend(crate::weather::model::PaneWeather::MENU.iter().map(|&w| (SidebarMenuAction::Weather(w), w.menu_label())));
        }
        v
    }
}

pub(super) fn paint_row_menu(
    g: &mut gpu::GpuRenderer,
    s: &Strip,
    bottom: f32,
    m: &RowMenu<'_>,
    rects: &mut Vec<(SidebarMenuAction, Rect)>,
) {
    let Strip { x: tab_strip_x, w: tab_strip_w, cursor: sb_cursor, .. } = *s;
    let (mx0, my0) = m.anchor;
    // 이미 숨긴 줄이면 되돌리기 한 갈래만 낸다 — 같은 자리에서 같은
    // 동작을 토글로 부르는 편이 항목 두 개를 늘 보여주는 것보다 낫다.
    let items = row_menu_items(m);
    let weather_now = m.weather_now;
    const MIH: f32 = 28.0;
    let widest = items
        .iter()
        .map(|(_, l)| g.measure_chrome_text(l, 13.0, false))
        .fold(0.0f32, f32::max);
    let mw = (widest + 32.0).min((tab_strip_w - 8.0).max(80.0));
    let mh = 12.0 + items.len() as f32 * MIH;
    // 사이드바 안에 가둔다 — 넘치면 오른쪽 파일트리 위로 삐져나간다.
    // 시저로 자를 수도 있지만, 반쯤 잘린 메뉴는 읽을 수가 없다.
    // 안 보이게 자르는 것보다 자리를 옮겨 다 보이는 편이 낫다.
    let mx = mx0.min(tab_strip_x + (tab_strip_w - mw - 4.0).max(4.0)).max(tab_strip_x + 4.0);
    let my = my0
        .min((bottom - mh - 6.0).max(title_h()))
        .max(title_h());
    panel_rect_outlined(g, mx, my, mw, mh, theme::radius_md(), theme::surface());
    rects.clear();
    for (i, (a, label)) in items.iter().enumerate() {
        let r = (mx + 4.0, my + 6.0 + i as f32 * MIH, mw - 8.0, MIH);
        let hov = sb_cursor.0 >= r.0
            && sb_cursor.0 <= r.0 + r.2
            && sb_cursor.1 >= r.1
            && sb_cursor.1 <= r.1 + r.3;
        g.hover_pointer |= hov;
        if hov {
            hover_rect(g, r.0, r.1, r.2, r.3, theme::radius_sm());
        }
        let chosen = *a == SidebarMenuAction::Weather(weather_now);
        let label = clip_px(g, label, 13.0, chosen, (r.2 - 24.0).max(0.0));
        g.draw_text(
            r.0 + 12.0,
            r.1 + (MIH - 13.0) / 2.0,
            &label,
            gpu::DrawOpts {
                font_size: 13.0,
                color: if chosen { theme::accent() } else { theme::text() },
                bold: chosen,
                italic: false,
            },
        );
        rects.push((*a, r));
    }
}
