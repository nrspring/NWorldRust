//! Fighting on a battle map (see [`crate::battle`]): in its country's turn, a militia that is next to one of another country's
//! can attack it, and archers can shoot at one farther off. Each attack costs both sides members, as many as the sizes and
//! kinds of the two say, give or take a little luck. Attacking ends the unit's turn. A militia left with no members is
//! destroyed.
//!
//! A battle ends when only one country is left on the field, when all but one have withdrawn, or after [`MOST_ROUNDS`]
//! rounds, when whoever owns the ground holds it.

use macroquad::prelude::*;
use serde::{Deserialize, Serialize};

use crate::day::DaySave;
use crate::formation::SPACING;
use crate::format::thousands;
use crate::ids::{CountryId, MilitiaId};
use crate::militia::{Class, Militia};

/// How near a unit has to be to another to fight it hand to hand, and how far archers shoot, in meters.
pub const MELEE_RANGE: f32 = SPACING * 1.6;
pub const ARROW_RANGE: f32 = SPACING * 5.0;
/// How many rounds a battle lasts at most.
pub const MOST_ROUNDS: u32 = 10;
/// The share of what a unit's strength is worth in the members it takes from the one it attacks, and from one that attacks it.
const HIT: f32 = 0.25;
const HIT_BACK: f32 = 0.2;
/// How much luck can make a blow harder or softer, as a share of it.
const LUCK: f32 = 0.2;
/// What a volley of arrows is worth, against what archers do hand to hand.
const VOLLEY: f32 = 1.5;
/// What cavalry is worth against soldiers, who stand behind pikes.
const AGAINST_PIKES: f32 = 0.6;

/// How hard each kind of unit hits, member for member.
pub fn attack(class: Class) -> f32 {
    match class {
        Class::Militia => 1.0,
        Class::Soldiers => 2.0,
        Class::Archers => 0.6,
        Class::Cavalry => 2.5,
    }
}

/// How well each kind of unit stands up to a blow, member for member.
pub fn defence(class: Class) -> f32 {
    match class {
        Class::Militia => 1.0,
        Class::Soldiers => 2.5,
        Class::Archers => 1.0,
        Class::Cavalry => 1.5,
    }
}

/// How many members a unit of `members` of `class` takes from one of `target`, hitting with `share` of its strength, with
/// luck `luck` from 0 (the worst) up to 1 (the best).
fn blow(members: u32, class: Class, target: Class, share: f32, luck: f32) -> f32 {
    let pikes = if class == Class::Cavalry && target == Class::Soldiers { AGAINST_PIKES } else { 1.0 };
    members as f32 * attack(class) * pikes / defence(target) * share * (1.0 - LUCK + 2.0 * LUCK * luck.clamp(0.0, 1.0))
}

/// What `attacker` and `target` lose when the one attacks the other, shooting if `ranged` (which nothing answers), with the
/// luck of each blow from 0 up to 1: what the target loses, and then what the attacker does. Neither loses more than it has.
pub fn blows(attacker: &Militia, target: &Militia, ranged: bool, luck: (f32, f32)) -> (u32, u32) {
    let (class, against) = (attacker.class(), target.class());
    let dealt = if ranged { blow(attacker.members, class, against, HIT * VOLLEY / attack(class), luck.0) } else { blow(attacker.members, class, against, HIT, luck.0) };
    let back = if ranged { 0.0 } else { blow(target.members, against, class, HIT_BACK, luck.1) };
    ((dealt.round() as u32).min(target.members), (back.round() as u32).min(attacker.members))
}

/// What an attack is likely to cost, as the least and the most each side loses: the target's first, then the attacker's.
pub fn forecast(attacker: &Militia, target: &Militia, ranged: bool) -> ((u32, u32), (u32, u32)) {
    let (worst, best) = (blows(attacker, target, ranged, (0.0, 1.0)), blows(attacker, target, ranged, (1.0, 0.0)));
    ((worst.0, best.0), (best.1, worst.1))
}

/// Whether the militia `attacker` can attack the militia `target` in `shown` in the turn of `turn`: whether it would shoot,
/// or why it can't.
pub fn attack_problem(shown: &DaySave, attacker: MilitiaId, target: MilitiaId, turn: Option<CountryId>) -> Result<bool, String> {
    let (Some(unit), Some(foe)) = (shown.militia(attacker), shown.militia(target)) else { return Err("There is no such militia.".to_owned()) };
    if Some(unit.country) != turn {
        return Err(format!("It is not {}'s turn.", shown.country_name(unit.country)));
    }
    if foe.country == unit.country {
        return Err(format!("{} is on the same side.", foe.title()));
    }
    if foe.is_inside() {
        return Err(format!("{} is out of reach, {}.", foe.title(), if foe.in_fort.is_some() { "in a fort" } else { "aboard a ship" }));
    }
    if unit.points == 0 {
        return Err(format!("{} has done all it can this turn.", unit.title()));
    }
    let apart = vec2(unit.x, unit.z).distance(vec2(foe.x, foe.z));
    if apart <= MELEE_RANGE {
        return Ok(false);
    }
    if unit.class() == Class::Archers {
        if apart > ARROW_RANGE {
            return Err(format!("{} is out of bowshot.", foe.title()));
        }
        if unit.points < unit.daily_points() {
            return Err(format!("{} has moved this turn, so it can't shoot.", unit.title()));
        }
        return Ok(true);
    }
    Err(format!("{} is too far off: move next to it to attack.", foe.title()))
}

