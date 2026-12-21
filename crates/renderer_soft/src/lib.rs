//! Software renderer for NEPTUNE: BELOW ZERO.
//! Derived from KengaAI Engine's MIT-licensed `renderer_soft` crate, with a
//! small extension layer: per-node material/colour styles encoded in node ids
//! (`K<mat>_<rrggbb>_<name>`), configurable fog, cull distance and the option
//! to rasterise over a pre-painted background (used for the Neptune sky).

use engine_core::{Assets, Mat4, Scene};
use std::sync::OnceLock;

/// Precomputed sRGB -> linear lookup table (avoids millions of powf calls).
fn srgb_lut() -> &'static [f32; 256] {
    static LUT: OnceLock<[f32; 256]> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut t = [0.0f32; 256];
        for (i, v) in t.iter_mut().enumerate() {
            *v = (i as f32 / 255.0).powf(2.2);
        }
        t
    })
}

/// Precomputed linear -> sRGB lookup table.
fn inv_srgb_lut() -> &'static [u8; 4096] {
    static LUT: OnceLock<[u8; 4096]> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut t = [0u8; 4096];
        for (i, v) in t.iter_mut().enumerate() {
            let s = (i as f32 / 4095.0).powf(1.0 / 2.2);
            *v = (s * 255.0 + 0.5) as u8;
        }
        t
    })
}

#[derive(Clone, Copy)]
struct Vec3 {
    x: f32,
    y: f32,
    z: f32,
}

impl Vec3 {
    fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    fn add(self, b: Vec3) -> Vec3 {
        Vec3::new(self.x + b.x, self.y + b.y, self.z + b.z)
    }
    fn sub(self, b: Vec3) -> Vec3 {
        Vec3::new(self.x - b.x, self.y - b.y, self.z - b.z)
    }
    fn mul(self, k: f32) -> Vec3 {
        Vec3::new(self.x * k, self.y * k, self.z * k)
    }
    fn dot(self, b: Vec3) -> f32 {
        self.x * b.x + self.y * b.y + self.z * b.z
    }
    fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    fn norm(self) -> Vec3 {
        let l = self.len();
        if l > 1e-8 {
            self.mul(1.0 / l)
        } else {
            self
        }
    }
}

#[derive(Copy, Clone)]
struct Vec2 {
    x: f32,
    y: f32,
}

impl Vec2 {
    fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    fn add(self, b: Vec2) -> Vec2 {
        Vec2::new(self.x + b.x, self.y + b.y)
    }
    fn mul(self, k: f32) -> Vec2 {
        Vec2::new(self.x * k, self.y * k)
    }
}

#[derive(Copy, Clone)]
struct ProjVert {
    x: f32,
    y: f32,
    z: f32,
}

#[derive(Copy, Clone)]
struct ShadedVert {
    p: ProjVert,
    invz: f32,
    pos_over_z: Vec3,
    n_over_z: Vec3,
    uv_over_z: Vec2,
}

#[derive(Copy, Clone)]
struct Camera {
    pos: Vec3,
    rot: [f32; 3],
    w: u32,
    h: u32,
    f: f32,
    aspect: f32,
    near: f32,
}

struct RenderTarget<'a> {
    color: &'a mut [[f32; 3]],
    zbuf: &'a mut [f32],
    w: u32,
    h: u32,
}

pub struct RenderBuffers {
    color: Vec<[f32; 3]>,
    zbuf: Vec<f32>,
    w: u32,
    h: u32,
}

impl RenderBuffers {
    pub fn new() -> Self {
        Self {
            color: Vec::new(),
            zbuf: Vec::new(),
            w: 0,
            h: 0,
        }
    }

    fn ensure(&mut self, w: u32, h: u32) {
        let needed = (w * h) as usize;
        if self.color.len() != needed {
            self.color.resize(needed, [0.0; 3]);
        }
        if self.zbuf.len() != needed {
            self.zbuf.resize(needed, f32::INFINITY);
        }
        self.w = w;
        self.h = h;
    }
}

#[derive(Clone)]
pub struct RenderConfig {
    pub fog_near: f32,
    pub fog_far: f32,
    pub fog_color: [u8; 3],
    pub cull_distance: f32,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self {
            fog_near: 38.0,
            fog_far: 105.0,
            fog_color: [26, 42, 82],
            cull_distance: 120.0,
        }
    }
}

