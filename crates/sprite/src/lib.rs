//! KengaAI Sprite: frame-based 2D sprite animation and a small state machine.
//!
//! The crate is renderer-agnostic and dependency-free (`f32` math + `Vec`):
//! - [`SpriteSheet`] describes a uniform grid of frames (columns × rows, row-major
//!   from the top-left) and converts a frame index into a pixel rect or a
//!   normalized `[u0, v0, u1, v1]` UV rect (ready for `renderer_2d`'s
//!   `DrawList::push_raw` or an atlas);
//! - [`Clip`] lists the sheet frames of one animation with a frame rate, a
//!   [`LoopMode`] and frame events (an event id fired whenever playback enters
//!   a given slot);
//! - [`ClipPlayer`] advances time deterministically, reports every entered
//!   slot (even when a large `dt` skips several frames), wraps loops, bounces
//!   ping-pong clips and finishes one-shot clips on their last frame;
//! - [`SpriteStateMachine`] plays one clip per state and switches states via
//!   [`Condition`]s: boolean flags (`Bool`/`NotBool`), one-shot triggers
//!   (`Trigger`), one-shot clip completion (`OnFinish`) and immediate
//!   transitions (`Always`). Transitions are checked in declaration order
//!   after the current clip advances; unused triggers are cleared each update.
//!
//! Everything is deterministic: the same clips, states and input sequence
//! always produce the same frames and events.

/// A uniform grid of sprite frames: `cols × rows`, frame size `frame_w × frame_h` pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteSheet {
    pub frame_w: u32,
    pub frame_h: u32,
    pub cols: u32,
    pub rows: u32,
}

impl SpriteSheet {
    /// Create a grid (zero values are clamped to 1).
    pub fn new(frame_w: u32, frame_h: u32, cols: u32, rows: u32) -> Self {
        Self {
            frame_w: frame_w.max(1),
            frame_h: frame_h.max(1),
            cols: cols.max(1),
            rows: rows.max(1),
        }
    }

    /// Grid covering an image of `width × height` pixels with frames of `frame_w × frame_h`.
    pub fn from_image_size(width: u32, height: u32, frame_w: u32, frame_h: u32) -> Self {
        let fw = frame_w.max(1);
        let fh = frame_h.max(1);
        Self {
            frame_w: fw,
            frame_h: fh,
            cols: (width / fw).max(1),
            rows: (height / fh).max(1),
        }
    }

    /// Total number of frames in the grid.
    pub fn frame_count(&self) -> usize {
        (self.cols as usize) * (self.rows as usize)
    }

    /// Pixel rect `[x, y, w, h]` of frame `index` (row-major, top-left origin).
    pub fn frame_rect(&self, index: u32) -> Option<[f32; 4]> {
        if (index as usize) >= self.frame_count() {
            return None;
        }
        let col = index % self.cols;
        let row = index / self.cols;
        Some([
            (col * self.frame_w) as f32,
            (row * self.frame_h) as f32,
            self.frame_w as f32,
            self.frame_h as f32,
        ])
    }

    /// Normalized UV rect `[u0, v0, u1, v1]` (v down) of frame `index`.
    pub fn uv(&self, index: u32) -> Option<[f32; 4]> {
        if (index as usize) >= self.frame_count() {
            return None;
        }
        let col = index % self.cols;
        let row = index / self.cols;
        let cw = 1.0 / self.cols as f32;
        let ch = 1.0 / self.rows as f32;
        let u0 = col as f32 * cw;
        let v0 = row as f32 * ch;
        Some([u0, v0, u0 + cw, v0 + ch])
    }
}

/// How a clip behaves when it reaches its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopMode {
    /// Plays once and holds the last frame (`finished()` becomes true).
    Once,
    /// Restarts from the first frame forever.
    Loop,
    /// Bounces between the first and the last frame (end frames are not repeated).
    PingPong,
}

/// An event fired when playback enters `frames[slot]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameEvent {
    pub slot: usize,
    pub id: u32,
}

