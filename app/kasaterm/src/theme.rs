//! Central design tokens — colors + corner radii shared by every UI surface.
//!
//! Colors are runtime-swappable: each is an atomic slot read through a `pub fn`
//! (a Relaxed load — effectively free) and written by `set_theme` / `set_accent`
//! so the settings screen can switch theme/accent live without threading a
//! palette through every call site. Defaults are the original dark palette, so
//! before any settings load the UI looks exactly as it always has.
//!
//! Values are raw sRGB bytes — the gpu path sRGB-decodes on upload and the
//! sugarloaf path divides by 255 (see `f32_rgba`).

use kasa_gridview::palette::{contrast_of, luminance};
use std::sync::atomic::{AtomicU32, Ordering};

const fn pack(c: [u8; 4]) -> u32 {
    ((c[0] as u32) << 24) | ((c[1] as u32) << 16) | ((c[2] as u32) << 8) | (c[3] as u32)
}
fn unpack(v: u32) -> [u8; 4] {
    [(v >> 24) as u8, (v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// Define an atomic color slot + its reader fn, seeded with the dark default.
macro_rules! color_slot {
    ($slot:ident, $get:ident, $default:expr) => {
        static $slot: AtomicU32 = AtomicU32::new(pack($default));
        #[inline]
        pub fn $get() -> [u8; 4] {
            unpack($slot.load(Ordering::Relaxed))
        }
    };
}

/// 설정 판 가드(`settings_layer`)가 이 스레드에 서 있으면 그 판 기준 값을 읽는 슬롯.
macro_rules! layered_slot {
    ($slot:ident, $get:ident, $field:ident, $default:expr) => {
        static $slot: AtomicU32 = AtomicU32::new(pack($default));
        #[inline]
        pub fn $get() -> [u8; 4] {
            SETTINGS_LAYER
                .with(|layer| layer.get())
                .map_or_else(|| unpack($slot.load(Ordering::Relaxed)), |layer| layer.$field)
        }
    };
}

// Terminal body / window background — the single base color shared by the title
// strip, sidebar, and pane-header band so chrome and terminal read as one
// surface. Interactive states (hover/active) layer *lighter* than bg so they
// read as raised. Border = muted hairline. Accent = selection ring / cursor /
// links. SYN_* = markdown code-block syntax (One Dark-ish).
layered_slot!(S_BG, bg, bg, [37, 44, 53, 255]);
color_slot!(S_PANE_BG, pane_base, [37, 44, 53, 255]);
color_slot!(S_HEADER_BG, header_base, [37, 44, 53, 255]);
color_slot!(S_SIDEBAR_BG, sidebar_bg, [42, 50, 60, 255]);
color_slot!(S_TITLEBAR_BG, titlebar_bg, [37, 44, 53, 255]);
color_slot!(S_SIDE_PANEL_BG, side_panel_bg, [42, 50, 60, 255]);
color_slot!(S_FG, fg, [255, 255, 255, 255]);
layered_slot!(S_SURFACE, surface, surface, [26, 29, 35, 255]);
layered_slot!(S_SURFACE_HOVER, surface_hover, surface_hover, [48, 56, 67, 255]);
layered_slot!(S_SURFACE_ACTIVE, surface_active, surface_active, [60, 70, 84, 255]);
color_slot!(S_BORDER, border, [80, 92, 110, 110]);
color_slot!(S_ACCENT, accent, [90, 140, 230, 255]);
color_slot!(S_CURSOR, cursor, [90, 140, 230, 255]);
color_slot!(S_TEXT, text, [236, 238, 243, 255]);
static S_TEXT_DIM: AtomicU32 = AtomicU32::new(pack([160, 166, 176, 255]));
#[inline]
pub fn text_dim() -> [u8; 4] {
    enforce_contrast_at(unpack(S_TEXT_DIM.load(Ordering::Relaxed)), bg(), 4.5)
}
layered_slot!(S_TEXT_MUTE, text_mute, text_mute, [120, 126, 138, 255]);
color_slot!(S_SUCCESS, success, [63, 185, 80, 255]);
color_slot!(S_DANGER, danger, [224, 88, 78, 255]);
color_slot!(S_SYN_KEYWORD, syn_keyword, [198, 120, 221, 255]);
color_slot!(S_SYN_STRING, syn_string, [152, 195, 121, 255]);
color_slot!(S_SYN_NUMBER, syn_number, [209, 154, 102, 255]);
color_slot!(S_SYN_COMMENT, syn_comment, [106, 115, 130, 255]);
color_slot!(S_SYN_FUNCTION, syn_function, [97, 175, 239, 255]);
color_slot!(S_SYN_TYPE, syn_type, [229, 192, 123, 255]);

/// 「내 손을 기다린다」 색. 상태 언어의 네 번째 자리 — accent=도는 중,
/// success=끝남, danger=잘못됨, 그리고 이것은 **막혀서 나를 부르는 중**이다.
/// 예전엔 danger 를 빌려 썼는데 빨강은 "고장났다"로 읽혀, 승인 한 번이면 풀릴
/// 일이 사고처럼 보였다(사용자: "내가 엔터해야되는 건 핑크색으로").
///
/// 팔레트 슬롯이 아니라 고정값인 이유: 이건 테마 취향이 아니라 신호다. 테마마다
/// 달라지면 같은 뜻이 창마다 다른 색으로 읽힌다. 밝기를 중간에 둬 밝은 테마의
/// 흰 바탕과 어두운 테마의 검정 바탕 양쪽에서 다 떠오른다.
///
/// 핑크였다가 주황으로 옮겼다(2026-08-11 지시: "선택하는거 뜨면 주황색으로
/// 깜빡이게"). 한 군데만 바꾸지 않고 토큰째 옮기는 건 위 문단 그대로의 이유다 —
/// 같은 신호가 사이드바에선 주황, pane 헤더에선 핑크면 두 색을 각각 외워야 한다.
pub fn attention() -> [u8; 4] {
    [250, 140, 42, 255]
}

/// Terminal ANSI 0-15, runtime-swappable alongside the UI tokens so a theme
/// switch recolors the terminal body too (256-cube / grayscale stay computed).
/// Seeded with the dark default (Ghostty Tomorrow Night Bright) so pre-settings
/// frames look unchanged.
static S_ANSI: [AtomicU32; 16] = {
    const fn seed(c: [u8; 3]) -> AtomicU32 {
        AtomicU32::new(pack([c[0], c[1], c[2], 255]))
    }
    [
        seed(ANSI_TOMORROW[0]), seed(ANSI_TOMORROW[1]), seed(ANSI_TOMORROW[2]),
        seed(ANSI_TOMORROW[3]), seed(ANSI_TOMORROW[4]), seed(ANSI_TOMORROW[5]),
        seed(ANSI_TOMORROW[6]), seed(ANSI_TOMORROW[7]), seed(ANSI_TOMORROW[8]),
        seed(ANSI_TOMORROW[9]), seed(ANSI_TOMORROW[10]), seed(ANSI_TOMORROW[11]),
        seed(ANSI_TOMORROW[12]), seed(ANSI_TOMORROW[13]), seed(ANSI_TOMORROW[14]),
        seed(ANSI_TOMORROW[15]),
    ]
};

/// Current ANSI color `i` (0..16) as RGB. Cells resolve `Color::Idx(<16)`
/// through this so the terminal body follows the active theme.
#[inline]
pub fn ansi16(i: usize) -> [u8; 3] {
    let c = unpack(S_ANSI[i & 15].load(Ordering::Relaxed));
    [c[0], c[1], c[2]]
}

/// One base theme. Accent is stored separately (it layers on any base) so a
/// theme swap never clobbers the user's accent choice.
#[derive(Clone, Copy)]
pub struct PaletteSurfaces {
    pub pane: [u8; 4],
    pub header: [u8; 4],
    pub sidebar: [u8; 4],
    pub titlebar: Option<[u8; 4]>,
    pub side_panel: Option<[u8; 4]>,
}

impl PaletteSurfaces {
    pub fn titlebar(&self) -> [u8; 4] { self.titlebar.unwrap_or(self.header) }
    pub fn side_panel(&self) -> [u8; 4] { self.side_panel.unwrap_or(self.sidebar) }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub surfaces: Option<PaletteSurfaces>,
    pub bg: [u8; 4],
    pub fg: [u8; 4],
    pub surface: [u8; 4],
    pub surface_hover: [u8; 4],
    pub surface_active: [u8; 4],
    pub border: [u8; 4],
    pub text: [u8; 4],
    pub text_dim: [u8; 4],
    pub text_mute: [u8; 4],
    pub success: [u8; 4],
    pub danger: [u8; 4],
    pub syn_keyword: [u8; 4],
    pub syn_string: [u8; 4],
    pub syn_number: [u8; 4],
    pub syn_comment: [u8; 4],
    pub syn_function: [u8; 4],
    pub syn_type: [u8; 4],
    pub ansi: [[u8; 3]; 16],
    pub ansi_extended: Option<kasa_gridview::palette::ExtendedAnsi>,
}

/// Ghostty default 16 (Tomorrow Night Bright) — the palette kasaterm has always
/// shipped; kept as the dark themes' terminal set so existing screens don't
/// shift. (Moved here from cells.rs when ANSI joined the theme system.)
const ANSI_TOMORROW: [[u8; 3]; 16] = [
    [0x1D, 0x1F, 0x21], [0xCC, 0x66, 0x66], [0xB5, 0xBD, 0x68], [0xF0, 0xC6, 0x74],
    [0x81, 0xA2, 0xBE], [0xB2, 0x94, 0xBB], [0x8A, 0xBE, 0xB7], [0xC5, 0xC8, 0xC6],
    [0x66, 0x66, 0x66], [0xD5, 0x4E, 0x53], [0xB9, 0xCA, 0x4A], [0xE7, 0xC5, 0x47],
    [0x7A, 0xA6, 0xDA], [0xC3, 0x97, 0xD8], [0x70, 0xC0, 0xB1], [0xEA, 0xEA, 0xEA],
];

/// GitHub Light (Primer) — white/bright-white are grey so every slot stays
/// legible on a light background (stock "Tomorrow day" keeps white=#fff which
/// disappears).
const ANSI_GITHUB_LIGHT: [[u8; 3]; 16] = [
    [0x24, 0x29, 0x2E], [0xD7, 0x3A, 0x49], [0x22, 0x86, 0x3A], [0xB0, 0x88, 0x00],
    [0x03, 0x66, 0xD6], [0x6F, 0x42, 0xC1], [0x1B, 0x7C, 0x83], [0x6A, 0x73, 0x7D],
    [0x95, 0x9D, 0xA5], [0xCB, 0x24, 0x31], [0x28, 0xA7, 0x45], [0xDB, 0xAB, 0x09],
    [0x21, 0x88, 0xFF], [0x8A, 0x63, 0xD2], [0x31, 0x92, 0xAA], [0xD1, 0xD5, 0xDA],
];

const DARK: Palette = Palette {
    surfaces: None,
    bg: [37, 44, 53, 255],
    fg: [255, 255, 255, 255],
    surface: [26, 29, 35, 255],
    surface_hover: [48, 56, 67, 255],
    surface_active: [60, 70, 84, 255],
    border: [80, 92, 110, 110],
    text: [236, 238, 243, 255],
    text_dim: [160, 166, 176, 255],
    text_mute: [120, 126, 138, 255],
    success: [63, 185, 80, 255],
    danger: [224, 88, 78, 255],
    syn_keyword: [198, 120, 221, 255],
    syn_string: [152, 195, 121, 255],
    syn_number: [209, 154, 102, 255],
    syn_comment: [106, 115, 130, 255],
    syn_function: [97, 175, 239, 255],
    syn_type: [229, 192, 123, 255],
    ansi_extended: None,
    ansi: ANSI_TOMORROW,
};

const LIGHT: Palette = Palette {
    surfaces: None,
    bg: [247, 248, 250, 255],
    fg: [38, 42, 50, 255],
    surface: [236, 238, 241, 255],
    surface_hover: [228, 231, 236, 255],
    surface_active: [214, 219, 227, 255],
    border: [196, 202, 211, 180],
    text: [28, 32, 38, 255],
    text_dim: [92, 98, 108, 255],
    text_mute: [140, 146, 156, 255],
    success: [38, 148, 64, 255],
    danger: [205, 66, 56, 255],
    syn_keyword: [166, 38, 164, 255],
    syn_string: [72, 150, 70, 255],
    syn_number: [152, 104, 1, 255],
    syn_comment: [160, 166, 176, 255],
    syn_function: [56, 110, 230, 255],
    syn_type: [152, 104, 1, 255],
    ansi_extended: None,
    ansi: ANSI_GITHUB_LIGHT,
};

// ── Preset themes (official palettes) ────────────────────────────────────
// UI tokens are mapped from each theme's canonical role names; ANSI sets are
// the schemes' published terminal palettes.

const CATPPUCCIN_MOCHA: Palette = Palette {
    surfaces: None,
    bg: [0x1E, 0x1E, 0x2E, 255],            // base
    fg: [0xCD, 0xD6, 0xF4, 255],            // text
    surface: [0x18, 0x18, 0x25, 255],       // mantle
    surface_hover: [0x31, 0x32, 0x44, 255], // surface0
    surface_active: [0x45, 0x47, 0x5A, 255], // surface1
    border: [0x6C, 0x70, 0x86, 110],        // overlay0
    text: [0xCD, 0xD6, 0xF4, 255],
    text_dim: [0xA6, 0xAD, 0xC8, 255],      // subtext0
    text_mute: [0x7F, 0x84, 0x9C, 255],     // overlay1
    success: [0xA6, 0xE3, 0xA1, 255],       // green
    danger: [0xF3, 0x8B, 0xA8, 255],        // red
    syn_keyword: [0xCB, 0xA6, 0xF7, 255],   // mauve
    syn_string: [0xA6, 0xE3, 0xA1, 255],    // green
    syn_number: [0xFA, 0xB3, 0x87, 255],    // peach
    syn_comment: [0x7F, 0x84, 0x9C, 255],   // overlay1
    syn_function: [0x89, 0xB4, 0xFA, 255],  // blue
    syn_type: [0xF9, 0xE2, 0xAF, 255],      // yellow
    ansi_extended: None,
    ansi: [
        [0x45, 0x47, 0x5A], [0xF3, 0x8B, 0xA8], [0xA6, 0xE3, 0xA1], [0xF9, 0xE2, 0xAF],
        [0x89, 0xB4, 0xFA], [0xF5, 0xC2, 0xE7], [0x94, 0xE2, 0xD5], [0xBA, 0xC2, 0xDE],
        [0x58, 0x5B, 0x70], [0xF3, 0x8B, 0xA8], [0xA6, 0xE3, 0xA1], [0xF9, 0xE2, 0xAF],
        [0x89, 0xB4, 0xFA], [0xF5, 0xC2, 0xE7], [0x94, 0xE2, 0xD5], [0xA6, 0xAD, 0xC8],
    ],
};

const CATPPUCCIN_LATTE: Palette = Palette {
    surfaces: None,
    bg: [0xEF, 0xF1, 0xF5, 255],            // base
    fg: [0x4C, 0x4F, 0x69, 255],            // text
    surface: [0xE6, 0xE9, 0xEF, 255],       // mantle
    surface_hover: [0xDC, 0xE0, 0xE8, 255], // crust
    surface_active: [0xCC, 0xD0, 0xDA, 255], // surface0
    border: [0xBC, 0xC0, 0xCC, 180],        // surface1
    text: [0x4C, 0x4F, 0x69, 255],
    text_dim: [0x6C, 0x6F, 0x85, 255],      // subtext0
    text_mute: [0x8C, 0x8F, 0xA1, 255],     // overlay1
    success: [0x40, 0xA0, 0x2B, 255],       // green
    danger: [0xD2, 0x0F, 0x39, 255],        // red
    syn_keyword: [0x88, 0x39, 0xEF, 255],   // mauve
    syn_string: [0x40, 0xA0, 0x2B, 255],    // green
    syn_number: [0xFE, 0x64, 0x0B, 255],    // peach
    syn_comment: [0x9C, 0xA0, 0xB0, 255],   // overlay0
    syn_function: [0x1E, 0x66, 0xF5, 255],  // blue
    syn_type: [0xDF, 0x8E, 0x1D, 255],      // yellow
    ansi_extended: None,
    ansi: [
        [0x5C, 0x5F, 0x77], [0xD2, 0x0F, 0x39], [0x40, 0xA0, 0x2B], [0xDF, 0x8E, 0x1D],
        [0x1E, 0x66, 0xF5], [0xEA, 0x76, 0xCB], [0x17, 0x92, 0x99], [0xAC, 0xB0, 0xBE],
        [0x6C, 0x6F, 0x85], [0xD2, 0x0F, 0x39], [0x40, 0xA0, 0x2B], [0xDF, 0x8E, 0x1D],
        [0x1E, 0x66, 0xF5], [0xEA, 0x76, 0xCB], [0x17, 0x92, 0x99], [0xBC, 0xC0, 0xCC],
    ],
};

const GRUVBOX_DARK: Palette = Palette {
    surfaces: None,
    bg: [0x28, 0x28, 0x28, 255],
    fg: [0xEB, 0xDB, 0xB2, 255],
    surface: [0x1D, 0x20, 0x21, 255],       // bg0_h
    surface_hover: [0x3C, 0x38, 0x36, 255], // bg1
    surface_active: [0x50, 0x49, 0x45, 255], // bg2
    border: [0x66, 0x5C, 0x54, 110],        // bg3
    text: [0xEB, 0xDB, 0xB2, 255],          // fg1
    text_dim: [0xBD, 0xAE, 0x93, 255],      // fg3
    text_mute: [0x92, 0x83, 0x74, 255],     // gray
    success: [0xB8, 0xBB, 0x26, 255],       // bright green
    danger: [0xFB, 0x49, 0x34, 255],        // bright red
    syn_keyword: [0xD3, 0x86, 0x9B, 255],   // purple
    syn_string: [0xB8, 0xBB, 0x26, 255],    // green
    syn_number: [0xD7, 0x99, 0x21, 255],    // yellow
    syn_comment: [0x92, 0x83, 0x74, 255],   // gray
    syn_function: [0x83, 0xA5, 0x98, 255],  // blue
    syn_type: [0xFA, 0xBD, 0x2F, 255],      // bright yellow
    ansi_extended: None,
    ansi: [
        [0x28, 0x28, 0x28], [0xCC, 0x24, 0x1D], [0x98, 0x97, 0x1A], [0xD7, 0x99, 0x21],
        [0x45, 0x85, 0x88], [0xB1, 0x62, 0x86], [0x68, 0x9D, 0x6A], [0xA8, 0x99, 0x84],
        [0x92, 0x83, 0x74], [0xFB, 0x49, 0x34], [0xB8, 0xBB, 0x26], [0xFA, 0xBD, 0x2F],
        [0x83, 0xA5, 0x98], [0xD3, 0x86, 0x9B], [0x8E, 0xC0, 0x7C], [0xEB, 0xDB, 0xB2],
    ],
};

const TOKYO_NIGHT: Palette = Palette {
    surfaces: None,
    bg: [0x1A, 0x1B, 0x26, 255],
    fg: [0xC0, 0xCA, 0xF5, 255],
    surface: [0x16, 0x16, 0x1E, 255],
    surface_hover: [0x29, 0x2E, 0x42, 255],
    surface_active: [0x3B, 0x42, 0x61, 255],
    border: [0x3B, 0x42, 0x61, 130],
    text: [0xC0, 0xCA, 0xF5, 255],
    text_dim: [0xA9, 0xB1, 0xD6, 255],
    text_mute: [0x56, 0x5F, 0x89, 255],
    success: [0x9E, 0xCE, 0x6A, 255],
    danger: [0xF7, 0x76, 0x8E, 255],
    syn_keyword: [0xBB, 0x9A, 0xF7, 255],   // magenta
    syn_string: [0x9E, 0xCE, 0x6A, 255],    // green
    syn_number: [0xFF, 0x9E, 0x64, 255],    // orange
    syn_comment: [0x56, 0x5F, 0x89, 255],
    syn_function: [0x7A, 0xA2, 0xF7, 255],  // blue
    syn_type: [0xE0, 0xAF, 0x68, 255],      // yellow
    ansi_extended: None,
    ansi: [
        [0x15, 0x16, 0x1E], [0xF7, 0x76, 0x8E], [0x9E, 0xCE, 0x6A], [0xE0, 0xAF, 0x68],
        [0x7A, 0xA2, 0xF7], [0xBB, 0x9A, 0xF7], [0x7D, 0xCF, 0xFF], [0xA9, 0xB1, 0xD6],
        [0x41, 0x48, 0x68], [0xF7, 0x76, 0x8E], [0x9E, 0xCE, 0x6A], [0xE0, 0xAF, 0x68],
        [0x7A, 0xA2, 0xF7], [0xBB, 0x9A, 0xF7], [0x7D, 0xCF, 0xFF], [0xC0, 0xCA, 0xF5],
    ],
};

const KASA_LIGHT: Palette = Palette {
    bg: [238, 246, 250, 255],
    fg: [34, 55, 68, 255],
    surface: [250, 252, 253, 255],
    surface_hover: [224, 238, 246, 255],
    surface_active: [209, 228, 240, 255],
    border: [172, 197, 214, 180],
    text: [34, 55, 68, 255],
    text_dim: [71, 97, 112, 255],
    text_mute: [92, 115, 128, 255],
    syn_function: [47, 106, 144, 255],
    syn_type: [133, 91, 30, 255],
    ..LIGHT
};

const KASA_DARK: Palette = Palette {
    bg: [19, 30, 40, 255],
    fg: [228, 242, 247, 255],
    surface: [30, 45, 57, 255],
    surface_hover: [42, 60, 73, 255],
    surface_active: [52, 75, 89, 255],
    border: [81, 113, 130, 160],
    text: [228, 242, 247, 255],
    text_dim: [173, 199, 210, 255],
    text_mute: [144, 169, 182, 255],
    syn_function: [134, 191, 232, 255],
    syn_type: [237, 190, 109, 255],
    ..DARK
};

/// 호박색 인광 모니터. `shape: "pixel"` 과 짝이 되라고 만든 팔레트다 — 각진
/// 실루엣과 픽셀 글꼴만으로는 "모서리 없는 다크 테마" 에서 멈추고, 색까지
/// 그 시절을 가리켜야 레트로로 읽힌다.
///
/// 단색으로는 안 갔다. 인광 하나로 화면을 칠하면 그럴싸하지만 ANSI 16색이
/// 전부 같은 호박색이 되어 ls 도 diff 도 못 읽는다. 크롬만 호박으로 묶고
/// 셀 색은 그 시절 하드웨어(CGA/EGA)의 채도로 가져와 구분을 남겼다.
const AMBER_CRT: Palette = Palette {
    surfaces: None,
    // 인광 화면의 검정은 순수 검정이 아니라 미열이 도는 갈색이다.
    bg: [0x1A, 0x13, 0x0C, 255],
    fg: [0xFF, 0xB0, 0x00, 255],
    surface: [0x25, 0x1B, 0x11, 255],
    surface_hover: [0x36, 0x27, 0x17, 255],
    surface_active: [0x48, 0x34, 0x1D, 255],
    border: [0x5E, 0x45, 0x22, 150],
    text: [0xFF, 0xB0, 0x00, 255],
    // 흐린 층을 다른 다크 테마보다 높게 잡았다. 픽셀 글꼴은 획이 1px 이라
    // 같은 명도라도 회색 글꼴보다 훨씬 묽게 보인다 — 첫 값으로는 부제와
    // "listen 중인 포트 없음" 이 배경에 잠겼다.
    text_dim: [0xDB, 0xA2, 0x4A, 255],
    text_mute: [0xA0, 0x76, 0x36, 255],
    success: [0x8F, 0xCF, 0x45, 255],
    danger: [0xFF, 0x5A, 0x33, 255],
    syn_keyword: [0xFF, 0x8C, 0x42, 255],
    syn_string: [0xC2, 0xDC, 0x50, 255],
    syn_number: [0xFF, 0xD9, 0x66, 255],
    syn_comment: [0xA0, 0x76, 0x36, 255],
    syn_function: [0xFF, 0xB0, 0x00, 255],
    syn_type: [0xFF, 0x7A, 0xC8, 255],
    ansi_extended: None,
    ansi: [
        [0x25, 0x1B, 0x11], [0xE8, 0x50, 0x3F], [0x8F, 0xCF, 0x45], [0xFF, 0xB0, 0x00],
        [0x5B, 0x9B, 0xE8], [0xE8, 0x5F, 0xBF], [0x46, 0xC8, 0xD8], [0xE8, 0xD0, 0xA8],
        [0xA0, 0x76, 0x36], [0xFF, 0x74, 0x5C], [0xAD, 0xE0, 0x60], [0xFF, 0xD9, 0x66],
        [0x7C, 0xB5, 0xF5], [0xFF, 0x84, 0xD4], [0x6E, 0xE0, 0xEE], [0xFF, 0xF0, 0xD8],
    ],
};

/// 나쵸네코. 캐릭터 테마와 짝이 되라고 만든 팔레트다 — 나쵸 pane 은 헤더 밴드가
/// `#55D6C2` 이고(`theme-src-nacho/roster.json`, panebridge 의 탭 색과 같은 값),
/// 창 전체를 나쵸로 두고 싶을 때 그 민트가 겉돌지 않는 바닥이 필요하다.
///
/// 바닥을 중성 회색으로 두지 않았다. 민트는 차가운 색이라 미열이 도는 회색 위에
/// 얹으면 서로를 밀어내 액센트가 화면에서 뜬다 — 배경에도 같은 청록기를 옅게
/// 섞어야 한 벌로 읽힌다. 대신 셀 색까지 민트로 묶지는 않았다(AMBER_CRT 가 단색을
/// 피한 것과 같은 이유). 캐릭터가 은발에 청록 눈이라, 함수·링크 자리에는 원화에서
/// 그대로 뽑은 눈 색(`#59AEC8`)을 두어 같은 계열 안에서 단차를 준다.
const NACHO: Palette = Palette {
    surfaces: None,
    bg: [0x15, 0x1B, 0x1D, 255],
    fg: [0xE4, 0xEC, 0xEC, 255],
    surface: [0x1C, 0x24, 0x26, 255],
    surface_hover: [0x25, 0x2F, 0x31, 255],
    surface_active: [0x30, 0x3C, 0x3E, 255],
    border: [0x3C, 0x4B, 0x4D, 130],
    text: [0xE4, 0xEC, 0xEC, 255],
    text_dim: [0xA4, 0xB4, 0xB4, 255],
    text_mute: [0x6E, 0x7E, 0x7F, 255],
    success: [0x7F, 0xD9, 0xA0, 255],
    danger: [0xFF, 0x7B, 0x72, 255],
    syn_keyword: [0x55, 0xD6, 0xC2, 255],   // 나쵸 민트 — 로스터 header_color 와 같은 값
    syn_string: [0xA8, 0xE0, 0xB4, 255],
    syn_number: [0xF2, 0xD6, 0x8A, 255],
    syn_comment: [0x6E, 0x7E, 0x7F, 255],
    syn_function: [0x59, 0xAE, 0xC8, 255],  // 원화에서 뽑은 눈 색
    syn_type: [0xC9, 0xD8, 0xE4, 255],      // 은발
    ansi_extended: None,
    ansi: [
        [0x1C, 0x24, 0x26], [0xFF, 0x7B, 0x72], [0x7F, 0xD9, 0xA0], [0xF2, 0xD6, 0x8A],
        [0x59, 0xAE, 0xC8], [0xC2, 0x9B, 0xE0], [0x55, 0xD6, 0xC2], [0xE4, 0xEC, 0xEC],
        [0x6E, 0x7E, 0x7F], [0xFF, 0x9B, 0x94], [0xA8, 0xE0, 0xB4], [0xFF, 0xE7, 0xAC],
        [0x8A, 0xCB, 0xDD], [0xD8, 0xBA, 0xEE], [0x86, 0xE6, 0xD8], [0xFF, 0xFF, 0xFF],
    ],
};

/// Selectable themes: (settings.json key, display label, palette). "dark" /
/// "light" keep their historical keys so existing settings files keep working.
const GRAPHITE: Palette = Palette {
    bg: [29, 31, 35, 255], fg: [230, 232, 236, 255], text: [230, 232, 236, 255],
    surface: [23, 25, 29, 255], surface_hover: [43, 46, 52, 255], surface_active: [57, 61, 69, 255],
    text_dim: [174, 181, 194, 255], text_mute: [147, 155, 170, 255], border: [93, 99, 111, 180],
    ..DARK
};
const INK: Palette = Palette {
    bg: [22, 32, 43, 255], fg: [220, 230, 239, 255], text: [220, 230, 239, 255],
    surface: [16, 26, 37, 255], surface_hover: [35, 51, 64, 255], surface_active: [46, 66, 81, 255],
    text_dim: [164, 187, 205, 255], text_mute: [144, 165, 181, 255], border: [76, 100, 117, 180],
    ..DARK
};
const PAPER: Palette = Palette {
    bg: [249, 246, 239, 255], fg: [48, 45, 39, 255], text: [48, 45, 39, 255],
    surface: [240, 235, 224, 255], surface_hover: [231, 224, 210, 255], surface_active: [217, 207, 188, 255],
    text_dim: [107, 100, 87, 255], text_mute: [113, 105, 91, 255], border: [181, 171, 153, 180],
    ..LIGHT
};
const MIST: Palette = Palette {
    bg: [240, 246, 243, 255], fg: [32, 49, 43, 255], text: [32, 49, 43, 255],
    surface: [228, 239, 233, 255], surface_hover: [216, 230, 222, 255], surface_active: [199, 217, 206, 255],
    text_dim: [81, 105, 94, 255], text_mute: [93, 111, 103, 255], border: [154, 178, 165, 180],
    ..LIGHT
};

impl Palette {
    pub fn surface_colors(&self) -> PaletteSurfaces {
        self.surfaces.unwrap_or(PaletteSurfaces {
            pane: self.bg, header: self.bg, sidebar: lerp(self.bg, self.surface_hover, 0.5),
            titlebar: None, side_panel: None,
        })
    }
}

const FROST_LIGHT: Palette = Palette {
    surfaces: Some(PaletteSurfaces {
        pane: [247,249,253,255], header: [241,245,251,255],
        sidebar: [250,252,255,255], titlebar: Some([234,240,248,255]),
        side_panel: Some([255,255,255,255]),
    }),
    bg: [234,240,248,255], fg: [36,52,77,255],
    surface: [255,255,255,255], surface_hover: [241,245,251,255],
    surface_active: [220,232,248,255], border: [191,204,221,180],
    text: [36,52,77,255], text_dim: [82,101,127,255], text_mute: [95,112,135,255],
    ..LIGHT
};

const FROST_DARK: Palette = Palette {
    surfaces: Some(PaletteSurfaces {
        pane: [19,27,40,255], header: [27,38,56,255],
        sidebar: [25,36,52,255], titlebar: Some([24,33,49,255]),
        side_panel: Some([34,46,66,255]),
    }),
    bg: [24,33,49,255], fg: [238,244,255,255],
    surface: [34,46,66,255], surface_hover: [43,58,81,255],
    surface_active: [58,78,107,255], border: [70,89,118,180],
    text: [238,244,255,255], text_dim: [165,184,210,255], text_mute: [145,165,193,255],
    ..DARK
};

/// 공개된 터미널 색 배합(모두 MIT)을 앱 색 자리에 옮긴 것. 글자색 넷은 `(본문, 화면 글자, 흐린 글자, 더 흐린 글자)`,
/// 판 넷은 `(바탕, 판, 올림, 눌림)` 이다. 화면 글자는 배합의 본문색이 판 위에서 흐리면 한 단계 진한 색을 쓴다.
const fn scheme(plates: [u32; 4], inks: [u32; 4], border: u32, ansi: [u32; 16]) -> Palette {
    const fn rgb(v: u32) -> [u8; 3] { [(v >> 16) as u8, (v >> 8) as u8, v as u8] }
    const fn rgba(v: u32, a: u8) -> [u8; 4] { let [r, g, b] = rgb(v); [r, g, b, a] }
    let mut slots = [[0; 3]; 16];
    let mut i = 0;
    while i < 16 { slots[i] = rgb(ansi[i]); i += 1; }
    Palette {
        surfaces: None,
        bg: rgba(plates[0], 255), surface: rgba(plates[1], 255),
        surface_hover: rgba(plates[2], 255), surface_active: rgba(plates[3], 255),
        fg: rgba(inks[0], 255), text: rgba(inks[1], 255), text_dim: rgba(inks[2], 255), text_mute: rgba(inks[3], 255),
        border: rgba(border, 140),
        success: rgba(ansi[2], 255), danger: rgba(ansi[1], 255),
        syn_keyword: rgba(ansi[5], 255), syn_string: rgba(ansi[2], 255), syn_number: rgba(ansi[3], 255),
        syn_comment: rgba(inks[3], 255), syn_function: rgba(ansi[4], 255), syn_type: rgba(ansi[6], 255),
        ansi: slots, ansi_extended: None,
    }
}

const NORD: Palette = scheme(
    [0x2E3440, 0x272C36, 0x3B4252, 0x434C5E], [0xD8DEE9, 0xECEFF4, 0xB6C0D2, 0x8F9BB0], 0x4C566A,
    [0x3B4252, 0xBF616A, 0xA3BE8C, 0xEBCB8B, 0x81A1C1, 0xB48EAD, 0x88C0D0, 0xE5E9F0,
     0x4C566A, 0xBF616A, 0xA3BE8C, 0xEBCB8B, 0x81A1C1, 0xB48EAD, 0x8FBCBB, 0xECEFF4]);
const DRACULA: Palette = scheme(
    [0x282A36, 0x21222C, 0x343746, 0x44475A], [0xF8F8F2, 0xF8F8F2, 0xB9BDD6, 0x8E96BC], 0x6272A4,
    [0x21222C, 0xFF5555, 0x50FA7B, 0xF1FA8C, 0xBD93F9, 0xFF79C6, 0x8BE9FD, 0xF8F8F2,
     0x6272A4, 0xFF6E6E, 0x69FF94, 0xFFFFA5, 0xD6ACFF, 0xFF92DF, 0xA4FFFF, 0xFFFFFF]);
const ROSE_PINE: Palette = scheme(
    [0x191724, 0x13111C, 0x26233A, 0x403D52], [0xE0DEF4, 0xE0DEF4, 0xB0ADC8, 0x908CAA], 0x524F67,
    [0x26233A, 0xEB6F92, 0x31748F, 0xF6C177, 0x9CCFD8, 0xC4A7E7, 0xEBBCBA, 0xE0DEF4,
     0x6E6A86, 0xEB6F92, 0x31748F, 0xF6C177, 0x9CCFD8, 0xC4A7E7, 0xEBBCBA, 0xE0DEF4]);
const EVERFOREST_DARK: Palette = scheme(
    [0x2D353B, 0x232A2E, 0x3D484D, 0x475258], [0xD3C6AA, 0xDDD2B8, 0xB3B8A8, 0x9DA9A0], 0x56635F,
    [0x475258, 0xE67E80, 0xA7C080, 0xDBBC7F, 0x7FBBB3, 0xD699B6, 0x83C092, 0xD3C6AA,
     0x859289, 0xE67E80, 0xA7C080, 0xDBBC7F, 0x7FBBB3, 0xD699B6, 0x83C092, 0xDDD2B8]);
const KANAGAWA: Palette = scheme(
    [0x1F1F28, 0x16161D, 0x2A2A37, 0x363646], [0xDCD7BA, 0xDCD7BA, 0xB4B09C, 0x938F84], 0x54546D,
    [0x16161D, 0xC34043, 0x76946A, 0xC0A36E, 0x7E9CD8, 0x957FB8, 0x6A9589, 0xC8C093,
     0x727169, 0xE82424, 0x98BB6C, 0xE6C384, 0x7FB4CA, 0x938AA9, 0x7AA89F, 0xDCD7BA]);
const ONE_DARK: Palette = scheme(
    [0x282C34, 0x21252B, 0x323842, 0x3E4451], [0xABB2BF, 0xD7DAE0, 0xA9B1C0, 0x858E9E], 0x5C6370,
    [0x3F4451, 0xE06C75, 0x98C379, 0xE5C07B, 0x61AFEF, 0xC678DD, 0x56B6C2, 0xD7DAE0,
     0x5C6370, 0xE06C75, 0x98C379, 0xE5C07B, 0x61AFEF, 0xC678DD, 0x56B6C2, 0xE6E6E6]);
const SOLARIZED_DARK: Palette = scheme(
    [0x002B36, 0x00212B, 0x073642, 0x0F4858], [0x93A1A1, 0xDDE4DC, 0xA3B1B1, 0x839496], 0x586E75,
    [0x073642, 0xDC322F, 0x859900, 0xB58900, 0x268BD2, 0xD33682, 0x2AA198, 0xEEE8D5,
     0x586E75, 0xCB4B16, 0x859900, 0xB58900, 0x839496, 0x6C71C4, 0x93A1A1, 0xFDF6E3]);
const ROSE_PINE_DAWN: Palette = scheme(
    [0xFAF4ED, 0xF2E9E1, 0xEBE2DB, 0xDFDAD9], [0x575279, 0x4B466B, 0x66627F, 0x7A758F], 0xCECACD,
    [0x575279, 0xB4637A, 0x286983, 0xB5721B, 0x56949F, 0x907AA9, 0xB9625F, 0x797593,
     0x9893A5, 0xB4637A, 0x286983, 0xEA9D34, 0x56949F, 0x907AA9, 0xD7827E, 0x575279]);
const EVERFOREST_LIGHT: Palette = scheme(
    [0xFDF6E3, 0xF4F0D9, 0xEFEBD4, 0xE0DCC7], [0x5C6A72, 0x434F55, 0x5F6B63, 0x717E72], 0xBDC3AF,
    [0x5C6A72, 0xD5423F, 0x6F8300, 0xA97800, 0x2F7FA8, 0xC0508F, 0x2A8A65, 0x708089,
     0x939F91, 0xF85552, 0x8DA101, 0xDFA000, 0x3A94C5, 0xDF69BA, 0x35A77C, 0x5C6A72]);
const GRUVBOX_LIGHT: Palette = scheme(
    [0xFBF1C7, 0xF2E5BC, 0xEBDBB2, 0xD5C4A1], [0x3C3836, 0x3C3836, 0x5C5048, 0x73675C], 0xBDAE93,
    [0x3C3836, 0xCC241D, 0x7C7A12, 0xB57614, 0x458588, 0xB16286, 0x5B8A60, 0x7C6F64,
     0x928374, 0x9D0006, 0x79740E, 0xB57614, 0x076678, 0x8F3F71, 0x427B58, 0x3C3836]);
const SOLARIZED_LIGHT: Palette = scheme(
    [0xFDF6E3, 0xEEE8D5, 0xE6DFCB, 0xD8D1BC], [0x586E75, 0x073642, 0x4C6067, 0x627579], 0xBFB99F,
    [0x073642, 0xDC322F, 0x728300, 0xA57C00, 0x268BD2, 0xD33682, 0x22867F, 0x657B83,
     0x93A1A1, 0xCB4B16, 0x859900, 0xB58900, 0x657B83, 0x6C71C4, 0x2AA198, 0x586E75]);
const ONE_LIGHT: Palette = scheme(
    [0xFAFAFA, 0xF0F0F1, 0xE8E8EA, 0xD9DADD], [0x383A42, 0x383A42, 0x5B5E69, 0x72757F], 0xC8C9CD,
    [0x383A42, 0xE45649, 0x40893F, 0xA87200, 0x4078F2, 0xA626A4, 0x0177A8, 0x696C77,
     0xA0A1A7, 0xCA1243, 0x50A14F, 0xC18401, 0x4078F2, 0xA626A4, 0x0184BC, 0x383A42]);
const TOKYO_NIGHT_DAY: Palette = scheme(
    [0xE1E2E7, 0xD0D5E3, 0xD6D9E2, 0xC1C8DC], [0x3760BF, 0x2E3C64, 0x4C5A88, 0x626C95], 0xA8AECB,
    [0x2E3C64, 0xC64343, 0x587539, 0x8C6C3E, 0x2E7DE9, 0x7847BD, 0x007197, 0x6172B0,
     0xA1A6C5, 0xF52A65, 0x587539, 0x8C6C3E, 0x2E7DE9, 0x9854F1, 0x007197, 0x3760BF]);

pub const THEME_PRESETS: &[(&str, &str, &Palette)] = &[
    ("frost-light", "Frost Light", &FROST_LIGHT),
    ("frost-dark", "Frost Dark", &FROST_DARK),
    ("dark", "Dark", &DARK),
    ("light", "Light", &LIGHT),
    ("graphite", "Graphite", &GRAPHITE),
    ("ink", "Ink", &INK),
    ("paper", "Paper", &PAPER),
    ("mist", "Mist", &MIST),
    ("catppuccin-mocha", "Catppuccin Mocha", &CATPPUCCIN_MOCHA),
    ("catppuccin-latte", "Catppuccin Latte", &CATPPUCCIN_LATTE),
    ("gruvbox-dark", "Gruvbox Dark", &GRUVBOX_DARK),
    ("tokyo-night", "Tokyo Night", &TOKYO_NIGHT),
    ("kasa-light", "KASA Light", &KASA_LIGHT),
    ("kasa-dark", "KASA Dark", &KASA_DARK),
    ("amber-crt", "Amber CRT", &AMBER_CRT),
    ("nacho", "Nachoneko", &NACHO),
    ("nord", "Nord", &NORD),
    ("dracula", "Dracula", &DRACULA),
    ("rose-pine", "Rosé Pine", &ROSE_PINE),
    ("everforest-dark", "Everforest Dark", &EVERFOREST_DARK),
    ("kanagawa", "Kanagawa", &KANAGAWA),
    ("one-dark", "One Dark", &ONE_DARK),
    ("solarized-dark", "Solarized Dark", &SOLARIZED_DARK),
    ("rose-pine-dawn", "Rosé Pine Dawn", &ROSE_PINE_DAWN),
    ("everforest-light", "Everforest Light", &EVERFOREST_LIGHT),
    ("gruvbox-light", "Gruvbox Light", &GRUVBOX_LIGHT),
    ("solarized-light", "Solarized Light", &SOLARIZED_LIGHT),
    ("one-light", "One Light", &ONE_LIGHT),
    ("tokyo-night-day", "Tokyo Night Day", &TOKYO_NIGHT_DAY),
];

/// 테마 키(프리셋 키 또는 `custom:<slug>`)의 팔레트. 모르는 키는 `None`.
pub(crate) fn palette_of(settings: &serde_json::Value, key: &str) -> Option<Palette> {
    if let Some((_, _, palette)) = THEME_PRESETS.iter().find(|(k, _, _)| *k == key) {
        return Some(**palette);
    }
    let list = custom_themes(settings);
    find_custom(&list, custom_key(key)?).map(custom_palette)
}

impl Palette {
    /// 밝은 화면에 둘 팔레트인가 — 설정의 밝은·어두운 줄과 시스템 자리가 같은 답을 쓴다.
    pub(crate) fn is_light(&self) -> bool { is_light(self.surface_colors().pane) }
}

/// 지금 store_palette 가 화면 밖 쓰기를 하지 않는 호출에서 불렸나. OS 색 패널의
/// 미리보기와 독립 Viewer 시작은 원자 색 슬롯만 필요하고, Claude 설정 파일은
/// 건드리면 안 된다. 미리보기는 손을 뗄 때 진짜 커밋이 같은 값을 다시 적용한다.
static PREVIEWING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static VIEWER_CHROME: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static EXTENDED_ANSI: std::sync::RwLock<Option<std::sync::Arc<kasa_gridview::palette::ExtendedAnsi>>> =
    std::sync::RwLock::new(None);

pub(crate) fn extended_ansi() -> Option<std::sync::Arc<kasa_gridview::palette::ExtendedAnsi>> {
    EXTENDED_ANSI.read().ok()?.clone()
}

fn store_palette(p: &Palette) {
    if let Ok(mut extended) = EXTENDED_ANSI.write() {
        if extended.as_deref() != p.ansi_extended.as_ref() {
            *extended = p.ansi_extended.map(std::sync::Arc::new);
        }
    }
    S_BG.store(pack(p.bg), Ordering::Relaxed);
    let surfaces = p.surface_colors();
    S_PANE_BG.store(pack(surfaces.pane), Ordering::Relaxed);
    S_HEADER_BG.store(pack(surfaces.header), Ordering::Relaxed);
    S_SIDEBAR_BG.store(pack(surfaces.sidebar), Ordering::Relaxed);
    S_TITLEBAR_BG.store(pack(surfaces.titlebar()), Ordering::Relaxed);
    S_SIDE_PANEL_BG.store(pack(surfaces.side_panel()), Ordering::Relaxed);
    S_FG.store(pack(p.fg), Ordering::Relaxed);
    S_SURFACE.store(pack(p.surface), Ordering::Relaxed);
    S_SURFACE_HOVER.store(pack(p.surface_hover), Ordering::Relaxed);
    S_SURFACE_ACTIVE.store(pack(p.surface_active), Ordering::Relaxed);
    S_BORDER.store(pack(p.border), Ordering::Relaxed);
    S_TEXT.store(pack(p.text), Ordering::Relaxed);
    S_TEXT_DIM.store(pack(p.text_dim), Ordering::Relaxed);
    S_TEXT_MUTE.store(pack(p.text_mute), Ordering::Relaxed);
    S_SUCCESS.store(pack(p.success), Ordering::Relaxed);
    S_DANGER.store(pack(p.danger), Ordering::Relaxed);
    S_SYN_KEYWORD.store(pack(p.syn_keyword), Ordering::Relaxed);
    S_SYN_STRING.store(pack(p.syn_string), Ordering::Relaxed);
    S_SYN_NUMBER.store(pack(p.syn_number), Ordering::Relaxed);
    S_SYN_COMMENT.store(pack(p.syn_comment), Ordering::Relaxed);
    S_SYN_FUNCTION.store(pack(p.syn_function), Ordering::Relaxed);
    S_SYN_TYPE.store(pack(p.syn_type), Ordering::Relaxed);
    for (i, c) in p.ansi.iter().enumerate() {
        S_ANSI[i].store(pack([c[0], c[1], c[2], 255]), Ordering::Relaxed);
    }
    // pane 안에서 도는 TUI 도 같은 색을 봐야 한다. 이 셋(fg/bg/cursor)이 OSC
    // 10/11/12 질의의 답이 되고, Claude Code 의 `theme: auto` 는 그 배경색으로
    // 밝은 테마와 어두운 테마를 가른다 — 안 넘기면 라이트로 바꿔도 안쪽만 어둡다.
    // 화면 커서는 활성 pane의 캐릭터색을 프레임마다 직접 고른다. 여기 값은
    // 캐릭터가 없는 셸과 OSC 12 응답의 테마 폴백뿐이다. 예전 수동 커서색 키는
    // 남아 있어도 읽지 않아, 캐릭터를 바꿨는데 옛 색이 붙는 일을 막는다.
    let host_cursor = {
        if is_light(surfaces.pane) { [p.fg[0], p.fg[1], p.fg[2]] } else { p.ansi[7] }
    };
    let visible_cursor = {
        let c = accent();
        [c[0], c[1], c[2]]
    };
    S_CURSOR.store(
        pack([visible_cursor[0], visible_cursor[1], visible_cursor[2], 255]),
        Ordering::Relaxed,
    );
    kasa_pty::set_host_colors(
        (surfaces.pane[0], surfaces.pane[1], surfaces.pane[2]),
        (p.fg[0], p.fg[1], p.fg[2]),
        (host_cursor[0], host_cursor[1], host_cursor[2]),
    );
    // Accent intentionally not touched here — see set_accent.
    //
    // pane 안에서 **이미 도는** Claude Code 까지 따라오게 하는 건 호스트 색
    // 응답이 아니라 이쪽이다 — 설정 파일을 고쳐 쓰면 Claude 가 감시하다 즉시
    // 리로드한다. 팔레트가 실제로 갈리는 지점은 여기뿐이라(프리셋·custom·
    // system 폴링 전부 통과) 훅도 여기 하나면 된다.
    // 미리보기(색 패널 드래그) 중에는 건너뛴다 — 이 한 줄이 claude 설정 파일과
    // 커스텀 테마 파일을 굽는다.
    refresh_grounds();
    if !PREVIEWING.load(Ordering::Relaxed) {
        crate::socket::sync_claude_theme(is_light(surfaces.pane));
    }
}

/// 지금 보는 기기의 색(0x00RRGGBB)과 켜짐(최상위 비트), 유리 창(그다음 비트). 사이드바와 창이 이 색 하나로 물든다.
static DEVICE_WASH: AtomicU32 = AtomicU32::new(0);
/// 고른 입히기([`crate::device_tint::DeviceTint::packed`]).
static DEVICE_TINT: AtomicU32 = AtomicU32::new(0);
/// 물든 바탕 넷 — 사이드바·창 바탕·칸·칸 머리. 글자 칸마다 읽혀서 색 계산은 바뀔 때 한 번만 한다.
static GROUNDS: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];

/// 기기가 하나뿐이면 `None` — 가를 것이 없다.
pub(crate) fn set_device_wash(color: Option<[u8; 4]>, glass: bool) {
    let packed = color.map_or(0, |c| 1 << 31 | u32::from(glass) << 30 | u32::from(c[0]) << 16 | u32::from(c[1]) << 8 | u32::from(c[2]));
    if DEVICE_WASH.swap(packed, Ordering::Relaxed) != packed { refresh_grounds(); }
}

pub(crate) fn set_device_tint(tint: crate::device_tint::DeviceTint) {
    if DEVICE_TINT.swap(tint.packed(), Ordering::Relaxed) != tint.packed() { refresh_grounds(); }
}

fn refresh_grounds() {
    let packed = DEVICE_WASH.load(Ordering::Relaxed);
    let color = (packed != 0).then_some([(packed >> 16) as u8, (packed >> 8) as u8, packed as u8, 255]);
    let grounds = grounds_of(color, packed & (1 << 30) != 0);
    for (slot, color) in GROUNDS.iter().zip([grounds.rooms, grounds.window, grounds.pane, grounds.header]) {
        slot.store(pack(color), Ordering::Relaxed);
    }
}

/// 한 기기의 색으로 물든 바탕들.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Grounds {
    pub rooms: [u8; 4],
    pub window: [u8; 4],
    pub pane: [u8; 4],
    pub header: [u8; 4],
}

fn grounds_of(color: Option<[u8; 4]>, glass: bool) -> Grounds {
    use crate::device_tint::{DeviceTint, Reach};
    let plain = Grounds { rooms: panel_bg(), window: titlebar_bg(), pane: pane_base(), header: header_base() };
    let tint = DeviceTint::unpacked(DEVICE_TINT.load(Ordering::Relaxed));
    let Some(color) = color.filter(|_| tint.reach != Reach::Off) else { return plain };
    let light = current_is_light();
    let shade = tint.shade();
    // (어두울 때 밝기, 밝을 때 밝기, 색의 진하기). 유리는 뒤의 회색에 절반이 묻혀 그만큼 진하게 얹는다.
    let wash = |base, dark: f32, bright: f32, chroma: f32, glass: bool| {
        let level = if light { bright * (1.0 + 0.04 * shade) } else { dark * (1.0 + 0.25 * shade) };
        washed(base, color, level, chroma * if light { 1.15 } else { 1.0 } * if glass { 1.35 } else { 1.0 }, light)
    };
    let (depth, pane) = (DeviceTint::strength(tint.depth), DeviceTint::strength(tint.pane));
    let rooms = wash(plain.rooms, 0.86, 0.95, 0.046 * depth, glass);
    if tint.reach == Reach::Sidebar { return Grounds { rooms, ..plain }; }
    Grounds {
        rooms,
        window: wash(plain.window, 0.70, 0.92, 0.044 * depth, glass),
        pane: wash(plain.pane, 0.80, 0.985, 0.028 * pane, false),
        header: wash(plain.header, 0.80, 0.985, 0.028 * pane, false),
    }
}

/// 바탕을 `tint` 의 색조로 옮긴다. 색을 섞으면 회색이 끼어 흙빛으로 탁해져서, 밝기(`level` 배)와 색조를 따로 정한다.
/// `chroma` 가 0 에 가까우면 본디 바탕으로 돌아간다.
fn washed(base: [u8; 4], tint: [u8; 4], level: f32, chroma: f32, light: bool) -> [u8; 4] {
    let [l, base_a, base_b] = to_oklab(base);
    let [_, a, b] = to_oklab(tint);
    let mut hue = b.atan2(a);
    if !light {
        // 어두운 색은 푸른 보라(285도) 쪽으로 조금 돌려야 맑다. 그대로 어둡게만 하면 민트는 숲색, 살구는 흙색이 된다.
        let turn = (285.0 - hue.to_degrees() + 540.0).rem_euclid(360.0) - 180.0;
        hue += (turn * 0.2).to_radians();
    }
    // 회색을 고른 기기는 색조가 없다.
    let chroma = chroma * (a.hypot(b) / 0.05).min(1.0);
    let sway = (chroma / 0.02).min(1.0);
    let l = (l * (1.0 + (level - 1.0) * sway)).min(if light { 0.99 } else { 1.0 });
    let at = |chroma: f32| [l, base_a * (1.0 - sway) + hue.cos() * chroma, base_b * (1.0 - sway) + hue.sin() * chroma];
    // 화면이 못 내는 색은 한 채널이 0 으로 잘려 색조가 틀어진다 — 낼 수 있는 데까지 옅게 한다. 민트가 어두운 데서 가장 먼저 걸린다.
    let mut chroma = chroma;
    while chroma > 0.004 && light_of(at(chroma)).iter().any(|v| !(0.0008..=1.0).contains(v)) { chroma *= 0.95; }
    from_oklab(at(chroma), base[3])
}

/// 밝기와 색조가 눈에 보이는 대로 갈리는 색 공간(OKLab)으로.
fn to_oklab(c: [u8; 4]) -> [f32; 3] {
    let [r, g, b] = [c[0], c[1], c[2]].map(|v| {
        let v = f32::from(v) / 255.0;
        if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    });
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// 색 공간의 한 점을 빛의 양으로. 0..=1 을 벗어나면 화면이 못 내는 색이다.
fn light_of([l, a, b]: [f32; 3]) -> [f32; 3] {
    let [l, m, s] = [
        l + 0.396_337_78 * a + 0.215_803_76 * b,
        l - 0.105_561_346 * a - 0.063_854_17 * b,
        l - 0.089_484_18 * a - 1.291_485_5 * b,
    ].map(|v| v * v * v);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

fn from_oklab(lab: [f32; 3], alpha: u8) -> [u8; 4] {
    let [r, g, b] = light_of(lab).map(|v| {
        let v = v.clamp(0.0, 1.0);
        let v = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (v * 255.0).round() as u8
    });
    [r, g, b, alpha]
}

fn ground(slot: usize) -> [u8; 4] {
    match GROUNDS[slot].load(Ordering::Relaxed) {
        // 팔레트가 아직 안 실렸다.
        0 => [panel_bg(), titlebar_bg(), pane_base(), header_base()][slot],
        packed => unpack(packed),
    }
}

/// 방 목록이 앉는 사이드바 바탕.
pub(crate) fn rooms_bg() -> [u8; 4] { ground(0) }

/// 칸 둘레로 보이는 창 바탕. 사이드바와 한 색이면 경계가 사라져 더 어둡다.
pub(crate) fn window_ground() -> [u8; 4] { ground(1) }

/// 곁 기둥(칸 안내)의 바탕 — 물들었으면 사이드바와 같은 색이다.
pub(crate) fn side_ground() -> [u8; 4] {
    if tint_depth_of(rooms_bg()).is_some() { rooms_bg() } else { side_panel_bg() }
}

/// 파일트리 기둥의 바탕 — 물든 창에서는 칸과 같은 색이다. 사이드바와 같은 색이면 두 기둥이 한 덩어리로 보인다.
pub(crate) fn tree_ground() -> [u8; 4] {
    if tint_depth_of(rooms_bg()).is_some() { pane_bg() } else { panel_bg() }
}

/// 그 바탕에 파인 입력칸. 팔레트의 `surface` 는 물들지 않아 물든 바탕에서 혼자 검거나 잿빛으로 튄다.
pub(crate) fn field_on(base: [u8; 4], active: bool) -> [u8; 4] {
    if active { return raised_on(base, false); }
    if current_is_light() { lerp(base, [255, 255, 255, 255], 0.55) } else { lerp(base, [0, 0, 0, 255], 0.3) }
}

/// 그 바탕이 기기 색으로 물든 것이면 고른 진하기.
pub(crate) fn tint_depth_of(color: [u8; 4]) -> Option<u8> {
    let washed = {
        let (rooms, window) = (ground(0), ground(1));
        rooms != panel_bg() && color == rooms || window != titlebar_bg() && color == window || rooms != panel_bg() && color == ground(2)
    };
    washed.then(|| crate::device_tint::DeviceTint::unpacked(DEVICE_TINT.load(Ordering::Relaxed)).depth)
}

/// 터미널 본문 바탕. 물들지 않은 팔레트 값은 [`pane_base`] 다.
pub(crate) fn pane_bg() -> [u8; 4] { ground(2) }

/// 칸 머리 바탕.
pub(crate) fn header_bg() -> [u8; 4] { ground(3) }

/// 그 색을 고르면 물들 바탕들 — 설정의 예시 그림이 지금 보는 기기와 상관없이 같은 계산을 쓴다.
pub(crate) fn device_grounds(tint: [u8; 4]) -> Grounds { grounds_of(Some(tint), false) }

/// 방 목록의 칸 바탕. 밝은 테마의 칸은 흰 쪽으로 떠오른다 — 글자색을 섞으면 바탕과 같은 회색이라 칸이 안 보인다.
pub(crate) fn seat_ground(raised: f32) -> [u8; 4] {
    let base = rooms_bg();
    if current_is_light() { lerp(base, [255, 255, 255, base[3]], 0.5 + 3.4 * raised) } else { lerp(base, text(), raised) }
}

/// 초점 없는 칸 바탕이 물러나는 색 — 창 바탕이다. 칸과 창 바탕이 같은 테마에서는 끝까지 올려도 그대로라, 그때는 조금 어둡게 간다.
pub(crate) fn receded_ground() -> [u8; 4] {
    recede_toward(pane_bg(), window_ground())
}

fn recede_toward(pane: [u8; 4], window: [u8; 4]) -> [u8; 4] {
    let apart = (0..3).map(|i| u32::from(pane[i].abs_diff(window[i]))).sum::<u32>();
    if apart >= 24 { return window; }
    let keep = if is_light(pane) { 90 } else { 72 };
    [0, 1, 2, 3].map(|i| if i == 3 { pane[3] } else { (u32::from(pane[i]) * keep / 100) as u8 })
}


/// 배경이 밝은 쪽인가. ITU-R BT.601 휘도 — 사람이 느끼는 밝기에 맞춰 녹색에
/// 가중치를 준다. 단순 평균은 순수 파랑(#0000FF)을 밝다고 판정한다.
fn is_light(bg: [u8; 4]) -> bool {
    let l = 0.299 * f32::from(bg[0]) + 0.587 * f32::from(bg[1]) + 0.114 * f32::from(bg[2]);
    l > 128.0
}

/// 지금 팔레트가 라이트인가 — 테마 플립 감지(실행 중 claude 재테마)가 틱마다
/// 비교하는 값. `is_light` 판정과 같은 축을 쓰므로 `sync_claude_theme` 이 쓰는
/// 명암과 절대 어긋나지 않는다.
pub(crate) fn current_is_light() -> bool {
    is_light(pane_base())
}

/// 지금 팔레트가 서야 할 **창 테마**. OS 는 이 값 하나로 자기가 그리는 언저리를
/// 칠한다 — Windows 의 스크롤바·시스템 팝업·IME 후보창, 맥의 타이틀바 글자색.
/// 그 언저리만 앱 안쪽과 반대편에 서면 거기만 딴 세상처럼 뜬다.
///
/// 판정을 `current_is_light` 와 같은 축(BT.601 휘도)에 걸어 두는 게 요점이다.
/// 커스텀 팔레트도 프리셋도 따로 등록할 것 없이 배경색 하나로 갈린다.
pub(crate) fn window_theme() -> winit::window::Theme {
    if is_light(titlebar_bg()) {
        winit::window::Theme::Light
    } else {
        winit::window::Theme::Dark
    }
}

/// Accent presets offered in the settings screen; first is the default blue.
pub const ACCENT_PRESETS: &[(&str, [u8; 4])] = &[
    ("blue", [47, 111, 212, 255]),
    ("green", [63, 170, 90, 255]),
    ("orange", [228, 140, 60, 255]),
    ("purple", [168, 118, 228, 255]),
    ("pink", [228, 100, 160, 255]),
];

pub(crate) fn normalized_accent(value: &str) -> Option<String> {
    let value = value.trim();
    if let Some((name, _)) = ACCENT_PRESETS.iter().find(|(name, _)| *name == value) {
        Some((*name).to_string())
    } else {
        parse_hex(value).map(hex_str)
    }
}

pub fn accent_color(value: &str) -> [u8; 4] {
    if let Some(rgb) = parse_hex(value) { return [rgb[0], rgb[1], rgb[2], 255]; }
    ACCENT_PRESETS.iter().find(|(name, _)| *name == value)
        .map(|(_, color)| *color).unwrap_or(ACCENT_PRESETS[0].1)
}

pub fn accent_name() -> String {
    let color = accent();
    ACCENT_PRESETS.iter().find(|(_, c)| *c == color)
        .map(|(name, _)| (*name).to_string())
        .unwrap_or_else(|| hex_str([color[0], color[1], color[2]]))
}

pub(crate) fn preview_accent(rgb: [u8; 3]) {
    let value = pack([rgb[0], rgb[1], rgb[2], 255]);
    S_ACCENT.store(value, Ordering::Relaxed);
    S_CURSOR.store(value, Ordering::Relaxed);
}

/// Active theme key ("dark", "catppuccin-mocha", "custom:<slug>"…) for the
/// settings screen's selected state. Colors alone can't tell presets apart, so
/// the key is tracked at set time.
///
/// 문자열을 소유하는 이유: 커스텀 팔레트 키는 설정 파일에서 읽은 slug 를 달고
/// 태어나(`custom:midnight`) 컴파일 시점에 존재하지 않는다.
static CURRENT_THEME: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn theme_name() -> String {
    CURRENT_THEME
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_else(|| "dark".to_string())
}

fn set_current(key: &str) {
    if let Ok(mut g) = CURRENT_THEME.lock() {
        *g = Some(key.to_string());
    }
}

/// OS 가 지금 밝은 모드인가. 판단이 안 서면 `None` — 그때는 다크로 둔다(이 앱의
/// 원래 모습이고, 모르는 상태에서 화면을 하얗게 뒤집는 것보다 낫다).
///
/// macOS 는 창이 아니라 **시스템 설정 자체**를 읽는다. `window.theme()` 을 쓰면
/// 우리가 창마다 `with_theme(Theme::Dark)` 로 장식을 고정해 둔 값이 되돌아와,
/// 시스템이 무엇이든 항상 다크라고 답한다.
#[cfg(target_os = "macos")]
pub(crate) fn system_is_light() -> Option<bool> {
    use objc2_foundation::{NSString, NSUserDefaults};
    // AppleInterfaceStyle 은 다크일 때만 "Dark" 로 있고, 라이트면 키가 아예 없다.
    let key = NSString::from_str("AppleInterfaceStyle");
    let style = NSUserDefaults::standardUserDefaults().stringForKey(&key);
    Some(!style.is_some_and(|s| s.to_string().eq_ignore_ascii_case("Dark")))
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn system_is_light() -> Option<bool> {
    // 다른 플랫폼은 창에서 받아 온 값을 쓴다 — handler 가 winit 의 theme 을
    // 여기 넣어 준다(Windows 는 그 경로가 레지스트리를 본다).
    let v = SYSTEM_IS_LIGHT.load(Ordering::Relaxed);
    (v != 0).then(|| v == 2)
}

/// `system_is_light` 의 비-macOS 백업 저장소. 0=모름, 1=다크, 2=라이트.
static SYSTEM_IS_LIGHT: AtomicU32 = AtomicU32::new(0);

/// `system` 모드일 때 **마지막으로 적용한** 해석 결과(0=dark, 1=light). 폴링이
/// 이것과 지금 OS 값을 비교해 바뀐 순간에만 다시 칠한다.
static SYSTEM_RESOLVED: AtomicU32 = AtomicU32::new(0);

/// OS 다크/라이트가 방금 바뀌었으면 새 팔레트를 적용하고 `true`.
///
/// 알림을 구독하지 않고 폴링하는 건, 알림 옵저버가 플랫폼마다 다른 배선을
/// 요구하는 데 비해 이 조회가 캐시된 값 하나를 읽는 정도로 싸기 때문이다.
/// 사람이 시스템 테마를 바꾸는 빈도를 생각하면 한 틱 늦게 따라가도 무해하다.
pub fn poll_system_theme() -> bool {
    if theme_name() != "system" {
        return false;
    }
    // 호출부는 매 프레임 도는 틱이라 게이트를 여기 둔다 — 부르는 쪽마다 타이머를
    // 챙기게 하면 새 호출부가 생길 때 조용히 빠진다.
    {
        use std::sync::Mutex;
        use std::time::{Duration, Instant};
        static LAST: Mutex<Option<Instant>> = Mutex::new(None);
        let Ok(mut g) = LAST.lock() else { return false };
        if g.is_some_and(|t| t.elapsed() < Duration::from_millis(700)) {
            return false;
        }
        *g = Some(Instant::now());
    }
    let now = u32::from(system_is_light() == Some(true));
    if SYSTEM_RESOLVED.swap(now, Ordering::Relaxed) == now {
        return false;
    }
    // 슬롯 배정을 다시 읽어 그 밝기용 테마로 갈아입는다 — 내장 light/dark 로
    // 못 박으면 슬롯에 다른 팔레트를 배정한 뜻이 OS 플립 순간 사라진다.
    apply_system_palette();
    true
}

/// winit 이 창 테마를 알려줄 때 handler 가 부른다. macOS 에서는 창 장식을 고정해
/// 두어 이 값이 시스템을 안 나타내므로 무시한다.
pub fn note_window_theme(is_light: bool) {
    if cfg!(not(target_os = "macos")) {
        SYSTEM_IS_LIGHT.store(if is_light { 2 } else { 1 }, Ordering::Relaxed);
    }
}

/// `theme: "system"` 이 지금 어느 프리셋을 가리키는가.
pub fn system_theme_key() -> &'static str {
    if system_is_light() == Some(true) {
        "light"
    } else {
        "dark"
    }
}

/// system 모드에서 이 밝기 슬롯이 입을 테마 키 — 프리셋 키 또는 "custom".
/// 기본은 내장 light/dark 라 설정이 없으면 종전과 똑같이 동작한다.
/// (2026-08-15 지시 「시스템설정으로하면 라이트랑 다크밖에 못 쓰는데 그걸
/// 따로 설정할수있게」— OS 는 밝기만 알려 주고, 그 밝기에 무슨 팔레트를
/// 입을지는 사용자가 정한다.)
pub fn system_slot_theme(light: bool) -> String {
    system_slot_theme_in(&crate::socket::read_settings(), light)
}

fn system_slot_theme_in(s: &serde_json::Value, light: bool) -> String {
    let fallback = if light { "light" } else { "dark" };
    let raw = s
        .get(if light { "theme_system_light" } else { "theme_system_dark" })
        .and_then(|x| x.as_str())
        .unwrap_or(fallback);
    // 커스텀 배정은 **지금 실재하는 카드 키**로 굳혀 돌려준다. 설정 화면의 슬롯
    // 배지는 카드 키와 문자열로 견주므로, 옛 `"custom"` 이나 지워진 slug 를 그대로
    // 내보내면 어느 카드도 안 눌린 것처럼 보인다 — 배정해 둔 사실이 화면에서
    // 사라진다. 가리키던 팔레트가 없어졌으면 내장으로 떨어지고, 이는
    // `apply_system_palette` 의 폴백과 같은 판정이다.
    if let Some(slug) = custom_key(raw) {
        let list = custom_themes(s);
        return match find_custom(&list, slug) {
            Some(e) => format!("custom:{}", custom_slug(e)),
            None => fallback.to_string(),
        };
    }
    raw.to_string()
}

/// system 모드가 지금 이 순간 실제로 입힐 팔레트를 굳힌다 — OS 밝기가 가리키는
/// 슬롯의 배정 테마(프리셋 or custom)를 적용하고, CURRENT_THEME 은 "system"
/// 으로 유지한다(슬롯이 custom 이어도 — apply_custom_theme 이 "custom" 을 적는
/// 것을 되돌린다. 저장/표시 정본은 여전히 "시스템 따라가기"다).
fn apply_system_palette() {
    let s = crate::socket::read_settings();
    let light = system_theme_key() == "light";
    let slot = system_slot_theme_in(&s, light);
    // 배정이 커스텀인데 그 팔레트가 지워졌으면 아래 프리셋 분기로 떨어진다 —
    // 지운 팔레트를 기다리느라 화면이 안 바뀌면 「시스템 따라가기가 고장났다」로
    // 읽힌다.
    let applied = custom_key(&slot).is_some_and(|slug| {
        let list = custom_themes(&s);
        find_custom(&list, slug).map(|e| store_palette(&custom_palette(e))).is_some()
    });
    if !applied {
        if let Some((_, _, p)) = THEME_PRESETS
            .iter()
            .find(|(k, _, _)| *k == slot.as_str())
            // 배정된 테마가 사라졌으면(설정 파일 수기 수정 등) 내장 기본으로.
            .or_else(|| THEME_PRESETS.iter().find(|(k, _, _)| *k == system_theme_key()))
        {
            store_palette(p);
        }
    }
    set_current("system");
}

/// Switch to a preset theme by key; unknown keys fall back to dark.
/// `custom:<slug>`(및 옛 `custom`)은 설정 파일의 팔레트를 다시 읽는다.
pub fn set_theme(mode: &str) {
    if let Some(slug) = custom_key(mode) {
        apply_custom_theme(&crate::socket::read_settings(), slug);
        return;
    }
    // 저장되는 값은 "system" 그대로다 — 지금 해석한 결과(dark/light)를 적어 버리면
    // 다음에 켤 때 그 순간의 OS 설정이 고정값으로 굳어 따라다니길 그만둔다.
    if mode == "system" {
        SYSTEM_RESOLVED.store(u32::from(system_theme_key() == "light"), Ordering::Relaxed);
        apply_system_palette();
        return;
    }
    let (key, _, p) = THEME_PRESETS
        .iter()
        .find(|(k, _, _)| *k == mode)
        .unwrap_or(&THEME_PRESETS[0]);
    store_palette(p);
    set_current(key);
}

// ── 커스텀 팔레트 ────────────────────────────────────────────────────────
// 프리셋은 불변이고 편집은 복제본에 쌓인다. 그 복제본이 **여럿**일 수 있다는 것이
// 이 절의 전부다(2026-08-15 지시 「커스텀 테마 하나밖에 추가못해?」).
//
// 저장 정본은 `custom_themes` 배열이고, 하나뿐이던 시절의 `custom_theme` 오브젝트는
// 읽기에서만 살아 첫 항목으로 들어온다 — 쓰기는 언제나 배열로 나가므로 아무 편집이나
// 한 번 하면 자연히 새 형식으로 넘어간다. 옛 키를 지우지는 않는다: 지워 봐야 얻는
// 것이 없고, 구버전으로 되돌아간 사람의 팔레트가 통째로 사라진다.

/// 옛 단일 커스텀이 배열로 들어올 때 갖는 slug.
pub const LEGACY_CUSTOM_SLUG: &str = "custom";

/// 테마 키가 커스텀을 가리키면 그 slug — 옛 값 `"custom"` 은 빈 문자열(=첫 항목).
pub fn custom_key(key: &str) -> Option<&str> {
    if key == LEGACY_CUSTOM_SLUG {
        Some("")
    } else {
        key.strip_prefix("custom:")
    }
}

/// settings.json 의 커스텀 팔레트들. 새 형식이 있으면 **그것만** 읽는다 — 둘 다
/// 있을 때 옛 오브젝트를 덧붙이면 마이그레이션 뒤 첫 항목이 두 벌로 보인다.
pub fn custom_themes(s: &serde_json::Value) -> Vec<serde_json::Value> {
    if let Some(arr) = s.get("custom_themes").and_then(|x| x.as_array()) {
        return arr.iter().filter(|e| e.is_object()).cloned().collect();
    }
    match s.get("custom_theme") {
        Some(v) if v.is_object() => vec![v.clone()],
        _ => Vec::new(),
    }
}

/// 항목의 slug — 옛 오브젝트에는 없으므로 그때는 `"custom"`.
pub fn custom_slug(e: &serde_json::Value) -> String {
    e.get("slug")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(LEGACY_CUSTOM_SLUG)
        .to_string()
}

/// 화면에 뜨는 이름. 사용자가 고칠 수 있고, 없으면 카드가 비어 보이므로 기본값을 준다.
pub fn custom_label(e: &serde_json::Value) -> String {
    e.get("label")
        .and_then(|x| x.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Custom")
        .to_string()
}

/// 목록에서 slug 하나를 고른다. 빈 slug(옛 `"custom"`)거나 못 찾으면 첫 항목 —
/// 설정 파일을 손으로 고쳐 사라진 slug 를 가리키게 됐을 때 아무것도 안 입는 것보다
/// 낫다.
pub fn find_custom<'a>(
    list: &'a [serde_json::Value],
    slug: &str,
) -> Option<&'a serde_json::Value> {
    if !slug.is_empty() {
        if let Some(e) = list.iter().find(|e| custom_slug(e) == slug) {
            return Some(e);
        }
    }
    list.first()
}

/// 새 팔레트의 (slug, 라벨) — 기존 것과 안 겹치는 `palette-N` / `Custom N`.
pub fn next_custom_name(list: &[serde_json::Value]) -> (String, String) {
    (1u32..)
        .map(|n| (format!("palette-{n}"), format!("Custom {n}")))
        .find(|(slug, label)| {
            !list.iter().any(|e| &custom_slug(e) == slug || &custom_label(e) == label)
        })
        .unwrap_or_else(|| (LEGACY_CUSTOM_SLUG.to_string(), "Custom".to_string()))
}

/// 커스텀 항목 → 실제 팔레트. base 프리셋 위에 적힌 키만 덮는다. 모양:
/// `{ "slug": "palette-1", "label": "Custom 1", "base": "dark",
///    "bg": "#252c35", …, "ansi": ["#1d1f21", …×16] }`
/// Unknown/missing keys keep the base value, so a partial entry is fine.
pub fn custom_palette(e: &serde_json::Value) -> Palette {
    let base_key = e.get("base").and_then(|x| x.as_str()).unwrap_or("dark");
    let (_, _, base) = THEME_PRESETS
        .iter()
        .find(|(k, _, _)| *k == base_key)
        .unwrap_or(&THEME_PRESETS[0]);
    let mut p: Palette = **base;
    let Some(o) = e.as_object() else { return p };
    let hex = |key: &str, dst: &mut [u8; 4]| {
        if let Some(c) = o.get(key).and_then(|x| x.as_str()).and_then(parse_hex) {
            *dst = [c[0], c[1], c[2], dst[3]];
        }
    };
    hex("bg", &mut p.bg);
    hex("fg", &mut p.fg);
    hex("surface", &mut p.surface);
    hex("surface_hover", &mut p.surface_hover);
    hex("surface_active", &mut p.surface_active);
    hex("border", &mut p.border);
    hex("text", &mut p.text);
    hex("text_dim", &mut p.text_dim);
    hex("text_mute", &mut p.text_mute);
    hex("success", &mut p.success);
    hex("danger", &mut p.danger);
    if ["pane_bg", "header_bg", "sidebar_bg", "titlebar_bg", "side_panel_bg"].iter().any(|key| o.contains_key(*key)) {
        let mut surfaces = p.surface_colors();
        hex("pane_bg", &mut surfaces.pane);
        hex("header_bg", &mut surfaces.header);
        hex("sidebar_bg", &mut surfaces.sidebar);
        for (key, target) in [("titlebar_bg", &mut surfaces.titlebar), ("side_panel_bg", &mut surfaces.side_panel)] {
            if let Some(rgb) = o.get(key).and_then(|value| value.as_str()).and_then(parse_hex) {
                *target = Some([rgb[0], rgb[1], rgb[2], 255]);
            }
        }
        p.surfaces = Some(surfaces);
    }
    if let Some(arr) = o.get("ansi").and_then(|x| x.as_array()) {
        for (i, v) in arr.iter().take(16).enumerate() {
            if let Some(c) = v.as_str().and_then(parse_hex) {
                p.ansi[i] = c;
            }
        }
        let extended = std::array::from_fn(|i| arr.get(i + 16).and_then(|v| v.as_str()).and_then(parse_hex));
        if extended.iter().any(Option::is_some) {
            p.ansi_extended = Some(extended);
        }
    }
    p
}

/// 커스텀 하나를 입는다. CURRENT_THEME 에는 언제나 **찾아낸 항목의** slug 를
/// 적는다(옛 `"custom"` 으로 들어와도) — 화면의 선택 표시가 목록의 어느 카드인지
/// 정확히 가리켜야 한다.
fn apply_custom_theme(s: &serde_json::Value, slug: &str) {
    let list = custom_themes(s);
    let Some(e) = find_custom(&list, slug) else {
        // 목록이 비었는데 custom 이 걸려 있다 — 마지막 팔레트를 지웠거나 설정
        // 파일을 손으로 비운 경우다. 색이 그대로면 「지워지지 않았다」로 읽히므로
        // 내장 기본으로 되돌린다.
        store_palette(&DARK);
        set_current("dark");
        return;
    };
    store_palette(&custom_palette(e));
    set_current(&format!("custom:{}", custom_slug(e)));
}

/// 설정 파일에 없는 팔레트를 **화면에만** 입힌다. `set_theme` 과 달리 저장된
/// 설정을 다시 읽지 않고 넘겨받은 값을 그대로 쓰며, pane 안 claude 의 테마
/// 파일도 건드리지 않는다.
///
/// 색을 고르는 동안(OS 색 패널의 휠 · 네이티브 피커 드래그) 매 이벤트가 이리로
/// 오기 때문이다. 그때마다 settings.json 을 쓰면 파일 쓰기가 폭주하고, 정작
/// 화면은 원자 슬롯만 갈면 되므로 파일을 거칠 이유가 없다. 굳히는 것은 손을
/// 뗄 때 오는 진짜 커밋(`set_theme`)의 몫이다.
pub fn preview_custom_theme(s: &serde_json::Value, slug: &str) {
    PREVIEWING.store(true, Ordering::Relaxed);
    apply_custom_theme(s, slug);
    PREVIEWING.store(false, Ordering::Relaxed);
}

/// 지금 편집 대상이 되는 커스텀의 slug — 커스텀을 입고 있지 않으면 `None`.
pub fn active_custom_slug() -> Option<String> {
    let name = theme_name();
    custom_key(&name).map(|s| s.to_string())
}

/// 지금 입고 있는 색을 **새** 커스텀 항목으로 복제한다(이름은 목록과 안 겹치게).
///
/// 커스텀을 입고 있으면 그 항목을 통째로 베낀다 — 「지금 팔레트를 복제」가 base 만
/// 물려받으면 눈앞의 색이 안 따라와, 복제했는데 다른 색이 나온다.
pub fn clone_current_custom(s: &serde_json::Value) -> serde_json::Value {
    let list = custom_themes(s);
    let (slug, label) = next_custom_name(&list);
    let name = theme_name();
    let mut e = match custom_key(&name).and_then(|want| find_custom(&list, want)) {
        Some(src) => src.clone(),
        None => {
            // "system" 은 팔레트가 아니다 — 그 순간 가리키는 프리셋이 시작점.
            let base = if name == "system" { system_theme_key().to_string() } else { name };
            custom_theme_seed(&base, &slug, &label)
        }
    };
    if let Some(o) = e.as_object_mut() {
        o.insert("slug".to_string(), serde_json::Value::String(slug));
        o.insert("label".to_string(), serde_json::Value::String(label));
    }
    e
}

/// "#rrggbb" / "rrggbb" → RGB. Anything else → None (key is skipped).
pub(crate) fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

pub(crate) fn hex_str(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// `custom_theme` 이 다루는 UI 색 — (settings.json 키, Palette 필드 접근자).
/// `apply_custom_theme` 의 `hex(...)` 호출 목록과 짝이다: 여기 늘리면 저쪽도
/// 늘려야 화면과 파일이 같은 것을 말한다. 라벨을 따로 안 두는 건 설정 화면이
/// 키를 그대로 보여 주기 때문 — 파일을 손으로 고칠 때 같은 이름을 찾게 된다.
/// syn_* 는 뺐다: apply_custom_theme 이 아직 안 읽는 키를 UI 에 먼저 내면
/// 고쳐도 안 먹는 칸이 생긴다.
pub const PALETTE_KEYS: &[(&str, fn(&Palette) -> [u8; 4])] = &[
    ("bg", |p| p.bg),
    ("fg", |p| p.fg),
    ("surface", |p| p.surface),
    ("surface_hover", |p| p.surface_hover),
    ("surface_active", |p| p.surface_active),
    ("border", |p| p.border),
    ("text", |p| p.text),
    ("text_dim", |p| p.text_dim),
    ("text_mute", |p| p.text_mute),
    ("success", |p| p.success),
    ("danger", |p| p.danger),
];

// ANSI 슬롯 번호는 외부 설정 화면에서도 쓰므로 새 역할은 기존 27칸 뒤에 둔다.
pub const SURFACE_PALETTE_START: usize = 27;
pub const SURFACE_PALETTE_KEYS: &[(&str, fn(&Palette) -> [u8; 4])] = &[
    ("pane_bg", |p| p.surface_colors().pane),
    ("header_bg", |p| p.surface_colors().header),
    ("sidebar_bg", |p| p.surface_colors().sidebar),
    ("titlebar_bg", |p| p.surface_colors().titlebar()),
    ("side_panel_bg", |p| p.surface_colors().side_panel()),
];
pub const PALETTE_SLOT_COUNT: usize = SURFACE_PALETTE_START + SURFACE_PALETTE_KEYS.len();

pub fn palette_slot_label(index: usize) -> String {
    match index {
        0 => "창 바탕".into(), 1 => "터미널 글자".into(), 2 => "입력칸과 메뉴".into(),
        3 => "호버".into(), 4 => "선택".into(), 5 => "구분선".into(), 6 => "화면 글자".into(),
        7 => "보조 글자".into(), 8 => "흐린 글자".into(), 9 => "성공".into(), 10 => "오류".into(),
        27 => "터미널 바탕".into(), 28 => "칸 머리".into(), 29 => "사이드바".into(),
        30 => "제목줄".into(), 31 => "오른쪽 패널".into(),
        _ => format!("ANSI {}", index.saturating_sub(PALETTE_KEYS.len())),
    }
}

/// 프리셋 하나를 커스텀 항목 JSON 으로 복제한다 — 팔레트 편집의 시작점.
/// 부분 파일도 동작은 하지만(빠진 키는 base 값) 모든 키를 명시해 쓴다:
/// 파일을 열었을 때 고칠 수 있는 키가 다 보여야 발견이 된다.
pub fn custom_theme_seed(base_key: &str, slug: &str, label: &str) -> serde_json::Value {
    let (key, _, p) = THEME_PRESETS
        .iter()
        .find(|(k, _, _)| *k == base_key)
        .unwrap_or(&THEME_PRESETS[0]);
    let mut o = serde_json::Map::new();
    o.insert("slug".to_string(), serde_json::Value::String(slug.to_string()));
    o.insert("label".to_string(), serde_json::Value::String(label.to_string()));
    o.insert("base".to_string(), serde_json::Value::String((*key).to_string()));
    for (k, get) in PALETTE_KEYS {
        let c = get(p);
        o.insert((*k).to_string(), serde_json::Value::String(hex_str([c[0], c[1], c[2]])));
    }
    for (key, get) in SURFACE_PALETTE_KEYS {
        let c = get(p);
        o.insert((*key).to_string(), serde_json::Value::String(hex_str([c[0], c[1], c[2]])));
    }
    o.insert(
        "ansi".to_string(),
        serde_json::Value::Array(
            p.ansi.iter().map(|c| serde_json::Value::String(hex_str(*c))).collect(),
        ),
    );
    serde_json::Value::Object(o)
}

fn store_accent(name: &str) {
    let value = accent_color(name);
    S_ACCENT.store(pack(value), Ordering::Relaxed);
    S_CURSOR.store(pack(value), Ordering::Relaxed);
}

pub fn set_accent(name: &str) {
    store_accent(name);
    // 강조색은 팔레트 적용 경로(`apply_palette`)를 안 지난다 — 그래서 claude 쪽
    // 커스텀 테마도 여기서 따로 다시 구워야 한다. 안 그러면 강조색만 바꿨을 때
    // 터미널은 새 색인데 claude 는 옛 색으로 남는다.
    crate::socket::write_claude_custom_theme(current_is_light());
}

/// Apply persisted theme + accent from settings.json at launch.
pub fn apply_from_settings() {
    apply_from_settings_inner(true);
}

/// Viewer startup uses the same palette slots without rewriting Claude's
/// generated theme file. Merely opening a document must be read-only outside
/// the viewer's own document-state file.
pub fn apply_from_settings_read_only() {
    apply_from_settings_inner(false);
}

pub fn apply_viewer_palette_read_only() {
    apply_from_settings_read_only();
    VIEWER_CHROME.store(true, Ordering::Relaxed);
}

pub(crate) fn poll_system_theme_read_only() -> bool {
    let was_previewing = PREVIEWING.swap(true, Ordering::Relaxed);
    let changed = poll_system_theme();
    PREVIEWING.store(was_previewing, Ordering::Relaxed);
    changed
}

pub fn viewer_chrome() -> bool {
    VIEWER_CHROME.load(Ordering::Relaxed)
}

static CHARACTER_APPEARANCE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(true);

pub(crate) fn character_appearance() -> bool {
    !crate::lite_mode() && CHARACTER_APPEARANCE.load(Ordering::Relaxed)
}

pub(crate) fn character_appearance_from(settings: &serde_json::Value) -> bool {
    settings.get("character_appearance").and_then(|v| v.as_bool()).unwrap_or(true)
}

pub(crate) fn set_character_appearance(enabled: bool) {
    CHARACTER_APPEARANCE.store(enabled, Ordering::Relaxed);
}

fn apply_from_settings_inner(sync_claude_theme: bool) {
    let s = crate::socket::read_settings();
    set_character_appearance(character_appearance_from(&s));
    // 처음 켠 사람이 보는 팔레트. Windows 만 Catppuccin Latte 로 갈라진다 —
    // 밝은 바탕이 그쪽 시스템 팝업·창 그림자와 훨씬 덜 부딪힌다(2026-08-31 사용자:
    // "이게 윈도우에서 제일 이쁘게 보이네"). 이미 고른 사람은 안 건드린다:
    // 이 값은 settings.json 에 `theme` 이 **없을 때만** 쓰인다.
    //
    // `#[cfg]` 가 아니라 `cfg!` 인 것은 양쪽 갈래를 다 컴파일시키려는 것이다 —
    // 꺼 둔 갈래는 파싱 뒤 통째로 버려져서 맥에서 Windows 쪽 오타가 안 잡힌다.
    let fallback = if cfg!(windows) { "catppuccin-latte" } else { "dark" };
    let mode = s.get("theme").and_then(|x| x.as_str()).unwrap_or(fallback);
    if sync_claude_theme {
        set_theme(mode);
    } else {
        // Every palette kind eventually reaches `store_palette`, whose normal
        // contract includes regenerating Claude's theme file. Viewer startup
        // needs the identical in-memory colors without that external write.
        let was_previewing = PREVIEWING.swap(true, Ordering::Relaxed);
        set_theme(mode);
        PREVIEWING.store(was_previewing, Ordering::Relaxed);
    }
    let accent = s.get("accent").and_then(|x| x.as_str()).unwrap_or("blue");
    store_accent(accent);
    if sync_claude_theme {
        crate::socket::write_claude_custom_theme(current_is_light());
    }
    // KASATERM_SHAPE overrides the stored key so a silhouette can be previewed
    // (or screenshot-verified) without editing the live settings file — the
    // settings file is shared with the running app, so a test that rewrote it
    // would change the user's own window mid-session.
    let shape = std::env::var("KASATERM_SHAPE").ok().unwrap_or_else(|| {
        s.get("shape")
            .and_then(|x| x.as_str())
            .unwrap_or("rounded")
            .to_string()
    });
    set_shape(&shape);
    set_min_contrast(s.get("min_contrast").and_then(|x| x.as_f64()).unwrap_or(2.5) as f32);
    set_ui_font(s.get("ui_font").and_then(|x| x.as_str()).unwrap_or("system"));
}

// ── UI font ──────────────────────────────────────────────────────────────
// 크롬(탭·설정·상태줄) 글자를 어느 얼굴로 그리느냐. 터미널 격자와는 다른 축이다:
// 격자는 `font_path` 로 고정폭 하나를 고르지만, 크롬은 산세리프가 더 잘 읽힌다.
//   ""·"terminal" — 터미널 글꼴을 그대로(기본, 예전 동작).
//   "system"      — 마크다운이 이미 쓰는 시스템 고딕(맥은 Apple SD Gothic Neo).
//   그 밖의 값    — 설치된 글꼴 이름. gpu 가 카탈로그에서 찾아 따로 싣는다.
// gpu 는 세대 번호로 바뀜을 알아채므로 문자열을 매 라벨마다 비교하지 않는다.
static UI_FONT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
static UI_FONT_GEN: AtomicU32 = AtomicU32::new(0);

pub fn ui_font() -> String {
    UI_FONT.lock().map(|g| g.clone()).unwrap_or_default()
}

/// 바뀔 때만 세대를 올린다 — 설정 파일을 다시 읽을 때마다 같은 값으로 들어오는데,
/// 그때마다 세대가 오르면 gpu 가 글꼴을 다시 싣고 아틀라스를 비운다.
pub fn set_ui_font(value: &str) {
    let value = value.trim();
    if let Ok(mut g) = UI_FONT.lock() {
        if *g == value {
            return;
        }
        *g = value.to_string();
    }
    UI_FONT_GEN.fetch_add(1, Ordering::Relaxed);
}

pub fn ui_font_gen() -> u32 {
    UI_FONT_GEN.load(Ordering::Relaxed)
}

// ── Shape axis ───────────────────────────────────────────────────────────
// Form lives on its own axis, independent of the color Palette: a palette says
// what something is colored, a shape says what silhouette it's cut to. Keeping
// them apart means any palette can be worn with any silhouette (KASA's colors
// with pixel corners), which is the same reason accent isn't baked into Palette
// — see `set_accent`. Baking radii into Palette would multiply presets instead.

/// Define an atomic f32 slot + its reader fn. f32 has no atomic type, so the
/// bit pattern rides in an AtomicU32 (`to_bits` is const since 1.83).
macro_rules! f32_slot {
    ($slot:ident, $get:ident, $default:expr) => {
        static $slot: AtomicU32 = AtomicU32::new(($default as f32).to_bits());
        #[inline]
        pub fn $get() -> f32 {
            f32::from_bits($slot.load(Ordering::Relaxed))
        }
    };
}

f32_slot!(S_RADIUS_SM, radius_sm, 6.0);
f32_slot!(S_RADIUS_MD, radius_md, 10.0);

pub const PANE_CARD_GAP: f32 = 6.0;
pub const PANE_CARD_BORDER: f32 = 1.0;
f32_slot!(S_BORDER_W, border_w, 1.0);
f32_slot!(S_SHADOW_OFFSET, shadow_offset, 0.0);
f32_slot!(S_ROUNDNESS, roundness, 1.0);

/// One silhouette. Radii feed the native `round_rect` helper; the rest are the
/// knobs a pixel/sharp look needs beyond corners.
#[derive(Clone, Copy)]
pub struct Shape {
    pub radius_sm: f32,
    pub radius_md: f32,
    /// Structural hairline thickness (logical px).
    pub border_w: f32,
    /// Hard drop-shadow offset; 0 = none. Pixel UIs use a blur-less offset that
    /// shrinks under a press — that displacement is what reads as physical.
    pub shadow_offset: f32,
    /// How far shapes that mean *circle* or *capsule* — status dots, avatar
    /// chips, pill toggles, scrollbar thumbs — bend toward square. 1 = true
    /// circle, 0 = square. Separate from the radii because a circle isn't a
    /// rounded corner: squaring it is a deliberate silhouette choice (a pixel
    /// UI wants square dots, not slightly-rounded ones), and scaling it off
    /// `radius_sm` would make a 6px dot and a 200px panel bend together.
    /// Consumed through the `circle_rect` / `pill_rect` helpers.
    pub roundness: f32,
    /// Draw chrome labels and icons from the bundled dot-matrix assets instead
    /// of the terminal font and the Lucide set. It rides on Shape rather than a
    /// separate axis because a dot-matrix typeface next to 6px-rounded corners
    /// reads as a mistake, not a choice — and unlike the radii, there is no
    /// in-between value to mix.
    pub pixel_chrome: bool,
}

/// Whether chrome text and icons come from the pixel assets (see `Shape::pixel_chrome`).
pub fn pixel_chrome() -> bool {
    S_PIXEL_CHROME.load(Ordering::Relaxed) != 0
}
static S_PIXEL_CHROME: AtomicU32 = AtomicU32::new(0);

const SHAPE_ROUNDED: Shape = Shape {
    radius_sm: 6.0,
    radius_md: 10.0,
    border_w: 1.0,
    shadow_offset: 0.0,
    roundness: 1.0,
    pixel_chrome: false,
};

/// Softened corners kept only where they aid hit-reading; no shadow. Dots and
/// toggles stay round — this sharpens the *chrome*, not every mark on it.
const SHAPE_SHARP: Shape = Shape {
    radius_sm: 2.0,
    radius_md: 3.0,
    border_w: 1.0,
    shadow_offset: 0.0,
    roundness: 1.0,
    pixel_chrome: false,
};

/// Square corners, doubled rules, hard offset shadow — the munder pixel-kit
/// language (PixelButton/PixelBadge), which is form rather than color.
const SHAPE_PIXEL: Shape = Shape {
    radius_sm: 0.0,
    radius_md: 0.0,
    border_w: 2.0,
    shadow_offset: 3.0,
    roundness: 0.0,
    pixel_chrome: true,
};

/// Selectable silhouettes: (settings.json key, display label, shape).
pub const SHAPE_PRESETS: &[(&str, &str, &Shape)] = &[
    ("rounded", "Rounded", &SHAPE_ROUNDED),
    ("sharp", "Sharp", &SHAPE_SHARP),
    ("pixel", "Pixel", &SHAPE_PIXEL),
];

/// Active shape key for the settings screen's selected state — the numbers
/// alone can't tell presets apart, so the key is tracked at set time (mirrors
/// CURRENT_THEME).
static CURRENT_SHAPE: std::sync::Mutex<Option<&'static str>> = std::sync::Mutex::new(None);

pub fn shape_name() -> &'static str {
    CURRENT_SHAPE.lock().ok().and_then(|g| *g).unwrap_or("rounded")
}

/// Switch silhouette by key; unknown keys fall back to rounded.
pub fn set_shape(key: &str) {
    let (k, _, s) = SHAPE_PRESETS
        .iter()
        .find(|(k, _, _)| *k == key)
        .unwrap_or(&SHAPE_PRESETS[0]);
    S_RADIUS_SM.store(s.radius_sm.to_bits(), Ordering::Relaxed);
    S_RADIUS_MD.store(s.radius_md.to_bits(), Ordering::Relaxed);
    S_BORDER_W.store(s.border_w.to_bits(), Ordering::Relaxed);
    S_SHADOW_OFFSET.store(s.shadow_offset.to_bits(), Ordering::Relaxed);
    S_ROUNDNESS.store(s.roundness.to_bits(), Ordering::Relaxed);
    S_PIXEL_CHROME.store(s.pixel_chrome as u32, Ordering::Relaxed);
    if let Ok(mut g) = CURRENT_SHAPE.lock() {
        *g = Some(k);
    }
}

// ── Minimum contrast ─────────────────────────────────────────────────────
// A palette can only rescue the colors it owns. ANSI 0-15 get remapped per
// theme (that's why the light sets ship a grey "white"), but an app that names
// a color outright — truecolor, or the 256-cube — bypasses the palette
// entirely, and Claude Code names near-white for its completion text. On a
// light background that text is simply gone. This is the terminal's job to
// catch, the same guard Ghostty and iTerm2 expose.

f32_slot!(S_MIN_CONTRAST, min_contrast, 2.5);

/// Contrast floor for app-named cell colors, as a WCAG ratio (1 = off). The
/// default only rescues text that is genuinely unreadable: at 2.5, grey-on-white
/// down to about #949494 is left untouched, so deliberately quiet UI keeps
/// reading as quiet.
pub fn set_min_contrast(v: f32) {
    S_MIN_CONTRAST.store(v.clamp(1.0, 21.0).to_bits(), Ordering::Relaxed);
}

/// Push `fg` toward black or white — whichever the background isn't — until it
/// clears the contrast floor. Hue rides along the lerp rather than being
/// recomputed, so a washed-out orange darkens into orange instead of turning
/// into grey text.
pub fn enforce_min_contrast(fg: [u8; 4], bg: [u8; 4]) -> [u8; 4] {
    enforce_contrast_at(fg, bg, min_contrast())
}

/// Selectable floors. Stored as a number so a hand-edited settings.json can name
/// any value; the screen just offers the four worth clicking.
pub const CONTRAST_PRESETS: &[(&str, f32)] =
    &[("Off", 1.0), ("Low", 2.0), ("Default", 2.5), ("High", 3.5)];

/// 커서·조합 중인 글자 색. 학생 색은 어두운 바탕에 맞춰 골라 밝은 테마 바탕에선 거의 안 보였다(2026-10-07) —
/// 칸 바탕과 3:1(글자 아닌 표시의 WCAG 바닥)이 안 되면 바탕 반대쪽으로 민다.
pub fn cursor_on_pane(color: [u8; 4]) -> [u8; 4] {
    enforce_contrast_at(color, pane_bg(), 3.0)
}

/// `enforce_min_contrast` against an explicit floor — lets the settings screen
/// preview each preset without disturbing the live one.
pub fn enforce_contrast_at(fg: [u8; 4], bg: [u8; 4], min: f32) -> [u8; 4] {
    kasa_gridview::palette::enforce_contrast_at(fg, bg, min)
}

/// 채움 위의 작은 UI 글자색. 검정과 흰색 중 대비가 더 큰 쪽을 골라 어떤 accent나
/// danger 색에서도 WCAG AA 바닥을 넘긴다.
pub fn foreground_on(fill: [u8; 4]) -> [u8; 4] {
    let dark = [0, 0, 0, 255];
    let light = [255, 255, 255, 255];
    if contrast_of(luminance(dark), luminance(fill))
        >= contrast_of(luminance(light), luminance(fill))
    {
        dark
    } else {
        light
    }
}

/// Base glyph size for chrome icons (logical px; draw_text multiplies by scale).
pub const ICON_SIZE: f32 = 16.0;

/// Same color with an explicit alpha override (overlays / drop-zones).
pub const fn with_alpha(c: [u8; 4], a: u8) -> [u8; 4] {
    [c[0], c[1], c[2], a]
}

/// Linear blend `t` of the way from `a` to `b` (`t` clamped to 0..1), opaque.
pub fn lerp(a: [u8; 4], b: [u8; 4], t: f32) -> [u8; 4] {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 * (1.0 - t) + y as f32 * t).round() as u8;
    [mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2]), 255]
}

