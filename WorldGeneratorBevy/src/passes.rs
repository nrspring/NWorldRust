//! Opens passes through the mountains, so that every part of a continent can be reached.
//!
//! A pass is a valley with a flat floor. It goes up to a low saddle and down on the other side,
//! where that takes the least digging.

use std::{cmp::Reverse, collections::BinaryHeap, ops::Range};

use bevy::math::{Rect, Vec2};
use world_view_bevy::{
    grid::{Areas, Grid, NOWHERE, share_out},
    noise::{Noise, Rng},
};

use crate::{
    landforms::Landforms,
    landscape::{MountainSettings, Progress},
    ranges::{MountainRange, Near, STEP},
};

/// How steep the way up is at most.
pub const GRADE: f32 = 0.16;

/// How steep the sides are.
pub const SIDES: f32 = 0.8;

/// How far from the floor its sides can reach, in units. By then they are higher than anything
/// around them.
pub const SIDES_REACH: f32 = 60.0;

/// Passes start and end where it isn't mountainous. If there are fewer mountains than this in
/// between, in units, then there is a way already.
const THINNEST: f32 = 4.0;

/// Open areas that are smaller than this don't need a way in, in square units.
const SMALLEST_AREA: f32 = 300.0;

/// Enough to connect everything on any map.
const MOST_CONNECTIONS: usize = 80;

/// The land around the ranges.
pub struct Site<'a> {
    pub grid: Grid,
    pub land: &'a [bool],
    pub sea_distances: &'a [u16],
    pub ranges: &'a [MountainRange],
    pub near: &'a [Near],
    pub settings: &'a MountainSettings,
    /// Half the width of a pass, in units.
    pub half_width: f32,
}

pub struct Pass {
    /// The middle of the floor, from one end to the other.
    line: Vec<Vec2>,
    /// How high the floor is there.
    floor: Vec<f32>,
    /// How far it is to the nearer end from there.
    to_end: Vec<f32>,
    /// Makes the sides uneven.
    bumps: Noise,
}

impl Site<'_> {
    /// Opens all passes in the heights and the landforms. Returns nothing if the work is
    /// canceled.
    pub fn open_passes(
        &self,
        heights: &mut [f32],
        forms: &mut Landforms,
        progress: &Progress,
    ) -> Option<Vec<Pass>> {
        let mut works = Works {
            site: self,
            heights,
            forms,
            passes: Vec::new(),
            random: Rng::new(self.settings.seed.into()).fork(2000),
        };
        works.open_ranges(progress)?;
        works.connect_rooms(progress)?;
        works.close_leftovers();
        Some(works.passes)
    }

    /// Whether something as wide as a pass has room, this many cells from what is in its way.
    fn fits(&self, distance: u16) -> bool {
        f32::from(distance) * self.grid.cell >= self.half_width
    }

    /// The land where it would have room without any mountains.
    fn wide_land(&self) -> Areas {
        let is_wide = |index: usize| self.land[index] && self.fits(self.sea_distances[index]);
        self.grid.areas(is_wide, false)
    }

    /// The number of cells in the smallest area that matters.
    fn smallest_area(&self) -> usize {
        (SMALLEST_AREA / (self.grid.cell * self.grid.cell)) as usize
    }
}

struct Works<'a> {
    site: &'a Site<'a>,
    heights: &'a mut [f32],
    forms: &'a mut Landforms,
    passes: Vec<Pass>,
    random: Rng,
}

