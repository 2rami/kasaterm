//! 「코딩 에이전트」의 AppKit 폼 — wgpu `paint_claude` 와 같은 묶음·행·값·동작이다.

use super::*;
use super::appkit_art::brand_art;
use crate::macos_ui::settings::{Button, Choice, Control, Group, Meter, Page, Ramp, Row, RowArt};

pub(super) fn appkit_page(s: &Snapshot) -> Page {
    let mut groups = Vec::new();
    for provider in [AccountProvider::Claude, AccountProvider::Codex] {
        groups.extend(account_groups(s, provider));
    }
    groups.push(autoswitch(s));
    groups.extend(defaults(s));
    groups.push(program_resume(s));
    Page { note: None, groups }
}

/// 한 칸(Claude·Codex)의 로그인 진행 — 본진이 켜져 있으면 그 기계가 실어 보낸 상태다(`account_group`).
struct Login<'a> {
    home: Option<&'a HomeAccountsView>,
    needs_code: bool,
    running: bool,
    manual: bool,
}

fn login<'a>(s: &'a Snapshot, provider: AccountProvider) -> Login<'a> {
    let home = s.home_accounts.as_ref().filter(|_| provider == AccountProvider::Claude && s.account_scope_home);
    let local = s.login_job.as_ref().filter(|job| job.provider == provider).map(|job| &job.state);
    let home_state = |want: &str| home.and_then(|h| h.login.as_ref()).is_some_and(|(_, state, _)| state == want);
    let needs_code = if home.is_some() { home_state("need_code") } else { local == Some(&crate::settings::LoginState::NeedCode) };
    let running = if home.is_some() { home_state("running") } else { local == Some(&crate::settings::LoginState::Running) };
    let login_id = match home {
        Some(h) => h.login.as_ref().map(|(id, _, _)| id.as_str()),
        None => s.login_job.as_ref().filter(|job| job.provider == provider).map(|job| job.id.as_str()),
    };
    let manual = provider == AccountProvider::Claude && login_id.is_some_and(|id| {
        if id.is_empty() {
            home.is_none()
        } else {
            home.map_or(s.accounts.as_ref(), |h| h.accounts.as_ref()).iter()
                .any(|row| row.provider == AccountProvider::Claude && row.id == id)
        }
    });
    Login { home, needs_code, running, manual }
}

fn account_groups(s: &Snapshot, provider: AccountProvider) -> Vec<Group> {
    let state = login(s, provider);
    let mut group = Group::new(Some(provider.label()));
    if !state.needs_code && !state.running {
        let add = match provider {
            AccountProvider::Claude => SettingsAction::AddClaudeAccount,
            AccountProvider::Codex => SettingsAction::AddCodexAccount,
        };
        group.push(Row::new("", "", Some(Control::Buttons(vec![Button::new("계정 추가", add)]))));
    }
    if provider == AccountProvider::Claude {
        if let Some(view) = s.home_accounts.as_ref() {
            group.push(Row::new("계정 기기", "", Some(Control::Popup(vec![
                Choice::new("이 기기", !s.account_scope_home, SettingsAction::AccountScopeHome(false)),
                Choice::new(view.label.clone(), s.account_scope_home, SettingsAction::AccountScopeHome(true)),
            ]))));
        }
    }
    let rows: Vec<&AccountChoice> = state.home.map_or(s.accounts.as_ref(), |h| h.accounts.as_ref())
        .iter()
        .filter(|row| row.provider == provider && (provider != AccountProvider::Claude || !row.id.is_empty()))
        .collect();
    let home_error = state.home.and_then(|h| h.error.as_deref());
    if let Some(why) = home_error {
        group.push(Row::new("", why, None).warn());
    }
    let has_shared = state.home.is_none() && s.shared_accounts.iter().any(|a| a.provider == provider);
    if rows.is_empty() && !has_shared && home_error.is_none() {
        group.push(Row::new("", "등록된 계정이 없어요. 위 「계정 추가」로 시작하세요.", None));
    }
    let slots: Vec<&str> = rows.iter().filter(|row| row.slot).map(|row| row.id.as_str()).collect();
    for row in rows {
        let place = slots.iter().position(|id| *id == row.id).map_or((0, 0), |at| (at, slots.len()));
        account_rows(&mut group, s, row, place);
    }
    login_rows(&mut group, s, provider, &state);
    let mut out = vec![group];
    if state.home.is_none() {
        out.extend(shared_group(s, provider, state.needs_code || state.running));
    }
    out
}

