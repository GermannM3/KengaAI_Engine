//! Action-based input: raw device state, bindings, dead zones and rebinding.
//!
//! Device codes are raw numbers so the crate stays independent of any windowing
//! library: the frontend maps its keyboard/mouse/gamepad codes to
//! [`InputCode::Key`] / [`InputCode::Mouse`] / [`InputCode::PadButton`] /
//! [`InputCode::PadAxis`] and fills [`RawInput`] each frame. [`ActionInput`]
//! turns that into named actions with per-frame `pressed` / `held` / `released`
//! edges.
//!
//! ```
//! use kengai_runtime::{ActionInput, Binding, InputMap, RawInput};
//!
//! let mut map = InputMap::new();
//! map.define("jump", &[Binding::key(b' ' as u16), Binding::pad_button(0)]);
//! map.define("move_left", &[Binding::key(b'a' as u16), Binding::pad_axis(0, false)]);
//! map.define("move_right", &[Binding::key(b'd' as u16), Binding::pad_axis(0, true)]);
//! let mut input = ActionInput::new(map);
//! let mut raw = RawInput::new();
//! raw.set_key(b' ' as u16, true).set_pad_axis(0, 0.8);
//! input.update(&raw);
//! assert!(input.pressed("jump") && input.held("jump") && !input.released("jump"));
//! assert!(input.axis("move_left", "move_right") > 0.5);
//! ```

/// Number of keyboard key slots in [`RawInput`].
pub const KEY_COUNT: usize = 256;
/// Number of mouse button slots in [`RawInput`].
pub const MOUSE_BUTTONS: usize = 8;
/// Number of gamepad button slots in [`RawInput`].
pub const PAD_BUTTONS: usize = 32;
/// Number of gamepad axis slots in [`RawInput`].
pub const PAD_AXES: usize = 8;
/// Default dead zone for analog bindings (fraction of the axis range).
pub const DEFAULT_DEADZONE: f32 = 0.2;
/// An action counts as held when its combined value exceeds this threshold.
pub const HELD_THRESHOLD: f32 = 0.5;

/// Raw device state for one frame (filled by the frontend).
#[derive(Clone, Debug, PartialEq)]
pub struct RawInput {
    keys: [bool; KEY_COUNT],
    mouse: [bool; MOUSE_BUTTONS],
    pad_buttons: [bool; PAD_BUTTONS],
    pad_axes: [f32; PAD_AXES],
}

impl Default for RawInput {
    fn default() -> Self {
        Self {
            keys: [false; KEY_COUNT],
            mouse: [false; MOUSE_BUTTONS],
            pad_buttons: [false; PAD_BUTTONS],
            pad_axes: [0.0; PAD_AXES],
        }
    }
}

impl RawInput {
    pub fn new() -> Self {
        Self::default()
    }

    /// Release every key/button and center every axis.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Set a keyboard key state; out-of-range codes are ignored.
    pub fn set_key(&mut self, code: u16, down: bool) -> &mut Self {
        if (code as usize) < KEY_COUNT {
            self.keys[code as usize] = down;
        }
        self
    }

    pub fn key(&self, code: u16) -> bool {
        self.keys.get(code as usize).copied().unwrap_or(false)
    }

    /// Set a mouse button state; out-of-range buttons are ignored.
    pub fn set_mouse(&mut self, button: u8, down: bool) -> &mut Self {
        if (button as usize) < MOUSE_BUTTONS {
            self.mouse[button as usize] = down;
        }
        self
    }

    pub fn mouse(&self, button: u8) -> bool {
        self.mouse.get(button as usize).copied().unwrap_or(false)
    }

    /// Set a gamepad button state; out-of-range buttons are ignored.
    pub fn set_pad_button(&mut self, button: u8, down: bool) -> &mut Self {
        if (button as usize) < PAD_BUTTONS {
            self.pad_buttons[button as usize] = down;
        }
        self
    }

    pub fn pad_button(&self, button: u8) -> bool {
        self.pad_buttons.get(button as usize).copied().unwrap_or(false)
    }

    /// Set a gamepad axis value (clamped to `-1..=1`; non-finite becomes 0).
    pub fn set_pad_axis(&mut self, axis: u8, value: f32) -> &mut Self {
        if (axis as usize) < PAD_AXES {
            self.pad_axes[axis as usize] = if value.is_finite() { value.clamp(-1.0, 1.0) } else { 0.0 };
        }
        self
    }