/// One animation clip: a list of sheet frames played at a constant rate.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub name: String,
    /// Sheet frame index for every slot of the clip (frames may repeat for timing).
    pub frames: Vec<u32>,
    /// Frames per second (`speed` of a player scales it).
    pub fps: f32,
    pub loop_mode: LoopMode,
    /// Events fired whenever playback enters a slot.
    pub events: Vec<FrameEvent>,
}

impl Clip {
    pub fn new(name: impl Into<String>, frames: Vec<u32>, fps: f32, loop_mode: LoopMode) -> Self {
        Self {
            name: name.into(),
            frames,
            fps: fps.max(0.001),
            loop_mode,
            events: Vec::new(),
        }
    }

    /// Add an event that fires whenever playback enters `slot` (ignored if the slot is out of range).
    pub fn with_event(mut self, slot: usize, id: u32) -> Self {
        if slot < self.frames.len() {
            self.events.push(FrameEvent { slot, id });
        }
        self
    }

    /// Duration of one pass through the clip in seconds.
    pub fn duration(&self) -> f32 {
        self.frames.len() as f32 / self.fps.max(0.001)
    }

    /// Slot of the clip at sequence step `k` (handles loop / ping-pong / once).
    fn seq_slot(&self, k: i64) -> Option<usize> {
        let n = self.frames.len();
        if n == 0 {
            return None;
        }
        match self.loop_mode {
            LoopMode::Once => {
                if k < 0 {
                    None
                } else {
                    Some((k as usize).min(n - 1))
                }
            }
            LoopMode::Loop => Some(k.rem_euclid(n as i64) as usize),
            LoopMode::PingPong => {
                if n == 1 {
                    return Some(0);
                }
                let period = 2 * n as i64 - 2;
                let r = k.rem_euclid(period);
                Some(if r < n as i64 { r as usize } else { (period - r) as usize })
            }
        }
    }
}

/// Playback state of a single clip: current time, speed and fired events.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipPlayer {
    pub clip: Clip,
    /// Playback time in seconds (already scaled by `speed`).
    pub time: f32,
    /// Playback speed multiplier (`1.0` = `clip.fps`).
    pub speed: f32,
    finished: bool,
    started: bool,
}

impl ClipPlayer {
    pub fn new(clip: Clip) -> Self {
        Self {
            clip,
            time: 0.0,
            speed: 1.0,
            finished: false,
            started: false,
        }
    }

    /// Restart from the first frame.
    pub fn reset(&mut self) {
        self.time = 0.0;
        self.finished = false;
        self.started = false;
    }

    /// True once a `LoopMode::Once` clip has reached its end (holds the last frame).
    pub fn finished(&self) -> bool {
        self.finished
    }

    /// Current slot (0..frames.len()).
    pub fn slot(&self) -> usize {
        let n = self.clip.frames.len();
        if n == 0 {
            return 0;
        }
        if self.finished {
            return match self.clip.loop_mode {
                LoopMode::Once => n - 1,
                _ => 0,
            };
        }
        let q = (self.time * self.clip.fps).max(0.0);
        let k = q.floor() as i64;
        self.clip.seq_slot(k).unwrap_or(0)
    }

    /// Current sheet frame index.
    pub fn frame(&self) -> Option<u32> {
        self.clip.frames.get(self.slot()).copied()
    }

    /// UV rect of the current frame on `sheet`.
    pub fn uv(&self, sheet: &SpriteSheet) -> Option<[f32; 4]> {
        sheet.uv(self.frame()?)
    }

