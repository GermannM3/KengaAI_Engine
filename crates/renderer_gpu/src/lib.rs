//! GPU renderer for NEPTUNE: BELOW ZERO (wgpu 29, MIT).
//!
//! Renders `engine_core::Scene` directly on the GPU into an internal HDR target
//! (sun shadow map -> forward pass -> ACES tonemap/bloom/vignette), then copies
//! the finished 1280x720 frame back as `u32` ARGB pixels (Bgra8 memory layout)
//! so the existing software HUD can be composited on top with zero conversion.

use bytemuck::{Pod, Zeroable};
use engine_core::{Assets, Mat4, Mesh, Scene};

mod blit;
mod tex;
pub use blit::{UiBlit, UI_H, UI_W};
pub use tex::{TexLayer, TextureSet, TEXTURE_LAYERS};
pub use wgpu;
use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::Instant;
use wgpu::util::DeviceExt;

pub const OUT_W: u32 = 1280;
pub const OUT_H: u32 = 720;
const SHADOW_SIZE: u32 = 2048;
pub const QUALITY_SIZES: [(u32, u32); 3] = [(640, 360), (960, 540), (1280, 720)];
const INST_STRIDE: u64 = std::mem::size_of::<GpuInstance>() as u64;
/// Maximum dynamic point lights evaluated per pixel in the forward pass.
pub const MAX_POINT_LIGHTS: usize = 16;

/// A dynamic point light: position, linear RGB colour, intensity and influence radius.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PointLight {
    pub pos: [f32; 3],
    pub color: [f32; 3],
    pub intensity: f32,
    pub radius: f32,
}

impl Default for PointLight {
    fn default() -> Self {
        Self {
            pos: [0.0; 3],
            color: [1.0, 1.0, 1.0],
            intensity: 1.0,
            radius: 8.0,
        }
    }
}

/// One render-ready particle billboard (additive, camera-facing).
/// `cell` selects an atlas cell from the texture set via `set_particle_atlas`
/// (`u16::MAX` or any cell when no atlas is set draws a procedural radial sprite).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ParticleInstance {
    pub pos: [f32; 3],
    pub size: f32,
    pub color: [f32; 4],
    pub cell: u16,
}

/// RGBA8 texture uploaded as the particle atlas (e.g. a decoded PNG).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FxTexture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// One render-ready surface decal (alpha-blended quad oriented by `normal`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DecalInstance {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub size: f32,
    pub color: [f32; 4],
}

#[derive(Clone)]
pub struct GpuConfig {
    pub quality: usize,
    pub fog_near: f32,
    pub fog_far: f32,
    pub fog_color_srgb: [u8; 3],
    pub ambient_top_srgb: [u8; 3],
    pub ambient_bot_srgb: [u8; 3],
    pub sun_color_srgb: [u8; 3],
    pub sun_intensity: f32,
    pub shadow_strength: f32,
    pub shadow_center: [f32; 3],
    pub exposure: f32,
    pub bloom: f32,
    pub vignette: f32,
    pub cull_distance: f32,
    /// Dynamic point lights for this frame (up to `MAX_POINT_LIGHTS`).
    pub point_lights: Vec<PointLight>,
    /// Screen-space ambient occlusion strength (0 = off, 0.55 = default).
    pub ssao: f32,
    /// SSAO world-space sample radius in metres.
    pub ssao_radius: f32,
    /// Screen-space reflection strength (0 = off, 0.7 = default).
    pub ssr: f32,
    /// SSR ray-march distance in metres.
    pub ssr_radius: f32,
    /// Frame time in seconds (written to `cam_pos.w`, drives water animation).
    pub time: f32,
    /// Cull sub-centimetre detail instances at long range (renderer-side LOD).
    pub lod_cull: bool,
}

impl Default for GpuConfig {
    fn default() -> Self {
        Self {
            quality: 2,
            fog_near: 38.0,
            fog_far: 102.0,
            fog_color_srgb: [44, 100, 146],
            ambient_top_srgb: [62, 108, 150],
            ambient_bot_srgb: [20, 26, 44],
            sun_color_srgb: [255, 240, 214],
            sun_intensity: 1.35,
            shadow_strength: 0.82,
            shadow_center: [0.0, 0.0, 0.0],
            exposure: 1.0,
            bloom: 0.9,
            vignette: 0.35,
            cull_distance: 170.0,
            point_lights: Vec::new(),
            ssao: 0.55,
            ssao_radius: 0.85,
            ssr: 0.7,
            ssr_radius: 12.0,
            time: 0.0,
            lod_cull: true,
        }
    }
}

impl GpuConfig {
    /// `post_params` uniform: x = SSAO strength, y = SSAO radius, z = SSR strength, w = SSR radius.
    pub fn post_params(&self) -> [f32; 4] {
        [self.ssao, self.ssao_radius, self.ssr, self.ssr_radius]
    }
}

// ---------------------------------------------------------------------------
// GPU data layouts
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct GpuVertex {
    pos: [f32; 3],
    nrm: [f32; 3],
    uv: [f32; 2],
    joints: [f32; 4],
    weights: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct GpuInstance {
    m0: [f32; 4],
    m1: [f32; 4],
    m2: [f32; 4],
    m3: [f32; 4],
    nm0: [f32; 4],
    nm1: [f32; 4],
    nm2: [f32; 4],
    color: [f32; 4],
    params: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct FrameUbo {
    view_proj: [[f32; 4]; 4],
    light_vp: [[f32; 4]; 4],
    cam_pos: [f32; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
    ambient_top: [f32; 4],
    ambient_bot: [f32; 4],
    fog_color: [f32; 4],
    fog_params: [f32; 4],
    viewport: [f32; 4],
    inv_view_proj: [[f32; 4]; 4],
    /// x = SSAO strength, y = SSAO radius (m), z = SSR strength, w = SSR radius (m).
    post_params: [f32; 4],
    /// x = active point light count, yzw unused.
    light_meta: [f32; 4],
    /// xyz = world position, w = radius.
    light_pos: [[f32; 4]; MAX_POINT_LIGHTS],
    /// rgb = linear colour * intensity, w = unused.
    light_col: [[f32; 4]; MAX_POINT_LIGHTS],
}

const V_ATTRS: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
    0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 12 => Float32x4, 13 => Float32x4
];
const I_ATTRS: [wgpu::VertexAttribute; 9] = wgpu::vertex_attr_array![
    3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4,
    7 => Float32x4, 8 => Float32x4, 9 => Float32x4, 10 => Float32x4, 11 => Float32x4
];

fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GpuVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &V_ATTRS,
    }
}

fn instance_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: INST_STRIDE,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &I_ATTRS,
    }
}

// FX vertex formats: 6 vertices per particle/decal (two triangles, corners in -1..1).
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct FxParticleVertex {
    center: [f32; 3],
    corner: [f32; 2],
    size: f32,
    color: [f32; 4],
    /// Atlas cell rect: xy = origin uv, zw = size uv; x < 0 = procedural sprite.
    rect: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct FxDecalVertex {
    center: [f32; 3],
    corner: [f32; 2],
    normal: [f32; 3],
    size: f32,
    color: [f32; 4],
}

const PART_ATTRS: [wgpu::VertexAttribute; 5] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32, 3 => Float32x4, 4 => Float32x4];
const DECAL_ATTRS: [wgpu::VertexAttribute; 5] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x3, 3 => Float32, 4 => Float32x4];

