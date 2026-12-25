//! Shapes the ground where the user has painted what it should be like.
//!
//! Hills and mountains that are painted rise there while rivers cut into them, just like all
//! others (see `erosion.rs`). They are like islands: the land around them stays as it is.
//! Lowlands, and passes through mountains, are dug out of the ground instead. They start as high
//! as the land that they come from, and don't get any steeper than they should be.

use std::{cmp::Reverse, collections::BinaryHeap};

use bevy::math::{URect, UVec2, Vec2};
use serde::{Deserialize, Serialize};
use world_view_bevy::{
    grid::{Grid, NOWHERE},
    map::{ELEVATIONS_PER_PIXEL, Elevation, Form, LOWEST_LAND, Landform, Relief},
    noise::{Noise, Rng},
};

use crate::{
    erosion::{self, BLOCK},
    landscape::{MountainSettings, Progress, limited},
    passes::{GRADE, SIDES, SIDES_REACH},
    ranges::{HILLS_RISE, MOUNTAINS_RISE},
};

/// How steep the ground is at most in lowlands and in hills that used to be higher.
const LOWLANDS_GRADE: f32 = 0.02;
const HILLS_GRADE: f32 = 0.1;

/// Mountains and hills don't rise as fast this close to their edges, in units.
const MOUNTAINS_FOOT: f32 = 4.0;
const HILLS_FOOT: f32 = 7.0;

/// Mountains don't get much higher when they are wider than usual, which is about twice this.
const USUAL_REACH: f32 = 22.0;

/// The sides of what is dug out get steep over this distance, in units.
const SIDES_START: f32 = 4.0;

/// Changes that are smaller than this don't matter, in units.
const HARDLY: f32 = 0.02;

/// All settings that matter for painted hills and mountains.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Style {
    seed: u32,
    height: f32,
    ruggedness: f32,
}

impl From<&MountainSettings> for Style {
    fn from(settings: &MountainSettings) -> Self {
        Self {
            seed: settings.seed,
            height: settings.height,
            ruggedness: settings.ruggedness,
        }
    }
}

/// What has to happen to a pixel to make it what the user wants.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Change {
    /// How steep it can be at most, if it could be too high.
    grade: Option<f32>,
    rises: Option<Rises>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Rises {
    Hills,
    Mountains,
}

impl Change {
    const NONE: Self = Self {
        grade: None,
        rises: None,
    };

    fn new(form: Form, generated: Landform) -> Self {
        let (grade, rises) = match (form, generated) {
            (Form::Lowland, Landform::Hills | Landform::Mountains) => (Some(LOWLANDS_GRADE), None),
            (Form::Pass, Landform::Mountains) => (Some(GRADE), None),
            (Form::Hills, Landform::Mountains) => (Some(HILLS_GRADE), Some(Rises::Hills)),
            (Form::Hills, Landform::Lowland) => (None, Some(Rises::Hills)),
            (Form::Mountains, Landform::Lowland | Landform::Hills) => {
                (None, Some(Rises::Mountains))
            }
            _ => (None, None),
        };
        Self { grade, rises }
    }
}

