//! Hello 2D: a minimal side-view scene on `renderer_2d`.
//!
//! Builds a 44×12 tilemap (16 px pixel-art tiles drawn at 2× = 32 px) with a
//! grass/dirt ground, a hill, a water pool, one-way platforms, a brick tower,
//! two lamps; draws a parallax city background (parallax 0.15), a hero, two
//! slimes and floating light sparks; renders one frame at a 640×360 virtual
//! resolution (nearest filter, integer 2× scale, 1280×720 output, letterbox)
//! and writes a binary PPM (`hello_2d.ppm` or the path given as argv[1]).
//!
//! Run: `cargo run --release -p hello_2d --offline -- hello_2d.ppm`

use renderer_2d::{
    Atlas, Camera2D, Config2D, DrawList, FilterMode, Rect, Renderer2D, Texture, TileMap,
};

const VW: f32 = 640.0;
const VH: f32 = 360.0;
const TILE: f32 = 32.0;

fn node_rect(origin: [f32; 2], x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(origin[0] + x * TILE, origin[1] + y * TILE, w * TILE, h * TILE)
}

fn build_tilemap() -> TileMap {
    let mut map = TileMap::new(22, 12);
    // Ground height profile (first solid row) per column.
    let top_row = |x: usize| -> usize {
        match x {
            13..=17 => 6, // hill with the brick tower
            18..=19 => 9, // water pool basin
            _ => 8,
        }
    };
    for x in 0..22 {
        let top = top_row(x);
        for y in top..12 {
            if (18..=19).contains(&x) && y <= 10 {
                map.set(x, y, 6); // water above the pool floor
            } else if y == top {
                map.set(x, y, 1); // grass top
            } else if (x + y) % 7 == 0 {
                map.set(x, y, 3); // stone speckles in the dirt
            } else {
                map.set(x, y, 2); // dirt
            }
        }
    }
    // One-way wooden platform with light sparks above it.
    for x in 7..=10 {
        map.set(x, 4, 5);
    }
    // Brick tower on the hill top with a lamp and a metal roof plate.
    for y in 2..6 {
        for x in 14..=17 {
            map.set(x, y, 4);
        }
    }
    map.set(15, 1, 11); // lamp on the tower roof
    map.set(14, 5, 7); // metal plate on the tower base
    map.set(11, 7, 11); // lamp on the ground
    // Ladder / vines up the hill face.
    for y in 6..8 {
        map.set(12, y, 12);
    }
    map
}

fn write_ppm(path: &str, pixels: &[u32], w: u32, h: u32) -> std::io::Result<()> {
    let mut out = Vec::with_capacity(pixels.len() * 3 + 32);
    out.extend_from_slice(format!("P6\n{w} {h}\n255\n").as_bytes());
    for &p in pixels {
        out.push(((p >> 16) & 0xFF) as u8);
        out.push(((p >> 8) & 0xFF) as u8);
        out.push((p & 0xFF) as u8);
    }
    std::fs::write(path, out)
}

