//! 고르는 것을 글 대신 보여 주는 작은 그림 — 창 하나를 줄여 그린 88×56 판. 맥 폼(`Control::Sketches`)과 wgpu 줄이
//! 같은 픽셀을 쓴다. 색은 지금 테마를 따른다.

use super::*;
use crate::pane_options::{Header, Side, Spot};
use crate::window_glass::Backdrop;

pub(super) const W: u32 = 88;
pub(super) const H: u32 = 56;
const SCALE: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Bright {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Work {
    Rain,
    Bar,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Sketch {
    Bright(Bright),
    /// 모서리 형태의 열쇠(`theme::SHAPE_PRESETS`).
    Corner(&'static str),
    Work(Work),
    /// `None` 이면 위에 탭.
    Sidebar(Option<bool>),
    Devices { row: bool },
    Rooms { fold: bool },
    Backdrop(Backdrop),
    Density { compact: bool },
    Header(Header),
    Cursor(cursor::CursorShape),
    Spot(Spot),
}

type Color = [u8; 4];
type Area = (f32, f32, f32, f32);

pub(super) struct Board {
    image: image::RgbaImage,
}

impl Board {
    /// 두 배로 그리는 빈 판.
    pub(super) fn new(w: f32, h: f32) -> Self {
        Self { image: image::RgbaImage::new((w * SCALE) as u32, (h * SCALE) as u32) }
    }

    pub(super) fn into_image(self) -> image::RgbaImage {
        self.image
    }

    /// 앱 아이콘 하나를 한 색으로 얹는다.
    pub(super) fn icon(&mut self, svg: &str, x: f32, y: f32, size: f32, color: Color) {
        let side = (size * SCALE).round() as u32;
        let Some(mask) = gpu::GpuRenderer::rasterize_icon(svg, side) else { return };
        let (left, top) = ((x * SCALE).round() as u32, (y * SCALE).round() as u32);
        for (index, pixel) in mask.chunks_exact(4).enumerate() {
            let (px, py) = (left + index as u32 % side, top + index as u32 / side);
            if pixel[3] == 0 || px >= self.image.width() || py >= self.image.height() { continue; }
            let cover = f32::from(pixel[3]) / 255.0;
            let under = self.image.get_pixel_mut(px, py);
            for part in 0..3 {
                under.0[part] = (f32::from(under.0[part]) + (f32::from(color[part]) - f32::from(under.0[part])) * cover).round() as u8;
            }
            under.0[3] = under.0[3].max(pixel[3]);
        }
    }

    pub(super) fn fill(&mut self, area: Area, radius: f32, color: Color) {
        let (x, y, w, h) = (area.0 * SCALE, area.1 * SCALE, area.2 * SCALE, area.3 * SCALE);
        let radius = (radius * SCALE).min(w / 2.0).min(h / 2.0);
        let (right, bottom) = ((x + w).ceil().min(self.image.width() as f32), (y + h).ceil().min(self.image.height() as f32));
        for py in y.floor().max(0.0) as u32..bottom.max(0.0) as u32 {
            for px in x.floor().max(0.0) as u32..right.max(0.0) as u32 {
                // 둥근 네모까지의 거리(안쪽이 음수).
                let qx = (px as f32 + 0.5 - x - w / 2.0).abs() - w / 2.0 + radius;
                let qy = (py as f32 + 0.5 - y - h / 2.0).abs() - h / 2.0 + radius;
                let away = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
                let cover = (0.5 - away).clamp(0.0, 1.0) * f32::from(color[3]) / 255.0;
                if cover > 0.0 {
                    let pixel = self.image.get_pixel_mut(px, py);
                    let under = f32::from(pixel.0[3]) / 255.0;
                    let alpha = cover + under * (1.0 - cover);
                    for part in 0..3 {
                        pixel.0[part] = ((f32::from(color[part]) * cover + f32::from(pixel.0[part]) * under * (1.0 - cover)) / alpha).round() as u8;
                    }
                    pixel.0[3] = (alpha * 255.0).round() as u8;
                }
            }
        }
    }

    /// 창 밖으로 나간 것을 지운다 — 둥근 모서리까지.
    pub(super) fn clip(&mut self, area: Area, radius: f32) {
        let mut mask = Board { image: image::RgbaImage::new(self.image.width(), self.image.height()) };
        mask.fill(area, radius, [255; 4]);
        for (pixel, keep) in self.image.pixels_mut().zip(mask.image.pixels()) {
            pixel.0[3] = (u16::from(pixel.0[3]) * u16::from(keep.0[3]) / 255) as u8;
        }
    }
}

struct Ink {
    side: Color,
    pane: Color,
    line: Color,
    faint: Color,
    accent: Color,
}

impl Ink {
    fn now() -> Self {
        let text = theme::text_dim();
        Self {
            side: theme::panel_bg(),
            pane: theme::pane_bg(),
            line: theme::with_alpha(text, 190),
            faint: theme::with_alpha(text, 80),
            accent: theme::accent(),
        }
    }
}

const WINDOW: Area = (6.0, 5.0, 76.0, 46.0);

pub(super) fn lines(board: &mut Board, x: f32, y: f32, widths: &[f32], color: Color) {
    for (index, width) in widths.iter().enumerate() {
        board.fill((x, y + index as f32 * 6.0, *width, 2.5), 1.2, color);
    }
}

/// 바탕 창 한 장. 사이드바는 왼쪽에 선다.
fn window(board: &mut Board, ink: &Ink) {
    board.fill(WINDOW, 5.0, ink.pane);
    board.fill((WINDOW.0, WINDOW.1, 20.0, WINDOW.3), 0.0, ink.side);
    lines(board, WINDOW.0 + 4.0, 13.0, &[12.0, 9.0, 11.0], ink.faint);
}

fn done(mut board: Board, ink: &Ink) -> image::RgbaImage {
    board.clip(WINDOW, 5.0);
    let mut framed = Board { image: image::RgbaImage::new(board.image.width(), board.image.height()) };
    framed.fill((WINDOW.0 - 1.0, WINDOW.1 - 1.0, WINDOW.2 + 2.0, WINDOW.3 + 2.0), 6.0, ink.faint);
    image::imageops::overlay(&mut framed.image, &board.image, 0, 0);
    framed.image
}

impl Sketch {
    /// 그림이 같으면 같은 열쇠 — 테마 색이 바뀌면 달라져 다시 그린다.
    pub(super) fn key(self) -> String {
        let ink = Ink::now();
        format!("sketch:{self:?}:{:?}{:?}{:?}{:?}", ink.side, ink.pane, ink.line, ink.accent)
    }

    pub(super) fn draw(self) -> image::RgbaImage {
        let ink = Ink::now();
        let mut board = Board { image: image::RgbaImage::new((W as f32 * SCALE) as u32, (H as f32 * SCALE) as u32) };
        let b = &mut board;
        let (wx, wy, ww, wh) = WINDOW;
        match self {
            Self::Bright(bright) => {
                const LIGHT: [Color; 3] = [[236, 238, 242, 255], [252, 252, 253, 255], [120, 126, 136, 255]];
                const DARK: [Color; 3] = [[28, 31, 37, 255], [40, 44, 52, 255], [150, 156, 166, 255]];
                let halves: &[(f32, f32, [Color; 3])] = match bright {
                    Bright::Light => &[(0.0, 1.0, LIGHT)],
                    Bright::Dark => &[(0.0, 1.0, DARK)],
                    Bright::System => &[(0.0, 0.5, LIGHT), (0.5, 0.5, DARK)],
                };
                for (from, share, [side, pane, text]) in halves {
                    let (x, w) = (wx + ww * from, ww * share);
                    b.fill((x, wy, w, wh), 0.0, *pane);
                    b.fill((x, wy, w * 0.28, wh), 0.0, *side);
                    lines(b, x + w * 0.28 + 4.0, 14.0, &[w * 0.5, w * 0.34, w * 0.44], *text);
                }
            }
            Self::Corner(key) => {
                let radius = match key { "sharp" => 0.0, "pixel" => 2.0, _ => 9.0 };
                b.fill(WINDOW, 0.0, ink.side);
                b.fill((22.0, 14.0, 74.0, 60.0), radius, ink.accent);
                b.fill((24.0, 16.0, 74.0, 60.0), (radius - 2.0).max(0.0), ink.pane);
                if key == "pixel" {
                    for (x, y, w, h, color) in [(22.0, 14.0, 6.0, 3.0, ink.side), (22.0, 14.0, 3.0, 6.0, ink.side), (25.0, 17.0, 3.0, 3.0, ink.accent)] {
                        b.fill((x, y, w, h), 0.0, color);
                    }
                }
                lines(b, 34.0, 27.0, &[30.0, 20.0, 26.0], ink.faint);
            }
            Self::Work(work) => {
                window(b, &ink);
                b.fill((30.0, 9.0, 48.0, 38.0), 4.0, theme::with_alpha(ink.line, 28));
                match work {
                    Work::Rain => {
                        for (x, y, long) in [(36.0, 13.0, 7.0), (44.0, 22.0, 9.0), (52.0, 12.0, 8.0), (60.0, 24.0, 7.0), (68.0, 14.0, 9.0), (39.0, 33.0, 7.0), (56.0, 35.0, 6.0), (72.0, 33.0, 7.0)] {
                            b.fill((x, y, 1.6, long), 0.8, ink.accent);
                        }
                    }
                    Work::Bar => {
                        b.fill((30.0, 9.0, 48.0, 2.5), 1.2, theme::with_alpha(ink.accent, 70));
                        b.fill((42.0, 9.0, 22.0, 2.5), 1.2, ink.accent);
                        lines(b, 36.0, 19.0, &[30.0, 20.0, 26.0], ink.faint);
                    }
                    Work::Off => lines(b, 36.0, 19.0, &[30.0, 20.0, 26.0], ink.faint),
                }
            }
            Self::Sidebar(right) => {
                b.fill(WINDOW, 0.0, ink.pane);
                match right {
                    Some(right) => {
                        let x = if right { wx + ww - 22.0 } else { wx };
                        b.fill((x, wy, 22.0, wh), 0.0, ink.accent);
                        lines(b, x + 4.0, 13.0, &[13.0, 9.0, 12.0], theme::with_alpha(ink.pane, 190));
                        lines(b, if right { 13.0 } else { 34.0 }, 14.0, &[32.0, 22.0, 28.0], ink.faint);
                    }
                    None => {
                        b.fill((wx, wy, ww, 9.0), 0.0, ink.accent);
                        for tab in 0..3 {
                            b.fill((10.0 + tab as f32 * 18.0, 8.0, 14.0, 3.0), 1.5, theme::with_alpha(ink.pane, 190));
                        }
                        lines(b, 13.0, 21.0, &[44.0, 30.0, 38.0], ink.faint);
                    }
                }
            }
            Self::Devices { row } => {
                b.fill(WINDOW, 0.0, ink.side);
                if row {
                    for (index, color) in [ink.accent, ink.faint, ink.faint].into_iter().enumerate() {
                        b.fill((12.0 + index as f32 * 22.0, 10.0, 18.0, 8.0), 4.0, color);
                    }
                } else {
                    b.fill((12.0, 11.0, 34.0, 5.0), 2.5, ink.accent);
                    b.fill((50.0, 11.5, 4.0, 4.0), 2.0, ink.line);
                }
                lines(b, 12.0, 25.0, &[56.0, 40.0, 48.0, 36.0], ink.faint);
            }
            Self::Rooms { fold } => {
                b.fill(WINDOW, 0.0, ink.side);
                if fold {
                    for (index, color) in [ink.accent, ink.line, ink.line].into_iter().enumerate() {
                        let y = [11.0, 34.0, 43.0][index];
                        b.fill((12.0, y, 30.0, 3.5), 1.7, color);
                    }
                    lines(b, 20.0, 18.0, &[40.0, 32.0], ink.faint);
                } else {
                    for (index, y) in [11.0, 31.0].into_iter().enumerate() {
                        b.fill((12.0, y, 30.0, 3.5), 1.7, if index == 0 { ink.accent } else { ink.line });
                        lines(b, 20.0, y + 6.5, &[40.0, 32.0], ink.faint);
                    }
                }
            }
            Self::Backdrop(backdrop) => {
                // 뒤에 비칠 바탕화면.
                b.fill((0.0, 0.0, W as f32, H as f32), 0.0, theme::lerp(ink.accent, [255, 255, 255, 255], 0.35));
                b.fill((40.0, -14.0, 60.0, 60.0), 30.0, theme::lerp(ink.accent, [255, 190, 120, 255], 0.6));
                let (side, pane) = match backdrop {
                    Backdrop::Solid => (255, 255),
                    Backdrop::Material => (120, 255),
                    Backdrop::Clear => (120, 120),
                };
                b.fill((wx, wy, 24.0, wh), 0.0, theme::with_alpha(ink.side, side));
                b.fill((wx + 24.0, wy, ww - 24.0, wh), 0.0, theme::with_alpha(ink.pane, pane));
                lines(b, 11.0, 14.0, &[13.0, 9.0, 12.0], ink.line);
                lines(b, 36.0, 14.0, &[34.0, 24.0, 30.0], ink.line);
            }
            Self::Density { compact } => {
                b.fill(WINDOW, 0.0, ink.side);
                let gap = if compact { 1.5 } else { 5.0 };
                let half = (ww - gap * 3.0) / 2.0;
                for index in 0..2 {
                    let x = wx + gap + index as f32 * (half + gap);
                    b.fill((x, wy + gap, half, wh - gap * 2.0), 3.0, ink.pane);
                    lines(b, x + gap + 1.0, wy + gap * 2.0 + 2.0, &[half * 0.6, half * 0.4, half * 0.52], ink.faint);
                }
            }
            Self::Header(header) => {
                b.fill(WINDOW, 0.0, ink.pane);
                let bar = |b: &mut Board, alpha: u8| {
                    b.fill((wx, wy, ww, 10.0), 0.0, theme::with_alpha(ink.accent, alpha));
                    b.fill((11.0, 8.5, 22.0, 3.0), 1.5, ink.line);
                };
                match header {
                    Header::Always => bar(b, 110),
                    Header::Hover => {
                        bar(b, 45);
                        // 다가온 마우스.
                        for step in 0..8 {
                            b.fill((58.0, 9.0 + step as f32, 1.0 + step as f32 * 0.75, 1.0), 0.0, ink.line);
                        }
                    }
                    Header::Hidden => {}
                    Header::Handle => {
                        // 나뉜 두 칸에만 머리가 선다.
                        bar(b, 110);
                        b.fill((wx + ww / 2.0 + 4.0, 8.5, 14.0, 3.0), 1.5, ink.line);
                        b.fill((wx + ww / 2.0 - 1.0, wy, 2.0, wh), 0.0, ink.side);
                    }
                }
                lines(b, 11.0, 21.0, &[44.0, 30.0, 38.0], ink.faint);
            }
            Self::Cursor(shape) => {
                b.fill(WINDOW, 0.0, ink.pane);
                b.fill((18.0, 25.0, 14.0, 4.0), 2.0, ink.line);
                b.fill((36.0, 25.0, 10.0, 4.0), 2.0, ink.faint);
                match shape {
                    cursor::CursorShape::Bar => b.fill((51.0, 18.0, 2.0, 18.0), 1.0, ink.accent),
                    cursor::CursorShape::Underline => b.fill((51.0, 34.0, 10.0, 2.0), 1.0, ink.accent),
                    _ => b.fill((51.0, 18.0, 10.0, 18.0), 1.0, ink.accent),
                }
            }
            Self::Spot(spot) => {
                window(b, &ink);
                let x = match spot.side { Side::Left => wx + 3.0, Side::Center => wx + (ww - 26.0) / 2.0, Side::Right => wx + ww - 29.0 };
                b.fill((x, if spot.bottom { wy + wh - 13.0 } else { wy + 3.0 }, 26.0, 10.0), 3.0, ink.accent);
            }
        }
        done(board, &ink)
    }
}

/// 그림 카드 한 줄 — 이름 아래에 그림을 늘어놓고 폭이 모자라면 다음 줄로 넘긴다.
#[allow(clippy::too_many_arguments)]
pub(super) fn row(
    g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32,
    label: &str, cells: &[(&str, bool, SettingsAction, Sketch)],
) {
    const CARD: (f32, f32) = (W as f32 + 12.0, H as f32 + 32.0);
    const GAP: f32 = 8.0;
    row_label(g, x, y, label);
    let cols = (((w + GAP) / (CARD.0 + GAP)).floor() as usize).max(1);
    for (index, (name, on, action, sketch)) in cells.iter().enumerate() {
        let rect = (x + (index % cols) as f32 * (CARD.0 + GAP), *y + (index / cols) as f32 * (CARD.1 + GAP), CARD.0, CARD.1);
        choice_card(g, s, hits, rect, *on, Target::Setting(action.clone()));
        let key = sketch.key();
        if !g.has_image(&key) {
            let image = sketch.draw();
            g.upload_image(&key, image.as_raw(), image.width(), image.height());
        }
        g.queue_image_above(&key, rect.0 + 6.0, rect.1 + 6.0, W as f32, H as f32);
        let shown = fit(g, &crate::native_strings::text(name), CARD.0 - 8.0, 11.5, *on);
        let width = g.measure_chrome_text(&shown, 11.5, *on);
        draw_text(g, rect.0 + (CARD.0 - width) / 2.0, rect.1 + H as f32 + 11.0, &shown, 11.5, theme::text(), *on);
    }
    *y += cells.len().div_ceil(cols) as f32 * (CARD.1 + GAP) + 6.0;
}

#[cfg(target_os = "macos")]
pub(super) fn art(sketch: Sketch) -> crate::macos_ui::settings::Art {
    // 그림 함수는 열쇠만 받는다 — 열쇠로 그림을 되찾게 적어 둔다.
    PENDING.with(|pending| pending.borrow_mut().insert(sketch.key(), sketch));
    crate::macos_ui::settings::Art { key: sketch.key(), image }
}

#[cfg(target_os = "macos")]
thread_local! {
    static PENDING: std::cell::RefCell<std::collections::HashMap<String, Sketch>> = std::cell::RefCell::default();
}

#[cfg(target_os = "macos")]
fn image(key: &str) -> Option<objc2::rc::Retained<objc2_app_kit::NSImage>> {
    let sketch = PENDING.with(|pending| pending.borrow_mut().remove(key))?;
    let image = sketch.draw();
    super::appkit_art::rgba_image(image.as_raw(), image.width(), image.height())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_fill_covers_what_is_under_it() {
        let mut board = Board { image: image::RgbaImage::new(20, 20) };
        board.fill((0.0, 0.0, 10.0, 10.0), 0.0, [200, 0, 0, 255]);
        board.fill((2.0, 2.0, 6.0, 6.0), 0.0, [0, 0, 200, 255]);
        assert_eq!(board.image.get_pixel(10, 10).0, [0, 0, 200, 255]);
        assert_eq!(board.image.get_pixel(1, 1).0, [200, 0, 0, 255]);
    }

    #[test]
    fn every_choice_draws_its_own_picture() {
        let groups: Vec<Vec<Sketch>> = vec![
            [Bright::System, Bright::Light, Bright::Dark].map(Sketch::Bright).to_vec(),
            theme::SHAPE_PRESETS.iter().map(|(key, ..)| Sketch::Corner(key)).collect(),
            [Work::Rain, Work::Bar, Work::Off].map(Sketch::Work).to_vec(),
            [Some(false), Some(true), None].map(Sketch::Sidebar).to_vec(),
            [false, true].map(|row| Sketch::Devices { row }).to_vec(),
            [false, true].map(|fold| Sketch::Rooms { fold }).to_vec(),
            [Backdrop::Solid, Backdrop::Material, Backdrop::Clear].map(Sketch::Backdrop).to_vec(),
            [false, true].map(|compact| Sketch::Density { compact }).to_vec(),
            Header::CHOICES.map(|(header, ..)| Sketch::Header(header)).to_vec(),
            [cursor::CursorShape::Block, cursor::CursorShape::Bar, cursor::CursorShape::Underline].map(Sketch::Cursor).to_vec(),
            Spot::NOTICE.map(|(spot, ..)| Sketch::Spot(spot)).to_vec(),
        ];
        for group in groups {
            let pictures: Vec<_> = group.iter().map(|sketch| sketch.draw().into_raw()).collect();
            for (index, picture) in pictures.iter().enumerate() {
                assert!(pictures[..index].iter().all(|other| other != picture), "{:?} looks like another choice", group[index]);
            }
        }
    }
}
