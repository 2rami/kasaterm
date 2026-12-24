//! 하단 상태줄에서 **펼쳐지는 것들**. 상태줄 본체(계정 게이지·칩)는 `render.rs`
//! 의 프레임 끝에서 그리고, 여기 있는 건 그 위로 떠오르는 팝오버다.
//!
//! 분리한 이유는 순서다 — 팝오버는 pane·독·상태줄이 다 그려진 **뒤에** 얹혀야
//! 하고, 클릭도 그 역순으로 가장 먼저 잡아야 한다. 그리는 자리와 잡는 자리가
//! 둘 다 본체와 떨어져 있으니 코드도 떼어 둔다.

use crate::gpu;
#[cfg(target_os = "macos")]
pub(crate) mod appkit;
mod devices;
pub(crate) mod notes;
#[cfg(target_os = "macos")]
mod sleep;
mod usage;
use crate::state;
use crate::theme;
use crate::{hover_rect, panel_rect_outlined, round_rect};

/// 두 줄짜리 행. 예전 32 는 두 줄을 밀어 넣기만 했지 사이를 두지 못해, 정체와
/// 주소가 한 덩어리로 뭉쳐 보였다(2026-08-15 「깔끔하게 뭐가 뭔지」).
const ROW_H: f32 = 44.0;
const HEAD_H: f32 = 38.0;
const GROUP_H: f32 = 30.0;
const PAD: f32 = 6.0;
const POP_W: f32 = 364.0;
/// 좌우 여백. 제목·머리·행이 같은 값을 써야 세로선이 하나로 선다.
const PADX: f32 = 14.0;
/// 포트 번호 칼럼의 **고정** 폭. 네 자리와 다섯 자리가 섞이므로 폭을 재서 이어
/// 붙이면 다음 칼럼이 행마다 들쭉날쭉해진다.
const COL_PORT: f32 = 54.0;

fn hit(cursor: (f32, f32), r: &(f32, f32, f32, f32)) -> bool {
    cursor.0 >= r.0 && cursor.0 <= r.0 + r.2 && cursor.1 >= r.1 && cursor.1 <= r.1 + r.3
}

pub(super) fn popover_layer() -> theme::SettingsLayer {
    theme::settings_layer(theme::settings_card())
}

/// 상태줄 팝오버. 상태줄을 다 그린 **뒤에** 부른다.
///
/// `App` 메서드가 아니라 자유 함수인 건 borrow 때문이다 — 렌더는 `self.gpu` 를
/// 이미 빌린 안쪽에서 돌아서, 거기서 `&mut self` 를 다시 잡으면 컴파일이 막힌다.
/// 필드를 따로 받으면 서로 겹치지 않는 빌림이라 통과한다.
pub(crate) fn paint_popover(
    g: &mut gpu::GpuRenderer,
    sb: &mut state::StatusbarState,
    view: &crate::info::InfoSnap,
    cursor: (f32, f32),
    win_w: f32,
    win_h: f32,
) {
    sb.popover_hits.clear();
    sb.popover_rect = None;
    let Some((kind, anchor)) = sb.popover else {
        return;
    };
    // 맥은 같은 판을 NSPopover 로 띄운다(`appkit`). 여기 그리면 두 판이 겹친다.
    if cfg!(target_os = "macos") {
        return;
    }
    g.icon_tooltips.begin_frame();
    let _layer = popover_layer();
    match kind {
        state::StatusbarPopover::Ports => {
            paint_ports_popover(g, sb, view, cursor, anchor, win_w, win_h)
        }
        state::StatusbarPopover::Schedules => {
            paint_schedules_popover(g, sb, view, cursor, anchor, win_w, win_h)
        }
        state::StatusbarPopover::Tunnel => paint_tunnel_popover(g, sb, cursor, anchor, win_w),
        state::StatusbarPopover::Link | state::StatusbarPopover::Build => devices::paint(g, sb, cursor, anchor, (win_w, win_h)),
        state::StatusbarPopover::Chrome => paint_chrome_popover(g, sb, cursor, anchor, win_w, win_h),
        state::StatusbarPopover::Usage => {
            if sb.usage_inspected.is_some() { usage::paint(g, sb, cursor, anchor, (win_w, win_h)); }
            else { paint_usage_popover(g, sb, view, cursor, anchor, win_w, win_h); }
        }
        state::StatusbarPopover::Clipboard => {
            paint_clipboard_popover(g, sb, cursor, anchor, win_w, win_h)
        }
        state::StatusbarPopover::Notes => notes::paint(g, sb, cursor, anchor, (win_w, win_h)),
        #[cfg(target_os = "macos")]
        state::StatusbarPopover::Sleep => sleep::paint(g, sb, cursor, anchor, win_w),
        #[cfg(not(target_os = "macos"))]
        state::StatusbarPopover::Sleep => {}
    }
}

/// 종 판이 쪽지 위에 세울 경고 — 메모리·디스크·잠자기. 하나도 없으면 `None`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AlertSummary {
    pub(crate) lines: Vec<AlertLine>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AlertLine {
    pub(crate) kind: AlertKind,
    pub(crate) title: String,
    pub(crate) detail: String,
    pub(crate) level: AlertLevel,
}

/// `Quiet` 은 알아 둘 상태일 뿐이라 판에만 적고 점은 켜지 않는다 — 켜 두면 새 쪽지의 점과 가를 수 없다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum AlertLevel {
    Quiet,
    Caution,
    Danger,
}

