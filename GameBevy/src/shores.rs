//! The shores of the sea, where shipyards stand. Their front is where the ships slide into the
//! water, so it always faces the sea.
//!
//! Lakes and rivers don't count, because no ship gets anywhere from there.

use std::f32::consts::TAU;

use bevy::prelude::*;
use world_view_bevy::map::WorldMap;

use crate::ground;

/// How far a shore can be from the cursor, and how far the places are from each other that tell
/// where one is, in map pixels.
const NEAR: f32 = 8.0;
const STEP: f32 = 0.8;

/// How far behind the shore the middle of a shipyard is, in map pixels.
const BEHIND: f32 = 0.85;

/// How far around a place the sea tells which way that is, and how far the places are from each
/// other that count for it, in map pixels.
const AROUND: f32 = 5.0;
const GRAIN: f32 = 0.75;

/// How far in front of the middle of a shipyard there has to be sea, in map pixels. The first of
/// these is right in front of the slipway.
const IN_FRONT: [f32; 3] = [1.8, 2.7, 3.7];

/// The places for a shipyard at all shores near the cursor, closest first. There can be something
/// else in the way at any of them.
pub fn places_near(map: &WorldMap, cursor: Vec2) -> impl Iterator<Item = Vec2> {
    let mut shores = Vec::new();
    for from in around(cursor, NEAR, STEP) {
        for to in [from + STEP * Vec2::X, from + STEP * Vec2::Y] {
            shores.extend(shore_between(map, from, to));
        }
    }
    shores.sort_by(|a, b| a.distance(cursor).total_cmp(&b.distance(cursor)));
    let shores = shores.into_iter();
    shores.filter_map(|it| Some(it - BEHIND * to_sea(map, it)?))
}

/// Places in rows around another one, up to a distance from it.
fn around(middle: Vec2, distance: f32, step: f32) -> impl Iterator<Item = Vec2> {
    let count = (distance / step) as i32;
    let steps = (-count..=count).flat_map(move |y| (-count..=count).map(move |x| (x, y)));
    let steps = steps.map(move |(x, y)| step * IVec2::new(x, y).as_vec2());
    steps
        .filter(move |it| it.length() <= distance)
        .map(move |it| middle + it)
}

/// Where the sea begins between two places, if only one of them is in it.
fn shore_between(map: &WorldMap, mut one: Vec2, mut other: Vec2) -> Option<Vec2> {
    let is_on_map = ground::is_on_map(map, one) && ground::is_on_map(map, other);
    let is_wet = ground::is_sea(map, one);
    if !is_on_map || is_wet == ground::is_sea(map, other) {
        return None;
    }
    for _ in 0..6 {
        let middle = one.midpoint(other);
        match ground::is_sea(map, middle) == is_wet {
            true => one = middle,
            false => other = middle,
        }
    }
    Some(one.midpoint(other))
}

/// The direction in which most of the sea is around a place, unless there is none.
pub fn to_sea(map: &WorldMap, place: Vec2) -> Option<Vec2> {
    let wet = around(place, AROUND, GRAIN).filter(|it| is_sea(map, *it));
    wet.map(|it| it - place).sum::<Vec2>().try_normalize()
}

/// Where the front of a shipyard faces, as an angle clockwise from north.
pub fn heading_at(map: &WorldMap, place: Vec2) -> Option<f32> {
    let Vec2 { x, y } = to_sea(map, place)?;
    let heading = x.atan2(-y).rem_euclid(TAU);
    Some((heading * 100.0).round() / 100.0)
}

/// Whether a shipyard at a place would have the sea right in front of it.
pub fn is_at_sea(map: &WorldMap, place: Vec2) -> bool {
    sea_in_front(map, place) == IN_FRONT.len()
}

/// The same for one that is there already. It isn't as strict, because in older files, they are
/// further away from the shore.
pub fn is_still_at_sea(map: &WorldMap, place: Vec2) -> bool {
    sea_in_front(map, place) > 0
}

/// At how many of these distances there is sea.
fn sea_in_front(map: &WorldMap, place: Vec2) -> usize {
    let Some(ahead) = to_sea(map, place) else {
        return 0;
    };
    let in_front = IN_FRONT.into_iter();
    in_front
        .filter(|it| is_sea(map, place + *it * ahead))
        .count()
}

fn is_sea(map: &WorldMap, place: Vec2) -> bool {
    ground::is_on_map(map, place) && ground::is_sea(map, place)
}

#[cfg(test)]
pub mod tests {
    use std::f32::consts::PI;

    use world_view_bevy::map::{Depth, Paint, Relief};

    use super::*;
    use crate::founding::tests::SIZE;

    /// The sea is to the east, and there is a bay with land around it in the south.
    pub fn coast_map() -> WorldMap {
        let mut map = WorldMap::new(SIZE.x, SIZE.y);
        let pixels = SIZE.element_product() as usize;
        let is_land = |index: usize| {
            let (x, y) = (index % SIZE.x as usize, index / SIZE.x as usize);
            x < 100 && !((30..60).contains(&x) && (110..130).contains(&y))
        };
        let mut relief = Relief::flat(pixels);
        for index in (0..pixels).filter(|it| is_land(*it)) {
            // A river from north to south.
            if index % SIZE.x as usize / 3 == 5 {
                relief.fresh[index] = 200;
            }
        }
        map.set_land((0..pixels).map(is_land).collect(), relief);
        map
    }

    /// The same, but nowhere is the water deep.
    pub fn shallow_coast() -> WorldMap {
        let mut map = coast_map();
        for index in 0..map.elevations().len() {
            let depth = Depth::Shallow;
            map.set_paint(index, Paint { depth, ..default() });
        }
        map
    }

    #[test]
    fn shipyards_face_the_sea() {
        let map = coast_map();
        for (cursor, place, heading) in [
            // From both sides, it is the same place.
            ([95.0, 50.0], [99.15, 50.0], PI / 2.0),
            ([106.0, 50.0], [99.15, 50.0], PI / 2.0),
            // On the shores of the bay, they look into it.
            ([45.0, 108.0], [45.0, 109.15], PI),
            ([45.0, 134.0], [45.0, 130.85], 0.0),
            ([27.0, 120.0], [29.15, 120.0], PI / 2.0),
            ([64.0, 120.0], [60.85, 120.0], PI * 1.5),
        ] {
            let found = places_near(&map, cursor.into()).next().unwrap();
            assert!(found.distance(place.into()) < 0.1, "{cursor:?}: {found}");
            let found_heading = heading_at(&map, found).unwrap();
            let turn = (found_heading - heading + PI).rem_euclid(TAU) - PI;
            assert!(turn.abs() < 0.05, "{cursor:?}: {found_heading}");
            assert!(is_at_sea(&map, found));
        }
    }

    #[test]
    fn rivers_are_not_the_sea() {
        let map = coast_map();
        let river = Vec2::new(16.0, 50.0);
        assert!(ground::is_fresh_water(&map, river));
        assert_eq!(places_near(&map, river).next(), None);
        assert_eq!(to_sea(&map, river), None);
        assert!(!is_at_sea(&map, river));
        // Too far away from any land, or further inland.
        for x in [120.0, 80.0] {
            assert_eq!(places_near(&map, Vec2::new(x, 50.0)).next(), None);
        }
        assert!(!is_at_sea(&map, Vec2::new(90.0, 50.0)));
        assert!(!is_still_at_sea(&map, Vec2::new(90.0, 50.0)));
        // Shipyards were here when they were larger, and they can stay there.
        assert!(is_still_at_sea(&map, Vec2::new(98.0, 50.0)));
    }
}
