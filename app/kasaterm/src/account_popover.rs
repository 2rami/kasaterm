use super::*;

type Rect = (f32, f32, f32, f32);

pub(super) struct PopoverLayout {
    pub frame: Rect,
    pub body_height: f32,
    pub scroll_max: f32,
    pub above: bool,
}

pub(super) fn layout(
    viewport: (f32, f32),
    status_h: f32,
    anchor: Rect,
    width: f32,
    fixed_height: f32,
    content_height: f32,
) -> PopoverLayout {
    let (ax, ay, aw, ah) = anchor;
    let width = width.min((viewport.0 - 16.0).max(0.0));
    // 위로 열면 제목줄, 아래로 열면 상태줄 앞 4 에서 멈춘다(`layer::float_span`). 아래 여유를 창 바닥까지
    // 재던 때는 아래로 연 목록이 상태줄을 덮었다(2026-12-16).
    let (top, bottom) = crate::layer::float_span(viewport.1, status_h);
    let above_room = (ay - top - 4.0).max(0.0);
    let below_room = (bottom - 4.0 - ay - ah).max(0.0);
    let above = above_room >= below_room;
    let available = if above { above_room } else { below_room };
    let height = (fixed_height + content_height.min(MAX_ACCOUNT_HEIGHT)).min(available);
    let body_height = (height - fixed_height).max(0.0);
    let x = (ax + aw - width).clamp(8.0, (viewport.0 - width - 8.0).max(8.0));
    let y = if above { ay - height } else { ay + ah };
    PopoverLayout {
        frame: (x, y, width, height),
        body_height,
        scroll_max: (content_height - body_height).max(0.0),
        above,
    }
}

pub(super) struct Frame<'a> {
    pub open: bool,
    pub anchor: Option<Rect>,
    pub viewport: (f32, f32),
    pub status_h: f32,
    pub cursor: (f32, f32),
    pub accounts: AccountSettings<'a>,
    pub provider: Option<AccountProvider>,
    pub claude_observations: &'a ClaudeObservations,
    pub claude_notice: Option<&'a crate::session::SyncNotice>,
}

pub(super) struct MenuState<'a> {
    pub hits: &'a mut Vec<(AccountMenuItem, Rect)>,
    pub rect: &'a mut Option<Rect>,
    pub body_rect: &'a mut Option<Rect>,
    pub scroll: &'a mut f32,
    pub scroll_max: &'a mut f32,
}

struct AccountRow {
    id: String,
    name: String,
    email: Option<String>,
    login: Option<crate::settings::ClaudeLoginStatus>,
    active: bool,
    status: &'static str,
    windows: Vec<crate::UsageWindowBadge>,
    stale: bool,
}

const ROW_HEIGHT: f32 = 46.0;
const HEADER_HEIGHT: f32 = 39.0;
const FOOTER_HEIGHT: f32 = 34.0;
const RESET_HEIGHT: f32 = 32.0;
const MAX_ACCOUNT_HEIGHT: f32 = 6.0 * ROW_HEIGHT;

