//! Hello Nightwatch: a scripted night-patrol ARPG slice on `renderer_2d`
//! (v0.2: rotated quads + additive blending) and `kengai_audio`.
//!
//! Art pipeline (v3.6): the rainy night intersection plate (`assets/street.png`) and the
//! hero idle sprite come from the local SDXL pipeline; the character animation poses are
//! the NightWatch AI pack (`D:\NightWatch\assets\sprites\ai`, manifest copied to
//! `assets/anim_manifest.json`): hero idle/cast_v2/slash_v2/hit_v2/guard, werewolf
//! idle/walk/lunge/dead (in the `ghoul_*.png` slots) and alpha boss. Timings and motion
//! parameters (bob, walk fps, lunge/hit scale pulses, death squash/sink/rotate) follow
//! that manifest through the engine crate `kengai_assets2d` (JSON manifest parser,
//! clip library, animation state machine, PNG/WebP loader); sprites are decoded by
//! `kengai_assets2d::image_io` and uploaded via `renderer_2d::Texture::from_rgba`.
//! The interior plate, fx atlas, HUD and cast bars are unchanged.
//!
//! No window: a fixed 60 Hz script (5.7 s) drives five ghouls that close in on the
//! hunter, claw him once, get lashed by "White Lash" (chain lightning), two are cut
//! down by a blade slash, the rest are finished by "Chain Storm". Rendering is
//! offscreen 1280x720 (Linear, 1:1): graded Blender plate with baked rain and wet
//! highlights, animated additive glows on headlights / ad panels / lamps, additive
//! electric aura, rotating bolts, chain-lightning beads, rotating whip arcs and
//! blade crescent, additive impact bursts and sparks, 140 additive rain streaks,
//! splash rings and puddle ripples, orb fills behind the HUD overlay, two cast bars.
//!
//! The final frame is written to `argv[1]` (default `hello_nightwatch.ppm`).
//! `HELLO_NIGHTWATCH_SHOTS=<dir>` saves six key frames (`shot_0_approach`,
//! `shot_1_cast`, `shot_2_lash`, `shot_3_melee`, `shot_4_storm`,
//! `shot_5_aftermath`). `HELLO_NIGHTWATCH_AUDIO=<file.wav>` also renders the
//! 6 s stereo soundscape offline through `kengai_audio` and writes PCM16 WAV.
//!
//! Run: `cargo run --release -p hello_nightwatch --offline -- hello_nightwatch.ppm`
//! Windowed playback (P0-1 `kengai_shell`): `cargo run --release -p hello_nightwatch --offline -- --play`
//! opens a 1280x720 window (vsync, 60 FPS, FPS + frame counter in the title), loops the three-scene
//! slice in real time; WASD/arrows move the hunter, Space pauses, R restarts, F11 fullscreen, Esc closes.

use kengai_audio::{bandpass, delay, encode_wav_pcm16, highpass, lowpass, noise_burst, reverb, tone, AudioMixer, PlayParams, Wave};
use renderer_2d::{Atlas, Camera2D, Config2D, DrawList, FilterMode, Rect, Renderer2D, Texture};
use std::sync::Arc;

const VW: f32 = 1280.0;
const VH: f32 = 720.0;
const DT: f32 = 1.0 / 60.0;

// fx.png atlas cells (4x4 grid of 256x256).
const GLOW: usize = 0;
const AURA: usize = 1;
const RAIN: usize = 2;
const SPARK: usize = 3;
const SPLASH: usize = 4;
const BOLT: usize = 5;
const HERO_IDLE: usize = 6;
const HERO_CAST: usize = 7;
const GHOUL_A: usize = 8;
const GHOUL_B: usize = 9;
const GHOUL_LUNGE: usize = 10;
const GHOUL_DEAD: usize = 11;
const BURST: usize = 12;
const WHIP: usize = 13;
const SLASH: usize = 14;
const FLARE: usize = 15;
const FX_CELLS: usize = 16;

// Script timeline (seconds).
const T_HURT: f32 = 1.20;
const CAST1_START: f32 = 1.35;
const T_LASH: f32 = 1.95;
const T_SLASH_VFX: f32 = 3.20;
const T_MELEE: f32 = 3.25;
const CAST2_START: f32 = 3.95;
const T_STORM: f32 = 4.30;
// Scene cuts (like the reference: street fight -> interior with loot -> boss).
const T_CUT_INTERIOR: f32 = 5.70;
const T_CUT_BOSS: f32 = 7.20;
const T_SLAM: f32 = 8.20;
const T_ROAR: f32 = 9.05;
const T_END: f32 = 9.60;
const SHOT_COUNT: usize = 10;
// On-screen target heights (px) — sprites are scaled by height so any source resolution fits.
const HERO_PX: f32 = 205.0;
const GHOUL_PX: f32 = 132.0;
const BOSS_PX: f32 = 250.0;

// AI animation pose pack manifest (NightWatch), embedded and parsed by `kengai_assets2d`:
// actor states, textures, fps, hold_s and parsed motion parameters drive the demo (no hard-coded timings).
const ANIM_MANIFEST: &str = include_str!("../assets/anim_manifest.json");

const HERO_HOME: [f32; 2] = [640.0, 452.0];
const RAIN_DROPS: usize = 140;
const N_GHOULS: usize = 5;

#[derive(Clone, Copy, PartialEq)]
enum HitKind {
    Lash,
    Melee,
    Storm,
}

struct HitDef {
    t: f32,
    ghoul: usize,
    kind: HitKind,
}

const HITS: [HitDef; 9] = [
    HitDef { t: T_LASH, ghoul: 0, kind: HitKind::Lash },
    HitDef { t: T_LASH + 0.02, ghoul: 1, kind: HitKind::Lash },
    HitDef { t: T_LASH + 0.05, ghoul: 2, kind: HitKind::Lash },
    HitDef { t: T_LASH + 0.08, ghoul: 3, kind: HitKind::Lash },
    HitDef { t: T_MELEE, ghoul: 2, kind: HitKind::Melee },
    HitDef { t: T_MELEE + 0.05, ghoul: 3, kind: HitKind::Melee },
    HitDef { t: T_STORM, ghoul: 0, kind: HitKind::Storm },
    HitDef { t: T_STORM + 0.05, ghoul: 1, kind: HitKind::Storm },
    HitDef { t: T_STORM + 0.10, ghoul: 4, kind: HitKind::Storm },
];

struct Ghoul {
    home: [f32; 2],
    ring: [f32; 2],
    arrive: f32,
    lunge_at: f32,
    phase: f32,
    hp: f32,
    alive: bool,
    dead_since: f32,
    cur: [f32; 2],
}

impl Ghoul {
    fn new(home: [f32; 2], ring: [f32; 2], arrive: f32, lunge_at: f32, phase: f32) -> Self {
        Self {
            home,
            ring,
            arrive,
            lunge_at,
            phase,
            hp: 1.0,
            alive: true,
            dead_since: -1.0,
            cur: home,
        }
    }
}

fn base_ghouls() -> [Ghoul; N_GHOULS] {
    [
        Ghoul::new([312.0, 168.0], [566.0, 336.0], 1.85, T_LASH, 0.3),
        Ghoul::new([884.0, 196.0], [730.0, 352.0], 1.80, T_LASH, 1.7),
        Ghoul::new([262.0, 470.0], [520.0, 430.0], 1.10, T_HURT, 2.9),
        Ghoul::new([842.0, 524.0], [752.0, 446.0], 1.85, T_LASH, 4.1),
        Ghoul::new([1000.0, 300.0], [812.0, 404.0], 2.95, 0.0, 5.3),
    ]
}

fn hash(a: u32, b: u32) -> f32 {
    let mut x = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77);
    x ^= x >> 13;
    x = x.wrapping_mul(0xC2B2_AE35);
    x ^= x >> 16;
    (x & 0x00FF_FFFF) as f32 / 16_777_216.0
}

fn norm(v: [f32; 2]) -> [f32; 2] {
    let l = (v[0] * v[0] + v[1] * v[1]).sqrt().max(1e-5);
    [v[0] / l, v[1] / l]
}

fn col(r: f32, g: f32, b: f32, a: f32) -> [f32; 4] {
    [r, g, b, a]
}

fn cell_uv(tile: usize, flip: bool) -> [f32; 4] {
    let c = (tile % 4) as f32;
    let r = (tile / 4) as f32;
    let (u0, v0) = (c * 0.25, r * 0.25);
    if flip {
        [u0 + 0.25, v0, u0, v0 + 0.25]
    } else {
        [u0, v0, u0 + 0.25, v0 + 0.25]
    }
}

fn hero_pos(t: f32) -> [f32; 2] {
    let mut p = HERO_HOME;
    // short step into the melee slash and back
    let d = t - (T_SLASH_VFX - 0.04);
    if d > 0.0 && d < 0.34 {
        let s = (std::f32::consts::PI * d / 0.34).sin();
        p[0] += 16.0 * s;
        p[1] += 8.0 * s;
    }
    p
}

fn hero_hand(t: f32) -> [f32; 2] {
    let h = hero_pos(t);
    let raise = if (t >= CAST1_START && t <= T_LASH + 0.05) || (t >= CAST2_START && t <= T_STORM + 0.25) { 1.0 } else { 0.0 };
    [h[0] + 46.0 + 6.0 * raise, h[1] - 152.0 - 20.0 * raise]
}

fn ghoul_pos(g: &Ghoul, t: f32, hero: [f32; 2]) -> [f32; 2] {
    let a = (t / g.arrive).clamp(0.0, 1.0);
    let e = 1.0 - (1.0 - a) * (1.0 - a);
    let mut x = g.home[0] + (g.ring[0] - g.home[0]) * e;
    let mut y = g.home[1] + (g.ring[1] - g.home[1]) * e;
    let dir = norm([g.ring[0] - hero[0], g.ring[1] - hero[1]]);
    let mut kb_events: Vec<(f32, f32)> = Vec::new();
    if t >= T_LASH {
        kb_events.push((T_LASH, 44.0));
    }
    if t >= T_MELEE && (g.phase == 2.9 || g.phase == 4.1) {
        kb_events.push((T_MELEE, 0.0));
    }
    if t >= T_STORM {
        kb_events.push((T_STORM, 52.0));
    }
    for (ht, dist) in kb_events {
        let k = 1.0 - ((t - ht) / 0.34).clamp(0.0, 1.0);
        let ke = k * k;
        x += dir[0] * dist * ke;
        y += dir[1] * dist * ke;
        if dist == 0.0 {
            x += dir[0] * 26.0 * ke;
            y += dir[1] * 26.0 * ke;
        }
    }
    if g.lunge_at > 0.0 {
        let d = t - (g.lunge_at - 0.32);
        if d > 0.0 && d < 0.64 {
            let s = (std::f32::consts::PI * d / 0.64).sin();
            let to_hero = norm([hero[0] - g.ring[0], hero[1] - g.ring[1]]);
            x += to_hero[0] * 44.0 * s;
            y += to_hero[1] * 44.0 * s;
        }
    }
    [x, y]
}

struct Splash {
    x: f32,
    y: f32,
    t0: f32,
    size: f32,
}

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x & 0x00FF_FFFF) as f32 / 16_777_216.0
    }
}

struct State {
    t: f32,
    ghouls: [Ghoul; N_GHOULS],
    hero: [f32; 2],
    hp: f32,
    mana: f32,
    splashes: Vec<Splash>,
    flash_t: f32,
    flash_kind: HitKind,
    hits_done: usize,
    hits_processed: usize,
    casts_done: usize,
    hero_hurt: bool,
    splashes_spawned: u32,
    rain_seed: u32,
    slam_done: bool,
    roar_done: bool,
    shake: [f32; 2],
}

impl State {
    fn new() -> Self {
        Self {
            t: 0.0,
            ghouls: base_ghouls(),
            hero: HERO_HOME,
            hp: 1.0,
            mana: 1.0,
            splashes: Vec::new(),
            flash_t: -10.0,
            flash_kind: HitKind::Lash,
            hits_done: 0,
            hits_processed: 0,
            casts_done: 0,
            hero_hurt: false,
            splashes_spawned: 0,
            rain_seed: 0,
            slam_done: false,
            roar_done: false,
            shake: [0.0, 0.0],
        }
    }

