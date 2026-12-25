//! Grids of values that lie over a map, and what can be worked out from them.
//!
//! Places on them are measured in units instead of pixels. A map of the usual size is as large
//! in units as it is in pixels, and all other maps have the same area. Whatever is a certain
//! number of units wide therefore takes up the same share of any map.

use std::{num::NonZero, sync::Mutex, thread};

use bevy::math::{URect, UVec2, Vec2};

use crate::distance::measure;

/// The square root of the area that every map has, in units.
const MAP_LENGTH: f32 = 887.0;

/// Work on a grid is split up between this many rows at a time.
const ROWS_PER_TASK: usize = 8;

/// This many cores are left for everything else, so that the window stays responsive.
const SPARE_CORES: usize = 2;

/// How large a map pixel is in units.
pub fn pixel_size(map: UVec2) -> f32 {
    MAP_LENGTH / map.as_vec2().element_product().sqrt()
}

/// Says where the cells of a grid are. The values are in lists of their own, row by row from
/// the north-west corner of the map.
#[derive(Clone, Copy)]
pub struct Grid {
    pub width: usize,
    pub height: usize,
    /// The length of a side of a cell, in units.
    pub cell: f32,
}

impl Grid {
    /// A grid with square cells that are a number of map pixels wide.
    pub fn over(map: UVec2, pixels: u32) -> Self {
        Self::part(map, map, pixels)
    }

    /// The same for a part of a map, which has a size of its own.
    pub fn part(map: UVec2, size: UVec2, pixels: u32) -> Self {
        Self {
            width: size.x.div_ceil(pixels) as usize,
            height: size.y.div_ceil(pixels) as usize,
            cell: pixels as f32 * pixel_size(map),
        }
    }

    /// The grid with the largest cells that aren't larger than this, in units. Its cells are
    /// never smaller than a pixel.
    pub fn with_cells(map: UVec2, largest: f32) -> Self {
        let mut pixels = 1;
        while (2 * pixels) as f32 * pixel_size(map) <= largest {
            pixels *= 2;
        }
        Self::over(map, pixels)
    }

    #[allow(clippy::len_without_is_empty, reason = "no grid is empty")]
    pub fn len(&self) -> usize {
        self.width * self.height
    }

    /// The middle of a cell.
    pub fn center(&self, index: usize) -> Vec2 {
        let cell = Vec2::new((index % self.width) as f32, (index / self.width) as f32);
        (cell + 0.5) * self.cell
    }

    /// The cell at a place, or the nearest one if that is outside.
    pub fn index_at(&self, place: Vec2) -> usize {
        let cell = place / self.cell;
        let x = (cell.x.max(0.0) as usize).min(self.width - 1);
        let y = (cell.y.max(0.0) as usize).min(self.height - 1);
        y * self.width + x
    }

    pub fn contains(&self, place: Vec2) -> bool {
        let end = Vec2::new(self.width as f32, self.height as f32) * self.cell;
        place.cmpge(Vec2::ZERO).all() && place.cmplt(end).all()
    }

    /// The value at any place, in between those of the cells around it.
    pub fn sample(&self, values: &[f32], place: Vec2) -> f32 {
        let last = Vec2::new((self.width - 1) as f32, (self.height - 1) as f32);
        let position = (place / self.cell - 0.5).clamp(Vec2::ZERO, last);
        let (x, y) = (position.x as usize, position.y as usize);
        let inside = position - position.floor();
        let (east, south) = ((x + 1).min(self.width - 1), (y + 1).min(self.height - 1));
        let (upper, lower) = (y * self.width, south * self.width);
        let mix = |a: f32, b: f32, share: f32| a + (b - a) * share;
        mix(
            mix(values[upper + x], values[upper + east], inside.x),
            mix(values[lower + x], values[lower + east], inside.x),
            inside.y,
        )
    }

    /// The cells around one, with whether they only touch it at a corner.
    pub fn around(&self, index: usize) -> impl Iterator<Item = (usize, bool)> + use<> {
        const AROUND: [(isize, isize); 8] = [
            (-1, 0),
            (1, 0),
            (0, -1),
            (0, 1),
            (-1, -1),
            (1, -1),
            (-1, 1),
            (1, 1),
        ];
        let Self { width, height, .. } = *self;
        let (x, y) = (index % width, index / width);
        AROUND.into_iter().filter_map(move |(east, south)| {
            let x = x.checked_add_signed(east).filter(|&x| x < width)?;
            let y = y.checked_add_signed(south).filter(|&y| y < height)?;
            Some((y * width + x, east != 0 && south != 0))
        })
    }

