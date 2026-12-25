//! Draws the `WorldMap` as a landscape. One map pixel is one world unit.
//!
//! The center of the map is the world origin, east is +X and south is +Z.
//!
//! The ground is made of square tiles that all have the same number of squares. Close to the
//! camera they are small, and further away they get larger and larger, so that even the
//! largest map only takes a few hundred of them. The graphics card gives them their heights,
//! which it finds in a picture. Changing the map therefore never means making a new mesh.

use std::collections::{HashMap, HashSet};

use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    camera::{primitives::Aabb, visibility::NoAutoAabb},
    mesh::{Indices, PrimitiveTopology},
    pbr::{Material, MaterialPlugin},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};

use crate::{
    brush::{Brush, Shape},
    camera::{Viewpoint, aim_camera, to_world},
    map::{Depth, Layer, Surface, Terrain, WorldMap},
    paint::{BrushMark, mark_brush},
    picture::{
        DEEP_FRESH_WATER, DEEP_FROM, MapPictures, SHADE, SNOW, SUN, draw_map, snow_line,
        step_height,
    },
    sky::{Air, linear, linear_color, shader_path},
};

/// How many squares a tile has from one side to the other. `surface.wesl` has the same number.
/// The smallest ones are as large as a map pixel.
const SQUARES: u32 = 32;

/// How far away the smallest tiles are used, in map pixels. The next larger ones are used up to
/// twice as far, and so on. `surface.wesl` has the same number.
///
/// Neighboring tiles only fit together if this is several times as much as a tile is wide.
const NEAR: f32 = 200.0;

/// How far the walls at the edges of the map go down below the sea, in map pixels.
/// `surface.wesl` has the same number.
const WALL: f32 = 0.2;

/// How much of its color shows under the brush.
const TINT: f32 = 0.45;

pub struct SurfacePlugin;

