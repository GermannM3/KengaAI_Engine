//! `kengai_shell` — windowed presentation shell for KengaAI Engine (P0-1).
//!
//! Provides a winit 0.30 window + wgpu surface, vsync by default, resize,
//! F11 fullscreen toggle, Esc-to-close, raw input ([`InputState`]: keyboard,
//! mouse, wheel, text), frame-pacing statistics ([`FpsCounter`]) and a
//! 1280×720 ARGB frame blit onto the surface (via `renderer_gpu::UiBlit`,
//! aspect-fit letterbox). The host implements [`FrameSource`]: once per frame
//! the shell calls [`FrameSource::update`] with the frame delta and the input
//! snapshot and presents the returned 1280×720 pixels.
//!
//! ```no_run
//! use kengai_shell::{run, FrameSource, InputState, Key, ShellConfig};
//!
//! struct Demo;
//! impl FrameSource for Demo {
//!     fn update(&mut self, _dt: f32, input: &mut InputState) -> Option<Vec<u32>> {
//!         if input.was_pressed(Key::Space) { /* pause */ }
//!         Some(vec![0xFF10_1828; 1280 * 720])
//!     }
//! }
//! run(ShellConfig::default(), Box::new(Demo)).expect("window");
//! ```
//!
//! The window title is updated with the measured FPS and the total frame
//! counter (`<title> — 60 FPS · кадр 1234`); a line per averaging window is
//! printed to stdout when `print_stats` is enabled.

pub mod fps;
pub mod input;

use std::sync::Arc;
use std::time::{Duration, Instant};

use renderer_gpu::{wgpu, UiBlit};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

pub use fps::{FpsCounter, FpsReport};
pub use input::{map_key, InputState, Key};

/// Frame size expected by the shell presenter (ARGB `u32`, 1280×720).
pub const FRAME_W: u32 = 1280;
pub const FRAME_H: u32 = 720;

/// Shell configuration.
#[derive(Clone, Debug)]
pub struct ShellConfig {
    /// Base window title (FPS and frame counter are appended automatically).
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub min_width: u32,
    pub min_height: u32,
    /// `true` = `AutoVsync`, `false` = `AutoNoVsync`.
    pub vsync: bool,
    /// Start borderless fullscreen (F11 toggles at runtime).
    pub fullscreen: bool,
    /// Close the window when Escape is pressed.
    pub exit_on_escape: bool,
    /// Exit automatically after this many rendered frames.
    pub max_frames: Option<u64>,
    /// Print one `[kengai_shell] ...` line per FPS averaging window.
    pub print_stats: bool,
}

impl Default for ShellConfig {
    fn default() -> Self {
        ShellConfig {
            title: "KengaAI".to_string(),
            width: 1280,
            height: 720,
            min_width: 800,
            min_height: 450,
            vsync: true,
            fullscreen: false,
            exit_on_escape: true,
            max_frames: None,
            print_stats: true,
        }
    }
}

/// Host callback: produce one 1280×720 ARGB frame per shell tick.
pub trait FrameSource {
    /// Called once per frame. `dt` is the wall-clock delta in seconds clamped
    /// to `0.1`; `input` is the raw input snapshot (edges are cleared after the
    /// call). Return `Some(pixels)` (len >= 1280×720) to present, or `None` to
    /// skip presenting this frame.
    fn update(&mut self, dt: f32, input: &mut InputState) -> Option<Vec<u32>>;

    /// Called when the window/backbuffer size changed (physical pixels).
    fn on_resize(&mut self, _width: u32, _height: u32) {}

    /// Called once when the shell exits.
    fn shutdown(&mut self) {}
}

struct GpuState {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    blit: UiBlit,
    adapter_name: String,
    backend: wgpu::Backend,
}

struct Shell {
    cfg: ShellConfig,
    source: Box<dyn FrameSource>,
    window: Option<Arc<Window>>,
    gpu: Option<GpuState>,
    input: InputState,
    last: Instant,
    counter: FpsCounter,
    last_title: Instant,
    finished: bool,
}

impl Shell {
    fn new(cfg: ShellConfig, source: Box<dyn FrameSource>) -> Self {
        let now = Instant::now();
        Shell {
            cfg,
            source,
            window: None,
            gpu: None,
            input: InputState::new(),
            last: now,
            counter: FpsCounter::new(1.0),
            last_title: now,
            finished: false,
        }
    }

