//! KengaAI Runtime: dependency-free runtime logic shared by game frontends.
//!
//! The crate contains the parts of a game loop that are pure logic and can be
//! tested without a window, a GPU or an audio device:
//!
//! - [`FixedStep`] — fixed-timestep accumulator: turns variable frame deltas
//!   into a bounded number of fixed simulation steps plus an interpolation
//!   `alpha` for rendering; reports dropped ticks under long hitches.
//! - [`RawInput`], [`Binding`], [`InputCode`], [`InputMap`], [`ActionInput`] —
//!   action-based input: raw device state (keys, mouse buttons, gamepad
//!   buttons/axes), bindings with scales and dead zones, per-frame
//!   pressed/held/released edges, `axis(negative, positive)` helper, conflict
//!   detection and rebinding.
//! - [`WindowMode`], [`RuntimeConfig`] — window/runtime configuration
//!   (resolution, windowed/borderless/exclusive, vsync, fixed rate, limits)
//!   with validation and simple CLI flags (`--windowed`, `--fullscreen`, …).
//! - [`Runtime`] — a small facade tying configuration, fixed timing and action
//!   input together (`begin_frame`, `for_each_step`).
//!
//! The crate has no dependencies, including no `winit`: the frontend feeds
//! [`RawInput`] each frame and runs its own simulation closure per fixed step
//! (for example `kengai_physics2d::World2D::step`), then renders with
//! [`FixedStep::alpha`].

pub mod config;
pub mod input;
pub mod time;

pub use config::{Runtime, RuntimeConfig, WindowMode};
pub use input::{
    ActionInput, Binding, InputCode, InputMap, RawInput, DEFAULT_DEADZONE, KEY_COUNT, MOUSE_BUTTONS,
    PAD_AXES, PAD_BUTTONS,
};
pub use time::FixedStep;
