//! Hello Nightwatch: a scripted night-patrol ARPG slice on `renderer_2d`
//! (v0.2: rotated quads + additive blending) and `kengai_audio`.
//!
//! Art pipeline: the rainy night intersection plate (`assets/street.png`) and the
//! character sprites (`hero_*.png`, `ghoul_*.png`, `boss.png`) are rendered in Blender
//! (Cycles/OptiX) by `blender/blender_street.py` + `blender/post_street.py` and
//! `blender/blender_chars.py` (see `blender/README.md`); the 16-cell fx atlas
//! (`fx.png`), HUD (`hud.png`, `hud_fill.png`) and cast bars come from `gen_assets.py`.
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

use kengai_audio::{encode_wav_pcm16, noise_burst, tone, AudioMixer, PlayParams, Wave};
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
const T_END: f32 = 5.70;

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
            shake: [0.0, 0.0],
        }
    }

    fn step(&mut self, rng: &mut Rng) {
        let t = self.t;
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

struct Assets {
    atlas: Atlas,
    fx_tex: u32,
    street: u32,
    hud: u32,
    hud_fill: u32,
    cast: [u32; 2],
    solid: u32,
    /// hero sprites: 0 idle, 1 cast
    hero: [u32; 2],
    hero_sz: [[f32; 2]; 2],
    /// ghoul sprites: 0 walk A, 1 walk B, 2 lunge, 3 fallen
    ghoul: [u32; 4],
    ghoul_sz: [[f32; 2]; 4],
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

/// Ghoul sprite cell index (into `Assets::ghoul`) and alpha.
fn ghoul_sprite(g: &Ghoul, t: f32) -> (usize, f32) {
    if !g.alive {
        let d = (t - g.dead_since).max(0.0);
        return (3, (1.0 - (d / 1.1).clamp(0.0, 1.0) * 0.45).max(0.3));
    }
    if g.lunge_at > 0.0 {
        let d = t - (g.lunge_at - 0.32);
        if d > 0.08 && d < 0.64 {
            return (2, 1.0);
        }
    }
    let moving = t < g.arrive;
    if moving {
        let step = ((t * 7.5 + g.phase).sin() > 0.0) as usize;
        return (if step == 0 { 0 } else { 1 }, 1.0);
    }
    (0, 1.0)
}

fn render_frame(r: &mut Renderer2D, assets: &Assets, st: &State, out_path: &str) -> Result<(), String> {
    let mut draw = DrawList::new();
    let t = st.t;
    let atlas = &assets.atlas;
    let fx_tex = assets.fx_tex;
    let ox = st.shake[0] - VW * 0.5;
    let oy = st.shake[1] - VH * 0.5;
    let wrect = |x: f32, y: f32, w: f32, h: f32| Rect::new(x + ox, y + oy, w, h);
    let hrect = |x: f32, y: f32, w: f32, h: f32| Rect::new(x - VW * 0.5, y - VH * 0.5, w, h);

    // ---------------- world ----------------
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
        let (cell, alpha) = ghoul_sprite(g, t);
        let (gx, gy) = (g.cur[0], g.cur[1]);
        let mut hit_age = 99.0f32;
        for h in HITS.iter() {
            if h.ghoul == gi && t >= h.t {
                hit_age = hit_age.min(t - h.t);
            }
        }
        let sz = assets.ghoul_sz[cell];
        let k = 0.36;
        let bob = if g.alive && t < g.arrive { ((t * 7.5 + g.phase).sin()).abs() * 4.0 } else { 0.0 };
        let w = sz[0] * k;
        let h = sz[1] * k;
        let dst = wrect(gx - w * 0.5, gy - h * 0.95 - bob, w, h);
        let z = 12.0 + gy * 0.001;
        if !g.alive {
            // dark blood pool under the fallen ghoul
            fx(&mut draw, fx_tex, atlas, GLOW, wrect(gx - 60.0, gy - 26.0, 120.0, 42.0), col(0.10, 0.015, 0.02, 0.62 * alpha), z - 0.002);
        }
        draw.push_texture_ex(assets.ghoul[cell], dst, col(1.0, 1.0, 1.0, alpha), [0.0, 0.0], z, 0.0, false);
        if g.alive && hit_age < 0.16 {
            // additive flash on the silhouette when hit
            let f = 1.0 - hit_age / 0.16;
            let fc = match cell {
                2 => col(1.0, 0.55, 0.45, 0.62 * f),
                _ => col(1.0, 0.72, 0.62, 0.55 * f),
            };
            draw.push_texture_ex(assets.ghoul[cell], dst, fc, [0.0, 0.0], z + 0.0003, 0.0, true);
        }
        if g.alive {
            // soft flickering red halo around the head (eyes are emissive in the sprite itself)
            let eg = 0.15 + 0.05 * (t * 9.0 + g.phase).sin();
            let (fx_, fy_) = if cell == 2 { (0.20, 0.70) } else { (0.43, 0.33) };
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
    let hero_cell = if casting { 1usize } else { 0usize };
    let breathe = if casting { 1.0 } else { 1.0 + 0.010 * (t * 2.6).sin() };
    let hsz = assets.hero_sz[hero_cell];
    let hk = 0.50;
    let hw = hsz[0] * hk * breathe;
    let hh = hsz[1] * hk * breathe;
    draw.push_texture_ex(assets.hero[hero_cell], wrect(hx - hw * 0.5, hy - hh * 0.96, hw, hh), col(1.0, 1.0, 1.0, 1.0), [0.0, 0.0], 12.0 + hy * 0.001 + 0.0006, 0.0, false);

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
    };
    let cam = Camera2D::new([0.0, 0.0], 1.0);
    let px = r.render(&draw, &cam, &cfg)?;
    write_ppm(out_path, px, cfg.output_size[0], cfg.output_size[1])
}

// ===================================================================== audio
struct ClipEvent {
    t: f32,
    clip: kengai_audio::AudioClip,
    vol: f32,
}

fn render_soundscape(path: &str) -> Result<(usize, f32, f32, usize), String> {
    let sr = 48_000u32;
    let total_secs = 6.0f32;
    let total = (sr as f32 * total_secs) as usize;
    let mut ev: Vec<ClipEvent> = Vec::new();
    let mut add = |t: f32, clip: kengai_audio::AudioClip, vol: f32| ev.push(ClipEvent { t, clip, vol });

    // bed: rain hiss + low rumble + E-minor sub drone (cycles through the whole clip)
    add(0.0, noise_burst(total_secs + 0.25, sr, 0.20, 0.0, 7, 0.58), 1.0);
    add(0.0, noise_burst(total_secs + 0.25, sr, 0.24, 0.0, 11, 0.035), 1.0);
    add(0.0, tone(41.2, 41.2, total_secs + 0.25, sr, 0.17, 0.0, Wave::Sine), 1.0);
    add(0.0, tone(82.4, 82.4, total_secs + 0.25, sr, 0.065, 0.0, Wave::Triangle), 1.0);
    add(0.0, tone(123.5, 123.5, total_secs + 0.25, sr, 0.045, 0.0, Wave::Sine), 1.0);
    add(0.0, tone(164.8, 164.8, total_secs + 0.25, sr, 0.028, 0.0, Wave::Sine), 1.0);

    // distant thunder
    add(0.55, noise_burst(2.4, sr, 0.42, 2.0, 31, 0.02), 1.0);
    add(0.55, tone(68.0, 32.0, 2.2, sr, 0.24, 1.7, Wave::Sine), 1.0);
    // ghoul growls
    add(0.90, tone(150.0, 84.0, 0.55, sr, 0.20, 2.6, Wave::Saw), 1.0);
    add(0.90, noise_burst(0.55, sr, 0.12, 3.2, 17, 0.22), 1.0);
    add(2.45, tone(140.0, 78.0, 0.60, sr, 0.18, 2.2, Wave::Saw), 1.0);
    add(2.45, noise_burst(0.60, sr, 0.11, 3.0, 21, 0.2), 1.0);
    // hero clawed
    add(T_HURT, tone(190.0, 88.0, 0.26, sr, 0.24, 6.0, Wave::Saw), 1.0);
    add(T_HURT, noise_burst(0.20, sr, 0.18, 10.0, 19, 0.4), 1.0);
    // cast 1 charge
    add(CAST1_START, tone(210.0, 1350.0, 0.58, sr, 0.11, 0.4, Wave::Triangle), 1.0);
    add(CAST1_START, noise_burst(0.55, sr, 0.08, 0.5, 23, 0.9), 1.0);
    // White Lash release
    add(T_LASH, tone(2600.0, 380.0, 0.30, sr, 0.26, 5.0, Wave::Square), 1.0);
    add(T_LASH, noise_burst(0.50, sr, 0.30, 6.5, 41, 0.82), 1.0);
    add(T_LASH, tone(92.0, 40.0, 0.32, sr, 0.34, 8.0, Wave::Sine), 1.0);
    for (k, t0) in [0.02f32, 0.05, 0.08, 0.10].iter().enumerate() {
        add(T_LASH + t0, noise_burst(0.18, sr, 0.20, 14.0, 43 + k as u32 * 2, 0.5), 1.0);
        add(T_LASH + t0, tone(420.0, 120.0, 0.14, sr, 0.13, 12.0, Wave::Square), 1.0);
    }
    // blade slash + two cuts
    add(T_SLASH_VFX, noise_burst(0.28, sr, 0.24, 8.0, 51, 0.95), 1.0);
    add(T_SLASH_VFX, tone(1100.0, 220.0, 0.22, sr, 0.14, 7.0, Wave::Triangle), 1.0);
    add(T_MELEE, noise_burst(0.18, sr, 0.21, 14.0, 53, 0.5), 1.0);
    add(T_MELEE + 0.05, noise_burst(0.18, sr, 0.21, 14.0, 55, 0.5), 1.0);
    // cast 2 charge
    add(CAST2_START, tone(170.0, 1800.0, 0.36, sr, 0.12, 0.3, Wave::Triangle), 1.0);
    add(CAST2_START, noise_burst(0.34, sr, 0.09, 0.4, 61, 0.9), 1.0);
    // Chain Storm release + follow-up strikes
    add(T_STORM, tone(3200.0, 190.0, 0.50, sr, 0.28, 3.6, Wave::Square), 1.0);
    add(T_STORM, noise_burst(0.80, sr, 0.36, 4.0, 71, 0.88), 1.0);
    add(T_STORM, tone(84.0, 30.0, 0.45, sr, 0.38, 5.0, Wave::Sine), 1.0);
    add(T_STORM, noise_burst(1.40, sr, 0.26, 2.2, 73, 0.02), 1.0);
    for (k, dt) in [0.12f32, 0.22, 0.32].iter().enumerate() {
        add(T_STORM + dt, noise_burst(0.22, sr, 0.22, 12.0, 75 + k as u32 * 2, 0.6), 1.0);
        add(T_STORM + dt, tone(2200.0, 300.0, 0.18, sr, 0.16, 8.0, Wave::Square), 1.0);
    }
    // aftermath bell
    add(5.15, tone(72.0, 72.0, 1.0, sr, 0.16, 2.4, Wave::Sine), 1.0);
    add(5.15, tone(144.0, 144.0, 0.9, sr, 0.07, 3.0, Wave::Sine), 1.0);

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

fn main() {
    #![allow(unused_assignments)]
    let out_path = std::env::args().nth(1).unwrap_or_else(|| "hello_nightwatch.ppm".to_string());
    let shots_dir = std::env::var("HELLO_NIGHTWATCH_SHOTS").ok();
    let audio_path = std::env::var("HELLO_NIGHTWATCH_AUDIO").ok();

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
    let hero_idle_d = Texture::from_image_bytes(include_bytes!("../assets/hero_idle.png")).expect("decode hero_idle.png");
    let hero_cast_d = Texture::from_image_bytes(include_bytes!("../assets/hero_cast.png")).expect("decode hero_cast.png");
    let ghoul_a_d = Texture::from_image_bytes(include_bytes!("../assets/ghoul_a.png")).expect("decode ghoul_a.png");
    let ghoul_b_d = Texture::from_image_bytes(include_bytes!("../assets/ghoul_b.png")).expect("decode ghoul_b.png");
    let ghoul_l_d = Texture::from_image_bytes(include_bytes!("../assets/ghoul_lunge.png")).expect("decode ghoul_lunge.png");
    let ghoul_d_d = Texture::from_image_bytes(include_bytes!("../assets/ghoul_dead.png")).expect("decode ghoul_dead.png");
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
    let hud = r.create_texture(&hud_data);
    let hud_fill = r.create_texture(&fill_data);
    let cast = [r.create_texture(&cast0), r.create_texture(&cast1)];
    let solid = r.create_texture(&Texture::solid(4, 4, [255, 255, 255, 255]));
    let hero = [r.create_texture(&hero_idle_d), r.create_texture(&hero_cast_d)];
    let hero_sz = [sz(&hero_idle_d), sz(&hero_cast_d)];
    let ghoul = [r.create_texture(&ghoul_a_d), r.create_texture(&ghoul_b_d), r.create_texture(&ghoul_l_d), r.create_texture(&ghoul_d_d)];
    let ghoul_sz = [sz(&ghoul_a_d), sz(&ghoul_b_d), sz(&ghoul_l_d), sz(&ghoul_d_d)];
    println!(
        "[hello_nightwatch] sprites: hero {:.0}x{:.0}/{:.0}x{:.0}, ghoul {:.0}x{:.0}/{:.0}x{:.0}/{:.0}x{:.0}/{:.0}x{:.0}",
        hero_sz[0][0], hero_sz[0][1], hero_sz[1][0], hero_sz[1][1],
        ghoul_sz[0][0], ghoul_sz[0][1], ghoul_sz[1][0], ghoul_sz[1][1], ghoul_sz[2][0], ghoul_sz[2][1], ghoul_sz[3][0], ghoul_sz[3][1]
    );
    let assets = Assets { atlas, fx_tex, street, hud, hud_fill, cast, solid, hero, hero_sz, ghoul, ghoul_sz };

    let mut st = State::new();
    let mut rng = Rng(0x4E49_4748);
    let shot_times: [(&str, f32); 6] = [
        ("shot_0_approach", 0.80),
        ("shot_1_cast", 1.72),
        ("shot_2_lash", 2.03),
        ("shot_3_melee", 3.31),
        ("shot_4_storm", 4.39),
        ("shot_5_aftermath", 5.30),
    ];
    let mut shot_done = [false; 6];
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
        && shot_done.iter().filter(|d| **d).count() == if shots_dir.is_some() { 6 } else { 0 }
        && audio_path.as_ref().map(|_| audio_stats.is_some()).unwrap_or(true);
    println!(
        "[hello_nightwatch] steps={} sim={:.2}s quads={} batches={} render={:.2} ms",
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
