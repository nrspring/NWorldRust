//! Turns the `WorldMap` into pictures for the graphics card, and keeps them up to date.
//!
//! One shows the colors of the map, and one what the weather is like and where forests are. The
//! others have a pixel for each map pixel: one says how high the ground is and what it is made
//! of, one where the shores of lakes and rivers are, and one which region it belongs to.

use std::{borrow::Cow, sync::Arc};

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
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
    brush::Coating,
    distance::inflate,
    division::{RegionId, RegionKind},
    grid::smooth_step,
    map::{
        Biome, Covering, DRY, ELEVATIONS_PER_PIXEL, Elevation, FRESH_PER_PIXEL, MapChanged,
        Mineral, SHORE, Terrain, WorldMap,
    },
};

/// Red, green, blue and alpha, as sRGB.
pub type Color = [u8; 4];

/// Coloring is split up between this many rows of pixels at a time.
const ROWS_PER_TASK: u32 = 64;

/// Making a smaller version is split up between this many of its rows at a time. With more, each
/// part would need so much memory that asking for it takes longer than the rest.
const HALF_ROWS_PER_TASK: u32 = 8;

/// The direction to the sun. It is in the north-west, as on most maps, because hills would look
/// like hollows otherwise.
pub const SUN: Vec3 = Vec3::new(-0.6, 0.55, -0.58);

/// How much light there is where the sun doesn't shine, compared to straight below it.
pub const SHADE: f32 = 0.45;

/// How high the lowest snow is, as a share of the square root of the map's area. That makes it
/// the same mountains that have snow on them on small and on large maps.
const SNOW_LINE: f32 = 0.0155;

/// How steep the ground is where snow begins to slide off, and where there isn't any left.
const BARE: (f32, f32) = (1.2, 2.0);

/// The color of lakes and wide rivers this many map pixels away from the shore.
pub const DEEP_FRESH_WATER: Vec3 = Vec3::new(35.0, 88.0, 136.0);
pub const DEEP_FROM: f32 = 7.0;

/// The colors that the weather gives to the land. In between, they are mixed.
pub const STEPPE: Vec3 = Vec3::new(172.0, 160.0, 98.0);
pub const DESERT: Vec3 = Vec3::new(217.0, 188.0, 133.0);
pub const DESERT_HILLS: Vec3 = Vec3::new(196.0, 152.0, 101.0);
pub const DESERT_ROCK: Vec3 = Vec3::new(163.0, 122.0, 96.0);
pub const TUNDRA: Vec3 = Vec3::new(142.0, 140.0, 112.0);
pub const SNOW: Vec3 = Vec3::new(236.0, 240.0, 245.0);
pub const SNOWY_HILLS: Vec3 = Vec3::new(212.0, 219.0, 228.0);

/// The colors of forests: usual ones, and those in dry and in cold regions.
pub const FOREST: Vec3 = Vec3::new(46.0, 75.0, 40.0);
pub const DRY_FOREST: Vec3 = Vec3::new(80.0, 90.0, 49.0);
pub const COLD_FOREST: Vec3 = Vec3::new(52.0, 72.0, 64.0);

/// The bytes in `map::Cover` between which grassland turns into steppe or tundra, and between
/// which these turn into desert or snow.
const FIRST_CHANGE: (f32, f32) = (0.0, 115.0);
const LAST_CHANGE: (f32, f32) = (108.0, 148.0);

/// How much of the ground a forest hides.
const CANOPY: f32 = 0.94;

/// How much lighter or darker the forest can be on a pixel than on the one next to it, because
/// there are different trees.
const GRAIN: f32 = 0.16;

/// How many map pixels wide the blocks are that either have trees or not.
pub const BLOCK: u32 = 16;

/// If a side of the map is longer than this, the pictures of its colors and its cover are only
/// half as large as the map. Up close the colors don't come from there, and that is a lot less
/// to hand over to the graphics card.
const LARGE_MAP: u32 = 2048;

/// How many bits of a ground code are for the height. The two above them are for the terrain.
const HEIGHT_BITS: u32 = 14;

/// How many elevations one step in a ground code stands for. Without this, the highest ones
/// wouldn't fit in.
const ELEVATIONS_PER_STEP: Elevation = 2;

pub struct PicturePlugin;

impl Plugin for PicturePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MapPictures>()
            .init_resource::<Patches>()
            .add_systems(
                Update,
                (draw_map, draw_regions)
                    .chain()
                    .run_if(resource_exists::<WorldMap>),
            );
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

