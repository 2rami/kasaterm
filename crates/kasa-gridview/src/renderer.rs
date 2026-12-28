//! 격자 렌더러 — wgpu 표면 하나에 칸 셀·커서·조합 중 글자·인라인 그림·사각형을 한 인스턴스 목록으로
//! 쌓아 그린다. 호스트(본판·카사라이트)는 그 위에 자기 크롬을 같은 목록으로 얹는다: 쌓은 순서가 곧
//! 그려지는 순서라, 나중에 쌓은 판이 먼저 쌓은 것을 덮는다.

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Context, Result};
mod ligatures;
pub use ligatures::LigatureOverlays;
use ligatures::LigatureCache;

use kasa_cells::pipeline::CellInstance;
use kasa_cells::{Atlas, AtlasEntry, GlyphKey, Pipeline, Shaper};
use kasa_screen::Cell;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::Window;

use crate::fonts::{attach_fallback_chain, default_font_path, primary_bold_font_path, primary_italic_font_path};
#[cfg(target_os = "macos")]
use crate::macos::{apply_p3_via_hal, install_root_p3_layer, patch_metal_layer_gravity, promote_metal_layer_to_root, reapply_p3};
use crate::palette::Palette;

type Scene<'a> = Box<
    dyn FnOnce(&wgpu::Device, &wgpu::Queue, &mut wgpu::CommandEncoder, &wgpu::Texture, &wgpu::TextureView, wgpu::TextureFormat) + 'a,
>;

/// 한 장에 호스트가 끼우는 패스. `under` 는 크롬 밑(그 장의 표면을 초기화한다), `between` 은 바탕과 떠 있는 층 사이, `over` 는 맨 위.
#[derive(Default)]
struct Scenes<'a> {
    under: Option<Scene<'a>>,
    between: Option<Scene<'a>>,
    over: Option<Scene<'a>>,
}

/// 호스트가 넘기는 글꼴. 엔진은 글꼴 파일을 싣지 않는다 — cargo git 의존이 LFS 를 안 풀기 때문이다.
pub struct GridFonts {
    /// 주 고정폭 글꼴 경로. 없거나 비면 플랫폼 기본(`fonts::default_font_path`).
    pub primary: Option<String>,
    /// 시스템 대체 글꼴 뒤에 붙일 내장 글꼴 바이트(Nerd 기호 등).
    pub bundled: Vec<&'static [u8]>,
}

struct BackdropTint {
    alpha: u8,
    color_weight: f32,
    white_weight: f32,
}

impl Default for BackdropTint {
    fn default() -> Self {
        Self { alpha: 255, color_weight: 1.0, white_weight: 0.0 }
    }
}

impl BackdropTint {
    fn new(transparency: u8, brightness_shift: i16) -> Self {
        let desktop = f32::from(transparency.min(100)) / 100.0;
        let brightness = f32::from(brightness_shift.clamp(-100, 100)) / 100.0;
        // Fold a white or black tint over the desktop into the base color.
        // This preserves the foreground and needs no desktop readback.
        let alpha = (1.0 - desktop * (1.0 - brightness.abs())).max(1.0 / 255.0);
        Self {
            alpha: (alpha * 255.0).round() as u8,
            color_weight: (1.0 - desktop) / alpha,
            white_weight: desktop * brightness.max(0.0) / alpha,
        }
    }

    fn color(&self, [r, g, b, _]: [u8; 4]) -> [u8; 4] {
        let tint = |c| (f32::from(c) * self.color_weight + 255.0 * self.white_weight).round() as u8;
        [tint(r), tint(g), tint(b), self.alpha]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Typography {
    pub line_height: f32,
    pub letter_spacing: f32,
    pub bold: bool,
    pub italic: bool,
}

impl Default for Typography {
    fn default() -> Self {
        Self { line_height: 1.0, letter_spacing: 0.0, bold: true, italic: true }
    }
}

impl Typography {
    fn cell_size(self, shaper: &mut Shaper, size_px: f32, scale: f32) -> (f32, f32) {
        let width = cell_w_for(shaper, size_px) + self.letter_spacing * scale;
        let height = shaper.line_height(size_px).ceil() * self.line_height;
        (width.round().max(1.0), height.round().max(1.0))
    }
}

pub struct GridRenderer {
    pub window: Arc<Window>,
    pub surface: wgpu::Surface<'static>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
    /// When set, the next `render` reads the presented frame back into a PNG at
    /// this path — permission-free self-capture for headless verification.
    pub capture_next: Option<String>,
    /// 물리픽셀 크롭 `(x, y, w, h)`. `capture_next` 와 함께 소비된다. None = 창 전체.
    /// `surface.capture` 가 pane 한 칸만 잘라 내는 데 쓴다.
    pub capture_crop: Option<(u32, u32, u32, u32)>,
    /// 저장 전 가로 상한(0 = 원본). 넘을 때만 비율을 지켜 줄인다 — 캡처를 읽는
    /// 쪽은 보통 에이전트라, 원본 해상도 그대로면 컨텍스트를 크게 태운다.
    pub capture_max_w: u32,
    pub pipeline: Pipeline,
    /// 글리프 아틀라스 하나를 격자와 호스트 글꼴(마크다운·크롬)이 함께 쓴다 — `GlyphKey::font` 로 가른다.
    pub atlas: Atlas,
    /// 격자 글꼴(font=0).
    pub shaper: Shaper,
    ligatures_enabled: bool,
    ligature_cache: Option<LigatureCache>,
    pub bind_group: wgpu::BindGroup,
    pub font_size_px: u32,
    pub cell_w: f32,
    pub cell_h: f32,
    cell_baseline: f32,
    typography: Typography,
    /// Per-frame chrome instances. Callers push via `rect()` / text draws
    /// between frames; `render()` drains.
    pub chrome: Vec<CellInstance>,
    backdrop: BackdropTint,
    backdrop_end: u32,
    backdrop_pipeline: Option<wgpu::RenderPipeline>,
    opaque_mode: wgpu::CompositeAlphaMode,
    transparent_mode: Option<wgpu::CompositeAlphaMode>,
    /// A system material sits behind the surface (macOS). The layer stays
    /// non-opaque and the frame clears to nothing, so only what chrome paints
    /// covers the material.
    material: bool,
    /// The host paints its own glass under everything: the chrome tints it like
    /// a system material, but the surface stays opaque.
    painted_glass: bool,
    /// Each pane's cell quads from the frame that last built them, by origin —
    /// see `draw_cells`.
    pane_cells: HashMap<(u32, u32), PaneCells>,
    /// Scale we cached on init. winit logical→physical conversion.
    pub scale: f32,
    /// [`begin_zoom`](Self::begin_zoom) 이 `scale` 에 곱해 둔 몫. 물리 크기에서 논리 크기를 되짚는 값
    /// (터미널 글꼴 크기)이 확대 중에도 확대 전 논리값을 내려면 이것으로 되돌려야 한다.
    pub zoom: f32,
    /// True when KASATERM_P3_ROOT installed our own root metal layer and
    /// wgpu was given that layer via `SurfaceTargetUnsafe::CoreAnimationLayer`.
    /// In this mode the legacy per-frame P3 re-apply / re-promote calls must
    /// be skipped — they target wgpu's would-be sublayer, which doesn't
    /// exist on this path, and on macOS 26 they actively undo our root install.
    pub p3_root_owned: bool,
    /// Separate pipeline for image panes — built with linear filtering so a
    /// photo scaled to a pane reads smooth, not pixelated. Has its own
    /// instance buffer so the image quads don't collide with the chrome
    /// pass's buffer in the same render pass.
    pub image_pipeline: Pipeline,
    /// Linear, clamp-to-edge sampler shared by every image bind group.
    pub image_sampler: wgpu::Sampler,
    /// Uploaded image textures keyed by pane id. Populated lazily on the
    /// first frame a given image pane is drawn.
    pub images: HashMap<String, ImageEntry>,
    /// D3D11 공유 텍스처를 들여온 것들(장 고리 한 칸에 하나) — 장마다 들여오지 않고 고리를 돌며 다시 쓴다.
    #[cfg(windows)]
    shared_images: std::collections::VecDeque<(u64, wgpu::Texture, wgpu::TextureView, wgpu::BindGroup)>,
    /// Per-frame image quads: (pane id, instance, chrome watermark). Drained
    /// in `render()` where each is drawn with that pane's texture bind group.
    ///
    /// The watermark is `chrome.len()` at queue time — how much chrome was
    /// already queued when this quad was asked for. `render` uses it to slice
    /// the chrome pass and drop the quad back into its place, so **the order
    /// you queue things in is the order they come out**. Without it images and
    /// icons live in their own passes, permanently below/above all chrome, and
    /// no panel or modal can cover them however late it is drawn.
    pub image_quads: Vec<(String, CellInstance, u32, Option<[u32; 4]>)>,
    /// Per-frame chrome icon quads: (texture key, instance, chrome watermark).
    /// Same texture path and same ordering rule as `image_quads`.
    pub icon_quads: Vec<(String, CellInstance, u32, Option<[u32; 4]>)>,
    /// 지금 유효한 클립 사각형들 — LOGICAL px `[x0, y0, x1, y1]`, 이미 교집합이
    /// 접혀 있어 `last()` 하나가 곧 현재 클립이다. 프레임마다 `clear_chrome` 이
    /// 비운다.
    ///
    /// 클로저(`with_clip(|g| …)`)가 아니라 스택인 건 호출부 사정이다. 칼럼 그리기는
    /// 렌더러를 이미 손에 쥔 자유 함수들이고 루프 안에서 `continue` 로 빠져나간다 —
    /// 클로저로 감싸면 그 `continue` 가 안 넘어간다.
    pub clip_stack: Vec<[f32; 4]>,
    /// 클립이 바뀐 지점들 — `(그 시점의 chrome.len(), 그 뒤로 유효한 클립)`.
    /// PHYSICAL px `[x, y, w, h]`(`set_scissor_rect` 가 받는 그대로), `None` 은
    /// 클립 없음. `render` 가 이걸로 chrome 패스를 세그먼트로 잘라 그린다.
    pub clip_runs: Vec<(u32, Option<[u32; 4]>)>,
    /// 떠 있는 것을 올려 둔 층. 장을 내기 직전 [`settle_layers`](Self::settle_layers)가 층 차례로 묶는다.
    layers: crate::layers::Layers,
    /// 마지막으로 묶은 장에서 떠 있는 층이 시작하는 chrome 자리. 떠 있는 것이 없으면 `None`.
    raised: Option<u32>,
    /// 셀 색을 푸는 팔레트. 호스트가 테마를 바꾸면 여기를 갈아 끼운다.
    pub palette: Palette,
    /// 실제로 실린 주 글꼴 경로 — 호스트가 같은 글꼴로 보조 shaper 를 세울 때 쓴다.
    pub font_path: String,
    /// 장마다 올리는 시간·인스턴스의 스테이징. `queue.write_buffer` 는 부를 때마다 스테이징
    /// 버퍼를 새로 만들어(Vulkan 에선 메모리 할당) 제출 뒤 버렸고, 그 만들고 버리기가 한 장의
    /// 올리기·제출 시간 대부분이었다. 매핑된 조각을 돌려 쓴다.
    belt: wgpu::util::StagingBelt,
    /// 넘긴 장이 제출된 뒤에야 조각을 되돌려 받는다 — 제출 전에 매핑을 걸면 그 제출이 막힌다.
    belt_owed: bool,
    /// 그림·아이콘 인스턴스를 한 버퍼로 모으는 자리 — 장마다 Vec 을 새로 만들지 않는다.
    image_scratch: Vec<CellInstance>,
    #[cfg(windows)]
    presenter: Option<Presenter>,
}

/// Windows: 장의 제출과 내보내기를 GUI 스레드 밖에서 한다. 3840x1600 칸 24개 리그에서 둘이 한 장에
/// 0.45~0.55ms(제출 ~0.24·내보내기 ~0.22~0.35, Vulkan·DX12 둘 다 드라이버 몫)를 GUI 스레드에서 먹었다.
/// 기록을 마친 명령과 그 장의 텍스처를 넘기고 곧바로 돌아간다. 다음 장의 텍스처를 받기 전, 표면을 다시
/// 짜기 전에는 넘긴 장이 다 내보내졌는지 기다린다 — 장 사이가 그보다 길어 보통은 기다림이 없다.
/// macOS 는 Metal 층을 장마다 손보는 길이 있어 그대로 GUI 스레드에서 낸다.
#[cfg(windows)]
struct Presenter {
    tx: std::sync::mpsc::Sender<(wgpu::CommandBuffer, wgpu::SurfaceTexture)>,
    left: Arc<(std::sync::Mutex<u32>, std::sync::Condvar)>,
}

#[cfg(windows)]
struct Done<'a>(&'a (std::sync::Mutex<u32>, std::sync::Condvar));

#[cfg(windows)]
impl Drop for Done<'_> {
    fn drop(&mut self) {
        let (n, cv) = self.0;
        *n.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        cv.notify_all();
    }
}

#[cfg(windows)]
impl Presenter {
    fn new(queue: wgpu::Queue) -> Option<Self> {
        let (tx, rx) = std::sync::mpsc::channel::<(wgpu::CommandBuffer, wgpu::SurfaceTexture)>();
        let left = Arc::new((std::sync::Mutex::new(0u32), std::sync::Condvar::new()));
        let done = left.clone();
        std::thread::Builder::new()
            .name("gpu-present".into())
            .spawn(move || {
                for (commands, frame) in rx {
                    // 제출이 패닉해도(wgpu 의 잡히지 않은 오류) 그 장은 끝난 것으로 센다 — 안 그러면 GUI
                    // 스레드가 영영 기다린다. 일꾼이 죽으면 다음 장부터는 GUI 스레드가 그 자리에서 낸다.
                    let _done = Done(&done);
                    queue.submit(Some(commands));
                    frame.present();
                }
            })
            .ok()?;
        Some(Self { tx, left })
    }

    /// 넘긴다. 일꾼이 없으면(끝났으면) 돌려준다 — 부른 쪽이 그 자리에서 낸다.
    fn hand(
        &self,
        commands: wgpu::CommandBuffer,
        frame: wgpu::SurfaceTexture,
    ) -> Result<(), (wgpu::CommandBuffer, wgpu::SurfaceTexture)> {
        *self.left.0.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        self.tx.send((commands, frame)).map_err(|e| {
            *self.left.0.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
            e.0
        })
    }

    fn settle(&self) {
        let (n, cv) = &*self.left;
        let mut left = n.lock().unwrap_or_else(|e| e.into_inner());
        while *left > 0 {
            left = cv.wait(left).unwrap_or_else(|e| e.into_inner());
        }
    }
}

/// 표면보다 먼저 넘긴 장을 다 내보낸다.
impl Drop for GridRenderer {
    fn drop(&mut self) {
        #[cfg(windows)]
        if let Some(p) = self.presenter.as_ref() {
            p.settle();
        }
    }
}

impl GridRenderer {
    /// 창에 wgpu 표면을 세우고 주 글꼴로 격자를 잰다. `fonts.primary` 가 없으면 플랫폼 기본 고정폭
    /// 글꼴을 찾고, `fonts.bundled` 는 시스템 대체 글꼴 뒤에 마지막 그물로 붙는다.
    pub fn new(window: Arc<Window>, font_size_logical: f32, fonts: GridFonts) -> Result<Self> {
        Self::new_with_composition(window, font_size_logical, fonts, false)
    }