/// Changes the elevations to fit to the forms. The relief has to be the generated one, without
/// lakes and rivers. Returns nothing if the work is canceled.
pub fn mold(
    style: &Style,
    map: UVec2,
    land: &[bool],
    forms: &[Form],
    mut relief: Relief,
    progress: &Progress,
) -> Option<Relief> {
    let change_at = |index: usize| match land[index] {
        true => Change::new(forms[index], relief.landforms[index]),
        false => Change::NONE,
    };
    // Whatever is close to each other is worked on together. The rest of the map can wait.
    let blocks = Grid::over(map, BLOCK);
    let mut is_used = vec![false; blocks.len()];
    for (index, form) in forms.iter().enumerate() {
        if *form != Form::Generated && change_at(index) != Change::NONE {
            let (x, y) = (index % map.x as usize, index / map.x as usize);
            is_used[y / BLOCK as usize * blocks.width + x / BLOCK as usize] = true;
        }
    }
    let groups = blocks.areas(|block| is_used[block], true);
    let mut areas = vec![URect::EMPTY; groups.sizes.len()];
    for (block, &group) in groups.of.iter().enumerate() {
        if group != NOWHERE {
            let corner = UVec2::new((block % blocks.width) as u32, (block / blocks.width) as u32);
            let area = &mut areas[group as usize];
            *area = area.union(URect::from_corners(corner * BLOCK, (corner + 1) * BLOCK));
        }
    }

    let reach = (SIDES_REACH / blocks.cell).ceil() as u32 * BLOCK;
    let work = 1.0 / areas.len().max(1) as f32;
    for (group, area) in (0..).zip(areas) {
        let area = URect {
            min: area.min.saturating_sub(UVec2::splat(reach)),
            max: (area.max + reach).min(map),
        };
        let pixels = Grid::part(map, area.size(), 1);
        let on_map = |index: usize| {
            let (x, y) = (index % pixels.width, index / pixels.width);
            (y + area.min.y as usize) * map.x as usize + x + area.min.x as usize
        };
        let changes: Vec<Change> = (0..pixels.len())
            .map(|index| {
                let index = on_map(index);
                let (x, y) = (index % map.x as usize, index / map.x as usize);
                let block = y / BLOCK as usize * blocks.width + x / BLOCK as usize;
                match groups.of[block] == group {
                    true => change_at(index),
                    false => Change::NONE,
                }
            })
            .collect();
        let is_land: Vec<bool> = (0..pixels.len()).map(|index| land[on_map(index)]).collect();
        let before: Vec<f32> = (0..pixels.len())
            .map(|index| match is_land[index] {
                true => {
                    let elevation = relief.elevations[on_map(index)].max(LOWEST_LAND);
                    f32::from(elevation) / ELEVATIONS_PER_PIXEL * pixels.cell
                }
                false => 0.0,
            })
            .collect();
        let site = Site {
            style,
            map,
            area,
            pixels,
            land: is_land,
            changes,
            before,
        };
        let after = site.shape(progress)?;
        for (index, (height, before)) in after.into_iter().zip(&site.before).enumerate() {
            if height != *before {
                let elevation = height / pixels.cell * ELEVATIONS_PER_PIXEL;
                relief.elevations[on_map(index)] =
                    (elevation.round() as Elevation).max(LOWEST_LAND);
            }
        }
        progress.add(0.25 * work);
    }
    Some(relief)
}

/// A part of the map where the ground changes, pixel by pixel. All lengths are in units.
struct Site<'a> {
    style: &'a Style,
    map: UVec2,
    area: URect,
    pixels: Grid,
    land: Vec<bool>,
    changes: Vec<Change>,
    /// How high the ground was, or 0 for water.
    before: Vec<f32>,
}

