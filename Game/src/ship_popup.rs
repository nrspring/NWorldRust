//! The ship popup, opened by clicking a ship that is already selected: what there is to know of it, a way to rename it and to change
//! which country it belongs to, and to scrap it. A ship is one vessel, so there is no combining or splitting as there is for a militia.
//! A transport also lists the militia and people aboard it and those near enough to board, each with a button to land or board, and clicking
//! one's name opens its own popup.

use macroquad::prelude::*;
use nworld_map::world::World;
use nworld_view::style::{self, Style, Weight};

use crate::day::DaySave;
use crate::format::{money, thousands};
use crate::ids::{CountryId, ShipId};
use crate::occupant::{Occupant, Standing};
use crate::name_box::{self, At};
use crate::ship::Ship;
use crate::transport::{landing_spot, LOAD_REACH};
use crate::movement::DAILY_POINTS;
use crate::options;

const CARD_WIDTH: f32 = 380.0;
const PADDING: f32 = 24.0;
const ROW_HEIGHT: f32 = 36.0;
const BUTTON_HEIGHT: f32 = 40.0;
/// Where the rows start, below the card's top: room for the title.
const ROWS_TOP: f32 = 84.0;
/// The height of a row of the list of countries, and the most it shows before it scrolls.
const LIST_ROW: f32 = 30.0;
const LIST_PADDING: f32 = 6.0;
const MAX_LIST_ROWS: usize = 6;
/// How long the popup takes to appear, in seconds.
const FADE_IN: f64 = 0.22;
/// How many rows the information has.
const ROW_COUNT: usize = 8;
/// The height of a militia in a transport's list, the most that show before it scrolls, and the room for the list's heading and
/// for the line under it.
const CARGO_ROW: f32 = 34.0;
const MAX_CARGO_ROWS: usize = 4;
const CARGO_HEADING: f32 = 30.0;
const CARGO_NOTE: f32 = 22.0;
/// How wide the button of a militia in the list is.
const ACTION_WIDTH: f32 = 70.0;

/// What the player changed about the ship in the popup.
#[derive(Debug, PartialEq)]
pub enum Change {
    /// The ship now belongs to this country.
    Country(ShipId, CountryId),
    /// The ship has no movement points left today.
    EndMoves(ShipId),
    /// The ship is now at anchor (or not).
    Garrison(ShipId, bool),
    /// The ship is scrapped.
    Scrap(ShipId),
    /// The militia or person boards the ship.
    Board { ship: ShipId, who: Occupant },
    /// The militia or person aboard the ship is landed at this place, in the map region numbered `region`.
    Land { ship: ShipId, who: Occupant, at: Vec2, region: Option<u16> },
}

impl Change {
    /// Does it to `day`. An error says why it can't be done.
    pub fn apply(&self, day: &mut DaySave) -> Result<(), String> {
        match self {
            Self::Country(ship, country) => day.set_ship_country(*ship, *country),
            Self::EndMoves(id) => day.end_ship_moves(*id),
            Self::Garrison(id, garrison) => day.set_ship_garrison(*id, *garrison),
            Self::Scrap(id) => day.scrap_ship(*id),
            Self::Board { ship, who } => day.board_ship(*ship, *who),
            Self::Land { who, at, region, .. } => day.land(*who, *at, *region),
        }
    }

    /// Who is to board, which they can't while they are walking.
    pub fn boarding(&self) -> Option<Occupant> {
        match self {
            Self::Board { who, .. } => Some(*who),
            _ => None,
        }
    }

    /// The ship it is about, which can't be scrapped, boarded or left while it is sailing.
    pub fn ship(&self) -> ShipId {
        match self {
            Self::Country(id, _) | Self::EndMoves(id) | Self::Garrison(id, _) | Self::Scrap(id) => *id,
            Self::Board { ship, .. } | Self::Land { ship, .. } => *ship,
        }
    }
}

