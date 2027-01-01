//! The cannons of warships. An ironworks makes them, and the player gives them to the ships. Each
//! kind of ship has room for so many light, medium and heavy ones, and transports have none.
//!
//! They come from what the country has, and go back there. The ship has to be near one of the
//! player's shipyards for that, with a way from there to a city. It takes no moves. A fleet gets
//! cannons like a single ship: the first ship that has room for one gets it. `arming_part.rs` is
//! for how the player does that.
//!
//! Transports can carry cannons without using them (`cargo.rs`). Far from any shipyard, warships
//! close to them get theirs from there.

use std::mem;

use bevy::math::Vec2;
use serde::{Deserialize, Serialize};

use crate::{
    ammunition::SHIP_ROUNDS,
    cargo::REACH,
    day::{BuildingKind, Country, Day},
    ids::ShipId,
    news::{Event, News},
    ships::{Ship, ShipKind},
    stock::Stock,
    supply,
    units::Unit,
};

/// How far a ship can be from a shipyard, in map pixels. New ones are never farther away.
const NEAR: f32 = 16.0;

/// How large a cannon is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gun {
    Light,
    Medium,
    Heavy,
}

impl Gun {
    pub const ALL: [Self; 3] = [Self::Light, Self::Medium, Self::Heavy];

    pub fn name(self) -> &'static str {
        match self {
            Self::Light => "Light cannons",
            Self::Medium => "Medium cannons",
            Self::Heavy => "Heavy cannons",
        }
    }

    /// How many places it takes on a transport. A person takes one.
    pub fn space(self) -> u32 {
        match self {
            Self::Light => 5,
            Self::Medium => 10,
            Self::Heavy => 20,
        }
    }

    /// How much gunpowder and how many balls a shot takes.
    pub fn shot(self) -> Stock {
        let (gunpowder, cannon_balls) = match self {
            Self::Light => (5, 1),
            Self::Medium => (10, 1),
            Self::Heavy => (20, 2),
        };
        Stock {
            gunpowder,
            cannon_balls,
            ..Stock::NOTHING
        }
    }

    /// What a single one is called.
    pub fn one(self) -> &'static str {
        match self {
            Self::Light => "A light cannon",
            Self::Medium => "A medium cannon",
            Self::Heavy => "A heavy cannon",
        }
    }
}

/// So many cannons of each size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cannons {
    pub light: u32,
    pub medium: u32,
    pub heavy: u32,
}

impl Cannons {
    pub const fn new(light: u32, medium: u32, heavy: u32) -> Self {
        Self {
            light,
            medium,
            heavy,
        }
    }

    /// So many of a single size.
    pub fn only(gun: Gun, count: u32) -> Self {
        let mut all = Self::default();
        *all.of_mut(gun) = count;
        all
    }

    pub fn is_empty(&self) -> bool {
        self.count() == 0
    }

    pub fn count(&self) -> u32 {
        self.light + self.medium + self.heavy
    }

    pub fn of(&self, gun: Gun) -> u32 {
        match gun {
            Gun::Light => self.light,
            Gun::Medium => self.medium,
            Gun::Heavy => self.heavy,
        }
    }

    fn of_mut(&mut self, gun: Gun) -> &mut u32 {
        match gun {
            Gun::Light => &mut self.light,
            Gun::Medium => &mut self.medium,
            Gun::Heavy => &mut self.heavy,
        }
    }

    pub fn plus(self, other: Self) -> Self {
        Self {
            light: self.light + other.light,
            medium: self.medium + other.medium,
            heavy: self.heavy + other.heavy,
        }
    }

    /// What it takes for each of them to shoot once.
    pub fn round(&self) -> Stock {
        let each = Gun::ALL.map(|gun| gun.shot().times(self.of(gun)));
        each.iter().fold(Stock::NOTHING, |all, it| all.plus(it))
    }

    /// For example "16 light cannons, 1 medium cannon".
    pub fn in_words(&self) -> String {
        let stock = Stock {
            light_cannons: self.light.into(),
            cannons: self.medium.into(),
            heavy_cannons: self.heavy.into(),
            ..Stock::NOTHING
        };
        stock.in_words()
    }
}

impl ShipKind {
    pub fn is_warship(self) -> bool {
        !self.most_cannons().is_empty()
    }

