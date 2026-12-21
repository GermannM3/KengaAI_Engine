//! GPU blit of the software-composited 1280x720 frame (3D result + 2D HUD)
//! onto a wgpu surface view. Replaces the slow minifb CPU presentation.

use bytemuck::cast_slice;
use wgpu::util::DeviceExt;

pub const UI_W: u32 = 1280;
pub const UI_H: u32 = 720;

const SHADER_HEAD: &str = r#"
@group(0) @binding(0) var t: texture_2d<f32>;
@group(0) @binding(1) var s: sampler;
@group(0) @binding(2) var<uniform> u: vec4<f32>;

struct VO {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> VO {
    let x = f32((vi << 1u) & 2u);
    let y = f32(vi & 2u);
    var o: VO;
    let base = vec2<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0);
    // Aspect-preserving fit: u.x/u.y scale the 16:9 canvas inside any surface
    // (letterbox / pillarbox) so HUD text is never cropped or stretched.
    o.clip = vec4<f32>(base.x * u.x, base.y * u.y, 0.0, 1.0);
    o.uv = vec2<f32>(x, 1.0 - y);
    return o;
}

@fragment
fn fs(v: VO) -> @location(0) vec4<f32> {
    let c = textureSampleLevel(t, s, v.uv, 0.0).rgb;
    let out_c = OUT_EXPR;
    return vec4<f32>(out_c, 1.0);
}
"#;

pub struct UiBlit {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    _sampler: wgpu::Sampler,
    tex: wgpu::Texture,
    view: wgpu::TextureView,
    bg: wgpu::BindGroup,
    params_buf: wgpu::Buffer,
    pub target_format: wgpu::TextureFormat,
    pub srgb_target: bool,
}

impl UiBlit {
    pub fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        let srgb_target = matches!(
            target_format,
            wgpu::TextureFormat::Bgra8UnormSrgb | wgpu::TextureFormat::Rgba8UnormSrgb
        );
        // The UI texture stores sRGB-encoded bytes. For an sRGB target we linearize
        // in the shader so the hardware sRGB encode round-trips to the same bytes.
        let out_expr = if srgb_target {
            "pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2))"
        } else {
            "c"
        };
        let src = SHADER_HEAD.replace("OUT_EXPR", out_expr);
        let sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ui_blit_wgsl"),
            source: wgpu::ShaderSource::Wgsl(src.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui_blit_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui_blit_pl"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ui_blit_pipeline"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &sm,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &sm,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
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
            multiview_mask: None,
            cache: None,
        });
        // BGRA8Unorm memory order == u32 ARGB little-endian (zero conversion).
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ui_frame_tex"),
            size: wgpu::Extent3d {
                width: UI_W,
                height: UI_H,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ui_blit_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let params_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui_blit_params"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_blit_bg"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: params_buf.as_entire_binding(),
                },
            ],
        });
        Self {
            layout,
            pipeline,
            _sampler: sampler,
            tex,
            view,
            bg,
            params_buf,
            target_format,
            srgb_target,
        }
    }

    /// Upload `pixels` (1280x720 u32 ARGB) and draw them aspect-fit into a
    /// `target_w` x `target_h` surface (letterboxed / pillarboxed with black).
    pub fn draw(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        pixels: &[u32],
        target_w: u32,
        target_h: u32,
    ) {
        if pixels.len() < (UI_W * UI_H) as usize {
            return;
        }
        let src_aspect = UI_W as f32 / UI_H as f32;
        let dst_aspect = target_w.max(1) as f32 / target_h.max(1) as f32;
        let (sx, sy) = if dst_aspect > src_aspect {
            (src_aspect / dst_aspect, 1.0f32)
        } else {
            (1.0f32, dst_aspect / src_aspect)
        };
        queue.write_buffer(&self.params_buf, 0, cast_slice(&[sx, sy, 0.0f32, 0.0f32]));
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            cast_slice(&pixels[..(UI_W * UI_H) as usize]),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(UI_W * 4),
                rows_per_image: Some(UI_H),
            },
            wgpu::Extent3d {
                width: UI_W,
                height: UI_H,
                depth_or_array_layers: 1,
            },
        );
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("ui_blit_enc"),
        });
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ui_blit_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(&self.pipeline);
            rp.set_bind_group(0, &self.bg, &[]);
            rp.draw(0..3, 0..1);
        }
        queue.submit(Some(enc.finish()));
    }
}

// Keep an unused-import anchor for future per-frame uniform data.
#[allow(dead_code)]
fn _anchor(_d: &wgpu::BindGroupLayout) {
    let _ = std::mem::size_of::<wgpu::util::BufferInitDescriptor<'static>>();
}
