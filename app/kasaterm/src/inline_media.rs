use crate::{gpu, theme, GridCell, UserEvent};
use kasa_gridview::images::{InlineFit, InlineSlot};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use winit::event_loop::EventLoopProxy;
pub(crate) mod cache;
pub(crate) mod card;
mod web;

pub(crate) type Rect = (f32, f32, f32, f32);
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) struct Reference {
    pub id: String,
    pub source: Option<String>,
}
impl Reference {
    pub fn key(&self) -> String {
        format!(
            "media:{:x}:{}",
            Sha256::digest(self.source.as_deref().unwrap_or("local").as_bytes()),
            self.id
        )
    }
    pub fn from_slot(slot: &InlineSlot) -> Option<Self> {
        slot.key
            .starts_with("media:")
            .then(|| serde_json::from_str(&slot.path).ok())
            .flatten()
    }
}
pub(crate) fn display_block(id: &str, video: bool) -> String {
    let count = if video { 12 } else { 4 };
    let mut out = String::from("```text\n");
    for row in 0..count {
        out.push_str(&format!("[[km:{id}:{row:02}/{count:02}]]\n"));
    }
    out.push_str("```\n");
    out
}
pub(crate) fn run(args: &[std::ffi::OsString]) -> anyhow::Result<bool> {
    if args.first().is_none_or(|a| a != "--inline-media") {
        return Ok(false);
    }
    let block = args.get(1).is_some_and(|a| a == "--block");
    anyhow::ensure!(
        args.len() == if block { 3 } else { 2 },
        "usage: mediaopen [--block] FILE|URL"
    );
    let arg = &args[if block { 2 } else { 1 }];
    let media = match arg.to_str().filter(|a| a.starts_with("http://") || a.starts_with("https://")) {
        Some(url) => web::register(url)?,
        None => register_file(std::path::Path::new(arg))?,
    };
    use std::io::Write;
    std::io::stdout()
        .lock()
        .write_all(display_block(&media.id, media.kind != "audio" && (media.kind != "web" || media.poster)).as_bytes())?;
    Ok(true)
}

/// 이 기기 파일을 카드처럼 등록하고 받아 둔다 — 칸의 링크로 연 음성·영상·PDF 를 카드의 미리보기로 열 때.
pub(crate) fn register_local(path: &std::path::Path) -> anyhow::Result<(Reference, CardKind)> {
    let media = register_file(path)?;
    let reference = Reference { id: media.id.clone(), source: None };
    cache::load_now(&reference)?;
    Ok((reference, CardKind::of(&media.kind)))
}

fn register_file(path: &std::path::Path) -> anyhow::Result<kasa_socket::inline_media::Media> {
    // PDF 는 재생기가 아니라 쪽 그리기로 잰다 — 첫 쪽이 카드 그림이다.
    let probe = if kasa_http::pdf::is_pdf(path) {
        let pdf = kasa_http::pdf::probe(path)?;
        kasa_socket::inline_media::Probe {
            duration_ms: None,
            width: Some(pdf.width),
            height: Some(pdf.height),
            poster: Some(pdf.poster),
            pages: Some(pdf.pages),
        }
    } else {
        let probe = crate::media_player::probe(path).map_err(anyhow::Error::msg)?;
        kasa_socket::inline_media::Probe {
            duration_ms: probe.duration_ms,
            width: probe.width,
            height: probe.height,
            poster: probe.poster,
            pages: None,
        }
    };
    Ok(kasa_socket::inline_media::register(path, probe)?)
}
pub(crate) fn compose(
    rows: &mut [Vec<GridCell>],
    origin: (f32, f32),
    cell: (f32, f32),
    cols: usize,
    source: Option<&str>,
    proxy: &EventLoopProxy<UserEvent>,
) -> Vec<InlineSlot> {
    let stripes = crate::inline_result::stripes_for(rows, "[[km:");
    let mut slots = Vec::new();
    let mut i = 0;
    while let Some(first) = stripes.get(i) {
        let mut end = i + 1;
        while let Some(next) = stripes.get(end) {
            let prev = &stripes[end - 1];
            if next.id != first.id
                || next.total != first.total
                || next.col != first.col
                || next.index != prev.index + 1
                || next.row != prev.row + 1
            {
                break;
            }
            end += 1;
        }
        let reference = Reference {
            id: first.id.clone(),
            source: source.map(str::to_owned),
        };
        cache::request(&reference, proxy, false);
        let width = (cols.saturating_sub(first.col) as f32 * cell.0).min(560.0);
        let x = origin.0 + first.col as f32 * cell.0;
        let y = origin.1 + (first.row as f32 - first.index as f32) * cell.1;
        slots.push(InlineSlot {
            key: reference.key(),
            path: serde_json::to_string(&reference).unwrap(),
            rect: (x, y, width, first.total as f32 * cell.1),
            clip: (
                x,
                origin.1 + first.row as f32 * cell.1,
                width,
                (end - i) as f32 * cell.1,
            ),
            fit: InlineFit::Contain,
            below: false,
            previewable: false,
        });
        for stripe in &stripes[i..end] {
            for c in &mut rows[stripe.row][stripe.col..] {
                if !matches!(c.ch, '│' | '┃') {
                    *c = GridCell::blank();
                }
            }
        }
        i = end;
    }
    slots
}
pub(crate) fn fit_content(slots: &mut [InlineSlot], right: f32) {
    for slot in slots {
        // 대화 줄 바깥의 스크롤바는 그리는 폭과 클릭 폭 모두에서 비워 둔다.
        slot.rect.2 = slot.rect.2.min((right - slot.rect.0).max(0.0));
        slot.clip.2 = slot.clip.2.min((right - slot.clip.0).max(0.0));
    }
}

