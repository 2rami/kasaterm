//! 설정 창과 첫 실행 패널의 네이티브 그리기와 편집.
//!
//! 페인터는 파일이나 HTTP를 읽지 않는다. 열 때와 파일을 바꾸는 액션 뒤에 만든
//! 캐시와 `App`의 메모리 값만 스냅샷으로 받아, 렌더 중 I/O와 재차용을 함께 막는다.

use super::*;
mod notifications;
mod shortcuts;
mod login_probe;
mod typography;
pub(crate) mod appearance_shell;

#[path = "native_device_account.rs"]
pub(crate) mod device_account;

#[path = "native_appearance_preview.rs"]
mod appearance_preview;
pub(crate) mod devices;
#[cfg(target_os = "macos")]
mod devices_appkit;
#[cfg(target_os = "macos")]
mod feedback_appkit;
mod general;
#[cfg(target_os = "macos")]
mod appkit_rows;
#[cfg(target_os = "macos")]
mod notifications_appkit;
#[cfg(target_os = "macos")]
mod terminal_appkit;
#[cfg(target_os = "macos")]
mod appearance_appkit;
#[cfg(target_os = "macos")]
mod window_panes_appkit;
#[cfg(target_os = "macos")]
mod agents_appkit;
#[cfg(target_os = "macos")]
mod appkit_art;
#[cfg(target_os = "macos")]
mod characters_appkit;

pub(crate) type Rect = (f32, f32, f32, f32);

pub(crate) fn content_area(window: (f32, f32), sidebar: f32, status: f32) -> Rect {
    (sidebar, title_h(), (window.0 - sidebar).max(1.0), (window.1 - title_h() - status).max(1.0))
}

fn ime_window_rect(rect: Rect, ui_zoom: f32) -> Rect {
    (rect.0 * ui_zoom, rect.1 * ui_zoom, rect.2 * ui_zoom, rect.3 * ui_zoom)
}

const HEADER_H: f32 = 60.0;
const ROW_H: f32 = 48.0;
pub(crate) const CTL_H: f32 = crate::native_controls::CONTROL_HEIGHT;
const CONTENT_MAX_W: f32 = 800.0;
const NAV_GAP: f32 = 0.0;

fn content_column(ax:f32,aw:f32,nav_w:f32)->(f32,f32) {
    content_column_with_max(ax,aw,nav_w,CONTENT_MAX_W)
}
fn content_column_with_max(ax:f32,aw:f32,nav_w:f32,max:f32)->(f32,f32) {
    let gap=if nav_w>0.0 {NAV_GAP} else {0.0};
    let gutter=if nav_w==0.0 {16.0} else {24.0};
    let available=(aw-nav_w-gap-2.0*gutter).max(0.0);
    let width=available.min(max);
    (ax+nav_w+gap+gutter+((available-width)*0.5).floor(),width)
}
/// AppKit 껍데기의 본문 열 — 사이드바는 본문 자리 밖이라 좌우 24 만 둔다.
fn shell_content_column(x: f32, width: f32, max: f32) -> (f32, f32) {
    let available = (width - 48.0).max(0.0);
    let column = available.min(max);
    (x + 24.0 + ((available - column) * 0.5).floor(), column)
}

fn appearance_content_column(x: f32, width: f32, nav: f32) -> (f32, f32) {
    let max = if width >= 1440.0 { 1120.0 } else { CONTENT_MAX_W };
    content_column_with_max(x, width, nav, max)
}

const SPRITE_DROP_MAX_BYTES: u64 = 4 << 20;
const THEMEGEN_DROP_MAX_BYTES: u64 = 32 << 20;

#[derive(Clone)]
pub(crate) struct PaletteChoice {
    pub(crate) key: String,
    pub(crate) label: String,
    /// 밝은·어두운 테마 줄 가운데 어디에 서나.
    pub(crate) light: bool,
    /// 카드 그림의 색이 바뀐 것을 가리는 값 — 내 테마는 같은 키로 색이 바뀐다.
    pub(crate) tint: u64,
}

#[derive(Clone)]
pub(crate) struct CharacterChoice {
    name: String,
    slug: String,
}

#[derive(Clone)]
pub(crate) struct CustomThemeChoice {
    slug: String,
    label: String,
}

#[derive(Clone)]
pub(crate) struct AccountChoice {
    /// 그 슬롯의 이메일. 부제 문자열은 조직명일 수도 있어 거기서 되뽑으면
    /// 도메인 표를 못 그린다.
    pub(crate) email: String,
    provider: AccountProvider,
    id: String,
    name: String,
    sub: String,
    sub_kind: &'static str,
    login: Option<crate::settings::ClaudeLoginStatus>,
    active: bool,
    slot: bool,
    usage: Option<UsageBadge>,
    /// 상세에 그릴 창 전부. Codex의 이름 달린 추가 bucket은 대표 사용률로
    /// 승격하지 않고 여기에서만 보인다.
    usage_windows: Vec<crate::UsageWindowBadge>,
    usage_state: AccountUsageState,
}

/// 다른 기기에만 로그인된 계정 한 줄(관문 목록, `agent_accounts`). 누르면 이 기기에도 로그인한다.
#[derive(Clone)]
pub(crate) struct SharedChoice {
    provider: AccountProvider,
    key: String,
    name: String,
    sub: String,
    email: String,
}

fn shared_choices(seen: Option<&kasa_device::agent_accounts::Seen>) -> (Vec<SharedChoice>, Option<String>) {
    let Some(seen) = seen else { return (Vec::new(), None) };
    let mut out = Vec::new();
    for (provider, key) in [(AccountProvider::Claude, "claude"), (AccountProvider::Codex, "codex")] {
        for a in seen.missing(key) {
            let mut who = a.email.clone();
            if !a.org.is_empty() && !a.org.to_lowercase().contains(&a.email.to_lowercase()) {
                who = format!("{who} · {}", a.org);
            } else if let Some(plan) = plan_label(&a.plan) {
                who = format!("{who} · {plan}");
            }
            out.push(SharedChoice {
                provider,
                key: a.key.clone(),
                name: if a.label.is_empty() { a.email.clone() } else { a.label.clone() },
                sub: format!("{who} · {}에 로그인돼 있어요", a.elsewhere().join("·")),
                email: a.email.clone(),
            });
        }
    }
    (out, seen.error.clone())
}

/// ChatGPT 요금제 원문(`self_serve_business_prolite` 따위)을 사람이 아는 이름으로.
fn plan_label(plan: &str) -> Option<&'static str> {
    let p = plan.to_ascii_lowercase();
    [("enterprise", "Enterprise"), ("business", "Business"), ("team", "Team"), ("edu", "Edu"), ("pro", "Pro"), ("plus", "Plus")]
        .into_iter()
        .find(|(k, _)| p.contains(k))
        .map(|(_, v)| v)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AccountUsageState {
    Ready,
    Loading,
    Failed,
    LoggedOut,
}

/// 본진(홈 기계)의 계정 칸. 이 값이 있으면 계정 화면은 **그 기계 것**을 그린다.
///
/// 학생이 본진에서 태어나는 동안 계정을 이 기계에 등록해 봐야 아무 일도 안 난다 —
/// 한도가 차는 곳과 등록되는 곳이 달라서다. 화면이 어느 기계를 다루는지 항상
/// 보이게 이름을 함께 싣는다.
#[derive(Clone)]
pub(crate) struct HomeAccountsView {
    pub(crate) label: String,
    pub(crate) accounts: Arc<Vec<AccountChoice>>,
    pub(crate) autoswitch: bool,
    pub(crate) autoswitch_pct: f32,
    fine_threshold: bool,
    /// `(슬롯 id, 상태, 실패 이유)` — 상태는 `running`·`need_code`·`ok`·`error`.
    pub(crate) login: Option<(String, String, Option<String>)>,
    /// 아직 한 번도 못 읽었거나 마지막 조회가 실패한 이유.
    pub(crate) error: Option<String>,
}

#[derive(Clone, Default)]
pub(crate) struct SettingsCache {
    general_update: crate::version::UpdatePolicy,
    login_item: crate::app_general::LoginItem,
    preferred_agent: String,
    summon_mix: bool,
    agent_permissions: [String; 2],
    agent_statusline: [bool; 3],
    agent_statusline_customized: bool,
    pub(crate) ready: bool,
    pub(crate) palettes: Arc<Vec<PaletteChoice>>,
    characters: Arc<Vec<CharacterChoice>>,
    themes: Arc<Vec<socket::ThemeRow>>,
    models: Arc<Vec<kasa_characters::character::ModelChoice>>,
    roster: Option<serde_json::Value>,
    open_apps: Arc<Vec<(String, String)>>,
    character_theme: String,
    character_user_name: String,
    language: String,
    system_light: String,
    system_dark: String,
    custom_themes: Arc<Vec<CustomThemeChoice>>,
    custom_active: String,
    palette_hex: Arc<Vec<String>>,
    device_icons: Arc<Vec<crate::device_icons::Row>>,
    theme_rosters: Arc<std::collections::HashMap<String, Vec<CharacterChoice>>>,
    ordered_picks: Arc<Vec<(String, Vec<String>)>>,
    accounts: Arc<Vec<AccountChoice>>,
    shared_accounts: Arc<Vec<SharedChoice>>,
    shared_error: Option<String>,
    themegen_providers: Arc<Vec<crate::themegen::ProviderStatus>>,
    themegen_provider: String,
    themegen_key_masked: String,
    themegen_refs: Arc<std::collections::HashSet<String>>,
    machines: Arc<Vec<MachineRow>>,
    device_names: Arc<Vec<crate::render::pane_identity::DeviceNameRow>>,
    chrome_machine: String,
    chrome_candidates: Vec<String>,
}

impl std::fmt::Debug for SettingsCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsCache")
            .field("ready", &self.ready)
            .field("palettes", &self.palettes.len())
            .field("characters", &self.characters.len())
            .field("themes", &self.themes.len())
            .field("models", &self.models.len())
            .field("open_apps", &self.open_apps.len())
            .field("theme_rosters", &self.theme_rosters.len())
            .field("accounts", &self.accounts.len())
            .finish()
    }
}

impl SettingsCache {
    pub(crate) fn refresh(&mut self) {
        self.refresh_devices();
        self.preferred_agent = crate::agent_preferences::preferred_agent().to_string();
        self.summon_mix = crate::agent_preferences::summon_mix();
        self.agent_permissions = ["claude", "codex"].map(|provider| crate::agent_preferences::permission(provider).to_string());
        self.agent_statusline = ["model", "usage", "cwd"].map(crate::agent_preferences::statusline_enabled);
        self.agent_statusline_customized = crate::agent_preferences::statusline_customized();
        let saved = socket::read_settings();
        self.general_update = crate::version::UpdatePolicy::resolve(&saved);
        self.login_item = crate::app_general::login_status();
        self.refresh_palette_from(&saved);
        let roster = kasa_characters::character::characters_json();
        let characters = roster
            .as_ref()
            .map(|value| {
                kasa_characters::character::member_names(value)
                    .into_iter()
                    .map(|name| CharacterChoice {
                        slug: kasa_characters::character::member_def(value, &name)
                            .and_then(|entry| entry.get("slug").and_then(|v| v.as_str()).map(str::to_string))
                            .unwrap_or_else(|| theme::agent_slug(&name)),
                        name,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let models = roster
            .as_ref()
            .map(kasa_characters::character::model_choices)
            .unwrap_or_default();

        self.ready = true;
        self.characters = Arc::new(characters);
        self.themes = Arc::new(socket::theme_rows());
        self.models = Arc::new(models);
        self.roster = roster;
        self.open_apps = Arc::new(proc::open_with_apps().to_vec());
        self.character_theme = socket::read_character_theme();
        self.character_user_name = kasa_characters::character::user_name().unwrap_or_default();
        self.language = socket::read_ui_language();

        let mut theme_rosters = std::collections::HashMap::new();
        self.ordered_picks = Arc::new(kasa_characters::character::all_picks());
        for row in self.themes.iter() {
            let key = if row.id.is_empty() {
                kasa_characters::character::BASE_THEME_KEY.to_string()
            } else {
                row.id.clone()
            };
            let value = if row.id.is_empty() {
                kasa_characters::character::base_characters_json()
            } else {
                kasa_characters::character::theme_characters_json(&row.id)
            };
            let members = value
                .as_ref()
                .map(|roster| {
                    kasa_characters::character::member_names(roster)
                        .into_iter()
                        .map(|name| CharacterChoice {
                            slug: kasa_characters::character::member_def(roster, &name)
                                .and_then(|entry| entry.get("slug").and_then(|v| v.as_str()).map(str::to_string))
                                .unwrap_or_else(|| theme::agent_slug(&name)),
                            name,
                        })
                        .collect()
                })
                .unwrap_or_default();
            theme_rosters.insert(key, members);
        }
        self.theme_rosters = Arc::new(theme_rosters);

        let settings = socket::read_settings();
        self.themegen_provider = settings
            .get("theme_gen_provider")
            .and_then(|value| value.as_str())
            .unwrap_or("opengateway")
            .to_string();
        self.themegen_key_masked = settings
            .get("gemini_api_key")
            .and_then(|value| value.as_str())
            .filter(|value| !value.trim().is_empty())
            .map(crate::themegen::mask_key)
            .unwrap_or_default();
        self.themegen_providers = Arc::new(crate::themegen::detect_providers());
        let mut refs = std::collections::HashSet::new();
        for (theme_id, roster) in self.theme_rosters.iter() {
            if theme_id == kasa_characters::character::BASE_THEME_KEY {
                continue;
            }
            for character in roster {
                if crate::settings::themegen_ref_info(theme_id, &character.slug).is_some() {
                    refs.insert(format!("{theme_id}\0{}", character.slug));
                }
            }
        }
        self.themegen_refs = Arc::new(refs);
    }

    fn refresh_palette_from(&mut self, saved: &serde_json::Value) {
        let mut palettes = Vec::new();
        let system_key = theme::system_theme_key();
        if let Some((_, label, _)) = theme::THEME_PRESETS
            .iter()
            .find(|(key, _, _)| *key == system_key)
        {
            palettes.push(palette_choice(saved, "system", &format!("시스템 따라가기 · {label}")));
        }
        palettes.extend(
            theme::THEME_PRESETS
                .iter()
                .map(|(key, label, _)| palette_choice(saved, key, label)),
        );
        palettes.extend(theme::custom_themes(&saved).iter().map(|entry| {
            palette_choice(
                saved,
                &format!("custom:{}", theme::custom_slug(entry)),
                &theme::custom_label(entry),
            )
        }));

        self.palettes = Arc::new(palettes);
        self.system_light = theme::system_slot_theme(true);
        self.system_dark = theme::system_slot_theme(false);
        let customs = theme::custom_themes(&saved);
        self.custom_active = theme::active_custom_slug().unwrap_or_default();
        self.custom_themes = Arc::new(
            customs
                .iter()
                .map(|entry| CustomThemeChoice {
                    slug: theme::custom_slug(entry),
                    label: theme::custom_label(entry),
                })
                .collect(),
        );
        self.palette_hex = Arc::new(crate::settings::palette_hex_list(
            &saved,
            (!self.custom_active.is_empty()).then_some(self.custom_active.as_str()),
        ));
        let devices = crate::render::pane_identity::device_color_rows();
        crate::device_icons::reload(&saved);
        self.device_icons = Arc::new(crate::device_icons::rows(&devices));
    }

    pub(crate) fn refresh_palette(&mut self) {
        self.refresh_palette_from(&socket::read_settings());
    }

    pub(crate) fn set_accounts(&mut self, accounts: Vec<AccountChoice>, shared: (Vec<SharedChoice>, Option<String>)) {
        self.accounts = Arc::new(accounts);
        self.shared_accounts = Arc::new(shared.0);
        self.shared_error = shared.1;
    }

    pub(crate) fn refresh_devices(&mut self) {
        if cfg!(test) { return; }
        self.machines = Arc::new(machines_view());
        self.device_names = Arc::new(crate::render::pane_identity::device_name_rows());
        self.chrome_machine = kasa_device::machines::kasachrome_machine();
        self.chrome_candidates = kasa_device::machines::kasachrome_candidates();
    }

    pub(crate) fn language(&self) -> &str {
        &self.language
    }
}

fn palette_choice(saved: &serde_json::Value, key: &str, label: &str) -> PaletteChoice {
    use std::hash::{Hash, Hasher};
    let palette = theme::palette_of(saved, key);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    if let Some(p) = &palette {
        (p.surface_colors().pane, p.surface_colors().sidebar, p.fg, p.text_dim, p.ansi).hash(&mut hasher);
    }
    PaletteChoice { key: key.into(), label: label.into(), light: palette.is_some_and(|p| p.is_light()), tint: hasher.finish() }
}

fn account_usage_key(provider: AccountProvider, id: &str) -> String {
    let provider = match provider {
        AccountProvider::Claude => "claude",
        AccountProvider::Codex => "codex",
    };
    format!("{provider}\0{id}")
}

fn account_usage_state(
    logged_in: Option<bool>,
    has_usage: bool,
    attempted: Option<bool>,
) -> AccountUsageState {
    if logged_in == Some(false) {
        AccountUsageState::LoggedOut
    } else if attempted == Some(false) {
        AccountUsageState::Failed
    } else if has_usage || attempted == Some(true) {
        AccountUsageState::Ready
    } else {
        AccountUsageState::Loading
    }
}

fn codex_window_label(minutes: u32) -> String {
    match minutes {
        m if m > 0 && m % (60 * 24) == 0 => format!("{}d", m / (60 * 24)),
        m if m > 0 && m % 60 == 0 => format!("{}h", m / 60),
        m if m > 0 => format!("{m}m"),
        _ => String::new(),
    }
}

pub(crate) fn codex_usage_windows(limits: &crate::codexlimits::CodexLimits) -> Vec<crate::UsageWindowBadge> {
    let mut windows: Vec<crate::UsageWindowBadge> = limits
        .windows
        .iter()
        .filter_map(|(minutes, pct, resets_at)| {
            let label = codex_window_label(*minutes);
            (!label.is_empty()).then(|| crate::UsageWindowBadge {
                label,
                pct: *pct,
                resets_at: resets_at.and_then(|at| u64::try_from(at).ok()),
            })
        })
        .collect();
    windows.extend(limits.named_windows.iter().filter_map(|window| {
        let duration = codex_window_label(window.minutes);
        (!duration.is_empty()).then(|| crate::UsageWindowBadge {
            label: format!("{duration} {}", window.name),
            pct: window.pct,
            resets_at: window.resets_at.and_then(|at| u64::try_from(at).ok()),
        })
    }));
    windows
}

fn codex_usage_badge(id: &str, limits: &crate::codexlimits::CodexLimits) -> Option<UsageBadge> {
    let pressure = limits
        .windows
        .iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    Some(UsageBadge {
        pct: pressure.1,
        label: codex_window_label(pressure.0),
        stale: limits.stale,
        account_dir: id.to_string(),
        resets_at: pressure.2.and_then(|at| u64::try_from(at).ok()),
        windows: codex_usage_windows(limits),
    })
}

fn account_choices(app: &App) -> Vec<AccountChoice> {
    let active_id = app.set_claude_account.clone();
    let notice = crate::session::account_sync_notice(&active_id);
    let mut rows = Vec::new();

    let ordered = socket::ordered_claude_accounts(app.set_claude_accounts.clone());
    for (index, account) in ordered.iter().filter(|account| !account.id.is_empty()).enumerate() {
        let probe = crate::settings::auth_probe(&account.id);
        let sub = probe
            .as_ref()
            .map(|value| {
                if !value.verified {
                    if value.email.is_empty() { "로그인 확인 중…".to_string() } else { format!("{} · 로그인 확인 중…", value.email) }
                } else if value.logged_in {
                    account_sub(&value.email, &value.org)
                } else {
                    "로그인 필요".to_string()
                }
            })
            .unwrap_or_else(|| "확인 중…".to_string());
        let org_note = crate::settings::account_org_note(&account.id);
        let sub = match &org_note {
            Some(note) => format!("{sub} · {note}"),
            None => sub,
        };
        let dir = crate::settings::claude_runtime_usage_dir(&account.id, &active_id);
        let logged_in = crate::settings::claude_observed_login(&account.id, &dir, probe.as_ref());
        let login = crate::settings::claude_login_status(&account.id, probe.as_ref(), logged_in, notice.as_ref());
        let usage = app.claude_account_usage(&account.id);
        let usage_state = match crate::settings::claude_usage_state(
            logged_in,
            usage.as_ref(),
            crate::settings::claude_usage_succeeded(&account.id, &dir),
        ) {
            "logged_out" => AccountUsageState::LoggedOut,
            "failed" => AccountUsageState::Failed,
            "ready" => AccountUsageState::Ready,
            _ => AccountUsageState::Loading,
        };
        let usage_windows = usage
            .as_ref()
            .map(|badge| badge.windows.clone())
            .unwrap_or_default();
        rows.push(AccountChoice {
            email: probe.as_ref().map(|p| p.email.clone()).unwrap_or_default(),
            provider: AccountProvider::Claude,
            id: account.id.clone(),
            name: crate::settings::account_display(
                &account.id,
                &account.label,
                &format!("계정 {}", index + 1),
            ),
            sub,
            sub_kind: match probe {
                _ if org_note.is_some() => "danger",
                Some(ref value) if value.verified && !value.logged_in => "danger",
                Some(_) => "mute",
                None => "faint",
            },
            login: Some(login),
            active: account.id == active_id,
            slot: true,
            usage,
            usage_windows,
            usage_state,
        });
    }

    let default_codex_logged_in = crate::settings::codex_logged_in("")
        || crate::codexlimits::seeded_for_probe("");
    let default_codex_limits = crate::codexlimits::snapshot_for("");
    let default_codex_usage = default_codex_limits
        .as_ref()
        .and_then(|limits| codex_usage_badge("", limits));
    let default_codex_windows = default_codex_limits
        .as_ref()
        .map(codex_usage_windows)
        .unwrap_or_default();
    rows.push(AccountChoice {
        email: crate::settings::codex_identity("").unwrap_or_default(),
        provider: AccountProvider::Codex,
        id: String::new(),
        name: "기본 로그인".to_string(),
        sub: crate::settings::codex_identity("").unwrap_or_else(|| {
            if default_codex_logged_in {
                "로그인됨".to_string()
            } else {
                "로그인 필요".to_string()
            }
        }),
        sub_kind: if default_codex_logged_in { "mute" } else { "danger" },
        login: None,
        active: app.set_codex_account.is_empty(),
        slot: false,
        usage_state: account_usage_state(
            Some(default_codex_logged_in),
            default_codex_limits.is_some(),
            default_codex_limits.as_ref().map(|limits| !limits.stale)
                .or_else(|| crate::codexlimits::attempted_for("").then_some(false)),
        ),
        usage: default_codex_usage,
        usage_windows: default_codex_windows,
    });
    for (index, account) in app.set_codex_accounts.iter().enumerate() {
        let identity = crate::settings::codex_identity(&account.id);
        let logged_in = crate::settings::codex_logged_in(&account.id)
            || crate::codexlimits::seeded_for_probe(&account.id);
        let limits = crate::codexlimits::snapshot_for(&account.id);
        let usage = limits
            .as_ref()
            .and_then(|limits| codex_usage_badge(&account.id, limits));
        let usage_windows = limits
            .as_ref()
            .map(codex_usage_windows)
            .unwrap_or_default();
        rows.push(AccountChoice {
            email: identity.clone().unwrap_or_default(),
            provider: AccountProvider::Codex,
            id: account.id.clone(),
            name: if account.label.trim().is_empty() {
                identity.clone().unwrap_or_else(|| format!("계정 {}", index + 2))
            } else {
                account.label.clone()
            },
            sub: if account.label.trim().is_empty() {
                String::new()
            } else {
                identity.unwrap_or_else(|| {
                    if logged_in {
                        "로그인됨".to_string()
                    } else {
                        "로그인 필요".to_string()
                    }
                })
            },
            sub_kind: if logged_in { "mute" } else { "danger" },
            login: None,
            active: account.id == app.set_codex_account,
            slot: true,
            usage_state: account_usage_state(
                Some(logged_in),
                limits.is_some(),
                limits.as_ref().map(|limits| !limits.stale)
                    .or_else(|| crate::codexlimits::attempted_for(&account.id).then_some(false)),
            ),
            usage,
            usage_windows,
        });
    }
    rows
}

fn account_sub(email: &str, org: &str) -> String {
    let personal = format!("{email}'s Organization");
    if !org.is_empty() && org != personal {
        format!("{email} · {org}")
    } else {
        email.to_string()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HitCursor {
    Pointer,
    Text,
    /// 보통 화살표 — 「바깥을 눌러 닫기」처럼 누를 수는 있지만 손가락은 아닌 자리.
    Arrow,
}

/// 펼쳐지는 선택 상자. 한 번에 하나만 열린다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DropdownId {
    Choice(&'static str),
    DeviceIcon(String),
    WeatherPhase,
    WeatherCondition(crate::weather::indicator::Phase),
    UiFont,
    /// 시스템 따라가기에서 밝은(true)·어두운(false) 화면에 입힐 팔레트.
    SystemPalette(bool),
    TerminalFont,
    FallbackFont,
    FallbackOrder(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RangeSetting {
    NotificationVolume,
    Autoswitch { fine: bool },
    WheelSpeed,
    CursorWidth,
    WindowTransparency,
    WindowBlur,
    WindowBrightness,
}

impl RangeSetting {
    fn bounds(self) -> (u32, u32) {
        match self {
            Self::Autoswitch { .. } => (
                *socket::ACCOUNT_AUTOSWITCH_RANGE.start(),
                *socket::ACCOUNT_AUTOSWITCH_RANGE.end(),
            ),
            Self::NotificationVolume => (0, 100),
            Self::WheelSpeed => (*socket::WHEEL_SLIDER_RANGE.start(), *socket::WHEEL_SLIDER_RANGE.end()),
            Self::CursorWidth => (*socket::CURSOR_WIDTH_RANGE.start(), *socket::CURSOR_WIDTH_RANGE.end()),
            Self::WindowTransparency => (0, 100),
            Self::WindowBlur => (0, u32::from(window_glass::MAX_BLUR)),
            Self::WindowBrightness => (0, u32::from(window_glass::MAX_BRIGHTNESS)),
        }
    }

    fn action(self, value: u32) -> SettingsAction {
        match self {
            Self::Autoswitch { .. } => SettingsAction::AccountAutoswitchPct(value),
            Self::NotificationVolume => SettingsAction::Notification(crate::notification_settings::Change::Volume(value as u8)),
            Self::WheelSpeed => SettingsAction::WheelPixelGain(value),
            Self::CursorWidth => SettingsAction::CursorThickness(value as u8),
            Self::WindowTransparency => SettingsAction::WindowTransparency(value as u8),
            Self::WindowBlur => SettingsAction::WindowBlur(value as u8),
            Self::WindowBrightness => SettingsAction::WindowBrightness(value as u8),
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Self::CursorWidth => "px",
            _ => "%",
        }
    }

    fn step(self) -> u32 {
        if matches!(self, Self::Autoswitch { fine: false }) { 5 } else { 1 }
    }

    fn adjacent(self, value: u32, increase: bool) -> u32 {
        let (min, max) = self.bounds();
        let step = self.step();
        let offset = value.saturating_sub(min);
        if increase {
            if value < min { min } else { (min + (offset / step + 1) * step).min(max) }
        } else {
            (min + offset.saturating_sub(1) / step * step).min(max)
        }
    }

    fn value_at(self, rect: Rect, x: f32) -> u32 {
        let (start, span) = range_track(rect);
        let fraction = ((x - start) / span.max(1.0)).clamp(0.0, 1.0);
        let (min, max) = self.bounds();
        let step = self.step();
        min + (fraction * ((max - min) / step) as f32).round() as u32 * step
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RangeDrag {
    setting: RangeSetting,
    rect: Rect,
    initial: u32,
    value: u32,
}

fn range_track(rect: Rect) -> (f32, f32) {
    (rect.0 + 8.0, (rect.2 - 16.0).max(0.0))
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Target {
    ClearSearch,
    FinishInput,
    CancelInput,
    Category(SettingsCat),
    PreviewShell,
    ClosePreviewShell,
    OpenAccentPicker,
    AccentPreset(&'static str),
    WeatherPhase(crate::weather::indicator::Phase),
    NavigationScroll(u32),
    Disclosure(&'static str),
    /// 선택 상자 머리 — 누르면 펼치고, 다시 누르면 닫는다.
    Dropdown(DropdownId),
    /// 펼친 선택 상자 바깥 — 누르면 닫기만 한다.
    DropdownDismiss,
    Setting(SettingsAction),
    Range(RangeSetting, u32),
    Focus(SettingsInput),
    Paste(SettingsInput),
    AccountUsage(String),
    Onboarding(crate::native_onboarding::Action),
}

#[derive(Clone)]
pub(crate) struct Hit {
    pub(crate) target: Target,
    pub(crate) rect: Rect,
    pub(crate) layout_rect: Rect,
    pub(crate) cursor: HitCursor,
}

pub(crate) fn same_keyboard_target(a: &Target, b: &Target) -> bool {
    use crate::app_general::Change;
    use SettingsAction::AppGeneral;

    match (a, b) {
        (Target::Setting(AppGeneral(Change::LoginItem(_))), Target::Setting(AppGeneral(Change::LoginItem(_))))
        | (Target::Setting(AppGeneral(Change::ShowWindow(_))), Target::Setting(AppGeneral(Change::ShowWindow(_))))
        | (Target::Setting(AppGeneral(Change::AutomaticDownload(_))), Target::Setting(AppGeneral(Change::AutomaticDownload(_)))) => true,
        (Target::Range(a, _), Target::Range(b, _)) => a == b,
        (Target::Setting(SettingsAction::AgentStatusline(a, _)), Target::Setting(SettingsAction::AgentStatusline(b, _))) => a == b,
        (Target::Setting(SettingsAction::AgentStatuslineCustom(_)), Target::Setting(SettingsAction::AgentStatuslineCustom(_))) => true,
        (Target::Setting(SettingsAction::CharacterPick(at, an, _)), Target::Setting(SettingsAction::CharacterPick(bt, bn, _))) => at == bt && an == bn,
        _ => a == b,
    }
}

pub(crate) fn same_stepper_target(a: &Target, b: &Target) -> bool {
    use crate::weather::model::Change;
    use SettingsAction::*;
    match (a, b) {
        (Target::Setting(StatusBarH(_)), Target::Setting(StatusBarH(_)))
        | (Target::Setting(AutosaveDelay(_)), Target::Setting(AutosaveDelay(_)))
        | (Target::Setting(MinContrast(_)), Target::Setting(MinContrast(_)))
        | (Target::Setting(LidAwayMinutes(_)), Target::Setting(LidAwayMinutes(_)))
        | (Target::Setting(DiskWarnGib(_)), Target::Setting(DiskWarnGib(_)))
        | (Target::Setting(DiskBuildCapGib(_)), Target::Setting(DiskBuildCapGib(_)))
        | (Target::Setting(Weather(Change::Amount(_))), Target::Setting(Weather(Change::Amount(_)))) => true,
        (Target::Setting(TerminalText(a)), Target::Setting(TerminalText(b))) => {
            use crate::terminal_text::Change::{LetterSpacing, LineHeight, Weight};
            matches!((a, b), (LetterSpacing(_), LetterSpacing(_)) | (LineHeight(_), LineHeight(_)) | (Weight(_), Weight(_)))
        }
        (Target::Setting(PaneOption(a)), Target::Setting(PaneOption(b))) => {
            use crate::pane_options::Change::*;
            matches!((a, b), (PaddingX(_), PaddingX(_)) | (PaddingY(_), PaddingY(_))
                | (FocusOpacity(_), FocusOpacity(_)) | (InactiveDim(_), InactiveDim(_))
                | (CloseGrace(_), CloseGrace(_)))
        }
        (Target::Setting(Weather(Change::Status(a, _))), Target::Setting(Weather(Change::Status(b, _)))) => a == b,
        _ => false,
    }
}

pub(crate) fn keyboard_hits(hits: &[Hit]) -> Vec<&Hit> {
    let mut visible = Vec::new();
    for hit in hits {
        // 잘린 단추는 이름을 읽기 어려워 키보드로 실행하지 않는다. 반 픽셀은 배율 반올림만 허용한다.
        let fully_visible = [
            hit.rect.0 - hit.layout_rect.0,
            hit.rect.1 - hit.layout_rect.1,
            (hit.rect.0 + hit.rect.2) - (hit.layout_rect.0 + hit.layout_rect.2),
            (hit.rect.1 + hit.rect.3) - (hit.layout_rect.1 + hit.layout_rect.3),
        ].into_iter().all(|difference| difference.abs() <= 0.5);
        if !matches!(hit.cursor, HitCursor::Pointer | HitCursor::Text)
            || matches!(hit.target, Target::Setting(SettingsAction::PickerSV(_) | SettingsAction::PickerHue(_)))
            || hit.rect.2 <= 0.0 || hit.rect.3 <= 0.0 || !fully_visible { continue; }
        let center = (hit.rect.0 + hit.rect.2 / 2.0, hit.rect.1 + hit.rect.3 / 2.0);
        if !hits.iter().rev().find(|candidate| contains(candidate.rect, center))
            .is_some_and(|top| top.target == hit.target) { continue; }
        if !visible.iter().any(|prior: &&Hit| same_keyboard_target(&prior.target, &hit.target)) {
            visible.push(hit);
        }
    }
    visible
}

#[derive(Clone, Debug)]
pub(crate) struct FieldBackup {
    pub(crate) field: SettingsInput,
    pub(crate) value: String,
    pub(crate) caret: usize,
}

impl std::fmt::Debug for Hit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hit")
            .field("rect", &self.rect)
            .field("cursor", &self.cursor)
            .finish_non_exhaustive()
    }
}

pub(crate) struct PaintOutput {
    pub(crate) hits: Vec<Hit>,
    /// 펼친 선택 상자 목록의 최대 스크롤.
    pub(crate) dropdown_scroll_max: f32,
    pub(crate) content_h: f32,
    pub(crate) view_h: f32,
    pub(crate) caret_rect: Option<Rect>,
    pub(crate) multiline_layouts: Vec<MultilineLayout>,
    pub(crate) motion_preview_visible: bool,
    pub(crate) weather_preview: Option<crate::weather::SettingsPreview>,
    pub(crate) appearance_scroll: Option<f32>,
    pub(crate) preview_shell_size: Option<(u16, u16)>,
}

impl PaintOutput {
    /// AppKit 폼이 본문을 그리는 쪽 — 페인터는 바탕만 깔고 받을 자리도 없다.
    fn blank(view_h: f32) -> Self {
        let _ = take_paint_feedback();
        Self {
            hits: Vec::new(),
            dropdown_scroll_max: 0.0,
            content_h: view_h,
            view_h,
            caret_rect: None,
            multiline_layouts: Vec::new(),
            motion_preview_visible: false,
            weather_preview: None,
            appearance_scroll: None,
            preview_shell_size: None,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct VisualRow {
    pub(crate) start: usize,
    pub(crate) len: usize,
    /// 각 caret 경계의 실제 GPU 측정 x 좌표(필드 안 상대좌표).
    pub(crate) caret_xs: Vec<f32>,
}

#[derive(Clone, Debug)]
pub(crate) struct MultilineLayout {
    pub(crate) field: SettingsInput,
    pub(crate) rect: Rect,
    pub(crate) rows: Vec<VisualRow>,
    pub(crate) first_line: usize,
    pub(crate) visible_lines: usize,
}

#[derive(Default)]
struct PaintFeedback {
    multiline_layouts: Vec<MultilineLayout>,
    motion_preview_visible: bool,
    weather_preview: Option<crate::weather::SettingsPreview>,
    preview_shell_size: Option<(u16, u16)>,
    /// 이번 프레임에 그린 「펼쳐진」 선택 상자의 머리 자리. 팝업은 본문을 다 그린 뒤
    /// 이 자리에 붙여 맨 위에 올린다.
    dropdown: Option<DropdownMenu>,
}

thread_local! {
    static PAINT_FEEDBACK: std::cell::RefCell<PaintFeedback> = Default::default();
}

fn begin_paint_feedback() {
    PAINT_FEEDBACK.with(|feedback| *feedback.borrow_mut() = PaintFeedback::default());
}

fn push_multiline_layout(layout: MultilineLayout) {
    PAINT_FEEDBACK.with(|feedback| feedback.borrow_mut().multiline_layouts.push(layout));
}

type DropdownItem = (String, bool, Target);

struct DropdownMenu {
    anchor: Rect,
    items: Vec<DropdownItem>,
}

fn finish_dropdown_paint(
    g: &mut gpu::GpuRenderer,
    snapshot: &Snapshot,
    hits: &mut Vec<Hit>,
    menu: Option<DropdownMenu>,
) -> (f32, Option<Rect>) {
    menu.map_or((0.0, None), |menu| paint_dropdown_popup(g, snapshot, hits, menu))
}

fn mark_motion_preview_visible() {
    PAINT_FEEDBACK.with(|feedback| feedback.borrow_mut().motion_preview_visible = true);
}

fn take_paint_feedback() -> PaintFeedback {
    PAINT_FEEDBACK.with(|feedback| std::mem::take(&mut *feedback.borrow_mut()))
}

pub(crate) struct Snapshot {
    recording_shortcut: Option<&'static str>,
    /// 맥 AppKit 껍데기가 사이드바·검색·제목을 쥐고 있다 — 페인터는 `area` 의 본문만 그린다.
    pub(crate) appkit_shell: bool,
    /// 이 쪽은 AppKit 폼이 본문을 그린다 — 페인터는 바탕과 비워 둔 자리만 그린다.
    pub(crate) appkit_body: bool,
    /// AppKit 폼이 비워 둔 자리 — (id, 자리, 보이는 칸) 페인터 좌표(`Control::Canvas`).
    pub(crate) appkit_canvases: Vec<(&'static str, Rect, Rect)>,
    pub(crate) titlebar: f32,
    general_update: crate::version::UpdatePolicy,
    login_item: crate::app_general::LoginItem,
    show_window_on_launch: bool,
    app_icon: crate::app_general::Icon,
    #[cfg(target_os = "macos")]
    app_icon_location: crate::app_general::IconLocation,
    notifications: crate::notification_settings::Prefs,
    terminal_permissions: crate::terminal_permissions::Prefs,
    #[cfg(target_os = "macos")]
    pub(crate) lid_away: crate::lid_away::View,
    pub(crate) disk: crate::disk_warning::SettingsView,
    pub(crate) weather: crate::weather::model::WeatherSettings,
    pub(crate) weather_os: crate::weather::model::OsMotion,
    pub(crate) weather_phase: crate::weather::indicator::Phase,
    pub(crate) device_account: device_account::View,
    pub(crate) preferred_agent: String,
    pub(crate) summon_mix: bool,
    pub(crate) disclosures: std::collections::HashSet<&'static str>,
    pub(crate) agent_permissions: [String; 2],
    pub(crate) agent_statusline: [bool; 3],
    pub(crate) agent_statusline_customized: bool,
    pub(crate) area: Rect,
    pub(crate) cat: SettingsCat,
    pub(crate) appearance_jump: Option<SettingsCat>,
    pub(crate) appearance_shell: appearance_shell::View,
    pub(crate) accent_before: Option<[u8; 4]>,
    pub(crate) keyboard_focus: Option<Target>,
    pub(crate) keyboard_anchor: Option<Rect>,
    pub(crate) range_drag: Option<RangeDrag>,
    pub(crate) cursor: (f32, f32),
    pub(crate) scroll: f32,
    pub(crate) navigation_scroll: f32,
    pub(crate) query: String,
    pub(crate) caret_on: bool,
    pub(crate) cursor_preview_on: bool,
    pub(crate) input: Option<SettingsInput>,
    pub(crate) select_all: bool,
    pub(crate) preedit: String,
    pub(crate) first_run: bool,
    pub(crate) language: String,
    pub(crate) cwd_mode: String,
    pub(crate) file_open_mode: String,
    pub(crate) file_open_app: String,
    pub(crate) file_open_cmd: String,
    pub(crate) program_resume: crate::program_resume::Rules,
    character_user_name: String,
    /// 지금 테마가 사람을 부르는 기본 호칭(명단의 `user_title`). 「부를 이름」을 비우면 이것으로 부른다.
    user_title: String,
    pub(crate) file_tree_default: bool,
    pub(crate) autosave_ms: u64,
    pub(crate) shell: String,
    pub(crate) theme: String,
    pub(crate) system_light: String,
    pub(crate) system_dark: String,
    pub(crate) custom_themes: Arc<Vec<CustomThemeChoice>>,
    pub(crate) custom_active: String,
    pub(crate) custom_theme_label_edit: Option<(String, String)>,
    pub(crate) palette_hex: Arc<Vec<String>>,
    pub(crate) device_icons: Arc<Vec<crate::device_icons::Row>>,
    pub(crate) palette_edit: String,
    pub(crate) picker_hsv: (f32, f32, f32),
    pub(crate) eyedropper: bool,
    pub(crate) accent: String,
    pub(crate) shape: String,
    pub(crate) min_contrast: f32,
    /// 크롬 글꼴 설정값("" 은 터미널 글꼴).
    pub(crate) ui_font: String,
    /// 설치돼 있어 고를 수 있는 UI 글꼴 이름들.
    pub(crate) ui_fonts: Vec<String>,
    /// 지금 펼쳐진 선택 상자.
    pub(crate) dropdown: Option<DropdownId>,
    pub(crate) dropdown_scroll: f32,
    pub(crate) font_size: f32,
    terminal_text: crate::terminal_text::Preferences,
    terminal_faces: Arc<Vec<crate::onboarding::FontChoice>>,
    pub(crate) ui_zoom: f32,
    pub(crate) window_glass: window_glass::WindowGlass,
    pub(crate) wheel_gain: f32,
    pub(crate) status_h: f32,
    pub(crate) tabs_on_top: bool,
    pub(crate) sidebar_right: bool,
    pub(crate) pane_options: crate::pane_options::PaneOptions,
    pub(crate) cursor_shape: cursor::CursorShape,
    pub(crate) cursor_thickness: f32,
    pub(crate) terminal_prefs: terminal_preferences::Prefs,
    pub(crate) cursor_color: [u8; 4],
    pub(crate) mouse_cursor: String,
    pub(crate) statusbar_order: Vec<String>,
    pub(crate) statusbar_hidden: std::collections::HashSet<String>,
    pub(crate) statusbar_colors: std::collections::HashMap<String, String>,
    pub(crate) statusbar_usage_fields: std::collections::HashMap<String, Vec<String>>,
    pub(crate) statusbar_separators: bool,
    pub(crate) claude_persona: bool,
    pub(crate) account_autoswitch: bool,
    pub(crate) account_autoswitch_pct: f32,
    pub(crate) accounts: Arc<Vec<AccountChoice>>,
    /// 다른 기기에만 있는 계정과 목록을 못 받은 이유.
    pub(crate) shared_accounts: Arc<Vec<SharedChoice>>,
    pub(crate) shared_error: Option<String>,
    pub(crate) account_usage_expanded: std::collections::HashSet<String>,
    pub(crate) account_label_edit: Option<(AccountProvider, String, String)>,
    pub(crate) machine_edit: Option<devices::Editor>,
    pub(crate) phone_add: Option<devices::PhoneAdd>,
    pub(crate) machines: Arc<Vec<MachineRow>>,
    pub(crate) device_names: Arc<Vec<crate::render::pane_identity::DeviceNameRow>>,
    pub(crate) chrome_machine: String,
    pub(crate) chrome_candidates: Vec<String>,
    pub(crate) device_name_edit: Option<(String, String)>,
    pub(crate) login_job: Option<crate::settings::LoginJob>,
    /// 로그인이 코드를 기다릴 때 그 칸에 든 값.
    pub(crate) login_code: String,
    /// 본진이 살아 있으면 그 기계의 계정 칸. 「본진」 칸을 골랐을 때 쓴다.
    pub(crate) home_accounts: Option<HomeAccountsView>,
    /// 계정 칸이 지금 다루는 기계 — `true` = 본진.
    pub(crate) account_scope_home: bool,
    pub(crate) palettes: Arc<Vec<PaletteChoice>>,
    pub(crate) themes: Arc<Vec<socket::ThemeRow>>,
    pub(crate) theme_rosters: Arc<std::collections::HashMap<String, Vec<CharacterChoice>>>,
    pub(crate) ordered_picks: Arc<Vec<(String, Vec<String>)>>,
    pub(crate) inspected_theme: Option<String>,
    pub(crate) theme_label_edit: Option<(String, String)>,
    pub(crate) character_theme: String,
    pub(crate) open_apps: Arc<Vec<(String, String)>>,
    pub(crate) student_selected: Option<String>,
    pub(crate) student_theme: String,
    pub(crate) student_slug: String,
    pub(crate) student_name: String,
    pub(crate) student_persona: String,
    pub(crate) student_caret: usize,
    pub(crate) student_model: String,
    pub(crate) student_backend: String,
    pub(crate) student_raw_open: bool,
    pub(crate) student_raw_yaml: bool,
    pub(crate) student_raw_text: String,
    pub(crate) student_raw_caret: usize,
    pub(crate) student_raw_error: Option<String>,
    pub(crate) models: Arc<Vec<kasa_characters::character::ModelChoice>>,
    pub(crate) settings_caret: usize,
    pub(crate) feedback_body: String,
    pub(crate) feedback_caret: usize,
    pub(crate) feedback_diag: bool,
    pub(crate) feedback_diag_line: String,
    pub(crate) feedback_sending: bool,
    pub(crate) feedback_delivery: Option<(String, bool)>,
    pub(crate) themegen_providers: Arc<Vec<crate::themegen::ProviderStatus>>,
    pub(crate) themegen_provider: String,
    pub(crate) themegen_key_masked: String,
    pub(crate) themegen_key_edit: String,
    pub(crate) themegen_has_ref: bool,
    pub(crate) themegen_phase: Option<crate::themegen::GenPhase>,
    pub(crate) sprite_slot: Option<(String, usize)>,
    pub(crate) media: Arc<crate::settings_media::SettingsMediaCache>,
    pub(crate) media_elapsed: std::time::Duration,
    pub(crate) onboarding: crate::native_onboarding::Snapshot,
}

impl App {
    pub(crate) fn refresh_native_settings_media_cache(&mut self) {
        let mut plan = crate::settings_media::MediaPlan::new();
        {
            let cache = self.settings_scene.cache();
            match self.settings_scene.category() {
                SettingsCat::Theme => {
                    plan.include_theme_cards(&cache.themes);
                    if let Some(theme_id) = self.settings_scene.inspected_theme() {
                        let key = if theme_id.is_empty() {
                            kasa_characters::character::BASE_THEME_KEY
                        } else {
                            theme_id
                        };
                        if let Some(roster) = cache.theme_rosters.get(key) {
                            plan.include_student_faces(
                                theme_id,
                                roster.iter().map(|character| character.slug.as_str()),
                            );
                        }
                    }
                }
                SettingsCat::Students if self.students_selected.is_none() => {
                    for row in cache.themes.iter() {
                        let key = if row.id.is_empty() { kasa_characters::character::BASE_THEME_KEY } else { &row.id };
                        if let Some(roster) = cache.theme_rosters.get(key) {
                            plan.include_student_faces(&row.id, roster.iter().map(|c| c.slug.as_str()));
                        }
                    }
                }
                _ => {}
            }
        }
        if self.settings_scene.category() == SettingsCat::Students
            && self.students_selected.is_some()
            && !self.students_slug.is_empty()
        {
            plan.include_student_detail(&self.students_theme, &self.students_slug);
        }
        self.settings_scene.refresh_media_cache(&plan);
    }

    pub(crate) fn reload_native_settings_media_cache(&mut self) {
        self.settings_scene.invalidate_media_cache();
        self.refresh_native_settings_media_cache();
    }

    pub(crate) fn settings_media_animating(&self) -> bool {
        if !motion_preview_pump_needed(
            self.settings_scene_live(),
            self.students_selected.is_some() && !self.students_slug.is_empty(),
            self.settings_scene.motion_preview_visible(),
        ) {
            return false;
        }
        let elapsed = self.settings_scene.media_elapsed();
        ["idle", "walk", "wave", "cheer", "gif"].iter().any(|motion| {
            self.settings_scene
                .media()
                .next_motion_frame_in(
                    &self.students_theme,
                    &self.students_slug,
                    motion,
                    elapsed,
                )
                .is_some()
        })
    }

    /// 계정 신원/한도는 렌더 스냅샷에서 조회하지 않는다. 이 함수는 event-loop의
    /// 느린 틱에서만 캐시를 갱신하므로 auth probe가 자식 프로세스를 띄우더라도
    /// 프레임마다 반복되지 않는다.
    pub(crate) fn refresh_native_settings_dynamic_cache(&mut self) {
        if !self.settings_scene_live() {
            return;
        }
        let accounts = account_choices(self);
        self.device_account.refresh();
        let shared = shared_choices(kasa_device::agent_accounts::cached().as_ref());
        self.settings_scene.set_account_cache(accounts, shared);
        self.settings_scene.refresh_device_cache();
    }

    pub(crate) fn settings_shell_polling(&self) -> bool {
        self.settings_scene_live() && self.settings_scene.appearance_shell.running()
    }

    pub(crate) fn native_settings_tick(&mut self) {
        self.device_account_poll();
        self.poll_feedback_delivery();
        if self.settings_shell_polling() && self.settings_scene.appearance_shell.tick() {
            self.chrome_dirty = true;
            if let Some(window) = self.settings_paint_window() { window.request_redraw(); }
        }
        if self.settings_window_open() {
            self.pump_autosettings_scroll();
            self.pump_autosettings_tour();
        }
        // 창을 닫고 다시 여는 걸음도 있어 창이 없을 때도 돈다.
        #[cfg(target_os = "macos")]
        self.pump_autosettings_appkit();
        if self.settings_scene_live() && self.settings_scene.dynamic_refresh_due() {
            self.refresh_native_settings_dynamic_cache();
            self.chrome_dirty = true;
            if let Some(window) = self.settings_paint_window() {
                window.request_redraw();
            }
        }
    }

    pub(crate) fn native_settings_snapshot(&self, area: Rect, cursor: (f32, f32), caret_on: bool, titlebar: f32) -> Option<Snapshot> {
        if !self.settings_scene_live() {
            return None;
        }
        let scene = &self.settings_scene;
        let cache = scene.cache();
        let cursor_color = self
            .ws
            .lock()
            .ok()
            .and_then(|ws| {
                let outer = ws.active_pane.as_deref()?;
                let tab_pid = ws.active_tab_pid(outer);
                let name = ws.pane_character.get(&tab_pid)?;
                theme::character_accent_n(
                    name,
                    theme::character_ordinal(&ws.pane_character, &tab_pid),
                )
            })
            .unwrap_or_else(theme::cursor);
        let mut snapshot = Snapshot {
            appkit_shell: false,
            appkit_body: false,
            appkit_canvases: Vec::new(),
            titlebar,
            general_update: cache.general_update,
            login_item: cache.login_item,
            show_window_on_launch: self.general.show_window,
            app_icon: self.general.icon,
            #[cfg(target_os = "macos")]
            app_icon_location: self.general.icon_location,
            notifications: crate::notification_settings::prefs(),
            terminal_permissions: crate::terminal_permissions::prefs(),
            #[cfg(target_os = "macos")]
            lid_away: crate::lid_away::view(),
            disk: crate::disk_warning::settings_view(),
            weather: self.weather.settings.clone(),
            weather_os: self.weather.os(),
            weather_phase: scene.weather_phase,
            device_account: self.device_account.view(),
            preferred_agent: cache.preferred_agent.clone(),
            summon_mix: cache.summon_mix,
            disclosures: scene.disclosures().clone(),
            agent_permissions: cache.agent_permissions.clone(),
            agent_statusline: cache.agent_statusline,
            agent_statusline_customized: cache.agent_statusline_customized,
            area,
            cat: scene.category(),
            appearance_jump: self.settings_scene.appearance_jump,
            appearance_shell: self.settings_scene.appearance_shell.view(),
            accent_before: scene.field_backup()
                .filter(|backup| backup.field == SettingsInput::AccentHex)
                .map(|backup| theme::accent_color(&backup.value)),
            keyboard_focus: scene.keyboard_focus().cloned(),
            keyboard_anchor: scene.keyboard_anchor(),
            range_drag: scene.range_drag,
            cursor,
            scroll: scene.scroll(),
            navigation_scroll: scene.navigation_scroll(),
            query: scene.query.clone(),
            caret_on,
            cursor_preview_on: self.terminal_cursor_blink_on(Instant::now()),
            input: self.settings_input,
            select_all: scene.field_select_all(),
            preedit: if self.settings_input.is_some_and(device_account::secret) {
                device_account::mask(&self.preedit)
            } else { self.preedit.clone() },
            first_run: scene.first_run(),
            language: cache.language.clone(),
            cwd_mode: self.set_cwd_mode.clone(),
            file_open_mode: self.set_file_open_mode.clone(),
            file_open_app: self.set_file_open_app.clone(),
            file_open_cmd: self.set_file_open_cmd.clone(),
            program_resume: crate::program_resume::rules(),
            character_user_name: if self.settings_input == Some(SettingsInput::CharacterUserName) {
                self.character_user_name_draft.clone()
            } else {
                cache.character_user_name.clone()
            },
            user_title: cache.roster.as_ref()
                .and_then(|roster| roster.get("user_title").and_then(serde_json::Value::as_str))
                .unwrap_or("선생님")
                .to_string(),
            file_tree_default: self.set_file_tree_default,
            autosave_ms: self.set_autosave.map_or(0, |d| d.as_millis() as u64),
            shell: self.set_shell.clone(),
            theme: theme::theme_name(),
            system_light: cache.system_light.clone(),
            system_dark: cache.system_dark.clone(),
            custom_themes: cache.custom_themes.clone(),
            custom_active: cache.custom_active.clone(),
            custom_theme_label_edit: self.custom_theme_label_edit.clone(),
            palette_hex: cache.palette_hex.clone(),
            device_icons: cache.device_icons.clone(),
            palette_edit: self.set_palette_edit.clone(),
            picker_hsv: self.set_picker_hsv,
            eyedropper: crate::eyedropper::supported(),
            accent: theme::accent_name().to_string(),
            shape: theme::shape_name().to_string(),
            min_contrast: theme::min_contrast(),
            ui_font: theme::ui_font(),
            ui_fonts: crate::onboarding::ui_font_families(),
            font_size: self.font_size,
            terminal_text: self.gpu.as_ref().map(|g| g.terminal_text.clone()).unwrap_or_default(),
            terminal_faces: self.gpu.as_ref().map(|g| g.terminal_faces.clone()).unwrap_or_default(),
            ui_zoom: self.ui_zoom,
            window_glass: self.window_glass,
            wheel_gain: self.set_wheel_pixel_gain,
            status_h: self.set_status_h,
            tabs_on_top: self.tabs_on_top,
            sidebar_right: self.sidebar_right,
            pane_options: self.pane_options,
            recording_shortcut: self.settings_scene.recording_shortcut,
            cursor_shape: self.cursor_shape,
            terminal_prefs: self.terminal_prefs,
            cursor_thickness: scene.range_drag.filter(|drag| drag.setting == RangeSetting::CursorWidth)
                .map_or(self.cursor_thickness, |drag| drag.value as f32),
            cursor_color,
            mouse_cursor: self.mouse_cursor.clone(),
            statusbar_order: self.set_statusbar.order.clone(),
            statusbar_hidden: self.set_statusbar.hidden.clone(),
            statusbar_colors: self.set_statusbar.colors.clone(),
            statusbar_usage_fields: self.set_statusbar.usage_fields.clone(),
            statusbar_separators: self.set_statusbar.separators,
            claude_persona: self.set_claude_persona,
            account_autoswitch: self.set_account_autoswitch,
            account_autoswitch_pct: self.set_account_autoswitch_pct,
            accounts: cache.accounts.clone(),
            shared_accounts: cache.shared_accounts.clone(),
            shared_error: cache.shared_error.clone(),
            account_usage_expanded: scene.account_usage_expanded().clone(),
            dropdown: scene.dropdown(),
            dropdown_scroll: scene.dropdown_scroll(),
            account_label_edit: self.account_label_edit.clone(),
            machine_edit: self.machine_edit.clone(),
            phone_add: self.phone_add.then(|| devices::PhoneAdd::of(&self.statusbar)),
            machines: cache.machines.clone(),
            device_names: cache.device_names.clone(),
            chrome_machine: cache.chrome_machine.clone(),
            chrome_candidates: cache.chrome_candidates.clone(),
            device_name_edit: self.device_name_edit.clone(),
            login_job: crate::settings::hidden_login_job(),
            login_code: self.login_code_edit.clone(),
            home_accounts: home_accounts_view(),
            account_scope_home: self.set_account_scope_home,
            palettes: cache.palettes.clone(),
            themes: cache.themes.clone(),
            theme_rosters: cache.theme_rosters.clone(),
            ordered_picks: cache.ordered_picks.clone(),
            inspected_theme: scene.inspected_theme().map(str::to_string),
            theme_label_edit: self.theme_label_edit.clone(),
            character_theme: cache.character_theme.clone(),
            open_apps: cache.open_apps.clone(),
            student_selected: self.students_selected.clone(),
            student_theme: self.students_theme.clone(),
            student_slug: self.students_slug.clone(),
            student_name: self.students_name.clone(),
            student_persona: self.students_persona.clone(),
            student_caret: self.students_caret,
            student_model: self.students_model.clone(),
            student_backend: self.students_backend.clone(),
            student_raw_open: self.students_raw.open,
            student_raw_yaml: self.students_raw.yaml,
            student_raw_text: self.students_raw.text.clone(),
            student_raw_caret: self.students_raw.caret,
            student_raw_error: self.students_raw.err.clone(),
            models: cache.models.clone(),
            settings_caret: self.settings_caret,
            feedback_body: self.feedback_body.clone(),
            feedback_caret: self.feedback_caret,
            feedback_diag: self.feedback_diag,
            feedback_diag_line: crate::settings::diag_line(),
            feedback_sending: self.feedback_delivery.busy(),
            feedback_delivery: self.feedback_delivery.message.clone(),
            themegen_providers: cache.themegen_providers.clone(),
            themegen_provider: cache.themegen_provider.clone(),
            themegen_key_masked: cache.themegen_key_masked.clone(),
            themegen_key_edit: self.themegen.key_edit.clone(),
            themegen_has_ref: cache
                .themegen_refs
                .contains(&format!("{}\0{}", self.students_theme, self.students_slug)),
            themegen_phase: (!self.students_slug.is_empty())
                .then(|| self.themegen_view(&self.students_slug))
                .flatten()
                .map(|view| view.phase),
            sprite_slot: scene
                .sprite_slot()
                .map(|(motion, frame)| (motion.to_string(), frame)),
            media: scene.media(),
            media_elapsed: scene.media_elapsed(),
            onboarding: crate::native_onboarding::snapshot(self, area, cursor),
        };
        if crate::verification_run() && std::env::var_os("KASATERM_TEST_SETTINGS_DEVICES").is_some() {
            devices::fixture(&mut snapshot);
        }
        Some(snapshot)
    }

    pub(crate) fn finish_native_settings_paint(&mut self, output: PaintOutput) -> bool {
        if let Some(size) = output.preview_shell_size {
            self.settings_scene.appearance_shell.set_size(size);
        }
        self.settings_scene.finish_paint(
            output.hits,
            output.dropdown_scroll_max,
            output.content_h,
            output.view_h,
            output.caret_rect,
            output.multiline_layouts,
            output.motion_preview_visible,
        );
        if output.appearance_scroll.is_some_and(|scroll| self.settings_scene.finish_appearance_jump(scroll)) {
            if let Some(window) = self.settings_paint_window() {
                window.request_redraw();
            }
            return true;
        }
        if let (Some(window), Some((x, y, w, h))) =
            (self.settings_paint_window(), self.settings_scene.caret_rect())
        {
            let (x, y, w, h) = ime_window_rect((x, y, w, h), self.ui_zoom);
            window.set_ime_cursor_area(
                winit::dpi::LogicalPosition::new(x as f64, y as f64),
                winit::dpi::LogicalSize::new(w.max(1.0) as f64, h.max(1.0) as f64),
            );
        }
        false
    }

    pub(crate) fn native_settings_contains(&self, x: f32, y: f32) -> bool {
        // 안내 패널은 제 자리만 받는다 — 그 밖은 실제 칸이다.
        if let Some(r) = self.onboarding_panel_rect() {
            return x >= r.0 && x <= r.0 + r.2 && y >= r.1 && y <= r.1 + r.3;
        }
        false
    }

    pub(crate) fn native_settings_cursor(&self, x: f32, y: f32) -> winit::window::CursorIcon {
        match self.settings_scene.hit_at(x, y).map(|hit| hit.cursor) {
            Some(HitCursor::Pointer) => winit::window::CursorIcon::Pointer,
            Some(HitCursor::Text) => winit::window::CursorIcon::Text,
            _ => winit::window::CursorIcon::Default,
        }
    }

    pub(crate) fn native_settings_click(&mut self, x: f32, y: f32) -> bool {
        if !self.settings_scene_live() {
            return false;
        }
        let hit = self.settings_scene.hit_at(x, y).cloned();
        let target = hit.as_ref().map(|hit| hit.target.clone());
        self.native_settings_target(target, hit, (x, y))
    }

    /// 맥 AppKit 설정의 단추 — wgpu 클릭과 같은 처리를 자리 없이 한다.
    #[cfg(target_os = "macos")]
    pub(crate) fn native_settings_press(&mut self, target: Target) {
        if self.settings_scene_live() {
            self.native_settings_target(Some(target), None, (0.0, 0.0));
        }
    }

    /// 누른 대상 하나를 처리한다. `hit` 이 없으면(AppKit 단추) 자리가 필요한 끌기 대상은 그냥 넘어간다.
    fn native_settings_target(&mut self, target: Option<Target>, hit: Option<Hit>, (x, y): (f32, f32)) -> bool {
        self.settings_scene.set_keyboard_focus(None);
        // 어디를 눌러도 펼친 선택 상자는 닫힌다 — 머리를 다시 누른 것만 토글이다.
        if !matches!(target, Some(Target::Dropdown(_))) {
            self.settings_scene.close_dropdown();
        }
        if target != Some(Target::PreviewShell) { self.settings_scene.appearance_shell.blur(); }
        match target {
            Some(Target::PreviewShell) => {
                if self.settings_input != Some(SettingsInput::AccentHex) {
                    self.native_settings_blur();
                }
                self.settings_scene.appearance_shell.open(&self.set_shell);
            }
            Some(Target::ClosePreviewShell) => self.settings_scene.appearance_shell.close(),
            Some(Target::OpenAccentPicker) => self.native_settings_open_accent(None),
            Some(Target::AccentPreset(name)) => self.native_settings_open_accent(Some(name)),
            Some(Target::ClearSearch) => {
                if self.settings_input == Some(SettingsInput::Search) { self.native_settings_cancel_field(); }
                self.settings_scene.query.clear();
                self.native_settings_focus(SettingsInput::Search);
            }
            Some(Target::FinishInput) => self.native_settings_finish_input(),
            Some(Target::CancelInput) => self.native_settings_cancel_field(),
            Some(Target::Disclosure(id)) => {
                if !matches!(id, "color-values-accent" | "color-values-palette" | "color-values-statusbar" | "color-values-selection") {
                    self.native_settings_blur();
                }
                self.settings_scene.toggle_disclosure(id);
                if id == "color-values-accent" && self.settings_input == Some(SettingsInput::AccentHex)
                    && !self.settings_scene.disclosures().contains(id)
                    && theme::parse_hex(&self.set_palette_edit).is_none()
                {
                    let [r, g, b, _] = theme::accent();
                    self.set_palette_edit = theme::hex_str([r, g, b]);
                    self.settings_caret = self.set_palette_edit.len();
                }
            }
            Some(Target::Dropdown(id)) => {
                self.native_settings_blur();
                self.settings_scene.toggle_dropdown(id);
            }
            Some(Target::WeatherPhase(phase)) => self.settings_scene.weather_phase = phase,
            Some(Target::DropdownDismiss) => {}
            Some(Target::NavigationScroll(_)) => {}
            Some(Target::Category(cat)) => self.native_settings_open_category(cat),
            Some(Target::Range(setting, initial)) => {
                self.native_settings_blur();
                if let Some(hit) = hit {
                    let rect = hit.layout_rect;
                    self.settings_scene.range_drag = Some(RangeDrag {
                        setting, rect, initial, value: setting.value_at(rect, x),
                    });
                    self.settings_scene.set_keyboard_focus(Some(Target::Range(setting, initial)));
                }
            }
            Some(Target::Setting(action)) => {
                if let SettingsAction::PickerSV(field) | SettingsAction::PickerHue(field) = action {
                    if self.settings_input != Some(field) { self.native_settings_focus(field); }
                    self.native_settings_arm_backup(field);
                    if let Some(rect) = hit.map(|hit| hit.layout_rect) {
                        self.settings_scene.mark_field_dirty();
                        self.picker_preview(&action, rect, (x, y));
                        self.settings_scene.begin_picker_drag(action, rect);
                    }
                    self.chrome_dirty = true;
                    return true;
                }
                if let SettingsAction::ColorEyedropper(field) = action {
                    if self.settings_input != Some(field) { self.native_settings_focus(field); }
                    self.native_settings_arm_backup(field);
                    self.settings_apply(action);
                    return true;
                }
                self.native_settings_blur();
                self.native_settings_apply(action);
                if let Some(field) = self.settings_input {
                    self.native_settings_arm_backup(field);
                    self.settings_scene.prepare_field_focus(field);
                }
            }
            Some(Target::Paste(field)) => {
                self.native_settings_focus(field);
                self.native_settings_paste_clipboard();
            }
            Some(Target::Focus(field)) => {
                self.native_settings_focus(field);
                self.native_settings_place_caret(field, (x, y));
            }
            Some(Target::AccountUsage(key)) => {
                self.native_settings_blur();
                self.settings_scene.toggle_account_usage(key);
                self.chrome_dirty = true;
            }
            Some(Target::Onboarding(action)) => {
                self.native_settings_blur();
                self.native_onboarding_action(action);
            }
            None => self.native_settings_blur(),
        }
        self.chrome_dirty = true;
        if let Some(window) = self.settings_paint_window() {
            window.request_redraw();
        }
        true
    }

    pub(crate) fn native_settings_open_category(&mut self, cat: SettingsCat) {
        self.native_settings_blur();
        self.device_account.hide();
        self.settings_scene.set_category(cat);
        self.refresh_native_settings_media_cache();
        self.chrome_dirty = true;
    }

    /// 시스템 IME 로 받은 글 칸 값을 그 입력의 버퍼에 통째로 쓴다(맥 AppKit 폼). 저장은 글자 넣기와 같은 길이다.
    /// `commit` 이면 wgpu 칸을 놓을 때와 같은 마무리(이름·성격 flush, 로그인 코드 제출)까지 한다.
    /// `value` 가 없으면 사람이 안 고친 칸이라 버퍼에 다시 쓰지 않는다(비밀번호 가림 글).
    #[cfg(target_os = "macos")]
    pub(crate) fn native_settings_set_field(&mut self, field: SettingsInput, value: Option<&str>, commit: bool) {
        if let Some(value) = value {
            let same = field_buffer(self, field).is_some_and(|(buffer, caret)| {
                let same = buffer.as_str() == value;
                if !same {
                    buffer.clear();
                    *caret = 0;
                }
                same
            });
            if !same {
                self.native_settings_insert_into(field, value);
            }
        }
        if commit {
            self.settings_input = Some(field);
            self.settings_scene.mark_field_dirty();
            self.native_settings_blur();
        }
    }

    fn native_settings_open_accent(&mut self, preset: Option<&str>) {
        if self.settings_input != Some(SettingsInput::AccentHex) {
            self.native_settings_focus(SettingsInput::AccentHex);
            if self.settings_scene.disclosures().contains("color-values-accent") {
                self.settings_scene.toggle_disclosure("color-values-accent");
            }
            self.settings_scene.reset_scroll();
        }
        if let Some(name) = preset {
            let [r, g, b, _] = theme::accent_color(name);
            self.set_palette_edit = theme::hex_str([r, g, b]);
            self.settings_caret = self.set_palette_edit.len();
            self.settings_scene.mark_field_dirty();
            self.update_color_edit(SettingsInput::AccentHex);
        }
    }

    pub(crate) fn native_settings_drag_move(&mut self, x: f32, y: f32) -> bool {
        if let Some(drag) = self.settings_scene.range_drag.as_mut() {
            drag.value = drag.setting.value_at(drag.rect, x);
            self.chrome_dirty = true;
            if let Some(window) = self.settings_paint_window() { window.request_redraw(); }
            return true;
        }
        let Some((action, rect)) = self.settings_scene.picker_drag() else { return false };
        self.settings_scene.mark_field_dirty();
        self.picker_preview(&action, rect, (x, y));
        self.chrome_dirty = true;
        if let Some(window) = self.settings_paint_window() {
            window.request_redraw();
        }
        true
    }

    pub(crate) fn native_settings_finish_range(&mut self) -> bool {
        let Some(drag) = self.settings_scene.range_drag.take() else { return false };
        if drag.value != drag.initial {
            self.native_settings_apply(drag.setting.action(drag.value));
            self.settings_scene.set_keyboard_focus(Some(Target::Range(drag.setting, drag.value)));
        }
        self.chrome_dirty = true;
        true
    }

    pub(crate) fn native_settings_end_drag(&mut self) -> bool {
        let was_range = self.settings_scene.range_drag.take().is_some();
        let ended = self.settings_scene.end_picker_drag();
        if ended {
            match self.settings_input {
                Some(field) if field.is_color() && field != SettingsInput::AccentHex => self.apply_color_edit(field),
                _ => {}
            }
        }
        ended || was_range
    }

    pub(crate) fn native_settings_apply(&mut self, action: SettingsAction) {
        let refresh = action_refreshes_cache(&action);
        let accounts = matches!(
            action,
            SettingsAction::SwitchAccount(_, _)
                | SettingsAction::AddClaudeAccount
                | SettingsAction::AddCodexAccount
                | SettingsAction::RemoveClaudeAccount(_)
                | SettingsAction::RemoveCodexAccount(_)
                | SettingsAction::ReauthAccount(_, _, _)
        );
        let media = action_refreshes_media(&action);
        self.settings_apply(action);
        if refresh {
            self.settings_scene.refresh_cache();
        }
        if accounts {
            self.refresh_native_settings_dynamic_cache();
        }
        if media {
            self.reload_native_settings_media_cache();
        }
        self.settings_scene.invalidate_hits();
    }

    pub(crate) fn native_settings_focus(&mut self, field: SettingsInput) {
        if self.settings_input != Some(field) {
            crate::lineedit::forget(&settings_field_id(field));
            self.native_settings_blur();
            match field {
                SettingsInput::CursorBlinkMs => {
                    self.set_palette_edit = self.terminal_prefs.blink_interval.to_string();
                    self.settings_caret = self.set_palette_edit.len();
                }
                SettingsInput::PaletteHex(slot) => self.settings_apply(SettingsAction::FocusPaletteHex(slot)),
                SettingsInput::AccentHex | SettingsInput::StatusbarHex(_) | SettingsInput::SelectionHex(_) => self.focus_custom_color(field),
                SettingsInput::CharacterUserName => {
                    self.character_user_name_draft = kasa_characters::character::user_name().unwrap_or_default();
                }
                SettingsInput::CustomThemeLabel if self.custom_theme_label_edit.is_none() => {
                    if let Some(slug) = theme::active_custom_slug() {
                        self.settings_apply(SettingsAction::FocusCustomThemeLabel(slug));
                    }
                }
                _ => {}
            }
        }
        self.native_settings_arm_backup(field);
        self.settings_scene.clear_field_selection();
        self.settings_input = Some(field);
        self.settings_scene.prepare_field_focus(field);
        match field {
            SettingsInput::Search => self.settings_caret = self.settings_scene.query.chars().count(),
            SettingsInput::DeviceAccountName
            | SettingsInput::DeviceAccountPassword
            | SettingsInput::DeviceAccountNickname
            | SettingsInput::DeviceAccountNewLogin
            | SettingsInput::DeviceAccountNewPassword
            | SettingsInput::DeviceAccountNewPassword2 => {
                self.settings_caret = self.device_account.field(field).map_or(0, |buffer| buffer.chars().count())
            }
            SettingsInput::CwdPath => self.settings_caret = self.set_cwd_mode.chars().count(),
            SettingsInput::FileOpenCmd => {
                self.settings_caret = self.set_file_open_cmd.chars().count()
            }
            SettingsInput::Shell => {
                let detected_preset = self.settings_scene.first_run()
                    && self
                        .settings_scene
                        .onboarding()
                        .shell_path_is_preset(&self.set_shell);
                self.set_shell = direct_shell_seed(&self.set_shell, detected_preset);
                self.settings_caret = self.set_shell.chars().count();
            }
            SettingsInput::StudentName => self.settings_caret = self.students_name.chars().count(),
            SettingsInput::CharacterUserName => self.settings_caret = self.character_user_name_draft.chars().count(),
            SettingsInput::StudentPersona => {
                self.students_caret = self.students_persona.chars().count()
            }
            SettingsInput::FeedbackBody => self.feedback_caret = self.feedback_body.chars().count(),
            SettingsInput::StudentRaw => self.students_raw.caret = self.students_raw.text.chars().count(),
            SettingsInput::ThemeGenKey => {
                self.themegen.key_edit.clear();
                self.settings_caret = 0;
            }
            SettingsInput::CustomThemeLabel
            | SettingsInput::AccountLabel
            | SettingsInput::MachineLabel
            | SettingsInput::MachineAddress
            | SettingsInput::DeviceName
            | SettingsInput::LoginCode => {
                self.settings_caret = self
                    .native_settings_field_value(field)
                    .0
                    .chars()
                    .count();
            }
            SettingsInput::ThemeLabel
            | SettingsInput::PaletteHex(_) | SettingsInput::AccentHex | SettingsInput::StatusbarHex(_) | SettingsInput::SelectionHex(_) | SettingsInput::CursorBlinkMs => {}
        }
        self.ime_focus = Some(crate::ImeFocus::Settings(field));
        self.preedit.clear();
        self.in_preedit = false;
    }

    fn native_settings_place_caret(
        &mut self,
        field: SettingsInput,
        point: (f32, f32),
    ) {
        let measured = self.settings_scene.multiline_layout(field).map(|layout| {
            if is_multiline(field) { multiline_caret_from_point(layout, point) }
            else { single_line_caret_from_point(layout, point.0) }
        });
        if let Some((buffer, caret)) = field_buffer(self, field) {
            if let Some(next) = measured {
                *caret = next.min(buffer.chars().count());
            }
        }
        self.settings_scene.clear_field_selection();
    }

    fn native_settings_arm_backup(&mut self, field: SettingsInput) {
        if device_account::secret(field) { return; }
        if self.settings_scene.field_backup_matches(field) {
            return;
        }
        let (mut value, caret) = self.native_settings_field_value(field);
        match field {
            SettingsInput::AccentHex => value = socket::read_settings().get("accent").and_then(|v| v.as_str()).unwrap_or("blue").to_string(),
            SettingsInput::StatusbarHex(id) => value = self.set_statusbar.colors.get(id).cloned().unwrap_or_default(),
            SettingsInput::SelectionHex(color) => value = self.terminal_prefs.selection_color(color).map(theme::hex_str).unwrap_or_default(),
            _ => {}
        }
        self.settings_scene.arm_field_backup(FieldBackup {
            field,
            value,
            caret,
        });
    }

    fn native_settings_field_value(&self, field: SettingsInput) -> (String, usize) {
        match field {
            SettingsInput::Search => (self.settings_scene.query.clone(), self.settings_caret),
            SettingsInput::DeviceAccountName => (self.device_account.account.clone(), self.settings_caret),
            SettingsInput::DeviceAccountPassword => (device_account::mask(&self.device_account.password), self.settings_caret),
            SettingsInput::DeviceAccountNickname => (self.device_account.profile.nickname.clone(), self.settings_caret),
            SettingsInput::DeviceAccountNewLogin => (self.device_account.profile.new_login.clone(), self.settings_caret),
            SettingsInput::DeviceAccountNewPassword => (device_account::mask(&self.device_account.profile.new_password), self.settings_caret),
            SettingsInput::DeviceAccountNewPassword2 => (device_account::mask(&self.device_account.profile.new_password2), self.settings_caret),
            SettingsInput::CwdPath => (self.set_cwd_mode.clone(), self.settings_caret),
            SettingsInput::FileOpenCmd => (self.set_file_open_cmd.clone(), self.settings_caret),
            SettingsInput::Shell => (self.set_shell.clone(), self.settings_caret),
            SettingsInput::StudentName => (self.students_name.clone(), self.settings_caret),
            SettingsInput::CharacterUserName => (self.character_user_name_draft.clone(), self.settings_caret),
            SettingsInput::StudentPersona => (self.students_persona.clone(), self.students_caret),
            SettingsInput::FeedbackBody => (self.feedback_body.clone(), self.feedback_caret),
            SettingsInput::StudentRaw => (self.students_raw.text.clone(), self.students_raw.caret),
            SettingsInput::ThemeGenKey => (self.themegen.key_edit.clone(), self.settings_caret),
            SettingsInput::CustomThemeLabel => (
                self.custom_theme_label_edit
                    .as_ref()
                    .map(|(_, value)| value.clone())
                    .unwrap_or_default(),
                self.settings_caret,
            ),
            SettingsInput::AccountLabel => (
                self.account_label_edit
                    .as_ref()
                    .map(|(_, _, value)| value.clone())
                    .unwrap_or_default(),
                self.settings_caret,
            ),
            SettingsInput::MachineLabel | SettingsInput::MachineAddress => (
                self.machine_edit
                    .as_ref()
                    .map(|edit| edit.value(field == SettingsInput::MachineAddress).to_string())
                    .unwrap_or_default(),
                self.settings_caret,
            ),
            SettingsInput::DeviceName => (
                self.device_name_edit
                    .as_ref()
                    .map(|(_, value)| value.clone())
                    .unwrap_or_default(),
                self.settings_caret,
            ),
            SettingsInput::LoginCode => (self.login_code_edit.clone(), self.settings_caret),
            SettingsInput::ThemeLabel => (
                self.theme_label_edit
                    .as_ref()
                    .map(|(_, value)| value.clone())
                    .unwrap_or_default(),
                self.settings_caret,
            ),
            SettingsInput::PaletteHex(_) | SettingsInput::AccentHex | SettingsInput::StatusbarHex(_) | SettingsInput::SelectionHex(_) | SettingsInput::CursorBlinkMs => {
                (self.set_palette_edit.clone(), self.settings_caret)
            }
        }
    }

    pub(crate) fn native_settings_insert_into(&mut self, field: SettingsInput, text: &str) {
        let mut replacing = self.settings_scene.take_field_select_all();
        if replacing {
            if let Some((buffer, caret)) = field_buffer(self, field) {
                buffer.clear();
                *caret = 0;
            }
        } else if let Some((buffer, caret)) = field_buffer(self, field) {
            replacing = crate::lineedit::delete_selection(&settings_field_id(field), buffer, caret);
        }
        if !text.is_empty() || replacing {
            self.settings_scene.mark_field_dirty();
        }
        match field {
            SettingsInput::Search => {
                crate::lineedit::insert(&mut self.settings_scene.query, &mut self.settings_caret, text);
                self.settings_scene.scroll_navigation(-f32::MAX, 0.0);
            }
            SettingsInput::DeviceAccountName
            | SettingsInput::DeviceAccountPassword
            | SettingsInput::DeviceAccountNickname
            | SettingsInput::DeviceAccountNewLogin
            | SettingsInput::DeviceAccountNewPassword
            | SettingsInput::DeviceAccountNewPassword2 => {
                if let Some(buffer) = self.device_account.field(field) {
                    crate::lineedit::insert(buffer, &mut self.settings_caret, text)
                }
            }
            SettingsInput::CwdPath => {
                crate::lineedit::insert(&mut self.set_cwd_mode, &mut self.settings_caret, text)
            }
            SettingsInput::FileOpenCmd => {
                crate::lineedit::insert(&mut self.set_file_open_cmd, &mut self.settings_caret, text)
            }
            SettingsInput::Shell => {
                crate::lineedit::insert(&mut self.set_shell, &mut self.settings_caret, text)
            }
            SettingsInput::StudentName => {
                crate::lineedit::insert(&mut self.students_name, &mut self.settings_caret, text)
            }
            SettingsInput::CharacterUserName => {
                crate::lineedit::insert(&mut self.character_user_name_draft, &mut self.settings_caret, text)
            }
            SettingsInput::StudentPersona => {
                crate::lineedit::insert(&mut self.students_persona, &mut self.students_caret, text)
            }
            SettingsInput::FeedbackBody => {
                crate::lineedit::insert(&mut self.feedback_body, &mut self.feedback_caret, text)
            }
            SettingsInput::StudentRaw => {
                crate::lineedit::insert(&mut self.students_raw.text, &mut self.students_raw.caret, text)
            }
            SettingsInput::ThemeGenKey => {
                crate::lineedit::insert(&mut self.themegen.key_edit, &mut self.settings_caret, text)
            }
            SettingsInput::CustomThemeLabel => {
                if let Some((_, buffer)) = self.custom_theme_label_edit.as_mut() {
                    crate::lineedit::insert(buffer, &mut self.settings_caret, text);
                }
            }
            SettingsInput::AccountLabel => {
                if let Some((_, _, buffer)) = self.account_label_edit.as_mut() {
                    crate::lineedit::insert(buffer, &mut self.settings_caret, text);
                }
            }
            SettingsInput::MachineLabel | SettingsInput::MachineAddress => {
                if let Some(edit) = self.machine_edit.as_mut() {
                    crate::lineedit::insert(edit.value_mut(field == SettingsInput::MachineAddress), &mut self.settings_caret, text);
                }
            }
            SettingsInput::DeviceName => {
                if let Some((_, buffer)) = self.device_name_edit.as_mut() {
                    crate::lineedit::insert(buffer, &mut self.settings_caret, text);
                }
            }
            SettingsInput::LoginCode => {
                crate::lineedit::insert(&mut self.login_code_edit, &mut self.settings_caret, text);
            }
            SettingsInput::ThemeLabel => {
                if let Some((_, buffer)) = self.theme_label_edit.as_mut() {
                    crate::lineedit::insert(buffer, &mut self.settings_caret, text);
                }
            }
            SettingsInput::CursorBlinkMs => {
                crate::lineedit::insert(&mut self.set_palette_edit, &mut self.settings_caret, text);
            }
            field @ (SettingsInput::PaletteHex(_) | SettingsInput::AccentHex | SettingsInput::StatusbarHex(_) | SettingsInput::SelectionHex(_)) => {
                crate::lineedit::insert(&mut self.set_palette_edit, &mut self.settings_caret, text);
                self.update_color_edit(field);
            }
        }
        if matches!(
            field,
            SettingsInput::CwdPath
                | SettingsInput::FileOpenCmd
                | SettingsInput::Shell
        ) {
            self.settings_save();
        }
        if field == SettingsInput::FeedbackBody {
            socket::write_setting(
                "feedback_draft",
                serde_json::Value::String(self.feedback_body.clone()),
            );
        }
        self.chrome_dirty = true;
    }

    fn native_settings_finish_input(&mut self) {
        if self.settings_input == Some(SettingsInput::CursorBlinkMs)
            && parse_cursor_blink_ms(&self.set_palette_edit).is_none()
        {
            self.set_toast("100~3000 사이의 밀리초를 입력해 주세요".into());
            return;
        }
        let accent = self.settings_input == Some(SettingsInput::AccentHex);
        if accent {
            if let Some(text) = self.hangul.flush() {
                self.native_settings_insert_into(SettingsInput::AccentHex, &text);
            }
        }
        if self.settings_input.is_some_and(SettingsInput::is_color)
            && theme::parse_hex(&self.set_palette_edit).is_none() {
            self.set_toast("색은 #RRGGBB 형식으로 입력해 주세요".to_string());
            return;
        }
        if accent {
            self.apply_color_edit(SettingsInput::AccentHex);
            self.settings_scene.take_field_backup();
        }
        self.native_settings_blur();
    }

    pub(crate) fn native_settings_blur(&mut self) {
        self.native_settings_end_drag();
        if let Some(field) = self.settings_input {
            if let Some(text) = self.hangul.flush() {
                self.native_settings_insert_into(field, &text);
            }
        }
        let (backup, dirty) = self.settings_scene.take_field_backup();
        if self.settings_input == Some(SettingsInput::AccentHex) || !dirty || (self.settings_input.is_some_and(SettingsInput::is_color)
            && theme::parse_hex(&self.set_palette_edit).is_none()) {
            if let Some(backup) = backup {
                self.native_settings_restore_backup(backup);
            }
        }
        if self.settings_input == Some(SettingsInput::CursorBlinkMs) && dirty {
            if let Some(ms) = parse_cursor_blink_ms(&self.set_palette_edit) {
                self.settings_apply(SettingsAction::CursorBlinkInterval(ms));
            }
        }
        if self.settings_input == Some(SettingsInput::CharacterUserName) && dirty {
            let draft = self.character_user_name_draft.clone();
            if let Err(error) = self.save_character_user_name(&draft) {
                self.set_toast(error);
            }
        }
        if self.settings_input == Some(SettingsInput::StudentPersona) {
            self.flush_student_persona();
        }
        if self.settings_input == Some(SettingsInput::StudentName) {
            self.flush_student_name();
            self.settings_scene.refresh_cache();
        }
        if self.settings_input == Some(SettingsInput::ThemeLabel) {
            self.flush_theme_label();
            self.settings_scene.refresh_cache();
        }
        if self.settings_input == Some(SettingsInput::CustomThemeLabel) {
            self.flush_custom_theme_label();
            self.settings_scene.refresh_cache();
        }
        if self.settings_input == Some(SettingsInput::AccountLabel) {
            self.flush_account_label();
            self.refresh_native_settings_dynamic_cache();
        }
        if self.settings_input == Some(SettingsInput::DeviceName) {
            self.flush_device_name();
        }
        if self.settings_input == Some(SettingsInput::LoginCode) {
            self.submit_login_code_field();
        }
        if self.settings_input == Some(SettingsInput::ThemeGenKey) {
            let key = self.themegen.key_edit.trim();
            if !key.is_empty() {
                socket::write_setting("gemini_api_key", serde_json::json!(key));
                self.settings_scene.refresh_cache();
            }
            self.themegen.key_edit.clear();
        }
        self.settings_input = None;
        self.settings_scene.clear_field_selection();
        if matches!(self.ime_focus, Some(crate::ImeFocus::Settings(_))) {
            self.ime_focus = None;
        }
        self.preedit.clear();
        self.in_preedit = false;
    }

    fn native_settings_restore_backup(&mut self, backup: FieldBackup) {
        match backup.field {
            SettingsInput::Search => self.settings_scene.query = backup.value,
            field @ (SettingsInput::DeviceAccountName
            | SettingsInput::DeviceAccountPassword
            | SettingsInput::DeviceAccountNickname
            | SettingsInput::DeviceAccountNewLogin
            | SettingsInput::DeviceAccountNewPassword
            | SettingsInput::DeviceAccountNewPassword2) => {
                if let Some(buffer) = self.device_account.field(field) {
                    *buffer = if device_account::secret(field) { String::new() } else { backup.value };
                }
            }
            SettingsInput::CwdPath => self.set_cwd_mode = backup.value,
            SettingsInput::FileOpenCmd => self.set_file_open_cmd = backup.value,
            SettingsInput::Shell => self.set_shell = backup.value,
            SettingsInput::StudentName => self.students_name = backup.value,
            SettingsInput::CharacterUserName => self.character_user_name_draft = backup.value,
            SettingsInput::StudentPersona => self.students_persona = backup.value,
            SettingsInput::FeedbackBody => self.feedback_body = backup.value,
            SettingsInput::StudentRaw => self.students_raw.text = backup.value,
            SettingsInput::ThemeGenKey => self.themegen.key_edit = backup.value,
            SettingsInput::CustomThemeLabel => {
                if let Some((_, value)) = self.custom_theme_label_edit.as_mut() {
                    *value = backup.value;
                }
            }
            SettingsInput::AccountLabel => {
                if let Some((_, _, value)) = self.account_label_edit.as_mut() {
                    *value = backup.value;
                }
            }
            SettingsInput::MachineLabel | SettingsInput::MachineAddress => {
                if let Some(edit) = self.machine_edit.as_mut() {
                    *edit.value_mut(backup.field == SettingsInput::MachineAddress) = backup.value;
                }
            }
            SettingsInput::DeviceName => {
                if let Some((_, value)) = self.device_name_edit.as_mut() {
                    *value = backup.value;
                }
            }
            SettingsInput::LoginCode => self.login_code_edit = backup.value,
            SettingsInput::ThemeLabel => {
                if let Some((_, value)) = self.theme_label_edit.as_mut() {
                    *value = backup.value;
                }
            }
            SettingsInput::PaletteHex(slot) => {
                self.set_palette_edit = backup.value;
                self.apply_palette_edit(slot);
            }
            SettingsInput::AccentHex => {
                let settings = socket::read_settings();
                let saved = settings.get("accent").and_then(|value| value.as_str()).unwrap_or(&backup.value);
                let [r, g, b, _] = theme::accent_color(saved);
                theme::preview_accent([r, g, b]);
                self.repaint_all();
            }
            SettingsInput::StatusbarHex(id) => {
                self.settings_apply(SettingsAction::SetStatusbarColor(id.to_string(), backup.value));
            }
            SettingsInput::SelectionHex(color) => {
                self.settings_apply(SettingsAction::SelectionColor(color, theme::parse_hex(&backup.value)));
            }
            SettingsInput::CursorBlinkMs => self.set_palette_edit = backup.value,
        }
        match backup.field {
            SettingsInput::StudentPersona => self.students_caret = backup.caret,
            SettingsInput::StudentRaw => self.students_raw.caret = backup.caret,
            SettingsInput::FeedbackBody => self.feedback_caret = backup.caret,
            _ => self.settings_caret = backup.caret,
        }
        if matches!(
            backup.field,
            SettingsInput::CwdPath
                | SettingsInput::FileOpenCmd
                | SettingsInput::Shell
        ) {
            self.settings_save();
        }
        if backup.field == SettingsInput::FeedbackBody {
            socket::write_setting(
                "feedback_draft",
                serde_json::Value::String(self.feedback_body.clone()),
            );
        }
    }

    fn native_settings_cancel_field(&mut self) {
        self.settings_scene.end_picker_drag();
        let field = self.settings_input;
        let _ = self.hangul.flush();
        let (backup, _) = self.settings_scene.take_field_backup();
        if let Some(backup) = backup {
            self.native_settings_restore_backup(backup);
        }
        self.settings_input = None;
        match field {
            Some(field) if device_account::secret(field) => {
                if let Some(buffer) = self.device_account.field(field) {
                    buffer.clear();
                }
            }
            Some(SettingsInput::ThemeLabel) => self.theme_label_edit = None,
            Some(SettingsInput::CustomThemeLabel) => self.custom_theme_label_edit = None,
            Some(SettingsInput::AccountLabel) => self.account_label_edit = None,
            Some(SettingsInput::Search) => self.settings_scene.query.clear(),
            Some(SettingsInput::DeviceName) => self.device_name_edit = None,
            // 코드는 지우지 않는다 — 붙여넣다 esc 를 눌러도 다시 치게 하지 않는다.
            Some(SettingsInput::LoginCode) => {}
            _ => {}
        }
        self.ime_focus = None;
        self.preedit.clear();
        self.in_preedit = false;
        self.chrome_dirty = true;
    }

    pub(crate) fn consume_settings_activation_key(&mut self, event: &winit::event::KeyEvent) -> bool {
        use winit::keyboard::{Key, NamedKey};
        let key = match &event.logical_key {
            Key::Named(key @ (NamedKey::Enter | NamedKey::Space | NamedKey::Escape)) => *key,
            Key::Character(value) if value.as_str() == " " => NamedKey::Space,
            _ => return false,
        };
        self.settings_scene.consume_activation_key(key, event.state == winit::event::ElementState::Pressed, event.repeat)
    }

    pub(crate) fn native_settings_control_key(&mut self, key: winit::keyboard::NamedKey, reverse: bool, repeat: bool) -> bool {
        use winit::keyboard::NamedKey;
        if self.settings_scene.consume_activation_key(key, true, repeat) { return true; }
        if !self.settings_scene_live() { return false; }
        match key {
            NamedKey::Tab => {
                if self.settings_scene.keyboard_focus().is_none() {
                    if let Some(field) = self.settings_input {
                        self.settings_scene.set_keyboard_focus(Some(Target::Focus(field)));
                    }
                }
                let next = self.settings_scene.advance_keyboard_focus(reverse);
                if self.settings_input != Some(SettingsInput::AccentHex) {
                    self.native_settings_blur();
                }
                if let Some(hit) = next {
                    if let Target::Focus(field) = hit.target { self.native_settings_focus(field); }
                    self.settings_scene.set_keyboard_focus(Some(hit.target));
                }
            }
            NamedKey::PageUp | NamedKey::PageDown => {
                self.native_settings_blur();
                self.settings_scene.set_keyboard_focus(None);
                self.settings_scene.scroll_page(key == NamedKey::PageDown);
            }
            NamedKey::Enter | NamedKey::Space
                if self.settings_input == Some(SettingsInput::AccentHex)
                    && self.settings_scene.keyboard_hit().is_some_and(|hit| !matches!(hit.target, Target::Focus(_))) =>
            {
                if !repeat {
                    self.settings_scene.arm_activation_key(key);
                    self.native_settings_activate_focus();
                }
            }
            NamedKey::Enter | NamedKey::Space if self.settings_input.is_none() => {
                if !repeat && self.settings_scene.keyboard_hit().is_some() {
                    self.settings_scene.arm_activation_key(key);
                    self.native_settings_activate_focus();
                }
            }
            NamedKey::Escape => {
                if repeat { return true; }
                self.settings_scene.arm_activation_key(key);
                if self.settings_scene.range_drag.take().is_some() {
                    self.chrome_dirty = true;
                    if let Some(window) = self.settings_paint_window() { window.request_redraw(); }
                    return true;
                }
                if self.settings_scene.dropdown().is_some() {
                    self.settings_scene.close_dropdown();
                } else if self.settings_input.is_some() {
                    self.native_settings_cancel_field();
                    self.settings_scene.set_keyboard_focus(None);
                } else if !self.settings_scene.first_run() {
                    self.close_settings_window();
                }
            }
            _ => return false,
        }
        self.chrome_dirty = true;
        if let Some(window) = self.settings_paint_window() { window.request_redraw(); }
        true
    }

    fn native_settings_activate_focus(&mut self) {
        if let Some(hit) = self.settings_scene.keyboard_hit().cloned() {
            if matches!(hit.target, Target::Range(..)) { return; }
            let dropdown = self.settings_scene.dropdown();
            self.native_settings_click(hit.rect.0 + hit.rect.2 / 2.0, hit.rect.1 + hit.rect.3 / 2.0);
            if self.settings_scene_live() {
                self.settings_scene.set_keyboard_focus(Some(if let Some(field) = self.settings_input {
                    Target::Focus(field)
                } else if let Some(id) = dropdown {
                    Target::Dropdown(id)
                } else { hit.target }));
            }
        }
    }

    pub(crate) fn native_settings_copy_selection(&mut self) {
        let Some(field) = self.settings_input else { return };
        if device_account::secret(field) { return; }
        let (text, caret) = self.native_settings_field_value(field);
        if self.settings_scene.field_select_all() {
            crate::lineedit::copy_text(&text);
        } else if let Some((start, end)) = crate::lineedit::selection(&settings_field_id(field), caret, text.chars().count()) {
            crate::lineedit::copy_text(&text.chars().skip(start).take(end - start).collect::<String>());
        }
    }

    pub(crate) fn native_settings_paste_clipboard(&mut self) -> bool {
        if !self.settings_scene_live() { return false; }
        if self.settings_scene.appearance_shell.focused() {
            if let Ok(text) = arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
                self.settings_scene.appearance_shell.paste(&text);
            }
            return true;
        }
        let Some(field) = self.settings_input.filter(|f| self.settings_scene.field_is_current(*f)) else { return true };
        let pasted = if crate::verification_run() && std::env::var_os("KASATERM_LOGIN_PASTE_PROBE").is_some() {
            Ok(login_probe::CODE.to_string())
        } else {
            arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text())
        };
        match pasted {
            Ok(text) => {
                self.native_settings_insert_into(field, &pasted_field_text(field, &text));
                self.chrome_dirty = true;
                if let Some(window) = self.settings_paint_window() { window.request_redraw(); }
            }
            Err(_) => self.set_toast("클립보드에 붙여넣을 글이 없어요".to_string()),
        }
        true
    }

    pub(crate) fn native_settings_key(&mut self, event: &winit::event::KeyEvent) -> bool {
        use winit::event::ElementState;
        use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
        if self.consume_settings_activation_key(event) { return true; }
        if !self.settings_scene_live() {
            return false;
        }
        if event.state != ElementState::Pressed {
            return true;
        }
        if let Some(id) = self.settings_scene.recording_shortcut {
            let PhysicalKey::Code(code) = event.physical_key else { return true };
            let Some(chord) = crate::lua_config::chord_of(code, self.modifiers) else { return true };
            self.settings_scene.recording_shortcut = None;
            self.chrome_dirty = true;
            match crate::app_actions::chord_text(&chord).as_str() {
                "escape" => {}
                "backspace" => self.set_shortcut(id, Some("")),
                text => self.set_shortcut(id, Some(text)),
            }
            return true;
        }
        let editor_mod = if cfg!(target_os = "macos") { self.modifiers.super_key() } else { self.modifiers.control_key() };
        if editor_mod && !self.settings_scene.first_run()
            && matches!(&event.logical_key, Key::Character(key) if key.eq_ignore_ascii_case("f")) {
            self.settings_scene.appearance_shell.blur();
            self.native_settings_focus(SettingsInput::Search);
            self.settings_scene.select_all_field();
            self.chrome_dirty = true;
            return true;
        }
        if self.settings_scene.appearance_shell.focused() {
            if editor_mod && matches!(&event.logical_key, Key::Character(key) if key.eq_ignore_ascii_case("v")) {
                return self.native_settings_paste_clipboard();
            }
            if !self.modifiers.super_key() {
                self.settings_scene.appearance_shell.key(event, self.modifiers.control_key());
            }
            return true;
        }
        let modified = self.host_mod() || self.modifiers.control_key() || self.modifiers.alt_key() || self.modifiers.super_key();
        if !modified && self.settings_input.is_none() && self.settings_scene.dropdown().is_none()
            && self.settings_scene.range_drag.is_none()
        {
            if let Some(Target::Range(setting, value)) = self.settings_scene.keyboard_hit().map(|hit| hit.target.clone()) {
                let (min, max) = setting.bounds();
                let next = match event.logical_key {
                    Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowDown) => setting.adjacent(value, false),
                    Key::Named(NamedKey::ArrowRight | NamedKey::ArrowUp) => setting.adjacent(value, true),
                    Key::Named(NamedKey::Home) => min,
                    Key::Named(NamedKey::End) => max,
                    _ => value,
                };
                if matches!(event.logical_key, Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight
                    | NamedKey::ArrowUp | NamedKey::ArrowDown | NamedKey::Home | NamedKey::End)) {
                    if next != value {
                        self.native_settings_apply(setting.action(next));
                        self.settings_scene.set_keyboard_focus(Some(Target::Range(setting, next)));
                    }
                    self.chrome_dirty = true;
                    if let Some(window) = self.settings_paint_window() { window.request_redraw(); }
                    return true;
                }
            }
        }
        if let Key::Named(key) = event.logical_key {
            if matches!(key, NamedKey::Tab | NamedKey::PageUp | NamedKey::PageDown | NamedKey::Enter | NamedKey::Space | NamedKey::Escape) {
                if modified { return false; }
                if self.native_settings_control_key(key, self.modifiers.shift_key(), event.repeat) { return true; }
            }
        }
        if self.settings_input == Some(SettingsInput::AccentHex)
            && !self.settings_scene.disclosures().contains("color-values-accent")
        {
            if !modified && !event.repeat && event.logical_key == Key::Named(NamedKey::Enter) {
                self.native_settings_finish_input();
            }
            return true;
        }
        if self.settings_scene.dropdown().is_some() && matches!(event.logical_key, Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown)) {
            self.settings_scene.advance_keyboard_focus(matches!(event.logical_key, Key::Named(NamedKey::ArrowUp)));
            self.chrome_dirty = true;
            return true;
        }
        if let Some(field) = self.settings_input {
            if !self.settings_scene.field_is_current(field) {
                self.native_settings_blur();
                self.chrome_dirty = true;
                return true;
            }
        }
        if self.settings_input.is_none() {
            let activate = matches!(event.logical_key, Key::Named(NamedKey::Enter | NamedKey::Space))
                || matches!(&event.logical_key, Key::Character(value) if value.as_str() == " ");
            if activate {
                if modified { return false; }
                if !event.repeat && self.settings_scene.keyboard_hit().is_some() {
                    self.settings_scene.arm_activation_key(NamedKey::Space);
                    self.native_settings_activate_focus();
                }
                self.chrome_dirty = true;
                return true;
            }
        }
        let Some(field) = self.settings_input else {
            let nav = matching_categories(&self.settings_scene.query);
            if nav.is_empty() { return true; }
            let active = active_navigation_category(&nav, self.settings_scene.category());
            let at = nav.iter().position(|cat| *cat == active);
            let next = match event.logical_key {
                Key::Named(NamedKey::ArrowUp) => at.map_or(0, |at| at.saturating_sub(1)),
                Key::Named(NamedKey::ArrowDown) => at.map_or(0, |at| (at + 1).min(nav.len() - 1)),
                _ => return true,
            };
            self.settings_scene.set_category(nav[next]);
            self.chrome_dirty = true;
            return true;
        };

        self.ime_retarget(crate::ImeFocus::Settings(field));
        let host = editor_mod;
        let mods = crate::lineedit::Mods::of(self.modifiers);
        let id = settings_field_id(field);
        let code = match event.physical_key { PhysicalKey::Code(code) => Some(code), PhysicalKey::Unidentified(_) => None };
        // 편집 조합(⌘←→·⌘⌫·⌥←→·⌥⌫·⇧ 고르기·⌃A/E/K …)은 아래 편집기로 간다.
        let to_editor = (mods.chord() || mods.word || mods.shift) && crate::lineedit::handles(&event.logical_key, code, mods);
        if device_account::secret(field) && host
            && matches!(event.physical_key, PhysicalKey::Code(KeyCode::KeyC | KeyCode::KeyX | KeyCode::KeyZ)) {
            return true;
        }
        if host && matches!(event.physical_key, PhysicalKey::Code(KeyCode::KeyA)) {
            crate::lineedit::forget(&id);
            self.settings_scene.select_all_field();
            if let Some((buffer, caret)) = field_buffer(self, field) {
                *caret = buffer.chars().count();
            }
            self.chrome_dirty = true;
            return true;
        }
        // 칸에 들어설 때 고른 「전체」는 이 칸 몫으로 통째 복사·잘라내기.
        if host && matches!(event.physical_key, PhysicalKey::Code(KeyCode::KeyC | KeyCode::KeyX)) && self.settings_scene.field_select_all() {
            crate::lineedit::copy_text(&self.native_settings_field_value(field).0);
            if matches!(event.physical_key, PhysicalKey::Code(KeyCode::KeyX)) {
                self.native_settings_insert_into(field, "");
            }
            return true;
        }
        if host && matches!(event.physical_key, PhysicalKey::Code(KeyCode::KeyZ)) {
            if let Some(backup) = self.settings_scene.field_backup() {
                self.native_settings_restore_backup(backup.clone());
                self.settings_scene.arm_field_backup(backup);
                self.settings_scene.select_all_field();
                self.chrome_dirty = true;
            }
            return true;
        }
        if host && matches!(event.physical_key, PhysicalKey::Code(KeyCode::KeyV)) {
            return self.native_settings_paste_clipboard();
        }
        if (host || mods.emacs) && !to_editor {
            return true;
        }

        #[cfg(target_os = "macos")]
        {
            let one = |text: &str| {
                let mut chars = text.chars();
                chars.next().filter(|_| chars.next().is_none())
            };
            let typed = event.text.as_ref().and_then(|text| one(text)).or_else(|| {
                if let Key::Character(text) = &event.logical_key {
                    one(text)
                } else {
                    None
                }
            });
            if let Some(ch) = typed.filter(|ch| is_jamo(*ch) && !to_editor) {
                if let Some(text) = self.hangul.feed(ch) {
                    self.native_settings_insert_into(field, &text);
                }
                self.preedit = self.hangul.preedit().unwrap_or_default();
                self.in_preedit = !self.preedit.is_empty();
                self.chrome_dirty = true;
                return true;
            }
            if matches!(event.logical_key, Key::Named(NamedKey::Backspace))
                && !to_editor
                && self.hangul.backspace()
            {
                self.preedit = self.hangul.preedit().unwrap_or_default();
                self.in_preedit = !self.preedit.is_empty();
                self.chrome_dirty = true;
                return true;
            }
            if let Some(text) = self.hangul.flush() {
                self.native_settings_insert_into(field, &text);
            }
            self.preedit.clear();
            self.in_preedit = false;
        }


        if self.settings_scene.field_select_all()
            && matches!(
                event.logical_key,
                Key::Named(NamedKey::Backspace) | Key::Named(NamedKey::Delete)
            )
        {
            self.native_settings_insert_into(field, "");
            return true;
        }
        if self.settings_scene.field_select_all()
            && matches!(
                event.logical_key,
                Key::Named(NamedKey::ArrowLeft)
                    | Key::Named(NamedKey::ArrowRight)
                    | Key::Named(NamedKey::Home)
                    | Key::Named(NamedKey::End)
            )
        {
            self.settings_scene.clear_field_selection();
            // ⇧ 로 고르기 시작하면 칸에 들어설 때 고른 「전체」에서 줄여 나간다.
            if mods.shift {
                if let Some((buffer, caret)) = field_buffer(self, field) {
                    crate::lineedit::select_all(&id, buffer, caret);
                }
            }
        }

        if is_multiline(field)
            && matches!(
                event.logical_key,
                Key::Named(NamedKey::ArrowUp) | Key::Named(NamedKey::ArrowDown)
            )
        {
            let current = self.native_settings_field_value(field).1;
            let down = matches!(event.logical_key, Key::Named(NamedKey::ArrowDown));
            let next = self
                .settings_scene
                .multiline_layout(field)
                .map(|layout| move_multiline_caret(layout, current, down));
            if let (Some(next), Some((buffer, caret))) = (next, field_buffer(self, field)) {
                *caret = next.min(buffer.chars().count());
            }
            self.chrome_dirty = true;
            return true;
        }

        match event.logical_key {
            _ if to_editor => {}
            Key::Named(NamedKey::Enter) if field == SettingsInput::Search => {
                if let Some(cat) = matching_categories(&self.settings_scene.query).first().copied() {
                    self.native_settings_blur();
                    self.settings_scene.set_category(cat);
                    self.refresh_native_settings_media_cache();
                }
                return true;
            }
            Key::Named(NamedKey::Enter) if matches!(field, SettingsInput::MachineLabel | SettingsInput::MachineAddress) => {
                if !event.repeat {
                    self.native_settings_blur();
                    self.native_settings_apply(SettingsAction::SaveMachine);
                }
                return true;
            }
            Key::Named(NamedKey::Enter) if device_account::owns(field) => {
                if !event.repeat { self.device_account_enter(field); }
                return true;
            }
            Key::Named(NamedKey::Enter) if is_multiline(field) => {
                self.native_settings_insert_into(field, "\n");
                return true;
            }
            Key::Named(NamedKey::Enter) => {
                self.native_settings_finish_input();
                return true;
            }
            Key::Named(NamedKey::Backspace)
            | Key::Named(NamedKey::Delete)
            | Key::Named(NamedKey::ArrowLeft)
            | Key::Named(NamedKey::ArrowRight)
            | Key::Named(NamedKey::Home)
            | Key::Named(NamedKey::End) => {}
            Key::Named(NamedKey::Space) => {
                self.native_settings_insert_into(field, " ");
                return true;
            }
            Key::Character(ref text) => {
                if !(self.ime_active || self.in_preedit) || !text.chars().any(is_hangul_codepoint) {
                    self.native_settings_insert_into(field, text);
                }
                return true;
            }
            _ => return true,
        }
        let editing = crate::lineedit::Field { id: &id, multiline: is_multiline(field) };
        let changed = field_buffer(self, field).is_some_and(|(buffer, caret)| {
            crate::lineedit::edit_event(editing, buffer, caret, event, mods)
                == crate::lineedit::LineEditAction::Edited
        });
        if changed {
            self.settings_scene.mark_field_dirty();
            if field == SettingsInput::Search { self.settings_scene.scroll_navigation(-f32::MAX, 0.0); }
            if matches!(
                field,
                SettingsInput::CwdPath
                    | SettingsInput::FileOpenCmd
                    | SettingsInput::Shell
            ) {
                self.settings_save();
            }
            match field {
                field if field.is_color() => self.update_color_edit(field),
                _ => {}
            }
        }
        self.chrome_dirty = true;
        true
    }

    pub(crate) fn native_settings_ime(&mut self, ime: winit::event::Ime) {
        if !self.settings_scene_live() {
            return;
        }
        if self.settings_scene.appearance_shell.focused() {
            if let winit::event::Ime::Commit(text) = ime {
                self.settings_scene.appearance_shell.send(text.as_bytes());
            }
            return;
        }
        if self.settings_input.is_some_and(|field| !self.settings_scene.field_is_current(field)) {
            self.native_settings_blur();
            return;
        }
        match ime {
            winit::event::Ime::Enabled => self.ime_active = true,
            winit::event::Ime::Disabled => {
                self.ime_active = false;
                self.in_preedit = false;
                self.preedit.clear();
            }
            winit::event::Ime::Preedit(text, _) => {
                if let Some(field) = self.settings_input {
                    self.ime_focus = Some(crate::ImeFocus::Settings(field));
                    self.ime_active = true;
                    self.in_preedit = !text.is_empty();
                    self.preedit = text;
                }
            }
            winit::event::Ime::Commit(text) => {
                if let Some(field) = self.settings_input {
                    self.native_settings_insert_into(field, &text);
                }
                self.in_preedit = false;
                self.preedit.clear();
            }
        }
        self.chrome_dirty = true;
        if let Some(window) = self.settings_paint_window() {
            window.request_redraw();
        }
    }

    pub(crate) fn native_settings_wheel(&mut self, delta: winit::event::MouseScrollDelta, cursor: (f32, f32)) {
        let dy = match delta {
            winit::event::MouseScrollDelta::LineDelta(_, y) => y * 42.0,
            winit::event::MouseScrollDelta::PixelDelta(p) => p.y as f32,
        };
        if self.settings_scene.appearance_shell.focused()
            && self.settings_scene.hit_at(cursor.0, cursor.1).is_some_and(|hit| hit.target == Target::PreviewShell)
        {
            self.settings_scene.appearance_shell.scroll((dy / 18.0).round() as i32);
            return;
        }
        let scrolled = if self.settings_scene.dropdown().is_some() {
            self.settings_scene.dropdown_scroll_by(-dy)
        } else if let Some(max) = self.settings_scene.hits().iter().find_map(|hit| {
            match hit.target {
                Target::NavigationScroll(max) if contains(hit.rect, cursor) => Some(max),
                _ => None,
            }
        }) {
            self.settings_scene.scroll_navigation(-dy, max as f32)
        } else {
            self.settings_scene.scroll_by(-dy)
        };
        if scrolled {
            self.chrome_dirty = true;
            if let Some(window) = self.settings_paint_window() {
                window.request_redraw();
            }
        }
    }

    pub(crate) fn native_settings_drop(&mut self, path: std::path::PathBuf) -> bool {
        if !self.settings_scene_live() {
            return false;
        }
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        {
            match socket::import_theme(&path) {
                Ok(id) => self.set_toast(format!("{id} 테마를 가져왔어요 — 「캐릭터 테마」에서 고르면 바뀌어요")),
                Err(error) => self.set_toast(format!("테마를 못 가져왔어요 — {error}")),
            }
            socket::invalidate_theme_rows();
            kasa_characters::character::invalidate_active_theme();
            theme::invalidate_roster();
            self.settings_scene.refresh_cache();
            self.reload_native_settings_media_cache();
            return true;
        }
        if self.settings_scene.category() != SettingsCat::Students {
            self.set_toast("테마 압축 파일은 어느 설정 화면에서든 놓을 수 있어요".to_string());
            return true;
        }
        if let (Some(name), Some((motion, frame))) = (
            self.students_selected.clone(),
            self.settings_scene
                .sprite_slot()
                .map(|(motion, frame)| (motion.to_string(), frame)),
        ) {
            let slug = if self.students_slug.is_empty() {
                theme::agent_slug(&name)
            } else {
                self.students_slug.clone()
            };
            let Some((count, ext)) = socket::character_sprite_spec(&motion) else {
                self.set_toast("그 모션 칸을 못 찾았어요".to_string());
                return true;
            };
            if let Err(error) = drop_size_ok(&path, SPRITE_DROP_MAX_BYTES) {
                self.set_toast(error);
                return true;
            }
            let bytes = match std::fs::read(&path) {
                Ok(bytes) => bytes,
                Err(error) => {
                    self.set_toast(format!("그림을 못 읽었어요 — {error}"));
                    return true;
                }
            };
            let mut frames = Vec::with_capacity(count);
            for index in 0..count {
                if index == frame {
                    frames.push(bytes.clone());
                } else if let Some(existing) = socket::character_sprite_bytes_in_theme(
                    &self.students_theme,
                    &slug,
                    &motion,
                    index,
                ) {
                    frames.push(existing);
                } else {
                    self.set_toast(format!(
                        "{motion}은 {count}장의 {ext}가 모두 있어야 해요 — 없는 칸부터 채워 주세요"
                    ));
                    return true;
                }
            }
            match socket::save_character_sprite_files_in_theme(
                &self.students_theme,
                &slug,
                &motion,
                &frames,
            ) {
                Ok(_) => {
                    self.settings_apply(SettingsAction::RefreshStudentAssets);
                    self.reload_native_settings_media_cache();
                    self.set_toast(format!("{motion} {}번째 그림을 바꿨어요", frame + 1));
                }
                Err(error) => self.set_toast(format!("그림을 못 바꿨어요 — {error}")),
            }
            return true;
        }
        let theme_id = if self.students_selected.is_some() {
            self.students_theme.clone()
        } else {
            self.settings_scene.cache().character_theme.clone()
        };
        if theme_id.is_empty() {
            self.set_toast("기본 테마에는 그림을 만들 수 없어요 — 테마를 복제한 뒤 놓아 주세요".to_string());
            return true;
        }
        if self.students_selected.is_none() {
            if let Err(error) = drop_size_ok(&path, THEMEGEN_DROP_MAX_BYTES) {
                self.set_toast(error);
                return true;
            }
            let bytes = match std::fs::read(&path) {
                Ok(bytes) => bytes,
                Err(error) => {
                    self.set_toast(format!("그림을 못 읽었어요 — {error}"));
                    return true;
                }
            };
            let name = path.file_name().and_then(|value| value.to_str());
            match crate::themegen::themegen_put_ref(None, name, &bytes) {
                Ok(slug) => {
                    socket::invalidate_theme_rows();
                    kasa_characters::character::invalidate_active_theme();
                    theme::invalidate_roster();
                    self.settings_scene.refresh_cache();
                    if let Some(name) = self
                        .settings_scene
                        .cache()
                        .characters
                        .iter()
                        .find(|character| character.slug == slug)
                        .map(|character| character.name.clone())
                    {
                        self.select_student_for_edit(name);
                    }
                    self.set_toast(format!("{slug} 캐릭터와 참조 그림을 만들었어요"));
                }
                Err(error) => self.set_toast(format!("캐릭터를 못 만들었어요 — {error}")),
            }
            return true;
        }
        let slug = self.students_slug.clone();
        if slug.is_empty() {
            self.set_toast("캐릭터의 그림 이름을 못 찾았어요".to_string());
            return true;
        }
        let Some(root) = kasa_characters::character::themes_root() else {
            return true;
        };
        if let Err(error) = drop_size_ok(&path, THEMEGEN_DROP_MAX_BYTES) {
            self.set_toast(error);
            return true;
        }
        match crate::themegen::place_themegen_ref(&root.join(theme_id), &slug, &path) {
            Ok(_) => {
                self.settings_scene.refresh_cache();
                self.reload_native_settings_media_cache();
                self.set_toast("참조 그림을 놓았어요".to_string());
            }
            Err(error) => self.set_toast(format!("그림을 못 놓았어요 — {error}")),
        }
        true
    }
}

fn motion_preview_pump_needed(room_active: bool, detail_open: bool, visible_this_frame: bool) -> bool {
    room_active && detail_open && visible_this_frame
}

fn drop_size_ok(path: &std::path::Path, limit: u64) -> Result<u64, String> {
    let metadata = std::fs::metadata(path).map_err(|error| format!("파일 크기를 못 읽었어요 — {error}"))?;
    if !metadata.is_file() {
        return Err("파일 하나를 놓아 주세요".to_string());
    }
    if metadata.len() > limit {
        return Err(format!("그림이 너무 커요 — 최대 {}MB", limit >> 20));
    }
    Ok(metadata.len())
}

/// 설정 칸의 편집기 열쇠(`lineedit`) — 칸마다 선택·되돌리기 기록이 따로 산다.
fn settings_field_id(field: SettingsInput) -> String {
    format!("settings:{field:?}")
}

fn is_multiline(field: SettingsInput) -> bool {
    matches!(
        field,
        SettingsInput::StudentPersona | SettingsInput::StudentRaw | SettingsInput::FeedbackBody
    )
}

fn action_refreshes_cache(action: &SettingsAction) -> bool {
    matches!(
        action,
        SettingsAction::UiLanguage(_)
            | SettingsAction::AppGeneral(crate::app_general::Change::LoginItem(_) | crate::app_general::Change::AutomaticDownload(_))
            | SettingsAction::PreferredAgent(_)
            | SettingsAction::SummonMix(_)
            | SettingsAction::AgentPermission(_, _)
            | SettingsAction::AgentStatusline(_, _)
            | SettingsAction::AgentStatuslineCustom(_)
            | SettingsAction::ThemeMode(_)
            | SettingsAction::ThemeSystemSlot(_, _)
            | SettingsAction::PickTheme(_, _)
            | SettingsAction::StartCustomTheme
            | SettingsAction::ResetCustomTheme
            | SettingsAction::DeleteCustomTheme(_)
            | SettingsAction::SelectTheme(_)
            | SettingsAction::ExportTheme
            | SettingsAction::DeleteTheme(_)
            | SettingsAction::RefreshStudentAssets
            | SettingsAction::StudentModel(_, _)
            | SettingsAction::ThemePickAll(_, _)
            | SettingsAction::CharacterPick(_, _, _)
            | SettingsAction::ThemeGenProvider(_)
    )
}

fn action_refreshes_media(action: &SettingsAction) -> bool {
    matches!(
        action,
        SettingsAction::ExportTheme
            | SettingsAction::DeleteTheme(_)
            | SettingsAction::InspectTheme(_)
            | SettingsAction::RefreshStudentAssets
            | SettingsAction::ResetMotion(_)
    )
}

pub(crate) fn remote_action_refreshes_media(action: &str) -> bool {
    matches!(action, "new-theme" | "delete-theme" | "refresh-assets")
}

fn direct_shell_seed(current: &str, detected_preset: bool) -> String {
    if detected_preset || matches!(current, "" | "/bin/zsh" | "/bin/bash") {
        String::new()
    } else {
        current.to_string()
    }
}

fn multiline_first_line(caret_line: usize, visible_lines: usize, focused: bool) -> usize {
    if focused {
        caret_line.saturating_sub(visible_lines.saturating_sub(1))
    } else {
        0
    }
}

fn visual_row_at(rows: &[VisualRow], caret: usize) -> usize {
    rows.iter()
        .position(|row| caret >= row.start && caret <= row.start + row.len)
        .unwrap_or_else(|| rows.len().saturating_sub(1))
}

fn nearest_caret_boundary(xs: &[f32], x: f32) -> usize {
    xs.iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            (*a - x)
                .abs()
                .partial_cmp(&(*b - x).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map_or(0, |(index, _)| index)
}

fn multiline_caret_from_point(layout: &MultilineLayout, point: (f32, f32)) -> usize {
    if layout.rows.is_empty() {
        return 0;
    }
    let visible_row = ((point.1 - layout.rect.1 - 10.0) / 18.0)
        .floor()
        .max(0.0) as usize;
    let row_index = (layout.first_line + visible_row.min(layout.visible_lines.saturating_sub(1)))
        .min(layout.rows.len() - 1);
    let row = &layout.rows[row_index];
    let x = (point.0 - layout.rect.0 - 11.0).max(0.0);
    row.start + nearest_caret_boundary(&row.caret_xs, x).min(row.len)
}

fn single_line_caret_from_point(layout: &MultilineLayout, x: f32) -> usize {
    let Some(row) = layout.rows.first() else { return 0; };
    row.start + nearest_caret_boundary(&row.caret_xs, (x - layout.rect.0 - 11.0).max(0.0)).min(row.len)
}

fn single_line_layout(
    field: SettingsInput, rect: Rect, value: &str, shown: &str, start: usize,
    mut measure: impl FnMut(&str) -> f32,
) -> MultilineLayout {
    let visible: String = value.chars().skip(start).zip(shown.chars())
        .take_while(|(source, drawn)| source == drawn).map(|(source, _)| source).collect();
    let mut caret_xs = vec![0.0];
    let mut prefix = String::new();
    for character in visible.chars() {
        prefix.push(character);
        caret_xs.push(measure(&prefix));
    }
    MultilineLayout {
        field, rect, rows: vec![VisualRow { start, len: visible.chars().count(), caret_xs }],
        first_line: 0, visible_lines: 1,
    }
}

fn move_multiline_caret(layout: &MultilineLayout, caret: usize, down: bool) -> usize {
    if layout.rows.is_empty() {
        return caret;
    }
    let row = visual_row_at(&layout.rows, caret);
    let local = caret.saturating_sub(layout.rows[row].start).min(layout.rows[row].len);
    let x = layout.rows[row].caret_xs.get(local).copied().unwrap_or_default();
    let target = if down {
        (row + 1).min(layout.rows.len().saturating_sub(1))
    } else {
        row.saturating_sub(1)
    };
    layout.rows[target].start
        + nearest_caret_boundary(&layout.rows[target].caret_xs, x).min(layout.rows[target].len)
}

fn is_jamo(ch: char) -> bool {
    (0x3130..=0x318f).contains(&(ch as u32))
}

fn pasted_field_text(field: SettingsInput, text: &str) -> String {
    if field == SettingsInput::LoginCode {
        text.trim().replace(['\n', '\r'], "")
    } else if is_multiline(field) {
        text.to_string()
    } else {
        text.replace(['\n', '\r'], " ")
    }
}

fn field_buffer(app: &mut App, field: SettingsInput) -> Option<(&mut String, &mut usize)> {
    match field {
        SettingsInput::Search => Some((&mut app.settings_scene.query, &mut app.settings_caret)),
        SettingsInput::DeviceAccountName
        | SettingsInput::DeviceAccountPassword
        | SettingsInput::DeviceAccountNickname
        | SettingsInput::DeviceAccountNewLogin
        | SettingsInput::DeviceAccountNewPassword
        | SettingsInput::DeviceAccountNewPassword2 => {
            let buffer = app.device_account.field(field)?;
            Some((buffer, &mut app.settings_caret))
        }
        SettingsInput::CwdPath => Some((&mut app.set_cwd_mode, &mut app.settings_caret)),
        SettingsInput::FileOpenCmd => Some((&mut app.set_file_open_cmd, &mut app.settings_caret)),
        SettingsInput::Shell => Some((&mut app.set_shell, &mut app.settings_caret)),
        SettingsInput::StudentName => Some((&mut app.students_name, &mut app.settings_caret)),
        SettingsInput::CharacterUserName => Some((&mut app.character_user_name_draft, &mut app.settings_caret)),
        SettingsInput::StudentPersona => Some((&mut app.students_persona, &mut app.students_caret)),
        SettingsInput::FeedbackBody => Some((&mut app.feedback_body, &mut app.feedback_caret)),
        SettingsInput::StudentRaw => Some((&mut app.students_raw.text, &mut app.students_raw.caret)),
        SettingsInput::ThemeGenKey => Some((&mut app.themegen.key_edit, &mut app.settings_caret)),
        SettingsInput::LoginCode => Some((&mut app.login_code_edit, &mut app.settings_caret)),
        SettingsInput::CustomThemeLabel => app
            .custom_theme_label_edit
            .as_mut()
            .map(|(_, buffer)| (buffer, &mut app.settings_caret)),
        SettingsInput::AccountLabel => app
            .account_label_edit
            .as_mut()
            .map(|(_, _, buffer)| (buffer, &mut app.settings_caret)),
        SettingsInput::MachineLabel | SettingsInput::MachineAddress => app
            .machine_edit
            .as_mut()
            .map(|edit| (edit.value_mut(field == SettingsInput::MachineAddress), &mut app.settings_caret)),
        SettingsInput::DeviceName => app
            .device_name_edit
            .as_mut()
            .map(|(_, buffer)| (buffer, &mut app.settings_caret)),
        SettingsInput::ThemeLabel => app
            .theme_label_edit
            .as_mut()
            .map(|(_, buffer)| (buffer, &mut app.settings_caret)),
        SettingsInput::PaletteHex(_) | SettingsInput::AccentHex | SettingsInput::StatusbarHex(_) | SettingsInput::SelectionHex(_) | SettingsInput::CursorBlinkMs => {
            Some((&mut app.set_palette_edit, &mut app.settings_caret))
        }
    }
}

struct NavigationLayout {
    columns: usize,
    viewport: Rect,
    groups: bool,
    row_height: f32,
    row_step: f32,
    content_height: f32,
}

/// 옆 목록 묶음이 시작하는 자리(`SettingsCat::NAV` 안). Rex 설정처럼 이름 머리 없이 틈으로만 가른다(2026-12-17) —
/// 「화면·에이전트·계정·기기·앱」 머리가 각 묶음의 쪽 이름과 겹쳐 읽혔다.
pub(crate) const NAV_GROUPS: [usize; 4] = [0, 2, 4, 10];
/// 묶음 사이 틈.
const NAV_GROUP_GAP: f32 = 14.0;

fn nav_groups_before(index: usize) -> usize {
    NAV_GROUPS.iter().filter(|start| **start <= index).count()
}

fn nav_groups_height(groups: usize) -> f32 {
    groups.saturating_sub(1) as f32 * NAV_GROUP_GAP
}

/// 옆 목록 아이콘 판 색. 메뉴마다 다른 색이라 이름을 읽기 전에 자리를 찾는다.
fn category_tile(cat: SettingsCat) -> theme::TileHue {
    use theme::TileHue::{Ansi, Gray, Mix};
    match cat {
        SettingsCat::Appearance => Mix(4, 5),
        SettingsCat::Terminal | SettingsCat::Shell => Ansi(2),
        SettingsCat::WindowPanes => Ansi(6),
        SettingsCat::Weather => Ansi(4),
        SettingsCat::Statusbar => Mix(4, 6),
        SettingsCat::Claude => Mix(1, 3),
        SettingsCat::Students | SettingsCat::Theme => Mix(1, 5),
        SettingsCat::Accounts => Ansi(4),
        SettingsCat::Machines => Ansi(5),
        SettingsCat::Feedback => Ansi(1),
        SettingsCat::Notifications => Ansi(3),
        SettingsCat::Shortcuts => Mix(2, 6),
        SettingsCat::General => Gray,
    }
}

fn nav_tile_radius(tile: f32) -> f32 {
    theme::radius_sm().min(tile * 0.3)
}

fn search_text(value: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    value.nfc().filter(|ch| !ch.is_whitespace()).flat_map(char::to_lowercase).collect()
}

pub(crate) fn matching_categories(query: &str) -> Vec<SettingsCat> {
    if query.trim().is_empty() { return SettingsCat::nav().to_vec(); }
    let children = if crate::lite_mode() { &[][..] } else { &SettingsCat::APPEARANCE_SECTIONS };
    let mut result: Vec<_> = SettingsCat::nav().iter().chain(children).copied()
        .filter(|cat| category_matches(*cat, query))
        .collect();
    let needle = search_text(query);
    result.sort_by_key(|cat| {
        let title = search_text(category_meta(*cat).0);
        if title == needle || cat.web_key() == needle { 0 }
        else if title.contains(&needle) || cat.web_key().starts_with(&needle) { 1 }
        else { 2 }
    });
    result
}

pub(crate) fn active_navigation_category(nav: &[SettingsCat], current: SettingsCat) -> SettingsCat {
    if nav.contains(&current) { current } else { current.navigation_parent() }
}

fn category_matches(cat: SettingsCat, query: &str) -> bool {
    let (title, _, detail) = category_meta(cat);
    let aliases = match cat {
        SettingsCat::General => "시작 로그인할 때 로그인 항목 시작 프로그램 켤 때 창 띄우기 폴더 경로 cwd 파일 열기 저장 편집 버전 업데이트 자동 받기 새 버전 앱 아이콘 Dock 메뉴 막대 general directory editor autosave version update automatic download icon menu bar login startup show window",
        SettingsCat::Terminal | SettingsCat::Shell => concat!(
            "터미널 글꼴 폰트 font 글자 크기 견본 고급 가변 굵기 합성 가짜 글자 간격 자간 줄 높이 줄간격 기울임 굵게 대체 글꼴 확장 팔레트 ANSI 테마 색 ",
            "typography line height letter spacing font style weight italic bold fallback palette text 합자 리거처 ligatures ",
            "커서 cursor 깜빡임 속도 부드러운 이동 강제 선택 글자색 바탕색 복사 모서리 반짝임 blink selection foreground background copy movement ",
            "키보드 옵션 메타 option alt meta keyboard 권한 클립보드 읽기 다른 앱 외부 링크 항상 열기 clipboard osc 52 external links trusted ssh 셸 shell",
        ),
        SettingsCat::WindowPanes => concat!(
            "창과 칸 창 칸 탭 탭 아이콘 여백 밀도 칸 머리 테두리 초점 흐림 흐리기 분할 재배치 마우스 마지막 탭 방 닫힌 칸 되살리기 탭 위치 사이드바 왼쪽 오른쪽 좌우 움직임 애니메이션 트랙패드 확대 떠 있는 창 구석 빠른 터미널 animation trackpad pinch floating quick terminal hotkey ",
            "pane padding tabs focus autobalance undo window ",
            "창 투명도 투명 불투명 블러 흐림 배경 밝기 transparency opacity blur acrylic backdrop brightness glass",
        ),
        SettingsCat::Notifications => "알림 자리 위치 시스템 알림 소리 음량 배지 독 Dock 작업표시줄 쉬는 중 휴식 OSC 9 OSC 777 일하는 중 기다림 막힘 오류 끝남 notification sound volume badge idle working blocked error done",
        SettingsCat::Shortcuts => "단축키 키 바꾸기 핫키 나누기 확대 탭 방 초점 메뉴 막대 shortcut hotkey keybinding keymap menu",
        SettingsCat::Appearance => "색과 모양 테마 theme 색상 밝기 팔레트 강조색 모서리 다크 화면 글꼴 배율 크기 대비 기기 아이콘 appearance color accent scale contrast ui font",
        SettingsCat::Statusbar => "하단 상태줄 상태바 사용량 cpu 메모리 계정 표시 statusbar usage memory",
        SettingsCat::Weather => "날씨 작업 중 표시 비 물방울 프로세스바 애니메이션 움직임 투명도 weather rain motion",
        SettingsCat::Accounts => "계정 로그인 로그아웃 비밀번호 패스워드 oauth kasa 구글 github 프로필 account login password profile",
        SettingsCat::Claude => "클로드 claude 코덱스 codex 계정 로그인 재인증 자동 전환 한도 사용량 차례 순서 기본 에이전트 소환 섞기 섞어 부르기 권한 상태줄 account login order permission summon mix",
        SettingsCat::Students | SettingsCat::Theme => "학생 캐릭터 이름 호칭 부를 이름 말투 페르소나 스프라이트 테마 character persona sprite theme",
        SettingsCat::Machines => "기기 연결 현재 이 기기 다른 기기 컴퓨터 맥미니 서버 ssh 주소 덮개 덮어 마저 잠자기 핫스팟 폰 face id 키체인 비밀 승인 열쇠 lid sleep hotspot 브라우저 기기 카사브라우저 페이지 열기 device connection machine browser phone keychain secret",
        SettingsCat::Feedback => "피드백 문의 오류 버그 문제 제안 feedback bug report",
    };
    let haystack = search_text(&format!("{title} {detail} {aliases}"));
    query.split_whitespace().all(|word| haystack.contains(&search_text(word)))
}

fn navigation_layout(area: Rect, nav_width: f32, count: usize) -> NavigationLayout {
    let (x, y, width, height) = area;
    if nav_width == 0.0 {
        let columns = if width < 340.0 { 3 } else { 4 };
        let content_height = count.div_ceil(columns) as f32 * 36.0;
        let viewport = (x + 12.0, y + 82.0, (width - 24.0).max(0.0),
            content_height.min((height * 0.28).min(144.0).max(0.0)));
        return NavigationLayout {
            columns, viewport,
            groups: false, row_height: 32.0, row_step: 36.0, content_height,
        };
    }
    let bottom = y + height - 12.0;
    let top = (y + 84.0).min(bottom);
    let viewport = (x, top, nav_width, (bottom - top).max(0.0));
    let groups_height = nav_groups_height(NAV_GROUPS.iter().filter(|start| **start < count).count());
    let groups = count as f32 * 36.0 + groups_height <= viewport.3;
    let compact_h=crate::native_controls::COMPACT_HEIGHT;
    let compact_step=if count as f32*(compact_h+4.0)>viewport.3 && count as f32*(compact_h+2.0)<=viewport.3 {compact_h+2.0}else{compact_h+4.0};
    let (row_height,row_step)=if groups || count as f32*36.0<=viewport.3 {(32.0,36.0)}else{(compact_h,compact_step)};
    NavigationLayout {
        columns: 1, viewport, groups, row_height, row_step,
        content_height: count as f32 * row_step + if groups { groups_height } else { 0.0 },
    }
}

fn navigation_row(layout: &NavigationLayout, index: usize, scroll: f32) -> Rect {
    if layout.columns > 1 {
        let width = ((layout.viewport.2 - (layout.columns - 1) as f32 * 4.0) / layout.columns as f32).max(0.0);
        return (layout.viewport.0 + (index % layout.columns) as f32 * (width + 4.0),
            layout.viewport.1 + (index / layout.columns) as f32 * layout.row_step - scroll,
            width, layout.row_height);
    }
    let group_offset = if layout.groups { nav_groups_height(nav_groups_before(index)) } else { 0.0 };
    (layout.viewport.0 + 12.0,
        layout.viewport.1 + index as f32 * layout.row_step + group_offset - scroll,
        layout.viewport.2 - 24.0, layout.row_height)
}

pub(crate) fn paint(g: &mut gpu::GpuRenderer, snapshot: &Snapshot) -> PaintOutput {
    crate::native_strings::set_language(&snapshot.language);
    begin_paint_feedback();
    if snapshot.first_run {
        let mut output = crate::native_onboarding::paint(g, &snapshot.onboarding, snapshot);
        let feedback = take_paint_feedback();
        output.multiline_layouts = feedback.multiline_layouts;
        output.preview_shell_size = feedback.preview_shell_size;
        output.dropdown_scroll_max = finish_dropdown_paint(g, snapshot, &mut output.hits, feedback.dropdown).0;
        paint_keyboard_focus(g, snapshot, &output.hits);
        return output;
    }
    let (outer_x, outer_y, outer_w, outer_h) = snapshot.area;
    let (ax, ay, aw, ah) = snapshot.area;
    let nav_w = if snapshot.appkit_shell || aw < 600.0 { 0.0 } else if aw < 760.0 { 154.0 } else { 208.0 };
    let compact = !snapshot.appkit_shell && nav_w == 0.0;
    let mut hits = Vec::new();
    let mut caret_rect = None;

    let appearance = snapshot.cat.navigation_parent() == SettingsCat::Appearance;
    // 모든 칸이 같은 판이다. 외형·날씨만 파란 판을 쓰던 때는 옆 목록을 오갈 때마다 바탕색이 바뀌었다(2026-12-01).
    let [canvas, nav_fill, body_fill] = [theme::settings_canvas(), theme::settings_nav(), theme::settings_body()];
    if snapshot.appkit_shell {
        // 본문 자리만 받아도 바탕은 창 전체에 깐다 — AppKit 사이드바 유리와 제목줄 뒤로 같은 바탕이 비친다.
        g.rect(0.0, 0.0, ax + aw, ay + ah, body_fill);
        if snapshot.appkit_body {
            let mut output = PaintOutput::blank(ah);
            for &(id, rect, clip) in &snapshot.appkit_canvases {
                // 제 자리와 폼의 보이는 칸이 겹치는 곳에만 — 넘치면 이웃 행 위에 그려졌다.
                let left = rect.0.max(clip.0);
                let top = rect.1.max(clip.1);
                let right = (rect.0 + rect.2).min(clip.0 + clip.2);
                let bottom = (rect.1 + rect.3).min(clip.1 + clip.3);
                if right <= left || bottom <= top {
                    continue;
                }
                g.push_clip(left, top, right - left, bottom - top);
                paint_canvas(g, snapshot, &mut output.hits, id, rect);
                g.pop_clip();
            }
            return output;
        }
    } else {
        g.rect(outer_x, outer_y, outer_w, outer_h, canvas);
        g.rect(ax, ay, aw, ah, body_fill);
    }
    if !compact && !snapshot.appkit_shell {
        // 옆 목록은 본문 바탕 위에 뜬 판이다 — 경계선 한 줄로 가르던 때보다 묶음 카드와 같은 말로 읽힌다.
        let panel = (ax + 6.0, ay + 6.0, nav_w - 8.0, (ah - 12.0).max(0.0));
        let radius = theme::radius_md() * 1.2;
        round_rect(g, panel.0, panel.1, panel.2, panel.3, radius, nav_fill);
        g.round_rect_stroke(panel.0, panel.1, panel.2, panel.3, radius, 1.0, theme::with_alpha(theme::border(), 90));
    }
    let navigation = (!snapshot.appkit_shell).then(|| paint_navigation(g, snapshot, &mut hits, &mut caret_rect, nav_w,
        theme::settings_layer(if compact { body_fill } else { nav_fill })));
    let _body_layer = theme::settings_layer(body_fill);

    let (content_x, content_w) = if snapshot.appkit_shell {
        shell_content_column(ax, aw, if appearance && aw >= 1240.0 { 1120.0 } else { CONTENT_MAX_W })
    } else if appearance {
        appearance_content_column(ax, aw, nav_w)
    } else {
        content_column(ax, aw, nav_w)
    };
    let mut body_top = if let Some(navigation) = navigation.as_ref().filter(|_| compact) {
        let title_y = navigation.viewport.1 + navigation.viewport.3 + 12.0;
        draw_text(g, content_x, title_y, category_title(if appearance { SettingsCat::Appearance } else { snapshot.cat }), 24.0, theme::text(), true);
        title_y + 32.0
    } else if snapshot.appkit_shell {
        // 쪽 이름은 AppKit 제목줄이 말한다.
        ay + 8.0
    } else {
        let title_y = ay + 24.0 + snapshot.titlebar;
        draw_text(g, content_x, title_y, category_title(if appearance { SettingsCat::Appearance } else { snapshot.cat }), 24.0, theme::text(), true);
        ay + HEADER_H + 14.0 + snapshot.titlebar
    };
    let input_footer = snapshot.input.is_some_and(|field| !matches!(field,
        SettingsInput::Search | SettingsInput::MachineLabel | SettingsInput::MachineAddress | SettingsInput::LoginCode | SettingsInput::AccentHex)
        && !device_account::owns(field));
    let body_bottom = ay + ah - 12.0 - if input_footer { ROW_H } else { 0.0 };
    let accent_open = snapshot.input == Some(SettingsInput::AccentHex);
    let stacked_accent = accent_open && appearance_preview::accent_column(content_w).is_none();
    let mut preview_height = appearance_preview::preview_height(ay + ah - 12.0 - body_top);
    if stacked_accent { preview_height = preview_height.min(146.0); }
    let picker_gap = if stacked_accent { 245.0 } else { 0.0 };
    let fixed_preview = appearance && body_bottom - body_top >= preview_height + 252.0 + picker_gap;
    if fixed_preview {
        g.push_clip(content_x, body_top, content_w, body_bottom - body_top);
        body_top += appearance_preview::paint(g, snapshot, &mut hits, &mut caret_rect, content_x, body_top, content_w, preview_height) + 16.0;
        g.pop_clip();
    }
    let view_h = (body_bottom - body_top).max(0.0);
    let card_pad = if compact { 8.0 } else { 12.0 };
    g.push_clip(content_x - card_pad, body_top, content_w + card_pad * 2.0, view_h);
    begin_cards(g, content_x, content_w, card_pad);
    let mut y = body_top - snapshot.scroll;
    if appearance && !fixed_preview {
        y += appearance_preview::paint(g, snapshot, &mut hits, &mut caret_rect, content_x, y, content_w, preview_height) + 16.0;
    }

    if let Some(note) = crate::lua_config::settings_note(snapshot.cat) {
        plain_hint(g, content_x, &mut y, content_w, &note);
        y += 6.0;
    }
    let mut appearance_scroll = None;
    match snapshot.cat {
        SettingsCat::General => paint_general(
            g,
            snapshot,
            &mut hits,
            &mut caret_rect,
            content_x,
            &mut y,
            content_w,
        ),
        SettingsCat::Terminal | SettingsCat::Shell => {
            paint_terminal_page(g, snapshot, &mut hits, &mut caret_rect, content_x, &mut y, content_w);
        }
        SettingsCat::WindowPanes => {
            paint_sidebar_place(g, snapshot, &mut hits, content_x, &mut y, content_w);
            paint_motion(g, snapshot, &mut hits, content_x, &mut y, content_w);
            if cfg!(any(target_os = "macos", windows)) {
                paint_window_glass(g, snapshot, &mut hits, content_x, &mut y, content_w);
            }
            paint_window_panes(g, snapshot, &mut hits, content_x, &mut y, content_w);
            paint_quick_terminal(g, snapshot, &mut hits, content_x, &mut y, content_w);
        }
        SettingsCat::Notifications => notifications::paint_notifications(g, snapshot, &mut hits, content_x, &mut y, content_w),
        SettingsCat::Shortcuts => shortcuts::paint(g, snapshot, &mut hits, content_x, &mut y, content_w),
        SettingsCat::Appearance | SettingsCat::Statusbar | SettingsCat::Weather => {
            let (x, w) = (content_x, content_w);
            let controls_top = y + snapshot.scroll - body_top;
            if snapshot.appearance_jump == Some(SettingsCat::Appearance) {
                appearance_scroll = Some(controls_top);
            }
            paint_appearance(g, snapshot, &mut hits, &mut caret_rect, x, &mut y, w);
            if disclosure(g, snapshot, &mut hits, x, &mut y, w, "appearance-palette", "팔레트·세부 색") {
                paint_appearance_palette(g, snapshot, &mut hits, x, &mut y, w);
            }
            if !crate::lite_mode() {
                let weather_top = y;
                appearance_section(g, x, &mut y, SettingsCat::Weather);
                paint_weather(g, snapshot, &mut hits, x, &mut y, w);
                let statusbar_top = y;
                appearance_section(g, x, &mut y, SettingsCat::Statusbar);
                paint_statusbar(g, snapshot, &mut hits, &mut caret_rect, x, &mut y, w);
                appearance_scroll = match snapshot.appearance_jump {
                    Some(SettingsCat::Weather) => Some(weather_top + snapshot.scroll - body_top),
                    Some(SettingsCat::Statusbar) => Some(statusbar_top + snapshot.scroll - body_top),
                    _ => appearance_scroll,
                };
            }
            paint_appearance_details(g, snapshot, &mut hits, &mut caret_rect, x, &mut y, w);
        }
        SettingsCat::Claude => paint_claude(
            g,
            snapshot,
            &mut hits,
            &mut caret_rect,
            content_x,
            &mut y,
            content_w,
        ),
        SettingsCat::Accounts => paint_accounts(
            g,
            snapshot,
            &mut hits,
            &mut caret_rect,
            content_x,
            &mut y,
            content_w,
        ),
        SettingsCat::Machines => devices::paint(
            g,
            snapshot,
            &mut hits,
            &mut caret_rect,
            content_x,
            &mut y,
            content_w,
        ),
        SettingsCat::Theme => paint_themes(
            g,
            snapshot,
            &mut hits,
            &mut caret_rect,
            content_x,
            &mut y,
            content_w,
        ),
        SettingsCat::Students => paint_students(
            g,
            snapshot,
            &mut hits,
            &mut caret_rect,
            content_x,
            &mut y,
            content_w,
        ),
        SettingsCat::Feedback => paint_feedback(
            g,
            snapshot,
            &mut hits,
            &mut caret_rect,
            content_x,
            &mut y,
            content_w,
        ),
    }
    end_cards(g);
    g.pop_clip();
    const BODY_END_PAD: f32 = 18.0;
    let content_h = (y + snapshot.scroll - body_top + BODY_END_PAD).max(view_h);
    if input_footer {
        let by = ay + ah - ROW_H;
        g.rect(content_x, by - 4.0, content_w, 1.0, theme::border());
        let actions=[("취소",Target::CancelInput,false),("완료",Target::FinishInput,true)];
        let reserved=actions.iter().map(|(label,_,primary)|crate::native_controls::button_width(g,&crate::native_strings::text(label),CTL_H,*primary)).sum::<f32>()+24.0;
        let hint=fit(g,"편집 중 · Esc 취소",(content_w-reserved).max(0.0),11.0,false);
        let m=g.chrome_text_metrics(&hint,11.0,false);let(_,hint_y)=m.centered_origin((content_x,by,content_w,CTL_H),g.scale());
        draw_text(g,content_x,hint_y,&hint,11.0,theme::text_dim(),false);
        button_row(g,snapshot,&mut hits,(content_x,by,content_w,0.0),&actions,crate::native_layout::Align::End);

    }
    // 스크롤바는 **스크롤되는 영역**의 오른쪽에 붙어야 한다. 글자가 앉는
    // `content_*` 를 그대로 주면 그 좌우 여백만큼 안으로 들어와, 막대가 패널
    // 가장자리에서 58px 떨어진 허공에 뜬다(2026-09-05 지적 「스크롤바가 왜 저기
    // 있어 영역설정이 잘못된듯」 · 실측 패널끝 1100 · 막대 1042). 뷰포트는 좌측
    // nav 오른쪽부터 패널 끝까지다.
    let scroll_x = ax + nav_w + if compact {0.0} else {NAV_GAP};
    let scroll_w = (ax + aw - scroll_x).max(0.0);
    paint_scroll_affordance(
        g,
        scroll_x,
        body_top,
        scroll_w,
        view_h,
        content_h,
        snapshot.scroll,
        BODY_END_PAD,
        theme::bg(),
    );

    let mut feedback = take_paint_feedback();
    let (dropdown_scroll_max, panel) = finish_dropdown_paint(g, snapshot, &mut hits, feedback.dropdown);
    if let (Some(preview), Some((x, y, w, h))) = (&mut feedback.weather_preview, panel) {
        preview.popup = Some([x, y, w, h]);
    }
    paint_keyboard_focus(g, snapshot, &hits);
    PaintOutput {
        hits,
        dropdown_scroll_max,
        content_h,
        view_h,
        caret_rect,
        multiline_layouts: feedback.multiline_layouts,
        motion_preview_visible: feedback.motion_preview_visible,
        weather_preview: feedback.weather_preview,
        appearance_scroll,
        preview_shell_size: feedback.preview_shell_size,
    }
}

/// 옆 목록 — 「설정」 머리, 검색 칸, 묶음과 쪽 줄. 맥 AppKit 껍데기에서는 사이드바가 대신한다.
fn paint_navigation(
    g: &mut gpu::GpuRenderer,
    snapshot: &Snapshot,
    hits: &mut Vec<Hit>,
    caret_rect: &mut Option<Rect>,
    nav_w: f32,
    _layer: theme::SettingsLayer,
) -> NavigationLayout {
    let (ax, ay, aw, ah) = snapshot.area;
    let compact = nav_w == 0.0;
    draw_text(g, ax + 20.0, ay + snapshot.titlebar + 18.0, "설정", 13.0, theme::text(), true);
    let search = (ax + 12.0, ay + snapshot.titlebar + 44.0, if compact { aw - 24.0 } else { nav_w - 24.0 }, CTL_H);
    let search_width = search.2 - if snapshot.query.is_empty() { 0.0 } else { CTL_H + 4.0 };
    text_field(g, snapshot, hits, caret_rect, search.0, search.1, search_width, "",
        &snapshot.query, SettingsInput::Search, snapshot.settings_caret, false);
    if !snapshot.query.is_empty() {
        mini_icon_button(g, snapshot, hits, (search.0 + search.2 - CTL_H, search.1, CTL_H, CTL_H),
            "x", "검색 지우기", Target::ClearSearch);
    }
    let nav = matching_categories(&snapshot.query);
    let mut navigation = navigation_layout((ax, ay + snapshot.titlebar, aw, ah - snapshot.titlebar), nav_w, nav.len().max(1));
    if !snapshot.query.trim().is_empty() {
        navigation.groups = false;
        navigation.content_height = nav.len().div_ceil(navigation.columns) as f32 * navigation.row_step;
    }
    let navigation_max = (navigation.content_height - navigation.viewport.3).max(0.0);
    let navigation_scroll = snapshot.navigation_scroll.clamp(0.0, navigation_max);
    register(hits, Target::NavigationScroll(navigation_max.ceil() as u32), navigation.viewport, HitCursor::Arrow);
    g.push_clip(navigation.viewport.0, navigation.viewport.1, navigation.viewport.2, navigation.viewport.3);
    let active = active_navigation_category(&nav, snapshot.cat);
    for (index, &cat) in nav.iter().enumerate() {
        let rect = navigation_row(&navigation, index, navigation_scroll);
        let (mut label, icon, _) = category_meta(cat);
        if compact {
            label = match cat {
                SettingsCat::Statusbar => "하단바",
                SettingsCat::Claude => "코딩",
                SettingsCat::General => "일반",
                SettingsCat::Machines => "기기",
                _ => label,
            };
        }
        let selected = cat == active;
        let hover = contains(navigation.viewport, snapshot.cursor) && contains(rect, snapshot.cursor);
        // 색은 아이콘 판이 말하고, 고른 줄은 무채색 판과 굵은 글자로만 가른다 — 강조색 테까지 두르면
        // 색 판 옆에서 두 색이 다퉜다.
        if selected || hover {
            round_rect(g, rect.0, rect.1, rect.2, rect.3, theme::radius_md(),
                if selected { theme::surface_active() } else { theme::surface_hover() });
        }
        let tile = (rect.3 - 10.0).clamp(16.0, 22.0);
        let tile_x = rect.0 + 6.0;
        let tile_y = rect.1 + (rect.3 - tile) / 2.0;
        round_rect(g, tile_x, tile_y, tile, tile, nav_tile_radius(tile), theme::settings_tile(category_tile(cat)));
        let glyph = (tile * 0.64).round();
        g.queue_icon(icon, tile_x + (tile - glyph) / 2.0, tile_y + (tile - glyph) / 2.0, glyph, [255, 255, 255, 255]);
        let label_x = tile_x + tile + 9.0;
        let label = fit(g, label, (rect.0 + rect.2 - label_x - 8.0).max(0.0), 12.0, selected);
        draw_text(
            g,
            label_x,
            rect.1 + (rect.3 - 12.0) / 2.0 - 1.0,
            &label,
            12.0,
            if selected {
                theme::text()
            } else {
                theme::text_dim()
            },
            selected,
        );
        register_clipped(g, hits, Target::Category(cat), rect, HitCursor::Pointer);
        g.hover_pointer |= hover;
    }
    if nav.is_empty() {
        let message = fit(g, "검색 결과 없음", (navigation.viewport.2 - 24.0).max(0.0), 11.0, false);
        draw_text(g, ax + 20.0, navigation.viewport.1 + 8.0, &message, 11.0, theme::text_dim(), false);
    }
    g.pop_clip();
    paint_scroll_affordance(g, navigation.viewport.0, navigation.viewport.1,
        navigation.viewport.2, navigation.viewport.3, navigation.content_height, navigation_scroll,
        (navigation.row_step - navigation.row_height).max(0.0), theme::bg());

    navigation
}

fn paint_keyboard_focus(g: &mut gpu::GpuRenderer, snapshot: &Snapshot, hits: &[Hit]) {
    if let Some(target) = snapshot.keyboard_focus.as_ref() {
        if let Some(hit) = keyboard_hits(hits).into_iter().find(|hit| same_keyboard_target(&hit.target, target)
            || (snapshot.keyboard_anchor == Some(hit.layout_rect) && same_stepper_target(&hit.target, target))) {
            crate::native_controls::focus_ring(g, hit.rect);
        }
    }
}

/// 아래 흐림 띠의 높이.
pub(crate) const SCROLL_FADE_H: f32 = 22.0;

/// 아래로 `remaining` 만큼 더 굴릴 수 있을 때 흐림을 까나. 남은 것이 끝 여백뿐이면 안 깐다.
fn fade_hides_content(remaining: f32, end_pad: f32) -> bool {
    remaining > end_pad.max(1.0)
}

/// 스크롤 막대와 「아래에 더 있다」 흐림. `end_pad` 는 내용 끝에 덧붙인 빈 여백이다 — 남은 거리가 그 이하면
/// 마지막 줄이 다 보이므로 흐림을 깔지 않는다. 여백까지 세던 때는 다 보이는 「알아 둘 키」 부제를 띠가
/// 반쯤 덮었다(2026-12-16). `fill` 은 그 영역 바탕이다 — 창 바탕으로 칠하면 패널 위에 다른 색 띠가 뜬다.
pub(crate) fn paint_scroll_affordance(
    g: &mut gpu::GpuRenderer,
    x: f32,
    y: f32,
    w: f32,
    view_h: f32,
    content_h: f32,
    scroll: f32,
    end_pad: f32,
    fill: [u8; 4],
) {
    let max_scroll = (content_h - view_h).max(0.0);
    if max_scroll <= 1.0 || view_h <= 1.0 {
        return;
    }
    let track_x = x + w - 6.0;
    g.rect(
        track_x,
        y,
        4.0,
        view_h,
        theme::with_alpha(theme::border(), 90),
    );
    let thumb_h = (view_h * view_h / content_h).clamp(28.0, view_h);
    let thumb_y = y + (view_h - thumb_h) * (scroll / max_scroll).clamp(0.0, 1.0);
    round_rect(
        g,
        track_x,
        thumb_y,
        4.0,
        thumb_h,
        2.0,
        theme::text_dim(),
    );
    if fade_hides_content(max_scroll - scroll, end_pad) {
        g.rect(
            x,
            y + view_h - SCROLL_FADE_H,
            w,
            SCROLL_FADE_H,
            theme::with_alpha(fill, 210),
        );
        g.queue_icon(
            "chevron-down",
            x + w - 20.0,
            y + view_h - 19.0,
            13.0,
            theme::text_dim(),
        );
    }
}

fn paint_general(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    *y += 6.0;
    general::updates(g, s, hits, x, y, w);
    general::startup(g, s, hits, x, y, w);
    general::app_icon(g, s, hits, x, y, w);
    *y += 8.0;
    section_title(g, x, *y, "언어와 파일", "");
    *y += 54.0;
    choice_row(
        g,
        s,
        hits,
        x,
        y,
        w,
        "언어",
        &[
            ("한국어", s.language == "ko", SettingsAction::UiLanguage("ko")),
            ("English", s.language == "en", SettingsAction::UiLanguage("en")),
        ],
    );
    choice_row(
        g,
        s,
        hits,
        x,
        y,
        w,
        "새 방의 시작 폴더",
        &[
            (
                "마지막 위치",
                s.cwd_mode == "last",
                SettingsAction::CwdMode("last"),
            ),
            ("홈", s.cwd_mode == "home", SettingsAction::CwdMode("home")),
            (
                "직접 지정",
                s.cwd_mode != "last" && s.cwd_mode != "home",
                SettingsAction::CwdMode("custom"),
            ),
        ],
    );
    if s.cwd_mode != "last" && s.cwd_mode != "home" {
        text_field(
            g,
            s,
            hits,
            caret,
            x,
            *y,
            w,
            "시작 폴더",
            &s.cwd_mode,
            SettingsInput::CwdPath,
            s.settings_caret,
            false,
        );
        *y += ROW_H;
    }
    choice_row(
        g,
        s,
        hits,
        x,
        y,
        w,
        "파일을 여는 곳",
        &[
            (
                "kasaterm",
                s.file_open_mode == "builtin",
                SettingsAction::FileOpenMode("builtin"),
            ),
            (
                "앱",
                matches!(s.file_open_mode.as_str(), "app" | "system"),
                SettingsAction::FileOpenMode("app"),
            ),
            (
                "터미널",
                s.file_open_mode == "terminal",
                SettingsAction::FileOpenMode("terminal"),
            ),
        ],
    );
    if matches!(s.file_open_mode.as_str(), "app" | "system") {
        let mut choices: Vec<_> = s
            .open_apps
            .iter()
            .map(|(name, short)| {
                (
                    short.clone(),
                    s.file_open_app == *name,
                    SettingsAction::FileOpenApp(name.clone()),
                )
            })
            .collect();
        choices.push((
            "기본 앱".to_string(),
            s.file_open_app.is_empty(),
            SettingsAction::FileOpenApp(String::new()),
        ));
        choice_row(g, s, hits, x, y, w, "파일을 여는 앱", &choices);
    }
    if s.file_open_mode == "terminal" {
        text_field(
            g,
            s,
            hits,
            caret,
            x,
            *y,
            w,
            "편집기 명령",
            &s.file_open_cmd,
            SettingsInput::FileOpenCmd,
            s.settings_caret,
            false,
        );
        *y += ROW_H;
    }
    toggle_row(
        g,
        s,
        hits,
        x,
        y,
        w,
        "파일 트리 기본으로 열기",
        s.file_tree_default,
        SettingsAction::ToggleFileTree,
    );

    *y += 12.0;
    section_title(
        g,
        x,
        *y,
        "편집과 스크롤",
        "자주 바꾸지 않는 입력 감각만 모았습니다",
    );
    *y += 54.0;
    let autosave = [(0, "끔"), (1000, "1초"), (3000, "3초"), (10000, "10초")];
    let autosave_label = autosave.iter().find(|(ms, _)| *ms == s.autosave_ms)
        .map(|(_, label)| (*label).to_owned())
        .unwrap_or_else(|| format!("{}ms", s.autosave_ms));
    ordered_stepper_row(g, s, hits, x, y, w, "편집기 자동 저장", &autosave_label, s.autosave_ms,
        autosave.into_iter().map(|(ms, _)| (ms, SettingsAction::AutosaveDelay(ms))));
    range_row(g, s, hits, x, y, w, "휠 스크롤 속도", RangeSetting::WheelSpeed,
        (s.wheel_gain * 100.0).round() as u32);
    toggle_row(g, s, hits, x, y, w, "부드러운 스크롤", s.terminal_prefs.smooth_scroll,
        SettingsAction::TerminalToggle("smooth_scroll", !s.terminal_prefs.smooth_scroll));
}

fn shell_dropdown(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    let cells = [
        ("시스템 기본", s.shell.is_empty(), SettingsAction::ShellPreset(String::new())),
        ("zsh", s.shell == "/bin/zsh", SettingsAction::ShellPreset("/bin/zsh".into())),
        ("bash", s.shell == "/bin/bash", SettingsAction::ShellPreset("/bin/bash".into())),
    ];
    choice_row_with_id(g, s, hits, x, y, w, "기본 셸", DropdownId::Choice("기본 셸"), "직접 지정", &cells);
}

fn appearance_section(g: &mut gpu::GpuRenderer, x: f32, y: &mut f32, section: SettingsCat) {
    let (title, icon, _) = category_meta(section);
    *y += 10.0;
    let tile = 22.0;
    round_rect(g, x, *y + 11.0, tile, tile, nav_tile_radius(tile), theme::settings_tile(category_tile(section)));
    g.queue_icon(icon, x + 4.0, *y + 15.0, 14.0, [255, 255, 255, 255]);
    draw_text(g, x + 32.0, *y + 14.0, title, 14.0, theme::text(), true);
    *y += 44.0;
    open_card(g, Some(*y));
}

fn paint_appearance(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    paint_palette_editor(g, s, hits, caret, x, y, w);
    *y += appearance_preview::paint_accents(g, s, hits, x, *y, w, true);
    if !crate::lite_mode() {
        let shapes: Vec<_> = theme::SHAPE_PRESETS.iter().map(|(key, label, _)|
            (preset_label(label), s.shape == *key, SettingsAction::Shape(key))).collect();
        seg_row(g, s, hits, x, y, w, "모서리 형태", &shapes);
    }
}

fn paint_sidebar_place(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    section_title(g, x, *y, "사이드바", "");
    *y += 54.0;
    choice_row(g, s, hits, x, y, w, "사이드바 위치", &[
        ("왼쪽", !s.tabs_on_top && !s.sidebar_right, SettingsAction::TabPosition("side")),
        ("오른쪽", !s.tabs_on_top && s.sidebar_right, SettingsAction::TabPosition("right")),
        ("위에 탭으로", s.tabs_on_top, SettingsAction::TabPosition("top")),
    ]);
    let sizes: Vec<_> = crate::pane_options::SidebarText::CHOICES.iter().map(|(item, _, label)| {
        (*label, *item == s.pane_options.sidebar_text, SettingsAction::PaneOption(crate::pane_options::Change::SidebarText(*item)))
    }).collect();
    choice_row(g, s, hits, x, y, w, "사이드바 글자 크기", &sizes);
    let (by_room, idle) = (s.pane_options.activity_by_room, s.pane_options.activity_idle);
    choice_row(g, s, hits, x, y, w, "활동 보기 묶기", &[
        ("급한 순", !by_room, SettingsAction::PaneOption(crate::pane_options::Change::ActivityByRoom(false))),
        ("방별", by_room, SettingsAction::PaneOption(crate::pane_options::Change::ActivityByRoom(true))),
    ]);
    toggle_row(g, s, hits, x, y, w, "활동에 쉬는 칸도 넣기", idle, SettingsAction::PaneOption(crate::pane_options::Change::ActivityIdle(!idle)));
    *y += 12.0;
}

fn paint_motion(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    use crate::pane_options::{Change, Spot};
    let p = s.pane_options;
    let change = SettingsAction::PaneOption;
    section_title(g, x, *y, "움직임과 트랙패드", "");
    *y += 54.0;
    choice_row(g, s, hits, x, y, w, "움직임",
        &crate::motion::Style::CHOICES.map(|(item, _, label)| (label, item == p.motion, change(Change::Motion(item)))));
    toggle_row(g, s, hits, x, y, w, "벌리고 오므려 글자 크기 바꾸기", p.pinch_zoom, change(Change::PinchZoom(!p.pinch_zoom)));
    choice_row(g, s, hits, x, y, w, "접은 창이 설 구석",
        &Spot::CORNERS.map(|(item, _, label)| (label, item == p.float_corner, change(Change::FloatCorner(item)))));
    *y += 12.0;
}

/// 어디서나 듣는 키는 맥에만 있어 여기서는 자리와 크기만 고른다(여닫기는 「단축키」의 「빠른 터미널」).
fn paint_quick_terminal(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    use crate::pane_options::{Change, QuickEdge, QuickScreen};
    let p = s.pane_options;
    let change = SettingsAction::PaneOption;
    let sizes = [30, 45, 60, 80, 100].map(|n| (format!("{n}%"), n));
    section_title(g, x, *y, "빠른 터미널", "");
    *y += 54.0;
    choice_row(g, s, hits, x, y, w, "붙일 곳",
        &QuickEdge::CHOICES.map(|(item, _, label)| (label, item == p.quick_edge, change(Change::QuickEdge(item)))));
    choice_row(g, s, hits, x, y, w, "띄울 화면",
        &QuickScreen::CHOICES.map(|(item, _, label)| (label, item == p.quick_screen, change(Change::QuickScreen(item)))));
    choice_row(g, s, hits, x, y, w, "너비",
        &sizes.clone().map(|(label, n)| (label, n == p.quick_width, change(Change::QuickWidth(n)))));
    choice_row(g, s, hits, x, y, w, "높이",
        &sizes.map(|(label, n)| (label, n == p.quick_height, change(Change::QuickHeight(n)))));
    let clear = if p.quick_transparency == 0 { "창 설정대로".to_string() } else { format!("{}%", p.quick_transparency) };
    ordered_stepper_row(g, s, hits, x, y, w, "이 창만의 투명도", &clear, p.quick_transparency,
        (0..=100).step_by(10).map(|n| (n, change(Change::QuickTransparency(n)))));
    toggle_row(g, s, hits, x, y, w, "다른 창을 누르면 숨기기", p.quick_hide_on_blur, change(Change::QuickHideOnBlur(!p.quick_hide_on_blur)));
    *y += 12.0;
}

fn paint_window_glass(
    g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32,
) {
    section_title(g, x, *y, "창 투명도", "");
    *y += 54.0;
    range_row(g, s, hits, x, y, w, "바탕 투명도", RangeSetting::WindowTransparency,
        u32::from(s.window_glass.transparency));
    if cfg!(windows) {
        toggle_row(g, s, hits, x, y, w, "배경 흐림", s.window_glass.blur > 0,
            SettingsAction::WindowBlur(if s.window_glass.blur == 0 { 50 } else { 0 }));
    } else {
        range_row(g, s, hits, x, y, w, "배경 흐림", RangeSetting::WindowBlur,
            u32::from(s.window_glass.blur));
    }
    range_row(g, s, hits, x, y, w, "배경 밝기", RangeSetting::WindowBrightness,
        u32::from(s.window_glass.brightness));
    toggle_row(g, s, hits, x, y, w, "비활성일 때 불투명", s.window_glass.opaque_inactive,
        SettingsAction::ToggleOpaqueInactive);
    if cfg!(windows) {
        plain_hint(g, x, y, w, "0%와 다른 값 사이를 오가면 앱을 다시 열어야 적용돼요");
    }
}

fn paint_appearance_palette(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    *y += 16.0;
    // 팔레트 방식을 바꾸는 설정은 프리셋을 고르기 전에 둔다.
    let follow = s.theme == "system";
    let fixed = if theme::system_theme_key() == "light" { &s.system_light } else { &s.system_dark };
    toggle_row_hint(
        g,
        s,
        hits,
        x,
        y,
        w,
        "시스템 따라가기",
        "시스템이 밝은 화면·어두운 화면으로 바뀌면 팔레트도 따라 바뀌어요",
        follow,
        SettingsAction::ThemeMode(if follow { fixed.clone() } else { "system".to_string() }),
    );
    if follow {
        for (light, label, current) in [
            (true, "밝은 화면", &s.system_light),
            (false, "어두운 화면", &s.system_dark),
        ] {
            let value = s.palettes.iter().find(|palette| &palette.key == current)
                .map_or(current.as_str(), |palette| palette.label.as_str());
            dropdown_row(g, s, hits, x, y, w, label, value, DropdownId::SystemPalette(light));
        }
        plain_hint(g, x, y, w, "아래에서 팔레트를 직접 고르면 시스템 따라가기가 꺼져요.");
    }
    row_label(g, x, y, "팔레트");
    *y += appearance_preview::paint_palette_strip(g, s, hits, x, *y, w);
    if !follow && !appearance_preview::FEATURED_PALETTES.contains(&s.theme.as_str()) {
        if let Some(current) = s.palettes.iter().find(|palette| palette.key == s.theme) {
            plain_hint(g, x, y, w, &format!("현재 · {}", current.label));
        }
    }
    if disclosure(g, s, hits, x, y, w, "other-palettes", "다른 팔레트") {
        let choices = s.palettes.iter()
            .filter(|palette| palette.key != "system"
                && !appearance_preview::FEATURED_PALETTES.contains(&palette.key.as_str()))
            .map(|palette| (palette.label.clone(), s.theme == palette.key,
                SettingsAction::ThemeMode(palette.key.clone()))).collect();
        chips_owned(g, s, hits, x, y, w, choices);
    }
    let mut actions=vec![("현재 색으로 복제",Target::Setting(SettingsAction::StartCustomTheme),false)];
    actions.push(("테마 파일 가져오기",Target::Setting(SettingsAction::ImportTheme),false));
    if !s.custom_active.is_empty(){actions.push(("색 초기화",Target::Setting(SettingsAction::ResetCustomTheme),false));}
    *y+=button_row(g,s,hits,(x,*y,w,0.0),&actions,crate::native_layout::Align::Start)+12.0;
    if disclosure(g, s, hits, x, y, w, "palette-advanced", "세부 색 · 기본색과 ANSI") {
        paint_palette_slots(g, s, hits, x, y, w);
        typography::paint_colors(g, s, hits, x, y, w);
    }
}

fn paint_appearance_details(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    *y += 12.0;
    if !disclosure(g, s, hits, x, y, w, "appearance", "기기 아이콘·대비·화면 글꼴") {
        return;
    }
    if !s.custom_active.is_empty() {
        let label = s
            .custom_themes
            .iter()
            .find(|custom| custom.slug == s.custom_active)
            .map(|custom| custom.label.as_str())
            .unwrap_or(s.custom_active.as_str());
        let edit_value = s
            .custom_theme_label_edit
            .as_ref()
            .filter(|(slug, _)| slug == &s.custom_active)
            .map(|(_, value)| value.as_str())
            .unwrap_or(label);
        text_field(
            g,
            s,
            hits,
            caret,
            x,
            *y,
            (w - 100.0).max(120.0),
            "내 팔레트 이름",
            edit_value,
            SettingsInput::CustomThemeLabel,
            s.settings_caret,
            false,
        );
        button(
            g,
            s,
            hits,
            (x + w - 92.0, *y + 18.0, 92.0, CTL_H),
            "팔레트 삭제",
            Target::Setting(SettingsAction::DeleteCustomTheme(s.custom_active.clone())),
            false,
        );
        *y += 58.0;
    }
    paint_device_icons(g, s, hits, x, y, w);
    // lite 는 색까지만 — 형태·글자·배율·탭 위치는 본판의 일이다.
    if crate::lite_mode() {
        return;
    }
    let contrasts = theme::CONTRAST_PRESETS;
    let contrast_label = contrasts.iter().find(|(_, value)| *value == s.min_contrast)
        .map(|(label, _)| preset_label(label).to_owned())
        .unwrap_or_else(|| format!("{}:1", s.min_contrast));
    ordered_stepper_row(g, s, hits, x, y, w, "최소 대비", &contrast_label, s.min_contrast,
        contrasts.iter().map(|(label, value)| (*value, SettingsAction::MinContrast(label))));

    *y += 12.0;
    section_title(g, x, *y, "화면 글자와 배율", "");
    *y += 54.0;
    // 크롬 글꼴. 터미널 격자와 별개다 — 격자는 고정폭이어야 하지만 탭·설정·상태줄은
    // 산세리프가 더 잘 읽힌다. 바로 먹고 재시작이 필요 없다.
    dropdown_row(
        g,
        s,
        hits,
        x,
        y,
        w,
        "화면 글꼴",
        &ui_font_label(&s.ui_font),
        DropdownId::UiFont,
    );
    stepper_row(
        g,
        s,
        hits,
        x,
        y,
        w,
        "화면 배율",
        &format!("{:.0}%", s.ui_zoom * 100.0),
        SettingsAction::UiZoomDelta(-1),
        SettingsAction::UiZoomDelta(1),
    );
    *y += 10.0;
    button(
        g,
        s,
        hits,
        (x, *y, 130.0, CTL_H),
        "배율 1:1로 되돌리기",
        Target::Setting(SettingsAction::ResetScale),
        false,
    );
    *y += CTL_H + 10.0;

}

/// 「터미널」 쪽 — 격자 글꼴·글자, 커서, 선택, 키, 권한, 셸. Rex 의 Terminal 쪽처럼 칸 안 글자와
/// 입력에 닿는 것을 한 쪽에 모았다(2026-12-16). 셸·키보드·권한은 「앱 일반」에 있었다.
fn paint_terminal_page(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    // 터미널 글꼴은 설치 폴더의 얼굴 이백여 개를 칩으로 깔아 세 화면을 차지했다(2026-10-07).
    // 선택 상자 하나와 크기 하나로 줄인다.
    section_title(g, x, *y, "글자", "");
    *y += 54.0;
    let (_, terminal_font) = s.onboarding.terminal_fonts();
    dropdown_row(g, s, hits, x, y, w, "터미널 글꼴", terminal_font.unwrap_or("시스템 기본"), DropdownId::TerminalFont);
    stepper_row(
        g,
        s,
        hits,
        x,
        y,
        w,
        "터미널 글자 크기",
        &format!("{:.0}px", s.font_size),
        SettingsAction::FontSizeDelta(-1),
        SettingsAction::FontSizeDelta(1),
    );
    terminal_font_specimen(g, x, y, w, s.font_size);
    typography::paint(g, s, hits, x, y, w);
    *y += 12.0;
    paint_cursor(g, s, hits, caret, x, y, w);
    paint_terminal_selection(g, s, hits, caret, x, y, w);
    #[cfg(target_os = "macos")]
    {
        *y += 12.0;
        section_title(g, x, *y, "키보드", "");
        *y += 54.0;
        let choices = terminal_preferences::OptionAsAlt::CHOICES.map(|(choice, _, label)| {
            (label, s.terminal_prefs.option_as_alt == choice, SettingsAction::OptionAsAlt(choice))
        });
        choice_row_with_id(g, s, hits, x, y, w, "Option 키를 Alt로", DropdownId::Choice("option-as-alt"),
            "안 함", &choices);
    }
    notifications::paint_terminal_permissions(g, s, hits, x, y, w);
    *y += 12.0;
    section_title(g, x, *y, "셸", "");
    *y += 54.0;
    if cfg!(target_os = "windows") {
        crate::native_onboarding::paint_platform(g, &s.onboarding, hits, x, y, w);
    } else {
        shell_dropdown(g, s, hits, x, y, w);
    }
    let known = matches!(s.shell.as_str(), "" | "/bin/zsh" | "/bin/bash") || s.onboarding.shell_is_preset(&s.shell);
    text_field(
        g,
        s,
        hits,
        caret,
        x,
        *y,
        w,
        "직접 경로",
        if known { "" } else { &s.shell },
        SettingsInput::Shell,
        s.settings_caret,
        false,
    );
    *y += ROW_H;
    plain_hint(g, x, y, w, "옵션도 같이 적을 수 있어요. 예: /bin/zsh -f");
}

fn paint_window_panes(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    use crate::pane_options::{Change, FocusColor, Header, LastTab, PaneOptions};

    let p = s.pane_options;
    let change = SettingsAction::PaneOption;
    *y += 12.0;
    section_title(g, x, *y, "칸 모양", "");
    *y += 54.0;
    let density = [
        ("편안", PaneOptions::COMFORTABLE),
        ("촘촘", PaneOptions::COMPACT),
    ].map(|(label, (px, py))| (label, (p.padding_x, p.padding_y) == (px, py), change(Change::Density(px, py))));
    choice_row(g, s, hits, x, y, w, "칸 밀도", &density);
    for (label, value, action) in [
        ("칸 가로 여백", p.padding_x, Change::PaddingX as fn(u8) -> Change),
        ("칸 세로 여백", p.padding_y, Change::PaddingY),
    ] {
        ordered_stepper_row(g, s, hits, x, y, w, label, &format!("{value}px"), value,
            (0..=PaneOptions::MAX_PADDING).map(|n| (n, change(action(n)))));
    }
    let fills = crate::pane_fill::Fill::CHOICES.map(|(item, _, label)| (label, item == p.padding_fill, change(Change::PaddingFill(item))));
    choice_row(g, s, hits, x, y, w, "여백에 프로그램 색 잇기", &fills);
    if p.padding_fill != crate::pane_fill::Fill::Off {
        toggle_row(g, s, hits, x, y, w, "칸 머리까지 잇기", p.padding_fill_header, change(Change::PaddingFillHeader(!p.padding_fill_header)));
    }
    let header = Header::current();
    let headers = Header::CHOICES.map(|(item, _, label)| (label, item == header, SettingsAction::PaneHeader(item)));
    choice_row(g, s, hits, x, y, w, "칸 머리", &headers);
    toggle_row(g, s, hits, x, y, w, "초점 칸 테두리", p.highlight, change(Change::Highlight(!p.highlight)));
    if p.highlight {
        let colors = FocusColor::CHOICES.map(|(item, _, label)| (label, item == p.focus_color, change(Change::FocusColor(item))));
        choice_row(g, s, hits, x, y, w, "테두리 색", &colors);
        if p.focus_color == FocusColor::Palette {
            let colors: Vec<_> = (0..16).map(|index| {
                (format!("ANSI {index}"), p.focus_palette_index == index, change(Change::FocusPaletteIndex(index)))
            }).collect();
            choice_row(g, s, hits, x, y, w, "ANSI 색", &colors);
        }
        ordered_stepper_row(g, s, hits, x, y, w, "테두리 진하기", &format!("{}%", p.focus_opacity), p.focus_opacity,
            (0..=100).step_by(10).map(|n| (n, change(Change::FocusOpacity(n)))));
    }
    ordered_stepper_row(g, s, hits, x, y, w, "초점 없는 칸 글자 흐리기", &format!("{}%", p.inactive_dim), p.inactive_dim,
        (0..=100).step_by(10).map(|n| (n, change(Change::InactiveDim(n)))));
    ordered_stepper_row(g, s, hits, x, y, w, "초점 없는 칸 바탕 흐리기", &format!("{}%", p.inactive_surface), p.inactive_surface,
        (0..=100).step_by(10).map(|n| (n, change(Change::InactiveSurface(n)))));
    *y += 12.0;
    section_title(g, x, *y, "나누기와 초점", "");
    *y += 54.0;
    toggle_row(g, s, hits, x, y, w, "칸 자동 배치", p.autobalance, change(Change::Autobalance(!p.autobalance)));
    toggle_row(g, s, hits, x, y, w, "마우스를 따라 초점 이동", p.focus_follows_mouse,
        change(Change::FocusFollowsMouse(!p.focus_follows_mouse)));
    let last_tab = LastTab::CHOICES.map(|(item, _, label)| (label, item == p.last_tab, change(Change::LastTab(item))));
    choice_row(g, s, hits, x, y, w, "마지막 탭을 닫을 때", &last_tab);
    ordered_stepper_row(g, s, hits, x, y, w, "닫은 칸 다시 열 수 있는 시간", &format!("{}초", p.close_grace), p.close_grace,
        [0, 1, 2, 5, 10, 15, 30, 60, 120, PaneOptions::MAX_GRACE].into_iter().map(|n| (n, change(Change::CloseGrace(n)))));
    *y += 12.0;
    section_title(g, x, *y, "탭", "");
    *y += 54.0;
    ordered_stepper_row(g, s, hits, x, y, w, "탭에 보일 아이콘", &icon_count(p.tab_icons), p.tab_icons,
        (0..=PaneOptions::MAX_TAB_ICONS).map(|n| (n, change(Change::TabIcons(n)))));
    let colors = crate::pane_options::IconColor::CHOICES
        .map(|(item, _, label)| (label, item == p.tab_icon_color, change(Change::TabIconColor(item))));
    choice_row(g, s, hits, x, y, w, "탭 아이콘에 색 사용", &colors);
    toggle_row(g, s, hits, x, y, w, "탭 줄을 가득 채우기", p.tabs_fill, change(Change::TabsFill(!p.tabs_fill)));
    toggle_row(g, s, hits, x, y, w, "프로그램과 폴더로 이름 짓기", p.generated_titles, change(Change::GeneratedTitles(!p.generated_titles)));
    close_card(g);
}

fn icon_count(n: u8) -> String {
    if n == 0 { "없음".into() } else { format!("{n}개") }
}

fn paint_statusbar(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    stepper_row(
        g,
        s,
        hits,
        x,
        y,
        w,
        "앱 하단바 높이",
        &format!("{:.0}px", s.status_h),
        SettingsAction::StatusBarH((s.status_h - 2.0).max(socket::STATUS_H_MIN) as u32),
        SettingsAction::StatusBarH((s.status_h + 2.0).min(socket::STATUS_H_MAX) as u32),
    );
    section_title(
        g,
        x,
        *y,
        "표시 항목",
        "체크는 보이기, 화살표는 순서, 색 칸은 항목의 강조색입니다",
    );
    *y += 54.0;
    for (index, id) in s.statusbar_order.iter().enumerate() {
        statusbar_widget_row(g, s, hits, caret, x, y, w, id, index);
    }

    *y += 12.0;
    section_title(
        g,
        x,
        *y,
        "사용량에 보일 정보",
        "서비스 이름은 유지하고 필요한 수치만 각각 고릅니다",
    );
    *y += 54.0;
    for (provider, title) in [("claude", "Claude"), ("codex", "Codex")] {
        let selected = s.statusbar_usage_fields.get(provider);
        let count = selected.map_or(0, Vec::len);
        if disclosure(g, s, hits, x, y, w, provider, &format!("{title} · {count}")) {
            for (field, label) in [
                ("account", "계정 별명"), ("email", "이메일"), ("session", "5시간"),
                ("weekly", "7일"), ("model", "모델별 한도"),
            ] {
                let on = selected.is_some_and(|values| values.iter().any(|value| value == field));
                toggle_row(g, s, hits, x, y, w, label, on,
                    SettingsAction::ToggleStatusbarUsageField(provider.to_string(), field.to_string()));
            }
        }
    }

    *y += 12.0;
    section_title(g, x, *y, "구분선과 기본값", "");
    *y += 54.0;
    toggle_row_hint(
        g,
        s,
        hits,
        x,
        y,
        w,
        "묶음 사이 구분선",
        "계정·작업 정보·기기 상태 묶음 사이에 얇은 선을 넣어요",
        s.statusbar_separators,
        SettingsAction::ToggleStatusbarSeparators,
    );
    *y += 12.0;
    button(
        g,
        s,
        hits,
        (x, *y, 132.0, CTL_H),
        "기본값으로",
        Target::Setting(SettingsAction::ResetStatusbar),
        false,
    );
    *y += CTL_H + 14.0;
}

fn statusbar_widget_label(id: &str) -> &'static str {
    match id {
        "claude" => "Claude 사용량",
        "codex" => "Codex 사용량",
        "ports" => "열린 포트",
        "clipboard" => "클립보드",
        "notes" => "캐릭터 쪽지",
        "resources" => "기기 상태",
        "sleep" => "덮어도 마저 하기",
        "tunnel" => "모바일 연결",
        "devices" => "기기 · 업데이트",
        "schedules" => "예약",
        _ => "알 수 없는 항목",
    }
}

fn statusbar_item_color(s: &Snapshot, id: &str) -> [u8; 4] {
    s.statusbar_colors
        .get(id)
        .and_then(|value| theme::parse_hex(value))
        .map(|rgb| [rgb[0], rgb[1], rgb[2], 255])
        .unwrap_or_else(theme::text_dim)
}

fn statusbar_widget_row(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
    id: &str,
    index: usize,
) {
    let rect = (x, *y, w, 70.0);
    stroke_round(g, rect, theme::radius_md(), theme::border());
    let visible = !s.statusbar_hidden.contains(id);
    let check = (rect.0 + 10.0, rect.1 + 9.0, 28.0, 28.0);
    g.queue_icon(
        if visible { "square-check" } else { "square" },
        check.0 + 5.0,
        check.1 + 5.0,
        17.0,
        if visible {
            theme::accent()
        } else {
            theme::text_mute()
        },
    );
    register_clipped(
        g,
        hits,
        Target::Setting(SettingsAction::ToggleStatusbarItem(id.to_string())),
        (rect.0 + 6.0, rect.1 + 5.0, (rect.2 - 86.0).max(38.0), 36.0),
        HitCursor::Pointer,
    );
    g.hover_pointer |= contains(
        (
            rect.0 + 6.0,
            rect.1 + 5.0,
            (rect.2 - 86.0).max(38.0),
            36.0,
        ),
        s.cursor,
    );
    let label = fit(g, statusbar_widget_label(id), (rect.2 - 124.0).max(34.0), 12.0, visible);
    draw_text(
        g,
        rect.0 + 43.0,
        rect.1 + 17.0,
        &label,
        12.0,
        if visible {
            theme::text()
        } else {
            theme::text_mute()
        },
        visible,
    );
    let up = (rect.0 + rect.2 - 68.0, rect.1 + 8.0, 28.0, 28.0);
    let down = (rect.0 + rect.2 - 36.0, rect.1 + 8.0, 28.0, 28.0);
    let can_up = index > 0
        && crate::statusbar_config::group(&s.statusbar_order[index - 1])
            == crate::statusbar_config::group(id);
    let can_down = index + 1 < s.statusbar_order.len()
        && crate::statusbar_config::group(&s.statusbar_order[index + 1])
            == crate::statusbar_config::group(id);
    move_button(g, s, hits, up, SettingsAction::MoveStatusbarItem(id.to_string(), -1), can_up, "arrow-up");
    move_button(g, s, hits, down, SettingsAction::MoveStatusbarItem(id.to_string(), 1), can_down, "arrow-down");

    let Some(id) = crate::statusbar_config::WIDGETS.iter().copied().find(|key| *key == id) else { return; };
    let field = SettingsInput::StatusbarHex(id);
    let color = statusbar_item_color(s, id);
    circle_rect(g, x + 12.0, *y + 46.0, 16.0, color);
    let color_w = (w - 134.0).clamp(50.0, 160.0);
    let label = if s.statusbar_colors.contains_key(id) { "색 고르기" } else { "기본색 사용 중" };
    button(g, s, hits, (x + 38.0, *y + 40.0, color_w, CTL_H),
        &label, Target::Setting(SettingsAction::FocusColor(field)), s.input == Some(field));
    button(g, s, hits, (x + 46.0 + color_w, *y + 40.0, 76.0, CTL_H), "기본색",
        Target::Setting(SettingsAction::SetStatusbarColor(id.to_string(), String::new())), false);
    *y += rect.3 + 7.0;
    if s.input == Some(field) {
        *y += paint_color_picker(g, s, hits, caret, x, *y, w, field,
            statusbar_widget_label(id), &s.palette_edit,
            s.eyedropper.then_some(SettingsAction::ColorEyedropper(field)));
    }
}

#[allow(clippy::too_many_arguments)]
/// 차례를 한 칸 옮기는 화살표. 끝에 닿은 쪽은 흐리게만 그리고 누를 수 없다.
fn move_button(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    rect: Rect,
    action: SettingsAction,
    enabled: bool,
    icon: &str,
) {
    let hover = enabled && contains(rect, s.cursor);
    if hover {
        round_rect(
            g,
            rect.0,
            rect.1,
            rect.2,
            rect.3,
            theme::radius_sm(),
            theme::surface_active(),
        );
    }
    g.queue_icon(
        icon,
        rect.0 + 7.0,
        rect.1 + 7.0,
        14.0,
        if enabled {
            theme::text_dim()
        } else {
            theme::with_alpha(theme::text_mute(), 80)
        },
    );
    if enabled {
        g.icon_tip(rect, crate::icon_tooltip::Tip::name(if icon == "arrow-up" { "위로 이동" } else { "아래로 이동" }));
        register_clipped(
            g,
            hits,
            Target::Setting(action),
            rect,
            HitCursor::Pointer,
        );
        g.hover_pointer |= hover;
    }
}

fn paint_palette_editor(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    let selected = match s.input {
        Some(SettingsInput::PaletteHex(index)) if index < s.palette_hex.len() => index,
        _ => return,
    };
    let slot_label = theme::palette_slot_label(selected);
    *y += paint_color_picker(
        g,
        s,
        hits,
        caret,
        x,
        *y,
        w,
        SettingsInput::PaletteHex(selected),
        &slot_label,
        &s.palette_edit,
        s.eyedropper.then(|| SettingsAction::ColorEyedropper(SettingsInput::PaletteHex(selected))),
    );
}

fn paint_palette_slots(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>,
    x: f32, y: &mut f32, w: f32) {
    let cols = ((w + 8.0) / 138.0).floor().max(1.0) as usize;
    let slot_w = (w - (cols - 1) as f32 * 8.0) / cols as f32;
    let selected = match s.input { Some(SettingsInput::PaletteHex(index)) => Some(index), _ => None };
    for (index, hex) in s.palette_hex.iter().enumerate() {
        let rect = (
            x + (index % cols) as f32 * (slot_w + 8.0),
            *y + (index / cols) as f32 * (CTL_H + 8.0), slot_w, CTL_H,
        );
        let color = theme::parse_hex(hex).map(|rgb| [rgb[0], rgb[1], rgb[2], 255]).unwrap_or(theme::bg());
        let swatch = (rect.0 + 5.0, rect.1 + 5.0, 16.0, 16.0);
        round_rect(
            g, swatch.0, swatch.1, swatch.2, swatch.3, 8.0, color,
        );
        stroke_round(g, swatch, 8.0, theme::edge_on(color));
        let hot = contains(rect, s.cursor);
        stroke_round(
            g, rect, crate::native_controls::capsule_radius(rect),
            if selected == Some(index) { theme::accent() } else if hot { theme::text_dim() } else { theme::border() },
        );
        let label = fit(g, &theme::palette_slot_label(index), (slot_w - 32.0).max(0.0), 10.5, false);
        draw_text(g, rect.0 + 27.0, rect.1 + 7.0, &label, 10.5, theme::text(), false);
        g.hover_pointer |= hot;
        register_clipped(
            g,
            hits,
            Target::Setting(SettingsAction::FocusPaletteHex(index)),
            rect,
            HitCursor::Pointer,
        );
    }
    let rows = s.palette_hex.len().min(theme::SURFACE_PALETTE_START).div_ceil(cols);
    *y += rows as f32 * (CTL_H + 8.0) + 8.0;
}

#[derive(Clone, Copy, Debug)]
struct ColorPickerLayout { sv: Rect, hue: Rect, preview: Rect, eyedropper: Rect, height: f32 }

fn color_picker_layout(x: f32, y: f32, w: f32) -> ColorPickerLayout {
    let stacked = w < 440.0;
    let wheel_w = if stacked { w } else { (w * 0.6).min(320.0) };
    let sv = (x, y, wheel_w, 144.0);
    let hue = (x, y + 156.0, wheel_w, 18.0);
    let preview = if stacked { (x, y + 190.0, 56.0, 48.0) }
        else { (x + wheel_w + 16.0, y, w - wheel_w - 16.0, 96.0) };
    let eyedropper = if stacked { (x + 68.0, preview.1 + 16.0, w - 68.0, CTL_H) }
        else { (preview.0, preview.1 + preview.3 + 12.0, preview.2, CTL_H) };
    ColorPickerLayout { sv, hue, preview, eyedropper, height: if stacked { 250.0 } else { 186.0 } }
}

fn accent_picker_layout(x: f32, y: f32, w: f32, has_eyedropper: bool) -> ColorPickerLayout {
    ColorPickerLayout {
        sv: (x, y + 20.0, w, 90.0),
        hue: (x, y + 120.0, w, 16.0),
        preview: (x, y + 151.0, 20.0, 20.0),
        eyedropper: (x, y + 180.0, w.min(152.0), CTL_H),
        height: if has_eyedropper { 180.0 + CTL_H } else { 182.0 },
    }
}

fn color_values_disclosure(field: SettingsInput) -> &'static str {
    match field {
        SettingsInput::AccentHex => "color-values-accent",
        SettingsInput::StatusbarHex(_) => "color-values-statusbar",
        SettingsInput::SelectionHex(_) => "color-values-selection",
        _ => "color-values-palette",
    }
}

// 같은 색 편집기를 써야 강조색·영역색·상태줄에서 익힌 손놀림과 취소가 유지된다.
#[allow(clippy::too_many_arguments)]
fn paint_color_picker(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: f32,
    w: f32,
    field: SettingsInput,
    slot_label: &str,
    value: &str,
    eyedropper: Option<SettingsAction>,
) -> f32 {
    let (hue, sat, val) = if s.input == Some(field) { s.picker_hsv } else {
        crate::settings::rgb_to_hsv(theme::parse_hex(value).unwrap_or([0, 0, 0]))
    };
    let accent = field == SettingsInput::AccentHex;
    let layout = if accent {
        accent_picker_layout(x, y, w, eyedropper.is_some())
    } else {
        color_picker_layout(x, y, w)
    };
    if accent {
        let label = fit(g, "밝기와 채도", layout.sv.2.max(0.0), 11.0, false);
        draw_text(g, x, y, &label, 11.0, theme::text_dim(), false);
    }
    let sv = layout.sv;
    g.color_picker(sv, hue, false, 18.0);
    stroke_round(g, sv, 18.0, theme::lerp(theme::bg(), theme::text(), 0.29));
    let marker_x = sv.0 + sat * sv.2;
    let marker_y = sv.1 + (1.0 - val) * sv.3;
    if accent && sv.2 >= 12.0 {
        let marker = (marker_x.clamp(sv.0 + 6.0, sv.0 + sv.2 - 6.0) - 6.0, marker_y.clamp(sv.1 + 6.0, sv.1 + sv.3 - 6.0) - 6.0, 12.0, 12.0);
        stroke_round(g, marker, 6.0, [255, 255, 255, 255]);
        let inner = (marker.0 + 1.0, marker.1 + 1.0, 10.0, 10.0);
        stroke_round(g, inner, 5.0, [22, 22, 22, 255]);
    } else {
        stroke_rect(g, (marker_x - 4.0, marker_y - 4.0, 8.0, 8.0), [255, 255, 255, 255]);
    }
    register_clipped(
        g,
        hits,
        Target::Setting(SettingsAction::PickerSV(field)),
        sv,
        HitCursor::Pointer,
    );

    let hue_rect = layout.hue;
    g.color_picker(hue_rect, hue, true, hue_rect.3 * 0.5);
    let hue_x = hue_rect.0 + (hue / 360.0) * hue_rect.2;
    if accent && hue_rect.2 >= 14.0 {
        let marker_x = hue_x.clamp(hue_rect.0 + 7.0, hue_rect.0 + hue_rect.2 - 7.0) - 7.0;
        let [r, green, b] = hsv_rgb(hue, 1.0, 1.0);
        circle_rect(g, marker_x, hue_rect.1, 14.0, [r, green, b, 255]);
        stroke_round(g, (marker_x, hue_rect.1, 14.0, 14.0), 7.0, [255, 255, 255, 255]);
    } else {
        g.rect(hue_x - 1.0, hue_rect.1 - 2.0, 2.0, hue_rect.3 + 4.0, [255, 255, 255, 255]);
    }
    register_clipped(
        g,
        hits,
        Target::Setting(SettingsAction::PickerHue(field)),
        hue_rect,
        HitCursor::Pointer,
    );
    let rgb = hsv_rgb(hue, sat, val);
    let color = [rgb[0], rgb[1], rgb[2], 255];
    let preview = layout.preview;
    if accent {
        for (index, (sample, label)) in [
            (s.accent_before.unwrap_or_else(theme::accent), "현재"),
            (color, "미리보기"),
        ].into_iter().enumerate() {
            let at = preview.0 + index as f32 * layout.sv.2.min(240.0) * 0.5;
            round_rect(g, at, preview.1, 20.0, 20.0, 10.0, sample);
            stroke_round(g, (at, preview.1, 20.0, 20.0), 10.0, theme::edge_on(sample));
            draw_text(g, at + 27.0, preview.1 + 4.0, label, 11.0, theme::text_dim(), false);
        }
    } else {
        round_rect(g, preview.0, preview.1, preview.2, preview.3, crate::native_controls::capsule_radius(preview), color);
        g.round_rect_stroke(preview.0, preview.1, preview.2, preview.3, crate::native_controls::capsule_radius(preview), 1.0, theme::border());
        if preview.2 > 100.0 {
            let label = fit(g, slot_label, preview.2 - 16.0, 12.0, true);
            g.centered_chrome_text(preview, &label, gpu::DrawOpts {
                font_size: 12.0, color: theme::foreground_on(color), bold: true, italic: false,
            });
        } else {
            draw_text(g, layout.eyedropper.0, preview.1 - 3.0, "선택한 색", 11.0, theme::text_dim(), false);
        }
    }
    if let Some(action) = eyedropper {
        button(g, s, hits, layout.eyedropper, "화면에서 색 집기", Target::Setting(action), false);
    }
    let mut bottom = y + layout.height;
    if disclosure(g, s, hits, x, &mut bottom, w, color_values_disclosure(field), "색 값 직접 입력") {
        text_field(g, s, hits, caret, x, bottom, w.min(260.0), "HEX", value, field, s.settings_caret, false);
        bottom += 20.0 + CTL_H + 8.0;
        if s.input == Some(field) && theme::parse_hex(value).is_none() {
            plain_hint(g, x, &mut bottom, w, "#RRGGBB 형식으로 입력해 주세요. 예: #3a7bd5");
        }
    }
    if accent {
        bottom += button_row(g, s, hits, (x, bottom, w, 0.0),
            &[("취소", Target::CancelInput, false), ("적용", Target::FinishInput, true)],
            crate::native_layout::Align::End);
    }
    bottom - y
}

fn paint_device_icons(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    section_title(g, x, *y, "기기 아이콘", "기기마다 종류를 고르거나 SVG 그림을 가져옵니다");
    *y += 54.0;
    for row in s.device_icons.iter() {
        let name = crate::render::pane_identity::device_name(&row.label);
        let name = if row.local { format!("{name} · 이 기기") } else { name };
        let cells: Vec<_> = crate::device_icons::PRESETS.iter().map(|(key, label)| (
            *label, row.choice == *key,
            SettingsAction::DeviceIcon(row.label.clone(), key.to_string()),
        )).collect();
        g.queue_icon(&row.icon, x, *y + (ROW_H - theme::ICON_SIZE) / 2.0, theme::ICON_SIZE, theme::text());
        let inset = theme::ICON_SIZE + 6.0;
        choice_row_with_id(g, s, hits, x + inset, y, (w - inset).max(0.0), &name, DropdownId::DeviceIcon(row.label.clone()),
            "사용자 SVG", &cells);
        let import_label = if row.choice == "custom" { "SVG 바꾸기" } else { "SVG 가져오기" };
        button(g, s, hits, (x, *y, 110.0, CTL_H), import_label,
            Target::Setting(SettingsAction::ImportDeviceIcon(row.label.clone())), row.choice == "custom");
        button(g, s, hits, (x + 116.0, *y, 64.0, CTL_H), "초기화",
            Target::Setting(SettingsAction::DeviceIcon(row.label.clone(), "auto".into())), false);
        *y += ROW_H;
        g.rect(x, *y - 1.0, w, 1.0, theme::with_alpha(theme::border(), 140));
    }
    if s.device_icons.is_empty() {
        draw_text(g, x, *y, "연결된 기기가 있으면 여기에 보여요", 10.5, theme::text_dim(), false);
        *y += ROW_H;
    }
}


fn hsv_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [
        ((r + m) * 255.0).round() as u8,
        ((g + m) * 255.0).round() as u8,
        ((b + m) * 255.0).round() as u8,
    ]
}

/// 「외형」 페이지의 커서 절. 목업 IA(셸+커서→터미널)대로 「모양」에서 여기로
/// 옮겼다 — 커서는 색·글꼴이 아니라 pane 안 동작이라 셸 옆이 맞다.
fn paint_cursor(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    section_title(
        g,
        x,
        *y,
        "커서",
        "",
    );
    *y += 54.0;
    cursor_shape_grid(
        g,
        s,
        hits,
        x,
        y,
        w,
        &[
            (cursor::CursorShape::Block, "블록"),
            (cursor::CursorShape::Bar, "세로 막대"),
            (cursor::CursorShape::Underline, "밑줄"),
        ],
    );
    let everyday = [
        cursor::CursorShape::Block,
        cursor::CursorShape::Bar,
        cursor::CursorShape::Underline,
    ];
    if !everyday.contains(&s.cursor_shape) {
        *y += 8.0;
        draw_text(
            g,
            x + 2.0,
            *y,
            "예전에 고른 모양",
            11.5,
            theme::text_dim(),
            true,
        );
        *y += 24.0;
        cursor_shape_grid(
            g,
            s,
            hits,
            x,
            y,
            w,
            &[(s.cursor_shape, cursor_shape_label(s.cursor_shape))],
        );
    }
    *y += 8.0;
    // 고른 열 밑에만 미리보기를 두면 선택을 바꿀 때 카드가 좌우로 뛰고, 좁은
    // 화면에서는 다음 섹션과 한 묶음처럼 붙는다. 한 줄 전체를 고정해 결과와
    // 선택지를 시각적으로 갈라 둔다.
    paint_cursor_preview(g, s, (x, *y, w, CURSOR_PREVIEW_H));
    *y += 84.0;
    if s.cursor_shape == cursor::CursorShape::Block {
        draw_text(
            g,
            x + 2.0,
            *y + 10.0,
            "블록은 셀 전체를 채워 굵기를 쓰지 않아요",
            11.5,
            theme::text_mute(),
            false,
        );
        *y += 42.0;
    } else {
        range_row(g, s, hits, x, y, w, "선 굵기", RangeSetting::CursorWidth,
            s.cursor_thickness.round() as u32);
    }
    let prefs = s.terminal_prefs;
    let speeds = terminal_preferences::BLINK_SPEEDS.map(|(key, label, _)| {
        (label, prefs.blink_speed == key, SettingsAction::CursorBlinkSpeed(key))
    });
    choice_row_with_id(g, s, hits, x, y, w, "깜빡임 속도", DropdownId::Choice("cursor-blink"),
        "보통", &speeds);
    if prefs.blink_speed == "custom" {
        let saved = prefs.blink_interval.to_string();
        let value = if s.input == Some(SettingsInput::CursorBlinkMs) { &s.palette_edit } else { &saved };
        text_field(g, s, hits, caret, x, *y, w, "깜빡임 간격 (ms)", value,
            SettingsInput::CursorBlinkMs, s.settings_caret, false);
        *y += ROW_H;
    }
    for (key, label, on) in [
        ("cursor_rounded", "커서 모서리 둥글게", prefs.cursor_rounded),
        ("cursor_force_style", "고른 커서 모양 항상 쓰기", prefs.cursor_force_style),
        ("cursor_smooth_movement", "커서 부드럽게 이동", prefs.cursor_smooth),
    ] {
        toggle_row(g, s, hits, x, y, w, label, on, SettingsAction::TerminalToggle(key, !on));
    }
    let effects = terminal_preferences::CURSOR_EFFECTS.map(|(effect, key, label)| {
        (label, prefs.cursor_effect == effect, SettingsAction::CursorEffect(key))
    });
    choice_row(g, s, hits, x, y, w, "커서 효과", &effects);
    choice_row(
        g,
        s,
        hits,
        x,
        y,
        w,
        "마우스 포인터",
        &[
            (
                "화살표",
                s.mouse_cursor != "ibeam",
                SettingsAction::MouseCursor("arrow"),
            ),
            (
                "글자 입력",
                s.mouse_cursor == "ibeam",
                SettingsAction::MouseCursor("ibeam"),
            ),
        ],
    );
    *y += 8.0;
}

const CURSOR_PREVIEW_H: f32 = 68.0;

/// 고른 커서가 실제 깜빡임 시계대로 켜졌다 꺼지는 견본 — wgpu 설정과 맥 폼의 wgpu 자리(`Canvas("cursor-preview")`)가 같이 쓴다.
fn paint_cursor_preview(g: &mut gpu::GpuRenderer, s: &Snapshot, preview: Rect) {
    stroke_round(g, preview, theme::radius_md(), theme::border());
    draw_text(
        g,
        preview.0 + 12.0,
        preview.1 + 10.0,
        "실제 깜빡임",
        10.5,
        theme::text_dim(),
        false,
    );
    let selected = cursor_shape_label(s.cursor_shape);
    draw_text(
        g,
        preview.0 + 12.0,
        preview.1 + 35.0,
        selected,
        12.0,
        theme::text(),
        true,
    );
    if s.cursor_preview_on {
        cursor_sample(
            g,
            s.cursor_shape,
            preview.0 + preview.2 - 55.0,
            preview.1 + 18.0,
            s.cursor_thickness,
            false,
            s.terminal_prefs.cursor_rounded,
            s.cursor_color,
        );
    }
}

fn parse_cursor_blink_ms(value: &str) -> Option<u32> {
    value.trim().parse().ok().filter(|ms| terminal_preferences::BLINK_INTERVAL.contains(ms))
}

fn paint_terminal_selection(
    g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, caret: &mut Option<Rect>,
    x: f32, y: &mut f32, w: f32,
) {
    use terminal_preferences::SelectionColor;
    *y += 12.0;
    section_title(g, x, *y, "텍스트 선택", "");
    *y += 54.0;
    let prefs = s.terminal_prefs;
    let style = prefs.selection_style();
    for (color, label, swatch) in [
        (SelectionColor::Foreground, "선택 글자색", style.foreground.unwrap_or_else(crate::cells::default_fg)),
        (SelectionColor::Background, "선택 바탕색", style.background),
    ] {
        let field = SettingsInput::SelectionHex(color);
        let saved = prefs.selection_color(color);
        let control_w = (w * 0.48).min(220.0);
        let row = flat_row(g, x, *y, w, label, "", (w - control_w - 26.0).max(0.0));
        let control = (x + w - control_w, row.1 + (row.3 - CTL_H) * 0.5, control_w, CTL_H);
        let half = (control_w - 6.0) / 2.0;
        button(g, s, hits, (control.0, control.1, half, CTL_H), "팔레트 기본",
            Target::Setting(SettingsAction::SelectionColor(color, None)), saved.is_none());
        button(g, s, hits, (control.0 + half + 6.0, control.1, half, CTL_H), "색 고르기",
            Target::Setting(SettingsAction::FocusColor(field)), saved.is_some() || s.input == Some(field));
        if w - control_w >= 120.0 {
            circle_rect(g, control.0 - 16.0, control.1 + 11.0, 10.0, swatch);
        }
        *y += ROW_H;
        if s.input == Some(field) {
            *y += paint_color_picker(g, s, hits, caret, x, *y, w, field, label, &s.palette_edit,
                s.eyedropper.then_some(SettingsAction::ColorEyedropper(field)));
        }
    }
    for (key, label, on) in [
        ("selection_rounded", "선택 모서리 둥글게", prefs.selection_rounded),
        ("copy_on_selection", "선택하면 바로 복사", prefs.copy_on_selection),
        ("copy_flash", "복사할 때 반짝이기", prefs.copy_flash),
    ] {
        toggle_row(g, s, hits, x, y, w, label, on, SettingsAction::TerminalToggle(key, !on));
    }
}

fn disclosure(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
    id: &'static str,
    label: &str,
) -> bool {
    let expanded = s.disclosures.contains(id);
    let rect = (x, *y, w, ROW_H);
    flat_row(g, x, *y, w, label, "", w - 40.0);
    g.queue_icon(if expanded { "chevron-down" } else { "chevron-right" }, x + w - 22.0, *y + 13.0, 14.0, theme::text_dim());
    register_clipped(g, hits, Target::Disclosure(id), rect, HitCursor::Pointer);
    g.hover_pointer |= contains(rect, s.cursor);
    *y += ROW_H;
    expanded
}

pub(crate) fn paint_setup_section(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
    section: u8,
) {
    match section {
        0 => {
            toggle_row(g, s, hits, x, y, w, "캐릭터 외형", theme::character_appearance(), SettingsAction::ToggleCharacterAppearance);
            toggle_row(g, s, hits, x, y, w, "캐릭터 페르소나", s.claude_persona, SettingsAction::ToggleClaudePersona);
            plain_hint(g, x, y, w, "외형은 바로 바뀌고, 페르소나(말투)는 새로 시작하는 에이전트부터 적용돼요.");
            if s.first_run {
                paint_theme_picker(g, s, hits, x, y, w);
            } else {
                // 같은 고르기가 「캐릭터 테마」 페이지 카드로 또 있어 칩 줄을 걷었다(2026-10-07 승인).
                // 지금 테마만 보이고 바꾸는 길은 「테마 관리」 하나다.
                let current = s.themes.iter().find(|row| row.id == s.character_theme)
                    .map_or("기본 캐릭터", |row| row.label.as_str());
                let rect = flat_row(g, x, *y, w, "캐릭터 테마", current, w - 112.0);
                button(
                    g,
                    s,
                    hits,
                    (rect.0 + rect.2 - 92.0 - crate::native_controls::CONTROL_PADDING_X, rect.1 + (ROW_H - CTL_H) / 2.0, 92.0, CTL_H),
                    "테마 관리",
                    Target::Category(SettingsCat::Theme),
                    false,
                );
                *y += ROW_H;
            }
        }
        1 => {
            paint_featured_palettes(g, s, hits, x, y, w);
            paint_theme_choices(g, s, hits, x, y, w);
        }
        2 => {
            choice_row(g, s, hits, x, y, w, "기본 에이전트", &[
                ("Claude Code", s.preferred_agent == "claude", SettingsAction::PreferredAgent("claude")),
                ("Codex", s.preferred_agent == "codex", SettingsAction::PreferredAgent("codex")),
            ]);
            toggle_row_hint(g, s, hits, x, y, w, "소환할 때 섞어 부르기",
                "여유 있는 계정이 있으면 지금 덜 쓰는 에이전트를 불러요. 같으면 기본 에이전트를 불러요.",
                s.summon_mix, SettingsAction::SummonMix(!s.summon_mix));
            row_label(g, x, y, "새 작업의 권한");
            for (i, (provider, label)) in [("claude", "Claude Code"), ("codex", "Codex")].iter().enumerate() {
                let cells: Vec<_> = [("기존 설정", "default"), ("작업 폴더", "workspace"), ("제한 없음", "unrestricted")].iter().map(|(label, mode)|
                    (*label, s.agent_permissions[i] == *mode, SettingsAction::AgentPermission(provider, mode))).collect();
                choice_row_with_id(g, s, hits, x, y, w, label, DropdownId::Choice(provider), "기존 설정", &cells);
            }
            plain_hint(g, x, y, w, "「작업 폴더」는 폴더 안 편집을 허용하고, 「제한 없음」은 승인을 묻지 않아요.");
            section_title(g, x, *y, "에이전트 상태줄", "");
            *y += 54.0;
            toggle_row(g, s, hits, x, y, w, "상태줄 직접 설정", s.agent_statusline_customized, SettingsAction::AgentStatuslineCustom(!s.agent_statusline_customized));
            if !s.agent_statusline_customized {
                return;
            }
            row_label(g, x, y, "미리보기");
            let preview = agent_statusline_preview(s.agent_statusline);
            flat_row(g, x, *y, w, &preview, "", w);
            *y += ROW_H;
            for (i, (field, label)) in [("model", "모델 이름"), ("usage", "컨텍스트 사용량"), ("cwd", "작업 폴더")].iter().enumerate() {
                toggle_row(g, s, hits, x, y, w, label, s.agent_statusline[i], SettingsAction::AgentStatusline(field, !s.agent_statusline[i]));
            }
            plain_hint(g, x, y, w, "Claude는 다음 표시부터, Codex는 새 작업부터 적용돼요.");
        }
        3 => {
            if cfg!(target_os = "windows") {
                crate::native_onboarding::paint_platform(g, &s.onboarding, hits, x, y, w);
            } else {
                shell_dropdown(g, s, hits, x, y, w);
            }
            stepper_row(g, s, hits, x, y, w, "터미널 글자 크기", &format!("{:.0}px", s.font_size), SettingsAction::FontSizeDelta(-1), SettingsAction::FontSizeDelta(1));
            choice_row(g, s, hits, x, y, w, "커서 모양", &[
                ("블록", s.cursor_shape == cursor::CursorShape::Block, SettingsAction::CursorShape(cursor::CursorShape::Block)),
                ("세로 막대", s.cursor_shape == cursor::CursorShape::Bar, SettingsAction::CursorShape(cursor::CursorShape::Bar)),
                ("밑줄", s.cursor_shape == cursor::CursorShape::Underline, SettingsAction::CursorShape(cursor::CursorShape::Underline)),
            ]);
        }
        _ => {}
    }
}

/// 「색상 테마」 이름표와 대표 팔레트 넷.
pub(crate) fn paint_featured_palettes(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    row_label(g, x, y, "팔레트");
    *y += appearance_preview::paint_palette_strip(g, s, hits, x, *y, w);
}

/// 대표 넷 밖의 팔레트와 모서리 형태.
pub(crate) fn paint_theme_choices(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    let choices: Vec<_> = s.palettes.iter()
        .filter(|palette| !appearance_preview::FEATURED_PALETTES.contains(&palette.key.as_str()))
        .map(|palette| (palette.label.as_str(), s.theme == palette.key,
            SettingsAction::ThemeMode(palette.key.clone()))).collect();
    choice_row(g, s, hits, x, y, w, "다른 팔레트", &choices);
    if !crate::lite_mode() {
        let shapes: Vec<_> = theme::SHAPE_PRESETS.iter().map(|(key, label, _)|
            (preset_label(label), s.shape == *key, SettingsAction::Shape(key))).collect();
        choice_row(g, s, hits, x, y, w, "모서리 형태", &shapes);
    }
}

/// 설정과 같은 둥근 강조색 견본(색 고르기 판 없이).
pub(crate) fn paint_accent_swatches(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    *y += appearance_preview::paint_accents(g, s, hits, x, *y, w, false);
}

fn plain_hint(g: &mut gpu::GpuRenderer, x: f32, y: &mut f32, w: f32, message: &str) {
    let lines = wrap_words(g, message, w, 10.5);
    if lines.is_empty() {
        *y += 26.0;
        return;
    }
    for line in lines {
        draw_text(g, x, *y + 6.0, &line, 10.5, theme::text_dim(), false);
        *y += 18.0;
    }
    *y += 8.0;
}

fn agent_statusline_preview(fields: [bool; 3]) -> String {
    let labels = ["Claude Sonnet", "사용량 24%", "~/project"];
    let parts: Vec<_> = labels.into_iter().zip(fields).filter_map(|(label, enabled)| enabled.then_some(label)).collect();
    if parts.is_empty() { "선택한 항목 없음".into() } else { parts.join("  ·  ") }
}

/// 코딩 에이전트 칸. Claude·Codex 로그인과 한도 자동 전환을 둔다 — 「계정」 페이지에 KASA 계정과
/// 함께 있어 둘이 헷갈렸다(2026-11-16). 계정 줄의 위아래 화살표가 쓰는 차례다.
fn paint_claude(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    account_group(g, s, hits, caret, x, y, w, AccountProvider::Claude);
    *y += 22.0;
    account_group(g, s, hits, caret, x, y, w, AccountProvider::Codex);
    *y += 22.0;
    autoswitch_rows(g, s, hits, x, y, w);
    *y += 18.0;
    section_title(g, x, *y, "에이전트 기본값", "새로 띄우는 Claude와 Codex 작업에 적용됩니다");
    *y += 54.0;
    paint_setup_section(g, s, hits, x, y, w, 2);
    *y += 18.0;
    section_title(g, x, *y, "재시작 때 다시 켤 프로그램", "");
    *y += 54.0;
    paint_program_resume(g, s, hits, x, y, w);
}

/// 에이전트 밖의 프로그램을 재시작 뒤 같은 칸에서 다시 켜는 규칙. 사람 권한으로 저절로 도는 명령이라 모두 꺼진 채
/// 시작한다. 에이전트(claude·codex·agy)는 위 계정·기본값 길로 늘 이어지므로 여기 없다(docs/program-resume.md).
fn paint_program_resume(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    use crate::program_resume::Kind;
    for kind in Kind::ALL {
        let rule = s.program_resume.get(kind);
        let mut hint = kind.hint().to_string();
        if !rule.dirs.is_empty() {
            hint.push_str(&format!(" · 폴더 {}", rule.dirs.join(", ")));
        }
        if !rule.drop.is_empty() {
            hint.push_str(&format!(" · 빼는 플래그 {}", rule.drop.join(" ")));
        }
        toggle_row_hint(g, s, hits, x, y, w, kind.label(), &hint, rule.on, SettingsAction::ProgramResume(kind));
    }
    plain_hint(
        g,
        x,
        y,
        w,
        "켠 것만 앱을 다시 켠 뒤 같은 칸에서 다시 실행해요. 폴더 제한과 뺄 플래그는 settings.json의 program_resume에 적어요.",
    );
}

/// 계정 칸. KASA 계정과 로그인 방법이다. 코딩 에이전트 로그인은 「코딩 에이전트」, Face ID 로 허락할 폰은
/// 「연결 기기」, 비밀번호·북마크·탭 동기화는 카사브라우저 설정 「동기화」에 있다.
fn paint_accounts(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    device_account::paint(g, s, hits, caret, x, y, w);
}

/// 한도 자동 전환과 그 기준. 넘어갈 곳은 계정 목록의 차례다.
fn autoswitch_rows(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    let switch_home = s.home_accounts.as_ref().filter(|_| s.account_scope_home);
    let switch_on = switch_home.map_or(s.account_autoswitch, |h| h.autoswitch);
    let switch_accounts = switch_home.map_or(s.accounts.as_ref(), |h| h.accounts.as_ref());
    let named_count = switch_accounts.iter().filter(|row| row.provider == AccountProvider::Claude && !row.id.is_empty()).count();
    let codex_count = switch_accounts.iter().filter(|row| row.provider == AccountProvider::Codex).count();
    if named_count >= 2 || codex_count >= 2 || switch_on {
        toggle_row(
            g,
            s,
            hits,
            x,
            y,
            w,
            "한도에 맞춰 자동 전환",
            switch_on,
            SettingsAction::ToggleAccountAutoswitch,
        );
    } else {
        flat_row(g, x, *y, w, "한도에 맞춰 자동 전환", "Claude나 Codex 계정이 2개 이상이면 켤 수 있어요", w);
        *y += ROW_H;
    }
    let switch_pct = switch_home
        .map_or(s.account_autoswitch_pct, |h| h.autoswitch_pct)
        .round() as u32;
    if switch_on {
        let fine = switch_home.is_none_or(|home| home.fine_threshold);
        range_row(g, s, hits, x, y, w, "전환 기준", RangeSetting::Autoswitch { fine }, switch_pct);
        plain_hint(g, x, y, w, "기준에 닿으면 위에서부터 여유 있는 계정으로 바꿔요.");
    }
}

/// 명부 한 줄을 화면에 옮긴 것. 파일 형식(다른 필드가 여럿 딸린 json)을 그대로
/// 들고 다니지 않는 것은, 화면이 만지는 것이 이름과 연결 주소뿐이고 나머지는
/// **손대지 않고 되돌려 써야** 하기 때문이다 — 손으로 적은 옛 항목이 있다.
pub(crate) struct MachineRow {
    pub(crate) machine_id: Option<String>,
    pub(crate) label: String,
    pub(crate) ssh: String,
    pub(crate) status: String,
    pub(crate) online: bool,
    pub(crate) build_match: bool,
    /// 전송 스크립트가 쓸 명부 원문의 ssh/host. 화면용 `ssh`에는 설명이 붙을 수 있다.
    pub(crate) sync_target: String,
    /// 앱이 찾아 적어 둔 ssh 열쇠 파일 이름(없으면 빈값) — 왜 붙는지 보이게.
    pub(crate) key: String,
    /// 상대가 터널을 들고 알려 온 기계 — 명부 파일에 없어 고치거나 지울 것이 없다.
    pub(crate) guest: bool,
}

impl Clone for MachineRow {
    fn clone(&self) -> Self {
        Self {
            machine_id: self.machine_id.clone(),
            label: self.label.clone(),
            ssh: self.ssh.clone(),
            status: self.status.clone(),
            online: self.online,
            build_match: self.build_match,
            sync_target: self.sync_target.clone(),
            key: self.key.clone(),
            guest: self.guest,
        }
    }
}

/// 살아 있고 빌드가 같아야 「연결됨」 한 마디로 끝난다. 빌드가 다르면(또는 이전 버전이라
/// 표식이 없으면) 그 사실을 배지에 같이 쓴다 — 창구가 다른 판끼리는 `to` 가 창 없는
/// 셸로 물러서거나 조용히 어긋나므로, 보이는 자리에 서야 한다.
fn machine_status(
    online: bool,
    build_match: bool,
    build: Option<&str>,
    ago: Option<u64>,
) -> String {
    if online {
        if build_match {
            "연결됨".to_string()
        } else {
            let build = build
                .filter(|value| !value.is_empty())
                .map(|value| value.chars().take(8).collect::<String>())
                .unwrap_or_else(|| "표식 없음".to_string());
            format!("연결됨 · 빌드 {build} ≠ 현재")
        }
    } else {
        match ago {
            Some(sec) if sec < 90 => "방금 끊김".to_string(),
            Some(sec) if sec < 3600 => format!("{}분 전", sec / 60),
            Some(sec) => format!("{}시간 전", sec / 3600),
            None => "아직 안 닿음".to_string(),
        }
    }
}

// 페인트는 자주 반복되므로 명부 읽기는 설정 캐시를 갱신하는 느린 틱에만 둔다.
fn machines_view() -> Vec<MachineRow> {
    if crate::verification_run()
        && std::env::var_os("KASATERM_TEST_MACHINE_MISMATCH").is_some()
    {
        return vec![MachineRow {
            machine_id: None,
            label: "본진".to_string(),
            ssh: "nachoneko".to_string(),
            status: machine_status(true, false, Some("deadbeef"), None),
            online: true,
            build_match: false,
            sync_target: "nachoneko".to_string(),
            key: "id_ed25519".to_string(),
            guest: false,
        }];
    }
    let live = kasa_device::machines::snapshot();
    let mut rows: Vec<MachineRow> = kasa_device::machines::entries()
        .iter()
        .map(|e| {
            let label = e.get("label").and_then(|v| v.as_str()).unwrap_or_default().to_string();
            // 손으로 적은 옛 항목은 ssh 대신 `host` 에 주소를 두고 `base` 로
            // 터널을 따로 든다. 그걸 「비어 있다」고 하면 멀쩡히 붙어 있는 기계에
            // 붉은 경고가 뜬다 — 실제로 어디로 붙는지를 적는다.
            let sync_target = e
                .get("ssh")
                .or_else(|| e.get("host"))
                .and_then(|v| v.as_str())
                .filter(|v| !v.is_empty())
                .unwrap_or_default()
                .to_string();
            let ssh = (!sync_target.is_empty())
                .then(|| sync_target.clone())
                .or_else(|| {
                    e.get("base")
                        .and_then(|v| v.as_str())
                        .map(|b| format!("{b} (직접 적은 주소)"))
                })
                .unwrap_or_default();
            let hit = live
                .iter()
                .find(|m| m.get("label").and_then(|v| v.as_str()) == Some(label.as_str()));
            let online = hit
                .and_then(|m| m.get("online"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            // 「언제 마지막으로 닿았나」는 「지금 되나」와 다른 물음이다 — 안 닿는
            // 기계가 5분 전엔 됐다는 것과 한 번도 안 됐다는 것은 할 일이 다르다.
            let ago = hit.and_then(|m| m.get("ago_secs")).and_then(|v| v.as_u64());
            let build_match = hit
                .and_then(|m| m.get("build_match"))
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let build = hit.and_then(|m| m.get("build")).and_then(|v| v.as_str());
            let status = if e.get("account_sync_unresolved").and_then(serde_json::Value::as_bool) == Some(true) {
                "로컬 SSH 연결 설정 필요".to_string()
            } else { machine_status(online, build_match, build, ago) };
            let key = e
                .get("key")
                .and_then(|v| v.as_str())
                .and_then(|k| std::path::Path::new(k).file_name())
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default();
            let machine_id = e.get("machine_id").and_then(|v| v.as_str())
                .or_else(|| hit.and_then(|v| v.get("machine_id")).and_then(|v| v.as_str()))
                .filter(|id| !id.is_empty()).map(str::to_string);
            MachineRow { machine_id, label, ssh, status, online, build_match, sync_target, key, guest: false }
        })
        .collect();
    // 알려 온 기계 — 파일엔 없지만 `to` 에는 뜨므로 여기도 같이 선다. 이름이 파일
    // 항목과 겹치면 스냅샷이 이미 파일 쪽만 남겼다.
    for m in live.iter().filter(|m| m.get("guest").and_then(|v| v.as_bool()).unwrap_or(false)) {
        let label = m.get("label").and_then(|v| v.as_str()).unwrap_or_default().to_string();
        let online = m.get("online").and_then(|v| v.as_bool()).unwrap_or(false);
        let ago = m.get("ago_secs").and_then(|v| v.as_u64());
        let build_match = m.get("build_match").and_then(|v| v.as_bool()).unwrap_or(true);
        let build = m.get("build").and_then(|v| v.as_str());
        rows.push(MachineRow {
            machine_id: m.get("machine_id").and_then(|v| v.as_str()).map(str::to_string),
            label,
            ssh: "상대 기기가 연 터널로 연결됨 — 이 기기 목록에는 없어요".to_string(),
            status: machine_status(online, build_match, build, ago),
            online,
            build_match,
            sync_target: String::new(),
            key: String::new(),
            guest: true,
        });
    }
    rows
}

fn weather_icon(c: crate::weather::condition::WeatherCondition) -> &'static str {
    let (material, variant) = c.material();
    match material as u8 {
        0 => "umbrella",
        1 if (5.0..=7.0).contains(&variant) => "moon",
        1 if variant >= 2.0 && variant <= 4.0 => "weather-cloud",
        1 | 6 => "weather-sun",
        2 | 3 | 7 => "weather-wind",
        4 => "weather-snow",
        _ => "weather-storm",
    }
}

/// 날씨 — docs/weather.md 표의 모든 항목. 켜고 끄는 줄이 맨 위, 나머지는 켜기 전에도
/// 미리 골라 둘 수 있게 늘 선다.
fn paint_weather(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    use crate::weather::model::{self as wm, Change, Effect, Mood, RainAmount, WeatherTarget};
    let ws = &s.weather;
    let act = SettingsAction::Weather;
    let amounts = |make: &dyn Fn(RainAmount) -> Change| {
        RainAmount::ALL.map(|amount| (amount.index(), act(make(amount))))
    };

    use wm::RainStyle;
    let work = ws.style == RainStyle::Showers;
    let modes = [
        ("리퀴드 비", !work, act(Change::Style(RainStyle::Liquid))),
        ("작업 날씨", work, act(Change::Style(RainStyle::Showers))),
    ];
    let mark = ws.work_mark();
    seg_row(g, s, hits, x, y, w, "작업 중 표시", &[
        ("비", mark == Some(wm::WorkMark::Rain), act(Change::WorkMark(wm::WorkMark::Rain))),
        ("프로세스바", mark == Some(wm::WorkMark::Bar), act(Change::WorkMark(wm::WorkMark::Bar))),
    ]);
    toggle_row(g, s, hits, x, y, w, "날씨 켜기", ws.enabled, act(Change::Enabled(!ws.enabled)));
    seg_row(g, s, hits, x, y, w, "날씨 표현", &modes);
    let os_off = !ws.ignore_os && ws.enabled && (s.weather_os.reduce_transparency || s.weather_os.reduce_motion);
    if os_off {
        *y += 8.0;
        plain_hint(g, x, y, w, match (s.weather_os.reduce_transparency, cfg!(windows)) {
            (true, false) => "macOS 「투명도 줄이기」가 켜져 있어 날씨를 그리지 않아요. 아래 「OS 설정 무시」로 바꿀 수 있어요",
            (true, true) => "Windows 「투명 효과」가 꺼져 있어 날씨를 그리지 않아요. 아래 「OS 설정 무시」로 바꿀 수 있어요",
            (false, false) => "macOS 「동작 줄이기」가 켜져 있어 날씨가 움직이지 않아요",
            (false, true) => "Windows 「애니메이션 효과」가 꺼져 있어 날씨가 움직이지 않아요",
        });
    }

    if work {
        *y += 18.0;
        let phase = s.weather_phase;
        let rule = ws.indicator(phase);
        dropdown_row(g, s, hits, x, y, w, "상태", &crate::native_strings::text(phase.label()), DropdownId::WeatherPhase);
        let label = rule.weather.map_or("날씨 없음", |c| c.label());
        dropdown_row(g, s, hits, x, y, w, "날씨 효과", &crate::native_strings::text(label), DropdownId::WeatherCondition(phase));
        let cells: Vec<_> = [("위", 1), ("아래", 4), ("왼쪽", 8), ("오른쪽", 2)].into_iter()
            .map(|(label, side)| (label, rule.edges & side != 0, act(Change::StateEdge(phase, side)))).collect();
        seg_row(g, s, hits, x, y, w, "프로세스바 위치", &cells);
        toggle_row(g, s, hits, x, y, w, "표면에 물방울 맺힘", ws.beads, act(Change::Beads(!ws.beads)));
    }
    *y += 18.0;

    draw_text(g, x, *y, "효과 조절", 12.0, theme::text_dim(), true);
    *y += 24.0;
    let levels = ["없음", "약하게", "보통", "강하게"];
    let label = if work { levels[ws.amount.index()] } else { ws.amount.label() };
    ordered_stepper_row(g, s, hits, x, y, w, if work { "효과 강도" } else { "비 양" },
        label, ws.amount.index(), amounts(&Change::Amount).into_iter());
    let dir = wm::quarters(ws.wind_dir);
    let dir_text = match dir {
        0 => crate::native_strings::text("없음").into_owned(),
        d if d < 0 => format!("{} {:.2}", crate::native_strings::text("왼쪽"), -d as f32 / 4.0),
        d => format!("{} {:.2}", crate::native_strings::text("오른쪽"), d as f32 / 4.0),
    };
    stepper_row(g, s, hits, x, y, w, "바람 방향", &dir_text,
        act(Change::WindDir((dir - 1).max(-4))), act(Change::WindDir((dir + 1).min(4))));
    let strength = (ws.wind_strength * 4.0).round() as u8;
    stepper_row(g, s, hits, x, y, w, "바람 세기", &format!("{}%", strength as u32 * 25),
        act(Change::WindStrength(strength.saturating_sub(1))), act(Change::WindStrength((strength + 1).min(4))));

    if ws.style == RainStyle::Liquid {
        *y += 8.0;
        section_title(g, x, *y, "어디에", "");
        *y += 54.0;
        let targets: Vec<(&str, bool, SettingsAction)> =
            WeatherTarget::ALL.iter().map(|&t| (t.label(), ws.target == t, act(Change::Target(t)))).collect();
        seg_row(g, s, hits, x, y, w, "비가 오는 곳", &targets);
        *y += 4.0;
        plain_hint(g, x, y, w, "창을 우클릭해 「이 창 날씨」로 창마다 따로 정할 수 있고, 그 값이 여기보다 우선이에요. 「고른 창만」이면 거기서 고른 창에만 비가 와요");

        *y += 8.0;
        section_title(g, x, *y, "효과", "");
        *y += 54.0;
        for e in Effect::ALL {
            let on = e.get(&ws.effects);
            toggle_row(g, s, hits, x, y, w, e.label(), on, act(Change::Effect(e, !on)));
        }
        let at = wm::REWET_STEPS.iter().position(|&v| v >= ws.rewet_secs).unwrap_or(wm::REWET_STEPS.len() - 1);
        stepper_row(g, s, hits, x, y, w, "젖는 시간", &wm::rewet_label(ws.rewet_secs),
            act(Change::Rewet(wm::REWET_STEPS[at.saturating_sub(1)])),
            act(Change::Rewet(wm::REWET_STEPS[(at + 1).min(wm::REWET_STEPS.len() - 1)])));

        *y += 8.0;
        section_title(g, x, *y, "캐릭터 상태", "");
        *y += 54.0;
        toggle_row_hint(g, s, hits, x, y, w, "캐릭터 상태 날씨", "캐릭터가 하는 일에 따라 그 창의 비 양이 바뀌어요",
            ws.by_status, act(Change::ByStatus(!ws.by_status)));
        if ws.by_status {
            for m in Mood::ALL {
                let amount = m.get(ws);
                ordered_stepper_row(g, s, hits, x, y, w, m.label(), amount.label(),
                    amount.index(), amounts(&|a| Change::Status(m, a)).into_iter());
            }
        }
    }

    *y += 20.0;
    toggle_row_hint(g, s, hits, x, y, w, "OS 설정 무시", "켜면 macOS 「동작 줄이기」「투명도 줄이기」를 따르지 않아요",
        ws.ignore_os, act(Change::IgnoreOs(!ws.ignore_os)));
}

/// 덮어도 마저 하기 — 학생이 일하는 중에 덮으면 하던 일을 끝낼 때까지 깨어 있다가 잔다. 잠자기를 막는
/// 허락(sudo)은 비밀번호가 필요해 여기서 못 깔고 터미널 명령을 알려 준다.
#[cfg(target_os = "macos")]
fn paint_lid_away(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    section_title(g, x, *y, "덮어도 마저 하기", "");
    *y += 54.0;
    let lid = &s.lid_away;
    let on = lid.on;
    choice_row(g, s, hits, x, y, w, "덮었을 때", &[
        ("바로 잠자기", !on, SettingsAction::LidAway(false)),
        ("마저 하고 잠자기", on, SettingsAction::LidAway(true)),
    ]);
    if on {
        let cap = lid.minutes;
        ordered_stepper_row(g, s, hits, x, y, w, "덮인 뒤 최대", &format!("{cap}분"), cap,
            crate::lid_away::MINUTE_CHOICES.into_iter().map(|m| (m, SettingsAction::LidAwayMinutes(m))));
    }
    *y += 6.0;
    for line in wrap_words(g, crate::lid_away::note(on, lid.ready, &lid.status), w, 10.5) {
        draw_text(g, x, *y, &line, 10.5, theme::text_mute(), false);
        *y += 15.0;
    }
    *y += 11.0;
    toggle_row_hint(g, s, hits, x, y, w, "덮으면 폰 핫스팟 연결",
        "「마저 하고 잠자기」가 켜져 있고 작업 중이면 등록한 핫스팟에 연결해요",
        lid.hotspot_on, SettingsAction::LidHotspot(!lid.hotspot_on));
    let mut networks = vec![("등록 안 함", lid.hotspot_ssid.is_empty(), SettingsAction::LidHotspotSelect(String::new()))];
    for ssid in &lid.hotspot.networks {
        networks.push((ssid.as_str(), *ssid == lid.hotspot_ssid, SettingsAction::LidHotspotSelect(ssid.clone())));
    }
    if !lid.hotspot_ssid.is_empty() && !lid.hotspot.networks.contains(&lid.hotspot_ssid) {
        networks.push((&lid.hotspot_ssid, true, SettingsAction::LidHotspotSelect(lid.hotspot_ssid.clone())));
    }
    choice_row(g, s, hits, x, y, w, "등록 핫스팟", &networks);
    *y += button_row(g, s, hits, (x, *y, w, CTL_H), &[
        ("목록 새로고침", Target::Setting(SettingsAction::LidHotspotRefresh), false),
    ], crate::native_layout::Align::Start) + 8.0;
    if !lid.hotspot_ssid.is_empty() && !lid.hotspot.busy {
        *y += button_row(g, s, hits, (x, *y, w, CTL_H), &[
            ("지금 연결 확인", Target::Setting(SettingsAction::LidHotspotTest), false),
        ], crate::native_layout::Align::Start) + 8.0;
    }
    let hotspot_note = if lid.hotspot.status.is_empty() {
        "먼저 macOS Wi-Fi 메뉴에서 폰에 한 번 연결한 뒤 등록해 주세요. iPhone 자동 활성화는 macOS의 「핫스팟 자동 연결」을 따라요. 연결에 실패해도 잠드는 시간은 늦어지지 않아요"
    } else { &lid.hotspot.status };
    for line in wrap_words(g, hotspot_note, w, 10.5) {
        draw_text(g, x, *y, &line, 10.5, theme::text_mute(), false);
        *y += 15.0;
    }
    *y += 11.0;
}

/// 디스크 지키기 — 문턱 아래면 알리고, 다시 만들 수 있는 빌드 산출물만 스스로 치운다(docs/disk-guard.md).
/// Windows 는 쓰는 중 판정 수단이 없어 알리기만 한다 — 정리 줄을 안 그린다.
fn paint_disk_guard(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    use kasa_socket::disk_guard::{CAP_CHOICES_GIB, WARN_CHOICES_GIB};
    section_title(g, x, *y, "디스크 지키기", "");
    *y += 54.0;
    let disk = &s.disk;
    let warn = disk.warn_gib;
    ordered_stepper_row(g, s, hits, x, y, w, "남은 공간 경고", &format!("{warn}GB"), warn,
        WARN_CHOICES_GIB.into_iter().map(|gb| (gb, SettingsAction::DiskWarnGib(gb))));
    if cfg!(unix) {
        toggle_row_hint(g, s, hits, x, y, w, "빌드 산출물 자동 정리",
            "cargo target·flutter build·Xcode DerivedData 중 30분 넘게 안 쓰고 아무도 열지 않은 것만 지워요",
            disk.auto_prune, SettingsAction::DiskAutoPrune(!disk.auto_prune));
    }
    if cfg!(unix) && disk.auto_prune {
        let cap = disk.cap_gib;
        ordered_stepper_row(g, s, hits, x, y, w, "빌드 산출물 상한", &format!("{cap}GB"), cap,
            CAP_CHOICES_GIB.into_iter().map(|gb| (gb, SettingsAction::DiskBuildCapGib(gb))));
    }
    *y += 6.0;
    for line in wrap_words(g, &disk.note, w, 10.5) {
        draw_text(g, x, *y, &line, 10.5, theme::text_mute(), false);
        *y += 15.0;
    }
    *y += 11.0;
}

fn paint_themes(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    section_title(
        g,
        x,
        *y,
        "캐릭터 테마",
        "캐릭터 명단과 그림, 성격을 테마째 바꿔요",
    );
    *y += 54.0;
    let gap = 12.0;
    let cols = if w >= 620.0 { 2 } else { 1 };
    let cw = (w - gap * (cols - 1) as f32) / cols as f32;
    let ch = 112.0;
    for (i, theme_row) in s.themes.iter().enumerate() {
        let rect = (
            x + (i % cols) as f32 * (cw + gap),
            *y + (i / cols) as f32 * (ch + gap),
            cw,
            ch,
        );
        choice_card(
            g,
            s,
            hits,
            rect,
            s.character_theme == theme_row.id,
            Target::Setting(SettingsAction::SelectTheme(theme_row.id.clone())),
        );
        let label = fit(g, &theme_row.label, rect.2 - 32.0, 14.0, true);
        draw_text(
            g,
            rect.0 + 16.0,
            rect.1 + 15.0,
            &label,
            14.0,
            theme::text(),
            true,
        );
        draw_text(
            g,
            rect.0 + 16.0,
            rect.1 + 42.0,
            &format!("캐릭터 {}명", theme_row.count),
            11.0,
            theme::text_dim(),
            false,
        );
        // 얼굴은 카드 폭이 허락하는 만큼. 오른쪽 아래 단추 세 개(또는 「기본」 알약)가
        // 서는 자리까지만 밀고 들어간다 — 고정 개수로 두면 넓은 카드 가운데가 빈다.
        let face_room = (rect.2 - 106.0 - 12.0).max(0.0);
        let face_fit = ((face_room / 34.0).floor() as usize).clamp(1, theme_row.faces.len());
        for (j, (slug, _)) in theme_row.faces.iter().take(face_fit).enumerate() {
            let face = (
                rect.0 + 12.0 + j as f32 * 34.0,
                rect.1 + 60.0,
                30.0,
                38.0,
            );
            let status = s.media.draw_face(g, &theme_row.id, slug, face);
            if !status.is_ready() {
                round_rect(g, face.0, face.1 + 7.0, 24.0, 24.0, 12.0, color_for_word(slug));
            }
        }
        let inspect = (rect.0 + rect.2 - 38.0, rect.1 + 8.0, 26.0, 26.0);
        mini_icon_button(
            g,
            s,
            hits,
            inspect,
            "users",
            "테마 캐릭터 보기",
            Target::Setting(SettingsAction::InspectTheme(theme_row.id.clone())),
        );
        if !theme_row.id.is_empty() {
            let rename = (rect.0 + rect.2 - 106.0, rect.1 + 68.0, 26.0, 26.0);
            let open = (rect.0 + rect.2 - 72.0, rect.1 + 68.0, 26.0, 26.0);
            let delete = (rect.0 + rect.2 - 38.0, rect.1 + 68.0, 26.0, 26.0);
            mini_icon_button(
                g,
                s,
                hits,
                rename,
                "edit-3",
                "테마 이름 바꾸기",
                Target::Setting(SettingsAction::FocusThemeLabel(theme_row.id.clone())),
            );
            mini_icon_button(
                g,
                s,
                hits,
                open,
                "folder-open",
                "테마 폴더 열기",
                Target::Setting(SettingsAction::OpenThemeDir(theme_row.id.clone())),
            );
            mini_icon_button(
                g,
                s,
                hits,
                delete,
                "x",
                "테마 삭제",
                Target::Setting(SettingsAction::DeleteTheme(theme_row.id.clone())),
            );
        } else {
            // 번들 테마는 폴더가 없어 이름 바꾸기·열기·지우기가 **없는 동작**이다.
            // 그렇다고 그 자리를 비워 두면 카드마다 오른쪽 아래가 있다 없다 해서
            // 줄이 어긋나 보인다(2026-09-22 판독). 왜 없는지를 같은 자리에 적는다 —
            // 못 쓰는 단추를 세우는 것보다 정직하고, 줄도 선다.
            let text = "기본";
            let pw = g.measure_chrome_text(text, 9.5, false) + 14.0;
            pill(g, rect.0 + rect.2 - 12.0 - pw, rect.1 + 72.5, text, false);
        }
    }
    let rows = (s.themes.len() + cols - 1) / cols;
    *y += rows as f32 * (ch + gap) + 6.0;
    if let Some((id, label)) = s.theme_label_edit.as_ref() {
        text_field(
            g,
            s,
            hits,
            caret,
            x,
            *y,
            w,
            &format!("{} 이름", id),
            label,
            SettingsInput::ThemeLabel,
            s.settings_caret,
            false,
        );
        *y += 62.0;
    }
    if let Some(id) = s.inspected_theme.as_deref() {
        let key = if id.is_empty() {
            kasa_characters::character::BASE_THEME_KEY
        } else {
            id
        };
        let roster = s.theme_rosters.get(key).cloned().unwrap_or_default();
        let label = s
            .themes
            .iter()
            .find(|row| row.id == id)
            .map(|row| row.label.as_str())
            .unwrap_or(key);
        section_title(
            g,
            x,
            *y,
            &format!("{label} 명단"),
            "다른 명단과 함께 쓸 캐릭터를 골라요",
        );
        *y += 54.0;
        button(
            g,
            s,
            hits,
            (x, *y, 112.0, 34.0),
            "전부 고르기",
            Target::Setting(SettingsAction::ThemePickAll(key.to_string(), true)),
            false,
        );
        button(
            g,
            s,
            hits,
            (x + 120.0, *y, 124.0, 34.0),
            "선택 해제",
            Target::Setting(SettingsAction::ThemePickAll(key.to_string(), false)),
            false,
        );
        *y += 46.0;
        let cols = if w >= 680.0 { 7 } else if w >= 470.0 { 5 } else { 3 };
        let gap = 7.0;
        let card_w = (w - gap * (cols - 1) as f32) / cols as f32;
        let card_h = 82.0;
        for (index, character) in roster.iter().enumerate() {
            let on = character_choice_selected(s, key, &character.name);
            let rect = (
                x + (index % cols) as f32 * (card_w + gap),
                *y + (index / cols) as f32 * (card_h + gap),
                card_w,
                card_h,
            );
            choice_card(
                g,
                s,
                hits,
                rect,
                on,
                Target::Setting(SettingsAction::CharacterPick(
                    key.to_string(),
                    character.name.clone(),
                    !on,
                )),
            );
            s.media.draw_face(
                g,
                id,
                &character.slug,
                (rect.0 + 8.0, rect.1 + 4.0, rect.2 - 16.0, 55.0),
            );
            let name = fit(g, &character.name, rect.2 - 12.0, 10.5, on);
            draw_text(
                g,
                rect.0 + 6.0,
                rect.1 + 64.0,
                &name,
                10.5,
                if on { theme::text() } else { theme::text_mute() },
                on,
            );
        }
        let rows = (roster.len() + cols - 1) / cols;
        *y += rows as f32 * (card_h + gap);
        *y += 10.0;
    }
    button(
        g,
        s,
        hits,
        (x, *y, 126.0, 34.0),
        "현재 테마 복제",
        Target::Setting(SettingsAction::ExportTheme),
        true,
    );
    button(
        g,
        s,
        hits,
        (x + 136.0, *y, 108.0, 34.0),
        "목록 새로고침",
        Target::Setting(SettingsAction::RefreshStudentAssets),
        false,
    );
    *y += 50.0;
    info_slab(
        g,
        x,
        y,
        w,
        "ZIP 테마 파일을 이 창 아무 곳에나 끌어다 놓으면 가져와요.",
    );
}

// 선택과 편집은 서로 다른 동작이므로 카드와 편집 버튼의 대상을 나눈다.
fn paint_character_theme_row(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    section_title(g, x, *y, "사용할 캐릭터", "앱 테마와 관계없이 여러 명단에서 함께 고릅니다");
    *y += 54.0;
    info_slab(g, x, y, w, "새 대화에 쓸 캐릭터예요. 앱 테마와 따로 고르고, 이름·그림이 겹치면 새로 고른 쪽을 써요.");
    let fallback = !s.ordered_picks.iter().any(|(key, names)| s.theme_rosters.get(key)
        .is_some_and(|roster| roster.iter().any(|character| names.contains(&character.name))));
    if fallback {
        info_slab(g, x, y, w, "고른 캐릭터가 없으면 기본 명단을 써요.");
    }
    for row in s.themes.iter() {
        let key = if row.id.is_empty() { kasa_characters::character::BASE_THEME_KEY } else { &row.id };
        let Some(roster) = s.theme_rosters.get(key) else { continue };
        if roster.is_empty() { continue; }
        let label = fit(g, &row.label, w.max(0.0), 14.0, true);
        draw_text(g, x, *y, &label, 14.0, theme::text(), true);
        *y += 30.0;
        let gap = 8.0;
        let cols = ((w + gap) / 170.0).floor().max(1.0) as usize;
        let cw = (w - gap * (cols - 1) as f32) / cols as f32;
        for (i, character) in roster.iter().enumerate() {
            let on = character_choice_selected(s, key, &character.name);
            let rect = (x + (i % cols) as f32 * (cw + gap), *y + (i / cols) as f32 * 82.0, cw, 74.0);
            choice_card(g, s, hits, rect, on, Target::Setting(SettingsAction::CharacterPick(key.to_string(), character.name.clone(), !on)));
            s.media.draw_face(g, &row.id, &character.slug, (rect.0 + 6.0, rect.1 + 8.0, 40.0, 54.0));
            let name = fit(g, &character.name, (cw - 88.0).max(0.0), 12.0, on);
            draw_text(g, rect.0 + 50.0, rect.1 + 17.0, &name, 12.0, theme::text(), on);
            draw_text(g, rect.0 + 50.0, rect.1 + 40.0, if on { "사용 중" } else { "선택" }, 10.5, theme::text_dim(), false);
            mini_icon_button(g, s, hits, (rect.0 + cw - 32.0, rect.1 + 24.0, 26.0, 26.0), "edit-3", "캐릭터 편집", Target::Setting(SettingsAction::SelectStudentInTheme(row.id.clone(), character.name.clone())));
        }
        *y += ((roster.len() + cols - 1) / cols) as f32 * 82.0 + 24.0;
    }

}

fn character_choice_selected(s: &Snapshot, key: &str, name: &str) -> bool {
    character_choice_selected_from(&s.ordered_picks, &s.theme_rosters, &s.character_theme, key, name)
}

fn character_choice_selected_from(
    selected: &[(String, Vec<String>)],
    rosters: &std::collections::HashMap<String, Vec<CharacterChoice>>,
    active: &str,
    key: &str,
    name: &str,
) -> bool {
    let picks: Vec<_> = selected.iter().filter(|(key, names)| rosters.get(key).is_some_and(|roster| roster.iter().any(|c| names.contains(&c.name)))).collect();
    if picks.is_empty() {
        return key == if active.is_empty() { kasa_characters::character::BASE_THEME_KEY } else { active };
    }
    // 저장 순서가 실제 배정 우선순위이므로 과거 중복 선택도 그대로 표시한다.
    picks.iter().find(|(theme, names)| names.iter().any(|n| n == name)
        && rosters.get(theme).is_some_and(|roster| roster.iter().any(|c| c.name == name)))
        .is_some_and(|(theme, _)| theme.as_str() == key)
}

/// 설정 그림 캐시는 첫 실행 직후 아직 얼굴을 못 읽었을 수 있다 — 그때는 앱에 실린 그림으로 그린다.
fn draw_face_or_bundled(g: &mut gpu::GpuRenderer, s: &Snapshot, theme: &str, slug: &str, rect: Rect) -> bool {
    if s.media.draw_face(g, theme, slug, rect).is_ready() {
        return true;
    }
    let key = format!("bundled-face:{slug}");
    if !g.has_image(&key) {
        let Some(image) = kasa_characters::bundled::portrait(slug).and_then(|bytes| image::load_from_memory(bytes).ok()) else {
            return false;
        };
        let rgba = image.to_rgba8();
        g.upload_image(&key, rgba.as_raw(), rgba.width(), rgba.height());
    }
    let side = rect.2.min(rect.3);
    g.queue_image_above(&key, rect.0 + (rect.2 - side) / 2.0, rect.1 + (rect.3 - side) / 2.0, side, side);
    true
}

/// 첫 실행 마법사의 캐릭터 테마 고르기 — 설정 「캐릭터 테마」 카드처럼 이름·인원·얼굴을 보인다(관리 단추 없이).
fn paint_theme_picker(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    row_label(g, x, y, "캐릭터 테마");
    let gap = 10.0;
    let cols = if w >= 520.0 { 2 } else { 1 };
    let cw = (w - gap * (cols - 1) as f32) / cols as f32;
    let ch = 88.0;
    for (i, theme_row) in s.themes.iter().enumerate() {
        let rect = (x + (i % cols) as f32 * (cw + gap), *y + (i / cols) as f32 * (ch + gap), cw, ch);
        choice_card(g, s, hits, rect, s.character_theme == theme_row.id,
            Target::Setting(SettingsAction::SelectTheme(theme_row.id.clone())));
        let label = fit(g, &theme_row.label, rect.2 - 28.0, 13.0, true);
        draw_text(g, rect.0 + 14.0, rect.1 + 12.0, &label, 13.0, theme::text(), true);
        draw_text(g, rect.0 + 14.0, rect.1 + 32.0, &format!("캐릭터 {}명", theme_row.count), 10.5, theme::text_dim(), false);
        let fit_faces = (((rect.2 - 24.0) / 30.0).floor() as usize).clamp(1, theme_row.faces.len().max(1));
        for (j, (slug, _)) in theme_row.faces.iter().take(fit_faces).enumerate() {
            let face = (rect.0 + 12.0 + j as f32 * 30.0, rect.1 + 50.0, 26.0, 32.0);
            if !draw_face_or_bundled(g, s, &theme_row.id, slug, face) {
                round_rect(g, face.0, face.1 + 6.0, 22.0, 22.0, 11.0, color_for_word(slug));
            }
        }
    }
    let rows = s.themes.len().div_ceil(cols);
    *y += rows as f32 * (ch + gap) + 6.0;
}

/// 첫 실행 「캐릭터」 단계 — 설정 「캐릭터」 화면과 같은 차례(부를 이름 → 외형·페르소나 → 테마).
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_onboarding_character_step(
    g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, caret: &mut Option<Rect>, x: f32, y: &mut f32, w: f32,
) {
    text_field(g, s, hits, caret, x, *y, w, "부를 이름", &s.character_user_name,
        SettingsInput::CharacterUserName, s.settings_caret, false);
    *y += ROW_H;
    plain_hint(g, x, y, w, "새로 시작하는 캐릭터가 이 이름으로 불러요. 비워 두면 테마의 기본 호칭을 써요.");
    paint_setup_section(g, s, hits, x, y, w, 0);
}

fn paint_student_preview(
    g: &mut gpu::GpuRenderer, s: &Snapshot, rect: Rect, image: (&str, &str), words: (&str, &str),
) {
    let (x, y, w, h) = rect;
    let surface = theme::lerp(theme::bg(), theme::accent(), 0.09);
    crate::native_controls::panel(g, rect, surface);
    let size = (w * 0.55).clamp(24.0, 108.0);
    let face = (x + (w - size) * 0.5, y + 9.0, size, 105.0);
    if !s.media.draw_face(g, image.0, image.1, face).is_ready() {
        g.queue_icon("settings-characters", x + (w - 36.0) * 0.5, y + 41.0, 36.0, theme::text_dim());
    }
    for (label, yy, px, ink, bold) in [
        (words.0, y + h - 46.0, 17.0, theme::text(), true),
        (words.1, y + h - 22.0, 11.0, theme::text_dim(), false),
    ] {
        let shown = fit(g, label, (w - 24.0).max(0.0), px, bold);
        let text_w = g.measure_chrome_text(&shown, px, bold);
        draw_text(g, x + (w - text_w) * 0.5, yy, &shown, px, ink, bold);
    }
}

fn paint_students(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    let Some(selected) = s.student_selected.as_deref() else {
        if let Some(theme) = s.themes.iter().find(|row| row.id == s.character_theme) {
            let key = if theme.id.is_empty() { kasa_characters::character::BASE_THEME_KEY } else { &theme.id };
            if let Some(roster) = s.theme_rosters.get(key) {
                if let Some(student) = roster.iter().find(|c| character_choice_selected(s, key, &c.name))
                    .or_else(|| roster.first()) {
                    paint_student_preview(g, s, (x, *y, w, 162.0), (&theme.id, &student.slug), (&student.name, &theme.label));
                    *y += 176.0;
                }
            }
        }
        text_field(g, s, hits, caret, x, *y, w, "부를 이름", &s.character_user_name,
            SettingsInput::CharacterUserName, s.settings_caret, false);
        *y += ROW_H;
        plain_hint(g, x, y, w, "새로 시작하는 캐릭터가 이 이름으로 불러요. 비워 두면 테마의 기본 호칭을 써요.");
        paint_setup_section(g, s, hits, x, y, w, 0);
        *y += 14.0;
        if disclosure(g, s, hits, x, y, w, "characters", "세부 캐릭터 · 사용할 캐릭터와 개별 편집") {
            paint_character_theme_row(g, s, hits, x, y, w);
        }
        return;
    };
    {
        button(
            g, s, hits, (x, *y, 98.0, CTL_H), "목록으로",
            Target::Setting(SettingsAction::CloseStudent), false,
        );
        *y += CTL_H + 10.0;
        let theme_name = s.themes.iter().find(|row| row.id == s.student_theme)
            .map_or("기본 캐릭터", |row| row.label.as_str());
        let name = if s.student_name.is_empty() { selected } else { &s.student_name };
        paint_student_preview(g, s, (x, *y, w, 162.0), (&s.student_theme, &s.student_slug), (name, theme_name));
        *y += 176.0;
        segmented(
            g,
            s,
            hits,
            x,
            *y,
            w.min(280.0),
            &[
                (
                    "화면으로",
                    !s.student_raw_open,
                    SettingsAction::ToggleStudentRaw(false),
                ),
                (
                    "원본",
                    s.student_raw_open,
                    SettingsAction::ToggleStudentRaw(true),
                ),
            ],
        );
        *y += 46.0;
        if s.student_raw_open {
            choice_row(g, s, hits, x, y, w, "원본 형식", &[
                ("JSON", !s.student_raw_yaml, SettingsAction::StudentRawFormat(false)),
                ("YAML", s.student_raw_yaml, SettingsAction::StudentRawFormat(true)),
            ]);
            button(
                g,
                s,
                hits,
                (x + w - 104.0, *y, 104.0, CTL_H),
                "원본 저장",
                Target::Setting(SettingsAction::SaveStudentRaw),
                true,
            );
            *y += 46.0;
            text_field(
                g,
                s,
                hits,
                caret,
                x,
                *y,
                w,
                "정의 전체",
                &s.student_raw_text,
                SettingsInput::StudentRaw,
                s.student_raw_caret,
                true,
            );
            *y += 158.0;
            if let Some(error) = s.student_raw_error.as_deref() {
                info_slab(g, x, y, w, error);
            }
            return;
        }
        text_field(
            g,
            s,
            hits,
            caret,
            x,
            *y,
            w,
            "이름",
            &s.student_name,
            SettingsInput::StudentName,
            s.settings_caret,
            false,
        );
        *y += 60.0;
        paint_themegen_engine(g, s, hits, caret, x, y, w);
        section_title(
            g,
            x,
            *y,
            "모델",
            "이 캐릭터만 다른 실행 통로를 쓸 수 있습니다",
        );
        *y += 52.0;
        let choices: Vec<(String, bool, SettingsAction)> = s
            .models
            .iter()
            .map(|choice| {
                let selected =
                    s.student_model == choice.model && s.student_backend == choice.backend;
                (
                    choice.label.clone(),
                    selected,
                    SettingsAction::StudentModel(choice.model.clone(), choice.backend.clone()),
                )
            })
            .collect();
        choice_row(g, s, hits, x, y, w, "모델", &choices);
        section_title(
            g,
            x,
            *y,
            "성격",
            "다른 입력칸으로 옮기거나 목록으로 돌아가면 저장돼요",
        );
        *y += 50.0;
        text_field(
            g,
            s,
            hits,
            caret,
            x,
            *y,
            w,
            "",
            &s.student_persona,
            SettingsInput::StudentPersona,
            s.student_caret,
            true,
        );
        *y += 154.0;
        section_title(
            g,
            x,
            *y,
            "그림 생성",
            "참조 그림을 이 화면에 놓으면 기본 동작 그림을 한 번에 만들어요",
        );
        *y += 54.0;
        let status = match s.themegen_phase {
            Some(crate::themegen::GenPhase::Describing) => "그림 살펴보는 중",
            Some(crate::themegen::GenPhase::Generating) => "만드는 중",
            Some(crate::themegen::GenPhase::Installing) => "설치하는 중",
            Some(crate::themegen::GenPhase::Done) => "완성",
            Some(crate::themegen::GenPhase::Failed) => "실패",
            None if s.themegen_has_ref => "참조 그림 준비됨",
            None => "참조 그림을 놓아 주세요",
        };
        let reference_rect = (x, *y, 72.0, 72.0);
        let reference_status = s.media.draw_reference(
            g,
            &s.student_theme,
            &s.student_slug,
            reference_rect,
        );
        draw_text(
            g,
            x + 84.0,
            *y + 9.0,
            status,
            12.0,
            theme::text_dim(),
            false,
        );
        draw_text(
            g,
            x + 84.0,
            *y + 31.0,
            reference_status.label(),
            10.5,
            theme::text_mute(),
            false,
        );
        if s.themegen_has_ref
            && !matches!(
                s.themegen_phase,
                Some(crate::themegen::GenPhase::Describing)
                    | Some(crate::themegen::GenPhase::Generating)
                    | Some(crate::themegen::GenPhase::Installing)
            )
        {
            button(
                g,
                s,
                hits,
                (x + w - 112.0, *y + 38.0, 112.0, 34.0),
                "그림 만들기",
                Target::Setting(SettingsAction::ThemeGenStart),
                true,
            );
        }
        *y += 84.0;
        paint_motion_sprites(g, s, hits, x, y, w);
        button(
            g,
            s,
            hits,
            (x, *y, 132.0, 34.0),
            "캐릭터 폴더 열기",
            Target::Setting(SettingsAction::OpenStudentsDir),
            false,
        );
        button(
            g,
            s,
            hits,
            (x + 142.0, *y, 132.0, 34.0),
            "정의 파일 열기",
            Target::Setting(SettingsAction::OpenCharactersJson),
            false,
        );
        button(
            g,
            s,
            hits,
            (x + 284.0, *y, 116.0, 34.0),
            "그림 새로고침",
            Target::Setting(SettingsAction::RefreshStudentAssets),
            false,
        );
        *y += 50.0;
        info_slab(g, x, y, w, "그림 파일을 이 화면에 놓으면 이 캐릭터의 참조 그림으로 저장해요.");
        return;
    }
}

fn paint_motion_sprites(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    section_title(
        g,
        x,
        *y,
        "모션 그림",
        "프레임 칸을 고르고 그림 파일을 놓으면 그 한 장만 바뀌어요",
    );
    *y += 54.0;
    for (motion, title) in [
        ("idle", "대기"),
        ("walk", "걷기"),
        ("wave", "손 흔들기"),
        ("cheer", "완료"),
        ("profile", "프로필"),
        ("gif", "대기 GIF"),
    ] {
        let Some((count, ext)) = socket::character_sprite_spec(motion) else { continue };
        let media_status = s
            .media
            .motion_status(&s.student_theme, &s.student_slug, motion);
        draw_text(g, x + 2.0, *y + 9.0, title, 12.0, theme::text(), true);
        draw_text(
            g,
            x + 92.0,
            *y + 9.0,
            &format!("{} × {} · {}", ext.to_uppercase(), count, media_status.label()),
            10.5,
            theme::text_dim(),
            false,
        );
        let preview = (x, *y + 25.0, 54.0, 46.0);
        if g.clip_hit(preview).is_some() && matches!(media_status, crate::settings_media::MediaStatus::Ready { frames, .. } if frames > 1) {
            mark_motion_preview_visible();
        }
        s.media.draw_motion_preview(
            g,
            &s.student_theme,
            &s.student_slug,
            motion,
            s.media_elapsed,
            preview,
        );
        let mut bx = x + 64.0;
        for frame in 0..count {
            let selected = s
                .sprite_slot
                .as_ref()
                .is_some_and(|(picked_motion, picked_frame)| picked_motion == motion && *picked_frame == frame);
            let rect = (bx, *y + 31.0, 34.0, 34.0);
            choice_card(
                g,
                s,
                hits,
                rect,
                selected,
                Target::Setting(SettingsAction::SelectMotionFrame(motion.to_string(), frame)),
            );
            s.media.draw_motion_frame(
                g,
                &s.student_theme,
                &s.student_slug,
                motion,
                frame,
                (rect.0 + 2.0, rect.1 + 2.0, rect.2 - 4.0, rect.3 - 4.0),
            );
            draw_text(
                g,
                rect.0 + rect.2 - 10.0,
                rect.1 + rect.3 - 13.0,
                &(frame + 1).to_string(),
                11.0,
                theme::text(),
                selected,
            );
            bx += 40.0;
        }
        button(
            g,
            s,
            hits,
            (x + w - 88.0, *y, 88.0, 32.0),
            "기본으로",
            Target::Setting(SettingsAction::ResetMotion(motion.to_string())),
            false,
        );
        *y += 78.0;
    }
    *y += 12.0;
}

fn paint_themegen_engine(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    *y += 12.0;
    let providers: Vec<_> = s
        .themegen_providers
        .iter()
        .map(|provider| {
            (
                if provider.available {
                    provider.label.clone()
                } else {
                    format!("{} · 준비 안 됨", provider.label)
                },
                provider.kind == s.themegen_provider,
                SettingsAction::ThemeGenProvider(provider.kind.to_string()),
            )
        })
        .collect();
    choice_row(g, s, hits, x, y, w, "그림 생성 엔진", &providers);
    if let Some(provider) = s
        .themegen_providers
        .iter()
        .find(|provider| provider.kind == s.themegen_provider && !provider.available)
    {
        info_slab(g, x, y, w, &provider.why);
    }
    if s.themegen_provider == "nanobanana" {
        let value = if s.input == Some(SettingsInput::ThemeGenKey) {
            s.themegen_key_edit.as_str()
        } else {
            s.themegen_key_masked.as_str()
        };
        text_field(
            g,
            s,
            hits,
            caret,
            x,
            *y,
            w.min(420.0),
            "Gemini API 키",
            value,
            SettingsInput::ThemeGenKey,
            s.settings_caret,
            false,
        );
        *y += 64.0;
    }
    *y += 12.0;
}

fn paint_feedback(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    info_slab(g, x, y, w, "쓴 내용과 고른 진단 정보만 개발자 Discord로 보내요. 로그인하지 않아도 돼요.");
    text_field(
        g,
        s,
        hits,
        caret,
        x,
        *y,
        w,
        "무엇이 불편했나요",
        &s.feedback_body,
        SettingsInput::FeedbackBody,
        s.feedback_caret,
        true,
    );
    *y += 158.0;
    toggle_row(
        g,
        s,
        hits,
        x,
        y,
        w,
        "앱 버전·운영체제·프로세서 정보 함께 보내기",
        s.feedback_diag,
        SettingsAction::ToggleFeedbackDiag,
    );
    info_slab(g, x, y, w, &s.feedback_diag_line);
    if !s.feedback_sending { button(
        g,
        s,
        hits,
        (x, *y, 120.0, CTL_H),
        "피드백 보내기",
        Target::Setting(SettingsAction::SendFeedback),
        true,
    ); } else {
        draw_text(g, x, *y + 6.0, "보내는 중…", 12.0, theme::text_dim(), false);
    }
    button(
        g,
        s,
        hits,
        (x + 132.0, *y, 116.0, CTL_H),
        "저장 폴더 열기",
        Target::Setting(SettingsAction::OpenFeedbackDir),
        false,
    );
    *y += CTL_H + 16.0;
    if let Some((message, error)) = &s.feedback_delivery {
        for line in wrap_words(g, &crate::native_strings::text(message), w, 10.5) {
            draw_text(g, x, *y, &line, 10.5, if *error { theme::danger() } else { theme::text_dim() }, false);
            *y += 18.0;
        }
    }
}

/// 본진 계정 칸을 화면이 쓰는 모양으로 바꾼다. 폴링도 여기서 태운다 — 계정
/// 화면이 떠 있는 동안만 물어보면 되고, 그 밖에서는 한 번도 안 나간다.
fn home_accounts_view() -> Option<HomeAccountsView> {
    crate::homeaccounts::poll();
    let (label, value, error) = crate::homeaccounts::snapshot()?;
    let value = value.unwrap_or_default();
    let rows: Vec<AccountChoice> = value
        .accounts
        .iter()
        .filter_map(|v| {
            let id = v.get("id")?.as_str()?.to_string();
            if id.is_empty() {
                return None;
            }
            let windows: Vec<crate::UsageWindowBadge> = v
                .get("usage_windows")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|window| {
                    Some(crate::UsageWindowBadge {
                        label: window.get("label")?.as_str()?.to_string(),
                        pct: window.get("pct")?.as_f64()? as f32,
                        resets_at: window
                            .get("resets_at")
                            .and_then(serde_json::Value::as_u64),
                    })
                })
                .collect();
            let usage_windows = windows.clone();
            let usage = v.get("usage").and_then(serde_json::Value::as_f64).map(|pct| {
                crate::UsageBadge {
                    pct: pct as f32,
                    label: v
                        .get("usage_label")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    stale: v
                        .get("usage_stale")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false),
                    account_dir: id.clone(),
                    resets_at: v
                        .get("usage_resets_at")
                        .and_then(serde_json::Value::as_u64),
                    windows,
                }
            });
            let usage_state = match v
                .get("usage_state")
                .and_then(serde_json::Value::as_str)
            {
                Some("logged_out") => AccountUsageState::LoggedOut,
                _ if usage.as_ref().is_some_and(|badge| badge.stale) => AccountUsageState::Failed,
                Some("failed") => AccountUsageState::Failed,
                Some("loading") => AccountUsageState::Loading,
                Some("ready") => AccountUsageState::Ready,
                _ if usage.is_some() => AccountUsageState::Ready,
                _ => AccountUsageState::Loading,
            };
            Some(AccountChoice {
                email: v.get("email").or_else(|| v.get("sub"))
                    .and_then(|v| v.as_str()).filter(|value| value.contains('@'))
                    .unwrap_or_default().to_string(),
                login: v.get("login_status").and_then(|v| v.as_str()).map(|label| crate::settings::ClaudeLoginStatus {
                    label: label.to_string(),
                    urgent: v.get("login_urgent").and_then(|v| v.as_bool()) == Some(true),
                    relogin: v.get("relogin").and_then(|v| v.as_str()).map(|_| "account_login_required"),
                }),
                provider: AccountProvider::Claude,
                active: id == value.active,
                name: v.get("name").and_then(|x| x.as_str()).unwrap_or(&id).to_string(),
                sub: {
                    let sub = v.get("sub").and_then(|x| x.as_str()).unwrap_or("");
                    let login = v.get("login_status").and_then(|x| x.as_str()).unwrap_or("");
                    sub.strip_suffix(login).unwrap_or(sub).trim_end_matches(" · ").to_string()
                },
                sub_kind: match v.get("sub_kind").and_then(|x| x.as_str()) {
                    Some("danger") => "danger",
                    Some("faint") => "faint",
                    _ => "mute",
                },
                slot: true,
                id,
                usage,
                usage_windows,
                usage_state,
            })
        })
        .collect();
    Some(HomeAccountsView {
        label,
        accounts: Arc::new(rows),
        autoswitch: value.autoswitch,
        autoswitch_pct: value.autoswitch_pct,
        fine_threshold: value.fine_threshold,
        login: value.login,
        error,
    })
}

fn account_group(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
    provider: AccountProvider,
) {
    // Claude 계정은 **학생이 실제로 사는 기계**의 것을 다룬다. 본진이 켜져 있으면
    // 등록도 전환도 거기서 일어나야 하고, 이 기계에 등록해 봐야 한 도가 차는 곳과
    // 달라 아무 일도 안 난다(2026-09-05). codex 는 아직 로컬 그대로다.
    let home = s
        .home_accounts
        .as_ref()
        .filter(|_| provider == AccountProvider::Claude && s.account_scope_home);
    // 진행 상태는 두 곳에서 온다 — 로컬은 프로세스 셀, 본진은 그 기계가 실어
    // 보낸 문자열. 화면은 같은 모양으로 그린다. 머리에서 미리 재는 것은 로그인이
    // 도는 동안 「계정 추가」를 감추기 위해서다 — 시작 단추와 진행 안내가 한
    // 화면에 함께 서면 어느 쪽이 지금인지 읽히지 않는다.
    // 로그인은 한 번에 하나라 다른 칸(Claude·Codex)의 것까지 여기서 그리면 두 칸이 함께
    // 「진행 중」이 된다.
    let local_state = s.login_job.as_ref().filter(|job| job.provider == provider).map(|job| &job.state);
    let needs_code = match home {
        Some(h) => h.login.as_ref().is_some_and(|(_, st, _)| st == "need_code"),
        None => local_state == Some(&crate::settings::LoginState::NeedCode),
    };
    let running = match home {
        Some(h) => h.login.as_ref().is_some_and(|(_, st, _)| st == "running"),
        None => local_state == Some(&crate::settings::LoginState::Running),
    };
    let login_id = match home {
        Some(h) => h.login.as_ref().map(|(id, _, _)| id.as_str()),
        None => s.login_job.as_ref().filter(|job| job.provider == provider).map(|job| job.id.as_str()),
    };
    // 폰 로그인 임대와 본진의 Codex 작업은 이 입력 경로를 쓰지 않으므로 실제 Claude 슬롯만 앞당긴다.
    let manual_claude_login = provider == AccountProvider::Claude && login_id.is_some_and(|id| {
        if id.is_empty() { home.is_none() } else {
            home.map_or(s.accounts.as_ref(), |h| h.accounts.as_ref()).iter()
                .any(|row| row.provider == AccountProvider::Claude && row.id == id)
        }
    });
    let show_code_input = needs_code || (running && manual_claude_login);

    let add = match provider {
        AccountProvider::Claude => SettingsAction::AddClaudeAccount,
        AccountProvider::Codex => SettingsAction::AddCodexAccount,
    };
    g.queue_icon(provider.icon(), x, *y + 6.0, 18.0, theme::text_dim());
    draw_text(g, x + 26.0, *y + 5.0, provider.label(), 16.0, theme::text(), true);
    if !needs_code && !running {
        let width = crate::native_controls::button_width(g, "계정 추가", 28.0, false);
        button(g, s, hits, (x + w - width, *y, width, 28.0),
            "계정 추가", Target::Setting(add), false);
    }
    *y += 38.0;
    if provider == AccountProvider::Claude {
        if let Some(view) = s.home_accounts.as_ref() {
            choice_row(g, s, hits, x, y, w, "계정 기기", &[
                ("이 기기", !s.account_scope_home, SettingsAction::AccountScopeHome(false)),
                (view.label.as_str(), s.account_scope_home, SettingsAction::AccountScopeHome(true)),
            ]);
        }
    }
    let rows: Vec<&AccountChoice> = home.map_or(s.accounts.as_ref(), |h| h.accounts.as_ref())
        .iter().filter(|row| row.provider == provider && (provider != AccountProvider::Claude || !row.id.is_empty())).collect();
    g.rect(x, *y - 2.0, w, 1.0, theme::border());

    if let Some(h) = home {
        if let Some(why) = h.error.as_deref() {
            for line in wrap_words(g, why, w - 4.0, 10.5) {
                draw_text(g, x + 2.0, *y, &line, 10.5, theme::danger(), false);
                *y += 15.0;
            }
            *y += 3.0;
        }
    }
    let has_shared = home.is_none() && s.shared_accounts.iter().any(|a| a.provider == provider);
    if rows.is_empty() && !has_shared && home.is_none_or(|h| h.error.is_none()) {
        for line in wrap_words(g, "등록된 계정이 없어요. 위 「계정 추가」로 시작하세요.", w - 4.0, 11.0) {
            draw_text(g, x + 2.0, *y, &line, 11.0, theme::text_dim(), false);
            *y += 16.0;
        }
        *y += 8.0;
    }
    // 차례는 등록한 슬롯끼리다 — 목록에 함께 서는 기본 로그인은 차례에 없다.
    let slots: Vec<&str> = rows.iter().filter(|row| row.slot).map(|row| row.id.as_str()).collect();
    for row in rows.iter().copied() {
        let place = slots.iter().position(|id| *id == row.id).map_or((0, 0), |at| (at, slots.len()));
        account_row(g, s, hits, caret, x, y, w, row, place);
    }
    if home.is_none() {
        shared_rows(g, s, hits, x, y, w, provider, needs_code || running);
    }
    let device = s
        .login_job
        .as_ref()
        .filter(|job| job.provider == provider && job.state == crate::settings::LoginState::Running)
        .and_then(|job| job.device.clone())
        .filter(|(_, code)| !code.is_empty());
    if let Some((url, code)) = device {
        // 기기 코드는 폰에서도 넣으므로 옮겨 적기 쉽게 크게 세운다.
        *y += 4.0;
        draw_text(g, x, *y, "이 코드를 아래 주소에 입력하세요 — 폰에서 해도 돼요", 11.0, theme::attention(), false);
        *y += 20.0;
        draw_text(g, x, *y, &code, 20.0, theme::accent(), true);
        *y += 30.0;
        let shown = fit(g, &url, w, 10.5, false);
        draw_text(g, x, *y, &shown, 10.5, theme::text_mute(), false);
        *y += 20.0;
    }

    if show_code_input {
        *y += 4.0;
        for line in wrap_words(g, "브라우저에 코드가 나오면 아래에 붙여넣고 확인하세요.", w, 11.0) {
            draw_text(g, x, *y, &line, 11.0, theme::attention(), false);
            *y += 18.0;
        }
        *y += 6.0;
        text_field(g, s, hits, caret, x, *y, w, "", &s.login_code,
            SettingsInput::LoginCode, s.settings_caret, false);
        let height = crate::native_controls::CONTROL_HEIGHT;
        *y += height + 8.0;
        let actions = [
            ("붙여넣기", Target::Paste(SettingsInput::LoginCode), false),
            ("확인", Target::Setting(SettingsAction::SubmitLoginCode), true),
            ("로그인 취소", Target::Setting(SettingsAction::CancelLogin), false),
        ];
        let widths: Vec<_> = actions.iter().map(|(label, _, _)| crate::native_controls::button_width(g, label, height, true)).collect();
        let (rects, used) = crate::native_layout::flow(&widths, (x, *y, w, 0.0), height, 8.0, crate::native_layout::Align::Start);
        for ((label, target, primary), rect) in actions.into_iter().zip(rects) {
            button(g, s, hits, rect, label, target, primary);
        }
        *y += used + 10.0;
    } else if running {
        *y += 4.0;
        draw_text(g, x, *y + 9.0, "로그인 진행 중", 11.5, theme::text_dim(), false);
        button(
            g,
            s,
            hits,
            (x + w - 92.0, *y, 92.0, 31.0),
            "로그인 취소",
            Target::Setting(SettingsAction::CancelLogin),
            false,
        );
        *y += 42.0;
    } else {
        *y += 6.0;
    }
}

/// 다른 기기에만 로그인된 계정들. 줄마다 「로그인」 — 이 기기에 새 슬롯을 만들어 로그인한다.
#[allow(clippy::too_many_arguments)]
fn shared_rows(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
    provider: AccountProvider,
    busy: bool,
) {
    let adopting = s.login_job.as_ref().and_then(|job| job.adopting.as_deref());
    let rows: Vec<&SharedChoice> = s
        .shared_accounts
        .iter()
        .filter(|a| a.provider == provider && adopting != Some(a.key.as_str()))
        .collect();
    if rows.is_empty() && s.shared_error.is_none() {
        return;
    }
    *y += 6.0;
    draw_text(g, x, *y, "다른 기기에 있는 계정", 11.0, theme::text_dim(), false);
    *y += 18.0;
    if rows.is_empty() {
        if let Some(why) = s.shared_error.as_deref() {
            let why = fit(g, &format!("목록을 못 받았어요 — {why}"), w, 10.5, false);
            draw_text(g, x, *y, &why, 10.5, theme::text_mute(), false);
            *y += 22.0;
        }
        return;
    }
    let bw = 72.0;
    for a in rows {
        let brand = crate::account_brand::Brand::from_email(&a.email);
        let indent = if a.email.is_empty() { 0.0 } else { brand.width(14.0) + 6.0 };
        if indent > 0.0 {
            brand.paint(g, x, *y + (ROW_H - 14.0) / 2.0, 14.0);
        }
        flat_row(g, x + indent, *y, (w - indent).max(0.0), &a.name, &a.sub, (w - bw - 16.0 - indent).max(0.0));
        if !busy {
            button(
                g,
                s,
                hits,
                (x + w - bw, *y + (ROW_H - CTL_H) / 2.0, bw, CTL_H),
                "로그인",
                Target::Setting(SettingsAction::AdoptSharedAccount(provider, a.key.clone())),
                false,
            );
        }
        *y += ROW_H;
    }
    *y += 6.0;
}

#[allow(clippy::too_many_arguments)]
fn account_row(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
    row: &AccountChoice,
    (index, count): (usize, usize),
) {
    let editing = s.account_label_edit.as_ref()
        .is_some_and(|(provider, id, _)| *provider == row.provider && id == &row.id);
    if editing {
        text_field(g, s, hits, caret, x + 10.0, *y + 4.0, (w - 20.0).max(120.0), "별명",
            s.account_label_edit.as_ref().map(|(_, _, value)| value.as_str()).unwrap_or_default(),
            SettingsInput::AccountLabel, s.settings_caret, false);
        *y += 66.0;
        return;
    }

    let busy = s.login_job.as_ref().is_some_and(|job| matches!(job.state,
        crate::settings::LoginState::Running | crate::settings::LoginState::NeedCode))
        || s.home_accounts.as_ref().and_then(|h| h.login.as_ref())
            .is_some_and(|(_, state, _)| state == "running" || state == "need_code");
    let needs_login = row.usage_state == AccountUsageState::LoggedOut;
    let reauth = needs_login || row.login.as_ref().is_some_and(|login| login.relogin.is_some());
    let login_label = if row.email.is_empty() && !row.slot { "로그인" } else { "다시 로그인" };
    let show_slot_actions = row.slot && !busy;
    let movable = show_slot_actions && count > 1;
    let login_width = if reauth && !busy {
        crate::native_controls::button_width(g, login_label, 26.0, true) + 4.0
    } else { 0.0 };
    let actions_w = login_width + if show_slot_actions { if movable { 122.0 } else { 62.0 } } else { 0.0 };
    let separate_actions = actions_w > 0.0 && w - actions_w < 240.0;
    let login_height = if row.login.is_some() { 16.0 } else { 0.0 };
    let actions_y = *y + if separate_actions { 49.0 + login_height } else { 8.0 };
    let label_width = if separate_actions { w - 24.0 } else { w - actions_w - 24.0 };

    let lines = if needs_login { Vec::new() } else { account_usage_lines(row) };
    let usage_key = account_usage_key(row.provider, &row.id);
    let expanded = s.account_usage_expanded.contains(&usage_key);
    let visible = if expanded { lines.len() } else { lines.len().min(2) };
    let more = lines.len() > 2;
    let cols = if w >= 540.0 { 2 } else { 1 };
    let rail_y = *y + login_height + if separate_actions { 83.0 } else { 55.0 };
    let height = rail_y - *y + visible.div_ceil(cols) as f32 * crate::native_controls::QUOTA_RAIL_HEIGHT
        + if more { 28.0 } else { 8.0 };
    let rect = (x, *y, w, height);
    let selectable = !row.active && !needs_login && !busy;
    let hover = selectable && contains(rect, s.cursor);
    if hover {
        round_rect(g, x, *y + 2.0, w, height - 4.0, theme::radius_md(), theme::surface_hover());
    }
    if row.active {
        round_rect(g, x, *y + 9.0, 3.0, 32.0, 1.5, theme::accent());
    }
    if selectable {
        register_clipped(g, hits, Target::Setting(SettingsAction::SwitchAccount(row.provider, row.id.clone())),
            rect, HitCursor::Pointer);
    }
    g.hover_pointer |= hover;
    g.rect(x, *y + height - 1.0, w, 1.0, theme::border());

    let text_x = x + 12.0;
    let in_use = row.active && !needs_login;
    let badge = "사용 중";
    let badge_w = if in_use { g.measure_chrome_text(badge, 10.0, false) + 10.0 } else { 0.0 };
    let brand = (!row.email.is_empty()).then(|| crate::account_brand::Brand::from_email(&row.email));
    let brand_width = brand.map_or(0.0, |brand| brand.width(14.0) + 6.0);
    if let Some(brand) = brand { brand.paint(g, text_x, *y + 12.0, 14.0); }
    let name_x = text_x + brand_width;
    let name = fit(g, &row.name, (label_width - brand_width - badge_w).max(0.0), 13.0, true);
    draw_text(g, name_x, *y + 11.0, &name, 13.0, theme::text(), true);
    if in_use {
        let name_w = g.measure_chrome_text(&name, 13.0, true);
        draw_text(g, name_x + name_w + 8.0, *y + 14.0, badge, 10.0, theme::text_dim(), false);
    }

    let home_status = s.home_accounts.as_ref().filter(|_| row.provider == AccountProvider::Claude && s.account_scope_home)
        .and_then(|home| home.login.as_ref()).and_then(|(id, state, error)| (id == &row.id).then(|| match state.as_str() {
            "running" => "로그인 진행 중".to_string(),
            "need_code" => "코드를 기다리는 중".to_string(),
            "ok" => "로그인을 마쳤어요".to_string(),
            _ => error.clone().unwrap_or_else(|| "로그인이 실패했어요".to_string()),
        }));
    let local_status = s.login_job.as_ref().filter(|job| job.provider == row.provider && job.id == row.id)
        .map(|job| match &job.state {
            crate::settings::LoginState::Running => "로그인 진행 중".to_string(),
            crate::settings::LoginState::NeedCode => "코드를 기다리는 중".to_string(),
            crate::settings::LoginState::Ok => "로그인을 마쳤어요".to_string(),
            crate::settings::LoginState::Err(error) => error.clone(),
        });
    let login_job_status = home_status.or(local_status);
    let quota_status;
    let status: &str = if row.login.is_some() {
        &row.sub
    } else if let Some(job) = &login_job_status {
        job
    } else if needs_login {
        "로그인 필요"
    } else if row.usage_state == AccountUsageState::Failed || row.sub.is_empty() {
        quota_status = account_usage_summary(row).0;
        &quota_status
    } else {
        &row.sub
    };
    let sub_color = if row.sub_kind == "danger" && row.login.is_none() { theme::danger() } else { theme::text_dim() };
    let status = fit(g, status, label_width.max(0.0), 10.5, false);
    draw_text(g, text_x, *y + 30.0, &status, 10.5, sub_color, false);
    if let Some(login) = &row.login {
        let mut label = login_job_status.unwrap_or_else(|| login.label.clone());
        let quota = match row.usage_state {
            AccountUsageState::Loading => Some("한도 조회 중…"),
            AccountUsageState::Failed if lines.is_empty() => Some(account_usage_state_text(row.usage_state)),
            AccountUsageState::Failed => Some("이전 사용량"),
            _ => None,
        };
        if let Some(quota) = quota { label = format!("{label} · {quota}"); }
        let label = fit(g, &label, (w - 24.0).max(0.0), 11.0, login.urgent);
        draw_text(g, text_x, *y + 47.0, &label, 11.0,
            if login.urgent { theme::enforce_contrast_at(theme::danger(), theme::surface(), 4.5) } else { theme::text_dim() }, login.urgent);
    }

    let mut right = x + w - 10.0;
    if show_slot_actions {
        let remove = match row.provider {
            AccountProvider::Claude => SettingsAction::RemoveClaudeAccount(row.id.clone()),
            AccountProvider::Codex => SettingsAction::RemoveCodexAccount(row.id.clone()),
        };
        for (icon, name, action) in [
            ("trash-2", "계정 제거", remove),
            ("pencil", "별명 바꾸기", SettingsAction::FocusAccountLabel(row.provider, row.id.clone())),
        ] {
            right -= 28.0;
            mini_icon_button(g, s, hits, (right, actions_y, 26.0, 26.0), icon, name, Target::Setting(action));
        }
        if movable {
            for (direction, active, icon) in [(1, index + 1 < count, "arrow-down"), (-1, index > 0, "arrow-up")] {
                right -= 28.0;
                move_button(g, s, hits, (right, actions_y, 26.0, 26.0),
                    SettingsAction::MoveAccount(row.provider, row.id.clone(), direction), active, icon);
            }
        }
    }
    if login_width > 0.0 {
        right -= login_width;
        button(g, s, hits, (right, actions_y, login_width - 4.0, 26.0), login_label,
            Target::Setting(SettingsAction::ReauthAccount(row.provider, row.id.clone(), settings::LoginBrowser::Default)), true);
    }

    let gap = 20.0;
    let rail_width = ((w - 24.0 - (cols - 1) as f32 * gap) / cols as f32).max(0.0);
    let stale = row.usage_state == AccountUsageState::Failed || row.usage.as_ref().is_some_and(|badge| badge.stale);
    for (i, line) in lines.iter().take(visible).enumerate() {
        let px = text_x + (i % cols) as f32 * (rail_width + gap);
        let py = rail_y + (i / cols) as f32 * crate::native_controls::QUOTA_RAIL_HEIGHT;
        crate::native_controls::usage_rail(g, (px, py, rail_width, crate::native_controls::QUOTA_RAIL_HEIGHT),
            &line.label, line.pct, line.resets_at, stale);
    }
    if more {
        let label = if expanded { "모델별 사용량 접기" } else { "모델별 사용량" };
        button(g, s, hits, (text_x, *y + height - 29.0, 140.0, 24.0), label, Target::AccountUsage(usage_key), false);
    }
    *y += height;
}

#[derive(Clone)]
struct AccountUsageLine {
    label: String,
    pct: f32,
    resets_at: Option<u64>,
}

fn account_usage_lines(row: &AccountChoice) -> Vec<AccountUsageLine> {
    let mut source = row.usage_windows.clone();
    if source.is_empty() {
        if let Some(usage) = row.usage.as_ref() {
            source.push(crate::UsageWindowBadge {
                label: usage.label.clone(),
                pct: usage.pct,
                resets_at: usage.resets_at,
            });
        }
    }
    let mut out: Vec<AccountUsageLine> = ["5h", "7d"].iter().filter_map(|kind| {
        source.iter().find(|window| window.label == *kind).map(|window| AccountUsageLine {
            label: if *kind == "5h" { "5시간" } else { "7일" }.into(), pct: window.pct, resets_at: window.resets_at,
        })
    }).collect();
    let models: Vec<AccountUsageLine> = source
        .iter()
        .filter(|window| window.label != "5h" && window.label != "7d")
        .map(|window| AccountUsageLine {
            label: window
                .label
                .strip_prefix("7d ")
                .map(|model| format!("{model} · 7일"))
                .or_else(|| {
                    window
                        .label
                        .strip_prefix("5h ")
                        .map(|model| format!("{model} · 5시간"))
                })
                .unwrap_or_else(|| window.label.clone()),
            pct: window.pct,
            resets_at: window.resets_at,
        })
        .collect();
    out.extend(models);
    out
}

fn account_usage_state_text(state: AccountUsageState) -> &'static str {
    match state {
        AccountUsageState::Ready => "",
        AccountUsageState::Loading => "한도 조회 중…",
        AccountUsageState::Failed => "한도를 읽지 못했어요",
        AccountUsageState::LoggedOut => "로그인 후 사용량을 볼 수 있어요",
    }
}

fn account_usage_summary(row: &AccountChoice) -> (String, Option<f32>) {
    match (row.usage_state, row.usage.as_ref()) {
        (AccountUsageState::Ready, Some(usage)) => (
            format!("{}{:.0}%", if usage.stale { "이전 " } else { "" }, usage.pct),
            (!usage.stale).then_some(usage.pct),
        ),
        (AccountUsageState::Failed, Some(usage)) => (
            format!("이전 {:.0}% · 조회 실패", usage.pct),
            None,
        ),
        (state, _) => (account_usage_state_text(state).to_string(), None),
    }
}

fn cursor_shape_label(shape: cursor::CursorShape) -> &'static str {
    match shape {
        cursor::CursorShape::Block => "블록",
        cursor::CursorShape::Bar => "세로 막대",
        cursor::CursorShape::Underline => "밑줄",
        cursor::CursorShape::Frame => "프레임",
        cursor::CursorShape::Brackets => "괄호",
        cursor::CursorShape::TwinRails => "쌍선",
        cursor::CursorShape::Topline => "윗줄",
        cursor::CursorShape::CornerMarks => "모서리",
    }
}

#[allow(clippy::too_many_arguments)]
fn cursor_shape_grid(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
    shapes: &[(cursor::CursorShape, &str)],
) {
    let cols = if w >= 540.0 {
        3
    } else if w >= 300.0 {
        2
    } else {
        1
    };
    let gap = 8.0;
    let card_h = 64.0;
    let card_w = (w - gap * (cols - 1) as f32) / cols as f32;
    for (index, (shape, label)) in shapes.iter().copied().enumerate() {
        let col = index % cols;
        let row = index / cols;
        let rect = (
            x + col as f32 * (card_w + gap),
            *y + row as f32 * (card_h + gap),
            card_w,
            card_h,
        );
        choice_card(
            g,
            s,
            hits,
            rect,
            s.cursor_shape == shape,
            Target::Setting(SettingsAction::CursorShape(shape)),
        );
        let shown = fit(g, label, (rect.2 - 78.0).max(30.0), 12.0, s.cursor_shape == shape);
        draw_text(
            g,
            rect.0 + 12.0,
            rect.1 + 24.0,
            &shown,
            12.0,
            if s.cursor_shape == shape {
                theme::text()
            } else {
                theme::text_dim()
            },
            s.cursor_shape == shape,
        );
        cursor_sample(
            g,
            shape,
            rect.0 + rect.2 - 50.0,
            rect.1 + 17.0,
            s.cursor_thickness,
            true,
            s.terminal_prefs.cursor_rounded,
            s.cursor_color,
        );
    }
    let rows = (shapes.len() + cols - 1) / cols;
    *y += rows as f32 * card_h + rows.saturating_sub(1) as f32 * gap;
}

fn cursor_sample(
    g: &mut gpu::GpuRenderer,
    shape: cursor::CursorShape,
    x: f32,
    y: f32,
    thickness: f32,
    compact: bool,
    rounded: bool,
    color: [u8; 4],
) {
    let cw = if compact { 9.0 } else { 11.0 };
    let ch = if compact { 23.0 } else { 29.0 };
    let width = cw * 2.0;
    stroke_round(
        g,
        (x - 5.0, y - 4.0, width + 10.0, ch + 8.0),
        theme::radius_sm(),
        theme::border(),
    );
    draw_text(
        g,
        x + 2.0,
        y + 4.0,
        "가",
        if compact { 12.0 } else { 15.0 },
        theme::text_dim(),
        false,
    );
    let mut color = color;
    color[3] = if compact { 210 } else { 175 };
    kasa_gridview::overlay::paint_cursor(g, shape, (x, y, cw, ch), 2, thickness, rounded, color);
}

/// 맥 AppKit 껍데기가 이 프레임에 맞출 것 — 사이드바 줄·고른 쪽·제목·본문 폼.
#[cfg(target_os = "macos")]
pub(crate) fn appkit_frame(s: &Snapshot) -> crate::macos_ui::settings::Frame {
    let results = matching_categories(&s.query);
    let appearance = s.cat.navigation_parent() == SettingsCat::Appearance;
    crate::macos_ui::settings::Frame {
        category: s.cat,
        active: active_navigation_category(&results, s.cat),
        title: category_title(if appearance { SettingsCat::Appearance } else { s.cat }).to_owned(),
        query: s.query.clone(),
        results,
        page: appkit_page(s),
        jump: appearance_appkit::jump(s),
    }
}

/// AppKit 폼이 비워 둔 자리에 그 그림을 그린다(`Control::Canvas`). 쪽이 새 그림 자리를 쓰면 여기 한 줄을 더한다.
fn paint_canvas(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, id: &str, (x, y, w, h): Rect) {
    let _layer = theme::settings_layer(theme::settings_card());
    match id {
        // 외형 쪽 터미널 미리보기 — 누르면 미리보기 셸이 열리고 키도 받는다.
        "appearance-preview" => appearance_preview::paint_slot(g, s, hits, (x, y, w, h)),
        // 글꼴 견본 — 터미널 바탕·글자색으로 헷갈리는 글자와 한글을 그 셀 치수로 그린다.
        "terminal-sample" => {
            let mut y = y;
            terminal_font_specimen(g, x, &mut y, w, s.font_size);
        }
        "cursor-preview" => paint_cursor_preview(g, s, (x, y, w, CURSOR_PREVIEW_H)),
        _ => {}
    }
}

/// AppKit 폼으로 옮긴 쪽. 아직 안 옮긴 쪽은 `None` 이고 껍데기 안에서 wgpu 가 그린다.
/// 쪽을 옮길 때는 그 쪽 모듈에 `appkit_page` 를 두고 여기 한 줄을 더한다(design.md B 「설정 창」).
#[cfg(target_os = "macos")]
pub(crate) fn appkit_page(s: &Snapshot) -> Option<crate::macos_ui::settings::Page> {
    let mut page = match s.cat {
        SettingsCat::General => general::appkit_page(s),
        SettingsCat::Terminal | SettingsCat::Shell => terminal_appkit::appkit_page(s),
        SettingsCat::Appearance | SettingsCat::Weather | SettingsCat::Statusbar => appearance_appkit::appkit_page(s),
        SettingsCat::WindowPanes => window_panes_appkit::appkit_page(s),
        SettingsCat::Notifications => notifications_appkit::appkit_page(s),
        SettingsCat::Shortcuts => shortcuts::appkit_page(s),
        SettingsCat::Feedback => feedback_appkit::appkit_page(s),
        SettingsCat::Machines => devices_appkit::appkit_page(s),
        SettingsCat::Claude => agents_appkit::appkit_page(s),
        SettingsCat::Accounts => device_account::appkit_page(s),
        SettingsCat::Students => characters_appkit::students_page(s)?,
        SettingsCat::Theme => characters_appkit::themes_page(s),
        _ => return None,
    };
    page.note = crate::lua_config::settings_note(s.cat).or(page.note);
    Some(page)
}

pub(crate) fn category_title(cat: SettingsCat) -> &'static str {
    category_meta(cat).0
}

fn category_meta(cat: SettingsCat) -> (&'static str, &'static str, &'static str) {
    match cat {
        SettingsCat::General => (
            "앱 일반",
            "settings-general",
            "시작 위치와 파일, 스크롤의 기본값을 정합니다",
        ),
        SettingsCat::Notifications => ("알림", "settings-notifications", "이 기기의 알림과 배지, 소리를 정합니다"),
        SettingsCat::Shortcuts => ("단축키", "settings-shortcuts", "앱 동작마다 키를 보고 바꿉니다"),
        SettingsCat::Appearance => (
            "외형",
            "umbrella",
            "색과 팔레트, 모서리, 날씨, 하단바, 화면 글꼴과 배율을 맞춥니다",
        ),
        SettingsCat::Terminal => (
            "터미널",
            "settings-terminal",
            "터미널 글꼴과 글자, 커서, 선택, 키, 권한, 셸을 정합니다",
        ),
        SettingsCat::WindowPanes => (
            "창과 칸",
            "settings-window",
            "사이드바 자리, 창 투명도, 칸 여백·머리·초점, 나누기, 탭을 정합니다",
        ),
        SettingsCat::Statusbar => (
            "앱 하단바",
            "settings-statusbar",
            "보이는 정보와 순서, 색을 내 작업에 맞춥니다",
        ),
        SettingsCat::Shell => (
            "터미널",
            "terminal",
            "새 칸이 어떤 셸로 시작할지 정합니다",
        ),
        SettingsCat::Weather => (
            "날씨",
            "settings-weather",
            "창과 카드에 표시할 날씨 효과를 고릅니다",
        ),
        SettingsCat::Claude => (
            "코딩 에이전트",
            "settings-agents",
            "Claude·Codex 로그인과 쓰는 차례, 새 작업의 기본값을 정합니다",
        ),
        SettingsCat::Accounts => (
            "계정",
            "settings-account",
            "KASA 계정과 로그인 방법을 정합니다",
        ),
        SettingsCat::Machines => (
            "연결 기기",
            "settings-devices",
            "다른 기기·폰과의 연결과 카사크롬이 쓸 크롬을 정합니다",
        ),
        SettingsCat::Theme => ("캐릭터 테마", "settings-themes", "캐릭터 명단과 그림을 한 벌로 갈아낍니다"),
        SettingsCat::Students => ("캐릭터", "settings-characters", "테마를 섞어 사용할 캐릭터를 고릅니다"),
        SettingsCat::Feedback => (
            "피드백",
            "settings-feedback",
            "불편한 점을 개발자 Discord로 보냅니다",
        ),
    }
}

/// 묶음 제목. 부르는 쪽이 이어서 54 를 더하므로 제목은 그 아래쪽(첫 행 위)에 앉히고,
/// 그 아래 행들은 한 장의 묶음 카드에 올린다. 설명은 행마다 붙는 보조글로 옮겨 가고 여기선 그리지 않는다.
fn section_title(g: &mut gpu::GpuRenderer, x: f32, y: f32, title: &str, _desc: &str) {
    close_card(g);
    draw_text(g, x, y + 26.0, title, 12.0, theme::text(), true);
    open_card(g, Some(y + 54.0));
}

/// 묶음 카드. 2026-09-10 「카드 다 제거하고 플랫하게」로 행을 본문에 바로 깔았다가, Rex 설정과 나란히 본 뒤
/// 「설정색이나 그런거 비슷하게 가져오자」(2026-12-15)로 묶음마다 한 단 떠 있는 판을 되살렸다. 판은 글자 열보다
/// `pad` 만큼 바깥으로 나가 행 글자와 묶음 제목이 한 세로선에 선다. 크기는 행을 다 그려야 알아서
/// 자리만 먼저 잡고(`reserve_chrome`) 닫을 때 채운다. 카드가 열려 있는 동안 조작은 카드 판 기준 색을 읽는다.
struct SectionCard {
    slot: usize,
    top: Option<f32>,
    rows: Vec<Rect>,
    _layer: theme::SettingsLayer,
}

thread_local! {
    static CARD_COLUMN: std::cell::Cell<Option<(f32, f32, f32)>> = const { std::cell::Cell::new(None) };
    static SECTION_CARD: std::cell::RefCell<Option<SectionCard>> = const { std::cell::RefCell::new(None) };
}

/// 본문 열에서 카드를 쓰기 시작한다. 제목 없이 시작하는 행(앱 일반의 판 줄 등)도 한 장에 올린다.
fn begin_cards(g: &mut gpu::GpuRenderer, x: f32, w: f32, pad: f32) {
    SECTION_CARD.with(|card| card.borrow_mut().take());
    CARD_COLUMN.with(|column| column.set(Some((x, w, pad))));
    open_card(g, None);
}

fn end_cards(g: &mut gpu::GpuRenderer) {
    close_card(g);
    CARD_COLUMN.with(|column| column.set(None));
}

fn open_card(g: &mut gpu::GpuRenderer, top: Option<f32>) {
    if CARD_COLUMN.with(|column| column.get()).is_none() { return; }
    close_card(g);
    let slot = g.reserve_chrome();
    let layer = theme::settings_layer(theme::settings_card());
    SECTION_CARD.with(|card| *card.borrow_mut() = Some(SectionCard { slot, top, rows: Vec::new(), _layer: layer }));
}

/// 열린 카드에 행 하나를 싣는다. 실었으면 행 밑줄은 카드가 닫을 때 행 사이에만 긋는다.
fn card_row(rect: Rect) -> bool {
    SECTION_CARD.with(|card| card.borrow_mut().as_mut().map(|card| card.rows.push(rect)).is_some())
}

fn close_card(g: &mut gpu::GpuRenderer) {
    let Some(card) = SECTION_CARD.with(|card| card.borrow_mut().take()) else { return };
    let Some((x, w, pad)) = CARD_COLUMN.with(|column| column.get()) else { return };
    let (Some(first), Some(last)) = (card.rows.first(), card.rows.last()) else { return };
    // 위아래는 첫 행 윗변·끝 행 밑변 — 행 안 여백이 카드 안쪽이다. 6px 를 더 두니 바로 뒤에 붙는 단추를 카드가 덮었다.
    let top = card.top.map_or(first.1, |top| top.min(first.1));
    let bottom = last.1 + last.3;
    let radius = theme::radius_md() * 1.2;
    g.fill_reserved(card.slot, (x - pad, top, w + pad * 2.0, bottom - top), radius, theme::settings_card());
    for row in &card.rows[..card.rows.len() - 1] {
        g.rect(row.0, row.1 + row.3 - 1.0, row.2, 1.0, theme::with_alpha(theme::border(), 45));
    }
}

/// 플랫 행 하나: 왼쪽 이름(+보조글), 아래 얇은 선. 조작은 부르는 쪽이 오른쪽에 얹는다.
/// 돌려주는 값은 행 사각형.
fn flat_row(g:&mut gpu::GpuRenderer,x:f32,y:f32,w:f32,label:&str,hint:&str,text_w:f32)->Rect {
    let rect=(x,y,w,ROW_H);
    let inset = if theme::in_settings_layer() { 0.0 } else { crate::native_controls::CONTROL_PADDING_X };
    let label=fit(g,label,(text_w-inset).max(0.0),13.0,false);
    if hint.is_empty() {
        let m=g.chrome_text_metrics(&label,13.0,false);
        let (_,ty)=m.centered_origin((x,y,text_w,ROW_H),g.scale());
        draw_text(g,x+inset,ty,&label,13.0,theme::text(),false);
    } else {
        let hint=fit(g,hint,(text_w-inset).max(0.0),11.0,false);
        draw_text(g,x+inset,y+9.0,&label,13.0,theme::text(),false);
        draw_text(g,x+inset,y+28.0,&hint,11.0,theme::text_dim(),false);
    }
    if !card_row(rect) {
        g.rect(x+inset,y+ROW_H-1.0,(w-inset*2.0).max(0.0),1.0,theme::with_alpha(theme::border(),45));
    }
    rect
}

fn choice_row<T: AsRef<str>>(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
    label: &'static str,
    cells: &[(T, bool, SettingsAction)],
) {
    choice_row_with_id(g, s, hits, x, y, w, label, DropdownId::Choice(label), "선택", cells);
}

fn seg_row(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
    label: &str,
    cells: &[(&str, bool, SettingsAction)],
) {
    let label_w = g.measure_chrome_text(&crate::native_strings::text(label), 13.0, false)
        + crate::native_controls::CONTROL_PADDING_X + 1.0;
    let weather = cells.iter().any(|(_, _, action)| matches!(action, SettingsAction::Weather(_)));
    let controls_w = if weather {
        cells.iter().map(|&(label, on, ref action)| weather_choice_width(g, label, on, action)).sum::<f32>()
    } else {
        cells.iter().map(|(label, active, _)| {
            g.measure_chrome_text(&crate::native_strings::text(label), 13.0, *active) + 20.0
        }).sum::<f32>()
    } + WEATHER_CHOICE_GAP * cells.len().saturating_sub(1) as f32;
    let stacked = label_w + controls_w + 13.0 > w;
    if stacked {
        row_label(g, x, y, label);
        segmented(g, s, hits, x, *y, w, cells);
        *y += CTL_H + 10.0;
    } else {
        flat_row(g, x, *y, w, label, "", label_w);
        let control_x = x + w - controls_w;
        segmented(g, s, hits, control_x, *y + (ROW_H - CTL_H) / 2.0, x + w - control_x, cells);
        *y += ROW_H;
    }
}

fn choice_row_with_id<T: AsRef<str>>(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
    label: &str,
    id: DropdownId,
    fallback: &str,
    cells: &[(T, bool, SettingsAction)],
) {
    if cells.is_empty() {
        return;
    }
    let value = cells.iter().find(|(_, selected, _)| *selected)
        .map_or(fallback, |(label, _, _)| label.as_ref());
    dropdown_control(g, s, hits, x, y, w, label, value, &id, || {
        cells.iter().map(|(label, selected, action)|
            (label.as_ref().to_owned(), *selected, Target::Setting(action.clone()))).collect()
    });
}

fn terminal_font_specimen(g: &mut gpu::GpuRenderer, x: f32, y: &mut f32, w: f32, font_size: f32) {
    let font_scale = font_size.clamp(11.0, 18.0) / font_size;
    let rows = ["kasaterm ~/repo $ git status", "0O 1lI {}[] => != ~ 가나다 한글 폭"].map(|line| {
        let mut cells = Vec::new();
        for ch in line.chars() {
            cells.push(kasa_bridge::screen::Cell { ch, ..kasa_bridge::screen::Cell::blank() });
            if kasa_gridview::renderer::is_wide_char(ch) {
                cells.push(kasa_bridge::screen::Cell { ch: '\0', ..kasa_bridge::screen::Cell::blank() });
            }
        }
        cells
    });
    let rect = (x, *y + 8.0, w, g.cell_h * font_scale * rows.len() as f32 + 20.0);
    let _app = theme::without_settings_layer();
    crate::native_controls::panel(g, rect, theme::pane_bg());
    let ink = theme::enforce_min_contrast(theme::fg(), theme::pane_bg());
    g.push_clip(rect.0 + 10.0, rect.1, (rect.2 - 20.0).max(0.0), rect.3);
    g.draw_terminal_sample(&rows, (rect.0 + 14.0, rect.1 + 10.0), font_scale, ink);
    g.pop_clip();
    *y = rect.1 + rect.3 + 8.0;
}

/// 칩·카드 묶음 위의 이름. 위 행의 밑줄에서 한 칸 띄운다.
fn row_label(g: &mut gpu::GpuRenderer, x: f32, y: &mut f32, label: &str) {
    *y += 10.0;
    draw_text(g, x, *y, label, 13.0, theme::text_dim(), false);
    *y += 20.0;
}

fn info_slab(g: &mut gpu::GpuRenderer, x: f32, y: &mut f32, w: f32, text: &str) {
    plain_hint(g, x, y, w, text);
}

fn toggle_row(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
    label: &str,
    on: bool,
    action: SettingsAction,
) {
    toggle_row_hint(g, s, hits, x, y, w, label, "", on, action);
}

/// 이름표 밑에 작은 설명이 붙는 토글 줄.
fn toggle_row_hint(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
    label: &str,
    hint: &str,
    on: bool,
    action: SettingsAction,
) {
    let inset = if theme::in_settings_layer() { 0.0 } else { crate::native_controls::CONTROL_PADDING_X };
    let text_w=(w - 56.0 - inset * 2.0).max(1.0);
    let labels=wrap_text(g,&crate::native_strings::text(label),text_w,13.0);
    let hints=if hint.is_empty(){Vec::new()}else{wrap_text(g,&crate::native_strings::text(hint),text_w,11.0)};
    let text_h=labels.len() as f32*20.0+hints.len() as f32*18.0;
    let height=(text_h+20.0).max(ROW_H);
    let rect=(x,*y,w,height);let ty=*y+(height-text_h)/2.0;
    // 줄 칸(20·18)이 글자보다 높다 — 윗변에 붙이면 같은 줄의 스위치보다 글자가 위로 뜬다.
    let mut line_y = ty;
    for (lines, size, step, color) in [(&labels, 13.0, 20.0, theme::text()), (&hints, 11.0, 18.0, theme::text_dim())] {
        for (line, _) in lines {
            let (_, top) = g.chrome_text_metrics(line, size, false).centered_origin((x, line_y, text_w, step), g.scale());
            draw_text(g, x + inset, top, line, size, color, false);
            line_y += step;
        }
    }
    if !card_row(rect) {
        g.rect(x+inset,*y+height-1.0,(w-inset*2.0).max(0.0),1.0,theme::with_alpha(theme::border(),45));
    }
    let hover = contains(rect, s.cursor);
    let toggle = (x + w - inset - 44.0, *y + (height - 26.0) / 2.0, 44.0, 26.0);
    let (fill, line, _) = crate::native_controls::settings_button_colors(
        crate::native_controls::Style { active: on, ..Default::default() }, hover,
    );
    round_rect(g, toggle.0, toggle.1, toggle.2, toggle.3, 13.0, fill);
    stroke_round(g, toggle, 13.0, line);
    let diameter = if on { 20.0 } else { 14.0 };
    let pad = (toggle.3 - diameter) / 2.0;
    let thumb_x = if on { toggle.2 - diameter - pad } else { pad };
    round_rect(g, toggle.0 + thumb_x, toggle.1 + pad, diameter, diameter, diameter / 2.0, theme::control_knob(fill));
    register_clipped(g,hits,Target::Setting(action),rect,HitCursor::Pointer);g.hover_pointer|=hover;*y+=height;
}

const WEATHER_CHOICE_GAP: f32 = 4.0;

fn weather_control_fill() -> [u8; 4] {
    crate::native_controls::settings_button_colors(Default::default(), false).0
}

fn weather_edge_bit(action: &SettingsAction) -> Option<u8> {
    if let SettingsAction::Weather(crate::weather::model::Change::StateEdge(_, bit)) = action {
        Some(*bit)
    } else {
        None
    }
}

fn weather_choice_width(g: &mut gpu::GpuRenderer, label: &str, on: bool, action: &SettingsAction) -> f32 {
    let text = g.measure_chrome_text(&crate::native_strings::text(label), 13.0, on);
    text + if weather_edge_bit(action).is_some() { 34.0 } else { 22.0 }
}

fn paint_weather_edge_glyph(g: &mut gpu::GpuRenderer, x: f32, y: f32, bit: u8, ink: [u8; 4]) {
    let rect = (x, y, 15.0, 11.0);
    stroke_round(g, rect, 2.0, theme::with_alpha(ink, 105));
    let edge = match bit {
        1 => (x + 3.0, y, 9.0, 2.0),
        4 => (x + 3.0, y + 9.0, 9.0, 2.0),
        8 => (x, y + 3.0, 2.0, 5.0),
        _ => (x + 13.0, y + 3.0, 2.0, 5.0),
    };
    g.rect(edge.0, edge.1, edge.2, edge.3, ink);
}

fn weather_choices(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    rect: Rect,
    cells: &[(&str, bool, SettingsAction)],
) {
    let (x, y, w, h) = rect;
    let widths: Vec<f32> = cells.iter().map(|(label, on, action)| weather_choice_width(g, label, *on, action)).collect();
    let content_w = widths.iter().sum::<f32>();
    let gaps = WEATHER_CHOICE_GAP * (cells.len() - 1) as f32;
    if w <= gaps { return; }
    let scale = ((w - gaps) / content_w).min(1.0);
    let mut left = x + w - gaps - content_w * scale;
    for ((label, selected, action), width) in cells.iter().zip(widths) {
        let width = width * scale;
        let rect = (left, y, width, h);
        let hover = contains(rect, s.cursor);
        let (fill, line, ink) = crate::native_controls::settings_button_colors(
            crate::native_controls::Style { active: *selected, ..Default::default() }, hover,
        );
        let radius = crate::native_controls::capsule_radius(rect);
        round_rect(g, rect.0, rect.1, rect.2, rect.3, radius, fill);
        if *selected || hover {
            stroke_round(g, rect, radius, line);
        }
        let glyph = weather_edge_bit(action).filter(|_| width >= 36.0);
        let label_x = left + if glyph.is_some() { 19.0 } else { 0.0 };
        let label_width = width - (label_x - left);
        if let Some(bit) = glyph {
            paint_weather_edge_glyph(g, left + 6.0, y + (h - 11.0) / 2.0, bit, ink);
        }
        let shown = fit(g, label, label_width - 8.0, 13.0, *selected);
        g.centered_chrome_text((label_x, y, label_width, h), &shown,
            gpu::DrawOpts { font_size: 13.0, color: ink, bold: *selected, italic: false });
        register_clipped(g, hits, Target::Setting(action.clone()), rect, HitCursor::Pointer);
        g.hover_pointer |= hover;
        left += width + WEATHER_CHOICE_GAP;
    }
}

fn segmented(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: f32,
    w: f32,
    cells: &[(&str, bool, SettingsAction)],
) {
    if cells.is_empty() || w <= 4.0 {
        return;
    }
    if cells.iter().any(|(_, _, action)| matches!(action, SettingsAction::Weather(_))) {
        weather_choices(g, s, hits, (x, y, w, CTL_H), cells);
        return;
    }
    let widths: Vec<f32> = cells
        .iter()
        .map(|(label, selected, _)| g.measure_chrome_text(&crate::native_strings::text(label), 13.0, *selected) + 20.0)
        .collect();
    let content_w = widths.iter().sum::<f32>();
    let gaps = WEATHER_CHOICE_GAP * cells.len().saturating_sub(1) as f32;
    if w <= gaps {
        return;
    }
    let scale = ((w - gaps) / content_w).min(1.0);
    let mut cx = x + w - gaps - content_w * scale;
    for ((label, selected, action), preferred_w) in cells.iter().zip(widths) {
        let label = crate::native_strings::text(label);
        let cw = preferred_w * scale;
        let rect = (cx, y, cw, CTL_H);
        cx += cw + WEATHER_CHOICE_GAP;
        let hover = contains(rect, s.cursor);
        let (fill, line, ink) = crate::native_controls::settings_button_colors(
            crate::native_controls::Style { active: *selected, ..Default::default() }, hover,
        );
        let radius = crate::native_controls::capsule_radius(rect);
        round_rect(g, rect.0, rect.1, rect.2, rect.3, radius, fill);
        if *selected || hover {
            stroke_round(g, rect, radius, line);
        }
        let shown = fit(g, &label, cw - 8.0, 13.0, *selected);
        g.centered_chrome_text(rect,&shown,gpu::DrawOpts {
            font_size:13.0,color:ink,bold:*selected,italic:false,
        });
        register_clipped(g, hits, Target::Setting(action.clone()), rect, HitCursor::Pointer);
        g.hover_pointer |= hover;
    }
}

fn chips_owned(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
    cells: Vec<(String, bool, SettingsAction)>,
) {
    let mut cx = x;
    let mut cy = *y;
    for (label, selected, action) in cells {
        let cw = (g.measure_chrome_text(&label, 12.0, selected) + 22.0).min(w);
        if cx + cw > x + w && cx > x {
            cx = x;
            cy += 30.0;
        }
        let rect = (cx, cy, cw, 24.0);
        choice_card_with_radius(g, s, hits, rect, selected, Target::Setting(action), chip_radius());
        // 반 픽셀을 더 준다. 칸 너비를 같은 함수로 재 놓고 그 값으로 다시 자르는데,
        // 두 번의 재기가 소수점에서 갈리면 딱 맞는 이름이 「Ma…」로 잘린다(실측).
        let shown = fit(g, &label, rect.2 - 21.5, 12.0, selected);
        draw_text(
            g,
            rect.0 + 11.0,
            rect.1 + 5.5,
            &shown,
            12.0,
            if selected {
                theme::enforce_contrast_at(theme::accent(), theme::lerp(theme::surface(), theme::accent(), 0.14), 4.5)
            } else {
                theme::text_dim()
            },
            selected,
        );
        cx += cw + 6.0;
    }
    *y = cy + 36.0;
}

/// 선택 상자에 뜨는 값 이름. 「terminal」·「system」·빈 값은 사람 말로 바꾼다.
/// 테마 표의 영어 이름(값이자 웹 설정의 키라 못 바꾼다)을 설정 화면에 보일 이름으로.
fn preset_label(name: &str) -> &str {
    match name {
        "blue" => "파랑",
        "green" => "초록",
        "orange" => "주황",
        "purple" => "보라",
        "pink" => "분홍",
        "Rounded" => "둥글게",
        "Sharp" => "각지게",
        "Pixel" => "픽셀",
        "Off" => "끔",
        "Low" => "낮게",
        "Default" => "기본",
        "High" => "높게",
        other => other,
    }
}

fn ui_font_label(value: &str) -> String {
    match value {
        "" | "terminal" => "터미널 글꼴 그대로".to_string(),
        "system" => "시스템 고딕".to_string(),
        other => other.to_string(),
    }
}

/// 선택 상자에 들어갈 항목들: (보이는 이름, 지금 골라진 것인지, 고르면 할 일).
fn dropdown_items(s: &Snapshot, id: &DropdownId) -> Vec<DropdownItem> {
    use crate::weather::{condition::WeatherCondition, indicator::Phase, model::Change};

    let items: Vec<_> = match id {
        DropdownId::Choice(_) | DropdownId::DeviceIcon(_) | DropdownId::FallbackOrder(_) => return Vec::new(),
        DropdownId::WeatherPhase => return Phase::ALL.into_iter().map(|phase| (
            phase.label().to_owned(), phase == s.weather_phase, Target::WeatherPhase(phase),
        )).collect(),
        DropdownId::WeatherCondition(phase) => {
            let current = s.weather.indicator(*phase).weather;
            std::iter::once(None).chain(WeatherCondition::ALL.iter().copied().map(Some))
                .map(|condition| (
                    condition.map_or("날씨 없음", |value| value.label()).to_owned(),
                    condition == current,
                    SettingsAction::Weather(Change::StateWeather(*phase, condition)),
                )).collect()
        }
        DropdownId::UiFont => {
            let custom = !matches!(s.ui_font.as_str(), "" | "terminal" | "system");
            let mut items = vec![
                (
                    ui_font_label("terminal"),
                    !custom && s.ui_font != "system",
                    SettingsAction::UiFont("terminal".to_string()),
                ),
                (
                    ui_font_label("system"),
                    s.ui_font == "system",
                    SettingsAction::UiFont("system".to_string()),
                ),
            ];
            items.extend(s.ui_fonts.iter().map(|f| {
                (
                    f.clone(),
                    custom && crate::onboarding::ui_font_matches(&s.ui_font, f),
                    SettingsAction::UiFont(f.clone()),
                )
            }));
            items
        }
        DropdownId::SystemPalette(light) => {
            let light = *light;
            let current = if light { &s.system_light } else { &s.system_dark };
            s.palettes
                .iter()
                .filter(|palette| palette.key != "system")
                .map(|palette| {
                    (
                        palette.label.clone(),
                        &palette.key == current,
                        SettingsAction::ThemeSystemSlot(light, palette.key.clone()),
                    )
                })
                .collect()
        }
        DropdownId::FallbackFont => crate::onboarding::terminal_fallback_fonts().into_iter()
            .filter(|font| !s.terminal_text.fallbacks.contains(font))
            .map(|font| (font.clone(), false, SettingsAction::TerminalText(crate::terminal_text::Change::AddFallback(font))))
            .collect(),
        DropdownId::TerminalFont => {
            let (fonts, current) = s.onboarding.terminal_fonts();
            terminal_font_families(fonts, current)
                .into_iter()
                .map(|font| (font.to_string(), Some(font) == current, SettingsAction::TerminalFont(font.to_string())))
                .collect()
        }
    };
    items.into_iter().map(|(label, selected, action)| (label, selected, Target::Setting(action))).collect()
}

/// 예전 설정이 가족 이름 대신 파일의 스타일 이름을 저장한 경우에도 현재 선택을 숨기지 않는다.
fn terminal_font_families<'a>(fonts: &'a [String], current: Option<&str>) -> Vec<&'a str> {
    const STYLE: [&str; 13] = [
        "thin", "extralight", "ultralight", "light", "medium", "semibold", "demibold",
        "bold", "extrabold", "ultrabold", "black", "heavy", "italic",
    ];
    let styled = |font: &str| {
        let lower = font.to_ascii_lowercase();
        let tail = lower.rsplit(['-', ' ']).next().unwrap_or("");
        lower.contains("italic")
            || ((lower.contains('-') || lower.contains(' ')) && STYLE.iter().any(|style| tail == *style))
    };
    fonts
        .iter()
        .map(String::as_str)
        .filter(|font| Some(*font) == current || !styled(font))
        .collect()
}

const DROPDOWN_FIELD_W: f32 = 260.0;
const DROPDOWN_ITEM_H: f32 = 28.0;
const DROPDOWN_VISIBLE_ITEMS: f32 = 8.0;

/// 라벨 왼쪽, 오른쪽에 닫힌 선택 상자 한 줄. 펼쳐져 있으면 자리를 기록해 두고
/// 팝업은 `paint()` 끝에서 맨 위에 그린다.
#[allow(clippy::too_many_arguments)]
fn dropdown_row(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
    label: &str,
    value: &str,
    id: DropdownId,
) {
    dropdown_control(g, s, hits, x, y, w, label, value, &id, || dropdown_items(s, &id));
}

fn dropdown_control(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
    label: &str,
    value: &str,
    id: &DropdownId,
    items: impl FnOnce() -> Vec<DropdownItem>,
) {
    let ideal_width = match id {
        DropdownId::Choice(_) | DropdownId::DeviceIcon(_) => 184.0,
        _ => DROPDOWN_FIELD_W,
    };
    let fw = ideal_width.min(w * 0.55).max(120.0).min(w);
    let label_width=g.measure_chrome_text(&crate::native_strings::text(label),13.0,false)+crate::native_controls::CONTROL_PADDING_X;
    let stacked=label_width+fw+12.0>w;
    let mut row_h=ROW_H;
    let rect=if stacked {
        let lines=wrap_text(g,&crate::native_strings::text(label),w,13.0);
        for(i,(line,_))in lines.iter().enumerate(){draw_text(g,x,*y+6.0+i as f32*20.0,line,13.0,theme::text(),false);}
        let offset=lines.len() as f32*20.0+12.0;row_h=offset+CTL_H+12.0;
        (x,*y+offset,w,CTL_H)
    }else{
        flat_row(g,x,*y,w,label,"",w-fw-12.0);
        (x+w-fw,*y+(ROW_H-CTL_H)/2.0,fw,CTL_H)
    };
    let open = s.dropdown.as_ref() == Some(id);
    let hover = contains(rect, s.cursor);
    let is_weather = matches!(id, DropdownId::WeatherPhase | DropdownId::WeatherCondition(_));
    if is_weather {
        let radius = crate::native_controls::capsule_radius(rect);
        round_rect(g, rect.0, rect.1, rect.2, rect.3, radius,
            if hover { theme::surface_hover() } else { weather_control_fill() });
        if open { stroke_round(g, rect, radius, theme::with_alpha(theme::accent(), 145)); }
    } else {
        crate::native_controls::field(g,rect,open);
    }
    let icon = if let DropdownId::WeatherCondition(phase) = id {
        s.weather.indicator(*phase).weather.map(weather_icon)
    } else {
        None
    };
    if let Some(icon) = icon {
        g.queue_icon(icon, rect.0 + 10.0, rect.1 + (rect.3 - 16.0) / 2.0, 16.0, theme::text_dim());
    }
    let pad = if icon.is_some() { 34.0 } else { 12.0 };
    let shown=fit(g,&crate::native_strings::text(value),(rect.2 - pad - 30.0).max(0.0),13.0,false);
    let m=g.chrome_text_metrics(&shown,13.0,false);
    let (_,ty)=m.centered_origin(rect,g.scale());
    draw_text(g,rect.0+pad,ty,&shown,13.0,theme::text(),false);
    g.queue_icon(if open {"chevron-up"}else{"chevron-down"},rect.0+rect.2-25.0,rect.1+(rect.3-14.0)/2.0,14.0,theme::text_dim());
    register_clipped(g, hits, Target::Dropdown(id.clone()), rect, HitCursor::Pointer);
    g.hover_pointer |= hover;
    if open && g.clip_hit(rect).is_some() {
        PAINT_FEEDBACK.with(|feedback| {
            feedback.borrow_mut().dropdown = Some(DropdownMenu { anchor: rect, items: items() });
        });
    }
    *y += row_h;
}

/// 펼친 목록. 본문 클립 바깥에서, 모든 것 위에 그린다. 바깥 전체에 「닫기」 판정을
/// 먼저 깔고 항목 판정을 그 위에 얹어, 어디를 눌러도 닫히되 항목은 항목으로 먹는다.
/// 돌려주는 값은 목록의 최대 스크롤.
fn paint_dropdown_popup(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    menu: DropdownMenu,
) -> (f32, Option<Rect>) {
    let DropdownMenu { anchor, items } = menu;
    if items.is_empty() {
        return (0.0, None);
    }
    register(hits, Target::DropdownDismiss, s.area, HitCursor::Arrow);
    let pad = 6.0;
    let full_h = items.len() as f32 * DROPDOWN_ITEM_H + pad * 2.0;
    let max_h = DROPDOWN_VISIBLE_ITEMS * DROPDOWN_ITEM_H + pad * 2.0;
    let area_bottom = s.area.1 + s.area.3 - 8.0;
    let below = area_bottom - (anchor.1 + anchor.3 + 4.0);
    let above = anchor.1 - 4.0 - (s.area.1 + 8.0);
    let (h, top) = if below >= full_h.min(max_h) || below >= above {
        let h = full_h.min(max_h).min(below.max(DROPDOWN_ITEM_H + pad * 2.0));
        (h, anchor.1 + anchor.3 + 4.0)
    } else {
        let h = full_h.min(max_h).min(above.max(DROPDOWN_ITEM_H + pad * 2.0));
        (h, anchor.1 - 4.0 - h)
    };
    let widest = items.iter().map(|(label, selected, _)| {
        g.measure_chrome_text(&crate::native_strings::text(label), 12.0, *selected)
    }).fold(0.0_f32, f32::max);
    let width = (widest + 54.0).max(anchor.2).min(420.0).min((s.area.2 - 16.0).max(anchor.2));
    let left = (anchor.0 + anchor.2 - width).max(s.area.0 + 8.0);
    let panel = (left, top, width, h);
    let scroll_max = (full_h - h).max(0.0);
    let scroll = s.dropdown_scroll.clamp(0.0, scroll_max);

    // 그림자 — 살짝 큰 반투명 판을 아래로 밀어 띄운다.
    round_rect(
        g,
        panel.0 - 1.0,
        panel.1 + 2.0,
        panel.2 + 2.0,
        panel.3 + 2.0,
        ctrl_radius() + 1.0,
        theme::with_alpha([0, 0, 0, 255], 46),
    );
    round_rect(g, panel.0, panel.1, panel.2, panel.3, ctrl_radius(), theme::surface());
    stroke_round(g, panel, ctrl_radius(), theme::border());

    g.push_clip(panel.0 + 1.0, panel.1 + 1.0, panel.2 - 2.0, panel.3 - 2.0);
    let mut iy = panel.1 + pad - scroll;
    for (label, selected, target) in items {
        let rect = (panel.0 + pad, iy, panel.2 - pad * 2.0, DROPDOWN_ITEM_H);
        iy += DROPDOWN_ITEM_H;
        if rect.1 + rect.3 < panel.1 || rect.1 > panel.1 + panel.3 {
            continue;
        }
        let hover = contains(rect, s.cursor) && contains(panel, s.cursor);
        if hover || selected {
            round_rect(
                g,
                rect.0,
                rect.1,
                rect.2,
                rect.3,
                theme::radius_sm(),
                if selected {
                    theme::surface_active()
                } else {
                    theme::surface_hover()
                },
            );
        }
        let shown = fit(g, &crate::native_strings::text(&label), rect.2 - 40.0, 12.0, selected);
        draw_text(
            g,
            rect.0 + 12.0,
            rect.1 + 7.0,
            &shown,
            12.0,
            if selected { theme::text() } else { theme::text_dim() },
            selected,
        );
        if selected {
            g.queue_icon(
                "check",
                rect.0 + rect.2 - 22.0,
                rect.1 + 7.5,
                13.0,
                theme::accent(),
            );
        }
        register_clipped(g, hits, target, rect, HitCursor::Pointer);
        g.hover_pointer |= hover;
    }
    g.pop_clip();
    if scroll_max > 0.0 {
        let track_h = panel.3 - pad * 2.0;
        let thumb_h = (track_h * h / full_h).clamp(18.0, track_h);
        let thumb_y = panel.1 + pad + (track_h - thumb_h) * (scroll / scroll_max);
        round_rect(
            g,
            panel.0 + panel.2 - 6.0,
            thumb_y,
            3.0,
            thumb_h,
            1.5,
            theme::with_alpha(theme::text_dim(), 120),
        );
    }
    (scroll_max, Some(panel))
}

#[allow(clippy::too_many_arguments)]
fn range_row(
    g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32,
    label: &str, setting: RangeSetting, saved_value: u32,
) {
    let value = s.range_drag.filter(|drag| drag.setting == setting).map_or(saved_value, |drag| drag.value);
    let (min, max) = setting.bounds();
    let control_width = (w * 0.52).clamp(100.0, 370.0).min(w.max(0.0));
    let value_w = 54.0;
    flat_row(g, x, *y, w, label, "", (w - control_width - 14.0).max(0.0));
    let control_x = x + w - control_width;
    let center = *y + ROW_H * 0.5;
    let slider = (control_x, center - CTL_H * 0.5, (control_width - value_w).max(0.0), CTL_H);
    let (start, span) = range_track(slider);
    let fraction = (value.clamp(min, max) - min) as f32 / (max - min) as f32;
    let position = start + span * fraction;
    let accent = theme::accent();
    round_rect(g, start, center - 2.5, span, 5.0, 2.5, theme::surface_active());
    round_rect(g, start, center - 2.5, span * fraction, 5.0, 2.5, accent);
    round_rect(g, position - 6.0, center - 6.0, 12.0, 12.0, 6.0, accent);
    let shown = format!("{value}{}", setting.unit());
    let label_rect = (x + w - value_w, center - CTL_H * 0.5, value_w, CTL_H);
    g.centered_chrome_text(label_rect, &shown, gpu::DrawOpts {
        font_size: 13.0, color: theme::text(), bold: true, italic: false,
    });
    if slider.2 >= 24.0 {
        register_clipped(g, hits, Target::Range(setting, value), slider, HitCursor::Pointer);
        g.hover_pointer |= contains(slider, s.cursor);
    }
    *y += ROW_H;
}

fn ordered_stepper_row<T: PartialOrd>(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
    label: &str,
    value_label: &str,
    current: T,
    choices: impl Iterator<Item = (T, SettingsAction)>,
) {
    let mut minus = None;
    let mut plus = None;
    for (value, action) in choices {
        if value < current {
            minus = Some(action);
        } else if value > current {
            plus = Some(action);
            break;
        }
    }
    stepper_row(g, s, hits, x, y, w, label, value_label, minus, plus);
}

fn stepper_row(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: &mut f32,
    w: f32,
    label: &str,
    value: &str,
    minus: impl Into<Option<SettingsAction>>,
    plus: impl Into<Option<SettingsAction>>,
) {
    let [minus, plus] = [minus.into(), plus.into()];
    let weather = [&minus, &plus].into_iter().any(|action| matches!(action, Some(SettingsAction::Weather(_))));
    let gap = if weather { WEATHER_CHOICE_GAP } else { 0.0 };
    let button_w = CTL_H;
    let value = crate::native_strings::text(value);
    let value_w = (w * 0.30).clamp(48.0, 90.0);
    let control_w = button_w * 2.0 + value_w + gap * 2.0;
    flat_row(g, x, *y, w, label, "", (w - control_w - 12.0).max(0.0));
    let boxr = (x + w - control_w, *y + (ROW_H - CTL_H) / 2.0, control_w, CTL_H);
    if weather {
        round_rect(g, boxr.0 + button_w + gap, boxr.1, value_w, CTL_H,
            CTL_H / 2.0, weather_control_fill());
    } else {
        crate::native_controls::field(g, boxr, false);
    }
    for (offset, sign, action) in [
        (0.0, "−", minus),
        (button_w + value_w + gap * 2.0, "+", plus),
    ] {
        let rect = (boxr.0 + offset, boxr.1, button_w, CTL_H);
        let color = if let Some(action) = action {
            let hover = contains(rect, s.cursor);
            if weather {
                round_rect(g, rect.0, rect.1, rect.2, rect.3,
                    crate::native_controls::capsule_radius(rect),
                    if hover { theme::surface_active() } else { weather_control_fill() });
            } else if hover {
                round_rect(g, rect.0, rect.1, rect.2, rect.3, ctrl_radius(), theme::surface_hover());
            }
            register_clipped(g, hits, Target::Setting(action), rect, HitCursor::Pointer);
            g.hover_pointer |= hover;
            theme::text()
        } else {
            theme::text_dim()
        };
        g.centered_chrome_text(rect, sign, gpu::DrawOpts {
            font_size: 13.0, color, bold: false, italic: false,
        });
    }
    let value = fit(g, &value, value_w - 8.0, 13.0, false);
    g.centered_chrome_text((boxr.0 + button_w + gap, boxr.1, value_w, CTL_H), &value, gpu::DrawOpts {
        font_size: 13.0, color: theme::text(), bold: false, italic: false,
    });
    *y += ROW_H;
}

fn text_field_bounds(x: f32, y: f32, w: f32, has_label: bool, multiline: bool) -> Rect {
    if multiline { (x, y + if has_label { 20.0 } else { 0.0 }, w, 132.0) }
    else if !has_label { (x, y, w, CTL_H) }
    else {
        let field_w = (w * 0.45).max(160.0).min(w);
        (x + w - field_w, y + (ROW_H - CTL_H) / 2.0, field_w, CTL_H)
    }
}

/// 칸의 예시 글. 「부를 이름」은 비웠을 때 실제로 불릴 호칭을 보인다 — 「기본 호칭」만으로는 뭐라고 불리는지 몰랐다.
fn placeholder_for(s: &Snapshot, field: SettingsInput) -> String {
    match field {
        SettingsInput::CharacterUserName => format!("비워 두면 {}", s.user_title),
        _ => field_placeholder(field).to_string(),
    }
}

fn field_placeholder(field: SettingsInput) -> &'static str {
    match field {
        SettingsInput::Search => "검색…",
        SettingsInput::MachineLabel => "예: 작업용 미니",
        SettingsInput::MachineAddress => "SSH 별칭 또는 http(s) 주소…",
        SettingsInput::DeviceName => "기본 기기 이름…",
        SettingsInput::DeviceAccountName => "로그인 아이디…",
        SettingsInput::DeviceAccountPassword | SettingsInput::DeviceAccountNewPassword => "비밀번호…",
        SettingsInput::DeviceAccountNewPassword2 => "비밀번호 다시 입력…",
        SettingsInput::DeviceAccountNickname => "표시할 이름…",
        SettingsInput::DeviceAccountNewLogin => "새 로그인 아이디…",
        SettingsInput::CwdPath => "프로젝트 폴더 경로…",
        SettingsInput::FileOpenCmd => "편집기 실행 명령…",
        SettingsInput::Shell => "셸 실행 파일 경로…",
        SettingsInput::StudentName => "캐릭터 이름…",
        SettingsInput::CharacterUserName => "",
        SettingsInput::StudentPersona => "말투와 특징…",
        SettingsInput::FeedbackBody => "문제와 재현 방법…",
        SettingsInput::StudentRaw => "JSON 또는 YAML…",
        SettingsInput::ThemeGenKey => "새 API 키…",
        SettingsInput::CustomThemeLabel => "팔레트 이름…",
        SettingsInput::AccountLabel => "계정 별명…",
        SettingsInput::LoginCode => "브라우저의 인증 코드…",
        SettingsInput::ThemeLabel => "테마 이름…",
        SettingsInput::PaletteHex(_) | SettingsInput::AccentHex | SettingsInput::StatusbarHex(_) | SettingsInput::SelectionHex(_) => "#RRGGBB",
        SettingsInput::CursorBlinkMs => "100–3000",
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn text_field(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret_out: &mut Option<Rect>,
    x: f32,
    y: f32,
    w: f32,
    label: &str,
    value: &str,
    field: SettingsInput,
    caret: usize,
    multiline: bool,
) {
    // 목업(플랫): 한 줄 입력은 이름 왼쪽·칸 오른쪽의 한 행. 여러 줄은 이름 위, 칸 아래.
    let rect = text_field_bounds(x, y, w, !label.is_empty(), multiline);
    if multiline {
        if !label.is_empty() {
            draw_text(g, x, y, label, 12.0, theme::text_dim(), false);
        }
    } else if !label.is_empty() {
        flat_row(g, x, y, w, label, "", w - rect.2 - 12.0);
    }
    let focused = s.input == Some(field);
    // 고른 범위 — 조합 중이면 그 글자가 캐럿 자리를 밀어 범위가 어긋나므로 안 그린다.
    let picked = crate::lineedit::selection(&settings_field_id(field), caret, value.chars().count())
        .filter(|_| focused && s.preedit.is_empty() && !s.select_all);
    crate::native_controls::field(g,rect,focused);
    if focused && s.select_all {
        g.rect(rect.0+3.0,rect.1+3.0,rect.2-6.0,rect.3-6.0,theme::with_alpha(theme::accent(),42));
    }
    register_clipped(g, hits, Target::Focus(field), rect, HitCursor::Text);
    g.push_clip(rect.0 + 10.0, rect.1 + 5.0, rect.2 - 20.0, rect.3 - 10.0);
    if multiline {
        let lines = wrap_text(g, value, rect.2 - 22.0, 12.0);
        let caret_line = lines
            .iter()
            .position(|(line, start)| caret >= *start && caret <= start + line.chars().count())
            .unwrap_or_else(|| lines.len().saturating_sub(1));
        let visible_lines = ((rect.3 - 20.0) / 18.0).floor().max(1.0) as usize;
        let first_line = multiline_first_line(caret_line, visible_lines, focused);
        let rows = lines
            .iter()
            .map(|(line, start)| {
                let mut caret_xs = Vec::with_capacity(line.chars().count() + 1);
                caret_xs.push(0.0);
                let mut prefix = String::new();
                for ch in line.chars() {
                    prefix.push(ch);
                    caret_xs.push(g.measure_chrome_text(&prefix, 12.0, false));
                }
                VisualRow {
                    start: *start,
                    len: line.chars().count(),
                    caret_xs,
                }
            })
            .collect();
        push_multiline_layout(MultilineLayout {
            field,
            rect,
            rows,
            first_line,
            visible_lines,
        });
        let mut caret_xy = (rect.0 + 11.0, rect.1 + 10.0);
        let composing = focused && !s.preedit.is_empty();
        for (i, (line, start)) in lines
            .iter()
            .skip(first_line)
            .take(visible_lines)
            .enumerate()
        {
            let ly = rect.1 + 10.0 + i as f32 * 18.0;
            if let Some((a, b)) = picked {
                let (from, to) = (a.max(*start), b.min(start + line.chars().count()));
                if from < to {
                    crate::lineedit::paint_band(g, line, (from - start, to - start), rect.0 + 11.0, ly, 12.0, false, rect.0 + rect.2 - 10.0);
                }
            }
            let end = start + line.chars().count();
            let on_caret = caret >= *start && caret <= end;
            let (before, after) = split_at_char(line, if on_caret { caret - start } else { line.chars().count() });
            draw_value(g, rect.0 + 11.0, ly, &before, 12.0, theme::text());
            let before_w = g.measure_chrome_text(&before, 12.0, false);
            if on_caret {
                caret_xy = (rect.0 + 11.0 + before_w, ly);
            }
            // 조합 중인 글자는 커서 자리에 끼워 그 뒤 글을 밀어낸다 — 덮어 그리면 뒤 글자와 겹친다.
            let push = if on_caret && composing { g.measure_chrome_text(&s.preedit, 12.0, false) } else { 0.0 };
            draw_value(g, rect.0 + 11.0 + before_w + push, ly, &after, 12.0, theme::text());
        }
        if focused {
            draw_preedit_and_caret(g, s, caret_xy, 17.0, 12.0, caret_out);
        }
    } else {
        let composing = focused && !s.preedit.is_empty();
        let (shown, visible_start) = if value.is_empty() {
            // 빈 칸에서 조합이 시작되면 예시 글을 감춘다 — 조합 중인 첫 글자가 예시 위에 겹쳐 보였다.
            (if composing { String::new() } else { fit(g, &placeholder_for(s, field), (rect.2 - 22.0).max(0.0), 13.0, false) }, 0)
        } else if focused {
            single_line_window(g, value, caret, rect.2 - 22.0, 13.0)
        } else {
            (crate::info::fit_text(g, value, rect.2 - 22.0, 13.0, false), 0)
        };
        push_multiline_layout(single_line_layout(field, rect, value, &shown, visible_start,
            |text| g.measure_chrome_text(text, 13.0, false)));
        let m=g.chrome_text_metrics(if shown.is_empty() { &s.preedit } else { &shown },13.0,false);
        let (_,text_y)=m.centered_origin(rect,g.scale());
        if let Some((a, b)) = picked.filter(|_| !value.is_empty()) {
            let shown_len = shown.chars().count();
            let (from, to) = (a.max(visible_start), b.min(visible_start + shown_len));
            if from < to {
                crate::lineedit::paint_band(g, &shown, (from - visible_start, to - visible_start), rect.0 + 11.0, text_y, 13.0, false, rect.0 + rect.2 - 10.0);
            }
        }
        let color = if value.is_empty() { theme::text_dim() } else { theme::text() };
        let split = if focused && !value.is_empty() { caret.saturating_sub(visible_start) } else { shown.chars().count() };
        let (before, after) = split_at_char(&shown, split);
        draw_value(g, rect.0 + 11.0, text_y, &before, 13.0, color);
        let cx = rect.0 + 11.0 + g.measure_chrome_text(&before, 13.0, false);
        let push = if composing { g.measure_chrome_text(&s.preedit, 13.0, false) } else { 0.0 };
        draw_value(g, cx + push, text_y, &after, 13.0, color);
        if focused {
            draw_preedit_and_caret(g, s, (if value.is_empty() { rect.0 + 11.0 } else { cx }, text_y), 18.0, 13.0, caret_out);
        }
    }
    g.pop_clip();
}

fn single_line_window(
    g: &mut gpu::GpuRenderer,
    text: &str,
    caret: usize,
    width: f32,
    font: f32,
) -> (String, usize) {
    let chars: Vec<char> = text.chars().collect();
    let caret = caret.min(chars.len());
    let mut start = caret;
    while start > 0 {
        let candidate: String = chars[start - 1..caret].iter().collect();
        if g.measure_chrome_text(&candidate, font, false) > width * 0.72 {
            break;
        }
        start -= 1;
    }
    let mut end = caret;
    while end < chars.len() {
        let candidate: String = chars[start..=end].iter().collect();
        if g.measure_chrome_text(&candidate, font, false) > width {
            break;
        }
        end += 1;
    }
    (chars[start..end].iter().collect(), start)
}

fn split_at_char(text: &str, n: usize) -> (String, String) {
    let at = text.char_indices().nth(n).map_or(text.len(), |(i, _)| i);
    (text[..at].to_string(), text[at..].to_string())
}

/// 사람이 친 값을 그린다. `draw_text` 는 화면 문구 번역을 거쳐 값이 문구표와 같으면 바뀐다.
fn draw_value(g: &mut gpu::GpuRenderer, x: f32, y: f32, text: &str, size: f32, color: [u8; 4]) {
    if !text.is_empty() {
        g.draw_text(x, y, text, gpu::DrawOpts { font_size: size, color, bold: false, italic: false });
    }
}

fn draw_preedit_and_caret(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    pos: (f32, f32),
    h: f32,
    font: f32,
    caret_out: &mut Option<Rect>,
) {
    if !s.preedit.is_empty() {
        draw_text(g, pos.0, pos.1, &s.preedit, font, theme::text(), false);
        let width = g.measure_chrome_text(&s.preedit, font, false).max(7.0);
        g.rect(pos.0, pos.1 + h - 2.0, width, 1.0, theme::accent());
    } else if s.caret_on {
        g.rect(pos.0, pos.1, 1.5, h, theme::cursor());
    }
    *caret_out = Some((pos.0, pos.1, 2.0, h));
}

/// 안내문을 낱말 경계에서 접는다. `wrap_text` 는 글자 단위라 편집 중인 입력에는
/// 맞지만, 읽기만 하는 안내문에 쓰면 「넷버드(VP / N)」처럼 낱말 가운데가 갈린다.
pub(crate) fn wrap_words(g: &mut gpu::GpuRenderer, text: &str, max_w: f32, font: f32) -> Vec<String> {
    let translated = crate::native_strings::text(text);
    wrap_measured(&translated, max_w, |line| g.measure_chrome_text(line, font, false))
}

fn wrap_measured(text: &str, max_w: f32, mut measure: impl FnMut(&str) -> f32) -> Vec<String> {
    if max_w <= 0.0 { return Vec::new(); }
    let mut out = Vec::new();
    let mut line = String::new();
    for paragraph in text.split('\n') {
        for word in paragraph.split_whitespace() {
            let next = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if measure(&next) <= max_w {
                line = next;
                continue;
            }
            if !line.is_empty() { out.push(std::mem::take(&mut line)); }
            // URLs and CJK prose have no spaces to break on.
            for ch in word.chars() {
                let next = format!("{line}{ch}");
                if !line.is_empty() && measure(&next) > max_w {
                    out.push(std::mem::take(&mut line));
                }
                if measure(&ch.to_string()) <= max_w { line.push(ch); }
            }
        }
        if !line.is_empty() { out.push(std::mem::take(&mut line)); }
    }
    out
}

pub(crate) fn wrap_text(g: &mut gpu::GpuRenderer, text: &str, max_w: f32, font: f32) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let mut line = String::new();
    let mut start = 0usize;
    for (index, ch) in text.chars().enumerate() {
        if ch == '\n' {
            out.push((std::mem::take(&mut line), start));
            start = index + 1;
            continue;
        }
        let next = format!("{line}{ch}");
        if !line.is_empty() && g.measure_chrome_text(&next, font, false) > max_w {
            out.push((std::mem::take(&mut line), start));
            start = index;
        }
        line.push(ch);
    }
    out.push((line, start));
    out
}

pub(crate) fn ctrl_radius() -> f32 { theme::radius_sm() }

fn chip_radius() -> f32 { 12.0 }

fn choice_card(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    rect: Rect,
    selected: bool,
    target: Target,
) {
    choice_card_with_radius(g, s, hits, rect, selected, target, ctrl_radius());
}

#[allow(clippy::too_many_arguments)]
fn choice_card_with_radius(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    rect: Rect,
    selected: bool,
    target: Target,
    r: f32,
) {
    let hover = contains(rect, s.cursor);
    let fill = if selected { theme::lerp(theme::surface(), theme::accent(), 0.14) }
        else if hover { theme::surface_hover() } else { theme::surface() };
    round_rect(g, rect.0, rect.1, rect.2, rect.3, r, fill);
    stroke_round(
        g,
        rect,
        r,
        if selected {
            theme::accent()
        } else if hover {
            theme::text_dim()
        } else {
            theme::border()
        },
    );
    register_clipped(g, hits, target, rect, HitCursor::Pointer);
    g.hover_pointer |= hover;
}

fn button_row(g:&mut gpu::GpuRenderer,s:&Snapshot,hits:&mut Vec<Hit>,area:Rect,items:&[(&str,Target,bool)],align:crate::native_layout::Align)->f32 {
    let widths:Vec<_>=items.iter().map(|(label,_,primary)|crate::native_controls::button_width(g,&crate::native_strings::text(label),CTL_H,*primary)).collect();
    let(rects,height)=crate::native_layout::flow(&widths,area,CTL_H,8.0,align);
    for ((label,target,primary),r) in items.iter().zip(rects){button(g,s,hits,r,label,target.clone(),*primary);}
    height
}

fn button(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    rect: Rect,
    label: &str,
    target: Target,
    primary: bool,
) {
    let label = crate::native_strings::text(label);
    let rect = crate::native_controls::content_button(g, rect, s.cursor, &label,
        crate::native_controls::Style { primary, ..Default::default() });
    register_clipped(g, hits, target, rect, HitCursor::Pointer);
}

fn mini_icon_button(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    rect: Rect,
    icon: &str,
    label: &'static str,
    target: Target,
) {
    let rect = crate::native_controls::icon_button(g, rect, s.cursor, icon, Default::default());
    g.icon_tip(rect, crate::icon_tooltip::Tip::name(label));
    register_clipped(g, hits, target, rect, HitCursor::Pointer);
}

fn pill(g: &mut gpu::GpuRenderer, x: f32, y: f32, text: &str, accent: bool) -> f32 {
    let f = 9.5;
    let w = g.measure_chrome_text(text, f, false) + 14.0;
    // 목업(플랫): 알약도 채움 없이 테두리와 글자만.
    stroke_round(
        g,
        (x, y, w, 17.0),
        8.5,
        if accent { theme::accent() } else { theme::border() },
    );
    draw_text(
        g,
        x + 7.0,
        y + 4.0,
        text,
        f,
        if accent {
            theme::accent()
        } else {
            theme::text_mute()
        },
        false,
    );
    w
}

/// 아이콘만 있는 단추는 뜻을 모른 채 나란히 서면 누르기가 무섭다 — 계정 줄처럼
/// 되돌리기 어려운 것이 섞인 자리에서는 글자를 함께 세운다. 폭을 돌려주므로
/// 오른쪽 끝에서부터 거꾸로 쌓을 수 있다.
#[allow(clippy::too_many_arguments)]
fn mini_text_button(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    x: f32,
    y: f32,
    icon: &str,
    label: &str,
    target: Target,
    danger: bool,
) -> f32 {
    let f = 10.5;
    let w = g.measure_chrome_text(label, f, false) + 32.0;
    let rect = (x, y, w, 26.0);
    let hover = contains(rect, s.cursor);
    if hover {
        round_rect(
            g,
            rect.0,
            rect.1,
            rect.2,
            rect.3,
            chip_radius(),
            theme::surface_active(),
        );
    }
    let col = if hover {
        if danger {
            theme::danger()
        } else {
            theme::text()
        }
    } else {
        theme::text_mute()
    };
    g.queue_icon(icon, x + 8.0, y + 6.5, 13.0, col);
    draw_text(g, x + 25.0, y + 7.0, label, f, col, false);
    register_clipped(g, hits, target, rect, HitCursor::Pointer);
    g.hover_pointer |= hover;
    w
}

/// 채움과 반지름을 맞추면 모서리의 테두리가 바깥으로 새지 않는다.
fn stroke_round(g: &mut gpu::GpuRenderer, rect: Rect, r: f32, color: [u8; 4]) {
    g.round_rect_stroke(rect.0, rect.1, rect.2, rect.3, r, theme::border_w().max(1.0), color);
}

fn stroke_rect(g: &mut gpu::GpuRenderer, rect: Rect, color: [u8; 4]) {
    g.rect(rect.0, rect.1, rect.2, 1.0, color);
    g.rect(rect.0, rect.1 + rect.3 - 1.0, rect.2, 1.0, color);
    g.rect(rect.0, rect.1, 1.0, rect.3, color);
    g.rect(rect.0 + rect.2 - 1.0, rect.1, 1.0, rect.3, color);
}

fn register(hits: &mut Vec<Hit>, target: Target, rect: Rect, cursor: HitCursor) {
    hits.push(Hit {
        target,
        rect,
        layout_rect: rect,
        cursor,
    });
}

fn register_clipped(
    g: &gpu::GpuRenderer,
    hits: &mut Vec<Hit>,
    target: Target,
    rect: Rect,
    cursor: HitCursor,
) {
    if let Some(visible) = g.clip_hit(rect) {
        hits.push(Hit { target, rect: visible, layout_rect: rect, cursor });
    }
}

fn contains(rect: Rect, point: (f32, f32)) -> bool {
    point.0 >= rect.0
        && point.0 < rect.0 + rect.2
        && point.1 >= rect.1
        && point.1 < rect.1 + rect.3
}

fn draw_text(
    g: &mut gpu::GpuRenderer,
    x: f32,
    y: f32,
    text: &str,
    size: f32,
    color: [u8; 4],
    bold: bool,
) {
    let text = crate::native_strings::text(text);
    g.draw_text(
        x,
        y,
        &text,
        gpu::DrawOpts {
            font_size: size,
            color,
            bold,
            italic: false,
        },
    );
}

fn fit(g: &mut gpu::GpuRenderer, text: &str, width: f32, font: f32, bold: bool) -> String {
    let translated = crate::native_strings::text(text);
    let text = translated.as_ref();
    if g.measure_chrome_text(text, font, bold) <= width {
        return text.to_string();
    }
    if width <= 0.0 || g.measure_chrome_text("…", font, bold) > width {
        return String::new();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let candidate = format!("{out}{ch}…");
        if g.measure_chrome_text(&candidate, font, bold) > width {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

fn color_for_word(word: &str) -> [u8; 4] {
    let mut hash = 0u32;
    for byte in word.bytes() {
        hash = hash.wrapping_mul(33).wrapping_add(byte as u32);
    }
    let accent = theme::accent();
    [
        accent[0].saturating_add((hash & 31) as u8),
        accent[1].saturating_sub(((hash >> 5) & 23) as u8),
        accent[2].saturating_add(((hash >> 10) & 17) as u8),
        255,
    ]
}

#[cfg(test)]
mod navigation_layout_tests {
    use super::{navigation_layout, navigation_row};

    #[test]
    fn every_category_fits_at_640_by_720_with_zoom() {
        let zoom = 1.5;
        let area = (0.0, 36.0, 640.0 / zoom, 720.0 / zoom - 36.0 - 24.0);
        let layout = navigation_layout(area, 154.0, 10);
        for index in 0..10 {
            let row = navigation_row(&layout, index, 0.0);
            assert!(row.1 >= layout.viewport.1);
            assert!(row.1 + row.3 <= layout.viewport.1 + layout.viewport.3, "category {index} is clipped");
            if index > 0 {
                let previous = navigation_row(&layout, index - 1, 0.0);
                assert!(previous.1 + previous.3 < row.1);
            }
        }
    }

    #[test]
    fn shorter_navigation_can_scroll_every_category_fully_into_view() {
        for height in [340.0, 280.0, 220.0] {
            let layout = navigation_layout((0.0, 36.0, 427.0, height), 154.0, 10);
            let max_scroll = (layout.content_height - layout.viewport.3).max(0.0);
            assert!(max_scroll > 0.0);
            for index in 0..10 {
                let unscrolled = navigation_row(&layout, index, 0.0);
                let scroll = (unscrolled.1 - layout.viewport.1).clamp(0.0, max_scroll);
                let row = navigation_row(&layout, index, scroll);
                assert!(row.1 >= layout.viewport.1, "height {height}, category {index}");
                assert!(row.1 + row.3 <= layout.viewport.1 + layout.viewport.3);
            }
        }
    }

    #[test]
    fn tall_navigation_keeps_group_gaps() {
        let layout = navigation_layout((0.0, 36.0, 1000.0, 700.0), 200.0, 10);
        assert!(layout.groups);
        assert_eq!(layout.row_height, 32.0);
        assert_eq!(navigation_row(&layout, 0, 0.0).1, layout.viewport.1);
        for start in super::NAV_GROUPS.iter().skip(1).filter(|start| **start + 1 < crate::SettingsCat::NAV.len()) {
            assert_eq!(navigation_row(&layout, *start, 0.0).1 - navigation_row(&layout, start - 1, 0.0).1, 50.0);
            assert_eq!(navigation_row(&layout, start + 1, 0.0).1 - navigation_row(&layout, *start, 0.0).1, 36.0);
        }
    }

    #[test]
    fn group_starts_match_the_navigation_order() {
        use crate::SettingsCat;
        let nav = SettingsCat::NAV;
        let starts: Vec<SettingsCat> = super::NAV_GROUPS.iter().map(|start| nav[*start]).collect();
        assert_eq!(starts, [SettingsCat::General, SettingsCat::WindowPanes, SettingsCat::Terminal, SettingsCat::Feedback]);
        assert_eq!(nav[0], SettingsCat::General, "설정은 앱 일반부터 연다");
        let layout = navigation_layout((0.0, 36.0, 1000.0, 900.0), 200.0, nav.len());
        assert_eq!(layout.content_height, nav.len() as f32 * 36.0 + 42.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_slider_preserves_endpoints_and_older_host_increments() {
        let fine = RangeSetting::Autoswitch { fine: true };
        let legacy = RangeSetting::Autoswitch { fine: false };
        let track = (10.0, 0.0, 216.0, CTL_H);
        assert_eq!(fine.value_at(track, 0.0), 80);
        assert_eq!(fine.value_at(track, 88.0), 87);
        assert_eq!(fine.value_at(track, 260.0), 100);
        assert_eq!(fine.adjacent(87, true), 88);
        assert_eq!(legacy.value_at(track, 88.0), 85);
        assert_eq!(legacy.adjacent(87, true), 90);
        assert_eq!(legacy.adjacent(87, false), 85);
        assert!(same_keyboard_target(&Target::Range(fine, 87), &Target::Range(fine, 88)));
    }

    #[test]
    fn helper_text_keeps_words_together_when_they_fit_a_line() {
        let lines = wrap_measured("Connection addresses stay unchanged", 14.0, |s| s.chars().count() as f32);
        assert_eq!(lines, ["Connection", "addresses stay", "unchanged"]);
    }

    #[test]
    fn settings_search_accepts_korean_aliases_and_multiple_terms() {
        assert!(category_matches(SettingsCat::Terminal, "폰트"));
        for keyword in ["가변 글꼴 굵기", "줄 높이", "글자 간격", "대체 글꼴", "확장 테마 팔레트", "letter spacing", "합자", "ligatures",
            "커서 깜빡임", "option alt", "클립보드", "셸"] {
            assert!(category_matches(SettingsCat::Terminal, keyword), "{keyword}");
            assert!(!category_matches(SettingsCat::Appearance, keyword), "{keyword} moved to the terminal page");
        }
        assert!(category_matches(SettingsCat::Appearance, "기기 아이콘"));
        assert!(category_matches(SettingsCat::Appearance, "화면 배율"));
        for keyword in ["칸 여백", "마우스 초점", "탭 아이콘", "창 투명도", "blur"] {
            assert!(category_matches(SettingsCat::WindowPanes, keyword), "{keyword}");
        }
        assert_eq!(matching_categories("합자").first(), Some(&SettingsCat::Terminal));
        assert_eq!(matching_categories("투명도").first(), Some(&SettingsCat::WindowPanes));
        assert!(category_matches(SettingsCat::Claude, "CLAUDE 로그인"));
        assert!(category_matches(SettingsCat::Claude, "계정 순서"));
        assert!(!category_matches(SettingsCat::Accounts, "codex"), "agent logins moved to the coding agent page");
        assert!(category_matches(SettingsCat::Machines, "ssh 주소"));
        assert!(category_matches(SettingsCat::Machines, "덮개 핫스팟"));
        assert!(!category_matches(SettingsCat::General, "존재하지않는설정"));
        for cat in SettingsCat::nav() { assert!(category_matches(*cat, "  ")); }
        assert_eq!(matching_categories("계정").first(), Some(&SettingsCat::Accounts));
        assert_eq!(matching_categories("account").first(), Some(&SettingsCat::Accounts));
        assert_eq!(matching_categories("연결기기").first(), Some(&SettingsCat::Machines));
        assert_eq!(matching_categories("계정").first(), Some(&SettingsCat::Accounts));
    }

    #[test]
    fn settings_categories_use_distinct_bundled_icons() {
        let pages = SettingsCat::NAV.into_iter()
            .chain(SettingsCat::APPEARANCE_SECTIONS)
            .chain([SettingsCat::Theme, SettingsCat::Shell]);
        let mut icons = std::collections::HashSet::new();
        for page in pages {
            let icon = category_meta(page).1;
            assert!(icons.insert(icon), "repeated settings icon {icon}");
            assert!(gpu::GpuRenderer::icon_svg(icon).is_some(), "missing settings icon {icon}");
        }
        assert_eq!(category_meta(SettingsCat::Appearance).1, "umbrella");
    }

    #[test]
    fn appearance_children_have_direct_search_results_and_share_the_root_selection() {
        let root = matching_categories("");
        for (cat, keyword, key) in [
            (SettingsCat::Weather, "프로세스바", "weather"),
            (SettingsCat::Statusbar, "앱 하단바", "statusbar"),
        ] {
            assert!(!root.contains(&cat));
            assert_eq!(active_navigation_category(&root, cat), SettingsCat::Appearance);
            let results = matching_categories(keyword);
            assert_eq!(results.first(), Some(&cat));
            assert_eq!(active_navigation_category(&results, cat), cat);
            assert_eq!(matching_categories(key).first(), Some(&cat));
        }
    }

    #[test]
    fn search_and_navigation_fit_below_the_native_titlebar() {
        for height in [200.0, 360.0, 560.0, 720.0, 1080.0] {
            let titlebar = 32.0;
            let layout = navigation_layout((0.0, titlebar, 520.0, height - titlebar), 154.0, 10);
            assert!(titlebar + 44.0 + CTL_H <= layout.viewport.1);
            assert!(layout.viewport.1 + layout.viewport.3 <= height);
        }
    }

    #[test]
    fn terminal_font_list_keeps_families_and_the_current_face() {
        let fonts: Vec<String> = [
            "Courier New", "Courier New Bold", "D2Coding-Ver1.3.2-20180524", "JetBrainsMonoNerdFont",
            "JetBrainsMonoNerdFont-Bold", "JetBrainsMonoNerdFont-ExtraLightItalic", "JetBrainsMonoNerdFont-Light",
            "MonoplexKR-Text", "SFNSMonoItalic", "SpaceMono", "SpaceMono-Bold",
        ].iter().map(|f| f.to_string()).collect();
        assert_eq!(
            terminal_font_families(&fonts, None),
            ["Courier New", "D2Coding-Ver1.3.2-20180524", "JetBrainsMonoNerdFont", "MonoplexKR-Text", "SpaceMono"],
        );
        assert!(terminal_font_families(&fonts, Some("JetBrainsMonoNerdFont-Light"))
            .contains(&"JetBrainsMonoNerdFont-Light"));
    }

    #[test]
    fn statusbar_widgets_all_have_names() {
        for id in crate::statusbar_config::WIDGETS {
            assert_ne!(statusbar_widget_label(id), "알 수 없는 항목", "{id}");
        }
    }

    #[test]
    fn custom_blink_interval_accepts_only_supported_milliseconds() {
        assert_eq!(parse_cursor_blink_ms(" 315 "), Some(315));
        assert_eq!(parse_cursor_blink_ms("100"), Some(100));
        assert_eq!(parse_cursor_blink_ms("3000"), Some(3000));
        assert_eq!(parse_cursor_blink_ms("99"), None);
        assert_eq!(parse_cursor_blink_ms("3001"), None);
        assert_eq!(parse_cursor_blink_ms("0.3"), None);
    }

    #[test]
    fn compact_color_picker_stays_inside_narrow_and_wide_columns() {
        for width in [240.0, 280.0, 360.0, 439.0, 440.0, 560.0, 800.0] {
            let layout = color_picker_layout(20.0, 40.0, width);
            let rects = [layout.sv, layout.hue, layout.preview, layout.eyedropper];
            for (index, rect) in rects.iter().enumerate() {
                assert!(rect.0 >= 20.0 && rect.1 >= 40.0 && rect.2 > 0.0 && rect.3 > 0.0);
                assert!(rect.0 + rect.2 <= 20.0 + width + 0.01);
                assert!(rect.1 + rect.3 <= 40.0 + layout.height);
                for other in rects.iter().skip(index + 1) {
                    let overlap_w = (rect.0 + rect.2).min(other.0 + other.2) - rect.0.max(other.0);
                    let overlap_h = (rect.1 + rect.3).min(other.1 + other.3) - rect.1.max(other.1);
                    assert!(overlap_w <= 0.0 || overlap_h <= 0.0);
                }
            }
            assert!(layout.height >= layout.eyedropper.1 + layout.eyedropper.3 - 40.0);
        }
    }

    #[test]
    fn agent_preferences_refresh_the_visible_controls() {
        for action in [
            SettingsAction::PreferredAgent("codex"),
            SettingsAction::SummonMix(false),
            SettingsAction::AgentPermission("claude", "workspace"),
            SettingsAction::AgentStatusline("model", false),
            SettingsAction::AgentStatuslineCustom(true),
            SettingsAction::AgentStatuslineCustom(false),
        ] {
            assert!(action_refreshes_cache(&action));
        }
    }

    #[test]
    fn content_column_centers_the_surplus_on_wide_windows() {
        let nav = 200.0;
        let (x, w) = content_column(0.0, 2360.0, nav);
        assert_eq!(w, CONTENT_MAX_W, "열은 상한에서 자라기를 멈춘다");
        let left = x - nav - NAV_GAP;
        let right = 2360.0 - (x + w);
        assert!(
            (left - right).abs() <= 1.0,
            "좌여백 {left} 과 우여백 {right} 이 갈라지지 않았다"
        );
    }

    /// 열이 남는 폭을 다 쓰는 좁은 창은 나눌 것이 없다 — 예전 배치 그대로 gutter 하나.
    #[test]
    fn content_column_keeps_the_panel_gap_and_gutter_when_there_is_no_surplus() {
        let nav = 200.0;
        for (aw, gutter) in [(700.0, 24.0), (1000.0, 24.0)] {
            let (x, w) = content_column(0.0, aw, nav);
            assert_eq!(x, nav + NAV_GAP + gutter, "aw={aw} 에서 열이 밀렸다");
            assert!(w < CONTENT_MAX_W, "aw={aw} 는 상한에 닿지 않는 폭이어야 한다");
        }
    }

    #[test]
    fn wrap_measured_keeps_long_unspaced_text_inside_available_width() {
        for width in [1.0, 4.0, 12.0, 80.0] {
            for input in ["긴기계이름과공백없는설명입니다", "https://example.invalid/very/long/path", "account one failed\nplease retry"] {
                let lines = wrap_measured(input, width, |line| line.chars().count() as f32);
                assert!(lines.iter().all(|line| line.chars().count() as f32 <= width));
                let actual: String = lines.join("").chars().filter(|ch| !ch.is_whitespace()).collect();
                let expected: String = input.chars().filter(|ch| !ch.is_whitespace()).collect();
                assert_eq!(actual, expected);
            }
        }
        assert!(wrap_measured("text", 0.0, |_| 4.0).is_empty());
        assert_eq!(wrap_measured("two words\nnext", 20.0, |line| line.len() as f32), vec!["two words", "next"]);
    }

    fn usage_account(windows: Vec<crate::UsageWindowBadge>) -> AccountChoice {
        let usage_windows = windows.clone();
        AccountChoice {
            email: String::new(),
            provider: AccountProvider::Claude,
            id: "acct-1".to_string(),
            name: "업무".to_string(),
            sub: String::new(),
            sub_kind: "mute",
            login: None,
            active: true,
            slot: true,
            usage: Some(crate::UsageBadge {
                pct: 70.0,
                label: "7d".to_string(),
                stale: false,
                account_dir: "acct-1".to_string(),
                resets_at: None,
                windows,
            }),
            usage_windows,
            usage_state: AccountUsageState::Ready,
        }
    }

    #[test]
    fn usage_states_keep_loading_failure_and_logout_distinct() {
        assert_eq!(
            account_usage_state(Some(true), false, None),
            AccountUsageState::Loading
        );
        assert_eq!(
            account_usage_state(Some(true), false, Some(false)),
            AccountUsageState::Failed
        );
        assert_eq!(
            account_usage_state(Some(true), true, Some(false)),
            AccountUsageState::Failed
        );
        assert_eq!(
            account_usage_state(Some(false), true, Some(true)),
            AccountUsageState::LoggedOut,
            "로그아웃이 옛 캐시보다 우선해야 한다"
        );
    }

    #[test]
    fn previous_usage_is_never_presented_as_current_or_logged_in() {
        let mut row = usage_account(vec![]);
        row.usage.as_mut().unwrap().pct = 42.0;
        row.usage_state = AccountUsageState::Failed;
        assert_eq!(account_usage_summary(&row), ("이전 42% · 조회 실패".into(), None));
        row.usage_state = AccountUsageState::LoggedOut;
        assert_eq!(account_usage_summary(&row), ("로그인 후 사용량을 볼 수 있어요".into(), None));
        row.usage_state = AccountUsageState::Ready;
        row.usage.as_mut().unwrap().stale = true;
        assert_eq!(account_usage_summary(&row), ("이전 42%".into(), None));
    }

    #[test]
    fn account_details_keep_each_window_reset_and_wrap_models_after_core_windows() {
        let row = usage_account(vec![
            crate::UsageWindowBadge {
                label: "5h".to_string(),
                pct: 12.0,
                resets_at: None,
            },
            crate::UsageWindowBadge {
                label: "7d".to_string(),
                pct: 70.0,
                resets_at: Some(200),
            },
            crate::UsageWindowBadge {
                label: "7d Fable".to_string(),
                pct: 41.0,
                resets_at: Some(300),
            },
        ]);
        let lines = account_usage_lines(&row);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].label, "5시간");
        assert_eq!(lines[0].resets_at, None, "5h에 없는 reset을 7d에서 빌리면 안 된다");
        assert_eq!(lines[1].label, "7일");
        assert_eq!(lines[1].resets_at, Some(200));
        assert_eq!(lines[2].label, "Fable · 7일");
        assert_eq!(lines[2].resets_at, Some(300));
        assert_ne!(
            account_usage_key(AccountProvider::Claude, "acct-1"),
            account_usage_key(AccountProvider::Codex, "acct-1")
        );
    }

    #[test]
    fn cursor_cards_cover_every_persisted_shape_once() {
        let all = cursor::CursorShape::ALL;
        assert_eq!(all.len(), 8);
        for shape in all {
            assert!(cursor::CursorShape::from_str(shape.as_str()).is_some());
        }
    }

    #[test]
    fn settings_hit_uses_visible_rect_only() {
        let hit = Hit {
            target: Target::ClearSearch,
            rect: (10.0, 20.0, 30.0, 40.0),
            layout_rect: (10.0, 20.0, 30.0, 40.0),
            cursor: HitCursor::Pointer,
        };
        assert!(contains(hit.rect, (39.9, 59.9)));
        assert!(!contains(hit.rect, (40.0, 60.0)));
        assert!(!contains(hit.rect, (40.1, 60.1)));
    }

    #[test]
    fn single_line_click_uses_glyph_width_and_the_visible_window() {
        let field = SettingsInput::Shell;
        let rect = (10.0, 20.0, 260.0, 26.0);
        let measure = |text: &str| text.chars().map(|ch| match ch { 'i' => 2.0, 'W' => 10.0, _ => 12.0 }).sum();
        let short = single_line_layout(field, rect, "iW가", "iW가", 0, measure);
        assert_eq!(single_line_caret_from_point(&short, 23.0), 1);
        assert_eq!(single_line_caret_from_point(&short, 33.0), 2);
        assert_eq!(single_line_caret_from_point(&short, 45.0), 3);
        let scrolled = single_line_layout(field, rect, "앞앞iW가", "iW가", 2, measure);
        assert_eq!(single_line_caret_from_point(&scrolled, 21.0), 2);
        assert_eq!(single_line_caret_from_point(&scrolled, 33.0), 4);
        let truncated = single_line_layout(field, rect, "iW가", "iW…", 0, measure);
        assert_eq!(single_line_caret_from_point(&truncated, 240.0), 2);
    }

    #[test]
    fn custom_name_field_hit_does_not_extend_over_its_label_or_lower_gap() {
        let rect = text_field_bounds(0.0, 0.0, 604.0, true, false);
        assert_eq!(rect.1 + rect.3 / 2.0, ROW_H / 2.0);
        assert_eq!(rect.3, CTL_H);
        assert!(contains(rect, (400.0, 12.0)));
        assert!(contains(rect, (400.0, 28.0)));
        assert!(!contains(rect, (40.0, 20.0)));
        assert!(!contains(rect, (400.0, 45.0)));
    }

    #[test]
    fn clipped_picker_keeps_the_original_color_coordinates() {
        let hit = Hit { target: Target::Setting(SettingsAction::PickerSV(SettingsInput::PaletteHex(0))), rect: (10.0, 86.0, 100.0, 66.0),
            layout_rect: (10.0, 20.0, 100.0, 132.0), cursor: HitCursor::Pointer };
        assert_eq!(crate::settings::picker_relative_position(hit.layout_rect, (60.0, 86.0)), (0.5, 0.5));
        assert_eq!(crate::settings::picker_relative_position(hit.layout_rect, (60.0, 152.0)), (0.5, 1.0));
        assert!(!contains(hit.rect, (60.0, 40.0)));
    }

    #[test]
    fn settings_content_excludes_statusbar_and_ime_anchor_includes_ui_zoom() {
        let area = content_area((1000.0, 800.0), 200.0, 30.0);
        assert!(contains(area, (900.0, 769.0)));
        assert!(!contains(area, (900.0, 770.0)));
        assert!(!contains(area, (199.0, 200.0)));
        assert_eq!(ime_window_rect((100.0, 80.0, 2.0, 16.0), 1.5), (150.0, 120.0, 3.0, 24.0));
    }

    #[test]
    fn keyboard_candidates_skip_overlays_and_coordinate_only_pickers() {
        let hit = |target, rect, cursor| Hit { target, rect, layout_rect: rect, cursor };
        let hits = vec![
            hit(Target::ClearSearch, (0.0, 0.0, 26.0, 26.0), HitCursor::Pointer),
            hit(Target::DropdownDismiss, (0.0, 0.0, 100.0, 100.0), HitCursor::Arrow),
            hit(Target::Setting(SettingsAction::UiFont("system".into())), (10.0, 30.0, 80.0, 26.0), HitCursor::Pointer),
            hit(Target::Setting(SettingsAction::PickerSV(SettingsInput::PaletteHex(0))), (0.0, 110.0, 100.0, 100.0), HitCursor::Pointer),
        ];
        let reachable = keyboard_hits(&hits);
        assert_eq!(reachable.len(), 1);
        assert_eq!(reachable[0].target, Target::Setting(SettingsAction::UiFont("system".into())));
    }

    #[test]
    fn keyboard_candidates_require_the_entire_control_to_be_visible() {
        let hits = vec![
            Hit { target: Target::Setting(SettingsAction::ToggleFileTree), rect: (10.0, 35.0, 80.0, 1.0),
                layout_rect: (10.0, 10.0, 80.0, 26.0), cursor: HitCursor::Pointer },
            Hit { target: Target::Setting(SettingsAction::ToggleCharacterAppearance), rect: (10.0, 50.0, 80.0, 26.0),
                layout_rect: (10.0, 50.0, 80.0, 26.0), cursor: HitCursor::Pointer },
            Hit { target: Target::Setting(SettingsAction::ToggleStatusbarSeparators), rect: (100.0, 50.0, 1.0, 26.0),
                layout_rect: (100.0, 50.0, 80.0, 26.0), cursor: HitCursor::Pointer },
        ];
        let reachable = keyboard_hits(&hits);
        assert_eq!(reachable.len(), 1);
        assert_eq!(reachable[0].target, Target::Setting(SettingsAction::ToggleCharacterAppearance));
        assert!(contains(hits[0].rect, (50.0, 35.5)));
        assert!(contains(hits[2].rect, (100.5, 60.0)));
        let mut rounded = hits[1].clone();
        rounded.rect.1 += 0.25;
        rounded.rect.3 -= 0.25;
        assert_eq!(keyboard_hits(&[rounded]).len(), 1);
    }

    #[test]
    fn multiline_classification_stays_narrow() {
        assert!(is_multiline(SettingsInput::StudentPersona));
        assert!(is_multiline(SettingsInput::StudentRaw));
        assert!(is_multiline(SettingsInput::FeedbackBody));
        assert!(!is_multiline(SettingsInput::CwdPath));
    }

    #[test]
    fn student_model_and_roster_actions_refresh_the_cached_selection() {
        assert!(action_refreshes_cache(&SettingsAction::StudentModel(
            "model".to_string(),
            "backend".to_string(),
        )));
        assert!(action_refreshes_cache(&SettingsAction::SelectTheme(
            "theme".to_string(),
        )));
        assert!(!action_refreshes_cache(&SettingsAction::CursorShape(
            cursor::CursorShape::Frame,
        )));
    }

    #[test]
    fn mixed_character_choices_keep_their_selection_across_active_themes() {
        use std::collections::HashMap;
        let rosters: HashMap<_, _> = [("a", vec!["Alice", "Shared"]), ("b", vec!["Bob", "Shared"])]
            .into_iter().map(|(theme, names)| (theme.to_string(), names.into_iter()
                .map(|name| CharacterChoice { name: name.into(), slug: name.into() }).collect())).collect();
        let selected = vec![("b".into(), vec!["Bob".into(), "Shared".into()]), ("a".into(), vec!["Alice".into(), "Shared".into()])];
        for active in ["a", "b", ""] {
            assert!(character_choice_selected_from(&selected, &rosters, active, "a", "Alice"));
            assert!(character_choice_selected_from(&selected, &rosters, active, "b", "Bob"));
            assert!(!character_choice_selected_from(&selected, &rosters, active, "a", "Shared"));
            assert!(character_choice_selected_from(&selected, &rosters, active, "b", "Shared"));
        }
        assert!(character_choice_selected_from(&[], &rosters, "b", "b", "Bob"));
        assert!(!character_choice_selected_from(&[], &rosters, "b", "a", "Alice"));
    }

    #[test]
    fn ordinary_settings_actions_never_trigger_full_media_decode() {
        for action in [
            SettingsAction::UiLanguage("en"),
            SettingsAction::Accent("blue".to_string()),
            SettingsAction::StudentModel("model".to_string(), String::new()),
            SettingsAction::ToggleFeedbackDiag,
            SettingsAction::AccountAutoswitchPct(85),
        ] {
            assert!(!action_refreshes_media(&action));
        }
        assert!(!remote_action_refreshes_media("set-language"));
        assert!(!remote_action_refreshes_media("palette-hex"));
        assert!(action_refreshes_media(&SettingsAction::RefreshStudentAssets));
        assert!(remote_action_refreshes_media("refresh-assets"));
    }

    #[test]
    fn direct_shell_field_never_appends_to_a_preset() {
        assert_eq!(direct_shell_seed("/bin/zsh", false), "");
        assert_eq!(direct_shell_seed("/bin/bash", false), "");
        assert_eq!(direct_shell_seed("", false), "");
        assert_eq!(direct_shell_seed("C:\\Windows\\System32\\cmd.exe", true), "");
        assert_eq!(
            direct_shell_seed("/opt/homebrew/bin/fish", false),
            "/opt/homebrew/bin/fish"
        );
    }

    #[test]
    fn multiline_view_keeps_a_deep_caret_inside_the_field() {
        assert_eq!(multiline_first_line(14, 6, true), 9);
        assert_eq!(multiline_first_line(2, 6, true), 0);
        assert_eq!(multiline_first_line(14, 6, false), 0);
    }

    #[test]
    fn multiline_click_rows_and_vertical_motion_use_global_character_indices() {
        let layout = MultilineLayout {
            field: SettingsInput::StudentPersona,
            rect: (100.0, 200.0, 300.0, 132.0),
            rows: vec![
                VisualRow {
                    start: 0,
                    len: 2,
                    // 실제 shaper가 잰 한글 두 글자 폭처럼 균등하지 않은 좌표.
                    caret_xs: vec![0.0, 13.0, 27.0],
                },
                VisualRow {
                    start: 3,
                    len: 3,
                    caret_xs: vec![0.0, 7.0, 15.0, 22.0],
                },
            ],
            first_line: 0,
            visible_lines: 6,
        };
        assert_eq!(multiline_caret_from_point(&layout, (126.0, 228.0)), 5);
        assert_eq!(move_multiline_caret(&layout, 1, true), 5);
        assert_eq!(move_multiline_caret(&layout, 5, false), 1);
    }

    #[test]
    fn settings_events_are_routed_before_main_pointer_handlers() {
        let handler = include_str!("handler.rs").split_once("fn window_event").unwrap().1;
        assert!(handler.find("self.settings_window_event(event)").unwrap()
            < handler.find("self.sidebar_navigation_drag_event").unwrap());
    }

    #[test]
    fn painter_never_reaches_file_or_network_io() {
        let source = include_str!("native_settings.rs");
        let snapshot = &source[source
            .find("pub(crate) fn native_settings_snapshot")
            .unwrap()
            ..source
                .find("pub(crate) fn finish_native_settings_paint")
                .unwrap()];
        let paint = &source
            [source.find("pub(crate) fn paint(").unwrap()..source.find("#[cfg(test)]").unwrap()];
        for forbidden in [
            "read_settings(",
            "characters_json(",
            "theme_rows(",
            "std::fs::",
            "TcpStream",
        ] {
            assert!(
                !snapshot.contains(forbidden) && !paint.contains(forbidden),
                "렌더 경로에 I/O가 들어왔다: {forbidden}"
            );
        }
    }

    #[test]
    fn native_settings_keeps_every_web_settings_feature_reachable() {
        let native = include_str!("native_settings.rs");
        let web = [
            include_str!("../../../web/workspace-ui/src/settings/GeneralTab.tsx"),
            include_str!("../../../web/workspace-ui/src/settings/lang.tsx"),
            include_str!("../../../web/workspace-ui/src/settings/AppearanceTab.tsx"),
            include_str!("../../../web/workspace-ui/src/settings/ShellTab.tsx"),
            include_str!("../../../web/workspace-ui/src/settings/ClaudeTab.tsx"),
            include_str!("../../../web/workspace-ui/src/settings/ThemeTab.tsx"),
            include_str!("../../../web/workspace-ui/src/settings/CharacterDetail.tsx"),
            include_str!("../../../web/workspace-ui/src/settings/ThemeGen.tsx"),
            include_str!("../../../web/workspace-ui/src/settings/MotionSprites.tsx"),
            include_str!("../../../web/workspace-ui/src/settings/FeedbackTab.tsx"),
        ]
        .join("\n");
        for (feature, web_needle, native_needle) in [
            ("language", "set-language", "UiLanguage"),
            ("system theme slots", "theme-system-${slot}", "ThemeSystemSlot"),
            ("custom palette rename", "rename-custom-theme", "FocusCustomThemeLabel"),
            ("palette wheel", "ColorWheel", "PickerSV"),
            ("eyedropper", "palette-eyedropper", "ColorEyedropper"),
            ("isolated reauth", "reauth-account-isolated", "LoginBrowser::Isolated"),
            ("account label", "account-label", "FocusAccountLabel"),
            ("theme roster", "theme-pick-all", "ThemePickAll"),
            ("raw character", "rawSave", "SaveStudentRaw"),
            ("theme generation", "theme-gen-start", "ThemeGenStart"),
            ("motion frames", "character-sprite", "SelectMotionFrame"),
            ("feedback draft", "feedback-draft", "feedback_draft"),
        ] {
            assert!(web.contains(web_needle), "web lost {feature}: {web_needle}");
            assert!(native.contains(native_needle), "native lost {feature}: {native_needle}");
        }
    }

    #[test]
    fn parity_settings_bundle_roundtrips_through_an_isolated_file() {
        let dir = std::env::temp_dir().join(format!(
            "kasaterm-settings-parity-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("settings.json");
        let value = serde_json::json!({
            "language": "en",
            "file_open_mode": "terminal",
            "file_open_app": "",
            "file_open_cmd": "code --goto {path}:{line}",
            "editor_autosave_ms": 10000,
            "theme_system_light": "light",
            "theme_system_dark": "custom:night",
            "claude_account_autoswitch_pct": 85,
            "feedback_draft": "쓰다 만 초안",
            "theme_gen_provider": "nanobanana"
        });
        socket::write_settings_value_atomic_at(&path, &value).unwrap();
        let roundtrip: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(roundtrip, value);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn dropped_images_are_bounded_before_their_bytes_are_allocated() {
        let dir = std::env::temp_dir().join(format!("kasaterm-drop-limit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("large.png");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(SPRITE_DROP_MAX_BYTES + 1).unwrap();
        assert!(drop_size_ok(&path, SPRITE_DROP_MAX_BYTES).is_err());
        assert!(drop_size_ok(&path, THEMEGEN_DROP_MAX_BYTES).is_ok());
        drop(file);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn palette_preview_marks_the_field_dirty_and_commit_refreshes_visible_cache() {
        let source = include_str!("native_settings.rs");
        let click = source
            .split_once("pub(crate) fn native_settings_click")
            .unwrap()
            .1
            .split_once("pub(crate) fn native_settings_drag_move")
            .unwrap()
            .0;
        assert!(click.find("mark_field_dirty").unwrap() < click.find("picker_preview").unwrap());
        let settings = include_str!("settings.rs");
        let apply = settings
            .split_once("pub(crate) fn apply_palette_edit")
            .unwrap()
            .1
            .split_once("pub(crate) fn preview_palette_edit")
            .unwrap()
            .0;
        assert!(apply.find("refresh_palette_cache").unwrap() < apply.find("repaint_all").unwrap());
    }

    #[test]
    fn remote_student_open_preserves_the_theme_context() {
        let handler = include_str!("handler.rs");
        let open = handler
            .split_once("\"open-student\" =>")
            .unwrap()
            .1
            .split_once("\"select-theme\"")
            .unwrap()
            .0;
        assert!(open.contains("label.clone().unwrap_or_default()"));
        assert!(open.contains("SelectStudentInTheme(theme, arg.clone())"));
    }

    /// 스크롤바는 스크롤되는 영역의 오른쪽에 붙어야 한다. 글자가 앉는 칼럼
    /// (`content_x`/`content_w`)을 그대로 주면 그 좌우 여백만큼 안으로 들어와,
    /// 막대가 패널 가장자리에서 떨어진 허공에 뜬다(2026-09-05 지적 · 실측 58px).
    #[test]
    fn bottom_fade_only_covers_content_that_is_really_below() {
        assert!(!fade_hides_content(0.0, 12.0));
        assert!(!fade_hides_content(12.0, 12.0));
        assert!(fade_hides_content(13.0, 12.0));
        assert!(!fade_hides_content(0.5, 0.0));
        assert!(fade_hides_content(2.0, 0.0));
    }

    #[test]
    fn the_scrollbar_hugs_the_panel_edge_not_the_text_column() {
        for (label, source, marker) in [
            ("설정", include_str!("native_settings.rs"), "paint_scroll_affordance(\n        g,\n        scroll_x,"),
        ] {
            assert!(
                source.contains(marker),
                "{label} 스크롤바가 글자 칼럼 기준이면 패널 가장자리에서 떨어져 뜬다"
            );
        }
    }

    #[test]
    fn settings_renderer_uses_cached_visual_feedback_for_every_character_surface() {
        let source = include_str!("native_settings.rs");
        for call in [".draw_face(", ".draw_reference(", ".draw_motion_frame(", ".draw_motion_preview("] {
            assert!(source.contains(call), "missing media integration: {call}");
        }
        let handler = include_str!("handler.rs");
        assert!(handler.contains("self.settings_media_animating()"));
        let motion = source
            .split_once("fn paint_motion_sprites(")
            .unwrap()
            .1
            .split_once("fn paint_themegen_engine(")
            .unwrap()
            .0;
        assert!(motion.find("clip_hit(preview)").unwrap() < motion.find("mark_motion_preview_visible").unwrap());
        let animating = source
            .split_once("pub(crate) fn settings_media_animating")
            .unwrap()
            .1
            .split_once("/// 계정 신원")
            .unwrap()
            .0;
        assert!(
            animating.find("motion_preview_visible").unwrap()
                < animating.find("next_motion_frame_in").unwrap()
        );
        let paint = &source
            [source.find("pub(crate) fn paint(").unwrap()..source.find("#[cfg(test)]").unwrap()];
        assert!(!paint.contains("std::fs::"));
    }

    #[test]
    fn motion_timer_stays_off_for_raw_tabs_and_offscreen_previews() {
        assert!(!motion_preview_pump_needed(true, true, false));
        assert!(!motion_preview_pump_needed(true, false, true));
        assert!(!motion_preview_pump_needed(false, true, true));
        assert!(motion_preview_pump_needed(true, true, true));
    }
}

impl App {
    pub(crate) fn probe_custom_colors(&mut self) {
        if !crate::verification_run() { return; }
        let settings_path = std::env::var_os("KASATERM_SETTINGS_FILE").map(std::path::PathBuf::from).unwrap();
        let path = settings_path.canonicalize().unwrap();
        assert!(path.starts_with("/tmp") || path.starts_with("/private/tmp"));
        let original_theme = theme::theme_name();
        self.settings_apply(SettingsAction::Accent("blue".into()));
        self.native_settings_focus(SettingsInput::AccentHex);
        self.settings_scene.mark_field_dirty();
        self.picker_preview(&SettingsAction::PickerHue(SettingsInput::AccentHex), (0.0, 0.0, 300.0, 30.0), (72.0, 10.0));
        assert_ne!(theme::accent(), theme::accent_color("blue"));
        assert_eq!(socket::read_settings()["accent"], "blue");
        self.settings_scene.begin_picker_drag(SettingsAction::PickerHue(SettingsInput::AccentHex), (0.0, 0.0, 300.0, 30.0));
        self.native_settings_end_drag();
        assert_eq!(socket::read_settings()["accent"], "blue");
        self.native_settings_cancel_field();
        assert!(self.settings_scene.picker_drag().is_none());
        assert_eq!(theme::accent(), theme::accent_color("blue"));
        assert_eq!(socket::read_settings()["accent"], "blue");
        self.native_settings_focus(SettingsInput::AccentHex);
        self.settings_scene.select_all_field();
        self.native_settings_insert_into(SettingsInput::AccentHex, "#nothex");
        self.native_settings_finish_input();
        assert_eq!(self.settings_input, Some(SettingsInput::AccentHex));
        assert_eq!(socket::read_settings()["accent"], "blue");
        self.native_settings_cancel_field();
        self.native_settings_focus(SettingsInput::AccentHex);
        self.settings_scene.select_all_field();
        self.native_settings_insert_into(SettingsInput::AccentHex, "#36B4A7");
        assert_eq!(socket::read_settings()["accent"], "blue");
        self.native_settings_finish_input();
        assert_eq!(socket::read_settings()["accent"], "#36b4a7");
        assert_eq!(theme::theme_name(), original_theme);
        theme::apply_from_settings_read_only();
        assert_eq!(theme::accent(), [54, 180, 167, 255]);
        assert_eq!(theme::accent_name(), "#36b4a7");
        self.settings_apply(SettingsAction::SetStatusbarColor("claude".into(), String::new()));
        self.native_settings_focus(SettingsInput::StatusbarHex("claude"));
        self.settings_scene.mark_field_dirty();
        self.preview_color_edit(SettingsInput::StatusbarHex("claude"), [161, 74, 227]);
        assert_eq!(self.set_statusbar.colors["claude"], "#a14ae3");
        assert!(socket::read_settings()["statusbar_colors"].get("claude").is_none());
        self.native_settings_cancel_field();
        assert!(!self.set_statusbar.colors.contains_key("claude"));
        self.native_settings_focus(SettingsInput::StatusbarHex("claude"));
        self.settings_scene.select_all_field();
        self.native_settings_insert_into(SettingsInput::StatusbarHex("claude"), "#A14AE3");
        self.native_settings_finish_input();
        let restored = crate::statusbar_config::Prefs::from_settings(&socket::read_settings());
        assert_eq!(restored.colors["claude"], "#a14ae3");
        assert_eq!(theme::accent(), [54, 180, 167, 255]);
        self.native_settings_focus(SettingsInput::StatusbarHex("claude"));
        let old_buffer = self.set_palette_edit.clone();
        self.picker_preview(&SettingsAction::PickerHue(SettingsInput::AccentHex), (0.0, 0.0, 300.0, 30.0), (10.0, 10.0));
        assert_eq!(self.set_palette_edit, old_buffer);
        assert_eq!(theme::accent(), [54, 180, 167, 255]);
        self.native_settings_cancel_field();
        self.settings_scene.set_category(SettingsCat::Appearance);
        self.native_settings_focus(SettingsInput::AccentHex);
        self.chrome_dirty = true;
        eprintln!("[custom-color-probe] PASS preview/cancel/invalid/commit/reload/statusbar/independent-targets");
    }
}

#[cfg(test)]
mod nava_layout_tests {
    use super::*;

    #[test]
    fn nava_compact_navigation_keeps_all_categories_in_bounds() {
        for width in [280.0, 320.0, 366.0, 440.0, 599.0] {
            for height in [320.0, 720.0, 1000.0] {
                let area = (17.0, 48.0, width, height);
                let nav = navigation_layout(area, 0.0, SettingsCat::nav().len());
                let (x, w) = content_column(area.0, width, 0.0);
                assert!(x >= area.0 && x + w <= area.0 + width);
                let max = (nav.content_height - nav.viewport.3).max(0.0);
                let last = navigation_row(&nav, SettingsCat::nav().len() - 1, max);
                assert!(last.1 + last.3 <= nav.viewport.1 + nav.viewport.3 + 0.01);
                for index in 0..SettingsCat::nav().len() {
                    let r = navigation_row(&nav, index, 0.0);
                    assert!(r.0 >= nav.viewport.0 && r.0 + r.2 <= nav.viewport.0 + nav.viewport.2 + 0.01);
                    assert!(r.1 >= nav.viewport.1);
                }
                if width == 366.0 && height == 720.0 {
                    assert!(nav.viewport.1 + nav.viewport.3 + 44.0 < 300.0);
                }
            }
        }
    }

    #[test]
    fn nava_content_never_forces_a_minimum_width_beyond_the_panel() {
        for width in [240.0, 300.0, 360.0, 420.0, 600.0, 760.0, 1600.0] {
            let nav = if width < 600.0 { 0.0 } else if width < 760.0 { 154.0 } else { 200.0 };
            let (x, w) = content_column(20.0, width, nav);
            assert!(x >= 20.0 + nav && x + w <= 20.0 + width && w >= 0.0);
        }
    }
}

#[cfg(test)]
mod paste_field_tests {
    use super::*;

    #[test]
    fn pasted_codes_drop_copy_line_endings_without_inserting_spaces() {
        assert_eq!(pasted_field_text(SettingsInput::LoginCode, "  test-code\r\n#test-state\n"), "test-code#test-state");
        assert_eq!(pasted_field_text(SettingsInput::MachineLabel, "first\nsecond"), "first second");
        assert_eq!(pasted_field_text(SettingsInput::FeedbackBody, "first\nsecond"), "first\nsecond");
    }
}
