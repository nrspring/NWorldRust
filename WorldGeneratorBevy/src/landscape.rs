//! Works out what the land is like: how high it is everywhere, and where there are lowlands,
//! hills and mountains.
//!
//! First ranges are laid over the land (see `ranges.rs`). The ground rises along them while
//! rivers cut into it (`erosion.rs`), and the result is sorted into lowlands, hills and
//! mountains (`landforms.rs`). Finally, passes are opened through the mountains (`passes.rs`).
//!
//! What matters most is how much open land there is, and that all of it can be reached. So the
//! settings say how much of the land is what, and the ground is made to fit.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use bevy::math::{URect, UVec2};
use serde::{Deserialize, Serialize};
use world_view_bevy::{
    grid::{Grid, pixel_size},
    map::{ELEVATIONS_PER_PIXEL, Elevation, LOWEST_LAND, Landform, Relief, SEA_LEVEL},
};

use crate::{erosion, landforms::Landforms, passes, ranges};

/// Everything that decides where mountains and hills are, and how much room they leave.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
// Maps saved before a setting existed get its default.
#[serde(default)]
pub struct MountainSettings {
    /// The same seed and settings always give the same mountains on the same land.
    pub seed: u32,
    /// The share of all land that is mountains, which nothing can cross.
    pub mountains: f32,
    /// The share of all land that is hills.
    pub hills: f32,
    /// The least amount of open land between two ranges, as a share of the map's shorter side.
    pub spacing: f32,
    /// How far from the coast mountains usually are, as a share of the map's shorter side.
    pub coasts: f32,
    /// How long ranges are, from 0 for short ones that stand alone to 1 for ones that reach
    /// from coast to coast.
    pub length: f32,
    /// The usual width of a range, as a share of the map's shorter side.
    pub width: f32,
    /// The number of passes through a range of average length.
    pub passes: u32,
    /// The width of a pass, in map pixels.
    pub pass_width: u32,
    /// How high mountains and hills are, compared to what is usual.
    pub height: f32,
    /// How wild they look, from 0 for soft ones to 1 for ones that are all peaks and cliffs.
    pub ruggedness: f32,
}

impl Default for MountainSettings {
    fn default() -> Self {
        Self {
            seed: 1,
            mountains: 0.12,
            hills: 0.18,
            spacing: 0.1,
            coasts: 0.03,
            length: 0.6,
            width: 0.05,
            passes: 2,
            pass_width: 12,
            height: 1.0,
            ruggedness: 0.5,
        }
    }
}

/// What came of the settings, compared to what was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Facts {
    /// The shares of all land.
    pub lowlands: f32,
    pub hills: f32,
    pub mountains: f32,
    pub passes: usize,
}

impl Facts {
    /// Counts what the pixels are like that are land.
    pub fn new(land: &[bool], landforms: impl Iterator<Item = Landform>, passes: usize) -> Self {
        let mut counts = [0_usize; 3];
        for (landform, _) in landforms.zip(land).filter(|(_, land)| **land) {
            counts[landform as usize] += 1;
        }
        let all = counts.iter().sum::<usize>().max(1) as f32;
        let [lowlands, hills, mountains] = counts.map(|count| count as f32 / all);
        Self {
            lowlands,
            hills,
            mountains,
            passes,
        }
    }
}

pub struct Landscape {
    pub relief: Relief,
    pub facts: Facts,
}

/// Tells how far the work is, and can stop it.
#[derive(Default)]
pub struct Progress {
    /// In millionths.
    done: AtomicU32,
    canceled: AtomicBool,
}

impl Progress {
    const ALL: f32 = 1_000_000.0;

    /// From 0 to 1.
    pub fn share(&self) -> f32 {
        (self.done.load(Ordering::Relaxed) as f32 / Self::ALL).min(1.0)
    }

    pub fn add(&self, share: f32) {
        self.done
            .fetch_add((share * Self::ALL) as u32, Ordering::Relaxed);
    }