    pub fn new_with_composition(
        window: Arc<Window>, font_size_logical: f32, fonts: GridFonts, composition: bool,
    ) -> Result<Self> {
        let scale = window.scale_factor() as f32;
        let font_size_px = (font_size_logical * scale).round() as u32;
        let size = window.inner_size();
        let instance = if cfg!(windows) && composition {
            // The default HWND swapchain ignores pixel alpha. Only the opt-in
            // path needs DirectComposition and its DX12 swapchain.
            let mut descriptor = wgpu::InstanceDescriptor::default();
            descriptor.backends = wgpu::Backends::DX12;
            descriptor.backend_options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
            wgpu::Instance::new(&descriptor)
        } else {
            wgpu::Instance::default()
        };
        // P3 color reproduction is the DEFAULT path. Despite ghostty's
        // `+show-config --default` advertising `window-colorspace = srgb`,
        // empirical measurement against ghostty's actual output shows it
        // applies the sRGB→Display P3 matrix in practice (e.g. emitting
        // sRGB byte (202,58,50) makes Digital Color Meter read (186,70,58)
        // on the same display, which matches the matrix-converted value).
        // To match ghostty byte-for-byte we have to run the same matrix.
        // Set `KASATERM_P3_ROOT=0` to fall back to the legacy
        // RawHandle/sublayer path (byte passthrough — useful only when
        // comparing against a non-P3 reference).
        #[cfg(target_os = "macos")]
        let p3_root = std::env::var("KASATERM_P3_ROOT")
            .ok()
            .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true);
        #[cfg(not(target_os = "macos"))]
        let p3_root = false;
        let surface = if p3_root {
            #[cfg(target_os = "macos")]
            unsafe {
                let layer_ptr = install_root_p3_layer(&window, scale)
                    .context("install_root_p3_layer failed")?;
                let target = wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(layer_ptr);
                instance.create_surface_unsafe(target)?
            }
            #[cfg(not(target_os = "macos"))]
            unreachable!()
        } else {
            let surface_target = wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: window.display_handle()?.as_raw(),
                raw_window_handle: window.window_handle()?.as_raw(),
            };
            unsafe { instance.create_surface_unsafe(surface_target)? }
        };
        // Live-resize would otherwise show the layer's stale pixels stretched
        // into the new bounds until our next frame lands. Pinning the layer's
        // contentsGravity to top-left keeps content anchored — same trick
        // ghostty uses (see feedback_kasaterm_rendering_pipeline).
        #[cfg(target_os = "macos")]
        unsafe {
            patch_metal_layer_gravity(&window);
            if !p3_root {
                // Legacy path: promote wgpu's observer CAMetalLayer to root
                // (try 5 — recorded as ineffective on macOS 26 because the
                // observer reattaches its own layer as a child). Kept for
                // the default `RawHandle` branch only.
                promote_metal_layer_to_root(&window, &surface);
            } else {
                eprintln!("[gpu] P3 root layer path active (KASATERM_P3_ROOT)");
            }
        }
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .context("no compatible wgpu adapter")?;
        let info = adapter.get_info();
        eprintln!(
            "[gpu] backend={:?} device={:?} type={:?}",
            info.backend, info.name, info.device_type
        );
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("kasaterm gpu device"),
            // 화면 칸이 디코더의 D3D11 텍스처를 복사 없이 들여온다(Windows·Vulkan). 없는 기기는 CPU 로 올린다.
            required_features: adapter.features() & wgpu::Features::VULKAN_EXTERNAL_MEMORY_WIN32,
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::default(),
            experimental_features: wgpu::ExperimentalFeatures::default(),
            trace: wgpu::Trace::Off,
        }))?;
        let caps = surface.get_capabilities(&adapter);
        let transparent_mode = match info.backend {
            // Metal HAL calls this PostMultiplied but only toggles
            // CAMetalLayer.opaque. Core Animation consumes premultiplied RGB.
            wgpu::Backend::Metal => Some(wgpu::CompositeAlphaMode::PostMultiplied),
            wgpu::Backend::Dx12 if composition => Some(wgpu::CompositeAlphaMode::PreMultiplied),
            _ => None,
        }
        .filter(|mode| caps.alpha_modes.contains(mode));
        let opaque_mode = if cfg!(windows) && composition {
            transparent_mode.context("DirectComposition does not support premultiplied alpha")?
        } else {
            caps.alpha_modes[0]
        };
        // Pick a NON-sRGB (linear-storage) framebuffer and feed it
        // already-sRGB-encoded colours directly. Why not an sRGB
        // target? Alpha blending. An sRGB target makes the hardware
        // blend glyph coverage in *linear* space, which lightens
        // anti-aliased edges and makes body text read thin/grey. A
        // plain Unorm target blends in gamma (sRGB) space — the same
        // gamma-incorrect-but-bolder blend sugarloaf / Terminal.app
        // use — so text matches. We hand it sRGB bytes and clear with
        // sRGB bytes, so the stored values are correct on screen too.
        // Non-sRGB Unorm + raw sRGB bytes + CAMetalLayer P3 tag = the
        // simplest path to "punchier" colours. The bytes the GPU stores
        // get reinterpreted as P3-encoded at scan-out → sRGB pure red
        // (byte 255) displays at P3 pure red chromaticity, which is the
        // wider-gamut "look". Switching to an sRGB-tagged framebuffer +
        // shader decode introduced round-trip precision loss that
        // visibly dimmed Claude Code's saturated bgs.
        // CAMetalLayer.colorspace = P3 is honored more reliably by macOS
        // when the surface pixel format has wider precision than plain
        // 8-bit Unorm. Try in order:
        //   1. Rgba16Float (HDR-capable, P3 always honored)
        //   2. Bgra8Unorm (legacy, works in sugarloaf but flaky on
        //      macOS 26 sublayer setups)
        // Env override KASATERM_PIXEL_FORMAT for diagnostics.
        let prefer = std::env::var("KASATERM_PIXEL_FORMAT").unwrap_or_default();
        let format = if prefer == "float" {
            caps.formats
                .iter()
                .copied()
                .find(|f| matches!(f, wgpu::TextureFormat::Rgba16Float))
                .unwrap_or(wgpu::TextureFormat::Bgra8Unorm)
        } else if prefer == "srgb" {
            caps.formats
                .iter()
                .copied()
                .find(|f| f.is_srgb())
                .unwrap_or_else(|| caps.formats[0].add_srgb_suffix())
        } else {
            caps.formats
                .iter()
                .copied()
                .find(|f| !f.is_srgb())
                .unwrap_or_else(|| caps.formats[0].remove_srgb_suffix())
        };
        eprintln!("[gpu] surface format = {:?} srgb={}", format, format.is_srgb());
        let config = wgpu::SurfaceConfiguration {
            // COPY_SRC lets us read the presented frame back into a buffer for
            // headless self-capture (no screen-recording permission needed).
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            // Fifo (vsync) queues 2-3 frames, adding 33-50ms of
            // input-to-screen latency — typing felt laggy vs Ghostty /
            // iTerm. AutoNoVsync picks the lowest-latency mode the
            // surface supports (Immediate or Mailbox), falling back to
            // Fifo only if neither exists. Tearing is irrelevant for a
            // text grid, and the damage gate already bounds how often we
            // actually present.
            present_mode: wgpu::PresentMode::AutoNoVsync,
            alpha_mode: opaque_mode,
            view_formats: vec![],
            // 2 = 드로어블 3장(wgpu-hal metal 은 값+1 을 maximumDrawableCount 로
            // 건다). 1(드로어블 2장)이던 때는 앞 장을 컴포지터가 놓아 줄 때까지
            // `get_current_texture` 가 GUI 스레드를 세워, 스크롤 중 그 스레드의
            // 36~50%가 그 기다림이었다. 격리 release 리그(방 8·칸 16·claude 10)
            // A/B 4회: 스크롤 ~78→~100fps, 키→화면 p50 12.5→9.0ms·p95 27.7→17.0ms
            // (2026-10-06). Immediate 라 장이 늘어도 vsync 큐가 생기지 않는다.
            desired_maximum_frame_latency: 2,
        };
        eprintln!(
            "[gpu] present_modes={:?} chosen={:?} frame_latency={}",
            caps.present_modes, config.present_mode, config.desired_maximum_frame_latency
        );
        surface.configure(&device, &config);

        // Phase 2a font path: macOS Menlo for now, mirrors the
        // grid_bw example. The real fallback chain (D2Coding →
        // Nerd Font → Segoe UI Symbol) reattaches in Phase 2c when
        // chrome text comes back.
        let font_path = fonts.primary.filter(|p| !p.is_empty()).unwrap_or_else(default_font_path);
        let (font_path, mut shaper) = match Shaper::from_path(&font_path, 0) {
            Ok(shaper) => (font_path, shaper),
            Err(_) => {
                let path = default_font_path();
                let shaper = Shaper::from_path(&path, 0).context("load platform terminal font")?;
                (path, shaper)
            }
        };
        eprintln!("[font] primary={font_path}");
        // Register a bold variant of the primary face. swash uses this when
        // a cell's BOLD flag is set; no variant → renderer can fall back to
        // double-draw synthesised bold (handled in draw_cells).
        if let Some((bold_path, bold_idx)) = primary_bold_font_path(&font_path) {
            shaper.set_bold_face_path(0, &bold_path, bold_idx);
        }
        // Real italic file (JetBrains Mono Italic etc). Without one, the
        // shaper synthesises italic via a 10° skew transform — works but
        // designed italic reads much cleaner. Same trick for the bold-
        // italic combo (renderer adds dilation on top of italic glyphs).
        if let Some((italic_path, italic_idx)) = primary_italic_font_path() {
            shaper.set_italic_face_path(0, &italic_path, italic_idx);
        }
        attach_fallback_chain(&mut shaper, &fonts.bundled);
        let typography = Typography::default();
        let (cell_w, cell_h) = typography.cell_size(&mut shaper, font_size_px as f32, scale);
        let mut atlas = Atlas::new(&device, &queue, ATLAS_SIZE);
        // Supersample glyphs on sub-Retina displays (scale < 2): at 100% DPI
        // the logical pixel size (e.g. 13px) is too small to resolve a crisp
        // coverage mask, so bake at 2x and let the Linear sampler downsample
        // — Retina-class sharpness without changing layout. Retina (scale>=2)
        // already has the pixels, so keep it 1:1.
        atlas.set_oversample(oversample_for(scale));
        for code in 0x20u32..0x7Fu32 {
            if let Some(ch) = char::from_u32(code) {
                let key = GlyphKey {
                    ch,
                    bold: false,
                    italic: false,
                    size_px: font_size_px,
                    font: 0,
                };
                let _ = atlas.get_or_bake(&device, &queue, &mut shaper, key);
            }
        }
        // filterable=true: the glyph atlas now uses a Linear sampler so the
        // supersampled glyphs downsample smoothly (see Atlas::set_oversample).
        let pipeline = Pipeline::with_filtering(&device, format, 32_768, true);
        let init_dims = [config.width as f32, config.height as f32];
        let (init_gamma, init_contrast, init_sat) = text_render_knobs();
        pipeline.write_uniforms_full(
            &queue,
            init_dims,
            init_gamma,
            init_contrast,
            init_sat,
            p3_root,
            0.0,
        );
        let bind_group = pipeline.make_bind_group(&device, atlas.view(), atlas.sampler());

        // Image pass: own buffer (a few quads), linear filtering for smooth
        // scaling. Shares the same screen-size uniform projection.
        let image_pipeline = Pipeline::with_filtering(&device, format, 64, true);
        image_pipeline.write_uniforms_full(
            &queue,
            init_dims,
            init_gamma,
            init_contrast,
            init_sat,
            p3_root,
            0.0,
        );
        let image_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("kasaterm image sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let device_for_belt = device.clone();
        #[cfg(windows)]
        let queue_for_presenter = queue.clone();
        Ok(Self {
            window,
            surface,
            device,
            queue,
            capture_next: None,
            capture_crop: None,
            capture_max_w: 0,
            config,
            pipeline,
            atlas,
            shaper,
            ligatures_enabled: false,
            ligature_cache: None,
            bind_group,
            font_size_px,
            cell_w: cell_w / scale,
            cell_h: cell_h / scale,
            cell_baseline: cell_h * 0.78 / scale,
            typography,
            chrome: Vec::with_capacity(1024),
            backdrop: BackdropTint::default(),
            backdrop_end: 0,
            backdrop_pipeline: None,
            opaque_mode,
            transparent_mode,
            material: false,
            painted_glass: false,
            pane_cells: HashMap::new(),
            scale,
            zoom: 1.0,
            p3_root_owned: p3_root,
            image_pipeline,
            image_sampler,
            images: HashMap::new(),
            #[cfg(windows)]
            shared_images: std::collections::VecDeque::new(),
            image_quads: Vec::new(),
            icon_quads: Vec::new(),
            clip_stack: Vec::new(),
            clip_runs: Vec::new(),
            layers: Default::default(),
            raised: None,
            palette: Palette::default(),
            font_path,
            belt: wgpu::util::StagingBelt::new(device_for_belt, 1 << 20),
            belt_owed: false,
            image_scratch: Vec::new(),
            #[cfg(windows)]
            presenter: Presenter::new(queue_for_presenter),
        })
    }

    /// 넘긴 장이 다 내보내질 때까지 기다린다 — 표면에서 텍스처를 새로 받거나 표면을 다시 짜기 전에.
    /// 그 장이 제출된 뒤이므로 스테이징 조각도 여기서 되돌려 받는다.
    pub fn settle_present(&mut self) {
        #[cfg(windows)]
        if let Some(p) = self.presenter.as_ref() {
            p.settle();
        }
        if std::mem::take(&mut self.belt_owed) {
            self.belt.recall();
        }
    }

    /// 이번 장에 쌓은 그리기를 비운다. 호스트가 장마다 맨 앞에서 부른다.
    pub fn clear_chrome(&mut self) {
        self.chrome.clear();
        self.backdrop_end = 0;
        self.image_quads.clear();
        self.icon_quads.clear();
        self.clip_stack.clear();
        self.clip_runs.clear();
        self.layers.clear();
    }

    /// 이 뒤로 넣는 그리기를 `z` 층에 둔다. 값이 클수록 위고, 층을 안 연 그리기는 0 이다.
    /// 그리는 자리가 프레임 중간이어도 0 층의 모든 것(칸 머리·커서·칼럼) 위에 뜬다. 클립은 그대로 따른다.
    pub fn begin_layer(&mut self, z: u8) {
        let at = self.layer_mark();
        self.layers.begin(z, at);
    }

    pub fn end_layer(&mut self) {
        let at = self.layer_mark();
        self.layers.end(at);
    }

    /// 지금 열린 층.
    pub fn layer(&self) -> u8 {
        self.layers.current()
    }

    fn layer_mark(&self) -> crate::layers::Mark {
        crate::layers::Mark {
            at: self.chrome.len() as u32,
            images: self.image_quads.len() as u32,
            icons: self.icon_quads.len() as u32,
            z: 0,
        }
    }

    /// 이번 장의 그리기를 층 차례로 묶는다. 묶은 뒤에는 표를 비워 같은 장을 다시 내도 한 번만 묶인다.
    fn settle_layers(&mut self) {
        self.raised = None;
        let marks = self.layers.take();
        if marks.is_empty() {
            return;
        }
        let mut image_wm: Vec<u32> = self.image_quads.iter().map(|q| q.2).collect();
        let mut icon_wm: Vec<u32> = self.icon_quads.iter().map(|q| q.2).collect();
        let seam = CellInstance { uv_min: Atlas::SOLID_UV, uv_max: Atlas::SOLID_UV, ..Default::default() };
        self.raised = crate::layers::settle(
            self.backdrop_end as usize,
            &marks,
            &mut self.chrome,
            seam,
            &mut image_wm,
            &mut icon_wm,
            &mut self.clip_runs,
        );
        if self.raised.is_some() {
            self.image_quads.iter_mut().zip(image_wm).for_each(|(q, wm)| q.2 = wm);
            self.icon_quads.iter_mut().zip(icon_wm).for_each(|(q, wm)| q.2 = wm);
        }
    }

    /// Logical-pixel solid rect (sugarloaf.rect drop-in). Caller
    /// passes the same logical coordinates main.rs has been using;
    /// we promote to physical pixels here to stay consistent with
    /// Resize the cell grid to a new logical font size (Cmd+= zoom).
    /// Atlas glyphs are keyed by size internally, so a re-bake happens
    /// lazily on the next draw — we just refresh the cached cell
    /// metrics so chrome/layout code sees the new geometry on the
    /// very next frame. Returns the new (cell_w, cell_h) in logical px.
    /// Update the effective render scale (DPI × ui_zoom). All chrome/cell
    /// draws multiply logical coords by `self.scale`, so changing it here and
    /// re-running `set_font_size` rescales the whole UI. Caller reflows layout.
    ///
    /// The atlas has to follow. Its supersampling factor is chosen from the
    /// scale, so leaving it stale after a monitor move bakes 1x-resolution
    /// coverage masks for a 1x display — the "글씨 깨짐" on the external
    /// monitor. And every cached entry is keyed by a `size_px` derived from
    /// the old scale, so without a repack the dead set just sits there until
    /// the texture is full.
    pub fn set_scale(&mut self, scale: f32) {
        let scale = scale.max(0.1);
        if (scale - self.scale).abs() < f32::EPSILON {
            return;
        }
        self.scale = scale;
        // set_oversample only requests a reset when the factor actually
        // changes (Retina↔Retina moves keep it), so ask explicitly — the
        // size_px keys are stale either way.
        self.atlas.set_oversample(oversample_for(scale));
        self.atlas.request_reset();
    }

    /// 이 뒤로 그리는 것을 `z` 배로 키운다 — 칸 하나만 확대(⌘⇧+)한 대화·명령 묶음 보기처럼 격자가 아닌
    /// 그림을 그 칸만 키울 때. 논리 좌표가 `z` 배 커지므로 그리는 쪽은 자기 상자를 `z` 로 나눠 넘기고,
    /// 돌려받은 히트렉트는 `z` 를 곱해 되돌린다. 글리프는 키운 크기로 새로 굽는다(아틀라스는 크기별
    /// 열쇠라 비울 일이 없다 — `set_scale` 과 달리). 서 있는 클립은 같은 좌표계로 옮겨 둔다.
    /// 반드시 [`end_zoom`](Self::end_zoom) 과 같은 `z` 로 짝을 맞춘다.
    pub fn begin_zoom(&mut self, z: f32) {
        self.scale *= z;
        self.zoom *= z;
        for c in &mut self.clip_stack {
            c.iter_mut().for_each(|v| *v /= z);
        }
    }

    pub fn end_zoom(&mut self, z: f32) {
        self.scale /= z;
        self.zoom /= z;
        for c in &mut self.clip_stack {
            c.iter_mut().for_each(|v| *v *= z);
        }
    }

    /// Current effective render scale the GPU side is drawing with. Used by
    /// the render loop to detect drift from the window's `effective_scale()`
    /// (a missed DPI change) and self-heal before painting a compressed frame.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Repack the glyph atlas if it asked to be repacked — because a bake
    /// found no room, or because a DPI / font-size change invalidated every
    /// cached size. **Frame boundary only**: quads already queued this frame
    /// hold UVs into the current packing, and a repack would leave them
    /// pointing at whatever lands in those texels next.
    ///
    /// Missing glyphs re-bake on the paint that follows, so a full atlas
    /// costs one frame with some blank cells instead of blanking those
    /// characters for the rest of the session.
    pub fn maintain_atlas(&mut self) {
        let before = self.atlas.len();
        if self.atlas.begin_frame() {
            eprintln!("[gpu] atlas repacked ({before} glyphs dropped, scale={})", self.scale);
        }
    }

    /// True when the frame just painted left blank cells the next one can
    /// fill. The caller must schedule that frame — nothing else will.
    pub fn atlas_needs_another_frame(&self) -> bool {
        self.atlas.needs_another_frame()
    }

    /// Unconditional repack — the manual "화면 새로고침" escape hatch for
    /// state we failed to invalidate on our own.
    pub fn force_atlas_reset(&mut self) {
        self.atlas.request_reset();
    }

    pub fn set_typography(&mut self, typography: Typography) {
        if self.typography != typography {
            self.typography = typography;
            if let Some(cache) = self.ligature_cache.as_mut() {
                cache.style = (typography.bold, typography.italic);
            }
            self.pane_cells.clear();
        }
    }

    pub fn replace_shaper(&mut self, shaper: Shaper) {
        self.shaper = shaper;
        self.refresh_ligature_cache();
        self.pane_cells.clear();
        self.atlas.request_reset();
    }

    pub fn set_font_size(&mut self, font_size_logical: f32) -> (f32, f32) {
        let new_px = (font_size_logical * self.scale).round().max(8.0) as u32;
        // Only on a real change: this is called on every DPI event and every
        // reflow, usually with the value it already has, and an unconditional
        // repack would throw the atlas away several times per second.
        if new_px != self.font_size_px {
            self.atlas.request_reset();
        }
        self.font_size_px = new_px;
        let (cell_w_px, cell_h_px) = self.typography.cell_size(&mut self.shaper, new_px as f32, self.scale);
        let natural_h = self.shaper.line_height(new_px as f32).ceil();
        self.cell_baseline = (natural_h * 0.78 + (cell_h_px - natural_h) * 0.5) / self.scale;
        self.cell_w = cell_w_px / self.scale;
        self.cell_h = cell_h_px / self.scale;
        eprintln!(
            "[gpu] font resized → size_px={} cell={}x{} (logical {}x{})",
            new_px, cell_w_px as u32, cell_h_px as u32, self.cell_w, self.cell_h
        );
        (self.cell_w, self.cell_h)
    }

    /// Logical-pixel solid rect (sugarloaf.rect drop-in). Caller
    /// passes the same u8 RGBA they would have handed sugarloaf —
    /// we sRGB-decode here so the framebuffer's sRGB encode round-
    /// trips back to the same on-screen bytes.
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, rgba_u8: [u8; 4]) {
        let s = self.scale;
        self.chrome.push(CellInstance {
            cell_px: [x * s, y * s, w * s, h * s],
            uv_min: Atlas::SOLID_UV,
            uv_max: Atlas::SOLID_UV,
            fg_rgba: srgb_rgba_to_linear(rgba_u8),
            ..Default::default()
        });
    }

    /// Queue backdrops before any foreground, image or clip.
    pub fn backdrop_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [u8; 4]) {
        self.backdrop_round_rect((x, y, w, h), 0.0, color);
    }

    pub fn backdrop_round_rect(&mut self, rect: (f32, f32, f32, f32), radius: f32, color: [u8; 4]) {
        let transparent = self.backdrop_pipeline.is_some();
        let color = if transparent {
            let [r, g, b, a] = self.backdrop.color(color);
            let premultiply = |c| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
            [premultiply(r), premultiply(g), premultiply(b), 255]
        } else {
            color
        };
        if let Some(shape) = self.rounded_instance(rect, radius, 0.0, color) {
            if transparent {
                debug_assert_eq!(self.backdrop_end as usize, self.chrome.len());
                debug_assert!(self.clip_stack.is_empty() && self.image_quads.is_empty() && self.icon_quads.is_empty());
            }
            let pieces = shape.cut(&mut self.chrome);
            if transparent {
                self.backdrop_end += pieces as u32;
            }
        }
    }

    /// Whether queued backdrops let the desktop show through.
    pub fn backdrop_clear(&self) -> bool {
        self.backdrop_pipeline.is_some()
    }

    pub fn supports_window_alpha(&self) -> bool {
        self.transparent_mode.is_some()
    }

    pub fn set_backdrop_tint(&mut self, transparency: u8, brightness_shift: i16) {
        let Some(transparent_mode) = self.transparent_mode else { return };
        let mode = if transparency == 0 && !self.material { self.opaque_mode } else { transparent_mode };
        self.set_alpha_mode(mode);
        self.backdrop = BackdropTint::new(transparency, brightness_shift);
        if transparency == 0 {
            self.backdrop_pipeline = None;
            self.backdrop_end = 0;
        } else if self.backdrop_pipeline.is_none() {
            self.backdrop_pipeline = Some(self.pipeline.backdrop_pipeline(&self.device, self.config.format));
        }
    }

    fn set_alpha_mode(&mut self, mode: wgpu::CompositeAlphaMode) {
        if self.config.alpha_mode != mode {
            self.settle_present();
            self.config.alpha_mode = mode;
            self.surface.configure(&self.device, &self.config);
        }
    }

    /// Whether a system material is behind the surface. Returns false when the
    /// surface can't carry alpha, so the caller keeps its opaque chrome.
    pub fn set_window_material(&mut self, on: bool) -> bool {
        let Some(transparent_mode) = self.transparent_mode else { return false };
        self.material = on;
        let mode = if on || self.backdrop_pipeline.is_some() { transparent_mode } else { self.opaque_mode };
        self.set_alpha_mode(mode);
        true
    }

    /// Whether the chrome sits on glass, from the system or painted by the host.
    pub fn window_material(&self) -> bool {
        self.material || self.painted_glass
    }

    pub fn set_painted_glass(&mut self, on: bool) {
        self.painted_glass = on;
    }

    /// Paints one part of an uploaded image under the whole surface. Call it
    /// before anything else in the frame.
    pub fn paint_ground(&mut self, id: &str, (uv_min, uv_max): ([f32; 2], [f32; 2])) {
        if !self.images.contains_key(id) {
            return;
        }
        debug_assert!(self.chrome.is_empty());
        self.image_quads.push((
            id.to_string(),
            CellInstance {
                cell_px: [0.0, 0.0, self.config.width as f32, self.config.height as f32],
                uv_min,
                uv_max,
                fg_rgba: [1.0, 1.0, 1.0, 1.0],
                flags: CellInstance::FLAG_COLOR,
                ..Default::default()
            },
            0,
            None,
        ));
    }

    pub fn forget_image(&mut self, id: &str) {
        self.images.remove(id);
    }

    pub fn color_picker(&mut self, rect: (f32, f32, f32, f32), hue: f32, hue_strip: bool, radius: f32) {
        let (x, y, w, h) = rect;
        if w <= 0.0 || h <= 0.0 { return; }
        let s = self.scale;
        self.chrome.push(CellInstance {
            cell_px: [x * s, y * s, w * s, h * s],
            uv_min: [0.0, 0.0], uv_max: [1.0, 1.0],
            fg_rgba: [hue.rem_euclid(360.0) / 360.0, 0.0, 0.0, 1.0],
            flags: CellInstance::FLAG_COLOR_PICKER
                | (CellInstance::rounded_rect_flags(radius * s, 0.0) & !255)
                | if hue_strip { CellInstance::FLAG_PICKER_HUE } else { 0 },
            ..Default::default()
        });
    }

    // One analytic shape avoids rounded-quad seams at fractional UI scales and
    // keeps geometry cost independent of the corner radius and display scale.
    /// 격자 글꼴(font=0)로 그린 글 한 줄 — 크롬 글꼴이 따로 없는 호스트(보기 앱)의 단추·상태 글. 그린 폭(LOGICAL px)을 돌려준다.
    pub fn draw_label(&mut self, x: f32, y: f32, text: &str, size: f32, rgba_u8: [u8; 4]) -> f32 {
        self.label(Some((x, y, rgba_u8)), text, size)
    }

    /// [`draw_label`](Self::draw_label) 이 그릴 폭(LOGICAL px).
    pub fn measure_label(&mut self, text: &str, size: f32) -> f32 {
        self.label(None, text, size)
    }

    fn label(&mut self, at: Option<(f32, f32, [u8; 4])>, text: &str, size: f32) -> f32 {
        let s = self.scale;
        let size_px = (size * s).round().max(1.0) as u32;
        let space = self.shaper.cell_advance(size_px as f32);
        let origin = at.map_or(0.0, |(x, _, _)| x * s);
        let baseline = at.map_or(0.0, |(_, y, _)| y * s + size_px as f32 * 0.78);
        let fg = at.map(|(_, _, c)| srgb_rgba_to_linear(c));
        let mut pen = origin;
        for ch in text.chars() {
            if ch == ' ' {
                pen += space;
                continue;
            }
            let key = GlyphKey { ch, bold: false, italic: false, size_px, font: 0 };
            let Some(entry) = self.atlas.get_or_bake(&self.device, &self.queue, &mut self.shaper, key) else { continue };
            if let Some(fg_rgba) = fg.filter(|_| entry.px_w > 0 && entry.px_h > 0) {
                self.chrome.push(CellInstance {
                    cell_px: [pen + entry.bearing_x as f32, baseline - entry.bearing_y as f32, entry.px_w as f32, entry.px_h as f32],
                    uv_min: entry.uv_min,
                    uv_max: entry.uv_max,
                    fg_rgba,
                    ..Default::default()
                });
            }
            pen += pen_step(ch, entry.advance, size_px as f32);
        }
        (pen - origin) / s
    }

    pub fn round_rect_fill(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, col: [u8; 4]) {
        self.rounded_shape((x, y, w, h), r, 0.0, col);
    }

    pub fn round_rect_stroke(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, t: f32, col: [u8; 4]) {
        if t > 0.0 { self.rounded_shape((x, y, w, h), r, t, col); }
    }

    fn rounded_shape(&mut self, rect: (f32, f32, f32, f32), r: f32, t: f32, color: [u8; 4]) {
        if let Some(shape) = self.rounded_instance(rect, r, t, color) { shape.cut(&mut self.chrome); }
    }

    fn rounded_instance(&self, rect: (f32, f32, f32, f32), r: f32, t: f32, color: [u8; 4]) -> Option<CellInstance> {
        let (x, y, w, h) = rect;
        if w <= 0.0 || h <= 0.0 { return None; }
        let scale = self.scale;
        Some(CellInstance {
            cell_px: [x * scale, y * scale, w * scale, h * scale],
            uv_min: [-1.0, -1.0], uv_max: [1.0, 1.0],
            fg_rgba: srgb_rgba_to_linear(color),
            flags: CellInstance::rounded_rect_flags(r.min(w / 2.0).min(h / 2.0) * scale,
                t.min(w / 2.0).min(h / 2.0) * scale),
            ..Default::default()
        })
    }

    /// 뒤에 깔 판의 자리. 판 크기는 그 위에 올릴 것을 다 그린 뒤에야 알 수 있어 빈 인스턴스로 자리만
    /// 잡고 [`fill_reserved`](Self::fill_reserved) 로 채운다. 중간에 끼워 넣지 않고 덮어써서 클립 경계와
    /// 아이콘·그림 워터마크가 그대로 맞고, 클립은 자리를 잡을 때의 것을 따른다. 채우지 않으면 아무것도 안 그린다.
    /// 판은 조각으로 나뉘어 들어가므로(`CellInstance::cut`) 가장 많은 조각 수만큼 잡는다 — 남는 칸은 크기 0 이다.
    pub fn reserve_chrome(&mut self) -> usize {
        let slot = self.chrome.len();
        self.chrome.resize(slot + CellInstance::CUT_MAX_PIECES, CellInstance::default());
        slot
    }

    pub fn fill_reserved(&mut self, slot: usize, rect: (f32, f32, f32, f32), r: f32, color: [u8; 4]) {
        let Some(shape) = self.rounded_instance(rect, r, 0.0, color) else { return };
        let mut pieces = Vec::with_capacity(CellInstance::CUT_MAX_PIECES);
        shape.cut(&mut pieces);
        if let Some(reserved) = self.chrome.get_mut(slot..slot + CellInstance::CUT_MAX_PIECES) {
            reserved[..pieces.len()].copy_from_slice(&pieces);
        }
    }

    /// Draw the IME preedit (composing Hangul) the SAME way the cell
    /// grid draws committed text. Chrome uses the font size for its
    /// baseline, while the grid includes the configured leading. Since the line
    /// height is taller than the font size the composing syllable
    /// floated above the row ("조합 중 글자가 올라간다"). It also walked
    /// the pen by glyph advance, which drifts wide chars. Here we pin to
    /// the cell grid: cell-grid baseline + per-glyph 2-cell fit, exactly
    /// like draw_cells, mirroring the sugarloaf fix that routes preedit
    /// through render_row. `origin` is logical px (top-left of the
    /// anchor cell); colors are the accent (text + underline).
    pub fn draw_preedit(
        &mut self,
        origin_x: f32,
        origin_y: f32,
        text: &str,
        accent: [u8; 4],
        font_scale: f32,
    ) {
        let cell_w_px = self.cell_w * self.scale * font_scale;
        let cell_h_px = self.cell_h * self.scale * font_scale;
        // Glyph atlas size follows the pane zoom too — same rounding as
        // draw_cells so the composing syllable matches committed text.
        let size_px = ((self.font_size_px as f32 * font_scale).round() as u32).max(8);
        let ox = origin_x * self.scale;
        let oy = origin_y * self.scale;
        // Cell span: wide (CJK/Hangul) chars take two columns.
        let span_cells: u32 = text
            .chars()
            .map(|c| if is_wide_char(c) { 2 } else { 1 })
            .sum();
        let span_px = span_cells.max(1) as f32 * cell_w_px;
        // Opaque background so the composing glyph isn't muddied by the
        // grid cells underneath, plus an accent underline.
        self.chrome.push(CellInstance {
            cell_px: [ox, oy, span_px, cell_h_px],
            uv_min: Atlas::SOLID_UV,
            uv_max: Atlas::SOLID_UV,
            fg_rgba: srgb_rgba_to_linear(self.palette.bg),
            ..Default::default()
        });
        let acc = srgb_rgba_to_linear(accent);
        self.chrome.push(CellInstance {
            cell_px: [ox, oy + cell_h_px - 2.0 * self.scale, span_px, 2.0 * self.scale],
            uv_min: Atlas::SOLID_UV,
            uv_max: Atlas::SOLID_UV,
            fg_rgba: acc,
            ..Default::default()
        });
        // Glyphs — identical placement math to draw_cells.
        let baseline_y = oy + self.cell_baseline * self.scale * font_scale;
        let mut col = 0u32;
        for ch in text.chars() {
            let wide = is_wide_char(ch);
            if ch != ' ' {
                let key = GlyphKey {
                    ch,
                    bold: false,
                    italic: false,
                    size_px,
                    font: 0,
                };
                if let Some(entry) = self.atlas.get_or_bake(
                    &self.device,
                    &self.queue,
                    &mut self.shaper,
                    key,
                ) {
                    let cell_x = ox + col as f32 * cell_w_px;
                    if wide {
                        let span_w = cell_w_px * 2.0;
                        let gw0 = entry.px_w as f32;
                        let scale_fit = if gw0 > span_w { span_w / gw0 } else { 1.0 };
                        let gw = gw0 * scale_fit;
                        let gh = entry.px_h as f32 * scale_fit;
                        let x = cell_x + (span_w - gw) * 0.5;
                        let y = baseline_y - entry.bearing_y as f32 * scale_fit;
                        self.chrome.push(CellInstance {
                            cell_px: [x, y, gw, gh],
                            uv_min: entry.uv_min,
                            uv_max: entry.uv_max,
                            fg_rgba: acc,
                            ..Default::default()
                        });
                    } else {
                        self.chrome.push(CellInstance {
                            // preedit / ghost text is drawn standalone, with no
                            // row to look sideways into — no room to lend.
                            cell_px: fit_cell_glyph(
                                &entry, cell_x, baseline_y, cell_w_px, 0.0, 0.0,
                            ),
                            uv_min: entry.uv_min,
                            uv_max: entry.uv_max,
                            fg_rgba: acc,
                            ..Default::default()
                        });
                    }
                }
            }
            col += if wide { 2 } else { 1 };
        }
    }

    /// Draw inline-autosuggestion ghost text. Same cell-grid placement
    /// math as `draw_preedit` / `draw_cells`, but with NO background fill
    /// or underline and a dim foreground, so it reads as a hint sitting
    /// behind where the user would type. `max_cells` clips it to the
    /// remaining columns on the row (no wrapping). `origin` is logical px
    /// at the top-left of the first ghost cell.
    pub fn draw_ghost(
        &mut self,
        origin_x: f32,
        origin_y: f32,
        text: &str,
        max_cells: u32,
        font_scale: f32,
    ) {
        let cell_w_px = self.cell_w * self.scale * font_scale;
        let size_px = ((self.font_size_px as f32 * font_scale).round() as u32).max(8);
        let ox = origin_x * self.scale;
        let oy = origin_y * self.scale;
        let fg = srgb_rgba_to_linear(crate::palette::GHOST_FG);
        let baseline_y = oy + self.cell_baseline * self.scale * font_scale;
        let mut col = 0u32;
        for ch in text.chars() {
            let wide = is_wide_char(ch);
            let span = if wide { 2 } else { 1 };
            if col + span > max_cells {
                break;
            }
            if ch != ' ' {
                let key = GlyphKey {
                    ch,
                    bold: false,
                    italic: false,
                    size_px,
                    font: 0,
                };
                if let Some(entry) =
                    self.atlas
                        .get_or_bake(&self.device, &self.queue, &mut self.shaper, key)
                {
                    let cell_x = ox + col as f32 * cell_w_px;
                    if wide {
                        let span_w = cell_w_px * 2.0;
                        let gw0 = entry.px_w as f32;
                        let scale_fit = if gw0 > span_w { span_w / gw0 } else { 1.0 };
                        let gw = gw0 * scale_fit;
                        let gh = entry.px_h as f32 * scale_fit;
                        let x = cell_x + (span_w - gw) * 0.5;
                        let y = baseline_y - entry.bearing_y as f32 * scale_fit;
                        self.chrome.push(CellInstance {
                            cell_px: [x, y, gw, gh],
                            uv_min: entry.uv_min,
                            uv_max: entry.uv_max,
                            fg_rgba: fg,
                            ..Default::default()
                        });
                    } else {
                        self.chrome.push(CellInstance {
                            // preedit / ghost text is drawn standalone, with no
                            // row to look sideways into — no room to lend.
                            cell_px: fit_cell_glyph(
                                &entry, cell_x, baseline_y, cell_w_px, 0.0, 0.0,
                            ),
                            uv_min: entry.uv_min,
                            uv_max: entry.uv_max,
                            fg_rgba: fg,
                            ..Default::default()
                        });
                    }
                }
            }
            col += span;
        }
    }

    /// 지금 유효한 클립을 PHYSICAL px `[x, y, w, h]` 로. 클립이 없으면 `None`.
    /// 폭이나 높이가 0 이면 「아무것도 안 보이는 클립」이라 그리기 자체를 건너뛴다.
    pub fn cur_clip_phys(&self) -> Option<[u32; 4]> {
        let [x0, y0, x1, y1] = *self.clip_stack.last()?;
        let s = self.scale;
        let (fw, fh) = (self.config.width as f32, self.config.height as f32);
        // 바깥으로 나간 만큼은 잘라 낸다 — `set_scissor_rect` 는 어태치먼트를
        // 넘는 사각형에 패닉한다.
        let px0 = (x0 * s).floor().clamp(0.0, fw);
        let py0 = (y0 * s).floor().clamp(0.0, fh);
        let px1 = (x1 * s).ceil().clamp(px0, fw);
        let py1 = (y1 * s).ceil().clamp(py0, fh);
        Some([px0 as u32, py0 as u32, (px1 - px0) as u32, (py1 - py0) as u32])
    }

    /// 클립이 방금 바뀌었음을 기록한다. 같은 chrome 위치에 두 번 기록되면 뒤엣것만
    /// 살아남게 덮어쓴다 — `push_clip` 직후 `pop_clip` 처럼 사이에 아무것도 안 그린
    /// 경우 세그먼트가 빈 채로 쌓이는 것을 막는다.
    ///
    /// 그리고 **앞과 값이 같아진 run 은 지운다.** 세그먼트를 가르지 않으니 draw call
    /// 만 하나 늘 뿐이다. 이게 있어야 `draw_text_clipped` 를 줄마다 부르는 편집기가
    /// 세그먼트 N 개가 아니라 하나로 접힌다 — pop 이 남긴 run 을 다음 줄의 push 가
    /// 같은 인덱스에서 덮어써 앞 run 과 같은 값이 되기 때문이다.
    pub fn note_clip(&mut self) {
        let at = self.chrome.len() as u32;
        let cur = self.cur_clip_phys();
        match self.clip_runs.last_mut() {
            Some((i, c)) if *i == at => *c = cur,
            _ => self.clip_runs.push((at, cur)),
        }
        let n = self.clip_runs.len();
        if n >= 2 && self.clip_runs[n - 1].1 == self.clip_runs[n - 2].1 {
            self.clip_runs.pop();
        }
    }

    /// 지금까지 쌓인 chrome·그림 수 — [`fade_since`](Self::fade_since) 의 시작점.
    pub fn chrome_mark(&self) -> (usize, usize, usize) {
        (self.chrome.len(), self.image_quads.len(), self.icon_quads.len())
    }

    /// `mark` 뒤로 쌓인 chrome·그림을 `alpha`(0–1)만큼 흐리게 한다. 셰이더가 fg.a 를 불투명도로
    /// 쓰므로 글자·도형·아이콘·그림이 함께 흐려진다 — 나타나고 사라지는 줄을 한 번에 흐리는 길.
    pub fn fade_since(&mut self, mark: (usize, usize, usize), alpha: f32) {
        if alpha >= 1.0 {
            return;
        }
        let a = alpha.clamp(0.0, 1.0);
        for c in self.chrome.iter_mut().skip(mark.0) {
            c.fg_rgba[3] *= a;
        }
        for (_, c, _, _) in self.image_quads.iter_mut().skip(mark.1).chain(self.icon_quads.iter_mut().skip(mark.2)) {
            c.fg_rgba[3] *= a;
        }
    }

    /// `mark` 뒤로 쌓인 chrome·그림을 옆으로 `dx`(LOGICAL px) 옮긴다. 클립은 제자리라 옮긴 것이 그 밖으로 나가지 않는다.
    pub fn slide_since(&mut self, mark: (usize, usize, usize), dx: f32) {
        let dx = (dx * self.scale).round();
        let quads = self.image_quads.iter_mut().skip(mark.1).chain(self.icon_quads.iter_mut().skip(mark.2)).map(|(_, c, ..)| c);
        for c in self.chrome.iter_mut().skip(mark.0).chain(quads) {
            c.cell_px[0] += dx;
        }
    }

    /// 이 뒤로 그리는 chrome 을 `(x, y, w, h)`(LOGICAL px) 안으로 가둔다. 이미 클립이
    /// 서 있으면 **교집합**이 된다 — 안쪽 클립이 바깥을 넓힐 수는 없다.
    ///
    /// ⚠️ **행 루프 밖에서 한 번만 불러라.** 안에서 부르면 행마다 run 이 두 개씩
    /// 쌓여 세그먼트가 행 수만큼 늘고, 그만큼 draw call 이 는다.
    ///
    /// ⚠️ **시저는 픽셀만 자르지 클릭은 안 자른다.** 그리기 스킵을 지운 자리마다
    /// 히트렉트를 [`clip_hit`](Self::clip_hit) 로 교집합 내지 않으면 화면은 멀쩡한데
    /// 안 보이는 행이 눌린다 — 스크린샷이 절대 못 잡는 부류다.
    pub fn push_clip(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let (mut x0, mut y0, mut x1, mut y1) = (x, y, x + w.max(0.0), y + h.max(0.0));
        if let Some([px0, py0, px1, py1]) = self.clip_stack.last().copied() {
            x0 = x0.max(px0);
            y0 = y0.max(py0);
            x1 = x1.min(px1).max(x0);
            y1 = y1.min(py1).max(y0);
        }
        self.clip_stack.push([x0, y0, x1, y1]);
        self.note_clip();
    }

    /// 가장 안쪽 클립을 걷는다. 짝이 안 맞는 `pop` 은 무시하고 로그만 남긴다 —
    /// 여기서 패닉하면 그리기 한 곳의 실수가 앱을 죽인다.
    pub fn pop_clip(&mut self) {
        if self.clip_stack.pop().is_none() {
            eprintln!("[clip] pop_clip 이 push 보다 많다 — 이 프레임의 클립은 버려진다");
            // 스택을 음수로 만들 수는 없으니, 대신 `render` 의 fail-open 이 물도록
            // 균형을 깨 둔다.
            self.clip_stack.push([0.0, 0.0, 0.0, 0.0]);
            return;
        }
        self.note_clip();
    }

    /// 히트렉트를 지금 클립과 교집합 낸다 — 잘려 안 보이는 부분은 눌려도 안 되므로.
    /// 교집합이 비면 `None`(= 그 rect 는 등록하지 마라).
    ///
    /// 클립이 없으면 받은 그대로 돌려준다. LOGICAL px `(x, y, w, h)`.
    pub fn clip_hit(&self, r: (f32, f32, f32, f32)) -> Option<(f32, f32, f32, f32)> {
        let Some([cx0, cy0, cx1, cy1]) = self.clip_stack.last().copied() else {
            return (r.2 > 0.0 && r.3 > 0.0).then_some(r);
        };
        let x0 = r.0.max(cx0);
        let y0 = r.1.max(cy0);
        let x1 = (r.0 + r.2).min(cx1);
        let y1 = (r.1 + r.3).min(cy1);
        (x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
    }

    /// 이 사각형이 지금 클립에 조금이라도 걸치나 — **컬링용**이다.
    ///
    /// 완전히 밖이면 `false`, 즉 그리기를 통째로 건너뛰어도 되는 경우다. 반쯤
    /// 걸치면 `true` 이고, 그건 시저가 알아서 자르니 **그릴 것**이다. 목록이
    /// 5000행쯤 되면 이 컬링이 없을 때 인스턴스가 수만 개로 불어난다 —
    /// 시저는 컬링을 대체하지 않는다.
    pub fn clip_visible(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        let Some([cx0, cy0, cx1, cy1]) = self.clip_stack.last().copied() else {
            return true;
        };
        x + w > cx0 && x < cx1 && y + h > cy0 && y < cy1
    }

    /// Has this pane's image already been uploaded? Lets the caller skip
    /// re-handing us the pixel buffer every frame.
    pub fn has_image(&self, id: &str) -> bool {
        self.images.contains_key(id)
    }

    /// 이번 프레임에 실제로 올라간 이미지 드로우의 키들 — **두 목록 다**.
    ///
    /// 하네스가 "학생 스프라이트가 정말 그려졌나"를 그림 없이 판정하는 유일한
    /// 창구다. 스캐너(`find_statusline_face` 등)를 하네스가 직접 다시 돌리면
    /// **자리가 있는지**만 알 뿐, 렌더 패스가 그걸 부르는지는 못 본다 — 그게
    /// 정확히 #48 이었다(자리는 멀쩡했고 부르는 쪽이 없었다).
    ///
    /// `image_quads` 만 세면 안 된다: 같은 학생이라도 statusline 프사는 셀 위에
    /// 얹히는 `queue_image_above` → `icon_quads` 로 가고 배경/커버는 `image_quads`
    /// 로 간다. 한쪽만 보면 프사가 멀쩡히 떠 있는데 0 개로 읽힌다(실측).
    pub fn drawn_image_keys(&self) -> impl Iterator<Item = &str> {
        self.image_quads.iter().chain(self.icon_quads.iter()).map(|(k, ..)| k.as_str())
    }

    /// 이번 프레임에 그 키로 그린 quad 들의 자리 — LOGICAL px `(x, y, w, h)`.
    ///
    /// 키만으로는 못 가르는 게 있어서 필요하다: 프사 마우스오버 팝업은 작은
    /// 프사와 **같은 키**(`student:<slug>:profile`)를 크기만 키워 재사용한다.
    /// 그래서 「팝업이 떴나」는 키 존재가 아니라 **큰 quad 가 하나 더 붙었나**로
    /// 판정해야 한다.
    ///
    /// 덤으로 하네스가 프사 자리를 렌더에서 되읽을 수 있다 — 좌표 계산
    /// (`cell_left()`·`AUX_CELL_TOP`)을 복제하면 그 복제본이 틀려도 하네스는
    /// 통과해 버린다.
    pub fn drawn_image_rects(&self, key: &str) -> Vec<(f32, f32, f32, f32)> {
        let s = self.scale.max(f32::EPSILON);
        self.image_quads
            .iter()
            .chain(self.icon_quads.iter())
            .filter(|(k, ..)| k == key)
            .map(|(_, c, ..)| {
                let [x, y, w, h] = c.cell_px;
                (x / s, y / s, w / s, h / s)
            })
            .collect()
    }

    pub fn drawn_image_clipped_rects(&self, key: &str) -> Vec<(f32, f32, f32, f32)> {
        let s = self.scale.max(f32::EPSILON);
        self.image_quads.iter().chain(self.icon_quads.iter())
            .filter(|(k, ..)| k == key)
            .filter_map(|(_, c, _, clip)| {
                let [x, y, w, h] = c.cell_px;
                let [cx, cy, cw, ch] = clip.unwrap_or([0, 0, self.config.width, self.config.height]);
                let x0 = x.max(cx as f32);
                let y0 = y.max(cy as f32);
                let x1 = (x + w).min((cx + cw) as f32);
                let y1 = (y + h).min((cy + ch) as f32);
                (x1 > x0 && y1 > y0).then_some((x0 / s, y0 / s, (x1 - x0) / s, (y1 - y0) / s))
            }).collect()
    }

    /// Upload an image pane's RGBA8 pixels into a texture + bind group keyed
    /// by pane id. No-op if already present. `rgba` must be `w * h * 4` bytes.
    pub fn upload_image(&mut self, id: &str, rgba: &[u8], w: u32, h: u32) {
        if self.images.contains_key(id) || w == 0 || h == 0 {
            return;
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("kasaterm image"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            // Non-srgb to match the surface: image crate yields sRGB bytes
            // and our framebuffer shows them verbatim (same reasoning as the
            // glyph atlas), so colours land correct without a colour-space hop.
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y: 0, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&Default::default());
        let bind_group =
            self.image_pipeline
                .make_bind_group(&self.device, &view, &self.image_sampler);
        self.images.insert(
            id.to_string(),
            ImageEntry {
                _texture: texture,
                _view: view,
                bind_group,
                w,
                h,
            },
        );
    }

    pub fn update_image(&mut self, id: &str, rgba: &[u8], w: u32, h: u32) {
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) * 4 != rgba.len() as u64 { return; }
        if self.images.get(id).is_some_and(|entry| entry.w != w || entry.h != h) {
            self.drop_image(id);
        }
        let Some(entry) = self.images.get(id) else {
            self.upload_image(id, rgba, w, h);
            return;
        };
        // 재생 프레임마다 텍스처를 할당하면 디코더보다 GPU 자원 교체가 더 비싸진다.
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &entry._texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }

    /// 영상 장처럼 매 장 바뀌는 BGRA 그림. 디코더 버퍼의 줄 간격(`stride`)을 그대로 받아 RGBA 로 바꿔 담지 않고 올린다.
    /// 같은 크기면 텍스처를 다시 쓴다.
    pub fn update_image_bgra(&mut self, id: &str, bgra: &[u8], w: u32, h: u32, stride: u32) {
        let need = u64::from(stride) * u64::from(h.saturating_sub(1)) + u64::from(w) * 4;
        if w == 0 || h == 0 || stride < w * 4 || need > bgra.len() as u64 {
            return;
        }
        if self.images.get(id).is_some_and(|entry| entry.w != w || entry.h != h) {
            self.drop_image(id);
        }
        if !self.images.contains_key(id) {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("kasaterm video frame"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Bgra8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let bind_group = self.image_pipeline.make_bind_group(&self.device, &view, &self.image_sampler);
            self.images.insert(id.to_string(), ImageEntry { _texture: texture, _view: view, bind_group, w, h });
        }
        let Some(entry) = self.images.get(id) else { return };
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &entry._texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &bgra[..need as usize],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }

    /// 영상 장의 IOSurface(BGRA)를 복사 없이 텍스처로 삼는다. 못 하면 false — 부른 쪽이 `update_image_bgra` 로 올린다.
    ///
    /// # Safety
    /// `surface` 는 살아 있는 `IOSurfaceRef` 여야 하고, 부른 쪽은 GPU 가 그 장을 다 그릴 때까지(뒤의 몇 장이 올 때까지)
    /// 그 버퍼를 쥐고 있어야 한다 — 디코더가 같은 버퍼에 다음 장을 풀면 그리던 장이 바뀐다.
    #[cfg(target_os = "macos")]
    pub unsafe fn set_image_iosurface(&mut self, id: &str, surface: *mut std::ffi::c_void, w: u32, h: u32) -> bool {
        use metal::foreign_types::ForeignType;
        use objc2::msg_send;
        use objc2::runtime::AnyObject;
        if surface.is_null() || w == 0 || h == 0 {
            return false;
        }
        let raw = {
            let Some(hal) = (unsafe { self.device.as_hal::<wgpu_hal::api::Metal>() }) else { return false };
            let device: &metal::DeviceRef = hal.raw_device();
            let desc = metal::TextureDescriptor::new();
            desc.set_pixel_format(metal::MTLPixelFormat::BGRA8Unorm);
            desc.set_width(u64::from(w));
            desc.set_height(u64::from(h));
            desc.set_usage(metal::MTLTextureUsage::ShaderRead);
            desc.set_storage_mode(metal::MTLStorageMode::Shared);
            let device_ptr = device as *const metal::DeviceRef as *mut AnyObject;
            let desc_ptr = desc.as_ptr() as *mut AnyObject;
            let tex: *mut AnyObject =
                unsafe { msg_send![device_ptr, newTextureWithDescriptor: desc_ptr, iosurface: surface, plane: 0usize] };
            if tex.is_null() {
                return false;
            }
            unsafe { metal::Texture::from_ptr(tex.cast()) }
        };
        let hal_texture = unsafe {
            wgpu_hal::metal::Device::texture_from_raw(
                raw,
                wgpu::TextureFormat::Bgra8Unorm,
                metal::MTLTextureType::D2,
                1,
                1,
                wgpu_hal::CopyExtent { width: w, height: h, depth: 1 },
            )
        };
        let texture = unsafe {
            self.device.create_texture_from_hal::<wgpu_hal::api::Metal>(
                hal_texture,
                &wgpu::TextureDescriptor {
                    label: Some("kasaterm video surface"),
                    size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Bgra8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
            )
        };
        let view = texture.create_view(&Default::default());
        let bind_group = self.image_pipeline.make_bind_group(&self.device, &view, &self.image_sampler);
        self.images.insert(id.to_string(), ImageEntry { _texture: texture, _view: view, bind_group, w, h });
        true
    }

    /// Windows — 디코더가 쓴 D3D11 공유 텍스처(NT 핸들)를 복사 없이 그림으로. `key` 는 그 텍스처마다 하나인 번호다(핸들 값은
    /// 닫힌 뒤 다시 쓰일 수 있어 열쇠로 못 쓴다). 들여오기를 못 하면(Vulkan 확장이 없거나 GPU 가 다르면) 거짓 — CPU 로 올린다.
    ///
    /// # Safety
    /// `handle` 은 BGRA8 `w`×`h` D3D11 텍스처의 살아 있는 공유 NT 핸들이고, 그 텍스처의 쓰기는 이미 끝났어야 한다.
    #[cfg(windows)]
    pub unsafe fn set_image_d3d11(&mut self, id: &str, handle: *mut std::ffi::c_void, key: u64, w: u32, h: u32) -> bool {
        // 디코더 고리(6칸)와 몇 번 바뀐 크기를 넉넉히 덮는다.
        const KEEP: usize = 16;
        if handle.is_null() || w == 0 || h == 0 {
            return false;
        }
        if !self.shared_images.iter().any(|(k, ..)| *k == key) {
            let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
            let hal_texture = {
                let Some(hal) = (unsafe { self.device.as_hal::<wgpu_hal::api::Vulkan>() }) else { return false };
                let desc = wgpu_hal::TextureDescriptor {
                    label: Some("kasaterm d3d11 video frame"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Bgra8Unorm,
                    usage: wgpu::TextureUses::RESOURCE,
                    memory_flags: wgpu_hal::MemoryFlags::empty(),
                    view_formats: Vec::new(),
                };
                // wgpu-hal 은 windows 0.62 의 `HANDLE`(포인터 하나를 감싼 투명 구조체)을 받는다 — 워크스페이스의 windows 판과
                // 달라 그 타입을 이름으로 못 써, 같은 모양의 포인터를 그 자리 타입으로 옮긴다.
                let handle = unsafe { std::mem::transmute::<*mut std::ffi::c_void, _>(handle) };
                match unsafe { hal.texture_from_d3d11_shared_handle(handle, &desc) } {
                    Ok(t) => t,
                    Err(_) => return false,
                }
            };
            let texture = unsafe {
                self.device.create_texture_from_hal::<wgpu_hal::api::Vulkan>(
                    hal_texture,
                    &wgpu::TextureDescriptor {
                        label: Some("kasaterm d3d11 video frame"),
                        size,
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    },
                )
            };
            let view = texture.create_view(&Default::default());
            let bind_group = self.image_pipeline.make_bind_group(&self.device, &view, &self.image_sampler);
            if self.shared_images.len() >= KEEP {
                self.shared_images.pop_front();
            }
            self.shared_images.push_back((key, texture, view, bind_group));
        }
        let Some((_, texture, view, bind_group)) = self.shared_images.iter().find(|(k, ..)| *k == key) else { return false };
        let entry = ImageEntry { _texture: texture.clone(), _view: view.clone(), bind_group: bind_group.clone(), w, h };
        self.images.insert(id.to_string(), entry);
        true
    }

    /// Free a pane's image texture when the pane closes.
    pub fn drop_image(&mut self, id: &str) {
        self.images.remove(id);
    }

    /// Evict every cached texture whose id starts with `prefix`. Used to force a
    /// reload after the user swaps character images — `upload_image` no-ops on an
    /// existing key, so the stale texture must be dropped first.
    pub fn drop_images_with_prefix(&mut self, prefix: &str) {
        self.images.retain(|k, _| !k.starts_with(prefix));
    }

    /// Queue an image pane for this frame. `(x, y, w, h)` is the pane's body
    /// box in LOGICAL px; the image is contain-fit (aspect preserved,
    /// centered) inside it. `zoom >= 1.0` scales past the fit size — when
    /// it would overflow the pane box we clip the dest rect AND adjust UVs
    /// so the image stays inside the pane (cropped to its center, never
    /// leaking into adjacent panes). `(pan_x, pan_y)` shift the crop window
    /// (logical px, image-center offset) so a drag pans a zoomed image;
    /// clamped here so the window never leaves the texture.
    pub fn queue_image(
        &mut self,
        id: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        zoom: f32,
        pan_x: f32,
        pan_y: f32,
    ) {
        let Some(entry) = self.images.get(id) else { return };
        let s = self.scale;
        let (bx, by, bw, bh) = (x * s, y * s, w * s, h * s);
        if bw <= 0.0 || bh <= 0.0 {
            return;
        }
        // Contain fit, but never upscale past native — a small icon stays
        // crisp at 1:1 instead of blowing up blurry to fill the pane.
        let (_, _, fitted_w, fitted_h) =
            fit_terminal_art((bx, by, bw, bh), (entry.w, entry.h), 1.0, false);
        let z = zoom.max(1.0);
        let raw_dw = fitted_w * z;
        let raw_dh = fitted_h * z;
        // Per-axis: if the zoomed image fits, center it (pan has no room to
        // act); if it overflows, clip the dest to the pane edge and crop the
        // UV — shifted by the clamped pan so the visible window slides over
        // the texture instead of staying centered.
        let (dx, dw, uv_x0, uv_x1) = if raw_dw <= bw {
            (bx + (bw - raw_dw) * 0.5, raw_dw, 0.0_f32, 1.0_f32)
        } else {
            let max_off = (raw_dw - bw) * 0.5;
            let off = (pan_x * s).clamp(-max_off, max_off);
            let frac = (raw_dw - bw) / (2.0 * raw_dw);
            let d = off / raw_dw;
            (bx, bw, frac - d, 1.0 - frac - d)
        };
        let (dy, dh, uv_y0, uv_y1) = if raw_dh <= bh {
            (by + (bh - raw_dh) * 0.5, raw_dh, 0.0_f32, 1.0_f32)
        } else {
            let max_off = (raw_dh - bh) * 0.5;
            let off = (pan_y * s).clamp(-max_off, max_off);
            let frac = (raw_dh - bh) / (2.0 * raw_dh);
            let d = off / raw_dh;
            (by, bh, frac - d, 1.0 - frac - d)
        };
        self.image_quads.push((
            id.to_string(),
            CellInstance {
                cell_px: [dx, dy, dw, dh],
                uv_min: [uv_x0, uv_y0],
                uv_max: [uv_x1, uv_y1],
                fg_rgba: [1.0, 1.0, 1.0, 1.0],
                flags: CellInstance::FLAG_COLOR,
                ..Default::default()
            },
            self.chrome.len() as u32,
            self.cur_clip_phys(),
        ));
    }

    /// 그림의 한 부분(`uv` = u0·v0·u1·v1, 0–1)을 상자에 그대로 편다 — 자리·자르기를 부르는 쪽이 정한다(화면 칸 확대처럼
    /// 누름 판정이 같은 셈을 써야 할 때). LOGICAL px.
    pub fn queue_image_region(&mut self, id: &str, rect: (f32, f32, f32, f32), uv: (f32, f32, f32, f32)) {
        if !self.images.contains_key(id) {
            return;
        }
        let s = self.scale;
        let (x, y, w, h) = rect;
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.image_quads.push((
            id.to_string(),
            CellInstance {
                cell_px: [x * s, y * s, w * s, h * s],
                uv_min: [uv.0, uv.1],
                uv_max: [uv.2, uv.3],
                fg_rgba: [1.0, 1.0, 1.0, 1.0],
                flags: CellInstance::FLAG_COLOR,
                ..Default::default()
            },
            self.chrome.len() as u32,
            self.cur_clip_phys(),
        ));
    }

    /// [`queue_image_region`](Self::queue_image_region) 처럼 펴되 반지름 `radius` 의 둥근 판 모양으로 오리고 `blur` 만큼 흐린다 —
    /// 그림 위에 뜬 유리 판의 뒤. 그림 밖(빈 띠)으로 번지지 않게 하려면 부르는 쪽이 그림 자리로 클립한다. LOGICAL px.
    pub fn queue_image_frost(&mut self, id: &str, rect: (f32, f32, f32, f32), uv: (f32, f32, f32, f32), radius: f32, blur: f32) {
        if !self.images.contains_key(id) {
            return;
        }
        let s = self.scale;
        let (x, y, w, h) = rect;
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.image_quads.push((
            id.to_string(),
            CellInstance {
                cell_px: [x * s, y * s, w * s, h * s],
                uv_min: [uv.0, uv.1],
                uv_max: [uv.2, uv.3],
                fg_rgba: [1.0, 1.0, 1.0, 1.0],
                flags: CellInstance::frost_flags(radius.min(w / 2.0).min(h / 2.0) * s, blur * s),
                ..Default::default()
            },
            self.chrome.len() as u32,
            self.cur_clip_phys(),
        ));
    }

    /// 상자에 비율을 지켜 꽉 맞춘다 — 작은 그림은 키우고 가운데 놓는다. kitty 그림
    /// 프로토콜의 놓기 규칙이다(`c`×`r` 칸 상자). `queue_image` 는 원본 크기를 넘겨
    /// 키우지 않아 레티나 칸 상자를 못 채운다. LOGICAL px.
    pub fn queue_image_contain(&mut self, id: &str, x: f32, y: f32, w: f32, h: f32) {
        let Some(entry) = self.images.get(id) else { return };
        let s = self.scale;
        let (bx, by, bw, bh) = (x * s, y * s, w * s, h * s);
        if bw <= 0.0 || bh <= 0.0 {
            return;
        }
        let (iw, ih) = (entry.w.max(1) as f32, entry.h.max(1) as f32);
        let fit = (bw / iw).min(bh / ih);
        let (dw, dh) = (iw * fit, ih * fit);
        self.image_quads.push((
            id.to_string(),
            CellInstance {
                cell_px: [bx + (bw - dw) * 0.5, by + (bh - dh) * 0.5, dw, dh],
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                fg_rgba: [1.0, 1.0, 1.0, 1.0],
                flags: CellInstance::FLAG_COLOR,
                ..Default::default()
            },
            self.chrome.len() as u32,
            self.cur_clip_phys(),
        ));
    }

    /// `queue_image` 의 cover-fit 바닥 배경 버전 — 박스를 꽉 채우고(fill) 넘치는
    /// 축은 UV 를 중앙 크롭한다. 이미지 패스(셀보다 먼저 그려짐)라 default-bg 셀
    /// 자리로 비친다 — agents/resume 피커의 교실 배경용. LOGICAL px.
    pub fn queue_image_cover(&mut self, id: &str, x: f32, y: f32, w: f32, h: f32) {
        let Some(entry) = self.images.get(id) else { return };
        let s = self.scale;
        let (bx, by, bw, bh) = (x * s, y * s, w * s, h * s);
        if bw <= 0.0 || bh <= 0.0 {
            return;
        }
        let (iw, ih) = (entry.w as f32, entry.h as f32);
        // cover: 박스를 덮는 최소 배율(둘 중 큰 쪽). no-upscale 캡을 두지 않는다 —
        // 배경은 살짝 확대돼 흐려도 빈틈 없이 채우는 게 맞다.
        let fit = (bw / iw).max(bh / ih);
        let (dw, dh) = (iw * fit, ih * fit);
        let uv_x0 = (1.0 - (bw / dw).min(1.0)) * 0.5;
        let uv_y0 = (1.0 - (bh / dh).min(1.0)) * 0.5;
        self.image_quads.push((
            id.to_string(),
            CellInstance {
                cell_px: [bx, by, bw, bh],
                uv_min: [uv_x0, uv_y0],
                uv_max: [1.0 - uv_x0, 1.0 - uv_y0],
                fg_rgba: [1.0, 1.0, 1.0, 1.0],
                flags: CellInstance::FLAG_COLOR,
                ..Default::default()
            },
            self.chrome.len() as u32,
            self.cur_clip_phys(),
        ));
    }

    /// `queue_image` 의 전경(chrome 위) 버전 — icon 패스로 그려져 셀 글리프·
    /// rect 위에 뜬다(학생 걷기 도트 등 장식 스프라이트용). 박스 안 contain-fit
    /// 후 가로 중앙·**바닥 정렬**(발이 박스 바닥에 닿게). 좌표는 LOGICAL px.
    pub fn queue_image_above(&mut self, id: &str, x: f32, y: f32, w: f32, h: f32) {
        let Some(entry) = self.images.get(id) else { return };
        let s = self.scale;
        let (bx, by, bw, bh) = (x * s, y * s, w * s, h * s);
        if bw <= 0.0 || bh <= 0.0 {
            return;
        }
        let (dx, dy, dw, dh) =
            fit_terminal_art((bx, by, bw, bh), (entry.w, entry.h), 1.0, true);
        self.icon_quads.push((
            id.to_string(),
            CellInstance {
                cell_px: [dx, dy, dw, dh],
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                fg_rgba: [1.0, 1.0, 1.0, 1.0],
                flags: CellInstance::FLAG_COLOR,
                ..Default::default()
            },
            self.chrome.len() as u32,
            self.cur_clip_phys(),
        ));
    }

    /// 스왑체인이 지금 잡고 있는 물리 픽셀 크기. 창 크기와 어긋났는지 프레임마다
    /// 대조하는 자가치유용 — 어긋난 채로 두면 컴포지터가 그 작은 드로어블을 창
    /// 구석에 얹어 화면이 영구히 축소돼 처박힌다.
    pub fn surface_size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        self.settle_present();
        self.config.width = w.max(1);
        self.config.height = h.max(1);
        self.surface.configure(&self.device, &self.config);
        let dims = [self.config.width as f32, self.config.height as f32];
        let (gamma, contrast, sat) = text_render_knobs();
        self.pipeline.write_uniforms_full(
            &self.queue,
            dims,
            gamma,
            contrast,
            sat,
            self.p3_root_owned,
            0.0,
        );
        self.image_pipeline.write_uniforms_full(
            &self.queue,
            dims,
            gamma,
            contrast,
            sat,
            self.p3_root_owned,
            0.0,
        );
    }

    /// 보이지 않는 pane 의 격자를 **화면 밖 텍스처**에 그려 PNG 로 굽는다 —
    /// 다른 방(비활성 window)의 pane 은 표면 프레임에 존재하지 않아 기존
    /// capture(프레임 크롭)가 원리적으로 못 찍는다(나쵸 알림 사진이 termshot
    /// 폴백으로 밀리던 원인, 2026-09-02). 본 프레임 경로는 안 건드린다:
    /// 누적 리스트를 통째로 스왑해 두고 셀 전용 미니 패스를 자기 텍스처에
    /// 돌린 뒤 원상복구한다. 커서·스프라이트 오버레이는 안 싣는다 — 알림
    /// 사진의 목적은 내용이고, 오버레이는 활성 방 실촬영의 몫이다. 칸 안 그림
    /// (kitty·OSC 1337)은 내용이라 `paint` 가 셀 뒤에 얹는다 — 빼면 학생 얼굴 같은
    /// 그림 자리가 빈칸으로 찍혀 「이 칸만 그림이 안 그려진다」로 오판한다(2026-10-06).
    pub fn render_cells_offscreen(
        &mut self,
        panes: &[PaneSlot<'_>],
        w: u32,
        h: u32,
        path: &str,
        max_w: u32,
        paint_below: impl FnOnce(&mut Self),
        paint: impl FnOnce(&mut Self),
    ) -> Result<(u32, u32), String> {
        let w = w.max(1);
        let h = h.max(1);
        // 본 프레임 몫과 섞이지 않게 스왑 — 실패해도 아래 복구 블록이 돌도록
        // 이 지점 이후의 이른 return 을 만들지 않는다.
        let saved_chrome = std::mem::take(&mut self.chrome);
        let saved_imgq = std::mem::take(&mut self.image_quads);
        let saved_iconq = std::mem::take(&mut self.icon_quads);
        let saved_runs = std::mem::take(&mut self.clip_runs);
        let saved_stack = std::mem::take(&mut self.clip_stack);
        let saved_layers = std::mem::take(&mut self.layers);
        // 넣은 순서대로 그리므로 글자 아래 그림(kitty z<0)은 칸보다 먼저.
        paint_below(self);
        self.draw_cells(panes);
        paint(self);
        self.settle_layers();
        let dims = [w as f32, h as f32];
        let (gamma, contrast, sat) = text_render_knobs();
        self.pipeline
            .write_uniforms_full(&self.queue, dims, gamma, contrast, sat, self.p3_root_owned, 0.0);
        self.pipeline
            .write_instances(&self.device, &self.queue, &self.chrome);
        let n = self.chrome.len() as u32;
        // 본 프레임은 그림 버퍼를 매번 새로 올리므로(`render` 의 chrome_changed) 여기서
        // 덮어써도 다음 프레임이 되돌린다. 크기 uniform 만 아래에서 되돌린다.
        if !self.image_quads.is_empty() {
            self.image_pipeline
                .write_uniforms_full(&self.queue, dims, gamma, contrast, sat, self.p3_root_owned, 0.0);
            let quads: Vec<CellInstance> = self.image_quads.iter().map(|(_, inst, ..)| *inst).collect();
            self.image_pipeline.write_instances(&self.device, &self.queue, &quads);
        }
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("kasaterm offscreen capture"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("kasaterm offscreen encoder"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("kasaterm offscreen pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear({
                            let b = self.palette.bg;
                            wgpu::Color {
                                r: b[0] as f64 / 255.0,
                                g: b[1] as f64 / 255.0,
                                b: b[2] as f64 / 255.0,
                                a: 1.0,
                            }
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_scissor_rect(0, 0, w, h);
            self.pipeline.draw_range(&mut pass, &self.bind_group, 0, n);
            // 그림은 전부 셀 뒤에 큐잉됐으니 셀 위에 한 번에 얹는다. 클립은 표면 크기로
            // 잘려 있어 이 텍스처 크기로 한 번 더 자른다 — 넘으면 시저가 패닉한다.
            for (i, (key, _, _, clip)) in self.image_quads.iter().enumerate() {
                let Some(entry) = self.images.get(key) else { continue };
                let [cx, cy, cw, ch] = clip.unwrap_or([0, 0, w, h]);
                let (x0, y0) = (cx.min(w), cy.min(h));
                let (x1, y1) = ((cx + cw).min(w), (cy + ch).min(h));
                if x1 <= x0 || y1 <= y0 {
                    continue;
                }
                pass.set_scissor_rect(x0, y0, x1 - x0, y1 - y0);
                self.image_pipeline.draw_at(&mut pass, &entry.bind_group, i as u32);
            }
        }
        let bpr = w.div_ceil(64) * 256; // align(w*4, 256)
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("offscreen readback"),
            size: (bpr * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bpr),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit(Some(encoder.finish()));
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None });
        let bgra = matches!(
            self.config.format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        );
        let saved = {
            let data = buf.slice(..).get_mapped_range();
            let mut rgba = Vec::with_capacity((w * h * 4) as usize);
            for row in 0..h {
                let s = (row * bpr) as usize;
                let line = &data[s..s + (w * 4) as usize];
                for px in line.chunks_exact(4) {
                    if bgra {
                        rgba.extend_from_slice(&[px[2], px[1], px[0], 0xFF]);
                    } else {
                        rgba.extend_from_slice(&[px[0], px[1], px[2], 0xFF]);
                    }
                }
            }
            if max_w > 0 && w > max_w {
                let nh = ((h as u64 * max_w as u64) / w as u64).max(1) as u32;
                match image::RgbaImage::from_raw(w, h, rgba.clone()) {
                    Some(img) => {
                        let small = image::imageops::resize(
                            &img,
                            max_w,
                            nh,
                            image::imageops::FilterType::Lanczos3,
                        );
                        save_rgba_png(path, small.as_raw(), max_w, nh).map(|()| (max_w, nh))
                    }
                    None => save_rgba_png(path, &rgba, w, h).map(|()| (w, h)),
                }
            } else {
                save_rgba_png(path, &rgba, w, h).map(|()| (w, h))
            }
        };
        // 원상복구 — 누적 리스트와 uniforms(표면 크기)를 본 프레임 몫으로.
        self.chrome = saved_chrome;
        self.image_quads = saved_imgq;
        self.icon_quads = saved_iconq;
        self.clip_runs = saved_runs;
        self.clip_stack = saved_stack;
        self.layers = saved_layers;
        let sdims = [self.config.width as f32, self.config.height as f32];
        self.pipeline
            .write_uniforms_full(&self.queue, sdims, gamma, contrast, sat, self.p3_root_owned, 0.0);
        self.image_pipeline
            .write_uniforms_full(&self.queue, sdims, gamma, contrast, sat, self.p3_root_owned, 0.0);
        saved.map_err(|e| format!("offscreen png 저장 실패: {e}"))
    }

    /// Render one frame. `panes` covers every pane the caller wants
    /// drawn this frame, each carrying its grid + pixel origin. The
    /// pipeline gathers all instances into one draw call regardless
    /// of pane count.
    /// Push cells from each pane onto the chrome instance list at
    /// the *current* z-order. Caller pushes background rects before
    /// this and overlays (cursor, copy flash, preedit) after. The
    /// pipeline draws everything in insertion order, so painting
    /// layers fall out naturally from the call sequence.
    pub fn draw_cells(&mut self, panes: &[PaneSlot<'_>]) {
        DRAW_CELLS_CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // A pane whose cells, place, colours and atlas are what they were last
        // frame reuses that frame's quads. Rebuilding every pane on every frame
        // was the larger part of the grid's draw time while one pane's spinner
        // kept the window repainting. All backgrounds still go down before any
        // glyph (see `pane_backgrounds`).
        enum Placed {
            Kept((u32, u32)),
            Once(usize),
        }
        let mut kept = std::mem::take(&mut self.pane_cells);
        let mut once: Vec<PaneCells> = Vec::new();
        let mut order: Vec<Placed> = Vec::with_capacity(panes.len());
        for pane in panes {
            let id = (pane.origin_px.0.to_bits(), pane.origin_px.1.to_bits());
            let look = self.pane_look(pane);
            let twin = order.iter().any(|p| matches!(p, Placed::Kept(o) if *o == id));
            if !twin && kept.get(&id).is_some_and(|c| c.look == look && c.rows.as_slice() == pane.rows) {
                order.push(Placed::Kept(id));
                continue;
            }
            let mut cells = PaneCells { look, rows: Vec::new(), backgrounds: Vec::new(), glyphs: Vec::new() };
            self.pane_backgrounds(pane, &mut cells.backgrounds);
            self.pane_glyphs(pane, &mut cells.glyphs);
            // Out of atlas room means blank quads in there; the repack before
            // the next frame fills them only if that frame builds them again.
            if twin || self.atlas.ran_out_this_frame() {
                order.push(Placed::Once(once.len()));
                once.push(cells);
            } else {
                cells.rows = pane.rows.to_vec();
                kept.insert(id, cells);
                order.push(Placed::Kept(id));
            }
        }
        let cells_of = |p: &Placed| match p {
            Placed::Kept(id) => &kept[id],
            Placed::Once(i) => &once[*i],
        };
        for glyphs in [false, true] {
            for (p, pane) in order.iter().zip(panes) {
                if let Some((x, y, w, h)) = pane.clip {
                    self.push_clip(x, y, w, h);
                }
                let cells = cells_of(p);
                self.chrome.extend_from_slice(if glyphs { &cells.glyphs } else { &cells.backgrounds });
                if pane.clip.is_some() {
                    self.pop_clip();
                }
            }
        }
        kept.retain(|id, _| order.iter().any(|p| matches!(p, Placed::Kept(o) if o == id)));
        self.pane_cells = kept;
        // Pass 3: blue underline beneath the URL currently under the mouse —
        // the hover hyperlink affordance (links are bare text until hovered).
        // The event handler flips the cursor to a pointer over the same range
        // and opens it on click. `pane.links` holds 0..1 ranges (the hovered
        // one), filled in render_frame_gpu from the live cursor position.
        let link_rgba = LINK_BLUE;
        for pane in panes {
            if pane.links.is_empty() {
                continue;
            }
            let cell_w_px = self.cell_w * self.scale * pane.font_scale;
            let cell_h_px = self.cell_h * self.scale * pane.font_scale;
            let thick = (cell_h_px * 0.06).max(1.0);
            let mut col = link_rgba;
            col[3] = apply_text_opacity(col[3], pane.text_opacity);
            let lin = srgb_rgba_to_linear(col);
            for link in &pane.links {
                let x = pane.origin_px.0 + link.col_start as f32 * cell_w_px;
                let y = pane.origin_px.1 + (link.row as f32 + 1.0) * cell_h_px - thick - 1.0;
                let w = (link.col_end - link.col_start) as f32 * cell_w_px;
                self.chrome.push(CellInstance {
                    cell_px: [x, y, w, thick],
                    uv_min: Atlas::SOLID_UV,
                    uv_max: Atlas::SOLID_UV,
                    fg_rgba: lin,
                    ..Default::default()
                });
            }
        }
    }

    /// Paint terminal glyphs in a chrome preview using the same metrics and atlas as a pane.
    pub fn draw_terminal_sample(&mut self, rows: &[Vec<Cell>], origin: (f32, f32), font_scale: f32, fg: [u8; 4]) {
        let mut glyphs = Vec::new();
        self.pane_glyphs(&PaneSlot {
            rows,
            ligature_overlays: Some(&LigatureOverlays::default()),
            origin_px: (origin.0 * self.scale, origin.1 * self.scale),
            font_scale,
            text_opacity: 100,
            recede: None,
            clip: None,
            links: Vec::new(),
            default_fg: fg,
            source: None,
            selection: None,
        }, &mut glyphs);
        self.chrome.extend(glyphs);
    }

    /// Everything besides a pane's cells that its quads depend on.
    fn pane_look(&self, pane: &PaneSlot<'_>) -> PaneLook {
        PaneLook {
            origin_px: pane.origin_px,
            font_scale: pane.font_scale,
            text_opacity: pane.text_opacity,
            recede: pane.recede,
            links: pane.links.clone(),
            ligature_overlays: self.ligature_cache.as_ref().and(pane.ligature_overlays).cloned(),
            default_fg: pane.default_fg,
            source: pane.source,
            selection: pane.selection,
            palette: self.palette.clone(),
            cell: (self.cell_w, self.cell_h),
            scale: self.scale,
            font_size_px: self.font_size_px,
            atlas: self.atlas.generation(),
        }
    }

    /// Pass 1 of a pane: backgrounds only. A tall CJK glyph bleeds a little
    /// into the row below; emitting EVERY background first stops the next
    /// row's bg fill from painting over the previous glyph's bottom half. That
    /// over-paint was clipping Hangul in claude's input-echo row (a run of
    /// reverse/bg cells); claude's normal output rows have no bg below them,
    /// so they rendered fine. (Reverse-video spaces still fill here — claude's
    /// cursor is an inverse space, "띄어쓰기 커서".)
    /// 이 칸에 칠해지는 바탕색 — 칸이 바탕을 칠하지 않으면 `None`.
    pub fn cell_backdrop(&self, pane: &PaneSlot<'_>, row: usize, col: usize) -> Option<[u8; 4]> {
        self.painted_bg(pane, pane.rows.get(row)?.get(col)?)
    }

    fn painted_bg(&self, pane: &PaneSlot<'_>, cell: &Cell) -> Option<[u8; 4]> {
        let adapted = crate::palette::adapt_to_viewer(cell, pane.source.as_ref());
        let cell = adapted.as_ref();
        if matches!(cell.bg, kasa_screen::Color::Default) && !cell.inverse {
            return None;
        }
        let bg = Some(self.palette.cell_bg_with(cell, pane.default_fg)).filter(|bg| bg[3] > 0)?;
        Some(pane.recede.map_or(bg, |(to, percent)| crate::palette::toward(bg, to, percent)))
    }

    fn pane_backgrounds(&self, pane: &PaneSlot<'_>, out: &mut Vec<CellInstance>) {
        // Per-pane cell size: base metric × this pane's font multiplier.
        let cell_w_px = self.cell_w * self.scale * pane.font_scale;
        let cell_h_px = self.cell_h * self.scale * pane.font_scale;
        for (r, row) in pane.rows.iter().enumerate() {
            for (col, cell) in row.iter().enumerate() {
                if let Some(bg) = self.painted_bg(pane, cell) {
                    let cx = pane.origin_px.0 + col as f32 * cell_w_px;
                    let cy = pane.origin_px.1 + r as f32 * cell_h_px;
                    out.push(CellInstance {
                        cell_px: [cx, cy, cell_w_px, cell_h_px],
                        uv_min: Atlas::SOLID_UV,
                        uv_max: Atlas::SOLID_UV,
                        fg_rgba: srgb_rgba_to_linear(bg),
                        ..Default::default()
                    });
                }
            }
        }
        if let Some((selection, style)) = pane.selection {
            let scale = self.scale;
            for (row, cells) in pane.rows.iter().enumerate() {
                let range = selection.row_range(row, cells.len());
                if range.is_empty() { continue; }
                let x = (pane.origin_px.0 + range.start as f32 * cell_w_px) / scale;
                let y = (pane.origin_px.1 + row as f32 * cell_h_px) / scale;
                let radius = if style.rounded { 3.0 } else { 0.0 };
                if let Some(quad) = self.rounded_instance(
                    (x, y, range.len() as f32 * cell_w_px / scale, cell_h_px / scale),
                    radius, 0.0, style.background,
                ) {
                    quad.cut(out);
                }
            }
        }
    }

    /// Pass 2 of a pane: glyphs, drawn over every background.
    fn pane_glyphs(&mut self, pane: &PaneSlot<'_>, out: &mut Vec<CellInstance>) {
        let pal = &self.palette;
        let cell_w_px = self.cell_w * self.scale * pane.font_scale;
        let cell_h_px = self.cell_h * self.scale * pane.font_scale;
        let pane_size_px = ((self.font_size_px as f32 * pane.font_scale).round() as u32).max(8);
        let mut mapped = HashMap::new();
        for (r, row) in pane.rows.iter().enumerate() {
            probe_cell_row(r, row, pane.text_opacity < 100, pane.font_scale);
            let selected = pane.selection.map(|(selection, _)| selection.row_range(r, row.len()));
            let selection = selected.as_ref().zip(pane.selection.and_then(|(_, style)| style.foreground));
            let shaped = self.ligature_cache.as_mut().zip(pane.ligature_overlays).map(|(cache, overlays)| {
                cache.row(&self.shaper, row, r as u16, overlays, selected.as_ref(), &pane.links)
            });
            let mut ligatures = shaped.as_deref().unwrap_or_default().iter().peekable();
            let mut ligature_end = 0;
            // Right edge of the last glyph painted on this row. A blank
            // cell an oversized neighbour already spilled into is not free
            // room any more, so `fit_cell_glyph` is told about it.
            let mut glyph_right = f32::NEG_INFINITY;
            for (col, cell) in row.iter().enumerate() {
                if col < ligature_end {
                    continue;
                }
                let adapted = crate::palette::adapt_to_viewer(cell, pane.source.as_ref());
                let cell = adapted.as_ref();
                // Blanks contribute no glyph.
                let ch = cell.ch;
                let selection_fg = selection.as_ref().and_then(|(range, fg)| {
                    range.contains(&col).then_some(*fg)
                });
                if ch == ' ' || ch == '\0' {
                    continue;
                }
                // SGR 8(conceal) — 배경은 위 패스에서 칠했고 글리프만 생략.
                // statusline 의 세션 id 마커가 이 플래그로 화면에서 숨는다.
                if cell.hidden {
                    continue;
                }
                // Box Drawing(U+2500..257F)과 Block Elements(U+2580..259F)는
                // 폰트 글리프 대신 GPU 사각형으로 — 글리프는 advance 폭까지만
                // 그려서 칸이 그보다 넓으면 이웃 칸과 틈이 남는다(표 가로줄이
                // 점선이 되고, 반칸 블록으로 짠 학생 도트가 찢어진다). 선은
                // `box_line_rects`(px), 면은 `block_rects`(비율). 혼합 굵기
                // 교차처럼 안 다루는 글자만 폰트로 떨어진다.
                if ('\u{2500}'..='\u{259F}').contains(&ch) {
                    let mut fg = selection_fg.unwrap_or_else(|| pal.cell_fg_cached(cell, pane.default_fg, &mut mapped));
                    fg[3] = apply_text_opacity(fg[3], pane.text_opacity);
                    let lin = srgb_rgba_to_linear(fg);
                    let cx = pane.origin_px.0 + col as f32 * cell_w_px;
                    let cy = pane.origin_px.1 + r as f32 * cell_h_px;
                    let chrome = &mut *out;
                    let mut put = |x0: f32, y0: f32, x1: f32, y1: f32, alpha: f32| {
                        let mut c = lin;
                        c[3] *= alpha;
                        chrome.push(CellInstance {
                            cell_px: [cx + x0, cy + y0, x1 - x0, y1 - y0],
                            uv_min: Atlas::SOLID_UV,
                            uv_max: Atlas::SOLID_UV,
                            fg_rgba: c,
                            ..Default::default()
                        });
                    };
                    if crate::geometry::box_line_rects(ch, cell_w_px, cell_h_px, &mut put) {
                        continue;
                    }
                    if let Some(rects) = crate::geometry::block_rects(ch) {
                        for &(x0, y0, x1, y1, alpha) in rects {
                            put(
                                x0 * cell_w_px,
                                y0 * cell_h_px,
                                x1 * cell_w_px,
                                y1 * cell_h_px,
                                alpha,
                            );
                        }
                        continue;
                    }
                }
                let cell_x = pane.origin_px.0 + col as f32 * cell_w_px;
                let cell_y = pane.origin_px.1 + r as f32 * cell_h_px;
                let mut fg = selection_fg.unwrap_or_else(|| pal.cell_fg_cached(cell, pane.default_fg, &mut mapped));
                if selection_fg.is_none() && pane.links.iter().any(|l| {
                    l.row as usize == r
                        && (col as u16) >= l.col_start
                        && (col as u16) < l.col_end
                }) {
                    fg = LINK_BLUE;
                }
                fg[3] = apply_text_opacity(fg[3], pane.text_opacity);
                if ligatures.peek().is_some_and(|liga| liga.columns.start == col) {
                    let liga = ligatures.next().unwrap();
                    let span = liga.columns.len() as f32 * cell_w_px;
                    let baseline = cell_y + cell_h_px * 0.78;
                    let drawn = self.ligature_cache.as_mut().and_then(|cache| {
                        cache.draw(
                            (&mut self.atlas, &self.device, &self.queue, &self.shaper),
                            out, liga, pane_size_px, (cell_x, baseline), span, srgb_rgba_to_linear(fg),
                        )
                    });
                    if let Some(right) = drawn {
                        glyph_right = right;
                        ligature_end = liga.columns.end;
                        continue;
                    }
                }
                let icon = is_icon_codepoint(ch as u32);
                if icon {
                    // Ghostty-style fit-to-cell, done CRISP: scale
                    // happens at raster time, never on a finished
                    // bitmap. Two-pass — probe-bake at cell height
                    // to read the glyph's natural bbox, compute the
                    // size that lands the bbox at ~0.82 of the cell
                    // height, then re-bake natively at that size.
                    // Both bakes are atlas-cached so it's one-time
                    // per glyph. The final bitmap is sharp because
                    // swash rasterized the outline at the target
                    // size directly.
                    let target_h = cell_h_px * 0.82;
                    let probe_size = cell_h_px.round().max(1.0) as u32;
                    let probe = self.atlas.get_or_bake(
                        &self.device,
                        &self.queue,
                        &mut self.shaper,
                        GlyphKey { ch, bold: cell.bold && self.typography.bold, italic: cell.italic && self.typography.italic, size_px: probe_size, font: 0 },
                    );
                    if let Some(p) = probe {
                        if p.px_h > 0 {
                            let mut final_size =
                                (probe_size as f32 * target_h / p.px_h as f32).round();
                            // Guard the width: scale down if the
                            // glyph would exceed ~1.9 cells.
                            let projected_w = p.px_w as f32
                                * (final_size / probe_size as f32);
                            let max_w = cell_w_px * 1.9;
                            if projected_w > max_w {
                                final_size *= max_w / projected_w;
                            }
                            let final_size = (final_size.round() as u32).max(1);
                            let entry = self.atlas.get_or_bake(
                                &self.device,
                                &self.queue,
                                &mut self.shaper,
                                GlyphKey { ch, bold: cell.bold && self.typography.bold, italic: cell.italic && self.typography.italic, size_px: final_size, font: 0 },
                            );
                            if let Some(e) = entry {
                                let x = cell_x + (cell_w_px - e.px_w as f32) * 0.5;
                                let y = cell_y + (cell_h_px - e.px_h as f32) * 0.5;
                                out.push(CellInstance {
                                    cell_px: [x, y, e.px_w as f32, e.px_h as f32],
                                    uv_min: e.uv_min,
                                    uv_max: e.uv_max,
                                    fg_rgba: srgb_rgba_to_linear(fg),
                                    ..Default::default()
                                });
                            }
                        }
                    }
                    continue;
                }
                let key = GlyphKey {
                    ch,
                    bold: cell.bold && self.typography.bold,
                    italic: cell.italic && self.typography.italic,
                    size_px: pane_size_px,
                    font: 0,
                };
                let Some(entry) = self.atlas.get_or_bake(
                    &self.device,
                    &self.queue,
                    &mut self.shaper,
                    key,
                ) else {
                    continue;
                };
                let baseline_y = cell_y + self.cell_baseline * self.scale * pane.font_scale;
                if entry.is_color {
                    // Color emoji: the atlas holds a verbatim RGBA
                    // bitmap. Fit it into a 2-cell box (emoji read as
                    // full-width) keeping aspect, never upscaling past
                    // native, and center it in the row. FLAG_COLOR
                    // tells the shader to sample the texture directly
                    // instead of fg × coverage.
                    let span_w = cell_w_px * 2.0;
                    let gw0 = entry.px_w as f32;
                    let gh0 = entry.px_h as f32;
                    let fit = (span_w / gw0).min(cell_h_px / gh0).min(1.0);
                    let gw = gw0 * fit;
                    let gh = gh0 * fit;
                    let x = cell_x + (span_w - gw) * 0.5;
                    let y = cell_y + (cell_h_px - gh) * 0.5;
                    glyph_right = x + gw;
                    out.push(CellInstance {
                        cell_px: [x, y, gw, gh],
                        uv_min: entry.uv_min,
                        uv_max: entry.uv_max,
                        fg_rgba: srgb_rgba_to_linear(fg),
                        flags: CellInstance::FLAG_COLOR,
                        ..Default::default()
                    });
                    continue;
                }
                if is_wide_char(ch) {
                    // Fit the glyph into its 2-cell box. Scale down
                    // (keeping aspect) only if it overflows, then
                    // center horizontally so syllables sit on the
                    // grid instead of bleeding into the next cell.
                    let span_w = cell_w_px * 2.0;
                    let gw0 = entry.px_w as f32;
                    let scale_fit = if gw0 > span_w { span_w / gw0 } else { 1.0 };
                    let gw = gw0 * scale_fit;
                    let gh = entry.px_h as f32 * scale_fit;
                    let x = cell_x + (span_w - gw) * 0.5;
                    let y = baseline_y - entry.bearing_y as f32 * scale_fit;
                    glyph_right = x + gw;
                    out.push(CellInstance {
                        cell_px: [x, y, gw, gh],
                        uv_min: entry.uv_min,
                        uv_max: entry.uv_max,
                        fg_rgba: srgb_rgba_to_linear(fg),
                        ..Default::default()
                    });
                } else {
                    // An oversized ambiguous-width glyph is slid into the
                    // blank columns beside it. A column counts as free only
                    // when it really exists — past the row's end there is
                    // nothing to borrow and the spill would cross into the
                    // neighbouring pane — and only up to where the previous
                    // glyph already reaches, so `① ②잠금` cannot have the ②
                    // slide left onto the ①.
                    let room_right = match row.get(col + 1) {
                        Some(n) if matches!(n.ch, ' ' | '\0') => cell_w_px,
                        _ => 0.0,
                    };
                    let room_left = match col.checked_sub(1).and_then(|c| row.get(c)) {
                        Some(p) if matches!(p.ch, ' ' | '\0') => {
                            cell_w_px.min((cell_x - glyph_right).max(0.0))
                        }
                        _ => 0.0,
                    };
                    let rect = fit_cell_glyph(
                        &entry, cell_x, baseline_y, cell_w_px, room_left, room_right,
                    );
                    glyph_right = rect[0] + rect[2];
                    out.push(CellInstance {
                        cell_px: rect,
                        uv_min: entry.uv_min,
                        uv_max: entry.uv_max,
                        fg_rgba: srgb_rgba_to_linear(fg),
                        ..Default::default()
                    });
                }
            }
        }
    }

    /// 이번 장을 그려 낸다. `overlay` 는 같은 장에 호스트가 얹을 패스다 — 셀·크롬을 다 그린 뒤, 자기 캡처와
    /// present 앞에 불린다.
    pub fn render<'a>(
        &mut self,
        time_secs: f32,
        chrome_changed: bool,
        overlay: impl FnOnce(&wgpu::Device, &wgpu::Queue, &mut wgpu::CommandEncoder, &wgpu::Texture, &wgpu::TextureView, wgpu::TextureFormat) + 'a,
    ) -> Result<usize> {
        self.render_scenes(time_secs, chrome_changed, Scenes { over: Some(Box::new(overlay)), ..Default::default() })
    }

    /// [`render`](Self::render) 에 더해, 바탕을 그린 뒤 떠 있는 층(`begin_layer`)을 그리기 전에 `between` 을 부른다.
    /// 본판의 비가 여기다 — 맨 위에 얹으면 연 그림 카드와 메뉴 위로도 비가 내린다. `between` 이 받는 표면에는 떠 있는 것이 아직 없다.
    pub fn render_between<'a>(
        &mut self,
        time_secs: f32,
        chrome_changed: bool,
        between: impl FnOnce(&wgpu::Device, &wgpu::Queue, &mut wgpu::CommandEncoder, &wgpu::Texture, &wgpu::TextureView, wgpu::TextureFormat) + 'a,
        overlay: impl FnOnce(&wgpu::Device, &wgpu::Queue, &mut wgpu::CommandEncoder, &wgpu::Texture, &wgpu::TextureView, wgpu::TextureFormat) + 'a,
    ) -> Result<usize> {
        let scenes = Scenes { between: Some(Box::new(between)), over: Some(Box::new(overlay)), ..Default::default() };
        self.render_scenes(time_secs, chrome_changed, scenes)
    }

    /// 호스트가 그린 배경 위에도 기존 크롬·글자와 자기 캡처를 쓸 수 있게 한다.
    /// 배경 패스가 그 장의 표면을 초기화한다.
    pub fn render_with_underlay<'a>(
        &mut self,
        time_secs: f32,
        chrome_changed: bool,
        underlay: impl FnOnce(&wgpu::Device, &wgpu::Queue, &mut wgpu::CommandEncoder, &wgpu::Texture, &wgpu::TextureView, wgpu::TextureFormat) + 'a,
    ) -> Result<usize> {
        self.render_scenes(time_secs, chrome_changed, Scenes { under: Some(Box::new(underlay)), ..Default::default() })
    }

    /// 마지막 장의 떠 있는 층만 `view` 위에 다시 그린다 — 호스트가 바탕 사진 위에 자기 패스만 새로 그린 장을 마무리할 때.
    pub fn draw_raised(&self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView) {
        let count = self.chrome.len() as u32;
        if let Some(raised) = self.raised.filter(|at| *at < count) {
            self.draw_span(&mut Self::pass(encoder, view, wgpu::LoadOp::Load), raised, count);
        }
    }

    fn pass<'e>(encoder: &'e mut wgpu::CommandEncoder, view: &wgpu::TextureView, load: wgpu::LoadOp<wgpu::Color>) -> wgpu::RenderPass<'e> {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("kasaterm gpu pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    /// chrome `from..to` 와 그 사이에 걸린 그림·아이콘을 그린다.
    fn draw_span<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, from: u32, to: u32) {
        let n_img = self.image_quads.len();
        // Chrome is one big instance buffer, but images and icons each
        // need their own texture bound, so they can't ride in it. Instead
        // of giving them fixed layers under/over the whole chrome pass, we
        // cut the chrome at each quad's watermark and drop the quad in
        // there — an icon queued before a panel ends up under that panel,
        // and one queued after ends up on top, which is what every caller
        // already assumes when it draws a cover over something.
        let mut ordered: Vec<(u32, u32, &String, Option<[u32; 4]>)> = self
            .image_quads
            .iter()
            .enumerate()
            .map(|(i, (id, _, wm, clip))| (*wm, i as u32, id, *clip))
            .chain(
                self.icon_quads
                    .iter()
                    .enumerate()
                    .map(|(j, (id, _, wm, clip))| (*wm, (n_img + j) as u32, id, *clip)),
            )
            .collect();
        // Stable so quads with the same watermark keep queue order — that
        // is the case for an icon drawn right on top of an image.
        ordered.retain(|(wm, ..)| (from == 0 || *wm > from) && (to >= self.chrome.len() as u32 || *wm <= to));
        ordered.sort_by_key(|(wm, ..)| *wm);
        // 클립 세그먼트. `clip_runs` 는 `(chrome 인덱스, 그 뒤로 유효한 클립)` 이
        // 오름차순으로 들어 있고, 여기서 그 경계마다 chrome 패스를 끊어
        // `set_scissor_rect` 를 갈아 끼운다.
        //
        // ⚠️ fail-open: 스택이 안 닫힌 채로 프레임이 끝났으면 run 을 통째로
        // 버린다. 최악이 「오늘과 똑같은 그림」이어야지 「화면 절반 실종」이면
        // 안 된다 — 클립 하나 안 닫은 실수가 앱을 못 쓰게 만들면 안 된다.
        let runs: &[(u32, Option<[u32; 4]>)] = if self.clip_stack.is_empty() {
            &self.clip_runs
        } else {
            eprintln!(
                "[clip] 프레임이 끝났는데 클립 {}개가 안 닫혔다 — 이 프레임은 클립 없이 그린다",
                self.clip_stack.len()
            );
            &[]
        };
        let (full_w, full_h) = (self.config.width, self.config.height);
        let mut drawn = from;
        if let Some(backdrop) = self.backdrop_pipeline.as_ref().filter(|_| from == 0 && self.backdrop_end > 0) {
            self.pipeline.bind(pass, &self.bind_group);
            pass.set_pipeline(backdrop);
            self.pipeline.draw_instances(pass, 0, self.backdrop_end);
            drawn = self.backdrop_end;
        }
        let mut run_i = 0usize;
        let mut cur: Option<[u32; 4]> = None;
        // 한 세그먼트를 그리기 직전마다 그 세그먼트의 시저를 정한다. 「클립이 바뀔 때만
        // 세운다」로 하면 한 번 세운 사각형이 되돌려지지 않아 그 뒤 전부가 거기 갇히는
        // 사고가 났다 — 그래서 견주는 것은 클립이 아니라 패스에 실제로 세워 둔 사각형이다.
        // 셀 파이프라인도 이미지가 갈아 끼우기 전까지는 다시 세우지 않는다.
        let mut scissor_set: Option<[u32; 4]> = None;
        let mut chrome_bound = false;
        macro_rules! scissor {
            ($c:expr) => {{
                let want = match $c {
                    Some(rect) => rect,
                    None => [0, 0, full_w, full_h],
                };
                if scissor_set != Some(want) {
                    pass.set_scissor_rect(want[0], want[1], want[2], want[3]);
                    scissor_set = Some(want);
                }
            }};
        }
        macro_rules! flush_chrome {
            ($upto:expr) => {{
                let upto: u32 = $upto;
                while drawn < upto {
                    while run_i < runs.len() && runs[run_i].0 <= drawn {
                        cur = runs[run_i].1;
                        run_i += 1;
                    }
                    // 다음 경계까지가 이번 세그먼트. 위에서 `<= drawn` 을 다
                    // 소비했으므로 남은 run 의 인덱스는 반드시 `drawn` 보다 커
                    // 세그먼트가 비지 않는다(무한루프 방지).
                    let seg_end =
                        runs.get(run_i).map(|(i, _)| (*i).min(upto)).unwrap_or(upto);
                    // 빈 클립은 그리기 자체를 건너뛴다 — 0 크기 시저를 세우느니
                    // draw call 을 안 내는 편이 싸고 검증도 명확하다.
                    if !matches!(cur, Some([_, _, 0, _]) | Some([_, _, _, 0])) && seg_end > drawn {
                        scissor!(cur);
                        if !chrome_bound {
                            self.pipeline.bind(pass, &self.bind_group);
                            chrome_bound = true;
                        }
                        self.pipeline.draw_instances(pass, drawn, seg_end);
                    }
                    drawn = seg_end;
                }
            }};
        }
        for (wm, buf_idx, id, qclip) in ordered {
            flush_chrome!(wm.min(to));
            if let Some(entry) = self.images.get(id) {
                // 이미지·아이콘은 자기가 큐잉될 때의 클립을 들고 다닌다.
                // chrome 인덱스로 되짚으면 같은 워터마크에 여러 run 이 붙었을 때
                // 어느 쪽인지 못 가른다.
                if !matches!(qclip, Some([_, _, 0, _]) | Some([_, _, _, 0])) {
                    scissor!(qclip);
                    self.image_pipeline
                        .draw_at(pass, &entry.bind_group, buf_idx);
                    chrome_bound = false;
                }
            }
        }
        flush_chrome!(to);
        if std::env::var_os("KASATERM_CLIP_DEBUG").is_some() {
            eprintln!(
                "[clip] 인스턴스 {from}..{to} · 세그먼트 {} · runs {:?}",
                runs.len() + 1,
                runs
            );
        }
    }

    fn render_scenes(&mut self, time_secs: f32, chrome_changed: bool, scenes: Scenes<'_>) -> Result<usize> {
        // Re-apply P3 colorspace before every drawable. wgpu's Metal HAL
        // doesn't touch this, but in practice the byte we read off the
        // panel ended up matching plain sRGB (255,0,0 measured as
        // 255,0,0 not the P3-wider 234,51,35 ghostty produces). Setting
        // it once at init wasn't enough on macOS 26.3 — possibly because
        // the layer's pixelFormat / drawableSize reconfig drops the tag.
        // Setting it every frame is cheap (one selector call) and keeps
        // the wider gamut sticky frame-to-frame.
        #[cfg(target_os = "macos")]
        if !self.p3_root_owned {
            // Legacy `RawHandle` path: wgpu owns the layer and creates it as
            // a sublayer that macOS won't color-manage. Re-apply / re-promote
            // every frame as a (mostly ineffective) workaround.
            apply_p3_via_hal(&self.surface);
            unsafe {
                reapply_p3(self.window.as_ref());
                promote_metal_layer_to_root(self.window.as_ref(), &self.surface);
            }
        } else {
            // P3_ROOT mode: we own the metal layer, but wgpu's
            // `surface.configure()` calls `setPixelFormat` / `setDevice` on
            // it which can quietly drop the Display P3 tag. Re-apply via the
            // hal handle every frame — same cheap setColorspace selector as
            // `apply_p3_via_hal`, just targeting the layer wgpu now reports
            // (which IS our root layer in this mode).
            apply_p3_via_hal(&self.surface);
        }
        // Advance the working-bar sweep on the GPU every present (cheap
        // offset write). When chrome is unchanged — a bar-only frame while a
        // pane is busy — skip re-uploading the instance buffers entirely, so a
        // working pane costs one uniform write + the draw, not a full chrome
        // rebuild. The cached instance buffer redraws as-is.
        // 텍스처를 먼저 받는다 — 못 받으면 아무것도 기록하지 않은 채 돌아간다(올리기는 이
        // 장의 인코더 안에 기록되므로, 반쯤 기록된 인코더를 버리면 그 올리기도 사라진다).
        self.settle_present();
        let frame = self.surface.get_current_texture()?;
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("kasaterm gpu encoder"),
            });
        self.pipeline.write_time_with(&mut encoder, &mut self.belt, time_secs);
        if chrome_changed {
            self.settle_layers();
        }
        let instance_count = self.chrome.len();
        if chrome_changed {
            self.pipeline
                .write_instances_with(&self.device, &mut encoder, &mut self.belt, &self.chrome);
            // Upload this frame's image + icon quads (images first, icons
            // appended) into one buffer. Buffer position is just storage —
            // the draw order comes from the watermarks below.
            if !self.image_quads.is_empty() || !self.icon_quads.is_empty() {
                self.image_scratch.clear();
                self.image_scratch
                    .extend(self.image_quads.iter().chain(self.icon_quads.iter()).map(|(_, inst, ..)| *inst));
                self.image_pipeline
                    .write_instances_with(&self.device, &mut encoder, &mut self.belt, &self.image_scratch);
            }
        }

        let Scenes { under, between, over } = scenes;
        let load = match under {
            Some(scene) => {
                scene(&self.device, &self.queue, &mut encoder, &frame.texture, &view, self.config.format);
                wgpu::LoadOp::Load
            }
            None => {
                // Raw sRGB bytes → non-sRGB target = shown verbatim, matching cells::default_bg().
                let b = self.palette.bg;
                let [r, g, b, a] = if self.backdrop_pipeline.is_some() {
                    let [r, g, b, a] = self.backdrop.color(b).map(|c| f64::from(c) / 255.0);
                    [r * a, g * a, b * a, a]
                } else if self.material {
                    [0.0; 4]
                } else {
                    [f64::from(b[0]) / 255.0, f64::from(b[1]) / 255.0, f64::from(b[2]) / 255.0, 1.0]
                };
                wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a })
            }
        };
        let count = instance_count as u32;
        let split = self.raised.filter(|_| between.is_some()).map_or(count, |at| at.min(count));
        self.draw_span(&mut Self::pass(&mut encoder, &view, load), 0, split);
        if let Some(scene) = between {
            scene(&self.device, &self.queue, &mut encoder, &frame.texture, &view, self.config.format);
        }
        if split < count {
            self.draw_raised(&mut encoder, &view);
        }
        if let Some(scene) = over {
            scene(&self.device, &self.queue, &mut encoder, &frame.texture, &view, self.config.format);
        }
        // Self-capture: copy the just-rendered frame into a buffer before
        // present, then read it back to a PNG. No OS screen-record permission
        // needed (screencapture is blocked in headless runs).
        let capture = self.capture_next.take();
        let cap = if capture.is_some() {
            let w = self.config.width;
            let h = self.config.height;
            // A pane capture only needs its pixels in the readback buffer, even on a 5K window.
            let (x, y, w, h) = capture_region(self.capture_crop.take(), w, h);
            let bpr = w.div_ceil(64) * 256; // align(w*4, 256)
            let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("capture readback"),
                size: (bpr * h) as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &frame.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &buf,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(bpr),
                        rows_per_image: Some(h),
                    },
                },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
            Some((buf, w, h, bpr))
        } else {
            None
        };
        self.belt.finish();
        self.belt_owed = true;
        let commands = encoder.finish();
        // 캡처는 바로 뒤에 그 장을 읽어 내므로 여기서 낸다.
        #[cfg(windows)]
        let left = match self.presenter.as_ref() {
            Some(p) if cap.is_none() => p.hand(commands, frame).err(),
            _ => Some((commands, frame)),
        };
        #[cfg(not(windows))]
        let left = Some((commands, frame));
        if let Some((commands, frame)) = left {
            self.queue.submit(Some(commands));
            frame.present();
        }
        if let (Some(path), Some((buf, w, h, bpr))) = (capture, cap) {
            buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
            let _ = self.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            });
            let bgra = matches!(
                self.config.format,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
            );
            let max_w = std::mem::take(&mut self.capture_max_w);
            let transparent = self.backdrop_pipeline.is_some() || self.material;
            {
                let data = buf.slice(..).get_mapped_range();
                let mut rgba = Vec::with_capacity((w * h * 4) as usize);
                for row in 0..h {
                    let s = (row * bpr) as usize;
                    let line = &data[s..s + (w * 4) as usize];
                    for px in line.chunks_exact(4) {
                        let (r, g, b) = if bgra { (px[2], px[1], px[0]) } else { (px[0], px[1], px[2]) };
                        let a = if transparent { px[3] } else { 255 };
                        if a == 0 || a == 255 {
                            rgba.extend_from_slice(&[r, g, b, a]);
                        } else {
                            // PNG stores straight alpha, unlike the window compositor.
                            let alpha = u16::from(a);
                            let straight = |c| ((u16::from(c) * 255 + alpha / 2) / alpha).min(255) as u8;
                            rgba.extend_from_slice(&[straight(r), straight(g), straight(b), a]);
                        }
                    }
                }
                let saved = if max_w > 0 && w > max_w {
                    let nh = ((h as u64 * max_w as u64) / w as u64).max(1) as u32;
                    let img = image::RgbaImage::from_raw(w, h, rgba)
                        .expect("readback contains four bytes per pixel");
                    let small = image::imageops::resize(
                        &img, max_w, nh, image::imageops::FilterType::Lanczos3,
                    );
                    save_rgba_png(&path, small.as_raw(), max_w, nh).map(|()| (max_w, nh))
                } else {
                    save_rgba_png(&path, &rgba, w, h).map(|()| (w, h))
                };
                match saved {
                    Ok((ow, oh)) => eprintln!("[capture] gpu readback → {path} ({ow}x{oh})"),
                    Err(e) => eprintln!("[capture] gpu png failed: {e}"),
                }
            }
            buf.unmap();
        }
        Ok(instance_count)
    }
}

