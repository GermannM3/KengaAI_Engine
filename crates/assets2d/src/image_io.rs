//! Image loading (PNG/WebP/JPEG/... via `image`) and mip-chain helpers.

/// Decoded RGBA8 image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageData {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Decode an image from memory (PNG, WebP, JPEG, GIF, BMP, ... — whatever the
/// `image` crate supports) into RGBA8.
pub fn decode(bytes: &[u8]) -> Result<ImageData, String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("image decode: {e}"))?;
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(ImageData {
        width,
        height,
        rgba: rgba.into_raw(),
    })
}

/// Decode an image file from disk.
pub fn decode_file(path: impl AsRef<std::path::Path>) -> Result<ImageData, String> {
    let p = path.as_ref();
    let bytes = std::fs::read(p).map_err(|e| format!("read {}: {e}", p.display()))?;
    decode(&bytes)
}

/// Box-filtered 2× downscale (edges of odd sizes are clamped). Returns the
/// size-1 image unchanged.
pub fn downsample(src: &ImageData) -> ImageData {
    let w = (src.width / 2).max(1);
    let h = (src.height / 2).max(1);
    let mut out = vec![0u8; (w * h * 4) as usize];
    if src.width <= 1 && src.height <= 1 {
        out.copy_from_slice(&src.rgba);
        return ImageData { width: 1, height: 1, rgba: out };
    }
    let sx = src.width;
    for y in 0..h {
        for x in 0..w {
            for c in 0..4usize {
                let mut sum = 0u32;
                let mut n = 0u32;
                for dy in 0..2 {
                    let py = (y * 2 + dy).min(src.height - 1);
                    for dx in 0..2 {
                        let px = (x * 2 + dx).min(src.width - 1);
                        sum += src.rgba[((py * sx + px) * 4) as usize + c] as u32;
                        n += 1;
                    }
                }
                out[((y * w + x) * 4) as usize + c] = ((sum + n / 2) / n) as u8;
            }
        }
    }
    ImageData { width: w, height: h, rgba: out }
}

/// Full mip chain starting with the base level (level 0 == `base`).
pub fn build_mip_chain(base: &ImageData) -> Vec<ImageData> {
    let mut chain = vec![base.clone()];
    while {
        let last = chain.last().unwrap();
        last.width > 1 || last.height > 1
    } {
        let next = downsample(chain.last().unwrap());
        chain.push(next);
    }
    chain
}

/// Encode an RGBA8 image to PNG bytes (for writing packed atlases / previews).
pub fn encode_png(img: &ImageData) -> Result<Vec<u8>, String> {
    validate(img)?;
    let im = image::RgbaImage::from_raw(img.width, img.height, img.rgba.clone())
        .ok_or_else(|| "encode png: bad dimensions".to_string())?;
    let mut buf = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(im)
        .write_to(&mut buf, image::ImageOutputFormat::Png)
        .map_err(|e| format!("encode png: {e}"))?;
    Ok(buf.into_inner())
}

/// Validated RGBA buffer for renderers: `Ok` when `rgba.len() == width * height * 4`.
pub fn validate(img: &ImageData) -> Result<(), String> {
    let need = img.width as usize * img.height as usize * 4;
    if img.rgba.len() != need {
        return Err(format!(
            "image buffer: {} bytes, expected {} for {}x{}",
            img.rgba.len(),
            need,
            img.width,
            img.height
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn sample_rgba() -> ImageData {
        // 3×2 image with distinct pixels.
        let px: [[u8; 4]; 6] = [
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255, 255, 0, 255],
            [0, 255, 255, 255],
            [255, 0, 255, 255],
        ];
        let mut rgba = Vec::new();
        for p in px {
            rgba.extend_from_slice(&p);
        }
        ImageData { width: 3, height: 2, rgba }
    }

    fn encode(img: &ImageData, fmt: image::ImageOutputFormat) -> Vec<u8> {
        let im = image::RgbaImage::from_raw(img.width, img.height, img.rgba.clone()).unwrap();
        let mut buf = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(im)
            .write_to(&mut buf, fmt)
            .expect("encode");
        buf.into_inner()
    }

    #[test]
    fn decode_png_roundtrip() {
        let src = sample_rgba();
        let png = encode(&src, image::ImageOutputFormat::Png);
        let out = decode(&png).expect("decode png");
        assert_eq!(out, src);
        validate(&out).unwrap();
    }

    #[test]
    fn decode_webp_roundtrip() {
        let src = sample_rgba();
        let webp = encode(&src, image::ImageOutputFormat::WebP);
        let out = decode(&webp).expect("decode webp");
        assert_eq!((out.width, out.height), (src.width, src.height));
        // Lossy WebP may shift colours slightly; lossless (image's encoder) keeps them.
        for (a, b) in out.rgba.iter().zip(src.rgba.iter()) {
            assert!((*a as i32 - *b as i32).abs() <= 4, "webp pixel drift {a} vs {b}");
        }
    }

    #[test]
    fn encode_png_roundtrip_and_validation() {
        let src = sample_rgba();
        let png = encode_png(&src).expect("encode png");
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        assert_eq!(decode(&png).expect("decode png"), src);
        let bad = ImageData { width: 2, height: 2, rgba: vec![0; 3] };
        assert!(encode_png(&bad).is_err());
    }

    #[test]
    fn bad_bytes_error() {
        assert!(decode(b"not an image").is_err());
    }

    #[test]
    fn mip_chain_halves_until_one() {
        let img = ImageData { width: 8, height: 4, rgba: vec![128; 8 * 4 * 4] };
        let chain = build_mip_chain(&img);
        let sizes: Vec<(u32, u32)> = chain.iter().map(|m| (m.width, m.height)).collect();
        assert_eq!(sizes, vec![(8, 4), (4, 2), (2, 1), (1, 1)]);
        assert_eq!(chain[1].rgba.len(), 4 * 2 * 4);
        assert!(chain[1].rgba.iter().all(|v| *v == 128));
    }

    #[test]
    fn downsample_averages_2x2() {
        // 2×2 block with values 0, 100, 200, 255 -> average 138.75 -> 139.
        let img = ImageData {
            width: 2,
            height: 2,
            rgba: vec![0, 0, 0, 255, 100, 100, 100, 255, 200, 200, 200, 255, 255, 255, 255, 255],
        };
        let d = downsample(&img);
        assert_eq!((d.width, d.height), (1, 1));
        assert_eq!(d.rgba[0], 139);
        assert_eq!(d.rgba[3], 255);
    }

    #[test]
    fn validate_rejects_short_buffer() {
        let bad = ImageData { width: 2, height: 2, rgba: vec![0; 8] };
        assert!(validate(&bad).is_err());
    }
}
