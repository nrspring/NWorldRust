//! Ships: warships and transports. Shipyards build them, and `production.rs` has the rules for
//! that. They go wherever there is water that is right for them.

use std::f32::consts::TAU;

use bevy::math::Vec2;
use serde::{Deserialize, Serialize};
use world_view_bevy::map::WorldMap;

use crate::{
    arming::Cannons,
    day::{BuildingSize, Place},
    ground::{self, Water},
    ids::{ArmyId, CountryId, ShipId},
    stock::Stock,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ship {
    pub id: ShipId,
    pub name: String,
    pub kind: ShipKind,
    pub country: CountryId,
    /// Where it is on the water, and where its bow points, as an angle clockwise from north.
    pub place: Place,
    pub heading: f32,
    /// How many moves it has left today.
    pub moves: f32,
    /// The fleet that it is in, if there is one. Then `place` is where that is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub army: Option<ArmyId>,
    #[serde(default, skip_serializing_if = "Cannons::is_empty")]
    pub cannons: Cannons,
    /// How many rounds it has left to shoot with all of them (`ammunition.rs`).
    #[serde(default, skip_serializing_if = "is_none")]
    pub rounds: u32,
    /// Whether it can't be resupplied (`shortage.rs`). In a fleet, it is about the whole fleet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut_off: bool,
    /// How much of its hull is gone (`battle_broadside.rs`), and whether a shipyard works on that
    /// (`mending.rs`).
    #[serde(default, skip_serializing_if = "is_none")]
    pub damage: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_mended: bool,
}

impl Ship {
    /// How much of its hull is left.
    pub fn hull(&self) -> u32 {
        self.kind.hull().saturating_sub(self.damage)
    }
}

fn is_none(count: &u32) -> bool {
    *count == 0
}

/// What it takes for a ship, or for all ships of a fleet, to get somewhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sailing {
    /// Whether there are small ships, and large ones.
    small: bool,
    large: bool,
    /// How many moves it takes to get one map pixel further.
    pub price: f32,
}

impl Sailing {
    pub fn of(kinds: impl IntoIterator<Item = ShipKind>) -> Self {
        let (mut small, mut large, mut prices, mut count) = (false, false, 0.0, 0);
        for kind in kinds {
            small |= kind.is_small();
            large |= !kind.is_small();
            prices += kind.price();
            count += 1;
        }
        Self {
            small,
            large,
            price: prices / count.max(1) as f32,
        }
    }

    /// The water that they can all be on, in words.
    pub fn waters(self) -> &'static str {
        match (self.small, self.large) {
            (true, true) => "Coasts",
            (true, false) => "Rivers and coasts",
            (false, _) => "Coasts and open sea",
        }
    }

    /// Whether all of them can be at a place on the map.
    pub fn can_float(self, map: &WorldMap, place: Vec2) -> bool {
        (!self.small || ShipKind::Frigate.can_float(map, place))
            && (!self.large || ShipKind::MediumWarship.can_float(map, place))
    }
}

