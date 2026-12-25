//! KengaAI Water: procedural animated water surfaces.
//!
//! A [`WaterSurface`] is a rectangular pool of water described by a centre, a
//! size in the XZ plane and a small set of directional sine waves:
//!
//! - [`WaterSurface::height_at`] evaluates the surface displacement at a point
//!   and time (waves fade to zero at the pool border so the mesh meets the rim);
//! - [`WaterSurface::normal_at`] returns the unit normal from finite differences
//!   of the height field;
//! - [`WaterSurface::mesh`] builds an `engine_core::Mesh` (positions, normals,
//!   UVs, upward-wound triangles) for a given time. Regenerate the mesh as the
//!   time advances and upload it with `GpuRenderer::update_mesh` (or any engine
//!   renderer) to animate the surface on the GPU.
//!
//! The crate is renderer-agnostic and has no dependencies beyond `engine_core`.

use engine_core::Mesh;

/// Directional waves: `(dir_x, dir_z, wavelength_scale, amplitude_scale, phase, speed_scale)`.
/// Directions are normalised at evaluation time; `wavelength_scale` is relative
/// to `WaterSurface::wavelength`; speeds follow deep-water dispersion `sqrt(g k)`.
const WAVES: [(f32, f32, f32, f32, f32, f32); 4] = [
    (1.00, 0.35, 1.00, 0.50, 0.0, 1.00),
    (-0.45, 1.00, 0.63, 0.28, 1.7, 1.12),
    (0.70, -0.80, 0.41, 0.14, 3.1, 1.28),
    (-0.90, -0.25, 0.27, 0.08, 4.60, 1.45),
];

const GRAVITY: f32 = 9.81;

/// A rectangular animated water surface in the XZ plane at `center.y`.
#[derive(Clone, Debug, PartialEq)]
pub struct WaterSurface {
    /// Centre of the water plane: `y` is the resting water level.
    pub center: [f32; 3],
    /// Extent along X and Z in metres.
    pub size: [f32; 2],
    /// Grid cells along X (vertices = `subdiv_x + 1`).
    pub subdiv_x: u32,
    /// Grid cells along Z (vertices = `subdiv_z + 1`).
    pub subdiv_z: u32,
    /// Overall wave amplitude in metres (peak height is `amplitude`).
    pub amplitude: f32,
    /// Wavelength of the primary wave in metres.
    pub wavelength: f32,
    /// Time multiplier (1 = physical dispersion speed for the given wavelength).
    pub speed: f32,
}

impl WaterSurface {
    /// Create a pool: `center.y` is the resting water level, `size` = `[x, z]` extent.
    pub fn new(center: [f32; 3], size: [f32; 2]) -> Self {
        Self {
            center,
            size: [size[0].max(0.1), size[1].max(0.1)],
            subdiv_x: 20,
            subdiv_z: 14,
            amplitude: 0.07,
            wavelength: 1.9,
            speed: 1.0,
        }
    }

    pub fn with_grid(mut self, subdiv_x: u32, subdiv_z: u32) -> Self {
        self.subdiv_x = subdiv_x.clamp(1, 128);
        self.subdiv_z = subdiv_z.clamp(1, 128);
        self
    }

    pub fn with_waves(mut self, amplitude: f32, wavelength: f32, speed: f32) -> Self {
        self.amplitude = amplitude.max(0.0);
        self.wavelength = wavelength.max(0.2);
        self.speed = speed.max(0.0);
        self
    }

    /// Theoretical peak displacement (sum of all wave amplitudes).
    pub fn max_height(&self) -> f32 {
        self.amplitude * WAVES.iter().map(|w| w.3).sum::<f32>()
    }

    /// Border fade: 0 at the pool edge, 1 away from it (12 % of the span).
    fn edge(&self, x: f32, z: f32) -> f32 {
        let u = (x - (self.center[0] - self.size[0] * 0.5)) / self.size[0];
        let v = (z - (self.center[2] - self.size[1] * 0.5)) / self.size[1];
        smoothstep(0.0, 0.12, u)
            * smoothstep(0.0, 0.12, 1.0 - u)
            * smoothstep(0.0, 0.12, v)
            * smoothstep(0.0, 0.12, 1.0 - v)
    }

    /// Surface displacement relative to `center.y` at world `(x, z)` and time `t` seconds.
    pub fn height_at(&self, x: f32, z: f32, t: f32) -> f32 {
        if self.amplitude <= 0.0 {
            return 0.0;
        }
        let mut h = 0.0f32;
        for &(dx, dz, len_scale, amp_scale, phase, speed_scale) in WAVES.iter() {
            let dl = (dx * dx + dz * dz).sqrt();
            let (wx, wz) = (dx / dl, dz / dl);
            let lambda = self.wavelength * len_scale;
            let k = std::f32::consts::TAU / lambda;
            let omega = (GRAVITY * k).sqrt() * self.speed * speed_scale;
            h += amp_scale * (k * (wx * x + wz * z) - omega * t + phase).sin();
        }
        h * self.amplitude * self.edge(x, z)
    }

