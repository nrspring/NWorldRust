//! Tells mountains, hills and lowlands apart.

use world_view_bevy::grid::{Grid, quantile};

use crate::{landscape::MountainSettings, ranges::Near};

/// The area that counts for how steep and high a place is, as a radius in units. Without that,
/// every ledge would be open land, and every bump a mountain.
const SEEN: f32 = 3.0;

/// How steep and how high the lowest mountains usually are.
const MOUNTAINS: (f32, f32) = (0.34, 3.8);

/// Hills are either this steep or this high.
const HILLS: (f32, f32) = (0.14, 5.5);

/// The least that counts as mountains and as hills, compared to what is usual for them. Below
/// that, there are fewer than asked for.
const LEAST: (f32, f32) = (0.6, 0.35);

/// How far from a range there can still be mountains, compared to how far they usually reach.
const FARTHEST: f32 = 2.4;

/// Gaps between mountains are closed if they are narrower than twice this, in units.
const NARROW_GAP: f32 = 4.0;

/// Smaller mountains than this are hills, and smaller holes in them don't stay open. Both are
/// in square units.
const SMALLEST_MOUNTAIN: f32 = 200.0;
const SMALLEST_HOLE: f32 = 350.0;

/// How much each cell looks like mountains and like hills. From 1, that is what it is, and
/// mountains count first.
pub struct Landforms {
    pub mountains: Vec<f32>,
    pub hills: Vec<f32>,
}

impl Landforms {
    pub fn new(
        grid: &Grid,
        land: &[bool],
        heights: &[f32],
        near: &[Near],
        settings: &MountainSettings,
    ) -> Self {
        let steepness = grid.blur(&grid.steepness(heights), SEEN);
        let height = grid.blur(heights, SEEN);
        let mut mountains = grid.fill(|index| {
            if !land[index] || near[index].range.is_none() || near[index].distance > FARTHEST {
                return 0.0;
            }
            (steepness[index] / MOUNTAINS.0).min(height[index] / MOUNTAINS.1)
        });
        let mut hills = grid.fill(|index| {
            if !land[index] {
                return 0.0;
            }
            (steepness[index] / HILLS.0).max(height[index] / HILLS.1)
        });
        let not_flat = settings.mountains + settings.hills;
        scale(&mut mountains, land, settings.mountains, LEAST.0);
        scale(&mut hills, land, not_flat, LEAST.1);
        Self {
            mountains: clean_up(grid, land, &mountains),
            hills,
        }
    }

    pub fn is_mountain(&self, index: usize) -> bool {
        self.mountains[index] >= 1.0
    }

    pub fn set_mountain(&mut self, index: usize, is_mountain: bool) {
        set(&mut self.mountains[index], is_mountain);
    }
}

/// Makes a value lie on the right side of 1.
fn set(value: &mut f32, is_there: bool) {
    *value = if is_there {
        value.max(1.001)
    } else {
        value.min(0.999)
    };
}

/// Changes the values so that they are above 1 on a certain share of all land.
fn scale(values: &mut [f32], land: &[bool], share: f32, least: f32) {
    let on_land = values.iter().zip(land).filter(|(_, land)| **land);
    let mut on_land: Vec<f32> = on_land.map(|(&value, _)| value).collect();
    if on_land.is_empty() {
        return;
    }
    let from = if share > 0.0 {
        quantile(&mut on_land, 1.0 - share).max(least)
    } else {
        f32::INFINITY
    };
    values.iter_mut().for_each(|value| *value /= from);
}

/// Leaves out what is too small to matter: gaps, holes, and mountains that stand alone.
fn clean_up(grid: &Grid, land: &[bool], values: &[f32]) -> Vec<f32> {
    let mut mountains: Vec<bool> = values.iter().map(|&value| value >= 1.0).collect();
    if !mountains.contains(&true) {
        return values.to_vec();
    }
    // Mountains that end just before the sea reach it. But where the land itself is narrow,
    // that isn't because of them.
    let sea: Vec<bool> = land.iter().map(|land| !land).collect();
    let with_sea: Vec<bool> = mountains.iter().zip(&sea).map(|(a, b)| *a || *b).collect();
    let (closed, narrow_land) = (close(grid, &with_sea), close(grid, &sea));
    for (index, mountain) in mountains.iter_mut().enumerate() {
        *mountain |= closed[index] && !narrow_land[index];
    }

    let cell_area = grid.cell * grid.cell;
    let areas = grid.areas(|index| mountains[index], false);
    for (index, mountain) in mountains.iter_mut().enumerate() {
        *mountain &= areas.size_at(index) as f32 * cell_area >= SMALLEST_MOUNTAIN;
    }
    let continents = grid.areas(|index| land[index], false);
    let open = grid.areas(|index| land[index] && !mountains[index], false);
    for (index, mountain) in mountains.iter_mut().enumerate() {
        let size = open.size_at(index);
        let is_hole =
            size as f32 * cell_area < SMALLEST_HOLE && 3 * size < continents.size_at(index);
        *mountain |= land[index] && is_hole;
    }

    let mut values = values.to_vec();
    for (value, mountain) in values.iter_mut().zip(mountains) {
        set(value, mountain);
    }
    values
}