/// The pictures of the map. New ones replace them when the map gets another size. All other
/// changes are patched into them.
#[derive(Resource, Default)]
pub struct MapPictures {
    /// What the map looks like from above, with light and shade on its slopes.
    pub colors: Handle<Image>,
    /// How dry and how cold it is as red and green, as in `map::Cover`, and forests as blue.
    pub cover: Handle<Image>,
    /// What `ground_code` returns for every pixel.
    pub ground: Handle<Image>,
    /// What `WorldMap::fresh_at` returns for every pixel.
    pub fresh: Handle<Image>,
    /// The number of the region that every pixel belongs to. As long as there are no regions, this
    /// can have anything on it.
    pub regions: Handle<Image>,
    drawn_regions: Arc<Vec<RegionId>>,
    /// Whether there is anything on the one with the shores.
    has_fresh: bool,
    has_cover: bool,
    /// Nothing on the map is higher than this, in map pixels.
    pub highest: f32,
    /// The size of the map in blocks, and which of them have trees.
    blocks: UVec2,
    wooded: Vec<bool>,
    /// Smaller and smaller versions of the colors and of the cover, each half as wide as the
    /// one before. They are for ground that is so far away that several map pixels share one in
    /// the window.
    smaller_colors: Vec<Smaller>,
    smaller_covers: Vec<Smaller>,
    /// How many of the largest versions these pictures leave out.
    left_out: usize,
}

#[derive(Clone)]
struct Smaller {
    size: UVec2,
    colors: Vec<Color>,
}

/// New pixels for a picture, or a part of it. Drawing them over it on the graphics card is far
/// quicker than making a new picture, which matters while the user is painting or moving a
/// slider.
struct Patch {
    /// Keeps the picture around until the patch has been applied.
    image: Handle<Image>,
    /// 0 for the picture itself, 1 for the one that is half as large and so on.
    level: usize,
    area: URect,
    bytes: Vec<u8>,
}

/// Patches on their way to the graphics card, in the order they were made.
#[derive(Resource, Default)]
pub struct Patches(Vec<Patch>);

/// The sRGB color of a terrain, as red, green, blue, alpha. On slopes, it is lighter or darker.
pub fn color(terrain: Terrain) -> Color {
    match terrain {
        Terrain::DeepWater => [13, 48, 97, 255],
        Terrain::ShallowWater => [45, 104, 148, 255],
        Terrain::Lowland => [104, 142, 84, 255],
        Terrain::Hills => [158, 147, 98, 255],
        Terrain::Mountains => [135, 126, 120, 255],
        Terrain::FreshWater => [58, 119, 163, 255],
    }
}

/// The color of what the brush covers land with, unless that is different everywhere.
pub fn color_of_coating(coating: Coating) -> Option<Color> {
    let color = match coating {
        Coating::Biome(Biome::Grassland) | Coating::Open => return Some(color(Terrain::Lowland)),
        Coating::Biome(Biome::Desert) => DESERT,
        Coating::Biome(Biome::Snow) => SNOW,
        Coating::Forest => FOREST,
        Coating::Generated => return None,
    };
    let [red, green, blue] = color.to_array().map(|part| part as u8);
    Some([red, green, blue, 255])
}

/// The color that stands for a mineral.
pub fn color_of_mineral(mineral: Mineral) -> Color {
    match mineral {
        Mineral::Stone => [138, 139, 138, 255],
        Mineral::Iron => [164, 76, 46, 255],
        Mineral::Oil => [34, 33, 40, 255],
        Mineral::Sulphur => [236, 200, 60, 255],
    }
}

/// The color that stands for a kind of region.
pub fn color_of_region(kind: RegionKind) -> Color {
    match kind {
        RegionKind::DeepWater => [38, 66, 168, 255],
        RegionKind::ShallowWater => [44, 164, 196, 255],
        RegionKind::Mountains => [178, 112, 84, 255],
        RegionKind::Land => [112, 180, 66, 255],
    }
}

/// What the ground is like on a pixel, in a single number: its height, and its terrain in the
/// bits above that. The sea always has the same terrain, and says how deep it is instead of the
/// height, which it doesn't need. Lakes and rivers have a height, and count as lowland because
/// another picture says where they are. `surface.wesl` reads this.
fn ground_code(terrain: Terrain, elevation: Elevation) -> u16 {
    let height = (elevation / ELEVATIONS_PER_STEP) as u16;
    let terrain = match terrain {
        Terrain::DeepWater => return 0,
        Terrain::ShallowWater => return 1,
        Terrain::Lowland | Terrain::FreshWater => 1,
        Terrain::Hills => 2,
        Terrain::Mountains => 3,
    };
    terrain << HEIGHT_BITS | height
}

/// How high one step in a ground code is, in map pixels.
pub fn step_height() -> f32 {
    f32::from(ELEVATIONS_PER_STEP) / ELEVATIONS_PER_PIXEL
}

/// From which height on there is snow, in map pixels.
pub fn snow_line(map: Vec2) -> f32 {
    SNOW_LINE * map.element_product().sqrt()
}

