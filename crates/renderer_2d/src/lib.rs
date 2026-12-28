//! KengaAI `renderer_2d`: a 2D sprite-batch renderer for side-view / metroidvania games.
//!
//! - [`Camera2D`] — orthographic camera (world units, y down) with zoom, view
//!   rectangle and screen↔world conversions;
//! - [`Texture`] / [`Atlas`] — PNG (or raw RGBA8) textures and grid/named atlases;
//! - [`TileMap`] — tile grid (0 = empty, `v > 0` = atlas region index `v`);
//! - [`DrawList`] — quad list: sprites, atlas tiles/regions, tilemaps with view
//!   culling, full-screen backgrounds, per-quad tint and parallax `[0..1]`
//!   (1 = world space, 0 = fixed to the screen, intermediate = classical parallax);
//! - [`Renderer2D`] — offscreen wgpu renderer: draws the draw list into a virtual
//!   resolution target (nearest/linear filtering), then aspect-preserving blits
//!   it into the output resolution (letterbox/pillarbox, optional integer scale)
//!   and returns ARGB `u32` pixels for presentation/readback.
//!
//! No window or runtime is created here: the host presents [`Renderer2D::render`]
//! pixels with its own window layer.

use bytemuck::{Pod, Zeroable};
use std::time::Instant;

// ---------------------------------------------------------------------------
// Geometry helpers
// ---------------------------------------------------------------------------

/// Axis-aligned rectangle (world or pixel units; `x` right, `y` down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.x < o.right() && self.right() > o.x && self.y < o.bottom() && self.bottom() > o.y
    }
    pub fn contains(&self, p: [f32; 2]) -> bool {
        p[0] >= self.x && p[0] <= self.right() && p[1] >= self.y && p[1] <= self.bottom()
    }
}

/// Orthographic 2D camera: centre `pos`, `zoom` (1 = one world unit per virtual pixel).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera2D {
    pub pos: [f32; 2],
    pub zoom: f32,
}

impl Default for Camera2D {
    fn default() -> Self {
        Self {
            pos: [0.0, 0.0],
            zoom: 1.0,
        }
    }
}

impl Camera2D {
    pub fn new(pos: [f32; 2], zoom: f32) -> Self {
        Self {
            pos,
            zoom: if zoom > 0.0 { zoom } else { 1.0 },
        }
    }

    /// Visible world rectangle for a viewport of `virtual_size` pixels.
    pub fn view_rect(&self, virtual_size: [f32; 2]) -> Rect {
        let hw = virtual_size[0] / (2.0 * self.zoom.max(1e-6));
        let hh = virtual_size[1] / (2.0 * self.zoom.max(1e-6));
        Rect::new(self.pos[0] - hw, self.pos[1] - hh, hw * 2.0, hh * 2.0)
    }

    /// World point → virtual pixel coordinates (origin top-left).
    pub fn world_to_screen(&self, p: [f32; 2], virtual_size: [f32; 2]) -> [f32; 2] {
        [
            (p[0] - self.pos[0]) * self.zoom + virtual_size[0] * 0.5,
            (p[1] - self.pos[1]) * self.zoom + virtual_size[1] * 0.5,
        ]
    }

    /// Virtual pixel coordinates → world point.
    pub fn screen_to_world(&self, s: [f32; 2], virtual_size: [f32; 2]) -> [f32; 2] {
        [
            (s[0] - virtual_size[0] * 0.5) / self.zoom.max(1e-6) + self.pos[0],
            (s[1] - virtual_size[1] * 0.5) / self.zoom.max(1e-6) + self.pos[1],
        ]
    }

    /// Column-major world → clip matrix (y down in world, y up in NDC).
    fn view_proj_cols(&self, virtual_size: [f32; 2]) -> [[f32; 4]; 4] {
        let vw = virtual_size[0].max(1.0);
        let vh = virtual_size[1].max(1.0);
        let sx = 2.0 * self.zoom / vw;
        let sy = -2.0 * self.zoom / vh;
        [
            [sx, 0.0, 0.0, 0.0],
            [0.0, sy, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [-sx * self.pos[0], -sy * self.pos[1], 0.0, 1.0],
        ]
    }
}

// ---------------------------------------------------------------------------
// Textures, atlases, tilemaps
// ---------------------------------------------------------------------------

/// RGBA8 texture data (top-left origin).
#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Texture {
    /// Decode a PNG/JPEG/GIF/... file from memory into RGBA8.
    pub fn from_image_bytes(bytes: &[u8]) -> Result<Self, String> {
        let img = image::load_from_memory(bytes).map_err(|e| format!("image decode: {e}"))?;
        let rgba = img.to_rgba8();
        let (width, height) = rgba.dimensions();
        Ok(Self {
            width,
            height,
            rgba: rgba.into_raw(),
        })
    }

    pub fn from_png_path(path: impl AsRef<std::path::Path>) -> Result<Self, String> {
        let bytes = std::fs::read(path.as_ref()).map_err(|e| format!("read {}: {e}", path.as_ref().display()))?;
        Self::from_image_bytes(&bytes)
    }

    /// Upload-ready texture from raw RGBA8 pixels (e.g. decoded by `kengai_assets2d::image_io`).
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self, String> {
        let need = width as usize * height as usize * 4;
        if width == 0 || height == 0 || rgba.len() != need {
            return Err(format!(
                "texture: {}x{} needs {} RGBA bytes, got {}",
                width,
                height,
                need,
                rgba.len()
            ));
        }
        Ok(Self { width, height, rgba })
    }

    /// Solid RGBA colour texture.
    pub fn solid(width: u32, height: u32, color: [u8; 4]) -> Self {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            rgba.extend_from_slice(&color);
        }
        Self { width, height, rgba }
    }
}

/// Source rectangle inside an atlas texture, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Region {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
}

/// Grid atlas (`tile_w`×`tile_h` cells, row-major from top-left) with optional
/// named regions. Region index `0` is the top-left cell.
#[derive(Clone)]
pub struct Atlas {
    pub texture: Texture,
    pub tile_w: u32,
    pub tile_h: u32,
    pub cols: u32,
    pub rows: u32,
    pub named: Vec<(String, Region)>,
}

impl Atlas {
    pub fn from_grid(texture: Texture, tile_w: u32, tile_h: u32) -> Self {
        let tile_w = tile_w.max(1);
        let tile_h = tile_h.max(1);
        let cols = (texture.width / tile_w).max(1);
        let rows = (texture.height / tile_h).max(1);
        Self {
            texture,
            tile_w,
            tile_h,
            cols,
            rows,
            named: Vec::new(),
        }
    }

    /// Decode PNG/... bytes and build a grid atlas.
    pub fn from_grid_png(bytes: &[u8], tile_w: u32, tile_h: u32) -> Result<Self, String> {
        Ok(Self::from_grid(Texture::from_image_bytes(bytes)?, tile_w, tile_h))
    }

    pub fn tile_count(&self) -> usize {
        (self.cols * self.rows) as usize
    }

    /// Pixel region of grid cell `index` (row-major).
    pub fn region(&self, index: usize) -> Option<Region> {
        if index >= self.tile_count() {
            return None;
        }
        let cx = (index as u32 % self.cols) as f32;
        let cy = (index as u32 / self.cols) as f32;
        Some(Region::new(
            cx * self.tile_w as f32,
            cy * self.tile_h as f32,
            self.tile_w as f32,
            self.tile_h as f32,
        ))
    }

    /// Add (or replace) a named region.
    pub fn add_region(&mut self, name: &str, region: Region) {
        if let Some(e) = self.named.iter_mut().find(|(n, _)| n == name) {
            e.1 = region;
        } else {
            self.named.push((name.to_string(), region));
        }
    }

