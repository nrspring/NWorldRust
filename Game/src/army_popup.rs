//! The army popup, opened by clicking an army: what there is to know of it, a way to rename it, the units in it, each of
//! which can be looked at or taken out, the units in its region that can be added to it, and a way to break it up.

use macroquad::prelude::*;
use nworld_map::world::World;
use nworld_view::style::{self, Style, Weight};

use crate::army;
use crate::day::DaySave;
use crate::format::{money, thousands};
use crate::ids::{ArmyId, MilitiaId};
use crate::militia::Militia;
use crate::militia_popup::{self, Change};
use crate::name_box::Place;

const CARD_WIDTH: f32 = 420.0;
const PADDING: f32 = 24.0;
const ROW_HEIGHT: f32 = 32.0;
const BUTTON_HEIGHT: f32 = 40.0;
/// Where the rows start, below the card's top: room for the title.
const ROWS_TOP: f32 = 84.0;
/// How many rows the information has.
const ROW_COUNT: usize = 5;
/// The height of the heading over a list of units.
const HEADING: f32 = 30.0;
/// The most units each list shows before it scrolls.
const MOST_IN: usize = 6;
const MOST_TO_ADD: usize = 4;
/// How long the popup takes to appear, in seconds.
const FADE_IN: f64 = 0.22;

/// The units that can be added to the army with this id, where `region` says which map region a militia is in: those of its
/// country that stand in its region, each other army there among them once, for the unit that stands for it.
pub fn additions(day: &DaySave, army: ArmyId, region: &dyn Fn(&Militia) -> Option<u16>) -> Vec<MilitiaId> {
    let Some(&first) = day.army_units(army).first() else { return Vec::new() };
    day.militias.iter().filter(|m| !army::is_follower(&day.militias, m) && day.join_problem(first.id, m.id, (region(first), region(m))).is_none()).map(|m| m.id).collect()
}

/// What a line of either list says of the militia: its name, how many it has and what they are. One to be added that is an
/// army says how many units come with it.
fn words(day: &DaySave, unit: &Militia, adding: bool) -> String {
    match day.army_id_of(unit.id).filter(|_| adding) {
        Some(army) => format!("{} · {} units", day.army_name(army), day.army_units(army).len()),
        None => format!("{} · {} {}", unit.title(), thousands(unit.members), unit.kind_label().to_lowercase()),
    }
}

#[derive(Default)]
pub struct ArmyPopup {
    /// The army being shown, while the popup is up.
    army: Option<ArmyId>,
    opened_at: f64,
    /// Set when the popup has just come up, so the click that did it isn't also a click on the popup.
    fresh: bool,
    /// How far down the list of its units, and the list of those that can be added, are scrolled.
    scroll: usize,
    add_scroll: usize,
    /// Set when the name was clicked, to be renamed where it was, until `take_rename` takes it.
    rename: Option<(ArmyId, Place)>,
    /// Where the name is at the top and in its row, as last drawn, for the box that changes it to go.
    title_box: Rect,
    row_box: Rect,
    /// Set when one of its units was clicked, to be looked at, until `take_details` takes it.
    details: Option<MilitiaId>,
    /// Why the last change couldn't be made.
    error: Option<String>,
}

impl ArmyPopup {
    pub fn is_open(&self) -> bool {
        self.army.is_some()
    }

    pub fn open(&mut self, army: ArmyId) {
        *self = Self { army: Some(army), opened_at: get_time(), fresh: true, ..Self::default() };
    }

    /// What Esc does.
    pub fn escape(&mut self) {
        self.army = None;
    }

    /// The army whose name was clicked since this was last called, and which of the places it is shown in, if one was.
    pub fn take_rename(&mut self) -> Option<(ArmyId, Place)> {
        self.rename.take()
    }

    /// Where the textbox for the name goes, in `place`.
    pub fn name_rect(&self, place: Place) -> Rect {
        if place == Place::Row { self.row_box } else { self.title_box }
    }

