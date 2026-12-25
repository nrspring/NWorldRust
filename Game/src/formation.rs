//! How units form up on a battle map (see [`crate::battle`]). The units of an army stand close together, with soldiers and
//! militia in the center, cavalry on both sides of them and archers behind, facing the enemy. A unit in no army is a
//! formation of its own, and the people who travel with an army stand behind it.

use macroquad::prelude::*;
use nworld_map::world::World;

use crate::army;
use crate::city;
use crate::day::DaySave;
use crate::ids::{ArmyId, CountryId, MilitiaId, PersonId};
use crate::militia::Class;

/// How far apart units stand in a formation, in meters: little more than a token on a battle map is across.
pub const SPACING: f32 = 7.5;
/// The most units side by side in the center, or in a row of archers.
const MOST_ABREAST: usize = 5;
/// The least there is between the front of a formation and an enemy, in meters.
const STANDOFF: f32 = 30.0;
/// The rings round a place that is wet, high or taken where another is looked for, and how many places are tried on each.
const RINGS: usize = 12;
const TRIES: usize = 16;

/// Where each unit of a formation of units of `classes` stands, in the order given: how far to the right of its middle, and
/// how far behind its front, in meters.
pub fn slots(classes: &[Class]) -> Vec<Vec2> {
    let of = |wanted: Class| classes.iter().enumerate().filter(move |(_, c)| **c == wanted).map(|(k, _)| k);
    let center: Vec<usize> = of(Class::Soldiers).chain(of(Class::Militia)).collect();
    let riders: Vec<usize> = of(Class::Cavalry).collect();
    let archers: Vec<usize> = of(Class::Archers).collect();

    let mut found = vec![Vec2::ZERO; classes.len()];
    let mut rows = |units: &[usize], behind: f32| {
        for (row, abreast) in units.chunks(MOST_ABREAST).enumerate() {
            for (column, &k) in abreast.iter().enumerate() {
                let across = column as f32 - (abreast.len() - 1) as f32 * 0.5;
                found[k] = vec2(across * SPACING, behind + row as f32 * SPACING);
            }
        }
    };
    rows(&center, 0.0);
    // Archers alone are the front; otherwise they are behind all of the center.
    let behind = if center.is_empty() && riders.is_empty() { 0.0 } else { center.len().div_ceil(MOST_ABREAST).max(1) as f32 * SPACING };
    rows(&archers, behind);

    // The riders go to each side in turn, two deep outward and then behind.
    let half = center.len().min(MOST_ABREAST).saturating_sub(1) as f32 * 0.5 * SPACING;
    for (n, k) in riders.into_iter().enumerate() {
        let side = if n % 2 == 0 { 1.0 } else { -1.0 };
        let (column, row) = (n / 2 % 2, n / 4);
        found[k] = vec2(side * (half + (1.25 + column as f32) * SPACING), row as f32 * SPACING);
    }
    found
}

/// The number of the region at `at`, if there is one.
fn number_at(world: &World, at: Vec2) -> Option<u16> {
    world.region_at(at.x, at.y).map(|r| r.raw())
}

/// The place nearest `wanted` that is dry ground of the region numbered `region` with nobody in `taken` on it, or `wanted`
/// itself if there is none near.
fn free_spot(world: &World, wanted: Vec2, taken: &[Vec2], region: u16) -> Vec2 {
    let open = |at: Vec2| city::site_problem(world, at.x, at.y).is_none() && number_at(world, at) == Some(region) && taken.iter().all(|other| other.distance(at) >= SPACING * 0.9);
    if open(wanted) {
        return wanted;
    }
    (1..=RINGS)
        .flat_map(|ring| (0..TRIES).map(move |k| wanted + Vec2::from_angle(std::f32::consts::TAU * k as f32 / TRIES as f32) * (ring as f32 * SPACING * 0.75)))
        .find(|&at| open(at))
        .unwrap_or(wanted)
}

/// One formation: an army, or a unit in none.
struct Group {
    army: Option<ArmyId>,
    country: CountryId,
    /// Where the one that stands for it on the map is.
    at: Vec2,
    units: Vec<MilitiaId>,
    people: Vec<PersonId>,
}

