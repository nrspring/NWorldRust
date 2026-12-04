//! The notes about what the mouse is over on the map, as labels round it instead of a card beside the mouse: the name (or what
//! it is) in a label of its own on top, and each property in a small label of its own, with its name and its value on one line,
//! spread out round the thing and joined to it by a line. The name is in the big type, and the properties in smaller.
//! This is the game's own drawing, and not part of drawing the map.

use macroquad::prelude::*;
use nworld_map::world::World;
use nworld_view::style::{self, Style, Weight};

use crate::hud::{FOOTER_HEIGHT, HEADER_HEIGHT, MARGIN};
use crate::pieces::Token;
use crate::region_labels;

/// The size of the type of the name, of what a property is called, and of its value.
const TITLE_SIZE: u16 = 17;
const LABEL_SIZE: u16 = 11;
const VALUE_SIZE: u16 = 12;
/// How tall the labels are, how much room there is round the text in a label, and between a property's name and its value.
const TITLE_HEIGHT: f32 = 32.0;
const ROW_HEIGHT: f32 = 26.0;
const TITLE_PAD: f32 = 14.0;
const ROW_PAD: f32 = 10.0;
const ROW_GAP: f32 = 8.0;
/// How far past the edge of the thing, on the screen, the labels stand, and the least and the most the thing is taken to be.
const GAP: f32 = 14.0;
const LEAST_REACH: f32 = 14.0;
const MOST_REACH: f32 = 140.0;
/// The room left between two labels.
const SPACE: f32 = 3.0;
/// The part of a circle, in degrees, the properties are spread along, under the name on top: at most this, and less when there are
/// few of them (so that two are not far apart).
const MOST_SPAN: f32 = 220.0;
const SPAN_EACH: f32 = 80.0;

/// What the labels are round.
#[derive(Clone, Copy, Debug)]
pub enum Anchor {
    /// A thing standing at this place on the map, reaching this many meters out from its middle.
    Ground { at: Vec2, reach: f32 },
    /// The mouse, for a thing that is no more than a place on the ground.
    Mouse,
}

impl Anchor {
    /// The ground a token stands on, as far out as its base reaches.
    pub fn of(token: &Token) -> Self {
        Self::Ground { at: vec2(token.foot.x, token.foot.z), reach: token.look.reach() * token.radius }
    }

    /// Where it is on the screen, and how far out from there it reaches in pixels, as `camera` sees it. `None` if it is out of its sight.
    fn on_screen(self, world: &World, camera: &Camera3D) -> Option<(Vec2, f32)> {
        match self {
            Self::Mouse => Some((Vec2::from(mouse_position()), 6.0)),
            Self::Ground { at, reach } => {
                let middle = region_labels::label_at(world, camera, at)?;
                let edge = region_labels::label_at(world, camera, at + vec2(reach, 0.0))?;
                Some((middle, middle.distance(edge).clamp(LEAST_REACH, MOST_REACH)))
            }
        }
    }
}

/// A note about a thing on the map.
pub struct Tip<'a> {
    pub title: &'a str,
    pub title_color: Color,
    /// A dot of this color before the title, if there is one.
    pub dot: Option<Color>,
    /// What the thing has: each is what it is, its value and the color of the value. A property with no name is its value alone.
    pub rows: Vec<(&'a str, String, Color)>,
}

