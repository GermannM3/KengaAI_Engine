//! Clip library and frame-accurate 2D animation state machine.

use std::collections::BTreeMap;

use crate::manifest::{ActorDef, AnimManifest, FrameEvent, MotionSpec, StateDef, DEFAULT_FPS};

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
    /// Sprite-sheet frame size in pixels `[w, h]` (from `frame_w`/`frame_h`).
    pub frame_size: Option<[u32; 2]>,
    /// Normalized anchor `[x, y]` (`[0.5, 1.0]` = bottom-center).
    pub anchor: Option<[f32; 2]>,
    /// Normalized hitbox `[x, y, w, h]`.
    pub hitbox: Option<[f32; 4]>,
    /// Frame events (sorted by frame).
    pub events: Vec<FrameEvent>,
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
            frame_size: match (def.frame_w, def.frame_h) {
                (Some(w), Some(h)) => Some([w.max(1), h.max(1)]),
                _ => None,
            },
            anchor: def.anchor,
            hitbox: def.hitbox,
            events: def.events.clone(),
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

    /// Names of the events attached to `frame` (in manifest order).
    pub fn events_for_frame(&self, frame: usize) -> Vec<&str> {
        self.events
            .iter()
            .filter(|e| e.frame as usize == frame)
            .map(|e| e.name.as_str())
            .collect()
    }

    /// Events crossed when playback advances from `prev_time` to `new_time`
    /// (frames strictly after `prev_time`'s frame and up to `new_time`'s frame).
    /// Wraps around for looping clips; returns each event name once per crossing.
    pub fn events_between(&self, prev_time: f32, new_time: f32) -> Vec<&str> {
        let n = self.textures.len();
        if n == 0 || self.events.is_empty() || new_time <= prev_time {
            return Vec::new();
        }
        let f0 = (prev_time.max(0.0) * self.fps).floor() as i64;
        let f1 = (new_time.max(0.0) * self.fps).floor() as i64;
        let mut out = Vec::new();
        let last = (f1 - f0).min(n as i64 * 2);
        for step in 1..=last {
            let fi = (f0 + step).rem_euclid(n as i64) as usize;
            for e in &self.events {
                if e.frame as usize == fi {
                    out.push(e.name.as_str());
                }
            }
        }
        out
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
            frame_size: None,
            anchor: None,
            hitbox: None,
            events: Vec::new(),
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
            frame_size: None,
            anchor: None,
            hitbox: None,
            events: Vec::new(),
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
            frame_size: None,
            anchor: None,
            hitbox: None,
            events: Vec::new(),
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
            frame_size: None,
            anchor: None,
            hitbox: None,
            events: Vec::new(),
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

    #[test]
    fn clip_metadata_and_frame_events() {
        let man = parse_manifest(r#"{"hero":{"states":{
            "slash":{"texture":"s1.png","frame_w":64,"frame_h":64,"anchor":[0.5,1.0],"hitbox":[0.1,0.2,0.8,0.8],"hold_s":0.30,
                     "events":[{"frame":0,"name":"swing"},{"frame":2,"name":"hit"}]},
            "idle":{"texture":"i.png","loop":true,"events":{"1":"step","3":"breath"}}
        }}}"#).unwrap();
        let lib = Library::from_manifest(&man);
        let slash = lib.clip("hero", "slash").unwrap();
        assert_eq!(slash.frame_size, Some([64, 64]));
        assert_eq!(slash.anchor, Some([0.5, 1.0]));
        assert_eq!(slash.hitbox, Some([0.1, 0.2, 0.8, 0.8]));
        assert_eq!(slash.events_for_frame(0), vec!["swing"]);
        let idle = lib.clip("hero", "idle").unwrap();
        assert_eq!(idle.events_for_frame(1), vec!["step"]);
        assert_eq!(idle.events_for_frame(2), Vec::<&str>::new());
        // events crossed while advancing (idle has 1 frame, events on frames 1 and 3 -> none on frame 0 only)
        let multi = Clip {
            textures: vec!["f0".into(), "f1".into(), "f2".into(), "f3".into()],
            fps: 10.0,
            looped: true,
            hold_s: None,
            motion: MotionSpec::default(),
            frame_size: None,
            anchor: None,
            hitbox: None,
            events: vec![
                FrameEvent { frame: 1, name: "step".into() },
                FrameEvent { frame: 3, name: "breath".into() },
            ],
        };
        assert_eq!(multi.events_between(0.0, 0.05), Vec::<&str>::new());
        assert_eq!(multi.events_between(0.0, 0.15), vec!["step"]);
        assert_eq!(multi.events_between(0.15, 0.35), vec!["breath"]);
        assert_eq!(multi.events_between(0.35, 0.45), Vec::<&str>::new()); // frame 0 has no event
        assert_eq!(multi.events_between(0.45, 0.55), vec!["step"]); // loop wraps to frame 1
        assert!(multi.events_between(0.5, 0.5).is_empty());
    }
}