fn particle_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<FxParticleVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &PART_ATTRS,
    }
}

fn decal_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<FxDecalVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &DECAL_ATTRS,
    }
}

const QUAD_CORNERS: [[f32; 2]; 6] = [
    [-1.0, -1.0],
    [1.0, -1.0],
    [1.0, 1.0],
    [-1.0, -1.0],
    [1.0, 1.0],
    [-1.0, 1.0],
];

struct GpuMesh {
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    index_count: u32,
    /// Mesh-local bounding radius (used by the renderer-side LOD cull).
    radius: f32,
}

struct SkyGpu {
    _tex: wgpu::Texture,
    _view: wgpu::TextureView,
    bg: wgpu::BindGroup,
}

/// GPU material texture arrays (16 layers x 3 maps) + shared sampler.
struct GpuTex {
    _albedo: wgpu::Texture,
    _normal: wgpu::Texture,
    _orm: wgpu::Texture,
    albedo_view: wgpu::TextureView,
    normal_view: wgpu::TextureView,
    orm_view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    size: u32,
    layers: u32,
}

fn write_tex_layer(queue: &wgpu::Queue, tex: &wgpu::Texture, layer: u32, base: &[u8], size: u32) {
    let mut s = size.max(1);
    let mut cur = base.to_vec();
    let mut mip = 0u32;
    loop {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: mip,
                origin: wgpu::Origin3d { x: 0, y: 0, z: layer },
                aspect: wgpu::TextureAspect::All,
            },
            &cur,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(s * 4),
                rows_per_image: Some(s),
            },
            wgpu::Extent3d {
                width: s,
                height: s,
                depth_or_array_layers: 1,
            },
        );
        if s <= 1 {
            break;
        }
        cur = tex::downsample(&cur, s);
        s /= 2;
        mip += 1;
    }
}

fn create_tex_arrays(device: &wgpu::Device, queue: &wgpu::Queue, set: &TextureSet) -> GpuTex {
    let size = set.size;
    let layers = set.layers.len() as u32;
    let mips = tex::mip_count(size);
    let make = |label: &str| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: layers,
            },
            mip_level_count: mips,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    };
    let albedo = make("mat_albedo");
    let normal = make("mat_normal");
    let orm = make("mat_orm");
    for (li, l) in set.layers.iter().enumerate() {
        let z = li as u32;
        write_tex_layer(queue, &albedo, z, &l.albedo, size);
        write_tex_layer(queue, &normal, z, &l.normal, size);
        write_tex_layer(queue, &orm, z, &l.orm, size);
    }
    let view = |t: &wgpu::Texture| {
        t.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        })
    };
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("mat_sampler"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        address_mode_w: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        anisotropy_clamp: 8,
        lod_min_clamp: 0.0,
        lod_max_clamp: 32.0,
        ..Default::default()
    });
    GpuTex {
        albedo_view: view(&albedo),
        normal_view: view(&normal),
        orm_view: view(&orm),
        _albedo: albedo,
        _normal: normal,
        _orm: orm,
        sampler,
        size,
        layers,
    }
}

// ---------------------------------------------------------------------------
// Math
// ---------------------------------------------------------------------------

type M4 = [[f32; 4]; 4];

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = dot(v, v).sqrt().max(1e-8);
    [v[0] / l, v[1] / l, v[2] / l]
}
fn len3(v: [f32; 3]) -> f32 {
    dot(v, v).sqrt()
}

fn mat_mul(a: M4, b: M4) -> M4 {
    let mut r = [[0.0f32; 4]; 4];
    for (i, row) in r.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j] + a[i][3] * b[3][j];
        }
    }
    r
}

/// Row-major Mat4 -> WGSL column-major matrix (columns as vec4 arrays).
fn to_cols(m: M4) -> M4 {
    let mut c = [[0.0f32; 4]; 4];
    for r in 0..4 {
        for k in 0..4 {
            c[k][r] = m[r][k];
        }
    }
    c
}

/// General 4x4 inverse (row-major) via Gauss-Jordan elimination in f64.
/// Returns identity for a singular matrix.
fn mat_inv(m: M4) -> M4 {
    let mut a = [[0.0f64; 8]; 4];
    for r in 0..4 {
        for c in 0..4 {
            a[r][c] = m[r][c] as f64;
        }
        a[r][4 + r] = 1.0;
    }
    for col in 0..4 {
        let mut piv = col;
        for r in (col + 1)..4 {
            if a[r][col].abs() > a[piv][col].abs() {
                piv = r;
            }
        }
        if a[piv][col].abs() < 1e-12 {
            return Mat4::identity().m;
        }
        a.swap(col, piv);
        let d = a[col][col];
        for c in 0..8 {
            a[col][c] /= d;
        }
        for r in 0..4 {
            if r != col {
                let f = a[r][col];
                if f != 0.0 {
                    for c in 0..8 {
                        a[r][c] -= f * a[col][c];
                    }
                }
            }
        }
    }
    let mut out = [[0.0f32; 4]; 4];
    for r in 0..4 {
        for c in 0..4 {
            out[r][c] = a[r][4 + c] as f32;
        }
    }
    out
}

