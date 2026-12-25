//! KengaAI Decals: surface decal storage for the engine.
//!
//! - [`Decal`] — a quad lying on a surface: world position, surface normal,
//!   world size and RGBA colour;
//! - [`DecalStore`] — fixed-capacity ring buffer: when full, the oldest decal is
//!   overwritten (scorch marks, impact marks, tyre marks);
//! - [`tangent_basis`] — orthonormal tangent frame `(normal, tangent, bitangent)`
//!   used to build the decal quad (matches the renderer's `fx.wgsl`).
//!
//! The renderer draws decals as depth-tested alpha-blended quads offset slightly
//! along the normal (`pos + normal * DECAL_OFFSET`).

/// Offset along the surface normal to avoid z-fighting with the surface.
pub const DECAL_OFFSET: f32 = 0.02;

/// One surface decal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decal {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub size: f32,
    pub color: [f32; 4],
}

impl Decal {
    pub fn new(pos: [f32; 3], normal: [f32; 3], size: f32, color: [f32; 4]) -> Self {
        Self {
            pos,
            normal: normalize(normal),
            size,
            color,
        }
    }

    /// World-space centre of the quad (lifted off the surface along the normal).
    pub fn center(&self) -> [f32; 3] {
        [
            self.pos[0] + self.normal[0] * DECAL_OFFSET,
            self.pos[1] + self.normal[1] * DECAL_OFFSET,
            self.pos[2] + self.normal[2] * DECAL_OFFSET,
        ]
    }

    /// The four world-space corners of the decal quad (counter-clockwise seen
    /// from the normal side): `(-,-), (+,-), (+,+), (-,+)` in tangent space.
    pub fn corners(&self) -> [[f32; 3]; 4] {
        let (n, t, b) = tangent_basis(self.normal);
        let c = self.center();
        let h = self.size * 0.5;
        let corner = |su: f32, sv: f32| -> [f32; 3] {
            [
                c[0] + t[0] * h * su + b[0] * h * sv,
                c[1] + t[1] * h * su + b[1] * h * sv,
                c[2] + t[2] * h * su + b[2] * h * sv,
            ]
        };
        let _ = n;
        [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)]
    }
}

/// Orthonormal basis `(normal, tangent, bitangent)` for a surface normal.
/// Uses world +Y as the reference up vector, or +X when the normal is near ±Y.
pub fn tangent_basis(normal: [f32; 3]) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let n = normalize(normal);
    let up = if n[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let t = normalize(cross(up, n));
    let b = cross(n, t);
    (n, t, b)
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-8 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 1.0, 0.0]
    }
}

/// Fixed-capacity ring buffer of decals (oldest entries are overwritten).
#[derive(Clone)]
pub struct DecalStore {
    decals: Vec<Decal>,
    max: usize,
    next: usize,
}

impl DecalStore {
    pub fn new(max: usize) -> Self {
        let max = max.max(1);
        Self {
            decals: Vec::with_capacity(max),
            max,
            next: 0,
        }
    }

    pub fn max(&self) -> usize {
        self.max
    }

    pub fn len(&self) -> usize {
        self.decals.len()
    }

    pub fn is_empty(&self) -> bool {
        self.decals.is_empty()
    }

    pub fn clear(&mut self) {
        self.decals.clear();
        self.next = 0;
    }

    /// Add a decal; returns the index it occupies. When the store is full the
    /// oldest decal is overwritten (ring order is preserved by `iter`).
    pub fn add(&mut self, decal: Decal) -> usize {
        if self.decals.len() < self.max {
            self.decals.push(decal);
            self.next = self.decals.len() % self.max;
            self.decals.len() - 1
        } else {
            let idx = self.next % self.max;
            self.decals[idx] = decal;
            self.next = (idx + 1) % self.max;
            idx
        }
    }

    /// Decals from oldest to newest.
    pub fn iter(&self) -> impl Iterator<Item = &Decal> {
        let (a, b) = if self.decals.len() < self.max {
            (&self.decals[..], &self.decals[0..0])
        } else {
            self.decals.split_at(self.next)
        };
        b.iter().chain(a.iter())
    }

    pub fn as_vec(&self) -> Vec<Decal> {
        self.iter().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(x: f32) -> Decal {
        Decal::new([x, 0.0, 0.0], [0.0, 1.0, 0.0], 1.0, [0.0, 0.0, 0.0, 0.8])
    }

    #[test]
    fn ring_buffer_overwrites_oldest() {
        let mut s = DecalStore::new(3);
        assert!(s.is_empty());
        assert_eq!(s.add(d(1.0)), 0);
        assert_eq!(s.add(d(2.0)), 1);
        assert_eq!(s.add(d(3.0)), 2);
        assert_eq!(s.len(), 3);
        // Full: the 4th overwrites index 0 (oldest), 5th overwrites index 1.
        assert_eq!(s.add(d(4.0)), 0);
        assert_eq!(s.add(d(5.0)), 1);
        assert_eq!(s.len(), 3);
        let xs: Vec<f32> = s.iter().map(|x| x.pos[0]).collect();
        assert_eq!(xs, vec![3.0, 4.0, 5.0], "oldest→newest order after wrap");
        s.clear();
        assert!(s.is_empty());
        assert_eq!(s.add(d(9.0)), 0);
        assert_eq!(s.iter().count(), 1);
    }

    #[test]
    fn tangent_basis_is_orthonormal() {
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let len = |a: [f32; 3]| dot(a, a).sqrt();
        for n in [
            [0.0f32, 1.0, 0.0],
            [0.0, -1.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.3, 0.8, -0.5],
            [-0.6, 0.2, 0.77],
        ] {
            let (nn, t, b) = tangent_basis(n);
            assert!((len(nn) - 1.0).abs() < 1e-5 && (len(t) - 1.0).abs() < 1e-5 && (len(b) - 1.0).abs() < 1e-5);
            assert!(dot(nn, t).abs() < 1e-5 && dot(nn, b).abs() < 1e-5 && dot(t, b).abs() < 1e-5, "basis for {:?}", n);
            // Right-handed: cross(t, b) == n.
            let c = cross(t, b);
            assert!((c[0] - nn[0]).abs() < 1e-5 && (c[1] - nn[1]).abs() < 1e-5 && (c[2] - nn[2]).abs() < 1e-5);
        }
    }

    #[test]
    fn decal_quad_lies_on_surface() {
        let dec = Decal::new([1.0, 0.0, 2.0], [0.0, 2.0, 0.0], 4.0, [0.1, 0.1, 0.1, 0.9]);
        assert!((dec.normal[1] - 1.0).abs() < 1e-6, "normal normalised");
        let c = dec.center();
        assert!((c[1] - DECAL_OFFSET).abs() < 1e-6, "lifted along normal");
        let corners = dec.corners();
        for p in corners {
            assert!((p[1] - DECAL_OFFSET).abs() < 1e-5, "corner on the lifted plane: {:?}", p);
            let dx = p[0] - c[0];
            let dz = p[2] - c[2];
            assert!(((dx * dx + dz * dz).sqrt() - 2.0 * 2f32.sqrt()).abs() < 1e-4, "corner radius = half diagonal");
        }
        // Opposite corners are symmetric around the centre.
        for i in 0..4 {
            let a = corners[i];
            let b = corners[(i + 2) % 4];
            assert!((a[0] + b[0] - 2.0 * c[0]).abs() < 1e-5 && (a[2] + b[2] - 2.0 * c[2]).abs() < 1e-5);
        }
    }
}