    /// Works out a value for every cell, on several cores at once.
    pub fn fill<T: Clone + Default + Send>(&self, value: impl Fn(usize) -> T + Sync) -> Vec<T> {
        let mut values = vec![T::default(); self.len()];
        let part = ROWS_PER_TASK * self.width;
        share_out(values.chunks_mut(part).enumerate(), |(task, values)| {
            for (offset, target) in values.iter_mut().enumerate() {
                *target = value(task * part + offset);
            }
        });
        values
    }

    /// The average of the values around each cell. Those that are nearer count for more.
    pub fn blur(&self, values: &[f32], radius: f32) -> Vec<f32> {
        let radius = (radius / self.cell).round() as usize;
        let mut values = values.to_vec();
        if radius == 0 {
            return values;
        }
        // Three times the plain average is almost the same as a bell curve.
        for _ in 0..3 {
            values = average_along_rows(&values, self.width, radius);
            values = turn(&values, self.width);
            values = average_along_rows(&values, self.height, radius);
            values = turn(&values, self.height);
        }
        values
    }

    /// How steep the ground is in every cell, as the height it rises by over a distance of 1.
    pub fn steepness(&self, heights: &[f32]) -> Vec<f32> {
        self.fill(|index| {
            let (x, y) = (index % self.width, index / self.width);
            let at = |x: usize, y: usize| heights[y * self.width + x];
            let east = at((x + 1).min(self.width - 1), y) - at(x.saturating_sub(1), y);
            let south = at(x, (y + 1).min(self.height - 1)) - at(x, y.saturating_sub(1));
            east.hypot(south) / (2.0 * self.cell)
        })
    }

    /// How far every cell is from the nearest one that is marked, in cells.
    pub fn distances(&self, marked: &[bool]) -> Vec<u16> {
        const FARTHEST: u16 = 2000;
        let mut distances = vec![0; self.len()];
        let all = URect::new(0, 0, self.width as u32, self.height as u32);
        let is_marked = |marked: bool| marked;
        measure(
            marked,
            is_marked,
            self.width as u32,
            all,
            FARTHEST,
            &mut distances,
        );
        distances
    }

    /// Finds the areas that marked cells form together. Cells that only touch at a corner don't
    /// belong together, unless that is asked for.
    pub fn areas(&self, marked: impl Fn(usize) -> bool, over_corners: bool) -> Areas {
        let mut areas = Areas {
            of: vec![NOWHERE; self.len()],
            sizes: Vec::new(),
        };
        let mut next = Vec::new();
        for start in 0..self.len() {
            if areas.of[start] != NOWHERE || !marked(start) {
                continue;
            }
            let area = areas.sizes.len() as u32;
            let mut size = 0;
            areas.of[start] = area;
            next.push(start);
            while let Some(index) = next.pop() {
                size += 1;
                for (neighbor, at_corner) in self.around(index) {
                    if (over_corners || !at_corner)
                        && areas.of[neighbor] == NOWHERE
                        && marked(neighbor)
                    {
                        areas.of[neighbor] = area;
                        next.push(neighbor);
                    }
                }
            }
            areas.sizes.push(size);
        }
        areas
    }
}

/// The area of a cell that doesn't belong to any.
pub const NOWHERE: u32 = u32::MAX;

/// Areas on a grid. They are numbered from 0.
pub struct Areas {
    /// Which area each cell belongs to.
    pub of: Vec<u32>,
    /// How many cells each area has.
    pub sizes: Vec<usize>,
}

impl Areas {
    /// How large the area is that a cell belongs to.
    pub fn size_at(&self, index: usize) -> usize {
        match self.of[index] {
            NOWHERE => 0,
            area => self.sizes[area as usize],
        }
    }
}

/// Does something with every item, on several cores at once.
pub fn share_out<T: Send>(items: impl Iterator<Item = T> + Send, work: impl Fn(T) + Sync) {
    let cores = thread::available_parallelism().map_or(1, NonZero::get);
    let items = Mutex::new(items);
    let next = || items.lock().expect("taking an item never fails").next();
    thread::scope(|scope| {
        for _ in 0..cores.saturating_sub(SPARE_CORES).max(1) {
            scope.spawn(|| {
                while let Some(item) = next() {
                    work(item);
                }
            });
        }
    });
}

/// The value that a share of all values isn't above. The list must not be empty.
pub fn quantile(values: &mut [f32], share: f32) -> f32 {
    let last = values.len() - 1;
    let index = (share.clamp(0.0, 1.0) * last as f32).round() as usize;
    *values.select_nth_unstable_by(index, f32::total_cmp).1
}

