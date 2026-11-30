//! The militia popup, opened by clicking a militia: what there is to know of it, a way to change which country it
//! belongs to, to combine it with another militia of its country in the same region, and to split some of its members
//! off into a militia of their own, and to disband it.

use macroquad::prelude::*;
use nworld_map::world::World;
use nworld_view::style::{self, Style, Weight};

use crate::city_popup::members_at;
use crate::army;
use crate::day::DaySave;
use crate::format::{money, thousands};
use crate::ids::{ArmyId, CountryId, MilitiaId};
use crate::militia::{self, Militia};
use crate::name_box::{self, At};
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
/// The room for splitting a militia: its heading, the slider for how many, and the button.
const SPLIT_HEIGHT: f32 = 36.0 + SLIDER_HEIGHT + 6.0 + BUTTON_HEIGHT;
const SLIDER_HEIGHT: f32 = 30.0;
/// How many rows the information has.
const ROW_COUNT: usize = 10;

/// What the player changed about the militia in the popup.
#[derive(Debug, PartialEq)]
pub enum Change {
    /// The militia now belongs to this country.
    Country(MilitiaId, CountryId),
    /// The militia `absorb` joins the militia `keep`; the map regions they stand in are given.
    Merge { keep: MilitiaId, absorb: MilitiaId, regions: (Option<u16>, Option<u16>) },
    /// This many members of the militia split off into a militia that stands at this place.
    Split { id: MilitiaId, members: u32, at: Vec2 },
    /// The militia is now under siege (or not).
    Siege(MilitiaId, bool),
    /// The militia has no movement points left today.
    EndMoves(MilitiaId),
    /// The militia is now a garrison (or not).
    Garrison(MilitiaId, bool),
    /// The militia is disbanded.
    Disband(MilitiaId),
    /// The militia `other` joins the militia `unit` in an army; the map regions they stand in are given.
    JoinArmy { unit: MilitiaId, other: MilitiaId, regions: (Option<u16>, Option<u16>) },
    /// The militia leaves its army, to stand at this place.
    LeaveArmy { unit: MilitiaId, at: Vec2 },
    /// The army the militia is in is broken up, with these units standing at these places.
    BreakUpArmy { unit: MilitiaId, spots: Vec<(MilitiaId, Vec2)> },
}

impl Change {
    /// Does it to `day`. An error says why it can't be done.
    pub fn apply(&self, day: &mut DaySave) -> Result<(), String> {
        match self {
            Self::Country(militia, country) => day.set_militia_country(*militia, *country),
            Self::Merge { keep, absorb, regions } => day.merge_militia(*keep, *absorb, *regions),
            Self::Split { id, members, at } => day.split_militia(*id, *members, *at),
            Self::Siege(id, under_siege) => day.set_militia_under_siege(*id, *under_siege),
            Self::EndMoves(id) => day.end_militia_moves(*id),
            Self::Garrison(id, garrison) => day.set_militia_garrison(*id, *garrison),
            Self::Disband(id) => day.disband_militia(*id),
            Self::JoinArmy { unit, other, regions } => day.join_army(*unit, *other, *regions),
            Self::LeaveArmy { unit, at } => day.leave_army(*unit, *at),
            Self::BreakUpArmy { unit, spots } => day.break_up_army(*unit, spots),
        }
    }

    /// The militia it is about, which can't be changed while they are walking.
    pub fn militia(&self) -> Vec<MilitiaId> {
        match self {
            Self::Country(id, _) | Self::Split { id, .. } | Self::Siege(id, _) | Self::EndMoves(id) | Self::Garrison(id, _) | Self::Disband(id) => vec![*id],
            Self::Merge { keep, absorb, .. } => vec![*keep, *absorb],
            Self::JoinArmy { unit, other, .. } => vec![*unit, *other],
            Self::LeaveArmy { unit, .. } | Self::BreakUpArmy { unit, .. } => vec![*unit],
        }
    }
}

/// A line of the list under "Army".
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum ArmyEntry {
    /// The popup of the army this unit is in.
    Open,
    /// Another unit in the army, to look at.
    Member(MilitiaId),
    /// A unit that could join.
    Join(MilitiaId),
    /// This unit leaves the army.
    Leave,
    /// The army is broken up.
    BreakUp,
}

impl ArmyEntry {
    /// What the line says, and in what color.
    fn words(&self, day: &DaySave) -> (String, Color) {
        let unit = |id| day.militia(id).map_or_else(String::new, |m: &Militia| format!("{} · {} {}", m.title(), thousands(m.members), m.kind_label().to_lowercase()));
        match *self {
            Self::Open => ("Open the army".to_owned(), style::ACCENT_HOVER),
            Self::Member(id) => (format!("With {}", unit(id)), style::TEXT),
            Self::Join(id) => (format!("+ Add {}", unit(id)), style::ACCENT_HOVER),
            Self::Leave => ("Take this unit out of the army".to_owned(), style::TEXT_MUTED),
            Self::BreakUp => ("Break up the army".to_owned(), style::ERROR),
        }
    }
}

