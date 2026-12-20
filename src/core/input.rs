//! Input state, virtual axes and named actions.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::math::Vec2;

/// Keyboard key identifier, named after Unity's `KeyCode` variants.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeyCode {
    /// Letter key `A`.
    A,
    /// Letter key `B`.
    B,
    /// Letter key `C`.
    C,
    /// Letter key `D`.
    D,
    /// Letter key `E`.
    E,
    /// Letter key `F`.
    F,
    /// Letter key `G`.
    G,
    /// Letter key `H`.
    H,
    /// Letter key `I`.
    I,
    /// Letter key `J`.
    J,
    /// Letter key `K`.
    K,
    /// Letter key `L`.
    L,
    /// Letter key `M`.
    M,
    /// Letter key `N`.
    N,
    /// Letter key `O`.
    O,
    /// Letter key `P`.
    P,
    /// Letter key `Q`.
    Q,
    /// Letter key `R`.
    R,
    /// Letter key `S`.
    S,
    /// Letter key `T`.
    T,
    /// Letter key `U`.
    U,
    /// Letter key `V`.
    V,
    /// Letter key `W`.
    W,
    /// Letter key `X`.
    X,
    /// Letter key `Y`.
    Y,
    /// Letter key `Z`.
    Z,
    /// Digit key `0`.
    Digit0,
    /// Digit key `1`.
    Digit1,
    /// Digit key `2`.
    Digit2,
    /// Digit key `3`.
    Digit3,
    /// Digit key `4`.
    Digit4,
    /// Digit key `5`.
    Digit5,
    /// Digit key `6`.
    Digit6,
    /// Digit key `7`.
    Digit7,
    /// Digit key `8`.
    Digit8,
    /// Digit key `9`.
    Digit9,
    /// Space bar key.
    Space,
    /// Escape key.
    Escape,
    /// Enter (Return) key.
    Enter,
    /// Tab key.
    Tab,
    /// Backspace key.
    Backspace,
    /// Delete key.
    Delete,
    /// Insert key.
    Insert,
    /// Home key.
    Home,
    /// End key.
    End,
    /// Page Up key.
    PageUp,
    /// Page Down key.
    PageDown,
    /// Up arrow key.
    UpArrow,
    /// Down arrow key.
    DownArrow,
    /// Left arrow key.
    LeftArrow,
    /// Right arrow key.
    RightArrow,
    /// Left Shift key.
    LeftShift,
    /// Right Shift key.
    RightShift,
    /// Left Control key.
    LeftControl,
    /// Right Control key.
    RightControl,
    /// Left Alt key.
    LeftAlt,
    /// Right Alt key.
    RightAlt,
    /// Function key `F1`.
    F1,
    /// Function key `F2`.
    F2,
    /// Function key `F3`.
    F3,
    /// Function key `F4`.
    F4,
    /// Function key `F5`.
    F5,
    /// Function key `F6`.
    F6,
    /// Function key `F7`.
    F7,
    /// Function key `F8`.
    F8,
    /// Function key `F9`.
    F9,
    /// Function key `F10`.
    F10,
    /// Function key `F11`.
    F11,
    /// Function key `F12`.
    F12,
}