/// Forms up the units of `shown`, which has only what is in the region numbered `region`, so that each stands for itself and
/// no army is shown as one. Those in forts or aboard ships stay as they are. Returns which way each of the rest faces.
pub fn form_up(world: &World, shown: &mut DaySave, region: u16) -> Vec<(MilitiaId, Vec2)> {
    // Those that stand for themselves on the map come first, so that a formation is where its army is seen to be.
    let mut order: Vec<_> = shown.militias.iter().filter(|m| !m.is_inside()).collect();
    order.sort_by_key(|m| army::is_follower(&shown.militias, m));
    let mut groups: Vec<Group> = Vec::new();
    for unit in order {
        match groups.iter_mut().find(|g| unit.army.is_some() && g.army == unit.army) {
            Some(group) => group.units.push(unit.id),
            None => {
                let people = unit.army.map_or_else(Vec::new, |army| shown.army_people(army).iter().map(|p| p.id).collect());
                groups.push(Group { army: unit.army, country: unit.country, at: vec2(unit.x, unit.z), units: vec![unit.id], people });
            }
        }
    }

    // Everyone's units and ships as they were, for where each formation's enemies are.
    let all: Vec<(CountryId, Vec2)> = shown.militias.iter().map(|m| (m.country, vec2(m.x, m.z))).chain(shown.ships.iter().map(|s| (s.country, vec2(s.x, s.z)))).collect();
    let countries: Vec<CountryId> = shown.countries.iter().map(|c| c.id).filter(|id| all.iter().any(|(c, _)| c == id)).collect();
    for militia in &mut shown.militias {
        militia.army = None;
    }

    let mut taken: Vec<Vec2> = Vec::new();
    let mut facing = Vec::new();
    for group in groups {
        let foes: Vec<Vec2> = all.iter().filter(|(c, _)| *c != group.country).map(|(_, at)| *at).collect();
        let toward = (!foes.is_empty()).then(|| foes.iter().copied().sum::<Vec2>() / foes.len() as f32 - group.at);
        // Where the enemy is in the same place, each country takes a side of its own.
        let front = toward.filter(|way| way.length() > 1.0).map_or_else(
            || {
                let n = countries.iter().position(|id| *id == group.country).unwrap_or(0);
                -Vec2::from_angle(std::f32::consts::TAU * n as f32 / countries.len().max(1) as f32)
            },
            Vec2::normalize,
        );
        // An enemy that is too near has each side fall back half of the way.
        let nearest = foes.iter().map(|at| at.distance(group.at)).fold(f32::MAX, f32::min);
        let middle = group.at - front * (STANDOFF - nearest).max(0.0) * 0.5;
        let place = |slot: Vec2| middle + front.perp() * slot.x - front * slot.y;

        let classes: Vec<Class> = group.units.iter().map(|id| shown.militia(*id).map_or(Class::Militia, |m| m.class())).collect();
        let slots = slots(&classes);
        for (id, slot) in group.units.iter().zip(&slots) {
            let Some(militia) = shown.militias.iter_mut().find(|m| m.id == *id) else { continue };
            let at = free_spot(world, place(*slot), &taken, region);
            (militia.x, militia.z) = (at.x, at.y);
            taken.push(at);
            facing.push((*id, front));
        }

        let back = slots.iter().map(|s| s.y).fold(0.0, f32::max) + SPACING;
        for (n, id) in group.people.iter().enumerate() {
            let Some(person) = shown.people.iter_mut().find(|p| p.id == *id) else { continue };
            let across = n as f32 - (group.people.len() - 1) as f32 * 0.5;
            let at = free_spot(world, place(vec2(across * SPACING, back)), &taken, region);
            person.at = Some((at.x, at.y));
            taken.push(at);
        }
    }
    facing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foot_are_in_the_center_riders_at_the_sides_and_archers_behind() {
        use Class::{Archers, Cavalry, Militia, Soldiers};
        let found = slots(&[Cavalry, Archers, Militia, Cavalry, Soldiers, Archers, Militia]);
        let foot = [found[2], found[4], found[6]];
        assert!(foot.iter().all(|s| s.y == 0.0 && s.x.abs() <= SPACING), "{found:?}");
        let (right, left) = (found[0], found[3]);
        assert!(right.x > SPACING && left.x < -SPACING && right.y == 0.0 && left.y == 0.0, "one on each side: {found:?}");
        assert!([found[1], found[5]].iter().all(|s| s.y == SPACING && s.x.abs() < SPACING), "behind the foot: {found:?}");
        for (k, a) in found.iter().enumerate() {
            assert!(found[k + 1..].iter().all(|b| a.distance(*b) >= SPACING * 0.99), "none on another: {found:?}");
        }
        assert_eq!(slots(&[Archers]), [Vec2::ZERO], "alone, archers are where they were");
    }
}