    fn step(&mut self, rng: &mut Rng) {
        let t = self.t;
        if t >= T_CUT_INTERIOR {
            // ---- scene 2 (interior) and scene 3 (boss) ----
            if t < T_CUT_BOSS {
                self.hero = [430.0, 452.0];
            } else {
                self.hero = [470.0, 566.0];
                if t >= T_SLAM && !self.slam_done {
                    self.slam_done = true;
                    self.hp = (self.hp - 0.26).max(0.05);
                    println!("[hello_nightwatch] t={:.2} scene boss: ground slam, hero hp {:.0}%", t, self.hp * 100.0);
                }
                if t >= T_ROAR && !self.roar_done {
                    self.roar_done = true;
                    println!("[hello_nightwatch] t={:.2} scene boss: alpha ghoul roars", t);
                }
            }
            let mut sx = 0.0;
            let mut sy = 0.0;
            for (t0, amp, decay) in [(T_SLAM, 16.0f32, 7.0f32), (T_ROAR, 6.0, 10.0)] {
                let d = t - t0;
                if d >= 0.0 && d < 0.7 {
                    let a = amp * (-d * decay).exp();
                    sx += a * (t * 97.0).sin();
                    sy += a * (t * 83.0 + 1.3).cos();
                }
            }
            self.shake = [sx, sy];
            return;
        }
        self.hero = hero_pos(t);

        // ---- scripted events ----
        if !self.hero_hurt && t >= T_HURT {
            self.hero_hurt = true;
            self.hp = (self.hp - 0.18).max(0.05);
            println!("[hello_nightwatch] t={:.2} hero clawed: hp {:.0}%", t, self.hp * 100.0);
        }
        if self.casts_done == 0 && t >= T_LASH - 1e-4 {
            self.casts_done = 1;
            self.mana = (self.mana - 0.42).max(0.0);
            self.flash_t = T_LASH;
            self.flash_kind = HitKind::Lash;
        }
        if self.casts_done == 1 && t >= T_STORM - 1e-4 {
            self.casts_done = 2;
            self.mana = (self.mana - 0.36).max(0.0);
            self.flash_t = T_STORM;
            self.flash_kind = HitKind::Storm;
        }
        // mana trickle when not casting
        if !(t >= CAST1_START && t <= T_LASH) && !(t >= CAST2_START && t <= T_STORM) {
            self.mana = (self.mana + 0.035 * DT).min(1.0);
        }

        while self.hits_processed < HITS.len() && t >= HITS[self.hits_processed].t - 1e-4 {
            let h = &HITS[self.hits_processed];
            let gi = h.ghoul;
            let g = &self.ghouls[gi];
            let lethal = match h.kind {
                HitKind::Lash => false,
                HitKind::Melee | HitKind::Storm => true,
            };
            let dmg = match h.kind {
                HitKind::Lash => 0.42,
                HitKind::Melee => 1.0,
                HitKind::Storm => 1.0,
            };
            let hp_before = g.hp;
            let alive_before = g.alive;
            let pos = g.cur;
            let kind_name = match h.kind {
                HitKind::Lash => "lash",
                HitKind::Melee => "melee",
                HitKind::Storm => "storm",
            };
            let _ = lethal;
            if alive_before {
                self.hits_done += 1;
                let g = &mut self.ghouls[gi];
                g.hp = (hp_before - dmg).max(0.0);
                if g.hp <= 0.02 {
                    g.alive = false;
                    g.dead_since = t;
                }
                println!(
                    "[hello_nightwatch] t={:.2} hit ghoul#{} ({}) hp {:.0}% -> {:.0}%{}",
                    t,
                    gi,
                    kind_name,
                    hp_before * 100.0,
                    g.hp * 100.0,
                    if g.alive { "" } else { " DOWN" }
                );
                // splashes are not affected; spawn a couple of sparks near the victim by bumping seed
                self.splashes_spawned += 0;
                let _ = pos;
            }
            self.hits_processed += 1;
        }

        // death timers + positions
        for gi in 0..N_GHOULS {
            let g = &mut self.ghouls[gi];
            let p = ghoul_pos(g, t, self.hero);
            g.cur = p;
            if !g.alive && g.dead_since >= 0.0 {
                let d = t - g.dead_since;
                let dir = norm([g.ring[0] - self.hero[0], g.ring[1] - self.hero[1]]);
                let slide = 30.0 * (1.0 - (d / 0.25).clamp(0.0, 1.0));
                g.cur = [p[0] + dir[0] * slide, p[1] + dir[1] * slide];
            }
        }

        // ---- rain splashes (deterministic RNG stream) ----
        self.rain_seed = self.rain_seed.wrapping_add(1);
        let spawn = 0.34; // ~20 per second at 60 Hz
        if rng.next() < spawn {
            let x = 70.0 + rng.next() * 1140.0;
            let y = 250.0 + rng.next().powf(1.35) * 450.0;
            let size = 7.0 + rng.next() * 9.0;
            self.splashes.push(Splash { x, y, t0: t, size });
            self.splashes_spawned += 1;
        }
        if rng.next() < 0.10 {
            // larger ripple on a puddle
            let x = 300.0 + rng.next() * 560.0;
            let y = 505.0 + rng.next() * 70.0;
            self.splashes.push(Splash { x, y, t0: t, size: 16.0 + rng.next() * 8.0 });
            self.splashes_spawned += 1;
        }
        self.splashes.retain(|s| t - s.t0 < 0.42);

        // ---- camera shake from the big moments ----
        let mut sx = 0.0;
        let mut sy = 0.0;
        for (t0, amp, decay) in [(T_LASH, 6.0f32, 15.0f32), (T_STORM, 9.5, 11.0), (T_SLASH_VFX + 0.02, 4.0, 16.0), (T_HURT, 3.0, 16.0)] {
            let d = t - t0;
            if d >= 0.0 && d < 0.6 {
                let a = amp * (-d * decay).exp();
                sx += a * (t * 97.0).sin();
                sy += a * (t * 83.0 + 1.3).cos();
            }
        }
        self.shake = [sx, sy];
    }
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

/// Timings and motion parameters extracted from `anim_manifest.json` via `kengai_assets2d`.
struct HeroTune {
    height_m: f32,
    bob_m: f32,
    bob_hz: f32,
    hold_slash: f32,
    hold_hit: f32,
}

struct WolfTune {
    height_m: f32,
    bob_m: f32,
    bob_hz: f32,
    walk_fps: f32,
    lunge_hold: f32,
    lunge_pulse: [f32; 3],
    hit_gain: f32,
    hit_decay: f32,
    squash: [f32; 3],
    sink_m: f32,
    rotate_rad: f32,
    rotate_s: f32,
}

struct BossTune {
    height_m: f32,
    lunge_pulse: [f32; 3],
    hit_gain: f32,
    hit_decay: f32,
}

struct AnimTune {
    hero: HeroTune,
    wolf: WolfTune,
    boss: BossTune,
}

fn build_tune(lib: &kengai_assets2d::anim::Library) -> AnimTune {
    let state = |actor: &str, st: &str| -> Option<&kengai_assets2d::manifest::StateDef> {
        lib.actor(actor)?.def.states.get(st)
    };
    let h_idle = state("hero", "idle").map(|s| s.motion.clone()).unwrap_or_default();
    let h_slash = state("hero", "slash").and_then(|s| s.hold_s).unwrap_or(0.30);
    let h_hit = state("hero", "guard_hit").and_then(|s| s.hold_s).unwrap_or(0.24);
    let w_walk = state("werewolf", "walk").map(|s| s.motion.clone()).unwrap_or_default();
    let w_lunge = state("werewolf", "lunge").map(|s| s.motion.clone()).unwrap_or_default();
    let w_lunge_hold = state("werewolf", "lunge").and_then(|s| s.hold_s).unwrap_or(0.40);
    let w_hit = state("werewolf", "hit").map(|s| s.motion.clone()).unwrap_or_default();
    let w_death = state("werewolf", "death").map(|s| s.motion.clone()).unwrap_or_default();
    let b_def = lib.actor("boss").map(|a| a.def.clone()).unwrap_or_default();
    AnimTune {
        hero: HeroTune {
            height_m: lib.actor("hero").and_then(|a| a.def.height_m).unwrap_or(2.25),
            bob_m: h_idle.bob_m.unwrap_or(0.02),
            bob_hz: h_idle.bob_hz.unwrap_or(2.2),
            hold_slash: h_slash,
            hold_hit: h_hit,
        },
        wolf: WolfTune {
            height_m: lib.actor("werewolf").and_then(|a| a.def.height_m).unwrap_or(2.65),
            bob_m: w_walk.bob_m.unwrap_or(0.09),
            bob_hz: w_walk.bob_hz.unwrap_or(9.0),
            walk_fps: lib.clip("werewolf", "walk").map(|c| c.fps).unwrap_or(5.9),
            lunge_hold: w_lunge_hold,
            lunge_pulse: w_lunge.scale_pulse.unwrap_or([1.14, 0.90, 1.0]),
            hit_gain: w_hit.hit_flash_gain.unwrap_or(0.22),
            hit_decay: w_hit.decay_s.unwrap_or(0.14),
            squash: w_death.squash.unwrap_or([1.25, 0.22, 1.0]),
            sink_m: w_death.sink_m.unwrap_or(-0.25),
            rotate_rad: w_death.rotate_rad.unwrap_or(0.5),
            rotate_s: w_death.rotate_s.unwrap_or(0.38),
        },
        boss: BossTune {
            height_m: b_def.height_m.unwrap_or(3.2),
            lunge_pulse: w_lunge.scale_pulse.unwrap_or([1.14, 0.90, 1.0]),
            hit_gain: w_hit.hit_flash_gain.unwrap_or(0.22),
            hit_decay: w_hit.decay_s.unwrap_or(0.14),
        },
    }
}

struct Assets {
    anim: kengai_assets2d::anim::Library,
    tune: AnimTune,
    atlas: Atlas,
    fx_tex: u32,
    street: u32,
    interior: u32,
    hud: u32,
    hud_fill: u32,
    cast: [u32; 2],
    solid: u32,
    /// hero sprites: 0 idle, 1 cast, 2 slash, 3 hurt, 4 guard (boss scene)
    hero: [u32; 5],
    hero_sz: [[f32; 2]; 5],
    /// werewolf sprites (legacy `ghoul_*` slots): 0 idle, 1 walk, 2 idle dup, 3 lunge, 4 attack, 5 fallen
    ghoul: [u32; 6],
    ghoul_sz: [[f32; 2]; 6],
    boss: u32,
    boss_sz: [f32; 2],
    label_loot: u32,
    boss_name: u32,
    panel: u32,
}

#[allow(clippy::too_many_arguments)]
fn fx(draw: &mut DrawList, tex: u32, atlas: &Atlas, tile: usize, dst: Rect, color: [f32; 4], z: f32) {
    draw.push_atlas_tile(tex, atlas, tile, dst, color, [0.0, 0.0], z);
}

/// Additive atlas quad with rotation (glow, lightning, sparks, rain).
#[allow(clippy::too_many_arguments)]
fn fxa(draw: &mut DrawList, tex: u32, atlas: &Atlas, tile: usize, dst: Rect, color: [f32; 4], rot: f32, z: f32) {
    draw.push_atlas_tile_ex(tex, atlas, tile, dst, color, [0.0, 0.0], z, rot, true);
}

fn fx_solid(draw: &mut DrawList, tex: u32, dst: Rect, color: [f32; 4], par: [f32; 2], z: f32) {
    draw.push_raw(tex, [0.0, 0.0, 1.0, 1.0], dst, color, par, z);
}

/// Ghoul sprite cell index (into `Assets::ghoul`: 0 walk A, 1 walk B, 2 walk C, 3 lunge,
/// 4 attack with raised claws, 5 fallen) and alpha.
fn ghoul_sprite(g: &Ghoul, t: f32, lib: &kengai_assets2d::anim::Library) -> (usize, f32) {
    if !g.alive {
        let d = (t - g.dead_since).max(0.0);
        return (5, (1.0 - (d / 1.1).clamp(0.0, 1.0) * 0.45).max(0.3));
    }
    if g.lunge_at > 0.0 {
        let d = t - (g.lunge_at - 0.32);
        if d > 0.08 && d < 0.64 {
            return (3, 1.0);
        }
        if d > -0.24 && d <= 0.08 {
            return (4, 1.0);
        }
    }
    let moving = t < g.arrive;
    if moving {
        // Manifest clip "werewolf/walk" ([idle, walk], fps parsed by kengai_assets2d) sampled by the state machine.
        if let Some(clip) = lib.clip("werewolf", "walk") {
            let mut an = kengai_assets2d::anim::Animator::new("werewolf");
            an.play("walk");
            an.tick(t + g.phase * 0.5 / clip.fps, clip);
            let f = an.frame(clip);
            return (if f == 0 { 0 } else { 1 }, 1.0);
        }
        return (0, 1.0);
    }
    (0, 1.0)
}

fn render_pixels(r: &mut Renderer2D, assets: &Assets, st: &State) -> Result<Vec<u32>, String> {
    let mut draw = DrawList::new();
    let t = st.t;
    let atlas = &assets.atlas;
    let fx_tex = assets.fx_tex;
    let ox = st.shake[0] - VW * 0.5;
    let oy = st.shake[1] - VH * 0.5;
    let wrect = |x: f32, y: f32, w: f32, h: f32| Rect::new(x + ox, y + oy, w, h);
    let hrect = |x: f32, y: f32, w: f32, h: f32| Rect::new(x - VW * 0.5, y - VH * 0.5, w, h);

    let scene: u8 = if t < T_CUT_INTERIOR { 0 } else if t < T_CUT_BOSS { 1 } else { 2 };
    if scene == 0 {
    // ---------------- world: street fight ----------------
    draw.push_texture(assets.street, wrect(-40.0, -24.0, 1360.0, 768.0), [1.0; 4], [0.0, 0.0], 0.0);

    // live additive accents on baked light sources (ad panels, lamps, headlights) - subtle flicker
    let flick = |a: f32, b: f32| a + b * (t * 9.0 + a * 40.0).sin();
    fxa(&mut draw, fx_tex, atlas, GLOW, wrect(505.0 - 52.0, 236.0 - 44.0, 104.0, 88.0), col(1.0, 0.42, 0.58, flick(0.20, 0.04)), 0.0, 1.0);
    fxa(&mut draw, fx_tex, atlas, GLOW, wrect(866.0 - 46.0, 424.0 - 40.0, 92.0, 80.0), col(1.0, 0.42, 0.58, flick(0.18, 0.04)), 0.0, 1.0);
    fxa(&mut draw, fx_tex, atlas, GLOW, wrect(70.0 - 76.0, 352.0 - 62.0, 152.0, 124.0), col(1.0, 0.70, 0.40, 0.11), 0.0, 1.0);
    fxa(&mut draw, fx_tex, atlas, GLOW, wrect(288.0 - 66.0, 455.0 - 54.0, 132.0, 108.0), col(1.0, 0.70, 0.40, 0.11), 0.0, 1.0);
    fxa(&mut draw, fx_tex, atlas, GLOW, wrect(738.0 - 62.0, 548.0 - 50.0, 124.0, 100.0), col(1.0, 0.70, 0.40, 0.11), 0.0, 1.0);
    fxa(&mut draw, fx_tex, atlas, GLOW, wrect(286.0 - 36.0, 280.0 - 30.0, 72.0, 60.0), col(0.66, 0.82, 1.0, flick(0.14, 0.03)), 0.0, 1.0);
    fxa(&mut draw, fx_tex, atlas, GLOW, wrect(952.0 - 38.0, 566.0 - 32.0, 76.0, 64.0), col(0.66, 0.82, 1.0, flick(0.14, 0.03)), 0.0, 1.0);

    // puddle ripples (ground level, additive rings under everything that walks)
    for (pi, (px, py)) in [(300.0f32, 505.0f32), (660.0, 575.0), (880.0, 320.0)].iter().enumerate() {
        let cyc = 0.9 + pi as f32 * 0.17;
        let ph = (t / cyc + pi as f32 * 0.37).fract();
        let rr = 14.0 + 46.0 * ph;
        let a = (1.0 - ph) * 0.30;
        fxa(&mut draw, fx_tex, atlas, SPLASH, wrect(px - rr, py - rr * 0.34, rr * 2.0, rr * 0.68), col(0.45, 0.62, 0.85, a), 0.0, 3.0);
    }
    // rain splashes
    for s in &st.splashes {
        let age = (t - s.t0) / 0.42;
        if age < 0.0 || age >= 1.0 {
            continue;
        }
        let rr = s.size + 20.0 * age;
        let a = (1.0 - age) * 0.42;
        fxa(&mut draw, fx_tex, atlas, SPLASH, wrect(s.x - rr, s.y - rr * 0.36, rr * 2.0, rr * 0.72), col(0.50, 0.66, 0.88, a), 0.0, 6.0 + s.x * 0.0001);
    }

    let hx = st.hero[0];
    let hy = st.hero[1];
    let casting1 = t >= CAST1_START && t <= T_LASH + 0.30;
    let casting2 = t >= CAST2_START && t <= T_STORM + 0.32;
    let casting = casting1 || casting2;
    let charge = if casting1 {
        ((t - CAST1_START) / (T_LASH - CAST1_START)).clamp(0.0, 1.0)
    } else if casting2 {
        ((t - CAST2_START) / (T_STORM - CAST2_START)).clamp(0.0, 1.0)
    } else {
        0.0
    };

    // wet reflection of the blue aura on the asphalt (additive, stretched down the screen)
    let refl = if casting { 0.30 + 0.12 * (t * 23.0).sin() } else { 0.16 + 0.04 * (t * 5.0).sin() };
    fxa(&mut draw, fx_tex, atlas, GLOW, wrect(hx - 52.0, hy - 22.0, 104.0, 178.0), col(0.22, 0.46, 0.95, refl), 0.0, 4.0);
    fxa(&mut draw, fx_tex, atlas, GLOW, wrect(hx - 200.0, hy - 70.0, 400.0, 180.0), col(0.20, 0.44, 0.92, 0.20 + 0.06 * (t * 6.3).sin() + 0.14 * charge), 0.0, 4.5);

    // ---------------- ghouls ----------------
    for gi in 0..N_GHOULS {
        let g = &st.ghouls[gi];
        let (cell, alpha) = ghoul_sprite(g, t, &assets.anim);
        let (gx, gy) = (g.cur[0], g.cur[1]);
        let mut hit_age = 99.0f32;
        for h in HITS.iter() {
            if h.ghoul == gi && t >= h.t {
                hit_age = hit_age.min(t - h.t);
            }
        }
        let sz = assets.ghoul_sz[cell];
        let k = GHOUL_PX / sz[1].max(1.0);
        let wt = &assets.tune.wolf;
        let px_m = GHOUL_PX / wt.height_m;
        // Manifest: walk bob (m @ Hz).
        let bob = if g.alive && t < g.arrive {
            (std::f32::consts::TAU * wt.bob_hz * t + g.phase).sin().abs() * (wt.bob_m * px_m)
        } else {
            0.0
        };
        // Manifest motion: hit scale pulse 1 + 0.22*flash (decay 0.14 s); lunge scale pulse 1.14/0.90 -> 1.0
        // (hold 0.40 s); death squash to (1.25, 0.22), sink -0.25 m, rotate 0.5 rad over 0.38 s.
        let mut sx = 1.0f32;
        let mut sy = 1.0f32;
        let mut sink = 0.0f32;
        let mut rot = 0.0f32;
        if g.alive && hit_age < wt.hit_decay {
            let p = 1.0 + wt.hit_gain * (1.0 - hit_age / wt.hit_decay);
            sx *= p;
            sy *= p;
        }
        if g.alive && cell == 3 && g.lunge_at > 0.0 {
            let la = t - (g.lunge_at - 0.32 + 0.08);
            if la >= 0.0 {
                let kk = 1.0 - (la / wt.lunge_hold).clamp(0.0, 1.0);
                let [px0, py0, target] = wt.lunge_pulse;
                sx *= target + (px0 - target) * kk;
                sy *= target + (py0 - target) * kk;
            }
        }
        if !g.alive {
            let e = (t - g.dead_since).clamp(0.0, wt.rotate_s) / wt.rotate_s;
            let e = e * e * (3.0 - 2.0 * e);
            sx *= 1.0 + (wt.squash[0] - 1.0) * e;
            sy *= 1.0 + (wt.squash[1] - 1.0) * e;
            sink = wt.sink_m.abs() * px_m * e;
            rot = wt.rotate_rad * e;
        }
        let w = sz[0] * k * sx;
        let h = sz[1] * k * sy;
        let dst = wrect(gx - w * 0.5, gy - h * 0.95 - bob + sink, w, h);
        let z = 12.0 + gy * 0.001;
        if !g.alive {
            // dark blood pool under the fallen werewolf
            fx(&mut draw, fx_tex, atlas, GLOW, wrect(gx - 60.0, gy - 26.0, 120.0, 42.0), col(0.10, 0.015, 0.02, 0.62 * alpha), z - 0.002);
        }
        draw.push_texture_ex(assets.ghoul[cell], dst, col(1.0, 1.0, 1.0, alpha), [0.0, 0.0], z, rot, false);
        if g.alive && hit_age < 0.16 {
            // additive flash on the silhouette when hit
            let f = 1.0 - hit_age / 0.16;
            let fc = match cell {
                3 => col(1.0, 0.55, 0.45, 0.62 * f),
                _ => col(1.0, 0.72, 0.62, 0.55 * f),
            };
            draw.push_texture_ex(assets.ghoul[cell], dst, fc, [0.0, 0.0], z + 0.0003, rot, true);
        }
        if g.alive {
            // soft flickering red halo around the head (eyes are emissive in the sprite itself)
            let eg = 0.15 + 0.05 * (t * 9.0 + g.phase).sin();
            let (fx_, fy_) = if cell == 3 { (0.20, 0.70) } else if cell == 4 { (0.43, 0.30) } else { (0.43, 0.33) };
            let r = w * 0.30;
            let hxo = dst.x + w * fx_ - ox;
            let hyo = dst.y + h * fy_ - oy;
            fxa(&mut draw, fx_tex, atlas, GLOW, wrect(hxo - r, hyo - r * 0.8, r * 2.0, r * 1.6), col(1.0, 0.14, 0.07, eg), 0.0, z + 0.0004);
        }
        // health bar above the creature
        let show_bar = g.alive && t > 0.85 || (!g.alive && g.dead_since >= 0.0 && t - g.dead_since < 0.2);
        if show_bar {
            let top = gy - h * 0.95 - 22.0;
            let frac = g.hp.clamp(0.0, 1.0);
            fx_solid(&mut draw, assets.solid, wrect(gx - 25.0, top, 50.0, 6.0), col(0.04, 0.05, 0.06, 0.82), [0.0, 0.0], 24.0);
            if frac > 0.0 {
                let flash = if hit_age < 0.10 { 1.0 } else { 0.0 };
                fx_solid(&mut draw, assets.solid, wrect(gx - 24.0, top + 1.0, 48.0 * frac, 4.0), col(0.86 + 0.1 * flash, 0.14 + 0.5 * flash, 0.10 + 0.4 * flash, 0.95), [0.0, 0.0], 24.2);
            }
        }
    }

    // ---------------- hero ----------------
    // Manifest (via kengai_assets2d): slash/hit holds and idle bob.
    let ht = &assets.tune.hero;
    let hero_cell = if casting { 1usize } else if t >= T_SLASH_VFX - 0.04 && t <= T_SLASH_VFX - 0.04 + ht.hold_slash { 2 } else if t >= T_HURT && t <= T_HURT + ht.hold_hit { 3 } else { 0 };
    let hsz = assets.hero_sz[hero_cell];
    let hk = HERO_PX / hsz[1].max(1.0);
    let hbob = if hero_cell == 0 { (std::f32::consts::TAU * ht.bob_hz * t).sin() * (ht.bob_m * HERO_PX / ht.height_m) } else { 0.0 };
    let hw = hsz[0] * hk;
    let hh = hsz[1] * hk;
    draw.push_texture_ex(assets.hero[hero_cell], wrect(hx - hw * 0.5, hy - hh * 0.96 - hbob, hw, hh), col(1.0, 1.0, 1.0, 1.0), [0.0, 0.0], 12.0 + hy * 0.001 + 0.0006, 0.0, false);

    // aura ring on the ground + flickering electric bolts around the hunter (additive)
    let pulse = 1.0 + 0.035 * (t * 6.8).sin();
    let ring_w = if casting { 300.0 } else { 236.0 } * pulse;
    let ring_h = ring_w * 0.475;
    let ra = if casting { 0.85 } else { 0.58 + 0.08 * (t * 6.8).sin() };
    fxa(&mut draw, fx_tex, atlas, AURA, wrect(hx - ring_w * 0.5, hy - 2.0 - ring_h * 0.64, ring_w, ring_h), col(0.72, 0.86, 1.0, ra), 0.0, 25.0);
    let bolts = if casting { 6 } else { 2 };
    for i in 0..bolts {
        let f = (t * 24.0) as u32 + i as u32 * 13;
        if hash(f, i as u32 + 7) > (if casting { 0.94 } else { 0.42 }) {
            continue;
        }
        let side = if (i + f as usize) % 2 == 0 { -1.0 } else { 1.0 };
        let bx = hx + side * (48.0 + 46.0 * hash(f, 3 + i as u32));
        let by = hy - 66.0 - 110.0 * hash(f, 11 + i as u32);
        let bh = if casting { 130.0 } else { 86.0 };
        let a = 0.30 + 0.50 * hash(f, 19 + i as u32);
        let rot = (hash(f, 29 + i as u32) - 0.5) * 1.4 + side * 0.22;
        fxa(&mut draw, fx_tex, atlas, BOLT, wrect(bx - bh * 0.24, by - bh * 0.5, bh * 0.48, bh), col(0.62, 0.82, 1.0, a * ra), rot, 25.5 + i as f32 * 0.01);
    }

    // ---------------- cast VFX ----------------
    // lightning chains: crackling beads from the raised hand to each victim
    let chain = |draw: &mut DrawList, targets: &[usize], t0: f32, dur: f32, strength: f32| {
        let age = t - t0;
        if age < 0.0 || age > dur {
            return;
        }
        let fade = 1.0 - (age / dur).clamp(0.0, 1.0);
        let hand = hero_hand(t);
        let frame = (t * 60.0) as u32;
        for &gi in targets {
            let gp = st.ghouls[gi].cur;
            let target = [gp[0], gp[1] - 70.0];
            let dv = [target[0] - hand[0], target[1] - hand[1]];
            let perp = norm([-dv[1], dv[0]]);
            let segs = 34;
            for s in 0..segs {
                let u = s as f32 / (segs - 1) as f32;
                let env = (std::f32::consts::PI * u).sin();
                let j = (hash(frame + s as u32 * 7, gi as u32 * 31 + 5) - 0.5) * 48.0 * env;
                let wob = (t * 40.0 + s as f32 * 0.9 + gi as f32).sin() * 6.0 * env;
                let x = hand[0] + dv[0] * u + perp[0] * (j + wob);
                let y = hand[1] + dv[1] * u + perp[1] * (j + wob) - 26.0 * env * (1.0 - u);
                if s % 2 == 0 {
                    let r = 18.0 + 9.0 * hash(frame + s as u32, gi as u32 + 3);
                    fxa(draw, fx_tex, atlas, GLOW, wrect(x - r, y - r, r * 2.0, r * 2.0), col(0.38 + 0.22 * strength, 0.64, 1.0, 0.50 * fade), 0.0, 27.0 + gi as f32 * 0.01 + s as f32 * 0.0002);
                }
                if s % 3 == 0 {
                    let r = 6.5 + 4.5 * hash(frame + s as u32 * 3, 9 + gi as u32);
                    fxa(draw, fx_tex, atlas, GLOW, wrect(x - r, y - r, r * 2.0, r * 2.0), col(0.92, 0.97, 1.0, 0.80 * fade), 0.0, 27.4 + gi as f32 * 0.01 + s as f32 * 0.0002);
                }
            }
            for k in 0..3 {
                let u = 0.25 + 0.5 * hash(frame / 2 + k as u32, gi as u32 + 17);
                let x = hand[0] + dv[0] * u + perp[0] * (hash(frame + k as u32, 3) - 0.5) * 54.0;
                let y = hand[1] + dv[1] * u + perp[1] * (hash(frame + k as u32, 4) - 0.5) * 54.0;
                let r = 20.0 + 20.0 * hash(frame + k as u32, 5);
                fxa(draw, fx_tex, atlas, SPARK, wrect(x - r, y - r, r * 2.0, r * 2.0), col(1.0, 0.92, 0.78, 0.75 * fade), 0.0, 27.6 + k as f32 * 0.01);
            }
        }
    };
    chain(&mut draw, &[0, 1, 2, 3], T_LASH, 0.24, 1.0);
    chain(&mut draw, &[0, 1, 4], T_STORM, 0.34, 1.25);

    // rotating electric whip arcs sweeping around the hunter (engine rotation + additive)
    for (t0, dur, scale, a0, spin) in [(T_LASH, 0.28, 1.0f32, 0.85f32, 2.4f32), (T_STORM, 0.34, 1.16, 0.95, 3.2)] {
        let age = t - t0;
        if age >= 0.0 && age <= dur {
            let k = age / dur;
            let a = a0 * (1.0 - k * k);
            let w = 430.0 * scale * (0.86 + 0.22 * k);
            let rot = -1.2 + spin * k;
            let c0 = wrect(hx - w * 0.5, hy - 148.0 - w * 0.12, w, w);
            fxa(&mut draw, fx_tex, atlas, WHIP, c0, col(0.60, 0.82, 1.0, a), rot, 28.0);
            fxa(&mut draw, fx_tex, atlas, WHIP, c0, col(0.92, 0.97, 1.0, a * 0.55), rot, 28.02);
            fxa(&mut draw, fx_tex, atlas, WHIP, wrect(hx - w * 0.5 + 10.0, hy - 144.0 - w * 0.12, w, w), col(0.58, 0.80, 1.0, a * 0.7), rot + std::f32::consts::PI, 28.04);
        }
    }
    // rotating blade slash crescent
    {
        let age = t - T_SLASH_VFX;
        if age >= 0.0 && age <= 0.25 {
            let k = age / 0.25;
            let a = 0.85 * (1.0 - k * k);
            let w = 300.0 * (0.9 + 0.25 * k);
            let rot = -0.9 + 1.9 * k;
            fxa(&mut draw, fx_tex, atlas, SLASH, wrect(hx - 80.0, hy - 228.0, w, w), col(0.72, 0.86, 1.0, a), rot, 28.2);
            fxa(&mut draw, fx_tex, atlas, SLASH, wrect(hx - 70.0, hy - 220.0, w * 0.9, w * 0.9), col(1.0, 0.92, 0.80, a * 0.5), rot + 0.25, 28.25);
        }
    }
    // release flare at the lashed hand
    for (t0, dur, scale) in [(T_LASH, 0.24, 0.78f32), (T_STORM, 0.32, 1.0)] {
        let age = t - t0;
        if age >= 0.0 && age <= dur {
            let k = age / dur;
            let hand = hero_hand(t);
            let w = 300.0 * scale * (0.5 + 0.8 * k);
            fxa(&mut draw, fx_tex, atlas, FLARE, wrect(hand[0] - w * 0.5, hand[1] - w * 0.5, w, w), col(0.72, 0.88, 1.0, 0.9 * (1.0 - k)), k * 1.3, 29.0);
        }
    }
    // cast charge glow building at the hand
    if casting && charge > 0.0 {
        let hand = hero_hand(t);
        let w = 50.0 + 96.0 * charge + 8.0 * (t * 31.0).sin();
        fxa(&mut draw, fx_tex, atlas, GLOW, wrect(hand[0] - w * 0.5, hand[1] - w * 0.5, w, w), col(0.42, 0.70, 1.0, 0.42 + 0.34 * charge), 0.0, 29.2);
    }

    // hits: additive impact bursts, sparks and a quick flash ring
    for h in HITS.iter() {
        let age = t - h.t;
        if age >= 0.0 && age <= 0.40 {
            let k = age / 0.40;
            let gp = st.ghouls[h.ghoul].cur;
            let cx = gp[0];
            let cy = gp[1] - 66.0;
            let (w0, c0, c1) = match h.kind {
                HitKind::Lash => (0.50, 1.0f32, 0.45f32),
                HitKind::Melee => (0.60, 1.0, 0.74),
                HitKind::Storm => (0.74, 1.0, 0.84),
            };
            let w = 170.0 * (w0 + 0.8 * k);
            fxa(&mut draw, fx_tex, atlas, BURST, wrect(cx - w * 0.5, cy - w * 0.5, w, w), col(c0, c1, if h.kind == HitKind::Lash { 0.9 } else { 0.62 }, 0.66 * (1.0 - k)), k * 0.8, 29.5 + h.ghoul as f32 * 0.01);
            fxa(&mut draw, fx_tex, atlas, GLOW, wrect(cx - 36.0, cy - 36.0, 72.0, 72.0), col(0.95, 0.86, 0.76, 0.38 * (1.0 - k)), 0.0, 29.4 + h.ghoul as f32 * 0.01);
            for s in 0..5 {
                let ang = hash(h.ghoul as u32 * 17 + s as u32, 23) * std::f32::consts::TAU;
                let spd = 150.0 + 210.0 * hash(h.ghoul as u32 * 13 + s as u32, 29);
                let e = 1.0 - (1.0 - k) * (1.0 - k);
                let sx = cx + ang.cos() * spd * e;
                let sy = cy + ang.sin() * spd * e * 0.7 + 44.0 * k * k;
                let rr = 16.0 + 18.0 * hash(h.ghoul as u32 + 31 * (s as u32 + 1), 37);
                fxa(&mut draw, fx_tex, atlas, SPARK, wrect(sx - rr, sy - rr, rr * 2.0, rr * 2.0), col(1.0, 0.84, 0.62, 0.85 * (1.0 - k)), hash(s as u32, h.ghoul as u32) * 2.0, 29.8 + s as f32 * 0.01);
            }
        }
    }
    // hero hurt flash on his side
    {
        let age = t - T_HURT;
        if age >= 0.0 && age <= 0.30 {
            let k = age / 0.30;
            let w = 120.0 * (0.6 + 0.7 * k);
            fxa(&mut draw, fx_tex, atlas, BURST, wrect(hx - 120.0 - w * 0.3, hy - 96.0 - w * 0.5, w, w), col(1.0, 0.30, 0.24, 0.62 * (1.0 - k)), -k * 0.7, 29.3);
            fxa(&mut draw, fx_tex, atlas, GLOW, wrect(hx - 46.0, hy - 118.0, 92.0, 92.0), col(1.0, 0.22, 0.18, 0.35 * (1.0 - k)), 0.0, 29.25);
        }
    }

    // ---------------- rain (additive light streaks) ----------------
    for i in 0..RAIN_DROPS {
        let iu = i as u32;
        let speed = 920.0 + 460.0 * hash(iu, 101);
        let len = 26.0 + 46.0 * hash(iu, 103);
        let phase = hash(iu, 107);
        let y = ((phase * 860.0 + t * speed) % 840.0) - 60.0;
        let x = hash(iu, 109) * 1480.0 - 110.0 - 0.20 * (y + 60.0);
        let a = 0.10 + 0.20 * hash(iu, 113);
        fxa(&mut draw, fx_tex, atlas, RAIN, wrect(x - 11.0, y, 44.0, len), col(0.50, 0.64, 0.86, a), 0.0, 32.0 + i as f32 * 0.001);
    }

    // ---------------- fullscreen lightning flash (additive, under HUD) ----------------
    {
        let age = t - st.flash_t;
        let (dur, peak) = match st.flash_kind {
            HitKind::Storm => (0.26, 0.30),
            _ => (0.18, 0.20),
        };
        if age >= 0.0 && age <= dur {
            let k = age / dur;
            let a = peak * (1.0 - k) * (1.0 - k) * (0.75 + 0.25 * (t * 70.0).sin().abs());
            draw.push_raw_ex(assets.solid, [0.0, 0.0, 1.0, 1.0], wrect(-30.0, -30.0, VW + 60.0, VH + 60.0), col(0.42, 0.62, 1.0, a), [0.0, 0.0], 40.0, 0.0, true);
        }
    }

    } // end scene 0
    if scene == 1 {
        // ================ interior: loot beam + inventory panel ================
        draw.push_texture(assets.interior, wrect(-30.0, -20.0, 1340.0, 758.0), [1.0; 4], [0.0, 0.0], 0.0);
        // pulsing additive glow on the red neon glyphs and cool ceiling strips
        let np = 0.11 + 0.035 * (t * 4.6).sin();
        fxa(&mut draw, fx_tex, atlas, GLOW, wrect(180.0 - 150.0, 110.0 - 100.0, 300.0, 200.0), col(1.0, 0.15, 0.07, np), 0.0, 1.0);
        fxa(&mut draw, fx_tex, atlas, GLOW, wrect(740.0 - 130.0, 150.0 - 80.0, 260.0, 170.0), col(1.0, 0.15, 0.07, np * 0.9), 0.0, 1.0);
        fxa(&mut draw, fx_tex, atlas, GLOW, wrect(80.0 - 90.0, 200.0 - 80.0, 180.0, 160.0), col(1.0, 0.15, 0.07, np * 0.8), 0.0, 1.0);
        fxa(&mut draw, fx_tex, atlas, GLOW, wrect(350.0 - 140.0, 125.0 - 30.0, 280.0, 60.0), col(0.55, 0.72, 1.0, 0.10), 0.0, 1.0);
        fxa(&mut draw, fx_tex, atlas, GLOW, wrect(680.0 - 130.0, 255.0 - 30.0, 260.0, 60.0), col(0.55, 0.72, 1.0, 0.10), 0.0, 1.0);
        // hero in the room
        let hx = 430.0;
        let hy = 452.0;
        let sz = assets.hero_sz[0];
        let k = HERO_PX / sz[1].max(1.0);
        let ht = &assets.tune.hero;
        let hbob = (std::f32::consts::TAU * ht.bob_hz * t).sin() * (ht.bob_m * HERO_PX / ht.height_m);
        fxa(&mut draw, fx_tex, atlas, GLOW, wrect(hx - 80.0, hy - 26.0, 160.0, 50.0), col(0.30, 0.40, 0.62, 0.26), 0.0, 6.0);
        draw.push_texture_ex(assets.hero[0], wrect(hx - sz[0] * k * 0.5, hy - sz[1] * k * 0.96 - hbob, sz[0] * k, sz[1] * k), [1.0; 4], [0.0, 0.0], 12.0 + hy * 0.001, 0.0, false);
        // orange loot beam (grows in, flickers)
        let lx = 650.0;
        let ly = 486.0;
        let grow = ((t - T_CUT_INTERIOR) / 0.26).clamp(0.0, 1.0);
        let fb = 0.86 + 0.10 * (t * 11.0).sin() + 0.04 * (t * 23.0).sin();
        let bh = 430.0 * (grow * grow * (3.0 - 2.0 * grow));
        let top = ly - bh;
        fxa(&mut draw, fx_tex, atlas, SPLASH, wrect(lx - 78.0, ly - 24.0, 156.0, 48.0), col(1.0, 0.60, 0.22, 0.85 * fb), 0.0, 8.0);
        fxa(&mut draw, fx_tex, atlas, GLOW, wrect(lx - 130.0, ly - 44.0, 260.0, 92.0), col(1.0, 0.50, 0.16, 0.48 * fb), 0.0, 8.2);
        fxa(&mut draw, fx_tex, atlas, GLOW, wrect(lx - 60.0, top - 30.0, 120.0, bh + 70.0), col(1.0, 0.52, 0.16, 0.40 * fb), 0.0, 20.0);
        draw.push_raw_ex(assets.solid, [0.0, 0.0, 1.0, 1.0], wrect(lx - 22.0, top, 44.0, bh), col(1.0, 0.56, 0.20, 0.28 * fb), [0.0, 0.0], 20.2, 0.0, true);
        draw.push_raw_ex(assets.solid, [0.0, 0.0, 1.0, 1.0], wrect(lx - 10.0, top, 20.0, bh), col(1.0, 0.74, 0.34, 0.52 * fb), [0.0, 0.0], 20.3, 0.0, true);
        draw.push_raw_ex(assets.solid, [0.0, 0.0, 1.0, 1.0], wrect(lx - 3.0, top, 6.0, bh), col(1.0, 0.92, 0.72, 0.80 * fb), [0.0, 0.0], 20.4, 0.0, true);
        // the blade lying in the beam
        draw.push_raw_ex(assets.solid, [0.0, 0.0, 1.0, 1.0], wrect(lx - 56.0, ly - 2.0, 112.0, 7.0), col(0.86, 0.90, 0.96, 0.9), [0.0, 0.0], 20.5, -0.35, false);
        // rising sparks
        let fr = (t * 60.0) as u32;
        for i in 0..9u32 {
            let ph = (t * (0.55 + 0.25 * hash(i, 3)) + hash(i, 7)).rem_euclid(1.0);
            let sy = ly - 10.0 - (bh + 50.0) * ph;
            let sx = lx + (hash(i, 11) - 0.5) * 74.0 + (t * 3.0 + i as f32).sin() * 8.0;
            let r = 10.0 + 12.0 * hash(fr / 3 + i, 13);
            fxa(&mut draw, fx_tex, atlas, SPARK, wrect(sx - r, sy - r, r * 2.0, r * 2.0), col(1.0, 0.80, 0.46, 0.85 * (1.0 - ph)), 0.0, 21.0 + i as f32 * 0.01);
        }
        // loot label
        let la = ((t - 5.92) / 0.20).clamp(0.0, 1.0);
        if la > 0.0 {
            let bob = (t * 2.2).sin() * 3.0;
            draw.push_texture(assets.label_loot, wrect(lx - 140.0, 286.0 + bob, 280.0, 38.0), col(1.0, 1.0, 1.0, la), [0.0, 0.0], 21.5);
        }
    }
    if scene == 2 {
        // ================ boss: alpha ghoul ================
        draw.push_texture(assets.interior, wrect(-30.0, -20.0, 1340.0, 758.0), [0.78, 0.82, 0.94, 1.0], [0.0, 0.0], 0.0);
        let np = 0.14 + 0.05 * (t * 5.0).sin();
        fxa(&mut draw, fx_tex, atlas, GLOW, wrect(180.0 - 170.0, 110.0 - 110.0, 340.0, 220.0), col(1.0, 0.14, 0.07, np), 0.0, 1.0);
        fxa(&mut draw, fx_tex, atlas, GLOW, wrect(740.0 - 150.0, 150.0 - 90.0, 300.0, 180.0), col(1.0, 0.14, 0.07, np), 0.0, 1.0);
        // hero (lower-left, facing the beast)
        let hx = 470.0;
        let hy = 566.0;
        let ht = &assets.tune.hero;
        let hurt = t >= T_SLAM && t <= T_SLAM + ht.hold_hit;
        // Guard pose (two blue blades) while facing the alpha werewolf, hit pose on the slam.
        let hero_cell = if hurt { 3usize } else { 4usize };
        let sz = assets.hero_sz[hero_cell];
        let hk = HERO_PX / sz[1].max(1.0);
        let hbob = if hurt { 0.0 } else { (std::f32::consts::TAU * ht.bob_hz * t).sin() * (ht.bob_m * HERO_PX / ht.height_m) };
        let ring_w = 240.0 * (1.0 + 0.03 * (t * 6.8).sin());
        let ring_h = ring_w * 0.475;
        fxa(&mut draw, fx_tex, atlas, GLOW, wrect(hx - 110.0, hy - 34.0, 220.0, 76.0), col(0.22, 0.42, 0.90, 0.30 + 0.08 * (t * 6.3).sin()), 0.0, 4.5);
        fxa(&mut draw, fx_tex, atlas, AURA, wrect(hx - ring_w * 0.5, hy - 2.0 - ring_h * 0.64, ring_w, ring_h), col(0.72, 0.86, 1.0, 0.58 + 0.08 * (t * 6.8).sin()), 0.0, 25.0);
        draw.push_texture_ex(assets.hero[hero_cell], wrect(hx - sz[0] * hk * 0.5, hy - sz[1] * hk * 0.96 - hbob, sz[0] * hk, sz[1] * hk), col(1.0, 1.0, 1.0, 1.0), [0.0, 0.0], 12.0 + hy * 0.001 + 0.0006, 0.0, false);
        // boss
        let enter = ((t - T_CUT_BOSS) / 0.52).clamp(0.0, 1.0);
        let ee = 1.0 - (1.0 - enter) * (1.0 - enter);
        let bx = 1150.0 + (760.0 - 1150.0) * ee;
        let by = 280.0 + (438.0 - 280.0) * ee;
        let sd = t - T_SLAM;
        let lunge = if sd >= -0.10 && sd < 0.30 { (std::f32::consts::PI * (sd + 0.10) / 0.40).sin() } else { 0.0 };
        let roar = if t >= T_ROAR && t < T_ROAR + 0.5 { (std::f32::consts::PI * (t - T_ROAR) / 0.5).sin() } else { 0.0 };
        let breathe = 1.0 + 0.015 * (t * 3.2).sin();
        let bsz = assets.boss_sz;
        // Manifest (via kengai_assets2d): lunge scale pulse and hit scale pulse + decay.
        let bt = &assets.tune.boss;
        let flash = (if sd >= 0.0 && sd < 0.24 { 1.0 - sd / 0.24 } else { 0.0 }).max(roar * 0.85);
        let hit_pulse = 1.0 + bt.hit_gain * (if sd >= 0.0 && sd < bt.hit_decay { 1.0 - sd / bt.hit_decay } else { 0.0 });
        let bk = BOSS_PX / bsz[1].max(1.0);
        let bkx = bk * breathe * hit_pulse * (1.0 + 0.06 * roar) * (1.0 + (bt.lunge_pulse[0] - 1.0) * lunge);
        let bky = bk * breathe * hit_pulse * (1.0 + 0.06 * roar) * (1.0 + (bt.lunge_pulse[1] - 1.0) * lunge);
        let bgy = by + lunge * 28.0;
        fx(&mut draw, fx_tex, atlas, GLOW, wrect(bx - 128.0, bgy - 36.0, 256.0, 58.0), col(0.015, 0.018, 0.03, 0.72), 11.0);
        fxa(&mut draw, fx_tex, atlas, GLOW, wrect(bx - 160.0, bgy - 44.0, 320.0, 84.0), col(1.0, 0.15, 0.07, 0.20 + 0.12 * roar + 0.04 * (t * 6.0).sin()), 0.0, 11.2);
        draw.push_texture_ex(assets.boss, wrect(bx - bsz[0] * bkx * 0.5, bgy - bsz[1] * bky * 0.96, bsz[0] * bkx, bsz[1] * bky), col(1.0, 1.0, 1.0, 1.0), [0.0, 0.0], 12.0 + bgy * 0.001, 0.0, false);
        if flash > 0.0 {
            draw.push_texture_ex(assets.boss, wrect(bx - bsz[0] * bkx * 0.5, bgy - bsz[1] * bky * 0.96, bsz[0] * bkx, bsz[1] * bky), col(1.0, 0.32, 0.22, 0.6 * flash), [0.0, 0.0], 12.0 + bgy * 0.001 + 0.0003, 0.0, true);
        }
        // slam shockwave: expanding rings, dust glow, debris sparks
        let cx = 650.0;
        let cy = 492.0;
        for i in 0..3u32 {
            let age = t - T_SLAM - i as f32 * 0.075;
            if age >= 0.0 && age <= 0.62 {
                let kk = age / 0.62;
                let rr = 70.0 + 610.0 * kk.powf(0.72);
                let a = 0.85 * (1.0 - kk).powf(1.4);
                fxa(&mut draw, fx_tex, atlas, SPLASH, wrect(cx - rr, cy - rr * 0.36, rr * 2.0, rr * 0.72), col(0.78, 0.87, 1.0, a), 0.0, 28.0 + i as f32 * 0.05);
            }
        }
        if sd >= 0.0 && sd <= 0.5 {
            let kk = sd / 0.5;
            fxa(&mut draw, fx_tex, atlas, GLOW, wrect(cx - 200.0, cy - 76.0, 400.0, 160.0), col(0.70, 0.82, 1.0, 0.55 * (1.0 - kk)), 0.0, 27.6);
            for sidx in 0..12u32 {
                let ang = hash(sidx, 57) * std::f32::consts::TAU;
                let spd = 260.0 + 360.0 * hash(sidx, 59);
                let e = 1.0 - (1.0 - kk) * (1.0 - kk);
                let sx = cx + ang.cos() * spd * e;
                let sy = cy - 10.0 + ang.sin() * spd * e * 0.55 - 64.0 * kk * (0.4 + hash(sidx, 61));
                let rr = 14.0 + 18.0 * hash(sidx, 63);
                fxa(&mut draw, fx_tex, atlas, SPARK, wrect(sx - rr, sy - rr, rr * 2.0, rr * 2.0), col(0.86, 0.92, 1.0, 0.9 * (1.0 - kk)), hash(sidx, 67) * 3.0, 29.2 + sidx as f32 * 0.01);
            }
        }
        if sd >= 0.0 && sd <= 0.20 {
            let a = 0.24 * (1.0 - sd / 0.20) * (1.0 - sd / 0.20);
            draw.push_raw_ex(assets.solid, [0.0, 0.0, 1.0, 1.0], wrect(-30.0, -30.0, VW + 60.0, VH + 60.0), col(0.5, 0.62, 0.95, a), [0.0, 0.0], 40.0, 0.0, true);
        }
    }

    // ---------------- HUD (parallax 1.0 = fixed to the screen) ----------------
    let par = [1.0, 1.0];
    let hp_frac = st.hp.clamp(0.0, 1.0);
    let mp_frac = st.mana.clamp(0.0, 1.0);
    for (cx, frac, u0, u1, z) in [(342.0f32, hp_frac, 0.0f32, 0.5f32, 100.0f32), (926.0, mp_frac, 0.5, 1.0, 100.05)] {
        let rr = 59.0;
        let hh = 2.0 * rr * frac;
        if hh > 0.5 {
            draw.push_raw(assets.hud_fill, [u0, 1.0 - frac, u1, 1.0], hrect(cx - rr, 664.0 + rr - hh, 2.0 * rr, hh), [1.0; 4], par, z);
        }
    }
    if hp_frac < 0.5 {
        let a = 0.18 + 0.12 * (t * 7.0).sin();
        fx(&mut draw, fx_tex, atlas, GLOW, hrect(342.0 - 64.0, 664.0 - 64.0, 128.0, 128.0), col(1.0, 0.25, 0.18, a), 100.2);
    }
    draw.push_texture(assets.hud, hrect(0.0, 0.0, VW, VH), [1.0; 4], par, 101.0);
    if scene == 1 {
        let show = ((t - 6.05) / 0.40).clamp(0.0, 1.0);
        if show > 0.0 {
            let e = 1.0 - (1.0 - show) * (1.0 - show);
            let px = 1288.0 - 422.0 * e;
            draw.push_texture(assets.panel, hrect(px, 100.0, 410.0, 546.0), col(1.0, 1.0, 1.0, show), par, 101.3);
        }
    }
    if scene == 2 {
        let bx0 = 640.0 - 170.0;
        let by0 = 28.0;
        let frac = (1.0 - 0.10 * ((t - T_CUT_BOSS) / (T_END - T_CUT_BOSS)).clamp(0.0, 1.0)).clamp(0.0, 1.0);
        fx_solid(&mut draw, assets.solid, hrect(bx0 - 2.0, by0 - 2.0, 344.0, 20.0), col(0.56, 0.44, 0.26, 0.85), par, 101.1);
        fx_solid(&mut draw, assets.solid, hrect(bx0, by0, 340.0, 16.0), col(0.05, 0.05, 0.06, 0.88), par, 101.2);
        fx_solid(&mut draw, assets.solid, hrect(bx0 + 2.0, by0 + 2.0, 336.0 * frac, 12.0), col(0.80, 0.12, 0.10, 0.96), par, 101.3);
        fx_solid(&mut draw, assets.solid, hrect(bx0 + 2.0, by0 + 2.0, 336.0 * frac, 2.0), col(1.0, 0.55, 0.45, 0.45), par, 101.35);
        draw.push_texture(assets.boss_name, hrect(640.0 - 150.0, 2.0, 300.0, 26.0), col(1.0, 1.0, 1.0, 1.0), par, 101.4);
    }

    let cast_state = if t >= CAST1_START && t < CAST1_START + 0.80 {
        Some((0usize, ((t - CAST1_START) / (T_LASH - CAST1_START)).clamp(0.0, 1.0), col(0.74, 0.80, 0.20, 1.0)))
    } else if t >= CAST2_START && t < CAST2_START + 0.70 {
        Some((1usize, ((t - CAST2_START) / (T_STORM - CAST2_START)).clamp(0.0, 1.0), col(0.42, 0.70, 1.0, 1.0)))
    } else {
        None
    };
    if let Some((idx, prog, fill_col)) = cast_state {
        let bx = 500.0;
        let by = 540.0;
        let wx0 = bx + 38.0;
        let wy0 = by + 24.0;
        let ww = 204.0;
        let wh = 14.0;
        fx_solid(&mut draw, assets.solid, hrect(wx0, wy0, ww, wh), col(0.05, 0.06, 0.07, 0.82), par, 102.0);
        fx_solid(&mut draw, assets.solid, hrect(wx0, wy0, ww * prog, wh), fill_col, par, 102.2);
        fx_solid(&mut draw, assets.solid, hrect(wx0, wy0, ww * prog, 2.0), col(1.0, 1.0, 1.0, 0.35), par, 102.3);
        draw.push_texture(assets.cast[idx], hrect(bx, by, 280.0, 44.0), [1.0; 4], par, 103.0);
    }

    let cfg = Config2D {
        virtual_size: [1280, 720],
        output_size: [1280, 720],
        filter: FilterMode::Linear,
        integer_scale: true,
        clear: [0.02, 0.03, 0.05, 1.0],
        post: renderer_2d::PostSettings { enabled: true, threshold: 0.68, intensity: 0.95, exposure: 1.12 },
    };
    let cam = Camera2D::new([0.0, 0.0], 1.0);
    let px = r.render(&draw, &cam, &cfg)?;
    Ok(px.to_vec())
}

fn render_frame(r: &mut Renderer2D, assets: &Assets, st: &State, out_path: &str) -> Result<(), String> {
    let px = render_pixels(r, assets, st)?;
    write_ppm(out_path, &px, 1280, 720)
}

// ===================================================================== audio
struct ClipEvent {
    t: f32,
    clip: kengai_audio::AudioClip,
    vol: f32,
}

fn render_soundscape(path: &str) -> Result<(usize, f32, f32, usize), String> {
    let sr = 48_000u32;
    let total_secs = 9.7f32;
    let total = (sr as f32 * total_secs) as usize;
    let mut ev: Vec<ClipEvent> = Vec::new();
    let mut add = |t: f32, clip: kengai_audio::AudioClip, vol: f32| ev.push(ClipEvent { t, clip, vol });

    // ---------- shared low pad (E minor) running through all three scenes: adds mid/low-mid body
    add(0.0, tone(82.4, 82.4, total_secs + 0.02, sr, 0.050, 0.0, Wave::Sine), 1.0);
    add(0.0, tone(123.5, 123.5, total_secs + 0.02, sr, 0.050, 0.0, Wave::Sine), 1.0);
    add(0.0, tone(164.8, 164.8, total_secs + 0.02, sr, 0.045, 0.0, Wave::Sine), 1.0);
    add(0.0, tone(196.0, 196.0, total_secs + 0.02, sr, 0.040, 0.0, Wave::Sine), 1.0);
    add(0.0, tone(246.9, 246.9, total_secs + 0.02, sr, 0.040, 0.0, Wave::Sine), 1.0);
    add(0.0, tone(329.6, 329.6, total_secs + 0.02, sr, 0.045, 0.0, Wave::Sine), 1.0);
    add(0.0, tone(392.0, 392.0, total_secs + 0.02, sr, 0.038, 0.0, Wave::Sine), 1.0);
    add(0.0, tone(493.9, 493.9, total_secs + 0.02, sr, 0.034, 0.0, Wave::Sine), 1.0);
    add(0.0, tone(587.3, 587.3, total_secs + 0.02, sr, 0.020, 0.0, Wave::Sine), 1.0);
    // soft mid-band city/room bed (band-passed noise around 720 Hz), runs through all scenes
    add(0.0, lowpass(&bandpass(&noise_burst(total_secs + 0.02, sr, 0.26, 0.0, 9, 0.6), 720.0, 0.6), 2_600.0), 1.0);

    // ---------- scene 1: street bed — rain hiss (low-passed + mid band-pass "patter"), low rumble, sub drone
    let street_len = T_CUT_INTERIOR + 0.02;
    add(0.0, lowpass(&noise_burst(street_len, sr, 0.24, 0.0, 7, 0.58), 3_200.0), 1.0);
    add(0.0, bandpass(&noise_burst(street_len, sr, 0.30, 0.0, 8, 0.60), 1_050.0, 0.7), 1.0);
    add(0.0, lowpass(&noise_burst(street_len, sr, 0.22, 0.0, 11, 0.10), 140.0), 1.0);
    add(0.0, tone(41.2, 41.2, street_len, sr, 0.12, 0.0, Wave::Sine), 1.0);
    add(0.0, lowpass(&tone(82.4, 82.4, street_len, sr, 0.07, 0.0, Wave::Triangle), 520.0), 1.0);
    add(0.55, reverb(&lowpass(&noise_burst(2.4, sr, 0.38, 2.0, 31, 0.20), 650.0), 0.78, 0.45, 0.45, 1.4), 1.0);
    add(0.55, tone(68.0, 32.0, 2.2, sr, 0.26, 1.7, Wave::Sine), 1.0);
    add(0.90, lowpass(&tone(150.0, 84.0, 0.55, sr, 0.20, 2.6, Wave::Saw), 900.0), 1.0);
    add(0.90, lowpass(&noise_burst(0.55, sr, 0.12, 3.2, 17, 0.22), 800.0), 1.0);
    add(2.45, lowpass(&tone(140.0, 78.0, 0.60, sr, 0.18, 2.2, Wave::Saw), 850.0), 1.0);
    add(2.45, lowpass(&noise_burst(0.60, sr, 0.11, 3.0, 21, 0.2), 750.0), 1.0);
    add(T_HURT, lowpass(&tone(190.0, 88.0, 0.26, sr, 0.24, 6.0, Wave::Saw), 1_200.0), 1.0);
    add(T_HURT, lowpass(&noise_burst(0.20, sr, 0.18, 10.0, 19, 0.4), 1_500.0), 1.0);
    add(CAST1_START, lowpass(&tone(210.0, 1350.0, 0.58, sr, 0.11, 0.4, Wave::Triangle), 4_500.0), 1.0);
    add(CAST1_START, lowpass(&noise_burst(0.55, sr, 0.08, 0.5, 23, 0.9), 5_000.0), 1.0);
    add(T_LASH, lowpass(&tone(2600.0, 380.0, 0.30, sr, 0.20, 5.0, Wave::Square), 4_200.0), 1.0);
    add(T_LASH, reverb(&delay(&lowpass(&noise_burst(0.50, sr, 0.24, 6.5, 41, 0.82), 3_800.0), 0.09, 0.35, 0.35), 0.6, 0.3, 0.35, 0.5), 1.0);
    add(T_LASH, tone(92.0, 40.0, 0.32, sr, 0.34, 8.0, Wave::Sine), 1.0);
    for (k, t0) in [0.02f32, 0.05, 0.08, 0.10].iter().enumerate() {
        add(T_LASH + t0, lowpass(&noise_burst(0.18, sr, 0.16, 14.0, 43 + k as u32 * 2, 0.5), 3_200.0), 1.0);
        add(T_LASH + t0, lowpass(&tone(420.0, 120.0, 0.14, sr, 0.13, 12.0, Wave::Square), 2_500.0), 1.0);
    }
    add(T_SLASH_VFX, lowpass(&noise_burst(0.28, sr, 0.24, 8.0, 51, 0.95), 5_000.0), 1.0);
    add(T_SLASH_VFX, lowpass(&tone(1100.0, 220.0, 0.22, sr, 0.14, 7.0, Wave::Triangle), 3_500.0), 1.0);
    add(T_MELEE, lowpass(&noise_burst(0.18, sr, 0.21, 14.0, 53, 0.5), 4_000.0), 1.0);
    add(T_MELEE + 0.05, lowpass(&noise_burst(0.18, sr, 0.21, 14.0, 55, 0.5), 4_000.0), 1.0);
    add(CAST2_START, lowpass(&tone(170.0, 1800.0, 0.36, sr, 0.12, 0.3, Wave::Triangle), 5_000.0), 1.0);
    add(CAST2_START, lowpass(&noise_burst(0.34, sr, 0.09, 0.4, 61, 0.9), 5_500.0), 1.0);
    add(T_STORM, lowpass(&tone(3200.0, 190.0, 0.50, sr, 0.21, 3.6, Wave::Square), 4_200.0), 1.0);
    add(T_STORM, reverb(&delay(&lowpass(&noise_burst(0.80, sr, 0.28, 4.0, 71, 0.88), 3_800.0), 0.11, 0.35, 0.3), 0.82, 0.3, 0.4, 0.8), 1.0);
    add(T_STORM, tone(84.0, 30.0, 0.45, sr, 0.38, 5.0, Wave::Sine), 1.0);
    add(T_STORM, lowpass(&noise_burst(1.40, sr, 0.24, 2.2, 73, 0.10), 220.0), 1.0);
    for (k, dt) in [0.12f32, 0.22, 0.32].iter().enumerate() {
        add(T_STORM + dt, lowpass(&noise_burst(0.22, sr, 0.17, 12.0, 75 + k as u32 * 2, 0.6), 3_200.0), 1.0);
        add(T_STORM + dt, lowpass(&tone(2200.0, 300.0, 0.18, sr, 0.16, 8.0, Wave::Square), 4_500.0), 1.0);
    }
    add(5.15, tone(72.0, 72.0, 1.0, sr, 0.16, 2.4, Wave::Sine), 1.0);
    add(5.15, tone(144.0, 144.0, 0.9, sr, 0.08, 3.0, Wave::Sine), 1.0);

    // ---------- scene 2: interior room tone + hard-cut whoosh + panel slide + loot chime
    let room_len = (T_CUT_BOSS - T_CUT_INTERIOR) + 0.05;
    add(T_CUT_INTERIOR, lowpass(&noise_burst(room_len, sr, 0.22, 0.0, 91, 0.30), 500.0), 1.0);
    add(T_CUT_INTERIOR, tone(41.2, 41.2, room_len, sr, 0.12, 0.0, Wave::Sine), 1.0);
    add(T_CUT_INTERIOR, tone(329.6, 329.6, room_len, sr, 0.030, 0.0, Wave::Sine), 1.0);
    add(T_CUT_INTERIOR, lowpass(&noise_burst(0.26, sr, 0.24, 6.0, 95, 0.5), 2_500.0), 1.0);
    add(T_CUT_INTERIOR, lowpass(&tone(300.0, 90.0, 0.22, sr, 0.16, 6.0, Wave::Triangle), 1_500.0), 1.0);
    add(6.05, lowpass(&noise_burst(0.32, sr, 0.14, 5.0, 97, 0.9), 3_500.0), 1.0);
    add(6.05, lowpass(&tone(520.0, 880.0, 0.25, sr, 0.08, 2.0, Wave::Triangle), 2_800.0), 1.0);
    add(6.25, reverb(&tone(880.0, 880.0, 0.65, sr, 0.13, 3.2, Wave::Sine), 0.7, 0.3, 0.5, 0.9), 1.0);
    add(6.42, reverb(&tone(1318.5, 1318.5, 0.70, sr, 0.10, 3.0, Wave::Sine), 0.7, 0.3, 0.5, 0.9), 1.0);
    add(6.60, reverb(&tone(1760.0, 1760.0, 0.85, sr, 0.08, 2.6, Wave::Sine), 0.7, 0.3, 0.5, 0.9), 1.0);
    add(6.30, lowpass(&noise_burst(0.80, sr, 0.06, 3.0, 99, 0.95), 5_000.0), 1.0);
    add(6.55, tone(110.0, 110.0, 0.7, sr, 0.11, 2.2, Wave::Sine), 1.0);

    // ---------- scene 3: boss (entry growl, slam, roar)
    let boss_len = (total_secs - T_CUT_BOSS) + 0.05;
    add(T_CUT_BOSS, lowpass(&noise_burst(boss_len, sr, 0.22, 0.0, 92, 0.30), 480.0), 1.0);
    add(T_CUT_BOSS, tone(36.7, 34.0, boss_len, sr, 0.12, 0.0, Wave::Sine), 1.0);
    add(T_CUT_BOSS, lowpass(&tone(73.4, 73.4, boss_len, sr, 0.08, 0.0, Wave::Saw), 450.0), 1.0);
    add(T_CUT_BOSS, lowpass(&noise_burst(0.24, sr, 0.20, 6.0, 101, 0.4), 2_000.0), 1.0);
    add(7.25, reverb(&lowpass(&tone(95.0, 55.0, 0.95, sr, 0.28, 1.8, Wave::Saw), 900.0), 0.75, 0.4, 0.4, 0.7), 1.0);
    add(7.25, lowpass(&noise_burst(0.95, sr, 0.18, 2.0, 111, 0.15), 700.0), 1.0);
    add(7.55, lowpass(&noise_burst(0.22, sr, 0.20, 12.0, 105, 0.25), 900.0), 1.0);
    add(7.72, lowpass(&noise_burst(0.22, sr, 0.22, 12.0, 107, 0.25), 900.0), 1.0);
    add(T_SLAM, tone(70.0, 26.0, 0.75, sr, 0.52, 3.2, Wave::Sine), 1.0);
    add(T_SLAM, reverb(&lowpass(&noise_burst(0.95, sr, 0.38, 3.0, 115, 0.10), 320.0), 0.85, 0.45, 0.45, 1.0), 1.0);
    add(T_SLAM, lowpass(&noise_burst(0.50, sr, 0.30, 5.0, 117, 0.7), 3_500.0), 1.0);
    add(T_SLAM + 0.02, lowpass(&tone(200.0, 90.0, 0.25, sr, 0.22, 6.0, Wave::Saw), 1_200.0), 1.0);
    add(T_SLAM + 0.16, lowpass(&noise_burst(0.60, sr, 0.16, 4.0, 119, 0.35), 1_600.0), 1.0);
    add(T_ROAR, reverb(&lowpass(&tone(120.0, 70.0, 0.8, sr, 0.30, 1.8, Wave::Saw), 1_100.0), 0.8, 0.35, 0.45, 0.8), 1.0);
    add(T_ROAR, reverb(&lowpass(&tone(240.0, 140.0, 0.8, sr, 0.15, 2.2, Wave::Square), 1_400.0), 0.8, 0.35, 0.45, 0.8), 1.0);
    add(T_ROAR, reverb(&lowpass(&noise_burst(0.8, sr, 0.24, 2.0, 113, 0.25), 1_000.0), 0.8, 0.35, 0.45, 0.8), 1.0);

    ev.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));

    let mut mixer = AudioMixer::new(sr);
    let mut out = vec![0.0f32; total * 2];
    let mut buf = vec![0.0f32; 4096 * 2];
    let mut cursor = 0usize;
    for e in &ev {
        let target = ((e.t.max(0.0) * sr as f32) as usize).min(total);
        while cursor < target {
            let n = (target - cursor).min(4096);
            mixer.render(&mut buf[..n * 2], n);
            out[cursor * 2..(cursor + n) * 2].copy_from_slice(&buf[..n * 2]);
            cursor += n;
        }
        mixer.play(Arc::new(e.clip.clone()), PlayParams::sfx(e.vol, 0.0));
    }
    while cursor < total {
        let n = (total - cursor).min(4096);
        mixer.render(&mut buf[..n * 2], n);
        out[cursor * 2..(cursor + n) * 2].copy_from_slice(&buf[..n * 2]);
        cursor += n;
    }
    // short fade-out at the very end so reverb/echo tails never click when the file stops
    let fade_frames = ((sr as f32 * 0.15) as usize).min(total).max(1);
    for i in 0..fade_frames {
        let g = 1.0 - i as f32 / fade_frames as f32;
        let n = total - 1 - i;
        out[n * 2] *= g;
        out[n * 2 + 1] *= g;
    }
    let mut peak = 0.0f32;
    let mut sum = 0.0f64;
    for &s in &out {
        peak = peak.max(s.abs());
        sum += (s as f64) * (s as f64);
    }
    let rms = (sum / out.len() as f64).sqrt() as f32;
    let wav = encode_wav_pcm16(&out, sr);
    std::fs::write(path, &wav).map_err(|e| e.to_string())?;
    Ok((wav.len(), peak, rms, ev.len()))
}

