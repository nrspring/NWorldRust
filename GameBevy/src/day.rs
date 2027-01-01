//! The world of the game on a single day, as it is in the file of that day. What refers to
//! something else does so by its id.

use std::mem;

use bevy::math::Vec2;
use serde::{Deserialize, Serialize};
use world_view_bevy::{map::Mineral, roads::RoadKind};

use crate::{
    armies::Army,
    battle_saves::SavedBattle,
    calendar::Date,
    colors::CountryColor,
    factories::Making,
    forts::Shortage,
    ids::{
        ArmyId, BridgeId, BuildingId, CityId, CountryId, LabelId, PersonId, ShipId, TitleTypeId,
    },
    names::{self, LONG, SHORT},
    news::{Event, News},
    production::Work,
    rules::Rules,
    ships::Ship,
    stock::Stock,
    troops::Troop,
};

/// The version of these files. The game before this one had the first two.
pub const VERSION: u32 = 3;

/// How many people live in a new city. Like the next one, this is large while the game is being
/// made.
pub const SETTLERS: u32 = 10_000;

/// How many moves everybody gets for each day. Some troops get more or fewer, and `reach.rs` says
/// how far a move takes them.
pub const MOVES: f32 = 150.0;

const NO_COUNTRY: &str = "There is no such country.";
const NO_CITY: &str = "There is no such city.";
const NO_BUILDING: &str = "There is no such building.";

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
    /// Files from before there were troops and ships don't have these two.
    #[serde(default)]
    pub troops: Vec<Troop>,
    #[serde(default)]
    pub ships: Vec<Ship>,
    /// Files from before there were armies don't have this.
    #[serde(default)]
    pub armies: Vec<Army>,
    /// The regions that countries have without a city there.
    #[serde(default)]
    pub claims: Vec<Claim>,
    /// What the player has called regions, on land or at sea. Most have no name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub region_names: Vec<RegionName>,
    /// What the player has written on the map, for example next to a peak or a road.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<Label>,
    /// The battles that aren't over yet.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub battles: Vec<SavedBattle>,
    /// What all battles so far are called, the oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub battle_names: Vec<String>,
    /// Older files only have those that take something from the land, and the oldest ones only
    /// sawmills.
    #[serde(default, alias = "sawmills", alias = "extractors")]
    pub buildings: Vec<Building>,
    #[serde(default)]
    pub bridges: Vec<Bridge>,
    /// All pieces of roads and paths.
    #[serde(default)]
    pub roads: Vec<Road>,
    /// Tells how the map is divided into regions. Roads lead from one to the other, so they only
    /// mean something as long as this is the same. That is also so for claims and names.
    #[serde(default)]
    pub division: Option<u32>,
    /// What has happened on this day, the oldest first. Files from before there was a newsreel
    /// don't have this.
    #[serde(default)]
    pub newsreel: Vec<News>,
    /// This belongs to the program, and isn't in the file.
    #[serde(skip)]
    pub rules: Rules,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Country {
    pub id: CountryId,
    pub name: String,
    pub color: CountryColor,
    /// Files from before there were resources don't have this.
    #[serde(default, deserialize_with = "Stock::read")]
    pub stock: Stock,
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
    /// How many moves they have left today.
    #[serde(default = "all_moves")]
    pub moves: f32,
    /// The fort that they are in, if there is one. They aren't on the map then, and `place` is
    /// where they have gone in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fort: Option<BuildingId>,
    /// The army that they are in, if there is one. Then `place` is where that is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub army: Option<ArmyId>,
    /// The ship that they are on, if there is one. Then `place` is where they have got on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ship: Option<ShipId>,
}

fn all_moves() -> f32 {
    MOVES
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
    /// Whether it can't be resupplied (`shortage.rs`). Older files don't have this, and others call it
    /// a siege.
    #[serde(default, rename = "under_siege")]
    pub cut_off: bool,
}

impl City {
    pub fn place(&self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }
}

/// A region that belongs to a country because they said so.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Claim {
    pub region: u16,
    pub country: CountryId,
}

/// What a region is called.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RegionName {
    pub region: u16,
    pub name: String,
}

/// Something that the player has written on the map. It isn't about anything in the game, so it
/// stays there whatever happens around it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Label {
    pub id: LabelId,
    pub words: String,
    /// The middle of it, as a map position.
    pub place: Place,
    pub size: LabelSize,
}

/// How large a label is. The larger ones can also be seen from farther away.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LabelSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl LabelSize {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    pub fn name(self) -> &'static str {
        match self {
            Self::Small => "Small",
            Self::Medium => "Medium",
            Self::Large => "Large",
        }
    }
}

/// A building outside of the cities, such as a mine or a barracks. It doesn't say whose it is,
/// because it always belongs to whoever owns its region, no matter who has built it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Building {
    pub id: BuildingId,
    #[serde(default)]
    pub kind: BuildingKind,
    pub size: BuildingSize,
    /// Where it stands, as a map position.
    pub x: f32,
    pub y: f32,
    /// Where its front faces, as an angle clockwise from north.
    pub heading: f32,
    /// The region there, as the map has it. There is never more than one of each kind in it.
    pub region: u16,
    /// What it is making at the moment. Only those that train troops or build ships do that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<Work>,
    /// How many days ago it was new. `wear.rs` says how long it lasts.
    #[serde(default)]
    pub worn: u32,
    /// What an ironworks makes. The others don't have this.
    #[serde(default, skip_serializing_if = "Making::is_default")]
    pub making: Making,
    /// Of all buildings, only a fort can be without new supplies. Files call it a siege.
    #[serde(default, rename = "siege", skip_serializing_if = "Option::is_none")]
    pub shortage: Option<Shortage>,
    /// The cannons and the ammunition of a fort (`fort_store.rs`).
    #[serde(default, skip_serializing_if = "Stock::is_nothing")]
    pub store: Stock,
    /// Who holds a fort while the region around it belongs to a city of somebody else, because they
    /// have taken it in a battle, or have held out in it. Every other building belongs to whoever
    /// owns its region.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<CountryId>,
}

