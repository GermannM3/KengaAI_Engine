//! KengaAI Particles: a small, dependency-free CPU particle system.
//!
//! - [`ParticleSystem`] owns a fixed-capacity pool of [`Particle`]s;
//! - [`ParticleSystem::emit`] adds one particle, [`ParticleSystem::burst`] spawns a
//!   deterministic radial burst (xorshift RNG, same seed → same particles);
//! - [`ParticleSystem::update`] integrates velocity with gravity and drag, ages
//!   particles and removes dead ones;
//! - [`ParticleSystem::instances`] returns render-ready [`ParticleInstance`]s with
//!   size and colour interpolated over the particle lifetime.
//!
//! The renderer draws each instance as a camera-facing additive billboard.

/// One simulated particle.
#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub age: f32,
    pub life: f32,
    pub size0: f32,
    pub size1: f32,
    pub color0: [f32; 4],
    pub color1: [f32; 4],
    /// Vertical acceleration (m/s²); negative pulls down, positive lifts (smoke).
    pub gravity: f32,
    /// Exponential velocity damping per second (0 = none).
    pub drag: f32,
    /// Particle atlas cell (`u16::MAX` = procedural radial sprite; default 0).
    pub cell: u16,
}

impl Particle {
    /// Convenience constructor: starts at `pos` with velocity `vel`, lives `life`
    /// seconds, grows from `size0` to `size1`, fades `color0` → `color1`.
    pub fn new(pos: [f32; 3], vel: [f32; 3], life: f32, size0: f32, size1: f32, color0: [f32; 4], color1: [f32; 4]) -> Self {
        Self {
            pos,
            vel,
            age: 0.0,
            life: life.max(0.0),
            size0,
            size1,
            color0,
            color1,
            gravity: 0.0,
            drag: 0.0,
            cell: 0,
        }
    }

    pub fn with_gravity(mut self, g: f32) -> Self {
        self.gravity = g;
        self
    }

    pub fn with_drag(mut self, drag: f32) -> Self {
        self.drag = drag;
        self
    }

    /// Draw this particle with the given atlas cell (`u16::MAX` = procedural sprite).
    pub fn with_cell(mut self, cell: u16) -> Self {
        self.cell = cell;
        self
    }

    /// Normalised age 0..1.
    pub fn t(&self) -> f32 {
        if self.life <= 1e-6 {
            1.0
        } else {
            (self.age / self.life).clamp(0.0, 1.0)
        }
    }

    pub fn is_alive(&self) -> bool {
        self.age < self.life
    }
}

/// Render-ready particle instance (billboard centre, world size, RGBA colour, atlas cell).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleInstance {
    pub pos: [f32; 3],
    pub size: f32,
    pub color: [f32; 4],
    /// Atlas cell chosen when the particle was emitted (see [`Particle::with_cell`]).
    pub cell: u16,
}

/// Fixed-capacity particle pool with a deterministic xorshift RNG for bursts.
#[derive(Clone)]
pub struct ParticleSystem {
    pub particles: Vec<Particle>,
    pub capacity: usize,
    rng: u32,
}

impl ParticleSystem {
    pub fn new(capacity: usize) -> Self {
        Self {
            particles: Vec::with_capacity(capacity),
            capacity,
            rng: 0x9E37_79B9,
        }
    }

    pub fn len(&self) -> usize {
        self.particles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.particles.is_empty()
    }

    pub fn clear(&mut self) {
        self.particles.clear();
    }

    /// Seed the burst RNG (deterministic bursts: same seed → same directions).
    pub fn set_seed(&mut self, seed: u32) {
        self.rng = if seed == 0 { 0x9E37_79B9 } else { seed };
    }

    /// Next deterministic float in `[0, 1)`.
    pub fn rng_next(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / 16_777_216.0
    }

    /// Add a particle; returns `false` when the pool is full.
    pub fn emit(&mut self, p: Particle) -> bool {
        if self.particles.len() >= self.capacity || p.life <= 0.0 {
            return false;
        }
        self.particles.push(p);
        true
    }

    /// Spawn `count` particles in a sphere around `pos` with speeds `speed_min..speed_max`.
    /// Colours/sizes are interpolated per particle; returns the number actually emitted.
    #[allow(clippy::too_many_arguments)]
    pub fn burst(
        &mut self,
        pos: [f32; 3],
        count: usize,
        speed_min: f32,
        speed_max: f32,
        life_min: f32,
        life_max: f32,
        size0: f32,
        size1: f32,
        color0: [f32; 4],
        color1: [f32; 4],
        gravity: f32,
        drag: f32,
    ) -> usize {
        self.burst_cell(
            pos, count, speed_min, speed_max, life_min, life_max, size0, size1, color0, color1, gravity, drag, 0,
        )
    }

