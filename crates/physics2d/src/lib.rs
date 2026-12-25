//! KengaAI Physics 2D: deterministic AABB platformer physics.
//!
//! Coordinates: **X to the right, Y up** (gravity is negative). Everything is
//! plain `f32` math with no external dependencies and no global state, so a
//! simulation is fully deterministic: the same world, body and input sequence
//! always produce the same positions bit for bit.
//!
//! Core pieces:
//! - [`Vec2`], [`Aabb`] and [`sweep_aabb`] — swept AABB collision (Minkowski
//!   expansion + slab ray test) that never tunnels through thin walls;
//! - [`World2D`] with [`Collider2D`]s of three kinds: [`ColliderKind::Solid`],
//!   [`ColliderKind::OneWay`] (pass from below, land from above) and
//!   [`ColliderKind::Trigger`]; colliders may carry a `velocity` and become
//!   moving platforms that carry the rider;
//! - [`Body2D`], [`ControllerState`], [`Controller2D`] and [`MoveInput`] —
//!   a platformer controller with horizontal acceleration/friction, jump with
//!   variable height, coyote time, jump buffering and drop-through;
//! - trigger enter/exit events drained from [`World2D::events`].

/// 2D vector (X right, Y up).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Vec2 = Vec2 { x: 0.0, y: 0.0 };

    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    #[inline]
    pub const fn splat(v: f32) -> Self {
        Self { x: v, y: v }
    }

    #[inline]
    pub fn dot(self, o: Vec2) -> f32 {
        self.x * o.x + self.y * o.y
    }

    #[inline]
    pub fn length_sq(self) -> f32 {
        self.dot(self)
    }

    #[inline]
    pub fn length(self) -> f32 {
        self.length_sq().sqrt()
    }

    /// Unit vector, or `Vec2::ZERO` for a (near) zero vector.
    pub fn normalize_or_zero(self) -> Vec2 {
        let l = self.length();
        if l > 1e-8 {
            self / l
        } else {
            Vec2::ZERO
        }
    }

    #[inline]
    pub fn abs(self) -> Vec2 {
        Vec2::new(self.x.abs(), self.y.abs())
    }

    #[inline]
    pub fn min(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x.min(o.x), self.y.min(o.y))
    }

    #[inline]
    pub fn max(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x.max(o.x), self.y.max(o.y))
    }
}

impl std::ops::Add for Vec2 {
    type Output = Vec2;
    #[inline]
    fn add(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x + o.x, self.y + o.y)
    }
}

impl std::ops::AddAssign for Vec2 {
    #[inline]
    fn add_assign(&mut self, o: Vec2) {
        self.x += o.x;
        self.y += o.y;
    }
}

impl std::ops::Sub for Vec2 {
    type Output = Vec2;
    #[inline]
    fn sub(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x - o.x, self.y - o.y)
    }
}

impl std::ops::SubAssign for Vec2 {
    #[inline]
    fn sub_assign(&mut self, o: Vec2) {
        self.x -= o.x;
        self.y -= o.y;
    }
}

impl std::ops::Mul<f32> for Vec2 {
    type Output = Vec2;
    #[inline]
    fn mul(self, s: f32) -> Vec2 {
        Vec2::new(self.x * s, self.y * s)
    }
}

impl std::ops::Div<f32> for Vec2 {
    type Output = Vec2;
    #[inline]
    fn div(self, s: f32) -> Vec2 {
        Vec2::new(self.x / s, self.y / s)
    }
}

impl std::ops::Neg for Vec2 {
    type Output = Vec2;
    #[inline]
    fn neg(self) -> Vec2 {
        Vec2::new(-self.x, -self.y)
    }
}

/// Axis-aligned bounding box (`min <= max` on both axes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec2,
    pub max: Vec2,
}

impl Aabb {
    /// Box from its centre and half extents.
    #[inline]
    pub fn new(center: Vec2, half: Vec2) -> Self {
        Self {
            min: center - half,
            max: center + half,
        }
    }

    #[inline]
    pub fn from_min_max(min: Vec2, max: Vec2) -> Self {
        Self { min, max }
    }

    #[inline]
    pub fn center(&self) -> Vec2 {
        (self.min + self.max) * 0.5
    }

    #[inline]
    pub fn half(&self) -> Vec2 {
        (self.max - self.min) * 0.5
    }

    #[inline]
    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }

    #[inline]
    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }

    /// True when the boxes overlap with positive area on both axes (touching
    /// edges do not count as overlap).
    #[inline]
    pub fn overlaps(&self, o: &Aabb) -> bool {
        self.min.x < o.max.x && self.max.x > o.min.x && self.min.y < o.max.y && self.max.y > o.min.y
    }

    #[inline]
    pub fn contains_point(&self, p: Vec2) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }

    #[inline]
    pub fn translated(&self, d: Vec2) -> Aabb {
        Aabb::from_min_max(self.min + d, self.max + d)
    }
}

/// Earliest contact of [`sweep_aabb`]: fraction of the motion (`0..=1`),
/// contact normal pointing from the obstacle towards the moving box, and the
/// contact point on the moving box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepHit {
    pub time: f32,
    pub normal: Vec2,
    pub point: Vec2,
}

