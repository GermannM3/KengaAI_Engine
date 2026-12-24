//! KengaAI Engine scene editor core.
//!
//! UI-agnostic building blocks for an in-engine scene editor:
//! - [`FlyCamera`] — free-fly editor camera using the renderer's pitch→yaw→roll
//!   convention so the camera node can be written straight into the scene;
//! - mouse picking ([`EditorState::pick`]) — ray vs mesh-local AABB of every
//!   instance (per-mesh bounds are cached; node world transforms are honoured);
//! - transform editing ([`Mode`] Move / Rotate / Scale) with snapping,
//!   duplicate, delete and an undo/redo stack of [`Op`]s;
//! - strict scene JSON save/load ([`save_scene`], [`load_scene`]) that never
//!   panics on malformed files and validates the node graph before applying.

use engine_core::{AnimationClip, Assets, Mat4, Node, Scene};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;

// ---------------------------------------------------------------------------
// Small vector / matrix helpers (row-major Mat4, same layout as engine_core)
// ---------------------------------------------------------------------------

type M4 = [[f32; 4]; 4];

fn v_add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn v_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn v_mul(a: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn v_dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn v_cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn v_len(a: [f32; 3]) -> f32 {
    v_dot(a, a).sqrt()
}
fn v_norm(a: [f32; 3]) -> [f32; 3] {
    let l = v_len(a).max(1e-8);
    [a[0] / l, a[1] / l, a[2] / l]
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

/// Direction rotated by [pitch, yaw, roll] (matches `renderer_gpu::apply_rot`).
pub fn apply_rot(r: [f32; 3], v: [f32; 3]) -> [f32; 3] {
    let v = rot_x(r[0], v);
    let v = rot_y(r[1], v);
    rot_z(r[2], v)
}

/// General 4x4 inverse (row-major) via Gauss-Jordan in f64; identity if singular.
pub fn mat_inverse(m: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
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

fn m4_mul(a: M4, b: M4) -> M4 {
    let mut r = [[0.0f32; 4]; 4];
    for (i, row) in r.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j] + a[i][3] * b[3][j];
        }
    }
    r
}

fn m4_point(m: &M4, p: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2] + m[0][3],
        m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2] + m[1][3],
        m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2] + m[2][3],
    ]
}

fn m4_dir(m: &M4, v: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

// ---------------------------------------------------------------------------
// Camera
// ---------------------------------------------------------------------------

/// Free-fly editor camera (position + pitch/yaw, same convention as the game).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlyCamera {
    pub pos: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    /// Base speed in metres per second (Shift multiplies by `FAST_MULT`).
    pub speed: f32,
}

impl Default for FlyCamera {
    fn default() -> Self {
        Self {
            pos: [0.0, 8.0, 14.0],
            yaw: 0.0,
            pitch: -0.15,
            speed: 12.0,
        }
    }
}

impl FlyCamera {
    pub const FAST_MULT: f32 = 3.0;

    /// Build a fly camera from an existing camera node transform [pitch, yaw, roll].
    pub fn from_camera(t: [f32; 3], r: [f32; 3]) -> Self {
        Self {
            pos: t,
            yaw: r[1],
            pitch: r[0].clamp(-1.45, 1.45),
            speed: 12.0,
        }
    }

    pub fn rotation(&self) -> [f32; 3] {
        [self.pitch, self.yaw, 0.0]
    }

    pub fn forward(&self) -> [f32; 3] {
        apply_rot(self.rotation(), [0.0, 0.0, -1.0])
    }

    /// Horizontal right vector (world +Y up).
    pub fn right(&self) -> [f32; 3] {
        let (sy, cy) = self.yaw.sin_cos();
        [cy, 0.0, -sy]
    }

    /// Mouse/stick look: `dx` right, `dy` down (pixels-like units), `sens` rad/unit.
    pub fn look(&mut self, dx: f32, dy: f32, sens: f32) {
        self.yaw -= dx * sens;
        self.pitch = (self.pitch - dy * sens).clamp(-1.45, 1.45);
    }

