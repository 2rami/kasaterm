//! 테마 전환 — 바뀌기 직전 화면을 한 장 떠 두고, 누른 자리에서 새 화면이 둥글게 번지게 그 사진을 걷는다. 사진 한 장을
//! 덮는 일이라 화면이 아무리 복잡해도 장마다 드는 값이 같다. 시계는 새 테마의 첫 장이 화면에 나간 뒤부터 잰다 — 색을
//! 바꾼 첫 장은 글자를 모두 다시 굽느라 길어서, 누른 때부터 재면 움직임의 앞부분이 그 안에 묻힌다.

use std::time::Instant;

/// 번지는 가장자리의 폭(화면 대각선의 몫). 날카로우면 도려낸 자국처럼 보인다.
const SOFT: f32 = 0.16;

#[derive(Clone, Copy)]
pub(crate) struct ThemeFx {
    /// 번지기 시작하는 자리(논리 px).
    pub origin: (f32, f32),
    /// 새 테마의 첫 장이 나간 때. 그 전에는 옛 화면이 그대로 덮는다.
    pub start: Option<Instant>,
}

/// 이 장에 옛 화면을 얼마나 걷었나 — 자리는 물리 px, 0..1.
pub(crate) type Cut = ((f32, f32), f32);

struct Shot {
    texture: wgpu::Texture,
    group: wgpu::BindGroup,
}

pub(crate) struct Reveal {
    /// 덮을 자리를 비우고, 사진을 얹는다.
    steps: [wgpu::RenderPipeline; 2],
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    format: wgpu::TextureFormat,
    shot: Option<Shot>,
}

const SHADER: &str = r#"
struct U { origin: vec2f, reach: f32, soft: f32 }
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var shot: texture_2d<f32>;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
}
fn left(at: vec4f) -> f32 { return smoothstep(u.reach - u.soft, u.reach, distance(at.xy, u.origin)); }
@fragment fn make_room(@builtin(position) at: vec4f) -> @location(0) vec4f { return vec4f(left(at)); }
@fragment fn lay_shot(@builtin(position) at: vec4f) -> @location(0) vec4f { return textureLoad(shot, vec2i(at.xy), 0) * left(at); }
"#;

impl Reveal {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("theme reveal"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("theme reveal"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("theme reveal"),
            bind_group_layouts: &[&layout],
            immediate_size: 0,
        });
        // 비치는 창의 사진은 불투명도가 1 보다 작다. 사진의 불투명도로 섞으면 덮인 자리에 새 화면이 비쳐서, 덮을 몫만큼
        // 새 화면을 먼저 지우고 그 위에 사진을 더한다.
        let step = |entry: &str, src_factor, dst_factor| {
            let blend = wgpu::BlendComponent { src_factor, dst_factor, operation: wgpu::BlendOperation::Add };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("theme reveal"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState { color: blend, alpha: blend }), write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let steps = [
            step("make_room", wgpu::BlendFactor::Zero, wgpu::BlendFactor::OneMinusSrcAlpha),
            step("lay_shot", wgpu::BlendFactor::One, wgpu::BlendFactor::One),
        ];
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("theme reveal"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { steps, layout, uniform, format, shot: None }
    }

    /// 방금 그린 장을 떠 둔다.
    pub(crate) fn keep(slot: &mut Option<Self>, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, frame: &wgpu::Texture) {
        if slot.as_ref().is_none_or(|reveal| reveal.format != frame.format()) {
            *slot = Some(Self::new(device, frame.format()));
        }
        let Some(reveal) = slot.as_mut() else { return };
        let size = frame.size();
        if reveal.shot.as_ref().is_none_or(|shot| shot.texture.size() != size) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("theme reveal"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: frame.format(),
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("theme reveal"),
                layout: &reveal.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: reveal.uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())) },
                ],
            });
            reveal.shot = Some(Shot { texture, group });
        }
        if let Some(shot) = &reveal.shot {
            encoder.copy_texture_to_texture(frame.as_image_copy(), shot.texture.as_image_copy(), size);
        }
    }

    /// 새 장 위에 아직 안 걷힌 옛 화면을 덮는다. 그사이 창 크기가 바뀌었으면 덮지 않는다.
    pub(crate) fn paint(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, frame: &wgpu::Texture, view: &wgpu::TextureView, (origin, t): Cut) {
        let Some(shot) = self.shot.as_ref().filter(|shot| shot.texture.size() == frame.size() && self.format == frame.format()) else { return };
        let (w, h) = (frame.width() as f32, frame.height() as f32);
        let far = origin.0.max(w - origin.0).hypot(origin.1.max(h - origin.1));
        let soft = w.hypot(h) * SOFT;
        let values = [origin.0, origin.1, (far + soft) * t, soft];
        queue.write_buffer(&self.uniform, 0, &values.iter().flat_map(|v| v.to_ne_bytes()).collect::<Vec<u8>>());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("theme reveal"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &shot.group, &[]);
        for step in &self.steps {
            pass.set_pipeline(step);
            pass.draw(0..3, 0..1);
        }
    }

    /// 끝난 전환의 사진은 놓아준다 — 5K 창이면 한 장이 60MB 다.
    pub(crate) fn drop_shot(&mut self) { self.shot = None; }
}

/// 천천히 떠나 천천히 닿는다.
pub(crate) fn progress(elapsed: f32) -> f32 {
    let t = elapsed.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (2.0 - 2.0 * t).powi(3) / 2.0 }
}

#[cfg(test)]
mod tests {
    use super::progress;

    #[test]
    fn the_old_picture_leaves_smoothly_and_completely() {
        assert_eq!((progress(0.0), progress(1.0)), (0.0, 1.0));
        assert!((progress(0.5) - 0.5).abs() < 1e-6);
        assert!((0..100).all(|i| progress(i as f32 / 100.0) <= progress((i + 1) as f32 / 100.0)));
    }
}
