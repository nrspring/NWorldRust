//! For what lies flat on the land, such as streets and roads.
//!
//! The land consists of triangles, so everything on it is cut along their edges. Every piece is
//! exactly in the plane of one triangle then, and no part of the land comes through.
//! `drape.wesl` lifts the pieces up to where the land is.

use bevy::{prelude::*, shader::load_shader_library};

pub struct DrapePlugin;

impl Plugin for DrapePlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "drape.wesl");
    }
}

/// A corner of something flat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    /// A map position.
    pub place: Vec2,
    /// What else a shader has to know there. In between corners, these numbers change evenly.
    pub about: Vec4,
}

/// Cuts a polygon that isn't bent inward along the triangles that the land consists of. Those
/// are the ones from close up, with squares as large as a map pixel.
pub fn drape(polygon: &[Corner]) -> Vec<Vec<Corner>> {
    let mut corners = polygon.to_vec();
    // Seen from above, they have to go around counterclockwise.
    let first = corners[0].place;
    let turns = corners.windows(2);
    let turn: f32 = turns
        .map(|it| (it[0].place - first).perp_dot(it[1].place - first))
        .sum();
    if turn > 0.0 {
        corners.reverse();
    }
    let places = || corners.iter().map(|corner| corner.place);
    let from = places().reduce(Vec2::min).unwrap_or_default();
    let to = places().reduce(Vec2::max).unwrap_or_default();
    let (from, to) = (from.floor().as_ivec2(), to.ceil().as_ivec2());
    let mut pieces = Vec::new();
    for y in from.y..to.y {
        let row = cut(&corners, |place| place.y - y as f32);
        let row = cut(&row, |place| (y + 1) as f32 - place.y);
        for x in from.x..to.x {
            let square = cut(&row, |place| place.x - x as f32);
            let square = cut(&square, |place| (x + 1) as f32 - place.x);
            // The same way as in `tile_mesh` in `surface.rs`.
            let diagonal = |place: Vec2| {
                let share = place - IVec2::new(x, y).as_vec2();
                match (x + y).rem_euclid(2) {
                    0 => share.x - share.y,
                    _ => 1.0 - share.x - share.y,
                }
            };
            pieces.push(cut(&square, diagonal));
            pieces.push(cut(&square, |place| -diagonal(place)));
        }
    }
    pieces.retain(|piece| area(piece) > 1e-5);
    pieces
}

/// The part of a polygon where a number is at least 0 that changes evenly from place to place.
fn cut(polygon: &[Corner], number: impl Fn(Vec2) -> f32) -> Vec<Corner> {
    let mut part = Vec::with_capacity(polygon.len() + 1);
    for (index, corner) in polygon.iter().enumerate() {
        let next = polygon[(index + 1) % polygon.len()];
        let [here, there] = [corner.place, next.place].map(&number);
        if here >= 0.0 {
            part.push(*corner);
        }
        if here * there < 0.0 {
            let share = here / (here - there);
            part.push(Corner {
                place: corner.place.lerp(next.place, share),
                about: corner.about.lerp(next.about, share),
            });
        }
    }
    part
}

pub fn area(polygon: &[Corner]) -> f32 {
    let Some(first) = polygon.first().map(|corner| corner.place) else {
        return 0.0;
    };
    let triangles = polygon.windows(2);
    let areas = triangles.map(|it| (it[0].place - first).perp_dot(it[1].place - first) / 2.0);
    areas.sum::<f32>().abs()
}
