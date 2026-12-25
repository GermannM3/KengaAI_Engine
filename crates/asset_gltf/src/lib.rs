//! GLB/GLTF 2.0 model loader for the Kenga engine (MIT), adapted for NEPTUNE.
//!
//! Loads `.glb` binaries or `.gltf` JSON (with embedded base64, GLB BIN chunk or
//! external `.bin` file buffers) into `engine_core::Mesh` primitives, materials,
//! scene nodes, skins and animation clips. Textures are ignored (the renderer
//! uses its own material texture arrays keyed by material name).

use engine_core::{AnimPath, AnimationClip, AnimationTrack, BlendMode, KeyframeVec3, Mesh};
use gltf::Gltf;
use std::collections::HashMap;
use std::path::Path;

/// Sampling rate used to convert glTF interpolation (slerp / STEP / cubic spline)
/// into the engine's linearly interpolated Euler keyframes.
pub const ANIM_SAMPLE_HZ: f32 = 30.0;

pub struct LoadedGltf {
    /// Primitives by key `"<mesh name>_prim_<n>"`.
    pub meshes: HashMap<String, Mesh>,
    /// One entry per primitive in file order (with material info).
    pub parts: Vec<GltfPart>,
    pub scenes: Vec<LoadedScene>,
    pub materials: Vec<LoadedMaterial>,
    /// Skins (joints, hierarchy and inverse bind matrices) for skinned meshes.
    pub skins: Vec<LoadedSkin>,
    /// Animation clips: channels converted to linearly sampled Euler keyframes.
    pub animations: Vec<LoadedAnimation>,
}

/// One glTF animation converted into engine-friendly keyframe tracks.
#[derive(Clone)]
pub struct LoadedAnimation {
    pub name: String,
    /// Clip duration (the last key time across all channels), seconds.
    pub length: f32,
    pub tracks: Vec<LoadedAnimTrack>,
}

/// One animation channel (a single node + TRS path) resampled at [`ANIM_SAMPLE_HZ`].
#[derive(Clone)]
pub struct LoadedAnimTrack {
    /// Target glTF node index (for mapping onto a skin joint / scene node).
    pub node_index: usize,
    /// Target glTF node name, or `node_<index>` when the node is unnamed.
    pub node_name: String,
    /// `T` translation, `R` rotation (Euler XYZ, renderer convention) or `S` scale.
    pub path: AnimPath,
    pub keys: Vec<KeyframeVec3>,
}

impl LoadedAnimation {
    /// Convert into an `engine_core::AnimationClip`. `resolve(node_index, node_name)`
    /// maps a glTF node to the scene node id used as `AnimationTrack::node_id`
    /// (e.g. the joint name inside a skin or a stylized scene node id).
    pub fn to_clip(
        &self,
        name: impl Into<String>,
        looping: bool,
        resolve: impl Fn(usize, &str) -> String,
    ) -> AnimationClip {
        AnimationClip {
            name: name.into(),
            length: self.length,
            looping,
            tracks: self
                .tracks
                .iter()
                .map(|t| AnimationTrack {
                    node_id: resolve(t.node_index, &t.node_name),
                    path: t.path,
                    mode: BlendMode::Set,
                    keys: t.keys.clone(),
                })
                .collect(),
        }
    }

    /// Convert using glTF node names as track node ids.
    pub fn to_clip_default(&self, looping: bool) -> AnimationClip {
        self.to_clip(self.name.clone(), looping, |_, node| node.to_string())
    }
}

impl LoadedGltf {
    /// All animations converted to engine clips (node ids = glTF node names).
    pub fn animation_clips(&self, looping: bool) -> Vec<AnimationClip> {
        self.animations.iter().map(|a| a.to_clip_default(looping)).collect()
    }
}

pub struct LoadedJoint {
    pub name: String,
    /// Parent joint index within the skin (`None` for the root bone).
    pub parent: Option<usize>,
    /// Rest-pose joint head in model space (sum of node translations).
    pub rest_head: [f32; 3],
}

pub struct LoadedSkin {
    pub name: Option<String>,
    pub joints: Vec<LoadedJoint>,
    /// Column-major inverse bind matrices as stored in glTF.
    pub inverse_binds: Vec<[[f32; 4]; 4]>,
}

pub struct GltfPart {
    pub name: String,
    pub mesh: String,
    pub material: Option<String>,
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
}

pub struct LoadedScene {
    pub name: Option<String>,
    pub nodes: Vec<LoadedNode>,
    pub root_node_indices: Vec<usize>,
}

pub struct LoadedNode {
    pub name: Option<String>,
    pub transform: Transform,
    pub mesh_index: Option<usize>,
    pub children: Vec<usize>,
}