fn look_at_rh(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> M4 {
    let f = normalize(sub(target, eye));
    let s = normalize(cross(f, up));
    let u = cross(s, f);
    [
        [s[0], s[1], s[2], -dot(s, eye)],
        [u[0], u[1], u[2], -dot(u, eye)],
        [-f[0], -f[1], -f[2], dot(f, eye)],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// Right-handed perspective with wgpu depth range 0..1.
fn perspective_rh(fov_y: f32, aspect: f32, near: f32, far: f32) -> M4 {
    let f = 1.0 / (fov_y * 0.5).tan();
    let a = far / (near - far);
    let b = far * near / (near - far);
    [
        [f / aspect, 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, a, b],
        [0.0, 0.0, -1.0, 0.0],
    ]
}

/// Right-handed orthographic with wgpu depth range 0..1.
fn ortho_rh(l: f32, r: f32, b: f32, t: f32, near: f32, far: f32) -> M4 {
    [
        [2.0 / (r - l), 0.0, 0.0, -(r + l) / (r - l)],
        [0.0, 2.0 / (t - b), 0.0, -(t + b) / (t - b)],
        [0.0, 0.0, -1.0 / (far - near), -near / (far - near)],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn rot_x(a: f32, v: [f32; 3]) -> [f32; 3] {
    let (s, c) = a.sin_cos();
    [v[0], c * v[1] - s * v[2], s * v[1] + c * v[2]]
}
fn rot_y(a: f32, v: [f32; 3]) -> [f32; 3] {
    let (s, c) = a.sin_cos();
    [c * v[0] + s * v[2], v[1], -s * v[0] + c * v[2]]
}
fn rot_z(a: f32, v: [f32; 3]) -> [f32; 3] {
    let (s, c) = a.sin_cos();
    [c * v[0] - s * v[1], s * v[0] + c * v[1], v[2]]
}
/// Local rotation (pitch, yaw, roll) applied to a direction.
/// Camera convention: pitch around local X first, then yaw around world Y,
/// then roll around local Z — matches `render.rs::cam_forward` / `to_cam`
/// and `renderer_soft::rotate_zyx`. (Applying yaw before pitch tilted and
/// rolled the view whenever yaw and pitch were both non-zero.)
fn apply_rot(r: [f32; 3], v: [f32; 3]) -> [f32; 3] {
    let v = rot_x(r[0], v);
    let v = rot_y(r[1], v);
    rot_z(r[2], v)
}

fn srgb_lut() -> &'static [f32; 256] {
    static LUT: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| {
        let mut t = [0.0f32; 256];
        for (i, v) in t.iter_mut().enumerate() {
            *v = (i as f32 / 255.0).powf(2.2);
        }
        t
    })
}

fn lin3(c: [u8; 3]) -> [f32; 3] {
    let l = srgb_lut();
    [l[c[0] as usize], l[c[1] as usize], l[c[2] as usize]]
}

/// Decode `K<mat>_<rrggbb>_<name>` style with the same fallbacks as renderer_soft.
/// Prefixes: `K` = world-planar texture mapping, `M`/`G` = mesh-UV mapping.
fn node_style(id: &str) -> ([u8; 3], u8, bool) {
    if let Some((prefix, rest)) = id.split_at_checked(1) {
        if prefix == "K" || prefix == "M" || prefix == "G" {
            let mut parts = rest.splitn(3, '_');
            if let (Some(mat), Some(hex)) = (parts.next(), parts.next()) {
                if let (Ok(material_id), 6) = (mat.parse::<u8>(), hex.len()) {
                    if let Ok(rgb) = u32::from_str_radix(hex, 16) {
                        return (
                            [
                                ((rgb >> 16) & 0xFF) as u8,
                                ((rgb >> 8) & 0xFF) as u8,
                                (rgb & 0xFF) as u8,
                            ],
                            material_id,
                            prefix != "K",
                        );
                    }
                }
            }
        }
    }
    if id.contains("player") {
        return ([64, 224, 208], 12, false);
    }
    if id.contains("enemy") || id.contains("boss") {
        return ([239, 76, 92], 4, false);
    }
    if id.contains("ground") || id.contains("floor") {
        return ([44, 72, 96], 0, false);
    }
    ([150, 170, 200], 4, false)
}

// ---------------------------------------------------------------------------
// Renderer
// ---------------------------------------------------------------------------

pub struct GpuRenderer {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pub adapter_name: String,
    pub backend: String,

    frame_layout: wgpu::BindGroupLayout,
    shadow_layout: wgpu::BindGroupLayout,
    sky_layout: wgpu::BindGroupLayout,
    tex_layout: wgpu::BindGroupLayout,
    frame_buf: wgpu::Buffer,
    frame_bg: wgpu::BindGroup,
    skin_buf: wgpu::Buffer,
    skin_cap: usize,

    shadow_pipeline: wgpu::RenderPipeline,
    main_pipeline: wgpu::RenderPipeline,
    sky_pipeline: wgpu::RenderPipeline,
    final_pipeline: wgpu::RenderPipeline,
    decal_pipeline: wgpu::RenderPipeline,
    particle_pipeline: wgpu::RenderPipeline,
    fx_layout: wgpu::BindGroupLayout,
    fx_bg: wgpu::BindGroup,
    fx_vb: wgpu::Buffer,
    fx_cap: usize,
    fx_atlas_tex: wgpu::Texture,
    fx_atlas_view: wgpu::TextureView,
    fx_atlas_sampler: wgpu::Sampler,
    fx_atlas_size: (u32, u32),
    fx_atlas_grid: (u32, u32),
    particles: Vec<ParticleInstance>,
    decals: Vec<DecalInstance>,

    shadow_view: wgpu::TextureView,
    shadow_bg: wgpu::BindGroup,
    shadow_sampler: wgpu::Sampler,
    tex_gpu: GpuTex,

    meshes: std::collections::HashMap<String, GpuMesh>,
    inst_buf: wgpu::Buffer,
    inst_cap: usize,

    internal: (u32, u32),
    scene_tex: wgpu::Texture,
    scene_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    scene_bg: wgpu::BindGroup,

    final_tex: wgpu::Texture,
    final_view: wgpu::TextureView,
    readback: wgpu::Buffer,

    sky: Option<SkyGpu>,
    sky_district: Option<u32>,

    pixels: Vec<u32>,
    pub last_ms: f32,
    pub last_instances: usize,
    /// Instances skipped this frame by the renderer-side distance LOD cull.
    pub last_lod_culled: usize,
    /// Particle billboards drawn in the last frame.
    pub last_particles: usize,
    /// Surface decals drawn in the last frame.
    pub last_decals: usize,
}

impl GpuRenderer {
    pub fn instance(&self) -> &wgpu::Instance {
        &self.instance
    }
    pub fn adapter(&self) -> &wgpu::Adapter {
        &self.adapter
    }
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn new() -> Result<Self, String> {
        pollster::block_on(Self::new_async())
    }

    async fn new_async() -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            flags: wgpu::InstanceFlags::default(),
            memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
            backend_options: wgpu::BackendOptions::default(),
            display: None,
        });
        let adapter = match instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
        {
            Ok(a) => a,
            Err(_) => instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface: None,
                    force_fallback_adapter: true,
                })
                .await
                .map_err(|e| format!("GPU-адаптер не найден: {e}"))?,
        };
        let info = adapter.get_info();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("Neptune GPU"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::default(),
                trace: wgpu::Trace::Off,
            })
            .await
            .map_err(|e| format!("GPU-устройство недоступно: {e}"))?;
        device.on_uncaptured_error(std::sync::Arc::new(|err| {
            eprintln!("[wgpu error] {err}");
        }));

        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frame_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(std::mem::size_of::<FrameUbo>() as u64),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(64),
                    },
                    count: None,
                },
            ],
        });
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Depth,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        // Two-entry layout for the sky blit (colour + sampler).
        let sky_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sky_layout"),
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
        let tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tex_layout"),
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
                // Scene depth for SSAO in the final post pass.
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Depth,
                    },
                    count: None,
                },
            ],
        });

        let frame_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("FrameUbo"),
            size: std::mem::size_of::<FrameUbo>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let skin_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("skin_mats"),
            size: 64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let skin_cap = 64usize;
        let frame_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame_bg"),
            layout: &frame_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: frame_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: skin_buf.as_entire_binding(),
                },
            ],
        });

        // Shaders.
        let main_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("neptune_main_wgsl"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("shader.wgsl"))),
        });
        let post_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("neptune_post_wgsl"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("post.wgsl"))),
        });
        let fx_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("neptune_fx_wgsl"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("fx.wgsl"))),
        });

        let shadow_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow_pl"),
            bind_group_layouts: &[Some(&frame_layout)],
            immediate_size: 0,
        });
        let main_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("main_pl"),
            bind_group_layouts: &[Some(&frame_layout), Some(&shadow_layout)],
            immediate_size: 0,
        });
        let post_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post_pl"),
            bind_group_layouts: &[Some(&frame_layout), Some(&tex_layout)],
            immediate_size: 0,
        });
        let sky_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky_pl"),
            bind_group_layouts: &[Some(&frame_layout), Some(&sky_layout)],
            immediate_size: 0,
        });
        // FX (particles + decals): frame uniform + particle atlas texture/sampler.
        let fx_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fx_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(std::mem::size_of::<FrameUbo>() as u64),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let fx_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fx_pl"),
            bind_group_layouts: &[Some(&fx_layout)],
            immediate_size: 0,
        });
        // Default particle atlas: a 1x1 white texel (cells without an atlas are procedural).
        let fx_atlas_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fx_atlas_default"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &fx_atlas_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255u8, 255, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let fx_atlas_view = fx_atlas_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let fx_atlas_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("fx_atlas_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let fx_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fx_bg"),
            layout: &fx_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: frame_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&fx_atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&fx_atlas_sampler),
                },
            ],
        });

        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow_pipeline"),
            layout: Some(&shadow_pl),
            vertex: wgpu::VertexState {
                module: &main_sm,
                entry_point: Some("vs_shadow"),
                compilation_options: Default::default(),
                buffers: &[vertex_layout(), instance_layout()],
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.5,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let main_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("main_pipeline"),
            layout: Some(&main_pl),
            vertex: wgpu::VertexState {
                module: &main_sm,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[vertex_layout(), instance_layout()],
            },
            fragment: Some(wgpu::FragmentState {
                module: &main_sm,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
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
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let sky_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky_pipeline"),
            layout: Some(&sky_pl),
            vertex: wgpu::VertexState {
                module: &post_sm,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &post_sm,
                entry_point: Some("fs_sky"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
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
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let final_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("final_pipeline"),
            layout: Some(&post_pl),
            vertex: wgpu::VertexState {
                module: &post_sm,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &post_sm,
                entry_point: Some("fs_final"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Bgra8UnormSrgb,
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

        let fx_primitive = wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        };
        let fx_depth = wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        };
        let decal_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("decal_pipeline"),
            layout: Some(&fx_pl),
            vertex: wgpu::VertexState {
                module: &fx_sm,
                entry_point: Some("vs_decal"),
                compilation_options: Default::default(),
                buffers: &[decal_layout()],
            },
            fragment: Some(wgpu::FragmentState {
                module: &fx_sm,
                entry_point: Some("fs_decal"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: fx_primitive,
            depth_stencil: Some(fx_depth.clone()),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let particle_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("particle_pipeline"),
            layout: Some(&fx_pl),
            vertex: wgpu::VertexState {
                module: &fx_sm,
                entry_point: Some("vs_particle"),
                compilation_options: Default::default(),
                buffers: &[particle_layout()],
            },
            fragment: Some(wgpu::FragmentState {
                module: &fx_sm,
                entry_point: Some("fs_particle"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: fx_primitive,
            depth_stencil: Some(fx_depth),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        // Shadow map.
        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow_map"),
            size: wgpu::Extent3d {
                width: SHADOW_SIZE,
                height: SHADOW_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow_cmp_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let tex_gpu = create_tex_arrays(&device, &queue, &TextureSet::placeholder());
        let shadow_bg = Self::make_shadow_bg(
            &device,
            &shadow_layout,
            &shadow_view,
            &shadow_sampler,
            &tex_gpu,
        );

        // Final 1280x720 Bgra8UnormSrgb target + readback buffer (5120 bytes/row, 256-aligned).
        let final_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("final_target"),
            size: wgpu::Extent3d {
                width: OUT_W,
                height: OUT_H,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let final_view = final_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (OUT_W * OUT_H * 4) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Placeholder targets; ensure_size builds the real ones.
        let (scene_tex, scene_view, depth_view, scene_bg) =
            Self::build_targets(&device, &tex_layout, 1, 1);
        let inst_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("instances"),
            size: (INST_STRIDE * 256).max(4096) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let inst_cap = (INST_STRIDE * 256).max(4096) as usize;
        let fx_vb = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fx_vertices"),
            size: 4096,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fx_cap = 4096usize;

        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            adapter_name: format!("{} ({:?})", info.name, info.backend),
            backend: format!("{:?}", info.backend),
            frame_layout,
            shadow_layout,
            sky_layout,
            tex_layout,
            frame_buf,
            frame_bg,
            skin_buf,
            skin_cap,
            shadow_pipeline,
            main_pipeline,
            sky_pipeline,
            final_pipeline,
            decal_pipeline,
            particle_pipeline,
            fx_layout,
            fx_bg,
            fx_vb,
            fx_cap,
            fx_atlas_tex,
            fx_atlas_view,
            fx_atlas_sampler,
            fx_atlas_size: (1, 1),
            fx_atlas_grid: (0, 0),
            particles: Vec::new(),
            decals: Vec::new(),
            shadow_view,
            shadow_bg,
            shadow_sampler,
            tex_gpu,
            meshes: std::collections::HashMap::new(),
            inst_buf,
            inst_cap,
            internal: (1, 1),
            scene_tex,
            scene_view,
            depth_view,
            scene_bg,
            final_tex,
            final_view,
            readback,
            sky: None,
            sky_district: None,
            pixels: vec![0xFF00_0000; (OUT_W * OUT_H) as usize],
            last_ms: 0.0,
            last_instances: 0,
            last_lod_culled: 0,
            last_particles: 0,
            last_decals: 0,
        })
    }

    /// Upload a particle atlas: RGBA8 pixels split into `cols × rows` cells.
    /// Particle instances with `cell < cols * rows` then sample that cell;
    /// `cell == u16::MAX` (or no atlas) keeps the procedural radial sprite.
    pub fn set_particle_atlas(&mut self, tex: &FxTexture, cols: u32, rows: u32) -> Result<(), String> {
        if tex.width == 0 || tex.height == 0 || cols == 0 || rows == 0 {
            return Err("частицы: пустой атлас".to_string());
        }
        if tex.rgba.len() != (tex.width as usize) * (tex.height as usize) * 4 {
            return Err(format!(
                "частицы: размер буфера {} не равен {}×{}×4",
                tex.rgba.len(),
                tex.width,
                tex.height
            ));
        }
        if tex.width % cols != 0 || tex.height % rows != 0 {
            return Err(format!(
                "частицы: атлас {}×{} не делится на сетку {}×{}",
                tex.width, tex.height, cols, rows
            ));
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fx_atlas"),
            size: wgpu::Extent3d {
                width: tex.width,
                height: tex.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &tex.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(tex.width * 4),
                rows_per_image: Some(tex.height),
            },
            wgpu::Extent3d {
                width: tex.width,
                height: tex.height,
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.fx_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fx_bg"),
            layout: &self.fx_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.frame_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.fx_atlas_sampler),
                },
            ],
        });
        self.fx_atlas_tex = texture;
        self.fx_atlas_view = view;
        self.fx_atlas_size = (tex.width, tex.height);
        self.fx_atlas_grid = (cols, rows);
        Ok(())
    }

    /// Active particle atlas: `Some((width, height, cols, rows))` once uploaded.
    pub fn particle_atlas(&self) -> Option<(u32, u32, u32, u32)> {
        if self.fx_atlas_grid.0 == 0 || self.fx_atlas_grid.1 == 0 {
            None
        } else {
            Some((self.fx_atlas_size.0, self.fx_atlas_size.1, self.fx_atlas_grid.0, self.fx_atlas_grid.1))
        }
    }

    /// Replace the particle billboards drawn by the next `render()` call.
    pub fn set_particles(&mut self, particles: &[ParticleInstance]) {
        self.particles.clear();
        self.particles.extend_from_slice(particles);
    }

    /// Replace the surface decals drawn by the next `render()` call.
    pub fn set_decals(&mut self, decals: &[DecalInstance]) {
        self.decals.clear();
        self.decals.extend_from_slice(decals);
    }

    /// Remove all particles and decals.
    pub fn clear_fx(&mut self) {
        self.particles.clear();
        self.decals.clear();
    }

    fn make_shadow_bg(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        shadow_view: &wgpu::TextureView,
        shadow_sampler: &wgpu::Sampler,
        tex: &GpuTex,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow_bg"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(shadow_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&tex.albedo_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&tex.normal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&tex.orm_view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&tex.sampler),
                },
            ],
        })
    }

    /// Replace the material texture array (16 layers; albedo detail, normal, ORM)
    /// and rebuild the bind group. Cheap to call once after loading textures.
    pub fn set_textures(&mut self, set: TextureSet) -> Result<(), String> {
        set.validate()?;
        let tex_gpu = create_tex_arrays(&self.device, &self.queue, &set);
        self.shadow_bg = Self::make_shadow_bg(
            &self.device,
            &self.shadow_layout,
            &self.shadow_view,
            &self.shadow_sampler,
            &tex_gpu,
        );
        self.tex_gpu = tex_gpu;
        Ok(())
    }

    /// (texture size, layer count) of the active material texture array.
    pub fn texture_info(&self) -> (u32, u32) {
        (self.tex_gpu.size, self.tex_gpu.layers)
    }

    fn build_targets(
        device: &wgpu::Device,
        tex_layout: &wgpu::BindGroupLayout,
        w: u32,
        h: u32,
    ) -> (wgpu::Texture, wgpu::TextureView, wgpu::TextureView, wgpu::BindGroup) {
        let scene_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene_hdr"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let scene_view = scene_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene_depth"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("post_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene_bg"),
            layout: tex_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&scene_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&depth_view),
                },
            ],
        });
        (scene_tex, scene_view, depth_view, bg)
    }

    fn ensure_size(&mut self, w: u32, h: u32) {
        if self.internal == (w, h) {
            return;
        }
        let (tex, view, depth, bg) = Self::build_targets(&self.device, &self.tex_layout, w, h);
        self.scene_tex = tex;
        self.scene_view = view;
        self.depth_view = depth;
        self.scene_bg = bg;
        self.internal = (w, h);
    }

    fn pack_mesh(mesh: &Mesh) -> Option<(Vec<GpuVertex>, Vec<u32>, f32)> {
        if mesh.positions.is_empty() || mesh.indices.is_empty() {
            return None;
        }
        let n = mesh.positions.len();
        let mut verts = Vec::with_capacity(n);
        for i in 0..n {
            let j = mesh.joints.get(i).copied().unwrap_or([0, 0, 0, 0]);
            let w = mesh.weights.get(i).copied().unwrap_or([1.0, 0.0, 0.0, 0.0]);
            verts.push(GpuVertex {
                pos: mesh.positions[i],
                nrm: mesh.normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]),
                uv: mesh.uvs.get(i).copied().unwrap_or([0.0, 0.0]),
                joints: [j[0] as f32, j[1] as f32, j[2] as f32, j[3] as f32],
                weights: w,
            });
        }
        let mut indices: Vec<u32> = Vec::with_capacity(mesh.indices.len() * 3);
        for t in &mesh.indices {
            indices.extend_from_slice(&[t[0], t[1], t[2]]);
        }
        let mut radius = 0.0f32;
        for p in &mesh.positions {
            radius = radius.max((p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt());
        }
        Some((verts, indices, radius))
    }

    fn upload_mesh(&self, mesh: &Mesh) -> Option<GpuMesh> {
        let (verts, indices, radius) = Self::pack_mesh(mesh)?;
        let vb = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("neptune_vb"),
                contents: bytemuck::cast_slice(&verts),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            });
        let ib = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("neptune_ib"),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            });
        Some(GpuMesh {
            vb,
            ib,
            index_count: indices.len() as u32,
            radius,
        })
    }

    /// Upload/replace a dynamic mesh (same name as in `Assets::meshes`, e.g. cloth).
    /// Buffers are reused through `write_buffer` while vertex/index counts match;
    /// otherwise the mesh is re-uploaded with the new topology.
    pub fn update_mesh(&mut self, name: &str, mesh: &Mesh) {
        let Some((verts, indices, radius)) = Self::pack_mesh(mesh) else { return };
        let vbytes: &[u8] = bytemuck::cast_slice(&verts);
        let ibytes: &[u8] = bytemuck::cast_slice(&indices);
        if let Some(gm) = self.meshes.get(name) {
            if gm.vb.size() as usize == vbytes.len()
                && gm.ib.size() as usize == ibytes.len()
                && gm.index_count == indices.len() as u32
            {
                self.queue.write_buffer(&gm.vb, 0, vbytes);
                self.queue.write_buffer(&gm.ib, 0, ibytes);
                return;
            }
        }
        let vb = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("neptune_vb_dyn"),
                contents: vbytes,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            });
        let ib = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("neptune_ib_dyn"),
                contents: ibytes,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            });
        self.meshes.insert(
            name.to_string(),
            GpuMesh {
                vb,
                ib,
                index_count: indices.len() as u32,
                radius,
            },
        );
    }

    fn set_sky(&mut self, district: u32, pixels: &[u32]) -> Result<(), String> {
        if self.sky_district == Some(district) && self.sky.is_some() {
            return Ok(());
        }
        if pixels.len() < (OUT_W * OUT_H) as usize {
            return Err("небо: недостаточно пикселей".to_string());
        }
        let mut rgba = Vec::with_capacity((OUT_W * OUT_H * 4) as usize);
        for &p in &pixels[..(OUT_W * OUT_H) as usize] {
            rgba.extend_from_slice(&[
                ((p >> 16) & 0xFF) as u8,
                ((p >> 8) & 0xFF) as u8,
                (p & 0xFF) as u8,
                255,
            ]);
        }
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sky_atlas"),
            size: wgpu::Extent3d {
                width: OUT_W,
                height: OUT_H,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(OUT_W * 4),
                rows_per_image: Some(OUT_H),
            },
            wgpu::Extent3d {
                width: OUT_W,
                height: OUT_H,
                depth_or_array_layers: 1,
            },
        );
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sky_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky_bg"),
            layout: &self.sky_layout,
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
        });
        self.sky = Some(SkyGpu {
            _tex: tex,
            _view: view,
            bg,
        });
        self.sky_district = Some(district);
        Ok(())
    }

    /// Render the scene and return the final 1280x720 ARGB frame (Bgra8 memory layout).
    pub fn render(
        &mut self,
        scene: &Scene,
        assets: &Assets,
        district: u32,
        sky_pixels: &[u32],
        cfg: &GpuConfig,
    ) -> Result<&[u32], String> {
        let t0 = Instant::now();
        let (iw, ih) = QUALITY_SIZES[cfg.quality.min(2)];
        self.ensure_size(iw, ih);
        // Upload meshes lazily (assets are immutable after world build).
        for (name, mesh) in &assets.meshes {
            if !self.meshes.contains_key(name) {
                if let Some(gm) = self.upload_mesh(mesh) {
                    self.meshes.insert(name.clone(), gm);
                }
            }
        }
        self.set_sky(district, sky_pixels)?;

        let wm = scene.world_matrices();
        let cam_i = scene.find("camera");
        let (eye, cam_rot) = match cam_i {
            Some(i) if i < wm.len() => {
                (wm[i].transform_point([0.0, 0.0, 0.0]), scene.nodes[i].r)
            }
            _ => ([0.0, 6.0, 14.0], [-0.15, 0.0, 0.0]),
        };
        let fwd = normalize(apply_rot(cam_rot, [0.0, 0.0, -1.0]));
        let up = normalize(apply_rot(cam_rot, [0.0, 1.0, 0.0]));
        let view = look_at_rh(eye, add(eye, fwd), up);
        let proj = perspective_rh(60f32.to_radians(), iw as f32 / ih as f32, 0.12, 900.0);
        let view_proj = mat_mul(proj, view);

        let light_rot = scene
            .find("light")
            .and_then(|i| scene.nodes.get(i))
            .map(|n| n.r)
            .unwrap_or([-0.75, 0.6, 0.1]);
        let travel = normalize(apply_rot(light_rot, [0.0, 0.0, -1.0]));
        let mut to_sun = [-travel[0], -travel[1], -travel[2]];
        if to_sun[1] < 0.30 {
            to_sun[1] = 0.30;
        }
        let to_sun = normalize(to_sun);
        let center = cfg.shadow_center;
        let light_eye = add(center, [to_sun[0] * 130.0, to_sun[1] * 130.0, to_sun[2] * 130.0]);
        let light_view = look_at_rh(light_eye, center, [0.0, 1.0, 0.0]);
        let light_proj = ortho_rh(-70.0, 70.0, -70.0, 70.0, 1.0, 280.0);
        let light_vp = mat_mul(light_proj, light_view);

        let debug_tex = if std::env::var("NEPTUNE_DEBUG_TEX").is_ok() { 1.0 } else { 0.0 };
        // Collect instances grouped by mesh name. Skinned nodes bind their mesh to the
        // root node transform and append the skin's joint palette to `skin_mats`.
        let mut buckets: BTreeMap<&str, Vec<GpuInstance>> = BTreeMap::new();
        let lut = srgb_lut();
        let mut lod_culled = 0usize;
        let mut skin_mats: Vec<f32> = Vec::new();
        let mut skin_base_by_id: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        for (i, n) in scene.nodes.iter().enumerate() {
            if n.id == "root" || n.id == "camera" || n.id == "light" {
                continue;
            }
            let Some(mesh_name) = n.mesh_name() else {
                continue;
            };
            // Hidden nodes (e.g. unselected weapons, dormant boss shell) use s = 0.
            if n.s[0].abs() < 1e-6 || n.s[1].abs() < 1e-6 || n.s[2].abs() < 1e-6 {
                continue;
            }
            if !self.meshes.contains_key(mesh_name) {
                continue;
            }
            let (world, skin_base) = if let Some(sid) = n.skin {
                let Some(&root_idx) = scene.skin_roots.get(sid as usize) else {
                    continue;
                };
                let root_world = wm.get(root_idx).copied().unwrap_or_else(Mat4::identity);
                let base = *skin_base_by_id.entry(sid).or_insert_with(|| {
                    let start = (skin_mats.len() / 16) as u32;
                    match scene.skin_palettes.get(sid as usize) {
                        Some(pal) if !pal.is_empty() => {
                            for m in pal {
                                // Row-major Mat4 -> 4 column-major vec4 columns.
                                for col in 0..4 {
                                    for row in 0..4 {
                                        skin_mats.push(m.m[row][col]);
                                    }
                                }
                            }
                        }
                        _ => skin_mats.extend_from_slice(&[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]),
                    }
                    start
                });
                (root_world, base as f32)
            } else {
                (wm.get(i).copied().unwrap_or_else(Mat4::identity), -1.0)
            };
            let wp = world.transform_point([0.0, 0.0, 0.0]);
            let dist = len3(sub(wp, eye));
            if cfg.cull_distance > 0.0 && dist > cfg.cull_distance {
                continue;
            }
            let c0 = world.transform_normal([1.0, 0.0, 0.0]);
            let c1 = world.transform_normal([0.0, 1.0, 0.0]);
            let c2 = world.transform_normal([0.0, 0.0, 1.0]);
            // Renderer-side LOD: sub-centimetre detail instances (bolts, LED strips,
            // tiny signage) are culled once they cover too few pixels to matter.
            if cfg.lod_cull {
                let mr = self.meshes.get(mesh_name).map(|m| m.radius).unwrap_or(0.0);
                let smax = len3(c0).max(len3(c1)).max(len3(c2));
                let wr = mr * smax;
                if (dist > 48.0 && wr < 0.09) || (dist > 85.0 && wr < 0.20) {
                    lod_culled += 1;
                    continue;
                }
            }
            let (base, mat, uv_mesh) = node_style(&n.id);
            let col = [lut[base[0] as usize], lut[base[1] as usize], lut[base[2] as usize], 1.0];
            let inst = GpuInstance {
                m0: [world.m[0][0], world.m[1][0], world.m[2][0], world.m[3][0]],
                m1: [world.m[0][1], world.m[1][1], world.m[2][1], world.m[3][1]],
                m2: [world.m[0][2], world.m[1][2], world.m[2][2], world.m[3][2]],
                m3: [world.m[0][3], world.m[1][3], world.m[2][3], world.m[3][3]],
                nm0: [c0[0], c0[1], c0[2], 0.0],
                nm1: [c1[0], c1[1], c1[2], 0.0],
                nm2: [c2[0], c2[1], c2[2], 0.0],
                color: col,
                params: [mat as f32, if uv_mesh { 1.0 } else { 0.0 }, debug_tex, skin_base],
            };
            buckets.entry(mesh_name).or_default().push(inst);
        }
        let mut ordered: Vec<GpuInstance> = Vec::new();
        let mut batches: Vec<(&str, u32, u32)> = Vec::with_capacity(buckets.len());
        for (name, list) in &buckets {
            let start = ordered.len() as u32;
            ordered.extend_from_slice(list);
            batches.push((*name, start, list.len() as u32));
        }
        if ordered.is_empty() {
            return Err("renderer_gpu: нет видимых экземпляров".to_string());
        }
        let bytes_needed = ordered.len() * INST_STRIDE as usize;
        if bytes_needed > self.inst_cap {
            let cap = bytes_needed.next_power_of_two();
            self.inst_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("instances"),
                size: cap as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.inst_cap = cap;
        }
        self.queue
            .write_buffer(&self.inst_buf, 0, bytemuck::cast_slice(&ordered));

        // Upload joint palettes for skinned instances (group 0, binding 1).
        if skin_mats.is_empty() {
            self.queue.write_buffer(
                &self.skin_buf,
                0,
                bytemuck::cast_slice(&[
                    1.0f32, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
                ]),
            );
        } else {
            let needed = skin_mats.len() * 4;
            if needed > self.skin_cap {
                let cap = needed.next_power_of_two().max(4096);
                self.skin_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("skin_mats"),
                    size: cap as u64,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.skin_cap = cap;
                self.frame_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("frame_bg"),
                    layout: &self.frame_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.frame_buf.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: self.skin_buf.as_entire_binding(),
                        },
                    ],
                });
            }
            self.queue
                .write_buffer(&self.skin_buf, 0, bytemuck::cast_slice(&skin_mats));
        }

        let fog_lin = lin3(cfg.fog_color_srgb);
        let amb_top = lin3(cfg.ambient_top_srgb);
        let amb_bot = lin3(cfg.ambient_bot_srgb);
        let sun_lin = lin3(cfg.sun_color_srgb);
        // Dynamic point lights (up to MAX_POINT_LIGHTS): xyz + radius, linear rgb * intensity.
        let mut light_pos = [[0.0f32; 4]; MAX_POINT_LIGHTS];
        let mut light_col = [[0.0f32; 4]; MAX_POINT_LIGHTS];
        let mut light_count = 0usize;
        for l in cfg.point_lights.iter() {
            if light_count >= MAX_POINT_LIGHTS {
                break;
            }
            if l.intensity <= 0.0 || l.radius <= 0.01 {
                continue;
            }
            light_pos[light_count] = [l.pos[0], l.pos[1], l.pos[2], l.radius];
            light_col[light_count] = [
                l.color[0] * l.intensity,
                l.color[1] * l.intensity,
                l.color[2] * l.intensity,
                0.0,
            ];
            light_count += 1;
        }
        let ubo = FrameUbo {
            view_proj: to_cols(view_proj),
            light_vp: to_cols(light_vp),
            cam_pos: [eye[0], eye[1], eye[2], cfg.time],
            sun_dir: [to_sun[0], to_sun[1], to_sun[2], cfg.sun_intensity],
            sun_color: [sun_lin[0], sun_lin[1], sun_lin[2], cfg.shadow_strength],
            ambient_top: [amb_top[0], amb_top[1], amb_top[2], 0.0],
            ambient_bot: [amb_bot[0], amb_bot[1], amb_bot[2], 0.0],
            fog_color: [fog_lin[0], fog_lin[1], fog_lin[2], cfg.fog_near],
            fog_params: [cfg.fog_far, cfg.exposure, cfg.bloom, cfg.vignette],
            viewport: [iw as f32, ih as f32, 1.0 / iw as f32, 1.0 / ih as f32],
            inv_view_proj: to_cols(mat_inv(view_proj)),
            post_params: cfg.post_params(),
            light_meta: [light_count as f32, 0.0, 0.0, 0.0],
            light_pos,
            light_col,
        };
        self.queue.write_buffer(&self.frame_buf, 0, bytemuck::bytes_of(&ubo));
        self.last_instances = ordered.len();
        self.last_lod_culled = lod_culled;
        if std::env::var("NEPTUNE_GPU_DEBUG").is_ok() {
            let p = [ordered[0].m3[0], ordered[0].m3[1], ordered[0].m3[2], 1.0];
            let mut clip = [0.0f32; 4];
            for r in 0..4 {
                clip[r] = view_proj[r][0] * p[0] + view_proj[r][1] * p[1] + view_proj[r][2] * p[2] + view_proj[r][3];
            }
            eprintln!(
                "[gpu-debug] eye={:?} fwd={:?} instances={} lod_culled={} batches={} first={:?} pos={:?} clip={:?}",
                eye, fwd, ordered.len(), lod_culled, batches.len(), batches.first(), [p[0], p[1], p[2]], clip
            );
            eprintln!("[gpu-debug] batch list: {:?}", batches.iter().take(6).collect::<Vec<_>>());
            eprintln!("[gpu-debug] mesh keys sample: {:?}", self.meshes.keys().take(8).collect::<Vec<_>>());
        }

        // FX geometry: decal quads then particle billboards (6 vertices each).
        self.last_decals = self.decals.len();
        self.last_particles = self.particles.len();
        let mut decal_verts: Vec<FxDecalVertex> = Vec::with_capacity(self.decals.len() * 6);
        for d in &self.decals {
            let n = normalize(d.normal);
            let c = [d.pos[0] + n[0] * 0.02, d.pos[1] + n[1] * 0.02, d.pos[2] + n[2] * 0.02];
            for corner in QUAD_CORNERS {
                decal_verts.push(FxDecalVertex {
                    center: c,
                    corner,
                    normal: n,
                    size: d.size,
                    color: d.color,
                });
            }
        }
        let mut particle_verts: Vec<FxParticleVertex> = Vec::with_capacity(self.particles.len() * 6);
        let (acols, arows) = self.fx_atlas_grid;
        for p in &self.particles {
            let cell = p.cell as u32;
            let rect = if acols > 0 && arows > 0 && cell < acols * arows {
                [
                    (cell % acols) as f32 / acols as f32,
                    (cell / acols) as f32 / arows as f32,
                    1.0 / acols as f32,
                    1.0 / arows as f32,
                ]
            } else {
                [-1.0, 0.0, 0.0, 0.0]
            };
            for corner in QUAD_CORNERS {
                particle_verts.push(FxParticleVertex {
                    center: p.pos,
                    corner,
                    size: p.size,
                    color: p.color,
                    rect,
                });
            }
        }
        let decal_bytes = decal_verts.len() * std::mem::size_of::<FxDecalVertex>();
        let particle_bytes = particle_verts.len() * std::mem::size_of::<FxParticleVertex>();
        let fx_need = decal_bytes + particle_bytes;
        if fx_need > 0 {
            if fx_need > self.fx_cap {
                let cap = fx_need.next_power_of_two().max(4096);
                self.fx_vb = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("fx_vertices"),
                    size: cap as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.fx_cap = cap;
            }
            if decal_bytes > 0 {
                self.queue.write_buffer(&self.fx_vb, 0, bytemuck::cast_slice(&decal_verts));
            }
            if particle_bytes > 0 {
                self.queue
                    .write_buffer(&self.fx_vb, decal_bytes as u64, bytemuck::cast_slice(&particle_verts));
            }
        }

        // Encode passes.
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("neptune_gpu_enc"),
            });

        // 1) Shadow map.
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow_pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(&self.shadow_pipeline);
            rp.set_bind_group(0, &self.frame_bg, &[]);
            for (name, start, count) in &batches {
                if let Some(gm) = self.meshes.get(*name) {
                    rp.set_vertex_buffer(0, gm.vb.slice(..));
                    let b0 = *start as u64 * INST_STRIDE;
                    let b1 = (*start + *count) as u64 * INST_STRIDE;
                    rp.set_vertex_buffer(1, self.inst_buf.slice(b0..b1));
                    rp.set_index_buffer(gm.ib.slice(..), wgpu::IndexFormat::Uint32);
                    rp.draw_indexed(0..gm.index_count, 0, 0..*count);
                }
            }
        }

        // 2) Forward HDR pass: sky blit + all instances.
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.scene_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let Some(sky) = &self.sky {
                rp.set_pipeline(&self.sky_pipeline);
                rp.set_bind_group(0, &self.frame_bg, &[]);
                rp.set_bind_group(1, &sky.bg, &[]);
                rp.draw(0..3, 0..1);
            }
            rp.set_pipeline(&self.main_pipeline);
            rp.set_bind_group(0, &self.frame_bg, &[]);
            rp.set_bind_group(1, &self.shadow_bg, &[]);
            for (name, start, count) in &batches {
                if let Some(gm) = self.meshes.get(*name) {
                    rp.set_vertex_buffer(0, gm.vb.slice(..));
                    let b0 = *start as u64 * INST_STRIDE;
                    let b1 = (*start + *count) as u64 * INST_STRIDE;
                    rp.set_vertex_buffer(1, self.inst_buf.slice(b0..b1));
                    rp.set_index_buffer(gm.ib.slice(..), wgpu::IndexFormat::Uint32);
                    rp.draw_indexed(0..gm.index_count, 0, 0..*count);
                }
            }
            // FX: surface decals (alpha blended) then additive particle billboards.
            if decal_bytes > 0 {
                rp.set_pipeline(&self.decal_pipeline);
                rp.set_bind_group(0, &self.fx_bg, &[]);
                rp.set_vertex_buffer(0, self.fx_vb.slice(0..decal_bytes as u64));
                rp.draw(0..decal_verts.len() as u32, 0..1);
            }
            if particle_bytes > 0 {
                rp.set_pipeline(&self.particle_pipeline);
                rp.set_bind_group(0, &self.fx_bg, &[]);
                rp.set_vertex_buffer(
                    0,
                    self.fx_vb.slice(decal_bytes as u64..(decal_bytes + particle_bytes) as u64),
                );
                rp.draw(0..particle_verts.len() as u32, 0..1);
            }
        }

        // 3) Tonemap + upscale to 1280x720 Bgra8UnormSrgb.
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("final_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.final_view,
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
            rp.set_pipeline(&self.final_pipeline);
            rp.set_bind_group(0, &self.frame_bg, &[]);
            rp.set_bind_group(1, &self.scene_bg, &[]);
            rp.draw(0..3, 0..1);
        }

        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.final_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(OUT_W * 4),
                    rows_per_image: Some(OUT_H),
                },
            },
            wgpu::Extent3d {
                width: OUT_W,
                height: OUT_H,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(enc.finish()));

        // Blocking readback into CPU pixels (BGRA bytes == ARGB u32 in little-endian).
        let slice = self.readback.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("GPU poll: {e:?}"))?;
        let map_res = rx.recv().map_err(|e| format!("readback channel: {e}"))?;
        if let Err(e) = map_res {
            return Err(format!("readback map: {e:?}"));
        }
        {
            let data = slice.get_mapped_range();
            let src: &[u32] = bytemuck::cast_slice(&data);
            let n = self.pixels.len().min(src.len());
            self.pixels[..n].copy_from_slice(&src[..n]);
        }
        self.readback.unmap();

        self.last_ms = t0.elapsed().as_secs_f32() * 1000.0;
        Ok(&self.pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_basis_matches_yaw_pitch_convention() {
        let cases = [
            (0.0f32, 0.0f32),
            (0.5, 1.0),
            (0.9, std::f32::consts::FRAC_PI_2),
            (1.0, std::f32::consts::PI),
            (0.3, -2.2),
            (-0.4, 0.7),
        ];
        for (pitch, yaw) in cases {
            let r = [pitch, yaw, 0.0];
            let fwd = normalize(apply_rot(r, [0.0, 0.0, -1.0]));
            let up = normalize(apply_rot(r, [0.0, 1.0, 0.0]));
            let (sp, cp) = pitch.sin_cos();
            let (sy, cy) = yaw.sin_cos();
            let want = [-sy * cp, sp, -cy * cp];
            for i in 0..3 {
                assert!((fwd[i] - want[i]).abs() < 1e-5, "fwd {:?} want {:?}", fwd, want);
            }
            let dot: f32 = (0..3).map(|i| fwd[i] * up[i]).sum();
            assert!(dot.abs() < 1e-5, "camera up not perpendicular: {}", dot);
            assert!(up[1] > 0.0, "camera up flipped at pitch {} yaw {}: {:?}", pitch, yaw, up);
        }
    }

    #[test]
    fn matrix_inverse_roundtrip_and_unproject() {
        let eye = [3.0f32, 12.0, 40.0];
        let fwd = normalize([-0.2, -0.25, -1.0]);
        let view = look_at_rh(eye, add(eye, fwd), [0.0, 1.0, 0.0]);
        let proj = perspective_rh(60f32.to_radians(), 16.0 / 9.0, 0.12, 900.0);
        let vp = mat_mul(proj, view);
        let inv = mat_inv(vp);
        let id = mat_mul(vp, inv);
        for r in 0..4 {
            for c in 0..4 {
                let want = if r == c { 1.0 } else { 0.0 };
                assert!((id[r][c] - want).abs() < 1e-3, "vp*inv[{r}][{c}] = {}", id[r][c]);
            }
        }
        // A world point projected to NDC and unprojected from its depth must return.
        let p = [7.5f32, 3.2, -18.0];
        let clip = [
            vp[0][0] * p[0] + vp[0][1] * p[1] + vp[0][2] * p[2] + vp[0][3],
            vp[1][0] * p[0] + vp[1][1] * p[1] + vp[1][2] * p[2] + vp[1][3],
            vp[2][0] * p[0] + vp[2][1] * p[1] + vp[2][2] * p[2] + vp[2][3],
            vp[3][0] * p[0] + vp[3][1] * p[1] + vp[3][2] * p[2] + vp[3][3],
        ];
        let ndc = [clip[0] / clip[3], clip[1] / clip[3], clip[2] / clip[3], 1.0];
        let mut back = [0.0f32; 4];
        for r in 0..4 {
            back[r] = inv[r][0] * ndc[0] + inv[r][1] * ndc[1] + inv[r][2] * ndc[2] + inv[r][3];
        }
        for i in 0..3 {
            assert!((back[i] / back[3] - p[i]).abs() < 1e-3, "unproject axis {i}: {:?}", back);
        }
    }

    #[test]
    fn frame_ubo_layout_matches_wgsl() {
        // 2 mat4 (8 vec4) + 8 vec4 + inv_view_proj (4 vec4) + post_params
        // + light_meta + 16 light_pos vec4 + 16 light_col vec4
        // = 54 vec4 = 864 bytes, 16-byte aligned for std140-like WGSL uniforms.
        assert_eq!(std::mem::size_of::<FrameUbo>(), 864);
        assert_eq!(std::mem::size_of::<FrameUbo>() % 16, 0);
    }

    #[test]
    fn fx_layout_and_post_params() {
        // FX particle vertex: center(3) + corner(2) + size(1) + color(4) + rect(4) = 14 floats.
        assert_eq!(std::mem::size_of::<FxParticleVertex>(), 56);
        // Decal vertex layout is unchanged (13 floats).
        assert_eq!(std::mem::size_of::<FxDecalVertex>(), 52);
        let cfg = GpuConfig::default();
        assert_eq!(cfg.post_params(), [cfg.ssao, cfg.ssao_radius, cfg.ssr, cfg.ssr_radius]);
        assert!(cfg.ssr > 0.0 && cfg.ssr_radius >= 4.0);
        assert_eq!(cfg.time, 0.0);
        let p = ParticleInstance {
            pos: [1.0, 2.0, 3.0],
            size: 0.5,
            color: [1.0, 0.5, 0.25, 1.0],
            cell: 7,
        };
        assert_eq!(p.cell, 7);
        let tex = FxTexture {
            width: 4,
            height: 4,
            rgba: vec![255; 4 * 4 * 4],
        };
        assert_eq!(tex.rgba.len(), 64);
    }
}
