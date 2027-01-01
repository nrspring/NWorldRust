//! What has happened, as the newsreel tells it. Every day has a newsreel of its own, so all of them
//! together are the history of the game.
//!
//! In the saved game, each item has a type and the numbers and names that belong to it. The words
//! for that are made when somebody wants to read them. They still have to be right when what an
//! item is about has been destroyed, so everything that is needed for them is in the item, except
//! for the names of countries.

use bevy::math::Vec2;
use serde::{Deserialize, Serialize};
use world_view_bevy::{
    region::{RegionId, RegionKind},
    roads::RoadKind,
};

use crate::{
    arming::Cannons,
    battle_report::in_sentence,
    calendar::Date,
    colors::CountryColor,
    day::{BuildingKind, BuildingSize, City, Day},
    dialogs::grouped,
    ids::{CountryId, SomeId},
    ships::ShipKind,
    stock::Stock,
    trade,
    troops::TroopKind,
    wear::Worn,
};

/// Something that has happened.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct News {
    /// What it is about in the first place, if that has an id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<SomeId>,
    /// The country that has done it, or that it has happened to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<CountryId>,
    /// The region where it was, as the map has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<u16>,
    /// Where that is, such as "west of Port Aldor".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    #[serde(flatten)]
    pub event: Event,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    DayBegan,
    /// The taxes of a country, and what its buildings have delivered.
    IncomeCame {
        stock: Stock,
    },
    /// What its powder mills and ironworks have used and made.
    FactoriesWorked {
        used: Stock,
        made: Stock,
    },
    /// A unit has got ammunition, or several have.
    Resupplied {
        /// Who that is, for example "1st Army" or "3 units".
        name: String,
        stock: Stock,
    },
    /// What its troops and ships have got.
    UnitsPaid {
        coins: u64,
    },
    /// Members of a troop have left, because there weren't enough coins.
    TroopUnpaid {
        name: String,
        gone: u32,
        /// How many still are in it.
        members: u32,
    },
    /// The same for a whole ship.
    ShipUnpaid {
        name: String,
    },
    PopulationGrew {
        people: u32,
    },
    /// A city or a troop can't be resupplied from now on, or it can be again. Files still call that
    /// a siege.
    #[serde(rename = "siege_began")]
    SuppliesStopped {
        name: String,
        /// For example "with 500 light artillery" or "a city of 10,000 people".
        what: String,
    },
    #[serde(rename = "siege_lifted")]
    SuppliesResumed {
        name: String,
        what: String,
    },
    /// What a day without supplies has taken from a city, and how many people there still are.
    CityShrank {
        name: String,
        gone: u32,
        population: u32,
    },
    /// The same for a troop.
    TroopShrank {
        name: String,
        gone: u32,
        members: u32,
    },
    #[serde(rename = "fort_besieged")]
    FortCutOff {
        size: BuildingSize,
    },
    #[serde(rename = "fort_relieved")]
    FortResupplied {
        size: BuildingSize,
    },
    /// The player has changed what is in the store of a fort. This is all of it.
    FortStored {
        size: BuildingSize,
        stock: Stock,
    },
    /// A troop has taken ammunition from the fort that it is in, or given it some. It has so many
    /// rounds now.
    RoundsShared {
        name: String,
        rounds: u32,
    },
    /// Artillery has exchanged cannons with the fort that it is in. These are all that it has now.
    CannonsShared {
        name: String,
        cannons: Cannons,
    },
    /// A country has taken a fort in a battle. It takes the region with it, unless a city keeps that.
    FortTaken {
        size: BuildingSize,
        from: Option<CountryId>,
    },
    /// Nobody is left in a fort after a battle, but it stays with its country.
    FortFell {
        size: BuildingSize,
    },
    /// Nothing is left for those inside.
    FortStarved {
        size: BuildingSize,
    },
    /// Somebody has gone into a fort.
    FortEntered {
        name: String,
        /// For example "Queen" or "with 500 light artillery".
        what: String,
    },
    FortLeft {
        name: String,
    },
    /// They had to come out, because the fort is gone or belongs to others now.
    FortLost {
        name: String,
    },
    /// Somebody has got on a transport.
    ShipBoarded {
        name: String,
        /// For example "Queen" or "with 500 light artillery".
        what: String,
        ship: String,
    },
    /// They have landed again.
    ShipLeft {
        name: String,
        ship: String,
    },
    /// They had to get off, because the ship is gone or belongs to others now.
    ShipDenied {
        name: String,
    },
    /// The player has changed the cannons that a transport carries. These are all of them.
    CannonsLoaded {
        name: String,
        cannons: Cannons,
    },
    /// Somebody is the first one in a new army.
    ArmyFormed {
        name: String,
        first: String,
    },
    /// Somebody else has gone into it.
    ArmyJoined {
        name: String,
        /// For example "Queen" or "with 500 light artillery".
        what: String,
        army: String,
    },
    ArmyLeft {
        name: String,
        army: String,
    },
    /// A cheat has brought a whole army.
    ArmyDropped {
        name: String,
        /// For example "1,200 people in 3 units".
        what: String,
    },
    /// The same for a whole fleet.
    FleetDropped {
        ships: usize,
    },
    /// Nobody is in it anymore.
    ArmyEnded {
        name: String,
    },
    CountryFounded,
    CountryRecolored {
        from: CountryColor,
        to: CountryColor,
    },
    /// Two countries have given each other something. One of the two can be nothing.
    Traded {
        with: CountryId,
        gives: Stock,
        gets: Stock,
    },
    /// The player leads the country now.
    PlayerChanged {
        from: CountryId,
    },
    RegionClaimed,
    /// A region has got a name, or another one than before, or it has none anymore.
    RegionNamed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<String>,
    },
    BattleBegan,
    /// The country is the one that has won, if there is one.
    BattleEnded {
        /// It only has a name if somebody has fought.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default)]
        rounds: u32,
    },
    /// So many people of a country were killed in it, or have surrendered.
    BattleLosses {
        people: u32,
        /// How many of them have surrendered.
        #[serde(default)]
        surrendered: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// A ship of a country was sunk in a battle.
    ShipSunk {
        name: String,
        kind: ShipKind,
        /// How many people were on board, if it is a transport.
        #[serde(default)]
        people: u32,
    },
    /// Somebody was on a ship that was sunk.
    PersonDrowned {
        name: String,
        ship: String,
    },
    /// A shipyard begins to repair a ship, and is done with that.
    MendingBegan {
        name: String,
    },
    ShipMended {
        name: String,
    },
    /// The ship isn't near a shipyard of its country anymore.
    MendingStopped {
        name: String,
    },
    TitleTypeAdded {
        name: String,
    },
    PersonJoined {
        name: String,
        title: String,
    },
    /// They have come to the map.
    PersonPlaced {
        name: String,
    },
    PersonMoved {
        name: String,
        moves: f32,
    },
    PersonChangedCountry {
        name: String,
        from: CountryId,
    },
    /// A city has raised one.
    MilitiaRaised {
        city: String,
        members: u32,
    },
    TrainingBegan {
        name: String,
        members: u32,
        /// What they are going to be.
        kind: TroopKind,
        days: u32,
    },
    TrainingEnded {
        name: String,
        members: u32,
        kind: TroopKind,
    },
    /// The building where they were trained is gone.
    TrainingStopped {
        name: String,
    },
    ShipBegan {
        kind: ShipKind,
        days: u32,
    },
    ShipLaunched {
        name: String,
        kind: ShipKind,
    },
    /// The shipyard is gone before the ship was done.
    ShipLost {
        kind: ShipKind,
    },
    TroopMoved {
        name: String,
        moves: f32,
    },
    ShipMoved {
        name: String,
        moves: f32,
    },
    /// A troop or a ship.
    UnitChangedCountry {
        name: String,
        from: CountryId,
    },
    TroopDisbanded {
        name: String,
        /// For example "500 light artillery".
        what: String,
    },
    ShipScrapped {
        name: String,
    },
    /// The player has changed the cannons of a ship or a fleet. These are all that it has now.
    ShipArmed {
        name: String,
        cannons: Cannons,
    },
    CityFounded {
        name: String,
        population: u32,
    },
    CityChangedCountry {
        name: String,
        from: CountryId,
    },
    CityDestroyed {
        name: String,
        population: u32,
    },
    BuildingBuilt {
        kind: BuildingKind,
        size: BuildingSize,
    },
    BuildingUpgraded {
        kind: BuildingKind,
        /// The new one.
        size: BuildingSize,
    },
    BuildingDestroyed {
        kind: BuildingKind,
        size: BuildingSize,
    },
    /// Nothing gets from there to a city anymore.
    BuildingOffline {
        kind: BuildingKind,
    },
    BuildingOnline {
        kind: BuildingKind,
    },
    /// It does nothing until somebody repairs it.
    BuildingWorn {
        kind: BuildingKind,
    },
    BuildingRepaired {
        kind: BuildingKind,
    },
    /// Nobody gets anything over it until somebody repairs it.
    RoadWorn {
        kind: RoadKind,
    },
    /// Everything that a country had to repair.
    EverythingRepaired {
        what: Worn,
    },
    RoadBuilt {
        kind: RoadKind,
    },
    /// A path has become a road.
    PathPaved,
    RoadBlocked {
        kind: RoadKind,
    },
    /// The roadblock is gone.
    RoadOpened {
        kind: RoadKind,
    },
    RoadDestroyed {
        kind: RoadKind,
    },
    BridgeBuilt,
    BridgeDestroyed {
        /// How many roads and paths have gone with it.
        roads: usize,
    },
    /// Somebody has replaced the map, so all of this is gone.
    LandChanged {
        buildings: usize,
        bridges: usize,
        roads: usize,
        claims: usize,
        #[serde(default)]
        names: usize,
        /// Troops and ships.
        #[serde(default)]
        units: usize,
    },
}