fn capture_region(crop: Option<(u32, u32, u32, u32)>, w: u32, h: u32) -> (u32, u32, u32, u32) {
    let Some((x, y, width, height)) = crop else { return (0, 0, w, h) };
    let x = x.min(w.saturating_sub(1));
    let y = y.min(h.saturating_sub(1));
    (x, y, width.min(w - x).max(1), height.min(h - y).max(1))
}

#[cfg(test)]
mod capture_tests {
    use super::{BackdropTint, capture_region};

    #[test]
    fn backdrop_tint_only_changes_the_desktop_contribution() {
        let color = [64, 100, 144, 255];
        assert_eq!(BackdropTint::new(0, 100).color(color), color);
        assert_eq!(BackdropTint::new(50, 0).color(color), [64, 100, 144, 128]);
        assert_eq!(BackdropTint::new(50, -100).color(color), [32, 50, 72, 255]);
        assert_eq!(BackdropTint::new(50, 100).color(color), [160, 178, 200, 255]);
    }

    #[test]
    fn capture_keeps_the_origin_and_clips_to_the_drawable() {
        assert_eq!(capture_region(None, 5120, 2820), (0, 0, 5120, 2820));
        assert_eq!(capture_region(Some((67, 101, 1000, 1201)), 5120, 2820), (67, 101, 1000, 1201));
        assert_eq!(capture_region(Some((67, 101, 1000, 1201)), 120, 160), (67, 101, 53, 59));
        assert_eq!(capture_region(Some((500, 900, 1000, 1201)), 120, 160), (119, 159, 1, 1));
    }
}

