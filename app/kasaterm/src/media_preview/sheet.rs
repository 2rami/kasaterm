//! 음성·영상 크게 보기 — 틀은 그림 창과 같은 `preview_frame::sheet`, 여기는 무대와 재생 조작 줄. 영상을 누르면
//! 재생·일시정지, 두 번 누르면 창 채우기.

use super::*;
use crate::inline_media::card::{badge, label, WHITE_INK};
use crate::preview_frame::sheet::{self as frame_sheet, BAR, TITLE};

impl Preview {
    /// 조작 단추·탐색 막대 밖의 누름.
    pub(super) fn press(&mut self, point: Point) -> Option<Action> {
        if contains(self.stage, point) {
            if self.clicks.double(point) {
                // 첫 누름이 바꾼 재생·일시정지를 되돌리고 창을 채운다.
                self.session.toggle();
                return Some(Action::Fill);
            }
            return Some(Action::Toggle);
        }
        self.outside = self.frame.outside(point);
        None
    }
}

/// 처음 열 크기와 최소 크기. 영상은 포스터 비율, 음성은 짧은 재생기.
fn sizes(size: Point, asset: Option<&cache::Asset>) -> (Point, Point) {
    if asset.is_some_and(|a| a.media.kind == "audio") {
        return ((560.0f32.min(size.0 * 0.9), TITLE + 120.0 + BAR), (380.0, TITLE + 96.0 + BAR));
    }
    let aspect = asset
        .and_then(|a| a.poster.as_ref())
        .map_or((16.0, 9.0), |p| (p.width.max(1) as f32, p.height.max(1) as f32));
    frame_sheet::sizes(size, aspect, None)
}

/// 작은 소리 막대 — 0~1 을 놓을 자리를 돌려준다.
fn slider(g: &mut gpu::GpuRenderer, area: Rect, value: f32, cursor: Point) -> Rect {
    let y = area.1 + area.3 / 2.0;
    let value = value.clamp(0.0, 1.0);
    g.round_rect_fill(area.0, y - 2.0, area.2, 4.0, 2.0, theme::border());
    g.round_rect_fill(area.0, y - 2.0, area.2 * value, 4.0, 2.0, theme::accent());
    g.round_rect_fill(area.0 + area.2 * value - 6.0, y - 6.0, 12.0, 12.0, 6.0, theme::text());
    g.hover_pointer |= contains(area, cursor);
    area
}

