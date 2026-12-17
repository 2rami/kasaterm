//! wgpu pipeline that draws one quad per cell instance.
//!
//! Caller fills a slice of `CellInstance`, uploads it via
//! `Pipeline::write_instances`, then issues `Pipeline::draw` inside
//! its own render pass. The pipeline owns the WGSL module, the bind
//! group layout, and a growable instance buffer; the atlas and
//! uniforms are passed in per-frame so the pipeline doesn't tie
//! itself to a single atlas instance.

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, Pod, Zeroable)]
pub struct CellInstance {
    /// Cell quad in physical pixels: x, y, w, h. Top-left origin.
    pub cell_px: [f32; 4],
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub fg_rgba: [f32; 4],
    /// Bit 0 set = sample the atlas as a verbatim color bitmap (emoji)
    /// instead of multiplying the fg colour through a coverage mask.
    /// `u32` (not bool) so the type is GPU-uploadable and 4-byte aligned.
    pub flags: u32,
    /// Pad the instance back to a 16-byte multiple. bytemuck::Pod forbids
    /// implicit tail padding, so the gap is named.
    pub _pad: [u32; 3],
}

impl CellInstance {
    pub const FLAG_COLOR: u32 = 1;
    pub const FLAG_COLOR_PICKER: u32 = 32;
    pub const FLAG_PICKER_HUE: u32 = 64;
    pub const FLAG_ROUNDED_RECT: u32 = 32 | 128;

    pub fn rounded_rect_flags(radius_px: f32, stroke_px: f32) -> u32 {
        Self::FLAG_ROUNDED_RECT
            | ((radius_px.max(0.0) * 2.0).round().min(1023.0) as u32) << 8
            | ((stroke_px.max(0.0) * 4.0).round().min(255.0) as u32) << 18
    }
    /// Bit 1 set = tint an SVG coverage mask (fg.rgb × texel.a) but skip the
    /// WezTerm text gamma/contrast curve. That curve sharpens font stems but
    /// hard-edges thin SVG strokes, which read as jagged pixels on hover.
    pub const FLAG_ICON: u32 = 2;
    /// 채우기 띠(비트 4). 아틀라스를 안 보고 `u.time` 으로 셰이더가 움직이므로, 띠 인스턴스를 한 번 내 두면
    /// CPU 가 프레임마다 다시 짓지 않는다. `uv.x` 가 0..1 가로 위치다. 왼쪽부터 2.4초에 걸쳐 차고 다시
    /// 시작한다 — 「끝이 있고 거기로 가는 중」. 시간으로 채우므로 찬 칸이 실제 진행률은 아니다.
    ///
    /// 끝을 모르는 「도는 중」은 띠가 아니라 테두리가 말한다 — 한 바퀴(`FLAG_EDGE_ORBIT`)·점선(`FLAG_EDGE_DASH`)
    /// (2026-10-07 「프로세스바 걷어내고」, 같은 날 「숨쉬는 거 헷갈리는데 선택이랑. 한 바퀴 도는 거로 하자」).
    pub const FLAG_BAND_FILL: u32 = 16;
    /// 테두리 한 바퀴(비트 2): 빛 조각 하나가 둥근 사각 윤곽을 따라 시계 방향으로 돈다. 머리가 가장 굵고
    /// 진하며 꼬리로 갈수록 가늘고 옅어진다(혜성). 「일하는 중」이 정지한 초점 테두리와 한눈에 갈리게 숨이 아니라
    /// 움직임으로 말한다 — 숨은 가장 진할 때 초점 테두리와 같아 보였다. 모양은 `edge_orbit_flags`.
    pub const FLAG_EDGE_ORBIT: u32 = 4;
    /// 테두리 점선(비트 3): 같은 윤곽을 점선으로 긋고 그 무늬가 천천히 시계 방향으로 흐른다 — 「뒤에서 도는 중」.
    /// 뒤에서 도는 칸은 프레임을 펌프하지 않아 무늬가 자주 멈춰 서는데, 멈춘 점선도 실선(초점)과는 갈린다.
    /// 모양은 `edge_dash_flags`.
    pub const FLAG_EDGE_DASH: u32 = 8;
    /// 한 색 채우기(비트 8, 아래 8비트가 0일 때만 뜻이 있다). 아틀라스·글자 감마를 안 거치고 `fg` 를 그대로 낸다 —
    /// [`cut`](Self::cut) 이 나눈 둥근 판의 안쪽 조각이 쓴다.
    pub const FLAG_PLAIN: u32 = 256;
    /// `cut` 이 한 모양을 나누는 가장 많은 조각 수(모서리 넷 + 변 넷).
    pub const CUT_MAX_PIECES: usize = 8;

