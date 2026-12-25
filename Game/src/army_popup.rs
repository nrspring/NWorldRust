//! The army popup, opened by clicking an army: its name at the top (click it to rename), and under it tabs: what there is to know
//! of the army and the units in it (each with the icon of its kind, and each can be looked at or taken out). Units are not added
//! here: they are moved onto the army on the map (see [`crate::join_prompt`]). At the bottom, a way to break it up.

use macroquad::prelude::*;
use nworld_map::world::World;
use nworld_view::style::{self, Style, Weight};

use crate::day::DaySave;
use crate::format::{money, thousands};
use crate::ids::{ArmyId, MilitiaId};
use crate::militia::Militia;
use crate::militia_popup::{self, Change};
use crate::name_box::{self, At};
use crate::unit_icons;

const CARD_WIDTH: f32 = 420.0;
const PADDING: f32 = 24.0;
const ROW_HEIGHT: f32 = 32.0;
const BUTTON_HEIGHT: f32 = 40.0;
/// Where the tabs are, below the card's top, how tall they are, and where what is under them starts.
const TABS_TOP: f32 = 78.0;
const TABS_HEIGHT: f32 = 32.0;
const CONTENT_TOP: f32 = TABS_TOP + TABS_HEIGHT + 8.0;
/// How many rows the information has, and how many rows of units each list shows before it scrolls. The card is as tall for
/// each tab as for the biggest, so that it doesn't change size when a tab is chosen.
const ROW_COUNT: usize = 5;
const MOST_IN: usize = 6;
/// How big the icon of a unit is, and how far from the left its words start.
const ICON: f32 = 24.0;
const WORDS_X: f32 = ICON + 10.0;
/// How long the popup takes to appear, in seconds.
const FADE_IN: f64 = 0.22;

/// What a line of the list says of the militia: its name, how many it has and what they are.
fn words(unit: &Militia) -> String {
    format!("{} · {} {}", unit.title(), thousands(unit.members), unit.kind_label().to_lowercase())
}

/// The tabs of the popup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    /// What there is to know of the army.
    #[default]
    Overview,
    /// The units in it.
    Units,
    /// The people who travel with it.
    People,
}

#[derive(Default)]
pub struct ArmyPopup {
    /// The tab that is up.
    tab: Tab,
    /// The army being shown, while the popup is up.
    army: Option<ArmyId>,
    opened_at: f64,
    /// Set when the popup has just come up, so the click that did it isn't also a click on the popup.
    fresh: bool,
    /// How far down the list of its units is scrolled.
    scroll: usize,
    /// Set when the name was clicked, to be renamed where it was, until `take_rename` takes it.
    rename: Option<(ArmyId, At)>,
    /// Where the name is at the top, as last drawn, for the box that changes it to go.
    title_box: Rect,
    /// Set while a name is being typed over it, when it takes nothing.
    pub typing: bool,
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
    pub fn take_rename(&mut self) -> Option<(ArmyId, At)> {
        self.rename.take()
    }

    /// The army it is showing, if it is up.
    pub fn showing(&self) -> Option<ArmyId> {
        self.army
    }

