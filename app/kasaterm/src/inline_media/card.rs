//! 결과 카드의 모양 — 둥근 카드에 머리카락 테, 위는 어두운 무대에 얹은 포스터(가운데 재생 배지·길이 알약),
//! 아래는 이름 줄과 단추. 음성은 포스터 없이 강조색 둥근 재생 단추 한 줄이다.

use super::{size_text, time, web_host, CardKind, Control, Live, Rect, BUTTON, GAP, TEXT_MIN};
use crate::{gpu, theme};
use kasa_gridview::images::InlineSlot;

pub(crate) const RADIUS: f32 = 10.0;
/// 영상 포스터 뒤 무대 — 비율이 달라 남는 자리가 카드 바탕에 떠 보이지 않고 액자처럼 읽힌다.
const STAGE: [u8; 4] = [10, 11, 13, 255];
/// 그림·영상 위에 얹는 글과 단추 그림의 색 — 팔레트와 무관하게 검은 반투명 바탕 위에 선다.
pub(crate) const WHITE_INK: [u8; 4] = [255, 255, 255, 255];
/// 이름 줄 높이 — 눈 단추 자리(`card_eye::eye`)도 같은 값을 쓴다.
pub(crate) const FOOTER: f32 = 52.0;

fn contains(r: Rect, p: (f32, f32)) -> bool {
    r.2 > 0.0 && r.3 > 0.0 && p.0 >= r.0 && p.1 >= r.1 && p.0 < r.0 + r.2 && p.1 < r.1 + r.3
}

pub(crate) fn label(g: &mut gpu::GpuRenderer, r: Rect, text: &str, size: f32, color: [u8; 4], bold: bool) {
    let safe: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    g.draw_text_clipped(r.0, r.1, &safe, gpu::DrawOpts { font_size: size, color, bold, italic: false }, r.0, r.0 + r.2);
}

/// 둥근 바탕 + 머리카락 테.
fn shell(g: &mut gpu::GpuRenderer, r: Rect, fill: [u8; 4]) {
    g.round_rect_fill(r.0, r.1, r.2, r.3, RADIUS, fill);
    g.round_rect_stroke(r.0, r.1, r.2, r.3, RADIUS, 1.0, theme::with_alpha(theme::edge_on(fill), 60));
}

/// 그림 위에 뜨는 동그란 유리 단추 — 검정 반투명 바탕에 흰 그림. 어떤 그림 위에서도 보인다.
fn glass_button(g: &mut gpu::GpuRenderer, r: Rect, cursor: (f32, f32), icon: &str) -> Rect {
    let hover = contains(r, cursor);
    g.round_rect_fill(r.0, r.1, r.2, r.3, r.2.min(r.3) / 2.0, [0, 0, 0, if hover { 170 } else { 115 }]);
    g.queue_icon(icon, r.0 + (r.2 - 16.0) / 2.0, r.1 + (r.3 - 16.0) / 2.0, 16.0, WHITE_INK);
    g.hover_pointer |= hover;
    g.note_control(r, hover, true);
    r
}

/// 오른쪽 아래 끝이 (`right`, `bottom`)인 작은 알약 글.
fn pill(g: &mut gpu::GpuRenderer, right: f32, bottom: f32, text: &str) {
    let w = g.measure_chrome_text(text, 11.0, true) + 12.0;
    g.round_rect_fill(right - w, bottom - 18.0, w, 18.0, 5.0, [0, 0, 0, 150]);
    label(g, (right - w + 6.0, bottom - 16.0, w, 16.0), text, 11.0, WHITE_INK, true);
}

/// 가운데 재생 배지 — 무대가 배지보다 작으면 그리지 않는다.
pub(crate) fn badge(g: &mut gpu::GpuRenderer, area: Rect, d: f32) {
    if area.2 < d + 8.0 || area.3 < d + 8.0 {
        return;
    }
    let (cx, cy) = (area.0 + area.2 / 2.0, area.1 + area.3 / 2.0);
    g.round_rect_fill(cx - d / 2.0, cy - d / 2.0, d, d, d / 2.0, [0, 0, 0, 140]);
    let icon = (d * 0.42).round();
    g.queue_icon("play-fill", cx - icon / 2.0 + icon * 0.08, cy - icon / 2.0, icon, WHITE_INK);
}

