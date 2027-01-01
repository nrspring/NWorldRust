//! What there is on the shores around a battle at sea. The cities, the buildings and the units
//! there don't take part in it, but they are on its map. Only the forts that stand right at the
//! water do (`meetings.rs`).

use bevy::prelude::*;
use world_view_bevy::{
    cities,
    map::WorldMap,
    region::{RegionId, RegionKind},
};

use crate::{
    day::{City, Day},
    ground,
    ids::{BuildingId, CityId},
    units::{Means, Unit},
};

/// How much land there can be between somebody and the battle, and how far away from its region
/// they can be altogether, in map pixels. The rest is water: along many shores, the shallow water
/// is a narrow region of its own, and ships that fight behind that are still close to them.
const INLAND: f32 = 6.0;
pub const FARTHEST: f32 = 12.0;

/// How much water there can be between the shore of a fort and a region of the sea at most, so that
/// its cannons reach the ships there, in map pixels.
const IN_FRONT: f32 = 1.5;

/// How far apart the places are that tell how much of a way leads over land, in map pixels.
const STEP: f32 = 0.5;

/// No city reaches further from its middle than this, in map pixels.
const LARGEST_CITY: f32 = 30.0;

/// Everything that is close enough to a region of the sea.
#[derive(Default)]
pub struct Coast {
    pub cities: Vec<CityId>,
    pub buildings: Vec<BuildingId>,
    /// Those who are in an army aren't there, but the army is.
    pub units: Vec<Unit>,
    /// The way to each of them, from the closest place in the region.
    pub ways: Vec<[Vec2; 2]>,
}

impl Coast {
    /// There is nothing around a region that is on land.
    pub fn around(region: RegionId, day: &Day, map: &WorldMap) -> Self {
        let mut found = Self::default();
        if !is_sea(region) {
            return found;
        }
        for city in &day.cities {
            let reach = reach_of(map, region, city);
            let way = reach.and_then(|it| way_to(map, region, city.place(), it));
            if let Some(way) = way {
                found.cities.push(city.id);
                found.ways.push(way);
            }
        }
        for building in &day.buildings {
            if let Some(way) = way_to(map, region, building.place(), 0.0) {
                found.buildings.push(building.id);
                found.ways.push(way);
            }
        }
        for unit in day.units() {
            // Whoever is in the region itself takes part in the battle.
            let place = unit.place;
            let place = place.filter(|it| ground::any_region_at(map, *it) != Some(region));
            let is_near = |place: Vec2| match unit.means {
                Means::Land | Means::Horse => true,
                Means::Water(_) => closest(map, place, INLAND, |it| map.is_land(it)).is_some(),
            };
            let place = place.filter(|it| is_near(*it));
            if let Some(way) = place.and_then(|it| way_to(map, region, it, 0.0)) {
                found.units.push(unit.unit);
                found.ways.push(way);
            }
        }
        found
    }
}

/// Whether only ships can be in a region.
pub fn is_sea(region: RegionId) -> bool {
    !matches!(region.kind(), RegionKind::Land | RegionKind::Mountains)
}

/// Where the water begins in front of a fort at this place, if it is close enough to a region of the
/// sea to shoot at the ships there: the closest place in that region.
pub fn waterfront(map: &WorldMap, region: RegionId, fort: Vec2) -> Option<Vec2> {
    if !is_sea(region) {
        return None;
    }
    let [there, _] = way_to(map, region, fort, 0.0)?;
    let shore = closest(map, fort, FARTHEST, |it| !map.is_land(it))?;
    (there.distance(fort) - shore.distance(fort) <= IN_FRONT).then_some(there)
}

/// How far a city reaches from its middle, unless it is too far away from a region anyway.
fn reach_of(map: &WorldMap, region: RegionId, city: &City) -> Option<f32> {
    let is_there = |index| map.region_at(index) == Some(region);
    closest(map, city.place(), FARTHEST + LARGEST_CITY, is_there)?;
    let city = cities::City::new(map, city.place(), city.seed, city.population);
    Some(city.map_or(0.0, |it| it.reach()))
}

/// The way from a region of the sea to something on its shores, or on those nearby. There is none
/// if that is too far away. `reach` is how far it reaches from its middle.
fn way_to(map: &WorldMap, region: RegionId, place: Vec2, reach: f32) -> Option<[Vec2; 2]> {
    let is_there = |index| map.region_at(index) == Some(region);
    let from = closest(map, place, FARTHEST + reach, is_there)?;
    let steps = (from.distance(place) / STEP).ceil();
    let on_land = (0..steps as usize).filter(|it| {
        let share = (*it as f32 + 0.5) / steps;
        !ground::is_sea(map, from.lerp(place, share))
    });
    let is_close = on_land.count() as f32 * STEP <= INLAND + reach;
    is_close.then_some([from, place])
}

/// The middle of the closest pixel that is like that, up to a distance.
pub fn closest(
    map: &WorldMap,
    place: Vec2,
    farthest: f32,
    is_so: impl Fn(usize) -> bool,
) -> Option<Vec2> {
    let last = map.area().max.as_ivec2() - 1;
    let corner = |it: Vec2| it.floor().as_ivec2().clamp(IVec2::ZERO, last).as_uvec2();
    let [first, last] = [corner(place - farthest), corner(place + farthest)];
    let mut best: Option<(f32, Vec2)> = None;
    for y in first.y..=last.y {
        for x in first.x..=last.x {
            let middle = UVec2::new(x, y).as_vec2() + 0.5;
            let distance = middle.distance(place);
            let is_better = distance <= best.map_or(farthest, |it| it.0);
            if is_better && is_so(map.index(x, y)) {
                best = Some((distance, middle));
            }
        }
    }
    Some(best?.1)
}