    /// 두 테두리 갈래 공통: 인스턴스 하나가 둥근 사각 윤곽 전체다(그릴 때 [`cut`](Self::cut) 이 띠 조각으로 나눈다). uv 가 -1..1 이고 셰이더가 `fwidth` 로 쿼드의 장치
    /// px 크기를 되짚어 가장자리까지의 거리와 둘레 위 자리를 재므로 네 변·모서리가 한 번에 겹침 없이 서고, 움직임은
    /// `u.time` 으로 셰이더가 셈해 CPU 는 위상을 안 센다. 인스턴스 배치를 안 바꾸고 모양을 실을 자리가 플래그 상위
    /// 비트뿐이라 거기 싼다 — 굵기는 장치 px 1/4 단위(6비트, 최대 15.75), 모서리 반지름은 장치 px 1/2 단위(6비트,
    /// 최대 31.5), 주기는 0.5초 단위(4비트, 0.5~7.5), 끝 칸은 1/15 단위 몫(4비트).
    ///
    /// 한 바퀴: 굵기 둘이 머리·꼬리 끝, 주기가 한 바퀴 시간, 몫은 둘레에서 꼬리가 차지하는 만큼. 몫이라 칸
    /// 크기와 상관없이 같은 모양으로 보인다.
    pub fn edge_orbit_flags(thick_head_px: f32, thick_tail_px: f32, radius_px: f32, lap_s: f32, tail: f32) -> u32 {
        Self::FLAG_EDGE_ORBIT | Self::edge_shape_bits(thick_head_px * 4.0, thick_tail_px * 4.0, radius_px, lap_s, tail)
    }

    /// 점선: 굵기, 무늬 한 칸(선+틈) 길이(장치 px 1 단위, 6비트 — 최대 63), 무늬가 한 칸 흐르는 시간, 몫은 한
    /// 칸에서 선이 차지하는 만큼.
    pub fn edge_dash_flags(thick_px: f32, cycle_px: f32, radius_px: f32, step_s: f32, duty: f32) -> u32 {
        Self::FLAG_EDGE_DASH | Self::edge_shape_bits(thick_px * 4.0, cycle_px, radius_px, step_s, duty)
    }

