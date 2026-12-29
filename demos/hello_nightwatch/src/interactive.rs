//! Interactive `hello_nightwatch` episode (P0-2): real game state on `kengai_shell` +
//! `renderer_2d` instead of the scripted timeline.
//!
//! * Fixed 60 Hz deterministic simulation ([`Game::step`] with [`Pad`] inputs):
//!   WASD movement, mouse-aimed bolts (LMB / F), shield (Space, frontal damage cut +
//!   mana drain), dash (Shift, i-frames + mana cost), werewolf AI (approach, windup,
//!   lunge, recover, knockback, death) with manifest timing/motion via
//!   `kengai_assets2d`, two waves (3 + 4 werewolves, the last one is the alpha boss),
//!   HP/mana, victory/defeat, R restart, smooth hero-follow camera with shake.
//! * `--play` opens the window (`kengai_shell`), live `InputState` → [`Pad`].
//! * `--autotest [--frames N]` runs a deterministic bot headless, records the inputs,
//!   replays them on a fresh game and compares state hashes (deterministic replay),
//!   prints a summary; with `HELLO_NIGHTWATCH_SHOTS=<dir>` it also renders key frames.

use super::*;
use kengai_assets2d::anim::Animator;
use crate::live_audio::LiveAudio;

// ------------------------------------------------------------------ tiny 3x5 bitmap font
fn glyph(c: char) -> [u8; 5] {
    match c {
        'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        'B' => [0b110, 0b101, 0b110, 0b101, 0b110],
        'C' => [0b011, 0b100, 0b100, 0b100, 0b011],
        'D' => [0b110, 0b101, 0b101, 0b101, 0b110],
        'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        'F' => [0b111, 0b100, 0b110, 0b100, 0b100],
        'G' => [0b011, 0b100, 0b101, 0b101, 0b011],
        'H' => [0b101, 0b101, 0b111, 0b101, 0b101],
        'I' => [0b111, 0b010, 0b010, 0b010, 0b111],
        'J' => [0b001, 0b001, 0b001, 0b101, 0b010],
        'K' => [0b101, 0b101, 0b110, 0b101, 0b101],
        'L' => [0b100, 0b100, 0b100, 0b100, 0b111],
        'M' => [0b101, 0b111, 0b111, 0b101, 0b101],
        'N' => [0b101, 0b111, 0b111, 0b111, 0b101],
        'O' => [0b010, 0b101, 0b101, 0b101, 0b010],
        'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        'Q' => [0b010, 0b101, 0b101, 0b110, 0b011],
        'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        'S' => [0b011, 0b100, 0b010, 0b001, 0b110],
        'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        'U' => [0b101, 0b101, 0b101, 0b101, 0b111],
        'V' => [0b101, 0b101, 0b101, 0b101, 0b010],
        'W' => [0b101, 0b101, 0b111, 0b111, 0b101],
        'X' => [0b101, 0b101, 0b010, 0b101, 0b101],
        'Y' => [0b101, 0b101, 0b010, 0b010, 0b010],
        'Z' => [0b111, 0b001, 0b010, 0b100, 0b111],
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b110, 0b001, 0b010, 0b100, 0b111],
        '3' => [0b110, 0b001, 0b010, 0b001, 0b110],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b110, 0b001, 0b110],
        '6' => [0b011, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b110],
        '-' => [0b000, 0b000, 0b111, 0b000, 0b000],
        '/' => [0b001, 0b001, 0b010, 0b100, 0b100],
        ':' => [0b000, 0b010, 0b000, 0b010, 0b000],
        '.' => [0b000, 0b000, 0b000, 0b000, 0b010],
        '%' => [0b101, 0b001, 0b010, 0b100, 0b101],
        '!' => [0b010, 0b010, 0b010, 0b000, 0b010],
        _ => [0; 5],
    }
}

fn text_width(s: &str, px: f32) -> f32 {
    s.chars().count() as f32 * 4.0 * px
}

/// Screen-space bitmap text (parallax 0 = fixed to the screen).
#[allow(clippy::too_many_arguments)]
fn text(draw: &mut DrawList, solid: u32, s: &str, x: f32, y: f32, px: f32, color: [f32; 4], z: f32) {
    let mut cx = x;
    for ch in s.chars() {
        let g = glyph(ch.to_ascii_uppercase());
        for (row, bits) in g.iter().enumerate() {
            for bit in 0..3 {
                if bits & (1 << (2 - bit)) != 0 {
                    let r = Rect::new(cx + bit as f32 * px - VW * 0.5, y + row as f32 * px - VH * 0.5, px + 0.35, px + 0.35);
                    draw.push_raw(solid, [0.0, 0.0, 1.0, 1.0], r, color, [0.0, 0.0], z);
                }
            }
        }
        cx += 4.0 * px;
    }
}

fn text_centered(draw: &mut DrawList, solid: u32, s: &str, cx: f32, y: f32, px: f32, color: [f32; 4], z: f32) {
    text(draw, solid, s, cx - text_width(s, px) * 0.5, y, px, color, z);
}

// ------------------------------------------------------------------ simulation
pub const STEP: f32 = 1.0 / 60.0;
const HERO_SPEED: f32 = 225.0;
const DASH_SPEED: f32 = 760.0;
const DASH_TIME: f32 = 0.17;
const DASH_CD: f32 = 0.75;
const DASH_COST: f32 = 16.0;
const SHIELD_DRAIN: f32 = 9.0;
const MANA_REGEN: f32 = 12.0;
const SHOT_CD: f32 = 0.22;
const SHOT_COST: f32 = 2.6;
const SHOT_SPEED: f32 = 840.0;
const SHOT_LIFE: f32 = 0.85;
const SHOT_DMG: f32 = 26.0;
const ARENA: [f32; 4] = [90.0, 205.0, 1190.0, 625.0];
const SPAWN_POINTS: [[f32; 2]; 6] = [
    [170.0, 250.0],
    [1110.0, 250.0],
    [170.0, 590.0],
    [1110.0, 590.0],
    [640.0, 215.0],
    [640.0, 615.0],
];

