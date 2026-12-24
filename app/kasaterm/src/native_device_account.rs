use super::*;
use kasa_device::account_sync::prefs::Group;
use kasa_identity::oauth_accounts::Provider;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[path = "native_account_profile.rs"]
pub(crate) mod profile;

#[path = "native_op_approval.rs"]
pub(crate) mod op;
#[path = "native_login_vault.rs"]
pub(crate) mod vault;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// 로그인이 끝났다.
    Login,
    Cancel,
    AskLogout,
    Logout,
    AskDelete,
    DeleteAccount,
    AccountDeleted { complete: bool },
    OAuth(Provider),
    Linked,
    CancelOAuth,
    /// The provider signed in an identity no account has yet; the person picks one.
    Choose,
    OpenClaim,
    /// 이미 있는 계정의 아이디·비밀번호를 한 번 확인하고 그 계정에 잇는다.
    Claim,
    Signup,
    CancelChoice,
    OpenTerms,
    OpenPrivacy,
    OpenRecovery,
    Op(op::Act),
    /// 설정 묶음 하나를 다른 기기와 맞추거나(`true`) 이 기기만 따로 쓴다.
    Share(Group, bool),
}

/// 계정이 맞춰 주는 설정 묶음의 이름과 든 것.
const SHARED: [(Group, &str, &str); 4] = [
    (Group::Look, "모양", "앱 아이콘, 테마, 강조색, 모서리, 화면 글꼴"),
    (Group::Work, "작업 표시", "비와 프로세스바, 세기, 바람"),
    (Group::Layout, "사이드바와 칸", "메뉴 차례, 방 펼치기, 칸 여백과 초점, 탭"),
    (Group::Terminal, "터미널", "글자 크기, 커서, 선택, 스크롤"),
];
const SHARED_NOTE: &str = "끄면 이 기기만 따로 써요. 다시 켜면 다른 기기에서 쓰던 값을 따라요. 알림, 창 투명도, 화면 배율은 늘 기기마다 달라요.";

/// An unlinked provider sign-in waiting for the person's answer. The gateway ticket stays in
/// `device_auth`; this holds only what the page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Choice {
    flow_id: String,
    provider: Provider,
    display: String,
    signup: bool,
    claim: bool,
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) account: String,
    pub(crate) password: String,
    confirm_logout: bool,
    confirm_delete: bool,
    status: serde_json::Value,
    message: Option<(String, bool)>,
    pending: Option<Receiver<Result<Action, String>>>,
    providers: serde_json::Value,
    provider_check: Option<Receiver<serde_json::Value>>,
    provider_checked: Option<std::time::Instant>,
    oauth_cancel: Option<Arc<AtomicBool>>,
    oauth_code_rx: Option<Receiver<String>>,
    oauth_code: Option<String>,
    choice_rx: Option<Receiver<Choice>>,
    choice: Option<Choice>,
    pub(crate) op: op::State,
    pub(crate) profile: profile::State,
    /// 이 기기만 따로 쓰는 설정 묶음.
    apart: Vec<Group>,
    /// 검증 실행의 로그인 화면 — 느린 틱이 실제 로그인 상태로 덮지 않는다.
    pinned: bool,
}

#[derive(Clone)]
pub(crate) struct View {
    account: String,
    password_mask: String,
    confirm_logout: bool,
    confirm_delete: bool,
    can_delete: bool,
    deletion_needs_password: bool,
    status: serde_json::Value,
    message: Option<(String, bool)>,
    busy: bool,
    providers: serde_json::Value,
    oauth_waiting: bool,
    oauth_code: Option<String>,
    choice: Option<Choice>,
    op: op::View,
    profile: profile::View,
    apart: Vec<Group>,
}

pub(crate) fn mask(value: &str) -> String {
    "•".repeat(value.chars().count())
}

/// 이 페이지의 입력칸인가.
pub(crate) fn owns(field: SettingsInput) -> bool {
    matches!(
        field,
        SettingsInput::DeviceAccountName
            | SettingsInput::DeviceAccountPassword
    )
}

/// 가려 그리고, 되돌림 기록·복사에 안 싣고, Esc 면 비우는 칸.
pub(crate) fn secret(field: SettingsInput) -> bool {
    field == SettingsInput::DeviceAccountPassword
}

impl State {
    /// 이 페이지 입력칸의 글. 다른 칸이면 `None`.
    pub(crate) fn field(&mut self, field: SettingsInput) -> Option<&mut String> {
        Some(match field {
            SettingsInput::DeviceAccountName => &mut self.account,
            SettingsInput::DeviceAccountPassword => &mut self.password,
            _ => return None,
        })
    }

    pub(crate) fn refresh(&mut self) {
        if !self.pinned {
            self.status = kasa_device::device_auth::status();
        }
        self.apart = kasa_device::account_sync::prefs::off(&crate::socket::read_settings());
        if self.provider_check.is_none()
            && self
                .provider_checked
                .is_none_or(|checked| checked.elapsed().as_secs() >= 30)
        {
            let (tx, rx) = mpsc::channel();
            self.provider_check = Some(rx);
            self.provider_checked = Some(std::time::Instant::now());
            std::thread::spawn(move || {
                let providers =
                    kasa_device::device_auth::handle(&serde_json::json!({"op":"oauth_providers"}))
                        .unwrap_or_else(|_| serde_json::json!({"state":"unavailable"}));
                let _ = tx.send(providers);
            });
        }
    }