/// 0 below `low`, 1 above `high`, and a smooth curve in between.
pub fn smooth_step(low: f32, high: f32, value: f32) -> f32 {
    let share = ((value - low) / (high - low)).clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

fn average_along_rows(values: &[f32], width: usize, radius: usize) -> Vec<f32> {
    let mut averages = vec![0.0; values.len()];
    let part = ROWS_PER_TASK * width;
    let parts = averages.chunks_mut(part).zip(values.chunks(part));
    share_out(parts, |(averages, values)| {
        for (averages, row) in averages.chunks_mut(width).zip(values.chunks(width)) {
            let at = |x: isize| row[x.clamp(0, width as isize - 1) as usize];
            let reach = radius as isize;
            let mut sum: f32 = (-reach..=reach).map(at).sum();
            for (x, average) in averages.iter_mut().enumerate() {
                *average = sum / (2 * radius + 1) as f32;
                let x = x as isize;
                sum += at(x + reach + 1) - at(x - reach);
            }
        }
    });
    averages
}

/// Makes rows out of the columns.
fn turn(values: &[f32], width: usize) -> Vec<f32> {
    let height = values.len() / width;
    let turned = Grid {
        width: height,
        height: width,
        cell: 1.0,
    };
    turned.fill(|index| values[index % height * width + index / height])
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRID: Grid = Grid {
        width: 5,
        height: 3,
        cell: 2.0,
    };

    #[test]
    fn a_map_of_any_size_has_the_same_area_in_units() {
        for (size, pixels) in [((1024, 768), 1), ((400, 300), 1), ((4096, 4096), 4)] {
            let grid = Grid::over(size.into(), pixels);
            let area = grid.len() as f32 * grid.cell * grid.cell;
            assert!((area.sqrt() - MAP_LENGTH).abs() < 1.0);
        }
        // Cells at the edge may reach over it.
        let grid = Grid::over(UVec2::new(65, 64), 4);
        assert_eq!((grid.width, grid.height), (17, 16));
    }

    #[test]
    fn places_and_cells_fit_together() {
        for index in 0..GRID.len() {
            assert_eq!(GRID.index_at(GRID.center(index)), index);
        }
        assert_eq!(GRID.index_at(Vec2::new(-9.0, 99.0)), 10);
        assert!(GRID.contains(Vec2::new(9.9, 5.9)));
        assert!(!GRID.contains(Vec2::new(10.1, 1.0)));

        let values = GRID.fill(|index| index as f32);
        assert_eq!(GRID.sample(&values, GRID.center(7)), 7.0);
        let between = (GRID.center(7) + GRID.center(13)) / 2.0;
        assert_eq!(GRID.sample(&values, between), 10.0);
        assert_eq!(GRID.sample(&values, Vec2::new(100.0, 100.0)), 14.0);
    }

    #[test]
    fn cells_at_the_edge_have_fewer_neighbors() {
        let around = |index| GRID.around(index).map(|it| it.0).collect::<Vec<_>>();
        assert_eq!(around(0), [1, 5, 6]);
        assert_eq!(around(7), [6, 8, 2, 12, 1, 3, 11, 13]);
        assert_eq!(around(14), [13, 9, 8]);
    }

    #[test]
    fn blurring_spreads_a_value_evenly() {
        let grid = Grid {
            width: 41,
            height: 31,
            cell: 1.0,
        };
        let middle = grid.index_at(Vec2::new(20.5, 15.5));
        let values = grid.fill(|index| if index == middle { 1.0 } else { 0.0 });
        let blurred = grid.blur(&values, 3.0);
        assert!((blurred.iter().sum::<f32>() - 1.0).abs() < 0.001);
        assert!((blurred[middle + 4] - blurred[middle + 4 * 41]).abs() < 0.0001);
        assert!(blurred[middle] > blurred[middle + 4] && blurred[middle + 4] > 0.0);
        assert!(grid.blur(&values, 0.2) == values);
    }

    #[test]
    fn areas_are_counted() {
        let marks = b"##..#..#..##..#";
        let is_marked = |index: usize| marks[index] == b'#';
        let areas = GRID.areas(is_marked, false);
        assert_eq!(areas.sizes, [2, 1, 1, 2, 1]);
        assert_eq!((areas.size_at(11), areas.size_at(2)), (2, 0));
        assert_eq!(GRID.areas(is_marked, true).sizes, [5, 1, 1]);
    }

    #[test]
    fn a_quantile_splits_the_values() {
        let mut values = [5.0, 1.0, 4.0, 2.0, 3.0];
        assert_eq!(quantile(&mut values, 0.0), 1.0);
        assert_eq!(quantile(&mut values, 0.5), 3.0);
        assert_eq!(quantile(&mut values, 1.0), 5.0);
    }
}