fn account_rows(frame: &Frame<'_>, provider: AccountProvider) -> Vec<AccountRow> {
    match provider {
        AccountProvider::Claude => frame.accounts.claude_list.iter()
            .filter(|a| !a.id.is_empty()).enumerate().map(|(i, account)| {
                let id = &account.id;
                let (badge, status) = frame.claude_observations.get(id)
                    .map(|(badge, status)| (badge.as_ref(), *status)).unwrap_or((None, "loading"));
                let windows = badge.map_or_else(Vec::new, |badge| {
                    if badge.windows.is_empty() {
                        vec![crate::UsageWindowBadge {
                            label: badge.label.clone(), pct: badge.pct, resets_at: badge.resets_at,
                        }]
                    } else {
                        badge.windows.clone()
                    }
                });
                let probe = crate::settings::auth_probe(id);
                let dir = crate::settings::claude_runtime_usage_dir(id, frame.accounts.claude);
                let logged_in = crate::settings::claude_observed_login(id, &dir, probe.as_ref());
                let login = crate::settings::claude_login_status(id, probe.as_ref(), logged_in, frame.claude_notice);
                AccountRow {
                    id: id.clone(),
                    name: crate::settings::account_display(id, &account.label, &format!("계정 {}", i + 1)),
                    email: probe.map(|probe| probe.email),
                    login: Some(login),
                    active: frame.accounts.claude == id,
                    status,
                    windows,
                    stale: badge.is_some_and(|b| b.stale) || status == "failed",
                }
            }).collect(),
        AccountProvider::Codex => std::iter::once(("", "", "기본 로그인".to_string()))
            .chain(frame.accounts.codex_list.iter().enumerate().map(|(i, a)| {
                (a.id.as_str(), a.label.as_str(), format!("계정 {}", i + 2))
            }))
            .map(|(id, label, fallback)| {
                let signed_in = crate::settings::codex_logged_in(id) || crate::codexlimits::seeded_for_probe(id);
                let limits = signed_in.then(|| crate::codexlimits::snapshot_for(id)).flatten();
                let status = if !signed_in { "logged_out" }
                    else if limits.as_ref().is_some_and(|limits| limits.stale) { "failed" }
                    else if limits.is_some() { "ready" }
                    else if crate::codexlimits::attempted_for(id) { "failed" }
                    else { "loading" };
                AccountRow {
                    id: id.to_string(),
                    name: crate::settings::codex_account_display(id, label, &fallback),
                    email: crate::settings::codex_identity(id),
                    login: None,
                    active: frame.accounts.codex == id,
                    status,
                    windows: limits.as_ref().map_or_else(Vec::new, crate::native_settings::codex_usage_windows),
                    stale: status == "failed",
                }
            }).collect(),
    }
}

fn text(g: &mut gpu::GpuRenderer, x: f32, y: f32, label: &str, size: f32, color: [u8; 4], bold: bool) {
    g.draw_text(x, y, label, gpu::DrawOpts { font_size: size, color, bold, italic: false });
}

fn hit(g: &mut gpu::GpuRenderer, hits: &mut Vec<(AccountMenuItem, Rect)>, rect: Rect, item: AccountMenuItem) {
    if let Some(visible) = g.clip_hit(rect) {
        hits.push((item, visible));
    }
}

fn inside(rect: Rect, (x, y): (f32, f32)) -> bool {
    x >= rect.0 && x < rect.0 + rect.2 && y >= rect.1 && y < rect.1 + rect.3
}

fn menu_button(
    g: &mut gpu::GpuRenderer,
    hits: &mut Vec<(AccountMenuItem, Rect)>,
    cursor: (f32, f32),
    rect: Rect,
    label: &str,
    item: AccountMenuItem,
    active: bool,
) {
    let hover = g.clip_hit(rect).is_some_and(|r| inside(r, cursor));
    let fill = if active { theme::lerp(theme::bg(), theme::accent(), 0.22) }
        else if hover { theme::surface_hover() }
        else { theme::bg() };
    if active || hover {
        round_rect(g, rect.0, rect.1, rect.2, rect.3, 6.0, fill);
    }
    let color = if active { theme::enforce_contrast_at(theme::accent(), fill, 4.5) } else { theme::text() };
    let label = crate::info::fit_text(g, label, (rect.2 - 12.0).max(0.0), 12.0, active);
    g.centered_chrome_text(rect, &label, gpu::DrawOpts { font_size: 12.0, color, bold: active, italic: false });
    g.hover_pointer |= hover;
    hit(g, hits, rect, item);
}

fn row_status(row: &AccountRow) -> &'static str {
    match row.status {
        "logged_out" => "로그인 필요",
        "failed" if row.windows.is_empty() => "조회 실패",
        "failed" => "이전 조회",
        "loading" => "조회 중…",
        _ if row.windows.is_empty() => "표시할 사용량 없음",
        _ => "",
    }
}

