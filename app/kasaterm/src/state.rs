//! Domain sub-structs split out of the mega `struct App` (main.rs).
//!
//! Why: `App` carried ~148 flat fields spanning three layers (terminal /
//! workspace / collab), so two workers touching different features both edited
//! the same struct definition → guaranteed git conflicts. Grouping a domain's
//! fields into a sub-struct here means the App definition holds one line
//! (`statusbar: state::StatusbarState`) and the field-level churn lives in this
//! file, per CLAUDE.md 병렬 작업 충돌 회피. Fields are `pub(crate)` because the
//! render/handler/input/chrome modules read them as `self.statusbar.<field>`.
use super::*;
use std::collections::HashMap;

/// 창 하단 상태줄의 칩·팝오버 상태. 칸마다 있던 하단바는 걷었다 — 그 자리는 ⋮ 「파일 트리」 칸이다.
#[derive(Default)]
pub(crate) struct StatusbarState {
    /// 기기 팝오버의 「이 기기」 계정 줄 — 열 때 한 번 채운다(그리는 쪽은 `App` 을 못 빌린다).
    pub(crate) local_account: Option<crate::device_accounts::DeviceAccount>,
    /// 같은 팝오버의 새 버전 줄에 그릴 앱 아이콘 — 같은 까닭으로 열 때 채운다.
    pub(crate) app_icon: crate::app_general::Icon,
    /// 바깥주소(터널) 칩 — **창** 우하단 고정(2026-08-15 지시). pane 소속이
    /// 아니지만 발판 chips 와 같은 프레임에 그려지고 같은 손이 클릭을 가르므로
    /// 여기 얹는다. `tunnel_on` 은 마지막 폴 결과(None=아직 모름), `tunnel_checked`
    /// 는 폴 박자 게이트 — 상태 조회에 pgrep 이 들어가 매 프레임은 못 돈다.
    pub(crate) tunnel_on: Option<bool>,
    /// 설정 「브라우저 기기」(`kasachrome_machine`) — 학생이 보여 주려고 연 페이지를 열
    /// 기계 라벨, 빈 문자열=이 기계.
    pub(crate) chrome_machine: String,
    /// 그 기계로 페이지를 보낼 길이 있나(같은 5초 폴). 없으면 열기가 실패로만 끝나므로
    /// 사람이 미리 볼 자리가 필요하다.
    pub(crate) chrome_reach: Option<bool>,
    pub(crate) chrome_rect: Option<(f32, f32, f32, f32)>,
    /// Browser targets are loaded once when the menu opens, never during paint.
    pub(crate) chrome_candidates: Vec<String>,
    /// 「폰」이 골라져 있다 — `open` 이 쪽지로 간다. 크롬 선택과 별개의 파일 값.
    pub(crate) chrome_phone: bool,
    pub(crate) tunnel_checked: Option<std::time::Instant>,
    /// 원격 주소(cloudflared config 의 hostname). 같은 5초 폴에 얹는다 — 읽는 일이
    /// **파일 IO** 라, 팝오버가 그릴 때마다 부르면 열어 둔 동안 매 프레임
    /// `config.yml` 을 읽게 된다.
    pub(crate) tunnel_host: Option<String>,
    /// 자원을 많이 쓰는 순으로 상위 몇 개 — (pid, CPU%, RSS KB, 프로세스 이름).
    /// `res` 와 **같은 표본**이라 둘의 수치가 어긋나지 않는다.
    pub(crate) usage_top: Vec<(u32, f32, u64, String)>,
    /// 표본에 든 프로세스 수 전체 — `usage_top` 은 상위 몇 개뿐이라, 팝오버의
    /// 「그 외 N개」 줄이 이 값으로 나머지를 센다.
    pub(crate) usage_rows: usize,
    pub(crate) usage_processes: Vec<crate::process_usage::Process>,
    pub(crate) usage_inspected: Option<crate::process_usage::Identity>,
    pub(crate) usage_process_armed: Option<(crate::process_usage::Identity, std::time::Instant)>,
    /// 이 앱 **밖**의 앱들. 경고 구간에서만 팝오버에 펴고, 각 줄에 끄기 버튼이
    /// 붙는다. 평소에 늘 보여 줄 값은 아니다 — 답을 물었을 때만 답하면 된다.
    pub(crate) usage_outside: Vec<crate::input::AppUsage>,
    /// CPU 폭주를 이미 말한 앱(pid)과 그 시각. 새 범인이 오면 곧바로 다시
    /// 말한다 — 범인이 달라졌으면 닫을 것도 달라진다. `input::hog_to_warn` 이 쓴다.
    pub(crate) hog_warned: HashMap<u32, std::time::Instant>,
    /// 이 앱 트리 자신의 구간 사용률(%)과 그게 이어진 폴 수. 바깥 앱과 같은
    /// 잣대지만 목록에는 안 넣는다 — 자기에게 끄기 버튼을 붙일 수는 없다.
    pub(crate) usage_self: (f32, u16),
    /// 5초 표본(터널·크롬 다리·사용량·메모리)을 뜨는 뒤 스레드와 그 결과 자리.
    pub(crate) probe: crate::input::StatusProbe,
    pub(crate) tunnel_rect: Option<(f32, f32, f32, f32)>,
    /// 기기 연결 위젯(직통·중계·왕복)의 눌림 사각.
    pub(crate) link_rect: Option<(f32, f32, f32, f32)>,
    /// 하단바 왼쪽에 적는 웹터미널 포트(Orca 하단바처럼 — 2026-08-15 지시).
    /// 포트 파일은 bind 뒤에 써지므로 부팅 직후 조회는 폴백(8765)일 수 있어
    /// 터널 폴과 같은 5초 박자로 읽어 여기 캐시한다. 클릭 = /term 열기.
    pub(crate) port: Option<String>,
    pub(crate) port_rect: Option<(f32, f32, f32, f32)>,
    /// 예약(반복·타이머) 칩 — 보드 방의 「등록됨」을 여기로 옮겼다(2026-09-08 지시
    /// 「켜져 있는 거는 포트 하단바로」). 클릭 = 팝오버.
    pub(crate) schedule_rect: Option<(f32, f32, f32, f32)>,
    /// 리소스 사용량 — kasaterm 자신 + 자식 트리(PTY 셸·claude 들) 합.
    /// (CPU %, RSS bytes). ps 폴이라 5초 박자.
    pub(crate) res: Option<(f32, u64)>,
    pub(crate) res_rect: Option<(f32, f32, f32, f32)>,
    /// 클립보드 칩(하단바 오른쪽 그룹) — 누르면 최근 복사 목록이 펼쳐진다.
    pub(crate) clip_rect: Option<(f32, f32, f32, f32)>,
    /// 학생 쪽지 칩 — 폰 허브의 종과 같은 목록이 펼쳐진다.
    pub(crate) notes_rect: Option<(f32, f32, f32, f32)>,
    /// 사이드바 맨 아래 줄의 눈 — 활동 보기를 켜고 끈다.
    pub(crate) activity_rect: Option<(f32, f32, f32, f32)>,
    pub(crate) activity_on: bool,
    /// 덮어도 마저 하기 칩 — 누르면 켜고 끄는 팝오버.
    pub(crate) sleep_rect: Option<(f32, f32, f32, f32)>,
    /// 사이드바 맨 아래 줄의 사용량 고리 — 누르면 계정 메뉴.
    pub(crate) usage_rect: Option<(f32, f32, f32, f32)>,
    /// 같은 줄의 경고 묶음 — 메모리·디스크·잠자기 중 걸린 것이 있을 때만 선다.
    pub(crate) alerts_rect: Option<(f32, f32, f32, f32)>,
    /// 경고 묶음이 이번 프레임에 읽은 디스크 경고(사이드바 칸은 `App` 을 못 빌린다).
    pub(crate) disk: Option<crate::disk_warning::Card>,
    pub(crate) clip_expanded: Option<u64>,
    pub(crate) clip_menu: Option<(u64, f32, f32)>,
    /// 도구 칩이 직전 프레임에 실제로 쓴 폭. 오른쪽 칩은 왼쪽 칩들 몫을 남기고
    /// 나머지를 쓰는데, 그 몫을 칸 전체로 잡으면 숫자 하나짜리 칩 때문에 가운데가
    /// 빈 채로 버전 번호·기기 이름이 잘린다.
    pub(crate) tool_used: std::collections::HashMap<String, f32>,
    /// 물리 메모리 압박 — 위의 `res` 와 **다른 것을 잰다**. `res` 는 우리 트리가
    /// 쓰는 양이라 앱을 닫으면 돌아오고, 이쪽은 기계 전체에서 **안 돌아오는**
    /// 몫이다. 그래서 재시작을 권하는 근거는 이쪽뿐이다(2026-08-27 지시).
    /// 같은 5초 폴에 얹지만 서브프로세스는 없다 — mach 호출 하나다.
    pub(crate) mem: Option<crate::sysmem::MemSample>,
    /// 마지막으로 토스트를 띄운 판정과 그 시각. 임계는 한 번 넘으면 한동안 걸쳐
    /// 있으므로, 폴마다 띄우면 5초에 한 번씩 같은 말이 뜬다. 내려갔다 다시
    /// 올라오면 `None` 으로 되돌려 다음 진입에서 다시 말하게 한다.
    ///
    /// 판정까지 함께 쥐는 것은 「재시작 권장」과 「메모리 부족」이 **다른 말**이기
    /// 때문이다. 하나를 말한 뒤 다른 쪽으로 넘어갔는데 시각만 보면, 할 일이
    /// 바뀐 것을 한 시간 동안 안 알려 준다.
    pub(crate) mem_warned: Option<(crate::sysmem::Advice, std::time::Instant)>,
    /// 지금 펼쳐진 팝오버와 그것을 연 칩의 자리(앵커). 한 번에 하나만 — 하단바
    /// 칩들이 서로 8px 안에 붙어 있어 둘이 겹치면 어느 쪽 행을 눌렀는지 사람도
    /// 코드도 못 가른다.
    ///
    /// 즉시 실행하던 칩(바깥 토글·포트 열기)을 전부 이 안으로 넣은 것은 사용자
    /// 지시다(2026-08-15: 「누르면 좌측 사용량처럼 펼쳐져서 거기서 조작하게
    /// 하자」). 하단바는 좁아서 라벨이 한 낱말로 줄고, 그러면 누르기 전에 무슨
    /// 일이 일어날지 알 수가 없다.
    pub(crate) popover: Option<(StatusbarPopover, (f32, f32, f32, f32))>,
    /// 팝오버 바깥 사각형 — 바깥을 눌렀을 때 닫으려면 안쪽이 어디까지인지
    /// 알아야 한다. **닫혀 있으면 `None`** 이고, 렌더가 매 프레임 다시 채운다.
    pub(crate) popover_rect: Option<(f32, f32, f32, f32)>,
    /// 팝오버 안 행들의 클릭 자리. 닫히면 비운다 — 남겨 두면 안 보이는 행이
    /// 눌린다(렌더 카탈로그의 「시저는 픽셀만 자르지 클릭은 안 자른다」와 같은
    /// 부류인데, 여긴 아예 그려지지도 않은 행이라 더 나쁘다).
    pub(crate) popover_hits: Vec<(StatusbarHit, (f32, f32, f32, f32))>,
    /// 팝오버 세로 스크롤(px). 포트가 스무 개면 창 높이를 넘는다.
    pub(crate) popover_scroll: f32,
    /// 팝오버가 어느 잣대로 서 있나. 한 줄에 CPU 와 메모리를 나란히 적었더니
    /// 오른쪽이 숫자 두 기둥으로 뭉쳐 어느 쪽을 따라가야 할지 알 수 없었고,
    /// 구역마다 정렬 기준까지 갈렸다(바깥 앱은 CPU 순, 아래 목록은 메모리 순).
    /// 2026-08-29 지시 「메모리랑 cpugpu분리해야하나 지금 보기도 조금 힘드네」.
    /// 고른 잣대 하나로 전 구역을 정렬하고 그 값만 적는다.
    pub(crate) usage_tab: UsageTab,
}