fn load_renderer() -> (Renderer2D, Assets) {
    let atlas = Atlas::from_grid_png(include_bytes!("../assets/fx.png"), 256, 256).expect("decode fx.png");
    assert_eq!(atlas.tile_count(), FX_CELLS, "fx atlas must have 16 cells");
    let street_data = Texture::from_image_bytes(include_bytes!("../assets/street.png")).expect("decode street.png");
    let hud_data = Texture::from_image_bytes(include_bytes!("../assets/hud.png")).expect("decode hud.png");
    let fill_data = Texture::from_image_bytes(include_bytes!("../assets/hud_fill.png")).expect("decode hud_fill.png");
    let cast0 = Texture::from_image_bytes(include_bytes!("../assets/cast_white_lash.png")).expect("decode cast_white_lash.png");
    let cast1 = Texture::from_image_bytes(include_bytes!("../assets/cast_chain_storm.png")).expect("decode cast_chain_storm.png");
    assert_eq!((street_data.width, street_data.height), (1280, 720));
    assert_eq!((hud_data.width, hud_data.height), (1280, 720));
    assert_eq!((fill_data.width, fill_data.height), (256, 128));

    // Blender-rendered character sprites (RGBA, trimmed to content)
    let interior_data = Texture::from_image_bytes(include_bytes!("../assets/interior.png")).expect("decode interior.png");
    // Character sprites are decoded by the engine loader `kengai_assets2d::image_io` (PNG/WebP/... -> RGBA8)
    // and uploaded to renderer_2d through `Texture::from_rgba`.
    let sprite = |bytes: &[u8], what: &str| -> Texture {
        let img = kengai_assets2d::image_io::decode(bytes).unwrap_or_else(|e| panic!("decode {what}: {e}"));
        kengai_assets2d::image_io::validate(&img).unwrap_or_else(|e| panic!("{what}: {e}"));
        Texture::from_rgba(img.width, img.height, img.rgba).unwrap_or_else(|e| panic!("{what}: {e}"))
    };
    let hero_idle_d = sprite(include_bytes!("../assets/hero_idle.png"), "hero_idle.png");
    let hero_cast_d = sprite(include_bytes!("../assets/hero_cast.png"), "hero_cast.png");
    let hero_slash_d = sprite(include_bytes!("../assets/hero_slash.png"), "hero_slash.png");
    let hero_hurt_d = sprite(include_bytes!("../assets/hero_hurt.png"), "hero_hurt.png");
    let hero_guard_d = sprite(include_bytes!("../assets/hero_guard.png"), "hero_guard.png");
    let ghoul_a_d = sprite(include_bytes!("../assets/ghoul_a.png"), "ghoul_a.png");
    let ghoul_b_d = sprite(include_bytes!("../assets/ghoul_b.png"), "ghoul_b.png");
    let ghoul_c_d = sprite(include_bytes!("../assets/ghoul_c.png"), "ghoul_c.png");
    let ghoul_l_d = sprite(include_bytes!("../assets/ghoul_lunge.png"), "ghoul_lunge.png");
    let ghoul_atk_d = sprite(include_bytes!("../assets/ghoul_attack.png"), "ghoul_attack.png");
    let ghoul_d_d = sprite(include_bytes!("../assets/ghoul_dead.png"), "ghoul_dead.png");
    let boss_d = sprite(include_bytes!("../assets/boss.png"), "boss.png");
    let label_loot_d = Texture::from_image_bytes(include_bytes!("../assets/label_loot.png")).expect("decode label_loot.png");
    let boss_name_d = Texture::from_image_bytes(include_bytes!("../assets/boss_name.png")).expect("decode boss_name.png");
    let panel_d = Texture::from_image_bytes(include_bytes!("../assets/panel_inventory.png")).expect("decode panel_inventory.png");
    assert_eq!((interior_data.width, interior_data.height), (1280, 720));
    let sz = |d: &Texture| [d.width as f32, d.height as f32];

    let mut r = match Renderer2D::new() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("[hello_nightwatch] GPU unavailable: {e}");
            std::process::exit(1);
        }
    };
    println!("[hello_nightwatch] GPU backend: {} ({})", r.adapter_name, r.backend);
    let fx_tex = r.create_texture(&atlas.texture);
    let street = r.create_texture(&street_data);
    let interior = r.create_texture(&interior_data);
    let hud = r.create_texture(&hud_data);
    let hud_fill = r.create_texture(&fill_data);
    let cast = [r.create_texture(&cast0), r.create_texture(&cast1)];
    let solid = r.create_texture(&Texture::solid(4, 4, [255, 255, 255, 255]));
    let hero = [r.create_texture(&hero_idle_d), r.create_texture(&hero_cast_d), r.create_texture(&hero_slash_d), r.create_texture(&hero_hurt_d), r.create_texture(&hero_guard_d)];
    let hero_sz = [sz(&hero_idle_d), sz(&hero_cast_d), sz(&hero_slash_d), sz(&hero_hurt_d), sz(&hero_guard_d)];
    let ghoul = [
        r.create_texture(&ghoul_a_d), r.create_texture(&ghoul_b_d), r.create_texture(&ghoul_c_d),
        r.create_texture(&ghoul_l_d), r.create_texture(&ghoul_atk_d), r.create_texture(&ghoul_d_d),
    ];
    let ghoul_sz = [sz(&ghoul_a_d), sz(&ghoul_b_d), sz(&ghoul_c_d), sz(&ghoul_l_d), sz(&ghoul_atk_d), sz(&ghoul_d_d)];
    let boss = r.create_texture(&boss_d);
    let boss_sz = sz(&boss_d);
    let label_loot = r.create_texture(&label_loot_d);
    let boss_name = r.create_texture(&boss_name_d);
    let panel = r.create_texture(&panel_d);
    // Animation manifest parsed by the engine crate `kengai_assets2d` (states, textures, fps, hold_s, motion).
    let manifest = kengai_assets2d::manifest::parse_manifest(ANIM_MANIFEST).expect("anim_manifest.json");
    let anim_lib = kengai_assets2d::anim::Library::from_manifest(&manifest);
    let tune = build_tune(&anim_lib);
    for need in ["hero", "werewolf", "boss"] {
        assert!(anim_lib.actor(need).is_some(), "anim_manifest.json: actor `{need}` missing");
    }
    println!(
        "[hello_nightwatch] anim_manifest.json: {} bytes, {} actors [{}], {} notes",
        ANIM_MANIFEST.len(),
        anim_lib.actors.len(),
        anim_lib.summary(),
        manifest.notes.len()
    );
    println!(
        "[hello_nightwatch] manifest tuning: hero h={}m bob={}m@{}Hz slash={}s hit={}s | wolf h={}m bob={}m@{}Hz walk={}fps lunge={}s pulse={:?} hit=+{}*flash/{}s squash={:?} sink={}m rot={}rad/{}s | boss h={}m pulse={:?} hit=+{}*flash/{}s",
        tune.hero.height_m, tune.hero.bob_m, tune.hero.bob_hz, tune.hero.hold_slash, tune.hero.hold_hit,
        tune.wolf.height_m, tune.wolf.bob_m, tune.wolf.bob_hz, tune.wolf.walk_fps, tune.wolf.lunge_hold,
        tune.wolf.lunge_pulse, tune.wolf.hit_gain, tune.wolf.hit_decay, tune.wolf.squash, tune.wolf.sink_m,
        tune.wolf.rotate_rad, tune.wolf.rotate_s,
        tune.boss.height_m, tune.boss.lunge_pulse, tune.boss.hit_gain, tune.boss.hit_decay
    );
    println!(
        "[hello_nightwatch] sprites: hero idle {:.0}x{:.0} cast {:.0}x{:.0} slash {:.0}x{:.0} hurt {:.0}x{:.0} guard {:.0}x{:.0}; wolf idle {:.0}x{:.0} walk {:.0}x{:.0} lunge {:.0}x{:.0} dead {:.0}x{:.0}; boss {:.0}x{:.0}",
        hero_sz[0][0], hero_sz[0][1], hero_sz[1][0], hero_sz[1][1], hero_sz[2][0], hero_sz[2][1], hero_sz[3][0], hero_sz[3][1], hero_sz[4][0], hero_sz[4][1],
        ghoul_sz[0][0], ghoul_sz[0][1], ghoul_sz[1][0], ghoul_sz[1][1], ghoul_sz[3][0], ghoul_sz[3][1], ghoul_sz[5][0], ghoul_sz[5][1], boss_sz[0], boss_sz[1]
    );
    let assets = Assets { anim: anim_lib, tune, atlas, fx_tex, street, interior, hud, hud_fill, cast, solid, hero, hero_sz, ghoul, ghoul_sz, boss, boss_sz, label_loot, boss_name, panel };
    (r, assets)
}