    /// 큰 둥근 판·윤곽을 셰이더가 거리를 재야 하는 모서리·가장자리 조각과 한 색 안쪽 조각으로 나눠 `out` 에 넣는다.
    /// 나눌 것이 없거나 작으면 그대로 하나를 넣는다. 넣은 조각 수를 돌려준다.
    ///
    /// 칸 크기 쿼드 하나로 그리면 판 안쪽 모든 화소가 거리를 셈하고, 윤곽은 안쪽에서 알파 0 을 낸다. 5K 창에서
    /// 칸 배경·테두리가 화면 면적의 세 배를 덮어 한 장의 fragment 시간이 3ms 를 넘었다(2026-12-17 실측).
    /// 조각은 셰이더가 쿼드 꼭짓점을 맞추는 장치 px 격자(`round`, 짝수 쪽 반올림)에 놓고 uv 를 원래 쿼드의
    /// 같은 자리로 이어 받으므로 `fwidth(uv)`·거리가 한 쿼드일 때와 같다 — 이음매가 안 생긴다.
    pub fn cut(self, out: &mut Vec<CellInstance>) -> usize {
        const MIN_AREA: f32 = 128.0 * 128.0;
        let Some((corner, band)) = self.cut_bands() else {
            out.push(self);
            return 1;
        };
        let [x, y, w, h] = self.cell_px;
        let (x0, x1) = (x.round_ties_even(), (x + w).round_ties_even());
        let (y0, y1) = (y.round_ties_even(), (y + h).round_ties_even());
        let (qw, qh) = (x1 - x0, y1 - y0);
        if qw * qh < MIN_AREA || 4.0 * corner > qw.min(qh) {
            out.push(self);
            return 1;
        }
        let start = out.len();
        let uv = |px: f32, py: f32| [-1.0 + 2.0 * (px - x0) / qw, -1.0 + 2.0 * (py - y0) / qh];
        let mut piece = |l: f32, t: f32, r: f32, b: f32, plain: bool| {
            if r <= l || b <= t {
                return;
            }
            out.push(if plain {
                CellInstance {
                    cell_px: [l, t, r - l, b - t],
                    uv_min: crate::atlas::Atlas::SOLID_UV,
                    uv_max: crate::atlas::Atlas::SOLID_UV,
                    flags: Self::FLAG_PLAIN,
                    ..self
                }
            } else {
                CellInstance { cell_px: [l, t, r - l, b - t], uv_min: uv(l, t), uv_max: uv(r, b), ..self }
            });
        };
        let c = corner;
        for (l, r) in [(x0, x0 + c), (x1 - c, x1)] {
            for (t, b) in [(y0, y0 + c), (y1 - c, y1)] {
                piece(l, t, r, b, false);
            }
        }
        match band {
            Some(b) => {
                piece(x0 + c, y0, x1 - c, y0 + b, false);
                piece(x0 + c, y1 - b, x1 - c, y1, false);
                piece(x0, y0 + c, x0 + b, y1 - c, false);
                piece(x1 - b, y0 + c, x1, y1 - c, false);
            }
            None => {
                piece(x0 + c, y0, x1 - c, y0 + c, true);
                piece(x0, y0 + c, x1, y1 - c, true);
                piece(x0 + c, y1 - c, x1 - c, y1, true);
            }
        }
        out.len() - start
    }

    /// 나눌 수 있는 모양이면 (모서리 조각 한 변, 윤곽이면 가장자리 띠 폭) — 장치 px 정수. 셰이더가 플래그에서 푸는
    /// 반지름·굵기와 같은 값으로 잰다. 안쪽이 한 색인 채우기는 띠가 없다.
    fn cut_bands(&self) -> Option<(f32, Option<f32>)> {
        let f = self.flags;
        if f & 0xff == Self::FLAG_ROUNDED_RECT {
            let radius = ((f >> 8) & 1023) as f32 * 0.5;
            let stroke = ((f >> 18) & 255) as f32 * 0.25;
            let band = (stroke > 0.0).then(|| stroke.ceil());
            return Some((radius.ceil().max(band.unwrap_or(0.0)).max(1.0), band));
        }
        let shape = f & 0x3f;
        if shape == Self::FLAG_EDGE_ORBIT || shape == Self::FLAG_EDGE_DASH {
            let head = ((f >> 6) & 0x3f) as f32 * 0.25;
            // 한 바퀴는 둘째 값도 굵기(꼬리 끝)지만 점선은 무늬 길이라 띠에 안 든다.
            let tail = if shape == Self::FLAG_EDGE_ORBIT { ((f >> 12) & 0x3f) as f32 * 0.25 } else { 0.0 };
            let radius = ((f >> 18) & 0x3f) as f32 * 0.5;
            let band = head.max(tail).ceil().max(1.0);
            return Some((radius.ceil().max(band), Some(band)));
        }
        None
    }

