//! Works out what the weather makes of the land.
//!
//! It gets colder toward one or two edges of the map, and with height. Rain comes from the sea
//! with the wind. Some of it falls all along the way, and most of it where the ground rises, so
//! it is dry far from the sea and behind mountains. Where it is too dry for grass there are
//! deserts, except close to rivers and lakes and in the mountains, and where it is too cold there
//! is always snow. Forests grow on what is left (see `woods.rs`).
//!
//! Like for the mountains, the settings say how much of the land is what. The weather only
//! decides where that is.

use bevy::math::{UVec2, Vec2};
use serde::{Deserialize, Serialize};

use crate::{
    grid::{Grid, NOWHERE, pixel_size, quantile, smooth_step},
    landscape::Progress,
    map::{ELEVATIONS_PER_PIXEL, EXTREME, FRESH_PER_PIXEL, Landform, Relief, SHORE},
    noise::{Noise, Rng},
    woods,
};

/// Everything that decides where there are deserts, snow and forests. Unless noted, a setting
/// runs from 0 to 1.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClimateSettings {
    /// The same seed and settings always give the same climate on the same ground.
    pub seed: u32,
    /// The shares of all land.
    pub forests: f32,
    pub deserts: f32,
    pub snow: f32,
    pub cold: Cold,
    /// Where the wind comes from.
    pub wind: Wind,
    /// How much the weather differs from place to place for no other reason.
    pub variety: f32,
    /// How large forests are, from small woods to ones that cover whole regions.
    pub wood_size: f32,
    /// How much forests keep to the hills, which leaves the lowlands open.
    pub on_hills: f32,
}

impl Default for ClimateSettings {
    fn default() -> Self {
        Self {
            seed: 1,
            forests: 0.3,
            deserts: 0.12,
            snow: 0.1,
            cold: Cold::North,
            wind: Wind::West,
            variety: 0.5,
            wood_size: 0.35,
            on_hills: 0.4,
        }
    }
}

/// The edges of the map where it is cold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cold {
    North,
    South,
    /// It is warm in the middle of the map then.
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wind {
    West,
    North,
    East,
    South,
}

/// The weather is worked out for cells of about this size, in units.
const CELL: f32 = 2.5;

/// Differences in height within less than this, in units, don't matter to the weather.
const SMOOTH: f32 = 5.0;

/// Going up this far, in units, makes it as much colder as crossing half of the map.
const COLD_HEIGHT: f32 = 24.0;

/// How far the wind blows over flat land until it has lost about two thirds of its rain, how far
/// it has to rise for the same, and how far over the sea it needs to get it back. In units.
const DRIES_OVER: f32 = 300.0;
const DRIES_RISING: f32 = 20.0;
const FILLS_OVER: f32 = 90.0;

/// Up to this distance from lakes and rivers, in units, it isn't as dry as elsewhere.
const WATERED: f32 = 9.0;

/// Deserts keep at least this distance from mountains and the hills around them, in units. Up to
/// the second one, they are less likely.
const FOOT: f32 = 4.0;
const FOOTHILLS: f32 = 14.0;

/// Deserts that are smaller than this, in square units, are left out.
const SMALLEST_DESERT: f32 = 200.0;

/// A place where there can't be a desert or snow, whatever the weather is like, has at most this
/// much of `EXTREME`. More than that would already look like it.
const MODERATE: u8 = 100;

/// How wide the bands are in which grassland slowly turns into something else, as differences in
/// dryness and coldness.
const STEPPE: f32 = 0.3;
const TUNDRA: f32 = 0.16;

/// With a smaller share of the land than this, those bands are narrower.
const FULL_BANDS: f32 = 0.05;

/// The weather on a coarse grid. The bytes are the same as in `map::Cover`.
pub struct Weather {
    pub grid: Grid,
    pub dryness: Vec<u8>,
    pub coldness: Vec<u8>,
    /// How much rain falls, from 0 to 1.
    pub rain: Vec<f32>,
}

/// What comes of the settings.
pub struct Outcome {
    pub weather: Weather,
    /// Where forests grow, pixel by pixel.
    pub woods: Vec<bool>,
}