    pub fn pad_axis(&self, axis: u8) -> f32 {
        self.pad_axes.get(axis as usize).copied().unwrap_or(0.0)
    }
}

/// Device code a [`Binding`] listens to. The payload is a raw code chosen by
/// the frontend (for example a key code, a mouse button index, a gamepad
/// button index or a gamepad axis index).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InputCode {
    Key(u16),
    Mouse(u8),
    PadButton(u8),
    PadAxis(u8),
}

/// One way to activate an action: a device code, a direction scale and an
/// analog dead zone. Digital codes give `0.0` or `1.0`; analog axes are
/// rescaled after the dead zone (see [`Binding::value`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Binding {
    pub code: InputCode,
    /// `-1.0` or `1.0` for axis direction (also scales analog values); ignored
    /// for digital codes.
    pub scale: f32,
    /// Dead zone for analog bindings (`0..0.95`); ignored for digital codes.
    pub deadzone: f32,
}

impl Binding {
    fn new(code: InputCode, scale: f32, deadzone: f32) -> Self {
        Self {
            code,
            scale: if scale < 0.0 { -1.0 } else { 1.0 },
            deadzone: if deadzone.is_finite() { deadzone.clamp(0.0, 0.95) } else { DEFAULT_DEADZONE },
        }
    }

    pub fn key(code: u16) -> Self {
        Self::new(InputCode::Key(code), 1.0, DEFAULT_DEADZONE)
    }

    pub fn mouse(button: u8) -> Self {
        Self::new(InputCode::Mouse(button), 1.0, DEFAULT_DEADZONE)
    }

    pub fn pad_button(button: u8) -> Self {
        Self::new(InputCode::PadButton(button), 1.0, DEFAULT_DEADZONE)
    }

    /// Gamepad axis direction: `positive = true` reads the axis as is,
    /// `false` mirrors it (so left/right triggers or a stick's two directions
    /// can use the same axis with opposite scales — such bindings do not
    /// conflict).
    pub fn pad_axis(axis: u8, positive: bool) -> Self {
        Self::new(InputCode::PadAxis(axis), if positive { 1.0 } else { -1.0 }, DEFAULT_DEADZONE)
    }

    pub fn with_scale(mut self, scale: f32) -> Self {
        self.scale = if scale < 0.0 { -1.0 } else { 1.0 };
        self
    }

    pub fn with_deadzone(mut self, deadzone: f32) -> Self {
        self.deadzone = if deadzone.is_finite() { deadzone.clamp(0.0, 0.95) } else { DEFAULT_DEADZONE };
        self
    }

    /// True when the binding is analog (gamepad axis).
    pub fn is_axis(&self) -> bool {
        matches!(self.code, InputCode::PadAxis(_))
    }

    /// Raw value in `-1..=1` for this binding: digital `0`/`1`, analog axis
    /// rescaled after the dead zone (`(|v| - dz) / (1 - dz) * sign(v) * scale`).
    pub fn value(&self, raw: &RawInput) -> f32 {
        let v = match self.code {
            InputCode::Key(c) => {
                if raw.key(c) {
                    1.0
                } else {
                    0.0
                }
            }
            InputCode::Mouse(b) => {
                if raw.mouse(b) {
                    1.0
                } else {
                    0.0
                }
            }
            InputCode::PadButton(b) => {
                if raw.pad_button(b) {
                    1.0
                } else {
                    0.0
                }
            }
            InputCode::PadAxis(a) => {
                let dz = self.deadzone.clamp(0.0, 0.95);
                let signed = raw.pad_axis(a) * self.scale;
                if signed.abs() <= dz {
                    0.0
                } else {
                    ((signed.abs() - dz) / (1.0 - dz)) * signed.signum()
                }
            }
        };
        v.clamp(-1.0, 1.0)
    }

    /// Two bindings conflict when they read the same device code and push in
    /// the same direction (axis bindings with opposite scales may coexist).
    pub fn conflicts_with(&self, other: &Binding) -> bool {
        self.code == other.code && (!self.is_axis() || self.scale == other.scale)
    }
}

