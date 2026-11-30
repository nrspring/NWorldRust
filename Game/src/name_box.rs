//! How everything that can be renamed is renamed: a textbox takes the place of the name where the name is shown, and it is
//! changed there. That is on the bar of what is selected, at the top or in the name row of a popup, in the countries menu, and,
//! for rivers, lakes and places, on the map. Enter or a click anywhere else keeps what was typed, and Esc, which is for the
//! caller to see to, gives it up.
//!
//! (What is being made, such as a new country or city, is named in a popup that asks for it. So is a region, which is given
//! an owner there too.)

use macroquad::prelude::*;
use nworld_view::style::{self, Style, Weight};

use crate::day::DaySave;
use crate::ids::{ArmyId, CountryId, FortId, MilitiaId, PersonId, ShipId};
use crate::{army, country, fort, militia, person, place, region_name, ship, text};

/// How long Backspace is held before it starts repeating, and the gap between repeats, in seconds.
const REPEAT_DELAY: f32 = 0.4;
const REPEAT_EVERY: f32 = 0.04;

/// What is being renamed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Subject {
    Army(ArmyId),
    Militia(MilitiaId),
    Ship(ShipId),
    Fort(FortId),
    Person(PersonId),
    Country(CountryId),
    /// The river with this number.
    River(u32),
    /// The lake with this number.
    Lake(u32),
    /// The place with this number.
    Place(u32),
    /// A place that isn't there yet, to go at this point of the map (world x and z) once it has a name.
    NewPlace(Vec2),
}

impl Subject {
    /// The most characters its name can have.
    fn max_chars(self) -> usize {
        match self {
            Self::Army(_) => army::MAX_NAME_CHARS,
            Self::Militia(_) => militia::MAX_NAME_CHARS,
            Self::Ship(_) => ship::MAX_NAME_CHARS,
            Self::Fort(_) => fort::MAX_NAME_CHARS,
            Self::Person(_) => person::MAX_NAME_CHARS,
            Self::Country(_) => country::MAX_NAME_CHARS,
            Self::River(_) | Self::Lake(_) => region_name::MAX_NAME_CHARS,
            Self::Place(_) | Self::NewPlace(_) => place::MAX_NAME_CHARS,
        }
    }

    /// What was typed, tidied up, if it can be its name. Blank can be for a river or a lake, which then has no name, and for
    /// a place, which is then removed.
    fn clean(self, typed: &str) -> Result<String, String> {
        match self {
            Self::Army(_) => army::clean_name(typed),
            Self::Militia(_) => militia::clean_name(typed),
            Self::Ship(_) => ship::clean_name(typed),
            Self::Fort(_) => fort::clean_name(typed),
            Self::Person(_) => person::clean_name(typed),
            Self::Country(_) => country::clean_name(typed),
            Self::River(_) | Self::Lake(_) => region_name::clean_name(typed),
            Self::Place(_) => place::clean_name(typed),
            Self::NewPlace(_) => text::clean(typed, place::MAX_NAME_CHARS, "a name for the place"),
        }
    }

