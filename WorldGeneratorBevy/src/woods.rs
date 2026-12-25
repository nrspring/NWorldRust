//! Lets forests grow, pixel by pixel.
//!
//! They come in patches of all sizes. There are more of them where it rains a lot, and in the
//! hills if the user wants that. Deserts, water and steep mountains have none.

use bevy::math::{UVec2, Vec2};
use world_view_bevy::{
    grid::{Grid, quantile, smooth_step},
    map::{ELEVATIONS_PER_PIXEL, EXTREME, Landform, Relief, SHORE},
    noise::{Noise, Rng},
};

use crate::weather::{ClimateSettings, Weather, height};

/// How large forests are, in units, for the smallest and the largest setting.
const SIZES: (f32, f32) = (22.0, 170.0);

/// Nothing grows on mountains above this height, in units, and even less where it is cold.
const TREE_LINE: f32 = 9.0;

/// Mountains that are steeper than this have no trees.
const TOO_STEEP: f32 = 0.9;

/// Where forests grow. `relief` and `weather` have everything that comes before this.
pub fn grow(
    settings: &ClimateSettings,
    map: UVec2,
    land: &[bool],
    relief: &Relief,
    weather: &Weather,
    random: &Rng,
) -> Vec<bool> {
    let pixels = Grid::over(map, 1);
    let grid = weather.grid;
    let pixel_of = |index: usize| pixels.index_at(grid.center(index));
    let shares = |bytes: &[u8]| -> Vec<f32> {
        let bytes = bytes.iter().map(|&byte| f32::from(byte));
        bytes.map(|byte| byte / f32::from(EXTREME)).collect()
    };
    let (dryness, coldness) = (shares(&weather.dryness), shares(&weather.coldness));

    // How good each place is for forests.
    let is_high = grid.fill(|index| match relief.landforms[pixel_of(index)] {
        Landform::Lowland => 0.0,
        Landform::Hills | Landform::Mountains => 1.0,
    });
    let high = grid.blur(&is_high, 2.5);
    let (smallest, largest) = SIZES;
    let size = smallest * (largest / smallest).powf(settings.wood_size);
    let patches = Noise::new(random.fork(0).seed());
    let on_hills = settings.on_hills * (0.3 + 3.0 * settings.on_hills);
    // Noise alone would give many forests edges that run straight along the map.
    let bends = [2, 3].map(|purpose| Noise::new(random.fork(purpose).seed()));
    let favor = grid.fill(|index| {
        let place = Vec2::from_angle(0.6).rotate(grid.center(index) / size);
        let bend = Vec2::from(bends.map(|bend| bend.layered(1.7 * place, 2, 0.5)));
        patches.layered(place + 0.3 * bend, 4, 0.55)
            + 0.7 * weather.rain[index]
            + on_hills * high[index]
            - 1.2 * smooth_step(0.3, 1.0, dryness[index])
            - 0.8 * smooth_step(1.0, 1.9, coldness[index])
    });
    let edges = Noise::new(random.fork(1).seed());
    let favor_at = |pixel: usize| {
        let place = pixels.center(pixel);
        grid.sample(&favor, place) + 0.12 * edges.layered(place / 9.0, 3, 0.6)
    };

    let can_grow = |pixel: usize| {
        let place = pixels.center(pixel);
        if relief.fresh[pixel] >= SHORE || grid.sample(&dryness, place) >= 1.0 {
            return false;
        }
        if relief.landforms[pixel] != Landform::Mountains {
            return true;
        }
        let height = height(relief, map, pixel) / TREE_LINE;
        height + 0.5 * grid.sample(&coldness, place) < 1.0
            && steepness(relief, &pixels, pixel) < TOO_STEEP
    };

    // One pixel of every cell is enough to find out how good a place has to be, so that there is
    // as much forest as the user wants.
    let has_land = land.contains(&true);
    let samples = grid.fill(|index| {
        let pixel = pixel_of(index);
        let counts = land[pixel] || !has_land;
        (counts, (counts && can_grow(pixel)).then(|| favor_at(pixel)))
    });
    let all = samples.iter().filter(|(counts, _)| *counts).count();
    let mut possible: Vec<f32> = samples.into_iter().filter_map(|(_, favor)| favor).collect();
    if settings.forests <= 0.0 || possible.is_empty() {
        return vec![false; pixels.len()];
    }
    let share = settings.forests * all as f32 / possible.len() as f32;
    let least = quantile(&mut possible, 1.0 - share);
    pixels.fill(|pixel| favor_at(pixel) >= least && can_grow(pixel))
}

/// How steep the ground is on a pixel, as the height it rises by over a distance of 1.
fn steepness(relief: &Relief, pixels: &Grid, pixel: usize) -> f32 {
    let (x, y) = (pixel % pixels.width, pixel / pixels.width);
    let at = |x: usize, y: usize| f32::from(relief.elevations[y * pixels.width + x]);
    let east = at((x + 1).min(pixels.width - 1), y) - at(x.saturating_sub(1), y);
    let south = at(x, (y + 1).min(pixels.height - 1)) - at(x, y.saturating_sub(1));
    east.hypot(south) / (2.0 * ELEVATIONS_PER_PIXEL)
}
