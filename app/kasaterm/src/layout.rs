//! pane 레이아웃 조작 — split/move/close/focus/swap/drop/divider/zoom/tab + 좌표·resize. daemon-authoritative.
use super::*;

/// Rebuild visibility even when the active room has lost its last pane. Live
/// PTYs may remain in the revive list, but must no longer be published as open.
fn publish_workspace_layout<'a>(
    ws: &mut Workspace,
    active: Option<&kasa_pty::PtyLayout>,
    layouts: impl Iterator<Item = (usize, &'a kasa_pty::PtyLayout)>,
    undocked: Vec<(String, usize)>,
    (cols, rows): (u16, u16),
) {
    ws.layout = active.filter(|tree| tree.leaves().len() > 1)
        .map(|tree| tree.to_tmux_layout(cols, rows));
    ws.active_window_panes = active.into_iter().flat_map(|tree| tree.leaves())
        .map(str::to_string).collect();
    let mut pane_windows = HashMap::new();
    let mut window_layouts = HashMap::new();
    for (index, layout) in layouts {
        for leaf in layout.leaves() {
            pane_windows.insert(leaf.to_string(), index);
        }
        window_layouts.insert(index, layout.to_tmux_layout(cols, rows));
    }
    // Detached OS windows are still visible; hidden panes are not.
    ws.undocked.clear();
    for (pane, home) in undocked {
        pane_windows.insert(pane.clone(), home);
        ws.undocked.insert(pane);
    }
    // Tabs inherit visibility only from a currently visible outer pane.
    for (pid, outer) in &ws.pid_to_pane {
        if let Some(index) = pane_windows.get(outer).copied() {
            pane_windows.entry(pid.clone()).or_insert(index);
        }
    }
    ws.window_layouts = window_layouts;
    ws.pane_window = pane_windows;
}

const REMOTE_PENDING_INPUT_LIMIT: usize = 64 * 1024;
const REMOTE_PENDING_INPUT_ERROR: &str = "연결 대기 중 입력이 너무 커서 새 셸 생성을 취소했어요";

#[derive(Default)]
struct PendingRemoteBuffer {
    bytes: Vec<u8>,
    overflowed: bool,
}

impl PendingRemoteBuffer {
    fn push(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        if self.overflowed || bytes.len() > REMOTE_PENDING_INPUT_LIMIT - self.bytes.len() {
            self.bytes.clear();
            self.overflowed = true;
            return Err(std::io::Error::other(REMOTE_PENDING_INPUT_ERROR));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }
}

struct PendingRemoteInput {
    input: Arc<Mutex<PendingRemoteBuffer>>,
    proxy: winit::event_loop::EventLoopProxy<UserEvent>,
}

impl std::io::Write for PendingRemoteInput {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let mut input = self.input.lock().unwrap();
        let already_failed = input.overflowed;
        let result = input.push(bytes);
        if result.is_err() && !already_failed {
            let _ = self.proxy.send_event(UserEvent::RepoCatchup(REMOTE_PENDING_INPUT_ERROR.to_string()));
        }
        result?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}

pub(crate) struct RemoteShellReady {
    pane: String,
    expected: std::sync::Weak<kasa_pty::PtySession>,
    input: Arc<Mutex<PendingRemoteBuffer>>,
    proxy: winit::event_loop::EventLoopProxy<UserEvent>,
    base: String,
    remote_id: Option<String>,
    outcome: Mutex<Option<std::result::Result<Arc<kasa_pty::PtySession>, String>>>,
}

impl std::fmt::Debug for RemoteShellReady {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteShellReady").field("pane", &self.pane).finish()
    }
}

impl Drop for RemoteShellReady {
    fn drop(&mut self) {
        // 창이 닫혀 완료 이벤트가 소비되지 못해도 생성한 원격 셸은 회수한다.
        if self.outcome.get_mut().unwrap().is_some() {
            if let Some(remote_id) = self.remote_id.take() {
                let base = self.base.clone();
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    cleanup_new_remote_shell(&base, &remote_id, &proxy);
                });
            }
        }
    }
}

fn cleanup_new_remote_shell(base: &str, pane: &str, proxy: &winit::event_loop::EventLoopProxy<UserEvent>) {
    if let Err(error) = kasa_remote::remote::close_remote_pane(base, pane, None, true) {
        eprintln!("[remote-spawn] cleanup failed: base={base} pane={pane}: {error:#}");
        let _ = proxy.send_event(UserEvent::RepoCatchup(
            "새 원격 셸을 정리하지 못했어요. 미니 창에 남아 있을 수 있어요".to_string(),
        ));
    }
}

/// 본문 중앙의 "안에 넣기" 존 반경 — pane 반폭·반높이를 1.0 으로 본 정규화 좌표.
/// 0.42 면 중앙 사각형이 pane 의 42%×42% 를 먹고, 네 쐐기는 여전히 각 변을
/// 통째로 낀다. 더 좁히면(0.25) 조준이 어려워 "안 붙는다"로 읽히고, 더 넓히면
/// 가장자리 split 을 노릴 때 중앙이 걸린다.
const DROP_CENTER_R: f32 = 0.42;

fn contained_cell_scale(manual: f32, usable: (f32, f32), grid: (f32, f32), cell: (f32, f32)) -> f32 {
    let manual = manual.max(0.1);
    let fit = (usable.0 / (grid.0.max(1.0) * cell.0.max(1.0)))
        .min(usable.1 / (grid.1.max(1.0) * cell.1.max(1.0)));
    if !fit.is_finite() || fit >= manual {
        manual
    } else {
        (fit * 0.999).max(0.001)
    }
}

fn pixel_cell(offset: f32, cell: f32, scale: f32) -> u16 {
    (offset.max(0.0) / (cell * scale).max(f32::EPSILON)).floor() as u16
}

fn projection_grid_size(projection: &crate::mirror_view::Projection) -> (u16, u16) {
    (
        projection.rows.iter().map(Vec::len).max().unwrap_or(0).min(u16::MAX as usize) as u16,
        projection.rows.len().min(u16::MAX as usize) as u16,
    )
}

/// `moving` 이 `target` 의 `zone` 쪽에 맞붙었나 — `insert_beside` 가 남기는 모양(둘이 한 칸을 그 방향으로
/// 나눠 가진다)을 칸 좌표로 잰다.
fn leaf_beside(tree: &kasa_pty::PtyLayout, moving: &str, target: &str, zone: DropZone) -> bool {
    let rects = tree.leaf_rects(10_000, 10_000);
    let find = |id: &str| rects.iter().find(|r| r.0 == id).map(|&(_, x, y, w, h)| (x, y, w, h));
    let (Some((mx, my, mw, mh)), Some((tx, ty, tw, th))) = (find(moving), find(target)) else { return false };
    match zone {
        DropZone::Right => mx == tx + tw && my == ty && mh == th,
        DropZone::Left => mx + mw == tx && my == ty && mh == th,
        DropZone::Down => my == ty + th && mx == tx && mw == tw,
        DropZone::Up => my + mh == ty && mx == tx && mw == tw,
        DropZone::Center => false,
    }
}

fn zone_word(zone: DropZone) -> &'static str {
    match zone {
        DropZone::Left => "왼쪽",
        DropZone::Right => "오른쪽",
        DropZone::Up => "위",
        DropZone::Down => "아래",
        DropZone::Center => "가운데",
    }
}

#[cfg(test)]
mod mirror_hit_bounds_tests {
    #[test]
    fn taller_and_wider_viewer_cells_are_not_clamped_to_source_size() {
        let source = vec![vec![crate::GridCell::blank(); 8]];
        for (cols, rows) in [(4, 3), (12, 5)] {
            let view = crate::mirror_view::project(&source, (0, 0), cols, rows, None, None);
            let (width, height) = super::projection_grid_size(&view);
            assert_eq!((width, height), (cols as u16, rows as u16));
            let col = super::pixel_cell((cols as f32 - 0.5) * 10.0, 10.0, 1.0);
            let row = super::pixel_cell((rows as f32 - 0.5) * 20.0, 20.0, 1.0);
            assert_eq!((col.min(width - 1), row.min(height - 1)), (cols as u16 - 1, rows as u16 - 1));
        }
    }
}

/// pane 중심 기준 정규화 offset → 드롭 존. 순수 함수(단위테스트 대상).
///
/// 4방향 판정은 raw 픽셀 거리가 아니라 정규화 offset 으로 한다 — 픽셀 거리를
/// 비교하면 가로로 넓은 pane 은 Up/Down 쐐기가 좁아져 "끝까지 가야" 방향이
/// 나왔다. half-w/half-h 로 나눠 정사각형 공간에서 비교하면 네 방향이 공평한
/// 90° 쐐기를 받는다.
///
/// 중앙은 어느 쪽으로 가를지 정할 수 없는 자리이므로 split 이 아니라 병합
/// (`Center` = 이 pane 의 탭으로 들어가기)이다. 이 존이 없으면 pane 을 통째로
/// 끌어 놓을 때 헤더 띠(28px)를 정확히 맞히지 않는 한 무조건 split 이 됐다.
/// 방향을 안 준 split 이 고를 축 — **긴 쪽을 쪼갠다.**
///
/// 사용자 2026-08-05: "너무 가로로나 세로로 안 길게". 늘 같은 방향으로 쪼개면 네 번째
/// pane 쯤에서 종잇장이 된다. 긴 축을 자르면 정사각에 가까워지고, 다음 split 은 자연히
/// 반대 축을 골라 격자가 된다.
///
/// 판정은 **셀이 아니라 픽셀**로 한다 — 셀은 세로로 2.5배 길어(7×17.5) 80×24 pane 은
/// 셀로는 "가로가 3배"지만 화면에선 거의 정사각이다. 눈에 보이는 모양이 기준이다.
///
/// 다만 가로로 쪼개 **80칸을 못 지키면** 세로로 돌린다 — 코드·로그가 접히는 건 좀
/// 길쭉한 것보다 나쁘다. 반대로 세로로 쪼개 16줄을 못 지키면 가로로. 둘 다 못 지키면
/// 긴 축 규칙 그대로(더 나은 선택이 없다).
///
/// 최소 줄수가 16인 이유: claude 입력박스만 5줄이라 12줄짜리 pane 은 대화가 두 줄
/// 보인다. 「좁은 것보다 짧은 게 낫다」가 성립하려면 짧은 쪽이 실제로 쓸 만해야 한다 —
/// 12로 뒀다가 80×24 pane(표준 크기)이 12줄 두 장으로 갈렸다.
/// 칸 좌표(0..1 `[x,y,w,h]`)에서 BSP 트리를 되살린다 — 원본 기기의 방 배치를 이쪽 창에
/// 그대로 세울 때. 칸들은 BSP 에서 나온 것이라 늘 한 직선으로 둘로 가를 수 있다(길로틴).
/// 반올림 오차만큼(`EPS`) 너그럽게 본다. 못 가르면 None — 호출자가 고른 나눔으로 간다.
pub(crate) fn layout_from_rects(cells: &[(String, [f32; 4])]) -> Option<kasa_pty::PtyLayout> {
    const EPS: f32 = 0.02;
    match cells {
        [] => return None,
        [(id, _)] => return Some(kasa_pty::PtyLayout::single(id)),
        _ => {}
    }
    let x0 = cells.iter().map(|(_, r)| r[0]).fold(f32::MAX, f32::min);
    let y0 = cells.iter().map(|(_, r)| r[1]).fold(f32::MAX, f32::min);
    let x1 = cells.iter().map(|(_, r)| r[0] + r[2]).fold(f32::MIN, f32::max);
    let y1 = cells.iter().map(|(_, r)| r[1] + r[3]).fold(f32::MIN, f32::max);
    // 세로선(x)으로 먼저, 안 되면 가로선(y). 한쪽 후보는 어떤 칸의 오른쪽 변이다.
    for (dir, lo, hi, axis) in [
        (kasa_pty::SplitDir::Horizontal, x0, x1, 0usize),
        (kasa_pty::SplitDir::Vertical, y0, y1, 1usize),
    ] {
        let mut cuts: Vec<f32> = cells.iter().map(|(_, r)| r[axis] + r[axis + 2])
            .filter(|&c| c > lo + EPS && c < hi - EPS).collect();
        cuts.sort_by(f32::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < EPS);
        for cut in cuts {
            let (a, b): (Vec<_>, Vec<_>) = cells.iter().cloned()
                .partition(|(_, r)| r[axis] + r[axis + 2] <= cut + EPS);
            if a.is_empty() || b.is_empty() || b.iter().any(|(_, r)| r[axis] < cut - EPS) {
                continue;
            }
            let (Some(la), Some(lb)) = (layout_from_rects(&a), layout_from_rects(&b)) else { continue };
            return Some(kasa_pty::PtyLayout::Split {
                dir, ratio: ((cut - lo) / (hi - lo)).clamp(0.05, 0.95),
                a: Box::new(la), b: Box::new(lb),
            });
        }
    }
    None
}

pub(crate) fn split_dir(axis: kasa_socket::backend::SeamAxis) -> kasa_pty::SplitDir {
    match axis {
        kasa_socket::backend::SeamAxis::Horizontal => kasa_pty::SplitDir::Horizontal,
        kasa_socket::backend::SeamAxis::Vertical => kasa_pty::SplitDir::Vertical,
    }
}

pub(crate) fn seam_axis(dir: kasa_pty::SplitDir) -> kasa_socket::backend::SeamAxis {
    match dir {
        kasa_pty::SplitDir::Horizontal => kasa_socket::backend::SeamAxis::Horizontal,
        kasa_pty::SplitDir::Vertical => kasa_socket::backend::SeamAxis::Vertical,
    }
}

pub(crate) fn pick_split_axis(px_w: f32, px_h: f32, cols: u16, rows: u16) -> kasa_pty::SplitDir {
    use kasa_pty::SplitDir::{Horizontal, Vertical};
    let long_axis = if px_w >= px_h { Horizontal } else { Vertical };
    match long_axis {
        Horizontal if cols / 2 < MIN_PANE_COLS && rows / 2 >= MIN_PANE_ROWS => Vertical,
        Vertical if rows / 2 < MIN_PANE_ROWS && cols / 2 >= MIN_PANE_COLS => Horizontal,
        d => d,
    }
}

/// 쓸 만한 pane 의 하한. `pick_split_axis` 의 축 선택과 `split_fleet` 의 인원 상한이
/// **같은 숫자**를 봐야 한다 — 축은 「80칸을 못 지키니 세로로」라고 판단했는데 인원
/// 상한이 다른 기준이면, 축 판단이 피하려던 좁은 pane 을 인원이 다시 만든다.
///
/// 16줄인 이유는 claude 입력박스만 5줄이라 12줄 pane 은 대화가 두 줄 보인다는 것이다
/// (12로 뒀다가 표준 80×24 pane 이 12줄 두 장으로 갈렸다).
pub(crate) const MIN_PANE_COLS: u16 = 80;
pub(crate) const MIN_PANE_ROWS: u16 = 16;
/// 벤토 격자가 고르는 모양의 칸 폭 하한 — 줄 수를 고를 때 이만큼은 남기려 한다. 줄은 `MIN_PANE_ROWS`
/// 그대로 — 입력박스 5줄 때문에 그 밑은 대화가 안 보인다.
pub(crate) const BENTO_MIN_COLS: u16 = 40;
/// 새 칸을 탭으로 보내는 하한 — kasa-pty 가 지키는 물리 하한과 같다. 그 위로는 좁아져도 칸으로 연다
/// (2026-10-19 「스플릿으로 열게하자」 — 40칸 밑이면 탭으로 보내 맥미니 다섯 칸 방에서 학생이 다 탭에 숨었다).
const BENTO_FLOOR_COLS: u16 = 20;
const BENTO_FLOOR_ROWS: u16 = 6;

/// 벤토에 부을 칸 순서 — 화면에서 읽은 순서(`read`)에서 `added` 를 빼 `opener` 뒤에 다시
/// 끼운다. `opener` 가 먼저 연 칸들이 바로 뒤에 잇대어 있으면 그 끝에 끼워 부른 순서를 지킨다.
/// 트리에 없는 `added` 는 버리고, `opener` 를 못 찾으면 맨 뒤에 둔다.
fn bento_order<'a>(
    read: Vec<String>,
    added: &[String],
    opener: Option<&str>,
    opener_of: impl Fn(&str) -> Option<&'a str>,
) -> Vec<String> {
    let added: Vec<String> = added.iter().filter(|id| read.contains(id)).cloned().collect();
    let mut order: Vec<String> = read.into_iter().filter(|id| !added.contains(id)).collect();
    let at = opener
        .and_then(|o| order.iter().position(|id| id == o))
        .map(|i| {
            let mut j = i + 1;
            while order.get(j).is_some_and(|id| opener_of(id) == Some(order[i].as_str())) {
                j += 1;
            }
            j
        })
        .unwrap_or(order.len());
    order.splice(at..at, added);
    order
}

pub(crate) fn drop_zone_for_offsets(nx: f32, ny: f32) -> DropZone {
    if nx.abs() < DROP_CENTER_R && ny.abs() < DROP_CENTER_R {
        return DropZone::Center;
    }
    drop_edge_for_offsets(nx, ny)
}

/// 가운데 없이 가장 가까운 모서리만 — 사이드바 배치도 칸처럼 작아서 Center 가
/// 사고(탭으로 합쳐짐)가 되기 쉬운 과녁용.
pub(crate) fn drop_edge_for_offsets(nx: f32, ny: f32) -> DropZone {
    if nx.abs() > ny.abs() {
        if nx < 0.0 {
            DropZone::Left
        } else {
            DropZone::Right
        }
    } else if ny < 0.0 {
        DropZone::Up
    } else {
        DropZone::Down
    }
}

/// 「원본 격자 그대로 키워 맞춤」 판정과 그때의 (탭, 칸 격자, 원본 격자).
type MirrorFit = (String, [u16; 4], bool);

thread_local! {
    /// 칸마다 판정을 크기·탭이 바뀔 때만 다시 잰다 — 글이 바뀔 때마다 재면 문단 몇 줄 차이로 글자 크기가
    /// 오락가락한다.
    static MIRROR_FIT: std::cell::RefCell<HashMap<String, MirrorFit>> = Default::default();
}

impl App {
    /// 지금 화면에 보이는 pane id — 활성 방(`active_window`)의 BSP leaf 와, 그 leaf
    /// 자리에 사는 보조 탭들.
    ///
    /// damage gate 와 애니메이션 펌프가 **모든 방의 모든 pane** 을 세고 있었다. 방마다
    /// claude 를 띄우면 그 pane 들이 죄 「working」이라, **보이지도 않는 헤더 바** 하나
    /// 때문에 앱이 상시 30fps 를 갈았다(2026-08-13 실측: pane 12개·방 4개). 빈
    /// 인스턴스는 claude 가 없어 재현되지 않아서, 이 증상이 오래 「스크롤이 버벅인다」로
    /// 보였다 — 정작 스크롤 경로는 멀쩡했다.
    ///
    /// 안 보이는 pane 은 상태가 바뀌어도 그릴 그림이 없으니 판정에서 뺀다. 방을 전환하는
    /// 순간엔 `chrome_dirty` 가 서고, 그릴 때 셀은 항상 PTY 의 최신 상태를 다시 읽으므로
    /// 「전환했더니 옛 화면」이 되지는 않는다.
    pub(crate) fn visible_pane_ids(&self) -> std::collections::HashSet<String> {
        let mut set: std::collections::HashSet<String> = self
            .pty_layout
            .as_ref()
            .map(|l| l.leaves().into_iter().map(String::from).collect())
            .unwrap_or_default();
        // 보조 탭의 pty 는 leaf 가 아니다 — 화면을 든 건 그 탭이 사는 바깥 pane 이라,
        // 바깥이 보이면 안쪽도 보이는 것으로 센다(`window_of_pane` 과 같은 접기 규칙).
        if let Ok(ws) = self.ws.lock() {
            let inner: Vec<String> = ws
                .panes
                .keys()
                .filter(|id| {
                    ws.outer_for_pty(id.as_str())
                        .is_some_and(|outer| set.contains(&outer))
                })
                .cloned()
                .collect();
            set.extend(inner);
        }
        set
    }

    /// 렌더·포인터·IME가 같은 셀 간격을 써야 축소된 원본 창의 끝열을
    /// 눌렀을 때도 그 열에 입력이 간다. 사용자가 고른 수동배율은 보존한다.
    pub(crate) fn pane_display_scale(&self, ws: &Workspace, id: &str) -> f32 {
        let manual = self.pane_font_scales.get(id).copied().unwrap_or(1.0).max(0.1);
        let Some(pane) = ws.panes.get(id) else { return manual };
        if let Some(fit) = self.mirror_source_fit(ws, id) {
            return fit;
        }
        let active_pid = pane.tabs.get(pane.active_tab)
            .and_then(|tab| tab.pid.as_deref()).unwrap_or(id);
        // A mirror now lays out text at its own columns/rows. Never make its
        // font smaller merely because the source window is larger — except a
        // shell mirror inside a full-screen program, which cannot be re-wrapped
        // and is only shown shrunk until the source grid follows this pane
        // (docs/mirror-render.md).
        let needs_fit = if kasa_remote::remote::is_view_pane(active_pid) {
            self.mirror_kind(active_pid) != crate::mirror_render::MirrorKind::Chat
                && pane.term().is_some_and(|t| t.alt_screen)
        } else {
            self.pty.get(active_pid).is_some_and(|session| session.has_viewer_size_control())
        };
        if !needs_fit {
            return manual;
        }
        let Some(term) = pane.term() else { return manual };
        contained_cell_scale(manual, self.pane_body_px(ws, pane, id),
            (term.cols.max(1) as f32, term.cells.len().max(1) as f32), (self.cell.w.max(1.0), self.cell.h.max(1.0)))
    }

    /// 칸 본문(헤더·상태줄·안쪽 여백을 뺀) 논리 px.
    fn pane_body_px(&self, ws: &Workspace, pane: &PaneState, id: &str) -> (f32, f32) {
        let (cols, rows) = self.window_cells();
        let bounds = self.effective_leaf_rects(cols, rows).into_iter()
            .find(|(pane_id, ..)| pane_id == id)
            .map(|(_, _, _, w, h)| (w, h))
            .or_else(|| ws.layout.as_ref().and_then(|layout| {
                layout.leaves().into_iter().find_map(|leaf| match leaf {
                    Layout::Pane { id: pane_id, w, h, .. } if format!("%{pane_id}") == id => Some((*w, *h)),
                    _ => None,
                })
            }))
            .unwrap_or((cols, rows));
        let cw = self.cell.w.max(1.0);
        let ch = self.cell.h.max(1.0);
        (
            (bounds.0 as f32 * cw - 2.0 * f32::from(self.pane_options.padding_x)).max(cw),
            (bounds.1 as f32 * ch - pane.header_px() - 2.0 * f32::from(self.pane_options.padding_y)).max(ch),
        )
    }

    /// 터미널로 보는 풀스크린(alt-screen) Claude·코덱스 거울을 다시 접지 않고 원본 격자 그대로 칸에 맞춘
    /// 배율. 풀스크린 앱은 지난 줄을 앱 안에만 두어, 다시 접은 화면이 칸보다 짧으면 위를 채울 줄이 없다
    /// (docs/mirror-render.md). 원본보다 좁은 칸은 줄여서라도 원본을 다 보인다 — 키우지는 않는다: 원본이
    /// 작으면 보통 글자로 다시 접고, 보는 동안 원본 격자가 이 칸 크기를 따라온다(`mirror_follow.rs`).
    /// 넓고 낮은 칸은 다시 접는 편이 글자가 커서 그대로 둔다. 다시 접은 화면이 칸을 채우면 None.
    pub(crate) fn mirror_source_fit(&self, ws: &Workspace, id: &str) -> Option<f32> {
        let pane = ws.panes.get(id)?;
        let pid = ws.active_tab_pid(id);
        let term = pane.term().filter(|t| t.alt_screen)?;
        if !kasa_remote::remote::is_view_pane(&pid) || self.chat_view_on(id)
            || self.mirror_kind(&pid) != crate::mirror_render::MirrorKind::Chat {
            return None;
        }
        let manual = self.pane_font_scales.get(id).copied().unwrap_or(1.0).max(0.1);
        let (cw, ch) = (self.cell.w.max(1.0), self.cell.h.max(1.0));
        let usable = self.pane_body_px(ws, pane, id);
        let source = (term.cols.max(1), term.cells.len().max(1));
        let fit = (usable.0 / (source.0 as f32 * cw)).min(usable.1 / (source.1 as f32 * ch)) * 0.999;
        let view = ((usable.0 / (cw * manual)).floor() as u16, (usable.1 / (ch * manual)).floor() as u16);
        if !fit.is_finite() || fit >= manual || view.0 >= source.0 {
            return None;
        }
        let key = [view.0, view.1, source.0, source.1 as u16];
        MIRROR_FIT.with(|cache| {
            let mut cache = cache.borrow_mut();
            if let Some((tab, at, underfills)) = cache.get(id) {
                if *tab == pid && *at == key {
                    return *underfills;
                }
            }
            // 글이 아직 없는 화면으로 판정하면 그 크기 동안 굳는다.
            if term.cells.iter().flatten().all(|cell| matches!(cell.ch, ' ' | '\0')) {
                return false;
            }
            let underfills = crate::mirror_view::underfills(&term.cells,
                (term.cursor_row as usize, term.cursor_col as usize), view.0.max(2) as usize, view.1.max(1) as usize);
            cache.insert(id.to_string(), (pid.clone(), key, underfills));
            underfills
        }).then_some(fit)
    }

    /// Convert logical-pixel position into a (pane_id, col, row) cell
    /// inside the pane the click landed in. Multi-pane aware: walks the
    /// parsed Layout to find the pane whose rect contains the click,
    /// then translates the pixel into that pane's cell-local coords.
    /// Returns None when the workspace has no panes or the click missed
    /// every pane (gutter between split borders, padding, etc).
    fn displayed_grid_size(&self, id: &str, source_cols: u16, source_rows: u16) -> (u16, u16) {
        self.pane_view_shift.get(id).and_then(|shift| shift.projection.as_ref())
            .map(|projection| projection_grid_size(projection)).unwrap_or((source_cols, source_rows))
    }