    /// How many cannons it can use.
    pub fn most_cannons(self) -> Cannons {
        match self {
            Self::Frigate => Cannons::new(16, 8, 0),
            Self::MediumWarship => Cannons::new(20, 20, 8),
            Self::LargeWarship => Cannons::new(30, 40, 20),
            Self::SmallTransport | Self::MediumTransport | Self::LargeTransport => {
                Cannons::default()
            }
        }
    }
}

/// Whether a ship is the unit, or is in it.
pub fn is_in(ship: &Ship, unit: Unit) -> bool {
    match unit {
        Unit::Ship(id) => ship.id == id,
        Unit::Army(id) => ship.army == Some(id),
        Unit::Person(_) | Unit::Troop(_) => false,
    }
}

/// Where cannons for a ship come from, and where they go if it doesn't need them anymore.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Depot {
    /// What the country has.
    Stock,
    /// The holds of the transports close by.
    Transports,
}

impl Day {
    /// The cannons that a ship or a fleet can use, and how many it has room for. What transports
    /// carry isn't part of that.
    pub fn cannons_of(&self, unit: Unit) -> (Cannons, Cannons) {
        let ships = self.ships.iter().filter(|it| is_in(it, unit));
        let ships = ships.filter(|it| it.kind.is_warship());
        ships.fold(Default::default(), |(cannons, most): (Cannons, _), it| {
            let room: Cannons = it.kind.most_cannons();
            (cannons.plus(it.cannons), room.plus(most))
        })
    }

    /// The cannons that the transports carry, and how many of each size that could be if there were
    /// no more of the others than now.
    pub fn freight_of(&self, unit: Unit) -> (Cannons, Cannons) {
        let ships = self.ships.iter().filter(|it| is_in(it, unit));
        let ships = ships.filter(|it| it.kind.hold() > 0);
        ships.fold(Default::default(), |(cannons, most): (Cannons, _), it| {
            let mut room = it.cannons;
            for gun in Gun::ALL {
                *room.of_mut(gun) += self.hold_left(it) / gun.space();
            }
            (cannons.plus(it.cannons), room.plus(most))
        })
    }

    /// Says why a ship or a fleet can't get anything from what the country has, if that is so.
    pub fn check_port(&self, unit: Unit) -> Result<(), String> {
        self.check_yards(unit, |owner, region| supply::check_way(self, owner, region))
    }

    /// The same for ammunition, which not every city has.
    pub fn check_powder(&self, unit: Unit) -> Result<(), String> {
        self.check_yards(unit, |owner, region| {
            supply::check_delivery(self, owner, region)
        })
    }

    /// Finds a shipyard close by that things can get to. `check` says whether they get to a region.
    fn check_yards(
        &self,
        unit: Unit,
        check: impl Fn(&Country, u16) -> Result<(), String>,
    ) -> Result<(), String> {
        let info = self.unit(unit).ok_or("There is no such ship.")?;
        self.check_leads(&info)?;
        self.find_yard(unit, check)
    }

    /// The same for the ships of any country.
    pub fn find_yard(
        &self,
        unit: Unit,
        check: impl Fn(&Country, u16) -> Result<(), String>,
    ) -> Result<(), String> {
        let info = self.unit(unit).ok_or("There is no such ship.")?;
        let name = info.name;
        let far = || format!("{name} has to be near one of your shipyards for that.");
        let ship = self.ships.iter().find(|it| is_in(it, unit));
        let place: Vec2 = ship.ok_or_else(far)?.place.into();
        let owner = self
            .country_by(info.country)
            .ok_or("It belongs to nobody.")?;
        let yards = self.buildings.iter().filter(|it| {
            it.kind == BuildingKind::Shipyard
                && it.place().distance(place) <= NEAR
                && self.owner_of(it.region).is_some_and(|it| it.id == owner.id)
        });
        let mut trouble = far();
        for yard in yards {
            if yard.wear().is_out() {
                trouble = "The shipyard is worn out.".into();
                continue;
            }
            match check(owner, yard.region) {
                Ok(()) => return Ok(()),
                Err(why) => trouble = format!("Nothing can get to the shipyard. {why}"),
            }
        }
        Err(trouble)
    }

    /// The transports that a ship or a fleet can get cannons from.
    fn transports_near(&self, unit: Unit) -> Vec<ShipId> {
        let Some(ship) = self.ships.iter().find(|it| is_in(it, unit)) else {
            return Vec::new();
        };
        let place = Vec2::from(ship.place);
        let ships = self.ships.iter().filter(|it| {
            it.kind.hold() > 0
                && it.country == ship.country
                && Vec2::from(it.place).distance(place) <= REACH
                && !self.is_in_battle(Unit::Ship(it.id))
        });
        ships.map(|it| it.id).collect()
    }