/// 사용량 팝오버의 잣대. 「무엇이 잡아먹나」의 답이 둘이라 한 화면에 겹쳐
/// 놓을 수가 없다 — CPU 를 태우는 것과 메모리를 쥔 것은 대개 다른 앱이고,
/// 손 쓸 방법도 다르다(태우는 건 끄면 조용해지고, 쥔 건 닫아야 돌아온다).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum UsageTab {
    #[default]
    Cpu,
    Mem,
}

/// 하단바에서 펼쳐지는 것들.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum StatusbarPopover {
    Ports,
    /// 예약(반복·타이머) 목록 — 멈추거나 다시 켜고, 지운다.
    Schedules,
    Tunnel,
    Chrome,
    Usage,
    /// 최근 복사한 것들. 클립보드는 한 칸짜리 그릇이라 다음 복사가 앞의 것을 지우는데,
    /// 그 사고는 붙여넣어 봐야 안다 — 지나간 것을 여기서 골라 되찾는다.
    Clipboard,
    /// 학생 쪽지 — 폰 허브의 종 목록과 같은 기록(`kasa_students::notes`).
    Notes,
    /// 버전 번호(「빌드 다름」) — 새 버전 굽기 · 다른 기계로 보내기 · 기계 설정.
    /// 미니는 굽지 못해 맥북이 구운 것을 부쳐야 하는데, 그때마다 학생에게 말로 시키던
    /// 것을 단추로(2026-09-08 지시 「빌드 다름 누르면 메뉴 열려서 빌드 버튼」).
    Build,
    /// 붙어 있는 기기들의 연결 — 직통·중계와 왕복 시간.
    Link,
    /// 덮어도 마저 하기 — 켜고 끄기와 지금 무엇을 하고 있나.
    Sleep,
    /// 사이드바 맨 아래 줄의 경고 묶음 — 메모리·디스크·잠자기 중 지금 걸린 것을 한 판에.
    Alerts,
}

/// 팝오버 행을 눌렀을 때 할 일.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum StatusbarHit {
    /// 행 클릭 — `http://localhost:<port>`.
    OpenPort(u16),
    /// 호버 시 나오는 ×. 포트는 그 자체로 못 닫으니 쥔 프로세스를 죽인다.
    KillPort(u32),
    /// 목록을 다시 정렬해도 확인했던 실행만 종료하도록 시작 시각까지 고정한다.
    InspectProcess(crate::process_usage::Identity),
    StopProcess(crate::process_usage::Identity),
    OpenUsageShell(crate::process_usage::Identity),
    UsageBack,
    /// 머리의 합계 숫자 = 탭 손잡이. 따로 탭 줄을 두지 않는 것은 그 숫자가
    /// 이미 「지금 이 잣대로 얼마」를 말하고 있어서다 — 같은 값을 두 번 적는
    /// 대신 그 자리를 누르게 한다.
    UsageTab(UsageTab),
    /// 맨 윗줄 — 이 앱의 웹터미널(`/term`).
    OpenWebTerm,
    /// 원격 접속 문을 여닫는다.
    ToggleTunnel,
    ToggleLidAway,
    ChooseChrome(String),
    /// 열려 있을 때의 주소를 클립보드로.
    CopyTunnelHost,
    // 새 복사로 목록 순서가 바뀌어도 클릭한 대상을 유지한다.
    PickClip(u64),
    CopyClip(u64),
    RemoveClip(u64),
    /// 쪽지 줄 — 읽음으로 두고 그 칸으로 간다. 앞 칸은 그 쪽지가 사는 기기(명부 이름, 이 기기면 None).
    OpenNote(Option<String>, u64, String),
    /// 쪽지 줄에 올리면 서는 ×.
    DeleteNote(Option<String>, u64),
    ReadAllNotes,
    /// 주소 줄 클릭 — 완성 주소(토큰 포함)를 기본 브라우저로 연다. 복사와 열기
    /// 둘 다 있다(2026-08-17 「누르면 바로 열리게, 복사버튼도 괜찮은데 둘다」).
    OpenTunnelUrl,
    /// 웹 대화 링크 — 같은 호스트의 `/workspace-ui/`. 터미널 줄과 목적이 갈린다:
    /// 터미널은 직접 타자, 쿠모는 대화 읽기·학생 전환(2026-08-25 「링크를 따로」).
    OpenWorkspaceUrl,
    CopyWorkspaceUrl,
    /// QR 이 여는 안내 페이지(`/app`) — 앱으로 열기·앱 설치·웹에서 보기. QR 을 누르면
    /// 맥에서도 같은 페이지가 열린다(폰에 보내기 전에 눈으로 확인하는 손).
    OpenAppUrl,
    CopyAppUrl,
    /// 「이 기기」 새 버전 줄의 단추.
    Update(crate::update_card::Action),
    BuildSend(String, String),
    OpenMachines,
    /// 예약 한 줄의 멈춤/켜기.
    ScheduleToggle(String),
    /// 예약 한 줄의 ×.
    ScheduleDelete(String),
    /// 경고 묶음의 디스크 줄 — 이 기기의 가장 큰 곳을 파인더에서 연다.
    OpenDiskBiggest,
    /// 경고 묶음의 메모리 줄 — 사용량 판으로 넘어간다.
    OpenUsage,
}