pub fn draw_map(
    mut changes: MessageReader<MapChanged>,
    map: Res<WorldMap>,
    mut patches: ResMut<Patches>,
    mut pictures: ResMut<MapPictures>,
    mut images: ResMut<Assets<Image>>,
) {
    // How light a pixel is depends on those next to it. The smaller versions need whole pairs
    // of rows and columns.
    let mut changed: Vec<URect> = changes
        .read()
        .map(|change| in_pairs(inflate(change.area, 1)).intersect(map.area()))
        .filter(|area| !area.is_empty())
        .collect();
    if changed.is_empty() {
        return;
    }
    let size = map.area().size();
    let has_pictures = images
        .get(&pictures.ground)
        .is_some_and(|ground| ground.size() == size);
    if !has_pictures {
        *pictures = MapPictures::new(size, &mut images);
    }
    if !has_pictures || changed.contains(&map.area()) {
        changed = vec![map.area()];
        pictures.highest = 0.0;
    }
    for area in changed {
        let (codes, highest) = ground_codes(&map, area);
        // It can be too high after something has been painted over, which does no harm.
        pictures.highest = pictures.highest.max(highest);
        patches.0.push(Patch {
            image: pictures.ground.clone(),
            level: 0,
            area,
            bytes: codes,
        });
        patches.0.extend(pictures.update_fresh(&map, area));
        patches.0.extend(pictures.update_colors(&map, area));
        patches.0.extend(pictures.update_cover(&map, area));
    }
}

/// The regions change all at once, and not at the same time as the rest of the map.
pub fn draw_regions(
    map: Res<WorldMap>,
    mut patches: ResMut<Patches>,
    mut pictures: ResMut<MapPictures>,
) {
    let regions = map.regions();
    if Arc::ptr_eq(regions, &pictures.drawn_regions) {
        return;
    }
    pictures.drawn_regions = regions.clone();
    if !regions.is_empty() {
        patches.0.push(Patch {
            image: pictures.regions.clone(),
            level: 0,
            area: map.area(),
            bytes: regions
                .iter()
                .flat_map(|it| it.raw().to_le_bytes())
                .collect(),
        });
    }
}

impl MapPictures {
    pub fn has_regions(&self) -> bool {
        !self.drawn_regions.is_empty()
    }

    /// Makes pictures that have nothing on them yet.
    fn new(size: UVec2, images: &mut Assets<Image>) -> Self {
        let picture = |size: UVec2, format| {
            Image::new_uninit(
                Extent3d {
                    width: size.x,
                    height: size.y,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                format,
                RenderAssetUsages::RENDER_WORLD,
            )
        };
        let mut smaller = Vec::new();
        let mut half = size;
        while half.max_element() > 1 {
            half = (half / 2).max(UVec2::ONE);
            smaller.push(Smaller {
                size: half,
                colors: vec![[0; 4]; half.element_product() as usize],
            });
        }
        let left_out = usize::from(size.max_element() > LARGE_MAP);
        let largest = match left_out {
            0 => size,
            _ => smaller[left_out - 1].size,
        };
        let with_smaller_versions = |format| {
            let mut picture = picture(largest, format);
            picture.texture_descriptor.mip_level_count = (1 + smaller.len() - left_out) as u32;
            picture.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::ClampToEdge,
                address_mode_v: ImageAddressMode::ClampToEdge,
                mag_filter: ImageFilterMode::Linear,
                min_filter: ImageFilterMode::Linear,
                mipmap_filter: ImageFilterMode::Linear,
                // Keeps ground sharp that is seen from the side.
                anisotropy_clamp: 16,
                ..default()
            });
            picture
        };
        let blocks = size.map(|side| side.div_ceil(BLOCK));
        Self {
            colors: images.add(with_smaller_versions(TextureFormat::Rgba8UnormSrgb)),
            cover: images.add(with_smaller_versions(TextureFormat::Rgba8Unorm)),
            ground: images.add(picture(size, TextureFormat::R16Uint)),
            fresh: images.add(picture(size, TextureFormat::R8Unorm)),
            regions: images.add(picture(size, TextureFormat::R16Uint)),
            drawn_regions: Arc::default(),
            has_fresh: false,
            has_cover: false,
            highest: 0.0,
            blocks,
            wooded: vec![false; blocks.element_product() as usize],
            smaller_colors: smaller.clone(),
            smaller_covers: smaller,
            left_out,
        }
    }

    /// Whether there are trees near a part of the map. That is the case for whole blocks.
    pub fn has_woods(&self, area: Rect) -> bool {
        let area = area.intersect(Rect::from_corners(
            Vec2::ZERO,
            (self.blocks * BLOCK).as_vec2(),
        ));
        if area.is_empty() {
            return false;
        }
        let first = (area.min / BLOCK as f32).as_uvec2();
        let end = (area.max / BLOCK as f32).ceil().as_uvec2();
        (first.y..end.y).any(|y| {
            let row = (y * self.blocks.x) as usize;
            self.wooded[row + first.x as usize..row + end.x as usize].contains(&true)
        })
    }

    /// Returns the patch for the shores in an area, unless there are none and never were.
    fn update_fresh(&mut self, map: &WorldMap, area: URect) -> Option<Patch> {
        let mut bytes = vec![DRY; area.size().element_product() as usize];
        let has_any = fill(&mut bytes, area, |part, bytes| {
            let rows = bytes.chunks_mut(part.width() as usize);
            let mut has_any = false;
            for (y, row) in (part.min.y..).zip(rows) {
                for (index, fresh) in (map.index(part.min.x, y)..).zip(row) {
                    *fresh = map.fresh_at(index);
                    has_any |= *fresh != DRY;
                }
            }
            has_any
        });
        let has_any = has_any.contains(&true);
        let is_needed = has_any || self.has_fresh;
        // All of it is known only if this is the whole map.
        self.has_fresh = has_any || (self.has_fresh && area != map.area());
        is_needed.then(|| Patch {
            image: self.fresh.clone(),
            level: 0,
            area,
            bytes,
        })
    }

    fn update_colors(&mut self, map: &WorldMap, area: URect) -> Vec<Patch> {
        let smaller = &mut self.smaller_colors;
        update_versions(&self.colors, smaller, self.left_out, map, area, color_rows)
    }

    /// Returns no patches if there is nothing but mild grassland, and never was.
    fn update_cover(&mut self, map: &WorldMap, area: URect) -> Vec<Patch> {
        let is_whole = area == map.area();
        let has_any = map.has_cover(area);
        if !has_any && !self.has_cover {
            return Vec::new();
        }
        self.has_cover = has_any || !is_whole;

        let blocks = URect {
            min: area.min / BLOCK,
            max: area.max.map(|end| end.div_ceil(BLOCK)),
        };
        let mut wooded = vec![false; blocks.size().element_product() as usize];
        fill(&mut wooded, blocks, |part, wooded| {
            for (y, row) in (part.min.y..).zip(wooded.chunks_mut(part.width() as usize)) {
                for (x, is_wooded) in (part.min.x..).zip(row) {
                    let corner = UVec2::new(x, y) * BLOCK;
                    let end = (corner + BLOCK).min(map.area().max);
                    let mut rows = corner.y..end.y;
                    *is_wooded = rows.any(|y| {
                        let mut pixels = map.index(corner.x, y)..map.index(end.x, y);
                        pixels.any(|index| map.cover_at(index).is_wooded)
                    });
                }
            }
        });
        for (y, row) in (blocks.min.y..).zip(wooded.chunks(blocks.width() as usize)) {
            let start = (y * self.blocks.x + blocks.min.x) as usize;
            self.wooded[start..start + row.len()].copy_from_slice(row);
        }

        let smaller = &mut self.smaller_covers;
        update_versions(&self.cover, smaller, self.left_out, map, area, cover_rows)
    }
}