    /// Makes the work end soon, without a result.
    pub fn cancel(&self) {
        self.canceled.store(true, Ordering::Relaxed);
    }

    pub fn is_canceled(&self) -> bool {
        self.canceled.load(Ordering::Relaxed)
    }
}

/// Most of the work is done on a grid whose cells are about this large, in units, unless pixels
/// are larger. Only the last details of the ground need every pixel.
pub const CELL: f32 = 1.25;

/// Nothing can be higher than this, in units. It is a little less than what fits into an
/// `Elevation` on the largest map.
const HIGHEST: f32 = 70.0;

/// Only the tallest mountains with extreme settings are higher than this. What is above it gets
/// flatter and flatter, so that they still have peaks.
const VERY_HIGH: f32 = 45.0;

pub fn limited(height: f32) -> f32 {
    if height <= VERY_HIGH {
        return height;
    }
    let room = HIGHEST - VERY_HIGH;
    HIGHEST - room * (-(height - VERY_HIGH) / room).exp()
}

/// Returns nothing if the work is canceled.
pub fn generate(
    settings: &MountainSettings,
    map: UVec2,
    land: &[bool],
    progress: &Progress,
) -> Option<Landscape> {
    let pixels = Grid::over(map, 1);
    let grid = Grid::with_cells(map, CELL);
    let rough_land = grid.fill(|index| land[pixels.index_at(grid.center(index))]);
    let sea: Vec<bool> = rough_land.iter().map(|land| !land).collect();
    let sea_distances = grid.distances(&sea);
    let site = ranges::Site {
        grid,
        land: &rough_land,
        continents: &grid.areas(|index| rough_land[index], false),
        coast: grid.fill(|index| f32::from(sea_distances[index]) * grid.cell),
        short_side: map.min_element() as f32 * pixel_size(map),
        settings,
    };
    let ranges = site.place_ranges();
    let near = site.nearest(&ranges);
    let uplift = site.uplift(&ranges, &near);
    progress.add(0.05);

    let ground = erosion::Site {
        map,
        area: URect::from_corners(UVec2::ZERO, map),
        land,
        uplift: &|place| grid.sample(&uplift, place),
        seed: settings.seed,
        ruggedness: settings.ruggedness,
    };
    let mut heights = erosion::erode(&ground, progress)?;

    let half_width = settings.pass_width as f32 * pixels.cell / 2.0;
    let mut rough_heights = grid.fill(|index| pixels.sample(&heights, grid.center(index)));
    let mut forms = Landforms::new(&grid, &rough_land, &rough_heights, &near, settings);
    // What counts as a mountain doesn't depend on how high the user wants them. Passes never get
    // any steeper, though.
    for height in heights.iter_mut().chain(&mut rough_heights) {
        *height = limited(*height * settings.height);
    }
    let site = passes::Site {
        grid,
        land: &rough_land,
        sea_distances: &sea_distances,
        ranges: &ranges,
        near: &near,
        settings,
        half_width,
    };
    let passes = site.open_passes(&mut rough_heights, &mut forms, progress)?;
    progress.add(0.1);

    let mut landforms = pixels.fill(|index| {
        let is = |values| grid.sample(values, pixels.center(index)) >= 1.0;
        match land[index] {
            true if is(&forms.mountains) => Landform::Mountains,
            true if is(&forms.hills) => Landform::Hills,
            _ => Landform::Lowland,
        }
    });
    for pass in &passes {
        pass.carve(&pixels, land, &mut heights, half_width);
        // Half a pixel more, because pixels aren't exactly in the middle of the pass.
        for index in pass.floor(&pixels, half_width + pixels.cell / 2.0) {
            if landforms[index] == Landform::Mountains {
                landforms[index] = Landform::Hills;
            }
        }
    }
    let elevations = pixels.fill(|index| {
        if !land[index] {
            return SEA_LEVEL;
        }
        let height = heights[index] / pixels.cell * ELEVATIONS_PER_PIXEL;
        (height.round() as Elevation).max(LOWEST_LAND)
    });
    if progress.is_canceled() {
        return None;
    }

    let facts = Facts::new(land, landforms.iter().copied(), passes.len());
    Some(Landscape {
        relief: Relief {
            elevations,
            landforms,
            ..Relief::flat(land.len())
        },
        facts,
    })
}

