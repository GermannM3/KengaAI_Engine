//! KengaAI Animation: skeletal clip sampling, cross-fade blending and a small
//! animation state graph on top of `engine_core` clips (`AnimationClip`,
//! `AnimationTrack`, `KeyframeVec3`, `Trs`).
//!
//! - [`sample_keys`] / [`ClipInstance`] — evaluate a clip at a time (loop wrap
//!   or clamp, linear interpolation between keys, `Set` and `Add` track modes);
//! - [`Mixer`] — plays a current clip and cross-fades from the previous one
//!   with a smoothstep weight (`fade_to`, `update`, `sample`);
//! - [`AnimGraph`] — named states, transitions gated by triggers and/or exit
//!   time (`add_state`, `add_transition`, `set_trigger`, `update`);
//! - [`apply_to_scene`] — write a sampled pose back into a `Scene`.

use engine_core::{
    AnimationClip, AnimationTrack, AnimPath, BlendMode, KeyframeVec3, Scene, Trs,
};
use std::collections::{HashMap, HashSet};

/// Linear keyframe sampling; clamps outside the key range (callers wrap time for loops).
/// Keys are sorted by time, so the surrounding pair is found by binary search.
pub fn sample_keys(keys: &[KeyframeVec3], t: f32) -> Option<[f32; 3]> {
    if keys.is_empty() {
        return None;
    }
    if t <= keys[0].t {
        return Some(keys[0].v);
    }
    let last = &keys[keys.len() - 1];
    if t >= last.t {
        return Some(last.v);
    }
    let hi = keys.partition_point(|k| k.t <= t);
    if hi == 0 || hi >= keys.len() {
        return Some(last.v);
    }
    let a = &keys[hi - 1];
    let b = &keys[hi];
    let span = (b.t - a.t).max(1e-6);
    let k = ((t - a.t) / span).clamp(0.0, 1.0);
    Some([
        a.v[0] + (b.v[0] - a.v[0]) * k,
        a.v[1] + (b.v[1] - a.v[1]) * k,
        a.v[2] + (b.v[2] - a.v[2]) * k,
    ])
}

/// Clip duration: declared `length` or the last key time, whichever is larger.
pub fn clip_length(clip: &AnimationClip) -> f32 {
    let mut end = clip.length.max(0.0);
    for tr in &clip.tracks {
        if let Some(k) = tr.keys.last() {
            end = end.max(k.t);
        }
    }
    end
}

