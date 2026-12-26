//! The world of the game on a single day, as it is in the file of that day. What refers to
//! something else does so by its id.

use bevy::math::Vec2;
use serde::{Deserialize, Serialize};
use world_view_bevy::roads::RoadKind;

use crate::{
    calendar::Date,
    colors::CountryColor,
    ids::{BridgeId, CityId, CountryId, PersonId, SawmillId, TitleTypeId},
    names::{self, LONG, SHORT},
};

/// The version of these files. The game before this one had the first two.
pub const VERSION: u32 = 3;

/// How many people live in a new city. Like the next one, this is large while the game is being
/// made.
pub const SETTLERS: u32 = 10_000;

/// How much a new country has of each resource.
const START: u64 = 100_000;

const NO_COUNTRY: &str = "There is no such country.";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Day {
    pub version: u32,
    pub date: Date,
    /// The country that the player leads.
    pub player: Option<CountryId>,
    #[serde(default)]
    pub countries: Vec<Country>,
    /// The kinds of titles that people can have. There are none until somebody has one.
    #[serde(default)]
    pub title_types: Vec<TitleType>,
    #[serde(default)]
    pub people: Vec<Person>,
    #[serde(default)]
    pub cities: Vec<City>,
    #[serde(default)]
    pub sawmills: Vec<Sawmill>,
    #[serde(default)]
    pub bridges: Vec<Bridge>,
    /// All pieces of roads and paths.
    #[serde(default)]
    pub roads: Vec<Road>,
    /// Tells how the map is divided into regions. Roads lead from one to the other, so they only
    /// mean something as long as this is the same.
    #[serde(default)]
    pub division: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Country {
    pub id: CountryId,
    pub name: String,
    pub color: CountryColor,
    /// Files from before there were resources don't have this.
    #[serde(default)]
    pub stock: Stock,
}

/// How much a country has of each resource, in whole units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stock {
    pub coin: u64,
    /// From the forests.
    pub wood: u64,
    pub stone: u64,
    pub iron: u64,
    pub oil: u64,
    pub sulphur: u64,
}

impl Stock {
    /// The same amount of everything.
    fn filled(amount: u64) -> Self {
        Self {
            coin: amount,
            wood: amount,
            stone: amount,
            iron: amount,
            oil: amount,
            sulphur: amount,
        }
    }

    /// All of them, with what they are called.
    pub fn amounts(&self) -> [(&'static str, u64); 6] {
        [
            ("Coin", self.coin),
            ("Wood", self.wood),
            ("Stone", self.stone),
            ("Iron", self.iron),
            ("Oil", self.oil),
            ("Sulphur", self.sulphur),
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TitleType {
    pub id: TitleTypeId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Person {
    pub id: PersonId,
    pub name: String,
    pub title: String,
    pub title_type: TitleTypeId,
    pub country: CountryId,
    /// Where they are. There is no such place until the player has put them on the map.
    #[serde(default)]
    pub place: Option<Place>,
}

/// A map position.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub x: f32,
    pub y: f32,
}

impl From<Vec2> for Place {
    fn from(Vec2 { x, y }: Vec2) -> Self {
        Self { x, y }
    }
}

impl From<Place> for Vec2 {
    fn from(Place { x, y }: Place) -> Self {
        Self::new(x, y)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct City {
    pub id: CityId,
    pub name: String,
    pub country: CountryId,
    /// Where it was founded, as a map position.
    pub x: f32,
    pub y: f32,
    /// The region there, as the map has it. It belongs to the country of the city, which never
    /// grows beyond it.
    pub region: Option<u16>,
    /// Makes it look different from others.
    pub seed: u32,
    pub population: u32,
}

impl City {
    pub fn place(&self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }
}

/// A sawmill. It doesn't say whose it is, because it always belongs to whoever owns its region, no
/// matter who has built it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sawmill {
    pub id: SawmillId,
    pub size: MillSize,
    /// Where it stands, as a map position.
    pub x: f32,
    pub y: f32,
    /// Where its front faces, as an angle clockwise from north.
    pub heading: f32,
    /// The region there, as the map has it. There is never more than one in each.
    pub region: u16,
}

impl Sawmill {
    pub fn place(&self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }
}

/// How large a sawmill is. All of them are small at first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MillSize {
    Small,
    Medium,
    Large,
}

impl MillSize {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    pub fn name(self) -> &'static str {
        match self {
            Self::Small => "Small",
            Self::Medium => "Medium",
            Self::Large => "Large",
        }
    }

    /// What it can become, unless it is as large as it gets.
    pub fn next(self) -> Option<Self> {
        match self {
            Self::Small => Some(Self::Medium),
            Self::Medium => Some(Self::Large),
            Self::Large => None,
        }
    }
}

/// A bridge over a river or a lake.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bridge {
    pub id: BridgeId,
    /// Where its middle is, as a map position.
    pub x: f32,
    pub y: f32,
    /// The direction from one end to the other.
    pub ahead: [f32; 2],
    /// How wide the water is, and half of how long the arches are together, in map pixels.
    pub width: f32,
    pub reach: f32,
    /// The regions at both ends. Those can be the same.
    pub regions: [u16; 2],
}

/// A piece of a road or path. It goes through a single region, from one end to the other.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Road {
    pub kind: RoadKind,
    pub region: u16,
    pub ends: [RoadEnd; 2],
}

/// Where such a piece begins or ends. The next one can go on from there.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoadEnd {
    /// The middle of the region, or the city there.
    Middle,
    /// The middle of its border with this region.
    Border(u16),
    Bridge(BridgeId),
}

