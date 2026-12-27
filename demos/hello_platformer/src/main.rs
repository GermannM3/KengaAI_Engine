//! Hello Platformer: a small 2D platformer slice on `renderer_2d` +
//! `kengai_physics2d` + `kengai_sprite`.
//!
//! A scripted hero (no window, fixed 60 Hz step) runs through a 36×12 tile
//! level: walks, jumps onto a one-way wooden platform (passing through it from
//! below), reaches the checkpoint flag (trigger + one-shot attack sprite clip
//! with a frame event), drops back to the ground, jumps onto a moving lift
//! that carries him up to a ledge, and reaches the goal flag.
//!
//! Rendering is offscreen (640×360 virtual, nearest, integer ×2 → 1280×720):
//! parallax background, tilemap, tile sprites, lift, flags, sparks and the
//! hero frame chosen by the `kengai_sprite` state machine. The final frame is
//! written to `argv[1]` (default `hello_platformer.ppm`); set
//! `HELLO_PLATFORMER_SHOTS=<dir>` to also save five key frames (`shot_0_idle`,
//! `shot_1_jump`, `shot_2_checkpoint`, `shot_3_lift`, `shot_4_goal`).
//!
//! Run: `cargo run --release -p hello_platformer --offline -- hello_platformer.ppm`

use kengai_physics2d::{Body2D, Controller2D, ControllerState, MoveInput, Vec2, World2D};
use kengai_sprite::{Clip, Condition, LoopMode, SpriteSheet, SpriteStateMachine, State};
use renderer_2d::{Atlas, Camera2D, Config2D, DrawList, FilterMode, Rect, Renderer2D, Texture, TileMap};

const VW: f32 = 640.0;
const VH: f32 = 360.0;
const TILE: f32 = 32.0;
const MAP_W: usize = 36;
const MAP_H: usize = 12;
const GROUND_ROW: usize = 8;
const DT: f32 = 1.0 / 60.0;

// Sprite state machine ids.
const ST_IDLE: usize = 0;
const ST_RUN: usize = 1;
const ST_JUMP: usize = 2;
const ST_ATTACK: usize = 3;
const FLAG_MOVING: u32 = 0;
const FLAG_GROUNDED: u32 = 1;
const TRIG_ATTACK: u32 = 10;
const EVENT_HIT: u32 = 100;

fn tile_y_top(row: usize) -> f32 {
    (GROUND_ROW - row) as f32
}

fn build_tiles() -> TileMap {
    let mut map = TileMap::new(MAP_W, MAP_H);
    let mut set = |x: usize, y: usize, v: u16| map.set(x, y, v);
    // Ground before the cliff (rows 8..11) and the raised cliff (rows 5..11).
    for x in 0..MAP_W {
        if x < 21 {
            for y in 8..MAP_H {
                set(x, y, if y == 8 { 1 } else if (x + y) % 7 == 0 { 3 } else { 2 });
            }
        } else {
            for y in 5..MAP_H {
                set(x, y, if y == 5 { 1 } else if (x * 3 + y) % 5 == 0 { 4 } else { 3 });
            }
        }
    }
    // One-way wooden platforms (pass from below, land on top).
    for x in 6..10 {
        set(x, 6, 5);
    }
    for x in 26..30 {
        set(x, 3, 5);
    }
    // Decorative water strip on the ground path and crates / lamp on the upper platform.
    for x in 12..15 {
        set(x, 7, 6);
    }
    set(28, 2, 12);
    set(27, 2, 11);
    map
}

