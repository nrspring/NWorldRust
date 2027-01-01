//! Where units are when they come to the map: next to the city, the building or the army that they
//! are from. All of them keep some distance from the others, so that the player can see each one.

use std::{
    f32::consts::{FRAC_PI_2, TAU},
    iter,
};

use bevy::math::Vec2;
use world_view_bevy::{cities::City, map::WorldMap};

use crate::{
    buildings,
    cargo::REACH,
    day::{Building, Day},
    ground,
    ships::ShipKind,
    units::Means,
};

/// How many directions there are to look for a place in.
const DIRECTIONS: usize = 16;

/// How far outside of a city or a building a troop can stand, in map pixels. The closest ones come
/// first.
const OUTSIDE: [f32; 5] = [0.7, 1.6, 2.6, 3.8, 5.2];

/// How much closer that can be to a building, because it doesn't need all of the ground around it.
const CLOSER: f32 = 0.5;

/// The same for a new ship and the middle of its shipyard.
const BERTHS: [f32; 7] = [4.2, 5.5, 6.9, 8.3, 10.2, 12.2, 15.2];

/// The same for somebody who leaves an army, and the middle of that.
const BESIDE: [f32; 5] = [1.9, 2.9, 4.0, 5.2, 6.5];

/// The same for a ship that leaves a fleet.
const BESIDE_FLEET: [f32; 4] = [SHIPS_APART, 4.5, 6.0, 8.0];

/// How far apart the places are where somebody could land, in map pixels.
const LANDING: f32 = 0.5;

/// How far troops are from each other at least, and ships, in map pixels.
const APART: f32 = 1.3;
pub const SHIPS_APART: f32 = 3.2;

/// How far apart the places are where somebody looks for the edge of a city, in map pixels, and how
/// many of them there are at most.
const STEP: f32 = 0.25;
const STEPS: usize = 80;

/// This angle takes the next one well away from all that were before.
const GOLDEN: f32 = 2.399_963;

/// Where a new militia stands: right outside of its city, and in the same region. The next one is
/// on another side.
pub fn outside_city(map: &WorldMap, day: &Day, city: &City, region: Option<u16>) -> Option<Vec2> {
    let first = GOLDEN * day.troops.len() as f32;
    let edge = |angle: f32, distance: f32| {
        let ahead = Vec2::from_angle(first + angle);
        let mut places = (0..STEPS).map(|it| city.middle() + STEP * it as f32 * ahead);
        places.find(|it| city.distance(*it) >= distance)
    };
    let directions = || (0..DIRECTIONS).map(|it| TAU * it as f32 / DIRECTIONS as f32);
    let places = OUTSIDE
        .into_iter()
        .flat_map(|distance| directions().filter_map(move |angle| edge(angle, distance)));
    first_free(map, day, region, places)
}

/// Where a troop comes out of the building that it was trained in: in front of that, as long as
/// there is room.
pub fn outside_building(map: &WorldMap, day: &Day, building: &Building) -> Option<Vec2> {
    let reach = buildings::reach(building.kind);
    let places = OUTSIDE.into_iter().flat_map(|distance| {
        let around = around(building.heading).into_iter();
        around.map(move |ahead| building.place() + (reach + distance - CLOSER) * ahead)
    });
    first_free(map, day, Some(building.region), places)
}

/// Where somebody stands who leaves an army that is at a `place`: next to it, and in the same
/// region.
pub fn beside_army(map: &WorldMap, day: &Day, place: Vec2) -> Option<Vec2> {
    let places = BESIDE.into_iter().flat_map(|distance| {
        let around = around(FRAC_PI_2).into_iter();
        around.map(move |ahead| place + distance * ahead)
    });
    first_free(map, day, ground::region_at(map, place), places)
}

/// Where a new ship is on the water: as close to the front of its shipyard as possible.
pub fn berth(map: &WorldMap, day: &Day, yard: &Building, kind: ShipKind) -> Option<Vec2> {
    let is_free = |place: &Vec2| {
        let mut ships = day.ships.iter();
        ships.all(|it| Vec2::from(it.place).distance(*place) >= SHIPS_APART)
    };
    let places = BERTHS.into_iter().flat_map(|distance| {
        let around = around(yard.heading).into_iter();
        around.map(move |ahead| ground::rounded(yard.place() + distance * ahead))
    });
    places
        .filter(|it| kind.can_float(map, *it))
        .find(|it| is_free(it))
}

/// Where a ship is that leaves a fleet at a `place`: next to it, and in the same part of the sea,
/// river or lake.
pub fn beside_fleet(map: &WorldMap, day: &Day, kind: ShipKind, place: Vec2) -> Option<Vec2> {
    let region = ground::any_region_at(map, place);
    let is_free = |it: &Vec2| {
        let mut ships = day.ships.iter();
        ships.all(|ship| Vec2::from(ship.place).distance(*it) >= SHIPS_APART - 0.01)
    };
    let places = BESIDE_FLEET.into_iter().flat_map(|distance| {
        let around = around(0.0).into_iter();
        around.map(move |ahead| ground::rounded(place + distance * ahead))
    });
    places
        .filter(|it| ground::any_region_at(map, *it) == region && kind.can_float(map, *it))
        .find(|it| is_free(it))
}

