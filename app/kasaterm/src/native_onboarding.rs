//! 첫 실행 흐름의 네이티브 상태와 wgpu 페인터.
//!
//! 터미널 프로필·폰트 탐색은 느리고 프로세스까지 띄울 수 있어 작업 스레드에서 한
//! 번만 채운다. 프레임은 `State`의 Arc 스냅샷만 읽고, 로그인만 1초 간격으로 캐시를
//! 다시 확인한다.

use super::*;
use crate::shortcuts::Shortcut;

pub(crate) type Rect = (f32, f32, f32, f32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AuthStatus {
    LoggedIn,
    LoggedOut,
    Checking,
    NotInstalled,
}

#[derive(Clone, Debug)]
pub(crate) struct AuthInfo {
    status: AuthStatus,
    account: Option<String>,
}

impl AuthInfo {
    fn load(provider: AccountProvider) -> Self {
        match provider {
            AccountProvider::Claude => {
                let mut ids = vec![String::new()];
                ids.extend(
                    socket::read_claude_accounts()
                        .into_iter()
                        .map(|account| account.id),
                );
                let probes: Vec<_> = ids
                    .iter()
                    .map(|id| (id, settings::auth_probe(id)))
                    .collect();
                if let Some((id, probe)) = probes.iter().find_map(|(id, probe)| {
                    probe
                        .as_ref()
                        .filter(|value| value.logged_in)
                        .map(|value| (*id, value))
                }) {
                    let account = if !probe.org.is_empty() && !probe.org.contains(&probe.email) {
                        Some(probe.org.clone())
                    } else if !probe.email.is_empty() {
                        Some(probe.email.clone())
                    } else {
                        settings::account_identity(id)
                    };
                    return Self {
                        status: AuthStatus::LoggedIn,
                        account,
                    };
                }
                let installed = onboarding::command_available("claude");
                Self {
                    status: if installed && probes.iter().any(|(_, probe)| probe.is_none()) {
                        AuthStatus::Checking
                    } else if installed {
                        AuthStatus::LoggedOut
                    } else {
                        AuthStatus::NotInstalled
                    },
                    account: None,
                }
            }
            AccountProvider::Codex => {
                let mut ids = vec![String::new()];
                ids.extend(
                    socket::read_codex_accounts()
                        .into_iter()
                        .map(|account| account.id),
                );
                if let Some(id) = ids.iter().find(|id| settings::codex_logged_in(id)) {
                    return Self {
                        status: AuthStatus::LoggedIn,
                        account: settings::codex_identity(id),
                    };
                }
                Self {
                    status: if onboarding::command_available("codex") {
                        AuthStatus::LoggedOut
                    } else {
                        AuthStatus::NotInstalled
                    },
                    account: None,
                }
            }
        }
    }

    fn logged_in(&self) -> bool {
        self.status == AuthStatus::LoggedIn
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ShellChoice {
    id: String,
    label: String,
    path: String,
}

#[derive(Clone, Debug)]
pub(crate) struct Data {
    platform: &'static str,
    imports: Arc<Vec<onboarding::ImportSource>>,
    fonts: Arc<Vec<String>>,
    font_family: Option<String>,
    restart_required: bool,
    shells: Arc<Vec<ShellChoice>>,
    selected_shell: String,
    claude: AuthInfo,
    codex: AuthInfo,
}

impl Default for Data {
    fn default() -> Self {
        Self {
            platform: platform_key(),
            imports: Arc::new(Vec::new()),
            fonts: Arc::new(Vec::new()),
            font_family: None,
            restart_required: false,
            shells: Arc::new(Vec::new()),
            selected_shell: String::new(),
            claude: AuthInfo {
                status: AuthStatus::Checking,
                account: None,
            },
            codex: AuthInfo {
                status: AuthStatus::Checking,
                account: None,
            },
        }
    }
}

impl Data {
    fn load() -> Self {
        let platform = platform_key();
        let shells: Vec<ShellChoice> = available_shells()
            .into_iter()
            .map(|(label, _, path)| ShellChoice {
                id: shell_id(label).to_string(),
                label: label.to_string(),
                path,
            })
            .collect();
        let selected_path = socket::read_default_shell().unwrap_or_default();
        let selected_shell = shells
            .iter()
            .find(|choice| choice.path.eq_ignore_ascii_case(&selected_path))
            .map(|choice| choice.id.clone())
            .unwrap_or(selected_path);
        Self {
            platform,
            imports: Arc::new(if matches!(platform, "macos" | "windows") {
                onboarding::import_sources()
            } else {
                Vec::new()
            }),
            fonts: Arc::new(onboarding::font_families()),
            font_family: onboarding::current_font_family(),
            restart_required: onboarding::font_restart_required(),
            shells: Arc::new(shells),
            selected_shell,
            claude: AuthInfo::load(AccountProvider::Claude),
            codex: AuthInfo::load(AccountProvider::Codex),
        }
    }

    fn auth(&self, provider: AccountProvider) -> &AuthInfo {
        match provider {
            AccountProvider::Claude => &self.claude,
            AccountProvider::Codex => &self.codex,
        }
    }

    fn auth_mut(&mut self, provider: AccountProvider) -> &mut AuthInfo {
        match provider {
            AccountProvider::Claude => &mut self.claude,
            AccountProvider::Codex => &mut self.codex,
        }
    }
}

fn platform_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(windows) {
        "windows"
    } else {
        "linux"
    }
}

fn shell_id(label: &str) -> &'static str {
    match label {
        "PowerShell 7" => "pwsh",
        "Windows PowerShell" => "powershell",
        "Command Prompt" => "cmd",
        "Git Bash" => "git-bash",
        "WSL" => "wsl",
        _ => "shell",
    }
}

#[derive(Clone, Debug)]
pub(crate) struct State {
    /// 펼친 묶음(설정 묶음 번호). 처음은 에이전트 켜기.
    open: Option<u8>,
    /// 한 번이라도 펼쳐 본 묶음 — 접으면 머리에 체크가 선다.
    visited: [bool; SECTIONS],
    details: [bool; SECTIONS],
    last_imported: Option<String>,
    data: Arc<Data>,
    loaded: bool,
    loading: bool,
    load_generation: Option<u64>,
    auth_poll: Option<(AccountProvider, std::time::Instant, u8, bool)>,
    auth_generation: Option<(u64, AccountProvider)>,
    /// 마법사 셸에서 설치를 돌리는 중인 에이전트 — 설치가 보일 때까지 상태를 다시 읽는다.
    installing: Option<AccountProvider>,
    notice: Option<(bool, String)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            open: Some(2),
            visited: [false, false, true, false, false],
            details: [false; SECTIONS],
            last_imported: None,
            data: Arc::new(Data::default()),
            loaded: false,
            loading: false,
            load_generation: None,
            auth_poll: None,
            auth_generation: None,
            installing: None,
            notice: None,
        }
    }
}

impl State {
    pub(crate) fn shell_path_is_preset(&self, path: &str) -> bool {
        self.data
            .shells
            .iter()
            .any(|choice| choice.path.eq_ignore_ascii_case(path))
    }

    /// 부르는 쪽은 루프 턴마다 부른다 — proxy 는 조회를 띄울 때만 복제한다(`refresh_due` 의 같은 함정).
    pub(crate) fn request_load(&mut self, proxy: &EventLoopProxy<UserEvent>) {
        if self.loading || self.loaded {
            return;
        }
        self.loading = true;
        self.load_generation = Some(request_data(proxy.clone()));
    }

