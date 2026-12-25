//! Keyboard shortcuts with the Ctrl key.

use bevy::{
    ecs::system::SystemParam,
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    },
    prelude::*,
};

use crate::closing::Question;

/// A key pressed while Ctrl is down.
pub struct Shortcut {
    /// Always in lower case. It is what the key types, wherever that is on the keyboard.
    pub letter: String,
    pub shift: bool,
    /// Whether this only comes from holding the key down.
    pub repeat: bool,
}

#[derive(SystemParam)]
pub struct Shortcuts<'w, 's> {
    modifiers: Res<'w, ButtonInput<KeyCode>>,
    keys: MessageReader<'w, 's, KeyboardInput>,
    questions: Query<'w, 's, (), With<Question>>,
}

impl Shortcuts<'_, '_> {
    /// The shortcuts used since the last time. There are none while a question waits for its
    /// answer.
    pub fn read(&mut self) -> impl Iterator<Item = Shortcut> {
        let is_down = |keys| self.modifiers.any_pressed(keys);
        let control = is_down([KeyCode::ControlLeft, KeyCode::ControlRight]);
        let shift = is_down([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        let works = control && self.questions.is_empty();
        self.keys.read().filter_map(move |key| {
            let Key::Character(letter) = &key.logical_key else {
                return None;
            };
            (works && key.state == ButtonState::Pressed).then(|| Shortcut {
                letter: letter.to_lowercase(),
                shift,
                repeat: key.repeat,
            })
        })
    }
}