    /// Move: `fwd`/`strafe`/`up` in -1..1, `fast` = Shift boost.
    pub fn advance(&mut self, fwd: f32, strafe: f32, up: f32, fast: bool, dt: f32) {
        let f = self.forward();
        let r = self.right();
        let mut d = v_add(v_add(v_mul(f, fwd), v_mul(r, strafe)), [0.0, up, 0.0]);
        let len = v_len(d);
        if len > 1.0 {
            d = v_mul(d, 1.0 / len);
        }
        let k = self.speed * if fast { Self::FAST_MULT } else { 1.0 } * dt;
        self.pos = v_add(self.pos, v_mul(d, k));
    }

    /// Write the camera into the scene node named `camera` (if present).
    pub fn sync_to_scene(&self, scene: &mut Scene) {
        if let Some(ci) = scene.find("camera") {
            let n = &mut scene.nodes[ci];
            n.t = self.pos;
            n.r = self.rotation();
        }
    }
}

// ---------------------------------------------------------------------------
// Editing primitives
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Move,
    Rotate,
    Scale,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Move => "Move",
            Mode::Rotate => "Rotate",
            Mode::Scale => "Scale",
        }
    }
}

/// Snap steps: metres for Move, degrees for Rotate, relative units for Scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    pub mov: f32,
    pub rot_deg: f32,
    pub scale: f32,
}