/// Where a new city is going to be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    /// A map position.
    pub place: Vec2,
    pub region: Option<u16>,
    pub seed: u32,
}

/// Something that there has to be before the first day can begin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    Country,
    Person,
    City,
    /// The first person is there, but not on the map.
    Place(PersonId),
}

impl Day {
    /// A world without anybody in it.
    pub fn new(date: Date) -> Self {
        Self {
            version: VERSION,
            date,
            player: None,
            countries: Vec::new(),
            title_types: Vec::new(),
            people: Vec::new(),
            cities: Vec::new(),
            sawmills: Vec::new(),
            bridges: Vec::new(),
            roads: Vec::new(),
            division: None,
        }
    }

    /// How the day after this one begins. Everything goes on as it is.
    pub fn next(&self) -> Self {
        Self {
            date: self.date.next(),
            ..self.clone()
        }
    }

    /// The country that the player leads.
    pub fn country(&self) -> Option<&Country> {
        self.country_by(self.player?)
    }

    pub fn country_by(&self, id: CountryId) -> Option<&Country> {
        self.countries.iter().find(|it| it.id == id)
    }

    /// The person who leads it for them. That is the first one.
    pub fn leader(&self) -> Option<&Person> {
        let id = self.country()?.id;
        self.people.iter().find(|it| it.country == id)
    }

    /// What there has to be next. This is only about the beginning of a game: countries that are
    /// founded later don't need any of it.
    pub fn missing(&self) -> Option<Missing> {
        if self.countries.len() > 1 {
            return None;
        }
        let Some(country) = self.country() else {
            return Some(Missing::Country);
        };
        let Some(leader) = self.leader() else {
            return Some(Missing::Person);
        };
        if !self.cities.iter().any(|it| it.country == country.id) {
            return Some(Missing::City);
        }
        leader.place.is_none().then_some(Missing::Place(leader.id))
    }

    pub fn person(&self, id: PersonId) -> Option<&Person> {
        self.people.iter().find(|it| it.id == id)
    }

    pub fn city(&self, id: CityId) -> Option<&City> {
        self.cities.iter().find(|it| it.id == id)
    }

    pub fn sawmill(&self, id: SawmillId) -> Option<&Sawmill> {
        self.sawmills.iter().find(|it| it.id == id)
    }

    /// The country that a region belongs to: the one with a city in it. If there are cities of two
    /// countries, because somebody has replaced the map, the older one counts.
    pub fn owner_of(&self, region: u16) -> Option<&Country> {
        let city = self.cities.iter().find(|it| it.region == Some(region))?;
        self.country_by(city.country)
    }