/// The land below the weather.
struct Site<'a> {
    settings: &'a ClimateSettings,
    grid: Grid,
    land: Vec<bool>,
    /// In units.
    heights: Vec<f32>,
    /// How far it is to the nearest lake or river, in units.
    fresh: Vec<f32>,
    /// The same for the nearest mountain, or a hill that belongs to one.
    mountains: Vec<f32>,
    random: Rng,
}

/// The grid that the weather is worked out on.
pub fn grid(map: UVec2) -> Grid {
    Grid::with_cells(map, CELL)
}

/// Returns nothing if the work is canceled. `relief` has everything that comes before this.
pub fn generate(
    settings: &ClimateSettings,
    map: UVec2,
    land: &[bool],
    relief: &Relief,
    progress: &Progress,
) -> Option<Outcome> {
    let site = Site::new(settings, map, land, relief);
    progress.add(0.3);
    if progress.is_canceled() {
        return None;
    }
    let rain = site.rain();
    let coldness = site.coldness();
    let dryness = site.dryness(&rain, &coldness);
    let weather = Weather {
        grid: site.grid,
        dryness,
        coldness,
        rain,
    };
    progress.add(0.3);
    if progress.is_canceled() {
        return None;
    }
    let woods = woods::grow(settings, map, land, relief, &weather, &site.random.fork(3));
    (!progress.is_canceled()).then_some(Outcome { weather, woods })
}

impl<'a> Site<'a> {
    fn new(settings: &'a ClimateSettings, map: UVec2, land: &[bool], relief: &Relief) -> Self {
        let pixels = Grid::over(map, 1);
        let grid = grid(map);
        let pixel_of = |index: usize| pixels.index_at(grid.center(index));
        let heights = grid.fill(|index| match land[pixel_of(index)] {
            true => height(relief, map, pixel_of(index)),
            false => 0.0,
        });
        // Many rivers are narrower than a cell.
        let side = (grid.cell / pixels.cell).round() as usize;
        let least = SHORE - (FRESH_PER_PIXEL / 2.0) as u8;
        let has_water = grid.fill(|index| {
            let (left, top) = (index % grid.width * side, index / grid.width * side);
            let rows = top..(top + side).min(pixels.height);
            let columns = left..(left + side).min(pixels.width);
            rows.flat_map(|y| columns.clone().map(move |x| y * pixels.width + x))
                .any(|pixel| relief.fresh[pixel] >= least && land[pixel])
        });
        let landforms = grid.fill(|index| match land[pixel_of(index)] {
            true => relief.landforms[pixel_of(index)],
            false => Landform::Lowland,
        });
        // Hills that are on their own somewhere in the lowlands don't count.
        let ranges = grid.areas(|index| landforms[index] != Landform::Lowland, true);
        let mut has_mountains = vec![false; ranges.sizes.len()];
        for index in (0..grid.len()).filter(|&index| landforms[index] == Landform::Mountains) {
            has_mountains[ranges.of[index] as usize] = true;
        }
        let is_range = |index: usize| {
            let range = ranges.of[index];
            range != NOWHERE && has_mountains[range as usize]
        };
        let distances = |marked: &[bool]| -> Vec<f32> {
            let distances = grid.distances(marked).into_iter();
            distances.map(|it| f32::from(it) * grid.cell).collect()
        };
        Self {
            settings,
            land: grid.fill(|index| land[pixel_of(index)]),
            heights: grid.blur(&heights, SMOOTH),
            fresh: distances(&has_water),
            mountains: distances(&grid.fill(is_range)),
            grid,
            random: Rng::new(settings.seed.into()),
        }
    }