impl Building {
    pub fn place(&self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }
}

/// There is one for each resource that the land has, two that make something of those, one for each
/// kind of military units, and one where those are safe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildingKind {
    /// For a while, there were only these.
    #[default]
    Sawmill,
    Quarry,
    IronMine,
    SulphurMine,
    OilWell,
    /// These two are for what an army needs (`factories.rs`).
    PowderMill,
    Ironworks,
    /// For troops.
    Barracks,
    /// For everybody with cannons. In older files, it is for archers.
    #[serde(alias = "archery_range")]
    ArtilleryRange,
    /// For light and heavy cavalry.
    Stable,
    /// For warships and transports.
    Shipyard,
    /// `forts.rs` says who can be inside.
    Fort,
}

impl BuildingKind {
    pub const ALL: [Self; 12] = [
        Self::Sawmill,
        Self::Quarry,
        Self::IronMine,
        Self::SulphurMine,
        Self::OilWell,
        Self::PowderMill,
        Self::Ironworks,
        Self::Barracks,
        Self::ArtilleryRange,
        Self::Stable,
        Self::Shipyard,
        Self::Fort,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Sawmill => "Sawmill",
            Self::Quarry => "Quarry",
            Self::IronMine => "Iron mine",
            Self::SulphurMine => "Sulphur mine",
            Self::OilWell => "Oil well",
            Self::Barracks => "Barracks",
            Self::PowderMill => "Powder mill",
            Self::Ironworks => "Ironworks",
            Self::ArtilleryRange => "Artillery range",
            Self::Stable => "Stable",
            Self::Shipyard => "Shipyard",
            Self::Fort => "Fort",
        }
    }

    /// What it is called in the middle of a sentence.
    pub fn noun(self) -> String {
        self.name().to_lowercase()
    }

    /// The same for one of them, whichever that is.
    pub fn one(self) -> String {
        let article = match self {
            Self::Sawmill | Self::Quarry | Self::SulphurMine | Self::PowderMill => "a",
            Self::Barracks | Self::Stable | Self::Shipyard | Self::Fort => "a",
            Self::IronMine | Self::OilWell | Self::Ironworks | Self::ArtilleryRange => "an",
        };
        format!("{article} {}", self.noun())
    }

    /// All of them, at the beginning of a sentence.
    pub fn many(self) -> &'static str {
        match self {
            Self::Sawmill => "Sawmills",
            Self::Quarry => "Quarries",
            Self::IronMine => "Iron mines",
            Self::SulphurMine => "Sulphur mines",
            Self::OilWell => "Oil wells",
            Self::Barracks => "Barracks",
            Self::PowderMill => "Powder mills",
            Self::Ironworks => "Ironworks",
            Self::ArtilleryRange => "Artillery ranges",
            Self::Stable => "Stables",
            Self::Shipyard => "Shipyards",
            Self::Fort => "Forts",
        }
    }

    /// Whether it makes something out of what others take from the land.
    pub fn is_factory(self) -> bool {
        matches!(self, Self::PowderMill | Self::Ironworks)
    }

    /// Whether countries only have it in their own regions.
    fn needs_owner(self) -> bool {
        self.is_military() || self.is_factory()
    }

    /// Whether it is for military units.
    pub fn is_military(self) -> bool {
        match self {
            Self::Sawmill | Self::Quarry | Self::IronMine | Self::SulphurMine | Self::OilWell => {
                false
            }
            Self::PowderMill | Self::Ironworks => false,
            Self::Barracks | Self::ArtilleryRange | Self::Stable | Self::Shipyard | Self::Fort => {
                true
            }
        }
    }

    /// What it takes from the ground. Wood doesn't come from there.
    pub fn mineral(self) -> Option<Mineral> {
        match self {
            Self::Quarry => Some(Mineral::Stone),
            Self::IronMine => Some(Mineral::Iron),
            Self::SulphurMine => Some(Mineral::Sulphur),
            Self::OilWell => Some(Mineral::Oil),
            _ => None,
        }
    }

    /// The sizes that it can have. It has the first one when it is new.
    pub fn sizes(self) -> &'static [BuildingSize] {
        match self.needs_owner() {
            // There are no small models of these.
            true => &BuildingSize::ALL[1..],
            false => &BuildingSize::ALL,
        }
    }
}

/// How large a building is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildingSize {
    Small,
    Medium,
    Large,
}

impl BuildingSize {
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
    /// Where a roadblock is on it. As long as there is one, it is as if this piece wasn't there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roadblock: Option<Place>,
    /// How many days ago it was new. `wear.rs` says how long it lasts.
    #[serde(default)]
    pub worn: u32,
}

impl Road {
    pub fn new(kind: RoadKind, region: u16, ends: [RoadEnd; 2]) -> Self {
        Self {
            kind,
            region,
            ends,
            roadblock: None,
            worn: 0,
        }
    }

    /// Whether this is the same piece, no matter how worn it is or if there is a roadblock.
    pub fn is_same(&self, other: &Self) -> bool {
        let what = |road: &Self| (road.kind, road.region, road.ends);
        what(self) == what(other)
    }
}