    pub(crate) fn view(&self) -> View {
        View {
            account: self.account.clone(),
            password_mask: mask(&self.password),
            confirm_logout: self.confirm_logout,
            confirm_delete: self.confirm_delete,
            can_delete: self.profile.can_delete(),
            deletion_needs_password: self.profile.deletion_needs_password(),
            status: self.status.clone(),
            message: self.message.clone(),
            busy: self.pending.is_some(),
            providers: self.providers.clone(),
            oauth_waiting: self.oauth_cancel.is_some(),
            oauth_code: self.oauth_code.clone(),
            choice: self.choice.clone(),
            op: self.op.view(self.status["logged_in"] == true),
            profile: self.profile.view(),
            apart: self.apart.clone(),
        }
    }

    /// Verification-run screens of the sign-in page with providers enabled and, optionally, an
    /// unlinked sign-in waiting for the account choice. Holds no gateway capability.
    /// Signed-in account page with a profile, as if the gateway answered. Holds no capability.
    pub(crate) fn fixture_signed_in(&mut self) {
        self.fixture(false, false);
        self.status = serde_json::json!({"state":"connected","credential_saved":true,"logged_in":true,
            "account":"fixture","display_name":"나"});
        self.pinned = true;
        self.profile.fixture();
    }

    pub(crate) fn fixture(&mut self, choice: bool, claim: bool) {
        self.providers = serde_json::json!({"state":"ready","providers":[
            {"id":"apple","enabled":true},{"id":"google","enabled":true},{"id":"github","enabled":true}]});
        self.provider_check = None;
        self.provider_checked = Some(std::time::Instant::now());
        self.choice = choice.then(|| Choice {
            flow_id: String::new(),
            provider: Provider::Google,
            display: "person@example.com".into(),
            signup: true,
            claim,
        });
    }

    pub(crate) fn hide(&mut self) {
        self.password.clear();
        self.confirm_logout = false;
        self.confirm_delete = false;
        if let Some(cancel) = &self.oauth_cancel {
            if !cancel.swap(true, Ordering::AcqRel) {
                kasa_device::device_auth::cancel_oauth();
            }
        }
        if self.choice.take().is_some() {
            kasa_device::device_auth::cancel_oauth();
        }
    }

    fn poll(&mut self) -> bool {
        let mut changed = false;
        match self.oauth_code_rx.as_ref().map(Receiver::try_recv) {
            Some(Ok(code)) => {
                self.oauth_code = Some(code);
                self.oauth_code_rx = None;
                changed = true;
            }
            Some(Err(TryRecvError::Disconnected)) => self.oauth_code_rx = None,
            _ => {}
        }
        match self.provider_check.as_ref().map(Receiver::try_recv) {
            Some(Ok(providers)) => {
                self.providers = providers;
                self.provider_check = None;
                changed = true;
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.provider_check = None;
                changed = true;
            }
            _ => {}
        }
        let result = match self.pending.as_ref().map(Receiver::try_recv) {
            Some(Ok(result)) => result,
            Some(Err(TryRecvError::Disconnected)) => {
                Err("요청을 마치지 못했어요. 다시 시도해 주세요".into())
            }
            _ => return changed,
        };
        self.pending = None;
        self.oauth_cancel = None;
        self.oauth_code = None;
        self.oauth_code_rx = None;
        if let Some(choice) = self.choice_rx.take().and_then(|rx| rx.try_recv().ok()) {
            self.choice = Some(choice);
        }
        match result {
            Ok(Action::Choose) => {}
            // A wrong password or a short lockout keeps the choice so the person can try again.
            Err(error) if self.choice.is_some() && (error == BAD_CREDENTIALS || error == RATE_LIMITED) => {
                self.message = Some((error, true));
            }
            Ok(Action::Login) => {
                self.choice = None;
                self.profile.refresh_now();
                // 관문에 붙은 즉시 다른 기기의 에이전트 계정 목록을 받는다.
                kasa_device::agent_accounts::poke();
                self.message = Some((
                    "로그인을 저장했어요. 연결 서버를 확인하고 있어요".into(),
                    false,
                ));
            }
            Ok(Action::Linked) => {
                self.profile.refresh_now();
                self.message = Some(("이 KASA 계정에 로그인 방법을 연결했어요".into(), false))
            }
            Ok(Action::AccountDeleted { complete }) => {
                self.hide();
                self.status = kasa_device::device_auth::status();
                self.message = Some((if complete {
                    "KASA 계정을 삭제했어요."
                } else {
                    "계정 삭제를 접수했어요. 서버가 남은 데이터를 정리하고 있어요."
                }.into(), false));
            }
            Ok(Action::CancelOAuth) => self.message = Some(("로그인을 취소했어요".into(), false)),
            Ok(Action::CancelChoice) => self.choice = None,
            Ok(_) => {
                self.confirm_logout = false;
                self.message = Some(("이 기기에서 로그아웃했어요".into(), false));
            }
            Err(error) => {
                self.choice = None;
                self.message = Some((error, true));
            }
        }
        true
    }
}

const BAD_CREDENTIALS: &str = "아이디나 비밀번호를 확인해 주세요";
const RATE_LIMITED: &str = "로그인 시도가 많아요. 잠시 후 다시 시도해 주세요";

fn safe_error(error: &str) -> String {
    if error.contains("setup_required") {
        "이 로그인 방법은 서버의 공급자 설정이 필요해요".into()
    } else if error.contains("account_not_linked") {
        "이 로그인이 연결된 KASA 계정이 없어요".into()
    } else if error.contains("already_linked") {
        "이미 다른 KASA 계정에 연결된 로그인이에요. 계정은 자동으로 합치지 않아요".into()
    } else if error.contains("cancelled") {
        "브라우저에서 로그인을 취소했어요".into()
    } else if error.contains("expired") || error.contains("account_changed") {
        "로그인 요청이 만료되었거나 계정이 바뀌었어요. 다시 시작해 주세요".into()
    } else if error.contains("아이디나 비밀번호") || error.contains("bad_credentials") {
        BAD_CREDENTIALS.into()
    } else if error.contains("signup_disabled") {
        "이 서버는 새 계정을 받지 않아요. 기존 계정에 연결해 주세요".into()
    } else if error.contains("account_disabled") {
        "사용이 막힌 계정이에요".into()
    } else if error.contains("너무 여러 번") || error.contains("rate_limited") {
        RATE_LIMITED.into()
    } else if error.contains("관문이 꺼져") {
        "기기 연결 서버가 꺼져 있어요".into()
    } else {
        "요청을 마치지 못했어요. 연결 상태를 확인하고 다시 시도해 주세요".into()
    }
}

