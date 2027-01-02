//! Draws the `WorldMap` as a landscape. One map pixel is one world unit.
//!
//! The center of the map is the world origin, east is +X and south is +Z.
//!
//! The ground is made of square tiles that all have the same number of squares. Close to the
//! camera they are small, and further away they get larger and larger, so that even the
//! largest map only takes a few hundred of them. The graphics card gives them their heights,
//! which it finds in a picture. Changing the map therefore never means making a new mesh.

use std::{
    collections::{HashMap, HashSet},
    marker::PhantomData,
};

use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    camera::{primitives::Aabb, visibility::NoAutoAabb},
    mesh::{Indices, PrimitiveTopology},
    pbr::{Material, MaterialPlugin},
    prelude::*,
    render::{
        render_resource::{AsBindGroup, ShaderType},
        storage::ShaderBuffer,
    },
    shader::{ShaderRef, load_shader_library},
    window::PrimaryWindow,
};

use crate::{
    Step,
    camera::{Viewpoint, to_world},
    map::{Mineral, Terrain, WorldMap},
    mark::{FiringRange, Mark, Shape},
    picture::{
        self, COLD_FOREST, DEEP_FRESH_WATER, DEEP_FROM, DESERT, DESERT_HILLS, DESERT_ROCK,
        DRY_FOREST, FOREST, MapPictures, SHADE, SNOW, SNOWY_HILLS, STEPPE, SUN, TUNDRA,
        color_of_mineral, color_of_region, step_height,
    },
    range_view::RangePicture,
    region::{RegionKind, RegionMap},
    region_view::{OwnerPicture, RegionView},
    shared::buffer_with,
    sky::{Air, linear, linear_color, shader_path},
    topography::Topography,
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

/// How much the colors of regions hide, and how much the lines between them do.
const REGION_COLOR: f32 = 0.5;
const REGION_BORDER: f32 = 0.6;

pub struct SurfacePlugin;

impl Plugin for SurfacePlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "land.wesl");
        load_shader_library!(app, "regions.wesl");
        load_shader_library!(app, "brush.wesl");
        load_shader_library!(app, "range.wesl");
        embedded_asset!(app, "surface.wesl");
        app.add_plugins(MaterialPlugin::<LandMaterial<Surface>>::default())
            .init_resource::<MaterialFor<Surface>>()
            .init_resource::<Ground>()
            .init_resource::<Mark>()
            .init_resource::<FiringRange>()
            .add_systems(
                Update,
                (show_look::<Surface>, lay_tiles)
                    .chain()
                    .in_set(Step::Show)
                    .run_if(resource_exists::<Viewpoint>)
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

/// The same as in `land.wesl`.
#[derive(Clone, Copy, PartialEq, ShaderType)]
pub(crate) struct Look {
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
    steppe: Vec3,
    desert: Vec3,
    desert_hills: Vec3,
    desert_rock: Vec3,
    tundra: Vec3,
    snowy_hills: Vec3,
    forest: Vec3,
    dry_forest: Vec3,
    cold_forest: Vec3,
    minerals: [Vec4; Mineral::ALL.len()],
    window_scale: f32,
    region_borders: f32,
    marked_region: u32,
    offered_region: u32,
    offer_color: Vec3,
    region_colors: [Vec4; RegionKind::ALL.len()],
    region_widths: Vec4,
    region_owners: f32,
    contours: f32,
    range_corner: Vec2,
    range_size: Vec2,
    has_mist: u32,
    shot_center: Vec2,
    shot_reach: f32,
    /// Where the bow points of a ship that can only shoot to its sides, or nothing.
    shot_ahead: Vec2,
}

impl Look {
    fn new(
        viewpoint: &Viewpoint,
        (mark, FiringRange(shot, ahead)): (Mark, FiringRange),
        window_scale: f32,
        world: &WorldMap,
        (regions, view): (&RegionMap, &RegionView),
        topography: &Topography,
        range: Rect,
    ) -> Self {
        let has_colors = view.has_colors && !regions.is_empty();
        let has_borders = has_colors || view.has_borders && !regions.is_empty();
        let has_owners = view.shows_owners && !view.owners.is_empty() && !regions.is_empty();
        let map = viewpoint.map();
        let from_picture = |color: Vec3| {
            let [red, green, blue] = color.to_array().map(|part| part / 255.0);
            linear(Color::srgb(red, green, blue))
        };
        let from_brush = |[red, green, blue, _]: picture::Color| {
            linear(Color::srgb_u8(red, green, blue)).extend(TINT)
        };
        Self {
            air: topography.air(viewpoint),
            sun: SUN,
            shade: SHADE,
            size: map,
            step_height: step_height(),
            snow_line: world.snow_line(),
            brush_center: mark.0.map_or(Vec2::ZERO, |mark| mark.center),
            brush_reach: mark.0.map_or(0.0, |mark| mark.reach),
            brush_square: match mark.0.map(|mark| mark.shape) {
                Some(Shape::Square) => 1.0,
                Some(Shape::Round) | None => 0.0,
            },
            brush_color: mark
                .0
                .and_then(|mark| mark.color)
                .map_or(Vec4::ZERO, from_brush),
            deep: linear_color(Terrain::DeepWater),
            shallow: linear_color(Terrain::ShallowWater),
            lowland: linear_color(Terrain::Lowland),
            hills: linear_color(Terrain::Hills),
            mountains: linear_color(Terrain::Mountains),
            snow: from_picture(SNOW),
            deep_from: DEEP_FROM,
            fresh: linear_color(Terrain::FreshWater),
            deep_fresh: from_picture(DEEP_FRESH_WATER),
            steppe: from_picture(STEPPE),
            desert: from_picture(DESERT),
            desert_hills: from_picture(DESERT_HILLS),
            desert_rock: from_picture(DESERT_ROCK),
            tundra: from_picture(TUNDRA),
            snowy_hills: from_picture(SNOWY_HILLS),
            forest: from_picture(FOREST),
            dry_forest: from_picture(DRY_FOREST),
            cold_forest: from_picture(COLD_FOREST),
            minerals: Mineral::ALL.map(|mineral| {
                let [red, green, blue, _] = color_of_mineral(mineral);
                linear(Color::srgb_u8(red, green, blue)).extend(1.0)
            }),
            window_scale,
            region_borders: if has_borders { REGION_BORDER } else { 0.0 },
            marked_region: view.marked.map_or(0, |region| region.raw().into()),
            offered_region: view.offered.map_or(0, |(region, _)| region.raw().into()),
            offer_color: view.offered.map_or(Vec3::ZERO, |(_, color)| linear(color)),
            region_colors: RegionKind::ALL.map(|kind| {
                let [red, green, blue, _] = color_of_region(kind);
                let share = if has_colors { REGION_COLOR } else { 0.0 };
                linear(Color::srgb_u8(red, green, blue)).extend(share)
            }),
            region_widths: RegionKind::ALL.map(|kind| regions.width(kind)).into(),
            region_owners: if has_owners { 1.0 } else { 0.0 },
            contours: topography.contours(world.snow_line()),
            range_corner: range.min,
            range_size: range.size(),
            has_mist: world.has_mist().into(),
            shot_center: shot.map_or(Vec2::ZERO, |it| it.0),
            shot_reach: shot.map_or(0.0, |it| it.1),
            shot_ahead: ahead.unwrap_or(Vec2::ZERO),
        }
    }
}

/// Something that is drawn with the pictures of the map.
pub trait OnMap: Clone + Send + Sync + TypePath + 'static {
    /// The file with its shader.
    const SHADER: &str;
    const ALPHA: AlphaMode = AlphaMode::Opaque;
    /// Of the things that something shows through, the ones with a higher number are on top.
    const LAYER: f32 = 0.0;
}

