//! JSON animation manifest: actors, states (textures, fps, hold, loop) and
//! parsed `motion` strings.
//!
//! The format matches the NightWatch `anim_manifest.json` (and is a superset
//! of it): top-level keys are actors, free-form string keys (`_comment`,
//! `notes`) are kept as notes. An actor object may contain `height_m`,
//! `anchor`, `texture` and `states`; `states` is either a map of state objects
//! (`texture` / `textures`, `fps`, `loop`, `hold_s` (number or string),
//! `motion`, `flip_h`) or a plain list of state names that inherit the actor
//! texture.
//!
//! `motion` strings are human-written; [`parse_motion`] extracts the numeric
//! parameters the engine understands (`bob`, scale pulses, hit flash + decay,
//! death squash / sink / rotate).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Default frame rate when a state has no `fps` (single-texture holds ignore it).
pub const DEFAULT_FPS: f32 = 8.0;

/// Parsed motion parameters from a state's `motion` string.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct MotionSpec {
    /// Vertical bob amplitude in metres (e.g. `bob 0.02 m @ 2.2 Hz`).
    pub bob_m: Option<f32>,
    /// Vertical bob frequency in Hz.
    pub bob_hz: Option<f32>,
    /// `scale pulse x/y -> target` (e.g. `1.14/0.90 -> 1.0`): [x, y, target].
    pub scale_pulse: Option<[f32; 3]>,
    /// Flash-driven scale gain from `1.0 + 0.22*flash` (0.22).
    pub hit_flash_gain: Option<f32>,
    /// Decay time for the hit pulse in seconds (`decay 0.14 s`).
    pub decay_s: Option<f32>,
    /// Death squash target `(x, y, z)` from `squash scale -> (1.25, 0.22, 1.0)`.
    pub squash: Option<[f32; 3]>,
    /// Sink amount in metres from `sink y -0.25`.
    pub sink_m: Option<f32>,
    /// Z rotation in radians (`rotate z 0.5`).
    pub rotate_rad: Option<f32>,
    /// Duration of the rotation in seconds (`over 0.38 s`).
    pub rotate_s: Option<f32>,
}

fn floats_in(s: &str) -> Vec<f32> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_digit() || (c == b'-' && i + 1 < b.len() && (b[i + 1].is_ascii_digit() || b[i + 1] == b'.')) {
            let start = i;
            i += 1;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                i += 1;
            }
            if let Ok(v) = s[start..i].parse::<f32>() {
                out.push(v);
            }
        } else {
            i += 1;
        }
    }
    out
}

/// Extract the first number in a string (`"0.24 (hit) / 0.5 (ward cast)"` -> 0.24).
pub fn first_float(s: &str) -> Option<f32> {
    floats_in(s).into_iter().next()
}

/// Parse a human-readable motion string into numeric parameters.
///
/// ```
/// use kengai_assets2d::manifest::parse_motion;
/// let m = parse_motion("bob 0.09 m @ 9 Hz");
/// assert_eq!(m.bob_m, Some(0.09));
/// assert_eq!(m.bob_hz, Some(9.0));
/// ```
/// Split a motion string on `,`/`;` outside parentheses (so `(1.25, 0.22, 1.0)` stays intact).
fn split_clauses(raw: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (i, ch) in raw.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' | ';' if depth <= 0 => {
                out.push(&raw[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&raw[start..]);
    out
}

pub fn parse_motion(raw: &str) -> MotionSpec {
    let mut m = MotionSpec::default();
    for clause in split_clauses(raw) {
        let c = clause.trim();
        let low = c.to_lowercase();
        let nums = floats_in(c);
        if low.contains("bob") {
            if nums.len() >= 2 {
                m.bob_m = Some(nums[0]);
                m.bob_hz = Some(nums[1]);
            } else if nums.len() == 1 {
                m.bob_m = Some(nums[0]);
            }
        } else if low.contains("squash") {
            if nums.len() >= 2 {
                m.squash = Some([nums[0], nums[1], *nums.get(2).unwrap_or(&1.0)]);
            }
        } else if low.contains("sink") {
            if let Some(v) = nums.first() {
                m.sink_m = Some(*v);
            }
        } else if low.contains("rotate") {
            if let Some(v) = nums.first() {
                m.rotate_rad = Some(*v);
            }
            if nums.len() >= 2 {
                m.rotate_s = Some(nums[1]);
            }
            if m.rotate_s.is_none() {
                if let Some(i) = low.find("over") {
                    m.rotate_s = first_float(&low[i + 4..]);
                }
            }
        } else if low.contains("scale pulse") {
            if low.contains("flash") || c.contains('*') {
                // e.g. `scale pulse 1.0 + 0.22*flash`
                if nums.len() >= 2 {
                    m.hit_flash_gain = Some(nums[1]);
                }
            } else if nums.len() >= 2 {
                let target = *nums.get(2).unwrap_or(&1.0);
                m.scale_pulse = Some([nums[0], nums[1], target]);
            }
        } else if low.contains("decay") {
            if let Some(v) = nums.first() {
                m.decay_s = Some(*v);
            }
        }
    }
    m
}

/// A named event fired on a given frame (e.g. frame 2 -> "hit").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct FrameEvent {
    pub frame: u32,
    pub name: String,
}