    pub fn named_region(&self, name: &str) -> Option<Region> {
        self.named.iter().find(|(n, _)| n == name).map(|(_, r)| *r)
    }

    pub fn texture_size(&self) -> [f32; 2] {
        [self.texture.width as f32, self.texture.height as f32]
    }
}

/// Tile grid: `0` = empty cell, `v > 0` = atlas cell `v`.
#[derive(Clone, Debug, PartialEq)]
pub struct TileMap {
    pub cols: usize,
    pub rows: usize,
    pub tiles: Vec<u16>,
}

impl TileMap {
    pub fn new(cols: usize, rows: usize) -> Self {
        Self {
            cols,
            rows,
            tiles: vec![0; cols * rows],
        }
    }
    pub fn set(&mut self, x: usize, y: usize, tile: u16) {
        if x < self.cols && y < self.rows {
            self.tiles[y * self.cols + x] = tile;
        }
    }
    pub fn get(&self, x: usize, y: usize) -> u16 {
        if x < self.cols && y < self.rows {
            self.tiles[y * self.cols + x]
        } else {
            0
        }
    }
}

// ---------------------------------------------------------------------------
// Draw list (quads)
// ---------------------------------------------------------------------------

/// One textured, tinted, parallax-aware quad. `dst` is in layer space (world
/// units for parallax = 1); `uv` is `[u0, v0, u1, v1]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad {
    pub tex: u32,
    pub uv: [f32; 4],
    pub dst: Rect,
    pub color: [f32; 4],
    pub parallax: [f32; 2],
    pub z: f32,
    /// Rotation in radians around the centre of `dst` (positive = clockwise on screen, Y down).
    pub rot: f32,
    /// Additive blending (`dst + src * src.a`) instead of alpha blending, for glows and lightning.
    pub additive: bool,
}

/// Ordered list of quads to draw. Quads are sorted by `(z, texture)` at render
/// time (stable), so sprites with higher `z` draw on top and consecutive quads
/// sharing a texture are batched into one draw call.
#[derive(Clone, Default)]
pub struct DrawList {
    pub quads: Vec<Quad>,
}

impl DrawList {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.quads.clear();
    }

    pub fn len(&self) -> usize {
        self.quads.len()
    }

    pub fn is_empty(&self) -> bool {
        self.quads.is_empty()
    }

    /// Raw quad with explicit `uv = [u0, v0, u1, v1]`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_raw(&mut self, tex: u32, uv: [f32; 4], dst: Rect, color: [f32; 4], parallax: [f32; 2], z: f32) -> usize {
        self.push_raw_ex(tex, uv, dst, color, parallax, z, 0.0, false)
    }

    /// Raw quad with rotation around the centre of `dst` (radians, clockwise on screen)
    /// and optional additive blending.
    #[allow(clippy::too_many_arguments)]
    pub fn push_raw_ex(
        &mut self,
        tex: u32,
        uv: [f32; 4],
        dst: Rect,
        color: [f32; 4],
        parallax: [f32; 2],
        z: f32,
        rot: f32,
        additive: bool,
    ) -> usize {
        self.quads.push(Quad {
            tex,
            uv,
            dst,
            color,
            parallax,
            z,
            rot: if rot.is_finite() { rot } else { 0.0 },
            additive,
        });
        self.quads.len() - 1
    }

    /// Rotated alpha-blended raw quad (shorthand for `push_raw_ex(.., rot, false)`).
    #[allow(clippy::too_many_arguments)]
    pub fn push_raw_rot(&mut self, tex: u32, uv: [f32; 4], dst: Rect, color: [f32; 4], parallax: [f32; 2], z: f32, rot: f32) -> usize {
        self.push_raw_ex(tex, uv, dst, color, parallax, z, rot, false)
    }

    /// Additive raw quad (shorthand for `push_raw_ex(.., 0.0, true)`): result = dst + src * src.a.
    #[allow(clippy::too_many_arguments)]
    pub fn push_raw_add(&mut self, tex: u32, uv: [f32; 4], dst: Rect, color: [f32; 4], parallax: [f32; 2], z: f32) -> usize {
        self.push_raw_ex(tex, uv, dst, color, parallax, z, 0.0, true)
    }

    /// Draw a pixel region of texture `tex` (size `tex_size` pixels) into `dst`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_sprite(
        &mut self,
        tex: u32,
        tex_size: [f32; 2],
        region: Region,
        dst: Rect,
        color: [f32; 4],
        parallax: [f32; 2],
        z: f32,
    ) -> usize {
        let tw = tex_size[0].max(1.0);
        let th = tex_size[1].max(1.0);
        let uv = [
            region.x / tw,
            region.y / th,
            (region.x + region.w) / tw,
            (region.y + region.h) / th,
        ];
        self.push_raw(tex, uv, dst, color, parallax, z)
    }

    /// Draw an atlas grid cell (`0` = first cell) into `dst`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_atlas_tile(
        &mut self,
        tex: u32,
        atlas: &Atlas,
        tile: usize,
        dst: Rect,
        color: [f32; 4],
        parallax: [f32; 2],
        z: f32,
    ) -> Option<usize> {
        let region = atlas.region(tile)?;
        Some(self.push_sprite(tex, atlas.texture_size(), region, dst, color, parallax, z))
    }

    /// Draw an atlas grid cell with rotation and optional additive blending.
    #[allow(clippy::too_many_arguments)]
    pub fn push_atlas_tile_ex(
        &mut self,
        tex: u32,
        atlas: &Atlas,
        tile: usize,
        dst: Rect,
        color: [f32; 4],
        parallax: [f32; 2],
        z: f32,
        rot: f32,
        additive: bool,
    ) -> Option<usize> {
        let region = atlas.region(tile)?;
        let tw = atlas.texture_size()[0].max(1.0);
        let th = atlas.texture_size()[1].max(1.0);
        let uv = [
            region.x / tw,
            region.y / th,
            (region.x + region.w) / tw,
            (region.y + region.h) / th,
        ];
        Some(self.push_raw_ex(tex, uv, dst, color, parallax, z, rot, additive))
    }

    /// Draw a named atlas region into `dst`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_atlas_region(
        &mut self,
        tex: u32,
        atlas: &Atlas,
        name: &str,
        dst: Rect,
        color: [f32; 4],
        parallax: [f32; 2],
        z: f32,
    ) -> Option<usize> {
        let region = atlas.named_region(name)?;
        Some(self.push_sprite(tex, atlas.texture_size(), region, dst, color, parallax, z))
    }

    /// Draw the entire texture (uv 0..1) into `dst`.
    pub fn push_texture(&mut self, tex: u32, dst: Rect, color: [f32; 4], parallax: [f32; 2], z: f32) -> usize {
        self.push_raw(tex, [0.0, 0.0, 1.0, 1.0], dst, color, parallax, z)
    }

    /// Draw the entire texture with rotation (radians, around the centre of `dst`) and optional additive blending.
    #[allow(clippy::too_many_arguments)]
    pub fn push_texture_ex(&mut self, tex: u32, dst: Rect, color: [f32; 4], parallax: [f32; 2], z: f32, rot: f32, additive: bool) -> usize {
        self.push_raw_ex(tex, [0.0, 0.0, 1.0, 1.0], dst, color, parallax, z, rot, additive)
    }

    /// Draw a tilemap layer with view culling. `origin` is the top-left of the
    /// tile grid in layer space; `tile_size` the pixel size of one tile.
    /// Returns the number of quads emitted.
    #[allow(clippy::too_many_arguments)]
    pub fn push_tilemap(
        &mut self,
        tex: u32,
        atlas: &Atlas,
        map: &TileMap,
        tile_size: [f32; 2],
        origin: [f32; 2],
        camera: &Camera2D,
        virtual_size: [f32; 2],
        parallax: [f32; 2],
        color: [f32; 4],
        z: f32,
    ) -> usize {
        let visible = layer_view_rect(camera, virtual_size, parallax);
        let tw = tile_size[0].max(1e-3);
        let th = tile_size[1].max(1e-3);
        let x0 = (((visible.x - origin[0]) / tw).floor() as i32).max(0) as usize;
        let y0 = (((visible.y - origin[1]) / th).floor() as i32).max(0) as usize;
        let x1 = (((visible.right() - origin[0]) / tw).ceil() as i32).min(map.cols as i32).max(0) as usize;
        let y1 = (((visible.bottom() - origin[1]) / th).ceil() as i32).min(map.rows as i32).max(0) as usize;
        let tex_size = atlas.texture_size();
        let mut pushed = 0;
        for ty in y0..y1 {
            for tx in x0..x1 {
                let v = map.get(tx, ty);
                if v == 0 {
                    continue;
                }
                let Some(region) = atlas.region(v as usize) else { continue };
                let dst = Rect::new(origin[0] + tx as f32 * tw, origin[1] + ty as f32 * th, tw, th);
                self.push_sprite(tex, tex_size, region, dst, color, parallax, z);
                pushed += 1;
            }
        }
        pushed
    }

    /// Layer-space rectangle visible by a parallax layer `parallax`.
    pub fn visible_layer_rect(&self, camera: &Camera2D, virtual_size: [f32; 2], parallax: [f32; 2]) -> Rect {
        layer_view_rect(camera, virtual_size, parallax)
    }
}