#[derive(Copy, Clone)]
struct ShadeParams {
    base: [f32; 3],
    material_id: u8,
    cam_pos: Vec3,
    light_dir: Vec3,
}

// ---------------------------------------------------------------------------
// Backwards-compatible API (original renderer_soft functions).
// ---------------------------------------------------------------------------

/// Renders the scene to an 800x480 PNG file (original convenience API).
pub fn render_scene(scene: &Scene, assets: &Assets, out_path: &str) {
    use image::RgbImage;
    let out_w = 800u32;
    let out_h = 480u32;
    let ssaa = 2u32;
    let out = render_scene_rgb(scene, assets, out_w, out_h, ssaa);
    let img = RgbImage::from_raw(out_w, out_h, out).expect("rgb image");
    img.save(out_path).expect("save");
}

/// Renders the scene into an RGB24 buffer.
pub fn render_scene_rgb(scene: &Scene, assets: &Assets, out_w: u32, out_h: u32, ssaa: u32) -> Vec<u8> {
    let mut out = vec![0u8; (out_w * out_h * 3) as usize];
    render_scene_rgb_into(scene, assets, out_w, out_h, ssaa, &mut out);
    out
}

/// Renders the scene into an RGB24 buffer with freshly allocated targets.
pub fn render_scene_rgb_into(
    scene: &Scene,
    assets: &Assets,
    out_w: u32,
    out_h: u32,
    ssaa: u32,
    out: &mut [u8],
) {
    let mut buffers = RenderBuffers::new();
    render_scene_rgb_into_with_buffers(scene, assets, out_w, out_h, ssaa, out, &mut buffers);
}

/// Original entry point: renders into RGB24 using reusable buffers.
pub fn render_scene_rgb_into_with_buffers(
    scene: &Scene,
    assets: &Assets,
    out_w: u32,
    out_h: u32,
    ssaa: u32,
    out: &mut [u8],
    buffers: &mut RenderBuffers,
) {
    let needed = (out_w * out_h * 3) as usize;
    if out.len() < needed {
        return;
    }
    let mut argb = vec![0u32; (out_w * out_h) as usize];
    render_scene_argb_into_with_buffers(scene, assets, out_w, out_h, ssaa, &mut argb, buffers);
    for (i, px) in argb.iter().enumerate() {
        out[i * 3] = ((px >> 16) & 0xff) as u8;
        out[i * 3 + 1] = ((px >> 8) & 0xff) as u8;
        out[i * 3 + 2] = (px & 0xff) as u8;
    }
}

/// Renders the scene into an ARGB buffer with freshly allocated targets.
pub fn render_scene_argb_into(
    scene: &Scene,
    assets: &Assets,
    out_w: u32,
    out_h: u32,
    ssaa: u32,
    out: &mut [u32],
) {
    let mut buffers = RenderBuffers::new();
    render_scene_argb_into_with_buffers(scene, assets, out_w, out_h, ssaa, out, &mut buffers);
}

/// Extended API used by NEPTUNE. Rasterises the scene over a pre-painted sRGB
/// ARGB background and writes the finished frame into `out`.
pub fn render_scene_argb_over(
    scene: &Scene,
    assets: &Assets,
    out_w: u32,
    out_h: u32,
    ssaa: u32,
    background: &[u32],
    out: &mut [u32],
    buffers: &mut RenderBuffers,
    cfg: &RenderConfig,
) {
    let ssaa = ssaa.max(1);
    let w = out_w * ssaa;
    let h = out_h * ssaa;
    buffers.ensure(w, h);
    render_internal(
        scene,
        assets,
        out_w,
        out_h,
        ssaa,
        Some(background),
        out,
        &mut buffers.color,
        &mut buffers.zbuf,
        cfg,
    );
}

/// Compatibility wrapper matching the original renderer_soft signature.
pub fn render_scene_argb_into_with_buffers(
    scene: &Scene,
    assets: &Assets,
    out_w: u32,
    out_h: u32,
    ssaa: u32,
    out: &mut [u32],
    buffers: &mut RenderBuffers,
) {
    let cfg = RenderConfig::default();
    let ssaa = ssaa.max(1);
    let w = out_w * ssaa;
    let h = out_h * ssaa;
    buffers.ensure(w, h);
    render_internal(
        scene,
        assets,
        out_w,
        out_h,
        ssaa,
        None,
        out,
        &mut buffers.color,
        &mut buffers.zbuf,
        &cfg,
    );
}

