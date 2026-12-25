//! Draws the `WorldMap` in 3D. One map pixel is one world unit.
//!
//! The center of the map is the world origin, east is +X and south is +Z.

use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    prelude::*,
    render::{
        ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems,
        render_asset::RenderAssets,
        render_resource::{
            Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureDimension,
            TextureFormat,
        },
        renderer::RenderQueue,
        texture::GpuImage,
    },
    tasks::{ComputeTaskPool, ParallelSliceMut, TaskPool},
};

use crate::{
    distance::inflate,
    grid::smooth_step,
    map::{ELEVATIONS_PER_PIXEL, Elevation, MapChanged, Terrain, WorldMap},
};

/// How many bytes `color` returns.
const PIXEL_BYTES: u32 = 4;

/// Coloring is split up between this many rows of pixels at a time.
const ROWS_PER_TASK: u32 = 64;

/// The direction to the sun. It is in the north-west, as on most maps, because hills would look
/// like hollows otherwise.
const SUN: Vec3 = Vec3::new(-0.6, 0.55, -0.58);

/// How much light there is where the sun doesn't shine, compared to straight below it.
const SHADE: f32 = 0.45;

/// How high the lowest snow is, as a share of the square root of the map's area. That makes it
/// the same mountains that have snow on them on small and on large maps.
const SNOW_LINE: f32 = 0.0155;

const SNOW: Vec3 = Vec3::new(236.0, 240.0, 245.0);

pub struct MapViewPlugin;

impl Plugin for MapViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MapImage>()
            .init_resource::<Patches>()
            .add_systems(Startup, spawn_plane)
            .add_systems(Update, draw_map.run_if(resource_exists::<WorldMap>));
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app
                .init_resource::<Patches>()
                .add_systems(ExtractSchedule, hand_over_patches)
                .add_systems(
                    Render,
                    apply_patches.in_set(RenderSystems::PrepareResources),
                );
        }
    }
}

/// The map as a picture, one image pixel per map pixel. A new picture replaces it when the map
/// gets another size. All other changes are patched into it.
#[derive(Resource, Default)]
pub struct MapImage(pub Handle<Image>);

/// New pixels for the picture, or a part of it. Drawing them over it on the graphics card is far
/// quicker than making a new picture, which matters while the user is painting or moving a
/// slider.
struct Patch {
    /// Keeps the picture around until the patch has been applied.
    image: Handle<Image>,
    area: URect,
    pixels: Vec<u8>,
}

/// Patches on their way to the graphics card, in the order they were made.
#[derive(Resource, Default)]
pub struct Patches(Vec<Patch>);

/// The flat surface that shows the map. It is hidden until there is one.
#[derive(Component)]
pub struct MapPlane;

/// The sRGB color of a terrain, as red, green, blue, alpha. On slopes, it is lighter or darker.
pub fn color(terrain: Terrain) -> [u8; PIXEL_BYTES as usize] {
    match terrain {
        Terrain::DeepWater => [13, 48, 97, 255],
        Terrain::ShallowWater => [45, 104, 148, 255],
        Terrain::Lowland => [104, 142, 84, 255],
        Terrain::Hills => [158, 147, 98, 255],
        Terrain::Mountains => [135, 126, 120, 255],
    }
}

fn spawn_plane(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Name::new("Map"),
        MapPlane,
        // One unit wide and long. Its scale makes it as large as the map.
        Mesh3d(meshes.add(Plane3d::new(Vec3::Y, Vec2::splat(0.5)))),
        MeshMaterial3d(materials.add(StandardMaterial {
            unlit: true,
            ..default()
        })),
        Visibility::Hidden,
    ));
}