#[cfg(test)]
pub mod tests {
    use std::sync::Arc;

    use world_view_bevy::{map::Relief, region::RegionMap};

    use super::*;
    use crate::{
        armies::tests::add_troop,
        colors::CountryColor,
        day::BuildingKind,
        founding::tests::SIZE,
        ids::ShipId,
        production::tests::with_militia,
        ships::{Ship, ShipKind},
        troops::TroopKind,
    };

    /// The regions on the map: the land, the shallow water next to it, and the open sea.
    pub fn regions() -> [RegionId; 3] {
        let kinds = [
            RegionKind::Land,
            RegionKind::ShallowWater,
            RegionKind::DeepWater,
        ];
        let mut number = 0;
        kinds.map(|kind| {
            number += 1;
            RegionId::new(kind, number)
        })
    }

    /// The land is in the west, up to 100. The open sea begins at 105.
    pub fn map() -> WorldMap {
        let mut map = WorldMap::new(SIZE.x, SIZE.y);
        let pixels = SIZE.element_product() as usize;
        let [land, shallow, deep] = regions();
        let column = |index: usize| index % SIZE.x as usize;
        let is_land = (0..pixels).map(|it| column(it) < 100).collect();
        map.set_land(is_land, Relief::flat(pixels));
        let region = |index: usize| match column(index) {
            0..100 => land,
            100..105 => shallow,
            _ => deep,
        };
        map.set_regions(Arc::new(RegionMap::new((0..pixels).map(region).collect())));
        map
    }

    /// Adds a ship of the player's country.
    pub fn add_ship(day: &mut Day, place: Vec2) -> Unit {
        let ship = Ship {
            id: ShipId::new(),
            name: "Aurora".into(),
            kind: ShipKind::MediumWarship,
            country: day.player.unwrap(),
            place: place.into(),
            heading: 0.0,
            moves: 10.0,
            army: None,
            cannons: Default::default(),
            rounds: 0,
            cut_off: false,
            damage: 0,
            is_mended: false,
        };
        let unit = Unit::Ship(ship.id);
        day.ships.push(ship);
        unit
    }

    /// Two countries with a ship each on the open sea.
    pub fn at_sea() -> Day {
        let (mut day, _) = with_militia(1_000);
        let player = day.player.unwrap();
        (day.cities[0].x, day.cities[0].y) = (30.0, 70.0);
        day.cities[0].region = Some(regions()[0].raw());
        day.people[0].place = Some(Vec2::new(40.0, 70.0).into());
        day.troops[0].place = Vec2::new(40.0, 80.0).into();
        add_ship(&mut day, Vec2::new(120.0, 70.0));
        day.found_country("Borduria", CountryColor::numbered(0))
            .unwrap();
        add_ship(&mut day, Vec2::new(140.0, 70.0));
        day.choose_country(player).unwrap();
        day
    }

    #[test]
    fn finds_what_is_on_the_shores() {
        let map = map();
        let [land, shallow, deep] = regions();
        let day = at_sea();
        let coast = Coast::around(deep, &day, &map);
        assert!(coast.cities.is_empty() && coast.buildings.is_empty());
        assert!(coast.units.is_empty() && coast.ways.is_empty());

        let mut day = day;
        let gunners = add_troop(&mut day, "Gunners", TroopKind::LightArtillery, 100);
        day.troops[1].place = Vec2::new(96.0, 50.0).into();
        let place = Vec2::new(97.0, 90.0);
        day.build(BuildingKind::Fort, place, 0.0, land.raw())
            .unwrap();
        // The city begins further out than its middle.
        day.cities[0].x = 92.0;
        for region in [shallow, deep] {
            let coast = Coast::around(region, &day, &map);
            assert_eq!(coast.units, [gunners]);
            assert_eq!(coast.cities, [day.cities[0].id]);
            assert_eq!(coast.buildings, [day.buildings[0].id]);
            assert_eq!(coast.ways.len(), 3);
            for [from, _] in coast.ways {
                assert_eq!(ground::any_region_at(&map, from), Some(region));
            }
        }
        // Too far inland, even though that isn't far from the shallow water.
        day.troops[1].place = Vec2::new(92.0, 50.0).into();
        assert!(Coast::around(shallow, &day, &map).units.is_empty());
        // Nobody watches what happens on land.
        assert!(Coast::around(land, &day, &map).ways.is_empty());
    }

    #[test]
    fn ships_near_a_shore_are_there_too() {
        let map = map();
        let [_, shallow, deep] = regions();
        let mut day = at_sea();
        let ship = add_ship(&mut day, Vec2::new(102.0, 40.0));
        assert_eq!(Coast::around(deep, &day, &map).units, [ship]);
        // Out there, both of the others take part in the battle or are too far from any shore.
        assert!(Coast::around(shallow, &day, &map).units.is_empty());
    }

    #[test]
    fn finds_the_closest_pixel() {
        let map = map();
        let sea = |place: Vec2, farthest| closest(&map, place, farthest, |it| !map.is_land(it));
        let found = sea(Vec2::new(97.0, 50.5), 6.0);
        assert_eq!(found, Some(Vec2::new(100.5, 50.5)));
        assert_eq!(sea(Vec2::new(97.0, 50.5), 3.0), None);
        // This is close to the edge of the map.
        assert!(sea(Vec2::new(99.0, 0.2), 4.0).is_some());
    }
}
