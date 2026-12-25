//! The question asked when a militia is moved onto a training building (a barracks, an archery range or a stable) that it stands next to:
//! should it be trained there? It says what training costs and what the country has, and a country that can't pay (or a building that
//! can't train it) is told why, with no way to say yes. The militia does not move, whatever the answer.

use macroquad::prelude::*;
use nworld_map::world::World;
use nworld_view::style::{self, Style, Weight};

use crate::country::resource_name;
use crate::day::DaySave;
use crate::format::{money, thousands, thousands_u64};
use crate::ids::{BarracksId, MilitiaId};

const CARD_WIDTH: f32 = 460.0;
const PADDING: f32 = 24.0;
const BUTTON_HEIGHT: f32 = 40.0;
const ROW_HEIGHT: f32 = 28.0;
/// How long the popup takes to appear, in seconds.
const FADE_IN: f64 = 0.22;

/// What the player agreed to: the building, the militia, and the number of the map region the militia stands in.
pub type Agreed = (BarracksId, MilitiaId, Option<u16>);

#[derive(Default)]
pub struct TrainPrompt {
    /// The building and the militia being asked about.
    asking: Option<(BarracksId, MilitiaId)>,
    /// When the question came up, once it is first drawn.
    opened_at: Option<f64>,
    /// Set when the question has just come up, so the click that did it isn't also an answer.
    fresh: bool,
    /// Why the last try at training couldn't be done.
    error: Option<String>,
}

impl TrainPrompt {
    pub fn is_open(&self) -> bool {
        self.asking.is_some()
    }

    /// Asks whether the militia should be trained at the building.
    pub fn ask(&mut self, barracks: BarracksId, militia: MilitiaId) {
        *self = Self { asking: Some((barracks, militia)), fresh: true, ..Self::default() };
    }

    /// What Esc does: says no.
    pub fn escape(&mut self) {
        self.asking = None;
    }

    /// Shows why the militia couldn't be trained.
    pub fn fail(&mut self, message: String) {
        self.error = Some(message);
    }

    /// Carries on after the militia was trained.
    pub fn trained(&mut self) {
        self.asking = None;
    }