/// Visible rectangle in layer space for parallax factors `parallax`:
/// the camera view shifted by `camera.pos * parallax` (1 = world, 0 = screen).
pub fn layer_view_rect(camera: &Camera2D, virtual_size: [f32; 2], parallax: [f32; 2]) -> Rect {
    let hw = virtual_size[0] / (2.0 * camera.zoom.max(1e-6));
    let hh = virtual_size[1] / (2.0 * camera.zoom.max(1e-6));
    let cx = camera.pos[0] * parallax[0];
    let cy = camera.pos[1] * parallax[1];
    Rect::new(cx - hw, cy - hh, hw * 2.0, hh * 2.0)
}

// ---------------------------------------------------------------------------
// CPU vertex building (also used by unit tests)
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable, Debug, PartialEq)]
struct QuadVertex {
    pos: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
    parallax: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct VertexBatch {
    tex: u32,
    start: u32,
    count: u32,
    additive: bool,
}

fn build_vertices(quads: &[Quad], tex_count: usize) -> (Vec<QuadVertex>, Vec<VertexBatch>) {
    let mut order: Vec<usize> = (0..quads.len()).filter(|&i| (quads[i].tex as usize) < tex_count).collect();
    order.sort_by(|&a, &b| {
        let qa = &quads[a];
        let qb = &quads[b];
        qa.z.total_cmp(&qb.z).then(qa.additive.cmp(&qb.additive)).then(qa.tex.cmp(&qb.tex))
    });
    let mut verts = Vec::with_capacity(order.len() * 6);
    let mut batches: Vec<VertexBatch> = Vec::new();
    for &qi in &order {
        let q = &quads[qi];
        let cx = q.dst.x + q.dst.w * 0.5;
        let cy = q.dst.y + q.dst.h * 0.5;
        let hw = q.dst.w * 0.5;
        let hh = q.dst.h * 0.5;
        let (sn, cs) = if q.rot != 0.0 { (q.rot.sin(), q.rot.cos()) } else { (0.0, 1.0) };
        let corner = |lx: f32, ly: f32| -> [f32; 2] { [cx + lx * cs - ly * sn, cy + lx * sn + ly * cs] };
        let (tl, tr, br, bl) = (corner(-hw, -hh), corner(hw, -hh), corner(hw, hh), corner(-hw, hh));
        let [u0, v0, u1, v1] = q.uv;
        let v = |p: [f32; 2], u: f32, vv: f32| QuadVertex {
            pos: p,
            uv: [u, vv],
            color: q.color,
            parallax: q.parallax,
        };
        let start = verts.len() as u32;
        verts.extend_from_slice(&[
            v(tl, u0, v0),
            v(tr, u1, v0),
            v(br, u1, v1),
            v(tl, u0, v0),
            v(br, u1, v1),
            v(bl, u0, v1),
        ]);
        match batches.last_mut() {
            Some(b) if b.tex == q.tex && b.additive == q.additive => b.count += 6,
            _ => batches.push(VertexBatch {
                tex: q.tex,
                start,
                count: 6,
                additive: q.additive,
            }),
        }
    }
    (verts, batches)
}

// ---------------------------------------------------------------------------
// GPU renderer
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct QuadUbo {
    view_proj: [[f32; 4]; 4],
    cam_pos: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct BlitUbo {
    scale: [f32; 2],
    offset: [f32; 2],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct PostUbo {
    texel: [f32; 2],
    dir: [f32; 2],
    params: [f32; 4],
}

/// Stride between post-pass uniform slots (uniform buffer offsets must be 256-byte aligned).
const POST_SLOT: u64 = 256;

/// Texture sampling filter for sprites and the virtual→output blit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterMode {
    Nearest,
    Linear,
}

/// HDR bloom + tonemap post-processing for [`Renderer2D::render`].
///
/// When `enabled`, the scene is rendered into a half-float (HDR) virtual target, bright texels
/// above `threshold` are blurred at half resolution (two separable Gaussian iterations) and added
/// back with `intensity`, everything is multiplied by `exposure` and mapped through the ACES filmic
/// tonemap before the letterbox blit. Disabled by default (the legacy 8-bit path is unchanged).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PostSettings {
    pub enabled: bool,
    /// Bright-pass threshold in scene-linear HDR units (values above it feed the bloom).
    pub threshold: f32,
    /// How much of the blurred bright pass is added back to the scene.
    pub intensity: f32,
    /// Exposure applied before the tonemap.
    pub exposure: f32,
}

impl Default for PostSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            threshold: 0.75,
            intensity: 0.9,
            exposure: 1.0,
        }
    }
}

impl PostSettings {
    /// Post-processing with bloom enabled and default parameters.
    pub fn bloom() -> Self {
        Self { enabled: true, ..Self::default() }
    }

    /// Finite, clamped copy of the settings (NaN/inf fall back to defaults).
    pub fn sanitized(&self) -> Self {
        let d = Self::default();
        let fix = |v: f32, def: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { def };
        Self {
            enabled: self.enabled,
            threshold: fix(self.threshold, d.threshold, 0.0, 8.0),
            intensity: fix(self.intensity, d.intensity, 0.0, 4.0),
            exposure: fix(self.exposure, d.exposure, 0.05, 8.0),
        }
    }
}

