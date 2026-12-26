//! The ground that a city can be built on. It ends where its region does, and at everything that
//! nobody can build a house on: water, mountains, steep slopes and deposits.

use bevy::prelude::*;

use crate::{
    map::{Landform, SHORE, WorldMap},
    region::{RegionId, RegionKind},
    sight::height_at,
};

/// How far a city can reach from its middle, in map pixels.
const REACH: i32 = 30;
const SIDE: i32 = 2 * REACH + 1;

/// How much the ground can rise from one map pixel to the next, at most.
const STEEPEST: f32 = 0.45;

/// How far the middle of a city is from everything that is in its way, if there is such a place,
/// and what it takes at least. Both are in map pixels.
const ROOMY: f32 = 2.4;
const TIGHT: f32 = 0.9;

/// How far from where it should be the middle of a city can be, in map pixels.
const SEARCH: f32 = 6.0;

/// The direction that something faces, given its angle clockwise from north.
pub fn direction(heading: f32) -> Vec2 {
    Vec2::new(heading.sin(), -heading.cos())
}

/// The opposite of `direction`.
pub fn heading_of(direction: Vec2) -> f32 {
    direction.x.atan2(-direction.y)
}

/// A rectangle on the map that has a front.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad {
    pub middle: Vec2,
    /// Where its front faces, as an angle clockwise from north.
    pub heading: f32,
    /// How wide its front is, and how deep it is.
    pub size: Vec2,
}

impl Quad {
    /// The directions to the right, for someone who looks at the front, and out of the front.
    pub fn axes(&self) -> [Vec2; 2] {
        let front = direction(self.heading);
        [Vec2::new(front.y, -front.x), front]
    }

    /// The map position of something that is somewhere else than the middle, along the axes.
    pub fn at(&self, offset: Vec2) -> Vec2 {
        let [right, front] = self.axes();
        self.middle + offset.x * right + offset.y * front
    }

    pub fn corners(&self) -> [Vec2; 4] {
        let half = self.size / 2.0;
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(x, y)| self.at(half * Vec2::new(x, y)))
    }

    /// How far outside of it a place is. Inside, that is below 0.
    pub fn distance(&self, place: Vec2) -> f32 {
        let [right, front] = self.axes();
        let offset = place - self.middle;
        let outside = Vec2::new(offset.dot(right), offset.dot(front)).abs() - self.size / 2.0;
        outside.max(Vec2::ZERO).length() + outside.max_element().min(0.0)
    }

    /// Whether some of the ground belongs to both. They can touch.
    pub fn overlaps(&self, other: &Self) -> bool {
        const TOUCHING: f32 = 0.005;
        let reach = (self.size.length() + other.size.length()) / 2.0;
        if self.middle.distance_squared(other.middle) >= reach * reach {
            return false;
        }
        // If they are apart, that shows along one of their sides.
        let is_apart = |axis: Vec2| {
            let extent = |quad: &Self| {
                let half = quad.size / 2.0;
                let [right, front] = quad.axes();
                half.x * axis.dot(right).abs() + half.y * axis.dot(front).abs()
            };
            let between = (other.middle - self.middle).dot(axis).abs();
            between > extent(self) + extent(other) - TOUCHING
        };
        !self.axes().into_iter().chain(other.axes()).any(is_apart)
    }
}

/// The ground around a place on the map.
pub struct Site<'a> {
    map: &'a WorldMap,
    /// The pixel in the north-west corner of the part of the map that this knows about.
    corner: IVec2,
    /// How far each pixel there is from the nearest one that can't be built on.
    distances: Vec<f32>,
    region: Option<RegionId>,
    /// Where the deposits on the map are, and how far they reach.
    deposits: Vec<(Vec2, f32)>,
}

impl<'a> Site<'a> {
    /// The ground around a map position, unless a city couldn't be there at all.
    pub fn around(map: &'a WorldMap, place: Vec2) -> Option<Self> {
        if !Rect::from_corners(Vec2::ZERO, map.size()).contains(place) {
            return None;
        }
        let pixel = place.as_uvec2().min(map.area().max - 1);
        let region = map.region_at(map.index(pixel.x, pixel.y));
        if region.is_some_and(|region| region.kind() != RegionKind::Land) {
            return None;
        }
        let corner = pixel.as_ivec2() - REACH;
        let deposits: Vec<(Vec2, f32)> = map
            .deposits()
            .map(|deposit| (deposit.center(), deposit.amount.reach()))
            .collect();
        let mut site = Self {
            map,
            corner,
            distances: Vec::new(),
            region,
            deposits,
        };
        let free = (0..SIDE * SIDE)
            .map(|index| site.can_build(corner.x + index % SIDE, corner.y + index / SIDE))
            .collect::<Vec<_>>();
        site.distances = distances(&free);
        Some(site)
    }