    /// Says where a ship or a fleet gets its cannons from, or why the player can't change them where
    /// it is.
    pub fn check_arming(&self, unit: Unit) -> Result<Depot, String> {
        let info = self.unit(unit).ok_or("There is no such ship.")?;
        self.check_leads(&info)?;
        if self.cannons_of(unit).1.is_empty() {
            return Err(format!("{} has no room for cannons.", info.name));
        }
        match self.check_port(unit) {
            Ok(()) => Ok(Depot::Stock),
            Err(_) if !self.transports_near(unit).is_empty() => Ok(Depot::Transports),
            Err(why) => Err(why),
        }
    }

    /// How many cannons of a size there are for a ship or a fleet.
    pub fn cannons_in(&self, depot: Depot, unit: Unit, gun: Gun) -> u64 {
        match depot {
            Depot::Stock => {
                let country = self.unit(unit).and_then(|it| self.country_by(it.country));
                country.map_or(0, |it| it.stock.cannons_of(gun))
            }
            Depot::Transports => {
                let near = self.transports_near(unit);
                let ships = self.ships.iter().filter(|it| near.contains(&it.id));
                ships.map(|it| u64::from(it.cannons.of(gun))).sum()
            }
        }
    }

    /// Changes how many cannons of a size a ship or a fleet has. If there aren't enough, it gets
    /// those that there are.
    pub fn arm(&mut self, unit: Unit, gun: Gun, count: u32) -> Result<(), String> {
        let depot = self.check_arming(unit)?;
        let ships = self.ships.iter().filter(|it| is_in(it, unit));
        let ships = ships.filter(|it| it.kind.is_warship());
        let ships = ships.map(|it| (it.id, it.kind.most_cannons().of(gun)));
        self.shift(unit, gun, count, depot, ships.collect())?;
        let cannons = self.cannons_of(unit).0;
        self.tell(unit, |name| Event::ShipArmed { name, cannons });
        Ok(())
    }

    /// The same for the cannons that transports carry. Those always come from the country.
    pub fn load_cannons(&mut self, unit: Unit, gun: Gun, count: u32) -> Result<(), String> {
        self.check_port(unit)?;
        let ships = self.holds(gun, |it| is_in(it, unit));
        self.shift(unit, gun, count, Depot::Stock, ships)?;
        let cannons = self.freight_of(unit).0;
        self.tell(unit, |name| Event::CannonsLoaded { name, cannons });
        Ok(())
    }

    /// Transports, with how many cannons of a size each of them can carry.
    fn holds(&self, gun: Gun, is_meant: impl Fn(&Ship) -> bool) -> Vec<(ShipId, u32)> {
        let ships = self.ships.iter();
        let ships = ships.filter(|it| it.kind.hold() > 0 && is_meant(it));
        ships
            .map(|it| {
                let room = self.hold_left(it) / gun.space();
                (it.id, it.cannons.of(gun) + room)
            })
            .collect()
    }