    fn edge_shape_bits(a: f32, b: f32, radius_px: f32, period_s: f32, frac: f32) -> u32 {
        let q = |v: f32, max: u32| (v.round().max(0.0) as u32).min(max);
        q(a, 63) << 6
            | q(b, 63) << 12
            | q(radius_px * 2.0, 63) << 18
            | q(period_s * 2.0, 15).max(1) << 24
            | q(frac * 15.0, 15) << 28
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct Uniforms {
    pub screen_px: [f32; 2],
    /// WezTerm-style alpha curve on the glyph coverage mask. >1 boosts
    /// mid-tones (crisper text), 1.0 = passthrough. Defaults to 1.3.
    pub text_gamma: f32,
    /// Post-gamma alpha multiplier. 1.0 = no extra contrast.
    pub text_contrast: f32,
    /// HSL-style saturation multiplier on fg / colored-glyph rgb. 1.0 =
    /// passthrough; bumping (e.g. 1.4) closes the visual gap with
    /// ghostty's punchier reds / greens on the same P3 panel.
    pub color_sat: f32,
    /// 0.0 = pass colours through unchanged (sRGB stays sRGB — what the
    /// default RawHandle/sublayer path does and must do, because the
    /// layer is treated as sRGB by macOS).
    /// 1.0 = apply sugarloaf's sRGB→Display P3 Bradford matrix in linear
    /// space, then re-encode. Combined with a CAMetalLayer that's
    /// actually been tagged DisplayP3 (KASATERM_P3_ROOT path), this
    /// produces the same byte values sugarloaf measures (e.g. byte
    /// (255,0,0) → stored (234,52,35), display shows P3-red).
    pub p3_convert: f32,
    /// Monotonic seconds for GPU-driven animation (the decoration bands).
    /// Rewritten every present; the bar quad itself never re-emits.
    pub time: f32,
    pub _pad: f32,
}

pub struct Pipeline {
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    instance_buffer: wgpu::Buffer,
    instance_capacity: u32,
    uniform_buffer: wgpu::Buffer,
}

impl Pipeline {
    pub fn new(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        initial_instance_capacity: u32,
    ) -> Self {
        Self::with_filtering(device, surface_format, initial_instance_capacity, false)
    }

    /// Same pipeline, but `filterable=true` builds a bind-group layout that
    /// accepts a linear-filtering sampler + filterable texture. The glyph
    /// atlas wants Nearest (crisp bitmaps), but a photographic image scaled
    /// to fit a pane wants bilinear so it doesn't look pixelated — that pass
    /// uses its own Pipeline built with this set to true.
    pub fn with_filtering(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        initial_instance_capacity: u32,
        filterable: bool,
    ) -> Self {
        let sampler_ty = if filterable {
            wgpu::SamplerBindingType::Filtering
        } else {
            wgpu::SamplerBindingType::NonFiltering
        };
        let bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("cell-renderer bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(sampler_ty),
                        count: None,
                    },
                ],
            });

        let pipeline = Self::make_pipeline(
            device, surface_format, &bind_group_layout, wgpu::BlendState::ALPHA_BLENDING,
        );

        let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cell-renderer instance buffer"),
            size: (initial_instance_capacity as u64)
                * std::mem::size_of::<CellInstance>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("cell-renderer uniform buffer"),
            contents: bytemuck::bytes_of(&Uniforms {
                screen_px: [1.0, 1.0],
                text_gamma: 1.3,
                text_contrast: 1.0,
                color_sat: 1.0,
                p3_convert: 0.0,
                time: 0.0,
                _pad: 0.0,
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        Self {
            pipeline,
            bind_group_layout,
            instance_buffer,
            instance_capacity: initial_instance_capacity,
            uniform_buffer,
        }
    }

    /// Backdrops share the clear color's opacity. Blend premultiplied tint by
    /// shape coverage while preserving that opacity at antialiased corners.
    pub fn backdrop_pipeline(
        &self, device: &wgpu::Device, format: wgpu::TextureFormat,
    ) -> wgpu::RenderPipeline {
        Self::make_pipeline(device, format, &self.bind_group_layout, wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        })
    }