    /// Like [`ParticleSystem::burst`], assigning every spawned particle the atlas `cell`.
    #[allow(clippy::too_many_arguments)]
    pub fn burst_cell(
        &mut self,
        pos: [f32; 3],
        count: usize,
        speed_min: f32,
        speed_max: f32,
        life_min: f32,
        life_max: f32,
        size0: f32,
        size1: f32,
        color0: [f32; 4],
        color1: [f32; 4],
        gravity: f32,
        drag: f32,
        cell: u16,
    ) -> usize {
        let mut emitted = 0;
        for _ in 0..count {
            // Uniform direction on the sphere (z = 2u-1, phi = 2πv).
            let z = self.rng_next() * 2.0 - 1.0;
            let phi = self.rng_next() * std::f32::consts::TAU;
            let r = (1.0 - z * z).max(0.0).sqrt();
            let dir = [r * phi.cos(), z, r * phi.sin()];
            let speed = speed_min + (speed_max - speed_min) * self.rng_next();
            let life = life_min + (life_max - life_min) * self.rng_next();
            let p = Particle::new(
                pos,
                [dir[0] * speed, dir[1] * speed, dir[2] * speed],
                life,
                size0,
                size1,
                color0,
                color1,
            )
            .with_gravity(gravity)
            .with_drag(drag)
            .with_cell(cell);
            if self.emit(p) {
                emitted += 1;
            }
        }
        emitted
    }

    /// Integrate all particles by `dt` seconds and drop the dead ones.
    pub fn update(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        for p in &mut self.particles {
            p.age += dt;
            p.vel[1] += p.gravity * dt;
            if p.drag > 0.0 {
                let k = (-p.drag * dt).exp();
                p.vel[0] *= k;
                p.vel[1] *= k;
                p.vel[2] *= k;
            }
            p.pos[0] += p.vel[0] * dt;
            p.pos[1] += p.vel[1] * dt;
            p.pos[2] += p.vel[2] * dt;
        }
        self.particles.retain(|p| p.is_alive());
    }

