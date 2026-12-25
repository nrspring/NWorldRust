//! Armies: militia, soldiers, archers and cavalry of one country put together for a while so that they move as one. Each stays
//! the unit it was, with its own members, kind, upkeep and movement points; an army only says which of them march together.
//!
//! The units of an army stand in one place. Moving any of them moves them all, as far as the one with the fewest movement points
//! left can go, so an army marches at the speed of its slowest. On the map an army is one piece of its own, standing where its
//! biggest unit does; on the
//! battle map (see [`crate::battle`]) each unit stands for itself. A unit that goes into a fort or aboard a ship, or is given to
//! another country, leaves its army. An army can be just one unit, which is how it starts: the player starts one with a unit, and
//! the rest of its units are moved onto it (see [`crate::join_prompt`]).
//!
//! People can travel with an army too: a person of the same country who joins it stands where it does, goes where it goes at no cost
//! to them or to it, and is not shown for themselves. They join as a unit does, by walking up to it and saying yes (see
//! [`crate::arrival`]), and leave from the army's popup. They are not units: an army is still its militia, and with no militia of their
//! country left in it they travel with nobody.
//!
//! An army has a name, which the player can change. Until they do it is called by the first part of its id.

use macroquad::prelude::*;
use serde::{Deserialize, Serialize};

use crate::day::DaySave;
use crate::format;
use crate::ids::{ArmyId, MilitiaId, PersonId};
use crate::militia::Militia;
use crate::person::Person;
use crate::newsreel::{Event, News};
use crate::text;

/// The most characters an army's name can have.
pub const MAX_NAME_CHARS: usize = crate::militia::MAX_NAME_CHARS;

/// How far apart two units can stand and be moved onto each other, to be asked about marching together, in meters.
pub const JOIN_REACH: f32 = 60.0;

/// Whether two units stand next to each other: within [`JOIN_REACH`].
pub fn are_next_to(a: &Militia, b: &Militia) -> bool {
    (a.x - b.x).hypot(a.z - b.z) <= JOIN_REACH
}

/// The name the player gave an army. One that isn't here has the name it started with (see [`default_name`]).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ArmyName {
    pub id: ArmyId,
    pub name: String,
}

/// What an army with this id is called until it is renamed, like "Army 3f9a2b1c".
pub fn default_name(id: ArmyId) -> String {
    format!("Army {}", id.short())
}

/// The units of `militias` in the same army as `unit`, `unit` among them, in the order they are there. Just `unit` if it is in
/// none, or is the only one left of one.
pub fn members_in<'a>(militias: &'a [Militia], unit: &'a Militia) -> Vec<&'a Militia> {
    let together: Vec<&Militia> = match unit.army {
        Some(army) => militias.iter().filter(|m| m.army == Some(army)).collect(),
        None => Vec::new(),
    };
    if together.len() > 1 {
        together
    } else {
        vec![unit]
    }
}

/// The unit of `units` that stands for them all on the map: the one with the most members, and of those as big as each other, the
/// first.
fn leader_of<'a>(units: &[&'a Militia]) -> Option<&'a Militia> {
    units.iter().copied().reduce(|best, m| if m.members > best.members { m } else { best })
}

/// Whether `unit` marches in an army behind another of `militias`, and so isn't shown for itself.
pub fn is_follower(militias: &[Militia], unit: &Militia) -> bool {
    unit.army.is_some() && leader_of(&members_in(militias, unit)).is_some_and(|leader| leader.id != unit.id)
}

/// An army name as typed, tidied up. An error says what is wrong with it.
pub fn clean_name(typed: &str) -> Result<String, String> {
    text::clean(typed, MAX_NAME_CHARS, "a name for your army")
}

impl DaySave {
    /// The units that march with the militia with this id, itself among them. Just itself if it is in no army, and nothing if
    /// there is no such militia.
    pub fn army_of(&self, id: MilitiaId) -> Vec<&Militia> {
        self.militia(id).map_or_else(Vec::new, |unit| members_in(&self.militias, unit))
    }

    /// The army the militia with this id marches in, if it marches with others.
    pub fn army_id_of(&self, id: MilitiaId) -> Option<ArmyId> {
        self.militia(id).and_then(|m| m.army)
    }

