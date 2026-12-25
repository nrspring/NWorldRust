//! A unit that has finished walking and stands next to something it could join or be trained at is asked about it. Next to an army
//! of its country it is asked whether to join it (see [`crate::join_prompt`]), and the other way about: an army that comes up to a
//! unit that isn't in one is asked whether that unit should join it, whichever country is being played by then (it may have been switched
//! while the unit walked). Next to a training building of its country, a unit that hasn't
//! been trained is asked, if its country is the one being played, whether to train it there (see [`crate::train_prompt`]). "Next to" is within 60 m. Nothing is asked that
//! couldn't be done (another region, no money, the building resting and so on): the click on the army or building, with the unit
//! picked, still says why. A unit is asked only when it arrives, so a no is not asked again until it walks somewhere again.

use macroquad::math::vec2;

use crate::army;
use crate::day::DaySave;
use crate::ids::{BarracksId, Guid, MilitiaId, PersonId};

/// A question to put to the player.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// Whether `joining` should join the army that `target` stands for.
    Join { target: MilitiaId, joining: MilitiaId },
    /// Whether the person `person` should travel with the army that `target` stands for.
    JoinPerson { target: MilitiaId, person: PersonId },
    /// Whether `unit` should be trained at the building `yard`.
    Train { yard: BarracksId, unit: MilitiaId },
}

impl Ask {
    /// Whether it has been answered some other way since it came up, or can't be asked any more.
    pub fn is_stale(&self, day: &DaySave) -> bool {
        match *self {
            Ask::Join { target, joining } => day.militia(target).is_none() || day.militia(joining).is_none() || day.army_of(joining).iter().any(|m| m.id == target),
            Ask::JoinPerson { target, person } => day.militia(target).is_none() || day.person(person).is_none() || day.militia(target).is_some_and(|t| t.army.is_some() && t.army == day.person_army(person)),
            Ask::Train { yard, unit } => day.find_barracks(yard).is_none() || day.militia(unit).is_none_or(|m| m.trained),
        }
    }
}

/// The questions to ask now that the person `arrived` has finished walking: whether to travel with an army of their country that they
/// stand next to. (`walking`, `region_of` as for [`asks`].)
pub fn person_asks(day: &DaySave, walking: &dyn Fn(Guid) -> bool, region_of: &dyn Fn(f32, f32) -> Option<u16>, arrived: PersonId) -> Vec<Ask> {
    let Some(person) = day.person(arrived).filter(|p| p.country.is_some()) else {
        return Vec::new();
    };
    let Some(at) = person.position().filter(|_| !person.is_inside() && day.person_army(arrived).is_none()) else { return Vec::new() };
    let here = region_of(at.x, at.y);
    day.militias
        .iter()
        .filter(|o| o.army.is_some() && Some(o.country) == person.country && !o.is_inside() && !army::is_follower(&day.militias, o) && !walking(o.id.into()) && vec2(o.x, o.z).distance(at) <= army::JOIN_REACH)
        .filter(|o| day.join_person_problem(o.id, arrived, (region_of(o.x, o.z), here)).is_none())
        .map(|o| Ask::JoinPerson { target: o.id, person: arrived })
        .collect()
}

