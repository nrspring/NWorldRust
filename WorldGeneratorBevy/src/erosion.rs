//! Shapes the ground: some of it is slowly pushed up, while rivers cut into it.
//!
//! The more water comes together in a place, the faster it cuts down. That alone makes branching
//! valleys with ridges between them. The method is from "A very efficient O(n), implicit and
//! parallel method to solve the stream power equation" by Braun and Willett. Slopes that would
//! become too steep slide down.
//!
//! It all starts on a coarse grid, where large valleys form quickly. Finer grids then only have
//! to add what the coarse ones are too coarse for.

use std::{cmp::Reverse, sync::Mutex};

use bevy::math::{URect, UVec2, Vec2};
use world_view_bevy::{
    grid::{Grid, NOWHERE, pixel_size, share_out},
    noise::Noise,
};

use crate::{
    flow::{Flow, Stream},
    landscape::Progress,
};

/// The coarsest grid has cells that are at most this large, in units.
const COARSEST: f32 = 4.5;

/// How long the ground takes shape on a grid, depending on the size of its cells. It is shorter
/// on finer grids, because less is left to do.
const STAGES: [Stage; 5] = [
    Stage {
        cell: 1.4,
        steps: 44,
        time: 0.2,
    },
    Stage {
        cell: 0.7,
        steps: 24,
        time: 0.12,
    },
    Stage {
        cell: 0.35,
        steps: 12,
        time: 0.08,
    },
    Stage {
        cell: 0.17,
        steps: 8,
        time: 0.05,
    },
    Stage {
        cell: 0.0,
        steps: 4,
        time: 0.04,
    },
];

/// The coarsest grid starts from nothing.
const FIRST_STAGE: Stage = Stage {
    cell: 0.0,
    steps: 112,
    time: 0.25,
};

/// Rivers look for a new way after this many steps.
const STEPS_PER_FLOW: usize = 4;

/// How steep a slope usually is before it slides, and how much more or less that can be with all
/// or none of the ruggedness.
const STEEPEST: f32 = 0.95;
const STEEPER: f32 = 1.6;

/// The part of a map that is worked on starts at a multiple of this many pixels. That way, grids
/// of all sizes have their cells in the same places as if it were the whole map.
pub const BLOCK: u32 = 32;

struct Stage {
    /// Grids with at least this large cells have this stage.
    cell: f32,
    steps: usize,
    /// How long a step is.
    time: f32,
}

/// What is shaped, and how.
pub struct Site<'a> {
    pub map: UVec2,
    /// The part of the map that is worked on.
    pub area: URect,
    /// Which pixels in there are land. Water leaves it wherever it ends.
    pub land: &'a [bool],
    /// How fast the ground rises at a place on the map.
    pub uplift: &'a (dyn Fn(Vec2) -> f32 + Sync),
    pub seed: u32,
    /// From 0 for soft slopes to 1 for wild cliffs.
    pub ruggedness: f32,
}

/// The height of every pixel in units, or 0 where there is no land. Returns nothing if the work
/// is canceled.
pub fn erode(site: &Site, progress: &Progress) -> Option<Vec<f32>> {
    let &Site {
        map, area, land, ..
    } = site;
    assert_eq!(area.min % BLOCK, UVec2::ZERO);
    let pixels = Grid::part(map, area.size(), 1);
    let corner = area.min.as_vec2() * pixels.cell;
    let mut width = 1_u32;
    while (2 * width) as f32 * pixel_size(map) <= COARSEST && width < BLOCK {
        width *= 2;
    }
    let bumps = Noise::new(site.seed ^ 0x77);

    // The finest grid takes about four times as long as the one before, and so on.
    let all: f32 = std::iter::successors(Some(1.0), |work| Some(work / 4.0))
        .take(width.ilog2() as usize + 1)
        .sum();
    let mut last: Option<(Grid, Vec<f32>)> = None;
    loop {
        let grid = Grid::part(map, area.size(), width);
        let is_land = if width == 1 {
            land.to_vec()
        } else {
            grid.fill(|index| land[pixels.index_at(grid.center(index))])
        };
        let rises = grid.fill(|index| {
            if is_land[index] {
                (site.uplift)(corner + grid.center(index))
            } else {
                0.0
            }
        });
        let mut heights = grid.fill(|index| {
            if !is_land[index] {
                return 0.0;
            }
            // Water needs something to start from.
            let place = grid.center(index);
            let bump = 0.5 + 0.5 * bumps.layered((corner + place) / 14.0, 4, 0.6);
            match &last {
                None => 0.3 + bump,
                Some((grid, heights)) => {
                    grid.sample(heights, place) + 0.05 + 0.25 * bump * rises[index].min(1.0)
                }
            }
        });
        let stage = match last {
            None => &FIRST_STAGE,
            Some(_) => STAGES
                .iter()
                .find(|stage| grid.cell >= stage.cell)
                .expect("the last stage has cells of any size"),
        };
        let ground = Ground {
            grid,
            corner,
            first: area.min / width,
            columns: map.x.div_ceil(width),
            land: &is_land,
            rises: &rises,
            seed: site.seed.wrapping_add(width),
            ruggedness: site.ruggedness,
        };
        let share = 0.75 / (width * width) as f32 / all;
        ground.shape(stage, &mut heights, share, progress)?;
        if width == 1 {
            return Some(heights);
        }
        last = Some((grid, heights));
        width /= 2;
    }
}

