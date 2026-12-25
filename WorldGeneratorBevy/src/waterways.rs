//! Lays lakes and rivers over the land.
//!
//! The ground already has valleys, because rivers cut into it while it was made (see
//! `erosion.rs`). So the water only has to be followed on its way down to the sea. Where enough
//! of it comes together, there is a river (`courses.rs`). Erosion leaves no hollows behind that
//! could be lakes, though. Those are put on the way of some streams (`lakes.rs`), and the ground
//! is shaped to fit.

use std::ops::Range;

use bevy::math::{UVec2, Vec2};
use serde::{Deserialize, Serialize};
use world_view_bevy::{
    grid::{Grid, NOWHERE, share_out, smooth_step},
    map::{
        ELEVATIONS_PER_PIXEL, Elevation, FRESH_PER_PIXEL, LOWEST_LAND, Landform, Relief, SEA_LEVEL,
        SHORE,
    },
    noise::{Noise, Rng},
};

use crate::{
    by_hand::ByHand,
    courses::{Course, Point, lay_courses},
    flow::Flow,
    lakes::{Lake, choose_lakes},
    landscape::{CELL, Progress},
};

/// Everything that decides where lakes and rivers are, and what they look like. Unless noted, a
/// setting runs from 0 to 1.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RiverSettings {
    /// The same seed and settings always give the same lakes and rivers on the same ground.
    pub seed: u32,
    /// How many rivers there are. The more, the smaller are the streams that count as one.
    pub rivers: f32,
    /// How wide they are.
    pub width: f32,
    /// How much they wind where the land is flat.
    pub winding: f32,
    /// How many lakes there are, if there is room for them.
    pub lakes: u32,
    pub lake_size: f32,
    /// The share of the lakes that is in the valleys of mountains and hills.
    pub highland_lakes: f32,
}

impl Default for RiverSettings {
    fn default() -> Self {
        Self {
            seed: 1,
            rivers: 0.5,
            width: 0.35,
            winding: 0.5,
            lakes: 14,
            lake_size: 0.4,
            highland_lakes: 0.4,
        }
    }
}

/// What came of the settings.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Facts {
    /// The rivers that reach the sea.
    pub rivers: usize,
    /// The rivers that flow into another one.
    pub tributaries: usize,
    pub lakes: usize,
    /// How many lakes there was no room for.
    #[serde(default)]
    pub missing_lakes: usize,
}

pub struct Waterways {
    /// The ground with lakes and rivers on it.
    pub relief: Relief,
    pub facts: Facts,
}

/// The land that the water flows over. Most of it is on a coarse grid, and lengths are in units.
pub struct Site<'a> {
    pub settings: &'a RiverSettings,
    pub pixels: Grid,
    /// How high every pixel is, or 0 for the sea.
    pub ground: Vec<f32>,
    pub grid: Grid,
    /// Whether the cells are land. Beyond the edges of the map there is sea.
    pub land: Vec<bool>,
    /// Whether they are among hills or mountains.
    pub high: Vec<bool>,
    pub steepness: Vec<f32>,
    /// How far they are from the sea.
    pub coast: Vec<f32>,
    pub flow: Flow,
    /// How much water is in each stream, as the area that it comes from. That is the area of
    /// the stream, unless the user has changed something.
    pub water: Vec<f32>,
    /// The number of the stream that leaves each cell, or `NOWHERE`.
    pub numbers: Vec<u32>,
    /// The largest stream that flows into each stream, or `NOWHERE`.
    pub feeders: Vec<u32>,
}

/// Flat land rises by this much per unit from the coast on, as far as the water is concerned.
/// Otherwise it wouldn't know where to go.
const LIFT: f32 = 0.006;

/// Land that is higher than this has slopes of its own.
const LIFTED: f32 = 1.0;

/// Up to this distance from the water, in units, the ground can be changed to fit. No distance to
/// the water is larger than this in the relief.
pub const BANKS: f32 = 8.0;

/// How many rows of pixels are worked on at a time.
const ROWS_PER_TASK: usize = 32;

