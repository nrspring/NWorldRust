//! Troops: groups of people who march together. Cities raise them as militia, which already have
//! muskets. Training makes troops, light cavalry or one of three kinds of artillery of those, and
//! light cavalry can be trained once more, to become heavy cavalry. `production.rs` has the rules
//! for all of that, and `ammunition.rs` the ones for what they shoot with.
//!
//! In older files, there are archers and heavy troops. They become artillery and troops.

use serde::{Deserialize, Serialize};

use crate::{
    calendar::Date,
    day::{BuildingKind, BuildingSize, MOVES, Place},
    dialogs::grouped,
    ids::{ArmyId, BuildingId, CityId, CountryId, ShipId, TroopId},
    stock::Stock,
    units::Means,
};

/// How many times as many moves riders get, and those with light cannons.
const RIDING: f32 = 2.0;
const LIGHT: f32 = 1.5;

/// The share of the moves that is left for heavy riders, and for those with heavy cannons.
const HEAVY: f32 = 0.9;
const SLOW: f32 = 0.6;

/// The models that aren't in the folder with all the others, but part of the game. A file with the
/// same name in that folder is used instead.
pub const MODELS: [(&str, &[u8]); 6] = [
    (
        "musket_militia_unit",
        include_bytes!("../assets/models/musket_militia_unit.glb"),
    ),
    (
        "musket_troop_unit",
        include_bytes!("../assets/models/musket_troop_unit.glb"),
    ),
    (
        "light_artillery_unit",
        include_bytes!("../assets/models/light_artillery_unit.glb"),
    ),
    (
        "artillery_unit",
        include_bytes!("../assets/models/artillery_unit.glb"),
    ),
    (
        "heavy_artillery_unit",
        include_bytes!("../assets/models/heavy_artillery_unit.glb"),
    ),
    (
        "heavy_cavalry_unit",
        include_bytes!("../assets/models/heavy_cavalry_unit.glb"),
    ),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Troop {
    pub id: TroopId,
    pub name: String,
    pub kind: TroopKind,
    /// How many people there are in it.
    pub members: u32,
    pub country: CountryId,
    /// The city that they are from, and the day when it raised them. A cheat can bring them
    /// without any city.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub city: Option<CityId>,
    pub raised: Date,
    /// Where they are. While they are trained, it is where they will come out of the building, and
    /// while they are in a fort, it is where they have gone in.
    pub place: Place,
    /// How many moves they have left today.
    pub moves: f32,
    /// Whether it can't be resupplied (`shortage.rs`). Older files don't have this, and others call it
    /// a siege.
    #[serde(default, rename = "under_siege")]
    pub cut_off: bool,
    /// The fort that they are in, if there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fort: Option<BuildingId>,
    /// The army that they are in, if there is one. Then `place` is where that is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub army: Option<ArmyId>,
    /// The ship that they are on, if there is one. Then `place` is where they have got on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ship: Option<ShipId>,
    /// How many rounds they have left to shoot. Without that, they have as many as they can carry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rounds: Option<u32>,
    /// How many cannons artillery has, after an exchange with a fort. Without that, it has as many
    /// as it can use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cannons: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TroopKind {
    /// Nobody has trained them yet.
    Militia,
    /// Older files have three kinds of them.
    #[serde(alias = "soldiers", alias = "light_troops", alias = "heavy_troops")]
    Troops,
    /// Fast, but it doesn't shoot very far.
    #[serde(alias = "archers")]
    LightArtillery,
    /// This one shoots the farthest.
    #[serde(alias = "long_archers")]
    Artillery,
    /// Slow, and it doesn't shoot very far, but nothing else does as much damage.
    HeavyArtillery,
    /// Older files only have one kind of cavalry.
    #[serde(alias = "cavalry")]
    LightCavalry,
    HeavyCavalry,
}

impl Troop {
    /// Who they are, for example "500 troops".
    pub fn what(&self) -> String {
        self.kind.count(self.members)
    }
}

/// Where somebody becomes something else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct School {
    /// What they have to be before that.
    pub before: TroopKind,
    pub building: BuildingKind,
    /// How large that has to be at least.
    pub size: BuildingSize,
}