/// Sweep box `a` by `delta` against static box `b` (Minkowski expansion + slab
/// test). Returns the earliest hit with `time` in `0..=1`, or `None`.
pub fn sweep_aabb(a: &Aabb, delta: Vec2, b: &Aabb) -> Option<SweepHit> {
    let half = a.half();
    // Minkowski difference: grow B by A's half extents and treat A as a point.
    let emin = b.min - half;
    let emax = b.max + half;
    let o = a.center();
    // Already overlapping: report a time-0 hit along the axis of least penetration.
    if o.x > emin.x + 1e-6 && o.x < emax.x - 1e-6 && o.y > emin.y + 1e-6 && o.y < emax.y - 1e-6 {
        let dxl = o.x - emin.x;
        let dxr = emax.x - o.x;
        let dyl = o.y - emin.y;
        let dyr = emax.y - o.y;
        let m = dxl.min(dxr).min(dyl).min(dyr);
        let normal = if m == dxl {
            Vec2::new(-1.0, 0.0)
        } else if m == dxr {
            Vec2::new(1.0, 0.0)
        } else if m == dyl {
            Vec2::new(0.0, -1.0)
        } else {
            Vec2::new(0.0, 1.0)
        };
        return Some(SweepHit {
            time: 0.0,
            normal,
            point: o - Vec2::new(normal.x * half.x, normal.y * half.y),
        });
    }
    // Per-axis slab intervals of the ray (origin = box centre) against the
    // Minkowski-expanded obstacle. A parallel axis inside its slab contributes
    // an infinite interval; outside it means the sweep misses.
    let (mut tx_enter, mut tx_exit) = (f32::NEG_INFINITY, f32::INFINITY);
    if delta.x.abs() < 1e-9 {
        if o.x < emin.x || o.x > emax.x {
            return None;
        }
    } else {
        let t1 = (emin.x - o.x) / delta.x;
        let t2 = (emax.x - o.x) / delta.x;
        tx_enter = t1.min(t2);
        tx_exit = t1.max(t2);
    }
    let (mut ty_enter, mut ty_exit) = (f32::NEG_INFINITY, f32::INFINITY);
    if delta.y.abs() < 1e-9 {
        if o.y < emin.y || o.y > emax.y {
            return None;
        }
    } else {
        let t1 = (emin.y - o.y) / delta.y;
        let t2 = (emax.y - o.y) / delta.y;
        ty_enter = t1.min(t2);
        ty_exit = t1.max(t2);
    }
    let t_enter = tx_enter.max(ty_enter);
    let t_exit = tx_exit.min(ty_exit);
    // A tiny negative entry time means the box already touches/penetrates the
    // obstacle by floating-point dust: treat it as a time-0 contact. Large
    // negative values mean the ray origin is already inside the slab interval
    // (for example sliding along the floor), i.e. no new contact.
    if t_enter > t_exit + 1e-6 || t_enter < -2e-4 || t_enter > 1.0 + 1e-6 {
        return None;
    }
    if normal_block(tx_enter >= ty_enter, delta) {
        return None;
    }
    let normal = if tx_enter >= ty_enter {
        Vec2::new(if delta.x > 0.0 { -1.0 } else { 1.0 }, 0.0)
    } else {
        Vec2::new(0.0, if delta.y > 0.0 { -1.0 } else { 1.0 })
    };
    // Only contacts the motion actually pushes into count; sliding along a
    // surface (touching it, moving parallel) is not a hit.
    if normal.dot(delta) >= -1e-9 {
        return None;
    }
    let t = t_enter.clamp(0.0, 1.0);
    let c = o + delta * t;
    // Grazing contact: the box only touches the obstacle along the other axis
    // (for example resting on the floor top while moving sideways into the
    // corner of a raised tile). Zero-area contact is not a collision.
    let eps = 1e-5;
    let inside_other = if normal.x != 0.0 {
        c.y > emin.y + eps && c.y < emax.y - eps
    } else {
        c.x > emin.x + eps && c.x < emax.x - eps
    };
    if !inside_other {
        return None;
    }
    Some(SweepHit {
        time: t,
        normal,
        point: c - Vec2::new(normal.x * half.x, normal.y * half.y),
    })
}

#[inline]
fn normal_block(x_axis: bool, delta: Vec2) -> bool {
    // A parallel axis has no opposing normal component (its entry time can
    // only win when the motion is degenerate); reject it explicitly.
    if x_axis {
        delta.x.abs() < 1e-9
    } else {
        delta.y.abs() < 1e-9
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColliderKind {
    /// Blocks from every side.
    Solid,
    /// Platform that can be jumped through from below and landed on from above.
    OneWay,
    /// Non-blocking overlap volume that emits enter/exit events.
    Trigger,
}

/// One static or kinematic box in the 2D world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Collider2D {
    pub aabb: Aabb,
    pub kind: ColliderKind,
    pub enabled: bool,
    /// Kinematic velocity (m/s): non-zero turns the collider into a moving
    /// platform that carries a body standing on it.
    pub velocity: Vec2,
}

impl Collider2D {
    pub fn solid(center: Vec2, half: Vec2) -> Self {
        Self {
            aabb: Aabb::new(center, half),
            kind: ColliderKind::Solid,
            enabled: true,
            velocity: Vec2::ZERO,
        }
    }
    pub fn one_way(center: Vec2, half: Vec2) -> Self {
        Self {
            aabb: Aabb::new(center, half),
            kind: ColliderKind::OneWay,
            enabled: true,
            velocity: Vec2::ZERO,
        }
    }
    pub fn trigger(center: Vec2, half: Vec2) -> Self {
        Self {
            aabb: Aabb::new(center, half),
            kind: ColliderKind::Trigger,
            enabled: true,
            velocity: Vec2::ZERO,
        }
    }
    pub fn moving(mut self, velocity: Vec2) -> Self {
        self.velocity = velocity;
        self
    }
}

/// Moving physics body (the player, an enemy or a crate).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body2D {
    /// Box centre.
    pub pos: Vec2,
    pub vel: Vec2,
    /// Half extents of the box.
    pub half: Vec2,
    pub on_ground: bool,
    pub hit_wall_left: bool,
    pub hit_wall_right: bool,
    pub hit_ceiling: bool,
}

impl Body2D {
    pub fn new(pos: Vec2, half: Vec2) -> Self {
        Self {
            pos,
            vel: Vec2::ZERO,
            half,
            on_ground: false,
            hit_wall_left: false,
            hit_wall_right: false,
            hit_ceiling: false,
        }
    }

    #[inline]
    pub fn aabb(&self) -> Aabb {
        Aabb::new(self.pos, self.half)
    }
}

/// Platformer controller tuning (metres, seconds, m/s²).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Controller2D {
    /// Vertical acceleration (negative pulls down).
    pub gravity: f32,
    /// Terminal fall speed (positive number; velocity.y is clamped to `-max_fall_speed`).
    pub max_fall_speed: f32,
    /// Target horizontal speed.
    pub run_speed: f32,
    /// Horizontal acceleration on the ground / in the air.
    pub accel_ground: f32,
    pub accel_air: f32,
    /// Deceleration when there is no horizontal input.
    pub friction_ground: f32,
    pub friction_air: f32,
    /// Initial upward velocity of a jump.
    pub jump_speed: f32,
    /// Releasing jump early clamps the ascent to this speed (variable jump height).
    pub jump_cut_speed: f32,
    /// Grace period after walking off a ledge during which a jump still works.
    pub coyote_time: f32,
    /// Jump pressed this long before landing still triggers on touchdown.
    pub jump_buffer: f32,
    /// Time one-way platforms are ignored after a drop-through request.
    pub drop_through_time: f32,
}

impl Default for Controller2D {
    fn default() -> Self {
        Self {
            gravity: -30.0,
            max_fall_speed: 26.0,
            run_speed: 9.0,
            accel_ground: 70.0,
            accel_air: 40.0,
            friction_ground: 60.0,
            friction_air: 8.0,
            jump_speed: 13.5,
            jump_cut_speed: 4.5,
            coyote_time: 0.08,
            jump_buffer: 0.10,
            drop_through_time: 0.22,
        }
    }
}

/// Per-frame controller input.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveInput {
    /// Horizontal stick in `-1..=1`.
    pub move_x: f32,
    /// Jump pressed this frame (edge-triggered by the caller).
    pub jump: bool,
    /// Jump still held (for variable jump height).
    pub jump_held: bool,
    /// Drop through a one-way platform (down + jump while standing on one).
    pub drop: bool,
}