/// Returns nothing if the work is canceled. The relief must not have any fresh water yet.
pub fn generate(
    settings: &RiverSettings,
    by_hand: &[ByHand],
    map: UVec2,
    land: &[bool],
    relief: Relief,
    progress: &Progress,
) -> Option<Waterways> {
    let mut site = Site::new(settings, map, land, &relief);
    progress.add(0.6);
    if progress.is_canceled() {
        return None;
    }

    let random = Rng::new(settings.seed.into());
    let plans = choose_lakes(&site, &mut random.fork(1));
    let missing_lakes = settings.lakes as usize - plans.len();
    let wishes = site.follow(by_hand, plans);
    let (courses, lakes) = lay_courses(&site, &wishes, &random.fork(2));
    progress.add(0.1);
    if progress.is_canceled() {
        return None;
    }

    let mut shaped = Shaped::new(&site.ground);
    shaped.dig_rivers(&site.pixels, &courses);
    progress.add(0.2);
    let is_there = lakes.iter().map(|lake| shaped.fill_lake(&site, lake));
    let lakes = is_there.filter(|is_there| *is_there).count();
    if progress.is_canceled() {
        return None;
    }
    let rivers = courses.iter().filter(|course| course.reaches_sea).count();
    Some(Waterways {
        relief: shaped.finish(&site.pixels, land, relief),
        facts: Facts {
            rivers,
            tributaries: courses.len() - rivers,
            lakes,
            missing_lakes,
        },
    })
}

impl<'a> Site<'a> {
    fn new(settings: &'a RiverSettings, map: UVec2, land: &[bool], relief: &Relief) -> Self {
        let pixels = Grid::over(map, 1);
        let ground = pixels.fill(|index| {
            if land[index] {
                let elevation = relief.elevations[index].max(LOWEST_LAND);
                f32::from(elevation) / ELEVATIONS_PER_PIXEL * pixels.cell
            } else {
                0.0
            }
        });

        let grid = Grid::with_cells(map, CELL);
        let pixel_of = |index: usize| pixels.index_at(grid.center(index));
        let land = grid.fill(|index| {
            let (x, y) = (index % grid.width, index / grid.width);
            let is_inside = x > 0 && y > 0 && x + 1 < grid.width && y + 1 < grid.height;
            is_inside && land[pixel_of(index)]
        });
        let sea: Vec<bool> = land.iter().map(|land| !land).collect();
        let distances = grid.distances(&sea);
        let coast = grid.fill(|index| f32::from(distances[index]) * grid.cell);
        let heights = grid.fill(|index| pixels.sample(&ground, grid.center(index)));
        let ways = Noise::new(settings.seed ^ 0x5EA);
        let lifted = grid.fill(|index| {
            let height = heights[index].max(1e-3);
            let flat = 1.0 - smooth_step(0.2 * LIFTED, LIFTED, height);
            let uneven = 1.0 + 0.9 * ways.layered(grid.center(index) / 45.0, 4, 0.55);
            height + flat * LIFT * coast[index] * uneven.max(0.1)
        });
        let flow = Flow::new(&grid, &land, &lifted, |index| index as u32, settings.seed);

        let streams = &flow.streams;
        let mut numbers = vec![NOWHERE; grid.len()];
        let mut feeders = vec![NOWHERE; streams.len()];
        for (number, stream) in streams.iter().enumerate() {
            numbers[stream.cell as usize] = number as u32;
            if stream.into != NOWHERE {
                let feeder = &mut feeders[stream.into as usize];
                if *feeder == NOWHERE || streams[*feeder as usize].area < stream.area {
                    *feeder = number as u32;
                }
            }
        }
        Self {
            settings,
            high: grid.fill(|index| relief.landforms[pixel_of(index)] != Landform::Lowland),
            steepness: grid.steepness(&grid.blur(&heights, 2.0)),
            pixels,
            ground,
            grid,
            land,
            coast,
            water: flow.streams.iter().map(|stream| stream.area).collect(),
            flow,
            numbers,
            feeders,
        }
    }

    /// The cell that a stream leaves.
    pub fn cell(&self, stream: u32) -> usize {
        self.flow.streams[stream as usize].cell as usize
    }

    /// Where a stream is.
    pub fn place(&self, stream: u32) -> Vec2 {
        self.grid.center(self.cell(stream))
    }

    /// The stream and what flows into it, each time only the largest.
    pub fn upstream(&self, stream: u32) -> impl Iterator<Item = u32> {
        std::iter::successors(Some(stream), |&stream| {
            Some(self.feeders[stream as usize]).filter(|&feeder| feeder != NOWHERE)
        })
    }

    /// The stream and what it flows into, down to the sea.
    pub fn downstream(&self, stream: u32) -> impl Iterator<Item = u32> {
        std::iter::successors(Some(stream), |&stream| {
            Some(self.flow.streams[stream as usize].into).filter(|&into| into != NOWHERE)
        })
    }

    /// How high the ground is at a place.
    pub fn height(&self, place: Vec2) -> f32 {
        self.pixels.sample(&self.ground, place)
    }
}