fn main() {
    let out_path = std::env::args().nth(1).unwrap_or_else(|| "hello_2d.ppm".to_string());
    let atlas = Atlas::from_grid_png(include_bytes!("../assets/atlas.png"), 16, 16)
        .expect("decode embedded atlas.png");
    let bg_tex = Texture::from_image_bytes(include_bytes!("../assets/bg.png")).expect("decode bg.png");

    let mut r = match Renderer2D::new() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("[hello_2d] GPU недоступен: {e}");
            std::process::exit(1);
        }
    };
    println!("[hello_2d] GPU backend: {} ({})", r.adapter_name, r.backend);
    let atlas_tex = r.create_texture(&atlas.texture);
    let bg_id = r.create_texture(&bg_tex);
    let map = build_tilemap();
    let origin = [0.0f32, 40.0f32];
    let camera = Camera2D::new([300.0, 186.0], 1.0);

    let mut draw = DrawList::new();
    // 1) Parallax background: moves at 15%/10% of the camera speed.
    let p = [0.15f32, 0.10];
    let bg_dst = Rect::new(
        p[0] * camera.pos[0] - VW * 0.5 - 24.0,
        p[1] * camera.pos[1] - VH * 0.5 - 14.0,
        VW + 48.0,
        VH + 28.0,
    );
    draw.push_texture(bg_id, bg_dst, [1.0; 4], p, -10.0);
    // 2) Tilemap layer (parallax 1 = world space), view-culled.
    let n_tiles = draw.push_tilemap(
        atlas_tex,
        &atlas,
        &map,
        [TILE, TILE],
        origin,
        &camera,
        [VW, VH],
        [1.0, 1.0],
        [1.0; 4],
        0.0,
    );
    // 3) World sprites: hero, slimes, light sparks, a little sign.
    let hero_pos = [4.0f32 * TILE, 8.0 * TILE - 32.0];
    let hero_dst = Rect::new(origin[0] + hero_pos[0], origin[1] + hero_pos[1], 32.0, 32.0);
    draw.push_atlas_tile(atlas_tex, &atlas, 8, hero_dst, [1.0; 4], [1.0, 1.0], 2.0);
    for (x, row) in [(9.0f32, 7.0f32), (14.5, 5.0)] {
        let dst = node_rect(origin, x, row, 1.0, 1.0);
        draw.push_atlas_tile(atlas_tex, &atlas, 10, dst, [1.0; 4], [1.0, 1.0], 2.0);
    }
    let sparks = [
        [7.5f32, 3.2f32],
        [8.6, 3.0],
        [9.8, 3.3],
        [10.9, 3.1],
        [12.0, 2.95],
        [15.0, 0.55],
        [18.4, 8.32],
        [19.5, 8.32],
    ];
    for (i, s) in sparks.iter().enumerate() {
        let bob = ((i as f32) * 1.7).sin() * 4.0;
        let d = Rect::new(origin[0] + s[0] * TILE - 8.0, origin[1] + s[1] * TILE - 8.0 + bob, 24.0, 24.0);
        draw.push_atlas_tile(atlas_tex, &atlas, 9, d, [1.0, 1.0, 1.0, 0.95], [1.0, 1.0], 1.5);
    }
    // A tinted copy of the hero as a "shadow" twin to show colour tinting works.
    let ghost = Rect::new(hero_dst.x + 44.0, hero_dst.y, 32.0, 32.0);
    draw.push_atlas_tile(atlas_tex, &atlas, 8, ghost, [0.4, 0.9, 1.0, 0.55], [1.0, 1.0], 1.9);

    let cfg = Config2D {
        virtual_size: [640, 360],
        output_size: [1280, 720],
        filter: FilterMode::Nearest,
        integer_scale: true,
        clear: [0.02, 0.03, 0.08, 1.0],
        post: renderer_2d::PostSettings::default(),
    };
    let write_res = match r.render(&draw, &camera, &cfg) {
        Ok(px) => write_ppm(&out_path, px, cfg.output_size[0], cfg.output_size[1]).map_err(|e| e.to_string()),
        Err(e) => Err(e),
    };
    let (lq, lb, lm) = (r.last_quads, r.last_batches, r.last_ms);
    println!(
        "[hello_2d] tilemap quads={} total quads={} batches={} render={:.2} ms",
        n_tiles, lq, lb, lm
    );
    match write_res {
        Ok(()) => println!("[hello_2d] saved {out_path} ({}x{})", cfg.output_size[0], cfg.output_size[1]),
        Err(e) => eprintln!("[hello_2d] ошибка рендера/записи: {e}"),
    }
    // Second quick check: letterbox at a non-16:9 output (black bars expected).
    let cfg2 = Config2D {
        virtual_size: [640, 360],
        output_size: [1000, 700],
        filter: FilterMode::Linear,
        integer_scale: false,
        clear: [0.0, 0.0, 0.0, 1.0],
        post: renderer_2d::PostSettings::default(),
    };
    let corners = match r.render(&draw, &camera, &cfg2) {
        Ok(px2) => {
            if let Ok(p) = std::env::var("HELLO2D_LETTERBOX") {
                let _ = write_ppm(&p, px2, 1000, 700);
            }
            Some([px2[0], px2[999], px2[699 * 1000], px2[699 * 1000 + 999]])
        }
        Err(_) => None,
    };
    if let Some(c) = corners {
        println!("[hello_2d] letterbox 1000x700 corners (expect black bars): {:08X?}", c);
    }
}
