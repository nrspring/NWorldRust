//! The gatherer popup, opened by clicking a gatherer: what there is to know of it, and, for a woodcutter or a stonecutter, a button to
//! upgrade it to a sawmill or a quarry. A gatherer belongs to whoever owns the region it stands in, so there is no changing its
//! country here.

use macroquad::prelude::*;
use nworld_view::style::{self, Style, Weight};

use crate::day::DaySave;
use crate::failure::Thing;
use crate::mend_ui;
use crate::ids::GathererId;
use crate::newsreel::cost_text;

const CARD_WIDTH: f32 = 380.0;
const PADDING: f32 = 24.0;
const ROW_HEIGHT: f32 = 36.0;
const BUTTON_HEIGHT: f32 = 40.0;
/// Where the rows start, below the card's top: room for the title.
const ROWS_TOP: f32 = 84.0;
/// How tall the upgrade is: its note, the button, and the room round them.
const UPGRADE_HEIGHT: f32 = 12.0 + 34.0 + 6.0 + BUTTON_HEIGHT;
/// How long the popup takes to appear, in seconds.
const FADE_IN: f64 = 0.22;

/// What the player changed about the gatherer in the popup.
#[derive(Debug, PartialEq)]
pub enum Change {
    /// The gatherer is upgraded to its greater kind.
    Upgrade(GathererId),
    /// The building, which has broken down, is mended.
    Mend(Thing),
}

impl Change {
    /// Does it to `day`. An error says why it can't be done.
    pub fn apply(&self, day: &mut DaySave) -> Result<(), String> {
        match self {
            Self::Mend(thing) => day.mend(*thing),
            Self::Upgrade(id) => day.upgrade_gatherer(*id),
        }
    }
}

#[derive(Default)]
pub struct GathererPopup {
    /// The gatherer being shown, while the popup is up.
    gatherer: Option<GathererId>,
    opened_at: f64,
    /// Set when the popup has just come up, so the click that did it isn't also a click on the popup.
    fresh: bool,
    /// Why it couldn't be mended.
    error: Option<String>,
}

impl GathererPopup {
    pub fn is_open(&self) -> bool {
        self.gatherer.is_some()
    }

    pub fn open(&mut self, gatherer: GathererId) {
        *self = Self { gatherer: Some(gatherer), opened_at: get_time(), fresh: true, error: None };
    }

    /// What Esc does: closes the popup.
    pub fn escape(&mut self) {
        self.gatherer = None;
    }

    /// Shows why the gatherer couldn't be mended.
    pub fn fail(&mut self, message: String) {
        self.error = Some(message);
    }

