//! CPU-side PBR texture set for the material texture array (renderer_gpu).
//!
//! Every material id 0..15 owns one layer with three maps (all 8-bit RGBA):
//!   * albedo — linear detail multiplier: `rgb / 255 * 1.6` (neutral 1.0 = 160);
//!   * normal — tangent-space normal map (OpenGL-style, +X right, +Y down in uv);
//!   * orm    — R = ambient occlusion, G = roughness, B = metallic.

pub const TEXTURE_SIZE: u32 = 256;
pub const TEXTURE_LAYERS: usize = 16;

#[derive(Clone)]
pub struct TexLayer {
    pub albedo: Vec<u8>,
    pub normal: Vec<u8>,
    pub orm: Vec<u8>,
}

#[derive(Clone)]
pub struct TextureSet {
    pub size: u32,
    pub layers: Vec<TexLayer>,
    /// Raw RGBA8 pixel data may be compressed etc.; the caller decodes to RGBA.
    pub _priv: (),
}

impl TextureSet {
    pub fn new(size: u32, layers: Vec<TexLayer>) -> Self {
        debug_assert_eq!(layers.len(), TEXTURE_LAYERS);
        Self {
            size,
            layers,
            _priv: (),
        }
    }

    /// Neutral placeholder set (16 layers, 4x4 px) so the bind group is always valid.
    pub fn placeholder() -> Self {
        let size = 4u32;
        let n = (size * size * 4) as usize;
        let mut albedo = vec![160u8, 160, 160, 255];
        albedo.resize(n, 160);
        for px in albedo.chunks_mut(4) {
            px[3] = 255;
        }
        let mut normal = vec![128u8, 128, 255, 255];
        normal.resize(n, 255);
        for px in normal.chunks_mut(4) {
            px[0] = 128;
            px[1] = 128;
            px[2] = 255;
            px[3] = 255;
        }
        let mut orm = vec![255u8, 180, 128, 255];
        orm.resize(n, 255);
        for px in orm.chunks_mut(4) {
            px[0] = 255;
            px[1] = 180;
            px[2] = 128;
            px[3] = 255;
        }
        let layer = TexLayer {
            albedo,
            normal,
            orm,
        };
        Self {
            size,
            layers: vec![layer; TEXTURE_LAYERS],
            _priv: (),
        }
    }

    /// Validate expected buffer sizes before upload.
    pub fn validate(&self) -> Result<(), String> {
        let need = (self.size * self.size * 4) as usize;
        if self.layers.len() != TEXTURE_LAYERS {
            return Err(format!(
                "текстурный массив: ожидалось {} слоёв, получено {}",
                TEXTURE_LAYERS,
                self.layers.len()
            ));
        }
        if !self.size.is_power_of_two() {
            return Err(format!("текстурный массив: размер {} не степень двойки", self.size));
        }
        for (i, l) in self.layers.iter().enumerate() {
            if l.albedo.len() != need || l.normal.len() != need || l.orm.len() != need {
                return Err(format!(
                    "текстурный слой {}: неверный размер буферов ({} / {} / {}, нужно {})",
                    i,
                    l.albedo.len(),
                    l.normal.len(),
                    l.orm.len(),
                    need
                ));
            }
        }
        Ok(())
    }
}

/// Number of mip levels for a square power-of-two texture.
pub fn mip_count(size: u32) -> u32 {
    size.max(1).ilog2() + 1
}

/// Box-filtered 2x downsample of an RGBA8 image.
pub fn downsample(src: &[u8], size: u32) -> Vec<u8> {
    let half = (size / 2).max(1) as usize;
    let s = size as usize;
    let mut out = vec![0u8; half * half * 4];
    for y in 0..half {
        for x in 0..half {
            for c in 0..4 {
                let mut sum = 0u32;
                for (dy, dx) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let px = (x * 2 + dx).min(s - 1);
                    let py = (y * 2 + dy).min(s - 1);
                    sum += src[(py * s + px) * 4 + c] as u32;
                }
                out[(y * half + x) * 4 + c] = ((sum + 2) / 4) as u8;
            }
        }
    }
    out
}

/// Build the entire mip chain for one RGBA8 layer (level 0 == base).
pub fn build_mips(base: &[u8], size: u32) -> Vec<(u32, Vec<u8>)> {
    let mut out = Vec::new();
    let mut cur = base.to_vec();
    let mut s = size;
    out.push((s, cur.clone()));
    while s > 1 {
        cur = downsample(&cur, s);
        s /= 2;
        out.push((s, cur.clone()));
    }
    out
}