pub(crate) fn kind_icon(card: CardKind) -> &'static str {
    match card {
        CardKind::Audio => "audio-lines",
        CardKind::Video => "film",
        CardKind::Pdf => "file-text",
        CardKind::Web => "globe",
        CardKind::File => "file",
    }
}

/// 종류 아이콘 칸 — 가린 띠와 PDF·웹·파일 카드의 이름 줄 왼쪽.
fn kind_tile(g: &mut gpu::GpuRenderer, x: f32, mid: f32, icon: &str) -> Rect {
    let r = (x, mid - 14.0, 28.0, 28.0);
    g.round_rect_fill(r.0, r.1, r.2, r.3, 7.0, theme::surface_hover());
    g.queue_icon(icon, r.0 + 6.0, r.1 + 6.0, 16.0, theme::text_dim());
    r
}

/// 가린 카드의 머리 띠. 오른쪽 44px 는 눈 단추 자리다.
pub(crate) fn bar(g: &mut gpu::GpuRenderer, b: Rect, icon: &str, name: &str, detail: &str) {
    shell(g, b, theme::surface());
    kind_tile(g, b.0 + 8.0, b.1 + b.3 / 2.0, icon);
    let text_w = (b.2 - 44.0 - 44.0).max(0.0);
    if detail.is_empty() {
        label(g, (b.0 + 44.0, b.1 + (b.3 - 18.0) / 2.0 + 1.0, text_w, 18.0), name, 13.0, theme::text(), true);
    } else {
        label(g, (b.0 + 44.0, b.1 + 5.0, text_w, 18.0), name, 13.0, theme::text(), true);
        label(g, (b.0 + 44.0, b.1 + 24.0, text_w, 16.0), detail, 11.0, theme::text_dim(), false);
    }
}

/// 보이는 카드의 눈 단추 — 그림·포스터 위면 유리, 이름 줄 위면 테 없는 단추.
pub(crate) fn eye(g: &mut gpu::GpuRenderer, e: Rect, cursor: (f32, f32), icon: &str, over_art: bool) -> Rect {
    if over_art {
        glass_button(g, e, cursor, icon)
    } else {
        crate::native_controls::icon_button(g, e, cursor, icon, Default::default())
    }
}

pub(crate) struct Painted {
    pub controls: Vec<(Control, Rect)>,
    pub track: Rect,
    pub volume_track: Rect,
}

pub(crate) struct Input<'a> {
    pub slot: &'a InlineSlot,
    pub asset: Option<&'a super::cache::Asset>,
    pub failed: bool,
    pub live: Option<&'a Live<'a>>,
    pub volume: f32,
    pub volume_open: bool,
    pub saving: bool,
    pub cursor: (f32, f32),
}

