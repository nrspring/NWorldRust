//! Armies: militia, soldiers, archers and cavalry of one country put together for a while so that they move as one. Each stays
//! the unit it was, with its own members, kind, upkeep and movement points; an army only says which of them march together.
//!
//! The units of an army stand in one place. Moving any of them moves them all, as far as the one with the fewest movement points
//! left can go, so an army marches at the speed of its slowest. On the map an army is one piece of its own, standing where its
//! biggest unit does; on the
//! battle map (see [`crate::battle`]) each unit stands for itself. A unit that goes into a fort or aboard a ship, or is given to
//! another country, leaves its army. An army is two units or more: one left on its own is no army.
//!
//! An army has a name, which the player can change. Until they do it is called by the first part of its id.

use macroquad::prelude::*;
use serde::{Deserialize, Serialize};

use crate::day::DaySave;
use crate::format;
use crate::ids::{ArmyId, MilitiaId};
use crate::militia::Militia;
use crate::newsreel::{Event, News};
use crate::text;

/// The most characters an army's name can have.
pub const MAX_NAME_CHARS: usize = crate::militia::MAX_NAME_CHARS;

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
        self.militia(id).filter(|_| self.in_army(id)).and_then(|m| m.army)
    }

    /// The units of the army with this id, in the order they are in the day. Nothing if there is no such army, as when only
    /// one unit of it is left.
    pub fn army_units(&self, army: ArmyId) -> Vec<&Militia> {
        let units: Vec<&Militia> = self.militias.iter().filter(|m| m.army == Some(army)).collect();
        if units.len() > 1 { units } else { Vec::new() }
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

    /// Whether the militia with this id marches with others.
    pub fn in_army(&self, id: MilitiaId) -> bool {
        self.army_of(id).len() > 1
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
            return Err("It is not in an army.".to_owned());
        }
        let unit = self.militias.iter_mut().find(|m| m.id == id).ok_or("There is no such militia.")?;
        unit.army = None;
        (unit.x, unit.z) = (at.x, at.y);
        let name = unit.title().to_owned();
        // One left on its own is no army.
        if let [alone] = others[..] {
            if let Some(militia) = self.militias.iter_mut().find(|m| m.id == alone) {
                militia.army = None;
            }
        }
        self.newsreel.push(News::about(id, Event::ArmyLeft { name }));
        Ok(())
    }

    /// Breaks up the army the militia with this id is in: each unit marches for itself again, those in `spots` standing where it
    /// says, and the rest where they are. This is reported in the newsreel. An error says why it can't be done.
    pub fn break_up_army(&mut self, id: MilitiaId, spots: &[(MilitiaId, Vec2)]) -> Result<(), String> {
        let units: Vec<MilitiaId> = self.army_of(id).iter().map(|m| m.id).collect();
        if units.len() < 2 {
            return Err("It is not in an army.".to_owned());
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
    fn an_army_is_broken_up_or_ends_when_one_is_left_and_only_neighbors_of_one_country_can_make_one() {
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

        // Given to another country, a unit leaves it; left with one, there is none.
        day.set_militia_country(b, day.countries[1].id).unwrap();
        assert_eq!(day.army_of(a).len(), 2);
        assert!(!day.in_army(b));
        day.disband_militia(c).unwrap();
        assert!(!day.in_army(a) && !is_follower(&day.militias, day.militia(a).unwrap()));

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
}