fn quota_summary(windows: &[crate::UsageWindowBadge]) -> (String, Option<f32>) {
    let get = |label| windows.iter().find(|window| window.label == label);
    let short = |window: &crate::UsageWindowBadge| match window.label.as_str() {
        "5h" => "5시간".to_string(),
        "7d" => "7일".to_string(),
        label => label.to_string(),
    };
    let part = |window: &crate::UsageWindowBadge| format!("{} {:.0}%", short(window), window.pct);
    match (get("5h"), get("7d")) {
        (Some(session), Some(weekly)) => (format!("{}  ·  {}", part(session), part(weekly)), Some(session.pct.max(weekly.pct))),
        (Some(window), None) | (None, Some(window)) => (part(window), Some(window.pct)),
        (None, None) => windows.iter().max_by(|a, b| a.pct.total_cmp(&b.pct))
            .map_or_else(|| (String::new(), None), |window| (part(window), Some(window.pct))),
    }
}

fn row_reauth(row: &AccountRow) -> bool {
    row.status == "logged_out" || row.login.as_ref().is_some_and(|login| login.relogin.is_some())
}

fn row_urgent(row: &AccountRow) -> bool {
    row.status == "logged_out" || row.login.as_ref().is_some_and(|login| login.urgent)
}

fn reauth_label(row: &AccountRow) -> &'static str {
    if row.email.as_ref().is_some_and(|email| !email.is_empty()) || !row.id.is_empty() { "다시 로그인" } else { "로그인" }
}

/// 둘째 줄 — 로그인 상태가 있으면 그것, 없으면 조회 상태나 이름과 다른 메일.
fn row_subtitle(row: &AccountRow) -> &str {
    let status = row_status(row);
    row.login.as_ref().map(|login| login.label.as_str()).unwrap_or_else(|| {
        if status.is_empty() { row.email.as_deref().filter(|email| *email != row.name).unwrap_or("") } else { status }
    })
}

/// 오른쪽 사용률과 가장 소진된 창의 값. 다시 로그인할 줄은 비운다.
fn row_quota(row: &AccountRow, reauth: bool) -> (String, Option<f32>) {
    let (quota, pressure) = if reauth { (String::new(), None) } else { quota_summary(&row.windows) };
    if row.stale && !quota.is_empty() { (format!("이전 {quota}"), pressure) } else { (quota, pressure) }
}

fn shown_provider(frame: &Frame<'_>) -> AccountProvider {
    frame.provider.unwrap_or(if frame.accounts.claude_list.is_empty() { AccountProvider::Codex } else { AccountProvider::Claude })
}

/// 초기화권 줄 — Claude 는 usage 의 grant, Codex 는 rateLimits 의 쌓아 둔 장수. 둘 다 쓰는 곳은 웹 사용량 페이지다.
fn reset_grant(frame: &Frame<'_>, provider: AccountProvider) -> Option<crate::limit_reset::ResetGrant> {
    match provider {
        AccountProvider::Claude => crate::limit_reset::current(frame.accounts.claude),
        AccountProvider::Codex => crate::codexlimits::snapshot_for(frame.accounts.codex)
            .filter(|limits| limits.reset_credits > 0)
            .map(|limits| crate::limit_reset::ResetGrant { left: limits.reset_credits, ends_at: None, usable_now: true }),
    }
}

fn sync_notice<'a>(frame: &Frame<'a>, provider: AccountProvider) -> Option<&'a crate::session::SyncNotice> {
    (provider == AccountProvider::Claude)
        .then_some(frame.claude_notice).flatten()
        .filter(|notice| notice.failed || notice.pending)
}

/// 맨 아래 버전 번호 단추의 글.
fn version_note() -> String {
    if crate::install_pending() {
        return "업데이트 준비됨".to_string();
    }
    match crate::version::state() {
        crate::version::Check::Newer(v) => format!("v{v} 받기"),
        crate::version::Check::Busy => "확인 중…".to_string(),
        crate::version::Check::Failed => "확인 다시 시도".to_string(),
        _ if crate::version::is_local_build() && !crate::version::BUILT.is_empty() =>
            format!("내 빌드 · {}", crate::version::BUILT),
        _ => format!("카사텀 {}", crate::version::label()),
    }
}

