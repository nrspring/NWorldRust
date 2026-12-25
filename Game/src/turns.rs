//! The turns of a battle (see [`crate::battle`]), which has a time of its own, apart from the days of the game. The countries
//! take turns, and in its turn a country moves its units. The one that owns the ground is defending it and goes first; where
//! none of those fighting does, who goes first is drawn by lot.
//!
//! What is moved is the battle map's own copy of the day, in which the movement points a unit has are what it has left of
//! its turn: all it gets in a day when the turn begins, spent [`TURN_SHARE`] times as fast as on the main map, and none at
//! all while it is another country's turn.

use macroquad::prelude::*;
use nworld_map::world::World;

use crate::day::DaySave;
use crate::formation::SPACING;
use crate::idle_units::Unit;
use crate::ids::CountryId;
use crate::movement::{self, Network, Reach, DAILY_POINTS};

/// A unit goes this many times less far in a turn of a battle than in a day.
pub const TURN_SHARE: u32 = 4;

/// Whose turn it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Turns {
    /// The countries fighting, in the order they take their turns.
    order: Vec<CountryId>,
    now: usize,
    /// How many times round it has been, from 1.
    pub round: u32,
    /// The country that owns the ground, if it is one of those fighting.
    pub defender: Option<CountryId>,
}

impl Turns {
    /// The turns for the countries `sides` on ground that `owner` owns, `random` giving numbers from 0 up to 1. The owner
    /// goes first, and the rest in an order drawn by lot.
    pub fn new(mut sides: Vec<CountryId>, owner: Option<CountryId>, random: &mut dyn FnMut() -> f32) -> Self {
        for k in (1..sides.len()).rev() {
            sides.swap(k, ((random() * (k + 1) as f32) as usize).min(k));
        }
        let defender = owner.filter(|id| sides.contains(id));
        sides.sort_by_key(|id| Some(*id) != defender);
        Self { order: sides, now: 0, round: 1, defender }
    }

    /// The country whose turn it is, if any is fighting.
    pub fn country(&self) -> Option<CountryId> {
        self.order.get(self.now).copied()
    }

    /// The countries still in the battle, in the order they take their turns.
    pub fn sides(&self) -> &[CountryId] {
        &self.order
    }

    /// Leaves in the battle only the countries `keep` says, and returns whether that makes it another country's turn.
    pub fn keep_only(&mut self, keep: impl Fn(CountryId) -> bool) -> bool {
        let before = self.country();
        let gone_before_now = self.order[..self.now].iter().filter(|id| !keep(**id)).count();
        self.order.retain(|id| keep(*id));
        self.now -= gone_before_now;
        if self.now >= self.order.len() {
            self.now = 0;
            self.round += 1;
        }
        self.country() != before
    }

    /// Ends the turn, and it is the next country's.
    pub fn end(&mut self) {
        self.now += 1;
        if self.now >= self.order.len() {
            self.now = 0;
            self.round += 1;
        }
    }
}

/// The countries with militia or ships in `shown`, which are those fighting, in the order the game has them.
pub fn sides(shown: &DaySave) -> Vec<CountryId> {
    let there = |id: CountryId| shown.militias.iter().any(|m| m.country == id) || shown.ships.iter().any(|s| s.country == id);
    shown.countries.iter().map(|c| c.id).filter(|&id| there(id)).collect()
}

/// Begins the turn of `country`: its units have all their points, and nobody else has any.
pub fn begin(shown: &mut DaySave, country: CountryId) {
    for m in &mut shown.militias {
        m.points = if m.country == country { m.daily_points() } else { 0 };
    }
    for s in &mut shown.ships {
        s.points = if s.country == country { DAILY_POINTS } else { 0 };
    }
    for p in &mut shown.people {
        p.points = if p.country == Some(country) { DAILY_POINTS } else { 0 };
    }
}