/// 오른쪽 Info 열의 기하와 그 안의 Git 묶음 상태. 폭·표시 설정 키는 기존 판과 공유한다.
#[derive(Default)]
pub(crate) struct GitState {
    pub(crate) col_displayed_target: Option<(std::path::PathBuf, Option<(String, String)>, u64)>,
    pub(crate) col_context: std::sync::Arc<std::sync::Mutex<crate::git_panel::Context>>,
    pub(crate) col_wake: std::sync::Arc<crate::git_panel::Wake>,
    pub(crate) col_visible: bool,
    pub(crate) col_w_logical: f32,
    pub(crate) col_resize: Option<(f32, f32)>,
    pub(crate) col_scroll: f32,
    /// 직전 프레임의 변경 목록 기하 — `(보이는 높이, 내용 높이)`, LOGICAL px.
    /// 휠이 스크롤 상한을 여기서 읽는다.
    ///
    /// 그리기 쪽이 써 주는 이유: 휠은 이 값을 자기 힘으로 알 수 없다. 목록 높이는
    /// 파일 수만이 아니라 섹션 머리 두 개와 **펼친 diff 줄 수**로 정해지는데, 그건
    /// 캐시를 뒤져야 나온다. 예전엔 휠이 `파일 수 × 22` 로 어림했고 그래서 diff 를
    /// 펼치면 끝까지 스크롤이 안 됐다 — 목록은 화면 몇 배로 길어졌는데 상한은
    /// 파일 몇 개 몫 그대로였다. 보이는 높이도 `헤더 68px · 버튼 44px` 로 박혀 있어
    /// 최근 커밋 미리보기가 자리를 얼마나 먹는지를 아예 못 봤다.
    pub(crate) list_rect: Option<(f32, f32, f32, f32)>,
    pub(crate) col_list_extent: (f32, f32),
    pub(crate) col_file_rects: Vec<(bool, String, (f32, f32, f32, f32))>,
    pub(crate) col_expanded: std::collections::HashSet<(bool, String)>,
    pub(crate) col_diff_cache: HashMap<(bool, String), Vec<kasa_git::git::DiffLine>>,
    /// 최근 커밋 더블클릭 인라인 펼침(GitLens 그래프식): 펼친 커밋 hash(하나만),
    /// 그 변경 파일 목록 캐시, 다시 펼친 파일 diff 집합/캐시, 행 hit, 더블클릭 감지.
    pub(crate) col_commit_expanded: Option<String>,
    pub(crate) col_commit_files_cache: HashMap<String, Vec<(String, u32, u32)>>,
    pub(crate) col_commit_file_expanded: std::collections::HashSet<(String, String)>,
    pub(crate) col_commit_diff_cache: HashMap<(String, String), Vec<kasa_git::git::DiffLine>>,
    pub(crate) col_commit_rects: Vec<(String, (f32, f32, f32, f32))>,
    pub(crate) graph_scroll: f32,
    pub(crate) graph_extent: (f32, f32),
    pub(crate) graph_rect: Option<(f32, f32, f32, f32)>,
    pub(crate) col_commit_file_rects: Vec<(String, String, (f32, f32, f32, f32))>,
    pub(crate) last_commit_click: Option<(std::time::Instant, String)>,
    /// 「최근 커밋」 구역에 사용자가 잡아 준 높이(LOGICAL px). `None` 이면 가져온
    /// 커밋 수에 맞춘 자동. 구역 머리의 가로선을 위아래로 끌면 잡힌다.
    pub(crate) col_commits_h: Option<f32>,
    /// 그 가로선 드래그 중 — `(드래그 시작 커서 y, 시작 높이)`. 시작 높이를 함께
    /// 쥐는 건 폭 드래그(`col_resize`)와 같은 이유다: 매 이동마다 델타를 누적하면
    /// clamp 에 걸린 뒤 커서를 되돌려도 값이 안 따라온다.
    pub(crate) col_commits_resize: Option<(f32, f32)>,
    /// 그 가로선의 hit rect(직전 프레임). 렌더가 써 주고 마우스가 읽는다 — 자리가
    /// 변경 목록 길이·펼침 상태에 따라 매 프레임 달라져 handler 가 자기 힘으로는
    /// 못 구한다.
    pub(crate) col_commits_grip: Option<(f32, f32, f32, f32)>,
    /// 폴러에게 건네는 「커밋 몇 개까지 가져와라」. 렌더가 구역 높이에서 계산해
    /// 쓰고 폴러 스레드가 읽는다. 0 은 「아직 안 정해짐」이라 폴러가 기본값을 쓴다.
    pub(crate) col_commit_want: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pub(crate) col_expand_rect: Option<(f32, f32, f32, f32)>,
    pub(crate) commit_btn_rect: Option<(f32, f32, f32, f32)>,
    pub(crate) commit_caret_rect: Option<(f32, f32, f32, f32)>,
    pub(crate) commit_menu_open: bool,
    pub(crate) commit_menu_rects: Vec<(GitCommitAction, (f32, f32, f32, f32))>,
    pub(crate) commit_modal_open: bool,
    pub(crate) commit_modal_include_unstaged: bool,
    pub(crate) commit_modal_rects: Vec<(GitModalBtn, (f32, f32, f32, f32))>,
    pub(crate) col_stage_rects: Vec<(bool, String, (f32, f32, f32, f32))>,
    pub(crate) col_discard_rects: Vec<(String, bool, (f32, f32, f32, f32))>,
    pub(crate) col_open_rects: Vec<(String, (f32, f32, f32, f32))>,
    pub(crate) commit_msg: String,
    pub(crate) commit_cursor: usize,
    pub(crate) commit_focused: bool,
    pub(crate) commit_input_rect: Option<(f32, f32, f32, f32)>,
    pub(crate) col_data: std::sync::Arc<std::sync::Mutex<GitColView>>,
    /// 그리기가 보는 `col_data` 사본. 폴러가 내용을 바꿨을 때만 새로 뜬다.
    pub(crate) col_frame: Option<std::sync::Arc<GitColView>>,
    pub(crate) op: Option<&'static str>,
    pub(crate) col_pinned_cwd: Option<std::path::PathBuf>,
    /// 부모 폴더 칸마다 사람이 고른 하위 레포(칸 id → 레포). 없으면 최근에 만진 레포를 따라간다.
    pub(crate) col_repo_choice: HashMap<String, std::path::PathBuf>,
    /// 머리 메뉴의 하위 레포 줄 — 누르면 그 칸의 레포로 고른다.
    pub(crate) path_menu_repo_rects: Vec<(std::path::PathBuf, (f32, f32, f32, f32))>,
    pub(crate) path_menu_open: bool,
    pub(crate) branch_menu_open: bool,
    pub(crate) branch_page: usize,
    pub(crate) branch_page_rects: Vec<(bool, (f32, f32, f32, f32))>,
    pub(crate) path_hdr_rect: Option<(f32, f32, f32, f32)>,
    pub(crate) branch_hdr_rect: Option<(f32, f32, f32, f32)>,
    pub(crate) path_menu_rects: Vec<(Option<std::path::PathBuf>, (f32, f32, f32, f32))>,
}