#[cfg(test)]
mod pen_step_tests {
    use super::pen_step;

    #[test]
    fn wide_glyphs_keep_the_face_advance_up_to_one_em() {
        assert_eq!(pen_step('외', 17.3, 20.0), 17.3, "한글을 직접 싣는 UI 글꼴은 자기 폭");
        assert_eq!(pen_step('외', 24.0, 20.0), 20.0, "고정폭 두 칸은 1em 으로");
        assert_eq!(pen_step('외', 0.0, 20.0), 20.0, "전진 폭이 없으면 1em");
        assert_eq!(pen_step('a', 9.4, 20.0), 9.4);
    }
}

pub const ATLAS_SIZE: u32 = 2048;

/// Glyph supersampling factor for a render scale. Below Retina the logical
/// pixel size is too small to resolve a coverage mask cleanly, so bake at 2x
/// and let the Linear sampler downsample; Retina already has the pixels.
/// Must be re-evaluated on every DPI change, not just at startup — see
/// `Renderer::set_scale`.
pub fn oversample_for(scale: f32) -> u32 {
    if scale < 2.0 { 2 } else { 1 }
}

/// 칸 폭을 주 폰트의 자연 advance 보다 좁히는 비율. `KASATERM_CELL_TIGHTEN`.
///
/// 자간은 "칸 폭 − 글자 폭"이라, 글자를 안 건드리고 좁히려면 여기밖에 없다.
/// 한글은 두 칸을 쓰므로 칸을 1px 줄이면 한글 사이는 2px, 라틴은 1px 줄어
/// **한글이 두 배 속도로** 좁아진다 — 라틴 자간이 지나치게 붙기 전에 한글이
/// 먼저 제자리를 찾는다는 뜻이다. 칸이 글자보다 좁아지면 글자가 옆 칸을
/// 침범하므로 0.85 아래로는 못 내려간다.
pub fn cell_tighten() -> f32 {
    use std::sync::OnceLock;
    static T: OnceLock<f32> = OnceLock::new();
    *T.get_or_init(|| {
        std::env::var("KASATERM_CELL_TIGHTEN")
            .ok()
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(DEFAULT_CELL_TIGHTEN)
            .clamp(0.85, 1.0)
    })
}

