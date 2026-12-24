//! AppKit 부품의 겉모습을 앱 팔레트에 잇는다.
//!
//! 밝기는 `theme::window_theme()`(본창 `set_theme` 과 같은 판정) 하나만 따른다 — OS 밝기를 따로 묻지 않는다.
//! 팔레트가 바뀌면 본창은 winit `set_theme` 이 NSAppearance 를 aqua·darkAqua 로 바꾸고(`poll_claude_retheme`),
//! 그 위에 얹은 뷰·팝오버는 창의 모습을 물려받는다. winit 밖에서 만든 창·메뉴만 `apply_window`·`appearance` 로 건다.
//! 사용자 팔레트의 다른 색으로 부품을 칠하지 않는다 — 강조색만 tint 로 준다.

use objc2::rc::Retained;
use objc2::Message;
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSColor, NSWindow,
};

pub(crate) fn is_light() -> bool {
    crate::theme::window_theme() == winit::window::Theme::Light
}

pub(crate) fn appearance() -> Retained<NSAppearance> {
    // SAFETY: AppKit 이 내보내는 상수 이름이다.
    let name = unsafe { if is_light() { NSAppearanceNameAqua } else { NSAppearanceNameDarkAqua } };
    NSAppearance::appearanceNamed(name).expect("aqua·darkAqua 는 늘 있다")
}

pub(crate) fn accent() -> Retained<NSColor> {
    let [r, g, b, _] = crate::theme::accent();
    NSColor::colorWithSRGBRed_green_blue_alpha(f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0, 1.0)
}

pub(crate) fn apply_window(window: &NSWindow) {
    window.setAppearance(Some(&appearance()));
}

/// 색을 그림 자체에 입힌 SF Symbol — 단추의 `contentTintColor` 가 안 먹는 자리에 쓴다.
pub(crate) fn tinted_symbol(image: &objc2_app_kit::NSImage, color: &objc2_app_kit::NSColor) -> Retained<objc2_app_kit::NSImage> {
    let config = objc2_app_kit::NSImageSymbolConfiguration::configurationWithHierarchicalColor(color);
    image.imageWithSymbolConfiguration(&config).unwrap_or_else(|| image.retain())
}