/// 그 채움 위에 **두를 테두리 색** — 카드·메뉴·배지의 가장자리.
///
/// `border()` 를 그냥 쓰면 안 되는 건 그 토큰이 한 자리에 고정된 색이라서다.
/// 어두운 판 위에서는 채움과 같은 대역으로 내려앉아 그대로 사라지고, 밝은 판
/// 위에서는 되레 튄다 — 층을 선언하라고 두른 선이 정작 층이 필요한 자리에서만
/// 침묵했다(2026-08-27 지적 「테두리나 모양도 신경써줘」). 채움에서 글자색 쪽으로
/// 조금 끌어오면 밝은 테마에서는 어두운 선이, 어두운 테마에서는 밝은 선이 되어
/// 여덟 테마 어디서든 한 줄로 남는다.
pub fn edge_on(fill: [u8; 4]) -> [u8; 4] {
    lerp(fill, text(), 0.22)
}

/// 크롬 판(사이드바 · 타이틀 스트립)의 바닥색. 본문(`bg`)과 한 톤 갈라 사이드바가
/// "터미널의 왼쪽 여백"이 아니라 별도의 판으로 읽히게 한다.
///
/// 고정 색이 아니라 `bg`↔`surface_hover` 중간인 건 방향 때문이다 — 대비로 가는
/// 방향이 테마마다 반대다(어두운 테마는 밝게, 밝은 테마는 어둡게). 팔레트가 이미
/// 그 방향을 알고 있으니 절반만 따라가면 여덟 테마에서 전부 맞는다.
pub(crate) fn control_knob(track:[u8;4])->[u8;4] {
    enforce_contrast_at([255,255,255,255],track,3.0)
}

