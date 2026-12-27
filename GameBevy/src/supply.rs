//! Whether what is taken from the land gets to a city. Whatever does that, such as a mine, is
//! offline unless there is a way from its region to a city of the country that owns it. Roads,
//! paths and bridges make up such a way, no matter who has built them, and it ends at a roadblock.
//! A way that gets into a region has reached everything there, so it doesn't have to go on to the
//! city itself, and in the region of a city there is no need for a road.
//!
//! Buildings for military units don't take anything from the land, so they are never offline.
//! `building_signs.rs` shows on the map what is.

use std::collections::{HashMap, HashSet};

use crate::{
    day::{Building, BuildingKind, Day, Road, RoadEnd},
    ids::{BridgeId, BuildingId, CountryId},
    news::{Event, News},
};

/// A place where pieces of roads meet. `RoadEnd` has it for a single region.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Joint {
    Middle(u16),
    /// The region with the lower number is first.
    Border(u16, u16),
    Bridge(BridgeId),
}

impl Joint {
    fn ends_of(road: &Road) -> [Self; 2] {
        let region = road.region;
        road.ends.map(|end| match end {
            RoadEnd::Middle => Self::Middle(region),
            RoadEnd::Border(beyond) => Self::Border(region.min(beyond), region.max(beyond)),
            RoadEnd::Bridge(id) => Self::Bridge(id),
        })
    }
}

/// The regions that a country can get something to its cities from. `is_blocked` tells which roads
/// don't count.
fn supplied(day: &Day, country: CountryId, is_blocked: fn(&Road) -> bool) -> HashSet<u16> {
    let mut meeting_at: HashMap<Joint, Vec<&Road>> = HashMap::new();
    for road in &day.roads {
        for joint in Joint::ends_of(road) {
            meeting_at.entry(joint).or_default().push(road);
        }
    }
    // The regions that somebody gets into there. Where a road goes on that is blocked, nobody gets
    // past it.
    let entered = |joint: Joint, roads: &[&Road]| {
        let mut regions = match joint {
            // Whoever is there has been in the region before.
            Joint::Middle(_) => vec![],
            Joint::Border(one, other) => vec![one, other],
            Joint::Bridge(id) => {
                let bridge = day.bridges.iter().find(|it| it.id == id);
                bridge.map_or(vec![], |it| it.regions.to_vec())
            }
        };
        regions.retain(|region| {
            let mut roads = roads.iter();
            !roads.any(|it| it.region == *region && is_blocked(it))
        });
        regions
    };

    let cities = day.cities.iter().filter(|it| it.country == country);
    let mut found: HashSet<u16> = cities.filter_map(|it| it.region).collect();
    let mut left: Vec<Joint> = found.iter().map(|it| Joint::Middle(*it)).collect();
    left.extend(meeting_at.iter().filter_map(|(joint, roads)| {
        let mut regions = entered(*joint, roads).into_iter();
        regions.any(|it| found.contains(&it)).then_some(*joint)
    }));
    while let Some(joint) = left.pop() {
        // Once is enough for each of them.
        let Some(roads) = meeting_at.remove(&joint) else {
            continue;
        };
        found.extend(entered(joint, &roads));
        for road in roads.into_iter().filter(|it| !is_blocked(it)) {
            found.insert(road.region);
            left.extend(Joint::ends_of(road));
        }
    }
    found
}

/// Says why a building of a kind is offline in a region, or would be, if that is so.
pub fn check_building(day: &Day, kind: BuildingKind, region: u16) -> Result<(), String> {
    match kind.is_military() {
        true => Ok(()),
        false => check(day, region),
    }
}

/// Says why nothing gets from a region to a city of the country that owns it, if that is so.
fn check(day: &Day, region: u16) -> Result<(), String> {
    let Some(owner) = day.owner_of(region) else {
        return Err("Nobody owns this region.".into());
    };
    if supplied(day, owner.id, |it| it.roadblock.is_some()).contains(&region) {
        return Ok(());
    }
    let name = &owner.name;
    Err(match supplied(day, owner.id, |_| false).contains(&region) {
        true => format!("A roadblock is on the way to the cities of {name}."),
        false => format!("No road or path leads from this region to a city of {name}."),
    })
}

/// All buildings that are offline.
pub fn cut_off(day: &Day) -> Vec<BuildingId> {
    let buildings = day.buildings.iter();
    let cut_off = buildings.filter(|it| check_building(day, it.kind, it.region).is_err());
    cut_off.map(|it| it.id).collect()
}

/// Adds to the news of a day which buildings have gone offline or come back. `before` is how
/// everything was until the player changed something.
pub fn report(before: &Day, day: &mut Day) {
    let [were_offline, are_offline] = [cut_off(before), cut_off(day)];
    for building in day.buildings.clone() {
        let Building {
            id, kind, region, ..
        } = building;
        let is_offline = are_offline.contains(&id);
        // It isn't news that a new one is offline. The dialog has said so.
        let is_new = before.building(id).is_none();
        if is_new || is_offline == were_offline.contains(&id) {
            continue;
        }
        let event = match is_offline {
            true => Event::BuildingOffline { kind },
            false => Event::BuildingOnline { kind },
        };
        let owner = day.owner_of(region).map(|it| it.id);
        let news = News::new(owner, event).about(id);
        day.newsreel.push(news.in_region(Some(region)));
    }
}

#[cfg(test)]
mod tests {
    use world_view_bevy::roads::RoadKind;

    use super::*;
    use crate::{
        colors::CountryColor,
        day::{
            Bridge, Ground,
            tests::{GROUND, SPOT, founded},
        },
    };

