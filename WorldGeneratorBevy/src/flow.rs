//! Finds out which way water flows over the ground, and where it comes together.

use std::{cmp::Reverse, collections::BinaryHeap};

use bevy::math::Vec2;
use world_view_bevy::grid::{Grid, NOWHERE};

/// Where the water goes.
pub struct Flow {
    pub streams: Vec<Stream>,
}

/// The water that leaves a cell. Streams are in order from the coast upwards, so every one comes
/// after the one that it flows into.
pub struct Stream {
    pub cell: u32,
    /// The number of the stream it flows into, or `NOWHERE` for the sea.
    pub into: u32,
    /// How far that is.
    pub length: f32,
    /// The area that all its water comes from.
    pub area: f32,
}

impl Flow {
    /// Finds the steepest way down from every cell. Where there is none, the water collects in
    /// a pond until it runs over the lowest place in its shore.
    ///
    /// Water only leaves the land where there is some sea on the grid, so there has to be some
    /// around all land. Each cell needs a number of its own, which must not change when the grid
    /// becomes another part of the same map.
    pub fn new(
        grid: &Grid,
        land: &[bool],
        heights: &[f32],
        number_of: impl Fn(usize) -> u32,
        seed: u32,
    ) -> Self {
        // Without this, rivers would all run in the eight directions of the grid.
        let shift = |index: usize| {
            let mut bits = (number_of(index) ^ seed.rotate_left(16)).wrapping_mul(0x9E37_79B1);
            bits = (bits ^ (bits >> 15)).wrapping_mul(0x2C1B_3C6D);
            bits ^= bits >> 13;
            let share = |bits: u32| (bits & 0xFFFF) as f32 / 65536.0 - 0.5;
            grid.cell * 0.76 * Vec2::new(share(bits), share(bits >> 16))
        };
        let length =
            |a: usize, b: usize| (grid.center(a) + shift(a)).distance(grid.center(b) + shift(b));

        let mut levels = vec![f32::INFINITY; grid.len()];
        let mut numbers = vec![NOWHERE; grid.len()];
        let mut streams = Vec::with_capacity(land.iter().filter(|land| **land).count());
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
}

#[cfg(test)]
mod tests {
    use bevy::math::UVec2;

    use super::*;

    #[test]
    fn all_water_flows_down_to_the_sea() {
        // A slope that rises toward the east, with a hollow in the middle of it.
        let grid = Grid::over(UVec2::new(30, 20), 1);
        let place = |index: usize| (index % grid.width, index / grid.width);
        let land = grid.fill(|index| {
            let (x, y) = place(index);
            x > 3 && x < 29 && y > 0 && y < 19
        });
        let is_hollow = |x: usize, y: usize| x.abs_diff(15) < 4 && y.abs_diff(10) < 4;
        let heights = grid.fill(|index| {
            let (x, y) = place(index);
            if is_hollow(x, y) { 1.0 } else { x as f32 }
        });
        let flow = Flow::new(&grid, &land, &heights, |index| index as u32, 5);

        assert_eq!(
            flow.streams.len(),
            land.iter().filter(|land| **land).count()
        );
        let mut seen = vec![false; grid.len()];
        let mut arrives = 0.0;
        for (number, stream) in flow.streams.iter().enumerate() {
            let cell = stream.cell as usize;
            assert!(land[cell] && !seen[cell]);
            seen[cell] = true;
            if stream.into == NOWHERE {
                assert!(grid.around(cell).any(|(neighbor, _)| !land[neighbor]));
                arrives += stream.area;
                continue;
            }
            assert!((stream.into as usize) < number);
            let into = &flow.streams[stream.into as usize];
            assert!(into.area > stream.area);
            let (x, y) = place(cell);
            let (next_x, next_y) = place(into.cell as usize);
            assert!(x.abs_diff(next_x) <= 1 && y.abs_diff(next_y) <= 1);
            if !is_hollow(x, y) {
                assert!(heights[into.cell as usize] <= heights[cell]);
            }
        }
        let all = flow.streams.len() as f32 * grid.cell * grid.cell;
        assert!((arrives - all).abs() < 0.01 * all, "{arrives} of {all}");
    }
}
