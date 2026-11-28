//! The part of a building's popup for mending it when it has broken down: what that costs, why it can't be done if it can't,
//! and the button.

use macroquad::prelude::*;
use nworld_view::style::{self, Style, Weight};

use crate::day::DaySave;
use crate::failure::Thing;
use crate::hud;
use crate::newsreel::cost_text;

const BUTTON_HEIGHT: f32 = 40.0;
const LINE_HEIGHT: f32 = 17.0;
/// The room above the words, and between them and the button, and under the button.
const GAPS: f32 = 6.0 + 6.0 + 10.0;

/// What is said above the button, each line with its color.
fn lines(style: &Style, day: &DaySave, thing: Thing, width: f32) -> Vec<(String, Color)> {
    let cost = format!("Broken down. Mending it costs {}.", cost_text(&day.mending_cost(thing)));
    let mut lines: Vec<(String, Color)> = hud::wrap(style, &cost, 12, width).into_iter().map(|line| (line, style::TEXT)).collect();
    if let Some(why) = day.mend_problem(thing) {
        lines.extend(hud::wrap(style, &why, 12, width).into_iter().map(|line| (line, style::ERROR)));
    }
    lines
}

/// How tall the part is for `thing`, `width` across.
pub fn height(style: &Style, day: &DaySave, thing: Thing, width: f32) -> f32 {
    GAPS + lines(style, day, thing, width).len() as f32 * LINE_HEIGHT + BUTTON_HEIGHT
}

/// Draws the part in `area`, which is as tall as [`height`] says, and says whether the button was pressed. `clicked` is whether
/// the mouse was clicked this frame.
pub fn draw(style: &Style, day: &DaySave, thing: Thing, area: Rect, clicked: bool) -> bool {
    let mut y = area.y + 6.0;
    for (line, color) in lines(style, day, thing, area.w) {
        style.text(&line, area.x, y + 12.0, 12, Weight::Regular, color);
        y += LINE_HEIGHT;
    }
    let button = Rect::new(area.x, y + 6.0, area.w, BUTTON_HEIGHT);
    let can = day.mend_problem(thing).is_none();
    let over = can && button.contains(Vec2::from(mouse_position()));
    style::rounded_rect(button, 8.0, if !can { style::HOVER } else if over { style::ACCENT_HOVER } else { style::ACCENT });
    style.text_centered("Mend it", button, 14, Weight::Semibold, if can { WHITE } else { style::TEXT_MUTED });
    clicked && over
}