pub(crate) fn intersection(a: Rect, b: Rect) -> Rect {
    let x = a.0.max(b.0);
    let y = a.1.max(b.1);
    (
        x,
        y,
        (a.0 + a.2 - x).min(b.0 + b.2 - x).max(0.0),
        (a.1 + a.3 - y).min(b.1 + b.3 - y).max(0.0),
    )
}
/// 카드가 무엇으로 서는가. 등록부의 `kind` 는 열린 낱말이라 이 버전이 모르는 종류(새 버전이 들인 것)는 파일 카드다 —
/// 이름·크기·저장만 있고 누르면 아무것도 틀지 않는다. 종류를 들일 때는 여기에 더하고 그리기·누르기만 고친다.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum CardKind {
    Audio,
    Video,
    /// 첫 쪽이 카드 그림이고, 누르면 쪽 넘김 미리보기(`image_preview::open_document`).
    Pdf,
    /// 쪽 제목·대표 그림. 누르면 링크를 누른 것과 같은 길로 연다(`open_url_for_pane`).
    Web,
    File,
}

impl CardKind {
    pub(crate) fn of(kind: &str) -> Self {
        match kind {
            "audio" => Self::Audio,
            "video" => Self::Video,
            "pdf" => Self::Pdf,
            "web" => Self::Web,
            _ => Self::File,
        }
    }

    pub(crate) fn playable(self) -> bool {
        matches!(self, Self::Audio | Self::Video)
    }
}

/// 가린 카드 띠의 둘째 줄.
fn summary(media: &kasa_socket::inline_media::Media) -> String {
    let duration = media.duration_ms.map(|ms| format!(" · {}", time(ms as f64 / 1000.0))).unwrap_or_default();
    match CardKind::of(&media.kind) {
        CardKind::Audio => format!("음성{duration}"),
        CardKind::Video => format!("영상{duration}"),
        CardKind::Pdf => format!("PDF · {}쪽", media.pages.unwrap_or(0)),
        CardKind::Web => format!("웹 · {}", media.url.as_deref().map(web_host).unwrap_or_default()),
        CardKind::File => format!("파일 · {}", size_text(media.size)),
    }
}

/// 받아 둔 카드 정보로 본 종류. 아직 못 받았으면 `None`.
pub(crate) fn card_kind(reference: &Reference) -> Option<CardKind> {
    match cache::get(reference) {
        Ok(Some(asset)) => Some(CardKind::of(&asset.media.kind)),
        _ => None,
    }
}

/// PDF 카드의 `n`(1부터) 쪽 PNG. 다른 기기 카드는 그 기기가 그린 쪽을 받는다 — 이 기기는 원본을 받지 않는다.
pub(crate) fn pdf_page(reference: &Reference, n: u32) -> anyhow::Result<Vec<u8>> {
    match &reference.source {
        Some(base) => kasa_remote::remote::remote_get_bytes_bounded(
            base,
            &format!("/term/inline-media/page?id={}&n={n}", reference.id),
            kasa_socket::inline_media::MAX_POSTER_BYTES,
        ),
        None => Ok(kasa_http::pdf::registered_page(&kasa_socket::inline_media::store(), &reference.id, n, kasa_http::pdf::EDGE)?),
    }
}

/// 이 카드가 지금 아는 종류로 틀 수 있나. 정보를 아직 못 받았으면 참 — 누름은 재생기가 받아 기다린다.
pub(crate) fn playable(reference: &Reference) -> bool {
    !matches!(cache::get(reference), Ok(Some(asset)) if !CardKind::of(&asset.media.kind).playable())
}