/// One frame of player input (recorded for deterministic replays).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Pad {
    /// Movement axis (unclamped, normalised by the simulation).
    pub mv: [f32; 2],
    /// Aim direction (world /// hero-relative screen direction; normalised by the simulation).
    pub aim: [f32; 2],
    pub attack: bool,
    pub shield: bool,
    pub dash: bool,
    pub restart: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Outcome {
    Playing,
    Win,
    Lose,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum EKind {
    Wolf,
    Boss,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum EState {
    Approach,
    Windup,
    Lunge,
    Recover,
    Knock,
    Dead,
}

#[derive(Clone, Debug)]
struct Enemy {
    kind: EKind,
    pos: [f32; 2],
    vel: [f32; 2],
    hp: f32,
    max_hp: f32,
    state: EState,
    st_t: f32,
    lunge_cd: f32,
    lunge_dir: [f32; 2],
    hit_t: f32,
    dead_t: f32,
    seed: f32,
    face: f32,
    hit_done: bool,
}

#[derive(Clone, Debug)]
struct Shot {
    pos: [f32; 2],
    vel: [f32; 2],
    life: f32,
}

#[derive(Clone, Copy, Debug)]
struct Particle {
    pos: [f32; 2],
    vel: [f32; 2],
    life: f32,
    max_life: f32,
    size: f32,
    color: [f32; 4],
    tile: usize,
}

/// Gameplay events drained by the live mixer every simulation step (not part of state_hash).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SoundEvent {
    Shot,
    Hit,
    Block,
    Dash,
    Hurt,
    Growl(bool),
    Death(bool),
    WaveStart,
    Win,
    Lose,
}

pub struct Game {
    pub sfx_events: Vec<SoundEvent>,
    pub paused_ui: bool,
    seed: u32,
    rng: Rng,
    pub t: f32,
    pub steps: u64,
    hero: [f32; 2],
    hp: f32,
    mana: f32,
    shield_on: bool,
    shield_flash: f32,
    dash_t: f32,
    dash_cd: f32,
    dash_dir: [f32; 2],
    dash_invuln: f32,
    atk_cd: f32,
    cast_anim: f32,
    hurt_anim: f32,
    enemies: Vec<Enemy>,
    shots: Vec<Shot>,
    parts: Vec<Particle>,
    spawn: Vec<(EKind, [f32; 2], f32)>,
    pub wave: u32,
    pub kills: u32,
    pub outcome: Outcome,
    pub outcome_t: f32,
    boss_alive: bool,
    cam: [f32; 2],
    shake: f32,
    hit_flash: f32,
    tune: AnimTune,
}

impl Game {
    pub fn new(seed: u32, tune: &AnimTune) -> Game {
        let mut g = Game {
            sfx_events: Vec::new(),
            paused_ui: false,
            seed,
            rng: Rng(seed),
            t: 0.0,
            steps: 0,
            hero: [640.0, 452.0],
            hp: 100.0,
            mana: 100.0,
            shield_on: false,
            shield_flash: 0.0,
            dash_t: 0.0,
            dash_cd: 0.0,
            dash_dir: [1.0, 0.0],
            dash_invuln: 0.0,
            atk_cd: 0.0,
            cast_anim: 0.0,
            hurt_anim: 0.0,
            enemies: Vec::new(),
            shots: Vec::new(),
            parts: Vec::new(),
            spawn: Vec::new(),
            wave: 0,
            kills: 0,
            outcome: Outcome::Playing,
            outcome_t: 0.0,
            boss_alive: false,
            cam: [0.0, 0.0],
            shake: 0.0,
            hit_flash: 0.0,
            tune: tune.clone(),
        };
        g.start_wave(1);
        g
    }

    fn start_wave(&mut self, wave: u32) {
        self.wave = wave;
        // Deterministic shuffle of spawn points (Fisher-Yates with the game's xorshift RNG).
        let mut pts: Vec<[f32; 2]> = SPAWN_POINTS.to_vec();
        for i in (1..pts.len()).rev() {
            let j = (self.rng.next() * (i as f32 + 1.0)).floor() as usize;
            let j = j.min(i);
            pts.swap(i, j);
        }
        let mut k = 0usize;
        let mut push = |g: &mut Game, kind: EKind, idx: usize, delay: f32| {
            let p = pts[idx % pts.len()];
            g.spawn.push((kind, p, delay));
        };
        if wave == 1 {
            for i in 0..3 {
                push(self, EKind::Wolf, k, i as f32 * 0.45);
                k += 1;
            }
        } else {
            for i in 0..4 {
                push(self, EKind::Wolf, k, i as f32 * 0.35);
                k += 1;
            }
            push(self, EKind::Boss, k, 0.6);
        }
    }

    pub fn restart(&mut self) {
        let seed = self.seed;
        let tune = self.tune.clone();
        *self = Game::new(seed, &tune);
    }

    fn spawn_enemy(&mut self, kind: EKind, pos: [f32; 2]) {
        let seed = self.rng.next() * 10.0;
        let mut pos = pos;
        if kind == EKind::Boss {
            pos[1] = pos[1].max(285.0);
        }
        let (hp, r) = match kind {
            EKind::Wolf => (60.0, 34.0),
            EKind::Boss => (260.0, 56.0),
        };
        self.enemies.push(Enemy {
            kind,
            pos,
            vel: [0.0, 0.0],
            hp,
            max_hp: hp,
            state: EState::Approach,
            st_t: 0.0,
            lunge_cd: 0.5 + seed * 0.15,
            lunge_dir: [0.0, 0.0],
            hit_t: 9.0,
            dead_t: 0.0,
            seed,
            face: if pos[0] > self.hero[0] { -1.0 } else { 1.0 },
            hit_done: false,
        });
        if kind == EKind::Boss {
            self.boss_alive = true;
        }
        self.sfx_events.push(SoundEvent::Growl(kind == EKind::Boss));
        let _ = r;
        for i in 0..8 {
            let a = i as f32 / 8.0 * std::f32::consts::TAU + seed;
            self.parts.push(Particle {
                pos,
                vel: [a.cos() * 90.0, a.sin() * 60.0],
                life: 0.35,
                max_life: 0.35,
                size: 12.0,
                color: col(0.9, 0.35, 0.25, 0.8),
                tile: SPARK,
            });
        }
    }

    fn burst(&mut self, pos: [f32; 2], n: usize, color: [f32; 4], speed: f32, tile: usize) {
        let base = self.rng.next() * std::f32::consts::TAU;
        for i in 0..n {
            let a = base + i as f32 / n as f32 * std::f32::consts::TAU + (self.rng.next() - 0.5) * 0.5;
            let sp = speed * (0.55 + 0.65 * self.rng.next());
            self.parts.push(Particle {
                pos,
                vel: [a.cos() * sp, a.sin() * sp * 0.7 - 30.0],
                life: 0.42,
                max_life: 0.42,
                size: 10.0 + 10.0 * self.rng.next(),
                color,
                tile,
            });
        }
    }

    fn alive_enemies(&self) -> usize {
        self.enemies.iter().filter(|e| e.state != EState::Dead).count()
    }

    /// Fixed-step simulation tick (deterministic given `pad`).
    pub fn step(&mut self, pad: Pad) {
        self.t += STEP;
        self.steps += 1;
        if pad.restart {
            self.restart();
            return;
        }
        self.sfx_events.clear();
        self.cast_anim = (self.cast_anim - STEP).max(0.0);
        self.hurt_anim = (self.hurt_anim - STEP).max(0.0);
        self.shield_flash = (self.shield_flash - STEP).max(0.0);
        self.hit_flash = (self.hit_flash - STEP * 3.0).max(0.0);
        self.atk_cd = (self.atk_cd - STEP).max(0.0);
        self.dash_cd = (self.dash_cd - STEP).max(0.0);
        self.dash_invuln = (self.dash_invuln - STEP).max(0.0);
        self.shake = (self.shake * 0.86).max(0.0);

        // Particles keep animating in every outcome.
        for p in self.parts.iter_mut() {
            p.pos[0] += p.vel[0] * STEP;
            p.pos[1] += p.vel[1] * STEP;
            p.vel[1] += 140.0 * STEP;
            p.life -= STEP;
        }
        self.parts.retain(|p| p.life > 0.0);

        if self.outcome != Outcome::Playing {
            self.outcome_t += STEP;
            self.cam_step();
            return;
        }

        // ---- hero movement / dash ----
        let mv_len = (pad.mv[0] * pad.mv[0] + pad.mv[1] * pad.mv[1]).sqrt();
        let mv = if mv_len > 0.05 { [pad.mv[0] / mv_len, pad.mv[1] / mv_len] } else { [0.0, 0.0] };
        if pad.dash && self.dash_cd <= 0.0 && self.mana >= DASH_COST && mv_len > 0.05 {
            self.dash_t = DASH_TIME;
            self.dash_cd = DASH_CD;
            self.dash_invuln = DASH_TIME + 0.06;
            self.dash_dir = mv;
            self.mana -= DASH_COST;
            self.sfx_events.push(SoundEvent::Dash);
            self.burst(self.hero, 6, col(0.45, 0.72, 1.0, 0.7), 120.0, GLOW);
        }
        if self.dash_t > 0.0 {
            self.dash_t -= STEP;
            self.hero[0] += self.dash_dir[0] * DASH_SPEED * STEP;
            self.hero[1] += self.dash_dir[1] * DASH_SPEED * STEP;
        } else if mv_len > 0.05 {
            let sp = if self.shield_on { HERO_SPEED * 0.55 } else { HERO_SPEED };
            self.hero[0] += mv[0] * sp * STEP;
            self.hero[1] += mv[1] * sp * STEP;
        }
        self.hero[0] = self.hero[0].clamp(ARENA[0], ARENA[2]);
        self.hero[1] = self.hero[1].clamp(ARENA[1], ARENA[3]);

        // ---- shield / mana ----
        let want_shield = pad.shield && self.mana > 1.0 && self.dash_t <= 0.0;
        if want_shield {
            self.mana = (self.mana - SHIELD_DRAIN * STEP).max(0.0);
        } else {
            self.mana = (self.mana + MANA_REGEN * STEP).min(100.0);
        }
        self.shield_on = want_shield;

        // ---- attack ----
        let aim_len = (pad.aim[0] * pad.aim[0] + pad.aim[1] * pad.aim[1]).sqrt();
        let aim = if aim_len > 0.05 { [pad.aim[0] / aim_len, pad.aim[1] / aim_len] } else { [1.0, 0.0] };
        if pad.attack && self.atk_cd <= 0.0 && self.mana >= SHOT_COST && self.dash_t <= 0.0 {
            self.atk_cd = SHOT_CD;
            self.mana -= SHOT_COST;
            self.cast_anim = 0.18;
            self.shots.push(Shot {
                pos: [self.hero[0] + aim[0] * 34.0, self.hero[1] - 66.0 + aim[1] * 34.0],
                vel: [aim[0] * SHOT_SPEED, aim[1] * SHOT_SPEED],
                life: SHOT_LIFE,
            });
            self.shake = self.shake.max(1.2);
            self.sfx_events.push(SoundEvent::Shot);
        }

        // ---- spawn queue ----
        for i in 0..self.spawn.len() {
            self.spawn[i].2 -= STEP;
        }
        let ready: Vec<(EKind, [f32; 2])> = self
            .spawn
            .iter()
            .filter(|s| s.2 <= 0.0)
            .map(|s| (s.0, s.1))
            .collect();
        self.spawn.retain(|s| s.2 > 0.0);
        for (kind, pos) in ready {
            self.spawn_enemy(kind, pos);
        }

        // ---- enemy AI ----
        let mut hero_dmg = 0.0f32;
        let mut hero_hit = false;
        let wolf_t = self.tune.wolf.clone();
        let lunge_hold = wolf_t.lunge_hold;
        for i in 0..self.enemies.len() {
            let e = &mut self.enemies[i];
            if e.state == EState::Dead {
                e.dead_t += STEP;
                continue;
            }
            e.hit_t += STEP;
            let to_h = [self.hero[0] - e.pos[0], self.hero[1] - e.pos[1]];
            let dist = (to_h[0] * to_h[0] + to_h[1] * to_h[1]).sqrt().max(1e-4);
            let dir = [to_h[0] / dist, to_h[1] / dist];
            e.face = if dir[0] >= 0.0 { 1.0 } else { -1.0 };
            match e.state {
                EState::Approach => {
                    e.lunge_cd -= STEP;
                    let sp = match e.kind {
                        EKind::Wolf => 92.0,
                        EKind::Boss => 64.0,
                    };
                    let keep = match e.kind {
                        EKind::Wolf => 74.0,
                        EKind::Boss => 112.0,
                    };
                    if dist > keep {
                        e.pos[0] += dir[0] * sp * STEP;
                        e.pos[1] += dir[1] * sp * STEP;
                    } else if dist < keep * 0.7 {
                        e.pos[0] -= dir[0] * sp * 0.5 * STEP;
                        e.pos[1] -= dir[1] * sp * 0.5 * STEP;
                    }
                    let strike_range = match e.kind {
                        EKind::Wolf => 165.0,
                        EKind::Boss => 210.0,
                    };
                    if dist < strike_range && e.lunge_cd <= 0.0 {
                        e.state = EState::Windup;
                        e.st_t = match e.kind {
                            EKind::Wolf => 0.42,
                            EKind::Boss => 0.58,
                        };
                        e.lunge_dir = dir;
                        self.sfx_events.push(SoundEvent::Growl(e.kind == EKind::Boss));
                    }
                }
                EState::Windup => {
                    e.st_t -= STEP;
                    if e.st_t <= 0.0 {
                        e.state = EState::Lunge;
                        e.st_t = lunge_hold;
                        e.lunge_dir = dir; // slight tracking right before the strike
                        e.hit_done = false;
                    }
                }
                EState::Lunge => {
                    let sp = match e.kind {
                        EKind::Wolf => 390.0,
                        EKind::Boss => 330.0,
                    };
                    e.pos[0] += e.lunge_dir[0] * sp * STEP;
                    e.pos[1] += e.lunge_dir[1] * sp * STEP;
                    e.st_t -= STEP;
                    let hit_r = match e.kind {
                        EKind::Wolf => 34.0,
                        EKind::Boss => 56.0,
                    } + 26.0;
                    if !e.hit_done && dist < hit_r {
                        e.hit_done = true;
                        if self.dash_invuln <= 0.0 {
                            let base = match e.kind {
                                EKind::Wolf => 12.0,
                                EKind::Boss => 19.0,
                            };
                            if self.shield_on {
                                hero_dmg += base * 0.25;
                                self.shield_flash = 0.25;
                                self.mana = (self.mana - 6.0).max(0.0);
                                hero_hit = true;
                                self.sfx_events.push(SoundEvent::Block);
                            } else {
                                hero_dmg += base;
                                hero_hit = true;
                                self.sfx_events.push(SoundEvent::Hurt);
                            }
                        }
                    }
                    if e.st_t <= 0.0 {
                        e.state = EState::Recover;
                        e.st_t = 0.55;
                        e.lunge_cd = 1.15 + self.rng.next() * 0.8;
                    }
                }
                EState::Recover => {
                    e.st_t -= STEP;
                    if e.st_t <= 0.0 {
                        e.state = EState::Approach;
                    }
                }
                EState::Knock => {
                    e.st_t -= STEP;
                    e.pos[0] += e.vel[0] * STEP;
                    e.pos[1] += e.vel[1] * STEP;
                    e.vel[0] *= 0.86;
                    e.vel[1] *= 0.86;
                    if e.st_t <= 0.0 {
                        e.state = EState::Approach;
                    }
                }
                EState::Dead => {}
            }
            let (min_x, min_y) = match e.kind {
                EKind::Wolf => (70.0, 190.0),
                EKind::Boss => (96.0, 285.0),
            };
            e.pos[0] = e.pos[0].clamp(min_x, VW - min_x);
            e.pos[1] = e.pos[1].clamp(min_y, VH - 60.0);
        }
        // Separation between living enemies (deterministic pairwise pass).
        for i in 0..self.enemies.len() {
            if self.enemies[i].state == EState::Dead {
                continue;
            }
            for j in (i + 1)..self.enemies.len() {
                if self.enemies[j].state == EState::Dead {
                    continue;
                }
                let dx = self.enemies[j].pos[0] - self.enemies[i].pos[0];
                let dy = (self.enemies[j].pos[1] - self.enemies[i].pos[1]) * 1.6;
                let d = (dx * dx + dy * dy).sqrt().max(1e-3);
                if d < 64.0 {
                    let push = (64.0 - d) * 0.5;
                    let nx = dx / d;
                    let ny = dy / d / 1.6;
                    self.enemies[i].pos[0] -= nx * push * STEP * 8.0;
                    self.enemies[i].pos[1] -= ny * push * STEP * 8.0;
                    self.enemies[j].pos[0] += nx * push * STEP * 8.0;
                    self.enemies[j].pos[1] += ny * push * STEP * 8.0;
                }
            }
        }

        // ---- shots ----
        let mut kills_now = 0u32;
        let mut shots_keep: Vec<Shot> = Vec::with_capacity(self.shots.len());
        let mut hit_parts: Vec<([f32; 2], usize, [f32; 4], f32, f32)> = Vec::new();
        for mut s in self.shots.drain(..) {
            s.pos[0] += s.vel[0] * STEP;
            s.pos[1] += s.vel[1] * STEP;
            s.life -= STEP;
            if s.life <= 0.0 || s.pos[0] < -20.0 || s.pos[0] > VW + 20.0 || s.pos[1] < 0.0 || s.pos[1] > VH + 20.0 {
                continue;
            }
            let mut removed = false;
            for e in self.enemies.iter_mut() {
                if e.state == EState::Dead {
                    continue;
                }
                let r = match e.kind {
                    EKind::Wolf => 36.0,
                    EKind::Boss => 58.0,
                };
                let dx = e.pos[0] - s.pos[0];
                let dy = (e.pos[1] - 52.0) - s.pos[1];
                if dx * dx + dy * dy < r * r {
                    e.hp -= SHOT_DMG;
                    e.hit_t = 0.0;
                    hit_parts.push(([s.pos[0], s.pos[1]], SPARK, col(0.85, 0.95, 1.0, 0.95), 170.0, 24.0));
                    if e.hp <= 0.0 {
                        e.hp = 0.0;
                        e.state = EState::Dead;
                        e.dead_t = 0.0;
                        kills_now += 1;
                        self.sfx_events.push(SoundEvent::Death(e.kind == EKind::Boss));
                        if e.kind == EKind::Boss {
                            self.boss_alive = false;
                            self.shake = self.shake.max(9.0);
                            hit_parts.push(([e.pos[0], e.pos[1] - 60.0], BURST, col(1.0, 0.55, 0.4, 0.9), 320.0, 60.0));
                        } else {
                            self.shake = self.shake.max(3.0);
                        }
                    } else {
                        self.sfx_events.push(SoundEvent::Hit);
                    }
                    if e.hp > 0.0 && e.kind == EKind::Wolf && e.state != EState::Lunge && e.state != EState::Windup {
                        e.state = EState::Knock;
                        e.st_t = 0.16;
                        let l = (s.vel[0] * s.vel[0] + s.vel[1] * s.vel[1]).sqrt().max(1e-3);
                        e.vel = [s.vel[0] / l * 280.0, s.vel[1] / l * 200.0];
                    } else {
                        e.st_t += 0.04;
                    }
                    removed = true;
                    break;
                }
            }
            if !removed {
                shots_keep.push(s);
            }
        }
        self.shots = shots_keep;
        self.kills += kills_now;
        for (p, tile, c, sp, n) in hit_parts {
            self.burst(p, (n / 6.0).max(1.0) as usize, c, sp, tile);
        }

        // ---- hero damage application ----
        if hero_hit {
            self.hp = (self.hp - hero_dmg).max(0.0);
            self.hurt_anim = self.tune.hero.hold_hit;
            self.shake = self.shake.max(if self.shield_on { 4.0 } else { 8.0 });
            self.hit_flash = 0.6;
            self.burst(self.hero, 6, col(1.0, 0.45, 0.35, 0.8), 150.0, SPARK);
            if self.hp <= 0.0 {
                self.outcome = Outcome::Lose;
                self.outcome_t = 0.0;
                self.sfx_events.push(SoundEvent::Lose);
            }
        }

        // ---- wave progression / win ----
        if self.outcome == Outcome::Playing {
            if self.spawn.is_empty() && self.alive_enemies() == 0 {
                if self.wave == 1 {
                    self.start_wave(2);
                    self.sfx_events.push(SoundEvent::WaveStart);
                    self.burst(self.hero, 10, col(0.5, 0.8, 1.0, 0.8), 160.0, GLOW);
                } else {
                    self.outcome = Outcome::Win;
                    self.outcome_t = 0.0;
                    self.sfx_events.push(SoundEvent::Win);
                    self.burst(self.hero, 18, col(0.6, 0.9, 1.0, 0.9), 240.0, SPARK);
                }
            }
        }
        self.cam_step();
    }

    fn cam_step(&mut self) {
        // Hero-follow camera: 30% of the hero offset from the arena centre, smoothed.
        let target = [
            ((self.hero[0] - VW * 0.5) * 0.30).clamp(-70.0, 70.0),
            ((self.hero[1] - VH * 0.5) * 0.26).clamp(-36.0, 36.0),
        ];
        let k = (STEP * 6.0).min(1.0);
        self.cam[0] += (target[0] - self.cam[0]) * k;
        self.cam[1] += (target[1] - self.cam[1]) * k;
    }

    /// FNV-1a over the quantised simulation state (for replay equality checks).
    pub fn state_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |v: f32| {
            let q = (v * 1000.0).round() as i64 as u64;
            for b in q.to_le_bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(0x100_0000_01b3);
            }
        };
        mix(self.t);
        mix(self.hero[0]);
        mix(self.hero[1]);
        mix(self.hp);
        mix(self.mana);
        mix(self.wave as f32);
        mix(self.kills as f32);
        mix(self.outcome as u8 as f32);
        mix(self.enemies.len() as f32);
        for e in &self.enemies {
            mix(e.pos[0]);
            mix(e.pos[1]);
            mix(e.hp);
            mix(e.state as u8 as f32);
            mix(e.st_t);
            mix(e.dead_t);
        }
        mix(self.shots.len() as f32);
        for s in &self.shots {
            mix(s.pos[0]);
            mix(s.pos[1]);
            mix(s.life);
        }
        mix(self.parts.len() as f32);
        h
    }

    fn boss_ref(&self) -> Option<&Enemy> {
        self.enemies.iter().find(|e| e.kind == EKind::Boss && e.state != EState::Dead)
    }

    fn nearest_enemy(&self) -> Option<&Enemy> {
        self.enemies
            .iter()
            .filter(|e| e.state != EState::Dead)
            .min_by(|a, b| {
                let da = (a.pos[0] - self.hero[0]).powi(2) + (a.pos[1] - self.hero[1]).powi(2);
                let db = (b.pos[0] - self.hero[0]).powi(2) + (b.pos[1] - self.hero[1]).powi(2);
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            })
    }
}

