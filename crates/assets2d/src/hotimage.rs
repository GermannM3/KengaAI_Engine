//! Hot-reloadable images and atlases.
//!
//! * [`HotImage`] — one image file, re-decoded when its bytes change;
//! * [`HotAtlas`] — a packed atlas manifest (JSON layout) + its RGBA image;
//! * [`HotPackedAtlas`] — a directory of sprite images packed on the fly with
//!   [`crate::atlas::build`], rebuilt whenever any file is added, removed or
//!   edited.
//!
//! All three compare content hashes (FNV-1a), so they work even when the file
//! system timestamp granularity is coarse; on a read/decode error the previous
//! good state is kept and the error is returned.

use std::path::{Path, PathBuf};

use crate::atlas::{self, AtlasLayout};
use crate::hotreload::fnv1a;
use crate::image_io::{self, ImageData};

fn read_bytes(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))
}

/// One image file that reloads when its content changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotImage {
    path: PathBuf,
    hash: u64,
    image: ImageData,
}

impl HotImage {
    pub fn load(path: impl AsRef<Path>) -> Result<HotImage, String> {
        let path = path.as_ref().to_path_buf();
        let bytes = read_bytes(&path)?;
        let image = image_io::decode(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        image_io::validate(&image)?;
        Ok(HotImage { hash: fnv1a(&bytes), path, image })
    }

    /// Re-read when bytes changed. `Ok(true)` = image replaced; on error the
    /// previous image stays active.
    pub fn reload_if_changed(&mut self) -> Result<bool, String> {
        let bytes = read_bytes(&self.path)?;
        let h = fnv1a(&bytes);
        if h == self.hash {
            return Ok(false);
        }
        let image = image_io::decode(&bytes).map_err(|e| format!("{}: {e}", self.path.display()))?;
        image_io::validate(&image)?;
        self.image = image;
        self.hash = h;
        Ok(true)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn image(&self) -> &ImageData {
        &self.image
    }
    pub fn width(&self) -> u32 {
        self.image.width
    }
    pub fn height(&self) -> u32 {
        self.image.height
    }
}

/// A packed atlas (JSON layout + image file) with hot reload of both files.
#[derive(Clone, Debug, PartialEq)]
pub struct HotAtlas {
    layout_path: PathBuf,
    image_path: PathBuf,
    json_hash: u64,
    image_hash: u64,
    layout: AtlasLayout,
    image: ImageData,
    pub reloads: u32,
}

impl HotAtlas {
    pub fn load(
        layout_path: impl AsRef<Path>,
        image_path: impl AsRef<Path>,
    ) -> Result<HotAtlas, String> {
        let layout_path = layout_path.as_ref().to_path_buf();
        let image_path = image_path.as_ref().to_path_buf();
        let json = read_bytes(&layout_path)?;
        let text = String::from_utf8(json.clone()).map_err(|e| format!("{}: {e}", layout_path.display()))?;
        let layout = AtlasLayout::from_json(&text)?;
        let img_bytes = read_bytes(&image_path)?;
        let image = image_io::decode(&img_bytes).map_err(|e| format!("{}: {e}", image_path.display()))?;
        check_dims(&layout, &image, &image_path)?;
        Ok(HotAtlas {
            layout_path,
            image_path,
            json_hash: fnv1a(&json),
            image_hash: fnv1a(&img_bytes),
            layout,
            image,
            reloads: 0,
        })
    }

    /// Re-read the layout JSON and/or the image when either changed. Both files
    /// are validated together; on any error the previous atlas stays active.
    pub fn reload_if_changed(&mut self) -> Result<bool, String> {
        let json = read_bytes(&self.layout_path)?;
        let img_bytes = read_bytes(&self.image_path)?;
        let jh = fnv1a(&json);
        let ih = fnv1a(&img_bytes);
        if jh == self.json_hash && ih == self.image_hash {
            return Ok(false);
        }
        let text = String::from_utf8(json).map_err(|e| format!("{}: {e}", self.layout_path.display()))?;
        let layout = AtlasLayout::from_json(&text)?;
        let image = image_io::decode(&img_bytes).map_err(|e| format!("{}: {e}", self.image_path.display()))?;
        check_dims(&layout, &image, &self.image_path)?;
        self.layout = layout;
        self.image = image;
        self.json_hash = jh;
        self.image_hash = ih;
        self.reloads += 1;
        Ok(true)
    }

    pub fn layout(&self) -> &AtlasLayout {
        &self.layout
    }
    pub fn image(&self) -> &ImageData {
        &self.image
    }
    pub fn layout_path(&self) -> &Path {
        &self.layout_path
    }
    pub fn image_path(&self) -> &Path {
        &self.image_path
    }
    pub fn uv(&self, name: &str) -> Option<[f32; 4]> {
        self.layout.uv(name)
    }
}

fn check_dims(layout: &AtlasLayout, image: &ImageData, path: &Path) -> Result<(), String> {
    if layout.width != image.width || layout.height != image.height {
        return Err(format!(
            "atlas {}: image is {}x{} but layout expects {}x{}",
            path.display(),
            image.width,
            image.height,
            layout.width,
            layout.height
        ));
    }
    Ok(())
}

fn is_image_ext(p: &Path) -> bool {
    match p.extension().and_then(|e| e.to_str()) {
        Some(e) => matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp"),
        None => false,
    }
}

/// Scan `dir` for image files (png/jpg/jpeg/webp/bmp, non-recursive), sorted by
/// file stem. A missing or unreadable directory is an error.
fn scan_dir(dir: &Path) -> Result<Vec<(String, PathBuf, u64)>, String> {
    let rd = std::fs::read_dir(dir).map_err(|e| format!("read dir {}: {e}", dir.display()))?;
    let mut out: Vec<(String, PathBuf, u64)> = Vec::new();
    for entry in rd {
        let entry = entry.map_err(|e| format!("read dir {}: {e}", dir.display()))?;
        let path = entry.path();
        if !path.is_file() || !is_image_ext(&path) {
            continue;
        }
        let stem = match path.file_stem().and_then(|s| s.to_str()) {
            Some(s) => s.to_string(),
            None => continue,
        };
        let bytes = read_bytes(&path)?;
        out.push((stem, path.clone(), fnv1a(&bytes)));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    // duplicate stems (sprite.png + sprite.jpg) are ambiguous
    for w in out.windows(2) {
        if w[0].0 == w[1].0 {
            return Err(format!("atlas dir: duplicate sprite name `{}`", w[0].0));
        }
    }
    Ok(out)
}

/// A directory of sprite images packed into one atlas and rebuilt on change.
#[derive(Clone, Debug, PartialEq)]
pub struct HotPackedAtlas {
    dir: PathBuf,
    max_width: u32,
    padding: u32,
    power_of_two: bool,
    state: Vec<(String, u64)>,
    layout: AtlasLayout,
    image: ImageData,
    pub reloads: u32,
}

impl HotPackedAtlas {
    /// Pack every image in `dir` (sorted by name) into one atlas.
    pub fn load_dir(
        dir: impl AsRef<Path>,
        max_width: u32,
        padding: u32,
        power_of_two: bool,
    ) -> Result<HotPackedAtlas, String> {
        let dir = dir.as_ref().to_path_buf();
        let (state, images) = read_dir_images(&dir)?;
        let built = atlas::build(&images, max_width, padding, power_of_two)?;
        Ok(HotPackedAtlas {
            dir,
            max_width,
            padding,
            power_of_two,
            state,
            layout: built.layout,
            image: built.image,
            reloads: 0,
        })
    }

    /// Re-scan the directory; if files were added/removed/edited, re-pack.
    /// On any error the previous atlas stays active.
    pub fn reload_if_changed(&mut self) -> Result<bool, String> {
        let scanned = scan_dir(&self.dir)?;
        let state: Vec<(String, u64)> = scanned.iter().map(|(n, _, h)| (n.clone(), *h)).collect();
        if state == self.state {
            return Ok(false);
        }
        let (state, images) = read_dir_images(&self.dir)?;
        let built = atlas::build(&images, self.max_width, self.padding, self.power_of_two)?;
        self.layout = built.layout;
        self.image = built.image;
        self.state = state;
        self.reloads += 1;
        Ok(true)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
    pub fn layout(&self) -> &AtlasLayout {
        &self.layout
    }
    pub fn image(&self) -> &ImageData {
        &self.image
    }
    pub fn uv(&self, name: &str) -> Option<[f32; 4]> {
        self.layout.uv(name)
    }
}

fn read_dir_images(dir: &Path) -> Result<(Vec<(String, u64)>, Vec<(String, ImageData)>), String> {
    let scanned = scan_dir(dir)?;
    if scanned.is_empty() {
        return Err(format!("atlas dir: no images in {}", dir.display()));
    }
    let mut state = Vec::with_capacity(scanned.len());
    let mut images = Vec::with_capacity(scanned.len());
    for (name, path, hash) in scanned {
        let bytes = read_bytes(&path)?;
        let img = image_io::decode(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        image_io::validate(&img)?;
        state.push((name.clone(), hash));
        images.push((name, img));
    }
    Ok((state, images))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kengai_assets2d_hot_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn png(w: u32, h: u32, px: [u8; 4]) -> Vec<u8> {
        let mut rgba = Vec::new();
        for _ in 0..w * h {
            rgba.extend_from_slice(&px);
        }
        let im = image::RgbaImage::from_raw(w, h, rgba).unwrap();
        let mut buf = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(im)
            .write_to(&mut buf, image::ImageOutputFormat::Png)
            .unwrap();
        buf.into_inner()
    }

    #[test]
    fn hot_image_reloads_and_keeps_previous_on_error() {
        let dir = temp_dir("image");
        let p = dir.join("sprite.png");
        std::fs::write(&p, png(4, 3, [255, 0, 0, 255])).unwrap();
        let mut hi = HotImage::load(&p).unwrap();
        assert_eq!((hi.width(), hi.height()), (4, 3));
        assert_eq!(hi.reload_if_changed(), Ok(false));
        std::fs::write(&p, png(2, 5, [0, 255, 0, 255])).unwrap();
        assert_eq!(hi.reload_if_changed(), Ok(true));
        assert_eq!((hi.width(), hi.height()), (2, 5));
        assert_eq!(&hi.image().rgba[0..4], &[0, 255, 0, 255]);
        assert_eq!(hi.reload_if_changed(), Ok(false));
        // corrupt file: error, previous image kept; the same hash is retried next time
        std::fs::write(&p, b"garbage").unwrap();
        assert!(hi.reload_if_changed().is_err());
        assert_eq!((hi.width(), hi.height()), (2, 5));
        // fixed file reloads
        std::fs::write(&p, png(3, 3, [0, 0, 255, 255])).unwrap();
        assert_eq!(hi.reload_if_changed(), Ok(true));
        assert_eq!((hi.width(), hi.height()), (3, 3));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hot_atlas_reloads_layout_and_image_together() {
        let dir = temp_dir("atlas");
        let imgs = vec![
            ("a".to_string(), image_io::decode(&png(8, 8, [255, 0, 0, 255])).unwrap()),
            ("b".to_string(), image_io::decode(&png(4, 12, [0, 255, 0, 255])).unwrap()),
        ];
        let built = atlas::build(&imgs, 64, 1, true).unwrap();
        let json_p = dir.join("atlas.json");
        let png_p = dir.join("atlas.png");
        std::fs::write(&json_p, built.layout.to_json()).unwrap();
        let mut buf = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(
            image::RgbaImage::from_raw(built.image.width, built.image.height, built.image.rgba.clone()).unwrap(),
        )
        .write_to(&mut buf, image::ImageOutputFormat::Png)
        .unwrap();
        std::fs::write(&png_p, buf.into_inner()).unwrap();
        let mut ha = HotAtlas::load(&json_p, &png_p).unwrap();
        assert_eq!(ha.layout(), &built.layout);
        assert_eq!(ha.reload_if_changed(), Ok(false));
        // change only the layout (anchor) -> reload
        let mut l2 = built.layout.clone();
        l2.set_anchor("a", [0.25, 0.75]).unwrap();
        std::fs::write(&json_p, l2.to_json()).unwrap();
        assert_eq!(ha.reload_if_changed(), Ok(true));
        assert_eq!(ha.layout().anchor("a"), [0.25, 0.75]);
        assert_eq!(ha.reloads, 1);
        // image of the wrong size -> error, old state kept
        std::fs::write(&png_p, png(2, 2, [1, 2, 3, 255])).unwrap();
        assert!(ha.reload_if_changed().is_err());
        assert_eq!(ha.image().width, built.image.width);
        assert_eq!(ha.reloads, 1);
        // broken JSON -> error, old state kept
        std::fs::write(&json_p, "{oops").unwrap();
        assert!(ha.reload_if_changed().is_err());
        assert_eq!(ha.layout().anchor("a"), [0.25, 0.75]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hot_packed_atlas_tracks_add_edit_remove() {
        let dir = temp_dir("packed");
        std::fs::write(dir.join("hero.png"), png(10, 20, [255, 0, 0, 255])).unwrap();
        std::fs::write(dir.join("wolf.png"), png(12, 10, [0, 255, 0, 255])).unwrap();
        std::fs::write(dir.join("notes.txt"), b"not an image").unwrap();
        let mut hp = HotPackedAtlas::load_dir(&dir, 128, 2, false).unwrap();
        let names: Vec<&str> = hp.layout().names().collect();
        assert_eq!(names, vec!["hero", "wolf"]);
        assert_eq!(hp.reload_if_changed(), Ok(false));
        // add a sprite
        std::fs::write(dir.join("boss.png"), png(24, 24, [0, 0, 255, 255])).unwrap();
        assert_eq!(hp.reload_if_changed(), Ok(true));
        assert!(hp.layout().frame("boss").is_some());
        assert_eq!(hp.reloads, 1);
        // edit a sprite (different size)
        std::fs::write(dir.join("hero.png"), png(16, 16, [10, 20, 30, 255])).unwrap();
        assert_eq!(hp.reload_if_changed(), Ok(true));
        assert_eq!(hp.layout().frame("hero").unwrap().w, 16);
        assert_eq!(hp.reloads, 2);
        // broken sprite -> error, old atlas kept, fixed later -> reloads
        std::fs::write(dir.join("boss.png"), b"broken").unwrap();
        assert!(hp.reload_if_changed().is_err());
        assert_eq!(hp.layout().frame("boss").unwrap().w, 24);
        std::fs::write(dir.join("boss.png"), png(24, 24, [0, 0, 255, 255])).unwrap();
        // same bytes restored is still different from the last-good state? no: state matches last-good -> Ok(false)
        assert_eq!(hp.reload_if_changed(), Ok(false));
        // remove a sprite
        let _ = std::fs::remove_file(dir.join("wolf.png"));
        assert_eq!(hp.reload_if_changed(), Ok(true));
        assert!(hp.layout().frame("wolf").is_none());
        // uv lookup
        let [u0, v0, u1, v1] = hp.uv("hero").unwrap();
        assert!(u0 < u1 && v0 < v1 && u1 <= 1.0 && v1 <= 1.0);
        // empty / missing dir errors
        let _ = std::fs::remove_dir_all(&dir);
    }
}