/// The country `unit` belongs to.
pub fn country_of(shown: &DaySave, unit: Unit) -> Option<CountryId> {
    match unit {
        Unit::Militia(id) => shown.militia(id).map(|m| m.country),
        Unit::Ship(id) => shown.ship(id).map(|s| s.country),
        Unit::Person(id) => shown.person(id).and_then(|p| p.country),
    }
}

/// Where `unit` stands, if it is on the map for itself, out of any fort or ship.
fn position(shown: &DaySave, unit: Unit) -> Option<Vec2> {
    match unit {
        Unit::Militia(id) => shown.militia(id).filter(|m| !m.is_inside()).map(|m| vec2(m.x, m.z)),
        Unit::Ship(id) => shown.ship(id).map(|s| vec2(s.x, s.z)),
        Unit::Person(id) => shown.person(id).filter(|p| !p.is_inside()).and_then(|p| p.position()),
    }
}

/// Every unit on the map for itself, with whose it is and where.
fn standing(shown: &DaySave) -> impl Iterator<Item = (Unit, Option<CountryId>, Vec2)> + '_ {
    let militia = shown.militias.iter().map(|m| Unit::Militia(m.id));
    let ships = shown.ships.iter().map(|s| Unit::Ship(s.id));
    let people = shown.people.iter().map(|p| Unit::Person(p.id));
    militia.chain(ships).chain(people).filter_map(|unit| Some((unit, country_of(shown, unit), position(shown, unit)?)))
}

/// Where `unit` can get to with what is left of its turn, in the region numbered `region`, over the ground of `world` with
/// the paths, roads and bridges of `network`. It can't leave the region, or pass close by another country's militia or ships.
pub fn reach(world: &World, network: &Network, shown: &DaySave, region: u16, unit: Unit) -> Option<Reach> {
    let from = position(shown, unit)?;
    let country = country_of(shown, unit)?;
    let foes: Vec<Vec2> = standing(shown).filter(|(other, theirs, _)| !matches!(other, Unit::Person(_)) && *theirs != Some(country)).map(|(_, _, at)| at).collect();
    let allowed = |at: Vec2| world.region_at(at.x, at.y).map(|r| r.raw()) == Some(region) && foes.iter().all(|foe| foe.distance(at) >= SPACING);
    let points = |left: u32| left as f32 / TURN_SHARE as f32;
    Some(match unit {
        Unit::Ship(id) => {
            let ship = shown.ship(id)?;
            let kind = ship.kind;
            movement::reach_by_water_where(world, &|water| kind.can_sail(water), kind.water_cost(), from, points(ship.points), &allowed)
        }
        Unit::Militia(id) => movement::reach_where(world, network, from, points(shown.militia(id)?.points), &allowed),
        Unit::Person(id) => movement::reach_where(world, network, from, points(shown.person(id)?.points), &allowed),
    })
}