#[cfg(test)]
mod tests {
    use world_view_bevy::{
        grid::{Areas, NOWHERE},
        map::MAP_SIDE,
    };

    use super::*;
    use crate::continents::{self, ContinentSettings};

    const MAP: UVec2 = UVec2::new(512, 384);

    fn continents(map: UVec2, seed: u32) -> Vec<bool> {
        let settings = ContinentSettings {
            seed,
            ..Default::default()
        };
        continents::generate(&settings, map.x, map.y).pixels
    }

    fn make(settings: &MountainSettings, map: UVec2, land: &[bool]) -> Landscape {
        generate(settings, map, land, &Progress::default()).unwrap()
    }

    #[test]
    fn the_land_is_shared_out_as_asked_for() {
        for seed in 0..4 {
            let land = continents(MAP, seed);
            for (mountains, hills) in [(0.12, 0.18), (0.05, 0.0), (0.2, 0.4), (0.0, 0.3)] {
                let settings = MountainSettings {
                    seed,
                    mountains,
                    hills,
                    ..Default::default()
                };
                let facts = make(&settings, MAP, &land).facts;
                let lowlands = 1.0 - mountains - hills;
                assert!((facts.lowlands - lowlands).abs() < 0.04, "{facts:?}");
                // Passes and too little room can only lead to more open land.
                assert!(facts.mountains < mountains + 0.02, "{facts:?}");
                assert!(facts.mountains >= 0.6 * mountains, "{facts:?}");
            }
        }
    }

    /// The areas in which something that is this many pixels wide can move around.
    fn rooms(grid: &Grid, land: &[bool], landforms: Option<&[Landform]>, width: f32) -> Areas {
        let is_blocked = |index: usize| {
            !land[index] || landforms.is_some_and(|it| it[index] == Landform::Mountains)
        };
        let blocked: Vec<bool> = (0..grid.len()).map(is_blocked).collect();
        let distances = grid.distances(&blocked);
        grid.areas(|index| f32::from(distances[index]) > width / 2.0, false)
    }

    #[test]
    fn everything_as_wide_as_a_pass_can_get_everywhere() {
        for (seed, pass_width, passes, length) in [
            (1, 12, 2, 0.6),
            (2, 4, 0, 1.0),
            (3, 20, 1, 0.8),
            (4, 8, 0, 1.0),
        ] {
            let settings = MountainSettings {
                seed,
                pass_width,
                passes,
                length,
                mountains: 0.2,
                ..Default::default()
            };
            let land = continents(MAP, seed);
            let relief = make(&settings, MAP, &land).relief;
            let grid = Grid::over(MAP, 1);
            // A little narrower, because pixels are only so exact.
            let width = pass_width as f32 - 2.0;
            let without = rooms(&grid, &land, None, width);
            let with = rooms(&grid, &land, Some(&relief.landforms), width);

            // Areas that are one without mountains shouldn't be several with them.
            let mut pieces = vec![Vec::new(); without.sizes.len()];
            for index in 0..grid.len() {
                let (whole, piece) = (without.of[index], with.of[index]);
                if piece != NOWHERE && !pieces[whole as usize].contains(&piece) {
                    pieces[whole as usize].push(piece);
                }
            }
            for pieces in pieces {
                let size = |piece: &u32| with.sizes[*piece as usize] as f32 * grid.cell.powi(2);
                let large = pieces.iter().filter(|piece| size(piece) > 400.0).count();
                assert!(large <= 1, "seed {seed}: {large} separate areas");
            }
        }
    }