/// The militia `attacker` attacks the militia `target` in `shown`, shooting if `ranged`, with the luck of each blow from 0 up
/// to 1. Both lose members, the attacker's turn is over, and one with no members left is gone, its id put in `destroyed`.
/// Returns what happened, to be told.
pub fn strike(shown: &mut DaySave, attacker: MilitiaId, target: MilitiaId, ranged: bool, luck: (f32, f32), destroyed: &mut Vec<MilitiaId>) -> String {
    let (Some(unit), Some(foe)) = (shown.militia(attacker), shown.militia(target)) else { return String::new() };
    let (dealt, back) = blows(unit, foe, ranged, luck);
    let verb = if ranged { "shoots at" } else { "attacks" };
    let mut told = format!("{} {verb} {}: {} lost, {} lost", unit.title(), foe.title(), thousands(dealt), thousands(back));
    for m in &mut shown.militias {
        if m.id == target {
            m.members -= dealt;
        } else if m.id == attacker {
            m.members -= back;
            m.points = 0;
        }
    }
    for m in shown.militias.iter().filter(|m| m.members == 0) {
        told.push_str(&format!(". {} is destroyed", m.title()));
        destroyed.push(m.id);
    }
    shown.militias.retain(|m| m.members > 0);
    told
}

/// How a battle ended.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BattleResult {
    /// `winner` was the only one left on the field, the rest beaten, or withdrawn if `withdrew`.
    Won { winner: CountryId, withdrew: bool },
    /// The battle went its full length, and `defender`, who owns the ground, held it.
    Held { defender: CountryId },
    /// The battle went its full length on ground none of them owns, or nobody was left.
    Draw,
}

impl BattleResult {
    /// The country that won the field, if one did.
    pub fn winner(self) -> Option<CountryId> {
        match self {
            Self::Won { winner, .. } => Some(winner),
            Self::Held { defender } => Some(defender),
            Self::Draw => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::Date;
    use crate::ids::CityId;

    fn unit(class: Class, members: u32, country: CountryId, x: f32) -> Militia {
        let mut m = Militia { id: MilitiaId::new(), name: format!("{class:?}"), country, city: CityId::new(), raised: Date::FIRST, members, x, z: 0.0, points: 200, under_siege: false, trained: false, archers: false, cavalry: false, pay_first: false, garrison: false, in_fort: None, aboard: None, army: None };
        m.set_class(class);
        m.points = m.daily_points();
        m
    }

    #[test]
    fn blows_follow_size_and_kind_and_luck_moves_them_a_little() {
        let (a, b) = (CountryId::new(), CountryId::new());
        let even = blows(&unit(Class::Militia, 100, a, 0.0), &unit(Class::Militia, 100, b, 0.0), false, (0.5, 0.5));
        assert_eq!(even, (25, 20), "the attacker has the better of an even fight");
        let pikes = blows(&unit(Class::Soldiers, 100, a, 0.0), &unit(Class::Militia, 100, b, 0.0), false, (0.5, 0.5));
        assert_eq!(pikes, (50, 8));
        let charge = blows(&unit(Class::Cavalry, 100, a, 0.0), &unit(Class::Militia, 100, b, 0.0), false, (0.5, 0.5));
        let into_pikes = blows(&unit(Class::Cavalry, 100, a, 0.0), &unit(Class::Soldiers, 100, b, 0.0), false, (0.5, 0.5));
        assert!(charge.0 > 50 && into_pikes.0 < 20, "{charge:?} {into_pikes:?}");
        let volley = blows(&unit(Class::Archers, 100, a, 0.0), &unit(Class::Militia, 100, b, 0.0), true, (0.5, 0.5));
        assert_eq!(volley, (38, 0), "nothing answers arrows");
        // Luck, and never more than there is.
        let ((least, most), _) = forecast(&unit(Class::Militia, 100, a, 0.0), &unit(Class::Militia, 100, b, 0.0), false);
        assert_eq!((least, most), (20, 30));
        assert_eq!(blows(&unit(Class::Soldiers, 1_000, a, 0.0), &unit(Class::Militia, 5, b, 0.0), false, (1.0, 1.0)).0, 5);
    }

    #[test]
    fn only_a_unit_in_its_turn_next_to_an_enemy_attacks_and_archers_shoot_from_afar_if_they_have_not_moved() {
        let (a, b) = (CountryId::new(), CountryId::new());
        let mut shown = DaySave::new(Date::FIRST, "Assets/map.nworld");
        shown.militias = vec![unit(Class::Militia, 100, a, 0.0), unit(Class::Militia, 100, b, SPACING), unit(Class::Archers, 100, a, -SPACING * 3.0), unit(Class::Militia, 100, b, SPACING * 4.0)];
        let ids: Vec<MilitiaId> = shown.militias.iter().map(|m| m.id).collect();
        let id = |k: usize| ids[k];
        assert_eq!(attack_problem(&shown, id(0), id(1), Some(a)), Ok(false));
        assert!(attack_problem(&shown, id(0), id(1), Some(b)).is_err(), "not its turn");
        assert!(attack_problem(&shown, id(0), id(3), Some(a)).unwrap_err().contains("too far"));
        assert!(attack_problem(&shown, id(0), id(2), Some(a)).unwrap_err().contains("same side"));
        assert_eq!(attack_problem(&shown, id(2), id(1), Some(a)), Ok(true), "a volley");
        shown.militias[2].points -= 10;
        assert!(attack_problem(&shown, id(2), id(1), Some(a)).unwrap_err().contains("moved"));

        let mut destroyed = Vec::new();
        shown.militias[1].members = 10;
        let told = strike(&mut shown, id(0), id(1), false, (1.0, 0.0), &mut destroyed);
        assert!(told.contains("is destroyed"), "{told}");
        assert_eq!(destroyed.len(), 1);
        assert_eq!((shown.militias.len(), shown.militias[0].points), (3, 0), "gone, and the attacker's turn is over");
        assert!(attack_problem(&shown, shown.militias[0].id, shown.militias[2].id, Some(a)).is_err());
    }
}