    /// Follows the wind across the map, side by side in all lanes.
    fn rain(&self) -> Vec<f32> {
        let Grid {
            width,
            height,
            cell,
        } = self.grid;
        let wind = self.settings.wind;
        let (steps, lanes) = match wind {
            Wind::West | Wind::East => (width, height),
            Wind::North | Wind::South => (height, width),
        };
        let cell_at = |step: usize, lane: usize| match wind {
            Wind::West => lane * width + step,
            Wind::East => lane * width + width - 1 - step,
            Wind::North => step * width + lane,
            Wind::South => (height - 1 - step) * width + lane,
        };
        // How much rain is in the air, and how high the ground was one step before. There is
        // sea all around the map.
        let mut air = vec![1.0_f32; lanes];
        let mut last = vec![0.0_f32; lanes];
        let mut rain = vec![0.0; self.grid.len()];
        for step in 0..steps {
            for lane in 0..lanes {
                let index = cell_at(step, lane);
                let height = self.heights[index];
                let rise = (height - std::mem::replace(&mut last[lane], height)).max(0.0);
                let air = &mut air[lane];
                // Where the ground rises, more of it falls.
                rain[index] = *air * (1.0 + 2.0 * rise / cell).min(1.5);
                if self.land[index] {
                    *air *= (-cell / DRIES_OVER - rise / DRIES_RISING).exp();
                } else {
                    *air += (1.0 - *air) * (1.0 - (-cell / FILLS_OVER).exp());
                }
            }
            // The wind isn't the same all the time, so neighboring lanes mix.
            let mut before = air[0];
            for lane in 0..lanes {
                let next = air[(lane + 1).min(lanes - 1)];
                let here = air[lane];
                air[lane] = 0.7 * here + 0.15 * (before + next);
                before = here;
            }
        }
        let mut rain = self.grid.blur(&rain, 2.0 * SMOOTH);
        for rain in &mut rain {
            *rain = rain.min(1.0);
        }
        rain
    }

    /// How cold a place is because of where it is on the map, from 0 to 1.
    fn latitude(&self, place: Vec2) -> f32 {
        let south = place.y / (self.grid.height as f32 * self.grid.cell);
        match self.settings.cold {
            Cold::North => 1.0 - south,
            Cold::South => south,
            Cold::Both => (2.0 * south - 1.0).abs(),
        }
    }

    /// Differences that have no other reason, for one purpose.
    fn whims(&self, purpose: usize) -> impl Fn(Vec2) -> f32 + Sync + use<> {
        let noise = Noise::new(self.random.fork(purpose).seed());
        let variety = self.settings.variety;
        move |place| {
            // Even without any variety, no border is a straight line.
            (0.04 + 0.3 * variety) * noise.layered(place / 230.0, 3, 0.5)
                + 0.045 * noise.layered(place / 28.0, 4, 0.6)
        }
    }

    fn coldness(&self) -> Vec<u8> {
        let whims = self.whims(1);
        let coldness = self.grid.fill(|index| {
            let place = self.grid.center(index);
            self.latitude(place) + 0.5 * self.heights[index] / COLD_HEIGHT + whims(place)
        });
        self.in_bytes(&coldness, self.settings.snow, TUNDRA, |_| 0.0)
    }

    fn dryness(&self, rain: &[f32], coldness: &[u8]) -> Vec<u8> {
        let whims = self.whims(2);
        let dryness = self.grid.fill(|index| {
            let place = self.grid.center(index);
            let cold = f32::from(coldness[index]) / f32::from(EXTREME);
            let watered = 1.0 - smooth_step(0.2 * WATERED, WATERED, self.fresh[index]);
            1.0 - rain[index] + 0.45 * (1.0 - self.latitude(place)) + whims(place)
                - 0.6 * smooth_step(0.0, 1.0, cold)
                - 0.5 * watered
        });
        let hurdle = |index: usize| {
            let mountains = self.mountains[index];
            match coldness[index] < EXTREME && mountains > FOOT {
                true => 0.8 * (1.0 - smooth_step(0.0, FOOTHILLS, mountains)),
                false => f32::INFINITY,
            }
        };
        let mut dryness = self.in_bytes(&dryness, self.settings.deserts, STEPPE, hurdle);
        let is_desert = |index: usize| self.land[index] && dryness[index] >= EXTREME;
        let deserts = self.grid.areas(is_desert, true);
        let smallest = SMALLEST_DESERT / self.grid.cell.powi(2);
        for (dryness, &desert) in dryness.iter_mut().zip(&deserts.of) {
            if desert != NOWHERE && (deserts.sizes[desert as usize] as f32) < smallest {
                *dryness = (*dryness).min(MODERATE);
            }
        }
        dryness
    }