/// One animation state of an actor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct StateDef {
    /// Textures in frame order (one entry for a static pose).
    pub textures: Vec<String>,
    /// Frame rate; `None` = [`DEFAULT_FPS`].
    pub fps: Option<f32>,
    /// Loop the frames; non-looping clips finish after their last frame / `hold_s`.
    pub looped: bool,
    /// How long the pose is held in seconds (number or first number of a string).
    pub hold_s: Option<f32>,
    /// Original `hold_s` text when it was a string (`"0.24 (hit) / 0.5 (ward cast)"`).
    pub hold_raw: Option<String>,
    /// Original `motion` text.
    pub motion_raw: Option<String>,
    /// Parsed `motion` parameters.
    pub motion: MotionSpec,
    /// Original `flip_h` condition text (`"facing.x < -0.05"`, `"moving left"`).
    pub flip_h: Option<String>,
    /// Optional sprite-sheet frame width in pixels (for grid sheets).
    pub frame_w: Option<u32>,
    /// Optional sprite-sheet frame height in pixels.
    pub frame_h: Option<u32>,
    /// Optional anchor in normalized sprite coordinates `[x, y]` (e.g. `[0.5, 1.0]` = bottom-center).
    pub anchor: Option<[f32; 2]>,
    /// Optional hitbox `[x, y, w, h]` in normalized sprite coordinates.
    pub hitbox: Option<[f32; 4]>,
    /// Frame events: `[{"frame": 2, "name": "hit"}]` or `{"2": "hit"}`.
    pub events: Vec<FrameEvent>,
}

fn parse_events(v: &Value) -> Vec<FrameEvent> {
    let mut out = Vec::new();
    match v {
        Value::Array(arr) => {
            for item in arr {
                if let Some(obj) = item.as_object() {
                    let frame = obj.get("frame").and_then(|f| f.as_u64()).unwrap_or(0) as u32;
                    if let Some(name) = obj.get("name").and_then(|n| n.as_str()) {
                        out.push(FrameEvent { frame, name: name.to_string() });
                    }
                }
            }
        }
        Value::Object(map) => {
            for (k, nv) in map {
                if let (Ok(frame), Some(name)) = (k.parse::<u32>(), nv.as_str()) {
                    out.push(FrameEvent { frame, name: name.to_string() });
                }
            }
        }
        _ => {}
    }
    out.sort_by_key(|e| e.frame);
    out
}

fn parse_f32_pair(v: &Value) -> Option<[f32; 2]> {
    let a = v.as_array()?;
    if a.len() < 2 {
        return None;
    }
    Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32])
}

fn parse_f32_quad(v: &Value) -> Option<[f32; 4]> {
    let a = v.as_array()?;
    if a.len() < 4 {
        return None;
    }
    Some([
        a[0].as_f64()? as f32,
        a[1].as_f64()? as f32,
        a[2].as_f64()? as f32,
        a[3].as_f64()? as f32,
    ])
}

/// One actor (hero, werewolf, boss, ...) with its states.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ActorDef {
    pub height_m: Option<f32>,
    pub anchor: Option<String>,
    /// Actor-level default texture (used by list-style `states`).
    pub texture: Option<String>,
    pub states: BTreeMap<String, StateDef>,
}

/// Parsed animation manifest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AnimManifest {
    pub actors: BTreeMap<String, ActorDef>,
    /// Free-form string entries such as `_comment` and `notes`.
    pub notes: Vec<String>,
}