impl Default for Snap {
    fn default() -> Self {
        Self {
            mov: 0.5,
            rot_deg: 15.0,
            scale: 0.1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub t: [f32; 3],
    pub r: [f32; 3],
    pub s: [f32; 3],
}

impl Transform {
    pub fn of(node: &Node) -> Self {
        Self {
            t: node.t,
            r: node.r,
            s: node.s,
        }
    }
    pub fn apply_to(self, node: &mut Node) {
        node.t = self.t;
        node.r = self.r;
        node.s = self.s;
    }
    pub fn approx_eq(&self, o: &Self) -> bool {
        let close = |a: [f32; 3], b: [f32; 3]| {
            (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5 && (a[2] - b[2]).abs() < 1e-5
        };
        close(self.t, o.t) && close(self.r, o.r) && close(self.s, o.s)
    }
}

/// Undoable edit operation.
#[derive(Clone)]
pub enum Op {
    Transform {
        node: usize,
        before: Transform,
        after: Transform,
    },
    /// Node was appended at the end of `scene.nodes`.
    Add { node: Node },
    /// Node at `index` was removed (stored for undo).
    Remove { index: usize, node: Node },
}

impl Op {
    pub fn is_noop(&self) -> bool {
        matches!(self, Op::Transform { before, after, .. } if before.approx_eq(after))
    }

    fn apply(&self, scene: &mut Scene) {
        match self {
            Op::Transform { node, after, .. } => {
                if let Some(n) = scene.nodes.get_mut(*node) {
                    after.apply_to(n);
                }
            }
            Op::Add { node } => {
                scene.nodes.push(node.clone());
                scene.rebuild_indices();
            }
            Op::Remove { index, .. } => {
                if *index < scene.nodes.len() {
                    scene.nodes.remove(*index);
                    scene.rebuild_indices();
                }
            }
        }
    }

    fn revert(&self, scene: &mut Scene) {
        match self {
            Op::Transform { node, before, .. } => {
                if let Some(n) = scene.nodes.get_mut(*node) {
                    before.apply_to(n);
                }
            }
            Op::Add { node } => {
                if let Some(pos) = scene.nodes.iter().rposition(|n| n.id == node.id) {
                    scene.nodes.remove(pos);
                    scene.rebuild_indices();
                }
            }
            Op::Remove { index, node } => {
                let at = (*index).min(scene.nodes.len());
                scene.nodes.insert(at, node.clone());
                scene.rebuild_indices();
            }
        }
    }
}

/// Apply an axis delta to a base transform according to the mode.
/// `axis`: 0 = X (yaw/pitch), 1 = Y, 2 = Z (roll for rotation; Z for scale).
pub fn apply_delta(base: &Transform, mode: Mode, axis: usize, delta: f32) -> Transform {
    let axis = axis.min(2);
    let mut out = *base;
    match mode {
        Mode::Move => out.t[axis] += delta,
        Mode::Rotate => {
            // Arrows left/right rotate around world Y (yaw), up/down around X (pitch),
            // Space/Ctrl around Z (roll) — see `axis_for_key` in the host UI.
            out.r[axis] += delta;
        }
        Mode::Scale => {
            out.s[axis] = (out.s[axis] + delta).max(0.05);
        }
    }
    out
}

/// One snapped step for `(mode, axis, dir)` where dir is +1 or -1.
pub fn snapped_step(base: &Transform, mode: Mode, axis: usize, dir: f32, snap: &Snap) -> Transform {
    let d = match mode {
        Mode::Move => snap.mov,
        Mode::Rotate => snap.rot_deg.to_radians(),
        Mode::Scale => snap.scale,
    };
    apply_delta(base, mode, axis, dir.signum() * d)
}

// ---------------------------------------------------------------------------
// Picking
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct Aabb {
    min: [f32; 3],
    max: [f32; 3],
}

impl Aabb {
    fn center(&self) -> [f32; 3] {
        [
            (self.min[0] + self.max[0]) * 0.5,
            (self.min[1] + self.max[1]) * 0.5,
            (self.min[2] + self.max[2]) * 0.5,
        ]
    }
}

/// Ray in world space.
#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub origin: [f32; 3],
    pub dir: [f32; 3],
}

/// Build a picking ray from the camera state and a cursor position in pixels
/// (`mouse` and `viewport` in the same units, origin top-left).
pub fn screen_ray(
    eye: [f32; 3],
    rot: [f32; 3],
    fov_y_deg: f32,
    viewport: [f32; 2],
    mouse: [f32; 2],
) -> Ray {
    let fwd = apply_rot(rot, [0.0, 0.0, -1.0]);
    let up = apply_rot(rot, [0.0, 1.0, 0.0]);
    let right = v_norm(v_cross(fwd, up));
    let aspect = viewport[0] / viewport[1].max(1.0);
    let tan = (fov_y_deg.to_radians() * 0.5).tan();
    let nx = (mouse[0] / viewport[0].max(1.0)) * 2.0 - 1.0;
    let ny = 1.0 - (mouse[1] / viewport[1].max(1.0)) * 2.0;
    let dir = v_norm(v_add(
        v_add(fwd, v_mul(right, nx * tan * aspect)),
        v_mul(up, ny * tan),
    ));
    Ray { origin: eye, dir }
}

/// Slab test of `ray` (in the box's local space) against `aabb`.
/// Returns the nearest non-negative hit distance, or None.
fn ray_aabb(ray: &Ray, aabb: &Aabb) -> Option<f32> {
    let mut tmin = 0.0f32;
    let mut tmax = f32::INFINITY;
    for a in 0..3 {
        let o = ray.origin[a];
        let d = ray.dir[a];
        let lo = aabb.min[a];
        let hi = aabb.max[a];
        if d.abs() < 1e-8 {
            if o < lo || o > hi {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t1 = (lo - o) * inv;
            let mut t2 = (hi - o) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    if tmax < 0.0 {
        None
    } else {
        Some(tmin)
    }
}

// ---------------------------------------------------------------------------
// Editor state
// ---------------------------------------------------------------------------

/// Core editor state: selection, mode, snapping, history and mesh bound cache.
pub struct EditorState {
    pub mode: Mode,
    pub snap_on: bool,
    pub snap: Snap,
    pub selected: Option<usize>,
    /// True when the scene changed since the last save/load.
    pub dirty: bool,
    undo: Vec<Op>,
    redo: Vec<Op>,
    bounds: HashMap<String, Aabb>,
}

impl Default for EditorState {
    fn default() -> Self {
        Self::new()
    }
}

impl EditorState {
    pub fn new() -> Self {
        Self {
            mode: Mode::Move,
            snap_on: true,
            snap: Snap::default(),
            selected: None,
            dirty: false,
            undo: Vec::new(),
            redo: Vec::new(),
            bounds: HashMap::new(),
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    pub fn select(&mut self, idx: Option<usize>) {
        self.selected = idx;
    }

    /// Apply a transform to the selected node without recording history (live preview).
    pub fn preview_selected(&self, scene: &mut Scene, tr: Transform) -> bool {
        let Some(i) = self.selected else { return false };
        let Some(n) = scene.nodes.get_mut(i) else { return false };
        tr.apply_to(n);
        true
    }

    /// Record a finished edit: compare `before` with the node's current transform.
    pub fn commit_selected(&mut self, scene: &Scene, before: Transform) -> bool {
        let Some(i) = self.selected else { return false };
        let Some(n) = scene.nodes.get(i) else { return false };
        let after = Transform::of(n);
        if before.approx_eq(&after) {
            return false;
        }
        self.push_op(Op::Transform {
            node: i,
            before,
            after,
        });
        true
    }

    /// Apply one snapped step to the selected node and push it to history.
    pub fn snap_step_selected(&mut self, scene: &mut Scene, mode: Mode, axis: usize, dir: f32) -> bool {
        let Some(i) = self.selected else { return false };
        let Some(n) = scene.nodes.get(i) else { return false };
        let before = Transform::of(n);
        let after = snapped_step(&before, mode, axis, dir, &self.snap);
        if before.approx_eq(&after) {
            return false;
        }
        if let Some(n) = scene.nodes.get_mut(i) {
            after.apply_to(n);
        }
        self.push_op(Op::Transform {
            node: i,
            before,
            after,
        });
        true
    }

    pub fn push_op(&mut self, op: Op) {
        if op.is_noop() {
            return;
        }
        self.undo.push(op);
        self.redo.clear();
        self.dirty = true;
    }

    /// Undo one operation; returns the affected node index (for selection/status).
    pub fn undo(&mut self, scene: &mut Scene) -> Option<usize> {
        let op = self.undo.pop()?;
        op.revert(scene);
        let node = match &op {
            Op::Transform { node, .. } => Some(*node),
            Op::Add { .. } => None,
            Op::Remove { index, .. } => Some((*index).min(scene.nodes.len().saturating_sub(1))),
        };
        self.redo.push(op);
        self.dirty = true;
        if let Some(n) = node {
            self.selected = Some(n);
        } else {
            self.selected = None;
        }
        node
    }

    /// Redo one undone operation; returns the affected node index.
    pub fn redo(&mut self, scene: &mut Scene) -> Option<usize> {
        let op = self.redo.pop()?;
        op.apply(scene);
        let node = match &op {
            Op::Transform { node, .. } => Some(*node),
            Op::Add { .. } => scene.nodes.len().checked_sub(1),
            Op::Remove { .. } => None,
        };
        self.undo.push(op);
        self.dirty = true;
        self.selected = node;
        node
    }

    /// Duplicate the selected node (new unique id, offset by 0.75 m on X/Z).
    pub fn duplicate_selected(&mut self, scene: &mut Scene) -> Option<usize> {
        let i = self.selected?;
        let src = scene.nodes.get(i)?.clone();
        let mut id = format!("{}_copy", src.id);
        let mut k = 2usize;
        while scene.nodes.iter().any(|n| n.id == id) {
            id = format!("{}_copy{}", src.id, k);
            k += 1;
        }
        let mut node = src;
        node.id = id;
        node.name = format!("{} copy", node.name);
        node.t = [node.t[0] + 0.75, node.t[1], node.t[2] + 0.75];
        // Skinned duplicates would share the palette of the source; detach them.
        node.skin = None;
        let new_idx = scene.nodes.len();
        scene.nodes.push(node.clone());
        scene.rebuild_indices();
        self.push_op(Op::Add { node });
        self.selected = Some(new_idx);
        Some(new_idx)
    }

    /// Delete the selected node (refuses nodes that have children or the root).
    pub fn delete_selected(&mut self, scene: &mut Scene) -> bool {
        let Some(i) = self.selected else { return false };
        let Some(n) = scene.nodes.get(i) else { return false };
        if n.id == "root" || n.id == "camera" || n.id == "light" {
            return false;
        }
        let id = n.id.clone();
        if scene.nodes.iter().any(|c| c.parent.as_deref() == Some(id.as_str())) {
            return false;
        }
        let node = scene.nodes.remove(i);
        scene.rebuild_indices();
        self.push_op(Op::Remove { index: i, node });
        self.selected = None;
        true
    }

    fn mesh_aabb(&mut self, assets: &Assets, mesh_name: &str) -> Option<Aabb> {
        if let Some(b) = self.bounds.get(mesh_name) {
            return Some(*b);
        }
        let mesh = assets.meshes.get(mesh_name)?;
        if mesh.positions.is_empty() {
            return None;
        }
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for p in &mesh.positions {
            for a in 0..3 {
                min[a] = min[a].min(p[a]);
                max[a] = max[a].max(p[a]);
            }
        }
        // Slight inflation so thin planar meshes can still be clicked.
        let pad = 0.02f32;
        let b = Aabb {
            min: [min[0] - pad, min[1] - pad, min[2] - pad],
            max: [max[0] + pad, max[1] + pad, max[2] + pad],
        };
        self.bounds.insert(mesh_name.to_string(), b);
        Some(b)
    }

    /// Nearest pickable instance along the ray (mesh-local AABB per node).
    pub fn pick_ray(&mut self, scene: &Scene, assets: &Assets, ray: &Ray) -> Option<usize> {
        let wm = scene.world_matrices();
        let mut best: Option<(usize, f32)> = None;
        for (i, n) in scene.nodes.iter().enumerate() {
            let Some(mesh_name) = n.mesh_name() else { continue };
            if n.s[0].abs() < 1e-6 || n.s[1].abs() < 1e-6 || n.s[2].abs() < 1e-6 {
                continue;
            }
            let Some(aabb) = self.mesh_aabb(assets, mesh_name) else { continue };
            let Some(world) = wm.get(i).copied() else { continue };
            let inv = mat_inverse(world.m);
            let lo = m4_point(&inv, ray.origin);
            let ld = m4_dir(&inv, ray.dir);
            let local_ray = Ray { origin: lo, dir: ld };
            if let Some(t) = ray_aabb(&local_ray, &aabb) {
                if t >= 0.0 && best.map_or(true, |b| t < b.1) {
                    best = Some((i, t));
                }
            }
        }
        best.map(|b| b.0)
    }

    /// Pick using camera + cursor in viewport pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn pick(
        &mut self,
        scene: &Scene,
        assets: &Assets,
        eye: [f32; 3],
        rot: [f32; 3],
        fov_y_deg: f32,
        viewport: [f32; 2],
        mouse: [f32; 2],
    ) -> Option<usize> {
        let ray = screen_ray(eye, rot, fov_y_deg, viewport, mouse);
        let hit = self.pick_ray(scene, assets, &ray);
        self.selected = hit;
        hit
    }

    /// World-space centre and approximate radius of a node's local mesh bounds
    /// (used by the host UI to draw the selection marker).
    pub fn world_center(&mut self, scene: &Scene, assets: &Assets, idx: usize) -> Option<[f32; 3]> {
        let n = scene.nodes.get(idx)?;
        let mesh_name = n.mesh_name()?;
        let aabb = self.mesh_aabb(assets, mesh_name)?;
        let wm = scene.world_matrices();
        let world = wm.get(idx).copied()?;
        Some(m4_point(&world.m, aabb.center()))
    }
}

// ---------------------------------------------------------------------------
// Scene JSON save / load (strict, no panics)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct SceneDoc {
    nodes: Vec<Node>,
    #[serde(default)]
    animations: Vec<AnimationClip>,
}

/// Parse scene JSON (`{ "nodes": [...], "animations": [...] }` or a bare node array).
pub fn parse_scene_json(data: &str) -> Result<(Vec<Node>, Vec<AnimationClip>), String> {
    if let Ok(nodes) = serde_json::from_str::<Vec<Node>>(data) {
        return Ok((nodes, Vec::new()));
    }
    let doc: SceneDoc = serde_json::from_str(data).map_err(|e| format!("JSON сцены: {e}"))?;
    Ok((doc.nodes, doc.animations))
}

/// Validate a node list before it replaces a scene. Real game scenes contain
/// repeated node ids inside different prop groups (e.g. `street_lamp`), so
/// duplicate ids are tolerated (the scene builder produces them too); empty
/// ids, missing parents, self-parenting and cycles are rejected.
pub fn validate_nodes(nodes: Vec<Node>) -> Result<Scene, String> {
    if nodes.is_empty() {
        return Err("сцена пуста: нет ни одного узла".to_string());
    }
    let scene = Scene::from_nodes(nodes);
    let issues: Vec<String> = scene
        .validate()
        .into_iter()
        .filter(|s| !s.starts_with("duplicate node id") && !s.starts_with("node index size mismatch"))
        .collect();
    if !issues.is_empty() {
        return Err(format!("сцена не прошла проверку: {}", issues.join("; ")));
    }
    Ok(scene)
}

/// Save the scene to JSON. Returns the number of nodes written.
pub fn save_scene(scene: &Scene, path: impl AsRef<Path>) -> Result<usize, String> {
    let txt = scene.to_json_string().map_err(|e| format!("сериализация сцены: {e}"))?;
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, txt).map_err(|e| format!("запись {}: {e}", path.display()))?;
    Ok(scene.nodes.len())
}

/// Load scene JSON into an existing scene (replaces nodes/animations, rebuilds indices).
/// On error the scene is left untouched. Returns the number of nodes loaded.
pub fn load_scene(scene: &mut Scene, path: impl AsRef<Path>) -> Result<usize, String> {
    let path = path.as_ref();
    let txt = std::fs::read_to_string(path).map_err(|e| format!("чтение {}: {e}", path.display()))?;
    let (nodes, animations) = parse_scene_json(&txt)?;
    let loaded = validate_nodes(nodes)?;
    let count = loaded.nodes.len();
    scene.nodes = loaded.nodes;
    scene.animations = loaded.animations;
    for a in animations {
        scene.animations.insert(a.name.clone(), a);
    }
    scene.rebuild_indices();
    Ok(count)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use engine_core::Mesh;

    fn cube_assets() -> Assets {
        let mut a = Assets::default();
        a.meshes.insert(
            "cube".to_string(),
            Mesh {
                positions: vec![
                    [-0.5, -0.5, -0.5],
                    [0.5, -0.5, -0.5],
                    [0.5, 0.5, -0.5],
                    [-0.5, 0.5, -0.5],
                    [-0.5, -0.5, 0.5],
                    [0.5, -0.5, 0.5],
                    [0.5, 0.5, 0.5],
                    [-0.5, 0.5, 0.5],
                ],
                indices: vec![[0, 2, 1], [0, 3, 2]],
                normals: vec![[0.0, 1.0, 0.0]; 8],
                uvs: vec![[0.0, 0.0]; 8],
                joints: Vec::new(),
                weights: Vec::new(),
            },
        );
        a
    }

    fn node(id: &str, mesh: Option<&str>, t: [f32; 3]) -> Node {
        Node {
            id: id.to_string(),
            name: id.to_string(),
            parent: None,
            t,
            r: [0.0; 3],
            s: [1.0; 3],
            mesh: mesh.map(|m| m.to_string()),
            mesh_ref: None,
            skin: None,
        }
    }

    fn scene_with_cubes() -> Scene {
        Scene::from_nodes(vec![
            node("camera", None, [0.0, 0.0, 10.0]),
            node("near", Some("cube"), [0.0, 0.0, 3.0]),
            node("far", Some("cube"), [0.0, 0.0, -4.0]),
        ])
    }

    #[test]
    fn snap_steps_and_undo_redo() {
        let mut scene = scene_with_cubes();
        let mut ed = EditorState::new();
        ed.selected = Some(1);
        // Move +X by one snap step (0.5 m).
        assert!(ed.snap_step_selected(&mut scene, Mode::Move, 0, 1.0));
        assert!((scene.nodes[1].t[0] - 0.5).abs() < 1e-5);
        assert_eq!(ed.undo_len(), 1);
        // Rotate +15 degrees around Y.
        assert!(ed.snap_step_selected(&mut scene, Mode::Rotate, 1, 1.0));
        assert!((scene.nodes[1].r[1] - 15f32.to_radians()).abs() < 1e-4);
        // Scale step.
        assert!(ed.snap_step_selected(&mut scene, Mode::Scale, 1, -1.0));
        assert!((scene.nodes[1].s[1] - 0.9).abs() < 1e-5);
        // Undo all three, then redo two.
        assert_eq!(ed.undo(&mut scene), Some(1));
        assert!((scene.nodes[1].s[1] - 1.0).abs() < 1e-5);
        assert_eq!(ed.undo(&mut scene), Some(1));
        assert!((scene.nodes[1].r[1]).abs() < 1e-6);
        assert_eq!(ed.redo(&mut scene), Some(1));
        assert!((scene.nodes[1].r[1] - 15f32.to_radians()).abs() < 1e-4);
        assert_eq!(ed.undo(&mut scene), Some(1));
        assert_eq!(ed.undo(&mut scene), Some(1));
        assert!((scene.nodes[1].t[0]).abs() < 1e-6);
        assert!(!ed.can_undo());
        assert!(ed.can_redo());
    }

    #[test]
    fn duplicate_and_delete_with_history() {
        let mut scene = scene_with_cubes();
        let mut ed = EditorState::new();
        ed.selected = Some(1);
        let dup = ed.duplicate_selected(&mut scene).expect("duplicate");
        assert_eq!(dup, 3);
        assert_eq!(scene.nodes.len(), 4);
        let ids: Vec<&str> = scene.nodes.iter().map(|n| n.id.as_str()).collect();
        let unique: std::collections::HashSet<&str> = ids.iter().copied().collect();
        assert_eq!(unique.len(), ids.len(), "duplicate ids after duplicate: {:?}", ids);
        assert!((scene.nodes[dup].t[0] - 0.75).abs() < 1e-5);
        assert!(scene.validate().is_empty());
        // Undo the duplicate -> 3 nodes, selection cleared.
        assert_eq!(ed.undo(&mut scene), None);
        assert_eq!(scene.nodes.len(), 3);
        // Delete the "near" cube -> 2 nodes; undo restores it at the same index.
        ed.selected = Some(1);
        assert!(ed.delete_selected(&mut scene));
        assert_eq!(scene.nodes.len(), 2);
        assert_eq!(scene.nodes[1].id, "far");
        assert_eq!(ed.undo(&mut scene), Some(1));
        assert_eq!(scene.nodes.len(), 3);
        assert_eq!(scene.nodes[1].id, "near");
        // root/camera/light cannot be deleted.
        ed.selected = Some(0);
        assert!(!ed.delete_selected(&mut scene));
        assert_eq!(scene.nodes.len(), 3);
    }

    #[test]
    fn pick_nearest_node_along_ray() {
        let scene = scene_with_cubes();
        let assets = cube_assets();
        let mut ed = EditorState::new();
        // Camera at (0,0,10) looking down -Z: cursor at screen centre.
        let hit = ed.pick(&scene, &assets, [0.0, 0.0, 10.0], [0.0, 0.0, 0.0], 60.0, [1280.0, 720.0], [640.0, 360.0]);
        assert_eq!(hit, Some(1), "nearest cube must be picked first");
        // Cursor far left: nothing there.
        let miss = ed.pick(&scene, &assets, [0.0, 0.0, 10.0], [0.0, 0.0, 0.0], 60.0, [1280.0, 720.0], [10.0, 360.0]);
        assert_eq!(miss, None);
        // Removing the near cube exposes the far one.
        let hit2 = {
            let mut s2 = scene.clone();
            s2.nodes.remove(1);
            s2.rebuild_indices();
            ed.pick(&s2, &assets, [0.0, 0.0, 10.0], [0.0, 0.0, 0.0], 60.0, [1280.0, 720.0], [640.0, 360.0])
        };
        assert_eq!(hit2, Some(1));
    }

    #[test]
    fn scene_json_roundtrip_and_bad_files() {
        let mut scene = scene_with_cubes();
        scene.nodes[1].t = [1.5, 2.0, -3.5];
        let dir = std::env::temp_dir().join("kenga_scene_editor_test");
        let path = dir.join("scene.json");
        let n = save_scene(&scene, &path).expect("save");
        assert_eq!(n, 3);
        let mut scene2 = scene_with_cubes();
        let loaded = load_scene(&mut scene2, &path).expect("load");
        assert_eq!(loaded, 3);
        assert_eq!(scene2.nodes[1].t, [1.5, 2.0, -3.5]);
        assert_eq!(scene2.nodes[1].id, "near");
        // Bad JSON is rejected without touching the scene.
        let bad = dir.join("bad.json");
        std::fs::write(&bad, "{ not json").unwrap();
        let before = scene2.nodes.len();
        assert!(load_scene(&mut scene2, &bad).is_err());
        assert_eq!(scene2.nodes.len(), before);
        // A dangling parent reference fails validation.
        let dup = dir.join("orphan.json");
        let mut orphan = node("orphan", None, [0.0; 3]);
        orphan.parent = Some("ghost".to_string());
        let nodes = vec![node("a", None, [0.0; 3]), orphan];
        std::fs::write(&dup, serde_json::to_string(&nodes).unwrap()).unwrap();
        assert!(load_scene(&mut scene2, &dup).is_err());
        // Repeated ids inside prop groups are legitimate for game scenes.
        let repeated = dir.join("repeated.json");
        let nodes = vec![node("a", None, [0.0; 3]), node("a", None, [1.0, 0.0, 0.0])];
        std::fs::write(&repeated, serde_json::to_string(&nodes).unwrap()).unwrap();
        assert!(load_scene(&mut scene2, &repeated).is_ok());
        assert_eq!(scene2.nodes.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fly_camera_moves_along_view() {
        let mut cam = FlyCamera::default();
        cam.pos = [0.0, 0.0, 0.0];
        cam.yaw = 0.0;
        cam.pitch = 0.0;
        cam.advance(1.0, 0.0, 0.0, false, 1.0);
        assert!((cam.pos[2] + cam.speed).abs() < 1e-4, "forward must move towards -Z: {:?}", cam.pos);
        cam.advance(0.0, 1.0, 0.0, false, 1.0);
        assert!((cam.pos[0] - cam.speed).abs() < 1e-4, "strafe right must move +X: {:?}", cam.pos);
        cam.look(100.0, 0.0, 0.002);
        assert!(cam.yaw < 0.0, "mouse right must turn view right (yaw decreases): {}", cam.yaw);
        let r = cam.rotation();
        assert_eq!(r, [cam.pitch, cam.yaw, 0.0]);
        // sync_to_scene writes the camera node.
        let mut scene = scene_with_cubes();
        cam.sync_to_scene(&mut scene);
        assert_eq!(scene.nodes[0].t, cam.pos);
        assert_eq!(scene.nodes[0].r, cam.rotation());
    }
}