fn paint_row(
    g: &mut gpu::GpuRenderer,
    hits: &mut Vec<(AccountMenuItem, Rect)>,
    cursor: (f32, f32),
    rect: Rect,
    provider: AccountProvider,
    row: &AccountRow,
) {
    let (x, y, w, h) = rect;
    let needs_login = row.status == "logged_out";
    let reauth = row_reauth(row);
    let selectable = !row.active && !needs_login;
    let hover = selectable && g.clip_hit(rect).is_some_and(|r| inside(r, cursor));
    let bg = if hover { theme::surface_hover() } else if row.active { theme::surface_active() } else { theme::bg() };
    if hover || row.active {
        round_rect(g, x + 4.0, y + 2.0, (w - 8.0).max(0.0), h - 4.0, 6.0, bg);
    }
    let _row_layer = theme::settings_layer(bg);
    if row.active {
        round_rect(g, x + 4.0, y + 12.0, 2.0, 22.0, 1.0, theme::accent());
    }
    if selectable {
        hit(g, hits, rect, AccountMenuItem::Select(provider, row.id.clone()));
    }
    g.hover_pointer |= hover;

    let left = x + 13.0;
    let right = x + w - 13.0;
    let mut title_right = right;
    if reauth {
        let label = reauth_label(row);
        let width = crate::native_controls::button_width(g, label, 26.0, false);
        title_right -= width + 8.0;
        menu_button(g, hits, cursor, (right - width, y + 10.0, width, 26.0), label,
            AccountMenuItem::Reauth(provider, row.id.clone()), true);
    } else if row.active {
        let label = "사용 중";
        title_right -= g.measure_chrome_text(label, 10.5, false) + 8.0;
        text(g, title_right + 8.0, y + 7.0, label, 10.5, theme::text_dim(), false);
    }

    let brand = row.email.as_deref().filter(|email| !email.is_empty())
        .map(crate::account_brand::Brand::from_email);
    let name_x = left + brand.map_or(0.0, |brand| brand.width(14.0) + 6.0);
    if let Some(brand) = brand {
        brand.paint(g, left, y + 6.0, 14.0);
    }
    let name = crate::info::fit_text(g, &row.name, (title_right - name_x).max(0.0), 13.0, true);
    text(g, name_x, y + 6.0, &name, 13.0, theme::text(), true);

    let (quota, pressure) = row_quota(row, reauth);
    let quota_w = g.measure_chrome_text(&quota, 10.5, false).min((right - name_x).max(0.0) * 0.46);
    if quota_w > 0.0 {
        let color = pressure.filter(|_| !row.stale).map_or_else(theme::text_mute, usage_pct_color);
        let quota = crate::info::fit_text(g, &quota, quota_w, 10.5, false);
        text(g, right - quota_w, y + 26.0, &quota, 10.5, theme::enforce_contrast_at(color, bg, 4.5), false);
    }
    let subtitle = row_subtitle(row);
    let sub_right = if reauth { title_right } else if quota_w > 0.0 { right - quota_w - 10.0 } else { right };
    let sub = crate::info::fit_text(g, subtitle, (sub_right - name_x).max(0.0), 10.5, false);
    let color = if row_urgent(row) { theme::danger() } else { theme::text_dim() };
    text(g, name_x, y + 26.0, &sub, 10.5, theme::enforce_contrast_at(color, bg, 4.5), false);
}

