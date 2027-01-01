//! What transports carry. Troops and individuals can get on one from the land close by, and so can
//! a whole army. They aren't on the map then, and go wherever the ship goes, until the player lets
//! them land again. That can be on any shore.
//!
//! Both take all of the moves that they have left on that day, so nobody gets on a ship and off
//! again on the same day and still goes somewhere. The ship itself loses none of its moves.
//!
//! There are so many places on a transport. Each person takes one, a rider two because of the
//! horse, and a cannon some more. That also goes for the cannons of the artillery. Other cannons
//! come from a shipyard, and are for warships far away from one (`arming.rs`).
//!
//! `cargo_part.rs` and `dragging.rs` are for how the player does all that.

use bevy::math::Vec2;

use crate::{
    arming::{Gun, is_in},
    day::Day,
    dialogs::grouped,
    ids::ShipId,
    news::{Event, News},
    ships::{Ship, ShipKind},
    units::{Info, Means, Unit},
};

/// How far somebody can be from a ship to get on it, in map pixels, and how far away they land.
pub const REACH: f32 = 6.0;

impl ShipKind {
    /// How many places there are for whatever it carries.
    pub fn hold(self) -> u32 {
        match self {
            Self::SmallTransport => 500,
            Self::MediumTransport => 2_000,
            Self::LargeTransport => 5_000,
            Self::Frigate | Self::MediumWarship | Self::LargeWarship => 0,
        }
    }
}