    /// All regions that belong to a country.
    pub fn regions_of(&self, country: CountryId) -> impl Iterator<Item = u16> {
        let regions = self.cities.iter().filter_map(|it| it.region);
        regions.filter(move |it| self.owner_of(*it).is_some_and(|it| it.id == country))
    }

    /// How many people live in all cities of a country.
    pub fn population_of(&self, country: CountryId) -> u64 {
        let cities = self.cities.iter().filter(|it| it.country == country);
        cities.map(|it| u64::from(it.population)).sum()
    }

    /// Says why the player's country can't use a region, if that is so.
    pub fn check_region(&self, region: Option<u16>) -> Result<(), String> {
        let owner = region.and_then(|it| self.owner_of(it));
        match owner.filter(|it| Some(it.id) != self.player) {
            Some(owner) => Err(format!("This region belongs to {}.", owner.name)),
            None => Ok(()),
        }
    }

    /// Says why the player can't found a city in a region, if that is so. There is never more than
    /// one in each.
    pub fn check_site(&self, region: Option<u16>) -> Result<(), String> {
        self.check_region(region)?;
        let is_there = |it: &&City| region.is_some() && it.region == region;
        match self.cities.iter().find(is_there) {
            Some(city) => Err(format!("{} is in this region already.", city.name)),
            None => Ok(()),
        }
    }

    /// Says why there can't be another sawmill in a region, if that is so. It doesn't matter whose
    /// region that is. Somebody else has to find out whether there are any woods.
    pub fn check_sawmill(&self, region: u16) -> Result<(), String> {
        match self.sawmills.iter().any(|it| it.region == region) {
            true => Err("There is a sawmill in this region already.".into()),
            false => Ok(()),
        }
    }

    /// Founds a country for the player to lead.
    pub fn found_country(&mut self, name: &str, color: CountryColor) -> Result<(), String> {
        let name = names::tidy(name, SHORT, "a name for your country")?;
        let is_same = |it: &&Country| it.name.to_lowercase() == name.to_lowercase();
        if let Some(other) = self.countries.iter().find(is_same) {
            return Err(format!("There is already a country called {}.", other.name));
        }
        let id = CountryId::new();
        let stock = Stock::filled(START);
        self.countries.push(Country {
            id,
            name,
            color,
            stock,
        });
        self.player = Some(id);
        Ok(())
    }

    /// Lets the player lead another country from now on.
    pub fn choose_country(&mut self, id: CountryId) -> Result<(), String> {
        self.country_by(id).ok_or(NO_COUNTRY)?;
        self.player = Some(id);
        Ok(())
    }

    /// Gives a country another color, for its flag and everything that belongs to it.
    pub fn recolor(&mut self, id: CountryId, color: CountryColor) -> Result<(), String> {
        let country = self.countries.iter_mut().find(|it| it.id == id);
        country.ok_or(NO_COUNTRY)?.color = color;
        Ok(())
    }

    /// Gives a city to a country, and its region with it.
    pub fn assign_city(&mut self, id: CityId, country: CountryId) -> Result<(), String> {
        self.country_by(country).ok_or(NO_COUNTRY)?;
        let city = self.cities.iter_mut().find(|it| it.id == id);
        city.ok_or("There is no such city.")?.country = country;
        Ok(())
    }

    /// Lets somebody belong to another country. They are the last one to come there, so they only
    /// lead it if there is nobody else.
    pub fn assign_person(&mut self, id: PersonId, country: CountryId) -> Result<(), String> {
        self.country_by(country).ok_or(NO_COUNTRY)?;
        let index = self.people.iter().position(|it| it.id == id);
        let index = index.ok_or("There is no such person.")?;
        if self.people[index].country != country {
            let mut person = self.people.remove(index);
            person.country = country;
            self.people.push(person);
        }
        Ok(())
    }

    /// The colors that no country has yet, or all of them if there are none left.
    pub fn free_colors(&self) -> Vec<CountryColor> {
        let is_free = |color: &CountryColor| self.countries.iter().all(|it| it.color != *color);
        let free: Vec<_> = CountryColor::ALL.into_iter().filter(is_free).collect();
        match free.is_empty() {
            true => CountryColor::ALL.to_vec(),
            false => free,
        }
    }