    /// The units of the army with this id, in the order they are in the day. Nothing if there is no such army.
    pub fn army_units(&self, army: ArmyId) -> Vec<&Militia> {
        self.militias.iter().filter(|m| m.army == Some(army)).collect()
    }

    /// The army the person with this id travels with, if they do: one that has a unit of their own country, and they are on the map and
    /// not in a fort or aboard a ship.
    pub fn person_army(&self, id: PersonId) -> Option<ArmyId> {
        let person = self.person(id)?;
        let (army, country) = (person.army?, person.country?);
        (person.at.is_some() && !person.is_inside() && self.militias.iter().any(|m| m.army == Some(army) && m.country == country)).then_some(army)
    }

    /// The people who travel with the army with this id, in the order they are in the day.
    pub fn army_people(&self, army: ArmyId) -> Vec<&Person> {
        self.people.iter().filter(|p| self.person_army(p.id) == Some(army)).collect()
    }

    /// Why the person with this id can't join the army that the militia `target` is in, or `None` if they can. `regions` says which map
    /// region each stands in, `target`'s first. They have to be of one country, in one region, both on the map and not in a fort or
    /// aboard a ship, and not with the army already.
    pub fn join_person_problem(&self, target: MilitiaId, person: PersonId, regions: (Option<u16>, Option<u16>)) -> Option<String> {
        let (Some(unit), Some(who)) = (self.militia(target), self.person(person)) else { return Some("There is no such army or person.".to_owned()) };
        let Some(army) = unit.army else { return Some(format!("{} is not in an army.", unit.title())) };
        if who.at.is_none() {
            return Some(format!("{} is not on the map yet.", who.name));
        }
        if unit.is_inside() || who.is_inside() {
            return Some(format!("{} has to be on the map, out of any fort or ship, to travel with an army.", if unit.is_inside() { unit.title() } else { who.name.as_str() }));
        }
        match who.country {
            None => return Some(format!("{} is a nomad, and belongs to no country.", who.name)),
            Some(country) if country != unit.country => return Some(format!("{} and {} belong to different countries.", who.name, self.army_name(army))),
            Some(_) => {}
        }
        if self.person_army(person) == Some(army) {
            return Some(format!("{} travels with {} already.", who.name, self.army_name(army)));
        }
        if regions.0.is_none() || regions.0 != regions.1 {
            return Some(format!("{} and {} are not in the same region.", who.name, self.army_name(army)));
        }
        None
    }

    /// Makes the person with this id travel with the army that the militia `target` is in, standing where it does. This is reported in
    /// the newsreel. An error says why it can't be done.
    pub fn join_person(&mut self, target: MilitiaId, person: PersonId, regions: (Option<u16>, Option<u16>)) -> Result<(), String> {
        if let Some(problem) = self.join_person_problem(target, person, regions) {
            return Err(problem);
        }
        let unit = self.militia(target).ok_or("There is no such army.")?;
        let (army, at) = (unit.army, (unit.x, unit.z));
        let army_name = army.map(|a| self.army_name(a)).unwrap_or_default();
        let who = self.people.iter_mut().find(|p| p.id == person).ok_or("There is no such person.")?;
        (who.army, who.at) = (army, Some(at));
        let name = who.name.clone();
        self.newsreel.push(News::about(person, Event::PersonJoinedArmy { name, army: army_name }));
        Ok(())
    }

    /// Takes the person with this id out of the army they travel with, to stand at `at`. This is reported in the newsreel. An error says
    /// why it can't be done.
    pub fn leave_army_person(&mut self, id: PersonId, at: Vec2) -> Result<(), String> {
        if !at.x.is_finite() || !at.y.is_finite() {
            return Err("That is not a place on the map.".to_owned());
        }
        let army = self.person_army(id).ok_or("They do not travel with an army.")?;
        let army_name = self.army_name(army);
        let who = self.people.iter_mut().find(|p| p.id == id).ok_or("There is no such person.")?;
        (who.army, who.at) = (None, Some((at.x, at.y)));
        let name = who.name.clone();
        self.newsreel.push(News::about(id, Event::PersonLeftArmy { name, army: army_name }));
        Ok(())
    }