impl AlertLevel {
    pub(crate) fn tone(self) -> Option<[u8; 4]> {
        match self {
            Self::Quiet => None,
            Self::Caution => Some(theme::attention()),
            Self::Danger => Some(theme::danger()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AlertKind {
    Memory,
    Disk,
    Sleep,
}

impl AlertSummary {
    /// 점 색 — 가장 급한 줄의 색. 알아 둘 상태뿐이면 점이 없다.
    pub(crate) fn tone(&self) -> Option<[u8; 4]> {
        self.lines.iter().map(|line| line.level).max().and_then(AlertLevel::tone)
    }

    pub(crate) fn tip(&self) -> String {
        self.lines.iter().map(|line| line.title.as_str()).collect::<Vec<_>>().join(" · ")
    }
}

/// 하단바가 따로 세우던 메모리 경고·디스크 경고 카드·잠자기 상태를 한 묶음으로. 급한 것부터.
pub(crate) fn alert_summary(sb: &state::StatusbarState, disk: Option<&crate::disk_warning::Card>) -> Option<AlertSummary> {
    let mut lines = Vec::new();
    let gb = |b: u64| b as f32 / (1024.0 * 1024.0 * 1024.0);
    if let Some(m) = sb.mem.filter(|m| m.advice() != crate::sysmem::Advice::Ok) {
        let advice = m.advice();
        lines.push(AlertLine {
            kind: AlertKind::Memory,
            title: advice.headline().to_string(),
            detail: format!("{} · {:.1}G / {:.0}G", m.extra_reason().unwrap_or_else(|| m.detail()), gb(m.wired), gb(m.total)),
            level: if advice.is_danger() { AlertLevel::Danger } else { AlertLevel::Caution },
        });
    } else if let Some(a) = sb.usage_outside.iter().filter(|a| a.is_hog()).max_by(|a, b| a.cpu.total_cmp(&b.cpu)) {
        lines.push(AlertLine {
            kind: AlertKind::Memory,
            title: format!("{} CPU {:.0}%", crate::input::short_app_name(&a.name), a.cpu),
            detail: "계속 코어를 쓰고 있어요".into(),
            level: AlertLevel::Danger,
        });
    }
    if let Some(card) = disk {
        let level = if card.critical { AlertLevel::Danger } else { AlertLevel::Caution };
        lines.push(AlertLine { kind: AlertKind::Disk, title: card.title.clone(), detail: card.detail.clone(), level });
    }
    #[cfg(target_os = "macos")]
    {
        use crate::lid_away::Glance;
        let glance = crate::lid_away::glance();
        if matches!(glance, Glance::Awake | Glance::NeedsSetup) {
            lines.push(AlertLine {
                kind: AlertKind::Sleep,
                title: glance.label().to_string(),
                detail: crate::lid_away::status_line().unwrap_or_default().to_string(),
                level: if glance == Glance::NeedsSetup { AlertLevel::Caution } else { AlertLevel::Quiet },
            });
        }
    }
    (!lines.is_empty()).then_some(AlertSummary { lines })
}

/// 사용량 그림 이름 — 쓴 몫만큼 물이 찬 물방울(윤곽은 흐리게). 5% 눈금.
pub(crate) fn usage_ring_name(pct: f32) -> String {
    format!("usage-ring-{}", ((pct.clamp(0.0, 100.0) / 5.0).round() as usize).min(RING_STEPS))
}

const RING_STEPS: usize = 20;

static RINGS: std::sync::LazyLock<Vec<(String, String)>> = std::sync::LazyLock::new(|| {
    (0..=RING_STEPS).map(|step| (format!("usage-ring-{step}"), ring_svg(step))).collect()
});

fn ring_svg(step: usize) -> String {
    crate::raindrop::fill_svg(step as f32 / RING_STEPS as f32, 0.0, 0.32)
}

/// `GpuRenderer::queue_icon` 이 이름으로 찾는 고리 그림.
pub(crate) fn ring_svg_named(name: &str) -> Option<&'static str> {
    if !name.starts_with("usage-ring-") {
        return None;
    }
    RINGS.iter().find(|(n, _)| n == name).map(|(_, svg)| svg.as_str())
}

/// 펼친 클립의 내용 — 비밀은 가린다.
pub(super) fn clip_detail(item: &crate::clipboard::Item) -> String {
    if item.secret { "비밀 값은 가려져 있어요. 복사해서 사용하세요.".to_string() } else { item.text.clone() }
}

// 내용을 확인하는 클릭이 현재 클립보드를 바꾸지 않도록 펼치기와 복사를 분리한다.
fn paint_clipboard_popover(
    g: &mut gpu::GpuRenderer,
    sb: &mut state::StatusbarState,
    cursor: (f32, f32),
    anchor: (f32, f32, f32, f32),
    win_w: f32,
    win_h: f32,
) {
    const HEAD_H: f32 = 34.0;
    const ROW: f32 = 34.0;
    const LINE: f32 = 18.0;
    let items = crate::clipboard::history();
    let w = 400.0_f32.min((win_w - 16.0).max(1.0));
    if !items.iter().any(|item| Some(item.id) == sb.clip_expanded) {
        sb.clip_expanded = None;
    }
    let detail = items.iter().find(|item| Some(item.id) == sb.clip_expanded).map(|item| {
        crate::clipboard::wrap_text(&clip_detail(item), (w - 44.0).max(1.0), |line| g.measure_chrome_text(line, 12.0, false))
    }).unwrap_or_default();
    let body = ROW * items.len().max(1) as f32 + if detail.is_empty() { 0.0 } else { detail.len() as f32 * LINE + 12.0 };
    let inner = body.min((anchor.1.min(win_h) - HEAD_H - 22.0).max(1.0)).min((win_h * 0.65).max(1.0))
        .min((crate::layer::room_above(anchor.1) - HEAD_H - 8.0).max(1.0));
    let h = HEAD_H + inner + 8.0;
    let x = (anchor.0 + anchor.2 - w).clamp(8.0, (win_w - w - 8.0).max(8.0));
    let y = crate::layer::top_above(anchor.1, h);
    sb.popover_rect = Some((x, y, w, h));
    panel_rect_outlined(g, x, y, w, h, theme::radius_md(), theme::bg());

    g.draw_text(
        x + 12.0,
        y + 10.0,
        "최근 복사",
        gpu::DrawOpts { font_size: 12.0, color: theme::text(), bold: true, italic: false },
    );
    let hint = crate::info::fit_text(g, "눌러서 내용 보기", (w - 100.0).max(0.0), 10.0, false);
    let hint_w = g.measure_chrome_text(&hint, 10.0, false);
    g.draw_text(
        x + w - 12.0 - hint_w,
        y + 12.0,
        &hint,
        gpu::DrawOpts { font_size: 10.0, color: theme::text_mute(), bold: false, italic: false },
    );

    sb.popover_scroll = sb.popover_scroll.clamp(0.0, (body - inner).max(0.0));
    g.push_clip(x + 6.0, y + HEAD_H, (w - 12.0).max(0.0), inner);
    let mut oy = y + HEAD_H - sb.popover_scroll;
    for (i, item) in items.iter().enumerate() {
        let expanded = sb.clip_expanded == Some(item.id);
        let r = (x + 6.0, oy, w - 12.0, ROW);
        let hov = hit(cursor, &r);
        if hov || expanded {
            round_rect(g, r.0, r.1, r.2, r.3, theme::radius_sm(), theme::surface_hover());
        }
        // 지금 것은 굵게 — 목록에서 눈이 먼저 닿아야 하는 줄이다. 비밀은 가린 채.
        let preview = crate::info::fit_text(g, &crate::clipboard::preview_item(item, 120), (w - 114.0).max(0.0), 12.0, i == 0);
        g.queue_icon(if expanded { "chevron-down" } else { "chevron-right" }, r.0 + 5.0, oy + 10.0, 14.0, theme::text_dim());
        g.draw_text(
            r.0 + 24.0,
            oy + 10.0,
            &preview,
            gpu::DrawOpts {
                font_size: 12.0,
                color: if i == 0 { theme::text() } else { theme::text_dim() },
                bold: i == 0,
                italic: false,
            },
        );
        if let Some(rect) = g.clip_hit((r.0, r.1, (r.2 - 58.0).max(0.0), r.3)) {
            sb.popover_hits.push((state::StatusbarHit::PickClip(item.id), rect));
        }
        let copy = (x + w - 62.0, oy + 3.0, 48.0, 28.0);
        round_rect(g, copy.0, copy.1, copy.2, copy.3, theme::radius_sm(), if hit(cursor, &copy) { theme::surface_hover() } else { theme::surface() });
        g.draw_text(copy.0 + 12.0, copy.1 + 7.0, "복사", gpu::DrawOpts { font_size: 12.0, color: theme::text(), bold: false, italic: false });
        if let Some(rect) = g.clip_hit(copy) { sb.popover_hits.push((state::StatusbarHit::CopyClip(item.id), rect)); }
        oy += ROW;
        if expanded {
            for line in &detail {
                if g.clip_visible(x, oy, w, LINE) {
                    g.draw_text(x + 22.0, oy + 3.0, line, gpu::DrawOpts { font_size: 12.0, color: theme::text_dim(), bold: false, italic: false });
                }
                oy += LINE;
            }
            oy += 12.0;
        }
    }
    if items.is_empty() {
        g.draw_text(
            x + 12.0,
            y + HEAD_H + 4.0,
            "아직 복사한 것이 없다",
            gpu::DrawOpts {
                font_size: 11.0,
                color: theme::text_mute(),
                bold: false,
                italic: false,
            },
        );
    }
    g.pop_clip();
    if body > inner {
        let thumb = (inner * inner / body).max(16.0).min(inner);
        let ty = y + HEAD_H + (inner - thumb) * sb.popover_scroll / (body - inner);
        round_rect(g, x + w - 5.0, ty, 3.0, thumb, 1.5, theme::text_mute());
    }
    if let Some((id, mx, my)) = sb.clip_menu {
        if items.iter().any(|item| item.id == id) {
            let mw = 142.0_f32.min((win_w - 16.0).max(1.0));
            let mx = mx.clamp(8.0, (win_w - mw - 8.0).max(8.0));
            let my = my.clamp(crate::title_h() + 4.0, (win_h - 72.0).max(crate::title_h() + 4.0));
            let fill = theme::surface();
            panel_rect_outlined(g, mx, my, mw, 64.0, theme::radius_sm(), fill);
            let _menu_layer = theme::settings_layer(fill);
            for (n, label, action) in [(0, "복사", state::StatusbarHit::CopyClip(id)), (1, "목록에서 삭제", state::StatusbarHit::RemoveClip(id))] {
                let rect = (mx + 4.0, my + 4.0 + n as f32 * 28.0, mw - 8.0, 28.0);
                if hit(cursor, &rect) { round_rect(g, rect.0, rect.1, rect.2, rect.3, theme::radius_sm(), theme::surface_hover()); }
                let label = crate::info::fit_text(g, label, rect.2 - 16.0, 12.0, false);
                g.draw_text(rect.0 + 8.0, rect.1 + 7.0, &label, gpu::DrawOpts { font_size: 12.0, color: theme::text(), bold: false, italic: false });
                sb.popover_hits.insert(0, (action, rect));
            }
        } else { sb.clip_menu = None; }
    }
}

/// 사용량 판의 표본 — 그리는 판과 맥 판이 같은 목록·나머지·바깥 앱을 같은 잣대로 본다.
pub(super) struct UsageModel {
    pub list: Vec<(u32, f32, u64, String)>,
    pub rest: Option<(usize, f32, u64)>,
    pub outside: Vec<crate::input::AppUsage>,
    pub cpu_tab: bool,
}

pub(super) fn usage_model(sb: &state::StatusbarState) -> UsageModel {
    let cpu_tab = sb.usage_tab == state::UsageTab::Cpu;
    // 수집한 만큼 전부 담는다 — 넘치는 몫은 스크롤이 맡는다. 예전엔 여기서 8개로
    // 자르고 나머지를 「그 외 N개」 한 줄로 접었는데, 그 여덟이 전체의 39% 뿐이라
    // (실측 2026-08-27: 231개 중 8개 = 3.3G / 8.4G) 무엇이 잡아먹는지 묻는 이
    // 목록의 목적 자체가 안 서고, 굴릴 수도 없어 나머지를 볼 길이 없었다.
    //
    // 정렬은 **고른 탭의 잣대로만** 한다. 예전엔 메모리 순 하나로 고정이라, CPU
    // 를 통째로 태우는 프로세스가 목록 한복판에 파묻혔다.
    let mut list: Vec<_> = sb.usage_top.clone();
    if cpu_tab {
        list.sort_by(|a, b| b.1.total_cmp(&a.1));
    } else {
        list.sort_by(|a, b| b.2.cmp(&a.2));
    }
    // 목록 밖에 남은 것들 — 합계는 트리 전체 합이라, 이 줄이 없으면 「다 더해도
    // 합계가 안 나온다」가 된다(2026-08-16 「3.1G가 다 더하면 아니지않나」).
    let rest_n = sb.usage_rows.saturating_sub(list.len());
    let rest = (rest_n > 0)
        .then(|| {
            let (tc, tr) = sb.res?;
            let lc: f32 = list.iter().map(|(_, c, _, _)| *c).sum();
            let lr: u64 = list.iter().map(|(_, _, r, _)| *r * 1024).sum();
            Some((rest_n, (tc - lc).max(0.0), tr.saturating_sub(lr)))
        })
        .flatten();
    // 바깥 앱 — **무엇을 닫아야 하는지**. 경고 구간에서만 편다. 평소엔 이 앱이
    // 낳은 것이 이 팝오버의 주인공이고, 남의 앱 목록은 물었을 때만 답하면 된다.
    // 재시작 구간에서도 적는다 — wired 가 임계를 넘었어도 무거운 앱은 무겁고,
    // 재부팅 전에 당장 숨통을 틔우는 손이 여기 있다.
    // 계속 코어를 태우는 앱이 있으면 메모리가 정상이어도 편다. 그게 없으면
    // 「지금 왜 시끄럽냐」에 이 팝오버가 답을 못 한다(2026-08-27 실측: 팬이
    // 도는데 wired 는 17% 로 멀쩡했고 범인은 CPU 쪽이었다).
    let hog = sb.usage_outside.iter().any(|a| a.is_hog());
    let warm = sb.mem.is_some_and(|m| m.advice() != crate::sysmem::Advice::Ok) || hog;
    let outside: Vec<crate::input::AppUsage> = if warm {
        let mut v = sb.usage_outside.clone();
        if cpu_tab {
            v.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        } else {
            v.sort_by(|a, b| b.rss.cmp(&a.rss));
        }
        v.truncate(3);
        v
    } else {
        Vec::new()
    };
    UsageModel { list, rest, outside, cpu_tab }
}

/// 머리의 두 합계(메모리·CPU) — 고르지 않은 쪽도 늘 적는다.
pub(super) fn usage_totals(sb: &state::StatusbarState) -> Option<(String, String)> {
    let (cpu, rss) = sb.res?;
    let gb = rss as f32 / (1024.0 * 1024.0 * 1024.0);
    let mem = if gb >= 1.0 { format!("{gb:.1}G") } else { format!("{:.0}M", gb * 1024.0) };
    Some((mem, format!("{cpu:.0}%")))
}

/// 목록 한 줄의 값 — 고른 잣대의 숫자만.
pub(super) fn usage_value(cpu_tab: bool, cpu: f32, rss_kb: u64) -> String {
    if cpu_tab {
        format!("{cpu:.1}%")
    } else {
        match rss_kb {
            0..=1023 => format!("{rss_kb} KB"),
            1024..=1_048_575 => format!("{} MB", rss_kb / 1024),
            _ => format!("{:.1} GB", rss_kb as f32 / (1024.0 * 1024.0)),
        }
    }
}

/// 「그 외 N개」 줄의 값.
pub(super) fn usage_rest_value(cpu_tab: bool, cpu: f32, rss: u64) -> String {
    let gb = rss as f32 / (1024.0 * 1024.0 * 1024.0);
    if cpu_tab {
        format!("{cpu:.1}%")
    } else if gb >= 1.0 {
        format!("{gb:.1} GB")
    } else {
        format!("{:.0} MB", gb * 1024.0)
    }
}

/// pid 로 pane 목록을 되짚어 **누구 것인지**를 붙인다. `ps` 의 comm 은 죄다
/// `node`·`python3` 라 그것만으로는 여덟 줄이 서로 구별되지 않는다. 이 앱 자신은
/// 이름을 밝혀 준다 — 목록 맨 위에 `kasaterm` 이 떠 있는데 그게 나인 줄 모르면
/// "이게 뭐지" 로 남는다.
pub(super) fn usage_owner(view: &crate::info::InfoSnap, pid: u32, comm: &str) -> (String, String) {
    let found = view.panes.iter().find_map(|gp| {
        gp.rows.iter().find(|r| r.pid == pid).map(|r| (r.name.as_str(), gp.label.as_str()))
    });
    match found {
        Some((n, o)) if !n.is_empty() => (n.to_string(), o.to_string()),
        Some((_, o)) => (comm.to_string(), o.to_string()),
        None if pid == std::process::id() => (comm.to_string(), "이 앱".to_string()),
        None => (comm.to_string(), String::new()),
    }
}

/// 바깥 앱 묶음의 머리 — 아래 목록과 **다른 것을 잰다**(저긴 이 앱이 낳은 것, 여긴 남의 앱).
pub(super) fn usage_outside_head(cpu_tab: bool, outside: &[crate::input::AppUsage]) -> &'static str {
    if cpu_tab && outside.iter().any(|a| a.is_hog()) {
        // 빨간 숫자가 무슨 뜻인지는 여기서만 말할 수 있다. 줄에는 `98%` 만
        // 남는데, 그것만 보고 잠깐 바쁜 것인지 계속 태우는 것인지 못 가린다.
        "이 앱 밖 — 빨간 쪽이 코어를 계속 태운다"
    } else {
        "이 앱 밖에서 쥔 것"
    }
}

pub(super) fn usage_outside_value(cpu_tab: bool, a: &crate::input::AppUsage) -> String {
    if cpu_tab { format!("{:.0}%", a.cpu) } else { format!("{:.0}M", a.rss as f64 / 1048576.0) }
}

/// 자원 팝오버 — 무엇이 잡아먹는지(2026-08-15 지시 「사용량도 펼쳐져서 보이게 뭐가
/// 잡아먹는지」). 합계만으로는 "많이 쓴다" 까지만 알고 손 쓸 데를 모른다.
///
/// 목록과 제목의 합계는 **같은 표본**이다(`sample_process_tree_usage` 가 둘 다
/// 낸다). 두 소스를 쓰면 합계 74% 옆에 12% 짜리 목록이 서서 둘 다 못 믿게 된다.
fn paint_usage_popover(
    g: &mut gpu::GpuRenderer,
    sb: &mut state::StatusbarState,
    view: &crate::info::InfoSnap,
    cursor: (f32, f32),
    anchor: (f32, f32, f32, f32),
    win_w: f32,
    win_h: f32,
) {
    const UROW: f32 = 30.0;
    let UsageModel { list, rest, outside, cpu_tab } = usage_model(sb);
    let tab = sb.usage_tab;
    let w = 420.0_f32.min((win_w - 16.0).max(1.0));
    let rows = list.len().max(1);
    let body = PAD + rows as f32 * UROW;
    // 화면 절반을 넘기지 않는다(포트 팝오버와 같은 규칙) — 팝오버가 창을 덮으면
    // 뒤의 pane 을 못 보면서 판단하게 된다.
    let inner = body.min((win_h * 0.5).max(200.0));
    // 기계 전체의 물리 메모리. 아래 목록·합계와 **다른 것을 잰다** — 그쪽은
    // 우리 트리가 쓰는 양이라 앱을 닫으면 돌아오고, 이쪽엔 재부팅 말고는
    // 회수 경로가 없는 몫(wired)이 들어 있다. 상태줄의 「재시작 권장」이 어디서
    // 나온 말인지 여기서만 확인할 수 있으니 임계 아래에서도 늘 적는다.
    //
    // 메모리 탭에서만 편다 — CPU 를 보러 온 사람에게 wired 비율은 답이 아니고,
    // 팝오버 높이만 한 줄 더 먹는다.
    let mem = sb.mem.filter(|_| !cpu_tab);
    let mem_h = if mem.is_some() { UROW + PAD } else { 0.0 };
    // 「그 외 N개」는 **굴리지 않아도 보여야 한다**. 목록 끝에 두면 스크롤 맨
    // 아래라 굴리기 전에는 안 보이는데, 거기 접힌 몫이 40% 나 된다(실측
    // 2026-08-27: 트리 233개 중 목록 밖 203개 = 5.4G / 13.6G). 그러면 합계
    // 13.6G 옆에 8.2G 짜리 목록이 서서 「13기간데 안에는 그정도는없던데」가
    // 된다 — 상위 몇 개를 늘려도 꼬리가 길면 같은 일이 되풀이되므로, 접힌
    // 몫을 늘 보이는 자리에 못박는 쪽이 답이다.
    let rest_h = if rest.is_some() { UROW + PAD } else { 0.0 };
    let hog = sb.usage_outside.iter().any(|a| a.is_hog());
    const OUT_HEAD: f32 = 15.0;
    let out_h =
        if outside.is_empty() { 0.0 } else { PAD + OUT_HEAD + outside.len() as f32 * UROW };
    let fixed = HEAD_H + mem_h + out_h + rest_h + PAD;
    let inner = inner.min((crate::layer::room_above(anchor.1) - fixed).max(UROW));
    let h = fixed + inner;
    let x = (anchor.0 + anchor.2 - w).clamp(8.0, (win_w - w - 8.0).max(8.0));
    let y = crate::layer::top_above(anchor.1, h);
    sb.popover_rect = Some((x, y, w, h));
    panel_rect_outlined(g, x, y, w, h, theme::radius_md(), theme::bg());
    g.draw_text(
        x + 12.0,
        y + 8.0,
        "사용량",
        gpu::DrawOpts { font_size: 12.0, color: theme::text(), bold: true, italic: false },
    );
    // 합계 두 숫자가 곧 탭이다. 따로 탭 줄을 두면 같은 값을 두 번 적게 되고
    // 머리가 한 줄 더 두꺼워진다 — 이미 「이 잣대로 지금 얼마」를 말하고 있는
    // 자리라, 그걸 누르게 하는 편이 짧다.
    //
    // 고르지 않은 쪽도 늘 적는다. 그래야 지금 보고 있지 않은 잣대에 문제가
    // 생겼을 때(빨갛게 서면) 넘어가 볼 생각이 든다 — 탭을 나눈 대가로 반대편이
    // 안 보이게 되면 나눈 만큼 잃는다.
    if let Some((mem_s, cpu_s)) = usage_totals(sb) {
        // 우리 자신이 코어를 계속 태우는 중이면 이 숫자가 그 근거다. 아래 바깥
        // 앱 목록에는 우리가 안 들어가므로, 빨갛게 하지 않으면 하단바의 「카사텀
        // 130%」가 어디서 나온 말인지 확인할 자리가 없다.
        let cpu_hot = crate::input::is_hot(sb.usage_self.1) || hog;
        let adv = sb.mem.map_or(crate::sysmem::Advice::Ok, |m| m.advice());
        let mem_col = if adv.is_danger() {
            Some(theme::danger())
        } else if adv == crate::sysmem::Advice::Watch {
            Some(theme::syn_number())
        } else {
            None
        };
        let pills = [
            (state::UsageTab::Mem, mem_s, mem_col),
            (state::UsageTab::Cpu, cpu_s, cpu_hot.then(theme::danger)),
        ];
        let mut px = x + w - 8.0;
        for (t, label, warn) in pills {
            let on = t == tab;
            let lw = g.measure_chrome_text(&label, 11.0, on);
            px -= lw + 12.0;
            let r = (px, y + 5.0, lw + 12.0, 22.0);
            let fill = if on { theme::surface_active() }
                else if hit(cursor, &r) { theme::surface_hover() }
                else { theme::bg() };
            if fill != theme::bg() {
                round_rect(g, r.0, r.1, r.2, r.3, theme::radius_sm(), fill);
            }
            g.draw_text(
                px + 6.0,
                y + 9.0,
                &label,
                gpu::DrawOpts {
                    font_size: 11.0,
                    // 안 고른 쪽은 흐리게 — 다만 경고가 걸린 잣대는 고르지
                    // 않았어도 제 색을 유지한다. 그게 넘어가 보라는 신호다.
                    color: theme::enforce_contrast_at(warn.unwrap_or(if on { theme::text() } else { theme::text_mute() }), fill, 4.5),
                    bold: on || warn.is_some(),
                    italic: false,
                },
            );
            sb.popover_hits.push((state::StatusbarHit::UsageTab(t), r));
        }
    }
    let mut top = y + HEAD_H;
    g.rect(x + 1.0, top, w - 2.0, 1.0, theme::with_alpha(theme::border(), 0x88));
    if let Some(m) = mem {
        let gb = |b: u64| b as f32 / (1024.0 * 1024.0 * 1024.0);
        let adv = m.advice();
        let col = if adv.is_danger() {
            theme::danger()
        } else if adv == crate::sysmem::Advice::Watch {
            theme::syn_number()
        } else {
            theme::text()
        };
        let col = theme::enforce_contrast_at(col, theme::bg(), 4.5);
        let my = top + PAD;
        // 제목은 **판정만** 말한다. 이유를 뒤에 이어 붙였더니 300px 안에서
        // `맥북 재시작 권장 · 메모리 압박 경…` 으로 잘렸다(실측 2026-08-27) —
        // 이유는 아랫줄로 내린다.
        let head = adv.headline();
        let pct = format!("{} {:.0}%", crate::sysmem::WIRED_LABEL, m.wired_pct());
        let size = format!("{:.1}G / {:.0}G", gb(m.wired), gb(m.total));
        let pw = g.measure_chrome_text(&pct, 11.0, true);
        let sw = g.measure_chrome_text(&size, 10.0, false);
        let right = x + w - 12.0;
        g.draw_text(
            right - pw,
            my + 2.0,
            &pct,
            gpu::DrawOpts { font_size: 11.0, color: col, bold: true, italic: false },
        );
        g.draw_text(
            right - sw,
            my + 16.0,
            &size,
            gpu::DrawOpts { font_size: 10.0, color: theme::text_mute(), bold: false, italic: false },
        );
        let avail = (right - pw.max(sw) - 10.0 - (x + 12.0)).max(0.0);
        let h1 = crate::info::fit_text(g, head, avail, 11.0, false);
        g.draw_text(
            x + 12.0,
            my + 2.0,
            &h1,
            gpu::DrawOpts { font_size: 11.0, color: col, bold: false, italic: false },
        );
        // 아랫줄은 **왜 그렇게 판정했는지**가 먼저다 — 옆 칸의 wired 만 보고는
        // 커널 압박이나 스왑 때문이라는 걸 알 수가 없고, 그러면 재시작 말고
        // 다른 손을 쓸 수 있는지 판단할 근거가 없다. 원인이 wired 면 그 숫자가
        // 이미 옆에 있으므로, 그때만 압축·스왑을 대신 적는다(둘 다 0 이 아닌데
        // wired 만 낮으면 「왜 무겁지」의 답이 거기 있을 수 있다).
        let sub = m.extra_reason().unwrap_or_else(|| m.detail());
        let s2 = crate::info::fit_text(g, &sub, avail, 10.0, false);
        g.draw_text(
            x + 12.0,
            my + 17.0,
            &s2,
            gpu::DrawOpts { font_size: 10.0, color: theme::text_dim(), bold: false, italic: false },
        );
        top += mem_h;
        g.rect(x + 1.0, top, w - 2.0, 1.0, theme::with_alpha(theme::border(), 0x88));
    }
    if !outside.is_empty() {
        // 제목으로 두 목록의 경계를 못 박지 않으면 한 표본으로 읽혀, 합계가
        // 안 맞는다는 오해가 그대로 되풀이된다.
        let head = crate::info::fit_text(g, usage_outside_head(cpu_tab, &outside), w - 24.0, 9.5, false);
        g.draw_text(
            x + 12.0,
            top + 3.0,
            &head,
            gpu::DrawOpts { font_size: 9.5, color: theme::text_dim(), bold: false, italic: false },
        );
        let mut oy = top + OUT_HEAD;
        for a in &outside {
            let r = (x + 6.0, oy, w - 12.0, UROW);
            if hit(cursor, &r) { round_rect(g, r.0, r.1, r.2, r.3, theme::radius_sm(), theme::surface_hover()); }
            let val = usage_outside_value(cpu_tab, a);
            let vw = g.measure_chrome_text(&val, 12.0, true);
            let right = x + w - 34.0;
            g.draw_text(right - vw, oy + 8.0, &val, gpu::DrawOpts { font_size: 12.0, color: theme::text(), bold: true, italic: false });
            let label = crate::info::fit_text(g, &format!("{} · 실행 {}개", a.name, a.procs), (right - vw - x - 22.0).max(0.0), 11.0, false);
            g.draw_text(x + 12.0, oy + 9.0, &label, gpu::DrawOpts { font_size: 11.0, color: theme::text(), bold: false, italic: false });
            g.queue_icon("chevron-right", x + w - 24.0, oy + 9.0, 12.0, theme::text_dim());
            if let Some(process) = sb.usage_processes.iter().find(|row| row.id.pid == a.pid) {
                if let Some(rect) = g.clip_hit(r) { sb.popover_hits.push((state::StatusbarHit::InspectProcess(process.id.clone()), rect)); }
                g.hover_pointer |= hit(cursor, &r);
            }
            oy += UROW;
        }
        top += out_h;
        g.rect(x + 1.0, top, w - 2.0, 1.0, theme::with_alpha(theme::border(), 0x88));
    }
    if list.is_empty() {
        g.draw_text(
            x + 22.0,
            top + PAD + 8.0,
            "아직 재는 중…",
            gpu::DrawOpts { font_size: 11.0, color: theme::text_dim(), bold: false, italic: false },
        );
        return;
    }
    // 목록만 굴린다 — 머리(합계)와 맥북 메모리 줄은 굴려도 늘 보여야 하는 값이라
    // 잘라내는 창 밖에 둔다. 클릭 대상이 없는 팝오버라 시저가 픽셀만 자르고
    // 클릭은 못 자르는 함정(렌더 카탈로그)에는 걸리지 않는다.
    let list_bottom = top + inner;
    sb.popover_scroll = sb.popover_scroll.clamp(0.0, (body - inner).max(0.0));
    g.push_clip(x, top, w, inner.max(0.0));
    let mut ry = top + PAD - sb.popover_scroll;
    for (pid, cpu, rss_kb, comm) in &list {
        let (name, owner) = usage_owner(view, *pid, comm);
        let val = usage_value(cpu_tab, *cpu, *rss_kb);
        let vw = g.measure_chrome_text(&val, 12.0, true);
        let right = x + w - 12.0;
        g.draw_text(
            right - vw,
            ry + 8.0,
            &val,
            gpu::DrawOpts { font_size: 12.0, color: theme::text(), bold: true, italic: false },
        );
        let avail = (right - vw - 10.0 - (x + 12.0)).max(0.0);
        let n = crate::info::fit_text(g, &name, avail, 11.0, false);
        // 주인이 없으면 아랫줄도 없다 — 그때까지 이름을 윗줄에 붙여 두면 옆의
        // 값만 가운데 서서 두 글자가 어긋난 줄로 읽힌다.
        g.draw_text(
            x + 12.0,
            if owner.is_empty() { ry + 8.0 } else { ry + 2.0 },
            &n,
            gpu::DrawOpts { font_size: 11.0, color: theme::text(), bold: false, italic: false },
        );
        if !owner.is_empty() {
            let mut ox = x + 12.0;
            if crate::render::draw_student_face(g, &owner, ox, ry + 15.0, 12.0) {
                ox += 15.0;
            }
            let o = crate::info::fit_text(g, &owner, (avail - (ox - x - 12.0)).max(0.0), 10.0, false);
            g.draw_text(
                ox,
                ry + 17.0,
                &o,
                gpu::DrawOpts {
                    font_size: 10.0,
                    color: theme::text_dim(),
                    bold: false,
                    italic: false,
                },
            );
        }
        if let Some(process) = sb.usage_processes.iter().find(|row| row.id.pid == *pid) {
            if let Some(rect) = g.clip_hit((x + 6.0, ry, w - 12.0, UROW)) {
                g.hover_pointer |= hit(cursor, &rect);
                sb.popover_hits.push((state::StatusbarHit::InspectProcess(process.id.clone()), rect));
            }
        }
        ry += UROW;
    }
    g.pop_clip();
    if let Some((n, c, r)) = rest {
        // 목록과 가르는 선 — 없으면 굴러 올라온 마지막 행과 맞닿아, 목록의 한
        // 줄인지 나머지 합계인지 구별되지 않는다.
        g.rect(x + 1.0, list_bottom, w - 2.0, 1.0, theme::with_alpha(theme::border(), 0x88));
        let ry = list_bottom + PAD;
        let val = usage_rest_value(cpu_tab, c, r);
        let vw = g.measure_chrome_text(&val, 12.0, true);
        let right = x + w - 12.0;
        g.draw_text(
            right - vw,
            ry + 8.0,
            &val,
            gpu::DrawOpts { font_size: 12.0, color: theme::text_mute(), bold: true, italic: false },
        );
        g.draw_text(
            x + 12.0,
            ry + 8.0,
            &format!("그 외 {n}개"),
            gpu::DrawOpts { font_size: 11.0, color: theme::text_dim(), bold: false, italic: false },
        );
    }
}

/// 터널 주소 한 벌. 표시·열기·복사가 각자 문자열을 조립하면 한 곳만 고쳤을 때
/// 「복사한 것과 열리는 것이 다른」 상태가 된다 — 실제로 `/term` → `/term/grid` 로
/// 옮길 때 세 자리를 따로 고쳐야 했다(2026-08-25).
///
/// 주소는 **주인의 유저 주소**(`https://<host>/u/<slug>/…`)다 — 주소 자체가 자격이라
/// `?t=` 토큰이 필요 없고, 슬랙 링크·홈화면 앱에서 열어도 그대로 붙는다(2026-09-02,
/// `kasa_device::mobile` 머리말). 주인 주소를 못 만드는 경우(홈 폴더 없음)에만 옛 꼴.
pub(crate) fn tunnel_url(host: &str, path: &str) -> String {
    kasa_device::mobile::owner_address(host, path).unwrap_or_else(|| match kasa_device::remote_token() {
        Some(t) => format!("https://{host}{path}?t={t}"),
        None => format!("https://{host}{path}"),
    })
}

/// 팝오버에 **보일** 짧은 주소. 스킴과 토큰을 떼고, 넘치면 호스트를 줄인다.
///
/// 기본 우측 잘림에 맡기면 안 된다 — 두 줄을 가르는 것은 경로(`/term/grid` ·
/// `/workspace-ui/`)뿐인데 그게 맨 뒤라, 288px 안에서 두 줄이 `https://kasaterm-…`
/// 으로 글자 하나까지 똑같아진다(실측). 호스트는 두 줄이 어차피 같으니 그쪽을 깎는다.
///
/// 여는 것·복사하는 것은 위 `tunnel_url` 의 완성 주소 그대로다. 표시만 짧다.
fn fit_addr(g: &mut gpu::GpuRenderer, host: &str, path: &str, avail: f32) -> String {
    const SIZE: f32 = 11.0;
    let full = format!("{host}{path}");
    if g.measure_chrome_text(&full, SIZE, false) <= avail {
        return full;
    }
    let path_w = g.measure_chrome_text(path, SIZE, false);
    let head = crate::info::fit_text(g, host, (avail - path_w).max(0.0), SIZE, false);
    format!("{head}{path}")
}

/// 모바일 팝오버 — 여닫는 스위치 · QR · 주소 · 복사 · 크롬 다리.
///
/// 예전엔 칩을 누르는 즉시 토글이었다. 되돌릴 수 있는 조작이긴 해도 **밖으로 문을
/// 여는 일**이라 손이 스치면 열려 버렸고, 정작 열고 나면 어디로 접속하는지가 토스트
/// 한 번 뜨고 사라져 다시 확인할 길이 없었다(2026-08-15 지시 「누르면 좌측 사용량처럼
/// 펼쳐져서 거기서 조작하게 하자」). 조작과 주소를 같은 자리에 둔다.
///
/// QR 은 하나다 — 폰 카메라가 열 수 있는 주소가 하나뿐이라, `/app` 안내 페이지로 가서
/// 앱으로 열기·앱 설치·웹에서 보기를 거기서 고른다(2026-09-08 지시 「QR 코드로 앱 설치
/// 가능하고 웹에서 보기 가능하게」). 하단바의 「원격」과 「카사크롬 다리」도 이 칩 하나로
/// 합쳤다 — 둘 다 「이 맥 밖의 기기와 어떻게 이어져 있나」라서, 다리 상태는 여기 한 줄.
/// 기기 연결 — 명부의 기기마다 한 줄: 이름 · 직통/중계 · 왕복. 중계로 붙어 있으면 왜
/// 느린지 여기서 바로 보인다(2026-09-17 지시 「직통인지 중계인지도 보이게, 속도도」).
fn paint_tunnel_popover(
    g: &mut gpu::GpuRenderer,
    sb: &mut state::StatusbarState,
    cursor: (f32, f32),
    anchor: (f32, f32, f32, f32),
    win_w: f32,
) {
    // 머리(제목·켜기 스위치)는 늘 보이고, 창이 낮아 높이를 접으면 그 아래 본문만 굴린다.
    const HEAD: f32 = 56.0;
    let TunnelState { on, host, ready, status } = tunnel_state(sb);
    let w = 344.0_f32.min((win_w - 16.0).max(200.0));
    let full = if host.is_some() {
        if sb.chrome_reach.is_some() { 404.0 } else { 378.0 }
    } else { 148.0 };
    let x = (anchor.0 + anchor.2 - w).clamp(8.0, (win_w - w - 8.0).max(8.0));
    let (y, h) = crate::layer::fit_above(anchor.1, full);
    sb.popover_rect = Some((x, y, w, h));
    panel_rect_outlined(g, x, y, w, h, theme::radius_md(), theme::bg());
    g.queue_icon("smartphone", x + 16.0, y + 15.0, 18.0, theme::accent());
    let text = |g: &mut gpu::GpuRenderer, xx, yy, value: &str, size, color, bold| {
        g.draw_text(xx, yy, value, gpu::DrawOpts { font_size: size, color, bold, italic: false });
    };
    text(g, x + 42.0, y + 15.0, "모바일에서 이어보기", 13.0, theme::text(), true);
    let status_color = if ready { theme::success() } else { theme::text_mute() };
    round_rect(g, x + 43.0, y + 38.0, 5.0, 5.0, 2.5, status_color);
    text(g, x + 54.0, y + 35.0, status, 10.0, theme::enforce_contrast_at(status_color, theme::bg(), 4.5), false);
    let sw = (x + w - 52.0, y + 15.0, 36.0, 20.0);
    crate::settings::toggle(g, sw, on, cursor);
    sb.popover_hits.push((state::StatusbarHit::ToggleTunnel, sw));

    let inner = (h - HEAD).max(0.0);
    let body = full - HEAD;
    sb.popover_scroll = sb.popover_scroll.clamp(0.0, (body - inner).max(0.0));
    let first_body_hit = sb.popover_hits.len();
    g.push_clip(x + 1.0, y + HEAD, (w - 2.0).max(0.0), inner);
    paint_tunnel_body(g, sb, cursor, (x, y - sb.popover_scroll, w), on, host.as_deref());
    // 시저는 픽셀만 자른다 — 굴려서 가려진 단추가 눌리지 않게 보이는 몫만 남긴다.
    let mut body_hits = sb.popover_hits.split_off(first_body_hit);
    body_hits.retain_mut(|(_, r)| g.clip_hit(*r).map(|visible| *r = visible).is_some());
    sb.popover_hits.extend(body_hits);
    g.pop_clip();
    if body > inner && inner > 0.0 {
        let thumb = (inner * inner / body).max(16.0).min(inner);
        let top = y + HEAD + (inner - thumb) * sb.popover_scroll / (body - inner);
        round_rect(g, x + w - 5.0, top, 3.0, thumb, 1.5, theme::text_mute());
    }
}

pub(super) struct TunnelState {
    pub on: bool,
    pub host: Option<String>,
    pub ready: bool,
    pub status: &'static str,
}

pub(super) fn tunnel_state(sb: &state::StatusbarState) -> TunnelState {
    let on = sb.tunnel_on == Some(true);
    let host = on.then(|| sb.tunnel_host.clone()).flatten();
    let uplink = kasa_device::uplink::status();
    let ready = on && host.is_some() && (uplink.gateway.is_none() || uplink.connected);
    let status = if ready { "연결 준비됨" } else if on { "연결 준비 중…" } else { "연결 꺼짐" };
    TunnelState { on, host, ready, status }
}

pub(super) fn tunnel_waiting(on: bool) -> &'static str {
    if on { "접속 주소를 준비하고 있어." } else { "연결을 켜면 QR과 접속 주소가 보여." }
}

/// 주소 두 줄 — 이름 · 보일 경로 · 여는 것 · 복사하는 것.
pub(super) const TUNNEL_ROWS: [(&str, &str, state::StatusbarHit, state::StatusbarHit); 2] = [
    ("웹 터미널", "/u/…/", state::StatusbarHit::OpenTunnelUrl, state::StatusbarHit::CopyTunnelHost),
    ("대화 보기", "/u/…/workspace-ui/", state::StatusbarHit::OpenWorkspaceUrl, state::StatusbarHit::CopyWorkspaceUrl),
];

/// 터널 판 맨 아래 브라우저 다리 한 줄과 닿는지.
pub(super) fn tunnel_browser(sb: &state::StatusbarState) -> Option<(String, bool)> {
    let reachable = sb.chrome_reach?;
    let named = crate::render::pane_identity::device_name(&sb.chrome_machine);
    let device = if sb.chrome_phone { "폰" } else if sb.chrome_machine.is_empty() { "이 기기" } else { &named };
    let label = if reachable || sb.chrome_phone { format!("브라우저 · {device}") } else { format!("브라우저 · {device} 연결 확인 필요") };
    Some((label, reachable))
}

/// 터널 팝오버의 머리 아래 — `y` 는 굴린 만큼 올라간 팝오버 위 끝이다.
fn paint_tunnel_body(
    g: &mut gpu::GpuRenderer,
    sb: &mut state::StatusbarState,
    cursor: (f32, f32),
    (x, y, w): (f32, f32, f32),
    on: bool,
    host: Option<&str>,
) {
    let narrow = w < 320.0;
    let qr_box = 152.0;
    let text = |g: &mut gpu::GpuRenderer, xx, yy, value: &str, size, color, bold| {
        g.draw_text(xx, yy, value, gpu::DrawOpts { font_size: size, color, bold, italic: false });
    };
    let over = |g: &mut gpu::GpuRenderer, r: &(f32, f32, f32, f32)| g.clip_hit(*r).is_some_and(|r| hit(cursor, &r));
    round_rect(g, x + 12.0, y + 60.0, w - 24.0, 38.0, theme::radius_sm(), theme::surface());
    g.queue_icon("monitor-smartphone", x + 23.0, y + 71.0, 16.0, theme::text_dim());
    text(g, x + 48.0, y + 66.0, "현재 기기", 9.0, theme::text_mute(), false);
    let device = crate::render::pane_identity::local_device_name().unwrap_or_else(|| "이 기기".to_string());
    let device = crate::info::fit_text(g, &device, w - 72.0, 11.0, true);
    text(g, x + 48.0, y + 79.0, &device, 11.0, theme::text(), true);

    let Some(host) = host else {
        let message = crate::info::fit_text(g, tunnel_waiting(on), w - 32.0, 11.0, false);
        text(g, x + 16.0, y + 119.0, &message, 11.0, theme::text_dim(), false);
        return;
    };
    let qx = if narrow { x + (w - qr_box) / 2.0 } else { x + 16.0 };
    let qy = y + 112.0;
    let qr_rect = (qx, qy, qr_box, qr_box);
    paint_mobile_qr(g, &tunnel_url(host, "/app"), qr_rect);
    g.hover_pointer |= over(g, &qr_rect);
    sb.popover_hits.push((state::StatusbarHit::OpenAppUrl, qr_rect));
    if !narrow {
        let tx = qx + qr_box + 16.0;
        text(g, tx, qy + 12.0, "카메라로 스캔", 12.0, theme::text(), true);
        text(g, tx, qy + 35.0, "앱으로 열거나", 11.0, theme::text_dim(), false);
        text(g, tx, qy + 52.0, "웹에서 이어보기", 11.0, theme::text_dim(), false);
        text(g, tx, qy + 78.0, "처음이면 앱 설치도", 10.0, theme::text_mute(), false);
        text(g, tx, qy + 93.0, "여기서 할 수 있어.", 10.0, theme::text_mute(), false);
        let button = (tx - 4.0, qy + 118.0, w - (tx - x) - 12.0, 27.0);
        let hovered = over(g, &button);
        round_rect(g, button.0, button.1, button.2, button.3, theme::radius_sm(),
            if hovered { theme::surface_hover() } else { theme::surface() });
        g.queue_icon("copy", tx + 4.0, button.1 + 7.0, 12.0, theme::text_dim());
        text(g, tx + 23.0, button.1 + 7.0, "링크 복사", 10.0, theme::text(), false);
        g.hover_pointer |= hovered;
        sb.popover_hits.push((state::StatusbarHit::CopyAppUrl, button));
    } else {
        text(g, x + 16.0, y + 269.0, "카메라로 스캔해 앱 또는 웹으로 연결", 10.0, theme::text_dim(), false);
    }

    let below = y + 286.0;
    for (index, (label, path, open_hit, copy_hit)) in TUNNEL_ROWS.into_iter().enumerate() {
        let top = below + index as f32 * 42.0;
        text(g, x + 16.0, top, label, 10.0, theme::text_mute(), false);
        let copy = (x + w - 40.0, top + 13.0, 26.0, 25.0);
        let hovered = over(g, &copy);
        if hovered { hover_rect(g, copy.0, copy.1, copy.2, copy.3, theme::radius_sm()); }
        g.queue_icon("copy", copy.0 + 7.0, copy.1 + 6.0, 12.0, theme::text_dim());
        g.icon_tip(copy, crate::icon_tooltip::Tip::name(if index == 0 { "웹 터미널 주소 복사" } else { "대화 보기 주소 복사" }));
        sb.popover_hits.push((copy_hit, copy));
        let address_rect = (x + 12.0, top + 13.0, w - 60.0, 25.0);
        let address_hovered = over(g, &address_rect);
        if address_hovered { hover_rect(g, address_rect.0, address_rect.1, address_rect.2, address_rect.3, theme::radius_sm()); }
        let address = fit_addr(g, host, path, w - 68.0);
        text(g, x + 16.0, top + 20.0, &address, 11.0, theme::text(), false);
        g.hover_pointer |= hovered || address_hovered;
        sb.popover_hits.push((open_hit, address_rect));
    }
    if let Some((label, reachable)) = tunnel_browser(sb) {
        let fy = y + 376.0;
        g.rect(x + 16.0, fy - 4.0, w - 32.0, 1.0, theme::border());
        g.queue_icon("globe", x + 16.0, fy + 6.0, 12.0, theme::text_mute());
        let label = crate::info::fit_text(g, &label, w - 64.0, 10.0, false);
        text(g, x + 35.0, fy + 6.0, &label, 10.0,
            if reachable { theme::text_mute() } else { theme::attention() }, false);
    }
}

/// 팝오버의 「폰」 줄 — 명부 라벨과 안 겹치는 표식. 기계가 아니라 `open` 의 도착지다.
const PHONE_ROW: &str = "\u{1}phone";

/// 「이 기기」 · 명부 기계들 · 「폰」 — 폰은 크롬이 아니라 `open` 의 도착지다.
pub(super) fn chrome_rows(candidates: &[String]) -> impl Iterator<Item = &str> {
    std::iter::once("")
        .chain(candidates.iter().map(String::as_str))
        .chain(std::iter::once(PHONE_ROW))
}

pub(super) fn chrome_selected(sb: &state::StatusbarState, label: &str) -> bool {
    if label == PHONE_ROW { sb.chrome_phone } else { !sb.chrome_phone && sb.chrome_machine == label }
}

pub(super) fn chrome_display(label: &str) -> String {
    if label == PHONE_ROW {
        "폰 · 쪽지로 받기".to_string()
    } else if label.is_empty() {
        crate::render::pane_identity::local_device_name().map(|name| format!("{name} · 이 기기")).unwrap_or_else(|| "이 기기".into())
    } else {
        crate::render::pane_identity::device_name(label)
    }
}

pub(super) fn chrome_note(sb: &state::StatusbarState) -> &'static str {
    if sb.chrome_phone { "보여 줄 페이지는 폰 쪽지로 보내." }
    else if sb.chrome_reach == Some(false) { "선택한 기기의 브라우저 연결을 확인해줘." }
    else { "선택한 기기의 브라우저로 열어." }
}