pub fn panel_bg() -> [u8; 4] {
    sidebar_bg()
}

/// 판 위에 **올라온 부액션 버튼**의 채움 — `base` 는 그 버튼이 얹힌 배경색.
///
/// 고정 토큰을 못 쓰는 건 배경이 자리마다 달라서다. 예전엔 여기에 `surface` 를
/// 깔았는데, 그건 팔레트에서 패널 바닥보다도 **어두운** 색이라 버튼이 올라온
/// 판이 아니라 파인 구멍으로 보였다 — 호버해야 비로소 버튼처럼 밝아지는 게 그
/// 증거였다. `bg→surface_active` 가 이 테마에서 "들리는 방향"이니, 그 델타만큼
/// 배경에서 밀어 올리면 어느 배경 위에서도, 여덟 테마 전부에서 한 단계 뜬다.
pub fn raised_on(base: [u8; 4], hover: bool) -> [u8; 4] {
    let (a, b) = (bg(), surface_active());
    let t = if hover { 1.0 } else { 0.5 };
    let step = |i: usize| {
        (base[i] as f32 + (b[i] as f32 - a[i] as f32) * t).clamp(0.0, 255.0).round() as u8
    };
    [step(0), step(1), step(2), 255]
}

/// 설정 화면의 외곽·메뉴·본문·묶음 카드 판. 본문을 `surface` 로 칠하던 때는 그 값이 `bg` 보다 어두운
/// 팔레트에서 본문이 외곽보다 가라앉았다(Dark 실측 본문 L*10.7 < 외곽 17.7, 2026-10-21) — 팔레트마다
/// `surface` 의 방향이 달라 저장 팔레트 대신 `bg`·`text` 에서 유도한다. 행은 묶음 카드에 올라가서
/// 카드가 가장 떠 있고(옛 본문 값 그대로라 조작 대비도 그대로), 본문은 그 아래 바탕으로 가라앉고, 옆 목록은
/// 둘 사이에 뜬 판이다(2026-12-15). 밝은 테마는 `text` 쪽이 어두운 쪽이라 메뉴·카드를 흰색으로 띄운다.
fn settings_plates(bg: [u8; 4], ink: [u8; 4]) -> [[u8; 4]; 4] {
    let white = [255, 255, 255, 255];
    if is_light(bg) {
        [lerp(bg, ink, 0.06), lerp(bg, white, 0.4), lerp(bg, ink, 0.03), lerp(bg, white, 0.75)]
    } else {
        [bg, lerp(bg, ink, 0.05), lerp(bg, ink, 0.025), lerp(bg, ink, 0.08)]
    }
}

