//! Where the lines of the topographic map are, and which places on them can have a number that says
//! how high the line is. `height_labels.rs` shows the numbers.
//!
//! `topography.wesl` draws the lines, and both have to agree on where they are.

use std::collections::HashMap;

use bevy::prelude::*;

use crate::{
    map::{SHORE, WorldMap},
    picture::{drawn_height, step_height},
};

/// How large the squares are at least and at most, in map pixels, that can have one number each.
/// They are larger on maps with more than `USUAL_SIZE` pixels from one side to the other. It would
/// take too long otherwise, and there are more than enough lines to choose from.
const CELLS: (u32, u32) = (4, 8);
const USUAL_SIZE: u32 = 2048;

/// How far apart the places are at least, in window pixels. That is close enough to have a choice,
/// because it depends on the view which of them can be seen well.
const SPACING: f32 = 20.0;

/// How many window pixels a number reaches to each side from its middle, along the line and across
/// it. The line must not bend away from it by more than `ASIDE`.
pub const REACH: Vec2 = Vec2::new(14.0, 9.0);
const ASIDE: f32 = 4.0;

/// How many window pixels apart lines are at least where they get numbers, on average in the area
/// and in the place itself.
const APART: f32 = 4.0;
const APART_HERE: f32 = 3.0;

/// How many map pixels there can be in a pixel of the window, from afar and from close up. The
/// steps in between are as large as `CLOSER`.
const FAR: f32 = 8.0;
const NEAR: f32 = 1.0 / 32.0;
const CLOSER: f32 = 0.75;

/// How many pixels of the window the smallest hills measure that lines go around, as in
/// `topography.wesl`.
pub const SMALLEST: f32 = 2.0;

/// How far the area reaches that says how steep it is somewhere, and how far away the places are
/// that this comes from. These are the same as in `topography.wesl`, too.
const AREA: i32 = 12;
const NEXT: i32 = 2;

/// The more important ones come first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Line {
    Thick,
    Usual,
    Thin,
}

impl Line {
    const ALL: [Self; 3] = [Self::Thick, Self::Usual, Self::Thin];

    /// How much higher the land is from one of these to the next, given how much that is for the
    /// usual ones.
    fn interval(self, usual: f32) -> f32 {
        match self {
            Self::Thick => usual * 5.0,
            Self::Usual => usual,
            Self::Thin => usual / 5.0,
        }
    }
}

/// A place on a line that can have a number.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    /// Where it is from close up, in map pixels.
    pub position: Vec2,
    /// How high the line is, in map pixels.
    pub height: f32,
    pub line: Line,
    /// How many map pixels there can be in a pixel of the window at most for the line to be easy
    /// to see, and for the other places to be far enough away.
    pub clear: f32,
    pub spaced: f32,
}

/// The places on a map that can have a number. It takes a while to choose all of them, so that
/// doesn't have to happen at once.
pub struct Places {
    /// Those that can be seen from the furthest away come first.
    chosen: Vec<Place>,
    /// Those that could still be chosen, the most important ones first.
    candidates: Vec<Place>,
    /// For how many map pixels in a pixel of the window they get chosen next.
    footprint: f32,
}

/// What the ground is like around a map position.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ground {
    /// In map pixels.
    pub height: f32,
    /// How steeply it rises to the east and to the south.
    pub slope: Vec2,
}

/// How much three places in a row count for the average of them, and how that changes. `share` is
/// how far it is from the one in the middle, from -0.5 to 0.5.
fn weights_at(share: f32) -> ([f32; 3], [f32; 3]) {
    let (before, after) = (0.5 - share, 0.5 + share);
    (
        [
            0.5 * before * before,
            0.75 - share * share,
            0.5 * after * after,
        ],
        [-before, -2.0 * share, after],
    )
}

/// How high a pixel is. The ones at the edges go on around the map.
fn height_of(map: &WorldMap, pixel: IVec2) -> f32 {
    let pixel = pixel.clamp(IVec2::ZERO, map.area().max.as_ivec2() - 1);
    drawn_height(map.elevations()[map.index(pixel.x as u32, pixel.y as u32)])
}