impl TroopKind {
    pub const ALL: [Self; 7] = [
        Self::Militia,
        Self::Troops,
        Self::LightArtillery,
        Self::Artillery,
        Self::HeavyArtillery,
        Self::LightCavalry,
        Self::HeavyCavalry,
    ];

    /// So many of them, for example "500 troops".
    pub fn count(self, members: u32) -> String {
        format!("{} {}", grouped(members.into()), self.noun())
    }

    /// How somebody becomes this. Militia comes from the cities, without any training.
    pub fn school(self) -> Option<School> {
        let (before, building, size) = match self {
            Self::Militia => return None,
            Self::Troops => (Self::Militia, BuildingKind::Barracks, BuildingSize::Medium),
            Self::LightArtillery | Self::Artillery => (
                Self::Militia,
                BuildingKind::ArtilleryRange,
                BuildingSize::Medium,
            ),
            Self::HeavyArtillery => (
                Self::Militia,
                BuildingKind::ArtilleryRange,
                BuildingSize::Large,
            ),
            Self::LightCavalry => (Self::Militia, BuildingKind::Stable, BuildingSize::Medium),
            Self::HeavyCavalry => (
                Self::LightCavalry,
                BuildingKind::Stable,
                BuildingSize::Large,
            ),
        };
        Some(School {
            before,
            building,
            size,
        })
    }

    /// Everything that somebody can become in a building, as long as that is large enough.
    pub fn trained_in(building: BuildingKind) -> impl Iterator<Item = Self> {
        let is_there = move |it: &Self| it.school().is_some_and(|it| it.building == building);
        Self::ALL.into_iter().filter(is_there)
    }

    /// Everything that a building can make of them. Only an artillery range has several things.
    pub fn choices(self, building: BuildingKind) -> impl Iterator<Item = Self> {
        let is_next = move |it: &Self| it.school().is_some_and(|it| it.before == self);
        Self::trained_in(building).filter(is_next)
    }

    /// What a building makes of them if nobody has chosen that.
    pub fn after(self, building: BuildingKind) -> Option<Self> {
        self.choices(building).next()
    }