fn render_internal(
    scene: &Scene,
    assets: &Assets,
    out_w: u32,
    out_h: u32,
    ssaa: u32,
    background: Option<&[u32]>,
    out: &mut [u32],
    color: &mut [[f32; 3]],
    zbuf: &mut [f32],
    cfg: &RenderConfig,
) {
    let needed = (out_w * out_h) as usize;
    if out.len() < needed {
        return;
    }
    let w = out_w * ssaa;
    let h = out_h * ssaa;
    let needed_rt = (w * h) as usize;
    if color.len() < needed_rt || zbuf.len() < needed_rt {
        return;
    }
    if !render_scene_linear(
        scene, assets, out_w, out_h, ssaa, background, color, zbuf, cfg,
    ) {
        return;
    }
    let inv = 1.0 / (ssaa * ssaa) as f32;
    for y in 0..out_h {
        for x in 0..out_w {
            let mut acc = [0.0f32; 3];
            for sy in 0..ssaa {
                for sx in 0..ssaa {
                    let ix = x * ssaa + sx;
                    let iy = y * ssaa + sy;
                    let c = color[(iy * w + ix) as usize];
                    acc[0] += c[0];
                    acc[1] += c[1];
                    acc[2] += c[2];
                }
            }
            acc[0] *= inv;
            acc[1] *= inv;
            acc[2] *= inv;
            out[(y * out_w + x) as usize] = linear_to_argb(acc);
        }
    }
}

