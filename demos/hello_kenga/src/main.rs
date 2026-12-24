//! Hello Kenga: the smallest useful KengaAI Engine program.
//!
//! Builds a scene in code (a lit floor, a metal cube and a glowing marker),
//! renders one 1280×720 frame offscreen with `renderer_gpu` (dynamic point
//! light + SSAO enabled) and falls back to the CPU `renderer_soft` rasterizer
//! when no GPU is available. Writes a binary PPM (`hello_kenga.ppm` in the CWD
//! or the path given as the first CLI argument).
//!
//! Run: `cargo run --release -p hello_kenga --offline`

use engine_core::{Assets, Mesh, Node, Scene};
use renderer_gpu::{GpuConfig, GpuRenderer, PointLight, OUT_H, OUT_W};

fn box_mesh() -> Mesh {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();
    // Six faces of a unit cube centred at the origin.
    let faces: [([f32; 3], [f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 1.0]),
        ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 1.0, 0.0]),
        ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [0.0, 1.0, 1.0]),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 1.0]),
    ];
    for (n, u, v, _uv) in faces {
        let b = positions.len() as u32;
        let verts = [
            [-u[0] - v[0] + n[0], -u[1] - v[1] + n[1], -u[2] - v[2] + n[2]],
            [u[0] - v[0] + n[0], u[1] - v[1] + n[1], u[2] - v[2] + n[2]],
            [u[0] + v[0] + n[0], u[1] + v[1] + n[1], u[2] + v[2] + n[2]],
            [-u[0] + v[0] + n[0], -u[1] + v[1] + n[1], -u[2] + v[2] + n[2]],
        ];
        for p in verts {
            positions.push([p[0] * 0.5, p[1] * 0.5, p[2] * 0.5]);
            normals.push(n);
        }
        uvs.extend_from_slice(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        indices.extend_from_slice(&[[b, b + 1, b + 2], [b, b + 2, b + 3]]);
    }
    Mesh {
        positions,
        indices,
        normals,
        uvs,
        joints: Vec::new(),
        weights: Vec::new(),
    }
}

fn node(id: &str, mesh: Option<&str>, t: [f32; 3], r: [f32; 3], s: [f32; 3]) -> Node {
    Node {
        id: id.to_string(),
        name: id.to_string(),
        parent: None,
        t,
        r,
        s,
        mesh: mesh.map(|m| m.to_string()),
        mesh_ref: None,
        skin: None,
    }
}

fn sky_pixels() -> Vec<u32> {
    let mut px = Vec::with_capacity((OUT_W * OUT_H) as usize);
    for y in 0..OUT_H {
        let t = y as f32 / OUT_H as f32;
        let r = (12.0 + 30.0 * t) as u32;
        let g = (18.0 + 64.0 * t) as u32;
        let b = (46.0 + 110.0 * t) as u32;
        for _ in 0..OUT_W {
            px.push(0xFF00_0000 | (r << 16) | (g << 8) | b);
        }
    }
    px
}

fn write_ppm(path: &str, pixels: &[u32]) -> std::io::Result<()> {
    let mut out = Vec::with_capacity(pixels.len() * 3 + 32);
    out.extend_from_slice(format!("P6\n{} {}\n255\n", OUT_W, OUT_H).as_bytes());
    for &p in pixels {
        out.push(((p >> 16) & 0xFF) as u8);
        out.push(((p >> 8) & 0xFF) as u8);
        out.push((p & 0xFF) as u8);
    }
    std::fs::write(path, out)
}

fn main() {
    let out_path = std::env::args().nth(1).unwrap_or_else(|| "hello_kenga.ppm".to_string());

    // 1) Assets: one unit cube mesh, drawn three times with different materials.
    let mut assets = Assets::default();
    assets.meshes.insert("cube".to_string(), box_mesh());

    // 2) Scene: node ids carry the material style (K<mat>_<rrggbb>_<name>_<uid>),
    //    plain "camera" and "light" nodes define the view and the sun direction.
    let scene = Scene::from_nodes(vec![
        node("root", None, [0.0; 3], [0.0; 3], [1.0; 3]),
        node("camera", None, [4.0, 3.0, 6.0], [-0.39, 0.588, 0.0], [1.0; 3]),
        node("light", None, [0.0, 30.0, 0.0], [-0.8, 0.5, 0.0], [1.0; 3]),
        node("K5_2a3a52_floor_0", Some("cube"), [0.0, -0.6, 0.0], [0.0; 3], [14.0, 0.2, 14.0]),
        node("K1_d06030_cube_1", Some("cube"), [0.0, 0.4, 0.0], [0.0, 0.6, 0.0], [1.4; 3]),
        node("K3_40e0d0_marker_2", Some("cube"), [1.6, 0.15, 1.3], [0.0, 0.4, 0.0], [0.35, 1.5, 0.35]),
    ]);

    // 3) Renderer config: dynamic point light near the cube, SSAO and LOD on.
    let cfg = GpuConfig {
        quality: 2,
        point_lights: vec![PointLight {
            pos: [1.6, 1.6, 1.3],
            color: [0.4, 0.95, 1.0],
            intensity: 6.0,
            radius: 8.0,
        }],
        ..GpuConfig::default()
    };
    let sky = sky_pixels();

    match GpuRenderer::new() {
        Ok(mut gpu) => {
            println!("[hello_kenga] GPU backend: {} ({})", gpu.adapter_name, gpu.backend);
            match gpu.render(&scene, &assets, 0, &sky, &cfg) {
                Ok(frame) => {
                    if let Err(e) = write_ppm(&out_path, frame) {
                        eprintln!("[hello_kenga] не удалось записать {}: {e}", out_path);
                    } else {
                        println!("[hello_kenga] saved {out_path}");
                    }
                    println!(
                        "[hello_kenga] rendered 1 frame: instances={} lod_culled={} gpu={:.2} ms",
                        gpu.last_instances, gpu.last_lod_culled, gpu.last_ms
                    );
                }
                Err(e) => eprintln!("[hello_kenga] GPU render failed: {e}"),
            }
        }
        Err(e) => {
            println!("[hello_kenga] GPU недоступен ({e}) — рендер на CPU (renderer_soft)");
            let (w, h) = (640u32, 360u32);
            let bg = vec![0xFF20_3a5au32; (w * h) as usize];
            let mut out = vec![0u32; (w * h) as usize];
            let mut buffers = renderer_soft::RenderBuffers::new();
            let rcfg = renderer_soft::RenderConfig::default();
            renderer_soft::render_scene_argb_over(&scene, &assets, w, h, 1, &bg, &mut out, &mut buffers, &rcfg);
            // Nearest-neighbour upscale to 1280×720 for the PPM.
            let (wu, hu) = (w as usize, h as usize);
            let mut full = Vec::with_capacity((OUT_W * OUT_H) as usize);
            for y in 0..OUT_H as usize {
                for x in 0..OUT_W as usize {
                    full.push(out[(y * hu / OUT_H as usize) * wu + (x * wu / OUT_W as usize)]);
                }
            }
            if let Err(e) = write_ppm(&out_path, &full) {
                eprintln!("[hello_kenga] не удалось записать {}: {e}", out_path);
            } else {
                println!("[hello_kenga] saved {out_path} (CPU)");
            }
        }
    }
}