#[derive(Clone, Debug)]
struct ActionDef {
    name: String,
    bindings: Vec<Binding>,
}

/// Named actions with their bindings.
#[derive(Clone, Debug, Default)]
pub struct InputMap {
    actions: Vec<ActionDef>,
}

impl InputMap {
    pub fn new() -> Self {
        Self::default()
    }

    /// Define (or redefine) an action with the given bindings. Existing
    /// bindings of the action are replaced.
    pub fn define(&mut self, action: &str, bindings: &[Binding]) -> &mut Self {
        match self.actions.iter_mut().find(|a| a.name == action) {
            Some(a) => {
                a.bindings.clear();
                for b in bindings {
                    if !a.bindings.iter().any(|e| e.conflicts_with(b)) {
                        a.bindings.push(*b);
                    }
                }
            }
            None => {
                let mut list = Vec::new();
                for b in bindings {
                    if !list.iter().any(|e: &Binding| e.conflicts_with(b)) {
                        list.push(*b);
                    }
                }
                self.actions.push(ActionDef { name: action.to_string(), bindings: list });
            }
        }
        self
    }

    /// Action names in definition order.
    pub fn action_names(&self) -> Vec<&str> {
        self.actions.iter().map(|a| a.name.as_str()).collect()
    }

    pub fn len(&self) -> usize {
        self.actions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.actions.is_empty()
    }

    pub fn contains(&self, action: &str) -> bool {
        self.actions.iter().any(|a| a.name == action)
    }

    pub fn bindings(&self, action: &str) -> Option<&[Binding]> {
        self.actions.iter().find(|a| a.name == action).map(|a| a.bindings.as_slice())
    }

    fn index_of(&self, action: &str) -> Option<usize> {
        self.actions.iter().position(|a| a.name == action)
    }

    /// Name of another action that already uses a binding conflicting with
    /// `binding` (ignoring `action` itself).
    pub fn find_conflict(&self, action: &str, binding: Binding) -> Option<String> {
        for a in &self.actions {
            if a.name == action {
                continue;
            }
            if a.bindings.iter().any(|b| b.conflicts_with(&binding)) {
                return Some(a.name.clone());
            }
        }
        None
    }

    /// Add a binding to `action` (creating the action if needed). Fails when
    /// another action already uses a conflicting binding.
    pub fn bind(&mut self, action: &str, binding: Binding) -> Result<(), String> {
        if let Some(other) = self.find_conflict(action, binding) {
            return Err(format!("binding {:?} is already used by action '{}'", binding.code, other));
        }
        match self.actions.iter_mut().find(|a| a.name == action) {
            Some(a) => {
                if !a.bindings.iter().any(|b| b.conflicts_with(&binding)) {
                    a.bindings.push(binding);
                }
            }
            None => self.actions.push(ActionDef { name: action.to_string(), bindings: vec![binding] }),
        }
        Ok(())
    }

    /// Replace the binding in `slot` of `action`. If another action uses a
    /// conflicting binding it is removed from that action and its name is
    /// returned (`Ok(Some(name))`); `Ok(None)` means no conflict. Fails when
    /// the action or slot does not exist.
    pub fn rebind(&mut self, action: &str, slot: usize, binding: Binding) -> Result<Option<String>, String> {
        let idx = self.index_of(action).ok_or_else(|| format!("unknown action '{}'", action))?;
        if slot >= self.actions[idx].bindings.len() {
            return Err(format!("action '{}' has no binding slot {}", action, slot));
        }
        let mut removed_from = None;
        for (i, a) in self.actions.iter_mut().enumerate() {
            if i == idx {
                continue;
            }
            let before = a.bindings.len();
            a.bindings.retain(|b| !b.conflicts_with(&binding));
            if a.bindings.len() != before && removed_from.is_none() {
                removed_from = Some(a.name.clone());
            }
        }
        // Replace the slot and drop duplicates inside the same action.
        let a = &mut self.actions[idx];
        a.bindings[slot] = binding;
        let mut seen: Vec<Binding> = Vec::new();
        a.bindings.retain(|b| {
            if seen.iter().any(|s| s.conflicts_with(b)) {
                false
            } else {
                seen.push(*b);
                true
            }
        });
        Ok(removed_from)
    }

