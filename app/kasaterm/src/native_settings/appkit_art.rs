//! 설정 AppKit 폼에 넣는 그림 — 앱에 실린 SVG·캐릭터 얼굴·계정 사진을 `Art` 로 굽는다.

use objc2::rc::Retained;
use objc2_app_kit::NSImage;

use crate::macos_ui::settings::Art;

pub(super) fn svg_image(key: &str) -> Option<Retained<NSImage>> {
    use objc2::AnyThread;
    let svg = crate::gpu::GpuRenderer::icon_svg(key)?;
    NSImage::initWithData(NSImage::alloc(), &objc2_foundation::NSData::with_bytes(svg.as_bytes()))
}

pub(super) fn svg(key: &str) -> Art {
    Art { key: key.into(), image: svg_image }
}

/// 메일 주소의 상표(Gmail·iCloud…) — wgpu 계정 줄 앞 그림과 같은 SVG. 모르는 곳은 그림 없이.
pub(super) fn brand_art(email: &str) -> Option<Art> {
    use crate::account_brand::Brand;
    let key = match Brand::from_email(email) {
        Brand::Gmail => "gmail",
        Brand::Naver => "naver",
        Brand::Icloud => "icloud",
        Brand::Sionic => "sionic",
        Brand::Generic => return None,
    };
    Some(svg(key))
}

pub(super) fn png_image(bytes: &[u8]) -> Option<Retained<NSImage>> {
    use objc2::AnyThread;
    NSImage::initWithData(NSImage::alloc(), &objc2_foundation::NSData::with_bytes(bytes))
}

/// RGBA 를 PNG 로 — 손으로 비트맵을 세우는 것보다 NSImage 가 PNG 를 바로 읽는 쪽이 짧다.
pub(super) fn rgba_image(rgba: &[u8], width: u32, height: u32) -> Option<Retained<NSImage>> {
    let image = image::RgbaImage::from_raw(width, height, rgba.to_vec())?;
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).ok()?;
    png_image(&out.into_inner())
}

/// 기본 모드의 그림 — 강조색 판의 흰 우산.
pub(super) fn umbrella() -> Art {
    let [r, g, b, _] = crate::theme::accent();
    Art { key: format!("umbrella:{r}:{g}:{b}"), image: umbrella_image }
}

fn umbrella_image(key: &str) -> Option<Retained<NSImage>> {
    const SIDE: u32 = 128;
    const MARK: u32 = 84;
    let tint: Vec<u8> = key.split(':').skip(1).filter_map(|part| part.parse().ok()).collect();
    let mark = crate::gpu::GpuRenderer::rasterize_icon(crate::gpu::GpuRenderer::icon_svg("umbrella")?, MARK)?;
    let (radius, inset) = (28.0_f32, (SIDE - MARK) / 2);
    let mut rgba = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let edge = |at: u32| (radius - (at as f32 + 0.5)).max(at as f32 + 0.5 - (SIDE as f32 - radius)).max(0.0);
            let cover = (radius - edge(x).hypot(edge(y)) + 0.5).clamp(0.0, 1.0);
            let ink = x.checked_sub(inset).zip(y.checked_sub(inset)).filter(|(x, y)| *x < MARK && *y < MARK)
                .map_or(0.0, |(x, y)| f32::from(mark[((y * MARK + x) * 4 + 3) as usize]) / 255.0);
            rgba.extend(tint.iter().map(|part| (f32::from(*part) + (255.0 - f32::from(*part)) * ink) as u8));
            rgba.push((cover * 255.0) as u8);
        }
    }
    rgba_image(&rgba, SIDE, SIDE)
}

/// 캐릭터 얼굴 — 열쇠에 테마와 이름을 실어 그림 함수가 찾는다.
pub(super) fn face(theme: &str, slug: &str) -> Art {
    Art { key: format!("face:{theme}:{slug}"), image: face_image }
}

fn face_image(key: &str) -> Option<Retained<NSImage>> {
    let (theme, slug) = key.strip_prefix("face:")?.split_once(':')?;
    png_image(&crate::settings_media::face_bytes(theme, slug)?)
}