fn paint_chrome_popover(
    g: &mut gpu::GpuRenderer,
    sb: &mut state::StatusbarState,
    cursor: (f32, f32),
    anchor: (f32, f32, f32, f32),
    win_w: f32,
    win_h: f32,
) {
    const HEAD: f32 = 57.0;
    const ROW: f32 = 38.0;
    const FOOT: f32 = 36.0;
    let w = 292.0_f32.min((win_w - 16.0).max(180.0));
    // 「이 기기」 · 명부 기계들 · 「폰」 — 폰은 크롬이 아니라 `open` 의 도착지다.
    let total = (2 + sb.chrome_candidates.len()) as f32 * ROW;
    let h = (HEAD + total + FOOT).min(crate::layer::room_above(anchor.1).max(HEAD + ROW + FOOT));
    let x = (anchor.0 + anchor.2 - w).clamp(8.0, (win_w - w - 8.0).max(8.0));
    let y = crate::layer::top_above(anchor.1, h);
    let top = y + HEAD;
    let inner = h - HEAD - FOOT;
    sb.popover_rect = Some((x, y, w, h));
    sb.popover_scroll = sb.popover_scroll.clamp(0.0, (total - inner).max(0.0));
    panel_rect_outlined(g, x, y, w, h, theme::radius_md(), theme::bg());
    g.queue_icon("globe", x + 15.0, y + 14.0, 16.0, theme::accent());
    g.draw_text(x + 40.0, y + 14.0, "브라우저 기기", gpu::DrawOpts {
        font_size: 12.0, color: theme::text(), bold: true, italic: false,
    });
    g.draw_text(x + 15.0, y + 36.0, "캐릭터가 보여 줄 페이지를 열 기기를 골라줘.", gpu::DrawOpts {
        font_size: 10.0, color: theme::text_dim(), bold: false, italic: false,
    });
    g.push_clip(x, top, w, inner);
    for (index, label) in chrome_rows(&sb.chrome_candidates).enumerate() {
        let ry = top + index as f32 * ROW - sb.popover_scroll;
        if ry + ROW <= top || ry >= top + inner { continue; }
        let row = (x + 7.0, ry + 2.0, w - 14.0, ROW - 4.0);
        let phone = label == PHONE_ROW;
        let selected = chrome_selected(sb, label);
        let hovered = hit(cursor, &row) && cursor.1 >= top && cursor.1 < top + inner;
        if selected || hovered {
            round_rect(g, row.0, row.1, row.2, row.3, theme::radius_sm(),
                if hovered { theme::surface_hover() } else { theme::surface_active() });
        }
        g.queue_icon(if phone { "smartphone" } else { "monitor-smartphone" }, x + 16.0, ry + 11.0, 15.0,
            if selected { theme::accent() } else { theme::text_dim() });
        let display = crate::info::fit_text(g, &chrome_display(label), w - 87.0, 11.0, selected);
        g.draw_text(x + 41.0, ry + 12.0, &display, gpu::DrawOpts {
            font_size: 11.0, color: theme::text(), bold: selected, italic: false,
        });
        if selected { g.queue_icon("square-check", x + w - 30.0, ry + 12.0, 13.0, theme::accent()); }
        let hit_top = row.1.max(top);
        let hit_bottom = (row.1 + row.3).min(top + inner);
        if hit_bottom > hit_top {
            sb.popover_hits.push((state::StatusbarHit::ChooseChrome(label.to_string()),
                (row.0, hit_top, row.2, hit_bottom - hit_top)));
        }
        g.hover_pointer |= hovered;
    }
    g.pop_clip();
    let fy = y + h - FOOT;
    g.rect(x + 14.0, fy, w - 28.0, 1.0, theme::border());
    let note = crate::info::fit_text(g, chrome_note(sb), w - 28.0, 10.0, false);
    g.draw_text(x + 14.0, fy + 13.0, &note, gpu::DrawOpts {
        font_size: 10.0, color: theme::text_mute(), bold: false, italic: false,
    });
}

