//! 링크로 보기의 앱 쪽(docs/share-link.md) — 허락을 묻는 위쪽 알림, 보여 주는 칸의 표시, 그 표시를 누르면 여는 판.
//!
//! 허락하고 답하기를 켜는 일은 여기 단추로만 된다. 소켓(`socket`)에는 여닫기와 목록뿐이다.

use kasa_remote::share::{self, Allow, Look, Scope};
use serde_json::{json, Value};

use crate::update_card::{Action, Badge, Content};
use crate::{gpu, state, theme, App, UserEvent};

type Rect = (f32, f32, f32, f32);

/// 위쪽 알림의 답.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Consent {
    Refuse,
    View,
    Reply,
}

/// 판에서 누르는 것.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Press {
    Permit(String, Allow),
    Answer(String, u8, Option<Allow>),
    Close(String),
}

const VIEW: Allow = Allow { reply: false, touch: false };
const REPLY: Allow = Allow { reply: true, touch: false };

/// 링크가 바뀔 때마다 화면을 깨우고, 허락을 기다리는 폰이 새로 생기면 다른 앱을 보고 있어도 알게 한다.
pub(crate) fn start(proxy: winit::event_loop::EventLoopProxy<UserEvent>) {
    let proxy = std::sync::Mutex::new(proxy);
    let told = std::sync::Mutex::new(Vec::<String>::new());
    share::on_change(move || {
        let waiting: Vec<Look> = share::list().into_iter().filter(|look| look.number.is_some()).collect();
        if let Ok(mut told) = told.lock() {
            for look in waiting.iter().filter(|look| !told.contains(&look.id)) {
                crate::chrome::notify_desktop("폰이 링크를 열었어요", &format!("{} · 카사텀에서 숫자를 맞춰 보고 허락해 주세요", phone(look)), None, None, None);
            }
            *told = waiting.into_iter().map(|look| look.id).collect();
        }
        if let Ok(proxy) = proxy.lock() { let _ = proxy.send_event(UserEvent::Redraw); }
    });
}

pub(crate) fn socket(op: &str, params: &Value, who: impl Fn(&str) -> String) -> anyhow::Result<Value> {
    match op {
        "open" => {
            let pane = params["pane"].as_str().filter(|pane| !pane.is_empty()).ok_or_else(|| anyhow::anyhow!("어느 칸인지 모르겠어요"))?;
            let scope: Scope = serde_json::from_value(params["scope"].clone()).unwrap_or(Scope::Pane);
            let minutes = params["minutes"].as_u64().unwrap_or(share::DEFAULT_MINUTES);
            let mut made = share::open(&local(), &kasa_collab::surface_keys::ensure(pane), scope, minutes, &who(pane))?;
            if let Some(path) = picture(made["url"].as_str().unwrap_or_default(), made["id"].as_str().unwrap_or_default()) { made["qr"] = json!(path); }
            Ok(made)
        }
        "list" => Ok(share::list_json()),
        "close" => {
            let ids: Vec<String> = match params["id"].as_str() {
                Some(id) => vec![id.to_owned()],
                None => share::list().into_iter().map(|look| look.id).collect(),
            };
            for id in &ids { share::close(id)?; }
            Ok(json!({ "closed": ids.len() }))
        }
        _ => anyhow::bail!("모르는 일이에요: {op}"),
    }
}

fn local() -> String {
    format!("http://127.0.0.1:{}", crate::mcp_panel_port())
}

/// 대화에 낼 QR 그림. 링크가 든 그림이라 이 사용자만 읽게 둔다.
fn picture(url: &str, id: &str) -> Option<String> {
    use std::io::Write as _;
    let path = std::env::temp_dir().join(format!("kasaterm-share-{id}.svg"));
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    open.open(&path).ok()?.write_all(kasa_device::web_look::qr_svg(url)?.as_bytes()).ok()?;
    Some(path.to_string_lossy().into_owned())
}

pub(crate) fn scope_name(scope: Scope) -> &'static str {
    match scope { Scope::Pane => "이 칸만", Scope::Room => "이 방", Scope::Computer => "이 컴퓨터 전부" }
}

