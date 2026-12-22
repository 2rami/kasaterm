//! GPU 렌더 패스 — App 렌더 메서드(cell-renderer 파이프라인 + chrome 오버레이).
//! main.rs 의 impl App 에서 분리. struct App·자유함수·타입은 crate root 그대로 참조.
use super::*;
use kasa_gridview::trail::Trail;
use crate::{confirm_card::Button, icon_tooltip::Tip, pane_signal::PaneSignal, shortcuts::Shortcut};
pub(crate) use crate::screenread::*;
pub(crate) use crate::sprites::*;

#[path = "pane_identity.rs"]
pub(crate) mod pane_identity;
use pane_identity::{MachineIdentity, PaneIdentity};
#[path = "terminal_scene.rs"]
pub(crate) mod terminal_scene;
#[path = "account_popover.rs"]
mod account_popover;
pub(crate) mod file_tree_column;
mod side_column;
pub(crate) mod sidebar;
mod status_bar;

#[derive(Clone, Copy)]
struct AccountSettings<'a> {
    claude: &'a String,
    claude_list: &'a [socket::ClaudeAccount],
    codex: &'a String,
    codex_list: &'a [socket::CodexAccount],
}

/// 슬롯 id → (한도 배지, 로그인 상태). `&self` 메서드로 구하므로 GPU 를 빌리기 전에 읽어 둔다.
type ClaudeObservations = HashMap<String, (Option<crate::UsageBadge>, &'static str)>;

fn pane_action_tip(action: ActionKind, alternate: bool) -> Option<Tip> {
    Some(match action {
        ActionKind::ChatView if alternate => Tip::name("풀스크린으로 보기"),
        ActionKind::ChatView => Tip::name("그려서 보기"),
        ActionKind::NewTab => Tip::name(if cfg!(windows) { "셸 선택 · 새 탭" } else { "새 탭" }),
        ActionKind::SplitH => Tip::shortcut("좌우로 나누기", Shortcut::SplitColumns),
        ActionKind::SplitV => Tip::shortcut("위아래로 나누기", Shortcut::SplitRows),
        ActionKind::ToggleHeader => Tip::name(if alternate { "칸 머리 숨기기" } else { "칸 머리 보이기" }),
        ActionKind::ToggleZoom => Tip::name(if alternate { "크게 보기 해제" } else { "크게 보기" }),
        ActionKind::RefreshRenderer => Tip::shortcut("화면 새로고침", Shortcut::RefreshRenderer),
        ActionKind::Undock => Tip::name(if cfg!(target_os = "macos") { "칸 띄우기" } else { "별도 창으로" }),
        ActionKind::Close => Tip::name("칸 닫기"),
        ActionKind::HandleMenu => Tip::name("칸 메뉴"),
        ActionKind::MdPopout => Tip::name("새 창"),
        ActionKind::WebBack => Tip::name("뒤로"),
        ActionKind::WebForward => Tip::name("앞으로"),
        ActionKind::WebReload if alternate => Tip::name("불러오기 중지"),
        ActionKind::WebReload => Tip::name("페이지 새로고침")
            .with_shortcut(cfg!(target_os = "macos").then_some(Shortcut::ReloadPage)),
        ActionKind::WebOpenExternal => Tip::name("기본 브라우저에서 열기"),
        ActionKind::InfoColumn if alternate => Tip::name("정보 칼럼 닫기"),
        ActionKind::InfoColumn => Tip::name("정보 칼럼 열기"),
        ActionKind::MdRender | ActionKind::MdRaw | ActionKind::MdSave | ActionKind::WebAddress => return None,
    })
}

/// ⋮ 메뉴의 단추(아이콘·동작). 그리는 막대와 맥 NSMenu 가 같이 쓴다.
/// `chat` 은 대화로 볼 수 있는 학생 칸일 때 지금 대화로 보는 중인지.
pub(crate) fn handle_menu_items(chat: Option<bool>, header_visible: bool, term_tab: bool, lite: bool) -> Vec<(&'static str, ActionKind)> {
    let chat_icon = if chat == Some(true) { "fullscreen" } else { "paintbrush" };
    let hdr_icon = if header_visible { "panel-top" } else { "panel-top-dashed" };
    let items = [
        (chat_icon, ActionKind::ChatView),
        ("plus", ActionKind::NewTab),
        // columns-2(세로선=좌우 2칸) → Horizontal(right),
        // rows-2(가로선=상하 2칸) → Vertical(bottom). 아이콘이
        // 곧 결과 배치다 — SplitDir 이름과는 반대 매핑.
        ("columns-2", ActionKind::SplitH),
        ("rows-2", ActionKind::SplitV),
        (hdr_icon, ActionKind::ToggleHeader),
        ("maximize", ActionKind::ToggleZoom),
        ("rotate-cw", ActionKind::RefreshRenderer),
        ("external-link", ActionKind::Undock),
        ("x", ActionKind::Close),
    ];
    // lite 의 ⋮ 는 새 탭·쪼개기·최대화·닫기뿐 — 헤더 토글은
    // 걷어낸 크롬이고, 별도창·렌더러 새로고침은 본판의 일이다.
    items
        .into_iter()
        .filter(|(_, a)| term_tab || *a != ActionKind::Undock)
        .filter(|(_, a)| (chat.is_some() && !lite) || *a != ActionKind::ChatView)
        .filter(|(_, a)| {
            !lite || !matches!(a, ActionKind::ToggleHeader | ActionKind::RefreshRenderer | ActionKind::Undock)
        })
        .collect()
}

/// ⋮ 메뉴 항목의 이름·단축키 — 그리는 막대의 툴팁과 맥 NSMenu 의 글이 같다.
pub(crate) fn handle_menu_tip(action: ActionKind, chat: Option<bool>, header_visible: bool, zoomed: bool) -> Option<Tip> {
    let alternate = match action {
        ActionKind::ChatView => chat == Some(true),
        ActionKind::ToggleHeader => header_visible,
        ActionKind::ToggleZoom => zoomed,
        _ => false,
    };
    pane_action_tip(action, alternate)
}

fn terminal_preedit_for_active<'a>(
    preedit: &'a str,
    owner_surface: Option<&str>,
    active_surface: Option<&str>,
) -> &'a str {
    match owner_surface {
        Some(owner) if active_surface == Some(owner) => preedit,
        _ => "",
    }
}

thread_local! {
    /// 빠지는 사이드바 줄 — 칸이 닫히면 그 줄의 내용도 사라지므로 지난 장면의 줄을 쥔다.
    static SIDEBAR_LEAVING: std::cell::RefCell<crate::motion::Leaving<SidebarRowInfo>> = Default::default();
}

/// 빠지는 사이드바 줄이 아직 흐려지는 중인가 — 그동안 장면을 부른다.
pub(crate) fn sidebar_rows_fading() -> bool {
    SIDEBAR_LEAVING.with(|l| l.borrow().fading())
}

/// 펼친 방의 pane 줄 하나를 그리는 데 필요한 것 전부 — 페인트 루프가 `g`
/// (=&mut self.gpu) 를 잡고 있어 `self` 를 다시 읽을 수 없으므로 미리 뜬 스냅샷이다.
/// 튜플로 두다 필드가 여섯이 되면서 `.3`/`.4` 가 무엇인지 호출부에서 안 읽혀 이름을 달았다.
/// 카드 덱 한 장이 **누구의 무슨 자리**인지. 덱은 지금까지 장 수만 말하고 누가
/// 들어있는지는 못 말했다(2026-08-24 지시). 계단이 1.5~4.5px 라 얼굴은 못 넣고
/// 색만 들어가므로, 이름은 마우스를 올렸을 때 목록으로 편다.
#[derive(Clone)]
struct TabPeek {
    /// 그 탭의 학생. claude 가 실제로 도는 탭만 갖는다(`display_tab_char` 관문).
    who: Option<String>,
    /// 그 탭의 이름 — 붙인 제목, 없으면 OSC, 없으면 프로세스 이름.
    label: String,
    /// 지금 보이는 탭. 덱의 앞장이자 목록에서 표시할 줄.
    active: bool,
}

#[derive(Clone)]
struct SidebarRowInfo {
    /// 목록 줄(두 줄)의 글 — 세션 이름과 차례. 둘째 줄 띠·시간은 아래 칸들에서 온다.
    student: crate::sidebar_pulse::RowStudent,
    /// 배정 학생명(얼굴용). claude 가 안 붙은 pane 은 빈 문자열.
    who: String,
    /// 이 칸에서 도는 학생 하네스(claude·codex) — 학생 얼굴이 없을 때 그 자리에 로고를 놓는다.
    agent: String,
    /// 칸 id. 로고 칸이 여럿일 때 색 순번을 가르는 열쇠.
    pane: String,
    /// 줄에 적는 것 — 그 pane 이 지금 무엇인가(claude · zsh · 편집기…).
    label: String,
    /// 오른쪽 끝 상태 점 색(`pane_state_color`).
    color: [u8; 4],
    /// 지금 보고 있는 pane.
    is_cur: bool,
    /// 못 본 완료 — 강조색으로 느리게 숨쉰다.
    alert: bool,
    /// 승인·입력을 기다리는 중 — 줄 끝 점이 주황으로, 두 배 빠르게 깜빡인다.
    waiting: bool,
    /// 사람이 이 방을 보러 와서 깜빡임을 멈춘 pane — 위 두 표시가 깜빡이지 않고 멈춰 선다.
    quiet: bool,
    /// 칸의 상태와, 오류가 난 순간의 흔들림(가로 px).
    signal: Option<PaneSignal>,
    shake: f32,
    /// 에이전트가 오류 복구를 기다리는 중 — 미니맵에만 빨간 삼각형으로 표시한다.
    error: bool,
    /// 멈춘 턴의 실제 문구 — 목록 줄 둘째 줄이 그대로 말한다.
    trouble: Option<String>,
    /// 지금 도는 중 — 학생이 걷는다. 기다리는 중은 여기 안 든다(그건 멈춘 것이다).
    busy: bool,
    /// 사이드바에서 숨긴 pane — 화면엔 없지만 PTY 는 돈다. 흐리게 + 아이콘으로
    /// 그려 「없는 것」이 아니라 「치워 둔 것」임을 말한다.
    stashed: bool,
    retention_label: Option<&'static str>,
    /// 학생 얼굴이 없을 때 칸이 무엇인지 말하는 아이콘 — 웹 pane 은 globe,
    /// 이미지는 image, md 는 file-text, 그 외 terminal. 이게 없으면 미니맵이
    /// 웹 pane 도 터미널이라고 거짓말한다.
    icon: &'static str,
    /// pane **안의 탭 수**. 배치도 칸은 pane 하나당 하나뿐이고 활성 탭만
    /// 대표하므로, 이게 없으면 한 pane 에 학생이 셋 들어 있어도 화면 어디에도
    /// 흔적이 없다(사용자 2026-08-20 「탭 안에 있으면 … 미니맵에 겹친다든지」).
    /// 1 이면 지금까지와 완전히 같은 그림 — 거의 모든 pane 이 그렇다.
    ///
    /// **모든 탭이 한 자리씩 차지한다.** 학생을 못 찾는 탭(이미지·md·웹, 아직
    /// claude 가 안 뜬 자리)도 `who: None` 으로 남는다 — 빼면 장 수가 틀어지고,
    /// 덱은 장 수부터 말하는 그림이다.
    tab_peeks: Vec<TabPeek>,
    /// 눈에 보이는 일은 없는데 백그라운드 셸·Monitor 가 도는 중.
    /// **`busy` 와 배타적이다** — `refresh_pane_activity` 가 `busy` 면 아예
    /// false 를 넣는다. 그래서 이걸 배치도 칸에 그려도 걷기와 겹칠 수가 없다.
    bg_active: bool,
    /// compact 진행률(%). 걷기로는 「얼마나 남았나」가 절대 안 읽히므로
    /// 이것만은 걷는 칸에도 함께 그린다 — 되풀이가 아니라 걷기가 못 하는 말이다.
    compact_pct: Option<u8>,
    /// 지금 도는 일이 시작된 뒤로 흐른 초(`busy_since`, input.rs 가 잡는다).
    /// 걷기·쓸림바는 **도는 중이라는 사실**만 말해서, 2분짜리와 40분짜리가
    /// 화면에서 완전히 같아 보였다(사용자 2026-08-24). 기다리는 중은 여기 안 든다
    /// — 그건 멈춘 것이고, 멈춘 시간이 차오르면 「일하는 줄」 알고 지나친다.
    ///
    /// Instant 가 아니라 **초로 접어** 싣는다. 이 구조체는 페인트 직전 스냅샷이라
    /// 한 프레임 안에서 두 번 재면 두 값이 나오고, 그러면 같은 pane 의 칸과 줄이
    /// 서로 다른 시간을 말할 수 있다.
    busy_secs: Option<u64>,
    /// 원격 pane 이면 그 기계 이름. 페인트 루프는 self 를 못 읽으므로(2887 주석)
    /// 여기서 프레임당 1회 떠 둔다.
    machine: Option<String>,
    /// 보이는 정도(0..1) — 접고 펴는 방이거나 갓 생긴 줄·칸이면 흐림에서 떠오른다.
    fade: f32,
    /// 높이가 가라앉는 카드 — 이 사각으로 잘라 그린다.
    clip: Option<(f32, f32, f32, f32)>,
}

/// 도는 시간을 칸에 얹을 짧은 말로. **1분 미만은 None** — 잠깐 도는 일에까지 숫자가
/// 붙으면 배치도가 시계판이 되고, 정작 갈라 보이고 싶던 「오래 도는 것」이 그 숫자들
/// 사이에 묻힌다(사용자 2026-08-24 「오래 걸릴수록 눈에 띄게」).
///
/// **두 시간까지 분으로 버틴다.** 「90분」이 「1시간」보다 정보가 많고, 무엇보다
/// 한 시간에서 단위를 갈면 99분 다음이 「1시간」이 되어 **화면의 숫자가 거꾸로
/// 간다** — 오래 도는 것을 갈라 보려고 붙인 표시가 정작 그 자리에서 뒤집힌다.
/// 두 시간에서 갈면 「119분 → 2시간」이라 값이 줄지 않는다.
///
/// 시간대는 내림이다(올림하면 2시간 1분이 「3시간」이 되어 실제보다 오래 도는
/// 것처럼 읽힌다).
fn elapsed_label(secs: u64) -> Option<String> {
    match secs {
        s if s < 60 => None,
        s if s < 7200 => Some(format!("{}분", s / 60)),
        s => Some(format!("{}시간", s / 3600)),
    }
}

/// 배치도 칸 바닥의 진행 띠 — 높이와 그 아래 여백.
pub(crate) const MINI_BAR_H: f32 = 2.0;
pub(crate) const MINI_BAR_PAD: f32 = 2.0;
/// 걷는 학생 상자가 얼굴보다 큰 몫(위 2 + 아래 2). 원본이 정사각 전신이라
/// `draw_student_walk` 은 얼굴 상자를 4px 키워 그린다 — 자리를 셈할 때도 그만큼 본다.
const MINI_WALK_PAD: f32 = 4.0;

/// 그 칸에 띠를 그릴 수 있나. **얼굴 배치와 띠 그리기가 같은 답을 써야 한다** —
/// 갈리면 자리를 안 비운 칸에 띠가 서거나(발밑에 겹친다) 빈 자리에 아무것도 안 온다.
///
/// 높이 하한이 띠·여백·걷기 상자(얼굴 최소 10 + 4)의 합이다. 그보다 좁은 칸은
/// 띠를 포기한다 — 2px 띠를 우겨넣느니 학생이 온전한 쪽이 낫고, 그런 칸은 얼굴이
/// 이미 칸을 꽉 채워 띠가 읽히지도 않는다.
pub(crate) fn minimap_has_bar(mw: f32, mh: f32) -> bool {
    mw > 10.0 && mh > MINI_BAR_H + MINI_BAR_PAD + 10.0 + MINI_WALK_PAD
}

/// 칸 안 얼굴 상자 `(x, y, 변)` — 띠 자리를 뺀 나머지의 중앙.
///
/// 띠가 **실제로 서는 동안만** 자리를 빼면 걷기 시작·끝마다 얼굴이 튀므로, 띠를
/// 그릴 수 있는 칸이면 도는 중이든 아니든 늘 뺀다.
/// 점선 사각 — 배치도의 「별도창」 칸 테두리. 실선 칸(트리 안)과 한눈에 갈리도록
/// 3px 긋고 2px 쉰다. 얇은 1px 선을 gpu.rect 조각으로 잇는다.
pub(crate) fn dashed_rect(g: &mut gpu::GpuRenderer, x: f32, y: f32, w: f32, h: f32, col: [u8; 4]) {
    const ON: f32 = 3.0;
    const OFF: f32 = 2.0;
    let mut t = 0.0;
    while t < w {
        let seg = ON.min(w - t);
        g.rect(x + t, y, seg, 1.0, col);
        g.rect(x + t, y + h - 1.0, seg, 1.0, col);
        t += ON + OFF;
    }
    let mut t = 0.0;
    while t < h {
        let seg = ON.min(h - t);
        g.rect(x, y + t, 1.0, seg, col);
        g.rect(x + w - 1.0, y + t, 1.0, seg, col);
        t += ON + OFF;
    }
}

pub(crate) fn minimap_face_box(mx: f32, my: f32, mw: f32, mh: f32) -> (f32, f32, f32) {
    crate::sidebar_map::layout((mx, my, mw, mh)).face
}

/// 오래 도는 것일수록 눈에 띄게 — 색과 굵기로 세 단(사용자 2026-08-24 조건).
/// 흐린 회색으로 시작해 accent 굵은 글씨로 끝난다. 크기를 키우는 길도 있었지만
/// 칸이 40px 대라 한 단만 키워도 얼굴을 밀어낸다.
fn elapsed_style(secs: u64) -> ([u8; 4], bool) {
    match secs {
        s if s < 600 => (theme::text_mute(), false),
        s if s < 1800 => (theme::text_dim(), false),
        _ => (theme::accent(), true),
    }
}

/// 진행 띠 끝에 붙는 경과 시간 `(글, 색, 굵게)` — 도는 중이거나 백그라운드가 돌 때만.
/// 배치도 칸과 사이드바 목록 줄이 같은 값을 같은 단계로 보이게 한 곳에서 판다.
pub(crate) fn elapsed_mark(busy_secs: Option<u64>, running: bool) -> Option<(String, [u8; 4], bool)> {
    let secs = busy_secs.filter(|_| running)?;
    let (color, bold) = elapsed_style(secs);
    Some((elapsed_label(secs)?, color, bold))
}

/// 배치도 칸의 바탕·테두리·상태 — 이 기기 칸과 다른 기기 칸이 같은 그림을 쓴다. `edge` 는 상태가 없을 때의 테두리
/// 색이고, 부르는 상태가 그것을 가져간다 — 「내가 여기 있다」보다 「나를 기다린다」가 급한 소식이다.
pub(crate) fn map_cell(
    g: &mut gpu::GpuRenderer,
    (x, y, w, h): (f32, f32, f32, f32),
    edge: [u8; 4],
    cur: bool,
    signal: Option<PaneSignal>,
    quiet: bool,
) {
    round_rect(g, x, y, w, h, 2.0, signal.and_then(PaneSignal::solid_edge).unwrap_or(edge));
    if w <= 5.0 || h <= 5.0 {
        return;
    }
    // 고른 칸도 테두리로만 말한다. 통으로 칠하면 칸이 하나인 방에서 카드 머리 아래가 통짜 색 덩어리가 된다(실측).
    let inner = (x + 1.5, y + 1.5, w - 3.0, h - 3.0);
    round_rect(g, inner.0, inner.1, inner.2, inner.3, 1.5, theme::panel_bg());
    if let Some(s) = signal {
        if let Some(col) = s.fill(quiet) {
            round_rect(g, inner.0, inner.1, inner.2, inner.3, 1.5, col);
        }
        s.paint_edge(g, (x, y, w, h), cur);
    }
}

/// 배치도 칸·목록 줄 오른쪽 끝 작은 글 — 압축 중이면 그 몫(끝이 있는 일이라 숫자로 말한다), 아니면 도는 시간.
/// 일하는 중 자체는 걷는 학생·움직이는 로고가 말하므로 띠를 따로 긋지 않는다(2026-12-21 「프로세스바는 다 빼고
/// 스프라이트로만」).
pub(crate) fn activity_text(busy_secs: Option<u64>, running: bool, compact_pct: Option<u8>) -> Option<(String, [u8; 4], bool)> {
    match compact_pct {
        Some(p) => Some((format!("{p}%"), theme::accent(), true)),
        None => elapsed_mark(busy_secs, running),
    }
}

impl App {

    /// Phase 2a path. Collects every pane's live cell grid and hands
    /// it to the cell-renderer pipeline. Chrome (sidebar, tabs,
    /// headers, cursor block, selection, preedit) is intentionally
    /// not drawn yet — Phase 2b+ will reattach those via the same
    /// pipeline / atlas.
    /// Self-only snapshot used by `kasa_gridview::overlay::paint`. Built before
    /// we borrow `self.gpu` mutably so the renderer pass can run
    /// without a re-entrant `&self` read. All coordinates here are
    /// already cell-space — the renderer-side helper applies cell
    /// metric multiplication.
    fn gpu_overlay_snapshot(&self) -> GpuOverlay {
        // 터미널 오버레이는 조합기 주인이 터미널일 때만 그린다. 편집기가 조합 중인데
        // 포커스만 터미널로 옮겨진 순간(클릭 직후, 아직 아무 키도 안 친 상태)
        // 남의 조합 글자를 터미널 커서에 그리게 된다.
        //
        // **화이트리스트로 둔다.** 크롬 쪽 입력칸(git 커밋·파일트리·방 이름·경로 검색)은
        // 전부 자기 자리에 프리에딧을 그리므로, 빠뜨린 갈래가 하나라도 있으면 같은 글자가
        // 그 칸과 터미널 커서에 이중으로 뜬다. 목록에 없는 새 필드가 생겨도 안 새게.
        let active_surface = self.target_surface();
        let terminal_owner = self.os_ime_surface.as_deref().or_else(|| {
            self.ime_focus
                .as_ref()
                .and_then(crate::ImeFocus::terminal_surface)
        });
        let preedit_text = terminal_preedit_for_active(
            &self.preedit,
            terminal_owner,
            active_surface.as_deref(),
        )
        .to_string();
        let commit_overlay = self.commit_overlay.clone();
        // Active pane's font multiplier — the overlay anchors to this same
        // pane (see pane_origin below), so its cell size must match the
        // pane's zoomed glyphs, not the base grid.
        let pane_font_scale = self
            .target_pane()
            .map(|id| self.pane_display_scale(&self.ws.lock().unwrap(), &id))
            .unwrap_or(1.0);
        let snap = {
            let ws = self.ws.lock().unwrap();
            let leaves = self.effective_leaf_rects(&ws);
            ws.active_pane.as_ref().and_then(|id| {
                ws.panes.get(id).and_then(|pane| {
                    let (_, card) = leaves.iter().find(|(visible, _)| visible == id)?;
                    let body = self.pane_body_rect(*card, pane.header_px());
                    let tab_pid = ws.active_tab_pid(id);
                    let cursor_color = ws
                        .pane_character
                        .get(&tab_pid)
                        .and_then(|name| {
                            theme::character_accent_n(
                                name,
                                theme::character_ordinal(&ws.pane_character, &tab_pid),
                            )
                        })
                        .unwrap_or_else(theme::cursor);
                        let cursor_color = theme::cursor_on_pane(cursor_color);
                    // Preedit sits exactly on the reported PTY cursor —
                    // that's where the next char lands. We used to bump
                    // the column to the row's last filled cell to dodge
                    // tail padding, but a TUI's grey placeholder ("Type
                    // something") counts as filled, so that dragged the
                    // composing syllable past it to the line's end. The
                    // cursor column is already correct (incl. trailing
                    // spaces the PTY echoes), so trust it directly.
                    // Image/markdown panes have no PTY cursor — their terminal
                    // block cursor stays hidden (the Raw editor draws its own).
                    let (raw_row, raw_col, source_vis, source_cols, cur_w) = match pane.term() {
                        Some(t) => (
                            t.cursor_row,
                            t.cursor_col,
                            t.cursor_visible,
                            t.cells.first().map(|r| r.len()).unwrap_or(80) as u16,
                            cursor_cell_width(&t.cells, t.cursor_row, t.cursor_col),
                        ),
                        None => (0, 0, false, 80, 1),
                    };
                    let shift = self.pane_view_shift.get(id);
                    // 대화로 보는 칸은 바닥을 그 칸 폭으로 다시 지어 원본 커서가 다른 칸에 선다(chat_view.rs).
                    let chat = self.chat_view_cursor(id);
                    let position = match &chat {
                        Some((at, _)) => *at,
                        None => shift.map(|view| view.display_pos(raw_row as usize, raw_col as usize))
                            .unwrap_or(Some((raw_row as usize, raw_col as usize))),
                    };
                    let (cur_row, cur_col) = position.map(|(row, col)| (row as u16, col as u16))
                        .unwrap_or((0, 0));
                    let (fit_cols, fit_rows) = body.grid((self.cell.w, self.cell.h), pane_font_scale);
                    let cur_vis = source_vis && position.is_some() && cur_col < fit_cols && cur_row < fit_rows;
                    let cols = match chat {
                        Some((_, width)) => width.min(u16::MAX as usize) as u16,
                        None => shift.and_then(|view| view.projection.as_ref())
                            .and_then(|projection| projection.rows.first())
                            .map(|row| row.len().min(u16::MAX as usize) as u16)
                            .unwrap_or(source_cols),
                    };
                    let (base_row, base_col) = (cur_row, cur_col);
                    // Until the committed syllable's echo lands (cursor
                    // still where it was at commit time), draw the
                    // committed text in front of the preedit at that spot.
                    //
                    // PTY 가 없는 pane(편집기·이미지)은 위에서 (0,0) 을 기본으로
                    // 받는다. 거기에 조합 문자열을 그리면 **줄번호 거터 위에
                    // 유령**이 뜨고, raw 편집기는 자기 문서 캐럿에 preedit 을
                    // 따로 그리므로 같은 글자가 두 군데 보인다(사용자: "입력이
                    // 동시에 되고"). 터미널 오버레이는 터미널일 때만 그린다.
                    let ahead = active_surface.as_deref()
                        .and_then(|surface| crate::echo_predict::shown(surface, (raw_row, raw_col)))
                        .unwrap_or_default();
                    let (display, prow, pcol) = match &commit_overlay {
                        _ if pane.term().is_none() || cur_col >= fit_cols || cur_row >= fit_rows || position.is_none() => (String::new(), base_row, base_col),
                        Some((ctext, before, owner))
                            if active_surface.as_deref() == Some(owner.as_str())
                                && *before == (raw_row, raw_col) =>
                        {
                            (format!("{ahead}{ctext}{preedit_text}"), base_row, base_col)
                        }
                        _ => (format!("{ahead}{preedit_text}"), base_row, base_col),
                    };
                    Some((
                        cur_row,
                        cur_col,
                        cur_vis,
                        cols,
                        cur_w,
                        prow,
                        pcol,
                        display,
                        body.x,
                        body.y,
                        cursor_color,
                        pane.term().and_then(|t| t.cursor_style),
                    ))
                })
            })
        };
        let (
            cursor_row,
            cursor_col,
            cursor_visible,
            cols,
            cursor_w,
            preedit_row,
            preedit_col,
            preedit,
            pane_x,
            pane_y,
            cursor_color,
            requested_style,
        ) = snap.unwrap_or((
            0,
            0,
            false,
            80,
            1,
            0,
            0,
            preedit_text.clone(),
            0.0,
            0.0,
            theme::cursor(),
            None,
        ));
        GpuOverlay {
            cell_w: self.cell.w,
            cell_h: self.cell.h,
            pad_x: pane_x,
            pad_y: pane_y,
            cursor_row,
            cursor_col,
            cursor_w,
            cursor_shape: self.terminal_prefs.cursor_shape(self.cursor_shape, requested_style),
            cursor_thickness: self.cursor_thickness,
            cursor_rounded: self.terminal_prefs.cursor_rounded,
            cursor_draw_col: f32::from(cursor_col),
            cursor_color,
            cursor_visible,
            cols,
            blink_on: self.terminal_cursor_blink_on(Instant::now()),
            preedit,
            preedit_row,
            preedit_col,
            font_scale: pane_font_scale,
            copy_flash: None,
            marks: Vec::new(),
            suggestion: if active_surface.as_deref().is_some_and(|id| self.chat_view_showing(id))
                || self.target_pane().is_some_and(|id| self.chat_view_showing(&id))
            {
                String::new()
            } else {
                self.current_suggestion.clone().unwrap_or_default()
            },
        }
    }

    /// OS IME 후보창을 커서 칸에 붙인다. macOS 는 플랫폼 IME 자체를 끄고 우리가
    /// 조합하므로 해당 없고(`set_ime_allowed(false)`), 켜 두는 Windows·Linux 만
    /// 대상이다. 한 번도 안 부르면 좌표가 클라이언트 영역 원점이라 한자 변환·
    /// 후보 목록이 창 왼쪽 위 구석에 뜬다 — 조합 중인 글자와 딴 데.
    ///
    /// 좌표는 물리 픽셀(`self.cell` 이 이미 scale 반영). 프레임마다 Win32 를
    /// 때리지 않도록 칸이 바뀔 때만 보낸다.
    #[cfg(target_os = "macos")]
    fn sync_ime_cursor_area(&mut self, _ov: &GpuOverlay) {}

    #[cfg(not(target_os = "macos"))]
    fn sync_ime_cursor_area(&mut self, ov: &GpuOverlay) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let cw = ov.cell_w * ov.font_scale;
        let ch = ov.cell_h * ov.font_scale;
        // 조합 중이면 조합 시작 칸, 아니면 커서 칸.
        let (row, col) = if ov.preedit.is_empty() {
            (ov.cursor_row, ov.cursor_col)
        } else {
            (ov.preedit_row, ov.preedit_col)
        };
        let x = (ov.pad_x + col as f32 * cw).round() as i32;
        let y = (ov.pad_y + row as f32 * ch).round() as i32;
        if self.ime_cursor_px == Some((x, y)) {
            return;
        }
        self.ime_cursor_px = Some((x, y));
        window.set_ime_cursor_area(
            winit::dpi::PhysicalPosition::new(x, y),
            winit::dpi::PhysicalSize::new(cw.round() as u32, ch.round() as u32),
        );
    }

    /// `surface.capture` — pane 한 칸만 잘라 다음 프레임에 PNG 로 굽도록 무장한다.
    ///
    /// 좌표는 렌더가 셀을 놓는 식 그대로다(`render_frame_gpu` 의 pad_x/pad_y 와 같은
    /// 원점, 안쪽 여백 PANE_INNER 만 빼고 pane 상자 전체). 헤더 띠는 폐기돼(ghostty식,
    /// `layout.rs` 히트테스트 참조) 세로 보정이 없다. 프레임버퍼는 물리 픽셀이라
    /// 마지막에 scale 을 곱한다 — 안 곱하면 HiDPI 에서 좌상단 1/4 만 잘린다.
    ///
    /// ★ `pane` 이 **빈 문자열이면 창 전체**다. 프레임버퍼에는 사이드바·탭바·우측 칼럼이
    /// 이미 다 그려져 있고 pane 캡처가 위 오프셋으로 **일부러 잘라내던 것**이라, 크롭을
    /// 안 세우면(`capture_crop = None`) 그대로 창 한 장이 나온다. 에이전트가 제 UI 를
    /// 보려면 이 길이 필요하다 — pane 만 찍혀서는 사이드바가 어떻게 보이는지 알 수 없다.
    ///
    /// 알림 배너처럼 자체 렌더러를 가진 임시 창은 이 서피스에 없다.
    pub(crate) fn arm_pane_capture(
        &mut self,
        pane: &str,
        path: Option<String>,
        max_w: u32,
        reply: std::sync::mpsc::Sender<std::result::Result<serde_json::Value, String>>,
    ) {
        if self.gpu.is_none() {
            let _ = reply.send(Err("capture needs the gpu renderer".into()));
            return;
        }
        // 프레임당 한 장만 읽는다. 헤드리스 autocapture 와 겹치면 그쪽이 먼저다 —
        // 덮어쓰면 그 검증이 엉뚱한 pane 을 찍고 조용히 통과한다.
        if self.gpu.as_ref().is_some_and(|g| g.capture_next.is_some()) {
            let _ = reply.send(Err("another capture is already armed; retry".into()));
            return;
        }
        // 창 전체는 크롭을 안 세운다 — 아래 pane 갈래가 잘라내던 것을 안 자르는 것뿐이다.
        let crop = if pane.is_empty() {
            None
        } else {
            let Some(card) = self.visible_pane_rect(pane) else {
                // 줌 중이면 가려진 pane 은 rect 가 아예 없다. 「없는 pane」과 구분해
                // 답해야 부른 쪽이 줌을 풀 생각을 한다.
                let zoomed = self.live_zoom().is_some();
                // 활성 배치에 없어도 격자가 살아 있으면(다른 방의 pane) 화면 밖
                // 렌더로 **진짜 그림**을 찍는다 — termshot 폴백으로 밀리던 자리
                // (2026-09-02 나쵸 알림 사진 건). 줌은 기존 안내가 더 정확하다.
                if !zoomed {
                    if let Some(res) = self.capture_pane_offscreen(pane, path.clone(), max_w) {
                        let _ = reply.send(res);
                        return;
                    }
                }
                let _ = reply.send(Err(if zoomed {
                    format!("{pane} is hidden behind a zoomed pane")
                } else {
                    format!("no such pane: {pane}")
                }));
                return;
            };
            let s = self.effective_scale();
            Some(((card.x * s).round() as u32, (card.y * s).round() as u32,
                  (card.w * s).round().max(1.0) as u32, (card.h * s).round().max(1.0) as u32))
        };
        let path = path.unwrap_or_else(|| {
            let name = if pane.is_empty() {
                "kasaterm-window.png".to_string()
            } else {
                format!("kasaterm-capture-{}.png", pane.trim_start_matches('%'))
            };
            std::env::temp_dir()
                .join(name)
                .to_string_lossy()
                .into_owned()
        });
        if let Some(g) = self.gpu.as_mut() {
            g.capture_crop = crop;
            g.capture_max_w = max_w;
            g.capture_next = Some(path.clone());
        }
        self.pending_capture_reply.push((path, reply));
        if let Some(w) = self.window.as_ref() {
            w.request_redraw();
        }
    }
    /// 무장한 캡처가 실제로 파일로 떨어졌는지 확인하고 회신한다(렌더 직후 호출).
    pub(crate) fn settle_pane_captures(&mut self) {
        if self.pending_capture_reply.is_empty() {
            return;
        }
        // 아직 안 그려진 요청이 남아 있으면 이번엔 건너뛴다 — 무장이 그대로면
        // 렌더가 소비하지 않은 것이다.
        if self.gpu.as_ref().is_some_and(|g| g.capture_next.is_some()) {
            return;
        }
        for (path, reply) in std::mem::take(&mut self.pending_capture_reply) {
            let msg = match std::fs::metadata(&path) {
                Ok(m) if m.len() > 0 => Ok(serde_json::json!({
                    "path": path,
                    "bytes": m.len(),
                })),
                Ok(_) => Err(format!("capture wrote an empty file: {path}")),
                Err(e) => Err(format!("capture produced no file ({path}): {e}")),
            };
            let _ = reply.send(msg);
        }
    }

    /// 다른 방(비활성 window) pane 의 격자를 화면 밖에서 그려 PNG 로 — 기존
    /// capture(활성 프레임 크롭)가 원리적으로 못 찍는 자리의 진짜 촬영.
    /// `None` = 이 경로도 모른다(격자 없음·gpu 없음) — 부른 쪽이 기존 오류로.
    pub(crate) fn capture_pane_offscreen(
        &mut self,
        pane: &str,
        path: Option<String>,
        max_w: u32,
    ) -> Option<std::result::Result<serde_json::Value, String>> {
        let (snap, images) = {
            let ws = self.ws.lock().unwrap();
            ws.panes
                .get(pane)
                .and_then(|p| p.term().map(|t| (t.cells.clone(), t.inline_images.clone())))
        }?;
        let rows = snap.len() as u32;
        let cols = snap.iter().map(Vec::len).max().unwrap_or(0) as u32;
        if rows == 0 || cols == 0 {
            return Some(Err(format!("{pane} 의 격자가 비어 있다")));
        }
        // gpu 를 빌리기 전에 스칼라를 다 떠 둔다(차용 규칙).
        let fs = self.pane_font_scales.get(pane).copied().unwrap_or(1.0);
        let s = self.effective_scale();
        let w = (cols as f32 * self.cell.w * fs * s).round().max(1.0) as u32;
        let h = (rows as f32 * self.cell.h * fs * s).round().max(1.0) as u32;
        let path = path.unwrap_or_else(|| {
            std::env::temp_dir()
                .join(format!(
                    "kasaterm-capture-{}.png",
                    pane.trim_start_matches('%')
                ))
                .to_string_lossy()
                .into_owned()
        });
        let default_fg = crate::cells::default_fg();
        let source = crate::mirror_theme::pane_source_palette(pane);
        // 화면 밖 렌더는 원본 글자판 그대로라 입력창 옮김이 없다(dy 0). 키 머리를 따로 두어
        // 본 화면 캐시와 섞지 않고 캡처가 끝나면 통째로 놓는다.
        const KEY_PREFIX: &str = "offscreen-inline:";
        let cell = (self.cell.w * fs, self.cell.h * fs);
        let inline: Vec<_> = images
            .iter()
            .map(|v| {
                let key = terminal_scene::inline_texture_key(KEY_PREFIX.trim_end_matches(':'), "", v);
                terminal_scene::inline_slot(v, key, (0.0, 0.0), cell, rows as usize, 0)
            })
            .collect();
        let g = self.gpu.as_mut()?;
        let mut ligature_overlays = kasa_gridview::LigatureOverlays::default();
        if g.ligatures_active() {
            ligature_overlays.block_images(&inline, (0.0, 0.0), cell, snap.len());
        }
        let slot = gpu::PaneSlot {
            rows: &snap,
            ligature_overlays: Some(&ligature_overlays),
            origin_px: (0.0, 0.0),
            font_scale: fs,
            text_opacity: 100,
            recede: None,
            clip: None,
            links: Vec::new(),
            default_fg,
            source,
            selection: None,
        };
        let rendered = g.render_cells_offscreen(
            &[slot],
            w,
            h,
            &path,
            max_w,
            |g| kasa_gridview::images::paint_once(g, &inline, true),
            |g| kasa_gridview::images::paint_once(g, &inline, false),
        );
        if !inline.is_empty() {
            g.drop_images_with_prefix(KEY_PREFIX);
        }
        Some(match rendered {
            Ok((ow, oh)) => {
                let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                Ok(serde_json::json!({
                    "path": path,
                    "bytes": bytes,
                    "offscreen": true,
                    "width": ow,
                    "height": oh,
                }))
            }
            Err(e) => Err(e),
        })
    }

    fn render_frame_gpu(&mut self, scale: f32, time_secs: f32) {
        if self.paint_design_study(scale, time_secs) { return; }
        crate::turn_probe::frame_begin();
        self.note_trouble();
        #[cfg(target_os = "macos")]
        self.sync_mac_toolbar();
        // 하단바 높이는 설정값이라 프레임 내내 여러 번 읽힌다. 여기서 한 번
        // 뽑아 두는 건 값이 도중에 바뀔 일이 없어서이기도 하지만, 아래쪽 대부분이
        // `self.gpu` 를 빌린 안쪽이라 거기서 `&self` 메서드를 다시 못 부르기 때문이다.
        let status_h = self.status_h();
        // Glyph-atlas repack, if one is pending. This is the only safe point
        // for it: from here on the frame emits quads whose UVs index the
        // current packing, so a repack mid-frame would show them whatever
        // texels land in those slots instead. Everything this frame needs
        // re-bakes below.
        if let Some(g) = self.gpu.as_mut() {
            g.maintain_atlas();
        }
        // Keep the header breadcrumb's cwd cache fresh (self-rate-limited).
        self.refresh_pane_cwds();
        // File-tree column follows the active pane's cwd (rebuild on change).
        if self.file_tree.visible {
            self.refresh_file_tree();
        }
        // Info 탭이 열려 있으면 프로세스·포트 스냅샷을 갱신(스로틀은 내부에서).
        self.publish_git_col_cwd();
        self.pump_info();
        self.pump_info_prompts();
        self.pump_info_outputs();
        // Every pane's status bar wants its own repo badge — feed all pane cwds
        // to the same poller.
        self.publish_pane_git_cwds();
        // Mirror each pane's cwd+badge for the web workspace's `/layout` (Warp bar on
        // plain terminal tiles). Reads the caches above; no extra git/lsof.
        self.publish_pane_status();
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let preview_window_id = window.id();
        let win_size = window.inner_size();
        let win_px = (win_size.width as f32, win_size.height as f32);
        let ligatures_active = self.gpu.as_ref().is_some_and(|g| g.ligatures_active());
        // URL under the mouse right now (pane id + cell range). Hovering it
        // draws a blue underline; computed before the workspace lock below so
        // it doesn't re-enter it. None when the cursor isn't over a link.
        let hovered_link = crate::links::click_modifier(self.modifiers)
            .then(|| self.link_hit(self.cursor_px.0, self.cursor_px.1)).flatten();
        // Snapshot per-pane cell grids while we hold the workspace
        // lock so the render call below can run without re-locking
        // (matches the sugarloaf path's design).
        struct PaneSlot {
            rows: Arc<Vec<Vec<GridCell>>>,
            ligature_overlays: kasa_gridview::LigatureOverlays,
            active: bool,
            origin_px: (f32, f32),
            text_opacity: u8,
            /// 바탕을 창 바탕 쪽으로 물리는 몫(%).
            recede: u8,
            /// 줄 사이에 걸쳐 미끄러지는 동안 본문 밖을 자른다(`scroll_glide.rs`).
            clip: Option<(f32, f32, f32, f32)>,
            font_scale: f32,
            /// The single URL range under the mouse, if it's in this pane —
            /// drawn as a blue hover underline. Empty otherwise (links only
            /// show on hover, not always-on).
            links: Vec<crate::links::LinkSpan>,
            /// pane 기본 전경색(tmux window-style fg 등가) — 학생 pane 은 accent
            /// 틴트, 무배정은 테마 default fg. slot 빌드 시 pane 당 1회 결정.
            default_fg: [u8; 4],
            /// 거울 pane 의 원본 팔레트(없으면 None) — gpu::PaneSlot::source.
            source: Option<crate::cells::SourcePalette>,
            selection: Option<Selection>,
        }
        // Header chrome carried in LOGICAL px — gpu.rect/draw_text
        // promote to physical internally, matching the cell pass.
        #[allow(dead_code)]
        struct HeaderInfo {
            /// BSP leaf used for layout, tabs, and header geometry.
            id: String,
            /// The actual PTY behind the currently visible tab. Process-bound
            /// state such as Codex rollout and account restart status uses it,
            /// rather than the enclosing BSP leaf id.
            active_tab_pid: String,
            x: f32,
            y: f32,
            w: f32,
            /// Full pane box height (header + body) in logical px, used
            /// to draw the divider / active-focus ring around the pane.
            label: String,
            is_active: bool,
            color: Option<[u8; 4]>,
            /// Markdown panes get Render/Raw toggle pills in the header.
            is_markdown: bool,
            /// Markdown, code and plain-text panes share the source editor.
            is_editor: bool,
            /// Current markdown mode (true = Raw editor) for pill highlighting.
            md_raw_mode: bool,
            /// The editor buffer differs from its last successful save.
            md_modified: bool,
            /// Image panes get zoom/rotate buttons instead of the terminal-action cluster.
            is_image: bool,
            /// Web panes get back/forward/reload/open-external instead of the
            /// terminal cluster — split/statusbar buttons don't fit a browser.
            is_web: bool,
            /// 웹 pane 의 현재 주소(활성 탭) — 헤더 주소 pill 표시용. 페이지
            /// 이동을 따라간다(webpane 의 500ms 주소 폴링이 WebPane.url 갱신).
            web_url: Option<String>,
            /// 웹 pane 페이지 로딩 중 — 헤더 작업 바를 켜고 리로드 버튼을
            /// ×(정지)로 바꾼다.
            web_loading: bool,
            /// In-pane tab labels (empty = single-tab; header shows `label`).
            tabs: Vec<String>,
            /// 탭마다 얼굴·로고·아이콘(`pane.tabs` 순서). `tabs` 가 비어도 보이는 탭 하나의 것이 담긴다.
            tab_marks: Vec<crate::pane_program::TabMark>,
            /// Active tab index into `tabs`.
            active_tab: usize,
            /// Overflow windowing: first tab drawn (pane.tab_first snapshot).
            tab_first: usize,
            /// `active_tab` at the previous frame — a mismatch means a tab
            /// switch happened and the strip must reveal the new active tab.
            tab_last_active: usize,
            /// True while this pane is working (daemon transcript watcher sees a
            /// running tool, cross-window). Draws the flowing bar along the
            /// header bottom; idle panes draw nothing.
            busy: bool,
            /// True when a background shell / Monitor is in-flight but no spinner
            /// shows (from the transcript tail, not the glyph scan). When `busy`
            /// is false, this draws the slower pulse bar instead.
            bg_active: bool,
            /// True while claude compacts its conversation. `busy` 도 같이 참이지만
            /// 이쪽이 이기고 채워지는 바를 그린다 — compact 는 끝이 있는 작업이라
            /// 쓸림바로는 「얼마나 남았나」가 안 읽히고, 화면에 뜨는 알림은 teammate
            /// 메시지 오버레이에 가려질 수 있어 헤더가 그 신호를 들어야 한다.
            compacting: bool,
            /// 화면의 `▰▰▱ N%` 에서 읽은 compact 진행률. Some 이면 바를 이 값으로
            /// 채우고(진짜 진행률), None 이면 시간 루프로 폴백한다.
            compact_pct: Option<u8>,
            /// Codex rollout이 보고한 추론 강도·협업 모드. 모델은 상태줄에 있어
            /// 헤더에서는 지금 고른 두 값을 짧게 보인다.
            codex_status: Option<String>,
        }
        let tab_strip_w = self.tab_strip_w();
        // 미끄러지는 동안 사이드바는 이 폭까지만 칠한다 — 내용은 열린 폭 그대로 제자리에서 덮이고 드러난다.
        let sb_paint_w = self.sidebar_paint_w(tab_strip_w);
        // 메뉴·툴팁은 칼럼 밖으로 나간다 — 미끄러지는 동안에만 칼럼 폭으로 가둔다.
        let sb_sliding = sb_paint_w < tab_strip_w;
        let sidebar_on_right = self.sidebar_on_right();
        let tab_strip_x = self.tab_strip_x();
        // 오른쪽 사이드바는 창 끝에서 밀려 들어온다 — 칠하는 띠의 왼쪽 끝이 움직인다.
        let sb_paint_x = if sidebar_on_right { tab_strip_x + tab_strip_w - sb_paint_w } else { 0.0 };
        let tree_col_x = self.file_tree_col_x();
        let tree_col_top = self.file_tree_top();
        let tree_col_w = self.file_tree_col_w();
        let git_col_w = self.git_col_w();
        let side_column_covers_workspace = self.side_column_covers_workspace();
        let git_col_x = self.git_col_x();
        let git_col_bg = theme::side_panel_bg();
        let tree_col_bg = theme::panel_bg();
        // 폴러가 내용을 바꿨을 때만 사본을 뜬다 — 커밋 그래프 200개와 파일 목록을 장마다 복사·해제했다(2026-11-18 표본).
        let git_view = match self.git.col_data.try_lock() {
            Ok(data) => match self.git.col_frame.as_ref().filter(|seen| ***seen == *data) {
                Some(seen) => seen.clone(),
                None => {
                    let fresh = std::sync::Arc::new(data.clone());
                    self.git.col_frame = Some(fresh.clone());
                    fresh
                }
            },
            Err(_) => self.git.col_frame.clone().unwrap_or_default(),
        };
        let git_repo_choice = self.git_active_pane().and_then(|id| self.git.col_repo_choice.get(&id).cloned());
        // Remote paths must never become local repository picker targets.
        let git_repo_list: Vec<std::path::PathBuf> = if self.git.path_menu_open { self.git_path_menu_repos(&git_view) } else { Vec::new() };
        // Per-pane font multipliers (keyed by pty/leaf id), so each pane's
        // glyphs can be sized independently of the shared base cell.
        let mut pane_scales = self.pane_font_scales.clone();
        // Code-block copy buttons (text + logical rect), filled per pane in
        // the loop below and handed to both the mouse handler and overlay.
        // Image panes collected here (id, pixels, body box in LOGICAL px) so
        // the gpu block below can upload + queue them after the cell pass.
        // (pid, image_data, body_box, zoom, rotation_quarters, pan_xy)
        let mut image_slots: Vec<(
            String,
            Arc<ImagePane>,
            (f32, f32, f32, f32),
            f32,
            u8,
            (f32, f32),
        )> = Vec::new();
        // 화면 칸 — (App.screen_views 키, 본문 박스 LOGICAL px). 새로 풀린 장을 올리고 비율을 지켜 그린다.
        let mut screen_slots: Vec<(u64, (f32, f32, f32, f32))> = Vec::new();
        // Claude Code 시작 배너의 Clawd 아트 자리에 그릴 학생 도트:
        // (에셋 슬러그, 배너 박스 LOGICAL px). 셀 스냅샷에서 감지·수집.
        // (slug, 배너 박스 rect, pane 세로 클립(y0, y1)) — 박스는 스크롤로
        // pane 밖까지 이어질 수 있고, 그리기는 클립 범위 안만.
        let mut banner_slots = Vec::new();
        // agents 뷰 KASA 로고 자리(Clawd 마스코트 위치 / 헤더 왼쪽 여백) — 위치만.
        let mut kasa_logo_slots: Vec<(f32, f32, f32, f32)> = Vec::new();
        // agents 목록·resume 피커 화면의 교실 배경(셀 뒤 cover-fit). pane 본문 rect.
        let mut classroom_slots: Vec<(f32, f32, f32, f32)> = Vec::new();
        // /rename 세션명 아웃라인 (x,y,w,h,color) — 입력박스 위 구분선 이름을 사각 테두리로.
        let mut title_outline_slots: Vec<(f32, f32, f32, f32, [u8; 4])> = Vec::new();
        // 사라진 칸의 거울 이동 목적지를 걷는다. ws 락을 쥐고 도는 아래 pane 루프보다 먼저 한다.
        {
            let ids: Vec<String> = self
                .ws
                .lock()
                .ok()
                .map(|ws| ws.panes.keys().cloned().collect())
                .unwrap_or_default();
            self.turn.retain_panes(|id| ids.iter().any(|k| k == id) || self.pty.contains_key(id));
        }
        // 인라인 이미지 이번 프레임 배치(`InlineSlot`).
        let mut inline_slots: Vec<crate::render::terminal_scene::InlineSlot> = Vec::new();
        // 커서가 멎은 `[Image #N]` — (pane, 번호, 그 글자의 화면 박스). 박스는
        // 툴팁을 글자 바로 옆에 붙이는 데 쓴다.
        let mut tip_hit: Option<(String, u32, (f32, f32, f32, f32))> = None;
        // working 스피너(✻/braille) 자리 학생 도트(제자리 걸음): 같은 형태.
        let mut spinner_slots: Vec<(&'static str, (f32, f32, f32, f32))> = Vec::new();
        // 승인 대기(approval prompt) 학생 도트(폴짝 바운스): 같은 형태.
        let mut waiting_slots: Vec<(&'static str, (f32, f32, f32, f32))> = Vec::new();
        // statusline 자리표시자(U+FFFC) → 학생 프사(bust, 정적 1프레임).
        let mut profile_slots: Vec<(&'static str, (f32, f32, f32, f32))> = Vec::new();
        // 상태줄 모델 표식 → Claude/OpenAI 공식 SVG. 셀 글리프 대신 같은 크기의
        // 오버레이를 써 Claude·Codex의 모델 시작점과 색을 정확히 맞춘다.
        let mut status_model_icons: Vec<StatusModelIconSlot> = Vec::new();
        // statusline 프사의 hover 확대·클릭용 (학생이름, slug, rect). profile_slots
        // 와 달리 학생 이름을 들고 있어(hover 큰 bust·클릭→학생설정 딥링크) — /resume
        // 피커 프사는 이름을 모르므로 여기 안 담고 statusline 프사만.
        // 입력박스 위 스페이서 행(effort 칩 자리)에 서 있는 학생(전신 애니).
        // 두 번째 필드 = 모션: "cheer"(턴 완료 직후) 또는 "idle"(대기).
        let mut standing_slots: Vec<(&'static str, &'static str, (f32, f32, f32, f32))> =
            Vec::new();
        // Markdown panes: (id, doc, body box, scroll px, raw_mode, edit lines,
        // cursor, selection, h_scroll px, syntax lang). Render mode draws
        // blocks; Raw mode draws the editor buffer.
        #[allow(clippy::type_complexity)]
        let mut md_slots: Vec<(
            String,
            Arc<MarkdownDoc>,
            (f32, f32, f32, f32),
            f32,
            bool,
            Option<Arc<Vec<String>>>,
            (usize, usize),
            Option<((usize, usize), (usize, usize))>,
            f32,
            &'static str,
            Option<FindState>,
            Option<(Vec<String>, usize, usize)>,
            Vec<crate::lsp::Diag>,
            crate::markdown::Folds,
            bool,
            Vec<crate::markdown::Caret>,
            // HEAD 대비 변경 + 펼친 헝크. 락 안에서 통째로 떠 온다 — 그리는 쪽은
            // `g` 를 가변으로 잡아 락을 든 채로 못 간다(이 vec 전체가 그 이유다).
            Option<(crate::gitdiff::BufferDiff, Option<usize>)>,
        )> = Vec::new();
        // Per-pane body rect (header-excluded) in logical px, collected for
        // every pane so in-pane WebViews and other overlays can be snapped
        // to their pane after the borrow scope ends.
        let mut body_rects: Vec<(String, (f32, f32, f32, f32))> = Vec::new();
        self.clear_chat_frames();
        // pane 마다 화면을 어떻게 옮겨 그렸는지. 락 안에서는 `self` 가 불변이라
        // 여기 모아 두었다가 블록이 끝난 뒤 한 번에 옮긴다(body_rects 와 같은 이유).
        let mut view_shifts: Vec<(String, crate::PaneViewShift)> = Vec::new();
        // 날씨: 초점 창과 그 입력줄(논리 px) — 물방울을 올리지 않는 자리. 같은 이유로 밖에 모은다.
        let mut weather_focus: Option<String> = None;
        let mut weather_guard: Option<[f32; 4]> = None;
        let mut preedit_cursor = None;
        // 끄는 탭·칸이 놓일 자리. 파란 막대·판을 띄우지 않고 그 자리를 실제 모양으로 비켜 보여 준다 —
        // 띠는 끄는 탭 폭만큼 벌어지고, 칸은 탭이 설 자리만큼 갈라진다. 칸 통째·단일탭 끌기는 트리가 실제로
        // 재배치되니(`update_live_drag`) 그것이 곧 미리보기고, 가운데 넣기만 여기서 띠를 벌린다.
        let header_drag_active = self.header_drag.as_ref().is_some_and(|hd| hd.active);
        let tab_drag_active = self.tab_drag.as_ref().is_some_and(|d| d.active);
        if !tab_drag_active && !header_drag_active {
            self.drag_carry = None;
        }
        let strip_drop = tab_drag_active.then(|| self.tab_strip_slot()).flatten();
        let single_tab_drag = self.tab_drag.as_ref().is_some_and(|t| {
            self.ws.lock().unwrap().panes.get(&t.pane).is_none_or(|p| p.tabs.len() <= 1)
        });
        let live_drag = header_drag_active
            || (tab_drag_active && strip_drop.is_none() && single_tab_drag
                && self.remote_view_of_window(self.active_window).is_none());
        let landing: Option<Landing> = if let Some((pane, slot)) = strip_drop {
            Some(Landing::Strip(pane, slot))
        } else if let Some((target, DropZone::Center)) = self.drag_live_applied.clone() {
            Some(Landing::Merge(target))
        } else if tab_drag_active && !live_drag {
            let src = self.tab_drag.as_ref().map(|t| t.pane.clone()).unwrap_or_default();
            match self.drop_target_at(self.cursor_px.0, self.cursor_px.1) {
                Some((target, DropZone::Center)) if target != src => Some(Landing::Merge(target)),
                Some((target, zone)) if zone != DropZone::Center && !(target == src && single_tab_drag) => {
                    Some(Landing::Split(target, zone))
                }
                _ => None,
            }
        } else {
            None
        };
        // 놓으면 초점이 그 칸으로 가고 놓인 탭이 그 칸의 지금 탭이 된다(`apply_tab_slot`·`drop_tab_into_body`) —
        // 미리보기도 그 칸을 초점 칸으로 그려, 초점 윤곽의 머리가 놓인 탭을 감싼다.
        let focus_preview: Option<String> = match &landing {
            Some(Landing::Strip(pane, _) | Landing::Merge(pane)) => Some(pane.clone()),
            Some(Landing::Split(..)) => Some(DRAG_SEAT.to_string()),
            None => None,
        };
        // 손에 든 탭 — 탭 끌기는 그 탭, 칸 끌기는 그 칸의 지금 탭이다.
        let drag_source: Option<(String, usize)> = match (self.tab_drag.as_ref().filter(|d| d.active), self.header_drag.as_ref().filter(|d| d.active)) {
            (Some(td), _) => Some((td.pane.clone(), td.from)),
            (None, Some(hd)) => {
                let active = self.ws.lock().unwrap().panes.get(&hd.pane).map_or(0, |p| p.active_tab);
                Some((hd.pane.clone(), active))
            }
            _ => None,
        };
        let carry_w = self.drag_carry.as_ref().map(|c| c.w).or_else(|| {
            let (pane, index) = drag_source.as_ref()?;
            self.pane_tab_rects.iter().find(|(p, i, _)| p == pane && i == index).map(|(_, _, r)| r.2)
        }).unwrap_or(120.0);
        let mut seat_card: Option<crate::pane_geometry::PaneRect> = None;
        let mut fill_frames = Vec::new();
        let mut glides = std::mem::take(&mut self.scroll_glides);
        let (mut slots, headers, footer_slots, agents_view_panes, mirror_claude_panes): (
            Vec<PaneSlot>,
            Vec<HeaderInfo>,
            Vec<(String, f32, f32, f32, f32)>,
            std::collections::HashSet<String>,
            std::collections::HashSet<String>,
        ) = {
            let ws = self.ws.lock().unwrap();
            let active_id = ws.active_pane.clone();
            let seat = match &landing {
                Some(Landing::Split(target, zone)) => Some((target.as_str(), *zone)),
                _ => None,
            };
            let leaves: Vec<_> = self.moving_leaf_rects(&ws, seat).into_iter()
                .map(|(id, card)| (id, self.slid_card(card))).collect();
            let is_split = leaves.len() > 1;
            let mut slots = Vec::new();
            let mut headers = Vec::new();
            // Box geometry per leaf (id, x, y, w, h) in logical px — collected
            // for EVERY pane, headered or not, so the per-pane status bar can
            // anchor to the box bottom even on a lone unsplit pane.
            let mut footer_slots: Vec<(String, f32, f32, f32, f32)> = Vec::new();
            // claude agents(에이전트 목록 뷰)로 판정된 pane 집합 — 개별 학생 대신
            // KASA 조직 정체성(타이틀·테두리)으로 표시한다. 판정은 루프 안에서
            // argv(is_claude_agents) + statusline 프사 슬롯(U+FFFC) 부재로 하고,
            // 루프 뒤 타이틀바·테두리 패스가 이 집합을 읽는다.
            let mut agents_view_panes: std::collections::HashSet<String> =
                std::collections::HashSet::new();
            // 이사 간 거울 pane 중 저쪽에서 claude 가 도는 것으로 판정된 집합 —
            // 판정(원격 링크 + 화면의 statusline 표식)은 루프 안 agent_kind 폴백이
            // 하고, 루프 뒤 타이틀바 패스가 학생 이름을 올릴 때 다시 읽는다.
            let mut mirror_claude_panes: std::collections::HashSet<String> =
                std::collections::HashSet::new();
            // 포인터와 IME도 같은 관문에서 최종 셀 배율을 얻는다.
            for (id, ..) in &leaves {
                pane_scales.insert(id.clone(), self.pane_display_scale(&ws, id));
            }
            for (id, card) in leaves {
                if id == DRAG_SEAT {
                    seat_card = Some(card);
                    continue;
                }
                let Some(pane) = ws.panes.get(&id) else {
                    continue;
                };
                if card.w <= 0.0 || card.h <= 0.0 {
                    continue;
                }
                let body = self.pane_body_rect(card, pane.header_px());
                let (body_left, body_top, bw, bh) = body.tuple();
                let pane_font_scale = pane_scales.get(&id).copied().unwrap_or(1.0);
                let (cols, rows) = body.grid((self.cell.w, self.cell.h), pane_font_scale);
                let (layout_cols, layout_rows) = (usize::from(cols), usize::from(rows));
                let pty_cols = pane.term().map_or(1, |t| t.cols).max(1) as usize;
                let pty_rows = pane.term().map_or(0, |t| t.cells.len());
                let independent_view = kasa_remote::remote::is_view_pane(&ws.active_tab_pid(&id));
                // During a resize the PTY snapshot may be one frame behind the card.
                let (cols_now, rows_now) = if independent_view && self.mirror_source_fit(&ws, &id).is_none() {
                    (layout_cols.max(2), layout_rows.max(1))
                } else {
                    (layout_cols.min(pty_cols).max(1), layout_rows.min(pty_rows))
                };
                // Image/markdown panes carry no PTY grid; an empty rows vec
                // makes draw_cells a no-op and the content (texture or laid-out
                // document) is painted into the pane box instead (queued below).
                let img = pane.image().cloned();
                let screen_view = pane.screen().map(|s| s.view_id);
                let img_zoom = pane.image_view_zoom();
                let img_rot = pane.image_rot % 4;
                let img_pan = (pane.image_pan_x, pane.image_pan_y);
                // Snapshot markdown render data: (doc, raw_mode, edit lines if
                // raw, cursor, normalized selection, scroll px, h_scroll px,
                // syntax lang).
                let md: Option<(
                    Arc<MarkdownDoc>,
                    bool,
                    Option<Arc<Vec<String>>>,
                    (usize, usize),
                    Option<((usize, usize), (usize, usize))>,
                    f32,
                    f32,
                    &'static str,
                    Option<FindState>,
                    Option<(Vec<String>, usize, usize)>,
                    crate::markdown::Folds,
                    bool,
                    Vec<crate::markdown::Caret>,
                    Option<(crate::gitdiff::BufferDiff, Option<usize>)>,
                )> = pane.markdown().map(|m| {
                    (
                        m.doc.clone(),
                        m.raw_mode,
                        // 프레임마다 도는 자리다 — Arc 라 포인터 하나 복사.
                        m.raw_mode.then(|| Arc::clone(&m.edit_lines)),
                        (m.cur_line, m.cur_col),
                        m.sel_range(),
                        m.scroll,
                        m.h_scroll,
                        code_lang_for_path(std::path::Path::new(&m.doc.path)),
                        m.find.clone(),
                        // 팝업이 열렸을 때만 후보를 복사한다(최대 8개).
                        m.complete
                            .as_ref()
                            .map(|c| (c.items.clone(), c.sel, c.from_col)),
                        m.folds.clone(),
                        m.wrap,
                        m.extra.clone(),
                        // 변경 없는 파일이면 `is_empty` 라 아예 안 싣는다 — 그
                        // 경우 아래 그리기는 이 기능이 없던 때와 완전히 같다.
                        m.diff
                            .as_ref()
                            .filter(|d| !d.is_empty())
                            .map(|d| (d.clone(), m.diff_peek)),
                    )
                });
                let origin_px = (body_left * scale, body_top * scale);
                // 대화로 보는 학생 pane — 위는 기록에서 편 classic 꼴 대화, 아래는 진짜 화면 바닥(chat_view.rs).
                // 터미널과 같은 합성기를 지나 학생 얼굴·상태줄·입력칸 꾸밈이 그대로 얹힌다.
                let chat_frame = self.chat_frame(&ws, pane, &id, cols_now, rows_now);
                let mut composition = self.compose_terminal_pane(
                    &ws, pane, chat_frame.as_ref().map(|f| &f.term).or(pane.term()), &id, ws.active_tab_pid(&id), cols_now, rows_now,
                    body_left, body_top, pane_font_scale, true,
                );
                if composition.preedit_cursor.is_some() {
                    preedit_cursor = composition.preedit_cursor.take();
                }
                let composed = composition.rows;
                let plain_rows = composition.inline_slots.is_empty() && composition.profile_slots.is_empty()
                    && composition.banner_slots.is_empty() && composition.kasa_logo_slots.is_empty();
                if self.weather.settings.enabled && active_id.as_deref() == Some(id.as_str()) {
                    weather_focus = Some(id.clone());
                    let fs = pane_font_scale;
                    let (ch, cw) = (self.cell.h * fs, self.cell.w * fs);
                    let cols = composed.first().map_or(0, |r| r.len()) as f32;
                    let rows = match crate::screenread::prompt_box(&composed) {
                        Some(crate::screenread::PromptBox::Bordered { top, bottom, .. }) => Some(top..bottom + 1),
                        Some(pb) => Some(pb.rows()),
                        None => pane.term().map(|t| t.cursor_row as usize..t.cursor_row as usize + 1),
                    };
                    weather_guard = rows.map(|r| {
                        [body_left, body_top + r.start as f32 * ch, cols * cw, (r.end - r.start) as f32 * ch]
                    });
                }
                let agents_view = composition.agents_view;
                let runs_claude = composition.runs_claude;
                let true_char = composition.true_char;
                let tab_pid = composition.tab_pid;
                // 학생 판정(제목줄 이름)은 보기와 상관없이 산다.
                agents_view_panes.extend(composition.agents_view_panes);
                mirror_claude_panes.extend(composition.mirror_claude_panes);
                banner_slots.extend(composition.banner_slots);
                spinner_slots.extend(composition.spinner_slots);
                waiting_slots.extend(composition.waiting_slots);
                standing_slots.extend(composition.standing_slots);
                profile_slots.extend(composition.profile_slots);
                // 대화 보기의 답 머리 — student-face mod 가 터미널에 그리는 얼굴과 같은 그림·같은 칸 수.
                if let Some(f) = &chat_frame {
                    let (cw, ch) = (self.cell.w * pane_font_scale, self.cell.h * pane_font_scale);
                    crate::inline_media::fit_content(
                        &mut composition.inline_slots,
                        body_left + cols_now.saturating_sub(crate::chat_view::BAR_COLS) as f32 * cw,
                    );
                    if let Some(slug) = f.face_slug {
                        for (row, face) in &f.faces {
                            profile_slots.push((slug, (body_left, body_top + *row as f32 * ch, face.cols as f32 * cw, face.rows as f32 * ch)));
                        }
                    }
                }
                let mut ligature_overlays = kasa_gridview::LigatureOverlays::default();
                if ligatures_active {
                    let cell = (self.cell.w * pane_font_scale, self.cell.h * pane_font_scale);
                    ligature_overlays.block_images(
                        &composition.inline_slots, (body_left, body_top), cell, composed.len(),
                    );
                }
                inline_slots.extend(composition.inline_slots);
                kasa_logo_slots.extend(composition.kasa_logo_slots);
                title_outline_slots.extend(composition.title_outline_slots);
                status_model_icons.extend(composition.status_model_icons);
                view_shifts.extend(composition.view_shifts);
                if tip_hit.is_none() {
                    tip_hit = composition.tip_hit;
                }
                let hover_links = hovered_link
                    .as_ref()
                    .filter(|(pid, _, _)| pid.as_str() == id.as_str())
                    .map(|(_, spans, _)| spans.clone())
                    .unwrap_or_default();
                let head = card.header(pane.header_px());
                fill_frames.push(crate::pane_fill::Frame {
                    pane: id.clone(),
                    card,
                    neck: head.y + head.h,
                    body: (body_left, body_top),
                    cell: (self.cell.w * pane_font_scale, self.cell.h * pane_font_scale),
                    grid: (composed.first().map_or(0, Vec::len), composed.len()),
                    radius: theme::radius_md(),
                    full_screen: pane.term().is_some_and(|t| t.alt_screen),
                });
                // 그림·얼굴은 줄과 따로 그려서 함께 미끄러지지 않는다 — 그런 칸은 줄 단위로 옮긴다.
                let slides = self.terminal_prefs.smooth_scroll && chat_frame.is_none() && plain_rows
                    && self.selection.is_none() && !crate::motion::still() && pane.term().is_some_and(|t| !t.alt_screen);
                let slide = if slides {
                    glides.frame(&id, &composed, Instant::now())
                } else {
                    glides.forget(&id);
                    None
                };
                let (composed, pull) = slide.map_or((composed, None), |(rows, pull)| (rows, Some(pull)));
                slots.push(PaneSlot {
                    rows: composed,
                    ligature_overlays,
                    active: active_id.as_deref() == Some(id.as_str()),
                    origin_px: (origin_px.0, origin_px.1 - pull.unwrap_or(0.0) * self.cell.h * pane_font_scale * scale),
                    // Unfocused panes dim their text only (no box veil). Single
                    // un-split pane is never dimmed.
                    text_opacity: if is_split && active_id.as_deref() != Some(id.as_str()) {
                        100 - self.pane_options.inactive_dim
                    } else {
                        100
                    },
                    clip: pull.map(|_| (body_left, body_top, bw, bh)),
                    recede: if is_split && active_id.as_deref() != Some(id.as_str()) { self.pane_options.inactive_surface } else { 0 },
                    font_scale: pane_font_scale,
                    links: hover_links,
                    default_fg: cells::default_fg(),
                    source: crate::mirror_theme::pane_source_palette(id.as_str()),
                    selection: if active_id.as_deref() != Some(id.as_str()) {
                        None
                    } else if self.chat_view_showing(id.as_str()) {
                        self.chat_view_selection(id.as_str())
                    } else {
                        self.selection
                    },
                });
                let (bx, by) = (body_left, body_top);
                body_rects.push((id.clone(), (bx, by, bw, bh)));
                if let Some(f) = &chat_frame {
                    self.note_chat_frame(&id, f, (bx, by, bw, bh), (self.cell.w * pane_font_scale, self.cell.h * pane_font_scale));
                }
                if let Some(view) = screen_view {
                    screen_slots.push((view, (bx, by, bw, bh)));
                }
                if let Some(image) = img {
                    image_slots.push((
                        id.clone(),
                        image,
                        (bx, by, bw, bh),
                        img_zoom,
                        img_rot,
                        img_pan,
                    ));
                }
                if let Some((
                    doc,
                    raw_mode,
                    lines,
                    cursor,
                    sel,
                    scroll,
                    h_scroll,
                    lang,
                    find,
                    complete,
                    folds,
                    wrap,
                    extra,
                    diff,
                )) = md
                {
                    // 편집기 모드에서만 — 렌더 뷰엔 밑줄을 그릴 자리가 없다.
                    // 여기서 뽑는 이유는 아래 그리는 루프가 `&mut self.gpu` 를
                    // 잡고 있어 self 를 다시 빌릴 수 없기 때문이다.
                    let diags = if raw_mode {
                        self.lsp_diags(&doc.path)
                    } else {
                        Vec::new()
                    };
                    md_slots.push((
                        id.clone(),
                        doc,
                        (bx, by, bw, bh),
                        scroll,
                        raw_mode,
                        lines,
                        cursor,
                        sel,
                        h_scroll,
                        lang,
                        find,
                        complete,
                        diags,
                        folds,
                        wrap,
                        extra,
                        diff,
                    ));
                }
                let (box_x, box_y, box_w, box_h) = card.tuple();
                footer_slots.push((id.clone(), box_x, box_y, box_w, box_h));
                if agents_view && theme::character_appearance() {
                    classroom_slots.push((bx, by, bw, bh));
                }
                let (mx, my) = self.cursor_px;
                let hovered = card.contains_rounded(mx, my, theme::radius_md())
                    || self.handle_menu.as_deref() == Some(id.as_str())
                    || self.tab_drag.as_ref().is_some_and(|drag| drag.pane == *id)
                    || self.header_drag.as_ref().is_some_and(|drag| drag.pane == *id);
                let header = card.header(pane.header_px());
                if header.h >= pane.header_px() && pane.header_visible(hovered) {
                    let shown_id = pane_identity::shown_pane_id(&tab_pid, pane.term().is_some());
                    // 캐릭터 배정 pane(학생)은 헤더에도 이름을 — "아사히 · 작업명"(작업명
                    // =OSC title). web workspace board 라벨과 통일(사용자: 터미널 탭도 학생 이름).
                    // 비배정 pane 만 기존 "%N · 프로세스" 폴백.
                    let label = if agents_view {
                        // 목록 화면은 세션에 배정된 캐릭터와 구별되어야 한다.
                        match pane
                            .title
                            .clone()
                            .map(|t| crate::strip_activity_prefix(&t).to_string())
                            .filter(|t| !t.is_empty())
                        {
                            Some(t) => format!("KASA · {t}"),
                            None => "KASA".to_string(),
                        }
                    } else if let Some(c) = true_char.as_ref().filter(|_| runs_claude) {
                        // 헤더 학생명은 `display_pane_char`(=true_char) 정본을 쓴다 —
                        // raw pane.character 만 보면 claude agents 로 이어받은 백그라운드
                        // 세션은 ws.pane_character 가 비어(attach 스폰이 캐릭터 미배정)
                        // 이 분기를 못 타고 아래 폴백으로 흘러 "아사히 · 작업명" 대신
                        // 세션제목이 칩자리에 박혔다(사용자 Q1). session_character(bound sid)
                        // 로 해석하면 스프라이트·프사(둘 다 true_char)와 헤더가 일치한다.
                        match pane
                            .title
                            .clone()
                            .map(|t| crate::strip_activity_prefix(&t).to_string())
                            .filter(|t| !t.is_empty())
                        {
                            // pane 아이디를 캐릭터 뒤에 붙인다(사용자 2026-08-05: "칩 위치를
                            // 바꿔 pane아이디 이런데에, 거기는 /rename 들어갈 자리니까").
                            // 입력박스 보더 우측은 `/rename` 이름 자리로 비워 뒀으니
                            // (`inlay_prompt_box_right`) **이 pane 이 누구인가**는 헤더가
                            // 든다. 학생 pane 은 여태 캐릭터만 실어 아이디가 어디에도
                            // 없었다. 거울은 몸통이 있는 기기의 pane 번호를 표시한다.
                            //
                            // agent 이름(`kasa_asahi-p1`)을 그대로 싣지 않는 이유: 그건 캐릭터
                            // 슬러그 + pane 번호라 `아사히 %1` 과 같은 정보인데, 로마자
                            // 슬러그는 스프라이트·board 의 한글 이름과 안 맞아 두 이름을
                            // 오가게 만든다. 정체 표시는 한 벌로 둔다.
                            Some(t) => format!("{c} {shown_id} · {t}"),
                            None => format!("{c} {shown_id}"),
                        }
                    } else {
                        // Custom title (rename / OSC) wins; otherwise the live
                        // foreground process (vim, claude, zsh …); fall back to
                        // the raw "%N" id only if both are empty.
                        let smart = self.pty.get(&id).and_then(|p| Self::smart_pane_label(p));
                        let base = pane
                            .title
                            .clone()
                            .filter(|t| !t.is_empty())
                            .or(smart)
                            .unwrap_or_else(|| shown_id.clone());
                        // Prefix the displayed source number; skip a duplicate fallback.
                        if base == id || base == shown_id {
                            shown_id
                        } else {
                            format!("{shown_id} · {base}")
                        }
                    };
                    // 웹 pane 로딩 상태 — host 실물(web_hosts)이 쥔다. 헤더 작업
                    // 바(busy)와 리로드↔정지 아이콘이 읽는다.
                    let web_loading = pane
                        .web()
                        .and_then(|w| self.web_hosts.get(&w.host_id))
                        .map(|h| h.loading)
                        .unwrap_or(false);
                    let codex_status = self
                        .socket_backend
                        .as_ref()
                        .and_then(|backend| backend.codex_rollout_snapshot(&tab_pid))
                        .and_then(|snapshot| codex_header_summary(&snapshot));
                    headers.push(HeaderInfo {
                        id: id.clone(),
                        active_tab_pid: tab_pid,
                        x: header.x,
                        y: header.y,
                        w: header.w,
                        // ● = 미저장 편집(raw 편집기). 단일탭 폴백 라벨에도 붙어야
                        // 헤더 어디로 그려지든 저장 안 된 게 보인다.
                        label: if pane.markdown().map_or(false, |m| m.modified) {
                            format!("● {label}")
                        } else {
                            label
                        },
                        is_active: active_id.as_deref() == Some(id.as_str()),
                        // Busy = the daemon's transcript watcher sees this pane
                        // working (cross-window). Drives the header working bar.
                        // 웹 pane 은 페이지 로딩이 곧 「작업 중」이다.
                        busy: self.pane_is_busy(&id) || web_loading,
                        // A background shell / Monitor is running with no spinner —
                        // drives the slower header pulse bar when not busy.
                        bg_active: self
                            .pane_activity
                            .get(&id)
                            .map(|a| a.bg_active)
                            .unwrap_or(false),
                        compacting: matches!(
                            self.agent_state(&id),
                            crate::agent_state::AgentState::Compacting
                        ),
                        compact_pct: self.pane_activity.get(&id).and_then(|a| a.compact_pct),
                        codex_status,
                        color: pane.color,
                        is_markdown: pane.markdown().map_or(false, |m| m.is_md_doc),
                        is_editor: pane.markdown().is_some(),
                        md_raw_mode: pane.markdown().map_or(false, |m| m.raw_mode),
                        md_modified: pane.markdown().is_some_and(|m| m.modified),
                        is_image: pane.image().is_some(),
                        is_web: pane.web().is_some(),
                        web_url: pane.web().map(|w| w.url.clone()),
                        web_loading,
                        tabs: self.pane_tab_labels(&ws, &id, pane),
                        tab_marks: self.pane_tab_marks(&ws, &id, pane),
                        active_tab: pane.active_tab,
                        tab_first: pane.tab_first,
                        tab_last_active: pane.tab_last_active,
                    });
                }
            }
            // Fallback: if no drawn pane is active (e.g. active_pane not yet
            // set right after a split), make the first header active so the
            // focused-tab box/accent always shows on exactly one pane. When the
            // focus sits on a header-less pane, no header is active — lending
            // it to the first header made a stale accent claim the focus.
            let focus_drawn = active_id
                .as_deref()
                .is_some_and(|active| footer_slots.iter().any(|(id, ..)| id == active));
            if !focus_drawn && !headers.is_empty() && !headers.iter().any(|h| h.is_active) {
                headers[0].is_active = true;
            }
            (
                slots,
                headers,
                footer_slots,
                agents_view_panes,
                mirror_claude_panes,
            )
        };
        // 이 프레임이 화면을 어떻게 옮겼는지 확정. 통째로 갈아끼워야 사라진 pane 의
        // 옛 옮김이 남아, 닫힌 창의 좌표로 복사가 어긋나는 일이 없다.
        self.pane_view_shift = view_shifts.into_iter().collect();
        glides.keep(|pane| body_rects.iter().any(|(id, _)| id == pane));
        self.scroll_glides = glides;
        // Top-right toast. Pre-read here so the render block below never
        // re-borrows self while g is held.

        crate::turn_probe::frame_mark(0);
        // Recompute the inline suggestion against the freshly-applied
        // grid before snapshotting it into the overlay.
        self.update_suggestion();
        let mut overlay = self.gpu_overlay_snapshot();
        if let Some(placed) = &preedit_cursor {
            let (row, col) = placed.cursor;
            overlay.preedit_row = row as u16;
            overlay.preedit_col = col as u16;
        }
        overlay.marks = self.find_marks();
        if self.scroll_glides.moving() {
            overlay.marks.clear();
        }
        self.palette_filter();
        self.sync_ime_cursor_area(&overlay);
        if preedit_cursor.is_some() {
            // The display grid already inserted the composition and its suffix.
            overlay.preedit.clear();
            overlay.cursor_visible = false;
            overlay.suggestion.clear();
        }
        let now = Instant::now();
        let active_surface = self.target_surface();
        let effects = &mut self.terminal_effects;
        let grid = (overlay.pad_x, overlay.pad_y, overlay.font_scale);
        if self.terminal_prefs.cursor_smooth && overlay.cursor_visible && overlay.preedit.is_empty()
            && self.window_focused && active_surface.is_some()
        {
            if effects.cursor_owner.as_deref() != active_surface.as_deref() || effects.cursor_grid != grid {
                effects.cursor.reset();
                effects.cursor_owner.clone_from(&active_surface);
                effects.cursor_grid = grid;
            }
            overlay.cursor_draw_col = if crate::motion::reduced() {
                effects.cursor.reset();
                f32::from(overlay.cursor_col)
            } else {
                effects.cursor.position(overlay.cursor_row, overlay.cursor_col, now)
            };
        } else {
            effects.cursor.reset();
        }
        let effect = self.terminal_prefs.cursor_effect;
        let shown = effect != Trail::Off && self.window_focused && active_surface.is_some() && !crate::motion::reduced();
        if !shown || effects.trail_owner != (active_surface.clone(), grid) {
            effects.trail.reset();
            effects.trail_owner = (active_surface.clone(), grid);
        }
        if shown && overlay.cursor_visible {
            let (cw, ch) = (overlay.cell_w * overlay.font_scale, overlay.cell_h * overlay.font_scale);
            effects.trail.follow(effect, kasa_gridview::trail::Spot {
                x: overlay.pad_x + f32::from(overlay.cursor_col) * cw,
                y: overlay.pad_y + f32::from(overlay.cursor_row) * ch,
                w: cw * f32::from(overlay.cursor_w.max(1)),
                h: ch,
            }, now);
        } else {
            effects.trail.settle(now);
        }
        #[cfg(target_os = "macos")]
        kasa_gridview::macos::set_wide_color(self.terminal_prefs.wide_color);
        if ligatures_active {
            if let Some(slot) = slots.iter_mut().find(|slot| slot.active) {
                let breaks = &mut slot.ligature_overlays;
                if overlay.cursor_visible {
                    let draw_start = overlay.cursor_draw_col.floor() as u16;
                    let draw_end = (overlay.cursor_draw_col + f32::from(overlay.cursor_w)).ceil() as u16;
                    breaks.block(overlay.cursor_row, draw_start, draw_end);
                    if draw_start != overlay.cursor_col {
                        breaks.block(overlay.cursor_row, overlay.cursor_col,
                            overlay.cursor_col.saturating_add(overlay.cursor_w));
                    }
                }
                if let Some(placed) = &preedit_cursor {
                    for &(row, start, end) in &placed.spans {
                        breaks.block(row as u16, start as u16, end as u16);
                    }
                    let (row, col) = placed.cursor;
                    breaks.block(row as u16, col as u16, (col as u16).saturating_add(1));
                } else if !overlay.preedit.is_empty() {
                    let width = kasa_gridview::renderer::cell_cols(&overlay.preedit) as u16;
                    breaks.block(overlay.preedit_row, overlay.preedit_col,
                        overlay.preedit_col.saturating_add(width));
                }
            }
        }
        let slot_views: Vec<gpu::PaneSlot<'_>> = slots
            .iter()
            .map(|s| gpu::PaneSlot {
                rows: &s.rows,
                ligature_overlays: Some(&s.ligature_overlays),
                origin_px: s.origin_px,
                text_opacity: s.text_opacity,
                recede: (s.recede > 0).then(|| (theme::titlebar_bg(), s.recede)),
                clip: s.clip,
                font_scale: s.font_scale,
                links: s.links.clone(),
                default_fg: s.default_fg,
                source: s.source,
                selection: s.selection.map(|selection| (selection, self.terminal_prefs.selection_style())),
            })
            .collect();
        if let Some((owner, selection, at)) = &effects.flash {
            let elapsed = now.saturating_duration_since(*at);
            if active_surface.as_deref() == Some(owner.as_str()) && elapsed < terminal_preferences::COPY_FLASH
                && slot_views.iter().any(|slot| slot.selection.is_some_and(|(shown, _)| shown == *selection))
            {
                overlay.copy_flash = Some((*selection, 1.0 - elapsed.as_secs_f32()
                    / terminal_preferences::COPY_FLASH.as_secs_f32()));
            } else {
                effects.flash = None;
            }
        }
        let chrome_font = 14.0_f32;
        // Markdown Render/Raw toggle lives in the pane action buttons
        // (drawn in the header loop), not a separate pill.
        // Session tabs live in a wry webview panel, not
        // the native title bar — drawing them here collided with the OSC title.

        // Left window-tab sidebar geometry. Cache the hit rects for the
        // mouse handler; the gpu block below paints from the same numbers so
        // a click always lands on what the user sees.
        let sb_win_h = win_px.1 / scale;
        // 목록 배치를 재기 **전에** 동결을 한 번 재검사한다 — 커서가 떠났거나 시한이
        // 지났으면 여기서 녹고, 그 프레임의 배치가 곧 재정렬이 된다.
        self.tick_close_freeze();
        let frozen_tabs = self
            .close_freeze
            .live()
            .then(|| self.close_freeze.tab_slots.clone())
            .flatten();
        self.refresh_window_labels();
        self.refresh_hidden_sidebar_rooms();
        let sb_labels = self.window_labels.clone();
        let sb_room_numbers = self.room_numbers_for_windows();
        let local_count = self.local_room_navigation().len();
        self.info.navigation.room_numbers = self.remote_room_navigation().into_iter().enumerate()
            .map(|(n, (label, window, room))| (label, window, room, local_count + n)).collect();
        self.info.navigation.list_rooms.default_list = self.sidebar_list_body;
        let sidebar_frame = self.sidebar_frame();
        self.info.navigation.local_content_h = self.sidebar_local_content_h();
        self.refresh_activity();
        self.info.navigation.scroll = self.sidebar_scroll_px.clamp(0.0, self.sidebar_max_scroll(sb_win_h));
        // 방마다 탭 글리프 — 내부 방(설정·보드)은 셸이 아니라 자기 아이콘을 단다.
        // 이름으로 고르는 `tab_icon_glyph` 는 「설정」에도 터미널 글리프를 줘서
        // 타이틀 알약이 `>_ Settings` 였다. 페인트 루프는 `&self` 를 못 빌리므로
        // 여기서 인덱스별로 늘어놓는다.
        let tab_list_items = self.tab_list_items();
        let tab_list_scroll = self.tab_list_scroll();
        let sb_icons: Vec<&'static str> = (0..sb_labels.len())
            .map(|i| tab_icon_glyph(&sb_labels[i].0))
            .collect();
        let sb_marks = self.room_tab_marks(&sb_icons);
        let (sb_tabs, sb_closes, sb_plus, sb_rows, sb_mini, sb_undock) =
            self.sidebar_layout(sb_win_h);
        // Windowed strip: publish the effective first/visible-count for the
        // wheel handler's clamp, and note per-side overflow for the chevron
        // hints painted with the tabs below.
        if self.tabs_on_top {
            self.win_tab_first = sb_tabs.first().map_or(0, |(i, _)| *i);
        }
        self.win_tab_vis = sb_tabs.len().max(1);
        // 막대는 `win_tab_first` 가 이 프레임 값으로 갱신된 **뒤에** 재야 한다.
        let sb_scroll = self.sidebar_scroll_geom(sb_win_h);
        // 방 목록이 실제로 보이는 세로 구간 `(top, height)`. 그리기의 시저와 아래
        // 히트렉트 자르기가 **같은 값**을 봐야 한다 — 갈리면 화면엔 없는 방이 눌린다.
        let sb_view = (self.sidebar_content_top(), self.sidebar_avail_h(sb_win_h));
        self.refresh_local_room_grips(&sb_tabs, (tab_strip_x, sb_view.0, tab_strip_w, sb_view.1));
        // 기기 절까지 합친 높이 — 절 배치는 그 안에서 스스로 나눈다.
        let sb_full_h = self.sidebar_full_avail_h(sb_win_h);
        // 카드마다 줄이 보이는 정도와 높이가 가라앉는 중인지 — 그리기와 클릭이 같은 카드를 본다.
        let sb_card_motion: std::collections::HashMap<usize, (f32, Option<(f32, f32, f32, f32)>)> = sb_tabs.iter()
            .map(|(i, card)| {
                let m = self.sidebar_card_metrics(*i);
                (*i, (m.fade, m.moving.then_some(*card)))
            })
            .collect();
        drop(sidebar_frame);
        // 지금 보는 창이 다른 기기 방의 보기 창이면 그 기계 절의 카드가 「보는 중」으로 선다.
        self.info.navigation.viewing = self.remote_view_of_window(self.active_window);
        // 그 방 안에서 지금 포커스한 거울의 원본 pane — 본기기 배치도의 「지금 보는 칸」 테두리.
        self.info.navigation.viewing_cur = self.ws.lock().ok().and_then(|ws| ws.active_pane.clone())
            .and_then(|pane| kasa_remote::remote::remote_info(&pane)).map(|info| info.remote_id);
        let sb_over_before = self.win_tab_first > 0;
        let sb_over_after = sb_tabs
            .last()
            .is_some_and(|(i, _)| i + 1 < self.windows.len());
        // Only register hit-rects when tabs are actually painted (side strip
        // open, or top-tabs mode where they always live in the title bar). A
        // hidden sidebar (file-tree-only / collapsed) must not leave stale tab
        // rects that a header-drag would false-hit as a cross-window drop.
        let sidebar_shown = self.tabs_on_top || self.tab_strip_w() > 0.0;
        // 시저는 픽셀만 자른다. 잘려 안 보이는 부분이 눌리지 않도록 여기서 세로로
        // 교집합을 낸다 — 가로 탭 모드는 띠가 따로라 그대로 둔다.
        // 접는 중인 것은 그림만 가라앉고 누를 수 없다 — 사라지는 방을 눌러 그 방이 열리면 안 된다.
        // 펴는 중이면 묶음 경계 안에 들어온 만큼만 눌린다.
        let local_gone = self.sidebar_local_device_collapsed();
        let local_fold = crate::sidebar_navigation::local_fold(&self.info.navigation, tab_strip_w).map(|(r, _)| r);
        let clip_y = |r: (f32, f32, f32, f32)| -> Option<(f32, f32, f32, f32)> {
            if self.tabs_on_top {
                return Some(r);
            }
            if local_gone {
                return None;
            }
            let (top, bottom) = local_fold.map_or((sb_view.0, sb_view.0 + sb_view.1), |f| {
                (sb_view.0.max(f.1), (sb_view.0 + sb_view.1).min(f.1 + f.3))
            });
            let y0 = r.1.max(top);
            let y1 = (r.1 + r.3).min(bottom);
            (y1 > y0).then_some((r.0, y0, r.2, y1 - y0))
        };
        self.window_tab_rects = if sidebar_shown {
            sb_tabs
                .iter()
                .filter_map(|(i, r)| clip_y(*r).map(|c| (*i, c)))
                .collect()
        } else {
            Vec::new()
        };
        // 배치도 칸도 같은 히트 벡터에 넣는다 — 칸을 눌러도 목록 행을 누른 것과 똑같이
        // 포커스가 가고 드래그·우클릭까지 그대로 따라온다. 한 pane 이 rect 둘(칸·행)을
        // 갖지만 히트는 `find`(첫 매치)라 무해하다. **행이 먼저** 와야 좁은 칸보다
        // 누르기 쉬운 쪽이 이긴다.
        // 카드 안 것은 카드 경계로도 자른다 — 접히는 카드 밖으로 나간 줄이 다음 방 자리에서 눌리지 않게.
        let card_y = |i: usize, r: (f32, f32, f32, f32)| -> Option<(f32, f32, f32, f32)> {
            if self.collapsed_windows.contains(&i) {
                return None;
            }
            let r = clip_y(r)?;
            let Some((_, card)) = sb_tabs.iter().find(|(w, _)| *w == i) else { return Some(r) };
            if self.tabs_on_top {
                return Some(r);
            }
            let y0 = r.1.max(card.1);
            let y1 = (r.1 + r.3).min(card.1 + card.3);
            (y1 > y0).then_some((r.0, y0, r.2, y1 - y0))
        };
        self.sidebar_row_rects = if sidebar_shown {
            sb_rows
                .iter()
                .chain(sb_mini.iter())
                .filter_map(|(i, id, r)| card_y(*i, *r).map(|c| (*i, id.clone(), c)))
                .collect()
        } else {
            Vec::new()
        };
        self.sidebar_mini_rects = if sidebar_shown {
            sb_mini
                .iter()
                .filter_map(|(i, id, r)| card_y(*i, *r).map(|c| (*i, id.clone(), c)))
                .collect()
        } else {
            Vec::new()
        };
        // 별도창 띠 칸은 따로 — 클릭은 그 OS 창을 앞으로, 우클릭은 되돌리기뿐.
        self.aux.undock_hits = if sidebar_shown {
            sb_undock
                .iter()
                .filter_map(|(i, id, r)| card_y(*i, *r).map(|c| (*i, id.clone(), c)))
                .collect()
        } else {
            Vec::new()
        };
        self.window_tab_close_rects = if sidebar_shown {
            sb_closes
                .iter()
                .filter_map(|(i, r)| clip_y(*r).map(|c| (*i, c)))
                .collect()
        } else {
            Vec::new()
        };
        self.room_list_add_rect = Some(sb_plus);
        // Paint and hit testing share one layout, including keyboard selection.
        let menu_open = self.shell_picker.is_open();
        let shell_title = self.shell_picker.title();
        let shell_items: Vec<(&'static str, &'static str, String, Option<&'static str>)> =
            self.shell_picker.choices.iter().enumerate().map(|(i, (label, icon, command))|
                (*label, *icon, command.clone(), (i == self.shell_picker.selected).then_some("Enter"))).collect();
        let shell_place = crate::shell_picker::place((win_px.0 / scale, sb_win_h), status_h, shell_items.len(), self.shell_picker.selected);
        let (shell_menu_x, shell_menu_y, menu_w_for_paint) = (shell_place.x, shell_place.y, shell_place.w);
        let shell_menu_layout: Vec<_> = shell_items.iter().skip(shell_place.first).take(shell_place.visible).enumerate().map(|(i, (label, icon, command, chord))|
            (command.clone(), *label, *icon, *chord, shell_place.row(i))).collect();
        self.shell_picker.panel = (menu_open && !shell_menu_layout.is_empty()).then_some(shell_place.panel);
        self.shell_menu_hits = shell_menu_layout
            .iter()
            .map(|(cmd, _, _, _, r)| (cmd.clone(), *r))
            .collect();
        let sb_active = self.active_window;
        // 방 단위 "작업 중"·"방금 끝남" 플래그는 걷어냈다. 그 둘이 칩 모서리의 점
        // 쌍을 켜던 유일한 자리였는데, 상태가 바뀔 때마다 점이 두 모서리를 오가는
        // 게 정보보다 먼저 읽혔다(2026-08-11 지시). 지금은 방을 펴면 그 방의 줄이
        // 학생을 걷게 해서 도는 중임을 말하고, 카드 머리에 남은 건 손이 필요할 때만
        // 깜빡이는 동그라미 하나다.
        //
        // 방마다 pane 하나당 점 하나 — 방을 열지 않고도 "누가 나를 기다리는지"가
        // 보이게 한다(사용자). 색이 곧 상태다: 대기=danger(내가 엔터를 쳐야 풀린다) ·
        // 작업 중=accent · 방금 끝남=success · 쉬는 중=흐린 회색. 순서는 leaves
        // 순서라 pane 이 늘거나 줄기 전까진 점의 자리가 고정된다.
        //
        // `sb_busy` 하나로 뭉뚱그리던 것을 여기서 가른다 — 그건 `status != "idle"`
        // 이라 **엔터를 기다리는 pane 도 작업 중과 같은 파란 점**이었다. 정작 손이
        // 필요한 쪽이 바쁜 쪽과 구별되지 않던 게 이 화면의 가장 큰 거짓말이었다.
        let sb_dots: Vec<Vec<[u8; 4]>> = (0..sb_labels.len())
            .map(|i| {
                self.window_leaves(i)
                    .iter()
                    .chain(self.room_undocked(i).iter())
                    .map(|id| self.pane_state_color(id))
                    .collect()
            })
            .collect();
        let sb_expand_t: Vec<f32> = (0..sb_labels.len())
            .map(|i| self.expand_progress(i))
            .collect();
        let sb_summary: Vec<String> = (0..sb_labels.len()).map(|i| {
            if self.collapsed_windows.contains(&i) || (Density::sidebar(tab_strip_w).is_wide()) { self.collapsed_room_summary(i) }
            else { String::new() }
        }).collect();
        let sb_row_drop: Option<(String, crate::DropZone, String)> = self
            .sidebar_row_drag
            .as_ref()
            .filter(|d| d.active)
            .and_then(|d| {
                d.target
                    .as_ref()
                    .map(|(t, z)| (t.clone(), *z, d.pane.clone()))
            });
        // 펼치기 버튼의 사각은 클릭 판정과 같은 것을 쓴다 — 페인트 루프는 `&self`
        // 를 다시 못 빌리므로(GPU 를 이미 빌렸다) 방 인덱스로 늘어놓고 들어간다.
        let sb_expand: Vec<Option<(f32, f32, f32, f32)>> = (0..sb_labels.len())
            .map(|i| {
                sb_tabs
                    .iter()
                    .find(|(ti, _)| *ti == i)
                    .and_then(|(_, r)| self.window_expand_rect(i, *r))
            })
            .collect();
        // 방 메뉴 문구도 **그 방** 기준이라 여기서 미리 읽는다 — 페인트 루프는 GPU 를
        // 이미 빌려 `&self` 메서드를 다시 못 부른다(위 `sb_expand` 와 같은 이유).
        let sb_menu_list = self
            .sidebar_menu
            .as_ref()
            .map(|(_, _, room, _)| self.room_body_is_list(*room))
            .unwrap_or(false);
        // 펼친 방의 pane 한 줄씩 — 이름·색을 여기서 뽑아 둔다. `pane_character_if_known`
        // 이 `ws` 를 잠그므로 GPU 를 빌린 페인트 루프 안에서 부르면 그 자리에서 멈춘다.
        // 줄에 적는 건 **그 pane 이 무엇을 하고 있나**(claude · zsh · 편집기…)다.
        // 학생 이름은 얼굴이 이미 말하고 있어, 글자로 한 번 더 쓰면 같은 말이 두 번
        // 나오고 정작 pane 을 가르는 정보가 자리를 잃는다(사용자: "학생이름은 빼고").
        // 배치도 칸에 쓸 활성 pane — 칸마다 락을 잡지 않게 여기서 한 번만 뜬다
        // (페인트 루프는 gpu 를 빌린 상태라 `&self` 메서드도 못 부른다).
        let sb_active_pane = self.ws.lock().unwrap().active_pane.clone();
        // 배치도 칸과 꼬리 줄이 **같은 것**을 말한다 — 한쪽만 고치면 같은 pane 이
        // 자리마다 다른 얼굴을 갖는다. 그래서 계산은 한 벌이다.
        let pane_info = |id: &String| -> SidebarRowInfo {
            {
                // 얼굴은 claude 가 붙은 pane 에만 — 셸만 도는 자리에 학생이 먼저 앉아
                // 있으면 목록이 "이미 일하는 중"이라고 거짓말한다.
                // 거울 pane 은 저쪽 claude 가 로컬 프로세스 표에 없어 `pane_claude_ready`
                // 도 `pane_character_if_known` 의 관문도 못 넘는다 — 그래서 맥미니 방의
                // 칸이 전부 빈 터미널 아이콘이었다(2026-09-07 「미니맵 테마 적용 안 돼」).
                // 화면의 statusline 표식으로 저쪽 claude 를 확인하고, 배정(unfold 가
                // 원격 명부에서 옮겨 적은 이름)을 그대로 얼굴로 쓴다.
                let who = {
                    let ws = self.ws.lock().unwrap();
                    self.display_pane_char(&ws, id)
                }
                .unwrap_or_default();
                let identity = MachineIdentity::for_pane(
                    Some(id.as_str()),
                    crate::info::cached_local_machine_name(),
                );
                let machine = identity.remote.then(|| identity.name.clone());
                let (is_cur, icon, tab_peeks) = {
                    let ws = self.ws.lock().unwrap();
                    let is_cur = ws.active_pane.as_deref() == Some(id.as_str());
                    // 활성 탭 기준(Deref) — 칸/줄은 pane 하나를 대표하므로
                    // 보이는 탭이 말하는 게 맞다.
                    let icon = ws
                        .panes
                        .get(id)
                        .map(|p| match &p.content {
                            PaneContent::Web(_) => "globe",
                            PaneContent::Screen(_) => "monitor",
                            PaneContent::Image(_) => "image",
                            PaneContent::Markdown(_) => "file-text",
                            _ => self.pane_program_icon(&ws, id),
                        })
                        .unwrap_or("terminal");
                    // 배치도 칸이 「뒤에 누가 더 있다」를 말할 재료. 이미 잡은 락
                    // 통행에서 같이 꺼낸다 — 칸마다 다시 잠그면 매 프레임 pane 수만큼
                    // 늘어난다.
                    let tab_peeks = ws
                        .panes
                        .get(id)
                        .map(|p| {
                            let at = p.active_tab.min(p.tabs.len().saturating_sub(1));
                            p.tabs
                                .iter()
                                .enumerate()
                                .map(|(i, t)| {
                                    let pid = t.pid.as_deref();
                                    // 이름은 탭 알약과 같은 사슬이다(붙인 제목 →
                                    // OSC → 프로세스). 여기만 다른 규칙을 쓰면 같은
                                    // 탭이 자리마다 다른 이름으로 불린다.
                                    let label = self
                                        .tab_loading_title(t, id)
                                        .or_else(|| t.title.clone().filter(|s| !s.trim().is_empty()))
                                        .or_else(|| {
                                            pid.and_then(|q| self.pty.get(q))
                                                .and_then(|p| p.osc_title())
                                                .filter(|s| !s.is_empty())
                                        })
                                        .unwrap_or_else(|| {
                                            pid.map(|q| {
                                                Self::resolve_pane_label(&self.pty, q, None)
                                            })
                                            .unwrap_or_default()
                                        });
                                    TabPeek {
                                        who: pid.and_then(|q| self.display_tab_char(&ws, q)),
                                        label,
                                        active: i == at,
                                    }
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    (is_cur, icon, tab_peeks)
                };
                let label = self.pane_row_label(id);
                let waiting = self.pane_needs_you(id);
                let act = self.pane_activity.get(id);
                // 걷게 할 조건은 헤더 진행 바와 **같은 한 벌**을 쓴다. 기다리는 중은
                // 빠진다 — 그건 도는 게 아니라 멈춘 것이고, 걸으면서 동시에 나를
                // 부르면 두 신호가 서로를 부정한다.
                let fixture_secs = crate::sidebar_pulse::fixture_busy_secs(id);
                let busy = self.pane_is_busy(id) || fixture_secs.is_some();
                let busy_secs = act
                    .and_then(|a| a.busy_since)
                    .map(|t| t.elapsed().as_secs())
                    .or(fixture_secs);
                let student = self.row_student(id);
                // 칸은 보이는 탭을 대표한다 — 바탕 셸 옆 탭에서 하네스가 돌면 첫 탭 PTY 로는 셸이 잡혀 로고가 안 선다.
                let shown = self.ws.lock().unwrap().active_tab_pid(id);
                let who = if crate::sidebar_pulse::fixture_on() { student.who.clone() } else { who };
                SidebarRowInfo {
                    student,
                    who,
                    agent: self.tab_harness(&shown),
                    pane: shown,
                    label,
                    color: self.pane_state_color(id),
                    is_cur,
                    // 못 본 완료 — 방이 아니라 **이 줄** 이 숨쉰다(사용자: "숨쉬기효과
                    // 윈도우전체가 아니라 완료된세션하나만"). window_alert 가 아니라
                    // unread_panes 를 보는 이유: 전자는 배경 방에만 서고, 지금 보고
                    // 있는 방에서 옆 pane 이 끝난 것도 알려야 한다. 내가 그 pane 을
                    // 보는 순간 sync_dock_badge 가 지운다.
                    //
                    // 대기 중이면 양보한다 — `handle_attention` 이 unread 에도 넣기
                    // 때문에 둘이 같이 서고, 그러면 한 줄에 느린 숨과 빠른 깜빡임이
                    // 겹쳐 어느 쪽도 안 읽힌다. 급한 쪽이 이긴다.
                    alert: !waiting && self.unread_panes.contains(id),
                    waiting,
                    quiet: self.blink_quiet.contains(id),
                    signal: PaneSignal::of(crate::pane_signal::Facts {
                        waiting,
                        compacting: act.is_some_and(|a| matches!(a.state, crate::agent_state::AgentState::Compacting)),
                        compact_pct: act.and_then(|a| a.compact_pct),
                        busy,
                        error: act.is_some_and(|a| matches!(a.state, crate::agent_state::AgentState::Error { .. })),
                        done: self.unread_panes.contains(id),
                        behind: act.is_some_and(|a| a.bg_active),
                    }),
                    shake: self.trouble_at.get(id).map_or(0.0, |at| crate::pane_signal::shake(at.elapsed().as_secs_f32())),
                    error: act.is_some_and(|a| a.has_error),
                    trouble: act.and_then(|a| a.stalled.clone()),
                    busy,
                    stashed: self
                        .closed_panes
                        .iter()
                        .any(|c| c.stashed && c.alive && c.pane_id == *id),
                    retention_label: self.closed_panes.iter()
                        .find(|c| c.alive && c.pane_id == *id).and_then(ClosedPane::retention_label),
                    icon,
                    tab_peeks,
                    // ⚠️ `pane_activity` 의 키는 **leaf id** 다(`refresh_pane_activity`
                    // 가 `ws.panes` 순회로 채운다). 얼굴·라벨과 달리 여기서 탭 pid 로
                    // 접으면 **오히려 어긋난다** — 함정이 반대 방향이다.
                    bg_active: act.map(|a| a.bg_active).unwrap_or(false),
                    compact_pct: act.and_then(|a| a.compact_pct),
                    busy_secs,
                    machine,
                    fade: 1.0,
                    clip: None,
                }
            }
        };
        let sb_row_info: Vec<SidebarRowInfo> =
            sb_rows.iter().map(|(_, id, _)| pane_info(id)).collect();
        let sb_mini_info: Vec<SidebarRowInfo> =
            sb_mini.iter().map(|(_, id, _)| pane_info(id)).collect();
        // 별도창 칸도 같은 정보로 — pane_info 는 트리를 안 보므로 트리 밖 pane 에도 된다.
        let sb_undock_info: Vec<SidebarRowInfo> =
            sb_undock.iter().map(|(_, id, _)| pane_info(id)).collect();
        let settle = |infos: &mut [SidebarRowInfo], items: &[(usize, String, (f32, f32, f32, f32))], key: &str| {
            let glide = &self.info.navigation.glide;
            for (info, (wi, id, _)) in infos.iter_mut().zip(items) {
                let (fade, clip) = sb_card_motion.get(wi).copied().unwrap_or((1.0, None));
                info.fade = if key.is_empty() { fade } else { fade * glide.appear(&format!("{key}:{id}")) };
                info.clip = clip;
            }
        };
        let (mut sb_row_info, mut sb_mini_info, mut sb_undock_info) = (sb_row_info, sb_mini_info, sb_undock_info);
        settle(&mut sb_row_info, &sb_rows, "row");
        // 빠진 줄은 제자리에서 잠깐 흐려지며 남는다 — 남은 줄은 그사이 빈자리를 메운다. 그림만 남고 눌리지 않는다.
        let sb_row_leaving = SIDEBAR_LEAVING.with(|l| l.borrow_mut().pass(
            self.info.navigation.glide.now(), crate::motion::still(), self.windows.len(), &sb_rows, &sb_row_info,
            |wi| sidebar_shown && !self.tabs_on_top && !self.collapsed_windows.contains(&wi) && self.room_body_is_list(wi),
        ));
        for (_, id, ..) in &sb_row_leaving {
            self.info.navigation.glide.forget(&format!("row:{id}"));
        }
        settle(&mut sb_mini_info, &sb_mini, "mini");
        settle(&mut sb_undock_info, &sb_undock, "");
        // 펼친 방에서 그 방의 알림·대기를 **줄이 이미 말하고 있는가**. 말하고 있으면
        // 카드 머리는 조용히 둔다 — 같은 뜻을 두 겹으로 칠하면 결국 방 전체가 빛나
        // 고치기 전으로 돌아간다. 접힌 방은 줄이 없으니 여기에 안 들고, 머리가 계속
        // 말한다(그때는 그게 유일한 자리다).
        let mut sb_row_alert_win: std::collections::HashSet<usize> = Default::default();
        let mut sb_row_wait_win: std::collections::HashSet<usize> = Default::default();
        // 배치도 칸도 같은 말을 한다 — 칸이 통째로 숨쉬게 된 뒤로는 목록과 똑같은
        // 자격이다. 여기 안 넣으면 배치도 모드에서 칸과 머리 점이 같이 떠, 목록을
        // 고치며 없앴던 두 겹 칠하기가 그대로 되살아난다(실측: 캡처에 둘 다 떴다).
        let signalled = sb_rows
            .iter()
            .zip(sb_row_info.iter())
            .chain(sb_mini.iter().zip(sb_mini_info.iter()))
            .chain(sb_undock.iter().zip(sb_undock_info.iter()));
        for ((wi, _, _), info) in signalled {
            if info.alert {
                sb_row_alert_win.insert(*wi);
            }
            if info.waiting {
                sb_row_wait_win.insert(*wi);
            }
        }
        // 아이콘 칩 모서리의 작업 점도 같은 구분을 따른다 — 사이드바를 좁혀 두면
        // 그 점이 그 방의 유일한 표시라, 여기서만 뭉뚱그리면 좁은 모드에서 다시
        // 거짓말이 된다.
        let sb_wait: Vec<bool> = (0..sb_labels.len())
            .map(|i| {
                self.window_leaves(i)
                    .iter()
                    .chain(self.room_undocked(i).iter())
                    .any(|id| self.pane_needs_you(id))
            })
            .collect();
        // 그 기다림이 아직 깜빡일 자격이 있나 — 사람이 그 방을 보러 와 멈춘 칸만 기다리면 점은 서 있다.
        let sb_wait_loud: Vec<bool> = (0..sb_labels.len())
            .map(|i| {
                self.window_leaves(i)
                    .iter()
                    .chain(self.room_undocked(i).iter())
                    .any(|id| self.pane_needs_you(id) && !self.blink_quiet.contains(id))
            })
            .collect();
        // Per-window "unseen notification" flag: a pane finished / needs
        // attention while this window sat in the background. The tab pulses
        // (synced to the cursor blink) until the user switches to it. Unlike
        // sb_done's brief flash, this persists across the whole alert.
        let sb_alert: Vec<bool> = (0..sb_labels.len())
            .map(|i| self.window_alert.contains(&i))
            .collect();
        // 방 탭을 끌고 있는 동안 떨어질 자리. 탭 자체는 제자리에 두고 삽입선만
        // 그린다 — 실제 이동은 release 뿐이라, 놓기 전엔 "여기로 간다"만 알면 된다.
        let win_drag_target: Option<usize> = self
            .win_tab_drag
            .as_ref()
            .filter(|d| d.active && d.machine.is_none())
            .map(|d| d.target);
        // Which tab the cursor is over (for hover affordance + showing × only
        // where the user is pointing, Warp-style).
        let sb_cursor = self.cursor_px;
        // 파일트리 「..」 의 윗 폴더 — 그리기 패스는 gpu 를 빌린 채라 여기서 미리 구한다.
        let ft_up = self.file_tree.visible.then(|| self.active_shell_cwd()).flatten().and_then(|cwd| cwd.parent().map(std::path::Path::to_path_buf));
        // ⋮ 메뉴의 대화 보기 칸 — 아래 그리기 패스는 gpu 를 빌린 채라 메서드를 못 부른다.
        let handle_chat = self.handle_menu.clone().map(|pid| {
            let ws = self.ws.lock().unwrap();
            (pid.clone(), self.pane_view_toggle(&ws, &pid))
        });
        let sb_hover = sb_tabs
            .iter()
            .find(|(_, r)| {
                sb_cursor.0 >= r.0
                    && sb_cursor.0 <= r.0 + r.2
                    && sb_cursor.1 >= r.1
                    && sb_cursor.1 <= r.1 + r.3
            })
            .map(|(i, _)| *i);
        // 조합 중인 글자는 **조합기 주인**에게만 그린다. 예전엔 pane 을 안 가려서,
        // 터미널에서 치는 한글이 열려 있는 편집기에도 같이 떴다(사용자: "입력이
        // 동시에 되고"). 주인은 `ime_focus` 가 이미 알고 있다.
        let md_preedit = self.preedit.clone();
        let ime_editor: Option<String> = match &self.ime_focus {
            Some(crate::ImeFocus::Editor(id)) => Some(id.clone()),
            _ => None,
        };
        // Raw-editor cursor blink phase (shared with the terminal cursor), read
        // before the gpu borrow so the editor cursor blinks in step.
        let raw_cursor_on = self.cursor_blink_on(std::time::Instant::now());
        // In-pane tab hit rects, collected during the header paint (needs the
        // measured tab widths) and published to self after the gpu borrow.
        let mut tab_hits: Vec<(String, usize, (f32, f32, f32, f32))> = Vec::new();
        let mut active_pills: Vec<(String, f32, f32, f32, f32)> = Vec::new();
        // 칸 몸과 이어 붙인 지금 탭 자리 — 작업 날씨가 이 안에만 내린다.
        let mut tab_heads: Vec<(String, f32, f32, f32, f32)> = Vec::new();
        // 끄는 탭이 놓일 틈 `(틈 x, 머리 y)` 와 이 장면에 본 손에 든 탭.
        let mut strip_gap: Option<(f32, f32)> = None;
        let mut carried: Option<CarriedTab> = None;
        let mut tab_close_hits: Vec<(String, usize, (f32, f32, f32, f32))> = Vec::new();
        // 계정이 바뀐 pane 의 「재시작」 칩 — gpu 대여가 끝난 뒤 self 로 옮긴다.
        let mut restart_chip_hits: Vec<(String, (f32, f32, f32, f32))> = Vec::new();
        let mut plus_hits: Vec<(String, (f32, f32, f32, f32))> = Vec::new();
        let mut more_hits: Vec<(String, (f32, f32, f32, f32))> = Vec::new();
        // Tab-overflow windowing per pane: (id, effective first, visible
        // count, active tab this frame) — written back to ws.panes after the
        // gpu borrow so the wheel handler and next frame's reveal check see
        // the clamped values.
        let mut pane_tab_windowing: Vec<(String, usize, usize, usize)> = Vec::new();
        let mut image_btn_hits: Vec<(String, ImageBtn, (f32, f32, f32, f32))> = Vec::new();
        // Terminal-pane right-action cluster hit rects. Rebuilt every frame
        // so a stale rect can't outlive its glyph after a layout change.
        let mut pane_action_hits: Vec<(String, ActionKind, (f32, f32, f32, f32))> = Vec::new();
        let mut confirm_btn_hits: Vec<(ConfirmBtn, (f32, f32, f32, f32))> = Vec::new();
        // 맥은 확인을 AppKit 팝오버·시트로 띄운다(`macos_ui::popover_confirm`).
        let close_confirmation = self.confirm_close.as_ref()
            .filter(|_| !cfg!(target_os = "macos") && self.close_confirmation_terminal().is_none())
            .cloned();
        let close_anchor = close_confirmation.as_ref().and_then(|dlg| self.close_anchor(dlg));
        // `g` 대여가 끝난 뒤에 대기 상태로 되쓴다 — 그리는 동안은 `&self` 만 잡는다.
        let mut account_confirm_hits: Vec<(
            crate::session::AccountSwitchBtn,
            (f32, f32, f32, f32),
        )> = Vec::new();
        let mut swap_confirm_hits: Vec<(crate::session::CharacterSwapBtn, (f32, f32, f32, f32))> =
            Vec::new();
        let mut move_confirm_hits: Vec<(crate::drag_transfer::MoveBtn, (f32, f32, f32, f32))> = Vec::new();
        let mut restore_btn_hits: Vec<(RestoreBtn, (f32, f32, f32, f32))> = Vec::new();
        let restore_toast_visible = self.restore_applying.is_some() || self.restore_progress.is_some();
        let restore_bottom_reserved = self.bottom_reserve_h();
        let win_h_logical = win_px.1 / scale;
        let settings_btn = self.settings_btn_rect(win_h_logical);
        self.settings_btn_rect = settings_btn;
        self.feedback_btn_rect = self.feedback_btn_rect(win_h_logical);
        // 트레이 기하는 `&self` 메서드라 아래 `self.gpu.as_mut()` 빌림 안에서는
        // 못 부른다 — 다른 chrome rect 들과 같이 여기서 미리 읽는다.
        let sidebar_tray = self.sidebar_tray_rects(win_h_logical);
        self.disk_warning.card = sidebar_tray.as_ref().and_then(|t| t.disk);
        let disk_card = self.disk_card();
        let file_tree_toggle = self.file_tree_toggle_rect();
        let sidebar_toggle = self.sidebar_toggle_rect();
        let band_rects = self.band_rects();
        let view_switch = self.view_switch_rects();
        // 제목 띠에 앉는 맨 윗줄 칸 머리가 비울 왼쪽 — 신호등·접기 단추와 접힌 사이드바의 주의 점 자리.
        let band_reserve = if crate::rex_band() { file_tree_toggle.0 + file_tree_toggle.2 + BAND_DOT_ROOM } else { 0.0 };
        let tray_alert = crate::statusbar::alert_summary(&self.statusbar, self.disk_card().as_ref());
        self.statusbar.disk = self.disk_card();
        let tray_icons = self.tray_icons();
        // 타이틀바 제목을 가운데 세울 때 오른쪽 한계로 쓴다 — 같은 이유로 여기서
        // 미리 읽는다(`g` 가 self.gpu 를 잡은 뒤엔 &self 메서드를 못 부른다).
        let git_col_toggle = self.git_col_toggle_rect();
        let settings_title = self.settings_title_rect();
        // Caret blink for the commit-modal message box, computed before `g`
        // borrows `self.gpu` (the blink helper takes `&self`).
        let commit_caret_on = self.cursor_blink_on(std::time::Instant::now());
        // Per-header completion-flash strength, sampled before `g` borrows
        // `self.gpu` (the header loop can't call `&self` while `g` is live).
        let header_flash: Vec<Option<f32>> = headers
            .iter()
            .map(|h| self.notify_flash_factor(&h.active_tab_pid))
            .collect();
        // "빠른 파일" 목록 — &self 메서드라 아래 &mut self.gpu 빌림 안에서는 못 부른다.
        // 빌림 전에 스냅샷(파일트리 렌더에서 로컬로 소비).
        self.track_instruction_pane();
        let quick_files_list = if self.file_tree.visible { self.quick_files() } else { Vec::new() };
        // 아래 &mut self.gpu 빌림 안에서 &self 메서드를 못 부른다 — 미리 스냅샷.
        // 학생 도트 배너 가시 상태 → 애니 타이머(handler.rs)와 damage 게이트
        // (render_frame)가 참조. 배너가 사라진 프레임에 false로 떨어져
        // 애니 redraw 펌프가 저절로 멈춘다.
        // 걷는 학생 표시는 이 프레임에서 `draw_student_walk` 가 다시 세운다 —
        // 여기서 내려야 걷던 pane 이 멈춘 뒤 타이머가 저절로 잠든다.
        STUDENT_WALK_ANIMATING.store(false, std::sync::atomic::Ordering::Relaxed);
        crate::sprites::reset_chrome_due();
        STUDENT_SPRITE_ANIMATING.store(
            // waiting(승인 대기)·standing(입력박스 위)은 렌더 펌프가 없는 정적
            // 상태에서도 idle 애니가 돌아야 해서 이 타이머에 의존한다. 스피너
            // 도트는 working 30fps 펌프가 있고, statusline 프사는 정적이라 불필요.
            !banner_slots.is_empty() || !waiting_slots.is_empty() || !standing_slots.is_empty(),
            std::sync::atomic::Ordering::Relaxed,
        );
        // `[Image #N]` 썸네일 — transcript 를 읽는 일이라 gpu 를 빌리기 전에 끝낸다.
        let tip_box = tip_hit.as_ref().map(|(_, _, b)| *b);
        let image_tip = self
            .pump_image_tip(tip_hit.map(|(pane, n, _)| (pane, n)))
            .zip(tip_box);
        // 번호·제목·기기를 같은 활성 탭에서 떠야 탭 전환 때 서로 다른 창을
        // 가리키지 않는다. 기기 이름은 준비된 캐시만 읽어 GUI에서 fork하지 않는다.
        let pane_identities: HashMap<String, PaneIdentity> = {
            let ws = self.ws.lock().unwrap();
            let local_name = crate::info::cached_local_machine_name();
            footer_slots.iter()
                .filter_map(|(id, ..)| ws.panes.get(id).map(|pane| (id, pane)))
                .map(|(id, pane)| {
                    let tab = pane.tabs.get(pane.active_tab);
                    let tab_pid = ws.active_tab_pid(id);
                    let active_is_terminal = tab.is_some_and(|tab| tab.term().is_some());
                    let shown = pane_identity::shown_pane_id(&tab_pid, active_is_terminal);
                    let title = if self.show_pane_numbers {
                        self.shell_loading_title(&ws, id).or_else(|| tab.and_then(|t| t.title.clone()))
                            .filter(|s| !s.trim().is_empty())
                            .or_else(|| (tab_pid == *id && pane.title_pinned)
                                .then(|| pane.title.clone()).flatten()
                                .filter(|s| !s.trim().is_empty()))
                            .or_else(|| self.display_tab_char(&ws, &tab_pid))
                            .unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let machine = MachineIdentity::for_pane(
                        pane_identity::terminal_identity_pid(
                            &tab_pid,
                            active_is_terminal,
                        ),
                        local_name,
                    );
                    (id.clone(), PaneIdentity { shown, title, machine })
                })
                .collect()
        };
        // Resolve before borrowing the GPU; the titlebar uses the same active-tab
        // identity as terminal art, never a stale local session binding.
        let titlebar_character = {
            let ws = self.ws.lock().unwrap();
            ws.active_pane.as_ref().and_then(|id| {
                let pane = ws.panes.get(id)?;
                pane.term()?;
                let tab_pid = ws.active_tab_pid(id);
                if kasa_remote::remote::is_remote_pane(&tab_pid) {
                    let (_, row) = crate::machinescol::remote_pane_facts(&tab_pid)?;
                    if row.get("harness").is_some_and(serde_json::Value::is_null)
                        || row.get("name").and_then(|name| name.as_str())
                            .is_none_or(|name| name.is_empty())
                    {
                        return None;
                    }
                }
                self.display_tab_char(&ws, &tab_pid)
            })
        };
        let titlebar_loading = {
            let ws = self.ws.lock().unwrap();
            ws.active_pane.as_deref().and_then(|id| self.shell_loading_title(&ws, id))
        };
        // Focus decoration uses the same current character as terminal art.
        // Resolve before borrowing the GPU, so mirrors never fall back to an
        // old local session binding or fail the local process-table gate.
        let (active_pane, pane_chars, claude_panes, overridden_handles) = {
            let ws = self.ws.lock().unwrap();
            let chars: HashMap<String, String> = footer_slots.iter()
                .filter_map(|(id, ..)| self.display_pane_char(&ws, id).map(|name| (id.clone(), name)))
                .collect();
            let agents: std::collections::HashSet<String> = footer_slots.iter()
                .filter(|(id, ..)| {
                    let pid = ws.active_tab_pid(id);
                    self.pty.get(&pid).and_then(|p| p.active_agent()).is_some()
                        || mirror_claude_panes.contains(id)
                })
                .map(|(id, ..)| id.clone())
                .collect();
            let overridden_handles: HashSet<String> = if matches!(crate::pane_options::Header::current(),
                crate::pane_options::Header::Hover | crate::pane_options::Header::Hidden)
            {
                footer_slots.iter()
                    .filter(|(id, ..)| ws.panes.get(id).is_some_and(|pane| pane.header_override == Some(false)))
                    .map(|(id, ..)| id.clone())
                    .collect()
            } else {
                HashSet::new()
            };
            (ws.active_pane.clone(), chars, agents, overridden_handles)
        };
        let settings_window_open = self.settings_window_open();
        let onboarding_title = self.onboarding_modal();
        let onboarding_snapshot = self.onboarding_panel_rect().and_then(|panel| {
            self.with_onboarding_panel(|app| app.native_settings_snapshot(panel, app.cursor_px, app.last_blink_on, 0.0)).flatten()
        });
        let mut settings_paint = None;
        // 원격 방 이름 편집칸 — GPU 를 빌리기 전에 읽어 둔다.
        self.info.navigation.rename = self.remote_rename_overlay();
        let room_rename_view = self.room_rename_view();
        let room_rename_index = self.room_rename.editing.as_ref().map(|(i, _)| *i);
        if room_rename_view.is_some() { crate::lineedit::clear_geometry(crate::chrome::ROOM_FIELD); }
        let claude_notice = self.account_menu.then(|| crate::session::account_sync_notice(&self.set_claude_account)).flatten();
        let claude_observations: ClaudeObservations = self.set_claude_accounts.iter()
            .map(|account| (account.id.clone(), (self.claude_account_usage(&account.id), self.claude_account_status(&account.id))))
            .collect();
        let mut weather_rows = Vec::new();
        if self.weather.settings.enabled && self.weather.settings.style == crate::weather::model::RainStyle::Showers
            && !self.tabs_on_top && tab_strip_w > 0.0 {
            for (_, id, rect) in sb_rows.iter().chain(&sb_mini).chain(&sb_undock) {
                let y = rect.1.max(sb_view.0);
                let bottom = (rect.1 + rect.3).min(sb_view.0 + sb_view.1);
                if bottom > y { weather_rows.push((id.clone(), rect.0, y, rect.2, bottom - y)); }
            }
        }
        let custom_indicators = self.weather.refresh_custom_indicators();
        let mut weather_spots = Vec::new();
        let live_zoom_now = self.live_zoom().map(str::to_string);
        let mirror_badges: Vec<(String, (f32, f32, f32, f32), crate::mirror_follow::SourceBadge)> = self
            .mirror_badges(Instant::now())
            .into_iter()
            .filter_map(|(pane, tab, badge)| {
                body_rects.iter().find(|(id, _)| *id == pane).map(|(_, rect)| (tab, *rect, badge))
            })
            .collect();
        let mut mirror_badge_hits = Vec::new();
        let floating_capsules = self.floating_capsules();
        let capsule_area = self.pane_area().bounds();
        let mut capsule_hits = Vec::new();
        crate::turn_probe::frame_mark(1);
        if let Some(g) = self.gpu.as_mut() {
            g.clear_chrome();
            g.custom_indicators = custom_indicators;
            // Upload any image pane's pixels once, then queue each for this
            // frame. The image pass (in g.render) paints under the chrome so
            // pane headers / focus ring / dim overlay land on top.
            for (id, image, _, _, rot, _) in &image_slots {
                // Per-(image, rotation, frame) cache key. The image pointer is in
                // the key because one pane can hold several image tabs — keying on
                // pane id alone made the 2nd image tab collide with the 1st's
                // texture (has_image hit → 2nd/switched image showed the 1st's
                // pixels, 사용자: 같은 pane에 이미지 띄우면 이전 게 덮어써짐).
                let cur = image.cur_idx();
                let key = format!("{id}-p{:x}-r{rot}-f{cur}", Arc::as_ptr(image) as usize);
                if !g.has_image(&key) {
                    let (rgba, w, h) = rotate_rgba_cw(image.cur_rgba(), image.w, image.h, *rot);
                    g.upload_image(&key, &rgba, w, h);
                }
            }
            if !classroom_slots.is_empty() && !g.has_image("kasa:classroom") {
                if let Some((rgba, w, h)) = workspace_background_rgba() {
                    g.upload_image("kasa:classroom", &rgba, w, h);
                }
            }
            if g.window_material() {
                // Side columns tint the material on their own; layering this under them would double the tint.
                let (left, right) = if sidebar_on_right {
                    (git_col_w, if sb_paint_w > 0.0 { sb_paint_x } else { win_px.0 / scale })
                } else {
                    (sb_paint_w, if git_col_w > 0.0 { git_col_x } else { win_px.0 / scale })
                };
                let base = crate::window_glass::over_material(theme::titlebar_bg());
                let win_h = win_px.1 / scale;
                if tree_col_w > 0.0 {
                    let (tree_l, tree_r) = (tree_col_x.clamp(left, right), (tree_col_x + tree_col_w).clamp(left, right));
                    g.rect(left, 0.0, (tree_l - left).max(0.0), win_h, base);
                    g.rect(tree_l, 0.0, tree_r - tree_l, tree_col_top, base);
                    g.rect(tree_l, tree_col_top, tree_r - tree_l, (win_h - tree_col_top).max(0.0),
                        crate::window_glass::over_material(tree_col_bg));
                    g.rect(tree_r, 0.0, (right - tree_r).max(0.0), win_h, base);
                } else {
                    g.rect(left, 0.0, (right - left).max(0.0), win_h, base);
                }
            } else {
                g.backdrop_rect(0.0, 0.0, win_px.0 / scale, win_px.1 / scale, theme::titlebar_bg());
            }
            let card_radius = theme::radius_md();
            for ((_, x, y, w, h), slot) in footer_slots.iter().zip(&slots) {
                g.backdrop_round_rect((*x, *y, *w, *h), card_radius,
                    kasa_gridview::palette::toward(theme::pane_bg(), theme::titlebar_bg(), slot.recede));
            }
            if let Some(seat) = seat_card {
                g.backdrop_round_rect(seat.tuple(), card_radius, theme::pane_bg());
            }
            let mut header_colors = std::collections::HashMap::new();
            if self.pane_options.padding_fill != crate::pane_fill::Fill::Off {
                for (view, frame) in slot_views.iter().zip(&fill_frames) {
                    let main = crate::pane_fill::paint(g, frame, view, self.pane_options.padding_fill);
                    if let Some(color) = main.filter(|color| self.pane_options.padding_fill_header && crate::pane_fill::header_reads_on(*color)) {
                        header_colors.insert(frame.pane.clone(), color);
                    }
                }
            }
            // 가린 결과 그림은 칠하지도 돌리지도 않고, 미리보기로도 안 연다 — 자리엔 `card_eye` 의 띠가 선다.
            let shown_images = crate::card_eye::visible_images(&inline_slots);
            paint_inline_images_below(g, &shown_images);
            g.draw_cells(&slot_views);
            paint_status_model_icons(g, &status_model_icons);
            for (id, image, (bx, by, bw, bh), zoom, rot, (pan_x, pan_y)) in &image_slots {
                let key = format!(
                    "{id}-p{:x}-r{rot}-f{}",
                    Arc::as_ptr(image) as usize,
                    image.cur_idx()
                );
                g.queue_image(&key, *bx, *by, *bw, *bh, *zoom, *pan_x, *pan_y);
            }
            crate::screen_stream::paint(g, &mut self.screen_views, &screen_slots, crate::screen_stream::Surface::Main, self.cursor_px);
            paint_inline_images(g, &shown_images);
            crate::inline_result::verify_frame(g, &shown_images);
            self.image_preview.collect(preview_window_id, self.active_window, g, &shown_images);
            self.media_preview.paint_cards(preview_window_id, self.active_window, g, &inline_slots, self.cursor_px);
            crate::card_eye::paint(g, preview_window_id, &inline_slots, self.cursor_px);
            // 학생 도트 — Clawd 배너 자리. idle 4프레임을 캐릭터당 1회 일괄
            // 업로드해 모든 pane이 공유하고, 매 프레임 시간 기반으로 현재
            // 프레임만 queue한다(재렌더는 배너 애니 타이머가 깨워줌).
            // 디코딩 실패 시 queue_image가 조용히 skip.
            let anim_ms = self.version_anim_start.elapsed().as_millis() as u64;
            // 그리기와 이미지 키는 `paint_student_overlays` 한 곳에 있고, 여기선
            // 이 창의 좌표로 모은 자리만 넘긴다.
            let student_slots = StudentOverlays {
                banner: std::mem::take(&mut banner_slots),
                spinner: std::mem::take(&mut spinner_slots),
                waiting: std::mem::take(&mut waiting_slots),
                standing: std::mem::take(&mut standing_slots),
                profile: std::mem::take(&mut profile_slots),
            };
            paint_student_overlays(g, &student_slots, anim_ms);
            crate::chat_view::paint_scrollbars(g, &self.chat_view);
            if g.has_image("kasa:classroom") {
                for (bx, by, bw, bh) in &classroom_slots {
                    g.queue_image_cover("kasa:classroom", *bx, *by, *bw, *bh);
                }
            }
            if !kasa_logo_slots.is_empty() {
                if !g.has_image("kasa:logo") {
                    if let Some((rgba, w, h)) = kasa_logo_rgba() {
                        g.upload_image("kasa:logo", &rgba, w, h);
                    }
                }
                for (bx, by, bw, bh) in &kasa_logo_slots {
                    g.queue_image_above("kasa:logo", *bx, *by, *bw, *bh);
                }
            }
            // /rename 세션명 아웃라인 — 입력박스 위 구분선 이름을 사각 테두리로(4변).
            for (x, y, w, h, col) in &title_outline_slots {
                let t = 1.5_f32;
                g.rect(*x, *y, *w, t, *col);
                g.rect(*x, *y + *h - t, *w, t, *col);
                g.rect(*x, *y, t, *h, *col);
                g.rect(*x + *w - t, *y, t, *h, *col);
            }
            // Markdown is laid out into chrome glyphs/rects here — after the
            // (empty) cell pass, before pane headers/borders so those land on
            // top. The returned content height feeds scroll clamping.
            // Rebuilt fresh each frame so a pane toggled out of raw mode (or
            // closed) drops its caret hit box.
            self.md_body_rects.clear();
            self.md_task_hits.clear();
            self.md_link_hits.clear();
            self.md_copy_hits.clear();
            let mut find_btn_hits: Vec<(String, FindBtn, (f32, f32, f32, f32))> = Vec::new();
            for (
                id,
                doc,
                (bx, by, bw, bh),
                scroll,
                raw_mode,
                lines,
                cursor,
                sel,
                h_scroll,
                lang,
                find,
                complete,
                diags,
                folds,
                wrap,
                extra,
                diff,
            ) in &md_slots
            {
                let content_h = if *raw_mode {
                    let lines = lines.as_ref().map_or(&[][..], |v| v.as_slice());
                    // Stash the body box so a mouse click can hit-test to a caret
                    // position (md_click_caret reads this).
                    self.md_body_rects.insert(id.clone(), (*bx, *by, *bw, *bh));
                    // 조합 중인 한글은 포커스를 가진 쪽에 그린다 — 찾기 바가
                    // 열려 있는데 문서 캐럿에 preedit 이 뜨면 어디에 쓰고 있는지
                    // 화면이 거짓말을 한다.
                    let mine = ime_editor.as_deref() == Some(id.as_str());
                    let pe = if mine { md_preedit.as_str() } else { "" };
                    let (body_pe, bar_pe): (&str, &str) = match find {
                        Some(_) => ("", pe),
                        None => (pe, ""),
                    };
                    // 펼친 헝크는 **그 줄을 덮는 헝크가 아직 있을 때만** 그린다 —
                    // 편집으로 자리를 잃은 펼침은 `store_diff` 가 닫지만, 그 사이
                    // 한 프레임을 엉뚱한 줄에 붙은 판으로 보내지 않는다.
                    let dv = diff.as_ref().map(|(d, peek)| crate::gitdiff::DiffView {
                        marks: &d.marks,
                        dels: &d.dels,
                        peek: peek
                            .and_then(|l| d.hunk_at(l).map(|h| (l, h.old.as_slice())))
                            .filter(|(_, old)| !old.is_empty()),
                    });
                    let h = g.draw_raw_editor(
                        lines,
                        *cursor,
                        *sel,
                        *bx,
                        *by,
                        *bw,
                        *bh,
                        *scroll,
                        *h_scroll,
                        lang,
                        body_pe,
                        raw_cursor_on,
                        find.as_ref().map(|f| (f.hits.as_slice(), f.idx)),
                        complete.as_ref().map(|(i, s, c)| (i.as_slice(), *s, *c)),
                        diags,
                        folds,
                        *wrap,
                        extra,
                        dv.as_ref(),
                    );
                    if let Some(f) = find {
                        for (btn, r) in Self::draw_find_bar(
                            g,
                            f,
                            *bx,
                            *by,
                            *bw,
                            bar_pe,
                            raw_cursor_on,
                            sb_cursor,
                        ) {
                            find_btn_hits.push((id.clone(), btn, r));
                        }
                    }
                    h
                } else {
                    // Upload this doc's inline images once (keyed per block).
                    for im in &doc.images {
                        if !g.has_image(&im.key) {
                            g.upload_image(&im.key, &im.rgba, im.w, im.h);
                        }
                    }
                    // 이 pane 의 선택만 넘긴다 — 마크다운 pane 이 둘일 때 다른
                    // pane 의 범위로 띠를 깔면 안 된다.
                    let sel = self
                        .md_render_sel
                        .as_ref()
                        .filter(|s| s.pane == *id)
                        .map(|s| (s.anchor.0, s.anchor.1, s.end.0, s.end.1));
                    let h = g.draw_markdown(&doc.blocks, doc.gen, *bx, *by, *bw, *bh, *scroll, sel);
                    self.md_task_hits.insert(id.clone(), g.md_task_rects.clone());
                    self.md_link_hits.insert(id.clone(), g.md_link_rects.clone());
                    self.md_copy_hits.insert(id.clone(), g.md_copy_rects.clone());
                    // 이 pane 이 그린 낱말 사각형을 옮겨 둔다 — 복사·히트테스트가
                    // 읽고, block_ys 와 같은 이유로 pane 별로 갈라야 한다.
                    let words = std::mem::take(&mut g.md_word_rects);
                    self.md_word_rects.insert(id.clone(), words);
                    // 블록별 문서좌표 y 를 pane 별로 옮겨 둔다 — Gpu 쪽은 pane
                    // 을 모르고 매 프레임 덮어써서, 마크다운 pane 이 둘이면
                    // 마지막 것만 남는다.
                    let ys = std::mem::take(&mut g.md_block_ys);
                    // Raw→Render 토글이 남긴 앵커: 이제야 새 레이아웃의 y 가
                    // 생겼으니 보던 줄을 화면 맨 위로 되돌린다. 한 프레임 늦는
                    // 건 어쩔 수 없다 — 위치는 그려봐야 알 수 있어서다.
                    if let Some(line) = self.md_scroll_anchor.remove(id) {
                        let i = doc
                            .block_lines
                            .partition_point(|&l| l <= line)
                            .saturating_sub(1);
                        let want = ys.get(i).copied().unwrap_or(0.0).max(0.0);
                        if (want - *scroll).abs() > 0.5 {
                            if let Ok(mut ws) = self.ws.lock() {
                                if let Some(pane) = ws.panes.get_mut(id) {
                                    pane.dirty = true;
                                    if let Some(m) = pane.markdown_mut() {
                                        m.scroll = want;
                                    }
                                }
                            }
                        }
                    }
                    self.md_block_ys.insert(id.clone(), ys);
                    h
                };
                self.md_content_h.insert(id.clone(), content_h);
            }
            self.md_find_rects = find_btn_hits;
            // 호버 툴팁 — pane 을 다 그린 뒤에 얹는다. pane 안에서 그리면 툴팁이
            // 경계를 넘는 순간 다음 pane 이 위를 덮어 반쪽만 남는다.
            if let Some((tip, hx, hy)) = self
                .hover
                .as_ref()
                .and_then(|h| h.text.as_ref().map(|t| (t.clone(), h.at.0, h.at.1)))
            {
                crate::layer::with(g, crate::layer::Layer::Tooltip, |g| {
                    Self::draw_hover_tip(g, &tip, hx, hy, win_px.0 / scale, win_px.1 / scale)
                });
            }
            // `[Image #N]` 썸네일 — 같은 이유로 pane 을 다 그린 뒤다. 텍스처를
            // 놓는 일이 있어 툴팁이 없는 프레임에도 부른다.
            crate::layer::with(g, crate::layer::Layer::Tooltip, |g| {
                Self::paint_image_tip(g, image_tip, win_px.0 / scale, crate::layer::float_span(win_px.1 / scale, status_h))
            });
            // 크롬 판 — 위 스트립과 사이드바 칼럼이 이어진 ㄴ 자다. 본문보다 한 톤
            // 들려 있어 터미널이 그 위에 얹힌 것처럼 읽힌다.
            //
            // 사이드바 칼럼을 여기서(스트립과 같은 시점에) 칠하는 건 신호등 때문이다.
            // 칼럼이 y=0 까지 올라와야 신호등이 사이드바 위에 앉는데, 아래쪽에서 칠하면
            // 스트립에 이미 그린 토글 아이콘을 덮어 버린다.
            // 맥의 재질 위에서는 팔레트 색을 반투명으로 얹고, 띠는 바탕 칠이 이미 덮었다.
            let material = g.window_material();
            let tint = |color| if material { crate::window_glass::over_material(color) } else { color };
            // 칸 머리가 띠에 앉는 배치에서는 그 밑에 첫 줄 글자가 이미 서 있다 — 바탕 칠이 띠까지 덮었으니 다시 칠하지 않는다.
            if !material && !crate::band_layout() {
                g.rect(0.0, 0.0, win_px.0 / scale, crate::layout_top(), theme::titlebar_bg());
            }
            if sb_paint_w > 0.0 {
                g.rect(sb_paint_x, 0.0, sb_paint_w, sb_win_h, tint(theme::panel_bg()));
                let seam = if sidebar_on_right { sb_paint_x } else { sb_paint_w - 1.0 };
                g.rect(seam, 0.0, 1.0, sb_win_h, theme::border());
            }
            if git_col_w > 0.0 {
                g.rect(git_col_x, 0.0, git_col_w, sb_win_h, tint(git_col_bg));
                let seam = if sidebar_on_right { git_col_x + git_col_w - 1.0 } else { git_col_x };
                g.rect(seam, 0.0, 1.0, sb_win_h, theme::border());
            }
            if sb_sliding { g.push_clip(sb_paint_x, 0.0, sb_paint_w, sb_win_h); }
            let new_room_key = self.tmux.is_none();
            let nav_w = if self.activity.on { 0.0 } else { tab_strip_w };
            crate::sidebar_navigation::draw(g, &mut self.info, sb_cursor, nav_w,
                (tab_strip_x, sb_view.0, nav_w, sb_full_h), new_room_key);
            crate::sidebar_navigation::activity::draw(g, &mut self.activity, sb_cursor,
                (tab_strip_x, sb_view.0, tab_strip_w, sb_full_h), self.sidebar_scroll_px);
            self.statusbar.activity_on = self.activity.on;
            if sb_sliding { g.pop_clip(); }
            let band_over = crate::band::now() == crate::band::Band::Over;
            if band_over {
                g.begin_layer(crate::layer::Layer::Band as u8);
                crate::band::paint(g, &band_rects, if self.tabs_on_top { theme::titlebar_bg() } else { theme::panel_bg() });
                g.end_layer();
            }
            let over = |g: &mut gpu::GpuRenderer, on: bool| match (band_over, on) {
                (true, true) => g.begin_layer(crate::layer::Layer::Band as u8),
                (true, false) => g.end_layer(),
                _ => {}
            };
            over(g, true);
            if let Some(rect) = settings_title {
                crate::native_controls::toolbar_button(g, rect, sb_cursor, "settings-2", settings_window_open);
                g.icon_tip(rect, Tip::shortcut("설정 열기", Shortcut::Settings));
            }

            if let Some(rect) = git_col_toggle {
                crate::native_controls::toolbar_button(g, rect, sb_cursor, if sidebar_on_right { "panel-left" } else { "panel-right" }, git_col_w > 0.0);
                g.icon_tip(rect, Tip::name(if git_col_w > 0.0 { "정보 칼럼 닫기" } else { "정보 칼럼 열기" }));
            }
            over(g, false);
            // Windows frameless window controls (min / max / close) at the
            // strip's right edge. Native decorations are off on Windows, so we
            // paint and route these ourselves — same chip family as the toggles.
            #[cfg(windows)]
            {
                let ctrls = Self::win_control_rects(win_px.0 / scale);
                let icons = ["minus", "maximize", "x"];
                for (i, &(bx, by, bw, bh)) in ctrls.iter().enumerate() {
                    let names = ["창 최소화", if self.window.as_ref().is_some_and(|w| w.is_maximized()) {
                        "창 크기 복원"
                    } else { "창 최대화" }, "창 닫기"];
                    g.icon_tip((bx, by, bw, bh), Tip::name(names[i]));
                    let hover = sb_cursor.0 >= bx
                        && sb_cursor.0 <= bx + bw
                        && sb_cursor.1 >= by
                        && sb_cursor.1 <= by + bh;
                    if hover {
                        hover_rect(g, bx, by, bw, bh, theme::radius_sm());
                    }
                    let fg = if hover {
                        theme::text()
                    } else {
                        theme::text_dim()
                    };
                    let isz = theme::ICON_SIZE;
                    g.queue_icon(
                        icons[i],
                        bx + (bw - isz) / 2.0,
                        by + (bh - isz) / 2.0,
                        isz,
                        fg,
                    );
                }
            }
            // 위 스트립: 활성 세션 알약 + 현재 경로. 세로 탭 배치 전용 —
            // 탭이 위로 가면 탭들이 이 자리를 쓴다. 맥에서 칸 머리가 띠에 앉으면 그 머리가 제목이다.
            if !self.tabs_on_top && !crate::band_layout() {
                let (tbx, _, tbw, _) = file_tree_toggle;
                let px0 = tbx + tbw + 12.0;
                let ty = (title_h() - chrome_font) / 2.0;
                // 경로는 알약 뒤에 온다 — "무엇을 보고 있나" 다음이 "어디인가"다.
                // 폭은 알약을 그린 뒤에야 정해지므로 자리만 잡아 두고 아래에서 그린다.
                // Title-bar cwd chip follows the FOCUSED pane's shell cwd —
                // resolved through pane_current_cwd: the ~700ms cwd cache first
                // (which prefers the shell's OSC 9;9 report — the only accurate
                // source under PowerShell, whose process cwd never moves), then
                // the shell pid's real cwd. Falls back to kasaterm's own cwd
                // when the pane has no PTY (image / markdown) or nothing
                // resolved. Reading the cache also keeps this off the
                // per-frame lsof / ReadProcessMemory path it used to take.
                let cwd_str = {
                    let active = self.ws.lock().ok().and_then(|w| w.active_pane.clone());
                    // Borrow the two fields explicitly rather than calling
                    // `self.pane_current_cwd()` — `self.gpu` is already mutably
                    // borrowed above, so only a disjoint field borrow compiles.
                    let cache = &self.pane_cwd_cache;
                    let pty = &self.pty;
                    active
                        .and_then(|id| {
                            cache.get(&id).cloned().or_else(|| {
                                pty.get(&id).and_then(|p| {
                                    p.reported_cwd()
                                        .or_else(|| p.shell_pid().and_then(socket::pid_cwd))
                                })
                            })
                        })
                        .or_else(|| std::env::current_dir().ok())
                        .map(|p| Self::shorten_cwd(&p))
                        .unwrap_or_default()
                };
                // Active pane title (OSC 0/2 or shell process name).
                // Active pane's accent (surface.set_color) recolors the
                // title text too, so it matches the per-pane tabs.
                let title_color = {
                    let ws = self.ws.lock().unwrap();
                    ws.active_pane
                        .as_deref()
                        .and_then(|id| ws.panes.get(id))
                        .and_then(|p| p.color)
                        .unwrap_or_else(theme::text)
                };
                // active pane 의 claude 세션이 bg_agents(background kind)에 있으면
                // 포크/백그라운드 배지. pane_claude_sid = 실제 세션(fork 시 갈라진 것).
                let title_is_bg = self
                    .ws
                    .lock()
                    .ok()
                    .and_then(|w| w.active_pane.clone())
                    .and_then(|id| self.pane_claude_sid.get(&id).cloned())
                    .is_some_and(|sid| {
                        self.bg_agents
                            .lock()
                            .map(|m| m.contains_key(&sid))
                            .unwrap_or(false)
                    });
                // 원격 pane 이면 어느 기계인지 — 화면은 이 창이지만 학생은 저 기계에서
                // 돈다. 배지가 없으면 로컬과 겉이 똑같아 「왜 반응이 없지」가 된다
                // (2026-08-28 실측: 터널이 끊긴 원격 pane 을 로컬로 알고 입력했다).
                let title_machine: Option<(String, String)> = self
                    .ws
                    .lock()
                    .ok()
                    .and_then(|w| w.active_pane.clone())
                    .and_then(|id| pane_identities.get(&id))
                    .filter(|identity| identity.machine.remote)
                    .map(|identity| (identity.machine.name.clone(), identity.machine.label.clone()));
                // 첫 실행 마법사가 떠 있는 동안은 뒤 칸 이름 대신 시작 안내가 제목이다.
                let title_text: String = if onboarding_title {
                    crate::native_strings::text(crate::native_onboarding::TITLE).into_owned()
                } else {
                    let ws = self.ws.lock().unwrap();
                    let active = ws.active_pane.clone();
                    // claude code 가 이 pane 의 foreground 프로세스면 타이틀바에
                    // "학생 이름 · 작업명"(사용자: claude code 일 때만 학생 이름). zsh 등
                    // 일반 셸은 기존 process · tty 폴백. session-id 매칭은 /resume 시
                    // 실제 sessionId 가 주입값과 어긋나 깨졌다(사용자) → foreground 프로세스명
                    // ("claude")으로 판정해 resume·--session-id 무관하게 견고하다.
                    let claude_char = titlebar_character.clone();
                    // 목록 화면은 세션에 배정된 캐릭터와 구별되어야 한다.
                    let agents_active = active
                        .as_deref()
                        .map_or(false, |id| agents_view_panes.contains(id));
                    if agents_active {
                        let work = active
                            .as_deref()
                            .and_then(|id| ws.panes.get(id).and_then(|p| p.title.clone()))
                            .map(|t| crate::strip_activity_prefix(&t).to_string())
                            .filter(|s| !s.is_empty());
                        match work {
                            Some(w) => format!("KASA  ·  {w}"),
                            None => "KASA".to_string(),
                        }
                    } else if let Some(c) = claude_char {
                        let work = active
                            .as_deref()
                            .and_then(|id| ws.panes.get(id).and_then(|p| p.title.clone()))
                            .map(|t| crate::strip_activity_prefix(&t).to_string())
                            .filter(|s| !s.is_empty());
                        // pane 아이디를 캐릭터 뒤에 (사용자 2026-08-05: "칩 위치를 바꿔
                        // pane아이디 이런데에, 거기는 /rename 들어갈 자리니까").
                        //
                        // 헤더 띠가 아니라 **타이틀바**에 붙이는 이유: 학생 헤더 띠는
                        // 사용자가 폐기했고(main.rs:2146) 학생 정체는 그때 타이틀바로
                        // 옮겨졌다. 단일 탭 pane 은 `has_header()` 가 false 라 띠 쪽에만
                        // 붙이면 **사용자 화면엔 안 보인다** — 하네스만 통과하는 그 모양이
                        // 오늘 두 번 물었다. 띠를 되살리면 사용자가 회수한 세로 공간이
                        // pane 마다 다시 나가므로 그건 그의 결정이다.
                        let with_id = match active.as_deref() {
                            Some(id) => {
                                let shown = pane_identities.get(id)
                                    .map(|identity| identity.shown.as_str()).unwrap_or(id);
                                format!("{c} {shown}")
                            }
                            None => c,
                        };
                        match work {
                            Some(w) => format!("{with_id}  ·  {w}"),
                            None => with_id,
                        }
                    } else if let Some(loading) = titlebar_loading.clone() {
                        loading
                    } else {
                        let title = active
                            .as_deref()
                            .and_then(|id| {
                                ws.panes.get(id).map(|p| (id.to_string(), p.title.clone()))
                            })
                            .and_then(|(id, osc)| {
                                osc.filter(|s| !s.is_empty()).or_else(|| {
                                    self.pty
                                        .get(&id)
                                        .and_then(|p| p.active_process_name())
                                        .filter(|s| !s.is_empty())
                                })
                            })
                            .unwrap_or_default();
                        title
                    }
                };
                // The title is a label on the header, not a separate button.
                // Leave the strip's panel_bg visible so dark/light and custom
                // palette changes do not leave a differently coloured pill.
                //
                // 가운데에 세우는 것은 **이름 칩 하나**다. 경로는 파일트리 버튼
                // 오른쪽 제자리에 남는다(사용자) — 둘을 한 덩어리로 묶어 가운데를
                // 잡으면 뒤에 붙는 경로 길이만큼 이름이 왼쪽으로 밀려, 정작
                // 가운데 오는 것은 이름과 경로 사이 빈 자리가 된다. 칩이 경로와
                // 오른쪽 토글 사이에 안 들어갈 만큼 길면 중앙을 포기하고 경로
                // 오른쪽에 붙인다 — 잘리는 것보다 낫다.
                // 포크/백그라운드 세션이면 이름 뒤에 dim 배지(⑂ = 분기 기호).
                const BG_BADGE: &str = "  ⑂ bg";
                let machine_badge = title_machine.as_ref().map(|(name, _)| format!("  ⇄ {name}"));
                let gl = 14.0_f32;
                let pad = 10.0_f32;
                let ph = 26.0_f32;
                let py = (title_h() - ph) / 2.0;
                let isz = theme::ICON_SIZE;
                let (tw, bw, mw) = if title_text.is_empty() {
                    (0.0, 0.0, 0.0)
                } else {
                    (
                        g.measure_chrome_text(&title_text, chrome_font, true),
                        if title_is_bg {
                            g.measure_chrome_text(BG_BADGE, chrome_font, false)
                        } else {
                            0.0
                        },
                        machine_badge
                            .as_deref()
                            .map(|b| g.measure_chrome_text(b, chrome_font, true))
                            .unwrap_or(0.0),
                    )
                };
                let pw = if title_text.is_empty() {
                    0.0
                } else {
                    pad + gl + 7.0 + tw + bw + mw + pad
                };
                let win_w = win_px.0 / scale;
                let right_lim = settings_title.or(git_col_toggle).map_or(win_w - 8.0, |(x, ..)| x - 12.0);
                // 경로는 파일트리 칼럼 오른쪽에 붙은 표시라, 그 칼럼이 좁아지면 함께
                // 줄어야 한다. 안 줄이면 640px 창에서 132px 칼럼 옆의 경로가 250px
                // 자리까지 뻗어, 가운데 서야 할 이름 칩을 오른쪽으로 밀어냈다.
                // 가장 좁을 때 아예 접는 것은 같은 경로가 파일트리 루트와 하단 칩에도
                // 있어서다 — 자리가 없으면 중복부터 버린다.
                let cwd_str = {
                    let text_x0 = px0 + 12.0 + isz + 6.0;
                    // 파일트리가 접혀도 오른쪽 버튼의 자리는 필요하다. 경로가
                    // 창 폭을 무시하면 이름 칩을 숨긴 뒤에도 설정 아이콘을 덮는다.
                    let window_cap = (right_lim - text_x0).max(0.0);
                    let cap = if tree_col_w <= 0.0 {
                        window_cap
                    } else if Density::of(tree_col_w, FILE_TREE_DENSE_FULL, FILE_TREE_DENSE_COMPACT)
                        .is_icon()
                    {
                        0.0
                    } else {
                        (tree_col_x + tree_col_w - 8.0 - text_x0).max(0.0).min(window_cap)
                    };
                    crate::info::fit_text_tail(g, &cwd_str, cap, chrome_font, false)
                };
                let cwd_w = if cwd_str.is_empty() {
                    0.0
                } else {
                    12.0 + isz + 6.0 + g.measure_chrome_text(&cwd_str, chrome_font, false)
                };
                // 칩은 왼쪽 칼럼(파일트리) 위로 내려앉지 않는다 — 좁은 창에서 가운데가
                // 마침 그 경계와 겹치면 파일 목록에 딱 붙어 튀어나온 것처럼 보였다
                // (640px 실측: 경계도 236, 중앙 시작도 236).
                let left_lim = (px0 + cwd_w).max(if tree_col_w > 0.0 {
                    tree_col_x + tree_col_w + 10.0
                } else {
                    0.0
                });
                // 남은 자리보다 칩이 크면 이름을 줄인다. 안 줄이면 clamp 가 왼쪽을
                // 우선해 칩이 오른쪽 버튼들 밑으로 뻗는다.
                let (title_text, tw, pw) = {
                    let avail = (right_lim - left_lim).max(0.0);
                    let fixed = pad + gl + 7.0 + bw + mw + pad;
                    if title_text.is_empty() || pw <= avail {
                        (title_text, tw, pw)
                    } else if avail - fixed <= 8.0 {
                        (String::new(), 0.0, 0.0)
                    } else {
                        let cap = avail - fixed;
                        let mut keep = String::new();
                        for ch in title_text.chars() {
                            let trial = format!("{keep}{ch}…");
                            if g.measure_chrome_text(&trial, chrome_font, true) > cap {
                                break;
                            }
                            keep.push(ch);
                        }
                        if keep.is_empty() {
                            (String::new(), 0.0, 0.0)
                        } else {
                            let t = format!("{keep}…");
                            let w = g.measure_chrome_text(&t, chrome_font, true);
                            (t, w, fixed + w)
                        }
                    }
                };
                let start = ((win_w - pw) / 2.0).clamp(left_lim, (right_lim - pw).max(left_lim));
                // 라이트: 창 제목 하나만 가운데 — 경로 칩·아이콘·알약·배지 없음. 셸이
                // 제목을 안 정했으면(OSC 없음) 경로가 제목이다(Ghostty 셸 통합과 같다).
                if self.lite {
                    let osc = {
                        let ws = self.ws.lock().unwrap();
                        ws.active_pane
                            .as_deref()
                            .and_then(|id| self.pty.get(id))
                            .and_then(|p| p.osc_title())
                            .filter(|t| !t.trim().is_empty())
                    };
                    let plain = osc.unwrap_or_else(|| cwd_str.clone());
                    if !plain.is_empty() {
                        let w = g.measure_chrome_text(&plain, chrome_font, false);
                        let x = ((win_w - w) / 2.0).max(TRAFFIC_LIGHT_WIDTH + 12.0);
                        g.draw_text(
                            x,
                            ty,
                            &plain,
                            gpu::DrawOpts {
                                font_size: chrome_font,
                                color: theme::text_dim(),
                                bold: false,
                                italic: false,
                            },
                        );
                    }
                }
                if !self.lite && !title_text.is_empty() {
                    let icon_name = if onboarding_title {
                        "sparkles"
                    } else {
                        sb_icons
                            .get(sb_active)
                            .copied()
                            .unwrap_or_else(|| tab_icon_glyph(&title_text))
                    };
                    g.queue_icon(
                        icon_name,
                        start + pad,
                        py + (ph - gl) / 2.0,
                        gl,
                        theme::text_dim(),
                    );
                    let tx = start + pad + gl + 7.0;
                    let ink = gpu::DrawOpts { font_size: chrome_font, color: title_color, bold: true, italic: false };
                    if titlebar_loading.as_deref() == Some(title_text.as_str()) {
                        crate::shell_loading::draw_waiting_text(g, tx, ty, &title_text, ink);
                    } else {
                        g.draw_text(tx, ty, &title_text, ink);
                    }
                    if title_is_bg {
                        g.draw_text(
                            tx + tw,
                            ty,
                            BG_BADGE,
                            gpu::DrawOpts {
                                font_size: chrome_font,
                                color: theme::text_mute(),
                                bold: false,
                                italic: false,
                            },
                        );
                    }
                    if let Some(b) = machine_badge.as_deref() {
                        g.draw_text(
                            tx + tw + bw,
                            ty,
                            b,
                            gpu::DrawOpts {
                                font_size: chrome_font,
                                color: theme::enforce_contrast_at(
                                    theme::text_dim(), theme::panel_bg(), 4.5,
                                ),
                                bold: true,
                                italic: false,
                            },
                        );
                    }
                }
                if !self.lite && !cwd_str.is_empty() {
                    let isz = theme::ICON_SIZE;
                    let cx0 = px0 + 12.0;
                    g.queue_icon(
                        "folder",
                        cx0,
                        (title_h() - isz) / 2.0,
                        isz,
                        theme::text_mute(),
                    );
                    g.draw_text(
                        cx0 + isz + 6.0,
                        ty,
                        &cwd_str,
                        gpu::DrawOpts {
                            font_size: chrome_font,
                            color: theme::text_dim(),
                            bold: false,
                            italic: false,
                        },
                    );
                }
            }
            // 셸 선택판 — 제목줄과 상태줄 사이 가운데(`shell_picker::place`). 배치와 누름 자리는 GPU 를
            // 빌리기 전에 같은 계산으로 정해 두어, 그린 상자와 눌리는 상자가 같다.
            let paint_shell_menu = |g: &mut gpu::GpuRenderer| {
                if !menu_open || shell_menu_layout.is_empty() {
                    return;
                }
                let (px, py, pw, ph) = shell_place.panel;
                round_rect(g, px, py, pw, ph, theme::radius_md(), theme::surface_active());
                g.draw_text(shell_menu_x + 12.0, shell_menu_y + 8.0, shell_title,
                    gpu::DrawOpts { font_size: 13.0, color: theme::text_dim(), bold: true, italic: false });
                g.rect(shell_menu_x + 8.0, shell_menu_y + crate::shell_picker::HEADER_H - 1.0,
                    menu_w_for_paint - 16.0, 1.0, theme::border());
                for (_, label, icon, chord, (ix, iy, iw, ih)) in &shell_menu_layout {
                    let hov = sb_cursor.0 >= *ix
                        && sb_cursor.0 <= *ix + *iw
                        && sb_cursor.1 >= *iy
                        && sb_cursor.1 <= *iy + *ih;
                    if hov || chord.is_some() {
                        hover_rect(g, *ix, *iy, *iw, *ih, theme::radius_md());
                    }
                    // 셸 아이콘은 브랜드색을 그대로 쓰는 filled SVG 다 — 모노크롬
                    // 틴트로 그리면 다섯 줄이 도로 같은 실루엣이 된다.
                    if icon.starts_with("sh/") {
                        g.queue_icon_colored(
                            icon,
                            *ix + 12.0,
                            *iy + (*ih - theme::ICON_SIZE) / 2.0,
                            theme::ICON_SIZE,
                            1.0,
                        );
                    } else {
                        g.queue_icon(
                            icon,
                            *ix + 12.0,
                            *iy + (*ih - theme::ICON_SIZE) / 2.0,
                            theme::ICON_SIZE,
                            theme::text_dim(),
                        );
                    }
                    let label_room = (*iw - 50.0 - chord.map_or(0.0, |c| g.measure_chrome_text(c, 11.5, false) + 8.0)).max(0.0);
                    let label = crate::info::fit_text(g, label, label_room, 14.0, false);
                    g.draw_text(
                        *ix + 38.0,
                        *iy + (*ih - 14.0) / 2.0,
                        &label,
                        gpu::DrawOpts {
                            font_size: 14.0,
                            color: theme::text(),
                            bold: false,
                            italic: false,
                        },
                    );
                    if let Some(chord) = chord {
                        let cw = g.measure_chrome_text(chord, 11.5, false);
                        g.draw_text(
                            *ix + *iw - 12.0 - cw,
                            *iy + (*ih - 11.5) / 2.0,
                            chord,
                            gpu::DrawOpts {
                                font_size: 11.5,
                                color: theme::text_mute(),
                                bold: false,
                                italic: false,
                            },
                        );
                    }
                }
            };
            // Horizontal window tabs in the title strip (Windows Terminal-
            // style). Same rects + per-window state as the side strip — only
            // the paint differs: compact one-line pills, active cue = box +
            // top accent stroke, status dots on the leading glyph.
            // 위에 선 지금 방 탭을 그 밑 칸과 한 판으로 잇는다 — 칸 안 탭(`draw_tab_join`)과 같은 결이다. 탭이 칸 사이 틈에
            // 걸치거나 띠가 떠 있으면 이을 칸이 없어 알약으로 둔다.
            let room_join: Option<RoomJoin> = sb_tabs.iter().find(|(i, _)| *i == sb_active)
                .filter(|_| self.tabs_on_top && crate::band::now() == crate::band::Band::Shown)
                .and_then(|(_, tab)| {
                    let (x0, x1) = (tab.0 - 4.0, tab.0 + tab.2 + 4.0);
                    let top = footer_slots.iter().map(|slot| slot.2).fold(f32::MAX, f32::min);
                    let (id, _, y, ..) = footer_slots.iter()
                        .find(|(_, x, y, w, _)| *y <= top && x + card_radius <= x0 && x1 <= x + w - card_radius)?;
                    let headed = headers.iter().any(|h| h.id == *id);
                    let color = if headed { header_colors.get(id).copied().unwrap_or_else(theme::header_bg) } else { theme::pane_bg() };
                    Some(RoomJoin { pane: id.clone(), x0, x1, top: tab.1 - 4.0, neck: *y, color })
                });
            if self.tabs_on_top {
                over(g, true);
                if let Some(join) = &room_join {
                    join.fill(g);
                }
                for (i, (tx, ty, tw, th)) in &sb_tabs {
                    let is_active = *i == sb_active;
                    let is_hover = sb_hover == Some(*i);
                    // 이미 활성인 탭도 누를 수 있는 자리다 — 배경이 안 바뀌어도
                    // 커서는 손가락이어야 한다.
                    g.hover_pointer |= is_hover;
                    if is_active && room_join.is_some() {
                        // 칸과 이은 판을 먼저 깔았다.
                    } else if is_active {
                        round_rect(
                            g,
                            *tx,
                            *ty,
                            *tw,
                            *th,
                            theme::radius_sm(),
                            theme::surface_active(),
                        );
                        g.rect(
                            *tx + 5.0,
                            *ty,
                            *tw - 10.0,
                            ACTIVE_ACCENT_STROKE,
                            theme::accent(),
                        );
                    } else if is_hover {
                        hover_rect(g, *tx, *ty, *tw, *th, theme::radius_sm());
                    } else {
                        // Faint resting fill so background tabs still read as
                        // tabs (Windows Terminal-style), not floating labels.
                        let resting = theme::lerp(theme::surface_hover(), theme::bg(), 0.55);
                        round_rect(g, *tx, *ty, *tw, *th, theme::radius_sm(), resting);
                    }
                    let (name, _cwd) = sb_labels
                        .get(*i)
                        .cloned()
                        .unwrap_or_else(|| (format!("win {}", i + 1), String::new()));
                    let icon_x = *tx + 8.0;
                    let cy = *ty + *th / 2.0;
                    let mut icons_right = icon_x;
                    // 이름 몇 글자(56)는 남기고 들어가는 만큼만 세운다.
                    let room = *tw - 8.0 - 24.0 - 56.0;
                    for (mark, focused) in sb_marks.get(*i).into_iter().flatten() {
                        let size = tab_mark_size(Some(mark), ROOM_TAB_ICON);
                        if icons_right > icon_x && icons_right + size - icon_x > room {
                            break;
                        }
                        let color = if self.pane_options.tab_icon_color.shows(*focused, is_active) {
                            tab_glyph_color(mark.icon)
                        } else if is_active {
                            theme::text_dim()
                        } else {
                            theme::text_mute()
                        };
                        draw_tab_mark(g, Some(mark), mark.icon, icons_right, cy, ROOM_TAB_ICON, mark.busy, color);
                        icons_right += size + 3.0;
                    }
                    let has_icon = icons_right > icon_x;
                    // 점은 첫 아이콘의 오른쪽 위 모서리에 얹고, 아이콘이 없으면 그 자리에 혼자 선다.
                    let (dot_x, dot_y) = if has_icon { (icon_x + ROOM_TAB_ICON - 3.0, cy - ROOM_TAB_ICON / 2.0 - 3.0) } else { (icon_x, cy - 3.0) };
                    let mut dot = true;
                    // 세로 사이드바와 같은 규칙 — 자리 고정, 색이 말하고, 깜빡인다.
                    // 여기도 모서리 두 곳을 오가던 점 쌍을 하나로 합쳤다.
                    if sb_wait.get(*i).copied().unwrap_or(false) {
                        if sb_wait_loud.get(*i).copied().unwrap_or(false) {
                            blink_dot(g, dot_x, dot_y, 6.0, theme::attention(), 1.0);
                        } else {
                            circle_rect(g, dot_x, dot_y, 6.0, theme::attention());
                        }
                    } else if sb_alert.get(*i).copied().unwrap_or(false) {
                        blink_dot(g, dot_x, dot_y, 6.0, theme::accent(), 2.0);
                    } else {
                        dot = false;
                    }
                    let show_close = sb_tabs.len() > 1 && (is_active || is_hover);
                    let text_x = if has_icon { icons_right + 3.0 } else if dot { icon_x + 11.0 } else { icon_x };
                    let avail = (*tx + *tw - text_x - if show_close { 24.0 } else { 8.0 }).max(0.0);
                    let budget = (avail / 7.8).floor().max(2.0) as usize;
                    if let Some(field) = room_rename_view.as_ref().filter(|_| room_rename_index == Some(*i)) {
                        field.paint(g, (text_x - 4.0, *ty + (*th - 23.0) / 2.0, avail + 4.0, 23.0), 12.5, is_active, None);
                    } else {
                        g.draw_text(
                            text_x,
                            *ty + (*th - 12.5) / 2.0,
                            &clip_display_width(&name, budget),
                            gpu::DrawOpts {
                                font_size: 12.5,
                                color: if is_active {
                                    theme::text()
                                } else {
                                    theme::text_dim()
                                },
                                bold: is_active,
                                italic: false,
                            },
                        );
                    }
                    if show_close {
                        if let Some((_, (cx, cy, cw, ch))) =
                            sb_closes.iter().find(|(ci, _)| ci == i)
                        {
                            g.icon_tip((*cx, *cy, *cw, *ch), Tip::name("방 닫기"));
                            let x_hover = sb_cursor.0 >= *cx
                                && sb_cursor.0 <= *cx + *cw
                                && sb_cursor.1 >= *cy
                                && sb_cursor.1 <= *cy + *ch;
                            if x_hover {
                                hover_rect(g, *cx, *cy, *cw, *ch, theme::radius_sm());
                            }
                            let xcol = if x_hover {
                                theme::text()
                            } else {
                                theme::text_mute()
                            };
                            g.queue_icon(
                                "x",
                                *cx + (*cw - 12.0) / 2.0,
                                *cy + (*ch - 12.0) / 2.0,
                                12.0,
                                xcol,
                            );
                        }
                    }
                }
                // "+" new-tab button after the last tab.
                g.icon_tip(sb_plus, Tip::name("새 방").with_shortcut(new_room_key.then_some(Shortcut::NewRoom)));
                let (px, py, pw, ph) = sb_plus;
                let plus_hover = sb_cursor.0 >= px
                    && sb_cursor.0 <= px + pw
                    && sb_cursor.1 >= py
                    && sb_cursor.1 <= py + ph;
                if plus_hover {
                    hover_rect(g, px, py, pw, ph, theme::radius_sm());
                }
                g.queue_icon(
                    "plus",
                    px + (pw - theme::ICON_SIZE) / 2.0,
                    py + (ph - theme::ICON_SIZE) / 2.0,
                    theme::ICON_SIZE,
                    theme::text_mute(),
                );
                // Overflow chevrons in the strip's reserved 14px end slots —
                // more tabs exist past this edge, wheel over the strip scrolls.
                if let Some((_, (fx, fy, _, fh))) = sb_tabs.first() {
                    let cis = 12.0_f32;
                    let cy = fy + (fh - cis) / 2.0;
                    if sb_over_before {
                        g.queue_icon("chevron-left", fx - 14.0, cy, cis, theme::text_mute());
                    }
                    if sb_over_after {
                        g.queue_icon("chevron-right", px + pw + 3.0, cy, cis, theme::text_mute());
                    }
                }
                // 재배치 드래그 중이면 떨어질 자리에 세로 막대. 마지막 탭 뒤로
                // 미는 경우만 끝 모서리에 붙는다(target == 마지막 + 1).
                if let Some(t) = win_drag_target {
                    let bar_x = sb_tabs
                        .iter()
                        .find(|(i, _)| *i == t)
                        .map(|(_, r)| r.0 - 2.0)
                        .or_else(|| {
                            sb_tabs
                                .last()
                                .filter(|(i, _)| t == i + 1)
                                .map(|(_, r)| r.0 + r.2 + 2.0)
                        });
                    if let (Some(bx), Some((_, fr))) = (bar_x, sb_tabs.first()) {
                        g.rect(bx - 1.5, fr.1, 3.0, fr.3, theme::accent());
                    }
                }
                over(g, false);
            }
            // 배치도 칸의 hover 팝업(별도창 띠·탭 명단). 사이드바 안에서 정하고 칼럼들
            // 뒤에 그린다 — 안에서 그리면 파일트리가 위에 얹혀 가린다.
            let mut sb_tips: (Option<(f32, f32, String)>, Option<(f32, f32, Vec<TabPeek>)>) =
                (None, None);
            // Window-tab sidebar, Warp-style. Painted first so per-pane
            // headers / rings layer on top at the seam.
            if tab_strip_w > 0.0 {
                if sb_sliding { g.push_clip(sb_paint_x, 0.0, sb_paint_w, sb_win_h); }
                // 이 기기 묶음을 접고 펴는 동안 방들은 묶음 경계에 갇혀 흐려진다.
                let sb_local_fold = crate::sidebar_navigation::local_fold(&self.info.navigation, tab_strip_w);
                if let Some(((x, y, w, h), _)) = sb_local_fold { g.push_clip(x, y, w, h); }
                let fold_mark = g.chrome_mark();
                let strip = sidebar::Strip { x: tab_strip_x, w: tab_strip_w, view: sb_view, cursor: sb_cursor };
                sidebar::paint_rooms(
                    g,
                    &strip,
                    &sidebar::Rooms {
                        rename: room_rename_index.zip(room_rename_view.as_ref()),
                        tabs: &sb_tabs,
                        labels: &sb_labels,
                        active: sb_active,
                        hover: sb_hover,
                        numbers: &sb_room_numbers,
                        wait: &sb_wait,
                        wait_loud: &sb_wait_loud,
                        alert: &sb_alert,
                        row_wait: &sb_row_wait_win,
                        row_alert: &sb_row_alert_win,
                        expand: &sb_expand,
                        expand_t: &sb_expand_t,
                        dots: &sb_dots,
                        summary: &sb_summary,
                        closes: &sb_closes,
                    },
                );
                let (sb_rows, sb_row_info) = {
                    let (mut rows, mut infos) = (sb_rows.clone(), sb_row_info);
                    for (wi, id, rect, mut info, alpha) in sb_row_leaving {
                        info.fade *= alpha;
                        rows.push((wi, id, rect));
                        infos.push(info);
                    }
                    (rows, infos)
                };
                let panes = sidebar::Panes {
                    rows: &sb_rows,
                    row_info: &sb_row_info,
                    mini: &sb_mini,
                    mini_info: &sb_mini_info,
                    undock: &sb_undock,
                    undock_info: &sb_undock_info,
                    active_pane: sb_active_pane.as_deref(),
                    row_drop: sb_row_drop.as_ref(),
                };
                let (undock_tip, deck_tip) = sidebar::paint_layouts(g, &strip, &panes);
                // 팝업은 여기서 안 그리고 아래 툴팁 층에서 한 번 그린다(2026-09-09 지적
                // 「마우스오버 명단이 파일트리창에 가려져」).
                sb_tips = (undock_tip.or(sb_tips.0.take()), deck_tip);
                sidebar::paint_rows(g, &strip, &panes);
                if let Some((_, open)) = sb_local_fold {
                    g.fade_since(fold_mark, open);
                    g.pop_clip();
                }
                sidebar::paint_edges(
                    g,
                    &strip,
                    &sidebar::Edges {
                        tabs: &sb_tabs,
                        plus: sb_plus,
                        over_before: sb_over_before,
                        over_after: sb_over_after,
                        scroll: sb_scroll,
                        drag_target: win_drag_target,
                        menu_open,
                        tray: sidebar_tray.as_ref(),
                        disk: disk_card.as_ref(),
                    },
                );
                // pane 행 우클릭 메뉴 — 이 칼럼에서 **마지막**에 그린다(다른 것 위에
                // 떠야 한다). 골격은 파일트리·Info 메뉴와 같은 것을 쓴다.
                if let Some((mx0, my0, _, pane)) = self.sidebar_menu.clone() {
                    let menu = sidebar::RowMenu {
                        anchor: (mx0, my0),
                        pane: &pane,
                        room_is_list: sb_menu_list,
                        pulse_label: crate::sidebar_pulse::menu_label(self.pulse.hidden),
                        hidden: self
                            .closed_panes
                            .iter()
                            .any(|c| c.stashed && c.alive && c.pane_id == pane),
                        undocked: self.aux.terminals.iter().any(|t| t.pane_id == pane),
                        weather_on: self.weather.settings.enabled,
                        weather_now: self.weather.pane_override(&pane),
                    };
                    crate::layer::with(g, crate::layer::Layer::Popup, |g| {
                        sidebar::paint_row_menu(g, &strip, sb_win_h - status_h, &menu, &mut self.sidebar_menu_rects)
                    });
                }
                if sb_sliding { g.pop_clip(); }
            }
            // 다른 기기 방 카드의 우클릭 메뉴 — 본기기 방 메뉴와 같은 자리(칼럼의 맨 끝).
            crate::layer::with(g, crate::layer::Layer::Popup, |g| {
                crate::sidebar_navigation::draw_menu(g, &mut self.info, sb_cursor, (tab_strip_x, tab_strip_w), sb_win_h - status_h,
                    crate::sidebar_pulse::menu_label(self.pulse.hidden))
            });
            // ── File-tree column ── independent of the tab strip, parked just
            // right of it (VSCode explorer). Root = active pane's cwd; folders
            // first — click a folder to expand, a file to preview. Rows laid
            // out + hit rects cached here (window-tab pattern); the read_dir
            // build lives in refresh_file_tree, never per-frame.
            if tree_col_w > 0.0 {
                // Inlined (not the `active_preview_path` helper) so it borrows
                // only `self.ws`, disjoint from the `g` mutable borrow alive here.
                let active_file: Option<std::path::PathBuf> = self.ws.lock().ok().and_then(|ws| {
                    ws.active_pane
                        .as_ref()
                        .and_then(|id| ws.panes.get(id).and_then(|p| p.preview_path.clone()))
                });
                let ft_cwd = self
                    .ws
                    .lock()
                    .ok()
                    .and_then(|w| w.active_pane.clone())
                    .and_then(|id| self.pane_cwd_cache.get(&id).cloned());
                file_tree_column::paint(
                    g,
                    &mut self.file_tree,
                    &file_tree_column::Frame {
                        x: tree_col_x,
                        w: tree_col_w,
                        top: tree_col_top,
                        seam_left: sidebar_on_right,
                        bg: if g.window_material() { [0; 4] } else { tree_col_bg },
                        viewport: (win_px.0 / scale, sb_win_h),
                        status_h,
                        cursor: self.cursor_px,
                        caret_on: commit_caret_on,
                        preedit: self.in_preedit.then_some(self.preedit.as_str()),
                        quick: &quick_files_list,
                        active_file: active_file.as_deref(),
                        cwd: ft_cwd.as_deref(),
                        up: ft_up.as_deref(),
                        git_badges: &self.window_git,
                    },
                );
            }
            // 배치도 hover 팝업 — 툴팁 층이라 뒤에 그리는 칸 머리·칼럼 위에 뜬다(`layer.rs`).
            if let Some((tx, ty, peeks)) = sb_tips.1 {
                g.begin_layer(crate::layer::Layer::Tooltip as u8);
                let fs = 11.0;
                let (pad, line, dot) = (7.0, fs + 5.0, 5.0);
                let name_w = peeks
                    .iter()
                    .map(|t| g.measure_chrome_text(t.who.as_deref().unwrap_or("-"), fs, true))
                    .fold(0.0_f32, f32::max);
                let label_w = peeks
                    .iter()
                    .map(|t| g.measure_chrome_text(&t.label, fs, false))
                    .fold(0.0_f32, f32::max);
                let bw = pad * 2.0 + dot + 5.0 + name_w + 8.0 + label_w;
                let bh = pad * 2.0 + line * peeks.len() as f32;
                // 사이드바가 왼쪽이면 칸 오른쪽이 기본 자리지만, 창이 좁으면 팝업이
                // 화면 밖으로 나간다. 그땐 칸 왼쪽으로 접고, 아래로 넘치면 끌어올린다.
                // 오른쪽 사이드바에서는 사이드바 왼편에 편다.
                let (vw, vh) = (win_px.0 / scale, win_px.1 / scale);
                let bx = if sidebar_on_right {
                    (tab_strip_x - bw - 4.0).max(4.0)
                } else if tx + bw + 4.0 > vw {
                    (tx - bw - 12.0).max(4.0)
                } else {
                    tx
                };
                let by = ty.min((vh - bh - 4.0).max(4.0));
                round_rect(g, bx, by, bw, bh, theme::radius_md(), theme::panel_bg());
                for (i, t) in peeks.iter().enumerate() {
                    let ly = by + pad + line * i as f32;
                    let who = t.who.as_deref();
                    // 점은 배치도 칸의 그 장과 **같은 색**이다. 둘을 잇는 것이 이
                    // 명단의 값이고, 색이 어긋나면 두 그림이 딴 말을 한다.
                    if let Some(c) = who.and_then(theme::character_accent) {
                        circle_rect(g, bx + pad, ly + fs / 2.0 - dot / 2.0, dot, c);
                    }
                    let (name_col, bold) = if t.active {
                        (theme::text(), true)
                    } else {
                        (theme::text_dim(), false)
                    };
                    g.draw_text(
                        bx + pad + dot + 5.0,
                        ly,
                        who.unwrap_or("-"),
                        gpu::DrawOpts {
                            font_size: fs,
                            color: name_col,
                            bold,
                            italic: false,
                        },
                    );
                    g.draw_text(
                        bx + pad + dot + 5.0 + name_w + 8.0,
                        ly,
                        &t.label,
                        gpu::DrawOpts {
                            font_size: fs,
                            color: theme::text_mute(),
                            bold: false,
                            italic: false,
                        },
                    );
                }
                g.end_layer();
            }
            crate::layer::with(g, crate::layer::Layer::Popup, paint_shell_menu);
            // 계정 칩 rect 는 Info 블록에서만 채워진다 — 여기서 매 프레임 비우지
            // 않으면 칼럼을 닫아도 옛 좌표가 남아, 그 자리에 무엇이 놓이든 클릭이
            // 계정 드롭다운에 먼저 먹힌다(2026-08-11 지적).
            self.account_chip_rect = None;
            // Per-pane header bar. The band is the unified BG (same as the
            // body) so there's no depth seam; a bottom hairline separates it
            // from the cell grid. The active tab is marked by a raised pill +
            // a top accent strip — not a darker "cage" — and only the active
            // tab carries a × (so clicking any inactive tab just switches).
            // (source_pane, source_idx) — the tab being lifted. 놓일 자리가 있으면 제자리를 접고(손에 들렸다),
            // 없으면 흐리게 남는다(놓으면 돌아올 자리).
            let tab_drag_src: Option<(String, usize)> = self
                .tab_drag
                .as_ref()
                .filter(|d| d.active)
                .map(|d| (d.pane.clone(), d.from));
            let hover_info: Option<(String, usize)> = self.pane_tab_hover.clone();
            // Draw tab accents over the header content.
            let mut deferred_accents: Vec<(f32, f32, f32, [u8; 4])> = Vec::new();
            let info_open = git_col_w > 0.0;
            for (hi, h) in headers.iter().enumerate() {
                // Completion flash: a finished pane's header pulses SUCCESS for
                // ~1.8s (notify_flash) and fades back to BG, so a Stop-hook
                // notification has an in-window visual even when the desktop
                // alert is suppressed (focused pane).
                // 제목 띠에 앉은 머리는 신호등·접기 단추 자리를 비켜 탭을 세운다.
                let inset = if h.y < title_h() { (band_reserve - h.x).clamp(0.0, (h.w - 120.0).max(0.0)) } else { 0.0 };
                let (hx0, hw0) = (h.x + inset, h.w - inset);
                let plain_bg = header_colors.get(&h.id).copied().unwrap_or_else(theme::header_bg);
                let hdr_bg = match header_flash[hi] {
                    Some(k) => theme::lerp(plain_bg, theme::success(), 0.7 * k),
                    None => plain_bg,
                };
                let radius = (card_radius - theme::PANE_CARD_BORDER).max(0.0)
                    .min(h.w / 2.0).min(PANE_HEADER_HEIGHT / 2.0);
                g.round_rect_fill(h.x, h.y, h.w, PANE_HEADER_HEIGHT, radius, hdr_bg);
                g.rect(h.x, h.y + radius, h.w, PANE_HEADER_HEIGHT - radius, hdr_bg);
                // 계정이 바뀌었는데 이 pane 은 옛 계정으로 돈다 — 헤더에 「⟳ 재시작」
                // 칩을 띄운다. 계정은 프로세스 env 라 뜰 때 박히고 도는 프로세스는 못
                // 바꾸므로, 되띄우는 것 말고는 새 계정으로 옮길 길이 없다.
                //
                // 오른쪽 버튼 무리보다 **먼저** 그린다 — 그쪽은 x 를 오른쪽 끝에서
                // 거꾸로 잡아 나가서, 나중에 그리면 칩 위에 겹친다.
                // 탭 띠 헤더(터미널 pane 에 탭이 둘 이상)는 오른쪽에 단추 넷 대신 ⋮ 하나만 —
                // 같은 항목이 ⋮ 메뉴에 다 있고, 탭 이름이 자리를 쓴다. 기기 칩도 여기선
                // 안 그린다(2026-09-14 지시 「탭 안에 있을 때 기기 표시 없애고 단추는 ⋮ 로」).
                let tab_strip = h.tabs.len() > 1
                    && !h.is_image && !h.is_web && !h.is_editor && !h.is_markdown;
                let icon_size = theme::ICON_SIZE;
                let mut action_set: Vec<(&str, Option<ImageBtn>, Option<ActionKind>)> = if h.is_image {
                    vec![
                        ("minus", Some(ImageBtn::ZoomOut), None),
                        ("plus", Some(ImageBtn::ZoomIn), None),
                        ("rotate-cw", Some(ImageBtn::Rotate), None),
                        ("maximize", Some(ImageBtn::Reset), None),
                    ]
                } else if h.is_web {
                    // 브라우저 컨트롤 — 뒤로/앞으로/새로고침/기본 브라우저로 열기.
                    // split·상태바 버튼은 웹 pane 에 안 맞아 통째로 갈아 끼운다.
                    // 로딩 중엔 리로드가 ×(정지)가 된다 — web_nav("reload") 가
                    // loading 을 보고 window.stop() 으로 간다(브라우저 관례).
                    let reload_icon = if h.web_loading { "x" } else { "rotate-cw" };
                    vec![
                        ("chevron-left", None, Some(ActionKind::WebBack)),
                        ("chevron-right", None, Some(ActionKind::WebForward)),
                        (reload_icon, None, Some(ActionKind::WebReload)),
                        ("external-link", None, Some(ActionKind::WebOpenExternal)),
                    ]
                } else if h.is_editor {
                    // Document panes use the controls drawn below.
                    vec![]
                } else if tab_strip {
                    vec![("ellipsis-vertical", None, Some(ActionKind::HandleMenu))]
                } else if self.lite {
                    // lite 는 헤더에 버튼을 두지 않는다 — 분할은 단축키·⋮·CLI 로.
                    vec![]
                } else {
                    let mut set = vec![("external-link", None, Some(ActionKind::Undock))];
                    set.extend([
                        ("rows-2", None, Some(ActionKind::SplitV)),
                        ("columns-2", None, Some(ActionKind::SplitH)),
                    ]);
                    set
                };
                // 띠에 앉는 배치는 띠 오른쪽 끝의 정보 칼럼 단추를 초점 칸 머리 단추 무리 끝으로 옮겼다.
                let info_button = crate::band_layout() && h.is_active && !self.lite;
                if info_button {
                    action_set.push((if sidebar_on_right { "panel-left" } else { "panel-right" }, None, Some(ActionKind::InfoColumn)));
                }
                // 칩 자리는 실제로 그릴 단추 무리의 폭에서 잰다. 단추 수를 넷으로 어림하던 때는
                // 셋뿐인 터미널 칸에서 기기 칩이 「새 창」 단추에 걸쳤다(2026-12-16).
                let n_btn = action_set.len() as f32;
                let abw = icon_size + 2.0;
                let agap = 2.0;
                // 터미널 묶음은 별도창(external-link)까지 넷.
                // Markdown panes show explicit view/edit, save and separate-window
                // controls instead of the terminal icon cluster.
                let seg_font = 11.0_f32;
                let seg_pad = 9.0_f32;
                let (md_rendered_w, md_raw_w) = if h.is_markdown {
                    (
                        g.measure_chrome_text("보기", seg_font, false),
                        g.measure_chrome_text("편집", seg_font, false),
                    )
                } else {
                    (0.0, 0.0)
                };
                let seg_w = if h.is_markdown {
                    md_rendered_w + md_raw_w + seg_pad * 4.0
                } else {
                    0.0
                };
                let md_compact = h.w < 520.0;
                let md_save_w = if h.is_editor {
                    g.measure_chrome_text("저장", seg_font, false) + seg_pad * 2.0
                } else {
                    0.0
                };
                let md_popout_w = if h.is_editor {
                    if md_compact {
                        icon_size + 6.0
                    } else {
                        g.measure_chrome_text("새 창", seg_font, false) + icon_size + seg_pad * 2.0
                    }
                } else {
                    0.0
                };
                let md_state_w = if h.is_editor && !md_compact {
                    g.measure_chrome_text(
                        if h.md_modified { "저장 안 됨" } else { "저장됨" },
                        seg_font,
                        false,
                    ) + 8.0
                } else {
                    0.0
                };
                let md_gap_count = if !h.is_editor {
                    0.0
                } else if h.is_markdown {
                    if md_compact { 2.0 } else { 3.0 }
                } else if md_compact {
                    1.0
                } else {
                    2.0
                };
                let md_tools_w = seg_w
                    + md_save_w
                    + md_popout_w
                    + md_state_w
                    + md_gap_count * 4.0;
                // 문서 칸은 저장·보기 묶음 오른쪽에 정보 칼럼 단추 하나가 더 선다.
                let info_w = if info_button && h.is_editor { abw + agap } else { 0.0 };
                let btn_cluster = if h.is_editor {
                    md_tools_w + 12.0 + info_w
                } else {
                    abw * n_btn + agap * (n_btn - 1.0).max(0.0) + 12.0
                };
                let mut chip_right = h.x + h.w - btn_cluster;
                // 칩이 실제로 먹은 폭 — 아래 탭 스트립이 오른쪽에 비워 둘 자리에
                // 얹는다. 탭은 칩보다 **나중에** 그려져서, 예약이 없으면 긴 탭
                // 이름이 칩 위를 덮는다(4분할 실측: 기계 배지 위에 탭 글자가 겹쳐
                // 둘 다 안 읽혔다).
                let chip_zone_right = chip_right;
                if let Some((from, to)) = self.pane_account_stale.get(&h.active_tab_pid) {
                    let label = format!("⟳ {from} → {to} 재시작");
                    let pad = 6.0;
                    let cw = g.measure_chrome_text(&label, chrome_font, true) + pad * 2.0;
                    let ch = PANE_HEADER_HEIGHT - 6.0;
                    // 오른쪽 버튼 무리를 피해 그 왼쪽에 붙인다. 자리가 모자라면
                    // 아예 안 그린다 — 겹쳐 그리면 둘 다 못 읽는다.
                    let cx = chip_right - cw;
                    if cx > hx0 + 8.0 {
                        let cy = h.y + 3.0;
                        g.round_rect_fill(cx, cy, cw, ch, 4.0, theme::attention());
                        g.draw_text(
                            cx + pad,
                            h.y + (PANE_HEADER_HEIGHT - chrome_font) / 2.0,
                            &label,
                            gpu::DrawOpts {
                                font_size: chrome_font,
                                color: theme::bg(),
                                bold: true,
                                italic: false,
                            },
                        );
                        restart_chip_hits.push((h.active_tab_pid.clone(), (cx, cy, cw, ch)));
                        chip_right = cx - 6.0;
                    }
                }
                // 압축 중은 끝이 있는 일이라 칸 머리 칩이 몫을 글로 말한다(2026-12-21 「프로세스바는 다 빼고 스프라이트로만」
                // — 걷기·로고가 일하는 중을 말하고, 압축의 몫만 글로 남긴다).
                if h.compacting {
                    let label = match h.compact_pct {
                        Some(p) => format!("압축 {p}%"),
                        None => "압축 중".to_string(),
                    };
                    let font = chrome_font - 1.0;
                    let pad = 6.0;
                    let cw = g.measure_chrome_text(&label, font, true) + pad * 2.0;
                    let ch = PANE_HEADER_HEIGHT - 8.0;
                    let cx = chip_right - cw;
                    if cx > hx0 + 8.0 {
                        let cy = h.y + 4.0;
                        g.round_rect_fill(cx, cy, cw, ch, 4.0, theme::with_alpha(theme::accent(), 0x33));
                        g.draw_text(
                            cx + pad,
                            h.y + (PANE_HEADER_HEIGHT - font) / 2.0,
                            &label,
                            gpu::DrawOpts { font_size: font, color: theme::accent(), bold: true, italic: false },
                        );
                        chip_right = cx - 6.0;
                    }
                }
                // 기기 칩은 다른 기기 칸에만 — 이 기기 칸은 사이드바가 이미 기기별로 묶어 보여 주므로 모든 칸에 같은
                // 이름이 붙을 뿐이다(2026-12-21 「탭안에 기기 보여주는것도 의미가 있나」).
                if let Some(identity) = pane_identities.get(&h.id).filter(|i| !tab_strip && i.machine.remote) {
                    let machine = &identity.machine;
                    let font = chrome_font - 1.0;
                    let icon = 12.0;
                    let pad = 6.0;
                    let room = (chip_right - hx0 - 140.0 - pad * 2.0 - icon - 5.0)
                        .max(0.0).min(156.0);
                    let label = crate::info::fit_text(g, &machine.name, room, font, false);
                    if !label.is_empty() {
                        let cw = g.measure_chrome_text(&label, font, false) + pad * 2.0 + icon + 5.0;
                        let ch = PANE_HEADER_HEIGHT - 8.0;
                        let cx = chip_right - cw;
                        let cy = h.y + 4.0;
                        let fg = machine.foreground(hdr_bg);
                        g.round_rect_stroke(cx, cy, cw, ch, 4.0, 1.0, fg);
                        g.queue_icon(machine.icon(), cx + pad, cy + (ch - icon) / 2.0, icon, fg);
                        g.draw_text(
                            cx + pad + icon + 5.0,
                            h.y + (PANE_HEADER_HEIGHT - font) / 2.0,
                            &label,
                            gpu::DrawOpts { font_size: font, color: fg, bold: false, italic: false },
                        );
                        chip_right = cx - 6.0;
                    }
                }
                // Codex의 모델명은 상태줄이 맡고, 여기서는 노력도와 협업 모드만
                // 작게 붙인다. 값이 없는 구버전 rollout에는 빈 장식을 만들지 않는다.
                if let Some(status) = h.codex_status.as_deref() {
                    let max_w = (chip_right - hx0 - 16.0).min(160.0).max(0.0);
                    let label = crate::info::fit_text(g, status, max_w, chrome_font - 1.0, false);
                    if !label.is_empty() {
                        let pad = 6.0;
                        let cw =
                            g.measure_chrome_text(&label, chrome_font - 1.0, false) + pad * 2.0;
                        let ch = PANE_HEADER_HEIGHT - 8.0;
                        let cx = chip_right - cw;
                        if cx > hx0 + 8.0 {
                            let cy = h.y + 4.0;
                            g.round_rect_fill(
                                cx,
                                cy,
                                cw,
                                ch,
                                4.0,
                                theme::with_alpha(theme::surface_active(), 0xB0),
                            );
                            g.draw_text(
                                cx + pad,
                                h.y + (PANE_HEADER_HEIGHT - (chrome_font - 1.0)) / 2.0,
                                &label,
                                gpu::DrawOpts {
                                    font_size: chrome_font - 1.0,
                                    color: theme::text_dim(),
                                    bold: false,
                                    italic: false,
                                },
                            );
                        }
                    }
                }
                // No bottom hairline: the band == body, and the active tab
                // flows straight into the cell grid (browser-tab feel).
                // Compact glyphs — a touch bigger than the label so icons
                // read, but no longer the bulky +10 of the old design.
                let act_fg: [u8; 4] = if h.is_active {
                    theme::text_dim()
                } else {
                    theme::with_alpha(theme::text_dim(), 0x6B)
                };
                // Right action button cluster. Terminal panes get
                // split-v / split-h (new-terminal and web were dropped —
                // the +button already opens a new shell, and the web
                // overlay added complexity for little payoff). Image panes
                // keep the 4-button zoom/rotate set.
                // 위에서 그린 칩(재시작·기계·codex)만큼을 함께 비운다.
                let btn_cluster = btn_cluster + (chip_zone_right - chip_right).max(0.0);
                // ── 웹 pane 주소 pill 자리 예약 ── 탭 pill 과 우측 버튼 사이.
                // btn_cluster 에 얹어 아래 tabs_area 계산이 그대로 따라온다.
                // 탭에 최소 140px 을 남기고 남는 만큼(상한 420px)만 가진다 —
                // 좁은 pane(주소폭 70px 미만)에선 아예 접는다(탭·버튼이 먼저다).
                let plus_w_early = icon_size;
                let addr_w = if h.is_web {
                    (hw0 - 8.0 - btn_cluster - plus_w_early - 16.0 - 140.0).clamp(0.0, 420.0)
                } else {
                    0.0
                };
                let addr_vis = addr_w >= 70.0;
                let btn_cluster = btn_cluster + if addr_vis { addr_w + 6.0 } else { 0.0 };
                // ── In-pane tab bar ── 그리는 몫은 `draw_pane_tabs` 한 곳에.
                let strip = draw_pane_tabs(
                    g,
                    &TabStrip {
                        tabs: &h.tabs,
                        marks: &h.tab_marks,
                        busy: h.busy,
                        label: &h.label,
                        x: hx0,
                        y: h.y,
                        w: hw0,
                        active_tab: h.active_tab,
                        tab_first: h.tab_first,
                        tab_last_active: h.tab_last_active,
                        is_active: focus_preview.as_ref().map_or(h.is_active, |f| *f == h.id),
                        body: header_colors.get(&h.id).copied().unwrap_or_else(theme::pane_bg),
                        color: h.color,
                        right_reserve: btn_cluster,
                        fill: self.pane_options.tabs_fill,
                        icons: self.pane_options.tab_icons > 0,
                        icon_color: self.pane_options.tab_icon_color,
                        chrome_font,
                        icon_size,
                        act_fg,
                        cursor_px: self.cursor_px,
                        hover_tab: hover_info
                            .as_ref()
                            .filter(|(p, _)| *p == h.id)
                            .map(|(_, i)| *i),
                        drag_src: tab_drag_src
                            .as_ref()
                            .filter(|(p, _)| *p == h.id)
                            .map(|(_, i)| *i),
                        lift: landing.is_some(),
                        join: true,
                        gap: match &landing {
                            Some(Landing::Strip(p, slot)) if *p == h.id => Some((*slot, carry_w)),
                            Some(Landing::Merge(p)) if *p == h.id => Some((usize::MAX, carry_w)),
                            _ => None,
                        },
                        frozen_slots: frozen_tabs
                            .as_ref()
                            .filter(|(p, _)| *p == h.id)
                            .map(|(_, s)| s.as_slice()),
                        list_open: self.tab_list.as_ref().is_some_and(|m| m.pane == h.id),
                    },
                );
                pane_tab_windowing.push((h.id.clone(), strip.first, strip.n_vis, h.active_tab));
                tab_hits.extend(strip.tab_hits.iter().map(|(i, r)| (h.id.clone(), *i, *r)));
                if let Some((x, y, w, ph)) = strip.active_pill {
                    active_pills.push((h.id.clone(), x, y, w, ph));
                }
                if let Some((x, y, w, hh)) = strip.head {
                    tab_heads.push((h.id.clone(), x, y, w, hh));
                }
                if let Some(x) = strip.gap_x {
                    strip_gap = Some((x, h.y));
                }
                // 지금 탭처럼 굵게 재서 폭을 정한다 — 뒤 탭 폭을 그대로 쓰면 굵은 이름이 잘렸다.
                if let Some((_, index)) = drag_source.as_ref().filter(|(p, _)| *p == h.id) {
                    let label = h.tabs.get(*index).cloned().unwrap_or_else(|| h.label.clone());
                    let mark = h.tab_marks.get(*index).cloned();
                    let glyph_w = tab_mark_size(mark.as_ref(), icon_size) + 4.0;
                    let w = 12.0 + glyph_w + g.measure_chrome_text(&label, chrome_font, true) + icon_size + 8.0;
                    carried = Some(CarriedTab { label, mark, icons: self.pane_options.tab_icons > 0, w: w.min(320.0) });
                }
                for (index, rect) in strip.close_hits {
                    let tip = if index == h.active_tab && h.is_active {
                        Tip::shortcut("탭 닫기", Shortcut::CloseTab)
                    } else {
                        Tip::name("탭 닫기")
                    };
                    g.icon_tip(rect, tip);
                    tab_close_hits.push((h.id.clone(), index, rect));
                }
                if let Some(r) = strip.plus_rect {
                    g.icon_tip(r, Tip::name("새 탭"));
                    plus_hits.push((h.id.clone(), r));
                }
                if let Some(r) = strip.more_rect {
                    // 목록이 열린 동안 툴팁을 걸면 목록 첫 줄을 덮는다.
                    if !self.tab_list.as_ref().is_some_and(|m| m.pane == h.id) {
                        g.icon_tip(r, Tip::name("모든 탭 보기"));
                    }
                    more_hits.push((h.id.clone(), r));
                }
                if let Some(a) = strip.accent {
                    deferred_accents.push(a);
                }
                // 아래 오른쪽 버튼 무리가 그대로 쓰는 hover 판정 — 띠 안에서 쓰던
                // 것을 여기 남긴다(함수로 옮긴 쪽에도 자기 것이 따로 있다).
                let (cur_x, cur_y) = self.cursor_px;
                let inside = |rx: f32, ry: f32, rw: f32, rh: f32| {
                    cur_x >= rx && cur_x <= rx + rw && cur_y >= ry && cur_y <= ry + rh
                };
                // ── Right action buttons ── per-kind cluster: terminal panes
                // get new-terminal/web/split-v/split-h; image panes get
                // zoom-out / zoom-in / rotate / reset wired to the in-pane
                // image-view state mutated by forward_key as well.
                // Per cluster we carry either an ImageBtn (image pane) or an
                // ActionKind (terminal pane). Keeping both as Option in one
                // tuple keeps the paint loop unified.
                let mut bx = h.x + h.w - 8.0 - (abw * n_btn + agap * (n_btn - 1.0).max(0.0));
                for (ic, kind, action) in action_set {
                    let chip_size = icon_size + 6.0;
                    let chip_y = h.y + (PANE_HEADER_HEIGHT - chip_size) / 2.0;
                    let chip_x = bx + (abw - chip_size) / 2.0;
                    let hover = inside(chip_x, chip_y, chip_size, chip_size);
                    if hover {
                        hover_rect(g, chip_x, chip_y, chip_size, chip_size, theme::radius_sm());
                    }
                    let color = if hover { theme::text() } else { act_fg };
                    g.queue_icon(
                        ic,
                        chip_x + (chip_size - icon_size) / 2.0,
                        chip_y + (chip_size - icon_size) / 2.0,
                        icon_size,
                        color,
                    );
                    let rect = (chip_x, chip_y, chip_size, chip_size);
                    if let Some(k) = kind {
                        g.icon_tip(rect, Tip::shortcut(k.tip(), Shortcut::Image(k)));
                        image_btn_hits.push((h.id.clone(), k, rect));
                    }
                    if let Some(a) = action {
                        let alternate = if a == ActionKind::InfoColumn { info_open } else { h.web_loading };
                        if let Some(tip) = pane_action_tip(a, alternate) {
                            g.icon_tip(rect, tip);
                        }
                        pane_action_hits.push((h.id.clone(), a, rect));
                    }
                    bx += abw + agap;
                }
                // ── 웹 pane 주소 pill ── 버튼 클러스터 왼쪽. 평소엔 현재 주소를
                // 흐리게 보여 주고, 클릭(또는 Cmd+L)하면 그 자리에서 인라인 편집
                // — 빈 버퍼 동안은 현재 주소가 자리표시자다(App.web_addr 주석).
                if addr_vis {
                    let ah = icon_size + 6.0;
                    let ay = h.y + (PANE_HEADER_HEIGHT - ah) / 2.0;
                    let ax = h.x + h.w - 8.0 - (abw * n_btn + agap * (n_btn - 1.0).max(0.0)) - 6.0 - addr_w;
                    let afont = 11.0_f32;
                    let tx = ax + 8.0;
                    let ty = ay + (ah - afont) / 2.0;
                    let clip_r = ax + addr_w - 8.0;
                    // 찾기 칸이 주소 pill 자리를 빌린다(서로 배타) — 접두 라벨과
                    // 자리표시자만 다르고 캐럿·클립 처리는 같다.
                    let finding = self
                        .web_find
                        .as_ref()
                        .filter(|e| e.pane == h.id)
                        .map(|e| (e.text.clone(), e.cursor));
                    let editing = if finding.is_some() {
                        None
                    } else {
                        self.web_addr
                            .as_ref()
                            .filter(|e| e.pane == h.id)
                            .map(|e| (e.text.clone(), e.cursor))
                    };
                    if let Some((text, cursor)) = finding {
                        round_rect(g, ax, ay, addr_w, ah, theme::radius_sm(), theme::bg());
                        let px = g.draw_text(
                            tx,
                            ty,
                            "찾기",
                            gpu::DrawOpts {
                                font_size: afont,
                                color: theme::text_mute(),
                                bold: false,
                                italic: false,
                            },
                        ) + 6.0;
                        let (mut head, tail) = crate::lineedit::split(&text, cursor);
                        if self.in_preedit {
                            head.push_str(&self.preedit);
                        }
                        let caret_x = px + g.measure_chrome_text(&head, afont, false);
                        let shown = format!("{head}{tail}");
                        if let Some(range) = crate::lineedit::selection(crate::webpane::WEB_FIND_FIELD, cursor, text.chars().count())
                            .filter(|_| !self.in_preedit)
                        {
                            crate::lineedit::paint_band(g, &text, range, px, ty, afont, false, clip_r);
                        }
                        g.draw_text_clipped(
                            px,
                            ty,
                            &shown,
                            gpu::DrawOpts {
                                font_size: afont,
                                color: theme::text(),
                                bold: false,
                                italic: false,
                            },
                            px,
                            clip_r,
                        );
                        if commit_caret_on {
                            g.rect(
                                caret_x.min(clip_r),
                                ay + (ah - afont - 2.0) / 2.0,
                                1.5,
                                afont + 2.0,
                                theme::text(),
                            );
                        }
                    } else if let Some((text, cursor)) = editing {
                        // 편집 중: bg 로 가라앉혀 입력칸임을 보이고 캐럿을 세운다.
                        round_rect(g, ax, ay, addr_w, ah, theme::radius_sm(), theme::bg());
                        let (mut head, tail) = crate::lineedit::split(&text, cursor);
                        if self.in_preedit {
                            head.push_str(&self.preedit);
                        }
                        let caret_x = tx + g.measure_chrome_text(&head, afont, false);
                        let shown = format!("{head}{tail}");
                        if let Some(range) = crate::lineedit::selection(crate::webpane::WEB_ADDR_FIELD, cursor, text.chars().count())
                            .filter(|_| !self.in_preedit)
                        {
                            crate::lineedit::paint_band(g, &text, range, tx, ty, afont, false, clip_r);
                        }
                        if shown.is_empty() {
                            g.draw_text_clipped(
                                tx,
                                ty,
                                h.web_url.as_deref().unwrap_or(""),
                                gpu::DrawOpts {
                                    font_size: afont,
                                    color: theme::text_mute(),
                                    bold: false,
                                    italic: false,
                                },
                                tx,
                                clip_r,
                            );
                        } else {
                            g.draw_text_clipped(
                                tx,
                                ty,
                                &shown,
                                gpu::DrawOpts {
                                    font_size: afont,
                                    color: theme::text(),
                                    bold: false,
                                    italic: false,
                                },
                                tx,
                                clip_r,
                            );
                        }
                        if commit_caret_on {
                            g.rect(
                                caret_x.min(clip_r),
                                ay + (ah - afont - 2.0) / 2.0,
                                1.5,
                                afont + 2.0,
                                theme::text(),
                            );
                        }
                    } else {
                        let hover = inside(ax, ay, addr_w, ah);
                        g.hover_pointer |= hover;
                        round_rect(g, ax, ay, addr_w, ah, theme::radius_sm(), theme::surface());
                        if hover {
                            hover_rect(g, ax, ay, addr_w, ah, theme::radius_sm());
                        }
                        g.draw_text_clipped(
                            tx,
                            ty,
                            h.web_url.as_deref().unwrap_or(""),
                            gpu::DrawOpts {
                                font_size: afont,
                                color: if hover {
                                    theme::text()
                                } else {
                                    theme::text_dim()
                                },
                                bold: false,
                                italic: false,
                            },
                            tx,
                            clip_r,
                        );
                    }
                    pane_action_hits.push((
                        h.id.clone(),
                        ActionKind::WebAddress,
                        (ax, ay, addr_w, ah),
                    ));
                }
                // ── Markdown document controls ── View and Edit never imply a
                // save; Save is a separate action and the dirty state stays
                // visible until a write succeeds. Narrow panes retain every
                // action, shortening only the separate-window label to its icon.
                if h.is_editor {
                    let seg_h = icon_size + 6.0;
                    let seg_y = h.y + (PANE_HEADER_HEIGHT - seg_h) / 2.0;
                    let mut sx = h.x + h.w - 8.0 - md_tools_w - info_w;
                    if !md_compact {
                        let state = if h.md_modified { "저장 안 됨" } else { "저장됨" };
                        g.draw_text(
                            sx + 4.0,
                            seg_y + (seg_h - seg_font) / 2.0,
                            state,
                            gpu::DrawOpts {
                                font_size: seg_font,
                                color: if h.md_modified {
                                    theme::attention()
                                } else {
                                    theme::text_mute()
                                },
                                bold: false,
                                italic: false,
                            },
                        );
                        sx += md_state_w + 4.0;
                    }
                    let save_hover = inside(sx, seg_y, md_save_w, seg_h);
                    g.hover_pointer |= save_hover;
                    round_rect(
                        g,
                        sx,
                        seg_y,
                        md_save_w,
                        seg_h,
                        theme::radius_sm(),
                        if save_hover { theme::surface_hover() } else { theme::surface() },
                    );
                    g.draw_text(
                        sx + seg_pad,
                        seg_y + (seg_h - seg_font) / 2.0,
                        "저장",
                        gpu::DrawOpts {
                            font_size: seg_font,
                            color: if h.md_modified || save_hover {
                                theme::text()
                            } else {
                                theme::text_dim()
                            },
                            bold: h.md_modified,
                            italic: false,
                        },
                    );
                    pane_action_hits.push((h.id.clone(), ActionKind::MdSave, (sx, seg_y, md_save_w, seg_h)));
                    sx += md_save_w;
                    if h.is_markdown {
                        sx += 4.0;
                        round_rect(
                            g,
                            sx,
                            seg_y,
                            seg_w,
                            seg_h,
                            theme::radius_sm(),
                            theme::surface(),
                        );
                        let ty = seg_y + (seg_h - seg_font) / 2.0;
                        for (label, lw, raw) in
                            [("보기", md_rendered_w, false), ("편집", md_raw_w, true)]
                        {
                            let cell_w = lw + seg_pad * 2.0;
                            let active = h.md_raw_mode == raw;
                            let hover = inside(sx, seg_y, cell_w, seg_h);
                            g.hover_pointer |= hover;
                            if active {
                                round_rect(
                                    g,
                                    sx,
                                    seg_y,
                                    cell_w,
                                    seg_h,
                                    theme::radius_sm(),
                                    theme::surface_hover(),
                                );
                            } else if hover {
                                hover_rect(g, sx, seg_y, cell_w, seg_h, theme::radius_sm());
                            }
                            let color = if active {
                                theme::text()
                            } else {
                                theme::text_dim()
                            };
                            g.draw_text(
                                sx + seg_pad,
                                ty,
                                label,
                                gpu::DrawOpts {
                                    font_size: seg_font,
                                    color,
                                    bold: false,
                                    italic: false,
                                },
                            );
                            let act = if raw {
                                ActionKind::MdRaw
                            } else {
                                ActionKind::MdRender
                            };
                            pane_action_hits.push((h.id.clone(), act, (sx, seg_y, cell_w, seg_h)));
                            sx += cell_w;
                        }
                    }
                    sx += 4.0;
                    let pop_hover = inside(sx, seg_y, md_popout_w, seg_h);
                    g.hover_pointer |= pop_hover;
                    if pop_hover {
                        hover_rect(g, sx, seg_y, md_popout_w, seg_h, theme::radius_sm());
                    }
                    let pop_color = if pop_hover { theme::text() } else { theme::text_dim() };
                    g.queue_icon(
                        "external-link",
                        sx + seg_pad.min(6.0),
                        seg_y + (seg_h - icon_size) / 2.0,
                        icon_size,
                        pop_color,
                    );
                    if !md_compact {
                        g.draw_text(
                            sx + seg_pad.min(6.0) + icon_size + 5.0,
                            seg_y + (seg_h - seg_font) / 2.0,
                            "새 창",
                            gpu::DrawOpts {
                                font_size: seg_font,
                                color: pop_color,
                                bold: false,
                                italic: false,
                            },
                        );
                    }
                    if md_compact {
                        g.icon_tip((sx, seg_y, md_popout_w, seg_h), Tip::name("새 창"));
                    }
                    pane_action_hits.push((
                        h.id.clone(),
                        ActionKind::MdPopout,
                        (sx, seg_y, md_popout_w, seg_h),
                    ));
                }
            }
            for (ax, ay, aw, ac) in &deferred_accents {
                g.rect(*ax, *ay, *aw, ACTIVE_ACCENT_STROKE, *ac);
            }
            over(g, true);
            // 맨 윗줄 단추는 칸 머리 **뒤에** 그린다 — 사이드바를 접으면 첫 칸 머리가 신호등 밑까지 깔리는데,
            // 먼저 그리면 그 머리 바탕이 단추를 덮는다.
            crate::sidebar_pulse::draw_view_switch(g, &mut self.pulse, sb_cursor, view_switch, (!self.activity.on).then_some(self.sidebar_list_body));
            if !self.lite && !self.tabs_on_top {
                crate::native_controls::toolbar_button(g, sidebar_toggle, sb_cursor, if sidebar_on_right { "panel-right" } else { "panel-left" }, tab_strip_w > 0.0);
                g.icon_tip(sidebar_toggle, Tip::name(if tab_strip_w > 0.0 { "사이드바 접기" } else { "사이드바 열기" }));
            }
            if !self.lite {
                crate::native_controls::toolbar_button(g, file_tree_toggle, sb_cursor, "folder-tree", tree_col_w > 0.0);
                g.icon_tip(file_tree_toggle, Tip::name(if tree_col_w > 0.0 { "파일 트리 닫기" } else { "파일 트리 열기" }));
            }
            // 사이드바를 접어 경고 묶음 아이콘이 안 보이면 신호등 줄 오른쪽에 주의 점 하나만 남긴다.
            if crate::band_layout() && tab_strip_w <= 0.0 && !self.lite {
                if let Some(alert) = tray_alert.as_ref() {
                    let (fx, fy, fw, fh) = file_tree_toggle;
                    let d = 6.0;
                    let dot = (fx + fw + (BAND_DOT_ROOM - d) / 2.0, fy + (fh - d) / 2.0, d, d);
                    circle_rect(g, dot.0, dot.1, d, alert.tone());
                    g.icon_tip((dot.0 - 4.0, fy, d + 8.0, fh), Tip::name("주의할 것이 있어요 — 사이드바 아래 줄"));
                }
            }
            over(g, false);
            let is_split = footer_slots.len() > 1;
            let zoomed_now = live_zoom_now.clone();
            // The compact progress indicator moves to the card edge when the header is hidden.
            let headered: std::collections::HashSet<String> =
                headers.iter().map(|h| h.id.clone()).collect();
            {
                let (hmx, hmy) = self.cursor_px;
                let accent = theme::accent();
                let mut handle_rects: Vec<(String, (f32, f32, f32, f32))> = Vec::new();
                let mut zones: Vec<(String, (f32, f32, f32, f32))> = Vec::new();
                let mut menu_hits: Vec<(ActionKind, (f32, f32, f32, f32))> = Vec::new();
                const HANDLE: f32 = 22.0;
                const HMARGIN: f32 = 5.0;
                for (fid, fx, fy, fw, fbox_h) in &footer_slots {
                    let card = (*fx, *fy, *fw, *fbox_h);
                    g.round_rect_stroke(card.0, card.1, card.2, card.3, card_radius,
                        theme::PANE_CARD_BORDER, theme::border());
                    if let Some(join) = room_join.as_ref().filter(|join| join.pane == *fid) {
                        join.open_neck(g);
                    }
                    // pane 테두리 — 분할한 방의 포커스된 pane 하나만 두른다. claude pane 은
                    // 자기 학생 고정색, 그 밖은 앱 강조색이다. 셸 pane 까지 무테두리이던 때는
                    // 분할한 방에서 어느 칸에 글자가 들어갈지 안 보였다(2026-12-16).
                    let zoom_focus = zoomed_now.as_deref() == Some(fid.as_str());
                    let focused = focus_preview.as_deref().map_or(active_pane.as_deref() == Some(fid.as_str()), |f| f == fid.as_str());
                    // 초점·내 차례 테두리는 지금 탭이 머리처럼 솟은 한 윤곽이다. 일하는 날씨가 그 탭 안에 내리니
                    // 상태가 한 덩어리로 읽힌다. 머리 없는 칸이나 지금 탭이 안 보이는 띠는 칸 전체를 두른다.
                    let head = active_pills.iter()
                        .find(|(id, ..)| id == fid && headered.contains(fid.as_str()))
                        .map(|(_, x, _, w, _)| (*x, *w, card.1 + (theme::PANE_CARD_BORDER + PANE_HEADER_HEIGHT).min(*fbox_h)));
                    // 학생색은 claude 가 도는 pane 에만 — 순수 셸에 남의 학생색이 둘러지면
                    // 「저 pane 에 누가 있다」로 잘못 읽힌다. 목록 보기는 앱 강조색을 따른다.
                    let edge_col = if agents_view_panes.contains(fid.as_str()) {
                        Some(theme::accent())
                    } else {
                        pane_chars
                            .get(fid.as_str())
                            .filter(|_| claude_panes.contains(fid.as_str()))
                            .and_then(|n| {
                                theme::character_accent_n(n, theme::character_ordinal(&pane_chars, fid))
                            })
                    };
                    if self.pane_options.highlight && self.pane_options.focus_opacity > 0
                        && (zoom_focus || (is_split && focused))
                    {
                        let border_col = self.pane_options.focus_color.color(self.pane_options.focus_palette_index).or(edge_col)
                            .or(Some(accent));
                        if let Some(col) = border_col {
                            let alpha = (u16::from(col[3]) * u16::from(self.pane_options.focus_opacity) / 100) as u8;
                            let col = theme::with_alpha(col, alpha);
                            let t = if zoom_focus { 2.0_f32 } else { 1.5_f32 };
                            draw_head_ring(g, card, head, card_radius, t, col);
                        }
                    }
                    // 머리 없는 칸의 압축은 몫을 글로도 얹는다.
                    if !headered.contains(fid.as_str()) {
                        if let Some(a) = self.pane_activity.get(fid)
                            .filter(|a| matches!(a.state, crate::agent_state::AgentState::Compacting))
                        {
                            let label = match a.compact_pct {
                                Some(p) => format!("압축 {p}%"),
                                None => "압축 중".to_string(),
                            };
                            let cf = 10.0;
                            let lw = g.measure_chrome_text(&label, cf, true);
                            let (lx, ly) = (fx + fw - lw - 14.0, fy + theme::PANE_CARD_BORDER + 4.0);
                            g.round_rect_fill(lx - 5.0, ly - 2.0, lw + 10.0, cf + 6.0, 4.0, theme::with_alpha(accent, 0x33));
                            g.draw_text(lx, ly + 1.0, &label, gpu::DrawOpts { font_size: cf, color: accent, bold: true, italic: false });
                        }
                    }
                    // 헤더 있는 pane(image/md/탭 2개+)은 헤더에 컨트롤이 다 있으니
                    // ··· 핸들은 생략한다 — 중복 진입점 제거. 단 메뉴 자체는 그린다:
                    // 헤더 우클릭이 이 메뉴를 열어 상단바를 다시 접는 유일한 입구다
                    // (2026-08-13 지적: 점3개로 만든 헤더를 되돌릴 길이 없었다).
                    let is_headered = headered.contains(fid.as_str());
                    let hx = fx + (fw - HANDLE) / 2.0;
                    let hy = fy + HMARGIN;
                    let show_handle = overridden_handles.contains(fid)
                        || !matches!(crate::pane_options::Header::current(),
                            crate::pane_options::Header::Hover | crate::pane_options::Header::Hidden);
                    if !is_headered && show_handle {
                        // ⋮ 핸들 — 상단 중앙. 평소엔 완전히 숨김. pane 상단 30% 띠에
                        // 커서가 들어오면 흐릿하게 등장하고, ⋮ 바로 위로 가면 진해진다
                        // (그때 손모양 커서 — handler 측). 클릭=메뉴·드래그=이동.
                        let on_handle =
                            hmx >= hx && hmx <= hx + HANDLE && hmy >= hy && hmy <= hy + HANDLE;
                        let zone_h = fbox_h * 0.30;
                        let in_zone =
                            hmx >= *fx && hmx <= fx + fw && hmy >= *fy && hmy <= fy + zone_h;
                        // 글자 위에서도 보이게 **칩 위에 점 셋**을 chrome 사각형으로 그린다.
                        // SVG 아이콘은 텍스트 글리프 밑으로 깔려(2026-09-14 실측: 학생 pane
                        // 처럼 첫 줄에 글자가 차면 점이 글자 뒤로 숨어 「⋮ 이 안 뜬다」가
                        // 됐다) 흐린 색으로는 아예 안 보였다. 칩은 hover 띠 안에서만.
                        if on_handle || in_zone {
                            g.icon_tip((hx, hy, HANDLE, HANDLE), Tip::name("칸 메뉴"));
                            round_rect(g, hx, hy, HANDLE, HANDLE, 6.0, theme::surface_active());
                            g.round_rect_stroke(hx, hy, HANDLE, HANDLE, 6.0, 1.0, theme::border());
                            let dot = 2.5_f32;
                            let cy = hy + (HANDLE - dot) / 2.0;
                            let col = if on_handle { theme::text() } else { theme::text_dim() };
                            for i in 0..3 {
                                let cx = hx + HANDLE / 2.0 - dot / 2.0 + (i as f32 - 1.0) * 5.0;
                                round_rect(g, cx, cy, dot, dot, dot / 2.0, col);
                            }
                        }
                        handle_rects.push((fid.clone(), (hx, hy, HANDLE, HANDLE)));
                        zones.push((fid.clone(), (*fx, *fy, *fw, zone_h)));
                    }
                    // ⋮ 메뉴 열림 → 이 pane ⋮ 아래 버튼3개(좌우분할·상하분할·닫기).
                    if self.handle_menu.as_deref() == Some(fid.as_str()) {
                        // 상단바(헤더 띠) 아이콘은 지금 보이는 상태를 그대로
                        // 드러낸다. hdr_vis 는 has_header() 와 같은 답이어야
                        // 하므로 pane 에 직접 물어본다(override 포함).
                        // 별도창은 터미널 탭에만 — 그림·문서·웹 탭은 창이 못 그린다.
                        let (hdr_vis, term_tab) = {
                            let ws = self.ws.lock().unwrap();
                            let p = ws.panes.get(fid.as_str());
                            (
                                p.is_some_and(|p| p.has_header()),
                                // 화면 탭도 별도 창으로 꺼낸다(`screen_stream/window.rs`).
                                p.is_some_and(|p| {
                                    p.tabs.get(p.active_tab).is_some_and(|t| t.term().is_some() || t.screen().is_some())
                                }),
                            )
                        };
                        // 보기 전환 — 학생 pane 만 대화로 본다.
                        let view = handle_chat
                            .as_ref()
                            .filter(|(pid, _)| pid == fid)
                            .and_then(|(_, view)| *view);
                        let items = handle_menu_items(view, hdr_vis, term_tab, self.lite);
                        let bw = 30.0_f32;
                        let bh = 28.0_f32;
                        let gap = 2.0_f32;
                        let pad = 4.0_f32;
                        let n = items.len() as f32;
                        let mw = pad * 2.0 + bw * n + gap * (n - 1.0);
                        let mh = bh + pad * 2.0;
                        let mut mx = hx + HANDLE / 2.0 - mw / 2.0;
                        // pane 가장자리 안으로 클램프(좌측/우측 끝 pane). 단 메뉴가
                        // pane 보다 넓으면(좁은 3분할 + 아이콘 8개) 좌우 경계가 서로를
                        // 뒤집어 메뉴를 창 밖으로 밀어낸다 — 그땐 창 기준으로 물러선다.
                        // 메뉴는 pane 위에 뜨는 오버레이라 옆 pane 을 덮는 건 무방하다.
                        let (lo, hi) = if mw + 4.0 <= *fw {
                            (*fx + 2.0, *fx + *fw - mw - 2.0)
                        } else {
                            (2.0, (win_px.0 / scale - mw - 2.0).max(2.0))
                        };
                        mx = mx.clamp(lo, hi);
                        // 앵커: ⋮ 핸들 아래 / 헤더 pane 은 헤더 띠 바로 아래(핸들이
                        // 없고, 띠 위에 겹치면 우클릭한 자리가 가려진다).
                        let my = if is_headered {
                            fy + PANE_HEADER_HEIGHT + 3.0
                        } else {
                            hy + HANDLE + 3.0
                        };
                        // 아주 낮은 아래 칸에서는 상태줄로 내려가지 않게 끌어올린다.
                        let my = crate::layer::clamp_into(my, mh, crate::layer::float_span(sb_win_h, status_h));
                        g.icon_tooltips.cover((mx, my, mw, mh));
                        g.begin_layer(crate::layer::Layer::Popup as u8);
                        round_rect(g, mx, my, mw, mh, theme::radius_sm(), theme::border());
                        round_rect(
                            g,
                            mx + 1.0,
                            my + 1.0,
                            mw - 2.0,
                            mh - 2.0,
                            theme::radius_sm() - 1.0,
                            theme::surface_hover(),
                        );
                        let mut bx2 = mx + pad;
                        let by2 = my + pad;
                        for (icon, act) in items {
                            let on = hmx >= bx2 && hmx <= bx2 + bw && hmy >= by2 && hmy <= by2 + bh;
                            if on {
                                round_rect(
                                    g,
                                    bx2,
                                    by2,
                                    bw,
                                    bh,
                                    theme::radius_sm(),
                                    theme::surface_active(),
                                );
                            }
                            let bisz = 16.0_f32;
                            g.queue_icon(
                                icon,
                                bx2 + (bw - bisz) / 2.0,
                                by2 + (bh - bisz) / 2.0,
                                bisz,
                                if on { theme::text() } else { theme::text_dim() },
                            );
                            let zoomed = live_zoom_now.as_deref() == Some(fid.as_str());
                            let rect = (bx2, by2, bw, bh);
                            if let Some(tip) = handle_menu_tip(act, view, hdr_vis, zoomed) {
                                g.icon_tip(rect, tip);
                            }
                            menu_hits.push((act, rect));
                            bx2 += bw + gap;
                        }
                        g.end_layer();
                    }
                }
                self.pane_handle_rects = handle_rects;
                self.pane_top_zones = zones;
                self.handle_menu_hits = menu_hits;
                // 넘친 탭 목록은 칸 위에 뜬다 — 이 프레임의 「+N」 단추 아래에 연다.
                let open = self.tab_list.as_ref().map(|m| m.pane.clone());
                let anchor = open.and_then(|pane| more_hits.iter().find(|(id, _)| *id == pane).map(|(_, r)| *r));
                let drawn = anchor.zip(tab_list_items.as_ref()).map(|(anchor, items)| {
                    let width = tab_list::width(g, items, chrome_font);
                    let at = tab_list::layout(
                        anchor,
                        width,
                        items.labels.len(),
                        items.active,
                        tab_list_scroll,
                        (win_px.0 / scale, crate::layer::float_span(win_px.1 / scale, status_h).1),
                    );
                    // 맥은 NSPopover 가 목록을 띄운다(`macos_ui::popovers`) — 배치는 열린 채로 두되 누를 줄은 비운다.
                    if cfg!(target_os = "macos") {
                        return tab_list::Layout { rows: Vec::new(), ..at };
                    }
                    crate::layer::with(g, crate::layer::Layer::Popup, |g| {
                        tab_list::paint(g, &at, items, chrome_font, self.cursor_px)
                    });
                    at
                });
                tab_list::note(&mut self.tab_list, drawn);
            }
            // A compact side panel covers pane headers and footers as well as terminal cells.
            let info_tip = if git_col_w > 0.0 && !onboarding_title {
                g.icon_tooltips.cover((git_col_x, crate::layout_top(), git_col_w, (sb_win_h - crate::layout_top() - status_h).max(0.0)));
                side_column::paint(
                    g,
                    &mut self.git,
                    &mut self.info,
                    &side_column::Frame {
                        x: git_col_x,
                        w: git_col_w,
                        // 재질 위에서는 앞에서 이미 비치게 칠했다. 칸을 덮는 좁은 창에서만 불투명하게 다시 깐다.
                        bg: if g.window_material() && !side_column_covers_workspace { [0; 4] } else { git_col_bg },
                        viewport: (win_px.0 / scale, win_px.1 / scale),
                        status_h,
                        git: git_panel::paint::Frame {
                            cursor: self.cursor_px,
                            time_secs,
                            git_view: &git_view,
                            repo_list: &git_repo_list,
                            repo_choice: git_repo_choice.as_ref(),
                        },
                    },
                )
            } else {
                None
            };
            if !side_column_covers_workspace {
                if let Some((.., body)) = body_rects.iter().map(|(id, body)| (id, body)).find(|(id, _)| active_pane.as_deref() == Some(id.as_str())).filter(|_| self.terminal_effects.trail.animating()) {
                    g.push_clip(body.0, body.1, body.2, body.3);
                    self.terminal_effects.trail.paint(g, effect, overlay.cursor_color, now);
                    g.pop_clip();
                }
                kasa_gridview::overlay::paint(g, &overlay);
                if let Some(placed) = &preedit_cursor {
                    let cw = overlay.cell_w * overlay.font_scale;
                    let ch = overlay.cell_h * overlay.font_scale;
                    for &(row, start, end) in &placed.spans {
                        g.rect(overlay.pad_x + start as f32 * cw,
                            overlay.pad_y + (row + 1) as f32 * ch - 2.0,
                            (end - start) as f32 * cw, 2.0, overlay.cursor_color);
                    }
                }
            }
            // 오른쪽 위 알림. 승인 알림은 답할 때까지 서 있고, 나머지는 잠깐 섰다가 흐려진다.
            crate::layer::with(g, crate::layer::Layer::Popup, |g| {
                crate::palette::paint(g, self.palette.as_mut(), self.web_find.as_ref(), if self.in_preedit { &self.preedit } else { "" },
                    (win_px.0 / scale, sb_win_h), commit_caret_on);
            });
            crate::term_find::paint(g, self.term_find.as_mut(), self.web_find.as_ref(), if self.in_preedit { &self.preedit } else { "" },
                &body_rects, sb_cursor, commit_caret_on);
            if self.show_pane_numbers {
                for (id, rect) in &body_rects {
                    if let Some(identity) = pane_identities.get(id) {
                        pane_identity::draw_card(g, identity, *rect);
                    }
                }
            }
            for (tab, body, badge) in &mirror_badges {
                if let Some(hit) = crate::mirror_follow::paint_badge(g, *body, *badge) {
                    mirror_badge_hits.push((tab.clone(), hit));
                }
            }
            // ── 하단 상태줄 ─────────────────────────────────────────────────
            // 창 맨 아래 한 줄. **계정 한도가 늘 보이는 자리**다 — 패널을 열어야
            // 보이면 「지금 얼마나 남았나」를 확인하려는 순간마다 손이 한 번 더 가고,
            // 그 손이 아까워 안 보다가 한도에 부딪힌다(사용자 2026-08-11 「orca랑
            // 똑같이 하단바 그 형식으로」). 형식은 Orca 하단바에서 가져왔다:
            // 게이지 + 퍼센트 + 언제 풀리는지, 폭이 좁아지면 정해진 순서로 무너진다.
            // lite 는 이 줄 자체가 없다(status_h 도 0).
            let tray_tip = if tray_icons {
                status_bar::paint_tray(
                    g,
                    status_bar::Chips {
                        bar: &mut self.statusbar,
                        account_rect: &mut self.status_account_rect,
                        version_rect: &mut self.status_version_rect,
                    },
                    &status_bar::Frame {
                        viewport: (win_px.0 / scale, win_px.1 / scale),
                        status_h,
                        cursor: self.cursor_px,
                        prefs: &self.set_statusbar,
                        accounts: AccountSettings {
                            claude: &self.set_claude_account,
                            claude_list: &self.set_claude_accounts,
                            codex: &self.set_codex_account,
                            codex_list: &self.set_codex_accounts,
                        },
                        claude_observations: &claude_observations,
                        account_flash: self.account_flash,
                        info_view: &self.info.view,
                    },
                    sidebar_tray.as_ref().filter(|_| tab_strip_w > 0.0 && !menu_open),
                    tray_alert.as_ref(),
                    settings_window_open,
                )
            } else {
                None
            };
            if !self.lite && !tray_icons {
                status_bar::paint(
                    g,
                    status_bar::Chips {
                        bar: &mut self.statusbar,
                        account_rect: &mut self.status_account_rect,
                        version_rect: &mut self.status_version_rect,
                    },
                    &status_bar::Frame {
                        viewport: (win_px.0 / scale, win_px.1 / scale),
                        status_h,
                        cursor: self.cursor_px,
                        prefs: &self.set_statusbar,
                        accounts: AccountSettings {
                            claude: &self.set_claude_account,
                            claude_list: &self.set_claude_accounts,
                            codex: &self.set_codex_account,
                            codex_list: &self.set_codex_accounts,
                        },
                        claude_observations: &claude_observations,
                        account_flash: self.account_flash,
                        info_view: &self.info.view,
                    },
                );
            }
            if let Some(seat) = seat_card {
                let ring = (self.pane_options.highlight && self.pane_options.focus_opacity > 0).then(|| {
                    let col = self.pane_options.focus_color.color(self.pane_options.focus_palette_index).unwrap_or_else(theme::accent);
                    theme::with_alpha(col, (u16::from(col[3]) * u16::from(self.pane_options.focus_opacity) / 100) as u8)
                });
                draw_drag_seat(g, seat, carried.as_ref().or(self.drag_carry.as_ref()), ring, card_radius, chrome_font, theme::ICON_SIZE);
            }
            if !self.tabs_on_top && tab_strip_w > 0.0 && sidebar_tray.is_some() {
                g.icon_tip(sb_plus, Tip::name(if tray_icons { "기기 추가 · 컴퓨터·폰 연결" } else { "기기 추가" }));
            }
            crate::sidebar_navigation::draw_room_grips(g, &self.info, sb_cursor);
            crate::layer::with(g, crate::layer::Layer::Drag, |g| {
                crate::sidebar_navigation::draw_device_drag(g, &self.info, sb_cursor)
            });
            if self.info.machine_menu.is_some() {
                crate::layer::with(g, crate::layer::Layer::Popup, |g| {
                    let w = tab_strip_w.max(240.0);
                    let x = if sidebar_on_right { (win_px.0 / scale - w).max(0.0) } else { 0.0 };
                    info::draw_machine_menu(g, sb_cursor, &mut self.info, x, w, title_h(), sb_win_h - status_h)
                });
            }
            // 계정 드롭다운 — 앵커는 Info 탭 머리의 계정 행(`account_chip_rect`,
            // info::draw_info_actions 가 채운다). 패널 본문 위로 떠야 해서 그 안에서
            // 같이 못 그리고, 모든 pane·오버레이가 끝난 여기서 마지막에 그린다.
            //
            // 계정 행이 곧 계정 스위처다(사용자 요청) — 거기 보이는 한도가 **활성
            // 계정의** 것이라, 이름을 같은 행에 적고 클릭을 전환에 쓰는 게 별도
            // 칩보다 정직하다.
            // 폴러에게 「목록이 펼쳐져 있다」를 알린다. 여닫는 손잡이가 여럿이라
            // (상태줄·Info 계정 행·설정) 각 자리에 심으면 하나를 빠뜨리는 날
            // 플래그가 켜진 채 남아 폴러가 영영 빠른 박자로 돈다. 그리는 자리에서
            // 한 번 맞추면 그런 경로가 없다 — 닫힌 프레임이 한 번만 그려져도
            // 내려간다.
            //
            // `swap` 하나로 **동기화와 열림 감지**를 겸한다. 방금 열렸으면 폴러의
            // 남은 잠을 걷어내(`usage_poke`) 그 자리에서 한 바퀴 돌게 한다 —
            // 열자마자 최신을 보는 것이 이 화면의 첫 인상이다.
            {
                use std::sync::atomic::Ordering;
                let visible = self.account_menu || (settings_window_open && self.settings_scene.category() == SettingsCat::Claude);
                let was = crate::handler::usage_menu_open().swap(visible, Ordering::Relaxed);
                if visible && !was {
                    crate::handler::usage_poke().store(true, Ordering::Relaxed);
                    // 판 확인도 여는 순간에 붙인다 — 상시 폴링을 안 하는 대신
                    // 사람이 궁금해서 연 그 자리에서 한 바퀴 돈다(30분 캐시).
                    if self.account_menu { crate::version::ensure_check(); }
                }
            }
            // 앵커는 **연 손잡이**를 따라간다. 손잡이가 둘이라(Info 탭 계정 행 ·
            // 상태줄) 하나로 고정하면 다른 쪽에서 열었을 때 메뉴가 화면 반대편에
            // 뜬다. 기록이 없으면 옛 동작대로 계정 행에 붙인다.
            g.begin_layer(crate::layer::Layer::Popup as u8);
            account_popover::paint(
                g,
                account_popover::MenuState {
                    hits: &mut self.account_menu_hits,
                    rect: &mut self.account_menu_rect,
                    body_rect: &mut self.account_menu_body_rect,
                    scroll: &mut self.account_menu_scroll,
                    scroll_max: &mut self.account_menu_scroll_max,
                },
                &account_popover::Frame {
                    // 맥은 같은 메뉴를 NSPopover 로 띄운다(`account_menu_content`).
                    open: self.account_menu && !cfg!(target_os = "macos"),
                    anchor: self.account_menu_anchor.or(self.account_chip_rect),
                    viewport: (win_px.0 / scale, win_px.1 / scale),
                    status_h,
                    cursor: self.cursor_px,
                    accounts: AccountSettings {
                        claude: &self.set_claude_account,
                        claude_list: &self.set_claude_accounts,
                        codex: &self.set_codex_account,
                        codex_list: &self.set_codex_accounts,
                    },
                    provider: self.account_menu_provider,
                    claude_observations: &claude_observations,
                    claude_notice: claude_notice.as_ref(),
                },
            );
            g.end_layer();
            if self.git.commit_modal_open {
                g.icon_tooltips.begin_frame();
            }
            g.begin_layer(crate::layer::Layer::Modal as u8);
            // 맥은 커밋·복원을 시트로 띄운다(`macos_ui::popover_sheet`).
            if !cfg!(target_os = "macos") {
                git_panel::paint::modal(
                    g, &mut self.git, &git_view, (win_px.0 / scale, win_px.1 / scale),
                    self.cursor_px, &self.preedit, commit_caret_on,
                );
            }
            if let Some(dlg) = &close_confirmation {
                confirm_btn_hits = crate::mirror_close::paint_confirmation(
                    g, dlg, (win_px.0 / scale, win_px.1 / scale), self.cursor_px, close_anchor,
                );
            }
            g.end_layer();
            if let Some(snapshot) = onboarding_snapshot.as_ref() {
                g.icon_tooltips.begin_frame();
                settings_paint = Some(crate::native_settings::paint(g, snapshot));
            }
            if self.restore_prompt.is_some() && !cfg!(target_os = "macos") {
                g.icon_tooltips.begin_frame();
                restore_btn_hits = crate::layer::with(g, crate::layer::Layer::Modal, |g| {
                    crate::restore_picker::paint(g, &mut self.restore_picker, (win_px.0 / scale, win_px.1 / scale), self.cursor_px)
                });
            }
            // Restoration stays visible without a scrim or keyboard trap.
            let mut restore_retry = None;
            let mut restore_toast = None;
            g.begin_layer(crate::layer::Layer::Card as u8);
            if !floating_capsules.is_empty() {
                capsule_hits = crate::auxterm::paint_capsules(g, &floating_capsules, capsule_area, self.pane_options.float_corner, self.cursor_px);
            }
            // 모서리 카드 — 아래에서 위로 복원 진행 · 올리기 · 새 버전. 자리가 모자라면 `layer::stack_cards` 가 접거나 미룬다.
            let card_win_w = win_px.0 / scale;
            // 남은 것을 **하나씩** 세운다 — 전엔 첫 줄 하나뿐이라 무엇이 남았는지 몰랐다.
            let restore_detail = restore_toast_visible.then(|| self.restore_progress.as_ref().map(|p| p.pending_lines())
                .unwrap_or_else(|| vec!["저장된 pane과 탭을 불러오는 중…".to_string()]));
            let restore_failed = self.restore_progress.as_ref().is_some_and(|p| p.failure.is_some());
            let upload_view = self.uploads.card();
            let card_fits = [
                restore_detail.as_ref().map(|detail| crate::restore_progress::toast_fit(detail.len(), restore_failed)),
                upload_view.as_ref().map(|_| crate::remote_drop::CARD_FIT),
            ];
            let present: Vec<crate::layer::CardFit> = card_fits.iter().flatten().copied().collect();
            let mut slots = crate::layer::stack_cards(crate::layer::card_span(win_px.1 / scale, restore_bottom_reserved), &present).into_iter();
            let [restore_slot, upload_slot] = card_fits.map(|fit| fit.and_then(|_| slots.next().flatten()));
            if let (Some(detail), Some(slot)) = (restore_detail, restore_slot) {
                let progress = self.restore_progress.as_ref();
                let total = progress.map(|p| p.expected).unwrap_or_else(|| {
                    self.restore_applying.as_ref().map_or(0, |(state, _)| crate::App::count_panes(state))
                });
                let ready = progress.map_or(0, |p| p.ready);
                let failed = restore_failed;
                let msg = "pane을 복원하는 중…";
                let layout = crate::restore_progress::toast_layout_at(card_win_w, slot);
                let (x, y, card_w, card_h) = layout.card;
                let pad = 16.0_f32.min(card_w / 8.0);
                let width = (card_w - 2.0 * pad).max(1.0);
                let count = format!("{ready}/{total}");
                let count_w = g.measure_chrome_text(&count, 12.0, false);
                let title_width = (width - count_w - 12.0).max(1.0);
                let msg = crate::info::fit_text(g, msg, title_width, 14.0, true);
                let lines: Vec<String> = detail.iter()
                    .map(|line| crate::info::fit_text(g, line, width, 12.0, false)).collect();
                panel_rect_outlined(g, x, y, card_w, card_h, theme::radius_md() * 1.5, theme::surface_active());
                if card_h >= 52.0 && width >= count_w + 24.0 {
                    g.draw_text(x + pad, y + 14.0, &msg, gpu::DrawOpts {
                        font_size: 14.0, color: theme::text(), bold: true, italic: false,
                    });
                    g.draw_text(x + card_w - pad - count_w, y + 15.0, &count, gpu::DrawOpts {
                        font_size: 12.0, color: theme::with_alpha(theme::text(), 0xB0), bold: false, italic: false,
                    });
                }
                let show_retry = failed && card_h >= 120.0;
                let bar_y = if show_retry { layout.retry.1 - 10.0 } else { y + card_h - 18.0 };
                for (i, line) in lines.iter().enumerate() {
                    let line_y = y + 40.0 + i as f32 * 17.0;
                    if line_y + 14.0 > bar_y - 6.0 { break; }
                    g.draw_text(x + pad, line_y, line, gpu::DrawOpts {
                        font_size: 12.0, color: theme::with_alpha(theme::text(), 0xB0), bold: false, italic: false,
                    });
                }
                let fraction = if total == 0 { 0.0 } else { ready as f32 / total as f32 };
                if card_h >= 24.0 {
                    g.rect(x + pad, bar_y, width, 5.0, theme::surface());
                    g.rect(x + pad, bar_y, width * fraction.clamp(0.0, 1.0), 5.0, theme::text());
                }
                if show_retry {
                    let rect = layout.retry;
                    let (mx, my) = self.cursor_px;
                    let hover = mx >= rect.0 && mx <= rect.0 + rect.2 && my >= rect.1 && my <= rect.1 + rect.3;
                    g.hover_pointer |= hover;
                    panel_rect_outlined(g, rect.0, rect.1, rect.2, rect.3, theme::radius_md(), theme::raised_on(theme::surface(), hover));
                    let label = crate::info::fit_text(g, "다시 시도", (rect.2 - 16.0).max(1.0), 13.0, true);
                    let tw = g.measure_chrome_text(&label, 13.0, true);
                    g.draw_text(rect.0 + (rect.2 - tw) / 2.0, rect.1 + (rect.3 - 13.0) / 2.0, &label, gpu::DrawOpts {
                        font_size: 13.0, color: theme::text(), bold: true, italic: false,
                    });
                }
                restore_retry = show_retry.then_some(layout.retry);
                restore_toast = Some(layout.card);
            }
            self.restore_retry_rect = restore_retry;
            self.restore_toast_rect = restore_toast;
            // 다른 기기 칸에 올리는 파일.
            if let (Some(view), Some(slot)) = (upload_view, upload_slot) {
                crate::remote_drop::paint_card(g, &view, card_win_w, slot);
            }
            // 새 버전 알림 — 창 위쪽 가운데. 사람이 눌러야 할 때만 선다(`update_card::notice_content`).
            let notice = self.update_card.stage.as_ref().and_then(|stage| crate::update_card::notice_content(
                stage, &self.update_card.facts(), crate::update_card::asked(), crate::update_card::dismissed(stage),
            ));
            self.update_card.card = None;
            self.update_card.hits.clear();
            // 맥은 AppKit 부품으로 얹는다(`macos_ui::notice`) — 누름도 그 부품이 받는다.
            #[cfg(target_os = "macos")]
            if let Some(window) = self.window.clone() {
                let spot = self.pane_options.notice_spot;
                let (x, y, w, h) = crate::macos_ui::notice::slot((card_win_w, win_px.1 / scale), crate::layout_top(), spot);
                let zoom = f64::from(self.ui_zoom);
                let slot = crate::macos_ui::host::view_rect(f64::from(x) * zoom, f64::from(y) * zoom, f64::from(w) * zoom, f64::from(h) * zoom);
                crate::macos_ui::notice::sync(&window, self.general.icon, notice.as_ref(), slot, spot.bottom);
            }
            #[cfg(not(target_os = "macos"))]
            let now = std::time::Instant::now();
            #[cfg(not(target_os = "macos"))]
            if crate::update_card::notice_update(notice, now) {
                if let Some((rect, hits)) = crate::update_card::paint_notice(g, card_win_w, crate::layout_top(), self.general.icon, self.cursor_px, now) {
                    // 걷히는 중인 알림은 누름을 받지 않는다 — 그 아래 칸을 누른 것이다.
                    self.update_card.card = (!hits.is_empty()).then_some(rect);
                    self.update_card.hits = hits;
                }
            }
            g.end_layer();
            g.begin_layer(crate::layer::Layer::Modal as u8);
            // 계정 전환 확인 — 인라인 웹에서 누른 것은 웹이 그리므로 메인 몫만 본다.
            if let Some(p) = self.account_switch_confirm.as_ref().filter(|_| !cfg!(target_os = "macos")) {
                if p.surface == crate::session::ConfirmSurface::Main {
                    account_confirm_hits = paint_account_switch_confirm(
                        g,
                        (win_px.0 / scale, win_px.1 / scale),
                        self.cursor_px,
                        p,
                    );
                }
            }
            // 학생 교체 확인 — 계정 카드와 같은 층. 둘이 동시에 뜰 일은 없다(둘 다
            // 모든 클릭을 삼키는 모달이라 하나가 떠 있으면 다른 진입점이 안 열린다).
            if let Some(p) = self.character_swap_confirm.as_ref().filter(|_| !cfg!(target_os = "macos")) {
                swap_confirm_hits = paint_character_swap_confirm(
                    g,
                    (win_px.0 / scale, win_px.1 / scale),
                    self.cursor_px,
                    p,
                );
            }
            if let Some(p) = self.move_confirm.as_ref().filter(|_| !cfg!(target_os = "macos")) {
                use crate::drag_transfer::MoveBtn;
                // Enter 는 취소다 — 포커스 테도 「취소」에 둔다.
                move_confirm_hits = confirm_lines_card(
                    g,
                    (win_px.0 / scale, win_px.1 / scale),
                    self.cursor_px,
                    &p.title,
                    &p.lines,
                    &[
                        Button { label: "옮기기", action: MoveBtn::Move, face: MoveBtn::Move.face() },
                        Button { label: "취소", action: MoveBtn::Cancel, face: MoveBtn::Cancel.face() },
                    ],
                    MoveBtn::Cancel,
                );
            }
            g.end_layer();
            g.begin_layer(crate::layer::Layer::Drag as u8);
            // File-tree drag ghost — a small pill trailing the cursor with the
            // dragged item's name, drawn last so it floats over everything.
            if let Some(drag) = self.file_tree.drag.as_ref() {
                if drag.active {
                    let name = drag
                        .path
                        .file_name()
                        .map(|n| nfc_hangul(&n.to_string_lossy()))
                        .unwrap_or_default();
                    let is_dir = self
                        .file_tree
                        .nodes
                        .iter()
                        .find(|n| n.path == drag.path)
                        .map(|n| n.is_dir)
                        .unwrap_or(false);
                    let (cx, cy) = self.cursor_px;
                    let gf = 12.0_f32;
                    let tw = g.measure_chrome_text(&name, gf, false);
                    let pill_w = 18.0 + tw + 16.0;
                    let pill_h = 22.0_f32;
                    let gx = cx + 12.0;
                    let gy = cy + 10.0;
                    round_rect(
                        g,
                        gx,
                        gy,
                        pill_w,
                        pill_h,
                        theme::radius_sm(),
                        theme::accent(),
                    );
                    round_rect(
                        g,
                        gx + 1.0,
                        gy + 1.0,
                        pill_w - 2.0,
                        pill_h - 2.0,
                        theme::radius_sm() - 1.0,
                        theme::with_alpha(theme::surface_active(), 0xF5),
                    );
                    g.queue_icon(
                        if is_dir { "folder" } else { "file" },
                        gx + 6.0,
                        gy + (pill_h - 14.0) / 2.0,
                        14.0,
                        theme::text(),
                    );
                    g.draw_text(
                        gx + 24.0,
                        gy + (pill_h - gf) / 2.0,
                        &name,
                        gpu::DrawOpts {
                            font_size: gf,
                            color: theme::text(),
                            bold: false,
                            italic: false,
                        },
                    );
                }
            }
            // 손에 든 탭 — 칸을 잡아도 그 칸의 지금 탭이 들려 커서를 따라온다(잡혔다는 느낌, 2026-08 「마우스가 안
            // 따라오는 느낌」). 놓일 자리가 있으면 거기 앉는다 — 띠에서는 벌어진 틈에, 칸 옆이면 갈라진 칸 머리에.
            // 띠 위에서 커서를 따라가게 두면 틈은 끝에 벌어지고 알약은 옆 탭을 덮었다.
            if let Some(carry) = carried.as_ref().or(self.drag_carry.as_ref()) {
                let (cx, cy) = self.cursor_px;
                let grab = self.tab_drag.as_ref().filter(|d| d.active).map_or((-12.0, -6.0), |d| d.grab);
                let at = match (&landing, strip_gap) {
                    (Some(Landing::Split(..)), _) => None,
                    (Some(Landing::Strip(..) | Landing::Merge(_)), Some((gx, hy))) => Some((gx, hy + 4.0, false)),
                    _ => Some((cx - grab.0, cy - grab.1 + 4.0, true)),
                };
                if let Some((x, y, lifted)) = at {
                    draw_carried_tab(g, carry, x, y, lifted, chrome_font, theme::ICON_SIZE);
                }
            }
            g.end_layer();
            weather_spots = std::mem::take(&mut g.weather_spots);
            if self.image_preview.owns(preview_window_id) || self.media_preview.owns(preview_window_id) {
                g.icon_tooltips.begin_frame();
            }
            g.begin_layer(crate::layer::Layer::Window as u8);
            self.image_preview.paint(preview_window_id, g, (win_px.0 / scale, win_px.1 / scale), self.cursor_px);
            self.media_preview.paint(preview_window_id, g, (win_px.0 / scale, win_px.1 / scale), self.cursor_px);
            g.end_layer();
            let cursor = self.cursor_px;
            let modal = self.confirm_close.is_some()
                || self.character_swap_confirm.is_some() || self.move_confirm.is_some()
                || self.account_switch_confirm.as_ref().is_some_and(|p| p.surface == crate::session::ConfirmSurface::Main);
            let menu = menu_open || self.account_menu
                || self.info.machine_menu.is_some() || self.info.pane_menu.is_some()
                || self.sidebar_menu.is_some() || self.info.navigation.room_menu.is_some()
                || self.file_tree.ctx_menu.is_some() || self.git.panel_menu_open();
            if modal && !cfg!(target_os = "macos") {
                g.begin_layer(crate::layer::Layer::Tooltip as u8);
                Self::paint_icon_tooltip(g, cursor, (win_px.0 / scale, win_px.1 / scale));
                g.end_layer();
            } else if modal || menu || self.update_card.covers(cursor)
                || self.restore_toast_rect.is_some_and(|(x, y, w, h)| cursor.0 >= x && cursor.0 < x + w && cursor.1 >= y && cursor.1 < y + h)
                || self.file_tree.drag.as_ref().is_some_and(|drag| drag.active) || drag_source.is_some()
            {
                g.icon_tooltips.begin_frame();
                g.icon_tooltips.dismiss();
            } else {
                let win_w = win_px.0 / scale;
                let win_h = win_px.1 / scale;
                g.begin_layer(crate::layer::Layer::Tooltip as u8);
                if !Self::paint_icon_tooltip(g, cursor, (win_w, win_h)) && self.statusbar.popover.is_none()
                    && self.restore_prompt.is_none() && onboarding_snapshot.is_none() && !self.git.commit_modal_open
                    && !self.image_preview.owns(preview_window_id) && !self.media_preview.owns(preview_window_id)
                {
                    let disk_tip = self.disk_warning.card.zip(disk_card.as_ref())
                        .filter(|((x, y, w, h), _)| sb_cursor.0 >= *x && sb_cursor.0 < x + w && sb_cursor.1 >= *y && sb_cursor.1 < y + h)
                        .map(|((x, y, _, _), card)| (x, y, card.tip.clone()));
                    let tip = disk_tip.or(tray_tip).or(sb_tips.0).or(info_tip).or_else(|| {
                        (!self.tabs_on_top && tab_strip_w > 0.0 && sb_cursor.0 >= tab_strip_x && sb_cursor.0 < tab_strip_x + tab_strip_w)
                            .then(|| crate::sidebar_navigation::hover_history(&self.info, sb_cursor))
                            .flatten()
                            .map(|text| (sb_cursor.0, sb_cursor.1, text))
                    });
                    if let Some((x, y, text)) = tip {
                        #[cfg(target_os = "macos")]
                        {
                            let _ = (x, y);
                            g.icon_tooltips.offer_hover(cursor, text);
                        }
                        #[cfg(not(target_os = "macos"))]
                        Self::draw_hover_tip(g, &text, x, y, win_w, win_h);
                    }
                }
                g.end_layer();
            }
            let remote = std::mem::take(&mut g.remote_indicators);
            let weather_frame = self.weather_frame(
                scale,
                [win_px.0 / scale, win_px.1 / scale],
                &footer_slots,
                &tab_heads,
                &weather_rows,
                &remote,
                weather_focus.as_deref(),
                weather_guard,
            );
            let cut = self.theme_fx_cut(scale);
            let g = self.gpu.as_mut().unwrap();
            g.reveal_cut = cut;
            if weather_frame.is_none() {
                g.weather = None;
            }
            g.weather_frame = weather_frame;
            crate::turn_probe::frame_mark(2);
            if let Err(e) = g.render(&slot_views, scale, time_secs, true) {
                eprintln!("[gpu] render error: {e:?}");
            }
            if let Some(fx) = self.theme_fx.as_mut().filter(|fx| fx.start.is_none()) {
                fx.start = Some(Instant::now());
            }
            crate::turn_probe::frame_mark(3);
            crate::turn_probe::frame_end();
        }
        self.aux.capsule_hits = capsule_hits;
        self.weather_take_spots(weather_spots);
        let settings_scrolled = settings_paint.and_then(|output| self.with_onboarding_panel(|app| app.finish_native_settings_paint(output))).unwrap_or(false);
        if let Some(p) = self.account_switch_confirm.as_mut() {
            if !account_confirm_hits.is_empty() {
                p.rects = account_confirm_hits;
            }
        }
        if let Some(p) = self.character_swap_confirm.as_mut() {
            if !swap_confirm_hits.is_empty() {
                p.rects = swap_confirm_hits;
            }
        }
        if let Some(p) = self.move_confirm.as_mut() {
            if !move_confirm_hits.is_empty() {
                p.rects = move_confirm_hits;
            }
        }
        self.confirm_btn_rects = confirm_btn_hits;
        self.restore_btn_rects = restore_btn_hits;
        // 칸을 갈라 보이는 동안은 띠 자리를 지난 장면 것으로 둔다 — 비켜 선 띠가 커서 밑으로 오면 놓일 자리가
        // 띠로 바뀌고, 갈라짐이 걷혀 띠가 돌아가면 다시 칸 옆이 되어 깜빡인다.
        if !matches!(landing, Some(Landing::Split(..))) {
            self.pane_tab_rects = tab_hits;
        }
        if drag_source.is_some() {
            if let Some(carry) = carried {
                self.drag_carry = Some(carry);
            }
        }
        self.pane_tab_close_rects = tab_close_hits;
        self.pane_restart_chip_rects = restart_chip_hits;
        self.mirror_badge_rects = mirror_badge_hits;
        self.pane_plus_rects = plus_hits;
        self.pane_tab_more_rects = more_hits;
        // Tab-windowing write-back: clamped first + fit count for the wheel
        // handler, and this frame's active tab for the next reveal check.
        // No dirty flip — this must not schedule another frame.
        if let Ok(mut ws) = self.ws.lock() {
            for (id, first, vis, act) in &pane_tab_windowing {
                if let Some(p) = ws.panes.get_mut(id) {
                    p.tab_first = *first;
                    p.tab_vis = *vis;
                    p.tab_last_active = *act;
                }
            }
        }
        self.image_btn_rects = image_btn_hits;
        self.pane_action_hits = pane_action_hits;
        // body_rects collected per pane in case future overlays need them.
        let _ = body_rects;
        // Damage flags get cleared here (parity with sugarloaf path
        // below) so successive frames short-circuit on idle.
        if let Ok(mut ws) = self.ws.lock() {
            for pane in ws.panes.values_mut() {
                pane.dirty = false;
            }
        }
        self.chrome_dirty = settings_scrolled;
        // A bake that found no room during this frame left blank cells behind.
        // The repack happens at the top of the next frame — but an idle app
        // paints no next frame, so the blanks would just sit there. Ask for it.
        if self
            .gpu
            .as_ref()
            .is_some_and(|g| g.atlas_needs_another_frame())
        {
            self.chrome_dirty = true;
            if let Some(w) = self.window.as_ref() {
                w.request_redraw();
            }
        }
    }

    /// Find/replace bar, floated over the top-right of a raw editor's body box
    /// (`x`/`y`/`w`). Returns its clickable rects in logical px.
    ///
    /// 호버 툴팁 — 마우스 아래에 뜨는 작은 상자. rust-analyzer 는 타입에 문서
    /// 전체를 붙여 주기도 해서 가로·세로 둘 다 자른다: 화면 절반을 덮는 툴팁은
    /// 정보가 아니라 방해다.
    /// `[Image #N]` 글자 옆에 그 그림의 썸네일을 띄운다.
    ///
    /// 텍스처 키는 픽셀 버퍼의 주소라, 툴팁이 다른 그림으로 바뀌면 키도 바뀐다 —
    /// 앞 키를 놓지 않으면 호버할 때마다 GPU 메모리가 는다. 그래서 툴팁이 없는
    /// 프레임(`tip` = `None`)에도 불러 정리할 기회를 준다.
    fn paint_image_tip(
        g: &mut gpu::GpuRenderer,
        tip: Option<((Arc<Vec<u8>>, u32, u32), (f32, f32, f32, f32))>,
        win_w: f32,
        span: (f32, f32),
    ) {
        thread_local! {
            static LAST_KEY: std::cell::RefCell<Option<String>> =
                const { std::cell::RefCell::new(None) };
        }
        let Some(((rgba, iw, ih), (ax, ay, _aw, ah))) = tip else {
            LAST_KEY.with(|l| {
                if let Some(old) = l.borrow_mut().take() {
                    g.drop_image(&old);
                }
            });
            return;
        };
        if iw == 0 || ih == 0 {
            return;
        }
        let key = format!("imgtip:{:x}:{}", Arc::as_ptr(&rgba) as usize, rgba.len());
        LAST_KEY.with(|l| {
            let mut l = l.borrow_mut();
            if l.as_deref() != Some(key.as_str()) {
                if let Some(old) = l.take() {
                    g.drop_image(&old);
                }
                g.upload_image(&key, &rgba, iw, ih);
                *l = Some(key.clone());
            }
        });
        // 액자. 확대는 하지 않는다 — 작은 그림을 늘리면 흐려지기만 한다.
        const MAX_W: f32 = 320.0;
        const PAD: f32 = 5.0;
        // 글자 바로 아래가 기본 — 그 위는 방금 읽은 프롬프트라 덮으면 안 된다.
        // 아래가 모자라면 더 넓은 쪽으로 가서 그 자리에 맞게 줄인다(뒷판 5 포함). 양쪽 다
        // 모자랄 때 위로 뒤집기만 하면 글자를 덮었다. 오른쪽으로 넘치면 왼쪽으로 민다.
        let cap = ((span.1 - span.0) * 0.5).max(120.0);
        let fit = |room: f32| (MAX_W / iw as f32).min(cap.min(room) / ih as f32).min(1.0);
        let below = span.1 - (ay + ah + 6.0) - 5.0 - PAD * 2.0;
        let above = ay - 6.0 - span.0 - PAD * 2.0;
        let down = fit(f32::MAX) * ih as f32 <= below || below >= above;
        let s = fit(if down { below } else { above }.max(1.0));
        let (dw, dh) = (iw as f32 * s, ih as f32 * s);
        let (w, h) = (dw + PAD * 2.0, dh + PAD * 2.0);
        let x = ax.min(win_w - w - 4.0).max(4.0);
        let y = if down { ay + ah + 6.0 } else { ay - 6.0 - h };
        let r = theme::radius_sm();
        // 뒷판을 한 겹 넓게 깔아 터미널 글자 위에서 액자가 떠 보이게 한다 —
        // 이 렌더러엔 그림자가 없다.
        g.round_rect_fill(
            x - 2.0,
            y - 1.0,
            w + 4.0,
            h + 5.0,
            r + 2.0,
            theme::with_alpha(theme::bg(), 0x66),
        );
        g.round_rect_fill(x, y, w, h, r, theme::surface());
        let edge = theme::border();
        g.rect(x, y, w, 1.0, edge);
        g.rect(x, y + h - 1.0, w, 1.0, edge);
        g.rect(x, y, 1.0, h, edge);
        g.rect(x + w - 1.0, y, 1.0, h, edge);
        // icon 패스라 방금 깐 액자 위에 온다.
        g.queue_image_above(&key, x + PAD, y + PAD, dw, dh);
    }

    /// 맥에서는 그리지 않는다 — 모은 자리를 창을 그린 뒤 시스템 툴팁으로 건다(`macos_ui::tooltip::sync`).
    #[cfg(target_os = "macos")]
    pub(crate) fn paint_icon_tooltip(g: &mut gpu::GpuRenderer, cursor: (f32, f32), _viewport: (f32, f32)) -> bool {
        g.icon_tooltips.hit(cursor)
    }

    #[cfg(not(target_os = "macos"))]
    pub(crate) fn paint_icon_tooltip(g: &mut gpu::GpuRenderer, cursor: (f32, f32), viewport: (f32, f32)) -> bool {
        let now = Instant::now();
        g.icon_tooltips.pointer_changed(cursor, now);
        g.icon_tooltips.advance(now);
        if let Some(((x, y, w, h), tip)) = g.icon_tooltips.visible() {
            Self::draw_hover_tip(g, &tip.text(), x + w / 2.0, y + h / 2.0, viewport.0, viewport.1);
        }
        g.icon_tooltips.hit(cursor)
    }

    fn draw_hover_tip(
        g: &mut gpu::GpuRenderer,
        text: &str,
        mx: f32,
        my: f32,
        win_w: f32,
        win_h: f32,
    ) {
        const MAX_LINES: usize = 10;
        const PAD: f32 = 7.0;
        let (_, lh0) = g.raw_editor_metrics();
        let size = lh0 / 1.25 * 0.92;
        let lh = size * 1.35;
        let max_w = (win_w - PAD * 2.0 - 8.0).min(600.0);
        let max_lines = (((win_h - PAD * 2.0 - 8.0) / lh).floor().max(0.0) as usize).min(MAX_LINES);
        if max_lines == 0 || max_w < g.measure_pen_run("…", size, false, false) {
            return;
        }
        let mut lines = Vec::new();
        let mut line = String::new();
        let mut truncated = false;
        for ch in text.trim().chars() {
            let next = format!("{line}{ch}");
            if ch == '\n' || (!line.is_empty() && g.measure_pen_run(&next, size, false, false) > max_w) {
                lines.push(std::mem::take(&mut line));
                if lines.len() == max_lines {
                    truncated = true;
                    break;
                }
            }
            if ch != '\n' { line.push(ch); }
        }
        if !line.is_empty() { lines.push(line); }
        if truncated {
            if let Some(last) = lines.last_mut() {
                while !last.is_empty() && g.measure_pen_run(&format!("{last}…"), size, false, false) > max_w {
                    last.pop();
                }
                last.push('…');
            }
        }
        if lines.is_empty() {
            return;
        }
        let tw = lines
            .iter()
            .map(|l| g.measure_pen_run(l, size, false, false))
            .fold(0.0f32, f32::max);
        let w = tw.min(max_w) + PAD * 2.0;
        let h = lines.len() as f32 * lh + PAD * 2.0;
        let (x, y) = crate::icon_tooltip::position((mx, my), (w, h), (win_w, win_h));
        g.rect(x, y, w, h, theme::surface());
        let edge = theme::border();
        g.rect(x, y, w, 1.0, edge);
        g.rect(x, y + h - 1.0, w, 1.0, edge);
        g.rect(x, y, 1.0, h, edge);
        g.rect(x + w - 1.0, y, 1.0, h, edge);
        g.push_clip(x + PAD, y + PAD, w - PAD * 2.0, h - PAD * 2.0);
        for (i, l) in lines.iter().enumerate() {
            g.draw_text(
                x + PAD,
                y + PAD + i as f32 * lh,
                l,
                gpu::DrawOpts {
                    font_size: size,
                    color: theme::text(),
                    bold: false,
                    italic: false,
                },
            );
        }
        g.pop_clip();
    }

    /// It overlays rather than pushing the text down, so opening it never
    /// reflows what you were reading — the same reason VS Code floats its own.
    pub(crate) fn draw_find_bar(
        g: &mut gpu::GpuRenderer,
        f: &FindState,
        x: f32,
        y: f32,
        w: f32,
        preedit: &str,
        caret_on: bool,
        cursor: (f32, f32),
    ) -> Vec<(FindBtn, (f32, f32, f32, f32))> {
        Self::draw_find_bar_with_options(g, f, x, y, w, preedit, caret_on, cursor, true, false)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_find_bar_with_options(
        g: &mut gpu::GpuRenderer,
        f: &FindState,
        x: f32,
        y: f32,
        w: f32,
        preedit: &str,
        caret_on: bool,
        cursor: (f32, f32),
        allow_replace: bool,
        polished_group: bool,
    ) -> Vec<(FindBtn, (f32, f32, f32, f32))> {
        const PAD: f32 = 8.0;
        const ROW: f32 = 26.0;
        const BTN: f32 = 24.0;
        const COUNT_W: f32 = 58.0;
        const TOGGLE_W: f32 = 16.0;
        const FS: f32 = 12.0;
        let mut hits = Vec::new();

        let toggle_slot = if allow_replace { TOGGLE_W + 6.0 } else { 0.0 };
        let nav_gap = if polished_group { 4.0 } else { 0.0 };
        let nav_w = BTN * 3.0 + nav_gap * 2.0;
        let fixed_w = PAD * 2.0 + toggle_slot + COUNT_W + 6.0 + nav_w;
        let field_w = ((w - 20.0).max(1.0) - fixed_w).clamp(72.0, 190.0);
        let bar_w = fixed_w + field_w;
        let rows = if allow_replace && f.replacing { 2.0 } else { 1.0 };
        let bar_h = PAD + ROW * rows + (rows - 1.0) * 4.0 + PAD;
        let x0 = (x + w - bar_w - 10.0).max(x + 4.0);
        let y0 = y + 6.0;
        // 얇은 테두리는 바깥에 한 겹 더 그려서 낸다 — 편집기 본문 위에 뜨는
        // 물건이라 경계가 없으면 글자에 파묻힌다.
        round_rect(
            g,
            x0 - 1.0,
            y0 - 1.0,
            bar_w + 2.0,
            bar_h + 2.0,
            theme::radius_md() + 1.0,
            theme::border(),
        );
        round_rect(
            g,
            x0,
            y0,
            bar_w,
            bar_h,
            theme::radius_md(),
            theme::surface(),
        );

        let text_baseline = |row_y: f32| row_y + (ROW - FS) * 0.5 - 1.0;
        g.icon_tooltips.cover((x0, y0, bar_w, bar_h));
        let row1 = y0 + PAD;

        let hot = |r: (f32, f32, f32, f32)| {
            cursor.0 >= r.0 && cursor.0 <= r.0 + r.2 && cursor.1 >= r.1 && cursor.1 <= r.1 + r.3
        };

        // 바꾸기 행 펼침/접기.
        if allow_replace {
            let tg = (x0 + PAD, row1 + (ROW - TOGGLE_W) * 0.5, TOGGLE_W, TOGGLE_W);
            let tg_hit = (tg.0 - 2.0, row1, TOGGLE_W + 4.0, ROW);
            let tg_hov = hot(tg_hit);
            if tg_hov {
                hover_rect(
                    g,
                    tg_hit.0,
                    tg_hit.1,
                    tg_hit.2,
                    tg_hit.3,
                    theme::radius_sm(),
                );
            }
            g.queue_icon(
                if f.replacing {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                tg.0,
                tg.1,
                TOGGLE_W,
                if tg_hov {
                    theme::text()
                } else {
                    theme::text_dim()
                },
            );
            g.icon_tip(tg_hit, Tip::name(if f.replacing { "바꾸기 접기" } else { "바꾸기 펼치기" }));
            hits.push((FindBtn::ToggleReplace, tg_hit));
        }

        // 입력칸 하나를 그린다. 넘치는 글자는 왼쪽으로 밀어 끝(캐럿 쪽)을
        // 보여 준다 — 앞머리만 남으면 지금 뭘 치고 있는지 안 보인다.
        let field_x = x0 + PAD + toggle_slot;
        let field = |g: &mut gpu::GpuRenderer,
                     row_y: f32,
                     width: f32,
                     text: &str,
                     placeholder: &str,
                     focused: bool,
                     pe: &str| {
            round_rect(
                g,
                field_x,
                row_y,
                width,
                ROW,
                theme::radius_sm(),
                theme::bg(),
            );
            if focused {
                round_rect(
                    g,
                    field_x,
                    row_y,
                    width,
                    ROW,
                    theme::radius_sm(),
                    theme::with_alpha(theme::accent(), 0x22),
                );
            }
            let inner_l = field_x + 7.0;
            let inner_r = field_x + width - 7.0;
            let by = text_baseline(row_y);
            if text.is_empty() && pe.is_empty() {
                g.draw_text(
                    inner_l,
                    by,
                    placeholder,
                    gpu::DrawOpts {
                        font_size: FS,
                        color: theme::text_mute(),
                        bold: false,
                        italic: false,
                    },
                );
                if focused && caret_on {
                    g.rect(inner_l, row_y + 5.0, 1.5, ROW - 10.0, theme::accent());
                }
                return;
            }
            let tw = g.measure_chrome_text(text, FS, false)
                + if pe.is_empty() {
                    0.0
                } else {
                    g.measure_chrome_text(pe, FS, false)
                };
            let shift = (tw - (inner_r - inner_l)).max(0.0);
            let mut pen = g.draw_text_clipped(
                inner_l - shift,
                by,
                text,
                gpu::DrawOpts {
                    font_size: FS,
                    color: theme::text(),
                    bold: false,
                    italic: false,
                },
                inner_l,
                inner_r,
            );
            if !pe.is_empty() {
                let pw = g.measure_chrome_text(pe, FS, false);
                pen = g.draw_text_clipped(
                    pen,
                    by,
                    pe,
                    gpu::DrawOpts {
                        font_size: FS,
                        color: theme::text(),
                        bold: false,
                        italic: false,
                    },
                    inner_l,
                    inner_r,
                );
                g.rect(pen - pw, row_y + ROW - 6.0, pw, 1.5, theme::accent());
            }
            if focused && caret_on && pen <= inner_r {
                g.rect(pen + 1.0, row_y + 5.0, 1.5, ROW - 10.0, theme::accent());
            }
        };

        field(
            g,
            row1,
            field_w,
            &f.query,
            "찾기",
            !f.focus_replace,
            preedit,
        );

        // n/m — 검색어가 있는데 0건이면 빨갛게. 빈 검색어는 아무 말도 안 한다.
        let count = if f.query.is_empty() {
            String::new()
        } else if f.hits.is_empty() {
            "결과 없음".to_string()
        } else {
            format!("{}/{}", f.idx + 1, f.hits.len())
        };
        if !count.is_empty() {
            let col = if f.hits.is_empty() {
                theme::danger()
            } else {
                theme::text_dim()
            };
            let cw = g.measure_chrome_text(&count, FS, false);
            let count_x = if polished_group {
                field_x + field_w + (COUNT_W - cw) * 0.5
            } else {
                field_x + field_w + COUNT_W - 8.0 - cw
            };
            g.draw_text(
                count_x,
                text_baseline(row1),
                &count,
                gpu::DrawOpts {
                    font_size: FS,
                    color: col,
                    bold: false,
                    italic: false,
                },
            );
        }

        let btn_x = field_x + field_w + COUNT_W + 6.0;
        for (i, (icon, btn)) in [
            ("chevron-up", FindBtn::Prev),
            ("chevron-down", FindBtn::Next),
            ("x", FindBtn::Close),
        ]
        .into_iter()
        .enumerate()
        {
            let bx = btn_x + (BTN + nav_gap) * i as f32;
            let dim = f.hits.is_empty() && btn != FindBtn::Close;
            let hov = hot((bx, row1, BTN, ROW));
            if hov {
                hover_rect(g, bx, row1, BTN, ROW, theme::radius_sm());
            }
            g.queue_icon(
                icon,
                bx + (BTN - 14.0) * 0.5,
                row1 + (ROW - 14.0) * 0.5,
                14.0,
                match (hov, dim) {
                    (true, _) => theme::text(),
                    (_, true) => theme::text_mute(),
                    _ => theme::text_dim(),
                },
            );
            let tip = match btn {
                FindBtn::Prev => Tip::shortcut("이전 검색 결과", Shortcut::PreviousMatch),
                FindBtn::Next if f.focus_replace => Tip::name("다음 검색 결과"),
                FindBtn::Next => Tip::shortcut("다음 검색 결과", Shortcut::Named(Shortcut::FIND_STEP)),
                _ => Tip::shortcut("찾기 닫기", Shortcut::Named(Shortcut::ESCAPE)),
            };
            g.icon_tip((bx, row1, BTN, ROW), tip);
            hits.push((btn, (bx, row1, BTN, ROW)));
        }

        if allow_replace && f.replacing {
            let row2 = row1 + ROW + 4.0;
            field(g, row2, field_w, &f.replace, "바꾸기", f.focus_replace, "");
            let mut lx = field_x + field_w + 6.0;
            for (label, btn) in [
                ("바꾸기", FindBtn::ReplaceOne),
                ("전부", FindBtn::ReplaceAll),
            ] {
                let lw = g.measure_chrome_text(label, FS, false) + 14.0;
                let hov = hot((lx, row2, lw, ROW));
                if hov {
                    g.hover_pointer = true;
                }
                round_rect(
                    g,
                    lx,
                    row2 + 2.0,
                    lw,
                    ROW - 4.0,
                    theme::radius_sm(),
                    if hov {
                        theme::surface_active()
                    } else {
                        theme::surface_hover()
                    },
                );
                g.draw_text(
                    lx + 7.0,
                    text_baseline(row2),
                    label,
                    gpu::DrawOpts {
                        font_size: FS,
                        color: if hov {
                            theme::text()
                        } else {
                            theme::text_dim()
                        },
                        bold: false,
                        italic: false,
                    },
                );
                hits.push((btn, (lx, row2, lw, ROW)));
                lx += lw + 5.0;
            }
        }
        hits
    }

    /// PTY 출력·redraw 요청처럼 몰려오는 자리의 그리기. 직전 그림이 한 주기 안이면 이번 것을
    /// 주기 끝으로 미뤄 한 장으로 합친다(`frame_pace`). 사람이 한 동작 뒤의 그림·캡처·하네스는
    /// `render_frame` 을 그대로 불러 미루지 않는다.
    pub(crate) fn render_frame_paced(&mut self) {
        if let (Some(w), Some(g)) = (self.window.as_ref(), self.gpu.as_ref()) {
            let size = w.inner_size();
            // 크기가 바뀐 그림은 미루지 않는다 — 창을 끄는 동안엔 그 자리에서 그려야 늘어난
            // 옛 그림이 안 비친다. 캡처가 걸린 그림도 그 순간의 화면이어야 한다.
            if g.surface_size() == (size.width, size.height)
                && g.capture_next.is_none()
                && crate::frame_pace::hold(w, &self.proxy, self.presence(w))
            {
                return;
            }
        }
        self.render_frame();
    }

    /// 사람이 카사텀 앞에 있나 — 손 뗀 배경 애니를 얼마나 촘촘히 그릴지(`frame_pace::Presence`).
    fn presence(&self, w: &winit::window::Window) -> crate::frame_pace::Presence {
        use crate::frame_pace::Presence;
        if self.window_occluded || w.is_minimized() == Some(true) {
            return Presence::Hidden;
        }
        // 맥은 앱 단위로 본다 — 붙은 웹 칸·별도창·설정 창 어느 것이 앞이어도 카사텀 앞이다.
        #[cfg(target_os = "macos")]
        let here = objc2::MainThreadMarker::new()
            .is_none_or(|mtm| objc2_app_kit::NSApplication::sharedApplication(mtm).isActive());
        #[cfg(not(target_os = "macos"))]
        let here = w.has_focus()
            || self.aux.terminals.iter().any(|t| t.window.has_focus())
            || self.aux.windows.iter().any(|d| d.window.has_focus())
            || self.settings_window_focused();
        if here { Presence::Here } else { Presence::Away }
    }

    pub(crate) fn render_frame(&mut self) {
        // 유휴인데 프레임이 나가는지를 **숫자로** 본다(`KASATERM_PUMP_DEBUG=1`).
        // 펌프 사유는 그 옆 계측이 찍지만, 사유가 참인 것과 실제로 몇 장이
        // 나가는지는 다른 얘기다 — 최적화 전후를 견주려면 장수가 필요하다.
        if crate::info::pump_debug() {
            thread_local! {
                static FPS: std::cell::RefCell<(u32, Option<std::time::Instant>)> =
                    const { std::cell::RefCell::new((0, None)) };
            }
            FPS.with(|c| {
                let mut c = c.borrow_mut();
                c.0 += 1;
                let at = c.1.get_or_insert_with(std::time::Instant::now);
                if at.elapsed() >= std::time::Duration::from_secs(1) {
                    eprintln!("[fps] {}", c.0);
                    *c = (0, Some(std::time::Instant::now()));
                }
            });
        }
        let now = std::time::Instant::now();
        self.info.navigation.glide.frame(now, crate::motion::still());
        self.info.navigation.glide.hold(self.sidebar_resize.is_some() || self.info.navigation.room_cards.resizing());
        self.settle_sidebar_slide(now);
        self.settle_pane_motion(now);
        self.probe_pane_labels();
        if self.tmux.is_none() && self.sync_split_headers() {
            let (cols, rows) = self.window_cells();
            self.resize_backend(cols, rows);
            self.chrome_dirty = true;
        }
        // commit_overlay's job ends the moment the echo lands and moves
        // the cursor. Retire it permanently then — otherwise erasing
        // back to the commit position re-satisfies `cursor == stored`
        // and the stale "안" reappears.
        if let Some((before, owner)) = self
            .commit_overlay
            .as_ref()
            .map(|(_, b, owner)| (*b, owner.clone()))
        {
            let active_surface = self.target_surface();
            let cur = self.ws.lock().ok().and_then(|ws| {
                ws.active_pane.clone().and_then(|id| {
                    ws.panes
                        .get(&id)
                        .and_then(|p| p.term())
                        .map(|t| (t.cursor_row, t.cursor_col))
                })
            });
            if active_surface.as_deref() != Some(owner.as_str()) || cur != Some(before) {
                self.commit_overlay = None;
            }
        }
        // 먼저 그린 거울 글자를 이번 장의 원본 화면과 맞춘다 — 합성보다 먼저여야 메아리가 온 장에 두 번 안 보인다.
        if let Some(surface) = self.target_surface().filter(|id| kasa_remote::remote::is_remote_pane(id)) {
            if let Ok(ws) = self.ws.lock() {
                if let Some(t) = ws.active_pane.as_ref().and_then(|id| ws.panes.get(id)).and_then(|p| p.term()) {
                    crate::echo_predict::reconcile(&surface, (t.cursor_row, t.cursor_col), |r, c| {
                        t.cells.get(r as usize)?.get(c as usize).map(|cell| cell.ch)
                    });
                }
            }
        }
        let t0 = Instant::now();
        let trace = crate::info::profiling();
        let now = Instant::now();
        let blink_on = self.cursor_blink_on(now);
        // Damage gate: skip the GPU pass when nothing changed since
        // the last frame. winit keeps showing the previous swapchain
        // image, so the user sees the same picture without us
        // emitting 10k+ sugarloaf calls. PTY updates flag the per-
        // pane dirty bit; chrome events flag `self.chrome_dirty`;
        // cursor blink phase toggles count separately.
        // 대화 보기는 기록이 새로 오면 그려야 한다 — 격자가 그대로여도 게이트를 연다.
        self.pump_mirror_views();
        self.pump_chat_views();
        self.settle_codex_link();
        let terminal_blink_on = self.terminal_cursor_blink_on(now);
        let blink_changed = blink_on != self.last_blink_on || terminal_blink_on != self.last_terminal_blink_on;
        // 보이는 pane 으로 한정한다 — 안 보이는 방의 pane 이 dirty 여도 그릴 그림이
        // 없는데, 전에는 그 하나가 프레임을 통째로 불렀다. 방마다 claude 를 띄우면
        // 다른 방의 스트리밍이 지금 보는 방의 프레임을 계속 태운다(2026-08-13).
        // `visible_pane_ids` 가 ws 락을 잡으므로 아래 락보다 **먼저** 부른다.
        let visible_panes = self.visible_pane_ids();
        let pty_dirty = self
            .ws
            .lock()
            .unwrap()
            .panes
            .iter()
            .any(|(id, p)| p.dirty && visible_panes.contains(id));
        // A busy pane's header bar sweeps every frame, so it's an animation
        // source too — keep painting while any pane is working.
        //
        // 단 **보이는** pane 만 센다. 그 바는 pane 헤더에 그려지므로 다른 방의 pane 은
        // 아무리 바빠도 화면에 없다. 좁히지 않으면 claude 를 여러 방에 띄운 것만으로
        // 상시 애니메이션 모드가 되어, 유휴여도 30fps 로 9~11ms 프레임을 계속 갈았다.
        // (사이드바에 뜨는 다른 방의 상태 표시는 정적이고, 깜빡이는 것들은
        // `window_alert`·`needs_you` 가 따로 펌프를 건다 — 여기서 좁혀도 안 멈춘다.)
        let bar_animating = self.pane_activity.iter().any(|(id, a)| {
            a.state.is_busy() && visible_panes.contains(id)
        });
        // Split "needs a full chrome+grid rebuild" from "only the working-bar
        // sweep advances". A bar-only frame redraws cached chrome with a fresh
        // GPU time uniform — no clear_chrome, no per-pane grid clone, no draw-
        // list rebuild — so a busy pane no longer pins the CPU at 30fps.
        // 학생 도트 배너(Clawd 자리)가 보이는 동안은 idle 애니가 그림을
        // 바꾼다 — 전용 타이머(handler.rs)가 깨운 redraw 를 여기서
        // 통과시켜야 프레임이 넘어간다.
        let banner_animating = STUDENT_SPRITE_ANIMATING.load(std::sync::atomic::Ordering::Relaxed);
        // 사이드바의 걷는 학생 — 70ms 타이머(handler.rs)가 깨운 redraw 는
        // `chrome_dirty` 를 세우지 않으므로 여기서 직접 통과시켜야 걸음이 넘어간다.
        let walk_animating = STUDENT_WALK_ANIMATING.load(std::sync::atomic::Ordering::Relaxed);
        // ultracode 혜성은 셀 그리드(`composed`) 위에 얹혀 66ms 마다 위상이 바뀐다.
        // 그런데 이 게이트에 그 사유가 없어서, claude 가 idle 이면 통과하는 게 커서
        // blink(530ms) 뿐이었다 — 혜성이 프레임당 2.8셀이 아니라 **22셀씩** 튀어
        // 「흐르는 빛」이 아니라 순간이동으로 보였고, `KASATERM_NOBLINK=1` 이면 아예
        // 멈췄다. 66ms 타이머(handler.rs)가 깨운 redraw 는 `chrome_dirty` 를 세우지
        // 않으므로 여기서 직접 통과시켜야 한다.
        //
        // ⚠️`ULTRA_COMET_ANIMATING` 원자값을 쓰면 안 된다 — 그건 「어느 방에든
        // ultracode pane 이 하나라도 있으면 true」라, 위 `pty_dirty`·`bar_animating`
        // 을 보이는 pane 으로 좁힌 것을 통째로 되돌린다(다른 방의 ultracode 하나가
        // 지금 보는 방을 상시 15fps 로 태운다). 이미 잡아 둔 `visible_panes` 로
        // 좁힌다 — `pane_ultracode` 의 키는 `pane_claude_sid` 의 키(pane/pty id)라
        // `visible_pane_ids()` 와 같은 네임스페이스다(보조 탭도 접혀 들어온다).
        let comet_animating = self
            .pane_ultracode
            .iter()
            .any(|id| visible_panes.contains(id));
        let rebuild = pty_dirty
            || self.gpu.as_ref().is_some_and(|g| g.capture_next.is_some())
            || self.media_preview.active()
            || self.chrome_dirty
            || blink_changed
            || self.terminal_effects.cursor.animating()
            || self.terminal_effects.trail.animating()
            || self.terminal_effects.flash.is_some()
            // 계정 전환 반짝임 — 펌프가 깨워도 여기 사유가 없으면 GPU 패스를 건너뛰어
            // 커서 blink(530ms)에나 얹혀 그려진다(혜성이 순간이동으로 보이던 그 함정).
            || self.account_flash_factor().is_some()
            // 사이드바 줄·칸이 가라앉는 중 — `chrome_dirty` 를 안 세우는 움직임도 장면마다 넘어가야 곡선이 계단으로 안 보인다.
            || self.motion_running()
            || banner_animating
            || walk_animating
            || crate::sprites::chrome_due()
            // 혜성은 그리드에 얹히므로 `bar_animating` 처럼 bar-only 경로로 두면 안 된다
            // — 전체 프레임을 다시 그려야 위상이 반영된다.
            || comet_animating;
        if !rebuild && !bar_animating {
            if self.theme_fx.is_some() {
                self.theme_fx_frame();
            } else {
                self.weather_only_frame();
            }
            return;
        }
        self.last_blink_on = blink_on;
        self.last_terminal_blink_on = terminal_blink_on;
        if self.window.is_none() {
            return;
        }
        let scale = self.effective_scale();
        // Self-heal: if the GPU renderer's internal scale drifted from the
        // window's effective scale, every logical→physical mapping is off by
        // that ratio and the whole frame (chrome included) compresses into a
        // corner. This happens whenever a DPI change reaches the renderer
        // without a matching set_scale (a ScaleFactorChanged we didn't fully
        // apply, sleep/wake, clamshell). Re-sync once before drawing so a bad
        // frame fixes itself on the very next paint instead of staying broken.
        let drifted = self
            .gpu
            .as_ref()
            .map_or(false, |g| (g.scale() - scale).abs() > 0.001);
        if drifted {
            self.apply_effective_scale();
        }
        // 같은 이유로 **크기**도 자가치유한다. 지금까지 scale 만 되잡았는데,
        // 어긋날 수 있는 건 둘이고 크기 쪽은 한 번 틀어지면 되돌릴 장치가
        // 아예 없었다(실측: 스왑체인만 절반으로 만들어 두면 6초 뒤에도 그대로).
        //
        // 순서가 중요하다 — 뷰부터 창에 되맞춘다. 뷰가 작아지면 레이어도
        // `inner_size()` 도 스왑체인도 같이 작아져 앱 내부에선 완벽히 일관돼
        // 보이고, 어긋난 건 창과 뷰 사이뿐이라 크기 대조로는 안 잡힌다.
        // 정상 상태에선 둘 다 msg_send 몇 번·정수 비교 두 번이라 사실상 공짜다.
        // 어긋날 수 있는 자리는 둘이 아니라 셋이었다. 뷰도 스왑체인도 창과
        // 맞는데 **레이어의 backing scale 만** 옛 화면에 머무는 상태가 있고,
        // 그때 두 불변식은 나란히 "이상 없음" 이라 답한다 — 39번 수정이
        // 모니터 이동을 못 잡은 이유가 이 침묵이었다.
        if let Some(w) = self.window.clone() {
            let refit = gpu::ensure_view_fills_window(&w);
            let rescaled = gpu::ensure_layer_scale_matches(&w);
            let want = w.inner_size();
            let stale = self
                .gpu
                .as_ref()
                .map_or(false, |g| g.surface_size() != (want.width, want.height));
            // cs 를 고쳤으면 drawable 을 다시 잡아야 짝이 맞는다(`resize` 는
            // 같은 크기로 불러도 `surface.configure` 를 다시 태운다).
            if refit || rescaled || stale {
                if let Some(g) = self.gpu.as_mut() {
                    g.resize(want.width, want.height);
                }
                self.apply_effective_scale();
            }
        }
        // gpu path takes over the whole frame — no chrome yet, just
        // the cell grid through the cell-renderer pipeline.
        if self.gpu.is_some() {
            let time_secs = self.version_anim_start.elapsed().as_secs_f32();
            // (echo-stale 격리) bar-only 경로 임시 제거 — busy여도 항상 전체
            // render_frame_gpu로 cells를 다시 그려 echo가 stale되지 않게.
            let _ = rebuild;
            self.render_frame_gpu(scale, time_secs);
            crate::frame_pace::drew(t0);
            // 리드백은 render_frame_gpu 안에서 device.poll(Wait) 로 끝나므로 여기선
            // 파일이 이미 디스크에 있다. 회신을 여기 두는 이유가 그것 — 무장 시점에
            // 답하면 받는 쪽이 아직 없는 파일을 Read 한다.
            self.settle_pane_captures();
            if trace {
                eprintln!(
                    "[render-gpu] {}us since_input={}ms",
                    t0.elapsed().as_micros(),
                    now.saturating_duration_since(self.last_input_at)
                        .as_millis()
                );
            }
            return;
        }
    }
}

/// 하단바에 적을 계정 이름. 라벨을 안 지은 슬롯은 이름이 이메일로 폴백되는데
/// 통째로 적으면 한 줄의 절반을 주소가 먹는다 — 그래서 `@` 앞만 남긴다.
///
/// **겹치면 안 줄인다.** 슬롯 둘이 같은 아이디에 다른 도메인이면
/// (`sampleuser@maila.example.test` · `sampleuser@mailb.example.test`) 화면에서 통째로 같은 글자가 되어,
/// 지금 어느 계정인지 이 자리로는 알 수가 없다(나래 실측 2026-08-15). 그때만
/// 도메인 앞머리를 붙여 가른다(`sampleuser·mailb`) — 짧은 채로 갈리는 것이 요점이라
/// 도메인 전체는 안 쓴다.
///
/// `others` 는 자기 자신을 포함해도 된다(같은 문자열은 겹침으로 안 센다).
pub(crate) fn statusbar_account_short(name: &str, others: &[String]) -> String {
    fn local(s: &str) -> &str {
        s.split_once('@').map(|(a, _)| a).unwrap_or(s)
    }
    let dup = others.iter().any(|o| o != name && local(o) == local(name));
    match name.split_once('@') {
        Some((a, d)) if dup => format!("{a}·{}", d.split('.').next().unwrap_or(d)),
        Some((a, _)) => a.to_string(),
        None => name.to_string(),
    }
}

/// Codex rollout이 마지막으로 보고한 한도 창. 임의의 구독제 이름을 붙이지 않고,
/// 로그가 준 시간 창만 짧게 보인다.
/// 코덱스 한도를 화면이 쓰는 모양으로. 값이 없으면 빈 목록이고, 그때 호출부는
/// **아무것도 안 그린다** — 코덱스를 안 쓰는 창에서 빈 칸이 자리만 먹는 것이
/// 이 줄이 가장 피해야 할 일이다.
fn codex_windows_for(id: &str) -> Option<Vec<(String, f32)>> {
    crate::codexlimits::snapshot_for(id).map(|limits| {
        limits
            .windows
            .iter()
            .map(|(minutes, pct, _)| (codex_rate_window_label(Some(*minutes)), *pct))
            .chain(limits.named_windows.iter().map(|window| {
                (
                    format!(
                        "{} {}",
                        codex_rate_window_label(Some(window.minutes)),
                        window.name
                    ),
                    window.pct,
                )
            }))
            .collect()
    })
}

fn selected_status_usage_windows(
    badge: Option<&crate::UsageBadge>,
    prefs: &crate::statusbar_config::Prefs,
    provider: &str,
    switching: bool,
) -> Vec<(String, Option<f32>)> {
    let Some(badge) = badge else { return Vec::new() };
    let source: Vec<(String, f32)> = if badge.windows.is_empty() {
        vec![(badge.label.clone(), badge.pct)]
    } else {
        badge
            .windows
            .iter()
            .map(|window| (window.label.clone(), window.pct))
            .collect()
    };
    source
        .into_iter()
        .filter(|(label, _)| {
            let field = if label.starts_with("5h") {
                "session"
            } else if label == "7d" {
                "weekly"
            } else {
                "model"
            };
            prefs.has_usage_field(provider, field)
        })
        .map(|(label, pct)| (label, (!switching).then_some(pct)))
        .collect()
}

fn selected_codex_windows(
    windows: &[(String, f32)],
    prefs: &crate::statusbar_config::Prefs,
) -> Vec<(String, f32)> {
    windows
        .iter()
        .filter(|(label, _)| {
            let field = if label == "5h" {
                "session"
            } else if label == "7d" {
                "weekly"
            } else {
                "model"
            };
            prefs.has_usage_field("codex", field)
        })
        .cloned()
        .collect()
}

fn codex_statusbar_visible(win_w: f32, logged_in: bool, configured: bool) -> bool {
    win_w >= 36.0 && (logged_in || configured)
}

/// 하단바 도구 칩 하나를 그린 뒤 다음 칩이 설 오른쪽 끝. 칸(`allocated`)은 칩이 옆
/// 칩을 침범하지 않게 막는 **상한**일 뿐이다 — 칸 끝으로 건너뛰면 짧은 칩마다 남은
/// 칸이 빈 틈이 되어 줄이 띄엄띄엄해진다(2026-09-25, 1200 창에서 틈 71~97px).
/// 값이 없어 아무것도 안 그린 칩은 자리를 먹지 않는다.
fn statusbar_next_right(slot_right: f32, drawn_left: f32, allocated: f32) -> f32 {
    drawn_left.max(slot_right - allocated)
}

/// 하단바 칸의 상태. 글자색이 아니라 값 뒤의 점 하나가 말한다 — 칸마다 글자색·강조색·
/// 점을 섞어 쓰니 같은 「연결됨」이 칸마다 다르게 보였다(2026-09-29 「통일이 안 된 느낌」).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChipState {
    Ok,
    Warn,
    Bad,
    Todo,
    Off,
}

impl ChipState {
    fn color(self) -> [u8; 4] {
        match self {
            Self::Ok => theme::success(),
            Self::Warn => theme::attention(),
            Self::Bad => theme::danger(),
            Self::Todo => theme::accent(),
            Self::Off => theme::text_mute(),
        }
    }
}

/// 사이드바를 접었을 때 파일 트리 단추 오른쪽에 남기는 주의 점 자리.
const BAND_DOT_ROOM: f32 = 18.0;

const STATUS_DOT: f32 = 4.0;
const STATUS_DOT_GAP: f32 = 4.0;

/// 값 오른쪽 `x` 에서 틈을 두고 점을 찍는다. 먹은 폭(틈 포함)을 돌려준다.
fn status_dot(g: &mut gpu::GpuRenderer, x: f32, sy: f32, status_h: f32, state: ChipState) -> f32 {
    circle_rect(g, x + STATUS_DOT_GAP, sy + (status_h - STATUS_DOT) / 2.0, STATUS_DOT, state.color());
    STATUS_DOT_GAP + STATUS_DOT
}

/// 칸의 아이콘·글자색. 누른 칸(팝오버가 열린 칸)만 밝다 — 상태는 점이 따로 말한다.
fn chip_ink(prefs: &crate::statusbar_config::Prefs, id: &str, open: bool) -> [u8; 4] {
    prefs.color(id, if open { theme::text() } else { theme::text_dim() })
}

/// 직통 칸의 점 — 중계로 돌거나 느린(150ms↑) 기기가 하나라도 있으면 주의.
fn link_state(worst_tone: u8) -> ChipState {
    if worst_tone == 0 { ChipState::Warn } else { ChipState::Ok }
}

/// 하단바 도구 칩이 차지하는 칸 수. 도구가 아닌 것(계정)은 0.
fn statusbar_tool_weight(id: &str) -> f32 {
    match id {
        "tunnel" => 2.0,
        "resources" | "sleep" | "devices" | "ports" | "schedules" | "clipboard" | "notes" => 1.0,
        _ => 0.0,
    }
}

/// 아직 안 그린 칩을 위해 남겨 둘 폭 — 직전 프레임에 실제로 쓴 폭, 처음 보는 칩은
/// 제 몫(`share`) 통째. 제 몫을 넘겨 잡지는 않는다.
fn statusbar_tool_reserve(last_used: Option<f32>, share: f32) -> f32 {
    last_used.map_or(share, |w| w.min(share))
}

/// 이번 칩이 쓸 수 있는 폭. 아직 안 그린 칩들 몫(`later_reserve`)만 남기고 나머지는
/// 이번 칩 차지다 — 숫자 하나짜리 칩에 칸을 통째로 남겨 두면 가운데가 빈 채로 기기
/// 이름·버전 번호가 「…」로 잘린다. 제 몫(`share`)보다 적게 받는 칩은 없다.
fn statusbar_slot_cap(room: f32, share: f32, later_reserve: f32) -> f32 {
    (room - later_reserve).max(share)
}

fn codex_account_name(id: &str, accounts: &[crate::socket::CodexAccount]) -> String {
    match accounts.iter().position(|account| account.id == id) {
        Some(index) => crate::settings::codex_account_display(
            id,
            &accounts[index].label,
            &format!("계정 {}", index + 2),
        ),
        None => crate::settings::codex_account_display("", "", "기본 계정"),
    }
}

fn claude_account_label(id: &str, accounts: &[crate::socket::ClaudeAccount]) -> String {
    match accounts.iter().position(|account| account.id == id) {
        Some(index) => {
            let label = accounts[index].label.trim();
            if label.is_empty() {
                format!("계정 {}", index + 1)
            } else {
                label.to_string()
            }
        }
        None => "계정 선택 필요".to_string(),
    }
}

/// 하단의 `account` 항목은 별명만 말한다. `codex_account_display`는 별명과 이메일을
/// 합치므로 이메일 항목을 꺼도 주소가 새는 데다, 둘을 켜면 같은 주소가 두 번 선다.
fn codex_account_label(id: &str, accounts: &[crate::socket::CodexAccount]) -> String {
    match accounts.iter().position(|account| account.id == id) {
        Some(index) => {
            let label = accounts[index].label.trim();
            if label.is_empty() {
                format!("계정 {}", index + 2)
            } else {
                label.to_string()
            }
        }
        None => "기본 계정".to_string(),
    }
}

fn codex_rate_window_label(minutes: Option<u32>) -> String {
    match minutes {
        Some(0) | None => String::new(),
        Some(m) if m % (60 * 24) == 0 => format!("{}d", m / (60 * 24)),
        Some(m) if m % 60 == 0 => format!("{}h", m / 60),
        Some(m) => format!("{m}m"),
    }
}

/// 사용량 임계 색. 60/80 이 경계고 그 아래는 초록이 아니라 **중립**이다 — 초록은
/// 「좋다」는 신호라 늘 켜져 있으면 아무 말도 안 하는 색이 된다.
pub(crate) fn usage_pct_color(pct: f32) -> [u8; 4] {
    if pct >= 80.0 {
        theme::danger()
    } else if pct >= 60.0 {
        theme::syn_number()
    } else {
        theme::text_dim()
    }
}


/// Pane header는 모델명보다 지금 고른 추론 강도와 모드를 먼저 읽히게 한다.
fn codex_header_summary(s: &crate::transcript::CodexRolloutSnapshot) -> Option<String> {
    let mut parts = Vec::new();
    if !s.effort.is_empty() {
        parts.push(s.effort.clone());
    }
    if !s.collaboration_mode.is_empty() {
        parts.push(s.collaboration_mode.clone());
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_statusbar_does_not_depend_on_usage_success() {
        assert!(codex_statusbar_visible(720.0, true, false));
        assert!(codex_statusbar_visible(720.0, false, true));
        assert!(codex_statusbar_visible(360.0, true, true));
        assert!(!codex_statusbar_visible(24.0, true, true));
        assert!(!codex_statusbar_visible(1200.0, false, false));
    }

    #[test]
    fn statusbar_tools_advance_by_drawn_width_not_slot() {
        // 88 칸에 30 짜리 칩: 다음 칩은 칩 바로 옆에 선다.
        assert_eq!(statusbar_next_right(1000.0, 970.0, 88.0), 970.0);
        // 아무것도 안 그린 칩은 자리를 안 먹는다.
        assert_eq!(statusbar_next_right(1000.0, 1000.0, 88.0), 1000.0);
        // 칸보다 넓게 그렸어도 칸 밖으로는 안 민다.
        assert_eq!(statusbar_next_right(1000.0, 880.0, 88.0), 912.0);
    }

    #[test]
    fn statusbar_tools_reserve_only_what_later_chips_used() {
        // 처음 보는 칩은 제 몫 통째 — 그때는 칸이 고르게 나뉠 때와 같다.
        assert_eq!(statusbar_tool_reserve(None, 100.0), 100.0);
        assert_eq!(statusbar_slot_cap(900.0, 100.0, 800.0), 100.0);
        // 숫자 칩이 30 만 썼으면 30 만 남겨 두고, 나머지는 버전 번호가 쓴다.
        assert_eq!(statusbar_tool_reserve(Some(30.0), 100.0), 30.0);
        assert_eq!(statusbar_slot_cap(900.0, 100.0, 4.0 * 30.0), 780.0);
        // 제 몫보다 많이 썼어도(두 칸짜리 등) 예약은 제 몫까지만.
        assert_eq!(statusbar_tool_reserve(Some(250.0), 200.0), 200.0);
        // 자리가 모자라도 제 몫 밑으로는 안 내려간다.
        assert_eq!(statusbar_slot_cap(150.0, 100.0, 100.0), 100.0);
        assert_eq!(statusbar_tool_weight("tunnel"), 2.0);
        assert_eq!(statusbar_tool_weight("claude"), 0.0);
    }

    #[test]
    fn terminal_preedit_never_follows_focus_to_another_surface() {
        assert_eq!(
            terminal_preedit_for_active("한", Some("%tab-a"), Some("%tab-a")),
            "한"
        );
        assert_eq!(
            terminal_preedit_for_active("한", Some("%tab-a"), Some("%tab-b")),
            ""
        );
        assert_eq!(terminal_preedit_for_active("한", None, Some("%tab-b")), "");
    }

    #[test]
    fn statusbar_account_name_keeps_the_domain_only_when_slots_collide() {
        let alone = vec![
            "sampleuser@mailb.example.test".to_string(),
            "workuser@work.example.test".to_string(),
        ];
        assert_eq!(
            statusbar_account_short("sampleuser@mailb.example.test", &alone),
            "sampleuser"
        );

        let clash = vec![
            "sampleuser@maila.example.test".to_string(),
            "sampleuser@mailb.example.test".to_string(),
        ];
        assert_eq!(
            statusbar_account_short("sampleuser@mailb.example.test", &clash),
            "sampleuser·mailb"
        );
        assert_eq!(
            statusbar_account_short("sampleuser@maila.example.test", &clash),
            "sampleuser·maila"
        );

        // 사람이 지은 라벨엔 `@` 가 없다 — 손대지 않는다.
        assert_eq!(
            statusbar_account_short("사이오닉팀플랜", &clash),
            "사이오닉팀플랜"
        );
        // 라벨끼리 같아 보이는 경우도 붙일 도메인이 없으니 그대로 둔다.
        let same = vec!["기본".to_string(), "기본".to_string()];
        assert_eq!(statusbar_account_short("기본", &same), "기본");
    }

    #[test]
    fn codex_rollout_labels_keep_only_reported_values() {
        let s = crate::transcript::CodexRolloutSnapshot {
            model: "gpt-5.5".to_string(),
            effort: "high".to_string(),
            collaboration_mode: "default".to_string(),
            rate_used_pct: Some(62.5),
            rate_window_minutes: Some(300),
            rate_resets_at: None,
            plan_type: Some("plus".to_string()),
            ..Default::default()
        };
        assert_eq!(codex_header_summary(&s).as_deref(), Some("high · default"));

        let empty = crate::transcript::CodexRolloutSnapshot::default();
        assert_eq!(codex_header_summary(&empty), None);
    }
}


/// `[창 이름][막대][퍼센트]` 를 창마다 하나씩 왼쪽부터. 5시간이 앞이다 — 지금 당장
/// 막히는 건 그쪽이고 주간은 「이번 주가 어떻게 흘러가나」라 참고에 가깝다.
///
/// `right` 를 넘칠 것 같으면 **그 창을 아예 안 그린다.** 잘린 막대는 값을 잘못
/// 읽히게 하므로 없느니만 못하다. 그린 만큼의 오른쪽 끝을 돌려준다.
///
/// 막대는 트랙을 함께 그린다 — 채움만 있으면 15% 짜리가 어디까지 갈 수 있는
/// 것인지 알 수가 없어 그냥 얼룩이 된다.
/// 계정이 바뀐 자리를 잠깐 반짝인다 — 칩을 한 번 물들이고 둘레로 별이 퍼진다.
///
/// `k` 는 `1.0 → 0.0` 진행도. 입자 배치에 **난수를 쓰지 않는다**: 프레임마다 같은
/// 답이 나와야 별이 제자리에서 사그라든다(난수면 매 프레임 다른 곳에 튀어 지직거린다).
fn paint_account_flash(g: &mut gpu::GpuRenderer, r: (f32, f32, f32, f32), k: f32) {
    let k = k.clamp(0.0, 1.0);
    let (x, y, w, h) = r;
    // 칩 자체를 물들인다 — 별만 있으면 「무엇이」 바뀌었는지 안 짚어진다.
    round_rect(
        g,
        x,
        y,
        w,
        h,
        theme::radius_sm(),
        theme::with_alpha(theme::accent(), (k * 70.0) as u8),
    );
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    // 퍼짐은 빠르게 시작해 느려진다(1-k 를 제곱근으로) — 튀어나오는 인상이 난다.
    let spread = (1.0 - k).sqrt();
    // 세로로는 거의 안 퍼진다 — 이 칩이 앉는 하단바는 24px 라, 위아래로 퍼뜨리면
    // 별이 바 밖으로 잘려 반쪽만 보인다. 납작한 타원으로 옆으로만 번지게 한다.
    let rx = w / 2.0 + 6.0 + spread * 14.0;
    let ry = h / 2.0 + spread * 3.0;
    for i in 0..6 {
        let ang = (i as f32 / 6.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        // 별마다 조금씩 늦게 뜨고 늦게 진다 — 여섯이 한 몸으로 깜빡이면 별이
        // 아니라 테두리 한 겹으로 보인다.
        let lag = (i as f32) * 0.06;
        let a = ((k - lag) / (1.0 - lag).max(0.001)).clamp(0.0, 1.0);
        if a <= 0.01 {
            continue;
        }
        let size = 6.0 + a * 2.0;
        g.queue_icon(
            "sparkles",
            cx + ang.cos() * rx - size / 2.0,
            cy + ang.sin() * ry - size / 2.0,
            size,
            theme::with_alpha(theme::accent(), (a * 235.0) as u8),
        );
    }
}

/// 계정 전환 확인 카드 — 스크림 + 가운데 카드 + 버튼 둘. 히트박스를 돌려준다.
///
/// **자유함수인 이유**: 메인 창 안의 여러 계정 진입점이 같은 카드를 그린다.
/// 확인 카드 한 장 — 스크림 + 제목 + 본문 + 오른쪽 정렬 버튼들.
///
pub(crate) fn paint_account_switch_confirm(
    g: &mut gpu::GpuRenderer,
    win: (f32, f32),
    cursor: (f32, f32),
    p: &crate::session::PendingAccountSwitch,
) -> Vec<(crate::session::AccountSwitchBtn, (f32, f32, f32, f32))> {
    use crate::session::AccountSwitchBtn;
    let (title, lines) = crate::session::account_switch_confirm_text(&p.to_label, &p.impact);
    // 이어붙일 대화가 없는 pane 이 섞여 있으면 그 전환은 되돌릴 수 없으므로 위험 단추.
    let risky = p.impact.fresh > 0;
    confirm_lines_card(g, win, cursor, &title, &lines, &[
        Button { label: "전환", action: AccountSwitchBtn::Switch, face: AccountSwitchBtn::Switch.face(risky) },
        Button { label: "취소", action: AccountSwitchBtn::Cancel, face: AccountSwitchBtn::Cancel.face(risky) },
    ], AccountSwitchBtn::Switch)
}

/// 제목과 흐린 설명 줄의 확인 카드 — Enter 가 누르는 `focus` 단추에 포커스 테를 두른다.
pub(crate) fn confirm_lines_card<B: Copy + PartialEq>(
    g: &mut gpu::GpuRenderer,
    win: (f32, f32),
    cursor: (f32, f32),
    title: &str,
    lines: &[String],
    buttons: &[Button<B>],
    focus: B,
) -> Vec<(B, (f32, f32, f32, f32))> {
    let lines: Vec<(String, [u8; 4])> = lines.iter().map(|line| (line.clone(), theme::text_dim())).collect();
    crate::confirm_card::paint(g, win, cursor, &crate::confirm_card::Card {
        title,
        rows: &[],
        lines: &lines,
        buttons,
        focus: Some(focus),
        min_w: 380.0,
    })
}

/// 학생 교체 확인 — 계정 전환과 같은 층·같은 모양이다.
pub(crate) fn paint_character_swap_confirm(
    g: &mut gpu::GpuRenderer,
    win: (f32, f32),
    cursor: (f32, f32),
    p: &crate::session::PendingCharacterSwap,
) -> Vec<(crate::session::CharacterSwapBtn, (f32, f32, f32, f32))> {
    use crate::session::CharacterSwapBtn;
    let (title, lines) = crate::session::character_swap_confirm_text(&p.to, p.resumable);
    // 이어붙일 대화가 없으면 다시 띄우기가 지금 내용을 버린다 — 계정 카드의 `fresh` 와 같은 규칙.
    let risky = !p.resumable;
    confirm_lines_card(g, win, cursor, &title, &lines, &[
        Button { label: "다시 띄우기", action: CharacterSwapBtn::Relaunch, face: CharacterSwapBtn::Relaunch.face(risky) },
        Button { label: "취소", action: CharacterSwapBtn::Cancel, face: CharacterSwapBtn::Cancel.face(risky) },
    ], CharacterSwapBtn::Relaunch)
}

#[cfg(test)]
mod minimap_box_tests {
    use super::*;

    /// 도는 칸에는 걷기와 띠가 **함께** 선다(사용자 2026-08-24). 그러면 둘이 자리를
    /// 다투는데, 화면으로는 잡기 어렵다 — 겹치는 건 세로로 갈린 좁은 칸뿐이고
    /// 스프라이트 하단이 발이라 「좀 지저분하다」로만 보인다. 산술로 못 박는다.
    ///
    /// 방 카드 높이는 `36 + 13*pane수` 를 46..150 으로 조인 값이고(session.rs),
    /// 칸은 그것을 split 트리로 나눈 조각이다 — 아래 치수가 그 범위다.
    #[test]
    fn walking_student_never_touches_the_bar() {
        for (mw, mh) in [
            (200.0, 31.0), // 세로 2분할 — 자리를 안 비우면 여기서 2px 겹쳤다
            (200.0, 19.0), // 띠가 서는 가장 좁은 칸
            (100.0, 62.0), // 가로 2분할
            (60.0, 25.0),
            (200.0, 150.0), // 가장 큰 카드
        ] {
            assert!(minimap_has_bar(mw, mh), "{mw}x{mh}: 이 칸엔 띠가 서야 한다");
            let (_, fy, face) = minimap_face_box(0.0, 0.0, mw, mh);
            // `draw_student_walk` 는 얼굴 상자를 위로 2px 올리고 4px 키워 그린다.
            let walk_bottom = fy - MINI_WALK_PAD / 2.0 + face + MINI_WALK_PAD;
            let bar_top = mh - MINI_BAR_H - MINI_BAR_PAD;
            assert!(
                walk_bottom <= bar_top,
                "{mw}x{mh}: 걷기 하단 {walk_bottom} 이 띠 {bar_top} 를 파고든다"
            );
            assert!(fy >= 0.0, "{mw}x{mh}: 얼굴이 칸 위로 넘쳤다");
        }
    }

    /// 띠가 안 서는 칸은 자리를 안 뺀다 — 뺐다면 그 칸만 얼굴이 이유 없이 작아진다.
    #[test]
    fn tiny_cells_give_the_whole_box_to_the_face() {
        for (mw, mh) in [(8.0, 40.0), (200.0, 15.0), (5.0, 5.0)] {
            assert!(!minimap_has_bar(mw, mh));
            let (_, fy, face) = minimap_face_box(0.0, 0.0, mw, mh);
            assert_eq!(fy, (mh - face) / 2.0, "{mw}x{mh}: 안 그릴 띠 자리를 뺐다");
        }
    }

    /// 이름을 둘 폭이 없는 칸은 얼굴을 가운데에 남긴다.
    #[test]
    fn face_is_centered_horizontally() {
        let (fx, _, face) = minimap_face_box(10.0, 0.0, 60.0, 62.0);
        assert_eq!(fx, 10.0 + (60.0 - face) / 2.0);
    }
}

#[cfg(test)]
mod elapsed_tests {
    use super::{elapsed_label, elapsed_style};

    #[test]
    fn 짧게_도는_일은_숫자를_안_단다() {
        assert_eq!(elapsed_label(0), None);
        assert_eq!(elapsed_label(59), None);
        assert_eq!(elapsed_label(60).as_deref(), Some("1분"));
    }

    #[test]
    fn 단위가_바뀌어도_숫자가_거꾸로_가지_않는다() {
        // 한 시간에서 갈면 「99분 → 1시간」이라 값이 줄어 보인다. 두 시간에서
        // 갈아야 「119분 → 2시간」으로 이어진다.
        assert_eq!(elapsed_label(7199).as_deref(), Some("119분"));
        assert_eq!(elapsed_label(7200).as_deref(), Some("2시간"));
        assert_eq!(elapsed_label(3600).as_deref(), Some("60분"));
    }

    #[test]
    fn 시간대는_내림이다() {
        // 올림하면 2시간 1분이 「3시간」이 되어 실제보다 오래 도는 것처럼 읽힌다.
        assert_eq!(elapsed_label(7260).as_deref(), Some("2시간"));
        assert_eq!(elapsed_label(10799).as_deref(), Some("2시간"));
        assert_eq!(elapsed_label(10800).as_deref(), Some("3시간"));
    }

    #[test]
    fn 오래_걸릴수록_눈에_띈다() {
        // 세 단이 각자 다른 값이어야 한다 — 같은 색이 겹치면 단을 나눈 뜻이 없다.
        let (c1, b1) = elapsed_style(599);
        let (c2, b2) = elapsed_style(600);
        let (c3, b3) = elapsed_style(1800);
        assert_ne!(c1, c2);
        assert_ne!(c2, c3);
        assert!(!b1 && !b2 && b3);
    }
}

/// 위에 선 방 탭의 아이콘 한 변.
const ROOM_TAB_ICON: f32 = 14.0;

/// pane 안 탭 띠 한 벌.
fn tab_glyph_color(icon: &str) -> [u8; 4] {
    match icon {
        "terminal" => theme::accent(),
        "settings" | "sliders-horizontal" => {
            let [r, g, b] = theme::ansi16(5);
            [r, g, b, 255]
        }
        _ => {
            let [r, g, b] = theme::ansi16(6);
            [r, g, b, 255]
        }
    }
}

pub(crate) struct TabStrip<'a> {
    pub tabs: &'a [String],
    /// 탭마다 얼굴·로고·아이콘(`App::pane_tab_marks`). 모자라면 이름으로 아이콘을 고른다(`tab_icon_glyph`).
    pub marks: &'a [crate::pane_program::TabMark],
    /// 이 칸의 보이는 탭이 일하는 중(웹 칸 불러오기 포함). 터미널 탭은 저마다 `TabMark::busy` 로 걷는다.
    pub busy: bool,
    /// `tabs` 가 비었을 때 쓸 단일 탭 제목.
    pub label: &'a str,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub active_tab: usize,
    pub tab_first: usize,
    pub tab_last_active: usize,
    /// 이 pane 이 활성인가 — 활성 탭 accent 선의 색만 가른다.
    pub is_active: bool,
    /// 지금 탭이 이어지는 칸 몸의 색.
    pub body: [u8; 4],
    pub color: Option<[u8; 4]>,
    /// 오른쪽 버튼 무리가 이미 가져간 폭 — 탭이 그 밑으로 깔리지 않게.
    pub right_reserve: f32,
    pub fill: bool,
    pub icons: bool,
    pub icon_color: crate::pane_options::IconColor,
    pub chrome_font: f32,
    pub icon_size: f32,
    pub act_fg: [u8; 4],
    pub cursor_px: (f32, f32),
    /// 이 pane 위에서 hover 중인 탭 index(다른 pane 것이면 None).
    pub hover_tab: Option<usize>,
    pub drag_src: Option<usize>,
    /// 끄는 탭에 놓일 자리가 있다 — `drag_src` 를 제자리에서 접는다(손에 들렸다). 없으면 흐리게 남긴다.
    pub lift: bool,
    /// 끄는 탭이 놓일 틈 `(그 앞에 설 탭 번호, 폭)` — 띠가 실제로 그만큼 벌어진다. 번호가 탭 수 이상이면 끝.
    pub gap: Option<(usize, f32)>,
    /// 지금 탭을 칸 몸과 한 판으로 잇는다 — 알약 대신 칸 바탕으로 칠하고 그 밑 머리줄 선과 강조색 밑줄을 걷는다.
    /// 초점은 칸 윤곽의 머리가 말한다. 본창 칸 머리만 쓰고 별도 창 띠는 알약 그대로다.
    pub join: bool,
    /// 닫는 동안 얼려 둔 알약 자리 `[(x, w)]`. 남은 탭이 이 슬롯을 앞에서부터
    /// 채운다 — 그래야 × 가 방금 누른 자리에 온다. `None` = 평소(라벨 실측 폭).
    pub frozen_slots: Option<&'a [(f32, f32)]>,
    /// 이 띠의 넘친 탭 목록이 열려 있다 — 「+N」 단추를 눌린 모양으로 그린다.
    pub list_open: bool,
}

/// 그린 결과 — 눌린 자리를 가릴 rect 들과, 띠가 실제로 보인 창(`first`·`n_vis`).
#[derive(Default)]
pub(crate) struct TabStripOut {
    pub first: usize,
    pub n_vis: usize,
    pub tab_hits: Vec<(usize, (f32, f32, f32, f32))>,
    pub close_hits: Vec<(usize, (f32, f32, f32, f32))>,
    pub plus_rect: Option<(f32, f32, f32, f32)>,
    /// 넘친 탭 수 단추(「+N」) — 누르면 탭 목록이 열린다.
    pub more_rect: Option<(f32, f32, f32, f32)>,
    /// 활성 탭 accent 선 — 호출부가 pane 경계 위에 한 번 더 얹는다.
    pub accent: Option<(f32, f32, f32, [u8; 4])>,
    /// 지금 탭 알약 — 초점 윤곽의 머리가 이것을 감싼다.
    pub active_pill: Option<(f32, f32, f32, f32)>,
    /// 벌린 틈의 왼쪽 끝 — 손에 든 탭이 여기 앉는다.
    pub gap_x: Option<f32>,
    /// 칸 몸과 이어 붙인 지금 탭 자리 — 작업 날씨가 이 안에만 내린다.
    pub head: Option<(f32, f32, f32, f32)>,
}

/// 끄는 탭이 칸 옆에 설 자리의 배치 나무 잎 이름. 그리기에만 쓰는 나무에 들어가고 칸 번호와 겹치지 않는다.
pub(crate) const DRAG_SEAT: &str = "drag-seat";

/// 끄는 탭·칸이 놓일 자리 — 파란 막대·판 대신 그 자리를 실제 모양으로 비켜 보여 준다.
#[derive(Clone, PartialEq)]
pub(crate) enum Landing {
    /// 그 칸 탭 띠의 `slot` 번째 탭 앞 — 띠가 끄는 탭 폭만큼 벌어진다.
    Strip(String, usize),
    /// 그 칸 탭 띠 끝 — 칸·탭을 그 칸의 탭으로 넣는다.
    Merge(String),
    /// 그 칸 옆 — 탭이 제 칸으로 설 자리만큼 칸이 갈라진다.
    Split(String, DropZone),
}

/// 손에 든 탭 — 띠의 지금 탭과 같은 알약으로 그린다.
#[derive(Clone)]
pub(crate) struct CarriedTab {
    pub label: String,
    pub mark: Option<crate::pane_program::TabMark>,
    pub icons: bool,
    pub w: f32,
}

/// 손에 든 탭. `lifted` 면 들린 알약(판·옅은 그림자·테), 아니면 띠가 칸 몸과 이어 둔 자리에 글만 앉는다 — 놓인 뒤의 지금 탭과 같다.
fn draw_carried_tab(g: &mut gpu::GpuRenderer, carry: &CarriedTab, x: f32, y: f32, lifted: bool, font: f32, icon_size: f32) {
    let (w, h, r) = (carry.w, PANE_HEADER_HEIGHT - 8.0, theme::radius_sm());
    if lifted {
        round_rect(g, x, y + 2.0, w, h, r, [0, 0, 0, 0x38]);
        round_rect(g, x, y, w, h, r, theme::raised_on(theme::header_bg(), true));
        g.round_rect_stroke(x, y, w, h, r, 1.0, theme::border());
    }
    let tx = x + 6.0;
    let mark = carry.mark.as_ref();
    let glyph_w = if carry.icons && w >= 64.0 { tab_mark_size(mark, icon_size) + 4.0 } else { 0.0 };
    if glyph_w > 0.0 {
        let icon = mark.map_or_else(|| tab_icon_glyph(&carry.label), |m| m.icon);
        draw_tab_mark(g, mark, icon, tx, y + h / 2.0, icon_size, mark.is_some_and(|m| m.busy), theme::text_dim());
    }
    let budget = (w - 12.0 - icon_size - 8.0 - glyph_w).max(0.0);
    let label = crate::info::fit_text(g, &carry.label, budget, font, true);
    let end = g.draw_text(tx + glyph_w, y + (h - font) / 2.0, &label,
        gpu::DrawOpts { font_size: font, color: theme::text(), bold: true, italic: false });
    g.queue_icon("x", end + 8.0, y + (h - icon_size) / 2.0, icon_size, theme::text_dim());
}

/// 탭을 칸 옆에 놓으면 설 칸 — 빈 몸과, 그 탭 하나를 지금 탭으로 든 머리줄. 놓으면 초점이 이 칸으로 오므로 초점 윤곽(`ring`)과
/// 강조색 밑줄까지 그 모양으로 그린다. 바탕은 카드 바탕 차례에 먼저 깐다.
fn draw_drag_seat(
    g: &mut gpu::GpuRenderer, seat: crate::pane_geometry::PaneRect, carry: Option<&CarriedTab>, ring: Option<[u8; 4]>,
    radius: f32, font: f32, icon_size: f32,
) {
    let head = seat.header(PANE_HEADER_HEIGHT);
    let hr = (radius - theme::PANE_CARD_BORDER).max(0.0).min(head.w / 2.0).min(PANE_HEADER_HEIGHT / 2.0);
    g.round_rect_fill(head.x, head.y, head.w, head.h, hr, theme::header_bg());
    g.rect(head.x, head.y + hr, head.w, (head.h - hr).max(0.0), theme::header_bg());
    let mut pill = None;
    if head.h >= PANE_HEADER_HEIGHT {
        let carry = carry.map(|c| CarriedTab { w: c.w.min(head.w - 4.0), ..c.clone() });
        let span = carry.as_ref().map(|c| tab_head_span(head.x + 2.0, c.w, head.x, head.x + head.w));
        draw_header_rule(g, head.x, head.w, head.y, span);
        if let (Some(carry), Some(span)) = (carry, span) {
            draw_tab_join(g, span, head.y, theme::pane_bg());
            draw_carried_tab(g, &carry, head.x + 2.0, head.y + 4.0, false, font, icon_size);
            pill = Some((head.x + 2.0, carry.w, head.y + PANE_HEADER_HEIGHT));
        }
    }
    let card = seat.tuple();
    g.round_rect_stroke(card.0, card.1, card.2, card.3, radius, theme::PANE_CARD_BORDER, theme::border());
    if let Some(col) = ring {
        draw_head_ring(g, card, pill, radius, 1.5, col);
    }
}

/// 지금 탭이 칸 몸과 이어지는 머리의 가로 자리 `(왼, 오른)`. 알약 둘레를 4 띄우고, 맨 앞 탭이면 `left` 에 붙인다.
/// 이어 붙인 판(`draw_tab_join`)과 윤곽(`draw_head_ring`)이 같은 식을 써야 둘이 어긋나지 않는다.
pub(crate) fn tab_head_span(x: f32, w: f32, left: f32, right: f32) -> (f32, f32) {
    const GAP: f32 = 4.0;
    let x0 = if x - left <= 4.0 * GAP { left } else { x - GAP };
    (x0, (x + w + GAP).min(right))
}

/// 지금 탭을 칸 몸과 한 판으로 잇는다 — 머리 자리를 칸 바탕으로 칠하고 위 모서리만 칸 모서리처럼 둥글린다. 그 아래
/// 머리줄 밑선은 띠가 이 자리만 비워 긋는다.
fn draw_tab_join(g: &mut gpu::GpuRenderer, (x0, x1): (f32, f32), y: f32, body: [u8; 4]) {
    let (w, h) = (x1 - x0, PANE_HEADER_HEIGHT);
    let r = (theme::radius_md() - theme::PANE_CARD_BORDER).max(0.0).min(w / 2.0).min(h / 2.0);
    g.round_rect_fill(x0, y, w, h, r, body);
    g.rect(x0, y + r, w, h - r, body);
}

/// 위에 선 방 탭과 그 밑 칸을 잇는 판 — 탭 위에서 칸 윗변(`neck`)까지 칸 색으로 내려오고, 칸 테두리가 탭을 돌아 나간다.
struct RoomJoin {
    pane: String,
    x0: f32,
    x1: f32,
    top: f32,
    neck: f32,
    color: [u8; 4],
}

impl RoomJoin {
    fn fill(&self, g: &mut gpu::GpuRenderer) {
        let (w, h, r) = (self.x1 - self.x0, self.neck - self.top, theme::radius_md());
        g.push_clip(self.x0, self.top, w, h);
        g.round_rect_fill(self.x0, self.top, w, h + r, r, self.color);
        g.round_rect_stroke(self.x0, self.top, w, h + r, r, theme::PANE_CARD_BORDER, theme::border());
        g.pop_clip();
    }

    /// 칸 윗변의 테두리를 탭 폭만큼 튼다. 초점 윤곽은 이 뒤에 그려 끊기지 않는다.
    fn open_neck(&self, g: &mut gpu::GpuRenderer) {
        let b = theme::PANE_CARD_BORDER;
        g.rect(self.x0 + b, self.neck, self.x1 - self.x0 - 2.0 * b, b, self.color);
    }
}

/// 머리줄과 몸 사이 머리카락 선 — 지금 탭이 몸과 이어진 자리(`gap`)는 비운다.
fn draw_header_rule(g: &mut gpu::GpuRenderer, x: f32, w: f32, y: f32, gap: Option<(f32, f32)>) {
    let by = y + PANE_HEADER_HEIGHT - 1.0;
    match gap {
        Some((x0, x1)) => {
            g.rect(x, by, (x0 - x).max(0.0), 1.0, theme::border());
            g.rect(x1, by, (x + w - x1).max(0.0), 1.0, theme::border());
        }
        None => g.rect(x, by, w, 1.0, theme::border()),
    }
}

/// 초점 윤곽. `head` 가 있으면 지금 탭 `(x, w)` 가 머리처럼 솟은 한 윤곽으로 칸 몸과 그 탭만 감싸고,
/// 머리줄의 나머지(다른 탭·단추)는 밖에 둔다. 머리 윗변은 칸 윗변에 붙고, 맨 앞 탭이면 칸 왼변과 한 줄로 잇는다.
fn draw_head_ring(g: &mut gpu::GpuRenderer, card: (f32, f32, f32, f32), head: Option<(f32, f32, f32)>, radius: f32, t: f32, col: [u8; 4]) {
    let Some((tx, tw, neck)) = head else {
        g.round_rect_stroke(card.0, card.1, card.2, card.3, radius, t, col);
        return;
    };
    let (x0, x1) = tab_head_span(tx, tw, card.0, card.0 + card.2);
    g.push_clip(card.0, neck - t, card.2, card.1 + card.3 - neck + t);
    g.round_rect_stroke(card.0, card.1, card.2, card.3, radius, t, col);
    g.pop_clip();
    g.rect(card.0, neck - t, x0 - card.0, t, col);
    g.rect(x1, neck - t, card.0 + card.2 - x1, t, col);
    g.push_clip(x0, card.1, x1 - x0, neck - card.1);
    g.round_rect_stroke(x0, card.1, x1 - x0, neck - card.1 + radius + t, radius, t, col);
    g.pop_clip();
}

/// 탭의 얼굴 상자. 아이콘 16 에 맞추면 얼굴이 안 읽혀 알약 26 안에 위아래 3 을 남기는 20 으로 둔다
/// (docs/design.md 「칸 머리 탭 띠」). 사이드바 목록 줄 얼굴과 같은 크기다.
pub(crate) const TAB_FACE: f32 = 20.0;

/// 탭 표가 차지하는 폭 — 얼굴이 서면 얼굴 상자, 그 밖은 아이콘.
pub(crate) fn tab_mark_size(mark: Option<&crate::pane_program::TabMark>, icon_size: f32) -> f32 {
    if mark.and_then(|m| m.who.as_deref()).is_some_and(has_student_face) { TAB_FACE } else { icon_size }
}

/// 탭 표 하나를 `(x, 세로 가운데 cy)` 에 그린다. 사이드바 목록 줄과 같은 사슬이다 — 캐릭터 얼굴(일하면 걷는다) →
/// 하네스 로고(일하면 움직인다) → 종류·프로그램 아이콘.
pub(crate) fn draw_tab_mark(
    g: &mut gpu::GpuRenderer,
    mark: Option<&crate::pane_program::TabMark>,
    icon: &'static str,
    x: f32,
    cy: f32,
    icon_size: f32,
    busy: bool,
    icon_color: [u8; 4],
) {
    if let Some(who) = mark.and_then(|m| m.who.as_deref()).filter(|w| has_student_face(w)) {
        let (y, phase) = (cy - TAB_FACE / 2.0, anim_phase_secs());
        if (busy && draw_student_walk(g, who, x, y, TAB_FACE, phase)) || draw_student_face_anim(g, who, x, y, TAB_FACE, phase) {
            return;
        }
    }
    let y = cy - icon_size / 2.0;
    if mark.is_some_and(|m| draw_harness_logo(g, &m.harness, &m.tab, LogoMotion::of(busy), x, y, icon_size)) {
        return;
    }
    g.queue_icon(icon, x, y, icon_size, icon_color);
}

/// 넘친 탭 단추의 높이와 그 안 여백 — 탭 알약과 같은 줄에 앉는다(docs/design.md 「칸 머리 탭 띠」).
fn overflow_badge_w(g: &mut gpu::GpuRenderer, n_tabs: usize, font: f32) -> f32 {
    g.measure_chrome_text(&format!("+{n_tabs}"), font, false) + 8.0 + 4.0 + 12.0 + 8.0
}

pub(crate) fn draw_pane_tabs(g: &mut gpu::GpuRenderer, c: &TabStrip) -> TabStripOut {
    let mut out = TabStripOut::default();
    let text_y = c.y + (PANE_HEADER_HEIGHT - c.chrome_font) / 2.0;
    let icon_y = c.y + (PANE_HEADER_HEIGHT - c.icon_size) / 2.0;
    // ── In-pane tab bar ── empty tabs = single tab from `label`.
    let tab_list: Vec<&str> = if c.tabs.is_empty() {
        vec![c.label]
    } else {
        c.tabs.iter().map(|s| s.as_str()).collect()
    };
    // SVG icons are square at c.icon_size; reserve that exact width
    // (not a glyph measurement) so the × never crowds the tab edge.
    let close_w = c.icon_size;
    let plus_w = c.icon_size;
    // Each tab's title gets an equal share of the leftover width.
    let tabs_area = (c.w - 8.0 - c.right_reserve - plus_w - 16.0).max(0.0);
    let gap = 6.0_f32;
    // Overflow windowing: whole tabs only — 이 띠는 클립을 안 세우므로
    // 반쪽 알약이 나온다. When they can't all fit at the 56px minimum,
    // show a contiguous run from `tab_first` and reserve the 「+N」 button
    // after it; the wheel over the strip steps the run. 양끝 화살표만 있던
    // 때는 몇 개가 숨었는지도, 숨은 탭으로 바로 가는 길도 없었다(2026-12-16).
    // 넘치면 보이는 탭의 최소 폭을 96 으로 올린다 — 숨은 탭은 목록이 맡으니, 56 짜리 알약을 늘어놓아
    // 아이콘도 이름도 안 보이게(「D…」) 하느니 덜 놓고 읽히게 한다.
    let n_tabs = tab_list.len();
    let fits = |area: f32, min: f32| (((area + gap) / (min + gap)) as usize).max(1);
    let overflowing = n_tabs > fits(tabs_area, 56.0);
    let more_w = if overflowing { overflow_badge_w(g, n_tabs, c.chrome_font) } else { 0.0 };
    let area_eff = if overflowing { (tabs_area - more_w - gap).max(56.0) } else { tabs_area };
    let n_vis = n_tabs.min(fits(area_eff, if overflowing { 96.0 } else { 56.0 }));
    let mut first = c.tab_first.min(n_tabs - n_vis);
    // A tab switch since the last frame (click, close, shortcut —
    // whichever of the many sites) reveals the newly active tab;
    // plain wheel scrolling is left where the user put it.
    if c.active_tab != c.tab_last_active {
        if c.active_tab < first {
            first = c.active_tab;
        } else if c.active_tab >= first + n_vis {
            first = c.active_tab + 1 - n_vis;
        }
    }
    out.first = first;
    out.n_vis = n_vis;
    let per_tab = if n_vis == 1 {
        area_eff
    } else {
        let share = (area_eff - gap * n_vis.saturating_sub(1) as f32) / n_vis as f32;
        if c.fill { share } else { share.clamp(56.0, 320.0) }
    };
    // 닫는 동안엔 알약을 새로 재지 않고 얼려 둔 자리를 앞에서부터 채운다. 탭이 하나
    // 빠지면 `n_vis` 가 줄어 `per_tab` 이 커지고 남은 탭이 넓어지는데, 그러면 × 가
    // 방금 누른 자리에서 달아난다. 슬롯이 모자라면(닫기 전보다 탭이 늘었다) 그
    // 지점부터는 평소 계산으로 돌아간다.
    let slot = |i: usize| -> Option<(f32, f32)> { c.frozen_slots.and_then(|s| s.get(i).copied()) };
    let mut active_tab_box: Option<(f32, f32)> = None;
    // 놓으면 될 모양대로 지금 탭을 고른다 — 틈이 벌어진 띠는 놓일 탭이 지금 탭이 되고, 지금 탭이 들려 나간 띠는 그 뒤 탭
    // (끝이면 앞 탭)이 이어받는다(`apply_tab_slot`).
    let shown_active = if c.gap.is_some() {
        None
    } else if c.lift && c.drag_src == Some(c.active_tab) {
        Some(c.active_tab + 1).filter(|i| *i < n_tabs).or(c.active_tab.checked_sub(1))
    } else {
        Some(c.active_tab)
    };
    let mut tx = c.x + 8.0;
    // 끄는 탭이 빠진 자리와 놓일 틈만큼 뒤 탭을 민다. 눌림 자리(`tab_hits`)는 밀지 않는다 — 놓일 자리를
    // 밀린 띠로 다시 재면 틈이 커서를 피해 달아난다.
    let mut shift = 0.0_f32;
    let open_gap = |tx: f32, shift: &mut f32, out: &mut TabStripOut| {
        if let (Some((_, w)), None) = (c.gap, out.gap_x) {
            out.gap_x = Some(tx - 6.0 + *shift);
            *shift += w;
        }
    };
    for (i, tab) in tab_list.iter().enumerate().skip(first).take(n_vis) {
        // 화면상 몇 번째 칸인가 — 얼려 둔 슬롯은 화면 순서로 담겨 있다.
        let vi = i - first;
        if let Some((sx, _)) = slot(vi) {
            tx = sx + 6.0;
        }
        if c.gap.is_some_and(|(at, _)| at <= i) {
            open_gap(tx, &mut shift, &mut out);
        }
        let tab_x0 = tx;
        // This pane's active tab — gets the pill + focus strip + ×.
        let active = shown_active.is_some() && (tab_list.len() == 1 || shown_active == Some(i));
        let is_hover = c.hover_tab == Some(i);
        // × on the active tab always; on inactive only while
        // hovered. The width is reserved either way so hover
        // doesn't shift the surrounding layout.
        let show_x = active || is_hover;
        let bright = active || is_hover;
        // Tab being lifted in a cross-pane / reorder drag is
        // drawn faint — reads as "in transit" against the
        // insertion bar at the drop position.
        let being_dragged = c.drag_src == Some(i);
        let alpha_mul = if being_dragged { 0x55 } else { 0xFF };
        let combine = |a: u8| ((a as u16 * alpha_mul as u16) / 0xFF) as u8;
        // Per-pane accent (set via `surface.set_color`) recolors the
        // tab-name text only; None = default chrome text. Brightness
        // (active/hover) still rides on the alpha.
        let label_fg = c.color.unwrap_or_else(theme::text);
        let t_fg = if bright {
            theme::with_alpha(label_fg, combine(0xFF))
        } else {
            theme::with_alpha(label_fg, combine(0x82))
        };
        let t_icon = if bright {
            theme::with_alpha(theme::text_dim(), combine(0xFF))
        } else {
            theme::with_alpha(theme::text_dim(), combine(0x82))
        };
        // Truncate this tab's title to its share of the bar.
        // Reserve close-button space before measuring so hovering cannot shift the tab.
        let x_reserve = close_w + 8.0;
        let available = slot(vi).map_or(per_tab, |(_, width)| width);
        let mark = c.marks.get(i);
        let glyph_w = if c.icons && available >= 64.0 { tab_mark_size(mark, c.icon_size) + 4.0 } else { 0.0 };
        let budget = match slot(vi) {
            Some((_, sw)) => (sw - 12.0 - x_reserve - glyph_w).max(0.0),
            None => (per_tab - x_reserve - 14.0 - glyph_w).max(0.0),
        };
        // 자를 땐 **뒤**를 자른다. 여기 오는 라벨은 전부 앞이 정체다 —
        // 학생 이름(`아사히 · 작업명`), 폴더명 한 조각, 프로세스명. 앞을
        // 자르면 그 정체가 먼저 사라져 탭들이 다 `…작업명` 이 된다.
        // 앞자르기가 옳은 건 경로 전체를 실을 때인데, 셸 탭이 받는 값은
        // `smart_pane_label` → `cwd_basename`, 즉 경로가 아니라 마지막
        // 폴더명 하나다(경로를 줄이는 `shorten_cwd` 는 이 자리를 안 탄다).
        let label = crate::info::fit_text(g, tab, budget, c.chrome_font, active);
        let lw = g.measure_chrome_text(&label, c.chrome_font, active);
        // Pill geometry: program icon + label + reserved × slot.
        let content_w = if c.fill { (per_tab - 12.0).max(0.0) } else { lw + x_reserve + glyph_w };
        let (box_x, box_right) = match slot(vi) {
            Some((sx, sw)) => (sx, sx + sw),
            None => (tab_x0 - 6.0, tab_x0 + content_w + 6.0),
        };
        let tw = (box_right - box_x).max(0.0);
        if c.lift && being_dragged {
            shift -= tw;
            out.tab_hits.push((i, (box_x, c.y, tw, PANE_HEADER_HEIGHT)));
            tx = box_right + gap;
            continue;
        }
        let hit_x = box_x;
        let (box_x, box_right, tx_draw) = (box_x + shift, box_right + shift, tx + shift);
        if active {
            active_tab_box = Some((box_x, tw));
        }
        // 알약은 띠 위아래로 4px 띄운 둥근 판이다. 탭 사이 세로선·띠 윗선으로 칸을 나누던 때는
        // 탭 하나하나가 상자로 읽혔다(2026-12-16 「탭 모양 덜 상자처럼」). 지금 탭만 판을 깔고,
        // 초점 칸이면 한 단계 더 올린다 — 비활성 칸의 지금 탭과 초점 칸의 지금 탭이 갈린다.
        let pill_y = c.y + 4.0;
        let pill_h = PANE_HEADER_HEIGHT - 8.0;
        if active && !being_dragged && c.join {
            draw_tab_join(g, tab_head_span(box_x, tw, c.x, c.x + c.w), c.y, c.body);
        } else if active && !being_dragged {
            round_rect(g, box_x, pill_y, tw, pill_h, theme::radius_sm(), theme::raised_on(theme::header_bg(), c.is_active));
        } else if is_hover {
            hover_rect(g, box_x, pill_y, tw, pill_h, theme::radius_sm());
        }
        if glyph_w > 0.0 {
            let icon = mark.map_or_else(|| tab_icon_glyph(tab), |m| m.icon);
            let col = if c.icon_color.shows(c.is_active, active) { theme::with_alpha(tab_glyph_color(icon), combine(0xFF)) } else { t_icon };
            let busy = mark.is_some_and(|m| m.busy) || (c.busy && active);
            draw_tab_mark(g, mark, icon, tx_draw, c.y + PANE_HEADER_HEIGHT / 2.0, c.icon_size, busy, col);
        }
        let ink = gpu::DrawOpts { font_size: c.chrome_font, color: t_fg, bold: active, italic: false };
        let cx = if mark.is_some_and(|m| m.loading) && !c.tabs.is_empty() {
            crate::shell_loading::draw_waiting_text(g, tx_draw + glyph_w, text_y, &label, ink)
        } else {
            g.draw_text(tx_draw + glyph_w, text_y, &label, ink)
        };
        // Pop-out icon (external-link): file tabs only, shown on the
        // active or hovered tab. Sits left of the ×; clicking it
        // moves the tab's editor into its own OS window.
        // 평소엔 라벨 끝 바로 뒤에 붙인다. 얼려 둔 자리에서는 **알약 오른쪽 끝**
        // 기준으로 놓는다 — 라벨 길이가 탭마다 달라서, 라벨 끝에 붙이면 폭을 얼려
        // 놓고도 × 가 제각각이 되어 자리를 얼린 뜻이 없어진다. 두 식은 평소 배치에서
        // 같은 값을 낸다(`box_right = tab_x0 + lw + x_reserve + 6`).
        let action_x = if slot(vi).is_some() {
            box_right - x_reserve + 2.0
        } else if c.fill {
            box_right - x_reserve - 2.0
        } else {
            cx + 8.0
        };
        if show_x {
            let close_x = action_x;
            // Hover chip behind the × — same lift the +button gets,
            // so the close target reads as clickable on hover.
            let chip = c.icon_size + 6.0;
            let chip_x = close_x + (c.icon_size - chip) / 2.0;
            let chip_y = c.y + (PANE_HEADER_HEIGHT - chip) / 2.0;
            let (mx, my) = c.cursor_px;
            let x_hover =
                mx >= chip_x && mx <= chip_x + chip && my >= chip_y && my <= chip_y + chip;
            if x_hover {
                hover_rect(g, chip_x, chip_y, chip, chip, theme::radius_sm());
            }
            let xcol = if x_hover { theme::text() } else { t_icon };
            g.queue_icon("x", close_x, icon_y, c.icon_size, xcol);
            // × close hit (widen a little for an easy target).
            out.close_hits.push((
                i,
                (close_x - 2.0, c.y, c.icon_size + 4.0, PANE_HEADER_HEIGHT),
            ));
        }
        // Whole-pill click/drag hit. Inactive tabs have no × inside,
        // so the entire pill switches; the active tab's × is checked
        // first by the handler.
        out.tab_hits.push((i, (hit_x, c.y, tw, PANE_HEADER_HEIGHT)));
        tx = box_right - shift + gap;
    }
    open_gap(tx, &mut shift, &mut out);
    tx += shift;
    if let (Some(x), Some((_, w))) = (out.gap_x, c.gap) {
        active_tab_box = Some((x, w));
        if c.join {
            draw_tab_join(g, tab_head_span(x, w, c.x, c.x + c.w), c.y, c.body);
        }
    }
    // 띠와 본문 사이 머리카락 선 하나. 이어 붙인 지금 탭 자리는 비운다 — 탭과 몸 사이에 경계가 없다(2026-12-22 「경계를
    // 허물어」). 알약 띠(별도 창)는 초점 칸의 지금 탭에 강조색 밑줄을 얹는다.
    let joined = active_tab_box.filter(|_| c.join).map(|(ax, aw)| tab_head_span(ax, aw, c.x, c.x + c.w));
    draw_header_rule(g, c.x, c.w, c.y, joined);
    out.active_pill = active_tab_box.map(|(ax, aw)| (ax, c.y + 4.0, aw, PANE_HEADER_HEIGHT - 8.0));
    out.head = joined.map(|(x0, x1)| (x0, c.y, x1 - x0, PANE_HEADER_HEIGHT));
    if let (Some((ax, aw)), true, None) = (active_tab_box, c.is_active, joined) {
        let ay = c.y + PANE_HEADER_HEIGHT - ACTIVE_ACCENT_STROKE;
        g.rect(ax, ay, aw, ACTIVE_ACCENT_STROKE, theme::accent());
        out.accent = Some((ax, ay, aw, theme::accent()));
    }
    let (cur_x, cur_y) = c.cursor_px;
    let inside = |rx: f32, ry: f32, rw: f32, rh: f32| {
        cur_x >= rx && cur_x <= rx + rw && cur_y >= ry && cur_y <= ry + rh
    };
    // [+] new-tab button right after the tabs. Hover chip is a
    // tight rounded square centered on the glyph so the glow
    // hugs the icon instead of stretching across a tall band.
    // Hidden while a tab drag is active so the +button doesn't
    // sit on top of the insertion bar / accept a stray drop.
    let dragging_tab = c.drag_src.is_some();
    if overflowing {
        let bh = PANE_HEADER_HEIGHT - 8.0;
        let rect = (tx - 2.0, c.y + 4.0, more_w, bh);
        if c.list_open {
            round_rect(g, rect.0, rect.1, rect.2, rect.3, theme::radius_sm(), theme::raised_on(theme::header_bg(), true));
        } else if inside(rect.0, rect.1, rect.2, rect.3) {
            hover_rect(g, rect.0, rect.1, rect.2, rect.3, theme::radius_sm());
        }
        let count = format!("+{}", n_tabs - n_vis);
        let end = g.draw_text(
            rect.0 + 8.0,
            text_y,
            &count,
            gpu::DrawOpts { font_size: c.chrome_font, color: theme::text_dim(), bold: false, italic: false },
        );
        g.queue_icon("chevron-down", end + 4.0, c.y + (PANE_HEADER_HEIGHT - 12.0) / 2.0, 12.0, theme::text_dim());
        out.more_rect = Some(rect);
        tx += more_w + gap;
    }
    let plus_iw = g.measure_chrome_text("\u{ea60}", c.icon_size, false);
    let chip_size = (c.icon_size + 6.0).max(plus_iw + 6.0);
    let chip_x = tx + (plus_iw - chip_size) / 2.0;
    let chip_y = c.y + (PANE_HEADER_HEIGHT - chip_size) / 2.0;
    let plus_rect = (chip_x, chip_y, chip_size, chip_size);
    let plus_hover = !dragging_tab && inside(plus_rect.0, plus_rect.1, plus_rect.2, plus_rect.3);
    if plus_hover {
        hover_rect(
            g,
            plus_rect.0,
            plus_rect.1,
            plus_rect.2,
            plus_rect.3,
            theme::radius_sm(),
        );
    }
    let plus_color = if plus_hover { theme::text() } else { c.act_fg };
    if !dragging_tab {
        g.queue_icon("plus", tx, icon_y, c.icon_size, plus_color);
        out.plus_rect = Some(plus_rect);
    }
    out
}
