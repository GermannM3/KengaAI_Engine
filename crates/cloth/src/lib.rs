//! KengaAI Cloth: a small deterministic verlet cloth grid for capes, skirts and flags.
//!
//! - top row is pinned to caller-provided world anchors (shoulders);
//! - structural, shear and bend distance constraints keep the cloth inextensible;
//! - gravity, damping, wind and simple sphere colliders (body capsules) + floor;
//! - [`Cloth::mesh`] builds an `engine_core::Mesh` (positions, normals, UVs)
//!   that a renderer can draw (and re-upload every frame for dynamic cloth).

use engine_core::Mesh;

#[derive(Clone, Copy, Debug)]
pub struct ClothConfig {
    pub cols: usize,
    pub rows: usize,
    /// Rest distance between neighbouring particles (metres).
    pub spacing: f32,
    /// Velocity kept per step (0.98 = light air drag).
    pub damping: f32,
    /// Gravity acceleration (m/s²).
    pub gravity: f32,
    /// Constraint solver iterations per substep.
    pub iterations: usize,
    /// Normalised constraint stiffness (1 = rigid).
    pub stiffness: f32,
    /// Multiplier for the caller's wind vector.
    pub wind: f32,
}

impl Default for ClothConfig {
    fn default() -> Self {
        Self {
            cols: 7,
            rows: 10,
            spacing: 0.085,
            damping: 0.985,
            gravity: 6.5,
            iterations: 8,
            stiffness: 0.85,
            wind: 1.0,
        }
    }
}

#[derive(Clone)]
pub struct Cloth {
    pub cfg: ClothConfig,
    pub pos: Vec<[f32; 3]>,
    pub prev: Vec<[f32; 3]>,
    /// Last anchors applied to the top row (len = cols).
    pub anchors: Vec<[f32; 3]>,
    pub inited: bool,
    pub time: f32,
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

impl Cloth {
    pub fn new(cfg: ClothConfig) -> Self {
        let cfg = ClothConfig {
            cols: cfg.cols.max(2),
            rows: cfg.rows.max(2),
            spacing: cfg.spacing.max(0.01),
            damping: cfg.damping.clamp(0.5, 1.0),
            gravity: cfg.gravity,
            iterations: cfg.iterations.clamp(1, 32),
            stiffness: cfg.stiffness.clamp(0.05, 1.0),
            wind: cfg.wind,
        };
        let n = cfg.cols * cfg.rows;
        Self {
            anchors: vec![[0.0; 3]; cfg.cols],
            pos: vec![[0.0; 3]; n],
            prev: vec![[0.0; 3]; n],
            cfg,
            inited: false,
            time: 0.0,
        }
    }

    pub fn particle_count(&self) -> usize {
        self.cfg.cols * self.cfg.rows
    }

    #[inline]
    pub fn idx(&self, col: usize, row: usize) -> usize {
        row * self.cfg.cols + col
    }

    /// Forget the current shape: the next step lays the cloth out from the anchors.
    pub fn reset(&mut self) {
        self.inited = false;
    }

    fn init_from_anchors(&mut self, anchors: &[[f32; 3]]) {
        let (cols, rows, sp) = (self.cfg.cols, self.cfg.rows, self.cfg.spacing);
        for c in 0..cols {
            let a = anchors.get(c).copied().unwrap_or([0.0; 3]);
            self.anchors[c] = a;
            for r in 0..rows {
                let i = self.idx(c, r);
                let p = [a[0], a[1] - r as f32 * sp, a[2] + 0.005 * r as f32];
                self.pos[i] = p;
                self.prev[i] = p;
            }
        }
        self.inited = true;
    }

    fn solve_distance(&mut self, a: usize, b: usize, rest: f32, cols: usize, k_mul: f32) {
        let pa = self.pos[a];
        let pb = self.pos[b];
        let d = dist(pa, pb);
        if d < 1e-6 {
            return;
        }
        let diff = (d - rest) / d * self.cfg.stiffness * k_mul;
        let pin_a = a / cols == 0; // top row is pinned
        let pin_b = b / cols == 0;
        let (wa, wb) = match (pin_a, pin_b) {
            (true, true) => return,
            (true, false) => (0.0, 1.0),
            (false, true) => (1.0, 0.0),
            _ => (0.5, 0.5),
        };
        let dx = pb[0] - pa[0];
        let dy = pb[1] - pa[1];
        let dz = pb[2] - pa[2];
        if wa > 0.0 {
            let p = &mut self.pos[a];
            p[0] += dx * diff * wa;
            p[1] += dy * diff * wa;
            p[2] += dz * diff * wa;
        }
        if wb > 0.0 {
            let p = &mut self.pos[b];
            p[0] -= dx * diff * wb;
            p[1] -= dy * diff * wb;
            p[2] -= dz * diff * wb;
        }
    }