/// What the list under "Army" has for `unit`: for one in an army, the army itself, and then the others in it, those that could join, which stand in the same map region
/// (`region` says which that is), each army among them once, and for one in an army, the ways out of it.
pub fn army_entries(day: &DaySave, unit: &Militia, region: &dyn Fn(&Militia) -> Option<u16>) -> Vec<ArmyEntry> {
    let army = day.army_of(unit.id);
    let mut entries: Vec<ArmyEntry> = if army.len() > 1 { vec![ArmyEntry::Open] } else { Vec::new() };
    entries.extend(army.iter().filter(|m| m.id != unit.id).map(|m| ArmyEntry::Member(m.id)));
    entries.extend(day.militias.iter().filter(|m| !army::is_follower(&day.militias, m) && day.join_problem(unit.id, m.id, (region(unit), region(m))).is_none()).map(|m| ArmyEntry::Join(m.id)));
    if army.len() > 1 {
        entries.extend([ArmyEntry::Leave, ArmyEntry::BreakUp]);
    }
    entries
}

/// Where a unit leaving an army that stands at `from` can stand: apart from the militia and from the places in `taken`.
pub fn spot_apart(world: &World, day: &DaySave, from: Vec2, taken: &[Vec2]) -> Option<Vec2> {
    let occupied: Vec<Vec2> = day.militias.iter().map(|m| vec2(m.x, m.z)).chain(taken.iter().copied()).collect();
    militia::split_spot(world, from, &occupied, &|at| world.region_at(at.x, at.y).map(|r| r.raw()))
}

/// Where the units of the army of `unit` can stand when it is broken up: all but `unit` a little way off, while there is room
/// for them to.
pub fn break_up_spots(world: &World, day: &DaySave, unit: &Militia) -> Vec<(MilitiaId, Vec2)> {
    let mut spots: Vec<(MilitiaId, Vec2)> = Vec::new();
    for other in day.army_of(unit.id).into_iter().filter(|m| m.id != unit.id) {
        let taken: Vec<Vec2> = spots.iter().map(|(_, at)| *at).collect();
        if let Some(at) = spot_apart(world, day, vec2(unit.x, unit.z), &taken) {
            spots.push((other.id, at));
        }
    }
    spots
}

/// The map region a militia is in, as its number.
pub fn region_of(world: &World, militia: &Militia) -> Option<u16> {
    world.region_at(militia.x, militia.z).map(|r| r.raw())
}

#[derive(Default)]
pub struct MilitiaPopup {
    /// The militia being shown, while the popup is up.
    militia: Option<MilitiaId>,
    opened_at: f64,
    /// Set when the popup has just come up, so the click that did it isn't also a click on the popup.
    fresh: bool,
    /// Whether the list of countries to change to is showing, and how far down it is scrolled.
    choosing: bool,
    scroll: usize,
    /// Whether the list of militia to combine with is showing, and how far down it is scrolled.
    combining: bool,
    combine_scroll: usize,
    /// Whether the list of what can be done about its army is showing, and how far down it is scrolled.
    marshalling: bool,
    army_scroll: usize,
    /// How many members the slider is set to for the group to split off, or `None` for half (until it is moved), and
    /// whether it is being dragged.
    split: Option<u32>,
    dragging: bool,
    /// Whether Disband has been clicked once, and is waiting for a second click to be sure.
    disbanding: bool,
    /// Set when the name was clicked, to be renamed where it was, until `take_rename` takes it.
    rename: Option<(MilitiaId, At)>,
    /// Where the name is at the top and in its row, as last drawn, for the box that changes it to go.
    title_box: Rect,
    row_box: Rect,
    /// Set while a name is being typed over it, when it takes nothing.
    pub typing: bool,
    /// Set when the army was to be looked at, until `take_army` takes it.
    open_army: Option<ArmyId>,
    /// Why the last change couldn't be made.
    error: Option<String>,
}

impl MilitiaPopup {
    pub fn is_open(&self) -> bool {
        self.militia.is_some()
    }

    pub fn open(&mut self, militia: MilitiaId) {
        *self = Self { militia: Some(militia), opened_at: get_time(), fresh: true, ..Self::default() };
    }

    /// What Esc does: closes the list of countries or of militia if one is showing, and otherwise the popup.
    pub fn escape(&mut self) {
        if self.choosing || self.combining || self.marshalling || self.disbanding {
            self.choosing = false;
            self.marshalling = false;
            self.combining = false;
            self.disbanding = false;
        } else {
            self.militia = None;
        }
    }