/// Also marks what lies in narrow gaps between marked cells.
fn close(grid: &Grid, marked: &[bool]) -> Vec<bool> {
    let reach = (NARROW_GAP / grid.cell).round().max(1.0) as u16;
    let distances = grid.distances(marked);
    let far: Vec<bool> = distances.iter().map(|&it| it > reach).collect();
    let distances = grid.distances(&far);
    distances.iter().map(|&it| it > reach).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many cells wide and high a letter in a drawing is.
    const SIDE: usize = 10;

    fn grid(rows: &[&str]) -> Grid {
        Grid {
            width: rows[0].len() * SIDE,
            height: rows.len() * SIDE,
            cell: 1.0,
        }
    }

    /// The cells that have a certain letter in a drawing.
    fn find(rows: &[&str], letter: u8) -> Vec<bool> {
        let grid = grid(rows);
        grid.fill(|index| {
            let (x, y) = (index % grid.width / SIDE, index / grid.width / SIDE);
            rows[y].as_bytes()[x] == letter
        })
    }

    #[test]
    fn small_things_are_cleaned_up() {
        let rows = [
            "................",
            ".LLLLLLLLLLLLLL.",
            ".LMMMMMMMMMLLLL.",
            ".LMMMMLMMMMLLML.",
            ".LMMMMMMMMMLLLL.",
            ".LLLLLLLLLLLLLL.",
            "................",
        ];
        let grid = grid(&rows);
        let land: Vec<bool> = find(&rows, b'.').iter().map(|sea| !sea).collect();
        let values: Vec<f32> = find(&rows, b'M').iter().map(|&it| it.into()).collect();
        let cleaned = clean_up(&grid, &land, &values);
        let at = |x: usize, y: usize| cleaned[(y * SIDE + 5) * grid.width + x * SIDE + 5] >= 1.0;
        assert!(at(3, 3) && at(9, 3));
        assert!(at(6, 3), "the hole should be filled");
        assert!(!at(13, 3), "the single mountain should be gone");
        assert!(!at(1, 1) && !at(12, 3) && !at(0, 0));
    }

    #[test]
    fn only_narrow_gaps_are_closed() {
        let grid = grid(&["LLLLLLLL"; 6]);
        // Two blocks with a gap between them that gets wider toward the south.
        let values = grid.fill(|index| {
            let (x, y) = (index % 80, index / 80);
            let gap = 38..40 + y / 4;
            f32::from((10..70).contains(&x) && !gap.contains(&x))
        });
        let cleaned = clean_up(&grid, &vec![true; grid.len()], &values);
        assert!(cleaned[4 * 80 + 38] >= 1.0);
        assert!(cleaned[50 * 80 + 44] < 1.0);
    }

    #[test]
    fn a_share_of_the_land_is_above_one() {
        let land: Vec<bool> = (0..100).map(|index| index % 2 == 0).collect();
        let mut values: Vec<f32> = (0..100).map(|value| value as f32 / 10.0).collect();
        scale(&mut values, &land, 0.2, 0.5);
        let on_land = values.iter().zip(&land).filter(|(_, land)| **land);
        let above = on_land.filter(|(value, _)| **value >= 1.0).count();
        assert!((10..=11).contains(&above), "{above} of 50");

        // Low values never count, and neither does anything if the share is 0.
        let mut values = vec![0.1; 100];
        scale(&mut values, &land, 0.2, 0.5);
        assert!(values.iter().all(|&value| value < 1.0));
        let mut values = vec![9.0; 100];
        scale(&mut values, &land, 0.0, 0.5);
        assert!(values.iter().all(|&value| value < 1.0));
    }
}
