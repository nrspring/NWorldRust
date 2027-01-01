//! Roads, paths and buildings wear out. Each of them lasts for a number of days, no matter how much
//! it is used. Until then, it is as good as on the first day, but the map shows how worn the roads
//! are. After that, it is of no use until somebody repairs it: nobody finds a way over such a
//! road, and such a building does nothing.
//!
//! Repairing something makes it as good as new, and costs nothing for now. Bridges last forever.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use world_view_bevy::roads::{MOST_WORN, RoadKind};

use crate::{
    day::{Building, Day, Road},
    ids::BuildingId,
    news::{Event, News, counted},
};

/// How many days they last. A year has 200.
const PATH: u32 = 100;
const ROAD: u32 = 400;
const BUILDING: u32 = 200;

/// When it lasts this many more days at most, it is time to repair it.
pub const SOON: u32 = 10;

/// How worn something is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wear {
    /// How many days it has been there since it was new, and how many it lasts.
    gone: u32,
    life: u32,
}

impl Wear {
    /// That of a building that is as old as this.
    pub fn of_building(worn: u32) -> Self {
        Self {
            gone: worn,
            life: BUILDING,
        }
    }

    /// Whether it is of no use anymore.
    pub fn is_out(self) -> bool {
        self.left() == 0
    }

    /// How many more days it lasts.
    pub fn left(self) -> u32 {
        self.life.saturating_sub(self.gone)
    }

    /// How good it still is, in percent. That is only 0 when it is worn out.
    pub fn condition(self) -> u32 {
        (100 * self.left()).div_ceil(self.life)
    }

    /// Whether it should be repaired soon.
    pub fn is_urgent(self) -> bool {
        self.left() <= SOON
    }

    /// Whether it is worn enough for a repair to make a difference.
    pub fn is_worn(self) -> bool {
        self.condition() <= 90
    }

    /// How worn it looks on the map.
    pub fn look(self) -> u8 {
        let share = self.gone.min(self.life) * u32::from(MOST_WORN) / self.life;
        share as u8
    }
}

impl Road {
    pub fn wear(&self) -> Wear {
        Wear {
            gone: self.worn,
            life: match self.kind {
                RoadKind::Path => PATH,
                RoadKind::Paved => ROAD,
            },
        }
    }

    /// Whether nobody gets anything over it, because of a roadblock or because it is worn out.
    pub fn is_closed(&self) -> bool {
        self.roadblock.is_some() || self.wear().is_out()
    }
}

impl Building {
    pub fn wear(&self) -> Wear {
        Wear::of_building(self.worn)
    }
}

/// How many things there are that are worn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Worn {
    pub paths: usize,
    pub roads: usize,
    pub buildings: usize,
}

impl Worn {
    pub fn count(self) -> usize {
        self.paths + self.roads + self.buildings
    }

    /// For example "2 paths, 1 building".
    pub fn in_words(self) -> String {
        let all = [
            (self.paths, "path"),
            (self.roads, "road"),
            (self.buildings, "building"),
        ];
        let there = all.into_iter().filter(|it| it.0 > 0);
        let words: Vec<_> = there.map(|(count, noun)| counted(count, noun)).collect();
        words.join(", ")
    }
}

impl Day {
    /// Everything is a day older. The news about buildings comes from `supply.rs`.
    pub fn wear_down(&mut self) {
        let mut worn_out = Vec::new();
        for road in self.roads.iter_mut().filter(|it| !it.wear().is_out()) {
            road.worn += 1;
            worn_out.extend(road.wear().is_out().then_some(*road));
        }
        for road in worn_out {
            let owner = self.owner_of(road.region).map(|it| it.id);
            let news = News::new(owner, Event::RoadWorn { kind: road.kind });
            self.newsreel.push(news.in_region(Some(road.region)));
        }
        let mut buildings = self.buildings.iter_mut();
        while let Some(building) = buildings.find(|it| !it.wear().is_out()) {
            building.worn += 1;
        }
    }

    /// How much there is that the player can repair and that is as worn as `is_wanted` says.
    pub fn count_worn(&self, is_wanted: fn(Wear) -> bool) -> Worn {
        let is_ours = |region| self.check_region(Some(region)).is_ok();
        let roads = |kind: RoadKind| {
            let roads = self.roads.iter().filter(|it| it.kind == kind);
            let roads = roads.filter(|it| is_wanted(it.wear()) && is_ours(it.region));
            roads.count()
        };
        let buildings = self.buildings.iter().filter(|it| is_wanted(it.wear()));
        Worn {
            paths: roads(RoadKind::Path),
            roads: roads(RoadKind::Paved),
            buildings: buildings.filter(|it| is_ours(it.region)).count(),
        }
    }

    /// Makes a building as good as new, unless it belongs to another country.
    pub fn repair_building(&mut self, id: BuildingId) -> Result<(), String> {
        let building = self.building(id).ok_or("There is no such building.")?;
        let (kind, region) = (building.kind, building.region);
        self.check_region(Some(region))?;
        self.check_peace(id)?;
        for building in self.buildings.iter_mut().filter(|it| it.id == id) {
            building.worn = 0;
        }
        let news = News::new(self.player, Event::BuildingRepaired { kind });
        self.newsreel.push(news.about(id).in_region(Some(region)));
        Ok(())
    }