/// 0.87 = JetBrains Mono 의 자연 칸(0.6em)에서 12% 조임. 눈으로 골랐다 —
/// 16px 칸에선 한글이 글자 단위로 흩어져 읽히고, 14px 에서 비로소 단어로
/// 뭉친다(한글 사이 8px→4px). 라틴은 4px→2px 인데 JetBrains 가 넓은 얼굴이라
/// 여전히 답답하지 않다. 글리프 잉크는 24px 로 셋 다 같다 — 칸만 좁아진다.
pub const DEFAULT_CELL_TIGHTEN: f32 = 0.87;

/// 칸 폭 계산의 **단 하나의 자리**. 부팅과 폰트 크기 변경이 서로 다른 식을
/// 쓰면 크기를 바꾸는 순간 조임이 풀린다(실제로 그랬다).
pub fn cell_w_for(shaper: &mut Shaper, size_px: f32) -> f32 {
    (shaper.cell_advance(size_px) * cell_tighten()).ceil().max(1.0)
}

/// A decoded image uploaded to its own wgpu texture. Kept alive (texture +
/// view) for as long as the pane shows it, since the bind group borrows the
/// view. Keyed by pane id in `GpuRenderer::images`.
pub struct ImageEntry {
    pub _texture: wgpu::Texture,
    pub _view: wgpu::TextureView,
    pub bind_group: wgpu::BindGroup,
    pub w: u32,
    pub h: u32,
}