/// Moves `unit` to `at`, if `reach` says it can get there, and returns the way it goes. `None` if it can't get there, or is
/// there already, and an error if somebody else is.
pub fn advance(shown: &mut DaySave, reach: &Reach, unit: Unit, at: Vec2) -> Result<Option<Vec<Vec2>>, String> {
    let Some(cost) = reach.cost_to(at).filter(|&cost| cost > 0.0) else { return Ok(None) };
    let to = reach.snap(at);
    if standing(shown).any(|(other, _, there)| other != unit && there.distance(to) < SPACING * 0.9) {
        return Err("Somebody stands there already.".to_owned());
    }
    let Some(way) = reach.route_to(at) else { return Ok(None) };
    let spent = (cost * TURN_SHARE as f32).ceil() as u32;
    match unit {
        Unit::Militia(id) => {
            if let Some(m) = shown.militias.iter_mut().find(|m| m.id == id) {
                (m.x, m.z, m.points) = (to.x, to.y, m.points.saturating_sub(spent));
            }
        }
        Unit::Ship(id) => {
            if let Some(s) = shown.ships.iter_mut().find(|s| s.id == id) {
                (s.x, s.z, s.points) = (to.x, to.y, s.points.saturating_sub(spent));
            }
        }
        Unit::Person(id) => {
            if let Some(p) = shown.people.iter_mut().find(|p| p.id == id) {
                (p.at, p.points) = (Some((to.x, to.y)), p.points.saturating_sub(spent));
            }
        }
    }
    Ok(Some(way))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::Date;
    use crate::test_support;

    #[test]
    fn the_owner_of_the_ground_goes_first_and_otherwise_it_is_drawn_by_lot() {
        let sides = vec![CountryId::new(), CountryId::new(), CountryId::new()];
        for &owner in &sides {
            let turns = Turns::new(sides.clone(), Some(owner), &mut || 0.9);
            assert_eq!((turns.country(), turns.defender, turns.round), (Some(owner), Some(owner), 1));
        }
        // With no owner, or one that isn't fighting, the draw decides.
        let first = |random: f32, owner| Turns::new(sides.clone(), owner, &mut || random).country();
        assert_ne!(first(0.0, None), first(0.99, None));
        let outsider = Turns::new(sides.clone(), Some(CountryId::new()), &mut || 0.0);
        assert_eq!((outsider.defender, outsider.country()), (None, first(0.0, None)));

        let mut turns = Turns::new(sides.clone(), Some(sides[1]), &mut || 0.0);
        let mut taken = Vec::new();
        for _ in 0..3 {
            taken.push(turns.country());
            turns.end();
        }
        assert!(sides.iter().all(|id| taken.contains(&Some(*id))), "each has a turn: {taken:?}");
        assert_eq!((turns.round, turns.country()), (2, Some(sides[1])));

        // One that drops out in its own turn hands it on; one that drops out in another's changes nothing for it.
        let mut turns = Turns::new(sides.clone(), Some(sides[0]), &mut || 0.0);
        turns.end();
        let now = turns.country().unwrap();
        let other = *turns.sides().iter().find(|id| **id != now && Some(**id) != turns.defender).unwrap();
        assert!(!turns.keep_only(|id| id != other));
        assert_eq!(turns.country(), Some(now));
        assert!(turns.keep_only(|id| id != now));
        assert_eq!((turns.country(), turns.round), (Some(sides[0]), 2), "round to the defender again");
    }

    #[test]
    fn a_unit_moves_in_its_countrys_turn_only_and_spends_the_turn_on_the_way() {
        let world = test_support::regioned_continent();
        let at = test_support::inland_spot(&world, 30.0);
        let region = world.region_at(at.x, at.y).unwrap().raw();
        let mut day = DaySave::new(Date::FIRST, "Assets/map.nworld");
        day.found_country("Aldoria").unwrap();
        day.found_country("Brevon").unwrap();
        let aldoria = day.countries[0].id;
        day.select_country(aldoria).unwrap();
        day.add_money(aldoria, 100_000).unwrap();
        day.found_city("Home", at.x, at.y, None).unwrap();
        day.cities[0].population = 2_000;
        day.raise_militia(day.cities[0].id, 50, at).unwrap();
        let unit = Unit::Militia(day.militias[0].id);

        let brevon = day.countries[1].id;
        begin(&mut day, brevon);
        let network = Network::default();
        assert_eq!(reach(&world, &network, &day, region, unit).unwrap().cells().count(), 1, "nowhere but where it is");

        begin(&mut day, aldoria);
        let found = reach(&world, &network, &day, region, unit).unwrap();
        assert_eq!(found.points(), (DAILY_POINTS / TURN_SHARE) as f32);
        assert!(found.cells().all(|(to, _)| to.distance(at) < 70.0 && world.region_at(to.x, to.y).map(|r| r.raw()) == Some(region)));
        let (to, cost) = found.cells().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        assert!(advance(&mut day, &found, unit, to).unwrap().is_some());
        let moved = &day.militias[0];
        assert_eq!((vec2(moved.x, moved.z), moved.points), (to, DAILY_POINTS.saturating_sub((cost * TURN_SHARE as f32).ceil() as u32)));
    }
}
