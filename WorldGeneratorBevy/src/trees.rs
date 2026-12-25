//! Draws the trees of the forests around the camera. Further away, the forests are only a color on
//! the ground.
//!
//! Trees are made in square tiles, like the ground (see `surface.rs`). A tile has a tree in every
//! place where there could be one, all over it. The graphics card looks up in the pictures of
//! the map whether there really is one and what it looks like, and lets the others vanish.
//! Painting a forest therefore never means making a new mesh.

use std::collections::HashMap;

use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    camera::{primitives::Aabb, visibility::NoAutoAabb},
    mesh::{Indices, PrimitiveTopology},
    pbr::MaterialPlugin,
    prelude::*,
};

use crate::{
    camera::{Viewpoint, aim_camera, to_world},
    map::WorldMap,
    paint::mark_place,
    picture::{MapPictures, draw_map},
    surface::{LandMaterial, MaterialFor, OnMap, show_look},
};

/// How many places for a tree there are along one side of a map pixel. `trees.wesl` has the same
/// number.
const PER_PIXEL: u32 = 2;

/// Beyond this distance, in map pixels, there are no trees. They have become so small then that
/// the forest looks the same without them. `trees.wesl` has the same number.
const FARTHEST: f32 = 440.0;

/// Beyond this one, only every fourth tree is left, but that is larger. In `trees.wesl`, they
/// change slowly until there.
const SPARSE: f32 = 170.0;

/// Beyond this one, the trees have a simpler shape.
const SIMPLE: f32 = 60.0;

/// No tree is higher than this, in map pixels.
const TALLEST: f32 = 2.5;

pub struct TreesPlugin;

impl Plugin for TreesPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "trees.wesl");
        app.add_plugins(MaterialPlugin::<LandMaterial<Tree>>::default())
            .init_resource::<MaterialFor<Tree>>()
            .init_resource::<Trees>()
            .add_systems(
                Update,
                (show_look::<Tree>, lay_tiles)
                    .chain()
                    .after(draw_map)
                    .after(aim_camera)
                    .after(mark_place)
                    .run_if(resource_exists::<Viewpoint>)
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

#[derive(Clone, TypePath)]
struct Tree;

impl OnMap for Tree {
    const SHADER: &str = "trees.wesl";
}

/// How detailed the trees on a tile are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Detail {
    Full,
    Simple,
    Sparse,
}

impl Detail {
    /// The length of a side of its tiles, in map pixels.
    const fn width(self) -> u32 {
        match self {
            Self::Full | Self::Simple => 16,
            Self::Sparse => 32,
        }
    }