/// Brings the smaller versions of a picture up to date after an area of the map has changed.
/// Returns the patches for the picture. `rows` fills in the pixels of an area row by row.
fn update_versions(
    image: &Handle<Image>,
    versions: &mut [Smaller],
    left_out: usize,
    map: &WorldMap,
    area: URect,
    rows: fn(&WorldMap, URect, &mut [Color]),
) -> Vec<Patch> {
    let mut patches = Vec::new();
    let full = (left_out == 0).then(|| whole(map, area, rows));
    let mut half = area;
    for number in 0..versions.len() {
        let (before, after) = versions.split_at_mut(number);
        let smaller = &mut after[0];
        half = URect {
            min: half.min / 2,
            max: half.max.map(|end| end.div_ceil(2)).min(smaller.size),
        };
        // The first one is made from the map, and the others from the one before.
        match (before.last(), &full) {
            (Some(larger), _) => {
                let whole = URect::from_corners(UVec2::ZERO, larger.size);
                halve(whole, smaller, half, |_| (Cow::from(&larger.colors), whole));
            }
            (None, Some(colors)) => {
                halve(map.area(), smaller, half, |_| (Cow::from(colors), area));
            }
            (None, None) => halve(map.area(), smaller, half, |part| {
                let mut colors = vec![[0; 4]; part.size().element_product() as usize];
                rows(map, part, &mut colors);
                (Cow::from(colors), part)
            }),
        }
        if number + 1 >= left_out {
            patches.push(Patch {
                image: image.clone(),
                level: number + 1 - left_out,
                area: half,
                bytes: smaller.part(half),
            });
        }
    }
    if let Some(colors) = full {
        patches.push(Patch {
            image: image.clone(),
            level: 0,
            area,
            bytes: colors.into_flattened(),
        });
    }
    patches
}

impl Smaller {
    fn part(&self, area: URect) -> Vec<u8> {
        let width = self.size.x as usize;
        let columns = area.min.x as usize..area.max.x as usize;
        let mut bytes = Vec::with_capacity(4 * area.size().element_product() as usize);
        for y in area.min.y..area.max.y {
            let row = &self.colors[y as usize * width..][..width];
            bytes.extend_from_slice(row[columns.clone()].as_flattened());
        }
        bytes
    }
}