    /// The same for everything that is worn, except in the regions of other countries.
    pub fn repair_everything(&mut self) -> Result<(), String> {
        let what = self.count_worn(Wear::is_worn);
        if what.count() == 0 {
            return Err("Nothing has to be repaired.".into());
        }
        let regions = self.roads.iter().map(|it| it.region);
        let regions = regions.chain(self.buildings.iter().map(|it| it.region));
        let ours: HashSet<u16> = regions
            .filter(|it| self.check_region(Some(*it)).is_ok())
            .collect();
        for road in &mut self.roads {
            if ours.contains(&road.region) && road.wear().is_worn() {
                road.worn = 0;
            }
        }
        let busy = self.buildings.iter().map(|it| it.id);
        let busy: HashSet<_> = busy.filter(|it| self.check_peace(*it).is_err()).collect();
        let buildings = self.buildings.iter_mut();
        for building in buildings.filter(|it| !busy.contains(&it.id)) {
            if ours.contains(&building.region) && building.wear().is_worn() {
                building.worn = 0;
            }
        }
        let news = News::new(self.player, Event::EverythingRepaired { what });
        self.newsreel.push(news);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::Vec2;

    use super::*;
    use crate::{
        colors::CountryColor,
        day::{
            BuildingKind, RoadEnd,
            tests::{GROUND, founded},
        },
    };

    const SPOT: Vec2 = Vec2::new(40.0, 30.0);

    /// A path and a road out of the region of the city, and a sawmill there.
    fn built() -> (Day, u16, BuildingId) {
        let mut day = founded();
        let region = GROUND.region.unwrap();
        for (kind, beyond) in [(RoadKind::Path, 5), (RoadKind::Paved, 6)] {
            let ends = [RoadEnd::Middle, RoadEnd::Border(beyond)];
            day.build_road(Road::new(kind, region, ends), None).unwrap();
        }
        let sawmill = day.build(BuildingKind::Sawmill, SPOT, 0.0, region);
        (day, region, sawmill.unwrap())
    }

    fn after(day: &Day, days: u32) -> Day {
        (0..days).fold(day.clone(), |day, _| day.next())
    }

    fn headlines(day: &Day) -> Vec<String> {
        day.newsreel.iter().map(|it| it.headline(day)).collect()
    }

    #[test]
    fn everything_lasts_for_some_time() {
        let (day, _, sawmill) = built();
        let state = |day: &Day| {
            let roads = [day.roads[0], day.roads[1]].map(|it| it.wear());
            let [path, road] = roads.map(|it| (it.condition(), it.look()));
            (
                path,
                road,
                day.building(sawmill).unwrap().wear().condition(),
            )
        };
        assert_eq!(state(&day), ((100, 0), (100, 0), 100));
        let later = after(&day, 50);
        assert_eq!(state(&later), ((50, 5), (88, 1), 75));
        assert!(!later.roads[0].is_closed());

        let last = after(&day, PATH - 1);
        assert_eq!(state(&last).0, (1, 9));
        assert!(!last.roads[0].is_closed());
        let out = last.next();
        assert_eq!(state(&out).0, (0, 10));
        assert!(out.roads[0].is_closed() && !out.roads[1].is_closed());
        assert!(headlines(&out).contains(&"A path is worn out".into()));
        // It isn't news again, and doesn't get any worse.
        let then = out.next();
        assert_eq!(then.roads[0], out.roads[0]);
        assert!(!headlines(&then).contains(&"A path is worn out".into()));

        let out = after(&day, BUILDING);
        assert_eq!(state(&out).2, 0);
        assert!(headlines(&out).contains(&"The sawmill is worn out".into()));
        assert!(!headlines(&out).iter().any(|it| it.contains("offline")));
        assert_eq!(after(&day, ROAD).roads[1].wear().condition(), 0);
    }

    #[test]
    fn repairs_make_it_new() {
        let (day, region, sawmill) = built();
        let mut fresh = after(&day, 5);
        assert_eq!(fresh.count_worn(Wear::is_worn), Worn::default());
        assert!(fresh.repair_everything().is_err());

        let mut day = after(&day, 95);
        let worn = Worn {
            paths: 1,
            roads: 1,
            buildings: 1,
        };
        assert_eq!(day.count_worn(Wear::is_worn), worn);
        assert_eq!(day.count_worn(Wear::is_urgent).in_words(), "1 path");
        // Others can't do it.
        let ours = day.player;
        let mut theirs = day.clone();
        theirs
            .found_country("Brell", CountryColor::numbered(4))
            .unwrap();
        assert_eq!(theirs.count_worn(Wear::is_worn).count(), 0);
        assert!(theirs.repair_everything().is_err());
        assert!(theirs.repair_building(sawmill).is_err());
        theirs.choose_country(ours.unwrap()).unwrap();
        assert_eq!(theirs.count_worn(Wear::is_worn), worn);

        let mut one = day.clone();
        one.repair_building(sawmill).unwrap();
        assert_eq!(one.building(sawmill).unwrap().worn, 0);
        assert_eq!(one.roads, day.roads);
        assert_eq!(
            headlines(&one).last().unwrap(),
            "Aldoria repairs the sawmill"
        );
        assert_eq!(one.newsreel.last().unwrap().region, Some(region));

        day.repair_everything().unwrap();
        assert_eq!(day.count_worn(Wear::is_worn).count(), 0);
        assert!(day.roads.iter().all(|it| it.worn == 0));
        assert_eq!(
            headlines(&day).last().unwrap(),
            "Aldoria repairs 1 path, 1 road, 1 building"
        );
    }

    #[test]
    fn what_becomes_better_is_new_too() {
        let (day, region, sawmill) = built();
        let mut day = after(&day, 30);
        day.upgrade(sawmill).unwrap();
        assert_eq!(day.building(sawmill).unwrap().worn, 0);
        let before = day.roads[0];
        let paved = Road::new(RoadKind::Paved, region, before.ends);
        day.build_road(paved, Some(before)).unwrap();
        assert_eq!(day.roads.last().unwrap().worn, 0);
        assert_eq!(day.roads.len(), 2);
    }
}
