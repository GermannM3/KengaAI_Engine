use chrono::Local;
use rfd::FileDialog;
use serde_json::json;
use std::borrow::Cow;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::{Icon, WindowBuilder};
use wry::http::{Request, Response};
use wry::WebViewBuilder;

fn main() {
    set_work_dir();
    set_webview_user_data_dir();
    let event_loop = EventLoop::new();
    let window_icon = load_window_icon();
    let window = WindowBuilder::new()
        .with_title("Kenga Studio")
        .with_inner_size(LogicalSize::new(1280.0, 780.0))
        .with_window_icon(window_icon)
        .build(&event_loop)
        .unwrap();

    let public_root = find_public_root();
    log_info(&format!("public_root={}", public_root.display()));
    let public_root_canon = public_root.canonicalize().unwrap_or(public_root.clone());
    let root_dir = public_root
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| public_root.clone());

    let root_for_protocol = public_root_canon.clone();
    let root_for_ipc = root_dir.clone();

    let (ipc_tx, ipc_rx) = mpsc::channel::<String>();
    let ipc_sender = ipc_tx.clone();

    let webview = match WebViewBuilder::new()
        .with_url("kenga://index.html")
        .with_custom_protocol(
            "kenga".into(),
            move |_id, req: Request<Vec<u8>>| -> Response<Cow<'static, [u8]>> {
            let mut path = req.uri().path().trim_start_matches('/').to_string();
            if path.is_empty() {
                path = "index.html".to_string();
            }
            let mut full = root_for_protocol.join(path);
            if full.is_dir() {
                full = full.join("index.html");
            }
            let full = match full.canonicalize() {
                Ok(p) if p.starts_with(&root_for_protocol) => p,
                _ => {
                    return wry::http::Response::builder()
                        .status(403)
                        .body(Cow::Owned(Vec::new()))
                        .unwrap();
                }
            };
            match fs::read(&full) {
                Ok(bytes) => wry::http::Response::builder()
                    .header("Content-Type", mime_type(&full))
                    .body(Cow::Owned(bytes))
                    .unwrap(),
                Err(_) => wry::http::Response::builder()
                    .status(404)
                    .body(Cow::Owned(Vec::new()))
                    .unwrap(),
            }
        },
        )
        .with_ipc_handler(move |request: Request<String>| {
            let msg = request.body();
            let parsed: serde_json::Value = serde_json::from_str(msg).unwrap_or_default();
            let kind = parsed.get("type").and_then(|v| v.as_str()).unwrap_or("");
            match kind {
                "load_scene" => {
                    if let Some(path) = FileDialog::new().add_filter("Scene", &["json"]).pick_file() {
                        let data = fs::read_to_string(&path).unwrap_or_default();
                        let payload = json!({ "type": "scene_loaded", "path": path, "data": data });
                        let _ = ipc_sender.send(format!(
                            "window.__kengaStudioReceive({});",
                            payload.to_string()
                        ));
                    }
                }
                "save_scene" => {
                    if let Some(path) = FileDialog::new()
                        .add_filter("Scene", &["json"])
                        .set_file_name("scene.json")
                        .save_file()
                    {
                        let data = parsed
                            .get("data")
                            .and_then(|v| v.as_str())
                            .unwrap_or("[]");
                        let _ = fs::write(&path, data);
                        let payload = json!({ "type": "scene_saved", "path": path });
                        let _ = ipc_sender.send(format!(
                            "window.__kengaStudioReceive({});",
                            payload.to_string()
                        ));
                    }
                }
                "export_build" => {
                    if let Some(out_dir) = FileDialog::new().pick_folder() {
                        let public_src = root_for_ipc.join("public");
                        let mut exe_src = root_for_ipc.join("kengaquest.exe");
                        if !exe_src.is_file() {
                            exe_src = root_for_ipc
                                .join("demos")
                                .join("kengaquest")
                                .join("target")
                                .join("release")
                                .join("kengaquest.exe");
                        }
                        let public_dst = out_dir.join("public");
                        let _ = copy_dir(&public_src, &public_dst);
                        if exe_src.is_file() {
                            let _ = fs::copy(&exe_src, out_dir.join("kengaquest.exe"));
                        }
                        let payload = json!({ "type": "export_done", "path": out_dir });
                        let _ = ipc_sender.send(format!(
                            "window.__kengaStudioReceive({});",
                            payload.to_string()
                        ));
                    }
                }
                _ => {}
            }
        })
        .build(&window)
    {
        Ok(w) => w,
        Err(err) => {
            log_error(&format!("webview build failed: {}", err));
            return;
        }
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => *control_flow = ControlFlow::Exit,
                _ => {}
            },
            Event::MainEventsCleared => {
                while let Ok(script) = ipc_rx.try_recv() {
                    let _ = webview.evaluate_script(&script);
                }
            }
            Event::LoopDestroyed => {}
            _ => {}
        }
    });
}

fn log_line(level: &str, line: &str) {
    let path = log_path();
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let ts = Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(f, "[{}] [{}] {}", ts, level, line);
    }
}

fn log_info(line: &str) {
    log_line("INFO", line);
}

fn log_error(line: &str) {
    log_line("ERROR", line);
}

fn log_debug(line: &str) {
    log_line("DEBUG", line);
}

fn log_path() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    if let Ok(dir) = std::env::var("LOCALAPPDATA") {
        let base = PathBuf::from(dir).join("KengaAI");
        let _ = fs::create_dir_all(&base);
        return base.join("kenga_studio.log");
    }
    exe.parent()
        .map(|p| p.join("kenga_studio.log"))
        .unwrap_or_else(|| PathBuf::from("kenga_studio.log"))
}

fn set_work_dir() {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let _ = std::env::set_current_dir(parent);
        }
    }
}

fn find_public_root() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    let mut dir = exe.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."));
    for _ in 0..10 {
        if dir.join("public").join("index.html").is_file() {
            return dir.join("public");
        }
        if let Some(parent) = dir.parent() {
            dir = parent.to_path_buf();
        } else {
            break;
        }
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    cwd.join("public")
}

fn mime_type(path: &Path) -> &'static str {
    match path.extension().and_then(|s| s.to_str()).unwrap_or("") {
        "html" => "text/html",
        "js" => "application/javascript",
        "css" => "text/css",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

fn webview_data_dir() -> PathBuf {
    let mut base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.push("KengaAI");
    base.push("WebView2");
    let _ = fs::create_dir_all(&base);
    base
}

fn set_webview_user_data_dir() {
    let data_dir = webview_data_dir();
    std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", data_dir);
    log_debug(&format!(
        "WEBVIEW2_USER_DATA_FOLDER={}",
        webview_data_dir().display()
    ));
}

fn load_window_icon() -> Option<Icon> {
    let logo = find_logo_path();
    let image = image::open(logo).ok()?;
    let image = image
        .resize(256, 256, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    let (width, height) = image.dimensions();
    Icon::from_rgba(image.into_raw(), width, height).ok()
}

fn find_logo_path() -> PathBuf {
    let public_root = find_public_root();
    let base = public_root.parent().map(|p| p.to_path_buf()).unwrap_or(public_root);
    base.join("logo.jpg")
}

fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    if !dst.exists() {
        fs::create_dir_all(dst)?;
    }
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &target)?;
        } else {
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}
