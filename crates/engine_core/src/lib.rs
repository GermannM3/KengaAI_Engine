use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::ops::Mul;

#[derive(Deserialize, Serialize, Clone)]
pub struct Node {
    pub id: String,
    pub name: String,
    pub parent: Option<String>,
    pub t: [f32; 3],
    pub r: [f32; 3],
    pub s: [f32; 3],
    pub mesh: Option<String>,
    #[serde(default)]
    pub mesh_ref: Option<AssetRef>,
    /// Skinned mesh binding: index into `Scene::skin_palettes` / `skin_roots` (not serialized).
    #[serde(skip)]
    pub skin: Option<u32>,
}

impl Node {
    pub fn mesh_name(&self) -> Option<&str> {
        if let Some(mesh_ref) = self.mesh_ref.as_ref() {
            return Some(mesh_ref.name.as_str());
        }
        self.mesh.as_deref()
    }
}

#[derive(Deserialize, Serialize, Clone)]
pub struct AnimationClip {
    pub name: String,
    #[serde(default)]
    pub length: f32,
    #[serde(default)]
    pub looping: bool,
    #[serde(default)]
    pub tracks: Vec<AnimationTrack>,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct AnimationTrack {
    #[serde(rename = "node")]
    pub node_id: String,
    pub path: AnimPath,
    #[serde(default)]
    pub mode: BlendMode,
    #[serde(default)]
    pub keys: Vec<KeyframeVec3>,
}

#[derive(Deserialize, Serialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum AnimPath {
    T,
    R,
    S,
}

#[derive(Deserialize, Serialize, Clone, Copy, Default)]
#[serde(rename_all = "lowercase")]
pub enum BlendMode {
    #[default]
    Set,
    Add,
}

#[derive(Deserialize, Serialize, Clone, Copy)]
pub struct KeyframeVec3 {
    pub t: f32,
    pub v: [f32; 3],
}

#[derive(Clone)]
pub struct Scene {
    pub nodes: Vec<Node>,
    pub animations: HashMap<String, AnimationClip>,
    /// Root node index for each skinned character on this scene.
    pub skin_roots: Vec<usize>,
    /// Joint skin matrices (model-space pose * inverse bind) per skin, updated by the game.
    pub skin_palettes: Vec<Vec<Mat4>>,
    node_index: HashMap<String, usize>,
    parent_indices: Vec<Option<usize>>,
}

#[derive(Deserialize, Serialize)]
struct SceneFile {
    nodes: Vec<Node>,
    #[serde(default)]
    animations: Vec<AnimationClip>,
}

impl Scene {
    /// Build a scene from a prepared node list (extension used by NEPTUNE).
    pub fn from_nodes(nodes: Vec<Node>) -> Self {
        let mut scene = Self {
            nodes,
            animations: HashMap::new(),
            node_index: HashMap::new(),
            parent_indices: Vec::new(),
            skin_roots: Vec::new(),
            skin_palettes: Vec::new(),
        };
        scene.rebuild_indices();
        scene
    }

    pub fn to_json_string(&self) -> Result<String, serde_json::Error> {
        let mut animations: Vec<AnimationClip> = self.animations.values().cloned().collect();
        animations.sort_by(|a, b| a.name.cmp(&b.name));
        let file = SceneFile {
            nodes: self.nodes.clone(),
            animations,
        };
        serde_json::to_string_pretty(&file)
    }

    pub fn save_json(&self, path: impl AsRef<std::path::Path>) -> Result<(), std::io::Error> {
        let data = self.to_json_string()
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        std::fs::write(path, data)
    }

    pub fn load_json_str(data: &str) -> Self {
        if let Ok(nodes) = serde_json::from_str::<Vec<Node>>(data) {
            let mut scene = Self {
                nodes,
                animations: HashMap::new(),
                node_index: HashMap::new(),
                parent_indices: Vec::new(),
                skin_roots: Vec::new(),
                skin_palettes: Vec::new(),
            };
            scene.rebuild_indices();
            return scene;
        }

        let mut file: SceneFile = serde_json::from_str(data).expect("parse scene");
        let mut animations = HashMap::new();
        for mut clip in file.animations.drain(..) {
            normalize_clip(&mut clip);
            animations.insert(clip.name.clone(), clip);
        }

        let mut scene = Self {
            nodes: file.nodes,
            animations,
            node_index: HashMap::new(),
            parent_indices: Vec::new(),
            skin_roots: Vec::new(),
            skin_palettes: Vec::new(),
        };
        scene.rebuild_indices();
        scene
    }

    pub fn rebuild_indices(&mut self) {
        self.node_index.clear();
        self.node_index.reserve(self.nodes.len());
        for (i, n) in self.nodes.iter().enumerate() {
            self.node_index.insert(n.id.clone(), i);
        }

        self.parent_indices.clear();
        self.parent_indices.resize(self.nodes.len(), None);
        for (i, n) in self.nodes.iter().enumerate() {
            let Some(parent_id) = n.parent.as_ref() else {
                continue;
            };
            let Some(&pi) = self.node_index.get(parent_id.as_str()) else {
                continue;
            };
            self.parent_indices[i] = Some(pi);
        }
    }

