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

/// 캐릭터 얼굴 — 열쇠에 테마와 이름을 실어 그림 함수가 찾는다.
pub(super) fn face(theme: &str, slug: &str) -> Art {
    Art { key: format!("face:{theme}:{slug}"), image: face_image }
}

fn face_image(key: &str) -> Option<Retained<NSImage>> {
    let (theme, slug) = key.strip_prefix("face:")?.split_once(':')?;
    png_image(&crate::settings_media::face_bytes(theme, slug)?)
}