fn parse_state(v: &Value) -> StateDef {
    let mut st = StateDef::default();
    if !v.is_object() {
        return st;
    }
    if let Some(t) = v.get("texture").and_then(|x| x.as_str()) {
        st.textures.push(t.to_string());
    }
    if let Some(arr) = v.get("textures").and_then(|x| x.as_array()) {
        for t in arr {
            if let Some(s) = t.as_str() {
                st.textures.push(s.to_string());
            }
        }
    }
    st.fps = v.get("fps").and_then(|x| x.as_f64()).map(|x| x as f32);
    st.looped = v.get("loop").and_then(|x| x.as_bool()).unwrap_or(false);
    if let Some(h) = v.get("hold_s") {
        if let Some(n) = h.as_f64() {
            st.hold_s = Some(n as f32);
        } else if let Some(s) = h.as_str() {
            st.hold_s = first_float(s);
            st.hold_raw = Some(s.to_string());
        }
    }
    if let Some(s) = v.get("motion").and_then(|x| x.as_str()) {
        st.motion_raw = Some(s.to_string());
        st.motion = parse_motion(s);
    }
    if let Some(s) = v.get("flip_h").and_then(|x| x.as_str()) {
        st.flip_h = Some(s.to_string());
    }
    st.frame_w = v.get("frame_w").and_then(|x| x.as_u64()).map(|x| x as u32);
    st.frame_h = v.get("frame_h").and_then(|x| x.as_u64()).map(|x| x as u32);
    st.anchor = v.get("anchor").and_then(parse_f32_pair);
    st.hitbox = v.get("hitbox").and_then(parse_f32_quad);
    st.events = v.get("events").map(parse_events).unwrap_or_default();
    st
}