    /// Advance the simulation.
    /// `anchors` — world positions for the top-row particles (len >= cols).
    /// `wind` — acceleration-like wind vector (m/s²).
    /// `colliders` — spheres `(center, radius)` the cloth cannot enter (hero body).
    pub fn step(
        &mut self,
        dt: f32,
        anchors: &[[f32; 3]],
        wind: [f32; 3],
        colliders: &[([f32; 3], f32)],
        floor_y: f32,
    ) {
        let dt = dt.clamp(0.0, 0.05);
        if dt <= 1e-6 {
            return;
        }
        if !self.inited || anchors.len() < self.cfg.cols {
            if anchors.len() >= self.cfg.cols {
                self.init_from_anchors(anchors);
            } else {
                return;
            }
        }
        self.time += dt;
        let (cols, rows, sp, damp, g, iters) = (
            self.cfg.cols,
            self.cfg.rows,
            self.cfg.spacing,
            self.cfg.damping,
            self.cfg.gravity,
            self.cfg.iterations,
        );
        // Substep for stability (max ~1/90 s).
        let sub = ((dt / 0.011).ceil() as usize).clamp(1, 3);
        let h = dt / sub as f32;
        let w = [
            wind[0] * self.cfg.wind,
            wind[1] * self.cfg.wind,
            wind[2] * self.cfg.wind,
        ];
        let n = self.particle_count();
        for _ in 0..sub {
            for r in 0..rows {
                for c in 0..cols {
                    let i = r * cols + c;
                    if r == 0 {
                        let a = anchors[c];
                        self.pos[i] = a;
                        self.prev[i] = a;
                        continue;
                    }
                    let p = self.pos[i];
                    let q = self.prev[i];
                    let turb = 0.6 + 0.4 * ((self.time * 2.1 + c as f32 * 0.7 + r as f32 * 0.35).sin());
                    let ax = w[0] * turb;
                    let ay = -g + w[1] * turb;
                    let az = w[2] * turb;
                    let nx = p[0] + (p[0] - q[0]) * damp + ax * h * h;
                    let ny = p[1] + (p[1] - q[1]) * damp + ay * h * h;
                    let nz = p[2] + (p[2] - q[2]) * damp + az * h * h;
                    self.prev[i] = p;
                    self.pos[i] = [nx, ny, nz];
                }
            }
            // Distance constraints: structural, shear (diagonals) and bend (2 cells).
            for _ in 0..iters {
                for r in 0..rows {
                    for c in 0..cols {
                        let i = r * cols + c;
                        if c + 1 < cols {
                            self.solve_distance(i, i + 1, sp, cols, 1.0);
                        }
                        if r + 1 < rows {
                            self.solve_distance(i, i + cols, sp, cols, 1.0);
                        }
                        // Shear and bend are deliberately soft: a fully stiff grid
                        // triangulated against the pinned top row would be a rigid board.
                        if c + 1 < cols && r + 1 < rows {
                            self.solve_distance(i, i + cols + 1, sp * std::f32::consts::SQRT_2, cols, 0.22);
                        }
                        if c > 0 && r + 1 < rows {
                            self.solve_distance(i, i + cols - 1, sp * std::f32::consts::SQRT_2, cols, 0.22);
                        }
                        if c + 2 < cols {
                            let a = r * cols + c;
                            let b = a + 2;
                            let rest = sp * 2.0;
                            let d = dist(self.pos[a], self.pos[b]);
                            if d > rest {
                                self.solve_distance(a, b, rest, cols, 0.12);
                            }
                        }
                        if r + 2 < rows {
                            let a = r * cols + c;
                            let b = a + 2 * cols;
                            let rest = sp * 2.0;
                            let d = dist(self.pos[a], self.pos[b]);
                            if d > rest * 1.02 {
                                self.solve_distance(a, b, rest, cols, 0.12);
                            }
                        }
                    }
                }
                // Colliders: push particles out of body spheres (lower rows only).
                for &(center, radius) in colliders {
                    let rad = radius + 0.035;
                    for i in cols..n {
                        let p = self.pos[i];
                        let dx = p[0] - center[0];
                        let dy = p[1] - center[1];
                        let dz = p[2] - center[2];
                        let d2 = dx * dx + dy * dy + dz * dz;
                        if d2 < rad * rad {
                            let d = d2.sqrt().max(1e-5);
                            let k = rad / d;
                            self.pos[i] = [center[0] + dx * k, center[1] + dy * k, center[2] + dz * k];
                        }
                    }
                }
                // Floor.
                for i in cols..n {
                    if self.pos[i][1] < floor_y {
                        self.pos[i][1] = floor_y;
                    }
                }
            }
            // A cap on particle speed keeps huge frame spikes from exploding the cloth.
            let max_step = 0.9f32;
            for i in cols..n {
                let p = self.pos[i];
                let q = self.prev[i];
                let dx = p[0] - q[0];
                let dy = p[1] - q[1];
                let dz = p[2] - q[2];
                let l = (dx * dx + dy * dy + dz * dz).sqrt();
                if l > max_step {
                    let k = max_step / l;
                    self.prev[i] = [p[0] - dx * k, p[1] - dy * k, p[2] - dz * k];
                }
            }
            // Pinned top row always equals the anchors.
            for c in 0..cols {
                let a = anchors[c];
                self.pos[c] = a;
                self.prev[c] = a;
            }
        }
        // Self-heal from NaNs.
        if self.pos.iter().any(|p| !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite()) {
            self.inited = false;
            self.init_from_anchors(anchors);
        }
    }