#[derive(Clone, Copy, Debug)]
pub struct Transform {
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            translation: [0.0, 0.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
        }
    }
}

pub struct LoadedMaterial {
    pub name: Option<String>,
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: [f32; 3],
}

impl Default for LoadedMaterial {
    fn default() -> Self {
        Self {
            name: None,
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic: 0.0,
            roughness: 1.0,
            emissive: [0.0, 0.0, 0.0],
        }
    }
}

/// Load a `.glb`/`.gltf` file from disk (external `.bin` buffers resolved relative to it).
pub fn load_gltf_from_path(path: impl AsRef<Path>) -> Result<LoadedGltf, String> {
    let path = path.as_ref();
    let data = std::fs::read(path).map_err(|e| format!("Read file failed: {}", e))?;
    load_gltf_from_bytes(&data, Some(path))
}

/// Load from an in-memory GLB or glTF JSON buffer.
pub fn load_gltf_from_bytes(data: &[u8], base_path: Option<&Path>) -> Result<LoadedGltf, String> {
    let gltf = Gltf::from_slice(data).map_err(|e| format!("GLTF parse failed: {}", e))?;
    let base_dir = base_path.and_then(|p| p.parent()).map(|p| p.to_path_buf());

    let mut meshes = HashMap::new();

    let buffers: Vec<Option<Vec<u8>>> = gltf
        .buffers()
        .map(|buffer| match buffer.source() {
            gltf::buffer::Source::Bin => gltf.blob.as_ref().map(|b| b.to_vec()),
            gltf::buffer::Source::Uri(uri) => {
                if let Some(stripped) = uri.strip_prefix("data:application/octet-stream;base64,") {
                    base64_decode(stripped).ok()
                } else if let Some(stripped) = uri.strip_prefix("data:;base64,") {
                    base64_decode(stripped).ok()
                } else if uri.starts_with("data:") {
                    uri.find(',').and_then(|comma| base64_decode(&uri[comma + 1..]).ok())
                } else if let Some(dir) = &base_dir {
                    std::fs::read(dir.join(uri)).ok()
                } else {
                    None
                }
            }
        })
        .collect();

    let materials: Vec<LoadedMaterial> = gltf
        .materials()
        .map(|mat| {
            let pbr = mat.pbr_metallic_roughness();
            let base = pbr.base_color_factor();
            let emissive = mat.emissive_factor();
            LoadedMaterial {
                name: mat.name().map(|s| s.to_string()),
                base_color: [base[0], base[1], base[2], base[3]],
                metallic: pbr.metallic_factor(),
                roughness: pbr.roughness_factor(),
                emissive: [emissive[0], emissive[1], emissive[2]],
            }
        })
        .collect();

    let buf_refs: Vec<&[u8]> = buffers.iter().map(|b_opt| b_opt.as_deref().unwrap_or(&[])).collect();

    let mut parts = Vec::new();
    for gltf_mesh in gltf.meshes() {
        for (prim_idx, primitive) in gltf_mesh.primitives().enumerate() {
            let mesh_name = format!(
                "{}~{}_prim_{}",
                gltf_mesh.name().unwrap_or("mesh"),
                gltf_mesh.index(),
                prim_idx
            );
            let mesh = extract_mesh_from_primitive(&primitive, &buf_refs)?;
            let material = primitive.material();
            let mi = material.index().unwrap_or(0).min(materials.len().saturating_sub(1));
            let material_name = material.name().map(|s| s.to_string());
            let m = materials.get(mi);
            parts.push(GltfPart {
                name: gltf_mesh.name().unwrap_or("mesh").to_string(),
                mesh: mesh_name.clone(),
                material: material_name,
                base_color: m.map(|m| m.base_color).unwrap_or([0.8, 0.8, 0.8, 1.0]),
                metallic: m.map(|m| m.metallic).unwrap_or(0.0),
                roughness: m.map(|m| m.roughness).unwrap_or(1.0),
            });
            meshes.insert(mesh_name, mesh);
        }
    }

    let mut scenes = Vec::new();
    for gltf_scene in gltf.scenes() {
        let mut loaded_nodes = Vec::new();
        let mut node_stack: Vec<(usize, Option<usize>)> = Vec::new();
        for node in gltf_scene.nodes() {
            node_stack.push((node.index(), None));
        }
        while let Some((node_idx, parent_idx)) = node_stack.pop() {
            let gltf_node = gltf.nodes().nth(node_idx).unwrap();
            let (t, r, s) = gltf_node.transform().decomposed();
            let mesh_index = gltf_node.mesh().map(|m| m.index());
            let loaded_idx = loaded_nodes.len();
            loaded_nodes.push(LoadedNode {
                name: gltf_node.name().map(|s| s.to_string()),
                transform: Transform {
                    translation: t,
                    rotation: r,
                    scale: s,
                },
                mesh_index,
                children: Vec::new(),
            });
            if let Some(pi) = parent_idx {
                loaded_nodes[pi].children.push(loaded_idx);
            }
            for child in gltf_node.children() {
                node_stack.push((child.index(), Some(loaded_idx)));
            }
        }
        let root_count = gltf_scene.nodes().len();
        scenes.push(LoadedScene {
            name: gltf_scene.name().map(|s| s.to_string()),
            nodes: loaded_nodes,
            root_node_indices: (0..root_count).collect(),
        });
    }

    // Skins: joints (in skin order), parent links, rest heads and IBM.
    let mut node_parent: HashMap<usize, usize> = HashMap::new();
    for n in gltf.nodes() {
        for ch in n.children() {
            node_parent.insert(ch.index(), n.index());
        }
    }
    let mut skins = Vec::new();
    for skin in gltf.skins() {
        let joints_nodes: Vec<_> = skin.joints().collect();
        let mut node_to_joint: HashMap<usize, usize> = HashMap::new();
        for (j, node) in joints_nodes.iter().enumerate() {
            node_to_joint.insert(node.index(), j);
        }
        let mut joints = Vec::with_capacity(joints_nodes.len());
        for node in &joints_nodes {
            let mut head = [0.0f32; 3];
            let mut cur_idx = Some(node.index());
            let mut guard = 0;
            while let Some(ni) = cur_idx {
                if let Some(n) = gltf.nodes().nth(ni) {
                    let (t, _r, _s) = n.transform().decomposed();
                    head[0] += t[0];
                    head[1] += t[1];
                    head[2] += t[2];
                }
                cur_idx = node_parent.get(&ni).copied();
                guard += 1;
                if guard > 64 {
                    break;
                }
            }
            let parent = node_parent
                .get(&node.index())
                .and_then(|pni| node_to_joint.get(pni).copied());
            joints.push(LoadedJoint {
                name: node.name().unwrap_or("joint").to_string(),
                parent,
                rest_head: head,
            });
        }
        let reader = skin.reader(|buffer| buf_refs.get(buffer.index()).copied());
        let inverse_binds: Vec<[[f32; 4]; 4]> = reader
            .read_inverse_bind_matrices()
            .map(|it| it.collect())
            .unwrap_or_default();
        skins.push(LoadedSkin {
            name: skin.name().map(|s| s.to_string()),
            joints,
            inverse_binds,
        });
    }

    // Animations: resample every TRS channel to linear Euler keys at ANIM_SAMPLE_HZ.
    let mut node_names: HashMap<usize, String> = HashMap::new();
    for n in gltf.nodes() {
        node_names.insert(
            n.index(),
            n.name().map(|s| s.to_string()).unwrap_or_else(|| format!("node_{}", n.index())),
        );
    }
    let mut animations = Vec::new();
    for (ai, anim) in gltf.animations().enumerate() {
        let name = anim.name().map(|s| s.to_string()).unwrap_or_else(|| format!("anim_{}", ai));
        let mut length = 0.0f32;
        let mut tracks = Vec::new();
        for channel in anim.channels() {
            let target = channel.target();
            let path = match target.property() {
                gltf::animation::Property::Translation => AnimPath::T,
                gltf::animation::Property::Rotation => AnimPath::R,
                gltf::animation::Property::Scale => AnimPath::S,
                _ => continue,
            };
            let reader = channel.reader(|buffer| buf_refs.get(buffer.index()).copied());
            let Some(inputs) = reader.read_inputs() else { continue };
            let times: Vec<f32> = inputs.filter(|t| t.is_finite()).collect();
            if times.is_empty() {
                continue;
            }
            let Some(outputs) = reader.read_outputs() else { continue };
            let interp = channel.sampler().interpolation();
            let end = *times.last().unwrap_or(&0.0);
            let keys = sample_channel(path, interp, &times, outputs, end);
            if keys.is_empty() {
                continue;
            }
            length = length.max(end);
            let node = target.node();
            tracks.push(LoadedAnimTrack {
                node_index: node.index(),
                node_name: node_names
                    .get(&node.index())
                    .cloned()
                    .unwrap_or_else(|| format!("node_{}", node.index())),
                path,
                keys,
            });
        }
        animations.push(LoadedAnimation {
            name,
            length,
            tracks,
        });
    }

    Ok(LoadedGltf {
        meshes,
        parts,
        scenes,
        materials,
        skins,
        animations,
    })
}

