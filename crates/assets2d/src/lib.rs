//! `kengai_assets2d` — 2D asset pipeline for KengaAI Engine.
//!
//! * [`image_io`] — decode PNG/WebP (and JPEG/other `image` formats) into RGBA8,
//!   optional box-filtered mip chain for plates and sprites;
//! * [`manifest`] — parse JSON animation manifests (actor states with one or
//!   more textures, `fps`, `hold_s`, `loop`, human-readable `motion` strings
//!   parsed into [`manifest::MotionSpec`]);
//! * [`anim`] — clip library and a small frame-accurate animation state machine
//!   ([`anim::Library`], [`anim::Clip`], [`anim::Animator`]);
//! * [`hotreload`] — [`hotreload::HotManifest`]: reloads a manifest file when it changes
//!   on disk (content-hash based), keeping the previous state on parse errors.
//!
//! The crate is CPU-only (no GPU): upload [`image_io::ImageData`] into
//! `renderer_2d::Texture::from_rgba` or any other renderer.

pub mod anim;
pub mod hotreload;
pub mod image_io;
pub mod manifest;