fn current_settings_plates() -> [[u8; 4]; 4] {
    settings_plates(unpack(S_BG.load(Ordering::Relaxed)), text())
}

pub(crate) fn settings_canvas() -> [u8; 4] {
    current_settings_plates()[0]
}

pub(crate) fn settings_nav() -> [u8; 4] {
    current_settings_plates()[1]
}

pub(crate) fn settings_body() -> [u8; 4] {
    current_settings_plates()[2]
}

pub(crate) fn settings_card() -> [u8; 4] {
    current_settings_plates()[3]
}

/// 설정 옆 목록 아이콘 판의 색 — 지금 팔레트의 ANSI 색에서 가져와 테마를 따라간다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum TileHue {
    /// 색이 뜻을 갖지 않는 곳(앱 일반).
    Gray,
    Ansi(usize),
    /// 두 ANSI 색의 가운데 — 주황(빨강·노랑)·분홍(빨강·자주)처럼 ANSI 에 없는 색.
    Mix(usize, usize),
}

/// 색상(hue)만 팔레트에서 받고 채도·밝기는 판에 맞게 세운다 — Dark 처럼 ANSI 가 탁한 팔레트에서 그대로 쓰니
/// 판이 회색 진흙처럼 가라앉았다(2026-12-15 캡처). 흰 그림이 3:1 이상 읽히도록 마지막에 판만 어둡게 보정해,
/// 파스텔 팔레트(Catppuccin 등)에서도 그림은 늘 흰색이다.
pub(crate) fn settings_tile(hue: TileHue) -> [u8; 4] {
    let ansi = |i: usize| { let [r, g, b] = ansi16(i); [r, g, b, 255] };
    let fill = match hue {
        TileHue::Gray => return enforce_contrast_at(lerp(text(), bg(), 0.45), [255, 255, 255, 255], 3.0),
        TileHue::Ansi(i) => ansi(i),
        TileHue::Mix(a, b) => lerp(ansi(a), ansi(b), 0.5),
    };
    let (h, s, v) = crate::settings::rgb_to_hsv([fill[0], fill[1], fill[2]]);
    let [r, g, b] = crate::settings::hsv_to_rgb(h, s.max(0.62), v.clamp(0.7, 0.86));
    enforce_contrast_at([r, g, b, 255], [255, 255, 255, 255], 3.0)
}