/// The ground and the water.
#[derive(Clone, TypePath)]
struct Surface;

impl OnMap for Surface {
    const SHADER: &str = "surface.wesl";
}

/// What a shader for `T` gets to know about the map. `land.wesl` has the names for it.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct LandMaterial<T: OnMap> {
    /// This is a `Look`.
    #[storage(0, read_only)]
    look: Handle<ShaderBuffer>,
    #[texture(1)]
    #[sampler(2)]
    colors: Handle<Image>,
    #[texture(3, sample_type = "u_int")]
    ground: Handle<Image>,
    #[texture(4)]
    fresh: Handle<Image>,
    #[texture(5)]
    cover: Handle<Image>,
    #[texture(6, sample_type = "u_int")]
    regions: Handle<Image>,
    #[texture(7)]
    owners: Handle<Image>,
    #[texture(8)]
    range: Handle<Image>,
    drawn: PhantomData<T>,
}

impl<T: OnMap> Material for LandMaterial<T> {
    fn vertex_shader() -> ShaderRef {
        shader_path(T::SHADER)
    }

    fn fragment_shader() -> ShaderRef {
        shader_path(T::SHADER)
    }

    fn alpha_mode(&self) -> AlphaMode {
        T::ALPHA
    }

    fn depth_bias(&self) -> f32 {
        // They are sorted by how close they are, and this comes on top of that.
        1e6 * T::LAYER
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// The one material for everything of a kind. It is there as soon as there is a map.
#[derive(Resource)]
pub struct MaterialFor<T: OnMap>(pub Handle<LandMaterial<T>>);

impl<T: OnMap> Default for MaterialFor<T> {
    fn default() -> Self {
        Self(Handle::default())
    }
}

/// What all tiles share, and the tiles that there are at the moment.
#[derive(Resource)]
struct Ground {
    mesh: Handle<Mesh>,
    tiles: HashMap<Tile, Entity>,
    /// The size and the highest place of the map that the tiles were made for.
    map: (Vec2, f32),
}

impl FromWorld for Ground {
    fn from_world(world: &mut World) -> Self {
        Self {
            mesh: world.resource_mut::<Assets<Mesh>>().add(tile_mesh()),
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

/// Keeps the material for something up to date with the pictures, the air and the brush.
pub(crate) fn show_look<T: OnMap>(
    map: Res<WorldMap>,
    pictures: Res<MapPictures>,
    viewpoint: Res<Viewpoint>,
    window: Single<&Window, With<PrimaryWindow>>,
    (mark, shot): (Res<Mark>, Res<FiringRange>),
    (region_view, owners, range): (Res<RegionView>, Res<OwnerPicture>, Res<RangePicture>),
    topography: Res<Topography>,
    mut current: ResMut<MaterialFor<T>>,
    mut materials: ResMut<Assets<LandMaterial<T>>>,
    mut shown: Local<Option<(Look, Handle<ShaderBuffer>)>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let regions = (pictures.drawn_regions(), &*region_view);
    let look = Look::new(
        &viewpoint,
        (*mark, *shot),
        window.scale_factor(),
        &map,
        regions,
        &topography,
        range.area,
    );
    let shared = match &mut *shown {
        Some((before, shared)) => {
            if *before != look
                && let Some(mut buffer) = buffers.get_mut(&*shared)
            {
                *buffer = buffer_with(&look);
                *before = look;
            }
            shared.clone()
        }
        None => {
            let shared = buffers.add(buffer_with(&look));
            *shown = Some((look, shared.clone()));
            shared
        }
    };
    let is_up_to_date = materials.get(&current.0).is_some_and(|material| {
        material.look == shared
            && material.colors == pictures.colors
            && material.ground == pictures.ground
            && material.fresh == pictures.fresh
            && material.cover == pictures.cover
            && material.regions == pictures.regions
            && material.owners == owners.image
            && material.range == range.image
    });
    if is_up_to_date {
        return;
    }
    let material = LandMaterial {
        look: shared,
        colors: pictures.colors.clone(),
        ground: pictures.ground.clone(),
        fresh: pictures.fresh.clone(),
        cover: pictures.cover.clone(),
        regions: pictures.regions.clone(),
        owners: owners.image.clone(),
        range: range.image.clone(),
        drawn: PhantomData,
    };
    if let Some(mut outdated) = materials.get_mut(&current.0) {
        *outdated = material;
        return;
    }
    current.0 = materials.add(material);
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
    material: Res<MaterialFor<Surface>>,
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
                MeshMaterial3d(material.0.clone()),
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