    fn make_pipeline(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        bind_group_layout: &wgpu::BindGroupLayout,
        blend: wgpu::BlendState,
    ) -> wgpu::RenderPipeline {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cell-renderer shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cell-renderer pipeline layout"),
            bind_group_layouts: &[bind_group_layout],
            immediate_size: 0,
        });

        // Vertex attribute layout mirrors `CellInstance` field order
        // exactly. We stream instances only — no per-vertex buffer —
        // and the WGSL vertex shader expands the quad via the builtin
        // vertex index, so we ship 0 vertex buffers and 1 instance
        // buffer.
        let instance_attrs = [
            wgpu::VertexAttribute {
                offset: 0,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 16,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x2,
            },
            wgpu::VertexAttribute {
                offset: 24,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32x2,
            },
            wgpu::VertexAttribute {
                offset: 32,
                shader_location: 3,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 48,
                shader_location: 4,
                format: wgpu::VertexFormat::Uint32,
            },
        ];
        let instance_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<CellInstance>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &instance_attrs,
        };

        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("cell-renderer pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[instance_layout],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    pub fn make_bind_group(
        &self,
        device: &wgpu::Device,
        atlas_view: &wgpu::TextureView,
        atlas_sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cell-renderer bind group"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(atlas_sampler),
                },
            ],
        })
    }

    pub fn write_uniforms(&self, queue: &wgpu::Queue, screen_px: [f32; 2]) {
        self.write_uniforms_full(queue, screen_px, 1.3, 1.0, 1.0, false, 0.0);
    }

    /// Same as `write_uniforms` but lets the host plug in custom text gamma
    /// / contrast / colour saturation. Defaults to WezTerm's 1.3 / 1.0
    /// baseline + neutral saturation when the 2-arg form is used.
    /// `p3_convert` switches on the sRGB→Display P3 Bradford matrix in the
    /// fragment shader — only meaningful when the surface's CAMetalLayer
    /// is actually tagged DisplayP3 (otherwise colours look washed).
    pub fn write_uniforms_full(
        &self,
        queue: &wgpu::Queue,
        screen_px: [f32; 2],
        text_gamma: f32,
        text_contrast: f32,
        color_sat: f32,
        p3_convert: bool,
        time: f32,
    ) {
        let u = Uniforms {
            screen_px,
            text_gamma,
            text_contrast,
            color_sat,
            p3_convert: if p3_convert { 1.0 } else { 0.0 },
            time,
            _pad: 0.0,
        };
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&u));
    }

    /// Refresh only the `time` field for per-present GPU animation (the
    /// decoration bands) without re-sending the full uniform block or
    /// re-reading render knobs. Offset-targeted write into the existing buffer.
    pub fn write_time(&self, queue: &wgpu::Queue, time: f32) {
        let off = std::mem::offset_of!(Uniforms, time) as u64;
        queue.write_buffer(&self.uniform_buffer, off, bytemuck::bytes_of(&time));
    }

    /// 장마다 시간을 `belt` 로 그 장의 인코더 안에서 쓴다 — `queue.write_buffer` 는 부를 때마다
    /// 새 스테이징 버퍼를 만들고 제출 뒤 버린다.
    pub fn write_time_with(&self, encoder: &mut wgpu::CommandEncoder, belt: &mut wgpu::util::StagingBelt, time: f32) {
        let off = std::mem::offset_of!(Uniforms, time) as u64;
        let size = wgpu::BufferSize::new(std::mem::size_of::<f32>() as u64).expect("f32 has a size");
        belt.write_buffer(encoder, &self.uniform_buffer, off, size).copy_from_slice(bytemuck::bytes_of(&time));
    }

    /// `write_instances` 의 `belt` 판. 인스턴스는 쌓인 그대로 매핑된 조각에 바로 들어간다.
    pub fn write_instances_with(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        belt: &mut wgpu::util::StagingBelt,
        instances: &[CellInstance],
    ) {
        self.reserve(device, instances.len() as u32);
        let bytes: &[u8] = bytemuck::cast_slice(instances);
        if let Some(size) = wgpu::BufferSize::new(bytes.len() as u64) {
            belt.write_buffer(encoder, &self.instance_buffer, 0, size).copy_from_slice(bytes);
        }
    }

    pub fn write_instances(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        instances: &[CellInstance],
    ) {
        self.reserve(device, instances.len() as u32);
        if !instances.is_empty() {
            queue.write_buffer(&self.instance_buffer, 0, bytemuck::cast_slice(instances));
        }
    }

    fn reserve(&mut self, device: &wgpu::Device, needed: u32) {
        if needed > self.instance_capacity {
            // Grow geometrically so a burst of new glyphs doesn't
            // trigger an allocation every frame.
            let new_cap = needed.next_power_of_two().max(64);
            self.instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("cell-renderer instance buffer (grown)"),
                size: (new_cap as u64) * std::mem::size_of::<CellInstance>() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.instance_capacity = new_cap;
        }
    }

    pub fn draw<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        bind_group: &'a wgpu::BindGroup,
        instance_count: u32,
    ) {
        self.draw_range(pass, bind_group, 0, instance_count);
    }

    /// Draw only `start..end` of the instance buffer. The caller uses this to
    /// interleave other passes (images, icons) between slices of the chrome
    /// pass, so the order things were queued in is the order they end up in.
    pub fn draw_range<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        bind_group: &'a wgpu::BindGroup,
        start: u32,
        end: u32,
    ) {
        if end <= start {
            return;
        }
        self.bind(pass, bind_group);
        self.draw_instances(pass, start, end);
    }

    /// Set this pipeline, its bind group and instance buffer on the pass. The
    /// [`Self::draw_instances`] that follow in the same pass need not set them
    /// again — `encode_render_pass` pays for every state command at `finish`.
    pub fn bind<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, bind_group: &'a wgpu::BindGroup) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.set_vertex_buffer(0, self.instance_buffer.slice(..));
    }

    /// Draw instances `start..end` with whatever [`Self::bind`] last set.
    pub fn draw_instances(&self, pass: &mut wgpu::RenderPass<'_>, start: u32, end: u32) {
        if end > start {
            pass.draw(0..6, start..end);
        }
    }

    /// Draw a single instance at `instance_index` with its own bind group.
    /// The image pass uploads every image quad into one buffer, then issues
    /// one of these per image so each can bind a different texture (one
    /// bind group per image) while sharing the instance buffer.
    pub fn draw_at<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        bind_group: &'a wgpu::BindGroup,
        instance_index: u32,
    ) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.set_vertex_buffer(0, self.instance_buffer.slice(..));
        pass.draw(0..6, instance_index..instance_index + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::CellInstance;

    #[test]
    fn edge_orbit_flags_pack_without_touching_other_flags() {
        let f = CellInstance::edge_orbit_flags(5.0, 3.0, 4.0, 2.0, 0.2);
        // 아래 여섯 비트에선 한 바퀴 비트만 — 색 글리프·아이콘·점선·채우기 띠를 건드리면 셰이더가 다른 갈래로 샌다.
        assert_eq!(f & 0x3f, CellInstance::FLAG_EDGE_ORBIT);
        assert_eq!((f >> 6) & 0x3f, 20, "머리 5px → 1/4 단위 20");
        assert_eq!((f >> 12) & 0x3f, 12, "꼬리 끝 3px → 12");
        assert_eq!((f >> 18) & 0x3f, 8, "반지름 4px → 1/2 단위 8");
        assert_eq!((f >> 24) & 0xf, 4, "2초 → 0.5초 단위 4");
        assert_eq!((f >> 28) & 0xf, 3, "꼬리 0.2 → 1/15 단위 3");
    }

    #[test]
    fn edge_dash_flags_carry_the_cycle_in_whole_device_px() {
        let f = CellInstance::edge_dash_flags(2.0, 20.0, 4.0, 3.0, 0.6);
        assert_eq!(f & 0x3f, CellInstance::FLAG_EDGE_DASH);
        assert_eq!((f >> 6) & 0x3f, 8, "굵기 2px → 1/4 단위 8");
        assert_eq!((f >> 12) & 0x3f, 20, "한 칸 20px 그대로");
        assert_eq!((f >> 24) & 0xf, 6, "3초 → 6");
        assert_eq!((f >> 28) & 0xf, 9, "선 몫 0.6 → 9");
    }

    #[test]
    fn edge_flags_clamp_instead_of_spilling_into_neighbours() {
        let f = CellInstance::edge_orbit_flags(100.0, 100.0, 100.0, 100.0, 9.0);
        assert_eq!(f & 0x3f, CellInstance::FLAG_EDGE_ORBIT);
        assert_eq!((f >> 6) & 0x3f, 63);
        assert_eq!((f >> 12) & 0x3f, 63);
        assert_eq!((f >> 18) & 0x3f, 63);
        assert_eq!((f >> 24) & 0xf, 15);
        assert_eq!((f >> 28) & 0xf, 15);
        assert_eq!((CellInstance::edge_dash_flags(1.0, 999.0, 0.0, 0.0, 0.0) >> 12) & 0x3f, 63);
        assert_eq!((CellInstance::edge_orbit_flags(1.0, 1.0, 0.0, 0.0, 0.0) >> 24) & 0xf, 1, "주기 0 은 0.5초로");
    }
}