impl App {
    pub(crate) fn device_account_poll(&mut self) {
        self.op_approval_poll();
        self.browser_sync_ask_poll();
        let profile = self.account_profile_poll();
        if self.device_account.poll() || profile {
            self.device_account.refresh();
            self.chrome_dirty = true;
            self.settings_request_redraw();
        }
        if !self.settings_window_open() {
            self.device_account.hide();
        }
    }

    /// 입력칸의 Enter — 아이디면 비밀번호로 가고, 비밀번호면 보낸다.
    pub(crate) fn device_account_enter(&mut self, field: SettingsInput) {
        if self.device_account.confirm_delete {
            self.native_settings_blur();
        } else if field == SettingsInput::DeviceAccountName {
            let next = SettingsInput::DeviceAccountPassword;
            self.native_settings_focus(next);
            self.settings_scene.set_keyboard_focus(Some(Target::Focus(next)));
            self.chrome_dirty = true;
        } else {
            self.device_account_action(Action::Claim);
        }
    }

    pub(crate) fn device_account_action(&mut self, action: Action) {
        let legal_url = match action {
            Action::OpenTerms => Some("https://kasa.page/terms/"),
            Action::OpenPrivacy => Some("https://kasa.page/privacy/"),
            _ => None,
        };
        if let Some(url) = legal_url {
            crate::chrome::open_url_in_browser(url);
            return;
        }
        if action == Action::OpenRecovery {
            if self.device_account.providers["password_recovery"] == true {
                if let Some(gateway) = kasa_device::mobile::gateway().filter(|url| kasa_identity::oauth_accounts::valid_origin(url)) {
                    crate::chrome::open_url_in_browser(&format!("{gateway}/relay/recovery"));
                }
            }
            return;
        }
        if let Action::Op(act) = action {
            self.op_approval_action(act);
            return;
        }
        if let Action::Share(group, on) = action {
            let saved = crate::socket::settings_file_path().ok_or(())
                .and_then(|path| kasa_device::account_sync::prefs::set_shared(&path, group, on).map_err(|_| ()));
            if saved.is_err() {
                self.set_toast("설정을 저장하지 못했어요".into());
            }
            self.device_account.refresh();
            return;
        }
        if action == Action::CancelOAuth {
            if let Some(cancel) = &self.device_account.oauth_cancel {
                if !cancel.swap(true, Ordering::AcqRel) {
                    kasa_device::device_auth::cancel_oauth();
                }
            }
            return;
        }
        if self.device_account.pending.is_some() {
            return;
        }
        self.device_account.message = None;
        match action {
            Action::OpenTerms | Action::OpenPrivacy | Action::OpenRecovery | Action::Share(..) => unreachable!(),
            Action::Cancel => self.device_account.hide(),
            Action::AskLogout => self.device_account.confirm_logout = true,
            Action::AskDelete => {
                if self.device_account.profile.can_delete() && self.device_account.status["logged_in"] == true {
                    self.device_account.password.clear();
                    self.device_account.confirm_delete = true;
                    if self.device_account.profile.deletion_needs_password() {
                        self.native_settings_focus(SettingsInput::DeviceAccountPassword);
                    }
                }
            }
            Action::DeleteAccount => {
                if !self.device_account.confirm_delete {
                    return;
                }
                let password = std::mem::take(&mut self.device_account.password);
                if password.is_empty() && self.device_account.profile.deletion_needs_password() {
                    self.device_account.message = Some(("지금 비밀번호를 입력해 주세요.".into(), true));
                    self.chrome_dirty = true;
                    return;
                }
                self.native_settings_blur();
                let (tx, rx) = mpsc::channel();
                self.device_account.pending = Some(rx);
                std::thread::spawn(move || {
                    let params = serde_json::json!({"op":"account_delete","password":password});
                    let result = kasa_device::device_auth::handle(&params)
                        .map(|result| Action::AccountDeleted { complete: result["status"] == "complete" })
                        .map_err(|error| deletion_error(&error.to_string()));
                    let _ = tx.send(result);
                });
            }
            Action::AccountDeleted { .. } => unreachable!(),
            Action::OAuth(provider) => {
                if !provider_enabled(&self.device_account.providers, provider) {
                    return;
                }
                self.native_settings_blur();
                self.device_account.password.clear();
                let link = self.device_account.status["logged_in"] == true;
                let cancel = Arc::new(AtomicBool::new(false));
                self.device_account.oauth_cancel = Some(cancel.clone());
                let (code_tx, code_rx) = mpsc::channel();
                self.device_account.oauth_code_rx = Some(code_rx);
                self.device_account.oauth_code = None;
                let (choice_tx, choice_rx) = mpsc::channel();
                self.device_account.choice_rx = Some(choice_rx);
                self.device_account.choice = None;
                let (tx, rx) = mpsc::channel();
                self.device_account.pending = Some(rx);
                std::thread::spawn(move || {
                    let result = run_oauth(provider, link, &cancel, code_tx, choice_tx);
                    let _ = tx.send(result);
                });
            }
            Action::Login | Action::Linked | Action::Choose | Action::CancelOAuth | Action::Op(_) => {}
            Action::OpenClaim => {
                if let Some(choice) = self.device_account.choice.as_mut() {
                    choice.claim = true;
                    self.native_settings_focus(SettingsInput::DeviceAccountName);
                }
            }
            Action::Claim | Action::Signup | Action::CancelChoice => {
                let Some(choice) = self.device_account.choice.clone() else {
                    return;
                };
                if action == Action::Claim
                    && (self.device_account.account.trim().is_empty()
                        || self.device_account.password.is_empty())
                {
                    self.device_account.message =
                        Some(("아이디와 비밀번호를 입력해 주세요".into(), true));
                    self.chrome_dirty = true;
                    return;
                }
                self.native_settings_blur();
                let params = match action {
                    Action::Claim => serde_json::json!({"op":"oauth_claim","flow_id":choice.flow_id,
                        "account":self.device_account.account.trim(),
                        "password":std::mem::take(&mut self.device_account.password)}),
                    Action::Signup => {
                        serde_json::json!({"op":"oauth_signup","flow_id":choice.flow_id})
                    }
                    _ => serde_json::json!({"op":"oauth_cancel","flow_id":choice.flow_id}),
                };
                let (tx, rx) = mpsc::channel();
                self.device_account.pending = Some(rx);
                std::thread::spawn(move || {
                    let result = kasa_device::device_auth::handle(&params)
                        .map(|_| {
                            if action == Action::CancelChoice {
                                Action::CancelChoice
                            } else {
                                Action::Login
                            }
                        })
                        .map_err(|error| safe_error(&error.to_string()));
                    let _ = tx.send(result);
                });
            }
            Action::Logout => {
                self.native_settings_blur();
                let (tx, rx) = mpsc::channel();
                self.device_account.pending = Some(rx);
                std::thread::spawn(move || {
                    let result = kasa_device::device_auth::handle(&serde_json::json!({"op":"logout"}))
                        .map(|_| Action::Logout)
                        .map_err(|error| safe_error(&error.to_string()));
                    let _ = tx.send(result);
                });
            }
        }
        self.chrome_dirty = true;
    }
}