// ------------------------------------------------------------------ deterministic bot (autotest)
fn bot_pad(g: &Game) -> Pad {
    let mut pad = Pad { attack: true, ..Default::default() };
    if g.outcome != Outcome::Playing {
        // The bot never restarts: the autotest loop ends after the outcome settles.
        pad.attack = false;
        return pad;
    }
    if let Some(e) = g.nearest_enemy() {
        let dx = e.pos[0] - g.hero[0];
        let dy = (e.pos[1] - 40.0) - g.hero[1];
        let dist = (dx * dx + dy * dy).sqrt().max(1e-3);
        pad.aim = [dx / dist, dy / dist];
        if dist > 300.0 {
            pad.mv = [dx / dist, dy / dist * 0.6];
        } else if dist < 190.0 {
            pad.mv = [-dx / dist, -dy / dist * 0.6];
        } else {
            // strafe around the target
            let side = if (g.t * 0.8).sin() >= 0.0 { 1.0 } else { -1.0 };
            pad.mv = [-dy / dist * side, dx / dist * side * 0.5];
        }
        let danger = g
            .enemies
            .iter()
            .any(|x| matches!(x.state, EState::Windup | EState::Lunge) && {
                let ddx = x.pos[0] - g.hero[0];
                let ddy = x.pos[1] - g.hero[1];
                ddx * ddx + ddy * ddy < 150.0 * 150.0
            });
        pad.shield = danger && g.mana > 22.0;
        pad.dash = danger && g.dash_cd <= 0.0 && g.mana >= 24.0 && g.hp < 80.0;
    }
    if g.mana < 8.0 {
        pad.attack = false;
    }
    pad
}