/// Persistent controller state carried between steps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ControllerState {
    pub on_ground: bool,
    pub hit_wall_left: bool,
    pub hit_wall_right: bool,
    pub hit_ceiling: bool,
    /// Collider the body stood on after the last step (`None` while airborne).
    pub ground: Option<usize>,
    /// Index of a moving platform the body is riding (same as `ground` when it moves).
    pub platform: Option<usize>,
    coyote: f32,
    jump_buffer: f32,
    drop_timer: f32,
    inside_triggers: Vec<usize>,
}

impl ControllerState {
    /// True while the body overlaps trigger collider `index`.
    pub fn is_inside_trigger(&self, index: usize) -> bool {
        self.inside_triggers.binary_search(&index).is_ok()
    }
    /// True during the drop-through window after a drop request.
    pub fn dropping(&self) -> bool {
        self.drop_timer > 0.0
    }
    /// Reset all timers and trigger memory (e.g. after teleporting the body).
    pub fn reset(&mut self) {
        *self = ControllerState::default();
    }
}

/// Trigger overlap change emitted by [`World2D::step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TriggerEvent {
    pub collider: usize,
    pub entered: bool,
}

/// 2D collision world: colliders, trigger events and the platformer step.
#[derive(Clone, Debug, Default)]
pub struct World2D {
    pub colliders: Vec<Collider2D>,
    /// Trigger enter/exit events of the last [`World2D::step`] call.
    pub events: Vec<TriggerEvent>,
}

impl World2D {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn add_collider(&mut self, c: Collider2D) -> usize {
        self.colliders.push(c);
        self.colliders.len() - 1
    }
    pub fn add_solid(&mut self, center: Vec2, half: Vec2) -> usize {
        self.add_collider(Collider2D::solid(center, half))
    }
    pub fn add_one_way(&mut self, center: Vec2, half: Vec2) -> usize {
        self.add_collider(Collider2D::one_way(center, half))
    }
    pub fn add_trigger(&mut self, center: Vec2, half: Vec2) -> usize {
        self.add_collider(Collider2D::trigger(center, half))
    }
    pub fn add_moving(&mut self, center: Vec2, half: Vec2, velocity: Vec2) -> usize {
        self.add_collider(Collider2D::solid(center, half).moving(velocity))
    }
    pub fn collider(&self, index: usize) -> Option<&Collider2D> {
        self.colliders.get(index)
    }
    pub fn collider_mut(&mut self, index: usize) -> Option<&mut Collider2D> {
        self.colliders.get_mut(index)
    }

    /// Earliest solid hit along one axis. `horizontal = true` accepts only hits
    /// whose normal opposes horizontal motion (a body resting on a platform
    /// with floating-point dust penetration must not be blocked when walking);
    /// `horizontal = false` accepts only vertical contacts.
    fn sweep_solid(&self, a: &Aabb, delta: Vec2, skip: Option<usize>, horizontal: bool) -> Option<SweepHit> {
        let mut best: Option<SweepHit> = None;
        for (i, c) in self.colliders.iter().enumerate() {
            if !c.enabled || c.kind != ColliderKind::Solid || Some(i) == skip {
                continue;
            }
            if let Some(h) = sweep_aabb(a, delta, &c.aabb) {
                let opposing = if horizontal { h.normal.x.abs() > 0.5 } else { h.normal.y.abs() > 0.5 };
                if !opposing {
                    continue;
                }
                if best.map_or(true, |b| h.time < b.time - 1e-6) {
                    best = Some(h);
                }
            }
        }
        best
    }

    fn sweep_vertical(&self, prev: &Aabb, dy: f32, drop_through: bool) -> Option<(usize, SweepHit)> {
        let mut best: Option<(usize, SweepHit)> = None;
        for (i, c) in self.colliders.iter().enumerate() {
            if !c.enabled || c.kind == ColliderKind::Trigger {
                continue;
            }
            if c.kind == ColliderKind::OneWay {
                // One-way platforms only stop a body moving down that was above them.
                if dy >= 0.0 || drop_through || prev.min.y < c.aabb.max.y - 0.01 {
                    continue;
                }
            }
            if let Some(h) = sweep_aabb(prev, Vec2::new(0.0, dy), &c.aabb) {
                if h.normal.y.abs() <= 0.5 {
                    continue; // horizontal contact only (grazing a wall side)
                }
                let better = match &best {
                    None => true,
                    Some((bi, b)) => h.time < b.time - 1e-6 || ((h.time - b.time).abs() <= 1e-6 && *bi > i && c.kind == ColliderKind::Solid),
                };
                if better {
                    best = Some((i, h));
                }
            }
        }
        best
    }

    fn update_triggers(&mut self, aabb: &Aabb, state: &mut ControllerState) {
        let n = self.colliders.len();
        for i in 0..n {
            let c = self.colliders[i];
            if !c.enabled || c.kind != ColliderKind::Trigger {
                continue;
            }
            let inside = aabb.overlaps(&c.aabb);
            let was = state.is_inside_trigger(i);
            if inside && !was {
                if let Err(p) = state.inside_triggers.binary_search(&i) {
                    state.inside_triggers.insert(p, i);
                }
                self.events.push(TriggerEvent { collider: i, entered: true });
            } else if !inside && was {
                if let Ok(p) = state.inside_triggers.binary_search(&i) {
                    state.inside_triggers.remove(p);
                }
                self.events.push(TriggerEvent { collider: i, entered: false });
            }
        }
    }