    /// Which of the militia `picked` and `other`, if either, joins the army of the other, when the player puts one onto the other: the
    /// army is the one in an army (`picked`'s if both are, so `other` joins it), and the one that joins is the one that is not in an
    /// army, or else `other`. They have to be of the country being played, on the map and next to each other, and not together already.
    /// It is given as the unit that stays and then the one that joins.
    pub fn join_pair(&self, picked: MilitiaId, other: MilitiaId) -> Option<(MilitiaId, MilitiaId)> {
        let (a, b) = (self.militia(picked)?, self.militia(other)?);
        let playable = picked != other && a.country == b.country && self.player_country().is_some_and(|c| c.id == a.country) && !a.is_inside() && !b.is_inside() && are_next_to(a, b);
        if !playable || self.army_of(picked).iter().any(|m| m.id == other) {
            return None;
        }
        match (a.army.is_some(), b.army.is_some()) {
            (_, true) => Some((other, picked)),
            (true, false) => Some((picked, other)),
            (false, false) => None,
        }
    }

    /// What the army with this id is called.
    pub fn army_name(&self, army: ArmyId) -> String {
        self.armies.iter().find(|a| a.id == army).map_or_else(|| default_name(army), |a| a.name.clone())
    }

    /// Gives the army with this id a new name, which is reported in the newsreel unless it is the name it has. An error says
    /// why it can't be done.
    pub fn rename_army(&mut self, army: ArmyId, typed: &str) -> Result<(), String> {
        let name = clean_name(typed)?;
        let first = self.army_units(army).first().map(|m| m.id).ok_or("There is no such army.")?;
        let from = self.army_name(army);
        if from != name {
            self.armies.retain(|a| a.id != army);
            self.armies.push(ArmyName { id: army, name: name.clone() });
            self.newsreel.push(News::about(first, Event::ArmyRenamed { from, to: name }));
        }
        Ok(())
    }

    /// Forgets the names of the armies that are no more.
    pub(crate) fn forget_gone_armies(&mut self) {
        let mut armies = std::mem::take(&mut self.armies);
        armies.retain(|a| !self.army_units(a.id).is_empty());
        self.armies = armies;
    }

    /// Whether the militia with this id is in an army, which may be of only itself.
    pub fn in_army(&self, id: MilitiaId) -> bool {
        self.militia(id).is_some_and(|m| m.army.is_some())
    }

    /// Why the militia with this id can't start an army, or `None` if it can: it has to be on the map, out of any fort or ship, and
    /// in no army already.
    pub fn start_army_problem(&self, id: MilitiaId) -> Option<String> {
        let Some(unit) = self.militia(id) else { return Some("There is no such militia.".to_owned()) };
        if unit.army.is_some() {
            return Some(format!("{} is in an army already.", unit.title()));
        }
        if unit.is_inside() {
            return Some(format!("{} has to be on the map, out of any fort or ship, to start an army.", unit.title()));
        }
        None
    }

    /// Starts an army of the militia with this id alone. Others join it by being moved onto it (see [`DaySave::join_army`]). This is
    /// reported in the newsreel. An error says why it can't be done.
    pub fn start_army(&mut self, id: MilitiaId) -> Result<(), String> {
        if let Some(problem) = self.start_army_problem(id) {
            return Err(problem);
        }
        let unit = self.militias.iter_mut().find(|m| m.id == id).ok_or("There is no such militia.")?;
        unit.army = Some(ArmyId::new());
        let name = unit.title().to_owned();
        self.newsreel.push(News::about(id, Event::ArmyStarted { name }));
        Ok(())
    }

    /// The movement points the militia with this id has to march with: its own, or in an army, the fewest any of them has.
    pub fn marching_points(&self, id: MilitiaId) -> u32 {
        self.army_of(id).iter().map(|m| m.points).min().unwrap_or(0)
    }

    /// The movement points the militia with this id gets to march with each day: its own, or in an army, those of the slowest.
    pub fn marching_daily_points(&self, id: MilitiaId) -> u32 {
        self.army_of(id).iter().map(|m| m.daily_points()).min().unwrap_or(0)
    }

