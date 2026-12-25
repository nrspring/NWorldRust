//! The person popup, opened by clicking a person who is already picked: what there is to know of them (their name, their title, the
//! country they belong to, and the movement points they have left today), a switch for them to have no more children, and a
//! button to end their moves for the day. Clicking their country lists the countries, and "Nomad" for none, to move them to,
//! their name is changed by clicking it, and "Change title" edits their title. Switching off the children of one who has children asks whether to switch those
//! off too.

use macroquad::prelude::*;
use nworld_view::style::{self, Style, Weight};

use crate::day::DaySave;
use crate::hud;
use crate::ids::{CountryId, PersonId};
use crate::movement::DAILY_POINTS;
use crate::name_box;
use crate::options;
use crate::person;

const CARD_WIDTH: f32 = 380.0;
const PADDING: f32 = 24.0;
const ROW_HEIGHT: f32 = 36.0;
const BUTTON_HEIGHT: f32 = 40.0;
/// Where the rows start, below the card's top: room for the title.
const ROWS_TOP: f32 = 84.0;
/// The list of countries: the height of a row, the room round them, and the most rows before it scrolls.
const LIST_ROW: f32 = 32.0;
const LIST_PADDING: f32 = 6.0;
const MAX_LIST_ROWS: usize = 8;
/// How long the popup takes to appear, in seconds.
const FADE_IN: f64 = 0.22;

/// What the player changed about the person in the popup.
#[derive(Debug, PartialEq)]
pub enum Change {
    /// The person spends what is left of their movement points today.
    EndMoves(PersonId),
    /// The person belongs to this country from now on, or to none, as a nomad.
    Country(PersonId, Option<CountryId>),
    /// The person is to have no more children, or with `false`, may have them again.
    NoMoreChildren(PersonId, bool),
    /// Each of these descendants of the person is to have no more children either.
    DescendantsNoMoreChildren(Vec<PersonId>),
}

impl Change {
    /// Does it to `day`. An error says why it can't be done.
    pub fn apply(&self, day: &mut DaySave) -> Result<(), String> {
        match self {
            Self::EndMoves(id) => day.end_person_moves(*id),
            Self::Country(id, country) => day.set_person_country(*id, *country),
            Self::NoMoreChildren(id, no_more) => day.set_person_no_more_children(*id, *no_more),
            Self::DescendantsNoMoreChildren(ids) => ids.iter().try_for_each(|id| day.set_person_no_more_children(*id, true)),
        }
    }
}

#[derive(Default)]
pub struct PersonPopup {
    /// The person being shown, while the popup is up.
    person: Option<PersonId>,
    opened_at: f64,
    /// Set when the popup has just come up, so the click that did it isn't also a click on the popup.
    fresh: bool,
    /// Why the last change couldn't be made.
    error: Option<String>,
    /// Set when "Change title" was clicked, to edit the title: whose, until `take_edit` takes it.
    edit: Option<PersonId>,
    /// Set when the name was clicked, to be renamed where it is, until `take_rename` takes it.
    rename: Option<PersonId>,
    /// Where the name is at the top, as last drawn, for the box that changes it to go.
    title_box: Rect,
    /// Set while a name is being typed over it, when it takes nothing.
    pub typing: bool,
    /// Whether the list of countries is showing, and how far down it is scrolled.
    choosing: bool,
    scroll: usize,
    /// Whether it is asking if the descendants of the person, just switched off, should be too.
    asking: bool,
}

impl PersonPopup {
    pub fn is_open(&self) -> bool {
        self.person.is_some()
    }

    pub fn open(&mut self, person: PersonId) {
        *self = Self { person: Some(person), opened_at: get_time(), fresh: true, ..Self::default() };
    }

    /// What Esc does: closes the list of countries or the question about their children if one is showing, which leaves the
    /// children as they are, and otherwise the popup.
    pub fn escape(&mut self) {
        if !std::mem::take(&mut self.choosing) && !std::mem::take(&mut self.asking) {
            self.person = None;
        }
    }

    /// The person whose title the player asked to edit, which also closed the popup, told once.
    pub fn take_edit(&mut self) -> Option<PersonId> {
        self.edit.take()
    }

    /// The person whose name was clicked since this was last called, if one was.
    pub fn take_rename(&mut self) -> Option<PersonId> {
        self.rename.take()
    }

    /// The person it is showing, if it is up.
    pub fn showing(&self) -> Option<PersonId> {
        self.person
    }

