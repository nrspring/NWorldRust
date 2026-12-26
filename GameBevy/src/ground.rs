//! What there is at some place on the map, as far as the rules of the game need to know it.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use world_view_bevy::{
    map::{Landform, SHORE, WorldMap},
    region::RegionKind,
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
    let kind = map.region_at(index).map(|it| it.kind());
    if map.landform(index) == Landform::Mountains || kind == Some(RegionKind::Mountains) {
        return Err(Obstacle::Mountains);
    }
    Ok(())
}

/// The region there. Only land counts, because nothing else can belong to a country.
pub fn region_at(map: &WorldMap, place: Vec2) -> Option<u16> {
    if !is_on_map(map, place) {
        return None;
    }
    let region = map.region_at(index_at(map, place))?;
    (region.kind() == RegionKind::Land).then_some(region.raw())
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
    fn tells_divisions_of_a_map_apart() {
        let (one, mut other) = (map(), map());
        assert_eq!(division(&one), division(&other));
        let mut ids = other.regions().ids().to_vec();
        ids.swap(0, 199);
        other.set_regions(Arc::new(RegionMap::new(ids)));
        assert_ne!(division(&one), division(&other));
    }
}
