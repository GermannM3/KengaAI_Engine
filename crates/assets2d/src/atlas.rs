//! Texture atlas packing: shelf packer, RGBA blit and a JSON layout manifest.
//!
//! [`pack`] lays out named rectangles (sorted by height, shelves left-to-right)
//! into an atlas of at most `max_width` pixels; [`build`] also copies the
//! sprite images into one RGBA8 [`ImageData`]. The resulting [`AtlasLayout`]
//! serializes to JSON (`to_json` / `from_json`) together with optional
//! per-sprite anchors, so a runtime can load a packed atlas + its manifest and
//! look sprites up by name ([`AtlasLayout::frame`], [`AtlasLayout::uv`]).
//!
//! All coordinates are top-left origin pixels; `uv` is normalized `[u0, v0,
//! u1, v1]` with `v` growing downwards (the convention of `renderer_2d`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::image_io::{self, ImageData};

/// Axis-aligned rectangle in atlas pixels (top-left origin).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    pub fn right(&self) -> u32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> u32 {
        self.y + self.h
    }
    pub fn contains(&self, px: u32, py: u32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }
    pub fn area(&self) -> u64 {
        self.w as u64 * self.h as u64
    }
}

/// Default anchor: bottom-center (feet), used when the manifest has no anchor
/// for a sprite.
pub const DEFAULT_ANCHOR: [f32; 2] = [0.5, 1.0];

/// Placement of every sprite in an atlas plus optional anchors.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AtlasLayout {
    pub width: u32,
    pub height: u32,
    pub frames: BTreeMap<String, Rect>,
    /// Per-sprite anchor in normalized sprite units (0..1); missing entries
    /// fall back to [`DEFAULT_ANCHOR`].
    #[serde(default)]
    pub anchors: BTreeMap<String, [f32; 2]>,
}

impl AtlasLayout {
    /// Named frame rectangle.
    pub fn frame(&self, name: &str) -> Option<Rect> {
        self.frames.get(name).copied()
    }

    /// Normalized `[u0, v0, u1, v1]` of a frame (v grows downwards).
    pub fn uv(&self, name: &str) -> Option<[f32; 4]> {
        let r = self.frame(name)?;
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let w = self.width as f32;
        let h = self.height as f32;
        Some([r.x as f32 / w, r.y as f32 / h, r.right() as f32 / w, r.bottom() as f32 / h])
    }

    /// Normalized anchor of a sprite (`DEFAULT_ANCHOR` when not set).
    pub fn anchor(&self, name: &str) -> [f32; 2] {
        self.anchors.get(name).copied().unwrap_or(DEFAULT_ANCHOR)
    }

    /// Set the anchor for an existing frame; errors when the frame is unknown
    /// or the anchor is outside `0..=1` / not finite.
    pub fn set_anchor(&mut self, name: &str, anchor: [f32; 2]) -> Result<(), String> {
        if !self.frames.contains_key(name) {
            return Err(format!("atlas: unknown frame `{name}`"));
        }
        if anchor.iter().any(|v| !v.is_finite() || *v < 0.0 || *v > 1.0) {
            return Err(format!("atlas: anchor for `{name}` must be within 0..=1, got {anchor:?}"));
        }
        self.anchors.insert(name.to_string(), anchor);
        Ok(())
    }

    /// Names of all frames in sorted order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.frames.keys().map(|s| s.as_str())
    }

    /// Fraction of the atlas area covered by sprite pixels (0..=1).
    pub fn fill_ratio(&self) -> f32 {
        let total = self.width as u64 * self.height as u64;
        if total == 0 {
            return 0.0;
        }
        let used: u64 = self.frames.values().map(|r| r.area()).sum();
        used as f32 / total as f32
    }

    /// Validate that every frame lies inside the atlas and has non-zero size.
    pub fn validate(&self) -> Result<(), String> {
        if self.width == 0 || self.height == 0 {
            return Err("atlas: zero atlas size".to_string());
        }
        for (name, r) in &self.frames {
            if r.w == 0 || r.h == 0 {
                return Err(format!("atlas: frame `{name}` has zero size"));
            }
            if r.right() > self.width || r.bottom() > self.height {
                return Err(format!(
                    "atlas: frame `{name}` ({},{},{}x{}) exceeds atlas {}x{}",
                    r.x, r.y, r.w, r.h, self.width, self.height
                ));
            }
        }
        Ok(())
    }

    /// Validate that no two frames overlap (pairwise check).
    pub fn overlaps(&self) -> Option<(String, String)> {
        let mut v: Vec<(&String, &Rect)> = self.frames.iter().collect();
        v.sort_by_key(|(_, r)| (r.y, r.x));
        for i in 0..v.len() {
            for j in (i + 1)..v.len() {
                let (a, ra) = v[i];
                let (b, rb) = v[j];
                if rb.y >= ra.bottom() {
                    break;
                }
                if ra.x < rb.right() && rb.x < ra.right() {
                    return Some((a.clone(), b.clone()));
                }
            }
        }
        None
    }

    /// Serialize to a pretty JSON manifest.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("atlas layout serializes")
    }

    /// Parse a JSON manifest and validate its frames against the atlas size.
    pub fn from_json(json: &str) -> Result<AtlasLayout, String> {
        let layout: AtlasLayout =
            serde_json::from_str(json).map_err(|e| format!("atlas layout JSON: {e}"))?;
        layout.validate()?;
        if let Some((a, b)) = layout.overlaps() {
            return Err(format!("atlas layout JSON: frames `{a}` and `{b}` overlap"));
        }
        Ok(layout)
    }
}

