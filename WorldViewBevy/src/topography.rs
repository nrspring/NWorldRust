//! The topographic map: everything is gray, and lines connect places of the same height.
//! `topography.wesl` draws the land that way, and `air.wesl` makes the rest gray. The numbers on
//! the lines are in `height_labels.rs`.

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    shader::load_shader_library,
};

use crate::{
    camera::Viewpoint,
    map::{ELEVATIONS_PER_PIXEL, SHORE, Terrain, WorldMap},
    picture::{SHADE, SUN},
    sky::{Air, linear_color},
};

/// About how many lines there are from the sea up to the snow line, without the thin ones.
const LINES: f32 = 12.0;

/// How bright land is by the sea, and from the snow line on. `topography.wesl` has the same
/// numbers.
const LOW: f32 = 0.42;
const HIGH: f32 = 0.9;

pub struct TopographyPlugin;

impl Plugin for TopographyPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "topography.wesl");
        app.init_resource::<Topography>();
    }
}

/// Whether the user wants to see a topographic map.
#[derive(Resource, Default)]
pub struct Topography {
    pub is_shown: bool,
}

impl Topography {
    /// The air that everything is seen through.
    pub(crate) fn air(&self, viewpoint: &Viewpoint) -> Air {
        let air = Air::new(viewpoint.map(), viewpoint.tilt(), viewpoint.distance());
        if self.is_shown { air.gray() } else { air }
    }

    /// How much higher the land is from one line to the next on a map with this snow line, in map
    /// pixels. It is 0 if there are no lines.
    pub(crate) fn contours(&self, snow_line: f32) -> f32 {
        if self.is_shown {
            interval(snow_line)
        } else {
            0.0
        }
    }
}

/// How bright land is without any lines, in proportion to the light. `slope` says how steeply it
/// rises to the east and to the south.
pub(crate) fn tone(height: f32, slope: Vec2, snow_line: f32) -> f32 {
    /// How much light and shade there is on slopes, as in `topography.wesl`.
    const RELIEF: f32 = 0.45;

    let share = (height / snow_line).clamp(0.0, 1.0);
    let up = Vec3::new(-slope.x, 1.0, -slope.y).normalize();
    let light = (SHADE + up.dot(SUN).max(0.0)) / (SHADE + SUN.y);
    LOW.lerp(HIGH, share.powf(0.6)) * 1.0.lerp(light, RELIEF)
}

/// The higher the mountains, the further apart the lines are. This is always a round number.
fn interval(snow_line: f32) -> f32 {
    let wanted = snow_line / LINES;
    let power = 10_f32.powf(wanted.log10().floor());
    let error = |interval: &f32| (interval / wanted).ln().abs();
    [1.0, 2.0, 5.0, 10.0]
        .map(|step| step * power)
        .into_iter()
        .min_by(|a, b| error(a).total_cmp(&error(b)))
        .unwrap_or(wanted)
}

/// The whole map without any lines, for the minimap. It isn't larger than the map itself.
pub(crate) fn small_picture(map: &WorldMap, size: UVec2) -> Image {
    /// How many map pixels count for a pixel, from one side of it to the other.
    const SAMPLES: u32 = 4;

    let whole = map.area().max;
    let size = size.clamp(UVec2::ONE, whole);
    let samples = size * SAMPLES;
    let highest = map.snow_line() * ELEVATIONS_PER_PIXEL;
    let water = Color::from(LinearRgba::from_vec3(linear_color(Terrain::DeepWater))).luminance();
    let brightness = |sample: UVec2| {
        let pixel = sample * whole / samples;
        let index = map.index(pixel.x, pixel.y);
        if !map.is_land(index) || map.fresh_at(index) >= SHORE {
            return water;
        }
        let share = f32::from(map.elevations()[index]) / highest;
        LOW.lerp(HIGH, share.clamp(0.0, 1.0).powf(0.6))
    };
    let pixels = (0..size.element_product()).flat_map(|index| {
        let first = UVec2::new(index % size.x, index / size.x) * SAMPLES;
        let sum: f32 = (0..SAMPLES * SAMPLES)
            .map(|index| brightness(first + UVec2::new(index % SAMPLES, index / SAMPLES)))
            .sum();
        let gray = sum / (SAMPLES * SAMPLES) as f32;
        Srgba::from(LinearRgba::rgb(gray, gray, gray)).to_u8_array()
    });
    Image::new(
        Extent3d {
            width: size.x,
            height: size.y,
            ..default()
        },
        TextureDimension::D2,
        pixels.collect(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::Relief;

    #[test]
    fn lines_are_a_round_number_apart() {
        for (width, height, expected) in [
            (64, 64, 0.1),
            (1000, 600, 1.0),
            (2048, 1024, 2.0),
            (4096, 4096, 5.0),
        ] {
            let interval = interval(WorldMap::new(width, height).snow_line());
            assert!((interval / expected - 1.0).abs() < 1e-4, "{interval}");
        }
        assert_eq!(Topography { is_shown: false }.contours(12.0), 0.0);
        assert_eq!(Topography { is_shown: true }.contours(12.0), interval(12.0));
    }

    #[test]
    fn the_small_picture_is_gray_and_darkest_where_there_is_water() {
        // From west to east: the sea, land that rises, and a lake high up.
        let (width, height) = (400, 200);
        let mut map = WorldMap::new(width, height);
        let columns = || (0..width * height).map(|index| index % width);
        let mut relief = Relief::flat((width * height) as usize);
        relief.elevations = columns().map(|x| x as i16).collect();
        relief.fresh = columns().map(|x| if x >= 300 { 200 } else { 0 }).collect();
        map.set_land(columns().map(|x| x >= 100).collect(), relief);

        let picture = small_picture(&map, UVec2::new(40, 20));
        assert_eq!(picture.size(), UVec2::new(40, 20));
        let data = picture.data.unwrap();
        for row in data.chunks(4 * 40) {
            let row: Vec<u8> = row
                .chunks(4)
                .map(|pixel| {
                    assert!(pixel[0] == pixel[1] && pixel[1] == pixel[2] && pixel[3] == 255);
                    pixel[0]
                })
                .collect();
            let (sea, rest) = row.split_at(10);
            let (land, lake) = rest.split_at(20);
            assert!(sea.iter().chain(lake).all(|gray| *gray == sea[0]));
            assert!(land[0] > sea[0] + 100);
            assert!(land.is_sorted() && land[19] > land[0] + 20);
        }

        // It never has more pixels than the map.
        let picture = small_picture(&map, UVec2::new(4000, 100));
        assert_eq!(picture.size(), UVec2::new(400, 100));
    }
}