/// 웹 설치 페이지 QR(`kasa_device::web_look::qr_svg`)과 같은 모양 — 둥근 점 · 각진 남색 찾기 무늬 · 가운데
/// 강조색 판의 흰 우산. 찾기 무늬를 둥글리거나 강조색으로 칠하면 판독기가 못 찾는다(그 함수 주석).
/// 사방 4칸 여백은 흰 바탕이다 — 다크 테마에서도 카메라가 읽게.
pub(crate) fn paint_mobile_qr(g: &mut gpu::GpuRenderer, address: &str, rect: (f32, f32, f32, f32)) {
    const INK: [u8; 4] = [21, 41, 74, 255];
    let (x, y, side, _) = rect;
    g.round_rect_fill(x, y, side, side, 10.0, [255, 255, 255, 255]);
    let Some((n, modules)) = qr_modules(address) else { return };
    let cell = side / (n + 8) as f32;
    let quiet = 4.0 * cell;
    let cover = kasa_device::web_look::qr_cover(n);
    let lo = (n - cover) / 2;
    let in_cover = |c: usize, r: usize| (lo..lo + cover).contains(&c) && (lo..lo + cover).contains(&r);
    let finder = |c: usize, r: usize| (c < 7 && r < 7) || (c + 7 >= n && r < 7) || (c < 7 && r + 7 >= n);
    let inset = cell * 0.08;
    for row in 0..n {
        for col in 0..n {
            if modules[row * n + col] && !finder(col, row) && !in_cover(col, row) {
                g.round_rect_fill(x + quiet + col as f32 * cell + inset, y + quiet + row as f32 * cell + inset,
                    cell - inset * 2.0, cell - inset * 2.0, cell * 0.3, INK);
            }
        }
    }
    for (fc, fr) in [(0, 0), (n - 7, 0), (0, n - 7)] {
        let (fx, fy) = (x + quiet + fc as f32 * cell, y + quiet + fr as f32 * cell);
        g.rect(fx, fy, cell * 7.0, cell * 7.0, INK);
        g.rect(fx + cell, fy + cell, cell * 5.0, cell * 5.0, [255, 255, 255, 255]);
        g.rect(fx + cell * 2.0, fy + cell * 2.0, cell * 3.0, cell * 3.0, INK);
    }
    let k = cover as f32 * cell;
    let (tx, ty) = (x + quiet + lo as f32 * cell, y + quiet + lo as f32 * cell);
    g.round_rect_fill(tx, ty, k, k, k * 0.28, theme::accent());
    let logo = k * 0.72;
    g.queue_icon("umbrella", tx + (k - logo) * 0.5, ty + (k - logo) * 0.5, logo, [255, 255, 255, 255]);
}