#[cfg(test)]
mod rounded_shape_tests {
    use super::CellInstance;

    #[test]
    fn rounded_shapes_keep_their_mode_and_subpixel_stroke_at_all_ui_scales() {
        for scale in [1.0, 1.25, 1.5, 2.0, 2.5, 3.0] {
            for stroke in [0.0, 1.0, 2.0] {
                let flags = CellInstance::rounded_rect_flags(10.0 * scale, stroke * scale);
                assert_eq!(flags & 255, CellInstance::FLAG_ROUNDED_RECT);
                assert_eq!(((flags >> 8) & 1023) as f32 * 0.5, 10.0 * scale);
                assert_eq!(((flags >> 18) & 255) as f32 * 0.25, stroke * scale);
                assert_eq!(flags & (CellInstance::FLAG_COLOR | CellInstance::FLAG_ICON |
                    CellInstance::FLAG_EDGE_ORBIT | CellInstance::FLAG_EDGE_DASH | CellInstance::FLAG_BAND_FILL), 0);
            }
        }
    }

    #[test]
    fn rounded_shape_parameters_cannot_overflow_into_neighboring_fields() {
        let flags = CellInstance::rounded_rect_flags(100000.0, 100000.0);
        assert_eq!(flags & 255, CellInstance::FLAG_ROUNDED_RECT);
        assert_eq!((flags >> 8) & 1023, 1023);
        assert_eq!((flags >> 18) & 255, 255);
        assert_eq!(CellInstance::rounded_rect_flags(-10.0, -1.0), CellInstance::FLAG_ROUNDED_RECT);
    }

