//! Things that fail: a path, a road, a bridge or a building can fail when a day ends (see [`crate::rules`]). One that has
//! failed stays where it is until it is mended, for three quarters of what it costs new (see [`mend_price`]). A path, road or bridge is drawn as ruined
//! and is mended by building it again. A building (a gatherer, shipyard, barracks, archery range, stable or fort) is said to
//! have broken down, does nothing for its country until it is mended, and is mended from its popup.

use macroquad::math::{vec2, Vec2};
use nworld_map::world::Resource;
use serde::{Deserialize, Serialize};

use crate::barracks::BarracksKind;
use crate::bridge::BridgeLink;
use crate::day::DaySave;
use crate::format;
use crate::fort::FortSize;
use crate::gatherer::GathererKind;
use crate::ids::{BarracksId, BridgeId, CountryId, FortId, GathererId, Guid, ShipyardId};
use crate::newsreel::{Cost, Event, News};
use crate::path::{Kind, PathPiece, PathSegment};
use crate::shipyard::{upgrade_full_cost, ShipyardKind};
use crate::transfer::Asset;

/// The chance, as a fraction, that a path fails on a day: 2%. The tests are written in terms of it, and one checks
/// that it is this.
pub const PATH_FAILURE: f32 = 0.02;
/// The chance that a road fails on a day: 0.1%.
pub const ROAD_FAILURE: f32 = 0.001;
/// The chance that a bridge fails on a day: 0.05%.
pub const BRIDGE_FAILURE: f32 = 0.0005;

/// What mending takes of something that costs `full` new, coins or a resource: three quarters of it, rounded up to a whole.
pub fn mend_price(full: u64) -> u64 {
    full.saturating_mul(3).div_ceil(4)
}

/// One thing that can fail, and so can be listed as failed.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Thing {
    /// A segment of path.
    Path(PathSegment),
    /// A segment of road.
    Road(PathSegment),
    /// A segment of path that starts at the end of a bridge.
    PathLink(BridgeLink),
    /// A segment of road that starts at the end of a bridge.
    RoadLink(BridgeLink),
    Bridge(BridgeId),
    /// A gatherer, and what kind it is, which says how often it breaks down.
    Gatherer(GathererId, GathererKind),
    /// A shipyard, and its size, which says how often it breaks down. It can't be upgraded while it is broken.
    Shipyard(ShipyardId, ShipyardKind),
    /// A barracks, an archery range or a stable.
    Barracks(BarracksId, BarracksKind),
    /// A fort, and its size, as for a shipyard.
    Fort(FortId, FortSize),
}

impl Thing {
    /// The thing that a piece of path or road of `kind` is.
    pub fn of(kind: Kind, piece: PathPiece) -> Self {
        match (kind, piece) {
            (Kind::Path, PathPiece::Segment(s)) => Self::Path(s),
            (Kind::Road, PathPiece::Segment(s)) => Self::Road(s),
            (Kind::Path, PathPiece::Link(l)) => Self::PathLink(l),
            (Kind::Road, PathPiece::Link(l)) => Self::RoadLink(l),
        }
    }

    /// The id of the building it is, if it is one, and not a path, road or bridge.
    pub fn building_id(self) -> Option<Guid> {
        match self {
            Self::Gatherer(id, _) => Some(id.into()),
            Self::Shipyard(id, _) => Some(id.into()),
            Self::Barracks(id, _) => Some(id.into()),
            Self::Fort(id, _) => Some(id.into()),
            Self::Path(_) | Self::Road(_) | Self::PathLink(_) | Self::RoadLink(_) | Self::Bridge(_) => None,
        }
    }

    /// What to call it: "path", "road", "bridge", or the kind of building.
    pub fn name(self) -> &'static str {
        match self {
            Self::Path(_) | Self::PathLink(_) => "path",
            Self::Road(_) | Self::RoadLink(_) => "road",
            Self::Bridge(_) => "bridge",
            Self::Gatherer(_, kind) => kind.noun(),
            Self::Shipyard(_, kind) => kind.noun(),
            Self::Barracks(_, kind) => kind.noun(),
            Self::Fort(_, size) => size.noun(),
        }
    }

    /// How likely it is to fail on a day, as a fraction.
    pub fn chance(self) -> f32 {
        match self {
            Self::Path(_) | Self::PathLink(_) => PATH_FAILURE,
            Self::Road(_) | Self::RoadLink(_) => ROAD_FAILURE,
            Self::Bridge(_) => BRIDGE_FAILURE,
            Self::Gatherer(_, kind) => kind.failure_chance(),
            // The smallest of a building that comes in sizes breaks down as often as a road fails, and the rest, with those that
            // come in one size, as often as a bridge.
            Self::Shipyard(_, ShipyardKind::Small) | Self::Fort(_, FortSize::Small) => ROAD_FAILURE,
            Self::Shipyard(..) | Self::Barracks(..) | Self::Fort(..) => BRIDGE_FAILURE,
        }
    }
}

