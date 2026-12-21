use engine_core::{Assets, Mesh};
use engine_ecs::{Camera, ComputedWorldMatrix, MaterialComponent, MeshComponent, Transform, Visible};
use hecs::World;
use std::borrow::Cow;
use std::collections::HashMap;
use std::num::{NonZeroU32, NonZeroU64};

use bytemuck::{Pod, Zeroable};
use cgmath::{Matrix4, SquareMatrix, Vector3, Vector4};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct CameraUniform {
    pub view_proj: [[f32; 4]; 4],
    pub camera_pos: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct InstanceData {
    pub model: [[f32; 4]; 4],
    pub color: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct LightUniform {
    pub direction: [f32; 4],
    pub color: [f32; 4],
    pub ambient: [f32; 4],
}

pub struct MeshGpuData {
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub index_count: u32,
}

pub struct TextureGpuData {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    pub bind_group: Option<wgpu::BindGroup>,
}

pub struct RendererContext {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub format: wgpu::TextureFormat,
}

pub struct Renderer {
    pub ctx: RendererContext,
    pub render_pipeline: wgpu::RenderPipeline,
    pub camera_bind_group_layout: wgpu::BindGroupLayout,
    pub camera_bind_group: Option<wgpu::BindGroup>,
    pub camera_uniform_buffer: wgpu::Buffer,
    pub light_uniform_buffer: wgpu::Buffer,
    pub light_bind_group: Option<wgpu::BindGroup>,
    pub light_bind_group_layout: wgpu::BindGroupLayout,
    pub texture_bind_group_layout: wgpu::BindGroupLayout,
    pub mesh_cache: HashMap<String, MeshGpuData>,
    pub texture_cache: HashMap<String, TextureGpuData>,
    pub depth_texture: Option<wgpu::Texture>,
    pub depth_view: Option<wgpu::TextureView>,
    pub width: u32,
    pub height: u32,
}

impl Renderer {
    pub async fn new(width: u32, height: u32) -> Self {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            flags: wgpu::InstanceFlags::default(),
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .expect("Failed to find GPU adapter");
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("Kenga GPU Device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::default(),
            })
            .await
            .expect("Failed to request device");

        let format = wgpu::TextureFormat::Bgra8Unorm;

        let camera_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("camera_bind_group_layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(std::mem::size_of::<CameraUniform>() as u64),
                    },
                    count: None,
                }],
            });

        let light_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("light_bind_group_layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(std::mem::size_of::<LightUniform>() as u64),
                    },
                    count: None,
                }],
            });

        let texture_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("texture_bind_group_layout"),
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
                ],
            });

        let camera_uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Camera Uniform Buffer"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let light_uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Light Uniform Buffer"),
            size: std::mem::size_of::<LightUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Standard Shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(SHADER_CODE)),
        });

        let render_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Render Pipeline Layout"),
                bind_group_layouts: &[
                    &camera_bind_group_layout,
                    &light_bind_group_layout,
                    &texture_bind_group_layout,
                ],
                push_constant_ranges: &[],
            });

        let render_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Standard Render Pipeline"),
            layout: Some(&render_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![
                            0 => Float32x3,
                            1 => Float32x3,
                            2 => Float32x2,
                        ],
                    },
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<InstanceData>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![
                            3 => Float32x4,
                            4 => Float32x4,
                            5 => Float32x4,
                            6 => Float32x4,
                            7 => Float32x4,
                        ],
                    },
                ],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: Some(wgpu::Face::Back),
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let depth_texture = device.create_texture(&wgpu::TextureDescriptor {
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            label: Some("depth_texture"),
            view_formats: &[],
        });
        let depth_view = depth_texture.create_view(&wgpu::TextureViewDescriptor::default());

        Self {
            ctx: RendererContext {
                instance,
                adapter,
                device,
                queue,
                format,
            },
            render_pipeline,
            camera_bind_group_layout,
            camera_bind_group: None,
            camera_uniform_buffer,
            light_uniform_buffer,
            light_bind_group: None,
            light_bind_group_layout,
            texture_bind_group_layout,
            mesh_cache: HashMap::new(),
            texture_cache: HashMap::new(),
            depth_texture: Some(depth_texture),
            depth_view: Some(depth_view),
            width,
            height,
        }
    }

    pub fn upload_mesh(&mut self, name: &str, mesh: &Mesh) {
        if self.mesh_cache.contains_key(name) {
            return;
        }
        let vertices: Vec<Vertex> = mesh
            .positions
            .iter()
            .enumerate()
            .map(|(i, p)| Vertex {
                position: *p,
                normal: mesh.normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]),
                uv: mesh.uvs.get(i).copied().unwrap_or([0.0, 0.0]),
            })
            .collect();
        let indices: Vec<u32> = mesh.indices.iter().flat_map(|t| [t[0], t[1], t[2]]).collect();

        let vertex_buffer = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(&format!("VB_{}", name)),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
        let index_buffer = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(&format!("IB_{}", name)),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX,
            });

        self.mesh_cache.insert(
            name.to_string(),
            MeshGpuData {
                vertex_buffer,
                index_buffer,
                index_count: indices.len() as u32,
            },
        );
    }

    pub fn upload_all_assets(&mut self, assets: &Assets) {
        for (name, mesh) in &assets.meshes {
            self.upload_mesh(name, mesh);
        }
    }

    pub fn build_default_texture(&mut self) {
        let device = &self.ctx.device;
        let queue = &self.ctx.queue;
        let size = 2u32;
        let pixels = [255u8, 255, 255, 255].repeat((size * size) as usize);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            label: Some("default_tex"),
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: NonZeroU32::new(size * 4),
                rows_per_image: NonZeroU32::new(size),
            },
            wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            layout: &self.texture_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
            label: Some("default_texture_bind_group"),
        });
        self.texture_cache.insert(
            "__default".to_string(),
            TextureGpuData {
                texture,
                view,
                sampler,
                bind_group: Some(bind_group),
            },
        );
    }

    pub fn update_camera(&mut self, camera: &Camera, transform: &Transform) {
        let aspect = camera.aspect;
        let fovy = camera.fov_y;
        let proj = cgmath::perspective(cgmath::Rad(fovy), aspect, camera.near, camera.far);
        let eye = Vector3::new(
            transform.position[0],
            transform.position[1],
            transform.position[2],
        );
        let rot_x = Matrix4::from_angle_x(cgmath::Rad(transform.rotation[0]));
        let rot_y = Matrix4::from_angle_y(cgmath::Rad(transform.rotation[1]));
        let rot_z = Matrix4::from_angle_z(cgmath::Rad(transform.rotation[2]));
        let rot = rot_z * rot_y * rot_x;
        let forward = rot * Vector4::new(0.0, 0.0, -1.0, 0.0);
        let up = rot * Vector4::new(0.0, 1.0, 0.0, 0.0);
        let target = eye + Vector3::new(forward.x, forward.y, forward.z);
        let view = Matrix4::look_at_rh(
            eye,
            target,
            Vector3::new(up.x, up.y, up.z),
        );
        let view_proj = proj * view;
        let cam = CameraUniform {
            view_proj: convert_mat4(view_proj),
            camera_pos: [eye.x, eye.y, eye.z, 1.0],
        };
        self.ctx.queue.write_buffer(
            &self.camera_uniform_buffer,
            0,
            bytemuck::bytes_of(&cam),
        );
        self.camera_bind_group = Some(self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            layout: &self.camera_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: self.camera_uniform_buffer.as_entire_binding(),
            }],
            label: Some("camera_bind_group"),
        }));
    }

    pub fn update_default_light(&mut self) {
        let light = LightUniform {
            direction: [0.5, -0.8, 0.3, 0.0],
            color: [1.0, 0.95, 0.9, 1.0],
            ambient: [0.25, 0.28, 0.35, 1.0],
        };
        self.ctx.queue.write_buffer(
            &self.light_uniform_buffer,
            0,
            bytemuck::bytes_of(&light),
        );
        self.light_bind_group = Some(self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            layout: &self.light_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: self.light_uniform_buffer.as_entire_binding(),
            }],
            label: Some("light_bind_group"),
        }));
    }

    pub fn render_ecs_scene(&mut self, world: &World, target_view: &wgpu::TextureView, clear_color: wgpu::Color) {
        self.build_default_texture_if_missing();

        let mut instances: HashMap<String, Vec<InstanceData>> = HashMap::new();
        for (_, (mesh_comp, mat, world_mat, _vis)) in &world
            .query::<(&MeshComponent, &MaterialComponent, &ComputedWorldMatrix, &Visible)>()
        {
            let mesh_name = if let Some(mr) = &mesh_comp.mesh_ref {
                mr.name.clone()
            } else {
                continue;
            };
            if !self.mesh_cache.contains_key(&mesh_name) {
                continue;
            }
            let inst = InstanceData {
                model: world_mat.0,
                color: mat.albedo,
            };
            instances.entry(mesh_name).or_default().push(inst);
        }

        let mut enc = self.ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("main_render_encoder"),
        });
        {
            let mut rpass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main_render_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear_color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: self.depth_view.as_ref().unwrap(),
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            rpass.set_pipeline(&self.render_pipeline);
            if let Some(cam_bg) = &self.camera_bind_group {
                rpass.set_bind_group(0, cam_bg, &[]);
            }
            if let Some(light_bg) = &self.light_bind_group {
                rpass.set_bind_group(1, light_bg, &[]);
            }
            let default_tex_bg = self
                .texture_cache
                .get("__default")
                .and_then(|t| t.bind_group.as_ref());

            for (mesh_name, inst_list) in &instances {
                let mesh_gpu = self.mesh_cache.get(mesh_name).unwrap();
                let instance_buffer =
                    self.ctx
                        .device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("instance_buffer"),
                            contents: bytemuck::cast_slice(inst_list),
                            usage: wgpu::BufferUsages::VERTEX,
                        });
                rpass.set_vertex_buffer(0, mesh_gpu.vertex_buffer.slice(..));
                rpass.set_vertex_buffer(1, instance_buffer.slice(..));
                rpass.set_index_buffer(mesh_gpu.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                if let Some(tex_bg) = default_tex_bg {
                    rpass.set_bind_group(2, tex_bg, &[]);
                }
                rpass.draw_indexed(0..mesh_gpu.index_count, 0, 0..inst_list.len() as u32);
            }
        }
        self.ctx.queue.submit(Some(enc.finish()));
    }

    fn build_default_texture_if_missing(&mut self) {
        if !self.texture_cache.contains_key("__default") {
            self.build_default_texture();
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        let depth_texture = self.ctx.device.create_texture(&wgpu::TextureDescriptor {
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            label: Some("depth_texture"),
            view_formats: &[],
        });
        self.depth_view = Some(depth_texture.create_view(&wgpu::TextureViewDescriptor::default()));
        self.depth_texture = Some(depth_texture);
    }
}