impl News {
    pub fn new(country: Option<CountryId>, event: Event) -> Self {
        Self {
            subject: None,
            country,
            region: None,
            place: None,
            event,
        }
    }

    pub fn about(self, subject: impl Into<SomeId>) -> Self {
        Self {
            subject: Some(subject.into()),
            ..self
        }
    }

    pub fn in_region(self, region: Option<u16>) -> Self {
        Self { region, ..self }
    }

    /// What the newsreel says. The day is the one that this is from.
    pub fn headline(&self, day: &Day) -> String {
        let name_of = |id: Option<CountryId>| {
            let country = id.and_then(|it| day.country_by(it));
            country.map_or("Somebody", |it| &it.name)
        };
        let country = name_of(self.country);
        let place = self.place.as_ref();
        let place = place.map_or(String::new(), |it| format!(" {it}"));
        let small = |size: &BuildingSize| size.name().to_lowercase();
        match &self.event {
            Event::DayBegan => format!("{} begins", new_day(day.date)),
            Event::IncomeCame { stock } => format!("{country} takes in {}", stock.in_words()),
            Event::FactoriesWorked { used, made } => {
                format!(
                    "{country} turns {} into {}",
                    used.in_words(),
                    made.in_words()
                )
            }
            Event::Resupplied { name, stock } => {
                format!("{country} supplies {name} with {}", stock.in_words())
            }
            Event::UnitsPaid { coins } => {
                let coins = grouped(*coins);
                format!("{country} pays {coins} coins for its troops and ships")
            }
            Event::TroopUnpaid {
                name, members: 0, ..
            } => format!("{name} leaves {country}, because there is no pay"),
            Event::TroopUnpaid { name, gone, .. } => {
                let gone = grouped((*gone).into());
                format!("{name} loses {gone} of its members, because there is no pay")
            }
            Event::ShipUnpaid { name } => {
                format!("{country} loses {name}, because there is no pay for its crew")
            }
            Event::PopulationGrew { people } => {
                let people = grouped((*people).into());
                format!("The population of {country} grows by {people}")
            }
            Event::SuppliesStopped { name, what } => {
                format!("{name}, {what}, can't be resupplied anymore")
            }
            Event::SuppliesResumed { name, what } => {
                format!("{name}, {what}, can be resupplied again")
            }
            Event::CityShrank {
                name,
                gone,
                population,
            } => {
                let (gone, left) = (people(*gone), grouped((*population).into()));
                format!("{name}, without supplies, loses {gone} and falls to {left}")
            }
            Event::TroopShrank {
                name,
                gone,
                members,
            } => {
                let gone = match gone {
                    1 => "1 member".into(),
                    _ => format!("{} members", grouped((*gone).into())),
                };
                let left = grouped((*members).into());
                format!("{name}, without supplies, loses {gone} and falls to {left}")
            }
            Event::FortCutOff { size } => {
                format!(
                    "The {} fort{place} can't be resupplied anymore",
                    small(size)
                )
            }
            Event::FortResupplied { size } => {
                format!("The {} fort{place} can be resupplied again", small(size))
            }
            Event::FortStored { size, stock } if stock.is_nothing() => {
                format!(
                    "{country} empties the store of the {} fort{place}",
                    small(size)
                )
            }
            Event::FortStored { size, stock } => {
                let (size, stock) = (small(size), stock.in_words());
                format!("{country} equips the {size} fort{place} with {stock}")
            }
            Event::RoundsShared { name, rounds: 0 } => {
                format!("{name} gives all of its ammunition to the fort{place}")
            }
            Event::RoundsShared { name, rounds } => {
                let rounds = counted(*rounds as usize, "round");
                format!("{name} now has {rounds}, with the store of the fort{place}")
            }
            Event::CannonsShared { name, cannons } if cannons.is_empty() => {
                format!("{name} leaves all of its cannons to the fort{place}")
            }
            Event::CannonsShared { name, cannons } => {
                let cannons = cannons.in_words();
                format!("{name} now has {cannons}, after an exchange with the fort{place}")
            }
            Event::FortTaken { size, from } => {
                let (size, from) = (small(size), name_of(*from));
                format!("{country} takes the {size} fort{place} from {from}")
            }
            Event::FortFell { size } => {
                format!(
                    "{country} has nobody left in the {} fort{place}",
                    small(size)
                )
            }
            Event::FortStarved { size } => {
                let size = small(size);
                format!("The {size} fort{place} has no supplies left")
            }
            Event::FortEntered { name, what } => {
                format!("{name}, {what}, goes into the fort{place}")
            }
            Event::FortLeft { name } => format!("{name} comes out of the fort{place}"),
            Event::FortLost { name } => format!("{name} has to leave the fort{place}"),
            Event::ShipBoarded { name, what, ship } => format!("{name}, {what}, gets on {ship}"),
            Event::ShipLeft { name, ship } => format!("{name} lands{place} from {ship}"),
            Event::ShipDenied { name } => format!("{name} has to leave the ship"),
            Event::CannonsLoaded { name, cannons } if cannons.is_empty() => {
                format!("{country} unloads all cannons from {name}")
            }
            Event::CannonsLoaded { name, cannons } => {
                format!("{country} loads {} on {name}", cannons.in_words())
            }
            Event::ArmyFormed { name, first } => {
                format!("{country} forms {name} with {first}{place}")
            }
            Event::ArmyJoined { name, what, army } => format!("{name}, {what}, joins {army}"),
            Event::ArmyLeft { name, army } => format!("{name} leaves {army}"),
            Event::ArmyDropped { name, what } => {
                format!("{name}, {what}, appears out of nowhere{place}")
            }
            Event::FleetDropped { ships } => {
                let ships = counted(*ships, "ship");
                format!("A fleet of {country}, {ships}, appears out of nowhere{place}")
            }
            Event::ArmyEnded { name } => format!("{name} breaks up"),
            Event::CountryFounded => format!("The nation of {country} is founded"),
            Event::CountryRecolored { .. } => format!("{country} changes its color"),
            Event::Traded { with, gives, gets } => {
                trade::in_words(country, name_of(Some(*with)), gives, gets)
            }
            Event::PlayerChanged { from } => {
                let from = name_of(Some(*from));
                format!("The player switches from {from} to {country}")
            }
            // A place that is in something is in a region with a name.
            Event::RegionClaimed => match place.strip_prefix(" in ") {
                Some(name) => format!("{country} claims {name}"),
                None => format!("{country} claims a region{place}"),
            },
            Event::RegionNamed { name, before } => {
                let kind = self.region.and_then(RegionId::from_raw).map(|it| it.kind());
                let what = match (before, kind) {
                    (Some(before), _) => capitalized(&in_sentence(before)),
                    (None, Some(RegionKind::Mountains)) => "A mountain range".into(),
                    (None, Some(RegionKind::DeepWater | RegionKind::ShallowWater)) => {
                        "A part of the sea".into()
                    }
                    (None, _) => format!("The region{place}"),
                };
                match name {
                    Some(name) => format!("{what} is now called {}", in_sentence(name)),
                    None => format!("{what} has no name anymore"),
                }
            }
            Event::BattleBegan => format!("A battle begins{place}"),
            Event::BattleEnded { name: None, .. } => format!("The battle{place} is over"),
            Event::BattleEnded {
                name: Some(name),
                rounds,
            } => {
                let (name, rounds) = (in_sentence(name), counted(*rounds as usize, "round"));
                match self.country {
                    Some(_) => format!("{country} wins {name} after {rounds}"),
                    None => {
                        let name = capitalized(&name);
                        format!("{name} ends without a winner after {rounds}")
                    }
                }
            }
            Event::BattleLosses {
                people: lost,
                surrendered,
                name,
            } => {
                let battle = match name {
                    Some(name) => in_sentence(name),
                    None => format!("the battle{place}"),
                };
                let lost = people(*lost);
                match surrendered {
                    0 => format!("{country} loses {lost} in {battle}"),
                    _ => {
                        let surrendered = grouped((*surrendered).into());
                        format!("{country} loses {lost} in {battle}: {surrendered} surrendered")
                    }
                }
            }
            Event::ShipSunk {
                name,
                kind,
                people: 0,
            } => format!(
                "{country} loses {name}, a {}, which is sunk{place}",
                kind.noun()
            ),
            Event::ShipSunk {
                name,
                kind,
                people: lost,
            } => {
                let (kind, lost) = (kind.noun(), people(*lost));
                format!(
                    "{country} loses {name}, a {kind} with {lost} on board, which is sunk{place}"
                )
            }
            Event::PersonDrowned { name, ship } => format!("{name} goes down with {ship}"),
            Event::MendingBegan { name } => format!("A shipyard begins to repair {name}"),
            Event::ShipMended { name } => format!("{name} is as good as new again"),
            Event::MendingStopped { name } => {
                format!("No shipyard can repair {name} where it is now")
            }
            Event::TitleTypeAdded { name } => format!("{name} is a new type of title"),
            Event::PersonJoined { name, title } => format!("{title} {name} joins {country}"),
            Event::PersonPlaced { name } => format!("{name} arrives{place}"),
            Event::PersonMoved { name, moves } => moved(name, "travels", &place, *moves),
            Event::TroopMoved { name, moves } => moved(name, "marches", &place, *moves),
            Event::ShipMoved { name, moves } => moved(name, "sails", &place, *moves),
            Event::PersonChangedCountry { name, from } => {
                format!("{name} leaves {} for {country}", name_of(Some(*from)))
            }
            Event::MilitiaRaised { city, members } => {
                let people = people(*members);
                format!("{country} raises a militia of {people} in {city}")
            }
            Event::TrainingBegan {
                name,
                members,
                kind,
                days,
            } => {
                let (members, kind) = (grouped((*members).into()), kind.noun());
                let days = counted(*days as usize, "day");
                format!("{name} begins {days} of training{place}, to become {members} {kind}")
            }
            Event::TrainingEnded {
                name,
                members,
                kind,
            } => {
                let (members, kind) = (grouped((*members).into()), kind.noun());
                format!("The training of {name}{place} is over: {members} {kind} are ready")
            }
            Event::TrainingStopped { name } => format!("The training of {name}{place} ends early"),
            Event::ShipBegan { kind, days } => {
                let (kind, days) = (kind.noun(), counted(*days as usize, "day"));
                format!("{country} begins to build a {kind}{place}, which takes {days}")
            }
            Event::ShipLaunched { kind, .. } => {
                format!("{country} launches a {}{place}", kind.noun())
            }
            Event::ShipLost { kind } => {
                format!("An unfinished {}{place} is lost", kind.noun())
            }
            Event::UnitChangedCountry { name, from } => {
                format!("{name} passes from {} to {country}", name_of(Some(*from)))
            }
            Event::TroopDisbanded { name, what } => {
                format!("{country} disbands {name}, with {what}")
            }
            Event::ShipScrapped { name } => format!("{country} scraps {name}"),
            Event::ShipArmed { name, cannons } if cannons.is_empty() => {
                format!("{country} takes all cannons off {name}")
            }
            Event::ShipArmed { name, cannons } => {
                format!("{country} arms {name} with {}", cannons.in_words())
            }
            Event::CityFounded { name, population } => {
                format!("{country} founds {name}, {}", city_of(*population))
            }
            Event::CityChangedCountry { name, from } => {
                format!("{name} passes from {} to {country}", name_of(Some(*from)))
            }
            Event::CityDestroyed { name, population } => {
                format!("{country} destroys {name}, {}", city_of(*population))
            }
            Event::BuildingBuilt { kind, .. } => format!("{country} builds {}{place}", kind.one()),
            Event::BuildingUpgraded { kind, size } => {
                let size = small(size);
                format!("{country} upgrades the {}{place} to {size}", kind.noun())
            }
            Event::BuildingDestroyed { kind, size } => {
                let size = small(size);
                format!("{country} destroys the {size} {}{place}", kind.noun())
            }
            Event::BuildingOffline { kind } => format!("The {}{place} goes offline", kind.noun()),
            Event::BuildingOnline { kind } => format!("The {}{place} is online", kind.noun()),
            Event::BuildingWorn { kind } => format!("The {}{place} is worn out", kind.noun()),
            Event::BuildingRepaired { kind } => {
                format!("{country} repairs the {}{place}", kind.noun())
            }
            Event::RoadWorn { kind } => format!("A {}{place} is worn out", noun(*kind)),
            Event::EverythingRepaired { what } => {
                format!("{country} repairs {}", what.in_words())
            }
            Event::RoadBuilt { kind } => format!("{country} builds a {}{place}", noun(*kind)),
            Event::PathPaved => format!("{country} paves a path{place}"),
            Event::RoadBlocked { kind } => format!("{country} blocks a {}{place}", noun(*kind)),
            Event::RoadOpened { kind } => {
                format!("{country} opens a {}{place} again", noun(*kind))
            }
            Event::RoadDestroyed { kind } => format!("{country} destroys a {}{place}", noun(*kind)),
            Event::BridgeBuilt => format!("{country} builds a bridge{place}"),
            Event::BridgeDestroyed { roads: 0 } => format!("{country} destroys a bridge{place}"),
            Event::BridgeDestroyed { roads } => {
                let roads = counted(*roads, "road");
                format!("{country} destroys a bridge{place}, and {roads} with it")
            }
            Event::LandChanged {
                buildings,
                bridges,
                roads,
                claims,
                names,
                units,
            } => {
                let gone = [
                    (*buildings, "building"),
                    (*bridges, "bridge"),
                    (*roads, "road"),
                    (*claims, "claimed region"),
                    (*names, "region name"),
                    (*units, "unit"),
                ];
                let gone = gone.into_iter().filter(|it| it.0 > 0);
                let gone: Vec<_> = gone.map(|(count, noun)| counted(count, noun)).collect();
                format!("The land isn't the same anymore. Lost: {}", gone.join(", "))
            }
        }
    }
}

