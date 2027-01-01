//! What individuals, troops, armies and ships have in common: all of them belong to a country, are
//! somewhere on the map, and can go somewhere else. Together, they are called units.

use std::{borrow::Cow, f32::consts::PI, mem};

use bevy::math::Vec2;
use world_view_bevy::map::WorldMap;

use crate::{
    day::{Day, MOVES, Person},
    dialogs::grouped,
    ground,
    ids::{ArmyId, BuildingId, CountryId, PersonId, ShipId, SomeId, TroopId},
    news::{Event, News},
    ships::{Sailing, Ship, ShipKind},
    troops::{Troop, TroopKind},
};

/// Where people look, as an angle clockwise from north. That is almost toward the player.
const HEADING: f32 = PI + 0.4;

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unit {
    Person(PersonId),
    Troop(TroopId),
    Army(ArmyId),
    Ship(ShipId),
}

impl From<Unit> for SomeId {
    fn from(unit: Unit) -> Self {
        match unit {
            Unit::Person(id) => id.into(),
            Unit::Troop(id) => id.into(),
            Unit::Army(id) => id.into(),
            Unit::Ship(id) => id.into(),
        }
    }
}

/// How somebody gets from one place to another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Means {
    Land,
    /// On horseback, which also goes over land, but not through woods.
    Horse,
    Water(Sailing),
}

impl Means {
    /// Whether somebody can be at a place who travels like that.
    pub fn can_be_at(self, map: &WorldMap, place: Vec2) -> bool {
        match self {
            // Riders can be in woods, on a path or a road.
            Self::Land | Self::Horse => ground::check(map, place).is_ok(),
            Self::Water(sailing) => sailing.can_float(map, place),
        }
    }
}

/// What stands for a unit on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub model: &'static str,
    /// 1 is as large as it was made.
    pub size: f32,
    /// Where it looks when it has just come to the map.
    pub heading: f32,
}

impl Look {
    pub const PERSON: Self = Self::of_people("individual");

    /// Any troop of a kind.
    pub fn of_troop(kind: TroopKind) -> Self {
        Self::of_people(kind.model())
    }

    pub fn of_ship(kind: ShipKind, heading: f32) -> Self {
        let (model, size) = kind.model();
        Self {
            model,
            size,
            heading,
        }
    }

    const fn of_people(model: &'static str) -> Self {
        Self {
            model,
            size: 1.0,
            heading: HEADING,
        }
    }
}

/// What there is to know about a unit, no matter which kind it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Info<'a> {
    pub unit: Unit,
    pub name: &'a str,
    /// What they are, for example "Queen", "500 light artillery" or "1,200 people in 3 units".
    pub what: String,
    pub country: CountryId,
    /// Where they are on the map, unless they aren't there.
    pub place: Option<Vec2>,
    /// The fort or the army that they are in instead, or the ship that they are on. For those in an
    /// army on a ship, only the army has that.
    pub fort: Option<BuildingId>,
    pub army: Option<ArmyId>,
    pub ship: Option<ShipId>,
    /// How many people that is. Nobody counts the crew of a ship.
    pub people: u32,
    /// How many moves they have left today, and how many they get for each day.
    pub moves: f32,
    pub all_moves: f32,
    /// How many rounds a troop has left to shoot (`ammunition.rs`). It is 0 for everybody else.
    pub rounds: u32,
    /// How many cannons artillery has, if it doesn't have as many as it can use.
    pub cannons: Option<u32>,
    /// Whether they get no supplies, so that some of them are lost whenever a day ends.
    pub is_cut_off: bool,
    pub means: Means,
    pub look: Look,
}

impl Info<'_> {
    /// How many moves they have left today, in words.
    pub fn moves_left(&self) -> String {
        format!("{} of {}", self.moves.floor(), self.all_moves)
    }

    /// What the sign over them says. That is how many people there are too if it is an army, and
    /// how many ships if it is a fleet.
    pub fn sign(&self) -> Cow<'_, str> {
        match self.unit {
            Unit::Army(_) if matches!(self.means, Means::Water(_)) => {
                format!("{}  \u{b7}  {}", self.name, self.what).into()
            }
            Unit::Army(_) => {
                let people = grouped(self.people.into());
                format!("{}  \u{b7}  {people}", self.name).into()
            }
            _ => self.name.into(),
        }
    }
}