    /// Changes how many cannons all of these `ships` have together. For each of them, it says how
    /// many it has room for.
    fn shift(
        &mut self,
        unit: Unit,
        gun: Gun,
        count: u32,
        depot: Depot,
        ships: Vec<(ShipId, u32)>,
    ) -> Result<(), String> {
        let info = self.unit(unit).ok_or("There is no such ship.")?;
        let (name, owner) = (info.name.to_owned(), info.country);
        let what = gun.name().to_lowercase();
        let most: u32 = ships.iter().map(|it| it.1).sum();
        if count > most {
            return Err(match most {
                0 => format!("{name} has no room for {what}."),
                most => format!("{name} only has room for {most} {what}."),
            });
        }
        let mine = self
            .ships
            .iter()
            .filter(|it| ships.iter().any(|ship| ship.0 == it.id));
        let has: u32 = mine.map(|it| it.cannons.of(gun)).sum();
        let there = self.cannons_in(depot, unit, gun);
        if count > has && there == 0 {
            return Err(match depot {
                Depot::Stock => format!("There are no {what} left. An ironworks makes them."),
                Depot::Transports => format!("There are no {what} on the transports close by."),
            });
        }
        let more = u64::from(count.saturating_sub(has)).min(there) as u32;
        let less = has.saturating_sub(count);
        match depot {
            Depot::Stock => {
                let country = self.countries.iter_mut().find(|it| it.id == owner);
                let country = country.ok_or("It belongs to nobody.")?;
                let stock = country.stock.cannons_mut(gun);
                *stock = *stock + u64::from(less) - u64::from(more);
            }
            Depot::Transports => {
                let near = self.transports_near(unit);
                let holds = self.holds(gun, |it| near.contains(&it.id));
                let room: u32 = holds.iter().map(|it| it.1).sum();
                if u64::from(room) < there + u64::from(less) {
                    return Err("There is no room for them on the transports close by.".into());
                }
                self.put(gun, less, &holds);
                self.take(gun, more, &holds);
            }
        }
        let powder = |ship: &Ship| ship.cannons.round().gunpowder;
        let before: Vec<_> = self.ships.iter().map(powder).collect();
        self.put(gun, more, &ships);
        self.take(gun, less, &ships);
        // What is on board is for all of the cannons, so there are fewer rounds if there are more
        // of those.
        for (ship, before) in self.ships.iter_mut().zip(before) {
            let after = powder(ship);
            if after != before {
                let rounds = u64::from(ship.rounds) * before / after.max(1);
                let most = if after == 0 { 0 } else { SHIP_ROUNDS };
                ship.rounds = rounds.min(most.into()) as u32;
            }
        }
        Ok(())
    }

    /// The first ships that have room get these cannons.
    fn put(&mut self, gun: Gun, mut count: u32, ships: &[(ShipId, u32)]) {
        for (id, most) in ships {
            for ship in self.ships.iter_mut().filter(|it| it.id == *id) {
                let cannons = ship.cannons.of_mut(gun);
                let added = count.min(most.saturating_sub(*cannons));
                *cannons += added;
                count -= added;
            }
        }
    }

    /// The last ones lose theirs first.
    fn take(&mut self, gun: Gun, mut count: u32, ships: &[(ShipId, u32)]) {
        for (id, _) in ships.iter().rev() {
            for ship in self.ships.iter_mut().filter(|it| it.id == *id) {
                let cannons = ship.cannons.of_mut(gun);
                let removed = count.min(*cannons);
                *cannons -= removed;
                count -= removed;
            }
        }
    }

    /// Adds something about a ship to the newsreel. That only says what it has in the end, so it
    /// takes the place of what it has said before.
    fn tell(&mut self, unit: Unit, event: impl Fn(String) -> Event) {
        let Some(info) = self.unit(unit) else {
            return;
        };
        let news = News::new(Some(info.country), event(info.name.to_owned())).about(unit);
        self.replace_news(news);
    }