/// Says that a unit has gone somewhere. There is no `place` if it is out on the water.
fn moved(name: &str, goes: &str, place: &str, moves: f32) -> String {
    let moves = counted(moves.ceil() as usize, "move");
    match place.is_empty() {
        true => format!("{name} {goes}, using {moves}"),
        false => format!("{name} {goes} to a place{place}, using {moves}"),
    }
}

fn capitalized(words: &str) -> String {
    let mut letters = words.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

/// Only what is new about a day.
fn new_day(Date { year, month, day }: Date) -> String {
    match (month, day) {
        (1, 1) => format!("Year {year}"),
        (_, 1) => format!("Month {month}"),
        _ => format!("Day {day}"),
    }
}

pub fn city_of(population: u32) -> String {
    format!("a city of {}", people(population))
}

fn noun(kind: RoadKind) -> &'static str {
    match kind {
        RoadKind::Path => "path",
        RoadKind::Paved => "road",
    }
}

/// How many people there are, in words.
pub fn people(count: u32) -> String {
    match count {
        1 => "1 person".into(),
        _ => format!("{} people", grouped(count.into())),
    }
}

/// How many there are of something, for example "1 day" or "3 days".
pub fn counted(count: usize, noun: &str) -> String {
    match count {
        1 => format!("1 {noun}"),
        _ => format!("{} {noun}s", grouped(count as u64)),
    }
}

