use engine_core::{
    AnimPath,
    AnimationClip,
    AnimationPlayer,
    AnimationTrack,
    AssetKind,
    AssetRef,
    Assets,
    BlendMode,
    Body2D,
    KeyframeVec3,
    Mesh,
    Node,
    Scene,
};
use renderer_soft::{render_scene_argb_into_with_buffers, RenderBuffers};
use minifb::{Key, Window, WindowOptions};
use std::time::{Duration, Instant};

const W: usize = 640;
const H: usize = 480;
const HINT_DURATION: f32 = 5.0;
const SAVE_PATH: &str = "scene_saved.json";

struct InputState {
    w: bool,
    a: bool,
    s: bool,
    d: bool,
    space: bool,
    shift: bool,
    p: bool,
    r: bool,
    save: bool,
    load: bool,
    spawn: bool,
    jump: bool,
    crouch: bool,
    lie: bool,
}

impl InputState {
    fn new() -> Self {
        Self {
            w: false,
            a: false,
            s: false,
            d: false,
            space: false,
            shift: false,
            p: false,
            r: false,
            save: false,
            load: false,
            spawn: false,
            jump: false,
            crouch: false,
            lie: false,
        }
    }

    fn update(&mut self, window: &Window) {
        self.w = window.is_key_down(Key::W);
        self.a = window.is_key_down(Key::A);
        self.s = window.is_key_down(Key::S);
        self.d = window.is_key_down(Key::D);
        self.space = window.is_key_down(Key::Space);
        self.shift = window.is_key_down(Key::LeftShift) || window.is_key_down(Key::RightShift);
        self.p = window.is_key_pressed(Key::P, minifb::KeyRepeat::No);
        self.r = window.is_key_pressed(Key::R, minifb::KeyRepeat::No);
        self.save = window.is_key_pressed(Key::F5, minifb::KeyRepeat::No);
        self.load = window.is_key_pressed(Key::F9, minifb::KeyRepeat::No);
        self.spawn = window.is_key_pressed(Key::B, minifb::KeyRepeat::No);
        self.jump = window.is_key_pressed(Key::E, minifb::KeyRepeat::No);
        self.crouch = window.is_key_pressed(Key::C, minifb::KeyRepeat::No);
        self.lie = window.is_key_pressed(Key::Z, minifb::KeyRepeat::No);
    }
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum Posture {
    Stand,
    Crouch,
    Lie,
}

struct GameState {
    player_hp: f32,
    player_max: f32,
    player_inv_timer: f32,
    attack_cooldown: f32,
    dash_cooldown: f32,
    dash_duration: f32,
    attack_timer: f32,
    jump_timer: f32,
    jump_duration: f32,
    posture: Posture,
    score: u32,
    wave: u32,
    enemies: Vec<Enemy>,
    coins: Vec<Coin>,
    coins_collected: u32,
    coins_total: u32,
    paused: bool,
    last_frame: Instant,
    fps: u32,
    frame_count: u32,
    last_fps_update: Instant,
    frame_ms: f32,
    avg_frame_ms: f32,
    hint_timer: f32,
    player_body: Body2D,
    player_body_default: Body2D,
    anim_player: AnimationPlayer,
    active_clip: String,
    env_time: f32,
    shrines: Vec<usize>,
    hazards: Vec<usize>,
    torches: Vec<usize>,
    crystals: Vec<usize>,
    banners: Vec<usize>,
    gates: Vec<usize>,
    relic_node: Option<usize>,
    gate_open: bool,
}

impl GameState {
    fn new(scene: &Scene) -> Self {
        let mut body = Body2D::new([0.0, 0.0], 0.55, 1.0);
        body.restitution = 0.35;
        body.damping = 0.90;
        Self {
            player_hp: 100.0,
            player_max: 100.0,
            player_inv_timer: 0.0,
            attack_cooldown: 0.0,
            dash_cooldown: 0.0,
            dash_duration: 0.0,
            attack_timer: 0.0,
            jump_timer: 0.0,
            jump_duration: 0.6,
            posture: Posture::Stand,
            score: 0,
            wave: 0,
            enemies: vec![],
            coins: vec![],
            coins_collected: 0,
            coins_total: 0,
            paused: false,
            last_frame: Instant::now(),
            fps: 0,
            frame_count: 0,
            last_fps_update: Instant::now(),
            frame_ms: 0.0,
            avg_frame_ms: 0.0,
            hint_timer: HINT_DURATION,
            player_body: body,
            player_body_default: body,
            anim_player: AnimationPlayer::new(scene, "idle"),
            active_clip: "idle".to_string(),
            env_time: 0.0,
            shrines: Vec::new(),
            hazards: Vec::new(),
            torches: Vec::new(),
            crystals: Vec::new(),
            banners: Vec::new(),
            gates: Vec::new(),
            relic_node: None,
            gate_open: false,
        }
    }

    fn reset(&mut self) {
        self.player_hp = self.player_max;
        self.player_inv_timer = 0.0;
        self.attack_cooldown = 0.0;
        self.dash_cooldown = 0.0;
        self.dash_duration = 0.0;
        self.attack_timer = 0.0;
        self.jump_timer = 0.0;
        self.posture = Posture::Stand;
        self.score = 0;
        self.wave = 0;
        self.enemies.clear();
        self.coins.clear();
        self.coins_collected = 0;
        self.coins_total = 0;
        self.paused = false;
        self.hint_timer = HINT_DURATION;
        self.player_body = self.player_body_default;
        self.anim_player.time = 0.0;
        self.anim_player.enabled = true;
        self.anim_player.clip = "idle".to_string();
        self.active_clip = "idle".to_string();
        self.env_time = 0.0;
        self.relic_node = None;
        self.gate_open = false;
    }
}

#[derive(Clone)]
struct Enemy {
    node_idx: usize,
    hp: f32,
    speed: f32,
    damage: f32,
    body: Body2D,
    is_boss: bool,
}

#[derive(Clone)]
struct Coin {
    node_idx: usize,
    value: u32,
}

struct Texture {
    width: u32,
    height: u32,
    data: Vec<u32>, // ARGB format
}

struct TextureManager {
    textures: std::collections::HashMap<String, Texture>,
}

impl TextureManager {
    fn new() -> Self {
        Self {
            textures: std::collections::HashMap::new(),
        }
    }

    fn load_texture(&mut self, name: &str, path: &str) -> Result<(), String> {
        match image::open(path) {
            Ok(img) => {
                let rgba_img = img.to_rgba8();
                let (width, height) = rgba_img.dimensions();
                let mut data = Vec::with_capacity((width * height) as usize);
                for pixel in rgba_img.pixels() {
                    let rgba = pixel.0;
                    let argb = ((rgba[3] as u32) << 24) | ((rgba[0] as u32) << 16) | ((rgba[1] as u32) << 8) | (rgba[2] as u32);
                    data.push(argb);
                }
                self.textures.insert(name.to_string(), Texture {
                    width,
                    height,
                    data,
                });
                Ok(())
            }
            Err(e) => Err(format!("Failed to load texture {}: {}", path, e)),
        }
    }

    fn add_texture(&mut self, name: &str, texture: Texture) {
        self.textures.insert(name.to_string(), texture);
    }

