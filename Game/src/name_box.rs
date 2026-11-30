//! A textbox that takes the place of an army's name where the name is shown, to change it there: on the bar of a selected
//! army, and at the top or in the name row of the army popup. Enter or a click anywhere else keeps what was typed, and Esc,
//! which is for the caller to see to, gives it up.

use macroquad::prelude::*;
use nworld_view::style::{self, Style, Weight};

use crate::army;
use crate::ids::ArmyId;
use crate::text;

/// How long Backspace is held before it starts repeating, and the gap between repeats, in seconds.
const REPEAT_DELAY: f32 = 0.4;
const REPEAT_EVERY: f32 = 0.04;

/// Which of the places the name is shown in the box is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The bar of a selected army.
    Bar,
    /// The top of the army popup.
    Title,
    /// The name row of the army popup.
    Row,
}

/// How the player was done with the box.
#[derive(Debug, PartialEq)]
pub enum Done {
    /// This was typed, and is to be the name.
    Save(String),
    /// Nothing is to change: what was there can't be a name, and the player clicked elsewhere.
    GiveUp,
}

pub struct NameBox {
    pub army: ArmyId,
    pub place: Place,
    text: String,
    /// Whether all of the name is picked out, so that typing takes its place, as it is to begin with.
    all: bool,
    /// Set when the box has just come up, so the click that did it isn't also a click elsewhere.
    fresh: bool,
    backspace_held: f32,
    /// Why what was typed couldn't be the name.
    error: Option<String>,
}

impl NameBox {
    /// A box for the army called `name`, in `place`.
    pub fn new(army: ArmyId, place: Place, name: &str) -> Self {
        // Keys pressed before the box was there are not part of what is typed.
        while get_char_pressed().is_some() {}
        Self::holding(army, place, name)
    }

    fn holding(army: ArmyId, place: Place, name: &str) -> Self {
        Self { army, place, text: name.to_owned(), all: true, fresh: true, backspace_held: 0.0, error: None }
    }

    /// Shows why what was typed couldn't be used.
    pub fn fail(&mut self, message: String) {
        self.error = Some(message);
    }

    fn type_char(&mut self, c: char) {
        if !text::is_text_char(c) {
            return;
        }
        if std::mem::take(&mut self.all) {
            self.text.clear();
        }
        if self.text.chars().count() < army::MAX_NAME_CHARS {
            self.text.push(c);
        }
        self.error = None;
    }

    fn delete(&mut self) {
        if std::mem::take(&mut self.all) {
            self.text.clear();
        } else {
            self.text.pop();
        }
        self.error = None;
    }

    /// What a click away from the box leaves: the name typed, if it can be one.
    fn left(&self) -> Done {
        match army::clean_name(&self.text) {
            Ok(_) => Done::Save(self.text.clone()),
            Err(_) => Done::GiveUp,
        }
    }

    /// Takes the keyboard and mouse for this frame and draws the box in `rect`, with the name in letters of `size`. Returns
    /// how the player was done with it, if they were.
    pub fn show(&mut self, style: &Style, rect: Rect, size: u16) -> Option<Done> {
        while let Some(c) = get_char_pressed() {
            self.type_char(c);
        }
        if is_key_down(KeyCode::Backspace) {
            let before = self.backspace_held;
            self.backspace_held += get_frame_time();
            let presses = |held: f32| if held < REPEAT_DELAY { 0 } else { 1 + ((held - REPEAT_DELAY) / REPEAT_EVERY) as u32 };
            let deletes = if before == 0.0 { 1 } else { presses(self.backspace_held) - presses(before) };
            for _ in 0..deletes {
                self.delete();
            }
        } else {
            self.backspace_held = 0.0;
        }

        let mouse = Vec2::from(mouse_position());
        let clicked = is_mouse_button_pressed(MouseButton::Left) && !std::mem::take(&mut self.fresh);
        // A click in the box lets go of the whole name, to add to it.
        if clicked && rect.contains(mouse) {
            self.all = false;
        }

        style::rounded_rect(rect, 6.0, style::FIELD);
        style::rounded_rect_lines(rect, 6.0, 1.5, style::ACCENT);
        // The end of the text is what shows if it is wider than the box.
        let mut shown = self.text.as_str();
        while !shown.is_empty() && style.measure(shown, size, Weight::Semibold).width > rect.w - 18.0 {
            let first = shown.chars().next().map_or(0, char::len_utf8);
            shown = &shown[first..];
        }
        let x = rect.x + 8.0;
        let width = style.measure(shown, size, Weight::Semibold).width;
        if self.all && !shown.is_empty() {
            draw_rectangle(x - 1.0, rect.center().y - size as f32 * 0.65, width + 2.0, size as f32 * 1.3, style::ACCENT_SOFT);
        }
        style.text_mid(shown, x, rect.center().y, size, Weight::Semibold, style::TEXT);
        // A blinking caret after the text.
        if !self.all && get_time() % 1.0 < 0.55 {
            draw_line(x + width + 1.5, rect.center().y - size as f32 * 0.55, x + width + 1.5, rect.center().y + size as f32 * 0.55, 1.5, style::TEXT);
        }
        if let Some(error) = &self.error {
            let wide = style.measure(error, 12, Weight::Regular).width + 16.0;
            let note = Rect::new(rect.x, rect.bottom() + 4.0, wide, 22.0);
            style::card(note, 6.0, style::SURFACE);
            style.text_mid(error, note.x + 8.0, note.center().y, 12, Weight::Regular, style::ERROR);
        }

        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
            // What can't be a name is left for the caller to say why.
            Some(Done::Save(self.text.clone()))
        } else if clicked && !rect.contains(mouse) {
            Some(self.left())
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_takes_the_place_of_the_name_and_then_adds_to_it() {
        let mut typed = NameBox::holding(ArmyId::new(), Place::Bar, "Army 1a2b");
        "Host!".chars().for_each(|c| typed.type_char(c));
        assert_eq!(typed.text, "Host", "and what a name can't have is left out");
        typed.delete();
        assert_eq!(typed.text, "Hos");
        (0..100).for_each(|_| typed.type_char('a'));
        assert_eq!(typed.text.chars().count(), army::MAX_NAME_CHARS);

        // Backspace on the whole name clears it.
        let mut cleared = NameBox::holding(ArmyId::new(), Place::Bar, "Army 1a2b");
        cleared.delete();
        assert_eq!((cleared.text.as_str(), cleared.left()), ("", Done::GiveUp), "no name is nothing to keep");
        cleared.type_char('x');
        assert_eq!(cleared.left(), Done::Save("x".to_owned()));
    }
}