/// Fills an area of a smaller version with the averages of two by two pixels of the one before,
/// which covers the area `whole`. `source` returns the colors of at least a part of that, and
/// which part they are for.
fn halve<'a>(
    whole: URect,
    smaller: &mut Smaller,
    area: URect,
    source: impl Fn(URect) -> (Cow<'a, [Color]>, URect) + Sync,
) {
    let width = smaller.size.x as usize;
    let mut rows = &mut smaller.colors[area.min.y as usize * width..area.max.y as usize * width];
    if rows.is_empty() {
        return;
    }
    rows.par_chunk_map_mut(
        ComputeTaskPool::get_or_init(TaskPool::default),
        HALF_ROWS_PER_TASK as usize * width,
        |task, rows| {
            let top = area.min.y + task as u32 * HALF_ROWS_PER_TASK;
            let bottom = area.max.y.min(top + HALF_ROWS_PER_TASK);
            let pairs = URect::new(area.min.x, top, area.max.x, bottom);
            let (source, seen) = source(URect {
                min: pairs.min * 2,
                max: (pairs.max * 2).min(whole.max),
            });
            let source_width = seen.width() as usize;
            for (y, row) in (top..).zip(rows.chunks_mut(width)) {
                let source_row = |y: u32| {
                    let start = (y.min(seen.max.y - 1) - seen.min.y) as usize * source_width;
                    let row = &source[start..start + source_width];
                    // Only a picture that is a single pixel wide has no pair at the end.
                    row[(2 * area.min.x - seen.min.x) as usize..].chunks(2)
                };
                let pairs = source_row(2 * y).zip(source_row(2 * y + 1));
                let pixels = &mut row[area.min.x as usize..area.max.x as usize];
                for (pixel, (north, south)) in pixels.iter_mut().zip(pairs) {
                    let last = north.len() - 1;
                    *pixel = average([north[0], north[last], south[0], south[last]]);
                }
            }
        },
    );
}

fn average(colors: [Color; 4]) -> Color {
    // Works on every other part of the colors at a time, which leaves room for the sums.
    const EVERY_OTHER: u32 = 0x00ff_00ff;
    let averages = |shift: u32| {
        let parts = colors.map(|color| u32::from_le_bytes(color) >> shift & EVERY_OTHER);
        let sums: u32 = parts.into_iter().sum();
        (sums + 0x0002_0002) >> 2 & EVERY_OTHER
    };
    (averages(0) | averages(8) << 8).to_le_bytes()
}

/// Makes an area larger until it starts and ends at even numbers.
fn in_pairs(area: URect) -> URect {
    URect {
        min: area.min / 2 * 2,
        max: area.max.map(|end| end.next_multiple_of(2)),
    }
}

/// The ground codes of an area, as image data, and how high it is at most, in map pixels.
fn ground_codes(map: &WorldMap, area: URect) -> (Vec<u8>, f32) {
    let mut codes = vec![[0; 2]; area.size().element_product() as usize];
    let highest = fill(&mut codes, area, |part, codes| {
        let mut terrain = map.terrain(part);
        let mut highest = 0;
        for (y, codes) in (part.min.y..).zip(codes.chunks_mut(part.width() as usize)) {
            let row = map.index(part.min.x, y)..map.index(part.max.x, y);
            let elevations = &map.elevations()[row];
            for ((code, &elevation), terrain) in codes.iter_mut().zip(elevations).zip(&mut terrain)
            {
                *code = ground_code(terrain, elevation).to_le_bytes();
                highest = highest.max(elevation);
            }
        }
        highest
    });
    let highest = highest.into_iter().max().unwrap_or_default();
    (
        codes.into_flattened(),
        f32::from(highest) / ELEVATIONS_PER_PIXEL,
    )
}

/// All pixels of an area.
fn whole(map: &WorldMap, area: URect, rows: fn(&WorldMap, URect, &mut [Color])) -> Vec<Color> {
    let mut pixels = vec![[0; 4]; area.size().element_product() as usize];
    fill(&mut pixels, area, |part, pixels| rows(map, part, pixels));
    pixels
}

/// Fills in what covers an area, row by row.
fn cover_rows(map: &WorldMap, area: URect, pixels: &mut [Color]) {
    for (y, row) in (area.min.y..).zip(pixels.chunks_mut(area.width() as usize)) {
        for (index, pixel) in (map.index(area.min.x, y)..).zip(row) {
            let cover = map.cover_at(index);
            let forest = if cover.is_wooded { 255 } else { 0 };
            *pixel = [cover.dryness, cover.coldness, forest, 255];
        }
    }
}