    fn configure_surface(&mut self, width: u32, height: u32) {
        let Some(gpu) = self.gpu.as_mut() else { return };
        gpu.config.width = width.max(1);
        gpu.config.height = height.max(1);
        gpu.surface.configure(&gpu.device, &gpu.config);
    }

    fn shutdown(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.source.shutdown();
        println!(
            "[kengai_shell] closed: {} frames in {:.1} s, average {:.1} FPS",
            self.counter.total_frames(),
            self.counter.total_time(),
            self.counter.average_fps()
        );
    }

    fn present(&mut self, pixels: &[u32]) {
        let Some(gpu) = self.gpu.as_mut() else { return };
        let frame = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) => f,
            wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                gpu.surface.configure(&gpu.device, &gpu.config);
                return;
            }
            _ => return,
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        gpu.blit.draw(&gpu.device, &gpu.queue, &view, pixels, gpu.config.width, gpu.config.height);
        frame.present();
    }

    fn update_title(&mut self, force: bool) {
        if !force && self.last_title.elapsed() < Duration::from_millis(250) {
            return;
        }
        self.last_title = Instant::now();
        let Some(window) = &self.window else { return };
        let fps = if self.counter.fps() > 0.0 { self.counter.fps() } else { self.counter.average_fps() };
        window.set_title(&format!(
            "{} — {:.0} FPS · кадр {}",
            self.cfg.title,
            fps,
            self.counter.total_frames()
        ));
    }

    fn step(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() || self.gpu.is_none() {
            return;
        }
        if self.cfg.exit_on_escape && self.input.was_pressed(Key::Escape) {
            self.shutdown();
            event_loop.exit();
            return;
        }
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().clamp(0.0, 0.1);
        self.last = now;

        let pixels = self.source.update(dt, &mut self.input);
        self.input.end_frame();
        let report = self.counter.tick(dt);

        if let Some(px) = pixels {
            if px.len() >= (FRAME_W * FRAME_H) as usize {
                self.present(&px);
            }
        }
        if let Some(rep) = report {
            if self.cfg.print_stats {
                println!(
                    "[kengai_shell] frame {} · {:.1} FPS · worst {:.1} ms",
                    rep.total_frames,
                    rep.fps,
                    rep.worst_dt * 1000.0
                );
            }
            self.update_title(true);
        } else {
            self.update_title(false);
        }

        if let Some(max) = self.cfg.max_frames {
            if self.counter.total_frames() >= max {
                self.shutdown();
                event_loop.exit();
            }
        }
    }
}