/// Info 탭 「다른 기계」 절의 재료 — 조립은 `refresh_machines_col`. 절에는 기계마다
/// 요약 한 줄만 서고, 학생 목록·거울·펼치기·화면 보기는 그 줄을 누르면 뜨는 메뉴
/// (info.rs `draw_machine_menu`)에, 보내기·데려오기는 학생 줄 우클릭 메뉴에 있다.
/// 메뉴 항목의 hit rect 가 `btn_rects` 이고 클릭은 `machines_col_click`.
#[derive(Default)]
pub(crate) struct MachinesColState {
    /// 기계 섹션들 — machines 폴링 캐시의 스냅샷 + 이사 간 학생의 로컬 미러.
    pub(crate) machines: Vec<MachinesColMachine>,
    /// 「이 맥북」 — 원격 링크가 없는 로컬 학생들.
    pub(crate) locals: Vec<MachinesColRow>,
    /// 이 기기의 창 없는 웹 셸(`web-…`) — 폰·요약기가 띄운 것. 어느 방에도 안 서니
    /// 사이드바가 따로 한 줄로 알린다.
    pub(crate) local_web_shells: Vec<WebShell>,
    pub(crate) last_refresh: Option<std::time::Instant>,
    /// 마지막으로 읽은 machines 캐시 세대. 바뀌면 1초 스로틀을 건너뛴다.
    pub(crate) last_generation: u64,
    /// 기계 메뉴 항목의 hit rect(다른 메뉴와 같은 규칙 — 매 paint 재생성).
    pub(crate) btn_rects: Vec<(MachinesColBtn, (f32, f32, f32, f32))>,
    /// 이사가 도는 중인 (pane, 진행 문구) — 워커가 단계마다 갱신한다. 한 번에 하나.
    pub(crate) busy: Option<(String, String)>,
    /// 마지막 이사 결과 — (pane, 성공 여부, 문구).
    pub(crate) note: Option<(String, bool, String)>,
    /// 도는(또는 막 끝난) 이사의 체크리스트 — Info 「다른 기계」의 그 기계 줄 밑에
    /// 선다. 끝나고 잠시 뒤 걷힌다(그리는 쪽이 판정).
    pub(crate) progress: Option<MigrateProgress>,
    /// 다른 기기 칸의 응답 완료 관찰자 — 열린 거울과 원격 목록이 함께 쓴다(`chrome::pump_remote_completions`).
    pub(crate) remote_done: crate::agent_transitions::RemoteObserver,
    /// 마지막 표본의 원격 칸들. 열쇠는 기기 경로와 surface_key 다.
    pub(crate) remote_seats: Vec<RemoteSeat>,
    /// 거울 없이 끝난 원격 칸 — 거울이 생기면 그 칸의 읽지 않음으로 옮겨 간다.
    pub(crate) remote_unread: std::collections::HashSet<String>,
    /// 방을 보러 와 깜빡임을 멈춘 원격 칸.
    pub(crate) remote_quiet: std::collections::HashSet<String>,
    /// 그릴 표시 — (기기 라벨, 원격 %id) → 깜빡임 멈춤. 거울의 읽지 않음까지 합친 값이다.
    pub(crate) done_marks: std::collections::HashMap<(String, String), bool>,
    pub(crate) marks_at: Option<std::time::Instant>,
}

/// 원격 칸 한 자리의 신원 — 번호(`%N`)는 재사용되므로 surface_key 로 가른다.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RemoteSeat {
    pub(crate) key: String,
    pub(crate) label: String,
    pub(crate) remote_id: String,
    pub(crate) surface_key: Option<String>,
    pub(crate) session_id: Option<String>,
    pub(crate) notifications_owned: bool,
    pub(crate) notice: Option<(u64, bool)>,
    pub(crate) notice_report: Option<u64>,
    pub(crate) name: String,
    /// 알림 본문 재료 — 그 칸 학생이 마지막에 한 말(원본 행의 `last_reply`).
    pub(crate) detail: String,
    /// 알림 제목 재료 — 그 칸의 세션 이름(원본 행의 `title`).
    pub(crate) session: String,
}

impl MachinesColState {
    /// 원격 칸이 끝났는데 아직 안 봤는가. 값은 깜빡임을 멈췄는가.
    pub(crate) fn done_mark(&self, label: &str, remote_id: &str) -> Option<bool> {
        self.done_marks.get(&(label.to_string(), remote_id.to_string())).copied()
    }
}

/// 이사 단계 이름 — 워커의 보고 번호와 짝(session.rs `migrate_worker`, 마지막은 GUI).
pub(crate) const MIGRATE_STAGES: [&str; 5] = [
    "저쪽 폴더 확인",
    "캐릭터 끄기",
    "대화 옮기기",
    "저쪽에 자리 만들기",
    "켜기",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum MigrateStageState {
    Pending,
    Running,
    Done,
    Skipped,
    Failed,
}

/// 이사 하나의 진행 — 단계마다 (상태, 한 줄 메모). `reply` 는 소켓(CLI·보드)이
/// 최종 결과를 기다리는 창구로, `migrate_finish` 가 끝에서 보낸다.
pub(crate) struct MigrateProgress {
    pub(crate) pane: String,
    /// 목적지 기계의 명부 라벨 — Info 의 어느 줄 밑에 설지.
    pub(crate) machine: String,
    pub(crate) student: String,
    pub(crate) stages: Vec<(MigrateStageState, String)>,
    /// (끝난 시각, 성공 여부). None 이면 아직 도는 중.
    pub(crate) finished: Option<(std::time::Instant, bool)>,
    pub(crate) reply: Option<std::sync::mpsc::Sender<std::result::Result<String, String>>>,
}

impl MigrateProgress {
    pub(crate) fn new(
        pane: &str,
        machine: &str,
        student: &str,
        reply: Option<std::sync::mpsc::Sender<std::result::Result<String, String>>>,
    ) -> Self {
        Self {
            pane: pane.to_string(),
            machine: machine.to_string(),
            student: student.to_string(),
            stages: MIGRATE_STAGES
                .iter()
                .map(|_| (MigrateStageState::Pending, String::new()))
                .collect(),
            finished: None,
            reply,
        }
    }
}

#[derive(Clone)]
pub(crate) struct MachinesColMachine {
    pub(crate) label: String,
    pub(crate) online: bool,
    pub(crate) ago_secs: Option<u64>,
    /// 그 기계 프로그램이 낡았나(repo-sync 창구 없음) — 변경 실은 이사가 선다.
    pub(crate) outdated: bool,
    /// 이 기계로 이사 간 학생(로컬에 원격 링크 pane 이 있는 것) — 데려오기 가능.
    pub(crate) mirrored: Vec<MachinesColRow>,
    /// 그 기계 자체의 pane — 이 맥북에 자리가 없어 버튼이 안 붙는다. 그 기계에서
    /// 닫힌(되살리기 대열의) pane 은 여기 안 선다 — 개수만 `closed` 에.
    pub(crate) remote: Vec<MachinesColRow>,
    /// 그 기계에서 닫힌 pane 수 — 화면엔 없는데 목록에 서 있으면 「하나도 없는데
    /// 왜 뜨나」가 된다(2026-09-07 지적). 흐린 한 줄로 개수만 알린다.
    pub(crate) closed: usize,
    /// 그 기계의 창 없는 웹 셸. 폰에는 보이는데 PC 에는 안 보여 22개가 쌓이도록
    /// 몰랐다(2026-09-28 지적) — 보고 닫을 수 있게 따로 싣는다.
    pub(crate) web_shells: Vec<WebShell>,
    pub(crate) link: MachineLink,
}

/// 그 기기의 연결 기록(`machines::snapshot` 의 `link`). 끊긴 기기가 목록에서 사라지는 대신
/// 왜 끊겼는지를 말하는 재료다.
#[derive(Clone, Default, Debug, PartialEq)]
pub(crate) struct MachineLink {
    pub(crate) reason: String,
    /// 실패 원문 한 줄(ssh stderr·연결 오류). 「모름」일 때 사람이 볼 마지막 단서다.
    pub(crate) detail: String,
    pub(crate) last_ok_ms: Option<u64>,
    /// 마지막으로 닿았을 때 열려 있던 방 수.
    pub(crate) rooms: usize,
    /// 명부에서 빠져 이유만 남은 기기.
    pub(crate) gone: bool,
    /// 재시작 전에 보던 이 기기 방 중 다시 열기를 기다리는 수(`session/view_rooms.rs`).
    pub(crate) views: usize,
    /// 바뀐 순간들, 새 것이 앞 — (epoch ms, 붙음인가, 이유).
    pub(crate) events: Vec<(u64, bool, String)>,
    /// 무엇이 꺼졌나 — 「카사텀 꺼짐」·「기기 꺼짐」·「카사데스크 꺼짐」. 모르면 빈 값.
    pub(crate) verdict: String,
    /// 그 판정을 풀어 쓴 본문 한 줄.
    pub(crate) verdict_note: String,
    /// 앱엔 안 닿아도 기기 자체는 켜져 있나(ssh·화면 서비스가 답함). 모르면 None.
    pub(crate) host_on: Option<bool>,
}

/// 창 없는 웹 셸 한 줄. `job` 이 없으면 프롬프트에서 쉬는 빈 셸이다.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WebShell {
    pub(crate) id: String,
    pub(crate) cwd: String,
    pub(crate) job: Option<String>,
}