    /// Turns values into bytes, so that a share of the land gets `EXTREME` or more. Just below it,
    /// the bytes fall to 0 within a difference of `band`. The `hurdle` is how much higher a value
    /// has to be for `EXTREME` in some place. Where that can't be at all, it is infinite.
    fn in_bytes(
        &self,
        values: &[f32],
        share: f32,
        band: f32,
        hurdle: impl Fn(usize) -> f32 + Sync,
    ) -> Vec<u8> {
        let has_land = self.land.contains(&true);
        let counts = |&index: &usize| self.land[index] || !has_land;
        let all = (0..values.len()).filter(counts).count();
        let mut possible: Vec<f32> = (0..values.len())
            .filter(counts)
            .map(|index| values[index] - hurdle(index))
            .filter(|value| value.is_finite())
            .collect();
        if share <= 0.0 || possible.is_empty() {
            return vec![0; values.len()];
        }
        let share_of_possible = share * all as f32 / possible.len() as f32;
        let border = quantile(&mut possible, 1.0 - share_of_possible);
        let band = band * (share / FULL_BANDS).min(1.0);
        self.grid.fill(|index| {
            let byte = |value: f32| {
                let share = 1.0 + (value - border) / band;
                (share * f32::from(EXTREME)).clamp(0.0, 255.0) as u8
            };
            let moderate = byte(values[index]).min(MODERATE);
            byte(values[index] - hurdle(index)).max(moderate)
        })
    }
}