    /// Unit surface normal at world `(x, z)` and time `t` (finite-difference gradient).
    pub fn normal_at(&self, x: f32, z: f32, t: f32) -> [f32; 3] {
        if self.amplitude <= 0.0 {
            return [0.0, 1.0, 0.0];
        }
        let eps = 0.02f32;
        let hx = (self.height_at(x + eps, z, t) - self.height_at(x - eps, z, t)) / (2.0 * eps);
        let hz = (self.height_at(x, z + eps, t) - self.height_at(x, z - eps, t)) / (2.0 * eps);
        let n = [-hx, 1.0, -hz];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-8);
        [n[0] / l, n[1] / l, n[2] / l]
    }

    /// Build the surface mesh at time `t`: `(subdiv_x + 1) × (subdiv_z + 1)` vertices,
    /// `subdiv_x × subdiv_z × 2` triangles wound counter-clockwise from above,
    /// UV `(0..1, 0..1)` across the pool.
    pub fn mesh(&self, t: f32) -> Mesh {
        let nx = self.subdiv_x as usize + 1;
        let nz = self.subdiv_z as usize + 1;
        let mut positions = Vec::with_capacity(nx * nz);
        let mut normals = Vec::with_capacity(nx * nz);
        let mut uvs = Vec::with_capacity(nx * nz);
        for j in 0..nz {
            let v = j as f32 / self.subdiv_z as f32;
            let z = self.center[2] - self.size[1] * 0.5 + self.size[1] * v;
            for i in 0..nx {
                let u = i as f32 / self.subdiv_x as f32;
                let x = self.center[0] - self.size[0] * 0.5 + self.size[0] * u;
                positions.push([x, self.center[1] + self.height_at(x, z, t), z]);
                normals.push(self.normal_at(x, z, t));
                uvs.push([u, v]);
            }
        }
        let mut indices = Vec::with_capacity(self.subdiv_x as usize * self.subdiv_z as usize * 2);
        for j in 0..self.subdiv_z as usize {
            for i in 0..self.subdiv_x as usize {
                let a = (j * nx + i) as u32;
                let b = ((j + 1) * nx + i) as u32;
                let c = (j * nx + i + 1) as u32;
                let d = ((j + 1) * nx + i + 1) as u32;
                indices.push([a, b, c]);
                indices.push([b, d, c]);
            }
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
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mesh_topology_and_upward_winding() {
        let w = WaterSurface::new([2.0, 0.5, -3.0], [6.0, 4.0]).with_grid(4, 3);
        let m = w.mesh(0.0);
        assert_eq!(m.positions.len(), 5 * 4);
        assert_eq!(m.normals.len(), 5 * 4);
        assert_eq!(m.uvs.len(), 5 * 4);
        assert_eq!(m.indices.len(), 4 * 3 * 2);
        assert!(m.joints.is_empty() && m.weights.is_empty());
        let n = m.positions.len() as u32;
        for t in &m.indices {
            assert!(t[0] < n && t[1] < n && t[2] < n);
            let p = |i: u32| m.positions[i as usize];
            let a = p(t[0]);
            let b = p(t[1]);
            let c = p(t[2]);
            let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            // Counter-clockwise from above: edge AB x AC points up (+Y).
            let cr = [
                ab[1] * ac[2] - ab[2] * ac[1],
                ab[2] * ac[0] - ab[0] * ac[2],
                ab[0] * ac[1] - ab[1] * ac[0],
            ];
            assert!(cr[1] > 0.0, "triangle not upward-wound: {:?}", cr);
        }
    }

    #[test]
    fn bounds_uvs_and_flat_edges() {
        let w = WaterSurface::new([2.0, 0.5, -3.0], [6.0, 4.0]).with_grid(8, 6).with_waves(0.12, 2.0, 1.0);
        let m = w.mesh(0.7);
        let mut min_x = f32::MAX;
        let mut max_x = f32::MIN;
        let mut min_z = f32::MAX;
        let mut max_z = f32::MIN;
        for (i, p) in m.positions.iter().enumerate() {
            min_x = min_x.min(p[0]);
            max_x = max_x.max(p[0]);
            min_z = min_z.min(p[2]);
            max_z = max_z.max(p[2]);
            let uv = m.uvs[i];
            assert!(uv[0] >= 0.0 && uv[0] <= 1.0 && uv[1] >= 0.0 && uv[1] <= 1.0);
            // Border vertices stay on the resting level (waves fade to zero at the rim).
            let on_border = (p[0] - min_x).abs() < 1e-5
                || (p[0] - (2.0 + 3.0)).abs() < 1e-5
                || (p[2] - (-3.0 - 2.0)).abs() < 1e-5
                || (p[2] - (-3.0 + 2.0)).abs() < 1e-5;
            if on_border {
                assert!((p[1] - 0.5).abs() < 1e-5, "border vertex lifted: {:?}", p);
            }
        }
        assert!((min_x - (-1.0)).abs() < 1e-4 && (max_x - 5.0).abs() < 1e-4);
        assert!((min_z - (-5.0)).abs() < 1e-4 && (max_z - (-1.0)).abs() < 1e-4);
        // UV corners match the grid corners.
        assert_eq!(m.uvs[0], [0.0, 0.0]);
        assert_eq!(m.uvs[m.uvs.len() - 1], [1.0, 1.0]);
    }

    #[test]
    fn height_is_bounded_by_amplitude() {
        let w = WaterSurface::new([0.0; 3], [8.0, 6.0]).with_waves(0.15, 2.2, 1.0);
        let max_h = w.max_height();
        assert!((max_h - 0.15).abs() < 1e-5, "sum of wave amplitude scales must be 1: {}", max_h);
        let mut peak = 0.0f32;
        for k in 0..200 {
            let t = k as f32 * 0.07;
            for ix in 0..12 {
                for iz in 0..10 {
                    let x = -4.0 + ix as f32 * 8.0 / 11.0;
                    let z = -3.0 + iz as f32 * 6.0 / 9.0;
                    let h = w.height_at(x, z, t);
                    assert!(h.abs() <= max_h + 1e-4, "height {} exceeds {}", h, max_h);
                    peak = peak.max(h.abs());
                }
            }
        }
        assert!(peak > max_h * 0.25, "waves must actually move: peak {}", peak);
        // Zero amplitude is a calm plane.
        let calm = WaterSurface::new([0.0; 3], [4.0, 4.0]).with_waves(0.0, 2.0, 1.0);
        assert_eq!(calm.height_at(1.0, -1.0, 3.0), 0.0);
        assert_eq!(calm.normal_at(1.0, -1.0, 3.0), [0.0, 1.0, 0.0]);
        let m = calm.mesh(0.0);
        assert!(m.positions.iter().all(|p| p[1].abs() < 1e-9));
    }

    #[test]
    fn normals_are_unit_and_follow_the_height_gradient() {
        let w = WaterSurface::new([0.0; 3], [8.0, 6.0]).with_waves(0.12, 2.4, 1.0);
        let t = 1.35f32;
        for &(x, z) in &[(-2.1f32, -1.3f32), (0.4, 0.8), (2.2, -0.6), (1.1, 1.9)] {
            let n = w.normal_at(x, z, t);
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            assert!((len - 1.0).abs() < 1e-5, "normal not unit: {}", len);
            assert!(n[1] > 0.8, "wave normal tilted too far from up: {:?}", n);
            // Numeric gradient with a different step must agree in direction.
            let e = 1e-3f32;
            let gx = (w.height_at(x + e, z, t) - w.height_at(x - e, z, t)) / (2.0 * e);
            let gz = (w.height_at(x, z + e, t) - w.height_at(x, z - e, t)) / (2.0 * e);
            let want = [-gx, 1.0, -gz];
            let wl = (want[0] * want[0] + want[1] * want[1] + want[2] * want[2]).sqrt();
            let dot = (n[0] * want[0] + n[1] * want[1] + n[2] * want[2]) / wl;
            assert!(dot > 0.999, "normal disagrees with gradient: {} vs {:?}", dot, want);
        }
    }

    #[test]
    fn deterministic_and_animated() {
        let w = WaterSurface::new([1.0, 0.4, 2.0], [5.0, 3.5]).with_grid(6, 4);
        let a = w.mesh(2.0);
        let b = w.mesh(2.0);
        assert_eq!(a.positions, b.positions);
        assert_eq!(a.normals, b.normals);
        assert_eq!(a.indices, b.indices);
        let c = w.mesh(2.35);
        let moved = a.positions.iter().zip(c.positions.iter()).filter(|(p, q)| (p[1] - q[1]).abs() > 1e-4).count();
        assert!(moved > 10, "water mesh must move with time: {} vertices moved", moved);
        // Interior vertices have UVs strictly inside the unit square.
        let nx = w.subdiv_x as usize + 1;
        let interior = w.subdiv_z as usize / 2 * nx + w.subdiv_x as usize / 2;
        let uv = a.uvs[interior];
        assert!(uv[0] > 0.0 && uv[0] < 1.0 && uv[1] > 0.0 && uv[1] < 1.0);
    }
}
