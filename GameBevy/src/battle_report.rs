//! What there is to say about a battle when it is over: who has won, how many each side has lost,
//! and what the battle could be called.

use bevy::math::Vec2;
use world_view_bevy::region::RegionId;

use crate::{
    battle_saves::SavedBattle,
    coast,
    day::Day,
    ids::CountryId,
    news::{closest_city, place_by_city},
    ships::ShipKind,
    troops::TroopKind,
    units::Unit,
};

/// How a battle went.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub rounds: u32,
    /// How many attacks there were.
    pub attacks: u32,
    /// The only country that has somebody left who can fight, if there is one. If nobody is left on
    /// land, it is about the ships.
    pub winner: Option<CountryId>,
    /// In the order of their turns.
    pub sides: Vec<SideReport>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SideReport {
    pub country: CountryId,
    pub killed: u32,
    pub surrendered: u32,
    /// How many of each kind there were at first, and how many are left.
    pub kinds: Vec<(TroopKind, u32, u32)>,
    /// The same for its ships, and how many people were on board of those that were sunk.
    pub ships: Vec<(ShipKind, u32, u32)>,
    pub drowned: u32,
}

impl SideReport {
    fn new(day: &Day, battle: &SavedBattle, country: CountryId) -> Self {
        let mut side = Self {
            country,
            killed: 0,
            surrendered: 0,
            kinds: Vec::new(),
            ships: Vec::new(),
            drowned: 0,
        };
        let mut ships = ShipKind::ALL.map(|it| (it, 0, 0));
        for ship in day.ships.iter().filter(|it| it.country == country) {
            let Some(saved) = battle.warrior(ship.id) else {
                continue;
            };
            if saved.is_out() {
                let on_board = day.passengers(Unit::Ship(ship.id));
                side.drowned += on_board.map(|it| it.people).sum::<u32>();
            }
            if let Some(count) = ships.iter_mut().find(|it| it.0 == ship.kind) {
                count.1 += 1;
                count.2 += u32::from(!saved.is_out());
            }
        }
        side.ships = ships.into_iter().filter(|it| it.1 > 0).collect();
        let mut counts = TroopKind::ALL.map(|it| (it, 0, 0));
        for troop in day.troops.iter().filter(|it| it.country == country) {
            let mut units = battle.units.iter();
            let Some(saved) = units.find(|it| it.unit == troop.id.into()) else {
                continue;
            };
            let alive = saved.members.unwrap_or(troop.members).min(troop.members);
            let left = if saved.is_out() { 0 } else { alive };
            side.killed += troop.members - alive;
            side.surrendered += alive - left;
            if let Some(count) = counts.iter_mut().find(|it| it.0 == troop.kind) {
                count.1 += troop.members;
                count.2 += left;
            }
        }
        side.kinds = counts.into_iter().filter(|it| it.1 > 0).collect();
        side
    }

    pub fn before(&self) -> u32 {
        self.kinds.iter().map(|it| it.1).sum()
    }

    pub fn left(&self) -> u32 {
        self.kinds.iter().map(|it| it.2).sum()
    }

    /// How many ships there were, and how many are left.
    pub fn fleet(&self) -> [u32; 2] {
        let ships = self.ships.iter();
        ships.fold([0, 0], |all, it| [all[0] + it.1, all[1] + it.2])
    }

    /// How many people it has lost in the fight itself.
    pub fn lost(&self) -> u32 {
        self.killed + self.surrendered
    }
}

impl Report {
    /// That is only right until the battle is resolved, because those who were killed are gone from
    /// the `day` then.
    pub fn new(day: &Day, battle: &SavedBattle) -> Self {
        let countries = battle.countries.iter();
        let sides: Vec<_> = countries
            .map(|it| SideReport::new(day, battle, *it))
            .collect();
        let has_troops = sides.iter().any(|it| it.left() > 0);
        // Those on land are in forts then, which fight against ships.
        let is_at_sea = RegionId::from_raw(battle.region).is_some_and(coast::is_sea);
        let mut left = sides.iter().filter(|it| match has_troops {
            _ if is_at_sea => it.left() > 0 || it.fleet()[1] > 0,
            true => it.left() > 0,
            false => it.fleet()[1] > 0,
        });
        let winner = match (left.next(), left.next()) {
            (Some(side), None) => Some(side.country),
            _ => None,
        };
        Self {
            rounds: battle.round,
            attacks: battle.attacks,
            winner,
            sides,
        }
    }