/// Headless deterministic autotest: bot plays the episode, inputs are recorded and
/// replayed on a fresh `Game`, state hashes must match frame-by-frame.
pub fn run_autotest(args: &[String]) -> Result<(), String> {
    let max_frames = args
        .iter()
        .position(|a| a == "--frames")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(4200);
    let shots_dir = std::env::var("HELLO_NIGHTWATCH_SHOTS").ok();
    let ppm_out = std::env::var("HELLO_NIGHTWATCH_AUTOTEST_PPM").ok();

    let manifest = kengai_assets2d::manifest::parse_manifest(ANIM_MANIFEST).expect("anim_manifest.json");
    let lib = kengai_assets2d::anim::Library::from_manifest(&manifest);
    let tune = build_tune(&lib);
    let seed = 0xD0_2042u32;
    let mut g = Game::new(seed, &tune);
    let mut pads: Vec<Pad> = Vec::new();
    let mut hashes: Vec<(u64, u64)> = Vec::new(); // (frame, hash)
    let need_shots = shots_dir.is_some() || ppm_out.is_some();
    let mut r_assets = if need_shots { Some(load_renderer()) } else { None };
    let mut saved: Vec<&str> = Vec::new();
    let shot_names = ["shot_auto_0_start", "shot_auto_1_combat", "shot_auto_2_boss", "shot_auto_3_outcome"];
    let mut shot_done = [false; 4];

    while g.steps < max_frames {
        let pad = bot_pad(&g);
        pads.push(pad);
        g.step(pad);
        if g.steps % 60 == 0 || g.outcome != Outcome::Playing {
            hashes.push((g.steps, g.state_hash()));
        }
        if let Some((r, assets)) = r_assets.as_mut() {
            let want: Option<usize> = if g.steps == 45 {
                Some(0)
            } else if g.steps == 240 {
                Some(1)
            } else if g.boss_alive && g.steps > 60 && !shot_done[2] && g.wave == 2 {
                Some(2)
            } else if g.outcome == Outcome::Win && g.outcome_t >= 0.5 {
                Some(3)
            } else {
                None
            };
            if let Some(k) = want {
                if !shot_done[k] {
                    shot_done[k] = true;
                    if let Some(dir) = &shots_dir {
                        let px = render_game(r, assets, &g)?;
                        write_ppm(&format!("{dir}/{}.ppm", shot_names[k]), &px, 1280, 720)?;
                        saved.push(shot_names[k]);
                    }
                }
            }
        }
        if g.outcome != Outcome::Playing && g.outcome_t >= 1.0 {
            break;
        }
    }

    // Deterministic replay on a fresh game.
    let mut g2 = Game::new(seed, &tune);
    let mut ok = true;
    for (i, pad) in pads.iter().enumerate() {
        g2.step(*pad);
        let frame = (i + 1) as u64;
        if let Some((hf, h)) = hashes.iter().find(|(hf, _)| *hf == frame) {
            if g2.state_hash() != *h {
                ok = false;
                eprintln!("[hello_nightwatch] replay mismatch at frame {frame}");
                break;
            }
        }
    }
    let final_hash = g.state_hash();
    if g2.state_hash() != final_hash {
        ok = false;
    }
    // Lose-condition check: an idle player must be defeated by the pack.
    let mut idle = Game::new(seed, &tune);
    for _ in 0..60 * 60 {
        idle.step(Pad::default());
        if idle.outcome != Outcome::Playing && idle.outcome_t >= 0.5 {
            break;
        }
    }
    let idle_lose = idle.outcome == Outcome::Lose;
    println!(
        "[hello_nightwatch] autotest lose-check: outcome={} frames={} ok={}",
        match idle.outcome { Outcome::Win => "win", Outcome::Lose => "lose", Outcome::Playing => "timeout" },
        idle.steps,
        idle_lose
    );
    if !idle_lose {
        ok = false;
    }
    let outcome = match g.outcome {
        Outcome::Win => "win",
        Outcome::Lose => "lose",
        Outcome::Playing => "timeout",
    };
    let alive = g.alive_enemies();
    println!(
        "[hello_nightwatch] autotest: outcome={outcome} frames={} time={:.2}s wave={} kills={} alive={} hp={:.0}% mana={:.0}% hash={:016x}",
        g.steps, g.t, g.wave, g.kills, alive, g.hp, g.mana, final_hash
    );
    println!(
        "[hello_nightwatch] autotest replay: frames={} hash_match={} events={} shots_rendered={}",
        pads.len(),
        ok,
        hashes.len(),
        saved.len()
    );
    if let (Some((r, assets)), Some(p)) = (r_assets.as_mut(), &ppm_out) {
        let px = render_game(r, assets, &g)?;
        write_ppm(p, &px, 1280, 720)?;
        println!("[hello_nightwatch] autotest final frame -> {p}");
    }
    if !ok {
        return Err("deterministic replay mismatch".to_string());
    }
    if g.outcome == Outcome::Playing {
        return Err("bot did not finish the episode".to_string());
    }
    Ok(())
}

