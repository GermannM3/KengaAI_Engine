//! GLB/GLTF 2.0 model loader for the Kenga engine (MIT), adapted for NEPTUNE.
//!
//! Loads `.glb` binaries or `.gltf` JSON (with embedded base64, GLB BIN chunk or
//! external `.bin` file buffers) into `engine_core::Mesh` primitives, materials
//! and scene nodes. Textures/skins are ignored (the renderer uses its own
//! material texture arrays keyed by material name).

use engine_core::Mesh;
use gltf::Gltf;
use std::collections::HashMap;
use std::path::Path;

pub struct LoadedGltf {
    /// Primitives by key `"<mesh name>_prim_<n>"`.
    pub meshes: HashMap<String, Mesh>,
    /// One entry per primitive in file order (with material info).
    pub parts: Vec<GltfPart>,
    pub scenes: Vec<LoadedScene>,
    pub materials: Vec<LoadedMaterial>,
    /// Skins (joints, hierarchy and inverse bind matrices) for skinned meshes.
    pub skins: Vec<LoadedSkin>,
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

    Ok(LoadedGltf {
        meshes,
        parts,
        scenes,
        materials,
        skins,
    })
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

    #[test]
    fn base64_roundtrip_simple() {
        let out = base64_decode("AQIDBA==").unwrap();
        assert_eq!(out, vec![1, 2, 3, 4]);
    }
}