    /// Whether anybody has attacked. Battles that began before those were counted only have the
    /// killed.
    pub fn has_fights(&self) -> bool {
        self.attacks > 0 || self.sides.iter().any(|it| it.killed > 0)
    }
}

const ORDINALS: [&str; 9] = [
    "Second", "Third", "Fourth", "Fifth", "Sixth", "Seventh", "Eighth", "Ninth", "Tenth",
];

/// What a battle in a region could be called, the best name first. `middle` is the middle of that
/// region. None of the names belongs to another battle already.
pub fn suggestions(day: &Day, region: u16, middle: Vec2) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(name) = day.region_name(region) {
        names.push(format!("Battle of {}", in_sentence(name)));
    }
    if let Some(city) = closest_city(&day.cities, region, middle) {
        names.push(format!("Battle of {}", city.name));
    }
    if let Some(place) = place_by_city(&day.cities, region, middle) {
        names.push(format!("Battle {place}"));
    }
    if let Some(owner) = day.owner_of(region) {
        names.push(format!("Battle for {}", owner.name));
    }
    if names.is_empty() {
        names.push("Battle in the Wilderness".into());
    }
    let is_free = |name: &String| {
        let mut taken = day.battle_names.iter();
        !taken.any(|it| it.to_lowercase() == name.to_lowercase())
    };
    let free = |name: String| {
        let ordinals = ORDINALS.iter().map(|it| format!("{it} {name}"));
        let numbers = (11..).map(|it| format!("{name} {it}"));
        let mut names = [name.clone()].into_iter().chain(ordinals).chain(numbers);
        names.find(is_free).unwrap_or(name)
    };
    names.into_iter().map(free).collect()
}

/// The name of a battle in the middle of a sentence, for example "the Battle of Port Aldor".
pub fn in_sentence(name: &str) -> String {
    let mut words = name.split(' ');
    let is_battle = words.clone().any(|it| {
        let nouns = ["battle", "siege", "skirmish", "fight", "massacre", "war"];
        nouns.contains(&it.to_lowercase().as_str())
    });
    match words.next() {
        Some("The") => format!("the{}", &name[3..]),
        Some("the") => name.into(),
        _ if is_battle => format!("the {name}"),
        _ => name.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::day::tests::{GROUND, founded};

    #[test]
    fn names_come_from_what_is_close() {
        let mut day = founded();
        let place = day.cities[0].place();
        let region = GROUND.region.unwrap();
        let expected = [
            "Battle of Port Aldor",
            "Battle near Port Aldor",
            "Battle for Aldoria",
        ];
        assert_eq!(suggestions(&day, region, place), expected);
        // Nobody owns the region next to it.
        let expected = ["Battle of Port Aldor", "Battle east of Port Aldor"];
        let there = place + 9.0 * Vec2::X;
        assert_eq!(suggestions(&day, region + 1, there), expected);

        // The name of the region itself is even better.
        let mut named = day.clone();
        named.name_region(region + 1, "The Downs").unwrap();
        let names = suggestions(&named, region + 1, there);
        assert_eq!(names[0], "Battle of the Downs");
        assert_eq!(names[1..], expected);

        // Names aren't used twice, however somebody has written them.
        day.battle_names = vec!["battle of port aldor".into()];
        let first = |day: &Day| suggestions(day, region, place).remove(0);
        assert_eq!(first(&day), "Second Battle of Port Aldor");
        for _ in 0..9 {
            let name = first(&day);
            day.battle_names.push(name);
        }
        assert_eq!(first(&day), "Battle of Port Aldor 11");
        day.cities.clear();
        let names = suggestions(&day, region, place);
        assert_eq!(names, ["Battle in the Wilderness"]);
    }

    #[test]
    fn names_fit_into_sentences() {
        for (name, expected) in [
            ("Battle of Port Aldor", "the Battle of Port Aldor"),
            ("Second Battle of X", "the Second Battle of X"),
            ("The Long Day", "the Long Day"),
            ("Bloody Monday", "Bloody Monday"),
            ("Theodora", "Theodora"),
        ] {
            assert_eq!(in_sentence(name), expected);
        }
    }
}
