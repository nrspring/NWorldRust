//! What there is at some place on the map, as far as the rules of the game need to know it.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use world_view_bevy::{
    map::{Landform, SHORE, Terrain, WorldMap},
    region::{RegionId, RegionKind},
};

/// How many map pixels with trees a region has at least that has woods. A few trees somewhere don't
/// count.
const WOODS: usize = 12;

/// Why nobody can build or stand somewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Obstacle {
    /// The map isn't that large.
    Edge,
    Water,
    Mountains,
}

/// Whether there is dry land at a place that isn't high up in the mountains.
pub fn check(map: &WorldMap, place: Vec2) -> Result<(), Obstacle> {
    if !is_on_map(map, place) {
        return Err(Obstacle::Edge);
    }
    let index = index_at(map, place);
    if !map.is_land(index) || map.fresh_at(index) >= SHORE {
        return Err(Obstacle::Water);
    }
    if is_mountain(map, index) {
        return Err(Obstacle::Mountains);
    }
    Ok(())
}

fn is_mountain(map: &WorldMap, index: usize) -> bool {
    let kind = map.region_at(index).map(|it| it.kind());
    map.landform(index) == Landform::Mountains || kind == Some(RegionKind::Mountains)
}

/// Whether somebody can walk over a place. This follows the shores and the feet of the mountains as
/// they are on the map, where they are rounder than the pixels.
pub fn is_open(map: &WorldMap, place: Vec2) -> bool {
    let is_low = |index| map.is_land(index) && !is_mountain(map, index);
    is_on_map(map, place)
        && mixed(map, place, |index| share(is_low(index))) >= 0.5
        && !is_wet(map, place)
}

/// Whether there is water at a place, in the same way.
pub fn is_wet(map: &WorldMap, place: Vec2) -> bool {
    is_sea(map, place)
        || mixed(map, place, |index| f32::from(map.fresh_at(index))) >= f32::from(SHORE)
}

/// Whether that is the sea. Lakes and rivers are on land.
pub fn is_sea(map: &WorldMap, place: Vec2) -> bool {
    mixed(map, place, |index| share(map.is_land(index))) < 0.5
}

/// The kinds of water that make a difference for ships.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Water {
    /// A lake or a river.
    Fresh,
    Shallow,
    Deep,
}

/// The water at a place, if there is any. It begins at the shores as they are on the map.
pub fn water_at(map: &WorldMap, place: Vec2) -> Option<Water> {
    if !is_on_map(map, place) || !is_wet(map, place) {
        return None;
    }
    if !is_sea(map, place) {
        return Some(Water::Fresh);
    }
    let pixel = place.as_uvec2().min(map.area().max - 1);
    let terrain = map.terrain(URect::from_corners(pixel, pixel + 1)).next();
    Some(match terrain {
        Some(Terrain::DeepWater) => Water::Deep,
        // Right at the shore, it can also be a pixel with land.
        _ => Water::Shallow,
    })
}

/// How hard it is to walk at a place, from 0 on open land to 1 in hills or in woods, and to 2 where
/// there are both.
pub fn roughness(map: &WorldMap, place: Vec2) -> f32 {
    mixed(map, place, |index| {
        let is_hilly = map.landform(index) == Landform::Hills;
        share(is_hilly) + share(map.cover_at(index).is_wooded)
    })
}

/// Whether there are woods at a place, in the same way.
pub fn is_wooded(map: &WorldMap, place: Vec2) -> bool {
    mixed(map, place, |index| share(map.cover_at(index).is_wooded)) >= 0.5
}

/// 1 for what is true, and 0 for what isn't.
fn share(is_true: bool) -> f32 {
    f32::from(u8::from(is_true))
}

/// Mixes the numbers of the four pixels around a place.
fn mixed(map: &WorldMap, place: Vec2, number: impl Fn(usize) -> f32) -> f32 {
    let place = place - 0.5;
    let first = place.floor();
    let share = place - first;
    let last = map.area().max.as_ivec2() - 1;
    let at = |x: i32, y: i32| {
        let pixel = first.as_ivec2() + IVec2::new(x, y);
        let pixel = pixel.clamp(IVec2::ZERO, last).as_uvec2();
        number(map.index(pixel.x, pixel.y))
    };
    let north = at(0, 0).lerp(at(1, 0), share.x);
    let south = at(0, 1).lerp(at(1, 1), share.x);
    north.lerp(south, share.y)
}

/// The region there. Only land counts, because nothing else can belong to a country.
pub fn region_at(map: &WorldMap, place: Vec2) -> Option<u16> {
    let region = any_region_at(map, place)?;
    (region.kind() == RegionKind::Land).then_some(region.raw())
}

/// The region there, which can also be a part of the sea.
pub fn any_region_at(map: &WorldMap, place: Vec2) -> Option<RegionId> {
    let region = || map.region_at(index_at(map, place));
    is_on_map(map, place).then(region).flatten()
}