impl Day {
    /// Everybody on a ship, or on any ship of a fleet. An army counts as one.
    pub fn passengers(&self, unit: Unit) -> impl Iterator<Item = Info<'_>> {
        let ships = self.ships.iter().filter(move |it| is_in(it, unit));
        let ships: Vec<_> = ships.map(|it| it.id).collect();
        self.units()
            .filter(move |it| it.ship.is_some_and(|it| ships.contains(&it)))
    }

    /// Whether somebody is on a ship, on their own or with their army.
    pub fn is_aboard(&self, unit: Unit) -> bool {
        self.unit(unit).is_some_and(|it| {
            let army = it.army.and_then(|it| self.army(it));
            it.ship.is_some() || army.is_some_and(|it| it.ship.is_some())
        })
    }

    /// How many places a unit takes.
    pub fn space_of(&self, unit: Unit) -> u32 {
        match unit {
            Unit::Person(_) => 1,
            Unit::Troop(id) => self.troop(id).map_or(0, |it| {
                let each = if it.kind.means() == Means::Horse {
                    2
                } else {
                    1
                };
                let cannon = it.kind.gun().map_or(0, Gun::space);
                each * it.members + cannon * it.kind.cannons(it.members)
            }),
            Unit::Army(id) => self.ranks(id).map(|it| self.space_of(it.unit)).sum(),
            Unit::Ship(_) => 0,
        }
    }

    /// How many places are taken on a ship.
    fn hold_used(&self, ship: &Ship) -> u32 {
        let people = self.passengers(Unit::Ship(ship.id));
        let people: u32 = people.map(|it| self.space_of(it.unit)).sum();
        let cannons = Gun::ALL.map(|it| it.space() * ship.cannons.of(it));
        people + cannons.iter().sum::<u32>()
    }

    /// How many are free on a transport.
    pub fn hold_left(&self, ship: &Ship) -> u32 {
        match ship.kind.hold() {
            0 => 0,
            all => all.saturating_sub(self.hold_used(ship)),
        }
    }

    /// How many places are taken on a ship or in a fleet, for example "750 of 2,000". There is no
    /// answer without any transports.
    pub fn hold_in_words(&self, unit: Unit) -> Option<String> {
        let ships = self.ships.iter().filter(|it| is_in(it, unit));
        let (left, all) = ships.fold((0, 0), |(left, all), it| {
            (left + self.hold_left(it), all + it.kind.hold())
        });
        let [used, all] = [all - left, all].map(|it| grouped(it.into()));
        (all != "0").then(|| format!("{used} of {all}"))
    }

    /// Finds the ship that a unit would get on. `to` is that or its fleet. Otherwise, it says why
    /// that isn't possible.
    pub fn check_boarding(&self, unit: Unit, to: Unit) -> Result<ShipId, String> {
        let info = self.unit(unit).ok_or("There is no such unit.")?;
        let name = info.name;
        if matches!(info.means, Means::Water(_)) {
            return Err(format!("{name} can't get on another ship."));
        }
        let place = info.place;
        let place = place.ok_or_else(|| format!("{name} has to be on the map for that."))?;
        self.check_leads(&info)?;
        let ship = self.unit(to).ok_or("There is no such ship.")?;
        let ship_name = ship.name;
        if ship.country != info.country {
            return Err(format!("{ship_name} belongs to another country."));
        }
        self.check_leads(&ship)?;
        let ships = || self.ships.iter().filter(|it| is_in(it, to));
        if ships().all(|it| it.kind.hold() == 0) {
            return Err(match to {
                Unit::Army(_) => format!("There are no transports in {ship_name}."),
                _ => format!("{ship_name} is no transport."),
            });
        }
        let is_near = |it: &Ship| Vec2::from(it.place).distance(place) <= REACH;
        if !ships().any(is_near) {
            return Err(format!("{name} has to be closer to {ship_name}."));
        }
        if info.moves <= 0.0 {
            return Err(format!("{name} has no moves left today."));
        }
        let space = self.space_of(unit);
        if let Some(ship) = ships().find(|it| self.hold_left(it) >= space) {
            return Ok(ship.id);
        }
        let most = ships().map(|it| self.hold_left(it)).max().unwrap_or(0);
        let [space, most] = [space, most].map(|it| grouped(it.into()));
        Err(match to {
            Unit::Army(_) => format!(
                "{name} takes {space} places, and no ship of {ship_name} has more than {most} left."
            ),
            _ => format!("{name} takes {space} places, and {ship_name} has {most} left."),
        })
    }

    /// Lets a unit get on a transport.
    pub fn board(&mut self, unit: Unit, to: Unit) -> Result<(), String> {
        let id = self.check_boarding(unit, to)?;
        let info = self.unit(unit).ok_or("There is no such unit.")?;
        let ship = self.unit(Unit::Ship(id)).ok_or("There is no such ship.")?;
        let event = Event::ShipBoarded {
            name: info.name.to_owned(),
            what: match unit {
                Unit::Person(_) => info.what.clone(),
                _ => format!("with {}", info.what),
            },
            ship: ship.name.to_owned(),
        };
        let news = News::new(Some(info.country), event);
        self.newsreel.push(news.about(unit));
        self.set_ship(unit, Some(id), None);
        Ok(())
    }

    /// Lets a unit land at a `place`, which is in this region.
    pub fn land(&mut self, unit: Unit, place: Vec2, region: Option<u16>) -> Result<(), String> {
        let info = self.unit(unit).ok_or("There is no such unit.")?;
        let ship = info.ship.and_then(|it| self.unit(Unit::Ship(it)));
        let ship = ship.ok_or("They aren't on a ship.")?;
        self.check_leads(&info)?;
        self.check_leads(&ship)?;
        let ships = self.ships.iter();
        let mut ships = ships.filter(|it| Unit::Ship(it.id) == ship.unit);
        if ships.all(|it| Vec2::from(it.place).distance(place) > REACH + 0.01) {
            return Err(format!("{} can't get that far.", info.name));
        }
        let event = Event::ShipLeft {
            name: info.name.to_owned(),
            ship: ship.name.to_owned(),
        };
        let news = News::new(Some(info.country), event);
        self.newsreel.push(news.about(unit).in_region(region));
        self.set_ship(unit, None, Some(place));
        Ok(())
    }

    /// Puts a unit on a ship or takes it off. After both, it has no moves left. As long as it is on
    /// a ship, its place is where it has got on.
    fn set_ship(&mut self, unit: Unit, ship: Option<ShipId>, place: Option<Vec2>) {
        match unit {
            Unit::Person(id) => {
                for person in self.people.iter_mut().filter(|it| it.id == id) {
                    (person.ship, person.moves) = (ship, 0.0);
                    person.place = place.map(Into::into).or(person.place);
                }
            }
            Unit::Troop(id) => {
                for troop in self.troops.iter_mut().filter(|it| it.id == id) {
                    (troop.ship, troop.moves) = (ship, 0.0);
                    troop.place = place.map_or(troop.place, Into::into);
                }
            }
            Unit::Army(id) => {
                let mut now = None;
                for army in self.armies.iter_mut().filter(|it| it.id == id) {
                    army.ship = ship;
                    now = Some(place.unwrap_or(army.place.into()));
                }
                if let Some(now) = now {
                    self.march(id, now, 0.0, 0.0);
                }
            }
            Unit::Ship(_) => {}
        }
    }
}

