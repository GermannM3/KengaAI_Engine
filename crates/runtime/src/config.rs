//! Window/runtime configuration and the [`Runtime`] facade.

use crate::input::{ActionInput, InputMap, RawInput};
use crate::time::FixedStep;

/// Largest accepted window dimension.
pub const MAX_DIMENSION: u32 = 16_384;
/// Largest accepted fixed step rate.
pub const MAX_FIXED_HZ: u32 = 1_000;
/// Largest accepted steps-per-frame limit.
pub const MAX_STEPS_LIMIT: u32 = 64;

/// How the game window is presented.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowMode {
    /// A normal resizable window of `width x height`.
    Windowed,
    /// Borderless fullscreen on the current monitor.
    BorderlessFullscreen,
    /// Exclusive fullscreen (frontend-dependent; may fall back to borderless).
    ExclusiveFullscreen,
}

impl WindowMode {
    pub fn is_fullscreen(self) -> bool {
        !matches!(self, WindowMode::Windowed)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            WindowMode::Windowed => "windowed",
            WindowMode::BorderlessFullscreen => "borderless",
            WindowMode::ExclusiveFullscreen => "exclusive",
        }
    }
}

/// Runtime and window configuration shared by frontends.
#[derive(Clone, Debug, PartialEq)]
pub struct RuntimeConfig {
    /// Window title (must not be blank).
    pub title: String,
    /// Windowed width in pixels (`1..=16384`).
    pub width: u32,
    /// Windowed height in pixels (`1..=16384`).
    pub height: u32,
    pub mode: WindowMode,
    /// Vertical sync (the frontend applies this to its surface).
    pub vsync: bool,
    /// Fixed simulation rate in Hz (`1..=1000`).
    pub fixed_hz: u32,
    /// Longest frame delta accepted, seconds (`> 0`, `<= 10`).
    pub max_frame: f32,
    /// Maximum fixed steps per frame (`1..=64`).
    pub max_steps: u32,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            title: "KengaAI Runtime".to_string(),
            width: 1280,
            height: 720,
            mode: WindowMode::Windowed,
            vsync: true,
            fixed_hz: 60,
            max_frame: FixedStep::DEFAULT_MAX_FRAME,
            max_steps: FixedStep::DEFAULT_MAX_STEPS,
        }
    }
}

impl RuntimeConfig {
    /// Check all fields; returns a human-readable error for the first problem.
    pub fn validate(&self) -> Result<(), String> {
        if self.title.trim().is_empty() {
            return Err("runtime: пустой заголовок окна".to_string());
        }
        if self.width == 0 || self.width > MAX_DIMENSION || self.height == 0 || self.height > MAX_DIMENSION {
            return Err(format!(
                "runtime: размер окна {}x{} вне диапазона 1..={}",
                self.width, self.height, MAX_DIMENSION
            ));
        }
        if self.fixed_hz == 0 || self.fixed_hz > MAX_FIXED_HZ {
            return Err(format!("runtime: частота фиксированного шага {} Гц вне диапазона 1..={}", self.fixed_hz, MAX_FIXED_HZ));
        }
        if !self.max_frame.is_finite() || self.max_frame <= 0.0 || self.max_frame > 10.0 {
            return Err(format!("runtime: max_frame {} вне диапазона (0, 10]", self.max_frame));
        }
        if self.max_steps == 0 || self.max_steps > MAX_STEPS_LIMIT {
            return Err(format!("runtime: max_steps {} вне диапазона 1..={}", self.max_steps, MAX_STEPS_LIMIT));
        }
        Ok(())
    }

    /// Build a [`FixedStep`] from `fixed_hz`, `max_frame` and `max_steps`.
    pub fn fixed_step(&self) -> FixedStep {
        FixedStep::from_hz(self.fixed_hz).with_limits(self.max_frame, self.max_steps)
    }

    /// Switch between windowed and borderless fullscreen (F11-style toggle).
    /// Exclusive fullscreen falls back to borderless on toggle.
    pub fn toggle_fullscreen(&mut self) {
        self.mode = if self.mode.is_fullscreen() {
            WindowMode::Windowed
        } else {
            WindowMode::BorderlessFullscreen
        };
    }