    /// The militia whose name was clicked since this was last called, and which of the places it is shown in, if one was.
    pub fn take_rename(&mut self) -> Option<(MilitiaId, At)> {
        self.rename.take()
    }

    /// The militia it is showing, if it is up.
    pub fn showing(&self) -> Option<MilitiaId> {
        self.militia
    }

    /// Where the textbox for the name goes, at `at`.
    pub fn name_rect(&self, at: At) -> Rect {
        if at == At::Row { self.row_box } else { self.title_box }
    }

    /// The army that was to be looked at since this was last called, if one was. The popup closes when it is, for the
    /// army's own.
    pub fn take_army(&mut self) -> Option<ArmyId> {
        self.open_army.take()
    }

    /// Closes it.
    pub fn close(&mut self) {
        self.militia = None;
    }

    /// Shows why the change that `show` gave couldn't be made.
    pub fn fail(&mut self, message: String) {
        self.marshalling = false;
        self.choosing = false;
        self.combining = false;
        self.disbanding = false;
        self.error = Some(message);
    }

    /// Takes the mouse and Enter for this frame and draws the popup over everything. A militia that is not in `day` is
    /// not shown. `world` is the ground a split-off group can stand on, and the regions the militia are in. Returns what
    /// the player changed about the militia, if they did.
    pub fn show(&mut self, style: &Style, day: &DaySave, world: &World) -> Option<Change> {
        let Some(unit) = self.militia.and_then(|id| day.militia(id)) else {
            self.militia = None;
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
        let height = ROWS_TOP + ROW_HEIGHT * ROW_COUNT as f32 + 8.0 + SPLIT_HEIGHT + 16.0 + error_height + BUTTON_HEIGHT + PADDING;
        let listing = self.choosing || self.combining || self.marshalling;
        let card = Rect::new((screen_w - CARD_WIDTH) * 0.5, (screen_h - height) * 0.5 + (1.0 - ease) * 18.0, CARD_WIDTH, height);
        style::card(card, 18.0, style::PANEL);

        // The title, beside a flag on a pole in the country's color.
        let badge = Rect::new(card.x + PADDING, card.y + PADDING, 40.0, 40.0);
        style::rounded_rect(badge, 10.0, style::ACCENT_SOFT);
        let c = badge.center();
        draw_line(c.x - 7.0, c.y - 12.0, c.x - 7.0, c.y + 12.0, 2.0, style::ACCENT_HOVER);
        let flag = country.map_or(style::TEXT_MUTED, |c| c.color.color());
        draw_rectangle(c.x - 6.0, c.y - 12.0, 17.0, 11.0, flag);
        let text_x = badge.right() + 14.0;
        let (title_box, over_title) = name_box::popup_title(style, unit.title(), text_x, card.y + PADDING, card.right() - PADDING, mouse);
        self.title_box = title_box;
        let origin = day.city(unit.city).map_or("a city", |c| c.name.as_str());
        let inside = if unit.in_fort.is_some() { ", in a fort" } else if unit.aboard.is_some() { ", aboard a ship" } else { "" };
        style.text(&format!("{} raised in {origin}{inside}", unit.kind_label()), text_x, card.y + PADDING + 36.0, 12, Weight::Regular, style::TEXT_MUTED);

        // What there is to know, a row each. The country's can be clicked, to change it.
        let inner_x = card.x + PADDING;
        let inner_w = card.w - PADDING * 2.0;
        let rows: Vec<Rect> = (0..ROW_COUNT).map(|k| Rect::new(inner_x, card.y + ROWS_TOP + ROW_HEIGHT * k as f32, inner_w, ROW_HEIGHT)).collect();
        let [name_row, country_row, members_row, raised_row, upkeep_row, moves_row, siege_row, garrison_row, army_row, combine_row] = [rows[0], rows[1], rows[2], rows[3], rows[4], rows[5], rows[6], rows[7], rows[8], rows[9]];
        for y in [name_row.y, country_row.y, members_row.y, raised_row.y, upkeep_row.y, moves_row.y, siege_row.y, garrison_row.y, army_row.y, combine_row.y, combine_row.bottom()] {
            draw_line(inner_x, y, inner_x + inner_w, y, 1.0, style::BORDER);
        }

        // The name, which can be clicked to change it.
        let over_name = name_row.contains(mouse) && !listing;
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

        let over_country = country_row.contains(mouse) && !self.combining && !self.marshalling;
        if over_country || self.choosing {
            style::rounded_rect(Rect::new(country_row.x - 8.0, country_row.y + 1.0, country_row.w + 16.0, country_row.h - 2.0), 8.0, style::HOVER);
        }
        let middle = country_row.center().y;
        style.text_mid("Country", inner_x, middle, 13, Weight::Regular, style::TEXT_MUTED);
        let country_name = country.map_or("an unknown country", |c| c.name.as_str());
        // At the right: the name, the country's color before it, and an arrow after it that says there is a list to
        // choose from.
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
        value_row(unit.people_label(), &thousands(unit.members), members_row);
        value_row("Raised", &unit.raised.to_string(), raised_row);
        value_row("Upkeep", &format!("{} coins a day", money(unit.upkeep())), upkeep_row);
        value_row("Movement", &format!("{} of {} points left", unit.points, unit.daily_points()), moves_row);

        // A button that ends its moves for the day, in the movement row, while it has any left.
        let end_label = "End moves";
        let end_rect = Rect::new(inner_x + 84.0, moves_row.y + 6.0, style.measure(end_label, 12, Weight::Semibold).width + 18.0, moves_row.h - 12.0);
        let over_end = unit.points > 0 && !listing && end_rect.contains(mouse);
        if unit.points > 0 {
            style::rounded_rect(end_rect, 6.0, if over_end { style::BORDER_STRONG } else { style::HOVER });
            style.text_centered(end_label, end_rect, 12, Weight::Semibold, style::TEXT);
        }
        if clicked && over_end {
            change = Some(Change::EndMoves(unit.id));
        }

        // The siege switch, which is for the lists to cover while one is open. A militia under siege loses members each day.
        // (In a fort, it is the fort's siege that counts, which is set in the fort's popup.)
        let mut under_siege = day.is_besieged(unit);
        let was = under_siege;
        options::toggle(style, Rect::new(siege_row.x - 12.0, siege_row.y, siege_row.w + 24.0, siege_row.h), "Under siege", None, &mut under_siege, !listing && !unit.is_inside());
        if under_siege != was && !self.typing {
            change = Some(Change::Siege(unit.id, under_siege));
        }

        // Whether it is a garrison, which stays put: it has no movement points today, and gets none on any day after.
        let mut garrison = unit.garrison;
        options::toggle(style, Rect::new(garrison_row.x - 12.0, garrison_row.y, garrison_row.w + 24.0, garrison_row.h), "Garrison", None, &mut garrison, !listing);
        if garrison != unit.garrison && change.is_none() && !self.typing {
            change = Some(Change::Garrison(unit.id, garrison));
        }

        // Its army: a row that opens the list of what can be done about it, which is to look at another unit in it, to have
        // another join it, to take this one out and to break it up.
        let entries = army_entries(day, unit, &|m| region_of(world, m));
        let over_army = army_row.contains(mouse) && !self.choosing && !self.combining && !entries.is_empty();
        if over_army || self.marshalling {
            style::rounded_rect(Rect::new(army_row.x - 8.0, army_row.y + 1.0, army_row.w + 16.0, army_row.h - 2.0), 8.0, style::HOVER);
        }
        let middle = army_row.center().y;
        style.text_mid("Army", inner_x, middle, 13, Weight::Regular, style::TEXT_MUTED);
        let army = day.army_of(unit.id);
        let said = if army.len() > 1 {
            format!("{} units, {} points to march", army.len(), day.marching_points(unit.id))
        } else if entries.is_empty() {
            "None here to march with".to_owned()
        } else {
            format!("{} here to march with", entries.len())
        };
        let said_color = if entries.is_empty() { style::TEXT_MUTED } else { style::TEXT };
        let said_right = if entries.is_empty() { army_row.right() } else { army_row.right() - 18.0 };
        style.text_mid(&said, said_right - style.measure(&said, 14, Weight::Semibold).width, middle, 14, Weight::Semibold, said_color);
        if !entries.is_empty() {
            let arrow = vec2(army_row.right() - 4.0, middle);
            let tip = if self.marshalling { -3.0 } else { 3.0 };
            draw_triangle(vec2(arrow.x - 4.0, arrow.y - tip * 0.66), vec2(arrow.x + 4.0, arrow.y - tip * 0.66), vec2(arrow.x, arrow.y + tip), style::TEXT_MUTED);
        }

        // Combining with another militia of the country that stands in the same region: a row that opens the list of them.
        let partners = day.merge_partners(unit.id, &|m| region_of(world, m));
        let over_combine = combine_row.contains(mouse) && !self.choosing && !self.marshalling && !partners.is_empty();
        if over_combine || self.combining {
            style::rounded_rect(Rect::new(combine_row.x - 8.0, combine_row.y + 1.0, combine_row.w + 16.0, combine_row.h - 2.0), 8.0, style::HOVER);
        }
        let middle = combine_row.center().y;
        style.text_mid("Combine with", inner_x, middle, 13, Weight::Regular, style::TEXT_MUTED);
        if partners.is_empty() {
            let none = "None in this region";
            style.text_mid(none, combine_row.right() - style.measure(none, 14, Weight::Semibold).width, middle, 14, Weight::Semibold, style::TEXT_MUTED);
        } else {
            let arrow = vec2(combine_row.right() - 4.0, middle);
            if self.combining {
                draw_triangle(vec2(arrow.x - 4.0, arrow.y + 2.0), vec2(arrow.x + 4.0, arrow.y + 2.0), vec2(arrow.x, arrow.y - 3.0), style::TEXT_MUTED);
            } else {
                draw_triangle(vec2(arrow.x - 4.0, arrow.y - 2.0), vec2(arrow.x + 4.0, arrow.y - 2.0), vec2(arrow.x, arrow.y + 3.0), style::TEXT_MUTED);
            }
            let count = format!("{} here", partners.len());
            style.text_mid(&count, arrow.x - 14.0 - style.measure(&count, 14, Weight::Semibold).width, middle, 14, Weight::Semibold, style::TEXT);
        }

        // Splitting some members off: how many, on a slider that goes up to all but one, and a button.
        let split_row = Rect::new(inner_x, combine_row.bottom() + 8.0, inner_w, 36.0);
        let slider = Rect::new(inner_x, split_row.bottom(), inner_w, SLIDER_HEIGHT);
        let split_button = Rect::new(inner_x, slider.bottom() + 6.0, inner_w, BUTTON_HEIGHT);
        let most = unit.members.saturating_sub(1);
        let splitting = most >= 1;
        let track = Rect::new(slider.x + 8.0, slider.center().y - 3.0, slider.w - 16.0, 6.0);
        // The slider takes the mouse when it is pressed over it, until it is let go.
        if splitting && clicked && slider.contains(mouse) && !listing {
            self.dragging = true;
        }
        if !splitting || !is_mouse_button_down(MouseButton::Left) {
            self.dragging = false;
        }
        if self.dragging {
            self.split = Some(members_at(mouse.x, track.x, track.w, most));
        }
        let members = self.split.unwrap_or(unit.members / 2).clamp(1, most.max(1));
        style.text_mid("Split off", inner_x, split_row.center().y, 13, Weight::Regular, style::TEXT_MUTED);
        let summary = if splitting { format!("{} of {}", thousands(members), thousands(unit.members)) } else { "Too few to split".to_owned() };
        style.text_mid(&summary, split_row.right() - style.measure(&summary, 14, Weight::Semibold).width, split_row.center().y, 14, Weight::Semibold, if splitting { style::TEXT } else { style::TEXT_MUTED });
        if splitting {
            let fraction = if most > 1 { (members - 1) as f32 / (most - 1) as f32 } else { 1.0 };
            let knob = vec2(track.x + track.w * fraction, track.center().y);
            style::rounded_rect(track, 3.0, style::BORDER_STRONG);
            style::rounded_rect(Rect::new(track.x, track.y, knob.x - track.x, track.h), 3.0, style::ACCENT);
            draw_circle(knob.x, knob.y, 9.0, style::ACCENT);
            draw_circle(knob.x, knob.y, 3.4, WHITE);
        }
        let over_split = split_button.contains(mouse) && !listing && splitting;
        let fill = if !splitting { style::HOVER } else if over_split { style::ACCENT_HOVER } else { style::ACCENT };
        style::rounded_rect(split_button, 8.0, fill);
        let label = if splitting { format!("Split off {} members", thousands(members)) } else { "Split off".to_owned() };
        style.text_centered(&label, split_button, 14, Weight::Semibold, if splitting { WHITE } else { style::TEXT_MUTED });
        if clicked && over_split {
            let taken: Vec<Vec2> = day.militias.iter().map(|m| vec2(m.x, m.z)).collect();
            // A group split off aboard a ship stays aboard, and needs no ground to stand on.
            let spot = if unit.aboard.is_some() { Some(vec2(unit.x, unit.z)) } else { militia::split_spot(world, vec2(unit.x, unit.z), &taken, &|at| world.region_at(at.x, at.y).map(|r| r.raw())) };
            match spot {
                Some(at) => {
                    self.error = None;
                    self.split = None;
                    change = Some(Change::Split { id: unit.id, members, at });
                }
                None => self.error = Some(format!("There is no room near {} for another militia to stand.", unit.title())),
            }
        }

        if let Some(error) = &self.error {
            style.text(error, inner_x, split_button.bottom() + 20.0, 12, Weight::Regular, style::ERROR);
        }

        // The buttons at the bottom: one that disbands it, which has to be clicked twice to be sure, and one that closes it.
        let button_w = (inner_w - 10.0) * 0.5;
        let disband = Rect::new(inner_x, card.bottom() - PADDING - BUTTON_HEIGHT, button_w, BUTTON_HEIGHT);
        let close = Rect::new(disband.right() + 10.0, disband.y, button_w, BUTTON_HEIGHT);
        let over_disband = disband.contains(mouse) && !listing;
        let over_close = close.contains(mouse) && !listing;
        let (fill, label, color) = match (self.disbanding, over_disband) {
            (true, _) => (style::ERROR, "Click again to disband", WHITE),
            (false, true) => (style::BORDER_STRONG, "Disband", style::ERROR),
            (false, false) => (style::HOVER, "Disband", style::ERROR),
        };
        style::rounded_rect(disband, 8.0, fill);
        style.text_centered(label, disband, 14, Weight::Semibold, color);
        style::rounded_rect(close, 8.0, if over_close { style::BORDER_STRONG } else { style::HOVER });
        style.text_centered("Close", close, 14, Weight::Semibold, style::TEXT);

        // The list of countries, over everything else while it is showing.
        let mut used_click = false;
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
                let place = self.scroll + row;
                let listed = &day.countries[place];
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
        } else if self.combining {
            // The militia that can be combined with, each with its members. One that would make more than a militia can
            // have is dimmed, and does nothing.
            let count = partners.len();
            let rows = count.min(MAX_LIST_ROWS);
            let list = Rect::new(inner_x, combine_row.bottom() + 2.0, inner_w, rows as f32 * LIST_ROW + LIST_PADDING * 2.0);
            if list.contains(mouse) && mouse_wheel().1 != 0.0 {
                self.combine_scroll = if mouse_wheel().1 > 0.0 { self.combine_scroll.saturating_sub(1) } else { self.combine_scroll + 1 };
            }
            self.combine_scroll = self.combine_scroll.min(count - rows);
            style::card(list, 10.0, style::SURFACE);
            style::rounded_rect_lines(list, 10.0, 1.0, style::BORDER_STRONG);
            for row in 0..rows {
                let other = partners[self.combine_scroll + row];
                let fits = unit.members + other.members <= militia::MAX_MEMBERS;
                let rect = Rect::new(list.x + LIST_PADDING, list.y + LIST_PADDING + row as f32 * LIST_ROW, list.w - LIST_PADDING * 2.0, LIST_ROW);
                if fits && rect.contains(mouse) {
                    style::rounded_rect(rect, 6.0, style::HOVER);
                }
                let color = if fits { style::TEXT } else { style::TEXT_MUTED };
                let members = thousands(other.members);
                let members_x = rect.right() - 10.0 - style.measure(&members, 13, Weight::Semibold).width;
                style.text_mid(&members, members_x, rect.center().y, 13, Weight::Semibold, color);
                let mut name = other.title().to_owned();
                while name.chars().count() > 4 && style.measure(&name, 14, Weight::Regular).width > members_x - rect.x - 24.0 {
                    name.pop();
                    name.pop();
                    name.push('…');
                }
                style.text_mid(&name, rect.x + 10.0, rect.center().y, 14, Weight::Regular, color);
                if clicked && fits && rect.contains(mouse) {
                    change = Some(Change::Merge { keep: unit.id, absorb: other.id, regions: (region_of(world, unit), region_of(world, other)) });
                    self.combining = false;
                }
            }
            if self.combine_scroll > 0 {
                draw_triangle(vec2(list.right() - 18.0, list.y + 9.0), vec2(list.right() - 10.0, list.y + 9.0), vec2(list.right() - 14.0, list.y + 4.0), style::TEXT_MUTED);
            }
            if self.combine_scroll + rows < count {
                draw_triangle(vec2(list.right() - 18.0, list.bottom() - 9.0), vec2(list.right() - 10.0, list.bottom() - 9.0), vec2(list.right() - 14.0, list.bottom() - 4.0), style::TEXT_MUTED);
            }
            // A click on the list was for it; a click anywhere else closes it, and goes no further.
            if clicked {
                self.combining = false;
                used_click = true;
            }
        } else if self.marshalling {
            let count = entries.len();
            let rows = count.min(MAX_LIST_ROWS);
            let list = Rect::new(inner_x, army_row.bottom() + 2.0, inner_w, rows as f32 * LIST_ROW + LIST_PADDING * 2.0);
            if list.contains(mouse) && mouse_wheel().1 != 0.0 {
                self.army_scroll = if mouse_wheel().1 > 0.0 { self.army_scroll.saturating_sub(1) } else { self.army_scroll + 1 };
            }
            self.army_scroll = self.army_scroll.min(count - rows);
            style::card(list, 10.0, style::SURFACE);
            style::rounded_rect_lines(list, 10.0, 1.0, style::BORDER_STRONG);
            let mut open = None;
            for row in 0..rows {
                let entry = &entries[self.army_scroll + row];
                let rect = Rect::new(list.x + LIST_PADDING, list.y + LIST_PADDING + row as f32 * LIST_ROW, list.w - LIST_PADDING * 2.0, LIST_ROW);
                if rect.contains(mouse) {
                    style::rounded_rect(rect, 6.0, style::HOVER);
                }
                let (mut text, color) = entry.words(day);
                while text.chars().count() > 4 && style.measure(&text, 13, Weight::Regular).width > rect.w - 20.0 {
                    text.pop();
                    text.pop();
                    text.push('…');
                }
                style.text_mid(&text, rect.x + 10.0, rect.center().y, 13, Weight::Regular, color);
                if clicked && rect.contains(mouse) {
                    match *entry {
                        ArmyEntry::Member(id) => open = Some(id),
                        ArmyEntry::Join(other) => {
                            if let Some(found) = day.militia(other) {
                                change = Some(Change::JoinArmy { unit: unit.id, other, regions: (region_of(world, unit), region_of(world, found)) });
                            }
                        }
                        ArmyEntry::Leave => match spot_apart(world, day, vec2(unit.x, unit.z), &[]) {
                            Some(at) => change = Some(Change::LeaveArmy { unit: unit.id, at }),
                            None => self.error = Some(format!("There is no room near {} for it to stand apart.", unit.title())),
                        },
                        ArmyEntry::BreakUp => change = Some(Change::BreakUpArmy { unit: unit.id, spots: break_up_spots(world, day, unit) }),
                        ArmyEntry::Open => {
                            // The army's popup takes this one's place.
                            self.open_army = unit.army;
                            self.militia = None;
                        }
                    }
                }
            }
            if self.army_scroll > 0 {
                draw_triangle(vec2(list.right() - 18.0, list.y + 9.0), vec2(list.right() - 10.0, list.y + 9.0), vec2(list.right() - 14.0, list.y + 4.0), style::TEXT_MUTED);
            }
            if self.army_scroll + rows < count {
                draw_triangle(vec2(list.right() - 18.0, list.bottom() - 9.0), vec2(list.right() - 10.0, list.bottom() - 9.0), vec2(list.right() - 14.0, list.bottom() - 4.0), style::TEXT_MUTED);
            }
            if clicked {
                self.marshalling = false;
                used_click = true;
            }
            // Another unit of the army takes this one's place in the popup.
            if let Some(id) = open {
                self.militia = Some(id);
                self.split = None;
                self.error = None;
            }
        } else if clicked && over_army {
            self.marshalling = true;
            self.army_scroll = 0;
            self.error = None;
            used_click = true;
        } else if clicked && (over_name || over_title) {
            self.rename = Some((unit.id, if over_title { At::Title } else { At::Row }));
            self.error = None;
            used_click = true;
        } else if clicked && over_country {
            self.choosing = true;
            self.error = None;
            self.scroll = day.countries.iter().position(|c| c.id == unit.country).unwrap_or(0).saturating_sub(MAX_LIST_ROWS - 1);
            used_click = true;
        } else if clicked && over_combine {
            self.combining = true;
            self.combine_scroll = 0;
            self.error = None;
            used_click = true;
        }

        // A click on Disband asks to be sure, and the next one disbands; a click anywhere else takes the question back.
        if clicked && !used_click && over_disband {
            if self.disbanding {
                change = Some(Change::Disband(unit.id));
            }
            self.disbanding = !self.disbanding;
            used_click = true;
        } else if clicked {
            self.disbanding = false;
        }

        // A click on Close, or on the dimmed window outside the card, or Enter, closes the popup.
        let enter = !self.typing && (is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter));
        if change.is_none() && !used_click && ((enter && !listing) || (clicked && (over_close || !card.contains(mouse)))) {
            self.militia = None;
        }
        change
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::Date;