    /// Advance playback by `dt` seconds and append fired event ids to `out`.
    ///
    /// Every integer frame boundary crossed (including slot 0 at the first
    /// advance of a clip) is visited, so frame events are not lost when `dt`
    /// jumps over several frames. A `LoopMode::Once` clip stops on its last
    /// frame once `time * fps >= frames.len()`.
    pub fn advance(&mut self, dt: f32, out: &mut Vec<u32>) {
        let dt = dt.max(0.0);
        if dt <= 0.0 || self.finished || self.speed <= 0.0 || self.clip.frames.is_empty() {
            return;
        }
        let fps = self.clip.fps.max(0.001);
        let n = self.clip.frames.len();
        let old_k = (self.time * fps).floor() as i64;
        let new_time = self.time + dt * self.speed;
        let new_q = new_time * fps;
        let new_k = new_q.floor() as i64;
        // First advance of a clip enters slot 0 (fires slot-0 events).
        let mut k = if self.started { old_k + 1 } else { 0 };
        self.started = true;
        let limit = match self.clip.loop_mode {
            LoopMode::Once => new_k.min(n as i64 - 1),
            _ => new_k,
        };
        // Safety valve for absurd dt values: never walk more than 8192 frames.
        if limit - k > 8192 {
            k = limit - 8192;
        }
        while k <= limit {
            if let Some(slot) = self.clip.seq_slot(k) {
                for ev in &self.clip.events {
                    if ev.slot == slot {
                        out.push(ev.id);
                    }
                }
            }
            k += 1;
        }
        self.time = new_time;
        if self.clip.loop_mode == LoopMode::Once && new_q >= n as f32 {
            self.time = n as f32 / fps;
            self.finished = true;
        }
    }
}

/// State machine transition condition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    /// Flag `id` is set (`true`).
    Bool(u32),
    /// Flag `id` is clear (`false`).
    NotBool(u32),
    /// Trigger `id` was fired since the previous update (consumed on transition).
    Trigger(u32),
    /// The current `Once` clip has finished.
    OnFinish,
    /// Always true (useful as a fallback / chain transition).
    Always,
}

impl Condition {
    pub fn flag(id: u32) -> Self {
        Condition::Bool(id)
    }
    pub fn not_flag(id: u32) -> Self {
        Condition::NotBool(id)
    }
    pub fn trigger(id: u32) -> Self {
        Condition::Trigger(id)
    }
    pub fn on_finish() -> Self {
        Condition::OnFinish
    }
    pub fn always() -> Self {
        Condition::Always
    }
}

/// One ordered transition of a state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transition {
    pub to: usize,
    pub condition: Condition,
}

/// State of the [`SpriteStateMachine`]: a clip plus ordered transitions.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub clip: usize,
    pub transitions: Vec<Transition>,
}

impl State {
    pub fn new(clip: usize) -> Self {
        Self {
            clip,
            transitions: Vec::new(),
        }
    }
    pub fn to(mut self, to: usize, condition: Condition) -> Self {
        self.transitions.push(Transition { to, condition });
        self
    }
}

/// Sprite animation state machine (clips, states, flags, triggers, frame events).
#[derive(Clone, Debug)]
pub struct SpriteStateMachine {
    pub sheet: SpriteSheet,
    pub clips: Vec<Clip>,
    pub states: Vec<State>,
    player: ClipPlayer,
    current: usize,
    flags: Vec<bool>,
    triggers: Vec<u32>,
    started: bool,
    /// `(from, to)` state of the last transition made by `update`, if any.
    pub last_transition: Option<(usize, usize)>,
}

impl SpriteStateMachine {
    /// Build a machine starting in state 0. Panics when there are no states/clips
    /// or state 0 references a missing clip (use [`SpriteStateMachine::validate`] to check a config).
    pub fn new(sheet: SpriteSheet, clips: Vec<Clip>, states: Vec<State>) -> Self {
        let problems = Self::validate_config(&clips, &states);
        assert!(problems.is_empty(), "kengai_sprite: invalid state machine: {}", problems.join("; "));
        let player = ClipPlayer::new(clips[states[0].clip].clone());
        Self {
            sheet,
            clips,
            states,
            player,
            current: 0,
            flags: Vec::new(),
            triggers: Vec::new(),
            started:true,
            last_transition: None,
        }
    }

    /// Check that every state references an existing clip, every transition targets
    /// an existing state and every clip has at least one frame.
    pub fn validate_config(clips: &[Clip], states: &[State]) -> Vec<String> {
        let mut out = Vec::new();
        if clips.is_empty() {
            out.push("no clips".to_string());
        }
        if states.is_empty() {
            out.push("no states".to_string());
        }
        for (ci, c) in clips.iter().enumerate() {
            if c.frames.is_empty() {
                out.push(format!("clip {} ({}) has no frames", ci, c.name));
            }
        }
        for (si, st) in states.iter().enumerate() {
            if st.clip >= clips.len() {
                out.push(format!("state {} references missing clip {}", si, st.clip));
            }
            for tr in &st.transitions {
                if tr.to >= states.len() {
                    out.push(format!("state {} transitions to missing state {}", si, tr.to));
                }
            }
        }
        out
    }