fn render_scene_linear(
    scene: &Scene,
    assets: &Assets,
    out_w: u32,
    out_h: u32,
    ssaa: u32,
    background: Option<&[u32]>,
    color: &mut [[f32; 3]],
    zbuf: &mut [f32],
    cfg: &RenderConfig,
) -> bool {
    let w = out_w * ssaa;
    let h = out_h * ssaa;
    let needed_rt = (w * h) as usize;
    if color.len() < needed_rt || zbuf.len() < needed_rt {
        return false;
    }
    let fov = 60.0f32.to_radians();
    let aspect = w as f32 / h as f32;
    let f = 1.0 / (fov * 0.5).tan();
    let world_mats = scene.world_matrices();

    let cam_i = scene.find("camera");
    let cam_pos = cam_i
        .map(|i| world_mats[i].transform_point([0.0, 0.0, 0.0]))
        .map(|p| Vec3::new(p[0], p[1], p[2]))
        .unwrap_or(Vec3::new(0.0, 4.0, 10.0));
    let cam_rot = cam_i.map(|i| scene.nodes[i].r).unwrap_or([0.0, 0.0, 0.0]);

    let light_i = scene.find("light");
    let light_rot = light_i.map(|i| scene.nodes[i].r).unwrap_or([-0.75, 0.6, 0.1]);
    let light_dir = rotate_zyx(light_rot, Vec3::new(0.0, 0.0, -1.0)).norm();

    let cam = Camera {
        pos: cam_pos,
        rot: cam_rot,
        w,
        h,
        f,
        aspect,
        near: 0.12,
    };
    let fog = srgb8_to_linear(cfg.fog_color);
    let cull2 = cfg.cull_distance * cfg.cull_distance;

    // Pass 1: transform + project all visible triangles once.
    #[derive(Clone, Copy)]
    struct PreparedTri {
        v0: ShadedVert,
        v1: ShadedVert,
        v2: ShadedVert,
        shade: ShadeParams,
        miny: i32,
        maxy: i32,
    }
    let mut tris: Vec<PreparedTri> = Vec::with_capacity(8192);
    {
        for (i, n) in scene.nodes.iter().enumerate() {
            if n.id == "root" || n.id == "camera" || n.id == "light" {
                continue;
            }
            let Some(mesh_name) = n.mesh_name() else {
                continue;
            };
            let Some(mesh) = assets.get_mesh(mesh_name) else {
                continue;
            };
            let world = world_mats.get(i).copied().unwrap_or_else(Mat4::identity);
            if cfg.cull_distance > 0.0 {
                let wp = world.transform_point([0.0, 0.0, 0.0]);
                let dx = wp[0] - cam.pos.x;
                let dy = wp[1] - cam.pos.y;
                let dz = wp[2] - cam.pos.z;
                if dx * dx + dy * dy + dz * dz > cull2 {
                    continue;
                }
            }
            let (base_srgb, material_id) = node_style(&n.id);
            let shade = ShadeParams {
                base: srgb8_to_linear(base_srgb),
                material_id,
                cam_pos: cam.pos,
                light_dir,
            };

            for tri in &mesh.indices {
                let i0 = tri[0] as usize;
                let i1 = tri[1] as usize;
                let i2 = tri[2] as usize;
                if i0 >= mesh.positions.len()
                    || i1 >= mesh.positions.len()
                    || i2 >= mesh.positions.len()
                {
                    continue;
                }
                let v0 = world.transform_point(mesh.positions[i0]);
                let v1 = world.transform_point(mesh.positions[i1]);
                let v2 = world.transform_point(mesh.positions[i2]);
                let v0w = Vec3::new(v0[0], v0[1], v0[2]);
                let v1w = Vec3::new(v1[0], v1[1], v1[2]);
                let v2w = Vec3::new(v2[0], v2[1], v2[2]);

                let n0 = world
                    .transform_normal(mesh.normals.get(i0).copied().unwrap_or([0.0, 1.0, 0.0]));
                let n1 = world
                    .transform_normal(mesh.normals.get(i1).copied().unwrap_or([0.0, 1.0, 0.0]));
                let n2 = world
                    .transform_normal(mesh.normals.get(i2).copied().unwrap_or([0.0, 1.0, 0.0]));
                let n0w = Vec3::new(n0[0], n0[1], n0[2]).norm();
                let n1w = Vec3::new(n1[0], n1[1], n1[2]).norm();
                let n2w = Vec3::new(n2[0], n2[1], n2[2]).norm();

                let uv0 = mesh.uvs.get(i0).copied().unwrap_or([0.0, 0.0]);
                let uv1 = mesh.uvs.get(i1).copied().unwrap_or([0.0, 0.0]);
                let uv2 = mesh.uvs.get(i2).copied().unwrap_or([0.0, 0.0]);

                let (Some(p0), Some(p1), Some(p2)) = (
                    project(v0w, &cam),
                    project(v1w, &cam),
                    project(v2w, &cam),
                ) else {
                    continue;
                };

                let s0 = shaded_vert(p0, v0w, n0w, Vec2::new(uv0[0], uv0[1]));
                let s1 = shaded_vert(p1, v1w, n1w, Vec2::new(uv1[0], uv1[1]));
                let s2 = shaded_vert(p2, v2w, n2w, Vec2::new(uv2[0], uv2[1]));
                let miny = s0.p.y.min(s1.p.y).min(s2.p.y).floor().max(0.0) as i32;
                let maxy = s0.p.y.max(s1.p.y).max(s2.p.y).ceil().min((h - 1) as f32) as i32;
                if miny > maxy {
                    continue;
                }
                tris.push(PreparedTri {
                    v0: s0,
                    v1: s1,
                    v2: s2,
                    shade,
                    miny,
                    maxy,
                });
            }
        }
    }
    let _ = needed_rt;

    // Pass 2: rasterise horizontal bands in parallel on all available cores.
    let par = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 16);
    let bands = par.min((h as usize / 8).max(1)).max(1);
    let full_bg = match background {
        Some(bg) if bg.len() >= (out_w * out_h) as usize => Some(bg),
        _ => None,
    };
    let has_bg = background.is_some();
    std::thread::scope(|scope| {
        let mut color_rest: &mut [[f32; 3]] = color;
        let mut zbuf_rest: &mut [f32] = zbuf;
        for bi in 0..bands {
            let y0 = (h as usize * bi / bands) as i32;
            let y1 = (h as usize * (bi + 1) / bands) as i32;
            if y1 <= y0 {
                continue;
            }
            let rows = (y1 - y0) as usize;
            let (c_part, c_next) = color_rest.split_at_mut(rows * w as usize);
            let (z_part, z_next) = zbuf_rest.split_at_mut(rows * w as usize);
            color_rest = c_next;
            zbuf_rest = z_next;
            let tris_ref = &tris;
            let fog_v = fog;
            let cfg_ref = cfg;
            scope.spawn(move || {
                if let Some(bg) = full_bg {
                    let lut = srgb_lut();
                    for y in y0..y1 {
                        let oy = (y as u32 / ssaa) as usize;
                        let drow = (y - y0) as usize * w as usize;
                        let srow = oy * out_w as usize;
                        for x in 0..w {
                            let ox = (x as u32 / ssaa) as usize;
                            let c = bg[srow + ox];
                            c_part[drow + x as usize] = [
                                lut[((c >> 16) & 0xFF) as usize],
                                lut[((c >> 8) & 0xFF) as usize],
                                lut[(c & 0xFF) as usize],
                            ];
                        }
                    }
                } else if !has_bg {
                    let bg_top = srgb8_to_linear([12, 18, 48]);
                    let bg_bot = srgb8_to_linear([46, 34, 78]);
                    for y in y0..y1 {
                        let t = y as f32 / (h - 1).max(1) as f32;
                        let c = [
                            bg_top[0] * (1.0 - t) + bg_bot[0] * t,
                            bg_top[1] * (1.0 - t) + bg_bot[1] * t,
                            bg_top[2] * (1.0 - t) + bg_bot[2] * t,
                        ];
                        let drow = (y - y0) as usize * w as usize;
                        for x in 0..w {
                            c_part[drow + x as usize] = c;
                        }
                    }
                }
                for v in z_part.iter_mut() {
                    *v = f32::INFINITY;
                }
                let mut target = RenderTarget {
                    color: c_part,
                    zbuf: z_part,
                    w,
                    h: rows as u32,
                };
                for t in tris_ref.iter() {
                    if t.maxy < y0 || t.miny >= y1 {
                        continue;
                    }
                    draw_triangle(&mut target, t.v0, t.v1, t.v2, &t.shade, &fog_v, cfg_ref, y0, y1);
                }
            });
        }
    });
    true
}