/// 계정 한 줄 — 이름·상태와 단추들, 그 아래 한도 막대. 줄을 눌러 바꾸던 것은 「전환」 단추가 한다.
fn account_rows(group: &mut Group, s: &Snapshot, row: &AccountChoice, (index, count): (usize, usize)) {
    let editing = s.account_label_edit.as_ref().is_some_and(|(provider, id, _)| *provider == row.provider && id == &row.id);
    if editing {
        let value = s.account_label_edit.as_ref().map(|(_, _, value)| value.clone()).unwrap_or_default();
        group.push(Row::new("별명", "", Some(Control::Field { field: SettingsInput::AccountLabel, value, placeholder: String::new() })));
        return;
    }
    let busy = s.login_job.as_ref().is_some_and(|job| matches!(job.state,
        crate::settings::LoginState::Running | crate::settings::LoginState::NeedCode))
        || s.home_accounts.as_ref().and_then(|h| h.login.as_ref())
            .is_some_and(|(_, state, _)| state == "running" || state == "need_code");
    let needs_login = row.usage_state == AccountUsageState::LoggedOut;
    let reauth = needs_login || row.login.as_ref().is_some_and(|login| login.relogin.is_some());
    let slot_actions = row.slot && !busy;

    let mut buttons = Vec::new();
    if !row.active && !needs_login && !busy {
        buttons.push(Button::new("전환", SettingsAction::SwitchAccount(row.provider, row.id.clone())));
    }
    if reauth && !busy {
        let label = if row.email.is_empty() && !row.slot { "로그인" } else { "다시 로그인" };
        buttons.push(Button::new(label, SettingsAction::ReauthAccount(row.provider, row.id.clone(), settings::LoginBrowser::Default)).primary());
    }
    if slot_actions {
        if count > 1 {
            buttons.push(Button::new("위로", SettingsAction::MoveAccount(row.provider, row.id.clone(), -1)).symbol("arrow.up").enabled(index > 0));
            buttons.push(Button::new("아래로", SettingsAction::MoveAccount(row.provider, row.id.clone(), 1)).symbol("arrow.down").enabled(index + 1 < count));
        }
        buttons.push(Button::new("별명 바꾸기", SettingsAction::FocusAccountLabel(row.provider, row.id.clone())).symbol("pencil"));
        let remove = match row.provider {
            AccountProvider::Claude => SettingsAction::RemoveClaudeAccount(row.id.clone()),
            AccountProvider::Codex => SettingsAction::RemoveCodexAccount(row.id.clone()),
        };
        buttons.push(Button::new("계정 제거", remove).symbol("trash").destructive());
    }

    let (status, warn) = account_status(s, row, needs_login);
    let label = if row.active && !needs_login { format!("{} · {}", row.name, crate::native_strings::text("사용 중")) } else { row.name.clone() };
    let mut line = Row::new(label, status, (!buttons.is_empty()).then_some(Control::Buttons(buttons)));
    if let Some(art) = brand_art(&row.email) {
        line = line.icon(RowArt::new(art, 16.0));
    }
    group.push(if warn { line.warn() } else { line });

    let lines = if needs_login { Vec::new() } else { account_usage_lines(row) };
    if lines.is_empty() {
        return;
    }
    let key = account_usage_key(row.provider, &row.id);
    let expanded = s.account_usage_expanded.contains(&key);
    let stale = row.usage_state == AccountUsageState::Failed || row.usage.as_ref().is_some_and(|badge| badge.stale);
    let meters = lines.iter().take(if expanded { lines.len() } else { 2 }).map(|line| Meter {
        label: line.label.clone(),
        pct: (line.pct / 100.0).clamp(0.0, 1.0),
        detail: if stale { String::new() } else {
            crate::resets_in_label(line.resets_at).map(|at| format!("{at} 뒤 초기화")).unwrap_or_default()
        },
        stale,
    }).collect();
    group.push(Row::new("", "", Some(Control::Meters(meters))));
    if lines.len() > 2 {
        let label = if expanded { "모델별 사용량 접기" } else { "모델별 사용량" };
        group.push(Row::new("", "", Some(Control::Buttons(vec![Button::target(label, Target::AccountUsage(key))]))));
    }
}