    /// Whether there can be a house on a pixel.
    fn can_build(&self, x: i32, y: i32) -> bool {
        let place = Vec2::new(x as f32, y as f32) + 0.5;
        let mut deposits = self.deposits.iter();
        is_buildable(self.map, x, y, self.region)
            && deposits.all(|(center, reach)| center.distance(place) > *reach)
    }

    /// How many pixels of the region can be built on, wherever they are. Without regions, there
    /// is no limit. This has to look at the whole map.
    pub fn area(&self) -> usize {
        let Some(region) = self.region else {
            return usize::MAX;
        };
        let width = self.map.width() as usize;
        let ids = self.map.regions().ids().iter().enumerate();
        let pixels = ids.filter(|(_, id)| **id == region);
        pixels
            .filter(|(index, _)| self.can_build((index % width) as i32, (index / width) as i32))
            .count()
    }

    /// How far a map position is from everything that can't be built on, in map pixels. Where
    /// that is, it is below 0.
    pub fn clearance(&self, place: Vec2) -> f32 {
        let place = place - self.corner.as_vec2() - 0.5;
        let share = place - place.floor();
        let first = place.floor().as_ivec2();
        let at = |x: i32, y: i32| {
            let pixel = first + IVec2::new(x, y);
            let is_known = pixel.cmpge(IVec2::ZERO).all() && pixel.cmplt(IVec2::splat(SIDE)).all();
            match is_known {
                true => self.distances[(pixel.y * SIDE + pixel.x) as usize],
                false => 0.0,
            }
        };
        let north = at(0, 0).lerp(at(1, 0), share.x);
        let south = at(0, 1).lerp(at(1, 1), share.x);
        // The distance to the middle of a pixel is longer than the one to its edge.
        north.lerp(south, share.y) - 0.5
    }

    /// The direction that leads away from what is in the way there, and how quickly it does. The
    /// length is 1 close to a straight edge, and 0 in the middle between two of them.
    pub fn way_out(&self, place: Vec2) -> Vec2 {
        const STEP: f32 = 0.75;
        let change = |step: Vec2| self.clearance(place + step) - self.clearance(place - step);
        Vec2::new(change(STEP * Vec2::X), change(STEP * Vec2::Y)) / (2.0 * STEP)
    }

    /// How high the ground is at a map position.
    pub fn height(&self, place: Vec2) -> f32 {
        height_at(self.map, place)
    }

    /// Where the middle of a city would be that should be at this place.
    pub fn middle_near(&self, place: Vec2) -> Option<Vec2> {
        const STEPS: i32 = 3;
        let reach = (SEARCH * STEPS as f32) as i32;
        let offsets = (-reach..=reach).flat_map(|y| (-reach..=reach).map(move |x| (x, y)));
        let mut places: Vec<Vec2> = offsets
            .map(|(x, y)| Vec2::new(x as f32, y as f32) / STEPS as f32)
            .filter(|offset| offset.length() <= SEARCH)
            .collect();
        places.sort_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
        let mut best: Option<(Vec2, f32)> = None;
        for offset in places {
            let clearance = self.clearance(place + offset);
            if clearance >= ROOMY {
                return Some(place + offset);
            }
            // A bit more room isn't worth going far.
            let worth = clearance - 0.1 * offset.length();
            if clearance >= TIGHT && best.is_none_or(|(_, most)| worth > most) {
                best = Some((place + offset, worth));
            }
        }
        Some(best?.0)
    }
}

/// Whether there can be a house on a pixel, as far as the land there is concerned.
fn is_buildable(map: &WorldMap, x: i32, y: i32, region: Option<RegionId>) -> bool {
    // Those that are too far to the west or to the north become very large numbers.
    let pixel = IVec2::new(x, y).as_uvec2();
    if pixel.cmpge(map.area().max).any() {
        return false;
    }
    let index = map.index(pixel.x, pixel.y);
    let place = pixel.as_vec2() + 0.5;
    let rise = |step: Vec2| (height_at(map, place + step) - height_at(map, place - step)) / 2.0;
    map.region_at(index) == region
        && map.is_land(index)
        && map.fresh_at(index) < SHORE
        && map.landform(index) != Landform::Mountains
        && Vec2::new(rise(Vec2::X), rise(Vec2::Y)).length() <= STEEPEST
}

/// How far each pixel is from the nearest one that isn't free, in steps to neighboring ones.
/// Around the pixels, nothing is free.
fn distances(free: &[bool]) -> Vec<f32> {
    const DIAGONAL: f32 = std::f32::consts::SQRT_2;
    let mut distances: Vec<f32> = free
        .iter()
        .map(|is_free| if *is_free { f32::INFINITY } else { 0.0 })
        .collect();
    let steps = [
        (-1, 0, 1.0),
        (0, -1, 1.0),
        (-1, -1, DIAGONAL),
        (1, -1, DIAGONAL),
    ];
    // Once from the north-west, and once from the south-east.
    for sign in [1, -1] {
        for number in 0..SIDE * SIDE {
            let index = if sign > 0 {
                number
            } else {
                SIDE * SIDE - 1 - number
            };
            let (x, y) = (index % SIDE, index / SIDE);
            for (dx, dy, length) in steps {
                let (x, y) = (x + sign * dx, y + sign * dy);
                let is_inside = (0..SIDE).contains(&x) && (0..SIDE).contains(&y);
                let other = match is_inside {
                    true => distances[(y * SIDE + x) as usize],
                    false => 0.0,
                };
                let distance = &mut distances[index as usize];
                *distance = distance.min(other + length);
            }
        }
    }
    distances
}