    /// The shape of a tree is a stack of rings with a number of corners, which ends in a tip.
    /// `trees.wesl` knows how high and how wide they are.
    fn mesh(self) -> Mesh {
        match self {
            Self::Full => tile_mesh(self.width(), 1, &[0, 1, 2, 3, 4], 6),
            Self::Simple => tile_mesh(self.width(), 1, &[2, 3], 5),
            Self::Sparse => tile_mesh(self.width(), 2, &[2, 3], 5),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Tile {
    detail: Detail,
    /// How many tiles of the same size are to the west and to the north of it.
    place: UVec2,
}

impl Tile {
    /// The part of the map that it covers.
    fn area(self) -> Rect {
        let width = self.detail.width();
        URect::from_corners(self.place * width, (self.place + 1) * width).as_rect()
    }

    /// How far it is from the camera.
    fn distance(self, eye: Vec3) -> f32 {
        let area = self.area();
        let nearest = eye.xz().clamp(area.min, area.max);
        eye.distance(Vec3::new(nearest.x, 0.0, nearest.y))
    }
}

/// The meshes for the tiles, and the tiles that there are at the moment.
#[derive(Resource)]
struct Trees {
    meshes: HashMap<Detail, Handle<Mesh>>,
    tiles: HashMap<Tile, Entity>,
    /// The size and the highest place of the map that the tiles were made for.
    map: (Vec2, f32),
}

impl FromWorld for Trees {
    fn from_world(world: &mut World) -> Self {
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        let details = [Detail::Full, Detail::Simple, Detail::Sparse];
        Self {
            meshes: details
                .map(|detail| (detail, meshes.add(detail.mesh())))
                .into(),
            tiles: HashMap::new(),
            map: default(),
        }
    }
}

/// A tile with a tree in every place, or only in every `step`th one in both directions. The
/// trees get their shape in `trees.wesl`: the position of a corner says where the tree stands
/// and which ring it is on, and the normal says in which direction it is from the middle.
fn tile_mesh(width: u32, step: u32, rings: &[u32], corners: u32) -> Mesh {
    /// The number of the ring that is the tip.
    const TIP: f32 = 5.0;

    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut indices = Vec::new();
    let places = (0..width * PER_PIXEL).step_by(step as usize);
    for (x, z) in places
        .clone()
        .flat_map(|z| places.clone().map(move |x| (x, z)))
    {
        let [x, z] = [x, z].map(|place| place as f32 / PER_PIXEL as f32);
        let first = positions.len() as u32;
        for &ring in rings {
            for corner in 0..corners {
                let angle = corner as f32 / corners as f32 * std::f32::consts::TAU;
                positions.push([x, ring as f32, z]);
                normals.push([angle.cos(), 0.0, angle.sin()]);
            }
        }
        let tip = positions.len() as u32;
        positions.push([x, TIP, z]);
        normals.push([0.0, 1.0, 0.0]);
        for corner in 0..corners {
            let next = (corner + 1) % corners;
            for ring in 1..rings.len() as u32 {
                let (lower, upper) = (first + (ring - 1) * corners, first + ring * corners);
                indices.extend([lower + corner, upper + corner, lower + next]);
                indices.extend([lower + next, upper + corner, upper + next]);
            }
            indices.extend([tip - corners + corner, tip, tip - corners + next]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_indices(Indices::U32(indices))
}

/// The tiles around the camera that have trees on them.
fn tiles(map: Vec2, eye: Vec3, has_woods: impl Fn(Rect) -> bool) -> Vec<Tile> {
    let width = Detail::Sparse.width();
    let last = (map / width as f32).ceil().as_uvec2();
    let from = ((eye.xz() - FARTHEST) / width as f32).floor();
    let to = ((eye.xz() + FARTHEST) / width as f32).ceil();
    let from = from.max(Vec2::ZERO).as_uvec2();
    let to = to.max(Vec2::ZERO).as_uvec2().min(last);

    let mut found = Vec::new();
    let mut add = |tile: Tile| {
        if has_woods(tile.area()) {
            found.push(tile);
        }
    };
    for place in (from.y..to.y).flat_map(|y| (from.x..to.x).map(move |x| UVec2::new(x, y))) {
        let tile = Tile {
            detail: Detail::Sparse,
            place,
        };
        let distance = tile.distance(eye);
        if distance > FARTHEST {
            continue;
        }
        if distance > SPARSE {
            add(tile);
            continue;
        }
        for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let tile = Tile {
                detail: Detail::Full,
                place: 2 * place + UVec2::new(x, y),
            };
            let detail = match tile.distance(eye) > SIMPLE {
                true => Detail::Simple,
                false => Detail::Full,
            };
            add(Tile { detail, ..tile });
        }
    }
    found
}

fn lay_tiles(
    viewpoint: Res<Viewpoint>,
    pictures: Res<MapPictures>,
    material: Res<MaterialFor<Tree>>,
    mut trees: ResMut<Trees>,
    mut commands: Commands,
) {
    let map = (viewpoint.map(), pictures.highest);
    let is_new = trees.map != map;
    trees.map = map;
    let (size, highest) = map;
    let wanted = tiles(size, viewpoint.eye(), |area| pictures.has_woods(area));
    let mut before = std::mem::take(&mut trees.tiles);
    // Trees stand on the ground, and that can be anywhere below the highest place.
    let bounds = |width: u32| {
        let width = width as f32;
        Aabb::from_min_max(Vec3::ZERO, Vec3::new(width, highest + TALLEST, width))
    };
    for tile in wanted {
        if let Some(entity) = before.remove(&tile).filter(|_| !is_new) {
            trees.tiles.insert(tile, entity);
            continue;
        }
        let corner = tile.area().min;
        let entity = commands
            .spawn((
                Mesh3d(trees.meshes[&tile.detail].clone()),
                MeshMaterial3d(material.0.clone()),
                Transform::from_translation(to_world(Vec3::new(corner.x, 0.0, corner.y), size)),
                bounds(tile.detail.width()),
                NoAutoAabb,
            ))
            .id();
        trees.tiles.insert(tile, entity);
    }
    for entity in before.into_values() {
        commands.entity(entity).despawn();
    }
}

#[cfg(test)]
mod tests {
    use bevy::mesh::VertexAttributeValues;

    use super::*;

    const MAP: Vec2 = Vec2::new(1000.0, 700.0);

    #[test]
    fn tiles_cover_the_surroundings_exactly_once() {
        for eye in [
            Vec3::new(500.0, 20.0, 350.0),
            Vec3::new(3.0, 5.0, 690.0),
            Vec3::new(-200.0, 90.0, 300.0),
            Vec3::new(500.0, 300.0, 350.0),
        ] {
            let tiles = tiles(MAP, eye, |_| true);
            let at = |place: Vec2| {
                let here = tiles.iter().filter(|tile| {
                    let area = tile.area();
                    place.cmpge(area.min).all() && place.cmplt(area.max).all()
                });
                here.copied().collect::<Vec<_>>()
            };
            for (x, y) in (0..100).flat_map(|x| (0..70).map(move |y| (x, y))) {
                let place = Vec2::new(x as f32, y as f32) * 10.0 + 5.0;
                let distance = eye.distance(Vec3::new(place.x, 0.0, place.y));
                let here = at(place);
                assert!(here.len() <= 1, "{here:?} at {place}");
                let Some(tile) = here.first() else {
                    assert!(distance > FARTHEST, "nothing at {place}");
                    continue;
                };
                // Trees only get simpler where that is allowed.
                let nearest = match tile.detail {
                    Detail::Full => 0.0,
                    Detail::Simple => SIMPLE,
                    Detail::Sparse => SPARSE,
                };
                assert!(distance >= nearest, "{tile:?} at {place}");
            }
        }
        // From very high up, no trees are left.
        assert!(tiles(MAP, Vec3::new(500.0, 500.0, 350.0), |_| true).is_empty());
    }

    #[test]
    fn there_are_only_tiles_where_there_are_woods() {
        let eye = Vec3::new(500.0, 20.0, 350.0);
        assert!(tiles(MAP, eye, |_| false).is_empty());
        let woods = Rect::new(480.0, 330.0, 500.0, 340.0);
        let found = tiles(MAP, eye, |area| !area.intersect(woods).is_empty());
        assert!(!found.is_empty() && found.len() <= 6);
        let reach = |tile: &Tile| !tile.area().intersect(woods).is_empty();
        assert!(found.iter().all(reach));
    }

    #[test]
    fn trees_can_be_seen_from_outside() {
        for (detail, trees) in [
            (Detail::Full, 32 * 32),
            (Detail::Simple, 32 * 32),
            (Detail::Sparse, 32 * 32),
        ] {
            let mesh = detail.mesh();
            let vectors = |attribute| match mesh.attribute(attribute) {
                Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
                _ => panic!("there should be vectors"),
            };
            let positions = vectors(Mesh::ATTRIBUTE_POSITION);
            let normals = vectors(Mesh::ATTRIBUTE_NORMAL);
            let tips = positions.iter().filter(|position| position[1] == 5.0);
            assert_eq!(tips.count(), trees);
            // The shader makes a tree out of this: a cone will do here.
            let corner = |index: usize| {
                let (position, normal) = (Vec3::from(positions[index]), Vec3::from(normals[index]));
                let radius = 0.1 * (6.0 - position.y);
                position + Vec3::new(normal.x, 0.0, normal.z) * radius
            };
            let Some(Indices::U32(indices)) = mesh.indices() else {
                panic!("there should be triangles");
            };
            assert_eq!(indices.len() % 3, 0);
            for triangle in indices.chunks(3) {
                let [a, b, c] = [0, 1, 2].map(|at| corner(triangle[at] as usize));
                let outward = [0, 1, 2]
                    .map(|at| Vec3::from(normals[triangle[at] as usize]))
                    .into_iter()
                    .sum::<Vec3>();
                assert!((b - a).cross(c - a).dot(outward) > 0.0);
            }
        }
    }
}