impl<'a> Tip<'a> {
    /// A note with `title` over `rows`, each a property's name and value.
    pub fn new(title: &'a str, rows: impl IntoIterator<Item = (&'a str, String)>) -> Self {
        Self { title, title_color: style::TEXT, dot: None, rows: rows.into_iter().map(|(label, value)| (label, value, style::TEXT)).collect() }
    }

    /// The same note with its title in `color`.
    pub fn titled_in(mut self, color: Color) -> Self {
        self.title_color = color;
        self
    }

    /// The same note with a dot of `color` before its title.
    pub fn with_dot(mut self, color: Color) -> Self {
        self.dot = Some(color);
        self
    }

    /// The same note with the value of the property at `row` in `color`.
    pub fn colored(mut self, row: usize, color: Color) -> Self {
        if let Some(found) = self.rows.get_mut(row) {
            found.2 = color;
        }
        self
    }

    /// How wide the label of the title is.
    fn title_width(&self, style: &Style) -> f32 {
        let dot = if self.dot.is_some() { 16.0 } else { 0.0 };
        style.measure(self.title, TITLE_SIZE, Weight::Semibold).width + dot + TITLE_PAD * 2.0
    }

    /// How wide the label of the property at `row` is.
    fn row_width(&self, style: &Style, row: usize) -> f32 {
        let (label, value, _) = &self.rows[row];
        let name = if label.is_empty() { 0.0 } else { style.measure(label, LABEL_SIZE, Weight::Regular).width + ROW_GAP };
        name + style.measure(value, VALUE_SIZE, Weight::Semibold).width + ROW_PAD * 2.0
    }

    /// Draws it round `anchor`, as `camera` sees it. If that is out of its sight, it is a card beside the mouse.
    pub fn draw(&self, style: &Style, world: &World, camera: &Camera3D, anchor: Anchor) {
        let Some((at, reach)) = anchor.on_screen(world, camera) else { return self.draw_beside_mouse(style) };
        let bounds = Rect::new(MARGIN, HEADER_HEIGHT + MARGIN, screen_width() - MARGIN * 2.0, screen_height() - FOOTER_HEIGHT - 8.0 - HEADER_HEIGHT - MARGIN);
        let title_size = vec2(self.title_width(style), TITLE_HEIGHT);
        let row_sizes: Vec<Vec2> = (0..self.rows.len()).map(|k| vec2(self.row_width(style, k), ROW_HEIGHT)).collect();
        let (title, rows) = layout(at, reach, title_size, &row_sizes, bounds);

        // Lines to each label first, so that they go under them.
        for rect in std::iter::once(&title).chain(rows.iter()) {
            let joins = vec2(at.x.clamp(rect.x, rect.right()), at.y.clamp(rect.y, rect.bottom()));
            let away = joins - at;
            if away.length() > reach * 0.5 {
                let start = at + away.normalize() * reach * 0.5;
                draw_line(start.x, start.y, joins.x, joins.y, 1.5, style::BORDER_STRONG);
            }
        }
        draw_circle(at.x, at.y, 3.0, style::TEXT);

        style::card(title, 9.0, style::GLASS);
        let mut x = title.x + TITLE_PAD;
        if let Some(dot) = self.dot {
            draw_circle(x + 4.0, title.center().y, 4.0, dot);
            x += 16.0;
        }
        style.text_mid(self.title, x, title.center().y, TITLE_SIZE, Weight::Semibold, self.title_color);

        for ((label, value, color), rect) in self.rows.iter().zip(&rows) {
            style::card(*rect, 8.0, style::GLASS);
            let mut x = rect.x + ROW_PAD;
            if !label.is_empty() {
                style.text_mid(label, x, rect.center().y, LABEL_SIZE, Weight::Regular, style::TEXT_MUTED);
                x += style.measure(label, LABEL_SIZE, Weight::Regular).width + ROW_GAP;
            }
            style.text_mid(value, x, rect.center().y, VALUE_SIZE, Weight::Semibold, *color);
        }
    }

    /// Draws it as a card beside the mouse: the title over a line for each property.
    fn draw_beside_mouse(&self, style: &Style) {
        let label_w = self.rows.iter().map(|(label, _, _)| style.measure(label, 13, Weight::Regular).width).fold(0.0, f32::max);
        let value_w = self.rows.iter().map(|(_, value, _)| style.measure(value, 14, Weight::Semibold).width).fold(0.0, f32::max);
        let width = style.measure(self.title, TITLE_SIZE, Weight::Semibold).width.max(label_w + 18.0 + value_w) + 32.0;
        let height = 16.0 + 24.0 + 12.0 + self.rows.len() as f32 * 22.0 + 6.0;
        let mouse = Vec2::from(mouse_position());
        let panel = Rect::new((mouse.x + 20.0).min(screen_width() - width - MARGIN), (mouse.y + 20.0).min(screen_height() - height - FOOTER_HEIGHT - 8.0), width, height);
        style::card(panel, 10.0, style::GLASS);
        style.text_mid(self.title, panel.x + 16.0, panel.y + 28.0, TITLE_SIZE, Weight::Semibold, self.title_color);
        draw_line(panel.x + 16.0, panel.y + 42.0, panel.right() - 16.0, panel.y + 42.0, 1.0, style::BORDER);
        for (k, (label, value, color)) in self.rows.iter().enumerate() {
            let y = panel.y + 16.0 + 24.0 + 12.0 + 11.0 + 22.0 * k as f32;
            style.text_mid(label, panel.x + 16.0, y, 13, Weight::Regular, style::TEXT_MUTED);
            let value_x = panel.right() - 16.0 - style.measure(value, 14, Weight::Semibold).width;
            style.text_mid(value, value_x, y, 14, Weight::Semibold, *color);
        }
    }
}