    /// Whether they can become something else at all.
    pub fn can_be_trained(self) -> bool {
        let mut schools = Self::ALL.into_iter().filter_map(Self::school);
        schools.any(|it| it.before == self)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Militia => "Militia",
            Self::Troops => "Troops",
            Self::LightArtillery => "Light artillery",
            Self::Artillery => "Artillery",
            Self::HeavyArtillery => "Heavy artillery",
            Self::LightCavalry => "Light cavalry",
            Self::HeavyCavalry => "Heavy cavalry",
        }
    }

    /// What they are called in the middle of a sentence.
    pub fn noun(self) -> String {
        self.name().to_lowercase()
    }

    /// What each member costs: for militia to raise them, and for the others to train them. What
    /// they have cost before isn't part of that, and neither are their cannons.
    pub fn cost(self) -> Stock {
        let (coin, wood, iron) = match self {
            Self::Militia => (10, 0, 0),
            Self::Troops => (20, 0, 1),
            Self::LightArtillery => (20, 1, 0),
            Self::Artillery => (30, 1, 0),
            Self::HeavyArtillery => (60, 2, 0),
            Self::LightCavalry => (40, 0, 2),
            Self::HeavyCavalry => (120, 0, 6),
        };
        Stock {
            coin,
            wood,
            iron,
            ..Stock::NOTHING
        }
    }

    /// What so many of them cost together, with their cannons.
    pub fn cost_of(self, members: u32) -> Stock {
        let mut cost = self.cost().times(members);
        if let Some(gun) = self.gun() {
            *cost.cannons_mut(gun) = self.cannons(members).into();
        }
        cost
    }

    /// How many of them a building of this size trains in a day. One that is larger than it has to
    /// be is twice as fast.
    pub fn trained_per_day(self, size: BuildingSize) -> u32 {
        let usual = match self {
            Self::HeavyArtillery | Self::HeavyCavalry => 50,
            _ => 100,
        };
        match self.school().is_some_and(|it| it.size < size) {
            true => 2 * usual,
            false => usual,
        }
    }

    /// How many moves they get for each day.
    pub fn moves(self) -> f32 {
        match self {
            Self::LightArtillery => LIGHT * MOVES,
            Self::HeavyArtillery => SLOW * MOVES,
            Self::LightCavalry => RIDING * MOVES,
            Self::HeavyCavalry => HEAVY * RIDING * MOVES,
            _ => MOVES,
        }
    }

    pub fn means(self) -> Means {
        match self {
            Self::LightCavalry | Self::HeavyCavalry => Means::Horse,
            _ => Means::Land,
        }
    }

    pub fn model(self) -> &'static str {
        match self {
            Self::Militia => "musket_militia_unit",
            Self::Troops => "musket_troop_unit",
            Self::LightArtillery => "light_artillery_unit",
            Self::Artillery => "artillery_unit",
            Self::HeavyArtillery => "heavy_artillery_unit",
            Self::LightCavalry => "cavalry_unit",
            Self::HeavyCavalry => "heavy_cavalry_unit",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everybody_begins_as_militia() {
        for kind in TroopKind::ALL {
            let mut before = kind;
            let mut steps = 0;
            while let Some(school) = before.school() {
                let mut choices = school.before.choices(school.building);
                assert!(choices.any(|it| it == before));
                assert!(school.building.sizes().contains(&school.size));
                before = school.before;
                steps += 1;
            }
            assert_eq!(before, TroopKind::Militia);
            assert!(steps <= 2);
        }
        let guns: Vec<_> = TroopKind::Militia
            .choices(BuildingKind::ArtilleryRange)
            .collect();
        assert_eq!(guns.len(), 3);
        assert_eq!(TroopKind::Troops.after(BuildingKind::ArtilleryRange), None);
        assert_eq!(TroopKind::trained_in(BuildingKind::Shipyard).count(), 0);
    }

    #[test]
    fn what_is_heavy_takes_more_and_is_slower() {
        for (lower, higher) in [
            (TroopKind::Artillery, TroopKind::HeavyArtillery),
            (TroopKind::LightCavalry, TroopKind::HeavyCavalry),
        ] {
            let [first, second] = [lower, higher].map(|it| it.school().unwrap());
            assert_eq!(first.building, second.building);
            assert!(first.size < second.size);
            assert!(higher.cost().coin > lower.cost().coin);
            let size = BuildingSize::Large;
            assert_eq!(
                lower.trained_per_day(size),
                4 * higher.trained_per_day(size)
            );
            assert!(higher.pay() > lower.pay());
        }
        for kind in TroopKind::ALL {
            let can_learn = matches!(kind, TroopKind::Militia | TroopKind::LightCavalry);
            assert_eq!(kind.can_be_trained(), can_learn);
        }
        assert_eq!(
            TroopKind::ALL.map(TroopKind::moves),
            [150.0, 150.0, 225.0, 150.0, 90.0, 300.0, 270.0]
        );
        let cost = TroopKind::Artillery.cost_of(250).in_words();
        assert_eq!(cost, "7,500 coins, 250 wood, 25 medium cannons");
    }

    #[test]
    fn older_files_have_other_names() {
        for (before, kind, now) in [
            ("soldiers", TroopKind::Troops, "troops"),
            ("light_troops", TroopKind::Troops, "troops"),
            ("heavy_troops", TroopKind::Troops, "troops"),
            ("archers", TroopKind::LightArtillery, "light_artillery"),
            ("long_archers", TroopKind::Artillery, "artillery"),
            ("cavalry", TroopKind::LightCavalry, "light_cavalry"),
        ] {
            let read: TroopKind = serde_json::from_value(before.into()).unwrap();
            assert_eq!(read, kind);
            assert_eq!(serde_json::to_value(kind).unwrap(), now);
        }
    }
}