struct PlaySource {
    r: Renderer2D,
    assets: Assets,
    st: State,
    rng: Rng,
    steps: u32,
    acc: f32,
    paused: bool,
    hero_off: [f32; 2],
    base_hero: [f32; 2],
    frames: u64,
}

impl PlaySource {
    fn reset_script(&mut self) {
        self.st = State::new();
        self.rng = Rng(0x4E49_4748);
        self.steps = 0;
        self.acc = 0.0;
        self.base_hero = HERO_HOME;
    }
}

impl kengai_shell::FrameSource for PlaySource {
    fn update(&mut self, dt: f32, input: &mut kengai_shell::InputState) -> Option<Vec<u32>> {
        use kengai_shell::Key;
        if input.was_pressed(Key::Space) {
            self.paused = !self.paused;
        }
        if input.was_pressed(Key::R) {
            self.reset_script();
            self.hero_off = [0.0, 0.0];
            self.paused = false;
        }
        if !self.paused {
            // RawInput preview: WASD / arrows shift the hunter on top of the scripted motion.
            let mut mv = [0.0f32, 0.0f32];
            if input.is_held(Key::A) || input.is_held(Key::Left) {
                mv[0] -= 1.0;
            }
            if input.is_held(Key::D) || input.is_held(Key::Right) {
                mv[0] += 1.0;
            }
            if input.is_held(Key::W) || input.is_held(Key::Up) {
                mv[1] -= 1.0;
            }
            if input.is_held(Key::S) || input.is_held(Key::Down) {
                mv[1] += 1.0;
            }
            self.hero_off[0] = (self.hero_off[0] + mv[0] * 150.0 * dt).clamp(-420.0, 420.0);
            self.hero_off[1] = (self.hero_off[1] + mv[1] * 110.0 * dt).clamp(-180.0, 180.0);
            self.acc += dt.min(0.1);
            while self.acc >= DT {
                self.st.t = self.steps as f32 * DT;
                self.st.step(&mut self.rng);
                self.steps += 1;
                self.acc -= DT;
                if self.st.t >= T_END {
                    // Loop the 9.6 s slice: street -> interior -> boss -> street.
                    self.reset_script();
                    break;
                }
            }
            self.base_hero = self.st.hero;
        }
        self.st.hero = [
            (self.base_hero[0] + self.hero_off[0]).clamp(70.0, VW - 60.0),
            (self.base_hero[1] + self.hero_off[1]).clamp(210.0, VH - 80.0),
        ];
        self.frames += 1;
        match render_pixels(&mut self.r, &self.assets, &self.st) {
            Ok(px) => Some(px),
            Err(e) => {
                eprintln!("[hello_nightwatch] play render error: {e}");
                None
            }
        }
    }