    /// Where the textbox for their name goes.
    pub fn name_rect(&self) -> Rect {
        self.title_box
    }

    /// Shows why the change that `show` gave couldn't be made.
    pub fn fail(&mut self, message: String) {
        self.error = Some(message);
        // Nothing was changed, so there is nothing to follow up.
        self.asking = false;
    }

    /// Takes the mouse and Enter for this frame and draws the popup over everything. A person who is not in `day` is not shown. Returns
    /// what the player changed, if they did.
    pub fn show(&mut self, style: &Style, day: &DaySave) -> Option<Change> {
        let Some(person) = self.person.and_then(|id| day.person(id)) else {
            self.person = None;
            return None;
        };
        // While a name is being typed the mouse and Enter are for the textbox.
        let mouse = if self.typing { vec2(f32::MIN, f32::MIN) } else { Vec2::from(mouse_position()) };
        let clicked = !std::mem::take(&mut self.fresh) && is_mouse_button_pressed(MouseButton::Left) && !self.typing;
        let mut change = None;

        let t = (((get_time() - self.opened_at) / FADE_IN).clamp(0.0, 1.0)) as f32;
        let ease = 1.0 - (1.0 - t) * (1.0 - t);
        let (screen_w, screen_h) = (screen_width(), screen_height());
        draw_rectangle(0.0, 0.0, screen_w, screen_h, Color::new(0.02, 0.03, 0.05, 0.6 * ease));

        // The question about their children takes the place of the popup until it is answered.
        if self.asking {
            let (children, branch) = (day.children_still_having(person.id), day.descendants_still_having(person.id));
            if !branch.is_empty() {
                return self.ask_about_children(style, &person.name, children, branch, ease, clicked);
            }
            self.asking = false;
        }

        let error_height = if self.error.is_some() { 24.0 } else { 0.0 };
        let height = ROWS_TOP + ROW_HEIGHT * 5.0 + 16.0 + error_height + (BUTTON_HEIGHT + 10.0) * 2.0 + BUTTON_HEIGHT + PADDING;
        let card = Rect::new((screen_w - CARD_WIDTH) * 0.5, (screen_h - height) * 0.5 + (1.0 - ease) * 18.0, CARD_WIDTH, height);
        style::card(card, 18.0, style::PANEL);

        // The title, beside a little badge in the color of the country.
        let country = person.country.and_then(|id| day.country(id));
        let badge = Rect::new(card.x + PADDING, card.y + PADDING, 40.0, 40.0);
        style::rounded_rect(badge, 10.0, country.map_or(style::ACCENT_SOFT, |c| c.color.color()));
        let text_x = badge.right() + 14.0;
        let (title_box, over_title) = name_box::popup_title(style, &person.name, text_x, card.y + PADDING, card.right() - PADDING, mouse);
        self.title_box = title_box;
        if clicked && over_title && !self.choosing {
            self.error = None;
            self.rename = Some(person.id);
        }
        let inside = if person.in_fort.is_some() { ", in a fort" } else if person.aboard.is_some() { ", aboard a ship" } else { "" };
        style.text(&format!("{}{inside}", person.title), text_x, card.y + PADDING + 36.0, 12, Weight::Regular, style::TEXT_MUTED);

        // What there is to know, a row each.
        let inner_x = card.x + PADDING;
        let inner_w = card.w - PADDING * 2.0;
        let rows: Vec<Rect> = (0..5).map(|k| Rect::new(inner_x, card.y + ROWS_TOP + ROW_HEIGHT * k as f32, inner_w, ROW_HEIGHT)).collect();
        for y in [rows[0].y, rows[1].y, rows[2].y, rows[3].y, rows[4].y, rows[4].bottom()] {
            draw_line(inner_x, y, inner_x + inner_w, y, 1.0, style::BORDER);
        }
        let value_row = |label: &str, value: &str, row: Rect, swatch: Option<Color>, color: Color| {
            style.text_mid(label, inner_x, row.center().y, 13, Weight::Regular, style::TEXT_MUTED);
            let x = row.right() - style.measure(value, 14, Weight::Semibold).width;
            style.text_mid(value, x, row.center().y, 14, Weight::Semibold, color);
            if let Some(swatch) = swatch {
                style::rounded_rect(Rect::new(x - 18.0, row.center().y - 6.0, 12.0, 12.0), 3.0, swatch);
            }
        };
        // The country is a button for the list of them, which an arrow says.
        let over_country = rows[0].contains(mouse);
        if over_country || self.choosing {
            style::rounded_rect(Rect::new(rows[0].x - 8.0, rows[0].y + 1.0, rows[0].w + 16.0, rows[0].h - 2.0), 8.0, style::HOVER);
        }
        let arrow = vec2(rows[0].right() - 4.0, rows[0].center().y);
        let tip = if self.choosing { -3.0 } else { 3.0 };
        draw_triangle(vec2(arrow.x - 4.0, arrow.y - tip * 0.66), vec2(arrow.x + 4.0, arrow.y - tip * 0.66), vec2(arrow.x, arrow.y + tip), style::TEXT_MUTED);
        let beside_arrow = Rect::new(rows[0].x, rows[0].y, rows[0].w - 14.0, rows[0].h);
        style.text_mid("Country", inner_x, rows[0].center().y, 13, Weight::Regular, style::TEXT_MUTED);
        let name = day.person_country_name(person);
        let name_x = beside_arrow.right() - style.measure(name, 14, Weight::Semibold).width;
        style.text_mid(name, name_x, rows[0].center().y, 14, Weight::Semibold, style::TEXT);
        if let Some(country) = country {
            style::rounded_rect(Rect::new(name_x - 18.0, rows[0].center().y - 6.0, 12.0, 12.0), 3.0, country.color.color());
        }
        value_row("Title", &person.title, rows[1], None, style::TEXT);
        // One who travels with an army goes where it does, and says so in place of the points.
        let moves = match day.person_army(person.id) {
            Some(army) => format!("Travels with {}", day.army_name(army)),
            None => format!("{} of {} points left", person.points, DAILY_POINTS),
        };
        value_row("Age", &person.age_words(), rows[2], None, style::TEXT);
        value_row("Movement", &moves, rows[3], None, if person.points == 0 { style::TEXT_MUTED } else { style::TEXT });

        // The switch for them to have no more children. The click that brought the popup up isn't one on it.
        let mut no_more = person.no_more_children;
        options::toggle(style, Rect::new(rows[4].x - 12.0, rows[4].y, rows[4].w + 24.0, rows[4].h), "No more children", None, &mut no_more, !self.choosing);
        if clicked && no_more != person.no_more_children && !self.typing {
            self.error = None;
            change = Some(Change::NoMoreChildren(person.id, no_more));
            self.asking = no_more && !day.descendants_still_having(person.id).is_empty();
        }

        if let Some(error) = &self.error {
            style.text(error, inner_x, rows[4].bottom() + 22.0, 12, Weight::Regular, style::ERROR);
        }

        // The button that ends their moves for the day, which only works while they have some left.
        let end = Rect::new(inner_x, rows[4].bottom() + 16.0 + error_height, inner_w, BUTTON_HEIGHT);
        let can_end = person.points > 0;
        let over_end = can_end && end.contains(mouse) && !self.choosing;
        style::rounded_rect(end, 8.0, if over_end { style::BORDER_STRONG } else { style::HOVER });
        style.text_centered("End moves for the day", end, 14, Weight::Semibold, if can_end { style::TEXT } else { style::TEXT_MUTED });
        if clicked && over_end {
            self.error = None;
            change = Some(Change::EndMoves(person.id));
        }

        // The button that edits their title, in a popup of its own. (Their name is changed by clicking it.)
        let rename = Rect::new(inner_x, end.bottom() + 10.0, inner_w, BUTTON_HEIGHT);
        let over_rename = rename.contains(mouse) && !self.choosing;
        style::rounded_rect(rename, 8.0, if over_rename { style::BORDER_STRONG } else { style::HOVER });
        style.text_centered("Change title", rename, 14, Weight::Semibold, style::TEXT);

        // The button that closes it.
        let close = Rect::new(inner_x, card.bottom() - PADDING - BUTTON_HEIGHT, inner_w, BUTTON_HEIGHT);
        let over_close = close.contains(mouse) && !self.choosing;
        style::rounded_rect(close, 8.0, if over_close { style::BORDER_STRONG } else { style::HOVER });
        style.text_centered("Close", close, 14, Weight::Semibold, style::TEXT);

        // The list of countries, over everything else while it is showing: each country, and then "Nomad".
        let mut used_click = false;
        if self.choosing {
            let choices: Vec<(Option<CountryId>, &str, Option<Color>)> = day.countries.iter().map(|c| (Some(c.id), c.name.as_str(), Some(c.color.color()))).chain([(None, person::NOMAD, None)]).collect();
            let shown = choices.len().min(MAX_LIST_ROWS);
            let list = Rect::new(inner_x, rows[0].bottom() + 2.0, inner_w, shown as f32 * LIST_ROW + LIST_PADDING * 2.0);
            if list.contains(mouse) && mouse_wheel().1 != 0.0 {
                self.scroll = if mouse_wheel().1 > 0.0 { self.scroll.saturating_sub(1) } else { self.scroll + 1 };
            }
            self.scroll = self.scroll.min(choices.len() - shown);
            style::card(list, 10.0, style::SURFACE);
            style::rounded_rect_lines(list, 10.0, 1.0, style::BORDER_STRONG);
            for (row, (id, name, color)) in choices.iter().skip(self.scroll).take(shown).enumerate() {
                let rect = Rect::new(list.x + LIST_PADDING, list.y + LIST_PADDING + row as f32 * LIST_ROW, list.w - LIST_PADDING * 2.0, LIST_ROW);
                if rect.contains(mouse) {
                    style::rounded_rect(rect, 6.0, style::HOVER);
                }
                let mark = vec2(rect.x + 14.0, rect.center().y);
                if *id == person.country {
                    draw_circle(mark.x, mark.y, 6.0, style::ACCENT);
                    draw_circle(mark.x, mark.y, 2.4, WHITE);
                } else {
                    draw_circle_lines(mark.x, mark.y, 5.5, 1.5, style::BORDER_STRONG);
                }
                if let Some(color) = color {
                    style::rounded_rect(Rect::new(rect.x + 30.0, rect.center().y - 6.0, 12.0, 12.0), 3.0, *color);
                }
                style.text_mid(name, rect.x + 50.0, rect.center().y, 14, Weight::Regular, style::TEXT);
                if clicked && rect.contains(mouse) {
                    // The country they are in already is no change, so there is nothing to save.
                    if *id != person.country {
                        self.error = None;
                        change = Some(Change::Country(person.id, *id));
                    }
                    self.choosing = false;
                }
            }
            if self.scroll > 0 {
                draw_triangle(vec2(list.right() - 18.0, list.y + 9.0), vec2(list.right() - 10.0, list.y + 9.0), vec2(list.right() - 14.0, list.y + 4.0), style::TEXT_MUTED);
            }
            if self.scroll + shown < choices.len() {
                draw_triangle(vec2(list.right() - 18.0, list.bottom() - 9.0), vec2(list.right() - 10.0, list.bottom() - 9.0), vec2(list.right() - 14.0, list.bottom() - 4.0), style::TEXT_MUTED);
            }
            // A click anywhere while it is showing was for it: it closes it, and goes no further.
            if clicked {
                self.choosing = false;
                used_click = true;
            }
        } else if clicked && over_country {
            self.choosing = true;
            self.scroll = 0;
            self.error = None;
            used_click = true;
        }

        if clicked && over_rename {
            self.edit = Some(person.id);
            self.person = None;
            return change;
        }

        // A click on Close, or on the dimmed window outside the card, or Enter, closes the popup.
        let enter = !self.typing && (is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter));
        if change.is_none() && !used_click && self.rename.is_none() && ((enter && !self.choosing) || (clicked && (over_close || !card.contains(mouse)))) {
            self.person = None;
        }
        change
    }

    /// Draws the question whether those below the person called `name` should have no more children either, and returns the
    /// answer once there is one. `children` are the ones next below and `branch` all of them, which is offered apart when it
    /// is more. Enter, or a click outside, leaves them as they are.
    fn ask_about_children(&mut self, style: &Style, name: &str, children: Vec<PersonId>, branch: Vec<PersonId>, ease: f32, clicked: bool) -> Option<Change> {
        let mouse = Vec2::from(mouse_position());
        let mut buttons: Vec<(String, Vec<PersonId>)> = Vec::new();
        if !children.is_empty() {
            buttons.push((children_label(children.len()), children.clone()));
        }
        if branch != children {
            buttons.push((branch_label(branch.len()), branch));
        }
        buttons.push(("Only this person".to_owned(), Vec::new()));

        let inner_w = CARD_WIDTH - PADDING * 2.0;
        let lines = hud::wrap(style, &format!("{name} will have no more children. Should those below them stop too?"), 14, inner_w);
        let text_height = 20.0 * lines.len() as f32;
        let height = PADDING * 2.0 + 28.0 + text_height + 12.0 + (BUTTON_HEIGHT + 10.0) * buttons.len() as f32;
        let card = Rect::new((screen_width() - CARD_WIDTH) * 0.5, (screen_height() - height) * 0.5 + (1.0 - ease) * 18.0, CARD_WIDTH, height);
        style::card(card, 18.0, style::PANEL);
        let inner_x = card.x + PADDING;
        style.text("Their children too?", inner_x, card.y + PADDING + 14.0, 20, Weight::Semibold, style::TEXT);
        for (k, line) in lines.iter().enumerate() {
            style.text(line, inner_x, card.y + PADDING + 44.0 + 20.0 * k as f32, 14, Weight::Regular, style::TEXT_MUTED);
        }

        let top = card.y + PADDING + 28.0 + text_height + 12.0;
        let mut answer = None;
        for (k, (label, ids)) in buttons.into_iter().enumerate() {
            let button = Rect::new(inner_x, top + (BUTTON_HEIGHT + 10.0) * k as f32, inner_w, BUTTON_HEIGHT);
            let over = button.contains(mouse);
            style::rounded_rect(button, 8.0, if over { style::BORDER_STRONG } else { style::HOVER });
            style.text_centered(&label, button, 14, Weight::Semibold, style::TEXT);
            if clicked && over {
                answer = Some(ids);
            }
        }

        let enter = is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter);
        if answer.is_some() || enter || (clicked && !card.contains(mouse)) {
            self.asking = false;
        }
        answer.filter(|ids| !ids.is_empty()).map(Change::DescendantsNoMoreChildren)
    }
}