/// The broken paths and roads in a country's regions: what mending them all would take.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrokenWays {
    pub things: Vec<Thing>,
    pub paths: u32,
    pub roads: u32,
    /// What mending them all costs, in coins: each costs what mending it by itself does.
    pub cost: i64,
}

impl BrokenWays {
    /// How many there are of each, in words: "7 paths and 1 road".
    pub fn words(&self) -> String {
        let of = |count: u32, noun: &str| (count > 0).then(|| format!("{} {noun}{}", format::thousands(count), if count == 1 { "" } else { "s" }));
        [of(self.paths, "path"), of(self.roads, "road")].into_iter().flatten().collect::<Vec<_>>().join(" and ")
    }
}

impl DaySave {
    /// The broken paths and roads, those from the ends of bridges too, that are in regions `country` owns. A segment is in one
    /// region, so one over the border, or in a region nobody owns, is not among them. Bridges are not paths or roads.
    pub fn broken_ways(&self, country: CountryId) -> BrokenWays {
        let mut broken = BrokenWays::default();
        for thing in &self.failed {
            let (region, kind) = match *thing {
                Thing::Path(s) => (s.region, Kind::Path),
                Thing::Road(s) => (s.region, Kind::Road),
                Thing::PathLink(l) => (l.region, Kind::Path),
                Thing::RoadLink(l) => (l.region, Kind::Road),
                Thing::Bridge(_) | Thing::Gatherer(..) | Thing::Shipyard(..) | Thing::Barracks(..) | Thing::Fort(..) => continue,
            };
            if self.region_owner(region) == Some(country) {
                broken.things.push(*thing);
                broken.cost += kind.mend_cost();
                match kind {
                    Kind::Path => broken.paths += 1,
                    Kind::Road => broken.roads += 1,
                }
            }
        }
        broken
    }

    /// Why `country` can't mend all its broken paths and roads, or `None` if it can: there have to be some, and it has to have
    /// the coin for all of them.
    pub fn repair_ways_problem(&self, country: CountryId) -> Option<String> {
        let Some(owner) = self.country(country) else { return Some("There is no such country.".to_owned()) };
        let broken = self.broken_ways(country);
        if broken.things.is_empty() {
            return Some(format!("{} has no broken paths or roads.", owner.name));
        }
        (owner.money < broken.cost).then(|| format!("Not enough coin: mending them costs {} coins, and {} has {}.", format::money(broken.cost), owner.name, format::money(owner.money)))
    }

    /// Mends every broken path and road in the regions of `country`, which pays for them all, and reports it in the newsreel
    /// in one item. An error says why it can't be done, and then none is mended.
    pub fn repair_ways(&mut self, country: CountryId) -> Result<(), String> {
        if let Some(problem) = self.repair_ways_problem(country) {
            return Err(problem);
        }
        let BrokenWays { things, paths, roads, cost } = self.broken_ways(country);
        self.add_money(country, -cost)?;
        for thing in things {
            self.repair(thing);
        }
        self.newsreel.push(News::about(country, Event::WaysRepaired { country, paths, roads, cost: vec![Cost::coins(cost)] }));
        Ok(())
    }

    /// Whether `thing` has failed.
    pub fn is_failed(&self, thing: Thing) -> bool {
        self.failed.contains(&thing)
    }

    /// The failure of the building with this id, if it has broken down.
    pub fn broken_building(&self, id: impl Into<Guid>) -> Option<Thing> {
        let id = id.into();
        self.failed.iter().copied().find(|t| t.building_id() == Some(id))
    }

    /// Whether the building with this id has broken down.
    pub fn is_broken(&self, id: impl Into<Guid>) -> bool {
        self.broken_building(id).is_some()
    }

    /// The country, region and place of the building `thing` is, if it is a building that is there.
    pub fn building_site(&self, thing: Thing) -> Option<(CountryId, Option<u16>, Vec2)> {
        match thing {
            Thing::Gatherer(id, _) => self.gatherer(id).map(|g| (g.country, Some(g.region), vec2(g.x, g.z))),
            Thing::Shipyard(id, _) => self.shipyard(id).map(|s| (s.country, s.region, vec2(s.x, s.z))),
            Thing::Barracks(id, _) => self.find_barracks(id).map(|b| (b.country, b.region, vec2(b.x, b.z))),
            Thing::Fort(id, _) => self.fort(id).map(|f| (f.country, f.region, vec2(f.x, f.z))),
            Thing::Path(_) | Thing::Road(_) | Thing::PathLink(_) | Thing::RoadLink(_) | Thing::Bridge(_) => None,
        }
    }