pub fn draw_map(
    mut changes: MessageReader<MapChanged>,
    map: Res<WorldMap>,
    mut patches: ResMut<Patches>,
    mut picture: ResMut<MapImage>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    plane: Single<
        (
            &mut Transform,
            &mut Visibility,
            &MeshMaterial3d<StandardMaterial>,
        ),
        With<MapPlane>,
    >,
) {
    // How light a pixel is depends on those next to it.
    let mut changed: Vec<URect> = changes
        .read()
        .map(|change| inflate(change.area, 1).intersect(map.area()))
        .collect();
    if changed.is_empty() {
        return;
    }
    if changed.contains(&map.area()) {
        changed = vec![map.area()];
    }
    let has_picture = images
        .get(&picture.0)
        .is_some_and(|picture| picture.size() == map.area().size());
    if has_picture {
        patches.0.extend(changed.into_iter().map(|area| Patch {
            image: picture.0.clone(),
            area,
            pixels: picture_of(&map, area),
        }));
        return;
    }

    let mut image = Image::new(
        Extent3d {
            width: map.width(),
            height: map.height(),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        picture_of(&map, map.area()),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::nearest();
    picture.0 = images.add(image);

    let (mut transform, mut visibility, material) = plane.into_inner();
    transform.scale = Vec3::new(map.width() as f32, 1.0, map.height() as f32);
    *visibility = Visibility::Inherited;
    if let Some(mut material) = materials.get_mut(material) {
        material.base_color_texture = Some(picture.0.clone());
    }
}

/// The colors of an area as image data. A flat list from the start would be shorter to write,
/// but takes several times as long to fill, which is noticeable on large maps.
fn picture_of(map: &WorldMap, area: URect) -> Vec<u8> {
    let mut colors = vec![[0; PIXEL_BYTES as usize]; area.size().element_product() as usize];
    if colors.is_empty() {
        return Vec::new();
    }
    colors.par_chunk_map_mut(
        ComputeTaskPool::get_or_init(TaskPool::default),
        (ROWS_PER_TASK * area.width()) as usize,
        |task, colors| {
            let top = area.min.y + task as u32 * ROWS_PER_TASK;
            let part = URect {
                min: UVec2::new(area.min.x, top),
                max: UVec2::new(area.max.x, area.max.y.min(top + ROWS_PER_TASK)),
            };
            let mut terrain = map.terrain(part);
            for (y, row) in (part.min.y..).zip(colors.chunks_mut(area.width() as usize)) {
                let ground = Ground::new(map, y);
                for ((x, pixel), terrain) in (area.min.x..).zip(row).zip(&mut terrain) {
                    *pixel = if terrain.is_land() {
                        ground.color(x as usize, terrain)
                    } else {
                        color(terrain)
                    };
                }
            }
        },
    );
    colors.into_flattened()
}

/// A row of pixels, and those next to it that decide how steep it is.
struct Ground<'a> {
    row: &'a [Elevation],
    north: &'a [Elevation],
    south: &'a [Elevation],
    snow_line: f32,
}

impl<'a> Ground<'a> {
    fn new(map: &'a WorldMap, y: u32) -> Self {
        let row = |y: u32| &map.elevations()[map.index(0, y)..map.index(0, y + 1)];
        let map_length = map.size().element_product().sqrt();
        Self {
            row: row(y),
            north: row(y.saturating_sub(1)),
            south: row((y + 1).min(map.height() - 1)),
            snow_line: SNOW_LINE * map_length * ELEVATIONS_PER_PIXEL,
        }
    }

    fn color(&self, x: usize, terrain: Terrain) -> [u8; PIXEL_BYTES as usize] {
        let plain = color(terrain);
        let east = self.row[(x + 1).min(self.row.len() - 1)];
        let west = self.row[x.saturating_sub(1)];
        let (north, south) = (self.north[x], self.south[x]);
        let is_snowy =
            terrain == Terrain::Mountains && f32::from(self.row[x]) > 0.9 * self.snow_line;
        if east == west && north == south && !is_snowy {
            return plain;
        }

        let [red, green, blue, alpha] = plain;
        let mut color = Vec3::new(red.into(), green.into(), blue.into());
        if is_snowy {
            let height = f32::from(self.row[x]) / self.snow_line;
            color = color.lerp(SNOW, smooth_step(0.9, 1.1, height));
        }
        let rise = |low: Elevation, high: Elevation| {
            (f32::from(high) - f32::from(low)) / (2.0 * ELEVATIONS_PER_PIXEL)
        };
        let up = Vec3::new(-rise(west, east), 1.0, -rise(north, south)).normalize();
        let light = (SHADE + up.dot(SUN).max(0.0)) / (SHADE + SUN.y);
        // These colors aren't proportional to the light that they stand for.
        let [red, green, blue] = (color * light.powf(1.0 / 2.2))
            .to_array()
            .map(|it| it as u8);
        [red, green, blue, alpha]
    }
}

/// Moves the patches to where the graphics card can be reached.
fn hand_over_patches(mut main: ResMut<MainWorld>, mut patches: ResMut<Patches>) {
    patches.0.append(&mut main.resource_mut::<Patches>().0);
}

fn apply_patches(
    mut patches: ResMut<Patches>,
    images: Res<RenderAssets<GpuImage>>,
    queue: Res<RenderQueue>,
) {
    patches.0.retain(|patch| {
        let Some(image) = images.get(&patch.image) else {
            // The picture isn't on the graphics card yet.
            return true;
        };
        let size = patch.area.size();
        queue.write_texture(
            TexelCopyTextureInfo {
                origin: Origin3d {
                    x: patch.area.min.x,
                    y: patch.area.min.y,
                    z: 0,
                },
                ..image.texture.as_image_copy()
            },
            &patch.pixels,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size.x * PIXEL_BYTES),
                rows_per_image: None,
            },
            Extent3d {
                width: size.x,
                height: size.y,
                depth_or_array_layers: 1,
            },
        );
        false
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{Landform, Relief};

    #[test]
    fn slopes_toward_the_sun_are_lighter() {
        // A ridge from north to south, with flat land in the west and water in the east.
        let mut map = WorldMap::new(8, 3);
        let land = [true, true, true, true, true, true, true, false];
        let heights = [1, 1, 1, 100, 200, 100, 1, 0];
        map.set_land(
            land.repeat(3),
            Relief {
                elevations: heights.repeat(3),
                landforms: vec![Landform::Lowland; 24],
            },
        );
        let picture = picture_of(&map, map.area());
        assert_eq!(picture.len(), 8 * 3 * 4);
        let green = |x: usize| picture[8 * 4 + 4 * x + 1];
        let plain = color(Terrain::Lowland)[1];
        assert_eq!((green(0), green(1), green(4)), (plain, plain, plain));
        assert!(green(3) > plain && green(5) < plain);
        assert_eq!(green(7), color(Terrain::DeepWater)[1]);

        // A part of the picture is the same as that part of the whole.
        let part = picture_of(&map, URect::new(3, 1, 6, 2));
        assert_eq!(part, picture[8 * 4 + 12..8 * 4 + 24]);
    }
}