#[derive(Clone)]
pub(crate) struct MachinesColRow {
    pub(crate) background: bool,
    /// 뒤에서 도는 일이 무엇인지.
    pub(crate) behind: Option<crate::agent_state::Behind>,
    pub(crate) done_until_ms: Option<u64>,
    /// 로컬 surface id. 원격 전용 행은 빈 문자열(이사 대상이 못 된다).
    pub(crate) pane: String,
    /// Source device pane id (`%N`), also retained by existing mirrors.
    pub(crate) remote_id: String,
    /// 원격 pane 의 작업 폴더 — 거울의 링크 정체에 실어야 재접속 따라잡기가 레포를 안다.
    pub(crate) remote_cwd: String,
    pub(crate) name: String,
    pub(crate) title: String,
    pub(crate) status: String,
    /// 소속 방 표시명(사이드바 규칙: 손수 붙인 이름 → 폴더 꼬리). 같은 값끼리
    /// 이어 앉히고 바뀌는 자리에 방 머리줄을 그린다. 빈값 = 방 미상.
    pub(crate) room: String,
    /// 저쪽에서 닫힌 pane(되살리기 대열) — 거울 행에만 뜬다: 원격 목록은 닫힌 것을
    /// 아예 안 세우지만, 이쪽 거울은 pane 이 남아 있어 「닫힘」으로 표시한다.
    pub(crate) closed: bool,
    /// 원본 기기 방 안의 칸 `[x, y, w, h]`(0..1). 사이드바가 그 방을 본기기처럼
    /// 배치도로 그리는 재료 — 이전 버전 기기는 안 실어 주므로 그때는 칸을 고르게 나눈다.
    pub(crate) rect: Option<[f32; 4]>,
    /// 원본 기기의 방(창) 번호 — 방 묶기의 정본. 이름은 바뀌어도 번호는 그 방이다.
    pub(crate) window: Option<u64>,
    /// 이 pane 이 어느 바깥 pane 의 탭인가(원격 id). 탭은 바깥 칸과 자리를 함께 쓴다.
    pub(crate) tab_of: Option<String>,
    /// 기다림의 종류(`permission`·`question`·`idle`) — 보드의 같은 칸. `status` 는 셋을
    /// 모두 `waiting` 한 낱말로 뭉개므로, 주황으로 부를지는 이 칸이 가른다.
    /// 안 보내는 이전 버전 기계에서는 None.
    pub(crate) attention_kind: Option<String>,
    /// 오류로 멈춘 턴의 문구(그 기기 board 의 `error`). 사이드바 줄 둘째 줄이 「입력 대기」 대신 이것을 말한다.
    pub(crate) error: Option<String>,
    /// 원본 기기 칸에서 도는 프로그램 낱말(`/term/panes` 의 `program`) — 얼굴 없는 칸의 아이콘. 이전 버전 기기는 None.
    pub(crate) program: Option<&'static str>,
    /// 원본 칸의 `surface_key` — 칸 번호와 달리 그 기기가 다시 켜져도 남의 칸이 받지 않는다. 이전 버전 기기는 None.
    pub(crate) surface_key: Option<String>,
}

impl MachinesColRow {
    /// 사람 손이 있어야 풀리는 기다림인가 — 승인·질문뿐이다. 60초 방치(`idle`)는
    /// 「답을 마치고 다음 지시를 기다림」이라 쉬는 것과 다르지 않아 주황으로 안 부른다
    /// (`agent_state::AgentState::needs_you` 와 같은 규칙). 종류가 없으면 승인 근거도 없다.
    pub(crate) fn needs_you(&self) -> bool {
        !self.closed
            && matches!(self.status.as_str(), "waiting" | "attention" | "blocked")
            && self.attention_kind.as_deref()
                .and_then(crate::agent_state::WaitKind::parse)
                .is_some_and(crate::agent_state::WaitKind::needs_you)
    }
}

#[derive(Clone, PartialEq)]
pub(crate) enum MachinesColBtn {
    Send {
        pane: String,
        label: String,
    },
    Bring {
        pane: String,
    },
    /// 그 기기 화면 보기 — 이 창의 화면 칸(`docs/screen-stream.md`). 바깥 화면공유(vnc)·KVM 웹 문은 걷었다 —
    /// 칸 밖으로 새 창·웹이 떠서 느렸고 칸 하나로 보자고 했다(2026-11-16 · 11-18).
    ScreenMirror {
        label: String,
    },
    /// 방 펼치기 — 그 기계 학생 pane 전부를 이 창의 거울로(원격 방마다 새 창).
    Unfold {
        label: String,
    },
    /// 사이드바에서 그 기기 절을 치운다 — 화면만, 거울·원본 작업은 그대로(`sidebar_navigation/hidden_devices.rs`).
    HideDevice {
        label: String,
    },
    /// 거울 — 그 기계 pane **하나**를 활성 pane 옆에 거울로 앉힌다. 방 펼치기가
    /// 기계 단위라 학생 하나만 보고 싶을 때 창이 통째로 늘던 것의 짝(2026-09-02
    /// 지시 「이사탭을 remote로 개편해서 미러링」).
    Mirror {
        label: String,
        remote_id: String,
        name: String,
        cwd: String,
    },
}

/// 지금 보는 칸 메뉴 항목.
///
/// 테마를 고르면 **같은 자리에서 목록만** 그 테마의 캐릭터로 바뀐다. 2단 팝업을
/// 옆으로 겹치지 않는 이유는 인포 칼럼이 좁아서다 — 겹치면 두 번째 단이 화면 밖으로
/// 나가거나 본문을 덮는다.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum PaneMenuItem {
    /// 테마 목록 단으로 들어간다(「학생 바꾸기 ›」).
    Themes,
    /// 테마 id. 누르면 그 테마의 캐릭터 목록으로 들어간다.
    Theme(String),
    /// 캐릭터 이름. 누르면 그 pane 의 학생이 바뀐다(대화는 안 끊긴다).
    Character(String),
    /// 테마 목록으로 되돌아간다.
    Back,
    /// 첫 단으로 되돌아간다.
    Root,
    /// 이 pane 의 학생을 그 기계(명부 라벨)로 보낸다 — 이사.
    Send(String),
    /// 이사 간 학생을 이 맥북으로 데려온다.
    Bring,
    /// 그 pane 으로 간다.
    Focus,
    /// 크게 보기 토글.
    Zoom,
    /// 그려서 보기 ↔ 풀스크린으로 보기(학생 pane 만, chat_view.rs).
    ChatView,
    /// pane 닫기 — 되살리기(⌘⇧T)로 되돌릴 수 있다.
    Close,
}