/// One pane's slot in `render_frame`. Mirrors the data the existing
/// sugarloaf renderer carries through `PaneFrame` but trimmed to
/// what Phase 2a needs (background fills, fg color, and the wide
/// markers come back in 2b).
/// The URL currently under the mouse renders in this blue — both its glyphs
/// and its underline — so a hovered link reads like a hyperlink.
const LINK_BLUE: [u8; 4] = [0x0a, 0x84, 0xff, 0xff];
fn apply_text_opacity(alpha: u8, percent: u8) -> u8 {
    (u16::from(alpha) * u16::from(percent.min(100)) / 100) as u8
}

/// A pane's quads as `draw_cells` built them, and what they were built from.
struct PaneCells {
    look: PaneLook,
    rows: Vec<Vec<Cell>>,
    backgrounds: Vec<CellInstance>,
    glyphs: Vec<CellInstance>,
}

#[derive(PartialEq)]
struct PaneLook {
    origin_px: (f32, f32),
    font_scale: f32,
    text_opacity: u8,
    recede: Option<([u8; 4], u8)>,
    links: Vec<crate::CellSpan>,
    ligature_overlays: Option<LigatureOverlays>,
    default_fg: [u8; 4],
    source: Option<crate::palette::SourcePalette>,
    selection: Option<(crate::overlay::Selection, crate::overlay::SelectionStyle)>,
    palette: crate::palette::Palette,
    cell: (f32, f32),
    scale: f32,
    font_size_px: u32,
    atlas: u64,
}