    fn day() -> DaySave {
        let mut day = DaySave::new(Date::FIRST, "Assets/map.nworld");
        day.found_country("Aldoria").unwrap();
        day.found_country("Brevon").unwrap();
        day.add_money(day.countries[0].id, 5_000).unwrap();
        day.found_city("Port Aldor", 0.0, 0.0, None).unwrap();
        day.cities[0].population = 1_000;
        day.raise_militia(day.cities[0].id, 50, vec2(30.0, 0.0)).unwrap();
        day
    }

    #[test]
    fn the_army_list_has_those_in_it_those_that_could_join_and_the_ways_out() {
        use crate::calendar::Date;
        let mut day = DaySave::new(Date::FIRST, "Assets/map.nworld");
        day.found_country("Aldoria").unwrap();
        day.add_money(day.countries[0].id, 100_000).unwrap();
        for (n, size) in [100, 50, 30].into_iter().enumerate() {
            day.found_city(&format!("City {n}"), n as f32 * 900.0, 0.0, None).unwrap();
            day.cities[n].population = 100_000;
            day.raise_militia(day.cities[n].id, size, vec2(n as f32 * 40.0, 300.0)).unwrap();
        }
        let ids: Vec<MilitiaId> = day.militias.iter().map(|m| m.id).collect();
        let [a, b, c] = ids[..] else { panic!() };
        let here = |_: &Militia| Some(1);
        let entries = |day: &DaySave, id| army_entries(day, day.militia(id).unwrap(), &here);
        assert_eq!(entries(&day, a), [ArmyEntry::Join(b), ArmyEntry::Join(c)]);

        let join = Change::JoinArmy { unit: a, other: b, regions: (Some(1), Some(1)) };
        assert_eq!(join.militia(), [a, b]);
        join.apply(&mut day).unwrap();
        assert_eq!(entries(&day, a), [ArmyEntry::Open, ArmyEntry::Member(b), ArmyEntry::Join(c), ArmyEntry::Leave, ArmyEntry::BreakUp]);
        // An army is offered to join once, and not each of its units.
        assert_eq!(entries(&day, c), [ArmyEntry::Join(a)]);

        Change::LeaveArmy { unit: b, at: vec2(500.0, 500.0) }.apply(&mut day).unwrap();
        assert!(!day.in_army(a));
        join.apply(&mut day).unwrap();
        Change::BreakUpArmy { unit: a, spots: Vec::new() }.apply(&mut day).unwrap();
        assert!(!day.in_army(a) && !day.in_army(b));
        // None in another region.
        assert!(army_entries(&day, day.militia(a).unwrap(), &|m| Some(u16::from(m.id == a))).is_empty());
    }

