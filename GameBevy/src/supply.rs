//! Whether what is taken from the land gets to a city. Whatever does that, such as a mine, is
//! offline unless there is a way from its region to a city of the country that owns it. Roads,
//! paths and bridges make up such a way, no matter who has built them. It ends at a roadblock, and
//! where a road is worn out. A way that gets into a region has reached everything there, so it
//! doesn't have to go on to the city itself, and in the region of a city there is no need for a
//! road.
//!
//! Factories get what they need and deliver what they make in the same way, and so do units that are
//! resupplied (`ammunition.rs`), wherever they are.
//!
//! Buildings for military units don't take anything from the land, so they don't need that. But
//! every building is offline while it is worn out. `building_signs.rs` shows on the map what is
//! offline.

use std::collections::{HashMap, HashSet};

use crate::{
    day::{Building, BuildingKind, City, Country, Day, Road, RoadEnd},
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

/// What can close a road, as far as it counts.
#[derive(Clone, Copy)]
struct Obstacles {
    roadblocks: bool,
    wear: bool,
}

impl Obstacles {
    const ALL: Self = Self::new(true, true);

    const fn new(roadblocks: bool, wear: bool) -> Self {
        Self { roadblocks, wear }
    }
}

/// The regions that a country can get something to its cities from.
fn supplied(day: &Day, country: CountryId, obstacles: Obstacles) -> HashSet<u16> {
    let cities = day.cities.iter().filter(|it| it.country == country);
    connected(day, cities, obstacles)
}

/// The regions that there is a way from to one of these cities.
fn connected<'a>(
    day: &Day,
    cities: impl Iterator<Item = &'a City>,
    obstacles: Obstacles,
) -> HashSet<u16> {
    let is_blocked = |road: &Road| obstacles.roadblocks && road.roadblock.is_some();
    let mut meeting_at: HashMap<Joint, Vec<&Road>> = HashMap::new();
    // One that is worn out is no better than none, but it isn't in the way either.
    let is_there = |road: &&Road| !obstacles.wear || !road.wear().is_out();
    for road in day.roads.iter().filter(is_there) {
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

/// Says why a building is offline, if that is so.
pub fn check_building(day: &Day, building: &Building) -> Result<(), String> {
    if building.wear().is_out() {
        return Err("It is worn out, and has to be repaired.".into());
    }
    check_new(day, building.kind, building.region)
}

/// Says why a new building of a kind would be offline in a region, if that is so.
pub fn check_new(day: &Day, kind: BuildingKind, region: u16) -> Result<(), String> {
    match kind.is_military() {
        true => Ok(()),
        false => check(day, region),
    }
}

/// Says why nothing gets from a region to a city of the country that owns it, if that is so.
fn check(day: &Day, region: u16) -> Result<(), String> {
    match day.owner_of(region) {
        Some(owner) => check_way(day, owner, region),
        None => Err("Nobody owns this region.".into()),
    }
}

/// Says why there is no way between a region and the cities of a country, if that is so. It doesn't
/// matter whose region it is.
pub fn check_way(day: &Day, owner: &Country, region: u16) -> Result<(), String> {
    let is_supplied = |obstacles| supplied(day, owner.id, obstacles).contains(&region);
    if is_supplied(Obstacles::ALL) {
        return Ok(());
    }
    let name = &owner.name;
    Err(if is_supplied(Obstacles::new(false, true)) {
        format!("A roadblock is on the way to the cities of {name}.")
    } else if is_supplied(Obstacles::new(true, false)) {
        format!("The way to the cities of {name} is worn out.")
    } else if is_supplied(Obstacles::new(false, false)) {
        format!("The way to the cities of {name} is worn out, and there is a roadblock.")
    } else {
        format!("No road or path leads from this region to a city of {name}.")
    })
}

/// The same for ammunition. It has to come from a city that can be resupplied itself.
pub fn check_delivery(day: &Day, owner: &Country, region: u16) -> Result<(), String> {
    check_way(day, owner, region)?;
    let cities = day.cities.iter();
    let cities = cities.filter(|it| it.country == owner.id && !it.cut_off);
    match connected(day, cities, Obstacles::ALL).contains(&region) {
        true => Ok(()),
        false => Err(format!(
            "The cities of {} that there is a way to can't be resupplied either.",
            owner.name
        )),
    }
}

/// All buildings that are offline.
pub fn cut_off(day: &Day) -> Vec<BuildingId> {
    // Finding the ways takes a moment, so it only happens once for each country.
    let countries = day.countries.iter().map(|it| it.id);
    let supplied: HashMap<CountryId, HashSet<u16>> = countries
        .map(|it| (it, supplied(day, it, Obstacles::ALL)))
        .collect();
    let is_supplied = |region: u16| {
        let owner = day.owner_of(region);
        owner.is_some_and(|it| supplied[&it.id].contains(&region))
    };
    let cut_off = day.buildings.iter().filter(|it| {
        let needs_way = !it.kind.is_military();
        it.wear().is_out() || needs_way && !is_supplied(it.region)
    });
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
        let is_worn = |it: &Building| it.wear().is_out();
        let event = match before.building(id) {
            Some(it) if is_worn(&building) && !is_worn(it) => Event::BuildingWorn { kind },
            Some(_) if is_offline == were_offline.contains(&id) => continue,
            Some(_) if is_offline => Event::BuildingOffline { kind },
            Some(_) => Event::BuildingOnline { kind },
            // It isn't news that a new one is offline. The dialog has said so.
            None => continue,
        };
        let owner = day.owner_of_building(&building).map(|it| it.id);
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
    fn what_is_worn_out_leads_nowhere() {
        let (mut day, home) = claimed();
        let ends = |beyond| [RoadEnd::Middle, RoadEnd::Border(beyond)];
        build(&mut day, 5, ends(home));
        build(&mut day, home, ends(5));
        let mine = day.build(BuildingKind::IronMine, SPOT, 0.0, 5).unwrap();
        let barracks = day.build(BuildingKind::Barracks, SPOT, 0.0, home).unwrap();
        // The other one still gets to the border.
        day.roads[0].worn = 100;
        assert_eq!(check(&day, 5), Ok(()));
        day.roads[1].worn = 100;
        let error = "The way to the cities of Aldoria is worn out.";
        assert_eq!(check(&day, 5).unwrap_err(), error);
        assert_eq!(cut_off(&day), [mine]);
        let mut blocked = day.clone();
        blocked.block_road(day.roads[0], Some(SPOT)).unwrap();
        blocked.roads[1].roadblock = Some(SPOT.into());
        assert!(check(&blocked, 5).unwrap_err().contains("roadblock"));
        // A barracks doesn't need a road, but it wears out too.
        day.buildings[1].worn = 200;
        assert_eq!(cut_off(&day), [mine, barracks]);
        let error = check_building(&day, &day.buildings[1]).unwrap_err();
        assert!(error.contains("repaired"), "{error}");
        day.repair_everything().unwrap();
        assert!(cut_off(&day).is_empty());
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