    /// What to call the militia with this id where it is moved: its name, or in an army, the army's.
    pub fn marching_title(&self, id: MilitiaId) -> String {
        match self.army_id_of(id) {
            Some(army) => self.army_name(army),
            None => self.militia(id).map_or_else(String::new, |m| m.title().to_owned()),
        }
    }

    /// Why the militia `other` can't join the militia `unit` in an army, or `None` if it can. `regions` says which map region each
    /// is in, `unit`'s first. They have to be of one country, in one region, on the map, and not together already.
    pub fn join_problem(&self, unit: MilitiaId, other: MilitiaId, regions: (Option<u16>, Option<u16>)) -> Option<String> {
        let (Some(first), Some(second)) = (self.militia(unit), self.militia(other)) else { return Some("There is no such militia.".to_owned()) };
        if unit == other || self.army_of(unit).iter().any(|m| m.id == other) {
            return Some(format!("{} marches with {} already.", second.title(), first.title()));
        }
        if first.country != second.country {
            return Some(format!("{} and {} belong to different countries.", first.title(), second.title()));
        }
        if let Some(inside) = [first, second].into_iter().find(|m| m.is_inside()) {
            return Some(format!("{} has to be on the map, out of any fort or ship, to march in an army.", inside.title()));
        }
        if regions.0.is_none() || regions.0 != regions.1 {
            return Some(format!("{} and {} are not in the same region.", first.title(), second.title()));
        }
        None
    }

    /// Puts the militia `other`, and any that march with it, into one army with the militia `unit`, where `unit` stands. Each keeps
    /// its own movement points. This is reported in the newsreel. An error says why it can't be done.
    pub fn join_army(&mut self, unit: MilitiaId, other: MilitiaId, regions: (Option<u16>, Option<u16>)) -> Result<(), String> {
        if let Some(problem) = self.join_problem(unit, other, regions) {
            return Err(problem);
        }
        let joining: Vec<MilitiaId> = self.army_of(other).iter().map(|m| m.id).collect();
        let joining_army = self.army_id_of(other);
        let name = self.marching_title(other);
        let first = self.militia(unit).ok_or("There is no such militia.")?;
        // An army that is already there keeps its id, and so its name: `unit`'s, or else the one that is joining it.
        let army = self.army_id_of(unit).or_else(|| self.army_id_of(other)).unwrap_or_else(ArmyId::new);
        let (at, with) = ((first.x, first.z), first.title().to_owned());
        for militia in self.militias.iter_mut() {
            if militia.id == unit {
                militia.army = Some(army);
            } else if joining.contains(&militia.id) {
                militia.army = Some(army);
                (militia.x, militia.z) = at;
            }
        }
        // The people who travelled with the army that joined go with it, and travel with the army that is made.
        for person in self.people.iter_mut().filter(|p| joining_army.is_some() && p.army == joining_army) {
            (person.army, person.at) = (Some(army), Some(at));
        }
        let units = self.army_of(unit).len() as u32;
        self.newsreel.push(News::about(unit, Event::ArmyJoined { name, with, units }));
        Ok(())
    }

    /// Takes the militia with this id out of its army, to stand at `at`. This is reported in the newsreel. An error says why it
    /// can't be done.
    pub fn leave_army(&mut self, id: MilitiaId, at: Vec2) -> Result<(), String> {
        if !at.x.is_finite() || !at.y.is_finite() {
            return Err("That is not a place on the map.".to_owned());
        }
        let others: Vec<MilitiaId> = self.army_of(id).iter().map(|m| m.id).filter(|&m| m != id).collect();
        if others.is_empty() {
            return Err(if self.in_army(id) { "It is the only unit in its army: break the army up instead." } else { "It is not in an army." }.to_owned());
        }
        let unit = self.militias.iter_mut().find(|m| m.id == id).ok_or("There is no such militia.")?;
        unit.army = None;
        (unit.x, unit.z) = (at.x, at.y);
        let name = unit.title().to_owned();
        self.newsreel.push(News::about(id, Event::ArmyLeft { name }));
        Ok(())
    }