    /// What the box says while it is empty.
    fn hint(self) -> &'static str {
        match self {
            Self::River(_) | Self::Lake(_) => "Blank for no name",
            Self::Place(_) => "Blank to remove it",
            Self::NewPlace(_) => "Name this place",
            _ => "Type a name",
        }
    }

    /// The name it has in `day`, which is nothing if it has none, or `None` if it is not there to be renamed.
    pub fn name(self, day: &DaySave) -> Option<String> {
        match self {
            Self::Army(id) => (!day.army_units(id).is_empty()).then(|| day.army_name(id)),
            Self::Militia(id) => day.militia(id).map(|m| m.title().to_owned()),
            Self::Ship(id) => day.ship(id).map(|s| s.title().to_owned()),
            Self::Fort(id) => day.fort(id).map(|f| f.name.clone()),
            Self::Person(id) => day.person(id).map(|p| p.name.clone()),
            Self::Country(id) => day.country(id).map(|c| c.name.clone()),
            Self::River(id) => Some(day.river_name(id).unwrap_or_default().to_owned()),
            Self::Lake(id) => Some(day.lake_name(id).unwrap_or_default().to_owned()),
            Self::Place(id) => day.place(id).map(|p| p.name.clone()),
            Self::NewPlace(_) => Some(String::new()),
        }
    }

    /// Gives it the name `typed` in `day`. An error says why it can't be done.
    pub fn rename(self, day: &mut DaySave, typed: &str) -> Result<(), String> {
        match self {
            Self::Army(id) => day.rename_army(id, typed),
            Self::Militia(id) => day.rename_militia(id, typed),
            Self::Ship(id) => day.rename_ship(id, typed),
            Self::Fort(id) => day.rename_fort(id, typed),
            Self::Person(id) => {
                // Their title stays as it is.
                let person = day.person(id).ok_or("There is no such person.")?;
                let title = person.title.clone();
                let kind = day.title_type(person.title_type).map(|t| t.name.clone()).ok_or("They have no kind of title.")?;
                day.edit_person(id, typed, &title, &kind)
            }
            Self::Country(id) => day.rename_country(id, typed),
            Self::River(id) => day.set_river_name(id, typed),
            Self::Lake(id) => day.set_lake_name(id, typed),
            Self::Place(id) => day.set_place_name(id, typed),
            Self::NewPlace(at) => day.add_place(at, typed).map(|_| ()),
        }
    }
}

/// Where the name that the box is over is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At {
    /// The bar of what is selected.
    Bar,
    /// The top of a popup.
    Title,
    /// A row of a popup, or of a list.
    Row,
    /// On the map, at this point (world x and z).
    Map(Vec2),
}

/// Draws `name` at the top of a popup, beside its badge, with its left edge at `x`, on a card whose padding ends at `top` and
/// `right`, so that it can be clicked to change it. Returns where the textbox for it goes, and whether the mouse is on it.
pub fn popup_title(style: &Style, name: &str, x: f32, top: f32, right: f32, mouse: Vec2) -> (Rect, bool) {
    let mut shown = name.to_owned();
    while shown.chars().count() > 4 && style.measure(&shown, 20, Weight::Semibold).width > right - x {
        shown.pop();
        shown.pop();
        shown.push('…');
    }
    let title = Rect::new(x - 6.0, top - 2.0, style.measure(&shown, 20, Weight::Semibold).width + 12.0, 26.0);
    let over = title.contains(mouse);
    if over {
        style::rounded_rect(title, 6.0, style::HOVER);
    }
    style.text(&shown, x, top + 17.0, 20, Weight::Semibold, if over { style::ACCENT_HOVER } else { style::TEXT });
    (Rect::new(title.x, title.y, right - title.x, title.h), over)
}

/// How the player was done with the box.
#[derive(Debug, PartialEq)]
pub enum Done {
    /// This was typed, and is to be the name.
    Save(String),
    /// Nothing is to change: nothing was changed, or what was there can't be a name and the player clicked elsewhere.
    GiveUp,
}

pub struct NameBox {
    pub subject: Subject,
    pub at: At,
    text: String,
    /// What was in it to begin with.
    was: String,
    /// Whether all of the name is picked out, so that typing takes its place, as it is to begin with.
    all: bool,
    /// Set when the box has just come up, so the click that did it isn't also a click elsewhere.
    fresh: bool,
    backspace_held: f32,
    /// Why what was typed couldn't be the name.
    error: Option<String>,
}

impl NameBox {
    /// A box over the name of `subject`, which is shown at `at`, or `None` if it is not there in `day`.
    pub fn new(day: &DaySave, subject: Subject, at: At) -> Option<Self> {
        // Keys pressed before the box was there are not part of what is typed.
        while get_char_pressed().is_some() {}
        Some(Self::holding(subject, at, &subject.name(day)?))
    }