/// Those listed for `ship`, if it is a transport: who is aboard, and then the militia and people of its country that are near
/// enough to board.
fn listed(day: &DaySave, ship: &Ship) -> Vec<Standing> {
    if !ship.kind.is_transport() {
        return Vec::new();
    }
    let at = vec2(ship.x, ship.z);
    let near = day.everyone().into_iter().filter(|s| s.country == Some(ship.country) && !s.is_inside() && s.at.is_some_and(|there| there.distance(at) <= LOAD_REACH));
    day.cargo_of(ship.id).into_iter().chain(near).collect()
}

#[derive(Default)]
pub struct ShipPopup {
    /// The ship being shown, while the popup is up.
    ship: Option<ShipId>,
    opened_at: f64,
    /// Set when the popup has just come up, so the click that did it isn't also a click on the popup.
    fresh: bool,
    /// Whether the list of countries to change to is showing, and how far down it is scrolled.
    choosing: bool,
    scroll: usize,
    /// Whether Scrap has been clicked once, and is waiting for a second click to be sure.
    scrapping: bool,
    /// Set when the name was clicked, to be renamed: the ship whose name it is, until `take_rename` takes it.
    rename: Option<(ShipId, At)>,
    /// Where the name is at the top and in its row, as last drawn, for the box that changes it to go.
    title_box: Rect,
    row_box: Rect,
    /// Set while a name is being typed over it, when it takes nothing.
    pub typing: bool,
    /// Why the last change couldn't be made.
    error: Option<String>,
    /// How far down a transport's list of militia is scrolled.
    cargo_scroll: usize,
    /// The militia or person whose name was clicked, until `take_details` takes it.
    details: Option<Occupant>,
}

impl ShipPopup {
    pub fn is_open(&self) -> bool {
        self.ship.is_some()
    }

    pub fn open(&mut self, ship: ShipId) {
        *self = Self { ship: Some(ship), opened_at: get_time(), fresh: true, ..Self::default() };
    }

    /// What Esc does: closes the list of countries or the question about scrapping if one is showing, and otherwise the popup.
    pub fn escape(&mut self) {
        if self.choosing || self.scrapping {
            self.choosing = false;
            self.scrapping = false;
        } else {
            self.ship = None;
        }
    }

    /// The ship whose name was clicked since this was last called, if one was. The popup closes when it is, for the name to be asked
    /// for.
    pub fn take_rename(&mut self) -> Option<(ShipId, At)> {
        self.rename.take()
    }

    /// The ship it is showing, if it is up.
    pub fn showing(&self) -> Option<ShipId> {
        self.ship
    }

    /// Where the textbox for the name goes, at `at`.
    pub fn name_rect(&self, at: At) -> Rect {
        if at == At::Row { self.row_box } else { self.title_box }
    }

    /// The militia whose name was clicked since this was last called, if one was. The popup closes when it is, for the militia's
    /// own popup to take its place.
    pub fn take_details(&mut self) -> Option<Occupant> {
        self.details.take()
    }

    /// Shows why the change that `show` gave couldn't be made.
    pub fn fail(&mut self, message: String) {
        self.choosing = false;
        self.scrapping = false;
        self.error = Some(message);
    }

