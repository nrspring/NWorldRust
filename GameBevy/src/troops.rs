//! Troops: groups of people who march together. Cities raise them as militia, and those become
//! soldiers, archers or cavalry when they are trained. `production.rs` has the rules for both.

use serde::{Deserialize, Serialize};

use crate::{
    calendar::Date,
    day::{BuildingKind, MOVES, Place},
    ids::{CityId, CountryId, TroopId},
    stock::Stock,
};

/// How many times as many moves riders get.
const RIDING: f32 = 2.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Troop {
    pub id: TroopId,
    pub name: String,
    pub kind: TroopKind,
    /// How many people there are in it.
    pub members: u32,
    pub country: CountryId,
    /// The city that they are from, and the day when it raised them.
    pub city: CityId,
    pub raised: Date,
    /// Where they are. While they are trained, it is where they will come out of the building.
    pub place: Place,
    /// How many moves they have left today.
    pub moves: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TroopKind {
    /// Nobody has trained them yet.
    Militia,
    Soldiers,
    Archers,
    Cavalry,
}

impl TroopKind {
    /// What a building makes of a militia, if it trains any.
    pub fn from(building: BuildingKind) -> Option<Self> {
        match building {
            BuildingKind::Barracks => Some(Self::Soldiers),
            BuildingKind::ArcheryRange => Some(Self::Archers),
            BuildingKind::Stable => Some(Self::Cavalry),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Militia => "Militia",
            Self::Soldiers => "Soldiers",
            Self::Archers => "Archers",
            Self::Cavalry => "Cavalry",
        }
    }

    /// What they are called in the middle of a sentence.
    pub fn noun(self) -> String {
        self.name().to_lowercase()
    }

    /// What each member costs: for militia to raise them, and for the others to train them.
    pub fn cost(self) -> Stock {
        let (coin, wood, iron) = match self {
            Self::Militia => (10, 0, 0),
            Self::Soldiers => (20, 0, 1),
            Self::Archers => (10, 2, 0),
            Self::Cavalry => (40, 0, 2),
        };
        Stock {
            coin,
            wood,
            iron,
            ..Stock::NOTHING
        }
    }

    /// How many moves they get for each day.
    pub fn moves(self) -> f32 {
        match self {
            Self::Militia | Self::Soldiers | Self::Archers => MOVES,
            Self::Cavalry => RIDING * MOVES,
        }
    }

    pub fn model(self) -> &'static str {
        match self {
            Self::Militia => "militia_unit",
            Self::Soldiers => "soldier_unit",
            Self::Archers => "archer_unit",
            Self::Cavalry => "cavalry_unit",
        }
    }
}