    /// Validation problems of this machine (`validate_config` on its data).
    pub fn validate(&self) -> Vec<String> {
        Self::validate_config(&self.clips, &self.states)
    }

    /// Return to state 0 with a fresh clip; clears flags, triggers and transition history.
    pub fn reset(&mut self) {
        self.current = 0;
        if let Some(st) = self.states.get(0) {
            if let Some(c) = self.clips.get(st.clip) {
                self.player = ClipPlayer::new(c.clone());
            }
        }
        self.flags.clear();
        self.triggers.clear();
        self.started = true;
        self.last_transition = None;
    }

    pub fn current(&self) -> usize {
        self.current
    }

    /// Clip index played by the current state.
    pub fn clip_index(&self) -> usize {
        self.states.get(self.current).map(|s| s.clip).unwrap_or(0)
    }

    /// Current sheet frame index.
    pub fn frame(&self) -> Option<u32> {
        self.player.frame()
    }

    /// UV rect of the current frame on the sheet.
    pub fn uv(&self) -> Option<[f32; 4]> {
        self.player.uv(&self.sheet)
    }

    /// True while the current `Once` clip has finished.
    pub fn finished(&self) -> bool {
        self.player.finished()
    }

    /// Read-only access to the current clip player.
    pub fn player(&self) -> &ClipPlayer {
        &self.player
    }

    /// Set a boolean flag used by `Condition::Bool` / `Condition::NotBool`.
    pub fn set_bool(&mut self, id: u32, value: bool) {
        let i = id as usize;
        if self.flags.len() <= i {
            self.flags.resize(i + 1, false);
        }
        self.flags[i] = value;
    }

    pub fn get_bool(&self, id: u32) -> bool {
        self.flags.get(id as usize).copied().unwrap_or(false)
    }

    /// Queue a one-shot trigger for the next `update` (duplicates are merged).
    pub fn trigger(&mut self, id: u32) {
        if let Err(p) = self.triggers.binary_search(&id) {
            self.triggers.insert(p, id);
        }
    }

    /// Jump directly to `state` and restart its clip (pending triggers are dropped).
    pub fn force_state(&mut self, state: usize) {
        if let Some(st) = self.states.get(state) {
            if let Some(c) = self.clips.get(st.clip) {
                self.current = state;
                self.player = ClipPlayer::new(c.clone());
                self.triggers.clear();
                self.last_transition = None;
                self.started = true;
            }
        }
    }

    /// Advance the machine by `dt` seconds and return the clip events fired.
    ///
    /// 1. The current clip advances by `dt` (fired frame events are collected).
    /// 2. Transitions of the current state are checked in declaration order;
    ///    the first matching one switches state, consumes its trigger (if any)
    ///    and restarts the new clip at time 0. Chained transitions are resolved
    ///    in the same update (at most `states.len() + 1` steps).
    /// 3. Triggers left unused are cleared (they are one-shot).
    pub fn update(&mut self, dt: f32) -> Vec<u32> {
        let mut events = Vec::new();
        self.update_events(dt, &mut events);
        events
    }