    pub(crate) fn px_to_pane_cell(&self, px: f32, py: f32) -> Option<(String, u16, u16)> {
        let sb = self.effective_sidebar_w();
        let ws = self.ws.lock().unwrap();
        // 줌 중엔 그 pane 하나가 작업영역을 통째로 채운다(effective_leaf_rects) —
        // 원본 split 트리로 판정하면 클릭이 **숨어 있는** pane 으로 가고, 셀 좌표도
        // 그 pane 의 옛 박스 원점으로 계산돼 화면과 어긋난다. Claude 프롬프트가
        // 아래쪽에 있으니 위 절반만 대충 맞고 아래는 통째로 빗나갔다(사용자:
        // "최대화하고 위치 매핑이 이상해"). 박스가 하나뿐이라 단일 pane 경로와
        // 계산이 같다. 렌더와 같은 조건(트리에 살아 있는 leaf)일 때만 타서,
        // 닫힌 pane 의 유령 줌이 클릭을 삼키지 않는다.
        if let Some(z) = self.zoomed_pane.as_deref() {
            let live = self
                .pty_layout
                .as_ref()
                .is_some_and(|t| t.leaves().iter().any(|l| *l == z));
            if live {
                let pane = ws.panes.get(z)?;
                let t = pane.term()?;
                let (cols, rows) = self.displayed_grid_size(z, t.cols, t.rows);
                if cols == 0 || rows == 0 {
                    return None;
                }
                let fs = self.pane_display_scale(&ws, z);
                // 줌 pane 은 「떠 있는 카드」라 가장자리에서 zoom_inset_cells 만큼
                // 들여 그려진다(render_frame_gpu·effective_leaf_rects 와 같은 함수).
                // 그 원점을 안 빼면 클릭·드래그 선택이 inset 셀수(가로 ~2·세로 1)
                // 만큼 오른쪽 아래 글자를 집는다(사용자: "확대하면 드래그 위치가
                // 정확히 안 맞아").
                let (gc, gr) = self.window_cells();
                let (ix, iy) = self.zoom_inset_cells(gc, gr);
                let box_left = sb + WINDOW_PADDING + ix as f32 * self.cell.w;
                let box_top = TITLE_HEIGHT + iy as f32 * self.cell.h;
                let lc = pixel_cell(px - box_left - f32::from(self.pane_options.padding_x), self.cell.w, fs);
                let lr = pixel_cell(py - box_top - pane.header_px() - f32::from(self.pane_options.padding_y), self.cell.h, fs);
                return Some((z.to_string(), lc.min(cols - 1), lr.min(rows - 1)));
            }
        }
        if let Some(layout) = ws.layout.as_ref() {
            // ghostty식: 헤더 띠 폐기 → 헤더만큼 셀을 밀던 보정 제거.
            let header_h = 0.0_f32;
            // Box hit-test runs in whole-grid cells (header included, no
            // inset) so a click anywhere in the pane box selects it.
            let gcol = ((px - sb - WINDOW_PADDING).max(0.0) / self.cell.w).floor() as i32;
            // Render shifts every split pane down by the header band (origin_y
            // += header_shift, see render_frame_gpu). The box hit-test must
            // subtract the same band, or the lower pane's rows map ~one header
            // above where they're actually drawn — clicks / scroll there miss
            // the pane entirely.
            let grow = ((py - TITLE_HEIGHT - header_h).max(0.0) / self.cell.h).floor() as i32;
            for leaf in layout.leaves() {
                if let Layout::Pane { id, x, y, w, h } = leaf {
                    let (bx, by, bw, bh) = (*x as i32, *y as i32, *w as i32, *h as i32);
                    if gcol >= bx && gcol < bx + bw && grow >= by && grow < by + bh {
                        // Local cell uses the body origin: box edge + header
                        // band + inner inset, matching the render origin.
                        let pid = format!("%{id}");
                        // Per-pane font zoom: glyphs render at cell × fs, so the
                        // pixel→cell divisor must use the same zoomed cell or a
                        // font-bumped pane maps the cursor to the wrong row/col
                        // (selection + mouse-report drift). The box origin stays
                        // on the shared grid — only the in-pane step scales.
                        let fs = self.pane_display_scale(&ws, &pid);
                        let box_left = sb + WINDOW_PADDING + bx as f32 * self.cell.w;
                        let box_top = TITLE_HEIGHT + by as f32 * self.cell.h;
                        // 본문(셀)은 헤더 띠 아래에서 시작 — 헤더 있는 pane은 그만큼
                        // 빼야 마우스가 실제 그려진 행에 맞는다(render origin과 동일).
                        // grow(박스 hit-test)는 헤더 포함 박스라 header_h=0 그대로.
                        let hdr = ws.panes.get(&pid).map(|p| p.header_px()).unwrap_or(0.0);
                        let lc = pixel_cell(px - box_left - f32::from(self.pane_options.padding_x), self.cell.w, fs);
                        let lr = pixel_cell(py - box_top - hdr - f32::from(self.pane_options.padding_y), self.cell.h, fs);
                        let (mc, mr) =
                            ws.panes
                                .get(&pid)
                                .and_then(|p| p.term())
                                .map_or((lc, lr), |t| {
                                    let (cols, rows) = self.displayed_grid_size(&pid, t.cols, t.rows);
                                    (
                                        lc.min(cols.saturating_sub(1)),
                                        lr.min(rows.saturating_sub(1)),
                                    )
                                });
                        return Some((pid, mc, mr));
                    }
                }
            }
            return None;
        }
        // No layout yet — single pane fills the window (inset only).
        let id = ws
            .active_pane
            .clone()
            .or_else(|| ws.panes.keys().next().cloned())?;
        let pane = ws.panes.get(&id)?;
        // PTY 없는 pane(마크다운·이미지)은 셀 격자가 없다 — 그래도 pane 은 맞혀야
        // 체크박스·링크·선택이 그 pane 으로 간다. 셀 좌표는 쓰는 곳이 없어 0 이다.
        // 마크다운만 있는 창(오토메모리 링크)에서 클릭이 통째로 사라지던 원인
        // (2026-09-08 지적 「체크표시 하려고 눌러도 안 돼」).
        let Some(t) = pane.term() else {
            return Some((id, 0, 0));
        };
        let (cols, rows) = self.displayed_grid_size(&id, t.cols, t.rows);
        if cols == 0 || rows == 0 {
            return None;
        }
        let fs = self.pane_display_scale(&ws, &id);
        // 단일 pane(layout 없음)도 이미지/마크다운/2탭이면 헤더 띠가 있다 —
        // 본문 셀은 그 아래에서 시작하므로 multi-pane 경로와 동일하게 보정.
        let hdr = pane.header_px();
        let lc = pixel_cell(px - sb - WINDOW_PADDING - f32::from(self.pane_options.padding_x), self.cell.w, fs);
        let lr = pixel_cell(py - TITLE_HEIGHT - hdr - f32::from(self.pane_options.padding_y), self.cell.h, fs);
        Some((id, lc.min(cols - 1), lr.min(rows - 1)))
    }
    /// Convenience wrapper that returns only the active pane's local
    /// cell coords. Most callers (wheel, selection drag) only care
    /// about the active pane.
    pub(crate) fn px_to_cell_active(&self, px: f32, py: f32) -> Option<(u16, u16)> {
        let (pane_id, col, row) = self.px_to_pane_cell(px, py)?;
        let ws = self.ws.lock().unwrap();
        let active_match = ws.active_pane.as_deref() == Some(pane_id.as_str());
        active_match.then_some((col, row))
    }
    /// Target pane for outgoing key/text. When the workspace has an
    /// active pane, we name it explicitly so tmux doesn't fall back to
    /// "last-active" semantics that disagree with our UI.
    pub(crate) fn target_pane(&self) -> Option<String> {
        self.ws.lock().unwrap().active_pane.clone()
    }
    /// Surface id that should receive keyboard input — the active pane's
    /// *active tab*'s pid, not the outer pane id. `target_pane()` returns
    /// the layout key (== first tab's pid), so once the user switches tabs
    /// the daemon keeps routing keystrokes to the first tab. The daemon's
    /// PTY map is keyed by tab pid, so input must name the active tab
    /// explicitly. Falls back to the outer id for single-tab / tmux panes
    /// whose tabs carry no explicit pid (same fallback as `active_pty`).
    pub(crate) fn target_surface(&self) -> Option<String> {
        let ws = self.ws.lock().ok()?;
        let outer = ws.active_pane.clone()?;
        let pid = ws
            .panes
            .get(&outer)
            .and_then(|p| p.tabs.get(p.active_tab).and_then(|t| t.pid.clone()))
            .unwrap_or(outer);
        Some(pid)
    }
    /// The PtySession that currently has keyboard focus, if any. Used
    /// by every routing-by-active-pane code path in PTY mode.
    /// PtySession of a pane's currently-active tab. Use this instead of
    /// `self.pty.get(outer_id)` — after a cross-pane tab drag the layout
    /// id and the active tab's pid diverge, and the direct lookup misses.
    /// Drives wheel scroll / mouse-reporting / pane-targeted send_bytes.
    pub(crate) fn pty_for_pane(&self, outer_id: &str) -> Option<&Arc<kasa_pty::PtySession>> {
        let ws = self.ws.lock().ok()?;
        let pid = ws
            .panes
            .get(outer_id)
            .and_then(|p| p.tabs.get(p.active_tab).and_then(|t| t.pid.clone()))
            .unwrap_or_else(|| outer_id.to_string());
        drop(ws);
        self.pty.get(&pid)
    }
    pub(crate) fn active_pty(&self) -> Option<&Arc<kasa_pty::PtySession>> {
        // The active *tab*'s pid drives input/scroll/title — falling back
        // to the outer pane id (== first-tab pid) for single-tab panes
        // whose tabs haven't been initialised with an explicit pid yet
        // (e.g. tmux-mode panes, where the outer key is what `pty` keys on).
        let ws = self.ws.lock().unwrap();
        let outer = ws.active_pane.clone()?;
        let pid = ws
            .panes
            .get(&outer)
            .and_then(|p| p.tabs.get(p.active_tab).and_then(|t| t.pid.clone()))
            .unwrap_or(outer);
        drop(ws);
        self.pty.get(&pid)
    }
    /// Window size in cell coordinates. Source of truth for resize
    /// distribution + new-pane sizing. The grid lives inside
    /// `WINDOW_PADDING` on every side, so subtract 2× padding from the
    /// logical viewport before dividing — otherwise we tell the PTY it
    /// has N rows but only N-1 fit before clipping, and the last row
    /// (where most TUIs paint their statusline) gets cut in half.
    /// Falls back to (80, 24) when the window isn't ready yet.
    pub(crate) fn window_cells(&self) -> (u16, u16) {
        let Some(window) = self.window.as_ref() else {
            return (80, 24);
        };
        let size = window.inner_size();
        let minimized = window.is_minimized() == Some(true);
        if let Some(kept) = kept_cells((size.width, size.height), minimized, self.window_cells_seen.get()) {
            return kept;
        }
        let scale = self.effective_scale();
        let raw_lw = size.width as f32 / scale;
        let raw_lh = size.height as f32 / scale;
        let lw = (raw_lw
            - self.effective_sidebar_w()
            - self.effective_right_chrome_w()
            - 2.0 * WINDOW_PADDING)
            .max(0.0);
        // Top: TITLE_HEIGHT (chrome strip). Bottom: WINDOW_PADDING. The
        // asymmetry is intentional — the strip replaces the top padding.
        // The status bar along the window bottom is reserved from the grid too.
        let lh = (raw_lh - TITLE_HEIGHT - WINDOW_PADDING - self.bottom_reserve_h()).max(0.0);
        // 하한이 40 이던 시절엔 이 줄이 거짓말을 했다 — 쓸 폭이 160px 뿐인 창에서도
        // 40칸(340px)이라고 PTY 에 알려, 터미널이 우측 칼럼 밑으로 180px 파고들어
        // 그려졌다. 폭을 지키는 일은 `chrome_widths` 의 예산이 맡고, 여기는 0 칸을
        // 알리지 않을 만큼의 바닥만 맡는다.
        let cols = (lw / self.cell.w).floor().max(GRID_MIN_COLS) as u16;
        let rows = (lh / self.cell.h).floor().max(10.0) as u16;
        if std::env::var_os("KASATERM_LOG_LAYOUT").is_some() {
            eprintln!(
                "[layout] win=({raw_lw:.0}x{raw_lh:.0}) usable=({lw:.0}x{lh:.0}) cell=({:.1}x{:.1}) cells=({cols}x{rows})",
                self.cell.w, self.cell.h
            );
        }
        self.window_cells_seen.set((cols, rows));
        (cols, rows)
    }
    /// Push the current PtyLayout into `ws.layout` so the renderer
    /// (which only knows the tmux Layout shape) picks up the splits.
    /// A single-leaf tree leaves `ws.layout` empty — the render path's
    /// single-pane fallback handles that case.
    pub(crate) fn publish_pty_layout(&self) {
        let (cols, rows) = self.window_cells();
        let mut ws = self.ws.lock().unwrap();
        publish_workspace_layout(
            &mut ws, self.pty_layout.as_ref(),
            self.windows.iter().enumerate().filter_map(|(i, layout)| {
                (if i == self.active_window { self.pty_layout.as_ref() } else { layout.as_ref() })
                    .map(|layout| (i, layout))
            }), self.undocked_panes(), (cols, rows),
        );
        let (gw, gh) = (cols as f32 * self.cell.w, rows as f32 * self.cell.h);
        ws.grid_aspect = (gw > 0.0 && gh > 0.0).then(|| gw / gh);
        // Keep the socket snapshot in lockstep with the renderer view —
        // every code path that adds/removes panes or moves focus goes
        // through publish_pty_layout, so this is the one spot we have
        // to wire the cmux mirror.
        // 다른 기기가 이 방 목록을 5초 폴링 대신 즉시 받게 한다.
        kasa_wire::changes::bump();
    }
    /// Resize every backend session so its grid matches the new window
    /// size. In tmux mode the daemon redistributes for us. In PTY mode
    /// we walk the BSP tree and SIGWINCH each leaf to its own rect.
    pub(crate) fn resize_backend(&self, cols: u16, rows: u16) {
        if let Some(tmux) = self.tmux.as_ref() {
            let _ = tmux.resize_client(cols, rows);
            return;
        }
        // The window is the single source of truth for size. Derive every
        // leaf's usable grid from the window cell box here, then push those
        // sizes to whoever owns the PTY — the daemon over RPC, or local
        // sessions. Panes themselves only carry BSP ratios, never absolute
        // rows/cols, so this one computation feeds both backends.
        let Some(_tree) = self.pty_layout.as_ref() else {
            return;
        };
        // image/md pane만 헤더 띠를 가지므로(pane_header_px) 그 pane의 usable
        // 높이에서만 헤더를 차감한다 — 루프 안에서 id별로 조회. 일반 터미널은 0.
        // Per-pane font scale shrinks/grows that pane's usable cells: bigger
        // glyphs ⇒ fewer cols/rows in the same box. 1.0 panes keep the exact
        // integer-cell math; scaled panes divide the base cell span by the
        // factor (the box stays on the base grid, matching the per-slot render
        // which sizes glyphs by the same factor). Keyed by pty/leaf id.
        let scale_of = self.pane_font_scales.clone();
        let cw = self.cell.w.max(1.0);
        let ch = self.cell.h.max(1.0);
        let mut leaf_cells: HashMap<String, (u16, u16)> = HashMap::new();
        for (id, _x, _y, w, h) in self.effective_leaf_rects(cols, rows) {
            let fs = scale_of.get(&id).copied().unwrap_or(1.0).max(0.1);
            // Work in logical px on the BASE grid — exactly the span the
            // renderer fills (origin + w·cell), then subtract the real px
            // insets/header and divide by the ZOOMED cell. The old path
            // rounded the inset to whole base cells and divided by fs, so a
            // shrunk pane (small fs) amplified that ceil error ∝ 1/fs and
            // told the PTY a grid that no longer matched the drawn area —
            // that's the "비율 안 맞음" past a certain zoom-out.
            let box_w_px = w as f32 * cw;
            let box_h_px = h as f32 * ch;
            let scaled_cw = cw * fs;
            let scaled_ch = ch * fs;
            let header_px = self.pane_header_px(&id);
            let usable_w = (box_w_px - 2.0 * f32::from(self.pane_options.padding_x)).max(scaled_cw);
            let usable_h = (box_h_px - header_px - 2.0 * f32::from(self.pane_options.padding_y)).max(scaled_ch);
            let pcols = (usable_w / scaled_cw).floor().max(1.0) as u16;
            let prows = (usable_h / scaled_ch).floor().max(1.0) as u16;
            leaf_cells.insert(id, (pcols, prows));
        }
        // Each leaf id IS its primary pane's pid, so resize that PTY directly
        // from leaf_cells — no dependency on ws.panes being populated. A
        // freshly split pane has no PaneState until its first output, so the
        // old ws.panes walk left it at 80×24 spawn size (화면 겹침/하단 잘림).
        // Mirrors record local bounds; the source grid follows them only while a
        // person's touch holds it (`mirror_follow`).
        for (id, (pc, pr)) in &leaf_cells {
            if kasa_remote::remote::is_view_pane(id) {
                kasa_remote::remote::set_viewport(id, *pc, *pr);
                self.fit_zoomed_mirror(id, id, *pc, *pr);
                continue;
            }
            if let Some(sess) = self.pty.get(id) {
                let _ = sess.resize(*pc, *pr);
            }
        }
        // In-pane secondary tabs (pid != outer) still resolve via ws.panes —
        // they share the outer leaf's rect but have their own PtySession.
        let snapshot: Vec<(String, Vec<String>)> = {
            let ws = self.ws.lock().unwrap();
            ws.panes
                .iter()
                .map(|(outer, p)| {
                    let pids: Vec<String> = p
                        .tabs
                        .iter()
                        .filter_map(|t| t.pid.clone())
                        .filter(|pid| pid != outer)
                        .collect();
                    (outer.clone(), pids)
                })
                .collect()
        };
        for (outer, pids) in snapshot {
            let Some(&(pc, pr)) = leaf_cells.get(&outer) else {
                continue;
            };
            for pid in pids {
                if kasa_remote::remote::is_view_pane(&pid) {
                    kasa_remote::remote::set_viewport(&pid, pc, pr);
                    // 확대 판정은 바깥 leaf 로 한다 — 탭은 그 자리를 함께 쓴다.
                    self.fit_zoomed_mirror(&outer, &pid, pc, pr);
                    continue;
                }
                if let Some(sess) = self.pty.get(&pid) {
                    let _ = sess.resize(pc, pr);
                }
            }
        }
        // Re-publish the layout because rect proportions may have
        // shifted (rounding) and the renderer caches the previous tree.
        self.publish_pty_layout();
    }
    /// 옛 호스트: 확대된 거울만 원본 격자를 함께 키운다(풀면 되돌린다).
    ///
    /// 옛 호스트에서 거울은 원본 크기를 안 건드리는 것이 기본이다 — 창을 줄일 때마다
    /// 호스트가 따라 줄면 거기 앉은 사람 화면이 망가진다. 다만 확대는 뜻이
    /// 다르다: claude 가 접어 둔 줄(`+N lines`)은 호스트가 그 rows 로 그리지
    /// 않아 **스크롤백에도 없으므로**, 재투영으로는 영영 못 본다. 원본이 커져야
    /// 비로소 그려진다. 그래서 확대한 동안만 키우고, 풀면 원래 격자로 돌린다.
    ///
    /// 「마지막으로 만진 쪽이 이긴다」를 아는 호스트면 이 규칙을 안 쓴다 — 확대는 그 칸을
    /// 만진 것이라(`toggle_pane_zoom`) 원본이 이미 이 칸 크기를 따르고, 풀어도 놓지 않는다.
    fn fit_zoomed_mirror(&self, zoom_key: &str, pid: &str, cols: u16, rows: u16) {
        if kasa_remote::remote::follows_latest(pid) {
            return;
        }
        if self.zoomed_pane.as_deref() != Some(zoom_key) {
            kasa_remote::remote::restore_source(pid);
            return;
        }
        // 지금 격자는 로컬 파서에서 읽는다 — 거울의 파서는 호스트 격자를 그대로 쓴다.
        let Some(sess) = self.pty.get(pid) else { return };
        kasa_remote::remote::expand_source(pid, cols, rows, sess.size());
    }

    /// If the cursor (logical px) rests on a split seam, return the BSP
    /// tree path of that split plus its axis. A few px of tolerance makes
    /// the thin seam easy to grab. None when not over any divider.
    pub(crate) fn divider_at_px(&self, x: f32, y: f32) -> Option<(Vec<u8>, kasa_pty::SplitDir)> {
        let tree = self.pty_layout.as_ref()?;
        // 줌 중엔 경계선을 아예 안 그린다(render 의 pane_seams 가 빈 벡터). 그런데도
        // 여기서 잡으면 아무것도 없는 자리에서 커서가 리사이즈로 바뀌고, 드래그가
        // 보이지 않는 분할비를 움직인다 — 보이지 않는 것은 클릭도 먹지 않아야 한다.
        if self.live_zoom().is_some() {
            return None;
        }
        if tree.leaves().len() <= 1 {
            return None;
        }
        let (cols, rows) = self.window_cells();
        let pad = WINDOW_PADDING + self.effective_sidebar_w();
        let tol = 6.0_f32;
        for d in tree.dividers(cols, rows) {
            match d.dir {
                kasa_pty::SplitDir::Horizontal => {
                    let seam_x = pad + d.edge as f32 * self.cell.w;
                    let y0 = TITLE_HEIGHT + d.span_start as f32 * self.cell.h;
                    let y1 = y0 + d.span_len as f32 * self.cell.h;
                    if (x - seam_x).abs() <= tol && y >= y0 && y <= y1 {
                        return Some((d.path, d.dir));
                    }
                }
                kasa_pty::SplitDir::Vertical => {
                    let seam_y = TITLE_HEIGHT + d.edge as f32 * self.cell.h;
                    let x0 = pad + d.span_start as f32 * self.cell.w;
                    let x1 = x0 + d.span_len as f32 * self.cell.w;
                    if (y - seam_y).abs() <= tol && x >= x0 && x <= x1 {
                        return Some((d.path, d.dir));
                    }
                }
            }
        }
        None
    }
    /// Split the focused pane in PTY mode. Spawns a new shell into a
    /// fresh PTY, inserts it into the BSP tree on the right (Horizontal)
    /// or bottom (Vertical) of the focused leaf, then resizes every
    /// session so each one matches its new rect. Becomes a no-op in
    /// tmux mode — splits there go through the cmux socket / tmux
    /// `split-window` instead.
    /// Splits the active pane and returns the new pane's id. The socket
    /// backend forwards this id back to the teammate launcher; an empty
    /// string means no pane was created (tmux backend / no active pane).
    /// 현재 방에 캐릭터 지정 학생 추가(StudentNav '+ 학생'). pending_character 를 세팅하고
    /// split — assign_character_env 가 그 캐릭터로 마커·persona env 를 입힌다(쿠모/키리
    /// 포함). 자동 빈슬롯 순환 대신 사용자가 고른 캐릭터.
    /// 새 pane 의 surface id 를 돌려준다(빈 문자열 = 실패) — 디스패처가 스폰 직후
    /// 그 학생에게 브리프를 주입할 주소로 쓴다.
    pub(crate) fn spawn_student(&mut self, character: &str) -> String {
        let active = self.ws.lock().unwrap().active_pane.clone();
        if active.as_deref().is_some_and(|pane| {
            self.ensure_user_mutation_target(
                pane,
                crate::internal_room::InternalMutation::Split,
            )
            .is_err()
        }) {
            return String::new();
        }
        self.pending_character = Some(character.to_string());
        // 축을 고정하지 않는다(예전엔 `Horizontal` 이었다) — 디스패처가 학생을 여럿
        // 띄우면 매번 좌우로 갈라 얇은 세로 기둥이 된다. `None` 은 쪼갤 pane 의
        // 종횡비를 보고 긴 축을 고르므로, 이어 띄워도 칸이 정사각에 가깝게 수렴한다.
        let id = match self.split_pane_auto(None) {
            Ok(id) => id,
            Err(e) => {
                eprintln!("[spawn_student] split failed: {e:#}");
                self.pending_character = None;
                return String::new();
            }
        };
        self.handoff_ime_to_active_surface();
        let (cols, rows) = self.window_cells();
        self.resize_backend(cols, rows);
        self.publish_pty_layout();
        if let Some(w) = self.window.as_ref() {
            w.request_redraw();
        }
        id
    }

    /// 다른 기계의 `to <이 기계>` 가 비출 **맨 셸 pane** — 캐릭터 지정 없이 활성 pane 을
    /// 쪼개고 그 폴더에서 셸을 띄운다. 이 창의 사람에겐 「저 기계에서 누가 터미널을
    /// 열었다」로 보이고, 그 pane 의 입력·출력은 부른 기계의 pane 이 그대로 비춘다.
    pub(crate) fn spawn_shell_pane(&mut self, cwd: Option<&str>) -> String {
        let active = self.ws.lock().unwrap().active_pane.clone();
        if active.as_deref().is_some_and(|pane| {
            self.ensure_user_mutation_target(
                pane,
                crate::internal_room::InternalMutation::Split,
            )
            .is_err()
        }) {
            return String::new();
        }
        self.pending_character = None;
        // /spawn-shell은 이 기계에 만드는 요청이다. 활성 pane이 다른 기계의
        // 거울이어도 다시 넘기지 않도록 로컬 cwd를 명시한다.
        self.pending_spawn_cwd = Some(
            cwd.map(str::to_string)
                .or_else(|| kasa_socket::home_dir().map(|p| p.to_string_lossy().into_owned()))
                .unwrap_or_else(|| "/".to_string()),
        );
        let out = self.split_pane_auto(None);
        self.pending_spawn_cwd = None;
        let id = match out {
            Ok(id) => id,
            Err(e) => {
                eprintln!("[spawn_shell] split failed: {e:#}");
                return String::new();
            }
        };
        self.handoff_ime_to_active_surface();
        let (cols, rows) = self.window_cells();
        self.resize_backend(cols, rows);
        self.publish_pty_layout();
        if let Some(w) = self.window.as_ref() {
            w.request_redraw();
        }
        id
    }

