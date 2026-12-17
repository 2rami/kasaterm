use super::*;
use crate::macos_ui::settings::{Button, Control, Group, Page, Row};

/// 「피드백」의 AppKit 폼 — wgpu 쪽(`paint_feedback`)과 같은 글·스위치·단추다. 보낸 결과는 묶음 아래 글로 둔다.
pub(super) fn appkit_page(s: &Snapshot) -> Page {
    let body = Group::new(None).row(Row::new(
        "무엇이 불편했나요",
        "쓴 내용과 고른 진단 정보만 개발자 Discord로 보내요. 로그인하지 않아도 돼요.",
        Some(Control::Area { field: SettingsInput::FeedbackBody, value: s.feedback_body.clone(), lines: 6 }),
    ));
    let send = if s.feedback_sending {
        Button::new("보내는 중…", SettingsAction::SendFeedback).enabled(false)
    } else {
        Button::new("피드백 보내기", SettingsAction::SendFeedback).primary()
    };
    let mut delivery = Group::new(None)
        .row(Row::new(
            "앱 버전·운영체제·프로세서 정보 함께 보내기",
            s.feedback_diag_line.as_str(),
            Some(Control::Switch { on: s.feedback_diag, toggle: SettingsAction::ToggleFeedbackDiag }),
        ))
        .row(Row::new("", "", Some(Control::Buttons(vec![
            Button::new("저장 폴더 열기", SettingsAction::OpenFeedbackDir),
            send,
        ]))));
    if let Some((message, error)) = &s.feedback_delivery {
        delivery = if *error { delivery.footer_error(message) } else { delivery.footer(message) };
    }
    Page { note: None, groups: vec![body, delivery] }
}