impl State {
    pub(super) fn paint_sheet(&mut self, g: &mut gpu::GpuRenderer, size: Point, cursor: Point) {
        let volume = self.volume.value();
        let Some(p) = self.preview.as_mut() else { return };
        let audio = p.session.asset.as_ref().is_some_and(|a| a.media.kind == "audio");
        let name = p.session.asset.as_ref().map_or("미디어", |a| a.media.name.as_str()).to_string();
        let chrome = p.frame.paint_sheet(g, size, sizes(size, p.session.asset.as_deref()), cursor, &name, !audio);
        p.actions.clear();
        p.actions.push((Action::Close, chrome.close));
        if let Some(fill) = chrome.fill {
            p.actions.push((Action::Fill, fill));
        }
        let (outer, stage, mid) = (chrome.outer, chrome.stage, chrome.mid);
        let control = |g: &mut gpu::GpuRenderer, r: Rect, icon: &str| {
            crate::native_controls::icon_button(g, r, cursor, icon, Default::default())
        };
        p.stage = stage;
        p.area = stage;
        let s = p.session.state();
        let playing = s.as_ref().is_some_and(|s| s.playing);
        let (failure, stream_error) = p.session.failure();
        if audio {
            g.rect(stage.0, stage.1, stage.2, stage.3, theme::lerp(theme::surface(), theme::bg(), 0.5));
            let d = 72.0f32.min(stage.3 - 16.0).max(0.0);
            let (cx, cy) = (stage.0 + stage.2 / 2.0, stage.1 + stage.3 / 2.0);
            g.round_rect_fill(cx - d / 2.0, cy - d / 2.0, d, d, d / 2.0, theme::with_alpha(theme::accent(), 46));
            g.queue_icon("audio-lines", cx - d * 0.22, cy - d * 0.22, d * 0.44, theme::accent());
        } else {
            let key = p.session.key();
            p.session.upload_frame(g);
            if !g.has_image(&key) {
                if let Some(poster) = p.session.asset.as_ref().and_then(|a| a.poster.as_ref()) {
                    g.upload_image(&key, &poster.rgba, poster.width, poster.height);
                }
            }
            if g.has_image(&key) {
                g.queue_image_contain(&key, stage.0, stage.1, stage.2, stage.3);
            }
            if !playing && failure.is_none() {
                badge(g, stage, 64.0);
            }
        }
        let (cx, cy) = (stage.0 + stage.2 / 2.0, stage.1 + stage.3 / 2.0);
        if let Some(error) = failure.as_deref() {
            let tw = g.measure_chrome_text(error, 13.0, false).min(stage.2 - 32.0);
            label(g, (cx - tw / 2.0, cy - 30.0, tw, 18.0), error, 13.0, if audio { theme::text() } else { WHITE_INK }, false);
            let bw = crate::native_controls::button_width(g, "다시 시도", 32.0, false);
            let retry = crate::native_controls::text_button(g, (cx - bw / 2.0, cy - 2.0, bw, 32.0), cursor, "다시 시도", Default::default());
            p.actions.push((Action::Retry, retry));
        } else if let Some(note) = s.as_ref().filter(|s| s.buffering).map(|_| stream_error.unwrap_or_else(|| "준비 중…".into())) {
            let tw = g.measure_chrome_text(&note, 12.0, false) + 20.0;
            g.round_rect_fill(cx - tw / 2.0, stage.1 + 12.0, tw, 24.0, 12.0, [0, 0, 0, 150]);
            label(g, (cx - tw / 2.0 + 10.0, stage.1 + 16.0, tw, 16.0), &note, 12.0, WHITE_INK, false);
        }
        // 아래 줄: 재생 · 지금 시각 · 탐색 막대 · 길이 · 소리.
        let toggle = (outer.0 + 14.0, mid - 18.0, 36.0, 36.0);
        let enabled = p.session.player.is_some();
        let hover = enabled && contains(toggle, cursor);
        let fill = if hover { theme::lerp(theme::accent(), WHITE_INK, 0.15) } else { theme::accent() };
        g.round_rect_fill(toggle.0, toggle.1, 36.0, 36.0, 18.0, if enabled { fill } else { theme::with_alpha(fill, 110) });
        let ink = crate::native_controls::button_ink(theme::accent(), theme::bg());
        g.queue_icon(if playing { "pause-fill" } else { "play-fill" }, toggle.0 + 10.0 + if playing { 0.0 } else { 1.0 }, toggle.1 + 10.0, 16.0, ink);
        g.hover_pointer |= hover;
        if enabled {
            use crate::{icon_tooltip::Tip, shortcuts::Shortcut};
            g.icon_tip(toggle, Tip::shortcut(if playing { "일시정지" } else { "재생" }, Shortcut::Named(Shortcut::PLAY_PAUSE)));
            p.actions.insert(0, (Action::Toggle, toggle));
        }
        let vol = (outer.0 + outer.2 - 16.0 - 72.0, mid - 12.0, 72.0, 24.0);
        p.volume_track = slider(g, vol, volume, cursor);
        let mute = control(g, (vol.0 - 40.0, mid - 16.0, 32.0, 32.0), if volume == 0.0 { "volume-x" } else { "volume-2" });
        g.icon_tip(mute, crate::icon_tooltip::Tip::name(if volume == 0.0 { "소리 켜기 (M)" } else { "음소거 (M)" }));
        p.actions.push((Action::Mute, mute));
        let position = s.as_ref().map_or(0.0, |s| s.position);
        let duration = s.as_ref().and_then(|s| s.duration).or_else(|| {
            p.session.asset.as_ref().and_then(|a| a.media.duration_ms).map(|ms| ms as f64 / 1000.0)
        });
        let now = inline_media::time(position);
        let total = duration.map(inline_media::time).unwrap_or_else(|| "—".into());
        let left_x = toggle.0 + 36.0 + 12.0;
        let now_w = g.measure_chrome_text(&now, 12.0, false).max(28.0);
        let dim = gpu::DrawOpts { font_size: 12.0, color: theme::text_dim(), bold: false, italic: false };
        g.centered_chrome_text((left_x, mid - 16.0, now_w, 32.0), &now, dim);
        let total_w = g.measure_chrome_text(&total, 12.0, false).max(28.0);
        let total_x = mute.0 - 10.0 - total_w;
        g.centered_chrome_text((total_x, mid - 16.0, total_w, 32.0), &total, dim);
        let track = (left_x + now_w + 12.0, mid - 2.0, (total_x - 12.0 - left_x - now_w - 12.0).max(0.0), 4.0);
        p.seek = (track.0, mid - 12.0, track.2, 24.0);
        g.round_rect_fill(track.0, track.1, track.2, 4.0, 2.0, theme::border());
        let fraction = duration.filter(|d| *d > 0.0).map_or(0.0, |d| (position / d).clamp(0.0, 1.0) as f32);
        g.round_rect_fill(track.0, track.1, track.2 * fraction, 4.0, 2.0, theme::accent());
        let over = contains(p.seek, cursor);
        if over || p.dragging {
            g.round_rect_fill(track.0 + track.2 * fraction - 6.0, mid - 6.0, 12.0, 12.0, 6.0, theme::text());
            g.hover_pointer = true;
        }
        if let (true, Some(d)) = (over && !p.dragging, duration.filter(|d| *d > 0.0)) {
            let at = ((cursor.0 - track.0) / track.2.max(1.0)).clamp(0.0, 1.0);
            let text = inline_media::time(d * at as f64);
            let tw = g.measure_chrome_text(&text, 11.0, true) + 12.0;
            let x = (cursor.0 - tw / 2.0).clamp(outer.0 + 4.0, outer.0 + outer.2 - tw - 4.0);
            g.round_rect_fill(x, mid - 34.0, tw, 20.0, 6.0, [0, 0, 0, 190]);
            label(g, (x + 6.0, mid - 31.0, tw, 16.0), &text, 11.0, WHITE_INK, true);
        }
        let focus = p.focus_visible.then(|| p.actions.get(p.focus.min(p.actions.len().saturating_sub(1))).map(|(_, r)| *r)).flatten();
        p.frame.finish_sheet(g, &chrome, cursor, focus);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(kind: &str, poster: Option<(u32, u32)>) -> cache::Asset {
        let media = serde_json::from_value(serde_json::json!({
            "version": 1, "id": "0123456789abcdef", "kind": kind, "name": "clip", "mime": "video/mp4",
            "size": 1, "sha256": "", "duration_ms": 12000, "width": null, "height": null, "poster": poster.is_some(),
        }))
        .unwrap();
        cache::Asset { media, poster: poster.map(|(width, height)| cache::Poster { rgba: Vec::new(), width, height }) }
    }

    #[test]
    fn audio_opens_as_a_short_player() {
        let (open, minimum) = sizes((1100.0, 900.0), Some(&asset("audio", None)));
        assert_eq!(open, (560.0, TITLE + 120.0 + BAR));
        assert!(minimum.0 < open.0 && minimum.1 < open.1);
    }
}
