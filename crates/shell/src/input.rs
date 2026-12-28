//! Raw input snapshot filled by the window shell: keyboard, mouse, wheel, text.
//!
//! The host reads the state during `FrameSource::update` and the shell clears
//! the per-frame edge accumulators (`pressed`, `released`, `mouse_delta`,
//! `wheel`, `text`) right after the frame.

use winit::keyboard::KeyCode;

/// Logical keys tracked by the shell.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Key {
    A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
    Num0, Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9,
    Up, Down, Left, Right,
    Enter, Escape, Space, Tab, Backspace,
    Shift, Ctrl, Alt,
    F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
}

/// Map a winit physical key code to a logical [`Key`].
pub fn map_key(code: KeyCode) -> Option<Key> {
    use KeyCode::*;
    Some(match code {
        KeyA => Key::A, KeyB => Key::B, KeyC => Key::C, KeyD => Key::D, KeyE => Key::E,
        KeyF => Key::F, KeyG => Key::G, KeyH => Key::H, KeyI => Key::I, KeyJ => Key::J,
        KeyK => Key::K, KeyL => Key::L, KeyM => Key::M, KeyN => Key::N, KeyO => Key::O,
        KeyP => Key::P, KeyQ => Key::Q, KeyR => Key::R, KeyS => Key::S, KeyT => Key::T,
        KeyU => Key::U, KeyV => Key::V, KeyW => Key::W, KeyX => Key::X, KeyY => Key::Y,
        KeyZ => Key::Z,
        Digit0 | Numpad0 => Key::Num0, Digit1 | Numpad1 => Key::Num1, Digit2 | Numpad2 => Key::Num2,
        Digit3 | Numpad3 => Key::Num3, Digit4 | Numpad4 => Key::Num4, Digit5 | Numpad5 => Key::Num5,
        Digit6 | Numpad6 => Key::Num6, Digit7 | Numpad7 => Key::Num7, Digit8 | Numpad8 => Key::Num8,
        Digit9 | Numpad9 => Key::Num9,
        ArrowUp => Key::Up, ArrowDown => Key::Down, ArrowLeft => Key::Left, ArrowRight => Key::Right,
        Enter | NumpadEnter => Key::Enter, Escape => Key::Escape, Space => Key::Space, Tab => Key::Tab,
        Backspace => Key::Backspace,
        ShiftLeft | ShiftRight => Key::Shift, ControlLeft | ControlRight => Key::Ctrl,
        AltLeft | AltRight => Key::Alt,
        F1 => Key::F1, F2 => Key::F2, F3 => Key::F3, F4 => Key::F4, F5 => Key::F5, F6 => Key::F6,
        F7 => Key::F7, F8 => Key::F8, F9 => Key::F9, F10 => Key::F10, F11 => Key::F11, F12 => Key::F12,
        _ => return None,
    })
}

/// Per-frame input snapshot (edge lists cleared by [`InputState::end_frame`]).
#[derive(Clone, Debug, Default)]
pub struct InputState {
    held: Vec<Key>,
    pressed: Vec<Key>,
    released: Vec<Key>,
    /// Cursor position in window physical pixels.
    pub mouse: [f32; 2],
    /// Cursor movement since the previous frame.
    pub mouse_delta: [f32; 2],
    /// Wheel delta accumulated since the previous frame (positive = up).
    pub wheel: f32,
    pub mouse_left: bool,
    pub mouse_right: bool,
    /// Typed characters since the previous frame (printable text input).
    pub text: String,
}