    fn shutdown(&mut self) {
        println!(
            "[hello_nightwatch] play stopped: {} frames, hero offset ({:.0}, {:.0})",
            self.frames, self.hero_off[0], self.hero_off[1]
        );
    }
}

/// Windowed real-time playback of the slice (`--play`): `kengai_shell` window +
/// `renderer_2d` frames; the 60 Hz script loops, WASD/arrows move the hunter.
fn run_play() -> Result<(), String> {
    // Optional `--frames N` (with `--play`) closes the window after N frames (autotest/benchmark).
    let args: Vec<String> = std::env::args().collect();
    let max_frames = args
        .iter()
        .position(|a| a == "--frames")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse::<u64>().ok());
    let (r, assets) = load_renderer();
    let mut src = PlaySource {
        r,
        assets,
        st: State::new(),
        rng: Rng(0x4E49_4748),
        steps: 0,
        acc: 0.0,
        paused: false,
        hero_off: [0.0, 0.0],
        base_hero: HERO_HOME,
        frames: 0,
    };
    src.st.step(&mut src.rng);
    src.base_hero = src.st.hero;
    let cfg = kengai_shell::ShellConfig {
        title: "Hello Nightwatch — play · WASD/стрелки — герой · Space — пауза · R — рестарт · F11 — фуллскрин · Esc — выход".to_string(),
        max_frames,
        ..Default::default()
    };
    kengai_shell::run(cfg, Box::new(src))
}