/// Smoothstep easing shared by the mixer fade weight.
pub fn smoothstep(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Blend two TRS poses with weight `w` (0 = a, 1 = b).
pub fn blend_trs(a: Trs, b: Trs, w: f32) -> Trs {
    let w = w.clamp(0.0, 1.0);
    let mix = |x: [f32; 3], y: [f32; 3]| -> [f32; 3] {
        [x[0] + (y[0] - x[0]) * w, x[1] + (y[1] - x[1]) * w, x[2] + (y[2] - x[2]) * w]
    };
    Trs {
        t: mix(a.t, b.t),
        r: mix(a.r, b.r),
        s: mix(a.s, b.s),
    }
}

fn eval_track(
    tr: &AnimationTrack,
    idx: Option<usize>,
    out: &mut [Trs],
    base: &[Trs],
    local_t: f32,
) {
    let Some(i) = idx else { return };
    if i >= out.len() || i >= base.len() {
        return;
    }
    let Some(v) = sample_keys(&tr.keys, local_t) else { return };
    let (cur, b) = (&mut out[i], &base[i]);
    let apply = |x: [f32; 3], y: [f32; 3], mode: BlendMode| -> [f32; 3] {
        match mode {
            BlendMode::Set => x,
            BlendMode::Add => [y[0] + x[0], y[1] + x[1], y[2] + x[2]],
        }
    };
    match tr.path {
        AnimPath::T => cur.t = apply(v, b.t, tr.mode),
        AnimPath::R => cur.r = apply(v, b.r, tr.mode),
        AnimPath::S => cur.s = apply(v, b.s, tr.mode),
    }
}

/// Evaluate a clip over the base pose (node ids resolved through `index`).
pub fn eval_clip(
    clip: &AnimationClip,
    time: f32,
    base: &[Trs],
    index: &HashMap<String, usize>,
) -> Vec<Trs> {
    let mut out = base.to_vec();
    for tr in &clip.tracks {
        let idx = index.get(tr.node_id.as_str()).copied();
        eval_track(tr, idx, &mut out, base, time);
    }
    out
}

/// A playing clip with its own local clock.
#[derive(Clone)]
pub struct ClipInstance {
    pub clip: AnimationClip,
    pub time: f32,
    pub speed: f32,
    pub looping: bool,
}

impl ClipInstance {
    pub fn new(clip: AnimationClip, looping: bool, speed: f32) -> Self {
        Self {
            clip,
            time: 0.0,
            speed,
            looping,
        }
    }

    pub fn length(&self) -> f32 {
        clip_length(&self.clip)
    }

    pub fn advance(&mut self, dt: f32) {
        let len = self.length();
        self.time += dt * self.speed;
        if len <= 1e-5 {
            self.time = 0.0;
        } else if self.looping {
            self.time = self.time.rem_euclid(len);
        } else {
            self.time = self.time.clamp(0.0, len);
        }
    }

    pub fn eval(&self, base: &[Trs], index: &HashMap<String, usize>) -> Vec<Trs> {
        eval_clip(&self.clip, self.time, base, index)
    }
}

/// Cross-fade mixer: one current clip plus an optional outgoing clip.
#[derive(Clone)]
pub struct Mixer {
    pub current: ClipInstance,
    pub fade_from: Option<ClipInstance>,
    /// Seconds elapsed in the active cross-fade (0 when idle).
    pub fade_t: f32,
    pub fade_dur: f32,
}

impl Mixer {
    pub fn new(clip: AnimationClip, looping: bool, speed: f32) -> Self {
        Self {
            current: ClipInstance::new(clip, looping, speed),
            fade_from: None,
            fade_t: 0.0,
            fade_dur: 0.0,
        }
    }

    /// Switch to `clip`; `duration <= 0` switches immediately.
    pub fn fade_to(&mut self, clip: AnimationClip, looping: bool, speed: f32, duration: f32) {
        if duration <= 1e-4 {
            self.current = ClipInstance::new(clip, looping, speed);
            self.fade_from = None;
            self.fade_t = 0.0;
            self.fade_dur = 0.0;
            return;
        }
        self.fade_from = Some(self.current.clone());
        self.current = ClipInstance::new(clip, looping, speed);
        self.fade_t = 0.0;
        self.fade_dur = duration.max(1e-4);
    }

    /// True while a cross-fade is in progress.
    pub fn is_fading(&self) -> bool {
        self.fade_from.is_some()
    }

    /// Blend weight of the current clip: 0 at fade start → 1 when finished.
    pub fn weight(&self) -> f32 {
        if self.fade_from.is_some() && self.fade_dur > 1e-5 {
            smoothstep(self.fade_t / self.fade_dur)
        } else {
            1.0
        }
    }

    pub fn update(&mut self, dt: f32) {
        self.current.advance(dt);
        if let Some(from) = self.fade_from.as_mut() {
            from.advance(dt);
            self.fade_t += dt;
            if self.fade_t >= self.fade_dur {
                self.fade_from = None;
                self.fade_t = 0.0;
                self.fade_dur = 0.0;
            }
        }
    }

    /// Sample the blended pose over `base`.
    pub fn sample(&self, base: &[Trs], index: &HashMap<String, usize>) -> Vec<Trs> {
        match &self.fade_from {
            None => self.current.eval(base, index),
            Some(from) => {
                let a = from.eval(base, index);
                let b = self.current.eval(base, index);
                let w = self.weight();
                a.iter()
                    .zip(b.iter())
                    .map(|(x, y)| blend_trs(*x, *y, w))
                    .collect()
            }
        }
    }
}

/// Build a node-id → index map for a scene.
pub fn scene_index(scene: &Scene) -> HashMap<String, usize> {
    let mut m = HashMap::with_capacity(scene.nodes.len());
    for (i, n) in scene.nodes.iter().enumerate() {
        m.insert(n.id.clone(), i);
    }
    m
}

/// Base TRS snapshot of a scene.
pub fn scene_base(scene: &Scene) -> Vec<Trs> {
    scene
        .nodes
        .iter()
        .map(|n| Trs {
            t: n.t,
            r: n.r,
            s: n.s,
        })
        .collect()
}

/// Write a sampled pose into scene nodes (matched by id through `index`).
pub fn apply_pose(scene: &mut Scene, index: &HashMap<String, usize>, pose: &[Trs]) {
    for (id, &i) in index {
        if let (Some(node), Some(tr)) = (scene.nodes.get_mut(i), pose.get(i)) {
            if node.id == *id {
                node.t = tr.t;
                node.r = tr.r;
                node.s = tr.s;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Animation state graph
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct State {
    pub clip: AnimationClip,
    pub looping: bool,
    pub speed: f32,
}

#[derive(Clone)]
pub struct Transition {
    /// Source state name or `"*"` (from any state).
    pub from: String,
    pub to: String,
    pub duration: f32,
    /// Fires only after this state has been active for at least `exit_time` seconds.
    pub exit_time: Option<f32>,
    /// Fires only while this trigger is set (consumed on use).
    pub trigger: Option<String>,
}

/// Animation state machine driving a [`Mixer`].
pub struct AnimGraph {
    pub states: HashMap<String, State>,
    pub transitions: Vec<Transition>,
    pub current: String,
    pub state_time: f32,
    triggers: HashSet<String>,
    pub mixer: Mixer,
}

impl AnimGraph {
    pub fn new(initial: &str, clip: AnimationClip, looping: bool, speed: f32) -> Self {
        let mut states = HashMap::new();
        states.insert(
            initial.to_string(),
            State {
                clip: clip.clone(),
                looping,
                speed,
            },
        );
        Self {
            states,
            transitions: Vec::new(),
            current: initial.to_string(),
            state_time: 0.0,
            triggers: HashSet::new(),
            mixer: Mixer::new(clip, looping, speed),
        }
    }

    pub fn add_state(&mut self, name: &str, clip: AnimationClip, looping: bool, speed: f32) {
        self.states.insert(
            name.to_string(),
            State {
                clip,
                looping,
                speed,
            },
        );
    }

    pub fn add_transition(
        &mut self,
        from: &str,
        to: &str,
        duration: f32,
        exit_time: Option<f32>,
        trigger: Option<&str>,
    ) {
        self.transitions.push(Transition {
            from: from.to_string(),
            to: to.to_string(),
            duration,
            exit_time,
            trigger: trigger.map(|s| s.to_string()),
        });
    }

    pub fn set_trigger(&mut self, name: &str) {
        self.triggers.insert(name.to_string());
    }

    pub fn clear_triggers(&mut self) {
        self.triggers.clear();
    }

    /// True when state `from` is allowed to take the transition right now.
    fn ready(&self, from: &str, tr: &Transition) -> bool {
        if !(tr.from == from || tr.from == "*") {
            return false;
        }
        if let Some(t) = tr.exit_time {
            if self.state_time < t {
                return false;
            }
        }
        if let Some(tg) = &tr.trigger {
            if !self.triggers.contains(tg.as_str()) {
                return false;
            }
        }
        true
    }

    /// Advance the graph: take the first ready transition, then tick the mixer.
    /// Returns `Some((from, to))` when a transition fired.
    pub fn update(&mut self, dt: f32) -> Option<(String, String)> {
        let mut chosen: Option<usize> = None;
        for (i, tr) in self.transitions.iter().enumerate() {
            if self.ready(&self.current, tr) {
                chosen = Some(i);
                break;
            }
        }
        let mut fired = None;
        if let Some(i) = chosen {
            let tr = self.transitions[i].clone();
            if let Some(tg) = &tr.trigger {
                self.triggers.remove(tg.as_str());
            }
            if let Some(st) = self.states.get(&tr.to).cloned() {
                let from = self.current.clone();
                self.mixer.fade_to(st.clip, st.looping, st.speed, tr.duration);
                self.current = tr.to.clone();
                self.state_time = 0.0;
                fired = Some((from, tr.to));
            }
        }
        self.mixer.update(dt);
        self.state_time += dt;
        fired
    }

    pub fn sample(&self, base: &[Trs], index: &HashMap<String, usize>) -> Vec<Trs> {
        self.mixer.sample(base, index)
    }
}

// ---------------------------------------------------------------------------
// Weighted animation layers
// ---------------------------------------------------------------------------

/// One weighted layer applied over a base pose by [`eval_layers`].
#[derive(Clone, Copy)]
pub struct AnimLayer<'a> {
    pub clip: &'a AnimationClip,
    pub time: f32,
    pub weight: f32,
}

/// Evaluate weighted layers in order over `base`:
/// - `BlendMode::Set` tracks blend the running pose toward the clip value by
///   `weight` (override layer: 0 = keep base, 1 = full target);
/// - `BlendMode::Add` tracks add `weight * value` (additive layer).
/// Weight 0 leaves the pose untouched. Node ids are resolved through `index`.
pub fn eval_layers(base: &[Trs], index: &HashMap<String, usize>, layers: &[AnimLayer<'_>]) -> Vec<Trs> {
    let mut out = base.to_vec();
    for layer in layers {
        let w = layer.weight.clamp(0.0, 1.0);
        if w <= 1e-6 {
            continue;
        }
        for tr in &layer.clip.tracks {
            let Some(&i) = index.get(tr.node_id.as_str()) else { continue };
            if i >= out.len() || i >= base.len() {
                continue;
            }
            let Some(v) = sample_keys(&tr.keys, layer.time) else { continue };
            let cur = &mut out[i];
            match (tr.mode, tr.path) {
                (BlendMode::Set, AnimPath::T) => blend3(&mut cur.t, v, w),
                (BlendMode::Set, AnimPath::R) => blend3(&mut cur.r, v, w),
                (BlendMode::Set, AnimPath::S) => blend3(&mut cur.s, v, w),
                (BlendMode::Add, AnimPath::T) => add3(&mut cur.t, v, w),
                (BlendMode::Add, AnimPath::R) => add3(&mut cur.r, v, w),
                (BlendMode::Add, AnimPath::S) => add3(&mut cur.s, v, w),
            }
        }
    }
    out
}

fn blend3(dst: &mut [f32; 3], v: [f32; 3], w: f32) {
    for c in 0..3 {
        dst[c] += (v[c] - dst[c]) * w;
    }
}

fn add3(dst: &mut [f32; 3], v: [f32; 3], w: f32) {
    for c in 0..3 {
        dst[c] += v[c] * w;
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use engine_core::Node;

    fn key(t: f32, v: [f32; 3]) -> KeyframeVec3 {
        KeyframeVec3 { t, v }
    }

    fn clip(name: &str, node: &str, path: AnimPath, keys: Vec<KeyframeVec3>, length: f32) -> AnimationClip {
        AnimationClip {
            name: name.to_string(),
            length,
            looping: true,
            tracks: vec![AnimationTrack {
                node_id: node.to_string(),
                path,
                mode: BlendMode::Set,
                keys,
            }],
        }
    }

    fn scene_one() -> (Scene, HashMap<String, usize>) {
        let scene = Scene::from_nodes(vec![Node {
            id: "arm".to_string(),
            name: "arm".to_string(),
            parent: None,
            t: [0.0, 0.0, 0.0],
            r: [0.0, 0.0, 0.0],
            s: [1.0; 3],
            mesh: None,
            mesh_ref: None,
            skin: None,
        }]);
        let idx = scene_index(&scene);
        (scene, idx)
    }

    #[test]
    fn sample_interpolates_and_clamps() {
        let keys = vec![key(0.0, [0.0, 0.0, 0.0]), key(1.0, [10.0, 20.0, -4.0])];
        assert_eq!(sample_keys(&keys, -1.0), Some([0.0, 0.0, 0.0]));
        assert_eq!(sample_keys(&keys, 2.0), Some([10.0, 20.0, -4.0]));
        let mid = sample_keys(&keys, 0.25).unwrap();
        assert!((mid[0] - 2.5).abs() < 1e-4 && (mid[1] - 5.0).abs() < 1e-4 && (mid[2] + 1.0).abs() < 1e-4);
        assert_eq!(sample_keys(&[], 0.5), None);
        // clip length falls back to the last key time.
        let c = clip("c", "arm", AnimPath::T, keys, 0.0);
        assert!((clip_length(&c) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn clip_loops_and_clamps() {
        let c = clip("wave", "arm", AnimPath::T, vec![key(0.0, [0.0, 0.0, 0.0]), key(1.0, [1.0, 0.0, 0.0])], 1.0);
        let mut looping = ClipInstance::new(c.clone(), true, 1.0);
        looping.advance(1.25);
        assert!((looping.time - 0.25).abs() < 1e-4, "loop wrap: {}", looping.time);
        let mut once = ClipInstance::new(c, false, 2.0);
        once.advance(1.0);
        assert!((once.time - 1.0).abs() < 1e-4, "non-loop clamp: {}", once.time);
    }

    #[test]
    fn mixer_crossfade_blends_and_finishes() {
        let (scene, index) = scene_one();
        let base = scene_base(&scene);
        let a = clip("a", "arm", AnimPath::T, vec![key(0.0, [0.0, 0.0, 0.0]), key(2.0, [0.0, 0.0, 0.0])], 2.0);
        let b = clip("b", "arm", AnimPath::T, vec![key(0.0, [10.0, 0.0, 0.0]), key(2.0, [10.0, 0.0, 0.0])], 2.0);
        let mut mx = Mixer::new(a, true, 1.0);
        let p0 = mx.sample(&base, &index);
        assert!(p0[0].t[0].abs() < 1e-5);
        mx.fade_to(b, true, 1.0, 1.0);
        assert!(mx.is_fading());
        mx.update(0.5);
        let w = mx.weight();
        assert!((w - 0.5).abs() < 1e-4, "smoothstep(0.5) = 0.5, got {}", w);
        let pm = mx.sample(&base, &index);
        assert!((pm[0].t[0] - 5.0).abs() < 1e-3, "mid fade must blend 50/50: {}", pm[0].t[0]);
        mx.update(0.6);
        assert!(!mx.is_fading(), "fade must finish after duration");
        let pe = mx.sample(&base, &index);
        assert!((pe[0].t[0] - 10.0).abs() < 1e-3, "after fade the new clip must be at full weight: {}", pe[0].t[0]);
    }

    #[test]
    fn graph_transitions_on_trigger_and_exit_time() {
        let (scene, index) = scene_one();
        let base = scene_base(&scene);
        let idle = clip("idle", "arm", AnimPath::T, vec![key(0.0, [0.0, 0.0, 0.0])], 1.0);
        let walk = clip("walk", "arm", AnimPath::T, vec![key(0.0, [4.0, 0.0, 0.0])], 1.0);
        let run = clip("run", "arm", AnimPath::T, vec![key(0.0, [8.0, 0.0, 0.0])], 1.0);
        let mut g = AnimGraph::new("idle", idle.clone(), true, 1.0);
        g.add_state("walk", walk, true, 1.0);
        g.add_state("run", run, true, 1.0);
        // idle -> walk: trigger "move"; walk -> run: exit_time 1.0 (automatic).
        g.add_transition("idle", "walk", 0.4, None, Some("move"));
        g.add_transition("walk", "run", 0.2, Some(1.0), None);
        // No trigger: stays idle.
        assert!(g.update(0.1).is_none());
        assert_eq!(g.current, "idle");
        // Trigger fires once and is consumed.
        g.set_trigger("move");
        assert_eq!(g.update(0.05), Some(("idle".to_string(), "walk".to_string())));
        assert_eq!(g.current, "walk");
        assert!(g.update(0.05).is_none(), "trigger must be consumed");
        // Before exit_time the automatic transition is not ready.
        assert_eq!(g.current, "walk");
        // Cross the 1.0 s exit time: walk -> run.
        let mut fired = None;
        for _ in 0..30 {
            if let Some(f) = g.update(0.05) {
                fired = Some(f);
                break;
            }
        }
        assert_eq!(fired, Some(("walk".to_string(), "run".to_string())));
        // After the fade the sampled pose belongs to "run".
        for _ in 0..10 {
            g.update(0.05);
        }
        let p = g.sample(&base, &index);
        assert!((p[0].t[0] - 8.0).abs() < 1e-3, "run pose expected, got {}", p[0].t[0]);
    }

    #[test]
    fn additive_clip_and_apply_pose() {
        let (mut scene, index) = scene_one();
        let base = scene_base(&scene);
        let add = AnimationClip {
            name: "recoil".to_string(),
            length: 1.0,
            looping: false,
            tracks: vec![AnimationTrack {
                node_id: "arm".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Add,
                keys: vec![key(0.0, [0.0, 0.5, 0.0])],
            }],
        };
        let p = eval_clip(&add, 0.0, &base, &index);
        assert!((p[0].r[1] - 0.5).abs() < 1e-5, "additive rotation: {:?}", p[0].r);
        apply_pose(&mut scene, &index, &p);
        assert!((scene.nodes[0].r[1] - 0.5).abs() < 1e-5);
    }

    #[test]
    fn layers_blend_override_and_scale_additive() {
        let (scene, index) = scene_one();
        let base = scene_base(&scene);
        let set_clip = AnimationClip {
            name: "aim".to_string(),
            length: 1.0,
            looping: false,
            tracks: vec![AnimationTrack {
                node_id: "arm".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Set,
                keys: vec![key(0.0, [1.0, 2.0, 3.0])],
            }],
        };
        let add_clip = AnimationClip {
            name: "fire".to_string(),
            length: 1.0,
            looping: false,
            tracks: vec![AnimationTrack {
                node_id: "arm".to_string(),
                path: AnimPath::R,
                mode: BlendMode::Add,
                keys: vec![key(0.0, [0.5, 0.0, -0.25])],
            }],
        };
        // Override layer blends base (0) toward target [1,2,3] by weight.
        let p = eval_layers(&base, &index, &[AnimLayer { clip: &set_clip, time: 0.0, weight: 0.5 }]);
        assert!(
            (p[0].r[0] - 0.5).abs() < 1e-5 && (p[0].r[1] - 1.0).abs() < 1e-5 && (p[0].r[2] - 1.5).abs() < 1e-5,
            "override weight 0.5: {:?}",
            p[0].r
        );
        // Additive layer is scaled by weight: 0.4 * [0.5, 0, -0.25] = [0.2, 0, -0.1].
        let p2 = eval_layers(&base, &index, &[AnimLayer { clip: &add_clip, time: 0.0, weight: 0.4 }]);
        assert!((p2[0].r[0] - 0.2).abs() < 1e-5 && p2[0].r[1].abs() < 1e-6 && (p2[0].r[2] + 0.1).abs() < 1e-5, "add weight 0.4: {:?}", p2[0].r);
        // Layers apply in order: override first, additive second.
        let p3 = eval_layers(
            &base,
            &index,
            &[
                AnimLayer { clip: &set_clip, time: 0.0, weight: 0.5 },
                AnimLayer { clip: &add_clip, time: 0.0, weight: 1.0 },
            ],
        );
        assert!(
            (p3[0].r[0] - 1.0).abs() < 1e-5 && (p3[0].r[1] - 1.0).abs() < 1e-5 && (p3[0].r[2] - 1.25).abs() < 1e-5,
            "stacked layers: {:?}",
            p3[0].r
        );
        // Weight 0 and unknown nodes are no-ops.
        let p4 = eval_layers(&base, &index, &[AnimLayer { clip: &set_clip, time: 0.0, weight: 0.0 }]);
        assert!(p4[0].r.iter().all(|v| v.abs() < 1e-6));
        assert_eq!(eval_layers(&base, &index, &[]).len(), base.len());
    }
}