    /// Where the textbox for the name goes.
    pub fn name_rect(&self, _at: At) -> Rect {
        self.title_box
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
    /// while it is `covered` by another popup. Returns what the player changed, if they did.
    pub fn show(&mut self, style: &Style, day: &DaySave, world: &World, covered: bool) -> Option<Change> {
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
        let typing = self.typing;
        let mouse = if typing { vec2(f32::MIN, f32::MIN) } else { Vec2::from(mouse_position()) };
        let clicked = !std::mem::take(&mut self.fresh) && is_mouse_button_pressed(MouseButton::Left) && !typing;
        let mut change = None;

        let t = (((get_time() - self.opened_at) / FADE_IN).clamp(0.0, 1.0)) as f32;
        let ease = 1.0 - (1.0 - t) * (1.0 - t);
        let (screen_w, screen_h) = (screen_width(), screen_height());
        draw_rectangle(0.0, 0.0, screen_w, screen_h, Color::new(0.02, 0.03, 0.05, 0.6 * ease));

        let people = day.army_people(id);
        // (With nobody left to show, the People tab is gone.)
        let tab = if self.tab == Tab::People && people.is_empty() { Tab::Overview } else { self.tab };
        let error_height = if self.error.is_some() { 24.0 } else { 0.0 };
        let content_rows = ROW_COUNT.max(MOST_IN);
        let height = CONTENT_TOP + ROW_HEIGHT * content_rows as f32 + 16.0 + error_height + BUTTON_HEIGHT + PADDING;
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
        // The name at the top can be clicked to change it.
        let name = day.army_name(id);
        let (title_box, over_title) = name_box::popup_title(style, &name, badge.right() + 14.0, card.y + PADDING, card.right() - PADDING, mouse);
        self.title_box = title_box;
        style.text(&format!("Army of {} {}", units.len(), if units.len() == 1 { "unit" } else { "units" }), badge.right() + 14.0, card.y + PADDING + 36.0, 12, Weight::Regular, style::TEXT_MUTED);
        if clicked && over_title {
            self.rename = Some((id, At::Title));
        }

        // The tabs, in a row under the title, the one that is up underlined.
        let mut tabs = vec![(Tab::Overview, "Overview".to_owned()), (Tab::Units, format!("Units ({})", units.len()))];
        if !people.is_empty() {
            tabs.push((Tab::People, format!("People ({})", people.len())));
        }
        let strip_y = card.y + TABS_TOP;
        draw_line(inner_x, strip_y + TABS_HEIGHT, inner_x + inner_w, strip_y + TABS_HEIGHT, 1.0, style::BORDER);
        let mut x = inner_x;
        for (which, label) in &tabs {
            let width = style.measure(label, 14, Weight::Semibold).width;
            let button = Rect::new(x - 6.0, strip_y, width + 12.0, TABS_HEIGHT);
            let (up, over) = (*which == tab, button.contains(mouse));
            style.text_mid(label, x, strip_y + TABS_HEIGHT * 0.5 - 1.0, 14, Weight::Semibold, if up { style::TEXT } else if over { style::TEXT } else { style::TEXT_MUTED });
            if up {
                draw_rectangle(button.x, strip_y + TABS_HEIGHT - 2.0, button.w, 2.0, style::ACCENT);
            }
            if clicked && over && !up {
                self.tab = *which;
                self.scroll = 0;
                self.error = None;
            }
            x += width + 28.0;
        }
        let content = Rect::new(inner_x, card.y + CONTENT_TOP, inner_w, ROW_HEIGHT * content_rows as f32);

        match tab {
            Tab::Overview => {
                // What there is to know, a row each.
                let members: u64 = units.iter().map(|m| u64::from(m.members)).sum();
                let upkeep: i64 = units.iter().map(|m| m.upkeep()).sum();
                let values = [
                    ("Country", day.country_name(first.country).to_owned()),
                    ("Members", crate::format::thousands_u64(members)),
                    ("Movement", format!("{} of {} points to march", day.marching_points(first.id), day.marching_daily_points(first.id))),
                    ("Upkeep", format!("{} coins a day", money(upkeep))),
                    ("People", match people.len() {
                        0 => "None travel with it".to_owned(),
                        1 => "1 person travels with it".to_owned(),
                        n => format!("{n} people travel with it"),
                    }),
                ];
                for (k, (label, value)) in values.iter().enumerate() {
                    let row = Rect::new(inner_x, content.y + ROW_HEIGHT * k as f32, inner_w, ROW_HEIGHT);
                    draw_line(inner_x, row.y, inner_x + inner_w, row.y, 1.0, style::BORDER);
                    style.text_mid(label, inner_x, row.center().y, 13, Weight::Regular, style::TEXT_MUTED);
                    style.text_mid(value, row.right() - style.measure(value, 14, Weight::Semibold).width, row.center().y, 14, Weight::Semibold, style::TEXT);
                }
            }
            Tab::People => {
                // The people who travel with it, each with a button that has them leave. The rest of the row does nothing.
                let in_rows = people.len().min(MOST_IN);
                let list = Rect::new(inner_x, content.y, inner_w, ROW_HEIGHT * in_rows as f32);
                self.scroll = scrolled(self.scroll, list, mouse, people.len() - in_rows);
                for (k, person) in people.iter().skip(self.scroll).take(in_rows).enumerate() {
                    let row = Rect::new(inner_x, list.y + ROW_HEIGHT * k as f32, inner_w, ROW_HEIGHT);
                    let leave = Rect::new(row.right() - 70.0, row.y + 5.0, 70.0, row.h - 10.0);
                    let over_leave = leave.contains(mouse);
                    let text = shortened(style, &format!("{} · {}", person.name, person.title), 13, Weight::Regular, row.w - 84.0);
                    style.text_mid(&text, row.x, row.center().y, 13, Weight::Regular, style::TEXT);
                    style::rounded_rect(leave, 6.0, if over_leave { style::BORDER_STRONG } else { style::HOVER });
                    style.text_centered("Leave", leave, 12, Weight::Semibold, if over_leave { style::ERROR } else { style::TEXT });
                    if clicked && over_leave {
                        match militia_popup::spot_apart(world, day, vec2(first.x, first.z), &[]) {
                            Some(at) => {
                                self.error = None;
                                change = Some(Change::LeaveArmyPerson { person: person.id, at });
                            }
                            None => self.error = Some(format!("There is no room near the army for {} to stand apart.", person.name)),
                        }
                    }
                }
                more_marks(list, self.scroll, people.len());
            }
            Tab::Units => {
                // The units in it, each with the icon of its kind and a button that takes it out. The rest of its row looks at it.
                let in_rows = units.len().min(MOST_IN);
                let list = Rect::new(inner_x, content.y, inner_w, ROW_HEIGHT * in_rows as f32);
                self.scroll = scrolled(self.scroll, list, mouse, units.len() - in_rows);
                for (k, unit) in units.iter().skip(self.scroll).take(in_rows).enumerate() {
                    let row = Rect::new(inner_x, list.y + ROW_HEIGHT * k as f32, inner_w, ROW_HEIGHT);
                    // A unit that is the army by itself is not taken out: the army is broken up instead.
                    let can_remove = units.len() > 1;
                    let remove = Rect::new(row.right() - 70.0, row.y + 5.0, 70.0, row.h - 10.0);
                    let over_remove = can_remove && remove.contains(mouse);
                    let over_row = row.contains(mouse) && !over_remove;
                    if over_row {
                        style::rounded_rect(Rect::new(row.x - 8.0, row.y + 1.0, row.w - 66.0, row.h - 2.0), 8.0, style::HOVER);
                    }
                    unit_icons::draw(unit.class(), vec2(row.x, row.center().y - ICON * 0.5), ICON);
                    let text = shortened(style, &words(unit), 13, Weight::Regular, row.w - 84.0 - WORDS_X);
                    style.text_mid(&text, row.x + WORDS_X, row.center().y, 13, Weight::Regular, style::TEXT);
                    if can_remove {
                        style::rounded_rect(remove, 6.0, if over_remove { style::BORDER_STRONG } else { style::HOVER });
                        style.text_centered("Remove", remove, 12, Weight::Semibold, if over_remove { style::ERROR } else { style::TEXT });
                    }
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
            }
        }

        if let Some(error) = &self.error {
            style.text(error, inner_x, content.bottom() + 18.0, 12, Weight::Regular, style::ERROR);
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
    fn a_line_of_the_list_says_the_name_the_members_and_the_kind() {
        let mut day = DaySave::new(Date::FIRST, "Assets/map.nworld");
        day.found_country("Aldoria").unwrap();
        day.add_money(day.countries[0].id, 100_000).unwrap();
        day.found_city("City", 0.0, 0.0, None).unwrap();
        day.cities[0].population = 100_000;
        day.raise_militia(day.cities[0].id, 50, vec2(0.0, 300.0)).unwrap();
        assert!(words(&day.militias[0]).ends_with("50 militia"));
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
        popup.rename = Some((id, At::Row));
        assert_eq!((popup.take_rename(), popup.take_rename()), (Some((id, At::Row)), None));
    }
}
