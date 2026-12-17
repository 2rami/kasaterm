use super::*;
use crate::app_general::{Change, Icon, LoginItem};

/// 맨 위 새 판 줄 — 앱 아이콘과 그 동그라미, 지금 판·마지막 확인, 단추가 한 줄이다. 오른쪽 아래 카드·하단바와 같은 말을 한다.
const UPDATE_ROW_H: f32 = 64.0;

pub(super) fn updates(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    use crate::update_card;
    let now = std::time::Instant::now();
    let content = update_card::settings_content(
        update_card::current().as_ref(), &update_card::Facts::here(), update_card::last_checked(), std::time::SystemTime::now(),
    );
    let rect = (x, *y, w, UPDATE_ROW_H);
    let pressed = update_card::with_morph("settings", |morph| {
        morph.update(Some(content), now);
        update_card::paint_row(g, rect, s.app_icon, morph, theme::settings_card(), s.cursor, CTL_H, now)
    });
    for (action, r) in pressed {
        register_clipped(g, hits, Target::Setting(SettingsAction::Update(action)), r, HitCursor::Pointer);
        g.hover_pointer |= contains(r, s.cursor);
    }
    if !card_row(rect) {
        g.rect(x, *y + UPDATE_ROW_H - 1.0, w, 1.0, theme::with_alpha(theme::border(), 45));
    }
    *y += UPDATE_ROW_H;
    let automatic = s.general_update.automatic;
    toggle_row_hint(
        g, s, hits, x, y, w, "업데이트 자동 받기", AUTOMATIC_UPDATE_HINT, automatic,
        SettingsAction::AppGeneral(Change::AutomaticDownload(!automatic)),
    );
    close_card(g);
}

/// 맥만 쉴 때 스스로 다시 켠다 — Windows MSI 는 관리자 확인(UAC)을 사람이 눌러야 끝난다(`update_card::RELAUNCHES_ON_ITS_OWN`).
const AUTOMATIC_UPDATE_HINT: &str = if crate::update_card::RELAUNCHES_ON_ITS_OWN {
    "한 시간마다 확인해 스스로 받고, 창이 안 보이고 끊길 일이 없을 때 다시 켜요"
} else {
    "한 시간마다 확인해 스스로 받아요. 다시 켜기와 관리자 확인은 직접 눌러요"
};

pub(super) fn startup(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    *y += 8.0;
    section_title(g, x, *y, "앱 시작", "");
    *y += 54.0;
    let login = s.login_item;
    if matches!(login, LoginItem::Unavailable) {
        flat_row(g, x, *y, w, "로그인할 때 열기", if cfg!(windows) {
            "Windows 설치판에서 시작 프로그램을 설정할 수 있어요"
        } else {
            "macOS 13 이상에서 서명된 앱으로 설정할 수 있어요"
        }, w);
        *y += ROW_H;
    } else {
        #[cfg(target_os = "macos")]
        let hint = if matches!(login, LoginItem::NeedsApproval) {
            "시스템 설정의 일반 › 로그인 항목 및 확장 프로그램에서 허용해 주세요"
        } else {
            ""
        };
        #[cfg(not(target_os = "macos"))]
        let hint = "";
        toggle_row_hint(
            g, s, hits, x, y, w, "로그인할 때 열기", hint, login.requested(),
            SettingsAction::AppGeneral(Change::LoginItem(!login.requested())),
        );
    }
    toggle_row_hint(
        g, s, hits, x, y, w, "켤 때 창 띄우기", "끄면 창 없이 시작해요. 앱 아이콘을 눌러 창을 열어요", s.show_window_on_launch,
        SettingsAction::AppGeneral(Change::ShowWindow(!s.show_window_on_launch)),
    );
}

pub(super) fn app_icon(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    *y += 8.0;
    section_title(g, x, *y, "앱 아이콘", "");
    *y += 54.0;
    #[cfg(target_os = "macos")]
    {
        use crate::app_general::IconLocation;
        let locations = IconLocation::ALL.map(|location| {
            (location.label(), location == s.app_icon_location, SettingsAction::AppGeneral(Change::IconLocation(location)))
        });
        choice_row(g, s, hits, x, y, w, "아이콘 표시 위치", &locations);
        *y += 8.0;
    }
    close_card(g);

    let gap = 8.0;
    let height = 96.0;
    let columns = if w < 336.0 { 2 } else { 4 };
    let width = ((w - gap * (columns - 1) as f32) / columns as f32).min(108.0);
    for (index, icon) in Icon::ALL.into_iter().enumerate() {
        let rect = (
            x + (index % columns) as f32 * (width + gap),
            *y + (index / columns) as f32 * (height + gap),
            width,
            height,
        );
        let selected = icon == s.app_icon;
        choice_card(g, s, hits, rect, selected, Target::Setting(SettingsAction::AppGeneral(Change::Icon(icon))));
        paint_icon_sample(g, icon, rect);
        let text_rect = (rect.0 + 5.0, rect.1 + 69.0, rect.2 - 10.0, 21.0);
        let label = fit(g, &crate::native_strings::text(icon.label()), text_rect.2, 11.0, selected);
        let metrics = g.chrome_text_metrics(&label, 11.0, selected);
        let (tx, ty) = metrics.centered_origin(text_rect, g.scale());
        draw_text(g, tx, ty, &label, 11.0, theme::text(), selected);
    }
    *y += Icon::ALL.len().div_ceil(columns) as f32 * (height + gap) - gap;
}

fn paint_icon_sample(g: &mut gpu::GpuRenderer, icon: Icon, rect: Rect) {
    let size = 54.0_f32.min(rect.2 - 10.0);
    icon.queue_image(g, rect.0 + (rect.2 - size) / 2.0, rect.1 + 10.0, size);
}