    pub fn validate(&self) -> Vec<String> {
        let mut issues = Vec::new();
        if self.node_index.len() != self.nodes.len() {
            issues.push("node index size mismatch".to_string());
        }

        let mut id_counts: HashMap<String, usize> = HashMap::new();
        for node in &self.nodes {
            let id = node.id.trim();
            if id.is_empty() {
                issues.push(format!("node has empty id name={}", node.name));
            } else {
                let count = id_counts.entry(id.to_string()).or_insert(0);
                *count += 1;
            }
        }

        for (id, count) in id_counts {
            if count > 1 {
                issues.push(format!("duplicate node id={}", id));
            }
        }

        for node in &self.nodes {
            if let Some(parent) = node.parent.as_ref() {
                if parent == &node.id {
                    issues.push(format!("node parent points to itself id={}", node.id));
                } else if !self.node_index.contains_key(parent.as_str()) {
                    issues.push(format!("node parent missing id={} parent={}", node.id, parent));
                }
            }
        }

        for i in 0..self.nodes.len() {
            let mut path: Vec<usize> = Vec::new();
            let mut current = Some(i);
            while let Some(ci) = current {
                if path.contains(&ci) {
                    issues.push(format!("node cycle detected id={}", self.nodes[ci].id));
                    break;
                }
                path.push(ci);
                if let Some(parent_id) = self.nodes[ci].parent.as_ref() {
                    current = self.node_index.get(parent_id.as_str()).copied();
                } else {
                    break;
                }
            }
        }

        issues
    }

    pub fn validate_assets(&self, registry: &AssetRegistry) -> Vec<String> {
        let mut issues = Vec::new();
        for node in &self.nodes {
            if let Some(mesh_ref) = node.mesh_ref.as_ref() {
                if registry.resolve(mesh_ref).is_none() {
                    issues.push(format!(
                        "node mesh ref missing id={} mesh={}",
                        node.id, mesh_ref.name
                    ));
                }
                continue;
            }
            let Some(mesh_name) = node.mesh.as_deref() else {
                continue;
            };
            let Some(meta) = registry.get(mesh_name) else {
                issues.push(format!("node mesh missing id={} mesh={}", node.id, mesh_name));
                continue;
            };
            if meta.kind != AssetKind::Mesh {
                issues.push(format!(
                    "node mesh kind mismatch id={} mesh={} kind={:?}",
                    node.id, mesh_name, meta.kind
                ));
            }
        }
        issues
    }

    pub fn find(&self, id: &str) -> Option<usize> {
        self.node_index.get(id).copied()
    }
    pub fn local_matrix(&self, idx: usize) -> Mat4 {
        let n = &self.nodes[idx];
        Mat4::trs(n.t, n.r, n.s)
    }
    pub fn world_matrix(&self, idx: usize) -> Mat4 {
        if idx >= self.nodes.len() {
            return Mat4::identity();
        }

        let mut m = self.local_matrix(idx);
        let mut current_idx = idx;
        let mut steps = 0usize;
        while let Some(&Some(pi)) = self.parent_indices.get(current_idx) {
            m = self.local_matrix(pi) * m;
            current_idx = pi;
            steps += 1;
            if steps > self.nodes.len() {
                break;
            }
        }
        m
    }
    pub fn world_pos(&self, idx: usize) -> [f32; 3] {
        self.world_matrix(idx).transform_point([0.0, 0.0, 0.0])
    }
    pub fn world_matrices(&self) -> Vec<Mat4> {
        let len = self.nodes.len();
        let mut out = vec![Mat4::identity(); len];
        let mut state = vec![0u8; len];
        for i in 0..len {
            self.fill_world_matrix(i, &mut out, &mut state);
        }
        out
    }

    fn fill_world_matrix(&self, idx: usize, out: &mut [Mat4], state: &mut [u8]) {
        if idx >= self.nodes.len() {
            return;
        }
        match state[idx] {
            2 => return,
            1 => {
                out[idx] = self.local_matrix(idx);
                state[idx] = 2;
                return;
            }
            _ => {}
        }
        state[idx] = 1;
        let local = self.local_matrix(idx);
        if let Some(&Some(pi)) = self.parent_indices.get(idx) {
            self.fill_world_matrix(pi, out, state);
            if pi < out.len() {
                out[idx] = out[pi] * local;
            } else {
                out[idx] = local;
            }
        } else {
            out[idx] = local;
        }
        state[idx] = 2;
    }

    pub fn animation(&self, name: &str) -> Option<&AnimationClip> {
        self.animations.get(name)
    }

    pub fn apply_animation(&mut self, clip_name: &str, time: f32, base: &[Trs]) -> bool {
        let Some(clip) = self.animations.get(clip_name) else {
            return false;
        };
        if self.nodes.is_empty() {
            return false;
        }
        if base.len() != self.nodes.len() {
            return false;
        }

        let t = resolve_clip_time(clip, time);

        let updates: Vec<(usize, AnimPath, BlendMode, [f32; 3])> = clip
            .tracks
            .iter()
            .filter_map(|track| {
                let idx = *self.node_index.get(track.node_id.as_str())?;
                let v = sample_vec3(&track.keys, t)?;
                Some((idx, track.path, track.mode, v))
            })
            .collect();

        for (idx, path, mode, v) in updates {
            let base_trs = base[idx];
            let node = &mut self.nodes[idx];
            match (path, mode) {
                (AnimPath::T, BlendMode::Set) => node.t = v,
                (AnimPath::R, BlendMode::Set) => node.r = v,
                (AnimPath::S, BlendMode::Set) => node.s = v,
                (AnimPath::T, BlendMode::Add) => {
                    node.t = [
                        base_trs.t[0] + v[0],
                        base_trs.t[1] + v[1],
                        base_trs.t[2] + v[2],
                    ]
                }
                (AnimPath::R, BlendMode::Add) => {
                    node.r = [
                        base_trs.r[0] + v[0],
                        base_trs.r[1] + v[1],
                        base_trs.r[2] + v[2],
                    ]
                }
                (AnimPath::S, BlendMode::Add) => {
                    node.s = [
                        base_trs.s[0] + v[0],
                        base_trs.s[1] + v[1],
                        base_trs.s[2] + v[2],
                    ]
                }
            }
        }

        true
    }
}