    /// Advance a platformer body by `dt` seconds:
    /// 1. kinematic colliders move by `velocity * dt`; a body riding a moving
    ///    platform is carried with it;
    /// 2. jump buffering / coyote time / variable jump height;
    /// 3. horizontal acceleration or friction;
    /// 4. gravity, then swept X and Y movement (solids block from all sides,
    ///    one-way platforms only from above, triggers emit enter/exit events).
    pub fn step(&mut self, body: &mut Body2D, state: &mut ControllerState, cfg: &Controller2D, input: &MoveInput, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        self.events.clear();
        let was_ground = state.on_ground;
        let prev_ground = state.ground;

        // 1) Move kinematic colliders; carry the rider.
        let mut carry = Vec2::ZERO;
        for (i, c) in self.colliders.iter_mut().enumerate() {
            if c.velocity.x != 0.0 || c.velocity.y != 0.0 {
                c.aabb = c.aabb.translated(c.velocity * dt);
                if prev_ground == Some(i) {
                    carry = c.velocity * dt;
                }
            }
        }
        if let Some(gi) = prev_ground {
            if (carry.x != 0.0 || carry.y != 0.0) && gi < self.colliders.len() {
                if carry.x != 0.0 {
                    if let Some(h) = self.sweep_solid(&body.aabb(), Vec2::new(carry.x, 0.0), Some(gi), true) {
                        body.pos.x += carry.x * h.time;
                        body.vel.x = 0.0;
                        if carry.x > 0.0 {
                            state.hit_wall_right = true;
                        } else {
                            state.hit_wall_left = true;
                        }
                    } else {
                        body.pos.x += carry.x;
                    }
                }
                if carry.y != 0.0 {
                    if let Some(h) = self.sweep_solid(&body.aabb(), Vec2::new(0.0, carry.y), Some(gi), false) {
                        body.pos.y += carry.y * h.time;
                        if h.normal.y > 0.0 {
                            body.vel.y = 0.0;
                        }
                    } else {
                        body.pos.y += carry.y;
                    }
                }
            }
        }

        // 2) Timers, jump start, variable height.
        if input.jump {
            state.jump_buffer = cfg.jump_buffer;
        } else {
            state.jump_buffer = (state.jump_buffer - dt).max(0.0);
        }
        state.coyote = if was_ground {
            cfg.coyote_time
        } else {
            (state.coyote - dt).max(0.0)
        };
        state.drop_timer = (state.drop_timer - dt).max(0.0);
        if input.drop && was_ground {
            if let Some(gi) = prev_ground {
                if self.colliders.get(gi).map_or(false, |c| c.kind == ColliderKind::OneWay) {
                    state.drop_timer = cfg.drop_through_time;
                }
            }
        }
        if state.jump_buffer > 0.0 && state.coyote > 0.0 && state.drop_timer <= 0.0 {
            body.vel.y = cfg.jump_speed;
            state.jump_buffer = 0.0;
            state.coyote = 0.0;
            state.on_ground = false;
        } else if state.jump_buffer > 0.0 && state.coyote > 0.0 && input.drop {
            // Drop-through requested from a one-way platform: consume the jump.
            state.jump_buffer = 0.0;
            state.coyote = 0.0;
        }
        if !input.jump_held && body.vel.y > cfg.jump_cut_speed {
            body.vel.y = cfg.jump_cut_speed;
        }

        // 3) Horizontal control.
        let target = input.move_x.clamp(-1.0, 1.0) * cfg.run_speed;
        if input.move_x.abs() > 0.01 {
            let accel = if was_ground { cfg.accel_ground } else { cfg.accel_air };
            let dv = target - body.vel.x;
            let max_step = accel * dt;
            if dv.abs() <= max_step {
                body.vel.x = target;
            } else {
                body.vel.x += dv.signum() * max_step;
            }
        } else {
            let fric = if was_ground { cfg.friction_ground } else { cfg.friction_air };
            let step = fric * dt;
            if body.vel.x.abs() <= step {
                body.vel.x = 0.0;
            } else {
                body.vel.x -= body.vel.x.signum() * step;
            }
        }

        // 4) Gravity.
        body.vel.y = (body.vel.y + cfg.gravity * dt).max(-cfg.max_fall_speed);

        // 5) Horizontal move (solids only, swept).
        state.hit_wall_left = false;
        state.hit_wall_right = false;
        state.hit_ceiling = false;
        let dx = body.vel.x * dt;
        if dx != 0.0 {
            if let Some(h) = self.sweep_solid(&body.aabb(), Vec2::new(dx, 0.0), None, true) {
                body.pos.x += dx * h.time;
                body.vel.x = 0.0;
                // The contact normal points from the wall to the body; the hit
                // side follows the motion direction.
                if dx > 0.0 {
                    state.hit_wall_right = true;
                } else {
                    state.hit_wall_left = true;
                }
            } else {
                body.pos.x += dx;
            }
        }

        // 6) Vertical move (solids + one-way, swept).
        state.on_ground = false;
        state.ground = None;
        state.platform = None;
        let dy = body.vel.y * dt;
        if dy != 0.0 {
            let prev = body.aabb();
            if let Some((ci, h)) = self.sweep_vertical(&prev, dy, state.drop_timer > 0.0) {
                body.pos.y += dy * h.time;
                let c = self.colliders[ci];
                if h.normal.y > 0.0 {
                    state.on_ground = true;
                    state.ground = Some(ci);
                    if c.velocity.x != 0.0 || c.velocity.y != 0.0 {
                        state.platform = Some(ci);
                    }
                } else if h.normal.y < 0.0 {
                    state.hit_ceiling = true;
                }
                body.vel.y = 0.0;
            } else {
                body.pos.y += dy;
            }
        }

        body.on_ground = state.on_ground;
        body.hit_wall_left = state.hit_wall_left;
        body.hit_wall_right = state.hit_wall_right;
        body.hit_ceiling = state.hit_ceiling;
        let aabb = body.aabb();
        self.update_triggers(&aabb, state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floor_world() -> World2D {
        let mut w = World2D::new();
        // Floor top at y = 0 (box spans -1..0 vertically, wide along X).
        w.add_solid(Vec2::new(0.0, -0.5), Vec2::new(20.0, 0.5));
        w
    }

    #[test]
    fn vec2_and_aabb_basics() {
        let a = Vec2::new(3.0, 4.0);
        assert_eq!(a.length(), 5.0);
        assert_eq!(a.length_sq(), 25.0);
        assert_eq!(a.dot(Vec2::new(1.0, 2.0)), 11.0);
        let n = a.normalize_or_zero();
        assert!((n.length() - 1.0).abs() < 1e-6);
        assert_eq!(Vec2::ZERO.normalize_or_zero(), Vec2::ZERO);
        assert_eq!((a + Vec2::new(1.0, -1.0)) * 2.0, Vec2::new(8.0, 6.0));
        assert_eq!(-a, Vec2::new(-3.0, -4.0));
        assert_eq!(a.min(Vec2::new(1.0, 9.0)), Vec2::new(1.0, 4.0));
        assert_eq!(a.max(Vec2::new(1.0, 9.0)), Vec2::new(3.0, 9.0));
        let b = Aabb::new(Vec2::new(2.0, 3.0), Vec2::new(1.0, 0.5));
        assert_eq!(b.min, Vec2::new(1.0, 2.5));
        assert_eq!(b.max, Vec2::new(3.0, 3.5));
        assert_eq!(b.center(), Vec2::new(2.0, 3.0));
        assert_eq!(b.half(), Vec2::new(1.0, 0.5));
        assert_eq!(b.width(), 2.0);
        assert_eq!(b.height(), 1.0);
        assert!(b.contains_point(Vec2::new(1.0, 2.5)));
        assert!(!b.contains_point(Vec2::new(3.01, 3.0)));
        let c = b.translated(Vec2::new(5.0, 0.0));
        assert!(!b.overlaps(&c), "shifted boxes must not overlap");
        assert!(b.overlaps(&Aabb::new(Vec2::new(2.5, 3.0), Vec2::new(1.0, 0.5))));
        // Touching edges do not overlap.
        assert!(!b.overlaps(&Aabb::new(Vec2::new(4.0, 3.0), Vec2::new(1.0, 0.5))));
    }

    #[test]
    fn sweep_axis_hits_misses_and_overlap() {
        let a = Aabb::new(Vec2::new(0.0, 2.0), Vec2::new(0.5, 0.5));
        let floor = Aabb::new(Vec2::new(0.0, -0.5), Vec2::new(5.0, 0.5)); // top y = 0
        let h = sweep_aabb(&a, Vec2::new(0.0, -3.0), &floor).expect("floor hit");
        // Bottom starts at 1.5, floor at 0 -> travels 1.5 of 3.0.
        assert!((h.time - 0.5).abs() < 1e-5, "time {}", h.time);
        assert_eq!(h.normal, Vec2::new(0.0, 1.0));
        assert!((h.point.y - 0.0).abs() < 1e-5 && (h.point.x - 0.0).abs() < 1e-5);
        let wall = Aabb::new(Vec2::new(3.0, 1.0), Vec2::new(0.5, 3.0)); // left face x = 2.5
        let h = sweep_aabb(&a, Vec2::new(4.0, 0.0), &wall).expect("wall hit");
        assert!((h.time - 0.5).abs() < 1e-5, "time {}", h.time);
        assert_eq!(h.normal, Vec2::new(-1.0, 0.0));
        assert!((h.point.x - 2.5).abs() < 1e-5, "point {:?}", h.point);
        // Not enough travel to reach the wall.
        assert!(sweep_aabb(&a, Vec2::new(1.0, 0.0), &wall).is_none());
        // Moving away never hits.
        assert!(sweep_aabb(&a, Vec2::new(-4.0, 0.0), &wall).is_none());
        assert!(sweep_aabb(&a, Vec2::new(0.0, 3.0), &floor).is_none());
        // Starting inside reports a time-0 hit on the least-penetration axis:
        // bottom edge dips 0.05 below the floor top -> pushed up.
        let inside = Aabb::new(Vec2::new(0.0, 0.45), Vec2::new(0.5, 0.5));
        let h = sweep_aabb(&inside, Vec2::new(0.0, 1.0), &floor).expect("inside hit");
        assert_eq!(h.time, 0.0);
        assert_eq!(h.normal, Vec2::new(0.0, 1.0));
        assert!((h.point.y + 0.05).abs() < 1e-5, "overlap contact on the bottom face: {:?}", h.point);
    }

    #[test]
    fn gravity_landing_and_rest() {
        let mut w = floor_world();
        let mut b = Body2D::new(Vec2::new(0.0, 2.0), Vec2::new(0.5, 0.5));
        let mut st = ControllerState::default();
        let cfg = Controller2D::default();
        let inp = MoveInput::default();
        for _ in 0..90 {
            w.step(&mut b, &mut st, &cfg, &inp, 1.0 / 60.0);
        }
        assert!(st.on_ground && b.on_ground, "body must land");
        assert!((b.pos.y - 0.5).abs() < 1e-4, "rest height {} (floor top 0 + half 0.5)", b.pos.y);
        assert!(b.vel.y.abs() < 1e-6, "vertical speed at rest: {}", b.vel.y);
        assert_eq!(st.ground, Some(0));
        assert_eq!(st.platform, None, "static floor is not a moving platform");
        // Stable rest: no jitter over the next second.
        for _ in 0..60 {
            w.step(&mut b, &mut st, &cfg, &inp, 1.0 / 60.0);
        }
        assert!((b.pos.y - 0.5).abs() < 1e-4 && st.on_ground, "rest must be stable: {}", b.pos.y);
    }

    #[test]
    fn wall_stop_and_no_tunneling() {
        let mut w = floor_world();
        // Thin wall: left face at x = 2.0, thickness 0.4.
        w.add_solid(Vec2::new(2.2, 2.0), Vec2::new(0.2, 2.0));
        let mut b = Body2D::new(Vec2::new(0.0, 0.5), Vec2::new(0.5, 0.5));
        let mut st = ControllerState::default();
        let cfg = Controller2D {
            run_speed: 300.0,
            accel_ground: 100000.0,
            accel_air: 100000.0,
            ..Controller2D::default()
        };
        let inp = MoveInput {
            move_x: 1.0,
            ..MoveInput::default()
        };
        // A single huge step (10 m of travel) would tunnel without sweeping.
        w.step(&mut b, &mut st, &cfg, &inp, 1.0 / 30.0);
        assert!((b.pos.x - 1.5).abs() < 1e-3, "must stop flush at the wall: {}", b.pos.x);
        assert!(st.hit_wall_right && b.hit_wall_right, "right wall flag");
        assert_eq!(b.vel.x, 0.0);
        assert!(st.on_ground);
        // Move left into a wall on the other side.
        w.add_solid(Vec2::new(-2.2, 2.0), Vec2::new(0.2, 2.0)); // right face at x = -2.0
        let inp_left = MoveInput {
            move_x: -1.0,
            ..MoveInput::default()
        };
        w.step(&mut b, &mut st, &cfg, &inp_left, 0.1);
        assert!((b.pos.x + 1.5).abs() < 1e-3, "must stop at the left wall: {}", b.pos.x);
        assert!(st.hit_wall_left && !st.hit_wall_right);
    }

    #[test]
    fn jump_variable_height_and_ceiling() {
        let mut w = floor_world();
        let mut b = Body2D::new(Vec2::new(0.0, 0.5), Vec2::new(0.5, 0.5));
        let mut st = ControllerState::default();
        let cfg = Controller2D::default();
        let dt = 1.0 / 60.0;
        // Settle on the floor.
        for _ in 0..5 {
            w.step(&mut b, &mut st, &cfg, &MoveInput::default(), dt);
        }
        assert!(st.on_ground);
        // Full jump (held): rises well above the jump height of a cut jump.
        let mut w2 = w.clone();
        let mut b2 = b;
        let mut st2 = st.clone();
        let jump = MoveInput {
            jump: true,
            jump_held: true,
            ..MoveInput::default()
        };
        w.step(&mut b, &mut st, &cfg, &jump, dt);
        assert!(b.vel.y > 0.0 && !st.on_ground, "jump must start: {}", b.vel.y);
        let mut peak_full = b.pos.y;
        for i in 0..60 {
            let inp = MoveInput {
                move_x: 0.0,
                jump: i == 0,
                jump_held: true,
                drop: false,
            };
            w.step(&mut b, &mut st, &cfg, &inp, dt);
            peak_full = peak_full.max(b.pos.y);
        }
        // Tap jump: released immediately -> ascent cut to jump_cut_speed.
        w2.step(&mut b2, &mut st2, &cfg, &jump, dt);
        let mut peak_tap = b2.pos.y;
        for _ in 0..60 {
            let inp = MoveInput {
                jump: false,
                jump_held: false,
                ..MoveInput::default()
            };
            w2.step(&mut b2, &mut st2, &cfg, &inp, dt);
            peak_tap = peak_tap.max(b2.pos.y);
        }
        assert!(peak_full > 3.0, "full jump must rise ~3 m: peak {}", peak_full);
        assert!(peak_tap < peak_full - 0.8, "tap jump must be lower: {} vs {}", peak_tap, peak_full);
        // Ceiling: a low ceiling stops the jump and sets hit_ceiling.
        let mut w3 = floor_world();
        w3.add_solid(Vec2::new(0.0, 3.4), Vec2::new(3.0, 0.4)); // underside at y = 3.0
        let mut b3 = Body2D::new(Vec2::new(0.0, 0.5), Vec2::new(0.5, 0.5));
        let mut st3 = ControllerState::default();
        for _ in 0..5 {
            w3.step(&mut b3, &mut st3, &cfg, &MoveInput::default(), dt);
        }
        let mut ceiling_hit = false;
        for i in 0..50 {
            let inp = MoveInput {
                jump: i == 0,
                jump_held: true,
                ..MoveInput::default()
            };
            w3.step(&mut b3, &mut st3, &cfg, &inp, dt);
            if st3.hit_ceiling && b3.hit_ceiling {
                ceiling_hit = true;
                assert!(b3.pos.y <= 2.5 + 1e-4, "head must stop under the ceiling: {}", b3.pos.y);
                break;
            }
        }
        assert!(ceiling_hit, "ceiling collision must be reported");
    }

    #[test]
    fn no_double_jump_coyote_and_jump_buffer() {
        let mut w = floor_world();
        let cfg = Controller2D::default();
        let dt = 1.0 / 60.0;
        let mut b = Body2D::new(Vec2::new(0.0, 0.5), Vec2::new(0.5, 0.5));
        let mut st = ControllerState::default();
        for _ in 0..5 {
            w.step(&mut b, &mut st, &cfg, &MoveInput::default(), dt);
        }
        // Jump, then press jump again in mid-air after coyote time expired: no double jump.
        w.step(&mut b, &mut st, &cfg, &MoveInput { jump: true, jump_held: true, ..Default::default() }, dt);
        for _ in 0..12 {
            w.step(&mut b, &mut st, &cfg, &MoveInput { jump_held: true, ..Default::default() }, dt);
        }
        let vy_before = b.vel.y;
        w.step(&mut b, &mut st, &cfg, &MoveInput { jump: true, jump_held: true, ..Default::default() }, dt);
        assert!(b.vel.y < vy_before + 0.01 && !st.on_ground, "no double jump: {} -> {}", vy_before, b.vel.y);

        // Coyote time: walk off a ledge and jump shortly after leaving the ground.
        let mut w2 = World2D::new();
        w2.add_solid(Vec2::new(0.0, -0.5), Vec2::new(2.0, 0.5)); // ledge spans x in -2..2
        let mut b2 = Body2D::new(Vec2::new(1.7, 0.5), Vec2::new(0.5, 0.5));
        let mut st2 = ControllerState::default();
        for _ in 0..5 {
            w2.step(&mut b2, &mut st2, &cfg, &MoveInput::default(), dt);
        }
        assert!(st2.on_ground);
        // Walk right off the ledge.
        let mut left_ground = false;
        for _ in 0..10 {
            w2.step(&mut b2, &mut st2, &cfg, &MoveInput { move_x: 1.0, ..Default::default() }, dt);
            if !st2.on_ground {
                left_ground = true;
                break;
            }
        }
        assert!(left_ground, "body must walk off the ledge");
        // Press jump 2 frames later (within coyote time 0.08 s): it must jump.
        w2.step(&mut b2, &mut st2, &cfg, &MoveInput { jump_held: true, ..Default::default() }, dt);
        let vy_before_coyote = b2.vel.y;
        w2.step(&mut b2, &mut st2, &cfg, &MoveInput { jump: true, jump_held: true, ..Default::default() }, dt);
        assert!(b2.vel.y > vy_before_coyote + 5.0, "coyote jump must fire: {} -> {}", vy_before_coyote, b2.vel.y);

        // Jump buffer: press jump just before touching the floor -> jumps on landing.
        let mut w3 = floor_world();
        let mut b3 = Body2D::new(Vec2::new(0.0, 1.2), Vec2::new(0.5, 0.5));
        let mut st3 = ControllerState::default();
        let mut jumped_on_landing = false;
        for i in 0..120 {
            // Jump is pressed a few frames before touching the floor and held.
            let inp = MoveInput {
                jump: i == 9,
                jump_held: true,
                ..Default::default()
            };
            w3.step(&mut b3, &mut st3, &cfg, &inp, dt);
            if i > 9 && b3.vel.y > 10.0 {
                jumped_on_landing = true;
                break;
            }
        }
        assert!(jumped_on_landing, "buffered jump must trigger on touchdown");
    }

    #[test]
    fn one_way_platform_pass_from_below_land_from_above() {
        let mut w = floor_world();
        // One-way platform surface at y = 2.0 (a thin 0.1 half-height slab).
        let plat = w.add_one_way(Vec2::new(0.0, 1.9), Vec2::new(2.0, 0.1));
        let cfg = Controller2D::default();
        let dt = 1.0 / 60.0;
        // Jump from the floor below: passes through the one-way platform going up.
        let mut b = Body2D::new(Vec2::new(0.0, 0.5), Vec2::new(0.5, 0.5));
        let mut st = ControllerState::default();
        for _ in 0..5 {
            w.step(&mut b, &mut st, &cfg, &MoveInput::default(), dt);
        }
        let mut max_y = b.pos.y;
        let mut landed_on_platform = false;
        for i in 0..120 {
            let inp = MoveInput {
                jump: i == 0,
                jump_held: i < 30,
                ..Default::default()
            };
            w.step(&mut b, &mut st, &cfg, &inp, dt);
            max_y = max_y.max(b.pos.y);
            if i > 20 && st.on_ground {
                landed_on_platform = st.ground == Some(plat);
                break;
            }
        }
        assert!(max_y > 2.6, "jump must rise above the platform: peak {}", max_y);
        assert!(landed_on_platform, "body must land on the one-way platform: ground {:?}", st.ground);
        assert!((b.pos.y - 2.5).abs() < 1e-3, "rest on platform top 2.0 + half 0.5: {}", b.pos.y);
        // Walking horizontally on the platform must not snag on its side.
        for _ in 0..10 {
            w.step(&mut b, &mut st, &cfg, &MoveInput { move_x: 1.0, ..Default::default() }, dt);
        }
        assert!(b.pos.x > 0.3 && st.on_ground, "must walk freely along the platform: x={}", b.pos.x);
    }

    #[test]
    fn one_way_drop_through() {
        let mut w = floor_world();
        let plat = w.add_one_way(Vec2::new(0.0, 1.9), Vec2::new(3.0, 0.1)); // top at 2.0
        let cfg = Controller2D::default();
        let dt = 1.0 / 60.0;
        // Start above the platform and land on it.
        let mut b = Body2D::new(Vec2::new(0.0, 3.0), Vec2::new(0.5, 0.5));
        let mut st = ControllerState::default();
        for _ in 0..40 {
            w.step(&mut b, &mut st, &cfg, &MoveInput::default(), dt);
        }
        assert!(st.on_ground && st.ground == Some(plat), "must land on the one-way platform");
        assert!((b.pos.y - 2.5).abs() < 1e-3);
        // Drop through: hold drop (jump not pressed) -> platform is ignored for a moment.
        let mut fell = false;
        for _ in 0..40 {
            w.step(
                &mut b,
                &mut st,
                &cfg,
                &MoveInput {
                    drop: true,
                    jump_held: false,
                    ..Default::default()
                },
                dt,
            );
            if b.pos.y < 2.0 {
                fell = true;
            }
        }
        assert!(fell, "drop-through must let the body fall past the platform");
        // It lands on the solid floor below (top y = 0).
        assert!(st.on_ground && st.ground == Some(0), "must land on the floor: ground {:?}, y {}", st.ground, b.pos.y);
        assert!((b.pos.y - 0.5).abs() < 1e-3, "floor rest y: {}", b.pos.y);
    }

    #[test]
    fn moving_platform_carries_rider() {
        let cfg = Controller2D::default();
        let dt = 1.0 / 60.0;
        // Horizontal platform: top surface y = 2.0 moving right at 2.5 m/s.
        let mut w = World2D::new();
        let plat = w.add_moving(Vec2::new(0.0, 1.75), Vec2::new(1.5, 0.25), Vec2::new(2.5, 0.0));
        let mut b = Body2D::new(Vec2::new(0.0, 2.5), Vec2::new(0.5, 0.5));
        let mut st = ControllerState::default();
        for _ in 0..20 {
            w.step(&mut b, &mut st, &cfg, &MoveInput::default(), dt);
        }
        assert!(st.on_ground && st.platform == Some(plat), "must ride the moving platform: {:?} {:?}", st.ground, st.platform);
        let x0 = b.pos.x;
        for _ in 0..60 {
            w.step(&mut b, &mut st, &cfg, &MoveInput::default(), dt);
        }
        // 1 second at 2.5 m/s => +2.5 m, still standing on top at the same height.
        assert!((b.pos.x - (x0 + 2.5)).abs() < 0.02, "carried x: {} (from {})", b.pos.x, x0);
        assert!((b.pos.y - 2.5).abs() < 1e-3, "carried y: {}", b.pos.y);
        assert!(st.on_ground && st.platform == Some(plat));

        // Vertical elevator: rises at 1.5 m/s and carries the body up.
        let mut w2 = World2D::new();
        let elev = w2.add_moving(Vec2::new(0.0, 1.75), Vec2::new(1.5, 0.25), Vec2::new(0.0, 1.5));
        let mut b2 = Body2D::new(Vec2::new(0.0, 2.5), Vec2::new(0.5, 0.5));
        let mut st2 = ControllerState::default();
        for _ in 0..20 {
            w2.step(&mut b2, &mut st2, &cfg, &MoveInput::default(), dt);
        }
        let y0 = b2.pos.y;
        assert!(st2.on_ground && st2.platform == Some(elev));
        for _ in 0..60 {
            w2.step(&mut b2, &mut st2, &cfg, &MoveInput::default(), dt);
        }
        assert!((b2.pos.y - (y0 + 1.5)).abs() < 0.02, "elevator carried y: {} (from {})", b2.pos.y, y0);
        assert!(st2.on_ground && st2.platform == Some(elev));
    }

    #[test]
    fn triggers_emit_enter_exit_events() {
        let mut w = floor_world();
        let trig = w.add_trigger(Vec2::new(3.0, 1.0), Vec2::new(1.0, 1.0)); // x 2..4, y 0..2
        let cfg = Controller2D::default();
        let dt = 1.0 / 60.0;
        let mut b = Body2D::new(Vec2::new(0.0, 0.5), Vec2::new(0.5, 0.5));
        let mut st = ControllerState::default();
        // Walk right until the trigger reports entry.
        let mut entered_events = 0;
        let mut entered_once = false;
        for _ in 0..80 {
            w.step(&mut b, &mut st, &cfg, &MoveInput { move_x: 1.0, ..Default::default() }, dt);
            for e in &w.events {
                if e.collider == trig {
                    assert!(e.entered, "unexpected exit while walking right");
                    entered_events += 1;
                    entered_once = true;
                }
            }
            if entered_once && b.pos.x > 2.9 {
                break;
            }
        }
        assert!(entered_once && entered_events == 1, "enter must fire once: {}", entered_events);
        assert!(st.is_inside_trigger(trig));
        // Staying inside emits nothing.
        w.step(&mut b, &mut st, &cfg, &MoveInput::default(), dt);
        assert!(w.events.is_empty(), "no repeat events while staying inside: {:?}", w.events);
        // Walk out to the left -> exit event.
        let mut exited = false;
        for _ in 0..90 {
            w.step(&mut b, &mut st, &cfg, &MoveInput { move_x: -1.0, ..Default::default() }, dt);
            for e in &w.events {
                if e.collider == trig && !e.entered {
                    exited = true;
                }
            }
            if exited {
                break;
            }
        }
        assert!(exited && !st.is_inside_trigger(trig), "exit event must fire once");
        // Walk in again -> enter fires again.
        let mut reentered = false;
        for _ in 0..90 {
            w.step(&mut b, &mut st, &cfg, &MoveInput { move_x: 1.0, ..Default::default() }, dt);
            if w.events.iter().any(|e| e.collider == trig && e.entered) {
                reentered = true;
                break;
            }
        }
        assert!(reentered, "re-entering must emit a new enter event");
    }

    #[test]
    fn determinism_friction_and_ledge_fall() {
        let cfg = Controller2D::default();
        let dt = 1.0 / 60.0;
        let run = || {
            let mut w = floor_world();
            let mut b = Body2D::new(Vec2::new(0.0, 0.5), Vec2::new(0.5, 0.5));
            let mut st = ControllerState::default();
            for _ in 0..20 {
                w.step(&mut b, &mut st, &cfg, &MoveInput::default(), dt);
            }
            for i in 0..120 {
                let inp = MoveInput {
                    move_x: if i < 40 { 1.0 } else { 0.0 },
                    jump: i == 10 || i == 70,
                    jump_held: i >= 10 && i < 30 || i >= 70 && i < 95,
                    drop: false,
                };
                w.step(&mut b, &mut st, &cfg, &inp, dt);
            }
            (b.pos, b.vel, st.on_ground)
        };
        let a = run();
        let b = run();
        assert_eq!(a.0, b.0, "positions must be bit-identical");
        assert_eq!(a.1, b.1, "velocities must be bit-identical");
        assert_eq!(a.2, b.2);

        // Friction brings the body to a full stop shortly after input release.
        let mut w = floor_world();
        let mut b2 = Body2D::new(Vec2::new(0.0, 0.5), Vec2::new(0.5, 0.5));
        let mut st2 = ControllerState::default();
        for _ in 0..5 {
            w.step(&mut b2, &mut st2, &cfg, &MoveInput::default(), dt);
        }
        for _ in 0..60 {
            w.step(&mut b2, &mut st2, &cfg, &MoveInput { move_x: 1.0, ..Default::default() }, dt);
        }
        assert!((b2.vel.x - cfg.run_speed).abs() < 1e-3, "must reach run speed: {}", b2.vel.x);
        for _ in 0..20 {
            w.step(&mut b2, &mut st2, &cfg, &MoveInput::default(), dt);
        }
        assert_eq!(b2.vel.x, 0.0, "friction must stop the body: {}", b2.vel.x);

        // Walking off the end of the floor: airborne and falling under gravity.
        let mut w3 = World2D::new();
        w3.add_solid(Vec2::new(0.0, -0.5), Vec2::new(2.0, 0.5)); // x -2..2
        let mut b3 = Body2D::new(Vec2::new(1.5, 0.5), Vec2::new(0.5, 0.5));
        let mut st3 = ControllerState::default();
        for _ in 0..3 {
            w3.step(&mut b3, &mut st3, &cfg, &MoveInput::default(), dt);
        }
        let mut airborne = false;
        for _ in 0..30 {
            w3.step(&mut b3, &mut st3, &cfg, &MoveInput { move_x: 1.0, ..Default::default() }, dt);
            if !st3.on_ground && b3.pos.x > 2.5 {
                airborne = true;
                assert!(b3.vel.y < 0.0 && b3.pos.y < 0.5, "must fall off the ledge");
                break;
            }
        }
        assert!(airborne, "body must become airborne past the ledge");
    }

    #[test]
    fn resting_dust_penetration_does_not_block_horizontal_walking() {
        let mut w = World2D::new();
        // Wide solid platform with top at y = 2.0.
        w.add_solid(Vec2::new(0.0, 1.0), Vec2::new(10.0, 1.0));
        // Body rests 0.01 below the exact surface (like after a platform snap/rounding).
        let mut b = Body2D::new(Vec2::new(0.0, 2.5 - 0.01), Vec2::new(0.32, 0.48));
        let mut st = ControllerState::default();
        let cfg = Controller2D::default();
        for _ in 0..5 {
            w.step(&mut b, &mut st, &cfg, &MoveInput::default(), 1.0 / 60.0);
        }
        assert!(st.on_ground, "must stay grounded");
        let x0 = b.pos.x;
        for _ in 0..30 {
            w.step(&mut b, &mut st, &cfg, &MoveInput { move_x: 1.0, ..Default::default() }, 1.0 / 60.0);
            assert!(!st.hit_wall_right, "resting on the platform must not count as a wall hit");
        }
        assert!(b.pos.x > x0 + 1.0, "body must walk along the platform: {} -> {}", x0, b.pos.x);
        assert!((b.pos.y - (2.0 + 0.48)).abs() < 0.02, "body must stay on top: {}", b.pos.y);
    }

    #[test]
    fn grazing_along_an_edge_is_not_a_hit() {
        let floor = Aabb::new(Vec2::new(0.0, -0.5), Vec2::new(10.0, 0.5)); // top y = 0
        // Resting on the floor top, moving sideways: no collision (sliding).
        let a = Aabb::new(Vec2::new(0.0, 0.5), Vec2::new(0.5, 0.5));
        assert!(sweep_aabb(&a, Vec2::new(6.0, 0.0), &floor).is_none(), "sliding on the floor must not hit");
        // A raised ledge (top y = 0.5, left face x = 3.0): a box whose bottom is at
        // y = 0.5 (zero overlap) moving right must slide over, not hit the side.
        let ledge = Aabb::new(Vec2::new(4.0, 0.0), Vec2::new(1.0, 0.5)); // x 3..5, y -0.5..0.5
        let b = Aabb::new(Vec2::new(2.0, 1.0), Vec2::new(0.5, 0.5)); // bottom at y = 0.5
        assert!(sweep_aabb(&b, Vec2::new(4.0, 0.0), &ledge).is_none(), "flush top edge must not block sideways motion");
        // The same box 0.2 m lower overlaps the ledge side and must hit it.
        let low = Aabb::new(Vec2::new(2.0, 0.8), Vec2::new(0.5, 0.5)); // bottom at y = 0.3
        let h = sweep_aabb(&low, Vec2::new(4.0, 0.0), &ledge).expect("side hit when overlapping");
        assert!((h.time - 0.125).abs() < 1e-4, "side hit time: {}", h.time);
        assert_eq!(h.normal, Vec2::new(-1.0, 0.0));
        // Falling from just above the ledge top still lands normally.
        let above = Aabb::new(Vec2::new(4.0, 1.6), Vec2::new(0.5, 0.5));
        let h = sweep_aabb(&above, Vec2::new(0.0, -2.0), &ledge).expect("landing hit");
        assert_eq!(h.normal, Vec2::new(0.0, 1.0));
        assert!((h.time - 0.3).abs() < 1e-4, "landing time: {}", h.time);
    }

    #[test]
    fn disabled_and_non_trigger_kinds_do_not_emit_events() {
        let mut w = World2D::new();
        let trig = w.add_trigger(Vec2::new(0.0, 0.5), Vec2::new(1.0, 1.0));
        let other = w.add_solid(Vec2::new(0.0, 2.5), Vec2::new(1.0, 0.5));
        w.collider_mut(trig).unwrap().enabled = false;
        let cfg = Controller2D::default();
        let mut b = Body2D::new(Vec2::new(0.0, 0.5), Vec2::new(0.5, 0.5));
        let mut st = ControllerState::default();
        for _ in 0..10 {
            w.step(&mut b, &mut st, &cfg, &MoveInput::default(), 1.0 / 60.0);
        }
        assert!(!w.events.iter().any(|e| e.collider == other || e.collider == trig));
        assert!(!st.is_inside_trigger(trig), "disabled trigger must not register");
        // Enable it: the next step emits an enter event.
        w.collider_mut(trig).unwrap().enabled = true;
        w.step(&mut b, &mut st, &cfg, &MoveInput::default(), 1.0 / 60.0);
        assert!(w.events.iter().any(|e| e.collider == trig && e.entered));
    }
}