    /// What mending the building `thing` costs, coins first: three quarters (see [`mend_price`]) of everything it has cost to
    /// make it what it is, which for one that has been upgraded is the building and the upgrades together.
    pub fn mending_cost(&self, thing: Thing) -> Vec<Cost> {
        let with_coins = |coins: i64, materials: &[(Resource, u64)]| {
            let mut cost = vec![Cost::coins(coins)];
            cost.extend(materials.iter().map(|(resource, needed)| Cost { asset: Asset::of(*resource), amount: *needed }));
            cost
        };
        let parts: Vec<Cost> = match thing {
            Thing::Gatherer(_, kind) => with_coins(kind.cost(), kind.materials()),
            Thing::Shipyard(_, ShipyardKind::Small) => with_coins(ShipyardKind::Small.cost(), ShipyardKind::Small.materials()),
            Thing::Shipyard(_, ShipyardKind::Large) => {
                let mut cost = with_coins(ShipyardKind::Small.cost(), ShipyardKind::Small.materials());
                cost.extend(upgrade_full_cost());
                cost
            }
            Thing::Barracks(_, kind) => kind.full_cost(),
            Thing::Fort(_, size) => {
                let sizes = FortSize::ALL.iter().position(|s| *s == size).map_or(0, |at| at + 1);
                FortSize::ALL.iter().take(sizes).flat_map(|s| s.full_cost()).collect()
            }
            Thing::Path(_) | Thing::Road(_) | Thing::PathLink(_) | Thing::RoadLink(_) | Thing::Bridge(_) => Vec::new(),
        };
        // The same thing taken by the building and by an upgrade is one amount.
        let mut cost: Vec<Cost> = Vec::new();
        for part in parts {
            match cost.iter_mut().find(|c| c.asset == part.asset) {
                Some(there) => there.amount += part.amount,
                None => cost.push(part),
            }
        }
        for part in &mut cost {
            part.amount = mend_price(part.amount);
        }
        cost
    }

    /// Why the broken building `thing` can't be mended, or `None` if it can: it has to have broken down, and the country it
    /// belongs to has to have all that mending it takes.
    pub fn mend_problem(&self, thing: Thing) -> Option<String> {
        let Some((country, ..)) = self.building_site(thing) else { return Some("There is no such building.".to_owned()) };
        if !self.is_failed(thing) {
            return Some(format!("The {} has not broken down.", thing.name()));
        }
        let Some(owner) = self.country(country) else { return Some("There is no such country.".to_owned()) };
        let noun = thing.name();
        self.mending_cost(thing).into_iter().find_map(|cost| match Resource::ALL.into_iter().find(|r| Asset::of(*r) == cost.asset) {
            None => (i128::from(owner.money) < i128::from(cost.amount))
                .then(|| format!("Not enough coin: mending the {noun} costs {} coins, and {} has {}.", format::thousands_u64(cost.amount), owner.name, format::money(owner.money))),
            Some(resource) => {
                let name = crate::country::resource_name(resource);
                (owner.stock.get(resource) < cost.amount)
                    .then(|| format!("Not enough {name}: mending the {noun} needs {} {name}, and {} has {}.", format::thousands_u64(cost.amount), owner.name, format::thousands_u64(owner.stock.get(resource))))
            }
        })
    }

    /// Mends the broken building `thing`, which its country pays for, and reports it in the newsreel. An error says why it
    /// can't be done, and then nothing is paid.
    pub fn mend(&mut self, thing: Thing) -> Result<(), String> {
        if let Some(problem) = self.mend_problem(thing) {
            return Err(problem);
        }
        let (country, region, _) = self.building_site(thing).ok_or("There is no such building.")?;
        let cost = self.mending_cost(thing);
        for part in &cost {
            let amount = i64::try_from(part.amount).map_err(|_| "That is too much to pay.".to_owned())?;
            match Resource::ALL.into_iter().find(|r| Asset::of(*r) == part.asset) {
                None => self.add_money(country, -amount)?,
                Some(resource) => self.add_resource(country, resource, -amount)?,
            }
        }
        self.repair(thing);
        let subject = thing.building_id().ok_or("There is no such building.")?;
        self.newsreel.push(News::about(subject, Event::BuildingMended { name: thing.name().to_owned(), country, region, cost }));
        Ok(())
    }

    /// Takes the building with this id out of what has failed, as when it is destroyed.
    pub(crate) fn forget_breakdown(&mut self, id: impl Into<Guid>) {
        let id = id.into();
        self.failed.retain(|t| t.building_id() != Some(id));
    }