/// 학생 줄 우클릭 메뉴의 단. 첫 단에 이사·가기·닫기가 서고, 학생 바꾸기는 테마 →
/// 캐릭터 두 단을 더 들어간다(2026-09-07 지시 「테마목록만 뜨는데 메뉴를 여러가지」).
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum PaneMenuPage {
    Root,
    Themes,
    Theme(String),
}

#[derive(Clone, Default)]
pub(crate) struct PaneMenuScroll {
    pub(crate) first: usize,
    pub(crate) max: usize,
}

#[derive(Clone)]
pub(crate) struct PaneMenu {
    pub(crate) anchor: (f32, f32),
    pub(crate) pane: String,
    pub(crate) surface: Option<String>,
    pub(crate) remote: Option<String>,
    pub(crate) chat: Option<bool>,
    pub(crate) page: PaneMenuPage,
    pub(crate) scroll: PaneMenuScroll,
}

pub(crate) struct InfoState {
    /// 맨 위 「지금 보는 칸」 카드 — 감시 스레드와 함께 쥐는 자리, 렌더가 읽는 사본, 그 버전 번호, 누르는 줄.
    pub(crate) focus: std::sync::Arc<crate::info_focus::FocusShared>,
    pub(crate) focus_view: crate::info_focus::Seen,
    pub(crate) focus_rev: u64,
    pub(crate) focus_rects: Vec<(crate::info_focus::FocusHit, (f32, f32, f32, f32))>,
    /// 그 칸이 전체 화면(alt screen)인가 — 칸 종류를 「전체 화면 · vim」 으로 적는다.
    pub(crate) focus_alt: bool,
    pub(crate) selected_pane: Option<String>,
    pub(crate) navigation: crate::sidebar_navigation::NavigationState,
    /// 이사 탭 본문 상태. App 필드가 아니라 여기 있는 건 병렬 작업 규칙 때문이다
    /// (struct App 정의는 충돌 핫스팟 — 탭 상태는 탭 선택과 같은 집에 있어도
    /// 자연스럽다).
    pub(crate) machines_col: MachinesColState,
    pub(crate) snap: std::sync::Arc<std::sync::Mutex<crate::info::InfoSnap>>,
    /// 렌더가 읽는 사본. 매 프레임 `snap` 을 잠가 통째로 clone 하면 프로세스가
    /// 수십이면 프레임마다 그만큼의 String 할당이 도는데, 실제 내용은 1.5초에
    /// 한 번만 바뀐다 — `rev` 가 올라갔을 때만 옮겨 담는다.
    pub(crate) view: crate::info::InfoSnap,
    /// 워커가 새 스냅샷을 넣을 때마다 증가. GUI 는 `seen_rev` 와 비교만 한다.
    pub(crate) rev: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub(crate) seen_rev: u64,
    /// 포트가 응답한 제목 캐시(워커가 채운다).
    pub(crate) sites: crate::info::SiteCache,
    pub(crate) busy: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(crate) last_refresh: Option<std::time::Instant>,
    /// 지금 목록이 어느 pane 집합의 것인지 — pane 이 열리거나 닫히면 달라져
    /// 즉시 재수집을 트리거한다.
    pub(crate) key: String,
    pub(crate) scroll: f32,
    /// 직전 프레임에 이 패널이 차지한 영역 `(x, y, w, h)`. 커서가 여기 있는 동안은
    /// 새 스냅샷을 렌더 사본으로 옮기지 않는다 — 항목이 생기거나 사라지면 아래
    /// 행들이 밀려 **누르려던 것이 손가락 밑에서 달아나기** 때문이다. 한 프레임
    /// 늦은 값이지만 패널 위치는 거의 안 변해 판정에 충분하다.
    pub(crate) panel_rect: Option<(f32, f32, f32, f32)>,
    /// 동결이 시작된 시각. 커서가 패널을 떠나면 비운다. `CursorLeft` 를 안 받으므로
    /// 커서 좌표는 창을 떠나도 마지막 자리에 남는다 — 패널 위에 마우스를 얹어 둔 채
    /// 자리를 뜨면 목록이 영영 굳는다. 그래서 동결에 시한을 둔다.
    pub(crate) frozen_since: Option<std::time::Instant>,
    /// 직전 프레임에 잰 본문 전체 높이. 되살리기 × 를 연달아 누를 때 스크롤 상한을
    /// 이 값으로 붙잡아 둔다 — 항목이 빠지면 높이가 줄고 그만큼 목록이 위로 딸려
    /// 올라와, 다음 × 가 손가락 밑에서 달아난다.
    pub(crate) content_h: f32,
    /// 「카드·내 프롬프트」 와 「결과물·Git」 사이 경계 — 높이 비율·끌기·아래 영역 스크롤.
    pub(crate) split: crate::info_split::Split,
    /// 올리면 뜨는 말 — 「—」 값의 까닭·이름표 설명. 렌더가 칼럼을 그린 뒤 커서 아래 것을 띄운다.
    pub(crate) tip_rects: Vec<(String, (f32, f32, f32, f32))>,
    pub(crate) focus_card_rect: Option<(f32, f32, f32, f32)>,
    pub(crate) focus_menu_rect: Option<(f32, f32, f32, f32)>,
    pub(crate) pane_menu: Option<PaneMenu>,
    pub(crate) pane_menu_rects: Vec<(PaneMenuItem, (f32, f32, f32, f32))>,
    /// 기계 메뉴 — `(x, y, 명부 라벨)`. 항목 rect 는 `machines_col.btn_rects`.
    pub(crate) machine_menu: Option<(f32, f32, String)>,
    pub(crate) refresh_rect: Option<(f32, f32, f32, f32)>,
}

impl Default for InfoState {
    fn default() -> Self {
        Self {
            focus: Default::default(),
            focus_view: Default::default(),
            focus_rev: 0,
            focus_rects: Vec::new(),
            focus_alt: false,
            selected_pane: None,
            navigation: crate::sidebar_navigation::NavigationState::default(),
            machines_col: MachinesColState::default(),
            snap: std::sync::Arc::new(std::sync::Mutex::new(crate::info::InfoSnap::default())),
            view: crate::info::InfoSnap::default(),
            rev: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            seen_rev: 0,
            sites: std::sync::Arc::new(std::sync::Mutex::new(HashMap::new())),
            busy: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            last_refresh: None,
            panel_rect: None,
            frozen_since: None,
            content_h: 0.0,
            split: Default::default(),
            key: String::new(),
            scroll: 0.0,
            tip_rects: Vec::new(),
            focus_card_rect: None,
            focus_menu_rect: None,
            pane_menu: None,
            pane_menu_rects: Vec::new(),
            machine_menu: None,
            refresh_rect: None,
        }
    }
}