    /// Render-ready instances: size and colour interpolated over the lifetime.
    pub fn instances(&self) -> Vec<ParticleInstance> {
        self.particles
            .iter()
            .map(|p| {
                let t = p.t();
                let mix = |a: [f32; 4], b: [f32; 4]| -> [f32; 4] {
                    [
                        a[0] + (b[0] - a[0]) * t,
                        a[1] + (b[1] - a[1]) * t,
                        a[2] + (b[2] - a[2]) * t,
                        a[3] + (b[3] - a[3]) * t,
                    ]
                };
                ParticleInstance {
                    pos: p.pos,
                    size: p.size0 + (p.size1 - p.size0) * t,
                    color: mix(p.color0, p.color1),
                    cell: p.cell,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spark(pos: [f32; 3], vel: [f32; 3], life: f32) -> Particle {
        Particle::new(pos, vel, life, 0.2, 0.0, [1.0, 0.8, 0.2, 1.0], [1.0, 0.2, 0.0, 0.0])
    }

    #[test]
    fn emit_update_and_lifetime() {
        let mut sys = ParticleSystem::new(4);
        assert!(sys.is_empty());
        assert!(sys.emit(spark([0.0; 3], [0.0, 0.0, 0.0], 0.5)));
        assert_eq!(sys.len(), 1);
        sys.update(0.25);
        assert_eq!(sys.len(), 1);
        assert!((sys.particles[0].age - 0.25).abs() < 1e-5);
        sys.update(0.30);
        assert!(sys.is_empty(), "particle must die after its lifetime");
        // Zero-life particles are rejected; capacity is enforced.
        assert!(!sys.emit(spark([0.0; 3], [0.0; 3], 0.0)));
        for _ in 0..6 {
            sys.emit(spark([0.0; 3], [0.0; 3], 1.0));
        }
        assert_eq!(sys.len(), 4);
    }

    #[test]
    fn gravity_and_drag_integration() {
        let mut sys = ParticleSystem::new(8);
        // Upward launch with gravity: velocity decreases, position rises then falls.
        sys.emit(spark([0.0, 0.0, 0.0], [0.0, 10.0, 0.0], 5.0).with_gravity(-10.0));
        sys.update(0.5);
        let p = &sys.particles[0];
        assert!((p.vel[1] - 5.0).abs() < 1e-4, "vy after 0.5 s: {}", p.vel[1]);
        // Semi-implicit Euler: position integrates the already-updated velocity.
        assert!((p.pos[1] - 2.5).abs() < 1e-3, "y after 0.5 s: {}", p.pos[1]);
        // Drag decays horizontal velocity exponentially.
        sys.clear();
        sys.emit(spark([0.0; 3], [10.0, 0.0, 0.0], 5.0).with_drag(2.0));
        sys.update(0.5);
        let p = &sys.particles[0];
        assert!((p.vel[0] - 10.0 * (-1.0f32).exp()).abs() < 1e-3, "vx with drag: {}", p.vel[0]);
        assert!(p.pos[0] > 0.0 && p.pos[0] < 5.0);
    }

    #[test]
    fn burst_is_deterministic_and_capacity_limited() {
        let mut a = ParticleSystem::new(64);
        let mut b = ParticleSystem::new(64);
        a.set_seed(12345);
        b.set_seed(12345);
        let na = a.burst([1.0, 2.0, 3.0], 20, 2.0, 6.0, 0.4, 1.0, 0.1, 0.0, [1.0; 4], [0.0; 4], -9.0, 1.0);
        let nb = b.burst([1.0, 2.0, 3.0], 20, 2.0, 6.0, 0.4, 1.0, 0.1, 0.0, [1.0; 4], [0.0; 4], -9.0, 1.0);
        assert_eq!(na, 20);
        assert_eq!(nb, 20);
        for i in 0..20 {
            assert_eq!(a.particles[i].vel, b.particles[i].vel, "burst must be deterministic");
            let sp = (a.particles[i].vel[0].powi(2) + a.particles[i].vel[1].powi(2) + a.particles[i].vel[2].powi(2)).sqrt();
            assert!(sp >= 2.0 - 1e-4 && sp <= 6.0 + 1e-4, "speed in range: {}", sp);
            assert!(a.particles[i].life >= 0.4 - 1e-5 && a.particles[i].life <= 1.0 + 1e-5);
        }
        // Burst into a nearly full pool emits only the free slots.
        let mut small = ParticleSystem::new(5);
        let n = small.burst([0.0; 3], 12, 1.0, 2.0, 1.0, 1.0, 0.1, 0.0, [1.0; 4], [0.0; 4], 0.0, 0.0);
        assert_eq!(n, 5);
        assert_eq!(small.len(), 5);
    }

    #[test]
    fn instances_interpolate_size_and_colour() {
        let mut sys = ParticleSystem::new(4);
        sys.emit(spark([0.0; 3], [0.0; 3], 1.0));
        sys.update(0.5);
        let inst = sys.instances();
        assert_eq!(inst.len(), 1);
        assert!((inst[0].size - 0.1).abs() < 1e-4, "size mid-life: {}", inst[0].size);
        assert!((inst[0].color[0] - 1.0).abs() < 1e-4);
        assert!((inst[0].color[1] - 0.5).abs() < 1e-3, "green mid-life: {}", inst[0].color[1]);
        assert!((inst[0].color[3] - 0.5).abs() < 1e-3, "alpha mid-life: {}", inst[0].color[3]);
        assert_eq!(inst[0].pos, [0.0; 3]);
        assert_eq!(inst[0].cell, 0, "default cell is 0");
    }

    #[test]
    fn atlas_cell_propagates_to_instances() {
        let mut sys = ParticleSystem::new(8);
        let p = spark([0.0; 3], [0.0; 3], 1.0);
        assert_eq!(p.cell, 0);
        assert_eq!(p.with_cell(5).cell, 5);
        sys.emit(spark([0.0; 3], [0.0; 3], 1.0).with_cell(3));
        sys.emit(spark([0.0; 3], [0.0; 3], 1.0).with_cell(u16::MAX));
        let n = sys.burst_cell([0.0; 3], 3, 1.0, 2.0, 0.5, 1.0, 0.1, 0.0, [1.0; 4], [0.0; 4], 0.0, 0.0, 9);
        assert_eq!(n, 3);
        let inst = sys.instances();
        assert_eq!(inst.len(), 5);
        assert_eq!(inst[0].cell, 3);
        assert_eq!(inst[1].cell, u16::MAX);
        for i in 2..5 {
            assert_eq!(inst[i].cell, 9, "burst_cell assigns the cell to every particle");
        }
        // Plain `burst` keeps the default cell 0.
        let mut plain = ParticleSystem::new(2);
        plain.burst([0.0; 3], 2, 1.0, 2.0, 0.5, 1.0, 0.1, 0.0, [1.0; 4], [0.0; 4], 0.0, 0.0);
        assert!(plain.instances().iter().all(|i| i.cell == 0));
    }
}