impl ApplicationHandler for Shell {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let mut attrs = Window::default_attributes()
            .with_title(self.cfg.title.clone())
            .with_inner_size(PhysicalSize::new(self.cfg.width.max(1), self.cfg.height.max(1)))
            .with_min_inner_size(PhysicalSize::new(self.cfg.min_width.max(1), self.cfg.min_height.max(1)));
        if self.cfg.fullscreen {
            attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("[kengai_shell] window creation failed: {e}");
                event_loop.exit();
                return;
            }
        };
        let gpu = match pollster::block_on(create_gpu(window.clone(), self.cfg.vsync)) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("[kengai_shell] GPU init failed: {e}");
                event_loop.exit();
                return;
            }
        };
        println!(
            "[kengai_shell] window {}x{}, surface {:?}, present {:?}, adapter {} ({:?})",
            gpu.config.width, gpu.config.height, gpu.config.format, gpu.config.present_mode, gpu.adapter_name, gpu.backend
        );
        self.window = Some(window);
        self.gpu = Some(gpu);
        self.last = Instant::now();
        self.last_title = Instant::now();
        self.input.reset();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.shutdown();
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    self.configure_surface(size.width, size.height);
                    self.source.on_resize(size.width, size.height);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    if code == KeyCode::F11 && event.state == ElementState::Pressed && !event.repeat {
                        if let Some(w) = &self.window {
                            let full = w.fullscreen().is_some();
                            w.set_fullscreen(if full { None } else { Some(Fullscreen::Borderless(None)) });
                        }
                    }
                    if let Some(k) = map_key(code) {
                        match event.state {
                            ElementState::Pressed => {
                                self.input.key_down(k, event.repeat);
                                if !event.repeat {
                                    if let Some(t) = &event.text {
                                        self.input.text.push_str(t.as_str());
                                    }
                                }
                            }
                            ElementState::Released => self.input.key_up(k),
                        }
                    }
                }
            }
            WindowEvent::Focused(focused) => {
                if !focused {
                    self.input.clear_held();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = [position.x as f32, position.y as f32];
                self.input.mouse_delta[0] += p[0] - self.input.mouse[0];
                self.input.mouse_delta[1] += p[1] - self.input.mouse[1];
                self.input.mouse = p;
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let down = state == ElementState::Pressed;
                match button {
                    MouseButton::Left => self.input.mouse_left = down,
                    MouseButton::Right => self.input.mouse_right = down,
                    _ => {}
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let d = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                self.input.wheel += d;
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.step(event_loop);
    }
}

async fn create_gpu(window: Arc<Window>, vsync: bool) -> Result<GpuState, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        flags: wgpu::InstanceFlags::default(),
        memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
        backend_options: wgpu::BackendOptions::default(),
        display: None,
    });
    let size = window.inner_size();
    let surface = instance
        .create_surface(window)
        .map_err(|e| format!("create_surface: {e}"))?;
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        })
        .await
        .map_err(|e| format!("request_adapter: {e}"))?;
    let info = adapter.get_info();
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("kengai_shell"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::default(),
            trace: wgpu::Trace::Off,
        })
        .await
        .map_err(|e| format!("request_device: {e}"))?;
    let caps = surface.get_capabilities(&adapter);
    let format = caps
        .formats
        .iter()
        .copied()
        .find(|f| matches!(f, wgpu::TextureFormat::Bgra8UnormSrgb | wgpu::TextureFormat::Rgba8UnormSrgb))
        .or_else(|| caps.formats.first().copied())
        .unwrap_or(wgpu::TextureFormat::Bgra8UnormSrgb);
    let present_mode = if vsync { wgpu::PresentMode::AutoVsync } else { wgpu::PresentMode::AutoNoVsync };
    let alpha_mode = caps.alpha_modes.first().copied().unwrap_or(wgpu::CompositeAlphaMode::Auto);
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        width: size.width.max(1),
        height: size.height.max(1),
        present_mode,
        alpha_mode,
        desired_maximum_frame_latency: 2,
        view_formats: Vec::new(),
    };
    surface.configure(&device, &config);
    let blit = UiBlit::new(&device, format);
    Ok(GpuState {
        surface,
        device,
        queue,
        config,
        blit,
        adapter_name: info.name,
        backend: info.backend,
    })
}

/// Open the window and run `source` until the window is closed (CloseRequested,
/// Escape when `exit_on_escape`, or `max_frames` reached).
pub fn run(cfg: ShellConfig, source: Box<dyn FrameSource>) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| format!("event loop: {e}"))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut shell = Shell::new(cfg, source);
    event_loop.run_app(&mut shell).map_err(|e| format!("run_app: {e}"))
}

/// Letterbox helper: returns the destination rectangle `(x, y, w, h)` of a
/// `src_w`×`src_h` frame fitted into `dst_w`×`dst_h` preserving aspect ratio
/// (same math as the presenter; exposed for hosts that draw their own overlays).
pub fn fit_rect(src_w: f32, src_h: f32, dst_w: f32, dst_h: f32) -> (f32, f32, f32, f32) {
    if src_w <= 0.0 || src_h <= 0.0 || dst_w <= 0.0 || dst_h <= 0.0 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let scale = (dst_w / src_w).min(dst_h / src_h);
    let w = src_w * scale;
    let h = src_h * scale;
    ((dst_w - w) * 0.5, (dst_h - h) * 0.5, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_rect_letterboxes_and_pillarboxes() {
        // 16:9 source into 16:9 target -> fills
        assert_eq!(fit_rect(1280.0, 720.0, 1920.0, 1080.0), (0.0, 0.0, 1920.0, 1080.0));
        // 4:3 target -> letterbox top/bottom
        let (x, y, w, h) = fit_rect(1280.0, 720.0, 1024.0, 768.0);
        assert_eq!((x, w, h), (0.0, 1024.0, 576.0));
        assert!((y - 96.0).abs() < 1e-3);
        // ultra-wide target -> pillarbox left/right
        let (x, y, w, h) = fit_rect(1280.0, 720.0, 2560.0, 720.0);
        assert_eq!((y, w, h), (0.0, 1280.0, 720.0));
        assert!((x - 640.0).abs() < 1e-3);
        // degenerate sizes -> zero rect
        assert_eq!(fit_rect(0.0, 720.0, 100.0, 100.0), (0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn default_config_is_1280x720_vsync_esc() {
        let c = ShellConfig::default();
        assert_eq!((c.width, c.height), (1280, 720));
        assert!(c.vsync && c.exit_on_escape && !c.fullscreen);
        assert_eq!(c.max_frames, None);
    }
}