/// Fills in the colors of an area row by row.
fn color_rows(map: &WorldMap, area: URect, colors: &mut [Color]) {
    let mut terrain = map.terrain(area);
    for (y, row) in (area.min.y..).zip(colors.chunks_mut(area.width() as usize)) {
        let ground = Ground::new(map, y);
        for ((x, pixel), terrain) in (area.min.x..).zip(row).zip(&mut terrain) {
            *pixel = match terrain {
                Terrain::DeepWater | Terrain::ShallowWater => color(terrain),
                Terrain::FreshWater | Terrain::Lowland | Terrain::Hills | Terrain::Mountains => {
                    let index = map.index(x, y);
                    let ground = ground.color(x as usize, terrain, map.cover_at(index));
                    with_fresh_water(ground, map.fresh_at(index))
                }
            };
        }
    }
}

/// Adds the water of a lake or river to the color of the ground, for as much of the pixel as it
/// covers.
fn with_fresh_water(ground: Color, fresh: u8) -> Color {
    let inside = (f32::from(fresh) - f32::from(SHORE)) / FRESH_PER_PIXEL;
    if inside <= -0.5 {
        return ground;
    }
    let [red, green, blue, alpha] = ground;
    let ground = Vec3::new(red.into(), green.into(), blue.into());
    let [red, green, blue, _] = color(Terrain::FreshWater);
    let shallow = Vec3::new(red.into(), green.into(), blue.into());
    let water = shallow.lerp(DEEP_FRESH_WATER, (inside / DEEP_FROM).clamp(0.0, 1.0));
    let [red, green, blue] = ground
        .lerp(water, (inside + 0.5).min(1.0))
        .to_array()
        .map(|it| it as u8);
    [red, green, blue, alpha]
}

/// Fills in the pixels of an area, with several rows at the same time. Returns what comes out
/// of that for each group of rows.
fn fill<T: Send, R: Send + 'static>(
    pixels: &mut [T],
    area: URect,
    rows: impl Fn(URect, &mut [T]) -> R + Sync,
) -> Vec<R> {
    if pixels.is_empty() {
        return Vec::new();
    }
    let mut pixels = pixels;
    pixels.par_chunk_map_mut(
        ComputeTaskPool::get_or_init(TaskPool::default),
        (ROWS_PER_TASK * area.width()) as usize,
        |task, pixels| {
            let top = area.min.y + task as u32 * ROWS_PER_TASK;
            let part = URect {
                min: UVec2::new(area.min.x, top),
                max: UVec2::new(area.max.x, area.max.y.min(top + ROWS_PER_TASK)),
            };
            rows(part, pixels)
        },
    )
}

/// A row of pixels, and those next to it that decide how steep it is.
struct Ground<'a> {
    y: u32,
    row: &'a [Elevation],
    north: &'a [Elevation],
    south: &'a [Elevation],
    snow_line: f32,
}

impl<'a> Ground<'a> {
    fn new(map: &'a WorldMap, y: u32) -> Self {
        let row = |y: u32| &map.elevations()[map.index(0, y)..map.index(0, y + 1)];
        Self {
            y,
            row: row(y),
            north: row(y.saturating_sub(1)),
            south: row((y + 1).min(map.height() - 1)),
            snow_line: snow_line(map.size()) * ELEVATIONS_PER_PIXEL,
        }
    }

    /// Always the same number between -1 and 1 for a pixel.
    fn grain(&self, x: usize) -> f32 {
        let mut bits = (x as u32).wrapping_mul(374_761_393) ^ self.y.wrapping_mul(668_265_263);
        bits = (bits ^ bits >> 13).wrapping_mul(1_274_126_177);
        (bits >> 24) as f32 / 127.5 - 1.0
    }

    fn color(&self, x: usize, terrain: Terrain, cover: Covering) -> Color {
        // Where water only covers a part of the pixel, the rest is most likely lowland.
        let terrain = match terrain {
            Terrain::FreshWater => Terrain::Lowland,
            _ => terrain,
        };
        let plain = color(terrain);
        let east = self.row[(x + 1).min(self.row.len() - 1)];
        let west = self.row[x.saturating_sub(1)];
        let (north, south) = (self.north[x], self.south[x]);
        let is_snowy =
            terrain == Terrain::Mountains && f32::from(self.row[x]) > 0.9 * self.snow_line;
        let is_flat = east == west && north == south;
        if is_flat && !is_snowy && cover == Covering::default() {
            return plain;
        }

        let rise = |low: Elevation, high: Elevation| {
            (f32::from(high) - f32::from(low)) / (2.0 * ELEVATIONS_PER_PIXEL)
        };
        let slope = Vec2::new(rise(west, east), rise(north, south));
        let [red, green, blue, alpha] = plain;
        let color = Vec3::new(red.into(), green.into(), blue.into());
        let height = f32::from(self.row[x]) / self.snow_line;
        let mut color = with_weather(color, terrain, cover, height, slope.length());
        if cover.is_wooded {
            color *= 1.0 + GRAIN * self.grain(x);
        }
        let up = Vec3::new(-slope.x, 1.0, -slope.y).normalize();
        let light = (SHADE + up.dot(SUN).max(0.0)) / (SHADE + SUN.y);
        // These colors aren't proportional to the light that they stand for.
        let [red, green, blue] = (color * light.powf(1.0 / 2.2))
            .to_array()
            .map(|it| it as u8);
        [red, green, blue, alpha]
    }
}

