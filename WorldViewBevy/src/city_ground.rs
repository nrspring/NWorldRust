//! The ground of cities: streets, squares, and what is around the houses. It lies on top of the
//! land without hiding all of it. `drape.rs` says how.
//!
//! Flat cities also have their roofs there, as on a plan.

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
    drape::{Corner, drape},
    map::WorldMap,
    picture::SUN,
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

/// The roof of a building in a flat city.
#[derive(Clone, Copy, Debug)]
pub struct Roof {
    /// What it covers. The ridge goes from the left to the right.
    pub ground: Quad,
    pub color: Vec3,
}

/// The mesh for the ground of a city of some size, with some roofs on it. Its origin is the middle
/// of the city, at sea level: the graphics card knows how high the land is.
pub fn ground_mesh(plan: &CityPlan, population: u32, roofs: &[Roof]) -> Mesh {
    let mut pieces = Pieces::new(plan.middle());
    let yards = plan.yards(population);
    for yard in &yards {
        pieces.add(&yard.ground, Use::Around, yard.paving, Vec3::ZERO);
    }
    for yard in &yards {
        pieces.add(&yard.ground, Use::Yard, yard.paving, Vec3::ZERO);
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
        pieces.add(&street, Use::Street, stretch.paving, Vec3::ZERO);
    }
    let sun = SUN.xz().normalize();
    for Roof { ground, color } in roofs {
        let [_, front] = ground.axes();
        pieces.add(ground, Use::Roof, front.dot(sun), *color);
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
    Roof,
}

/// The corners of a mesh. `streets.wesl` knows what they mean.
struct Pieces {
    middle: Vec2,
    /// In y, there is the paving. For roofs, it is how much their front faces the sun.
    positions: Vec<[f32; 3]>,
    offsets: Vec<[f32; 2]>,
    /// Half of how wide and how deep the whole thing is. For streets, the width is below 0, for
    /// the ground around yards, the depth is, and for roofs, both are.
    sizes: Vec<[f32; 2]>,
    /// Only roofs have one.
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Pieces {
    fn new(middle: Vec2) -> Self {
        Self {
            middle,
            positions: Vec::new(),
            offsets: Vec::new(),
            sizes: Vec::new(),
            colors: Vec::new(),
            indices: Vec::new(),
        }
    }

    fn add(&mut self, ground: &Quad, used_as: Use, paving: f32, color: Vec3) {
        let (signs, soft) = match used_as {
            Use::Yard => (Vec2::ONE, SOFT),
            Use::Street => (Vec2::new(-1.0, 1.0), SOFT),
            Use::Around => (Vec2::new(1.0, -1.0), SOFTER),
            Use::Roof => (Vec2::NEG_ONE, SOFT),
        };
        let size = signs * ground.size / 2.0;
        for piece in drape_ground(ground, soft) {
            let first = self.positions.len() as u32;
            for corner in &piece {
                let Vec2 { x, y } = corner.place - self.middle;
                self.positions.push([x, paving, y]);
                self.offsets.push(corner.about.xy().to_array());
                self.sizes.push(size.to_array());
                self.colors.push(color.extend(1.0).to_array());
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
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// Cuts a piece of ground, together with its soft edges, along the triangles of the land.
fn drape_ground(ground: &Quad, soft: f32) -> Vec<Vec<Corner>> {
    let whole = Quad {
        size: ground.size + 2.0 * soft,
        ..*ground
    };
    let signs = [(-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (1.0, -1.0)];
    drape(&signs.map(|(x, y)| {
        let offset = whole.size / 2.0 * Vec2::new(x, y);
        Corner {
            place: whole.at(offset),
            // From the middle of what it belongs to and along its axes.
            about: offset.extend(0.0).extend(0.0),
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drape::area;

    #[test]
    fn follows_the_triangles_of_the_land() {
        let ground = Quad {
            middle: Vec2::new(10.3, 20.6),
            heading: 0.4,
            size: Vec2::new(1.35, 0.95),
        };
        let pieces = drape_ground(&ground, SOFT);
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
                assert!(ground.at(corner.about.xy()).distance(corner.place) < 1e-4);
            }
            // The graphics card only draws them if they go around the right way.
            let [a, b, c] = [0, 1, 2].map(|number| piece[number].place);
            assert!((b - a).perp_dot(c - a) <= 1e-6);
        }
    }
}
