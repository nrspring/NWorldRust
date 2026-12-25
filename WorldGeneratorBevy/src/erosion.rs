//! Shapes the ground: some of it is slowly pushed up, while rivers cut into it.
//!
//! The more water comes together in a place, the faster it cuts down. That alone makes branching
//! valleys with ridges between them. The method is from "A very efficient O(n), implicit and
//! parallel method to solve the stream power equation" by Braun and Willett. Slopes that would
//! become too steep slide down.
//!
//! It all starts on a coarse grid, where large valleys form quickly. Finer grids then only have
//! to add what the coarse ones are too coarse for.

use std::{cmp::Reverse, collections::BinaryHeap, sync::Mutex};

use bevy::math::{UVec2, Vec2};

use crate::{
    grid::{Grid, NOWHERE, pixel_size, share_out},
    landscape::Progress,
    noise::Noise,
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

/// How steep a slope usually is before it slides.
const STEEPEST: f32 = 0.95;

struct Stage {
    /// Grids with at least this large cells have this stage.
    cell: f32,
    steps: usize,
    /// How long a step is.
    time: f32,
}

/// The height of every map pixel in units, or 0 for water. `uplift` says how fast the ground
/// rises, on a grid of its own. Returns nothing if the work is canceled.
pub fn erode(
    map: UVec2,
    land: &[bool],
    (uplift_grid, uplift): (&Grid, &[f32]),
    seed: u32,
    progress: &Progress,
) -> Option<Vec<f32>> {
    let pixels = Grid::over(map, 1);
    let mut width = 1_u32;
    while (2 * width) as f32 * pixel_size(map) <= COARSEST {
        width *= 2;
    }
    let bumps = Noise::new(seed ^ 0x77);

    // The finest grid takes about four times as long as the one before, and so on.
    let all: f32 = std::iter::successors(Some(1.0), |work| Some(work / 4.0))
        .take(width.ilog2() as usize + 1)
        .sum();
    let mut last: Option<(Grid, Vec<f32>)> = None;
    loop {
        let grid = Grid::over(map, width);
        let is_land = if width == 1 {
            land.to_vec()
        } else {
            grid.fill(|index| land[pixels.index_at(grid.center(index))])
        };
        let rises = grid.fill(|index| {
            if is_land[index] {
                uplift_grid.sample(uplift, grid.center(index))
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
            let bump = 0.5 + 0.5 * bumps.layered(place / 14.0, 4, 0.6);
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
            land: &is_land,
            rises: &rises,
            seed: seed.wrapping_add(width),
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
    land: &'a [bool],
    rises: &'a [f32],
    seed: u32,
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
        // These stay the same, so there is one of each for every cell.
        let mut nature = vec![Nature::default(); piece.grid.len()];
        for (index, nature) in nature.iter_mut().enumerate() {
            if piece.land[index] {
                let place = place(index);
                let softness = 1.0 + 0.45 * rock.layered(place / 22.0, 4, 0.6);
                let steepness = 1.0 + 0.6 * cliffs.layered(place / 11.0, 3, 0.6);
                *nature = Nature {
                    rise: stage.time * self.rises[self.grid.index_at(place)],
                    softness: stage.time * softness.max(0.3),
                    steepest: STEEPEST * steepness.clamp(0.5, 1.6),
                };
            }
        }

        let mut left = stage.steps;
        while left > 0 && !progress.is_canceled() {
            let steps = left.min(STEPS_PER_FLOW);
            left -= steps;
            let flow = Flow::new(piece, heights, self.seed);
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

/// Where the water goes.
struct Flow {
    streams: Vec<Stream>,
}

/// The water that leaves a cell. Streams are in order from the coast upwards, so every one comes
/// after the one that it flows into.
struct Stream {
    cell: u32,
    /// The number of the stream it flows into, or `NOWHERE` for the sea.
    into: u32,
    /// How far that is.
    length: f32,
    /// The area that all its water comes from.
    area: f32,
}

impl Flow {
    /// Finds the steepest way down from every cell. Where there is none, the water collects in
    /// a pond until it runs over the lowest place in its shore.
    fn new(piece: &Piece, heights: &[f32], seed: u32) -> Self {
        let Piece {
            grid, land, count, ..
        } = piece;
        // Without this, rivers would all run in the eight directions of the grid.
        let shift = |index: usize| {
            let mut bits = (index as u32 ^ seed.rotate_left(16)).wrapping_mul(0x9E37_79B1);
            bits = (bits ^ (bits >> 15)).wrapping_mul(0x2C1B_3C6D);
            bits ^= bits >> 13;
            let share = |bits: u32| (bits & 0xFFFF) as f32 / 65536.0 - 0.5;
            grid.cell * 0.76 * Vec2::new(share(bits), share(bits >> 16))
        };
        let length =
            |a: usize, b: usize| (grid.center(a) + shift(a)).distance(grid.center(b) + shift(b));

        let mut levels = vec![f32::INFINITY; grid.len()];
        let mut numbers = vec![NOWHERE; grid.len()];
        let mut streams = Vec::with_capacity(*count);
        // The lowest shore comes first. Positive numbers are in the same order as their bits.
        let mut shore = BinaryHeap::new();
        let entry =
            |level: f32, index: usize| Reverse(u64::from(level.to_bits()) << 32 | index as u64);
        for index in 0..grid.len() {
            if !land[index] {
                levels[index] = 0.0;
                if grid.around(index).any(|(neighbor, _)| land[neighbor]) {
                    shore.push(entry(0.0, index));
                }
            }
        }
        while let Some(Reverse(bits)) = shore.pop() {
            let index = (bits & u64::from(u32::MAX)) as usize;
            let level = levels[index];
            if land[index] {
                let mut stream = Stream {
                    cell: index as u32,
                    into: NOWHERE,
                    length: grid.cell,
                    area: grid.cell * grid.cell,
                };
                let mut steepest = 0.0;
                for (neighbor, _) in grid.around(index) {
                    if levels[neighbor] < level {
                        let length = length(index, neighbor);
                        let steepness = (level - levels[neighbor]) / length;
                        if steepness > steepest {
                            steepest = steepness;
                            stream.into = numbers[neighbor];
                            stream.length = length;
                        }
                    }
                }
                numbers[index] = streams.len() as u32;
                streams.push(stream);
            }
            for (neighbor, _) in grid.around(index) {
                if levels[neighbor] == f32::INFINITY {
                    // A little higher, so that ponds have a way out as well.
                    levels[neighbor] = heights[neighbor].max(level + 1e-5).max(level.next_up());
                    shore.push(entry(levels[neighbor], neighbor));
                }
            }
        }
        for number in (0..streams.len()).rev() {
            let Stream { into, area, .. } = streams[number];
            if into != NOWHERE {
                streams[into as usize].area += area;
            }
        }
        Self { streams }
    }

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
        let uplift = pixels.fill(|index| if distance(index) < 20.0 { 6.0 } else { 0.1 });
        let heights = erode(MAP, &land, (&pixels, &uplift), seed, &Progress::default());
        (land, heights.unwrap())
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
        let pixels = Grid::over(MAP, 1);
        let progress = Progress::default();
        progress.cancel();
        let everything = vec![true; pixels.len()];
        let uplift = vec![1.0; pixels.len()];
        assert!(erode(MAP, &everything, (&pixels, &uplift), 1, &progress).is_none());
    }
}