    /// Adds somebody to the player's country. Their title is of a type that others can have too.
    pub fn add_person(
        &mut self,
        name: &str,
        title: &str,
        title_type: &str,
    ) -> Result<PersonId, String> {
        let country = self.country().ok_or("They need a country first.")?.id;
        let name = names::tidy(name, LONG, "the person's name")?;
        let title = names::tidy(title, SHORT, "the person's title")?;
        let title_type = names::tidy(title_type, SHORT, "a title type")?;
        let title_type = self.title_type(title_type);
        let id = PersonId::new();
        self.people.push(Person {
            id,
            name,
            title,
            title_type,
            country,
            place: None,
        });
        Ok(id)
    }

    /// Puts somebody on the map, in a region that isn't another country's.
    pub fn place_person(
        &mut self,
        id: PersonId,
        place: Vec2,
        region: Option<u16>,
    ) -> Result<(), String> {
        self.check_region(region)?;
        let person = self.people.iter_mut().find(|it| it.id == id);
        person.ok_or("There is nobody to place.")?.place = Some(place.into());
        Ok(())
    }

    /// The title type with this name. Capital letters make no difference.
    fn title_type(&mut self, name: String) -> TitleTypeId {
        let is_same = |it: &&TitleType| it.name.to_lowercase() == name.to_lowercase();
        if let Some(known) = self.title_types.iter().find(is_same) {
            return known.id;
        }
        let id = TitleTypeId::new();
        self.title_types.push(TitleType { id, name });
        id
    }

    /// Founds a city of the player's country. From then on, its region belongs to them.
    pub fn found_city(&mut self, name: &str, ground: Ground) -> Result<CityId, String> {
        let country = self.country().ok_or("It needs a country first.")?.id;
        self.check_site(ground.region)?;
        let id = CityId::new();
        self.cities.push(City {
            id,
            name: names::tidy(name, SHORT, "a name for your city")?,
            country,
            x: ground.place.x,
            y: ground.place.y,
            region: ground.region,
            seed: ground.seed,
            population: SETTLERS,
        });
        Ok(id)
    }

    /// Builds a small sawmill. It belongs to whoever owns the region.
    pub fn build_sawmill(
        &mut self,
        place: Vec2,
        heading: f32,
        region: u16,
    ) -> Result<SawmillId, String> {
        self.check_sawmill(region)?;
        let id = SawmillId::new();
        self.sawmills.push(Sawmill {
            id,
            size: MillSize::Small,
            x: place.x,
            y: place.y,
            heading,
            region,
        });
        Ok(id)
    }

    /// Makes a sawmill as large as the next size, unless it belongs to another country.
    pub fn upgrade_sawmill(&mut self, id: SawmillId) -> Result<(), String> {
        let mill = self.sawmill(id).ok_or("There is no such sawmill.")?;
        self.check_region(Some(mill.region))?;
        let next = mill.size.next().ok_or("It is as large as it can get.")?;
        for mill in self.sawmills.iter_mut().filter(|it| it.id == id) {
            mill.size = next;
        }
        Ok(())
    }

    /// Adds a bridge that doesn't lead to another country's region.
    pub fn build_bridge(&mut self, bridge: Bridge) -> Result<(), String> {
        for region in bridge.regions {
            self.check_region(Some(region))?;
        }
        self.bridges.push(bridge);
        Ok(())
    }

