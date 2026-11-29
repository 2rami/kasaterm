//! 첫 실행 흐름의 네이티브 상태와 wgpu 페인터.
//!
//! 터미널 프로필·폰트 탐색은 느리고 프로세스까지 띄울 수 있어 작업 스레드에서 한
//! 번만 채운다. 프레임은 `State`의 Arc 스냅샷만 읽고, 로그인만 1초 간격으로 캐시를
//! 다시 확인한다.

use super::*;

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
    /// 마법사 쪽 — `WELCOME`, 단계 1..=4(`STEPS`), `READY`.
    page: u8,
    details: [bool; 4],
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
            page: WELCOME,
            details: [false; 4],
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

    /// 환영 쪽은 목록을 읽는 동안에도 넘길 수 있다 — 단계 쪽이 읽는 중 표시를 그린다.
    fn go(&mut self, page: u8) -> bool {
        if page > READY {
            return false;
        }
        let changed = self.page != page;
        self.page = page;
        self.notice = None;
        changed
    }

    fn next(&mut self) -> bool {
        self.go((self.page + 1).min(READY))
    }

    fn back(&mut self) -> bool {
        self.go(self.page.saturating_sub(1))
    }

    /// 설치는 내려받기까지 몇 분 걸린다 — 3초마다 10분 동안 설치됐나 본다.
    fn start_install_poll(&mut self, provider: AccountProvider) {
        self.installing = Some(provider);
        self.auth_poll = Some((provider, std::time::Instant::now() + std::time::Duration::from_secs(3), 200, false));
        self.auth_generation = None;
    }

    fn start_auth_poll(&mut self, provider: AccountProvider) {
        self.auth_poll = Some((
            provider,
            std::time::Instant::now() + std::time::Duration::from_secs(1),
            60,
            true,
        ));
        self.auth_generation = None;
        self.notice = Some((true, "브라우저에서 로그인을 마쳐 주세요".to_string()));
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
                self.notice = Some((true, "설치를 확인했어요. 이제 로그인하세요".to_string()));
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

    fn force_page_for_capture(&mut self, page: u8) {
        self.page = page.min(READY);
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
    Back,
    Next,
    Skip,
    Finish,
    Import(String),
    Font(String),
    Login(AccountProvider),
    CancelLogin,
    Preferred(AccountProvider),
    Install(AccountProvider),
    Shell(String),
}

#[derive(Clone)]
pub(crate) struct Snapshot {
    area: Rect,
    cursor: (f32, f32),
    scroll: f32,
    shell: String,
    theme: String,
    preferred_agent: String,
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
        preferred_agent: crate::agent_preferences::preferred_agent().to_string(),
        palettes: app.settings_scene.cache().palettes.clone(),
        state: app.settings_scene.onboarding().clone(),
        language: app.settings_scene.cache().language().to_string(),
    }
}

impl App {
    /// 셸이 있는 단계(모양·에이전트·터미널)에 들어서면 마법사 셸을 연다. 초점은 주지 않는다 —
    /// Enter·←→ 는 마법사가 받다가, 셸 칸을 누르면 그때부터 셸이 받는다.
    fn sync_onboarding_shell(&mut self) {
        let page = self.settings_scene.onboarding().page;
        let wants = (1..=STEPS.len() as u8).contains(&page) && STEPS[(page - 1) as usize].0 != 0;
        if wants && !self.settings_scene.appearance_shell.running() {
            self.settings_scene.appearance_shell.open(&self.set_shell);
            self.settings_scene.appearance_shell.blur();
        }
    }

