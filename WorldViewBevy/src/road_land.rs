//! What the land means for roads: where there can't be any, and how much easier it is to build
//! one here than there.

use bevy::prelude::*;

use crate::{
    grid::Grid,
    map::{ELEVATIONS_PER_PIXEL, Elevation, FRESH_PER_PIXEL, Landform, SHORE, WorldMap},
    noise::Noise,
};

/// What `efforts` has for each unit of effort. On flat grassland, a road takes about one unit
/// for each map pixel.
const EASY: f32 = 32.0;

/// How much more or less it takes from place to place without any reason that one could see. Over
/// large plains, roads would be perfectly straight without that.
const WHIM: f32 = 0.3;
const WHIM_SIZE: f32 = 9.0;

/// How much more it takes in a forest, close to water or mountains, and on a deposit, where
/// there will be a mine some day.
const WOODS: f32 = 0.2;
const EDGE: f32 = 0.7;
const DEPOSIT: f32 = 3.0;

/// How far from the shore the ground is still too wet, in map pixels.
const WET: f32 = 1.6;

/// Building across a slope that is this steep takes twice as much.
const SLANTED: f32 = 0.55;

/// A road that rises this steeply takes twice as much, and none is steeper than the other.
const STEEP: f32 = 0.2;
const STEEPEST: f32 = 1.6;

/// All that a road has to know about the map. Unlike the map, other threads can have it as well.
pub struct RoadLand {
    size: UVec2,
    heights: Vec<Elevation>,
    /// As in `Relief`.
    fresh: Vec<u8>,
    /// How much it takes to build a road on a pixel, or 0 where that isn't possible.
    efforts: Vec<u8>,
}

impl RoadLand {
    /// This takes a moment for a large map.
    pub fn new(map: &WorldMap) -> Self {
        let size = map.area().size();
        let grid = Grid::over(size, 1);
        let whim = Noise::new(0);
        let deposits: Vec<_> = map
            .deposits()
            .map(|it| (it.center(), it.amount.reach()))
            .collect();
        let is_solid = |index: usize| {
            map.is_land(index)
                && map.fresh_at(index) < SHORE
                && map.landform(index) != Landform::Mountains
        };
        let mut efforts = grid.fill(|index| {
            if !is_solid(index) {
                return 0;
            }
            let pixel = UVec2::new(index as u32 % size.x, index as u32 / size.x);
            let around = |x: i32, y: i32| {
                let other = pixel.as_ivec2() + IVec2::new(x, y);
                let other = other.clamp(IVec2::ZERO, size.as_ivec2() - 1).as_uvec2();
                map.index(other.x, other.y)
            };
            let height = |x, y| f32::from(map.elevations()[around(x, y)]) / ELEVATIONS_PER_PIXEL;
            let slope = Vec2::new(height(1, 0) - height(-1, 0), height(0, 1) - height(0, -1)) / 2.0;
            let sides = [(1, 0), (-1, 0), (0, 1), (0, -1)];
            let is_edge = sides.iter().any(|(x, y)| !is_solid(around(*x, *y)));
            let from_shore = -inside(map.fresh_at(index));
            let mut effort = 1.0
                + WHIM
                    * whim
                        .layered(pixel.as_vec2() / WHIM_SIZE, 2, 0.5)
                        .clamp(-1.0, 1.0)
                + (slope.length() / SLANTED).powi(2)
                + EDGE * (1.0 - from_shore / WET).clamp(0.0, 1.0);
            if is_edge {
                effort += EDGE;
            }
            // What has been cleared for something else shouldn't make a difference.
            if map.cover_without_deposits(index).is_wooded {
                effort += WOODS;
            }
            (EASY * effort).clamp(1.0, 255.0) as u8
        });
        for (center, reach) in deposits {
            let from = (center - reach).max(Vec2::ZERO).as_uvec2();
            let to = (center + reach).as_uvec2().min(size - 1);
            for (x, y) in (from.y..=to.y).flat_map(|y| (from.x..=to.x).map(move |x| (x, y))) {
                let effort = &mut efforts[map.index(x, y)];
                if *effort > 0 && center.distance(Vec2::new(x as f32, y as f32) + 0.5) < reach {
                    *effort = effort.saturating_add((EASY * DEPOSIT) as u8);
                }
            }
        }
        Self {
            size,
            heights: map.elevations().to_vec(),
            fresh: grid.fill(|index| map.fresh_at(index)),
            efforts,
        }
    }