impl KeyCode {
    /// Parses a key name case-insensitively (for example `"Space"`, `"A"`, `"LeftShift"`).
    pub fn from_name(name: &str) -> Option<KeyCode> {
        let n = name.trim().to_ascii_lowercase();
        let letter = |c: char| match c {
            'a' => Some(KeyCode::A),
            'b' => Some(KeyCode::B),
            'c' => Some(KeyCode::C),
            'd' => Some(KeyCode::D),
            'e' => Some(KeyCode::E),
            'f' => Some(KeyCode::F),
            'g' => Some(KeyCode::G),
            'h' => Some(KeyCode::H),
            'i' => Some(KeyCode::I),
            'j' => Some(KeyCode::J),
            'k' => Some(KeyCode::K),
            'l' => Some(KeyCode::L),
            'm' => Some(KeyCode::M),
            'n' => Some(KeyCode::N),
            'o' => Some(KeyCode::O),
            'p' => Some(KeyCode::P),
            'q' => Some(KeyCode::Q),
            'r' => Some(KeyCode::R),
            's' => Some(KeyCode::S),
            't' => Some(KeyCode::T),
            'u' => Some(KeyCode::U),
            'v' => Some(KeyCode::V),
            'w' => Some(KeyCode::W),
            'x' => Some(KeyCode::X),
            'y' => Some(KeyCode::Y),
            'z' => Some(KeyCode::Z),
            _ => None,
        };
        if n.chars().count() == 1 {
            return letter(n.chars().next().unwrap());
        }
        let digit = |c: char| match c {
            '0' => Some(KeyCode::Digit0),
            '1' => Some(KeyCode::Digit1),
            '2' => Some(KeyCode::Digit2),
            '3' => Some(KeyCode::Digit3),
            '4' => Some(KeyCode::Digit4),
            '5' => Some(KeyCode::Digit5),
            '6' => Some(KeyCode::Digit6),
            '7' => Some(KeyCode::Digit7),
            '8' => Some(KeyCode::Digit8),
            '9' => Some(KeyCode::Digit9),
            _ => None,
        };
        if n == "space" {
            return Some(KeyCode::Space);
        }
        if n == "escape" || n == "esc" {
            return Some(KeyCode::Escape);
        }
        if n == "enter" || n == "return" {
            return Some(KeyCode::Enter);
        }
        if n == "tab" {
            return Some(KeyCode::Tab);
        }
        if n == "backspace" {
            return Some(KeyCode::Backspace);
        }
        if n == "delete" {
            return Some(KeyCode::Delete);
        }
        if n == "insert" {
            return Some(KeyCode::Insert);
        }
        if n == "home" {
            return Some(KeyCode::Home);
        }
        if n == "end" {
            return Some(KeyCode::End);
        }
        if n == "pageup" {
            return Some(KeyCode::PageUp);
        }
        if n == "pagedown" {
            return Some(KeyCode::PageDown);
        }
        if n == "up" || n == "uparrow" {
            return Some(KeyCode::UpArrow);
        }
        if n == "down" || n == "downarrow" {
            return Some(KeyCode::DownArrow);
        }
        if n == "left" || n == "leftarrow" {
            return Some(KeyCode::LeftArrow);
        }
        if n == "right" || n == "rightarrow" {
            return Some(KeyCode::RightArrow);
        }
        if n == "leftshift" || n == "shift" {
            return Some(KeyCode::LeftShift);
        }
        if n == "rightshift" {
            return Some(KeyCode::RightShift);
        }
        if n == "leftcontrol" || n == "control" || n == "ctrl" {
            return Some(KeyCode::LeftControl);
        }
        if n == "rightcontrol" {
            return Some(KeyCode::RightControl);
        }
        if n == "leftalt" || n == "alt" {
            return Some(KeyCode::LeftAlt);
        }
        if n == "rightalt" {
            return Some(KeyCode::RightAlt);
        }
        if let Some(rest) = n.strip_prefix('f') {
            if let Ok(k) = rest.parse::<u32>() {
                return match k {
                    1 => Some(KeyCode::F1),
                    2 => Some(KeyCode::F2),
                    3 => Some(KeyCode::F3),
                    4 => Some(KeyCode::F4),
                    5 => Some(KeyCode::F5),
                    6 => Some(KeyCode::F6),
                    7 => Some(KeyCode::F7),
                    8 => Some(KeyCode::F8),
                    9 => Some(KeyCode::F9),
                    10 => Some(KeyCode::F10),
                    11 => Some(KeyCode::F11),
                    12 => Some(KeyCode::F12),
                    _ => None,
                };
            }
        }
        if let Some(rest) = n.strip_prefix("digit") {
            if rest.chars().count() == 1 {
                return digit(rest.chars().next().unwrap());
            }
        }
        None
    }
}

/// Mouse button identifier.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MouseButton {
    /// Left mouse button.
    Left,
    /// Right mouse button.
    Right,
    /// Middle (wheel) mouse button.
    Middle,
}