    /// Remove and return the binding in `slot` of `action`.
    pub fn unbind(&mut self, action: &str, slot: usize) -> Result<Binding, String> {
        let idx = self.index_of(action).ok_or_else(|| format!("unknown action '{}'", action))?;
        let a = &mut self.actions[idx];
        if slot >= a.bindings.len() {
            return Err(format!("action '{}' has no binding slot {}", action, slot));
        }
        Ok(a.bindings.remove(slot))
    }

    /// Remove every binding of `action` (the action itself stays defined).
    pub fn clear_action(&mut self, action: &str) -> bool {
        match self.actions.iter_mut().find(|a| a.name == action) {
            Some(a) => {
                let had = !a.bindings.is_empty();
                a.bindings.clear();
                had
            }
            None => false,
        }
    }

    /// Combined value per action in definition order: the sum of its binding
    /// values clamped to `-1..=1` (two opposite keys on one axis cancel out).
    pub fn evaluate(&self, raw: &RawInput) -> Vec<f32> {
        self.actions
            .iter()
            .map(|a| a.bindings.iter().map(|b| b.value(raw)).sum::<f32>().clamp(-1.0, 1.0))
            .collect()
    }
}

/// Per-frame action state with edge detection.
///
/// Call [`update`](Self::update) once per frame with the raw device state,
/// then query actions by name. An action is *held* while its value exceeds
/// [`HELD_THRESHOLD`], *pressed* on the first frame it becomes held and
/// *released* on the first frame it stops being held.
#[derive(Clone, Debug)]
pub struct ActionInput {
    map: InputMap,
    values: Vec<f32>,
    held: Vec<bool>,
    prev_held: Vec<bool>,
    pressed: Vec<bool>,
    released: Vec<bool>,
}

impl ActionInput {
    pub fn new(map: InputMap) -> Self {
        let n = map.len();
        Self {
            map,
            values: vec![0.0; n],
            held: vec![false; n],
            prev_held: vec![false; n],
            pressed: vec![false; n],
            released: vec![false; n],
        }
    }

    pub fn map(&self) -> &InputMap {
        &self.map
    }

    /// Mutable access for rebinding; call [`update`](Self::update) afterwards
    /// (state vectors are resized automatically if actions were added).
    pub fn map_mut(&mut self) -> &mut InputMap {
        &mut self.map
    }

    fn idx(&self, action: &str) -> Option<usize> {
        self.map.actions.iter().position(|a| a.name == action)
    }

    /// Evaluate the map against `raw` and compute edges for this frame.
    pub fn update(&mut self, raw: &RawInput) {
        let n = self.map.len();
        self.values = self.map.evaluate(raw);
        // Keep edge history for actions that existed before; new actions start released.
        self.prev_held.resize(n, false);
        self.held = self.values.iter().map(|v| v.abs() > HELD_THRESHOLD).collect();
        self.pressed = self.held.iter().zip(self.prev_held.iter()).map(|(h, p)| *h && !*p).collect();
        self.released = self.held.iter().zip(self.prev_held.iter()).map(|(h, p)| !*h && *p).collect();
        self.prev_held = self.held.clone();
    }

    /// Zero all values and drop every edge (for example when the window loses focus).
    pub fn clear(&mut self) {
        let n = self.map.len();
        self.values = vec![0.0; n];
        self.held = vec![false; n];
        self.prev_held = vec![false; n];
        self.pressed = vec![false; n];
        self.released = vec![false; n];
    }

    /// Action value in `-1..=1` (`0.0` for unknown actions).
    pub fn value(&self, action: &str) -> f32 {
        self.idx(action).and_then(|i| self.values.get(i).copied()).unwrap_or(0.0)
    }

    pub fn held(&self, action: &str) -> bool {
        self.idx(action).and_then(|i| self.held.get(i).copied()).unwrap_or(false)
    }

    pub fn pressed(&self, action: &str) -> bool {
        self.idx(action).and_then(|i| self.pressed.get(i).copied()).unwrap_or(false)
    }

    pub fn released(&self, action: &str) -> bool {
        self.idx(action).and_then(|i| self.released.get(i).copied()).unwrap_or(false)
    }