#[derive(Clone, Copy)]
pub struct Trs {
    pub t: [f32; 3],
    pub r: [f32; 3],
    pub s: [f32; 3],
}

pub struct AnimationPlayer {
    pub clip: String,
    pub time: f32,
    pub speed: f32,
    pub enabled: bool,
    base: Vec<Trs>,
}

impl AnimationPlayer {
    pub fn new(scene: &Scene, clip: impl Into<String>) -> Self {
        let base = scene
            .nodes
            .iter()
            .map(|n| Trs {
                t: n.t,
                r: n.r,
                s: n.s,
            })
            .collect::<Vec<_>>();

        Self {
            clip: clip.into(),
            time: 0.0,
            speed: 1.0,
            enabled: true,
            base,
        }
    }

    pub fn tick(&mut self, scene: &mut Scene, dt: f32) -> bool {
        if !self.enabled {
            return false;
        }
        self.time += dt * self.speed;
        scene.apply_animation(&self.clip, self.time, &self.base)
    }

    pub fn reset_base(&mut self, scene: &Scene) {
        self.base.clear();
        self.base.extend(scene.nodes.iter().map(|n| Trs {
            t: n.t,
            r: n.r,
            s: n.s,
        }));
    }
}

pub struct MovementSystem {
    pub target_id: String,
    pub subject_id: String,
    pub speed: f32,
}

impl MovementSystem {
    pub fn tick(&self, scene: &mut Scene) {
        let si = match scene.find(&self.subject_id) {
            Some(i) => i,
            None => return,
        };
        let ti = match scene.find(&self.target_id) {
            Some(i) => i,
            None => return,
        };
        let subject = scene.nodes[si].t;
        let target = scene.world_pos(ti);
        let dirx = target[0] - subject[0];
        let diry = target[1] - subject[1];
        let len = (dirx * dirx + diry * diry).sqrt();
        if len > 0.0001 {
            scene.nodes[si].t[0] += dirx / len * self.speed;
            scene.nodes[si].t[1] += diry / len * self.speed;
        }
    }

    pub fn tick_dt(&self, scene: &mut Scene, dt: f32) {
        let si = match scene.find(&self.subject_id) {
            Some(i) => i,
            None => return,
        };
        let ti = match scene.find(&self.target_id) {
            Some(i) => i,
            None => return,
        };
        let subject = scene.nodes[si].t;
        let target = scene.world_pos(ti);
        let dirx = target[0] - subject[0];
        let diry = target[1] - subject[1];
        let len = (dirx * dirx + diry * diry).sqrt();
        if len > 0.0001 {
            let step = self.speed * dt;
            scene.nodes[si].t[0] += dirx / len * step;
            scene.nodes[si].t[1] += diry / len * step;
        }
    }
}

#[derive(Clone, Copy)]
pub struct Body2D {
    pub pos: [f32; 2],
    pub vel: [f32; 2],
    pub radius: f32,
    pub inv_mass: f32,
    pub restitution: f32,
    pub damping: f32,
}

impl Body2D {
    pub fn new(pos: [f32; 2], radius: f32, mass: f32) -> Self {
        let inv_mass = if mass <= 0.0 { 0.0 } else { 1.0 / mass };
        Self {
            pos,
            vel: [0.0, 0.0],
            radius,
            inv_mass,
            restitution: 0.2,
            damping: 0.98,
        }
    }
}

pub struct PhysicsWorld2D {
    pub gravity: [f32; 2],
    pub bounds_min: [f32; 2],
    pub bounds_max: [f32; 2],
    pub bodies: Vec<Body2D>,
}

impl PhysicsWorld2D {
    pub fn new(bounds_min: [f32; 2], bounds_max: [f32; 2]) -> Self {
        Self {
            gravity: [0.0, -9.8],
            bounds_min,
            bounds_max,
            bodies: Vec::new(),
        }
    }

