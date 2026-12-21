//! KengaAI Physics — original deterministic 3D rigid-body module for the
//! KengaAI Engine (MIT). Written for NEPTUNE: BELOW ZERO and used by the game
//! for vehicle impacts, ragdolls, destructible props, debris and doors.
//!
//! Features (no external crates, pure Rust, f32):
//!   * bodies: static / kinematic / dynamic, sphere / box / capsule / plane;
//!   * OBB SAT, sphere/box/capsule/plane narrowphase, multi-point ground contacts;
//!   * sequential-impulse solver with accumulated normal + friction impulses,
//!     Baumgarte position bias, restitution threshold, damping, sleeping;
//!   * ball joints (ragdoll limbs, pendulums) with optional break impulse;
//!   * kinematic↔kinematic overlap events for gameplay triggers (vehicle hits
//!     pedestrian, scooter hits pole, etc.) and contact events for all pairs.
//!
//! The simulation is deterministic for a given sequence of `step(dt)` calls.

use std::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

pub const ITERATIONS: usize = 8;

// ---------------------------------------------------------------------------
// Math
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl V3 {
    pub const ZERO: V3 = V3 { x: 0.0, y: 0.0, z: 0.0 };
    pub const X: V3 = V3 { x: 1.0, y: 0.0, z: 0.0 };
    pub const Y: V3 = V3 { x: 0.0, y: 1.0, z: 0.0 };
    pub const Z: V3 = V3 { x: 0.0, y: 0.0, z: 1.0 };
    #[inline]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    #[inline]
    pub fn splat(v: f32) -> Self {
        Self { x: v, y: v, z: v }
    }
    #[inline]
    pub fn dot(self, o: V3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    #[inline]
    pub fn cross(self, o: V3) -> V3 {
        V3::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    #[inline]
    pub fn len_sq(self) -> f32 {
        self.dot(self)
    }
    #[inline]
    pub fn len(self) -> f32 {
        self.len_sq().sqrt()
    }
    #[inline]
    pub fn normalize_or_zero(self) -> V3 {
        let l = self.len();
        if l > 1e-8 {
            self * (1.0 / l)
        } else {
            V3::ZERO
        }
    }
    #[inline]
    pub fn max_comp(self) -> f32 {
        self.x.max(self.y).max(self.z)
    }
    #[inline]
    pub fn clamp_len(self, max: f32) -> V3 {
        let l = self.len();
        if l > max && l > 1e-8 {
            self * (max / l)
        } else {
            self
        }
    }
}

impl Add for V3 {
    type Output = V3;
    #[inline]
    fn add(self, o: V3) -> V3 {
        V3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl AddAssign for V3 {
    #[inline]
    fn add_assign(&mut self, o: V3) {
        *self = *self + o;
    }
}
impl Sub for V3 {
    type Output = V3;
    #[inline]
    fn sub(self, o: V3) -> V3 {
        V3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl SubAssign for V3 {
    #[inline]
    fn sub_assign(&mut self, o: V3) {
        *self = *self - o;
    }
}
impl Neg for V3 {
    type Output = V3;
    #[inline]
    fn neg(self) -> V3 {
        V3::new(-self.x, -self.y, -self.z)
    }
}
impl Mul<f32> for V3 {
    type Output = V3;
    #[inline]
    fn mul(self, s: f32) -> V3 {
        V3::new(self.x * s, self.y * s, self.z * s)
    }
}
impl Mul<V3> for f32 {
    type Output = V3;
    #[inline]
    fn mul(self, v: V3) -> V3 {
        v * self
    }
}

/// Unit quaternion (x, y, z, w), rotates column vectors: v' = q v q*.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Default for Quat {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Quat {
    pub const IDENTITY: Quat = Quat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };
    pub fn axis_angle(axis: V3, angle: f32) -> Quat {
        let n = axis.normalize_or_zero();
        let h = angle * 0.5;
        let s = h.sin();
        Quat { x: n.x * s, y: n.y * s, z: n.z * s, w: h.cos() }
    }
    pub fn yaw(a: f32) -> Quat {
        Quat::axis_angle(V3::Y, a)
    }
    /// Same convention as engine_core::Mat4::trs: Rz * Ry * Rx.
    pub fn euler_xyz(r: V3) -> Quat {
        (Quat::axis_angle(V3::Z, r.z) * Quat::axis_angle(V3::Y, r.y)) * Quat::axis_angle(V3::X, r.x)
    }
    /// Inverse conversion (Rz * Ry * Rx) with Y in (-PI/2, PI/2).
    pub fn to_euler_xyz(self) -> V3 {
        let r = self.normalized().to_mat3();
        let sy = (-r[2][0]).clamp(-1.0, 1.0);
        let y = sy.asin();
        let x = if sy.abs() < 0.999_99 {
            r[2][1].atan2(r[2][2])
        } else {
            0.0
        };
        let z = if sy.abs() < 0.999_99 {
            r[1][0].atan2(r[0][0])
        } else {
            r[1][1].atan2(r[0][1]) * -1.0
        };
        V3::new(x, y, z)
    }
    pub fn normalized(self) -> Quat {
        let l = (self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w).sqrt();
        if l > 1e-9 {
            Quat { x: self.x / l, y: self.y / l, z: self.z / l, w: self.w / l }
        } else {
            Quat::IDENTITY
        }
    }
    pub fn conj(self) -> Quat {
        Quat { x: -self.x, y: -self.y, z: -self.z, w: self.w }
    }
    pub fn rotate(self, v: V3) -> V3 {
        let u = V3::new(self.x, self.y, self.z);
        let s = self.w;
        let uv = u.cross(v);
        let uuv = u.cross(uv);
        v + (uv * s + uuv) * 2.0
    }
    pub fn inv_rotate(self, v: V3) -> V3 {
        self.conj().rotate(v)
    }
    pub fn to_mat3(self) -> [[f32; 3]; 3] {
        let (x, y, z, w) = (self.x, self.y, self.z, self.w);
        [
            [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
            [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
            [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
        ]
    }
}

impl Mul for Quat {
    type Output = Quat;
    #[inline]
    fn mul(self, o: Quat) -> Quat {
        let (vx, vy, vz) = (self.x, self.y, self.z);
        let (ox, oy, oz) = (o.x, o.y, o.z);
        Quat {
            w: self.w * o.w - vx * ox - vy * oy - vz * oz,
            x: self.w * ox + vx * o.w + vy * oz - vz * oy,
            y: self.w * oy - vx * oz + vy * o.w + vz * ox,
            z: self.w * oz + vx * oy - vy * ox + vz * o.w,
        }
    }
}

// ---------------------------------------------------------------------------
// Shapes and bodies
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub enum Shape {
    Sphere { radius: f32 },
    /// Oriented box, local half extents.
    Box { half: V3 },
    /// Capsule along local Y (segment from -half_height to +half_height, radius).
    Capsule { radius: f32, half_height: f32 },
    /// Infinite half-space: points with dot(normal, p) <= offset are solid.
    Plane { normal: V3, offset: f32 },
}

impl Shape {
    pub fn bounding_radius(&self) -> f32 {
        match *self {
            Shape::Sphere { radius } => radius,
            Shape::Box { half } => half.len(),
            Shape::Capsule { radius, half_height } => radius + half_height,
            Shape::Plane { .. } => 0.0,
        }
    }
    fn inertia(&self, mass: f32) -> V3 {
        match *self {
            Shape::Sphere { radius } => V3::splat(0.4 * mass * radius * radius),
            Shape::Box { half } => {
                let k = mass / 3.0;
                V3::new(
                    k * (half.y * half.y + half.z * half.z),
                    k * (half.x * half.x + half.z * half.z),
                    k * (half.x * half.x + half.y * half.y),
                )
            }
            Shape::Capsule { radius, half_height } => {
                let h = 2.0 * (half_height + radius);
                let perp = mass * (3.0 * radius * radius + h * h) / 12.0;
                V3::new(perp, 0.5 * mass * radius * radius, perp)
            }
            Shape::Plane { .. } => V3::ZERO,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyKind {
    Static,
    Kinematic,
    Dynamic,
}

#[derive(Clone, Debug)]
pub struct Body {
    pub kind: BodyKind,
    pub shape: Shape,
    /// World position of the body origin.
    pub pos: V3,
    pub rot: Quat,
    pub lin_vel: V3,
    pub ang_vel: V3,
    pub inv_mass: f32,
    pub inv_inertia_local: V3,
    pub restitution: f32,
    pub friction: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub gravity_scale: f32,
    pub awake: bool,
    pub sleep_timer: f32,
    pub enabled: bool,
    /// Gameplay tag (owner entity kind/id).
    pub user: u32,
    /// Bodies in the same non-zero group never collide (ragdoll self-collision).
    pub group: u32,
    /// Collider centre in body-local space (lets ragdoll bodies sit at joints).
    pub offset: V3,
    pub max_speed: f32,
    pub max_ang_speed: f32,
    /// Extra gameplay payload (e.g. entity index).
    pub tag: u32,
}

impl Body {
    pub fn new(kind: BodyKind, shape: Shape, pos: V3) -> Body {
        let mut b = Body {
            kind: BodyKind::Static,
            shape,
            pos,
            rot: Quat::IDENTITY,
            lin_vel: V3::ZERO,
            ang_vel: V3::ZERO,
            inv_mass: 0.0,
            inv_inertia_local: V3::ZERO,
            restitution: 0.1,
            friction: 0.55,
            linear_damping: 0.06,
            angular_damping: 0.10,
            gravity_scale: 1.0,
            awake: true,
            sleep_timer: 0.0,
            enabled: true,
            user: 0,
            group: 0,
            offset: V3::ZERO,
            max_speed: 80.0,
            max_ang_speed: 30.0,
            tag: 0,
        };
        b.set_kind(kind, if kind == BodyKind::Dynamic { 1.0 } else { 0.0 });
        b
    }
    pub fn with_mass(mut self, mass: f32) -> Body {
        self.set_kind(BodyKind::Dynamic, mass);
        self
    }
    pub fn with_restitution(mut self, r: f32) -> Body {
        self.restitution = r;
        self
    }
    pub fn with_friction(mut self, f: f32) -> Body {
        self.friction = f;
        self
    }
    pub fn with_offset(mut self, o: V3) -> Body {
        self.offset = o;
        self
    }
    pub fn with_user(mut self, user: u32, tag: u32) -> Body {
        self.user = user;
        self.tag = tag;
        self
    }
    pub fn shape_center(&self) -> V3 {
        self.pos + self.rot.rotate(self.offset)
    }
    pub fn bound_radius(&self) -> f32 {
        self.shape.bounding_radius() + self.offset.len()
    }
    pub fn set_kind(&mut self, kind: BodyKind, mass: f32) {
        self.kind = kind;
        self.awake = true;
        self.sleep_timer = 0.0;
        match kind {
            BodyKind::Dynamic if mass > 0.0 => {
                self.inv_mass = 1.0 / mass;
                let i = self.shape.inertia(mass);
                self.inv_inertia_local = V3::new(
                    if i.x > 1e-8 { 1.0 / i.x } else { 0.0 },
                    if i.y > 1e-8 { 1.0 / i.y } else { 0.0 },
                    if i.z > 1e-8 { 1.0 / i.z } else { 0.0 },
                );
            }
            _ => {
                self.inv_mass = 0.0;
                self.inv_inertia_local = V3::ZERO;
            }
        }
    }
    pub fn mass(&self) -> f32 {
        if self.inv_mass > 0.0 {
            1.0 / self.inv_mass
        } else {
            0.0
        }
    }
    pub fn wake(&mut self) {
        if self.kind == BodyKind::Dynamic {
            self.awake = true;
            self.sleep_timer = 0.0;
        }
    }
    /// World inverse-inertia applied to a vector: R * diag(inv_i) * R^T * v.
    pub fn inv_inertia_mul(&self, v: V3) -> V3 {
        if self.kind != BodyKind::Dynamic {
            return V3::ZERO;
        }
        let ax = self.rot.rotate(V3::X);
        let ay = self.rot.rotate(V3::Y);
        let az = self.rot.rotate(V3::Z);
        ax * (ax.dot(v) * self.inv_inertia_local.x)
            + ay * (ay.dot(v) * self.inv_inertia_local.y)
            + az * (az.dot(v) * self.inv_inertia_local.z)
    }
    pub fn apply_impulse(&mut self, j: V3, r: V3) {
        if self.kind != BodyKind::Dynamic || !self.enabled {
            return;
        }
        self.wake();
        self.lin_vel += j * self.inv_mass;
        self.ang_vel += self.inv_inertia_mul(r.cross(j));
    }
    pub fn point_velocity(&self, r: V3) -> V3 {
        self.lin_vel + self.ang_vel.cross(r)
    }
}

// ---------------------------------------------------------------------------
// Contacts, joints, events
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct RawContact {
    a: usize,
    b: usize,
    normal: V3, // from a to b
    points: [V3; 4],
    pen: [f32; 4],
    count: usize,
    approach: f32,
}

struct Manifold {
    normal: V3,
    points: [V3; 4],
    pen: [f32; 4],
    count: usize,
}

impl Manifold {
    fn one(normal: V3, point: V3, pen: f32) -> Option<Manifold> {
        if !(pen > 0.0) || !normal.x.is_finite() || !normal.y.is_finite() || !normal.z.is_finite() {
            return None;
        }
        let mut points = [V3::ZERO; 4];
        let mut pens = [0.0f32; 4];
        points[0] = point;
        pens[0] = pen;
        Some(Manifold { normal, points, pen: pens, count: 1 })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BallJoint {
    pub a: usize,
    pub b: usize,
    pub anchor_a: V3, // local to a
    pub anchor_b: V3, // local to b
    /// Max accumulated impulse before the joint breaks (<=0 = unbreakable).
    pub break_impulse: f32,
    pub broken: bool,
    pub user: u32,
    pub tag: u32,
    accum: V3,
}

#[derive(Clone, Copy, Debug)]
pub struct ContactEvent {
    pub a: usize,
    pub b: usize,
    pub normal: V3,
    pub point: V3,
    pub approach_speed: f32,
    pub impulse: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct JointBreak {
    pub joint: usize,
    pub user: u32,
    pub tag: u32,
    pub point: V3,
}

// ---------------------------------------------------------------------------
// Narrowphase
// ---------------------------------------------------------------------------

fn closest_point_on_segment(p: V3, a: V3, b: V3) -> V3 {
    let ab = b - a;
    let l2 = ab.len_sq();
    if l2 < 1e-12 {
        return a;
    }
    let t = ((p - a).dot(ab) / l2).clamp(0.0, 1.0);
    a + ab * t
}

fn sphere_sphere(ca: V3, ra: f32, cb: V3, rb: f32) -> Option<Manifold> {
    let d = cb - ca;
    let l = d.len();
    let pen = ra + rb - l;
    if pen <= 0.0 {
        return None;
    }
    let n = if l > 1e-6 { d * (1.0 / l) } else { V3::Y };
    Some(Manifold::one(n, ca + n * (ra - pen * 0.5), pen)?)
}

/// Normal from sphere to box.
fn sphere_box(cs: V3, rs: f32, cb: V3, rb: Quat, half: V3) -> Option<Manifold> {
    let lc = rb.inv_rotate(cs - cb);
    let cl = V3::new(lc.x.clamp(-half.x, half.x), lc.y.clamp(-half.y, half.y), lc.z.clamp(-half.z, half.z));
    let mut d = lc - cl;
    let dl = d.len();
    if dl > 1e-6 {
        let pen = rs - dl;
        if pen <= 0.0 {
            return None;
        }
        d = d * (1.0 / dl);
        let n_local = -d; // sphere -> box
        let n = rb.rotate(n_local);
        let point = cb + rb.rotate(cl);
        return Manifold::one(n, point, pen);
    }
    // Sphere centre is inside the box: push out via the nearest face.
    let dx = half.x - lc.x.abs();
    let dy = half.y - lc.y.abs();
    let dz = half.z - lc.z.abs();
    let (n_local, pen) = if dx <= dy && dx <= dz {
        (V3::new(-lc.x.signum(), 0.0, 0.0), dx + rs)
    } else if dy <= dz {
        (V3::new(0.0, -lc.y.signum(), 0.0), dy + rs)
    } else {
        (V3::new(0.0, 0.0, -lc.z.signum()), dz + rs)
    };
    let n = rb.rotate(n_local);
    let point = cs - n * rs;
    Manifold::one(n, point, pen)
}

/// Sphere vs capsule: normal from sphere to capsule.
fn sphere_capsule(cs: V3, rs: f32, cc: V3, cr: Quat, hh: f32, rc: f32) -> Option<Manifold> {
    let p0 = cc - cr.rotate(V3::Y) * hh;
    let p1 = cc + cr.rotate(V3::Y) * hh;
    let q = closest_point_on_segment(cs, p0, p1);
    sphere_sphere(cs, rs, q, rc)
}

fn seg_seg_closest(a0: V3, a1: V3, b0: V3, b1: V3) -> (V3, V3) {
    let d1 = a1 - a0;
    let d2 = b1 - b0;
    let r = a0 - b0;
    let aa = d1.dot(d1);
    let e = d2.dot(d2);
    let f = d2.dot(r);
    let (s, t);
    if aa <= 1e-10 && e <= 1e-10 {
        return (a0, b0);
    }
    if aa <= 1e-10 {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = d1.dot(r);
        if e <= 1e-10 {
            t = 0.0;
            s = (-c / aa).clamp(0.0, 1.0);
        } else {
            let b = d1.dot(d2);
            let den = aa * e - b * b;
            let mut s_n = if den.abs() > 1e-10 { ((b * f - c * e) / den).clamp(0.0, 1.0) } else { 0.0 };
            let mut t_n = (b * s_n + f) / e;
            if t_n < 0.0 {
                t_n = 0.0;
                s_n = (-c / aa).clamp(0.0, 1.0);
            } else if t_n > 1.0 {
                t_n = 1.0;
                s_n = ((b - c) / aa).clamp(0.0, 1.0);
            }
            s = s_n;
            t = t_n;
        }
    }
    (a0 + d1 * s, b0 + d2 * t)
}

fn capsule_capsule(ca: V3, ra: Quat, ha: f32, r_a: f32, cb: V3, rb: Quat, hb: f32, r_b: f32) -> Option<Manifold> {
    let a0 = ca - ra.rotate(V3::Y) * ha;
    let a1 = ca + ra.rotate(V3::Y) * ha;
    let b0 = cb - rb.rotate(V3::Y) * hb;
    let b1 = cb + rb.rotate(V3::Y) * hb;
    let (p, q) = seg_seg_closest(a0, a1, b0, b1);
    sphere_sphere(p, r_a, q, r_b)
}

fn capsule_box(cc: V3, cr: Quat, hh: f32, rc: f32, cb: V3, rb: Quat, half: V3) -> Option<Manifold> {
    let axis = cr.rotate(V3::Y) * hh;
    let mut best: Option<Manifold> = None;
    for c in [cc - axis, cc, cc + axis] {
        if let Some(m) = sphere_box(c, rc, cb, rb, half) {
            match &mut best {
                Some(b) if b.pen[0] >= m.pen[0] => {}
                _ => best = Some(m),
            }
        }
    }
    best
}

fn box_box(ca: V3, ra: Quat, ha: V3, cb: V3, rb: Quat, hb: V3) -> Option<Manifold> {
    let ax = [ra.rotate(V3::X), ra.rotate(V3::Y), ra.rotate(V3::Z)];
    let bx = [rb.rotate(V3::X), rb.rotate(V3::Y), rb.rotate(V3::Z)];
    let d = cb - ca;
    let mut best_overlap = f32::INFINITY;
    let mut best_axis = V3::ZERO;
    let mut test = |n: V3| -> bool {
        let nl = n.len();
        if nl < 1e-5 {
            return true;
        }
        let n = n * (1.0 / nl);
        let ra_e = ha.x * n.dot(ax[0]).abs() + ha.y * n.dot(ax[1]).abs() + ha.z * n.dot(ax[2]).abs();
        let rb_e = hb.x * n.dot(bx[0]).abs() + hb.y * n.dot(bx[1]).abs() + hb.z * n.dot(bx[2]).abs();
        let dist = d.dot(n).abs();
        let overlap = ra_e + rb_e - dist;
        if overlap <= 0.0 {
            return false;
        }
        if overlap < best_overlap {
            best_overlap = overlap;
            best_axis = if d.dot(n) < 0.0 { -n } else { n };
        }
        true
    };
    for n in ax.iter() {
        if !test(*n) {
            return None;
        }
    }
    for n in bx.iter() {
        if !test(*n) {
            return None;
        }
    }
    for a in ax.iter() {
        for b in bx.iter() {
            if !test(a.cross(*b)) {
                return None;
            }
        }
    }
    if best_overlap.is_infinite() {
        return None;
    }
    // Support points along the separating axis.
    let sa = V3::new(
        if ax[0].dot(best_axis) >= 0.0 { ha.x } else { -ha.x },
        if ax[1].dot(best_axis) >= 0.0 { ha.y } else { -ha.y },
        if ax[2].dot(best_axis) >= 0.0 { ha.z } else { -ha.z },
    );
    let sb = V3::new(
        if bx[0].dot(best_axis) >= 0.0 { -hb.x } else { hb.x },
        if bx[1].dot(best_axis) >= 0.0 { -hb.y } else { hb.y },
        if bx[2].dot(best_axis) >= 0.0 { -hb.z } else { hb.z },
    );
    let pa = ca + ax[0] * sa.x + ax[1] * sa.y + ax[2] * sa.z;
    let pb = cb + bx[0] * sb.x + bx[1] * sb.y + bx[2] * sb.z;
    let point = (pa + pb) * 0.5;
    Manifold::one(best_axis, point, best_overlap)
}

fn plane_sphere(n: V3, off: f32, cs: V3, rs: f32) -> Option<Manifold> {
    let sep = n.dot(cs) - off;
    let pen = rs - sep;
    if pen <= 0.0 {
        return None;
    }
    // normal from plane to sphere is +n
    Some(Manifold::one(n, cs - n * rs, pen)?)
}

fn plane_capsule(n: V3, off: f32, cc: V3, cr: Quat, hh: f32, r: f32) -> Option<Manifold> {
    let axis = cr.rotate(V3::Y) * hh;
    let mut m: Option<Manifold> = None;
    for p in [cc - axis, cc + axis] {
        if let Some(x) = plane_sphere(n, off, p, r) {
            match &mut m {
                Some(mm) if mm.count < 4 => {
                    let i = mm.count;
                    mm.points[i] = x.points[0];
                    mm.pen[i] = x.pen[0];
                    mm.count += 1;
                    if x.pen[0] > mm.pen[0] {
                        mm.pen[0] = x.pen[0];
                    }
                }
                None => m = Some(x),
                _ => {}
            }
        }
    }
    m
}

fn plane_box(n: V3, off: f32, cb: V3, rb: Quat, half: V3) -> Option<Manifold> {
    let mut points = [V3::ZERO; 4];
    let mut pens = [0.0f32; 4];
    let mut count = 0usize;
    let mut best_pen = 0.0f32;
    for sx in [-1.0f32, 1.0] {
        for sy in [-1.0f32, 1.0] {
            for sz in [-1.0f32, 1.0] {
                let p = cb + rb.rotate(V3::new(sx * half.x, sy * half.y, sz * half.z));
                let pen = off + 0.0 - n.dot(p) + 0.0;
                let pen = -(n.dot(p) - off);
                if pen > 0.0 {
                    best_pen = best_pen.max(pen);
                    if count < 4 {
                        points[count] = p;
                        pens[count] = pen;
                        count += 1;
                    } else {
                        // keep the deepest four points
                        let mut min_i = 0;
                        for i in 1..4 {
                            if pens[i] < pens[min_i] {
                                min_i = i;
                            }
                        }
                        if pen > pens[min_i] {
                            points[min_i] = p;
                            pens[min_i] = pen;
                        }
                    }
                }
            }
        }
    }
    if count == 0 || best_pen <= 0.0 {
        return None;
    }
    Some(Manifold { normal: n, points, pen: pens, count })
}

fn collide_shapes(a: &Body, b: &Body) -> Option<Manifold> {
    let ca = a.shape_center();
    let cb = b.shape_center();
    // Bounding-sphere reject is only meaningful between two bounded shapes:
    // an infinite plane has no meaningful distance to the world origin.
    if !matches!(a.shape, Shape::Plane { .. }) && !matches!(b.shape, Shape::Plane { .. }) {
        let n = a.shape.bounding_radius() + b.shape.bounding_radius();
        if (cb - ca).len_sq() > n * n + 0.01 {
            return None;
        }
    }
    use Shape::*;
    let out = match (a.shape, b.shape) {
        (Plane { normal, offset }, Plane { .. }) => None,
        (Plane { normal, offset }, Sphere { radius }) => plane_sphere(normal.normalize_or_zero(), offset, cb, radius),
        (Sphere { radius }, Plane { normal, offset }) => {
            plane_sphere(normal.normalize_or_zero(), offset, ca, radius).map(|mut m| {
                m.normal = -m.normal;
                m
            })
        }
        (Plane { normal, offset }, Box { half }) => plane_box(normal.normalize_or_zero(), offset, cb, b.rot, half),
        (Box { half }, Plane { normal, offset }) => plane_box(normal.normalize_or_zero(), offset, ca, a.rot, half).map(|mut m| {
            m.normal = -m.normal;
            m
        }),
        (Plane { normal, offset }, Capsule { radius, half_height }) => {
            plane_capsule(normal.normalize_or_zero(), offset, cb, b.rot, half_height, radius)
        }
        (Capsule { radius, half_height }, Plane { normal, offset }) => {
            plane_capsule(normal.normalize_or_zero(), offset, ca, a.rot, half_height, radius).map(|mut m| {
                m.normal = -m.normal;
                m
            })
        }
        (Sphere { radius: ra }, Sphere { radius: rb }) => sphere_sphere(ca, ra, cb, rb),
        (Sphere { radius }, Box { half }) => sphere_box(ca, radius, cb, b.rot, half),
        (Box { half }, Sphere { radius }) => sphere_box(cb, radius, ca, a.rot, half).map(|mut m| {
            m.normal = -m.normal;
            m
        }),
        (Sphere { radius }, Capsule { radius: rc, half_height }) => {
            sphere_capsule(ca, radius, cb, b.rot, half_height, rc)
        }
        (Capsule { radius: rc, half_height }, Sphere { radius }) => {
            sphere_capsule(cb, radius, ca, a.rot, half_height, rc).map(|mut m| {
                m.normal = -m.normal;
                m
            })
        }
        (Capsule { radius: ra, half_height: ha }, Capsule { radius: rb, half_height: hb }) => {
            capsule_capsule(ca, a.rot, ha, ra, cb, b.rot, hb, rb)
        }
        (Capsule { radius, half_height }, Box { half }) => capsule_box(ca, a.rot, half_height, radius, cb, b.rot, half),
        (Box { half }, Capsule { radius, half_height }) => {
            capsule_box(cb, b.rot, half_height, radius, ca, a.rot, half).map(|mut m| {
                m.normal = -m.normal;
                m
            })
        }
        (Box { half: ha }, Box { half: hb }) => box_box(ca, a.rot, ha, cb, b.rot, hb),
    };
    out
}

// ---------------------------------------------------------------------------
// Physics world
// ---------------------------------------------------------------------------

pub struct PhysicsWorld {
    pub bodies: Vec<Body>,
    pub joints: Vec<BallJoint>,
    pub events: Vec<ContactEvent>,
    pub broken_joints: Vec<JointBreak>,
    pub gravity: V3,
    pub iterations: usize,
    /// Global scale for Baumgarte bias.
    pub position_beta: f32,
    /// Penetration allowed before bias acts.
    pub slop: f32,
}

impl Default for PhysicsWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl PhysicsWorld {
    pub fn new() -> Self {
        Self {
            bodies: Vec::new(),
            joints: Vec::new(),
            events: Vec::new(),
            broken_joints: Vec::new(),
            gravity: V3::new(0.0, -9.81, 0.0),
            iterations: ITERATIONS,
            position_beta: 0.20,
            slop: 0.006,
        }
    }
    pub fn add_body(&mut self, b: Body) -> usize {
        self.bodies.push(b);
        self.bodies.len() - 1
    }
    pub fn add_plane(&mut self, normal: V3, offset: f32) -> usize {
        self.add_body(Body::new(BodyKind::Static, Shape::Plane { normal: normal.normalize_or_zero(), offset }, V3::ZERO))
    }
    pub fn remove_body(&mut self, id: usize) {
        if let Some(b) = self.bodies.get_mut(id) {
            b.enabled = false;
            b.inv_mass = 0.0;
            b.inv_inertia_local = V3::ZERO;
            b.lin_vel = V3::ZERO;
            b.ang_vel = V3::ZERO;
        }
    }
    pub fn add_ball_joint(&mut self, a: usize, b: usize, anchor_a: V3, anchor_b: V3, break_impulse: f32) -> usize {
        self.joints.push(BallJoint {
            a,
            b,
            anchor_a,
            anchor_b,
            break_impulse,
            broken: false,
            user: 0,
            tag: 0,
            accum: V3::ZERO,
        });
        self.joints.len() - 1
    }
    pub fn set_kinematic(&mut self, id: usize, pos: V3, rot: Quat, lin_vel: V3, ang_vel: V3) {
        if let Some(b) = self.bodies.get_mut(id) {
            if b.kind == BodyKind::Kinematic {
                b.pos = pos;
                b.rot = rot.normalized();
                b.lin_vel = lin_vel;
                b.ang_vel = ang_vel;
            }
        }
    }
    pub fn make_dynamic(&mut self, id: usize, mass: f32) {
        let wake = if let Some(b) = self.bodies.get_mut(id) {
            b.set_kind(BodyKind::Dynamic, mass);
            if b.kind == BodyKind::Dynamic {
                // set_kind sets kind already
            }
            b.awake = true;
            b.sleep_timer = 0.0;
            true
        } else {
            false
        };
        let _ = wake;
    }

    /// Advance the simulation by `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        self.events.clear();
        self.broken_joints.clear();
        if dt <= 0.0 {
            return;
        }
        let gravity = self.gravity;

        // 1) integrate forces (gravity + damping) for awake dynamic bodies.
        for b in self.bodies.iter_mut() {
            if !b.enabled || b.kind != BodyKind::Dynamic || !b.awake {
                continue;
            }
            b.lin_vel += gravity * (b.gravity_scale * dt);
            let ld = (1.0 - b.linear_damping * dt).clamp(0.0, 1.0);
            let ad = (1.0 - b.angular_damping * dt).clamp(0.0, 1.0);
            b.lin_vel = b.lin_vel * ld;
            b.ang_vel = b.ang_vel * ad;
            b.lin_vel = b.lin_vel.clamp_len(b.max_speed);
            b.ang_vel = b.ang_vel.clamp_len(b.max_ang_speed);
        }

        // 2) broadphase + narrowphase.
        let mut raw: Vec<RawContact> = Vec::new();
        let nb = self.bodies.len();
        for i in 0..nb {
            let a = &self.bodies[i];
            if !a.enabled || matches!(a.shape, Shape::Plane { .. }) {
                continue;
            }
            for j in (i + 1)..nb {
                let b = &self.bodies[j];
                if !b.enabled || matches!(b.shape, Shape::Plane { .. }) {
                    continue;
                }
                if (a.kind == BodyKind::Static && b.kind == BodyKind::Static)
                    || (a.kind == BodyKind::Static && b.kind == BodyKind::Kinematic)
                    || (a.kind == BodyKind::Kinematic && b.kind == BodyKind::Static)
                {
                    continue;
                }
                if a.kind == BodyKind::Dynamic && !a.awake && b.kind != BodyKind::Dynamic && !is_kinematic_pair(a, b) {
                    // Sleeping dynamic still needs contacts against moving kinematic bodies;
                    // skip only static pairs below.
                }
                if a.group != 0 && a.group == b.group {
                    continue;
                }
                // Two sleeping dynamic bodies cannot wake each other: skip them.
                if a.kind == BodyKind::Dynamic && b.kind == BodyKind::Dynamic && !a.awake && !b.awake {
                    continue;
                }
                if a.kind == BodyKind::Dynamic && !a.awake && b.kind == BodyKind::Static {
                    continue;
                }
                if b.kind == BodyKind::Dynamic && !b.awake && a.kind == BodyKind::Static {
                    continue;
                }
                let ca = a.shape_center();
                let cb = b.shape_center();
                let br = a.shape.bounding_radius() + b.shape.bounding_radius();
                if (cb - ca).len_sq() > br * br {
                    continue;
                }
                if let Some(m) = collide_shapes(a, b) {
                    let vel_diff = b.point_velocity(m.points[0] - b.pos) - a.point_velocity(m.points[0] - a.pos);
                    let approach = -vel_diff.dot(m.normal);
                    let kk = m.count.min(4);
                    raw.push(RawContact {
                        a: i,
                        b: j,
                        normal: m.normal,
                        points: m.points,
                        pen: m.pen,
                        count: kk,
                        approach,
                    });
                }
            }
        }
        // planes: pair each non-plane body with every plane body.
        for pi in 0..nb {
            if !self.bodies[pi].enabled || !matches!(self.bodies[pi].shape, Shape::Plane { .. }) {
                continue;
            }
            for bi in 0..nb {
                if bi == pi || !self.bodies[bi].enabled || matches!(self.bodies[bi].shape, Shape::Plane { .. }) {
                    continue;
                }
                let b = &self.bodies[bi];
                if b.kind == BodyKind::Static {
                    continue;
                }
                if b.kind == BodyKind::Dynamic && !b.awake {
                    continue;
                }
                if let Some(m) = collide_shapes(&self.bodies[pi], b) {
                    let vel_diff = b.point_velocity(m.points[0] - b.pos) - self.bodies[pi].point_velocity(m.points[0] - self.bodies[pi].pos);
                    let approach = -vel_diff.dot(m.normal);
                    let kk = m.count.min(4);
                    raw.push(RawContact {
                        a: pi,
                        b: bi,
                        normal: m.normal,
                        points: m.points,
                        pen: m.pen,
                        count: kk,
                        approach,
                    });
                }
            }
        }

        // Wake dynamic bodies touched by awake movers / kinematic bodies.
        for rc in raw.iter() {
            let a_dyn = self.bodies[rc.a].kind == BodyKind::Dynamic;
            let b_dyn = self.bodies[rc.b].kind == BodyKind::Dynamic;
            if a_dyn && !self.bodies[rc.a].awake && (self.bodies[rc.b].awake || self.bodies[rc.b].kind == BodyKind::Kinematic || rc.approach > 0.2) {
                self.bodies[rc.a].wake();
            }
            if b_dyn && !self.bodies[rc.b].awake && (self.bodies[rc.a].awake || self.bodies[rc.a].kind == BodyKind::Kinematic || rc.approach > 0.2) {
                self.bodies[rc.b].wake();
            }
        }

        // 3) solve joints + contacts (sequential impulses, accumulated per contact point).
        // Joint accumulators are per-step: a breakable anchor measures the impulse
        // spike of a single step (a sustained load must not accumulate forever).
        for j in self.joints.iter_mut() {
            j.accum = V3::ZERO;
        }
        let mut acc = vec![[0.0f32; 4]; raw.len()];
        let mut acct = vec![[V3::ZERO; 4]; raw.len()];
        let mut contact_total_impulse = vec![0.0f32; raw.len()];
        for _it in 0..self.iterations {
            self.solve_joints(dt);
            for (ri, rc) in raw.iter().enumerate() {
                let ia = rc.a;
                let ib = rc.b;
                let (a, b) = if ia < ib {
                    let (l, r) = self.bodies.split_at_mut(ib);
                    (&mut l[ia], &mut r[0])
                } else {
                    let (l, r) = self.bodies.split_at_mut(ia);
                    (&mut r[0], &mut l[ib])
                };
                if a.kind == BodyKind::Kinematic && b.kind == BodyKind::Kinematic {
                    continue;
                }
                let e = a.restitution.min(b.restitution);
                let mu = (a.friction * b.friction).sqrt();
                let inv_mass_sum = a.inv_mass + b.inv_mass;
                if inv_mass_sum <= 0.0 {
                    continue;
                }
                let n = rc.normal;
                for k in 0..rc.count {
                    let point = rc.points[k];
                    let ra = point - a.pos;
                    let rb = point - b.pos;
                    let va = a.lin_vel + a.ang_vel.cross(ra);
                    let vb = b.lin_vel + b.ang_vel.cross(rb);
                    let vrel = vb - va;
                    let vn = vrel.dot(n);
                    // effective mass along normal
                    let ran = ra.cross(n);
                    let rbn = rb.cross(n);
                    let kn = inv_mass_sum
                        + n.dot(a.inv_inertia_mul(ran).cross(ra) + b.inv_inertia_mul(rbn).cross(rb));
                    if kn <= 1e-9 {
                        continue;
                    }
                    let bias = (self.position_beta / dt) * (rc.pen[k] - self.slop).max(0.0);
                    let rest = if vn < -0.8 { -e * vn } else { 0.0 };
                    let mut jn = (-(1.0 - 0.0) * vn + bias + rest) / kn;
                    // e is folded through `rest`; remove the direct restitution on the normal term.
                    // (kept explicit above for readability)
                    let old = acc[ri][k];
                    let new = (old + jn).max(0.0);
                    jn = new - old;
                    acc[ri][k] = new;
                    contact_total_impulse[ri] += jn.max(0.0);
                    if jn != 0.0 {
                        let j = n * jn;
                        a.apply_impulse(-j, ra);
                        b.apply_impulse(j, rb);
                    }
                    // friction
                    let va2 = a.lin_vel + a.ang_vel.cross(ra);
                    let vb2 = b.lin_vel + b.ang_vel.cross(rb);
                    let vr2 = vb2 - va2;
                    let vt = vr2 - n * vr2.dot(n);
                    let vtl = vt.len();
                    if vtl > 1e-5 {
                        let t = vt * (1.0 / vtl);
                        let rat = ra.cross(t);
                        let rbt = rb.cross(t);
                        let kt = inv_mass_sum
                            + t.dot(a.inv_inertia_mul(rat).cross(ra) + b.inv_inertia_mul(rbt).cross(rb));
                        if kt > 1e-9 {
                            let jt = -vtl / kt;
                            let old_t = acct[ri][k];
                            let mut new_t = old_t + t * jt;
                            let max_f = mu * acc[ri][k];
                            let nl = new_t.len();
                            if nl > max_f && nl > 1e-8 {
                                new_t = new_t * (max_f / nl);
                            }
                            let d = new_t - old_t;
                            acct[ri][k] = new_t;
                            if d.len_sq() > 0.0 {
                                a.apply_impulse(-d, ra);
                                b.apply_impulse(d, rb);
                            }
                        }
                    } else {
                        acct[ri][k] = V3::ZERO;
                    }
                }
            }
        }
        // 4) emit events.
        for (ri, rc) in raw.iter().enumerate() {
            if rc.approach > 0.15 || contact_total_impulse[ri] > 0.0 {
                self.events.push(ContactEvent {
                    a: rc.a,
                    b: rc.b,
                    normal: rc.normal,
                    point: rc.points[0],
                    approach_speed: rc.approach.max(0.0),
                    impulse: contact_total_impulse[ri],
                });
            }
        }

        // 5) integrate positions for awake dynamic bodies.
        for b in self.bodies.iter_mut() {
            if !b.enabled || b.kind != BodyKind::Dynamic || !b.awake {
                continue;
            }
            b.pos += b.lin_vel * dt;
            let w = b.ang_vel;
            if w.len_sq() > 1e-12 {
                let dq = Quat { x: w.x, y: w.y, z: w.z, w: 0.0 } * b.rot;
                b.rot = Quat {
                    x: b.rot.x + 0.5 * dq.x * dt,
                    y: b.rot.y + 0.5 * dq.y * dt,
                    z: b.rot.z + 0.5 * dq.z * dt,
                    w: b.rot.w + 0.5 * dq.w * dt,
                }
                .normalized();
            }
        }

        // 6) sleeping.
        for b in self.bodies.iter_mut() {
            if !b.enabled || b.kind != BodyKind::Dynamic || !b.awake {
                continue;
            }
            let slow = b.lin_vel.len_sq() < 0.0225 && b.ang_vel.len_sq() < 0.09;
            if slow {
                b.sleep_timer += dt;
                if b.sleep_timer > 0.7 {
                    b.awake = false;
                    b.lin_vel = V3::ZERO;
                    b.ang_vel = V3::ZERO;
                }
            } else {
                b.sleep_timer = 0.0;
            }
        }
        let _ = nb;
    }

    fn solve_joints(&mut self, dt: f32) {
        let n = self.joints.len();
        for ji in 0..n {
            let mut j = self.joints[ji];
            if j.broken {
                continue;
            }
            let (ia, ib) = (j.a, j.b);
            if ia >= self.bodies.len() || ib >= self.bodies.len() || ia == ib {
                continue;
            }
            if !self.bodies[ia].enabled || !self.bodies[ib].enabled {
                continue;
            }
            let both_static = self.bodies[ia].inv_mass <= 0.0 && self.bodies[ib].inv_mass <= 0.0;
            if both_static {
                continue;
            }
            // Joints between bodies that are all asleep/static stay dormant (no wake-up).
            let a_dormant = self.bodies[ia].kind != BodyKind::Dynamic || !self.bodies[ia].awake;
            let b_dormant = self.bodies[ib].kind != BodyKind::Dynamic || !self.bodies[ib].awake;
            if a_dormant && b_dormant {
                continue;
            }
            // Solve along 3 world axes, sequentially.
            for axis_i in 0..3 {
                let axis = match axis_i {
                    0 => V3::X,
                    1 => V3::Y,
                    _ => V3::Z,
                };
                let (a, b) = if ia < ib {
                    let (l, r) = self.bodies.split_at_mut(ib);
                    (&mut l[ia], &mut r[0])
                } else {
                    let (l, r) = self.bodies.split_at_mut(ia);
                    (&mut r[0], &mut l[ib])
                };
                let pa = a.pos + a.rot.rotate(j.anchor_a);
                let pb = b.pos + b.rot.rotate(j.anchor_b);
                let ra = pa - a.pos;
                let rb = pb - b.pos;
                let va = a.lin_vel + a.ang_vel.cross(ra);
                let vb = b.lin_vel + b.ang_vel.cross(rb);
                let c = pb - pa;
                let cdot = (vb - va).dot(axis);
                let bias = (0.2 / dt) * c.dot(axis);
                let inv_sum = a.inv_mass + b.inv_mass;
                let rax = ra.cross(axis);
                let rbx = rb.cross(axis);
                let k = inv_sum + axis.dot(a.inv_inertia_mul(rax).cross(ra) + b.inv_inertia_mul(rbx).cross(rb));
                if k <= 1e-9 {
                    continue;
                }
                let lambda = -(cdot + bias) / k;
                let imp = axis * lambda;
                a.apply_impulse(-imp, ra);
                b.apply_impulse(imp, rb);
                j.accum += imp;
            }
            if j.break_impulse > 0.0 && j.accum.len() > j.break_impulse {
                j.broken = true;
                let p = self.bodies[ia].pos + self.bodies[ia].rot.rotate(j.anchor_a);
                self.broken_joints.push(JointBreak { joint: ji, user: j.user, tag: j.tag, point: p });
                if let Some(b) = self.bodies.get_mut(ib) {
                    b.wake();
                }
                if let Some(a) = self.bodies.get_mut(ia) {
                    a.wake();
                }
            }
            self.joints[ji] = j;
        }
    }
}

fn is_kinematic_pair(a: &Body, b: &Body) -> bool {
    a.kind == BodyKind::Kinematic && b.kind == BodyKind::Kinematic
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sphere_falls_on_ground() {
        let mut w = PhysicsWorld::new();
        w.add_plane(V3::Y, 0.0);
        let b = Body::new(BodyKind::Dynamic, Shape::Sphere { radius: 0.5 }, V3::new(0.0, 3.0, 0.0)).with_mass(1.0);
        let id = w.add_body(b);
        for _ in 0..360 {
            w.step(1.0 / 60.0);
        }
        let p = w.bodies[id].pos;
        assert!(p.y > 0.42 && p.y < 0.62, "sphere rest y={}", p.y);
        assert!(w.bodies[id].lin_vel.len() < 0.2);
    }

    #[test]
    fn box_rests_on_plane_and_sleeps() {
        let mut w = PhysicsWorld::new();
        w.add_plane(V3::Y, 0.0);
        let b = Body::new(BodyKind::Dynamic, Shape::Box { half: V3::new(0.5, 0.25, 0.4) }, V3::new(0.0, 2.0, 0.0)).with_mass(10.0);
        let id = w.add_body(b);
        for _ in 0..600 {
            w.step(1.0 / 60.0);
        }
        let y = w.bodies[id].pos.y;
        assert!(y > 0.2 && y < 0.34, "box rest y={}", y);
        assert!(!w.bodies[id].awake || w.bodies[id].lin_vel.len() < 0.05);
    }

    #[test]
    fn kinematic_sphere_pushes_dynamic() {
        let mut w = PhysicsWorld::new();
        let mover = w.add_body(Body::new(BodyKind::Kinematic, Shape::Sphere { radius: 0.5 }, V3::new(-2.0, 1.0, 0.0)));
        let target = w.add_body(Body::new(BodyKind::Dynamic, Shape::Sphere { radius: 0.5 }, V3::new(0.0, 1.0, 0.0)).with_mass(1.0));
        w.bodies[target].gravity_scale = 0.0;
        let mut saw_event = false;
        for i in 0..120 {
            let x = -2.0 + i as f32 * 0.05;
            w.set_kinematic(mover, V3::new(x, 1.0, 0.0), Quat::IDENTITY, V3::new(3.0, 0.0, 0.0), V3::ZERO);
            w.step(1.0 / 60.0);
            if w.events.iter().any(|e| e.a == mover || e.b == mover) {
                saw_event = true;
            }
        }
        assert!(w.bodies[target].pos.x > 0.2, "pushed x={}", w.bodies[target].pos.x);
        assert!(saw_event, "contact event expected");
    }

    #[test]
    fn ball_joint_holds_chain() {
        let mut w = PhysicsWorld::new();
        w.gravity = V3::new(0.0, -9.81, 0.0);
        let top = w.add_body(Body::new(BodyKind::Static, Shape::Sphere { radius: 0.1 }, V3::new(0.0, 3.0, 0.0)));
        let a = w.add_body(Body::new(BodyKind::Dynamic, Shape::Sphere { radius: 0.2 }, V3::new(0.5, 3.0, 0.0)).with_mass(1.0));
        let b = w.add_body(Body::new(BodyKind::Dynamic, Shape::Sphere { radius: 0.2 }, V3::new(1.0, 3.0, 0.0)).with_mass(1.0));
        w.add_ball_joint(top, a, V3::new(0.5, 0.0, 0.0), V3::ZERO, 0.0);
        w.add_ball_joint(a, b, V3::new(0.5, 0.0, 0.0), V3::ZERO, 0.0);
        for _ in 0..180 {
            w.step(1.0 / 60.0);
        }
        let da = (w.bodies[a].pos - V3::new(0.0, 3.0, 0.0)).len();
        let db = (w.bodies[b].pos - w.bodies[a].pos).len();
        assert!((da - 0.5).abs() < 0.15, "chain link1={}", da);
        assert!((db - 0.5).abs() < 0.2, "chain link2={}", db);
    }

    #[test]
    fn breakable_joint_breaks() {
        let mut w = PhysicsWorld::new();
        let top = w.add_body(Body::new(BodyKind::Static, Shape::Sphere { radius: 0.1 }, V3::new(0.0, 3.0, 0.0)));
        let a = w.add_body(Body::new(BodyKind::Dynamic, Shape::Sphere { radius: 0.2 }, V3::new(0.5, 3.0, 0.0)).with_mass(1.0));
        let ji = w.add_ball_joint(top, a, V3::new(0.5, 0.0, 0.0), V3::ZERO, 0.5);
        w.bodies[a].lin_vel = V3::new(0.0, -12.0, 0.0);
        let mut broke = false;
        for _ in 0..60 {
            w.step(1.0 / 60.0);
            if w.joints[ji].broken {
                broke = true;
            }
        }
        assert!(broke && w.joints[ji].broken, "joint should break");
        assert!(!w.bodies[a].awake || w.bodies[a].lin_vel.len() > 0.1 || w.bodies[a].pos.y < 2.5);
    }

    #[test]
    fn kinematic_kinematic_overlap_event() {
        let mut w = PhysicsWorld::new();
        let a = w.add_body(Body::new(BodyKind::Kinematic, Shape::Box { half: V3::splat(1.0) }, V3::new(0.0, 1.0, 0.0)));
        let b = w.add_body(Body::new(BodyKind::Kinematic, Shape::Box { half: V3::splat(1.0) }, V3::new(1.2, 1.0, 0.0)));
        w.bodies[a].lin_vel = V3::new(4.0, 0.0, 0.0);
        w.step(1.0 / 60.0);
        assert!(w.events.iter().any(|e| (e.a == a && e.b == b) && e.approach_speed > 1.0), "events={:?}", w.events);
    }

    #[test]
    fn sphere_falls_on_plane_far_from_origin() {
        // Regression: the plane broadphase must not depend on distance to the origin.
        let mut w = PhysicsWorld::new();
        w.add_plane(V3::Y, 0.0);
        let b = Body::new(BodyKind::Dynamic, Shape::Capsule { radius: 0.1, half_height: 0.2 }, V3::new(24.0, 3.0, -31.0)).with_mass(20.0);
        let id = w.add_body(b);
        for _ in 0..420 {
            w.step(1.0 / 60.0);
        }
        let p = w.bodies[id].pos;
        assert!((p.y - 0.3).abs() < 0.12, "capsule rest y={}", p.y);
        assert!(!w.bodies[id].awake || w.bodies[id].lin_vel.len() < 0.1);
    }

    #[test]
    fn anchored_pole_does_not_break_under_gravity() {
        let mut w = PhysicsWorld::new();
        w.add_plane(V3::Y, 0.0);
        let mut anchor = w.add_body(Body::new(BodyKind::Static, Shape::Sphere { radius: 0.08 }, V3::new(5.0, 0.24, 5.0)));
        let mut pole = Body::new(BodyKind::Dynamic, Shape::Box { half: V3::new(0.19, 2.78, 0.19) }, V3::new(5.0, 3.0, 5.0)).with_mass(150.0);
        pole.awake = false;
        pole.sleep_timer = 1.0;
        // Anchor marker and its prop share a private collision group so the
        // anchor collider never collides with the prop it pins.
        pole.group = 0xFFFF_0000;
        let b = w.add_body(pole);
        w.bodies[anchor].group = 0xFFFF_0000;
        let _ = &mut anchor;
        let ji = w.add_ball_joint(anchor, b, V3::ZERO, V3::new(0.0, -2.76, 0.0), 520.0);
        let mut first_broken = 0usize;
        for s in 0..900 {
            w.step(1.0 / 60.0);
            if w.joints[ji].broken && first_broken == 0 {
                first_broken = s + 1;
                println!("DBG broke at step {} pos={:?} awake={} events={}", s + 1, w.bodies[b].pos, w.bodies[b].awake, w.events.len());
            }
            if s < 4 {
                println!("DBG step {} pos={:?} lin={:?} ang={:?} awake={} accum={:?}", s + 1, w.bodies[b].pos, w.bodies[b].lin_vel, w.bodies[b].ang_vel, w.bodies[b].awake, w.joints[ji].accum);
            }
        }
        assert!(!w.joints[ji].broken, "pole anchor snapped without an impact (step {})", first_broken);
        assert!((w.bodies[b].pos.x - 5.0).abs() < 0.25 && w.bodies[b].pos.y > 2.0, "pole drifted: {:?}", w.bodies[b].pos);
    }

    #[test]
    fn anchored_pole_breaks_and_topples() {
        let mut w = PhysicsWorld::new();
        w.add_plane(V3::Y, 0.0);
        let anchor = w.add_body(Body::new(BodyKind::Static, Shape::Sphere { radius: 0.08 }, V3::new(5.0, 0.24, 5.0)));
        let mut pole = Body::new(BodyKind::Dynamic, Shape::Box { half: V3::new(0.19, 2.78, 0.19) }, V3::new(5.0, 3.0, 5.0)).with_mass(150.0);
        pole.friction = 0.62;
        pole.restitution = 0.08;
        pole.linear_damping = 0.12;
        pole.angular_damping = 0.35;
        pole.group = 0xFFFF_0000;
        let b = w.add_body(pole);
        w.bodies[anchor].group = 0xFFFF_0000;
        let ji = w.add_ball_joint(anchor, b, V3::ZERO, V3::new(0.0, -2.76, 0.0), 400.0);
        // Hit near the top like a scooter ram.
        w.bodies[b].wake();
        w.bodies[b].apply_impulse(V3::new(0.0, 0.0, 150.0 * 9.0), V3::new(0.0, 2.0, 0.0));
        let mut broke = false;
        for _ in 0..180 {
            w.step(1.0 / 60.0);
            if w.joints[ji].broken {
                broke = true;
                break;
            }
        }
        for _ in 0..180 {
            w.step(1.0 / 60.0);
        }
        let up = w.bodies[b].rot.rotate(V3::Y);
        let tilt = up.y.clamp(-1.0, 1.0).acos().to_degrees();
        assert!(broke, "anchor did not snap");
        assert!(tilt > 65.0, "pole did not topple: tilt {} deg pos {:?} vel {:?}", tilt, w.bodies[b].pos, w.bodies[b].lin_vel);
    }

    #[test]
    fn euler_roundtrip() {
        let r = V3::new(0.3, -0.7, 1.1);
        let q = Quat::euler_xyz(r);
        let r2 = q.to_euler_xyz();
        let v = V3::new(1.0, 2.0, -3.0);
        let a = q.rotate(v);
        let b = Quat::euler_xyz(r2).rotate(v);
        assert!((a - b).len() < 1e-3, "a={:?} b={:?}", a, b);
    }
}