// ---------------------------------------------------------------------------
// glTF animation sampling
// ---------------------------------------------------------------------------

fn sample_channel(
    path: AnimPath,
    interp: gltf::animation::Interpolation,
    times: &[f32],
    outputs: gltf::animation::util::ReadOutputs,
    end: f32,
) -> Vec<KeyframeVec3> {
    use gltf::animation::util::ReadOutputs;
    let steps = ((end.max(0.0) * ANIM_SAMPLE_HZ).ceil() as usize).max(1);
    let mut keys: Vec<KeyframeVec3> = Vec::with_capacity(steps + 1);
    let emit_t = |k: usize| -> f32 { ((k as f32) / ANIM_SAMPLE_HZ).min(end.max(0.0)) };
    match outputs {
        ReadOutputs::Translations(it) => {
            let vals: Vec<[f32; 3]> = it.map(|v| [v[0], v[1], v[2]]).collect();
            for k in 0..=steps {
                let t = emit_t(k);
                if let Some(v) = eval_vec3(interp, times, &vals, t) {
                    keys.push(KeyframeVec3 { t, v });
                }
            }
        }
        ReadOutputs::Scales(it) => {
            let vals: Vec<[f32; 3]> = it.map(|v| [v[0], v[1], v[2]]).collect();
            for k in 0..=steps {
                let t = emit_t(k);
                if let Some(v) = eval_vec3(interp, times, &vals, t) {
                    keys.push(KeyframeVec3 { t, v });
                }
            }
        }
        ReadOutputs::Rotations(it) => {
            let quats: Vec<[f32; 4]> = it.into_f32().map(|q| [q[0], q[1], q[2], q[3]]).collect();
            for k in 0..=steps {
                let t = emit_t(k);
                if let Some(q) = eval_quat(interp, times, &quats, t) {
                    let mut e = quat_to_euler(q);
                    // Keep Euler angles continuous across keys (no ±2π jumps).
                    if let Some(prev) = keys.last().map(|key| key.v) {
                        for c in 0..3 {
                            let d = e[c] - prev[c];
                            e[c] -= (d / std::f32::consts::TAU).round() * std::f32::consts::TAU;
                        }
                    }
                    keys.push(KeyframeVec3 { t, v: e });
                }
            }
        }
        _ => {
            let _ = path;
        }
    }
    keys
}