    /// Signed axis from two actions: `value(positive) - value(negative)`,
    /// clamped to `-1..=1` (for example `axis("move_left", "move_right")`).
    pub fn axis(&self, negative: &str, positive: &str) -> f32 {
        (self.value(positive) - self.value(negative)).clamp(-1.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_input_stores_and_sanitises() {
        let mut raw = RawInput::new();
        assert!(!raw.key(10) && !raw.mouse(1) && !raw.pad_button(3) && raw.pad_axis(0) == 0.0);
        raw.set_key(10, true).set_mouse(2, true).set_pad_button(5, true).set_pad_axis(1, 5.0);
        assert!(raw.key(10) && raw.mouse(2) && raw.pad_button(5));
        assert_eq!(raw.pad_axis(1), 1.0, "axis is clamped to 1");
        raw.set_pad_axis(1, -9.0);
        assert_eq!(raw.pad_axis(1), -1.0);
        raw.set_pad_axis(1, f32::NAN);
        assert_eq!(raw.pad_axis(1), 0.0, "NaN axis becomes 0");
        // Out-of-range codes are ignored, never panic.
        raw.set_key(9999, true).set_mouse(200, true).set_pad_button(250, true).set_pad_axis(250, 1.0);
        assert!(!raw.key(9999) && !raw.mouse(200) && !raw.pad_button(250) && raw.pad_axis(250) == 0.0);
        raw.clear();
        assert!(!raw.key(10) && !raw.mouse(2) && !raw.pad_button(5) && raw.pad_axis(1) == 0.0);
    }

    #[test]
    fn binding_values_deadzone_and_scales() {
        let mut raw = RawInput::new();
        let left_key = Binding::key(65);
        let right_axis = Binding::pad_axis(0, true);
        let left_axis = Binding::pad_axis(0, false);
        assert_eq!(left_key.value(&raw), 0.0);
        raw.set_key(65, true);
        assert_eq!(left_key.value(&raw), 1.0);
        raw.set_key(65, false);
        // Dead zone 0.2: 0.1 -> 0, 0.2 -> 0, 0.6 -> (0.6-0.2)/0.8 = 0.5, 1.0 -> 1.0.
        for (axis, want) in [(0.1, 0.0), (0.2, 0.0), (0.6, 0.5), (1.0, 1.0), (-1.0, -1.0)] {
            raw.set_pad_axis(0, axis);
            let got = right_axis.value(&raw);
            assert!((got - want).abs() < 1e-5, "axis {} -> {} (want {})", axis, got, want);
        }
        raw.set_pad_axis(0, 0.6);
        assert!((left_axis.value(&raw) + 0.5).abs() < 1e-5, "mirrored axis is negative: {}", left_axis.value(&raw));
        assert!((left_axis.with_scale(1.0).value(&raw) - 0.5).abs() < 1e-5, "zero dead zone turns 0.6 into 0.6");
        // Custom dead zone and scaling.
        let wide = Binding::pad_axis(2, true).with_deadzone(0.5);
        raw.set_pad_axis(2, 0.75);
        assert!((wide.value(&raw) - 0.5).abs() < 1e-5, "dead zone 0.5: 0.75 -> 0.5, got {}", wide.value(&raw));
        raw.set_pad_axis(2, 0.4);
        assert_eq!(wide.value(&raw), 0.0);
        // Mouse and pad buttons.
        raw.set_mouse(1, true).set_pad_button(4, true);
        assert_eq!(Binding::mouse(1).value(&raw), 1.0);
        assert_eq!(Binding::pad_button(4).value(&raw), 1.0);
        assert_eq!(Binding::pad_button(5).value(&raw), 0.0);
        // Conflict rule: digital same code conflicts, axis opposite scales do not.
        assert!(Binding::key(65).conflicts_with(&Binding::key(65)));
        assert!(!Binding::key(65).conflicts_with(&Binding::key(66)));
        assert!(!Binding::pad_axis(0, true).conflicts_with(&Binding::pad_axis(0, false)));
        assert!(Binding::pad_axis(0, true).conflicts_with(&Binding::pad_axis(0, true).with_deadzone(0.4)));
    }

    #[test]
    fn map_evaluates_actions_and_clamps() {
        let mut map = InputMap::new();
        map.define("fire", &[Binding::mouse(0), Binding::pad_button(7)]);
        map.define("move_left", &[Binding::key(65), Binding::pad_axis(0, false)]);
        map.define("move_right", &[Binding::key(68), Binding::pad_axis(0, true)]);
        assert_eq!(map.action_names(), vec!["fire", "move_left", "move_right"]);
        assert!(map.contains("fire") && !map.contains("jump"));
        let mut raw = RawInput::new();
        assert_eq!(map.evaluate(&raw), vec![0.0, 0.0, 0.0]);
        raw.set_mouse(0, true).set_key(68, true);
        assert_eq!(map.evaluate(&raw), vec![1.0, 0.0, 1.0]);
        // Both directions at once give 1 on each side; ActionInput::axis cancels them (see below).
        raw.set_pad_axis(0, 0.0).set_key(65, true).set_key(68, true);
        let v = map.evaluate(&raw);
        assert_eq!((v[1], v[2]), (1.0, 1.0), "left and right both active");
        // Key + full right axis = 2 -> clamped to 1.
        raw.set_key(65, false).set_pad_axis(0, 1.0);
        assert_eq!(map.evaluate(&raw)[2], 1.0);
        let mut both = ActionInput::new(map.clone());
        let mut raw_both = RawInput::new();
        raw_both.set_key(65, true).set_key(68, true);
        both.update(&raw_both);
        assert_eq!(both.axis("move_left", "move_right"), 0.0, "opposite actions cancel on axis()");
        raw.set_pad_axis(0, 0.0);
        // Digital via gamepad button.
        raw.set_mouse(0, false).set_pad_button(7, true);
        assert_eq!(map.evaluate(&raw)[0], 1.0);
        // Redefining replaces bindings; duplicates inside one action are dropped.
        map.define("fire", &[Binding::key(70), Binding::key(70), Binding::mouse(0)]);
        assert_eq!(map.bindings("fire").map(|b| b.len()), Some(2));
        raw.set_pad_button(7, false).set_key(70, true);
        assert_eq!(map.evaluate(&raw)[0], 1.0);
    }

    #[test]
    fn action_input_reports_edges_and_axis() {
        let mut map = InputMap::new();
        map.define("jump", &[Binding::key(32), Binding::pad_button(0)]);
        map.define("move_left", &[Binding::key(65), Binding::pad_axis(0, false)]);
        map.define("move_right", &[Binding::key(68), Binding::pad_axis(0, true)]);
        let mut input = ActionInput::new(map);
        let mut raw = RawInput::new();
        input.update(&raw);
        assert!(!input.held("jump") && !input.pressed("jump") && !input.released("jump"));
        assert_eq!(input.value("jump"), 0.0);
        assert_eq!(input.axis("move_left", "move_right"), 0.0);
        // Frame 2: press space -> pressed + held, not released.
        raw.set_key(32, true);
        input.update(&raw);
        assert!(input.pressed("jump") && input.held("jump") && !input.released("jump"));
        // Frame 3: still held -> held only (edge gone).
        input.update(&raw);
        assert!(!input.pressed("jump") && input.held("jump") && !input.released("jump"));
        // Frame 4: release -> released only.
        raw.set_key(32, false);
        input.update(&raw);
        assert!(!input.pressed("jump") && !input.held("jump") && input.released("jump"));
        // Frame 5: idle -> no edges.
        input.update(&raw);
        assert!(!input.pressed("jump") && !input.released("jump"));
        // Digital + analog: axis helper returns signed direction.
        raw.set_pad_axis(0, 0.8);
        input.update(&raw);
        assert!(input.axis("move_left", "move_right") > 0.5, "axis right: {}", input.axis("move_left", "move_right"));
        raw.set_pad_axis(0, -0.8);
        input.update(&raw);
        assert!(input.axis("move_left", "move_right") < -0.5);
        // Small stick drift inside the dead zone does not hold the action.
        raw.set_pad_axis(0, 0.15);
        input.update(&raw);
        assert!(!input.held("move_right") && !input.held("move_left"));
        // Unknown actions are quiet.
        assert_eq!(input.value("nope"), 0.0);
        assert!(!input.held("nope") && !input.pressed("nope") && !input.released("nope"));
        // clear() drops values and edges.
        raw.set_key(32, true);
        input.update(&raw);
        input.clear();
        assert!(!input.held("jump") && !input.pressed("jump"));
        input.update(&raw);
        assert!(input.pressed("jump"), "after clear the next press is a fresh edge");
    }

    #[test]
    fn bind_rebind_conflict_and_unbind() {
        let mut map = InputMap::new();
        map.define("jump", &[Binding::key(32)]);
        map.define("fire", &[Binding::mouse(0)]);
        map.define("move_left", &[Binding::key(65), Binding::pad_axis(0, false)]);
        map.define("move_right", &[Binding::key(68), Binding::pad_axis(0, true)]);
        // Binding a key already used by another action fails with a clear error.
        let err = map.bind("jump", Binding::key(65)).unwrap_err();
        assert!(err.contains("move_left"), "error names the conflicting action: {}", err);
        // Adding a new action via bind() works, and the same axis with opposite sign is allowed.
        map.bind("brake", Binding::key(66)).unwrap();
        map.bind("boost", Binding::pad_axis(1, true)).unwrap();
        map.bind("reverse", Binding::pad_axis(1, false)).unwrap();
        assert!(map.contains("boost") && map.contains("reverse") && map.contains("brake"));
        // Single-key jump stays in slot 0; right axis (slot 1) and left axis (slot 0) coexist.
        assert_eq!(map.bindings("move_right").map(|b| b.len()), Some(2));
        // Rebind "jump" slot 0 to key 65 (currently on move_left): steals it and reports the donor.
        let removed = map.rebind("jump", 0, Binding::key(65)).unwrap();
        assert_eq!(removed.as_deref(), Some("move_left"));
        assert_eq!(map.bindings("jump"), Some(&[Binding::key(65)][..]));
        let left = map.bindings("move_left").unwrap();
        assert!(left.iter().all(|b| b.code != InputCode::Key(65)), "stolen key removed from move_left: {:?}", left);
        assert_eq!(left.len(), 1, "move_left keeps its pad axis");
        // Rebind without conflict returns None.
        let none = map.rebind("fire", 0, Binding::pad_button(7)).unwrap();
        assert!(none.is_none());
        assert_eq!(map.bindings("fire"), Some(&[Binding::pad_button(7)][..]));
        // Rebind errors: unknown action / bad slot.
        assert!(map.rebind("nope", 0, Binding::key(1)).is_err());
        assert!(map.rebind("fire", 5, Binding::key(1)).is_err());
        // unbind / clear_action.
        let b = map.unbind("fire", 0).unwrap();
        assert_eq!(b, Binding::pad_button(7));
        assert_eq!(map.bindings("fire").map(|b| b.len()), Some(0));
        assert!(map.unbind("fire", 0).is_err());
        assert!(map.clear_action("jump"));
        assert!(!map.clear_action("jump"), "already empty");
        assert!(!map.clear_action("missing"));
        // find_conflict reports the owner of a binding (own binding is not a conflict).
        assert!(map.find_conflict("brake", Binding::key(66)).is_none(), "own binding is not a conflict");
        assert_eq!(map.find_conflict("jump", Binding::key(66)).as_deref(), Some("brake"));
    }

    #[test]
    fn rebinding_while_running_resizes_state() {
        let mut map = InputMap::new();
        map.define("fire", &[Binding::mouse(0)]);
        let mut input = ActionInput::new(map);
        let mut raw = RawInput::new();
        raw.set_mouse(0, true);
        input.update(&raw);
        assert!(input.held("fire") && input.pressed("fire"));
        // Rebind fire to key F and add a new action "jump".
        input.map_mut().rebind("fire", 0, Binding::key(70)).unwrap();
        input.map_mut().bind("jump", Binding::key(32)).unwrap();
        let mut raw2 = RawInput::new();
        raw2.set_key(70, true).set_key(32, true);
        input.update(&raw2);
        assert!(input.held("fire"), "fire follows the new binding");
        assert!(input.held("jump"), "new action is active immediately");
        assert!(!input.pressed("fire"), "the action stayed held across the rebind (no new edge)");
        // New action starts as a fresh press.
        assert!(input.pressed("jump"));
        // Removing the binding stops the action and reports release.
        input.map_mut().clear_action("fire");
        input.update(&raw2);
        assert!(!input.held("fire") && input.released("fire"));
        assert!(input.held("jump"));
    }
}