fn build_hero_machine() -> SpriteStateMachine {
    let sheet = SpriteSheet::new(16, 16, 8, 4);
    let clips = vec![
        Clip::new("idle", vec![0, 1], 4.0, LoopMode::Loop),
        Clip::new("run", vec![2, 3, 4, 5], 10.0, LoopMode::Loop),
        Clip::new("jump", vec![6], 12.0, LoopMode::Loop),
        Clip::new("attack", vec![7, 8, 9], 12.0, LoopMode::Once).with_event(1, EVENT_HIT),
    ];
    let states = vec![
        State::new(0)
            .to(ST_ATTACK, Condition::trigger(TRIG_ATTACK))
            .to(ST_JUMP, Condition::not_flag(FLAG_GROUNDED))
            .to(ST_RUN, Condition::flag(FLAG_MOVING)),
        State::new(1)
            .to(ST_ATTACK, Condition::trigger(TRIG_ATTACK))
            .to(ST_JUMP, Condition::not_flag(FLAG_GROUNDED))
            .to(ST_IDLE, Condition::not_flag(FLAG_MOVING)),
        State::new(2)
            .to(ST_ATTACK, Condition::trigger(TRIG_ATTACK))
            .to(ST_IDLE, Condition::flag(FLAG_GROUNDED)),
        State::new(3).to(ST_IDLE, Condition::on_finish()),
    ];
    SpriteStateMachine::new(sheet, clips, states)
}

fn write_ppm(path: &str, pixels: &[u32], w: u32, h: u32) -> Result<(), String> {
    let mut out = Vec::with_capacity(pixels.len() * 3 + 32);
    out.extend_from_slice(format!("P6\n{w} {h}\n255\n").as_bytes());
    for &p in pixels {
        out.push(((p >> 16) & 0xFF) as u8);
        out.push(((p >> 8) & 0xFF) as u8);
        out.push((p & 0xFF) as u8);
    }
    std::fs::write(path, out).map_err(|e| e.to_string())
}

struct Scene {
    atlas_tex: u32,
    hero_tex: u32,
    bg_id: u32,
    hero_uv: [f32; 4],
    hero_pos: [f32; 2],
    lift: [f32; 4], // left, top, width, height in pixels
    checkpoint: bool,
    goal: bool,
    time: f32,
}

#[allow(clippy::too_many_arguments)]
fn render_scene(
    r: &mut Renderer2D,
    scene: &Scene,
    map: &TileMap,
    atlas: &Atlas,
    cam: &Camera2D,
    bg_size: [f32; 2],
    draw: &mut DrawList,
    out_path: &str,
) -> Result<(), String> {
    draw.clear();
    // 1) Parallax sky + city backdrop.
    let p = [0.15f32, 0.10];
    let bg_dst = Rect::new(
        p[0] * cam.pos[0] - VW * 0.5 - 24.0,
        p[1] * cam.pos[1] - VH * 0.5 - 14.0,
        bg_size[0] * 2.2,
        bg_size[1] * 2.2,
    );
    draw.push_texture(scene.bg_id, bg_dst, [1.0; 4], p, -10.0);
    // 2) Tilemap (16 px tiles drawn at 32 px = 2×, nearest).
    let _n_tiles = draw.push_tilemap(
        scene.atlas_tex,
        atlas,
        map,
        [TILE, TILE],
        [0.0, 0.0],
        cam,
        [VW, VH],
        [1.0, 1.0],
        [1.0; 4],
        0.0,
    );
    // 3) Moving lift (metal plate tiles).
    for k in 0..3 {
        let dst = Rect::new(scene.lift[0] + k as f32 * scene.lift[2] / 3.0, scene.lift[1], scene.lift[2] / 3.0, scene.lift[3]);
        draw.push_atlas_tile(scene.atlas_tex, atlas, 7, dst, [1.0; 4], [1.0, 1.0], 0.5);
    }
    // 4) Checkpoint and goal flags (off / lit sprites).
    let cp_flag = if scene.checkpoint { 9 } else { 8 };
    let goal_flag = if scene.goal { 9 } else { 8 };
    draw.push_atlas_tile(scene.atlas_tex, atlas, cp_flag, Rect::new(7.0 * TILE, 5.0 * TILE, TILE, TILE), [1.0; 4], [1.0, 1.0], 1.2);
    draw.push_atlas_tile(scene.atlas_tex, atlas, goal_flag, Rect::new(30.0 * TILE, 4.0 * TILE, TILE, TILE), [1.0; 4], [1.0, 1.0], 1.2);
    // 5) Floating sparks (checkpoint / lift / goal).
    let sparks = [(6.4f32, 5.15f32), (9.4, 5.05), (18.2, 4.4), (21.8, 5.4), (29.2, 5.35), (31.6, 5.6)];
    for (i, (sx, sy)) in sparks.iter().enumerate() {
        let bob = ((scene.time * 2.4 + i as f32 * 1.3).sin()) * 4.0;
        let px = sx * TILE;
        let py = (GROUND_ROW as f32 - sy) * TILE;
        draw.push_atlas_tile(
            scene.atlas_tex,
            atlas,
            10,
            Rect::new(px, py + bob, 24.0, 24.0),
            [1.0, 1.0, 1.0, 0.92],
            [1.0, 1.0],
            1.5,
        );
    }
    // 6) Hero: frame from the kengai_sprite state machine.
    let hx = scene.hero_pos[0] * TILE - 16.0;
    let hy = (GROUND_ROW as f32 - scene.hero_pos[1]) * TILE - 16.0;
    draw.push_raw(scene.hero_tex, scene.hero_uv, Rect::new(hx, hy, 32.0, 32.0), [1.0; 4], [1.0, 1.0], 2.0);

    let cfg = Config2D {
        virtual_size: [640, 360],
        output_size: [1280, 720],
        filter: FilterMode::Nearest,
        integer_scale: true,
        clear: [0.02, 0.03, 0.08, 1.0],
        post: renderer_2d::PostSettings::default(),
    };
    let res = match r.render(draw, cam, &cfg) {
        Ok(px) => write_ppm(out_path, px, cfg.output_size[0], cfg.output_size[1]),
        Err(e) => Err(e),
    };
    res
}