fn ground_in(map: &WorldMap, position: Vec2, cell: i32) -> Ground {
    let place = position / cell as f32;
    let share = place - place.floor() - 0.5;
    let first = (place.floor().as_ivec2() - 1) * cell + cell / 2;
    let (across, across_change) = weights_at(share.x);
    let (down, down_change) = weights_at(share.y);
    let mut ground = Ground::default();
    for y in 0..3 {
        for x in 0..3 {
            let height = height_of(map, first + IVec2::new(x as i32, y as i32) * cell);
            ground.height += height * across[x] * down[y];
            let change = Vec2::new(across_change[x] * down[y], across[x] * down_change[y]);
            ground.slope += height * change / cell as f32;
        }
    }
    ground
}

/// What the ground is like without anything that is smaller than `size` map pixels.
pub fn ground_at(map: &WorldMap, position: Vec2, size: f32) -> Ground {
    let level = size.max(1.0).log2().min(6.0);
    let cell = 1 << level as u32;
    let ground = ground_in(map, position, cell);
    let share = level.fract();
    if share <= 0.0 {
        return ground;
    }
    let rough = ground_in(map, position, 2 * cell);
    Ground {
        height: ground.height.lerp(rough.height, share),
        slope: ground.slope.lerp(rough.slope, share),
    }
}

/// How steep the ground is on average in the area around a map position.
fn steepness_around(map: &WorldMap, position: Vec2) -> f32 {
    let place = position / AREA as f32;
    let share = place - place.floor() - 0.5;
    let first = (place.floor().as_ivec2() - 1) * AREA + AREA / 2;
    let (across, down) = (weights_at(share.x).0, weights_at(share.y).0);
    let mut sum = 0.0;
    for (y, down) in down.into_iter().enumerate() {
        for (x, across) in across.into_iter().enumerate() {
            let pixel = first + IVec2::new(x as i32, y as i32) * AREA;
            let height = height_of(map, pixel);
            let east = height_of(map, pixel + IVec2::new(NEXT, 0)) - height;
            let south = height_of(map, pixel + IVec2::new(0, NEXT)) - height;
            sum += Vec2::new(east, south).length() / NEXT as f32 * across * down;
        }
    }
    sum
}

/// Finds the place closest to a map position where the line of some height is, and what the ground
/// is like there. `size` is the one for `ground_at`. There is no such place if the line isn't
/// close, or if it only goes around something smaller.
pub fn line_near(map: &WorldMap, position: Vec2, height: f32, size: f32) -> Option<(Vec2, Ground)> {
    /// How often it gets closer at most, and how close it has to get. That is in map pixels, or in
    /// parts of the size if that is larger.
    const STEPS: usize = 6;
    const EXACT: f32 = 0.02;
    /// How far away the line can be, in the same way.
    const CLOSE: f32 = 6.0;

    let size = size.max(1.0);
    let height = height - 0.5 * step_height();
    let mut place = position;
    for _ in 0..STEPS {
        let ground = ground_at(map, place, size);
        let steepness = ground.slope.length_squared();
        if steepness < 1e-8 {
            return None;
        }
        let step = ground.slope * (height - ground.height) / steepness;
        if step.length() <= EXACT * size {
            return Some((place, ground));
        }
        place += step.clamp_length_max(2.0 * size);
        if place.distance(position) > CLOSE * size {
            return None;
        }
    }
    None
}

/// Whether there is a lake, a river or the sea. The sea goes on around the map.
pub fn is_water(map: &WorldMap, position: Vec2) -> bool {
    let is_on_map = position.min_element() >= 0.0 && position.cmplt(map.size()).all();
    if !is_on_map {
        return true;
    }
    let pixel = position.as_uvec2();
    let index = map.index(pixel.x, pixel.y);
    !map.is_land(index) || map.fresh_at(index) >= SHORE
}

impl Places {
    /// `interval` is how much higher the land is from one usual line to the next.
    pub fn new(map: &WorldMap, interval: f32) -> Self {
        Self {
            chosen: Vec::new(),
            candidates: candidates(map, interval),
            footprint: FAR,
        }
    }

    pub fn chosen(&self) -> &[Place] {
        &self.chosen
    }

    pub fn are_complete(&self) -> bool {
        self.footprint < NEAR
    }

