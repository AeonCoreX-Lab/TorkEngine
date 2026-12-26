//! Abstract input state. The host (engine/editor shell) feeds raw mouse
//! and keyboard state each frame; this crate derives click/release/press
//! edges. No platform windowing code lives here.

use crate::geometry::Vec2;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

impl MouseButton {
    fn index(self) -> usize {
        match self {
            MouseButton::Left => 0,
            MouseButton::Right => 1,
            MouseButton::Middle => 2,
        }
    }
}

/// Abstract keys the debug UI cares about. Hosts map platform keycodes
/// onto these; `Char` covers printable keys for shortcuts/search boxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Escape,
    Tab,
    Enter,
    Space,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Ctrl,
    Shift,
    Alt,
    Super,
    Char(char),
}

#[derive(Clone, Debug)]
pub struct InputState {
    pub mouse_pos: Vec2,
    pub mouse_delta: Vec2,
    mouse_down: [bool; 3],
    mouse_clicked: [bool; 3],
    mouse_released: [bool; 3],
    /// Accumulated wheel delta this frame (positive = scroll up).
    pub wheel_delta: f32,
    keys_down: HashSet<Key>,
    keys_pressed: HashSet<Key>,
    keys_released: HashSet<Key>,
    /// Text typed this frame (for future text fields / filter boxes).
    pub text_input: String,
    pub display_size: Vec2,
    pub delta_time: f32,
}

impl Default for InputState {
    fn default() -> Self {
        InputState {
            mouse_pos: Vec2::new(-1.0, -1.0),
            mouse_delta: Vec2::ZERO,
            mouse_down: [false; 3],
            mouse_clicked: [false; 3],
            mouse_released: [false; 3],
            wheel_delta: 0.0,
            keys_down: HashSet::new(),
            keys_pressed: HashSet::new(),
            keys_released: HashSet::new(),
            text_input: String::new(),
            display_size: Vec2::new(1280.0, 720.0),
            delta_time: 1.0 / 60.0,
        }
    }
}

impl InputState {
    pub fn new(display_size: Vec2) -> Self {
        InputState { display_size, ..Default::default() }
    }

    /// Feed the current mouse position and button states. Edges
    /// (clicked/released) are derived against the previous call, so call
    /// this once per frame before building UI.
    pub fn set_mouse(&mut self, pos: Vec2, left: bool, right: bool, middle: bool) {
        self.mouse_delta = if self.mouse_pos.x < 0.0 {
            Vec2::ZERO
        } else {
            pos - self.mouse_pos
        };
        self.mouse_pos = pos;
        for (i, down) in [left, right, middle].into_iter().enumerate() {
            self.mouse_clicked[i] = down && !self.mouse_down[i];
            self.mouse_released[i] = !down && self.mouse_down[i];
            self.mouse_down[i] = down;
        }
    }

    pub fn add_wheel(&mut self, delta: f32) {
        self.wheel_delta += delta;
    }

    pub fn set_key(&mut self, key: Key, down: bool) {
        if down {
            if self.keys_down.insert(key) {
                self.keys_pressed.insert(key);
            }
        } else if self.keys_down.remove(&key) {
            self.keys_released.insert(key);
        }
    }

    pub fn push_text(&mut self, text: &str) {
        self.text_input.push_str(text);
    }

    pub fn mouse_down(&self, button: MouseButton) -> bool {
        self.mouse_down[button.index()]
    }
    pub fn mouse_clicked(&self, button: MouseButton) -> bool {
        self.mouse_clicked[button.index()]
    }
    pub fn mouse_released(&self, button: MouseButton) -> bool {
        self.mouse_released[button.index()]
    }
    pub fn key_down(&self, key: Key) -> bool {
        self.keys_down.contains(&key)
    }
    pub fn key_pressed(&self, key: Key) -> bool {
        self.keys_pressed.contains(&key)
    }
    pub fn key_released(&self, key: Key) -> bool {
        self.keys_released.contains(&key)
    }
    pub fn ctrl(&self) -> bool {
        self.key_down(Key::Ctrl)
    }
    pub fn shift(&self) -> bool {
        self.key_down(Key::Shift)
    }
    pub fn alt(&self) -> bool {
        self.key_down(Key::Alt)
    }

    /// Clear per-frame transients after the UI has been built. Held
    /// buttons/keys stay down. Call once at end of frame.
    pub fn end_frame(&mut self) {
        self.mouse_clicked = [false; 3];
        self.mouse_released = [false; 3];
        self.mouse_delta = Vec2::ZERO;
        self.wheel_delta = 0.0;
        self.keys_pressed.clear();
        self.keys_released.clear();
        self.text_input.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_edges_and_delta() {
        let mut input = InputState::default();
        input.set_mouse(Vec2::new(10.0, 10.0), false, false, false);
        assert!(!input.mouse_clicked(MouseButton::Left));
        input.set_mouse(Vec2::new(14.0, 12.0), true, false, false);
        assert!(input.mouse_clicked(MouseButton::Left));
        assert!(input.mouse_down(MouseButton::Left));
        assert_eq!(input.mouse_delta, Vec2::new(4.0, 2.0));
        input.end_frame();
        input.set_mouse(Vec2::new(14.0, 12.0), true, false, false);
        assert!(!input.mouse_clicked(MouseButton::Left), "held is not a new click");
        input.set_mouse(Vec2::new(14.0, 12.0), false, false, false);
        assert!(input.mouse_released(MouseButton::Left));
    }

    #[test]
    fn key_edges_and_transient_clear() {
        let mut input = InputState::default();
        input.set_key(Key::Ctrl, true);
        input.set_key(Key::Char('s'), true);
        assert!(input.ctrl());
        assert!(input.key_pressed(Key::Char('s')));
        input.end_frame();
        assert!(input.key_down(Key::Char('s')), "still held");
        assert!(!input.key_pressed(Key::Char('s')), "press edge cleared");
        input.set_key(Key::Char('s'), false);
        assert!(input.key_released(Key::Char('s')));
    }
}