/// ACES filmic tonemap (Narkowicz fit) used by the post composite pass, exposed for tests and
/// CPU-side preview tools. Input is scene-linear; output is clamped to `0..1`.
pub fn aces_tonemap(x: f32) -> f32 {
    if !x.is_finite() || x <= 0.0 {
        return 0.0;
    }
    let v = (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
    v.clamp(0.0, 1.0)
}

/// Output configuration for [`Renderer2D::render`].
#[derive(Clone, Debug, PartialEq)]
pub struct Config2D {
    /// Internal virtual resolution (e.g. 640×360 pixel-art canvas).
    pub virtual_size: [u32; 2],
    /// Final output resolution (e.g. 1280×720).
    pub output_size: [u32; 2],
    /// Filter used for sprites and the final upscale.
    pub filter: FilterMode,
    /// Use the largest integer scale when upscaling the virtual frame (pixel-perfect).
    pub integer_scale: bool,
    /// Clear colour of the virtual frame (RGBA 0..1).
    pub clear: [f32; 4],
    /// Optional HDR bloom + ACES tonemap post-processing (disabled by default).
    pub post: PostSettings,
}

impl Default for Config2D {
    fn default() -> Self {
        Self {
            virtual_size: [640, 360],
            output_size: [1280, 720],
            filter: FilterMode::Nearest,
            integer_scale: false,
            clear: [0.02, 0.03, 0.07, 1.0],
            post: PostSettings::default(),
        }
    }
}

struct GpuTex {
    view: wgpu::TextureView,
    bg: wgpu::BindGroup,
    #[allow(dead_code)]
    width: u32,
    #[allow(dead_code)]
    height: u32,
}

/// Offscreen 2D renderer (own wgpu device). Create textures with
/// [`Renderer2D::create_texture`], fill a [`DrawList`] and call [`Renderer2D::render`].
pub struct Renderer2D {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pub adapter_name: String,
    pub backend: String,

    sprite_layout: wgpu::BindGroupLayout,
    blit_layout: wgpu::BindGroupLayout,
    sprite_pipeline: wgpu::RenderPipeline,
    additive_pipeline: wgpu::RenderPipeline,
    blit_pipeline: wgpu::RenderPipeline,
    post_layout: wgpu::BindGroupLayout,
    bright_pipeline: wgpu::RenderPipeline,
    blur_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    post_ring: wgpu::Buffer,
    quad_buf: wgpu::Buffer,
    blit_buf: wgpu::Buffer,
    sampler_nearest: wgpu::Sampler,
    sampler_linear: wgpu::Sampler,
    blit_filter: FilterMode,
    textures: Vec<GpuTex>,

    vb: wgpu::Buffer,
    vb_cap: usize,

    virtual_size: [u32; 2],
    output_size: [u32; 2],
    virtual_tex: wgpu::Texture,
    virtual_view: wgpu::TextureView,
    bloom_a_tex: wgpu::Texture,
    bloom_a_view: wgpu::TextureView,
    bloom_b_tex: wgpu::Texture,
    bloom_b_view: wgpu::TextureView,
    bloom_size: [u32; 2],
    ldr_tex: wgpu::Texture,
    ldr_view: wgpu::TextureView,
    out_tex: wgpu::Texture,
    out_view: wgpu::TextureView,
    blit_bg: wgpu::BindGroup,
    blit_bg_post: wgpu::BindGroup,
    readback: wgpu::Buffer,
    readback_row: u32,
    pixels: Vec<u32>,

    pub last_quads: usize,
    pub last_batches: usize,
    pub last_ms: f32,
}

impl Renderer2D {
    pub fn new() -> Result<Self, String> {
        pollster::block_on(Self::new_async())
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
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
                .map_err(|e| format!("2D GPU-адаптер не найден: {e}"))?,
        };
        let info = adapter.get_info();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("Kenga 2D GPU"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::default(),
                trace: wgpu::Trace::Off,
            })
            .await
            .map_err(|e| format!("2D GPU-устройство недоступно: {e}"))?;

        let uniform_entry = |binding: u32, size: u64| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: std::num::NonZeroU64::new(size),
            },
            count: None,
        };
        let tex_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                multisampled: false,
                view_dimension: wgpu::TextureViewDimension::D2,
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
            },
            count: None,
        };
        let samp_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let sprite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("r2d_sprite_layout"),
            entries: &[
                uniform_entry(0, std::mem::size_of::<QuadUbo>() as u64),
                tex_entry(1),
                samp_entry(2),
            ],
        });
        let blit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("r2d_blit_layout"),
            entries: &[
                uniform_entry(0, std::mem::size_of::<BlitUbo>() as u64),
                tex_entry(1),
                samp_entry(2),
            ],
        });

        let quad_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("r2d_quad_ubo"),
            size: std::mem::size_of::<QuadUbo>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let blit_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("r2d_blit_ubo"),
            size: std::mem::size_of::<BlitUbo>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let sampler_nearest = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("r2d_nearest"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let sampler_linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("r2d_linear"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let quad_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("r2d_quad_wgsl"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("quad.wgsl"))),
        });
        let blit_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("r2d_blit_wgsl"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("blit.wgsl"))),
        });
        let sprite_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("r2d_sprite_pl"),
            bind_group_layouts: &[Some(&sprite_layout)],
            immediate_size: 0,
        });
        let blit_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("r2d_blit_pl"),
            bind_group_layouts: &[Some(&blit_layout)],
            immediate_size: 0,
        });

        const V_ATTRS: [wgpu::VertexAttribute; 4] =
            wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x2];
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<QuadVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &V_ATTRS,
        };
        let primitive = wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        };
        let blend = wgpu::BlendState::ALPHA_BLENDING;
        let sprite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("r2d_sprite_pipeline"),
            layout: Some(&sprite_pl),
            vertex: wgpu::VertexState {
                module: &quad_sm,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[vertex_layout.clone()],
            },
            fragment: Some(wgpu::FragmentState {
                module: &quad_sm,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: Some(blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive,
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let additive_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let additive_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("r2d_additive_pipeline"),
            layout: Some(&sprite_pl),
            vertex: wgpu::VertexState {
                module: &quad_sm,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[vertex_layout.clone()],
            },
            fragment: Some(wgpu::FragmentState {
                module: &quad_sm,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: Some(additive_blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive,
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let blit_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("r2d_blit_pipeline"),
            layout: Some(&blit_pl),
            vertex: wgpu::VertexState {
                module: &blit_sm,
                entry_point: Some("vs_blit"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &blit_sm,
                entry_point: Some("fs_blit"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive,
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let post_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("r2d_post_layout"),
            entries: &[
                uniform_entry(0, std::mem::size_of::<PostUbo>() as u64),
                tex_entry(1),
                tex_entry(2),
                samp_entry(3),
            ],
        });
        let post_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("r2d_post_wgsl"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("post.wgsl"))),
        });
        let post_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("r2d_post_pl"),
            bind_group_layouts: &[Some(&post_layout)],
            immediate_size: 0,
        });
        let make_post_pipeline = |label: &str, entry: &str, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&post_pl),
                vertex: wgpu::VertexState {
                    module: &post_sm,
                    entry_point: Some("vs_full"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &post_sm,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive,
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let bright_pipeline = make_post_pipeline("r2d_bright_pipeline", "fs_bright", wgpu::TextureFormat::Rgba16Float);
        let blur_pipeline = make_post_pipeline("r2d_blur_pipeline", "fs_blur", wgpu::TextureFormat::Rgba16Float);
        let composite_pipeline = make_post_pipeline("r2d_composite_pipeline", "fs_composite", wgpu::TextureFormat::Rgba8Unorm);
        let post_ring = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("r2d_post_ring"),
            size: POST_SLOT * 6,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let vb = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("r2d_vb"),
            size: 65536,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let vb_cap = 65536usize;

        // Initial 1x1 targets; ensure_targets() builds the real ones on the first render.
        let make_dummy = |usage: wgpu::TextureUsages| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("r2d_dummy"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage,
                view_formats: &[],
            })
        };
        let virtual_tex = make_dummy(wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
        let virtual_view = virtual_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let out_tex = make_dummy(wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        let out_view = out_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("r2d_readback"),
            size: 4,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let blit_bg = make_blit_bg(&device, &blit_layout, &blit_buf, &virtual_view, &sampler_nearest);
        let att_tex = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let bloom_a_tex = make_dummy(att_tex);
        let bloom_a_view = bloom_a_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let bloom_b_tex = make_dummy(att_tex);
        let bloom_b_view = bloom_b_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let ldr_tex = make_dummy(att_tex);
        let ldr_view = ldr_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let blit_bg_post = make_blit_bg(&device, &blit_layout, &blit_buf, &ldr_view, &sampler_nearest);

        let mut r = Self {
            instance,
            adapter,
            device,
            queue,
            adapter_name: format!("{} ({:?})", info.name, info.backend),
            backend: format!("{:?}", info.backend),
            sprite_layout,
            blit_layout,
            sprite_pipeline,
            additive_pipeline,
            blit_pipeline,
            post_layout,
            bright_pipeline,
            blur_pipeline,
            composite_pipeline,
            post_ring,
            quad_buf,
            blit_buf,
            sampler_nearest,
            sampler_linear,
            blit_filter: FilterMode::Nearest,
            textures: Vec::new(),
            vb,
            vb_cap,
            virtual_size: [0, 0],
            output_size: [0, 0],
            virtual_tex,
            virtual_view,
            bloom_a_tex,
            bloom_a_view,
            bloom_b_tex,
            bloom_b_view,
            bloom_size: [1, 1],
            ldr_tex,
            ldr_view,
            out_tex,
            out_view,
            blit_bg,
            blit_bg_post,
            readback,
            readback_row: 4,
            pixels: Vec::new(),
            last_quads: 0,
            last_batches: 0,
            last_ms: 0.0,
        };
        r.ensure_targets([640, 360], [1280, 720], FilterMode::Nearest);
        Ok(r)
    }

    fn tex_bg(&self, view: &wgpu::TextureView, filter: FilterMode) -> wgpu::BindGroup {
        let sampler = if filter == FilterMode::Nearest {
            &self.sampler_nearest
        } else {
            &self.sampler_linear
        };
        make_tex_bg(&self.device, &self.sprite_layout, &self.quad_buf, view, sampler)
    }

    /// Upload a texture and return its id for [`DrawList`] quads.
    pub fn create_texture(&mut self, tex: &Texture) -> u32 {
        let w = tex.width.max(1);
        let h = tex.height.max(1);
        let gpu_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("r2d_tex"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut rgba = tex.rgba.clone();
        let need = (w * h * 4) as usize;
        if rgba.len() < need {
            rgba.resize(need, 255);
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &gpu_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &rgba[..need],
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
        let view = gpu_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let bg = self.tex_bg(&view, FilterMode::Nearest);
        self.textures.push(GpuTex {
            view,
            bg,
            width: w,
            height: h,
        });
        (self.textures.len() - 1) as u32
    }

    /// Number of uploaded textures.
    pub fn texture_count(&self) -> usize {
        self.textures.len()
    }

    fn ensure_targets(&mut self, virtual_size: [u32; 2], output_size: [u32; 2], filter: FilterMode) {
        let vw = virtual_size[0].max(1);
        let vh = virtual_size[1].max(1);
        let ow = output_size[0].max(1);
        let oh = output_size[1].max(1);
        let virt_changed = self.virtual_size != [vw, vh];
        if virt_changed {
            let mk = |label: &str, w: u32, h: u32, format: wgpu::TextureFormat| {
                self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
            };
            // Scene target is half-float (HDR) so additive glows accumulate without 8-bit clipping.
            let scene = mk("r2d_scene_hdr", vw, vh, wgpu::TextureFormat::Rgba16Float);
            self.virtual_view = scene.create_view(&wgpu::TextureViewDescriptor::default());
            self.virtual_tex = scene;
            // Half-resolution bloom ping-pong targets.
            let bw = (vw + 1) / 2;
            let bh = (vh + 1) / 2;
            let ba = mk("r2d_bloom_a", bw, bh, wgpu::TextureFormat::Rgba16Float);
            self.bloom_a_view = ba.create_view(&wgpu::TextureViewDescriptor::default());
            self.bloom_a_tex = ba;
            let bb = mk("r2d_bloom_b", bw, bh, wgpu::TextureFormat::Rgba16Float);
            self.bloom_b_view = bb.create_view(&wgpu::TextureViewDescriptor::default());
            self.bloom_b_tex = bb;
            self.bloom_size = [bw, bh];
            // LDR composite target (virtual resolution, tonemapped), then blitted to the output.
            let ldr = mk("r2d_ldr", vw, vh, wgpu::TextureFormat::Rgba8Unorm);
            self.ldr_view = ldr.create_view(&wgpu::TextureViewDescriptor::default());
            self.ldr_tex = ldr;
            self.virtual_size = [vw, vh];
        }
        let out_changed = self.output_size != [ow, oh];
        if out_changed {
            let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("r2d_output"),
                size: wgpu::Extent3d {
                    width: ow,
                    height: oh,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            self.out_tex = tex;
            self.out_view = view;
            self.output_size = [ow, oh];
            self.pixels = vec![0xFF00_0000; (ow * oh) as usize];
        }
        let row = ((ow * 4 + 255) / 256) * 256;
        if out_changed || row != self.readback_row {
            self.readback = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("r2d_readback"),
                size: (row * oh) as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.readback_row = row;
        }
        if virt_changed || out_changed || self.blit_filter != filter {
            let sampler = if filter == FilterMode::Nearest {
                &self.sampler_nearest
            } else {
                &self.sampler_linear
            };
            self.blit_bg = make_blit_bg(&self.device, &self.blit_layout, &self.blit_buf, &self.virtual_view, sampler);
            self.blit_bg_post = make_blit_bg(&self.device, &self.blit_layout, &self.blit_buf, &self.ldr_view, sampler);
            self.blit_filter = filter;
        }
    }

    /// Render `draw` through `camera` into a virtual frame and upscale it to the
    /// output resolution. Returns ARGB `u32` pixels (`0xAARRGGBB`, row-major).
    pub fn render(&mut self, draw: &DrawList, camera: &Camera2D, cfg: &Config2D) -> Result<&[u32], String> {
        let t0 = Instant::now();
        let [vw, vh] = [cfg.virtual_size[0].max(1), cfg.virtual_size[1].max(1)];
        let [ow, oh] = [cfg.output_size[0].max(1), cfg.output_size[1].max(1)];
        self.ensure_targets([vw, vh], [ow, oh], cfg.filter);

        let (verts, batches) = build_vertices(&draw.quads, self.textures.len());
        self.last_quads = verts.len() / 6;
        self.last_batches = batches.len();

        let ubo = QuadUbo {
            view_proj: camera.view_proj_cols([vw as f32, vh as f32]),
            cam_pos: [camera.pos[0], camera.pos[1], vw as f32, vh as f32],
        };
        self.queue.write_buffer(&self.quad_buf, 0, bytemuck::bytes_of(&ubo));

        // Letterbox/pillarbox fit of the virtual frame into the output.
        let fit = (ow as f32 / vw as f32).min(oh as f32 / vh as f32);
        let scale = if cfg.integer_scale && fit >= 1.0 { fit.floor() } else { fit };
        let sx = (vw as f32 * scale) / ow as f32;
        let sy = (vh as f32 * scale) / oh as f32;
        let blit = BlitUbo {
            scale: [sx, sy],
            offset: [0.0, 0.0],
        };
        self.queue.write_buffer(&self.blit_buf, 0, bytemuck::bytes_of(&blit));

        if !verts.is_empty() {
            let bytes = verts.len() * std::mem::size_of::<QuadVertex>();
            if bytes > self.vb_cap {
                let cap = bytes.next_power_of_two().max(65536);
                self.vb = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("r2d_vb"),
                    size: cap as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.vb_cap = cap;
            }
            self.queue.write_buffer(&self.vb, 0, bytemuck::cast_slice(&verts));
        }

        let clear = wgpu::Color {
            r: cfg.clear[0] as f64,
            g: cfg.clear[1] as f64,
            b: cfg.clear[2] as f64,
            a: cfg.clear[3] as f64,
        };
        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("r2d_enc"),
        });
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("r2d_virtual_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.virtual_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if !batches.is_empty() {
                let mut cur_additive: Option<bool> = None;
                for b in &batches {
                    if cur_additive != Some(b.additive) {
                        rp.set_pipeline(if b.additive { &self.additive_pipeline } else { &self.sprite_pipeline });
                        cur_additive = Some(b.additive);
                    }
                    rp.set_bind_group(0, &self.textures[b.tex as usize].bg, &[]);
                    let first = b.start;
                    let last = b.start + b.count;
                    // Slice in vertices so each batch's vertices start at index 0.
                    rp.set_vertex_buffer(0, self.vb.slice((first as usize * std::mem::size_of::<QuadVertex>()) as u64..(last as usize * std::mem::size_of::<QuadVertex>()) as u64));
                    rp.draw(0..b.count, 0..1);
                }
            }
        }
        let post = cfg.post.sanitized();
        if post.enabled {
            let [bw, bh] = self.bloom_size;
            let tx = 1.0 / vw as f32;
            let ty = 1.0 / vh as f32;
            let bx = 1.0 / bw as f32;
            let by = 1.0 / bh as f32;
            let ubos: [PostUbo; 6] = [
                PostUbo { texel: [tx, ty], dir: [0.0, 0.0], params: [post.threshold, 0.0, 0.0, 0.0] },
                PostUbo { texel: [bx, by], dir: [1.0, 0.0], params: [0.0, 0.0, 1.0, 0.0] },
                PostUbo { texel: [bx, by], dir: [0.0, 1.0], params: [0.0, 0.0, 1.0, 0.0] },
                PostUbo { texel: [bx, by], dir: [1.0, 0.0], params: [0.0, 0.0, 2.0, 0.0] },
                PostUbo { texel: [bx, by], dir: [0.0, 1.0], params: [0.0, 0.0, 2.0, 0.0] },
                PostUbo { texel: [0.0, 0.0], dir: [0.0, 0.0], params: [post.intensity, post.exposure, 0.0, 0.0] },
            ];
            for (i, u) in ubos.iter().enumerate() {
                self.queue.write_buffer(&self.post_ring, i as u64 * POST_SLOT, bytemuck::bytes_of(u));
            }
            let ubo_size = std::mem::size_of::<PostUbo>() as u64;
            let post_bg = |slot: usize, a: &wgpu::TextureView, b: &wgpu::TextureView| {
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("r2d_post_bg"),
                    layout: &self.post_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &self.post_ring,
                                offset: slot as u64 * POST_SLOT,
                                size: std::num::NonZeroU64::new(ubo_size),
                            }),
                        },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(a) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(b) },
                        wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler_linear) },
                    ],
                })
            };
            // (slot, pipeline, destination view, tex_a, tex_b)
            let steps: [(usize, &wgpu::RenderPipeline, &wgpu::TextureView, &wgpu::TextureView, &wgpu::TextureView); 6] = [
                (0, &self.bright_pipeline, &self.bloom_a_view, &self.virtual_view, &self.virtual_view),
                (1, &self.blur_pipeline, &self.bloom_b_view, &self.bloom_a_view, &self.bloom_a_view),
                (2, &self.blur_pipeline, &self.bloom_a_view, &self.bloom_b_view, &self.bloom_b_view),
                (3, &self.blur_pipeline, &self.bloom_b_view, &self.bloom_a_view, &self.bloom_a_view),
                (4, &self.blur_pipeline, &self.bloom_a_view, &self.bloom_b_view, &self.bloom_b_view),
                (5, &self.composite_pipeline, &self.ldr_view, &self.virtual_view, &self.bloom_a_view),
            ];
            for (slot, pipeline, dst, a, b) in steps {
                let bg = post_bg(slot, a, b);
                let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("r2d_post_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: dst,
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
                rp.set_pipeline(pipeline);
                rp.set_bind_group(0, &bg, &[]);
                rp.draw(0..3, 0..1);
            }
        }
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("r2d_blit_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.out_view,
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
            rp.set_pipeline(&self.blit_pipeline);
            rp.set_bind_group(0, if post.enabled { &self.blit_bg_post } else { &self.blit_bg }, &[]);
            rp.draw(0..6, 0..1);
        }
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.out_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.readback_row),
                    rows_per_image: Some(oh),
                },
            },
            wgpu::Extent3d {
                width: ow,
                height: oh,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(enc.finish()));

        let slice = self.readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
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
            let row_bytes = self.readback_row as usize;
            let w = ow as usize;
            for y in 0..oh as usize {
                let src_row = &data[y * row_bytes..y * row_bytes + w * 4];
                let dst_row = &mut self.pixels[y * w..(y + 1) * w];
                for x in 0..w {
                    let r = src_row[x * 4] as u32;
                    let g = src_row[x * 4 + 1] as u32;
                    let b = src_row[x * 4 + 2] as u32;
                    dst_row[x] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
                }
            }
        }
        self.readback.unmap();
        self.last_ms = t0.elapsed().as_secs_f32() * 1000.0;
        Ok(&self.pixels)
    }
}