/// Sidebar file-tree column. `root` follows the active pane's cwd; `nodes` is
/// the flattened expanded tree (rebuilt only on root/expand change). `drag`/
/// `new`/`selected`/`search_*` carry the in-flight tree interactions; `fs_dirty`
/// /`watch`/`ignored` are the off-GUI-thread live-refresh + gitignore-dim Arcs.
/// `visible`/`w_logical`/`resize` are the column chrome. The `*_rect` fields are
/// per-frame hit targets rebuilt each paint.
#[derive(Default)]
pub(crate) struct FileTreeState {
    pub(crate) drag: Option<FileTreeDrag>,
    pub(crate) new: Option<(bool, String)>,
    pub(crate) new_folder_rect: (f32, f32, f32, f32),
    pub(crate) new_file_rect: (f32, f32, f32, f32),
    pub(crate) new_row_rect: (f32, f32, f32, f32),
    pub(crate) selected: Option<std::path::PathBuf>,
    /// Cmd/Shift-click 다중선택분 — `selected`(primary/anchor)와 합쳐 "현재 선택
    /// 전체". 일괄 휴지통 삭제·우클릭 메뉴 대상. 일반 클릭이면 clear.
    pub(crate) selected_more: std::collections::HashSet<std::path::PathBuf>,
    /// 우클릭 컨텍스트 메뉴 — 열렸으면 메뉴 좌상단(px). `ctx_menu_rects` 는 항목 hit.
    pub(crate) ctx_menu: Option<(f32, f32)>,
    pub(crate) ctx_menu_rects: Vec<(FtMenuAction, (f32, f32, f32, f32))>,
    /// 인라인 이름변경 — (대상 경로, 편집 중 텍스트). `new` 와 상호배타.
    pub(crate) rename: Option<(std::path::PathBuf, String)>,
    /// 인라인 입력행(`new`/`rename` 중 열린 쪽) 안 커서(문자 단위). 두 모드가
    /// 동시에 열리지 않으므로 커서도 한 벌이면 된다. `new` 는 늘 빈 버퍼로
    /// 열려 다음 조작에서 0 으로 클램프되지만, `rename` 은 기존 이름을 싣고
    /// 열리므로 그 자리에서 이름 끝을 찍어 준다(`run_ft_menu_action`).
    pub(crate) edit_cursor: usize,
    pub(crate) rename_row_rect: (f32, f32, f32, f32),
    /// 새 항목 생성 부모(우클릭한 폴더). None 이면 트리 root.
    pub(crate) new_parent: Option<std::path::PathBuf>,
    pub(crate) search_active: bool,
    pub(crate) search_query: String,
    /// `search_query` 안 커서(문자 단위).
    pub(crate) search_cursor: usize,
    pub(crate) search_rect: (f32, f32, f32, f32),
    /// 트리 본문의 실제 geometry: (x, start_y, w, visible_h). start_y 는 검색박스
    /// + 빠른파일 섹션(항목 수만큼 동적) 아래로 밀린 트리 첫 행 y. visible_h 는
    /// 상태줄을 뺀 창 끝까지의 본문 높이. 렌더가 매 paint 갱신 → 스크롤 처리가
    /// 이걸로 clamp 해야 동적 헤더 높이를 정확히 반영(하드코딩하면 max_scroll 틀림).
    pub(crate) body_rect: (f32, f32, f32, f32),
    pub(crate) root: Option<std::path::PathBuf>,
    /// 다른 기기의 폴더를 보는 중 — (기기 이름, base). 목록은 저쪽 `/term/tree` 로 받아
    /// `remote_cache` 에 두고, 아직 안 온 폴더는 `remote_pending` 에 적어 두 번 묻지 않는다.
    pub(crate) remote: Option<(String, String)>,
    pub(crate) remote_cache: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, Vec<(String, bool, bool)>>>>,
    pub(crate) remote_pending: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<std::path::PathBuf>>>,
    /// git 레포 앵커 계산의 1-엔트리 캐시: `(pane cwd, 그 cwd 를 감싸는 레포 루트)`.
    /// 앵커는 cwd 부터 위로 `.git` 을 훑으므로 깊이만큼 stat 이 든다 —
    /// `refresh_file_tree` 가 매 프레임 불리니 cwd 가 그대로면 재계산하지 않는다.
    pub(crate) anchor_cache: Option<(std::path::PathBuf, Option<std::path::PathBuf>)>,
    pub(crate) expanded: std::collections::HashSet<std::path::PathBuf>,
    pub(crate) nodes: Vec<FileNode>,
    pub(crate) fs_dirty: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(crate) watch: std::sync::Arc<std::sync::Mutex<Vec<std::path::PathBuf>>>,
    pub(crate) watch_started: bool,
    pub(crate) ignored: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    pub(crate) hover: Option<std::path::PathBuf>,
    pub(crate) scroll: f32,
    pub(crate) rects: Vec<(std::path::PathBuf, (f32, f32, f32, f32))>,
    /// 트리 위 「..」 줄 — (셸을 옮길 윗 폴더, 자리). 셸 칸이 아니면 None. 매 paint 재생성.
    pub(crate) up_rect: Option<(std::path::PathBuf, (f32, f32, f32, f32))>,
    /// 올린 폴더 줄의 「셸을 이 폴더로」 단추 — 줄 누름보다 먼저 본다. 매 paint 재생성.
    pub(crate) cd_rects: Vec<(std::path::PathBuf, (f32, f32, f32, f32))>,
    /// "빠른 파일" 고정 섹션(트리 최상단)의 행 hit rect: (파일 경로, 논리 rect).
    /// 개인/프로젝트 CLAUDE.md·프로젝트 MEMORY.md 로의 원클릭. 스크롤과 무관하게
    /// 고정 위치라 별도 벡터로 둔다(스크롤하는 `rects` 와 분리). 매 paint 재생성.
    pub(crate) quick_rects: Vec<(std::path::PathBuf, (f32, f32, f32, f32))>,
    // Reading a document must not replace the terminal whose instructions it describes.
    pub(crate) instruction_pane: Option<String>,
    pub(crate) instruction_launches: std::collections::HashMap<String, String>,
    pub(crate) instruction_cache: Option<(std::time::Instant, String, Vec<(String, Option<std::path::PathBuf>, &'static str)>)>,
    pub(crate) visible: bool,
    pub(crate) w_logical: f32,
    pub(crate) resize: Option<(f32, f32)>,
}

/// 한 pane 이 **지금 돌리고 있는** 서브에이전트·백그라운드 셸. 훅이 시작·종료를
/// 직접 보고한 것이라, 화면에도 transcript 에도 안 물어보고 안다.
///
/// 원래는 transcript 꼬리 64KB 를 읽어 `tool_use`(런치)와 `tool_result`(회수)를
/// 짝지어 알아냈다. 그 방식은 **세션이 커지면 조용히 눈이 먼다** — 런치 기록이
/// 창 밖으로 밀려나면 짝이 안 맞아 in-flight 인 줄을 모른다. 실측(2026-08-11):
/// 3.8MB 세션은 7건이 잡혔는데 8.3MB·24MB 세션은 0건이었다. 하필 **오래 기다리는
/// 작업일수록 안 보이는** 쪽으로 틀리니, 진행 표시가 가장 필요한 자리에서 꺼졌다.
/// 훅은 그 순간 한 번 오고 끝이라 세션 크기와 무관하다(Orca 의 「상태는 훅에서
/// 온다」와 같은 자리).
///
/// 값이 `(라벨, 겹친 수)` 인 이유: 설명이 같은 작업을 동시에 여럿 띄울 수 있어서다
/// (`Task` 셋을 같은 프롬프트로 부르는 fan-out). 키만 지우면 아직 도는 형제까지
/// 함께 사라지므로 세어서 0 일 때만 뺀다.
#[derive(Default, Clone)]
pub(crate) struct HookActivity {
    pub(crate) subagents: HashMap<String, (String, u32)>,
    pub(crate) background: HashMap<String, (String, u32)>,
}

impl HookActivity {
    /// 라벨을 화면 순서대로 — 맵은 순서가 없으니 정렬해 프레임마다 흔들리지 않게.
    pub(crate) fn labels(map: &HashMap<String, (String, u32)>) -> Vec<String> {
        let mut v: Vec<String> = map.values().map(|(l, _)| l.clone()).collect();
        v.sort();
        v.dedup();
        v
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.subagents.is_empty() && self.background.is_empty()
    }

    /// 훅 한 건을 반영한다. `phase` 는 `start`|`end`|`clear`, `kind` 는
    /// `subagent`|`background` — 값은 소켓 입구(`methods.rs`)에서 이미 좁혔다.
    pub(crate) fn apply(&mut self, phase: &str, kind: &str, key: &str, label: &str) {
        let slot = match kind {
            "subagent" => &mut self.subagents,
            _ => &mut self.background,
        };
        match phase {
            "start" => {
                // 라벨은 시작할 때만 온다(종료 훅은 설명을 안 실어 준다). 같은 키가
                // 다시 시작하면 세기만 올리고 처음 라벨을 지킨다 — 두 번째가 비어도
                // 화면에서 이름이 사라지지 않게.
                let e = slot
                    .entry(key.to_string())
                    .or_insert_with(|| (String::new(), 0));
                if e.0.is_empty() {
                    e.0 = if label.is_empty() {
                        key.to_string()
                    } else {
                        label.to_string()
                    };
                }
                e.1 += 1;
            }
            "end" => {
                // 모르는 키의 `end` 는 흘린다 — 앱이 도중에 떠서 시작을 못 본 경우가
                // 정상적으로 있다. 여기서 만들어 두면 없는 작업이 화면에 남는다.
                if let Some(e) = slot.get_mut(key) {
                    e.1 = e.1.saturating_sub(1);
                    if e.1 == 0 {
                        slot.remove(key);
                    }
                }
            }
            _ => slot.clear(), // "clear" — 그 kind 통째. `end` 를 놓친 것까지 함께 걷힌다.
        }
    }
}

#[cfg(test)]
mod hook_activity_tests {
    use super::*;

    #[test]
    fn start_and_end_pair_up_by_key() {
        let mut a = HookActivity::default();
        a.apply("start", "subagent", "toolu_1", "진행 조사");
        assert_eq!(HookActivity::labels(&a.subagents), vec!["진행 조사"]);
        a.apply("end", "subagent", "toolu_1", "");
        assert!(a.is_empty(), "짝이 맞으면 아무것도 안 남는다");
    }

    #[test]
    fn same_key_twice_needs_two_ends() {
        // 설명이 같은 작업을 동시에 여럿 띄우는 fan-out. 키만 지우면 아직 도는
        // 형제까지 사라지므로 세어야 한다.
        let mut a = HookActivity::default();
        a.apply("start", "subagent", "toolu_x", "코드 훑기");
        a.apply("start", "subagent", "toolu_x", "코드 훑기");
        a.apply("end", "subagent", "toolu_x", "");
        assert_eq!(
            HookActivity::labels(&a.subagents),
            vec!["코드 훑기"],
            "하나 끝났다고 둘 다 사라지면 안 된다"
        );
        a.apply("end", "subagent", "toolu_x", "");
        assert!(a.is_empty());
    }

    #[test]
    fn unknown_end_is_ignored() {
        // 앱이 나중에 떠서 시작을 못 본 작업의 종료. 여기서 항목을 만들면 이미 끝난
        // 일이 「도는 중」으로 화면에 남는다.
        let mut a = HookActivity::default();
        a.apply("end", "subagent", "toolu_ghost", "");
        assert!(a.is_empty());
    }

    #[test]
    fn clear_wipes_only_its_kind() {
        // 턴이 끝나면(Stop) 서브에이전트는 안 남지만 백그라운드 셸은 계속 산다.
        let mut a = HookActivity::default();
        a.apply("start", "subagent", "toolu_1", "조사");
        a.apply("start", "background", "toolu_2", "cargo build");
        a.apply("clear", "subagent", "-", "");
        assert!(a.subagents.is_empty());
        assert_eq!(HookActivity::labels(&a.background), vec!["cargo build"]);
    }

    #[test]
    fn label_falls_back_to_key_and_survives_a_blank_restart() {
        let mut a = HookActivity::default();
        a.apply("start", "background", "toolu_9", "");
        assert_eq!(HookActivity::labels(&a.background), vec!["toolu_9"]);
        let mut b = HookActivity::default();
        b.apply("start", "subagent", "toolu_8", "첫 라벨");
        b.apply("start", "subagent", "toolu_8", "");
        assert_eq!(HookActivity::labels(&b.subagents), vec!["첫 라벨"]);
    }
}

/// pane 의 하네스 기록에서 읽은 턴 상태와, 그 판정을 낸 파일 모습. 모습이 같으면
/// 다시 읽지 않는다 — 틱마다 stat 하나로 끝난다.
pub(crate) struct TurnObservation {
    pub(crate) state: crate::transcript::TurnState,
    pub(crate) completion: Option<u64>,
    pub(crate) questions: crate::transcript::Questions,
    pub(crate) path: std::path::PathBuf,
    pub(crate) len: u64,
    pub(crate) mtime: Option<std::time::SystemTime>,
    /// 마지막 활동이 오류였나(라벨·세기). 새 활동이 붙으면 None.
    pub(crate) error: Option<crate::transcript::HarnessError>,
    /// 지금 무엇을 하는 중인지 한 줄(`snapshot_from_tail` 의 intent).
    pub(crate) intent: String,
    /// 꼬리에서 본 뒤 작업(서브에이전트·백그라운드)이 아직 안 돌아왔나.
    pub(crate) bg: bool,
    pub(crate) behind: Option<crate::agent_state::Behind>,
    /// 마지막 턴이 스스로 깨어날 예약을 걸고 끝났나(`transcript::continues`).
    pub(crate) continues: bool,
}

/// 훅이 알린 턴 경계 — UserPromptSubmit 이 열고 Stop 이 닫는다. 기록보다 먼저 온다(ms)
/// 고, 기록이 닫는 줄을 못 남기고 끝나도 Stop 은 온다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HookTurn {
    Open,
    Closed,
}

/// 열린 턴의 신호(훅 박동·훅 턴 경계·기록 mtime 중 가장 새것)가 이만큼 조용하고 PTY 출력
/// 박동도 없으면 「열린 턴」을 더는 믿지 않는다. 하네스는 턴을 닫는 줄을 못 남기고 끝날 때가
/// 있다 — 도구 결과 뒤 답 없이 프롬프트로 돌아간 경우(API 오류·빈 답). 그러면 기록은 영영
/// 「열림」이고 미니맵·헤더 바·보드가 다 「일하는 중」으로 굳는다(2026-09-17 시오: 5분째
/// 프롬프트인데 걷고 있었다). 긴 빌드 도구는 출력 박동이 살려 둔다. 규칙은 `agent_state::turn_open`.
pub(crate) const TURN_STALE: std::time::Duration = std::time::Duration::from_secs(90);

impl TurnObservation {
    /// 이 판정을 낸 기록이 `TURN_STALE` 넘게 안 바뀌었나. mtime 을 모르면 낡은 것으로 친다.
    pub(crate) fn stale(&self) -> bool {
        self.mtime
            .and_then(|m| m.elapsed().ok())
            .is_none_or(|age| age >= TURN_STALE)
    }
}

/// 보드 쪽이 쓰는 같은 판정 — 기록 파일의 mtime 으로.
pub(crate) fn transcript_stale(path: &std::path::Path) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_none_or(|age| age >= TURN_STALE)
}