// ------------------------------------------------------------------ renderer
#[allow(clippy::too_many_arguments)]
fn wfx(draw: &mut DrawList, tex: u32, atlas: &Atlas, tile: usize, dst: Rect, color: [f32; 4], z: f32) {
    draw.push_atlas_tile(tex, atlas, tile, dst, color, [1.0, 1.0], z);
}

#[allow(clippy::too_many_arguments)]
fn wfxa(draw: &mut DrawList, tex: u32, atlas: &Atlas, tile: usize, dst: Rect, color: [f32; 4], rot: f32, z: f32) {
    draw.push_atlas_tile_ex(tex, atlas, tile, dst, color, [1.0, 1.0], z, rot, true);
}

/// World-space solid quad (white 4x4 texture, camera-aware).
fn wsolid(draw: &mut DrawList, tex: u32, dst: Rect, color: [f32; 4], z: f32) {
    draw.push_raw(tex, [0.0, 0.0, 1.0, 1.0], dst, color, [1.0, 1.0], z);
}

fn render_game(r: &mut Renderer2D, assets: &Assets, g: &Game) -> Result<Vec<u32>, String> {
    let mut draw = DrawList::new();
    let t = g.t;
    let atlas = &assets.atlas;
    let fx_tex = assets.fx_tex;
    let shx = if g.shake > 0.05 { (t * 73.0).sin() * g.shake } else { 0.0 };
    let shy = if g.shake > 0.05 { (t * 61.0).cos() * g.shake * 0.8 } else { 0.0 };
    let ox = shx - g.cam[0] - VW * 0.5;
    let oy = shy - g.cam[1] - VH * 0.5;
    let wrect = |x: f32, y: f32, w: f32, h: f32| Rect::new(x + ox, y + oy, w, h);
    let hrect = |x: f32, y: f32, w: f32, h: f32| Rect::new(x - VW * 0.5, y - VH * 0.5, w, h);
    let par = [0.0, 0.0];

    // World plate + live accents on baked lights.
    draw.push_texture(assets.street, wrect(-40.0, -24.0, 1360.0, 768.0), [1.0; 4], [1.0, 1.0], 0.0);
    let flick = |a: f32, b: f32| a + b * (t * 9.0 + a * 40.0).sin();
    wfxa(&mut draw, fx_tex, atlas, GLOW, wrect(505.0 - 52.0, 236.0 - 44.0, 104.0, 88.0), col(1.0, 0.42, 0.58, flick(0.20, 0.04)), 0.0, 1.0);
    wfxa(&mut draw, fx_tex, atlas, GLOW, wrect(866.0 - 46.0, 424.0 - 40.0, 92.0, 80.0), col(1.0, 0.42, 0.58, flick(0.18, 0.04)), 0.0, 1.0);
    wfxa(&mut draw, fx_tex, atlas, GLOW, wrect(70.0 - 76.0, 352.0 - 62.0, 152.0, 124.0), col(1.0, 0.70, 0.40, 0.11), 0.0, 1.0);
    wfxa(&mut draw, fx_tex, atlas, GLOW, wrect(288.0 - 66.0, 455.0 - 54.0, 132.0, 108.0), col(1.0, 0.70, 0.40, 0.11), 0.0, 1.0);
    wfxa(&mut draw, fx_tex, atlas, GLOW, wrect(738.0 - 62.0, 548.0 - 50.0, 124.0, 100.0), col(1.0, 0.70, 0.40, 0.11), 0.0, 1.0);
    // puddle ripples
    for (pi, (px, py)) in [(300.0f32, 505.0f32), (660.0, 575.0), (880.0, 320.0)].iter().enumerate() {
        let cyc = 0.9 + pi as f32 * 0.17;
        let ph = (t / cyc + pi as f32 * 0.37).fract();
        let rr = 14.0 + 46.0 * ph;
        let a = (1.0 - ph) * 0.30;
        wfxa(&mut draw, fx_tex, atlas, SPLASH, wrect(px - rr, py - rr * 0.34, rr * 2.0, rr * 0.68), col(0.45, 0.62, 0.85, a), 0.0, 3.0);
    }
    // rain splashes around the arena (cheap: 16 deterministic streaks/rings)
    for i in 0..18u32 {
        let ph = (t * (1.1 + hash(i, 3) * 0.8) + hash(i, 7)).fract();
        let rx = hash(i, 11) * VW;
        let ry = 160.0 + hash(i, 13) * 520.0;
        let rr = 6.0 + 18.0 * ph;
        wfxa(&mut draw, fx_tex, atlas, SPLASH, wrect(rx - rr, ry - rr * 0.36, rr * 2.0, rr * 0.72), col(0.50, 0.66, 0.88, (1.0 - ph) * 0.35), 0.0, 4.0);
    }

    // ---- enemies ----
    let wt = &g.tune.wolf;
    let wolf_clip = assets.anim.clip("werewolf", "walk");
    for e in &g.enemies {
        let (gx, gy) = (e.pos[0], e.pos[1]);
        let boss = e.kind == EKind::Boss;
        let tex_px = if boss { BOSS_PX } else { GHOUL_PX };
        let (tex_id, sz) = if boss {
            (assets.boss, assets.boss_sz)
        } else {
            let cell = match e.state {
                EState::Dead => 5,
                EState::Lunge => 3,
                EState::Windup => 4,
                _ => {
                    if let Some(clip) = wolf_clip {
                        let mut an = Animator::new("werewolf");
                        an.play("walk");
                        an.tick(t + e.seed, clip);
                        if an.frame(clip) == 0 { 0 } else { 1 }
                    } else {
                        0
                    }
                }
            };
            (assets.ghoul[cell], assets.ghoul_sz[cell])
        };
        let k = tex_px / sz[1].max(1.0);
        let px_m = tex_px / if boss { g.tune.boss.height_m } else { wt.height_m };
        let walk_bob = if matches!(e.state, EState::Approach) {
            (std::f32::consts::TAU * if boss { 4.5 } else { wt.bob_hz } * t + e.seed).sin().abs() * (wt.bob_m * px_m * if boss { 1.3 } else { 1.0 })
        } else {
            0.0
        };
        let mut sx = 1.0f32;
        let mut sy = 1.0f32;
        let mut rot = 0.0f32;
        let mut sink = 0.0f32;
        // windup: small crouch pulse
        if e.state == EState::Windup {
            let u = 1.0 - (e.st_t / if boss { 0.58 } else { 0.42 }).clamp(0.0, 1.0);
            sx *= 1.0 - 0.07 * u;
            sy *= 1.0 + 0.05 * u;
        }
        if e.state == EState::Lunge {
            let kk = (e.st_t / wt.lunge_hold).clamp(0.0, 1.0);
            let [px0, py0, target] = wt.lunge_pulse;
            sx *= target + (px0 - target) * kk;
            sy *= target + (py0 - target) * kk;
        }
        if e.hit_t < wt.hit_decay && e.state != EState::Dead {
            let p = 1.0 + wt.hit_gain * (1.0 - e.hit_t / wt.hit_decay);
            sx *= p;
            sy *= p;
        }
        let mut alpha = 1.0f32;
        if e.state == EState::Dead {
            let d = (e.dead_t / wt.rotate_s).clamp(0.0, 1.0);
            let s = d * d * (3.0 - 2.0 * d);
            sx *= 1.0 + (wt.squash[0] - 1.0) * s;
            sy *= 1.0 + (wt.squash[1] - 1.0) * s;
            sink = wt.sink_m.abs() * px_m * s;
            rot = wt.rotate_rad * s;
            alpha = (1.0 - ((e.dead_t - 0.8) / 0.5).clamp(0.0, 1.0) * 0.6).max(0.3);
        }
        let w = sz[0] * k * sx;
        let h = sz[1] * k * sy;
        let dst = wrect(gx - w * 0.5, gy - h * 0.95 - walk_bob + sink, w, h);
        let z = 12.0 + gy * 0.001;
        if e.state != EState::Dead {
            wfx(&mut draw, fx_tex, atlas, GLOW, wrect(gx - w * 0.34, gy - 10.0, w * 0.68, 24.0), col(0.02, 0.02, 0.03, 0.55), z - 0.002);
        } else {
            wfx(&mut draw, fx_tex, atlas, GLOW, wrect(gx - 54.0, gy - 24.0, 108.0, 38.0), col(0.10, 0.015, 0.02, 0.6 * alpha), z - 0.002);
        }
        draw.push_texture_ex(tex_id, dst, col(1.0, 1.0, 1.0, alpha), [1.0, 1.0], z, rot, false);
        // hit flash
        if e.hit_t < 0.14 && e.state != EState::Dead {
            let f = 1.0 - e.hit_t / 0.14;
            draw.push_texture_ex(tex_id, dst, col(1.0, 0.72, 0.62, 0.55 * f), [1.0, 1.0], z + 0.0003, rot, true);
        }
        // telegraph glow on windup / lunge
        if e.state == EState::Windup || e.state == EState::Lunge {
            let pulse = if e.state == EState::Windup {
                0.25 + 0.45 * (1.0 - (e.st_t / if boss { 0.58 } else { 0.42 }).clamp(0.0, 1.0))
            } else {
                0.55
            };
            let r = w * 0.42;
            wfxa(&mut draw, fx_tex, atlas, GLOW, wrect(gx - r, gy - h * 0.62 - r * 0.7, r * 2.0, r * 1.4), col(1.0, 0.22, 0.10, pulse), 0.0, z + 0.001);
        }
        // eyes halo
        if e.state != EState::Dead {
            let eg = 0.14 + 0.05 * (t * 9.0 + e.seed).sin();
            let r = w * 0.26;
            let hx = gx + e.face * w * 0.04;
            let hy = gy - h * 0.80;
            wfxa(&mut draw, fx_tex, atlas, GLOW, wrect(hx - r, hy - r * 0.7, r * 2.0, r * 1.4), col(1.0, 0.14, 0.07, eg), 0.0, z + 0.0004);
        }
        // mini health bar for wolves
        if !boss && e.state != EState::Dead {
            let top = gy - h * 0.95 - 20.0;
            let frac = (e.hp / e.max_hp).clamp(0.0, 1.0);
            wsolid(&mut draw, assets.solid, wrect(gx - 25.0, top, 50.0, 6.0), col(0.04, 0.05, 0.06, 0.82), 24.0);
            wsolid(&mut draw, assets.solid, wrect(gx - 24.0, top + 1.0, 48.0 * frac, 4.0), col(0.86, 0.14, 0.10, 0.95), 24.2);
        }
    }

    // ---- hero ----
    let hx = g.hero[0];
    let hy = g.hero[1];
    let hero_cell = if g.hp <= 0.0 || g.hurt_anim > 0.0 {
        3usize
    } else if g.shield_on {
        4
    } else if g.cast_anim > 0.0 {
        1
    } else {
        0
    };
    let ht = &g.tune.hero;
    let hsz = assets.hero_sz[hero_cell];
    let hk = HERO_PX / hsz[1].max(1.0);
    let hbob = if hero_cell == 0 { (std::f32::consts::TAU * ht.bob_hz * t).sin() * (ht.bob_m * HERO_PX / ht.height_m) } else { 0.0 };
    let hw = hsz[0] * hk;
    let hh = hsz[1] * hk;
    let hdst = wrect(hx - hw * 0.5, hy - hh * 0.96 - hbob, hw, hh);
    let hz = 12.0 + hy * 0.001 + 0.0006;
    let refl = if g.shield_on { 0.34 } else { 0.16 + 0.04 * (t * 5.0).sin() };
    wfxa(&mut draw, fx_tex, atlas, GLOW, wrect(hx - 52.0, hy - 22.0, 104.0, 178.0), col(0.22, 0.46, 0.95, refl), 0.0, 4.0);
    wfxa(&mut draw, fx_tex, atlas, GLOW, wrect(hx - 200.0, hy - 70.0, 400.0, 180.0), col(0.20, 0.44, 0.92, 0.20 + 0.06 * (t * 6.3).sin()), 0.0, 4.5);
    draw.push_texture_ex(assets.hero[hero_cell], hdst, col(1.0, 1.0, 1.0, 1.0), [1.0, 1.0], hz, 0.0, false);
    if g.hurt_anim > 0.0 && g.hp > 0.0 {
        let f = (g.hurt_anim / ht.hold_hit).clamp(0.0, 1.0);
        draw.push_texture_ex(assets.hero[hero_cell], hdst, col(1.0, 0.45, 0.35, 0.55 * f), [1.0, 1.0], hz + 0.0003, 0.0, true);
    }
    // aura ring / shield dome
    let pulse = 1.0 + 0.035 * (t * 6.8).sin();
    let ring_w = if g.shield_on { 290.0 } else { 228.0 } * pulse;
    let ring_h = ring_w * 0.475;
    let ra = if g.hp <= 0.0 {
        0.18
    } else if g.shield_on {
        0.88 + 0.08 * (t * 9.0).sin()
    } else {
        0.56 + 0.08 * (t * 6.8).sin()
    };
    wfxa(&mut draw, fx_tex, atlas, AURA, wrect(hx - ring_w * 0.5, hy - 2.0 - ring_h * 0.64, ring_w, ring_h), col(0.72, 0.86, 1.0, ra), 0.0, 25.0);
    if g.shield_flash > 0.0 {
        let fr = 180.0 * (1.0 + (1.0 - g.shield_flash / 0.25));
        wfxa(&mut draw, fx_tex, atlas, AURA, wrect(hx - fr, hy - 40.0 - fr * 0.7, fr * 2.0, fr * 1.4), col(0.65, 0.85, 1.0, 0.55 * (g.shield_flash / 0.25)), 0.0, 25.2);
    }
    let bolts = if g.shield_on { 5 } else if g.hp > 0.0 { 2 } else { 0 };
    for i in 0..bolts {
        let f = (t * 24.0) as u32 + i as u32 * 13;
        if hash(f, i as u32 + 7) > 0.42 {
            continue;
        }
        let side = if (i + f as usize) % 2 == 0 { -1.0 } else { 1.0 };
        let bx = hx + side * (48.0 + 46.0 * hash(f, 3 + i as u32));
        let by = hy - 66.0 - 110.0 * hash(f, 11 + i as u32);
        let bh = if g.shield_on { 130.0 } else { 86.0 };
        let a = 0.30 + 0.50 * hash(f, 19 + i as u32);
        let rot = (hash(f, 29 + i as u32) - 0.5) * 1.4 + side * 0.22;
        wfxa(&mut draw, fx_tex, atlas, BOLT, wrect(bx - bh * 0.24, by - bh * 0.5, bh * 0.48, bh), col(0.62, 0.82, 1.0, a * ra), rot, 25.5 + i as f32 * 0.01);
    }

    // ---- shots ----
    for s in &g.shots {
        let ang = s.vel[1].atan2(s.vel[0]);
        wfxa(&mut draw, fx_tex, atlas, BOLT, wrect(s.pos[0] - 34.0, s.pos[1] - 12.0, 68.0, 24.0), col(0.55, 0.85, 1.0, 0.95), ang, 26.0);
        wfxa(&mut draw, fx_tex, atlas, GLOW, wrect(s.pos[0] - 16.0, s.pos[1] - 16.0, 32.0, 32.0), col(0.80, 0.95, 1.0, 0.85), 0.0, 26.1);
    }
    // ---- particles ----
    for (i, p) in g.parts.iter().enumerate() {
        let a = (p.life / p.max_life).clamp(0.0, 1.0);
        let c = col(p.color[0], p.color[1], p.color[2], p.color[3] * a);
        wfxa(&mut draw, fx_tex, atlas, p.tile, wrect(p.pos[0] - p.size, p.pos[1] - p.size, p.size * 2.0, p.size * 2.0), c, (i as f32 * 1.7 + t * 3.0) * 0.4, 28.0 + i as f32 * 0.001);
    }

    // ---- HUD ----
    let hp_frac = (g.hp / 100.0).clamp(0.0, 1.0);
    let mp_frac = (g.mana / 100.0).clamp(0.0, 1.0);
    for (cx, frac, u0, u1, z) in [(342.0f32, hp_frac, 0.0f32, 0.5f32, 100.0f32), (926.0, mp_frac, 0.5, 1.0, 100.05)] {
        let rr = 59.0;
        let hh = 2.0 * rr * frac;
        if hh > 0.5 {
            draw.push_raw(assets.hud_fill, [u0, 1.0 - frac, u1, 1.0], hrect(cx - rr, 664.0 + rr - hh, 2.0 * rr, hh), [1.0; 4], par, z);
        }
    }
    if hp_frac < 0.5 && g.hp > 0.0 {
        let a = 0.18 + 0.12 * (t * 7.0).sin();
        draw.push_atlas_tile(fx_tex, atlas, GLOW, hrect(342.0 - 64.0, 664.0 - 64.0, 128.0, 128.0), col(1.0, 0.25, 0.18, a), [0.0, 0.0], 100.2);
    }
    draw.push_texture(assets.hud, hrect(0.0, 0.0, VW, VH), [1.0; 4], par, 101.0);
    if g.shield_on {
        let a = 0.35 + 0.15 * (t * 8.0).sin();
        draw.push_atlas_tile(fx_tex, atlas, GLOW, hrect(926.0 - 78.0, 664.0 - 78.0, 156.0, 156.0), col(0.55, 0.85, 1.0, a), [0.0, 0.0], 100.6);
    }
    // boss bar
    if let Some(b) = g.boss_ref() {
        let bx0 = 640.0 - 170.0;
        let by0 = 28.0;
        let frac = (b.hp / b.max_hp).clamp(0.0, 1.0);
        draw.push_raw(assets.solid, [0.0, 0.0, 1.0, 1.0], hrect(bx0 - 2.0, by0 - 2.0, 344.0, 20.0), col(0.56, 0.44, 0.26, 0.85), par, 101.1);
        draw.push_raw(assets.solid, [0.0, 0.0, 1.0, 1.0], hrect(bx0, by0, 340.0, 16.0), col(0.05, 0.05, 0.06, 0.88), par, 101.2);
        draw.push_raw(assets.solid, [0.0, 0.0, 1.0, 1.0], hrect(bx0 + 2.0, by0 + 2.0, 336.0 * frac, 12.0), col(0.80, 0.12, 0.10, 0.96), par, 101.3);
        draw.push_raw(assets.solid, [0.0, 0.0, 1.0, 1.0], hrect(bx0 + 2.0, by0 + 2.0, 336.0 * frac, 2.0), col(1.0, 0.55, 0.45, 0.45), par, 101.35);
        text_centered(&mut draw, assets.solid, "ALPHA WEREWOLF", 640.0, 2.0, 3.0, col(1.0, 0.86, 0.62, 1.0), 101.4);
    }
    // text HUD
    let ink = col(0.82, 0.93, 1.0, 0.95);
    text(&mut draw, assets.solid, &format!("WAVE {}/2", g.wave.max(1)), 24.0, 140.0, 2.4, ink, 101.5);
    text(&mut draw, assets.solid, &format!("KILLS {}/8  HP {:.0}  MANA {:.0}", g.kills, g.hp, g.mana), 24.0, 157.0, 1.9, col(0.62, 0.78, 0.95, 0.92), 101.5);
    let hint = "WASD MOVE  MOUSE AIM  LMB/F FIRE  SPACE SHIELD  SHIFT DASH  R RESTART";
    text_centered(&mut draw, assets.solid, hint, 640.0, 56.0, 2.0, col(0.55, 0.72, 0.9, 0.75), 101.5);
    // outcome overlay
    if g.outcome != Outcome::Playing {
        let a = (g.outcome_t * 2.5).clamp(0.0, 1.0);
        draw.push_raw(assets.solid, [0.0, 0.0, 1.0, 1.0], hrect(0.0, 0.0, VW, VH), col(0.01, 0.02, 0.04, 0.55 * a), par, 102.0);
        match g.outcome {
            Outcome::Win => {
                text_centered(&mut draw, assets.solid, "VICTORY", 640.0, 290.0, 9.0, col(0.72, 0.95, 1.0, a), 102.5);
                text_centered(&mut draw, assets.solid, "ALL WEREWOLVES DOWN", 640.0, 360.0, 3.0, col(0.86, 0.95, 1.0, a), 102.5);
            }
            Outcome::Lose => {
                text_centered(&mut draw, assets.solid, "DEFEATED", 640.0, 290.0, 9.0, col(1.0, 0.38, 0.30, a), 102.5);
                text_centered(&mut draw, assets.solid, "THE NIGHT PATROL GOES ON", 640.0, 360.0, 3.0, col(1.0, 0.72, 0.66, a), 102.5);
            }
            Outcome::Playing => {}
        }
        text_centered(&mut draw, assets.solid, "PRESS R TO RESTART", 640.0, 410.0, 3.0, col(0.95, 0.85, 0.55, a), 102.5);
    }
    if g.paused_ui {
        draw.push_raw(assets.solid, [0.0, 0.0, 1.0, 1.0], hrect(0.0, 0.0, VW, VH), col(0.01, 0.02, 0.04, 0.45), par, 103.0);
        text_centered(&mut draw, assets.solid, "PAUSED", 640.0, 320.0, 7.0, col(0.82, 0.93, 1.0, 0.95), 103.5);
        text_centered(&mut draw, assets.solid, "PRESS P TO RESUME", 640.0, 380.0, 2.6, col(0.62, 0.78, 0.95, 0.9), 103.5);
    }
    // damage flash
    if g.hit_flash > 0.0 {
        draw.push_raw(assets.solid, [0.0, 0.0, 1.0, 1.0], hrect(-30.0, -30.0, VW + 60.0, VH + 60.0), col(1.0, 0.2, 0.12, 0.20 * g.hit_flash), par, 102.8);
    }

    let cfg = Config2D {
        virtual_size: [1280, 720],
        output_size: [1280, 720],
        filter: FilterMode::Linear,
        integer_scale: true,
        clear: [0.02, 0.03, 0.05, 1.0],
        post: renderer_2d::PostSettings { enabled: true, threshold: 0.68, intensity: 0.95, exposure: 1.12 },
    };
    let cam = Camera2D::new(g.cam, 1.0);
    let px = r.render(&draw, &cam, &cfg)?;
    Ok(px.to_vec())
}