fn make_tex_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    quad_buf: &wgpu::Buffer,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("r2d_tex_bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: quad_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn make_blit_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    blit_buf: &wgpu::Buffer,
    src_view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("r2d_blit_bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: blit_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(src_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_projection_and_conversions() {
        let cam = Camera2D::new([100.0, 50.0], 2.0);
        let vs = [640.0, 360.0];
        // Camera centre maps to the centre of the virtual screen.
        assert_eq!(cam.world_to_screen([100.0, 50.0], vs), [320.0, 180.0]);
        // One world unit = 2 pixels with zoom 2; y grows down.
        assert_eq!(cam.world_to_screen([110.0, 60.0], vs), [340.0, 200.0]);
        // Round-trip screen -> world.
        let w = cam.screen_to_world([123.0, 77.0], vs);
        let s = cam.world_to_screen(w, vs);
        assert!((s[0] - 123.0).abs() < 1e-3 && (s[1] - 77.0).abs() < 1e-3);
        // View rect: 640/2 = 320 wide, 360/2 = 180 tall around the centre.
        let r = cam.view_rect(vs);
        assert_eq!((r.x, r.y, r.w, r.h), (100.0 - 160.0, 50.0 - 90.0, 320.0, 180.0));
        // View-projection: camera centre -> NDC (0,0), +x -> +x, +y(down) -> -y.
        let m = cam.view_proj_cols(vs);
        let clip = |x: f32, y: f32| -> [f32; 2] {
            [m[0][0] * x + m[3][0], m[1][1] * y + m[3][1]]
        };
        let c = clip(100.0, 50.0);
        assert!(c[0].abs() < 1e-5 && c[1].abs() < 1e-5);
        let right = clip(100.0 + 160.0, 50.0);
        assert!((right[0] - 1.0).abs() < 1e-5, "right edge NDC x: {}", right[0]);
        let down = clip(100.0, 50.0 + 90.0);
        assert!((down[1] + 1.0).abs() < 1e-5, "bottom edge NDC y: {}", down[1]);
    }

    #[test]
    fn atlas_grid_regions_and_png_decode() {
        // Build a 4x2 grid of 16x16 red/green/blue/white tiles and encode it as PNG in memory.
        let mut rgba = Vec::new();
        for y in 0..32u32 {
            for x in 0..64u32 {
                let c: [u8; 4] = match ((x / 16) + (y / 16) * 4) % 4 {
                    0 => [255, 0, 0, 255],
                    1 => [0, 255, 0, 255],
                    2 => [0, 0, 255, 255],
                    _ => [255, 255, 255, 128],
                };
                rgba.extend_from_slice(&c);
            }
        }
        let img = image::RgbaImage::from_raw(64, 32, rgba).unwrap();
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let atlas = Atlas::from_grid_png(png.get_ref(), 16, 16).expect("decode atlas PNG");
        assert_eq!((atlas.cols, atlas.rows, atlas.tile_count()), (4, 2, 8));
        assert_eq!(atlas.texture.width, 64);
        assert_eq!(atlas.texture.rgba.len(), 64 * 32 * 4);
        // Pixel (4,4) is tile 0: red, opaque.
        let p = |x: usize, y: usize| -> [u8; 4] {
            let i = (y * 64 + x) * 4;
            [atlas.texture.rgba[i], atlas.texture.rgba[i + 1], atlas.texture.rgba[i + 2], atlas.texture.rgba[i + 3]]
        };
        assert_eq!(p(4, 4), [255, 0, 0, 255]);
        assert_eq!(p(52, 4), [255, 255, 255, 128]); // tile 3 (white, alpha 128)
        assert_eq!(p(20, 4), [0, 255, 0, 255]);
        assert_eq!(p(4, 20), [255, 0, 0, 255]); // tile 4 (row 1, col 0)
        // Region index 5 = column 1, row 1.
        let r5 = atlas.region(5).unwrap();
        assert_eq!((r5.x, r5.y, r5.w, r5.h), (16.0, 16.0, 16.0, 16.0));
        assert!(atlas.region(8).is_none());
        // Named regions.
        let mut atlas = atlas;
        atlas.add_region("hero", Region::new(0.0, 16.0, 16.0, 16.0));
        assert_eq!(atlas.named_region("hero"), Some(Region::new(0.0, 16.0, 16.0, 16.0)));
        assert!(atlas.named_region("missing").is_none());
        // Raw solid texture.
        let solid = Texture::solid(2, 3, [10, 20, 30, 255]);
        assert_eq!(solid.rgba.len(), 2 * 3 * 4);
    }

    #[test]
    fn tilemap_culling_and_parallax_layers() {
        let atlas = Atlas::from_grid(Texture::solid(64, 64, [255; 4]), 16, 16);
        let mut map = TileMap::new(20, 10);
        map.set(1, 1, 1);
        map.set(5, 2, 3);
        assert_eq!(map.get(1, 1), 1);
        assert_eq!(map.get(5, 2), 3);
        assert_eq!(map.get(99, 99), 0);
        let cam = Camera2D::new([0.0, 0.0], 1.0);
        let vs = [160.0, 160.0]; // view rect = [-80, 80] x [-80, 80]
        let mut dl = DrawList::new();
        // Tile (1,1) is at (16..32) and (5,2) at (80..96): the second is outside the right edge.
        let n = dl.push_tilemap(0, &atlas, &map, [16.0, 16.0], [0.0, 0.0], &cam, vs, [1.0, 1.0], [1.0; 4], 0.0);
        assert_eq!(n, 1, "only the tile inside the view must be emitted");
        assert_eq!(dl.quads[0].dst, Rect::new(16.0, 16.0, 16.0, 16.0));
        assert_eq!(dl.quads[0].uv, [0.25, 0.0, 0.5, 0.25], "tile 1 = atlas grid cell 1");
        // Movable camera reveals the second tile and hides the first.
        let cam2 = Camera2D::new([120.0, 40.0], 1.0); // view [40, 200] x [-40, 120]
        dl.clear();
        let n2 = dl.push_tilemap(0, &atlas, &map, [16.0, 16.0], [0.0, 0.0], &cam2, vs, [1.0, 1.0], [1.0; 4], 0.0);
        assert_eq!(n2, 1);
        assert_eq!(dl.quads[0].dst.x, 80.0);
        // Parallax 0.5: visible layer rect is centred at camera * 0.5 = (60, 20).
        let vis = layer_view_rect(&cam2, vs, [0.5, 0.5]);
        assert_eq!((vis.x, vis.y), (60.0 - 80.0, 20.0 - 80.0));
        // Parallax 0: screen-fixed layer sees the rect around the origin.
        let vis0 = layer_view_rect(&cam2, vs, [0.0, 0.0]);
        assert_eq!((vis0.x, vis0.y), (-80.0, -80.0));
        // Tile 0 (empty) is skipped.
        let empty = TileMap::new(20, 10);
        dl.clear();
        assert_eq!(dl.push_tilemap(0, &atlas, &empty, [16.0, 16.0], [0.0, 0.0], &cam, vs, [1.0, 1.0], [1.0; 4], 0.0), 0);
    }

    #[test]
    fn quads_sort_by_z_and_batch_by_texture() {
        let mut dl = DrawList::new();
        let a = [1.0, 1.0, 1.0, 1.0];
        dl.push_raw(0, [0.0, 0.0, 1.0, 1.0], Rect::new(0.0, 0.0, 10.0, 10.0), a, [1.0, 1.0], 2.0); // z=2 tex 0
        dl.push_raw(1, [0.0, 0.0, 1.0, 1.0], Rect::new(10.0, 0.0, 10.0, 10.0), a, [1.0, 1.0], 1.0); // z=1 tex 1
        dl.push_raw(0, [0.0, 0.0, 1.0, 1.0], Rect::new(20.0, 0.0, 10.0, 10.0), a, [1.0, 1.0], 1.0); // z=1 tex 0
        dl.push_raw(9, [0.0, 0.0, 1.0, 1.0], Rect::new(30.0, 0.0, 10.0, 10.0), a, [1.0, 1.0], 0.0); // unknown texture -> skipped
        let (verts, batches) = build_vertices(&dl.quads, 2);
        assert_eq!(verts.len(), 18, "3 valid quads x 6 vertices");
        // Order: (z=1, tex=0), (z=1, tex=1), (z=2, tex=0) -> 3 batches.
        assert_eq!(batches.len(), 3);
        assert_eq!((batches[0].tex, batches[0].start, batches[0].count), (0, 0, 6));
        assert_eq!((batches[1].tex, batches[1].start, batches[1].count), (1, 6, 6));
        assert_eq!((batches[2].tex, batches[2].start, batches[2].count), (0, 12, 6));
        // First quad is the z=1/tex=0 one at x=20, with correct corner order and UVs.
        assert_eq!(verts[0].pos, [20.0, 0.0]);
        assert_eq!(verts[1].pos, [30.0, 0.0]);
        assert_eq!(verts[2].pos, [30.0, 10.0]);
        assert_eq!(verts[2].uv, [1.0, 1.0]);
        assert_eq!(verts[4].uv, [1.0, 1.0]);
        assert_eq!(verts[5].uv, [0.0, 1.0]);
        // Same-z quads with the same texture batch together.
        let mut dl2 = DrawList::new();
        dl2.push_raw(0, [0.0; 4], Rect::new(0.0, 0.0, 1.0, 1.0), a, [1.0, 1.0], 0.0);
        dl2.push_raw(0, [0.0; 4], Rect::new(2.0, 0.0, 1.0, 1.0), a, [0.9, 0.9], 0.0);
        let (v2, b2) = build_vertices(&dl2.quads, 1);
        assert_eq!(v2.len(), 12);
        assert_eq!(b2.len(), 1);
        assert_eq!(b2[0].count, 12);
    }

    #[test]
    fn sprite_helpers_uv_mapping() {
        let texture = Texture::solid(32, 16, [255; 4]);
        let mut atlas = Atlas::from_grid(texture, 16, 16);
        atlas.add_region("half", Region::new(0.0, 0.0, 16.0, 8.0));
        let mut dl = DrawList::new();
        let c = [0.5, 0.25, 1.0, 0.75];
        let i = dl.push_atlas_tile(0, &atlas, 1, Rect::new(2.0, 3.0, 16.0, 16.0), c, [0.0, 0.0], 5.0).unwrap();
        let q = dl.quads[i];
        assert_eq!(q.uv, [0.5, 0.0, 1.0, 1.0], "tile 1 in a 2x1 atlas = right half");
        assert_eq!(q.color, c);
        assert_eq!(q.parallax, [0.0, 0.0]);
        assert_eq!(q.z, 5.0);
        assert!(dl.push_atlas_tile(0, &atlas, 9, Rect::new(0.0, 0.0, 1.0, 1.0), c, [1.0, 1.0], 0.0).is_none());
        let j = dl.push_atlas_region(0, &atlas, "half", Rect::new(0.0, 0.0, 8.0, 8.0), c, [1.0, 1.0], 1.0).unwrap();
        assert_eq!(dl.quads[j].uv, [0.0, 0.0, 0.5, 0.5]);
        assert!(dl.push_atlas_region(0, &atlas, "nope", Rect::new(0.0, 0.0, 1.0, 1.0), c, [1.0, 1.0], 1.0).is_none());
        let k = dl.push_texture(0, Rect::new(0.0, 0.0, 32.0, 16.0), [1.0; 4], [0.25, 0.25], -1.0);
        assert_eq!(dl.quads[k].uv, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(dl.len(), 3);
        dl.clear();
        assert!(dl.is_empty());
    }

    #[test]
    fn rotated_and_additive_quads() {
        let a = [1.0, 1.0, 1.0, 1.0];
        // Rotation by +90 deg around the centre of a 10x10 quad at (0,0):
        // TL(-5,-5)->(5,-5) i.e. (10,0), TR(5,-5)->(5,5) i.e. (10,10), BR->(0,10), BL->(0,0).
        let mut dl = DrawList::new();
        dl.push_raw_rot(0, [0.0, 0.0, 1.0, 1.0], Rect::new(0.0, 0.0, 10.0, 10.0), a, [1.0, 1.0], 0.0, std::f32::consts::FRAC_PI_2);
        let (verts, batches) = build_vertices(&dl.quads, 1);
        assert_eq!(batches.len(), 1);
        let close = |p: [f32; 2], q: [f32; 2]| (p[0] - q[0]).abs() < 1e-4 && (p[1] - q[1]).abs() < 1e-4;
        assert!(close(verts[0].pos, [10.0, 0.0]), "rotated TL: {:?}", verts[0].pos);
        assert!(close(verts[1].pos, [10.0, 10.0]), "rotated TR: {:?}", verts[1].pos);
        assert!(close(verts[2].pos, [0.0, 10.0]), "rotated BR: {:?}", verts[2].pos);
        assert!(close(verts[5].pos, [0.0, 0.0]), "rotated BL: {:?}", verts[5].pos);
        assert_eq!(verts[0].uv, [0.0, 0.0]);
        assert_eq!(verts[2].uv, [1.0, 1.0]);
        // Random rotation keeps the centre and the side lengths (rigid motion).
        let mut dlr = DrawList::new();
        dlr.push_raw_rot(0, [0.0; 4], Rect::new(5.0, 7.0, 20.0, 10.0), a, [0.0, 0.0], 1.0, 0.7);
        let (vr, _) = build_vertices(&dlr.quads, 1);
        let mid = |p: [f32; 2], q: [f32; 2]| [(p[0] + q[0]) * 0.5, (p[1] + q[1]) * 0.5];
        let c0 = mid(vr[0].pos, vr[2].pos);
        assert!(close(c0, [15.0, 12.0]), "centre preserved: {:?}", c0);
        let d = |p: [f32; 2], q: [f32; 2]| ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt();
        assert!((d(vr[0].pos, vr[1].pos) - 20.0).abs() < 1e-3);
        assert!((d(vr[1].pos, vr[2].pos) - 10.0).abs() < 1e-3);
        // Same z and texture, one alpha and one additive quad: two batches, alpha first, flags set.
        let mut dl2 = DrawList::new();
        dl2.push_raw(0, [0.0; 4], Rect::new(0.0, 0.0, 4.0, 4.0), a, [0.0, 0.0], 3.0);
        dl2.push_raw_add(0, [0.0; 4], Rect::new(4.0, 0.0, 4.0, 4.0), a, [0.0, 0.0], 3.0);
        dl2.push_raw_add(0, [0.0; 4], Rect::new(8.0, 0.0, 4.0, 4.0), a, [0.0, 0.0], 3.0);
        let (v2, b2) = build_vertices(&dl2.quads, 1);
        assert_eq!(v2.len(), 18);
        assert_eq!(b2.len(), 2, "additive quads must not share a batch with alpha quads");
        assert_eq!((b2[0].start, b2[0].count, b2[0].additive), (0, 6, false));
        assert_eq!((b2[1].start, b2[1].count, b2[1].additive), (6, 12, true));
        assert!(dl2.quads[1].additive && dl2.quads[1].rot == 0.0);
        assert!(!dl2.quads[0].additive && dl2.quads[0].rot == 0.0);
    }
    #[test]
    fn post_settings_and_aces_tonemap() {
        let d = PostSettings::default();
        assert!(!d.enabled && d.threshold == 0.75 && d.intensity == 0.9 && d.exposure == 1.0);
        assert!(PostSettings::bloom().enabled);
        // Config2D default keeps post disabled (legacy 8-bit path).
        let cfg = Config2D::default();
        assert!(!cfg.post.enabled);
        // Sanitising clamps ranges and replaces non-finite values with defaults.
        let bad = PostSettings { enabled: true, threshold: -3.0, intensity: f32::NAN, exposure: 100.0 };
        let ok = bad.sanitized();
        assert!(ok.enabled);
        assert_eq!(ok.threshold, 0.0);
        assert_eq!(ok.intensity, d.intensity);
        assert_eq!(ok.exposure, 8.0);
        let inf = PostSettings { enabled: false, threshold: f32::INFINITY, intensity: -1.0, exposure: 0.0 }.sanitized();
        assert_eq!((inf.threshold, inf.intensity, inf.exposure), (d.threshold, 0.0, 0.05));
        // ACES fit: monotonic, 0 -> 0, clamps to 1, non-finite -> 0.
        assert_eq!(aces_tonemap(0.0), 0.0);
        assert_eq!(aces_tonemap(-2.0), 0.0);
        assert_eq!(aces_tonemap(f32::NAN), 0.0);
        assert_eq!(aces_tonemap(100.0), 1.0);
        let mut prev = 0.0f32;
        for i in 1..200 {
            let v = aces_tonemap(i as f32 * 0.05);
            assert!(v >= prev, "aces must be monotonic at {}", i);
            prev = v;
        }
        // Mid grey 0.18 maps into a sensible display range, HDR 2.0 stays below 1.
        let m = aces_tonemap(0.18);
        assert!(m > 0.1 && m < 0.5, "aces(0.18) = {m}");
        assert!(aces_tonemap(2.0) > 0.8 && aces_tonemap(2.0) <= 1.0);
    }

    #[test]
    fn texture_from_rgba_validates_buffers() {
        let t = Texture::from_rgba(2, 2, vec![255; 16]).expect("2x2 rgba");
        assert_eq!((t.width, t.height), (2, 2));
        assert_eq!(t.rgba.len(), 16);
        assert!(Texture::from_rgba(2, 2, vec![0; 15]).is_err());
        assert!(Texture::from_rgba(0, 2, Vec::new()).is_err());
    }
}