/// `paint_mobile_qr` 과 같은 모양을 `px` 한 변의 RGBA 로 굽는다 — 맥 NSPopover 의 그림.
#[cfg(target_os = "macos")]
pub(super) fn mobile_qr_rgba(address: &str, px: u32) -> Option<Vec<u8>> {
    const INK: [u8; 4] = [21, 41, 74, 255];
    const WHITE: [u8; 4] = [255, 255, 255, 255];
    let (n, modules) = qr_modules(address)?;
    let side = px as f32;
    let mut canvas = QrCanvas { px, rgba: vec![0; (px * px * 4) as usize] };
    canvas.fill(0.0, 0.0, side, side, side * 10.0 / 152.0, WHITE);
    let cell = side / (n + 8) as f32;
    let quiet = 4.0 * cell;
    let cover = kasa_device::web_look::qr_cover(n);
    let lo = (n - cover) / 2;
    let in_cover = |c: usize, r: usize| (lo..lo + cover).contains(&c) && (lo..lo + cover).contains(&r);
    let finder = |c: usize, r: usize| (c < 7 && r < 7) || (c + 7 >= n && r < 7) || (c < 7 && r + 7 >= n);
    let inset = cell * 0.08;
    for row in 0..n {
        for col in 0..n {
            if modules[row * n + col] && !finder(col, row) && !in_cover(col, row) {
                canvas.fill(quiet + col as f32 * cell + inset, quiet + row as f32 * cell + inset,
                    cell - inset * 2.0, cell - inset * 2.0, cell * 0.3, INK);
            }
        }
    }
    for (fc, fr) in [(0, 0), (n - 7, 0), (0, n - 7)] {
        let (fx, fy) = (quiet + fc as f32 * cell, quiet + fr as f32 * cell);
        canvas.fill(fx, fy, cell * 7.0, cell * 7.0, 0.0, INK);
        canvas.fill(fx + cell, fy + cell, cell * 5.0, cell * 5.0, 0.0, WHITE);
        canvas.fill(fx + cell * 2.0, fy + cell * 2.0, cell * 3.0, cell * 3.0, 0.0, INK);
    }
    let k = cover as f32 * cell;
    let (tx, ty) = (quiet + lo as f32 * cell, quiet + lo as f32 * cell);
    canvas.fill(tx, ty, k, k, k * 0.28, theme::accent());
    let logo = (k * 0.72).round() as u32;
    if let Some(mask) = gpu::GpuRenderer::icon_svg("umbrella").and_then(|svg| gpu::GpuRenderer::rasterize_icon(svg, logo)) {
        let (ox, oy) = ((tx + (k - logo as f32) * 0.5).round() as u32, (ty + (k - logo as f32) * 0.5).round() as u32);
        for y in 0..logo {
            for x in 0..logo {
                let alpha = mask[((y * logo + x) * 4 + 3) as usize];
                canvas.blend(ox + x, oy + y, WHITE, f32::from(alpha) / 255.0);
            }
        }
    }
    Some(canvas.rgba)
}

#[cfg(target_os = "macos")]
struct QrCanvas {
    px: u32,
    rgba: Vec<u8>,
}

#[cfg(target_os = "macos")]
impl QrCanvas {
    /// 곧은 알파(PNG 와 같은 꼴)로 덮는다.
    fn blend(&mut self, x: u32, y: u32, color: [u8; 4], cover: f32) {
        if x >= self.px || y >= self.px || cover <= 0.0 {
            return;
        }
        let i = ((y * self.px + x) * 4) as usize;
        let src = f32::from(color[3]) / 255.0 * cover.min(1.0);
        let dst = f32::from(self.rgba[i + 3]) / 255.0;
        let out = src + dst * (1.0 - src);
        if out <= 0.0 {
            return;
        }
        for c in 0..3 {
            let mixed = (f32::from(color[c]) * src + f32::from(self.rgba[i + c]) * dst * (1.0 - src)) / out;
            self.rgba[i + c] = mixed.round() as u8;
        }
        self.rgba[i + 3] = (out * 255.0).round() as u8;
    }

    /// 둥근 사각형 — 가장자리 한 픽셀은 덮인 만큼만 칠한다.
    fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: [u8; 4]) {
        let r = radius.min(w * 0.5).min(h * 0.5);
        let (cx, cy, hw, hh) = (x + w * 0.5, y + h * 0.5, w * 0.5 - r, h * 0.5 - r);
        let top = y.floor().max(0.0) as u32;
        let left = x.floor().max(0.0) as u32;
        let bottom = ((y + h).ceil() as u32).min(self.px);
        let right = ((x + w).ceil() as u32).min(self.px);
        for py in top..bottom {
            for px in left..right {
                let qx = (px as f32 + 0.5 - cx).abs() - hw;
                let qy = (py as f32 + 0.5 - cy).abs() - hh;
                let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
                self.blend(px, py, color, (0.5 - d).clamp(0.0, 1.0));
            }
        }
    }
}