    /// The unit that was clicked since this was last called, if one was. The popup closes when it is, for the unit's own.
    pub fn take_details(&mut self) -> Option<MilitiaId> {
        self.details.take()
    }

    /// Shows why the change that `show` gave couldn't be made.
    pub fn fail(&mut self, message: String) {
        self.error = Some(message);
    }

    /// Takes the mouse for this frame and draws the popup over everything. An army that is no more is not shown. `world` is
    /// the ground a unit taken out can stand on, and the regions the militia are in. It is not drawn, and takes nothing,
    /// while it is `covered` by another popup, and while the player is `typing` a name over it, it is drawn but takes nothing.
    /// Returns what the player changed, if they did.
    pub fn show(&mut self, style: &Style, day: &DaySave, world: &World, covered: bool, typing: bool) -> Option<Change> {
        let id = self.army?;
        let units = day.army_units(id);
        let Some(&first) = units.first() else {
            self.army = None;
            return None;
        };
        if covered {
            return None;
        }
        // While a name is being typed the mouse is for the textbox.
        let mouse = if typing { vec2(f32::MIN, f32::MIN) } else { Vec2::from(mouse_position()) };
        let clicked = is_mouse_button_pressed(MouseButton::Left) && !std::mem::take(&mut self.fresh) && !typing;
        let mut change = None;
        let region = |m: &Militia| militia_popup::region_of(world, m);
        let adds = additions(day, id, &region);

        let t = (((get_time() - self.opened_at) / FADE_IN).clamp(0.0, 1.0)) as f32;
        let ease = 1.0 - (1.0 - t) * (1.0 - t);
        let (screen_w, screen_h) = (screen_width(), screen_height());
        draw_rectangle(0.0, 0.0, screen_w, screen_h, Color::new(0.02, 0.03, 0.05, 0.6 * ease));

        let in_rows = units.len().min(MOST_IN);
        let add_rows = adds.len().clamp(1, MOST_TO_ADD);
        let error_height = if self.error.is_some() { 24.0 } else { 0.0 };
        let height = ROWS_TOP + ROW_HEIGHT * (ROW_COUNT + in_rows + add_rows) as f32 + HEADING * 2.0 + 16.0 + error_height + BUTTON_HEIGHT + PADDING;
        let card = Rect::new((screen_w - CARD_WIDTH) * 0.5, (screen_h - height) * 0.5 + (1.0 - ease) * 18.0, CARD_WIDTH, height);
        style::card(card, 18.0, style::PANEL);
        let inner_x = card.x + PADDING;
        let inner_w = card.w - PADDING * 2.0;

        // The title, beside a banner on a pole in the country's color.
        let country = day.country(first.country);
        let badge = Rect::new(card.x + PADDING, card.y + PADDING, 40.0, 40.0);
        style::rounded_rect(badge, 10.0, style::ACCENT_SOFT);
        let c = badge.center();
        draw_line(c.x - 9.0, c.y - 13.0, c.x - 9.0, c.y + 13.0, 2.5, style::ACCENT_HOVER);
        draw_rectangle(c.x - 7.0, c.y - 13.0, 19.0, 17.0, country.map_or(style::TEXT_MUTED, |c| c.color.color()));
        // The name at the top can be clicked to change it, as the row for it can.
        let name = day.army_name(id);
        let title = Rect::new(badge.right() + 8.0, card.y + PADDING - 2.0, style.measure(&name, 20, Weight::Semibold).width + 12.0, 26.0);
        self.title_box = Rect::new(title.x, title.y, card.right() - PADDING - title.x, title.h);
        let over_title = title.contains(mouse);
        if over_title {
            style::rounded_rect(title, 6.0, style::HOVER);
        }
        style.text(&name, badge.right() + 14.0, card.y + PADDING + 17.0, 20, Weight::Semibold, if over_title { style::ACCENT_HOVER } else { style::TEXT });
        style.text(&format!("Army of {} units", units.len()), badge.right() + 14.0, card.y + PADDING + 36.0, 12, Weight::Regular, style::TEXT_MUTED);

        // What there is to know, a row each.
        let row_at = |k: usize| Rect::new(inner_x, card.y + ROWS_TOP + ROW_HEIGHT * k as f32, inner_w, ROW_HEIGHT);
        let members: u64 = units.iter().map(|m| u64::from(m.members)).sum();
        let upkeep: i64 = units.iter().map(|m| m.upkeep()).sum();
        let values = [
            ("Name", String::new()),
            ("Country", day.country_name(first.country).to_owned()),
            ("Members", crate::format::thousands_u64(members)),
            ("Movement", format!("{} of {} points to march", day.marching_points(first.id), day.marching_daily_points(first.id))),
            ("Upkeep", format!("{} coins a day", money(upkeep))),
        ];
        let name_row = row_at(0);
        let over_name = name_row.contains(mouse);
        self.row_box = Rect::new(name_row.x + 70.0, name_row.y + 2.0, name_row.w - 70.0, name_row.h - 4.0);
        if over_name {
            style::rounded_rect(Rect::new(name_row.x - 8.0, name_row.y + 1.0, name_row.w + 16.0, name_row.h - 2.0), 8.0, style::HOVER);
        }
        for (k, (label, value)) in values.iter().enumerate() {
            let row = row_at(k);
            draw_line(inner_x, row.y, inner_x + inner_w, row.y, 1.0, style::BORDER);
            style.text_mid(label, inner_x, row.center().y, 13, Weight::Regular, style::TEXT_MUTED);
            style.text_mid(value, row.right() - style.measure(value, 14, Weight::Semibold).width, row.center().y, 14, Weight::Semibold, style::TEXT);
        }
        // The name, with "Rename" at the right, and the row is clicked to do it.
        let edit_x = name_row.right() - style.measure("Rename", 12, Weight::Regular).width;
        style.text_mid("Rename", edit_x, name_row.center().y, 12, Weight::Regular, if over_name { style::ACCENT } else { style::TEXT_MUTED });
        let short = shortened(style, &name, 14, Weight::Semibold, edit_x - inner_x - 70.0);
        style.text_mid(&short, edit_x - 12.0 - style.measure(&short, 14, Weight::Semibold).width, name_row.center().y, 14, Weight::Semibold, style::TEXT);
        if clicked && (over_name || over_title) {
            self.rename = Some((id, if over_title { Place::Title } else { Place::Row }));
        }

        // The units in it, each with a button that takes it out. The rest of its row looks at it.
        let mut y = row_at(ROW_COUNT).y;
        heading(style, "Units", inner_x, y, inner_w);
        y += HEADING;
        let list = Rect::new(inner_x, y, inner_w, ROW_HEIGHT * in_rows as f32);
        self.scroll = scrolled(self.scroll, list, mouse, units.len() - in_rows);
        for (k, unit) in units.iter().skip(self.scroll).take(in_rows).enumerate() {
            let row = Rect::new(inner_x, y + ROW_HEIGHT * k as f32, inner_w, ROW_HEIGHT);
            let remove = Rect::new(row.right() - 70.0, row.y + 5.0, 70.0, row.h - 10.0);
            let over_remove = remove.contains(mouse);
            let over_row = row.contains(mouse) && !over_remove;
            if over_row {
                style::rounded_rect(Rect::new(row.x - 8.0, row.y + 1.0, row.w - 66.0, row.h - 2.0), 8.0, style::HOVER);
            }
            let text = shortened(style, &words(day, unit, false), 13, Weight::Regular, row.w - 84.0);
            style.text_mid(&text, row.x, row.center().y, 13, Weight::Regular, style::TEXT);
            style::rounded_rect(remove, 6.0, if over_remove { style::BORDER_STRONG } else { style::HOVER });
            style.text_centered("Remove", remove, 12, Weight::Semibold, if over_remove { style::ERROR } else { style::TEXT });
            if clicked && over_remove {
                match militia_popup::spot_apart(world, day, vec2(unit.x, unit.z), &[]) {
                    Some(at) => {
                        self.error = None;
                        change = Some(Change::LeaveArmy { unit: unit.id, at });
                    }
                    None => self.error = Some(format!("There is no room near {} for it to stand apart.", unit.title())),
                }
            } else if clicked && over_row {
                self.details = Some(unit.id);
                self.army = None;
            }
        }
        more_marks(list, self.scroll, units.len());
        y = list.bottom();

        // Those in its region that can be added.
        heading(style, "Add from this region", inner_x, y, inner_w);
        y += HEADING;
        let list = Rect::new(inner_x, y, inner_w, ROW_HEIGHT * add_rows as f32);
        if adds.is_empty() {
            style.text_mid("No others of this country are here.", inner_x, list.center().y, 13, Weight::Regular, style::TEXT_MUTED);
        } else {
            let shown = adds.len().min(MOST_TO_ADD);
            self.add_scroll = scrolled(self.add_scroll, list, mouse, adds.len() - shown);
            for (k, other) in adds.iter().skip(self.add_scroll).take(shown).filter_map(|&other| day.militia(other)).enumerate() {
                let row = Rect::new(inner_x, y + ROW_HEIGHT * k as f32, inner_w, ROW_HEIGHT);
                if row.contains(mouse) {
                    style::rounded_rect(Rect::new(row.x - 8.0, row.y + 1.0, row.w + 16.0, row.h - 2.0), 8.0, style::HOVER);
                    if clicked {
                        self.error = None;
                        change = Some(Change::JoinArmy { unit: first.id, other: other.id, regions: (region(first), region(other)) });
                    }
                }
                let text = shortened(style, &format!("+ {}", words(day, other, true)), 13, Weight::Regular, row.w - 20.0);
                style.text_mid(&text, row.x, row.center().y, 13, Weight::Regular, style::ACCENT_HOVER);
            }
            more_marks(list, self.add_scroll, adds.len());
        }

        if let Some(error) = &self.error {
            style.text(error, inner_x, list.bottom() + 20.0, 12, Weight::Regular, style::ERROR);
        }

        // The buttons at the bottom: one that breaks the army up, which keeps its units, and one that closes the popup.
        let button_w = (inner_w - 10.0) * 0.5;
        let break_up = Rect::new(inner_x, card.bottom() - PADDING - BUTTON_HEIGHT, button_w, BUTTON_HEIGHT);
        let close = Rect::new(break_up.right() + 10.0, break_up.y, button_w, BUTTON_HEIGHT);
        let (over_break, over_close) = (break_up.contains(mouse), close.contains(mouse));
        style::rounded_rect(break_up, 8.0, if over_break { style::BORDER_STRONG } else { style::HOVER });
        style.text_centered("Break up the army", break_up, 14, Weight::Semibold, style::ERROR);
        style::rounded_rect(close, 8.0, if over_close { style::BORDER_STRONG } else { style::HOVER });
        style.text_centered("Close", close, 14, Weight::Semibold, style::TEXT);
        if clicked && over_break {
            change = Some(Change::BreakUpArmy { unit: first.id, spots: militia_popup::break_up_spots(world, day, first) });
        }

        // A click on Close, or on the dimmed window outside the card, or Enter, closes the popup.
        let enter = !typing && (is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter));
        if change.is_none() && self.rename.is_none() && (enter || (clicked && (over_close || !card.contains(mouse)))) {
            self.army = None;
        }
        change
    }
}