/// 보이는 카드. 이름 줄 왼쪽은 음성·영상이면 재생 단추, 아니면 종류 아이콘 칸이고, 오른쪽에 저장·크게 보기·소리.
pub(crate) fn paint_shown(g: &mut gpu::GpuRenderer, input: Input) -> Painted {
    let Input { slot, asset, failed, live, volume, volume_open, saving, cursor } = input;
    let (x, y, w, h) = slot.rect;
    let card = asset.map_or(CardKind::Audio, |a| CardKind::of(&a.media.kind));
    let art = h > 100.0;
    shell(g, slot.rect, theme::surface());
    let line_y = (y + h - FOOTER).max(y + 8.0);
    let stage = (x + 6.0, y + 6.0, (w - 12.0).max(0.0), (line_y - 4.0 - y - 6.0).max(0.0));
    let playing = live.is_some_and(|l| l.playing);
    if art {
        let fill = if card == CardKind::Video { STAGE } else { theme::lerp(theme::surface(), theme::bg(), 0.5) };
        g.round_rect_fill(stage.0, stage.1, stage.2, stage.3, 6.0, fill);
        match live.and_then(|l| l.frame).filter(|k| g.has_image(k)) {
            Some(key) => g.queue_image_contain(key, stage.0, stage.1, stage.2, stage.3),
            None => {
                if let Some(p) = asset.and_then(|a| a.poster.as_ref()) {
                    if !g.has_image(&slot.key) {
                        g.upload_image(&slot.key, &p.rgba, p.width, p.height);
                    }
                    g.queue_image_contain(&slot.key, stage.0, stage.1, stage.2, stage.3);
                }
            }
        }
        let corner = (stage.0 + stage.2 - 8.0, stage.1 + stage.3 - 8.0);
        match card {
            CardKind::Video if !playing => {
                badge(g, stage, 46.0);
                if live.is_none() {
                    if let Some(ms) = asset.and_then(|a| a.media.duration_ms) {
                        pill(g, corner.0, corner.1, &time(ms as f64 / 1000.0));
                    }
                }
            }
            CardKind::Pdf => {
                if let Some(pages) = asset.and_then(|a| a.media.pages) {
                    pill(g, corner.0, corner.1, &format!("{pages}쪽"));
                }
            }
            _ => {}
        }
    }
    let ready = asset.is_some();
    let mut controls = Vec::new();
    let row_mid = line_y + 20.0;
    let text_x;
    if card.playable() {
        let d = 36.0;
        let r = (x + 10.0, row_mid - d / 2.0, d, d);
        let hover = contains(r, cursor);
        let fill = if hover { theme::lerp(theme::accent(), WHITE_INK, 0.15) } else { theme::accent() };
        g.round_rect_fill(r.0, r.1, r.2, r.3, d / 2.0, fill);
        let ink = crate::native_controls::button_ink(theme::accent(), theme::bg());
        let icon = if playing { "pause-fill" } else { "play-fill" };
        g.queue_icon(icon, r.0 + (d - 16.0) / 2.0 + if playing { 0.0 } else { 1.0 }, r.1 + (d - 16.0) / 2.0, 16.0, ink);
        g.hover_pointer |= hover;
        g.icon_tip(r, crate::icon_tooltip::Tip::name(if playing { "일시정지" } else { "재생" }));
        controls.push((Control::Toggle, r));
        text_x = x + 56.0;
    } else {
        let r = kind_tile(g, x + 12.0, row_mid, kind_icon(card));
        if matches!(card, CardKind::Pdf | CardKind::Web) {
            g.icon_tip(r, crate::icon_tooltip::Tip::name(if card == CardKind::Pdf { "PDF 열기" } else { "웹 페이지 열기" }));
            controls.push((Control::Toggle, r));
        }
        text_x = x + 52.0;
    }
    // 포스터 없는 낮은 카드는 눈 단추가 이름 줄 오른쪽 끝에 앉는다(`card_eye::eye`) — 그 자리를 비운다.
    let eye_room = if art { 0.0 } else { 36.0 };
    let mut right = x + w - 12.0 - eye_room;
    let capacity = ((w - 12.0 - eye_room - 52.0 - TEXT_MIN) / (BUTTON + GAP)).floor().clamp(0.0, 3.0) as usize;
    let mut wanted = Vec::new();
    if card != CardKind::Web && (capacity >= 2 || (!card.playable() && capacity >= 1)) {
        wanted.push((Control::Save, "download", ready && !saving));
    }
    if card == CardKind::Pdf && capacity >= 2 {
        wanted.push((Control::Expand, "maximize", ready));
    }
    if card.playable() {
        if capacity >= 3 {
            wanted.push((Control::Expand, "maximize", true));
        }
        wanted.push((Control::Mute, if volume == 0.0 { "volume-x" } else { "volume-2" }, true));
    }
    for (control, icon, enabled) in wanted {
        if right - BUTTON - GAP < text_x + TEXT_MIN {
            break;
        }
        let style = crate::native_controls::Style { enabled, ..Default::default() };
        let r = crate::native_controls::icon_button(g, (right - BUTTON, row_mid - BUTTON / 2.0, BUTTON, BUTTON), cursor, icon, style);
        if enabled {
            let name = match control {
                Control::Save => "저장",
                Control::Expand => "크게 보기",
                Control::Mute if volume == 0.0 => "소리 켜기",
                Control::Mute => "음소거",
                _ => unreachable!("only the right-side card buttons register here"),
            };
            g.icon_tip(r, crate::icon_tooltip::Tip::name(name));
            controls.push((control, r));
        }
        right -= BUTTON + GAP;
    }
    let mut text_w = (right - text_x).max(0.0);
    let mut volume_track = (0.0, 0.0, 0.0, 0.0);
    if let Some(&(_, mute)) = controls.iter().find(|(c, _)| *c == Control::Mute) {
        if contains(mute, cursor) || volume_open {
            let left = (mute.0 - 168.0).max(text_x);
            let area = (left, row_mid - 12.0, (mute.0 - 8.0 - left).max(0.0), 24.0);
            if area.2 >= 64.0 {
                g.round_rect_fill(area.0 - 4.0, row_mid - 16.0, area.2 + 8.0, 32.0, 16.0, theme::surface_hover());
                volume_track = super::paint_volume_track(g, area, volume, cursor);
                text_w = (left - text_x - 8.0).max(0.0);
            }
        }
    }
    if volume_track.2 > 0.0 {
        controls.push((Control::Volume, volume_track));
    }
    let (name, detail) = match asset {
        Some(asset) if !card.playable() => {
            let busy = if saving { " · 저장하는 중…" } else { "" };
            let detail = match (card, asset.media.pages, asset.media.url.as_deref()) {
                (CardKind::Pdf, Some(pages), _) => format!("PDF · {pages}쪽 · {}{busy}", size_text(asset.media.size)),
                (CardKind::Web, _, Some(url)) => web_host(url),
                _ => format!("파일 · {}{busy}", size_text(asset.media.size)),
            };
            (asset.media.name.clone(), detail)
        }
        Some(asset) => {
            let detail = match live {
                Some(l) => format!(
                    "{} / {}{}",
                    time(l.position),
                    l.duration.map(time).unwrap_or_else(|| "—".into()),
                    l.note.as_deref().map(|n| format!(" · {n}")).unwrap_or_default()
                ),
                None => format!(
                    "{}{}{}",
                    if asset.media.kind == "video" { "영상" } else { "음성" },
                    asset.media.duration_ms.map(|ms| format!(" · {}", time(ms as f64 / 1000.0))).unwrap_or_default(),
                    if saving { " · 저장하는 중…" } else { "" }
                ),
            };
            (asset.media.name.clone(), detail)
        }
        None if failed => ("미디어를 불러오지 못했어요".into(), "눌러 다시 받기".into()),
        None => ("미디어 불러오는 중…".into(), String::new()),
    };
    label(g, (text_x, row_mid - 18.0, text_w, 18.0), &name, 13.0, theme::text(), true);
    label(g, (text_x, row_mid + 2.0, text_w, 16.0), &detail, 11.0, theme::text_dim(), false);
    let mut track = (0.0, 0.0, 0.0, 0.0);
    if let Some(d) = live.and_then(|l| l.duration.filter(|d| *d > 0.0).map(|d| (l.position, d))) {
        let (position, d) = d;
        // 영상은 무대 아랫변 안쪽, 음성은 카드 아랫변을 따라 이름 줄 폭만큼.
        let (tx, ty, tw) = if art {
            (stage.0 + 10.0, stage.1 + stage.3 - 12.0, (stage.2 - 20.0).max(0.0))
        } else {
            (text_x, y + h - 9.0, (x + w - 12.0 - text_x).max(0.0))
        };
        track = (tx, ty, tw, 3.0);
        g.round_rect_fill(tx, ty, tw, 3.0, 1.5, if art { theme::with_alpha(WHITE_INK, 90) } else { theme::border() });
        let at = tw * (position / d).clamp(0.0, 1.0) as f32;
        g.round_rect_fill(tx, ty, at, 3.0, 1.5, theme::accent());
        let hit = (tx, ty - 6.0, tw, 15.0);
        if contains(hit, cursor) {
            g.round_rect_fill(tx + at - 5.0, ty - 3.5, 10.0, 10.0, 5.0, WHITE_INK);
        }
        controls.push((Control::Seek, hit));
    }
    Painted { controls, track, volume_track }
}