/// Parse an animation manifest JSON string.
pub fn parse_manifest(json: &str) -> Result<AnimManifest, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| format!("manifest JSON: {e}"))?;
    let obj = root.as_object().ok_or_else(|| "manifest: top-level JSON object expected".to_string())?;
    let mut man = AnimManifest::default();
    for (key, val) in obj {
        match val {
            Value::String(s) => man.notes.push(format!("{key}: {s}")),
            Value::Object(actor_obj) => {
                let mut actor = ActorDef {
                    height_m: actor_obj.get("height_m").and_then(|x| x.as_f64()).map(|x| x as f32),
                    anchor: actor_obj.get("anchor").and_then(|x| x.as_str()).map(|s| s.to_string()),
                    texture: actor_obj.get("texture").and_then(|x| x.as_str()).map(|s| s.to_string()),
                    states: BTreeMap::new(),
                };
                if let Some(states) = actor_obj.get("states") {
                    match states {
                        Value::Object(map) => {
                            for (name, sv) in map {
                                let mut st = parse_state(sv);
                                if st.textures.is_empty() {
                                    if let Some(at) = actor_obj.get("texture").and_then(|x| x.as_str()) {
                                        st.textures.push(at.to_string());
                                    }
                                }
                                actor.states.insert(name.clone(), st);
                            }
                        }
                        Value::Array(arr) => {
                            for sv in arr {
                                if let Some(name) = sv.as_str() {
                                    let mut st = StateDef {
                                        looped: true,
                                        ..Default::default()
                                    };
                                    if let Some(at) = actor.texture.clone() {
                                        st.textures.push(at);
                                    }
                                    actor.states.insert(name.to_string(), st);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                man.actors.insert(key.clone(), actor);
            }
            _ => {}
        }
    }
    Ok(man)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "_comment": "test manifest",
      "hero": {
        "height_m": 2.25,
        "anchor": "bottom-center",
        "states": {
          "idle": {"texture": "hero/hero_idle_cut.png", "loop": true, "motion": "bob 0.02 m @ 2.2 Hz"},
          "run": {"textures": ["hero/hero_run_a_cut.png", "hero/hero_run_b_cut.png"], "fps": 9.5, "loop": true, "motion": "bob 0.085 m @ 13 Hz, lean = -vx*0.026 (clamp +0.12 rad)", "flip_h": "facing.x < -0.05"},
          "cast": {"texture": "hero/hero_cast_v2_cut.png", "hold_s": 0.36},
          "slash": {"texture": "hero/hero_slash_v2_cut.png", "hold_s": 0.30},
          "guard_hit": {"texture": "hero/hero_hit_v2_cut.png", "hold_s": "0.24 (hit) / 0.5 (ward cast)"}
        }
      },
      "werewolf": {
        "height_m": 2.65,
        "states": {
          "idle": {"texture": "enemies/werewolf_idle_cut.png", "motion": "bob 0.03 m @ 2.2 Hz"},
          "walk": {"textures": ["enemies/werewolf_idle_cut.png", "enemies/werewolf_walk_cut.png"], "fps": 5.9, "motion": "bob 0.09 m @ 9 Hz", "flip_h": "moving left"},
          "lunge": {"texture": "enemies/werewolf_lunge_cut.png", "hold_s": 0.40, "motion": "scale pulse 1.14/0.90 -> 1.0"},
          "hit": {"motion": "scale pulse 1.0 + 0.22*flash, decay 0.14 s"},
          "death": {"motion": "squash scale -> (1.25, 0.22, 1.0), sink y -0.25, rotate z 0.5 over 0.38 s", "vfx": "VFX.spawn_death_burst"}
        }
      },
      "boss": {"texture": "enemies/alpha_boss_cut.png", "height_m": 3.2, "states": ["idle", "lunge", "roar (planned)"]},
      "notes": "frames are approximate"
    }"#;

    #[test]
    fn parses_actors_states_and_notes() {
        let m = parse_manifest(SAMPLE).expect("manifest");
        assert_eq!(m.actors.len(), 3);
        assert_eq!(m.notes.len(), 2);
        let hero = &m.actors["hero"];
        assert_eq!(hero.height_m, Some(2.25));
        assert_eq!(hero.anchor.as_deref(), Some("bottom-center"));
        let run = &hero.states["run"];
        assert_eq!(run.textures, vec!["hero/hero_run_a_cut.png", "hero/hero_run_b_cut.png"]);
        assert_eq!(run.fps, Some(9.5));
        assert!(run.looped);
        assert_eq!(run.flip_h.as_deref(), Some("facing.x < -0.05"));
        assert_eq!(run.motion.bob_m, Some(0.085));
        assert_eq!(run.motion.bob_hz, Some(13.0));
        let cast = &hero.states["cast"];
        assert_eq!(cast.textures, vec!["hero/hero_cast_v2_cut.png"]);
        assert_eq!(cast.hold_s, Some(0.36));
        assert!(!cast.looped);
        let gh = &hero.states["guard_hit"];
        assert_eq!(gh.hold_s, Some(0.24));
        assert_eq!(gh.hold_raw.as_deref(), Some("0.24 (hit) / 0.5 (ward cast)"));
    }

    #[test]
    fn parses_motion_strings() {
        let m = parse_motion("bob 0.02 m @ 2.2 Hz");
        assert_eq!((m.bob_m, m.bob_hz), (Some(0.02), Some(2.2)));

        let lunge = parse_motion("scale pulse 1.14/0.90 -> 1.0");
        assert_eq!(lunge.scale_pulse, Some([1.14, 0.90, 1.0]));
        assert_eq!(lunge.hit_flash_gain, None);

        let hit = parse_motion("scale pulse 1.0 + 0.22*flash, decay 0.14 s");
        assert_eq!(hit.hit_flash_gain, Some(0.22));
        assert_eq!(hit.decay_s, Some(0.14));
        assert_eq!(hit.scale_pulse, None);

        let death = parse_motion("squash scale -> (1.25, 0.22, 1.0), sink y -0.25, rotate z 0.5 over 0.38 s");
        assert_eq!(death.squash, Some([1.25, 0.22, 1.0]));
        assert_eq!(death.sink_m, Some(-0.25));
        assert_eq!(death.rotate_rad, Some(0.5));
        assert_eq!(death.rotate_s, Some(0.38));

        let run = parse_motion("bob 0.085 m @ 13 Hz, lean = -vx*0.026 (clamp +0.12 rad)");
        assert_eq!((run.bob_m, run.bob_hz), (Some(0.085), Some(13.0)));
    }

    #[test]
    fn parses_list_states_and_werewolf_motion() {
        let m = parse_manifest(SAMPLE).unwrap();
        let boss = &m.actors["boss"];
        assert_eq!(boss.height_m, Some(3.2));
        assert_eq!(boss.texture.as_deref(), Some("enemies/alpha_boss_cut.png"));
        assert_eq!(boss.states.len(), 3);
        for name in ["idle", "lunge", "roar (planned)"] {
            let st = &boss.states[name];
            assert_eq!(st.textures, vec!["enemies/alpha_boss_cut.png"]);
            assert!(st.looped);
        }
        let wolf = &m.actors["werewolf"];
        assert_eq!(wolf.states["walk"].fps, Some(5.9));
        let lunge = &wolf.states["lunge"];
        assert_eq!(lunge.hold_s, Some(0.40));
        assert_eq!(lunge.motion.scale_pulse, Some([1.14, 0.90, 1.0]));
        let death = &wolf.states["death"];
        assert_eq!(death.motion.squash, Some([1.25, 0.22, 1.0]));
        assert_eq!(death.motion.rotate_s, Some(0.38));
        // "hit" has no texture of its own -> stays empty, motion is still parsed.
        assert!(wolf.states["hit"].textures.is_empty());
        assert_eq!(wolf.states["hit"].motion.decay_s, Some(0.14));
    }

    #[test]
    fn invalid_json_is_an_error() {
        assert!(parse_manifest("{not json").is_err());
        assert!(parse_manifest("[1,2,3]").is_err());
        assert!(parse_manifest("{}").unwrap().actors.is_empty());
    }
}