fn convert_mat4(m: Matrix4<f32>) -> [[f32; 4]; 4] {
    [
        [m.x.x, m.x.y, m.x.z, m.x.w],
        [m.y.x, m.y.y, m.y.z, m.y.w],
        [m.z.x, m.z.y, m.z.z, m.z.w],
        [m.w.x, m.w.y, m.w.z, m.w.w],
    ]
}

const SHADER_CODE: &str = r#"
struct CameraUniform {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

struct LightUniform {
    direction: vec4<f32>,
    color: vec4<f32>,
    ambient: vec4<f32>,
};

@group(1) @binding(0)
var<uniform> light: LightUniform;

@group(2) @binding(0)
var base_color: texture_2d<f32>;
@group(2) @binding(1)
var base_color_sampler: sampler;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) inst_row0: vec4<f32>,
    @location(4) inst_row1: vec4<f32>,
    @location(5) inst_row2: vec4<f32>,
    @location(6) inst_row3: vec4<f32>,
    @location(7) inst_color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var model = mat4x4<f32>(
        input.inst_row0,
        input.inst_row1,
        input.inst_row2,
        input.inst_row3,
    );
    var world_pos = (model * vec4<f32>(input.position, 1.0)).xyz;
    var out: VertexOutput;
    out.position = camera.view_proj * vec4<f32>(world_pos, 1.0);
    out.world_pos = world_pos;
    var normal_mat = mat3x3<f32>(model);
    out.normal = normalize(normal_mat * input.normal);
    out.uv = input.uv;
    out.color = input.inst_color;
    return out;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    var tex_color = textureSample(base_color, base_color_sampler, input.uv);
    var albedo = input.color * tex_color;
    var N = normalize(input.normal);
    var L = normalize(-light.direction.xyz);
    var lambert = max(dot(N, L), 0.0);
    var V = normalize(camera.camera_pos.xyz - input.world_pos);
    var H = normalize(L + V);
    var spec = pow(max(dot(N, H), 0.0), 32.0);
    var ambient = light.ambient.rgb;
    var diffuse = light.color.rgb * lambert;
    var specular = light.color.rgb * spec * 0.3;
    var color = albedo.rgb * (ambient + diffuse) + specular;
    return vec4<f32>(color, albedo.a);
}
"#;

pub fn create_headless_renderer(width: u32, height: u32) -> Renderer {
    pollster::block_on(Renderer::new(width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires GPU hardware"]
    fn renderer_context_can_be_created() {
        let _r = create_headless_renderer(640, 480);
    }

    #[test]
    #[ignore = "requires GPU hardware"]
    fn mesh_upload_works() {
        let mut r = create_headless_renderer(640, 480);
        let mesh = Mesh {
            positions: vec![
                [-1.0, -1.0, 0.0],
                [1.0, -1.0, 0.0],
                [0.0, 1.0, 0.0],
            ],
            indices: vec![[0, 1, 2]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]],
        };
        r.upload_mesh("tri", &mesh);
        assert!(r.mesh_cache.contains_key("tri"));
        assert_eq!(r.mesh_cache["tri"].index_count, 3);
    }
}