#[derive(Clone, Copy)]
struct SettingsLayerColors {
    bg: [u8; 4],
    surface: [u8; 4],
    surface_hover: [u8; 4],
    surface_active: [u8; 4],
    text_mute: [u8; 4],
}

thread_local! {
    static SETTINGS_LAYER: std::cell::Cell<Option<SettingsLayerColors>> =
        const { std::cell::Cell::new(None) };
}

fn settings_layer_colors(base: [u8; 4], ink: [u8; 4], mute: [u8; 4]) -> SettingsLayerColors {
    let (rest, hover, active) =
        if is_light(base) { (0.04, 0.07, 0.12) } else { (0.07, 0.12, 0.18) };
    SettingsLayerColors {
        bg: base,
        surface: lerp(base, ink, rest),
        surface_hover: lerp(base, ink, hover),
        surface_active: lerp(base, ink, active),
        text_mute: enforce_contrast_at(mute, base, 4.5),
    }
}

/// 설정 판 하나를 그리는 동안의 색 문맥. 살아 있는 동안 이 스레드의 `bg`·`surface` 계열·
/// `text_mute` 가 `base` 판 기준으로 읽힌다. 공용 버튼·입력칸은 `surface`→`bg` 사이를 칠하는데
/// 설정 본문은 `bg` 가 아니라서, 부품마다 바탕을 넘기는 대신 판이 자기 `bg` 를 선언한다.
/// 다른 스레드(HTTP 디자인 토큰)와 저장 팔레트는 그대로고, 놓으면 앞 문맥으로 돌아간다.
#[must_use]
pub(crate) struct SettingsLayer(Option<SettingsLayerColors>);