    /// Build a renderable mesh (positions, per-vertex normals, UVs, triangles).
    pub fn mesh(&self) -> Mesh {
        let (cols, rows) = (self.cfg.cols, self.cfg.rows);
        let n = cols * rows;
        let mut normals = vec![[0.0f32, 0.0, 1.0]; n];
        let mut indices: Vec<[u32; 3]> = Vec::with_capacity((cols - 1) * (rows - 1) * 2);
        for r in 0..rows - 1 {
            for c in 0..cols - 1 {
                let i00 = (r * cols + c) as u32;
                let i10 = i00 + 1;
                let i01 = i00 + cols as u32;
                let i11 = i01 + 1;
                indices.push([i00, i01, i10]);
                indices.push([i10, i01, i11]);
                for (a, b, cidx) in [(i00, i01, i10), (i10, i01, i11)] {
                    let pa = self.pos[a as usize];
                    let pb = self.pos[b as usize];
                    let pc = self.pos[cidx as usize];
                    let ux = pb[0] - pa[0];
                    let uy = pb[1] - pa[1];
                    let uz = pb[2] - pa[2];
                    let vx = pc[0] - pa[0];
                    let vy = pc[1] - pa[1];
                    let vz = pc[2] - pa[2];
                    let nx = uy * vz - uz * vy;
                    let ny = uz * vx - ux * vz;
                    let nz = ux * vy - uy * vx;
                    for &vi in &[a as usize, b as usize, cidx as usize] {
                        normals[vi][0] += nx;
                        normals[vi][1] += ny;
                        normals[vi][2] += nz;
                    }
                }
            }
        }
        for nn in normals.iter_mut() {
            let l = (nn[0] * nn[0] + nn[1] * nn[1] + nn[2] * nn[2]).sqrt().max(1e-6);
            nn[0] /= l;
            nn[1] /= l;
            nn[2] /= l;
        }
        let mut uvs = Vec::with_capacity(n);
        for r in 0..rows {
            for c in 0..cols {
                uvs.push([c as f32 / (cols - 1) as f32, r as f32 / (rows - 1) as f32]);
            }
        }
        Mesh {
            positions: self.pos.clone(),
            indices,
            normals,
            uvs,
            joints: Vec::new(),
            weights: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchors_line(x0: f32, y: f32, z: f32, spacing: f32, cols: usize) -> Vec<[f32; 3]> {
        (0..cols)
            .map(|i| [x0 + (i as f32 - (cols as f32 - 1.0) * 0.5) * spacing, y, z])
            .collect()
    }

    #[test]
    fn hangs_below_anchors_and_keeps_spacing() {
        let mut cloth = Cloth::new(ClothConfig::default());
        let anchors = anchors_line(0.0, 2.0, 0.0, cloth.cfg.spacing, cloth.cfg.cols);
        for _ in 0..120 {
            cloth.step(1.0 / 60.0, &anchors, [0.0; 3], &[], 0.0);
        }
        // Top row pinned exactly.
        for c in 0..cloth.cfg.cols {
            assert_eq!(cloth.pos[c], anchors[c], "pinned particle {c} moved");
        }
        // Bottom row hangs roughly rows-1 spacings below, stretched a little by gravity.
        let bottom_y = cloth.pos[cloth.idx(0, cloth.cfg.rows - 1)][1];
        let expect = 2.0 - (cloth.cfg.rows - 1) as f32 * cloth.cfg.spacing;
        assert!(bottom_y < 2.0 - 0.3, "cloth must hang down: {bottom_y}");
        assert!(
            (bottom_y - expect).abs() < 0.35,
            "bottom row {bottom_y} far from rest length {expect}"
        );
        // Structural neighbours remain close to the rest spacing.
        for r in 0..cloth.cfg.rows - 1 {
            let a = cloth.pos[cloth.idx(2, r)];
            let b = cloth.pos[cloth.idx(2, r + 1)];
            let d = dist(a, b);
            assert!(d > cloth.cfg.spacing * 0.75 && d < cloth.cfg.spacing * 1.25, "row {r} spacing {d}");
        }
        assert!(cloth.pos.iter().all(|p| p[0].is_finite() && p[1].is_finite() && p[2].is_finite()));
    }

    #[test]
    fn wind_pushes_cloth_and_sphere_blocks_it() {
        let mut cloth = Cloth::new(ClothConfig::default());
        let anchors = anchors_line(0.0, 2.0, 0.0, cloth.cfg.spacing, cloth.cfg.cols);
        for _ in 0..60 {
            cloth.step(1.0 / 60.0, &anchors, [0.0; 3], &[], 0.0);
        }
        let x_before: f32 = cloth.pos.iter().map(|p| p[0]).sum::<f32>() / cloth.pos.len() as f32;
        for _ in 0..90 {
            cloth.step(1.0 / 60.0, &anchors, [8.0, 0.0, 0.0], &[], 0.0);
        }
        let x_after: f32 = cloth.pos.iter().map(|p| p[0]).sum::<f32>() / cloth.pos.len() as f32;
        assert!(x_after > x_before + 0.05, "wind must push cloth +X: {x_before} -> {x_after}");
        // Sphere in the cloth's path keeps particles outside its radius.
        let mut cloth2 = Cloth::new(ClothConfig::default());
        let sphere = ([0.0f32, 1.2, 0.0], 0.4f32);
        for _ in 0..120 {
            cloth2.step(1.0 / 60.0, &anchors, [0.0, 0.0, 0.0], &[sphere], 0.0);
        }
        for i in cloth2.cfg.cols..cloth2.particle_count() {
            let p = cloth2.pos[i];
            let d = dist(p, sphere.0);
            assert!(d >= sphere.1 + 0.02, "particle {i} inside collider: d={d}");
        }
        // Floor prevents falling through.
        assert!(cloth2.pos.iter().all(|p| p[1] >= 0.0 - 1e-4));
    }

    #[test]
    fn mesh_topology_and_anchors_follow() {
        let mut cloth = Cloth::new(ClothConfig { cols: 6, rows: 8, ..ClothConfig::default() });
        let a = anchors_line(0.0, 1.5, 0.0, cloth.cfg.spacing, cloth.cfg.cols);
        for _ in 0..30 {
            cloth.step(1.0 / 60.0, &a, [0.0; 3], &[], 0.0);
        }
        let m = cloth.mesh();
        assert_eq!(m.positions.len(), 48);
        assert_eq!(m.indices.len(), (6 - 1) * (8 - 1) * 2);
        assert_eq!(m.normals.len(), 48);
        assert_eq!(m.uvs.len(), 48);
        // Move the anchor line sideways: the pinned row follows on the next step.
        let b = anchors_line(2.0, 1.5, 0.0, cloth.cfg.spacing, cloth.cfg.cols);
        cloth.step(1.0 / 60.0, &b, [0.0; 3], &[], 0.0);
        assert!((cloth.pos[0][0] - b[0][0]).abs() < 1e-5);
        // Large dt / NaN safety: cloth heals itself instead of poisoning the mesh.
        let nan = [f32::NAN; 3];
        cloth.pos[10] = nan;
        cloth.step(0.05, &b, [0.0; 3], &[], 0.0);
        assert!(cloth.pos.iter().all(|p| p[0].is_finite() && p[1].is_finite() && p[2].is_finite()));
    }
}