fn main() {
    #![allow(unused_assignments)]
    if std::env::args().any(|a| a == "--play") {
        if let Err(e) = run_play() {
            eprintln!("[hello_nightwatch] play failed: {e}");
            std::process::exit(1);
        }
        return;
    }
    let out_path = std::env::args().nth(1).unwrap_or_else(|| "hello_nightwatch.ppm".to_string());
    let shots_dir = std::env::var("HELLO_NIGHTWATCH_SHOTS").ok();
    let audio_path = std::env::var("HELLO_NIGHTWATCH_AUDIO").ok();

    let (mut r, assets) = load_renderer();

    let mut st = State::new();
    let mut rng = Rng(0x4E49_4748);
    let shot_times: [(&str, f32); SHOT_COUNT] = [
        ("shot_0_approach", 0.80),
        ("shot_1_cast", 1.72),
        ("shot_2_lash", 2.03),
        ("shot_3_melee", 3.31),
        ("shot_4_storm", 4.39),
        ("shot_5_aftermath", 5.30),
        ("shot_6_interior", 6.05),
        ("shot_7_loot", 6.85),
        ("shot_8_boss", 7.95),
        ("shot_9_slam", 8.34),
    ];
    let mut shot_done = [false; SHOT_COUNT];
    let mut steps = 0u32;
    let mut last_ms = 0.0f32;
    let mut last_quads = 0usize;
    let mut last_batches = 0usize;
    let mut audio_stats: Option<(usize, f32, f32, usize)> = None;

    loop {
        st.t = steps as f32 * DT;
        let t = st.t;
        st.step(&mut rng);
        if let Some(dir) = &shots_dir {
            for (i, (name, ts)) in shot_times.iter().enumerate() {
                if !shot_done[i] && t >= *ts {
                    shot_done[i] = true;
                    let path = format!("{dir}/{name}.ppm");
                    if let Err(e) = render_frame(&mut r, &assets, &st, &path) {
                        eprintln!("[hello_nightwatch] shot render failed: {e}");
                        std::process::exit(1);
                    }
                    last_ms = r.last_ms;
                    last_quads = r.last_quads;
                    last_batches = r.last_batches;
                    println!("[hello_nightwatch] t={:.2} shot {name}: quads={} batches={} render={:.2} ms", t, last_quads, last_batches, last_ms);
                }
            }
        }
        steps += 1;
        if t >= T_END {
            break;
        }
    }

    if let Some(p) = &audio_path {
        match render_soundscape(p) {
            Ok((bytes, peak, rms, events)) => {
                println!("[hello_nightwatch] audio: {events} events -> {p} ({bytes} bytes, peak {peak:.3}, rms {rms:.4})");
                audio_stats = Some((bytes, peak, rms, events));
            }
            Err(e) => {
                eprintln!("[hello_nightwatch] audio render failed: {e}");
                std::process::exit(1);
            }
        }
    }

    st.t = steps as f32 * DT;
    st.step(&mut rng);
    if let Err(e) = render_frame(&mut r, &assets, &st, &out_path) {
        eprintln!("[hello_nightwatch] render/write failed: {e}");
        std::process::exit(1);
    }
    last_ms = r.last_ms;
    last_quads = r.last_quads;
    last_batches = r.last_batches;

    let down = st.ghouls.iter().filter(|g| !g.alive).count();
    let ghouls: usize = N_GHOULS;
    let success = st.hits_done == HITS.len()
        && down == ghouls
        && st.casts_done == 2
        && st.hero_hurt
        && st.splashes_spawned >= 60
        && st.slam_done
        && st.roar_done
        && shot_done.iter().filter(|d| **d).count() == if shots_dir.is_some() { SHOT_COUNT } else { 0 }
        && audio_path.as_ref().map(|_| audio_stats.is_some()).unwrap_or(true);
    println!(
        "[hello_nightwatch] steps={} sim={:.2}s scenes=3 (street 0.0-5.7, interior 5.7-7.2, boss 7.2-9.6) quads={} batches={} render={:.2} ms",
        steps, st.t, last_quads, last_batches, last_ms
    );
    println!(
        "[hello_nightwatch] hits={}/{} ghouls_down={}/{} casts={} hp={:.0}% mana={:.0}% splashes={} rain_drops={}",
        st.hits_done,
        HITS.len(),
        down,
        ghouls,
        st.casts_done,
        st.hp * 100.0,
        st.mana * 100.0,
        st.splashes_spawned,
        RAIN_DROPS
    );
    match audio_stats {
        Some((bytes, peak, rms, events)) => println!("[hello_nightwatch] soundscape: events={events} bytes={bytes} peak={peak:.3} rms={rms:.4}"),
        None => {}
    }
    if success {
        println!("[hello_nightwatch] saved {out_path} (1280x720)");
        println!("[hello_nightwatch] OK: night-patrol slice script completed");
    } else {
        eprintln!("[hello_nightwatch] FAIL: script did not reach the expected end state");
        std::process::exit(2);
    }
}