impl Works<'_> {
    /// Opens a pass in each stretch of a range, at the best place there.
    fn open_ranges(&mut self, progress: &Progress) -> Option<()> {
        let ranges = self.site.ranges;
        let wanted = self.site.settings.passes as f32;
        if wanted == 0.0 || ranges.is_empty() {
            return Some(());
        }
        let average = ranges.iter().map(MountainRange::length).sum::<f32>() / ranges.len() as f32;
        for (number, range) in ranges.iter().enumerate() {
            // Not near the ends, where the range peters out anyway.
            let count = range.points.len() as f32;
            let ends = (2.2 * range.width / STEP).min(0.25 * count);
            let middle = count - 2.0 * ends;
            let room = middle * STEP / (4.0 * self.site.half_width + 20.0);
            let passes = (wanted * range.length() / average).round();
            let passes = passes.min(room).max(1.0) as usize;
            for pass in 0..passes {
                if progress.is_canceled() {
                    return None;
                }
                let point =
                    |share: f32| (ends + middle * (pass as f32 + share) / passes as f32) as usize;
                let last = range.points.len().saturating_sub(4);
                self.open_stretch(number, point(0.12).max(3)..point(0.88).min(last) + 1);
            }
        }
        Some(())
    }

    /// Opens a pass between two points of a range, unless there is a way already.
    fn open_stretch(&mut self, range: usize, points: Range<usize>) {
        let Site { grid, near, .. } = *self.site;
        let is_in_stretch = |index: usize| {
            let near = near[index];
            near.range == Some(range as u16)
                && near.distance < 4.0
                && points.contains(&usize::from(near.point))
        };
        let forms = &self.forms;
        let is_beside = |index: usize, is_left: bool| {
            is_in_stretch(index)
                && near[index].is_left == is_left
                && near[index].distance > 0.6
                && !forms.is_mountain(index)
        };
        let path = self.find_way(
            |index| is_beside(index, true),
            |index| is_beside(index, false),
            is_in_stretch,
        );
        let Some(path) = path else {
            return;
        };
        let mountains = path.iter().filter(|&&index| self.forms.is_mountain(index));
        if mountains.count() as f32 * grid.cell >= THINNEST {
            self.open(&path);
        }
    }

    /// Opens passes until something as wide as a pass can get from everywhere to everywhere on
    /// a continent. Only the land itself can be too narrow for that.
    fn connect_rooms(&mut self, progress: &Progress) -> Option<()> {
        let least = self.site.smallest_area();
        let wide = self.site.wide_land();
        for _ in 0..MOST_CONNECTIONS {
            if progress.is_canceled() {
                return None;
            }
            let rooms = self.rooms(&wide);
            let size = |room: u32| match room {
                NOWHERE => 0,
                room => rooms.sizes[room as usize],
            };
            // All others have to lead to the largest room in each piece of land.
            let mut largest = vec![NOWHERE; wide.sizes.len()];
            for (&room, &piece) in rooms.of.iter().zip(&wide.of) {
                if room != NOWHERE && size(room) > size(largest[piece as usize]) {
                    largest[piece as usize] = room;
                }
            }
            let mut places = rooms.of.iter().zip(&wide.of);
            let lost = places
                .find(|&(&room, &piece)| size(room) >= least && room != largest[piece as usize]);
            let Some((&lost, &piece)) = lost else {
                break;
            };
            let path = self.find_way(
                |index| rooms.of[index] == lost,
                |index| rooms.of[index] != lost && size(rooms.of[index]) >= least,
                |index| wide.of[index] == piece,
            );
            let Some(path) = path else {
                break;
            };
            self.open(&path);
        }
        Some(())
    }

    /// The areas where something as wide as a pass can move around.
    fn rooms(&self, wide: &Areas) -> Areas {
        let grid = &self.site.grid;
        let mountains = grid.fill(|index| self.forms.is_mountain(index));
        let distances = grid.distances(&mountains);
        let is_room = |index: usize| wide.of[index] != NOWHERE && self.site.fits(distances[index]);
        grid.areas(is_room, false)
    }

    /// What is open but can't be reached is of no use to anyone, so it becomes mountains.
    fn close_leftovers(&mut self) {
        let Site { grid, land, .. } = *self.site;
        let least = self.site.smallest_area();
        let rooms = self.rooms(&self.site.wide_land());
        let is_open = |index: usize| land[index] && !self.forms.is_mountain(index);
        let open = grid.areas(is_open, false);
        let continents = grid.areas(|index| land[index], false);

        let mut has_room = vec![false; open.sizes.len()];
        let mut largest = vec![0; continents.sizes.len()];
        for index in 0..grid.len() {
            if open.of[index] != NOWHERE {
                has_room[open.of[index] as usize] |= rooms.size_at(index) >= least;
                let largest = &mut largest[continents.of[index] as usize];
                *largest = open.size_at(index).max(*largest);
            }
        }
        for index in 0..grid.len() {
            let area = open.of[index];
            if area != NOWHERE
                && !has_room[area as usize]
                && open.sizes[area as usize] < largest[continents.of[index] as usize]
            {
                self.forms.set_mountain(index, true);
            }
        }
    }

    /// The way from one set of cells to another that is the easiest to open. Going far, going
    /// high, and going up and down all make it harder.
    fn find_way(
        &self,
        is_start: impl Fn(usize) -> bool,
        is_goal: impl Fn(usize) -> bool,
        is_allowed: impl Fn(usize) -> bool,
    ) -> Option<Vec<usize>> {
        let Site { grid, land, .. } = *self.site;
        let mut efforts = vec![f32::INFINITY; grid.len()];
        let mut before = vec![NOWHERE; grid.len()];
        let mut next = BinaryHeap::new();
        // Positive numbers are in the same order as their bits.
        let entry = |effort: f32, index: usize| Reverse((effort.to_bits(), index as u32));
        for index in 0..grid.len() {
            if land[index] && is_allowed(index) && is_start(index) {
                efforts[index] = 0.0;
                next.push(entry(0.0, index));
            }
        }
        while let Some(Reverse((bits, index))) = next.pop() {
            let (effort, index) = (f32::from_bits(bits), index as usize);
            if effort > efforts[index] {
                continue;
            }
            if is_goal(index) {
                let step_back = |&index: &usize| match before[index] {
                    NOWHERE => None,
                    before => Some(before as usize),
                };
                return Some(std::iter::successors(Some(index), step_back).collect());
            }
            for (neighbor, at_corner) in grid.around(index) {
                if !land[neighbor] || !is_allowed(neighbor) {
                    continue;
                }
                let corner = if at_corner {
                    std::f32::consts::SQRT_2
                } else {
                    1.0
                };
                let height = self.heights[neighbor];
                let climb = (height - self.heights[index]).abs();
                let digging = 1.0 + (height / 6.0).powi(2);
                let effort = effort + grid.cell * corner * digging + 2.5 * climb;
                if effort < efforts[neighbor] {
                    efforts[neighbor] = effort;
                    before[neighbor] = index as u32;
                    next.push(entry(effort, neighbor));
                }
            }
        }
        None
    }

    fn open(&mut self, path: &[usize]) {
        let Site {
            grid,
            land,
            half_width,
            ..
        } = *self.site;
        let line = path.iter().map(|&index| grid.center(index)).collect();
        let pass = Pass::new(line, &grid, self.heights, self.random.seed());
        pass.carve(&grid, land, self.heights, half_width);
        // A little wider, because cells aren't exactly in the middle of the pass.
        for index in pass.floor(&grid, half_width + grid.cell) {
            if land[index] {
                self.forms.set_mountain(index, false);
            }
        }
        self.passes.push(pass);
    }
}