    /// Chooses the ones that there is enough space for from a little closer than the last time.
    pub fn choose_more(&mut self, map: &WorldMap) {
        let footprint = self.footprint;
        let mut near = Neighbors::new(&self.chosen, SPACING * footprint);
        self.candidates.retain(|candidate| {
            let is_wanted = candidate.clear >= footprint
                && near.have_space_for(candidate)
                && is_straight(map, candidate, footprint);
            if is_wanted {
                near.add(candidate);
                self.chosen.push(Place {
                    spaced: footprint,
                    ..*candidate
                });
            }
            !is_wanted
        });
        self.footprint *= CLOSER;
    }
}

/// One place on a line in every square that has one, the most important ones first.
fn candidates(map: &WorldMap, interval: f32) -> Vec<Place> {
    let size = map.area().max;
    let (small, large) = CELLS;
    let cell = (small * size.max_element().div_ceil(USUAL_SIZE)).min(large);
    let half = 0.5 * cell as f32;
    let cells = size / cell;
    let mut candidates = Vec::new();
    for y in 0..cells.y {
        for x in 0..cells.x {
            let middle = (UVec2::new(x, y) * cell).as_vec2() + half;
            if is_water(map, middle) {
                continue;
            }
            let ground = ground_at(map, middle, 1.0);
            let found = Line::ALL.into_iter().find_map(|line| {
                let interval = line.interval(interval);
                let height = (ground.height / interval).round() * interval;
                let away = (height - ground.height).abs();
                if height <= 0.0 || away > ground.slope.length() * 2.0 * half {
                    return None;
                }
                let (position, ground) = line_near(map, middle, height, 1.0)?;
                let is_inside = (position - middle).abs().max_element() <= half;
                if !is_inside || is_water(map, position) {
                    return None;
                }
                let steepness = steepness_around(map, position).max(1e-6);
                let here = ground.slope.length().max(1e-6);
                let clear = (interval / steepness / APART).min(interval / here / APART_HERE);
                let place = Place {
                    position,
                    height,
                    line,
                    clear,
                    spaced: 0.0,
                };
                // Where the ground is less steep than around it, the lines leave more space.
                let order = 0.4 * (here / steepness).min(3.0) + scattered(x, y);
                Some((order, place))
            });
            candidates.extend(found);
        }
    }
    candidates.sort_by(|(a, one), (b, other)| one.line.cmp(&other.line).then(a.total_cmp(b)));
    candidates.into_iter().map(|(_, place)| place).collect()
}

/// A number from 0 to 1 that is always the same for a square, and has nothing to do with the ones
/// for the squares next to it.
fn scattered(x: u32, y: u32) -> f32 {
    let mut bits = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
    bits = (bits ^ (bits >> 15)).wrapping_mul(0x2C1B_3C6D);
    bits = (bits ^ (bits >> 12)).wrapping_mul(0x297A_2D39);
    (bits ^ (bits >> 15)) as f32 / u32::MAX as f32
}

/// Whether there is a line below all of a number, and no water, when there are `footprint` map
/// pixels in a pixel of the window.
fn is_straight(map: &WorldMap, place: &Place, footprint: f32) -> bool {
    let size = SMALLEST * footprint;
    let Some((position, ground)) = line_near(map, place.position, place.height, size) else {
        return false;
    };
    let steepness = ground.slope.length();
    let up = ground.slope / steepness * footprint;
    [-REACH.x, 0.0, REACH.x].into_iter().all(|along| {
        let position = position + up.perp() * along;
        let height = ground_at(map, position, size).height + 0.5 * step_height();
        (height - place.height).abs() <= ASIDE * footprint * steepness
            && [-REACH.y, 0.0, REACH.y]
                .into_iter()
                .all(|across| !is_water(map, position + up * across))
    })
}

/// The places that are chosen already, in squares, to find those near some position.
struct Neighbors {
    spacing: f32,
    squares: HashMap<IVec2, Vec<Vec2>>,
}

impl Neighbors {
    fn new(places: &[Place], spacing: f32) -> Self {
        let squares = HashMap::new();
        let mut neighbors = Self { spacing, squares };
        for place in places {
            neighbors.add(place);
        }
        neighbors
    }

    fn square(&self, position: Vec2) -> IVec2 {
        (position / self.spacing).floor().as_ivec2()
    }