    /// Takes the mouse and Enter for this frame and draws the popup over everything. A ship that is not in `day` is not shown.
    /// `world` is the ground militia can be landed on. Returns what the player changed about the ship, if they did.
    pub fn show(&mut self, style: &Style, day: &DaySave, world: &World) -> Option<Change> {
        let Some(unit) = self.ship.and_then(|id| day.ship(id)) else {
            self.ship = None;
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

        let country = day.country(unit.country);
        let error_height = if self.error.is_some() { 24.0 } else { 0.0 };
        let militia = listed(day, unit);
        let shown = militia.len().min(MAX_CARGO_ROWS);
        let cargo_height = if unit.kind.is_transport() { CARGO_HEADING + CARGO_ROW * shown as f32 + CARGO_NOTE } else { 0.0 };
        let height = ROWS_TOP + ROW_HEIGHT * ROW_COUNT as f32 + cargo_height + 16.0 + error_height + BUTTON_HEIGHT + PADDING;
        let card = Rect::new((screen_w - CARD_WIDTH) * 0.5, (screen_h - height) * 0.5 + (1.0 - ease) * 18.0, CARD_WIDTH, height);
        style::card(card, 18.0, style::PANEL);

        // The title, beside a little ship in the country's color.
        let badge = Rect::new(card.x + PADDING, card.y + PADDING, 40.0, 40.0);
        style::rounded_rect(badge, 10.0, style::ACCENT_SOFT);
        let flag = country.map_or(style::TEXT_MUTED, |c| c.color.color());
        crate::shipyard::ShipyardKind::Small.draw_icon(badge.center(), 1.5, flag, style::ACCENT_SOFT);
        let text_x = badge.right() + 14.0;
        let (title_box, over_title) = name_box::popup_title(style, unit.title(), text_x, card.y + PADDING, card.right() - PADDING, mouse);
        self.title_box = title_box;
        style.text(&format!("{} built on {}", unit.kind.label(), unit.built), text_x, card.y + PADDING + 36.0, 12, Weight::Regular, style::TEXT_MUTED);

        // What there is to know, a row each. The name and the country can be clicked, to change them.
        let inner_x = card.x + PADDING;
        let inner_w = card.w - PADDING * 2.0;
        let rows: Vec<Rect> = (0..ROW_COUNT).map(|k| Rect::new(inner_x, card.y + ROWS_TOP + ROW_HEIGHT * k as f32, inner_w, ROW_HEIGHT)).collect();
        let [name_row, country_row, size_row, sails_row, built_row, upkeep_row, moves_row, anchor_row] = [rows[0], rows[1], rows[2], rows[3], rows[4], rows[5], rows[6], rows[7]];
        for y in [name_row.y, country_row.y, size_row.y, sails_row.y, built_row.y, upkeep_row.y, moves_row.y, anchor_row.y, anchor_row.bottom()] {
            draw_line(inner_x, y, inner_x + inner_w, y, 1.0, style::BORDER);
        }

        let over_name = name_row.contains(mouse) && !self.choosing;
        self.row_box = Rect::new(name_row.x + 70.0, name_row.y + 2.0, name_row.w - 70.0, name_row.h - 4.0);
        if over_name {
            style::rounded_rect(Rect::new(name_row.x - 8.0, name_row.y + 1.0, name_row.w + 16.0, name_row.h - 2.0), 8.0, style::HOVER);
        }
        style.text_mid("Name", inner_x, name_row.center().y, 13, Weight::Regular, style::TEXT_MUTED);
        let edit = "Rename";
        let edit_x = name_row.right() - style.measure(edit, 12, Weight::Regular).width;
        style.text_mid(edit, edit_x, name_row.center().y, 12, Weight::Regular, if over_name { style::ACCENT } else { style::TEXT_MUTED });
        let mut name = unit.title().to_owned();
        let room = edit_x - inner_x - 70.0;
        while name.chars().count() > 4 && style.measure(&name, 14, Weight::Semibold).width > room {
            name.pop();
            name.pop();
            name.push('…');
        }
        let name_x = edit_x - 12.0 - style.measure(&name, 14, Weight::Semibold).width;
        style.text_mid(&name, name_x, name_row.center().y, 14, Weight::Semibold, style::TEXT);

        let over_country = country_row.contains(mouse);
        if over_country || self.choosing {
            style::rounded_rect(Rect::new(country_row.x - 8.0, country_row.y + 1.0, country_row.w + 16.0, country_row.h - 2.0), 8.0, style::HOVER);
        }
        let middle = country_row.center().y;
        style.text_mid("Country", inner_x, middle, 13, Weight::Regular, style::TEXT_MUTED);
        let country_name = country.map_or("an unknown country", |c| c.name.as_str());
        // At the right: the name, the country's color before it, and an arrow after it that says there is a list to choose from.
        let arrow = vec2(country_row.right() - 4.0, middle);
        if self.choosing {
            draw_triangle(vec2(arrow.x - 4.0, arrow.y + 2.0), vec2(arrow.x + 4.0, arrow.y + 2.0), vec2(arrow.x, arrow.y - 3.0), style::TEXT_MUTED);
        } else {
            draw_triangle(vec2(arrow.x - 4.0, arrow.y - 2.0), vec2(arrow.x + 4.0, arrow.y - 2.0), vec2(arrow.x, arrow.y + 3.0), style::TEXT_MUTED);
        }
        let country_x = arrow.x - 14.0 - style.measure(country_name, 14, Weight::Semibold).width;
        style.text_mid(country_name, country_x, middle, 14, Weight::Semibold, style::TEXT);
        if let Some(country) = country {
            style::rounded_rect(Rect::new(country_x - 18.0, middle - 6.0, 12.0, 12.0), 3.0, country.color.color());
        }

        let value_row = |label: &str, value: &str, row: Rect| {
            style.text_mid(label, inner_x, row.center().y, 13, Weight::Regular, style::TEXT_MUTED);
            let x = row.right() - style.measure(value, 14, Weight::Semibold).width;
            style.text_mid(value, x, row.center().y, 14, Weight::Semibold, style::TEXT);
        };
        value_row("Size", unit.kind.label(), size_row);
        value_row("Sails", unit.kind.waters_text(), sails_row);
        value_row("Built", &unit.built.to_string(), built_row);
        value_row("Upkeep", &format!("{} coins a day", money(unit.kind.upkeep())), upkeep_row);
        value_row("Movement", &format!("{} of {} points left", unit.points, DAILY_POINTS), moves_row);

        // A button that ends its moves for the day, in the movement row, while it has any left.
        let end_label = "End moves";
        let end_rect = Rect::new(inner_x + 84.0, moves_row.y + 6.0, style.measure(end_label, 12, Weight::Semibold).width + 18.0, moves_row.h - 12.0);
        let over_end = unit.points > 0 && !self.choosing && end_rect.contains(mouse);
        if unit.points > 0 {
            style::rounded_rect(end_rect, 6.0, if over_end { style::BORDER_STRONG } else { style::HOVER });
            style.text_centered(end_label, end_rect, 12, Weight::Semibold, style::TEXT);
        }
        if clicked && over_end {
            change = Some(Change::EndMoves(unit.id));
        }

        // Whether it is at anchor, which stays put: it has no movement points today, and gets none on any day after.
        let mut garrison = unit.garrison;
        options::toggle(style, Rect::new(anchor_row.x - 12.0, anchor_row.y, anchor_row.w + 24.0, anchor_row.h), "At anchor", None, &mut garrison, !self.choosing);
        if !self.typing && garrison != unit.garrison && change.is_none() {
            change = Some(Change::Garrison(unit.id, garrison));
        }

        // A transport's militia: those aboard and those that could board, each with a button.
        let mut used_click = false;
        if unit.kind.is_transport() {
            let heading = anchor_row.bottom() + CARGO_HEADING * 0.6;
            style.text_mid("Aboard and near", inner_x, heading, 13, Weight::Semibold, style::TEXT);
            let carrying = format!("Carrying {} of {}", thousands(day.carried_members(unit.id)), thousands(unit.kind.capacity()));
            style.text_mid(&carrying, inner_x + inner_w - style.measure(&carrying, 13, Weight::Semibold).width, heading, 13, Weight::Semibold, style::TEXT);
            let list = Rect::new(inner_x, anchor_row.bottom() + CARGO_HEADING, inner_w, CARGO_ROW * shown as f32);
            if list.contains(mouse) && mouse_wheel().1 != 0.0 && !self.choosing {
                self.cargo_scroll = if mouse_wheel().1 > 0.0 { self.cargo_scroll.saturating_sub(1) } else { self.cargo_scroll + 1 };
            }
            self.cargo_scroll = self.cargo_scroll.min(militia.len() - shown);
            // Why the one the mouse is on can't board.
            let mut why = None;
            for (n, carried) in militia.iter().skip(self.cargo_scroll).take(shown).enumerate() {
                let row = Rect::new(list.x, list.y + CARGO_ROW * n as f32, list.w, CARGO_ROW);
                let aboard = carried.aboard.is_some();
                let action = Rect::new(row.right() - ACTION_WIDTH, row.y + 4.0, ACTION_WIDTH, row.h - 8.0);
                let problem = if aboard { None } else { day.board_problem(unit.id, carried.who) };
                let name_area = Rect::new(row.x, row.y, row.w - ACTION_WIDTH - 8.0, row.h);
                let over_name = name_area.contains(mouse) && !self.choosing;
                if over_name {
                    style::rounded_rect(name_area, 6.0, style::HOVER);
                }
                let members = match carried.who {
                    Occupant::Militia(_) => thousands(carried.members),
                    Occupant::Person(_) => "Person".to_owned(),
                };
                let members_x = name_area.right() - 8.0 - style.measure(&members, 13, Weight::Semibold).width;
                style.text_mid(&members, members_x, row.center().y, 13, Weight::Semibold, style::TEXT_MUTED);
                let mut name = carried.name.clone();
                while name.chars().count() > 4 && style.measure(&name, 13, Weight::Regular).width > members_x - row.x - 22.0 {
                    name.pop();
                    name.pop();
                    name.push('…');
                }
                // A filled dot for one that is aboard.
                if aboard {
                    draw_circle(row.x + 7.0, row.center().y, 3.5, style::ACCENT);
                } else {
                    draw_circle_lines(row.x + 7.0, row.center().y, 3.5, 1.2, style::BORDER_STRONG);
                }
                style.text_mid(&name, row.x + 16.0, row.center().y, 13, Weight::Regular, style::TEXT);
                let usable = problem.is_none();
                let over_action = action.contains(mouse) && !self.choosing;
                let fill = if !usable { style::HOVER } else if over_action { style::ACCENT_HOVER } else if aboard { style::BORDER_STRONG } else { style::ACCENT };
                style::rounded_rect(action, 6.0, fill);
                style.text_centered(if aboard { "Land" } else { "Board" }, action, 12, Weight::Semibold, if usable { WHITE } else { style::TEXT_MUTED });
                if over_action || over_name {
                    why = problem;
                }
                if clicked && over_action && usable {
                    used_click = true;
                    if aboard {
                        let taken: Vec<Vec2> = day.everyone().iter().filter(|s| !s.is_inside()).filter_map(|s| s.at).collect();
                        match landing_spot(world, vec2(unit.x, unit.z), &taken) {
                            Some(at) => {
                                self.error = None;
                                change = Some(Change::Land { ship: unit.id, who: carried.who, at, region: world.region_at(at.x, at.y).map(|r| r.raw()) });
                            }
                            None => self.error = Some("There is no ground near enough to land on.".to_owned()),
                        }
                    } else {
                        self.error = None;
                        change = Some(Change::Board { ship: unit.id, who: carried.who });
                    }
                } else if clicked && over_name {
                    used_click = true;
                    self.details = Some(carried.who);
                }
            }
            let note = match why {
                Some(why) => why,
                None if militia.is_empty() => format!("Nobody is aboard, or within {LOAD_REACH:.0} m to board."),
                None if militia.len() > shown => format!("Scroll for more: {} in all.", militia.len()),
                None => "Click a name for more about it.".to_owned(),
            };
            if let Some(line) = crate::hud::wrap(style, &note, 11, inner_w).first() {
                style.text_mid(line, inner_x, list.bottom() + CARGO_NOTE * 0.5, 11, Weight::Regular, style::TEXT_MUTED);
            }
        }

        if let Some(error) = &self.error {
            style.text(error, inner_x, anchor_row.bottom() + cargo_height + 24.0, 12, Weight::Regular, style::ERROR);
        }

        // The buttons at the bottom: one that scraps it, which has to be clicked twice to be sure, and one that closes it.
        let button_w = (inner_w - 10.0) * 0.5;
        let scrap = Rect::new(inner_x, card.bottom() - PADDING - BUTTON_HEIGHT, button_w, BUTTON_HEIGHT);
        let close = Rect::new(scrap.right() + 10.0, scrap.y, button_w, BUTTON_HEIGHT);
        let over_scrap = scrap.contains(mouse) && !self.choosing;
        let over_close = close.contains(mouse) && !self.choosing;
        let (fill, label, color) = match (self.scrapping, over_scrap) {
            (true, _) => (style::ERROR, "Click again to scrap", WHITE),
            (false, true) => (style::BORDER_STRONG, "Scrap", style::ERROR),
            (false, false) => (style::HOVER, "Scrap", style::ERROR),
        };
        style::rounded_rect(scrap, 8.0, fill);
        style.text_centered(label, scrap, 14, Weight::Semibold, color);
        style::rounded_rect(close, 8.0, if over_close { style::BORDER_STRONG } else { style::HOVER });
        style.text_centered("Close", close, 14, Weight::Semibold, style::TEXT);

        // The list of countries, over everything else while it is showing.
        if self.choosing {
            let count = day.countries.len();
            let rows = count.min(MAX_LIST_ROWS);
            let list = Rect::new(inner_x, country_row.bottom() + 2.0, inner_w, rows as f32 * LIST_ROW + LIST_PADDING * 2.0);
            if list.contains(mouse) && mouse_wheel().1 != 0.0 {
                self.scroll = if mouse_wheel().1 > 0.0 { self.scroll.saturating_sub(1) } else { self.scroll + 1 };
            }
            self.scroll = self.scroll.min(count - rows);
            style::card(list, 10.0, style::SURFACE);
            style::rounded_rect_lines(list, 10.0, 1.0, style::BORDER_STRONG);
            for row in 0..rows {
                let listed = &day.countries[self.scroll + row];
                let rect = Rect::new(list.x + LIST_PADDING, list.y + LIST_PADDING + row as f32 * LIST_ROW, list.w - LIST_PADDING * 2.0, LIST_ROW);
                if rect.contains(mouse) {
                    style::rounded_rect(rect, 6.0, style::HOVER);
                }
                let mark = vec2(rect.x + 14.0, rect.center().y);
                if listed.id == unit.country {
                    draw_circle(mark.x, mark.y, 6.0, style::ACCENT);
                    draw_circle(mark.x, mark.y, 2.4, WHITE);
                } else {
                    draw_circle_lines(mark.x, mark.y, 5.5, 1.5, style::BORDER_STRONG);
                }
                style::rounded_rect(Rect::new(rect.x + 30.0, rect.center().y - 6.0, 12.0, 12.0), 3.0, listed.color.color());
                style.text_mid(&listed.name, rect.x + 50.0, rect.center().y, 14, Weight::Regular, style::TEXT);
                if clicked && rect.contains(mouse) {
                    // The country it is already in is no change, so there is nothing to save.
                    if listed.id != unit.country {
                        change = Some(Change::Country(unit.id, listed.id));
                    }
                    self.choosing = false;
                }
            }
            if self.scroll > 0 {
                draw_triangle(vec2(list.right() - 18.0, list.y + 9.0), vec2(list.right() - 10.0, list.y + 9.0), vec2(list.right() - 14.0, list.y + 4.0), style::TEXT_MUTED);
            }
            if self.scroll + rows < count {
                draw_triangle(vec2(list.right() - 18.0, list.bottom() - 9.0), vec2(list.right() - 10.0, list.bottom() - 9.0), vec2(list.right() - 14.0, list.bottom() - 4.0), style::TEXT_MUTED);
            }
            // A click on the list was for it; a click anywhere else closes it, and goes no further.
            if clicked {
                self.choosing = false;
                used_click = true;
            }
        } else if clicked && (over_name || over_title) {
            self.rename = Some((unit.id, if over_title { At::Title } else { At::Row }));
            self.error = None;
            used_click = true;
        } else if clicked && over_country {
            self.choosing = true;
            self.error = None;
            self.scroll = day.countries.iter().position(|c| c.id == unit.country).unwrap_or(0).saturating_sub(MAX_LIST_ROWS - 1);
            used_click = true;
        }

        // A click on Scrap asks to be sure, and the next one scraps; a click anywhere else takes the question back.
        if clicked && !used_click && over_scrap {
            if self.scrapping {
                change = Some(Change::Scrap(unit.id));
            }
            self.scrapping = !self.scrapping;
            used_click = true;
        } else if clicked {
            self.scrapping = false;
        }

        // A click on Close, or on the dimmed window outside the card, or Enter, closes the popup.
        let enter = !self.typing && (is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter));
        if self.details.is_some() || (change.is_none() && !used_click && ((enter && !self.choosing) || (clicked && (over_close || !card.contains(mouse))))) {
            self.ship = None;
        }
        change
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::Date;
    use crate::ship::ShipKind;
    use crate::shipyard::ShipyardKind;
    use nworld_map::world::Resource;

    fn day() -> DaySave {
        let mut day = DaySave::new(Date::FIRST, "Assets/map.nworld");
        day.found_country("Aldoria").unwrap();
        day.found_country("Brevon").unwrap();
        let id = day.countries[0].id;
        day.add_money(id, 20_000).unwrap();
        for resource in Resource::ALL {
            day.add_resource(id, resource, 2_000).unwrap();
        }
        day.build_shipyard_claiming(ShipyardKind::Small, 0.0, 0.0, Some(0x4005)).unwrap();
        day.build_ship(day.shipyards[0].id, ShipKind::Small, vec2(30.0, 0.0)).unwrap();
        day
    }

    #[test]
    fn a_click_on_the_name_asks_for_a_rename_once() {
        let mut popup = ShipPopup { ship: Some(ShipId::new()), ..ShipPopup::default() };
        assert_eq!(popup.take_rename(), None);
        let id = ShipId::new();
        popup.rename = Some((id, At::Row));
        assert_eq!(popup.take_rename(), Some((id, At::Row)));
        assert_eq!(popup.take_rename(), None, "it is taken");
    }

    #[test]
    fn it_is_closed_until_opened_and_esc_closes_the_list_and_the_question_before_the_popup() {
        assert!(!ShipPopup::default().is_open());
        // (Opening it reads the game's clock, which a test doesn't have, so it is made as open.)
        let mut popup = ShipPopup { ship: Some(ShipId::new()), choosing: true, scrapping: true, ..ShipPopup::default() };
        assert!(popup.is_open());
        popup.escape();
        assert!(popup.is_open() && !popup.choosing && !popup.scrapping);
        popup.escape();
        assert!(!popup.is_open());
    }

    #[test]
    fn a_failure_closes_the_list_and_is_kept_to_show() {
        let mut popup = ShipPopup { ship: Some(ShipId::new()), choosing: true, scrapping: true, ..ShipPopup::default() };
        popup.fail("no".to_owned());
        assert!(!popup.choosing && !popup.scrapping && popup.error.as_deref() == Some("no"));
    }

    #[test]
    fn a_transport_lists_those_aboard_and_near_and_changes_board_and_land_them() {
        let mut day = day();
        assert!(listed(&day, &day.ships[0]).is_empty(), "a warship carries nobody");
        day.ships[0].kind = ShipKind::SmallTransport;
        day.found_city("Port Aldor", 500.0, 0.0, None).unwrap();
        day.cities[0].population = 1_000;
        day.raise_militia(day.cities[0].id, 50, vec2(60.0, 0.0)).unwrap();
        let (ship, militia) = (day.ships[0].id, day.militias[0].id);
        assert_eq!(listed(&day, &day.ships[0]).len(), 1);
        let board = Change::Board { ship, who: militia.into() };
        assert_eq!((board.ship(), board.boarding()), (ship, Some(militia.into())));
        board.apply(&mut day).unwrap();
        assert_eq!(listed(&day, &day.ships[0]).len(), 1, "it is listed as aboard");
        let land = Change::Land { ship, who: militia.into(), at: vec2(60.0, 0.0), region: None };
        assert_eq!((land.ship(), land.boarding()), (ship, None));
        land.apply(&mut day).unwrap();
        assert!(day.militias[0].aboard.is_none());
    }

    #[test]
    fn a_change_does_what_it_says_to_the_day() {
        let mut day = day();
        let (id, brevon) = (day.ships[0].id, day.countries[1].id);
        assert_eq!(Change::Scrap(id).ship(), id);
        Change::Country(id, brevon).apply(&mut day).unwrap();
        assert_eq!(day.ship(id).unwrap().country, brevon);
        assert!(Change::Country(id, CountryId::new()).apply(&mut day).is_err());
        assert!(Change::Country(ShipId::new(), brevon).apply(&mut day).is_err(), "it is not there");
        Change::Scrap(id).apply(&mut day).unwrap();
        assert!(day.ships.is_empty());
        assert!(Change::Scrap(id).apply(&mut day).is_err(), "it is already gone");
    }
}