impl Pass {
    fn new(mut line: Vec<Vec2>, grid: &Grid, heights: &[f32], seed: u32) -> Self {
        // Ways on a grid have corners, which are straightened here.
        for _ in 0..6 {
            smooth(&mut line, |a, b, c| (a + 2.0 * b + c) / 4.0);
        }
        let ground: Vec<f32> = line.iter().map(|&at| grid.sample(heights, at)).collect();
        let mut gone = vec![0.0; line.len()];
        for point in 1..line.len() {
            gone[point] = gone[point - 1] + line[point].distance(line[point - 1]);
        }
        let last = line.len() - 1;
        let (start, end) = (ground[0].max(1.5), ground[last].max(1.5));
        let mut floor: Vec<f32> = (0..line.len())
            .map(|point| {
                let up = start + GRADE * gone[point];
                let down = end + GRADE * (gone[last] - gone[point]);
                ground[point].min(up).min(down)
            })
            .collect();
        for _ in 0..10 {
            smooth(&mut floor, |a, b, c| (a + 2.0 * b + c) / 4.0);
        }
        Self {
            line,
            floor,
            to_end: gone.iter().map(|&it| it.min(gone[last] - it)).collect(),
            bumps: Noise::new(seed),
        }
    }

    /// Digs the pass out of the ground, on a grid of any size.
    pub fn carve(&self, grid: &Grid, land: &[bool], heights: &mut [f32], half_width: f32) {
        let reach = half_width + SIDES_REACH;
        let (columns, rows) = self.surroundings(grid, reach);
        let lines = heights.chunks_mut(grid.width).enumerate();
        share_out(lines.take(rows.end).skip(rows.start), |(y, heights)| {
            for x in columns.clone() {
                let index = y * grid.width + x;
                if !land[index] {
                    continue;
                }
                let place = grid.center(index);
                let (point, distance) = self.nearest(place);
                if distance > reach {
                    continue;
                }
                let outside = (distance - 0.8 * half_width).max(0.0);
                let bump = 1.0 + 0.45 * self.bumps.layered(place / 7.0, 3, 0.55);
                // The flat floor turns into steeper and steeper sides.
                let rise = SIDES * bump * outside * (outside / 5.0).min(1.0);
                // Low places are filled up, but at the ends that would leave a step.
                let step = 0.5 * (1.5 * half_width - self.to_end[point]).max(0.0);
                let floor = self.floor[point];
                heights[x] = heights[x].min(floor + rise).max(floor - rise - step);
            }
        });
    }