    fn add(&mut self, place: &Place) {
        let square = self.square(place.position);
        let others = self.squares.entry(square).or_default();
        others.push(place.position);
    }

    fn have_space_for(&self, place: &Place) -> bool {
        let square = self.square(place.position);
        let around = (-1..=1).flat_map(|y| (-1..=1).map(move |x| square + IVec2::new(x, y)));
        around
            .filter_map(|square| self.squares.get(&square))
            .flatten()
            .all(|position| position.distance(place.position) >= self.spacing)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::map::Relief;

    /// How high a usual line is above the one before.
    pub const INTERVAL: f32 = 1.0;

    /// A round mountain in the sea that gets 0.2 map pixels higher with every map pixel. A river
    /// runs down on its eastern side.
    pub fn mountain() -> WorldMap {
        const SIZE: UVec2 = UVec2::new(400, 300);
        let mut map = WorldMap::new(SIZE.x, SIZE.y);
        let pixels = SIZE.element_product();
        let offset = |index| UVec2::new(index % SIZE.x, index / SIZE.x).as_vec2() + 0.5 - middle();
        let height = |index| 2400.0 - 20.0 * offset(index).length();
        let mut relief = Relief::flat(pixels as usize);
        relief.elevations = (0..pixels)
            .map(|index| height(index).max(0.0) as i16)
            .collect();
        let is_river = |index| offset(index).x > 20.0 && offset(index).y.abs() < 6.0;
        relief.fresh = (0..pixels)
            .map(|index| if is_river(index) { 200 } else { 0 })
            .collect();
        map.set_land(
            (0..pixels).map(|index| height(index) > 10.0).collect(),
            relief,
        );
        map
    }

    pub fn middle() -> Vec2 {
        Vec2::new(200.0, 150.0)
    }

    pub fn all_places(map: &WorldMap) -> Places {
        let mut places = Places::new(map, INTERVAL);
        while !places.are_complete() {
            places.choose_more(map);
        }
        places
    }

    #[test]
    fn finds_the_line_of_some_height() {
        let map = mountain();
        // The line at 10 is 70 pixels away from the top, which is at 24.
        for way in [Vec2::X, Vec2::NEG_Y, Vec2::new(-0.6, 0.8)] {
            for size in [0.1, 1.0, 3.0] {
                let start = middle() + 73.0 * way;
                let (place, ground) = line_near(&map, start, 10.0, size).unwrap();
                let distance = place.distance(middle());
                assert!((distance - 70.0).abs() < 0.8, "{distance} with {size}");
                assert!((place - middle()).normalize().dot(way) > 0.999);
                assert!(
                    (ground.slope + 0.2 * way).length() < 0.01,
                    "{}",
                    ground.slope
                );
            }
        }
        // It is too far away, or there is nothing but flat ground.
        assert!(line_near(&map, middle() + 90.0 * Vec2::Y, 10.0, 1.0).is_none());
        assert!(line_near(&map, Vec2::splat(5.0), 1.0, 1.0).is_none());
    }

    #[test]
    fn places_are_on_lines_and_apart_from_each_other() {
        let map = mountain();
        let places = all_places(&map);
        let places = places.chosen();
        assert!(places.is_sorted_by(|one, next| one.spaced >= next.spaced));
        for line in Line::ALL {
            let of_line = places.iter().filter(|place| place.line == line);
            assert!(of_line.count() > 20, "{line:?}");
        }
        for (index, place) in places.iter().enumerate() {
            let ground = ground_at(&map, place.position, 1.0);
            let height = ground.height + 0.5 * step_height();
            assert!((height - place.height).abs() < 0.01, "{place:?}");
            assert!(!is_water(&map, place.position), "{place:?}");
            assert!(place.spaced <= place.clear, "{place:?}");

            let is_on = |line: Line| {
                let number = place.height / line.interval(INTERVAL);
                (number - number.round()).abs() < 1e-3
            };
            let expected = Line::ALL.into_iter().find(|line| is_on(*line));
            assert_eq!(expected, Some(place.line), "{place:?}");

            for other in &places[..index] {
                let distance = other.position.distance(place.position);
                assert!(distance >= SPACING * place.spaced, "{place:?} {other:?}");
            }
        }
    }
}