    fn apply_loaded(&mut self, data: Data) {
        self.loaded = true;
        self.loading = false;
        self.load_generation = None;
        self.data = Arc::new(data);
        if self.data.claude.status == AuthStatus::Checking {
            self.auth_poll = Some((
                AccountProvider::Claude,
                std::time::Instant::now() + std::time::Duration::from_secs(1),
                60,
                false,
            ));
        }
    }

    /// 묶음 하나를 펼치거나 접는다 — 한 번에 하나만 펼친다.
    fn toggle(&mut self, section: u8) -> bool {
        if usize::from(section) >= SECTIONS {
            return false;
        }
        self.open = if self.open == Some(section) { None } else { Some(section) };
        self.visited[section as usize] = true;
        self.notice = None;
        true
    }

    /// 설치는 내려받기까지 몇 분 걸린다 — 3초마다 10분 동안 설치됐나 본다.
    fn start_install_poll(&mut self, provider: AccountProvider) {
        self.installing = Some(provider);
        self.auth_poll = Some((provider, std::time::Instant::now() + std::time::Duration::from_secs(3), 200, false));
        self.auth_generation = None;
    }

    fn poll_auth(&mut self, proxy: &EventLoopProxy<UserEvent>) -> bool {
        let Some((provider, due, left, waiting_login)) = self.auth_poll else {
            return false;
        };
        if let Some((generation, pending_provider)) = self.auth_generation {
            let Some(auth) = take_auth_data(generation, pending_provider) else {
                return false;
            };
            self.auth_generation = None;
            let logged_in = auth.logged_in();
            let installing = self.installing == Some(provider);
            let installed = auth.status != AuthStatus::NotInstalled;
            let settled = auth.status != AuthStatus::Checking && (!installing || installed);
            if installing && installed {
                self.installing = None;
                self.notice = Some((true, "설치를 확인했어요. 「켜기」를 누르세요".to_string()));
            }
            let mut data = (*self.data).clone();
            *data.auth_mut(provider) = auth;
            self.data = Arc::new(data);
            if logged_in || left <= 1 || (!waiting_login && settled) {
                if left <= 1 {
                    self.installing = None;
                }
                self.auth_poll = None;
                if waiting_login {
                    self.notice = logged_in.then(|| (true, "로그인을 확인했어요".to_string()));
                }
            } else {
                let wait = if installing { 3 } else { 1 };
                self.auth_poll = Some((
                    provider,
                    std::time::Instant::now() + std::time::Duration::from_secs(wait),
                    left - 1,
                    waiting_login,
                ));
            }
            return true;
        }
        if std::time::Instant::now() < due {
            return false;
        }
        self.auth_generation = Some((request_auth_data(proxy.clone(), provider), provider));
        false
    }

    fn set_font(&mut self, family: String) {
        let mut data = (*self.data).clone();
        data.font_family = Some(family);
        data.restart_required = true;
        self.data = Arc::new(data);
    }

    fn set_imported(&mut self, id: String, restart_required: bool, font_family: Option<String>) {
        self.last_imported = Some(id);
        if restart_required || font_family.is_some() {
            let mut data = (*self.data).clone();
            data.restart_required |= restart_required;
            if let Some(family) = font_family {
                data.font_family = Some(family);
            }
            self.data = Arc::new(data);
        }
    }

    fn set_shell(&mut self, id: String) {
        let mut data = (*self.data).clone();
        data.selected_shell = id;
        self.data = Arc::new(data);
    }

    fn set_notice(&mut self, ok: bool, text: impl Into<String>) {
        self.notice = Some((ok, text.into()));
    }

    fn force_open_for_capture(&mut self, section: u8, details: bool) {
        if usize::from(section) < SECTIONS {
            self.open = Some(section);
            self.visited[section as usize] = true;
            self.details[section as usize] = details;
        }
    }
}

fn import_supported(source: &onboarding::ImportSource) -> bool {
    source.detected && matches!(source.support.as_str(), "full" | "partial")
}

type LoadCell = std::sync::Mutex<Option<(u64, Data)>>;

fn load_cell() -> &'static LoadCell {
    static CELL: std::sync::OnceLock<LoadCell> = std::sync::OnceLock::new();
    CELL.get_or_init(Default::default)
}

fn request_data(proxy: EventLoopProxy<UserEvent>) -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let generation = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::thread::spawn(move || {
        let data = Data::load();
        if let Ok(mut cell) = load_cell().lock() {
            *cell = Some((generation, data));
        }
        let _ = proxy.send_event(UserEvent::Redraw);
    });
    generation
}

fn take_data(generation: u64) -> Option<Data> {
    let mut cell = load_cell().lock().ok()?;
    if cell.as_ref().is_some_and(|(got, _)| *got == generation) {
        cell.take().map(|(_, data)| data)
    } else {
        None
    }
}

type AuthLoadCell = std::sync::Mutex<Option<(u64, AccountProvider, AuthInfo)>>;

fn auth_load_cell() -> &'static AuthLoadCell {
    static CELL: std::sync::OnceLock<AuthLoadCell> = std::sync::OnceLock::new();
    CELL.get_or_init(Default::default)
}

fn request_auth_data(proxy: EventLoopProxy<UserEvent>, provider: AccountProvider) -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let generation = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::thread::spawn(move || {
        let auth = AuthInfo::load(provider);
        if let Ok(mut cell) = auth_load_cell().lock() {
            *cell = Some((generation, provider, auth));
        }
        let _ = proxy.send_event(UserEvent::Redraw);
    });
    generation
}