    /// Everything there is that could fail, in a steady order: the paths, then the roads, then the bridges, and then the
    /// buildings: gatherers, shipyards, barracks and forts.
    pub fn things(&self) -> Vec<Thing> {
        let mut things: Vec<Thing> = self.paths.iter().map(|s| Thing::Path(*s)).collect();
        things.extend(self.bridge_links.iter().map(|l| Thing::PathLink(*l)));
        things.extend(self.roads.iter().map(|s| Thing::Road(*s)));
        things.extend(self.road_links.iter().map(|l| Thing::RoadLink(*l)));
        things.extend(self.bridges.iter().map(|b| Thing::Bridge(b.id)));
        things.extend(self.gatherers.iter().map(|g| Thing::Gatherer(g.id, g.kind)));
        things.extend(self.shipyards.iter().map(|s| Thing::Shipyard(s.id, s.kind)));
        things.extend(self.barracks.iter().map(|b| Thing::Barracks(b.id, b.kind)));
        things.extend(self.forts.iter().map(|f| Thing::Fort(f.id, f.size)));
        things
    }

    /// Makes `thing` fail, if it hasn't already, which is reported in the newsreel.
    pub fn fail(&mut self, thing: Thing) {
        if !self.failed.contains(&thing) {
            self.failed.push(thing);
            // A building has news of its own, saying whose it is and where.
            if let Some(subject) = thing.building_id() {
                if let Some((country, region, _)) = self.building_site(thing) {
                    self.newsreel.push(News::about(subject, Event::BuildingBrokeDown { name: thing.name().to_owned(), country, region }));
                }
                return;
            }
            let (subject, piece, regions) = self.thing_news(thing);
            self.newsreel.push(News::about(subject, Event::Failed { piece, regions }));
        }
    }

    /// Mends `thing`, if it had failed.
    pub fn repair(&mut self, thing: Thing) {
        self.failed.retain(|t| *t != thing);
    }