    pub fn step(&mut self, dt: f32, substeps: u32) {
        let steps = substeps.max(1);
        let h = dt / steps as f32;
        for _ in 0..steps {
            for body in &mut self.bodies {
                body.vel[0] += self.gravity[0] * h;
                body.vel[1] += self.gravity[1] * h;
                body.pos[0] += body.vel[0] * h;
                body.pos[1] += body.vel[1] * h;
                body.vel[0] *= body.damping.powf(h);
                body.vel[1] *= body.damping.powf(h);
            }

            for body in &mut self.bodies {
                if body.radius <= 0.0 {
                    continue;
                }
                if body.pos[0] - body.radius < self.bounds_min[0] {
                    body.pos[0] = self.bounds_min[0] + body.radius;
                    if body.vel[0] < 0.0 {
                        body.vel[0] = -body.vel[0] * body.restitution;
                    }
                } else if body.pos[0] + body.radius > self.bounds_max[0] {
                    body.pos[0] = self.bounds_max[0] - body.radius;
                    if body.vel[0] > 0.0 {
                        body.vel[0] = -body.vel[0] * body.restitution;
                    }
                }

                if body.pos[1] - body.radius < self.bounds_min[1] {
                    body.pos[1] = self.bounds_min[1] + body.radius;
                    if body.vel[1] < 0.0 {
                        body.vel[1] = -body.vel[1] * body.restitution;
                    }
                } else if body.pos[1] + body.radius > self.bounds_max[1] {
                    body.pos[1] = self.bounds_max[1] - body.radius;
                    if body.vel[1] > 0.0 {
                        body.vel[1] = -body.vel[1] * body.restitution;
                    }
                }
            }

            let len = self.bodies.len();
            for i in 0..len {
                for j in (i + 1)..len {
                    let (left, right) = self.bodies.split_at_mut(j);
                    let a = &mut left[i];
                    let b = &mut right[0];
                    let dx = b.pos[0] - a.pos[0];
                    let dy = b.pos[1] - a.pos[1];
                    let dist2 = dx * dx + dy * dy;
                    let min_dist = a.radius + b.radius;
                    if dist2 >= min_dist * min_dist || min_dist <= 0.0 {
                        continue;
                    }
                    let dist = dist2.sqrt().max(1e-6);
                    let nx = dx / dist;
                    let ny = dy / dist;
                    let penetration = min_dist - dist;
                    let inv_mass_sum = a.inv_mass + b.inv_mass;
                    if inv_mass_sum > 0.0 {
                        let move_a = penetration * (a.inv_mass / inv_mass_sum);
                        let move_b = penetration * (b.inv_mass / inv_mass_sum);
                        a.pos[0] -= nx * move_a;
                        a.pos[1] -= ny * move_a;
                        b.pos[0] += nx * move_b;
                        b.pos[1] += ny * move_b;
                    }
                    let rvx = b.vel[0] - a.vel[0];
                    let rvy = b.vel[1] - a.vel[1];
                    let rel_vel = rvx * nx + rvy * ny;
                    if rel_vel < 0.0 && inv_mass_sum > 0.0 {
                        let e = a.restitution.min(b.restitution);
                        let j = -(1.0 + e) * rel_vel / inv_mass_sum;
                        let ix = nx * j;
                        let iy = ny * j;
                        a.vel[0] -= ix * a.inv_mass;
                        a.vel[1] -= iy * a.inv_mass;
                        b.vel[0] += ix * b.inv_mass;
                        b.vel[1] += iy * b.inv_mass;
                    }
                }
            }
        }
    }
}

pub fn dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    dx * dx + dy * dy
}

#[derive(Copy, Clone)]
pub struct Mat4 {
    pub m: [[f32; 4]; 4],
}