/// Decode `K<mat>_<rrggbb>_<name>` style. Legacy ids still receive a stable
/// fallback palette so unmodified Kenga scenes remain visible.
fn node_style(id: &str) -> ([u8; 3], u8) {
    if let Some(rest) = id.strip_prefix('K').or_else(|| id.strip_prefix('G')).or_else(|| id.strip_prefix('M')) {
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
                    );
                }
            }
        }
    }
    // Fallback for vanilla KengaAI scenes.
    if id.contains("player") {
        return ([64, 224, 208], 12);
    }
    if id.contains("enemy") || id.contains("boss") {
        return ([239, 76, 92], 4);
    }
    if id.contains("ground") || id.contains("floor") {
        return ([44, 72, 96], 0);
    }
    ([150, 170, 200], 4)
}

fn linear_to_argb(c: [f32; 3]) -> u32 {
    let rgb = linear_to_srgb8(c);
    0xFF000000 | ((rgb[0] as u32) << 16) | ((rgb[1] as u32) << 8) | (rgb[2] as u32)
}

fn rot_x(a: f32, v: Vec3) -> Vec3 {
    let (s, c) = a.sin_cos();
    Vec3::new(v.x, c * v.y - s * v.z, s * v.y + c * v.z)
}
fn rot_y(a: f32, v: Vec3) -> Vec3 {
    let (s, c) = a.sin_cos();
    Vec3::new(c * v.x + s * v.z, v.y, -s * v.x + c * v.z)
}
fn rot_z(a: f32, v: Vec3) -> Vec3 {
    let (s, c) = a.sin_cos();
    Vec3::new(c * v.x - s * v.y, s * v.x + c * v.y, v.z)
}
fn rotate_zyx(r: [f32; 3], v: Vec3) -> Vec3 {
    let v = rot_x(r[0], v);
    let v = rot_y(r[1], v);
    rot_z(r[2], v)
}
fn rotate_inv_zyx(r: [f32; 3], v: Vec3) -> Vec3 {
    let v = rot_z(-r[2], v);
    let v = rot_y(-r[1], v);
    rot_x(-r[0], v)
}