/// The questions to ask now that the unit `arrived` has finished walking. `walking` says whether a unit is still on the march, and
/// `region_of` which map region a place (x and z) is in.
pub fn asks(day: &DaySave, walking: &dyn Fn(Guid) -> bool, region_of: &dyn Fn(f32, f32) -> Option<u16>, arrived: MilitiaId) -> Vec<Ask> {
    // (Of an army it is the unit that stands for it that is asked about; the rest march behind it.)
    let Some(unit) = day.militia(arrived).filter(|m| !m.is_inside() && !army::is_follower(&day.militias, m)) else {
        return Vec::new();
    };
    let here = region_of(unit.x, unit.z);
    let mut asks = Vec::new();
    for other in day.militias.iter().filter(|o| o.id != unit.id && o.country == unit.country && !o.is_inside() && !army::is_follower(&day.militias, o) && !walking(o.id.into()) && army::are_next_to(unit, o)) {
        let there = region_of(other.x, other.z);
        if other.army.is_some() {
            if day.join_problem(other.id, unit.id, (there, here)).is_none() {
                asks.push(Ask::Join { target: other.id, joining: unit.id });
            }
        } else if unit.army.is_some() && day.join_problem(unit.id, other.id, (here, there)).is_none() {
            asks.push(Ask::Join { target: unit.id, joining: other.id });
        }
    }
    // The people next to it who travel with no army are asked about travelling with it, if it is one.
    if unit.army.is_some() {
        for person in day.people.iter().filter(|p| p.position().is_some_and(|at| at.distance(vec2(unit.x, unit.z)) <= army::JOIN_REACH) && !walking(p.id.into())) {
            let there = person.position().and_then(|at| region_of(at.x, at.y));
            if day.join_person_problem(unit.id, person.id, (here, there)).is_none() {
                asks.push(Ask::JoinPerson { target: unit.id, person: person.id });
            }
        }
    }
    if !unit.trained && day.player_country().is_some_and(|c| c.id == unit.country) {
        for yard in day.barracks.iter().filter(|b| b.country == unit.country && b.is_next_to(unit.x, unit.z)) {
            if day.train_problem(yard.id, unit.id, here).is_none() {
                asks.push(Ask::Train { yard: yard.id, unit: unit.id });
            }
        }
    }
    asks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::Date;
    use crate::barracks::BarracksKind;
    use macroquad::prelude::vec2;

    const HERE: Option<u16> = Some(0x4005);

    fn region(_: f32, _: f32) -> Option<u16> {
        HERE
    }

    fn still(_: Guid) -> bool {
        false
    }

    /// A day with Aldoria and Brevon, a barracks of Aldoria's at (100, 0), and units of Aldoria's at x = 0, 40 and 400 and one of
    /// Brevon's at x = 20, in that order.
    fn day_with_units() -> (DaySave, [MilitiaId; 4], BarracksId) {
        let mut day = DaySave::new(Date::FIRST, "Assets/map.nworld");
        day.found_country("Aldoria").unwrap();
        day.found_country("Brevon").unwrap();
        let aldoria = day.countries[0].id;
        day.add_money(aldoria, 1_000_000).unwrap();
        for resource in nworld_map::world::Resource::ALL {
            day.add_resource(aldoria, resource, 5_000).unwrap();
        }
        for (n, x) in [0.0, 40.0, 400.0].into_iter().enumerate() {
            // A city raises one a day, so each has a city of its own. (The first claims the region the barracks is in.)
            day.found_city(&format!("City {n}"), x * 10.0, 500.0, if n == 0 { HERE } else { None }).unwrap();
            day.cities[n].population = 100_000;
            day.raise_militia(day.cities[n].id, 100, vec2(x, 0.0)).unwrap();
            if n == 0 {
                day.build_barracks(BarracksKind::Barracks, 100.0, 0.0, HERE).unwrap();
            }
        }
        let yard = day.barracks[0].id;
        let mut other = day.militias[0].clone();
        other.id = MilitiaId::new();
        other.country = day.countries[1].id;
        other.x = 20.0;
        day.militias.push(other.clone());
        (day.clone(), [day.militias[0].id, day.militias[1].id, day.militias[2].id, other.id], yard)
    }

    #[test]
    fn a_unit_that_comes_up_to_an_army_is_asked_about_joining_it_and_so_is_one_an_army_comes_up_to() {
        let (mut day, [a, b, far, _enemy], _yard) = day_with_units();
        // Neither is in an army, so there is nothing to join.
        assert!(asks(&day, &still, &region, a).is_empty());
        day.start_army(b).unwrap();
        assert_eq!(asks(&day, &still, &region, a), vec![Ask::Join { target: b, joining: a }]);
        // The army that comes up to a unit asks about that one joining it.
        assert_eq!(asks(&day, &still, &region, b)[0], Ask::Join { target: b, joining: a });
        // Too far, or still marching, is not asked about.
        assert!(asks(&day, &still, &region, far).is_empty());
        assert!(asks(&day, &|id| id == Guid::from(b), &region, a).is_empty());
        // Nor another region.
        assert!(asks(&day, &still, &|x, _| Some(x as u16 + 1), a).is_empty());
        // Once together, nothing more is asked.
        day.join_army(b, a, (HERE, HERE)).unwrap();
        let joins = |id| asks(&day, &still, &region, id).into_iter().filter(|ask| matches!(ask, Ask::Join { .. })).count();
        assert_eq!((joins(a), joins(b)), (0, 0));
    }

    #[test]
    fn another_countrys_units_are_not_asked_about_and_nor_are_followers_or_units_of_a_country_not_played() {
        let (mut day, [a, b, _far, enemy], _yard) = day_with_units();
        day.start_army(b).unwrap();
        assert!(asks(&day, &still, &region, enemy).is_empty(), "Brevon is not the country being played");
        let mut other_day = day.clone();
        other_day.militias[0].country = other_day.countries[1].id;
        assert!(asks(&other_day, &still, &region, a).is_empty());
        // The unit of an army that doesn't stand for it on the map (the first of two as big as each other does) is not asked: the one
        // that does is.
        day.join_army(b, a, (HERE, HERE)).unwrap();
        assert!(asks(&day, &still, &region, b).is_empty());
        assert!(!asks(&day, &still, &region, a).is_empty(), "a stands for the army, which is now 60 m from the barracks, so it is asked about training");
    }

    #[test]
    fn a_unit_that_comes_up_to_a_training_building_is_asked_about_training_unless_it_could_not_be_done() {
        let (mut day, [a, b, far, _enemy], yard) = day_with_units();
        // a stands 100 m from the barracks, b 60 m, and far 300 m.
        assert!(asks(&day, &still, &region, a).is_empty() && asks(&day, &still, &region, far).is_empty());
        assert_eq!(asks(&day, &still, &region, b), vec![Ask::Train { yard, unit: b }]);
        // Not another region, and not with no money.
        assert!(asks(&day, &still, &|x, _| Some(x as u16), b).is_empty());
        let aldoria = day.countries[0].id;
        let coins = day.country(aldoria).unwrap().money;
        day.add_money(aldoria, -(coins as i64)).unwrap();
        assert!(asks(&day, &still, &region, b).is_empty());
        // A unit that has been trained is not asked.
        let (mut day, [_, b, _, _], _) = day_with_units();
        day.militias[1].trained = true;
        assert!(asks(&day, &still, &region, b).is_empty());
    }

    #[test]
    fn a_question_is_stale_once_it_has_been_answered_some_other_way() {
        let (mut day, [a, b, _far, _enemy], yard) = day_with_units();
        day.start_army(b).unwrap();
        let join = Ask::Join { target: b, joining: a };
        let train = Ask::Train { yard, unit: b };
        assert!(!join.is_stale(&day) && !train.is_stale(&day));
        day.join_army(b, a, (HERE, HERE)).unwrap();
        day.militias[1].trained = true;
        assert!(join.is_stale(&day) && train.is_stale(&day));
        assert!(Ask::Join { target: MilitiaId::new(), joining: a }.is_stale(&day));
    }

    #[test]
    fn a_person_who_comes_up_to_an_army_is_asked_about_travelling_with_it_and_so_is_one_an_army_comes_up_to() {
        let (mut day, [_a, b, far, _enemy], _yard) = day_with_units();
        day.start_army(b).unwrap();
        day.found_person("Mara Voss", "President", "Head of State").unwrap();
        let mara = day.people[0].id;
        day.place_person(mara, vec2(70.0, 0.0), HERE).unwrap();
        assert_eq!(person_asks(&day, &still, &region, mara), vec![Ask::JoinPerson { target: b, person: mara }]);
        assert!(asks(&day, &still, &region, b).contains(&Ask::JoinPerson { target: b, person: mara }));
        // Not one that is too far, one whose army is still marching, or one of another region.
        assert!(asks(&day, &still, &region, far).iter().all(|ask| !matches!(ask, Ask::JoinPerson { .. })));
        assert!(person_asks(&day, &|id| id == Guid::from(b), &region, mara).is_empty());
        assert!(person_asks(&day, &still, &|x, _| Some(x as u16), mara).is_empty());
        // Nor a nomad, nor one that is asked about already.
        let ask = Ask::JoinPerson { target: b, person: mara };
        assert!(!ask.is_stale(&day));
        day.join_person(b, mara, (HERE, HERE)).unwrap();
        assert!(ask.is_stale(&day));
        assert!(person_asks(&day, &still, &region, mara).is_empty());
        day.set_person_country(mara, None).unwrap();
        assert!(person_asks(&day, &still, &region, mara).is_empty());
    }

    #[test]
    fn a_unit_that_walked_up_is_asked_about_joining_even_if_another_country_is_played_by_then() {
        let (mut day, [a, b, _far, _enemy], _yard) = day_with_units();
        day.start_army(b).unwrap();
        day.select_country(day.countries[1].id).unwrap();
        assert_eq!(asks(&day, &still, &region, a), vec![Ask::Join { target: b, joining: a }]);
        // (Training is paid for by the country being played, so it is not asked about.)
        assert!(asks(&day, &still, &region, b).iter().all(|ask| !matches!(ask, Ask::Train { .. })));
    }
}
