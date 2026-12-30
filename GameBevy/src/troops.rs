//! Troops: groups of people who march together. Cities raise them as militia, and training makes
//! light troops, archers or light cavalry of those. All of them can be trained once more, to become
//! heavy troops, long archers or heavy cavalry. `production.rs` has the rules for all of that.

use serde::{Deserialize, Serialize};

use crate::{
    calendar::Date,
    day::{BuildingKind, BuildingSize, MOVES, Place},
    dialogs::grouped,
    ids::{ArmyId, BuildingId, CityId, CountryId, TroopId},
    stock::Stock,
    units::Means,
};

/// How many times as many moves riders get.
const RIDING: f32 = 2.0;

/// The share of those moves that the heavy ones get, with all that they carry.
const HEAVY: f32 = 0.9;

/// The models that aren't in the folder with all the others, but part of the game. A file with the
/// same name in that folder is used instead.
pub const MODELS: [(&str, &[u8]); 3] = [
    (
        "heavy_troop_unit",
        include_bytes!("../assets/models/heavy_troop_unit.glb"),
    ),
    (
        "long_archer_unit",
        include_bytes!("../assets/models/long_archer_unit.glb"),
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
    /// `siege.rs` says what that means. Files from before there were sieges don't have this.
    #[serde(default)]
    pub under_siege: bool,
    /// The fort that they are in, if there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fort: Option<BuildingId>,
    /// The army that they are in, if there is one. Then `place` is where that is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub army: Option<ArmyId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TroopKind {
    /// Nobody has trained them yet.
    Militia,
    /// Older files call them soldiers.
    #[serde(alias = "soldiers")]
    LightTroops,
    HeavyTroops,
    Archers,
    LongArchers,
    /// Older files only have one kind of cavalry.
    #[serde(alias = "cavalry")]
    LightCavalry,
    HeavyCavalry,
}

impl Troop {
    /// Who they are, for example "500 archers".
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
        Self::LightTroops,
        Self::HeavyTroops,
        Self::Archers,
        Self::LongArchers,
        Self::LightCavalry,
        Self::HeavyCavalry,
    ];

    /// So many of them, for example "500 archers".
    pub fn count(self, members: u32) -> String {
        format!("{} {}", grouped(members.into()), self.noun())
    }

    /// How somebody becomes this. Militia comes from the cities, without any training.
    pub fn school(self) -> Option<School> {
        let (before, building, size) = match self {
            Self::Militia => return None,
            Self::LightTroops => (Self::Militia, BuildingKind::Barracks, BuildingSize::Medium),
            Self::HeavyTroops => (
                Self::LightTroops,
                BuildingKind::Barracks,
                BuildingSize::Large,
            ),
            Self::Archers => (
                Self::Militia,
                BuildingKind::ArcheryRange,
                BuildingSize::Medium,
            ),
            Self::LongArchers => (
                Self::Archers,
                BuildingKind::ArcheryRange,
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

    /// What a building makes of them, if they can learn something there.
    pub fn after(self, building: BuildingKind) -> Option<Self> {
        let is_next = |it: &Self| it.school().is_some_and(|it| it.before == self);
        Self::trained_in(building).find(is_next)
    }

    /// Whether they can become something else at all.
    pub fn can_be_trained(self) -> bool {
        let mut schools = Self::ALL.into_iter().filter_map(Self::school);
        schools.any(|it| it.before == self)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Militia => "Militia",
            Self::LightTroops => "Light troops",
            Self::HeavyTroops => "Heavy troops",
            Self::Archers => "Archers",
            Self::LongArchers => "Long archers",
            Self::LightCavalry => "Light cavalry",
            Self::HeavyCavalry => "Heavy cavalry",
        }
    }

    /// What they are called in the middle of a sentence.
    pub fn noun(self) -> String {
        self.name().to_lowercase()
    }

    /// What each member costs: for militia to raise them, and for the others to train them. What
    /// they have cost before isn't part of that.
    pub fn cost(self) -> Stock {
        let (coin, wood, iron) = match self {
            Self::Militia => (10, 0, 0),
            Self::LightTroops => (20, 0, 1),
            Self::HeavyTroops => (60, 0, 3),
            Self::Archers => (10, 2, 0),
            Self::LongArchers => (30, 6, 0),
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

    /// How many of them a building trains in a day.
    pub fn trained_per_day(self) -> u32 {
        match self {
            Self::HeavyTroops | Self::LongArchers | Self::HeavyCavalry => 50,
            _ => 100,
        }
    }

    /// How many moves they get for each day.
    pub fn moves(self) -> f32 {
        match self {
            Self::HeavyTroops => HEAVY * MOVES,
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
            Self::Militia => "militia_unit",
            Self::LightTroops => "soldier_unit",
            Self::HeavyTroops => "heavy_troop_unit",
            Self::Archers => "archer_unit",
            Self::LongArchers => "long_archer_unit",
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
                assert_eq!(school.before.after(school.building), Some(before));
                assert!(school.building.sizes().contains(&school.size));
                before = school.before;
                steps += 1;
            }
            assert_eq!(before, TroopKind::Militia);
            assert!(steps <= 2);
        }
    }

    #[test]
    fn higher_levels_need_more_of_everything() {
        for (lower, higher) in [
            (TroopKind::LightTroops, TroopKind::HeavyTroops),
            (TroopKind::Archers, TroopKind::LongArchers),
            (TroopKind::LightCavalry, TroopKind::HeavyCavalry),
        ] {
            let [first, second] = [lower, higher].map(|it| it.school().unwrap());
            assert_eq!(second.before, lower);
            assert_eq!(first.building, second.building);
            assert!(first.size < second.size);
            assert_eq!(second.size, BuildingSize::Large);
            assert_eq!(higher.cost(), lower.cost().times(3));
            assert_eq!(lower.trained_per_day(), 2 * higher.trained_per_day());
            assert!(higher.pay() > lower.pay());
            assert!(lower.can_be_trained() && !higher.can_be_trained());
        }
        assert!(TroopKind::Militia.can_be_trained());
        // Only the heavy ones are slower than what they were trained from.
        assert_eq!(
            TroopKind::ALL.map(TroopKind::moves),
            [150.0, 150.0, 135.0, 150.0, 150.0, 300.0, 270.0]
        );
        let archers = TroopKind::Archers;
        assert_eq!(archers.after(BuildingKind::Barracks), None);
        assert_eq!(TroopKind::trained_in(BuildingKind::Shipyard).count(), 0);
    }

    #[test]
    fn older_files_have_other_names() {
        for (before, kind, now) in [
            ("soldiers", TroopKind::LightTroops, "light_troops"),
            ("cavalry", TroopKind::LightCavalry, "light_cavalry"),
        ] {
            let read: TroopKind = serde_json::from_value(before.into()).unwrap();
            assert_eq!(read, kind);
            assert_eq!(serde_json::to_value(kind).unwrap(), now);
        }
    }
}