/// With a single digit after the point, as in the saved game.
pub fn tenths(moves: f32) -> f32 {
    (moves * 10.0).round() / 10.0
}

fn in_battle(name: &str) -> String {
    format!("{name} is in a battle.")
}

impl<'a> From<&'a Person> for Info<'a> {
    fn from(person: &'a Person) -> Self {
        Self {
            unit: Unit::Person(person.id),
            name: &person.name,
            what: person.title.clone(),
            country: person.country,
            place: person
                .place
                .filter(|_| person.fort.is_none() && person.army.is_none() && person.ship.is_none())
                .map(Vec2::from),
            fort: person.fort,
            army: person.army,
            ship: person.ship,
            people: 1,
            moves: person.moves,
            all_moves: MOVES,
            rounds: 0,
            cannons: None,
            is_cut_off: false,
            means: Means::Land,
            look: Look::PERSON,
        }
    }
}

impl Day {
    pub fn info_of_ship<'a>(&self, ship: &'a Ship) -> Info<'a> {
        Info {
            unit: Unit::Ship(ship.id),
            name: &ship.name,
            what: ship.kind.name().into(),
            country: ship.country,
            place: ship.army.is_none().then(|| ship.place.into()),
            fort: None,
            army: ship.army,
            ship: None,
            people: 0,
            moves: ship.moves,
            all_moves: MOVES,
            rounds: 0,
            cannons: None,
            is_cut_off: self.is_ship_cut_off(ship),
            means: Means::Water(ship.kind.into()),
            look: Look::of_ship(ship.kind, ship.heading),
        }
    }
    pub fn info_of<'a>(&self, troop: &'a Troop) -> Info<'a> {
        let is_inside = troop.fort.is_some()
            || troop.army.is_some()
            || troop.ship.is_some()
            || self.training_of(troop.id).is_some();
        Info {
            unit: Unit::Troop(troop.id),
            name: &troop.name,
            what: troop.what(),
            country: troop.country,
            place: (!is_inside).then(|| troop.place.into()),
            fort: troop.fort,
            army: troop.army,
            ship: troop.ship,
            people: troop.members,
            moves: troop.moves,
            all_moves: troop.kind.moves(),
            rounds: troop.rounds_left(),
            cannons: troop.cannons,
            is_cut_off: self.is_cut_off(troop),
            means: troop.kind.means(),
            look: Look::of_troop(troop.kind),
        }
    }

    /// Everybody and everything that could be on the map.
    pub fn units(&self) -> impl Iterator<Item = Info<'_>> {
        let people = self.people.iter().map(Info::from);
        let troops = self.troops.iter().map(|it| self.info_of(it));
        let armies = self.armies.iter().map(|it| self.info_of_army(it));
        let ships = self.ships.iter().map(|it| self.info_of_ship(it));
        people.chain(troops).chain(armies).chain(ships)
    }

    pub fn unit(&self, unit: Unit) -> Option<Info<'_>> {
        match unit {
            Unit::Person(id) => self.person(id).map(Info::from),
            Unit::Troop(id) => self.troop(id).map(|it| self.info_of(it)),
            Unit::Army(id) => self.army(id).map(|it| self.info_of_army(it)),
            Unit::Ship(id) => {
                let ship = self.ships.iter().find(|it| it.id == id);
                ship.map(|it| self.info_of_ship(it))
            }
        }
    }

    /// Says why the player can't send a unit anywhere, if that is so. Nobody gets out of a battle.
    pub fn check_leads(&self, unit: &Info) -> Result<(), String> {
        let country = self.country_by(unit.country);
        match country.filter(|it| Some(it.id) != self.player) {
            Some(country) => Err(format!(
                "Only {} can send {} somewhere.",
                country.name, unit.name
            )),
            None if self.is_in_battle(unit.unit) => Err(in_battle(unit.name)),
            None => Ok(()),
        }
    }

    /// Moves a unit of the player's country to another place, which takes this many of its moves.
    /// Somebody else has to find out whether there is a way. It can also go to regions of other
    /// countries. `heading` is where it looks when it gets there.
    pub fn move_unit(
        &mut self,
        unit: Unit,
        place: Vec2,
        heading: f32,
        region: Option<u16>,
        cost: f32,
    ) -> Result<(), String> {
        let info = self.unit(unit).filter(|it| it.place.is_some());
        let info = info.ok_or("There is nobody to send anywhere.")?;
        self.check_leads(&info)?;
        if cost > info.moves {
            return Err(format!("{} can't get that far today.", info.name));
        }
        let (name, moves) = (info.name.to_owned(), tenths(cost));
        let event = match unit {
            Unit::Army(_) if matches!(info.means, Means::Water(_)) => {
                Event::ShipMoved { name, moves }
            }
            Unit::Person(_) => Event::PersonMoved { name, moves },
            Unit::Troop(_) | Unit::Army(_) => Event::TroopMoved { name, moves },
            Unit::Ship(_) => Event::ShipMoved { name, moves },
        };
        let news = News::new(Some(info.country), event);
        let (before, left) = (info.moves, tenths(info.moves - cost));
        match unit {
            Unit::Person(id) => {
                for person in self.people.iter_mut().filter(|it| it.id == id) {
                    (person.place, person.moves) = (Some(place.into()), left);
                }
            }
            Unit::Troop(id) => {
                for troop in self.troops.iter_mut().filter(|it| it.id == id) {
                    (troop.place, troop.moves) = (place.into(), left);
                }
            }
            Unit::Army(id) => {
                let share = if before > 0.0 { left / before } else { 0.0 };
                self.march(id, place, heading, share);
            }
            Unit::Ship(id) => {
                for ship in self.ships.iter_mut().filter(|it| it.id == id) {
                    (ship.place, ship.moves) = (place.into(), left);
                    ship.heading = (heading * 100.0).round() / 100.0;
                }
            }
        }
        self.newsreel.push(news.about(unit).in_region(region));
        Ok(())
    }

    /// Gives a unit to another country. Everybody on a ship goes with it.
    pub fn assign_unit(&mut self, unit: Unit, country: CountryId) -> Result<(), String> {
        match unit {
            Unit::Person(id) => return self.assign_person(id, country),
            Unit::Army(id) => return self.assign_army(id, country),
            Unit::Troop(_) | Unit::Ship(_) => {}
        }
        self.country_by(country)
            .ok_or("There is no such country.")?;
        let name = self.unit(unit).map(|it| it.name.to_owned());
        let name = name.ok_or("There is no such unit.")?;
        let troops = self.troops.iter_mut();
        let troops = troops.map(|it| (Unit::Troop(it.id), &mut it.country));
        let ships = self.ships.iter_mut();
        let ships = ships.map(|it| (Unit::Ship(it.id), &mut it.country));
        for (_, owner) in troops.chain(ships).filter(|it| it.0 == unit) {
            let from = mem::replace(owner, country);
            if from != country {
                let name = name.clone();
                let news = News::new(Some(country), Event::UnitChangedCountry { name, from });
                self.newsreel.push(news.about(unit));
            }
        }
        if let Unit::Ship(_) = unit {
            let passengers: Vec<_> = self.passengers(unit).map(|it| it.unit).collect();
            for passenger in passengers {
                self.assign_unit(passenger, country)?;
            }
        }
        Ok(())
    }

    /// Sends a troop home or scraps a ship, which has to be the player's. Nothing comes back from
    /// that, neither people nor coins.
    pub fn dismiss(&mut self, unit: Unit) -> Result<(), String> {
        let info = self.unit(unit).ok_or("There is no such unit.")?;
        if let Some(owner) = self.country_by(info.country)
            && Some(owner.id) != self.player
        {
            return Err(format!("{} belongs to {}.", info.name, owner.name));
        }
        if self.is_in_battle(unit) {
            return Err(in_battle(info.name));
        }
        if self.passengers(unit).next().is_some() && matches!(unit, Unit::Ship(_)) {
            return Err(format!("There is still somebody on {}.", info.name));
        }
        let (name, what) = (info.name.to_owned(), info.what.clone());
        let event = match unit {
            Unit::Person(_) => return Err(format!("{name} can't be sent away.")),
            Unit::Army(_) => return Err(format!("{name} can only be broken up.")),
            Unit::Troop(_) => Event::TroopDisbanded { name, what },
            Unit::Ship(_) => Event::ShipScrapped { name },
        };
        let news = News::new(Some(info.country), event);
        self.newsreel.push(news.about(unit));
        self.troops.retain(|it| Unit::Troop(it.id) != unit);
        self.ships.retain(|it| Unit::Ship(it.id) != unit);
        Ok(())
    }
}