/// Where the labels go for a thing at `at` on the screen reaching `reach` pixels out: the one with the title, which is
/// `title` big, straight over it, and one `rows[k]` big for each property, along the part of a circle under and beside it, the first
/// at the left. None goes outside `bounds`, and none over another, if there is room for that.
fn layout(at: Vec2, reach: f32, title: Vec2, rows: &[Vec2], bounds: Rect) -> (Rect, Vec<Rect>) {
    let ring = reach + GAP;
    let keep = |r: Rect| Rect::new(r.x.clamp(bounds.x, (bounds.right() - r.w).max(bounds.x)), r.y.clamp(bounds.y, (bounds.bottom() - r.h).max(bounds.y)), r.w, r.h);
    let title = keep(Rect::new(at.x - title.x * 0.5, at.y - ring - title.y, title.x, title.y));

    let span = (SPAN_EACH * rows.len() as f32).min(MOST_SPAN);
    let mut placed: Vec<Rect> = Vec::with_capacity(rows.len());
    for (k, size) in rows.iter().enumerate() {
        // Degrees from the east, turning down the screen: 90 is straight down. They go from the left, round the bottom, to the right.
        let degrees = 90.0 + span * 0.5 - span * (k as f32 + 0.5) / rows.len() as f32;
        let way = vec2(degrees.to_radians().cos(), degrees.to_radians().sin());
        let spot = at + way * ring;
        let mut rect = keep(Rect::new(spot.x + way.x * size.x * 0.5 - size.x * 0.5, spot.y + way.y * size.y * 0.5 - size.y * 0.5, size.x, size.y));
        // Out from under any label before it: down if it is on the lower side, and otherwise up.
        for _ in 0..rows.len() + 1 {
            let Some(over) = std::iter::once(&title).chain(placed.iter()).find(|other| overlaps(&rect, other)) else { break };
            let push = if way.y >= 0.0 { over.bottom() + SPACE - rect.y } else { over.y - SPACE - rect.bottom() };
            rect = keep(Rect::new(rect.x, rect.y + push, rect.w, rect.h));
        }
        placed.push(rect);
    }
    (title, placed)
}

/// Whether `a` and `b` are over each other, or closer than the room that is left between labels.
fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x < b.right() + SPACE && b.x < a.right() + SPACE && a.y < b.bottom() + SPACE && b.y < a.bottom() + SPACE
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOUNDS: Rect = Rect { x: 16.0, y: 64.0, w: 1_200.0, h: 600.0 };

    fn clear_of_each_other(title: &Rect, rows: &[Rect]) -> bool {
        let all: Vec<&Rect> = std::iter::once(title).chain(rows.iter()).collect();
        all.iter().enumerate().all(|(a, one)| all.iter().skip(a + 1).all(|other| !one.overlaps(other)))
    }

    #[test]
    fn the_title_is_over_the_thing_and_the_first_property_is_left_of_the_last() {
        let at = vec2(600.0, 360.0);
        let (title, rows) = layout(at, 30.0, vec2(120.0, 32.0), &[vec2(130.0, 26.0), vec2(120.0, 26.0)], BOUNDS);
        assert!(title.bottom() < at.y - 30.0 && (title.center().x - at.x).abs() < 1.0);
        assert!(rows[0].center().x < at.x && rows[1].center().x > at.x, "left to right");
        assert!(rows.iter().all(|r| r.y > at.y - 30.0), "they are beside it and under it");
    }

    #[test]
    fn however_many_properties_there_are_none_covers_another_or_the_thing() {
        let at = vec2(600.0, 360.0);
        for count in 1..=8 {
            let sizes: Vec<Vec2> = (0..count).map(|k| vec2(110.0 + 15.0 * k as f32, 26.0)).collect();
            let (title, rows) = layout(at, 30.0, vec2(120.0, 32.0), &sizes, BOUNDS);
            assert!(clear_of_each_other(&title, &rows), "{count} properties overlap: {rows:?}");
            let thing = Rect::new(at.x - 20.0, at.y - 20.0, 40.0, 40.0);
            assert!(!thing.overlaps(&title) && rows.iter().all(|r| !thing.overlaps(r)), "{count} properties cover the thing");
        }
    }

    #[test]
    fn near_an_edge_the_labels_stay_on_the_screen() {
        for at in [vec2(20.0, 70.0), vec2(1_210.0, 660.0), vec2(600.0, 70.0), vec2(20.0, 660.0)] {
            let (title, rows) = layout(at, 30.0, vec2(120.0, 32.0), &[vec2(130.0, 26.0), vec2(120.0, 26.0), vec2(140.0, 26.0)], BOUNDS);
            for r in std::iter::once(&title).chain(rows.iter()) {
                assert!(r.x >= BOUNDS.x - 0.01 && r.y >= BOUNDS.y - 0.01 && r.right() <= BOUNDS.right() + 0.01 && r.bottom() <= BOUNDS.bottom() + 0.01, "{r:?} is off the screen at {at}");
            }
        }
    }
}