/// Segment index `i` with `times[i] <= t <= times[i + 1]` (clamped at the ends).
fn segment(times: &[f32], t: f32) -> (usize, f32) {
    let n = times.len();
    if n <= 1 || t <= times[0] {
        return (0, 0.0);
    }
    if t >= times[n - 1] {
        return (n - 2, 1.0);
    }
    let mut i = 0;
    while i + 2 < n && t > times[i + 1] {
        i += 1;
    }
    let span = (times[i + 1] - times[i]).max(1e-6);
    (i, ((t - times[i]) / span).clamp(0.0, 1.0))
}

fn lerp3(a: [f32; 3], b: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s, a[2] + (b[2] - a[2]) * s]
}

fn hermite(out0: [f32; 3], out1: [f32; 3], v0: [f32; 3], v1: [f32; 3], dt: f32, s: f32) -> [f32; 3] {
    let s2 = s * s;
    let s3 = s2 * s;
    let h00 = 2.0 * s3 - 3.0 * s2 + 1.0;
    let h10 = s3 - 2.0 * s2 + s;
    let h01 = -2.0 * s3 + 3.0 * s2;
    let h11 = s3 - s2;
    [
        h00 * v0[0] + h10 * dt * out0[0] + h01 * v1[0] + h11 * dt * out1[0],
        h00 * v0[1] + h10 * dt * out0[1] + h01 * v1[1] + h11 * dt * out1[1],
        h00 * v0[2] + h10 * dt * out0[2] + h01 * v1[2] + h11 * dt * out1[2],
    ]
}

fn eval_vec3(
    interp: gltf::animation::Interpolation,
    times: &[f32],
    vals: &[[f32; 3]],
    t: f32,
) -> Option<[f32; 3]> {
    if times.is_empty() || vals.is_empty() {
        return None;
    }
    match interp {
        gltf::animation::Interpolation::Step => {
            let mut idx = 0usize;
            for (i, tm) in times.iter().enumerate() {
                if *tm <= t {
                    idx = i;
                } else {
                    break;
                }
            }
            vals.get(idx.min(vals.len() - 1)).copied()
        }
        gltf::animation::Interpolation::Linear => {
            if times.len() == 1 || vals.len() < 2 {
                return Some(vals[0]);
            }
            let (i, s) = segment(times, t);
            let a = vals.get(i).copied()?;
            let b = vals.get(i + 1).copied()?;
            Some(lerp3(a, b, s))
        }
        gltf::animation::Interpolation::CubicSpline => {
            if times.len() == 1 {
                return vals.get(1).copied().or_else(|| vals.first().copied());
            }
            let (i, s) = segment(times, t);
            let out0 = vals.get(i * 3 + 2).copied()?;
            let v0 = vals.get(i * 3 + 1).copied()?;
            let in1 = vals.get((i + 1) * 3).copied()?;
            let v1 = vals.get((i + 1) * 3 + 1).copied()?;
            let dt = (times[i + 1] - times[i]).max(1e-6);
            Some(hermite(out0, in1, v0, v1, dt, s))
        }
    }
}