fn project(pw: Vec3, cam: &Camera) -> Option<ProjVert> {
    let v = pw.sub(cam.pos);
    let v = rotate_inv_zyx(cam.rot, v);
    if v.z >= -cam.near {
        return None;
    }
    let z = -v.z;
    let nx = (v.x * cam.f / cam.aspect) / z;
    let ny = (v.y * cam.f) / z;
    let sx = (nx * 0.5 + 0.5) * (cam.w as f32 - 1.0);
    let sy = (1.0 - (ny * 0.5 + 0.5)) * (cam.h as f32 - 1.0);
    Some(ProjVert { x: sx, y: sy, z })
}

fn shaded_vert(p: ProjVert, pos: Vec3, n: Vec3, uv: Vec2) -> ShadedVert {
    let invz = 1.0 / (p.z.max(1e-6));
    ShadedVert {
        p,
        invz,
        pos_over_z: pos.mul(invz),
        n_over_z: n.mul(invz),
        uv_over_z: uv.mul(invz),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_triangle(
    target: &mut RenderTarget<'_>,
    v0: ShadedVert,
    v1: ShadedVert,
    v2: ShadedVert,
    shade: &ShadeParams,
    fog_color: &[f32; 3],
    cfg: &RenderConfig,
    band_y0: i32,
    band_y1: i32,
) {
    let w = target.w;
    let h = target.h;
    let minx = v0.p.x.min(v1.p.x).min(v2.p.x).floor().max(0.0) as i32;
    let miny = (v0.p.y.min(v1.p.y).min(v2.p.y).floor() as i32).max(band_y0);
    let maxx = v0.p.x.max(v1.p.x).max(v2.p.x).ceil().min((w - 1) as f32) as i32;
    let maxy = (v0.p.y.max(v1.p.y).max(v2.p.y).ceil() as i32).min(band_y1 - 1);
    if minx > maxx || miny > maxy || miny < band_y0 || band_y1 - band_y0 != h as i32 {
        return;
    }
    let area = edge(v0.p.x, v0.p.y, v1.p.x, v1.p.y, v2.p.x, v2.p.y);
    if area.abs() < 1e-8 {
        return;
    }
    let inv_area = 1.0 / area;
    let l = shade.light_dir.mul(-1.0).norm();
    let fog_near = cfg.fog_near.max(0.01);
    let fog_far = cfg.fog_far.max(fog_near + 0.1);
    let inv_fog = 1.0 / (fog_far - fog_near);
    let em = match shade.material_id {
        3 => 0.72,
        6 => 0.78,
        8 => 0.58,
        14 => 0.82,
        _ => 0.0,
    };

    for y in miny..=maxy {
        let fy = y as f32 + 0.5;
        let row = (y - band_y0) as usize * w as usize;
        for x in minx..=maxx {
            let fx = x as f32 + 0.5;
            let w0 = edge(v1.p.x, v1.p.y, v2.p.x, v2.p.y, fx, fy) * inv_area;
            let w1 = edge(v2.p.x, v2.p.y, v0.p.x, v0.p.y, fx, fy) * inv_area;
            let w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let invz = w0 * v0.invz + w1 * v1.invz + w2 * v2.invz;
            if invz <= 1e-10 {
                continue;
            }
            let z = 1.0 / invz;
            if z >= fog_far + 18.0 {
                continue;
            }
            let idx = row + x as usize;
            if z >= target.zbuf[idx] {
                continue;
            }
            let pos = v0
                .pos_over_z
                .mul(w0)
                .add(v1.pos_over_z.mul(w1))
                .add(v2.pos_over_z.mul(w2))
                .mul(z);
            let n = v0
                .n_over_z
                .mul(w0)
                .add(v1.n_over_z.mul(w1))
                .add(v2.n_over_z.mul(w2))
                .mul(z)
                .norm();
            let uv = v0
                .uv_over_z
                .mul(w0)
                .add(v1.uv_over_z.mul(w1))
                .add(v2.uv_over_z.mul(w2))
                .mul(z);

            let albedo = material_albedo(shade.material_id, pos, n, uv, shade.base);
            let vdir = shade.cam_pos.sub(pos).norm();
            let ndotl = n.dot(l).max(0.0);
            // Soft hemisphere fill + key directional light.
            let hemi = (n.y * 0.5 + 0.5) * 0.18;
            let diffuse = 0.80 * ndotl + hemi;
            let halfv = l.add(vdir).norm();
            let spec = 0.12 * n.dot(halfv).max(0.0).powi(48);
            let lit = (0.30 + diffuse).clamp(0.0, 1.35);
            let mut rgb = [
                albedo[0] * (lit * (1.0 - em) + em) + spec,
                albedo[1] * (lit * (1.0 - em) + em) + spec,
                albedo[2] * (lit * (1.0 - em) + em) + spec,
            ];
            let fog_t = ((z - fog_near) * inv_fog).clamp(0.0, 1.0);
            if fog_t > 0.0 {
                let k = 1.0 - fog_t * fog_t * (3.0 - 2.0 * fog_t);
                rgb[0] = rgb[0] * k + fog_color[0] * (1.0 - k);
                rgb[1] = rgb[1] * k + fog_color[1] * (1.0 - k);
                rgb[2] = rgb[2] * k + fog_color[2] * (1.0 - k);
            }
            target.zbuf[idx] = z;
            target.color[idx] = rgb;
        }
    }
}

fn edge(ax: f32, ay: f32, bx: f32, by: f32, cx: f32, cy: f32) -> f32 {
    (cx - ax) * (by - ay) - (cy - ay) * (bx - ax)
}

fn hash2(a: i32, b: i32) -> f32 {
    let mut h = (a as u32).wrapping_mul(374761393) ^ (b as u32).wrapping_mul(668265263);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    ((h ^ (h >> 16)) & 0xFFFF) as f32 / 65535.0
}

fn material_albedo(material_id: u8, pos: Vec3, n: Vec3, uv: Vec2, base: [f32; 3]) -> [f32; 3] {
    match material_id {
        // 0: hull plating / island ground: panel seams in world space
        0 => {
            let u = pos.x * 0.22;
            let v = pos.z * 0.22;
            let fu = (u - u.floor() - 0.5).abs();
            let fv = (v - v.floor() - 0.5).abs();
            let seam = if fu > 0.455 || fv > 0.455 { 0.55 } else { 1.0 };
            let cell = hash2(u.floor() as i32, v.floor() as i32);
            let k = seam * (0.82 + 0.25 * cell);
            [base[0] * k, base[1] * k, base[2] * k]
        }
        // 1: metal / concrete structure with panel joints
        1 => {
            let u = (pos.x + pos.z) * 0.38;
            let v = pos.y * 0.38;
            let fu = (u - u.floor() - 0.5).abs();
            let fv = (v - v.floor() - 0.5).abs();
            let seam = if fu > 0.47 || fv > 0.47 { 0.58 } else { 1.0 };
            let grain = 0.92 + 0.12 * (pos.y * 1.7 + u * 0.7).sin();
            let k = seam * grain;
            [base[0] * k, base[1] * k, base[2] * k]
        }
        // 2: glass tower: window grid, pseudo-random lit offices
        2 => {
            let u = (pos.x + pos.z) / 2.4;
            let v = pos.y / 1.55;
            let iu = u.floor() as i32;
            let iv = v.floor() as i32;
            let fu = u - u.floor();
            let fv = v - v.floor();
            let frame = fu < 0.13 || fv < 0.13 || fu > 0.95 || fv > 0.95;
            if frame {
                let k = 0.34;
                [base[0] * k, base[1] * k, base[2] * k]
            } else {
                let r = hash2(iu, iv);
                let lit = if r > 0.62 { 0.72 + (r - 0.62) * 1.9 } else { 0.34 };
                let tint = if r > 0.88 { [0.95, 0.82, 0.62] } else { [0.72, 0.90, 1.0] };
                [
                    base[0] * lit * tint[0],
                    base[1] * lit * tint[1],
                    base[2] * lit * tint[2],
                ]
            }
        }
        // 3: neon / pure emissive
        3 => {
            let scan = 0.86 + 0.14 * ((pos.x + pos.y * 2.0 + pos.z) * 3.2).sin();
            [base[0] * scan, base[1] * scan, base[2] * scan]
        }
        // 4: matte painted surface (characters, props)
        4 => {
            let k = 0.93 + 0.07 * (pos.x * 2.1 + pos.y * 1.7 + pos.z * 1.3).sin();
            [base[0] * k, base[1] * k, base[2] * k]
        }
        // 5: asphalt road with lane marking
        5 => {
            let grain = 0.86 + 0.16 * hash2((pos.x * 3.0) as i32, (pos.z * 3.0) as i32);
            let lane_axis_z = (pos.x.abs() < 0.16) && ((pos.z * 0.22).fract() < 0.55);
            let lane_axis_x = (pos.z.abs() < 0.16) && ((pos.x * 0.22).fract() < 0.55);
            if lane_axis_z || lane_axis_x {
                [0.83, 0.67, 0.30]
            } else {
                [base[0] * grain, base[1] * grain, base[2] * grain]
            }
        }
        // 6: energy flame / hot glow
        6 => {
            let heat = ((pos.x * 4.0 + pos.z * 3.0).sin() * 0.5 + 0.5) * 0.55 + 0.45;
            let hot = ((pos.y * 7.0 + pos.x * 2.0).sin() * 0.5 + 0.5) * 0.45;
            [
                (base[0] * heat + hot * 0.65).min(1.6),
                (base[1] * heat * 0.75 + hot * 0.28).min(1.2),
                (base[2] * heat * 0.45 + hot * 0.08).min(0.9),
            ]
        }
        // 7: cloth / awning stripes
        7 => {
            let stripe = ((uv.x * 8.0 + uv.y * 2.0).floor() as i32 & 1) as f32;
            let k = 0.68 + 0.36 * stripe;
            [base[0] * k, base[1] * k, base[2] * k]
        }
        // 8: crystal / pickup sparkle
        8 => {
            let s = ((pos.x * 5.0 + pos.y * 4.0 + pos.z * 3.0).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
            let k = 0.72 + 0.55 * s;
            [
                (base[0] * k + 0.08).min(1.5),
                (base[1] * k + 0.08).min(1.5),
                (base[2] * k + 0.08).min(1.5),
            ]
        }
        // 9: dark rock / island underside
        9 => {
            let k = 0.62 + 0.45 * hash2((pos.x * 0.8) as i32, (pos.z * 0.8 + pos.y * 0.4) as i32);
            [base[0] * k, base[1] * k, base[2] * k]
        }
        // 10: hazard stripes
        10 => {
            let s = ((pos.x + pos.z + pos.y * 0.6) * 1.8).floor() as i32 & 1;
            if s == 0 {
                [base[0], base[1] * 0.9, base[2] * 0.9]
            } else {
                [0.07, 0.08, 0.10]
            }
        }
        // 11: cloud / foliage / soft organic
        11 => {
            let k = 0.82 + 0.24 * ((pos.x * 1.5).sin() * (pos.z * 1.3).cos()).abs();
            [base[0] * k, base[1] * k, base[2] * k]
        }
        // 12: character suit / head skin
        12 => {
            let k = 0.9 + 0.1 * (pos.y * 3.0 + pos.x).sin();
            [base[0] * k, base[1] * k, base[2] * k]
        }
        // 13: water / coolant
        13 => {
            let w = ((pos.x * 1.2 + pos.z * 0.8).sin() * 0.5 + 0.5) * 0.25 + 0.78;
            [base[0] * w, base[1] * w, base[2] * (w + 0.06)]
        }
        // 14: bright emissive signage
        14 => base,
        // 15: dark matte / silhouette
        _ => [base[0] * 0.8, base[1] * 0.8, base[2] * 0.8],
    }
}

fn srgb8_to_linear(c: [u8; 3]) -> [f32; 3] {
    let lut = srgb_lut();
    [lut[c[0] as usize], lut[c[1] as usize], lut[c[2] as usize]]
}

fn argb_to_linear(c: u32) -> [f32; 3] {
    let lut = srgb_lut();
    [
        lut[((c >> 16) & 0xFF) as usize],
        lut[((c >> 8) & 0xFF) as usize],
        lut[(c & 0xFF) as usize],
    ]
}

fn linear_to_srgb8(c: [f32; 3]) -> [u8; 3] {
    let lut = inv_srgb_lut();
    let f = |v: f32| lut[(v.clamp(0.0, 1.0) * 4095.0 + 0.5) as usize];
    [f(c[0]), f(c[1]), f(c[2])]
}