/// Where a region is, in a way that is easy to understand: by its own name if the player has given
/// it one, or otherwise by the closest city. `middle` is the middle of the region.
pub fn place_name(day: &Day, region: u16, middle: Vec2) -> Option<String> {
    match day.region_name(region) {
        Some(name) => Some(format!("in {}", in_sentence(name))),
        None => place_by_city(&day.cities, region, middle),
    }
}

/// The same without its own name: near the city in it, or in some direction from the closest one.
pub fn place_by_city(cities: &[City], region: u16, middle: Vec2) -> Option<String> {
    if let Some(city) = cities.iter().find(|it| it.region == Some(region)) {
        return Some(format!("near {}", city.name));
    }
    let closest = closest_city(cities, region, middle)?;
    let direction = direction(middle - closest.place());
    Some(format!("{direction} of {}", closest.name))
}

/// The city in a region, or else the one that is closest to its middle.
pub fn closest_city(cities: &[City], region: u16, middle: Vec2) -> Option<&City> {
    let distance = |it: &City| match it.region == Some(region) {
        true => 0.0,
        false => it.place().distance(middle),
    };
    let cities = cities.iter();
    cities.min_by(|a, b| distance(a).total_cmp(&distance(b)))
}

/// South is where `y` is larger.
fn direction(way: Vec2) -> &'static str {
    const NAMES: [&str; 8] = [
        "east",
        "southeast",
        "south",
        "southwest",
        "west",
        "northwest",
        "north",
        "northeast",
    ];
    let eighths = way.to_angle() / std::f32::consts::FRAC_PI_4;
    NAMES[eighths.round().rem_euclid(8.0) as usize % 8]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::day::tests::{GROUND, founded};

    #[test]
    fn places_have_names_that_people_understand() {
        let day = founded();
        let city = &day.cities[0];
        let region = GROUND.region.unwrap();
        let name = |region, way: Vec2| place_by_city(&day.cities, region, city.place() + way);
        assert_eq!(name(region, Vec2::X).unwrap(), "near Port Aldor");
        for (way, expected) in [
            ([5.0, 0.0], "east"),
            ([5.0, 1.0], "east"),
            ([5.0, 5.0], "southeast"),
            ([0.0, 5.0], "south"),
            ([-5.0, 4.0], "southwest"),
            ([-5.0, 0.1], "west"),
            ([-5.0, -0.1], "west"),
            ([-5.0, -4.0], "northwest"),
            ([1.0, -5.0], "north"),
            ([4.0, -5.0], "northeast"),
        ] {
            let name = name(region + 1, way.into()).unwrap();
            assert_eq!(name, format!("{expected} of Port Aldor"));
        }
        assert_eq!(place_by_city(&[], region, Vec2::ONE), None);

        // The closest one counts.
        let mut other = city.clone();
        (other.name, other.x, other.region) = ("Aldhaven".into(), city.x + 50.0, Some(3));
        let cities = [city.clone(), other];
        let name = place_by_city(&cities, 4, city.place() + 30.0 * Vec2::X);
        assert_eq!(name.unwrap(), "west of Aldhaven");

        // Nothing is better than its own name.
        let mut day = day.clone();
        day.name_region(region, "The Downs").unwrap();
        let name = place_name(&day, region, city.place());
        assert_eq!(name.unwrap(), "in the Downs");
        let name = place_name(&day, region + 1, city.place() + Vec2::X);
        assert_eq!(name.unwrap(), "east of Port Aldor");
    }

    #[test]
    fn headlines_say_what_has_happened() {
        let mut day = founded();
        day.found_country("Borduria", CountryColor::ALL[1]).unwrap();
        let [aldoria, borduria] = [0, 1].map(|it| day.countries[it].id);
        let kind = BuildingKind::IronMine;
        let path = RoadKind::Path;
        let [small, large] = [BuildingSize::Small, BuildingSize::Large];
        let name = |name: &str| name.to_string();
        for (event, expected) in [
            (
                Event::RegionClaimed,
                "Borduria claims a region west of Port Aldor",
            ),
            (
                Event::RegionNamed {
                    name: Some(name("Tux Valley")),
                    before: None,
                },
                "The region west of Port Aldor is now called Tux Valley",
            ),
            (
                Event::RegionNamed {
                    name: Some(name("Fox Valley")),
                    before: Some(name("The Downs")),
                },
                "The Downs is now called Fox Valley",
            ),
            (
                Event::RegionNamed {
                    name: None,
                    before: Some(name("Fox Valley")),
                },
                "Fox Valley has no name anymore",
            ),
            (
                Event::BattleEnded {
                    name: Some(name("Battle of Port Aldor")),
                    rounds: 12,
                },
                "Borduria wins the Battle of Port Aldor after 12 rounds",
            ),
            (
                Event::BattleLosses {
                    people: 1_200,
                    surrendered: 500,
                    name: Some(name("Bloody Monday")),
                },
                "Borduria loses 1,200 people in Bloody Monday: 500 surrendered",
            ),
            (
                Event::PlayerChanged { from: aldoria },
                "The player switches from Aldoria to Borduria",
            ),
            (
                Event::PersonMoved {
                    name: name("Tom Hale"),
                    moves: 34.2,
                },
                "Tom Hale travels to a place west of Port Aldor, using 35 moves",
            ),
            (
                Event::CityDestroyed {
                    name: name("Szohod"),
                    population: 12_345,
                },
                "Borduria destroys Szohod, a city of 12,345 people",
            ),
            (
                Event::BuildingBuilt { kind, size: small },
                "Borduria builds an iron mine west of Port Aldor",
            ),
            (
                Event::BuildingUpgraded { kind, size: large },
                "Borduria upgrades the iron mine west of Port Aldor to large",
            ),
            (
                Event::BuildingDestroyed { kind, size: large },
                "Borduria destroys the large iron mine west of Port Aldor",
            ),
            (
                Event::BuildingOffline { kind },
                "The iron mine west of Port Aldor goes offline",
            ),
            (
                Event::RoadOpened { kind: path },
                "Borduria opens a path west of Port Aldor again",
            ),
            (
                Event::BridgeDestroyed { roads: 1 },
                "Borduria destroys a bridge west of Port Aldor, and 1 road with it",
            ),
            (
                Event::LandChanged {
                    buildings: 2,
                    bridges: 0,
                    roads: 1,
                    claims: 0,
                    names: 0,
                    units: 3,
                },
                "The land isn't the same anymore. Lost: 2 buildings, 1 road, 3 units",
            ),
            (
                Event::TrainingBegan {
                    name: name("Szohod 3f9a2b1c"),
                    members: 1_000,
                    kind: TroopKind::HeavyCavalry,
                    days: 10,
                },
                "Szohod 3f9a2b1c begins 10 days of training west of Port Aldor, to become 1,000 \
                 heavy cavalry",
            ),
            (
                Event::TrainingEnded {
                    name: name("Szohod 3f9a2b1c"),
                    members: 1_000,
                    kind: TroopKind::LightArtillery,
                },
                "The training of Szohod 3f9a2b1c west of Port Aldor is over: 1,000 light artillery \
                 are ready",
            ),
            (
                Event::ShipBegan {
                    kind: ShipKind::SmallTransport,
                    days: 5,
                },
                "Borduria begins to build a small transport west of Port Aldor, which takes 5 days",
            ),
            (
                Event::TroopMoved {
                    name: name("Szohod 3f9a2b1c"),
                    moves: 1.0,
                },
                "Szohod 3f9a2b1c marches to a place west of Port Aldor, using 1 move",
            ),
        ] {
            let news = News {
                place: Some(name("west of Port Aldor")),
                ..News::new(Some(borduria), event)
            };
            assert_eq!(news.headline(&day), expected);
            // It says the same after it has been saved.
            let json = serde_json::to_string(&news).unwrap();
            assert_eq!(serde_json::from_str::<News>(&json).unwrap(), news);
        }

        // It also works without a place.
        let claimed = News::new(None, Event::RegionClaimed);
        assert_eq!(claimed.headline(&day), "Somebody claims a region");
        let event = Event::PersonMoved {
            name: name("Tom Hale"),
            moves: 0.4,
        };
        let moved = News::new(Some(borduria), event);
        assert_eq!(moved.headline(&day), "Tom Hale travels, using 1 move");
    }

    #[test]
    fn a_new_day_says_what_is_new() {
        let name = |year, month, day| new_day(Date { year, month, day });
        assert_eq!(name(1, 1, 2), "Day 2");
        assert_eq!(name(1, 4, 1), "Month 4");
        assert_eq!(name(3, 1, 1), "Year 3");
        assert_eq!(name(3, 1, 12), "Day 12");
    }
}