// ------------------------------------------------------------------ windowed play
struct PlayApp {
    r: Renderer2D,
    assets: Assets,
    game: Game,
    acc: f32,
    view: [f32; 2],
    frames: u64,
    audio: Option<LiveAudio>,
    outcome_state: u8,
}

impl PlayApp {
    fn live_pad(&self, input: &kengai_shell::InputState) -> Pad {
        use kengai_shell::Key;
        let mut pad = Pad::default();
        if input.is_held(Key::A) || input.is_held(Key::Left) {
            pad.mv[0] -= 1.0;
        }
        if input.is_held(Key::D) || input.is_held(Key::Right) {
            pad.mv[0] += 1.0;
        }
        if input.is_held(Key::W) || input.is_held(Key::Up) {
            pad.mv[1] -= 1.0;
        }
        if input.is_held(Key::S) || input.is_held(Key::Down) {
            pad.mv[1] += 1.0;
        }
        // Mouse position (window physical px) -> 1280x720 frame space -> hero-relative aim.
        let sx = input.mouse[0] / self.view[0].max(1.0) * VW;
        let sy = input.mouse[1] / self.view[1].max(1.0) * VH;
        let hx = self.game.hero[0] - self.game.cam[0];
        let hy = self.game.hero[1] - 70.0 - self.game.cam[1];
        pad.aim = [sx - hx, sy - hy];
        pad.attack = input.mouse_left || input.is_held(Key::F) || input.is_held(Key::Enter);
        pad.shield = input.is_held(Key::Space) || input.is_held(Key::Ctrl);
        pad.dash = input.was_pressed(Key::Shift) || input.was_pressed(Key::E);
        pad.restart = input.was_pressed(Key::R);
        pad
    }
}