impl Drop for SettingsLayer {
    fn drop(&mut self) {
        SETTINGS_LAYER.with(|layer| layer.set(self.0));
    }
}

pub(crate) fn settings_layer(base: [u8; 4]) -> SettingsLayer {
    let colors = settings_layer_colors(base, text(), unpack(S_TEXT_MUTE.load(Ordering::Relaxed)));
    SettingsLayer(SETTINGS_LAYER.with(|layer| layer.replace(Some(colors))))
}

pub(crate) fn in_settings_layer() -> bool {
    SETTINGS_LAYER.with(|layer| layer.get().is_some())
}

pub(crate) fn without_settings_layer() -> SettingsLayer {
    SettingsLayer(SETTINGS_LAYER.with(|layer| layer.replace(None)))
}

/// 캐릭터명 → 고정 accent (pane 번호와 무관하게 학생=색 고정). 정본은 로스터
/// (`characters.json` 의 `header_color`, build.rs 가 굽는다) — 수동 12명 목록으로
/// 남아 있던 동안 신규 67명이 전부 무색(테두리·글로우·sm테마 폴백)이었다
/// (2026-08-12 지시: "애들 색도 다입혀야돼"). 수동 값은 로스터와 동일했다.
/// 미배정(순수 셸)은 None → 호출부가 테두리를 안 그린다.
pub fn character_accent(name: &str) -> Option<[u8; 4]> {
    if let Some(color) = crate::mirror_theme::character_color(name) {
        return Some(color);
    }
    // The agent overview uses the workspace accent without occupying a roster slot.
    if name == "KASA" {
        return Some(unpack(0x377ead_ff));
    }
    roster().accents.iter().find(|(n, _)| *n == name).map(|(_, rgb)| unpack((rgb << 8) | 0xff))
}

/// 활성·번들·설치 테마를 통틀어 이름을 찾는다 — 색은 **활성 명부 우선**.
///
/// tell 마커(`⟦이름⟧`)는 **발신 pane 의 테마**로 찍히는데 받는 쪽은 자기 명부를
/// 본다. 둘이 다르면 이름이 안 걸려 마커가 걷히지 않고 날것으로 화면에 남았다
/// (2026-08-24 실측: 외부 테마 활성 + 기존 테마 이름 pane 이 공존하는 화면).
///
/// **아무 이름이나 받아 주면 안 되는 이유**: 이 조회는 가짜 마커 문지기를 겸한다 —
/// 사람이 본문에 친 `⟦메모⟧` 까지 걷어내면 화면 내용을 조용히 바꾸는 셈이다.
/// 마커는 kasaterm 의 tell 경로만 찍고 그 이름은 반드시 어느 명부엔가 있으므로,
/// **아는 명부의 합집합**이 오탐 억제력을 유지하는 경계다.
pub fn character_accent_any(name: &str) -> Option<[u8; 4]> {
    character_accent(name).or_else(|| accent_beyond_active(name, other_rosters()))
}

/// 활성 밖 갈래 — 번들 정적, 그다음 주어진 명부들. **명부 주입 버전인 이유**는
/// 이 갈래가 활성 테마와 설치 상태에 따라서만 갈리기 때문이다. 실제 파일에
/// 기대면 테마를 고른 컴퓨터에서만 도는 검증이 되고, 그건 이 파일이 방금 한 번
/// 겪은 병이다(`build_roster` 주석).
fn accent_beyond_active(name: &str, extra: &[Roster]) -> Option<[u8; 4]> {
    // 번들은 컴파일 내장이라 IO 가 0 이고, 지금 화면의 흔한 방향(테마 활성 +
    // 옛 이름)이 대개 여기서 닫힌다 — 파일에서 온 명부를 훑기 전에 본다.
    CHARACTER_ACCENTS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, c)| *c)
        .or_else(|| {
            extra.iter().find_map(|r| r.accents.iter().find(|(n, _)| *n == name).map(|(_, c)| *c))
        })
        .map(|rgb| unpack((rgb << 8) | 0xff))
}

/// 합집합 슬러그 — `character_accent_any` 와 같은 범위를 슬러그로. 활성 우선.
///
/// ⚠️ **슬러그가 나왔다고 그림이 있는 건 아니다.** 비활성 테마의 그림은 활성 자산
/// 경로(`students_dir()`)에 없다 — 프사 자리를 세우기 전에 그림 실재를 따로
/// 확인해야 한다(`screenread::tell_face_slug`).
pub fn character_slug_any(name: &str) -> Option<&'static str> {
    if let Some(slug) = crate::mirror_theme::character_slug(name) {
        return Some(slug);
    }
    character_slug(name).or_else(|| slug_beyond_active(name, other_rosters()))
}

/// `accent_beyond_active` 의 슬러그 짝 — 같은 이유로 명부를 주입받는다.
fn slug_beyond_active(name: &str, extra: &[Roster]) -> Option<&'static str> {
    CHARACTER_SLUGS.iter().find(|(n, _)| *n == name).map(|(_, s)| *s).or_else(|| {
        extra.iter().find_map(|r| r.slugs.iter().find(|(n, _)| *n == name).map(|(_, s)| *s))
    })
}

/// 같은 학생이 여러 pane 에 떠 있을 때 n번째(0-기준) 인스턴스의 accent 변주 —
/// 학생 지정 스폰이 중복을 허용하므로 색으로 인스턴스를 구분한다(사용자).
/// 0=원색, 이후 파스텔↔딥톤 교대 사다리. hue 는 유지해 학생 정체성과 타 학생
/// 색 충돌을 피하고, 단차는 한눈에 갈리게 크게(사용자: 첫 판 20%는 미묘했음).
/// 키리처럼 원색이 흰 계열이면 밝히는 쪽이 안 보여 딥톤 사다리만 탄다.
pub fn accent_variant(base: [u8; 4], ordinal: usize) -> [u8; 4] {
    if ordinal == 0 {
        return base;
    }
    let lum = 0.299 * base[0] as f32 + 0.587 * base[1] as f32 + 0.114 * base[2] as f32;
    let dark = [24, 26, 34, 255];
    let light = [255, 255, 255, 255];
    if lum > 170.0 {
        // 밝은 원색: 딥톤 단독 사다리 — 1번째 35%, 이후 25%p 씩 진하게.
        lerp(base, dark, (0.35 + 0.25 * (ordinal - 1) as f32).min(0.75))
    } else if ordinal % 2 == 1 {
        // 홀수 순번: 파스텔 — 45% 부터 시작해 회차마다 20%p 연하게.
        lerp(base, light, (0.45 + 0.20 * ((ordinal - 1) / 2) as f32).min(0.8))
    } else {
        // 짝수 순번: 딥톤 — 40% 부터 시작해 회차마다 20%p 진하게.
        lerp(base, dark, (0.40 + 0.20 * (ordinal / 2 - 1) as f32).min(0.8))
    }
}

/// pane 의 같은-학생 인스턴스 순번(0-기준) — pane_character 맵에서 같은 이름인
/// pane 들을 id 숫자순으로 세워 이 pane 의 위치를 돌려준다(accent_variant 의
/// ordinal). pane 이 닫히면 뒷 순번이 앞으로 당겨져 색도 원색 쪽으로 이동한다.
pub fn character_ordinal(
    chars: &std::collections::HashMap<String, String>,
    pane: &str,
) -> usize {
    let Some(name) = chars.get(pane) else { return 0 };
    let mut ids: Vec<&str> = chars
        .iter()
        .filter(|(_, n)| *n == name)
        .map(|(p, _)| p.as_str())
        .collect();
    ids.sort_by_key(|p| p.trim_start_matches('%').parse::<u64>().unwrap_or(u64::MAX));
    ids.iter().position(|p| *p == pane).unwrap_or(0)
}

/// character_accent 에 같은-학생 순번 변주를 얹은 판 — pane 테두리·입력박스
/// 보더(@배지)·배너가 공통으로 쓴다. (본문 틴트도 썼었으나 폐기 — 출력 글자는
/// 테마 기본 fg, 사용자 2026-07-18.)
pub fn character_accent_n(name: &str, ordinal: usize) -> Option<[u8; 4]> {
    // **활성 밖까지 본다**(`_any`). pane 을 다른 테마 학생으로 바꾸는 건 지원되는
    // 조작인데(2026-08-24 지시), 활성 로스터만 보면 그렇게 바뀐 pane 은 색을 못 찾아
    // 폴백으로 떨어진다 — 이름·얼굴은 새 학생인데 테두리·프사·스피너만 앞 학생 색으로
    // 남는다(2026-08-25: 다른 테마 로 바꾼 %12 가 그랬다. 「미니맵 인포는 바뀌었는데
    // 스피너나 pane 테마가 안 바뀐다」). 활성 안 학생은 `_any` 가 활성을 먼저 보므로
    // 그대로다.
    accent_n_with(name, ordinal, other_rosters())
}

/// 위의 순수부 — 명부를 주입받는 이유는 `accent_beyond_active` 와 같다(설치 테마에
/// 기대면 테마를 고른 컴퓨터에서만 도는 검증이 된다).
fn accent_n_with(name: &str, ordinal: usize, extra: &[Roster]) -> Option<[u8; 4]> {
    character_accent(name)
        .or_else(|| accent_beyond_active(name, extra))
        .map(|c| accent_variant(c, ordinal))
}

// 캐릭터명 ↔ 에셋 슬러그 대응표(`assets/students/profile/<slug>.png`, workspace-ui 디렉토리명·shim
// 팀원 로마자 이름과 동일). 정/역방향이 같은 표를 읽는다.
//
// 표 자체는 `collab-hooks/characters.json` 에서 build.rs 가 생성한다 — 정본이 둘이면
// 어긋나고, 어긋나도 오류가 안 난다(슬러그가 inbox 파일명이라 브리프가 아무도 안 읽는
// 우편함에 들어간다). 새 테마는 그 JSON 하나만 갈아 끼우면 된다. 슬러그 중복·형식
// 위반은 build.rs 가 컴파일 에러로 막는다.
include!(concat!(env!("OUT_DIR"), "/character_slugs.rs"));

/// 지금 화면이 쓰는 이름↔슬러그·이름→색 표.
#[derive(Clone, Copy)]
struct Roster {
    slugs: &'static [(&'static str, &'static str)],
    accents: &'static [(&'static str, u32)],
}

static ROSTER: std::sync::RwLock<Option<Roster>> = std::sync::RwLock::new(None);

/// 활성 로스터. 테마(또는 사용자 override)의 `theme.json`/`characters.json` 이 앞서고,
/// 읽을 게 없으면 위 코드젠 상수(번들 기본값)로 떨어진다 — 스프라이트가 이미 쓰는
/// 순서(override 먼저, 번들 폴백)와 같다.
///
/// 코드젠을 남겨 둔 이유: 번들 로스터의 정본이자 슬러그 중복·형식 위반을 컴파일 때
/// 막는 관문이다. 런타임 테마엔 그 관문이 없으니, 깨진 테마는 여기서 조용히 번들로
/// 되돌아가는 것이 로스터가 텅 빈 채 도는 것보다 낫다.
fn roster() -> Roster {
    if let Some(r) = *ROSTER.read().unwrap() {
        return r;
    }
    let mut w = ROSTER.write().unwrap();
    // 잠금을 바꿔 잡는 사이 다른 스레드가 이미 구웠을 수 있다.
    if let Some(r) = *w {
        return r;
    }
    let r = build_roster();
    *w = Some(r);
    r
}

/// 테마를 갈아 끼운 뒤 부른다 — 다음 조회가 새 로스터를 굽는다.
pub fn invalidate_roster() {
    *ROSTER.write().unwrap() = None;
    // 합집합 캐시도 **함께** 비운다. 한쪽만 비우면 새 테마의 이름이 「다른 테마」
    // 목록에 옛 채로 남아, 활성과 합집합이 같은 이름을 두 색으로 답한다.
    *OTHER_ROSTERS.write().unwrap() = None;
    // 그림 쪽 합집합도 같은 이유로 짝이다. 이 목록은 **활성을 뺀 나머지**라, 테마를
    // 갈아 끼우면 빠지는 폴더와 들어오는 폴더가 동시에 바뀐다 — 안 비우면 새 활성
    // 폴더가 목록에 남아 같은 그림을 두 번 뒤지고, 옛 활성은 영영 안 들어온다.
    crate::sprites::invalidate_theme_sprite_dirs();
}

/// 설치된 나머지 테마들의 명부 — 활성에도 번들에도 없는 이름의 마지막 보루.
///
/// 파일 IO 라 캐시가 필수다(조회가 렌더 경로에서 온다). 위 `invalidate_roster` 가
/// 활성 로스터와 짝으로 비운다.
static OTHER_ROSTERS: std::sync::RwLock<Option<&'static [Roster]>> =
    std::sync::RwLock::new(None);

fn other_rosters() -> &'static [Roster] {
    if let Some(r) = *OTHER_ROSTERS.read().unwrap() {
        return r;
    }
    let mut w = OTHER_ROSTERS.write().unwrap();
    // 잠금을 바꿔 잡는 사이 다른 스레드가 이미 구웠을 수 있다.
    if let Some(r) = *w {
        return r;
    }
    let r = build_other_rosters();
    *w = Some(r);
    r
}

/// 테마 폴더를 훑어 **파싱되는 것만** 모은다 — best-effort. 폴더가 없거나 깨진
/// `theme.json` 하나 때문에 나머지 조회를 포기할 이유가 없다.
fn build_other_rosters() -> &'static [Roster] {
    // 테스트는 이 컴퓨터의 테마 폴더와 무관해야 한다 — `build_roster` 와 같은 이유.
    if cfg!(test) {
        return &[];
    }
    let Some(root) = kasa_characters::character::themes_root() else { return &[] };
    let mut out: Vec<Roster> = Vec::new();
    for path in kasa_characters::character::theme_roster_paths(&root) {
        let Ok(raw) = std::fs::read_to_string(path) else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else { continue };
        // 파싱은 활성 로스터와 **같은 갈래**를 탄다 — 파서가 둘이 되면 같은
        // theme.json 을 두 벌로 해석하고, 어긋나도 오류가 안 난다.
        if let Some(r) = roster_from(&v) {
            out.push(r);
        }
    }
    Box::leak(out.into_boxed_slice())
}

/// 활성 로스터의 이름↔슬러그 전부 — 전 캐릭터를 훑어야 하는 곳(테마 복제)용.
pub fn character_slugs() -> &'static [(&'static str, &'static str)] {
    roster().slugs
}

fn build_roster() -> Roster {
    // 테스트에서는 사용자 파일을 아예 안 읽는다. 활성 로스터는 이 컴퓨터의
    // `~/.config/kasaterm`(고른 테마 → characters.json override)에서 오는데, 테스트는
    // 번들 이름("쿠모"·"미조레")으로 조회한다 — 사용자가 테마를 고르는 순간 그 조회가
    // 전부 None 이 되어 **그 컴퓨터에서만** 테스트가 깨진다(2026-08-24 실측: 외부 테마
    // 테마를 켜자 theme·screenread·sprites 12개 실패). 코드 회귀가 아닌 것이 회귀처럼
    // 보이는 쪽이 훨씬 비싸다.
    // `characters_json` 이 아니라 `roster_in_use` — 다른 테마에서 고른 학생도 활성
    // 명부의 일원으로 본다. 그게 없으면 그 학생들은 색도 슬러그도 활성 명부에서
    // 못 찾아, 이름만 뜨고 테마가 안 붙는다(2026-08-29 「에무랑 카사크롬도 테마
    // 해결해봐」). 이름이 겹칠 때 고른 쪽이 이기는 것도 같은 함수가 정한다.
    let chars = (!cfg!(test)).then(kasa_characters::character::roster_in_use).flatten();
    roster_of(chars.as_ref())
}

/// 소스 주입 버전 — 「테마가 있으면 그것, 없거나 깨졌으면 번들」 배선만 떼어 놓은 것.
/// `build_roster` 가 파일을 읽는 한 이 갈래는 사용자 환경 없이 검증할 수 없었다.
fn roster_of(chars: Option<&serde_json::Value>) -> Roster {
    let bundled = Roster { slugs: CHARACTER_SLUGS, accents: CHARACTER_ACCENTS };
    chars.and_then(roster_from).unwrap_or(bundled)
}

/// JSON 주입 버전(테스트용) — 활성 로스터 해석과 분리해 파일 없이 검증한다.
/// 쓸 만한 항목이 하나도 없으면 None → 호출부가 번들로 떨어진다.
///
/// **`&'static` 으로 새는 것은 의도다.** 조회 함수들이 `Option<&'static str>` 을 주고
/// 호출부가 그걸 그대로 들고 다닌다 — String 으로 바꾸면 렌더 경로가 매 프레임
/// 할당하게 된다. 로스터는 80명 남짓이고 테마 전환은 사용자가 손으로 하는 일이라,
/// 전환 한 번에 수 KB 가 남는 쪽을 택했다.
fn roster_from(chars: &serde_json::Value) -> Option<Roster> {
    let mut slugs: Vec<(&'static str, &'static str)> = Vec::new();
    let mut accents: Vec<(&'static str, u32)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for m in roster_entries(chars) {
        let (Some(name), Some(slug)) = (
            m.get("name").and_then(|v| v.as_str()),
            m.get("slug").and_then(|v| v.as_str()),
        ) else {
            continue;
        };
        // `leader` 는 `leaders[0]` 을 한 번 더 적어 둔 하위호환 필드다(build.rs 와
        // 같은 규칙으로 접는다). 슬러그가 빈 캐릭터는 그림도 인박스도 없어 건너뛴다.
        if name.is_empty() || slug.is_empty() || !seen.insert(name.to_string()) {
            continue;
        }
        let name: &'static str = Box::leak(name.to_string().into_boxed_str());
        slugs.push((name, Box::leak(slug.to_string().into_boxed_str())));
        if let Some(c) = m.get("header_color").and_then(|v| v.as_str()).and_then(parse_hex_rgb) {
            accents.push((name, c));
        }
    }
    if slugs.is_empty() {
        return None;
    }
    Some(Roster {
        slugs: Box::leak(slugs.into_boxed_slice()),
        accents: Box::leak(accents.into_boxed_slice()),
    })
}

/// leader/leaders/members 를 한 줄로 편다.
fn roster_entries(chars: &serde_json::Value) -> Vec<&serde_json::Value> {
    let mut v = Vec::new();
    if let Some(l) = chars.get("leader") {
        v.push(l);
    }
    for k in ["leaders", "members"] {
        if let Some(a) = chars.get(k).and_then(|x| x.as_array()) {
            v.extend(a.iter());
        }
    }
    v
}

/// `"#6BCF7F"` → `0x6bcf7f`. 어긋나면 None — 그 캐릭터만 무색으로 두고 넘어간다.
/// 로스터 전체를 번들로 되돌릴 일은 아니다(색 하나 빠진 것과 테마가 통째로 안 뜨는
/// 것은 사용자에게 전혀 다른 사고다).
fn parse_hex_rgb(s: &str) -> Option<u32> {
    let h = s.strip_prefix('#').unwrap_or(s);
    if h.len() != 6 {
        return None;
    }
    u32::from_str_radix(h, 16).ok()
}

/// 캐릭터명 → 에셋 슬러그.
pub fn character_slug(name: &str) -> Option<&'static str> {
    roster().slugs.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)
}