struct Ground<'a> {
    grid: Grid,
    /// Where on the map the grid starts.
    corner: Vec2,
    /// The same as a number of cells, and how many cells there are from one side of the map to
    /// the other.
    first: UVec2,
    columns: u32,
    land: &'a [bool],
    rises: &'a [f32],
    seed: u32,
    ruggedness: f32,
}

/// A piece of land that water can't cross to another, cut out of the grid.
struct Piece {
    grid: Grid,
    /// Where the cut starts, in cells of the whole grid. It has an empty border around it.
    start: (usize, usize),
    /// Which cells of the cut are part of this land.
    land: Vec<bool>,
    count: usize,
}

impl Ground<'_> {
    /// Works on all pieces of land at once, because none of them affects the others.
    fn shape(
        &self,
        stage: &Stage,
        heights: &mut [f32],
        share: f32,
        progress: &Progress,
    ) -> Option<()> {
        let mut pieces = self.pieces();
        pieces.sort_by_key(|piece| Reverse(piece.count));
        let all: usize = pieces.iter().map(|piece| piece.count).sum();
        let finished = Mutex::new(heights);
        share_out(pieces.into_iter(), |piece| {
            let whole = |index: usize| {
                let (x, y) = (index % piece.grid.width, index / piece.grid.width);
                (y + piece.start.1 - 1) * self.grid.width + x + piece.start.0 - 1
            };
            let read = |values: &[f32]| -> Vec<f32> {
                let cells = piece.land.iter().enumerate();
                cells
                    .map(|(index, &land)| if land { values[whole(index)] } else { 0.0 })
                    .collect()
            };
            let mut shaped = read(&finished.lock().expect("nothing fails while it is locked"));
            let share = share * piece.count as f32 / all as f32;
            self.shape_piece(&piece, stage, &mut shaped, share, progress);
            let mut heights = finished.lock().expect("nothing fails while it is locked");
            for (index, height) in shaped.into_iter().enumerate() {
                if piece.land[index] {
                    heights[whole(index)] = height;
                }
            }
        });
        (!progress.is_canceled()).then_some(())
    }

    fn pieces(&self) -> Vec<Piece> {
        let areas = self.grid.areas(|index| self.land[index], true);
        let width = self.grid.width;
        let mut bounds = vec![(usize::MAX, usize::MAX, 0, 0); areas.sizes.len()];
        for (index, &area) in areas.of.iter().enumerate() {
            if area != NOWHERE {
                let (x, y) = (index % width, index / width);
                let (west, north, east, south) = &mut bounds[area as usize];
                *west = x.min(*west);
                *north = y.min(*north);
                *east = x.max(*east);
                *south = y.max(*south);
            }
        }
        let bounds = bounds.into_iter().zip(&areas.sizes).enumerate();
        bounds
            .map(|(area, ((west, north, east, south), &count))| {
                let grid = Grid {
                    width: east - west + 3,
                    height: south - north + 3,
                    cell: self.grid.cell,
                };
                let mut land = vec![false; grid.len()];
                for y in north..=south {
                    let row = &mut land[(y - north + 1) * grid.width + 1..][..east - west + 1];
                    for (x, land) in row.iter_mut().enumerate() {
                        *land = areas.of[y * width + west + x] == area as u32;
                    }
                }
                Piece {
                    grid,
                    start: (west, north),
                    land,
                    count,
                }
            })
            .collect()
    }

    fn shape_piece(
        &self,
        piece: &Piece,
        stage: &Stage,
        heights: &mut [f32],
        share: f32,
        progress: &Progress,
    ) {
        let (rock, cliffs) = (
            Noise::new(self.seed ^ 0xABCD),
            Noise::new(self.seed ^ 0xC11F),
        );
        let start = Vec2::new(piece.start.0 as f32, piece.start.1 as f32) - 1.0;
        let place = |index: usize| piece.grid.center(index) + start * self.grid.cell;
        // Both are 1 for the usual mountains.
        let uneven = 2.0 * self.ruggedness;
        let steeper = STEEPER.powf(uneven - 1.0);
        let steepest = 1.0 + 0.6 * uneven.max(1.0);
        // These stay the same, so there is one of each for every cell.
        let mut nature = vec![Nature::default(); piece.grid.len()];
        for (index, nature) in nature.iter_mut().enumerate() {
            if piece.land[index] {
                let place = place(index);
                let on_map = self.corner + place;
                let softness = 1.0 + 0.45 * uneven * rock.layered(on_map / 22.0, 4, 0.6);
                let steepness = 1.0 + 0.6 * uneven * cliffs.layered(on_map / 11.0, 3, 0.6);
                *nature = Nature {
                    rise: stage.time * self.rises[self.grid.index_at(place)],
                    softness: stage.time * softness.max(0.3),
                    steepest: STEEPEST * steeper * steepness.clamp(0.5, steepest),
                };
            }
        }

        // The border can be outside of the map, but no land is.
        let number_of = |index: usize| {
            let (x, y) = (index % piece.grid.width, index / piece.grid.width);
            let x = (x + piece.start.0) as u32 + self.first.x;
            let y = (y + piece.start.1) as u32 + self.first.y;
            y.wrapping_mul(self.columns).wrapping_add(x)
        };
        let mut left = stage.steps;
        while left > 0 && !progress.is_canceled() {
            let steps = left.min(STEPS_PER_FLOW);
            left -= steps;
            let flow = Flow::new(&piece.grid, &piece.land, heights, number_of, self.seed);
            flow.run(steps, &nature, heights);
            progress.add(share * steps as f32 / stage.steps as f32);
        }
    }
}