/// 카드 둘째 줄의 주소 — 스킴을 떼고 호스트·경로 앞부분만.
pub(crate) fn web_host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.trim_end_matches('/').chars().take(80).collect()
}

/// 웹 카드가 열 주소. 받아 둔 정보가 아직 없거나 모양이 어긋나면 `None`.
pub(crate) fn web_url(reference: &Reference) -> Option<String> {
    match cache::get(reference) {
        Ok(Some(asset)) if asset.media.kind == "web" => {
            asset.media.url.clone().filter(|u| kasa_socket::inline_media::valid_web_url(u))
        }
        _ => None,
    }
}

pub(crate) fn size_text(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    match mb {
        _ if mb < 1.0 => format!("{}KB", bytes.div_ceil(1024)),
        _ if mb < 10.0 => format!("{mb:.1}MB"),
        _ if mb < 1024.0 => format!("{mb:.0}MB"),
        _ => format!("{:.1}GB", mb / 1024.0),
    }
}

pub(crate) fn time(seconds: f64) -> String {
    let s = if seconds.is_finite() {
        seconds.max(0.0) as u64
    } else {
        0
    };
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
/// 카드 안에서 도는 재생 하나의 지금 모습 — 재생기는 `media_preview` 가 쥐고, 여기는 그리기만 한다.
pub(crate) struct Live<'a> {
    pub reference: &'a Reference,
    /// 영상 프레임 텍스처. 첫 프레임 전이면 포스터를 그대로 둔다.
    pub frame: Option<&'a str>,
    pub playing: bool,
    pub position: f64,
    pub duration: Option<f64>,
    /// 준비 중·버퍼링·실패를 시각 뒤에 덧붙인다.
    pub note: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Control {
    Toggle,
    Seek,
    Mute,
    Volume,
    Expand,
    Save,
}

/// 그린 카드 하나 — 누름 판정이 그린 자리를 그대로 쓴다. 자리는 모두 보이는 부분으로 잘랐다.
pub(crate) struct Card {
    pub reference: Reference,
    pub rect: Rect,
    pub controls: Vec<(Control, Rect)>,
    /// 탐색 막대 전체 폭 — 끌 때 위치를 비율로 바꾼다.
    pub track: Rect,
    pub volume_track: Rect,
}

fn paint_volume_track(g: &mut gpu::GpuRenderer, area: Rect, volume: f32, cursor: (f32, f32)) -> Rect {
    let value = volume.clamp(0.0, 1.0);
    let track = (area.0 + 4.0, area.1, (area.2 - 44.0).max(0.0), area.3);
    let y = area.1 + area.3 / 2.0;
    g.rect(track.0, y - 1.5, track.2, 3.0, theme::border());
    g.rect(track.0, y - 1.5, track.2 * value, 3.0, theme::accent());
    g.round_rect_fill(track.0 + track.2 * value - 4.0, y - 4.0, 8.0, 8.0, 4.0, theme::accent());
    card::label(g, (area.0 + area.2 - 34.0, area.1 + 4.0, 34.0, 16.0), &format!("{:.0}%", value * 100.0), 11.0, theme::text_dim(), false);
    g.hover_pointer |= cursor.0 >= track.0 && cursor.0 <= track.0 + track.2
        && cursor.1 >= track.1 && cursor.1 <= track.1 + track.3;
    track
}

const BUTTON: f32 = 32.0;
/// 오른쪽 단추 사이 간격과, 이름 줄이 남겨 둘 최소 폭.
const GAP: f32 = 8.0;
const TEXT_MIN: f32 = 72.0;

/// 칸 안 카드를 그린다 — 가린 카드는 머리 띠, 보이는 카드는 포스터 무대와 이름 줄(`card`). 재생 중이면 프레임과 탐색 막대.
pub(crate) fn paint(
    g: &mut gpu::GpuRenderer,
    slots: &[InlineSlot],
    cursor: (f32, f32),
    live: Option<&Live>,
    volume: f32,
    volume_open: Option<&Reference>,
    saving: &dyn Fn(&Reference) -> bool,
) -> Vec<Card> {
    let live_keys: std::collections::HashSet<_> = slots
        .iter()
        .filter(|s| s.key.starts_with("media:"))
        .map(|s| s.key.clone())
        .collect();
    g.images
        .retain(|key, _| !key.starts_with("media:") || live_keys.contains(key));
    let mut cards = Vec::new();
    for slot in slots {
        let Some(reference) = Reference::from_slot(slot) else {
            continue;
        };
        let clip = intersection(slot.rect, slot.clip);
        if clip.2 <= 0.0 || clip.3 <= 0.0 {
            continue;
        }
        let live = live.filter(|l| *l.reference == reference);
        let asset = cache::get(&reference);
        if let Ok(Some(asset)) = &asset {
            crate::card_eye::note_kind(&slot.key, &asset.media.kind);
        }
        g.push_clip(clip.0, clip.1, clip.2, clip.3);
        if !crate::card_eye::shown(&slot.key) {
            // 가린 카드는 머리 띠 하나 — 누르면 `card_eye` 가 받아 보이게 한다. 눈 단추도 거기서 그린다.
            let b = crate::card_eye::bar(slot);
            let (icon, name, detail) = match &asset {
                Ok(Some(asset)) => (card::kind_icon(CardKind::of(&asset.media.kind)), asset.media.name.clone(), summary(&asset.media)),
                Ok(None) => ("file", "미디어 불러오는 중…".into(), String::new()),
                Err(_) => ("file", "미디어를 불러오지 못했어요".into(), String::new()),
            };
            card::bar(g, b, icon, &name, &detail);
            g.pop_clip();
            cards.push(Card { reference, rect: intersection(b, clip), controls: Vec::new(), track: (0.0, 0.0, 0.0, 0.0), volume_track: (0.0, 0.0, 0.0, 0.0) });
            continue;
        }
        let painted = card::paint_shown(g, card::Input {
            slot,
            asset: asset.as_ref().ok().and_then(|a| a.as_deref()),
            failed: asset.is_err(),
            live,
            volume,
            volume_open: volume_open == Some(&reference),
            saving: saving(&reference),
            cursor,
        });
        g.pop_clip();
        cards.push(Card {
            reference,
            rect: clip,
            controls: painted.controls.into_iter().map(|(c, r)| (c, intersection(r, clip))).filter(|(_, r)| r.2 > 0.0 && r.3 > 0.0).collect(),
            track: painted.track,
            volume_track: painted.volume_track,
        });
    }
    cards
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_namespaces_and_partial_clipping_are_distinct() {
        let a = Reference {
            id: "0123456789abcdef".into(),
            source: None,
        };
        let b = Reference {
            source: Some("http://remote".into()),
            ..a.clone()
        };
        assert_ne!(a.key(), b.key());
        assert_eq!(
            intersection((0.0, -40.0, 80.0, 100.0), (0.0, 0.0, 80.0, 40.0)),
            (0.0, 0.0, 80.0, 40.0)
        );
        assert_eq!(
            intersection((0.0, 0.0, 20.0, 20.0), (50.0, 50.0, 20.0, 20.0)).2,
            0.0
        );
    }
    #[test]
    fn narrow_chat_artwork_and_click_bounds_end_before_the_scrollbar() {
        let mut slots = vec![InlineSlot {
            key: "media:fixture".into(),
            path: String::new(),
            rect: (16.0, 20.0, 304.0, 240.0),
            clip: (16.0, 40.0, 304.0, 180.0),
            fit: InlineFit::Contain,
            below: false,
            previewable: false,
        }];
        let mut image = slots[0].clone();
        image.key = "result:fixture".into();
        image.previewable = true;
        slots.push(image);
        let bar_left = (40 - crate::chat_view::BAR_COLS) as f32 * 8.0;
        fit_content(&mut slots, bar_left);
        assert!(slots
            .iter()
            .all(|s| s.rect.0 + s.rect.2 == bar_left && s.clip.0 + s.clip.2 == bar_left));
        let hit = intersection(slots[0].rect, slots[0].clip);
        assert_eq!(hit.0 + hit.2, bar_left);
        assert_eq!((hit.1, hit.3), (40.0, 180.0));
    }

    #[test]
    fn media_markers_do_not_replace_commands_or_image_blocks() {
        let cells = |text: &str| {
            text.chars()
                .map(|ch| GridCell {
                    ch,
                    ..GridCell::blank()
                })
                .collect::<Vec<_>>()
        };
        for video in [false, true] {
            for line in display_block("0123456789abcdef", video)
                .lines()
                .skip(1)
                .take(if video { 12 } else { 4 })
            {
                assert_eq!(line.len(), 29);
                assert!(crate::inline_result::stripe_for(0, &cells(line), "[[km:").is_some());
                assert!(crate::inline_result::stripe_for(
                    0,
                    &cells(&format!("echo {line}")),
                    "[[km:"
                )
                .is_none());
                assert!(crate::inline_result::stripe_for(0, &cells(line), "[[ki:").is_none());
            }
        }
    }
}