impl Site<'_> {
    fn shape(&self, progress: &Progress) -> Option<Vec<f32>> {
        let mut heights = self.dig();
        self.raise(&mut heights, progress)?;
        self.cut_sides(&mut heights);
        Some(heights)
    }

    /// Lowers what is too high. The ground gets as high as it can be without getting too steep
    /// anywhere on the way from lower places.
    fn dig(&self) -> Vec<f32> {
        let is_dug = |index: usize| self.changes[index].grade.is_some();
        let mut heights = self.before.clone();
        let mut front = Front::new(self.pixels);
        for (index, &height) in heights.iter().enumerate() {
            if is_dug(index) || self.beside(index).any(is_dug) {
                front.push(index, height);
            }
        }
        while let Some(index) = front.pop() {
            for next in self.beside(index) {
                if let Some(grade) = self.changes[next].grade
                    && !front.is_done(next)
                {
                    let height = front.reach(next, &heights, grade);
                    if height < heights[next] {
                        heights[next] = height;
                        front.push(next, height);
                    }
                }
            }
        }
        heights
    }

    /// Puts hills and mountains on the ground.
    fn raise(&self, heights: &mut [f32], progress: &Progress) -> Option<()> {
        let rises: Vec<bool> = self.changes.iter().map(|it| it.rises.is_some()).collect();
        if !rises.contains(&true) {
            return (!progress.is_canceled()).then_some(());
        }
        let others: Vec<bool> = rises.iter().map(|rises| !rises).collect();
        let edges = self.pixels.distances(&others);
        let mut random = Rng::new(self.style.seed.into()).fork(3000);
        let (peaks, knolls) = (Noise::new(random.seed()), Noise::new(random.seed()));
        let uneven = 2.0 * self.style.ruggedness;
        let corner = self.corner();
        let uplift = |place: Vec2| {
            let index = self.pixels.index_at(place - corner);
            let edge = f32::from(edges[index]) * self.pixels.cell;
            let from_edge = |foot: f32| (edge / foot).min(1.0).powf(0.7);
            match self.changes[index].rises {
                Some(Rises::Hills) => {
                    let knoll = 1.0 + 0.6 * knolls.layered(place / 40.0, 3, 0.5);
                    HILLS_RISE * knoll.max(0.3) * from_edge(HILLS_FOOT)
                }
                Some(Rises::Mountains) => {
                    let peak = 1.0 + 0.75 * uneven * peaks.layered(place / 24.0, 3, 0.55);
                    let inland = 1.0 + (edge / USUAL_REACH).powi(2);
                    MOUNTAINS_RISE * peak.max(0.25) * from_edge(MOUNTAINS_FOOT) / inland
                }
                None => 0.0,
            }
        };
        let site = erosion::Site {
            map: self.map,
            area: self.area,
            land: &rises,
            uplift: &uplift,
            seed: self.style.seed,
            ruggedness: self.style.ruggedness,
        };
        let raised = erosion::erode(&site, progress)?;
        for (index, raised) in raised.into_iter().enumerate() {
            if rises[index] {
                heights[index] = limited(heights[index] + self.style.height * raised);
            }
        }
        Some(())
    }

    /// Cuts into the ground around what has been dug out, or it would end in a wall.
    fn cut_sides(&self, heights: &mut [f32]) {
        let is_dug = |index: usize| heights[index] < self.before[index] - HARDLY;
        let bumps = Noise::new(self.style.seed ^ 0x51DE);
        let mut front = Front::new(self.pixels);
        let mut distances = vec![f32::INFINITY; heights.len()];
        let mut levels = vec![f32::INFINITY; heights.len()];
        for index in 0..heights.len() {
            if is_dug(index) {
                (distances[index], levels[index]) = (0.0, heights[index]);
                front.push(index, levels[index]);
            }
        }
        while let Some(index) = front.pop() {
            heights[index] = levels[index];
            for next in self.beside(index) {
                let is_free = self.land[next] && self.changes[next] == Change::NONE;
                if !is_free || front.is_done(next) {
                    continue;
                }
                let distance = front.reach(next, &distances, 1.0);
                let place = self.corner() + self.pixels.center(next);
                let bump = 1.0 + 0.45 * bumps.layered(place / 7.0, 3, 0.55);
                let steepness = SIDES * bump.max(0.3) * (distance / SIDES_START).min(1.0);
                let level = front.reach(next, &levels, steepness);
                // From where it is lower anyway, it goes on as before.
                if level < levels[next].min(heights[next]) {
                    (distances[next], levels[next]) = (distance, level);
                    front.push(next, level);
                }
            }
        }
    }

    /// Where on the map this is.
    fn corner(&self) -> Vec2 {
        self.area.min.as_vec2() * self.pixels.cell
    }

    fn beside(&self, index: usize) -> impl Iterator<Item = usize> + use<> {
        let around = self.pixels.around(index);
        around.filter_map(|(index, at_corner)| (!at_corner).then_some(index))
    }
}

/// Goes from pixel to pixel, always on from the lowest one that it has reached so far.
struct Front {
    pixels: Grid,
    next: BinaryHeap<Reverse<(u32, u32)>>,
    is_done: Vec<bool>,
}

impl Front {
    fn new(pixels: Grid) -> Self {
        Self {
            pixels,
            next: BinaryHeap::new(),
            is_done: vec![false; pixels.len()],
        }
    }

    fn push(&mut self, index: usize, height: f32) {
        // Positive numbers are in the same order as their bits.
        self.next.push(Reverse((height.to_bits(), index as u32)));
    }

    /// Returns every pixel only once.
    fn pop(&mut self) -> Option<usize> {
        while let Some(Reverse((_, index))) = self.next.pop() {
            if !std::mem::replace(&mut self.is_done[index as usize], true) {
                return Some(index as usize);
            }
        }
        None
    }

    fn is_done(&self, index: usize) -> bool {
        self.is_done[index]
    }