    const NO_WAY: &str = "No road or path leads from this region to a city of Aldoria.";
    const BLOCKED: &str = "A roadblock is on the way to the cities of Aldoria.";

    fn build(day: &mut Day, region: u16, ends: [RoadEnd; 2]) -> Road {
        let road = Road::new(RoadKind::Path, region, ends);
        day.build_road(road, None).unwrap();
        road
    }

    /// Aldoria's city is in its own region, and region 5 is theirs too.
    fn claimed() -> (Day, u16) {
        let mut day = founded();
        day.claim_region(5).unwrap();
        (day, GROUND.region.unwrap())
    }

    #[test]
    fn a_road_has_to_lead_to_the_region_of_a_city() {
        let (mut day, home) = claimed();
        assert_eq!(check(&day, home), Ok(()));
        assert_eq!(check(&day, 5).unwrap_err(), NO_WAY);
        assert_eq!(check(&day, 8).unwrap_err(), "Nobody owns this region.");

        // It goes through a region that is nobody's.
        let [five, six] = [5, 6].map(RoadEnd::Border);
        build(&mut day, 5, [RoadEnd::Middle, six]);
        assert_eq!(check(&day, 5).unwrap_err(), NO_WAY);
        // This gets there, but there is a gap in between.
        let last = build(&mut day, 6, [RoadEnd::Middle, RoadEnd::Border(home)]);
        assert_eq!(check(&day, 5).unwrap_err(), NO_WAY);
        build(&mut day, 6, [RoadEnd::Middle, five]);
        assert_eq!(check(&day, 5), Ok(()));
        day.destroy_road(last).unwrap();
        assert_eq!(check(&day, 5).unwrap_err(), NO_WAY);
    }

    #[test]
    fn a_road_reaches_a_region_at_its_border() {
        // From either side, no matter whether it goes on there.
        let (day, home) = claimed();
        for (region, beyond) in [(5, home), (home, 5)] {
            let mut day = day.clone();
            let road = build(&mut day, region, [RoadEnd::Middle, RoadEnd::Border(beyond)]);
            assert_eq!(check(&day, 5), Ok(()));
            day.block_road(road, Some(SPOT)).unwrap();
            assert_eq!(check(&day, 5).unwrap_err(), BLOCKED);
        }
    }

    #[test]
    fn a_roadblock_closes_the_way() {
        let (mut day, home) = claimed();
        let roads = [(5, home), (home, 5)].map(|(region, beyond)| {
            let ends = [RoadEnd::Middle, RoadEnd::Border(beyond)];
            build(&mut day, region, ends)
        });
        assert_eq!(check(&day, 5), Ok(()));
        // It doesn't matter on which side of the border it is.
        for road in roads {
            let mut day = day.clone();
            day.block_road(road, Some(SPOT)).unwrap();
            assert_eq!(check(&day, 5).unwrap_err(), BLOCKED);
            let blocked = *day.roads.iter().find(|it| it.is_same(&road)).unwrap();
            day.block_road(blocked, None).unwrap();
            assert_eq!(check(&day, 5), Ok(()));
        }
        // Another road out of the region is as good.
        day.block_road(roads[0], Some(SPOT)).unwrap();
        build(&mut day, 5, [RoadEnd::Border(home), RoadEnd::Border(6)]);
        assert_eq!(check(&day, 5), Ok(()));
    }

    #[test]
    fn bridges_are_part_of_the_way() {
        let (mut day, home) = claimed();
        let bridge = Bridge {
            id: BridgeId::new(),
            x: 50.0,
            y: 40.0,
            ahead: [1.0, 0.0],
            width: 4.0,
            reach: 2.5,
            regions: [home, 5],
        };
        day.build_bridge(bridge).unwrap();
        // Without any road to it, it doesn't lead anywhere.
        assert_eq!(check(&day, 5).unwrap_err(), NO_WAY);
        let over = RoadEnd::Bridge(bridge.id);
        let road = build(&mut day, 5, [RoadEnd::Middle, over]);
        assert_eq!(check(&day, 5), Ok(()));
        let beyond = build(&mut day, home, [RoadEnd::Middle, over]);
        assert_eq!(check(&day, 5), Ok(()));
        for road in [road, beyond] {
            let mut day = day.clone();
            day.block_road(road, Some(SPOT)).unwrap();
            assert_eq!(check(&day, 5).unwrap_err(), BLOCKED);
        }
        day.destroy_bridge(bridge.id, &[]).unwrap();
        assert_eq!(check(&day, 5).unwrap_err(), NO_WAY);
    }

    #[test]
    fn only_cities_of_the_same_country_count() {
        let (mut day, home) = claimed();
        build(&mut day, 5, [RoadEnd::Middle, RoadEnd::Border(home)]);
        build(&mut day, home, [RoadEnd::Middle, RoadEnd::Border(5)]);
        // The region stays Aldoria's, but the city doesn't.
        day.found_country("Borduria", CountryColor::ALL[1]).unwrap();
        let (city, country) = (day.cities[0].id, day.player.unwrap());
        day.assign_city(city, country).unwrap();
        assert_eq!(check(&day, 5).unwrap_err(), NO_WAY);
        assert_eq!(check(&day, home), Ok(()));
        // With a city of their own there, they don't need a road.
        day.choose_country(day.countries[0].id).unwrap();
        let ground = Ground {
            region: Some(5),
            ..GROUND
        };
        day.found_city("Aldhaven", ground).unwrap();
        assert_eq!(check(&day, 5), Ok(()));
    }
}