    fn shape(rect: [f32; 4], flags: u32) -> CellInstance {
        CellInstance { cell_px: rect, uv_min: [-1.0, -1.0], uv_max: [1.0, 1.0], fg_rgba: [0.1, 0.2, 0.3, 0.9], flags, ..Default::default() }
    }

    /// 조각이 서로 안 겹치고, 정수 px 위에 있고, 거리를 재는 조각의 uv 가 원래 쿼드의 같은 자리와 같은지 본다.
    /// 돌려주는 값은 (덮은 넓이, 거리를 재는 조각 넓이).
    fn check_pieces(whole: &CellInstance, pieces: &[CellInstance]) -> (f32, f32) {
        let [x, y, w, h] = whole.cell_px;
        let (x0, x1, y0, y1) = (x.round_ties_even(), (x + w).round_ties_even(), y.round_ties_even(), (y + h).round_ties_even());
        let (mut covered, mut measured) = (0.0, 0.0);
        for (i, p) in pieces.iter().enumerate() {
            let [px, py, pw, ph] = p.cell_px;
            assert!([px, py, pw, ph].iter().all(|v| v.fract() == 0.0), "조각 {i} 이 px 격자 밖: {:?}", p.cell_px);
            assert!(px >= x0 && py >= y0 && px + pw <= x1 && py + ph <= y1, "조각 {i} 이 모양 밖");
            assert_eq!(p.fg_rgba, whole.fg_rgba);
            for q in &pieces[i + 1..] {
                let [qx, qy, qw, qh] = q.cell_px;
                assert!(px + pw <= qx || qx + qw <= px || py + ph <= qy || qy + qh <= py, "조각이 겹친다");
            }
            covered += pw * ph;
            if p.flags == CellInstance::FLAG_PLAIN {
                continue;
            }
            assert_eq!(p.flags, whole.flags);
            let u = |v: f32| -1.0 + 2.0 * (v - x0) / (x1 - x0);
            let v = |v: f32| -1.0 + 2.0 * (v - y0) / (y1 - y0);
            assert_eq!(p.uv_min, [u(px), v(py)]);
            assert_eq!(p.uv_max, [u(px + pw), v(py + ph)]);
            measured += pw * ph;
        }
        (covered, measured)
    }

