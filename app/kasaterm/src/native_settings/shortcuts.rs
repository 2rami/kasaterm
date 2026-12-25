//! 「단축키」 — 앱 동작 표(`app_actions`)를 갈래로 늘어놓고 키를 바꾼다.

use super::*;
use crate::app_actions::{self, ACTIONS, Group as Kind};

fn shown(id: &str) -> String {
    app_actions::chord(id).map(|chord| chord.label(cfg!(target_os = "macos"))).unwrap_or_default()
}

#[cfg(target_os = "macos")]
pub(super) fn appkit_page(_s: &Snapshot) -> crate::macos_ui::settings::Page {
    use crate::macos_ui::settings::{Button, Control, Group, Page, Row};
    let groups = Kind::ALL.iter().map(|(kind, title)| {
        ACTIONS.iter().filter(|action| action.group == *kind && action.listed()).fold(Group::new(Some(title)), |group, action| {
            let key = Control::Key { id: action.id, shown: shown(action.id) };
            let control = if app_actions::custom(action.id).is_some() {
                Control::Inline(vec![Control::Buttons(vec![Button::new("기본 키로", SettingsAction::Shortcut(action.id, None))]), key])
            } else {
                key
            };
            group.row(Row::new(action.label, "", Some(control)))
        })
    }).collect();
    Page { note: Some("키 칸을 누르고 새 키를 누르세요. ⌫ 는 키를 떼고 Esc 는 그만둬요".into()), groups }
}

pub(super) fn paint(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    plain_hint(g, x, y, w, "키 단추를 누르고 새 키를 누르세요. Backspace 는 키를 떼고 Esc 는 그만둬요");
    for (kind, title) in Kind::ALL {
        section_title(g, x, *y, title, "");
        *y += 54.0;
        for action in ACTIONS.iter().filter(|action| action.group == kind && action.listed()) {
            let label = crate::native_strings::text(action.label).into_owned();
            draw_text(g, x, *y + 14.0, &label, 13.0, theme::text(), false);
            let key = shown(action.id);
            let face = if s.recording_shortcut == Some(action.id) {
                "키를 누르세요"
            } else if key.is_empty() {
                "없음"
            } else {
                &key
            };
            let mut items = Vec::new();
            if app_actions::custom(action.id).is_some() {
                items.push(("기본 키로", Target::Setting(SettingsAction::Shortcut(action.id, None)), false));
            }
            items.push((face, Target::Setting(SettingsAction::RecordShortcut(action.id)), false));
            button_row(g, s, hits, (x + w * 0.4, *y + 5.0, w * 0.6, CTL_H), &items, crate::native_layout::Align::End);
            *y += CTL_H + 14.0;
        }
        *y += 12.0;
    }
}
