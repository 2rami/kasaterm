//! 기기마다 고른 색과 아이콘을 글 대신 보여 주는 그림 — 이름 앞 색 판과, 그 기기를 볼 때의 창을 줄인 예시.
//! 맥 폼과 wgpu 줄이 같은 픽셀을 쓴다.

use super::*;
use super::sketches::{lines, Board};

pub(super) const PLATE: f32 = 28.0;
pub(super) const SAMPLE: (f32, f32) = (300.0, 96.0);

fn svg(icon: &str) -> Option<Arc<str>> {
    gpu::GpuRenderer::icon_svg(icon).map(Arc::from).or_else(|| crate::device_icons::custom_svg(icon))
}

/// 색 판 위의 그림 색 — 노랑·살구에 흰 그림을 얹으면 안 보인다.
fn mark([r, g, b, _]: [u8; 4]) -> [u8; 4] {
    let light = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
    if light > 150.0 { [24, 26, 32, 255] } else { [255, 255, 255, 255] }
}

fn stamp(board: &mut Board, icon: &str, tint: [u8; 4], x: f32, y: f32, size: f32) {
    board.fill((x, y, size, size), size * 0.28, tint);
    if let Some(svg) = svg(icon) {
        let glyph = size * 0.58;
        board.icon(&svg, x + (size - glyph) / 2.0, y + (size - glyph) / 2.0, glyph, mark(tint));
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Plate,
    Sample,
}

/// 그림이 같으면 같은 열쇠 — 예시는 테마가 바뀌어도 다시 그린다.
pub(super) fn key(kind: Kind, icon: &str, tint: [u8; 4]) -> String {
    let [r, g, b, _] = tint;
    match kind {
        Kind::Plate => format!("device-plate:{r},{g},{b}:{icon}"),
        Kind::Sample => format!("device-sample:{r},{g},{b}:{icon}\u{1f}{:?}{:?}", theme::device_grounds(tint), theme::text_dim()),
    }
}

/// 열쇠에서 그림으로 — 맥 폼의 그림 함수는 열쇠만 받는다.
pub(super) fn draw(key: &str) -> Option<image::RgbaImage> {
    let (kind, rest) = match key.strip_prefix("device-plate:") {
        Some(rest) => (Kind::Plate, rest),
        None => (Kind::Sample, key.strip_prefix("device-sample:")?),
    };
    let (tint, icon) = rest.split_once(':')?;
    let icon = icon.split('\u{1f}').next()?;
    let mut parts = tint.split(',').filter_map(|part| part.parse().ok());
    let tint = [parts.next()?, parts.next()?, parts.next()?, 255];
    Some(match kind {
        Kind::Plate => {
            let mut board = Board::new(PLATE, PLATE);
            stamp(&mut board, icon, tint, 0.0, 0.0, PLATE);
            board.into_image()
        }
        Kind::Sample => sample(icon, tint),
    })
}

fn sample(icon: &str, tint: [u8; 4]) -> image::RgbaImage {
    let (w, h) = SAMPLE;
    let theme::Grounds { rooms: side, window: ground, pane, .. } = theme::device_grounds(tint);
    let (line, faint) = (theme::with_alpha(theme::text_dim(), 190), theme::with_alpha(theme::text_dim(), 80));
    let window = (1.0, 1.0, w - 2.0, h - 2.0);
    let mut board = Board::new(w, h);
    board.fill(window, 0.0, ground);
    board.fill((1.0, 1.0, 96.0, h - 2.0), 0.0, side);
    stamp(&mut board, icon, tint, 11.0, 11.0, 20.0);
    board.fill((37.0, 19.0, 40.0, 4.0), 2.0, line);
    board.fill((8.0, 40.0, 82.0, 17.0), 5.0, theme::with_alpha(tint, 60));
    lines(&mut board, 15.0, 47.0, &[44.0], line);
    lines(&mut board, 15.0, 66.0, &[52.0], faint);
    lines(&mut board, 15.0, 80.0, &[36.0], faint);
    for (x, width) in [(104.0, 92.0), (202.0, 91.0)] {
        board.fill((x, 8.0, width, h - 16.0), 5.0, pane);
        lines(&mut board, x + 10.0, 20.0, &[width * 0.6, width * 0.42, width * 0.54], faint);
    }
    board.clip(window, 9.0);
    let mut framed = Board::new(w, h);
    framed.fill((0.0, 0.0, w, h), 10.0, faint);
    let mut out = framed.into_image();
    image::imageops::overlay(&mut out, &board.into_image(), 0, 0);
    out
}

/// wgpu 쪽 — 처음 쓰는 그림이면 올리고 그 자리에 그린다.
pub(super) fn paint(g: &mut gpu::GpuRenderer, kind: Kind, icon: &str, tint: [u8; 4], x: f32, y: f32, w: f32, h: f32) {
    let key = key(kind, icon, tint);
    if !g.has_image(&key) {
        let Some(image) = draw(&key) else { return };
        g.upload_image(&key, image.as_raw(), image.width(), image.height());
    }
    g.queue_image_above(&key, x, y, w, h);
}

#[cfg(target_os = "macos")]
pub(super) fn art(kind: Kind, icon: &str, tint: [u8; 4]) -> crate::macos_ui::settings::Art {
    crate::macos_ui::settings::Art {
        key: key(kind, icon, tint),
        image: |key| {
            let image = draw(key)?;
            let shown = super::appkit_art::rgba_image(image.as_raw(), image.width(), image.height())?;
            // 두 배로 그린 그림이다. 점 크기를 안 적으면 그 두 배 폭이 설정 창을 옆으로 밀어 넓힌다.
            shown.setSize(objc2_foundation::NSSize::new(f64::from(image.width()) / 2.0, f64::from(image.height()) / 2.0));
            Some(shown)
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_color_and_icon_draws_its_own_sample() {
        let picture = |icon: &str, tint| draw(&key(Kind::Sample, icon, tint)).unwrap().into_raw();
        let (yellow, blue) = ([245, 192, 78, 255], [91, 157, 255, 255]);
        assert_ne!(picture("laptop", yellow), picture("laptop", blue));
        assert_ne!(picture("laptop", blue), picture("server", blue));
    }

    #[test]
    fn a_plate_keeps_its_icon_readable() {
        assert_eq!(mark([245, 192, 78, 255])[0], 24, "dark mark on yellow");
        assert_eq!(mark([91, 100, 200, 255])[0], 255, "white mark on a deep color");
    }
}