fn deletion_error(error: &str) -> String {
    match error {
        "bad_credentials" => "지금 비밀번호가 맞지 않아요.",
        "password_required" => "지금 비밀번호를 입력해 주세요.",
        "deletion_pending" => "이미 계정 삭제를 진행 중이에요.",
        "deletion_unavailable" | "update_required" => "서버를 업데이트한 뒤 계정을 삭제할 수 있어요.",
        "rate_limited" => RATE_LIMITED,
        _ => "계정 삭제를 확인하지 못했어요. 잠시 뒤 다시 시도해 주세요.",
    }.into()
}

fn status_label(status: &serde_json::Value) -> (&'static str, bool) {
    match status["state"].as_str() {
        Some("connected") => ("계정으로 연결됨", false),
        Some("connecting") if !status["connection_error"].is_null() => {
            ("로그인 저장됨 · 연결 재시도 중", false)
        }
        Some("connecting") => ("로그인 저장됨 · 연결 확인 중", false),
        Some("reauth_required") => ("다시 로그인이 필요해요", true),
        Some("gateway_changed") => ("연결 서버가 바뀌었어요 · 다시 로그인", true),
        Some("gateway_off") => ("기기 연결 서버 꺼짐", true),
        Some("signed_out") => ("로그인 필요", false),
        _ => ("로그인 상태 확인 중", false),
    }
}

/// 화면의 갈래 — wgpu 와 AppKit 이 같은 차례로 고른다.
enum Face<'a> {
    Busy,
    Choice(&'a Choice),
    Delete,
    Logout,
    Account,
    SignIn,
}

impl View {
    fn face(&self) -> Face<'_> {
        // 로그인이 풀린 기기(`reauth_required`)는 자격을 들고 있어도 다시 로그인하는 화면이다.
        let signed_in = self.status["logged_in"] == true;
        if self.busy {
            Face::Busy
        } else if let Some(choice) = &self.choice {
            Face::Choice(choice)
        } else if self.confirm_delete && signed_in {
            Face::Delete
        } else if self.confirm_logout {
            Face::Logout
        } else if signed_in {
            Face::Account
        } else {
            Face::SignIn
        }
    }

    fn saved(&self) -> bool {
        self.status["credential_saved"] == true
    }
}

const PROVIDERS: [Provider; 3] = [Provider::Apple, Provider::Google, Provider::Github];
const SIGN_IN_NOTE: &str = "로그인하면 외형 같은 설정과 기기 목록을 이 계정의 다른 기기와 맞춰요. 처음이면 새 계정을 만들지, 이미 있는 계정에 연결할지 물어봐요.";
const LOGOUT_NOTE: &str = "이 기기에서만 로그아웃해요. 다른 기기의 로그인과 기기 연결 설정은 그대로예요.";
const DELETE_NOTE: &str = "모든 기기에서 로그아웃돼요. 프로필과 연결된 로그인, 서버에 동기화한 데이터를 영구 삭제해요.";

fn choice_title(choice: &Choice) -> String {
    if choice.display.is_empty() {
        provider_name(choice.provider).to_string()
    } else {
        format!("{} · {}", provider_name(choice.provider), choice.display)
    }
}

fn claim_note(choice: &Choice) -> String {
    format!(
        "기존 KASA 계정의 비밀번호를 이번 한 번만 확인해요. 다음부터는 {} 로그인만으로 들어와요.",
        provider_name(choice.provider)
    )
}

fn choice_note(choice: &Choice) -> &'static str {
    if choice.signup {
        "이미 쓰던 KASA 계정이 있으면 연결하세요. 새 계정을 만들면 기존 계정의 기기·설정과 따로 움직여요."
    } else {
        "이 서버는 새 계정을 받지 않아요. 기존 KASA 계정에 연결해 주세요."
    }
}