    /// Adds something to the newsreel that takes the place of what it has said about the same
    /// before.
    pub fn replace_news(&mut self, news: News) {
        let kind = mem::discriminant(&news.event);
        let is_same =
            |it: &News| it.subject == news.subject && mem::discriminant(&it.event) == kind;
        self.newsreel.retain(|it| !is_same(it));
        self.newsreel.push(news);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{
        armies::Army,
        coast::tests::{add_ship, at_sea},
        ids::ArmyId,
    };

    /// The player's country has a shipyard on the coast, and a ship in front of it.
    pub fn harbor() -> (Day, Unit) {
        let mut day = at_sea();
        let owner = day.cities[0].country;
        day.player = Some(owner);
        let region = day.cities[0].region.unwrap();
        day.build(BuildingKind::Shipyard, Vec2::new(98.0, 70.0), 0.0, region)
            .unwrap();
        let ship = add_ship(&mut day, Vec2::new(106.0, 70.0));
        (day, ship)
    }

    #[test]
    fn frigates_have_no_heavy_cannons_and_transports_have_none() {
        for kind in ShipKind::ALL {
            let most = kind.most_cannons();
            let is_warship = matches!(kind, ShipKind::MediumWarship | ShipKind::LargeWarship);
            assert_eq!(most.heavy > 0, is_warship);
            assert_eq!(most.is_empty(), kind.name().contains("transport"));
        }
        let most = ShipKind::Frigate.most_cannons().in_words();
        assert_eq!(most, "16 light cannons, 8 medium cannons");
    }

    #[test]
    fn cannons_go_from_the_country_to_a_ship_and_back() {
        let (mut day, ship) = harbor();
        let before = day.country().unwrap().stock;
        let moves = day.unit(ship).unwrap().moves;
        day.arm(ship, Gun::Heavy, 8).unwrap();
        day.arm(ship, Gun::Light, 5).unwrap();
        assert_eq!(day.cannons_of(ship).0, Cannons::new(5, 0, 8));
        let stock = day.country().unwrap().stock;
        assert_eq!(stock.heavy_cannons, before.heavy_cannons - 8);
        assert_eq!(stock.light_cannons, before.light_cannons - 5);
        assert_eq!(day.unit(ship).unwrap().moves, moves);
        let armed = |day: &Day| {
            let all = day.newsreel.iter();
            all.filter(|it| matches!(it.event, Event::ShipArmed { .. }))
                .map(|it| it.headline(day))
                .collect::<Vec<_>>()
        };
        // There is only one of them, even after two changes.
        let expected = "Aldoria arms Aurora with 5 light cannons, 8 heavy cannons";
        assert_eq!(armed(&day), [expected]);

        let error = day.arm(ship, Gun::Heavy, 9).unwrap_err();
        assert_eq!(error, "Aurora only has room for 8 heavy cannons.");
        day.arm(ship, Gun::Heavy, 0).unwrap();
        day.arm(ship, Gun::Light, 0).unwrap();
        assert_eq!(day.country().unwrap().stock, before);
        assert_eq!(armed(&day), ["Aldoria takes all cannons off Aurora"]);
        let json = serde_json::to_value(day.ships.last().unwrap()).unwrap();
        assert!(json.get("cannons").is_none());

        // It gets what there is.
        *day.countries[0].stock.cannons_mut(Gun::Medium) = 3;
        day.player = Some(day.countries[0].id);
        day.arm(ship, Gun::Medium, 20).unwrap();
        assert_eq!(day.cannons_of(ship).0.medium, 3);
        let error = day.arm(ship, Gun::Medium, 20).unwrap_err();
        assert!(error.starts_with("There are no medium cannons left."));
    }

    #[test]
    fn a_fleet_gets_cannons_for_all_of_its_ships() {
        let (mut day, first) = harbor();
        let second = add_ship(&mut day, Vec2::new(106.0, 70.0));
        day.ships.last_mut().unwrap().kind = ShipKind::Frigate;
        let fleet = ArmyId::new();
        day.armies.push(Army {
            id: fleet,
            name: "1st Fleet".into(),
            country: day.player.unwrap(),
            place: Vec2::new(106.0, 70.0).into(),
            cut_off: false,
            at_sea: true,
            ship: None,
        });
        for ship in day.ships.iter_mut().rev().take(2) {
            ship.army = Some(fleet);
        }
        let unit = Unit::Army(fleet);
        assert_eq!(day.cannons_of(unit).1, Cannons::new(36, 28, 8));
        day.arm(unit, Gun::Medium, 24).unwrap();
        assert_eq!(day.cannons_of(first).0.medium, 20);
        assert_eq!(day.cannons_of(second).0.medium, 4);
        day.arm(unit, Gun::Medium, 18).unwrap();
        assert_eq!(day.cannons_of(first).0.medium, 18);
        assert_eq!(day.cannons_of(second).0.medium, 0);
        // The frigate has no room for these.
        day.arm(unit, Gun::Heavy, 8).unwrap();
        assert_eq!(day.cannons_of(second).0.heavy, 0);
    }

    #[test]
    fn says_why_a_ship_cannot_get_cannons() {
        let (day, ship) = harbor();
        assert_eq!(day.check_arming(ship), Ok(Depot::Stock));
        let why = |change: fn(&mut Day)| {
            let mut day = day.clone();
            change(&mut day);
            day.check_arming(ship).unwrap_err()
        };
        let far = "Aurora has to be near one of your shipyards for that.";
        assert_eq!(
            why(|day| day.ships.last_mut().unwrap().place = Vec2::new(120.0, 70.0).into()),
            far
        );
        assert_eq!(why(|day| day.buildings.clear()), far);
        assert_eq!(
            why(|day| day.ships.last_mut().unwrap().kind = ShipKind::LargeTransport),
            "Aurora has no room for cannons."
        );
        assert_eq!(
            why(|day| day.buildings[0].worn = u32::MAX as _),
            "The shipyard is worn out."
        );
        assert!(why(|day| day.player = Some(day.countries[1].id)).starts_with("Only Aldoria"));
    }
}