/// 계정 줄 둘째 줄 — wgpu `account_row` 와 같은 차례로 로그인 진행·필요·한도 요약을 고르고, 로그인 만료 안내를 잇는다.
fn account_status(s: &Snapshot, row: &AccountChoice, needs_login: bool) -> (String, bool) {
    let home_status = s.home_accounts.as_ref().filter(|_| row.provider == AccountProvider::Claude && s.account_scope_home)
        .and_then(|home| home.login.as_ref())
        .and_then(|(id, state, error)| (id == &row.id).then(|| match state.as_str() {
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
    let job = home_status.or(local_status);
    let first = if row.login.is_some() {
        row.sub.clone()
    } else if let Some(job) = &job {
        job.clone()
    } else if needs_login {
        "로그인 필요".to_string()
    } else if row.usage_state == AccountUsageState::Failed || row.sub.is_empty() {
        account_usage_summary(row).0
    } else {
        row.sub.clone()
    };
    let mut parts = vec![crate::native_strings::text(&first).into_owned()];
    let mut warn = row.sub_kind == "danger" && row.login.is_none();
    if let Some(login) = &row.login {
        let mut label = crate::native_strings::text(&job.unwrap_or_else(|| login.label.clone())).into_owned();
        let lines_empty = account_usage_lines(row).is_empty();
        let quota = match row.usage_state {
            AccountUsageState::Loading => Some("한도 조회 중…"),
            AccountUsageState::Failed if lines_empty => Some(account_usage_state_text(row.usage_state)),
            AccountUsageState::Failed => Some("이전 사용량"),
            _ => None,
        };
        if let Some(quota) = quota {
            label = format!("{label} · {}", crate::native_strings::text(quota));
        }
        parts.push(label);
        warn |= login.urgent;
    }
    parts.retain(|part| !part.is_empty());
    (parts.join("\n"), warn)
}

/// 로그인 중인 칸의 기기 코드·코드 넣기·취소.
fn login_rows(group: &mut Group, s: &Snapshot, provider: AccountProvider, state: &Login) {
    let device = s.login_job.as_ref()
        .filter(|job| job.provider == provider && job.state == crate::settings::LoginState::Running)
        .and_then(|job| job.device.clone())
        .filter(|(_, code)| !code.is_empty());
    if let Some((url, code)) = device {
        group.push(Row::new("", "이 코드를 아래 주소에 입력하세요 — 폰에서 해도 돼요", None));
        group.push(Row::new(code, url, None));
    }
    if state.needs_code || (state.running && state.manual) {
        group.push(Row::new("", "브라우저에 코드가 나오면 아래에 붙여넣고 확인하세요.", None));
        group.push(Row::new("로그인 코드", "", Some(Control::Field {
            field: SettingsInput::LoginCode,
            value: s.login_code.clone(),
            placeholder: String::new(),
        })));
        group.push(Row::new("", "", Some(Control::Buttons(vec![
            Button::target("붙여넣기", Target::Paste(SettingsInput::LoginCode)),
            Button::new("로그인 취소", SettingsAction::CancelLogin),
            Button::new("확인", SettingsAction::SubmitLoginCode).primary(),
        ]))));
    } else if state.running {
        group.push(Row::new("로그인 진행 중", "", Some(Control::Buttons(vec![Button::new("로그인 취소", SettingsAction::CancelLogin)]))));
    }
}

/// 다른 기기에만 로그인된 계정 — 줄마다 「로그인」이 이 기기에 새 슬롯을 만든다.
fn shared_group(s: &Snapshot, provider: AccountProvider, busy: bool) -> Option<Group> {
    let adopting = s.login_job.as_ref().and_then(|job| job.adopting.as_deref());
    let rows: Vec<&SharedChoice> = s.shared_accounts.iter()
        .filter(|a| a.provider == provider && adopting != Some(a.key.as_str()))
        .collect();
    if rows.is_empty() && s.shared_error.is_none() {
        return None;
    }
    let mut group = Group::new(Some("다른 기기에 있는 계정"));
    if rows.is_empty() {
        if let Some(why) = s.shared_error.as_deref() {
            group.push(Row::new("", format!("{} — {why}", crate::native_strings::text("목록을 못 받았어요")), None));
        }
        return Some(group);
    }
    for a in rows {
        let control = (!busy).then(|| Control::Buttons(vec![
            Button::new("로그인", SettingsAction::AdoptSharedAccount(provider, a.key.clone())),
        ]));
        let mut line = Row::new(a.name.clone(), a.sub.clone(), control);
        if let Some(art) = brand_art(&a.email) {
            line = line.icon(RowArt::new(art, 16.0));
        }
        group.push(line);
    }
    Some(group)
}

fn autoswitch(s: &Snapshot) -> Group {
    let home = s.home_accounts.as_ref().filter(|_| s.account_scope_home);
    let on = home.map_or(s.account_autoswitch, |h| h.autoswitch);
    let accounts = home.map_or(s.accounts.as_ref(), |h| h.accounts.as_ref());
    let named = accounts.iter().filter(|row| row.provider == AccountProvider::Claude && !row.id.is_empty()).count();
    let codex = accounts.iter().filter(|row| row.provider == AccountProvider::Codex).count();
    let mut group = Group::new(None);
    group.push(if named >= 2 || codex >= 2 || on {
        Row::new("한도에 맞춰 자동 전환", "", Some(Control::Switch { on, toggle: SettingsAction::ToggleAccountAutoswitch }))
    } else {
        Row::new("한도에 맞춰 자동 전환", "Claude나 Codex 계정이 2개 이상이면 켤 수 있어요", None)
    });
    if on {
        let fine = home.is_none_or(|h| h.fine_threshold);
        let setting = RangeSetting::Autoswitch { fine };
        let (min, max) = setting.bounds();
        let pct = home.map_or(s.account_autoswitch_pct, |h| h.autoswitch_pct).round() as u32;
        group.push(Row::new("전환 기준", "", Some(Control::Slider {
            min,
            max,
            value: pct,
            unit: setting.unit(),
            action: Ramp(SettingsAction::AccountAutoswitchPct),
        })));
        group = group.footer("기준에 닿으면 위에서부터 여유 있는 계정으로 바꿔요.");
    }
    group
}

/// 「에이전트 기본값」·「새 작업의 권한」·「에이전트 상태줄」 — wgpu `paint_setup_section(.., 2)` 와 같다.
fn defaults(s: &Snapshot) -> Vec<Group> {
    let agent = Group::new(Some("에이전트 기본값"))
        .row(Row::new("기본 에이전트", "", Some(Control::Popup(vec![
            Choice::new("Claude Code", s.preferred_agent == "claude", SettingsAction::PreferredAgent("claude")),
            Choice::new("Codex", s.preferred_agent == "codex", SettingsAction::PreferredAgent("codex")),
        ]))))
        .row(Row::new(
            "소환할 때 섞어 부르기",
            "여유 있는 계정이 있으면 지금 덜 쓰는 에이전트를 불러요. 같으면 기본 에이전트를 불러요.",
            Some(Control::Switch { on: s.summon_mix, toggle: SettingsAction::SummonMix(!s.summon_mix) }),
        ));
    let mut permissions = Group::new(Some("새 작업의 권한"));
    for (i, (provider, label)) in [("claude", "Claude Code"), ("codex", "Codex")].into_iter().enumerate() {
        let choices = [("기존 설정", "default"), ("작업 폴더", "workspace"), ("제한 없음", "unrestricted")]
            .into_iter()
            .map(|(name, mode)| Choice::new(name, s.agent_permissions[i] == mode, SettingsAction::AgentPermission(provider, mode)))
            .collect();
        permissions.push(Row::new(label, "", Some(Control::Popup(choices))));
    }
    let permissions = permissions.footer("「작업 폴더」는 폴더 안 편집을 허용하고, 「제한 없음」은 승인을 묻지 않아요.");
    let custom = s.agent_statusline_customized;
    let mut statusline = Group::new(Some("에이전트 상태줄")).row(Row::new("상태줄 직접 설정", "", Some(Control::Switch {
        on: custom,
        toggle: SettingsAction::AgentStatuslineCustom(!custom),
    })));
    if custom {
        statusline.push(Row::new("미리보기", agent_statusline_preview(s.agent_statusline), None));
        for (i, (field, label)) in [("model", "모델 이름"), ("usage", "컨텍스트 사용량"), ("cwd", "작업 폴더")].into_iter().enumerate() {
            statusline.push(Row::new(label, "", Some(Control::Switch {
                on: s.agent_statusline[i],
                toggle: SettingsAction::AgentStatusline(field, !s.agent_statusline[i]),
            })));
        }
        statusline = statusline.footer("Claude는 다음 표시부터, Codex는 새 작업부터 적용돼요.");
    }
    vec![agent, permissions, statusline]
}

fn program_resume(s: &Snapshot) -> Group {
    use crate::program_resume::Kind;
    let mut group = Group::new(Some("재시작 때 다시 켤 프로그램"));
    for kind in Kind::ALL {
        let rule = s.program_resume.get(kind);
        let mut hint = crate::native_strings::text(kind.hint()).into_owned();
        if !rule.dirs.is_empty() {
            hint.push_str(&format!(" · 폴더 {}", rule.dirs.join(", ")));
        }
        if !rule.drop.is_empty() {
            hint.push_str(&format!(" · 빼는 플래그 {}", rule.drop.join(" ")));
        }
        group.push(Row::new(kind.label(), hint, Some(Control::Switch { on: rule.on, toggle: SettingsAction::ProgramResume(kind) })));
    }
    group.footer("켠 것만 앱을 다시 켠 뒤 같은 칸에서 다시 실행해요. 폴더 제한과 뺄 플래그는 settings.json의 program_resume에 적어요.")
}