/// The ground while the water is laid on it, pixel by pixel.
struct Shaped {
    ground: Vec<f32>,
    /// How far each pixel is inside of the nearest water, in units. On land, that is below 0.
    inside: Vec<f32>,
    /// How high that water is.
    levels: Vec<f32>,
}

impl Shaped {
    fn new(ground: &[f32]) -> Self {
        Self {
            ground: ground.to_vec(),
            inside: vec![-BANKS; ground.len()],
            levels: vec![0.0; ground.len()],
        }
    }

    fn dig_rivers(&mut self, pixels: &Grid, courses: &[Course]) {
        // Each group of rows gets the pieces of rivers that are near it.
        let height = ROWS_PER_TASK as f32 * pixels.cell;
        let mut tasks = vec![Vec::new(); pixels.height.div_ceil(ROWS_PER_TASK)];
        let pieces = courses.iter().flat_map(|course| course.points.windows(2));
        for piece in pieces.map(|pair| Piece {
            from: pair[0],
            to: pair[1],
        }) {
            let area = piece.surroundings();
            let first = (area.0.y / height).max(0.0) as usize;
            let last = (area.1.y / height).max(0.0) as usize;
            for task in tasks.iter_mut().take(last + 1).skip(first) {
                task.push(piece);
            }
        }

        let part = ROWS_PER_TASK * pixels.width;
        let water = self
            .inside
            .chunks_mut(part)
            .zip(self.levels.chunks_mut(part));
        let parts = self.ground.chunks_mut(part).zip(water).zip(tasks);
        share_out(
            parts.enumerate(),
            |(task, ((ground, (inside, levels)), pieces))| {
                let top = task * ROWS_PER_TASK;
                let rows = top..top + ground.len() / pixels.width;
                for piece in pieces {
                    piece.visit(pixels, rows.clone(), |index, within, level| {
                        let index = index - top * pixels.width;
                        ground[index] = ground[index].min(level + bank(-within));
                        if within > inside[index] {
                            inside[index] = within;
                            levels[index] = level;
                        }
                    });
                }
            },
        );
    }

    /// Returns whether there is enough room for the lake to be there at all.
    fn fill_lake(&mut self, site: &Site, lake: &Lake) -> bool {
        let Some(water) = lake.fill(site) else {
            return false;
        };
        for (index, within) in water {
            self.ground[index] = self.ground[index].min(lake.level + bank(-within));
            // Where a river flows through the lake, the lake counts.
            if within > 0.0 || within > self.inside[index] {
                self.inside[index] = within;
                self.levels[index] = lake.level;
            }
        }
        true
    }

    fn finish(self, pixels: &Grid, land: &[bool], relief: Relief) -> Relief {
        let fresh = pixels.fill(|index| {
            let inside = self.inside[index] / pixels.cell;
            (f32::from(SHORE) + FRESH_PER_PIXEL * inside).round() as u8
        });
        let elevations = pixels.fill(|index| {
            if !land[index] {
                return SEA_LEVEL;
            }
            let (ground, level, inside) =
                (self.ground[index], self.levels[index], self.inside[index]);
            let height = if fresh[index] >= SHORE {
                level
            } else if inside > -BANKS {
                // Water would run out over lower ground next to it.
                ground.max(level + 0.5 * inside)
            } else {
                ground
            };
            let elevation = height / pixels.cell * ELEVATIONS_PER_PIXEL;
            (elevation.round() as Elevation).max(LOWEST_LAND)
        });
        Relief {
            elevations,
            fresh,
            ..relief
        }
    }
}

/// How high the ground can be at some distance from the water, compared to the water. The sides
/// of a valley get so steep that they end before the banks do.
fn bank(distance: f32) -> f32 {
    let distance = distance.max(0.0);
    distance * (0.3 + distance * (0.1 + 0.04 * distance))
}

/// A short straight piece of a river.
#[derive(Clone, Copy)]
struct Piece {
    from: Point,
    to: Point,
}

impl Piece {
    /// The north-west and the south-east corner of where the river has an effect.
    fn surroundings(&self) -> (Vec2, Vec2) {
        let reach = BANKS + self.from.width.max(self.to.width) / 2.0;
        let (from, to) = (self.from.place, self.to.place);
        (from.min(to) - reach, from.max(to) + reach)
    }