/// Whether a place isn't in mist.
pub fn is_in_sight(map: &WorldMap, place: Vec2) -> bool {
    is_on_map(map, place) && map.is_shown(index_at(map, place))
}

/// The middle of every region on land, as a map position. That isn't always in the region.
pub fn middles(map: &WorldMap) -> HashMap<u16, Vec2> {
    let mut sums: HashMap<u16, (Vec2, f32)> = HashMap::new();
    let width = map.area().width();
    for (index, region) in (0..).zip(map.regions().ids()) {
        if region.kind() == RegionKind::Land {
            let (places, count) = sums.entry(region.raw()).or_default();
            *places += UVec2::new(index % width, index / width).as_vec2() + 0.5;
            *count += 1.0;
        }
    }
    let middles = sums.into_iter();
    middles
        .map(|(id, (places, count))| (id, places / count))
        .collect()
}

/// All regions with woods. It makes no difference that some of them have been cleared for something
/// else.
pub fn wooded_regions(map: &WorldMap) -> HashSet<u16> {
    let mut trees: HashMap<u16, usize> = HashMap::new();
    for (index, region) in map.regions().ids().iter().enumerate() {
        if region.kind() == RegionKind::Land && map.cover_without_deposits(index).is_wooded {
            *trees.entry(region.raw()).or_default() += 1;
        }
    }
    trees.retain(|_, count| *count >= WOODS);
    trees.into_keys().collect()
}

/// Whether there is a lake or a river at a place.
pub fn is_fresh_water(map: &WorldMap, place: Vec2) -> bool {
    is_on_map(map, place) && map.fresh_at(index_at(map, place)) >= SHORE
}

/// A number that is different when a map is divided into other regions.
pub fn division(map: &WorldMap) -> u32 {
    // This is the FNV-1a hash. It has to be the same in every version of the game.
    let regions = map.regions().ids().iter();
    regions.fold(0x811c_9dc5, |hash: u32, region| {
        (hash ^ u32::from(region.raw())).wrapping_mul(0x0100_0193)
    })
}

pub fn is_on_map(map: &WorldMap, place: Vec2) -> bool {
    Rect::from_corners(Vec2::ZERO, map.size()).contains(place)
}

/// A place as it is in the saved game. More digits would only make that hard to read.
pub fn rounded(place: Vec2) -> Vec2 {
    (place * 100.0).round() / 100.0
}

fn index_at(map: &WorldMap, place: Vec2) -> usize {
    let pixel = place.as_uvec2().min(map.area().max - 1);
    map.index(pixel.x, pixel.y)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use world_view_bevy::region::RegionMap;

    use super::*;
    use crate::founding::tests::map;

    #[test]
    fn only_low_land_is_good_for_anything() {
        let map = map();
        let at = |x: f32| {
            let place = Vec2::new(x, 70.0);
            (check(&map, place), region_at(&map, place).is_some())
        };
        assert_eq!(at(-1.0), (Err(Obstacle::Edge), false));
        assert_eq!(at(50.0), (Ok(()), true));
        assert_eq!(at(125.0), (Err(Obstacle::Mountains), false));
        assert_eq!(at(170.0), (Err(Obstacle::Water), false));
        assert_eq!(at(200.0), (Err(Obstacle::Water), false));
        assert_eq!(at(201.0), (Err(Obstacle::Edge), false));
        assert_eq!(rounded(Vec2::new(1.23456, 70.0)), Vec2::new(1.23, 70.0));
    }

    #[test]
    fn people_can_walk_on_low_land() {
        let map = map();
        let at = |x: f32| {
            let place = Vec2::new(x, 70.0);
            (is_open(&map, place), is_wet(&map, place))
        };
        assert_eq!(at(50.0), (true, false));
        // The mountains begin at 100, and the sea at 150.
        assert_eq!(at(99.8), (true, false));
        assert_eq!(at(100.2), (false, false));
        assert_eq!(at(149.8), (false, false));
        assert_eq!(at(150.2), (false, true));
        assert!(!at(-0.5).0);
        assert_eq!(roughness(&map, Vec2::new(50.0, 70.0)), 0.0);
    }

    #[test]
    fn finds_the_middles_of_regions() {
        let map = map();
        let land = region_at(&map, Vec2::new(50.0, 70.0)).unwrap();
        // The mountains and the sea have none.
        assert_eq!(middles(&map).len(), 1);
        let middle = middles(&map)[&land];
        assert!(middle.distance(Vec2::new(50.0, 75.0)) < 0.1, "{middle}");
    }

    #[test]
    fn tells_divisions_of_a_map_apart() {
        let (one, mut other) = (map(), map());
        assert_eq!(division(&one), division(&other));
        let mut ids = other.regions().ids().to_vec();
        ids.swap(0, 199);
        other.set_regions(Arc::new(RegionMap::new(ids)));
        assert_ne!(division(&one), division(&other));
    }
}
