use super::*;
use crate::macos_ui::settings::{Choice, Control, Group, Page, Ramp, Row};
use crate::notification_settings::{Change, Channel, Status};

/// 「알림」의 AppKit 폼 — wgpu 쪽(`notifications::paint_notifications`)과 같은 묶음·행·값·동작이다.
pub(super) fn appkit_page(s: &Snapshot) -> Page {
    let prefs = s.notifications;
    let switch = |on: bool, change: Change| Some(Control::Switch { on, toggle: SettingsAction::Notification(change) });

    let mut device = Group::new(Some("이 기기"));
    for (channel, label, hint) in [
        (Channel::Desktop, "시스템 알림", "이 기기의 알림 센터에 띄워요"),
        (Channel::Badge, "Dock 배지", "아직 안 읽은 칸 수를 보여 줘요"),
        (Channel::Sound, "알림 소리", ""),
    ] {
        let on = prefs.master.get(channel);
        device.push(Row::new(label, hint, switch(on, Change::Master(channel, !on))));
    }
    let (min, max) = RangeSetting::NotificationVolume.bounds();
    device.push(Row::new("알림 음량", "", Some(Control::Slider {
        min,
        max,
        value: prefs.volume.into(),
        unit: RangeSetting::NotificationVolume.unit(),
        action: Ramp(|value| RangeSetting::NotificationVolume.action(value)),
    })));

    let spot = s.pane_options.notice_spot;
    device.push(Row::new("앱 안 알림 자리", "승인·새 버전처럼 창 안에 뜨는 알림이에요", Some(Control::Popup(
        crate::pane_options::Spot::NOTICE
            .map(|(item, _, label)| Choice::new(label, item == spot, SettingsAction::PaneOption(crate::pane_options::Change::NoticeSpot(item))))
            .to_vec(),
    ))));

    let program = Group::new(Some("터미널 프로그램"))
        .row(Row::new("프로그램이 보내는 알림", "OSC 9·777 알림을 받아요", switch(prefs.program, Change::Program(!prefs.program))))
        .row(Row::new(
            "쉬는 중인 칸 포함",
            "셸이나 쉬고 있는 에이전트가 보낸 알림도 받아요",
            switch(prefs.include_idle, Change::IncludeIdle(!prefs.include_idle)),
        ));

    let mut agents = Group::new(Some("에이전트 상태별"));
    for (status, label) in Status::AGENT {
        let state = prefs.status(status);
        let channels = [(Channel::Desktop, "알림"), (Channel::Badge, "배지"), (Channel::Sound, "소리")]
            .map(|(channel, name)| {
                let on = state.get(channel);
                Choice::new(name, on, SettingsAction::Notification(Change::State(status, channel, !on)))
            })
            .to_vec();
        agents.push(Row::new(label, "", Some(Control::Toggles(channels))));
    }

    Page { note: None, groups: vec![device, program, agents] }
}