fn next_pow2(v: u32) -> u32 {
    if v <= 1 {
        1
    } else {
        v.next_power_of_two()
    }
}

/// Shelf-pack named sprite sizes into an atlas no wider than `max_width`.
///
/// Sprites are sorted by height (tallest first) and placed on shelves left to
/// right; `padding` pixels separate sprites and frame the atlas edge. The
/// returned width/height are the used extent (no rounding) — pass the result
/// through [`round_pow2`] if a power-of-two texture is required.
pub fn pack(sizes: &[(String, u32, u32)], max_width: u32, padding: u32) -> Result<AtlasLayout, String> {
    if sizes.is_empty() {
        return Err("atlas: nothing to pack".to_string());
    }
    if max_width == 0 {
        return Err("atlas: max_width must be > 0".to_string());
    }
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by(|&a, &b| {
        let (na, wa, ha) = &sizes[a];
        let (nb, wb, hb) = &sizes[b];
        hb.cmp(ha).then(wb.cmp(wa)).then(na.cmp(nb))
    });
    let mut frames: BTreeMap<String, Rect> = BTreeMap::new();
    let pad = padding;
    let mut shelf_y = pad;
    let mut shelf_h: u32 = 0;
    let mut cursor_x = pad;
    let mut max_x: u32 = 0;
    let mut new_shelf = true;
    for &i in &order {
        let (name, w, h) = &sizes[i];
        if *w == 0 || *h == 0 {
            return Err(format!("atlas: sprite `{name}` has zero size"));
        }
        if *w + pad * 2 > max_width {
            return Err(format!(
                "atlas: sprite `{name}` ({w}px + 2*{pad}px padding) does not fit max_width {max_width}"
            ));
        }
        if frames.contains_key(name) {
            return Err(format!("atlas: duplicate sprite name `{name}`"));
        }
        // Try the current shelf first; a fresh shelf starts at the left edge.
        let fits_shelf = !new_shelf && cursor_x + w + pad <= max_width && h <= &shelf_h;
        if !fits_shelf {
            if !new_shelf {
                shelf_y += shelf_h + pad;
            }
            shelf_h = *h;
            cursor_x = pad;
            new_shelf = false;
        }
        frames.insert(name.clone(), Rect { x: cursor_x, y: shelf_y, w: *w, h: *h });
        cursor_x += w + pad;
        max_x = max_x.max(cursor_x);
        max_x = max_x.max(pad + *w + pad);
    }
    let width = max_x.min(max_width);
    let height = shelf_y + shelf_h + pad;
    Ok(AtlasLayout { width, height, frames, anchors: BTreeMap::new() })
}

/// Round the atlas width/height up to powers of two (frames stay in place).
pub fn round_pow2(layout: &mut AtlasLayout) {
    layout.width = next_pow2(layout.width);
    layout.height = next_pow2(layout.height);
}

/// Copy `src` into `dst` at `(dx, dy)`; pixels outside `dst` are skipped and
/// the copy is a plain replace (alpha is copied as-is). `flip_h` mirrors the
/// sprite horizontally.
pub fn blit(dst: &mut ImageData, dx: u32, dy: u32, src: &ImageData, flip_h: bool) -> Result<(), String> {
    image_io::validate(src)?;
    image_io::validate(dst)?;
    let dw = dst.width as i64;
    let dh = dst.height as i64;
    for sy in 0..src.height {
        let ty = dy as i64 + sy as i64;
        if ty < 0 || ty >= dh {
            continue;
        }
        for sx in 0..src.width {
            let tx = dx as i64 + sx as i64;
            if tx < 0 || tx >= dw {
                continue;
            }
            let ssx = if flip_h { src.width - 1 - sx } else { sx };
            let si = ((sy * src.width + ssx) * 4) as usize;
            let di = ((ty as u32 * dst.width + tx as u32) * 4) as usize;
            dst.rgba[di..di + 4].copy_from_slice(&src.rgba[si..si + 4]);
        }
    }
    Ok(())
}