/// 새 버전 팝오버 — 굽기 · 다른 기계로 보내기 · 기계 설정. 버전 번호를 누르면 뜬다.
fn build_send_target(label: &str, entries: &[serde_json::Value]) -> Option<String> {
    let mut matching = entries.iter()
        .filter(|entry| entry.get("label").and_then(|v| v.as_str()) == Some(label));
    let entry = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    entry.get("ssh").or_else(|| entry.get("host"))
        .and_then(|value| value.as_str())
        .filter(|target| !target.trim().is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod popover_color_tests {
    use super::*;

    #[test]
    fn popover_uses_settings_card_and_restores_outer_colors() {
        let original = theme::bg();
        let body = theme::settings_card();
        {
            let _outer = theme::settings_layer([15, 25, 35, 255]);
            {
                let _popover = popover_layer();
                assert_eq!(theme::bg(), body);
                assert_ne!(theme::surface(), body);
                assert_ne!(theme::surface_hover(), body);
                assert_ne!(theme::surface_active(), body);
                let contrast = kasa_gridview::palette::contrast_of;
                let luminance = kasa_gridview::palette::luminance;
                for ink in [theme::text_dim(), theme::text_mute()] {
                    assert!(contrast(luminance(ink), luminance(body)) >= 4.49);
                }
            }
            assert_eq!(theme::bg(), [15, 25, 35, 255]);
        }
        assert_eq!(theme::bg(), original);
    }
}

#[cfg(test)]
mod build_send_tests {
    use super::build_send_target;
    use serde_json::json;

    #[test]
    fn clicked_machine_keeps_its_exact_target() {
        let entries = vec![
            json!({"label": "mini", "ssh": "nachoneko"}),
            json!({"label": "laptop", "ssh": "owner@laptop.example"}),
        ];
        assert_eq!(build_send_target("laptop", &entries).as_deref(), Some("owner@laptop.example"));
        assert!(build_send_target("unknown", &entries).is_none());
    }

    #[test]
    fn ambiguous_or_unconfigured_machine_has_no_install_target() {
        let entries = vec![
            json!({"label": "duplicate", "ssh": "one"}),
            json!({"label": "duplicate", "ssh": "two"}),
            json!({"label": "guest"}),
            json!({"label": "empty", "ssh": " "}),
        ];
        for label in ["duplicate", "guest", "empty"] {
            assert!(build_send_target(label, &entries).is_none());
        }
    }
}


fn qr_modules(text: &str) -> Option<(usize, Vec<bool>)> {
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<Option<(String, usize, Vec<bool>)>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(|| Mutex::new(None)).lock().ok()?;
    if let Some((k, n, m)) = cache.as_ref() {
        if k == text {
            return Some((*n, m.clone()));
        }
    }
    let qr = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::High).ok()?;
    let n = qr.size() as usize;
    let mut m = Vec::with_capacity(n * n);
    for r in 0..n {
        for c in 0..n {
            m.push(qr.get_module(c as i32, r as i32));
        }
    }
    *cache = Some((text.to_string(), n, m.clone()));
    Some((n, m))
}

/// 레포별 묶음 — 이름 있는 것 먼저, 레포 밖은 맨 아래 이름 없는 묶음.
pub(super) fn port_groups(view: &crate::info::InfoSnap) -> Vec<(String, Vec<&crate::info::PortRow>)> {
    let mut groups: Vec<(String, Vec<&crate::info::PortRow>)> = Vec::new();
    for p in &view.ports {
        match groups.iter_mut().find(|(k, _)| *k == p.repo) {
            Some((_, v)) => v.push(p),
            None => groups.push((p.repo.clone(), vec![p])),
        }
    }
    groups.sort_by_key(|(k, _)| (k.is_empty(), k.clone()));
    groups
}

pub(super) fn ports_summary(view: &crate::info::InfoSnap) -> String {
    format!("{} 워크스페이스 · {} 외부", view.ports.len(), view.outside)
}

pub(super) const PORTS_EMPTY: &str = "이 워크스페이스에서 listen 중인 포트 없음";

#[allow(clippy::too_many_arguments)]
fn paint_ports_popover(
    g: &mut gpu::GpuRenderer,
    sb: &mut state::StatusbarState,
    view: &crate::info::InfoSnap,
    cursor: (f32, f32),
    anchor: (f32, f32, f32, f32),
    win_w: f32,
    win_h: f32,
) {
    // 레포별로 묶는다. 목록이 열 몇 줄이 되면 포트 번호만으로는 어느 프로젝트
    // 것인지 못 가르는데, 그 판단이 곧 "꺼도 되나" 라서 묶음이 필요하다.
    // 레포를 모르는 것(pane 이 레포 밖)은 맨 아래 이름 없는 묶음으로 모인다.
    let groups = port_groups(view);

    // 웹터미널 행은 목록이 아니라 **이 앱 자신**이라 묶음 밖 맨 위에 둔다.
    // 예전 상태줄의 `:8765` 라벨이 하던 일을 이 행이 이어받는다 — 그게 사라지면
    // 폰에서 접속할 주소를 확인할 길이 없어진다.
    let web = sb.port.clone();
    let named = groups.iter().filter(|(k, _)| !k.is_empty()).count() as f32;
    // `+ 2.0` 은 첫 행 위 숨틈(아래 `ry` 의 시작 오프셋)이다. 이걸 빠뜨리면 그만큼
    // 마지막 행이 아래로 밀려 나가 두 줄 중 아랫줄이 잘린다.
    let body = 2.0
        + (view.ports.len() + usize::from(web.is_some())) as f32 * ROW_H
        + named * GROUP_H
        + if view.ports.is_empty() { ROW_H } else { 0.0 };
    // 화면 절반을 넘기지 않는다 — 넘치면 스크롤이 있고, 팝오버가 창을 덮으면
    // 뒤의 pane 을 못 보면서 판단하게 된다.
    let max_h = (win_h * 0.5).max(200.0).min((crate::layer::room_above(anchor.1) - HEAD_H - PAD).max(ROW_H));
    let inner = body.min(max_h);
    let h = HEAD_H + inner + PAD;
    let w = POP_W.min(win_w - 16.0);
    // 앵커(칩)의 오른쪽 끝에 맞춰 위로. 창 왼쪽으로 넘치면 밀어 넣는다.
    let x = (anchor.0 + anchor.2 - w).clamp(8.0, (win_w - w - 8.0).max(8.0));
    let y = crate::layer::top_above(anchor.1, h);
    sb.popover_rect = Some((x, y, w, h));
    panel_rect_outlined(g, x, y, w, h, theme::radius_md(), theme::bg());

    // ── 제목줄 ── 칩과 같은 그림(콘센트)을 이고 있어야 "방금 누른 그것" 으로 읽힌다.
    g.queue_icon("plug", x + PADX, y + (HEAD_H - 13.0) / 2.0, 13.0, theme::text());
    g.draw_text(
        x + PADX + 19.0,
        y + (HEAD_H - 13.0) / 2.0 - 1.0,
        "포트",
        gpu::DrawOpts { font_size: 13.0, color: theme::text(), bold: true, italic: false },
    );
    let sub = ports_summary(view);
    let sw = g.measure_chrome_text(&sub, 11.0, false);
    g.draw_text(
        x + w - PADX - sw,
        y + (HEAD_H - 11.0) / 2.0 - 1.0,
        &sub,
        gpu::DrawOpts { font_size: 11.0, color: theme::text_mute(), bold: false, italic: false },
    );
    let top = y + HEAD_H;
    g.rect(x + 1.0, top, w - 2.0, 1.0, theme::with_alpha(theme::border(), 0x88));

    let bottom = y + h - PAD;
    sb.popover_scroll = sb.popover_scroll.clamp(0.0, (body - inner).max(0.0));
    g.push_clip(x, top, w, (bottom - top).max(0.0));
    let mut ry = top + 2.0 - sb.popover_scroll;

    if let Some(port) = web {
        let r = (x, ry, w, ROW_H);
        if hit(cursor, &r) {
            hover_rect(g, r.0, r.1, r.2, r.3, 0.0);
            g.hover_pointer = true;
        }
        port_row(g, x, w, ry, theme::accent(), "globe", &port, "웹터미널", "이 kasaterm", "", 0.0);
        sb.popover_hits.push((state::StatusbarHit::OpenWebTerm, r));
        ry += ROW_H;
    }

    if view.ports.is_empty() {
        g.draw_text(
            x + PADX,
            ry + 10.0,
            PORTS_EMPTY,
            gpu::DrawOpts { font_size: 11.0, color: theme::text_dim(), bold: false, italic: false },
        );
    }
    for (repo, list) in &groups {
        if !repo.is_empty() {
            // 머리를 **띠 배경**으로 깐다. 글자만 키우면 목록이 길어질수록 어디서
            // 프로젝트가 갈리는지 눈이 매번 다시 찾는다 — 배경 한 단이 그 일을
            // 대신한다(2026-08-15 지시 「이렇게 깔끔하게 뭐가 뭔지 알 수 있으면」).
            g.rect(x + 1.0, ry, w - 2.0, GROUP_H, theme::surface_active());
            g.draw_text(
                x + PADX,
                ry + (GROUP_H - 13.0) / 2.0 - 1.0,
                repo,
                gpu::DrawOpts { font_size: 13.0, color: theme::text(), bold: true, italic: false },
            );
            let n = list.len().to_string();
            let nw = g.measure_chrome_text(&n, 11.0, false);
            g.draw_text(
                x + w - PADX - nw,
                ry + (GROUP_H - 11.0) / 2.0 - 1.0,
                &n,
                gpu::DrawOpts {
                    font_size: 11.0,
                    color: theme::text_mute(),
                    bold: false,
                    italic: false,
                },
            );
            g.queue_icon(
                "folder",
                x + w - PADX - nw - 18.0,
                ry + (GROUP_H - 12.0) / 2.0,
                12.0,
                theme::text_mute(),
            );
            ry += GROUP_H;
        }
        for (i, p) in list.iter().enumerate() {
            let r = (x, ry, w, ROW_H);
            let hov = hit(cursor, &r);
            if ry + ROW_H > top && ry < bottom {
                // 같은 묶음 안 행끼리는 아주 옅게만 가른다 — 묶음을 가르는 일은
                // 위의 띠가 이미 하므로, 여기서 진하게 그으면 선이 둘이 된다.
                if i > 0 {
                    g.rect(
                        x + PADX,
                        ry,
                        w - PADX * 2.0,
                        1.0,
                        theme::with_alpha(theme::border(), 0x40),
                    );
                }
                if hov {
                    hover_rect(g, r.0, r.1, r.2, r.3, 0.0);
                    g.hover_pointer = true;
                }
                // 점 색이 곧 "이걸 꺼도 되나" 에 대한 답이다. 세 갈래인 것이 요점 —
                //   파랑  = 지금 이 pane 이 돌리고 있다(셸 자손). 끄려면 그 pane 을 보라.
                //   흐림  = 띄운 셸이 죽어 launchd 로 넘어갔지만 **주인 pane 은 살아 있다**.
                //           pane 을 닫아도 안 죽으니 여기서 꺼야 한다.
                //   빨강  = 띄운 pane 자체가 없다. 아무도 안 쓰는 것이므로 꺼도 된다.
                // 예전엔 뒤의 둘이 같은 흐림이라, 주인이 사라진 서버와 학생이 방금 띄운
                // 서버가 구별되지 않았다(사용자: "죽은 학생이 생성해서 꺼도 되는지 모르겠다").
                let dot = if p.owner_dead {
                    theme::danger()
                } else if p.orphan {
                    theme::text_dim()
                } else {
                    theme::accent()
                };
                let site = if p.site.is_empty() { p.name.as_str() } else { p.site.as_str() };
                let owner = if p.label.is_empty() {
                    p.pane.clone().unwrap_or_default()
                } else {
                    p.label.clone()
                };
                let port_s = p.port.to_string();
                // 호버 중엔 오른쪽 두 칸을 아이콘에 내준다 — 주인 이름은 늘 보이는
                // 값이지만 끄기·열기는 지금 이 행을 겨눴을 때만 필요하다.
                let tail = if hov { 44.0 } else { 0.0 };
                port_row(g, x, w, ry, dot, p.kind, &port_s, site, &owner, &p.name, tail);
                if hov {
                    let br = (x + w - PADX - 18.0, ry + (ROW_H - 18.0) / 2.0, 18.0, 18.0);
                    let bhov = hit(cursor, &br);
                    if bhov {
                        round_rect(
                            g,
                            br.0,
                            br.1,
                            br.2,
                            br.3,
                            theme::radius_sm(),
                            theme::with_alpha(theme::danger(), 0x33),
                        );
                    }
                    g.queue_icon(
                        "x",
                        br.0 + 4.0,
                        br.1 + 4.0,
                        10.0,
                        if bhov { theme::danger() } else { theme::text_mute() },
                    );
                    g.icon_tip(br, crate::icon_tooltip::Tip::name("포트 프로세스 종료"));
                    sb.popover_hits.push((state::StatusbarHit::KillPort(p.pid), br));
                    g.queue_icon(
                        "external-link",
                        br.0 - 20.0,
                        br.1 + 4.0,
                        11.0,
                        theme::text_dim(),
                    );
                }
            }
            sb.popover_hits.push((state::StatusbarHit::OpenPort(p.port), r));
            ry += ROW_H;
        }
    }
    // 시저는 픽셀만 자르지 클릭은 안 자른다 — 스크롤 밖으로 나간 행이 그대로
    // 눌리면 안 보이는 포트가 열린다. 클립이 아직 서 있는 여기서 걸러 둔다.
    sb.popover_hits.retain_mut(|(_, r)| match g.clip_hit(*r) {
        Some(h) => {
            *r = h;
            true
        }
        None => false,
    });
    g.pop_clip();
}

pub(super) fn schedules_summary(items: &[kasa_students::ScheduleItem]) -> String {
    let on = items.iter().filter(|s| s.enabled).count();
    format!("{on} 켜짐 · {} 전체", items.len())
}

pub(super) fn schedule_head(it: &kasa_students::ScheduleItem) -> &str {
    if it.label.is_empty() { it.text.as_str() } else { it.label.as_str() }
}

/// 종류 · 대상 · 다음 시각(멈췄으면 「멈춤」).
pub(super) fn schedule_meta(it: &kasa_students::ScheduleItem, now: f64) -> String {
    let when = if !it.enabled {
        "멈춤".to_string()
    } else if it.kind == "loop" {
        format!("매 {}", crate::remaining_duration_label(it.interval_sec.max(60)))
    } else {
        let left = it.next_ts - now;
        let duration = crate::remaining_duration_label(left.max(0.0) as u64);
        if left < 60.0 { duration } else { format!("{duration} 뒤") }
    };
    format!("{} · {} · {when}", it.kind, it.surface)
}

pub(super) fn now_epoch() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

pub(super) const SCHEDULES_EMPTY: &str = "예약된 작업이 없어요";

/// 포트 한 줄. 칼럼 셋이다 — 점+번호 / 정체+주소 / 주인+프로세스.
///
/// 번호 칼럼을 **고정폭**으로 잡는 것이 이 그림의 핵심이다. 번호는 네 자리와 다섯
/// 자리가 섞이는데(3000 · 62292), 폭을 재서 이어 붙이면 다음 칼럼이 행마다 들쭉날쭉
/// 해져 눈이 세로로 못 훑는다. 자릿수가 칸을 넘으면 그건 포트가 아니므로 걱정이 없다.
/// 예약(반복·타이머) 팝오버 — 보드 방 「등록됨」을 옮긴 것(2026-09-08 지시 「켜져
/// 있는 거는 포트 하단바로」). 줄마다 켜짐 점·지시문·종류/대상/다음 시각, 오른쪽에
/// 멈춤/켜기와 ×.
fn paint_schedules_popover(
    g: &mut gpu::GpuRenderer,
    sb: &mut state::StatusbarState,
    view: &crate::info::InfoSnap,
    cursor: (f32, f32),
    anchor: (f32, f32, f32, f32),
    win_w: f32,
    win_h: f32,
) {
    let items = &view.schedules;
    let body = 2.0 + items.len().max(1) as f32 * ROW_H;
    let max_h = (win_h * 0.5).max(200.0).min((crate::layer::room_above(anchor.1) - HEAD_H - PAD).max(ROW_H));
    let inner = body.min(max_h);
    let h = HEAD_H + inner + PAD;
    let w = POP_W.min(win_w - 16.0);
    let x = (anchor.0 + anchor.2 - w).clamp(8.0, (win_w - w - 8.0).max(8.0));
    let y = crate::layer::top_above(anchor.1, h);
    sb.popover_rect = Some((x, y, w, h));
    panel_rect_outlined(g, x, y, w, h, theme::radius_md(), theme::bg());

    g.queue_icon("rotate-cw", x + PADX, y + (HEAD_H - 13.0) / 2.0, 13.0, theme::text());
    g.draw_text(
        x + PADX + 19.0,
        y + (HEAD_H - 13.0) / 2.0 - 1.0,
        "예약",
        gpu::DrawOpts { font_size: 13.0, color: theme::text(), bold: true, italic: false },
    );
    let sub = schedules_summary(items);
    let sw = g.measure_chrome_text(&sub, 11.0, false);
    g.draw_text(
        x + w - PADX - sw,
        y + (HEAD_H - 11.0) / 2.0 - 1.0,
        &sub,
        gpu::DrawOpts { font_size: 11.0, color: theme::text_mute(), bold: false, italic: false },
    );
    let top = y + HEAD_H;
    g.rect(x + 1.0, top, w - 2.0, 1.0, theme::with_alpha(theme::border(), 0x88));

    let bottom = y + h - PAD;
    sb.popover_scroll = sb.popover_scroll.clamp(0.0, (body - inner).max(0.0));
    g.push_clip(x, top, w, (bottom - top).max(0.0));
    let mut ry = top + 2.0 - sb.popover_scroll;
    if items.is_empty() {
        g.draw_text(
            x + PADX,
            ry + 10.0,
            SCHEDULES_EMPTY,
            gpu::DrawOpts { font_size: 11.0, color: theme::text_dim(), bold: false, italic: false },
        );
    }
    let now = now_epoch();
    for it in items {
        let r = (x, ry, w, ROW_H);
        let hov = hit(cursor, &r);
        if hov {
            hover_rect(g, r.0, r.1, r.2, r.3, 0.0);
        }
        crate::circle_rect(
            g,
            x + PADX,
            ry + 12.0,
            6.0,
            if it.enabled { theme::success() } else { theme::text_dim() },
        );
        // 오른쪽 단추 둘 — 멈춤/켜기(글자)와 ×. 줄 폭에서 그만큼을 뗀 자리에 글을 쓴다.
        let tb = (x + w - PADX - 28.0 - 6.0 - 46.0, ry + 10.0, 46.0, 24.0);
        let xb = (x + w - PADX - 28.0, ry + 10.0, 24.0, 24.0);
        let thov = hit(cursor, &tb);
        let xhov = hit(cursor, &xb);
        g.hover_pointer |= thov || xhov;
        panel_rect_outlined(
            g, tb.0, tb.1, tb.2, tb.3, theme::radius_sm(),
            theme::raised_on(if hov { theme::surface_hover() } else { theme::bg() }, thov),
        );
        let tl = if it.enabled { "멈춤" } else { "켜기" };
        let tlw = g.measure_chrome_text(tl, 11.0, false);
        g.draw_text(
            tb.0 + (tb.2 - tlw) / 2.0,
            tb.1 + (tb.3 - 11.0) / 2.0 - 1.0,
            tl,
            gpu::DrawOpts { font_size: 11.0, color: theme::text(), bold: false, italic: false },
        );
        if xhov {
            round_rect(g, xb.0, xb.1, xb.2, xb.3, theme::radius_sm(), theme::with_alpha(theme::danger(), 0x33));
        }
        g.queue_icon(
            "x",
            xb.0 + 7.0,
            xb.1 + 7.0,
            10.0,
            if xhov { theme::danger() } else { theme::text_mute() },
        );
        let text_w = (tb.0 - 8.0 - (x + PADX + 14.0)).max(0.0);
        let head = crate::info::fit_text(g, schedule_head(it), text_w, 12.0, false);
        g.draw_text(
            x + PADX + 14.0,
            ry + 6.0,
            &head,
            gpu::DrawOpts {
                font_size: 12.0,
                color: if it.enabled { theme::text() } else { theme::text_mute() },
                bold: false,
                italic: false,
            },
        );
        let meta = crate::info::fit_text(g, &schedule_meta(it, now), text_w, 10.5, false);
        g.draw_text(
            x + PADX + 14.0,
            ry + 24.0,
            &meta,
            gpu::DrawOpts { font_size: 10.5, color: theme::text_dim(), bold: false, italic: false },
        );
        sb.popover_hits.push((state::StatusbarHit::ScheduleToggle(it.id.clone()), tb));
        g.icon_tip(xb, crate::icon_tooltip::Tip::name("예약 삭제"));
        sb.popover_hits.push((state::StatusbarHit::ScheduleDelete(it.id.clone()), xb));
        ry += ROW_H;
    }
    sb.popover_hits.retain_mut(|(_, r)| match g.clip_hit(*r) {
        Some(h) => {
            *r = h;
            true
        }
        None => false,
    });
    g.pop_clip();
}

#[allow(clippy::too_many_arguments)]
fn port_row(
    g: &mut gpu::GpuRenderer,
    x: f32,
    w: f32,
    y: f32,
    dot: [u8; 4],
    kind: &str,
    port: &str,
    site: &str,
    owner: &str,
    proc: &str,
    tail: f32,
) {
    // 점은 행이 아니라 **번호**의 중심에 건다. 두 줄 행의 한가운데에 두면 정작
    // 그것이 수식하는 번호보다 아래로 내려가, 무엇에 붙은 표시인지가 흐려진다.
    crate::circle_rect(g, x + PADX, y + 12.0, 6.0, dot);
    g.draw_text(
        x + PADX + 14.0,
        y + 8.0,
        port,
        gpu::DrawOpts { font_size: 14.0, color: theme::text(), bold: true, italic: false },
    );
    // 오른쪽 칼럼(주인·프로세스)은 폭이 남을 때만 — 좁은 창에서는 "무엇이 떠 있나"
    // 가 "누가 띄웠나" 보다 먼저다.
    let right = x + w - PADX - tail;
    let rw = if w >= 300.0 { 96.0_f32.min(w * 0.3) } else { 0.0 };
    let mut cx = x + PADX + 14.0 + COL_PORT;
    // 정체 아이콘 — 번호 다음, 이름 앞. 「웹이면 열어 본다 / DB 면 안 건드린다」
    // 판단이 이름을 읽기 전에 서게 한다(2026-08-16 「웹인지 백엔드뭐시긴지
    // 아이콘으로」).
    if !kind.is_empty() {
        g.queue_icon(kind, cx, y + 8.0, 13.0, theme::text_dim());
        cx += 19.0;
    }
    let mid = (right - rw - 8.0 - cx).max(0.0);
    let s = crate::info::fit_text(g, site, mid, 12.0, false);
    g.draw_text(
        cx,
        y + 9.0,
        &s,
        gpu::DrawOpts { font_size: 12.0, color: theme::text_mute(), bold: false, italic: false },
    );
    let a = crate::info::fit_text(g, &format!("127.0.0.1:{port}"), mid, 11.0, false);
    g.draw_text(
        cx,
        y + 25.0,
        &a,
        gpu::DrawOpts {
            font_size: 11.0,
            color: theme::with_alpha(theme::text_dim(), 0xB0),
            bold: false,
            italic: false,
        },
    );
    if rw <= 0.0 {
        return;
    }
    if !owner.is_empty() && tail <= 0.0 {
        let mut ox = right - rw;
        if crate::render::draw_student_face(g, owner, ox, y + 8.0, 13.0) {
            ox += 16.0;
        }
        let o = crate::info::fit_text(g, owner, (right - ox).max(0.0), 11.0, false);
        let ow = g.measure_chrome_text(&o, 11.0, false);
        // 얼굴이 붙으면 왼쪽 정렬(얼굴-이름이 한 덩어리라야 읽힌다), 아니면 오른쪽
        // 정렬로 다른 행의 꼬리와 세로선을 맞춘다.
        let tx = if ox > right - rw { ox } else { right - ow };
        g.draw_text(
            tx,
            y + 9.0,
            &o,
            gpu::DrawOpts { font_size: 11.0, color: theme::text_dim(), bold: false, italic: false },
        );
    }
    if !proc.is_empty() {
        let p = crate::info::fit_text(g, proc, rw, 11.0, false);
        let pw = g.measure_chrome_text(&p, 11.0, false);
        g.draw_text(
            right - pw,
            y + 25.0,
            &p,
            gpu::DrawOpts {
                font_size: 11.0,
                color: theme::with_alpha(theme::text_mute(), 0x90),
                bold: false,
                italic: false,
            },
        );
    }
}

impl crate::App {
    pub(crate) fn copy_clip(&mut self, id: u64) {
        if let Some(item) = crate::clipboard::pick_id(id) {
            crate::clipboard::share(&item.text, item.secret);
            if self.statusbar.clip_expanded == Some(id) { self.statusbar.clip_expanded = Some(item.id); }
            self.statusbar.popover_scroll = 0.0;
            self.set_toast("클립보드에 복사했어요".to_string());
        } else { self.set_toast("복사하지 못했어요. 다시 시도해 주세요".to_string()); }
        self.statusbar.clip_menu = None;
        self.chrome_dirty = true;
    }

    pub(crate) fn remove_clip(&mut self, id: u64) {
        crate::clipboard::remove(id);
        self.statusbar.clip_menu = None;
        self.set_toast("복사 목록에서 삭제했어요".to_string());
        self.chrome_dirty = true;
    }

    pub(crate) fn clipboard_context_click(&mut self, cx: f32, cy: f32) -> bool {
        if !matches!(self.statusbar.popover, Some((state::StatusbarPopover::Clipboard, _))) { return false; }
        self.statusbar.clip_menu = self.statusbar.popover_hits.iter().find_map(|(action, rect)| {
            if !hit((cx, cy), rect) { return None; }
            match action { state::StatusbarHit::PickClip(id) | state::StatusbarHit::CopyClip(id) => Some((*id, cx, cy)), _ => None }
        });
        self.chrome_dirty = true;
        true
    }
    /// 팝오버 안 클릭. 상태줄 칩보다 **먼저** 봐야 한다 — 팝오버가 위에 떠 있는데
    /// 아래 칩이 먼저 잡으면 열자마자 닫히거나 엉뚱한 게 눌린다.
    ///
    /// 반환값은 "이 클릭을 삼켰나". 팝오버가 열려 있으면 바깥 클릭도 삼키고 닫는다
    /// — 안 그러면 닫으려던 클릭이 그 밑의 pane 에 들어간다.
    pub(crate) fn statusbar_popover_click(&mut self, cx: f32, cy: f32) -> bool {
        if self.statusbar.popover.is_none() {
            return false;
        }
        // 맥은 판을 NSPopover 가 띄우고 그 안 누름도 거기서 받는다 — 본창에 온 누름은 판 바깥이다.
        if cfg!(target_os = "macos") {
            self.statusbar.popover = None;
            self.statusbar.clip_menu = None;
            self.chrome_dirty = true;
            return true;
        }
        // 아직 한 번도 안 그려졌으면 **삼키고 기다린다.** 히트박스도 바깥 판정용
        // 사각형도 render 가 채우는데, 여는 클릭과 다음 프레임 사이에 클릭이 하나
        // 더 오면 「아무것도 안 맞음 = 밖」이 되어 열리자마자 닫힌다(계정 메뉴에서
        // 실제로 관측됐다 — 나래 2026-08-15). 칩 자체를 다시 누른 경우는 부르는
        // 쪽에서 이미 걸러 온다.
        if self.statusbar.popover_rect.is_none() {
            return true;
        }
        let inside =
            |r: &(f32, f32, f32, f32)| cx >= r.0 && cx <= r.0 + r.2 && cy >= r.1 && cy <= r.1 + r.3;
        if self.statusbar.clip_menu.is_some()
            && !self.statusbar.popover_hits.iter().take(2).any(|(_, rect)| inside(rect))
        {
            self.statusbar.clip_menu = None;
            self.chrome_dirty = true;
            return true;
        }
        // 죽이기(×)를 열기(행)보다 먼저 — 둘이 겹쳐 있어 순서가 뒤집히면 ×가
        // 행에 삼켜져 영영 안 눌린다.
        let hit = self
            .statusbar
            .popover_hits
            .iter()
            .find(|(h, r)| {
                matches!(
                    h,
                    state::StatusbarHit::KillPort(_) | state::StatusbarHit::StopProcess(_)
                ) && inside(r)
            })
            .or_else(|| self.statusbar.popover_hits.iter().find(|(_, r)| inside(r)))
            .map(|(h, _)| h.clone());
        if let Some(hit) = hit {
            self.statusbar_popover_act(hit);
            return true;
        }
        if self.statusbar.popover_rect.is_some_and(|r| inside(&r)) {
            // 팝오버 여백 — 아무 일도 안 하지만 뒤로 새지도 않는다.
            return true;
        }
        self.statusbar.popover = None;
        self.chrome_dirty = true;
        true
    }

    /// 판에서 누른 것 — 그리는 판의 누름과 맥 NSPopover 의 누름이 같은 길을 탄다.
    /// 바깥 연결(터널)을 켜고 끈다. 결과는 낙관 반영하고 5초 뒤 폴이 확정한다 — 끄기(TERM)는 소멸이
    /// 한 박자 늦어 즉시 되물으면 아직 살아 보인다.
    pub(crate) fn set_tunnel(&mut self, want: bool) {
        let msg = match kasa_device::tunnel::set(want) {
            Ok(on) => {
                self.statusbar.tunnel_on = Some(on);
                if on { "원격 접속 열림" } else { "원격 접속 닫힘" }.to_string()
            }
            Err(e) => e,
        };
        self.statusbar.tunnel_checked = Some(std::time::Instant::now());
        self.set_toast(msg);
        self.chrome_dirty = true;
    }

    pub(crate) fn statusbar_popover_act(&mut self, hit: state::StatusbarHit) {
        match hit {
            state::StatusbarHit::KillPort(pid) => {
                self.kill_process(pid, false);
            }
            state::StatusbarHit::InspectProcess(identity) => {
                self.statusbar.usage_inspected = Some(identity);
                self.statusbar.usage_process_armed = None;
                self.statusbar.popover_scroll = 0.0;
                self.chrome_dirty = true;
            }
            state::StatusbarHit::UsageBack => {
                self.statusbar.usage_inspected = None;
                self.statusbar.usage_process_armed = None;
                self.statusbar.popover_scroll = 0.0;
                self.chrome_dirty = true;
            }
            state::StatusbarHit::OpenUsageShell(identity) => {
                self.open_usage_shell(&identity);
            }
            state::StatusbarHit::StopProcess(identity) => {
                self.stop_usage_process(&identity);
            }
            state::StatusbarHit::UsageTab(t) => {
                // 잣대가 바뀌면 정렬도 바뀌므로 굴린 자리는 뜻을 잃는다 — 다른
                // 순서의 목록 한복판에 서 있게 되어, 맨 위가 무엇인지 보려면
                // 매번 되감아야 한다.
                if self.statusbar.usage_tab != t {
                    self.statusbar.popover_scroll = 0.0;
                }
                self.statusbar.usage_tab = t;
                self.statusbar.usage_process_armed = None;
                self.chrome_dirty = true;
            }
            state::StatusbarHit::OpenPort(port) => {
                self.open_localhost(port);
            }
            state::StatusbarHit::ScheduleToggle(id) => {
                let _ = kasa_students::schedule_toggle(&id);
                // 목록은 Info 수집이 다시 읽어 온다 — 바로 다시 돌게 문을 연다.
                self.info.last_refresh = None;
                self.chrome_dirty = true;
            }
            state::StatusbarHit::ScheduleDelete(id) => {
                let _ = kasa_students::schedule_delete(&id);
                self.info.last_refresh = None;
                self.chrome_dirty = true;
            }
            state::StatusbarHit::OpenWebTerm => {
                if let Some(port) = self.statusbar.port.clone() {
                    // `/term` 은 kasaterm.js(앱과 같은 해석기) 보기다. 서버 격자는 `?renderer=grid`.
                    self.open_url(&format!("http://127.0.0.1:{port}/term"));
                }
            }
            state::StatusbarHit::ChooseChrome(machine) => {
                self.statusbar.popover = None;
                if machine == PHONE_ROW {
                    self.settings_apply(crate::SettingsAction::OpenOnPhone(true));
                } else {
                    self.settings_apply(crate::SettingsAction::ChromeMachine(machine));
                }
                self.chrome_dirty = true;
            }
            state::StatusbarHit::ToggleTunnel => {
                let want = !self.statusbar.tunnel_on.unwrap_or(false);
                self.set_tunnel(want);
            }
            state::StatusbarHit::ToggleLidAway => {
                #[cfg(target_os = "macos")]
                self.settings_apply(crate::SettingsAction::LidAway(crate::lid_away::glance() == crate::lid_away::Glance::Off));
                self.chrome_dirty = true;
            }
            state::StatusbarHit::OpenTunnelUrl => {
                if let Some(h) = self.statusbar.tunnel_host.clone() {
                    self.open_url(&tunnel_url(&h, ""));
                }
            }
            state::StatusbarHit::OpenWorkspaceUrl => {
                if let Some(h) = self.statusbar.tunnel_host.clone() {
                    self.open_url(&tunnel_url(&h, "/workspace-ui/"));
                }
            }
            state::StatusbarHit::CopyTunnelHost => {
                if let Some(h) = self.statusbar.tunnel_host.clone() {
                    // 표시와 같은 **완성 주소**(유저 slug 포함) — 호스트만 복사하면 붙는
                    // 순간 관문에 막힌다.
                    self.copy_to_clipboard(tunnel_url(&h, ""), "폰 주소 복사됨");
                }
            }
            state::StatusbarHit::CopyWorkspaceUrl => {
                if let Some(h) = self.statusbar.tunnel_host.clone() {
                    self.copy_to_clipboard(tunnel_url(&h, "/workspace-ui/"), "대화 주소 복사됨");
                }
            }
            state::StatusbarHit::OpenAppUrl => {
                if let Some(h) = self.statusbar.tunnel_host.clone() {
                    self.open_url(&tunnel_url(&h, "/app"));
                }
            }
            state::StatusbarHit::CopyAppUrl => {
                if let Some(h) = self.statusbar.tunnel_host.clone() {
                    self.copy_to_clipboard(tunnel_url(&h, "/app"), "안내 주소 복사됨");
                }
            }
            state::StatusbarHit::Update(action) => {
                // 판을 닫지 않는다 — 누른 줄에서 동그라미가 돌고 결과가 그 자리에 선다.
                self.update_card_act(action);
            }
            state::StatusbarHit::BuildSend(machine, target) => {
                self.statusbar.popover = None;
                self.settings_apply(crate::SettingsAction::SyncMachine(machine, target));
            }
            state::StatusbarHit::OpenMachines => {
                self.statusbar.popover = None;
                self.request_settings_window(Some(crate::SettingsCat::Machines));
            }
            state::StatusbarHit::OpenDiskBiggest => {
                self.statusbar.popover = None;
                self.open_disk_biggest();
            }
            state::StatusbarHit::OpenUsage => {
                if let Some((_, anchor)) = self.statusbar.popover {
                    self.statusbar.popover = None;
                    self.toggle_statusbar_popover(state::StatusbarPopover::Usage, anchor);
                }
            }
            state::StatusbarHit::PickClip(id) => {
                self.statusbar.clip_expanded = if self.statusbar.clip_expanded == Some(id) { None } else { Some(id) };
                self.statusbar.clip_menu = None;
                self.chrome_dirty = true;
            }
            state::StatusbarHit::CopyClip(id) => self.copy_clip(id),
            state::StatusbarHit::RemoveClip(id) => self.remove_clip(id),
            state::StatusbarHit::OpenNote(machine, id, pane) => {
                self.statusbar.popover = None;
                let found = match machine {
                    None => {
                        kasa_students::notes::mark_read(&[id], false);
                        notes::forget();
                        self.focus_surface(&pane)
                    }
                    Some(label) => {
                        notes::tell_origin(self.proxy.clone(), label.clone(), notes::Change::Read, vec![id]);
                        self.open_remote_note_pane(&label, &pane)
                    }
                };
                if !found {
                    self.set_toast("그 칸은 이제 없어요".to_string());
                }
                self.chrome_dirty = true;
            }
            state::StatusbarHit::DeleteNote(machine, id) => {
                match machine {
                    None => {
                        kasa_students::notes::remove(&[id], false);
                        notes::forget();
                    }
                    Some(label) => notes::tell_origin(self.proxy.clone(), label, notes::Change::Delete, vec![id]),
                }
                self.chrome_dirty = true;
            }
            state::StatusbarHit::ReadAllNotes => {
                // 보이던 것만 — 그사이 다른 기기에 새로 온 쪽지까지 읽음으로 덮지 않는다.
                let mut remote: Vec<(String, Vec<u64>)> = Vec::new();
                for entry in notes::unread() {
                    match entry.machine {
                        None => { kasa_students::notes::mark_read(&[entry.note.id], false); }
                        Some(label) => match remote.iter_mut().find(|(l, _)| *l == label) {
                            Some((_, ids)) => ids.push(entry.note.id),
                            None => remote.push((label, vec![entry.note.id])),
                        },
                    }
                }
                for (label, ids) in remote {
                    notes::tell_origin(self.proxy.clone(), label, notes::Change::Read, ids);
                }
                notes::forget();
                self.chrome_dirty = true;
            }
        }
    }

    /// 칩 토글. 같은 것을 다시 누르면 닫고, 다른 것을 누르면 갈아탄다 — 칩들이
    /// 8px 간격으로 붙어 있어 둘이 동시에 열리면 서로를 덮는다.
    /// 레포 스크립트를 활성 pane 의 새 탭에서 돌린다 — 과정이 화면에 보이고, 실패도
    /// 거기 남는다. 셸이 뜨기 전에 보낸 글자도 PTY 가 쥐고 있다가 셸이 읽는다.
    pub(crate) fn toggle_statusbar_popover(
        &mut self,
        kind: state::StatusbarPopover,
        anchor: (f32, f32, f32, f32),
    ) {
        let same = matches!(self.statusbar.popover, Some((k, _)) if k == kind);
        self.statusbar.popover = (!same).then_some((kind, anchor));
        self.statusbar.popover_scroll = 0.0;
        self.statusbar.clip_menu = None;
        if !same && matches!(kind, state::StatusbarPopover::Link | state::StatusbarPopover::Build) {
            self.statusbar.local_account = Some(self.local_device_account());
            self.statusbar.app_icon = self.general.icon;
        }
        if !same && kind == state::StatusbarPopover::Chrome {
            self.statusbar.chrome_candidates = kasa_device::machines::kasachrome_candidates();
            let chosen = kasa_device::machines::kasachrome_machine();
            if !chosen.is_empty() && !self.statusbar.chrome_candidates.contains(&chosen) {
                self.statusbar.chrome_candidates.push(chosen.clone());
            }
            self.statusbar.chrome_machine = chosen;
            self.statusbar.chrome_phone = kasa_device::machines::opens_on_phone();
        }
        // 사용량은 **경고를 보고 누르는** 자리다. 하단바가 「재시작 권장」이라
        // 말했는데 CPU 탭이 펴지면, 방금 읽은 그 말의 근거를 보려고 탭을 한 번
        // 더 눌러야 한다. 지금 급한 잣대로 열어 준다 — 경고가 없을 때만 마지막에
        // 보던 탭이 남는다.
        if !same && kind == state::StatusbarPopover::Usage {
            self.statusbar.usage_inspected = None;
            self.statusbar.usage_process_armed = None;
            let mem_bad =
                self.statusbar.mem.is_some_and(|m| m.advice() != crate::sysmem::Advice::Ok);
            let cpu_bad = self.statusbar.usage_outside.iter().any(|a| a.is_hog())
                || crate::input::is_hot(self.statusbar.usage_self.1);
            // 메모리가 먼저다 — 하단바의 경고 우선순위와 같은 순서라야, 거기서
            // 읽은 말과 펴진 탭이 어긋나지 않는다.
            if mem_bad {
                self.statusbar.usage_tab = state::UsageTab::Mem;
            } else if cpu_bad {
                self.statusbar.usage_tab = state::UsageTab::Cpu;
            }
        }
        self.chrome_dirty = true;
    }
}

#[cfg(test)]
mod tray_tests {
    use super::*;

    #[test]
    fn usage_rings_cover_every_step_and_rasterize() {
        assert_eq!(usage_ring_name(-3.0), "usage-ring-0");
        assert_eq!(usage_ring_name(42.0), "usage-ring-8");
        assert_eq!(usage_ring_name(140.0), format!("usage-ring-{RING_STEPS}"));
        for step in 0..=RING_STEPS {
            let svg = ring_svg_named(&format!("usage-ring-{step}")).expect("frame");
            let px = crate::gpu::GpuRenderer::rasterize_icon(svg, 32).expect("raster");
            assert!(px.chunks_exact(4).any(|p| p[3] > 40), "step {step}");
        }
        assert!(ring_svg_named("update-fill-3").is_none());
    }

    #[test]
    fn alerts_are_quiet_when_nothing_is_wrong() {
        let sb = state::StatusbarState::default();
        let none = alert_summary(&sb, None);
        #[cfg(not(target_os = "macos"))]
        assert!(none.is_none());
        let disk = crate::disk_warning::Card { title: "디스크 5GB 남음".into(), detail: "큰 곳".into(), critical: true, clickable: true, tip: String::new() };
        let some = alert_summary(&sb, Some(&disk)).expect("disk");
        assert!(some.lines.iter().any(|line| line.kind == AlertKind::Disk && line.level == AlertLevel::Danger));
        assert_eq!(some.tone(), Some(theme::danger()));
        let _ = none;
    }

    #[test]
    fn a_state_that_needs_nothing_lights_no_dot() {
        let line = |level| AlertLine { kind: AlertKind::Sleep, title: String::new(), detail: String::new(), level };
        assert_eq!(AlertSummary { lines: vec![line(AlertLevel::Quiet)] }.tone(), None);
        assert_eq!(AlertSummary { lines: vec![line(AlertLevel::Quiet), line(AlertLevel::Caution)] }.tone(), Some(theme::attention()));
        assert_eq!(AlertSummary { lines: vec![line(AlertLevel::Danger), line(AlertLevel::Caution)] }.tone(), Some(theme::danger()));
    }
}
