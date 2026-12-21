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
    /// 젖빛 유리 — 그림 쿼드를 둥근 판 모양으로 오려 흐리게 편다. 반지름은 둥근 판과 같은 비트, 흐림 반경은 굵기 비트에 싣는다.
    pub const FLAG_FROST: u32 = 4;

    pub fn frost_flags(radius_px: f32, blur_px: f32) -> u32 {
        Self::FLAG_FROST
            | ((radius_px.max(0.0) * 2.0).round().min(1023.0) as u32) << 8
            | ((blur_px.max(0.0) * 4.0).round().min(255.0) as u32) << 18
    }
    /// Bit 1 set = tint an SVG coverage mask (fg.rgb × texel.a) but skip the
    /// WezTerm text gamma/contrast curve. That curve sharpens font stems but
    /// hard-edges thin SVG strokes, which read as jagged pixels on hover.
    pub const FLAG_ICON: u32 = 2;
    /// 한 색 채우기(비트 8, 아래 8비트가 0일 때만 뜻이 있다). 아틀라스·글자 감마를 안 거치고 `fg` 를 그대로 낸다 —
    /// [`cut`](Self::cut) 이 나눈 둥근 판의 안쪽 조각이 쓴다.
    pub const FLAG_PLAIN: u32 = 256;
    /// `cut` 이 한 모양을 나누는 가장 많은 조각 수(모서리 넷 + 변 넷).
    pub const CUT_MAX_PIECES: usize = 8;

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
        None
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
                assert_eq!(flags & (CellInstance::FLAG_COLOR | CellInstance::FLAG_ICON), 0);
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
