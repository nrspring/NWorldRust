//! Something on the map that the player can click on and ask about.

use crate::{
    day::{Country, Day, MOVES},
    dialogs::{Fact, grouped},
    ids::{BuildingId, CityId, CountryId, PersonId},
    supply,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    City(CityId),
    Person(PersonId),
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
                }
            }
            Self::Person(id) => {
                let person = day.person(id)?;
                let mut title_types = day.title_types.iter();
                let title_type = title_types.find(|it| it.id == person.title_type);
                let title_type = title_type.map(|it| ("Type of title", it.name.clone()));
                let title = ("Title", person.title.clone());
                let moves = format!("{} of {MOVES}", person.moves.floor());
                About {
                    name: &person.name,
                    country: day.country_by(person.country),
                    facts: [title]
                        .into_iter()
                        .chain(title_type)
                        .chain([("Moves left today", moves)])
                        .collect(),
                    trouble: None,
                }
            }
            Self::Building(id) => {
                let building = day.building(id)?;
                let is_offline =
                    supply::check_building(day, building.kind, building.region).is_err();
                About {
                    name: building.kind.name(),
                    country: day.owner_of(building.region),
                    facts: vec![("Size", building.size.name().into())],
                    trouble: is_offline.then_some("Offline"),
                }
            }
        })
    }

    /// Whether it is somewhere on the map.
    pub fn has_place(self, day: &Day) -> bool {
        match self {
            Self::City(id) => day.city(id).is_some(),
            Self::Person(id) => day.person(id).is_some_and(|it| it.place.is_some()),
            Self::Building(id) => day.building(id).is_some(),
        }
    }

    /// Gives it to another country.
    pub fn assign(self, day: &mut Day, country: CountryId) -> Result<(), String> {
        match self {
            Self::City(id) => day.assign_city(id, country),
            Self::Person(id) => day.assign_person(id, country),
            Self::Building(_) => Err("It belongs to whoever owns the region.".into()),
        }
    }
}
