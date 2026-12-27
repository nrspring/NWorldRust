//! Draws the ground of roads and paths. It lies on top of the land. `drape.rs` says how.

use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    mesh::{Indices, PrimitiveTopology},
    pbr::MaterialPlugin,
    prelude::*,
};

use crate::{
    camera::Viewpoint,
    drape::{Corner, drape},
    map::WorldMap,
    road_course::Waypoint,
    surface::{LandMaterial, MaterialFor, OnMap, show_look},
};

/// Half of how wide they are, in map pixels. `roads.wesl` has the same numbers.
pub const PATH: f32 = 0.15;
pub const ROAD: f32 = 0.24;

/// How far they reach beyond that, because their edges aren't sharp. `roads.wesl` has the same
/// number.
const SOFT: f32 = 0.16;

/// How far the ground reaches under the ends of a bridge, in map pixels.
const UNDER: f32 = 0.2;

pub struct RoadGroundPlugin;

impl Plugin for RoadGroundPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "roads.wesl");
        add_layer::<Paths>(app);
        add_layer::<PavedRoads>(app);
        add_layer::<PlannedRoads>(app);
    }
}

fn add_layer<T: OnMap>(app: &mut App) {
    app.add_plugins(MaterialPlugin::<LandMaterial<T>>::default())
        .init_resource::<MaterialFor<T>>()
        .add_systems(
            Update,
            show_look::<T>
                .in_set(RoadLooks)
                .run_if(resource_exists::<Viewpoint>)
                .run_if(resource_exists::<WorldMap>),
        );
}

/// Keeps the materials up to date. That only has to happen while there are roads, and before they
/// are drawn.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RoadLooks;

/// Paths are above the streets of cities, and paved roads are above paths.
#[derive(Clone, TypePath)]
pub struct Paths;

#[derive(Clone, TypePath)]
pub struct PavedRoads;

/// Those that aren't there yet are above all others.
#[derive(Clone, TypePath)]
pub struct PlannedRoads;

impl OnMap for Paths {
    const SHADER: &str = "roads.wesl";
    const ALPHA: AlphaMode = AlphaMode::Blend;
    const LAYER: f32 = 0.2;
}

impl OnMap for PavedRoads {
    const SHADER: &str = "roads.wesl";
    const ALPHA: AlphaMode = AlphaMode::Blend;
    const LAYER: f32 = 0.4;
}

impl OnMap for PlannedRoads {
    const SHADER: &str = "roads.wesl";
    const ALPHA: AlphaMode = AlphaMode::Blend;
    const LAYER: f32 = 0.6;
}

/// What a road looks like. `roads.wesl` has the same order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finish {
    Dirt,
    Paved,
    /// One that isn't there yet, and one that can't be there or is about to go.
    Planned,
    Crossed,
}

/// What there is to know about a road to draw it.
#[derive(Clone, Copy, Debug)]
pub struct Surface {
    pub is_paved: bool,
    pub finish: Finish,
    /// From 0 to `roads::MOST_WORN`.
    pub wear: u8,
}

