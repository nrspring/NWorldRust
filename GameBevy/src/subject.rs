//! Something on the map that the player can click on and ask about.

use crate::{
    day::{Building, BuildingKind, Country, Day},
    dialogs::{Fact, grouped},
    ids::{BuildingId, CityId, CountryId},
    stock::Stock,
    supply,
    troops::Troop,
    units::{Means, Unit},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    City(CityId),
    Unit(Unit),
    /// A building that isn't in a city, such as a mine.
    Building(BuildingId),
}

/// What there is to say about it.
pub struct About<'a> {
    pub name: &'a str,
    pub country: Option<&'a Country>,
    /// The first one is what matters most.
    pub facts: Vec<Fact>,
    /// Why it doesn't do what it is there for. That matters even more.
    pub trouble: Option<&'static str>,
    /// How much ammunition it has, in percent, if the player could give it more.
    pub short_of: Option<u32>,
    /// Whether it can't be resupplied. That is never said of individuals. Of the buildings,
    /// only forts can be.
    pub is_cut_off: bool,
}

impl Subject {
    /// There is nothing to say about what isn't there anymore.
    pub fn about(self, day: &Day) -> Option<About<'_>> {
        Some(match self {
            Self::City(id) => {
                let city = day.city(id)?;
                About {
                    name: &city.name,
                    country: day.country_by(city.country),
                    facts: vec![("Population", grouped(city.population.into()))],
                    trouble: None,
                    short_of: None,
                    is_cut_off: city.cut_off,
                }
            }
            Self::Unit(unit) => {
                let info = day.unit(unit)?;
                let moves = ("Moves left today", info.moves_left());
                let is_ours = Some(info.country) == day.player;
                About {
                    name: info.name,
                    country: day.country_by(info.country),
                    facts: facts_about(day, unit, moves)?,
                    trouble: None,
                    short_of: day
                        .ammunition_of(unit)
                        .filter(|it| *it < 100 && is_ours && !info.is_cut_off),
                    is_cut_off: info.is_cut_off,
                }
            }
            Self::Building(id) => {
                let building = day.building(id)?;
                let trouble = match supply::check_building(day, building) {
                    Ok(()) => None,
                    Err(_) if building.wear().is_out() => Some("Worn out"),
                    Err(_) => Some("Offline"),
                };
                let first = match building.kind {
                    BuildingKind::Fort => Some(("Garrison", day.garrison_in_words(building))),
                    _ => work_fact(day, building),
                };
                let size = ("Size", building.size.name().into());
                About {
                    name: building.kind.name(),
                    country: day.owner_of_building(building),
                    facts: first.into_iter().chain([size]).collect(),
                    trouble,
                    short_of: None,
                    is_cut_off: building.shortage.is_some(),
                }
            }
        })
    }

    /// Whether it is somewhere on the map.
    pub fn has_place(self, day: &Day) -> bool {
        match self {
            Self::City(id) => day.city(id).is_some(),
            Self::Unit(unit) => day.unit(unit).is_some_and(|it| it.place.is_some()),
            Self::Building(id) => day.building(id).is_some(),
        }
    }

    /// Gives it to another country.
    pub fn assign(self, day: &mut Day, country: CountryId) -> Result<(), String> {
        match self {
            Self::City(id) => day.assign_city(id, country),
            Self::Unit(unit) => day.assign_unit(unit, country),
            Self::Building(_) => Err("It belongs to whoever owns the region.".into()),
        }
    }

    /// Whether the player can say that it can't be resupplied.
    pub fn can_be_cut_off(self, day: &Day) -> bool {
        match self {
            Self::City(_) | Self::Unit(Unit::Troop(_) | Unit::Army(_) | Unit::Ship(_)) => true,
            Self::Unit(Unit::Person(_)) => false,
            Self::Building(id) => day
                .building(id)
                .is_some_and(|it| it.kind == BuildingKind::Fort),
        }
    }

    /// Says whether it is cut off from supplies.
    pub fn set_cut_off(self, day: &mut Day, is_cut_off: bool) -> Result<(), String> {
        match self {
            Self::City(id) => day.set_city_cut_off(id, is_cut_off),
            Self::Unit(Unit::Troop(id)) => day.set_troop_cut_off(id, is_cut_off),
            Self::Unit(Unit::Army(id)) => day.set_army_cut_off(id, is_cut_off),
            Self::Building(id) => day.set_fort_cut_off(id, is_cut_off),
            Self::Unit(unit @ Unit::Ship(_)) => day.set_ship_cut_off(unit, is_cut_off),
            Self::Unit(Unit::Person(_)) => {
                Err("This is only for cities, forts, troops, armies and ships.".into())
            }
        }
    }
}