/// What the ground is like in a cell.
#[derive(Clone, Copy, Default)]
struct Nature {
    /// How much it rises in a step.
    rise: f32,
    /// How easily rivers cut into it in a step.
    softness: f32,
    /// How steep it can be.
    steepest: f32,
}

impl Flow {
    /// Lets the ground rise and the rivers cut for a number of steps.
    fn run(&self, steps: usize, nature: &[Nature], heights: &mut [f32]) {
        // Everything in the order of the streams, which is a lot faster to go through.
        let mut levels: Vec<f32> = self.each(|stream| heights[stream.cell as usize]);
        let nature: Vec<Nature> = self.each(|stream| {
            let nature = nature[stream.cell as usize];
            Nature {
                rise: nature.rise,
                softness: nature.softness * stream.area.sqrt() / stream.length,
                steepest: nature.steepest * stream.length,
            }
        });
        for _ in 0..steps {
            for (number, (stream, nature)) in self.streams.iter().zip(&nature).enumerate() {
                let below = match stream.into {
                    NOWHERE => 0.0,
                    into => levels[into as usize],
                };
                let raised = levels[number] + nature.rise;
                levels[number] = if raised <= below {
                    // Ponds fill up.
                    below + 1e-4
                } else {
                    let cut = nature.softness;
                    let level = (raised + cut * below) / (1.0 + cut);
                    level.min(below + nature.steepest)
                };
            }
        }
        for (stream, level) in self.streams.iter().zip(levels) {
            heights[stream.cell as usize] = level;
        }
    }

    fn each<T>(&self, value: impl Fn(&Stream) -> T) -> Vec<T> {
        self.streams.iter().map(value).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: UVec2 = UVec2::new(160, 120);

    /// A round island whose middle is pushed up.
    fn island(seed: u32) -> (Vec<bool>, Vec<f32>) {
        let pixels = Grid::over(MAP, 1);
        let middle = Vec2::new(80.0, 60.0) * pixels.cell;
        let distance = |index: usize| pixels.center(index).distance(middle) / pixels.cell;
        let land = pixels.fill(|index| distance(index) < 50.0);
        let uplift = |place: Vec2| {
            let is_near = place.distance(middle) < 20.0 * pixels.cell;
            if is_near { 6.0 } else { 0.1 }
        };
        let site = Site {
            seed,
            land: &land,
            uplift: &uplift,
            ..site()
        };
        let heights = erode(&site, &Progress::default());
        (land, heights.unwrap())
    }

    /// Without any land yet.
    fn site() -> Site<'static> {
        Site {
            map: MAP,
            area: URect::from_corners(UVec2::ZERO, MAP),
            land: &[],
            uplift: &|_| 1.0,
            seed: 1,
            ruggedness: 0.5,
        }
    }

    #[test]
    fn the_ground_is_high_where_it_is_pushed_up() {
        let (land, heights) = island(1);
        for (&land, &height) in land.iter().zip(&heights) {
            assert_eq!(land, height > 0.0);
        }
        let at = |x: usize, y: usize| heights[y * 160 + x];
        assert!(at(80, 60) > 10.0);
        assert!(at(38, 60) < 2.0);
    }

    #[test]
    fn water_can_always_flow_down_to_the_sea() {
        let (land, heights) = island(2);
        let grid = Grid::over(MAP, 1);
        let is_pit = |&index: &usize| {
            land[index]
                && grid
                    .around(index)
                    .all(|(neighbor, _)| heights[neighbor] > heights[index])
        };
        let pits = (0..grid.len()).filter(is_pit).count();
        // Some are left from the last step.
        assert!(pits < 40, "{pits} pits");
    }

    #[test]
    fn the_seed_decides_where_the_valleys_are() {
        assert!(island(3).1 == island(3).1);
        assert!(island(3).1 != island(4).1);
    }

    #[test]
    fn work_that_is_canceled_ends_without_a_result() {
        let progress = Progress::default();
        progress.cancel();
        let everything = vec![true; MAP.element_product() as usize];
        let site = Site {
            land: &everything,
            ..site()
        };
        assert!(erode(&site, &progress).is_none());
    }
}