    pub fn size(&self) -> UVec2 {
        self.size
    }

    /// The number of the pixel at a map position, unless that is outside of the map.
    pub fn pixel_at(&self, place: Vec2) -> Option<usize> {
        let pixel = place.floor().as_ivec2();
        let is_inside = pixel.cmpge(IVec2::ZERO).all() && pixel.cmplt(self.size.as_ivec2()).all();
        is_inside.then(|| pixel.y as usize * self.size.x as usize + pixel.x as usize)
    }

    /// The middle of a pixel, as a map position.
    pub fn middle_of(&self, pixel: usize) -> Vec2 {
        let width = self.size.x as usize;
        Vec2::new((pixel % width) as f32, (pixel / width) as f32) + 0.5
    }

    /// How much it takes to build on a pixel, for each map pixel of a road. There is no number
    /// where that isn't possible.
    pub fn effort(&self, pixel: usize) -> Option<f32> {
        let effort = self.efforts[pixel];
        (effort > 0).then(|| f32::from(effort) / EASY)
    }

    pub fn effort_at(&self, place: Vec2) -> Option<f32> {
        self.effort(self.pixel_at(place)?)
    }

    /// How much more it takes because the road has to rise from one place to the other. There is
    /// no number if it can't.
    pub fn climb(&self, from: Vec2, to: Vec2) -> Option<f32> {
        let rise = self.height_at(to) - self.height_at(from);
        let slope = rise.abs() / from.distance(to).max(1e-3);
        (slope <= STEEPEST).then(|| 1.0 + (slope / STEEP).powi(2))
    }

    /// The same as in `sight.rs`.
    pub fn height_at(&self, place: Vec2) -> f32 {
        self.between(place, |pixel| f32::from(self.heights[pixel])) / ELEVATIONS_PER_PIXEL
    }

    /// How far a place is inside of a lake or river, in map pixels. On land, that is below 0.
    pub fn inside_fresh(&self, place: Vec2) -> f32 {
        self.between(place, |pixel| inside(self.fresh[pixel]))
    }

    /// Mixes the numbers of the four pixels around a place.
    fn between(&self, place: Vec2, number: impl Fn(usize) -> f32) -> f32 {
        let place = place - 0.5;
        let first = place.floor();
        let share = place - first;
        let last = self.size.as_ivec2() - 1;
        let at = |x: i32, y: i32| {
            let pixel = (first.as_ivec2() + IVec2::new(x, y)).clamp(IVec2::ZERO, last);
            number(pixel.y as usize * self.size.x as usize + pixel.x as usize)
        };
        let north = at(0, 0).lerp(at(1, 0), share.x);
        let south = at(0, 1).lerp(at(1, 1), share.x);
        north.lerp(south, share.y)
    }
}

/// How far inside of a lake or river a pixel is, in map pixels.
fn inside(fresh: u8) -> f32 {
    (f32::from(fresh) - f32::from(SHORE)) / FRESH_PER_PIXEL
}