    /// All cells that are within a distance of the middle.
    pub fn floor(&self, grid: &Grid, half_width: f32) -> Vec<usize> {
        let (columns, rows) = self.surroundings(grid, half_width);
        rows.flat_map(|y| columns.clone().map(move |x| y * grid.width + x))
            .filter(|&index| self.nearest(grid.center(index)).1 <= half_width)
            .collect()
    }

    /// The point of the line that is nearest to a place, and how far that is.
    fn nearest(&self, place: Vec2) -> (usize, f32) {
        let mut nearest = (0, f32::MAX);
        for (point, at) in self.line.iter().enumerate() {
            let distance = at.distance_squared(place);
            if distance < nearest.1 {
                nearest = (point, distance);
            }
        }
        (nearest.0, nearest.1.sqrt())
    }

    /// The columns and rows of a grid that contain everything within a distance.
    fn surroundings(&self, grid: &Grid, distance: f32) -> (Range<usize>, Range<usize>) {
        let line = Rect::from_corners(self.line[0], self.line[0]);
        let line = self
            .line
            .iter()
            .fold(line, |line, &at| line.union_point(at));
        let first = grid.index_at(line.min - distance);
        let last = grid.index_at(line.max + distance);
        (
            first % grid.width..last % grid.width + 1,
            first / grid.width..last / grid.width + 1,
        )
    }
}

/// Replaces every value except for the first and the last by a mix with those next to it.
fn smooth<T: Copy>(values: &mut [T], mix: impl Fn(T, T, T) -> T) {
    for index in 1..values.len().saturating_sub(1) {
        values[index] = mix(values[index - 1], values[index], values[index + 1]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRID: Grid = Grid {
        width: 120,
        height: 80,
        cell: 1.0,
    };

    /// Opens passes on an island that a wall of mountains splits in two. The wall is lower in
    /// the south.
    fn open(half_width: f32) -> (Vec<f32>, Landforms, usize) {
        let column = |index: usize| index % GRID.width;
        let row = |index: usize| index / GRID.width;
        let land =
            GRID.fill(|index| (2..118).contains(&column(index)) && (2..78).contains(&row(index)));
        let sea: Vec<bool> = land.iter().map(|land| !land).collect();
        let is_wall = |index: usize| land[index] && (45..75).contains(&column(index));
        let mut heights = GRID.fill(|index| match is_wall(index) {
            true => 20.0 - row(index) as f32 / 10.0,
            false => f32::from(land[index]),
        });
        let mut forms = Landforms {
            mountains: GRID.fill(|index| if is_wall(index) { 2.0 } else { 0.0 }),
            hills: vec![0.0; GRID.len()],
        };
        let site = Site {
            grid: GRID,
            land: &land,
            sea_distances: &GRID.distances(&sea),
            ranges: &[],
            near: &[],
            settings: &MountainSettings::default(),
            half_width,
        };
        let passes = site.open_passes(&mut heights, &mut forms, &Progress::default());
        (heights, forms, passes.unwrap().len())
    }

    #[test]
    fn a_continent_that_is_split_gets_a_pass() {
        for half_width in [2.0, 6.0, 12.0] {
            let (heights, forms, passes) = open(half_width);
            assert_eq!(passes, 1);
            // The way through in the middle of the wall.
            let middle = (2..78).map(|y| y * GRID.width + 60);
            let way: Vec<usize> = middle.filter(|&index| !forms.is_mountain(index)).collect();
            let width = way.len() as f32;
            assert!(width >= 2.0 * half_width && width <= 2.0 * half_width + 5.0);
            let floor = heights[way[way.len() / 2]];
            assert!(floor < 6.0, "the pass is {floor} high");
        }
    }

    #[test]
    fn a_pass_is_flat_across_and_has_steep_sides() {
        let line = (0..40).map(|x| Vec2::new(40.5 + x as f32, 40.5)).collect();
        let pass = Pass::new(line, &GRID, &vec![1.0; GRID.len()], 3);
        let mut heights = vec![20.0; GRID.len()];
        pass.carve(&GRID, &vec![true; GRID.len()], &mut heights, 5.0);
        let at = |y: usize| heights[y * GRID.width + 60];
        assert!((37..=44).all(|y| (at(y) - at(40)).abs() < 0.1));
        assert!(at(20) > 8.0 && at(60) > 8.0);
        assert_eq!(pass.floor(&GRID, 0.4).len(), 40);
    }
}