impl InputState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Key is currently held down.
    pub fn is_held(&self, k: Key) -> bool {
        self.held.contains(&k)
    }

    /// Key went down during this frame (first press, key repeat suppressed).
    pub fn was_pressed(&self, k: Key) -> bool {
        self.pressed.contains(&k)
    }

    /// Key went up during this frame.
    pub fn was_released(&self, k: Key) -> bool {
        self.released.contains(&k)
    }

    pub fn held_keys(&self) -> &[Key] {
        &self.held
    }

    pub fn pressed_keys(&self) -> &[Key] {
        &self.pressed
    }

    /// Feed a key-down event; `repeat` marks auto-repeat (held stays, pressed not).
    pub fn key_down(&mut self, k: Key, repeat: bool) {
        if !self.held.contains(&k) {
            self.held.push(k);
        }
        if !repeat && !self.pressed.contains(&k) {
            self.pressed.push(k);
        }
    }

    /// Feed a key-up event.
    pub fn key_up(&mut self, k: Key) {
        self.held.retain(|x| *x != k);
        if !self.released.contains(&k) {
            self.released.push(k);
        }
    }

    /// Forget held keys (focus lost) without producing release edges.
    pub fn clear_held(&mut self) {
        self.held.clear();
    }

    /// Drop all state (e.g. when the window is recreated).
    pub fn reset(&mut self) {
        *self = InputState::new();
    }

    /// Clear per-frame edges (called by the shell after the frame was rendered).
    pub fn end_frame(&mut self) {
        self.pressed.clear();
        self.released.clear();
        self.mouse_delta = [0.0, 0.0];
        self.wheel = 0.0;
        self.text.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_edges_and_held() {
        let mut s = InputState::new();
        assert!(!s.is_held(Key::W) && !s.was_pressed(Key::W));
        s.key_down(Key::W, false);
        assert!(s.is_held(Key::W));
        assert!(s.was_pressed(Key::W));
        // auto-repeat does not duplicate the pressed edge nor the held entry
        s.key_down(Key::W, true);
        assert_eq!(s.held_keys(), &[Key::W]);
        assert_eq!(s.pressed_keys(), &[Key::W]);
        s.end_frame();
        assert!(s.is_held(Key::W), "held survives end_frame");
        assert!(!s.was_pressed(Key::W), "edges cleared");
        s.key_up(Key::W);
        assert!(!s.is_held(Key::W));
        assert!(s.was_released(Key::W));
        s.end_frame();
        assert!(!s.was_released(Key::W));
    }

    #[test]
    fn end_frame_clears_deltas_text_wheel() {
        let mut s = InputState::new();
        s.mouse_delta = [3.0, -2.0];
        s.wheel = 1.5;
        s.text.push_str("abc");
        s.mouse_left = true;
        s.end_frame();
        assert_eq!(s.mouse_delta, [0.0, 0.0]);
        assert_eq!(s.wheel, 0.0);
        assert!(s.text.is_empty());
        assert!(s.mouse_left, "button state survives");
    }

    #[test]
    fn clear_held_does_not_emit_release() {
        let mut s = InputState::new();
        s.key_down(Key::A, false);
        s.clear_held();
        assert!(!s.is_held(Key::A));
        assert!(!s.was_released(Key::A));
    }

    #[test]
    fn map_key_common_keys() {
        assert_eq!(map_key(KeyCode::Escape), Some(Key::Escape));
        assert_eq!(map_key(KeyCode::KeyW), Some(Key::W));
        assert_eq!(map_key(KeyCode::ArrowUp), Some(Key::Up));
        assert_eq!(map_key(KeyCode::ShiftLeft), Some(Key::Shift));
        assert_eq!(map_key(KeyCode::ShiftRight), Some(Key::Shift));
        assert_eq!(map_key(KeyCode::Digit1), Some(Key::Num1));
        assert_eq!(map_key(KeyCode::Numpad5), Some(Key::Num5));
        assert_eq!(map_key(KeyCode::F11), Some(Key::F11));
        assert_eq!(map_key(KeyCode::F12), Some(Key::F12));
        assert_eq!(map_key(KeyCode::KeyZ), Some(Key::Z));
        assert_eq!(map_key(KeyCode::NumpadEnter), Some(Key::Enter));
        assert_eq!(map_key(KeyCode::ContextMenu), None);
    }
}