pub struct PaneSlot<'a> {
    pub rows: &'a [Vec<Cell>],
    pub ligature_overlays: Option<&'a LigatureOverlays>,
    /// Pane top-left in physical pixels.
    pub origin_px: (f32, f32),
    /// Per-pane font multiplier. The shared cell metric (`cell_w`/`cell_h`)
    /// and font size are multiplied by this so one pane can render bigger/
    /// smaller than its neighbours without touching the BSP layout (which
    /// stays on the base cell). 1.0 = same as the rest of the UI.
    pub font_scale: f32,
    /// Percentage of glyph opacity to retain, including hyperlink underlines.
    pub text_opacity: u8,
    /// Pulls every painted background toward this colour, by percent.
    pub recede: Option<([u8; 4], u8)>,
    /// Cuts the pane's cells to this logical rect while its rows sit between two lines.
    pub clip: Option<(f32, f32, f32, f32)>,
    /// Clickable URL ranges in this pane's visible rows. Drawn as accent
    /// underlines (always-on hyperlink affordance) after the glyph pass.
    pub links: Vec<crate::CellSpan>,
    /// 이 pane 의 "기본 전경색" — tmux `window-style fg=<색>` 등가 pane 틴트.
    /// 테마 default fg 를 쓰는 셀만 이 색으로 풀리고 명시 색(ANSI/truecolor)은
    /// 그대로다. 무틴트 pane 은 `cells::default_fg()` 를 넣는다(셀당 추가 분기 0).
    pub default_fg: [u8; 4],
    /// 거울 pane 이면 원본 기기의 팔레트. 원본 배경·글자색과 같은 명시색을 보는 쪽
    /// 기본색으로 되돌린다(`cells::adapt_to_viewer`). 로컬 pane 은 None.
    pub source: Option<crate::palette::SourcePalette>,
    pub selection: Option<(crate::overlay::Selection, crate::overlay::SelectionStyle)>,
}