/// Lifecycle phase of a [`Touch`] for the current frame.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TouchPhase {
    /// The touch started on this frame.
    Began,
    /// The touch moved since the previous frame.
    Moved,
    /// The touch is still held but did not move this frame.
    Stationary,
    /// The touch ended normally on this frame.
    Ended,
    /// The touch was canceled by the system on this frame.
    Canceled,
}

/// A single touch point tracked by [`Input`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Touch {
    /// Stable identifier for the finger during one touch sequence.
    pub finger_id: u64,
    /// Current touch position in screen coordinates.
    pub position: Vec2,
    /// Movement since the previous position of this touch.
    pub delta_position: Vec2,
    /// Lifecycle phase for the current frame.
    pub phase: TouchPhase,
}

/// A named action bound to keys, mouse buttons and/or an axis.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ActionBinding {
    /// Keyboard keys that activate or hold the binding.
    pub keys: Vec<KeyCode>,
    /// Mouse buttons that activate or hold the binding.
    pub mouse_buttons: Vec<MouseButton>,
    /// Optional `(axis_name, scale)` pair that adds an axis value to the binding.
    pub axis: Option<(String, f32)>,
    /// Minimum absolute axis value needed before the axis contributes; `0.0` means no dead zone.
    pub dead_zone: f32,
}

impl ActionBinding {
    /// Creates a binding activated by one keyboard key.
    pub fn key(key: KeyCode) -> Self {
        Self {
            keys: vec![key],
            ..Self::default()
        }
    }
    /// Creates a binding activated by any of the given keyboard keys.
    pub fn keys(keys: &[KeyCode]) -> Self {
        Self {
            keys: keys.to_vec(),
            ..Self::default()
        }
    }
    /// Creates a binding activated by one mouse button.
    pub fn mouse(button: MouseButton) -> Self {
        Self {
            mouse_buttons: vec![button],
            ..Self::default()
        }
    }
    /// Creates a binding driven by virtual axis `name` with the given `scale` and a `0.2` dead
    /// zone.
    pub fn axis(name: &str, scale: f32) -> Self {
        Self {
            axis: Some((name.to_string(), scale)),
            dead_zone: 0.2,
            ..Self::default()
        }
    }
}

/// Frame-by-frame keyboard, mouse, touch, axis and action state.
///
/// One-frame flags are cleared by [`Input::end_frame`], which the engine calls at the end of
/// each tick. Axis overrides set with [`Input::set_axis`] persist across frames until replaced or
/// cleared by [`Input::reset`].
#[derive(Clone, Debug, Default)]
pub struct Input {
    keys_down: HashSet<KeyCode>,
    keys_pressed: HashSet<KeyCode>,
    keys_released: HashSet<KeyCode>,
    mouse_position: Vec2,
    mouse_prev_frame_position: Vec2,
    mouse_delta: Vec2,
    mouse_scroll: Vec2,
    mouse_down: HashSet<MouseButton>,
    mouse_pressed: HashSet<MouseButton>,
    mouse_released: HashSet<MouseButton>,
    touches: Vec<Touch>,
    axis_overrides: HashMap<String, f32>,
    prev_axis_overrides: HashMap<String, f32>,
    axis_key_bindings: HashMap<String, (Vec<KeyCode>, Vec<KeyCode>)>,
    action_bindings: HashMap<String, Vec<ActionBinding>>,
}

impl Input {
    /// Creates input state with the default `Horizontal` and `Vertical` bindings, plus empty
    /// `Mouse X` and `Mouse Y` axes.
    pub fn new() -> Self {
        let mut input = Self::default();
        input.bind_axis_keys(
            "Horizontal",
            &[KeyCode::A, KeyCode::LeftArrow],
            &[KeyCode::D, KeyCode::RightArrow],
        );
        input.bind_axis_keys(
            "Vertical",
            &[KeyCode::S, KeyCode::DownArrow],
            &[KeyCode::W, KeyCode::UpArrow],
        );
        input.bind_axis_keys("Mouse X", &[], &[]);
        input.bind_axis_keys("Mouse Y", &[], &[]);
        input
    }

    // ----- Keyboard -------------------------------------------------------
    /// Records a key press. The key stays held until released, and key-down is reported only on
    /// the first press.
    pub fn press_key(&mut self, key: KeyCode) {
        if self.keys_down.insert(key) {
            self.keys_pressed.insert(key);
        }
        self.keys_released.remove(&key);
    }