/// What the button for switching off the `count` children is called.
fn children_label(count: usize) -> String {
    if count == 1 { "Their child too".to_owned() } else { format!("Their {count} children too") }
}

/// What the button for switching off all `count` below them is called.
fn branch_label(count: usize) -> String {
    if count == 1 { "Their one living descendant".to_owned() } else { format!("The whole branch, all {count}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::Date;

    #[test]
    fn it_is_closed_until_opened_and_esc_closes_it() {
        assert!(!PersonPopup::default().is_open());
        // (Opening it reads the game's clock, which a test doesn't have, so it is made as open.)
        let mut popup = PersonPopup { person: Some(PersonId::new()), ..PersonPopup::default() };
        assert!(popup.is_open());
        popup.fail("no".to_owned());
        assert_eq!(popup.error.as_deref(), Some("no"));
        popup.escape();
        assert!(!popup.is_open());
        // With the list of countries showing, Esc closes that first.
        let mut popup = PersonPopup { person: Some(PersonId::new()), choosing: true, ..PersonPopup::default() };
        popup.escape();
        assert!(popup.is_open() && !popup.choosing);
        popup.escape();
        assert!(!popup.is_open());
    }

    #[test]
    fn esc_drops_the_question_about_their_children_before_it_closes_the_popup() {
        let mut popup = PersonPopup { person: Some(PersonId::new()), asking: true, ..PersonPopup::default() };
        popup.escape();
        assert!(popup.is_open() && !popup.asking);
        popup.escape();
        assert!(!popup.is_open());
        assert_eq!((children_label(1), children_label(3), branch_label(5)), ("Their child too".to_owned(), "Their 3 children too".to_owned(), "The whole branch, all 5".to_owned()));
    }

    #[test]
    fn ending_their_moves_does_what_it_says_to_the_day() {
        let mut day = DaySave::new(Date::FIRST, "Assets/map.nworld");
        day.found_country("Aldoria").unwrap();
        day.found_person("Mara Voss", "President", "Head of State").unwrap();
        let id = day.people[0].id;
        Change::EndMoves(id).apply(&mut day).unwrap();
        assert_eq!(day.people[0].points, 0);
        assert!(Change::EndMoves(PersonId::new()).apply(&mut day).is_err(), "they are not there");
        Change::Country(id, None).apply(&mut day).unwrap();
        assert_eq!(day.people[0].country, None);
        Change::NoMoreChildren(id, true).apply(&mut day).unwrap();
        assert!(day.people[0].no_more_children);
        day.found_person("Tomas Rue", "Chancellor", "Head of State").unwrap();
        day.people[1].parent = Some(id);
        Change::DescendantsNoMoreChildren(day.children_still_having(id)).apply(&mut day).unwrap();
        assert!(day.people[1].no_more_children);
    }
}