/// What to call these. Among roads, a path counts as one too.
pub fn noun(roads: &[Road]) -> &'static str {
    match roads.iter().any(|it| it.kind == RoadKind::Paved) {
        true => "road",
        false => "path",
    }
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
            troops: Vec::new(),
            ships: Vec::new(),
            armies: Vec::new(),
            claims: Vec::new(),
            region_names: Vec::new(),
            labels: Vec::new(),
            battles: Vec::new(),
            battle_names: Vec::new(),
            buildings: Vec::new(),
            bridges: Vec::new(),
            roads: Vec::new(),
            division: None,
            newsreel: Vec::new(),
            rules: Rules::default(),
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

    pub fn building(&self, id: BuildingId) -> Option<&Building> {
        self.buildings.iter().find(|it| it.id == id)
    }

    /// The country that a region belongs to: the one with a city in it, or otherwise the one that
    /// has claimed it. If there are cities of two countries, because somebody has replaced the
    /// map, the older one counts.
    pub fn owner_of(&self, region: u16) -> Option<&Country> {
        let city = self.cities.iter().find(|it| it.region == Some(region));
        let claim = self.claims.iter().find(|it| it.region == region);
        let country = city.map(|it| it.country);
        self.country_by(country.or(claim.map(|it| it.country))?)
    }

    /// The country that a building belongs to.
    pub fn owner_of_building(&self, building: &Building) -> Option<&Country> {
        let holder = building.holder.and_then(|it| self.country_by(it));
        holder.or_else(|| self.owner_of(building.region))
    }

    /// Says why the player's country can't use a building, if that is so.
    pub fn check_owner(&self, building: &Building) -> Result<(), String> {
        let owner = self.owner_of_building(building);
        let Some(owner) = owner.filter(|it| Some(it.id) != self.player) else {
            return Ok(());
        };
        let what = match building.holder {
            Some(_) => building.kind.noun(),
            None => "region".into(),
        };
        Err(format!("This {what} belongs to {}.", owner.name))
    }

    /// What the player has called a region, if they have.
    pub fn region_name(&self, region: u16) -> Option<&str> {
        let named = self.region_names.iter().find(|it| it.region == region);
        named.map(|it| it.name.as_str())
    }

    /// All regions that belong to a country.
    pub fn regions_of(&self, country: CountryId) -> impl Iterator<Item = u16> {
        let regions = self.cities.iter().filter_map(|it| it.region);
        let regions = regions.chain(self.claims.iter().map(|it| it.region));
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

    /// Says why the player can't build another building of a kind in a region, if that is so.
    /// There is never more than one of each. Factories and those for military units have to be in
    /// a region of their own country, but it doesn't matter to the others whose it is. Somebody else has to
    /// find out whether the ground is right for it.
    pub fn check_building(&self, kind: BuildingKind, region: u16) -> Result<(), String> {
        if kind.needs_owner() {
            self.check_region(Some(region))?;
            if self.owner_of(region).is_none() {
                let what = kind.many();
                return Err(format!("{what} can only be built in your own regions."));
            }
        }
        let is_there = |it: &Building| it.kind == kind && it.region == region;
        match self.buildings.iter().any(is_there) {
            true => Err(format!("There is {} in this region already.", kind.one())),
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
        let stock = Stock::START;
        self.countries.push(Country {
            id,
            name,
            color,
            stock,
        });
        let news = News::new(Some(id), Event::CountryFounded);
        self.newsreel.push(news.about(id));
        self.choose_country(id)
    }

    /// Lets the player lead another country from now on.
    pub fn choose_country(&mut self, id: CountryId) -> Result<(), String> {
        self.country_by(id).ok_or(NO_COUNTRY)?;
        let before = self.player.replace(id);
        if let Some(from) = before.filter(|it| *it != id) {
            let news = News::new(Some(id), Event::PlayerChanged { from });
            self.newsreel.push(news.about(id));
        }
        Ok(())
    }

    /// Gives a country another color, for its flag and everything that belongs to it.
    pub fn recolor(&mut self, id: CountryId, color: CountryColor) -> Result<(), String> {
        let country = self.countries.iter_mut().find(|it| it.id == id);
        let country = country.ok_or(NO_COUNTRY)?;
        let from = mem::replace(&mut country.color, color);
        if from != color {
            let news = News::new(Some(id), Event::CountryRecolored { from, to: color });
            self.newsreel.push(news.about(id));
        }
        Ok(())
    }

    /// Gives a city to a country, and its region with it. A fort with troops of somebody else stays
    /// with them.
    pub fn assign_city(&mut self, id: CityId, country: CountryId) -> Result<(), String> {
        self.country_by(country).ok_or(NO_COUNTRY)?;
        let city = self.cities.iter_mut().find(|it| it.id == id);
        let city = city.ok_or(NO_CITY)?;
        let from = mem::replace(&mut city.country, country);
        // The troops of others in a fort there hold out, so it stays with them. One that the new
        // country holds already is like any other again.
        let region = city.region;
        let forts = self.buildings.iter_mut();
        for fort in forts.filter(|it| Some(it.region) == region && it.kind == BuildingKind::Fort) {
            let mut garrison = self.troops.iter().filter(|it| it.fort == Some(fort.id));
            let holder = fort.holder.or_else(|| garrison.next().map(|it| it.country));
            fort.holder = holder.filter(|it| *it != country);
        }
        let city = self.cities.iter().find(|it| it.id == id).ok_or(NO_CITY)?;
        if from != country {
            let name = city.name.clone();
            let news = News::new(Some(country), Event::CityChangedCountry { name, from });
            self.newsreel.push(news.about(id).in_region(city.region));
        }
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
            let from = mem::replace(&mut person.country, country);
            let name = person.name.clone();
            let news = News::new(Some(country), Event::PersonChangedCountry { name, from });
            self.newsreel.push(news.about(id));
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
        let event = Event::PersonJoined {
            name: name.clone(),
            title: title.clone(),
        };
        let news = News::new(Some(country), event);
        self.newsreel.push(news.about(id));
        self.people.push(Person {
            id,
            name,
            title,
            title_type,
            country,
            place: None,
            moves: MOVES,
            fort: None,
            army: None,
            ship: None,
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
        let person = person.ok_or("There is nobody to place.")?;
        person.place = Some(place.into());
        let name = person.name.clone();
        let news = News::new(Some(person.country), Event::PersonPlaced { name });
        self.newsreel.push(news.about(id).in_region(region));
        Ok(())
    }

    /// The title type with this name. Capital letters make no difference.
    fn title_type(&mut self, name: String) -> TitleTypeId {
        let is_same = |it: &&TitleType| it.name.to_lowercase() == name.to_lowercase();
        if let Some(known) = self.title_types.iter().find(is_same) {
            return known.id;
        }
        let id = TitleTypeId::new();
        let event = Event::TitleTypeAdded { name: name.clone() };
        let news = News::new(self.player, event);
        self.newsreel.push(news.about(id));
        self.title_types.push(TitleType { id, name });
        id
    }

    /// Founds a city of the player's country. From then on, its region belongs to them.
    pub fn found_city(&mut self, name: &str, ground: Ground) -> Result<CityId, String> {
        let country = self.country().ok_or("It needs a country first.")?.id;
        self.check_site(ground.region)?;
        let name = names::tidy(name, SHORT, "a name for your city")?;
        let id = CityId::new();
        let event = Event::CityFounded {
            name: name.clone(),
            population: SETTLERS,
        };
        let news = News::new(Some(country), event);
        self.newsreel.push(news.about(id).in_region(ground.region));
        // The region is theirs because of the city now.
        self.claims.retain(|it| Some(it.region) != ground.region);
        self.cities.push(City {
            id,
            name,
            country,
            x: ground.place.x,
            y: ground.place.y,
            region: ground.region,
            seed: ground.seed,
            population: SETTLERS,
            cut_off: false,
        });
        Ok(id)
    }

    /// Gives a region that belongs to nobody to the player's country.
    pub fn claim_region(&mut self, region: u16) -> Result<(), String> {
        let country = self.country().ok_or(NO_COUNTRY)?.id;
        if let Some(owner) = self.owner_of(region) {
            return Err(format!("This region belongs to {} already.", owner.name));
        }
        self.claims.push(Claim { region, country });
        let news = News::new(Some(country), Event::RegionClaimed);
        self.newsreel.push(news.in_region(Some(region)));
        Ok(())
    }

    /// Gives a region a name, or another one than before. It makes no difference whose region it
    /// is. Without any name, it is as if it never had one.
    pub fn name_region(&mut self, region: u16, typed: &str) -> Result<(), String> {
        let before = self.region_name(region).map(String::from);
        let name = match typed.trim() {
            "" if before.is_some() => None,
            _ => Some(names::tidy(typed, SHORT, "a name for the region")?),
        };
        if name == before {
            return Ok(());
        }
        if let Some(name) = &name {
            let mut others = self.region_names.iter().filter(|it| it.region != region);
            if others.any(|it| it.name.to_lowercase() == name.to_lowercase()) {
                return Err(format!("There is another region called {name} already."));
            }
        }
        self.region_names.retain(|it| it.region != region);
        let named = name.clone().map(|name| RegionName { region, name });
        self.region_names.extend(named);
        let news = News::new(self.player, Event::RegionNamed { name, before });
        self.newsreel.push(news.in_region(Some(region)));
        Ok(())
    }

    /// Writes something on the map, or changes the label with this `id`. That isn't news.
    pub fn write_label(
        &mut self,
        id: Option<LabelId>,
        typed: &str,
        place: Place,
        size: LabelSize,
    ) -> Result<(), String> {
        let words = names::tidy_label(typed)?;
        let label = Label {
            id: id.unwrap_or_else(LabelId::new),
            words,
            place,
            size,
        };
        match self.labels.iter_mut().find(|it| it.id == label.id) {
            Some(before) => *before = label,
            None if id.is_none() => self.labels.push(label),
            None => return Err("There is no such label.".into()),
        }
        Ok(())
    }

    pub fn remove_label(&mut self, id: LabelId) -> Result<(), String> {
        self.labels.retain(|it| it.id != id);
        Ok(())
    }

    /// Builds a building in its first size. It belongs to whoever owns the region.
    pub fn build(
        &mut self,
        kind: BuildingKind,
        place: Vec2,
        heading: f32,
        region: u16,
    ) -> Result<BuildingId, String> {
        self.check_building(kind, region)?;
        let id = BuildingId::new();
        let size = kind.sizes()[0];
        let news = News::new(self.player, Event::BuildingBuilt { kind, size });
        self.newsreel.push(news.about(id).in_region(Some(region)));
        self.buildings.push(Building {
            id,
            kind,
            size,
            x: place.x,
            y: place.y,
            heading,
            region,
            work: None,
            worn: 0,
            making: Making::default(),
            shortage: None,
            store: Stock::NOTHING,
            holder: None,
        });
        Ok(id)
    }

    /// Makes a building as large as the next size, unless it belongs to another country. It is new
    /// then.
    pub fn upgrade(&mut self, id: BuildingId) -> Result<(), String> {
        let Building {
            kind,
            size,
            region,
            shortage,
            ..
        } = *self.building(id).ok_or(NO_BUILDING)?;
        self.check_owner(self.building(id).ok_or(NO_BUILDING)?)?;
        self.check_peace(id)?;
        if shortage.is_some() {
            return Err("It can't be upgraded while it can't be resupplied.".into());
        }
        let next = size.next().ok_or("It is as large as it can get.")?;
        let news = News::new(self.player, Event::BuildingUpgraded { kind, size: next });
        self.newsreel.push(news.about(id).in_region(Some(region)));
        for building in self.buildings.iter_mut().filter(|it| it.id == id) {
            building.size = next;
            building.worn = 0;
        }
        Ok(())
    }

    /// Adds a bridge that doesn't lead to another country's region.
    pub fn build_bridge(&mut self, bridge: Bridge) -> Result<(), String> {
        for region in bridge.regions {
            self.check_region(Some(region))?;
        }
        self.bridges.push(bridge);
        let news = News::new(self.player, Event::BridgeBuilt);
        let region = Some(bridge.regions[0]);
        self.newsreel.push(news.about(bridge.id).in_region(region));
        Ok(())
    }

    /// Adds a piece of a road in a region that isn't another country's. It can take the place of
    /// one that was there before, such as a path that becomes a road.
    pub fn build_road(&mut self, road: Road, before: Option<Road>) -> Result<(), String> {
        self.check_region(Some(road.region))?;
        self.roads
            .retain(|it| !before.is_some_and(|before| before.is_same(it)));
        self.roads.push(road);
        let event = match before {
            Some(before) if before.kind != road.kind => Event::PathPaved,
            _ => Event::RoadBuilt { kind: road.kind },
        };
        self.report_road(road, event);
        Ok(())
    }

    /// Destroys a city of the player's country. The region around it stays with them, and so does
    /// everything else that is there. If there is only one country, it needs a city.
    pub fn destroy_city(&mut self, id: CityId) -> Result<(), String> {
        let city = self.city(id).ok_or(NO_CITY)?;
        let (name, country, region) = (&city.name, city.country, city.region);
        if let Some(owner) = self.country_by(country)
            && Some(country) != self.player
        {
            return Err(format!("{name} belongs to {}.", owner.name));
        }
        if self.countries.len() == 1 && self.cities.len() == 1 {
            return Err(format!(
                "{name} is your only city. Found another one first."
            ));
        }
        let event = Event::CityDestroyed {
            name: name.clone(),
            population: city.population,
        };
        let news = News::new(Some(country), event);
        self.newsreel.push(news.about(id).in_region(region));
        self.cities.retain(|it| it.id != id);
        if let Some(region) = region.filter(|it| self.owner_of(*it).is_none()) {
            // Without the city, the region goes to whoever holds a fort in it.
            let forts = self.buildings.iter_mut();
            let mut held = forts.filter(|it| it.region == region && it.holder.is_some());
            let holder = held.next().and_then(|it| it.holder.take());
            let country = holder.unwrap_or(country);
            self.claims.push(Claim { region, country });
        }
        Ok(())
    }

    /// Destroys a building, unless it belongs to another country. What it was busy with is lost.
    pub fn destroy_building(&mut self, id: BuildingId) -> Result<(), String> {
        let building = *self.building(id).ok_or(NO_BUILDING)?;
        let Building {
            kind, size, region, ..
        } = building;
        self.check_owner(&building)?;
        self.check_peace(id)?;
        self.buildings.retain(|it| it.id != id);
        let news = News::new(self.player, Event::BuildingDestroyed { kind, size });
        self.newsreel.push(news.about(id).in_region(Some(region)));
        self.report_unfinished(&building);
        Ok(())
    }

    /// Destroys a bridge, unless it leads to another country's region. All roads that end there go
    /// too, and so do these others that have no other way.
    pub fn destroy_bridge(&mut self, id: BridgeId, others: &[Road]) -> Result<(), String> {
        let bridge = self.bridges.iter().find(|it| it.id == id);
        let regions = bridge.ok_or("There is no such bridge.")?.regions;
        for region in regions {
            self.check_region(Some(region))?;
        }
        self.bridges.retain(|it| it.id != id);
        let count = self.roads.len();
        let ends_there = |it: &Road| it.ends.contains(&RoadEnd::Bridge(id));
        let is_other = |it: &Road| others.iter().any(|other| other.is_same(it));
        self.roads.retain(|it| !ends_there(it) && !is_other(it));
        let roads = count - self.roads.len();
        let news = News::new(self.player, Event::BridgeDestroyed { roads });
        let region = Some(regions[0]);
        self.newsreel.push(news.about(id).in_region(region));
        Ok(())
    }

    /// Destroys a piece of a road, unless it is in another country's region.
    pub fn destroy_road(&mut self, road: Road) -> Result<(), String> {
        self.check_region(Some(road.region))?;
        self.roads.retain(|it| !it.is_same(&road));
        self.report_road(road, Event::RoadDestroyed { kind: road.kind });
        Ok(())
    }

    /// Puts a roadblock on a piece of a road, or takes it away again if there is no place for one.
    /// Nobody can do that in another country's region.
    pub fn block_road(&mut self, road: Road, place: Option<Vec2>) -> Result<(), String> {
        self.check_region(Some(road.region))?;
        let piece = self.roads.iter_mut().find(|it| it.is_same(&road));
        piece.ok_or("There is no such road.")?.roadblock = place.map(Into::into);
        let kind = road.kind;
        let event = match place {
            Some(_) => Event::RoadBlocked { kind },
            None => Event::RoadOpened { kind },
        };
        self.report_road(road, event);
        Ok(())
    }

    /// Writes down what the player's country has done to a piece of a road. Those have no ids.
    fn report_road(&mut self, road: Road, event: Event) {
        let news = News::new(self.player, event);
        self.newsreel.push(news.in_region(Some(road.region)));
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::units::Unit;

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
    fn countries_can_claim_regions_that_nobody_has() {
        let mut day = founded();
        let aldoria = day.player.unwrap();
        let city_region = GROUND.region.unwrap();
        let regions = |day: &Day, country| day.regions_of(country).collect::<Vec<_>>();
        day.claim_region(5).unwrap();
        assert_eq!(day.owner_of(5).unwrap().id, aldoria);
        assert_eq!(regions(&day, aldoria), [city_region, 5]);
        for region in [5, city_region] {
            let error = day.claim_region(region).unwrap_err();
            assert_eq!(error, "This region belongs to Aldoria already.");
        }

        // It is as closed to others as one with a city.
        day.found_country("Borduria", CountryColor::ALL[1]).unwrap();
        let borduria = day.player.unwrap();
        let ground = Ground {
            region: Some(5),
            ..GROUND
        };
        assert!(day.claim_region(5).is_err());
        assert!(day.found_city("Szohod", ground).is_err());
        day.claim_region(6).unwrap();
        assert_eq!(regions(&day, borduria), [6]);

        // It goes with the city as soon as there is one.
        day.choose_country(aldoria).unwrap();
        assert!(day.found_city("", ground).is_err());
        assert_eq!(day.claims.len(), 2);
        let city = day.found_city("Aldhaven", ground).unwrap();
        assert_eq!(regions(&day, aldoria), [city_region, 5]);
        day.assign_city(city, borduria).unwrap();
        assert_eq!(regions(&day, aldoria), [city_region]);
        assert_eq!(regions(&day, borduria), [5, 6]);

        assert_eq!(day.next().claims, day.claims);
        let mut json = serde_json::to_value(&day).unwrap();
        assert_eq!(json["claims"][0]["region"], 6);
        assert_eq!(serde_json::from_value::<Day>(json.clone()).unwrap(), day);
        // Older files have none.
        json.as_object_mut().unwrap().remove("claims").unwrap();
        let old: Day = serde_json::from_value(json).unwrap();
        assert!(old.claims.is_empty());
        assert!(Day::new(Date::FIRST).claim_region(5).is_err());
    }

    #[test]
    fn the_region_of_a_city_stays_with_its_country() {
        let mut day = founded();
        let aldoria = day.player.unwrap();
        let first = day.cities[0].id;
        let error = day.destroy_city(first).unwrap_err();
        assert_eq!(
            error,
            "Port Aldor is your only city. Found another one first."
        );
        let ground = Ground {
            region: Some(5),
            ..GROUND
        };
        let second = day.found_city("Aldhaven", ground).unwrap();
        let quarry = day.build(BuildingKind::Quarry, SPOT, 3.0, 5);
        let quarry = quarry.unwrap();
        day.destroy_city(second).unwrap();
        assert_eq!((day.cities.len(), day.population_of(aldoria)), (1, 10_000));
        assert_eq!(day.owner_of(5).unwrap().id, aldoria);
        assert_eq!(day.buildings.len(), 1);
        assert!(day.destroy_city(second).is_err());

        // Others can't do any of that.
        day.found_country("Borduria", CountryColor::ALL[1]).unwrap();
        let before = day.clone();
        let error = day.destroy_city(first).unwrap_err();
        assert_eq!(error, "Port Aldor belongs to Aldoria.");
        let error = day.destroy_building(quarry).unwrap_err();
        assert_eq!(error, "This region belongs to Aldoria.");
        assert_eq!(day, before);
        // From now on, there is no need for a city.
        day.choose_country(aldoria).unwrap();
        day.destroy_building(quarry).unwrap();
        day.destroy_city(first).unwrap();
        assert!(day.cities.is_empty() && day.buildings.is_empty());
        assert_eq!(day.regions_of(aldoria).count(), 2);
        assert_eq!(day.missing(), None);
    }

    #[test]
    fn roads_go_with_the_bridge_that_they_need() {
        let mut day = founded();
        let region = GROUND.region.unwrap();
        let bridge = Bridge {
            id: BridgeId::new(),
            x: 50.0,
            y: 40.0,
            ahead: [1.0, 0.0],
            width: 4.0,
            reach: 2.5,
            regions: [region, 5],
        };
        let road = |region, end| Road::new(RoadKind::Path, region, [RoadEnd::Middle, end]);
        let over = RoadEnd::Bridge(bridge.id);
        let roads = [
            road(region, over),
            road(5, over),
            road(5, RoadEnd::Border(6)),
            road(5, RoadEnd::Border(7)),
        ];
        day.build_bridge(bridge).unwrap();
        for road in roads {
            day.build_road(road, None).unwrap();
        }
        let aldoria = day.player.unwrap();
        day.found_country("Borduria", CountryColor::ALL[1]).unwrap();
        let error = day.destroy_bridge(bridge.id, &[]).unwrap_err();
        assert_eq!(error, "This region belongs to Aldoria.");
        assert_eq!(day.destroy_road(roads[0]), Err(error));
        assert_eq!((day.bridges.len(), day.roads.len()), (1, 4));

        day.choose_country(aldoria).unwrap();
        day.destroy_bridge(bridge.id, &roads[2..3]).unwrap();
        assert!(day.bridges.is_empty());
        assert_eq!(day.roads, roads[3..]);
        day.destroy_road(roads[3]).unwrap();
        assert!(day.roads.is_empty());
        assert!(day.destroy_bridge(bridge.id, &[]).is_err());
    }

    #[test]
    fn roadblocks_come_and_go() {
        let mut day = founded();
        let region = GROUND.region.unwrap();
        let ends = [RoadEnd::Middle, RoadEnd::Border(5)];
        let road = Road::new(RoadKind::Path, region, ends);
        assert!(day.block_road(road, Some(SPOT)).is_err());
        day.build_road(road, None).unwrap();
        assert!(!serde_json::to_string(&day).unwrap().contains("roadblock"));
        day.block_road(road, Some(SPOT)).unwrap();
        let blocked = day.roads[0];
        assert_eq!(blocked.roadblock.map(Vec2::from), Some(SPOT));
        assert!(blocked.is_same(&road) && road.is_same(&blocked) && blocked != road);
        let paved = Road::new(RoadKind::Paved, region, ends);
        assert!(!blocked.is_same(&paved));
        let saved = serde_json::to_string(&day).unwrap();
        assert_eq!(serde_json::from_str::<Day>(&saved).unwrap(), day);

        // It is still there on the next day, and only its own country can take it away.
        let mut day = day.next();
        let aldoria = day.player.unwrap();
        day.found_country("Borduria", CountryColor::ALL[1]).unwrap();
        let error = day.block_road(blocked, None).unwrap_err();
        assert_eq!(error, "This region belongs to Aldoria.");
        day.choose_country(aldoria).unwrap();
        day.block_road(blocked, None).unwrap();
        assert_eq!(day.roads, [Road { worn: 1, ..road }]);
    }

    #[test]
    fn an_building_belongs_to_whoever_owns_the_region() {
        const KIND: BuildingKind = BuildingKind::IronMine;

        let mut day = founded();
        let aldoria = day.player.unwrap();
        day.found_country("Borduria", CountryColor::ALL[1]).unwrap();
        let borduria = day.player.unwrap();
        // They can build one in a region of others, but then it isn't theirs.
        let region = GROUND.region.unwrap();
        let mine = day.build(KIND, SPOT, 3.0, region).unwrap();
        let expected = (KIND, BuildingSize::Small, SPOT, region);
        let built = day.buildings[0];
        assert_eq!(
            (built.kind, built.size, built.place(), built.region),
            expected
        );
        let before = day.clone();
        let error = day.build(KIND, SPOT, 3.0, region).unwrap_err();
        assert_eq!(error, "There is an iron mine in this region already.");
        let error = day.upgrade(mine).unwrap_err();
        assert_eq!(error, "This region belongs to Aldoria.");
        assert_eq!(day, before);

        day.choose_country(aldoria).unwrap();
        day.upgrade(mine).unwrap();
        assert_eq!(day.building(mine).unwrap().size, BuildingSize::Medium);
        // It goes with the region.
        day.assign_city(day.cities[0].id, borduria).unwrap();
        assert!(day.upgrade(mine).is_err());
        day.choose_country(borduria).unwrap();
        day.upgrade(mine).unwrap();
        assert_eq!(day.building(mine).unwrap().size, BuildingSize::Large);
        assert!(day.upgrade(mine).is_err());
        assert!(day.upgrade(BuildingId::new()).is_err());

        // Where nobody lives, there can be one as well.
        let other = day.build(KIND, SPOT, 3.0, region + 1).unwrap();
        day.upgrade(other).unwrap();
        // One of another kind isn't in the way.
        for kind in BuildingKind::ALL.into_iter().filter(|it| *it != KIND) {
            day.build(kind, SPOT, 3.0, region).unwrap();
            assert!(day.check_building(kind, region).is_err());
        }
        let mut next = day.next();
        for building in &mut next.buildings {
            assert_eq!(mem::take(&mut building.worn), 1);
        }
        assert_eq!(next.buildings, day.buildings);
    }

    #[test]
    fn military_buildings_are_only_in_regions_of_their_own_country() {
        const KIND: BuildingKind = BuildingKind::Barracks;

        let mut day = founded();
        let aldoria = day.player.unwrap();
        let before = day.clone();
        let error = day.build(KIND, SPOT, 3.0, 5).unwrap_err();
        assert_eq!(error, "Barracks can only be built in your own regions.");
        assert_eq!(day, before);
        day.claim_region(5).unwrap();
        let barracks = day.build(KIND, SPOT, 3.0, 5).unwrap();
        let error = day.build(KIND, SPOT, 3.0, 5).unwrap_err();
        assert_eq!(error, "There is a barracks in this region already.");

        // There are no small ones.
        let size = |day: &Day| day.building(barracks).unwrap().size;
        assert_eq!(size(&day), BuildingSize::Medium);
        day.found_country("Borduria", CountryColor::ALL[1]).unwrap();
        for kind in BuildingKind::ALL.into_iter().filter(|it| it.needs_owner()) {
            let error = day.build(kind, SPOT, 3.0, 5).unwrap_err();
            assert_eq!(error, "This region belongs to Aldoria.");
        }
        assert!(day.upgrade(barracks).is_err());
        day.choose_country(aldoria).unwrap();
        day.upgrade(barracks).unwrap();
        assert_eq!(size(&day), BuildingSize::Large);
        assert!(day.upgrade(barracks).is_err());
    }

    #[test]
    fn older_files_have_other_names_for_them() {
        let mut day = founded();
        for kind in [BuildingKind::Sawmill, BuildingKind::OilWell] {
            day.build(kind, SPOT, 3.0, 5).unwrap();
        }
        let mut json = serde_json::to_value(&day).unwrap();
        let kinds = [0, 1].map(|it| json["buildings"][it]["kind"].clone());
        assert_eq!(kinds, ["sawmill", "oil_well"]);
        let read = |json: &serde_json::Value| serde_json::from_value::<Day>(json.clone()).unwrap();
        assert_eq!(read(&json), day);

        let content = json.as_object_mut().unwrap();
        let mut sawmills = content.remove("buildings").unwrap();
        // The oldest ones don't even have these.
        assert!(read(&json).buildings.is_empty());
        // For a while, there were others that take something from the land.
        json["extractors"] = sawmills.clone();
        assert_eq!(read(&json), day);
        json.as_object_mut().unwrap().remove("extractors");
        let sawmills_then = sawmills.as_array_mut().unwrap();
        sawmills_then.truncate(1);
        sawmills_then[0].as_object_mut().unwrap().remove("kind");
        json["sawmills"] = sawmills;
        assert_eq!(read(&json).buildings, day.buildings[..1]);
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
        assert_eq!(day.countries[0].stock, Stock::START);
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
    fn people_have_a_number_of_moves_for_each_day() {
        let mut day = founded();
        let (aldoria, mara) = (day.player.unwrap(), day.people[0].id);
        let there = Vec2::new(24.0, 61.0);
        day.move_unit(Unit::Person(mara), there, 0.0, Some(8), MOVES - 29.98)
            .unwrap();
        let person = day.person(mara).unwrap();
        assert_eq!((person.place, person.moves), (Some(there.into()), 30.0));

        let before = day.clone();
        let error = day
            .move_unit(Unit::Person(mara), SPOT, 0.0, None, 30.5)
            .unwrap_err();
        assert_eq!(error, "Mara Voss can't get that far today.");
        let tom = day.add_person("Tom Hale", "King", "Monarch").unwrap();
        // They aren't anywhere yet.
        assert!(
            day.move_unit(Unit::Person(tom), SPOT, 0.0, None, 1.0)
                .is_err()
        );
        let nobody = PersonId::new();
        assert!(
            day.move_unit(Unit::Person(nobody), SPOT, 0.0, None, 1.0)
                .is_err()
        );
        day.found_country("Borduria", CountryColor::ALL[0]).unwrap();
        let error = day
            .move_unit(Unit::Person(mara), SPOT, 0.0, None, 1.0)
            .unwrap_err();
        assert_eq!(error, "Only Aldoria can send Mara Voss somewhere.");
        assert_eq!(day.people[0], before.people[0]);

        // What is left is gone the next day.
        day.choose_country(aldoria).unwrap();
        let mut next = day.next();
        assert_eq!(next.person(mara).unwrap().moves, MOVES);
        next.move_unit(Unit::Person(mara), SPOT, 0.0, None, MOVES)
            .unwrap();
        assert_eq!(next.person(mara).unwrap().moves, 0.0);

        // In older files, everybody has all of them.
        let mut old = serde_json::to_value(&day).unwrap();
        let person = old["people"][0].as_object_mut().unwrap();
        person.remove("moves").unwrap();
        let old: Day = serde_json::from_value(old).unwrap();
        assert_eq!(old.people[0].moves, MOVES);
    }

    #[test]
    fn everything_goes_on_the_next_day() {
        // Without a city, nothing else happens.
        let mut today = founded();
        today.cities.clear();
        let tomorrow = today.next();
        assert_eq!(tomorrow.date, today.date.next());
        // The news of a day stays with it.
        assert_eq!(tomorrow.newsreel, [News::new(None, Event::DayBegan)]);
        let (date, newsreel) = (today.date, today.newsreel.clone());
        assert_eq!(
            Day {
                date,
                newsreel,
                ..tomorrow
            },
            today
        );
    }

    /// What the newsreel says about everything that has happened since it was this long.
    fn news_since(day: &Day, before: usize) -> Vec<String> {
        let news = day.newsreel[before..].iter();
        news.map(|it| it.headline(day)).collect()
    }

    #[test]
    fn everything_that_happens_is_in_the_newsreel() {
        let mut day = founded();
        let region = GROUND.region.unwrap();
        let aldoria = day.player.unwrap();
        let (mara, port) = (day.people[0].id, day.cities[0].id);
        assert_eq!(
            news_since(&day, 0),
            [
                "The nation of Aldoria is founded",
                "Monarch is a new type of title",
                "Queen Mara Voss joins Aldoria",
                "Aldoria founds Port Aldor, a city of 10,000 people",
                "Mara Voss arrives",
            ]
        );

        let mut count = day.newsreel.len();
        let mut expect = |day: &Day, expected: &[&str]| {
            assert_eq!(news_since(day, count), expected);
            count = day.newsreel.len();
        };
        day.claim_region(5).unwrap();
        expect(&day, &["Aldoria claims a region"]);
        assert_eq!(day.newsreel.last().unwrap().region, Some(5));
        let well = day.build(BuildingKind::OilWell, SPOT, 0.0, 5).unwrap();
        day.upgrade(well).unwrap();
        day.destroy_building(well).unwrap();
        expect(
            &day,
            &[
                "Aldoria builds an oil well",
                "Aldoria upgrades the oil well to medium",
                "Aldoria destroys the medium oil well",
            ],
        );
        day.move_unit(Unit::Person(mara), SPOT, 0.0, Some(5), 12.34)
            .unwrap();
        expect(&day, &["Mara Voss travels, using 13 moves"]);

        let bridge = Bridge {
            id: BridgeId::new(),
            x: 12.0,
            y: 34.0,
            ahead: [1.0, 0.0],
            width: 1.0,
            reach: 1.0,
            regions: [region, 5],
        };
        day.build_bridge(bridge).unwrap();
        let ends = [RoadEnd::Middle, RoadEnd::Bridge(bridge.id)];
        let path = Road::new(RoadKind::Path, region, ends);
        let road = Road::new(RoadKind::Paved, region, ends);
        day.build_road(path, None).unwrap();
        day.build_road(road, Some(path)).unwrap();
        day.block_road(road, Some(SPOT)).unwrap();
        let blocked = day.roads[0];
        day.block_road(blocked, None).unwrap();
        day.destroy_road(road).unwrap();
        day.build_road(path, None).unwrap();
        day.destroy_bridge(bridge.id, &[]).unwrap();
        expect(
            &day,
            &[
                "Aldoria builds a bridge",
                "Aldoria builds a path",
                "Aldoria paves a path",
                "Aldoria blocks a road",
                "Aldoria opens a road again",
                "Aldoria destroys a road",
                "Aldoria builds a path",
                "Aldoria destroys a bridge, and 1 road with it",
            ],
        );

        let color = CountryColor::ALL[1];
        day.found_country("Borduria", color).unwrap();
        let borduria = day.player.unwrap();
        day.choose_country(aldoria).unwrap();
        day.recolor(aldoria, CountryColor::ALL[2]).unwrap();
        day.assign_person(mara, borduria).unwrap();
        day.assign_city(port, borduria).unwrap();
        expect(
            &day,
            &[
                "The nation of Borduria is founded",
                "The player switches from Aldoria to Borduria",
                "The player switches from Borduria to Aldoria",
                "Aldoria changes its color",
                "Mara Voss leaves Aldoria for Borduria",
                "Port Aldor passes from Aldoria to Borduria",
            ],
        );

        // It isn't news when nothing is different, or when something isn't possible.
        day.choose_country(aldoria).unwrap();
        day.recolor(aldoria, CountryColor::ALL[2]).unwrap();
        day.assign_person(mara, borduria).unwrap();
        day.assign_city(port, borduria).unwrap();
        assert!(day.claim_region(region).is_err());
        assert!(day.destroy_city(port).is_err());
        assert!(day.build_road(road, None).is_err());
        expect(&day, &[]);
        day.choose_country(borduria).unwrap();
        day.destroy_city(port).unwrap();
        expect(
            &day,
            &[
                "The player switches from Aldoria to Borduria",
                "Borduria destroys Port Aldor, a city of 10,000 people",
            ],
        );
    }

    #[test]
    fn the_newsreel_is_easy_to_understand_for_other_programs() {
        let mut day = founded();
        let mine = day.build(BuildingKind::IronMine, SPOT, 0.0, 5).unwrap();
        day.newsreel.last_mut().unwrap().place = Some("west of Port Aldor".into());
        let mut json = serde_json::to_value(&day).unwrap();
        assert_eq!(serde_json::from_value::<Day>(json.clone()).unwrap(), day);
        let expected = serde_json::json!({
            "subject": mine,
            "country": day.player,
            "region": 5,
            "place": "west of Port Aldor",
            "type": "building_built",
            "kind": "iron_mine",
            "size": "small",
        });
        assert_eq!(json["newsreel"][5], expected);
        let expected = serde_json::json!({ "type": "day_began" });
        let next = serde_json::to_value(day.next()).unwrap();
        assert_eq!(next["newsreel"][0], expected);
        let expected = serde_json::json!({
            "subject": day.player,
            "country": day.player,
            "type": "population_grew",
            "people": 160,
        });
        assert_eq!(next["newsreel"][2], expected);

        // Older files have none.
        json.as_object_mut().unwrap().remove("newsreel").unwrap();
        let old: Day = serde_json::from_value(json).unwrap();
        assert!(old.newsreel.is_empty());
    }
}