#[cfg(test)]
mod tests {
    use std::{f32::consts::PI, sync::Arc};

    use super::*;
    use crate::{
        map::{Amount, Deposit, Mineral, Relief},
        region::RegionMap,
    };

    #[test]
    fn directions_and_angles_belong_together() {
        for (heading, there) in [(0.0, Vec2::NEG_Y), (PI / 2.0, Vec2::X), (PI, Vec2::Y)] {
            assert!(direction(heading).distance(there) < 1e-6);
            assert!((heading_of(there) - heading).abs() < 1e-6);
        }
    }

    #[test]
    fn quads_know_where_they_are() {
        // Its front faces east.
        let quad = Quad {
            middle: Vec2::new(10.0, 10.0),
            heading: PI / 2.0,
            size: Vec2::new(4.0, 2.0),
        };
        assert!(quad.at(Vec2::new(0.0, 1.0)).distance(Vec2::new(11.0, 10.0)) < 1e-5);
        assert!((quad.distance(Vec2::new(14.0, 10.0)) - 3.0).abs() < 1e-5);
        assert!((quad.distance(Vec2::new(10.0, 11.5)) + 0.5).abs() < 1e-5);
        let other = |x: f32, y: f32, heading: f32| Quad {
            middle: Vec2::new(x, y),
            heading,
            size: Vec2::new(2.0, 2.0),
        };
        assert!(quad.overlaps(&other(11.5, 10.0, 0.0)));
        // They touch.
        assert!(!quad.overlaps(&other(12.0, 10.0, 0.0)));
        // Only the box around it would overlap.
        assert!(!quad.overlaps(&other(12.0, 13.1, PI / 4.0)));
        assert!(quad.overlaps(&other(11.0, 12.5, PI / 4.0)));
    }

    /// Two regions side by side, with a deposit in the one in the west and a lake in the other.
    fn two_regions() -> WorldMap {
        let (width, height) = (80, 60);
        let mut map = WorldMap::new(width, height);
        let pixels = (width * height) as usize;
        let is_lake = |index: usize| index % 80 >= 70;
        let mut relief = Relief::flat(pixels);
        relief.fresh = (0..pixels)
            .map(|it| if is_lake(it) { 255 } else { 0 })
            .collect();
        map.set_land(vec![true; pixels], relief);
        map.set_deposits(vec![Deposit {
            mineral: Mineral::Iron,
            amount: Amount::Large,
            x: 20,
            y: 30,
        }]);
        let region = |index: usize| RegionId::new(RegionKind::Land, 1 + index % 80 / 40);
        map.set_regions(Arc::new(RegionMap::new((0..pixels).map(region).collect())));
        map
    }

    #[test]
    fn building_ends_where_something_is_in_the_way() {
        let map = two_regions();
        let site = Site::around(&map, Vec2::new(30.0, 30.0)).unwrap();
        // The border to the other region is 10 pixels to the east, and the deposit is closer.
        assert!((site.clearance(Vec2::new(36.0, 30.0)) - 4.0).abs() < 0.6);
        assert!(site.clearance(Vec2::new(41.0, 30.0)) < 0.0);
        assert!(site.clearance(Vec2::new(20.5, 30.5)) < 0.0);
        assert!(site.way_out(Vec2::new(38.0, 45.0)).distance(Vec2::NEG_X) < 0.1);
        let deposit = 60;
        let area = site.area();
        assert!((40 * 60 - area).abs_diff(deposit) < 8, "{area}");

        let site = Site::around(&map, Vec2::new(60.0, 30.0)).unwrap();
        assert!(site.clearance(Vec2::new(71.0, 30.0)) < 0.0);
        assert_eq!(site.area(), 30 * 60);
    }

    #[test]
    fn a_city_moves_to_where_there_is_room() {
        let map = two_regions();
        let site = Site::around(&map, Vec2::new(39.8, 45.0)).unwrap();
        let middle = site.middle_near(Vec2::new(39.8, 45.0)).unwrap();
        assert!(site.clearance(middle) >= ROOMY && middle.x > 35.0);
        // In the middle of the deposit, it takes a few steps to get out of it.
        let middle = site.middle_near(Vec2::new(20.5, 30.5)).unwrap();
        assert!(site.clearance(middle) >= TIGHT);
        assert!(Site::around(&map, Vec2::new(-1.0, 30.0)).is_none());
        let site = Site::around(&map, Vec2::new(78.0, 30.0)).unwrap();
        assert_eq!(site.middle_near(Vec2::new(78.0, 30.0)), None);
    }
}