/// 판정·대기·읽지 않음을 같은 허브에서 읽어 알림과 미니맵이 어긋나지 않게 한다.
pub(crate) struct CollabState {
    /// 소켓 동작의 오류 회신이 직전 안내와 구별되어야 한다. 화면에 그리는 알림 상태는 아니다.
    pub(crate) last_notice: Option<(String, std::time::Instant)>,
    pub(crate) attention:
        std::sync::Arc<std::sync::Mutex<HashMap<String, crate::stream::AttentionFlag>>>,
    /// pane → 훅이 보고한 in-flight. `attention` 과 같이 socket `PtyBackend` 와 Arc
    /// 공유 — 쓰는 쪽은 훅(소켓 스레드), 읽는 쪽은 진행 표시(GUI 스레드)다.
    pub(crate) hook_activity: std::sync::Arc<std::sync::Mutex<HashMap<String, HookActivity>>>,
    /// pane 상태의 정본 — 훅·기록·명부·박동을 한 판정으로 모은다(`agent_state`). 헤더 바·
    /// 사이드바·미니맵·보드·펫이 전부 이것을 읽어 서로 다른 말을 하지 않는다. socket
    /// `PtyBackend` 와 Arc 공유 — 훅 핸들러가 쓰고 GUI 틱과 보드 빌더가 읽는다.
    pub(crate) hub: std::sync::Arc<crate::agent_state::StateHub>,
    #[allow(dead_code)] // board badge count — bumped, render/clear lands with sidebar work
    pub(crate) unread: u32,
}

impl Default for CollabState {
    /// `attention`·`hook_activity` 는 허브 것의 **같은 Arc** 다. `#[derive(Default)]` 로 두면
    /// 셋이 따로 만들어져 훅이 적은 승인 표식을 판정이 영영 못 본다.
    fn default() -> Self {
        let hub = std::sync::Arc::new(crate::agent_state::StateHub::default());
        Self {
            last_notice: None,
            attention: hub.attention.clone(),
            hook_activity: hub.hook_activity.clone(),
            hub,
            unread: 0,
        }
    }
}