    fn get_texture(&self, name: &str) -> Option<&Texture> {
        self.textures.get(name)
    }
}

fn new_scene() -> Scene {
    Scene::load_json_str("[]")
}

fn add_node(scene: &mut Scene, node: Node) -> usize {
    scene.nodes.push(node);
    scene.rebuild_indices();
    scene.nodes.len() - 1
}

fn ensure_core_nodes(scene: &mut Scene) -> (usize, usize) {
    let camera_idx = if let Some(idx) = scene.find("camera") {
        idx
    } else {
        add_node(scene, make_camera_node("camera", [0.0, 7.0, -8.0]))
    };
    let player_idx = if let Some(idx) = scene.find("player") {
        idx
    } else {
        add_node(
            scene,
            make_mesh_node("player", "Player", [0.0, 0.5, 0.0], "player_capsule"),
        )
    };
    if scene.find("player_torso").is_none() {
        add_player_rig(scene);
        add_player_animations(scene);
    }
    (player_idx, camera_idx)
}

fn make_unique_id(scene: &Scene, prefix: &str) -> String {
    let mut i = scene.nodes.len();
    loop {
        let id = format!("{}_{}", prefix, i);
        if scene.find(&id).is_none() {
            return id;
        }
        i += 1;
    }
}

fn spawn_prefab_cube(scene: &mut Scene, pos: [f32; 3]) -> usize {
    let id = make_unique_id(scene, "prefab_cube");
    let mut node = make_mesh_node(&id, "PrefabCube", pos, "limb_box");
    node.s = [2.0, 2.0, 2.0];
    add_node(scene, node)
}

fn ensure_ground(scene: &mut Scene) -> usize {
    if let Some(idx) = scene.find("ground") {
        idx
    } else {
        add_node(scene, make_mesh_node("ground", "Ground", [0.0, 0.0, 0.0], "ground_plane"))
    }
}

fn ensure_node(scene: &mut Scene, id: &str, make: impl FnOnce() -> Node) -> usize {
    if let Some(idx) = scene.find(id) {
        idx
    } else {
        add_node(scene, make())
    }
}

fn make_light_node(id: &str, pos: [f32; 3], rot: [f32; 3]) -> Node {
    Node {
        id: id.to_string(),
        name: id.to_string(),
        parent: None,
        t: pos,
        r: rot,
        s: [1.0, 1.0, 1.0],
        mesh: None,
        mesh_ref: None,
        skin: None,
    }
}

fn setup_arena(scene: &mut Scene, game: &mut GameState) {
    ensure_node(scene, "light", || make_light_node("light", [0.0, 7.0, 4.0], [-0.9, 0.7, 0.0]));
    ensure_node(scene, "arena_floor", || {
        let mut node = make_mesh_node("arena_floor", "ArenaFloor", [0.0, -0.05, 0.0], "arena_floor");
        node.s = [1.0, 1.0, 1.0];
        node
    });

    ensure_node(scene, "wall_n", || {
        let mut node = make_mesh_node("wall_n", "WallN", [0.0, 1.2, 11.5], "arena_wall");
        node.s = [24.0, 2.4, 0.8];
        node
    });
    ensure_node(scene, "wall_s", || {
        let mut node = make_mesh_node("wall_s", "WallS", [0.0, 1.2, -11.5], "arena_wall");
        node.s = [24.0, 2.4, 0.8];
        node
    });
    ensure_node(scene, "wall_e", || {
        let mut node = make_mesh_node("wall_e", "WallE", [11.5, 1.2, 0.0], "arena_wall");
        node.s = [0.8, 2.4, 24.0];
        node
    });
    ensure_node(scene, "wall_w", || {
        let mut node = make_mesh_node("wall_w", "WallW", [-11.5, 1.2, 0.0], "arena_wall");
        node.s = [0.8, 2.4, 24.0];
        node
    });

    ensure_node(scene, "tower_ne", || {
        let mut node = make_mesh_node("tower_ne", "TowerNE", [9.5, 2.4, 9.5], "tower");
        node.s = [1.2, 3.6, 1.2];
        node
    });
    ensure_node(scene, "tower_nw", || {
        let mut node = make_mesh_node("tower_nw", "TowerNW", [-9.5, 2.4, 9.5], "tower");
        node.s = [1.2, 3.6, 1.2];
        node
    });
    ensure_node(scene, "tower_se", || {
        let mut node = make_mesh_node("tower_se", "TowerSE", [9.5, 2.4, -9.5], "tower");
        node.s = [1.2, 3.6, 1.2];
        node
    });
    ensure_node(scene, "tower_sw", || {
        let mut node = make_mesh_node("tower_sw", "TowerSW", [-9.5, 2.4, -9.5], "tower");
        node.s = [1.2, 3.6, 1.2];
        node
    });

    let shrine_a = ensure_node(scene, "shrine_core_n", || {
        let mut node = make_mesh_node("shrine_core_n", "ShrineCoreN", [0.0, 0.9, 6.5], "shrine_core");
        node.s = [0.7, 0.7, 0.7];
        node
    });
    ensure_node(scene, "shrine_base_n", || {
        let mut node = make_mesh_node("shrine_base_n", "ShrineBaseN", [0.0, 0.3, 6.5], "shrine_base");
        node.s = [1.6, 0.6, 1.6];
        node
    });

    let shrine_b = ensure_node(scene, "shrine_core_s", || {
        let mut node = make_mesh_node("shrine_core_s", "ShrineCoreS", [0.0, 0.9, -6.5], "shrine_core");
        node.s = [0.7, 0.7, 0.7];
        node
    });
    ensure_node(scene, "shrine_base_s", || {
        let mut node = make_mesh_node("shrine_base_s", "ShrineBaseS", [0.0, 0.3, -6.5], "shrine_base");
        node.s = [1.6, 0.6, 1.6];
        node
    });

    let mut hazards = Vec::new();
    for (i, pos) in [(-4.0, 0.2, 0.0), (4.0, 0.2, 0.0), (0.0, 0.2, 4.0), (0.0, 0.2, -4.0)].iter().enumerate() {
        let id = format!("spike_{}", i);
        let idx = ensure_node(scene, &id, || {
            let mut node = make_mesh_node(&id, "Spike", [pos.0, pos.1, pos.2], "spike");
            node.s = [1.0, 1.2, 1.0];
            node
        });
        hazards.push(idx);
    }

    let mut torches = Vec::new();
    let torch_positions = [(-8.5, 0.2, 0.0), (8.5, 0.2, 0.0), (0.0, 0.2, 8.5), (0.0, 0.2, -8.5)];
    for (i, pos) in torch_positions.iter().enumerate() {
        let pole_id = format!("torch_pole_{}", i);
        ensure_node(scene, &pole_id, || {
            let mut node = make_mesh_node(&pole_id, "TorchPole", [pos.0, pos.1 + 0.8, pos.2], "torch_pole");
            node.s = [0.35, 1.6, 0.35];
            node
        });
        let flame_id = format!("torch_flame_{}", i);
        let flame_idx = ensure_node(scene, &flame_id, || {
            let mut node = make_mesh_node(&flame_id, "TorchFlame", [pos.0, pos.1 + 1.9, pos.2], "torch_flame");
            node.s = [0.45, 0.7, 0.45];
            node
        });
        torches.push(flame_idx);
    }

    let mut crystals = Vec::new();
    let crystal_positions = [(-6.0, 0.4, -2.0), (6.0, 0.4, 2.0), (-2.0, 0.4, 6.0), (2.0, 0.4, -6.0)];
    for (i, pos) in crystal_positions.iter().enumerate() {
        let id = format!("crystal_prop_{}", i);
        let idx = ensure_node(scene, &id, || {
            let mut node = make_mesh_node(&id, "Crystal", [pos.0, pos.1, pos.2], "crystal_shard");
            node.s = [0.8, 1.4, 0.8];
            node
        });
        crystals.push(idx);
    }

    let mut banners = Vec::new();
    let banner_positions = [(0.0, 3.6, 10.8), (0.0, 3.6, -10.8)];
    for (i, pos) in banner_positions.iter().enumerate() {
        let id = format!("banner_{}", i);
        let idx = ensure_node(scene, &id, || {
            let mut node = make_mesh_node(&id, "Banner", [pos.0, pos.1, pos.2], "banner_strip");
            node.s = [6.0, 0.3, 0.2];
            node
        });
        banners.push(idx);
    }

    let mut gates = Vec::new();
    for (id, pos) in [
        ("gate_n_l", [-1.6, 1.6, 11.5]),
        ("gate_n_r", [1.6, 1.6, 11.5]),
        ("gate_s_l", [-1.6, 1.6, -11.5]),
        ("gate_s_r", [1.6, 1.6, -11.5]),
    ] {
        let idx = ensure_node(scene, id, || {
            let mut node = make_mesh_node(id, "Gate", pos, "gate_block");
            node.s = [2.0, 3.2, 0.6];
            node
        });
        gates.push(idx);
    }

    game.shrines = vec![shrine_a, shrine_b];
    game.hazards = hazards;
    game.torches = torches;
    game.crystals = crystals;
    game.banners = banners;
    game.gates = gates;
}

fn set_gates_open(scene: &mut Scene, open: bool) {
    let shifts = [
        ("gate_n_l", -3.5),
        ("gate_n_r", 3.5),
        ("gate_s_l", -3.5),
        ("gate_s_r", 3.5),
    ];
    for (id, shift) in shifts {
        let Some(idx) = scene.find(id) else { continue };
        let base = match id {
            "gate_n_l" => [-1.6, 1.6, 11.5],
            "gate_n_r" => [1.6, 1.6, 11.5],
            "gate_s_l" => [-1.6, 1.6, -11.5],
            "gate_s_r" => [1.6, 1.6, -11.5],
            _ => [0.0, 0.0, 0.0],
        };
        if let Some(node) = scene.nodes.get_mut(idx) {
            let mut pos = base;
            if open {
                pos[0] += shift;
            }
            node.t = pos;
        }
    }
}

fn make_ui_frame_texture(width: u32, height: u32) -> Texture {
    let mut data = vec![0u32; (width * height) as usize];
    let border = 3u32;
    for y in 0..height {
        for x in 0..width {
            let idx = (y * width + x) as usize;
            let edge = x < border || y < border || x >= width - border || y >= height - border;
            let inner = x >= border && y >= border && x < width - border && y < height - border;
            let color = if edge {
                0xFF1F2937
            } else if inner && (x + y) % 8 < 4 {
                0x66111827
            } else {
                0x55111421
            };
            data[idx] = color;
        }
    }
    Texture { width, height, data }
}

fn get_two_nodes_mut(scene: &mut Scene, a: usize, b: usize) -> Option<(&mut Node, &mut Node)> {
    if a == b || a >= scene.nodes.len() || b >= scene.nodes.len() {
        return None;
    }
    if a < b {
        let (left, right) = scene.nodes.split_at_mut(b);
        Some((&mut left[a], &mut right[0]))
    } else {
        let (left, right) = scene.nodes.split_at_mut(a);
        Some((&mut right[0], &mut left[b]))
    }
}

fn hide_node(scene: &mut Scene, idx: usize) {
    if let Some(node) = scene.nodes.get_mut(idx) {
        node.mesh_ref = None;
        node.mesh = None;
    }
}

fn is_visible(node: &Node) -> bool {
    node.mesh_ref.is_some() || node.mesh.is_some()
}

fn look_at_rotation(from: [f32; 3], target: [f32; 3]) -> [f32; 3] {
    let dx = target[0] - from[0];
    let dy = target[1] - from[1];
    let dz = target[2] - from[2];
    let yaw = dx.atan2(-dz);
    let horiz = (dx * dx + dz * dz).sqrt();
    let pitch = dy.atan2(horiz);
    [pitch, yaw, 0.0]
}

fn add_mesh(assets: &mut Assets, name: &str, mesh: Mesh) {
    assets.meshes.insert(name.to_string(), mesh);
}

fn make_plane(width: f32, depth: f32) -> Mesh {
    let hw = width * 0.5;
    let hd = depth * 0.5;
    let positions = vec![
        [-hw, 0.0, -hd],
        [hw, 0.0, -hd],
        [hw, 0.0, hd],
        [-hw, 0.0, hd],
    ];
    let normals = vec![[0.0, 1.0, 0.0]; 4];
    let uvs = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let indices = vec![[0, 1, 2], [0, 2, 3]];
    Mesh {
        positions,
        indices,
        normals,
        uvs,
        joints: Vec::new(),
        weights: Vec::new(),
    }
}

fn push_face(
    positions: &mut Vec<[f32; 3]>,
    normals: &mut Vec<[f32; 3]>,
    uvs: &mut Vec<[f32; 2]>,
    indices: &mut Vec<[u32; 3]>,
    p0: [f32; 3],
    p1: [f32; 3],
    p2: [f32; 3],
    p3: [f32; 3],
    n: [f32; 3],
) {
    let base = positions.len() as u32;
    positions.extend_from_slice(&[p0, p1, p2, p3]);
    normals.extend_from_slice(&[n, n, n, n]);
    uvs.extend_from_slice(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
    indices.push([base, base + 1, base + 2]);
    indices.push([base, base + 2, base + 3]);
}

fn make_box(width: f32, height: f32, depth: f32) -> Mesh {
    let hx = width * 0.5;
    let hy = height * 0.5;
    let hz = depth * 0.5;
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();
    push_face(
        &mut positions,
        &mut normals,
        &mut uvs,
        &mut indices,
        [hx, -hy, -hz],
        [hx, -hy, hz],
        [hx, hy, hz],
        [hx, hy, -hz],
        [1.0, 0.0, 0.0],
    );
    push_face(
        &mut positions,
        &mut normals,
        &mut uvs,
        &mut indices,
        [-hx, -hy, hz],
        [-hx, -hy, -hz],
        [-hx, hy, -hz],
        [-hx, hy, hz],
        [-1.0, 0.0, 0.0],
    );
    push_face(
        &mut positions,
        &mut normals,
        &mut uvs,
        &mut indices,
        [-hx, hy, -hz],
        [hx, hy, -hz],
        [hx, hy, hz],
        [-hx, hy, hz],
        [0.0, 1.0, 0.0],
    );
    push_face(
        &mut positions,
        &mut normals,
        &mut uvs,
        &mut indices,
        [-hx, -hy, hz],
        [hx, -hy, hz],
        [hx, -hy, -hz],
        [-hx, -hy, -hz],
        [0.0, -1.0, 0.0],
    );
    push_face(
        &mut positions,
        &mut normals,
        &mut uvs,
        &mut indices,
        [-hx, -hy, hz],
        [hx, -hy, hz],
        [hx, hy, hz],
        [-hx, hy, hz],
        [0.0, 0.0, 1.0],
    );
    push_face(
        &mut positions,
        &mut normals,
        &mut uvs,
        &mut indices,
        [hx, -hy, -hz],
        [-hx, -hy, -hz],
        [-hx, hy, -hz],
        [hx, hy, -hz],
        [0.0, 0.0, -1.0],
    );
    Mesh {
        positions,
        indices,
        normals,
        uvs,
        joints: Vec::new(),
        weights: Vec::new(),
    }
}

fn make_capsule(radius: f32, height: f32) -> Mesh {
    // A real rounded primitive for character bodies. The old placeholder was
    // a scaled box, which made every actor look like a cube in the soft renderer.
    make_uv_sphere(radius, 14, 10, [0.0, height * 0.35, 0.0])
}

fn make_sphere(radius: f32) -> Mesh {
    make_uv_sphere(radius, 16, 12, [0.0, 0.0, 0.0])
}

fn make_cylinder(radius: f32, height: f32) -> Mesh {
    let sides = 16usize;
    let mut positions = Vec::with_capacity(sides * 4 + 2);
    let mut normals = Vec::with_capacity(sides * 4 + 2);
    let mut uvs = Vec::with_capacity(sides * 4 + 2);
    let mut indices = Vec::with_capacity(sides * 4);
    for i in 0..=sides {
        let a = i as f32 / sides as f32 * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        let n = [c, 0.0, s];
        positions.push([radius * c, -height * 0.5, radius * s]); normals.push(n); uvs.push([i as f32 / sides as f32, 0.0]);
        positions.push([radius * c, height * 0.5, radius * s]); normals.push(n); uvs.push([i as f32 / sides as f32, 1.0]);
    }
    for i in 0..sides {
        let a = (i * 2) as u32;
        indices.push([a, a + 2, a + 1]);
        indices.push([a + 1, a + 2, a + 3]);
    }
    let bottom = positions.len() as u32; positions.push([0.0, -height * 0.5, 0.0]); normals.push([0.0, -1.0, 0.0]); uvs.push([0.5, 0.5]);
    let top = positions.len() as u32; positions.push([0.0, height * 0.5, 0.0]); normals.push([0.0, 1.0, 0.0]); uvs.push([0.5, 0.5]);
    for i in 0..sides {
        let a = (i * 2) as u32;
        indices.push([bottom, a, a + 2]);
        indices.push([top, a + 3, a + 1]);
    }
    Mesh { positions, indices, normals, uvs, joints: Vec::new(), weights: Vec::new() }
}

fn make_uv_sphere(radius: f32, slices: usize, stacks: usize, offset: [f32; 3]) -> Mesh {
    let mut positions = Vec::with_capacity((slices + 1) * (stacks + 1));
    let mut normals = Vec::with_capacity((slices + 1) * (stacks + 1));
    let mut uvs = Vec::with_capacity((slices + 1) * (stacks + 1));
    let mut indices = Vec::with_capacity(slices * stacks * 2);
    for y in 0..=stacks {
        let v = y as f32 / stacks as f32;
        let phi = v * std::f32::consts::PI;
        let sp = phi.sin(); let cp = phi.cos();
        for x in 0..=slices {
            let u = x as f32 / slices as f32;
            let theta = u * std::f32::consts::TAU;
            let (st, ct) = theta.sin_cos();
            let n = [sp * ct, cp, sp * st];
            positions.push([offset[0] + radius * n[0], offset[1] + radius * n[1], offset[2] + radius * n[2]]);
            normals.push(n); uvs.push([u, v]);
        }
    }
    for y in 0..stacks {
        for x in 0..slices {
            let a = (y * (slices + 1) + x) as u32;
            let b = a + slices as u32 + 1;
            indices.push([a, b, a + 1]); indices.push([a + 1, b, b + 1]);
        }
    }
    Mesh { positions, indices, normals, uvs, joints: Vec::new(), weights: Vec::new() }
}

fn make_mesh_node(id: &str, name: &str, pos: [f32; 3], mesh_name: &str) -> Node {
    Node {
        id: id.to_string(),
        name: name.to_string(),
        parent: None,
        t: pos,
        r: [0.0, 0.0, 0.0],
        s: [1.0, 1.0, 1.0],
        mesh: None,
        mesh_ref: Some(AssetRef::new(mesh_name, AssetKind::Mesh)),
        skin: None,
    }
}

fn make_mesh_node_with_parent(
    id: &str,
    name: &str,
    parent: &str,
    pos: [f32; 3],
    rot: [f32; 3],
    scale: [f32; 3],
    mesh_name: &str,
) -> Node {
    Node {
        id: id.to_string(),
        name: name.to_string(),
        parent: Some(parent.to_string()),
        t: pos,
        r: rot,
        s: scale,
        mesh: None,
        mesh_ref: Some(AssetRef::new(mesh_name, AssetKind::Mesh)),
        skin: None,
    }
}

fn make_camera_node(id: &str, pos: [f32; 3]) -> Node {
    Node {
        id: id.to_string(),
        name: id.to_string(),
        parent: None,
        t: pos,
        r: [0.0, 0.0, 0.0],
        s: [1.0, 1.0, 1.0],
        mesh: None,
        mesh_ref: None,
        skin: None,
    }
}

fn add_player_rig(scene: &mut Scene) {
    let limb = "limb_box";
    let parent = "player_torso";
    add_node(
        scene,
        make_mesh_node_with_parent(
            "player_torso",
            "Torso",
            "player",
            [0.0, 0.1, 0.0],
            [0.0, 0.0, 0.0],
            [0.9, 0.95, 0.5],
            limb,
        ),
    );
    add_node(
        scene,
        make_mesh_node_with_parent(
            "player_head",
            "Head",
            parent,
            [0.0, 0.85, 0.0],
            [0.0, 0.0, 0.0],
            [0.35, 0.35, 0.35],
            limb,
        ),
    );
    add_node(
        scene,
        make_mesh_node_with_parent(
            "player_arm_l",
            "ArmL",
            parent,
            [-0.6, 0.15, 0.0],
            [0.0, 0.0, 0.0],
            [0.25, 0.6, 0.25],
            limb,
        ),
    );
    add_node(
        scene,
        make_mesh_node_with_parent(
            "player_arm_r",
            "ArmR",
            parent,
            [0.6, 0.15, 0.0],
            [0.0, 0.0, 0.0],
            [0.25, 0.6, 0.25],
            limb,
        ),
    );
    add_node(
        scene,
        make_mesh_node_with_parent(
            "player_leg_l",
            "LegL",
            parent,
            [-0.28, -0.75, 0.0],
            [0.0, 0.0, 0.0],
            [0.28, 0.7, 0.28],
            limb,
        ),
    );
    add_node(
        scene,
        make_mesh_node_with_parent(
            "player_leg_r",
            "LegR",
            parent,
            [0.28, -0.75, 0.0],
            [0.0, 0.0, 0.0],
            [0.28, 0.7, 0.28],
            limb,
        ),
    );
    add_node(
        scene,
        make_mesh_node_with_parent(
            "player_weapon",
            "Weapon",
            "player_arm_r",
            [0.0, -0.1, 0.55],
            [0.2, 0.0, 0.0],
            [0.15, 0.15, 0.9],
            "weapon_blade",
        ),
    );
}

fn add_player_animations(scene: &mut Scene) {
    let walk_clip = AnimationClip {
        name: "walk".to_string(),
        length: 1.0,
        looping: true,
        tracks: vec![
            AnimationTrack {
                node_id: "player_arm_l".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [0.6, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.5, v: [-0.6, 0.0, 0.0] },
                    KeyframeVec3 { t: 1.0, v: [0.6, 0.0, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_arm_r".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [-0.6, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.5, v: [0.6, 0.0, 0.0] },
                    KeyframeVec3 { t: 1.0, v: [-0.6, 0.0, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_leg_l".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [-0.5, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.5, v: [0.5, 0.0, 0.0] },
                    KeyframeVec3 { t: 1.0, v: [-0.5, 0.0, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_leg_r".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [0.5, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.5, v: [-0.5, 0.0, 0.0] },
                    KeyframeVec3 { t: 1.0, v: [0.5, 0.0, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_torso".to_string(),
                path: AnimPath::T,
                mode: BlendMode::Add,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [0.0, 0.05, 0.0] },
                    KeyframeVec3 { t: 0.5, v: [0.0, -0.05, 0.0] },
                    KeyframeVec3 { t: 1.0, v: [0.0, 0.05, 0.0] },
                ],
            },
        ],
    };

    let idle_clip = AnimationClip {
        name: "idle".to_string(),
        length: 1.2,
        looping: true,
        tracks: vec![
            AnimationTrack {
                node_id: "player_arm_l".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [0.15, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.6, v: [-0.15, 0.0, 0.0] },
                    KeyframeVec3 { t: 1.2, v: [0.15, 0.0, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_arm_r".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [-0.15, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.6, v: [0.15, 0.0, 0.0] },
                    KeyframeVec3 { t: 1.2, v: [-0.15, 0.0, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_torso".to_string(),
                path: AnimPath::T,
                mode: BlendMode::Add,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [0.0, 0.02, 0.0] },
                    KeyframeVec3 { t: 0.6, v: [0.0, -0.02, 0.0] },
                    KeyframeVec3 { t: 1.2, v: [0.0, 0.02, 0.0] },
                ],
            },
        ],
    };

    let attack_clip = AnimationClip {
        name: "attack".to_string(),
        length: 0.35,
        looping: false,
        tracks: vec![
            AnimationTrack {
                node_id: "player_arm_r".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [-1.2, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.18, v: [0.9, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.35, v: [0.2, 0.0, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_arm_l".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [0.3, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.18, v: [-0.6, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.35, v: [-0.1, 0.0, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_torso".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Add,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [0.0, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.18, v: [0.2, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.35, v: [0.0, 0.0, 0.0] },
                ],
            },
        ],
    };

    let jump_clip = AnimationClip {
        name: "jump".to_string(),
        length: 0.6,
        looping: false,
        tracks: vec![
            AnimationTrack {
                node_id: "player_arm_l".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [-0.8, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.3, v: [-1.2, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.6, v: [-0.6, 0.0, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_arm_r".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [-0.8, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.3, v: [-1.2, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.6, v: [-0.6, 0.0, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_leg_l".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [0.4, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.3, v: [-0.2, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.6, v: [0.3, 0.0, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_leg_r".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [0.4, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.3, v: [-0.2, 0.0, 0.0] },
                    KeyframeVec3 { t: 0.6, v: [0.3, 0.0, 0.0] },
                ],
            },
        ],
    };

    let crouch_clip = AnimationClip {
        name: "crouch".to_string(),
        length: 1.0,
        looping: true,
        tracks: vec![
            AnimationTrack {
                node_id: "player_torso".to_string(),
                path: AnimPath::T,
                mode: BlendMode::Add,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [0.0, -0.35, 0.0] },
                    KeyframeVec3 { t: 1.0, v: [0.0, -0.35, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_leg_l".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [0.9, 0.0, 0.0] },
                    KeyframeVec3 { t: 1.0, v: [0.9, 0.0, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_leg_r".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [0.9, 0.0, 0.0] },
                    KeyframeVec3 { t: 1.0, v: [0.9, 0.0, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_arm_l".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [0.4, 0.0, 0.0] },
                    KeyframeVec3 { t: 1.0, v: [0.4, 0.0, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_arm_r".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [0.4, 0.0, 0.0] },
                    KeyframeVec3 { t: 1.0, v: [0.4, 0.0, 0.0] },
                ],
            },
        ],
    };

    let lie_clip = AnimationClip {
        name: "lie".to_string(),
        length: 1.0,
        looping: true,
        tracks: vec![
            AnimationTrack {
                node_id: "player_torso".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [1.57, 0.0, 0.0] },
                    KeyframeVec3 { t: 1.0, v: [1.57, 0.0, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_torso".to_string(),
                path: AnimPath::T,
                mode: BlendMode::Add,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [0.0, -0.55, 0.0] },
                    KeyframeVec3 { t: 1.0, v: [0.0, -0.55, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_arm_l".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [1.2, 0.0, 0.0] },
                    KeyframeVec3 { t: 1.0, v: [1.2, 0.0, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_arm_r".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [1.2, 0.0, 0.0] },
                    KeyframeVec3 { t: 1.0, v: [1.2, 0.0, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_leg_l".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [0.6, 0.0, 0.0] },
                    KeyframeVec3 { t: 1.0, v: [0.6, 0.0, 0.0] },
                ],
            },
            AnimationTrack {
                node_id: "player_leg_r".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![
                    KeyframeVec3 { t: 0.0, v: [0.6, 0.0, 0.0] },
                    KeyframeVec3 { t: 1.0, v: [0.6, 0.0, 0.0] },
                ],
            },
        ],
    };

    scene.animations.insert(walk_clip.name.clone(), walk_clip);
    scene.animations.insert(idle_clip.name.clone(), idle_clip);
    scene.animations.insert(attack_clip.name.clone(), attack_clip);
    scene.animations.insert(jump_clip.name.clone(), jump_clip);
    scene.animations.insert(crouch_clip.name.clone(), crouch_clip);
    scene.animations.insert(lie_clip.name.clone(), lie_clip);
}

fn main() {
    let mut window = Window::new(
        "KengaQuest Demo",
        W,
        H,
        WindowOptions::default(),
    ).unwrap_or_else(|e| {
        panic!("{}", e);
    });

    window.limit_update_rate(Some(Duration::from_micros(16600)));

    let mut scene = new_scene();
    let mut assets = Assets::default();
    let mut texture_manager = TextureManager::new();

    load_game_assets(&mut assets, &mut texture_manager);

    let (mut player_idx, mut camera_idx) = ensure_core_nodes(&mut scene);
    let _ground_idx = ensure_ground(&mut scene);
    let bounds = (24.0, 24.0);

    let mut input = InputState::new();
    let mut game = GameState::new(&scene);
    setup_arena(&mut scene, &mut game);
    set_gates_open(&mut scene, false);

    let mut frame = vec![0u32; W * H];
    let mut render_buffers = RenderBuffers::new();
    if std::env::args().any(|arg| arg == "--capture") {
        render_scene_argb_into_with_buffers(
            &scene,
            &assets,
            W as u32,
            H as u32,
            1,
            &mut frame,
            &mut render_buffers,
        );
        draw_hud(&mut frame, W, H, &game, &texture_manager);
        let mut rgba = Vec::with_capacity(frame.len() * 4);
        for pixel in &frame {
            rgba.extend_from_slice(&[
                ((pixel >> 16) & 0xFF) as u8,
                ((pixel >> 8) & 0xFF) as u8,
                (pixel & 0xFF) as u8,
                ((pixel >> 24) & 0xFF) as u8,
            ]);
        }
        image::RgbaImage::from_raw(W as u32, H as u32, rgba)
            .expect("capture buffer")
            .save("shov-kenga-capture.png")
            .expect("save capture");
        return;
    }
    let mut accumulator = 0.0f32;
    let fixed_dt = 1.0 / 60.0;

    while window.is_open() && !window.is_key_down(Key::Escape) {
        let mut dt = game.last_frame.elapsed().as_secs_f32();
        game.last_frame = Instant::now();
        dt = dt.min(0.25);
        accumulator += dt;
        let frame_ms = dt * 1000.0;
        game.frame_ms = frame_ms;
        game.avg_frame_ms = if game.avg_frame_ms <= 0.0 {
            frame_ms
        } else {
            game.avg_frame_ms * 0.9 + frame_ms * 0.1
        };

        game.frame_count += 1;
        if game.last_fps_update.elapsed().as_secs() >= 1 {
            game.fps = game.frame_count;
            game.frame_count = 0;
            game.last_fps_update = Instant::now();
        }

        input.update(&window);

        if input.save {
            if let Err(e) = scene.save_json(SAVE_PATH) {
                println!("Save failed: {}", e);
            } else {
                println!("Saved scene to {}", SAVE_PATH);
            }
        }

        if input.load {
            match std::fs::read_to_string(SAVE_PATH) {
                Ok(data) => {
                    scene = Scene::load_json_str(&data);
                    let (p_idx, c_idx) = ensure_core_nodes(&mut scene);
                    let _ = ensure_ground(&mut scene);
                    player_idx = p_idx;
                    camera_idx = c_idx;
                    game = GameState::new(&scene);
                    setup_arena(&mut scene, &mut game);
                    set_gates_open(&mut scene, false);
                }
                Err(e) => {
                    println!("Load failed: {}", e);
                }
            }
        }

        if input.spawn {
            let pos = scene.nodes.get(player_idx)
                .map(|node| [node.t[0] + 1.5, node.t[1], node.t[2]])
                .unwrap_or([0.0, 0.5, 0.0]);
            spawn_prefab_cube(&mut scene, pos);
        }

        if input.p {
            game.paused = !game.paused;
            if game.paused {
                accumulator = 0.0;
            }
        }

        if input.r {
            let enemy_nodes: Vec<usize> = game.enemies.iter().map(|e| e.node_idx).collect();
            let coin_nodes: Vec<usize> = game.coins.iter().map(|c| c.node_idx).collect();
            let relic_idx = game.relic_node;
            for idx in enemy_nodes {
                hide_node(&mut scene, idx);
            }
            for idx in coin_nodes {
                hide_node(&mut scene, idx);
            }
            if let Some(idx) = relic_idx {
                hide_node(&mut scene, idx);
            }
            game.reset();
            if let Some(player_node) = scene.nodes.get_mut(player_idx) {
                player_node.t = [0.0, 0.5, 0.0];
            }
            set_gates_open(&mut scene, false);
        }

        let mut steps = 0usize;
        while accumulator >= fixed_dt && steps < 6 {
            if !game.paused && game.player_hp > 0.0 {
                game.hint_timer = (game.hint_timer - fixed_dt).max(0.0);
                tick(
                    &mut scene,
                    Some(player_idx),
                    Some(camera_idx),
                    &input,
                    bounds,
                    &mut game,
                    fixed_dt,
                );
            }
            accumulator -= fixed_dt;
            steps += 1;
        }
        if steps == 6 {
            accumulator = 0.0;
        }

        render_scene_argb_into_with_buffers(
            &scene,
            &assets,
            W as u32,
            H as u32,
            1,
            &mut frame,
            &mut render_buffers,
        );
        draw_hud(&mut frame, W, H, &game, &texture_manager);

        window.update_with_buffer(&frame, W, H).unwrap();
    }
}

fn load_game_assets(assets: &mut Assets, texture_manager: &mut TextureManager) {
    add_mesh(assets, "player_capsule", make_capsule(0.5, 1.0));
    add_mesh(assets, "limb_box", make_box(0.25, 0.6, 0.25));
    add_mesh(assets, "weapon_blade", make_box(0.12, 0.12, 1.0));
    add_mesh(assets, "ground_plane", make_plane(40.0, 40.0));
    add_mesh(assets, "arena_floor", make_plane(48.0, 48.0));
    add_mesh(assets, "arena_wall", make_box(1.0, 1.0, 1.0));
    add_mesh(assets, "tower", make_box(1.0, 1.0, 1.0));
    add_mesh(assets, "banner_strip", make_box(1.0, 1.0, 1.0));
    add_mesh(assets, "torch_pole", make_box(1.0, 1.0, 1.0));
    add_mesh(assets, "torch_flame", make_box(0.6, 0.9, 0.6));
    add_mesh(assets, "crystal_shard", make_box(0.6, 1.1, 0.6));
    add_mesh(assets, "shrine_base", make_box(1.2, 0.4, 1.2));
    add_mesh(assets, "shrine_core", make_box(0.6, 0.6, 0.6));
    add_mesh(assets, "gate_block", make_box(1.0, 1.0, 0.4));
    add_mesh(assets, "spike", make_box(0.8, 0.8, 0.8));
    add_mesh(assets, "boss_core", make_box(0.9, 0.9, 0.9));
    add_mesh(assets, "enemy_sphere", make_sphere(0.4));
    add_mesh(assets, "coin_cylinder", make_cylinder(0.2, 0.1));
    if texture_manager.load_texture("ui_frame", "assets/ui/ui_frame.png").is_err() {
        let ui_tex = make_ui_frame_texture(320, 90);
        texture_manager.add_texture("ui_frame", ui_tex);
    }
}

fn tick(
    scene: &mut Scene,
    player_idx: Option<usize>,
    camera_idx: Option<usize>,
    input: &InputState,
    bounds: (f32, f32),
    game: &mut GameState,
    dt: f32,
) {
    let dt = dt.min(0.1);

    let player_idx = if let Some(idx) = player_idx { idx } else { return };

    // Cooldowns
    game.attack_cooldown = (game.attack_cooldown - dt).max(0.0);
    game.dash_cooldown = (game.dash_cooldown - dt).max(0.0);
    game.dash_duration = (game.dash_duration - dt).max(0.0);
    game.player_inv_timer = (game.player_inv_timer - dt).max(0.0);
    game.attack_timer = (game.attack_timer - dt).max(0.0);
    game.jump_timer = (game.jump_timer - dt).max(0.0);
    game.env_time += dt;

    if input.crouch {
        game.posture = if game.posture == Posture::Crouch {
            Posture::Stand
        } else {
            Posture::Crouch
        };
    }
    if input.lie {
        game.posture = if game.posture == Posture::Lie {
            Posture::Stand
        } else {
            Posture::Lie
        };
    }
    if input.jump && game.jump_timer <= 0.0 && game.posture != Posture::Lie {
        game.jump_timer = game.jump_duration;
        game.posture = Posture::Stand;
    }

    let mut move_dir: [f32; 2] = [0.0, 0.0];
    if input.w { move_dir[1] += 1.0; }
    if input.s { move_dir[1] -= 1.0; }
    if input.a { move_dir[0] -= 1.0; }
    if input.d { move_dir[0] += 1.0; }

    let len = (move_dir[0] * move_dir[0] + move_dir[1] * move_dir[1]).sqrt();
    if game.posture == Posture::Lie {
        move_dir = [0.0, 0.0];
    }
    let moving = len > 0.001 && game.posture == Posture::Stand;
    if len > 0.0 {
        move_dir[0] /= len;
        move_dir[1] /= len;
    }

    if game.posture != Posture::Stand {
        game.dash_duration = 0.0;
    }
    let is_dashing = game.dash_duration > 0.0;
    let base_speed = match game.posture {
        Posture::Stand => if is_dashing { 9.0 } else { 4.8 },
        Posture::Crouch => 2.6,
        Posture::Lie => 0.0,
    };
    let target_vel = [move_dir[0] * base_speed, move_dir[1] * base_speed];
    let accel = if is_dashing { 35.0 } else { 18.0 };
    game.player_body.vel[0] += (target_vel[0] - game.player_body.vel[0]) * accel * dt;
    game.player_body.vel[1] += (target_vel[1] - game.player_body.vel[1]) * accel * dt;

    if input.shift && game.dash_cooldown <= 0.0 && game.posture == Posture::Stand {
        game.dash_duration = 0.18;
        game.dash_cooldown = 0.9;
    }

    game.player_body.pos[0] += game.player_body.vel[0] * dt;
    game.player_body.pos[1] += game.player_body.vel[1] * dt;
    game.player_body.vel[0] *= game.player_body.damping;
    game.player_body.vel[1] *= game.player_body.damping;
    let hx = bounds.0 * 0.5 - game.player_body.radius;
    let hz = bounds.1 * 0.5 - game.player_body.radius;
    if game.player_body.pos[0] < -hx {
        game.player_body.pos[0] = -hx;
        game.player_body.vel[0] = -game.player_body.vel[0] * game.player_body.restitution;
    }
    if game.player_body.pos[0] > hx {
        game.player_body.pos[0] = hx;
        game.player_body.vel[0] = -game.player_body.vel[0] * game.player_body.restitution;
    }
    if game.player_body.pos[1] < -hz {
        game.player_body.pos[1] = -hz;
        game.player_body.vel[1] = -game.player_body.vel[1] * game.player_body.restitution;
    }
    if game.player_body.pos[1] > hz {
        game.player_body.pos[1] = hz;
        game.player_body.vel[1] = -game.player_body.vel[1] * game.player_body.restitution;
    }
    let base_y = match game.posture {
        Posture::Stand => 0.5,
        Posture::Crouch => 0.42,
        Posture::Lie => 0.25,
    };
    let jump_offset = if game.jump_timer > 0.0 {
        let t = 1.0 - game.jump_timer / game.jump_duration;
        let curve = (t * (1.0 - t) * 4.0).clamp(0.0, 1.0);
        0.6 * curve
    } else {
        0.0
    };
    if let Some(player_node) = scene.nodes.get_mut(player_idx) {
        player_node.t[0] = game.player_body.pos[0];
        player_node.t[1] = base_y + jump_offset;
        player_node.t[2] = game.player_body.pos[1];
    }

    let next_clip = if game.attack_timer > 0.0 {
        "attack"
    } else if game.jump_timer > 0.0 {
        "jump"
    } else if game.posture == Posture::Lie {
        "lie"
    } else if game.posture == Posture::Crouch {
        "crouch"
    } else if moving {
        "walk"
    } else {
        "idle"
    };
    if game.active_clip != next_clip {
        game.active_clip = next_clip.to_string();
        game.anim_player.clip = game.active_clip.clone();
        game.anim_player.time = 0.0;
    }
    game.anim_player.speed = match next_clip {
        "walk" => 1.6,
        "attack" => 1.2,
        "jump" => 1.1,
        "crouch" => 0.7,
        "lie" => 0.6,
        _ => 1.0,
    };
    game.anim_player.enabled = true;
    game.anim_player.tick(scene, dt);

    // Camera follow
    if let Some(cam_idx) = camera_idx {
        if let Some((player_node, camera_node)) = get_two_nodes_mut(scene, player_idx, cam_idx) {
            let player_pos: [f32; 3] = player_node.t;
            let camera_pos: [f32; 3] = camera_node.t;
            let target_cam_pos = [player_pos[0], camera_pos[1], player_pos[2] - 5.0];
            let new_cam_pos = [
                camera_pos[0] + (target_cam_pos[0] - camera_pos[0]) * 5.0 * dt,
                camera_pos[1],
                camera_pos[2] + (target_cam_pos[2] - camera_pos[2]) * 5.0 * dt,
            ];
            camera_node.t = new_cam_pos;
            camera_node.r = look_at_rotation(new_cam_pos, player_pos);
        }
    }

    for (i, idx) in game.torches.iter().enumerate() {
        if let Some(node) = scene.nodes.get_mut(*idx) {
            let phase = game.env_time * 4.5 + i as f32;
            let pulse = 1.0 + 0.12 * phase.sin();
            node.s = [0.45 * pulse, 0.7 * (1.0 + 0.18 * phase.cos()), 0.45 * pulse];
            node.r[1] = 0.2 * (phase * 0.6).sin();
            node.t[1] = 1.9 + 0.08 * phase.cos();
        }
    }
    for (i, idx) in game.banners.iter().enumerate() {
        if let Some(node) = scene.nodes.get_mut(*idx) {
            let sway = (game.env_time * 1.4 + i as f32).sin() * 0.15;
            node.r[2] = sway;
        }
    }
    for (i, idx) in game.crystals.iter().enumerate() {
        if let Some(node) = scene.nodes.get_mut(*idx) {
            let spin = game.env_time * 0.9 + i as f32;
            node.r[1] = spin;
            node.t[1] = 0.4 + 0.12 * (spin * 1.3).sin();
        }
    }
    for (i, idx) in game.shrines.iter().enumerate() {
        if let Some(node) = scene.nodes.get_mut(*idx) {
            let pulse = 1.0 + 0.08 * (game.env_time * 1.6 + i as f32).sin();
            node.s = [0.7 * pulse, 0.7 * pulse, 0.7 * pulse];
        }
    }

    // Player attack
    if input.space && game.attack_cooldown <= 0.0 {
        game.attack_cooldown = 0.45;
        game.attack_timer = 0.35;
        let player_pos = scene.nodes.get(player_idx).map(|n| n.t).unwrap_or([0.0, 0.0, 0.0]);
        let attack_range: f32 = 1.5;

        for enemy in &mut game.enemies {
            if enemy.hp > 0.0 {
                let enemy_pos: [f32; 3] = scene
                    .nodes
                    .get(enemy.node_idx)
                    .map(|n| n.t)
                    .unwrap_or([0.0, 0.0, 0.0]);
                let dist_sq = (player_pos[0] - enemy_pos[0]).powi(2) + (player_pos[2] - enemy_pos[2]).powi(2);
                if dist_sq < attack_range.powi(2) {
                    enemy.hp -= 25.0;
                    if enemy.hp <= 0.0 {
                        game.score += 10;
                        hide_node(scene, enemy.node_idx);
                    }
                }
            }
        }
    }

    let player_pos = [game.player_body.pos[0], game.player_body.pos[1]];
    for enemy in &mut game.enemies {
        if enemy.hp <= 0.0 {
            continue;
        }

        let dx = player_pos[0] - enemy.body.pos[0];
        let dz = player_pos[1] - enemy.body.pos[1];
        let dist = (dx * dx + dz * dz).sqrt();
        if dist > 0.001 {
            let desired_vel = [dx / dist * enemy.speed, dz / dist * enemy.speed];
            enemy.body.vel[0] += (desired_vel[0] - enemy.body.vel[0]) * 6.0 * dt;
            enemy.body.vel[1] += (desired_vel[1] - enemy.body.vel[1]) * 6.0 * dt;
        }

        enemy.body.pos[0] += enemy.body.vel[0] * dt;
        enemy.body.pos[1] += enemy.body.vel[1] * dt;
        enemy.body.vel[0] *= enemy.body.damping;
        enemy.body.vel[1] *= enemy.body.damping;

        let hx = bounds.0 * 0.5 - enemy.body.radius;
        let hz = bounds.1 * 0.5 - enemy.body.radius;
        if enemy.body.pos[0] < -hx {
            enemy.body.pos[0] = -hx;
            enemy.body.vel[0] = -enemy.body.vel[0] * enemy.body.restitution;
        }
        if enemy.body.pos[0] > hx {
            enemy.body.pos[0] = hx;
            enemy.body.vel[0] = -enemy.body.vel[0] * enemy.body.restitution;
        }
        if enemy.body.pos[1] < -hz {
            enemy.body.pos[1] = -hz;
            enemy.body.vel[1] = -enemy.body.vel[1] * enemy.body.restitution;
        }
        if enemy.body.pos[1] > hz {
            enemy.body.pos[1] = hz;
            enemy.body.vel[1] = -enemy.body.vel[1] * enemy.body.restitution;
        }

        let dx = enemy.body.pos[0] - game.player_body.pos[0];
        let dz = enemy.body.pos[1] - game.player_body.pos[1];
        let dist = (dx * dx + dz * dz).sqrt();
        let min_dist = enemy.body.radius + game.player_body.radius;
        if dist < min_dist {
            let nx = if dist > 0.0001 { dx / dist } else { 1.0 };
            let nz = if dist > 0.0001 { dz / dist } else { 0.0 };
            let penetration = min_dist - dist;
            let inv_mass_sum = enemy.body.inv_mass + game.player_body.inv_mass;
            let correction = penetration / inv_mass_sum;
            game.player_body.pos[0] -= nx * correction * game.player_body.inv_mass;
            game.player_body.pos[1] -= nz * correction * game.player_body.inv_mass;
            enemy.body.pos[0] += nx * correction * enemy.body.inv_mass;
            enemy.body.pos[1] += nz * correction * enemy.body.inv_mass;

            let rel_vx = enemy.body.vel[0] - game.player_body.vel[0];
            let rel_vz = enemy.body.vel[1] - game.player_body.vel[1];
            let rel = rel_vx * nx + rel_vz * nz;
            if rel < 0.0 {
                let e = (enemy.body.restitution + game.player_body.restitution) * 0.5;
                let j = -(1.0 + e) * rel / inv_mass_sum;
                enemy.body.vel[0] += nx * j * enemy.body.inv_mass;
                enemy.body.vel[1] += nz * j * enemy.body.inv_mass;
                game.player_body.vel[0] -= nx * j * game.player_body.inv_mass;
                game.player_body.vel[1] -= nz * j * game.player_body.inv_mass;
            }
        }

        let hit_range = if enemy.is_boss { 1.3 } else { 0.9 };
        if dist < hit_range && game.player_inv_timer <= 0.0 {
            game.player_hp -= enemy.damage;
            game.player_inv_timer = 1.0;
        }

        if let Some(enemy_node) = scene.nodes.get_mut(enemy.node_idx) {
            let base_y = if enemy.is_boss { 0.7 } else { 0.4 };
            enemy_node.t = [enemy.body.pos[0], base_y, enemy.body.pos[1]];
            if enemy.is_boss {
                let pulse = 1.0 + 0.05 * (game.env_time * 2.2).sin();
                enemy_node.s = [2.2 * pulse, 2.2 * pulse, 2.2 * pulse];
                enemy_node.r[1] = game.env_time * 0.8;
            } else {
                enemy_node.s = [1.0, 1.0, 1.0];
            }
        }
    }

    if let Some(player_node) = scene.nodes.get_mut(player_idx) {
        player_node.t[0] = game.player_body.pos[0];
        player_node.t[2] = game.player_body.pos[1];
    }

    let player_pos = game.player_body.pos;
    for coin in game.coins.iter() {
        if let Some(coin_node) = scene.nodes.get(coin.node_idx) {
            if !is_visible(coin_node) {
                continue;
            }
            let coin_pos: [f32; 3] = coin_node.t;
            let dx = player_pos[0] - coin_pos[0];
            let dz = player_pos[1] - coin_pos[2];
            let dist_sq = dx * dx + dz * dz;
            if dist_sq < 1.0 {
                game.score += coin.value;
                game.coins_collected += 1;
                hide_node(scene, coin.node_idx);
            }
        }
    }

    for &hazard_idx in &game.hazards {
        if let Some(hazard_node) = scene.nodes.get(hazard_idx) {
            if !is_visible(hazard_node) {
                continue;
            }
            let dx = player_pos[0] - hazard_node.t[0];
            let dz = player_pos[1] - hazard_node.t[2];
            let dist_sq = dx * dx + dz * dz;
            if dist_sq < 1.0 && game.player_inv_timer <= 0.0 {
                game.player_hp -= 12.0;
                game.player_inv_timer = 0.8;
                game.player_body.vel[0] += dx * 1.5;
                game.player_body.vel[1] += dz * 1.5;
            }
        }
    }

    if let Some(relic_idx) = game.relic_node {
        if let Some(relic_node) = scene.nodes.get_mut(relic_idx) {
            relic_node.r[1] = game.env_time * 1.4;
            relic_node.t[1] = 0.7 + 0.12 * (game.env_time * 1.8).sin();
        }
        if let Some(relic_node) = scene.nodes.get(relic_idx) {
            if is_visible(relic_node) {
                let dx = player_pos[0] - relic_node.t[0];
                let dz = player_pos[1] - relic_node.t[2];
                if dx * dx + dz * dz < 1.2 {
                    hide_node(scene, relic_idx);
                    game.relic_node = None;
                    game.score += 50;
                    game.wave += 1;
                    if game.wave >= 3 {
                        spawn_boss(scene, game);
                    } else {
                        spawn_wave(scene, game);
                    }
                }
            }
        }
    }

    let enemies_alive = game.enemies.iter().any(|e| e.hp > 0.0);
    if !enemies_alive && game.coins_collected >= game.coins_total {
        if game.wave == 0 {
            game.wave = 1;
            spawn_wave(scene, game);
        } else if game.wave >= 3 {
            if !game.gate_open {
                game.gate_open = true;
                set_gates_open(scene, true);
            }
        } else if game.relic_node.is_none() {
            spawn_relic(scene, game);
        }
    }
}

fn spawn_wave(scene: &mut Scene, game: &mut GameState) {
    for enemy in &game.enemies {
        hide_node(scene, enemy.node_idx);
    }
    for coin in &game.coins {
        hide_node(scene, coin.node_idx);
    }
    game.enemies.clear();
    game.coins.clear();
    game.coins_collected = 0;
    game.coins_total = 0;
    game.gate_open = false;
    set_gates_open(scene, false);

    let num_enemies = 2 + game.wave * 2;
    let num_coins = 3 + game.wave;
    game.coins_total = num_coins;

    for i in 0..num_enemies {
        let angle = (i as f32 / num_enemies as f32) * 2.0 * std::f32::consts::PI;
        let dist = 5.0 + (i % 3) as f32 * 2.0;
        let pos = [angle.cos() * dist, 0.4, angle.sin() * dist];
        let node_id = format!("enemy_{}_{}", game.wave, i);
        let node_idx = add_node(scene, make_mesh_node(&node_id, "Enemy", pos, "enemy_sphere"));
        let mut body = Body2D::new([pos[0], pos[2]], 0.45, 1.0);
        body.restitution = 0.2;
        body.damping = 0.92;
        game.enemies.push(Enemy {
            node_idx,
            hp: 50.0 + game.wave as f32 * 10.0,
            speed: 1.5 + game.wave as f32 * 0.1,
            damage: 10.0,
            body,
            is_boss: false,
        });
    }

    for i in 0..num_coins {
        let angle = (i as f32 / num_coins as f32) * std::f32::consts::PI * 1.5 + (game.wave as f32);
        let dist = 3.0 + (i % 4) as f32 * 1.5;
        let pos = [angle.cos() * dist, 0.5, angle.sin() * dist];
        let node_id = format!("coin_{}_{}", game.wave, i);
        let node_idx = add_node(scene, make_mesh_node(&node_id, "Coin", pos, "coin_cylinder"));
        game.coins.push(Coin {
            node_idx,
            value: 5,
        });
    }
}

fn spawn_relic(scene: &mut Scene, game: &mut GameState) {
    if game.relic_node.is_some() {
        return;
    }
    let id = format!("relic_{}", game.wave);
    let mut node = make_mesh_node(&id, "Relic", [0.0, 0.7, 0.0], "crystal_shard");
    node.s = [1.3, 1.6, 1.3];
    let idx = add_node(scene, node);
    game.relic_node = Some(idx);
}

fn spawn_boss(scene: &mut Scene, game: &mut GameState) {
    for enemy in &game.enemies {
        hide_node(scene, enemy.node_idx);
    }
    game.enemies.clear();
    game.coins.clear();
    game.coins_collected = 0;
    game.coins_total = 0;
    game.gate_open = false;
    set_gates_open(scene, false);

    let id = format!("boss_{}", game.wave);
    let mut node = make_mesh_node(&id, "Boss", [0.0, 0.8, 6.5], "boss_core");
    node.s = [2.2, 2.2, 2.2];
    let node_idx = add_node(scene, node);
    let mut body = Body2D::new([0.0, 6.5], 0.9, 1.2);
    body.restitution = 0.1;
    body.damping = 0.9;
    game.enemies.push(Enemy {
        node_idx,
        hp: 260.0 + game.wave as f32 * 25.0,
        speed: 1.1,
        damage: 18.0,
        body,
        is_boss: true,
    });
}

fn glyph(ch: char) -> [u8; 7] {
    match ch {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111],
        '3' => [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        'A' | 'А' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' | 'Б' => [0b11111, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b11110],
        'C' | 'С' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' | 'Д' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' | 'Е' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' | 'Г' => [0b11111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000],
        'H' | 'Н' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' | 'И' => [0b10001, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b10001],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' | 'К' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' | 'Л' => [0b00011, 0b00101, 0b01001, 0b10001, 0b10001, 0b10001, 0b10001],
        'M' | 'М' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' | 'О' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' | 'Р' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' | 'Т' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' | 'У' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010],
        'X' | 'Х' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' | 'Ы' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' | 'З' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        'Й' => [0b01010, 0b00100, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001],
        'Ж' => [0b10101, 0b10101, 0b01110, 0b00100, 0b01110, 0b10101, 0b10101],
        'Ч' => [0b10001, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b00001],
        'Ш' => [0b10101, 0b10101, 0b10101, 0b10101, 0b10101, 0b10101, 0b11111],
        'Щ' => [0b10101, 0b10101, 0b10101, 0b10101, 0b10101, 0b10101, 0b11111],
        'Ф' => [0b00100, 0b01110, 0b10101, 0b10101, 0b01110, 0b00100, 0b00100],
        'Ц' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111],
        'Ь' => [0b10000, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b11110],
        'Э' => [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110],
        'Ю' => [0b10010, 0b10101, 0b10101, 0b11110, 0b10101, 0b10101, 0b10010],
        'Я' => [0b01111, 0b10001, 0b10001, 0b01111, 0b00101, 0b01001, 0b10001],
        '|' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '/' => [0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b00000, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00110, 0b00110],
        ' ' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000],
        _ => [0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000],
    }
}

fn draw_text(frame: &mut [u32], w: usize, h: usize, x: usize, y: usize, text: &str, color: u32, scale: usize) {
    let mut cursor_x = x;
    let mut cursor_y = y;
    let text = text.to_uppercase();
    for ch in text.chars() {
        if ch == '\n' {
            cursor_x = x;
            cursor_y += 8 * scale;
            continue;
        }
        let pattern = glyph(ch);
        for (row, bits) in pattern.iter().enumerate() {
            for col in 0..5 {
                if (bits >> (4 - col)) & 1 == 1 {
                    let px = cursor_x + col * scale;
                    let py = cursor_y + row * scale;
                    draw_rect(frame, w, h, px, py, scale, scale, color);
                }
            }
        }
        cursor_x += (6 * scale).max(1);
    }
}

fn draw_rect(frame: &mut [u32], w: usize, h: usize, x: usize, y: usize, rect_w: usize, rect_h: usize, color: u32) {
    for row in 0..rect_h {
        for col in 0..rect_w {
            let px = x + col;
            let py = y + row;
            if px < w && py < h {
                frame[py * w + px] = color;
            }
        }
    }
}

fn draw_texture(frame: &mut [u32], screen_w: usize, screen_h: usize, x: usize, y: usize, texture: &Texture, flip: bool) {
    let tex_w = texture.width as usize;
    let tex_h = texture.height as usize;

    for row in 0..tex_h {
        for col in 0..tex_w {
            let px = x + col;
            let py = y + row;

            if px < screen_w && py < screen_h {
                let tex_col = if flip { tex_w - 1 - col } else { col };
                let tex_color = texture.data[row * tex_w + tex_col];
                let alpha = (tex_color >> 24) & 0xFF;

                if alpha > 0 {
                    if alpha == 255 {
                        frame[py * screen_w + px] = tex_color;
                    } else {
                        let old_color = frame[py * screen_w + px];
                        let old_r = ((old_color >> 16) & 0xFF) as f32;
                        let old_g = ((old_color >> 8) & 0xFF) as f32;
                        let old_b = (old_color & 0xFF) as f32;

                        let new_r = ((tex_color >> 16) & 0xFF) as f32;
                        let new_g = ((tex_color >> 8) & 0xFF) as f32;
                        let new_b = (tex_color & 0xFF) as f32;

                        let a = alpha as f32 / 255.0;
                        let r = old_r * (1.0 - a) + new_r * a;
                        let g = old_g * (1.0 - a) + new_g * a;
                        let b = old_b * (1.0 - a) + new_b * a;

                        frame[py * screen_w + px] = (0xFF << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
                    }
                }
            }
        }
    }
}

fn draw_hud(frame: &mut [u32], w: usize, h: usize, game: &GameState, texture_manager: &TextureManager) {
    if let Some(ui_frame_texture) = texture_manager.get_texture("ui_frame") {
        draw_texture(frame, w, h, 0, 0, ui_frame_texture, false);
    } else {
        draw_rect(frame, w, h, 8, 8, 360, 90, 0xFF0F172A);
        draw_rect(frame, w, h, 8, 8, 360, 1, 0xFF1F2A44);
        draw_rect(frame, w, h, 8, 97, 360, 1, 0xFF1F2A44);
        draw_rect(frame, w, h, 8, h.saturating_sub(76), 360, 68, 0xFF0F172A);
        draw_rect(frame, w, h, 8, h.saturating_sub(76), 360, 1, 0xFF1F2A44);
        draw_rect(frame, w, h, 8, h.saturating_sub(9), 360, 1, 0xFF1F2A44);
    }
    let padding_x = 12;
    let mut y = 12;
    let enemies_left = game.enemies.iter().filter(|e| e.hp > 0.0).count() as u32;
    let coins_left = game.coins_total.saturating_sub(game.coins_collected);
    let boss_hp = game.enemies.iter().find(|e| e.is_boss && e.hp > 0.0).map(|e| e.hp);
    let status = if game.player_hp <= 0.0 {
        "Поражение"
    } else if game.paused {
        "Пауза"
    } else if boss_hp.is_some() {
        "БОСС"
    } else if game.relic_node.is_some() {
        "РЕЛИКВИЯ"
    } else if enemies_left == 0 && coins_left == 0 {
        "АЛТАРЬ"
    } else if enemies_left == 0 {
        "Сбор кристаллов"
    } else {
        "Бой"
    };
    let top = format!("{} | ВОЛНА {} | СЧЕТ {}", status, game.wave, game.score);
    draw_text(frame, w, h, padding_x, y, &top, 0xFFE7E2CC, 2);
    y += 18;
    let progress = if let Some(boss_hp) = boss_hp {
        format!("БОСС HP: {:.0} | ВРАГИ: {}", boss_hp.max(0.0), enemies_left)
    } else if game.relic_node.is_some() {
        "РЕЛИКВИЯ: ПОДОБРАТЬ".to_string()
    } else {
        format!(
            "КРИСТАЛЛЫ: {}/{} | ВРАГИ: {}",
            game.coins_collected.min(game.coins_total),
            game.coins_total,
            enemies_left
        )
    };
    draw_text(frame, w, h, padding_x, y, &progress, 0xFFD4F3A3, 2);
    y += 18;
    let fps = format!(
        "FPS: {} | {:.1} ms | AVG {:.1} ms",
        game.fps,
        game.frame_ms,
        game.avg_frame_ms
    );
    draw_text(frame, w, h, padding_x, y, &fps, 0xFFAAD1FF, 2);

    let bar_y = y + 16;
    let bar_w = 220;
    let hp_ratio = (game.player_hp / game.player_max.max(1.0)).clamp(0.0, 1.0);
    draw_rect(frame, w, h, padding_x, bar_y, bar_w, 10, 0xFF1A1A1A);
    draw_rect(
        frame,
        w,
        h,
        padding_x + 1,
        bar_y + 1,
        ((bar_w - 2) as f32 * hp_ratio) as usize,
        8,
        0xFF49E078,
    );
    let hp_text = format!("HP {:.0}/{}", game.player_hp.max(0.0), game.player_max);
    draw_text(frame, w, h, padding_x + 4, bar_y + 14, &hp_text, 0xFFFFFFFF, 2);

    let cd_y = bar_y + 34;
    let cd_ratio = if game.attack_cooldown <= 0.0 {
        1.0
    } else {
        (1.0 - (game.attack_cooldown / 0.45)).clamp(0.0, 1.0)
    };
    draw_rect(frame, w, h, padding_x, cd_y, bar_w, 8, 0xFF1A1A1A);
    draw_rect(
        frame,
        w,
        h,
        padding_x + 1,
        cd_y + 1,
        ((bar_w - 2) as f32 * cd_ratio) as usize,
        6,
        0xFF7BC5FF,
    );
    draw_text(frame, w, h, padding_x + 4, cd_y + 10, "АТАКА", 0xFFBFDFFF, 1);

    if game.hint_timer < HINT_DURATION {
        let hint_y = h.saturating_sub(84);
        draw_text(
            frame,
            w,
            h,
            padding_x,
            hint_y,
            "УПРАВЛЕНИЕ: WASD - ДВИЖЕНИЕ",
            0xFFFFFFFF,
            2,
        );
        draw_text(
            frame,
            w,
            h,
            padding_x,
            hint_y + 18,
            "SPACE - АТАКА | SHIFT - РЫВОК | E - ПРЫЖОК",
            0xFFFFFFFF,
            2,
        );
        draw_text(
            frame,
            w,
            h,
            padding_x,
            hint_y + 36,
            "C - СИДЕТЬ | Z - ЛЕЖАТЬ",
            0xFFFFFFFF,
            2,
        );
        draw_text(
            frame,
            w,
            h,
            padding_x,
            hint_y + 54,
            "P - ПАУЗА | R - РЕСТАРТ",
            0xFFFFFFFF,
            2,
        );
    }
}