    /// Takes the mouse and Enter for this frame and draws the popup over everything. A gatherer that is not in `day` is not
    /// shown. Returns what the player changed, if they did: to mend it, or to upgrade it.
    pub fn show(&mut self, style: &Style, day: &DaySave) -> Option<Change> {
        let Some(gatherer) = self.gatherer.and_then(|id| day.gatherer(id)) else {
            self.gatherer = None;
            return None;
        };
        let mouse = Vec2::from(mouse_position());
        let clicked = !std::mem::take(&mut self.fresh) && is_mouse_button_pressed(MouseButton::Left);

        let t = (((get_time() - self.opened_at) / FADE_IN).clamp(0.0, 1.0)) as f32;
        let ease = 1.0 - (1.0 - t) * (1.0 - t);
        let (screen_w, screen_h) = (screen_width(), screen_height());
        draw_rectangle(0.0, 0.0, screen_w, screen_h, Color::new(0.02, 0.03, 0.05, 0.6 * ease));

        let country = day.country(gatherer.country);
        // For a broken one, what mending it costs, with the button that does it.
        let broken = day.broken_building(gatherer.id);
        let mend_height = broken.map_or(0.0, |thing| mend_ui::height(style, day, thing, CARD_WIDTH - PADDING * 2.0));
        let upgrade_height = if gatherer.kind.upgrade().is_some() { UPGRADE_HEIGHT } else { 0.0 };
        let error_height = if self.error.is_some() { 24.0 } else { 0.0 };
        let height = ROWS_TOP + ROW_HEIGHT * 3.0 + upgrade_height + 16.0 + error_height + mend_height + BUTTON_HEIGHT + PADDING;
        let card = Rect::new((screen_w - CARD_WIDTH) * 0.5, (screen_h - height) * 0.5 + (1.0 - ease) * 18.0, CARD_WIDTH, height);
        style::card(card, 18.0, style::PANEL);

        // The title, beside its icon.
        let badge = Rect::new(card.x + PADDING, card.y + PADDING, 40.0, 40.0);
        style::rounded_rect(badge, 10.0, style::ACCENT_SOFT);
        gatherer.kind.draw_icon(badge.center(), 1.5, style::ACCENT_HOVER, style::ACCENT_SOFT);
        let text_x = badge.right() + 14.0;
        style.text(gatherer.kind.label(), text_x, card.y + PADDING + 17.0, 20, Weight::Semibold, style::TEXT);
        style.text(&day.region_label(gatherer.region), text_x, card.y + PADDING + 36.0, 12, Weight::Regular, style::TEXT_MUTED);

        // What there is to know, a row each.
        let inner_x = card.x + PADDING;
        let inner_w = card.w - PADDING * 2.0;
        let rows: Vec<Rect> = (0..3).map(|k| Rect::new(inner_x, card.y + ROWS_TOP + ROW_HEIGHT * k as f32, inner_w, ROW_HEIGHT)).collect();
        for y in [rows[0].y, rows[1].y, rows[2].y, rows[2].bottom()] {
            draw_line(inner_x, y, inner_x + inner_w, y, 1.0, style::BORDER);
        }
        let value_row = |label: &str, value: &str, row: Rect, color: Color, swatch: Option<Color>| {
            style.text_mid(label, inner_x, row.center().y, 13, Weight::Regular, style::TEXT_MUTED);
            let x = row.right() - style.measure(value, 14, Weight::Semibold).width;
            style.text_mid(value, x, row.center().y, 14, Weight::Semibold, color);
            if let Some(swatch) = swatch {
                style::rounded_rect(Rect::new(x - 18.0, row.center().y - 6.0, 12.0, 12.0), 3.0, swatch);
            }
        };
        value_row("Country", country.map_or("an unknown country", |c| c.name.as_str()), rows[0], style::TEXT, country.map(|c| c.color.color()));
        let region = day.region_name(gatherer.region).map_or_else(|| format!("Region {}", gatherer.region & 0x3FFF), str::to_owned);
        value_row("Region", &region, rows[1], style::TEXT, None);
        let (status, status_color) = if broken.is_some() {
            ("Broken down", style::ERROR)
        } else if gatherer.operating {
            ("Operating", style::TEXT)
        } else {
            ("No route to a city", style::ERROR)
        };
        value_row("Status", status, rows[2], status_color, None);

        // Upgrading it, for a kind that has a greater one: what it costs, or why it can't be done, and the button.
        let mut change = None;
        let mut bottom = rows[2].bottom();
        if let Some(to) = gatherer.kind.upgrade() {
            let problem = day.gatherer_upgrade_problem(gatherer.id);
            let upgradable = problem.is_none();
            let note_rect = Rect::new(inner_x, bottom + 12.0, inner_w, 34.0);
            let button = Rect::new(inner_x, note_rect.bottom() + 6.0, inner_w, BUTTON_HEIGHT);
            bottom = button.bottom();
            let note = problem.unwrap_or_else(|| format!("Costs {}.", cost_text(&to.full_cost())));
            for (n, line) in crate::hud::wrap(style, &note, 12, inner_w).iter().take(2).enumerate() {
                style.text_mid(line, note_rect.x, note_rect.y + 9.0 + n as f32 * 15.0, 12, Weight::Regular, style::TEXT_MUTED);
            }
            let over_upgrade = button.contains(mouse) && upgradable;
            style::rounded_rect(button, 8.0, if !upgradable { style::HOVER } else if over_upgrade { style::ACCENT_HOVER } else { style::ACCENT });
            style.text_centered(&format!("Upgrade to {}", to.a_noun()), button, 14, Weight::Semibold, if upgradable { WHITE } else { style::TEXT_MUTED });
            if clicked && over_upgrade {
                self.error = None;
                change = Some(Change::Upgrade(gatherer.id));
            }
        }

        if let Some(error) = &self.error {
            style.text(error, inner_x, bottom + 12.0, 12, Weight::Regular, style::ERROR);
        }

        // The button that closes it.
        let close = Rect::new(inner_x, card.bottom() - PADDING - BUTTON_HEIGHT, inner_w, BUTTON_HEIGHT);
        let over_close = close.contains(mouse);
        style::rounded_rect(close, 8.0, if over_close { style::BORDER_STRONG } else { style::HOVER });
        style.text_centered("Close", close, 14, Weight::Semibold, style::TEXT);
        if let Some(thing) = broken {
            if mend_ui::draw(style, day, thing, Rect::new(inner_x, close.y - mend_height, inner_w, mend_height), clicked) {
                self.error = None;
                change = Some(Change::Mend(thing));
            }
        }

        // A click on the button, or on the dimmed window outside the card, or Enter, closes the popup.
        let enter = is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter);
        if enter || (clicked && (over_close || !card.contains(mouse))) {
            self.gatherer = None;
        }
        change
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_closed_until_opened_and_esc_closes_it() {
        assert!(!GathererPopup::default().is_open());
        // (Opening it reads the game's clock, which a test doesn't have, so it is made as open.)
        let mut popup = GathererPopup { gatherer: Some(GathererId::new()), ..GathererPopup::default() };
        assert!(popup.is_open());
        popup.escape();
        assert!(!popup.is_open());
    }
}