/// 로그인 방법을 아직 못 쓰는 까닭. 하나라도 쓸 수 있으면 None.
fn providers_missing(v: &View) -> Option<&'static str> {
    if PROVIDERS.into_iter().any(|provider| provider_enabled(&v.providers, provider)) {
        return None;
    }
    Some(match v.providers["state"].as_str() {
        Some("setup_required") => "외부 로그인 준비 중 · 서버에 공급자를 등록해야 사용할 수 있어요.",
        Some("isolated") => "검증 실행에서는 실제 계정 로그인을 사용하지 않아요.",
        Some("unavailable") => "로그인 방법을 확인하지 못했어요. 연결 서버의 상태와 업데이트를 확인해 주세요.",
        _ => "로그인 방법을 확인하고 있어요…",
    })
}

pub(super) fn paint(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    let v = &s.device_account;
    let act = |action| Target::Setting(SettingsAction::DeviceAccount(action));
    let row = |g: &mut gpu::GpuRenderer, hits: &mut Vec<Hit>, y: &mut f32, items: &[(&str, Action, bool)]| {
        let items: Vec<_> = items.iter().map(|(label, action, primary)| (*label, act(*action), *primary)).collect();
        *y += button_row(g, s, hits, (x, *y, w, CTL_H), &items, crate::native_layout::Align::Start) + 10.0;
    };
    let (status, error) = status_label(&v.status);
    profile::paint_head(g, s, x, y, w, status, error);
    match v.face() {
        Face::Busy => {
            let message = if v.oauth_waiting { "브라우저에서 로그인을 완료해 주세요" } else { "요청 처리 중…" };
            let message = fit(g, message, w, 12.0, false);
            draw_text(g, x, *y, &message, 12.0, theme::text_dim(), false);
            *y += ROW_H;
            if v.oauth_waiting {
                if let Some(code) = &v.oauth_code {
                    let label = fit(g, &format!("확인 코드 {code}"), w, 12.0, true);
                    draw_text(g, x, *y, &label, 12.0, theme::text(), true);
                    *y += ROW_H;
                }
                row(g, hits, y, &[("로그인 취소", Action::CancelOAuth, false)]);
            }
        }
        Face::Choice(choice) => {
            let who = fit(g, &choice_title(choice), w, 12.0, true);
            draw_text(g, x, *y, &who, 12.0, theme::text(), true);
            *y += 18.0;
            for line in wrap_words(g, "아직 KASA 계정에 연결되지 않은 로그인이에요.", w, 12.0) {
                draw_text(g, x, *y, &line, 12.0, theme::text(), false);
                *y += 18.0;
            }
            *y += 8.0;
            if choice.claim {
                text_field(g, s, hits, caret, x, *y, w, "아이디", &v.account,
                    SettingsInput::DeviceAccountName, s.settings_caret, false);
                *y += ROW_H;
                text_field(g, s, hits, caret, x, *y, w, "비밀번호", &v.password_mask,
                    SettingsInput::DeviceAccountPassword, s.settings_caret, false);
                *y += ROW_H;
                let mut buttons = vec![("연결하고 로그인", Action::Claim, true), ("취소", Action::CancelChoice, false)];
                if v.providers["password_recovery"] == true {
                    buttons.push(("비밀번호 찾기", Action::OpenRecovery, false));
                }
                row(g, hits, y, &buttons);
                info_slab(g, x, y, w, &claim_note(choice));
            } else {
                let mut buttons = vec![("기존 계정에 연결", Action::OpenClaim, true)];
                if choice.signup {
                    buttons.push(("새 계정 만들기", Action::Signup, false));
                }
                buttons.push(("취소", Action::CancelChoice, false));
                row(g, hits, y, &buttons);
                info_slab(g, x, y, w, choice_note(choice));
            }
        }
        Face::Delete => {
            draw_text(g, x, *y, "KASA 계정 삭제", 14.0, theme::danger(), true);
            *y += ROW_H;
            info_slab(g, x, y, w, DELETE_NOTE);
            if v.deletion_needs_password {
                text_field(g, s, hits, caret, x, *y, w, "지금 비밀번호", &v.password_mask,
                    SettingsInput::DeviceAccountPassword, s.settings_caret, false);
                *y += ROW_H;
            }
            row(g, hits, y, &[("계정 삭제", Action::DeleteAccount, true), ("취소", Action::Cancel, false)]);
        }
        Face::Logout => {
            info_slab(g, x, y, w, LOGOUT_NOTE);
            row(g, hits, y, &[("로그아웃", Action::Logout, true), ("취소", Action::Cancel, false)]);
        }
        Face::Account => {
            section_title(g, x, *y, "연결된 로그인", "");
            *y += 54.0;
            for provider in PROVIDERS {
                provider_row(g, s, hits, x, y, w, provider);
            }
            section_title(g, x, *y, "기기끼리 맞추기", "");
            *y += 54.0;
            for (group, title, _) in SHARED {
                let on = !v.apart.contains(&group);
                toggle_row(g, s, hits, x, y, w, title, on, SettingsAction::DeviceAccount(Action::Share(group, !on)));
            }
            info_slab(g, x, y, w, SHARED_NOTE);
            *y += 8.0;
            let mut buttons = vec![("로그아웃", Action::AskLogout, false)];
            if v.can_delete {
                buttons.push(("계정 삭제", Action::AskDelete, false));
            }
            row(g, hits, y, &buttons);
        }
        Face::SignIn => {
            section_title(g, x, *y, "로그인", "");
            *y += 54.0;
            for provider in PROVIDERS {
                provider_row(g, s, hits, x, y, w, provider);
            }
            *y += 8.0;
            info_slab(g, x, y, w, providers_missing(v).unwrap_or(SIGN_IN_NOTE));
            let mut buttons = vec![("이용약관", Action::OpenTerms, false), ("개인정보처리방침", Action::OpenPrivacy, false)];
            if v.saved() {
                buttons.insert(0, ("로그아웃", Action::AskLogout, false));
            }
            row(g, hits, y, &buttons);
        }
    }
    let notes = v.message.as_ref().map(|(message, error)| (message.as_str(), *error)).into_iter()
        .chain(v.status["sync"]["message"].as_str().map(|message| (message, false)))
        .chain(v.profile.outdated().map(|message| (message, false)));
    for (message, error) in notes {
        for line in wrap_words(g, &crate::native_strings::text(message), w, 10.5) {
            draw_text(g, x, *y, &line, 10.5, if error { theme::danger() } else { theme::text_dim() }, false);
            *y += 18.0;
        }
        *y += 4.0;
    }
    *y += 16.0;
}