/// How high the ground is on a pixel, in units.
pub fn height(relief: &Relief, map: UVec2, pixel: usize) -> f32 {
    f32::from(relief.elevations[pixel]) / ELEVATIONS_PER_PIXEL * pixel_size(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        continents::{self, ContinentSettings},
        landscape::{self, MountainSettings},
        map::Landform,
        waterways::{self, RiverSettings},
    };

    const MAP: UVec2 = UVec2::new(512, 384);

    fn continents(map: UVec2, seed: u32) -> Vec<bool> {
        let settings = ContinentSettings {
            seed,
            ..Default::default()
        };
        continents::generate(&settings, map.x, map.y).pixels
    }

    /// Mountains with rivers.
    fn ground(map: UVec2, land: &[bool]) -> Relief {
        let progress = Progress::default();
        let mountains = MountainSettings::default();
        let made = landscape::generate(&mountains, map, land, &progress).unwrap();
        let rivers = RiverSettings::default();
        let made = waterways::generate(&rivers, &[], map, land, made.relief, &progress);
        made.unwrap().relief
    }

    fn make(settings: &ClimateSettings, map: UVec2, land: &[bool], relief: &Relief) -> Outcome {
        generate(settings, map, land, relief, &Progress::default()).unwrap()
    }

    /// The share of the land on which something is the case, and where the middle of that is.
    fn found(map: UVec2, land: &[bool], is: impl Fn(usize) -> bool) -> (f32, Vec2) {
        let pixels = Grid::over(map, 1);
        let all = land.iter().filter(|land| **land).count();
        let found = (0..land.len()).filter(|&index| land[index] && is(index));
        let places: Vec<Vec2> = found.map(|index| pixels.center(index)).collect();
        let middle = places.iter().sum::<Vec2>() / places.len().max(1) as f32;
        (places.len() as f32 / all as f32, middle)
    }

    /// The same for snow, deserts and forests.
    fn shares(map: UVec2, land: &[bool], climate: &Outcome) -> [(f32, Vec2); 3] {
        let pixels = Grid::over(map, 1);
        let weather = &climate.weather;
        let is_extreme = |bytes: &[u8], index| {
            let cell = weather.grid.index_at(pixels.center(index));
            bytes[cell] >= EXTREME
        };
        [
            found(map, land, |index| is_extreme(&weather.coldness, index)),
            found(map, land, |index| is_extreme(&weather.dryness, index)),
            found(map, land, |index| climate.woods[index]),
        ]
    }

    #[test]
    fn the_land_is_shared_out_as_asked_for() {
        for seed in 0..3 {
            let land = continents(MAP, seed);
            let relief = ground(MAP, &land);
            for (snow, deserts, forests) in [
                (0.1, 0.12, 0.3),
                (0.0, 0.0, 0.0),
                (0.3, 0.0, 0.6),
                (0.05, 0.4, 0.05),
                (0.5, 0.5, 0.1),
            ] {
                let settings = ClimateSettings {
                    seed,
                    snow,
                    deserts,
                    forests,
                    ..Default::default()
                };
                let climate = make(&settings, MAP, &land, &relief);
                let found = shares(MAP, &land, &climate).map(|(share, _)| share);
                // There is only so much land without snow outside of the mountains.
                let site = Site::new(&settings, MAP, &land, &relief);
                let pixels = Grid::over(MAP, 1);
                let (room, _) = self::found(MAP, &land, |index| {
                    let cell = site.grid.index_at(pixels.center(index));
                    site.mountains[cell] > FOOT && climate.weather.coldness[cell] < EXTREME
                });
                let wanted = [snow, deserts.min(room), forests];
                for (found, wanted) in found.into_iter().zip(wanted) {
                    assert!((found - wanted).abs() < 0.03, "{found} for {settings:?}");
                }
            }
        }
    }

    #[test]
    fn it_is_cold_where_the_user_wants_it() {
        let land = vec![true; MAP.element_product() as usize];
        let relief = Relief::flat(land.len());
        let height = MAP.y as f32 * pixel_size(MAP);
        for (cold, expected) in [(Cold::North, 0.0..0.3), (Cold::South, 0.7..1.0)] {
            let settings = ClimateSettings {
                cold,
                ..Default::default()
            };
            let climate = make(&settings, MAP, &land, &relief);
            let [(_, snow), (_, desert), _] = shares(MAP, &land, &climate);
            assert!(expected.contains(&(snow.y / height)), "{cold:?}: {snow}");
            assert!(!expected.contains(&(desert.y / height)));
        }
        let settings = ClimateSettings {
            cold: Cold::Both,
            snow: 0.3,
            ..Default::default()
        };
        let weather = make(&settings, MAP, &land, &relief).weather;
        let width = weather.grid.width;
        let snowy = |y: usize| {
            let row = &weather.coldness[y * width..(y + 1) * width];
            row.iter().filter(|&&it| it >= EXTREME).count()
        };
        let last = weather.grid.height - 1;
        for edge in [0, last] {
            assert!(snowy(edge) > 9 * snowy(last / 2), "{}", snowy(edge));
        }
    }

    #[test]
    fn it_is_dry_behind_mountains_and_wet_before_them() {
        let pixels = Grid::over(MAP, 1);
        // A wall from north to south in the middle of a land that has sea on both sides.
        let x = |index: usize| pixels.center(index).x / pixels.cell;
        let land = pixels.fill(|index| (60.0..450.0).contains(&x(index)));
        let mut relief = Relief::flat(land.len());
        relief.elevations = pixels.fill(|index| {
            let distance = (x(index) - 256.0).abs();
            (100.0 * (18.0 - 0.7 * distance).max(0.0)) as i16
        });
        for (wind, is_behind_east) in [(Wind::West, true), (Wind::East, false)] {
            let settings = ClimateSettings {
                wind,
                variety: 0.0,
                snow: 0.0,
                ..Default::default()
            };
            let climate = make(&settings, MAP, &land, &relief);
            let [_, (share, middle), _] = shares(MAP, &land, &climate);
            assert!(share > 0.08, "{share}");
            assert_eq!(middle.x / pixels.cell > 256.0, is_behind_east, "{middle}");
        }
    }

    #[test]
    fn there_are_no_deserts_in_the_mountains() {
        for seed in 0..3 {
            let land = continents(MAP, seed);
            let relief = ground(MAP, &land);
            // Way more than there is dry land.
            let settings = ClimateSettings {
                seed,
                deserts: 0.6,
                snow: 0.0,
                ..Default::default()
            };
            let climate = make(&settings, MAP, &land, &relief);
            let (weather, pixels) = (&climate.weather, Grid::over(MAP, 1));
            let mountains = Site::new(&settings, MAP, &land, &relief).mountains;
            for index in (0..land.len()).filter(|&index| land[index]) {
                let cell = weather.grid.index_at(pixels.center(index));
                if relief.landforms[index] == Landform::Mountains || mountains[cell] == 0.0 {
                    assert!(weather.dryness[cell] <= MODERATE);
                }
            }
        }
    }

    #[test]
    fn a_hill_in_the_lowlands_can_be_in_a_desert() {
        let pixels = Grid::over(MAP, 1);
        let land = vec![true; pixels.len()];
        let mut relief = Relief::flat(land.len());
        let middle = Vec2::new(100.0, 100.0);
        let is_hill = |index: usize| pixels.center(index).distance(middle) < 30.0;
        relief.landforms = pixels.fill(|index| match is_hill(index) {
            true => Landform::Hills,
            false => Landform::Lowland,
        });
        let settings = ClimateSettings::default();
        let distance = |relief: &Relief| {
            let site = Site::new(&settings, MAP, &land, relief);
            site.mountains[site.grid.index_at(middle)]
        };
        assert!(distance(&relief) > FOOTHILLS);
        // But not if there is a mountain on it.
        let top = (0..pixels.len()).find(|&index| is_hill(index)).unwrap();
        for index in top..top + 4 {
            relief.landforms[index + 8 * pixels.width] = Landform::Mountains;
        }
        assert_eq!(distance(&relief), 0.0);
    }

    #[test]
    fn rivers_are_green_even_in_a_desert() {
        let pixels = Grid::over(MAP, 1);
        let land = vec![true; pixels.len()];
        let mut relief = Relief::flat(land.len());
        let middle = pixels.width / 2;
        for y in 0..pixels.height {
            relief.fresh[y * pixels.width + middle] = SHORE + 8;
        }
        let settings = ClimateSettings {
            deserts: 0.8,
            snow: 0.0,
            ..Default::default()
        };
        let weather = make(&settings, MAP, &land, &relief).weather;
        let dry = |distance: usize| {
            let is_there = |index: &usize| (index % pixels.width).abs_diff(middle) == distance;
            let cells = (0..pixels.len())
                .filter(is_there)
                .map(|index| weather.grid.index_at(pixels.center(index)));
            cells.filter(|&it| weather.dryness[it] >= EXTREME).count()
        };
        assert!(3 * dry(1) < dry(25), "{} {}", dry(1), dry(25));
    }

    #[test]
    fn forests_grow_where_they_can() {
        let land = continents(MAP, 5);
        let relief = ground(MAP, &land);
        let settings = ClimateSettings {
            deserts: 0.3,
            ..Default::default()
        };
        let climate = make(&settings, MAP, &land, &relief);
        let pixels = Grid::over(MAP, 1);
        let weather = &climate.weather;
        let wooded = (0..land.len()).filter(|&index| climate.woods[index] && land[index]);
        let (mut all, mut on_mountains) = (0, 0);
        for index in wooded {
            assert!(relief.fresh[index] < SHORE);
            let cell = weather.grid.index_at(pixels.center(index));
            assert!(weather.dryness[cell] < EXTREME + 40);
            all += 1;
            on_mountains += usize::from(relief.landforms[index] == Landform::Mountains);
        }
        assert!(on_mountains < all / 5, "{on_mountains} of {all}");

        // The more they keep to the hills, the fewer there are in the lowlands.
        let in_lowlands = [0.0, 0.5, 1.0].map(|on_hills| {
            let settings = ClimateSettings {
                on_hills,
                forests: 0.15,
                ..settings.clone()
            };
            let climate = make(&settings, MAP, &land, &relief);
            let is_low = |index: usize| relief.landforms[index] == Landform::Lowland;
            found(MAP, &land, |index| climate.woods[index] && is_low(index)).0
        });
        assert!(in_lowlands[0] > in_lowlands[1] && in_lowlands[1] > in_lowlands[2]);
        assert!(in_lowlands[2] < 0.3 * in_lowlands[0], "{in_lowlands:?}");
    }

    #[test]
    fn maps_of_any_size_and_without_any_land_work() {
        for (map, is_land) in [
            (UVec2::new(64, 64), true),
            (UVec2::new(64, 64), false),
            (UVec2::new(64, 2048), true),
        ] {
            let land = vec![is_land; map.element_product() as usize];
            let relief = Relief::flat(land.len());
            let usual = ClimateSettings::default();
            let climate = make(&usual, map, &land, &relief);
            assert_eq!(climate.woods.len(), land.len());
            assert_eq!(climate.weather.dryness.len(), grid(map).len());
            assert!(make(&usual, map, &land, &relief).woods == climate.woods);
            let other = ClimateSettings { seed: 2, ..usual };
            assert!(make(&other, map, &land, &relief).woods != climate.woods);
        }
    }

    #[test]
    fn it_can_be_canceled() {
        let map = UVec2::splat(64);
        let land = vec![true; 64 * 64];
        let relief = Relief::flat(land.len());
        let progress = Progress::default();
        progress.cancel();
        let settings = ClimateSettings::default();
        assert!(generate(&settings, map, &land, &relief, &progress).is_none());
    }
}