    /// Breaks up the army the militia with this id is in: each unit marches for itself again, those in `spots` standing where it
    /// says, and the rest where they are. This is reported in the newsreel. An error says why it can't be done.
    pub fn break_up_army(&mut self, id: MilitiaId, spots: &[(MilitiaId, Vec2)]) -> Result<(), String> {
        if !self.in_army(id) {
            return Err("It is not in an army.".to_owned());
        }
        let units: Vec<MilitiaId> = self.army_of(id).iter().map(|m| m.id).collect();
        // The people who travelled with it are on their own where they stand.
        let army = self.army_id_of(id);
        for person in self.people.iter_mut().filter(|p| army.is_some() && p.army == army) {
            person.army = None;
        }
        for militia in self.militias.iter_mut().filter(|m| units.contains(&m.id)) {
            militia.army = None;
            if let Some((_, at)) = spots.iter().find(|(m, at)| *m == militia.id && at.x.is_finite() && at.y.is_finite()) {
                (militia.x, militia.z) = (at.x, at.y);
            }
        }
        let name = self.militia(id).map_or_else(String::new, |m| m.title().to_owned());
        self.newsreel.push(News::about(id, Event::ArmyBrokenUp { name, units: format::thousands(units.len() as u32) }));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn two_units_are_next_to_each_other_within_60_meters() {
        let mut day = DaySave::new(crate::calendar::Date::FIRST, "x");
        day.found_country("Aldoria").unwrap();
        let id = day.countries[0].id;
        day.add_money(id, 100_000).unwrap();
        day.found_city("Port Aldor", 0.0, 0.0, Some(1)).unwrap();
        day.cities[0].population = 5_000;
        day.raise_militia(day.cities[0].id, 100, vec2(0.0, 0.0)).unwrap();
        let at = |x: f32| Militia { x, ..day.militias[0].clone() };
        let (a, b, c) = (at(0.0), at(59.0), at(61.0));
        assert!(are_next_to(&a, &b) && !are_next_to(&a, &c));
    }

    use super::*;
    use crate::calendar::Date;
    use crate::militia::Class;

    const HERE: Option<u16> = Some(1);
    const BOTH: (Option<u16>, Option<u16>) = (HERE, HERE);

    /// A day with Aldoria and a militia of its for each of `sizes` members, 100 m apart.
    fn day_with(sizes: &[u32]) -> (DaySave, Vec<MilitiaId>) {
        let mut day = DaySave::new(Date::FIRST, "Assets/map.nworld");
        day.found_country("Aldoria").unwrap();
        day.add_money(day.countries[0].id, 1_000_000).unwrap();
        for (n, &size) in sizes.iter().enumerate() {
            let x = n as f32 * 100.0;
            day.found_city(&format!("City {n}"), x * 10.0, 500.0, None).unwrap();
            day.cities[n].population = 100_000;
            day.raise_militia(day.cities[n].id, size, vec2(x, 0.0)).unwrap();
        }
        let ids = day.militias.iter().map(|m| m.id).collect();
        (day, ids)
    }

    #[test]
    fn units_that_join_stand_together_and_move_as_far_as_the_one_with_the_fewest_points() {
        let (mut day, ids) = day_with(&[100, 300, 200]);
        let [a, b, c] = ids[..] else { panic!() };
        // The third is cavalry, with twice the points.
        day.militias[2].set_class(Class::Cavalry);
        day.militias[2].points = 400;
        day.join_army(a, b, BOTH).unwrap();
        day.join_army(a, c, BOTH).unwrap();

        assert_eq!(day.army_of(c).iter().map(|m| m.id).collect::<Vec<_>>(), [a, b, c]);
        assert!(day.militias.iter().all(|m| (m.x, m.z) == (0.0, 0.0)), "they stand where the one joined does");
        assert_eq!((day.marching_points(c), day.marching_daily_points(c), day.marching_title(c).as_str()), (200, 200, default_name(day.militias[0].army.unwrap()).as_str()));
        // The biggest stands for them on the map.
        let followers: Vec<bool> = day.militias.iter().map(|m| is_follower(&day.militias, m)).collect();
        assert_eq!(followers, [true, false, true]);
        assert_eq!(day.newsreel.last().unwrap().headline(&day), format!("{} joins {} in an army of 3 units", day.militia(c).unwrap().title(), day.militia(a).unwrap().title()));

        // Moving any of them moves them all, and takes the same from each.
        assert!(day.move_militia(c, vec2(50.0, 0.0), 201, HERE).unwrap_err().contains("only 200 movement points"));
        day.move_militia(c, vec2(50.0, 0.0), 150, HERE).unwrap();
        assert!(day.militias.iter().all(|m| (m.x, m.z) == (50.0, 0.0)));
        assert_eq!(day.militias.iter().map(|m| m.points).collect::<Vec<_>>(), [50, 50, 250]);
        assert_eq!(day.newsreel.last().unwrap().headline(&day), "An army of 3 units marches to region 1, spending 150 movement points");

        // It is saved, and carries forward to a day on which the slowest still sets the pace.
        let saved: DaySave = serde_json::from_str(&serde_json::to_string(&day).unwrap()).unwrap();
        assert_eq!(saved, day);
        let mut tomorrow = day.following(day.date.next());
        tomorrow.rest_militia();
        assert_eq!(tomorrow.marching_points(a), 200);

        // The cavalry rides on with what it has left once it is out of the army.
        day.leave_army(c, vec2(80.0, 0.0)).unwrap();
        assert!(!day.in_army(c) && day.in_army(a));
        assert_eq!((day.marching_points(c), day.marching_points(a)), (250, 50));
        assert_eq!(day.militia(c).map(|m| (m.x, m.z)), Some((80.0, 0.0)));
        assert!(day.leave_army(c, vec2(0.0, 0.0)).unwrap_err().contains("not in an army"));
    }

    #[test]
    fn an_army_is_broken_up_or_stays_as_one_when_one_is_left_and_only_neighbors_of_one_country_can_make_one() {
        let (mut day, ids) = day_with(&[100, 100, 100, 100]);
        let [a, b, c, d] = ids[..] else { panic!() };
        assert!(day.join_army(a, a, BOTH).unwrap_err().contains("already"));
        assert!(day.join_army(a, b, (HERE, Some(2))).unwrap_err().contains("same region"));
        assert!(day.join_army(a, b, (None, None)).unwrap_err().contains("same region"));
        day.found_country("Brevon").unwrap();
        day.set_militia_country(d, day.countries[1].id).unwrap();
        assert!(day.join_army(a, d, BOTH).unwrap_err().contains("different countries"));

        // Two armies become one.
        day.join_army(a, b, BOTH).unwrap();
        day.join_army(c, a, BOTH).unwrap();
        assert_eq!(day.army_of(a).len(), 3);

        // Given to another country, a unit leaves it; left with one, it is still an army, of one.
        day.set_militia_country(b, day.countries[1].id).unwrap();
        assert_eq!(day.army_of(a).len(), 2);
        assert!(!day.in_army(b));
        day.disband_militia(c).unwrap();
        assert!(day.in_army(a) && day.army_of(a).len() == 1 && !is_follower(&day.militias, day.militia(a).unwrap()));
        assert!(day.leave_army(a, vec2(0.0, 0.0)).unwrap_err().contains("only unit"));

        // Broken up, each stands where it is told, or stays.
        day.set_militia_country(b, day.countries[0].id).unwrap();
        day.join_army(a, b, BOTH).unwrap();
        day.break_up_army(a, &[(b, vec2(30.0, 0.0))]).unwrap();
        assert!(!day.in_army(a) && !day.in_army(b));
        assert_eq!(day.militia(b).map(|m| (m.x, m.z)), Some((30.0, 0.0)));
        assert!(day.break_up_army(a, &[]).is_err());
    }

    #[test]
    fn an_army_keeps_the_name_it_is_given_until_it_is_no_more() {
        let (mut day, ids) = day_with(&[100, 100, 100]);
        let [a, b, c] = ids[..] else { panic!() };
        day.join_army(a, b, BOTH).unwrap();
        let army = day.army_id_of(a).unwrap();
        assert_eq!(day.army_name(army), default_name(army));

        day.rename_army(army, "  Northern Host ").unwrap();
        assert_eq!(day.newsreel.last().unwrap().headline(&day), format!("{} is renamed Northern Host", default_name(army)));
        let before = day.clone();
        day.rename_army(army, "Northern Host").unwrap();
        assert!(day.rename_army(army, "  ").is_err() && day.rename_army(ArmyId::new(), "Host").is_err());
        assert_eq!(day, before);

        // A unit that joins it, or that it is brought to, marches under its name.
        day.join_army(c, a, BOTH).unwrap();
        assert_eq!((day.army_id_of(c), day.marching_title(c).as_str()), (Some(army), "Northern Host"));
        let saved: DaySave = serde_json::from_str(&serde_json::to_string(&day).unwrap()).unwrap();
        assert_eq!(saved, day);
        assert_eq!(day.following(day.date.next()).army_name(army), "Northern Host");

        // Broken up, it is gone: the next day forgets its name, and a new army is not called by it.
        day.break_up_army(a, &[]).unwrap();
        assert!(day.army_units(army).is_empty() && day.following(day.date.next()).armies.is_empty());
        day.join_army(a, b, BOTH).unwrap();
        assert_ne!(day.army_id_of(a), Some(army));
    }

    #[test]
    fn a_unit_that_goes_into_a_fort_or_is_split_off_is_not_in_the_army() {
        let (mut day, ids) = day_with(&[100, 100, 50]);
        let [a, b, c] = ids[..] else { panic!() };
        day.add_resource(day.countries[0].id, nworld_map::world::Resource::Stone, 5_000).unwrap();
        day.add_resource(day.countries[0].id, nworld_map::world::Resource::Forest, 5_000).unwrap();
        day.claim_region(1).unwrap();
        day.build_fort(0.0, 0.0, HERE).unwrap();
        day.join_army(a, b, BOTH).unwrap();
        day.join_army(a, c, BOTH).unwrap();

        day.split_militia(a, 10, vec2(30.0, 0.0)).unwrap();
        assert!(!day.in_army(day.militias[3].id), "the group split off stands apart");
        day.enter_fort(day.forts[0].id, b, HERE).unwrap();
        assert!(!day.in_army(b));
        assert_eq!(day.army_of(a).iter().map(|m| m.id).collect::<Vec<_>>(), [a, c]);
        assert!(day.join_army(a, b, BOTH).unwrap_err().contains("out of any fort"));
    }

    #[test]
    fn a_person_travels_with_an_army_standing_where_it_does_and_going_where_it_goes_for_nothing() {
        let (mut day, ids) = day_with(&[100, 300]);
        let [a, b] = ids[..] else { panic!() };
        day.start_army(b).unwrap();
        day.found_person("Mara Voss", "President", "Head of State").unwrap();
        let mara = day.people[0].id;
        assert!(day.join_person(b, mara, BOTH).unwrap_err().contains("not on the map"));
        day.place_person(mara, vec2(130.0, 0.0), HERE).unwrap();
        assert!(day.join_person_problem(a, mara, BOTH).unwrap().contains("is not in an army"));
        assert!(day.join_person_problem(b, mara, (HERE, Some(2))).unwrap().contains("not in the same region"));

        day.join_person(b, mara, BOTH).unwrap();
        let army = day.army_id_of(b).unwrap();
        assert_eq!((day.person_army(mara), day.people[0].position()), (Some(army), Some(vec2(100.0, 0.0))));
        assert_eq!(day.army_people(army).len(), 1);
        assert_eq!(day.newsreel.last().unwrap().headline(&day), format!("Mara Voss joins {}", day.army_name(army)));
        assert!(day.join_person_problem(b, mara, BOTH).unwrap().contains("travels with"));

        // Where the army goes, they go, with their points as they were; alone they can't go anywhere.
        day.move_militia(b, vec2(50.0, 0.0), 30, HERE).unwrap();
        assert_eq!((day.people[0].position(), day.people[0].points), (Some(vec2(50.0, 0.0)), crate::movement::DAILY_POINTS));
        assert!(day.move_person(mara, vec2(0.0, 0.0), 10, HERE).unwrap_err().contains("travels with"));

        // They leave where they are told, and are on their own again.
        assert!(day.leave_army_person(mara, vec2(f32::NAN, 0.0)).is_err());
        day.leave_army_person(mara, vec2(60.0, 5.0)).unwrap();
        assert_eq!((day.person_army(mara), day.people[0].position()), (None, Some(vec2(60.0, 5.0))));
        assert_eq!(day.newsreel.last().unwrap().headline(&day), format!("Mara Voss leaves {}", day.army_name(army)));
        assert!(day.leave_army_person(mara, vec2(0.0, 0.0)).unwrap_err().contains("do not travel"));
        day.move_person(mara, vec2(0.0, 0.0), 10, HERE).unwrap();
    }

    #[test]
    fn people_with_an_army_that_joins_another_go_with_it_and_are_let_go_when_it_is_broken_up() {
        let (mut day, ids) = day_with(&[100, 300, 200]);
        let [a, b, _c] = ids[..] else { panic!() };
        day.start_army(a).unwrap();
        day.start_army(b).unwrap();
        day.found_person("Mara Voss", "President", "Head of State").unwrap();
        let mara = day.people[0].id;
        day.place_person(mara, vec2(120.0, 0.0), HERE).unwrap();
        day.join_person(b, mara, BOTH).unwrap();
        // Their army joins a's: they now travel with the army that is made, standing where a does.
        day.join_army(a, b, BOTH).unwrap();
        assert_eq!((day.person_army(mara), day.people[0].position()), (day.army_id_of(a), Some(vec2(0.0, 0.0))));
        assert_eq!(day.army_people(day.army_id_of(a).unwrap()).len(), 1);

        // They travel with nobody when the army is broken up, or if they change country.
        day.break_up_army(a, &[]).unwrap();
        assert_eq!(day.person_army(mara), None);
        day.start_army(a).unwrap();
        day.join_person(a, mara, BOTH).unwrap();
        day.set_person_country(mara, None).unwrap();
        assert_eq!(day.person_army(mara), None);
        assert!(day.join_person_problem(a, mara, BOTH).unwrap().contains("nomad"));
    }

    #[test]
    fn a_person_in_an_army_with_no_unit_of_their_country_left_travels_with_nobody() {
        let (mut day, ids) = day_with(&[100]);
        let a = ids[0];
        day.start_army(a).unwrap();
        day.found_person("Mara Voss", "President", "Head of State").unwrap();
        let mara = day.people[0].id;
        day.place_person(mara, vec2(10.0, 0.0), HERE).unwrap();
        day.join_person(a, mara, BOTH).unwrap();
        day.disband_militia(a).unwrap();
        assert_eq!(day.person_army(mara), None);
        day.move_person(mara, vec2(0.0, 0.0), 10, HERE).unwrap();
    }

    #[test]
    fn putting_one_unit_onto_another_makes_the_one_in_an_army_the_army_either_way_about() {
        let (mut day, ids) = day_with(&[100, 300, 200]);
        let [a, b, c] = ids[..] else { panic!() };
        day.militias[1].x = 40.0;
        day.militias[2].x = 400.0;
        // Neither is in an army: nothing to join.
        assert_eq!(day.join_pair(a, b), None);
        day.start_army(b).unwrap();
        // The unit onto the army, and the army onto the unit.
        assert_eq!(day.join_pair(a, b), Some((b, a)));
        assert_eq!(day.join_pair(b, a), Some((b, a)));
        // Not itself, not too far, and not what it is in already.
        assert_eq!(day.join_pair(b, b), None);
        assert_eq!(day.join_pair(c, b), None);
        day.join_army(b, a, BOTH).unwrap();
        assert_eq!((day.join_pair(a, b), day.join_pair(b, a)), (None, None));
        // Two armies: the one that is put onto the other joins it.
        day.militias[2].x = 40.0;
        day.start_army(c).unwrap();
        assert_eq!(day.join_pair(c, b), Some((b, c)));
        // Only for the country being played.
        day.found_country("Brevon").unwrap();
        let brevon = day.countries[1].id;
        day.militias[2].country = brevon;
        assert_eq!(day.join_pair(c, b), None);
    }
}