pub(super) fn paint(g: &mut gpu::GpuRenderer, st: MenuState<'_>, frame: &Frame<'_>) {
    st.hits.clear();
    *st.rect = None;
    *st.body_rect = None;
    *st.scroll_max = 0.0;
    let Some(anchor) = frame.anchor.filter(|_| frame.open) else { return };
    let provider = shown_provider(frame);
    let rows = account_rows(frame, provider);
    let grant = reset_grant(frame, provider);
    let sync = sync_notice(frame, provider);
    let resend = sync.is_some() && rows.iter().any(|row| row.active && row.status != "logged_out");
    let width = 324.0_f32.min((frame.viewport.0 - 16.0).max(0.0));
    let sync_height = if sync.is_none() { 0.0 } else if resend { 54.0 } else { 26.0 };
    let content = (rows.len() as f32 * ROW_HEIGHT).max(ROW_HEIGHT) + sync_height;
    let fixed_height = HEADER_HEIGHT + FOOTER_HEIGHT + if grant.is_some() { RESET_HEIGHT } else { 0.0 };
    let panel = layout(frame.viewport, frame.status_h, anchor, width, fixed_height, content);
    let rect @ (x, y, w, h) = panel.frame;
    *st.rect = Some(rect);
    *st.scroll_max = panel.scroll_max;
    *st.scroll = st.scroll.clamp(0.0, *st.scroll_max);
    let _layer = crate::statusbar::popover_layer();
    let surface = theme::bg();
    panel_rect_outlined(g, x, y, w, h, theme::radius_md(), surface);
    let join_left = x.max(anchor.0);
    let join_right = (x + w).min(anchor.0 + anchor.2);
    if join_left < join_right {
        let edge_y = if panel.above { anchor.1 - 1.0 } else { anchor.1 + anchor.3 - 1.0 };
        g.rect(join_left, edge_y, join_right - join_left, 2.0, surface);
    }
    g.push_clip(x, y, w, h);
    let cursor = frame.cursor;

    let tab_width = (w - 26.0).max(0.0) * 0.5;
    for (i, tab) in [AccountProvider::Claude, AccountProvider::Codex].into_iter().enumerate() {
        menu_button(g, st.hits, cursor, (x + 11.0 + i as f32 * (tab_width + 4.0), y + 6.0, tab_width, 26.0),
            tab.label(), AccountMenuItem::Provider(tab), provider == tab);
    }
    let body = (x + 3.0, y + HEADER_HEIGHT, (w - 6.0).max(0.0), panel.body_height);
    *st.body_rect = Some(body);
    g.rect(x + 12.0, body.1 - 2.0, w - 24.0, 1.0, theme::border());
    g.push_clip(body.0, body.1, body.2, body.3);
    let mut row_y = body.1 - *st.scroll;
    if rows.is_empty() {
        text(g, x + 15.0, row_y + 14.0, "등록한 계정이 없어요", 12.0, theme::text_dim(), false);
        row_y += ROW_HEIGHT;
    }
    for row in &rows {
        paint_row(g, st.hits, cursor, (body.0, row_y, body.2, ROW_HEIGHT), provider, row);
        row_y += ROW_HEIGHT;
    }
    if let Some(notice) = sync {
        let label = crate::info::fit_text(g, &notice.summary, (w - 30.0).max(0.0), 10.5, true);
        text(g, x + 15.0, row_y + 8.0, &label, 10.5, if notice.failed { theme::enforce_contrast_at(theme::danger(), theme::bg(), 4.5) } else { theme::text_dim() }, true);
        if resend {
            let label = "다른 기기에 다시 보내기";
            let width = crate::native_controls::button_width(g, label, 26.0, false);
            menu_button(g, st.hits, cursor, (x + 12.0, row_y + 25.0, width.min((w - 24.0).max(0.0)), 26.0),
                label, AccountMenuItem::Select(provider, frame.accounts.claude.clone()), false);
        }
    }
    g.pop_clip();
    let mut foot = body.1 + body.3;
    crate::native_settings::paint_scroll_affordance(g, body.0, body.1, body.2, body.3, content, *st.scroll, 0.0, theme::bg());
    if let Some(grant) = grant {
        g.rect(x + 12.0, foot, (w - 24.0).max(0.0), 1.0, theme::border());
        let width = if grant.usable_now { 100.0_f32.min((w - 24.0).max(0.0)) } else { 0.0 };
        let note = crate::info::fit_text(g, &crate::limit_reset::label(&grant), (w - width - 30.0).max(0.0), 11.0, false);
        text(g, x + 15.0, foot + 9.0, &note, 11.0, theme::text_dim(), false);
        if grant.usable_now {
            menu_button(g, st.hits, cursor, (x + w - width - 12.0, foot + 3.0, width, 26.0),
                "웹에서 쓰기", AccountMenuItem::UseLimitReset(provider), true);
        }
        foot += RESET_HEIGHT;
    }
    g.rect(x + 12.0, foot, (w - 24.0).max(0.0), 1.0, theme::border());
    menu_button(g, st.hits, cursor, (x + 8.0, foot + 4.0, tab_width, 26.0),
        "코딩 에이전트 설정", AccountMenuItem::ManageAccounts, false);
    menu_button(g, st.hits, cursor, (x + w - tab_width - 8.0, foot + 4.0, tab_width, 26.0),
        &version_note(), AccountMenuItem::CheckUpdates, false);
    g.pop_clip();
}

