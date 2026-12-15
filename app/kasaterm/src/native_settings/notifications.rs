use super::*;
use crate::notification_settings::{Change, Channel, Status};
use crate::terminal_permissions::{self, Mode};

pub(super) fn paint_notifications(
    g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32,
) {
    let prefs = s.notifications;
    section_title(g, x, *y, "이 기기", "");
    *y += 54.0;
    for (channel, label, hint) in [
        (Channel::Desktop, "시스템 알림", "이 기기의 알림 센터에 표시합니다"),
        (Channel::Badge, if cfg!(windows) { "작업표시줄 배지" } else { "Dock 배지" }, "아직 읽지 않은 칸 수를 표시합니다"),
        (Channel::Sound, "알림 소리", ""),
    ] {
        let on = prefs.master.get(channel);
        toggle_row_hint(g, s, hits, x, y, w, label, hint, on, SettingsAction::Notification(Change::Master(channel, !on)));
    }
    range_row(g, s, hits, x, y, w, "알림 음량", RangeSetting::NotificationVolume, prefs.volume.into());

    section_title(g, x, *y, "터미널 프로그램", "");
    *y += 54.0;
    toggle_row_hint(g, s, hits, x, y, w, "프로그램이 보내는 알림", "OSC 9 및 OSC 777 알림을 받습니다",
        prefs.program, SettingsAction::Notification(Change::Program(!prefs.program)));
    toggle_row_hint(g, s, hits, x, y, w, "쉬는 중인 칸 포함", "셸이나 쉬는 에이전트가 직접 보낸 알림도 받습니다",
        prefs.include_idle, SettingsAction::Notification(Change::IncludeIdle(!prefs.include_idle)));

    section_title(g, x, *y, "에이전트 상태별", "");
    *y += 54.0;
    for (status, label) in Status::AGENT {
        let state = prefs.status(status);
        let buttons = [(Channel::Desktop, "알림"), (Channel::Badge, "배지"), (Channel::Sound, "소리")]
            .map(|(channel, label)| {
                let on = state.get(channel);
                (label, on, SettingsAction::Notification(Change::State(status, channel, !on)))
            });
        seg_row(g, s, hits, x, y, w, label, &buttons);
    }
}

pub(super) fn paint_terminal_permissions(
    g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32,
) {
    use terminal_permissions::Change;
    let prefs = &s.terminal_permissions;
    section_title(g, x, *y, "터미널 권한", "");
    *y += 54.0;
    seg_row(g, s, hits, x, y, w, "클립보드 읽기 (OSC 52)", &Mode::ALL.map(|mode|
        (mode.label(), prefs.clipboard_read == mode, SettingsAction::TerminalPermission(Change::Clipboard(mode)))));
    seg_row(g, s, hits, x, y, w, "다른 앱을 여는 링크", &Mode::ALL.map(|mode|
        (mode.label(), prefs.external_links == mode, SettingsAction::TerminalPermission(Change::Links(mode)))));

    let button_label = "목록 지우기";
    let button_w = crate::native_controls::button_width(g, button_label, CTL_H, false).min(w);
    let schemes = if prefs.trusted_link_schemes.is_empty() {
        "저장된 종류 없음".to_owned()
    } else {
        prefs.trusted_link_schemes.iter().cloned().collect::<Vec<_>>().join(", ")
    };
    let row = flat_row(g, x, *y, w, "항상 여는 링크 종류", &schemes, (w - button_w - 12.0).max(0.0));
    if !prefs.trusted_link_schemes.is_empty() {
        button(g, s, hits, (x + w - button_w, *y + (row.3 - CTL_H) / 2.0, button_w, CTL_H), button_label,
            Target::Setting(SettingsAction::TerminalPermission(Change::ClearTrusted)), false);
    }
    *y += row.3;
}