    /// Apply one CLI flag; returns `true` when the flag was recognised.
    ///
    /// Flags: `--windowed`, `--fullscreen`, `--exclusive`, `--vsync`,
    /// `--no-vsync`, `--width=N`, `--height=N`, `--hz=N`.
    pub fn parse_flag(&mut self, flag: &str) -> bool {
        match flag {
            "--windowed" => {
                self.mode = WindowMode::Windowed;
                true
            }
            "--fullscreen" => {
                self.mode = WindowMode::BorderlessFullscreen;
                true
            }
            "--exclusive" => {
                self.mode = WindowMode::ExclusiveFullscreen;
                true
            }
            "--vsync" => {
                self.vsync = true;
                true
            }
            "--no-vsync" => {
                self.vsync = false;
                true
            }
            _ => {
                if let Some(v) = flag.strip_prefix("--width=") {
                    if let Ok(w) = v.trim().parse::<u32>() {
                        self.width = w;
                        return true;
                    }
                    return false;
                }
                if let Some(v) = flag.strip_prefix("--height=") {
                    if let Ok(h) = v.trim().parse::<u32>() {
                        self.height = h;
                        return true;
                    }
                    return false;
                }
                if let Some(v) = flag.strip_prefix("--hz=") {
                    if let Ok(hz) = v.trim().parse::<u32>() {
                        self.fixed_hz = hz;
                        return true;
                    }
                    return false;
                }
                false
            }
        }
    }

    /// Apply every recognised flag from `args` in order; returns how many were
    /// applied. The result is not validated automatically.
    pub fn apply_args<S: AsRef<str>>(&mut self, args: &[S]) -> usize {
        args.iter().filter(|a| self.parse_flag(a.as_ref())).count()
    }
}

/// Facade tying runtime configuration, fixed timing and action input together.
///
/// ```
/// use kengai_runtime::{Binding, InputMap, RawInput, Runtime, RuntimeConfig};
///
/// let mut map = InputMap::new();
/// map.define("jump", &[Binding::key(b' ' as u16)]);
/// let mut rt = Runtime::new(RuntimeConfig::default(), map); // 60 Hz, 1280x720
/// let mut raw = RawInput::new();
/// raw.set_key(b' ' as u16, true);
/// let mut jumps = 0;
/// rt.for_each_step(1.0 / 60.0, &raw, |input, dt, _tick| {
///     if input.pressed("jump") { jumps += 1; }
///     let _ = dt;
/// });
/// assert_eq!(jumps, 1);
/// ```
#[derive(Clone, Debug)]
pub struct Runtime {
    config: RuntimeConfig,
    time: FixedStep,
    input: ActionInput,
    frame: u64,
}

impl Runtime {
    /// Build a runtime from a valid or invalid config (invalid values are
    /// sanitised by [`FixedStep`]; call [`Runtime::new_checked`] to reject them).
    pub fn new(config: RuntimeConfig, map: InputMap) -> Self {
        let time = config.fixed_step();
        Self {
            config,
            time,
            input: ActionInput::new(map),
            frame: 0,
        }
    }

    /// Validate `config` and build a runtime, or return the validation error.
    pub fn new_checked(config: RuntimeConfig, map: InputMap) -> Result<Self, String> {
        config.validate()?;
        Ok(Self::new(config, map))
    }

    pub fn config(&self) -> &RuntimeConfig {
        &self.config
    }

    /// Replace the configuration; validates first and rebuilds the fixed-step
    /// timing (accumulator and counters are kept when only non-timing fields
    /// change, otherwise the timing restarts).
    pub fn set_config(&mut self, config: RuntimeConfig) -> Result<(), String> {
        config.validate()?;
        let timing_changed = config.fixed_hz != self.config.fixed_hz
            || config.max_frame != self.config.max_frame
            || config.max_steps != self.config.max_steps;
        self.config = config;
        if timing_changed {
            self.time = self.config.fixed_step();
        }
        Ok(())
    }

    pub fn time(&self) -> &FixedStep {
        &self.time
    }

    pub fn input(&self) -> &ActionInput {
        &self.input
    }

    pub fn input_mut(&mut self) -> &mut ActionInput {
        &mut self.input
    }

    pub fn input_map_mut(&mut self) -> &mut InputMap {
        self.input.map_mut()
    }

    /// Number of frames started with [`begin_frame`](Self::begin_frame).
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Interpolation factor `0..1` for rendering between fixed ticks.
    pub fn alpha(&self) -> f32 {
        self.time.alpha()
    }

    /// Simulated time in seconds (completed ticks plus accumulator).
    pub fn sim_time(&self) -> f32 {
        self.time.time()
    }

    /// Start a frame: refresh action input from the raw devices, advance the
    /// fixed-step accumulator and return how many fixed steps to run.
    pub fn begin_frame(&mut self, frame_dt: f32, raw: &RawInput) -> u32 {
        self.input.update(raw);
        self.frame += 1;
        self.time.advance(frame_dt)
    }

    /// Advance one frame and call `f(&ActionInput, step_seconds, tick_index)`
    /// once per fixed step (tick indices are global and start at 0). The action
    /// edges are constant for the whole frame.
    pub fn for_each_step<F: FnMut(&ActionInput, f32, u64)>(&mut self, frame_dt: f32, raw: &RawInput, mut f: F) -> u32 {
        let n = self.begin_frame(frame_dt, raw);
        let first = self.time.tick_count() - n as u64;
        for i in 0..n {
            f(&self.input, self.time.step_seconds(), first + i as u64);
        }
        n
    }