impl Plugin for SurfacePlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "surface.wesl");
        app.add_plugins(MaterialPlugin::<SurfaceMaterial>::default())
            .init_resource::<Ground>()
            .add_systems(
                Update,
                (show_look, lay_tiles)
                    .chain()
                    .after(draw_map)
                    .after(aim_camera)
                    .after(mark_brush)
                    .run_if(resource_exists::<Viewpoint>)
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

/// The same as in `surface.wesl`.
#[derive(Clone, Copy, PartialEq, ShaderType)]
struct Look {
    air: Air,
    sun: Vec3,
    shade: f32,
    size: Vec2,
    step_height: f32,
    snow_line: f32,
    brush_center: Vec2,
    brush_reach: f32,
    brush_square: f32,
    brush_color: Vec4,
    deep: Vec3,
    shallow: Vec3,
    lowland: Vec3,
    hills: Vec3,
    mountains: Vec3,
    snow: Vec3,
    deep_from: f32,
    fresh: Vec3,
    deep_fresh: Vec3,
}

impl Look {
    fn new(viewpoint: &Viewpoint, brush: &Brush, mark: BrushMark) -> Self {
        let map = viewpoint.map();
        let from_picture = |color: Vec3| {
            let [red, green, blue] = color.to_array().map(|part| part as u8);
            linear(Color::srgb_u8(red, green, blue))
        };
        let (brush_center, brush_reach) = match mark.0 {
            Some(center) => (center, brush.width as f32 / 2.0),
            None => (Vec2::ZERO, 0.0),
        };
        Self {
            air: Air::new(map, viewpoint.tilt(), viewpoint.distance()),
            sun: SUN,
            shade: SHADE,
            size: map,
            step_height: step_height(),
            snow_line: snow_line(map),
            brush_center,
            brush_reach,
            brush_square: match brush.shape {
                Shape::Round => 0.0,
                Shape::Square => 1.0,
            },
            brush_color: match painted(brush) {
                Some(terrain) => linear_color(terrain).extend(TINT),
                None => Vec4::ZERO,
            },
            deep: linear_color(Terrain::DeepWater),
            shallow: linear_color(Terrain::ShallowWater),
            lowland: linear_color(Terrain::Lowland),
            hills: linear_color(Terrain::Hills),
            mountains: linear_color(Terrain::Mountains),
            snow: from_picture(SNOW),
            deep_from: DEEP_FROM,
            fresh: linear_color(Terrain::FreshWater),
            deep_fresh: from_picture(DEEP_FRESH_WATER),
        }
    }
}

/// What the brush turns the map into, unless that is different everywhere.
fn painted(brush: &Brush) -> Option<Terrain> {
    match (brush.layer, brush.surface, brush.depth) {
        (Layer::Surface, Surface::Land, _) => Some(Terrain::Lowland),
        (Layer::Surface, Surface::Water, _) => Some(Terrain::DeepWater),
        (Layer::Depth, _, Depth::Shallow) => Some(Terrain::ShallowWater),
        (Layer::Depth, _, Depth::Deep) => Some(Terrain::DeepWater),
        (Layer::Surface, Surface::Generated, _) | (Layer::Depth, _, Depth::ByDistance) => None,
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct SurfaceMaterial {
    #[uniform(0)]
    look: Look,
    #[texture(1)]
    #[sampler(2)]
    colors: Handle<Image>,
    #[texture(3, sample_type = "u_int")]
    ground: Handle<Image>,
    #[texture(4)]
    fresh: Handle<Image>,
}

impl Material for SurfaceMaterial {
    fn vertex_shader() -> ShaderRef {
        shader_path("surface.wesl")
    }

    fn fragment_shader() -> ShaderRef {
        shader_path("surface.wesl")
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// What all tiles share, and the tiles that there are at the moment.
#[derive(Resource)]
struct Ground {
    mesh: Handle<Mesh>,
    material: Handle<SurfaceMaterial>,
    tiles: HashMap<Tile, Entity>,
    /// The size and the highest place of the map that the tiles were made for.
    map: (Vec2, f32),
}

impl FromWorld for Ground {
    fn from_world(world: &mut World) -> Self {
        Self {
            mesh: world.resource_mut::<Assets<Mesh>>().add(tile_mesh()),
            // It is there as soon as there is a map.
            material: Handle::default(),
            tiles: HashMap::new(),
            map: default(),
        }
    }
}

/// A flat square with a side of 1.
fn tile_mesh() -> Mesh {
    let corners = SQUARES + 1;
    let positions: Vec<[f32; 3]> = (0..corners * corners)
        .map(|index| {
            let share = |number: u32| number as f32 / SQUARES as f32;
            [share(index % corners), 0.0, share(index / corners)]
        })
        .collect();
    let indices = (0..SQUARES * SQUARES)
        .flat_map(|index| {
            let first = index / SQUARES * corners + index % SQUARES;
            let [east, south, both] = [first + 1, first + corners, first + corners + 1];
            // The squares are cut in turns along one diagonal and the other.
            if (index / SQUARES + index).is_multiple_of(2) {
                [first, south, both, first, both, east]
            } else {
                [first, south, east, east, south, both]
            }
        })
        .collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_indices(Indices::U32(indices))
}

/// Keeps the material up to date with the pictures, the air and the brush.
fn show_look(
    pictures: Res<MapPictures>,
    viewpoint: Res<Viewpoint>,
    brush: Res<Brush>,
    mark: Res<BrushMark>,
    mut ground: ResMut<Ground>,
    mut materials: ResMut<Assets<SurfaceMaterial>>,
) {
    let look = Look::new(&viewpoint, &brush, *mark);
    let is_up_to_date = materials.get(&ground.material).is_some_and(|material| {
        material.look == look
            && material.colors == pictures.colors
            && material.ground == pictures.ground
            && material.fresh == pictures.fresh
    });
    if is_up_to_date {
        return;
    }
    let material = SurfaceMaterial {
        look,
        colors: pictures.colors.clone(),
        ground: pictures.ground.clone(),
        fresh: pictures.fresh.clone(),
    };
    if let Some(mut outdated) = materials.get_mut(&ground.material) {
        *outdated = material;
        return;
    }
    ground.material = materials.add(material);
}

/// A square part of the ground. At level 0 its squares are as large as a map pixel, and at each
/// level after that twice as large as at the one before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Tile {
    level: u32,
    /// How many tiles of the same size are to the west and to the north of it, up to the
    /// north-west corner of the map.
    place: IVec2,
}

impl Tile {
    fn width(self) -> f32 {
        (SQUARES << self.level) as f32
    }

    /// The part of the map that it covers.
    fn area(self) -> Rect {
        let corner = self.place.as_vec2() * self.width();
        Rect::from_corners(corner, corner + self.width())
    }

    fn quarters(self) -> impl Iterator<Item = Self> {
        [(0, 0), (1, 0), (0, 1), (1, 1)]
            .into_iter()
            .map(move |(x, y)| Self {
                level: self.level - 1,
                place: 2 * self.place + IVec2::new(x, y),
            })
    }

    /// Up to which distance from the camera tiles of a level are used.
    fn reach(level: u32) -> f32 {
        NEAR * (1 << level) as f32
    }
}

/// The tiles that cover a map of some size, seen from some place.
fn tiles(map: Vec2, eye: Vec3) -> HashSet<Tile> {
    // The walls at the edges are made by tiles just outside of the map.
    let covered = Rect::from_corners(Vec2::NEG_ONE, map + 1.0);
    let level = (covered.max.max_element() / SQUARES as f32).log2().ceil() as u32;
    let mut found = HashSet::new();
    let mut left: Vec<Tile> = [(-1, -1), (0, -1), (-1, 0), (0, 0)]
        .map(|(x, y)| Tile {
            level,
            place: IVec2::new(x, y),
        })
        .into();
    while let Some(tile) = left.pop() {
        let area = tile.area();
        if area.intersect(covered).is_empty() {
            continue;
        }
        let nearest = eye.xz().clamp(area.min, area.max);
        let distance = eye.distance(Vec3::new(nearest.x, 0.0, nearest.y));
        if tile.level > 0 && distance < Tile::reach(tile.level - 1) {
            left.extend(tile.quarters());
        } else {
            found.insert(tile);
        }
    }
    found
}

fn lay_tiles(
    viewpoint: Res<Viewpoint>,
    pictures: Res<MapPictures>,
    mut ground: ResMut<Ground>,
    mut commands: Commands,
) {
    let map = (viewpoint.map(), pictures.highest);
    let is_new = ground.map != map;
    ground.map = map;
    let (size, highest) = map;
    let wanted = tiles(size, viewpoint.eye());
    ground.tiles.retain(|tile, entity| {
        let stays = !is_new && wanted.contains(tile);
        if !stays {
            commands.entity(*entity).despawn();
        }
        stays
    });

    // The mesh is flat, so this can't be found out from it.
    let bounds = Aabb::from_min_max(Vec3::new(0.0, -WALL, 0.0), Vec3::new(1.0, highest, 1.0));
    for tile in wanted {
        if ground.tiles.contains_key(&tile) {
            continue;
        }
        let corner = tile.area().min;
        let entity = commands
            .spawn((
                Mesh3d(ground.mesh.clone()),
                MeshMaterial3d(ground.material.clone()),
                Transform {
                    translation: to_world(Vec3::new(corner.x, 0.0, corner.y), size),
                    scale: Vec3::new(tile.width(), 1.0, tile.width()),
                    ..default()
                },
                bounds,
                NoAutoAabb,
            ))
            .id();
        ground.tiles.insert(tile, entity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAPS: [Vec2; 4] = [
        Vec2::new(64.0, 64.0),
        Vec2::new(1024.0, 768.0),
        Vec2::new(4096.0, 100.0),
        Vec2::new(4096.0, 4096.0),
    ];

    fn eyes(map: Vec2) -> [Vec3; 4] {
        [
            Vec3::new(map.x / 2.0, 1.3 * map.y, map.y / 2.0),
            Vec3::new(map.x / 2.0, 8.0, map.y / 2.0),
            Vec3::new(3.0, 40.0, map.y + 80.0),
            Vec3::new(0.8 * map.x, 300.0, 0.1 * map.y),
        ]
    }

    #[test]
    fn tiles_cover_the_map_exactly_once() {
        for map in MAPS {
            for eye in eyes(map) {
                let tiles = tiles(map, eye);
                assert!(tiles.len() < 1500, "{} tiles for {map}", tiles.len());
                let map = Rect::from_corners(Vec2::ZERO, map);
                let covered: f32 = tiles
                    .iter()
                    .map(|tile| tile.area().intersect(map).size().element_product())
                    .sum();
                assert_eq!(covered, map.size().element_product());
            }
        }
    }

    /// There would be gaps between tiles otherwise. A tile has turned completely into one of
    /// the next level where that is next to it, which mustn't have started to change there.
    #[test]
    fn neighboring_tiles_fit_together() {
        const CHANGING: f32 = 0.75;
        for map in MAPS {
            for eye in eyes(map) {
                let tiles = tiles(map, eye);
                for (tile, other) in tiles
                    .iter()
                    .flat_map(|tile| tiles.iter().map(move |other| (tile, other)))
                    .filter(|(tile, other)| tile.level < other.level)
                {
                    let (area, other_area) = (tile.area(), other.area());
                    let edge = Rect {
                        min: area.min.max(other_area.min),
                        max: area.max.min(other_area.max),
                    };
                    if edge.min.cmpgt(edge.max).any() || edge.min == edge.max {
                        continue;
                    }
                    assert_eq!(tile.level + 1, other.level);
                    for corner in [edge.min, edge.max] {
                        let distance = eye.distance(Vec3::new(corner.x, 0.0, corner.y));
                        assert!(distance >= Tile::reach(tile.level));
                        assert!(distance <= CHANGING * Tile::reach(other.level));
                    }
                }
            }
        }
    }

    #[test]
    fn the_mesh_faces_up() {
        let mesh = tile_mesh();
        let corners = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap();
        let corners = corners.as_float3().unwrap();
        let indices: Vec<usize> = mesh.indices().unwrap().iter().collect();
        assert_eq!(indices.len(), 6 * (SQUARES * SQUARES) as usize);
        for triangle in indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|corner| Vec3::from(corners[triangle[corner]]));
            assert!((b - a).cross(c - a).y > 0.0);
        }
    }
}