    /// Destroys `thing`, which was built: it is gone from the map, and from what has failed. A bridge takes with it the
    /// paths and roads that start at its ends. It costs nothing, and nothing is paid back. It is reported in the
    /// newsreel, as the work of the country being played. An error says why it can't be done.
    pub fn destroy(&mut self, thing: Thing) -> Result<(), String> {
        match thing {
            Thing::Gatherer(id, _) => return self.destroy_gatherer(id),
            Thing::Shipyard(id, _) => return self.destroy_shipyard(id),
            Thing::Barracks(id, _) => return self.destroy_barracks(id),
            Thing::Fort(id, _) => return self.destroy_fort(id),
            Thing::Path(_) | Thing::Road(_) | Thing::PathLink(_) | Thing::RoadLink(_) | Thing::Bridge(_) => {}
        }
        let (subject, piece, regions) = self.thing_news(thing);
        let links_before = self.bridge_links.len() + self.road_links.len();
        fn take<T: PartialEq>(from: &mut Vec<T>, item: &T) -> bool {
            let before = from.len();
            from.retain(|x| x != item);
            from.len() != before
        }
        let there = match thing {
            Thing::Path(segment) => take(&mut self.paths, &segment),
            Thing::Road(segment) => take(&mut self.roads, &segment),
            Thing::PathLink(link) => take(&mut self.bridge_links, &link),
            Thing::RoadLink(link) => take(&mut self.road_links, &link),
            Thing::Bridge(id) => {
                let before = self.bridges.len();
                self.bridges.retain(|b| b.id != id);
                self.bridges.len() != before
            }
            // Seen to above.
            Thing::Gatherer(..) | Thing::Shipyard(..) | Thing::Barracks(..) | Thing::Fort(..) => false,
        };
        if !there {
            return Err(format!("There is no such {} to destroy.", thing.name()));
        }
        self.repair(thing);
        if let Thing::Bridge(id) = thing {
            self.bridge_links.retain(|l| l.bridge != id);
            self.road_links.retain(|l| l.bridge != id);
            self.failed.retain(|t| !matches!(t, Thing::PathLink(l) | Thing::RoadLink(l) if l.bridge == id));
        }
        // A link that is destroyed by itself was one of the links before, and a bridge takes the rest with it.
        let with_it = match thing {
            Thing::Bridge(_) => (links_before - (self.bridge_links.len() + self.road_links.len())) as u32,
            _ => 0,
        };
        let country = self.player_country().map(|c| c.id);
        self.newsreel.push(News::about(subject, Event::Destroyed { piece, country, regions, with_it }));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::{End, Spot};
    use crate::calendar::Date;

    fn day() -> DaySave {
        let mut day = DaySave::new(Date::FIRST, "Assets/map.nworld");
        day.found_country("Aldoria").unwrap();
        let id = day.countries[0].id;
        day.add_money(id, 5_000).unwrap();
        day
    }

    #[test]
    fn a_road_fails_a_tenth_of_a_percent_and_a_bridge_a_twentieth_and_a_path_by_its_own_rate() {
        let segment = PathSegment::to_edge(1, 2);
        assert_eq!(Thing::Path(segment).chance(), PATH_FAILURE);
        assert_eq!(Thing::Road(segment).chance(), 0.001);
        assert_eq!(Thing::Bridge(BridgeId::new()).chance(), 0.0005);
        // A path from a bridge is a path, and a road from a bridge a road.
        let link = BridgeLink { bridge: BridgeId::new(), end: End::First, region: 1, to: None };
        assert_eq!((Thing::PathLink(link).chance(), Thing::RoadLink(link).chance()), (PATH_FAILURE, 0.001));
        assert_eq!((Thing::PathLink(link).name(), Thing::RoadLink(link).name(), Thing::Bridge(link.bridge).name()), ("path", "road", "bridge"));
    }

    #[test]
    fn the_chances_are_2_percent_for_a_path_a_tenth_of_a_percent_for_a_road_and_a_twentieth_for_a_bridge() {
        assert_eq!((PATH_FAILURE, ROAD_FAILURE, BRIDGE_FAILURE), (0.02, 0.001, 0.0005));
    }

    #[test]
    fn a_path_is_the_most_likely_to_fail_and_a_bridge_the_least() {
        assert!(PATH_FAILURE > ROAD_FAILURE && ROAD_FAILURE > BRIDGE_FAILURE && BRIDGE_FAILURE > 0.0 && PATH_FAILURE < 1.0);
    }

    #[test]
    fn a_piece_is_the_thing_of_its_kind() {
        let segment = PathSegment::to_edge(1, 2);
        let link = BridgeLink { bridge: BridgeId::new(), end: End::Second, region: 3, to: Some(4) };
        assert_eq!(Thing::of(Kind::Path, PathPiece::Segment(segment)), Thing::Path(segment));
        assert_eq!(Thing::of(Kind::Road, PathPiece::Segment(segment)), Thing::Road(segment));
        assert_eq!(Thing::of(Kind::Path, PathPiece::Link(link)), Thing::PathLink(link));
        assert_eq!(Thing::of(Kind::Road, PathPiece::Link(link)), Thing::RoadLink(link));
    }

    #[test]
    fn a_thing_fails_once_and_is_mended() {
        let mut day = day();
        let thing = Thing::Path(PathSegment::to_edge(1, 2));
        assert!(!day.is_failed(thing));
        day.fail(thing);
        day.fail(thing);
        assert_eq!(day.failed, [thing], "it can't fail twice");
        assert!(day.is_failed(thing));
        day.repair(thing);
        assert!(day.failed.is_empty());
    }

    #[test]
    fn a_path_or_a_road_destroyed_is_gone_for_nothing_and_so_is_its_failure() {
        let mut day = day();
        let money = day.countries[0].money;
        let segment = PathSegment::to_edge(1, 2);
        day.build_segment(Kind::Path, segment).unwrap();
        day.build_segment(Kind::Road, PathSegment::to_edge(3, 4)).unwrap();
        day.fail(Thing::Path(segment));
        let paid = day.countries[0].money;
        assert_eq!(paid, money - 10 - 100);
        day.destroy(Thing::Path(segment)).unwrap();
        assert!(day.paths.is_empty() && day.failed.is_empty());
        assert_eq!(day.roads.len(), 1, "only what was destroyed");
        day.destroy(Thing::Road(PathSegment::to_edge(3, 4))).unwrap();
        assert!(day.roads.is_empty());
        assert_eq!(day.countries[0].money, paid, "no cost and no refund");
        // It can be built again, as new.
        day.build_segment(Kind::Path, segment).unwrap();
        assert!(!day.is_failed(Thing::Path(segment)));
        // Destroying what isn't there says so and changes nothing.
        let before = day.clone();
        assert!(day.destroy(Thing::Road(segment)).unwrap_err().contains("no such road"));
        assert_eq!(day, before);
    }

    #[test]
    fn a_bridge_destroyed_takes_the_paths_and_roads_from_its_ends_with_it() {
        let mut day = day();
        day.add_money(day.countries[0].id, 5_000).unwrap();
        day.stock_for_bridges();
        day.build_bridge(Spot { x: -30.0, z: 0.0 }, Spot { x: 30.0, z: 0.0 }).unwrap();
        day.stock_for_bridges();
        day.build_bridge(Spot { x: -30.0, z: 50.0 }, Spot { x: 30.0, z: 50.0 }).unwrap();
        let (gone, kept) = (day.bridges[0].id, day.bridges[1].id);
        let on = |bridge, end| BridgeLink { bridge, end, region: 1, to: None };
        day.build_link_of(Kind::Path, on(gone, End::First)).unwrap();
        day.build_link_of(Kind::Road, on(gone, End::Second)).unwrap();
        day.build_link_of(Kind::Path, on(kept, End::First)).unwrap();
        day.fail(Thing::Bridge(gone));
        day.fail(Thing::PathLink(on(gone, End::First)));
        day.fail(Thing::PathLink(on(kept, End::First)));
        day.destroy(Thing::Bridge(gone)).unwrap();
        assert_eq!(day.bridges.iter().map(|b| b.id).collect::<Vec<_>>(), [kept]);
        assert_eq!(day.bridge_links, [on(kept, End::First)]);
        assert!(day.road_links.is_empty());
        assert_eq!(day.failed, [Thing::PathLink(on(kept, End::First))], "the other bridge's path is still ruined");
        // A path from a bridge can be destroyed on its own.
        day.destroy(Thing::PathLink(on(kept, End::First))).unwrap();
        assert!(day.bridge_links.is_empty() && day.failed.is_empty() && day.bridges.len() == 1);
    }

    #[test]
    fn everything_that_can_fail_is_listed_in_order() {
        let mut day = day();
        day.stock_for_bridges();
        day.build_bridge(Spot { x: -30.0, z: 0.0 }, Spot { x: 30.0, z: 0.0 }).unwrap();
        let bridge = day.bridges[0].id;
        let link = BridgeLink { bridge, end: End::First, region: 1, to: None };
        day.build_link_of(Kind::Path, link).unwrap();
        day.build_segment(Kind::Road, PathSegment::to_edge(1, 2)).unwrap();
        day.build_segment(Kind::Path, PathSegment::to_edge(2, 1)).unwrap();
        assert_eq!(
            day.things(),
            [Thing::Path(PathSegment::to_edge(2, 1)), Thing::PathLink(link), Thing::Road(PathSegment::to_edge(1, 2)), Thing::Bridge(bridge)]
        );
    }

    #[test]
    fn what_has_failed_is_saved_and_carries_forward() {
        let mut day = day();
        let thing = Thing::Road(PathSegment::to_edge(1, 2));
        day.fail(thing);
        let json = serde_json::to_value(&day).unwrap();
        assert_eq!(json["failed"][0], serde_json::json!({ "road": { "region": 1, "neighbor": 2 } }));
        assert_eq!(serde_json::from_value::<DaySave>(json).unwrap(), day);
        assert_eq!(day.following(Date { year: 1, month: 1, day: 2 }).failed, [thing]);
    }

    #[test]
    fn a_failed_bridge_is_saved_by_its_id() {
        let mut day = day();
        let id = BridgeId::new();
        day.fail(Thing::Bridge(id));
        let json = serde_json::to_value(&day).unwrap();
        assert_eq!(json["failed"][0], serde_json::json!({ "bridge": id.to_string() }));
        assert_eq!(serde_json::from_value::<DaySave>(json).unwrap(), day);
    }

    #[test]
    fn mending_all_takes_the_broken_paths_and_roads_in_the_countrys_regions_and_charges_for_each() {
        use crate::bridge::{BridgeLink, End};
        let mut day = DaySave::new(crate::calendar::Date::FIRST, "Assets/map.nworld");
        day.found_bare_country("Aldoria").unwrap();
        day.found_bare_country("Brevon").unwrap();
        let (aldoria, brevon) = (day.countries[0].id, day.countries[1].id);
        day.claim_region(1).unwrap();
        day.set_region_owner(3, Some(brevon)).unwrap();
        day.add_money(aldoria, 1_000).unwrap();

        // In region 1, which is Aldoria's: two paths, a road, and a path from the end of a bridge. In region 2, nobody's, and
        // region 3, Brevon's, a path each. A bridge that has failed as well.
        for segment in [PathSegment::to_edge(1, 2), PathSegment::to_edge(1, 4), PathSegment::to_edge(2, 1), PathSegment::to_edge(3, 1)] {
            day.build_segment(Kind::Path, segment).unwrap();
        }
        day.build_segment(Kind::Road, PathSegment::to_edge(1, 5)).unwrap();
        let link = BridgeLink { bridge: BridgeId::new(), end: End::First, region: 1, to: None };
        day.bridge_links.push(link);
        assert!(day.repair_ways(aldoria).unwrap_err().contains("no broken paths or roads"));
        for thing in day.things() {
            day.fail(thing);
        }
        day.fail(Thing::Bridge(BridgeId::new()));

        let broken = day.broken_ways(aldoria);
        assert_eq!((broken.paths, broken.roads, broken.cost), (3, 1, 3 * 8 + 75));
        assert_eq!(broken.words(), "3 paths and 1 road");
        assert_eq!(day.broken_ways(brevon).words(), "1 path");

        // A coin short, none is mended.
        let money = day.country(aldoria).unwrap().money;
        day.add_money(aldoria, 98 - money).unwrap();
        let before = day.clone();
        let err = day.repair_ways(aldoria).unwrap_err();
        assert!(err.contains("costs 99 coins") && err.contains("has 98"), "{err}");
        assert_eq!(day, before);

        day.add_money(aldoria, 1).unwrap();
        day.newsreel.clear();
        day.repair_ways(aldoria).unwrap();
        assert_eq!(day.country(aldoria).unwrap().money, 0);
        assert!(day.broken_ways(aldoria).things.is_empty());
        assert_eq!(day.failed.len(), 3, "those elsewhere and the bridge are still broken");
        assert_eq!(day.newsreel.iter().map(|n| n.headline(&day)).collect::<Vec<_>>(), ["Aldoria repairs 3 paths and 1 road for 99 coins"]);
    }

    #[test]
    fn woodcutters_break_down_as_often_as_roads_and_other_gatherers_as_often_as_bridges_and_are_mended_for_their_cost() {
        use nworld_map::world::Resource;
        assert_eq!([GathererKind::Woodcutter, GathererKind::Stonecutter].map(GathererKind::failure_chance), [ROAD_FAILURE; 2]);
        for kind in [GathererKind::Sawmill, GathererKind::Quarry, GathererKind::IronMine, GathererKind::CopperMine, GathererKind::SulphurPit, GathererKind::OilWell] {
            assert_eq!(kind.failure_chance(), BRIDGE_FAILURE, "{kind:?}");
        }

        let mut day = DaySave::new(crate::calendar::Date::FIRST, "Assets/map.nworld");
        day.found_bare_country("Aldoria").unwrap();
        let aldoria = day.countries[0].id;
        day.add_money(aldoria, 11_000).unwrap();
        day.add_resource(aldoria, Resource::Forest, 1_000).unwrap();
        day.add_resource(aldoria, Resource::Stone, 1_000).unwrap();
        day.claim_region(1).unwrap();
        day.claim_region(2).unwrap();
        day.build_gatherer(GathererKind::Woodcutter, 0.0, 0.0, 1).unwrap();
        day.build_gatherer(GathererKind::Quarry, 50.0, 0.0, 2).unwrap();
        let (cutter, quarry) = (day.gatherers[0].id, day.gatherers[1].id);
        let (a, b) = (Thing::Gatherer(cutter, GathererKind::Woodcutter), Thing::Gatherer(quarry, GathererKind::Quarry));
        assert_eq!(day.things(), [a, b]);
        assert_eq!((a.name(), a.chance(), b.name(), b.chance()), ("woodcutter", ROAD_FAILURE, "quarry", BRIDGE_FAILURE));
        assert!(day.mend(a).unwrap_err().contains("has not broken down"));

        day.newsreel.clear();
        day.fail(a);
        day.fail(b);
        assert!(day.is_broken(cutter) && day.is_broken(quarry));
        assert!(day.newsreel[0].headline(&day).starts_with("Aldoria's woodcutter in") && day.newsreel[0].headline(&day).ends_with("breaks down"));
        assert_eq!(day.broken_ways(aldoria).things, [], "the button for paths and roads leaves them");
        let saved: DaySave = serde_json::from_str(&serde_json::to_string(&day).unwrap()).unwrap();
        assert!(saved.is_broken(quarry), "it is saved");

        // The woodcutter takes 750 coins to mend. The quarry takes more coin than is left, and says so.
        let money = day.country(aldoria).unwrap().money;
        day.add_money(aldoria, 750 - money).unwrap();
        assert!(day.mend(b).unwrap_err().contains("costs 7,500 coins"));
        day.mend(a).unwrap();
        assert!(!day.is_broken(cutter));
        assert_eq!(day.country(aldoria).unwrap().money, 0);
        assert!(day.newsreel.last().unwrap().headline(&day).ends_with("is mended for 750 coins"), "{}", day.newsreel.last().unwrap().headline(&day));

        // With the coin, it needs the wood and stone as well.
        day.add_money(aldoria, 7_500).unwrap();
        let wood = day.country(aldoria).unwrap().stock.wood;
        day.add_resource(aldoria, Resource::Forest, -(wood as i64)).unwrap();
        assert!(day.mend(b).unwrap_err().contains("Not enough wood"));
        day.add_resource(aldoria, Resource::Forest, 1_000).unwrap();
        day.add_resource(aldoria, Resource::Stone, 1_000).unwrap();
        day.mend(b).unwrap();
        assert_eq!(day.country(aldoria).unwrap().money, 0);
        assert!(day.failed.is_empty());

        // A broken one that is destroyed is no longer listed.
        day.fail(a);
        day.destroy_gatherer(cutter).unwrap();
        assert!(day.failed.is_empty());
    }

    #[test]
    fn shipyards_barracks_and_forts_break_down_do_nothing_till_mended_and_are_mended_for_three_quarters_of_all_they_cost() {
        let mut day = DaySave::new(crate::calendar::Date::FIRST, "Assets/map.nworld");
        day.found_bare_country("Aldoria").unwrap();
        let aldoria = day.countries[0].id;
        day.add_money(aldoria, 200_000).unwrap();
        for resource in Resource::ALL {
            day.add_resource(aldoria, resource, 20_000).unwrap();
        }
        day.claim_region(1).unwrap();
        day.build_shipyard_claiming(ShipyardKind::Small, 0.0, 0.0, Some(1)).unwrap();
        day.build_barracks(BarracksKind::ArcheryRange, 100.0, 0.0, Some(1)).unwrap();
        day.build_fort(200.0, 0.0, Some(1)).unwrap();
        let (yard, range, fort) = (day.shipyards[0].id, day.barracks[0].id, day.forts[0].id);

        // The smallest of what comes in sizes as often as a road, and the rest as often as a bridge.
        assert_eq!(
            day.things().iter().map(|t| t.chance()).collect::<Vec<_>>(),
            [ROAD_FAILURE, BRIDGE_FAILURE, ROAD_FAILURE]
        );
        assert_eq!(Thing::Shipyard(yard, ShipyardKind::Large).chance(), BRIDGE_FAILURE);
        assert_eq!([FortSize::Medium, FortSize::Large].map(|s| Thing::Fort(fort, s).chance()), [BRIDGE_FAILURE; 2]);

        // Mending an upgraded one takes the building and the upgrades together.
        let amounts = |thing: Thing| day.mending_cost(thing).iter().map(|c| c.amount).collect::<Vec<_>>();
        assert_eq!(amounts(Thing::Shipyard(yard, ShipyardKind::Large)), [15_000, 1_500, 1_500, 750], "coins, stone, wood and iron");
        assert_eq!(amounts(Thing::Fort(fort, FortSize::Large)), [12_750, 2_475, 1_125], "coins, stone and wood");
        assert_eq!(amounts(Thing::Fort(fort, FortSize::Small)), [1_500, 225, 150]);

        for thing in day.things() {
            day.fail(thing);
        }
        assert!(day.is_broken(yard) && day.is_broken(range) && day.is_broken(fort));
        assert_eq!(day.newsreel.last().unwrap().headline(&day), format!("Aldoria's small fort in {} breaks down", day.region_label(1)));

        // None of them does its work while it is broken.
        assert!(day.ship_problem(yard, crate::ship::ShipKind::Small).unwrap().contains("broken down"));
        assert!(day.upgrade_problem(yard).unwrap().contains("broken down"));
        assert!(day.fort_upgrade_problem(fort).unwrap().contains("broken down"));
        assert!(day.train_problem(range, crate::ids::MilitiaId::new(), Some(1)).unwrap().contains("broken down"));
        day.found_person("Mara Voss", "President", "Head of State").unwrap();
        assert!(day.enter_fort_problem(fort, day.people[0].id, Some(1)).unwrap().contains("broken down"));

        // Mended, it is paid for and works again.
        let (money, stock) = (day.countries[0].money, day.countries[0].stock);
        let thing = day.broken_building(fort).unwrap();
        day.mend(thing).unwrap();
        assert!(!day.is_broken(fort));
        assert_eq!(day.countries[0].money, money - 1_500);
        assert_eq!((day.countries[0].stock.stone, day.countries[0].stock.wood), (stock.stone - 225, stock.wood - 150));
        assert!(day.newsreel.last().unwrap().headline(&day).ends_with("is mended for 1,500 coins, 225 stone and 150 wood"), "{}", day.newsreel.last().unwrap().headline(&day));
        assert_eq!(day.fort_upgrade_problem(fort), None);

        // Destroyed, a broken one is no longer listed.
        day.destroy_shipyard(yard).unwrap();
        day.destroy_barracks(range).unwrap();
        assert!(day.failed.is_empty());
    }

    #[test]
    fn mending_is_three_quarters_rounded_up_and_a_country_that_can_only_afford_to_mend_can_still_mend() {
        assert_eq!([0, 1, 10, 100, 500, 1_000].map(mend_price), [0, 1, 8, 75, 375, 750]);
        let mut day = DaySave::new(crate::calendar::Date::FIRST, "Assets/map.nworld");
        day.found_bare_country("Aldoria").unwrap();
        let aldoria = day.countries[0].id;
        day.add_money(aldoria, 18).unwrap();
        let segment = PathSegment::to_edge(1, 2);
        day.build_segment(Kind::Path, segment).unwrap();
        assert!(day.problem(Kind::Path).is_some(), "8 coins won't build another");
        day.fail(Thing::Path(segment));
        assert_eq!(day.problem(Kind::Path), None, "but the tool can be used to mend");
        assert!(day.build_segment(Kind::Path, PathSegment::to_edge(2, 3)).unwrap_err().contains("costs 10 coins"));
        day.build_segment(Kind::Path, segment).unwrap();
        assert_eq!(day.countries[0].money, 0);
        day.fail(Thing::Path(segment));
        assert!(day.problem(Kind::Path).is_some());
        assert!(day.build_segment(Kind::Path, segment).unwrap_err().contains("mending a path segment costs 8 coins"));
    }
}