    /// Drop accumulated time and all input edges (for example when the window
    /// loses focus or after a pause menu); counters are kept.
    pub fn pause_reset(&mut self) {
        self.time.reset();
        self.input.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Binding;

    #[test]
    fn default_config_is_valid_and_builds_fixed_step() {
        let cfg = RuntimeConfig::default();
        assert_eq!((cfg.width, cfg.height), (1280, 720));
        assert_eq!(cfg.mode, WindowMode::Windowed);
        assert!(cfg.vsync);
        assert_eq!(cfg.fixed_hz, 60);
        assert!(!cfg.mode.is_fullscreen());
        assert!(cfg.validate().is_ok());
        let step = cfg.fixed_step();
        assert!((step.hz() - 60.0).abs() < 1e-3);
        assert_eq!(step.max_frame(), cfg.max_frame);
        assert_eq!(step.max_steps(), cfg.max_steps);
        // Fluent toggle and mode helpers.
        let mut m = cfg.clone();
        m.toggle_fullscreen();
        assert_eq!(m.mode, WindowMode::BorderlessFullscreen);
        assert!(m.mode.is_fullscreen());
        m.toggle_fullscreen();
        assert_eq!(m.mode, WindowMode::Windowed);
        m.mode = WindowMode::ExclusiveFullscreen;
        m.toggle_fullscreen();
        assert_eq!(m.mode, WindowMode::Windowed, "exclusive toggles back to windowed");
        assert_eq!(WindowMode::Windowed.as_str(), "windowed");
        assert_eq!(WindowMode::BorderlessFullscreen.as_str(), "borderless");
        assert_eq!(WindowMode::ExclusiveFullscreen.as_str(), "exclusive");
    }

    #[test]
    fn validation_rejects_bad_fields() {
        let good = RuntimeConfig::default();
        let mut c = good.clone();
        c.title = "   ".into();
        assert!(c.validate().unwrap_err().contains("заголовок"));
        let mut c = good.clone();
        c.width = 0;
        assert!(c.validate().unwrap_err().contains("размер окна"));
        c.width = MAX_DIMENSION + 1;
        assert!(c.validate().is_err());
        c.width = 1280;
        c.height = 0;
        assert!(c.validate().is_err());
        let mut c = good.clone();
        c.fixed_hz = 0;
        assert!(c.validate().unwrap_err().contains("фиксированного шага"));
        c.fixed_hz = 5000;
        assert!(c.validate().is_err());
        let mut c = good.clone();
        c.max_frame = 0.0;
        assert!(c.validate().unwrap_err().contains("max_frame"));
        c.max_frame = f32::NAN;
        assert!(c.validate().is_err());
        c.max_frame = 11.0;
        assert!(c.validate().is_err());
        let mut c = good.clone();
        c.max_steps = 0;
        assert!(c.validate().unwrap_err().contains("max_steps"));
        c.max_steps = 65;
        assert!(c.validate().is_err());
    }

    #[test]
    fn flags_apply_in_order_and_ignore_unknown() {
        let mut cfg = RuntimeConfig::default();
        assert!(cfg.parse_flag("--fullscreen"));
        assert_eq!(cfg.mode, WindowMode::BorderlessFullscreen);
        assert!(cfg.parse_flag("--no-vsync") && !cfg.vsync);
        assert!(cfg.parse_flag("--vsync") && cfg.vsync);
        assert!(cfg.parse_flag("--windowed") && cfg.mode == WindowMode::Windowed);
        assert!(cfg.parse_flag("--exclusive") && cfg.mode == WindowMode::ExclusiveFullscreen);
        assert!(cfg.parse_flag("--width=1920") && cfg.width == 1920);
        assert!(cfg.parse_flag("--height=1080") && cfg.height == 1080);
        assert!(cfg.parse_flag("--hz=120") && cfg.fixed_hz == 120);
        assert!(!cfg.parse_flag("--width=abc") && cfg.width == 1920, "bad number leaves the value");
        assert!(cfg.parse_flag("--width=0") && cfg.width == 0, "0 parses; validate rejects it later");
        assert!(cfg.validate().is_err(), "0 width must be invalid");
        cfg.width = 1920;
        assert!(!cfg.parse_flag("--nope"));
        let args = ["--windowed", "--width=1600", "--height=900", "--hz=90", "--vsync", "--unknown", "--no-vsync"];
        let applied = cfg.apply_args(&args);
        assert_eq!(applied, 6, "six recognised flags out of seven");
        assert_eq!((cfg.width, cfg.height, cfg.fixed_hz), (1600, 900, 90));
        assert!(!cfg.vsync, "later flag wins");
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn runtime_facade_steps_input_and_time() {
        let mut map = InputMap::new();
        map.define("jump", &[Binding::key(32)]);
        map.define("move_left", &[Binding::key(65)]);
        map.define("move_right", &[Binding::key(68)]);
        let cfg = RuntimeConfig { fixed_hz: 50, ..RuntimeConfig::default() }; // 0.02 s step
        let mut rt = Runtime::new_checked(cfg, map).expect("valid config");
        assert_eq!(rt.frame(), 0);
        let mut raw = RawInput::new();
        raw.set_key(32, true).set_key(68, true);
        // 0.06 s at 50 Hz = 3 fixed steps in one frame; input edges stay constant.
        let mut seen = Vec::new();
        let n = rt.for_each_step(0.06, &raw, |input, dt, tick| {
            seen.push((dt, tick, input.pressed("jump"), input.held("jump"), input.axis("move_left", "move_right")));
        });
        assert_eq!(n, 3);
        assert_eq!(seen.len(), 3);
        assert_eq!(seen.iter().map(|s| s.1).collect::<Vec<_>>(), vec![0, 1, 2]);
        for s in &seen {
            assert!((s.0 - 0.02).abs() < 1e-6);
            assert!(s.2 && s.3, "jump pressed+held throughout the frame");
            assert!((s.4 - 1.0).abs() < 1e-6, "move axis right");
        }
        assert_eq!(rt.frame(), 1);
        assert_eq!(rt.time().tick_count(), 3);
        assert!((rt.sim_time() - 0.06).abs() < 1e-4, "sim time: {}", rt.sim_time());
        assert!(rt.alpha() < 1e-3);
        // Next frame: jump still held (edge gone), 0.03 s -> 1 step + alpha 0.5.
        let n = rt.begin_frame(0.03, &raw);
        assert_eq!(n, 1);
        assert!(!rt.input().pressed("jump") && rt.input().held("jump"));
        assert!((rt.alpha() - 0.5).abs() < 1e-3, "alpha: {}", rt.alpha());
        assert_eq!(rt.frame(), 2);
        // Releasing the key produces a released edge.
        raw.set_key(32, false);
        let _ = rt.begin_frame(0.02, &raw);
        assert!(rt.input().released("jump") && !rt.input().held("jump"));
        // pause_reset clears accumulator and edges without resetting counters.
        rt.pause_reset();
        assert_eq!(rt.alpha(), 0.0);
        assert!(!rt.input().held("move_right"));
        assert_eq!(rt.frame(), 3);
        assert!(rt.time().tick_count() > 0);
        // Rebinding through the runtime facade takes effect next frame.
        rt.input_map_mut().rebind("jump", 0, Binding::key(74)).unwrap();
        let mut raw2 = RawInput::new();
        raw2.set_key(74, true);
        let _ = rt.begin_frame(0.02, &raw2);
        assert!(rt.input().pressed("jump") && rt.input().held("jump"));
    }

    #[test]
    fn runtime_checked_config_and_set_config() {
        let mut cfg = RuntimeConfig::default();
        cfg.width = 0;
        let err = Runtime::new_checked(cfg.clone(), InputMap::new()).unwrap_err();
        assert!(err.contains("размер окна"), "error: {}", err);
        // new() (unchecked) still builds and sanitises timing via FixedStep.
        let mut rt = Runtime::new(cfg, InputMap::new());
        assert!(rt.time().step_seconds() > 0.0);
        let raw = RawInput::new();
        rt.begin_frame(1.0 / 60.0, &raw);
        let ticks = rt.time().tick_count();
        // Invalid set_config is rejected and leaves the runtime unchanged.
        let mut bad = RuntimeConfig::default();
        bad.fixed_hz = 0;
        assert!(rt.set_config(bad).is_err());
        assert_eq!(rt.time().tick_count(), ticks);
        // Changing only non-timing fields keeps the tick counters.
        let mut look = RuntimeConfig::default();
        look.width = 1600;
        look.height = 900;
        look.mode = WindowMode::BorderlessFullscreen;
        rt.set_config(look.clone()).unwrap();
        assert_eq!(rt.config(), &look);
        assert_eq!(rt.time().tick_count(), ticks);
        // Changing the fixed rate rebuilds the timing.
        let mut fast = look.clone();
        fast.fixed_hz = 120;
        rt.set_config(fast).unwrap();
        assert!((rt.time().hz() - 120.0).abs() < 1e-3);
        assert_eq!(rt.time().tick_count(), 0);
        // toggling via config() round-trip keeps validation green.
        let mut c = rt.config().clone();
        c.toggle_fullscreen();
        assert_eq!(c.mode, WindowMode::Windowed);
        assert!(c.validate().is_ok());
    }
}