impl Mat4 {
    pub fn identity() -> Self {
        Self {
            m: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    pub fn transform_point(self, p: [f32; 3]) -> [f32; 3] {
        let x = p[0];
        let y = p[1];
        let z = p[2];
        let ox = self.m[0][0] * x + self.m[0][1] * y + self.m[0][2] * z + self.m[0][3];
        let oy = self.m[1][0] * x + self.m[1][1] * y + self.m[1][2] * z + self.m[1][3];
        let oz = self.m[2][0] * x + self.m[2][1] * y + self.m[2][2] * z + self.m[2][3];
        let ow = self.m[3][0] * x + self.m[3][1] * y + self.m[3][2] * z + self.m[3][3];
        if ow.abs() > 1e-8 {
            [ox / ow, oy / ow, oz / ow]
        } else {
            [ox, oy, oz]
        }
    }

    pub fn transform_vector(self, v: [f32; 3]) -> [f32; 3] {
        let x = v[0];
        let y = v[1];
        let z = v[2];
        [
            self.m[0][0] * x + self.m[0][1] * y + self.m[0][2] * z,
            self.m[1][0] * x + self.m[1][1] * y + self.m[1][2] * z,
            self.m[2][0] * x + self.m[2][1] * y + self.m[2][2] * z,
        ]
    }

    pub fn transform_normal(self, n: [f32; 3]) -> [f32; 3] {
        let m = [
            [self.m[0][0], self.m[0][1], self.m[0][2]],
            [self.m[1][0], self.m[1][1], self.m[1][2]],
            [self.m[2][0], self.m[2][1], self.m[2][2]],
        ];

        let inv_t = match invert_3x3(m) {
            Some(inv) => transpose_3x3(inv),
            None => transpose_3x3(m),
        };

        let x = n[0];
        let y = n[1];
        let z = n[2];
        [
            inv_t[0][0] * x + inv_t[0][1] * y + inv_t[0][2] * z,
            inv_t[1][0] * x + inv_t[1][1] * y + inv_t[1][2] * z,
            inv_t[2][0] * x + inv_t[2][1] * y + inv_t[2][2] * z,
        ]
    }

    fn translate(t: [f32; 3]) -> Mat4 {
        let mut m = Mat4::identity();
        m.m[0][3] = t[0];
        m.m[1][3] = t[1];
        m.m[2][3] = t[2];
        m
    }

    fn scale(s: [f32; 3]) -> Mat4 {
        let mut m = Mat4::identity();
        m.m[0][0] = s[0];
        m.m[1][1] = s[1];
        m.m[2][2] = s[2];
        m
    }

    fn rot_x(a: f32) -> Mat4 {
        let (s, c) = a.sin_cos();
        Mat4 {
            m: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, c, -s, 0.0],
                [0.0, s, c, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    fn rot_y(a: f32) -> Mat4 {
        let (s, c) = a.sin_cos();
        Mat4 {
            m: [
                [c, 0.0, s, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [-s, 0.0, c, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    fn rot_z(a: f32) -> Mat4 {
        let (s, c) = a.sin_cos();
        Mat4 {
            m: [
                [c, -s, 0.0, 0.0],
                [s, c, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    pub fn trs(t: [f32; 3], r: [f32; 3], s: [f32; 3]) -> Mat4 {
        let t = Mat4::translate(t);
        let rx = Mat4::rot_x(r[0]);
        let ry = Mat4::rot_y(r[1]);
        let rz = Mat4::rot_z(r[2]);
        let s = Mat4::scale(s);
        t * (rz * (ry * (rx * s)))
    }
}

impl Mul for Mat4 {
    type Output = Mat4;

    fn mul(self, b: Mat4) -> Mat4 {
        let mut r = [[0.0f32; 4]; 4];
        for (row, rrow) in r.iter_mut().enumerate() {
            for (col, rc) in rrow.iter_mut().enumerate() {
                *rc = self.m[row][0] * b.m[0][col]
                    + self.m[row][1] * b.m[1][col]
                    + self.m[row][2] * b.m[2][col]
                    + self.m[row][3] * b.m[3][col];
            }
        }
        Mat4 { m: r }
    }
}

fn transpose_3x3(m: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    [
        [m[0][0], m[1][0], m[2][0]],
        [m[0][1], m[1][1], m[2][1]],
        [m[0][2], m[1][2], m[2][2]],
    ]
}

fn invert_3x3(m: [[f32; 3]; 3]) -> Option<[[f32; 3]; 3]> {
    let a = m[0][0];
    let b = m[0][1];
    let c = m[0][2];
    let d = m[1][0];
    let e = m[1][1];
    let f = m[1][2];
    let g = m[2][0];
    let h = m[2][1];
    let i = m[2][2];

    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    if det.abs() < 1e-10 {
        return None;
    }
    let inv_det = 1.0 / det;

    let r00 = (e * i - f * h) * inv_det;
    let r01 = (c * h - b * i) * inv_det;
    let r02 = (b * f - c * e) * inv_det;

    let r10 = (f * g - d * i) * inv_det;
    let r11 = (a * i - c * g) * inv_det;
    let r12 = (c * d - a * f) * inv_det;

    let r20 = (d * h - e * g) * inv_det;
    let r21 = (b * g - a * h) * inv_det;
    let r22 = (a * e - b * d) * inv_det;

    Some([[r00, r01, r02], [r10, r11, r12], [r20, r21, r22]])
}

#[derive(Clone)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub indices: Vec<[u32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    /// Skinning: up to 4 joint indices and weights per vertex (empty for static meshes).
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
}

impl Mesh {
    pub fn byte_size(&self) -> u64 {
        let f32_bytes = std::mem::size_of::<f32>() as u64;
        let u32_bytes = std::mem::size_of::<u32>() as u64;
        let positions = self.positions.len() as u64 * 3 * f32_bytes;
        let normals = self.normals.len() as u64 * 3 * f32_bytes;
        let uvs = self.uvs.len() as u64 * 2 * f32_bytes;
        let indices = self.indices.len() as u64 * 3 * u32_bytes;
        let skin = self.joints.len() as u64 * 4 * 2 + self.weights.len() as u64 * 4 * f32_bytes;
        positions + normals + uvs + indices + skin
    }
}

#[derive(Default)]
pub struct Assets {
    pub meshes: HashMap<String, Mesh>,
}

impl Assets {
    pub fn add_mesh_json(&mut self, name: &str, data: &str) {
        #[derive(Deserialize)]
        struct RawMesh {
            positions: Vec<[f32; 3]>,
            indices: Vec<[u32; 3]>,
            #[serde(default)]
            normals: Vec<[f32; 3]>,
            #[serde(default)]
            uvs: Vec<[f32; 2]>,
        }
        let raw: RawMesh = serde_json::from_str(data).expect("mesh json");

        let normals = if raw.normals.len() == raw.positions.len() {
            raw.normals
        } else {
            compute_vertex_normals(&raw.positions, &raw.indices)
        };

        let uvs = if raw.uvs.len() == raw.positions.len() {
            raw.uvs
        } else {
            compute_planar_uvs_xz(&raw.positions)
        };

        self.meshes.insert(
            name.to_string(),
            Mesh {
                positions: raw.positions,
                indices: raw.indices,
                normals,
                uvs,
                joints: Vec::new(),
                weights: Vec::new(),
            },
        );
    }
    pub fn get_mesh(&self, name: &str) -> Option<&Mesh> {
        self.meshes.get(name)
    }

    pub fn register_meshes(&self, registry: &mut AssetRegistry) {
        for (name, mesh) in &self.meshes {
            let mut meta = AssetMeta::new(AssetKind::Mesh);
            meta.size_bytes = Some(mesh.byte_size());
            registry.register_if_changed(name, meta);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AssetKind {
    Mesh,
    Scene,
    Texture,
    Audio,
    Material,
    Shader,
    Other,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AssetMeta {
    pub kind: AssetKind,
    pub version: u32,
    pub size_bytes: Option<u64>,
    pub path: Option<String>,
}

impl AssetMeta {
    pub fn new(kind: AssetKind) -> Self {
        Self {
            kind,
            version: 1,
            size_bytes: None,
            path: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AssetRef {
    pub name: String,
    pub kind: AssetKind,
    pub min_version: Option<u32>,
}

impl AssetRef {
    pub fn new(name: impl Into<String>, kind: AssetKind) -> Self {
        Self {
            name: name.into(),
            kind,
            min_version: None,
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct AssetRegistry {
    entries: HashMap<String, AssetMeta>,
}

impl AssetRegistry {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn register(&mut self, name: impl Into<String>, mut meta: AssetMeta) {
        let key = name.into();
        if meta.version == 0 {
            meta.version = 1;
        }
        if let Some(old) = self.entries.get(&key) {
            if meta.version <= old.version {
                meta.version = old.version + 1;
            }
        }
        self.entries.insert(key, meta);
    }

    pub fn register_if_changed(&mut self, name: impl Into<String>, mut meta: AssetMeta) {
        let key = name.into();
        if meta.version == 0 {
            meta.version = 1;
        }
        if let Some(old) = self.entries.get(&key) {
            let changed = old.kind != meta.kind
                || old.size_bytes != meta.size_bytes
                || old.path != meta.path;
            if !changed {
                return;
            }
            meta.version = old.version.saturating_add(1);
        }
        self.entries.insert(key, meta);
    }

    pub fn touch(&mut self, name: &str) -> bool {
        if let Some(meta) = self.entries.get_mut(name) {
            meta.version = meta.version.saturating_add(1);
            return true;
        }
        false
    }

    pub fn set_size(&mut self, name: &str, size_bytes: u64) -> bool {
        if let Some(meta) = self.entries.get_mut(name) {
            meta.size_bytes = Some(size_bytes);
            return true;
        }
        false
    }

    pub fn remove(&mut self, name: &str) -> Option<AssetMeta> {
        self.entries.remove(name)
    }

    pub fn get(&self, name: &str) -> Option<&AssetMeta> {
        self.entries.get(name)
    }

    pub fn resolve(&self, asset: &AssetRef) -> Option<&AssetMeta> {
        let meta = self.entries.get(asset.name.as_str())?;
        if meta.kind != asset.kind {
            return None;
        }
        if let Some(min_version) = asset.min_version {
            if meta.version < min_version {
                return None;
            }
        }
        Some(meta)
    }

    pub fn list(&self) -> Vec<(String, AssetMeta)> {
        let mut out = Vec::with_capacity(self.entries.len());
        for (k, v) in &self.entries {
            out.push((k.clone(), v.clone()));
        }
        out
    }

    pub fn to_json_string(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    pub fn from_json_str(data: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(data)
    }
}

fn compute_vertex_normals(pos: &[[f32; 3]], tris: &[[u32; 3]]) -> Vec<[f32; 3]> {
    let mut acc = vec![[0.0f32; 3]; pos.len()];
    for tri in tris {
        let i0 = tri[0] as usize;
        let i1 = tri[1] as usize;
        let i2 = tri[2] as usize;
        if i0 >= pos.len() || i1 >= pos.len() || i2 >= pos.len() {
            continue;
        }
        let p0 = pos[i0];
        let p1 = pos[i1];
        let p2 = pos[i2];
        let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
        let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
        let n = cross(e1, e2);
        acc[i0][0] += n[0];
        acc[i0][1] += n[1];
        acc[i0][2] += n[2];
        acc[i1][0] += n[0];
        acc[i1][1] += n[1];
        acc[i1][2] += n[2];
        acc[i2][0] += n[0];
        acc[i2][1] += n[1];
        acc[i2][2] += n[2];
    }
    for n in &mut acc {
        *n = normalize(*n);
    }
    acc
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if l2 > 1e-20 {
        let inv = 1.0 / l2.sqrt();
        [v[0] * inv, v[1] * inv, v[2] * inv]
    } else {
        v
    }
}

fn compute_planar_uvs_xz(pos: &[[f32; 3]]) -> Vec<[f32; 2]> {
    if pos.is_empty() {
        return Vec::new();
    }
    let mut minx = pos[0][0];
    let mut maxx = pos[0][0];
    let mut minz = pos[0][2];
    let mut maxz = pos[0][2];
    for p in pos {
        minx = minx.min(p[0]);
        maxx = maxx.max(p[0]);
        minz = minz.min(p[2]);
        maxz = maxz.max(p[2]);
    }
    let dx = (maxx - minx).max(1e-6);
    let dz = (maxz - minz).max(1e-6);
    pos.iter()
        .map(|p| [(p[0] - minx) / dx, (p[2] - minz) / dz])
        .collect()
}

fn normalize_clip(clip: &mut AnimationClip) {
    let mut max_t = 0.0f32;
    for tr in &mut clip.tracks {
        tr.keys.sort_by(|a, b| {
            a.t.partial_cmp(&b.t).unwrap_or_else(|| {
                if a.t.is_nan() && b.t.is_nan() {
                    Ordering::Equal
                } else if a.t.is_nan() {
                    Ordering::Greater
                } else {
                    Ordering::Less
                }
            })
        });
        if let Some(last) = tr.keys.last() {
            if last.t.is_finite() {
                max_t = max_t.max(last.t);
            }
        }
    }
    if clip.length <= 0.0 {
        clip.length = max_t.max(0.0);
    }
}

fn resolve_clip_time(clip: &AnimationClip, time: f32) -> f32 {
    if !time.is_finite() {
        return 0.0;
    }
    if clip.length <= 0.0 {
        return time.max(0.0);
    }
    if clip.looping {
        let mut t = time % clip.length;
        if t < 0.0 {
            t += clip.length;
        }
        t
    } else {
        time.clamp(0.0, clip.length)
    }
}

fn sample_vec3(keys: &[KeyframeVec3], t: f32) -> Option<[f32; 3]> {
    if keys.is_empty() {
        return None;
    }
    if keys.len() == 1 {
        return Some(keys[0].v);
    }

    if t <= keys[0].t {
        return Some(keys[0].v);
    }
    let last = keys[keys.len() - 1];
    if t >= last.t {
        return Some(last.v);
    }

    for w in keys.windows(2) {
        let a = w[0];
        let b = w[1];
        if t < a.t || t > b.t {
            continue;
        }
        let dt = b.t - a.t;
        if dt.abs() <= 1e-8 {
            return Some(b.v);
        }
        let u = ((t - a.t) / dt).clamp(0.0, 1.0);
        return Some([
            a.v[0] * (1.0 - u) + b.v[0] * u,
            a.v[1] * (1.0 - u) + b.v[1] * u,
            a.v[2] * (1.0 - u) + b.v[2] * u,
        ]);
    }

    Some(last.v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mat_close(a: Mat4, b: Mat4, eps: f32) -> bool {
        for r in 0..4 {
            for c in 0..4 {
                if (a.m[r][c] - b.m[r][c]).abs() > eps {
                    return false;
                }
            }
        }
        true
    }

    #[test]
    fn load_scene_array_still_works() {
        let scene = Scene::load_json_str(
            r#"[{"id":"root","name":"Root","parent":null,"t":[0,0,0],"r":[0,0,0],"s":[1,1,1],"mesh":null}]"#,
        );
        assert_eq!(scene.nodes.len(), 1);
        assert!(scene.animations.is_empty());
    }

    #[test]
    fn load_scene_object_with_animations_works() {
        let scene = Scene::load_json_str(
            r#"{
                "nodes":[{"id":"root","name":"Root","parent":null,"t":[0,0,0],"r":[0,0,0],"s":[1,1,1],"mesh":null}],
                "animations":[{"name":"idle","looping":true,"tracks":[{"node":"root","path":"t","mode":"add","keys":[{"t":0.0,"v":[0,0,0]},{"t":1.0,"v":[1,0,0]}]}]}]
            }"#,
        );
        assert_eq!(scene.nodes.len(), 1);
        assert!(scene.animations.contains_key("idle"));
    }

    #[test]
    fn load_scene_with_mesh_ref_works() {
        let scene = Scene::load_json_str(
            r#"[{"id":"root","name":"Root","parent":null,"t":[0,0,0],"r":[0,0,0],"s":[1,1,1],"mesh_ref":{"name":"cube","kind":"Mesh","min_version":2}}]"#,
        );
        assert_eq!(scene.nodes.len(), 1);
        assert_eq!(scene.nodes[0].mesh_name(), Some("cube"));
        assert!(scene.nodes[0].mesh.is_none());
        assert!(scene.nodes[0].mesh_ref.is_some());
    }

    #[test]
    fn validate_assets_uses_mesh_ref() {
        let scene = Scene::load_json_str(
            r#"[{"id":"root","name":"Root","parent":null,"t":[0,0,0],"r":[0,0,0],"s":[1,1,1],"mesh_ref":{"name":"cube","kind":"Mesh","min_version":2}}]"#,
        );
        let mut reg = AssetRegistry::new();
        let mut meta = AssetMeta::new(AssetKind::Mesh);
        meta.version = 3;
        reg.register("cube", meta);
        assert!(scene.validate_assets(&reg).is_empty());
        let reg2 = AssetRegistry::new();
        assert!(!scene.validate_assets(&reg2).is_empty());
    }

    #[test]
    fn animation_add_uses_base() {
        let mut scene = Scene::load_json_str(
            r#"{
                "nodes":[{"id":"a","name":"A","parent":null,"t":[10,0,0],"r":[0,0,0],"s":[1,1,1],"mesh":null}],
                "animations":[{"name":"move","length":1.0,"looping":false,"tracks":[{"node":"a","path":"t","mode":"add","keys":[{"t":0.0,"v":[1,0,0]},{"t":1.0,"v":[3,0,0]}]}]}]
            }"#,
        );

        let mut player = AnimationPlayer::new(&scene, "move");
        player.time = 0.0;
        player.tick(&mut scene, 0.0);
        assert_eq!(scene.nodes[0].t[0], 11.0);

        player.tick(&mut scene, 1.0);
        assert_eq!(scene.nodes[0].t[0], 13.0);
    }

    #[test]
    fn world_matrices_match_world_matrix() {
        let scene = Scene::load_json_str(
            r#"{
                "nodes":[
                    {"id":"root","name":"Root","parent":null,"t":[1,0,0],"r":[0,0,0],"s":[1,1,1],"mesh":null},
                    {"id":"child","name":"Child","parent":"root","t":[0,2,0],"r":[0.1,0.2,0.3],"s":[1,1,1],"mesh":null}
                ]
            }"#,
        );
        let mats = scene.world_matrices();
        assert_eq!(mats.len(), scene.nodes.len());
        for i in 0..scene.nodes.len() {
            assert!(mat_close(mats[i], scene.world_matrix(i), 1e-5));
        }
    }

    #[test]
    fn validate_detects_duplicate_id() {
        let scene = Scene::load_json_str(
            r#"[
                {"id":"root","name":"Root","parent":null,"t":[0,0,0],"r":[0,0,0],"s":[1,1,1],"mesh":null},
                {"id":"root","name":"Other","parent":null,"t":[0,0,0],"r":[0,0,0],"s":[1,1,1],"mesh":null}
            ]"#,
        );
        let issues = scene.validate();
        assert!(issues.iter().any(|i| i.contains("duplicate node id")));
    }

    #[test]
    fn validate_detects_cycle() {
        let scene = Scene::load_json_str(
            r#"[
                {"id":"a","name":"A","parent":"b","t":[0,0,0],"r":[0,0,0],"s":[1,1,1],"mesh":null},
                {"id":"b","name":"B","parent":"a","t":[0,0,0],"r":[0,0,0],"s":[1,1,1],"mesh":null}
            ]"#,
        );
        let issues = scene.validate();
        assert!(issues.iter().any(|i| i.contains("node cycle detected")));
    }

    #[test]
    fn physics_world_bounces_on_bounds() {
        let mut world = PhysicsWorld2D::new([-1.0, -1.0], [1.0, 1.0]);
        let mut body = Body2D::new([-0.95, 0.0], 0.1, 1.0);
        body.vel = [-1.0, 0.0];
        world.bodies.push(body);
        world.step(1.0, 1);
        let b = world.bodies[0];
        assert!(b.pos[0] >= -0.9 - 1e-4);
        assert!(b.vel[0] > 0.0);
    }

    #[test]
    fn physics_world_separates_overlapping_circles() {
        let mut world = PhysicsWorld2D::new([-10.0, -10.0], [10.0, 10.0]);
        let a = Body2D::new([0.0, 0.0], 0.5, 1.0);
        let b = Body2D::new([0.2, 0.0], 0.5, 1.0);
        world.bodies.push(a);
        world.bodies.push(b);
        world.step(0.0, 1);
        let b0 = world.bodies[0];
        let b1 = world.bodies[1];
        let dx = b1.pos[0] - b0.pos[0];
        let dy = b1.pos[1] - b0.pos[1];
        let dist2 = dx * dx + dy * dy;
        let min_dist = b0.radius + b1.radius;
        let min_dist2 = (min_dist - 1e-4).max(0.0).powi(2);
        assert!(dist2 >= min_dist2);
    }

    #[test]
    fn asset_registry_register_and_get() {
        let mut reg = AssetRegistry::new();
        reg.register("scene_main", AssetMeta::new(AssetKind::Scene));
        let meta = reg.get("scene_main").unwrap();
        assert_eq!(meta.kind, AssetKind::Scene);
        assert_eq!(meta.version, 1);
    }

    #[test]
    fn asset_registry_touch_increments_version() {
        let mut reg = AssetRegistry::new();
        reg.register("mesh_arena", AssetMeta::new(AssetKind::Mesh));
        assert!(reg.touch("mesh_arena"));
        assert_eq!(reg.get("mesh_arena").unwrap().version, 2);
    }

    #[test]
    fn asset_registry_register_bumps_version_on_overwrite() {
        let mut reg = AssetRegistry::new();
        reg.register("tex_albedo", AssetMeta::new(AssetKind::Texture));
        reg.register(
            "tex_albedo",
            AssetMeta {
                kind: AssetKind::Texture,
                version: 1,
                size_bytes: None,
                path: None,
            },
        );
        assert_eq!(reg.get("tex_albedo").unwrap().version, 2);
    }

    #[test]
    fn asset_registry_register_if_changed_keeps_version() {
        let mut reg = AssetRegistry::new();
        let mut meta = AssetMeta::new(AssetKind::Mesh);
        meta.size_bytes = Some(100);
        reg.register_if_changed("mesh_a", meta);
        assert_eq!(reg.get("mesh_a").unwrap().version, 1);

        let mut meta_same = AssetMeta::new(AssetKind::Mesh);
        meta_same.size_bytes = Some(100);
        reg.register_if_changed("mesh_a", meta_same);
        assert_eq!(reg.get("mesh_a").unwrap().version, 1);

        let mut meta_changed = AssetMeta::new(AssetKind::Mesh);
        meta_changed.size_bytes = Some(200);
        reg.register_if_changed("mesh_a", meta_changed);
        assert_eq!(reg.get("mesh_a").unwrap().version, 2);
    }

    #[test]
    fn assets_register_meshes_populates_registry() {
        let mut assets = Assets::default();
        let mesh = Mesh {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            indices: vec![[0, 1, 2]],
            normals: vec![[0.0, 1.0, 0.0]; 3],
            uvs: vec![[0.0, 0.0]; 3],
            joints: Vec::new(),
            weights: Vec::new(),
        };
        let expected_size = mesh.byte_size();
        assets.meshes.insert("tri".to_string(), mesh);
        let mut reg = AssetRegistry::new();
        assets.register_meshes(&mut reg);
        let meta = reg.get("tri").unwrap();
        assert_eq!(meta.kind, AssetKind::Mesh);
        assert_eq!(meta.size_bytes, Some(expected_size));
        assert_eq!(meta.version, 1);
    }

    #[test]
    fn asset_registry_json_roundtrip() {
        let mut reg = AssetRegistry::new();
        let mut meta = AssetMeta::new(AssetKind::Material);
        meta.size_bytes = Some(2048);
        meta.path = Some("materials/metal.json".to_string());
        reg.register("mat_metal", meta);
        let json = reg.to_json_string().unwrap();
        let loaded = AssetRegistry::from_json_str(&json).unwrap();
        let meta_loaded = loaded.get("mat_metal").unwrap();
        assert_eq!(meta_loaded.kind, AssetKind::Material);
        assert_eq!(meta_loaded.version, 1);
        assert_eq!(meta_loaded.size_bytes, Some(2048));
        assert_eq!(meta_loaded.path.as_deref(), Some("materials/metal.json"));
    }

    #[test]
    fn asset_registry_resolve_by_ref() {
        let mut reg = AssetRegistry::new();
        let mut meta = AssetMeta::new(AssetKind::Mesh);
        meta.version = 3;
        reg.register("mesh_fighter", meta);

        let mut aref = AssetRef::new("mesh_fighter", AssetKind::Mesh);
        aref.min_version = Some(2);
        assert!(reg.resolve(&aref).is_some());

        aref.min_version = Some(4);
        assert!(reg.resolve(&aref).is_none());
    }
}