    /// Takes the mouse for this frame and draws the question over everything. Returns what the player agreed to, for the caller to do.
    /// A building or a militia that is gone from `day` is not asked about.
    pub fn show(&mut self, style: &Style, day: &DaySave, world: &World) -> Option<Agreed> {
        let (barracks, militia) = self.asking?;
        let (Some(yard), Some(unit)) = (day.find_barracks(barracks), day.militia(militia)) else {
            self.asking = None;
            return None;
        };
        let region = world.region_at(unit.x, unit.z).map(|r| r.raw());
        let problem = day.train_problem(barracks, militia, region);
        let mouse = Vec2::from(mouse_position());
        let clicked = !std::mem::take(&mut self.fresh) && is_mouse_button_pressed(MouseButton::Left);

        let opened_at = *self.opened_at.get_or_insert_with(get_time);
        let t = (((get_time() - opened_at) / FADE_IN).clamp(0.0, 1.0)) as f32;
        let ease = 1.0 - (1.0 - t) * (1.0 - t);
        let (screen_w, screen_h) = (screen_width(), screen_height());
        draw_rectangle(0.0, 0.0, screen_w, screen_h, Color::new(0.02, 0.03, 0.05, 0.6 * ease));

        let inner_w = CARD_WIDTH - PADDING * 2.0;
        let error_lines = problem.as_ref().or(self.error.as_ref()).map_or(Vec::new(), |text| crate::hud::wrap(style, text, 12, inner_w));
        let height = 84.0 + ROW_HEIGHT * 3.0 + 8.0 + error_lines.len() as f32 * 16.0 + 16.0 + BUTTON_HEIGHT + PADDING;
        let card = Rect::new((screen_w - CARD_WIDTH) * 0.5, (screen_h - height) * 0.5 + (1.0 - ease) * 18.0, CARD_WIDTH, height);
        style::card(card, 18.0, style::PANEL);
        let inner_x = card.x + PADDING;

        let badge = Rect::new(card.x + PADDING, card.y + PADDING, 40.0, 40.0);
        style::rounded_rect(badge, 10.0, style::ACCENT_SOFT);
        crate::barracks::draw_icon(yard.kind, badge.center(), 1.5, style::ACCENT_HOVER, style::ACCENT_SOFT);
        let text_x = badge.right() + 14.0;
        style.text(&format!("Train {}?", unit.title()), text_x, card.y + PADDING + 17.0, 20, Weight::Semibold, style::TEXT);
        style.text(&format!("{} members become {} at this {}.", thousands(unit.members), yard.kind.trains_into(), yard.kind.noun()), text_x, card.y + PADDING + 36.0, 12, Weight::Regular, style::TEXT_MUTED);

        // What it costs, and what the country has, a row each.
        let country = day.player_country();
        let resource = yard.kind.training_resource();
        let rows = [
            ("Coins".to_owned(), money(yard.kind.training_coins(unit.members)), country.map(|c| money(c.money))),
            (crate::format::capitalized(resource_name(resource)), thousands_u64(yard.kind.training_materials(unit.members)), country.map(|c| thousands_u64(c.stock.get(resource)))),
        ];
        let top = card.y + 84.0;
        style.text_mid("Costs", inner_x + 130.0, top + ROW_HEIGHT * 0.5, 12, Weight::Semibold, style::TEXT_MUTED);
        style.text_mid("You have", inner_x + 260.0, top + ROW_HEIGHT * 0.5, 12, Weight::Semibold, style::TEXT_MUTED);
        for (n, (label, cost, have)) in rows.iter().enumerate() {
            let y = top + ROW_HEIGHT * (n as f32 + 1.5);
            style.text_mid(label, inner_x, y, 14, Weight::Regular, style::TEXT_MUTED);
            style.text_mid(cost, inner_x + 130.0, y, 14, Weight::Semibold, style::TEXT);
            style.text_mid(have.as_deref().unwrap_or("None"), inner_x + 260.0, y, 14, Weight::Regular, style::TEXT);
        }
        let mut y = top + ROW_HEIGHT * 3.0 + 12.0;
        for line in &error_lines {
            style.text(line, inner_x, y, 12, Weight::Regular, style::ERROR);
            y += 16.0;
        }

        // Not now and Train, side by side. Train is dimmed when it can't be done, and a click on it does nothing.
        let button_top = card.bottom() - PADDING - BUTTON_HEIGHT;
        let decline = Rect::new(inner_x, button_top, (inner_w - 12.0) * 0.5, BUTTON_HEIGHT);
        let train = Rect::new(decline.right() + 12.0, button_top, decline.w, BUTTON_HEIGHT);
        let (over_decline, over_train) = (decline.contains(mouse), train.contains(mouse));
        style::rounded_rect(decline, 8.0, if over_decline { style::BORDER_STRONG } else { style::HOVER });
        style.text_centered("Not now", decline, 14, Weight::Semibold, style::TEXT);
        let able = problem.is_none();
        style::rounded_rect(train, 8.0, if !able { style::HOVER } else if over_train { style::ACCENT_HOVER } else { style::ACCENT });
        style.text_centered("Train", train, 14, Weight::Semibold, if able { WHITE } else { style::TEXT_MUTED });

        // Only a click on Train goes ahead: no key does it.
        if clicked && over_train && able {
            return Some((barracks, militia, region));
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

    #[test]
    fn it_is_closed_until_asked_and_esc_says_no() {
        let mut prompt = TrainPrompt::default();
        assert!(!prompt.is_open());
        // (Asking reads nothing of the game's clock, which a test doesn't have, so it can be done here.)
        prompt.ask(BarracksId::new(), MilitiaId::new());
        assert!(prompt.is_open() && prompt.fresh);
        prompt.fail("no".to_owned());
        assert_eq!(prompt.error.as_deref(), Some("no"));
        prompt.escape();
        assert!(!prompt.is_open());
        prompt.ask(BarracksId::new(), MilitiaId::new());
        assert!(prompt.error.is_none(), "a new question starts clean");
        prompt.trained();
        assert!(!prompt.is_open());
    }
}