fn norm_quat(q: [f32; 4]) -> [f32; 4] {
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if l > 1e-12 {
        [q[0] / l, q[1] / l, q[2] / l, q[3] / l]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

fn slerp_quat(a: [f32; 4], b: [f32; 4], s: f32) -> [f32; 4] {
    let a = norm_quat(a);
    let mut b = norm_quat(b);
    let mut dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    if dot < 0.0 {
        dot = -dot;
        b = [-b[0], -b[1], -b[2], -b[3]];
    }
    if dot > 0.9995 {
        let q = [
            a[0] + (b[0] - a[0]) * s,
            a[1] + (b[1] - a[1]) * s,
            a[2] + (b[2] - a[2]) * s,
            a[3] + (b[3] - a[3]) * s,
        ];
        return norm_quat(q);
    }
    let theta = dot.clamp(-1.0, 1.0).acos();
    let sin_t = theta.sin().max(1e-6);
    let w0 = ((1.0 - s) * theta).sin() / sin_t;
    let w1 = (s * theta).sin() / sin_t;
    [
        a[0] * w0 + b[0] * w1,
        a[1] * w0 + b[1] * w1,
        a[2] * w0 + b[2] * w1,
        a[3] * w0 + b[3] * w1,
    ]
}

fn hermite_quat(q_out0: [f32; 4], q_in1: [f32; 4], q0: [f32; 4], q1: [f32; 4], dt: f32, s: f32) -> [f32; 4] {
    let mut out = [0.0f32; 4];
    for c in 0..4 {
        let v0 = [q0[c], 0.0, 0.0];
        let v1 = [q1[c], 0.0, 0.0];
        let m0 = [q_out0[c], 0.0, 0.0];
        let m1 = [q_in1[c], 0.0, 0.0];
        out[c] = hermite(m0, m1, v0, v1, dt, s)[0];
    }
    norm_quat(out)
}

fn eval_quat(
    interp: gltf::animation::Interpolation,
    times: &[f32],
    vals: &[[f32; 4]],
    t: f32,
) -> Option<[f32; 4]> {
    if times.is_empty() || vals.is_empty() {
        return None;
    }
    match interp {
        gltf::animation::Interpolation::Step => {
            let mut idx = 0usize;
            for (i, tm) in times.iter().enumerate() {
                if *tm <= t {
                    idx = i;
                } else {
                    break;
                }
            }
            vals.get(idx.min(vals.len() - 1)).copied()
        }
        gltf::animation::Interpolation::Linear => {
            if times.len() == 1 || vals.len() < 2 {
                return Some(vals[0]);
            }
            let (i, s) = segment(times, t);
            let a = vals.get(i).copied()?;
            let b = vals.get(i + 1).copied()?;
            Some(slerp_quat(a, b, s))
        }
        gltf::animation::Interpolation::CubicSpline => {
            if times.len() == 1 {
                return vals.get(1).copied().or_else(|| vals.first().copied());
            }
            let (i, s) = segment(times, t);
            let out0 = vals.get(i * 3 + 2).copied()?;
            let v0 = vals.get(i * 3 + 1).copied()?;
            let in1 = vals.get((i + 1) * 3).copied()?;
            let v1 = vals.get((i + 1) * 3 + 1).copied()?;
            let dt = (times[i + 1] - times[i]).max(1e-6);
            Some(hermite_quat(out0, in1, v0, v1, dt, s))
        }
    }
}

/// Quaternion `[x, y, z, w]` → Euler `[pitch, yaw, roll]` matching the renderer:
/// `R = Rz(roll) * Ry(yaw) * Rx(pitch)` (same as `apply_rot` in `renderer_gpu`).
pub fn quat_to_euler(q: [f32; 4]) -> [f32; 3] {
    let q = norm_quat(q);
    let (x, y, z, w) = (q[0] as f64, q[1] as f64, q[2] as f64, q[3] as f64);
    let r00 = 1.0 - 2.0 * (y * y + z * z);
    let r10 = 2.0 * (x * y + z * w);
    let r20 = 2.0 * (x * z - y * w);
    let r21 = 2.0 * (y * z + x * w);
    let r22 = 1.0 - 2.0 * (x * x + y * y);
    let ry = (-r20).clamp(-1.0, 1.0).asin();
    let cy = ry.cos();
    let (rx, rz) = if cy.abs() > 1e-6 {
        (r21.atan2(r22), r10.atan2(r00))
    } else {
        let r11 = 1.0 - 2.0 * (x * x + z * z);
        let r12 = 2.0 * (y * z - x * w);
        ((-r12).atan2(r11), 0.0)
    };
    [rx as f32, ry as f32, rz as f32]
}

/// Euler `[pitch, yaw, roll]` (renderer order) → quaternion `[x, y, z, w]`.
pub fn euler_to_quat(e: [f32; 3]) -> [f32; 4] {
    let (sx, cx) = (e[0] * 0.5).sin_cos();
    let (sy, cy) = (e[1] * 0.5).sin_cos();
    let (sz, cz) = (e[2] * 0.5).sin_cos();
    // q = qz * qy * qx
    let qx = [sx, 0.0, 0.0, cx];
    let qy = [0.0, sy, 0.0, cy];
    let qz = [0.0, 0.0, sz, cz];
    mul_quat(qz, mul_quat(qy, qx))
}

fn mul_quat(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn extract_mesh_from_primitive(primitive: &gltf::Primitive, buffers: &[&[u8]]) -> Result<Mesh, String> {
    let reader = primitive.reader(|buffer| buffers.get(buffer.index()).copied());
    let positions: Vec<[f32; 3]> = reader
        .read_positions()
        .ok_or_else(|| "No positions in primitive".to_string())?
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    let indices_flat: Vec<u32> = if let Some(idx_iter) = reader.read_indices() {
        idx_iter.into_u32().collect()
    } else {
        (0..positions.len() as u32).collect()
    };
    let indices: Vec<[u32; 3]> = indices_flat
        .chunks(3)
        .filter_map(|c| if c.len() == 3 { Some([c[0], c[1], c[2]]) } else { None })
        .collect();
    let normals: Vec<[f32; 3]> = if let Some(it) = reader.read_normals() {
        it.map(|n| [n[0], n[1], n[2]]).collect()
    } else {
        compute_vertex_normals(&positions, &indices)
    };
    let uvs: Vec<[f32; 2]> = if let Some(it) = reader.read_tex_coords(0) {
        it.into_f32().map(|u| [u[0], u[1]]).collect()
    } else {
        vec![[0.0, 0.0]; positions.len()]
    };
    let joints: Vec<[u16; 4]> = reader
        .read_joints(0)
        .map(|j| j.into_u16().map(|q| [q[0], q[1], q[2], q[3]]).collect())
        .unwrap_or_default();
    let weights: Vec<[f32; 4]> = reader
        .read_weights(0)
        .map(|w| w.into_f32().map(|q| [q[0], q[1], q[2], q[3]]).collect())
        .unwrap_or_default();
    Ok(Mesh {
        positions,
        indices,
        normals,
        uvs,
        joints,
        weights,
    })
}

fn compute_vertex_normals(pos: &[[f32; 3]], tris: &[[u32; 3]]) -> Vec<[f32; 3]> {
    let mut acc = vec![[0.0f32; 3]; pos.len()];
    for tri in tris {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if i0 >= pos.len() || i1 >= pos.len() || i2 >= pos.len() {
            continue;
        }
        let p0 = pos[i0];
        let p1 = pos[i1];
        let p2 = pos[i2];
        let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
        let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
        let n = cross(e1, e2);
        for &i in &[i0, i1, i2] {
            acc[i] = add(acc[i], n);
        }
    }
    acc.into_iter().map(normalize).collect()
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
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
        [0.0, 1.0, 0.0]
    }
}

fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let mut result = Vec::new();
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for c in input.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b'=') {
        let Some(val) = alphabet.iter().position(|a| *a == c).map(|p| p as u32) else {
            continue;
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            result.push((buf >> bits) as u8);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn base64_roundtrip_simple() {
        let out = base64_decode("AQIDBA==").unwrap();
        assert_eq!(out, vec![1, 2, 3, 4]);
    }

    fn b64(data: &[u8]) -> String {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in data.chunks(3) {
            let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
            let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
            out.push(A[((n >> 18) & 63) as usize] as char);
            out.push(A[((n >> 12) & 63) as usize] as char);
            out.push(if chunk.len() > 1 { A[((n >> 6) & 63) as usize] as char } else { '=' });
            out.push(if chunk.len() > 2 { A[(n & 63) as usize] as char } else { '=' });
        }
        out
    }

    fn float_bytes(vals: &[f32]) -> Vec<u8> {
        vals.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn doc(buf: &[u8], views: serde_json::Value, accessors: serde_json::Value, channels: serde_json::Value, samplers: serde_json::Value) -> String {
        json!({
            "asset": {"version": "2.0"},
            "nodes": [{"name": "bone_a"}, {"name": "bone_b"}],
            "scenes": [{"nodes": [0, 1]}],
            "scene": 0,
            "buffers": [{"byteLength": buf.len(), "uri": format!("data:application/octet-stream;base64,{}", b64(buf))}],
            "bufferViews": views,
            "accessors": accessors,
            "animations": [{"name": "test_anim", "channels": channels, "samplers": samplers}]
        })
        .to_string()
    }

    #[test]
    fn animation_channels_resampled_to_linear_euler_keys() {
        // 0..8: times [0,1]; 8..32: translation; 32..64: rotation (identity -> 90 deg Y);
        // 64..88: scale; 88..96: step times; 96..120: step translation.
        let sy = (std::f32::consts::FRAC_PI_4).sin();
        let cy = (std::f32::consts::FRAC_PI_4).cos();
        let mut buf = Vec::new();
        buf.extend(float_bytes(&[0.0, 1.0]));
        buf.extend(float_bytes(&[0.0, 0.0, 0.0, 2.0, 4.0, 6.0]));
        buf.extend(float_bytes(&[0.0, 0.0, 0.0, 1.0, 0.0, sy, 0.0, cy]));
        buf.extend(float_bytes(&[1.0, 1.0, 1.0, 2.0, 2.0, 2.0]));
        buf.extend(float_bytes(&[0.0, 1.0]));
        buf.extend(float_bytes(&[0.0, 0.0, 0.0, 9.0, 9.0, 9.0]));
        assert_eq!(buf.len(), 120);
        let views = json!([
            {"buffer": 0, "byteOffset": 0, "byteLength": 8},
            {"buffer": 0, "byteOffset": 8, "byteLength": 24},
            {"buffer": 0, "byteOffset": 32, "byteLength": 32},
            {"buffer": 0, "byteOffset": 64, "byteLength": 24},
            {"buffer": 0, "byteOffset": 88, "byteLength": 8},
            {"buffer": 0, "byteOffset": 96, "byteLength": 24}
        ]);
        let accessors = json!([
            {"bufferView": 0, "componentType": 5126, "count": 2, "type": "SCALAR", "min": [0.0], "max": [1.0]},
            {"bufferView": 1, "componentType": 5126, "count": 2, "type": "VEC3"},
            {"bufferView": 2, "componentType": 5126, "count": 2, "type": "VEC4"},
            {"bufferView": 3, "componentType": 5126, "count": 2, "type": "VEC3"},
            {"bufferView": 4, "componentType": 5126, "count": 2, "type": "SCALAR", "min": [0.0], "max": [1.0]},
            {"bufferView": 5, "componentType": 5126, "count": 2, "type": "VEC3"}
        ]);
        let channels = json!([
            {"sampler": 0, "target": {"node": 0, "path": "translation"}},
            {"sampler": 1, "target": {"node": 0, "path": "rotation"}},
            {"sampler": 2, "target": {"node": 0, "path": "scale"}},
            {"sampler": 3, "target": {"node": 1, "path": "translation"}}
        ]);
        let samplers = json!([
            {"input": 0, "output": 1, "interpolation": "LINEAR"},
            {"input": 0, "output": 2, "interpolation": "LINEAR"},
            {"input": 0, "output": 3, "interpolation": "LINEAR"},
            {"input": 4, "output": 5, "interpolation": "STEP"}
        ]);
        let text = doc(&buf, views, accessors, channels, samplers);
        let g = load_gltf_from_bytes(text.as_bytes(), None).expect("gltf with animation");
        assert_eq!(g.animations.len(), 1);
        let a = &g.animations[0];
        assert_eq!(a.name, "test_anim");
        assert!((a.length - 1.0).abs() < 1e-5, "length {}", a.length);
        assert_eq!(a.tracks.len(), 4, "translation + rotation + scale + step translation");
        // 0..=1 s at 30 Hz -> 31 keys per track.
        for t in &a.tracks {
            assert_eq!(t.keys.len(), 31, "keys at 30 Hz: {}", t.keys.len());
        }
        let t0 = a.tracks.iter().find(|t| t.node_index == 0 && matches!(t.path, AnimPath::T)).unwrap();
        assert_eq!(t0.node_name, "bone_a");
        let at = |tr: &LoadedAnimTrack, time: f32| -> [f32; 3] {
            tr.keys.iter().find(|k| (k.t - time).abs() < 1e-4).expect("key at time").v
        };
        assert_eq!(at(t0, 0.0), [0.0, 0.0, 0.0]);
        assert_eq!(at(t0, 0.5), [1.0, 2.0, 3.0]);
        assert_eq!(at(t0, 1.0), [2.0, 4.0, 6.0]);
        let r0 = a.tracks.iter().find(|t| matches!(t.path, AnimPath::R)).unwrap();
        let ry_mid = at(r0, 0.5)[1];
        assert!((ry_mid - std::f32::consts::FRAC_PI_4).abs() < 1e-3, "slerp midpoint yaw: {}", ry_mid);
        assert!(at(r0, 0.5)[0].abs() < 1e-3 && at(r0, 0.5)[2].abs() < 1e-3);
        let ry_end = at(r0, 1.0)[1];
        assert!((ry_end - std::f32::consts::FRAC_PI_2).abs() < 1e-3, "slerp end yaw: {}", ry_end);
        let s0 = a.tracks.iter().find(|t| matches!(t.path, AnimPath::S)).unwrap();
        assert_eq!(at(s0, 0.5), [1.5, 1.5, 1.5]);
        let step = a.tracks.iter().find(|t| t.node_index == 1).unwrap();
        assert_eq!(step.node_name, "bone_b");
        assert_eq!(at(step, 0.5), [0.0, 0.0, 0.0]);
        assert_eq!(at(step, 1.0), [9.0, 9.0, 9.0]);
        // Conversion to engine clips: track node ids via resolver, modes Set, looping flag.
        let clip = a.to_clip("renamed", true, |i, n| format!("bone{}:{}", i, n));
        assert_eq!(clip.name, "renamed");
        assert!(clip.looping);
        assert_eq!(clip.tracks.len(), 4);
        assert!(clip.tracks.iter().any(|t| t.node_id == "bone1:bone_b"));
        let clips = g.animation_clips(false);
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0].tracks[0].node_id, "bone_a");
        assert!(!clips[0].looping);
        assert!(matches!(clips[0].tracks[0].mode, BlendMode::Set));
    }

    #[test]
    fn cubic_spline_channel_is_hermite_evaluated() {
        // times [0, 1]; CUBICSPLINE values: key0 (in=0, v=0, out=(2,0,0)), key1 (in=0, v=0, out=0).
        let mut buf = Vec::new();
        buf.extend(float_bytes(&[0.0, 1.0]));
        buf.extend(float_bytes(&[
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0,
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        ]));
        let views = json!([
            {"buffer": 0, "byteOffset": 0, "byteLength": 8},
            {"buffer": 0, "byteOffset": 8, "byteLength": 72}
        ]);
        let accessors = json!([
            {"bufferView": 0, "componentType": 5126, "count": 2, "type": "SCALAR", "min": [0.0], "max": [1.0]},
            {"bufferView": 1, "componentType": 5126, "count": 6, "type": "VEC3"}
        ]);
        let channels = json!([{"sampler": 0, "target": {"node": 0, "path": "translation"}}]);
        let samplers = json!([{"input": 0, "output": 1, "interpolation": "CUBICSPLINE"}]);
        let text = doc(&buf, views, accessors, channels, samplers);
        let g = load_gltf_from_bytes(text.as_bytes(), None).expect("cubic gltf");
        let tr = &g.animations[0].tracks[0];
        let at = |time: f32| tr.keys.iter().find(|k| (k.t - time).abs() < 1e-4).unwrap().v;
        assert_eq!(at(0.0), [0.0, 0.0, 0.0]);
        // Hermite h10 at s=0.5 is 0.125; tangent (2,0,0) over dt=1 -> x = 0.25.
        let mid = at(0.5);
        assert!((mid[0] - 0.25).abs() < 1e-4, "cubic midpoint: {:?}", mid);
        assert!(mid[1].abs() < 1e-5 && mid[2].abs() < 1e-5);
        assert_eq!(at(1.0), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn euler_quat_roundtrip_renderer_order() {
        for e in [
            [0.2f32, -0.4, 0.3],
            [0.5, 0.0, 0.0],
            [0.0, 1.2, 0.0],
            [0.0, 0.0, -0.7],
            [0.3, 1.1, 0.6],
            [-0.4, -0.9, 1.3],
        ] {
            let q = euler_to_quat(e);
            let back = quat_to_euler(q);
            for c in 0..3 {
                assert!((back[c] - e[c]).abs() < 1e-4, "euler {:?} -> quat {:?} -> {:?}", e, q, back);
            }
        }
        // Pure quaternion rotates +X → +Z for +90° yaw (renderer convention).
        let q = euler_to_quat([0.0, std::f32::consts::FRAC_PI_2, 0.0]);
        let e = quat_to_euler(q);
        assert!((e[1] - std::f32::consts::FRAC_PI_2).abs() < 1e-4 && e[0].abs() < 1e-4 && e[2].abs() < 1e-4);
    }
}