/// The mesh for a road along some places. Its origin is `origin`, a map position, at sea level:
/// the graphics card knows how high the land is.
pub fn road_mesh(places: &[Waypoint], surface: Surface, origin: Vec2) -> Mesh {
    let Surface {
        is_paved,
        finish,
        wear,
    } = surface;
    let width = if is_paved { ROAD } else { PATH } + SOFT;
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut asides: Vec<[f32; 2]> = Vec::new();
    let mut normals: Vec<[f32; 2]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    for (polygon, is_bridge) in ribbon(&with_ends_under_bridges(places), width) {
        let code = finish as u32
            + 4 * u32::from(is_paved)
            + 8 * u32::from(is_bridge)
            + 16 * u32::from(wear);
        for piece in drape(&polygon) {
            let first = positions.len() as u32;
            for corner in &piece {
                let Vec2 { x, y } = corner.place - origin;
                positions.push([x, code as f32, y]);
                asides.push(corner.about.xy().to_array());
                normals.push(corner.about.zw().to_array());
            }
            for next in 1..piece.len() as u32 - 1 {
                indices.extend([first, first + next, first + next + 1]);
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, asides)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, normals)
    .with_inserted_indices(Indices::U32(indices))
}

/// The same places, but the ground reaches a little under both ends of a bridge.
fn with_ends_under_bridges(places: &[Waypoint]) -> Vec<Waypoint> {
    let mut found = Vec::with_capacity(places.len() + 4);
    for (index, ends) in places.windows(2).enumerate() {
        let [mut from, to] = [ends[0], ends[1]];
        if !from.is_bridge {
            found.push(from);
            continue;
        }
        // At the edge of a region, the road ends in the middle of a bridge.
        if index > 0 {
            found.push(Waypoint::on_ground(from.place));
            from.place = from.place.move_towards(to.place, UNDER);
        }
        found.push(from);
        if index + 2 < places.len() {
            let place = to.place.move_towards(from.place, UNDER);
            found.push(Waypoint::on_ground(place));
        }
    }
    found.extend(places.last());
    found.dedup_by(|next, last| next.place.distance(last.place) < 1e-3);
    found
}

/// The parts of a road, and whether they are on a bridge. What their corners say is how far they
/// are from the middle of the road, how far beyond its end, and in which direction the edge is
/// that they belong to.
fn ribbon(places: &[Waypoint], width: f32) -> Vec<([Corner; 4], bool)> {
    let count = places.len();
    if count < 2 {
        return Vec::new();
    }
    let ways: Vec<Vec2> = places
        .windows(2)
        .map(|ends| (ends[1].place - ends[0].place).normalize_or_zero())
        .collect();
    // Where it bends, both parts have the same corners.
    let normal = |index: usize| {
        let before = ways[index.saturating_sub(1)].perp();
        let after = ways[index.min(count - 2)].perp();
        let middle = (before + after).normalize_or(after);
        middle / middle.dot(after).max(0.6)
    };
    let corner = |place: Vec2, normal: Vec2, side: f32, beyond: f32| Corner {
        place: place + side * width * normal,
        about: Vec4::new(side * width, beyond, normal.x, normal.y),
    };
    let mut parts = Vec::with_capacity(count + 1);
    for index in 0..count - 1 {
        let [from, to] = [places[index], places[index + 1]];
        let [first, last] = [normal(index), normal(index + 1)];
        let corners = [
            corner(from.place, first, -1.0, 0.0),
            corner(from.place, first, 1.0, 0.0),
            corner(to.place, last, 1.0, 0.0),
            corner(to.place, last, -1.0, 0.0),
        ];
        parts.push((corners, from.is_bridge));
    }
    for (index, way, sign) in [(0, ways[0], -1.0), (count - 1, ways[count - 2], 1.0)] {
        let place = places[index].place;
        let end = place + sign * width * way;
        let normal = way.perp();
        let corners = [
            corner(place, normal, -1.0, 0.0),
            corner(place, normal, 1.0, 0.0),
            corner(end, normal, 1.0, sign * width),
            corner(end, normal, -1.0, sign * width),
        ];
        let is_bridge = if index == 0 {
            places[0].is_bridge
        } else {
            places[count - 2].is_bridge
        };
        parts.push((corners, is_bridge));
    }
    parts
}

#[cfg(test)]
mod tests {
    use bevy::mesh::VertexAttributeValues;

    use super::*;
    use crate::roads::MOST_WORN;

    /// A road to the east with a bridge that is four map pixels long.
    fn with_bridge() -> Vec<Waypoint> {
        let on_ground = |x: f32| Waypoint::on_ground(Vec2::new(x, 5.3));
        let bridge = Waypoint {
            is_bridge: true,
            ..on_ground(12.0)
        };
        vec![
            on_ground(10.0),
            on_ground(11.0),
            bridge,
            on_ground(16.0),
            on_ground(17.0),
        ]
    }

    fn new(is_paved: bool, finish: Finish) -> Surface {
        Surface {
            is_paved,
            finish,
            wear: 0,
        }
    }

    /// The triangles of a mesh, and what the shader gets to know about them.
    fn triangles(mesh: &Mesh) -> Vec<([Vec2; 3], u32)> {
        let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap();
        let positions = positions.as_float3().unwrap();
        let corners: Vec<usize> = mesh.indices().unwrap().iter().collect();
        let triangles = corners.chunks(3).map(|corners| {
            let [a, b, c] = [0, 1, 2].map(|number| positions[corners[number]]);
            assert!(a[1] == b[1] && b[1] == c[1]);
            ([a, b, c].map(|it| Vec2::new(it[0], it[2])), a[1] as u32)
        });
        triangles.collect()
    }

    fn area(triangles: &[([Vec2; 3], u32)]) -> f32 {
        let areas = triangles
            .iter()
            .map(|([a, b, c], _)| (b - a).perp_dot(c - a) / 2.0);
        areas.sum::<f32>().abs()
    }

    #[test]
    fn covers_the_ground_along_the_whole_way() {
        let origin = Vec2::new(12.0, 4.0);
        for is_paved in [false, true] {
            let width = if is_paved { ROAD } else { PATH } + SOFT;
            let mesh = road_mesh(&with_bridge(), new(is_paved, Finish::Paved), origin);
            let all = triangles(&mesh);
            // The graphics card only draws them if they go around the right way.
            assert!(all.iter().all(|(it, _)| {
                let [a, b, c] = it;
                (b - a).perp_dot(c - a) <= 1e-6
            }));
            let expected = (7.0 + 2.0 * width) * 2.0 * width;
            assert!((area(&all) - expected).abs() < 1e-3);

            let code = 1 + 4 * u32::from(is_paved);
            let (bridge, ground): (Vec<_>, Vec<_>) =
                all.into_iter().partition(|(_, it)| *it == code + 8);
            assert!(ground.iter().all(|(_, it)| *it == code));
            let on_bridge = area(&bridge) / (2.0 * width);
            assert!((on_bridge - (4.0 - 2.0 * UNDER)).abs() < 1e-3);
            for corner in bridge.iter().flat_map(|(corners, _)| corners) {
                assert!(
                    ((12.0 + UNDER - 1e-4)..=(16.0 - UNDER + 1e-4)).contains(&(corner + origin).x)
                );
            }
        }
        let worn = Surface {
            wear: MOST_WORN,
            ..new(false, Finish::Dirt)
        };
        let mesh = road_mesh(&with_bridge(), worn, origin);
        let codes = triangles(&mesh).into_iter().map(|it| it.1 - 160);
        assert!(codes.into_iter().all(|it| it == 0 || it == 8));
        let mesh = road_mesh(&with_bridge()[..1], new(false, Finish::Dirt), origin);
        assert!(triangles(&mesh).is_empty());
    }

    #[test]
    fn has_no_gaps_where_it_bends() {
        let places = [(0.0, 0.0), (1.0, 0.0), (1.8, 0.6), (2.0, 1.6)];
        let places = places.map(|(x, y)| Waypoint::on_ground(Vec2::new(x, y)));
        let parts = ribbon(&places, 0.4);
        // Both ends are a bit longer, because they aren't sharp.
        assert_eq!(parts.len(), 3 + 2);
        for ends in parts[..3].windows(2) {
            let [before, after] = [ends[0].0, ends[1].0];
            assert_eq!(
                [before[3], before[2]].map(|it| it.place),
                [after[0].place, after[1].place]
            );
        }
        for corner in parts.iter().flat_map(|(corners, _)| corners) {
            assert!((corner.about.x.abs() - 0.4).abs() < 1e-6);
        }
    }

    #[test]
    fn a_road_can_end_on_a_bridge() {
        let mut places = with_bridge();
        places.truncate(4);
        let found = with_ends_under_bridges(&places);
        assert_eq!(found[found.len() - 1], places[3]);
        assert_eq!(found.iter().filter(|it| it.is_bridge).count(), 1);
        let from_there = with_ends_under_bridges(&with_bridge()[2..]);
        assert_eq!(from_there[0], with_bridge()[2]);
        assert_eq!(from_there[1].place.x, 16.0 - UNDER);
        assert!(!from_there[1].is_bridge);
        let mesh = road_mesh(&places, new(false, Finish::Dirt), Vec2::ZERO);
        let Some(VertexAttributeValues::Float32x2(about)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("the shader needs that");
        };
        let last = about.iter().map(|it| it[1]).fold(0.0, f32::max);
        assert!((last - PATH - SOFT).abs() < 1e-4);
    }
}