/// `KASATERM_CELL_PROBE=<문자>` — 그 문자를 담은 행이 **글리프 패스에 도달할 때**
/// 그 행의 셀 속성을 한 번 찍는다.
///
/// 왜 여기인가: "셀에 써넣었는데 화면에 없다"를 진단할 자리는 쓴 쪽이 아니라 **받는
/// 쪽**이다. 쓴 쪽 로그는 데이터가 들어갔다는 것만 말하고, 그 뒤 어디서 떨어졌는지는
/// 침묵한다(2026-08-05: 인레이가 자기 결과 문자열을 뱉는데도 픽셀엔 없었고, 그
/// 사이 구간이 통째로 안 보였다). 이 프로브는 `hidden`(SGR 8 — 글리프만 생략하고
/// 텍스트 추출엔 남아 하네스가 "그렸다"로 읽는다)·`bold`·`fg`·`bg`·`dim` 을 나란히
/// 찍으므로, 안 보이는 셀과 보이는 이웃을 **같은 줄에서** 대조할 수 있다.
///
/// 행당 한 번만(프레임마다 반복하면 로그가 흐른다).
pub fn probe_cell_row(r: usize, row: &[kasa_screen::Cell], dim: bool, font_scale: f32) {
    use std::collections::HashSet;
    use std::sync::{Mutex, OnceLock};
    static WANT: OnceLock<Option<String>> = OnceLock::new();
    static SEEN: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let Some(want) = WANT.get_or_init(|| std::env::var("KASATERM_CELL_PROBE").ok()).as_deref()
    else {
        return;
    };
    if want.is_empty() || !row.iter().any(|c| want.contains(c.ch)) {
        return;
    }
    let text: String = row.iter().map(|c| c.ch).collect();
    // 호출 순번을 키와 출력에 함께 싣는다 — 한 프레임에 `draw_cells` 가 두 번
    // 불리고 나중 것이 앞의 것을 덮으면, 순번 없이는 그 사실이 로그에서 안 보인다.
    let pass = DRAW_CELLS_CALLS.load(std::sync::atomic::Ordering::Relaxed);
    let key = format!("{pass}:{r}:{}", text.trim_end());
    if !SEEN.get_or_init(Default::default).lock().is_ok_and(|mut s| s.insert(key)) {
        return;
    }
    eprintln!(
        "[cell-probe] call#{pass} row {r} dim={dim} font_scale={font_scale} → {:?}",
        text.trim_end()
    );
    for (col, c) in row.iter().enumerate() {
        if matches!(c.ch, ' ' | '\0') {
            continue;
        }
        eprintln!(
            "  col {col:>3} {:?} bold={} hidden={} dim={} inverse={} fg={:?} bg={:?}",
            c.ch, c.bold, c.hidden, c.dim, c.inverse, c.fg, c.bg
        );
    }
}

/// `draw_cells` 진입 횟수 — `probe_cell_row` 가 "몇 번째 호출의 그리드인가"를 찍는다.
pub static DRAW_CELLS_CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Encode RGBA8 pixels to a PNG file. Used by the GPU self-capture path. Uses
/// the `image` crate (available on every target; `png` is Windows-only here).
pub fn save_rgba_png(path: &str, rgba: &[u8], w: u32, h: u32) -> std::io::Result<()> {
    image::save_buffer(path, rgba, w, h, image::ExtendedColorType::Rgba8)
        .map_err(|e| std::io::Error::other(e.to_string()))
}

/// Place a **single-column** glyph, keeping its natural size whenever the
/// columns beside it leave room. `room_left`/`room_right` are how many px of
/// blank the caller is willing to lend. Returns `[x, y, w, h]` in physical px.
///
/// East Asian **Ambiguous** codepoints (①②③, Ⅰ Ⅱ, ⓐ …) are counted as one
/// column by the grid — `unicode_width` says 1 and alacritty agrees — but no
/// monospace face in the chain carries them, so the fallback that does is a CJK
/// font that rasters them **full-width** (measured: D2Coding gives `①` exactly
/// 2× the advance of `A`). Drawn unguarded they ran over their neighbour:
/// `⑤브릿지` had the ⑤ sitting on top of the 브.
///
/// Widening the grid instead (adding the block to `is_wide_char`) is the wrong
/// half of the fix — the parser still advances one column, so every glyph after
/// it would sit a cell off. Shrinking to one cell is the other wrong fix: a lone
/// stunted ⑤ beside full-size ①②③④ reads worse than the overlap did.
///
/// So the glyph is *slid* rather than resized. It holds its natural position
/// until it would spill onto a real character, then backs off into whatever
/// blank the caller lent — `판정 ⑤브릿지` borrows the space to its left, `① ② ③`
/// the one to its right. Only a glyph boxed in on both sides scales, and it
/// keeps its aspect ratio. Glyphs that fit their own cell take the untouched
/// bearing path, so ASCII and every well-behaved monospace glyph render exactly
/// as before.
pub fn fit_cell_glyph(
    entry: &AtlasEntry,
    cell_x: f32,
    baseline_y: f32,
    cell_w: f32,
    room_left: f32,
    room_right: f32,
) -> [f32; 4] {
    let gw = entry.px_w as f32;
    let y = baseline_y - entry.bearing_y as f32;
    if gw <= cell_w {
        return [cell_x + entry.bearing_x as f32, y, gw, entry.px_h as f32];
    }
    let lo = cell_x - room_left;
    let hi = cell_x + cell_w + room_right;
    if gw <= hi - lo {
        let x = (cell_x + entry.bearing_x as f32).min(hi - gw).max(lo);
        return [x, y, gw, entry.px_h as f32];
    }
    // 양쪽이 막혀도 절반까지 쪼그라들게 두지는 않는다. 자리에 정확히 맞춰
    // 줄이면 `①②잠금` 의 ② 가 아래첨자처럼 혼자 작아지는데, 그 모습은
    // 겹침보다 못생겼다는 판정이 이미 났다("크기비율그대로 수정안돼?").
    // 하한에서 남는 넘침은 빌린 자리 한가운데를 기준으로 좌우 반씩 흘린다 —
    // monospace 이웃은 잉크가 칸을 꽉 채우지 않아 그 여백이 대부분을 먹고,
    // 한쪽으로 몰아줄 때처럼 이웃 글자를 파고들지 않는다.
    // 상한을 비율이 아니라 **넘침 폭**으로 건다: 비율 하한(예: 0.78배)을
    // 두면 3칸짜리 폴백 글리프가 2.3칸으로 앉아 이웃을 통째로 덮는다.
    // 실측 — 원문자 잉크는 1.79칸이라 이 상한에서 0.78배로 앉는다(절반보다
    // 훨씬 크다). 병적으로 넓은 글리프만 계속 크게 줄어든다.
    let gwf = gw.min(hi - lo + cell_w * 0.4);
    let fit = gwf / gw;
    [
        (lo + hi - gwf) * 0.5,
        baseline_y - entry.bearing_y as f32 * fit,
        gwf,
        entry.px_h as f32 * fit,
    ]
}

/// Nerd Font / symbol icon codepoint ranges that should be scaled to
/// fill the cell rather than rendered at the text font size. Mirrors
/// the ranges Ghostty constrains: BMP Private Use Area (where most
/// Nerd Font icons live), both supplementary PUA planes, and the
/// Misc-Technical block that carries powerline-adjacent symbols.
/// East Asian Wide / Fullwidth — these occupy two terminal cells.
/// alacritty fills the right half with an empty cell (skipped in the
/// glyph pass), so the glyph itself has to be fit into a 2-cell box.
/// The bundled Hangul fallback font rasters at its own natural advance,
/// which does not match the primary monospace font's `cell_w`; without
/// this the syllable drifts into / overlaps its neighbour ("출력 한글
/// 깨짐"). sugarloaf gets this for free because cosmic_text shapes onto
/// the monospace grid.
/// 편집기 격자에서 이 텍스트가 차지하는 칸 수. 캐럿 x·선택 밴드·괄호 강조·
/// 들여쓰기 가이드가 전부 이 하나로 좌표를 얻으므로, 그리는 쪽
/// (`draw_editor_cells`)과 칸 세는 규칙이 갈릴 수 없다.
pub fn cell_cols(text: &str) -> usize {
    text.chars()
        .map(|c| 1 + usize::from(is_wide_char(c)))
        .sum()
}

/// 비례 배치 글에서 글자 하나가 펜을 미는 거리(px). 넓은 글자(CJK)는 글꼴이 정한 전진 폭을 쓰되 전각 한 칸(1em)을 넘기지 않는다.
/// 고정폭 얼굴은 한글에 두 칸(≈1.2em)을 주므로 1em 으로 줄인다. 한글을 직접 싣는 UI 글꼴은 자기 폭이 1em 보다 좁은데
/// (Apple SD Gothic Neo 0.865em), 1em 으로 늘리면 글자마다 0.135em 이 벌어져 「외 형」처럼 읽혔다(2026-12-15).
/// 글자마다 잉크 폭으로 좁히지는 않는다 — 잉크가 좁은 글자 뒤는 붙고 넓은 글자 뒤는 떠서 낱말이 끊겨 보인다
/// (「개인사이오닉」이 `개인사 이오 닉`). 한글 글꼴은 음절마다 같은 전진 폭을 주므로 이 규칙은 고르게 남는다.
pub fn pen_step(ch: char, advance: f32, size_px: f32) -> f32 {
    if is_wide_char(ch) {
        if advance > 0.0 { advance.min(size_px) } else { size_px }
    } else {
        advance
    }
}

pub fn is_wide_char(ch: char) -> bool {
    let cp = ch as u32;
    matches!(cp,
        0x1100..=0x115F        // Hangul Jamo
        | 0x2E80..=0x303E      // CJK Radicals, Kangxi, CJK Symbols
        | 0x3041..=0x33FF      // Kana, CJK enclosed/compat
        | 0x3400..=0x4DBF      // CJK Ext A
        | 0x4E00..=0x9FFF      // CJK Unified
        | 0xA000..=0xA4CF      // Yi
        | 0xAC00..=0xD7A3      // Hangul Syllables
        | 0xF900..=0xFAFF      // CJK Compatibility Ideographs
        | 0xFE30..=0xFE4F      // CJK Compatibility Forms
        | 0xFF00..=0xFF60      // Fullwidth Forms
        | 0xFFE0..=0xFFE6      // Fullwidth signs
    ) || cp >= 0x20000          // CJK Ext B and beyond
}

pub fn is_icon_codepoint(cp: u32) -> bool {
    // Only Private-Use-Area Nerd Font icons get the fit-to-cell
    // enlargement — these are the statusline glyphs (server, git
    // branch, folder, gauge, …) that D2Coding designs small. Other
    // symbol blocks are left alone on purpose:
    //   - box drawing (2500..257F) must align to cell edges
    //   - Misc-Technical (2300..23FF, the bypass ▶ chevron) and
    //     misc arrows (2B00..2BFF) already read at the right size;
    //     enlarging them made bypass look oversized (user feedback).
    (0xE000..=0xF8FF).contains(&cp)        // BMP PUA — Nerd icons
        || (0xF0000..=0xFFFFD).contains(&cp)   // Supplementary PUA-A
        || (0x100000..=0x10FFFD).contains(&cp) // Supplementary PUA-B
}

/// Normalize u8 RGBA to 0..1 with NO colour-space conversion. The
/// Source colours are authored in sRGB. The CAMetalLayer is tagged with
/// the Display P3 colorspace (`patch_p3_colorspace_safe`), so the bytes
/// we write are interpreted as P3-encoded by macOS at scan-out. To
/// actually USE the wider gamut we have to remap sRGB → linear sRGB →
/// linear P3 → P3-encoded here (chromaticity-preserving primary
/// transform) — without this remap an sRGB-pure-red byte stays at its
/// sRGB chromaticity inside the P3 container ("same look as before").
/// With the remap, sRGB primaries get pushed out toward the P3 gamut
/// edge for the punchier reds / greens ghostty / Rio default to.
///
/// Alpha is left untouched. The framebuffer is non-sRGB Unorm, so the
/// hardware alpha blend happens in encoded P3 space — slightly bolder
/// text, matching the previous "gamma-space blending" we shipped.
/// Source colours are authored in sRGB byte triples (ANSI palette,
/// truecolor SGR, theme tokens). CAMetalLayer is tagged Display P3, so
/// the EXACT bytes we write get reinterpreted by macOS as P3-encoded —
/// which means sRGB pure red (255,0,0) renders at the WIDER P3 pure red
/// chromaticity. That's the free saturation boost ghostty / Rio rely on:
/// "no transform, just tag the layer". Doing the matrix sRGB→P3 here
/// would CANCEL the boost (it would map sRGB pure red to its sRGB-inside-
/// P3 chromaticity, i.e. same visual as before). Alpha is byte-divided.
#[inline]
pub fn srgb_rgba_to_linear(rgba: [u8; 4]) -> [f32; 4] {
    [
        rgba[0] as f32 / 255.0,
        rgba[1] as f32 / 255.0,
        rgba[2] as f32 / 255.0,
        rgba[3] as f32 / 255.0,
    ]
}

/// Text rendering knobs (text_gamma, text_contrast). WezTerm-style
/// `text_gamma>1.0` bends the glyph alpha mask so antialiased mid-tones
/// land more opaque — crisper text without changing the source colour.
/// `text_contrast` is an extra multiplier on top. Both readable from env
/// at startup so a user can tune without rebuilding.
pub fn text_render_knobs() -> (f32, f32, f32) {
    // gamma 1.0 = legacy linear alpha mask. Anything above sharpens but
    // also makes text feel "lifted / airy"; 1.0 stays grounded.
    let gamma = std::env::var("KASATERM_TEXT_GAMMA")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.0_f32)
        .max(0.1);
    // 1.0 baseline — let the rendering pipeline pass alpha through
    // unchanged. The user wants knobs flat by default so the only
    // colour-shaping layer is the palette + P3 matrix.
    let contrast = std::env::var("KASATERM_TEXT_CONTRAST")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.0_f32)
        .max(0.1);
    // Saturation 1.0 default = passthrough. Bumping shifts perceived
    // hue slightly even with luma preservation (claude code's # comment
    // green drifted to chartreuse at 1.5). Source bytes go through
    // unchanged unless user dials this up.
    let sat = std::env::var("KASATERM_COLOR_SAT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.0_f32)
        .max(0.0);
    (gamma, contrast, sat)
}

/// The native fit corresponds to the cell-slot fit/anchor contract sent to viewers.
pub fn fit_terminal_art(
    rect: (f32, f32, f32, f32),
    image: (u32, u32),
    scale: f32,
    foreground: bool,
) -> (f32, f32, f32, f32) {
    let (x, y, w, h) = rect;
    let (iw, ih) = (image.0.max(1) as f32, image.1.max(1) as f32);
    let fit = (w / iw).min(h / ih);
    let fit = if foreground {
        fit
    } else {
        fit.min(1.0 / scale.max(0.01))
    };
    let (dw, dh) = (iw * fit, ih * fit);
    (
        x + (w - dw) * 0.5,
        y + (h - dh) * if foreground { 1.0 } else { 0.5 },
        dw,
        dh,
    )
}