fn phone(look: &Look) -> &str {
    if look.phone.is_empty() { "폰" } else { &look.phone }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn left(look: &Look, now: u64) -> String {
    let minutes = look.until_ms.saturating_sub(now).div_ceil(60_000);
    if minutes >= 60 && minutes % 60 == 0 { format!("{}시간 남음", minutes / 60) }
    else if minutes > 60 { format!("{}시간 {}분 남음", minutes / 60, minutes % 60) }
    else { format!("{minutes}분 남음") }
}

/// 허락을 기다리는 폰이 있으면 위쪽 알림에 세울 말. 숫자를 제목에 둔다 — 맞춰 보지 않고 누르는 것을 줄인다.
pub(crate) fn notice() -> Option<(String, u8, Content)> {
    let look = share::list().into_iter().find(|look| look.number.is_some())?;
    let number = look.number?;
    let content = Content {
        title: format!("폰에 뜬 숫자가 {number} 맞나요?"),
        body: vec![format!("{} · {}", phone(&look), scope_name(look.scope))],
        badge: Badge::Phone,
        buttons: vec![("거절", Action::Share(Consent::Refuse)), ("보기만", Action::Share(Consent::View)), ("답하기까지", Action::Share(Consent::Reply))],
        warn: false,
        disabled: false,
    };
    Some((look.id, number, content))
}

/// 판 한 묶음 — 맥(`statusbar/appkit.rs`)과 그리는 판(`statusbar/share.rs`)이 같이 쓴다.
pub(crate) struct Card {
    pub title: String,
    pub detail: String,
    pub switches: Vec<(&'static str, bool, Press)>,
    pub buttons: Vec<(&'static str, Press)>,
}

pub(crate) fn cards() -> Vec<Card> {
    share::list().iter().map(|look| card(look, now_ms())).collect()
}

fn card(look: &Look, now: u64) -> Card {
    let id = || look.id.clone();
    let state = match (look.number, look.watching, look.phone.is_empty()) {
        (Some(number), ..) => format!("숫자 {number} · 허락 기다림"),
        (_, true, _) => "보는 중".into(),
        (_, _, true) => "아직 안 열었어요".into(),
        _ => "닫아 둠".into(),
    };
    let close = ("닫기", Press::Close(id()));
    Card {
        title: if look.phone.is_empty() { "열어 둔 링크".into() } else { look.phone.clone() },
        detail: [state, scope_name(look.scope).into(), left(look, now)].join(" · "),
        // 아직 허락하지 않은 폰의 권한은 미리 켜 둘 수 없다.
        switches: if look.number.is_some() || look.phone.is_empty() { Vec::new() } else {
            vec![
                ("답하기", look.allow.reply, Press::Permit(id(), Allow { reply: !look.allow.reply, ..look.allow })),
                ("셸 입력·승인", look.allow.touch, Press::Permit(id(), Allow { touch: !look.allow.touch, ..look.allow })),
            ]
        },
        buttons: match look.number {
            Some(number) => vec![("거절", Press::Answer(id(), number, None)), ("보기만", Press::Answer(id(), number, Some(VIEW))), ("답하기까지", Press::Answer(id(), number, Some(REPLY)))],
            None => vec![close],
        },
    }
}

/// 칸 오른쪽 위 표시. 보고 있으면 주의색 점, 링크만 열려 있으면 흐린 점이다.
fn mark(pane: &str, all: &[Look]) -> Option<(&'static str, [u8; 4])> {
    let mine = || all.iter().filter(|look| look.panes.iter().any(|id| id == pane));
    if mine().any(|look| look.watching) { return Some(("폰에서 보는 중", theme::attention())); }
    mine().next().map(|_| ("링크 열림", theme::text_mute()))
}

const PILL_H: f32 = 22.0;
const INSET: f32 = 8.0;

/// 보여 주는 칸마다 표시를 얹는다. 칸 머리를 숨겨 두었어도 보이게 본문 위에 선다. `lowered` 는 찾기 띠가 선 칸이다.
pub(crate) fn paint_marks(g: &mut gpu::GpuRenderer, bodies: &[(String, Rect)], lowered: Option<(&str, f32)>, cursor: (f32, f32)) -> Vec<Rect> {
    let all = share::list();
    if all.is_empty() { return Vec::new(); }
    bodies.iter().filter_map(|(id, (x, y, w, h))| {
        let (label, tone) = mark(id, &all)?;
        let label = crate::native_strings::text(label);
        let text_w = g.measure_chrome_text(&label, 11.0, true);
        let full = text_w + 28.0;
        if *w < full + INSET * 2.0 || *h < PILL_H + INSET * 2.0 { return None; }
        let down = lowered.filter(|(pane, _)| pane == id).map_or(0.0, |(_, by)| by);
        let r = (x + w - INSET - full, y + INSET + down, full, PILL_H);
        let hover = cursor.0 >= r.0 && cursor.0 < r.0 + r.2 && cursor.1 >= r.1 && cursor.1 < r.1 + r.3;
        g.hover_pointer |= hover;
        let ground = if hover { theme::surface_hover() } else { theme::surface_active() };
        crate::panel_rect_outlined(g, r.0, r.1, r.2, r.3, PILL_H / 2.0, ground);
        g.round_rect_fill(r.0 + 10.0, r.1 + PILL_H / 2.0 - 3.0, 6.0, 6.0, 3.0, tone);
        g.draw_text(r.0 + 20.0, r.1 + 4.5, &label, gpu::DrawOpts { font_size: 11.0, color: theme::text(), bold: true, italic: false });
        Some(r)
    }).collect()
}

impl App {
    /// 칸 위 표시를 눌렀나 — 그 자리에 판을 연다.
    pub(crate) fn share_mark_press(&mut self, (x, y): (f32, f32)) -> bool {
        let Some(at) = self.share_marks.iter().copied().find(|r| x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3) else { return false };
        self.toggle_statusbar_popover(state::StatusbarPopover::Share, at);
        self.chrome_dirty = true;
        true
    }

    /// 위쪽 알림의 답. 사람이 본 그 숫자에만 답한다.
    pub(crate) fn share_consent(&mut self, consent: Consent) {
        let Some((id, number)) = self.share_asked.take() else { return };
        let allow = match consent { Consent::Refuse => None, Consent::View => Some(VIEW), Consent::Reply => Some(REPLY) };
        self.share_press(Press::Answer(id, number, allow));
    }

    /// 검증 앱 — `KASATERM_SHARE_RIG_BUTTON=<단추 이름>` 이면 알림이 선 지 2.5초 뒤 그 단추를 누른다.
    pub(crate) fn share_rig(&mut self) {
        thread_local! { static SINCE: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) }; }
        let Ok(wanted) = std::env::var("KASATERM_SHARE_RIG_BUTTON") else { return };
        if !crate::verification_run() { return; }
        if self.share_asked.is_none() { SINCE.set(None); return; }
        let since = SINCE.get().unwrap_or_else(std::time::Instant::now);
        SINCE.set(Some(since));
        if since.elapsed() < std::time::Duration::from_millis(2500) { return; }
        let Some((_, number, content)) = notice() else { return };
        if let Some(action) = crate::update_card::rig_choice(&content, Some(&wanted)) {
            eprintln!("[share-rig] 숫자 {number} · {wanted} 누름");
            self.update_card_act(action);
        }
    }

    /// 검증 앱 — `KASATERM_SHARE_RIG_PANEL=1` 이면 보기 시작한 뒤 칸 위 표시를 한 번 눌러 판을 연다.
    pub(crate) fn share_rig_panel(&mut self) {
        thread_local! { static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
        if DONE.get() || std::env::var_os("KASATERM_SHARE_RIG_PANEL").is_none() || !crate::verification_run() { return; }
        let Some(at) = self.share_marks.last().copied().filter(|_| share::list().iter().any(|look| look.watching)) else { return };
        DONE.set(true);
        self.share_mark_press((at.0 + at.2 / 2.0, at.1 + at.3 / 2.0));
    }

    pub(crate) fn share_press(&mut self, press: Press) {
        let done = match press {
            Press::Permit(id, allow) => share::permit(&id, allow),
            Press::Answer(id, number, allow) => share::answer(&id, number, allow),
            Press::Close(id) => share::close(&id),
        };
        if let Err(error) = done { self.set_toast(error.to_string()); }
        if share::list().is_empty() && matches!(self.statusbar.popover, Some((state::StatusbarPopover::Share, _))) { self.statusbar.popover = None; }
        self.chrome_dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look() -> Look {
        Look { id: "a".into(), scope: Scope::Pane, who: "시오".into(), phone: "아이폰 · 사파리".into(), number: None, allow: VIEW, watching: true,
            opened_ms: 0, until_ms: 52 * 60_000, panes: vec!["%1".into()] }
    }

    #[test]
    fn a_card_offers_switches_only_after_consent() {
        let seen = card(&look(), 0);
        assert_eq!(seen.detail, "보는 중 · 이 칸만 · 52분 남음");
        assert_eq!(seen.switches[0].2, Press::Permit("a".into(), REPLY));
        assert_eq!(seen.buttons.len(), 1);
        let waiting = card(&Look { number: Some(47), watching: false, scope: Scope::Computer, until_ms: 90 * 60_000, ..look() }, 0);
        assert_eq!(waiting.detail, "숫자 47 · 허락 기다림 · 이 컴퓨터 전부 · 1시간 30분 남음");
        assert!(waiting.switches.is_empty() && waiting.buttons.iter().map(|b| b.0).eq(["거절", "보기만", "답하기까지"]));
        assert!(card(&Look { phone: String::new(), watching: false, ..look() }, 0).switches.is_empty());
    }

    #[test]
    fn only_the_shown_panes_carry_the_mark() {
        let all = [look()];
        assert_eq!(mark("%1", &all).map(|m| m.0), Some("폰에서 보는 중"));
        assert!(mark("%2", &all).is_none());
        assert_eq!(mark("%1", &[Look { watching: false, ..look() }]).map(|m| m.0), Some("링크 열림"));
    }
}