/// 캐릭터명 → **teammate agent 이름에 쓰는** 슬러그. 어느 명단에도 없는 캐릭터만
/// 해시 축약으로 떨어진다(inbox 파일명이 이 슬러그라 한글은 "---" 로 붕괴한다).
///
/// 셰임이 굽는 case 분기(`teammate_case_arms`)와 split 이 미리 알려 주는 이름
/// (`PtyBackend::pane_agent`)이 **이 하나를** 쓴다. 두 벌이 되면 부른 쪽이 닿지 않는
/// 인박스에 브리프를 넣고도 성공으로 읽는다 — 어긋나도 오류가 안 나는 종류의 버그다.
///
/// 활성 명단만 보던 것을 **전 테마 합집합**으로 넓혔다(2026-08-26). 재배정·resume 으로
/// 다른 테마 학생이 앉은 pane 이 그 전엔 `s`+해시로 떨어졌는데, 그 이름은 사람도 못
/// 읽고 셰임의 case 표에도 없어서 **셰임은 이름 붙이기를 통째로 포기**했다 — 그러면
/// claude 가 cwd 로 지은 이름(`kasaterm-2d`)이 남아, 미리 알려 준 이름으로 말을 걸면
/// 「그런 이름 없다」가 된다. persona 가 이미 같은 이유로 합집합(`persona_for_any`)을
/// 쓰고 있었다.
pub fn agent_slug(name: &str) -> String {
    // Mirrored image keys are viewer-local GPU identities, never inbox names.
    character_slug(name).or_else(|| slug_beyond_active(name, other_rosters()))
        .map(String::from)
        .unwrap_or_else(|| kasa_students::team::ascii_ident(name))
}

/// 슬러그 → 캐릭터명 — 팀원 agent 이름("kasa_kaze-9c88")의 로마자 앞부분에서 보낸
/// 학생을 역추적할 때 쓴다(접힌 팀메시지 줄 학생색).
pub fn slug_character(slug: &str) -> Option<&'static str> {
    roster().slugs.iter().find(|(_, s)| *s == slug).map(|(n, _)| *n)
}

/// `slug_character` 의 합집합 판 — agent 이름(`kasa_asahi-p4-v32`)의 로마자 머리로
/// 학생을 되짚는 자리들이 쓴다.
///
/// 이 역매핑이 활성 명부만 보면, 테마를 바꾼 순간 옛 이름 pane 이 보낸 메시지의
/// 발신자가 통째로 「모르는 사람」이 된다 — 학생색·프사·이름 표시가 한꺼번에 빠지는
/// 실사고가 이미 한 번 있었다(2026-08-20, 발신 pane dismiss 로 명부가 사라진 경우).
pub fn slug_character_any(slug: &str) -> Option<&'static str> {
    slug_character(slug).or_else(|| name_beyond_active(slug, other_rosters()))
}

/// `slug_beyond_active` 의 역방향 — 같은 이유로 명부를 주입받는다.
fn name_beyond_active(slug: &str, extra: &[Roster]) -> Option<&'static str> {
    CHARACTER_SLUGS.iter().find(|(_, s)| *s == slug).map(|(n, _)| *n).or_else(|| {
        extra.iter().find_map(|r| r.slugs.iter().find(|(_, s)| *s == slug).map(|(n, _)| *n))
    })
}

/// The banner fits a brief greeting and uses the roster's configured title.
pub fn character_welcome(name: &str, user: &str, addressee_override: Option<&str>) -> Option<String> {
    let addressee = addressee_override.map(str::to_owned).unwrap_or_else(|| {
        let title = kasa_characters::character::characters_json()
            .and_then(|roster| roster.get("user_title").and_then(serde_json::Value::as_str).map(str::to_owned))
            .unwrap_or_else(|| "선생님".into());
        format!("{user} {title}").trim().to_owned()
    });
    Some(match name {
        "츠유" => format!("{addressee}, 오셨네요."),
        "아메" => format!("{addressee}, 어서 오세요!"),
        _ => format!("{addressee}, 어서 오세요."),
    })
}

/// `[r,g,b,a]` → CSS hex. 알파가 불투명하면 6자리로 — 대부분이 그렇고, 8자리를
/// 강요하면 사람이 읽는 값이 전부 `ff` 꼬리를 달게 된다. CSS 는 둘 다 받는다.
fn css_hex(c: [u8; 4]) -> String {
    if c[3] == 255 {
        format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
    } else {
        format!("#{:02x}{:02x}{:02x}{:02x}", c[0], c[1], c[2], c[3])
    }
}

pub(crate) fn document_tokens_json() -> serde_json::Value {
    serde_json::json!({
        "mode": if current_is_light() { "light" } else { "dark" },
        "background": css_hex(bg()),
        "foreground": css_hex(fg()),
        "muted": css_hex(text_dim()),
        "border": css_hex(border()),
        "surface": css_hex(surface()),
        "surfaceHover": css_hex(surface_hover()),
        "surfaceActive": css_hex(surface_active()),
        "accent": css_hex(accent()),
        "selection": css_hex(crate::cells::ITERM_SELECTION),
        "checkboxForeground": css_hex(foreground_on(accent())),
        "danger": css_hex(danger()),
        "success": css_hex(success()),
    })
}

/// 지금 화면에 쓰이는 디자인 토큰 전부 — 웹뷰 UI 가 `--kt-*` CSS 변수로 심어
/// 네이티브와 같은 색·같은 실루엣으로 그린다(`GET /design-tokens`).
///
/// **`Palette`/`Shape` 구조체를 직렬화하지 않는다.** 그 둘은 *프리셋*이고, 살아
/// 있는 값은 `color_slot!`·`f32_slot!` 의 atomic 슬롯 안에 있다. 사용자가 팔레트에서
/// 색을 하나 고치면(custom 테마) 슬롯만 바뀌고 프리셋 상수는 그대로다 — 구조체를
/// 직렬화하면 그 편집이 통째로 무시된 값이 나가는데, **타입이 맞아 오류가 안 난다.**
/// 그래서 여기서는 reader 함수만 부른다. 이 규칙이 깨지면 웹 화면의 색이 네이티브와
/// 조용히 갈린다.
/// 캐릭터별 고정 accent 를 `{이름: hex}` 로. 색 정본은 활성 로스터 하나이고,
/// 이 함수는 그것을 웹이 읽을 모양으로만 옮긴다.
fn character_accents_json() -> serde_json::Value {
    let mut m = serde_json::Map::new();
    for (name, _) in character_slugs() {
        if let Some(c) = character_accent(name) {
            m.insert((*name).to_string(), serde_json::Value::String(css_hex(c)));
        }
    }
    if let Some(c) = character_accent("KASA") {
        m.insert("KASA".to_string(), serde_json::Value::String(css_hex(c)));
    }
    serde_json::Value::Object(m)
}

pub fn tokens_json() -> serde_json::Value {
    serde_json::json!({
        // 프리셋 키·accent 이름은 색만으로 되짚을 수 없어 따로 추적된다
        // (`CURRENT_THEME`) — 웹 UI 의 선택 표시가 이걸 쓴다.
        "theme": theme_name(),
        "accent_name": accent_name(),
        // 폰이 셀 글자색을 데스크톱과 같은 바닥(cells.rs 의 enforce_min_contrast)으로
        // 보정하려면 설정값이 필요하다 — 색만 보내면 원색 그대로 그려 다른 테마로 보인다.
        "min_contrast": min_contrast(),
        "palette": {
            "bg": css_hex(bg()),
            "pane_bg": css_hex(pane_base()),
            "header_bg": css_hex(header_base()),
            "sidebar_bg": css_hex(sidebar_bg()),
            "titlebar_bg": css_hex(titlebar_bg()),
            "side_panel_bg": css_hex(side_panel_bg()),
            "fg": css_hex(fg()),
            "surface": css_hex(surface()),
            "surface_hover": css_hex(surface_hover()),
            "surface_active": css_hex(surface_active()),
            "border": css_hex(border()),
            "accent": css_hex(accent()),
            "accent_text_bg": css_hex(enforce_contrast_at(accent(), bg(), 4.5)),
            "accent_text_surface": css_hex(enforce_contrast_at(accent(), surface(), 4.5)),
            "on_accent": css_hex(foreground_on(accent())),
            "text": css_hex(text()),
            "text_dim": css_hex(text_dim()),
            "text_mute": css_hex(text_mute()),
            "success": css_hex(success()),
            "success_text_bg": css_hex(enforce_contrast_at(success(), bg(), 4.5)),
            "success_text_surface": css_hex(enforce_contrast_at(success(), surface(), 4.5)),
            "danger": css_hex(danger()),
            "on_danger": css_hex(foreground_on(danger())),
            "danger_text_bg": css_hex(enforce_contrast_at(danger(), bg(), 4.5)),
            "danger_text_surface": css_hex(enforce_contrast_at(danger(), surface(), 4.5)),
            // 테마 슬롯이 아니라 고정값이다 — 「내 손을 기다린다」는 취향이 아니라
            // 신호이고, 테마마다 달라지면 같은 뜻이 창마다 다른 색으로 읽힌다.
            "attention": css_hex(attention()),
            "on_attention": css_hex(foreground_on(attention())),
            "attention_text_bg": css_hex(enforce_contrast_at(attention(), bg(), 4.5)),
            "attention_text_surface": css_hex(enforce_contrast_at(attention(), surface(), 4.5)),
            "syn_keyword": css_hex(syn_keyword()),
            "syn_string": css_hex(syn_string()),
            "syn_number": css_hex(syn_number()),
            "syn_comment": css_hex(syn_comment()),
            "syn_function": css_hex(syn_function()),
            "syn_type": css_hex(syn_type()),
        },
        "ansi": (0..16)
            .map(|i| {
                let c = ansi16(i);
                css_hex([c[0], c[1], c[2], 255])
            })
            .collect::<Vec<_>>(),
        // 캐릭터별 고정 accent(이름 → hex). 팔레트와 달리 **테마가 정하는 값**이라
        // 여기 실어야 한다 — 전에는 웹이 이 표를 `lib/mcp.ts` 에 손으로 베껴 뒀고,
        // 그게 번들 로스터에 얼어붙어 있어서 사용자가 만든 테마의 색이 쿠모
        // 창에 영영 닿지 않았다(커스텀 캐릭터는 아예 표에 없어 색이 pane 번호
        // 순환색으로 떨어졌다). 정본은 활성 로스터 하나다.
        "character_accents": character_accents_json(),
        // 형태는 색과 독립된 축이다(같은 팔레트를 어떤 실루엣으로도 입을 수 있게).
        // px 숫자로 내보내 웹이 `calc()` 없이 그대로 쓴다.
        "shape": {
            "radius_sm": radius_sm(),
            "radius_md": radius_md(),
            "border_w": border_w(),
            "shadow_offset": shadow_offset(),
            "roundness": roundness(),
            "pixel_chrome": pixel_chrome(),
        },
    })
}

#[cfg(test)]
mod roster_tests {
    use super::*;

    #[test]
    fn each_device_colour_makes_a_ground_of_its_own() {
        let (dark, amber) = ([45, 48, 58, 255], [208, 154, 34, 255]);
        let sum = |c: [u8; 4]| c[..3].iter().map(|v| i32::from(*v)).sum::<i32>();
        let tinted = washed(dark, amber, 0.86, 0.046, false);
        assert!(tinted[0] > tinted[1] && tinted[1] >= tinted[2], "노란 기기는 따뜻해진다: {tinted:?}");
        assert!(sum(tinted) < sum(dark), "본디 바탕보다 깊다: {tinted:?}");
        assert_eq!(washed(dark, amber, 0.86, 0.0, false), dark, "진하기 0 은 본디 바탕이다");
        // 폰(`device_wash.dart`)이 같은 식을 쓴다 — 두 쪽 시험이 같은 값을 본다.
        let mint = [52, 208, 182, 255];
        assert_eq!(washed([42, 50, 60, 255], mint, 0.86, 0.046, false), [3, 45, 47, 255]);
        assert_eq!(washed([37, 44, 53, 255], mint, 0.80, 0.028, false), [11, 33, 35, 255]);
        // 자동으로 배정하는 색끼리는 바탕만 봐도 어느 기기인지 갈린다. 칸은 옅어서 사이드바만큼 벌어지지는 않는다.
        for (level, chroma, least) in [(0.86, 0.046, 16), (0.80, 0.028, 8)] {
            let grounds: Vec<_> = crate::render::pane_identity::DEVICE_COLOR_PRESETS.iter().map(|(name, tint)| (name, washed(dark, *tint, level, chroma, false))).collect();
            for (i, (name, ground)) in grounds.iter().enumerate() {
                assert!((to_oklab(*ground)[0] - to_oklab(grounds[0].1)[0]).abs() < 0.02, "{name} 만 밝거나 어둡다: {ground:?}");
                assert!(ground[..3].iter().all(|v| *v > 0), "{name} 의 색이 잘렸다: {ground:?}");
                for (other, theirs) in &grounds[..i] {
                    let apart: i32 = (0..3).map(|c| (i32::from(ground[c]) - i32::from(theirs[c])).abs()).sum();
                    assert!(apart >= least, "{name} 와 {other} 의 바탕이 비슷하다: {ground:?} {theirs:?}");
                }
            }
        }
    }

    #[test]
    fn character_appearance_and_persona_are_independent() {
        for appearance in [false, true] {
            for persona in [false, true] {
                assert_eq!(character_appearance_from(&serde_json::json!({
                    "character_appearance": appearance, "claude_persona": persona,
                })), appearance);
            }
        }
        assert!(character_appearance_from(&serde_json::json!({"claude_persona": false})));
    }

    #[test]
    fn document_colors_use_live_terminal_tokens() {
        let tokens = document_tokens_json();
        for (key, color) in [
            ("background", bg()), ("foreground", fg()), ("accent", accent()),
            ("muted", text_dim()), ("border", border()), ("surface", surface()),
            ("surfaceHover", surface_hover()), ("surfaceActive", surface_active()),
            ("selection", crate::cells::ITERM_SELECTION),
            ("checkboxForeground", foreground_on(accent())),
        ] {
            assert_eq!(tokens[key].as_str(), Some(css_hex(color).as_str()), "{key}");
        }
        assert_eq!(tokens["mode"], if current_is_light() { "light" } else { "dark" });
    }

    #[test]
    fn 보조_본문은_최소_대비를_넘긴다() {
        let bg = [37, 44, 53, 255];
        let dim = enforce_contrast_at([120, 126, 138, 255], bg, 4.5);
        assert!(contrast_of(luminance(dim), luminance(bg)) >= 4.5);
    }

    #[test]
    fn 채움과_상태_글자는_각_배경의_최소_대비를_넘긴다() {
        for fill in [accent(), success(), danger(), attention(), [128, 128, 128, 255]] {
            assert!(contrast_of(luminance(foreground_on(fill)), luminance(fill)) >= 4.5);
        }
        for status in [accent(), success(), danger(), attention()] {
            let text_bg = enforce_contrast_at(status, bg(), 4.5);
            let text_surface = enforce_contrast_at(status, surface(), 4.5);
            assert!(contrast_of(luminance(text_bg), luminance(bg())) >= 4.5);
            assert!(contrast_of(luminance(text_surface), luminance(surface())) >= 4.5);
        }
        let tokens = tokens_json();
        let palette = tokens["palette"].as_object().unwrap();
        for key in [
            "accent_text_bg", "accent_text_surface", "success_text_bg", "success_text_surface",
            "danger_text_bg", "danger_text_surface", "attention_text_bg", "attention_text_surface",
            "on_accent", "on_danger", "on_attention",
        ] {
            assert!(palette.get(key).and_then(|v| v.as_str()).is_some(), "누락된 역할 토큰: {key}");
        }
    }

    /// 런타임 로스터는 같은 JSON 에서 **코드젠과 똑같은 표**를 구워야 한다.
    ///
    /// 두 벌이 어긋나도 컴파일도 실행도 통과한다 — 슬러그는 teammate inbox 파일명이라,
    /// 한쪽에만 있는 학생에게 보낸 브리프는 아무도 안 읽는 우편함에 들어가고 보낸 쪽은
    /// 성공으로 읽는다. 코드젠을 폴백으로 남긴 이상 이 대조가 그 위험을 대신 막는다.
    #[test]
    fn runtime_roster_matches_codegen() {
        let raw = include_str!("../collab-hooks/characters.json");
        let chars: serde_json::Value = serde_json::from_str(raw).expect("번들 로스터 파싱");
        let r = roster_from(&chars).expect("번들 로스터를 굽지 못했다");
        assert_eq!(r.slugs, CHARACTER_SLUGS, "이름↔슬러그 표가 코드젠과 어긋난다");
        assert_eq!(r.accents, CHARACTER_ACCENTS, "이름→색 표가 코드젠과 어긋난다");
    }

    /// 쓸 항목이 없는 JSON 은 번들로 떨어진다 — 깨진 테마가 로스터를 비우면 캐릭터
    /// 배정이 통째로 멈추는데, 그건 오류가 아니라 「학생이 안 뜬다」로만 보인다.
    #[test]
    fn empty_or_broken_roster_falls_back() {
        assert!(roster_from(&serde_json::json!({})).is_none());
        assert!(roster_from(&serde_json::json!({ "members": [] })).is_none());
        // 이름만 있고 슬러그가 없는 항목은 그림도 인박스도 없어 쓸 수 없다.
        assert!(roster_from(&serde_json::json!({ "members": [{ "name": "이름만" }] })).is_none());
    }

    /// 쓸 게 없으면 **실제로 번들이 서는지**. 위 테스트는 `roster_from` 이 None 을
    /// 준다는 데까지고, 그 None 이 번들로 이어지는 배선은 파일을 읽는 `build_roster`
    /// 안에 묻혀 있어 사용자 환경 없이는 검증할 수 없었다.
    #[test]
    fn roster_of_falls_back_to_bundled() {
        assert_eq!(roster_of(None).slugs, CHARACTER_SLUGS);
        assert_eq!(roster_of(Some(&serde_json::json!({ "members": [] }))).slugs, CHARACTER_SLUGS);
        let themed = serde_json::json!({ "members": [{ "name": "가", "slug": "ga" }] });
        assert_eq!(roster_of(Some(&themed)).slugs, &[("가", "ga")]);
    }

    /// **테스트는 이 컴퓨터의 `~/.config/kasaterm` 과 무관해야 한다.** 이게 깨졌다면
    /// 활성 로스터가 다시 사용자 설정을 타는 것이고, 그러면 테마를 고른 컴퓨터에서만
    /// 번들 이름으로 조회하는 테스트 십수 개가 한꺼번에 무너진다 — 코드 회귀가 아닌데
    /// 회귀로 보이므로 원인을 찾는 데 그만큼이 든다.
    #[test]
    fn active_roster_is_bundled_under_test() {
        assert_eq!(roster().slugs, CHARACTER_SLUGS, "테스트가 사용자 로스터를 읽고 있다");
        assert_eq!(roster().accents, CHARACTER_ACCENTS);
    }

    /// 색이 어긋난 캐릭터 하나가 로스터 전체를 번들로 되돌리면 안 된다 — 색 하나가
    /// 빠지는 것과 테마가 통째로 안 뜨는 것은 사용자에게 전혀 다른 사고다.
    #[test]
    fn bad_color_drops_only_that_accent() {
        let v = serde_json::json!({
            "members": [
                { "name": "가", "slug": "ga", "header_color": "#FF0000" },
                { "name": "나", "slug": "na", "header_color": "빨강" },
                { "name": "다", "slug": "da" },
            ]
        });
        let r = roster_from(&v).expect("색이 어긋나도 로스터는 서야 한다");
        assert_eq!(r.slugs.len(), 3);
        assert_eq!(r.accents, &[("가", 0xff0000)]);
    }

    /// `leader` 는 `leaders[0]` 을 한 번 더 적어 둔 하위호환 필드라 접혀야 한다.
    #[test]
    fn duplicate_leader_entry_folds() {
        let one = serde_json::json!({ "name": "쿠모", "slug": "kasa_kumo" });
        let v = serde_json::json!({ "leader": one, "leaders": [one], "members": [] });
        let r = roster_from(&v).unwrap();
        assert_eq!(r.slugs, &[("쿠모", "kasa_kumo")]);
    }

    /// 합집합 조회 — 활성 밖 갈래가 **양방향**을 다 닫는가.
    ///
    /// tell 마커는 발신 pane 의 테마로 찍히므로 두 방향이 다 생긴다: 테마를 켠
    /// 화면의 옛 이름(번들), 번들 화면의 새 테마 이름(설치 테마). 한쪽만 닫으면
    /// 반대 방향에서 마커가 그대로 노출된다.
    #[test]
    fn accent_beyond_active_covers_both_directions() {
        // 활성 밖 + 번들 안. 색까지 번들 표와 같아야 한다 — 되는대로 아무 색이나
        // 칠하면 「색이 곧 학생」이 깨진다.
        let tsuyu = CHARACTER_ACCENTS.iter().find(|(n, _)| *n == "츠유").map(|(_, c)| *c);
        assert_eq!(
            accent_beyond_active("츠유", &[]),
            tsuyu.map(|rgb| unpack((rgb << 8) | 0xff)),
            "테마를 켠 화면의 옛 이름이 안 닫힌다"
        );

        // 활성 밖 + 설치 테마 안.
        let themed = serde_json::json!({
            "members": [{ "name": "별솔", "slug": "star-pine", "header_color": "#4A90D9" }]
        });
        let extra = [roster_from(&themed).expect("테마 명부")];
        assert_eq!(accent_beyond_active("별솔", &extra), Some([0x4a, 0x90, 0xd9, 255]));
        assert_eq!(slug_beyond_active("별솔", &extra), Some("star-pine"));
        // 역방향도 같은 범위여야 한다 — agent 이름(`star-pine-p2-1uc`)의 로마자
        // 머리로 학생을 되짚는 자리가 이걸 쓴다.
        assert_eq!(name_beyond_active("star-pine", &extra), Some("별솔"));
        assert_eq!(name_beyond_active("kasa_tsuyu", &[]), Some("츠유"));

        // 어느 명부에도 없으면 None — **이 None 이 가짜 마커 문지기다.** 사람이
        // 본문에 친 `⟦메모⟧` 까지 걷어내면 화면 내용을 조용히 바꾸는 셈이 된다.
        assert!(accent_beyond_active("없는캐릭", &extra).is_none());
        assert!(character_accent_any("없는캐릭").is_none());
        assert!(character_slug_any("없는캐릭").is_none());
        assert!(name_beyond_active("없는슬러그", &extra).is_none());
        assert!(slug_character_any("없는슬러그").is_none());
    }