#[cfg(test)]
pub mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{
        map::{Amount, Deposit, Mineral, Relief},
        region::{RegionId, RegionKind, RegionMap},
    };

    pub fn region(number: usize) -> RegionId {
        RegionId::new(RegionKind::Land, number)
    }

    /// Flat land. The functions say how far inside of a lake or river a place is, where there are
    /// mountains, and which region there is. Number 0 is the sea.
    pub fn flat_map(
        size: UVec2,
        fresh: impl Fn(Vec2) -> f32,
        is_high: impl Fn(Vec2) -> bool,
        number: impl Fn(Vec2) -> usize,
    ) -> WorldMap {
        let mut map = WorldMap::new(size.x, size.y);
        let pixels = size.element_product() as usize;
        let places: Vec<Vec2> = (0..pixels as u32)
            .map(|index| UVec2::new(index % size.x, index / size.x).as_vec2() + 0.5)
            .collect();
        let mut relief = Relief::flat(pixels);
        for (index, place) in places.iter().enumerate() {
            let fresh = f32::from(SHORE) + FRESH_PER_PIXEL * fresh(*place);
            relief.fresh[index] = fresh.clamp(0.0, 255.0) as u8;
            if is_high(*place) {
                relief.landforms[index] = Landform::Mountains;
            }
        }
        map.set_land(places.iter().map(|it| number(*it) > 0).collect(), relief);
        let regions = places.iter().map(|place| match number(*place) {
            0 => RegionId::new(RegionKind::DeepWater, 1),
            number => region(number),
        });
        map.set_regions(Arc::new(RegionMap::new(regions.collect())));
        map
    }

    /// Five regions, in two rows, and the sea in the southeast. A river is the border between the
    /// first column and the second one, and there is a wide lake in the first column. Region 2 has
    /// mountains in the east, and more in the south with a single pass. A river flows through
    /// region 3.
    pub fn five_regions() -> WorldMap {
        let fresh = |place: Vec2| {
            let river = |x: f32| 1.5 - (place.x - x).abs();
            let lake = 10.0 - (place.y - 40.0).abs().max(place.x - 28.0);
            let second = if place.y < 45.0 { river(93.0) } else { -9.0 };
            river(40.0).max(lake).max(second)
        };
        let is_high = |Vec2 { x, y }: Vec2| {
            let is_middle = (43.0..80.0).contains(&x);
            let is_south = is_middle && (y - 40.0).abs() < 3.0 && (x - 64.0).abs() > 2.0;
            is_south || (68.0..72.0).contains(&x) && (10.0..30.0).contains(&y)
        };
        let number = |place: Vec2| match (place / 40.0).as_uvec2().to_array() {
            [2, 1] => 0,
            [column, row] => (3 * row + column + 1) as usize,
        };
        flat_map(UVec2::new(120, 80), fresh, is_high, number)
    }

    #[test]
    fn some_land_is_easier_than_other_land() {
        let (width, height) = (60, 20);
        let pixels = width * height;
        let mut map = WorldMap::new(width as u32, height as u32);
        // Flat land, then a slope, mountains, a river, more land and the sea.
        let column = |index: usize| index % width;
        let mut relief = Relief::flat(pixels);
        for index in 0..pixels {
            let x = column(index);
            relief.elevations[index] = 40 * x.clamp(10, 20) as i16;
            if (20..30).contains(&x) {
                relief.landforms[index] = Landform::Mountains;
            }
            let from_river = (x as f32 - 35.0).abs();
            relief.fresh[index] = (128.0 + 16.0 * (1.5 - from_river)).max(0.0) as u8;
        }
        map.set_land(
            (0..pixels).map(|index| column(index) < 50).collect(),
            relief,
        );
        map.set_deposits(vec![Deposit {
            mineral: Mineral::Iron,
            amount: Amount::Small,
            x: 44,
            y: 10,
        }]);
        let land = RoadLand::new(&map);
        let effort = |x: f32| land.effort_at(Vec2::new(x, 10.5));
        let flat = effort(5.5).unwrap();
        assert!((0.6..1.4).contains(&flat));
        assert!(effort(15.5).unwrap() > flat);
        for blocked in [25.5, 35.5, 55.5, -1.0, 100.0] {
            assert_eq!(effort(blocked), None, "{blocked}");
        }
        assert!(effort(44.5).unwrap() > 2.0 * effort(48.5).unwrap());

        assert!((land.inside_fresh(Vec2::new(35.5, 10.0)) - 1.5).abs() < 0.07);
        assert!(land.inside_fresh(Vec2::new(5.0, 10.0)) < -5.0);
        let [from, to] = [12.5, 14.5].map(|x| Vec2::new(x, 10.5));
        assert_eq!(land.climb(from, from + Vec2::Y), Some(1.0));
        assert!(land.climb(from, to).unwrap() > 3.0);
        assert!((land.height_at(to) - land.height_at(from) - 0.8).abs() < 1e-4);
    }
}