/// 맥 계정 메뉴 — 그리는 판과 같은 줄·같은 누름(`account_menu_action`)을 NSPopover 내용으로.
#[cfg(target_os = "macos")]
impl App {
    pub(crate) fn account_menu_content(&self, tags: &mut crate::macos_ui::popovers::Tagger, max_h: u32) -> crate::macos_ui::popover::Content {
        use crate::macos_ui::popover::{Button, Content, Item, Row, Tone};
        use crate::macos_ui::popovers::Act;
        let observations: ClaudeObservations = self.set_claude_accounts.iter()
            .map(|account| (account.id.clone(), (self.claude_account_usage(&account.id), self.claude_account_status(&account.id))))
            .collect();
        let notice = crate::session::account_sync_notice(&self.set_claude_account);
        let frame = Frame {
            open: true,
            anchor: None,
            viewport: (0.0, 0.0),
            status_h: 0.0,
            cursor: (0.0, 0.0),
            accounts: AccountSettings {
                claude: &self.set_claude_account,
                claude_list: &self.set_claude_accounts,
                codex: &self.set_codex_account,
                codex_list: &self.set_codex_accounts,
            },
            provider: self.account_menu_provider,
            claude_observations: &observations,
            claude_notice: notice.as_ref(),
        };
        let mut act = |item| tags.tag(Act::Account(item));
        let provider = shown_provider(&frame);
        let rows = account_rows(&frame, provider);
        let providers = [AccountProvider::Claude, AccountProvider::Codex];
        let mut items = vec![
            Item::Segments {
                labels: providers.iter().map(|p| p.label().to_string()).collect(),
                tags: providers.iter().map(|p| act(AccountMenuItem::Provider(*p))).collect(),
                selected: providers.iter().position(|p| *p == provider).unwrap_or(0),
            },
            Item::Separator,
        ];
        if rows.is_empty() {
            items.push(Item::Text { text: "등록한 계정이 없어요".into(), tone: Tone::Secondary, small: false });
        }
        for row in &rows {
            let reauth = row_reauth(row);
            let (quota, pressure) = row_quota(row, reauth);
            let tone = match pressure.filter(|_| !row.stale) {
                Some(pct) if pct >= 80.0 => Tone::Danger,
                Some(pct) if pct >= 60.0 => Tone::Warning,
                _ => Tone::Secondary,
            };
            let subtitle = row_subtitle(row);
            let detail = match (row.active, subtitle.is_empty()) {
                (true, true) => "사용 중".to_string(),
                (true, false) => format!("사용 중 · {subtitle}"),
                (false, _) => subtitle.to_string(),
            };
            items.push(Item::Row(Row {
                name: row.name.clone(),
                current: row.active,
                detail,
                detail_tone: if row_urgent(row) { Tone::Danger } else { Tone::Secondary },
                below: true,
                trailing: (!quota.is_empty()).then_some((quota, tone)),
                tag: (!row.active && row.status != "logged_out").then(|| act(AccountMenuItem::Select(provider, row.id.clone()))),
                buttons: if reauth { vec![Button::new(reauth_label(row), act(AccountMenuItem::Reauth(provider, row.id.clone())))] } else { Vec::new() },
                ..Row::default()
            }));
        }
        if let Some(notice) = sync_notice(&frame, provider) {
            items.push(Item::Text { text: notice.summary.clone(), tone: if notice.failed { Tone::Danger } else { Tone::Secondary }, small: true });
            if rows.iter().any(|row| row.active && row.status != "logged_out") {
                items.push(Item::Buttons(vec![Button::new("다른 기기에 다시 보내기", act(AccountMenuItem::Select(provider, self.set_claude_account.clone())))]));
            }
        }
        if let Some(grant) = reset_grant(&frame, provider) {
            items.push(Item::Separator);
            items.push(Item::Row(Row {
                name: crate::limit_reset::label(&grant),
                buttons: if grant.usable_now { vec![Button::new("웹에서 쓰기", act(AccountMenuItem::UseLimitReset(provider)))] } else { Vec::new() },
                ..Row::default()
            }));
        }
        items.push(Item::Separator);
        items.push(Item::Buttons(vec![
            Button::new("코딩 에이전트 설정", act(AccountMenuItem::ManageAccounts)),
            Button::new(version_note(), act(AccountMenuItem::CheckUpdates)),
        ]));
        Content { items, min_w: 324, max_w: 324, max_h, transient: true }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_caps_height_on_large_displays() {
        let p = layout((1200.0, 1000.0), 30.0, (950.0, 970.0, 150.0, 30.0),
            324.0, HEADER_HEIGHT + FOOTER_HEIGHT, 30.0 * ROW_HEIGHT);
        assert_eq!(p.body_height, MAX_ACCOUNT_HEIGHT);
        assert_eq!(p.scroll_max, 24.0 * ROW_HEIGHT);
        assert_eq!(p.frame.1 + p.frame.3, 970.0);
    }

    #[test]
    fn bottom_trigger_and_panel_share_an_edge() {
        let p = layout(
            (1200.0, 800.0),
            28.0,
            (980.0, 772.0, 140.0, 28.0),
            380.0,
            127.0,
            240.0,
        );
        assert!(p.above);
        assert_eq!(p.frame.1 + p.frame.3, 772.0);
        assert_eq!(p.frame.0 + p.frame.2, 1120.0);
        assert_eq!(p.scroll_max, 0.0);
    }

    #[test]
    fn narrow_window_keeps_the_full_panel_inside() {
        let p = layout(
            (300.0, 500.0),
            28.0,
            (250.0, 472.0, 42.0, 28.0),
            380.0,
            127.0,
            200.0,
        );
        assert_eq!(p.frame.0, 8.0);
        assert_eq!(p.frame.2, 284.0);
        assert!(p.frame.0 + p.frame.2 <= 292.0);
    }

    #[test]
    fn long_accounts_scroll_without_moving_fixed_chrome() {
        let p = layout(
            (800.0, 400.0),
            28.0,
            (620.0, 372.0, 100.0, 28.0),
            380.0,
            127.0,
            2000.0,
        );
        assert_eq!(p.frame.1, crate::title_h() + 4.0);
        assert_eq!(p.frame.3 - p.body_height, 127.0);
        assert_eq!(p.scroll_max + p.body_height, 2000.0);
    }

    #[test]
    fn upper_trigger_opens_below_without_a_gap() {
        let p = layout(
            (800.0, 600.0),
            28.0,
            (10.0, 50.0, 120.0, 28.0),
            380.0,
            127.0,
            200.0,
        );
        assert!(!p.above);
        assert_eq!(p.frame.1, 78.0);
        assert_eq!(p.frame.0, 8.0);
    }

    #[test]
    fn long_list_opened_below_stops_above_the_status_bar() {
        let p = layout((600.0, 420.0), 26.0, (420.0, 42.0, 150.0, 26.0), 324.0, 127.0, 8.0 * ROW_HEIGHT);
        assert!(!p.above);
        assert_eq!(p.frame.1, 68.0);
        assert_eq!(p.frame.1 + p.frame.3, 420.0 - 26.0 - 4.0);
        assert!(p.scroll_max > 0.0);
    }
}