/// `text`, cut short with "…" if it is wider than `room`.
fn shortened(style: &Style, text: &str, size: u16, weight: Weight, room: f32) -> String {
    let mut text = text.to_owned();
    while text.chars().count() > 4 && style.measure(&text, size, weight).width > room {
        text.pop();
        text.pop();
        text.push('…');
    }
    text
}

/// The heading over a list, with a line over it.
fn heading(style: &Style, text: &str, x: f32, y: f32, width: f32) {
    draw_line(x, y + 4.0, x + width, y + 4.0, 1.0, style::BORDER);
    style.text_mid(text, x, y + HEADING * 0.5 + 3.0, 12, Weight::Semibold, style::TEXT_MUTED);
}

/// Where a list that is scrolled to `scroll`, with `most` rows it can scroll by, is scrolled to after this frame's wheel.
fn scrolled(scroll: usize, list: Rect, mouse: Vec2, most: usize) -> usize {
    let wheel = mouse_wheel().1;
    let scroll = if list.contains(mouse) && wheel != 0.0 {
        if wheel > 0.0 { scroll.saturating_sub(1) } else { scroll + 1 }
    } else {
        scroll
    };
    scroll.min(most)
}

/// Small arrows at the right of a list of `count` rows that say there are more above or below.
fn more_marks(list: Rect, scroll: usize, count: usize) {
    let x = list.right() + 10.0;
    if scroll > 0 {
        draw_triangle(vec2(x - 4.0, list.y + 9.0), vec2(x + 4.0, list.y + 9.0), vec2(x, list.y + 4.0), style::TEXT_MUTED);
    }
    if scroll + ((list.h / ROW_HEIGHT).round() as usize) < count {
        draw_triangle(vec2(x - 4.0, list.bottom() - 9.0), vec2(x + 4.0, list.bottom() - 9.0), vec2(x, list.bottom() - 4.0), style::TEXT_MUTED);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::Date;

    #[test]
    fn those_of_its_country_in_its_region_can_be_added_each_other_army_once() {
        let mut day = DaySave::new(Date::FIRST, "Assets/map.nworld");
        day.found_country("Aldoria").unwrap();
        day.add_money(day.countries[0].id, 100_000).unwrap();
        for n in 0..5 {
            day.found_city(&format!("City {n}"), n as f32 * 900.0, 0.0, None).unwrap();
            day.cities[n].population = 100_000;
            day.raise_militia(day.cities[n].id, 50, vec2(n as f32 * 40.0, 300.0)).unwrap();
        }
        let ids: Vec<MilitiaId> = day.militias.iter().map(|m| m.id).collect();
        let [a, b, c, d, e] = ids[..] else { panic!() };
        day.join_army(a, b, (Some(1), Some(1))).unwrap();
        day.join_army(c, d, (Some(1), Some(1))).unwrap();
        let army = day.army_id_of(a).unwrap();

        let here = |_: &Militia| Some(1);
        assert_eq!(additions(&day, army, &here), [c, e], "the other army is offered once");
        assert_eq!(words(&day, day.militia(c).unwrap(), true), format!("{} · 2 units", day.marching_title(c)));
        assert!(words(&day, day.militia(c).unwrap(), false).ends_with("50 militia"));
        // One in another region can't be, and an army that is no more has none to add.
        assert_eq!(additions(&day, army, &|m| Some(if m.id == e { 2 } else { 1 })), [c]);
        assert!(additions(&day, ArmyId::new(), &here).is_empty());
    }

    #[test]
    fn it_is_closed_until_opened_and_esc_closes_it() {
        assert!(!ArmyPopup::default().is_open());
        // (Opening it reads the game's clock, which a test doesn't have, so it is made as open.)
        let mut popup = ArmyPopup { army: Some(ArmyId::new()), ..ArmyPopup::default() };
        assert!(popup.is_open());
        popup.escape();
        assert!(!popup.is_open());
        let id = ArmyId::new();
        popup.rename = Some((id, Place::Row));
        assert_eq!((popup.take_rename(), popup.take_rename()), (Some((id, Place::Row)), None));
    }
}