fn main() {
    let out_path = std::env::args().nth(1).unwrap_or_else(|| "hello_platformer.ppm".to_string());
    let shots_dir = std::env::var("HELLO_PLATFORMER_SHOTS").ok();

    let atlas = Atlas::from_grid_png(include_bytes!("../assets/tiles.png"), 16, 16).expect("decode tiles.png");
    let hero_tex_data = Texture::from_image_bytes(include_bytes!("../assets/hero.png")).expect("decode hero.png");
    let bg_data = Texture::from_image_bytes(include_bytes!("../assets/bg.png")).expect("decode bg.png");
    let bg_size = [bg_data.width as f32, bg_data.height as f32];
    let mut r = match Renderer2D::new() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("[hello_platformer] GPU недоступен: {e}");
            std::process::exit(1);
        }
    };
    println!("[hello_platformer] GPU backend: {} ({})", r.adapter_name, r.backend);
    let atlas_tex = r.create_texture(&atlas.texture);
    let hero_tex = r.create_texture(&hero_tex_data);
    let bg_id = r.create_texture(&bg_data);

    let map = build_tiles();
    let mut machine = build_hero_machine();

    // ----- physics world -----
    let mut world = World2D::new();
    let ground = world.add_solid(Vec2::new(10.5, -2.0), Vec2::new(10.5, 2.0)); // ground top y = 0, x 0..21
    world.add_solid(Vec2::new(-0.5, 3.0), Vec2::new(0.5, 5.0)); // left wall
    world.add_solid(Vec2::new(28.5, -0.5), Vec2::new(7.5, 3.5)); // cliff top y = 3, x 21..36
    let mut one_ways = Vec::new();
    for x in 6..10 {
        one_ways.push(world.add_one_way(Vec2::new(x as f32 + 0.5, 1.5), Vec2::new(0.5, 0.5))); // top y = 2
    }
    for x in 26..30 {
        one_ways.push(world.add_one_way(Vec2::new(x as f32 + 0.5, 4.5), Vec2::new(0.5, 0.5))); // top y = 5
    }
    let lift = world.add_moving(Vec2::new(20.0, 0.35), Vec2::new(1.3, 0.2), Vec2::new(0.0, 1.25));
    let checkpoint_trigger = world.add_trigger(Vec2::new(7.5, 2.5), Vec2::new(0.35, 0.5));
    let goal_trigger = world.add_trigger(Vec2::new(30.5, 3.6), Vec2::new(0.4, 0.6));

    let mut body = Body2D::new(Vec2::new(2.0, 0.48), Vec2::new(0.32, 0.48));
    let mut state = ControllerState::default();
    let cfg = Controller2D {
        run_speed: 4.5,
        jump_speed: 11.0,
        gravity: -28.0,
        ..Controller2D::default()
    };
    let mut draw = DrawList::new();

    // ----- scripted run -----
    let mut t = 0.0f32;
    let mut stage = 0u8;
    let mut moving = false;
    let mut jumped_platform = false;
    let mut jumped_lift = false;
    let mut checkpoint = false;
    let mut goal = false;
    let mut checkpoint_t = 0.0f32;
    let mut goal_t = 0.0f32;
    let mut attack_done = false;
    let mut prev_state = machine.current();
    let mut hits = 0u32;
    let mut transitions = 0u32;
    let mut jump_press = false;
    let mut jump_hold = 0.0f32;
    let mut lift_dir = 1.0f32;
    let mut lift_dwell = 0.0f32;
    let mut shot_done = [false; 5];
    let mut last_ms = 0.0f32;
    let mut last_quads = 0usize;
    let mut last_batches = 0usize;
    let mut frames = 0u32;

    loop {
        frames += 1;
        // Lift control: move at 1.25 u/s, dwell at both ends (top flush with the ledge at y = 3.0).
        {
            let ly = world.collider(lift).unwrap().aabb.center().y;
            if lift_dwell > 0.0 {
                lift_dwell -= DT;
                world.collider_mut(lift).unwrap().velocity = Vec2::ZERO;
            } else if lift_dir > 0.0 && ly + 1.25 * DT >= 2.80 {
                let dy = 2.80 - ly;
                let c = world.collider_mut(lift).unwrap();
                c.aabb = c.aabb.translated(Vec2::new(0.0, dy));
                c.velocity = Vec2::ZERO;
                if state.on_ground && state.ground == Some(lift) {
                    body.pos.y += dy; // the rider moves with the snapped platform
                }
                lift_dir = -1.0;
                lift_dwell = 0.55;
            } else if lift_dir < 0.0 && ly - 1.25 * DT <= 0.35 {
                let dy = 0.35 - ly;
                let c = world.collider_mut(lift).unwrap();
                c.aabb = c.aabb.translated(Vec2::new(0.0, dy));
                c.velocity = Vec2::ZERO;
                if state.on_ground && state.ground == Some(lift) {
                    body.pos.y += dy;
                }
                lift_dir = 1.0;
                lift_dwell = 0.45;
            } else {
                world.collider_mut(lift).unwrap().velocity = Vec2::new(0.0, lift_dir * 1.25);
            }
        }
        let ly = world.collider(lift).unwrap().aabb.center().y;
        let px = body.pos.x;
        let py = body.pos.y;
        let grounded = state.on_ground;
        let ground_id = state.ground;
        let on_lift = grounded && ground_id == Some(lift);
        let mut want_jump = false;

        match stage {
            // 0) Walk right, jump onto the one-way platform, land on it.
            0 => {
                if grounded && !jumped_platform && px >= 5.0 {
                    jumped_platform = true;
                    want_jump = true;
                    moving = false;
                } else if !grounded {
                    moving = px < 7.15;
                } else {
                    moving = px < 5.0;
                }
                if grounded && py > 1.5 && ground_id != Some(ground) {
                    stage = 1;
                    moving = false;
                    println!("[hello_platformer] t={:.2} landed on one-way platform at ({:.2}, {:.2})", t, px, py);
                }
            }
            // 1) Walk to the checkpoint flag, slash it (attack clip), wait for the clip to end.
            1 => {
                if !checkpoint {
                    moving = px < 7.25;
                } else {
                    moving = false;
                    if attack_done && t - checkpoint_t > 0.9 {
                        stage = 2;
                    }
                }
            }
            // 2) Walk off the platform and drop to the ground.
            2 => {
                moving = true;
                if grounded && py < 0.7 {
                    stage = 3;
                    moving = false;
                    println!("[hello_platformer] t={:.2} back on the ground at x={:.2}", t, px);
                }
            }
            // 3) Walk to the lift boarding spot, jump onto the lift when it is at the bottom.
            3 => {
                if !jumped_lift {
                    if px < 17.6 {
                        moving = true;
                    } else if grounded && ly <= 0.37 {
                        moving = false;
                        jumped_lift = true;
                        want_jump = true;
                        println!("[hello_platformer] t={:.2} jumping onto the lift (lift y={:.2})", t, ly);
                    } else {
                        moving = false;
                    }
                } else if !grounded {
                    moving = px < 19.3;
                } else {
                    moving = false;
                }
                if on_lift {
                    stage = 4;
                    moving = false;
                    println!("[hello_platformer] t={:.2} riding the lift at ({:.2}, {:.2})", t, px, py);
                }
            }
            // 4) Ride the lift up; step onto the ledge when the lift is flush with it.
            4 => {
                moving = ly > 2.68;
                if grounded && ground_id != Some(lift) && py > 2.9 {
                    stage = 5;
                    println!("[hello_platformer] t={:.2} stepped onto the ledge at x={:.2}", t, px);
                }
            }
            // 5) Walk to the goal flag and finish with the attack clip.
            5 => {
                moving = !goal && px < 30.15;
                if goal && attack_done && t - goal_t > 0.8 {
                    stage = 6;
                }
            }
            _ => moving = false,
        }
        if stage == 6 {
            break;
        }
        if t > 14.0 {
            let lc = world.collider(lift).unwrap();
            eprintln!(
                "[hello_platformer] script timed out at stage {stage}, pos=({:.2},{:.2}) lift_y={:.2} lift_vel=({:.2},{:.2}) dwell={:.2} dir={:.1} ground={:?} on_ground={}",
                body.pos.x, body.pos.y, lc.aabb.center().y, lc.velocity.x, lc.velocity.y, lift_dwell, lift_dir, state.ground, state.on_ground
            );
            std::process::exit(2);
        }

        // Inputs (jump timers are updated before building the frame input so the
        // jump starts with `jump_held = true`).
        if want_jump && jump_hold <= 0.0 {
            jump_press = true;
            jump_hold = 0.32;
        }
        let inp = MoveInput {
            move_x: if moving { 1.0 } else { 0.0 },
            jump: jump_press,
            jump_held: jump_hold > 0.0,
            drop: false,
        };
        jump_press = false;
        if jump_hold > 0.0 {
            jump_hold -= DT;
        }

        // Physics step.
        world.step(&mut body, &mut state, &cfg, &inp, DT);
        for ev in &world.events {
            if ev.collider == checkpoint_trigger && ev.entered && !checkpoint {
                checkpoint = true;
                checkpoint_t = t;
                attack_done = false;
                machine.trigger(TRIG_ATTACK);
                println!("[hello_platformer] t={:.2} trigger: checkpoint reached", t);
            }
            if ev.collider == goal_trigger && ev.entered && !goal {
                goal = true;
                goal_t = t;
                attack_done = false;
                machine.trigger(TRIG_ATTACK);
                println!("[hello_platformer] t={:.2} trigger: goal reached", t);
            }
        }

        // Sprite state machine: flags + update + frame events.
        machine.set_bool(FLAG_MOVING, moving);
        machine.set_bool(FLAG_GROUNDED, state.on_ground);
        let events = machine.update(DT);
        for ev in events {
            if ev == EVENT_HIT {
                hits += 1;
                println!("[hello_platformer] t={:.2} sprite event: hit frame ({})", t, hits);
            }
        }
        if machine.current() != prev_state {
            transitions += 1;
            prev_state = machine.current();
        }
        if prev_state != ST_ATTACK && machine.current() != ST_ATTACK {
            // attack clip finished (returned to idle)
            let was_attack = transitions > 0 && machine.last_transition == Some((ST_ATTACK, ST_IDLE));
            if was_attack {
                attack_done = true;
            }
        }
        let hero_uv = machine.uv().unwrap_or([0.0, 0.0, 0.125, 0.25]);

        t += DT;

        // Key-frame screenshots.
        if let Some(dir) = &shots_dir {
            let lift_c = world.collider(lift).unwrap().aabb;
            let lift_rect = [
                lift_c.min.x * TILE,
                (GROUND_ROW as f32 - lift_c.max.y) * TILE,
                (lift_c.max.x - lift_c.min.x) * TILE,
                (lift_c.max.y - lift_c.min.y) * TILE,
            ];
            let want: Option<usize> = if !shot_done[0] && t >= 0.25 {
                Some(0)
            } else if !shot_done[1] && stage == 0 && !state.on_ground && body.pos.y > 1.2 && body.vel.y > 0.0 {
                Some(1)
            } else if !shot_done[2] && machine.current() == ST_ATTACK && checkpoint && !goal {
                Some(2)
            } else if !shot_done[3] && stage == 4 && on_lift && ly > 1.2 {
                Some(3)
            } else if !shot_done[4] && machine.current() == ST_ATTACK && goal {
                Some(4)
            } else {
                None
            };
            if let Some(i) = want {
                shot_done[i] = true;
                let names = ["shot_0_idle", "shot_1_jump", "shot_2_checkpoint", "shot_3_lift", "shot_4_goal"];
                let cam = Camera2D::new(
                    [(body.pos.x * TILE + 50.0).clamp(VW * 0.5, MAP_W as f32 * TILE - VW * 0.5), 190.0],
                    1.0,
                );
                let scene = Scene {
                    atlas_tex,
                    hero_tex,
                    bg_id,
                    hero_uv,
                    hero_pos: [body.pos.x, body.pos.y],
                    lift: lift_rect,
                    checkpoint,
                    goal,
                    time: t,
                };
                let path = format!("{}/{}.ppm", dir, names[i]);
                let _ = render_scene(&mut r, &scene, &map, &atlas, &cam, bg_size, &mut draw, &path);
                last_ms = r.last_ms;
                last_quads = r.last_quads;
                last_batches = r.last_batches;
            }
        }
    }

    // Final frame.
    let lift_c = world.collider(lift).unwrap().aabb;
    let lift_rect = [
        lift_c.min.x * TILE,
        (GROUND_ROW as f32 - lift_c.max.y) * TILE,
        (lift_c.max.x - lift_c.min.x) * TILE,
        (lift_c.max.y - lift_c.min.y) * TILE,
    ];
    let cam = Camera2D::new(
        [(body.pos.x * TILE + 50.0).clamp(VW * 0.5, MAP_W as f32 * TILE - VW * 0.5), 190.0],
        1.0,
    );
    let scene = Scene {
        atlas_tex,
        hero_tex,
        bg_id,
        hero_uv: machine.uv().unwrap_or([0.0, 0.0, 0.125, 0.25]),
        hero_pos: [body.pos.x, body.pos.y],
        lift: lift_rect,
        checkpoint,
        goal,
        time: t,
    };
    // Render once (also refreshes renderer counters).
    let res = render_scene(&mut r, &scene, &map, &atlas, &cam, bg_size, &mut draw, &out_path);
    last_ms = r.last_ms;
    last_quads = r.last_quads;
    last_batches = r.last_batches;

    let success = checkpoint && goal && hits >= 2 && body.pos.x > 29.9 && (body.pos.y - 3.48).abs() < 0.05;
    println!(
        "[hello_platformer] steps={} sim={:.2}s quads={} batches={} render={:.2} ms",
        frames, t, last_quads, last_batches, last_ms
    );
    println!(
        "[hello_platformer] stage={} checkpoint={} goal={} hits={} transitions={} final_pos=({:.2}, {:.2}) ground={:?}",
        stage, checkpoint, goal, hits, transitions, body.pos.x, body.pos.y, state.ground.map(|g| {
            if g == ground {
                "ground".to_string()
            } else if g == lift {
                "lift".to_string()
            } else if one_ways.contains(&g) {
                "one-way".to_string()
            } else {
                format!("collider {}", g)
            }
        })
    );
    match res {
        Ok(()) => println!("[hello_platformer] saved {out_path} (1280x720)"),
        Err(e) => {
            eprintln!("[hello_platformer] ошибка рендера/записи: {e}");
            std::process::exit(1);
        }
    }
    if success {
        println!("[hello_platformer] OK: physics + sprite state machine script completed");
    } else {
        eprintln!("[hello_platformer] FAIL: script did not reach the expected end state");
        std::process::exit(2);
    }
}