/// What is special about a unit. How many moves it has left is part of that.
fn facts_about(day: &Day, unit: Unit, moves: Fact) -> Option<Vec<Fact>> {
    Some(match unit {
        Unit::Person(id) => {
            let person = day.person(id)?;
            let mut title_types = day.title_types.iter();
            let title_type = title_types.find(|it| it.id == person.title_type);
            let title_type = title_type.map(|it| ("Type of title", it.name.clone()));
            let title = ("Title", person.title.clone());
            let facts = [title].into_iter().chain(title_type);
            facts.chain([moves]).collect()
        }
        Unit::Troop(id) => {
            let troop = day.troop(id)?;
            let members = (troop.kind.name(), grouped(troop.members.into()));
            let city = troop.city.and_then(|it| day.city(it));
            let city = city.map(|it| ("Raised in", it.name.clone()));
            let pay = pay_fact(day, troop.pay());
            let most = troop.kind.most_rounds();
            let rounds = format!("{} of {most} rounds", troop.rounds_left());
            let rounds = troop.is_armed().then_some(("Ammunition", rounds));
            let full = troop.kind.cannons(troop.members);
            let cannons = format!("{} of {full}", troop.cannons_left());
            let cannons = (full > 0).then_some(("Cannons", cannons));
            let facts = [members, moves].into_iter().chain(cannons).chain(rounds);
            facts.chain([pay]).chain(city).collect()
        }
        Unit::Army(id) if day.army(id)?.at_sea => {
            let pay = day.ships_of(id).map(|it| it.kind.pay()).sum();
            let waters = match day.unit(unit)?.means {
                Means::Water(sailing) => sailing.waters(),
                Means::Land | Means::Horse => return None,
            };
            let ships = day.ships_of(id).count();
            vec![
                ("Ships", grouped(ships as u64)),
                moves,
                pay_fact(day, pay),
                ("Waters", waters.into()),
            ]
            .into_iter()
            .chain(hold_fact(day, unit))
            .chain(cannons_fact(day, unit))
            .chain(rounds_fact(day, unit))
            .collect()
        }
        Unit::Army(id) => {
            let info = day.unit(unit)?;
            let people = ("People", grouped(info.people.into()));
            let troops = day.troops.iter().filter(|it| it.army == Some(id));
            let pay = pay_fact(day, troops.map(Troop::pay).sum());
            let woods = match info.means {
                Means::Horse => "Only on roads",
                Means::Land | Means::Water(_) => "Yes",
            };
            let ammunition = day
                .ammunition_of(unit)
                .map(|it| ("Ammunition", format!("{it}%")));
            let facts = [people, moves].into_iter().chain(ammunition);
            facts
                .chain([pay, ("Through woods", woods.into())])
                .collect()
        }
        Unit::Ship(id) => {
            let ship = day.ships.iter().find(|it| it.id == id)?;
            let kind = ("Type of ship", ship.kind.name().into());
            let facts = [moves, kind, pay_fact(day, ship.kind.pay())];
            facts
                .into_iter()
                .chain(hold_fact(day, unit))
                .chain(cannons_fact(day, unit))
                .chain(rounds_fact(day, unit))
                .collect()
        }
    })
}

/// How much of a transport is taken.
fn hold_fact(day: &Day, unit: Unit) -> Option<Fact> {
    Some(("Places taken", day.hold_in_words(unit)?))
}

/// How much ammunition a ship or a fleet has for its cannons.
fn rounds_fact(day: &Day, unit: Unit) -> Option<Fact> {
    Some(("Ammunition", format!("{}%", day.ammunition_of(unit)?)))
}

/// How many cannons a ship or a fleet has, if there is room for any.
fn cannons_fact(day: &Day, unit: Unit) -> Option<Fact> {
    let (cannons, most) = day.cannons_of(unit);
    let words = format!("{} of {}", cannons.count(), most.count());
    (!most.is_empty()).then_some(("Cannons", words))
}

fn pay_fact(day: &Day, coins: u64) -> Fact {
    let coins = Stock {
        coin: day.rules.pay(coins),
        ..Stock::NOTHING
    };
    let words = match coins == Stock::NOTHING {
        true => "Nothing".into(),
        false => coins.in_words(),
    };
    ("Pay each day", words)
}

/// What a building is making at the moment, and how long that takes.
fn work_fact(day: &Day, building: &Building) -> Option<Fact> {
    let left = building.work?.time_left(day.date);
    Some((day.product_of(building)?, format!("Ready in {left}")))
}
