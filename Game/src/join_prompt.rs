//! The question asked when a militia, or a person, comes up to an army of its country that it stands next to: should it join the army? It
//! says who joins what, and a pair that can't (not in the same region, one in a fort or on a ship) is told why, with no way to say yes.
//! Saying yes moves the one that joins to where the army stands, as an army does; saying no moves nothing. (An army is started from a
//! unit's popup: see [`crate::army`].)

use macroquad::prelude::*;
use nworld_map::world::World;
use nworld_view::style::{self, Style, Weight};

use crate::day::DaySave;
use crate::format::thousands;
use crate::ids::{MilitiaId, PersonId};
use crate::militia_popup::region_of;

const CARD_WIDTH: f32 = 460.0;
const PADDING: f32 = 24.0;
const BUTTON_HEIGHT: f32 = 40.0;
/// How long the popup takes to appear, in seconds.
const FADE_IN: f64 = 0.22;

/// Who joins an army: a unit, or a person, who travels with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Joiner {
    Militia(MilitiaId),
    Person(PersonId),
}

impl From<MilitiaId> for Joiner {
    fn from(id: MilitiaId) -> Self {
        Self::Militia(id)
    }
}

impl From<PersonId> for Joiner {
    fn from(id: PersonId) -> Self {
        Self::Person(id)
    }
}

/// What the player agreed to: the militia that stays (`unit`), the one that joins it (`other`), and the map regions they stand in.
pub type Agreed = (MilitiaId, Joiner, (Option<u16>, Option<u16>));

#[derive(Default)]
pub struct JoinPrompt {
    /// The militia that is joined, and the one that joins it.
    asking: Option<(MilitiaId, Joiner)>,
    /// When the question came up, once it is first drawn.
    opened_at: Option<f64>,
    /// Set when the question has just come up, so the click that did it isn't also an answer.
    fresh: bool,
    /// Why the last try at joining couldn't be done.
    error: Option<String>,
}

impl JoinPrompt {
    pub fn is_open(&self) -> bool {
        self.asking.is_some()
    }

    /// Asks whether `joining`, a militia or a person, should march with the militia `target`.
    pub fn ask(&mut self, target: MilitiaId, joining: impl Into<Joiner>) {
        *self = Self { asking: Some((target, joining.into())), fresh: true, ..Self::default() };
    }

    /// What Esc does: says no.
    pub fn escape(&mut self) {
        self.asking = None;
    }

    /// Shows why they couldn't be put together.
    pub fn fail(&mut self, message: String) {
        self.error = Some(message);
    }

    /// Carries on after they were put together.
    pub fn joined(&mut self) {
        self.asking = None;
    }

