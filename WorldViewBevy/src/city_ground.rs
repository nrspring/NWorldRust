//! The ground of cities: streets, squares, and what is around the houses. It lies on top of the
//! land without hiding all of it.
//!
//! The land consists of triangles, so all of this is cut along their edges. Every piece is
//! exactly in the plane of one triangle then, and no part of the land comes through.

use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    mesh::{Indices, PrimitiveTopology},
    pbr::MaterialPlugin,
    prelude::*,
};

use crate::{
    Step,
    camera::Viewpoint,
    city_plan::CityPlan,
    city_site::{Quad, heading_of},
    map::WorldMap,
    surface::{LandMaterial, MaterialFor, OnMap, show_look},
};

/// How far everything reaches beyond its edges, because those aren't sharp. In map pixels.
/// The ground around the yards fades out over a longer way. `streets.wesl` has the same numbers.
const SOFT: f32 = 0.16;
const SOFTER: f32 = 0.75;

pub struct CityGroundPlugin;

impl Plugin for CityGroundPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "streets.wesl");
        app.add_plugins(MaterialPlugin::<LandMaterial<Streets>>::default())
            .init_resource::<MaterialFor<Streets>>()
            .add_systems(
                Update,
                show_look::<Streets>
                    .in_set(Step::Show)
                    .run_if(resource_exists::<Viewpoint>)
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

#[derive(Clone, TypePath)]
pub struct Streets;

impl OnMap for Streets {
    const SHADER: &str = "streets.wesl";
    const ALPHA: AlphaMode = AlphaMode::Blend;
}

/// The mesh for the ground of a city of some size. Its origin is the middle of the city, at sea
/// level: the graphics card knows how high the land is.
pub fn ground_mesh(plan: &CityPlan, population: u32) -> Mesh {
    let mut pieces = Pieces::new(plan.middle());
    let yards = plan.yards(population);
    for yard in &yards {
        pieces.add(&yard.ground, yard.paving, Use::Around);
    }
    for yard in &yards {
        pieces.add(&yard.ground, yard.paving, Use::Yard);
    }
    for stretch in plan.stretches(population) {
        let way = stretch.to - stretch.from;
        let width = 2.0 * stretch.half_width;
        let street = Quad {
            middle: stretch.from.midpoint(stretch.to),
            heading: heading_of(way),
            // Where it bends, two parts of it have to overlap.
            size: Vec2::new(width, way.length() + 0.6 * width),
        };
        pieces.add(&street, stretch.paving, Use::Street);
    }
    pieces.into_mesh()
}

/// What a piece of ground is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Use {
    Yard,
    Street,
    /// People also walk around the yards, and little grows there.
    Around,
}

/// A corner of something flat.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Corner {
    /// A map position.
    place: Vec2,
    /// The same place, but from the middle of what it belongs to and along its axes.
    offset: Vec2,
}

/// The corners of a mesh. `streets.wesl` knows what they mean.
struct Pieces {
    middle: Vec2,
    /// In y, there is the paving.
    positions: Vec<[f32; 3]>,
    offsets: Vec<[f32; 2]>,
    /// Half of how wide and how deep the whole thing is. For streets, the width is below 0, and
    /// for the ground around yards, the depth is.
    sizes: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl Pieces {
    fn new(middle: Vec2) -> Self {
        Self {
            middle,
            positions: Vec::new(),
            offsets: Vec::new(),
            sizes: Vec::new(),
            indices: Vec::new(),
        }
    }

    fn add(&mut self, ground: &Quad, paving: f32, used_as: Use) {
        let (signs, soft) = match used_as {
            Use::Yard => (Vec2::ONE, SOFT),
            Use::Street => (Vec2::new(-1.0, 1.0), SOFT),
            Use::Around => (Vec2::new(1.0, -1.0), SOFTER),
        };
        let size = signs * ground.size / 2.0;
        for piece in drape(ground, soft) {
            let first = self.positions.len() as u32;
            for corner in &piece {
                let Vec2 { x, y } = corner.place - self.middle;
                self.positions.push([x, paving, y]);
                self.offsets.push(corner.offset.to_array());
                self.sizes.push(size.to_array());
            }
            for next in 1..piece.len() as u32 - 1 {
                self.indices.extend([first, first + next, first + next + 1]);
            }
        }
    }

    fn into_mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.offsets)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.sizes)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// Cuts a piece of ground, together with its soft edges, along the triangles that the land
/// consists of. Those are the ones from close up, with squares as large as a map pixel.
fn drape(ground: &Quad, soft: f32) -> Vec<Vec<Corner>> {
    let whole = Quad {
        size: ground.size + 2.0 * soft,
        ..*ground
    };
    // Seen from above, they have to go around counterclockwise.
    let signs = [(-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (1.0, -1.0)];
    let mut corners: Vec<Corner> = signs
        .map(|(x, y)| {
            let offset = whole.size / 2.0 * Vec2::new(x, y);
            Corner {
                place: whole.at(offset),
                offset,
            }
        })
        .into();
    let [a, b, c] = [0, 1, 2].map(|number| corners[number].place);
    if (b - a).perp_dot(c - a) > 0.0 {
        corners.reverse();
    }
    let places = || corners.iter().map(|corner| corner.place);
    let from = places()
        .reduce(Vec2::min)
        .unwrap_or_default()
        .floor()
        .as_ivec2();
    let to = places()
        .reduce(Vec2::max)
        .unwrap_or_default()
        .ceil()
        .as_ivec2();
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
                offset: corner.offset.lerp(next.offset, share),
            });
        }
    }
    part
}

fn area(polygon: &[Corner]) -> f32 {
    let Some(first) = polygon.first().map(|corner| corner.place) else {
        return 0.0;
    };
    let triangles = polygon.windows(2);
    let areas = triangles.map(|it| (it[0].place - first).perp_dot(it[1].place - first) / 2.0);
    areas.sum::<f32>().abs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_triangles_of_the_land() {
        let ground = Quad {
            middle: Vec2::new(10.3, 20.6),
            heading: 0.4,
            size: Vec2::new(1.35, 0.95),
        };
        let pieces = drape(&ground, SOFT);
        // Nothing is missing, and nothing is there twice.
        let whole: f32 = pieces.iter().map(|piece| area(piece)).sum();
        let soft = ground.size + 2.0 * SOFT;
        assert!((whole - soft.element_product()).abs() < 1e-3, "{whole}");
        for piece in &pieces {
            let middle = piece.iter().map(|corner| corner.place).sum::<Vec2>() / piece.len() as f32;
            let square = middle.floor();
            let side = |place: Vec2| {
                let share = place - square;
                match (square.x + square.y) as i32 % 2 {
                    0 => share.x - share.y,
                    _ => 1.0 - share.x - share.y,
                }
            };
            for corner in piece {
                let share = corner.place - square;
                assert!(share.min_element() > -1e-4 && share.max_element() < 1.0 + 1e-4);
                assert!(side(corner.place) * side(middle).signum() > -1e-4);
                assert!(ground.at(corner.offset).distance(corner.place) < 1e-4);
            }
            // The graphics card only draws them if they go around the right way.
            let [a, b, c] = [0, 1, 2].map(|number| piece[number].place);
            assert!((b - a).perp_dot(c - a) <= 1e-6);
        }
    }
}