/// Nobody stays on a ship that is gone, or that belongs to another country than they do. They are
/// where they have got on then.
pub fn go_ashore(day: &mut Day) {
    let is_out = |unit: &Info| {
        let ship = unit.ship.map(|id| day.unit(Unit::Ship(id)));
        ship.is_some_and(|it| it.is_none_or(|it| it.country != unit.country))
    };
    let units = day.units().filter(is_out);
    let units: Vec<_> = units
        .map(|it| (it.unit, it.country, it.name.to_owned()))
        .collect();
    for (unit, country, name) in units {
        let news = News::new(Some(country), Event::ShipDenied { name });
        day.newsreel.push(news.about(unit));
        day.set_ship(unit, None, None);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{
        armies::tests::add_troop,
        arming::{Cannons, Depot, tests::harbor},
        camps,
        coast::tests::{add_ship, map},
        troops::TroopKind,
    };

    /// Where the ship and the units are. The land ends at 100.
    const SHIP: Vec2 = Vec2::new(102.0, 70.0);
    const SHORE: Vec2 = Vec2::new(98.0, 73.0);
    const FAR: Vec2 = Vec2::new(103.0, 20.0);

    /// A medium transport next to a shipyard, with 200 light artillery and an individual on the
    /// shore.
    pub fn with_transport() -> (Day, Unit, [Unit; 2]) {
        let (mut day, ship) = harbor();
        let last = day.ships.last_mut().unwrap();
        (last.kind, last.place) = (ShipKind::MediumTransport, SHIP.into());
        let gunners = add_troop(&mut day, "Gunners", TroopKind::LightArtillery, 200);
        let troop = day.troops.last_mut().unwrap();
        (troop.place, troop.moves) = (SHORE.into(), 100.0);
        let person = &mut day.people[0];
        (person.place, person.moves) = (Some((SHORE - 2.0 * Vec2::Y).into()), 50.0);
        let person = Unit::Person(person.id);
        (day, ship, [gunners, person])
    }

    /// Takes a ship somewhere without any moves.
    fn sail(day: &mut Day, ship: Unit, place: Vec2) {
        let ships = day.ships.iter_mut();
        for ship in ships.filter(|it| Unit::Ship(it.id) == ship) {
            ship.place = place.into();
        }
    }

    fn last(day: &Day) -> String {
        day.newsreel.last().unwrap().headline(day)
    }

    #[test]
    fn units_go_over_the_sea_on_a_transport() {
        let (mut day, ship, [gunners, person]) = with_transport();
        // With 20 cannons, which take 5 places each.
        assert_eq!(day.space_of(gunners), 300);
        day.board(gunners, ship).unwrap();
        assert_eq!(
            last(&day),
            "Gunners, with 200 light artillery, gets on Aurora"
        );
        day.board(person, ship).unwrap();
        assert_eq!(day.hold_in_words(ship).unwrap(), "301 of 2,000");
        assert_eq!(day.passengers(ship).count(), 2);
        for unit in [gunners, person] {
            let info = day.unit(unit).unwrap();
            assert_eq!((info.place, info.moves), (None, 0.0));
            assert!(day.board(unit, ship).is_err() && day.is_aboard(unit));
        }
        day.troops.last_mut().unwrap().rounds = Some(0);
        let error = day.check_resupply(gunners, |_| Some(1)).unwrap_err();
        assert_eq!(error, "Gunners is on a ship.");
        let error = day.dismiss(ship).unwrap_err();
        assert_eq!(error, "There is still somebody on Aurora.");
        let saved = serde_json::to_string(&day).unwrap();
        assert_eq!(serde_json::from_str::<Day>(&saved).unwrap(), day);

        let mut day = day.next();
        sail(&mut day, ship, FAR);
        let map = map();
        for unit in [gunners, person] {
            let place = camps::ashore(&map, &day, FAR, Means::Land).unwrap();
            day.land(unit, place, Some(1)).unwrap();
            let info = day.unit(unit).unwrap();
            assert_eq!((info.place, info.moves), (Some(place), 0.0));
            assert!(place.x < 100.0 && place.distance(FAR) <= REACH);
        }
        assert!(last(&day).starts_with("Mara Voss lands"), "{}", last(&day));
        assert!(day.passengers(ship).next().is_none());
        let error = day.board(gunners, ship).unwrap_err();
        assert_eq!(error, "Gunners has no moves left today.");
        assert!(day.land(gunners, SHORE, None).is_err());
        let saved = serde_json::to_string(&day).unwrap();
        assert!(!saved.contains("\"ship\":null"));
    }

    #[test]
    fn an_army_gets_on_a_ship_as_a_whole() {
        let (mut day, ship, [gunners, person]) = with_transport();
        let army = day.form_army(gunners, "1st Army", Some(1)).unwrap();
        day.join_army(person, army, [Some(1); 2]).unwrap();
        let unit = Unit::Army(army);
        day.board(unit, ship).unwrap();
        assert_eq!(day.hold_in_words(ship).unwrap(), "301 of 2,000");
        assert!(day.units().all(|it| it.unit != unit || it.place.is_none()));
        assert!(day.is_aboard(gunners));
        // Nobody gets out of it before they have landed.
        let error = day.leave_army(gunners, None).unwrap_err();
        assert_eq!(error, "1st Army is on a ship, and has to land first.");
        assert!(day.break_up(army, |_, _| None).is_err());
        assert!(day.set_army_cut_off(army, true).is_err());
        let mut day = day.next();
        sail(&mut day, ship, FAR);
        let place = FAR - 4.0 * Vec2::X;
        day.land(unit, place, Some(1)).unwrap();
        assert_eq!(day.unit(unit).unwrap().place, Some(place));
        assert_eq!(day.ranks(army).count(), 2);
        assert!(day.troops.last().unwrap().place == place.into());
    }

    #[test]
    fn says_why_somebody_cannot_get_on_a_ship() {
        let (day, ship, [gunners, person]) = with_transport();
        let why = |change: fn(&mut Day)| {
            let mut day = day.clone();
            change(&mut day);
            day.check_boarding(gunners, ship).unwrap_err()
        };
        let far = why(|day| day.troops.last_mut().unwrap().place = Vec2::new(80.0, 70.0).into());
        assert_eq!(far, "Gunners has to be closer to Aurora.");
        let large = why(|day| day.troops.last_mut().unwrap().members = 2_000);
        assert_eq!(
            large,
            "Gunners takes 3,000 places, and Aurora has 2,000 left."
        );
        let warship = why(|day| day.ships.last_mut().unwrap().kind = ShipKind::Frigate);
        assert_eq!(warship, "Aurora is no transport.");
        assert!(day.check_boarding(ship, ship).is_err());
        // On board, it is about the ship. What the player has said about the troop stays as it is.
        let mut saved = day.clone();
        saved.troops.last_mut().unwrap().cut_off = true;
        assert!(saved.unit(gunners).unwrap().is_cut_off);
        saved.board(gunners, ship).unwrap();
        assert!(!saved.unit(gunners).unwrap().is_cut_off);
        let mut landed = saved.next();
        sail(&mut landed, ship, FAR);
        landed.land(gunners, FAR - 4.0 * Vec2::X, Some(1)).unwrap();
        assert!(landed.unit(gunners).unwrap().is_cut_off);
        // That is no use if the ship can't be resupplied itself. It isn't damaged by that.
        saved.set_ship_cut_off(ship, true).unwrap();
        assert!(saved.unit(gunners).unwrap().is_cut_off);
        let next = saved.next();
        assert!(next.troops.last().unwrap().members < 200);
        assert_eq!(next.ships.len(), saved.ships.len());
        let gunner = saved.troops.last().unwrap().id;
        assert!(saved.set_troop_cut_off(gunner, false).is_err());
        saved.set_ship_cut_off(ship, false).unwrap();
        assert_eq!(saved.next().troops.last().unwrap().members, 200);
        // In a fleet, it is about all ships.
        let fleet = saved.form_army(ship, "1st Fleet", None).unwrap();
        assert!(saved.set_ship_cut_off(ship, true).is_err());
        saved.set_army_cut_off(fleet, true).unwrap();
        assert!(saved.unit(ship).unwrap().is_cut_off);
        assert!(saved.next().troops.last().unwrap().members < 200);
        // Horses need room too.
        let mut day = day.clone();
        day.troops.last_mut().unwrap().kind = TroopKind::LightCavalry;
        assert_eq!(day.space_of(gunners), 400);

        // Whoever is on a ship goes with it to another country, and isn't lost with it.
        day.board(gunners, ship).unwrap();
        day.board(person, ship).unwrap();
        let other = day.countries.iter().map(|it| it.id);
        let other = other.into_iter().find(|it| Some(*it) != day.player);
        day.assign_unit(ship, other.unwrap()).unwrap();
        go_ashore(&mut day);
        assert_eq!(day.passengers(ship).count(), 2);
        assert_eq!(day.unit(gunners).unwrap().country, other.unwrap());
        day.ships.retain(|it| Unit::Ship(it.id) != ship);
        go_ashore(&mut day);
        assert_eq!(day.unit(gunners).unwrap().place, Some(SHORE));
        assert_eq!(last(&day), "Gunners has to leave the ship");
    }

    #[test]
    fn transports_bring_cannons_to_warships() {
        let (mut day, ship, _) = with_transport();
        let before = day.country().unwrap().stock.heavy_cannons;
        day.load_cannons(ship, Gun::Heavy, 60).unwrap();
        assert_eq!(last(&day), "Aldoria loads 60 heavy cannons on Aurora");
        assert_eq!(day.country().unwrap().stock.heavy_cannons, before - 60);
        assert_eq!(day.hold_in_words(ship).unwrap(), "1,200 of 2,000");
        // It can't use them itself.
        assert!(day.cannons_of(ship).1.is_empty());
        assert_eq!(day.freight_of(ship).1, Cannons::new(160, 80, 100));
        assert!(day.load_cannons(ship, Gun::Heavy, 101).is_err());

        sail(&mut day, ship, FAR);
        assert!(day.load_cannons(ship, Gun::Heavy, 0).is_err());
        let warship = add_ship(&mut day, FAR + 3.0 * Vec2::X);
        assert_eq!(day.check_arming(warship), Ok(Depot::Transports));
        day.arm(warship, Gun::Heavy, 8).unwrap();
        assert_eq!(day.cannons_of(warship).0.heavy, 8);
        assert_eq!(day.freight_of(ship).0.heavy, 52);
        assert_eq!(day.country().unwrap().stock.heavy_cannons, before - 60);
        assert!(day.arm(warship, Gun::Light, 2).is_err());
        day.arm(warship, Gun::Heavy, 0).unwrap();
        assert_eq!(day.freight_of(ship).0.heavy, 60);
        sail(&mut day, warship, FAR + 10.0 * Vec2::X);
        assert!(day.check_arming(warship).is_err());
    }
}