    /// `/spawn-shell` 의 자리 지정판 — 새 방·pane 옆·탭. 다른 기계의 보기 창이 이쪽과 같은
    /// 자리에 세우려고 부른다(2026-09-17). 보이지 않는 방이어도 트리에 꽂힌다(`split_fleet`).
    pub(crate) fn spawn_shell_pane_at(
        &mut self,
        at: &kasa_socket::backend::SpawnShellAt,
    ) -> kasa_socket::backend::SpawnShellReply {
        use kasa_socket::backend::{SpawnShellReply, SpawnWindow};
        let failed = |why: String| SpawnShellReply { error: Some(why), ..Default::default() };
        let cwd = at
            .cwd
            .clone()
            .or_else(|| kasa_socket::home_dir().map(|p| p.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "/".to_string());
        // 새 방 — 이쪽 「+」 와 같다. 그 방의 첫 pane 이 곧 자리다.
        if matches!(at.window, Some(SpawnWindow::New)) {
            self.pending_character = None;
            // 폴더를 지정하면 새 방 첫 칸도 거기서 — 다른 기기가 `window-new --on 기계 --cwd` 로 연 방.
            self.pending_spawn_cwd = at.cwd.clone();
            self.new_window();
            self.pending_spawn_cwd = None;
            let Some(surface) = self.ws.lock().unwrap().active_pane.clone() else {
                return failed("새 방의 첫 pane 을 못 얻었어요".into());
            };
            return SpawnShellReply { surface, window: Some(self.active_window), room_number: None, error: None };
        }
        // 탭 — 그 자리의 탭으로. 활성 탭은 안 뺏는다(저쪽 사람이 보던 화면).
        if let Some(outer) = at.tab_of.as_deref() {
            let outer = self.ws.lock().unwrap().outer_for_pty(outer).unwrap_or_else(|| outer.to_string());
            self.pending_character = None;
            self.pending_spawn_cwd = Some(cwd);
            let out = self.spawn_new_tab(&outer, false);
            self.pending_spawn_cwd = None;
            return match out {
                Ok(surface) => SpawnShellReply { window: self.window_of_pane(&surface), surface, room_number: None, error: None },
                Err(e) => {
                    eprintln!("[spawn_shell] tab failed: {e:#}");
                    failed(format!("{e:#}"))
                }
            };
        }
        // 지목한 pane 옆, 또는 번호로 지목한 방의 첫 pane 옆.
        let host = at.beside.clone().or_else(|| match at.window {
            Some(SpawnWindow::Index(n)) => self.window_leaves(n).into_iter().next(),
            _ => None,
        });
        if let Some(host) = host {
            let outer = self.ws.lock().unwrap().outer_for_pty(&host).unwrap_or_else(|| host.clone());
            if self.window_of_pane(&outer).is_none() {
                return failed(format!("옆에 세울 칸 {host} 이 이 기기 방에 없어요 — 이미 닫혔거나 재시작으로 번호가 바뀌었어요"));
            }
            self.pending_character = None;
            self.pending_spawn_cwd = Some(cwd);
            // 거울이 축을 실어 보냈으면 그대로 — 여기 칸 비율로 다시 고르면 화면 크기가 다른
            // 두 기기에서 방향이 갈린다.
            let out = match at.dir.filter(|_| at.beside.is_some()) {
                Some(axis) => self.split_beside(&host, split_dir(axis), at.before).map(|id| vec![id]),
                None => self.split_fleet(1, Some(&host), 0.5),
            };
            self.pending_spawn_cwd = None;
            return match out.map(|made| made.into_iter().next()) {
                Ok(Some(surface)) => {
                    let window = self.window_of_pane(&surface);
                    self.publish_pty_layout();
                    SpawnShellReply { surface, window, room_number: None, error: None }
                }
                Ok(None) => failed("쪼갤 자리가 없어요".into()),
                Err(e) => {
                    eprintln!("[spawn_shell] split beside failed: {e:#}");
                    failed(format!("{e:#}"))
                }
            };
        }
        let surface = self.spawn_shell_pane(at.cwd.as_deref());
        SpawnShellReply { window: self.window_of_pane(&surface), surface, room_number: None, error: None }
    }
    /// pane 여러 개를 **한 번에** 배치한다 — 방 전체가 크기가 같은 벤토 격자로 다시 짜이고
    /// 학생들은 부른 pane 옆에 붙는다(`rebento_window`). 다른 기기 방의 보기 창만 옛 모양
    /// (부른 pane 크게 + 학생 균등)을 쓴다.
    ///
    /// 옛 경로는 CLI 가 split 을 N 번 부르면서 **직전에 만든 pane 을 다음 대상으로**
    /// 삼았다. ⌘D 를 연달아 누른 것과 같은 모양이라 몫이 1/2 → 1/4 → 1/8 로
    /// 반감하고, 넷을 부르면 마지막 학생이 화면의 1/16 이다(사용자 2026-08-13:
    /// "너네가 부르면 내가 드래그로 정렬하고"). 방향을 명시하면 더 나빴다 — 모든
    /// 회차가 같은 축이라 얇은 기둥이 된다.
    ///
    /// 그래서 pane 은 기존 경로로 낳고(cwd·방·학생 배정·이름이 다 거기 붙어 있다)
    /// **트리만 마지막에 한 번** 갈아 끼운다. 중간의 반감하는 모양은 화면에 안
    /// 나간다 — 이 함수가 끝날 때까지 프레임을 그리지 않기 때문이다.
    ///
    /// 창에 이미 다른 pane 이 있으면 그 자리는 건드리지 않는다(`replace_leaf`).
    ///
    /// 반환값은 **실제로 앉힌** pane id 들이다. 벤토 방은 물리 하한(20칸·6줄)을 넘는 인원을
    /// 부른 pane 의 탭으로 앉혀 전원을 돌려준다. 보기 창은 `fleet_capacity` 로 잘라 요청보다
    /// 적을 수 있고, 부른 쪽이 그 차이를 사람에게 알려야 한다 — 조용히 적게 만들면
    /// 「5명 불렀는데 3명」이 또 사고가 된다.
    pub(crate) fn split_fleet(
        &mut self,
        count: usize,
        from: Option<&str>,
        host_ratio: f32,
    ) -> Result<Vec<String>> {
        if self.tmux.is_some() {
            anyhow::bail!("tmux 백엔드에선 로컬 배치를 쓰지 않는다");
        }
        if count == 0 {
            return Ok(Vec::new());
        }
        let active = self.ws.lock().unwrap().active_pane.clone();
        let Some(host) = from.map(str::to_string).or(active) else {
            anyhow::bail!("배치할 기준 pane 이 없다");
        };
        // 탭을 지목받았으면 그 탭이 든 pane — 탭은 BSP leaf 가 아니라 트리에서 못 찾는다.
        let host = self.ws.lock().unwrap().outer_for_pty(&host).unwrap_or(host);
        let host = if self.spawns_own_pane() { self.own_spawn_host(&host) } else { host };
        self.ensure_user_mutation_target(
            &host,
            crate::internal_room::InternalMutation::Split,
        )?;
        let Some(owner) = self.window_of_pane(&host) else {
            anyhow::bail!("배치할 pane {host} 이 어느 window 트리에도 없다");
        };

        // 축은 **호스트 칸의 종횡비**로 고른다 — 창 전체가 아니라. 이미 쪼개진
        // 창에서 호스트가 세로로 긴 칸이면 좌우로 가르는 게 맞다.
        let (win_cols, win_rows) = self.window_cells();
        let host_rect = self
            .effective_leaf_rects(win_cols, win_rows)
            .into_iter()
            .find(|(id, ..)| *id == host)
            .map(|(_, _, _, w, h)| (w, h))
            .unwrap_or((win_cols, win_rows));
        let dir = pick_split_axis(
            host_rect.0 as f32 * self.cell.w.max(1.0),
            host_rect.1 as f32 * self.cell.h.max(1.0),
            host_rect.0,
            host_rect.1,
        );
        // 쓸 만한 하한(80칸·16줄)을 지키며 앉을 수 있는 인원만큼 자른다 — 다만 0 이어도
        // 막지 않는다. 좁은 칸도 사람이 쪼개면 쪼개진다(2026-09-18 지시 「거절 없이 그냥
        // 되게」 — 전엔 「한 명도 못 앉힌다」로 거절해 다른 기기의 좁은 방에서 쪼개기가 영영
        // 안 됐다). 물리 하한(20칸·6줄)은 `split_extent` 가 지킨다.
        let room = kasa_pty::fleet_capacity(
            dir,
            host_ratio,
            host_rect.0,
            host_rect.1,
            MIN_PANE_COLS,
            MIN_PANE_ROWS,
        );
        if room == 0 {
            eprintln!(
                "[split] {host} 칸이 {}x{} 라 쓸 만한 하한 밑이지만 그대로 쪼갠다",
                host_rect.0, host_rect.1
            );
        }
        // 벤토 방은 물리 하한을 지키며 칸으로 앉힐 수만큼만 칸으로, 나머지는 호스트의 탭으로 —
        // 혼자인 칸의 첫 분할은 늘 칸이다(`bento_full`).
        let owned = self.bento_owns(owner);
        let want = if owned {
            let n = self.window_leaves(owner).len();
            (1..=count)
                .take_while(|&k| n + k <= 2 || self.bento_room_for(owner, k))
                .count()
        } else {
            count.min(room.max(1))
        };

        let mut made: Vec<String> = Vec::new();
        // 한 칸이면 모양이 「호스트 옆에 dir 로」라 원본에도 그대로 실린다(거울일 때).
        let placement = (want == 1).then_some((dir, false));
        for _ in 0..want {
            match self.spawn_split_session(&host, placement) {
                Ok(id) => made.push(id),
                Err(e) => {
                    // 반쯤 만든 셸을 남기지 않는다 — 트리에 안 꽂힌 pane 은 화면에
                    // 없는데 셸은 계속 돈다.
                    for id in &made {
                        self.close_owned_remote_surface(id);
                        kasa_remote::remote::kill_remote(id);
                        self.pty.remove(id);
                    }
                    return Err(e);
                }
            }
        }

        let tree = kasa_pty::fleet(&host, &made, dir, host_ratio);
        let layout = if owner == self.active_window {
            self.pty_layout.as_mut()
        } else {
            self.windows.get_mut(owner).and_then(|s| s.as_mut())
        };
        if !layout.is_some_and(|l| l.replace_leaf(&host, tree)) {
            for id in &made {
                self.close_owned_remote_surface(id);
                kasa_remote::remote::kill_remote(id);
                self.pty.remove(id);
            }
            anyhow::bail!("pane {host} 자리를 못 찾았다 — 종료·재시작으로 사라졌는지 확인해라");
        }
        if owned {
            self.rebento_window(owner, &made, Some(&host));
            for _ in want..count {
                match self.spawn_new_tab(&host, false) {
                    Ok(id) => made.push(id),
                    Err(e) => {
                        eprintln!("[split] {host} 탭으로 앉히다 실패: {e:#}");
                        break;
                    }
                }
            }
        }
        if owner != self.active_window {
            // 안 보이는 방이라 포커스도 메인 그리드도 안 건드린다. 그 방 PTY 치수는
            // 그 창을 앞으로 가져올 때 다시 맞춰진다.
            self.publish_pty_layout();
            return Ok(made);
        }
        // 다른 방 배치는 지금 보고 있는 칸의 줌을 풀면 안 된다.
        self.zoomed_pane = None;
        self.resize_backend(win_cols, win_rows);
        self.publish_pty_layout();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
        Ok(made)
    }

    /// 원본에 옆자리를 청할 칸. 이 거울의 원본 칸이 이미 닫혔으면(재시작으로 번호가 바뀐 것도)
    /// 같은 보기 창에서 원본에 살아 있는 이웃을 댄다 — 죽은 번호를 보내면 원본이 「어느 방에도
    /// 없다」로 거절했다(2026-09-25 맥미니 로그 %9·%0·%1). 채널이 없으면 확인 없이 그대로.
    fn live_remote_anchor(&self, source: &str, base: &str, remote_id: &str) -> Result<String> {
        if kasa_remote::layout_watch::source_has(base, remote_id) != Some(false) {
            return Ok(remote_id.to_string());
        }
        let window = self.window_of_pane(source);
        let neighbour = window.into_iter().flat_map(|w| self.window_leaves(w)).find_map(|leaf| {
            let info = kasa_remote::remote::remote_info(&self.leaf_pty_id(&leaf))?;
            (kasa_device::machines::same_machine_bases(&info.base, base)
                && kasa_remote::layout_watch::source_has(base, &info.remote_id) == Some(true))
                .then_some(info.remote_id)
        });
        neighbour.ok_or_else(|| anyhow::anyhow!("원본에서 이 방의 칸이 이미 닫혔어요 — 기기 목록에서 방을 다시 열어 주세요"))
    }

    /// `host` 옆에 정한 축·쪽으로 셸 하나. 포커스는 옮기지 않는다 — 쪼갠 사람은 저쪽에 있다.
    fn split_beside(&mut self, host: &str, dir: kasa_pty::SplitDir, before: bool) -> Result<String> {
        let host = self.ws.lock().unwrap().outer_for_pty(host).unwrap_or_else(|| host.to_string());
        let host = if self.spawns_own_pane() { self.own_spawn_host(&host) } else { host };
        let Some(owner) = self.window_of_pane(&host) else {
            anyhow::bail!("배치할 pane {host} 이 어느 window 트리에도 없다");
        };
        let id = self.spawn_split_session(&host, None)?;
        let layout = if owner == self.active_window {
            self.pty_layout.as_mut()
        } else {
            self.windows.get_mut(owner).and_then(|s| s.as_mut())
        };
        if !layout.is_some_and(|l| l.insert_beside(&host, dir, before, id.clone())) {
            self.close_owned_remote_surface(&id);
            kasa_remote::remote::kill_remote(&id);
            self.pty.remove(&id);
            anyhow::bail!("pane {host} 자리를 못 찾았다");
        }
        if owner == self.active_window {
            self.zoomed_pane = None;
            let (cols, rows) = self.window_cells();
            self.resize_backend(cols, rows);
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
        Ok(id)
    }

    /// split 이 얹을 새 셸을 띄우고 `self.pty` 에 등록한다 — **레이아웃은 안 건드린다**.
    /// 트리에 꽂는 일과 갈라 둔 건 비활성 방의 트리가 `pty_layout` 밖에 있기 때문이다.
    /// 트리에 못 꽂았으면 호출부가 `self.pty` 에서 지운다 — 번호는 거기 등록된 것으로만
    /// 판정하므로(`alloc_pane_id`) 그것으로 자동 회수된다.
    ///
    /// `placement` 은 이 칸이 트리에 앉을 `(축, 앞쪽인가)` — 보기 창이면 원본에도 같은 자리로
    /// 세운다. 모르면 None(원본이 그 칸 비율로 고른다).
    pub(crate) fn spawn_split_session(
        &mut self,
        active: &str,
        placement: Option<(kasa_pty::SplitDir, bool)>,
    ) -> Result<String> {
        self.ensure_user_mutation_target(
            active,
            crate::internal_room::InternalMutation::Split,
        )?;
        let new_id = self.alloc_pane_id();
        if let Some(session) = self.spawn_inherited_remote_session(active, &new_id, false, placement)? {
            self.pump_pty_screens(
                session.screens.clone(),
                new_id.clone(),
                Arc::downgrade(&session),
            );
            self.insert_pty(new_id.clone(), session);
            return Ok(new_id);
        }

        // Spawn the new session at a placeholder size — the resize
        // pass right after `split_leaf` puts every leaf at its real
        // rect, so the initial cols/rows here only matters for the
        // first bytes the shell prints before SIGWINCH lands.
        let (win_cols, win_rows) = self.window_cells();
        let cwd = self.spawn_cwd_from(Some(active));
        // split = room 만 상속, 학생은 전역 빈 자리 순서로 배정. 07-13 의 "소스 학생 상속"
        // 설계는 모든 pane 이 루트 학생 하나로 수렴하는 부작용(사용자 07-17: pane 열면 다
        // 키리)으로 폐기 — 상속이 막으려던 "둔갑"(랜덤으로 떴다 뒤늦게 교정)은 배정이
        // spawn 시점 즉시(assign_character_env)가 된 지금은 재발하지 않는다. resume 은
        // shim 의 /character 교정이 세션 정본 캐릭터로 되돌리고, 사용자가 '+ 학생'·학생
        // 명령으로 명시 지정한 pending 은 그대로 존중(중복 허용, 색 변주로 구분).
        let room = self.ws.lock().unwrap().pane_room.get(active).cloned();
        let mut env = crate::proxy_env(&new_id);
        if let Some(ref r) = room {
            env.push(("KASATERM_ROOM".to_string(), r.clone()));
            self.ws
                .lock()
                .unwrap()
                .pane_room
                .insert(new_id.clone(), r.clone());
        }
        env.extend(self.assign_character_env(&new_id, cwd.as_deref(), room.as_deref()));
        let session = crate::pty_holder::start_local(kasa_pty::PtyOptions {
            shell: self.pending_shell.take().or_else(resolve_default_shell),
            cwd,
            cols: win_cols,
            rows: win_rows,
            env,
            pane_id: new_id.clone(),
            initial_scrollback: Vec::new(),
        })?;
        self.pump_pty_screens(
            session.screens.clone(),
            new_id.clone(),
            std::sync::Arc::downgrade(&session),
        );
        self.insert_pty(new_id.clone(), session);
        Ok(new_id)
    }

    fn spawn_inherited_remote_session(
        &mut self,
        source: &str,
        new_id: &str,
        as_tab: bool,
        placement: Option<(kasa_pty::SplitDir, bool)>,
    ) -> Result<Option<Arc<kasa_pty::PtySession>>> {
        // 기계를 지정해 들어온 스폰 요청은 현지에서 처리해야 왕복 소환이 없다.
        if self.pending_spawn_cwd.is_some() || self.pending_character.is_some() {
            return Ok(None);
        }
        let source_pid = self.ws.lock().unwrap().active_tab_pid(source);
        let Some(info) = kasa_remote::remote::remote_info(&source_pid) else {
            if self.pty.get(&source_pid).is_some_and(|session| session.shell_pid().is_none()) {
                anyhow::bail!("원격 셸을 여는 중이에요. 연결된 뒤 다시 나눠 주세요");
            }
            return Ok(None);
        };
        // 보기 거울(view)은 원래 실행 자리가 아니다. 다만 **보기 창**(leaf 전부 한 기계의
        // 거울) 안의 split/탭은 저쪽 그 방의 같은 자리에 세운다(2026-09-17 지시) — 보통 방에
        // 섞인 보기 거울 옆은 예전처럼 로컬 셸이다.
        if info.view
            && self
                .window_of_pane(source)
                .is_none_or(|w| self.remote_view_of_window(w).is_none())
        {
            return Ok(None);
        }
        let beside = (!as_tab && info.remote_id.starts_with('%'))
            .then(|| self.live_remote_anchor(source, &info.base, &info.remote_id))
            .transpose()?;
        let placement = kasa_socket::backend::SpawnShellAt {
            dir: placement.filter(|_| beside.is_some()).map(|(dir, _)| seam_axis(dir)),
            before: beside.is_some() && placement.is_some_and(|(_, before)| before),
            beside,
            tab_of: (as_tab && info.remote_id.starts_with('%')).then(|| info.remote_id.clone()),
            ..Default::default()
        };
        let cwd = self
            .pty
            .get(&source_pid)
            .and_then(|session| session.reported_cwd())
            .map(|p| p.to_string_lossy().into_owned())
            .or_else(|| {
                kasa_device::machines::cached_pane(&info.label, &info.remote_id)
                    .and_then(|pane| pane.get("cwd").and_then(|v| v.as_str()).map(str::to_string))
            })
            .or(info.remote_cwd);
        let input = Arc::new(Mutex::new(PendingRemoteBuffer::default()));
        let (events, receiver) = crossbeam_channel::unbounded();
        let _ = events.send(kasa_pty::ExtEvent::Bytes("원격 셸 연결 중…\r\n".as_bytes().to_vec()));
        let pending = Arc::new(kasa_pty::PtySession::start_external(
            kasa_pty::PtyOptions { pane_id: new_id.to_string(), ..Default::default() },
            kasa_pty::ExternalIo {
                events: receiver,
                writer: Box::new(PendingRemoteInput { input: input.clone(), proxy: self.proxy.clone() }),
                on_resize: Arc::new(move |_, _| {
                    let _keep_open = &events;
                }),
            },
        )?);
        let expected = Arc::downgrade(&pending);
        let pane = new_id.to_string();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            if expected.strong_count() == 0 { return; }
            let mut remote_id = None;
            let outcome = (|| -> Result<Arc<kasa_pty::PtySession>> {
                if input.lock().unwrap().overflowed {
                    anyhow::bail!(REMOTE_PENDING_INPUT_ERROR);
                }
                let at = kasa_socket::backend::SpawnShellAt { cwd: cwd.clone(), ..placement };
                let (id, _) = kasa_remote::remote::spawn_shell_pane_at(&info.base, &at, None)?;
                remote_id = Some(id.clone());
                if expected.strong_count() == 0 {
                    anyhow::bail!("생성 중인 pane이 닫혔어요");
                }
                if input.lock().unwrap().overflowed {
                    anyhow::bail!(REMOTE_PENDING_INPUT_ERROR);
                }
                let remote = kasa_remote::remote::connect_view(
                    kasa_remote::remote::RemoteSpec {
                        base: info.base.clone(),
                        pane: Some(id),
                        cwd: None,
                        token: None,
                        identity: kasa_remote::remote::RemoteIdentity {
                            label: info.label,
                            remote_cwd: cwd,
                            origin_cwd: info.origin_cwd,
                            owned: true,
                        },
                    },
                    &pane,
                )?;
                Ok(remote.session)
            })().map_err(|error| format!("{error:#}"));
            if outcome.is_err() {
                if let Some(id) = remote_id.take() {
                    cleanup_new_remote_shell(&info.base, &id, &proxy);
                }
            }
            let ready = Arc::new(RemoteShellReady {
                pane, expected, input, proxy: proxy.clone(), base: info.base, remote_id,
                outcome: Mutex::new(Some(outcome)),
            });
            let _ = proxy.send_event(UserEvent::RemoteShellReady(ready));
        });
        let mut ws = self.ws.lock().unwrap();
        if let Some(room) = ws.pane_room.get(source).cloned() {
            ws.pane_room.insert(new_id.to_string(), room);
        }
        Ok(Some(pending))
    }

    pub(crate) fn finish_remote_shell(&mut self, ready: &RemoteShellReady) {
        let current = self.pty.get(&ready.pane);
        if !current.zip(ready.expected.upgrade().as_ref())
            .is_some_and(|(current, expected)| Arc::ptr_eq(current, expected)) {
            return;
        }
        let Some(outcome) = ready.outcome.lock().unwrap().take() else { return };
        let (input, overflowed) = {
            let mut pending = ready.input.lock().unwrap();
            (std::mem::take(&mut pending.bytes), pending.overflowed)
        };
        let outcome = if overflowed {
            // 일부만 실행하면 긴 명령이 다른 뜻이 되므로 입력 전체를 폐기한다.
            if outcome.is_ok() {
                self.close_owned_remote_surface(&ready.pane);
                kasa_remote::remote::kill_remote(&ready.pane);
            }
            Err(REMOTE_PENDING_INPUT_ERROR.to_string())
        } else {
            outcome
        };
        match outcome {
            Ok(session) => {
                self.insert_pty(ready.pane.clone(), session.clone());
                self.pump_pty_screens(session.screens.clone(), ready.pane.clone(), Arc::downgrade(&session));
                self.dead_panes.lock().unwrap().retain(|pane| pane != &ready.pane);
                if !input.is_empty() {
                    let _ = session.send_bytes(&input);
                }
                let (cols, rows) = self.window_cells();
                self.resize_backend(cols, rows);
                self.publish_pty_layout();
            }
            Err(error) => {
                let tab = {
                    let ws = self.ws.lock().unwrap();
                    ws.outer_for_pty(&ready.pane).and_then(|outer| {
                        ws.panes.get(&outer).and_then(|pane| {
                            pane.tabs.iter().position(|tab| tab.pid.as_deref() == Some(&ready.pane))
                                .map(|index| (outer, index))
                        })
                    })
                };
                if let Some((outer, index)) = tab.filter(|(outer, _)| outer != &ready.pane) {
                    self.close_tab(&outer, index);
                } else {
                    self.remove_pane(&ready.pane);
                }
                self.set_toast(format!("원격 셸을 열지 못했어요 — {error}"));
            }
        }
        self.chrome_dirty = true;
        if let Some(window) = &self.window { window.request_redraw(); }
    }

    /// 포커스된 pane 을 쪼갠다. 실패는 **전부 `Err` + 사유**다.
    ///
    /// 예전엔 실패 셋을 `Ok(String::new())` 로 돌려줬는데, 소켓 경로가 그 빈
    /// 문자열을 `pane-new` 자리표시자로 바꿔 **`ok:true` 에 실어 보냈다** —
    /// 호출자가 성공으로 읽고 그 id 로 send 를 쏘면 조용히 사라진다. 사용자가 학생
    /// 5명을 띄우려다 1명만 뜬 게 이것이다(2026-08-05). 사유 없는 실패는 호출자가
    /// `list surfaces` 를 다시 대조해야만 알 수 있어, 스크립트가 감지할 방법이 없었다.
    /// 방향을 안 준 split 이 고를 축 — **긴 쪽을 쪼갠다.**
    ///
    /// 사용자 2026-08-05: "너무 가로로나 세로로 안 길게". 늘 같은 방향으로 쪼개면 네
    /// 번째 pane 쯤에서 종잇장이 된다. 긴 축을 자르면 정사각에 가까워지고, 다음
    /// split 은 자연히 반대 축을 골라 격자가 된다.
    ///
    /// 판정은 **셀이 아니라 픽셀**로 한다 — 셀은 세로로 2.5배 길어(7×17.5) 80×24
    /// pane 은 셀로는 "가로가 3배"지만 화면에선 거의 정사각이다. 눈에 보이는 모양을
    /// 기준으로 삼는 게 요구사항에 맞다.
    ///
    /// 다만 가로로 쪼개 **80칸을 못 지키면** 세로로 돌린다(코드·로그가 접히면 좁은
    /// 것보다 나쁘다). 반대로 세로로 쪼개 16줄을 못 지키면 가로로. 둘 다 못 지키면
    /// 긴 축 규칙 그대로 — 어차피 더 나은 선택이 없다.
    fn auto_split_dir(&mut self, pane: &str) -> kasa_pty::SplitDir {
        let (cols, rows) = self.window_cells();
        let Some((_, _, _, w, h)) = self
            .effective_leaf_rects(cols, rows)
            .into_iter()
            .find(|(id, _, _, _, _)| id == pane)
        else {
            // 트리에서 못 찾으면 가로 — 창이 대개 가로로 넓다.
            return kasa_pty::SplitDir::Horizontal;
        };
        pick_split_axis(
            w as f32 * self.cell.w.max(1.0),
            h as f32 * self.cell.h.max(1.0),
            w,
            h,
        )
    }

    /// `dir` 가 `None` 이면 종횡비로 고른다(`auto_split_dir`).
    pub(crate) fn split_pane_auto(&mut self, dir: Option<kasa_pty::SplitDir>) -> Result<String> {
        let dir = match dir {
            Some(d) => d,
            None => {
                let Some(active) = self.ws.lock().unwrap().active_pane.clone() else {
                    anyhow::bail!("활성 pane 이 없다");
                };
                self.auto_split_dir(&active)
            }
        };
        self.split_active_pane(dir)
    }

    pub(crate) fn split_active_pane(&mut self, dir: kasa_pty::SplitDir) -> Result<String> {
        self.split_active_pane_as(dir, false)
    }

    /// `focused` 는 사람이 누른 분할(⌘D 등)이다 — 칸이 모자라 탭으로 열 때 그 탭을 앞에 세우고
    /// 알린다. 소켓 분할은 탭을 뒤에 둔다(`spawn_new_tab` 의 activate 와 같은 규칙).
    fn split_active_pane_as(&mut self, dir: kasa_pty::SplitDir, focused: bool) -> Result<String> {
        if self.tmux.is_some() {
            anyhow::bail!("tmux 백엔드에선 로컬 split 을 쓰지 않는다");
        }
        let Some(active) = self.ws.lock().unwrap().active_pane.clone() else {
            anyhow::bail!("활성 pane 이 없다");
        };
        self.ensure_user_mutation_target(
            &active,
            crate::internal_room::InternalMutation::Split,
        )?;
        // 탭을 지목받았으면 **그 탭이 든 pane** 을 쪼갠다. 탭은 BSP leaf 가 아니라
        // `split_leaf` 가 못 찾고, 그러면 셸만 새로 띄운 채 통째로 실패한다.
        let active = self
            .ws
            .lock()
            .unwrap()
            .outer_for_pty(&active)
            .unwrap_or(active);
        let active = if self.spawns_own_pane() { self.own_spawn_host(&active) } else { active };
        // **그 pane 을 가진 트리**에 꽂는다 — 활성 window 트리가 아니라.
        // 예전엔 `pty_layout` 만 봐서, 사용자가 다른 방을 보고 있으면 pane 이 자기
        // 자리를 쪼개려다 통째로 실패했다("pane %5 이 활성 window(1) 트리에 없다").
        // 스폰은 오케스트레이터가 배경에서 하는 일이라 **사용자가 어느 방을 보고 있는지와
        // 무관해야** 한다.
        let owner = self.window_of_pane(&active);
        if owner.is_some_and(|w| self.bento_full(w)) {
            let id = self.spawn_new_tab(&active, focused)?;
            if focused {
                self.set_toast("칸이 좁아 탭으로 열었어요".into());
            }
            // 탭 셸은 칸 상자 크기로 태어난다 — 상태줄·여백을 뺀 격자로 맞춰 줘야 한다.
            if owner == Some(self.active_window) {
                let (cols, rows) = self.window_cells();
                self.resize_backend(cols, rows);
            }
            return Ok(id);
        }
        let new_id = self.spawn_split_session(&active, Some((dir, false)))?;
        let (win_cols, win_rows) = self.window_cells();
        let foreign = owner.filter(|w| *w != self.active_window);
        let layout = match foreign {
            Some(w) => self.windows.get_mut(w).and_then(|s| s.as_mut()),
            None => self.pty_layout.as_mut(),
        };
        if !layout.is_some_and(|l| l.split_leaf(&active, dir, new_id.clone())) {
            // 샌 세션을 되감고 사유를 올린다.
            self.close_owned_remote_surface(&new_id);
            kasa_remote::remote::kill_remote(&new_id);
            self.pty.remove(&new_id);
            anyhow::bail!(
                "pane {active} 을 어느 window 트리에서도 못 찾았다 — 종료·재시작으로 사라졌는지 확인해라"
            );
        }
        self.rebento_window(owner.unwrap_or(self.active_window), std::slice::from_ref(&new_id), Some(&active));
        if foreign.is_some() {
            // 안 보이는 방을 쪼갠 것이라 포커스도 메인 그리드도 건드리지 않는다.
            // 그 방의 PTY 치수는 그 창을 앞으로 가져올 때(`aux_room_resize_pty`
            // ·window 전환) 어차피 다시 맞춰진다.
            self.publish_pty_layout();
            return Ok(new_id);
        }
        self.ws.lock().unwrap().active_pane = Some(new_id.clone());
        // tmux 처럼 쪼개면 확대를 푼다 — 안 그러면 초점이 안 보이는 새 칸으로 가 친 글자가 사라져 보인다.
        self.zoomed_pane = None;
        self.resize_backend(win_cols, win_rows);
        self.publish_pty_layout();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
        Ok(new_id)
    }

    /// User-facing split. SocketSplit keeps using `split_active_pane` because
    /// it temporarily rewrites `active_pane` while arranging background work;
    /// only a split that really leaves focus on the new pane hands off IME.
    pub(crate) fn split_active_pane_focused(
        &mut self,
        dir: kasa_pty::SplitDir,
    ) -> Result<String> {
        let new_id = self.split_active_pane_as(dir, true)?;
        self.handoff_ime_to_active_surface();
        Ok(new_id)
    }

    /// 방 `window` 에 칸 `extra` 개를 더했을 때의 벤토 모양.
    ///
    /// 하한(80칸×16줄)은 **셸이 받는 격자**로 잰다. 칸 상자에서 헤더 띠·안쪽 여백이
    /// 빠지므로(`resize_backend`), 상자 기준으로 재면 19줄 상자가 15줄 셸이 된다(실측).
    fn bento_shape_for(&self, window: usize, extra: usize) -> kasa_pty::Bento {
        self.bento_shape_with(window, extra, BENTO_MIN_COLS, MIN_PANE_ROWS)
    }

    /// 칸 `extra` 개를 더해도 물리 하한(`BENTO_FLOOR_*`)은 지키는가 — 못 지킬 때만 새 칸이 탭으로 간다.
    fn bento_room_for(&self, window: usize, extra: usize) -> bool {
        self.bento_shape_with(window, extra, BENTO_FLOOR_COLS, BENTO_FLOOR_ROWS).fits
    }

    fn bento_shape_with(&self, window: usize, extra: usize, min_cols: u16, min_rows: u16) -> kasa_pty::Bento {
        let leaves = self.window_leaves(window);
        let (cw, ch) = (self.cell.w.max(1.0), self.cell.h.max(1.0));
        let band_px = leaves
            .iter()
            .map(|id| self.pane_header_px(id))
            .fold(0.0, f32::max);
        let pad_cols = (2.0 * f32::from(self.pane_options.padding_x) / cw).ceil() as u16;
        let pad_rows = ((band_px + 2.0 * f32::from(self.pane_options.padding_y)) / ch).ceil() as u16;
        let (cols, rows) = self.window_cells();
        kasa_pty::bento_shape(
            leaves.len() + extra,
            cols as f32 * cw,
            rows as f32 * ch,
            cols,
            rows,
            min_cols + pad_cols,
            min_rows + pad_rows,
        )
    }

    /// 벤토가 맡는 방인가. 다른 기기 방을 비추는 보기 창은 원본이 짠 배치를 그대로 받는다 —
    /// 여기서 또 짜면 받은 배치와 번갈아 튄다. 원본이 짠 벤토가 채널로 건너온다.
    fn bento_owns(&self, window: usize) -> bool {
        self.tmux.is_none() && self.remote_view_of_window(window).is_none()
    }

    /// 칸 하나를 더하면 물리 하한(20칸×6줄)도 못 지키는 방 — 새 칸은 탭으로 간다.
    ///
    /// 혼자인 칸의 분할은 늘 칸으로 연다. 마지막 칸을 닫을 때 옆에 새 셸을 세우고 원래 칸을
    /// 숨기는 `close_pane` 이 그 분할에 기대고, 좁은 칸도 사람이 쪼개면 쪼개져야 한다
    /// (2026-09-18 「거절 없이 그냥 되게」).
    fn bento_full(&self, window: usize) -> bool {
        self.bento_owns(window)
            && self.window_leaves(window).len() >= 2
            && !self.bento_room_for(window, 1)
    }