    /// Takes the mouse for this frame and draws the question over everything. Returns what the player agreed to, for the caller to do.
    /// A militia that is gone from `day` is not asked about.
    pub fn show(&mut self, style: &Style, day: &DaySave, world: &World) -> Option<Agreed> {
        let (target, joining) = self.asking?;
        let Some(first) = day.militia(target) else {
            self.asking = None;
            return None;
        };
        // Who joins: their name, how many of them there are, where they stand, and why they can't, if they can't.
        let (joining_name, joining_words, there) = match joining {
            Joiner::Militia(id) => {
                let Some(second) = day.militia(id) else {
                    self.asking = None;
                    return None;
                };
                (day.marching_title(id), format!("{} members join {} members", thousands(second.members), thousands(first.members)), region_of(world, second))
            }
            Joiner::Person(id) => {
                let Some(who) = day.person(id) else {
                    self.asking = None;
                    return None;
                };
                (who.name.clone(), format!("{} travels with {} members", who.name, thousands(first.members)), who.position().and_then(|at| world.region_at(at.x, at.y)).map(|r| r.raw()))
            }
        };
        let regions = (region_of(world, first), there);
        let problem = match joining {
            Joiner::Militia(id) => day.join_problem(target, id, regions),
            Joiner::Person(id) => day.join_person_problem(target, id, regions),
        };
        let mouse = Vec2::from(mouse_position());
        let clicked = !std::mem::take(&mut self.fresh) && is_mouse_button_pressed(MouseButton::Left);

        let opened_at = *self.opened_at.get_or_insert_with(get_time);
        let t = (((get_time() - opened_at) / FADE_IN).clamp(0.0, 1.0)) as f32;
        let ease = 1.0 - (1.0 - t) * (1.0 - t);
        let (screen_w, screen_h) = (screen_width(), screen_height());
        draw_rectangle(0.0, 0.0, screen_w, screen_h, Color::new(0.02, 0.03, 0.05, 0.6 * ease));

        let inner_w = CARD_WIDTH - PADDING * 2.0;
        let target_name = day.marching_title(target);
        let note = match joining {
            Joiner::Militia(_) => format!("{joining_name} will stand where {target_name} does, and move with it, as far as the one with the fewest movement points left can go."),
            Joiner::Person(_) => format!("{joining_name} will stand where {target_name} does, and travel with it wherever it goes, at no cost in movement points. They can leave from the army's popup."),
        };
        let note_lines = crate::hud::wrap(style, &note, 13, inner_w);
        let error_lines = problem.as_ref().or(self.error.as_ref()).map_or(Vec::new(), |text| crate::hud::wrap(style, text, 12, inner_w));
        let height = 84.0 + note_lines.len() as f32 * 18.0 + 12.0 + error_lines.len() as f32 * 16.0 + 16.0 + BUTTON_HEIGHT + PADDING;
        let card = Rect::new((screen_w - CARD_WIDTH) * 0.5, (screen_h - height) * 0.5 + (1.0 - ease) * 18.0, CARD_WIDTH, height);
        style::card(card, 18.0, style::PANEL);
        let inner_x = card.x + PADDING;

        // The title, beside a banner on a pole in the country's color, as an army's popup has.
        let badge = Rect::new(card.x + PADDING, card.y + PADDING, 40.0, 40.0);
        style::rounded_rect(badge, 10.0, style::ACCENT_SOFT);
        let c = badge.center();
        draw_line(c.x - 9.0, c.y - 13.0, c.x - 9.0, c.y + 13.0, 2.5, style::ACCENT_HOVER);
        draw_rectangle(c.x - 7.0, c.y - 13.0, 19.0, 17.0, day.country(first.country).map_or(style::TEXT_MUTED, |c| c.color.color()));
        let text_x = badge.right() + 14.0;
        style.text(&format!("Join {target_name}?"), text_x, card.y + PADDING + 17.0, 20, Weight::Semibold, style::TEXT);
        style.text(&joining_words, text_x, card.y + PADDING + 36.0, 12, Weight::Regular, style::TEXT_MUTED);

        let mut y = card.y + 84.0;
        for line in &note_lines {
            style.text(line, inner_x, y, 13, Weight::Regular, style::TEXT);
            y += 18.0;
        }
        y += 12.0;
        for line in &error_lines {
            style.text(line, inner_x, y, 12, Weight::Regular, style::ERROR);
            y += 16.0;
        }

        // Not now and Join, side by side. Join is dimmed when it can't be done, and a click on it does nothing.
        let button_top = card.bottom() - PADDING - BUTTON_HEIGHT;
        let decline = Rect::new(inner_x, button_top, (inner_w - 12.0) * 0.5, BUTTON_HEIGHT);
        let join = Rect::new(decline.right() + 12.0, button_top, decline.w, BUTTON_HEIGHT);
        let (over_decline, over_join) = (decline.contains(mouse), join.contains(mouse));
        style::rounded_rect(decline, 8.0, if over_decline { style::BORDER_STRONG } else { style::HOVER });
        style.text_centered("Not now", decline, 14, Weight::Semibold, style::TEXT);
        let able = problem.is_none();
        style::rounded_rect(join, 8.0, if !able { style::HOVER } else if over_join { style::ACCENT_HOVER } else { style::ACCENT });
        style.text_centered("Join", join, 14, Weight::Semibold, if able { WHITE } else { style::TEXT_MUTED });

        // Only a click on Join goes ahead: no key does it.
        if clicked && over_join && able {
            return Some((target, joining, regions));
        }
        if clicked && (over_decline || !card.contains(mouse)) {
            self.asking = None;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::MilitiaId;

    #[test]
    fn it_is_closed_until_asked_and_esc_says_no() {
        let mut prompt = JoinPrompt::default();
        assert!(!prompt.is_open());
        prompt.ask(MilitiaId::new(), MilitiaId::new());
        assert!(prompt.is_open() && prompt.fresh);
        prompt.fail("no".to_owned());
        assert_eq!(prompt.error.as_deref(), Some("no"));
        prompt.escape();
        assert!(!prompt.is_open());
        prompt.ask(MilitiaId::new(), MilitiaId::new());
        assert!(prompt.error.is_none(), "a new question starts clean");
        prompt.joined();
        assert!(!prompt.is_open());
    }
}