    #[test]
    fn mountains_are_high_and_lowlands_are_flat() {
        let land = continents(MAP, 5);
        let relief = make(&MountainSettings::default(), MAP, &land).relief;
        let average = |wanted| {
            let pixels = relief.landforms.iter().zip(&relief.elevations).zip(&land);
            let heights: Vec<f32> = pixels
                .filter(|((landform, _), land)| **land && **landform == wanted)
                .map(|((_, &elevation), _)| f32::from(elevation))
                .collect();
            heights.iter().sum::<f32>() / heights.len() as f32
        };
        let lowlands = average(Landform::Lowland);
        let hills = average(Landform::Hills);
        let mountains = average(Landform::Mountains);
        assert!(lowlands < 0.4 * hills && hills < 0.5 * mountains);
        for (&land, &elevation) in land.iter().zip(&relief.elevations) {
            assert_eq!(land, elevation >= LOWEST_LAND);
        }
    }

    #[test]
    fn the_highest_mountains_have_peaks_on_the_largest_map() {
        let largest = pixel_size(UVec2::splat(*MAP_SIDE.end()));
        let most = limited(1e6) / largest * ELEVATIONS_PER_PIXEL;
        assert!(most < f32::from(Elevation::MAX));
        let mut before = 0.0;
        for height in 1..120 {
            let limited = limited(height as f32);
            assert!(limited > before && limited <= height as f32);
            before = limited;
        }
    }

    #[test]
    fn only_the_seed_and_settings_decide_the_mountains() {
        let land = continents(MAP, 6);
        let elevations = |seed| {
            let settings = MountainSettings {
                seed,
                ..Default::default()
            };
            make(&settings, MAP, &land).relief.elevations
        };
        assert!(elevations(1) == elevations(1));
        assert!(elevations(1) != elevations(2));
    }

    #[test]
    fn a_small_and_a_large_map_look_alike() {
        let facts = [1, 4].map(|scale| {
            let map = UVec2::new(300, 200) * scale;
            make(&MountainSettings::default(), map, &continents(map, 7)).facts
        });
        assert!((facts[0].mountains - facts[1].mountains).abs() < 0.04);
        assert!((facts[0].hills - facts[1].hills).abs() < 0.04);
    }

    #[test]
    fn any_land_will_do() {
        let settings = MountainSettings::default();
        for map in [UVec2::new(64, 64), UVec2::new(300, 64), UVec2::new(65, 201)] {
            let pixels = map.element_product() as usize;
            let nothing = make(&settings, map, &vec![false; pixels]);
            assert_eq!(nothing.relief.elevations, vec![0; pixels]);
            assert_eq!(nothing.facts.passes, 0);

            let everything = make(&settings, map, &vec![true; pixels]);
            assert!(everything.relief.elevations.iter().all(|&it| it > 0));
            let dots: Vec<bool> = (0..pixels).map(|index| index % 3 == 0).collect();
            make(&settings, map, &dots);
        }
    }

    #[test]
    fn extreme_settings_work_too() {
        let land = continents(MAP, 8);
        let changes: [fn(&mut MountainSettings); 12] = [
            |it| it.mountains = 1.0,
            |it| (it.mountains, it.hills) = (0.0, 0.0),
            |it| (it.mountains, it.hills) = (0.5, 0.5),
            |it| (it.mountains, it.spacing, it.coasts) = (0.5, 0.0, 0.0),
            |it| (it.spacing, it.coasts) = (0.25, 0.1),
            |it| it.length = 0.0,
            |it| (it.length, it.width) = (1.0, 0.12),
            |it| it.width = 0.02,
            |it| (it.passes, it.pass_width) = (8, 60),
            |it| (it.passes, it.pass_width) = (0, 2),
            |it| (it.height, it.ruggedness) = (0.3, 0.0),
            |it| (it.height, it.ruggedness) = (2.0, 1.0),
        ];
        for change in changes {
            let mut settings = MountainSettings::default();
            change(&mut settings);
            make(&settings, MAP, &land);
        }
    }
}
