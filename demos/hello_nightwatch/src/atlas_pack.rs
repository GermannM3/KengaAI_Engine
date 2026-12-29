//! `--atlas [outdir]` — pack the embedded character sprites into a texture
//! atlas with `kengai_assets2d::atlas` (P0-4), write `sprites_atlas.png` and
//! `sprites_atlas.json` (layout manifest with anchors), then load them back
//! through `HotAtlas` and verify every frame pixel-for-pixel.
//!
//! `--atlas [outdir] --watch [secs]` additionally polls the files: it edits
//! the JSON anchor on disk once to prove `HotAtlas::reload_if_changed` picks
//! up the change (used by CI; default watch is off).

use std::path::{Path, PathBuf};

use kengai_assets2d::atlas;
use kengai_assets2d::hotimage::HotAtlas;
use kengai_assets2d::image_io::{self, ImageData};

const MAX_WIDTH: u32 = 1024;
const PADDING: u32 = 2;

/// Embedded sprites (name, PNG bytes, anchor).
const SPRITES: [(&str, &[u8], [f32; 2]); 12] = [
    ("hero_idle", include_bytes!("../assets/hero_idle.png"), [0.5, 1.0]),
    ("hero_cast", include_bytes!("../assets/hero_cast.png"), [0.5, 1.0]),
    ("hero_slash", include_bytes!("../assets/hero_slash.png"), [0.5, 1.0]),
    ("hero_hurt", include_bytes!("../assets/hero_hurt.png"), [0.5, 1.0]),
    ("hero_guard", include_bytes!("../assets/hero_guard.png"), [0.5, 1.0]),
    ("wolf_idle", include_bytes!("../assets/ghoul_a.png"), [0.5, 1.0]),
    ("wolf_walk_a", include_bytes!("../assets/ghoul_b.png"), [0.5, 1.0]),
    ("wolf_walk_b", include_bytes!("../assets/ghoul_c.png"), [0.5, 1.0]),
    ("wolf_lunge", include_bytes!("../assets/ghoul_lunge.png"), [0.5, 1.0]),
    ("wolf_attack", include_bytes!("../assets/ghoul_attack.png"), [0.5, 1.0]),
    ("wolf_dead", include_bytes!("../assets/ghoul_dead.png"), [0.5, 1.0]),
    ("boss", include_bytes!("../assets/boss.png"), [0.5, 1.0]),
];

pub fn run(args: &[String]) -> Result<(), String> {
    // `--atlas [outdir]` — outdir is the next arg unless it is another flag.
    let out_dir = args
        .iter()
        .position(|a| a == "--atlas")
        .and_then(|i| args.get(i + 1))
        .filter(|a| !a.starts_with("--"))
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("hello_nightwatch_atlas"));
    let watch = args.iter().any(|a| a == "--watch");

    let mut images: Vec<(String, ImageData)> = Vec::with_capacity(SPRITES.len());
    let mut source_px: u64 = 0;
    for (name, bytes, _) in SPRITES {
        let img = image_io::decode(bytes).map_err(|e| format!("{name}.png: {e}"))?;
        image_io::validate(&img)?;
        source_px += img.width as u64 * img.height as u64;
        images.push((name.to_string(), img));
    }
    let built = atlas::build(&images, MAX_WIDTH, PADDING, true)?;
    let mut layout = built.layout;
    for (name, _, anchor) in SPRITES {
        layout.set_anchor(name, anchor)?;
    }
    layout.validate()?;
    if let Some((a, b)) = layout.overlaps() {
        return Err(format!("packed atlas has overlapping frames `{a}` and `{b}`"));
    }

    std::fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;
    let png_path = out_dir.join("sprites_atlas.png");
    let json_path = out_dir.join("sprites_atlas.json");
    let png_bytes = image_io::encode_png(&built.image)?;
    let json = layout.to_json();
    std::fs::write(&png_path, &png_bytes).map_err(|e| format!("write {}: {e}", png_path.display()))?;
    std::fs::write(&json_path, &json).map_err(|e| format!("write {}: {e}", json_path.display()))?;

    println!(
        "[hello_nightwatch] atlas: {} sprites ({source_px} px source, max_width {MAX_WIDTH}, pad {PADDING}, pow2) -> {}x{} RGBA, fill {:.1}%, png {} B, json {} B -> {}",
        images.len(),
        layout.width,
        layout.height,
        layout.fill_ratio() * 100.0,
        png_bytes.len(),
        json.len(),
        out_dir.display()
    );

    // Load back through the hot-reloadable atlas handle and verify the pixels.
    let mut hot = HotAtlas::load(&json_path, &png_path)?;
    let mut checked = 0usize;
    for (name, img) in &images {
        let r = hot.layout().frame(name).ok_or_else(|| format!("atlas: `{name}` missing after reload"))?;
        let same = (0..img.height).all(|y| {
            (0..img.width).all(|x| {
                let si = ((y * img.width + x) * 4) as usize;
                let di = (((r.y + y) * hot.image().width + (r.x + x)) * 4) as usize;
                hot.image().rgba[di..di + 4] == img.rgba[si..si + 4]
            })
        });
        if !same {
            return Err(format!("atlas: frame `{name}` differs from source after roundtrip"));
        }
        checked += 1;
    }
    let anchor = hot.layout().anchor("hero_idle");
    let uv = hot.uv("hero_idle").ok_or_else(|| "atlas: hero_idle uv missing".to_string())?;
    println!(
        "[hello_nightwatch] atlas roundtrip: HotAtlas loaded frames={} verified={checked}/{} pixel-identical, anchor(hero_idle)=[{:.1}, {:.1}], uv(hero_idle)=[{:.4}, {:.4}, {:.4}, {:.4}]",
        hot.layout().frames.len(),
        images.len(),
        anchor[0],
        anchor[1],
        uv[0],
        uv[1],
        uv[2],
        uv[3]
    );

    if watch {
        // Rewrite the JSON with a different anchor and prove the handle reloads it.
        let mut edited = layout.clone();
        edited.set_anchor("hero_idle", [0.4, 0.9])?;
        std::fs::write(&json_path, edited.to_json()).map_err(|e| format!("write {}: {e}", json_path.display()))?;
        let changed = hot.reload_if_changed()?;
        if !changed || hot.layout().anchor("hero_idle") != [0.4, 0.9] || hot.reloads != 1 {
            return Err("atlas: HotAtlas did not pick up the edited layout".to_string());
        }
        // Restore the original manifest; the handle reloads again.
        std::fs::write(&json_path, &json).map_err(|e| format!("write {}: {e}", json_path.display()))?;
        if !hot.reload_if_changed()? || hot.layout().anchor("hero_idle") != [0.5, 1.0] {
            return Err("atlas: HotAtlas did not pick up the restored layout".to_string());
        }
        // No further changes -> no reload.
        if hot.reload_if_changed()? {
            return Err("atlas: HotAtlas reloaded without a change".to_string());
        }
        println!("[hello_nightwatch] atlas watch: edited anchor reloaded (reloads={}), restored manifest reloaded, steady state ok", hot.reloads);
        let _ = Path::new(&json_path);
    }
    Ok(())
}