    /// Records a key release. Key-up is reported only if the key was held.
    pub fn release_key(&mut self, key: KeyCode) {
        if self.keys_down.remove(&key) {
            self.keys_released.insert(key);
        }
        self.keys_pressed.remove(&key);
    }

    /// Returns `true` while `key` is held down.
    pub fn get_key(&self, key: KeyCode) -> bool {
        self.keys_down.contains(&key)
    }

    /// Returns `true` if `key` was pressed on this frame.
    pub fn get_key_down(&self, key: KeyCode) -> bool {
        self.keys_pressed.contains(&key)
    }

    /// Returns `true` if `key` was released on this frame.
    pub fn get_key_up(&self, key: KeyCode) -> bool {
        self.keys_released.contains(&key)
    }

    /// Returns `true` if at least one key is held down.
    pub fn any_key(&self) -> bool {
        !self.keys_down.is_empty()
    }

    /// Returns every held key, sorted by key code.
    pub fn keys_down(&self) -> Vec<KeyCode> {
        let mut v: Vec<KeyCode> = self.keys_down.iter().copied().collect();
        v.sort_by_key(|k| *k as usize);
        v
    }

    // ----- Mouse ----------------------------------------------------------
    /// Sets the mouse position and updates [`Input::mouse_delta`] relative to the previous
    /// frame's final position.
    pub fn set_mouse_position(&mut self, position: Vec2) {
        self.mouse_position = position;
        // Delta is measured from where the pointer ended the previous frame.
        self.mouse_delta = position - self.mouse_prev_frame_position;
    }

    /// Returns the latest mouse position set with [`Input::set_mouse_position`].
    pub fn mouse_position(&self) -> Vec2 {
        self.mouse_position
    }

    /// Returns mouse movement since the previous frame's final position.
    pub fn mouse_delta(&self) -> Vec2 {
        self.mouse_delta
    }

    /// Returns scroll wheel movement accumulated for this frame.
    pub fn mouse_scroll(&self) -> Vec2 {
        self.mouse_scroll
    }

    /// Adds `delta` to this frame's scroll wheel movement.
    pub fn add_mouse_scroll(&mut self, delta: Vec2) {
        self.mouse_scroll += delta;
    }

    /// Records a mouse button press. Button-down is reported only on the first press.
    pub fn mouse_press(&mut self, button: MouseButton) {
        if self.mouse_down.insert(button) {
            self.mouse_pressed.insert(button);
        }
        self.mouse_released.remove(&button);
    }

    /// Records a mouse button release. Button-up is reported only if the button was held.
    pub fn mouse_release(&mut self, button: MouseButton) {
        if self.mouse_down.remove(&button) {
            self.mouse_released.insert(button);
        }
        self.mouse_pressed.remove(&button);
    }

    /// Returns `true` while `button` is held down.
    pub fn get_mouse_button(&self, button: MouseButton) -> bool {
        self.mouse_down.contains(&button)
    }

    /// Returns `true` if `button` was pressed on this frame.
    pub fn get_mouse_button_down(&self, button: MouseButton) -> bool {
        self.mouse_pressed.contains(&button)
    }

    /// Returns `true` if `button` was released on this frame.
    pub fn get_mouse_button_up(&self, button: MouseButton) -> bool {
        self.mouse_released.contains(&button)
    }

    // ----- Touch ----------------------------------------------------------
    /// Begins a touch for `finger_id` at `position`, replacing any existing touch with the same
    /// id.
    pub fn touch_begin(&mut self, finger_id: u64, position: Vec2) {
        self.touches.retain(|t| t.finger_id != finger_id);
        self.touches.push(Touch {
            finger_id,
            position,
            delta_position: Vec2::ZERO,
            phase: TouchPhase::Began,
        });
    }

    /// Moves the active touch for `finger_id` to `position` and updates its delta and phase.
    /// If the finger is not tracked yet, this starts a new touch at `position`.
    pub fn touch_move(&mut self, finger_id: u64, position: Vec2) {
        if let Some(t) = self.touches.iter_mut().find(|t| t.finger_id == finger_id) {
            t.delta_position = position - t.position;
            t.position = position;
            t.phase = TouchPhase::Moved;
        } else {
            self.touch_begin(finger_id, position);
        }
    }