fn apply_sound_events(game: &mut Game, audio: &mut Option<LiveAudio>, outcome_state: &mut u8) {
    let oc = match game.outcome {
        Outcome::Playing => 0u8,
        Outcome::Win => 1,
        Outcome::Lose => 2,
    };
    if oc != *outcome_state {
        if oc != 0 {
            if let Some(a) = audio.as_mut() {
                a.set_outcome(oc == 1);
            }
        } else if let Some(a) = audio.as_mut() {
            a.start_ambient();
        }
        *outcome_state = oc;
    }
    let Some(a) = audio.as_mut() else {
        game.sfx_events.clear();
        return;
    };
    let events: Vec<SoundEvent> = game.sfx_events.drain(..).collect();
    for ev in events {
        match ev {
            SoundEvent::Shot => a.shot(0.0),
            SoundEvent::Hit => a.hit(0.0),
            SoundEvent::Block => a.block(0.0),
            SoundEvent::Dash => a.dash(0.0),
            SoundEvent::Hurt => a.hurt(0.0),
            SoundEvent::Growl(boss) => a.growl(0.0, boss),
            SoundEvent::Death(boss) => a.death(0.0, boss),
            SoundEvent::WaveStart => a.wave_start(),
            // Win/Lose also flip outcome_state -> music crossfade + sting above.
            SoundEvent::Win | SoundEvent::Lose => {}
        }
    }
}