    /// 방 하나를 크기가 같은 격자로 다시 짠다 — 칸이 열리거나 닫힐 때만 부른다. 사람이
    /// 경계를 끌어 바꾼 비율은 다음 열기·닫기까지 그대로 남는다.
    ///
    /// 칸 순서는 지금 화면에서 읽는 순서를 지키고, `added`(방금 연 칸)는 `opener` 바로 뒤에
    /// 끼운다 — 그 칸이 먼저 연 칸들이 뒤에 잇대어 있으면 그 끝에. 그래서 한 칸이 부른
    /// 학생들이 부른 순서대로 그 옆에 붙는다.
    pub(crate) fn rebento_window(&mut self, window: usize, added: &[String], opener: Option<&str>) {
        if !self.pane_options.autobalance || !self.bento_owns(window) {
            return;
        }
        let shape = self.bento_shape_for(window, 0);
        let tree = if window == self.active_window {
            self.pty_layout.as_ref()
        } else {
            self.windows.get(window).and_then(|s| s.as_ref())
        };
        let Some(read) = tree.map(|t| t.reading_order(shape.stack)) else {
            return;
        };
        let order = bento_order(read, added, opener, |id| self.pane_opener.get(id).map(String::as_str));
        if let Some(o) = opener {
            for id in added {
                self.pane_opener.insert(id.clone(), o.to_string());
            }
        }
        let Some(fresh) = kasa_pty::bento(&order, &shape) else {
            return;
        };
        if window == self.active_window {
            self.pty_layout = Some(fresh);
        } else if let Some(slot) = self.windows.get_mut(window) {
            *slot = Some(fresh);
        }
    }
    /// Stage-3 in-pane tab spawn. Creates a fresh PtySession with its own
    /// pid, registers it in `pid_to_pane` so output streams find the right
    /// (outer pane, tab) pair, and appends a `PaneTab` whose `pid` points at
    /// the new shell. Outer pane id and layout don't change — adding a tab
    /// never reshapes the BSP tree.
    /// 새 탭의 pane id 를 돌려준다 — 부른 쪽이 거기에 명령을 실어야 하기 때문이다.
    /// 예전엔 `()` 라 소켓으로 탭을 만들면 대상이 뭔지 알 방법이 없었다(split 이
    /// 자리표시자를 돌려주던 것과 같은 함정).
    ///
    /// `activate`: 사람이 탭바 + 를 누른 경우만 true. 소켓 스폰(false)이 활성탭을
    /// 뺏으면 오케스트레이터 pane 을 보던 사람 화면이 서브에이전트 부팅으로 덮인다.
    pub(crate) fn spawn_new_tab(&mut self, outer: &str, activate: bool) -> Result<String> {
        self.spawn_new_tab_at(outer, activate, None)
    }

    /// `cwd` 를 주면 그 폴더에서 새 로컬 셸 탭을 연다(공유방 포크). 원격 칸에 붙은 탭은 원격 기기에서
    /// 열려 그 폴더가 이 기기의 것이 아니게 되므로, 그때는 원격으로 넘기지 않고 거부한다.
    pub(crate) fn spawn_new_tab_at(&mut self, outer: &str, activate: bool, cwd_override: Option<std::path::PathBuf>) -> Result<String> {
        if self.tmux.is_some() {
            anyhow::bail!("in-pane tabs not supported on tmux backend");
        }
        self.ensure_user_mutation_target(
            outer,
            crate::internal_room::InternalMutation::Tab,
        )?;
        // 배경 탭의 학생이 `summon --tab` 하면 탭 번호가 온다. 탭을 실을 곳은 그 탭이 사는 바깥 칸이라
        // 접지 않으면 `panes` 에 없는 번호여서 셸만 뜨고 어느 방에도 안 붙는다(「Unplaced」).
        let host = if self.spawns_own_pane() {
            self.own_spawn_host(outer)
        } else {
            self.ws.lock().unwrap().outer_for_pty(outer).unwrap_or_else(|| outer.to_string())
        };
        let outer = host.as_str();
        anyhow::ensure!(self.ws.lock().unwrap().panes.contains_key(outer), "탭을 실을 칸 {outer} 이 없어요");
        // Outer pane must already exist in the layout (it's the user's focused
        // pane). Use its size for the initial pty so the shell starts at the
        // right cols/rows — `resize_backend` after re-applies it anyway, but a
        // sane initial size keeps the welcome banner from wrapping weird.
        let (cols, rows) = self
            .pane_cells(outer)
            .unwrap_or_else(|| self.window_cells());
        if cwd_override.is_some() {
            let anchor = self.ws.lock().unwrap().active_tab_pid(outer);
            if kasa_remote::remote::is_remote_pane(outer) || kasa_remote::remote::remote_info(&anchor).is_some() {
                anyhow::bail!("원격 칸에는 이 기기 폴더의 탭을 열 수 없어요");
            }
        }
        let cwd = match &cwd_override {
            Some(dir) => Some(dir.to_string_lossy().into_owned()),
            None => self.spawn_cwd_from(Some(outer)),
        };
        let new_pid = self.alloc_pane_id();
        let inherited = match cwd_override {
            Some(_) => None,
            None => self.spawn_inherited_remote_session(outer, &new_pid, true, None)?,
        };
        // 탭도 split 과 **같은 대접**이다: 방은 상속하고 학생은 새로 배정한다.
        // 이게 없던 동안 탭으로 띄운 학생은 캐릭터가 아예 없어서 보더색·프사·입력박스
        // 도색은 물론 페르소나 env 와 board 등재까지 통째로 빠졌다(사용자 2026-08-07:
        // "탭안에서 생성하면 학생테마가안먹네"). split 이 깨져 학생들이 탭으로
        // 우회하던 참이라 더 눈에 띄었다.
        let room = self.ws.lock().unwrap().pane_room.get(outer).cloned();
        let mut env = crate::proxy_env(&new_pid);
        if let Some(ref r) = room {
            env.push(("KASATERM_ROOM".to_string(), r.clone()));
            self.ws
                .lock()
                .unwrap()
                .pane_room
                .insert(new_pid.clone(), r.clone());
        }
        let session = if let Some(session) = inherited {
            session
        } else {
            env.extend(self.assign_character_env(&new_pid, cwd.as_deref(), room.as_deref()));
            crate::pty_holder::start_local(kasa_pty::PtyOptions {
                shell: self.pending_shell.take().or_else(resolve_default_shell),
                cwd,
                cols,
                rows,
                env,
                pane_id: new_pid.clone(),
                initial_scrollback: Vec::new(),
            })?
        };
        self.pump_pty_screens(
            session.screens.clone(),
            new_pid.clone(),
            std::sync::Arc::downgrade(&session),
        );
        self.insert_pty(new_pid.clone(), session);
        {
            let mut ws = self.ws.lock().unwrap();
            ws.pid_to_pane.insert(new_pid.clone(), outer.to_string());
            if let Some(pane) = ws.panes.get_mut(outer) {
                let mut tab = PaneTab::default();
                tab.pid = Some(new_pid.clone());
                pane.tabs.push(tab);
                if activate {
                    pane.active_tab = pane.tabs.len() - 1;
                }
                pane.dirty = true;
            }
        }
        if activate {
            self.handoff_ime_to_active_surface();
        }
        // 탭은 트리를 안 바꾸지만 pane_window 미러는 pid_to_pane 을 함께 싣는다 —
        // 안 밀어주면 다음 레이아웃 변경까지 board 가 이 학생을 화면밖으로 찍는다.
        self.publish_pty_layout();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
        Ok(new_pid)
    }
    /// Cell extent of `outer` inside the current `pty_layout`. Used by
    /// `spawn_new_tab` to size a brand-new shell at the pane's real bounds.
    /// Returns `None` when the layout is in single-pane fallback or the id
    /// isn't a leaf.
    pub(crate) fn pane_cells(&self, outer: &str) -> Option<(u16, u16)> {
        // 확대 중이면 그 칸의 새 탭도 확대된 넓이로 태어나야 한다.
        let (cols, rows) = self.window_cells();
        self.pty_layout.as_ref()?;
        self.effective_leaf_rects(cols, rows)
            .into_iter()
            .find(|(id, ..)| id == outer)
            .map(|(_, _, _, w, h)| (w.max(1), h.max(1)))
    }
    /// Leaf rects for render / hit-test / resize, honoring a tmux-style zoom.
    /// When a pane is zoomed it fills the whole work area and the others are
    /// hidden; the daemon's layout tree is untouched (zoom is GUI-local render
    /// state). If the zoomed pane is gone (closed or moved out by a broadcast)
    /// this falls back to the real layout, so a stale zoom never paints a
    /// phantom pane.
    pub(crate) fn effective_leaf_rects(
        &self,
        cols: u16,
        rows: u16,
    ) -> Vec<(String, u16, u16, u16, u16)> {
        if let Some(z) = self.live_zoom() {
            let (ix, iy) = self.zoom_inset_cells(cols, rows);
            return vec![(z.to_string(), ix, iy, cols - ix * 2, rows - iy * 2)];
        }
        self.pty_layout
            .as_ref()
            .map(|t| t.leaf_rects(cols, rows))
            .unwrap_or_default()
    }
    /// 줌 pane 을 작업영역 가장자리에서 들이는 셀 수 `(가로, 세로)`.
    ///
    /// 통째로 채우면 줌 화면이 「pane 하나뿐인 평소 화면」과 픽셀 단위로 같아져,
    /// 최대화 중인지 아닌지 구분이 안 된다(사용자). 여백 + 테두리(render.rs)가
    /// 「이것만 보고 있다」를 만든다. 셀은 세로로 긴 직사각형이라 사방 1셀씩
    /// 들이면 여백이 2배 어긋나므로 종횡비로 가로를 보정한다. 창이 좁으면 그
    /// 축은 들이지 않는다 — 여백보다 내용 칸이 먼저다.
    pub(crate) fn zoom_inset_cells(&self, cols: u16, rows: u16) -> (u16, u16) {
        let ratio = (self.cell.h / self.cell.w.max(1.0)).round().clamp(1.0, 4.0) as u16;
        let ix = if cols > ratio * 2 + 8 { ratio } else { 0 };
        let iy = if rows > 6 { 1 } else { 0 };
        (ix, iy)
    }
    /// Toggle tmux-style zoom on `pane`: zoom fills the work area with just that
    /// pane; toggling again (or the pane already being zoomed) restores the
    /// split. Reflows the backend so the PTY matches its new extent.
    pub(crate) fn toggle_pane_zoom(&mut self, pane: &str) {
        if self.live_zoom() == Some(pane) {
            self.set_zoom(None);
            return;
        }
        // 다른 방의 칸(Info 「확대」)이면 그 방부터 연다 — 안 보이는 방의 칸을 가리키면 화면은 그대로다.
        if self.window_of_pane(pane).is_some_and(|w| w != self.active_window) {
            self.focus_pane(pane);
        }
        self.set_zoom(Some(pane.to_string()));
    }

    /// 지금 화면을 채운 확대 칸 — 활성 방 트리에 살아 있는 leaf 일 때만. 닫혔거나 다른 방으로 간 칸을
    /// 가리키는 낡은 값은 없는 셈 친다. 그리기·누름·PTY 크기가 모두 이 판정을 써야 서로 어긋나지 않는다.
    pub(crate) fn live_zoom(&self) -> Option<&str> {
        let z = self.zoomed_pane.as_deref()?;
        self.pty_layout.as_ref()?.leaves().iter().any(|l| *l == z).then_some(z)
    }

    /// 칸이 닫히거나 방을 떠난 뒤 — 확대 칸이 이 방에 없으면 푼다. 같은 번호로 되살린 칸이
    /// 저절로 다시 확대되지 않게.
    pub(crate) fn prune_zoom(&mut self) {
        if self.zoomed_pane.is_some() && self.live_zoom().is_none() {
            self.zoomed_pane = None;
        }
    }