    /// Marks the touch for `finger_id` as ended, or canceled when `canceled` is `true`, and clears
    /// its delta. The entry stays visible until the next [`Input::end_frame`].
    pub fn touch_end(&mut self, finger_id: u64, canceled: bool) {
        if let Some(t) = self.touches.iter_mut().find(|t| t.finger_id == finger_id) {
            t.phase = if canceled {
                TouchPhase::Canceled
            } else {
                TouchPhase::Ended
            };
            t.delta_position = Vec2::ZERO;
        }
    }

    /// Returns all tracked touches, including touches that ended or were canceled this frame.
    pub fn touches(&self) -> &[Touch] {
        &self.touches
    }

    /// Returns the number of tracked touches.
    pub fn touch_count(&self) -> usize {
        self.touches.len()
    }

    // ----- Axes & actions -------------------------------------------------
    /// Overrides virtual axis `name`, taking precedence over key bindings and the built-in
    /// `Mouse X`/`Mouse Y` axes. The override persists across frames until replaced or cleared by
    /// [`Input::reset`]; a non-finite value reads as `0.0`.
    pub fn set_axis(&mut self, name: &str, value: f32) {
        self.axis_overrides.insert(name.to_string(), value);
    }

    /// Binds virtual axis `name` to negative and positive keys. Holding a key from each group
    /// cancels the axis to zero. An [`Input::set_axis`] override takes precedence; axes with no
    /// binding or override read as `0.0`.
    pub fn bind_axis_keys(&mut self, name: &str, negative: &[KeyCode], positive: &[KeyCode]) {
        self.axis_key_bindings
            .insert(name.to_string(), (negative.to_vec(), positive.to_vec()));
    }

    /// Raw axis value, not clamped to `[-1, 1]`. Precedence is: an [`Input::set_axis`] override
    /// (non-finite overrides read as `0.0`), then the built-in `Mouse X`/`Mouse Y` deltas, then
    /// key bindings. `Horizontal` and `Vertical` default to A/D and S/W plus arrows; unbound axes
    /// read as `0.0`.
    pub fn get_axis_raw(&self, name: &str) -> f32 {
        if let Some(v) = self.axis_overrides.get(name) {
            return if v.is_finite() { *v } else { 0.0 };
        }
        if name == "Mouse X" {
            return self.mouse_delta.x;
        }
        if name == "Mouse Y" {
            return self.mouse_delta.y;
        }
        match self.axis_key_bindings.get(name) {
            Some((neg, pos)) => {
                let n = neg.iter().any(|k| self.keys_down.contains(k));
                let p = pos.iter().any(|k| self.keys_down.contains(k));
                (p as i32 - n as i32) as f32
            }
            None => 0.0,
        }
    }

    /// Returns virtual axis `name` clamped to `[-1, 1]`. An [`Input::set_axis`] override takes
    /// precedence and is clamped too; axes with no binding or override return `0.0`.
    pub fn get_axis(&self, name: &str) -> f32 {
        self.get_axis_raw(name).clamp(-1.0, 1.0)
    }

    /// Adds a binding to the named action. An action can have several bindings, and their values
    /// add up in [`Input::get_action`].
    pub fn bind_action(&mut self, action: &str, binding: ActionBinding) {
        self.action_bindings
            .entry(action.to_string())
            .or_default()
            .push(binding);
    }

