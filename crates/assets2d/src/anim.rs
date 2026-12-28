//! Clip library and frame-accurate 2D animation state machine.

use std::collections::BTreeMap;

use crate::manifest::{ActorDef, AnimManifest, MotionSpec, StateDef, DEFAULT_FPS};

/// A resolved animation clip (one state of an actor).
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    /// Texture paths in frame order (relative to the asset root).
    pub textures: Vec<String>,
    /// Frames per second (>= 0.01).
    pub fps: f32,
    /// Loop the frames forever (when false the clip finishes after `hold_s`
    /// or after the last frame).
    pub looped: bool,
    /// Explicit pose hold in seconds (non-looping clips).
    pub hold_s: Option<f32>,
    /// Parsed motion parameters.
    pub motion: MotionSpec,
}

impl Clip {
    /// Build a clip from a manifest state; `fallback_texture` is used when the
    /// state itself lists no texture (e.g. werewolf `hit`).
    pub fn from_state(def: &StateDef, fallback_texture: Option<&str>) -> Option<Clip> {
        let mut textures = def.textures.clone();
        if textures.is_empty() {
            if let Some(t) = fallback_texture {
                textures.push(t.to_string());
            }
        }
        if textures.is_empty() {
            return None;
        }
        Some(Clip {
            textures,
            fps: def.fps.unwrap_or(DEFAULT_FPS).max(0.01),
            looped: def.looped,
            hold_s: def.hold_s,
            motion: def.motion.clone(),
        })
    }

    /// Total duration in seconds: `hold_s` when set, else `frames / fps`.
    pub fn duration(&self) -> f32 {
        if let Some(h) = self.hold_s {
            h.max(0.0)
        } else {
            self.textures.len() as f32 / self.fps
        }
    }

    /// Frame index at playback time `t` (seconds since the state started).
    pub fn frame_at(&self, t: f32) -> usize {
        let n = self.textures.len();
        if n <= 1 {
            return 0;
        }
        let raw = (t.max(0.0) * self.fps).floor() as i64;
        if self.looped {
            raw.rem_euclid(n as i64) as usize
        } else {
            (raw.max(0) as usize).min(n - 1)
        }
    }

    /// Texture of the current frame.
    pub fn texture_at(&self, t: f32) -> &str {
        &self.textures[self.frame_at(t)]
    }
}

/// Actor definition plus resolved clips (states without a texture are skipped).
#[derive(Debug, Clone)]
pub struct ActorAnim {
    pub def: ActorDef,
    pub clips: BTreeMap<String, Clip>,
}

/// Library of actors/clips built from a manifest.
#[derive(Debug, Clone, Default)]
pub struct Library {
    pub actors: BTreeMap<String, ActorAnim>,
}

impl Library {
    /// Resolve every actor state into a clip. States with neither textures nor
    /// an actor-level texture (e.g. the werewolf `hit` hit-reaction state) are
    /// left out of `clips` but stay in `def.states` (their motion is still
    /// available).
    pub fn from_manifest(m: &AnimManifest) -> Library {
        let mut actors = BTreeMap::new();
        for (name, def) in &m.actors {
            let mut clips = BTreeMap::new();
            for (sname, st) in &def.states {
                if let Some(clip) = Clip::from_state(st, def.texture.as_deref()) {
                    clips.insert(sname.clone(), clip);
                }
            }
            actors.insert(name.clone(), ActorAnim { def: def.clone(), clips });
        }
        Library { actors }
    }

    pub fn actor(&self, actor: &str) -> Option<&ActorAnim> {
        self.actors.get(actor)
    }

    pub fn clip(&self, actor: &str, state: &str) -> Option<&Clip> {
        self.actors.get(actor)?.clips.get(state)
    }

    /// Compact human-readable summary for logs: `hero(idle,run,cast,...)`.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        for (name, a) in &self.actors {
            let states: Vec<&str> = a.clips.keys().map(|s| s.as_str()).collect();
            parts.push(format!("{}({})", name, states.join(",")));
        }
        parts.join(" ")
    }
}

/// Animation state machine: current state + elapsed time.
#[derive(Debug, Clone, PartialEq)]
pub struct Animator {
    pub actor: String,
    pub state: String,
    pub time: f32,
}

impl Animator {
    pub fn new(actor: &str) -> Self {
        Animator { actor: actor.to_string(), state: String::new(), time: 0.0 }
    }

    /// Switch to `state`. Restarting the same state keeps the elapsed time
    /// (so repeated `play("run")` calls do not reset the walk cycle); switching
    /// to a different state resets `time` to 0.
    pub fn play(&mut self, state: &str) {
        if self.state != state {
            self.state = state.to_string();
            self.time = 0.0;
        }
    }

    /// Advance by `dt` seconds. Non-looping clips clamp at their duration.
    pub fn tick(&mut self, dt: f32, clip: &Clip) {
        let dt = dt.max(0.0);
        self.time += dt;
        if !clip.looped {
            let d = clip.duration();
            if self.time > d {
                self.time = d;
            }
        }
    }

    /// True when a non-looping clip has played to its end.
    pub fn finished(&self, clip: &Clip) -> bool {
        !clip.looped && self.time >= clip.duration()
    }

    /// Current frame index.
    pub fn frame(&self, clip: &Clip) -> usize {
        clip.frame_at(self.time)
    }