    /// The value that a pixel gets if values rise by `steepness` from the pixels next to it on
    /// which the front has been. That is as exact as if they rose in all directions, and not
    /// only along rows and columns.
    fn reach(&self, index: usize, values: &[f32], steepness: f32) -> f32 {
        let Grid { width, height, .. } = self.pixels;
        let (x, y) = (index % width, index / width);
        let at = |is_there: bool, index: usize| match is_there && self.is_done[index] {
            true => values[index],
            false => f32::INFINITY,
        };
        let west = at(x > 0, index.wrapping_sub(1));
        let east = at(x + 1 < width, index + 1);
        let north = at(y > 0, index.wrapping_sub(width));
        let south = at(y + 1 < height, index + width);
        let (across, along) = (west.min(east), north.min(south));
        let (low, high) = (across.min(along), across.max(along));
        let step = steepness * self.pixels.cell;
        if high - low >= step || high == f32::INFINITY {
            low + step
        } else {
            (low + high + (2.0 * step * step - (high - low).powi(2)).sqrt()) / 2.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: UVec2 = UVec2::new(512, 384);
    const PIXELS: usize = (MAP.x * MAP.y) as usize;

    /// Whether each pixel is in an area.
    fn is_in(area: URect) -> impl Fn(usize) -> bool {
        move |index| {
            let (x, y) = (index as u32 % MAP.x, index as u32 / MAP.x);
            (area.min.x..area.max.x).contains(&x) && (area.min.y..area.max.y).contains(&y)
        }
    }

    fn forms(painted: &[(URect, Form)]) -> Vec<Form> {
        let form = |index| {
            let last = painted.iter().rev().find(|(area, _)| is_in(*area)(index));
            last.map_or(Form::Generated, |(_, form)| *form)
        };
        (0..PIXELS).map(form).collect()
    }

    fn shape(land: &[bool], forms: &[Form], relief: Relief) -> Vec<Elevation> {
        let style = Style::from(&MountainSettings::default());
        let progress = Progress::default();
        let relief = mold(&style, MAP, land, forms, relief, &progress);
        relief.unwrap().elevations
    }

    /// A map full of land, with mountains from north to south that are 90 pixels wide.
    fn ridge() -> Relief {
        let mountains = is_in(URect::new(200, 0, 290, MAP.y));
        let elevation = |index: usize| {
            let to_edge = 45.0 - (index as f32 % MAP.x as f32 - 244.5).abs();
            (LOWEST_LAND as f32 + 25.0 * to_edge.max(0.0)) as Elevation
        };
        let landform = |index| match mountains(index) {
            true => Landform::Mountains,
            false => Landform::Lowland,
        };
        Relief {
            elevations: (0..PIXELS).map(elevation).collect(),
            landforms: (0..PIXELS).map(landform).collect(),
            ..Relief::flat(PIXELS)
        }
    }

    fn highest(elevations: &[Elevation], area: URect) -> Elevation {
        let inside = (0..PIXELS).filter(|&index| is_in(area)(index));
        inside.map(|index| elevations[index]).max().unwrap()
    }

    #[test]
    fn painted_mountains_rise_only_where_they_are() {
        let (mountains, hills) = (URect::new(60, 60, 140, 120), URect::new(300, 200, 380, 260));
        // They end at the coast.
        let is_land = is_in(URect::new(0, 0, 400, MAP.y));
        let sea = URect::new(400, 0, MAP.x, MAP.y);
        let coast = URect::new(380, 20, 440, 80);
        let land: Vec<bool> = (0..PIXELS).map(is_land).collect();
        let painted = [
            (mountains, Form::Mountains),
            (hills, Form::Hills),
            (coast, Form::Mountains),
        ];
        let forms = forms(&painted);
        let after = shape(&land, &forms, Relief::flat(PIXELS));
        for (index, &elevation) in after.iter().enumerate() {
            if !land[index] || forms[index] == Form::Generated {
                assert!(elevation <= LOWEST_LAND);
            }
        }
        let heights = [mountains, hills].map(|area| highest(&after, area));
        assert!(
            heights[0] > 2 * heights[1] && heights[1] > 60,
            "{heights:?}"
        );
        assert!(highest(&after, sea) <= LOWEST_LAND);
    }

    #[test]
    fn nothing_changes_without_paint_or_with_paint_that_fits_already() {
        let land = vec![true; PIXELS];
        let before = ridge().elevations;
        let unpainted = vec![Form::Generated; PIXELS];
        assert!(shape(&land, &unpainted, ridge()) == before);

        let painted = [
            (URect::new(0, 0, 200, MAP.y), Form::Lowland),
            (URect::new(200, 0, 290, MAP.y), Form::Mountains),
            (URect::new(290, 0, MAP.x, MAP.y), Form::Pass),
        ];
        assert!(shape(&land, &forms(&painted), ridge()) == before);
    }

    #[test]
    fn a_pass_leads_through_mountains_without_getting_steep() {
        let land = vec![true; PIXELS];
        let pass = URect::new(190, 180, 300, 200);
        let before = ridge().elevations;
        let after = shape(&land, &forms(&[(pass, Form::Pass)]), ridge());
        let grid = Grid::over(MAP, 1);
        let steepest = |elevations: &[Elevation], area: URect| {
            let inside = (0..PIXELS).filter(|&index| is_in(area)(index));
            let steps = inside.map(|index| (elevations[index + 1] - elevations[index]).abs());
            f32::from(steps.max().unwrap()) / ELEVATIONS_PER_PIXEL
        };
        assert!(steepest(&before, pass) > 0.24);
        assert!(steepest(&after, pass) < GRADE + 0.015);

        for index in 0..PIXELS {
            assert!(after[index] <= before[index] && after[index] >= LOWEST_LAND);
            // The mountains are only cut where they are close.
            let y = index / MAP.x as usize;
            let far = (2.0 * SIDES_REACH / grid.cell) as usize;
            if y + far < 180 || y > 200 + far {
                assert_eq!(after[index], before[index]);
            }
        }
        // There is no wall next to it.
        let (inside, beside) = (grid.width * 182 + 244, grid.width * 179 + 244);
        assert!(before[beside] > after[beside] && after[beside] >= after[inside]);
        let far_up = grid.width * 150 + 244;
        assert!(after[far_up] > after[inside] + 300);
    }

    #[test]
    fn mountains_can_become_lowlands() {
        let land = vec![true; PIXELS];
        let flattened = URect::new(180, 100, 310, 300);
        let after = shape(&land, &forms(&[(flattened, Form::Lowland)]), ridge());
        let highest = highest(&after, URect::new(200, 180, 290, 220));
        assert!(highest < 200, "{highest}");
    }

    #[test]
    fn painting_somewhere_else_leaves_the_mountains_as_they_are() {
        let land = vec![true; PIXELS];
        let (first, second) = (URect::new(30, 30, 90, 90), URect::new(300, 250, 400, 350));
        let alone = [(first, Form::Mountains)];
        let both = [(first, Form::Mountains), (second, Form::Mountains)];
        let [alone, both] =
            [&alone[..], &both].map(|it| shape(&land, &forms(it), Relief::flat(PIXELS)));
        for index in (0..PIXELS).filter(|&index| is_in(first)(index)) {
            assert_eq!(alone[index], both[index]);
        }
        assert!(highest(&alone, second) <= LOWEST_LAND && highest(&both, second) > 300);
    }

    #[test]
    fn the_style_decides_how_high_they_are() {
        let area = URect::new(100, 100, 200, 200);
        let land = vec![true; PIXELS];
        let forms = forms(&[(area, Form::Mountains)]);
        let heights = [0.5, 1.0, 2.0].map(|height| {
            let settings = MountainSettings {
                height,
                ..Default::default()
            };
            let (style, progress) = (Style::from(&settings), Progress::default());
            let relief = mold(&style, MAP, &land, &forms, Relief::flat(PIXELS), &progress);
            highest(&relief.unwrap().elevations, area)
        });
        assert!((heights[0] * 2 - heights[1]).abs() < 5 && (heights[1] * 2 - heights[2]).abs() < 5);
    }

    #[test]
    fn work_that_is_canceled_ends_without_a_result() {
        let progress = Progress::default();
        progress.cancel();
        let style = Style::from(&MountainSettings::default());
        let land = vec![true; PIXELS];
        for form in [Form::Mountains, Form::Pass] {
            let forms = forms(&[(URect::new(150, 100, 280, 200), form)]);
            assert!(mold(&style, MAP, &land, &forms, ridge(), &progress).is_none());
        }
    }
}
