use image::{Rgb, RgbImage};
use serde::Deserialize;
use std::env;
use std::fs;
use std::path::PathBuf;

#[derive(Deserialize)]
struct Node {
    id: String,
    name: String,
    parent: Option<String>,
    t: [f32; 3],
    s: [f32; 3],
}

fn world_pos(nodes: &[Node], idx: usize) -> [f32; 3] {
    let mut p = nodes[idx].t;
    let mut current = &nodes[idx];
    while let Some(ref parent_id) = current.parent {
        if let Some(pi) = nodes.iter().position(|n| &n.id == parent_id) {
            let pp = nodes[pi].t;
            p[0] += pp[0];
            p[1] += pp[1];
            p[2] += pp[2];
            current = &nodes[pi];
        } else {
            break;
        }
    }
    p
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let path = if args.len() >= 2 {
        PathBuf::from(&args[1])
    } else {
        find_public_root()
            .join("public")
            .join("scenes")
            .join("scene.json")
    };
    let data = match fs::read_to_string(&path) {
        Ok(d) => d,
        Err(e) => {
            println!("scene read error: {}", e);
            return;
        }
    };
    let nodes: Vec<Node> = serde_json::from_str(&data).expect("parse scene");
    let w = 800u32;
    let h = 480u32;
    let mut img = RgbImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            img.put_pixel(x, y, Rgb([31, 41, 55]));
        }
    }
    for (i, n) in nodes.iter().enumerate() {
        if n.id == "root" {
            continue;
        }
        let wp = world_pos(&nodes, i);
        let cx = (w as i32) / 2 + (wp[0] * 20.0) as i32;
        let cy = (h as i32) / 2 - (wp[1] * 20.0) as i32;
        let size = (40.0 * n.s[0]).max(4.0) as i32;
        for yy in (cy - size / 2).max(0)..(cy + size / 2).min(h as i32) {
            for xx in (cx - size / 2).max(0)..(cx + size / 2).min(w as i32) {
                let color = if n.name.to_lowercase().contains("mesh") {
                    Rgb([96, 165, 250])
                } else {
                    Rgb([34, 197, 94])
                };
                img.put_pixel(xx as u32, yy as u32, color);
            }
        }
    }
    img.save("render.png").expect("save");
    println!("saved render.png");
}

fn find_public_root() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let mut dir = exe
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));

    for _ in 0..10 {
        if dir
            .join("public")
            .join("scenes")
            .join("scene.json")
            .is_file()
        {
            return dir;
        }
        if let Some(parent) = dir.parent() {
            dir = parent.to_path_buf();
        } else {
            break;
        }
    }

    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}