/// A packed atlas: layout manifest + RGBA image.
#[derive(Clone, Debug, PartialEq)]
pub struct BuiltAtlas {
    pub layout: AtlasLayout,
    pub image: ImageData,
}

/// Pack `images` (by name) into one RGBA atlas. The atlas is cleared to
/// transparent black first; `power_of_two` rounds the dimensions up to powers
/// of two.
pub fn build(
    images: &[(String, ImageData)],
    max_width: u32,
    padding: u32,
    power_of_two: bool,
) -> Result<BuiltAtlas, String> {
    let sizes: Vec<(String, u32, u32)> =
        images.iter().map(|(n, im)| (n.clone(), im.width, im.height)).collect();
    let mut layout = pack(&sizes, max_width, padding)?;
    if power_of_two {
        round_pow2(&mut layout);
    }
    let mut image = ImageData {
        width: layout.width,
        height: layout.height,
        rgba: vec![0u8; (layout.width as usize) * (layout.height as usize) * 4],
    };
    for (name, src) in images {
        image_io::validate(src)?;
        let r = layout.frame(name).ok_or_else(|| format!("atlas: `{name}` missing after pack"))?;
        if r.w != src.width || r.h != src.height {
            return Err(format!("atlas: `{name}` size mismatch after pack"));
        }
        blit(&mut image, r.x, r.y, src, false)?;
    }
    Ok(BuiltAtlas { layout, image })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, px: [u8; 4]) -> ImageData {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..w * h {
            rgba.extend_from_slice(&px);
        }
        ImageData { width: w, height: h, rgba }
    }

    #[test]
    fn pack_places_all_frames_without_overlap_and_within_bounds() {
        let sizes = vec![
            ("a".to_string(), 64, 32),
            ("b".to_string(), 32, 64),
            ("c".to_string(), 48, 48),
            ("d".to_string(), 16, 16),
            ("e".to_string(), 80, 24),
        ];
        let layout = pack(&sizes, 128, 2).unwrap();
        assert_eq!(layout.frames.len(), 5);
        assert!(layout.width <= 128);
        assert!(layout.overlaps().is_none(), "frames overlap: {:?}", layout.frames);
        layout.validate().unwrap();
        for (n, w, h) in &sizes {
            let r = layout.frame(n).unwrap();
            assert_eq!((r.w, r.h), (*w, *h));
            assert_eq!((r.x % 1, r.y % 1), (0, 0));
        }
        // padding between frames and at the edge
        let mut v: Vec<Rect> = layout.frames.values().copied().collect();
        v.sort_by_key(|r| (r.y, r.x));
        for r in &v {
            assert!(r.x >= 2 && r.y >= 2);
            assert!(r.right() + 2 <= layout.width, "{r:?} vs width {}", layout.width);
        }
        for i in 0..v.len() {
            for j in (i + 1)..v.len() {
                let (a, b) = (v[i], v[j]);
                let overlap_x = a.x < b.right() && b.x < a.right();
                let overlap_y = a.y < b.bottom() && b.y < a.bottom();
                assert!(!(overlap_x && overlap_y), "{a:?} overlaps {b:?}");
                // at least `padding` apart on one axis
                let sep_x = a.right() + 2 <= b.x || b.right() + 2 <= a.x;
                let sep_y = a.bottom() + 2 <= b.y || b.bottom() + 2 <= a.y;
                assert!(sep_x || sep_y, "{a:?} and {b:?} are closer than padding");
            }
        }
        assert!(layout.fill_ratio() > 0.3 && layout.fill_ratio() < 1.0);
    }

    #[test]
    fn pack_errors() {
        assert!(pack(&[], 128, 0).is_err());
        assert!(pack(&[("wide".into(), 200, 10)], 128, 0).is_err());
        assert!(pack(&[("z".into(), 10, 0)], 128, 0).is_err());
        assert!(pack(&[("dup".into(), 10, 10), ("dup".into(), 8, 8)], 128, 0).is_err());
        // padding counts against max_width
        assert!(pack(&[("p".into(), 126, 10)], 128, 2).is_err());
        assert!(pack(&[("p".into(), 124, 10)], 128, 2).is_ok());
    }

    #[test]
    fn build_blits_pixels_at_frame_rects() {
        let imgs = vec![
            ("red".to_string(), solid(4, 4, [255, 0, 0, 255])),
            ("blue".to_string(), solid(2, 6, [0, 0, 255, 255])),
            ("green".to_string(), solid(6, 2, [0, 255, 0, 255])),
        ];
        let built = build(&imgs, 32, 1, true).unwrap();
        assert!(built.layout.width.is_power_of_two() && built.layout.height.is_power_of_two());
        assert_eq!(built.image.width, built.layout.width);
        assert_eq!(built.image.height, built.layout.height);
        image_io::validate(&built.image).unwrap();
        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * built.image.width + x) * 4) as usize;
            [built.image.rgba[i], built.image.rgba[i + 1], built.image.rgba[i + 2], built.image.rgba[i + 3]]
        };
        // every sprite pixel inside its rect equals the source colour, padding stays transparent
        for (name, src) in &imgs {
            let r = built.layout.frame(name).unwrap();
            for y in r.y..r.bottom() {
                for x in r.x..r.right() {
                    assert_eq!(px(x, y), [src.rgba[0], src.rgba[1], src.rgba[2], src.rgba[3]], "{name} at {x},{y}");
                }
            }
            let in_any = |x: u32, y: u32| built.layout.frames.values().any(|f| f.contains(x, y));
            if r.x > 0 {
                assert!(!in_any(r.x - 1, r.y));
                assert_eq!(px(r.x - 1, r.y)[3], 0, "padding pixel not transparent");
            }
        }
    }

    #[test]
    fn blit_flip_and_clip() {
        let mut dst = solid(4, 4, [0, 0, 0, 0]);
        // 2x1 source: [10, 20]
        let src = ImageData { width: 2, height: 1, rgba: vec![10, 0, 0, 255, 20, 0, 0, 255] };
        blit(&mut dst, 1, 1, &src, false).unwrap();
        assert_eq!(dst.rgba[(1 * 4 + 1) * 4], 10);
        assert_eq!(dst.rgba[(1 * 4 + 2) * 4], 20);
        blit(&mut dst, 3, 3, &src, true).unwrap(); // clipped at right/bottom edge
        assert_eq!(dst.rgba[(3 * 4 + 3) * 4], 20, "flipped first pixel lands at x=3");
        assert_eq!(dst.rgba[(3 * 4 + 2) * 4], 0, "clipped pixel untouched");
    }

    #[test]
    fn layout_json_roundtrip_and_validation() {
        let mut layout = pack(&[("hero".into(), 40, 60), ("wolf".into(), 50, 30)], 128, 2).unwrap();
        layout.set_anchor("hero", [0.5, 0.9]).unwrap();
        assert!(layout.set_anchor("hero", [1.5, 0.0]).is_err());
        assert!(layout.set_anchor("nope", [0.5, 0.5]).is_err());
        let json = layout.to_json();
        let back = AtlasLayout::from_json(&json).expect("roundtrip");
        assert_eq!(back, layout);
        assert_eq!(back.anchor("hero"), [0.5, 0.9]);
        assert_eq!(back.anchor("wolf"), DEFAULT_ANCHOR);
        let [u0, v0, u1, v1] = back.uv("hero").unwrap();
        let r = back.frame("hero").unwrap();
        assert!((u0 - r.x as f32 / back.width as f32).abs() < 1e-6);
        assert!((v1 - r.bottom() as f32 / back.height as f32).abs() < 1e-6);
        assert!(u1 > u0 && v1 > v0);
        // out-of-bounds frame rejected
        let bad = r#"{"width":32,"height":32,"frames":{"x":{"x":30,"y":0,"w":8,"h":8}}}"#;
        assert!(AtlasLayout::from_json(bad).is_err());
        // overlapping frames rejected
        let bad2 = r#"{"width":32,"height":32,"frames":{"a":{"x":0,"y":0,"w":16,"h":16},"b":{"x":8,"y":8,"w":16,"h":16}}}"#;
        assert!(AtlasLayout::from_json(bad2).is_err());
        // anchors section is optional
        let ok = r#"{"width":32,"height":32,"frames":{"a":{"x":0,"y":0,"w":16,"h":16}}}"#;
        assert!(AtlasLayout::from_json(ok).is_ok());
    }
}