    /// Goes through all pixels around it that are in some rows. Tells how far inside of the
    /// river each one is, and how high the water is there.
    fn visit(&self, pixels: &Grid, rows: Range<usize>, mut visit: impl FnMut(usize, f32, f32)) {
        let Self { from, to } = *self;
        let (first, last) = self.surroundings();
        let first = (first / pixels.cell).max(Vec2::ZERO);
        let last = (last / pixels.cell).max(Vec2::ZERO);
        let columns = first.x as usize..(last.x as usize + 1).min(pixels.width);
        let way = to.place - from.place;
        let length_squared = way.length_squared().max(1e-9);
        for y in rows.start.max(first.y as usize)..rows.end.min(last.y as usize + 1) {
            for x in columns.clone() {
                let index = y * pixels.width + x;
                let offset = pixels.center(index) - from.place;
                let share = (offset.dot(way) / length_squared).clamp(0.0, 1.0);
                let half_width = (from.width + (to.width - from.width) * share) / 2.0;
                let within = half_width - offset.distance(way * share);
                if within > -BANKS {
                    visit(index, within, from.level + (to.level - from.level) * share);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        continents::{self, ContinentSettings},
        landscape::{self, MountainSettings},
    };

    const MAP: UVec2 = UVec2::new(512, 384);

    fn continents(map: UVec2, seed: u32) -> Vec<bool> {
        let settings = ContinentSettings {
            seed,
            ..Default::default()
        };
        continents::generate(&settings, map.x, map.y).pixels
    }

    fn mountains(map: UVec2, land: &[bool], seed: u32) -> Relief {
        let settings = MountainSettings {
            seed,
            ..Default::default()
        };
        let landscape = landscape::generate(&settings, map, land, &Progress::default());
        landscape.unwrap().relief
    }

    fn lay(settings: &RiverSettings, map: UVec2, land: &[bool], relief: Relief) -> Waterways {
        generate(settings, &[], map, land, relief, &Progress::default()).unwrap()
    }

    /// Whether each pixel is a lake or river.
    fn fresh_water(land: &[bool], relief: &Relief) -> Vec<bool> {
        let pixels = land.iter().zip(&relief.fresh);
        pixels
            .map(|(land, fresh)| *land && *fresh >= SHORE)
            .collect()
    }

    #[test]
    fn all_water_has_a_way_to_the_sea() {
        let pixels = Grid::over(MAP, 1);
        for seed in 0..5 {
            let land = continents(MAP, seed);
            let settings = RiverSettings {
                seed,
                ..Default::default()
            };
            let flat = Relief::flat(land.len());
            for relief in [mountains(MAP, &land, seed), flat] {
                let made = lay(&settings, MAP, &land, relief);
                assert!(
                    made.facts.rivers > 5 && made.facts.lakes > 3,
                    "{:?}",
                    made.facts
                );
                let water = fresh_water(&land, &made.relief);
                let waters = pixels.areas(|index| water[index], true);
                let mut reaches_sea = vec![false; waters.sizes.len()];
                for index in (0..pixels.len()).filter(|&index| water[index]) {
                    let mut around = pixels.around(index);
                    reaches_sea[waters.of[index] as usize] |= around.any(|(it, _)| !land[it]);
                }
                assert!(
                    !reaches_sea.contains(&false),
                    "seed {seed}: {reaches_sea:?}"
                );
            }
        }
    }

    #[test]
    fn lakes_are_flat_and_have_shores() {
        let pixels = Grid::over(MAP, 1);
        let land = continents(MAP, 3);
        let settings = RiverSettings {
            rivers: 0.0,
            width: 0.0,
            lake_size: 0.8,
            ..Default::default()
        };
        let made = lay(&settings, MAP, &land, mountains(MAP, &land, 3));
        let water = fresh_water(&land, &made.relief);
        let heights = &made.relief.elevations;
        let mut in_lakes = 0;
        for index in 0..pixels.len() {
            // No river is that wide with these settings.
            let is_lake = land[index] && made.relief.fresh[index] > SHORE + 48;
            in_lakes += usize::from(is_lake);
            let around = || pixels.around(index).map(|(other, _)| other);
            assert!(!is_lake || around().all(|other| heights[other] == heights[index]));
            // Water can fall steeply, but the land next to it is hardly ever lower than all of it
            // there, and only by a little.
            let water_there = around().filter(|&other| water[other]);
            if land[index]
                && !water[index]
                && let Some(level) = water_there.map(|other| heights[other]).min()
            {
                assert!(heights[index] > level - 50);
            }
        }
        assert!(in_lakes > 100, "{in_lakes}");
    }

    #[test]
    fn ground_that_is_far_from_water_stays_as_it_was() {
        let land = continents(MAP, 4);
        let before = mountains(MAP, &land, 4);
        let made = lay(
            &RiverSettings::default(),
            MAP,
            &land,
            mountains(MAP, &land, 4),
        );
        let after = &made.relief;
        assert!(after.landforms == before.landforms);
        let mut unchanged = 0;
        for index in 0..land.len() {
            assert_eq!(land[index], after.elevations[index] > SEA_LEVEL);
            unchanged += usize::from(before.elevations[index] == after.elevations[index]);
            if after.fresh[index] == 0 {
                assert_eq!(before.elevations[index], after.elevations[index]);
            }
        }
        assert!(unchanged > land.len() * 9 / 10);
    }

    #[test]
    fn the_settings_decide_how_much_water_there_is() {
        let land = continents(MAP, 5);
        let facts = |change: fn(&mut RiverSettings)| {
            let mut settings = RiverSettings::default();
            change(&mut settings);
            lay(&settings, MAP, &land, mountains(MAP, &land, 5)).facts
        };
        let few = facts(|it| (it.rivers, it.lakes) = (0.2, 3));
        let many = facts(|it| (it.rivers, it.lakes) = (0.9, 20));
        assert!(many.rivers > 2 * few.rivers && many.tributaries > few.tributaries);
        assert!(few.lakes <= 3 && many.lakes > few.lakes && many.lakes <= 20);
        let none = facts(|it| (it.rivers, it.lakes) = (0.0, 0));
        assert_eq!((none.rivers, none.tributaries, none.lakes), (0, 0, 0));
        // Lakes have rivers of their own.
        let only_lakes = facts(|it| it.rivers = 0.0);
        assert!(only_lakes.lakes > 3 && only_lakes.rivers > 0);
    }

    #[test]
    fn only_the_seed_and_settings_decide_where_the_water_is() {
        let land = continents(MAP, 6);
        let made = |seed| {
            let settings = RiverSettings {
                seed,
                ..Default::default()
            };
            lay(&settings, MAP, &land, mountains(MAP, &land, 6)).relief
        };
        assert!(made(1).fresh == made(1).fresh && made(1).elevations == made(1).elevations);
        assert!(made(1).fresh != made(2).fresh);
    }

    #[test]
    fn a_small_and_a_large_map_look_alike() {
        // On much smaller maps than these, rivers can't be as narrow as they should be.
        let shares = [1, 3].map(|scale| {
            let map = UVec2::new(640, 480) * scale;
            let land = continents(map, 7);
            let relief = mountains(map, &land, 7);
            let made = lay(&RiverSettings::default(), map, &land, relief);
            let water = fresh_water(&land, &made.relief);
            let count = |list: &[bool]| list.iter().filter(|it| **it).count() as f32;
            count(&water) / count(&land)
        });
        assert!(
            shares[1] > 0.6 * shares[0] && shares[1] < 1.6 * shares[0],
            "{shares:?}"
        );
    }

    #[test]
    fn any_land_and_any_settings_will_do() {
        let least = RiverSettings {
            seed: 0,
            rivers: 0.0,
            width: 0.0,
            winding: 0.0,
            lakes: 60,
            lake_size: 0.0,
            highland_lakes: 0.0,
        };
        let most = RiverSettings {
            seed: u32::MAX,
            rivers: 1.0,
            width: 1.0,
            winding: 1.0,
            lakes: 60,
            lake_size: 1.0,
            highland_lakes: 1.0,
        };
        for map in [
            UVec2::new(64, 64),
            UVec2::new(300, 64),
            UVec2::new(65, 1201),
        ] {
            let pixels = map.element_product() as usize;
            let dots: Vec<bool> = (0..pixels).map(|index| index % 3 == 0).collect();
            let lands = [
                vec![false; pixels],
                vec![true; pixels],
                dots,
                continents(map, 8),
            ];
            for settings in [&least, &RiverSettings::default(), &most] {
                for land in &lands {
                    let made = lay(settings, map, land, Relief::flat(pixels)).relief;
                    for (&land, &elevation) in land.iter().zip(&made.elevations) {
                        assert_eq!(land, elevation >= LOWEST_LAND);
                    }
                }
                let relief = mountains(map, &lands[3], 8);
                lay(settings, map, &lands[3], relief);
            }
        }
    }

    #[test]
    fn work_that_is_canceled_ends_without_a_result() {
        let progress = Progress::default();
        progress.cancel();
        let land = continents(MAP, 9);
        let relief = Relief::flat(land.len());
        let settings = RiverSettings::default();
        assert!(generate(&settings, &[], MAP, &land, relief, &progress).is_none());
    }
}