    /// Adds a piece of a road in a region that isn't another country's. It can take the place of
    /// one that was there before, such as a path that becomes a road.
    pub fn build_road(&mut self, road: Road, before: Option<Road>) -> Result<(), String> {
        self.check_region(Some(road.region))?;
        self.roads.retain(|it| Some(*it) != before);
        self.roads.push(road);
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const GROUND: Ground = Ground {
        place: Vec2::new(12.34, 56.78),
        region: Some(49153),
        seed: 7,
    };

    /// Where the leader is.
    pub const SPOT: Vec2 = Vec2::new(20.5, 60.25);

    /// A day with everything that the player has to begin with.
    pub fn founded() -> Day {
        let mut day = Day::new(Date::FIRST);
        let color = CountryColor::numbered(5);
        day.found_country("Aldoria", color).unwrap();
        let leader = day.add_person("Mara Voss", "Queen", "Monarch").unwrap();
        day.found_city("Port Aldor", GROUND).unwrap();
        day.place_person(leader, SPOT, GROUND.region).unwrap();
        day
    }

    #[test]
    fn a_new_world_needs_a_country_a_person_and_a_city() {
        let mut day = Day::new(Date::FIRST);
        assert_eq!(day.missing(), Some(Missing::Country));
        assert!(day.add_person("Mara Voss", "Queen", "Monarch").is_err());
        assert!(day.found_city("Port Aldor", GROUND).is_err());

        assert!(day.found_country(" ", CountryColor::ALL[0]).is_err());
        assert_eq!(day, Day::new(Date::FIRST));
        day.found_country(" Aldoria ", CountryColor::ALL[0])
            .unwrap();
        assert_eq!(day.country().unwrap().name, "Aldoria");
        assert_eq!(day.missing(), Some(Missing::Person));

        assert!(day.add_person("Mara Voss", "Queen", "").is_err());
        assert!(day.people.is_empty() && day.title_types.is_empty());
        let leader = day.add_person("Mara Voss", "Queen", "Monarch").unwrap();
        assert_eq!(day.leader().unwrap().name, "Mara Voss");
        assert_eq!(day.missing(), Some(Missing::City));

        assert!(day.found_city("", GROUND).is_err());
        assert!(day.cities.is_empty());
        day.found_city("Port Aldor", GROUND).unwrap();
        assert_eq!(day.cities[0].population, 10_000);
        assert_eq!(day.missing(), Some(Missing::Place(leader)));
        day.place_person(leader, SPOT, None).unwrap();
        assert_eq!(day.missing(), None);

        // Others can wait.
        let other = day.add_person("Tom Hale", "King", "Monarch").unwrap();
        assert_eq!(day.person(other).unwrap().place, None);
        assert_eq!(day.missing(), None);
        assert!(day.place_person(PersonId::new(), SPOT, None).is_err());
    }

    #[test]
    fn a_region_belongs_to_the_country_of_the_city_in_it() {
        let ground = |region| Ground {
            region: Some(region),
            ..GROUND
        };
        let mut day = Day::new(Date::FIRST);
        day.found_country("Aldoria", CountryColor::ALL[0]).unwrap();
        let aldoria = day.player.unwrap();
        assert_eq!(day.owner_of(5), None);
        day.found_city("Port Aldor", ground(5)).unwrap();
        day.found_city("Aldhaven", ground(9)).unwrap();
        assert_eq!(day.owner_of(5).unwrap().id, aldoria);
        assert_eq!(day.owner_of(6), None);
        let error = day.found_city("Aldville", ground(9)).unwrap_err();
        assert_eq!(error, "Aldhaven is in this region already.");

        // Nobody else can have a city there.
        day.found_country("Borduria", CountryColor::ALL[1]).unwrap();
        let borduria = day.player.unwrap();
        let error = day.found_city("Szohod", ground(5)).unwrap_err();
        assert_eq!(error, "This region belongs to Aldoria.");
        let person = day.add_person("Tom Hale", "King", "Monarch").unwrap();
        assert_eq!(day.place_person(person, SPOT, Some(5)), Err(error));
        assert_eq!(day.person(person).unwrap().place, None);
        day.place_person(person, SPOT, Some(6)).unwrap();
        day.found_city("Szohod", ground(6)).unwrap();
        assert_eq!(day.owner_of(6).unwrap().id, borduria);

        // There are maps without regions.
        let nowhere = Ground {
            region: None,
            ..GROUND
        };
        day.found_city("Niederdorf", nowhere).unwrap();
        let regions = |country| day.regions_of(country).collect::<Vec<_>>();
        assert_eq!(regions(aldoria), [5, 9]);
        assert_eq!(regions(borduria), [6]);

        // On another map, they can be in the same region.
        for city in &mut day.cities {
            city.region = Some(7);
        }
        assert_eq!(day.owner_of(7).unwrap().id, aldoria);
        assert_eq!(day.regions_of(borduria).count(), 0);
    }

    #[test]
    fn a_sawmill_belongs_to_whoever_owns_the_region() {
        let mut day = founded();
        let aldoria = day.player.unwrap();
        day.found_country("Borduria", CountryColor::ALL[1]).unwrap();
        let borduria = day.player.unwrap();
        // They can build one in a region of others, but then it isn't theirs.
        let region = GROUND.region.unwrap();
        let mill = day.build_sawmill(SPOT, 3.0, region).unwrap();
        let expected = (MillSize::Small, SPOT, region);
        let built = day.sawmills[0];
        assert_eq!((built.size, built.place(), built.region), expected);
        let before = day.clone();
        let error = day.build_sawmill(SPOT, 3.0, region).unwrap_err();
        assert_eq!(error, "There is a sawmill in this region already.");
        let error = day.upgrade_sawmill(mill).unwrap_err();
        assert_eq!(error, "This region belongs to Aldoria.");
        assert_eq!(day, before);

        day.choose_country(aldoria).unwrap();
        day.upgrade_sawmill(mill).unwrap();
        assert_eq!(day.sawmill(mill).unwrap().size, MillSize::Medium);
        // It goes with the region.
        day.assign_city(day.cities[0].id, borduria).unwrap();
        assert!(day.upgrade_sawmill(mill).is_err());
        day.choose_country(borduria).unwrap();
        day.upgrade_sawmill(mill).unwrap();
        assert_eq!(day.sawmill(mill).unwrap().size, MillSize::Large);
        assert!(day.upgrade_sawmill(mill).is_err());
        assert!(day.upgrade_sawmill(SawmillId::new()).is_err());

        // Where nobody lives, there can be one as well.
        let other = day.build_sawmill(SPOT, 3.0, region + 1).unwrap();
        day.upgrade_sawmill(other).unwrap();
        assert_eq!(day.next().sawmills, day.sawmills);
        let mut json = serde_json::to_value(&day).unwrap();
        assert_eq!(json["sawmills"][0]["size"], "large");
        assert_eq!(serde_json::from_value::<Day>(json.clone()).unwrap(), day);
        // Older files have none.
        json.as_object_mut().unwrap().remove("sawmills").unwrap();
        assert!(
            serde_json::from_value::<Day>(json)
                .unwrap()
                .sawmills
                .is_empty()
        );
    }

    #[test]
    fn the_player_can_lead_any_country() {
        let mut day = founded();
        let aldoria = day.player.unwrap();
        let [first, second] = [CountryColor::ALL[0], CountryColor::ALL[1]];
        let error = day.found_country(" aldoria", first).unwrap_err();
        assert_eq!(error, "There is already a country called Aldoria.");
        assert_eq!(day.countries.len(), 1);
        assert_eq!(day.free_colors()[0], first);
        day.found_country("Borduria", first).unwrap();
        assert_eq!(day.free_colors()[0], second);
        assert_eq!(day.missing(), None);

        day.found_city(
            "Szohod",
            Ground {
                region: None,
                ..GROUND
            },
        )
        .unwrap();
        day.cities[1].population = u32::MAX;
        let borduria = day.player.unwrap();
        day.choose_country(aldoria).unwrap();
        assert_eq!(day.leader().unwrap().name, "Mara Voss");
        assert_eq!(day.missing(), None);
        assert!(day.choose_country(CountryId::new()).is_err());
        assert_eq!(day.player, Some(aldoria));

        day.found_city(
            "Aldhaven",
            Ground {
                region: None,
                ..GROUND
            },
        )
        .unwrap();
        assert_eq!(day.population_of(aldoria), 20_000);
        assert_eq!(day.population_of(borduria), u64::from(u32::MAX));

        for (number, color) in CountryColor::ALL.into_iter().enumerate() {
            _ = day.found_country(&format!("Number {number}"), color);
        }
        assert_eq!(day.free_colors(), CountryColor::ALL);
    }

    #[test]
    fn cities_and_people_can_get_another_country() {
        let mut day = founded();
        let aldoria = day.player.unwrap();
        let (mara, city) = (day.people[0].id, day.cities[0].id);
        let tom = day.add_person("Tom Hale", "General", "Army").unwrap();
        day.found_country("Borduria", CountryColor::ALL[0]).unwrap();
        let borduria = day.player.unwrap();
        let region = GROUND.region.unwrap();

        day.assign_city(city, borduria).unwrap();
        assert_eq!(day.owner_of(region).unwrap().id, borduria);
        assert_eq!(day.population_of(aldoria), 0);
        assert_eq!(day.population_of(borduria), 10_000);

        // Whoever is there first leads the country.
        let leaders = |day: &mut Day| {
            [aldoria, borduria].map(|country| {
                day.choose_country(country).unwrap();
                day.leader().map(|it| it.id)
            })
        };
        assert_eq!(leaders(&mut day), [Some(mara), None]);
        day.assign_person(tom, borduria).unwrap();
        assert_eq!(leaders(&mut day), [Some(mara), Some(tom)]);
        day.assign_person(mara, borduria).unwrap();
        assert_eq!(leaders(&mut day), [None, Some(tom)]);
        assert_eq!(day.missing(), None);
        // They are there already.
        day.assign_person(tom, borduria).unwrap();
        assert_eq!(leaders(&mut day), [None, Some(tom)]);

        let before = day.clone();
        assert!(day.assign_city(city, CountryId::new()).is_err());
        assert!(day.assign_city(CityId::new(), aldoria).is_err());
        assert!(day.assign_person(tom, CountryId::new()).is_err());
        assert!(day.assign_person(PersonId::new(), aldoria).is_err());
        assert_eq!(day, before);
    }

    #[test]
    fn every_country_has_a_stock_that_stays() {
        let mut day = founded();
        assert_eq!(day.countries[0].stock, Stock::filled(100_000));
        day.countries[0].stock.iron = 40;
        assert_eq!(day.next().countries[0].stock.iron, 40);
        let text = serde_json::to_string(&day).unwrap();
        assert_eq!(serde_json::from_str::<Day>(&text).unwrap(), day);
        // Older files have none.
        let mut old = serde_json::to_value(&day).unwrap();
        old["countries"][0].as_object_mut().unwrap().remove("stock");
        let old: Day = serde_json::from_value(old).unwrap();
        assert_eq!(old.countries[0].stock, Stock::default());
    }

    #[test]
    fn people_can_share_a_type_of_title() {
        let mut day = founded();
        day.add_person("Tom Hale", "King", "monarch").unwrap();
        day.add_person("Ana Reis", "President", "Elected").unwrap();
        let names: Vec<_> = day.title_types.iter().map(|it| &it.name).collect();
        assert_eq!(names, ["Monarch", "Elected"]);
        assert_eq!(day.people[0].title_type, day.people[1].title_type);
        assert_eq!(day.leader().unwrap().name, "Mara Voss");
    }

    #[test]
    fn the_file_is_easy_to_understand() {
        let day = founded();
        let json = serde_json::to_value(&day).unwrap();
        assert_eq!(json["player"], json["countries"][0]["id"]);
        assert_eq!(json["people"][0]["country"], json["player"]);
        assert_eq!(
            json["people"][0]["title_type"],
            json["title_types"][0]["id"]
        );
        assert_eq!(json["cities"][0]["country"], json["player"]);
        assert_eq!(json["countries"][0]["color"], "#3e63dd");
        let text = serde_json::to_string(&day).unwrap();
        assert!(text.contains(r#""x":12.34,"y":56.78"#), "{text}");
        assert!(text.contains(r#""place":{"x":20.5,"y":60.25}"#), "{text}");
        assert_eq!(serde_json::from_str::<Day>(&text).unwrap(), day);
    }

    #[test]
    fn people_from_before_there_were_places_are_nowhere() {
        let mut day = founded();
        let mut json = serde_json::to_value(&day).unwrap();
        let person = json["people"][0].as_object_mut().unwrap();
        person.remove("place").unwrap();
        day.people[0].place = None;
        assert_eq!(serde_json::from_value::<Day>(json).unwrap(), day);
    }

    #[test]
    fn everything_goes_on_the_next_day() {
        let today = founded();
        let tomorrow = today.next();
        assert_eq!(tomorrow.date, today.date.next());
        let date = today.date;
        assert_eq!(Day { date, ..tomorrow }, today);
    }
}