    /// pane 색(테두리·프사·스피너)이 **합집합을 보는가**.
    ///
    /// 2026-08-25: 다른 테마 로 바꾼 `%12` 가 이름·얼굴만 새 학생이고 색은 앞
    /// 학생 것으로 남았다. 원인은 이 자리가 활성 로스터만 보는 조회를 쓰고 있던
    /// 것 — 다른 테마 학생으로 바꾸는 건 지원되는 조작이라(2026-08-24 지시)
    /// 활성 밖 이름이 정상적으로 들어온다.
    #[test]
    fn pane_accent_covers_installed_themes() {
        let themed = serde_json::json!({
            "members": [{ "name": "별솔", "slug": "star-pine", "header_color": "#4A90D9" }]
        });
        let extra = [roster_from(&themed).expect("테마 명부")];
        // 활성 밖이지만 설치 테마 안 — 색이 나와야 한다. 되돌리면 여기서 None 이다.
        assert_eq!(
            accent_n_with("별솔", 0, &extra),
            Some([0x4a, 0x90, 0xd9, 255]),
            "다른 테마로 바꾼 pane 이 색을 못 찾는다"
        );
        // 같은 학생이 둘 이상 떠 있을 때의 변주도 활성 안과 같은 사다리를 탄다.
        assert_eq!(
            accent_n_with("별솔", 1, &extra),
            Some(accent_variant([0x4a, 0x90, 0xd9, 255], 1))
        );
        // 활성 안 이름은 그대로 — 넓힌 조회가 기존 색을 바꾸면 안 된다.
        assert_eq!(accent_n_with("츠유", 0, &extra), character_accent("츠유"));
        // 어느 명부에도 없으면 None. 이 None 이 「색이 곧 학생」의 문지기다.
        assert!(accent_n_with("없는캐릭", 0, &extra).is_none());
    }

    /// 합집합이어도 **활성이 먼저다** — 같은 이름을 두 명부가 다른 색으로 가지면
    /// 화면은 지금 고른 테마의 색을 보여야 한다. 그리고 로스터 밖 특례(KASA)가
    /// 합집합 경로에서도 살아 있어야 한다(에이전트 목록 뷰의 조직색).
    #[test]
    fn accent_any_prefers_active_and_keeps_workspace_color() {
        let active = character_accent("츠유").expect("번들 활성");
        assert_eq!(character_accent_any("츠유"), Some(active));
        assert_eq!(character_accent_any("KASA"), character_accent("KASA"));
        assert!(character_accent_any("KASA").is_some());
    }

    /// 캐시를 비우고 다시 부르면 새로 굽는다.
    ///
    /// 데드락 감시도 겸한다 — `build_roster` 안에서 누가 `roster()` 를 부르면 쓰기
    /// 잠금을 잡은 채 읽기를 기다려 그대로 멈춘다. 그 회귀는 이 테스트가 매달린다.
    #[test]
    fn cache_invalidates_without_deadlock() {
        let before = roster().slugs.len();
        invalidate_roster();
        assert_eq!(roster().slugs.len(), before);
    }
}

#[cfg(test)]
mod custom_theme_tests {
    use super::*;
    #[test]
    fn a_pale_student_cursor_stays_visible_on_a_light_pane() {
        use kasa_gridview::palette::{contrast_of, luminance};
        let light = [250, 250, 250, 255];
        let dark = [37, 44, 53, 255];
        let pale = [235, 235, 245, 255];
        let on = |fg, bg| contrast_of(luminance(fg), luminance(bg));
        assert!(on(pale, light) < 3.0);
        assert!(on(enforce_contrast_at(pale, light, 3.0), light) >= 2.95);
        assert!(on(enforce_contrast_at(pale, dark, 3.0), dark) >= 2.95);
    }
    #[test]
    fn custom_surfaces_are_independent_and_legacy_colors_keep_their_defaults() {
        let legacy = custom_palette(&serde_json::json!({"base":"dark", "bg":"#102030"}));
        assert_eq!(legacy.surface_colors().pane, legacy.bg);
        assert_eq!(legacy.surface_colors().header, legacy.bg);
        assert_eq!(legacy.surface_colors().titlebar(), legacy.bg);
        assert_eq!(legacy.surface_colors().side_panel(), legacy.surface_colors().sidebar);
        let custom = custom_palette(&serde_json::json!({
            "base":"dark", "bg":"#102030", "pane_bg":"#203040",
            "header_bg":"#304050", "sidebar_bg":"#405060"
        }));
        assert_eq!(custom.bg, [0x10, 0x20, 0x30, 255]);
        assert_eq!(custom.surface_colors().pane, [0x20, 0x30, 0x40, 255]);
        assert_eq!(custom.surface_colors().header, [0x30, 0x40, 0x50, 255]);
        assert_eq!(custom.surface_colors().sidebar, [0x40, 0x50, 0x60, 255]);
        assert_eq!(custom.surface_colors().titlebar(), custom.surface_colors().header);
        assert_eq!(custom.surface_colors().side_panel(), custom.surface_colors().sidebar);
        assert_eq!(PALETTE_KEYS.len() + 16, SURFACE_PALETTE_START);
    }

    #[test]
    fn titlebar_and_right_panel_colors_round_trip_without_changing_legacy_slots() {
        let mut entry = custom_theme_seed("graphite", "independent", "Independent");
        entry["pane_bg"] = serde_json::json!("#112233");
        entry["header_bg"] = serde_json::json!("#223344");
        entry["sidebar_bg"] = serde_json::json!("#334455");
        entry["titlebar_bg"] = serde_json::json!("#445566");
        entry["side_panel_bg"] = serde_json::json!("#556677");
        let encoded = serde_json::to_string(&entry).unwrap();
        let decoded: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        let colors = custom_palette(&decoded).surface_colors();
        assert_eq!(colors.pane, [0x11, 0x22, 0x33, 255]);
        assert_eq!(colors.header, [0x22, 0x33, 0x44, 255]);
        assert_eq!(colors.sidebar, [0x33, 0x44, 0x55, 255]);
        assert_eq!(colors.titlebar(), [0x44, 0x55, 0x66, 255]);
        assert_eq!(colors.side_panel(), [0x55, 0x66, 0x77, 255]);
        assert_eq!(SURFACE_PALETTE_START, 27);
        assert_eq!(SURFACE_PALETTE_KEYS.iter().map(|(key, _)| *key).collect::<Vec<_>>(),
            ["pane_bg", "header_bg", "sidebar_bg", "titlebar_bg", "side_panel_bg"]);
        assert_eq!(PALETTE_SLOT_COUNT, 32);
        let saved = serde_json::json!({"custom_themes":[decoded]});
        let slots = crate::settings::palette_hex_list(&saved, Some("independent"));
        assert_eq!(&slots[27..], ["#112233", "#223344", "#334455", "#445566", "#556677"]);
    }

    #[test]
    fn new_neutral_palettes_keep_readable_text_on_every_default_surface() {
        for palette in [&FROST_LIGHT, &FROST_DARK, &GRAPHITE, &INK, &PAPER, &MIST] {
            let surfaces = palette.surface_colors();
            for fill in [palette.bg, palette.surface, surfaces.pane, surfaces.header, surfaces.sidebar,
                surfaces.titlebar(), surfaces.side_panel()] {
                for ink in [palette.fg, palette.text, palette.text_dim] {
                    assert!(contrast_of(luminance(fill), luminance(ink)) >= 4.5);
                }
            }
        }
    }
    use serde_json::json;

    /// 하나뿐이던 시절의 `custom_theme` 오브젝트는 첫 항목으로 읽혀야 한다 —
    /// 안 그러면 업데이트한 사람의 팔레트가 목록에서 통째로 사라진다.
    #[test]
    fn legacy_object_reads_as_first_entry() {
        let s = json!({ "custom_theme": { "base": "light", "bg": "#112233" } });
        let list = custom_themes(&s);
        assert_eq!(list.len(), 1);
        assert_eq!(custom_slug(&list[0]), LEGACY_CUSTOM_SLUG);
        assert_eq!(custom_palette(&list[0]).bg, [0x11, 0x22, 0x33, 255]);
        // 옛 `theme: "custom"` 값도 그 항목을 가리킨다.
        assert_eq!(custom_key("custom"), Some(""));
        assert!(find_custom(&list, "").is_some());
    }

    /// 새 형식이 있으면 옛 오브젝트는 안 읽는다 — 둘 다 읽으면 마이그레이션 뒤
    /// 첫 항목이 두 벌로 보인다.
    #[test]
    fn array_wins_over_legacy_object() {
        let s = json!({
            "custom_theme": { "base": "dark", "bg": "#000000" },
            "custom_themes": [{ "slug": "a", "label": "A", "base": "dark" }],
        });
        let list = custom_themes(&s);
        assert_eq!(list.len(), 1);
        assert_eq!(custom_slug(&list[0]), "a");
    }

    /// `custom:<slug>` 는 그 항목을, 없는 slug 는 첫 항목으로 떨어진다(파일을
    /// 손으로 고쳐 사라진 slug 를 가리키게 됐을 때 아무것도 안 입는 것보다 낫다).
    #[test]
    fn slug_selects_entry_and_falls_back() {
        let s = json!({ "custom_themes": [
            { "slug": "one", "base": "dark", "bg": "#010101" },
            { "slug": "two", "base": "dark", "bg": "#020202" },
        ]});
        let list = custom_themes(&s);
        assert_eq!(custom_key("custom:two"), Some("two"));
        assert_eq!(custom_palette(find_custom(&list, "two").unwrap()).bg, [2, 2, 2, 255]);
        assert_eq!(custom_palette(find_custom(&list, "없다").unwrap()).bg, [1, 1, 1, 255]);
        assert_eq!(custom_key("dark"), None);
    }

    /// 새 이름은 기존 slug·라벨 어느 쪽과도 안 겹친다 — 겹치면 두 카드가 같은
    /// 이름으로 뜨고, slug 가 겹치면 편집이 남의 팔레트로 들어간다.
    #[test]
    fn new_names_avoid_collisions() {
        let list = vec![
            json!({ "slug": "palette-1", "label": "Custom 1" }),
            json!({ "slug": "palette-3", "label": "Custom 2" }),
        ];
        // 3번째 후보는 slug 만 겹치는데도 통째로 건너뛴다 — 한쪽만 피하면
        // `palette-3` 두 벌이 생겨 편집이 남의 팔레트로 들어간다.
        let (slug, label) = next_custom_name(&list);
        assert_eq!((slug.as_str(), label.as_str()), ("palette-4", "Custom 4"));
        assert_eq!(next_custom_name(&[]).0, "palette-1");
    }

    /// system 밝기 슬롯은 실재하는 카드 키로 굳혀 나가야 한다 — 설정 화면이 그
    /// 문자열을 카드 키와 견주므로, 옛 `"custom"` 이나 지워진 slug 를 그대로
    /// 내보내면 배정해 둔 사실이 화면에서 사라진다.
    #[test]
    fn system_slot_normalizes_custom_keys() {
        // 옛 값 "custom" → 첫 항목의 실제 키.
        let s = json!({
            "theme_system_dark": "custom",
            "custom_themes": [{ "slug": "one", "base": "dark" }],
        });
        assert_eq!(system_slot_theme_in(&s, false), "custom:one");
        // 가리키던 팔레트가 사라졌으면 내장으로 — apply_system_palette 의 폴백과
        // 같은 판정이라 화면과 실제 색이 어긋나지 않는다.
        let gone = json!({ "theme_system_dark": "custom:없다", "custom_themes": [] });
        assert_eq!(system_slot_theme_in(&gone, false), "dark");
        // 프리셋과 미설정은 그대로.
        let preset = json!({ "theme_system_light": "kasa-light" });
        assert_eq!(system_slot_theme_in(&preset, true), "kasa-light");
        assert_eq!(system_slot_theme_in(&json!({}), true), "light");
    }

    /// 시드는 base 를 그대로 베끼고, 부분 항목은 빠진 키만 base 에서 채운다.
    #[test]
    fn seed_copies_base_and_partial_entry_inherits() {
        let seed = custom_theme_seed("catppuccin-mocha", "s", "L");
        assert_eq!(custom_slug(&seed), "s");
        assert_eq!(custom_label(&seed), "L");
        assert_eq!(custom_palette(&seed).bg, CATPPUCCIN_MOCHA.bg);
        assert_eq!(custom_palette(&seed).ansi, CATPPUCCIN_MOCHA.ansi);
        // bg 만 적힌 항목: 나머지는 base 값.
        let partial = json!({ "base": "gruvbox-dark", "bg": "#ff0000" });
        let p = custom_palette(&partial);
        assert_eq!(p.bg, [0xff, 0, 0, 255]);
        assert_eq!(p.text, GRUVBOX_DARK.text);
    }
}

#[cfg(test)]
mod accent_tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn ordinal_orders_same_character_panes_by_pane_id() {
        let mut m = HashMap::new();
        m.insert("%7".to_string(), "시오".to_string());
        m.insert("%2".to_string(), "시오".to_string());
        m.insert("%3".to_string(), "나기".to_string());
        assert_eq!(character_ordinal(&m, "%2"), 0);
        assert_eq!(character_ordinal(&m, "%7"), 1);
        assert_eq!(character_ordinal(&m, "%3"), 0);
        assert_eq!(character_ordinal(&m, "%99"), 0); // 미배정 pane
    }

    #[test]
    fn variant_distinguishes_duplicates_including_light_bases() {
        for (name, _) in CHARACTER_SLUGS {
            let base = character_accent(name).unwrap();
            let v1 = accent_variant(base, 1);
            let v2 = accent_variant(base, 2);
            assert_eq!(accent_variant(base, 0), base, "{name}: 0번째는 원색");
            assert_ne!(v1, base, "{name}: 1번째 변주가 원색과 같음");
            assert_ne!(v2, base, "{name}: 2번째 변주가 원색과 같음");
            assert_ne!(v1, v2, "{name}: 1·2번째 변주가 서로 같음");
        }
    }

    /// 로스터 전원이 accent 를 가져야 한다 — 12명 수동 목록 시절 신규 67명이
    /// 무색(테두리·글로우·sm테마 폴백)이었다(2026-08-12 지시: "애들 색도 다입혀야돼").
    /// build.rs 가 header_color 누락을 빌드에서 거부하지만, 표와 이 함수의 연결이
    /// 끊기는 회귀는 여기서 잡는다.
    #[test]
    fn every_roster_member_has_an_accent() {
        for (name, slug) in CHARACTER_SLUGS {
            let a = character_accent(name)
                .unwrap_or_else(|| panic!("{name}({slug}) 의 accent 가 없다"));
            assert_eq!(a[3], 255, "{name}: 알파는 불투명");
        }
        // 수동 시절 교정값이 로스터와 같았음을 대표 표본으로 재확인 — 코드젠 이관이
        // 색을 바꾸지 않았다는 보증.
        assert_eq!(character_accent("츠유"), Some([0x85, 0xbd, 0xeb, 255]));
        assert_eq!(character_accent("아메"), Some([0xe6, 0xb8, 0x5c, 255]));
        // 로스터 밖 특례.
        assert!(character_accent("KASA").is_some());
        assert!(character_accent("없는학생").is_none());
    }
}

#[cfg(test)]
mod custom_accent_tests {
    use super::*;

    #[test]
    fn custom_accent_accepts_full_rgb_range_without_nearest_preset_quantization() {
        for (input, expected, rgb) in [
            ("#36B4a7", "#36b4a7", [54, 180, 167, 255]),
            ("123abc", "#123abc", [18, 58, 188, 255]),
            ("#000000", "#000000", [0, 0, 0, 255]),
            ("#ffffff", "#ffffff", [255, 255, 255, 255]),
        ] {
            let value = normalized_accent(input).unwrap();
            assert_eq!(value, expected);
            assert_eq!(accent_color(&value), rgb);
            let saved = serde_json::json!({"accent":value});
            let loaded: serde_json::Value = serde_json::from_str(&saved.to_string()).unwrap();
            assert_eq!(accent_color(loaded["accent"].as_str().unwrap()), rgb);
        }
        for (name, rgb) in ACCENT_PRESETS {
            assert_eq!(normalized_accent(name).as_deref(), Some(*name));
            assert_eq!(accent_color(name), *rgb);
        }
    }

    #[test]
    fn invalid_custom_accent_is_rejected_before_it_can_replace_the_saved_color() {
        for input in ["", "#12", "#gg4455", "#12345678", "rgb(1,2,3)", "없는색"] {
            assert!(normalized_accent(input).is_none(), "{input}");
        }
    }
}

#[cfg(test)]
mod settings_surface_tests {
    use super::*;

    #[test]
    fn an_unfocused_pane_recedes_in_every_theme() {
        let same = [38, 44, 52, 255];
        let gone = recede_toward(same, same);
        assert!((0..3).all(|i| gone[i] < same[i]), "창과 칸 바탕이 같아도 물러난 것이 보인다");
        assert_eq!(recede_toward(same, [90, 96, 104, 255]), [90, 96, 104, 255]);
        let light = recede_toward([255, 255, 255, 255], [250, 250, 250, 255]);
        assert!(light[0] < 240 && light[0] > 200);
    }
    use kasa_gridview::palette::{contrast_of, luminance};

    fn ratio(a: [u8; 4], b: [u8; 4]) -> f32 {
        contrast_of(luminance(a), luminance(b))
    }

    #[test]
    fn settings_plates_rise_and_keep_text_readable_in_every_builtin_palette() {
        for (key, _, palette) in THEME_PRESETS {
            let [canvas, nav, body, card] = settings_plates(palette.bg, palette.text);
            let rising = [canvas, body, nav, card].map(luminance);
            assert!(rising.windows(2).all(|pair| pair[0] < pair[1]), "{key}");
            for plate in [body, nav, card] {
                let layer = settings_layer_colors(plate, palette.text, palette.text_mute);
                assert!(ratio(palette.text, plate) >= 4.5, "{key}");
                assert!(ratio(enforce_contrast_at(palette.text_dim, plate, 4.5), plate) >= 4.49, "{key}");
                assert!(ratio(layer.text_mute, plate) >= 4.49, "{key}");
                for fill in [layer.surface, layer.surface_hover, layer.surface_active] {
                    assert_ne!(fill, plate, "{key}");
                }
            }
        }
    }

    /// 배합마다 글자가 앱 판 위에서 읽혀야 한다. 흐린 글자는 앱이 따로 끌어올리므로 바탕 위 3:1 만 본다.
    #[test]
    fn published_schemes_keep_app_text_readable() {
        for palette in [&NORD, &DRACULA, &ROSE_PINE, &EVERFOREST_DARK, &KANAGAWA, &ONE_DARK, &SOLARIZED_DARK,
            &ROSE_PINE_DAWN, &EVERFOREST_LIGHT, &GRUVBOX_LIGHT, &SOLARIZED_LIGHT, &ONE_LIGHT, &TOKYO_NIGHT_DAY] {
            let key = THEME_PRESETS.iter().find(|(_, _, p)| std::ptr::eq(*p, palette)).map_or("?", |(key, _, _)| *key);
            assert!(ratio(palette.fg, palette.bg) >= 4.4, "{key} fg {}", ratio(palette.fg, palette.bg));
            for fill in [palette.bg, palette.surface, palette.surface_colors().sidebar] {
                assert!(ratio(palette.text, fill) >= 4.5, "{key} text {}", ratio(palette.text, fill));
                assert!(ratio(palette.text_dim, fill) >= 4.5, "{key} dim {}", ratio(palette.text_dim, fill));
                assert!(ratio(palette.text_mute, fill) >= 3.0, "{key} mute {}", ratio(palette.text_mute, fill));
            }
        }
    }

    #[test]
    fn every_theme_belongs_to_exactly_one_brightness_row() {
        let light = THEME_PRESETS.iter().filter(|(_, _, p)| p.is_light()).count();
        assert!(light >= 8 && THEME_PRESETS.len() - light >= 8, "{light} / {}", THEME_PRESETS.len());
        for (key, _, palette) in THEME_PRESETS {
            if key.contains("light") || key.ends_with("-day") || key.ends_with("-dawn") { assert!(palette.is_light(), "{key}"); }
            if key.contains("dark") { assert!(!palette.is_light(), "{key}"); }
        }
    }

    #[test]
    fn nested_settings_layers_restore_the_previous_context() {
        let current = || SETTINGS_LAYER.with(|layer| layer.get()).map(|layer| layer.bg);
        assert_eq!(current(), None);
        {
            let _outer = settings_layer([40, 40, 40, 255]);
            {
                let _inner = settings_layer([240, 240, 240, 255]);
                assert_eq!(bg(), [240, 240, 240, 255]);
            }
            assert_eq!(current(), Some([40, 40, 40, 255]));
            {
                let _app = without_settings_layer();
                assert_eq!(current(), None);
            }
            assert_eq!(current(), Some([40, 40, 40, 255]));
        }
        assert_eq!(current(), None);
    }
}