fn provider_name(provider: Provider) -> &'static str {
    match provider {
        Provider::Google => "Google",
        Provider::Github => "GitHub",
        Provider::Apple => "Apple",
    }
}

/// 아이콘 이름과, 제 색으로 그리는지(아니면 글자색을 입힌다).
fn provider_icon(provider: Provider) -> (&'static str, bool) {
    match provider {
        Provider::Google => ("google", true),
        Provider::Github => ("github", false),
        Provider::Apple => ("apple", false),
    }
}

/// 공급자 한 줄 — 이어졌으면 메일·아이디와 체크, 아니면 단추 하나. 아직 모르면 아무것도 누르지 못한다.
enum Side {
    Waiting(&'static str),
    Linked(String),
    Button(&'static str),
}

fn provider_side(v: &View, provider: Provider) -> Side {
    if v.status["logged_in"] != true {
        return Side::Button("로그인");
    }
    match v.profile.link(provider) {
        profile::Link::Waiting(note) => Side::Waiting(note),
        profile::Link::Linked(display) => Side::Linked(display),
        profile::Link::Missing => Side::Button("연결"),
    }
}

fn provider_row(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32, provider: Provider) {
    let v = &s.device_account;
    let (icon, colored) = provider_icon(provider);
    if colored {
        g.queue_icon_colored(icon, x, *y + 12.0, 16.0, 1.0);
    } else {
        g.queue_icon(icon, x, *y + 12.0, 16.0, theme::text());
    }
    let side = provider_side(v, provider);
    let sub = match &side {
        Side::Waiting(note) => crate::native_strings::text(note).into_owned(),
        Side::Linked(display) => display.clone(),
        Side::Button(_) => String::new(),
    };
    draw_text(g, x + 26.0, *y + if sub.is_empty() { 11.0 } else { 4.0 }, provider_name(provider), 12.0, theme::text(), false);
    if !sub.is_empty() {
        let sub = fit(g, &sub, w - 26.0 - 34.0, 10.5, false);
        draw_text(g, x + 26.0, *y + 21.0, &sub, 10.5, theme::text_dim(), false);
    }
    match side {
        Side::Waiting(_) => {}
        Side::Linked(_) => g.queue_icon("check", x + w - 20.0, *y + 12.0, 16.0, theme::success()),
        Side::Button(label) => {
            let width = crate::native_controls::button_width(g, &crate::native_strings::text(label), CTL_H, false);
            let rect = (x + w - width, *y + (ROW_H - CTL_H) / 2.0, width, CTL_H);
            if provider_enabled(&v.providers, provider) {
                button(g, s, hits, rect, label, Target::Setting(SettingsAction::DeviceAccount(Action::OAuth(provider))), false);
            } else {
                crate::native_controls::content_button(g, rect, s.cursor, &crate::native_strings::text(label),
                    crate::native_controls::Style { enabled: false, ..Default::default() });
            }
        }
    }
    *y += ROW_H;
}

fn provider_enabled(providers: &serde_json::Value, provider: Provider) -> bool {
    providers["providers"].as_array().is_some_and(|providers| {
        providers
            .iter()
            .any(|entry| entry["id"] == provider.name() && entry["enabled"] == true)
    })
}

fn run_oauth(
    provider: Provider,
    link: bool,
    cancelled: &AtomicBool,
    code_tx: mpsc::Sender<String>,
    choice_tx: mpsc::Sender<Choice>,
) -> Result<Action, String> {
    let call = |params| {
        kasa_device::device_auth::handle(&params).map_err(|error| safe_error(&error.to_string()))
    };
    let started = call(serde_json::json!({"op":"oauth_start","provider":provider,"link":link}))?;
    let flow_id = started["flow_id"]
        .as_str()
        .ok_or_else(|| safe_error("oauth_unavailable"))?;
    // 관문이 앱 리다이렉트(PKCE)를 받으면 확인 코드가 없다 — 브라우저가 로그인 결과를 이 기기로 바로 돌려준다.
    if let Some(code) = started["user_code"].as_str() {
        let _ = code_tx.send(code.to_string());
    }
    if !cancelled.load(Ordering::Acquire) {
        let url = started["authorization_url"]
            .as_str()
            .ok_or_else(|| safe_error("oauth_unavailable"))?;
        crate::chrome::open_url_in_browser(url);
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(600);
    while !cancelled.load(Ordering::Acquire) && std::time::Instant::now() < deadline {
        let response = call(serde_json::json!({"op":"oauth_poll","flow_id":flow_id}));
        match response {
            Ok(value) if value["status"] == "complete" => return Ok(Action::Login),
            Ok(value) if value["status"] == "linked" => return Ok(Action::Linked),
            Ok(value) if value["status"] == "choose" => {
                let _ = choice_tx.send(Choice {
                    flow_id: flow_id.to_string(),
                    provider,
                    display: value["display"].as_str().unwrap_or_default().to_string(),
                    signup: value["signup_enabled"] == true,
                    claim: false,
                });
                return Ok(Action::Choose);
            }
            Err(error) => {
                let _ = call(serde_json::json!({"op":"oauth_cancel","flow_id":flow_id}));
                return Err(error);
            }
            _ => std::thread::sleep(std::time::Duration::from_secs(2)),
        }
    }
    let _ = call(serde_json::json!({"op":"oauth_cancel","flow_id":flow_id}));
    Ok(Action::CancelOAuth)
}

/// 「계정」의 AppKit 폼 — 위 wgpu `paint` 와 같은 갈래·문구·동작이다.
#[cfg(target_os = "macos")]
pub(super) fn appkit_page(s: &Snapshot) -> crate::macos_ui::settings::Page {
    use crate::macos_ui::settings::{Button, Control, Group, Page, Row, RowArt};
    let v = &s.device_account;
    let act = |label: &str, action: Action| Button::new(label, SettingsAction::DeviceAccount(action));
    let buttons = |buttons: Vec<Button>| Row::new("", "", Some(Control::Buttons(buttons)));
    let methods = |title: &'static str| {
        let mut group = Group::new(Some(title));
        for provider in PROVIDERS {
            let (icon, colored) = provider_icon(provider);
            let art = RowArt::new(super::appkit_art::svg(icon), 18.0);
            let (hint, control) = match provider_side(v, provider) {
                Side::Waiting(note) => (note.to_string(), None),
                Side::Linked(display) => (display, Some(Control::Check("연결됨"))),
                Side::Button(label) => (String::new(), Some(Control::Buttons(vec![
                    act(label, Action::OAuth(provider)).enabled(provider_enabled(&v.providers, provider)),
                ]))),
            };
            group.push(Row::new(provider_name(provider), hint, control).icon(if colored { art } else { art.template() }));
        }
        group
    };
    let (status, error) = status_label(&v.status);
    let head = profile::appkit_head(s, status);
    let mut groups = vec![Group::new(None).row(if error { head.warn() } else { head })];
    match v.face() {
        Face::Busy => {
            let message = if v.oauth_waiting { "브라우저에서 로그인을 완료해 주세요" } else { "요청 처리 중…" };
            let mut group = Group::new(None).row(Row::new(message, "", None));
            if v.oauth_waiting {
                if let Some(code) = &v.oauth_code {
                    group.push(Row::new(format!("{} {code}", crate::native_strings::text("확인 코드")), "", None));
                }
                group.push(buttons(vec![act("로그인 취소", Action::CancelOAuth)]));
            }
            groups.push(group);
        }
        Face::Choice(choice) => {
            let mut group = Group::new(None).row(Row::new(choice_title(choice), "아직 KASA 계정에 연결되지 않은 로그인이에요.", None));
            if choice.claim {
                group.push(Row::new("아이디", "", Some(Control::Field {
                    field: SettingsInput::DeviceAccountName,
                    value: v.account.clone(),
                    placeholder: String::new(),
                })));
                group.push(Row::new("비밀번호", "", Some(secret_field(SettingsInput::DeviceAccountPassword, &v.password_mask))));
                let mut row = vec![act("취소", Action::CancelChoice), act("연결하고 로그인", Action::Claim).primary()];
                if v.providers["password_recovery"] == true {
                    row.insert(0, act("비밀번호 찾기", Action::OpenRecovery));
                }
                group.push(buttons(row));
                groups.push(group.footer(claim_note(choice)));
            } else {
                let mut row = vec![act("기존 계정에 연결", Action::OpenClaim).primary()];
                if choice.signup {
                    row.push(act("새 계정 만들기", Action::Signup));
                }
                row.push(act("취소", Action::CancelChoice));
                group.push(buttons(row));
                groups.push(group.footer(choice_note(choice)));
            }
        }
        Face::Delete => {
            let mut group = Group::new(Some("KASA 계정 삭제")).row(Row::new("", DELETE_NOTE, None).warn());
            if v.deletion_needs_password {
                group.push(Row::new("지금 비밀번호", "", Some(secret_field(SettingsInput::DeviceAccountPassword, &v.password_mask))));
            }
            group.push(buttons(vec![act("취소", Action::Cancel), act("계정 삭제", Action::DeleteAccount).destructive()]));
            groups.push(group);
        }
        Face::Logout => groups.push(Group::new(None)
            .row(Row::new("", LOGOUT_NOTE, None))
            .row(buttons(vec![act("취소", Action::Cancel), act("로그아웃", Action::Logout).primary()]))),
        Face::Account => {
            groups.push(methods("연결된 로그인"));
            let mut shared = Group::new(Some("기기끼리 맞추기")).info(SHARED_NOTE);
            for (group, title, what) in SHARED {
                let on = !v.apart.contains(&group);
                shared.push(Row::new(title, "", Some(Control::Switch { on, toggle: SettingsAction::DeviceAccount(Action::Share(group, !on)) })).info(what));
            }
            groups.push(shared);
            let mut row = vec![act("로그아웃", Action::AskLogout)];
            if v.can_delete {
                row.push(act("계정 삭제", Action::AskDelete));
            }
            groups.push(Group::new(None).row(buttons(row)));
        }
        Face::SignIn => {
            groups.push(methods("로그인").footer(providers_missing(v).unwrap_or(SIGN_IN_NOTE)));
            let mut row = vec![act("이용약관", Action::OpenTerms), act("개인정보처리방침", Action::OpenPrivacy)];
            if v.saved() {
                row.insert(0, act("로그아웃", Action::AskLogout));
            }
            groups.push(Group::new(None).row(buttons(row)));
        }
    }
    if let Some((message, error)) = &v.message {
        let row = Row::new("", message.clone(), None);
        groups.push(Group::new(None).row(if *error { row.warn() } else { row }));
    }
    for message in v.status["sync"]["message"].as_str().into_iter().chain(v.profile.outdated()) {
        groups.push(Group::new(None).row(Row::new("", message, None)));
    }
    Page { note: None, groups }
}

/// 비밀 칸 — 원문은 화면 값에 없고 같은 길이의 가림 글만 있다(`mask`).
#[cfg(target_os = "macos")]
fn secret_field(field: SettingsInput, mask: &str) -> crate::macos_ui::settings::Control {
    crate::macos_ui::settings::Control::Secret { field, value: mask.to_owned(), placeholder: String::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_never_enters_the_render_view_or_error() {
        let state = State {
            password: "secret한글".into(),
            ..State::default()
        };
        assert_eq!(state.view().password_mask, "•".repeat(8));
        assert!(!safe_error("server echoed secret한글").contains("secret"));
    }

    #[test]
    fn pending_request_finishes_without_blocking_the_ui() {
        let (tx, rx) = mpsc::channel();
        let mut state = State {
            pending: Some(rx),
            ..State::default()
        };
        assert!(!state.poll());
        assert!(state.view().busy);
        drop(tx);
        assert!(state.poll());
        assert!(state.message.unwrap().1);
        assert!(state.pending.is_none());
    }

    #[test]
    fn leaving_the_page_clears_the_password() {
        let mut state = State {
            password: "temporary".into(),
            ..State::default()
        };
        state.hide();
        assert!(state.password.is_empty());
    }

    #[test]
    fn missing_provider_configuration_is_disabled_without_click_target() {
        for value in [
            serde_json::Value::Null,
            serde_json::json!({"providers":[]}),
            serde_json::json!({"providers":[{"id":"google","enabled":false}]}),
        ] {
            assert!(!provider_enabled(&value, Provider::Google));
            assert!(!provider_enabled(&value, Provider::Github));
        }
        assert!(provider_enabled(
            &serde_json::json!({"providers":[{"id":"google","enabled":true}]}),
            Provider::Google
        ));
    }

    #[test]
    fn leaving_settings_cancels_browser_login_and_hides_no_capability_in_view() {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut state = State {
            oauth_cancel: Some(cancel.clone()),
            ..Default::default()
        };
        assert!(state.view().oauth_waiting);
        state.hide();
        assert!(cancel.load(Ordering::Acquire));
    }

    #[test]
    fn app_confirmation_code_is_displayed_until_attempt_finishes() {
        let (result_tx, result_rx) = mpsc::channel();
        let (code_tx, code_rx) = mpsc::channel();
        let mut state = State {
            pending: Some(result_rx),
            oauth_code_rx: Some(code_rx),
            oauth_cancel: Some(Arc::new(AtomicBool::new(false))),
            ..Default::default()
        };
        code_tx.send("ABCD-1234".into()).unwrap();
        assert!(state.poll());
        assert_eq!(state.view().oauth_code.as_deref(), Some("ABCD-1234"));
        assert!(state.view().busy);
        result_tx.send(Ok(Action::CancelOAuth)).unwrap();
        assert!(state.poll());
        assert!(state.view().oauth_code.is_none());
    }

    #[test]
    fn unlinked_sign_in_waits_for_choice_and_survives_only_a_wrong_password() {
        let (result_tx, result_rx) = mpsc::channel();
        let (choice_tx, choice_rx) = mpsc::channel();
        let mut state = State {
            pending: Some(result_rx),
            choice_rx: Some(choice_rx),
            oauth_cancel: Some(Arc::new(AtomicBool::new(false))),
            ..Default::default()
        };
        let choice = Choice {
            flow_id: "flow".into(),
            provider: Provider::Google,
            display: "person@example.com".into(),
            signup: true,
            claim: false,
        };
        choice_tx.send(choice.clone()).unwrap();
        result_tx.send(Ok(Action::Choose)).unwrap();
        assert!(state.poll());
        assert_eq!(state.view().choice, Some(choice));
        assert!(!state.view().busy && !state.view().oauth_waiting);

        let (tx, rx) = mpsc::channel();
        state.pending = Some(rx);
        tx.send(Err(safe_error("bad_credentials"))).unwrap();
        assert!(state.poll());
        assert!(state.choice.is_some(), "a wrong password dropped the choice");
        assert!(state.message.as_ref().unwrap().1);

        let (tx, rx) = mpsc::channel();
        state.pending = Some(rx);
        tx.send(Err(safe_error("expired"))).unwrap();
        assert!(state.poll());
        assert!(state.choice.is_none());
    }

    #[test]
    fn a_linked_sign_in_shows_a_check_and_an_expired_device_signs_in_again() {
        let mut state = State::default();
        state.fixture_signed_in();
        assert!(matches!(state.view().face(), Face::Account));
        assert!(matches!(provider_side(&state.view(), Provider::Google), Side::Linked(_)));
        assert!(matches!(provider_side(&state.view(), Provider::Apple), Side::Button("연결")));
        state.status = serde_json::json!({"state":"reauth_required","credential_saved":true,"logged_in":false});
        assert!(matches!(state.view().face(), Face::SignIn));
        assert!(matches!(provider_side(&state.view(), Provider::Google), Side::Button("로그인")));
    }

    #[test]
    fn leaving_the_page_drops_a_waiting_choice() {
        let mut state = State::default();
        state.fixture(true, true);
        assert!(state.view().choice.is_some());
        state.hide();
        assert!(state.view().choice.is_none());
    }
}