    #[test]
    fn a_click_on_the_name_asks_for_a_rename_once() {
        let mut popup = MilitiaPopup { militia: Some(MilitiaId::new()), ..MilitiaPopup::default() };
        assert_eq!(popup.take_rename(), None);
        let id = MilitiaId::new();
        popup.rename = Some((id, At::Row));
        assert_eq!(popup.take_rename(), Some((id, At::Row)));
        assert_eq!(popup.take_rename(), None, "it is taken");
    }

    #[test]
    fn it_is_closed_until_opened_and_esc_closes_the_list_first() {
        assert!(!MilitiaPopup::default().is_open());
        // (Opening it reads the game's clock, which a test doesn't have, so it is made as open.)
        let mut popup = MilitiaPopup { militia: Some(MilitiaId::new()), choosing: true, ..MilitiaPopup::default() };
        assert!(popup.is_open());
        popup.escape();
        assert!(popup.is_open() && !popup.choosing);
        popup.escape();
        assert!(!popup.is_open());
    }

    #[test]
    fn a_failure_closes_the_list_and_is_kept_to_show() {
        let mut popup = MilitiaPopup { militia: Some(MilitiaId::new()), choosing: true, ..MilitiaPopup::default() };
        popup.fail("no".to_owned());
        assert!(!popup.choosing && popup.error.as_deref() == Some("no"));
    }

    #[test]
    fn a_change_does_what_it_says_to_the_day() {
        let mut day = day();
        let (id, brevon) = (day.militias[0].id, day.countries[1].id);
        Change::Country(id, brevon).apply(&mut day).unwrap();
        assert_eq!(day.militia(id).unwrap().country, brevon);
        assert!(Change::Country(id, CountryId::new()).apply(&mut day).is_err());
        assert!(Change::Country(MilitiaId::new(), brevon).apply(&mut day).is_err(), "it is not there");
    }

    #[test]
    fn disbanding_removes_the_militia_and_asking_twice_is_the_players_to_do() {
        let mut day = day();
        let id = day.militias[0].id;
        assert_eq!(Change::Disband(id).militia(), [id]);
        Change::Disband(id).apply(&mut day).unwrap();
        assert!(day.militias.is_empty());
        assert!(Change::Disband(id).apply(&mut day).is_err(), "it is already gone");

        // Esc takes back the question before it closes the popup.
        let mut popup = MilitiaPopup { militia: Some(MilitiaId::new()), disbanding: true, ..MilitiaPopup::default() };
        popup.escape();
        assert!(popup.is_open() && !popup.disbanding);
        popup.escape();
        assert!(!popup.is_open());
    }
}