    #[test]
    fn cut_fill_tiles_the_whole_shape_and_measures_only_the_corners() {
        let whole = shape([12.3, 84.6, 1688.0, 1324.0], CellInstance::rounded_rect_flags(20.0, 0.0));
        let mut out = Vec::new();
        assert_eq!(whole.cut(&mut out), 7);
        let (covered, measured) = check_pieces(&whole, &out);
        assert_eq!(covered, (1700.0 - 12.0) * (1409.0 - 85.0), "안쪽까지 빈틈없이 덮는다");
        assert_eq!(measured, 4.0 * 20.0 * 20.0);
    }

    #[test]
    fn cut_stroke_keeps_only_the_outline_band() {
        let whole = shape([0.0, 0.0, 1000.0, 600.0], CellInstance::rounded_rect_flags(20.0, 2.5));
        let mut out = Vec::new();
        assert_eq!(whole.cut(&mut out), 8);
        let (covered, measured) = check_pieces(&whole, &out);
        assert_eq!(covered, measured, "윤곽은 한 색 조각이 없다");
        assert_eq!(covered, 4.0 * 20.0 * 20.0 + 2.0 * 960.0 * 3.0 + 2.0 * 560.0 * 3.0, "띠는 굵기를 올려 3px");
    }

    #[test]
    fn cut_edge_band_follows_the_thickest_end() {
        let orbit = shape([0.0, 0.0, 800.0, 500.0], CellInstance::edge_orbit_flags(5.0, 1.0, 4.0, 2.0, 0.3));
        let mut out = Vec::new();
        assert_eq!(orbit.cut(&mut out), 8);
        let (covered, measured) = check_pieces(&orbit, &out);
        assert_eq!(covered, measured);
        assert_eq!(covered, 4.0 * 5.0 * 5.0 + 2.0 * 790.0 * 5.0 + 2.0 * 490.0 * 5.0, "머리 5px 가 띠와 모서리를 정한다");
        // 점선의 둘째 값은 무늬 길이라 띠를 넓히지 않는다.
        let dash = shape([0.0, 0.0, 800.0, 500.0], CellInstance::edge_dash_flags(2.0, 40.0, 8.0, 3.0, 0.5));
        out.clear();
        dash.cut(&mut out);
        let (covered, _) = check_pieces(&dash, &out);
        assert_eq!(covered, 4.0 * 8.0 * 8.0 + 2.0 * 784.0 * 2.0 + 2.0 * 484.0 * 2.0);
    }

    #[test]
    fn small_and_unshaped_quads_stay_whole() {
        let mut out = Vec::new();
        let button = shape([10.0, 10.0, 120.0, 52.0], CellInstance::rounded_rect_flags(10.0, 0.0));
        let glyph = shape([0.0, 0.0, 2000.0, 2000.0], 0);
        let picker = shape([0.0, 0.0, 800.0, 800.0], CellInstance::FLAG_COLOR_PICKER | (CellInstance::rounded_rect_flags(8.0, 0.0) & !255));
        let tight = shape([0.0, 0.0, 400.0, 150.0], CellInstance::rounded_rect_flags(60.0, 0.0));
        for whole in [button, glyph, picker, tight] {
            out.clear();
            assert_eq!(whole.cut(&mut out), 1);
            assert_eq!(out[0].cell_px, whole.cell_px);
            assert_eq!(out[0].flags, whole.flags);
        }
    }
}

#[cfg(test)]
mod shader_tests {
    #[test]
    fn cell_shader_validates() {
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(include_str!("shader.wgsl")).expect("셰이더 문법");
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
            .validate(&module)
            .expect("셰이더 검증");
    }
}