impl kengai_shell::FrameSource for PlayApp {
    fn update(&mut self, dt: f32, input: &mut kengai_shell::InputState) -> Option<Vec<u32>> {
        // P toggles pause (simulation frozen + mixer paused).
        if input.was_pressed(kengai_shell::Key::P) {
            let p = !self.game.paused_ui;
            self.game.paused_ui = p;
            if let Some(a) = self.audio.as_mut() {
                a.set_paused(p);
            }
        }
        let pad = if self.game.paused_ui { Pad::default() } else { self.live_pad(input) };
        // Restart / dash edges apply once on the next fixed step.
        if !self.game.paused_ui {
            self.acc += dt.min(0.1);
            let mut first = true;
            while self.acc >= STEP {
                let mut p = pad;
                if !first {
                    p.dash = false;
                    p.restart = false;
                }
                self.game.step(p);
                first = false;
                self.acc -= STEP;
                apply_sound_events(&mut self.game, &mut self.audio, &mut self.outcome_state);
                if self.acc < STEP {
                    break;
                }
            }
        }
        if self.acc < 0.0 {
            self.acc = 0.0;
        }
        self.frames += 1;
        match render_game(&mut self.r, &self.assets, &self.game) {
            Ok(px) => Some(px),
            Err(e) => {
                eprintln!("[hello_nightwatch] play render error: {e}");
                None
            }
        }
    }

    fn on_resize(&mut self, width: u32, height: u32) {
        self.view = [width.max(1) as f32, height.max(1) as f32];
    }

    fn shutdown(&mut self) {
        if let Some(a) = self.audio.as_mut() {
            a.shutdown();
        }
        let outcome = match self.game.outcome {
            Outcome::Win => "win",
            Outcome::Lose => "lose",
            Outcome::Playing => "playing",
        };
        println!(
            "[hello_nightwatch] play closed: {} window frames, sim {:.1}s, wave {}, kills {}/7, hp {:.0}%, outcome {}",
            self.frames, self.game.t, self.game.wave, self.game.kills, self.game.hp, outcome
        );
    }
}

/// Windowed interactive episode (`--play`): `kengai_shell` + real game state.
pub fn run_play() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let max_frames = args
        .iter()
        .position(|a| a == "--frames")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse::<u64>().ok());
    let (r, assets) = load_renderer();
    let game = Game::new(0xD0_2042, &assets.tune);
    let audio = LiveAudio::start();
    if let Some(a) = audio.as_ref() {
        println!(
            "[hello_nightwatch] live audio: backend={} rain_loop={:.1}s pad_loop={:.1}s clips=15 output_running={}",
            kengai_audio::backend_name(),
            a.rain.duration(),
            a.pad.duration(),
            a.output_running()
        );
    }
    let app = PlayApp { r, assets, game, acc: 0.0, view: [1280.0, 720.0], frames: 0, audio, outcome_state: 0 };
    let cfg = kengai_shell::ShellConfig {
        title: "Hello Nightwatch — interactive · WASD move · mouse aim · LMB/F fire · Space shield · Shift dash · P pause · R restart · F11 fullscreen · Esc exit".to_string(),
        max_frames,
        ..Default::default()
    };
    kengai_shell::run(cfg, Box::new(app))
}