/// What the weather and forests make of the color of the ground. `height` is 1 at the snow line.
/// `surface.wesl` does the same for ground that is close.
fn with_weather(
    color: Vec3,
    terrain: Terrain,
    cover: Covering,
    height: f32,
    steepness: f32,
) -> Vec3 {
    let change = |(low, high): (f32, f32), byte: u8| smooth_step(low, high, byte.into());
    let steppe = change(FIRST_CHANGE, cover.dryness);
    let desert = change(LAST_CHANGE, cover.dryness);
    let tundra = change(FIRST_CHANGE, cover.coldness);
    let snow = change(LAST_CHANGE, cover.coldness);
    let bare = smooth_step(BARE.0, BARE.1, steepness);
    let mut color = match terrain {
        Terrain::Mountains => {
            // In cold regions, the snow line is further down, and in deserts further up.
            let height = height + 1.1 * tundra - 0.35 * desert;
            let snow = smooth_step(0.9, 1.1, height).max(snow) * (1.0 - bare);
            color.lerp(DESERT_ROCK, desert).lerp(SNOW, snow)
        }
        Terrain::Hills => color
            .lerp(STEPPE, 0.5 * steppe)
            .lerp(DESERT_HILLS, desert)
            .lerp(TUNDRA, 0.6 * tundra)
            .lerp(SNOWY_HILLS, snow * (1.0 - bare)),
        _ => color
            .lerp(STEPPE, steppe)
            .lerp(DESERT, desert)
            .lerp(TUNDRA, tundra)
            .lerp(SNOW, snow * (1.0 - bare)),
    };
    if cover.is_wooded {
        let forest = FOREST
            .lerp(DRY_FOREST, steppe)
            .lerp(COLD_FOREST, tundra.max(snow));
        color = color.lerp(forest, CANOPY - 0.2 * snow);
    }
    color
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
        if size.min_element() == 0 {
            return false;
        }
        queue.write_texture(
            TexelCopyTextureInfo {
                mip_level: patch.level as u32,
                origin: Origin3d {
                    x: patch.area.min.x,
                    y: patch.area.min.y,
                    z: 0,
                },
                ..image.texture.as_image_copy()
            },
            &patch.bytes,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(patch.bytes.len() as u32 / size.y),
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
    use crate::map::{Cover, EXTREME, Paint, Relief, Surface};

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
                ..Relief::flat(24)
            },
        );
        let picture = whole(&map, map.area(), color_rows);
        assert_eq!(picture.len(), 8 * 3);
        let green = |x: usize| picture[8 + x][1];
        let plain = color(Terrain::Lowland)[1];
        assert_eq!((green(0), green(1), green(4)), (plain, plain, plain));
        assert!(green(3) > plain && green(5) < plain);
        assert_eq!(green(7), color(Terrain::DeepWater)[1]);

        // A part of the picture is the same as that part of the whole.
        let part = whole(&map, URect::new(3, 1, 6, 2), color_rows);
        assert_eq!(part, picture[8 + 3..8 + 6]);
    }

    #[test]
    fn ground_codes_keep_height_and_terrain_apart() {
        let terrain = [Terrain::Lowland, Terrain::Hills, Terrain::Mountains];
        for (kind, terrain) in (1..).zip(terrain) {
            for elevation in [1, 2, 1000, Elevation::MAX] {
                let code = ground_code(terrain, elevation);
                assert_eq!(code >> HEIGHT_BITS, kind);
                let height = f32::from(code % (1 << HEIGHT_BITS)) * step_height();
                assert!((height - f32::from(elevation) / ELEVATIONS_PER_PIXEL).abs() < 0.011);
            }
        }
        let river = ground_code(Terrain::FreshWater, 500);
        assert_eq!(river, ground_code(Terrain::Lowland, 500));
        assert_eq!(ground_code(Terrain::DeepWater, 0), 0);
        assert_eq!(ground_code(Terrain::ShallowWater, 0), 1);
    }

    #[test]
    fn shores_are_only_sent_when_there_are_any() {
        let size = UVec2::new(8, 4);
        let mut map = WorldMap::new(size.x, size.y);
        let mut pictures = MapPictures::new(size, &mut Assets::default());
        let part = URect::new(2, 1, 6, 3);
        assert!(pictures.update_fresh(&map, map.area()).is_none());

        let with_lake = || Relief {
            fresh: (0..32).map(|index| 100 + 2 * index).collect(),
            ..Relief::flat(32)
        };
        map.set_land(vec![true; 32], with_lake());
        let patch = pictures.update_fresh(&map, part).unwrap();
        assert_eq!((patch.area, patch.level), (part, 0));
        assert_eq!(patch.bytes, [120, 122, 124, 126, 136, 138, 140, 142]);

        // When the last ones go, that has to be sent as well.
        map.set_land(vec![true; 32], Relief::flat(32));
        assert_eq!(pictures.update_fresh(&map, part).unwrap().bytes, [0; 8]);
        assert!(pictures.update_fresh(&map, map.area()).is_some());
        assert!(pictures.update_fresh(&map, map.area()).is_none());
    }

    #[test]
    fn a_cover_is_only_sent_when_there_is_any() {
        let size = UVec2::new(40, 40);
        let mut map = WorldMap::new(size.x, size.y);
        let mut pictures = MapPictures::new(size, &mut Assets::default());
        let everywhere = map.area().as_rect();
        assert!(pictures.update_cover(&map, map.area()).is_empty());
        assert!(!pictures.has_woods(everywhere));

        // A tree in the last block, and a desert.
        let mut cover = Cover::mild(1600);
        cover.woods[35 * 40 + 33] = true;
        cover.dryness[0] = EXTREME;
        let relief = Relief {
            cover,
            ..Relief::flat(1600)
        };
        map.set_land(vec![true; 1600], relief);
        let patches = pictures.update_cover(&map, map.area());
        let largest = patches.iter().find(|patch| patch.level == 0).unwrap();
        let pixel = |x: usize, y: usize| &largest.bytes[4 * (40 * y + x)..][..3];
        assert_eq!(pixel(0, 0), [EXTREME, 0, 0]);
        assert_eq!(pixel(33, 35), [0, 0, 255]);
        assert_eq!(pixel(34, 35), [0, 0, 0]);
        assert!(pictures.has_woods(everywhere));
        assert!(pictures.has_woods(Rect::new(32.0, 32.0, 48.0, 48.0)));
        assert!(!pictures.has_woods(Rect::new(0.0, 0.0, 32.0, 32.0)));
        assert!(!pictures.has_woods(Rect::new(64.0, 0.0, 96.0, 32.0)));

        // When the last ones go, that has to be sent as well.
        map.set_land(vec![true; 1600], Relief::flat(1600));
        assert!(!pictures.update_cover(&map, map.area()).is_empty());
        assert!(!pictures.has_woods(everywhere));
        assert!(pictures.update_cover(&map, map.area()).is_empty());
    }

    #[test]
    fn fresh_water_covers_the_ground_and_gets_darker_where_it_is_deep() {
        let ground = [90, 140, 60, 255];
        assert_eq!(with_fresh_water(ground, DRY), ground);
        assert_eq!(with_fresh_water(ground, SHORE - 16), ground);
        let shallow = with_fresh_water(ground, SHORE + 16);
        assert_eq!(shallow[3], 255);
        let blue = |color: Color| i32::from(color[2]) - i32::from(color[0]);
        assert!(blue(shallow) > 50);
        let deep = with_fresh_water(ground, u8::MAX);
        assert!(deep[1] < shallow[1] && blue(deep) > 50);
    }

    #[test]
    fn a_part_can_be_changed_in_the_smaller_versions() {
        let sizes = [(64, 48), (37, 5), (9, 70), (LARGE_MAP + 8, 4)];
        for size in sizes.map(UVec2::from) {
            let whole = URect::from_corners(UVec2::ZERO, size);
            let mut map = WorldMap::new(size.x, size.y);
            let mut images = Assets::default();
            let mut patched = MapPictures::new(size, &mut images);
            patched.update_colors(&map, whole);

            // Every version ends in a single pixel, and that has the color of the sea.
            let last = patched.smaller_colors.last().unwrap();
            assert_eq!(last.size, UVec2::ONE);
            assert_eq!(last.colors, [color(Terrain::DeepWater)]);

            let land = Paint {
                surface: Surface::Land,
                ..default()
            };
            for x in 3..size.x {
                map.set_paint(map.index(x, 2), land);
            }
            let changed = in_pairs(URect::new(3, 2, size.x, 3)).intersect(whole);
            let patches = patched.update_colors(&map, changed);
            let picture = images.get(&patched.colors).unwrap();
            assert_eq!(
                picture.texture_descriptor.mip_level_count,
                patches.len() as u32
            );
            for patch in patches {
                let pixels = patch.area.size().element_product() as usize;
                assert_eq!(patch.bytes.len(), 4 * pixels);
                let size = picture.size().map(|side| (side >> patch.level).max(1));
                assert!(
                    patch.area.max.cmple(size).all(),
                    "{:?} of {size}",
                    patch.area
                );
            }

            let mut fresh = MapPictures::new(size, &mut images);
            fresh.update_colors(&map, whole);
            let versions = patched.smaller_colors.iter().zip(&fresh.smaller_colors);
            for (patched, fresh) in versions {
                assert!(patched.colors == fresh.colors, "{} of {size}", fresh.size);
            }
        }
    }
}