fn take_auth_data(generation: u64, provider: AccountProvider) -> Option<AuthInfo> {
    let mut cell = auth_load_cell().lock().ok()?;
    if cell
        .as_ref()
        .is_some_and(|(got, got_provider, _)| *got == generation && *got_provider == provider)
    {
        cell.take().map(|(_, _, auth)| auth)
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Go(u8),
    ToggleDetails(u8),
    Skip,
    Finish,
    Import(String),
    Font(String),
    Install(AccountProvider),
    Launch(AccountProvider),
    Shell(String),
}

#[derive(Clone)]
pub(crate) struct Snapshot {
    area: Rect,
    cursor: (f32, f32),
    scroll: f32,
    shell: String,
    theme: String,
    /// 실제 첫 칸에서 지금 도는 에이전트.
    running_agent: Option<AccountProvider>,
    palettes: Arc<Vec<crate::native_settings::PaletteChoice>>,
    state: State,
    language: String,
}

impl Snapshot {
    /// Windows 셸 목록에 있는 경로 — 목록이 이미 보여 주니 직접 경로 칸에 다시 적지 않는다.
    pub(crate) fn shell_is_preset(&self, path: &str) -> bool {
        self.state.shell_path_is_preset(path)
    }

    /// 설정 「외형」의 글꼴 고르기가 같은 목록·같은 현재 값을 쓴다.
    pub(crate) fn terminal_fonts(&self) -> (&[String], Option<&str>) {
        (&self.state.data.fonts, self.state.data.font_family.as_deref())
    }
}

pub(crate) fn snapshot(app: &App, area: Rect) -> Snapshot {
    Snapshot {
        area,
        cursor: app.cursor_px,
        scroll: app.settings_scene.scroll(),
        shell: app.set_shell.clone(),
        theme: theme::theme_name(),
        running_agent: app.active_pane_agent(),
        palettes: app.settings_scene.cache().palettes.clone(),
        state: app.settings_scene.onboarding().clone(),
        language: app.settings_scene.cache().language().to_string(),
    }
}

impl App {
    /// 실제 첫 칸(지금 칸)에서 도는 에이전트 — 안내 패널이 「켜기」 대신 켜져 있다고 보인다.
    pub(crate) fn active_pane_agent(&self) -> Option<AccountProvider> {
        let ws = self.ws.lock().ok()?;
        let pane = ws.active_pane.clone()?;
        let pid = ws.active_tab_pid(&pane);
        drop(ws);
        match self.pty.get(&pid)?.active_agent()? {
            kasa_pty::AgentKind::Claude => Some(AccountProvider::Claude),
            kasa_pty::AgentKind::Codex => Some(AccountProvider::Codex),
            _ => None,
        }
    }

    pub(crate) fn begin_native_onboarding(&mut self) {
        if self.settings_scene.first_run() {
            if let Ok(step) = std::env::var("KASATERM_AUTOONBOARDING_STEP") {
                if let Ok(step) = step.parse::<u8>() {
                    let details = std::env::var_os("KASATERM_AUTOONBOARDING_DETAILS").is_some();
                    self.settings_scene
                        .onboarding_mut()
                        .force_open_for_capture(step, details);
                }
            }
            self.settings_scene
                .onboarding_mut()
                .request_load(&self.proxy);
        }
    }

    pub(crate) fn pump_native_onboarding(&mut self) {
        // 터미널 글꼴 목록은 「외형」이 그린다(2026-10-06 외형 묶음). 플랫폼 칸은 「앱 일반」의 셸 묶음.
        if !self.settings_scene.first_run()
            && !matches!(self.settings_scene.category(), SettingsCat::General | SettingsCat::Appearance)
        {
            return;
        }
        self.settings_scene
            .onboarding_mut()
            .request_load(&self.proxy);
        let loaded = self
            .settings_scene
            .onboarding()
            .load_generation
            .and_then(take_data);
        let changed = if let Some(data) = loaded {
            self.settings_scene.onboarding_mut().apply_loaded(data);
            true
        } else {
            self.settings_scene
                .onboarding_mut()
                .poll_auth(&self.proxy)
        };
        if changed {
            self.chrome_dirty = true;
            if let Some(window) = self.window.as_ref() {
                window.request_redraw();
            }
        }
    }

    pub(crate) fn native_onboarding_action(&mut self, action: Action) {
        match action {
            Action::ToggleDetails(section) => {
                if let Some(details) = self
                    .settings_scene
                    .onboarding_mut()
                    .details
                    .get_mut(section as usize)
                {
                    *details = !*details;
                }
            }
            Action::Go(section) => {
                if self.settings_scene.onboarding_mut().toggle(section) {
                    self.native_settings_blur();
                }
            }
            Action::Skip => self.finish_native_onboarding(None, true),
            Action::Finish => {
                if !self.settings_scene.onboarding().loaded {
                    return;
                }
                let preferred = match crate::agent_preferences::preferred_agent() {
                    "codex" => AccountProvider::Codex,
                    _ => AccountProvider::Claude,
                };
                let preferred = self
                    .settings_scene
                    .onboarding()
                    .data
                    .auth(preferred)
                    .logged_in()
                    .then_some(preferred);
                self.finish_native_onboarding(preferred, false);
            }
            Action::Import(id) => match onboarding::apply_terminal_profile(&id) {
                Ok(applied) => {
                    if let Some(size) = applied.font_size {
                        self.font_size = size.clamp(9.0, 32.0);
                    }
                    theme::apply_from_settings();
                    self.apply_effective_scale();
                    self.begin_theme_fx();
                    self.repaint_all();
                    self.settings_scene.refresh_cache();
                    self.settings_scene.onboarding_mut().set_imported(
                        id,
                        applied.restart_required,
                        onboarding::current_font_family(),
                    );
                }
                Err(error) => self
                    .settings_scene
                    .onboarding_mut()
                    .set_notice(false, error),
            },
            Action::Font(family) => match onboarding::apply_font_family(&family) {
                Ok(()) => {
                    self.settings_scene.onboarding_mut().set_font(family);
                    self.set_toast("재시작하면 폰트가 적용돼요".to_string());
                }
                Err(error) => self
                    .settings_scene
                    .onboarding_mut()
                    .set_notice(false, error),
            },
            Action::Install(provider) => {
                // 설치는 실제 첫 칸에서 돈다 — 진행·오류를 그 자리에서 보고, 끝나면 「켜기」로 바뀐다.
                let (command, note) = install_command(provider);
                self.send_bytes(format!("{command}\r").as_bytes());
                let state = self.settings_scene.onboarding_mut();
                state.start_install_poll(provider);
                state.set_notice(true, note);
            }
            Action::Launch(provider) => {
                let command = match provider {
                    AccountProvider::Claude => "claude",
                    AccountProvider::Codex => "codex",
                };
                self.send_bytes(format!("{command}\r").as_bytes());
                self.settings_scene.onboarding_mut().set_notice(true, "왼쪽 칸에서 켜고 있어요. 처음이면 거기서 로그인을 물어요");
            }
            Action::Shell(id) => match onboarding::apply_default_shell(&id) {
                Ok(path) => {
                    self.set_shell = path;
                    self.settings_scene.onboarding_mut().set_shell(id);
                }
                Err(error) => self
                    .settings_scene
                    .onboarding_mut()
                    .set_notice(false, error),
            },
        }
        if !self.settings_scene.first_run() {
            if let Some((_, message)) = self.settings_scene.onboarding_mut().notice.take() {
                self.set_toast(message);
            }
        }
        self.chrome_dirty = true;
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
    }

    fn finish_native_onboarding(&mut self, preferred: Option<AccountProvider>, skip: bool) {
        let provider = preferred.map(|provider| match provider {
            AccountProvider::Claude => "claude",
            AccountProvider::Codex => "codex",
        });
        if !skip {
            if let Some(provider) = preferred {
                let logged_in = self
                    .settings_scene
                    .onboarding()
                    .data
                    .auth(provider)
                    .logged_in();
                if !logged_in {
                    self.settings_scene
                        .onboarding_mut()
                        .set_notice(false, "먼저 로그인해 주세요");
                    return;
                }
            }
        }
        let result = if skip {
            onboarding::skip()
        } else {
            onboarding::complete(provider)
        };
        match result {
            Ok(()) => {
                self.settings_scene.finish_onboarding();
                self.return_from_settings_room();
                self.reflow_for_onboarding_panel();
            }
            Err(error) => self
                .settings_scene
                .onboarding_mut()
                .set_notice(false, error),
        }
    }
}

/// 첫 실행 안내 패널이 떠 있는 동안의 창 제목.
pub(crate) const TITLE: &str = "kasaterm 시작하기";

/// 오른쪽 안내 패널 폭. 왼쪽 실제 칸이 이만큼 줄어든다.
pub(crate) const PANEL_W: f32 = 380.0;

const SECTIONS: usize = 5;

/// 패널 묶음 순서 — 에이전트를 켜는 것이 먼저고, 고를 것을 다 고른 뒤 쓸 키로 끝낸다.
/// 값은 묶음 번호(0 캐릭터 · 1 모양 · 2 코딩 에이전트 · 3 터미널 · 4 알아 둘 키).
const ORDER: [u8; SECTIONS] = [2, 1, 0, 3, 4];

const SECTION_LABELS: [&str; SECTIONS] = ["캐릭터", "모양", "에이전트 켜기", "터미널", "알아 둘 키"];

/// 「알아 둘 키」 — 이름은 칸 머리 단추 툴팁과 같고, 키는 `Shortcut::label` 이라 init.lua 로 바꾼 키도 그대로 보인다.
const KEYS: [(&str, Shortcut); 6] = [
    ("좌우로 나누기", Shortcut::SplitColumns),
    ("위아래로 나누기", Shortcut::SplitRows),
    ("새 방", Shortcut::NewRoom),
    ("닫은 칸 다시 열기", Shortcut::ReopenPane),
    ("탭 닫기", Shortcut::CloseTab),
    ("설정 열고 닫기", Shortcut::Settings),
];

pub(crate) fn paint(
    g: &mut gpu::GpuRenderer,
    snapshot: &Snapshot,
    settings: &crate::native_settings::Snapshot,
) -> crate::native_settings::PaintOutput {
    crate::native_strings::set_language(&snapshot.language);
    use crate::native_settings::{HitCursor, PaintOutput, Target};
    let (ax, ay, aw, ah) = snapshot.area;
    let (mx, mw) = (ax + 20.0, (aw - 40.0).max(1.0));
    let mut hits = Vec::new();
    let mut caret_rect = None;
    g.rect(ax, ay, aw, ah, theme::panel_bg());
    g.rect(ax, ay, 1.0, ah, theme::border());
    let feedback = snapshot
        .state
        .notice
        .as_ref()
        .map(|(ok, text)| (*ok, text.as_str()))
        .or_else(|| {
            snapshot
                .state
                .data
                .restart_required
                .then_some((true, "새 글꼴은 kasaterm을 다시 열면 적용돼요."))
        });
    let footer_h = if feedback.is_some() { 96.0 } else { 58.0 };
    text(g, mx, ay + 18.0, TITLE, 15.0, theme::text(), true);
    let hint = crate::native_settings::wrap_words(g, "왼쪽이 실제 첫 터미널이에요. 여기서 고르면 바로 반영되고, 칸을 눌러 그대로 써도 돼요.", mw, 11.0);
    for (i, line) in hint.iter().take(2).enumerate() {
        text(g, mx, ay + 44.0 + i as f32 * 17.0, line, 11.0, theme::text_dim(), false);
    }
    let body_top = ay + 86.0;
    let view_h = (ah - 86.0 - footer_h).max(1.0);
    g.push_clip(ax, body_top, aw, view_h);
    let mut y = body_top - snapshot.scroll;
    if !snapshot.state.loaded {
        loading_slab(g, mx, &mut y, mw);
    } else {
        for (index, section) in ORDER.into_iter().enumerate() {
            let open = snapshot.state.open == Some(section);
            let row = (ax, y, aw, 56.0);
            let done = section_done(snapshot, settings, section);
            let dot = (mx, y + 17.0, 22.0, 22.0);
            if done {
                round_rect(g, dot.0, dot.1, dot.2, dot.3, 11.0, theme::accent());
                g.queue_icon("check", dot.0 + 5.0, dot.1 + 5.0, 12.0, theme::bg());
            } else {
                g.round_rect_stroke(dot.0, dot.1, dot.2, dot.3, 11.0, 1.5, if open { theme::accent() } else { theme::border() });
                let number = (index + 1).to_string();
                let nw = g.measure_chrome_text(&number, 11.5, true);
                text(g, dot.0 + (22.0 - nw) / 2.0, dot.1 + 4.0, &number, 11.5, if open { theme::accent() } else { theme::text_dim() }, true);
            }
            text(g, mx + 34.0, y + 12.0, SECTION_LABELS[section as usize], 13.0, theme::text(), true);
            let value = fit(g, &quick_value(snapshot, settings, section), mw - 60.0, 11.0, false);
            text(g, mx + 34.0, y + 32.0, &value, 11.0, theme::text_dim(), false);
            g.queue_icon(if open { "chevron-down" } else { "chevron-right" }, mx + mw - 16.0, y + 20.0, 16.0, theme::text_dim());
            hit(&mut hits, Target::Onboarding(Action::Go(section)), row, HitCursor::Pointer);
            g.hover_pointer |= inside(row, snapshot.cursor);
            y += 56.0;
            if open {
                y += 4.0;
                paint_section(g, snapshot, settings, &mut hits, &mut caret_rect, mx, &mut y, mw, section);
                y += 14.0;
            }
            divider(g, mx, y, mw);
        }
    }
    let mut content_hits = std::mem::take(&mut hits);
    clip_hits(g, &mut content_hits);
    hits.extend(content_hits);
    g.pop_clip();

    divider(g, mx, ay + ah - footer_h, mw);
    if let Some((ok, message)) = feedback {
        let lines = crate::native_settings::wrap_words(g, message, mw - 22.0, 11.0);
        let fy = ay + ah - footer_h + 10.0;
        g.queue_icon(if ok { "check" } else { "triangle-alert" }, mx, fy + 1.0, 13.0, if ok { theme::text_dim() } else { theme::danger() });
        for (i, line) in lines.iter().take(2).enumerate() {
            text(g, mx + 20.0, fy + i as f32 * 16.0, line, 11.0, theme::text(), false);
        }
    }
    let row_y = ay + ah - 44.0;
    text_button(g, snapshot, &mut hits, (mx - 8.0, row_y, 84.0, 30.0), "나중에", Target::Onboarding(Action::Skip));
    let finish = (mx + mw - 104.0, row_y, 104.0, 30.0);
    if snapshot.state.loaded {
        button(g, snapshot, &mut hits, finish, "끝내기", Target::Onboarding(Action::Finish), true);
    } else {
        stroke(g, finish, theme::border());
        text(g, finish.0 + 22.0, finish.1 + 8.0, "확인 중…", 11.5, theme::text_mute(), false);
    }
    let content_h = (y + snapshot.scroll - body_top + 12.0).max(view_h);
    crate::native_settings::paint_scroll_affordance(g, ax, body_top, aw - 4.0, view_h, content_h, snapshot.scroll);
    PaintOutput {
        hits,
        dropdown_scroll_max: 0.0,
        content_h,
        view_h,
        caret_rect,
        multiline_layouts: Vec::new(),
        motion_preview_visible: false,
        weather_preview: None,
        appearance_scroll: None,
        preview_shell_size: None,
    }
}

/// 묶음 머리의 체크 — 에이전트는 실제 칸에서 켜졌거나 로그인됐을 때, 나머지는 한 번 펼쳐 본 뒤.
fn section_done(s: &Snapshot, settings: &crate::native_settings::Snapshot, section: u8) -> bool {
    if section == 2 {
        let provider = if settings.preferred_agent == "codex" { AccountProvider::Codex } else { AccountProvider::Claude };
        return s.running_agent.is_some() || s.state.data.auth(provider).logged_in();
    }
    s.state.visited[section as usize] && s.state.open != Some(section)
}

#[allow(clippy::too_many_arguments)]
fn paint_section(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    settings: &crate::native_settings::Snapshot,
    hits: &mut Vec<crate::native_settings::Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
    section: u8,
) {
    use crate::native_settings as ns;
    match section {
        2 => paint_agents(g, s, hits, x, y, w),
        1 => {
            ns::paint_featured_palettes(g, settings, hits, x, y, w);
            ns::paint_accent_swatches(g, settings, hits, x, y, w);
            ns::paint_theme_choices(g, settings, hits, x, y, w);
            if matches!(s.state.data.platform, "macos" | "windows") {
                details_toggle(g, s, hits, x, y, w, section, "기존 터미널에서 가져오기");
                if s.state.details[section as usize] {
                    paint_imports(g, s, hits, x, y, w);
                }
            }
        }
        0 => ns::paint_onboarding_character_step(g, settings, hits, caret, x, y, w),
        4 => paint_keys(g, x, y, w),
        _ => {
            ns::paint_setup_section(g, settings, hits, x, y, w, section);
            onboarding_shell_field(g, settings, hits, caret, x, *y, w);
            *y += 68.0;
            details_toggle(g, s, hits, x, y, w, section, "터미널 글꼴");
            if s.state.details[section as usize] {
                paint_fonts(g, s, hits, x, y, w);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn details_toggle(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<crate::native_settings::Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
    section: u8,
    label: &str,
) {
    use crate::native_settings::{HitCursor, Target};
    let rect = (x, *y, w, 40.0);
    g.queue_icon(
        if s.state.details[section as usize] { "chevron-down" } else { "chevron-right" },
        x,
        *y + 12.0,
        16.0,
        theme::text_dim(),
    );
    text(g, x + 26.0, *y + 13.0, label, 11.5, theme::text_dim(), false);
    hit(hits, Target::Onboarding(Action::ToggleDetails(section)), rect, HitCursor::Pointer);
    g.hover_pointer |= inside(rect, s.cursor);
    *y += 40.0;
}

/// 에이전트 줄 — 없으면 「설치」(실제 칸에서 공식 설치), 있으면 「켜기」(실제 칸에서 실행). 칸에서 돌고 있으면 그렇다고만.
/// 로그인은 처음 켤 때 에이전트가 직접 묻는다.
fn paint_agents(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<crate::native_settings::Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    use crate::native_settings::Target;
    for provider in [AccountProvider::Claude, AccountProvider::Codex] {
        let auth = s.state.data.auth(provider);
        let rect = (x, *y, w, 52.0);
        g.queue_icon(provider.icon(), rect.0 + 2.0, rect.1 + 15.0, 20.0, theme::text());
        text(g, rect.0 + 34.0, rect.1 + 9.0, provider.label(), 12.5, theme::text(), true);
        let running = s.running_agent == Some(provider);
        let status = if running {
            "왼쪽 칸에서 켜져 있어요"
        } else if s.state.installing == Some(provider) {
            "왼쪽 칸에서 설치하고 있어요"
        } else {
            auth_label(auth.status)
        };
        let shown = fit(g, auth.account.as_deref().filter(|_| !running).unwrap_or(status), w - 130.0, 11.0, false);
        text(g, rect.0 + 34.0, rect.1 + 29.0, &shown, 11.0, theme::text_dim(), false);
        let slot = (rect.0 + rect.2 - 72.0, rect.1 + 13.0, 72.0, 26.0);
        if running {
            g.queue_icon("check", slot.0 + 50.0, slot.1 + 6.0, 14.0, theme::accent());
        } else if s.state.installing == Some(provider) {
            g.queue_icon("rotate-cw", slot.0 + 50.0, slot.1 + 6.0, 14.0, theme::text_mute());
        } else if auth.status == AuthStatus::NotInstalled {
            button(g, s, hits, slot, "설치", Target::Onboarding(Action::Install(provider)), true);
        } else if auth.status != AuthStatus::Checking {
            button(g, s, hits, slot, "켜기", Target::Onboarding(Action::Launch(provider)), true);
        }
        divider(g, x, rect.1 + 51.0, w);
        *y += 52.0;
    }
    *y += 8.0;
    for line in crate::native_settings::wrap_words(g, "처음 켜면 에이전트가 직접 로그인을 물어요. 인증정보는 각 도구가 보관하고 kasaterm은 저장하지 않아요.", w, 10.5) {
        text(g, x, *y, &line, 10.5, theme::text_dim(), false);
        *y += 16.0;
    }
}

fn quick_value(s: &Snapshot, settings: &crate::native_settings::Snapshot, section: u8) -> String {
    match section {
        0 => settings
            .themes
            .iter()
            .find(|row| row.id == settings.character_theme)
            .map(|row| row.label.clone())
            .unwrap_or_else(|| "기본 테마".into()),
        1 => {
            let label = s
                .palettes
                .iter()
                .find(|p| p.key == s.theme)
                .map(|p| p.label.as_str())
                .unwrap_or(&s.theme);
            let shape = match settings.shape.as_str() {
                "sharp" => "각지게",
                "pixel" => "픽셀",
                _ => "둥글게",
            };
            format!("{label} · {shape}")
        }
        2 => {
            let provider = if settings.preferred_agent == "codex" {
                AccountProvider::Codex
            } else {
                AccountProvider::Claude
            };
            format!(
                "{} · {}",
                provider.label(),
                auth_label(s.state.data.auth(provider).status)
            )
        }
        4 => {
            let t = crate::native_strings::text;
            format!("{} {} · {} {}", t("좌우로 나누기"), Shortcut::SplitColumns.label(), t("설정"), Shortcut::Settings.label())
        }
        _ => {
            if s.shell.is_empty() {
                "시스템 기본".into()
            } else {
                s.shell.clone()
            }
        }
    }
}

/// 마지막 묶음 — 첫 칸에서 바로 쓸 키. 이름 왼쪽, 키 알약 오른쪽.
fn paint_keys(g: &mut gpu::GpuRenderer, x: f32, y: &mut f32, w: f32) {
    for (label, shortcut) in KEYS {
        let row = (x, *y, w, 34.0);
        text(g, row.0, row.1 + 9.0, label, 12.0, theme::text(), false);
        let keys = shortcut.label();
        let key_w = g.measure_chrome_text(&keys, 11.5, false) + 16.0;
        let pill = (row.0 + row.2 - key_w, row.1 + 5.0, key_w, 24.0);
        round_rect(g, pill.0, pill.1, pill.2, pill.3, theme::radius_sm(), theme::surface());
        stroke(g, pill, theme::border());
        let m = g.chrome_text_metrics(&keys, 11.5, false);
        let (tx, ty) = m.centered_origin(pill, g.scale());
        text(g, tx, ty, &keys, 11.5, theme::text(), false);
        *y += 34.0;
    }
    *y += 6.0;
    for line in crate::native_settings::wrap_words(g, "칸 머리 단추에 마우스를 올려도 키가 보여요.", w, 10.5) {
        text(g, x, *y, &line, 10.5, theme::text_dim(), false);
        *y += 16.0;
    }
}

/// 기존 터미널(Mac Terminal·iTerm2·Ghostty·Windows Terminal)의 색과 글꼴 가져오기.
fn paint_imports(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<crate::native_settings::Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    use crate::native_settings::Target;
    let windows = s.state.data.platform == "windows";
    section(
        g,
        x,
        y,
        w,
        if windows { "Windows Terminal에서 가져오기" } else { "다른 터미널에서 가져오기" },
        "색상과 글꼴만 읽고 원본 프로필은 바꾸지 않습니다",
    );
    // 깔려 있지 않은 터미널까지 「설정이 없어요」 줄로 늘어놓으면 Ghostty 가 들며 줄만 늘었다.
    let installed: Vec<_> = s.state.data.imports.iter().filter(|source| source.available).collect();
    if installed.is_empty() {
        empty_slab(
            g,
            x,
            y,
            w,
            if windows {
                "가져올 Windows Terminal 프로필을 찾지 못했어요"
            } else {
                "가져올 Terminal·iTerm2·Ghostty 프로필을 찾지 못했어요"
            },
        );
    }
    for source in installed {
        // 목업: 구분선 행. 왼쪽 작은 미리보기, 이름·프로필, 오른쪽 아웃라인 단추.
        let rect = (x, *y, w, 60.0);
        let bg = source
            .background
            .as_deref()
            .and_then(theme::parse_hex)
            .map(rgba)
            .unwrap_or_else(theme::surface);
        let fg = source
            .foreground
            .as_deref()
            .and_then(theme::parse_hex)
            .map(rgba)
            .unwrap_or_else(theme::text_dim);
        let preview = (rect.0, rect.1 + 8.0, 84.0, 44.0);
        round_rect(
            g,
            preview.0,
            preview.1,
            preview.2,
            preview.3,
            theme::radius_sm(),
            bg,
        );
        g.round_rect_stroke(
            preview.0,
            preview.1,
            preview.2,
            preview.3,
            theme::radius_sm(),
            1.0,
            theme::border(),
        );
        text(
            g,
            preview.0 + 8.0,
            preview.1 + 6.0,
            "❯ kasaterm",
            10.0,
            fg,
            false,
        );
        for (index, color) in source.ansi16.iter().skip(1).take(5).enumerate() {
            if let Some(color) = theme::parse_hex(color).map(rgba) {
                round_rect(
                    g,
                    preview.0 + 8.0 + index as f32 * 9.0,
                    preview.1 + 30.0,
                    6.0,
                    6.0,
                    3.0,
                    color,
                );
            }
        }
        text(
            g,
            rect.0 + 104.0,
            rect.1 + 13.0,
            &source.label,
            12.5,
            theme::text(),
            true,
        );
        let detail = source
            .profile
            .as_deref()
            .or(source.reason.as_deref())
            .unwrap_or("가져올 수 없음");
        text(
            g,
            rect.0 + 104.0,
            rect.1 + 33.0,
            detail,
            11.0,
            theme::text_dim(),
            false,
        );
        let supported = import_supported(source);
        let applied = s.state.last_imported.as_deref() == Some(source.id.as_str());
        if supported {
            button(
                g,
                s,
                hits,
                (rect.0 + rect.2 - 76.0, rect.1 + 17.0, 76.0, 26.0),
                if applied { "적용됨" } else { "가져오기" },
                Target::Onboarding(Action::Import(source.id.clone())),
                !applied,
            );
        }
        divider(g, x, rect.1 + 59.0, w);
        *y += 60.0;
    }
}

pub(crate) fn paint_fonts(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<crate::native_settings::Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    section(
        g,
        x,
        y,
        w,
        "터미널 글꼴",
        "설치된 고정폭 글꼴을 고릅니다. 새 글꼴은 다시 열면 적용돼요",
    );
    if s.state.data.fonts.is_empty() {
        empty_slab(
            g,
            x,
            y,
            w,
            "감지한 고정폭 글꼴이 없어 현재 시스템 글꼴을 유지합니다",
        );
    } else {
        let fonts = s
            .state
            .data
            .fonts
            .iter()
            .map(|font| {
                (
                    font.clone(),
                    s.state.data.font_family.as_deref() == Some(font.as_str()),
                    Action::Font(font.clone()),
                )
            })
            .collect();
        chips(g, s, hits, x, y, w, fonts);
    }
}

/// Windows 셸 목록. 직접 경로 칸은 부르는 쪽이 공통 입력칸으로 그린다 — 여기서도 그리면 설정 화면에 경로 칸이 둘 생겼다.
pub(crate) fn paint_platform(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<crate::native_settings::Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    use crate::native_settings::Target;
    section(
        g,
        x,
        y,
        w,
        "Windows 기본 셸",
        "새 pane을 열 때 시작할 셸입니다",
    );
    for shell in s.state.data.shells.iter() {
        let rect = (x, *y, w, 48.0);
        let selected = s.state.data.selected_shell == shell.id;
        if selected {
            g.round_rect_stroke(
                rect.0 - 8.0,
                rect.1 + 3.0,
                rect.2 + 16.0,
                rect.3 - 6.0,
                theme::radius_md().min(5.0),
                1.0,
                theme::accent(),
            );
        }
        let hover = inside(rect, s.cursor);
        text(
            g,
            rect.0,
            rect.1 + 8.0,
            &shell.label,
            12.5,
            theme::text(),
            true,
        );
        text(
            g,
            rect.0,
            rect.1 + 28.0,
            &shell.path,
            10.5,
            theme::text_dim(),
            false,
        );
        hit(
            hits,
            Target::Onboarding(Action::Shell(shell.id.clone())),
            rect,
            crate::native_settings::HitCursor::Pointer,
        );
        g.hover_pointer |= hover;
        divider(g, x, rect.1 + 47.0, w);
        *y += 48.0;
    }
    *y += 14.0;
}

fn onboarding_shell_field(
    g: &mut gpu::GpuRenderer,
    settings: &crate::native_settings::Snapshot,
    hits: &mut Vec<crate::native_settings::Hit>,
    caret_out: &mut Option<Rect>,
    x: f32,
    y: f32,
    w: f32,
) {
    // 위 행의 구분선에 이름이 붙어 보이지 않게 한 칸 띄운다.
    text(g, x, y + 8.0, "셸 경로 직접 입력", 11.0, theme::text_dim(), false);
    // 목록에서 고른 셸은 목록이 보여 준다. 칸을 누르면 비워서 받는다(`direct_shell_seed`).
    let focused = settings.input == Some(SettingsInput::Shell);
    let value = if focused || !settings.onboarding.shell_is_preset(&settings.shell) {
        settings.shell.as_str()
    } else {
        ""
    };
    crate::native_settings::text_field(g, settings, hits, caret_out, x, y + 26.0, w, "", value,
        SettingsInput::Shell, settings.settings_caret, false);
}

/// 처음 쓰는 PC 는 에이전트가 안 깔려 있다. 실제 첫 칸에 넣을 공식 설치 명령과 안내.
/// Windows 는 첫 셸이 cmd·PowerShell·Git Bash 중 무엇이든 돌도록 PowerShell 을 불러 공식 스크립트를 탄다.
fn install_command(provider: AccountProvider) -> (&'static str, &'static str) {
    const RUNNING: &str = "왼쪽 칸에서 설치하고 있어요. 끝나면 「켜기」가 나타나요";
    match provider {
        AccountProvider::Claude if cfg!(windows) => {
            ("powershell -NoProfile -Command \"irm https://claude.ai/install.ps1 | iex\"", RUNNING)
        }
        AccountProvider::Claude => ("curl -fsSL https://claude.ai/install.sh | bash", RUNNING),
        AccountProvider::Codex => (
            "npm install -g @openai/codex",
            "왼쪽 칸에서 설치하고 있어요. Codex 는 Node.js 가 있어야 해요",
        ),
    }
}

fn auth_label(status: AuthStatus) -> &'static str {
    match status {
        AuthStatus::LoggedIn => "로그인됨",
        AuthStatus::LoggedOut => "로그인이 필요해요",
        AuthStatus::Checking => "확인 중…",
        AuthStatus::NotInstalled => "설치되지 않았어요",
    }
}

fn loading_slab(g: &mut gpu::GpuRenderer, x: f32, y: &mut f32, w: f32) {
    // 목업(플랫): 채움 없이 아이콘 하나와 두 줄.
    g.queue_icon("rotate-cw", x, *y + 10.0, 16.0, theme::accent());
    text(
        g,
        x + 26.0,
        *y + 8.0,
        "설치 환경을 확인하고 있어요",
        12.5,
        theme::text(),
        true,
    );
    text(
        g,
        x + 26.0,
        *y + 28.0,
        "테마, 터미널 설정, Agent 로그인을 한 번만 살펴봅니다.",
        11.0,
        theme::text_dim(),
        false,
    );
    divider(g, x, *y + 55.0, w);
    *y += 64.0;
}

fn empty_slab(g: &mut gpu::GpuRenderer, x: f32, y: &mut f32, w: f32, message: &str) {
    text(g, x, *y + 14.0, message, 11.0, theme::text_mute(), false);
    divider(g, x, *y + 43.0, w);
    *y += 52.0;
}

/// 묶음 머리 한 줄 — 「제목 — 설명」 흐린 글자(목업 .group h2). 줄을 나아가게 한다.
/// 묶음 안 머리 — 이름 한 줄, 설명은 그 아래 폭에 맞춰 감싼다. 한 줄에 「이름 — 설명」을 이어 쓰던 때는
/// 380px 패널 오른쪽 밖으로 넘쳐 설명 끝이 잘렸다.
fn section(g: &mut gpu::GpuRenderer, x: f32, y: &mut f32, w: f32, title: &str, subtitle: &str) {
    text(g, x, *y + 6.0, title, 11.5, theme::text(), false);
    *y += 26.0;
    for line in crate::native_settings::wrap_words(g, subtitle, w, 10.5) {
        text(g, x, *y, &line, 10.5, theme::text_dim(), false);
        *y += 16.0;
    }
    *y += 6.0;
}

/// 행 아래 얇은 구분선. 카드 채움 대신 이것으로 행을 가른다.
fn divider(g: &mut gpu::GpuRenderer, x: f32, y: f32, w: f32) {
    g.rect(x, y, w, 1.0, theme::with_alpha(theme::border(), 140));
}

/// 아웃라인 칩 여러 개를 줄바꿈해 깐다 — 고른 것만 강조색.
fn chips(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<crate::native_settings::Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
    cells: Vec<(String, bool, Action)>,
) {
    let mut cx = x;
    let mut cy = *y;
    for (label, selected, action) in cells {
        let cw = (g.measure_chrome_text(&label, 11.0, false) + 22.0).min(w);
        if cx + cw > x + w && cx > x {
            cx = x;
            cy += 32.0;
        }
        let rect = (cx, cy, cw, 26.0);
        choice(
            g,
            s,
            hits,
            rect,
            selected,
            crate::native_settings::Target::Onboarding(action),
        );
        let hover = inside(rect, s.cursor);
        let shown = fit(g, &label, rect.2 - 20.0, 11.0, false);
        text(
            g,
            rect.0 + 11.0,
            rect.1 + 6.0,
            &shown,
            11.0,
            if selected {
                theme::accent()
            } else if hover {
                theme::text()
            } else {
                theme::text_dim()
            },
            false,
        );
        cx += cw + 6.0;
    }
    *y = cy + 26.0 + 16.0;
}

/// 고를 수 있는 아웃라인 칸(목업 .btn / .sel) — 채움 없이 테두리 색만 바뀐다.
fn choice(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<crate::native_settings::Hit>,
    rect: Rect,
    selected: bool,
    target: crate::native_settings::Target,
) {
    let hover = inside(rect, s.cursor);
    if hover && !selected {
        round_rect(
            g,
            rect.0,
            rect.1,
            rect.2,
            rect.3,
            theme::radius_md().min(5.0),
            theme::surface_hover(),
        );
    }
    stroke(
        g,
        rect,
        if selected {
            theme::accent()
        } else if hover {
            theme::text_dim()
        } else {
            theme::border()
        },
    );
    hit(
        hits,
        target,
        rect,
        crate::native_settings::HitCursor::Pointer,
    );
    g.hover_pointer |= hover;
}

/// 목업(플랫): 채움 없는 아웃라인 단추. 주 단추는 강조색 테두리+글자.
fn button(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<crate::native_settings::Hit>,
    rect: Rect,
    label: &str,
    target: crate::native_settings::Target,
    primary: bool,
) {
    let hover = inside(rect, s.cursor);
    if hover {
        round_rect(
            g,
            rect.0,
            rect.1,
            rect.2,
            rect.3,
            theme::radius_md().min(5.0),
            theme::surface_hover(),
        );
    }
    let line = if primary {
        theme::accent()
    } else if hover {
        theme::text_dim()
    } else {
        theme::border()
    };
    g.round_rect_stroke(
        rect.0,
        rect.1,
        rect.2,
        rect.3,
        theme::radius_md().min(5.0),
        1.0,
        line,
    );
    let shown = fit(g, label, rect.2 - 14.0, 11.5, false);
    let tx = rect.0 + (rect.2 - g.measure_chrome_text(&shown, 11.5, false)) / 2.0;
    text(
        g,
        tx,
        rect.1 + (rect.3 - 12.0) / 2.0 - 1.0,
        &shown,
        11.5,
        if primary {
            theme::accent()
        } else {
            theme::text()
        },
        false,
    );
    hit(
        hits,
        target,
        rect,
        crate::native_settings::HitCursor::Pointer,
    );
    g.hover_pointer |= hover;
}

/// 테두리도 없는 글자 단추(목업 .btn.txt) — 보조 동작.
fn text_button(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<crate::native_settings::Hit>,
    rect: Rect,
    label: &str,
    target: crate::native_settings::Target,
) {
    let hover = inside(rect, s.cursor);
    let shown = fit(g, label, rect.2 - 4.0, 11.5, false);
    let tx = rect.0 + (rect.2 - g.measure_chrome_text(&shown, 11.5, false)) / 2.0;
    text(
        g,
        tx,
        rect.1 + (rect.3 - 12.0) / 2.0 - 1.0,
        &shown,
        11.5,
        if hover {
            theme::text()
        } else {
            theme::text_dim()
        },
        false,
    );
    hit(
        hits,
        target,
        rect,
        crate::native_settings::HitCursor::Pointer,
    );
    g.hover_pointer |= hover;
}

fn hit(
    hits: &mut Vec<crate::native_settings::Hit>,
    target: crate::native_settings::Target,
    rect: Rect,
    cursor: crate::native_settings::HitCursor,
) {
    hits.push(crate::native_settings::Hit {
        target,
        rect,
        layout_rect: rect,
        cursor,
    });
}

fn clip_hits(g: &gpu::GpuRenderer, hits: &mut Vec<crate::native_settings::Hit>) {
    hits.retain_mut(|hit| match g.clip_hit(hit.rect) {
        Some(rect) => {
            hit.rect = rect;
            true
        }
        None => false,
    });
}

fn stroke(g: &mut gpu::GpuRenderer, rect: Rect, color: [u8; 4]) {
    g.round_rect_stroke(
        rect.0,
        rect.1,
        rect.2,
        rect.3,
        theme::radius_md().min(5.0),
        1.0,
        color,
    );
}

fn text(
    g: &mut gpu::GpuRenderer,
    x: f32,
    y: f32,
    value: &str,
    size: f32,
    color: [u8; 4],
    bold: bool,
) {
    let value = crate::native_strings::text(value);
    g.draw_text(
        x,
        y,
        &value,
        gpu::DrawOpts {
            font_size: size,
            color,
            bold,
            italic: false,
        },
    );
}

fn fit(g: &mut gpu::GpuRenderer, value: &str, width: f32, size: f32, bold: bool) -> String {
    let translated = crate::native_strings::text(value);
    let value = translated.as_ref();
    if g.measure_chrome_text(value, size, bold) <= width {
        return value.to_string();
    }
    let mut out = String::new();
    for ch in value.chars() {
        let candidate = format!("{out}{ch}…");
        if g.measure_chrome_text(&candidate, size, bold) > width {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

fn inside(rect: Rect, point: (f32, f32)) -> bool {
    point.0 >= rect.0
        && point.0 <= rect.0 + rect.2
        && point.1 >= rect.1
        && point.1 <= rect.1 + rect.3
}

fn rgba(color: [u8; 3]) -> [u8; 4] {
    [color[0], color[1], color[2], 255]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_opens_one_section_at_a_time_starting_with_agents() {
        let mut state = State::default();
        assert_eq!(state.open, Some(2));
        assert!(state.toggle(1));
        assert_eq!(state.open, Some(1));
        assert!(state.visited[1]);
        state.details[3] = true;
        assert!(state.toggle(1));
        assert_eq!(state.open, None);
        assert!(state.toggle(4));
        assert!(state.toggle(4));
        assert!(!state.toggle(5));
        assert!(state.details[3]);
        assert_eq!(ORDER[0], 2, "에이전트 켜기가 맨 위다");
        assert_eq!(ORDER[SECTIONS - 1], 4, "쓸 키 안내가 맨 끝이다");
        assert_eq!(ORDER.iter().copied().collect::<std::collections::BTreeSet<_>>().len(), SECTIONS);
    }

    #[test]
    fn auth_reload_preserves_open_section_and_details() {
        let mut state = State::default();
        let mut data = Data::default();
        data.claude.status = AuthStatus::LoggedIn;
        state.apply_loaded(data.clone());
        state.toggle(3);
        state.details[1] = true;
        state.apply_loaded(data);
        assert_eq!(state.open, Some(3));
        assert!(state.details[1]);
        assert!(state.data.auth(AccountProvider::Claude).logged_in());
    }

    #[test]
    fn painter_source_is_io_free() {
        let source = include_str!("native_onboarding.rs");
        let paint = &source
            [source.find("pub(crate) fn paint(").unwrap()..source.find("#[cfg(test)]").unwrap()];
        for forbidden in ["std::fs::", "read_settings(", "Command::new", "TcpStream"] {
            assert!(
                !paint.contains(forbidden),
                "렌더 경로에 I/O가 들어왔다: {forbidden}"
            );
        }
    }

    #[test]
    fn launch_records_open_only_after_the_room_exists_and_before_restore_prompt() {
        let handler = include_str!("handler.rs");
        let resumed = handler.split_once("fn resumed(").unwrap().1;
        let open = resumed.find("self.open_onboarding_modal()").unwrap();
        let marked = resumed.find("crate::onboarding::mark_opened();").unwrap();
        let restore = resumed.find("self.restore_prompt = Some(state);").unwrap();
        assert!(open < marked && marked < restore);
    }

    #[test]
    fn desktop_inline_host_no_longer_has_a_settings_variant_but_http_api_remains() {
        let main = include_str!("main.rs");
        let variants = main
            .split_once("pub(crate) enum InlineWebKind {")
            .unwrap()
            .1
            .split_once('}')
            .unwrap()
            .0;
        assert!(!variants.contains("Settings"));
        for removed in ["student_web_webview", "student_web_window"] {
            assert!(
                !main.contains(removed),
                "desktop Settings still owns Wry: {removed}"
            );
        }
        let chrome = include_str!("chrome.rs");
        for removed in ["open_student_web_window", "settings.html"] {
            assert!(
                !chrome.contains(removed),
                "desktop Settings Wry route remains: {removed}"
            );
        }
        let socket = include_str!("socket.rs");
        assert!(socket.contains("\"onboarding-state\""));
        assert!(socket.contains("crate::settings::onboarding_state_json()"));
    }

    #[test]
    fn auth_poll_never_runs_the_probe_on_the_gui_thread() {
        let source = include_str!("native_onboarding.rs");
        let poll = source
            .split_once("fn poll_auth(")
            .unwrap()
            .1
            .split_once("fn set_font(")
            .unwrap()
            .0;
        assert!(!poll.contains("AuthInfo::load"));
        assert!(poll.contains("request_auth_data"));
        let worker = source
            .split_once("fn request_auth_data(")
            .unwrap()
            .1
            .split_once("fn take_auth_data(")
            .unwrap()
            .0;
        assert!(worker.contains("std::thread::spawn"));
        assert!(worker.contains("AuthInfo::load"));
    }

    #[test]
    fn login_job_is_guarded_and_panel_actions_type_into_the_real_pane() {
        let settings = include_str!("settings.rs");
        let spawn = settings
            .split_once("fn spawn_hidden_login(")
            .unwrap()
            .1
            .split_once("/// 결과를 기록한다")
            .unwrap()
            .0;
        assert!(
            spawn.find("LoginState::Running").unwrap() < spawn.find("std::thread::spawn").unwrap()
        );

        // 안내 패널의 설치·켜기는 숨은 프로세스가 아니라 실제 첫 칸에 명령을 친다 — 사람이 진행과 로그인을 그 자리에서 본다.
        let source = include_str!("native_onboarding.rs");
        let install = source.split_once("Action::Install(provider) =>").unwrap().1.split_once("Action::Launch(").unwrap().0;
        assert!(install.contains("self.send_bytes(") && install.contains("start_install_poll"));
        let launch = source.split_once("Action::Launch(provider) =>").unwrap().1.split_once("Action::Shell(").unwrap().0;
        assert!(launch.contains("self.send_bytes(") && !launch.contains("std::process"));
    }

    #[test]
    fn imported_profile_refreshes_the_summary_font_immediately() {
        let source = include_str!("native_onboarding.rs");
        let import = source
            .split_once("Action::Import(id) =>")
            .unwrap()
            .1
            .split_once("Action::Font(family)")
            .unwrap()
            .0;
        assert!(import.contains("onboarding::current_font_family()"));
    }
}