impl From<ShipKind> for Sailing {
    fn from(kind: ShipKind) -> Self {
        Self::of([kind])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShipKind {
    Frigate,
    MediumWarship,
    LargeWarship,
    SmallTransport,
    MediumTransport,
    LargeTransport,
}

impl ShipKind {
    pub const ALL: [Self; 6] = [
        Self::Frigate,
        Self::MediumWarship,
        Self::LargeWarship,
        Self::SmallTransport,
        Self::MediumTransport,
        Self::LargeTransport,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Frigate => "Frigate",
            Self::MediumWarship => "Medium warship",
            Self::LargeWarship => "Large warship",
            Self::SmallTransport => "Small transport",
            Self::MediumTransport => "Medium transport",
            Self::LargeTransport => "Large transport",
        }
    }

    /// What it is called in the middle of a sentence.
    pub fn noun(self) -> String {
        self.name().to_lowercase()
    }

    pub fn cost(self) -> Stock {
        let (coin, wood, iron, sulphur) = match self {
            Self::Frigate => (2_000, 400, 100, 50),
            Self::MediumWarship => (5_000, 800, 300, 100),
            Self::LargeWarship => (10_000, 1_500, 600, 200),
            Self::SmallTransport => (1_000, 300, 50, 0),
            Self::MediumTransport => (3_000, 800, 150, 0),
            Self::LargeTransport => (6_000, 1_500, 300, 0),
        };
        Stock {
            coin,
            wood,
            iron,
            sulphur,
            ..Stock::NOTHING
        }
    }

    /// How many days a shipyard of some size needs for one, if it can build that at all.
    pub fn days(self, yard: BuildingSize) -> Option<u32> {
        let is_large = yard == BuildingSize::Large;
        match self {
            Self::Frigate | Self::SmallTransport if is_large => Some(3),
            Self::Frigate | Self::SmallTransport => Some(5),
            Self::MediumWarship | Self::MediumTransport if is_large => Some(6),
            Self::LargeWarship | Self::LargeTransport if is_large => Some(10),
            _ => None,
        }
    }

    /// How much damage it takes to sink it.
    pub fn hull(self) -> u32 {
        match self {
            Self::Frigate | Self::SmallTransport => 30,
            Self::MediumTransport => 60,
            Self::MediumWarship => 90,
            Self::LargeTransport => 100,
            Self::LargeWarship => 160,
        }
    }

    /// Whether it is small enough for rivers. It is too small for the open sea then.
    pub fn is_small(self) -> bool {
        matches!(self, Self::Frigate | Self::SmallTransport)
    }

    /// The water that it can be on, in words.
    pub fn waters(self) -> &'static str {
        match self.is_small() {
            true => "Rivers and coasts",
            false => "Coasts and open sea",
        }
    }

    /// How many moves it takes to get one map pixel further. `reach.rs` has the same for land.
    pub fn price(self) -> f32 {
        match self {
            Self::LargeWarship => 8.0,
            _ => 10.0,
        }
    }

    /// How far the water has to go on around its middle, in map pixels.
    fn room(self) -> f32 {
        match self.is_small() {
            true => 0.35,
            false => 0.6,
        }
    }

    /// Whether it can be at a place on the map.
    pub fn can_float(self, map: &WorldMap, place: Vec2) -> bool {
        let is_right = |place: Vec2| {
            let water = ground::water_at(map, place);
            water.is_some_and(|it| match it {
                Water::Fresh => self.is_small(),
                Water::Shallow => true,
                Water::Deep => !self.is_small(),
            })
        };
        let sides = (0..6).map(|it| Vec2::from_angle(TAU * it as f32 / 6.0));
        is_right(place)
            && sides
                .into_iter()
                .all(|it| ground::water_at(map, place + self.room() * it).is_some())
    }

    /// The model for it, and how large that is compared to how it was made.
    pub fn model(self) -> (&'static str, f32) {
        match self {
            Self::Frigate => ("frigate", 1.0),
            Self::MediumWarship => ("medium_warship", 1.0),
            Self::LargeWarship => ("large_warship", 1.0),
            // There is none for the small one.
            Self::SmallTransport => ("medium_transport", 0.75),
            Self::MediumTransport => ("medium_transport", 1.0),
            Self::LargeTransport => ("large_transport", 1.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_shipyards_only_build_small_ships() {
        let built_in = |size| {
            let all = ShipKind::ALL.into_iter();
            let built = all.filter_map(|it| Some((it, it.days(size)?)));
            built.collect::<Vec<_>>()
        };
        let small = [(ShipKind::Frigate, 5), (ShipKind::SmallTransport, 5)];
        assert_eq!(built_in(BuildingSize::Medium), small);
        // A large one can build anything, and is faster.
        let days = built_in(BuildingSize::Large).into_iter().map(|it| it.1);
        assert_eq!(days.collect::<Vec<_>>(), [3, 6, 10, 3, 6, 10]);
        for (kind, _) in small {
            assert!(kind.is_small());
        }
    }
}
