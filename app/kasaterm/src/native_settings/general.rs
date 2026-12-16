use super::*;
use crate::app_general::{Change, Icon, LoginItem};
use crate::version::Channel;

pub(super) fn updates(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    version_row(g, s, hits, x, y, w);
    let settings = s.general_update;
    let selected = settings.policy.channel;
    if settings.launcher.is_some() {
        flat_row(g, x, *y, w, "업데이트 채널", &crate::native_strings::text(selected.label()), w);
        *y += ROW_H;
    } else {
        let channels = [Channel::Stable, Channel::Preview].map(|channel| {
            (channel.label(), channel == selected, SettingsAction::AppGeneral(Change::Channel(channel)))
        });
        seg_row(g, s, hits, x, y, w, "업데이트 채널", &channels);
    }
    if selected == Channel::Preview {
        toggle_row(
            g, s, hits, x, y, w, "업데이트 자동 받기", settings.policy.automatic,
            SettingsAction::AppGeneral(Change::AutomaticDownload(!settings.policy.automatic)),
        );
    } else {
        flat_row(g, x, *y, w, "업데이트 자동 받기", "미리보기 채널에서만 켤 수 있어요", w);
        *y += ROW_H;
    }
    close_card(g);
    plain_hint(g, x, y, w, if settings.launcher.is_some() {
        "업데이트 채널은 카사런처에서 바꿔요. 자동 받기는 앱을 다시 열면 적용돼요."
    } else {
        "업데이트 채널과 자동 받기는 앱을 다시 열면 적용돼요."
    });
}

pub(super) fn startup(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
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
    let accent = theme::accent();
    let key = if icon == Icon::Accent {
        format!("app-icon-accent:{:02x}{:02x}{:02x}", accent[0], accent[1], accent[2])
    } else {
        format!("app-icon:{}", icon.key())
    };
    if !g.has_image(&key) {
        if icon == Icon::Accent {
            g.drop_images_with_prefix("app-icon-accent:");
        }
        let pixels = icon.pixels(accent);
        g.upload_image(&key, pixels.as_raw(), pixels.width(), pixels.height());
    }
    let size = 54.0_f32.min(rect.2 - 10.0);
    g.queue_image_above(&key, rect.0 + (rect.2 - size) / 2.0, rect.1 + 10.0, size, size);
}