    /// Current texture path and frame index using `lib`.
    pub fn sample<'a>(&self, lib: &'a Library) -> Option<(&'a str, usize)> {
        let clip = lib.clip(&self.actor, &self.state)?;
        let f = clip.frame_at(self.time);
        Some((clip.textures[f].as_str(), f))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::parse_manifest;

    const SAMPLE: &str = r#"{
      "hero": {"height_m": 2.25, "states": {
        "idle": {"texture": "hero_idle.png", "loop": true, "motion": "bob 0.02 m @ 2.2 Hz"},
        "run": {"textures": ["run_a.png", "run_b.png", "run_c.png", "run_d.png"], "fps": 10.0, "loop": true},
        "cast": {"texture": "cast.png", "hold_s": 0.36},
        "slash": {"texture": "slash.png", "hold_s": 0.30}
      }},
      "wolf": {"states": {
        "idle": {"texture": "w_idle.png", "loop": true},
        "walk": {"textures": ["w_idle.png", "w_walk.png"], "fps": 5.9, "loop": true},
        "lunge": {"texture": "w_lunge.png", "hold_s": 0.40, "motion": "scale pulse 1.14/0.90 -> 1.0"},
        "hit": {"motion": "scale pulse 1.0 + 0.22*flash, decay 0.14 s"}
      }}
    }"#;

    #[test]
    fn looping_clip_frames_and_wrap() {
        let clip = Clip {
            textures: vec!["a".into(), "b".into(), "c".into(), "d".into()],
            fps: 10.0,
            looped: true,
            hold_s: None,
            motion: MotionSpec::default(),
        };
        assert_eq!(clip.frame_at(0.0), 0);
        assert_eq!(clip.frame_at(0.05), 0);
        assert_eq!(clip.frame_at(0.10), 1);
        assert_eq!(clip.frame_at(0.35), 3);
        assert_eq!(clip.frame_at(0.40), 0); // wrapped
        assert_eq!(clip.frame_at(1.02), 2);
        assert_eq!(clip.texture_at(0.25), "c");
        assert!((clip.duration() - 0.4).abs() < 1e-6);
    }

    #[test]
    fn hold_clip_is_static_and_finishes() {
        let clip = Clip {
            textures: vec!["cast.png".into()],
            fps: 8.0,
            looped: false,
            hold_s: Some(0.36),
            motion: MotionSpec::default(),
        };
        assert_eq!(clip.frame_at(0.0), 0);
        assert_eq!(clip.frame_at(5.0), 0);
        assert!((clip.duration() - 0.36).abs() < 1e-6);
        let mut an = Animator::new("hero");
        an.play("cast");
        an.tick(0.2, &clip);
        assert!(!an.finished(&clip));
        an.tick(0.5, &clip);
        assert!(an.finished(&clip));
        assert!((an.time - 0.36).abs() < 1e-6, "clamped at duration");
    }

    #[test]
    fn non_loop_multi_frame_clamps_on_last_frame() {
        let clip = Clip {
            textures: vec!["a".into(), "b".into(), "c".into()],
            fps: 6.0,
            looped: false,
            hold_s: None,
            motion: MotionSpec::default(),
        };
        assert_eq!(clip.frame_at(0.0), 0);
        assert_eq!(clip.frame_at(0.20), 1);
        assert_eq!(clip.frame_at(0.50), 3 - 1);
        assert_eq!(clip.frame_at(99.0), 2);
        let mut an = Animator::new("x");
        an.play("go");
        an.tick(10.0, &clip);
        assert!(an.finished(&clip));
        assert!((an.time - 0.5).abs() < 1e-5);
    }

    #[test]
    fn play_same_state_keeps_time_other_state_resets() {
        let clip = Clip {
            textures: vec!["a".into(), "b".into()],
            fps: 4.0,
            looped: true,
            hold_s: None,
            motion: MotionSpec::default(),
        };
        let mut an = Animator::new("hero");
        an.play("run");
        an.tick(0.30, &clip);
        an.play("run");
        assert!((an.time - 0.30).abs() < 1e-6, "same state keeps phase");
        an.play("idle");
        assert_eq!(an.time, 0.0, "state switch resets time");
        an.play("run");
        assert_eq!(an.time, 0.0);
    }

    #[test]
    fn library_skips_texless_states_but_keeps_motion() {
        let man = parse_manifest(SAMPLE).unwrap();
        let lib = Library::from_manifest(&man);
        let hero = lib.actor("hero").unwrap();
        assert_eq!(hero.def.height_m, Some(2.25));
        assert!(hero.clips.contains_key("run"));
        assert!(hero.clips.contains_key("cast"));
        let cast = lib.clip("hero", "cast").unwrap();
        assert_eq!(cast.hold_s, Some(0.36));
        assert!(!cast.looped);
        let wolf = lib.actor("wolf").unwrap();
        assert!(!wolf.clips.contains_key("hit"), "hit has no texture -> no clip");
        assert_eq!(wolf.def.states["hit"].motion.decay_s, Some(0.14));
        let lunge = lib.clip("wolf", "lunge").unwrap();
        assert_eq!(lunge.motion.scale_pulse, Some([1.14, 0.90, 1.0]));
        assert_eq!(lib.clip("wolf", "walk").unwrap().fps, 5.9);
        assert!(lib.summary().contains("hero("));
    }

    #[test]
    fn sample_returns_texture_and_frame() {
        let man = parse_manifest(SAMPLE).unwrap();
        let lib = Library::from_manifest(&man);
        let mut an = Animator::new("wolf");
        an.play("walk");
        an.tick(0.0, lib.clip("wolf", "walk").unwrap());
        assert_eq!(an.sample(&lib), Some(("w_idle.png", 0)));
        an.tick(0.18, lib.clip("wolf", "walk").unwrap()); // 0.18 * 5.9 = 1.06 -> frame 1
        assert_eq!(an.sample(&lib), Some(("w_walk.png", 1)));
        an.play("lunge");
        an.tick(0.10, lib.clip("wolf", "lunge").unwrap());
        assert_eq!(an.sample(&lib), Some(("w_lunge.png", 0)));
        an.play("missing");
        assert_eq!(an.sample(&lib), None);
    }
}