/// Where somebody lands from a ship at a `place`: on the closest shore that is free. Riders don't
/// get into woods.
pub fn ashore(map: &WorldMap, day: &Day, place: Vec2, means: Means) -> Option<Vec2> {
    let steps = (REACH / LANDING) as usize;
    let places = (1..=steps).flat_map(|step| {
        let around = around(0.0).into_iter();
        around.map(move |ahead| ground::rounded(place + LANDING * step as f32 * ahead))
    });
    let is_good = |it: &Vec2| {
        let region = ground::region_at(map, *it);
        let is_thicket = means == Means::Horse && ground::is_wooded(map, *it);
        !is_thicket && first_free(map, day, region, iter::once(*it)).is_some()
    };
    places.into_iter().find(is_good)
}

/// All directions, beginning with the one that something faces. That is an angle clockwise from
/// north.
pub fn around(heading: f32) -> Vec<Vec2> {
    let steps = (0..DIRECTIONS as i32).map(|it| if it % 2 == 0 { it / 2 } else { -(it + 1) / 2 });
    let angles = steps.map(|it| heading + TAU * it as f32 / DIRECTIONS as f32);
    angles.map(|it| Vec2::new(it.sin(), -it.cos())).collect()
}

/// The first of these places where a troop can stand.
fn first_free(
    map: &WorldMap,
    day: &Day,
    region: Option<u16>,
    places: impl Iterator<Item = Vec2>,
) -> Option<Vec2> {
    let is_free = |place: Vec2| {
        let mut units = day.units().filter_map(|it| it.place);
        let mut buildings = day.buildings.iter();
        units.all(|it| it.distance(place) >= APART)
            && buildings.all(|it| it.place().distance(place) >= buildings::reach(it.kind))
    };
    places.map(ground::rounded).find(|place| {
        ground::check(map, *place).is_ok()
            && ground::is_open(map, *place)
            && ground::region_at(map, *place) == region
            && is_free(*place)
    })
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;
    use crate::{
        buildings::tests::wooded_map,
        day::{BuildingKind, tests::founded},
        shores::{self, tests::shallow_coast},
        units::Unit,
    };
    use bevy::prelude::*;

    #[test]
    fn militias_stand_around_their_city() {
        let map = wooded_map();
        let mut day = founded();
        let place = Vec2::new(25.0, 30.0);
        let city = City::new(&map, place, 7, 10_000).unwrap();
        let region = ground::region_at(&map, place);
        let mut places: Vec<Vec2> = Vec::new();
        for _ in 0..30 {
            let camp = outside_city(&map, &day, &city, region).unwrap();
            assert!((0.6..6.0).contains(&city.distance(camp)), "{camp}");
            assert!(places.iter().all(|it| it.distance(camp) >= APART));
            assert_eq!(ground::region_at(&map, camp), region);
            // One more each day.
            day = day.next();
            day.raise_militia(day.cities[0].id, 1, camp).unwrap();
            places.push(camp);
        }
        // They aren't all on the same side.
        let middle = places.iter().sum::<Vec2>() / places.len() as f32;
        assert!(middle.distance(city.middle()) < 2.0, "{middle}");
        // There is none if the region isn't the right one.
        assert_eq!(outside_city(&map, &day, &city, Some(3)), None);
    }

    #[test]
    fn troops_come_out_at_the_front() {
        let map = wooded_map();
        let place = Vec2::new(25.0, 100.0);
        let region = ground::region_at(&map, place).unwrap();
        for (heading, ahead) in [(0.0, Vec2::NEG_Y), (PI / 2.0, Vec2::X), (PI, Vec2::Y)] {
            let mut day = founded();
            day.cities[0].region = Some(region);
            day.build(BuildingKind::Barracks, place, heading, region)
                .unwrap();
            let spot = outside_building(&map, &day, &day.buildings[0]).unwrap();
            let way = spot - place;
            assert!(way.length() >= buildings::reach(BuildingKind::Barracks) - 0.01);
            assert!(way.normalize().dot(ahead) > 0.99, "{way}");
            // The next one is beside that.
            let leader = Unit::Person(day.people[0].id);
            day.move_unit(leader, spot, 0.0, None, 0.0).unwrap();
            let other = outside_building(&map, &day, &day.buildings[0]).unwrap();
            assert!((APART..3.0).contains(&other.distance(spot)));
        }
    }

    #[test]
    fn ships_are_in_front_of_their_shipyard() {
        let map = shallow_coast();
        let mut day = founded();
        let place = shores::places_near(&map, Vec2::new(98.0, 50.0));
        let place = { place }.next().unwrap();
        let heading = shores::heading_at(&map, place).unwrap();
        let region = day.cities[0].region.unwrap();
        day.build(BuildingKind::Shipyard, place, heading, region)
            .unwrap();
        day.upgrade(day.buildings[0].id).unwrap();
        let mut places: Vec<Vec2> = Vec::new();
        for kind in [ShipKind::Frigate, ShipKind::LargeTransport] {
            let berth = berth(&map, &day, &day.buildings[0], kind).unwrap();
            assert!(kind.can_float(&map, berth));
            assert!(
                berth.x > place.x + 2.0 && berth.distance(place) < 9.0,
                "{berth}"
            );
            assert!(places.iter().all(|it| it.distance(berth) >= SHIPS_APART));
            let yard = day.buildings[0].id;
            day.order_ship(yard, kind, berth, heading).unwrap();
            for _ in 0..10 {
                day = day.next();
            }
            places.push(berth);
        }
        assert_eq!(day.ships.len(), 2);
    }
}