    pub(crate) fn begin_native_onboarding(&mut self) {
        if self.settings_scene.first_run() {
            if let Ok(step) = std::env::var("KASATERM_AUTOONBOARDING_STEP") {
                if let Ok(step) = step.parse::<u8>() {
                    self.settings_scene
                        .onboarding_mut()
                        .force_page_for_capture(step);
                }
            }
            self.settings_scene
                .onboarding_mut()
                .request_load(&self.proxy);
            self.sync_onboarding_shell();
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

    pub(crate) fn native_onboarding_key(&mut self, event: &winit::event::KeyEvent) -> bool {
        use winit::event::ElementState;
        use winit::keyboard::{Key, NamedKey};
        if event.state != ElementState::Pressed || !self.settings_scene.first_run() {
            return false;
        }
        let ready = self.settings_scene.onboarding().page == READY;
        let action = match event.logical_key {
            Key::Named(NamedKey::ArrowLeft) => Action::Back,
            Key::Named(NamedKey::ArrowRight) => Action::Next,
            Key::Named(NamedKey::Enter) if ready || self.host_mod() => Action::Finish,
            Key::Named(NamedKey::Enter) => Action::Next,
            _ => return true,
        };
        self.native_onboarding_action(action);
        true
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
            Action::Go(step) => {
                if self.settings_scene.onboarding_mut().go(step) {
                    self.native_settings_blur();
                    self.settings_scene.reset_scroll();
                    self.sync_onboarding_shell();
                }
            }
            Action::Back => {
                if self.settings_scene.onboarding_mut().back() {
                    self.native_settings_blur();
                    self.settings_scene.reset_scroll();
                    self.sync_onboarding_shell();
                }
            }
            Action::Next => {
                if self.settings_scene.onboarding_mut().next() {
                    self.native_settings_blur();
                    self.settings_scene.reset_scroll();
                    self.sync_onboarding_shell();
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
            Action::Login(provider) => {
                if settings::hidden_login_running() {
                    self.settings_scene
                        .onboarding_mut()
                        .set_notice(false, "다른 로그인이 끝난 뒤 다시 시도해 주세요");
                    return;
                }
                self.settings_apply(match provider {
                    AccountProvider::Claude => SettingsAction::AddClaudeAccount,
                    AccountProvider::Codex => SettingsAction::AddCodexAccount,
                });
                if settings::hidden_login_running() {
                    self.settings_scene
                        .onboarding_mut()
                        .start_auth_poll(provider);
                }
            }
            Action::CancelLogin => {
                settings::cancel_hidden_login();
                self.settings_scene.onboarding_mut().auth_poll = None;
                self.settings_scene.onboarding_mut().auth_generation = None;
                self.settings_scene
                    .onboarding_mut()
                    .set_notice(true, "로그인을 취소했어요");
            }
            Action::Preferred(provider) => {
                if self
                    .settings_scene
                    .onboarding()
                    .data
                    .auth(provider)
                    .logged_in()
                {
                    self.settings_apply(SettingsAction::PreferredAgent(match provider {
                        AccountProvider::Claude => "claude",
                        AccountProvider::Codex => "codex",
                    }));
                    self.settings_scene.refresh_cache();
                }
            }
            Action::Install(provider) => {
                // 설치는 마법사 안의 실제 셸에서 돈다 — 진행·오류를 그 자리에서 보고, 끝나면 「로그인」으로 바뀐다.
                let (command, note) = install_command(provider);
                self.settings_scene.appearance_shell.open(&self.set_shell);
                self.settings_scene.appearance_shell.send(format!("{command}\r").as_bytes());
                let state = self.settings_scene.onboarding_mut();
                state.start_install_poll(provider);
                state.set_notice(true, note);
            }
            Action::Shell(id) => match onboarding::apply_default_shell(&id) {
                Ok(path) => {
                    self.set_shell = path;
                    self.settings_scene.onboarding_mut().set_shell(id);
                    // 고른 셸로 미리보기 셸을 다시 연다 — 첫 칸이 어떻게 뜰지 그 자리에서 본다.
                    self.settings_scene.appearance_shell.close();
                    self.sync_onboarding_shell();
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
                self.settings_scene.appearance_shell.close();
                self.settings_scene.finish_onboarding();
                self.return_from_settings_room();
            }
            Err(error) => self
                .settings_scene
                .onboarding_mut()
                .set_notice(false, error),
        }
    }
}

/// 마법사가 떠 있는 동안의 창 제목.
pub(crate) const TITLE: &str = "kasaterm 시작하기";

/// 마법사 쪽 번호. 단계 쪽은 1..=4 로 `STEPS` 를 차례로 보인다.
pub(crate) const WELCOME: u8 = 0;
pub(crate) const READY: u8 = 5;

/// 단계 순서와 그 단계가 그리는 설정 묶음(0 캐릭터 · 1 모양 · 2 코딩 에이전트 · 3 터미널).
/// 고르는 재미가 큰 모양을 앞에, 손이 가장 많이 가는 터미널을 끝에 둔다.
const STEPS: [(u8, &str, &str); 4] = [
    (1, "모양 고르기", "화면 색과 모서리, 강조색을 고르세요"),
    (0, "캐릭터 고르기", "칸마다 함께할 캐릭터 테마를 고르세요"),
    (2, "코딩 에이전트 연결", "첫 터미널에서 쓸 에이전트를 고르고 로그인하세요"),
    (3, "터미널 설정", "새 칸이 쓸 셸과 글자 크기, 글꼴을 고르세요"),
];

const SECTION_LABELS: [&str; 4] = ["캐릭터", "모양", "코딩 에이전트", "터미널"];

/// 스테퍼에 쓰는 짧은 단계 이름 — `STEPS` 순서.
const STEP_LABELS: [&str; 4] = ["모양", "캐릭터", "에이전트", "터미널"];

/// 환영 쪽에 서는 두 주인공.
const WELCOME_FACES: [&str; 2] = ["kasa_tsuyu", "kasa_ame"];

pub(crate) fn paint(
    g: &mut gpu::GpuRenderer,
    snapshot: &Snapshot,
    settings: &crate::native_settings::Snapshot,
) -> crate::native_settings::PaintOutput {
    crate::native_strings::set_language(&snapshot.language);
    use crate::native_settings::{PaintOutput, Target};
    let (ax, ay, aw, ah) = snapshot.area;
    let page = snapshot.state.page;
    let mut hits = Vec::new();
    let mut caret_rect = None;
    g.rect(ax, ay, aw, ah, theme::bg());
    if page == WELCOME {
        paint_welcome(g, snapshot, &mut hits, snapshot.area);
        return PaintOutput {
            hits,
            dropdown_scroll_max: 0.0,
            content_h: ah,
            view_h: ah,
            caret_rect: None,
            multiline_layouts: Vec::new(),
            motion_preview_visible: false,
            weather_preview: None,
            appearance_scroll: None,
            preview_shell_size: None,
        };
    }
    let (mx, mw) = wizard_column(ax, aw);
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
    let footer_h = if feedback.is_some() { 102.0 } else { 62.0 };
    let header_h = 128.0;
    stepper(g, snapshot, &mut hits, mx, ay + 22.0, mw, page);
    let (title, hint) = if page == READY {
        ("준비 끝!", "고른 값으로 첫 터미널을 열어요. 바꾸고 싶은 줄은 「변경」을 누르세요.")
    } else {
        let (_, title, hint) = STEPS[(page - 1) as usize];
        (title, hint)
    };
    text(g, mx, ay + 66.0, title, 20.0, theme::text(), true);
    let hint = fit(g, hint, mw, 11.5, false);
    text(g, mx, ay + 98.0, &hint, 11.5, theme::text_dim(), false);
    let body_top = ay + header_h;
    let view_h = (ah - header_h - footer_h - 8.0).max(1.0);
    // 스테퍼는 본문 밖이다 — 본문 자르기에 같이 넣으면 단계를 눌러도 안 넘어간다.
    let header_hits = hits.len();
    g.push_clip(mx, body_top, mw, view_h);
    let mut y = body_top + 8.0 - snapshot.scroll;
    if !snapshot.state.loaded {
        loading_slab(g, mx, &mut y, mw);
    } else if page == READY {
        paint_ready(g, snapshot, settings, &mut hits, mx, &mut y, mw);
    } else {
        let section = STEPS[(page - 1) as usize].0;
        paint_step(g, snapshot, settings, &mut hits, &mut caret_rect, mx, &mut y, mw, section);
    }
    let mut content_hits = hits.split_off(header_hits);
    clip_hits(g, &mut content_hits);
    hits.extend(content_hits);
    g.pop_clip();

    divider(g, mx, ay + ah - footer_h, mw);
    if let Some((ok, message)) = feedback {
        let feedback_y = ay + ah - footer_h + 12.0;
        g.queue_icon(
            if ok { "check" } else { "triangle-alert" },
            mx,
            feedback_y,
            14.0,
            if ok { theme::text_dim() } else { theme::danger() },
        );
        let shown = fit(g, message, mw - 24.0, 11.5, false);
        text(g, mx + 24.0, feedback_y + 1.0, &shown, 11.5, theme::text(), false);
    }
    let row_y = ay + ah - 47.0;
    if page != READY {
        text_button(g, snapshot, &mut hits, (mx, row_y, 100.0, 32.0), "건너뛰기", Target::Onboarding(Action::Skip));
    }
    let forward = (mx + mw - 120.0, row_y, 120.0, 32.0);
    text_button(g, snapshot, &mut hits, (forward.0 - 88.0, row_y, 80.0, 32.0), "이전", Target::Onboarding(Action::Back));
    if page == READY && !snapshot.state.loaded {
        stroke(g, forward, theme::border());
        text(g, forward.0 + 24.0, forward.1 + 9.0, "확인 중…", 11.5, theme::text_mute(), false);
    } else if page == READY {
        button(g, snapshot, &mut hits, forward, "터미널 열기", Target::Onboarding(Action::Finish), true);
    } else {
        button(g, snapshot, &mut hits, forward, "다음", Target::Onboarding(Action::Next), true);
    }
    let content_h = (y + snapshot.scroll - body_top + 18.0).max(view_h);
    crate::native_settings::paint_scroll_affordance(g, mx, body_top, mw + 14.0, view_h, content_h, snapshot.scroll);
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

/// 첫 터미널 위에 뜨는 마법사 카드. 창이 작으면 바깥 여백 24 만 남긴다.
pub(crate) fn modal_area(window: (f32, f32)) -> Rect {
    let w = (window.0 - 48.0).clamp(1.0, 820.0);
    let h = (window.1 - 48.0).clamp(1.0, 680.0);
    ((window.0 - w) / 2.0, (window.1 - h) / 2.0, w, h)
}

/// 읽기 열 — 옆 목록 없이 가운데 한 줄. 좁은 창에서는 양옆 20px 만 남긴다.
fn wizard_column(ax: f32, width: f32) -> (f32, f32) {
    let content = (width - 40.0).clamp(1.0, 720.0);
    (ax + (width - content) / 2.0, content)
}

/// 단계 이름이 붙은 스테퍼. 지난 단계는 체크, 지금 단계는 채운 원, 남은 단계는 흐린 원이고, 누르면 그 단계로 간다.
/// 준비 끝 쪽에서는 넷 다 체크다. 폭이 모자라면 지금 단계 이름만 남긴다.
fn stepper(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<crate::native_settings::Hit>,
    x: f32,
    y: f32,
    w: f32,
    page: u8,
) {
    use crate::native_settings::{HitCursor, Target};
    const DOT: f32 = 22.0;
    let labels: Vec<String> = STEP_LABELS.iter().map(|label| crate::native_strings::text(label).into_owned()).collect();
    let label_w: Vec<f32> = labels.iter().map(|label| g.measure_chrome_text(label, 12.0, true)).collect();
    let full: f32 = label_w.iter().map(|lw| DOT + 8.0 + lw).sum::<f32>() + 24.0 * (STEPS.len() - 1) as f32;
    let compact = full > w;
    let node_w = |index: usize| if compact && index + 1 != page as usize { DOT } else { DOT + 8.0 + label_w[index] };
    let nodes: f32 = (0..STEPS.len()).map(node_w).sum();
    let line = ((w - nodes) / (STEPS.len() - 1) as f32).max(12.0);
    let mut nx = x;
    for index in 0..STEPS.len() {
        let step = index as u8 + 1;
        let (done, current) = (step < page, step == page);
        let fill = if current { theme::accent() } else { theme::bg() };
        round_rect(g, nx, y, DOT, DOT, DOT / 2.0, fill);
        g.round_rect_stroke(nx, y, DOT, DOT, DOT / 2.0, 1.5, if done || current { theme::accent() } else { theme::border() });
        if done {
            g.queue_icon("check", nx + 5.0, y + 5.0, 12.0, theme::accent());
        } else {
            let number = step.to_string();
            let nw = g.measure_chrome_text(&number, 11.5, true);
            text(g, nx + (DOT - nw) / 2.0, y + 4.0, &number, 11.5, if current { theme::bg() } else { theme::text_dim() }, true);
        }
        let width = node_w(index);
        if width > DOT {
            let color = if current { theme::text() } else if done { theme::text_dim() } else { theme::text_mute() };
            g.draw_text(nx + DOT + 8.0, y + 4.0, &labels[index], gpu::DrawOpts { font_size: 12.0, color, bold: current, italic: false });
        }
        let rect = (nx - 4.0, y - 6.0, width + 8.0, DOT + 12.0);
        hit(hits, Target::Onboarding(Action::Go(step)), rect, HitCursor::Pointer);
        g.hover_pointer |= inside(rect, s.cursor);
        nx += width;
        if index + 1 < STEPS.len() {
            g.rect(nx + 8.0, y + DOT / 2.0, line - 16.0, 1.5, if done { theme::accent() } else { theme::border() });
            nx += line;
        }
    }
}

fn paint_welcome(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<crate::native_settings::Hit>,
    area: Rect,
) {
    use crate::native_settings::Target;
    let (ax, ay, aw, ah) = area;
    let cx = ax + aw / 2.0;
    let face = (aw.min(ah) * 0.16).clamp(84.0, 132.0);
    let block_h = face + 28.0 + 40.0 + 64.0 + 38.0 + 52.0;
    let mut y = ay + ((ah - block_h) / 2.0).max(24.0);
    let gap = 18.0;
    let mut fx = cx - (face * WELCOME_FACES.len() as f32 + gap * (WELCOME_FACES.len() - 1) as f32) / 2.0;
    for slug in WELCOME_FACES {
        let key = format!("onboarding-face:{slug}");
        if !g.has_image(&key) {
            if let Some(image) = kasa_characters::bundled::portrait(slug).and_then(|bytes| image::load_from_memory(bytes).ok()) {
                let rgba = image.to_rgba8();
                g.upload_image(&key, rgba.as_raw(), rgba.width(), rgba.height());
            }
        }
        if g.has_image(&key) {
            g.queue_image_above(&key, fx, y, face, face);
        }
        fx += face + gap;
    }
    y += face + 28.0;
    centered(g, cx, y, "kasaterm에 오신 걸 환영해요", 26.0, theme::text(), true);
    y += 40.0;
    for line in [
        "AI 에이전트와 함께 쓰는 터미널이에요.",
        "모양 · 캐릭터 · 에이전트 · 터미널, 네 가지만 고르면 바로 시작해요.",
    ] {
        centered(g, cx, y, line, 12.5, theme::text_dim(), false);
        y += 22.0;
    }
    y += 20.0;
    button(g, s, hits, (cx - 90.0, y, 180.0, 38.0), "시작하기", Target::Onboarding(Action::Next), true);
    y += 52.0;
    text_button(g, s, hits, (cx - 60.0, y, 120.0, 28.0), "건너뛰기", Target::Onboarding(Action::Skip));
    centered(g, cx, ay + ah - 36.0, "고른 값은 나중에 설정에서 언제든 바꿀 수 있어요.", 11.0, theme::text_mute(), false);
}

fn centered(g: &mut gpu::GpuRenderer, cx: f32, y: f32, value: &str, size: f32, color: [u8; 4], bold: bool) {
    let shown = crate::native_strings::text(value);
    let w = g.measure_chrome_text(&shown, size, bold);
    text(g, cx - w / 2.0, y, value, size, color, bold);
}

/// 실제 셸 칸의 높이 — 프롬프트와 설치 출력 몇 줄이 보인다.
const SHELL_H: f32 = 168.0;

#[allow(clippy::too_many_arguments)]
fn paint_step(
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
        // 모양: 카드를 고르면 바로 아래 실제 셸이 그 색으로 바뀐다. 강조색은 설정과 같은 둥근 견본이다.
        1 => {
            ns::paint_featured_palettes(g, settings, hits, x, y, w);
            ns::paint_live_shell(g, settings, hits, x, y, w, SHELL_H, "셸을 여는 중…");
            *y += 22.0;
            ns::paint_accent_swatches(g, settings, hits, x, y, w);
            ns::paint_theme_choices(g, settings, hits, x, y, w);
            if matches!(s.state.data.platform, "macos" | "windows") {
                details_toggle(g, s, hits, x, y, w, section, "기존 터미널에서 가져오기");
                if s.state.details[section as usize] {
                    paint_imports(g, s, hits, x, y, w);
                }
            }
        }
        // 에이전트: 「설치」 가 이 셸에서 공식 설치를 돌린다.
        2 => {
            paint_auth(g, s, hits, x, y, w);
            ns::paint_live_shell(g, settings, hits, x, y, w, SHELL_H, "셸을 여는 중…");
            *y += 22.0;
            ns::paint_setup_section(g, settings, hits, x, y, w, section);
        }
        3 => {
            ns::paint_setup_section(g, settings, hits, x, y, w, section);
            onboarding_shell_field(g, settings, hits, caret, x, *y, w);
            *y += 68.0;
            ns::paint_live_shell(g, settings, hits, x, y, w, SHELL_H, "셸을 여는 중…");
            *y += 12.0;
            details_toggle(g, s, hits, x, y, w, section, "터미널 글꼴");
            if s.state.details[section as usize] {
                paint_fonts(g, s, hits, x, y, w);
            }
        }
        _ => ns::paint_setup_section(g, settings, hits, x, y, w, section),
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

fn paint_ready(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    settings: &crate::native_settings::Snapshot,
    hits: &mut Vec<crate::native_settings::Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    use crate::native_settings::Target;
    for (index, (section, _, _)) in STEPS.iter().enumerate() {
        let value = quick_value(s, settings, *section);
        text(g, x, *y + 10.0, SECTION_LABELS[*section as usize], 12.5, theme::text(), true);
        let shown = fit(g, &value, w - 100.0, 11.5, false);
        text(g, x, *y + 32.0, &shown, 11.5, theme::text_dim(), false);
        text_button(g, s, hits, (x + w - 64.0, *y + 14.0, 64.0, 28.0), "변경", Target::Onboarding(Action::Go(index as u8 + 1)));
        divider(g, x, *y + 59.0, w);
        *y += 60.0;
    }
    let provider = if settings.preferred_agent == "codex" { AccountProvider::Codex } else { AccountProvider::Claude };
    if s.state.data.auth(provider).status == AuthStatus::NotInstalled {
        *y += 18.0;
        g.queue_icon("triangle-alert", x, *y + 6.0, 14.0, theme::text_dim());
        let message = fit(g, "에이전트가 아직 설치되지 않았어요. 에이전트 단계에서 바로 설치할 수 있어요", w - 150.0, 11.5, false);
        text(g, x + 22.0, *y + 7.0, &message, 11.5, theme::text(), false);
        button(g, s, hits, (x + w - 104.0, *y, 104.0, 26.0), "설치하러 가기", Target::Onboarding(Action::Go(3)), true);
        *y += 40.0;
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
        _ => {
            if s.shell.is_empty() {
                "시스템 기본".into()
            } else {
                s.shell.clone()
            }
        }
    }
}

/// 기존 터미널(Mac 터미널·iTerm2·Windows Terminal)의 색과 글꼴 가져오기.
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
        if windows { "Windows Terminal에서 가져오기" } else { "Mac 터미널에서 가져오기" },
        "색상과 글꼴만 읽고 원본 프로필은 바꾸지 않습니다",
    );
    if s.state.data.imports.is_empty() {
        empty_slab(
            g,
            x,
            y,
            w,
            if windows {
                "가져올 Windows Terminal 프로필을 찾지 못했어요"
            } else {
                "가져올 Apple Terminal 또는 iTerm2 프로필을 찾지 못했어요"
            },
        );
    }
    for source in s.state.data.imports.iter() {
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

fn paint_auth(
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
        "첫 터미널에서 먼저 쓸 Agent",
        "로그인된 항목을 기본으로 고를 수 있습니다",
    );
    for provider in [AccountProvider::Claude, AccountProvider::Codex] {
        auth_row(g, s, hits, x, y, w, provider);
    }
    *y += 12.0;
    // 목업: 채움 없이 회색 왼쪽 선 하나에 작은 안내문.
    let rect = (x, *y, w, 36.0);
    g.rect(rect.0, rect.1, 2.0, rect.3, theme::border());
    text(
        g,
        rect.0 + 14.0,
        rect.1 + 11.0,
        "인증정보는 각 도구가 보관하고, kasaterm은 토큰이나 비밀번호를 저장하지 않아요.",
        11.0,
        theme::text_dim(),
        false,
    );
    *y += 48.0;
}

fn auth_row(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<crate::native_settings::Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
    provider: AccountProvider,
) {
    use crate::native_settings::Target;
    let auth = s.state.data.auth(provider);
    let selected = s.preferred_agent
        == match provider {
            AccountProvider::Claude => "claude",
            AccountProvider::Codex => "codex",
        };
    let rect = (x, *y, w, 56.0);
    if selected {
        // 목업 .sel — 행을 살짝 감싸는 강조색 테두리만.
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
    g.queue_icon(
        provider.icon(),
        rect.0 + 2.0,
        rect.1 + 17.0,
        22.0,
        theme::text(),
    );
    let label = provider.label();
    text(
        g,
        rect.0 + 40.0,
        rect.1 + 10.0,
        label,
        12.5,
        theme::text(),
        true,
    );
    if selected {
        let lw = g.measure_chrome_text(label, 12.5, true);
        text(
            g,
            rect.0 + 46.0 + lw,
            rect.1 + 11.0,
            "기본",
            11.0,
            theme::accent(),
            false,
        );
    }
    text(
        g,
        rect.0 + 40.0,
        rect.1 + 31.0,
        auth.account
            .as_deref()
            .unwrap_or_else(|| auth_label(auth.status)),
        11.0,
        theme::text_dim(),
        false,
    );
    if auth.logged_in() {
        if !selected {
            text_button(
                g,
                s,
                hits,
                (rect.0 + rect.2 - 72.0, rect.1 + 15.0, 72.0, 26.0),
                "기본으로",
                Target::Onboarding(Action::Preferred(provider)),
            );
        }
        hit(
            hits,
            Target::Onboarding(Action::Preferred(provider)),
            rect,
            crate::native_settings::HitCursor::Pointer,
        );
    } else if settings::hidden_login_running() {
        button(
            g,
            s,
            hits,
            (rect.0 + rect.2 - 64.0, rect.1 + 15.0, 64.0, 26.0),
            "취소",
            Target::Onboarding(Action::CancelLogin),
            false,
        );
    } else if auth.status == AuthStatus::LoggedOut {
        button(
            g,
            s,
            hits,
            (rect.0 + rect.2 - 64.0, rect.1 + 15.0, 64.0, 26.0),
            "로그인",
            Target::Onboarding(Action::Login(provider)),
            true,
        );
    } else if s.state.installing == Some(provider) {
        g.queue_icon("rotate-cw", rect.0 + rect.2 - 96.0, rect.1 + 21.0, 14.0, theme::text_mute());
        text(g, rect.0 + rect.2 - 76.0, rect.1 + 21.0, "설치 중…", 11.5, theme::text_dim(), false);
    } else if auth.status == AuthStatus::NotInstalled {
        button(
            g,
            s,
            hits,
            (rect.0 + rect.2 - 64.0, rect.1 + 15.0, 64.0, 26.0),
            "설치",
            Target::Onboarding(Action::Install(provider)),
            true,
        );
    } else if auth.status == AuthStatus::Checking {
        g.queue_icon(
            "rotate-cw",
            rect.0 + rect.2 - 22.0,
            rect.1 + 21.0,
            14.0,
            theme::text_mute(),
        );
    }
    divider(g, x, rect.1 + 55.0, w);
    *y += 56.0;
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

/// 처음 쓰는 PC 는 에이전트가 안 깔려 있다. 마법사 셸에 넣을 공식 설치 명령과 안내.
/// Windows 는 첫 셸이 cmd·PowerShell·Git Bash 중 무엇이든 돌도록 PowerShell 을 불러 공식 스크립트를 탄다.
fn install_command(provider: AccountProvider) -> (&'static str, &'static str) {
    const RUNNING: &str = "아래 셸에서 설치하고 있어요. 끝나면 「로그인」이 나타나요";
    match provider {
        AccountProvider::Claude if cfg!(windows) => {
            ("powershell -NoProfile -Command \"irm https://claude.ai/install.ps1 | iex\"", RUNNING)
        }
        AccountProvider::Claude => ("curl -fsSL https://claude.ai/install.sh | bash", RUNNING),
        AccountProvider::Codex => (
            "npm install -g @openai/codex",
            "아래 셸에서 설치하고 있어요. Codex 는 Node.js 가 있어야 해요",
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
fn section(g: &mut gpu::GpuRenderer, x: f32, y: &mut f32, title: &str, subtitle: &str) {
    let line = if subtitle.is_empty() {
        title.to_string()
    } else {
        format!("{title} — {subtitle}")
    };
    text(g, x, *y + 6.0, &line, 11.5, theme::text_dim(), false);
    *y += 32.0;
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
    fn wizard_walks_welcome_steps_and_ready_without_losing_choices() {
        let mut state = State::default();
        assert_eq!(state.page, WELCOME);
        // 목록을 읽는 동안에도 환영 쪽에서 넘어간다 — 단계 쪽이 읽는 중 표시를 그린다.
        assert!(state.next());
        assert_eq!(state.page, 1);
        state.loaded = true;
        state.details[3] = true;
        assert!(state.go(4));
        assert!(state.next());
        assert_eq!(state.page, READY);
        assert!(!state.next());
        assert!(!state.go(READY + 1));
        assert!(state.back());
        assert_eq!(state.page, 4);
        assert!(state.details[3]);
        assert!(state.go(WELCOME));
        assert!(!state.back());
        assert_eq!(STEPS.iter().map(|step| step.0).collect::<std::collections::BTreeSet<_>>().len(), 4);
    }

    #[test]
    fn wizard_column_stays_inside_window_and_centers() {
        for width in [320.0, 390.0, 520.0, 640.0, 760.0, 1280.0, 2560.0] {
            let (x, content) = wizard_column(0.0, width);
            assert!(content <= 720.0 && content > 0.0);
            assert!(x >= 20.0 - 0.01 && x + content <= width - 20.0 + 0.01);
            assert!((x - (width - x - content)).abs() < 0.01);
        }
    }

    #[test]
    fn auth_reload_preserves_page_and_details() {
        let mut state = State::default();
        let mut data = Data::default();
        data.claude.status = AuthStatus::LoggedIn;
        state.apply_loaded(data.clone());
        state.go(3);
        state.details[1] = true;
        state.apply_loaded(data);
        assert_eq!(state.page, 3);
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
    fn login_actions_are_guarded_before_a_second_job_can_spawn() {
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

        let action = include_str!("native_onboarding.rs")
            .split_once("Action::Login(provider) =>")
            .unwrap()
            .1
            .split_once("Action::CancelLogin")
            .unwrap()
            .0;
        assert!(
            action.find("hidden_login_running").unwrap() < action.find("settings_apply").unwrap()
        );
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
