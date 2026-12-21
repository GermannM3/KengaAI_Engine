use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeyCode {
    Key0,
    Key1,
    Key2,
    Key3,
    Key4,
    Key5,
    Key6,
    Key7,
    Key8,
    Key9,
    A, B, C, D, E, F, G, H, I, J, K, L, M,
    N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
    F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
    Escape,
    Space,
    LShift, RShift,
    LControl, RControl,
    LAlt, RAlt,
    Enter,
    Backspace,
    Tab,
    Up, Down, Left, Right,
    Home, End, PageUp, PageDown,
    Insert, Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Extra1,
    Extra2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GamepadButton {
    A, B, X, Y,
    DPadUp, DPadDown, DPadLeft, DPadRight,
    LeftStick, RightStick,
    LeftShoulder, RightShoulder,
    Start, Select,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GamepadAxis {
    LeftX, LeftY,
    RightX, RightY,
    LeftTrigger, RightTrigger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Action {
    MoveForward,
    MoveBack,
    MoveLeft,
    MoveRight,
    Jump,
    Attack,
    Dash,
    Crouch,
    Interact,
    Pause,
    Confirm,
    Cancel,
    Sprint,
    Reload,
    Aim,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InputMapping {
    pub key_to_action: HashMap<KeyCode, Action>,
    pub mouse_to_action: HashMap<MouseButton, Action>,
    pub gamepad_to_action: HashMap<GamepadButton, Action>,
    pub sensitivity: f32,
    pub gamepad_deadzone: f32,
}

impl Default for InputMapping {
    fn default() -> Self {
        let mut key_to_action = HashMap::new();
        key_to_action.insert(KeyCode::W, Action::MoveForward);
        key_to_action.insert(KeyCode::S, Action::MoveBack);
        key_to_action.insert(KeyCode::A, Action::MoveLeft);
        key_to_action.insert(KeyCode::D, Action::MoveRight);
        key_to_action.insert(KeyCode::Space, Action::Jump);
        key_to_action.insert(KeyCode::LShift, Action::Sprint);
        key_to_action.insert(KeyCode::LControl, Action::Crouch);
        key_to_action.insert(KeyCode::E, Action::Interact);
        key_to_action.insert(KeyCode::R, Action::Reload);
        key_to_action.insert(KeyCode::Escape, Action::Pause);
        key_to_action.insert(KeyCode::Enter, Action::Confirm);
        key_to_action.insert(KeyCode::F, Action::Attack);

        let mut mouse_to_action = HashMap::new();
        mouse_to_action.insert(MouseButton::Left, Action::Attack);
        mouse_to_action.insert(MouseButton::Right, Action::Aim);

        let mut gamepad_to_action = HashMap::new();
        gamepad_to_action.insert(GamepadButton::A, Action::Jump);
        gamepad_to_action.insert(GamepadButton::X, Action::Attack);
        gamepad_to_action.insert(GamepadButton::B, Action::Dash);
        gamepad_to_action.insert(GamepadButton::Start, Action::Pause);
        gamepad_to_action.insert(GamepadButton::LeftShoulder, Action::Aim);
        gamepad_to_action.insert(GamepadButton::RightShoulder, Action::Sprint);

        Self {
            key_to_action,
            mouse_to_action,
            gamepad_to_action,
            sensitivity: 1.0,
            gamepad_deadzone: 0.2,
        }
    }
}

pub struct InputState {
    mapping: InputMapping,
    key_down: HashMap<KeyCode, bool>,
    key_pressed: HashMap<KeyCode, bool>,
    key_released: HashMap<KeyCode, bool>,
    key_times: HashMap<KeyCode, Instant>,

    mouse_down: HashMap<MouseButton, bool>,
    mouse_pressed: HashMap<MouseButton, bool>,
    mouse_released: HashMap<MouseButton, bool>,
    mouse_pos: [f32; 2],
    mouse_delta: [f32; 2],
    mouse_wheel: f32,

    gamepad_buttons: HashMap<GamepadButton, bool>,
    gamepad_axes: HashMap<GamepadAxis, f32>,

    action_down: HashMap<Action, bool>,
    action_pressed: HashMap<Action, bool>,
    action_released: HashMap<Action, bool>,

    move_axis: [f32; 2],
    look_axis: [f32; 2],
}

impl Default for InputState {
    fn default() -> Self {
        Self::new()
    }
}

impl InputState {
    pub fn new() -> Self {
        Self {
            mapping: InputMapping::default(),
            key_down: HashMap::new(),
            key_pressed: HashMap::new(),
            key_released: HashMap::new(),
            key_times: HashMap::new(),
            mouse_down: HashMap::new(),
            mouse_pressed: HashMap::new(),
            mouse_released: HashMap::new(),
            mouse_pos: [0.0, 0.0],
            mouse_delta: [0.0, 0.0],
            mouse_wheel: 0.0,
            gamepad_buttons: HashMap::new(),
            gamepad_axes: HashMap::new(),
            action_down: HashMap::new(),
            action_pressed: HashMap::new(),
            action_released: HashMap::new(),
            move_axis: [0.0, 0.0],
            look_axis: [0.0, 0.0],
        }
    }

    pub fn with_mapping(mapping: InputMapping) -> Self {
        Self {
            mapping,
            ..Default::default()
        }
    }

    pub fn set_mapping(&mut self, mapping: InputMapping) {
        self.mapping = mapping;
    }

    pub fn mapping(&self) -> &InputMapping {
        &self.mapping
    }

    pub fn update_key(&mut self, key: KeyCode, pressed: bool) {
        let prev = *self.key_down.get(&key).unwrap_or(&false);
        self.key_down.insert(key, pressed);
        if pressed && !prev {
            self.key_pressed.insert(key, true);
            self.key_times.insert(key, Instant::now());
        } else if !pressed && prev {
            self.key_released.insert(key, true);
        }
        if let Some(action) = self.mapping.key_to_action.get(&key).copied() {
            let prev_action = *self.action_down.get(&action).unwrap_or(&false);
            self.action_down.insert(action, pressed);
            if pressed && !prev_action {
                self.action_pressed.insert(action, true);
            } else if !pressed && prev_action {
                self.action_released.insert(action, true);
            }
        }
    }

    pub fn update_mouse_button(&mut self, button: MouseButton, pressed: bool) {
        let prev = *self.mouse_down.get(&button).unwrap_or(&false);
        self.mouse_down.insert(button, pressed);
        if pressed && !prev {
            self.mouse_pressed.insert(button, true);
        } else if !pressed && prev {
            self.mouse_released.insert(button, true);
        }
        if let Some(action) = self.mapping.mouse_to_action.get(&button).copied() {
            let prev_action = *self.action_down.get(&action).unwrap_or(&false);
            self.action_down.insert(action, pressed);
            if pressed && !prev_action {
                self.action_pressed.insert(action, true);
            } else if !pressed && prev_action {
                self.action_released.insert(action, true);
            }
        }
    }

    pub fn update_mouse_position(&mut self, x: f32, y: f32) {
        self.mouse_delta = [x - self.mouse_pos[0], y - self.mouse_pos[1]];
        self.mouse_pos = [x, y];
    }

    pub fn update_mouse_wheel(&mut self, delta: f32) {
        self.mouse_wheel += delta;
    }

    pub fn update_gamepad_button(&mut self, button: GamepadButton, pressed: bool) {
        self.gamepad_buttons.insert(button, pressed);
        if let Some(action) = self.mapping.gamepad_to_action.get(&button).copied() {
            let prev = *self.action_down.get(&action).unwrap_or(&false);
            self.action_down.insert(action, pressed);
            if pressed && !prev {
                self.action_pressed.insert(action, true);
            } else if !pressed && prev {
                self.action_released.insert(action, true);
            }
        }
    }

    pub fn update_gamepad_axis(&mut self, axis: GamepadAxis, value: f32) {
        let dz = self.mapping.gamepad_deadzone;
        let v = if value.abs() < dz { 0.0 } else {
            (value.abs() - dz) / (1.0 - dz) * value.signum()
        };
        self.gamepad_axes.insert(axis, v);
    }

    pub fn end_frame(&mut self) {
        self.key_pressed.clear();
        self.key_released.clear();
        self.mouse_pressed.clear();
        self.mouse_released.clear();
        self.action_pressed.clear();
        self.action_released.clear();
        self.mouse_delta = [0.0, 0.0];
        self.mouse_wheel = 0.0;

        let forward = self.is_action_down(Action::MoveForward) as u8 as f32
            - self.is_action_down(Action::MoveBack) as u8 as f32;
        let right = self.is_action_down(Action::MoveRight) as u8 as f32
            - self.is_action_down(Action::MoveLeft) as u8 as f32;
        let gp_x = *self.gamepad_axes.get(&GamepadAxis::LeftX).unwrap_or(&0.0);
        let gp_y = *self.gamepad_axes.get(&GamepadAxis::LeftY).unwrap_or(&0.0);
        self.move_axis = [
            (right + gp_x).clamp(-1.0, 1.0),
            (forward + gp_y).clamp(-1.0, 1.0),
        ];
        let gp_look_x = *self.gamepad_axes.get(&GamepadAxis::RightX).unwrap_or(&0.0);
        let gp_look_y = *self.gamepad_axes.get(&GamepadAxis::RightY).unwrap_or(&0.0);
        self.look_axis = [
            (self.mouse_delta[0] * self.mapping.sensitivity * 0.01 + gp_look_x * 0.08),
            (-self.mouse_delta[1] * self.mapping.sensitivity * 0.01 - gp_look_y * 0.08),
        ];
    }

    pub fn is_key_down(&self, key: KeyCode) -> bool {
        *self.key_down.get(&key).unwrap_or(&false)
    }

    pub fn is_key_pressed(&self, key: KeyCode) -> bool {
        *self.key_pressed.get(&key).unwrap_or(&false)
    }

    pub fn is_key_released(&self, key: KeyCode) -> bool {
        *self.key_released.get(&key).unwrap_or(&false)
    }

    pub fn key_held_duration(&self, key: KeyCode) -> Option<Duration> {
        if self.is_key_down(key) {
            self.key_times.get(&key).map(|t| t.elapsed())
        } else {
            None
        }
    }

    pub fn is_mouse_down(&self, button: MouseButton) -> bool {
        *self.mouse_down.get(&button).unwrap_or(&false)
    }

    pub fn is_mouse_pressed(&self, button: MouseButton) -> bool {
        *self.mouse_pressed.get(&button).unwrap_or(&false)
    }

    pub fn is_mouse_released(&self, button: MouseButton) -> bool {
        *self.mouse_released.get(&button).unwrap_or(&false)
    }

    pub fn is_action_down(&self, action: Action) -> bool {
        *self.action_down.get(&action).unwrap_or(&false)
    }

    pub fn is_action_pressed(&self, action: Action) -> bool {
        *self.action_pressed.get(&action).unwrap_or(&false)
    }

    pub fn is_action_released(&self, action: Action) -> bool {
        *self.action_released.get(&action).unwrap_or(&false)
    }

    pub fn mouse_position(&self) -> [f32; 2] {
        self.mouse_pos
    }

    pub fn mouse_delta(&self) -> [f32; 2] {
        self.mouse_delta
    }

    pub fn mouse_wheel(&self) -> f32 {
        self.mouse_wheel
    }

    pub fn gamepad_axis(&self, axis: GamepadAxis) -> f32 {
        *self.gamepad_axes.get(&axis).unwrap_or(&0.0)
    }

    pub fn move_axis(&self) -> [f32; 2] {
        self.move_axis
    }

    pub fn look_axis(&self) -> [f32; 2] {
        self.look_axis
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_pressed_events_fire() {
        let mut input = InputState::new();
        input.update_key(KeyCode::Space, true);
        assert!(input.is_key_down(KeyCode::Space));
        assert!(input.is_key_pressed(KeyCode::Space));
        assert!(!input.is_key_released(KeyCode::Space));
        input.end_frame();
        assert!(input.is_key_down(KeyCode::Space));
        assert!(!input.is_key_pressed(KeyCode::Space));
        input.update_key(KeyCode::Space, false);
        assert!(!input.is_key_down(KeyCode::Space));
        assert!(input.is_key_released(KeyCode::Space));
    }

    #[test]
    fn action_mapping_fires_for_key() {
        let mut input = InputState::new();
        input.update_key(KeyCode::W, true);
        assert!(input.is_action_down(Action::MoveForward));
        assert!(input.is_action_pressed(Action::MoveForward));
        input.end_frame();
        assert!(input.is_action_down(Action::MoveForward));
        assert!(!input.is_action_pressed(Action::MoveForward));
    }

    #[test]
    fn mouse_events_work() {
        let mut input = InputState::new();
        input.update_mouse_position(100.0, 200.0);
        input.update_mouse_position(150.0, 220.0);
        assert_eq!(input.mouse_delta()[0], 50.0);
        assert_eq!(input.mouse_delta()[1], 20.0);
        input.update_mouse_button(MouseButton::Left, true);
        assert!(input.is_action_down(Action::Attack));
        assert!(input.is_action_pressed(Action::Attack));
    }

    #[test]
    fn move_axis_correct() {
        let mut input = InputState::new();
        input.update_key(KeyCode::W, true);
        input.update_key(KeyCode::A, true);
        input.end_frame();
        let m = input.move_axis();
        assert!((m[0] - (-1.0)).abs() < 1e-6);
        assert!((m[1] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn gamepad_deadzone_applied() {
        let mut input = InputState::new();
        input.update_gamepad_axis(GamepadAxis::LeftX, 0.1);
        input.update_gamepad_axis(GamepadAxis::LeftY, 0.8);
        input.end_frame();
        assert!((input.move_axis()[0]).abs() < 1e-6);
        assert!(input.move_axis()[1] > 0.5);
    }
}
