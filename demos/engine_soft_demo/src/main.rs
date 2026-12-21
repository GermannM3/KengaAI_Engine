use engine_core::{dist2, Assets, MovementSystem, Scene};
use renderer_soft::render_scene;
use std::fs;
use std::path::PathBuf;

fn main() {
    let path = locate_scene();
    let data = fs::read_to_string(&path).expect("read scene");
    let mut scene = Scene::load_json_str(&data);
    let mover = MovementSystem {
        target_id: "trigger".into(),
        subject_id: "player".into(),
        speed: 0.05,
    };
    let mut opened = false;
    for _ in 0..200 {
        mover.tick(&mut scene);
        let pwp = scene.world_pos(scene.find("player").unwrap());
        let twp = scene.world_pos(scene.find("trigger").unwrap());
        if dist2(pwp, twp) < 0.25 && !opened {
            if let Some(di) = scene.find("door") {
                scene.nodes[di].t[0] += 2.0;
                opened = true;
            }
        }
    }
    let mut assets = Assets::default();
    let mesh_path = locate_mesh("cube.json");
    let mesh_data = std::fs::read_to_string(&mesh_path).expect("read mesh");
    assets.add_mesh_json("cube", &mesh_data);
    render_scene(&scene, &assets, "engine_demo.png");
    println!("engine_demo saved, door_opened={}", opened);
}

fn locate_scene() -> PathBuf {
    find_public_root()
        .join("public")
        .join("scenes")
        .join("scene.json")
}

fn locate_mesh(name: &str) -> PathBuf {
    find_public_root().join("public").join("meshes").join(name)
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
