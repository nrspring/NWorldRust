//! A small icon for each kind of unit (militia, soldiers, archers, cavalry), drawn with lines and shapes, for lists of units: a spear
//! for militia, a shield for soldiers, a bow and arrow for archers and a horseshoe for cavalry, each on a rounded badge. This is the
//! game's own drawing, and not part of drawing the map.

use macroquad::prelude::*;
use nworld_view::style;

use crate::militia::Class;

/// How many straight lines an arc is drawn with.
const ARC_STEPS: usize = 14;

/// The color of the icon of `class`.
pub fn color(class: Class) -> Color {
    match class {
        Class::Militia => Color::new(0.82, 0.62, 0.34, 1.0),
        Class::Soldiers => Color::new(0.72, 0.78, 0.88, 1.0),
        Class::Archers => Color::new(0.50, 0.78, 0.46, 1.0),
        Class::Cavalry => Color::new(0.90, 0.50, 0.44, 1.0),
    }
}

/// Draws the icon of `class` on a badge that is `size` pixels across, at `at` (its top left).
pub fn draw(class: Class, at: Vec2, size: f32) {
    let badge = Rect::new(at.x, at.y, size, size);
    style::rounded_rect(badge, size * 0.28, style::HOVER);
    let (middle, unit, color) = (badge.center(), size * 0.5, color(class));
    // A point `x` and `y` of the way from the middle to the edge of the badge, a little inside it.
    let at = |x: f32, y: f32| middle + vec2(x, y) * unit * 0.72;
    let thick = (size * 0.09).max(1.5);
    match class {
        Class::Militia => {
            // A spear on the slant, with its head at the top right.
            let (tail, tip) = (at(-0.8, 0.8), at(0.55, -0.55));
            draw_line(tail.x, tail.y, tip.x, tip.y, thick, color);
            let (along, across) = ((tip - tail).normalize(), (tip - tail).normalize().perp());
            let head = tip + along * unit * 0.34;
            draw_triangle(tip + across * unit * 0.2, tip - across * unit * 0.2, head, color);
        }
        Class::Soldiers => {
            // A shield: square above, pointed below, with a line down it.
            let (left, right) = (at(-0.7, 0.0), at(0.7, 0.0));
            draw_rectangle(left.x, at(0.0, -0.85).y, right.x - left.x, left.y - at(0.0, -0.85).y, color);
            draw_triangle(left, right, at(0.0, 0.95), color);
            let (top, bottom) = (at(0.0, -0.7), at(0.0, 0.6));
            draw_line(top.x, top.y, bottom.x, bottom.y, thick * 0.7, style::HOVER);
        }
        Class::Archers => {
            // A bow, bulging to the right, with its string and an arrow across it.
            let (bow, reach) = (at(-0.45, 0.0), unit * 0.76);
            arc(bow, reach, -62.0, 62.0, thick, color);
            let end = |degrees: f32| bow + vec2(degrees.to_radians().cos(), degrees.to_radians().sin()) * reach;
            let (top, bottom) = (end(-62.0), end(62.0));
            draw_line(top.x, top.y, bottom.x, bottom.y, 1.0, style::TEXT_MUTED);
            let (tail, tip) = (at(-0.75, 0.0), at(0.9, 0.0));
            draw_line(tail.x, tail.y, tip.x, tip.y, thick * 0.7, color);
            draw_triangle(tip + vec2(unit * 0.16, 0.0), tip + vec2(-unit * 0.08, -unit * 0.14), tip + vec2(-unit * 0.08, unit * 0.14), color);
        }
        Class::Cavalry => {
            // A horseshoe, open at the bottom, with its nails.
            let center = at(0.0, 0.1);
            let radius = unit * 0.72 * 0.78;
            arc(center, radius, 125.0, 415.0, thick * 1.5, color);
            for degrees in [200.0f32, 270.0, 340.0] {
                let spot = center + vec2(degrees.to_radians().cos(), degrees.to_radians().sin()) * radius;
                draw_circle(spot.x, spot.y, thick * 0.45, style::HOVER);
            }
        }
    }
}

/// Draws the arc of a circle about `center`, from `from` degrees to `to` degrees (from the east, turning down the screen).
fn arc(center: Vec2, radius: f32, from: f32, to: f32, thickness: f32, color: Color) {
    let point = |degrees: f32| center + vec2(degrees.to_radians().cos(), degrees.to_radians().sin()) * radius;
    for step in 0..ARC_STEPS {
        let (a, b) = (point(from + (to - from) * step as f32 / ARC_STEPS as f32), point(from + (to - from) * (step + 1) as f32 / ARC_STEPS as f32));
        draw_line(a.x, a.y, b.x, b.y, thickness, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_has_a_color_of_its_own() {
        let kinds = [Class::Militia, Class::Soldiers, Class::Archers, Class::Cavalry];
        for (n, a) in kinds.iter().enumerate() {
            assert!(kinds.iter().skip(n + 1).all(|b| color(*a) != color(*b)));
        }
    }
}