    /// 확대를 그 칸으로 옮기거나(Some) 푼다(None). PTY 를 새 넓이에 맞춘다.
    pub(crate) fn set_zoom(&mut self, pane: Option<String>) {
        self.zoomed_pane = pane;
        let (cols, rows) = self.window_cells();
        self.resize_backend(cols, rows);
        if let Some(z) = self.zoomed_pane.clone() {
            let surface = self.ws.lock().unwrap().active_tab_pid(&z);
            self.touch_surface_size(&surface);
        }
        self.chrome_dirty = true;
        if let Some(w) = self.window.as_ref() {
            w.request_redraw();
        }
    }
    /// A cell may outlive its first PTY, so primary and secondary tabs share cleanup.
    pub(crate) fn close_tab(&mut self, outer: &str, idx: usize) {
        // An empty cell leaves PaneState's Deref without a target. Keep the
        // last-tab check here so every close entry point preserves that invariant.
        //
        // ⚠️ 위임은 **PTY 를 문 primary 탭일 때만**이다. `remove_pane` 은
        // `record_closed_pane` 첫 줄(`pty.contains_key`)에서 PTY 없는 pane 을
        // 통째로 건너뛰므로, 미리보기 전용 pane 을 그리로 보내면 아래 ⌘⇧T
        // 기록이 조용히 사라진다. 그쪽은 본체가 제 기록을 남기게 두고 **함수
        // 끝에서 빈 껍데기만** 걷는다.
        let last_primary = {
            let ws = self.ws.lock().unwrap();
            ws.panes.get(outer).is_some_and(|p| {
                p.tabs.len() <= 1
                    && p.tabs
                        .first()
                        .is_some_and(|t| t.pid.as_deref() == Some(outer))
            })
        };
        if last_primary {
            let restore_ids: Vec<String> = self.ws.lock().unwrap().panes.get(outer)
                .map(|pane| pane.tabs.iter().filter_map(|tab| tab.pid.clone()).collect())
                .unwrap_or_default();
            self.remove_pane(outer);
            for id in restore_ids { self.cancel_restore_surface(&id); }
            return;
        }
        let (pid_opt, preview_opt, preview_path): (
            Option<String>,
            Option<String>,
            Option<std::path::PathBuf>,
        ) = {
            let ws = self.ws.lock().unwrap();
            let tab = ws.panes.get(outer).and_then(|p| p.tabs.get(idx));
            (
                tab.and_then(|t| t.pid.clone()),
                tab.and_then(|t| t.preview_id.clone()),
                tab.and_then(|t| t.preview_path.clone()),
            )
        };
        if let Some(pid) = pid_opt.as_deref() {
            kasa_http::push_viewer_control(pid, r#"{"t":"source-closed"}"#);
            self.cancel_restore_surface(pid);
            // The primary tab can close while siblings keep its cell alive. Keeping
            // its PTY only because pid == outer turns a deliberate close into an orphan.
            self.close_owned_remote_surface(pid);
            kasa_remote::remote::kill_remote(pid);
            if let Some(session) = self.pty.get(pid) {
                let _ = session.set_input_closed(true, false);
                session.terminate_local();
            }
            self.pty.remove(pid);
            kasa_collab::surface_keys::remove(pid);
            let closed_cwd = self.pane_cwd_cache.get(pid).cloned();
            Self::cleanup_collab_markers(pid, closed_cwd.as_deref());
            let mut ws = self.ws.lock().unwrap();
            ws.pid_to_pane.remove(pid);
            ws.pane_character.remove(pid);
            ws.pane_launch_character.remove(pid);
            ws.pane_next_character.remove(pid);
            ws.auto_accounts.remove(pid);
        }
        // Preview tab removal is immediate via the ws.panes mutation below;
        // with no daemon there's no broadcast to resurrect it.
        let _ = preview_opt;
        {
            let mut ws = self.ws.lock().unwrap();
            if let Some(pane) = ws.panes.get_mut(outer) {
                if idx < pane.tabs.len() {
                    pane.tabs.remove(idx);
                }
                if idx < pane.active_tab {
                    pane.active_tab -= 1;
                }
                if pane.active_tab >= pane.tabs.len() {
                    // 빈 벡터에서 `len() - 1` 은 `usize::MAX` 다 — 위 가드가
                    // 막지만, 언더플로우 자체를 남겨 두면 다음에 또 샌다.
                    pane.active_tab = pane.tabs.len().saturating_sub(1);
                }
                pane.dirty = true;
            }
        }
        // A late EOF still names the removed primary PTY. Move its surviving cell
        // before that event is drained so it cannot close the sibling tabs.
        if pid_opt.as_deref() == Some(outer) { self.sweep_rekey_cells(); }
        self.handoff_ime_to_active_surface();
        // 이미지·마크다운 미리보기 탭은 닫아도 ⌘⇧T 로 되살릴 수 있게 경로를
        // 남긴다 — pane 닫기와 같은 스택이라 인포의 닫힘 줄에도 함께 뜬다
        // (2026-08-20 지시). PTY 탭(pid 있음)은 종전대로 기록 없이 죽는다.
        if pid_opt.is_none() {
            if let Some(path) = preview_path {
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("preview")
                    .to_string();
                let folder = path
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                let window = self.window_of_pane(outer).unwrap_or(self.active_window);
                self.push_closed_pane(crate::ClosedPane {
                    ui_id: crate::ClosedPane::next_ui_id(),
                    rec: serde_json::Value::Null,
                    pane_id: name,
                    character: String::new(),
                    folder,
                    neighbor: None,
                    window,
                    alive: false,
                    stashed: false,
                    retained_by: None,
                    undo_deadline: None,
                    preview: Some((outer.to_string(), path)),
                });
                self.chrome_dirty = true;
            }
        }
        // 탭이 다 나갔으면 빈 껍데기를 남기지 않는다 — 그 pane 을 그리는 순간
        // `Deref` 가 갈 곳을 잃는다. `remove_pane` 이 아니라 레이아웃만 걷는
        // 쪽인 이유는 위 미리보기 기록과 같다(PTY 도 이미지 텍스처도 이 pane
        // 것이 아니거나 되살리기가 다시 쓴다).
        let emptied = {
            let ws = self.ws.lock().unwrap();
            ws.panes.get(outer).is_some_and(|p| p.tabs.is_empty())
        };
        if emptied {
            self.cancel_restore_surface(outer);
            self.collapse_layout_only(outer);
        }
        // pane_window 미러에서 닫힌 탭 pid 를 걷는다(스폰 쪽과 대칭).
        self.publish_pty_layout();
        // PTY-less document tabs are restored from the document-window store,
        // not the layout JSON. Update it at the same close boundary so a file
        // the user just closed is not reopened after an immediate relaunch.
        self.save_aux_windows_state();
    }
    /// Drain `dead_panes` and remove each from the BSP tree + pty map.
    /// Called on the main thread from `about_to_wait` so the mutation
    /// runs without competing with the per-session reader threads.
    /// If removing all panes empties the tree, exit the event loop.
    pub(crate) fn reap_dead_panes(&mut self, event_loop: &ActiveEventLoop) {
        let deaths = std::mem::take(&mut *self.dead_panes.lock().unwrap());
        let mut reaped = false;
        for death in deaths {
            let id = death.id;
            if self.pty.get(&id).is_some_and(|session| !death.session.ptr_eq(&Arc::downgrade(session))) { continue; }
            if !self.pty.contains_key(&id) && !self.grid_needs_pty(&self.ws.lock().unwrap(), &id) { continue; }
            // PTY 를 놓는 것과 트리에서 leaf 를 걷는 것은 경로가 갈려 있다 —
            // `swap_character` 는 PTY 를 **먼저** 놓고 같은 pane id 로 새로 띄우는데,
            // 그 spawn 이 실패하면 PTY 없이 leaf 만 남는다. 옛 PTY 의 EOF 는 그
            // 뒤에 도착하므로, pty 맵만 보고 건너뛰면 그 자리가 **빈 pane 으로
            // 영구히 남았다**(화면엔 빈 칸, board 엔 안 잡히고, 저장 때
            // `layout_to_json` 이 `{"leaf": null}` 을 흘린다 — 2026-08-11 실측).
            // 트리에 아직 leaf 가 있다는 건 정리가 안 끝났다는 뜻이므로 진행한다.
            if !self.pty.contains_key(&id) && !self.leaf_lingers_anywhere(&id) {
                continue;
            }
            if self.revive_lost_held(&id) {
                continue;
            }
            self.remove_finished_surface(&id);
            reaped = true;
        }
        // 자원이 사라진 자리를 훑는다. 죽음 알림(`dead_panes`)이 오지 않은
        // 어긋남은 여기서만 잡히고, 그걸 놓치면 사용자가 손댈 수 없는 상태로 굳는다.
        // 이 턴은 칸 출력마다 돌아 창이 많으면 초당 천 번을 넘는다 — 걷은 것이 없으면 주기로 묶는다.
        thread_local! {
            static SWEPT: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
        }
        let due = reaped || SWEPT.get().is_none_or(|at| at.elapsed() >= crate::HOUSEKEEP_EVERY);
        if due {
            SWEPT.set(Some(std::time::Instant::now()));
            self.sweep_orphan_leaves();
            self.sweep_rekey_cells();
            self.sweep_lost_panes();
            self.sweep_empty_rooms();
            self.sweep_idle_requested_shells();
        }
        // Last pane closed (e.g. user typed `exit` in the only shell): shut the
        // window so kasaterm exits cleanly the way users expect from a regular
        // terminal.
        //
        // 실제로 걷은 턴에만 본다 — 스윕 때문에 매 턴 돌게 되면서, 부팅 직후처럼
        // pane 이 아직 없는 순간을 「마지막 pane 이 닫혔다」로 읽을 수 있다.
        if reaped && self.tmux.is_none() && self.pty.is_empty()
            && self.pty_layout.is_none() && self.windows.iter().all(Option::is_none) {
            event_loop.exit();
        }
    }

    /// 이 pane 의 그리드가 **셸을 전제하는가** — 터미널 탭이 있는데 그 PTY 가 하나도
    /// 안 남았으면 참.
    ///
    /// 그리드 유무만으로는 죽음을 못 가른다. 웹·이미지·마크다운 pane 은 **정의상 PTY 가
    /// 없어서**(`session.rs`: 「웹 pane — PTY 를 안 띄운다. 그리드 자리만 앉히고…」)
    /// `!has_pty` 로 걷으면 멀쩡한 파일 pane 을 죽인다. 반대로 그리드가 있다고 살아
    /// 있다고 보면, 셸이 죽고 마지막 화면만 남은 터미널을 영영 못 걷는다. 그래서
    /// **pane 이 담은 것이 터미널인지**를 따로 본다.
    ///
    /// 탭이 여럿이면 **하나라도 살아 있으면 산 것**이다 — 보조 탭은 자기 pid 로 `pty` 에
    /// 들어가므로 바깥 pane id 만 조회하면 산 탭을 못 보고 걷게 된다.
    fn grid_needs_pty(&self, ws: &Workspace, id: &str) -> bool {
        let Some(pane) = ws.panes.get(id) else {
            return false;
        };
        let mut saw_terminal = false;
        for tab in &pane.tabs {
            if tab.term().is_none() {
                continue;
            }
            saw_terminal = true;
            // 첫 탭은 pid 를 안 들고 있을 수 있다 — 그때는 pane id 자체가 PTY 키다.
            let pid = tab.pid.as_deref().unwrap_or(id);
            if self.pty.contains_key(pid) {
                return false;
            }
        }
        saw_terminal
    }

    /// 트리에 자리는 있는데 자원(PTY·화면 그리드)이 없는 leaf 를 걷는다.
    ///
    /// `drop_pane_resources` 도 같은 검사를 하지만 그건 **자원을 놓는 그 순간**에만
    /// 돈다. 그 함수의 주석은 자원을 놓는 지점이 자기 하나뿐이라고 단언하는데 사실이
    /// 아니다 — `close_window`·`remove_pane_stashed`·`collapse_layout_only`·
    /// `close_tab` 이 `pty.remove`/`panes.remove` 를 직접 부른다. 그 넷 중 하나로
    /// 자원이 사라지면 검사가 영영 안 돈다.
    ///
    /// 그렇게 남은 자리는 `ws.panes` 에 없어 **클릭 판정에도 안 잡힌다** — 헤더도
    /// × 버튼도 우클릭 메뉴도 없는 검은 사각형이라 사용자가 치울 방법이 없다
    /// (2026-08-25 실측: 방 하나에 %8 이 그 상태로 남아 있었고, 앱조차 「그런 pane
    /// 없다」고 답하면서 화면에는 자리를 차지했다). 태어나는 자리를 하나씩 막는 대신
    /// 매 턴 훑는 이유는, 자원을 놓는 경로가 앞으로 더 생겨도 여기서 잡히기 때문이다.
    /// 제 셸 탭이 사라져 남의 탭만 품은 칸을 첫 탭의 pid 이름으로 바꾼다.
    ///
    /// 칸 번호와 PTY 번호는 같은 `%N` 이름을 나눠 쓴다. 칸 `%19` 가 제 셸을 잃고 학생 `%7` 만 탭으로
    /// 품으면, `%19` 는 칸 이름일 뿐인데 PTY 이름처럼 쓰이는 자리(닫기·자원 놓기·화면 갱신 경로)에서
    /// 남의 PTY 를 건드리고(2026-10-08 미나모 칸 얼어붙음·엉뚱한 Ctrl-C), 탭이 다 끝나면 탭 0개 빈 칸으로
    /// 남았다(같은 날 kasaframe 방). 첫 탭을 닫거나 저장·복원을 거치면 이렇게 갈린다. 칸 이름을 실제로
    /// 보여 주는 PTY 이름에 맞추면 둘이 다시 갈릴 일이 없다.
    fn sweep_rekey_cells(&mut self) {
        let mut moves: Vec<(String, String)> = Vec::new();
        {
            let ws = self.ws.lock().unwrap();
            for tree in std::iter::once(self.pty_layout.as_ref())
                .chain(self.windows.iter().map(|w| w.as_ref()))
                .flatten()
            {
                for leaf in tree.leaves() {
                    if let Some(new) = cell_rekey(&ws, leaf) {
                        if !self.leaf_lingers_anywhere(&new) {
                            moves.push((leaf.to_string(), new));
                        }
                    }
                }
            }
        }
        moves.sort();
        moves.dedup();
        for (old, new) in moves {
            self.rekey_cell(&old, &new);
        }
    }

    pub(crate) fn rekey_cell(&mut self, old: &str, new: &str) {
        {
            let mut ws = self.ws.lock().unwrap();
            let Some(pane) = ws.panes.remove(old) else { return };
            ws.panes.insert(new.to_string(), pane);
            if let Some(room) = ws.pane_room.remove(old) {
                ws.pane_room.entry(new.to_string()).or_insert(room);
            }
            if ws.active_pane.as_deref() == Some(old) {
                ws.active_pane = Some(new.to_string());
            }
            ws.rebuild_pid_map();
        }
        for tree in std::iter::once(&mut self.pty_layout).chain(self.windows.iter_mut()).flatten() {
            let holds = tree.leaves().contains(&old);
            if holds {
                tree.replace_leaf(old, kasa_pty::PtyLayout::single(new));
            }
        }
        if let Some(opener) = self.pane_opener.remove(old) {
            self.pane_opener.insert(new.to_string(), opener);
        }
        crate::requested_shells::rekey(old, new);
        eprintln!("[layout] 칸 {old} 은 제 셸이 없어 보여 주는 탭 {new} 의 이름으로 바꿨다");
        self.publish_pty_layout();
        self.session_touched = true;
        self.chrome_dirty = true;
    }

    fn sweep_orphan_leaves(&mut self) {
        let mut orphans: Vec<String> = Vec::new();
        {
            let ws = self.ws.lock().unwrap();
            for tree in std::iter::once(self.pty_layout.as_ref())
                .chain(self.windows.iter().map(|w| w.as_ref()))
                .flatten()
            {
                for leaf in tree.leaves() {
                    if leaf_is_orphan(
                        self.pty.contains_key(leaf),
                        pane_shows_anything(&ws, leaf),
                        self.grid_needs_pty(&ws, leaf),
                    ) {
                        orphans.push(leaf.to_string());
                    }
                }
            }
        }
        if orphans.is_empty() {
            return;
        }
        orphans.sort();
        orphans.dedup();
        for id in orphans {
            self.collapse_orphan_leaf(&id);
        }
    }

    /// 자원은 살아 있는데 **어느 트리에도 없고 되살리기 목록에도 없는** pane 을
    /// 목록에 되돌린다.
    ///
    /// 닫아 둔 pane 은 `closed_panes` 가 유일한 손잡이다 — 트리에 없으니 화면에서
    /// 찾을 수 없고, 그 목록에서까지 빠지면 ⌘⇧T 로도 못 부른다. 그런데 개수 상한
    /// 정리(`push_closed_pane`)는 밀어낸 항목을 `kill_hidden_pane` 으로 죽이려 하고,
    /// 그 함수는 죽이기를 거부하는 가지가 있으며(트리에 leaf 가 남은 경우), `pty
    /// .remove` 가 프로세스를 끝낸다는 전제도 `Arc` 를 다른 곳에서 들고 있으면
    /// 깨진다. 어느 쪽이든 결과는 같다 — **목록에서는 빠졌는데 셸도 claude 도 계속
    /// 도는 pane.** 2026-08-25 실측으로 학생 하나가 그 상태로 6시간 48분 동안 화면
    /// 밖에서 일하고 있었고, 사용자는 그 pane 이 사라졌다고만 알고 있었다.
    ///
    /// 죽이지 않고 되돌리는 이유는, 여기서 알 수 있는 것이 「손잡이가 없다」뿐이고
    /// 그 pane 이 하던 일이 끝났는지는 알 수 없기 때문이다. 손잡이를 돌려주면
    /// 사용자가 보고 정한다. `stashed` 로 넣는 것도 같은 이유 — 되찾자마자 개수
    /// 상한에 다시 밀리면 헛일이다.
    fn sweep_lost_panes(&mut self) {
        use std::sync::{Mutex, OnceLock};
        use std::time::{Duration, Instant};
        // 「안 보인 지 얼마나 됐나」. **struct App 을 안 건드리는 함수-로컬**이다
        // (병렬 작업 규칙 — testkit 하네스와 같은 패턴).
        static LOST_SINCE: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
        // 유예. 이 스윕은 매 이벤트 턴 도는데, pane 을 만들고 옮기는 조작은 PTY 를
        // 먼저 세우고 트리에 나중에 붙이는 순간을 지난다 — 하필 그 찰나에 돌면
        // 멀쩡히 태어나는 중인 pane 이 「잃어버린 것」으로 잡혀 **숨김으로 치워진다**
        // (2026-08-27 지적 「숨기지도 않았는데 막 숨어」, 미니맵에 숨김 표시). 한 턴
        // 어긋난 것은 다음 턴에 제자리로 오므로, 연속으로 안 보일 때만 걷는다.
        //
        // 진짜로 잃어버린 pane 은 3초 뒤에 그대로 잡힌다 — 안전망은 살아 있고,
        // 늦게 목록에 뜨는 것이 멀쩡한 pane 을 치우는 것보다 훨씬 낫다.
        const GRACE: Duration = Duration::from_secs(3);
        let lost: Vec<String> = {
            let ws = self.ws.lock().unwrap();
            self.pty
                .keys()
                .filter(|id| {
                    // 보조 탭은 애초에 leaf 가 아니다 — 화면을 든 것은 그 탭이 사는
                    // 바깥 pane 이라 트리에 없는 게 정상이다.
                    let is_tab = ws.pid_to_pane.get(*id).is_some_and(|outer| outer != *id);
                    // 별도창으로 뗀 pane 도 트리엔 없지만 사용자 눈앞에 있다.
                    !is_tab
                        && !self.leaf_lingers_anywhere(id)
                        && self.stashed_record(id).is_none()
                        && self.aux_terminal_index(id).is_none()
                })
                .cloned()
                .collect()
        };
        // 돌아온 것은 시계를 지운다 — 안 지우면 몇 분 전 한 번 어긋난 pane 이
        // 다음에 잠깐 안 보이는 순간 곧바로 유예를 지나 걷힌다.
        let now = Instant::now();
        let due: Vec<String> = {
            let mut seen = LOST_SINCE.get_or_init(Default::default).lock().unwrap();
            seen.retain(|id, _| lost.contains(id));
            lost.iter()
                .filter(|id| now.duration_since(*seen.entry((*id).clone()).or_insert(now)) >= GRACE)
                .cloned()
                .collect()
        };
        for id in due {
            if self.lost_pane_is_viewer(&id) {
                eprintln!("[sweep] pane {id} 은 다른 기기 칸의 거울이라 보관하지 않고 놓았다");
                self.drop_pane_resources(&id);
                LOST_SINCE.get_or_init(Default::default).lock().unwrap().remove(&id);
                continue;
            }
            // 사용자가 숨긴 적 없는 pane 을 앱이 치우는 것이라, 조용히 하면 안 된다 —
            // 다음에 이 일이 또 나면 무엇이 언제 걷혔는지가 유일한 단서다.
            eprintln!(
                "[sweep] pane {id} 이 {}초 넘게 어느 트리에도 없어 되살리기 목록으로 치웠다",
                GRACE.as_secs()
            );
            // 락 밖에서 — `record_closed_pane` 이 스스로 `ws` 를 잡는다.
            self.record_closed_pane(&id, true, true, Some(crate::session::RetainedBy::Recovery));
            LOST_SINCE
                .get_or_init(Default::default)
                .lock()
                .unwrap()
                .remove(&id);
        }
    }

    /// 배치 밖 칸이 되살릴 것 없는 거울인가. 거울의 원본은 그 기기에서 계속 돌고 그 기기 방으로 다시 열리므로,
    /// 보관하면 화면도 폴더도 대화도 없는 「자동 보관」이 끝없이 쌓인다(2026-11-30 하룻밤 270개, 번호까지 물고 있어
    /// 새 칸이 %275 부터 섰다). `to` 로 이 앱이 세운 원격 셸(`owned`)은 손잡이가 여기뿐이라 지금처럼 보관한다.
    fn lost_pane_is_viewer(&self, id: &str) -> bool {
        self.pty.get(id).is_some_and(|session| session.is_external())
            && !crate::transfer_endpoints::is_spawn_reservation(id)
            && kasa_remote::remote::remote_info(id).is_none_or(|info| !info.owned)
    }

    /// pane 이 하나도 없는 방 슬롯을 닫는다.
    ///
    /// `switch_window` 는 빈 슬롯이면 셸을 하나 띄워 되살리지만, 그건 사용자가 그
    /// 방을 눌렀을 때 얘기다. 아무도 안 누르면 껍데기가 사이드바에 계속 앉아 있고,
    /// 저장은 빈 방을 건너뛰므로 되살릴 기록조차 안 남는다. 방이 비는 것 자체는
    /// 막을 수 없다 — 그 방의 마지막 pane 이 스스로 끝나면 `remove_pane` 이 트리를
    /// 통째로 놓는다 — 그러니 빈 뒤에 걷는다.
    ///
    /// 활성 창은 제외한다. 그 슬롯이 `None` 인 것은 정상이고(트리가 `pty_layout` 에
    /// 있다), 새 방을 만드는 중에도 잠깐 그 상태를 지난다.
    fn sweep_empty_rooms(&mut self) {
        if self.windows.len() <= 1 {
            return;
        }
        let empty: Vec<usize> = self
            .windows
            .iter()
            .enumerate()
            .filter(|(i, slot)| slot.is_none() && *i != self.active_window)
            .map(|(i, _)| i)
            .collect();
        // 뒤에서부터 — `close_window` 가 슬롯을 배열에서 빼므로 앞부터 지우면
        // 남은 인덱스가 밀려 엉뚱한 방을 겨눈다.
        for i in empty.into_iter().rev() {
            let _ = self.close_window(i);
        }
    }
    /// Drag a single-tab pane onto its own body half. Spawns a fresh shell
    /// next to `source` on the side OPPOSITE the drop, so the original
    /// pane visually "lands" on the side the user threw it to. Distinct
    /// from `drop_tab_into_body` (which lifts a tab into a new pane on the
    /// drop side) — this one keeps the source intact and adds a sibling.
    pub(crate) fn split_pane_opposite(&mut self, source: &str, zone: DropZone) -> Result<()> {
        self.ensure_user_mutation_target(
            source,
            crate::internal_room::InternalMutation::Split,
        )?;
        if self.tmux.is_some() {
            anyhow::bail!("split via drag unsupported on tmux backend");
        }
        let (cols, rows) = self
            .pane_cells(source)
            .unwrap_or_else(|| self.window_cells());
        let cwd = self.spawn_cwd_from(Some(source));
        let new_id = self.alloc_pane_id();
        let session = crate::pty_holder::start_local(kasa_pty::PtyOptions {
            shell: resolve_default_shell(),
            cwd,
            cols,
            rows,
            env: crate::proxy_env(&new_id),
            pane_id: new_id.clone(),
            initial_scrollback: Vec::new(),
        })?;
        self.pump_pty_screens(
            session.screens.clone(),
            new_id.clone(),
            std::sync::Arc::downgrade(&session),
        );
        self.insert_pty(new_id.clone(), session);
        // `before=true` means the new leaf becomes the LEFT/TOP child, so
        // the source ends up on the RIGHT/BOTTOM. We want source on the
        // dropped side → new on the opposite side.
        let (dir, before) = match zone {
            DropZone::Right => (kasa_pty::SplitDir::Horizontal, true),
            DropZone::Left => (kasa_pty::SplitDir::Horizontal, false),
            DropZone::Down => (kasa_pty::SplitDir::Vertical, true),
            DropZone::Up => (kasa_pty::SplitDir::Vertical, false),
            // Center is handled by the caller as a tab merge — splitting
            // would lose the "drop into this pane's tabs" intent.
            DropZone::Center => return Ok(()),
        };
        let inserted = self
            .pty_layout
            .as_mut()
            .map(|t| t.insert_beside(source, dir, before, new_id.clone()))
            .unwrap_or(false);
        if !inserted {
            // Source vanished mid-drag — bail and clean up the spawned shell.
            self.pty.remove(&new_id);
            return Ok(());
        }
        let (win_cols, win_rows) = self.window_cells();
        self.resize_backend(win_cols, win_rows);
        self.publish_pty_layout();
        // Focus the freshly-spawned pane so the user is typing into it.
        self.ws.lock().unwrap().active_pane = Some(new_id);
        self.handoff_ime_to_active_surface();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
        Ok(())
    }
    /// Tab drag dropped onto another pane's BODY. Splits the target pane
    /// in the matching quadrant and makes the moved tab the new leaf — the
    /// dragged shell now lives in its own pane next to `target`. Unifies
    /// the old "drag pane header" semantics into the tab drag so there's
    /// one drop UX.
    pub(crate) fn drop_tab_into_body(&mut self, td: &TabDrag, target: &str, zone: DropZone) {
        if self
            .ensure_user_mutation_target(
                &td.pane,
                crate::internal_room::InternalMutation::Move,
            )
            .is_err()
            || self
                .ensure_user_mutation_target(
                    target,
                    crate::internal_room::InternalMutation::Move,
                )
                .is_err()
        {
            return;
        }
        let (dir, before) = match zone {
            DropZone::Left => (kasa_pty::SplitDir::Horizontal, true),
            DropZone::Right => (kasa_pty::SplitDir::Horizontal, false),
            DropZone::Up => (kasa_pty::SplitDir::Vertical, true),
            DropZone::Down => (kasa_pty::SplitDir::Vertical, false),
            // Caller routes Center to the cross-pane tab-merge path; if it
            // slips through here, abort the split so we don't double-spawn.
            DropZone::Center => return,
        };
        // 거울 방의 배치는 원본 기기가 정한다 — 이쪽 트리만 고치면 다음 배치 동기화가 탭을 원본대로 되붙인다.
        if self.remote_view_of_window(self.active_window).is_some() {
            self.lift_origin_tab(&td.pane, td.from, target, zone);
            return;
        }
        let Some((new_outer, rest)) = self.lift_tab_into_own_pane(&td.pane, td.from) else { return };
        // 첫 탭을 들어냈으면 남은 탭들이 새 번호로 그 자리에 섰다.
        let target = match rest {
            Some(rest) if target == td.pane => rest,
            _ => target.to_string(),
        };
        if let Some(tree) = self.pty_layout.as_mut() {
            if !tree.insert_beside(&target, dir, before, new_outer.clone()) {
                // Target gone — fall back to inserting at the first leaf.
                if let Some(anchor) = tree.leaves().first().map(|s| s.to_string()) {
                    tree.insert_beside(&anchor, dir, before, new_outer.clone());
                }
            }
        } else {
            self.pty_layout = Some(kasa_pty::PtyLayout::single(&new_outer));
        }
        self.handoff_ime_to_active_surface();
        let (cols, rows) = self.window_cells();
        self.resize_backend(cols, rows);
        self.publish_pty_layout();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
    /// `outer` 칸의 `idx` 번째 탭을 들어내 그 탭 하나만 든 새 칸으로 세운다. 트리에는 아직 안 넣는다 —
    /// 어디에 붙일지는 부르는 쪽이 정한다. 돌려주는 것은 새 칸 번호와 남은 탭들이 트리에 선 칸 번호(탭을
    /// 다 들어냈으면 없다). 빈 소스는 트리에서 걷는다(PtySession 은 살아 있다 — 지금 새 칸으로 다시 붙일
    /// 바로 그 셸이다).
    pub(crate) fn lift_tab_into_own_pane(&mut self, outer: &str, idx: usize) -> Option<(String, Option<String>)> {
        let first_names_pane = idx == 0 && self.ws.lock().unwrap().panes.get(outer).is_some_and(|p| {
            p.tabs.len() > 1 && p.tabs[0].pid.as_deref().is_none_or(|pid| pid == outer)
        });
        if first_names_pane {
            return self.lift_first_tab(outer);
        }
        let (moved, src_empty) = {
            let mut ws = self.ws.lock().unwrap();
            let src = ws.panes.get_mut(outer)?;
            if idx >= src.tabs.len() {
                return None;
            }
            let t = src.tabs.remove(idx);
            if idx < src.active_tab && src.active_tab > 0 {
                src.active_tab -= 1;
            }
            if src.active_tab >= src.tabs.len() && !src.tabs.is_empty() {
                src.active_tab = src.tabs.len() - 1;
            }
            src.dirty = true;
            (t, src.tabs.is_empty())
        };
        if src_empty {
            self.ws.lock().unwrap().panes.remove(outer);
            self.collapse_layout_only(outer);
        }
        // 칸 번호와 PTY 번호는 갈라졌지만, 그 pid 가 지금 어디에도 안 쓰이면(방금 비운 소스의 옛
        // 바깥 번호가 보통 그렇다) **그 번호를 그대로 쓴다** — 거울 등록·학생 자리·PTY 가 전부 그
        // 번호에 걸려 있어, 새 번호를 주면 거울이 「PTY 없는 빈 자리」가 되고 자리 배정은 옛 번호
        // 주인으로 둔갑한다(2026-09-18: 거울 방에서 스즈를 탭으로 합쳤다 빼내니 아사히 이름을 달고
        // 보드에서 거울이 아니게 됐다).
        let reusable = moved.pid.clone().filter(|pid| {
            !self.ws.lock().unwrap().panes.contains_key(pid) && self.window_of_pane(pid).is_none()
        });
        let new_outer = reusable.unwrap_or_else(|| self.alloc_pane_id());
        let moved_pid = moved.pid.clone();
        let mut ws = self.ws.lock().unwrap();
        let mut ps = PaneState::default();
        ps.tabs.clear();
        ps.tabs.push(moved);
        ps.active_tab = 0;
        ps.dirty = true;
        ws.panes.insert(new_outer.clone(), ps);
        // 새 leaf 번호는 자기 PTY 가 없다 — 그 이름으로 남은 매핑은 죽은 탭의 찌꺼기라 걷는다.
        // 남겨 두면 이 pane 을 누를 때 `outer_for_pty` 가 옛 바깥으로 접어 클릭 포커스가 통째로 죽는다.
        ws.pid_to_pane.remove(&new_outer);
        if let Some(pid) = moved_pid {
            ws.pid_to_pane.insert(pid, new_outer.clone());
        }
        ws.active_pane = Some(new_outer.clone());
        Some((new_outer, (!src_empty).then(|| outer.to_string())))
    }

    /// 첫 탭의 PTY 번호는 칸 번호와 같다. 그 탭에 새 칸 번호를 주면 칸과 PTY 번호가 엇갈려 원본 목록이 남은
    /// 탭을 들어낸 탭의 탭으로 싣고, 거울·학생 자리가 엉뚱한 칸을 따라간다 — 그래서 들어낸 탭이 칸 번호를
    /// 갖고 나가고, 남은 탭들은 새 첫 탭의 번호로 그 자리에 다시 선다.
    fn lift_first_tab(&mut self, outer: &str) -> Option<(String, Option<String>)> {
        let window = self.window_of_pane(outer)?;
        let next = self.ws.lock().unwrap().panes.get(outer)?.tabs.get(1)?.pid.clone();
        let rest = next.filter(|id| self.leaf_id_free(id)).unwrap_or_else(|| self.alloc_pane_id());
        {
            let mut ws = self.ws.lock().unwrap();
            let src = ws.panes.get_mut(outer)?;
            let mut tabs = std::mem::take(&mut src.tabs);
            let active = src.active_tab;
            src.tabs.push(tabs.remove(0));
            src.active_tab = 0;
            src.tab_first = 0;
            src.tab_last_active = 0;
            src.dirty = true;
            let mut left = PaneState::default();
            left.active_tab = active.saturating_sub(1).min(tabs.len() - 1);
            left.tabs = tabs;
            left.dirty = true;
            ws.panes.insert(rest.clone(), left);
            ws.rebuild_pid_map();
            ws.active_pane = Some(outer.to_string());
        }
        let tree = if window == self.active_window {
            self.pty_layout.as_mut()
        } else {
            self.windows.get_mut(window).and_then(Option::as_mut)
        };
        if let Some(tree) = tree {
            tree.replace_leaf(outer, kasa_pty::PtyLayout::single(rest.clone()));
        }
        Some((outer.to_string(), Some(rest)))
    }

    /// 어느 칸도 어느 방 트리도 안 쓰는 번호인가.
    fn leaf_id_free(&self, id: &str) -> bool {
        !self.ws.lock().unwrap().panes.contains_key(id)
            && (0..self.windows.len()).all(|i| !self.window_leaves(i).iter().any(|leaf| leaf == id))
    }

    /// 소켓 `move`. 드래그(`move_pane`)는 실패해도 화면이 말해 주지만 소켓은 답으로 말해야 한다 —
    /// 탭을 칸으로 보고 옮기면 트리에 그 번호가 없어 아무 일도 없는데 「같은 방에 있다」로 성공이라
    /// 답했고, 거울 칸 옆은 기기 간 이사 길로 빠져 「트리에서 떨어졌다」만 남겼다(2026-10-09).
    /// 그래서 탭·거울을 먼저 가르고, 옮긴 뒤 **실제로 대상의 그 방향에 붙었는지** 재서 돌려준다.
    pub(crate) fn socket_move_pane(&mut self, moving: &str, target: &str, zone: DropZone, tab: bool) -> Result<String, String> {
        if moving == target {
            return Err("자기 자신 옆으로는 못 옮긴다".into());
        }
        let Some(target_window) = self.window_of_pane(target) else { return Err(format!("놓을 자리 {target} 이 없다")) };
        if self.window_of_pane(moving).is_none() {
            return Err(format!("옮길 pane {moving} 이 없다"));
        }
        let mirror = |id: &str| kasa_remote::remote::remote_info(id)
            .or_else(|| kasa_remote::remote::remote_info(&self.leaf_pty_id(&self.outer_of(id))));
        if let Some(info) = mirror(moving) {
            return Err(format!(
                "옮길 칸 {moving} 은 「{}」 기기 칸 {} 의 거울이다 — 그 기기 주소 둘({}@{} 와 대상@{})로 옮겨라",
                info.label, info.remote_id, info.remote_id, info.label, info.label
            ));
        }
        if let Some((label, _)) = self.remote_view_of_window(target_window) {
            return Err(format!("{target} 은 「{label}」 기기 방의 보기 칸이다 — 이 기기 칸은 다른 기기 방으로 못 옮긴다"));
        }
        if let Some(info) = mirror(target) {
            return Err(format!("놓을 칸 {target} 은 「{}」 기기 칸 {} 의 거울이다 — 이 기기 칸은 거울 옆에 못 붙인다", info.label, info.remote_id));
        }
        let outer = self.outer_of(moving);
        let tabs = self.ws.lock().unwrap().panes.get(&outer).map(|p| {
            (p.tabs.len(), p.tabs.iter().position(|t| t.pid.as_deref().unwrap_or(&outer) == moving))
        });
        let moving = match tabs {
            // 여러 탭 중 하나를 고른 것이면 그 탭만 들어내 제 칸 옆에 세운 뒤 옮긴다. 첫 탭은 번호가 칸 번호와
            // 같아 칸 통째 옮기기와 못 가르므로 `tab` 으로 밝힌 것만 들어낸다.
            Some((n, Some(idx))) if n > 1 && (outer != moving || tab) => {
                let (lifted, rest) = self.lift_tab_into_own_pane(&outer, idx)
                    .ok_or_else(|| format!("{moving} 탭을 칸에서 못 들어냈다"))?;
                let stays = rest.unwrap_or_else(|| outer.clone());
                let beside = lifted.clone();
                if !self.edit_layout_of_pane(&stays, |tree| {
                    tree.insert_beside(&stays, kasa_pty::SplitDir::Horizontal, false, beside)
                }) {
                    return Err(format!("{moving} 탭을 들어냈지만 {stays} 옆에 못 세웠다"));
                }
                lifted
            }
            _ => outer,
        };
        // 들어낸 뒤에 접는다 — 첫 탭을 들어내면 남은 탭들의 칸 번호가 바뀐다.
        let target = self.outer_of(target);
        if moving == target {
            return Err("자기 자신 옆으로는 못 옮긴다".into());
        }
        self.move_pane(&moving, &target, zone);
        let landed = self.window_of_pane(&target).and_then(|w| {
            let tree = if w == self.active_window { self.pty_layout.as_ref() } else { self.windows.get(w)?.as_ref() };
            tree.map(|t| leaf_beside(t, &moving, &target, zone))
        });
        if landed == Some(true) {
            Ok(moving)
        } else {
            Err(format!("{moving} 이 {target} 의 {} 에 안 붙었다 — where 로 배치를 확인해라", zone_word(zone)))
        }
    }

    /// 탭 번호를 그 탭을 든 칸 번호로 접는다. 칸 번호면 그대로.
    fn outer_of(&self, id: &str) -> String {
        self.ws.lock().unwrap().outer_for_pty(id).unwrap_or_else(|| id.to_string())
    }

    /// pane 을 통째로 `dst` 의 탭 스트립 안에 넣는다 — 드래그를 헤더/본문 중앙에
    /// 놓았을 때(`DropZone::Center`). 소스의 탭 **전부**가 순서대로 dst 뒤에 붙고
    /// 소스는 레이아웃에서 사라진다. split 과 달리 화면이 더 쪼개지지 않는다.
    ///
    /// `remove_pane` 이 아니라 `collapse_layout_only` 로 걷어내는 게 급소다 —
    /// 옮긴 탭들의 PtySession·이미지 텍스처·마크다운 캐시는 이제 dst 소유인데,
    /// `remove_pane` 은 그것들을 소스 것으로 보고 죽여 버린다(빈 pane 만 남는다).
    ///
    /// 반환값 = 실제로 옮겼는지. 자기 자신·없는 pane·빈 소스면 false.
    pub(crate) fn merge_pane_into_tabs(&mut self, src: &str, dst: &str) -> bool {
        if src == dst
            || self
                .ensure_user_mutation_target(
                    src,
                    crate::internal_room::InternalMutation::Merge,
                )
                .is_err()
            || self
                .ensure_user_mutation_target(
                    dst,
                    crate::internal_room::InternalMutation::Merge,
                )
                .is_err()
        {
            return false;
        }
        let moved: Vec<PaneTab> = {
            let mut ws = self.ws.lock().unwrap();
            if !ws.panes.contains_key(dst) {
                return false;
            }
            let Some(s) = ws.panes.get_mut(src) else {
                return false;
            };
            // 비었는지 **비우기 전에** 본다. 순서가 반대면 빈 소스를 만났을 때
            // 이미 `take` 로 비워 놓고 early return 으로 나가, 탭 없는 껍데기가
            // `ws.panes` 에 남는다 — 그 pane 을 그리는 순간 앱이 죽는다.
            if s.tabs.is_empty() {
                return false;
            }
            std::mem::take(&mut s.tabs)
        };
        {
            let mut ws = self.ws.lock().unwrap();
            // 옮긴 탭들의 pid → dst 재바인딩. 이걸 빼먹으면 앞으로 오는
            // ScreenUpdate 가 사라진 소스로 배달돼 화면이 얼어붙는다.
            for t in &moved {
                if let Some(pid) = t.pid.clone() {
                    ws.pid_to_pane.insert(pid, dst.to_string());
                }
            }
            if let Some(d) = ws.panes.get_mut(dst) {
                // 끌어온 것을 곧바로 보여 준다 — 사용자가 방금 옮긴 pane 이
                // 뒤에 숨어 있으면 "사라졌다"로 읽힌다.
                let first = d.tabs.len();
                d.tabs.extend(moved);
                d.active_tab = first;
                d.dirty = true;
            }
            ws.panes.remove(src);
        }
        self.collapse_layout_only(src);
        self.ws.lock().unwrap().active_pane = Some(dst.to_string());
        self.handoff_ime_to_active_surface();
        let (cols, rows) = self.window_cells();
        self.resize_backend(cols, rows);
        self.publish_pty_layout();
        self.chrome_dirty = true;
        if let Some(w) = &self.window {
            w.request_redraw();
        }
        true
    }
    /// Cross-pane drag aftermath. The source pane lost every tab to dest;
    /// we just need its layout slot gone — *not* the PtySession (now owned
    /// by dest under the same pid key) or the image / markdown caches the
    /// moved tabs depend on. Picks a survivor focus exactly like
    /// `remove_pane` so the chrome doesn't blink to "no active".
    pub(crate) fn collapse_layout_only(&mut self, target: &str) {
        let leaves: Vec<String> = match self.pty_layout.as_ref() {
            Some(t) => t.leaves().iter().map(|s| s.to_string()).collect(),
            None => return,
        };
        let was_active = self
            .ws
            .lock()
            .unwrap()
            .active_pane
            .as_deref()
            .map(|a| a == target)
            .unwrap_or(false);
        let next_focus: Option<String> = if was_active && leaves.len() > 1 {
            let cur_idx = leaves.iter().position(|l| l == target).unwrap_or(0);
            Some(if cur_idx + 1 < leaves.len() {
                leaves[cur_idx + 1].clone()
            } else {
                leaves[cur_idx - 1].clone()
            })
        } else {
            None
        };
        if leaves.len() > 1 {
            if let Some(tree) = self.pty_layout.as_mut() {
                tree.remove_leaf(target);
            }
            self.rebento_window(self.active_window, &[], None);
        } else {
            self.pty_layout = None;
        }
        {
            let mut ws = self.ws.lock().unwrap();
            ws.panes.remove(target);
            ws.rebuild_pid_map();
            if was_active && next_focus.is_some() {
                ws.active_pane = next_focus;
            }
            for pane in ws.panes.values_mut() {
                pane.dirty = true;
            }
        }
        if was_active {
            self.handoff_ime_to_active_surface();
        }
        self.chrome_dirty = true;
        let (cols, rows) = self.window_cells();
        self.resize_backend(cols, rows);
        self.publish_pty_layout();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
    /// Drop the closed pane's collab markers. A stale /tmp/kasaterm-bound-_N
    /// can pass a dead session off as live when the pane number is reused
    /// within the same socket generation — the recovery guard's inode-
    /// generation check can't see that case, so deleting at close time is
    /// the root fix. character-/god-nudged-(레거시) markers likewise leak a roster
    /// slot and re-arm a suppressed nudge.
    ///
    /// `character-<N>` 는 **이 pane 의 방(cwd slug)에서만** 지운다 — pane 번호는 방 간
    /// 유니크가 아니다(윈도우마다 %1 재사용). 모든 방을 쓸면 다른 방의 *살아있는* 같은
    /// 번호 pane 의 캐릭터 마커까지 삭제돼, board 가 char=None 으로 떠 프사가 사라지고
    /// 그 캐릭터가 "미사용"으로 재배정됐다(사용자: 캐릭터 주입 안 됨). cwd 를 모르면(캐시
    /// 미스) 폴백으로 전체를 쓴다 — 닫힌 pane 마커가 새는 것보단 낫다.
    pub(crate) fn cleanup_collab_markers(target: &str, cwd: Option<&std::path::Path>) {
        // %3 → _3, mirroring the shell hooks' ${ID//[^A-Za-z0-9]/_}.
        let safe: String = target
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let _ = std::fs::remove_file(kasa_socket::bound_marker_path(&safe));
        let num = target.trim_start_matches('%');
        let slug = cwd.map(kasa_characters::character::mode_slug);
        if let Ok(rooms) = std::fs::read_dir(kasa_socket::collab_root()) {
            for room in rooms.flatten() {
                // slug 를 알면 그 cwd 의 방(정확히 그 slug, 또는 __room_<id> 변형)만.
                if let Some(s) = &slug {
                    let name = room.file_name();
                    let Some(rn) = name.to_str() else { continue };
                    if rn != s.as_str() && !rn.starts_with(&format!("{s}__room_")) {
                        continue;
                    }
                }
                let p = room.path();
                let _ = std::fs::remove_file(p.join(format!("character-{num}")));
                let _ = std::fs::remove_file(p.join(format!("god-nudged-{target}")));
            }
        }
        if !crate::verification_run() { Self::archive_roster_pane(target); }
    }
    /// Mark a closed pane's roster entries `archived=true` (munder 차용, ②a) so
    /// `roster_recovery` stops offering a deliberately-closed worker for resume.
    /// Sweeps every cwd roster file (pane numbers are unique across rooms) and
    /// uses the same `.lock` flock discipline as the bind hook's Python RMW —
    /// so we reuse that exact path by shelling out (best-effort, detached: close
    /// is interactive and rare, and archiving is advisory). A resume re-binds
    /// the pane fresh, which drops `archived` again (④).
    fn archive_roster_pane(target: &str) {
        // lite 는 명부가 없다 — 보관할 것도, 띄울 python 도 없다.
        if crate::lite_mode() {
            return;
        }
        const SCRIPT: &str = r#"
import sys, os, json, glob
try:
    import fcntl
except ImportError:
    fcntl = None
pane = sys.argv[1]
d = os.path.expanduser('~/.config/kasaterm/agent-roster')
for p in glob.glob(os.path.join(d, '*.json')):
    lf = open(p + '.lock', 'w')
    if fcntl is not None:
        fcntl.flock(lf.fileno(), fcntl.LOCK_EX)
    try:
        try:
            roster = json.load(open(p))
            if not isinstance(roster, dict):
                continue
        except Exception:
            continue
        v = roster.get(pane)
        if not isinstance(v, dict) or v.get('archived'):
            continue
        v['archived'] = True
        tmp = p + '.tmp'
        json.dump(roster, open(tmp, 'w'), ensure_ascii=False)
        os.replace(tmp, p)
    finally:
        if fcntl is not None:
            fcntl.flock(lf.fileno(), fcntl.LOCK_UN)
        lf.close()
"#;
        let Some(py) = crate::python3_program() else {
            return;
        };
        let child = crate::proc::command(py)
            .arg("-X")
            .arg("utf8")
            .arg("-c")
            .arg(SCRIPT)
            .arg(target)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        // 거두지 않으면 닫은 pane 마다 python 좀비가 앱이 끝날 때까지 남는다(실측).
        // GUI 스레드는 기다리지 않는다 — 딴 스레드가 wait 만 한다.
        if let Ok(mut child) = child {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
    }
    /// stash 트리(Option 슬롯)에서 leaf 하나 제거. 마지막 leaf 면 트리째 비운다
    /// (`None`). 제거했으면 true.
    fn remove_stashed_leaf(slot: &mut Option<kasa_pty::PtyLayout>, target: &str) -> bool {
        let Some(tree) = slot.as_mut() else {
            return false;
        };
        let ls = tree.leaves();
        if !ls.iter().any(|l| *l == target) {
            return false;
        }
        if ls.len() > 1 {
            tree.remove_leaf(target);
        } else {
            *slot = None;
        }
        true
    }

    /// `remove_stashed_leaf` 의 읽기 전용 짝 — 이 슬롯이 그 leaf 를 담고 있는지.
    fn stashed_leaf_exists(slot: Option<&kasa_pty::PtyLayout>, target: &str) -> bool {
        slot
            .map(|t| t.leaves().iter().any(|l| *l == target))
            .unwrap_or(false)
    }

    /// PTY 가 이미 없는 pane 이 아직 어느 트리엔가 leaf 로 남아 있는지 — 남아 있으면
    /// 그 자리는 그릴 것이 없는 유령 pane 이다. 활성 창만 봐서는 안 된다: 다른
    /// 윈도우로 전환해 둔 pane 은 stash 슬롯에 있고, 백그라운드 세션은 자기 트리를
    /// 따로 쥔다. 실제로 빈 칸이 남은 자리가 활성 창이 아니라 **다른 윈도우**였다.
    pub(crate) fn leaf_lingers_anywhere(&self, target: &str) -> bool {
        if Self::stashed_leaf_exists(self.pty_layout.as_ref(), target) {
            return true;
        }
        if self
            .windows
            .iter()
            .any(|w| Self::stashed_leaf_exists(w.as_ref(), target))
        {
            return true;
        }
        self.sessions.iter().flatten().any(|s| {
            Self::stashed_leaf_exists(s.pty_layout.as_ref(), target)
                || s.windows
                    .iter()
                    .any(|w| Self::stashed_leaf_exists(w.as_ref(), target))
        })
    }

    /// active 트리 밖(현재 세션의 stash 윈도우 + 백그라운드 세션들)에서 pane 을
    /// 걷어낸다 — CLI close 가 다른 윈도우/세션 pane 을 겨눌 때 유령 leaf(빈
    /// pane)가 남는 것 방지. 마지막 leaf 로 윈도우가 비면 그 윈도우도 닫는다.
    fn remove_pane_stashed(&mut self, target: &str) {
        let mut emptied_win: Option<usize> = None;
        let mut shrunk: Vec<usize> = Vec::new();
        for (i, slot) in self.windows.iter_mut().enumerate() {
            if Self::remove_stashed_leaf(slot, target) {
                if slot.is_none() {
                    emptied_win = Some(i);
                } else {
                    shrunk.push(i);
                }
            }
        }
        // 활성 방의 슬롯은 옛 사본일 수 있다 — 그 방은 `pty_layout` 쪽이 이미 다시 짰다.
        let active = self.active_window;
        for i in shrunk.into_iter().filter(|&i| i != active) {
            self.rebento_window(i, &[], None);
        }
        if let Some(i) = emptied_win {
            // close_window 가 인덱스·탭 스트립 보정까지 처리. 마지막 윈도우면
            // bail 하니 빈 슬롯이 잠시 남을 뿐 상태는 안 깨진다.
            let _ = self.close_window(i);
        }
        for sess in self.sessions.iter_mut().flatten() {
            if sess.pty.remove(target).is_some() {
                kasa_collab::surface_keys::remove(target);
            }
            if let Ok(mut ws) = sess.ws.lock() {
                if let Some(pane) = ws.panes.remove(target) {
                    kasa_collab::surface_keys::remove(target);
                    for pid in pane.tabs.iter().filter_map(|tab| tab.pid.as_deref()) {
                        if !sess.pty.contains_key(pid) {
                            kasa_collab::surface_keys::remove(pid);
                        }
                    }
                }
                ws.rebuild_pid_map();
            }
            Self::remove_stashed_leaf(&mut sess.pty_layout, target);
            let mut emptied: Option<usize> = None;
            for (i, slot) in sess.windows.iter_mut().enumerate() {
                if Self::remove_stashed_leaf(slot, target) && slot.is_none() {
                    emptied = Some(i);
                }
            }
            // 백그라운드 세션엔 close_window 를 못 쓴다(&mut self 라이브 필드
            // 전제) — 빈 윈도우 슬롯 제거와 active_window 보정만 직접.
            if let Some(i) = emptied {
                if i != sess.active_window && sess.windows.len() > 1 {
                    sess.windows.remove(i);
                    if sess.active_window > i {
                        sess.active_window -= 1;
                    }
                }
            }
        }
    }

    /// Internal: drop a pane regardless of whether it's the active one.
    /// Used by both `close_pane` (Cmd+W / header ×) and `reap_dead_panes`
    /// (shell exit). Picks a survivor focus when removing the focused
    /// pane.
    /// pane 이 쥐고 있던 자원을 놓는다 — PTY(**여기서 셸과 claude 가 죽는다**)·보조
    /// 탭 셸·협업 마커·GPU 텍스처·마크다운 캐시·화면 상태. 트리는 건드리지 않으므로
    /// 트리에서 이미 빠진 pane(숨긴 것)에도 그대로 쓴다.
    pub(crate) fn drop_pane_resources(&mut self, target: &str) {
        self.notify_source_closed(target);
        let closed_cwd = self.pane_cwd_cache.get(target).cloned();
        // `Arc<PtySession>` 의 마지막 주인을 놓는 지점 — 이 한 줄이 프로세스의 생사다.
        // 칸 번호와 같은 이름의 PTY 가 **다른 칸**의 탭에 살면 그건 이 칸 것이 아니다 — 놓지 않는다.
        let hosted_elsewhere = self.ws.lock().unwrap().outer_for_pty(target).is_some_and(|o| o != target);
        if !hosted_elsewhere {
            self.agent_identity_replays.remove(target);
            self.pty.remove(target);
            kasa_collab::surface_keys::remove(target);
        }
        Self::cleanup_collab_markers(target, closed_cwd.as_deref());
        // Free the GPU texture if this was an image pane (no-op otherwise).
        if let Some(g) = self.gpu.as_mut() {
            g.drop_image(target);
        }
        self.md_content_h.remove(target);
        self.md_block_ys.remove(target);
        self.md_scroll_anchor.remove(target);
        // Drop secondary-tab ptys hosted by this pane and prune the reverse
        // map. Without this, an in-pane tab's shell would linger past its
        // container pane and `find_tab_by_pty` would point at a dead outer.
        let secondary_pids: Vec<String> = {
            let ws = self.ws.lock().unwrap();
            ws.pid_to_pane
                .iter()
                .filter_map(|(pid, outer)| (outer == target).then(|| pid.clone()))
                .collect()
        };
        for pid in &secondary_pids {
            self.agent_identity_replays.remove(pid);
            self.pty.remove(pid);
            kasa_collab::surface_keys::remove(pid);
        }
        {
            let mut ws = self.ws.lock().unwrap();
            ws.panes.remove(target);
            ws.rebuild_pid_map();
        }
        // 자원을 놓았는데 트리에 leaf 가 남으면 그 자리는 **도달 불가능한 검은
        // 사각형**이 된다 — 셸도 그리드도 없어 클릭할 것이 없고, 사용자가 치울
        // 방법조차 없다. 어느 죽음 경로로 왔든 자원을 놓는 지점은 여기 하나이므로,
        // 유령이 태어날 수 있는 자리도 여기 하나다.
        self.collapse_orphan_leaf(target);
    }

    /// 자원이 이미 없는 leaf 를 **트리에서만** 걷는다. `remove_pane` 과 달리 자원을
    /// 안 건드리므로 `drop_pane_resources` 안에서 불러도 재귀가 나지 않는다.
    fn collapse_orphan_leaf(&mut self, target: &str) {
        let (has_grid, needs_pty) = {
            let ws = self.ws.lock().unwrap();
            (
                pane_shows_anything(&ws, target),
                self.grid_needs_pty(&ws, target),
            )
        };
        if !leaf_is_orphan(self.pty.contains_key(target), has_grid, needs_pty) {
            return;
        }
        let in_active = self
            .pty_layout
            .as_ref()
            .is_some_and(|t| t.leaves().iter().any(|l| *l == target));
        if in_active {
            self.collapse_layout_only(target);
        } else if self.leaf_lingers_anywhere(target) {
            self.remove_pane_stashed(target);
        }
    }

    /// Ordinary close blocks input, requests cancellation and retains the PTY
    /// for ten seconds of undo. Afterwards only the recovery record remains.
    pub(crate) fn hide_pane(&mut self, target: &str) {
        // 라이트는 되살리기 유예가 없다 — 닫는 즉시 PTY 를 놓아 다음 셸이 그 tty
        // 번호를 바로 받는다(「닫자마자 다른 거 열면 바로 초기화되게」).
        if self.lite {
            self.remove_pane(target);
            return;
        }
        self.tuck_pane(target, false);
    }

    /// 사이드바 「pane 숨기기」 — 닫기와 같은 자리에 넣되 **절대 정리하지 않는다.**
    ///
    /// 닫기(`hide_pane`)는 10초 유예 뒤 프로세스를 놓는다. 그런데
    /// 숨기기는 *작업이 도는 중에* 화면에서만 치우는 것이라(2026-08-11 지시), 돌아왔을
    /// 때 대화가 끊겨 있으면 쓸모가 없다. 그래서 같은 스택에 `stashed` 로 넣고 두 정리
    /// 루프가 건너뛰게 한다.
    pub(crate) fn stash_pane(&mut self, target: &str) {
        self.tuck_pane(target, true);
    }

    fn tuck_pane(&mut self, target: &str, stashed: bool) {
        let in_active = self
            .pty_layout
            .as_ref()
            .is_some_and(|t| t.leaves().iter().any(|l| *l == target));
        if !in_active {
            let Some(window) = self.window_of_pane(target) else { return };
            self.record_closed_pane(target, true, stashed, stashed.then_some(crate::session::RetainedBy::User));
            if !stashed { self.close_grace_input(target, true); }
            self.notify_source_closed(target);
            self.cancel_restore_pane(target);
            if let Some(tree) = self.windows.get_mut(window).and_then(Option::as_mut) {
                if tree.leaves().len() > 1 { tree.remove_leaf(target); }
                else { self.windows[window] = None; }
            }
            self.pane_opener.remove(target);
            self.rebento_window(window, &[], None);
            self.publish_pty_layout();
            self.session_touched = true;
            self.chrome_dirty = true;
            return;
        }
        self.record_closed_pane(target, true, stashed, stashed.then_some(crate::session::RetainedBy::User));
        if !stashed { self.close_grace_input(target, true); }
        self.notify_source_closed(target);
        self.cancel_restore_pane(target);
        let was_active = self
            .ws
            .lock()
            .unwrap()
            .active_pane
            .as_deref()
            .map(|a| a == target)
            .unwrap_or(false);
        let leaves: Vec<String> = self
            .pty_layout
            .as_ref()
            .map(|t| t.leaves().iter().map(|s| s.to_string()).collect())
            .unwrap_or_default();
        let next_focus: Option<String> = if was_active && leaves.len() > 1 {
            let i = leaves.iter().position(|l| l == target).unwrap_or(0);
            Some(leaves[if i + 1 < leaves.len() { i + 1 } else { i - 1 }].clone())
        } else {
            None
        };
        if leaves.len() > 1 {
            if let Some(tree) = self.pty_layout.as_mut() {
                tree.remove_leaf(target);
            }
            self.pane_opener.remove(target);
            self.rebento_window(self.active_window, &[], None);
        } else {
            self.pty_layout = None;
        }
        {
            let mut ws = self.ws.lock().unwrap();
            if was_active {
                ws.active_pane = next_focus;
            }
            for pane in ws.panes.values_mut() {
                pane.dirty = true;
            }
        }
        if was_active {
            self.handoff_ime_to_active_surface();
        }
        self.session_touched = true;
        self.chrome_dirty = true;
        self.prune_zoom();
        let (cols, rows) = self.window_cells();
        self.resize_backend(cols, rows);
        self.publish_pty_layout();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// 숨겨 둔 pane 을 정말 끈다 — 트리 밖이라 레이아웃 조작이 필요 없고, 자원만
    /// 놓으면 된다. `remove_pane` 을 쓰면 되살리기 기록이 한 번 더 쌓인다.
    pub(crate) fn kill_hidden_pane(&mut self, target: &str) {
        // 트리에 아직 leaf 가 있으면 그건 **숨긴 pane 이 아니다** — 화면에 떠 있는
        // 남의 pane 이고, 이 호출은 같은 번호를 물려받은 낡은 레코드에서 왔다.
        // 그대로 진행하면 그 pane 의 셸과 claude 를 끄면서 트리는 안 걷어, 클릭도
        // 안 되는 검은 사각형만 남는다. 번호 재사용은 `used_pane_ids` 가 이미
        // 막지만, 앱을 껐다 켜 레코드만 복원된 자리 같은 틈은 여기서 닫는다.
        if self.leaf_lingers_anywhere(target) {
            return;
        }
        // 원격 pane 의 「진짜 끄기」(되살리기 목록에서 지우기) — 원격 셸도 함께.
        // 위 lingers 가드 **뒤**여야 한다: 낡은 레코드가 살아 있는 pane 번호를
        // 가리킬 때 그 pane 의 원격 셸을 죽이면 안 된다.
        kasa_remote::remote::kill_remote(target);
        self.drop_pane_resources(target);
        self.chrome_dirty = true;
    }

    fn close_owned_remote_surface(&mut self, target: &str) {
        // `to` 로 저쪽 창에 세운 자리는 그 pane 까지 함께 걷는다 — ssh 를 끊으면
        // 저쪽 셸도 끝나듯이. 이사·종료 알림의 뒷정리(`remote_keep`)만 예외다.
        // kill_remote 는 우리 링크만 끊고 GUI pane 은 저쪽 앱이 Arc 를 쥐어 안 죽는다.
        // HTTP 라 GUI 스레드 밖에서 — 저쪽이 안 닿으면 10초를 여기서 멈추게 된다.
        if let Some(info) = kasa_remote::remote::remote_info(target) {
            if info.owned && info.remote_id.starts_with('%') && !self.remote_keep.remove(target) {
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    cleanup_new_remote_shell(&info.base, &info.remote_id, &proxy);
                });
            }
        }
    }

    pub(crate) fn remove_pane(&mut self, target: &str) {
        self.close_owned_remote_surface(target);
        // 원격 pane 이면 원격 셸까지 죽인다 — 여기는 「진짜 끄기」 경로다.
        // detach(앱 종료·재시작)는 이 함수를 안 타고 Arc drop 만으로 끝난다.
        kasa_remote::remote::kill_remote(target);
        // 숨겨 둔(alive) 레코드가 이 번호를 물고 있으면 먼저 걷는다 — 지금 이 PTY 가
        // 죽으므로 그 손잡이는 재부착할 것이 없는 거짓이 된다. 되살리기 재료는 바로
        // 아래에서 alive=false 로 새로 적으니 잃지 않는다.
        self.drop_live_closed_records(target);
        // 사라지기 전에 되살릴 재료를 챙긴다(⌘⇧T). 여기가 "정말 죽는" 경로의 길목이라
        // 한 줄이면 충분하다 — 셸이 스스로 끝난 pane(`reap_dead_panes`)도 지나므로,
        // 실수로 exit 한 학생도 되돌릴 수 있다. 다만 그건 프로세스가 이미 없으니
        // 되살리기가 재부착이 아니라 레코드로 새로 띄우는 쪽이다(`alive=false`).
        self.record_closed_pane(target, false, false, None);
        let was_active = self
            .ws
            .lock()
            .unwrap()
            .active_pane
            .as_deref()
            .map(|a| a == target)
            .unwrap_or(false);
        let leaves: Vec<String> = match self.pty_layout.as_ref() {
            Some(t) => t.leaves().iter().map(|s| s.to_string()).collect(),
            None => {
                // active 트리가 없어도(단일 pane 폴백) stash 쪽 유령은 걷어낸다.
                self.remove_pane_stashed(target);
                return;
            }
        };
        // CLI close 는 stash 된 윈도우·백그라운드 세션의 pane 도 겨눈다 — 그때
        // active 트리를 조작하면 (a) 유령 leaf 가 그쪽 트리에 남아 빈 pane 으로
        // 렌더되고 (b) active 가 단일 pane 이면 멀쩡한 트리를 통째 드랍한다.
        let in_active = leaves.iter().any(|l| l == target);
        if !in_active {
            self.remove_pane_stashed(target);
        }
        let next_focus: Option<String> = if was_active && in_active && leaves.len() > 1 {
            let cur_idx = leaves.iter().position(|l| l == target).unwrap_or(0);
            if cur_idx + 1 < leaves.len() {
                Some(leaves[cur_idx + 1].clone())
            } else {
                Some(leaves[cur_idx - 1].clone())
            }
        } else {
            None
        };
        self.pane_opener.remove(target);
        if in_active {
            if leaves.len() > 1 {
                if let Some(tree) = self.pty_layout.as_mut() {
                    tree.remove_leaf(target);
                }
                self.rebento_window(self.active_window, &[], None);
            } else {
                // Last leaf — drop the tree entirely so single-pane
                // fallback re-engages if a future split repopulates it.
                self.pty_layout = None;
            }
        }
        self.drop_pane_resources(target);
        {
            let mut ws = self.ws.lock().unwrap();
            if was_active {
                ws.active_pane = next_focus;
            }
            // Layout shrank — every survivor needs a repaint, else the render
            // loop sees pane.dirty=false and skips the GPU pass, leaving the
            // closed pane's slot blank until the next dirty signal.
            for pane in ws.panes.values_mut() {
                pane.dirty = true;
            }
        }
        if was_active {
            self.handoff_ime_to_active_surface();
        }
        self.chrome_dirty = true;
        self.prune_zoom();
        let (cols, rows) = self.window_cells();
        self.resize_backend(cols, rows);
        self.publish_pty_layout();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
    // EOF and remote close notifications name a PTY, which may live in a tab rather
    // than a layout leaf. Removing only the leaf leaves that tab and its PTY alive.
    pub(crate) fn remove_finished_surface(&mut self, pid: &str) {
        let (tab_slot, replaced_cell) = {
            let mut ws = self.ws.lock().unwrap();
            name_own_tab(&mut ws, pid);
            let slot = finished_tab_slot(&ws, pid);
            let replaced = !self.pty.contains_key(pid) && ws.panes.get(pid).is_some_and(|p| {
                !p.tabs.is_empty() && p.tabs.iter().all(|t| t.pid.as_deref() != Some(pid))
            });
            (slot, replaced)
        };
        if let Some((outer, idx)) = tab_slot {
            self.close_tab(&outer, idx);
        } else if !replaced_cell {
            let room = self.last_pane_room(pid);
            if room.is_some() && self.pane_options.last_tab == crate::pane_options::LastTab::KeepRoom {
                let _ = self.split_beside(pid, kasa_pty::SplitDir::Horizontal, false);
            }
            self.remove_pane(pid);
            if let Some(room) = room.filter(|_| self.should_close_last_tab_room()) {
                let _ = self.close_window(room);
            }
        }
    }

    fn last_pane_room(&self, pid: &str) -> Option<usize> {
        self.window_of_pane(pid).filter(|&i| {
            self.internal_room_kind_at(i).is_none()
                && self.remote_view_of_window(i).is_none()
                && self.window_leaves(i).len() == 1
        })
    }

    fn should_close_last_tab_room(&self) -> bool {
        self.pane_options.last_tab == crate::pane_options::LastTab::CloseRoom && self.user_room_count() > 1
    }

    /// Close `pid`'s pane: remove it from the BSP tree and drop its PTY.
    /// Shared by Cmd+W and the header × button. When `pid` is the window's
    /// last pane we don't leave an empty window — we spawn a fresh shell in
    /// its place (사용자: web workspace 종료 버튼으로 마지막 claude pane 을 닫으면 빈 창이
    /// 되어 안 닫히던 것 → 새 tty 셸로 교체). Otherwise just remove it.
    pub(crate) fn close_pane(&mut self, pid: &str) {
        if self.tmux.is_some() {
            return;
        }
        // 보조 탭 pid(`surface.new_tab` 이 준 id)는 탭 닫기 경로로 — pane 경로는
        // 트리·stash 만 보므로 PTY 는 죽여도 바깥 pane 의 tabs 항목이 남아, 죽은
        // 셸을 문 유령 탭이 탭바에 계속 떠 있었다(dismiss 로 탭 학생을 걷을 때).
        let tab_slot = self.ws.lock().unwrap().secondary_tab_slot(pid);
        if let Some((outer, idx)) = tab_slot {
            self.close_tab(&outer, idx);
            self.chrome_dirty = true;
            if let Some(w) = &self.window {
                w.request_redraw();
            }
            return;
        }
        if let Some(room) = self.last_pane_room(pid).filter(|_| self.should_close_last_tab_room()) {
            self.hide_pane(pid);
            let _ = self.close_window(room);
            return;
        }
        // stash 윈도우·백그라운드 세션 pane(CLI close)은 active 트리와 무관 —
        // 아래 "마지막 pane 대체 셸 스폰" 분기를 타면 active 윈도우에 불필요한
        // 새 셸이 생긴다. remove_pane 이 stash 쪽 정리까지 맡는다.
        let in_active = self
            .pty_layout
            .as_ref()
            .is_some_and(|t| t.leaves().iter().any(|l| *l == pid));
        if !in_active {
            if let Some(window) = self.window_of_pane(pid) {
                let last = self.windows.get(window).and_then(Option::as_ref).is_some_and(|tree| tree.leaves().len() == 1);
                if last && self.split_beside(pid, kasa_pty::SplitDir::Horizontal, false).is_err() { return; }
                self.hide_pane(pid);
            } else {
                self.cancel_restore_pane(pid);
                self.remove_pane(pid);
            }
            return;
        }
        let leaves = self.pty_layout.as_ref().map_or(0, |t| t.leaves().len());
        if leaves <= 1 {
            // split a fresh shell next to it, then hide the original — the new
            // shell takes over the whole window. 원본은 죽지 않고 백그라운드로
            // 물러날 뿐이라 ⌘⇧T 로 그대로 데려올 수 있다.
            if let Ok(new_id) = self.split_active_pane_focused(kasa_pty::SplitDir::Horizontal) {
                if !new_id.is_empty() && new_id != pid {
                    self.hide_pane(pid);
                }
            }
            return;
        }
        self.hide_pane(pid);
    }
    /// Cmd+W: close the active *tab*. A pane with several tabs drops only the
    /// focused one — the rest stay alive (the "Cmd+W killed every bound tab /
    /// my claude pane" bug). Routes through `confirm_or_close_tab`, which both
    /// decides tab-vs-pane (last tab → pane, no-op on a single-pane window) and
    /// raises the "close while a job is running?" modal when needed.
    /// ⌘W 와 Lua `tab.close`: 공유방이면 그 방을, 아니면 칸의 탭을 닫는다.
    pub(crate) fn close_focused_tab(&mut self) {
        match self.internal_room_kind_at(self.active_window) {
            Some(crate::internal_room::InternalRoomKind::SharedRooms) => {
                self.close_shared_room_view();
            }
            None => self.close_active_tab(),
        }
    }

    pub(crate) fn close_active_tab(&mut self) {
        let (pane, idx) = {
            let ws = self.ws.lock().unwrap();
            let Some(id) = ws.active_pane.clone() else {
                return;
            };
            let idx = ws.panes.get(&id).map(|p| p.active_tab).unwrap_or(0);
            (id, idx)
        };
        self.confirm_or_close_tab(&pane, idx);
    }
    /// Cycle focus to the previous (delta=-1) or next (delta=+1) pane
    /// in document order. No-op when there's only one pane.
    /// N번째 pane 으로 바로 점프(Ctrl+1..9). 순서는 `cycle_focus` 와 같은 문서
    /// 순서다 — 두 손이 다른 순서를 세면 「⌘] 로 두 번 = Ctrl+3」이 안 맞아
    /// 어느 쪽도 못 믿게 된다. 범위 밖 번호는 조용히 무시(마지막으로 접지 않는다 —
    /// 4번을 눌렀는데 3번으로 가면 오타가 이동으로 굳는다).
    pub(crate) fn focus_pane_at(&mut self, idx: usize) {
        let Some(tree) = self.pty_layout.as_ref() else {
            return;
        };
        let leaves: Vec<String> = tree.leaves().iter().map(|s| s.to_string()).collect();
        let Some(target) = leaves.get(idx) else {
            return;
        };
        if self.ws.lock().unwrap().active_pane.as_deref() == Some(target.as_str()) {
            return;
        }
        self.focus_pane(target);
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
    pub(crate) fn cycle_focus(&mut self, delta: i32) {
        let Some(tree) = self.pty_layout.as_ref() else {
            return;
        };
        let leaves: Vec<String> = tree.leaves().iter().map(|s| s.to_string()).collect();
        if leaves.len() < 2 {
            return;
        }
        let cur_idx = self
            .ws
            .lock()
            .unwrap()
            .active_pane
            .as_deref()
            .and_then(|id| leaves.iter().position(|l| l == id))
            .unwrap_or(0);
        let n = leaves.len() as i32;
        let new_idx = ((cur_idx as i32 + delta).rem_euclid(n)) as usize;
        let new_active = leaves[new_idx].clone();
        self.focus_pane(&new_active);
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
    /// Pane whose rectangle lies immediately in `dir` of the active pane
    /// and overlaps it on the perpendicular axis. Picks the nearest by
    /// centre distance so a tall neighbour split into several panes still
    /// resolves to the one the user is pointing at. None when there is no
    /// pane on that side.
    pub(crate) fn adjacent_pane(&self, dir: FocusDir) -> Option<String> {
        let tree = self.pty_layout.as_ref()?;
        let (cols, rows) = self.window_cells();
        let rects = tree.leaf_rects(cols, rows);
        if rects.len() < 2 {
            return None;
        }
        let active = self.ws.lock().unwrap().active_pane.clone()?;
        let cur = rects.iter().find(|(id, ..)| id == &active)?;
        let (cx, cy, cw, ch) = (cur.1 as f32, cur.2 as f32, cur.3 as f32, cur.4 as f32);
        let (acx, acy) = (cx + cw / 2.0, cy + ch / 2.0);
        let mut best: Option<(String, f32)> = None;
        for (id, x, y, w, h) in &rects {
            if id == &active {
                continue;
            }
            let (x, y, w, h) = (*x as f32, *y as f32, *w as f32, *h as f32);
            let overlap_y = y < cy + ch && y + h > cy;
            let overlap_x = x < cx + cw && x + w > cx;
            let ok = match dir {
                FocusDir::Left => x + w <= cx + 1.0 && overlap_y,
                FocusDir::Right => x >= cx + cw - 1.0 && overlap_y,
                FocusDir::Up => y + h <= cy + 1.0 && overlap_x,
                FocusDir::Down => y >= cy + ch - 1.0 && overlap_x,
            };
            if !ok {
                continue;
            }
            let dist = (x + w / 2.0 - acx).abs() + (y + h / 2.0 - acy).abs();
            if best.as_ref().is_none_or(|(_, d)| dist < *d) {
                best = Some((id.clone(), dist));
            }
        }
        best.map(|(id, _)| id)
    }
    /// Move keyboard focus to the adjacent pane in `dir`.
    pub(crate) fn focus_dir(&mut self, dir: FocusDir) {
        if let Some(id) = self.adjacent_pane(dir) {
            self.focus_pane(&id);
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
    }
    /// Swap the active pane with its neighbour in `dir`. The BSP tree
    /// exchanges the two leaves' ids, so each pane's content moves into
    /// the other's slot while the PTYs stay put; focus rides along with
    /// the active id into its new position.
    pub(crate) fn swap_dir(&mut self, dir: FocusDir) {
        let Some(active) = self.ws.lock().unwrap().active_pane.clone() else {
            return;
        };
        let Some(target) = self.adjacent_pane(dir) else {
            return;
        };
        if let Some(tree) = self.pty_layout.as_mut() {
            tree.swap_leaves(&active, &target);
        }
        let (cols, rows) = self.window_cells();
        self.resize_backend(cols, rows);
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
    /// Pane whose header band contains the cursor (logical px), or None.
    /// Headers only exist when the workspace is split.
    ///
    /// 띠 높이는 그 pane 이 실제로 그린 `header_px()` 다. 헤더 없는 터미널 pane 은 그 자리에
    /// 격자 첫 줄이 그려진다 — 띠를 걷은 뒤(07-12)에도 34px 를 헤더로 잡아, 오른쪽에 붙은
    /// Claude Code 옆 창의 둘째 줄 단추를 누르면 pane 옮기기 누름이 되어 TUI 에 안 갔다
    /// (2026-10-06 「마우스로 눌러도 안 바뀌어」).
    pub(crate) fn header_at_px(&self, x: f32, y: f32) -> Option<String> {
        let (cols, rows) = self.window_cells();
        let rects = self.effective_leaf_rects(cols, rows);
        // A zoomed pane is a single rect but still has a header (to un-zoom),
        // so only bail on a lone pane when nothing is zoomed.
        if rects.len() <= 1 && self.live_zoom().is_none() {
            return None;
        }
        let pad = WINDOW_PADDING + self.effective_sidebar_w();
        let ws = self.ws.lock().unwrap();
        let bands = rects.into_iter().map(|(id, cx, cy, cw, _ch)| {
            let band = ws.panes.get(&id).map_or(0.0, |pane| pane.header_px());
            let left = pad + cx as f32 * self.cell.w;
            (id, left, TITLE_HEIGHT + cy as f32 * self.cell.h, cw as f32 * self.cell.w, band)
        });
        header_band_hit(bands, x, y)
    }
    /// Pane + edge the cursor is over, for header drag-and-drop. The zone
    /// is the dominant axis from the pane box centre, so the cursor always
    /// resolves to one of the four edges. None when off every pane.
    pub(crate) fn drop_target_at(&self, x: f32, y: f32) -> Option<(String, DropZone)> {
        let tree = self.pty_layout.as_ref()?;
        let leaves_count = tree.leaves().len();
        let (cols, rows) = self.window_cells();
        let rects = self.effective_leaf_rects(cols, rows);
        self.drop_zone_in_rects(&rects, leaves_count, x, y)
    }
    /// Geometry core of `drop_target_at`, split out so a live drag can hit-test
    /// against an arbitrary tree's rects (e.g. the base tree with the carried
    /// pane removed) instead of the current `pty_layout`. `leaves_count` drives
    /// the header band (single-leaf panes have none).
    pub(crate) fn drop_zone_in_rects(
        &self,
        rects: &[(String, u16, u16, u16, u16)],
        leaves_count: usize,
        x: f32,
        y: f32,
    ) -> Option<(String, DropZone)> {
        let pad = WINDOW_PADDING + self.effective_sidebar_w();
        // When the layout has >1 leaf every pane gets a header band — including
        // single-tab panes — so a drop onto a single-tab header reads as Center
        // (tab-merge), not the body's Up zone (the "drag→merge gives split" bug).
        let header_band = if leaves_count > 1 {
            PANE_HEADER_HEIGHT
        } else {
            0.0
        };
        for (id, cx, cy, cw, ch) in rects {
            let bx = pad + *cx as f32 * self.cell.w;
            let pane_top = TITLE_HEIGHT + *cy as f32 * self.cell.h;
            let bw = (*cw as f32 * self.cell.w).max(1.0);
            let bh = (*ch as f32 * self.cell.h).max(1.0);
            let body_top = pane_top + header_band;
            if x >= bx && x <= bx + bw && y >= pane_top && y <= pane_top + bh {
                if y < body_top {
                    return Some((id.clone(), DropZone::Center));
                }
                let body_h = (pane_top + bh - body_top).max(1.0);
                let nx = (x - (bx + bw / 2.0)) / (bw / 2.0);
                let ny = (y - (body_top + body_h / 2.0)) / (body_h / 2.0);
                return Some((id.clone(), drop_zone_for_offsets(nx, ny)));
            }
        }
        None
    }
    pub(crate) fn sidebar_pane_drop_target(&self, x: f32, y: f32) -> Option<(crate::drag_transfer::DragEndpoint, DropZone)> {
        if let Some(target) = self.navigation_drop_target((x, y)) { return Some(target); }
        let inside = |r: &(f32, f32, f32, f32)| x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3;
        let cell = self.sidebar_mini_rects.iter().find(|(_, _, r)| inside(r)).map(|(_, pane, r)| {
            let nx = (x - r.0 - r.2 / 2.0) / (r.2 / 2.0).max(1.0);
            let ny = (y - r.1 - r.3 / 2.0) / (r.3 / 2.0).max(1.0);
            (pane.clone(), drop_edge_for_offsets(nx, ny))
        }).or_else(|| self.sidebar_row_rects.iter().find(|(_, _, r)| inside(r)).map(|(_, pane, r)| {
            (pane.clone(), if y < r.1 + r.3 / 2.0 { DropZone::Up } else { DropZone::Down })
        })).or_else(|| {
            let index = self.window_tab_rects.iter().find(|(_, r)| inside(r)).map(|(index, _)| *index)?;
            if self.internal_room_kind_at(index).is_some() { return None; }
            self.window_leaves(index).into_iter().last().map(|pane| (pane, DropZone::Right))
        });
        cell.map(|(pane, zone)| (self.drag_endpoint(&pane), zone))
    }

    pub(crate) fn warm_visible_drag_identities(&self) {
        static LAST: std::sync::OnceLock<std::sync::Mutex<Option<Instant>>> = std::sync::OnceLock::new();
        let mut last = LAST.get_or_init(Default::default).lock().unwrap();
        if last.is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(2)) { return; }
        *last = Some(Instant::now());
        drop(last);
        if let Some(pane) = self.pty.keys().next() {
            self.warm_drag_identity(crate::drag_transfer::DragEndpoint::LocalPane(pane.clone()));
        }
        for machine in self.info.machines_col.machines.iter().filter(|m| m.online) {
            let Some(peer) = kasa_device::machines::find(&machine.label) else { continue };
            let Some(row) = machine.remote.iter().chain(&machine.mirrored).next() else { continue };
            self.warm_drag_identity(crate::drag_transfer::DragEndpoint::RemotePane {
                label: machine.label.clone(), base: peer.base, pane: row.remote_id.clone(),
            });
        }
    }

    pub(crate) fn drop_pane_on_sidebar(&mut self, pane: &str, cursor: (f32, f32)) -> bool {
        let target = self.sidebar_pane_drop_target(cursor.0, cursor.1);
        let machine = if target.is_none() { self.navigation_machine_at(cursor) } else { None };
        let home = target.is_none() && machine.is_none() && self.navigation_home_at(cursor)
            && matches!(self.drag_endpoint(pane), crate::drag_transfer::DragEndpoint::RemotePane { .. });
        if target.is_none() && machine.is_none() && !home { return false; }
        // Hover previews are local-only and must not survive a remote drop or failed preflight.
        if let Some(original) = self.drag_orig_layout.take() {
            self.pty_layout = Some(original);
            let (cols, rows) = self.window_cells();
            self.resize_backend(cols, rows);
        }
        self.drag_live_applied = None;
        if let Some((destination, zone)) = target {
            let source = self.drag_endpoint(pane);
            if !self.route_drag_move(source, destination.clone(), zone) {
                if let crate::drag_transfer::DragEndpoint::LocalPane(target) = destination {
                    let target = self.ws.lock().unwrap().pid_to_pane.get(&target).cloned().unwrap_or(target);
                    self.move_pane(pane, &target, zone);
                }
            }
        } else if let Some(label) = machine {
            let source = self.drag_endpoint(pane);
            self.route_drag_to_machine(source, &label);
        } else {
            let source = self.drag_endpoint(pane);
            self.route_drag_home(source);
        }
        self.chrome_dirty = true;
        true
    }
    /// Relocate `moving` next to `target` along the edge given by `zone`.
    /// Detaches the moving leaf (its PTY stays alive) and re-attaches it
    /// beside the target, then resizes every pane to its new rect. No-op
    /// when source and target are the same pane.
    /// `pane` 이 앉은 방의 트리를 고친다 — 활성 방이면 `pty_layout`, 아니면 `windows[i]`.
    /// 바뀌었으면 배치를 발행하고(다른 기기가 바로 받는다) 활성 방이면 PTY 크기도 맞춘다.
    pub(crate) fn edit_layout_of_pane(
        &mut self,
        pane: &str,
        edit: impl FnOnce(&mut kasa_pty::PtyLayout) -> bool,
    ) -> bool {
        let Some(window) = self.window_of_pane(pane) else { return false };
        let active = window == self.active_window;
        let tree = if active { self.pty_layout.as_mut() }
            else { self.windows.get_mut(window).and_then(|w| w.as_mut()) };
        let Some(tree) = tree else { return false };
        if !edit(tree) { return false; }
        if active {
            let (cols, rows) = self.window_cells();
            self.resize_backend(cols, rows);
        }
        self.publish_pty_layout();
        self.session_touched = true;
        self.chrome_dirty = true;
        if let Some(w) = &self.window { w.request_redraw(); }
        true
    }

    /// 두 칸의 자리를 바꾼다. 다른 방이면 두 트리에서 서로 이름을 바꾼다 — `swap_leaves` 는 한
    /// 트리 안에서만 바꿔서, 다른 기기 거울이 다른 방 칸 가운데에 놓은 것이 조용히 버려졌다.
    pub(crate) fn swap_panes(&mut self, a: &str, b: &str) -> bool {
        let (Some(wa), Some(wb)) = (self.window_of_pane(a), self.window_of_pane(b)) else { return false };
        if wa == wb {
            return self.edit_layout_of_pane(a, |tree| tree.swap_leaves(a, b));
        }
        let tree_of = |s: &Self, w: usize| if w == s.active_window { s.pty_layout.clone() }
            else { s.windows.get(w).cloned().flatten() };
        let (Some(ta), Some(tb)) = (tree_of(self, wa), tree_of(self, wb)) else { return false };
        let Some((ta, tb)) = swapped_across_rooms(&ta, &tb, a, b) else { return false };
        for (w, tree) in [(wa, ta), (wb, tb)] {
            if w == self.active_window { self.pty_layout = Some(tree); } else { self.windows[w] = Some(tree); }
        }
        let leaves = self.window_leaves(self.active_window);
        if self.zoomed_pane.as_ref().is_some_and(|z| !leaves.contains(z)) {
            self.zoomed_pane = None;
        }
        {
            let mut ws = self.ws.lock().unwrap();
            // 보던 칸이 다른 방으로 갔으면 그 자리에 들어온 칸을 고른다.
            let seat = match ws.active_pane.as_deref() { Some(p) if p == a => Some(b), Some(p) if p == b => Some(a), _ => None };
            if let Some(seat) = seat.filter(|seat| leaves.iter().any(|l| l == seat)) {
                ws.active_pane = Some(seat.to_string());
            }
        }
        if wa == self.active_window || wb == self.active_window {
            let (cols, rows) = self.window_cells();
            self.resize_backend(cols, rows);
        }
        self.publish_pty_layout();
        self.session_touched = true;
        self.chrome_dirty = true;
        if let Some(w) = &self.window { w.request_redraw(); }
        true
    }

    pub(crate) fn move_pane(&mut self, moving: &str, target: &str, zone: DropZone) {
        // 원본 기기가 다른 칸을 로컬 트리에 섞으면 다음 거울 동기화가 이동을 되돌린다.
        if self.route_drag_move(self.drag_endpoint(moving), self.drag_endpoint(target), zone) {
            return;
        }
        if moving == target
            || self
                .ensure_user_mutation_target(
                    moving,
                    crate::internal_room::InternalMutation::Move,
                )
                .is_err()
            || self
                .ensure_user_mutation_target(
                    target,
                    crate::internal_room::InternalMutation::Move,
                )
                .is_err()
        {
            return;
        }
        let (dir, before) = match zone {
            DropZone::Left => (kasa_pty::SplitDir::Horizontal, true),
            DropZone::Right => (kasa_pty::SplitDir::Horizontal, false),
            DropZone::Up => (kasa_pty::SplitDir::Vertical, true),
            DropZone::Down => (kasa_pty::SplitDir::Vertical, false),
            // Header drag onto a target's centre = ambiguous for a
            // whole-pane move; ignore rather than picking a random edge.
            DropZone::Center => return,
        };
        let source_window = self.window_of_pane(moving);
        let target_window = self.window_of_pane(target);
        if let (Some(source), Some(destination)) = (source_window, target_window) {
            if source != destination {
                self.move_pane_cross_window(moving, target, dir, before, destination);
                return;
            }
        }
        // Cross-window relocation: the sidebar chip drop hands us a target leaf
        // that lives in another (parked) window. The active pty_layout can't
        // insert beside a leaf it doesn't own, so move the leaf across trees
        // directly — what the daemon's move_surface used to do.
        let in_active = self
            .pty_layout
            .as_ref()
            .map(|t| t.leaves().contains(&target))
            .unwrap_or(false);
        if !in_active {
            let Some(dst_idx) = self.window_of_pane(target) else { return };
            // 둘 다 같은 비활성 방이면 그 방 트리 안에서 옮긴다 — 예전엔 활성 방 트리에서
            // 못 찾아 조용히 포기했고, 다른 기기의 거울이 보낸 이동이 그래서 안 먹었다.
            if self.window_of_pane(moving) == Some(dst_idx) {
                let moving = moving.to_string();
                let target = target.to_string();
                self.edit_layout_of_pane(&target, |tree| {
                    if !tree.remove_leaf(&moving) { return false; }
                    if !tree.insert_beside(&target, dir, before, moving.clone()) {
                        if let Some(anchor) = tree.leaves().first().map(|s| s.to_string()) {
                            tree.insert_beside(&anchor, dir, before, moving.clone());
                        }
                    }
                    true
                });
                return;
            }
            self.move_pane_cross_window(moving, target, dir, before, dst_idx);
            return;
        }
        if let Some(tree) = self.pty_layout.as_mut() {
            if !tree.remove_leaf(moving) {
                return;
            }
            if !tree.insert_beside(target, dir, before, moving.to_string()) {
                // Target vanished (shouldn't happen) — re-attach beside
                // the first surviving leaf so the pane isn't orphaned.
                if let Some(anchor) = tree.leaves().first().map(|s| s.to_string()) {
                    tree.insert_beside(&anchor, dir, before, moving.to_string());
                }
            }
        }
        let (cols, rows) = self.window_cells();
        self.resize_backend(cols, rows);
        self.ws.lock().unwrap().active_pane = Some(moving.to_string());
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
    /// 라이브 드래그 이동: 드래그 중인 pane 을 커서가 가리키는 target/zone 으로
    /// **실제 `pty_layout` 에 재배치**하고 PTY 를 reshape 한다 — 가짜 프리뷰 박스가
    /// 아니라 진짜 터미널 내용이 옮겨진 자리에서 reflow 된다. 매 mouse-move 마다
    /// 불려도 zone 이 바뀔 때만 reshape(throttle).
    ///
    /// 모델: 드롭 무효(빈 곳·Center·자기 자신)일 땐 carried pane 을 원위치로
    /// 되돌린다. hit-test 는 carried pane 을 *제거한* base 트리 기준으로 해서
    /// (라이브로 옮겨진 트리가 아니라) 커서→target 매핑이 흔들리지 않게 한다.
    /// 드래그 시작 시 `drag_orig_layout` 에 원본을 박제하고, 드롭/취소 때 정리한다.
    /// 라이브 드래그로 옮기는 중인 pane — header/handle 드래그는 통째로, tab
    /// 드래그는 단일탭 pane 일 때만(멀티탭은 탭 추출이라 라이브 미적용).
    pub(crate) fn live_drag_moving(&self) -> Option<String> {
        if let Some(hd) = self.header_drag.as_ref() {
            hd.active.then(|| hd.pane.clone())
        } else if let Some(td) = self.tab_drag.as_ref() {
            let single = self
                .ws
                .lock()
                .ok()
                .and_then(|w| w.panes.get(&td.pane).map(|p| p.tabs.len() <= 1))
                .unwrap_or(true);
            (td.active && single).then(|| td.pane.clone())
        } else {
            None
        }
    }
    /// 라이브 드래그가 조준하고 있는 드롭 후보. carried pane 을 **제거한** base
    /// 트리 기준이다 — 화면에서 형제들이 벌어져 빈자리를 채운 그 모습이 곧
    /// 사용자가 겨누는 과녁이라, 드롭 확정도 같은 트리로 판정해야 프리뷰와
    /// 결과가 어긋나지 않는다(원본 트리로 재판정하면 두 pane 사이 분할선이
    /// 커서 밑에 되살아나 중앙 병합이 가장자리 split 으로 뒤집혔다).
    pub(crate) fn live_drag_hit(&self, moving: &str) -> Option<(String, DropZone)> {
        let mut base = self
            .drag_orig_layout
            .clone()
            .or_else(|| self.pty_layout.clone())?;
        if !base.remove_leaf(moving) {
            return None;
        }
        let (cols, rows) = self.window_cells();
        let rects = base.leaf_rects(cols, rows);
        self.drop_zone_in_rects(
            &rects,
            base.leaves().len(),
            self.cursor_px.0,
            self.cursor_px.1,
        )
    }
    /// 드롭이 "안에 넣기"(중앙)면 소스 pane 을 타깃 탭 스트립으로 병합하고 true.
    /// 라이브로 옮겨 둔 자리를 원본으로 되돌린 뒤 병합한다 — 안 되돌리면 이미
    /// 재배치된 트리 위에 병합이 겹쳐 소스가 두 번 사라진 것처럼 보인다.
    pub(crate) fn take_center_drop(&mut self, moving: &str) -> bool {
        let Some((dst, DropZone::Center)) = self.live_drag_hit(moving) else {
            return false;
        };
        if dst == moving {
            return false;
        }
        if let Some(orig) = self.drag_orig_layout.take() {
            self.pty_layout = Some(orig);
        }
        self.drag_live_applied = None;
        if self.remote_view_of_window(self.active_window).is_some() {
            self.merge_origin_pane(moving, &dst);
            return true;
        }
        self.merge_pane_into_tabs(moving, &dst)
    }
    pub(crate) fn update_live_drag(&mut self) {
        let Some(moving) = self.live_drag_moving() else {
            return;
        };
        // 첫 라이브 적용 — 원본 박제. base = 원본에서 carried pane 제거.
        if self.drag_orig_layout.is_none() {
            self.drag_orig_layout = self.pty_layout.clone();
        }
        let Some(orig) = self.drag_orig_layout.clone() else {
            return;
        };
        let mut base = orig.clone();
        if !base.remove_leaf(&moving) {
            // 단일 pane(형제 없음) → 라이브로 가를 게 없다. 드롭 때 split_opposite
            // 같은 기존 경로가 처리하므로 여기선 손대지 않는다.
            return;
        }
        let (cols, rows) = self.window_cells();
        let hit = self.live_drag_hit(&moving);
        // 유효 드롭이면 base 에 끼워 넣은 live 트리, 아니면 원본(원위치 복귀).
        let (next_layout, applied) = match hit {
            // 중앙 = "안에 넣기" 프리뷰. 소스를 그리드에서 **뺀 채로** 보여 준다 —
            // 병합 후의 모습이 정확히 이것(빈자리를 형제가 채우고, 소스 내용은
            // 타깃 탭으로 들어간다)이고, 커서를 따라다니는 pill 이 옮기는 중인
            // pane 을 대신 보여 준다. 덤으로 화면과 hit-test 트리가 같아져
            // 프리뷰와 드롭 결과가 어긋날 여지가 사라진다.
            Some((ref target, DropZone::Center)) if *target != moving => {
                (base.clone(), Some((target.clone(), DropZone::Center)))
            }
            Some((ref target, zone)) if zone != DropZone::Center && *target != moving => {
                let (dir, before) = match zone {
                    DropZone::Left => (kasa_pty::SplitDir::Horizontal, true),
                    DropZone::Right => (kasa_pty::SplitDir::Horizontal, false),
                    DropZone::Up => (kasa_pty::SplitDir::Vertical, true),
                    DropZone::Down => (kasa_pty::SplitDir::Vertical, false),
                    DropZone::Center => unreachable!(),
                };
                let mut live = base.clone();
                if live.insert_beside(target, dir, before, moving.clone()) {
                    (live, Some((target.clone(), zone)))
                } else {
                    (orig.clone(), None)
                }
            }
            _ => (orig.clone(), None),
        };
        // zone 안 바뀌었으면 reshape 생략(SIGWINCH throttle).
        if applied == self.drag_live_applied {
            return;
        }
        // 중앙 프리뷰 동안 소스는 트리에 없다 — 그걸 active_pane 으로 두면 활성
        // pane 이 leaf 가 아닌 상태가 되어 헤더 강조·좌표 조회가 헛돈다. 겨누고
        // 있는 타깃을 활성으로 둔다(어차피 병합 후 활성이 될 pane 이다).
        let focus = match applied.as_ref() {
            Some((target, DropZone::Center)) => target.clone(),
            _ => moving.clone(),
        };
        self.drag_live_applied = applied;
        self.pty_layout = Some(next_layout);
        self.resize_backend(cols, rows);
        if let Ok(mut ws) = self.ws.lock() {
            ws.active_pane = Some(focus);
        }
        if let Some(w) = self.window.as_ref() {
            w.request_redraw();
        }
    }
    /// 라이브 드래그 종료: 현재 `pty_layout`(=마지막으로 라이브 적용된 상태)을 그대로
    /// 확정하고 백업/throttle 상태를 비운다. 유효 드롭이 한 번도 없었으면 원본이
    /// 이미 복원돼 있으니 정리만 한다. 반환값 = 라이브로 실제 이동이 적용됐는지.
    /// `moving` 은 끌던 pane — 라이브 재배치는 `move_pane` 을 안 타므로, 거울 창이면 여기서
    /// 원본에 같은 이동을 보낸다. 안 보내면 3초 뒤 당겨오기가 제자리로 되돌린다(2026-09-18
    /// 「옮기면 제자리로 돌아간다」— 09-17 수정은 move_pane 경로만 잡았다).
    pub(crate) fn finish_live_drag(&mut self, moving: &str) -> bool {
        let applied = self.drag_live_applied.take();
        let Some((target, zone)) = applied else { self.drag_orig_layout = None; return false };
        if zone != DropZone::Center {
            let source = self.drag_endpoint(moving);
            let destination = self.drag_endpoint(&target);
            if matches!(source, crate::drag_transfer::DragEndpoint::RemotePane { .. })
                || matches!(destination, crate::drag_transfer::DragEndpoint::RemotePane { .. })
            {
                // 같은 보기 창 안 거울끼리면 미리보기를 그대로 두고 원본 답을 기다린다 — 되돌렸다가
                // 왕복 뒤 다시 옮기면 놓은 칸이 한 번 제자리로 튄다. 원본이 못 옮기면 그때 거둔다.
                let same_view = match (&source, &destination) {
                    (
                        crate::drag_transfer::DragEndpoint::RemotePane { base: a, .. },
                        crate::drag_transfer::DragEndpoint::RemotePane { base: b, .. },
                    ) => a == b && self.remote_view_of_window(self.active_window).is_some(),
                    _ => false,
                };
                let original = self.drag_orig_layout.take();
                let preview = self.pty_layout.clone();
                let revert = |s: &mut Self, original: Option<kasa_pty::PtyLayout>| {
                    if let Some(original) = original {
                        s.pty_layout = Some(original);
                        let (cols, rows) = s.window_cells();
                        s.resize_backend(cols, rows);
                    }
                };
                if !same_view {
                    revert(self, original.clone());
                }
                self.route_drag_move(source.clone(), destination, zone);
                if same_view {
                    let held = match (original.clone(), preview) {
                        (Some(original), Some(preview)) => crate::drag_transfer::hold_seat_preview(
                            &source, self.active_window, original, preview,
                        ),
                        _ => false,
                    };
                    if held {
                        self.publish_pty_layout();
                    } else {
                        revert(self, original);
                    }
                }
                self.chrome_dirty = true;
                return true;
            }
        }
        self.drag_orig_layout = None;
        self.publish_pty_layout();
        self.session_touched = true;
        true
    }

    /// Detach `moving` from its source window and graft it beside `target`,
    /// which lives in window `dst_idx`'s parked tree. The PTY stays alive — only
    /// the BSP trees are rewired. If the active window held `moving` as its sole
    /// pane it empties out, so we fold that slot away and follow the pane into
    /// its new window.
    pub(crate) fn move_pane_cross_window(
        &mut self,
        moving: &str,
        target: &str,
        dir: kasa_pty::SplitDir,
        before: bool,
        dst_idx: usize,
    ) {
        let Some(src_idx) = self.window_of_pane(moving) else { return };
        if src_idx == dst_idx { return; }
        let source = if src_idx == self.active_window { self.pty_layout.as_ref() }
            else { self.windows.get(src_idx).and_then(Option::as_ref) };
        let destination = if dst_idx == self.active_window { self.pty_layout.as_ref() }
            else { self.windows.get(dst_idx).and_then(Option::as_ref) };
        let (Some(source), Some(destination)) = (source, destination) else { return };
        let Some((source, destination)) = relocated_window_layouts(source, destination, moving, target, dir, before) else { return };
        let follow = src_idx == self.active_window;
        let empty_source = source.is_none();
        if follow { self.pty_layout = source; } else { self.windows[src_idx] = source; }
        if dst_idx == self.active_window { self.pty_layout = Some(destination); }
            else { self.windows[dst_idx] = Some(destination); }
        let mut destination_index = dst_idx;
        if empty_source {
            self.windows.remove(src_idx);
            if destination_index > src_idx { destination_index -= 1; }
            if self.active_window > src_idx { self.active_window -= 1; }
        }
        if follow {
            if empty_source {
                self.active_window = destination_index;
                self.pty_layout = self.windows[destination_index].take();
            } else {
                self.switch_window(destination_index);
            }
            self.ws.lock().unwrap().active_pane = Some(moving.to_string());
        }
        if empty_source { self.remap_removed_window_metadata(src_idx); }
        self.prune_zoom();
        let (cols, rows) = self.window_cells();
        self.resize_backend(cols, rows);
        self.publish_pty_layout();
        self.session_touched = true;
        self.chrome_dirty = true;
        if let Some(window) = &self.window { window.request_redraw(); }
    }
}

fn relocated_window_layouts(
    source: &kasa_pty::PtyLayout, destination: &kasa_pty::PtyLayout,
    moving: &str, target: &str, direction: kasa_pty::SplitDir, before: bool,
) -> Option<(Option<kasa_pty::PtyLayout>, kasa_pty::PtyLayout)> {
    if !source.leaves().contains(&moving) || destination.leaves().contains(&moving) { return None; }
    // Build both replacements before committing either tree; an invalid target cannot orphan a pane.
    let mut destination = destination.clone();
    if !destination.insert_beside(target, direction, before, moving.to_string()) { return None; }
    let source = if source.leaves().len() == 1 { None } else {
        let mut source = source.clone();
        if !source.remove_leaf(moving) { return None; }
        Some(source)
    };
    Some((source, destination))
}

/// 서로 다른 방 트리의 두 leaf 를 맞바꾼 두 트리. 하나라도 그 트리의 leaf 가 아니면 None —
/// 반만 바꾸면 한 칸이 두 방에 서거나 사라진다.
fn swapped_across_rooms(
    ta: &kasa_pty::PtyLayout, tb: &kasa_pty::PtyLayout, a: &str, b: &str,
) -> Option<(kasa_pty::PtyLayout, kasa_pty::PtyLayout)> {
    if a == b || ta.leaves().contains(&b) || tb.leaves().contains(&a) { return None; }
    let (mut ta, mut tb) = (ta.clone(), tb.clone());
    (ta.replace_leaf(a, kasa_pty::PtyLayout::single(b)) && tb.replace_leaf(b, kasa_pty::PtyLayout::single(a)))
        .then_some((ta, tb))
}

/// `(pane, 왼쪽, 위, 폭, 띠 높이)` 중 `(x, y)` 가 띠 안에 든 pane. 띠가 0 인 pane(헤더 없는
/// 터미널)은 위 가장자리를 눌러도 헤더가 아니다.
fn header_band_hit(bands: impl IntoIterator<Item = (String, f32, f32, f32, f32)>, x: f32, y: f32) -> Option<String> {
    bands.into_iter()
        .find(|(_, left, top, width, band)| x >= *left && x <= left + width && y >= *top && y < top + band)
        .map(|(id, ..)| id)
}

#[cfg(test)]
mod header_band_tests {
    use super::*;

    #[test]
    fn headerless_pane_top_rows_belong_to_the_grid() {
        // 오른쪽에 붙은 Claude Code 옆 창의 단추는 둘째 줄(위에서 21.5~43px)에 있다.
        let bands = || vec![
            ("%0".to_string(), 0.0, 36.0, 600.0, 0.0),
            ("%1".to_string(), 600.0, 36.0, 600.0, PANE_HEADER_HEIGHT),
        ];
        assert_eq!(header_band_hit(bands(), 300.0, 36.0 + 30.0), None);
        assert_eq!(header_band_hit(bands(), 300.0, 36.0), None);
        assert_eq!(header_band_hit(bands(), 900.0, 36.0 + 30.0).as_deref(), Some("%1"));
        assert_eq!(header_band_hit(bands(), 900.0, 36.0 + PANE_HEADER_HEIGHT), None);
    }
}

#[cfg(test)]
mod cross_room_move_tests {
    use super::*;

    #[test]
    fn swapping_across_rooms_trades_seats_and_keeps_both_shapes() {
        let split = |a: &str, b: &str| kasa_pty::PtyLayout::Split {
            dir: kasa_pty::SplitDir::Horizontal, ratio: 0.3,
            a: Box::new(kasa_pty::PtyLayout::single(a)), b: Box::new(kasa_pty::PtyLayout::single(b)),
        };
        let (one, two) = (split("%1", "%2"), split("%3", "%4"));
        let (one, two) = swapped_across_rooms(&one, &two, "%2", "%3").unwrap();
        assert_eq!((one.leaves(), two.leaves()), (vec!["%1", "%3"], vec!["%2", "%4"]));
        assert!(one.same_shape(&split("%1", "%3")));
        assert!(swapped_across_rooms(&one, &two, "%9", "%2").is_none(), "없는 칸이면 어느 쪽도 안 바꾼다");
        assert!(swapped_across_rooms(&one, &one, "%1", "%3").is_none(), "같은 방은 swap_leaves 몫");
    }

    #[test]
    fn inactive_source_can_move_without_mutating_an_unrelated_active_tree() {
        let active = kasa_pty::PtyLayout::single("visible");
        let source = kasa_pty::PtyLayout::single("moving");
        let destination = kasa_pty::PtyLayout::single("target");
        let (remaining, landed) = relocated_window_layouts(&source, &destination, "moving", "target", kasa_pty::SplitDir::Horizontal, false).unwrap();
        assert!(remaining.is_none());
        assert_eq!(landed.leaves(), vec!["target", "moving"]);
        assert_eq!(active.leaves(), vec!["visible"]);
        assert_eq!(source.leaves(), vec!["moving"]);
    }

    #[test]
    fn missing_target_or_duplicate_destination_never_detaches_source() {
        let source = kasa_pty::PtyLayout::single("moving");
        let destination = kasa_pty::PtyLayout::single("target");
        assert!(relocated_window_layouts(&source, &destination, "moving", "missing", kasa_pty::SplitDir::Vertical, false).is_none());
        assert!(relocated_window_layouts(&source, &source, "moving", "moving", kasa_pty::SplitDir::Vertical, false).is_none());
        assert_eq!(source.leaves(), vec!["moving"]);
    }

    /// 소켓 move 의 성공 판정 — 같은 방에 있다는 것만으로는 성공이 아니다(2026-10-09 거짓 성공).
    #[test]
    fn move_is_judged_by_the_requested_side_not_the_same_room() {
        let mut tree = kasa_pty::PtyLayout::single("%6");
        tree.insert_beside("%6", kasa_pty::SplitDir::Horizontal, false, "%9".into());
        assert!(!leaf_beside(&tree, "%5", "%9", DropZone::Right), "트리에 없는 탭 번호");
        assert!(leaf_beside(&tree, "%9", "%6", DropZone::Right));
        assert!(!leaf_beside(&tree, "%9", "%6", DropZone::Down), "같은 방이지만 아래가 아니다");
        tree.insert_beside("%9", kasa_pty::SplitDir::Vertical, false, "%5".into());
        assert!(leaf_beside(&tree, "%5", "%9", DropZone::Down));
        assert!(leaf_beside(&tree, "%9", "%5", DropZone::Up));
        assert!(!leaf_beside(&tree, "%5", "%6", DropZone::Right), "%6 옆 반쪽만 차지하면 붙은 게 아니다");
    }
}

/// leaf 가 유령인가 — **자원이 둘 다 없어야** 참이다.
///
/// 한쪽만 보고 판정하면 멀쩡한 pane 을 걷는다. PTY 만 있는 것은 갓 split 해 첫
/// 화면이 아직 안 온 pane 이고, 그리드만 있는 것은 이미지·마크다운·웹 pane 이라
/// 셸이 원래 없다(`resize_backend` 도 `self.pty` 미스로 그냥 건너뛴다).
/// 칸 `leaf` 의 새 이름 — 모든 탭이 pid 를 받았고 그중 칸 이름과 같은 것이 없을 때 첫 탭의 pid.
/// pid 없는 탭(첫 프레임 전)이 있거나 그 이름의 칸이 이미 있으면 그대로 둔다.
fn cell_rekey(ws: &Workspace, leaf: &str) -> Option<String> {
    let pane = ws.panes.get(leaf)?;
    if pane.tabs.iter().any(|t| t.pid.as_deref().is_none_or(|pid| pid == leaf)) {
        return None;
    }
    let first = pane.tabs.first()?.pid.clone()?;
    (!ws.panes.contains_key(&first)).then_some(first)
}

/// 첫 탭은 pid 없이 칸 번호로 제 PTY 를 가리킬 수 있다(`grid_needs_pty`). 닫기 전에 그 이름을 채운다 — 못 찾으면
/// 칸 통째 `remove_pane` 으로 빠져 남은 탭이 떠돌다 칸으로 흩어졌다(2026-11-12 이사: 탭 셋 칸이 칸 둘로).
fn name_own_tab(ws: &mut Workspace, pid: &str) {
    let named = ws.panes.get_mut(pid).filter(|pane| pane.tabs.len() > 1
        && pane.tabs.iter().all(|tab| tab.pid.as_deref() != Some(pid)))
        .and_then(|pane| pane.tabs.iter_mut().find(|tab| tab.pid.is_none() && tab.term().is_some()))
        .map(|tab| tab.pid = Some(pid.to_string()))
        .is_some();
    if named { ws.rebuild_pid_map(); }
}

fn finished_tab_slot(ws: &Workspace, pid: &str) -> Option<(String, usize)> {
    let outer = ws.outer_for_pty(pid)?;
    let pane = ws.panes.get(&outer)?;
    if outer == pid && pane.tabs.len() <= 1 { return None; }
    let idx = pane.tabs.iter().position(|tab| tab.pid.as_deref() == Some(pid))?;
    Some((outer, idx))
}

/// 이 칸이 그릴 것을 하나라도 들고 있나. 탭이 하나도 없는 칸은 그리드가 있어도 빈 껍데기다 —
/// 제 PTY 가 끝나 「빈 자리」로 남아 남의 학생을 탭으로 품던 칸은 그 탭들까지 끝나면 탭 0개로
/// 남는데, 「그리드 있음·터미널 탭 없음」이라 웹·그림 칸처럼 산 것으로 읽혀 영영 안 걷혔다
/// (2026-10-08 kasaframe 방: 지도엔 칸 여섯, 화면 아래 반은 검은 빈칸).
fn pane_shows_anything(ws: &Workspace, id: &str) -> bool {
    ws.panes.get(id).is_some_and(|p| !p.tabs.is_empty())
}

fn leaf_is_orphan(has_pty: bool, has_grid: bool, grid_needs_pty: bool) -> bool {
    if has_pty {
        return false;
    }
    // 그리드조차 없으면 예전부터 걷던 자리. 그리드가 남아 있어도 **그것이 터미널의
    // 그리드라면** 셸이 사라진 순간 마지막 프레임을 박제한 사진일 뿐이다 — 2026-08-25
    // 에 그 자리가 30분 넘게 `Puzzling… (16m 29s)` 를 그대로 띄운 채 앉아 있었고,
    // board 에도 안 잡혀 사용자가 치울 방법이 없었다.
    !has_grid || grid_needs_pty
}

#[cfg(test)]
mod remote_pending_input_tests {
    use super::*;

    #[test]
    fn pending_input_preserves_exact_bytes_through_the_limit() {
        let mut buffer = PendingRemoteBuffer::default();
        buffer.push(b"printf ").unwrap();
        let suffix = vec![b'x'; REMOTE_PENDING_INPUT_LIMIT - 7];
        buffer.push(&suffix).unwrap();
        assert_eq!(buffer.bytes.len(), REMOTE_PENDING_INPUT_LIMIT);
        assert!(buffer.bytes.starts_with(b"printf "));
        assert!(!buffer.overflowed);
    }

    #[test]
    fn overflow_discards_everything_and_rejects_later_input() {
        let mut buffer = PendingRemoteBuffer::default();
        buffer.push(b"dangerous prefix ").unwrap();
        assert!(buffer.push(&vec![b'x'; REMOTE_PENDING_INPUT_LIMIT]).is_err());
        assert!(buffer.bytes.is_empty());
        assert!(buffer.overflowed);
        assert!(buffer.push(b"\n").is_err());
        assert!(buffer.bytes.is_empty());
    }
}

#[cfg(test)]
mod contain_scale_tests {
    use super::{contained_cell_scale, pixel_cell};

    #[test]
    fn last_cell_hit_matches_contained_grid_with_manual_zoom() {
        let cell = (8.0, 16.0);
        for grid in [(21.0, 6.0), (120.0, 40.0), (180.0, 60.0)] {
            for usable in [(24.0, 16.0), (168.0, 96.0), (640.0, 384.0), (1200.0, 800.0)] {
                for manual in [0.5, 1.0, 2.0] {
                    let scale = contained_cell_scale(manual, usable, grid, cell);
                    assert!(grid.0 * cell.0 * scale <= usable.0);
                    assert!(grid.1 * cell.1 * scale <= usable.1);
                    let px = (grid.0 - 0.5) * cell.0 * scale;
                    let py = (grid.1 - 0.5) * cell.1 * scale;
                    assert_eq!(pixel_cell(px, cell.0, scale), grid.0 as u16 - 1);
                    assert_eq!(pixel_cell(py, cell.1, scale), grid.1 as u16 - 1);
                    // Same clip formula as render: fitting cannot trim the last
                    // source row/column even when the viewer is much smaller.
                    assert!((usable.0 / (cell.0 * scale)).floor() >= grid.0);
                    assert!((usable.1 / (cell.1 * scale)).floor() >= grid.1);
                    assert!(scale <= manual);
                }
            }
        }
    }
}

#[cfg(test)]
mod auto_split_tests {
    use super::*;
    use kasa_pty::SplitDir::{Horizontal, Vertical};

    // 실측 셀(logical 7×17.5). 셀과 픽셀의 모양이 다르다는 게 이 규칙의 핵심이라
    // 테스트도 그 비율로 재야 의미가 있다.
    const CW: f32 = 7.0;
    const CH: f32 = 17.5;
    #[test]
    fn bento_order_seats_a_new_pane_after_its_opener_and_older_siblings() {
        let v = |xs: &[&str]| xs.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let openers: HashMap<&str, &str> = [("%1", "%0")].into_iter().collect();
        let of = |id: &str| openers.get(id).copied();
        // %0 이 %1 을 먼저 불렀고 이제 %3 을 부른다 — %2 앞, %1 뒤.
        assert_eq!(
            bento_order(v(&["%0", "%3", "%1", "%2"]), &v(&["%3"]), Some("%0"), of),
            v(&["%0", "%1", "%3", "%2"])
        );
        // 여는 칸을 모르면 맨 뒤, 트리에 없는 새 칸은 버린다.
        assert_eq!(bento_order(v(&["%0", "%1"]), &v(&["%1"]), Some("%9"), of), v(&["%0", "%1"]));
        assert_eq!(bento_order(v(&["%0", "%1"]), &v(&["%7"]), Some("%0"), of), v(&["%0", "%1"]));
        // 닫기는 읽은 순서 그대로.
        assert_eq!(bento_order(v(&["%2", "%0"]), &[], None, of), v(&["%2", "%0"]));
    }

    fn pick(cols: u16, rows: u16) -> kasa_pty::SplitDir {
        pick_split_axis(cols as f32 * CW, rows as f32 * CH, cols, rows)
    }

    #[test]
    fn 화면에서_가로로_긴_pane_은_가로를_쪼갠다() {
        // 240×50 = 1680×875px — 눈에 가로로 넓다.
        assert_eq!(pick(240, 50), Horizontal);
    }

    #[test]
    fn 화면에서_세로로_긴_pane_은_세로를_쪼갠다() {
        // 90×90 = 630×1575px. 셀 수만 보면 정사각이라 판정이 갈리지 않는데,
        // 픽셀로 보면 세로가 2.5배다 — 셀로 재면 여기서 틀린다.
        assert_eq!(pick(90, 90), Vertical);
    }

    #[test]
    fn 가로로_쪼개면_80칸을_못_지킬_때는_세로로_돌린다() {
        // 150×40 = 1050×700px 라 긴 축은 가로지만, 반으로 자르면 75칸이라 글이
        // 접힌다. 세로로 자르면 20줄이 남아 쓸 만하다.
        assert_eq!(pick(150, 40), Vertical);
    }

    #[test]
    fn 세로로_쪼개면_16줄을_못_지킬_때는_가로로_돌린다() {
        // 200×20 = 1400×350px. 긴 축은 가로이므로 원래도 가로다 — 반대 방향의
        // 가드가 발동하는 조합을 따로 만든다: 세로로 긴데 줄이 모자란 경우.
        assert_eq!(pick_split_axis(300.0, 400.0, 200, 20), Horizontal);
    }

    #[test]
    fn 표준_80x24_는_가로로_쪼갠다() {
        // 680×516px — 아직 가로가 길다. 반 쪼개면 40칸이라 가드가 걸릴 것 같지만,
        // 세로로 돌리면 12줄짜리 두 장이 된다(claude 입력박스만 5줄). **대안이
        // 쓸 만할 때만** 돌리는 게 규칙이라 여기선 안 돌린다.
        // MIN_ROWS 를 12 로 뒀을 때 이게 세로로 갈렸다 — 그래서 16.
        assert_eq!(pick_split_axis(680.0, 516.0, 80, 24), Horizontal);
    }

    #[test]
    fn 둘_다_못_지키면_긴_축_규칙_그대로() {
        // 40×10 — 가로로 쪼개도 20칸, 세로로 쪼개도 5줄. 더 나은 선택이 없으니
        // 규칙을 뒤집지 않는다(뒤집으면 어느 쪽이 나은지 설명할 수 없다).
        assert_eq!(pick_split_axis(400.0, 200.0, 40, 10), Horizontal);
        assert_eq!(pick_split_axis(200.0, 400.0, 40, 10), Vertical);
    }
}

#[cfg(test)]
mod drop_zone_tests {
    use super::*;

    #[test]
    fn hiding_last_active_pane_clears_visibility_but_keeps_other_rooms_and_undocked_tabs() {
        let active = kasa_pty::PtyLayout::single("%0");
        let other = kasa_pty::PtyLayout::single("%2");
        let mut ws = Workspace::default();
        ws.pid_to_pane.extend([
            ("%1".into(), "%0".into()),
            ("%3".into(), "%2".into()),
            ("%5".into(), "%4".into()),
        ]);
        let detached = || vec![("%4".into(), 2)];
        publish_workspace_layout(&mut ws, Some(&active), [(0, &active), (1, &other)].into_iter(), detached(), (80, 24));
        assert_eq!(ws.pane_window.len(), 6);
        publish_workspace_layout(&mut ws, None, [(1, &other)].into_iter(), detached(), (80, 24));
        assert!(!ws.pane_window.contains_key("%0"));
        assert!(!ws.pane_window.contains_key("%1"));
        assert_eq!(ws.pane_window.len(), 4);
        assert_eq!(ws.pane_window["%3"], 1);
        assert_eq!(ws.pane_window["%5"], 2);
        assert!(ws.undocked.contains("%4"));
        assert!(ws.active_window_panes.is_empty());
        assert!(ws.layout.is_none());
        assert!(!ws.window_layouts.contains_key(&0));
        // Publishing the same retained pane again is revival, not a new process.
        publish_workspace_layout(&mut ws, Some(&active), [(0, &active), (1, &other)].into_iter(), detached(), (80, 24));
        assert_eq!(ws.pane_window["%1"], 0);
        publish_workspace_layout(&mut ws, None, std::iter::empty(), Vec::new(), (80, 24));
        assert!(ws.pane_window.is_empty());
        assert!(ws.window_layouts.is_empty());
        assert!(ws.undocked.is_empty());
    }

    #[test]
    fn center_is_a_zone_of_its_own_not_a_split() {
        // 중앙과 그 근처는 병합이다 — 이게 없으면 pane 을 통째로 끌어 놓을 때
        // 헤더 띠(28px)를 정확히 맞히지 않는 한 무조건 split 이 됐다.
        assert_eq!(drop_zone_for_offsets(0.0, 0.0), DropZone::Center);
        assert_eq!(drop_zone_for_offsets(0.3, -0.3), DropZone::Center);
        assert_eq!(drop_zone_for_offsets(-0.41, 0.41), DropZone::Center);
    }

    #[test]
    fn edges_still_split_in_four_directions() {
        assert_eq!(drop_zone_for_offsets(-0.9, 0.0), DropZone::Left);
        assert_eq!(drop_zone_for_offsets(0.9, 0.0), DropZone::Right);
        assert_eq!(drop_zone_for_offsets(0.0, -0.9), DropZone::Up);
        assert_eq!(drop_zone_for_offsets(0.0, 0.9), DropZone::Down);
    }

    #[test]
    fn center_zone_never_swallows_a_whole_edge() {
        // 어느 변이든 가장자리까지 가면 반드시 split — 중앙 존이 pane 을 통째로
        // 먹어 split 이 불가능해지는 회귀를 막는다.
        for t in [-0.99_f32, -0.5, 0.0, 0.5, 0.99] {
            assert_ne!(drop_zone_for_offsets(-1.0, t), DropZone::Center);
            assert_ne!(drop_zone_for_offsets(1.0, t), DropZone::Center);
            assert_ne!(drop_zone_for_offsets(t, -1.0), DropZone::Center);
            assert_ne!(drop_zone_for_offsets(t, 1.0), DropZone::Center);
        }
    }

    #[test]
    fn diagonal_outside_center_picks_the_dominant_axis() {
        // 대각선은 지배 축을 따른다 — 정규화 좌표라 가로로 넓은 pane 에서도
        // Up/Down 쐐기가 좁아지지 않는다.
        assert_eq!(drop_zone_for_offsets(0.8, 0.5), DropZone::Right);
        assert_eq!(drop_zone_for_offsets(0.5, 0.8), DropZone::Down);
        assert_eq!(drop_zone_for_offsets(-0.8, -0.5), DropZone::Left);
        assert_eq!(drop_zone_for_offsets(-0.5, -0.8), DropZone::Up);
    }

    #[test]
    fn stashed_leaf_lookup_pairs_with_removal() {
        // reap 이 "유령 leaf 가 있다"고 판정하는 눈(`stashed_leaf_exists`)과 실제로
        // 걷어내는 손(`remove_stashed_leaf`)이 어긋나면, PTY 없는 자리가 빈 pane 으로
        // 화면에 그대로 남는다 — 2026-08-11 실측 버그. 이 짝을 못박는다.
        let leaf = |id: &str| kasa_pty::PtyLayout::Leaf {
            pane_id: id.to_string(),
        };
        let mut slot = Some(kasa_pty::PtyLayout::Split {
            dir: kasa_pty::SplitDir::Horizontal,
            ratio: 0.5,
            a: Box::new(leaf("%1")),
            b: Box::new(kasa_pty::PtyLayout::Split {
                dir: kasa_pty::SplitDir::Vertical,
                ratio: 0.5,
                a: Box::new(leaf("%2")),
                b: Box::new(leaf("%3")),
            }),
        });
        // 중첩 깊이와 무관하게 찾는다 — 실제로 빈 칸이 남았던 자리가 깊이 2였다.
        assert!(App::stashed_leaf_exists(slot.as_ref(), "%3"));
        assert!(!App::stashed_leaf_exists(slot.as_ref(), "%9"));
        // 찾았다면 반드시 걷어낼 수 있어야 한다. 어긋나면 reap 이 매 틱 같은 id 를
        // 유령으로 판정하고도 못 지운다.
        assert!(App::remove_stashed_leaf(&mut slot, "%3"));
        assert!(!App::stashed_leaf_exists(slot.as_ref(), "%3"));
        assert!(App::stashed_leaf_exists(slot.as_ref(), "%2"));
        // 마지막 leaf 까지 걷으면 슬롯째 비고, 빈 슬롯·없는 대상 조회도 안전하다.
        assert!(App::remove_stashed_leaf(&mut slot, "%1"));
        assert!(App::remove_stashed_leaf(&mut slot, "%2"));
        assert!(slot.is_none());
        assert!(!App::stashed_leaf_exists(slot.as_ref(), "%1"));
        assert!(!App::remove_stashed_leaf(&mut slot, "%1"));
    }
}

#[cfg(test)]
mod orphan_leaf_tests {
    use super::{cell_rekey, leaf_is_orphan, pane_shows_anything, PaneState, PaneTab, Workspace};

    #[test]
    fn primary_eof_with_siblings_is_a_tab_close_not_a_cell_close() {
        let tab = |id: &str| PaneTab { pid: Some(id.into()), ..Default::default() };
        let mut ws = Workspace::default();
        ws.panes.insert("%1".into(), PaneState { tabs: vec![tab("%1"), tab("%2")], ..Default::default() });
        ws.rebuild_pid_map();
        assert_eq!(super::finished_tab_slot(&ws, "%1"), Some(("%1".into(), 0)));
        assert_eq!(super::finished_tab_slot(&ws, "%2"), Some(("%1".into(), 1)));
        ws.panes.get_mut("%1").unwrap().tabs.remove(0);
        ws.rebuild_pid_map();
        assert_eq!(super::finished_tab_slot(&ws, "%1"), None, "late primary EOF owns no remaining tab");
        assert_eq!(cell_rekey(&ws, "%1"), Some("%2".into()));
        ws.panes.clear();
        ws.panes.insert("%2".into(), PaneState { tabs: vec![tab("%2")], ..Default::default() });
        ws.rebuild_pid_map();
        assert_eq!(super::finished_tab_slot(&ws, "%2"), None, "last tab closes its cell");
    }

    /// pid 없는 첫 탭(칸 제 셸)이 끝나도 형제 탭은 한 칸에 남는다 — 이름을 채워야 탭 닫기 길을 탄다.
    #[test]
    fn a_pidless_primary_tab_closes_as_a_tab_and_keeps_its_siblings_together() {
        let tab = |pid: Option<&str>| PaneTab { pid: pid.map(str::to_string), ..PaneTab::default() };
        let mut ws = Workspace::default();
        ws.panes.insert("%35".into(), PaneState { tabs: vec![tab(None), tab(Some("%23")), tab(Some("%12"))], ..PaneState::default() });
        ws.panes.insert("%5".into(), PaneState { tabs: vec![tab(None)], ..PaneState::default() });
        ws.rebuild_pid_map();
        assert_eq!(super::finished_tab_slot(&ws, "%35"), None, "이름 없는 첫 탭은 칸 통째 닫기로 빠진다");
        super::name_own_tab(&mut ws, "%35");
        assert_eq!(super::finished_tab_slot(&ws, "%35"), Some(("%35".into(), 0)));
        ws.panes.get_mut("%35").unwrap().tabs.remove(0);
        ws.rebuild_pid_map();
        assert_eq!(cell_rekey(&ws, "%35").as_deref(), Some("%23"), "남은 탭은 한 칸으로 이름만 바뀐다");
        super::name_own_tab(&mut ws, "%5");
        assert_eq!(ws.panes["%5"].tabs[0].pid, None, "탭 하나뿐인 칸은 손대지 않는다");
    }

    /// 제 셸 탭을 잃고 남의 탭만 품은 칸은 첫 탭 이름으로, 제 탭이 있거나 아직 pid 를 못 받은 칸은 그대로.
    #[test]
    fn a_cell_without_its_own_tab_takes_the_first_tab_name() {
        let tab = |pid: Option<&str>| PaneTab { pid: pid.map(str::to_string), ..PaneTab::default() };
        let mut ws = Workspace::default();
        ws.panes.insert("%19".into(), PaneState { tabs: vec![tab(Some("%7")), tab(Some("%9"))], ..PaneState::default() });
        ws.panes.insert("%4".into(), PaneState { tabs: vec![tab(Some("%4")), tab(Some("%8"))], ..PaneState::default() });
        ws.panes.insert("%5".into(), PaneState { tabs: vec![tab(None)], ..PaneState::default() });
        assert_eq!(cell_rekey(&ws, "%19").as_deref(), Some("%7"));
        assert_eq!(cell_rekey(&ws, "%4"), None, "제 셸 탭이 있다");
        assert_eq!(cell_rekey(&ws, "%5"), None, "첫 프레임 전");
        ws.panes.insert("%7".into(), PaneState::default());
        assert_eq!(cell_rekey(&ws, "%19"), None, "그 이름의 칸이 이미 있으면 안 바꾼다");
    }

    /// 탭이 하나도 없는 칸은 그리드가 있어도 그릴 것이 없다 — 걷어야 할 빈 껍데기.
    #[test]
    fn a_cell_with_no_tabs_shows_nothing() {
        let mut ws = Workspace::default();
        ws.panes.insert("%19".into(), PaneState { tabs: Vec::new(), ..PaneState::default() });
        ws.panes.insert("%4".into(), PaneState::default());
        assert!(!pane_shows_anything(&ws, "%19"));
        assert!(pane_shows_anything(&ws, "%4"));
        assert!(!pane_shows_anything(&ws, "%99"));
        assert!(leaf_is_orphan(false, pane_shows_anything(&ws, "%19"), false), "PTY 도 탭도 없는 칸은 걷는다");
    }

    /// 2026-08-24: 숨긴 pane 의 낡은 레코드가 같은 번호를 물려받은 **산 pane** 의
    /// 자원을 놓으면서 트리는 안 걷어, 클릭도 안 되는 검은 사각형이 남았다.
    /// 그 자리를 걷는 판정이 이것 — 한쪽만 보도록 되돌리면 여기서 깨진다.
    #[test]
    fn only_a_leaf_with_neither_shell_nor_grid_is_a_ghost() {
        assert!(
            leaf_is_orphan(false, false, false),
            "셸도 그리드도 없으면 유령이다"
        );
        // 갓 split 한 pane — PTY 는 붙었고 첫 ScreenUpdate 가 아직 안 왔다.
        assert!(
            !leaf_is_orphan(true, false, false),
            "갓 태어난 pane 을 걷으면 안 된다"
        );
        // 이미지·마크다운·웹 pane — 셸이 원래 없다.
        assert!(
            !leaf_is_orphan(false, true, false),
            "PTY 없는 파일 pane 을 걷으면 안 된다"
        );
        assert!(!leaf_is_orphan(true, true, true), "평범한 셸 pane");
    }

    /// 2026-08-25: 셸이 죽었는데 **그리드가 남아** 마지막 프레임을 30분 넘게 띄운 채
    /// 앉아 있던 자리(`Puzzling… (16m 29s)` 고정). 그리드가 있다는 이유로 산 것으로
    /// 보면 이 자리를 영영 못 걷고, board 에도 안 잡혀 사용자는 치울 방법이 없다.
    #[test]
    fn a_terminal_whose_shell_died_is_a_ghost_even_with_a_grid() {
        assert!(
            leaf_is_orphan(false, true, true),
            "터미널 그리드인데 셸이 없으면 마지막 프레임을 박제한 사진이다"
        );
    }

    /// 위 판정을 `!has_pty` 하나로 줄이면 웹·파일 pane 이 죽는다 — 그쪽은 PTY 가
    /// 원래 없는 것이 정상이라 `grid_needs_pty` 가 거짓이어야 한다.
    #[test]
    fn a_file_pane_never_becomes_a_ghost_just_for_lacking_a_shell() {
        assert!(
            !leaf_is_orphan(false, true, false),
            "웹·이미지·마크다운 pane 은 셸이 없어도 산 것"
        );
    }
}

#[cfg(test)]
mod rect_layout_tests {
    use super::*;

    fn cells(v: &[(&str, [f32; 4])]) -> Vec<(String, [f32; 4])> {
        v.iter().map(|(id, r)| (id.to_string(), *r)).collect()
    }

    #[test]
    fn rebuilds_a_guillotine_layout_with_source_ratios() {
        let tree = layout_from_rects(&cells(&[
            ("%1", [0.0, 0.0, 0.5, 1.0]),
            ("%2", [0.5, 0.0, 0.5, 0.5]),
            ("%3", [0.5, 0.5, 0.5, 0.5]),
        ])).unwrap();
        assert_eq!(tree.leaves(), ["%1", "%2", "%3"]);
        let rects = tree.leaf_rects(1000, 1000);
        assert_eq!(rects[0], ("%1".into(), 0, 0, 500, 1000));
        assert_eq!(rects[2].2, 500);
        let kasa_pty::PtyLayout::Split { dir, ratio, .. } = &tree else { panic!("split") };
        assert_eq!(*dir, kasa_pty::SplitDir::Horizontal);
        assert!((ratio - 0.5).abs() < 0.01);
    }

    #[test]
    fn tolerates_rounding_and_refuses_pinwheels() {
        assert!(layout_from_rects(&cells(&[
            ("%1", [0.0, 0.0, 0.34, 1.0]),
            ("%2", [0.33, 0.0, 0.67, 1.0]),
        ])).is_some());
        assert!(layout_from_rects(&cells(&[
            ("%1", [0.0, 0.0, 0.6, 0.4]),
            ("%2", [0.6, 0.0, 0.4, 0.6]),
            ("%3", [0.4, 0.6, 0.6, 0.4]),
            ("%4", [0.0, 0.4, 0.4, 0.6]),
        ])).is_none());
        assert!(layout_from_rects(&[]).is_none());
    }
}

/// 최소화된 창에서 잰 칸 대신 쓸 값. 윈도는 최소화하면 창 크기를 0×0 으로 알리는데, 그 값으로 재면 모든 칸이
/// 최소 폭(`GRID_MIN_COLS` 를 칸 수로 나눈 것)으로 접혀 claude 화면이 한 줄 서너 글자가 된다 — 다른 기기 거울에도
/// 그대로 비친다. 마지막으로 잰 칸을 두고, 한 번도 못 쟀으면 기본 80×24.
fn kept_cells(size: (u32, u32), minimized: bool, seen: (u16, u16)) -> Option<(u16, u16)> {
    (minimized || size.0 == 0 || size.1 == 0).then_some(if seen == (0, 0) { (80, 24) } else { seen })
}

#[cfg(test)]
mod minimized_window_tests {
    use super::kept_cells;

    #[test]
    fn a_minimized_window_keeps_the_last_measured_cells() {
        assert_eq!(kept_cells((0, 0), true, (212, 58)), Some((212, 58)), "윈도 최소화 = 0×0");
        assert_eq!(kept_cells((0, 0), false, (212, 58)), Some((212, 58)), "최소화 표시 없이 0 만 와도");
        assert_eq!(kept_cells((2880, 1800), true, (212, 58)), Some((212, 58)), "맥 독으로 내린 창");
        assert_eq!(kept_cells((0, 0), true, (0, 0)), Some((80, 24)), "한 번도 못 쟀으면 기본");
        assert_eq!(kept_cells((2880, 1800), false, (212, 58)), None, "보이는 창은 지금 크기로 잰다");
    }
}