    fn action_bindings(&self, action: &str) -> &[ActionBinding] {
        self.action_bindings
            .get(action)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// Returns the sum of all matching bindings, clamped to `[-1, 1]`. A binding adds `1.0` when
    /// any of its keys is held and `1.0` when any of its mouse buttons is held; an axis binding
    /// adds its scaled axis value when the absolute value is at least `dead_zone`.
    pub fn get_action(&self, action: &str) -> f32 {
        let mut sum = 0.0;
        for b in self.action_bindings(action) {
            let mut v = 0.0;
            if b.keys.iter().any(|k| self.keys_down.contains(k)) {
                v += 1.0;
            }
            if b.mouse_buttons.iter().any(|m| self.mouse_down.contains(m)) {
                v += 1.0;
            }
            if let Some((axis, scale)) = &b.axis {
                let a = self.get_axis(axis) * *scale;
                if a.abs() >= b.dead_zone {
                    v += a;
                }
            }
            sum += v;
        }
        sum.clamp(-1.0, 1.0)
    }

    /// Returns `true` if any key or mouse binding of `action` was pressed this frame, or an axis
    /// binding's scaled value is above its threshold (dead zone, at least `0.2`) while the
    /// previous frame's [`Input::set_axis`] override for that axis was not. Axis edges use only
    /// overrides, so a held key-bound axis reports down every frame.
    pub fn get_action_down(&self, action: &str) -> bool {
        for b in self.action_bindings(action) {
            if b.keys.iter().any(|k| self.keys_pressed.contains(k)) {
                return true;
            }
            if b.mouse_buttons
                .iter()
                .any(|m| self.mouse_pressed.contains(m))
            {
                return true;
            }
            if let Some((axis, scale)) = &b.axis {
                let now = self.get_axis(axis) * *scale;
                let prev = self.prev_axis_overrides.get(axis).copied().unwrap_or(0.0) * *scale;
                let threshold = b.dead_zone.max(0.2);
                if now.abs() > threshold && prev.abs() <= threshold {
                    return true;
                }
            }
        }
        false
    }

    /// Returns `true` if any key or mouse binding of `action` was released this frame, or an axis
    /// binding's scaled value is at or below its threshold (dead zone, at least `0.2`) while the
    /// previous frame's [`Input::set_axis`] override for that axis was above it. Axis edges use
    /// only overrides, so a key-bound axis never reports up through this check.
    pub fn get_action_up(&self, action: &str) -> bool {
        for b in self.action_bindings(action) {
            if b.keys.iter().any(|k| self.keys_released.contains(k)) {
                return true;
            }
            if b.mouse_buttons
                .iter()
                .any(|m| self.mouse_released.contains(m))
            {
                return true;
            }
            if let Some((axis, scale)) = &b.axis {
                let now = self.get_axis(axis) * *scale;
                let prev = self.prev_axis_overrides.get(axis).copied().unwrap_or(0.0) * *scale;
                let threshold = b.dead_zone.max(0.2);
                if now.abs() <= threshold && prev.abs() > threshold {
                    return true;
                }
            }
        }
        false
    }

    /// Clears one-frame flags, removes ended touches, and snapshots [`Input::set_axis`] overrides
    /// for action edge checks. Called by `Engine` at the end of each tick.
    pub fn end_frame(&mut self) {
        self.keys_pressed.clear();
        self.keys_released.clear();
        self.mouse_pressed.clear();
        self.mouse_released.clear();
        self.mouse_prev_frame_position = self.mouse_position;
        self.mouse_delta = Vec2::ZERO;
        self.mouse_scroll = Vec2::ZERO;
        self.prev_axis_overrides = self.axis_overrides.clone();
        // A touch that ended this frame is removed after listeners had a chance to read it.
        self.touches
            .retain(|t| t.phase != TouchPhase::Ended && t.phase != TouchPhase::Canceled);
        for t in &mut self.touches {
            if t.phase == TouchPhase::Began || t.phase == TouchPhase::Moved {
                t.phase = TouchPhase::Stationary;
                t.delta_position = Vec2::ZERO;
            }
        }
    }

    /// Releases all keys and mouse buttons, clears one-frame flags, touches, and all axis
    /// overrides (including the previous-frame snapshot used by action edge checks).
    pub fn reset(&mut self) {
        self.keys_down.clear();
        self.keys_pressed.clear();
        self.keys_released.clear();
        self.mouse_down.clear();
        self.mouse_pressed.clear();
        self.mouse_released.clear();
        self.mouse_delta = Vec2::ZERO;
        self.mouse_scroll = Vec2::ZERO;
        self.touches.clear();
        self.axis_overrides.clear();
        self.prev_axis_overrides.clear();
    }
}