    fn holding(subject: Subject, at: At, name: &str) -> Self {
        Self { subject, at, text: name.to_owned(), was: name.to_owned(), all: true, fresh: true, backspace_held: 0.0, error: None }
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
        if self.text.chars().count() < self.subject.max_chars() {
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

    /// What Enter does: gives up if nothing was changed, and otherwise keeps what was typed, for the caller to say why if it
    /// can't be the name.
    fn entered(&self) -> Done {
        if self.text == self.was { Done::GiveUp } else { Done::Save(self.text.clone()) }
    }

    /// What a click away from the box leaves: the name typed, if it can be one.
    fn left(&self) -> Done {
        match self.subject.clean(&self.text) {
            Ok(_) => self.entered(),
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
        // (The click that brought it up is only ever on its first frame, which a click on the map is already over by.)
        let fresh = std::mem::take(&mut self.fresh);
        let clicked = is_mouse_button_pressed(MouseButton::Left) && !fresh;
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
        if self.text.is_empty() {
            style.text_mid(self.subject.hint(), x + 4.0, rect.center().y, 12, Weight::Regular, style::TEXT_MUTED);
        }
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
            Some(self.entered())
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
    use crate::calendar::Date;

    fn holding(subject: Subject, name: &str) -> NameBox {
        NameBox::holding(subject, At::Bar, name)
    }

    #[test]
    fn typing_takes_the_place_of_the_name_and_then_adds_to_it() {
        let army = Subject::Army(ArmyId::new());
        let mut typed = holding(army, "Army 1a2b");
        assert_eq!((typed.entered(), typed.left()), (Done::GiveUp, Done::GiveUp), "nothing is changed yet");
        "Host!".chars().for_each(|c| typed.type_char(c));
        assert_eq!(typed.text, "Host", "and what a name can't have is left out");
        typed.delete();
        assert_eq!(typed.text, "Hos");
        (0..100).for_each(|_| typed.type_char('a'));
        assert_eq!(typed.text.chars().count(), army::MAX_NAME_CHARS);

        // Backspace on the whole name clears it.
        let mut cleared = holding(army, "Army 1a2b");
        cleared.delete();
        assert_eq!((cleared.text.as_str(), cleared.left()), ("", Done::GiveUp), "no name is nothing to keep");
        assert_eq!(cleared.entered(), Done::Save(String::new()), "and Enter has the caller say why not");
        cleared.type_char('x');
        assert_eq!(cleared.left(), Done::Save("x".to_owned()));
    }

    #[test]
    fn a_blank_name_is_kept_where_it_takes_the_name_or_the_place_away() {
        for subject in [Subject::River(1), Subject::Lake(1), Subject::Place(1)] {
            let mut cleared = holding(subject, "The Run");
            cleared.delete();
            assert_eq!(cleared.left(), Done::Save(String::new()), "{subject:?}");
        }
        assert_eq!(holding(Subject::NewPlace(Vec2::ZERO), "").left(), Done::GiveUp, "no place is made without a name");
    }

    #[test]
    fn each_thing_is_renamed_by_its_own_rule_and_a_person_keeps_their_title() {
        let mut day = DaySave::new(Date::FIRST, "Assets/map.nworld");
        day.found_country("Aldoria").unwrap();
        day.found_person("Mara Voss", "President", "Head of State").unwrap();
        let (country, mara) = (Subject::Country(day.countries[0].id), Subject::Person(day.people[0].id));
        country.rename(&mut day, "Old Aldoria").unwrap();
        mara.rename(&mut day, "Mara Hale").unwrap();
        assert_eq!((country.name(&day), mara.name(&day)), (Some("Old Aldoria".to_owned()), Some("Mara Hale".to_owned())));
        assert_eq!(day.people[0].title, "President");

        Subject::River(7).rename(&mut day, "Silver Run").unwrap();
        Subject::Lake(7).rename(&mut day, "Still Water").unwrap();
        Subject::NewPlace(vec2(3.0, 4.0)).rename(&mut day, "The Narrows").unwrap();
        let place = Subject::Place(day.places[0].id);
        assert_eq!(Subject::River(7).name(&day).as_deref(), Some("Silver Run"));
        assert_eq!(Subject::Lake(7).name(&day).as_deref(), Some("Still Water"));
        assert_eq!(place.name(&day).as_deref(), Some("The Narrows"));
        place.rename(&mut day, "").unwrap();
        assert_eq!(place.name(&day), None, "it is gone");

        // What isn't there can't be renamed.
        let gone = Subject::Militia(MilitiaId::new());
        assert!(gone.name(&day).is_none() && gone.rename(&mut day, "Guard").is_err());
    }
}