    /// Same as [`SpriteStateMachine::update`] but appends events into `out`.
    pub fn update_events(&mut self, dt: f32, out: &mut Vec<u32>) {
        if self.states.is_empty() || self.clips.is_empty() {
            return;
        }
        self.last_transition = None;
        let dt = dt.max(0.0);
        if dt > 0.0 {
            self.player.advance(dt, out);
        }
        let max_steps = self.states.len() + 1;
        for _ in 0..max_steps {
            let cur = self.current;
            let Some(st) = self.states.get(cur) else { break };
            let mut chosen: Option<(usize, Option<u32>)> = None;
            for tr in &st.transitions {
                let fire = match tr.condition {
                    Condition::Always => true,
                    Condition::Bool(id) => self.get_bool(id),
                    Condition::NotBool(id) => !self.get_bool(id),
                    Condition::Trigger(id) => self.triggers.binary_search(&id).is_ok(),
                    Condition::OnFinish => self.player.finished(),
                };
                if fire {
                    let consumed = match tr.condition {
                        Condition::Trigger(id) => Some(id),
                        _ => None,
                    };
                    chosen = Some((tr.to, consumed));
                    break;
                }
            }
            let Some((to, consumed)) = chosen else { break };
            let Some(next_state) = self.states.get(to) else { break };
            let Some(clip) = self.clips.get(next_state.clip) else { break };
            if let Some(id) = consumed {
                if let Ok(p) = self.triggers.binary_search(&id) {
                    self.triggers.remove(p);
                }
            }
            let clip = clip.clone();
            self.current = to;
            self.player = ClipPlayer::new(clip);
            self.last_transition = Some((cur, to));
        }
        self.triggers.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet() -> SpriteSheet {
        SpriteSheet::new(16, 16, 4, 2) // 8 frames
    }

    fn clip(name: &str, frames: &[u32], fps: f32, mode: LoopMode) -> Clip {
        Clip::new(name, frames.to_vec(), fps, mode)
    }

    #[test]
    fn sheet_uv_and_frame_rects() {
        let s = sheet();
        assert_eq!(s.frame_count(), 8);
        assert_eq!(s.frame_rect(0), Some([0.0, 0.0, 16.0, 16.0]));
        assert_eq!(s.frame_rect(5), Some([16.0, 16.0, 16.0, 16.0])); // col 1, row 1
        assert_eq!(s.frame_rect(8), None);
        assert_eq!(s.frame_rect(u32::MAX), None);
        let uv0 = s.uv(0).unwrap();
        assert_eq!(uv0, [0.0, 0.0, 0.25, 0.5]);
        let uv7 = s.uv(7).unwrap();
        assert!((uv7[0] - 0.75).abs() < 1e-6 && (uv7[1] - 0.5).abs() < 1e-6 && (uv7[2] - 1.0).abs() < 1e-6 && (uv7[3] - 1.0).abs() < 1e-6);
        assert_eq!(s.uv(8), None);
        // Frame from an image size (64x32 with 16px frames).
        let s2 = SpriteSheet::from_image_size(64, 32, 16, 16);
        assert_eq!(s2, s);
        assert_eq!(SpriteSheet::from_image_size(20, 20, 16, 16).frame_count(), 1);
        assert_eq!(SpriteSheet::new(0, 0, 0, 0).frame_count(), 1);
    }

    #[test]
    fn once_clip_holds_last_frame_and_finishes() {
        let mut p = ClipPlayer::new(clip("jump", &[2, 3, 4], 10.0, LoopMode::Once).with_event(2, 77));
        assert!(!p.finished());
        let mut ev = Vec::new();
        p.advance(0.05, &mut ev);
        assert_eq!(p.frame(), Some(2));
        assert!(ev.is_empty());
        p.advance(0.06, &mut ev); // t = 0.11 -> slot 1
        assert_eq!(p.frame(), Some(3));
        assert!(!p.finished());
        p.advance(0.09, &mut ev); // t = 0.20 -> enters slot 2 (event 77) exactly at end
        assert_eq!(ev, vec![77]);
        assert_eq!(p.frame(), Some(4));
        assert!(!p.finished());
        p.advance(0.05, &mut ev); // t = 0.25 -> q = 2.5 >= 3? no: 3 frames at 10 fps = 0.3 s
        assert!(!p.finished());
        p.advance(0.10, &mut ev); // t = 0.35 -> finished, holds last frame
        assert!(p.finished());
        assert_eq!(p.frame(), Some(4));
        assert_eq!(ev, vec![77], "event fires only once");
        p.advance(1.0, &mut ev);
        assert_eq!(p.frame(), Some(4));
        assert_eq!(ev, vec![77]);
        // Reset restarts and fires the event again at slot 2.
        p.reset();
        assert!(!p.finished());
        let mut ev2 = Vec::new();
        p.advance(1.0, &mut ev2);
        assert_eq!(ev2, vec![77]);
        assert!(p.finished());
    }

    #[test]
    fn loop_clip_wraps_and_repeats_events() {
        let mut p = ClipPlayer::new(clip("run", &[0, 1], 10.0, LoopMode::Loop).with_event(1, 5));
        let mut ev = Vec::new();
        let mut frames = Vec::new();
        for _ in 0..10 {
            p.advance(0.1, &mut ev);
            frames.push(p.frame().unwrap());
        }
        assert_eq!(frames, vec![1, 0, 1, 0, 1, 0, 1, 0, 1, 0]);
        assert_eq!(ev.len(), 5, "slot 1 entered 5 times in 1 second: {:?}", ev);
        assert!(ev.iter().all(|e| *e == 5));
        assert!(!p.finished(), "loops never finish");
    }

    #[test]
    fn pingpong_clip_bounces_without_repeating_endpoints() {
        let mut p = ClipPlayer::new(clip("patrol", &[0, 1, 2, 3], 10.0, LoopMode::PingPong).with_event(0, 9));
        let mut ev = Vec::new();
        let mut slots = Vec::new();
        for _ in 0..10 {
            p.advance(0.1, &mut ev);
            slots.push(p.slot());
        }
        assert_eq!(slots, vec![1, 2, 3, 2, 1, 0, 1, 2, 3, 2]);
        // Slot 0 is entered at k = 0 and k = 6 -> twice in these 10 frames.
        assert_eq!(ev.len(), 2, "slot 0 events: {:?}", ev);
        assert_eq!(p.frame(), Some(2));
        // Two-frame ping-pong alternates 0,1,0,1...
        let mut p2 = ClipPlayer::new(clip("blink", &[4, 5], 4.0, LoopMode::PingPong));
        let mut s2 = Vec::new();
        let mut e2 = Vec::new();
        for _ in 0..5 {
            p2.advance(0.25, &mut e2);
            s2.push(p2.slot());
        }
        assert_eq!(s2, vec![1, 0, 1, 0, 1]);
        // Single-frame ping-pong stays on frame 0.
        let mut p3 = ClipPlayer::new(clip("one", &[7], 5.0, LoopMode::PingPong));
        p3.advance(0.5, &mut Vec::new());
        assert_eq!(p3.frame(), Some(7));
    }

    #[test]
    fn large_dt_skips_frames_but_reports_every_entered_slot() {
        let mut p = ClipPlayer::new(clip("run", &[0, 1, 2], 10.0, LoopMode::Loop).with_event(2, 42).with_event(0, 41));
        let mut ev = Vec::new();
        p.advance(0.35, &mut ev); // q: 0 -> 3.5 => entered k = 0,1,2,3 => slots 0,1,2,0
        assert_eq!(ev, vec![41, 42, 41], "events for slots 0,2,0 in order: {:?}", ev);
        assert_eq!(p.slot(), 0, "q=3.5 -> slot 0");
        // Ping-pong with a big step also visits every intermediate slot.
        let mut pp = ClipPlayer::new(clip("ping", &[0, 1, 2], 10.0, LoopMode::PingPong).with_event(1, 7));
        let mut ev2 = Vec::new();
        pp.advance(0.45, &mut ev2); // k = 0..4 -> slots 0,1,2,1,0
        assert_eq!(ev2, vec![7, 7]);
        assert_eq!(pp.slot(), 0);
    }

    fn hero_machine() -> SpriteStateMachine {
        // Clips: 0 idle, 1 run, 2 jump, 3 attack, 4 hurt (once).
        let clips = vec![
            clip("idle", &[0, 1], 4.0, LoopMode::Loop),
            clip("run", &[2, 3, 4, 5], 10.0, LoopMode::Loop),
            clip("jump", &[6], 1.0, LoopMode::Once),
            clip("attack", &[6, 7], 10.0, LoopMode::Once).with_event(1, 100),
            clip("hurt", &[7], 5.0, LoopMode::Once),
        ];
        // Flags: 0 = moving, 1 = grounded. Triggers: 10 = attack, 11 = hurt.
        const MOVING: u32 = 0;
        const GROUNDED: u32 = 1;
        const ATTACK: u32 = 10;
        const HURT: u32 = 11;
        let states = vec![
            State::new(0)
                .to(4, Condition::trigger(HURT))
                .to(3, Condition::trigger(ATTACK))
                .to(2, Condition::not_flag(GROUNDED))
                .to(1, Condition::flag(MOVING)),
            State::new(1)
                .to(4, Condition::trigger(HURT))
                .to(3, Condition::trigger(ATTACK))
                .to(2, Condition::not_flag(GROUNDED))
                .to(0, Condition::not_flag(MOVING)),
            State::new(2)
                .to(4, Condition::trigger(HURT))
                .to(3, Condition::trigger(ATTACK))
                .to(0, Condition::flag(GROUNDED)),
            State::new(3).to(0, Condition::on_finish()),
            State::new(4).to(0, Condition::on_finish()),
        ];
        SpriteStateMachine::new(sheet(), clips, states)
    }

    #[test]
    fn state_machine_bool_flags_switch_states() {
        let mut m = hero_machine();
        assert_eq!(m.current(), 0);
        m.set_bool(1, true); // grounded
        m.set_bool(0, true); // moving
        let _ = m.update(0.01);
        assert_eq!(m.current(), 1, "idle -> run by Bool(moving)");
        assert_eq!(m.last_transition, Some((0, 1)));
        // Stay in run while moving.
        let _ = m.update(0.05);
        assert_eq!(m.current(), 1);
        assert_eq!(m.last_transition, None);
        m.set_bool(0, false);
        let _ = m.update(0.01);
        assert_eq!(m.current(), 0, "run -> idle by NotBool(moving)");
        assert_eq!(m.last_transition, Some((1, 0)));
        // Falling (not grounded) has priority over moving via declaration order.
        m.set_bool(0, true);
        m.set_bool(1, false);
        let _ = m.update(0.01);
        assert_eq!(m.current(), 2, "idle/run -> jump when airborne");
    }

    #[test]
    fn state_machine_trigger_oneshot_and_on_finish() {
        let mut m = hero_machine();
        m.set_bool(1, true);
        m.trigger(10); // attack
        let ev = m.update(0.01);
        assert_eq!(m.current(), 3, "trigger switches to attack");
        assert_eq!(m.last_transition, Some((0, 3)));
        assert!(ev.is_empty());
        // Attack clip: frames 6,7 at 10 fps; slot 1 event id 100 fires at 0.1 s.
        let ev = m.update(0.11);
        assert_eq!(ev, vec![100], "attack hit frame event");
        assert!(!m.finished());
        let ev = m.update(0.12); // t = 0.23 >= 0.2 -> finished; OnFinish -> idle
        assert!(ev.is_empty());
        assert_eq!(m.current(), 0, "attack -> idle on finish: {:?}", m.last_transition);
        assert_eq!(m.last_transition, Some((3, 0)));
        // The trigger was consumed: the next updates do not re-enter attack.
        let _ = m.update(0.05);
        assert_eq!(m.current(), 0);
        // A new trigger enters attack again.
        m.trigger(10);
        let _ = m.update(0.01);
        assert_eq!(m.current(), 3);
    }

    #[test]
    fn state_machine_priority_and_chained_transitions() {
        // State 0: Trigger(5) -> 1, Trigger(6) -> 2 (priority: 5 is listed first).
        // State 2: Always -> 3 (chained in the same update).
        let clips = vec![
            clip("a", &[0], 1.0, LoopMode::Loop),
            clip("b", &[1], 1.0, LoopMode::Loop),
            clip("c", &[2], 1.0, LoopMode::Loop),
            clip("d", &[3], 1.0, LoopMode::Loop),
        ];
        let states = vec![
            State::new(0).to(1, Condition::trigger(5)).to(2, Condition::trigger(6)),
            State::new(1),
            State::new(2).to(3, Condition::always()),
            State::new(3),
        ];
        let mut m = SpriteStateMachine::new(sheet(), clips.clone(), states.clone());
        m.trigger(5);
        m.trigger(6);
        let _ = m.update(0.01);
        assert_eq!(m.current(), 1, "first matching transition wins");
        // Trigger 6 was not consumed by the chosen transition, but one-shot triggers
        // are cleared at the end of the update.
        let _ = m.update(0.01);
        assert_eq!(m.current(), 1, "unused trigger must be dropped");
        // Trigger 6 from state 0 chains 0 -> 2 -> 3 in one update.
        let mut m2 = SpriteStateMachine::new(sheet(), clips.clone(), states);
        m2.trigger(6);
        let _ = m2.update(0.01);
        assert_eq!(m2.current(), 3, "Always transition chains in the same update");
        assert_eq!(m2.last_transition, Some((2, 3)));
        // Chained transition does not advance the new clip with the same dt.
        let mut m3 = SpriteStateMachine::new(
            sheet(),
            vec![clip("x", &[0, 1, 2], 10.0, LoopMode::Loop), clip("y", &[3, 4], 10.0, LoopMode::Loop)],
            vec![State::new(0).to(1, Condition::trigger(1)), State::new(1)],
        );
        m3.trigger(1);
        let _ = m3.update(0.3); // old clip advances 3 frames, then switches to y at time 0
        assert_eq!(m3.current(), 1);
        assert_eq!(m3.frame(), Some(3), "new clip starts on its first frame");
        let _ = m3.update(0.1);
        assert_eq!(m3.frame(), Some(4));
    }

    #[test]
    fn events_from_old_clip_survive_a_transition() {
        let clips = vec![
            clip("wind", &[0, 1], 10.0, LoopMode::Once).with_event(1, 55),
            clip("next", &[2], 5.0, LoopMode::Loop),
        ];
        let states = vec![State::new(0).to(1, Condition::on_finish()), State::new(1)];
        let mut m = SpriteStateMachine::new(sheet(), clips, states);
        // dt 0.25 s: clip "wind" (2 frames at 10 fps) enters slot 1 (event 55) and finishes,
        // then transitions to "next" in the same update.
        let ev = m.update(0.25);
        assert_eq!(ev, vec![55]);
        assert_eq!(m.current(), 1);
        assert_eq!(m.frame(), Some(2));
    }

    #[test]
    fn determinism_fps_scale_and_force_state() {
        let run = || {
            let mut m = hero_machine();
            let mut log = Vec::new();
            for i in 0..120 {
                m.set_bool(0, (i / 30) % 2 == 0);
                m.set_bool(1, i % 45 != 0);
                if i == 20 || i == 70 {
                    m.trigger(10);
                }
                let ev = m.update(1.0 / 60.0);
                log.push((m.current(), m.frame(), ev));
            }
            log
        };
        let a = run();
        let b = run();
        assert_eq!(a, b, "state machine must be deterministic");
        assert!(a.iter().any(|(s, _, _)| *s == 1), "reached run");
        assert!(a.iter().any(|(s, _, _)| *s == 2), "reached jump");
        assert!(a.iter().any(|(s, _, ev)| *s == 3 && ev.contains(&100)), "attack event fired");
        // Playback speed scales clip time.
        let mut p = ClipPlayer::new(clip("run", &[0, 1, 2, 3], 10.0, LoopMode::Loop));
        p.speed = 2.0;
        p.advance(0.1, &mut Vec::new()); // effective 0.2 s -> 2 frames
        assert_eq!(p.slot(), 2);
        // force_state switches immediately and drops pending triggers.
        let mut m = hero_machine();
        m.trigger(10);
        m.force_state(1);
        assert_eq!(m.current(), 1);
        assert_eq!(m.last_transition, None);
        m.set_bool(1, true);
        m.set_bool(0, true);
        let _ = m.update(0.01);
        assert_eq!(m.current(), 1, "triggered attack was dropped by force_state");
        // reset returns to state 0 and clears flags.
        m.reset();
        assert_eq!(m.current(), 0);
        assert!(!m.get_bool(0));
        assert!(!m.get_bool(1));
        // validation reports broken configurations.
        let bad = vec![State::new(9).to(4, Condition::always())];
        let problems = SpriteStateMachine::validate_config(&[clip("e", &[], 1.0, LoopMode::Once)], &bad);
        assert_eq!(problems.len(), 3, "empty clip, missing clip and missing state target: {:?}", problems);
        assert!(m.validate().is_empty());
    }
}
