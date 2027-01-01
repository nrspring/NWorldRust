//! Armies and fleets. The troops and individuals of a country that are in the same region can form
//! an army, and its ships a fleet. A fleet is an army that is at sea, and what is said here about
//! armies goes for it too, unless it is about people. Those in it are all in one place and travel
//! together. Going into an army takes none of their
//! moves, and neither does leaving it. The army is over as soon as nobody is in it anymore.
//!
//! An army is as fast as its people are on average, so a few riders don't make a lot of
//! difference. On the way, everybody in it uses up the same share of their own moves, and that is
//! what they still have left when they leave. It goes wherever all of its units could go: through
//! woods, unless there is cavalry in it.
//!
//! A fleet is as fast as its ships are on average, and it goes wherever all of them could go: with
//! a small ship in it not to the open sea, and with a large one not into rivers. Ships are never
//! without supplies.
//!
//! Each unit still has its own members and gets its own pay. Without supplies, though, is always the
//! whole army.

use std::{cmp::Reverse, mem};

use bevy::math::Vec2;
use serde::{Deserialize, Serialize};

use crate::{
    day::{Day, Place},
    ids::{ArmyId, CountryId, ShipId},
    names::{self, SHORT},
    news::{Event, News, counted, people},
    ships::{Sailing, Ship},
    units::{Info, Look, Means, Unit, tenths},
};

/// How many figures stand for an army at most.
pub const MOST_FIGURES: usize = 5;

const NO_ARMY: &str = "There is no such army.";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Army {
    pub id: ArmyId,
    pub name: String,
    pub country: CountryId,
    /// Where all of its units are. That is also in the file for each of them.
    pub place: Place,
    /// Whether it can't be resupplied (`shortage.rs`). What the units in it say about that doesn't
    /// count. Files call it a siege.
    #[serde(default, rename = "under_siege")]
    pub cut_off: bool,
    /// Whether it is a fleet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub at_sea: bool,
    /// The ship that it is on, if there is one. Then `place` is where it has got on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ship: Option<ShipId>,
}

impl Army {
    /// Nobody goes anywhere else while the army is on a ship.
    fn check_ashore(&self) -> Result<(), String> {
        match self.ship {
            Some(_) => Err(format!(
                "{} is on a ship, and has to land first.",
                self.name
            )),
            None => Ok(()),
        }
    }
}

/// What an army or a fleet is called in the middle of a sentence.
fn noun(at_sea: bool) -> &'static str {
    match at_sea {
        true => "fleet",
        false => "army",
    }
}

/// How people count armies, for example "1st" or "12th".
fn numbered(number: usize) -> String {
    let ending = match (number % 100, number % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{number}{ending}")
}

impl Day {
    pub fn army(&self, id: ArmyId) -> Option<&Army> {
        self.armies.iter().find(|it| it.id == id)
    }

    /// Everybody in an army.
    pub fn ranks(&self, army: ArmyId) -> impl Iterator<Item = Info<'_>> {
        let people = self.people.iter().filter(move |it| it.army == Some(army));
        let troops = self.troops.iter().filter(move |it| it.army == Some(army));
        let troops = troops.map(|it| self.info_of(it));
        let ships = self.ships.iter().filter(move |it| it.army == Some(army));
        let people = people.map(Info::from).chain(troops);
        people.chain(ships.map(|it| self.info_of_ship(it)))
    }

    /// The ships of a fleet.
    pub fn ships_of(&self, fleet: ArmyId) -> impl Iterator<Item = &Ship> {
        self.ships.iter().filter(move |it| it.army == Some(fleet))
    }

    pub fn info_of_army<'a>(&self, army: &'a Army) -> Info<'a> {
        let ranks: Vec<_> = self.ranks(army.id).collect();
        let count: u32 = ranks.iter().map(|it| it.people).sum();
        // For each of its people, or for each of its ships.
        let weight = |it: &Info| if army.at_sea { 1 } else { it.people };
        let total: u32 = ranks.iter().map(weight).sum();
        let average = |moves: fn(&Info) -> f32| {
            let all = ranks.iter().map(|it| weight(it) as f32 * moves(it));
            all.sum::<f32>() / total.max(1) as f32
        };
        let (all, left) = (average(|it| it.all_moves), average(|it| it.moves));
        let all_moves = all.round();
        let share = if all > 0.0 { left / all } else { 0.0 };
        let rides = ranks.iter().any(|it| it.means == Means::Horse);
        let what = match army.at_sea {
            true => counted(ranks.len(), "ship"),
            false => format!("{} in {}", people(count), counted(ranks.len(), "unit")),
        };
        let means = match army.at_sea {
            true => Means::Water(Sailing::of(self.ships_of(army.id).map(|it| it.kind))),
            false if rides => Means::Horse,
            false => Means::Land,
        };
        Info {
            unit: Unit::Army(army.id),
            name: &army.name,
            what,
            country: army.country,
            place: army.ship.is_none().then(|| army.place.into()),
            fort: None,
            army: None,
            ship: army.ship,
            people: count,
            moves: tenths(share * all_moves),
            all_moves,
            rounds: 0,
            cannons: None,
            is_cut_off: self.is_army_cut_off(army),
            means,
            look: *self.looks_of(army.id).first().unwrap_or(&Look::PERSON),
        }
    }

    /// The figures that stand for an army. The first one is for its largest unit. Before there is
    /// a second one of a kind, there is one for each of the others. Of a fleet, only the first one
    /// is on the map.
    pub fn looks_of(&self, army: ArmyId) -> Vec<Look> {
        let is_at_sea = self.army(army).is_some_and(|it| it.at_sea);
        // The most expensive ship of a fleet counts as the largest.
        let mut ranks: Vec<_> = match is_at_sea {
            true => self
                .ships_of(army)
                .map(|it| (it.kind.cost().coin, Look::of_ship(it.kind, it.heading)))
                .collect(),
            false => self
                .ranks(army)
                .map(|it| (u64::from(it.people), it.look))
                .collect(),
        };
        ranks.sort_by_key(|it| Reverse(it.0));
        let looks: Vec<_> = ranks.into_iter().map(|it| it.1).collect();
        let mut order: Vec<_> = (0..looks.len()).collect();
        // How many like that come before.
        let is_same = |index: usize, other: &&Look| other.model == looks[index].model;
        order.sort_by_key(|it| {
            looks[..*it]
                .iter()
                .filter(|other| is_same(*it, other))
                .count()
        });
        let order = order.into_iter().take(MOST_FIGURES);
        order.map(|it| looks[it]).collect()
    }

    /// What the next army of the player's country is called, unless they have a better idea.
    pub fn next_army_name(&self) -> String {
        self.next_name("Army")
    }

    /// The same for a fleet.
    pub fn next_fleet_name(&self) -> String {
        self.next_name("Fleet")
    }

    /// The same for whatever a unit would form.
    pub fn next_name_for(&self, unit: Unit) -> String {
        match unit {
            Unit::Ship(_) => self.next_fleet_name(),
            _ => self.next_army_name(),
        }
    }

    fn next_name(&self, what: &str) -> String {
        let is_free = |name: &String| self.army_with_name(name).is_none();
        let mut names = (1..).map(|it| format!("{} {what}", numbered(it)));
        names.find(is_free).unwrap_or_default()
    }

    /// The army or fleet of the player's country with this name. Capital letters make no difference.
    fn army_with_name(&self, name: &str) -> Option<&Army> {
        let is_same = |it: &&Army| {
            Some(it.country) == self.player && it.name.to_lowercase() == name.to_lowercase()
        };
        self.armies.iter().find(is_same)
    }

    /// Says why a unit can't go into any army or fleet, if that is so.
    pub fn check_enlisting(&self, unit: Unit) -> Result<(), String> {
        let info = self.unit(unit).ok_or("There is no such unit.")?;
        let name = info.name;
        if let Unit::Army(_) = unit {
            return Err(format!("{name} can't be a part of an army or a fleet."));
        }
        if let Some(army) = info.army.and_then(|it| self.army(it)) {
            let what = if army.at_sea { "a fleet" } else { "an army" };
            return Err(format!("{name} is in {what} already."));
        }
        if info.place.is_none() {
            return Err(format!("{name} has to be on the map for that."));
        }
        self.check_leads(&info)
    }

    /// Says why a unit can't go into this army, if that is so. The `regions` are the ones where
    /// the unit and the army are.
    pub fn check_joining(
        &self,
        unit: Unit,
        army: ArmyId,
        regions: [Option<u16>; 2],
    ) -> Result<(), String> {
        let army = self.army(army).ok_or(NO_ARMY)?;
        self.check_enlisting(unit)?;
        let info = self.unit(unit).ok_or("There is no such unit.")?;
        let (name, army_name) = (info.name, &army.name);
        if matches!(unit, Unit::Ship(_)) != army.at_sea {
            return Err(format!("{name} can't be a part of {army_name}."));
        }
        if info.country != army.country {
            return Err(format!("{army_name} belongs to another country."));
        }
        let [from, to] = regions;
        if from.is_none() || from != to {
            return Err(format!(
                "{name} has to be in the same region as {army_name}."
            ));
        }
        Ok(())
    }

    /// Lets somebody form an army where they are, or a ship a fleet. `region` is where that is.
    pub fn form_army(
        &mut self,
        unit: Unit,
        name: &str,
        region: Option<u16>,
    ) -> Result<ArmyId, String> {
        self.check_enlisting(unit)?;
        let at_sea = matches!(unit, Unit::Ship(_));
        let name = names::tidy(name, SHORT, &format!("a name for the {}", noun(at_sea)))?;
        if let Some(other) = self.army_with_name(&name) {
            let what = if other.at_sea { "a fleet" } else { "an army" };
            return Err(format!("There is already {what} called {}.", other.name));
        }
        let info = self.unit(unit).ok_or("There is no such unit.")?;
        let place = info.place.ok_or("They aren't on the map.")?;
        let id = ArmyId::new();
        let army = Army {
            id,
            name: name.clone(),
            country: info.country,
            place: place.into(),
            cut_off: info.is_cut_off,
            at_sea,
            ship: None,
        };
        let event = Event::ArmyFormed {
            name,
            first: info.name.to_owned(),
        };
        let news = News::new(Some(info.country), event);
        self.newsreel.push(news.about(id).in_region(region));
        self.armies.push(army);
        self.set_army(unit, Some(id), None);
        Ok(id)
    }

    /// Lets a unit go into an army, wherever in the region that is. The `regions` are the same as
    /// above.
    pub fn join_army(
        &mut self,
        unit: Unit,
        army: ArmyId,
        regions: [Option<u16>; 2],
    ) -> Result<(), String> {
        self.check_joining(unit, army, regions)?;
        let info = self.unit(unit).ok_or("There is no such unit.")?;
        let event = Event::ArmyJoined {
            name: info.name.to_owned(),
            what: match unit {
                Unit::Troop(_) => format!("with {}", info.what),
                Unit::Ship(_) => format!("a {}", info.what.to_lowercase()),
                _ => info.what.clone(),
            },
            army: self.army(army).ok_or(NO_ARMY)?.name.clone(),
        };
        let news = News::new(Some(info.country), event);
        self.newsreel.push(news.about(unit).in_region(regions[1]));
        self.set_army(unit, Some(army), None);
        Ok(())
    }

    /// Takes a unit out of its army. It stands at `place` then, or where the army is if there is
    /// no such place. It still has the moves that it has left.
    pub fn leave_army(&mut self, unit: Unit, place: Option<Vec2>) -> Result<(), String> {
        let info = self.unit(unit).ok_or("There is no such unit.")?;
        let army = info.army.and_then(|it| self.army(it));
        let army = army.ok_or("They aren't in an army or a fleet.")?;
        self.check_leads(&info)?;
        army.check_ashore()?;
        let event = Event::ArmyLeft {
            name: info.name.to_owned(),
            army: army.name.clone(),
        };
        let news = News::new(Some(info.country), event);
        self.newsreel.push(news.about(unit));
        self.set_army(unit, None, place);
        self.end_armies();
        Ok(())
    }

    /// Takes everybody out of an army. `find_place` says where the next one stands. The last one
    /// stays where the army was.
    pub fn break_up(
        &mut self,
        id: ArmyId,
        find_place: impl Fn(&Self, Unit) -> Option<Vec2>,
    ) -> Result<(), String> {
        let army = self.army(id).ok_or(NO_ARMY)?;
        self.check_leads(&self.info_of_army(army))?;
        army.check_ashore()?;
        let units: Vec<_> = self.ranks(id).map(|it| it.unit).collect();
        for (index, unit) in units.iter().enumerate() {
            let is_last = index + 1 == units.len();
            let place = if is_last {
                None
            } else {
                find_place(self, *unit)
            };
            self.set_army(*unit, None, place);
        }
        self.end_armies();
        Ok(())
    }

    /// Moves everybody in an army. They keep this share of the moves that they have left. The ships
    /// of a fleet look into the direction of `heading` then.
    pub fn march(&mut self, id: ArmyId, place: Vec2, heading: f32, share: f32) {
        for army in self.armies.iter_mut().filter(|it| it.id == id) {
            army.place = place.into();
        }
        for person in self.people.iter_mut().filter(|it| it.army == Some(id)) {
            person.place = Some(place.into());
            person.moves = tenths(share * person.moves);
        }
        for troop in self.troops.iter_mut().filter(|it| it.army == Some(id)) {
            troop.place = place.into();
            troop.moves = tenths(share * troop.moves);
        }
        for ship in self.ships.iter_mut().filter(|it| it.army == Some(id)) {
            ship.place = place.into();
            ship.moves = tenths(share * ship.moves);
            ship.heading = (heading * 100.0).round() / 100.0;
        }
    }

    /// Gives an army to another country, with everybody in it.
    pub fn assign_army(&mut self, id: ArmyId, country: CountryId) -> Result<(), String> {
        self.country_by(country)
            .ok_or("There is no such country.")?;
        let units: Vec<_> = self.ranks(id).map(|it| it.unit).collect();
        let army = self.armies.iter_mut().find(|it| it.id == id);
        let army = army.ok_or(NO_ARMY)?;
        let from = mem::replace(&mut army.country, country);
        if from != country {
            let name = army.name.clone();
            let news = News::new(Some(country), Event::UnitChangedCountry { name, from });
            self.newsreel.push(news.about(id));
        }
        for unit in units {
            self.assign_unit(unit, country)?;
        }
        Ok(())
    }

    /// Nobody stays in an army that is gone, or that belongs to another country than they do, or
    /// while they aren't on the map. After that, there are no armies without anybody in them.
    pub fn end_armies(&mut self) {
        let has_left = |army: Option<ArmyId>, country: CountryId, is_there: bool| {
            let army = army.map(|id| self.armies.iter().find(|it| it.id == id));
            army.is_some_and(|it| !is_there || it.is_none_or(|it| it.country != country))
        };
        for person in &mut self.people {
            let is_there = person.place.is_some() && person.fort.is_none();
            if has_left(person.army, person.country, is_there) {
                person.army = None;
            }
        }
        for troop in &mut self.troops {
            if has_left(troop.army, troop.country, troop.fort.is_none()) {
                troop.army = None;
            }
        }
        for ship in &mut self.ships {
            if has_left(ship.army, ship.country, true) {
                ship.army = None;
            }
        }
        let is_over = |army: &mut Army| {
            let mut people = self.people.iter().map(|it| it.army);
            let mut troops = self.troops.iter().map(|it| it.army);
            let mut ships = self.ships.iter().map(|it| it.army);
            !people.any(|it| it == Some(army.id))
                && !troops.any(|it| it == Some(army.id))
                && !ships.any(|it| it == Some(army.id))
        };
        for army in self.armies.extract_if(.., is_over) {
            let event = Event::ArmyEnded { name: army.name };
            let news = News::new(Some(army.country), event);
            self.newsreel.push(news.about(army.id));
        }
    }

    /// Puts a unit into an army, or takes it out of the one that it is in, and leaves it at a
    /// `place`. Then it still can't be resupplied if the army couldn't be.
    fn set_army(&mut self, unit: Unit, army: Option<ArmyId>, place: Option<Vec2>) {
        let now = self.unit(unit).and_then(|it| it.army);
        let is_cut_off = now.and_then(|it| self.army(it)).map(|it| it.cut_off);
        let cut_off = army.is_none() && is_cut_off == Some(true);
        let army_place = army.and_then(|it| self.army(it)).map(|it| it.place);
        let place = army_place.or(place.map(Place::from));
        for person in &mut self.people {
            if Unit::Person(person.id) == unit {
                person.army = army;
                person.place = place.or(person.place);
            }
        }
        for troop in &mut self.troops {
            if Unit::Troop(troop.id) == unit {
                (troop.army, troop.cut_off) = (army, cut_off);
                troop.place = place.unwrap_or(troop.place);
            }
        }
        for ship in &mut self.ships {
            if Unit::Ship(ship.id) == unit {
                (ship.army, ship.cut_off) = (army, cut_off);
                ship.place = place.unwrap_or(ship.place);
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{
        coast::tests::{add_ship, at_sea},
        colors::CountryColor,
        data_folder::tests::Folder,
        day::{
            BuildingKind,
            tests::{GROUND, SPOT},
        },
        game::tests::founded_game,
        ids::TroopId,
        production::tests::with_militia,
        ships::ShipKind,
        shores::tests::{coast_map, shallow_coast},
        troops::{Troop, TroopKind},
    };

    const CAMP: Vec2 = Vec2::new(40.0, 30.0);

    /// Where everybody is in these tests.
    const HERE: [Option<u16>; 2] = [GROUND.region; 2];

    /// Adds a copy of the first troop that is somewhere else.
    pub fn add_troop(day: &mut Day, name: &str, kind: TroopKind, members: u32) -> Unit {
        let id = TroopId::new();
        day.troops.push(Troop {
            id,
            name: name.into(),
            kind,
            members,
            moves: kind.moves(),
            place: CAMP.into(),
            army: None,
            ship: None,
            rounds: None,
            ..day.troops[0].clone()
        });
        Unit::Troop(id)
    }

    /// A day with an army of 1,000 militia and 100 light cavalry, with both of them.
    fn with_army() -> (Day, ArmyId, [Unit; 2]) {
        let (mut day, militia) = with_militia(1_000);
        let militia = Unit::Troop(militia);
        let riders = add_troop(&mut day, "Riders", TroopKind::LightCavalry, 100);
        let army = day.form_army(militia, "1st Army", GROUND.region).unwrap();
        day.join_army(riders, army, HERE).unwrap();
        (day, army, [militia, riders])
    }

    fn last(day: &Day, count: usize) -> Vec<String> {
        let news = &day.newsreel[day.newsreel.len() - count..];
        news.iter().map(|it| it.headline(day)).collect()
    }

    fn info(day: &Day, army: ArmyId) -> Info<'_> {
        day.unit(Unit::Army(army)).unwrap()
    }

    #[test]
    fn units_form_an_army() {
        let (mut day, id, [militia, riders]) = with_army();
        let name = day.troops[0].name.clone();
        let expected = [
            format!("Aldoria forms 1st Army with {name}"),
            "Riders, with 100 light cavalry, joins 1st Army".into(),
        ];
        assert_eq!(last(&day, 2), expected);
        let army = info(&day, id);
        assert_eq!((army.name, army.people), ("1st Army", 1_100));
        assert_eq!(army.what, "1,100 people in 2 units");
        // They are only on the map as an army, and that is where the first of them was.
        let place = Vec2::from(day.troops[0].place);
        assert_eq!(army.place, Some(place));
        for unit in [militia, riders] {
            let info = day.unit(unit).unwrap();
            assert_eq!((info.place, info.army), (None, Some(id)));
            assert!(day.move_unit(unit, SPOT, 0.0, None, 1.0).is_err());
        }
        assert_eq!(day.troops[1].place, day.troops[0].place);
        let on_map = day.units().filter(|it| it.place.is_some());
        assert_eq!(on_map.count(), 2);

        // Individuals can be in it too. The leader is still somewhere, so nobody asks for that.
        let leader = Unit::Person(day.people[0].id);
        day.join_army(leader, id, HERE).unwrap();
        assert_eq!(last(&day, 1), ["Mara Voss, Queen, joins 1st Army"]);
        assert_eq!(info(&day, id).what, "1,101 people in 3 units");
        assert_eq!(day.missing(), None);
        let saved = serde_json::to_string(&day).unwrap();
        assert_eq!(serde_json::from_str::<Day>(&saved).unwrap(), day);
        // Files from before there were armies don't have any of that.
        let mut old = serde_json::to_value(with_militia(5).0).unwrap();
        assert!(old.as_object_mut().unwrap().remove("armies").is_some());
        assert!(!old.to_string().contains("\"army\""));
        assert!(
            serde_json::from_value::<Day>(old)
                .unwrap()
                .armies
                .is_empty()
        );
    }

    #[test]
    fn an_army_is_as_fast_as_its_people_are_on_average() {
        let (mut day, id, [militia, riders]) = with_army();
        // 1,000 people with 150 moves, and 100 with 300.
        assert_eq!(info(&day, id).moves_left(), "164 of 164");
        let goal = Vec2::new(44.0, 30.0);
        let army = Unit::Army(id);
        assert!(
            day.move_unit(army, goal, 0.0, GROUND.region, 165.0)
                .is_err()
        );
        day.move_unit(army, goal, 0.0, GROUND.region, 41.0).unwrap();
        assert_eq!(last(&day, 1), ["1st Army marches, using 41 moves"]);
        assert_eq!(info(&day, id).moves_left(), "123 of 164");
        assert_eq!(info(&day, id).place, Some(goal));
        // A quarter of the moves is gone for each of them.
        let moves = |day: &Day, unit: Unit| day.unit(unit).unwrap().moves;
        assert_eq!([militia, riders].map(|it| moves(&day, it)), [112.5, 225.0]);

        // Nobody loses any by coming or going. Those who come may have more left than the others.
        let more = add_troop(&mut day, "More", TroopKind::Militia, 1_100);
        day.join_army(more, id, HERE).unwrap();
        assert_eq!(moves(&day, more), 150.0);
        // On average, they have 136.4 of 156.8 left.
        assert_eq!(info(&day, id).moves_left(), "136 of 157");
        let out = Vec2::new(46.0, 30.0);
        day.leave_army(riders, Some(out)).unwrap();
        assert_eq!(last(&day, 1), ["Riders leaves 1st Army"]);
        let left = day.unit(riders).unwrap();
        assert_eq!((left.place, left.moves), (Some(out), 225.0));
        assert_eq!(info(&day, id).all_moves, 150.0);

        let left = info(&day, id).moves;
        day.move_unit(army, SPOT, 0.0, None, left).unwrap();
        assert_eq!([militia, more].map(|it| moves(&day, it)), [0.0, 0.0]);
        assert_eq!(info(&day, id).moves_left(), "0 of 150");
        assert_eq!(info(&day.next(), id).moves_left(), "150 of 150");
    }

    #[test]
    fn an_army_goes_where_all_of_its_units_can_go() {
        let (mut day, id, [_, riders]) = with_army();
        assert_eq!(info(&day, id).means, Means::Horse);
        day.leave_army(riders, None).unwrap();
        assert_eq!(info(&day, id).means, Means::Land);
        // They stay where the army is if there is no other place.
        assert_eq!(day.unit(riders).unwrap().place, info(&day, id).place);
    }

    #[test]
    fn not_everybody_can_be_in_an_army() {
        let (mut day, id, [militia, _]) = with_army();
        let error = day.form_army(militia, "2nd Army", None).unwrap_err();
        assert!(error.ends_with("is in an army already."));
        assert!(day.join_army(Unit::Army(id), id, HERE).is_err());
        let other = add_troop(&mut day, "Gunners", TroopKind::LightArtillery, 5);
        for regions in [[Some(3), GROUND.region], [None, None]] {
            let error = day.join_army(other, id, regions).unwrap_err();
            assert_eq!(error, "Gunners has to be in the same region as 1st Army.");
        }
        assert!(day.join_army(other, ArmyId::new(), HERE).is_err());
        assert!(day.leave_army(other, None).is_err());

        assert_eq!(day.next_army_name(), "2nd Army");
        for (name, expected) in [
            (" ", "Enter a name for the army."),
            ("1st army", "There is already an army called 1st Army."),
        ] {
            assert_eq!(day.form_army(other, name, None).unwrap_err(), expected);
        }
        day.form_army(other, " Old   Guard ", None).unwrap();
        assert_eq!(day.armies[1].name, "Old Guard");
        assert_eq!(day.next_army_name(), "2nd Army");

        // Whoever is inside of something isn't there, and other countries have their own armies.
        let region = GROUND.region.unwrap();
        let fort = day.build(BuildingKind::Fort, SPOT, 0.0, region).unwrap();
        let inside = add_troop(&mut day, "Inside", TroopKind::LightArtillery, 5);
        day.enter_fort(inside, fort, GROUND.region).unwrap();
        let error = day.join_army(inside, id, HERE).unwrap_err();
        assert_eq!(error, "Inside has to be on the map for that.");
        let gunners = Unit::Army(day.armies[1].id);
        assert!(day.enter_fort(gunners, fort, GROUND.region).is_err());
        day.found_country("Borduria", CountryColor::ALL[1]).unwrap();
        assert_eq!(day.next_army_name(), "1st Army");
        for result in [
            day.leave_army(militia, None),
            day.break_up(id, |_, _| None),
            day.move_unit(Unit::Army(id), SPOT, 0.0, None, 1.0),
        ] {
            assert!(result.unwrap_err().starts_with("Only Aldoria can send"));
        }
        let ours = add_troop(&mut day, "Ours", TroopKind::Militia, 5);
        day.assign_unit(ours, day.countries[1].id).unwrap();
        let error = day.join_army(ours, id, HERE).unwrap_err();
        assert_eq!(error, "1st Army belongs to another country.");
    }

    #[test]
    fn armies_end_when_nobody_is_left() {
        let (mut day, id, [militia, riders]) = with_army();
        let mut other = day.clone();
        let place = info(&day, id).place;
        day.leave_army(militia, Some(CAMP)).unwrap();
        day.leave_army(riders, None).unwrap();
        assert_eq!(
            last(&day, 2),
            ["Riders leaves 1st Army", "1st Army breaks up"]
        );
        assert!(day.armies.is_empty() && day.unit(Unit::Army(id)).is_none());

        // All at once, there is only one thing to say about it.
        let before = other.newsreel.len();
        other.break_up(id, |_, _| Some(CAMP)).unwrap();
        assert_eq!(other.newsreel.len(), before + 1);
        assert!(other.armies.is_empty());
        let places = [militia, riders].map(|it| other.unit(it).unwrap().place);
        assert_eq!(places, [Some(CAMP), place]);
        assert!(other.break_up(id, |_, _| None).is_err());

        // Without any pay, they leave.
        let (mut day, id, _) = with_army();
        day.cities[0].population = 100;
        day.countries[0].stock.coin = 0;
        let next = day.next();
        assert_eq!(next.army(id).map(|_| next.troops[0].members), Some(100));
        assert_eq!(info(&next, id).moves_left(), "150 of 150");
        day.cities[0].population = 0;
        let next = day.next();
        assert!(next.armies.is_empty() && next.troops.is_empty());
        let news: Vec<_> = next.newsreel.iter().map(|it| it.headline(&next)).collect();
        assert!(news.contains(&"1st Army breaks up".into()), "{news:?}");
    }

    #[test]
    fn whoever_goes_to_another_country_leaves() {
        let folder = Folder::new("armies");
        let mut game = founded_game(&folder);
        let (day, id, [militia, riders]) = with_army();
        game.change(|it| {
            *it = day;
            it.found_country("Borduria", CountryColor::ALL[1])
        })
        .unwrap();
        let [aldoria, borduria] = [0, 1].map(|it| game.day().countries[it].id);
        // The whole army can do that too.
        game.change(|day| day.assign_unit(Unit::Army(id), borduria))
            .unwrap();
        let expected = "1st Army passes from Aldoria to Borduria";
        assert_eq!(last(game.day(), 3)[0], expected);
        assert_eq!(info(game.day(), id).people, 1_100);
        assert!(game.day().units().skip(1).all(|it| it.country == borduria));

        game.change(|day| day.assign_unit(militia, aldoria))
            .unwrap();
        let left = game.day().unit(militia).unwrap();
        assert_eq!((left.army, left.place), (None, info(game.day(), id).place));
        assert_eq!(info(game.day(), id).people, 100);
        game.change(|day| day.dismiss(riders)).unwrap();
        assert!(game.day().armies.is_empty());
        assert_eq!(last(game.day(), 1), ["1st Army breaks up"]);
    }

    #[test]
    fn a_shortage_is_about_the_whole_army() {
        let (mut day, militia) = with_militia(1_000);
        let first = Unit::Troop(militia);
        let second = add_troop(&mut day, "Second", TroopKind::LightArtillery, 200);
        day.set_troop_cut_off(militia, true).unwrap();
        let id = day.form_army(first, "Guard", GROUND.region).unwrap();
        day.join_army(second, id, HERE).unwrap();
        // The first one has brought it along.
        assert!(info(&day, id).is_cut_off);
        assert!(day.set_troop_cut_off(militia, false).is_err());
        let next = day.next();
        assert!(next.troops[0].members < 1_000 && next.troops[1].members < 200);
        // Whoever leaves doesn't get out of it.
        let mut out = day.clone();
        out.leave_army(second, None).unwrap();
        assert!(out.unit(second).unwrap().is_cut_off);

        day.set_army_cut_off(id, false).unwrap();
        let again = "Guard, with 1,200 people in 2 units, can be resupplied again";
        assert_eq!(last(&day, 1), [again]);
        let next = day.next();
        assert_eq!([0, 1].map(|it| next.troops[it].members), [1_000, 200]);
        day.leave_army(first, None).unwrap();
        assert!(!day.unit(first).unwrap().is_cut_off);
        // It is the same for somebody without supplies who comes later.
        day.set_troop_cut_off(militia, true).unwrap();
        day.join_army(first, id, HERE).unwrap();
        assert!(!info(&day, id).is_cut_off && !day.unit(first).unwrap().is_cut_off);
    }

    #[test]
    fn a_few_figures_stand_for_an_army() {
        let (mut day, id, _) = with_army();
        let models = |day: &Day| {
            let looks = day.looks_of(id).into_iter();
            looks.map(|it| it.model).collect::<Vec<_>>()
        };
        assert_eq!(models(&day), ["musket_militia_unit", "cavalry_unit"]);
        for (kind, members) in [
            (TroopKind::Militia, 900),
            (TroopKind::Militia, 800),
            (TroopKind::LightArtillery, 1_100),
        ] {
            let more = add_troop(&mut day, "More", kind, members);
            day.join_army(more, id, HERE).unwrap();
        }
        let leader = Unit::Person(day.people[0].id);
        day.join_army(leader, id, HERE).unwrap();
        // The third militia has none.
        let expected = [
            "light_artillery_unit",
            "musket_militia_unit",
            "cavalry_unit",
            "individual",
            "musket_militia_unit",
        ];
        assert_eq!(models(&day), expected);
        assert_eq!(info(&day, id).look.model, "light_artillery_unit");
    }

    /// Two warships of the player's country on the open sea, and a fleet with both of them.
    fn with_fleet() -> (Day, ArmyId, [Unit; 2]) {
        let mut day = at_sea();
        let first = Unit::Ship(day.ships[0].id);
        let second = add_ship(&mut day, Vec2::new(125.0, 70.0));
        let fleet = day.form_army(first, "1st Fleet", None).unwrap();
        day.join_army(second, fleet, HERE).unwrap();
        (day, fleet, [first, second])
    }

    #[test]
    fn ships_form_a_fleet() {
        let (day, id, [first, second]) = with_fleet();
        let expected = [
            "Aldoria forms 1st Fleet with Aurora",
            "Aurora, a medium warship, joins 1st Fleet",
        ];
        assert_eq!(last(&day, 2), expected);
        let fleet = info(&day, id);
        assert_eq!((fleet.what.as_str(), fleet.people), ("2 ships", 0));
        assert_eq!(fleet.sign(), "1st Fleet  \u{b7}  2 ships");
        assert_eq!(fleet.place, Some(Vec2::new(120.0, 70.0)));
        for unit in [first, second] {
            let info = day.unit(unit).unwrap();
            assert_eq!((info.place, info.army), (None, Some(id)));
        }
        assert!(
            day.ships_of(id)
                .all(|it| Vec2::from(it.place) == Vec2::new(120.0, 70.0))
        );
        let saved = serde_json::to_string(&day).unwrap();
        assert_eq!(serde_json::from_str::<Day>(&saved).unwrap(), day);
        assert_eq!(day.next_fleet_name(), "2nd Fleet");
    }

    #[test]
    fn a_fleet_sails_and_breaks_up() {
        let (mut day, id, [first, second]) = with_fleet();
        // Both of them have 10 moves.
        let goal = Vec2::new(130.0, 70.0);
        day.move_unit(Unit::Army(id), goal, 1.0, None, 4.0).unwrap();
        assert_eq!(last(&day, 1), ["1st Fleet sails, using 4 moves"]);
        for ship in day.ships.iter().filter(|it| it.army == Some(id)) {
            let found = (Vec2::from(ship.place), ship.heading, ship.moves);
            assert_eq!(found, (goal, 1.0, 6.0));
        }
        let out = Vec2::new(135.0, 70.0);
        day.leave_army(second, Some(out)).unwrap();
        assert_eq!(day.unit(second).unwrap().place, Some(out));
        day.leave_army(first, None).unwrap();
        assert_eq!(
            last(&day, 2),
            ["Aurora leaves 1st Fleet", "1st Fleet breaks up"]
        );
        assert!(day.armies.is_empty());
    }

    #[test]
    fn a_fleet_goes_where_all_of_its_ships_can_go() {
        let (mut day, id, [first, _]) = with_fleet();
        let sailing = |day: &Day| info(day, id).means;
        let large = Means::Water(ShipKind::MediumWarship.into());
        assert_eq!(sailing(&day), large);
        day.ships[0].kind = ShipKind::Frigate;
        let both = Sailing::of([ShipKind::Frigate, ShipKind::MediumWarship]);
        assert_eq!(sailing(&day), Means::Water(both));
        assert_eq!(both.waters(), "Coasts");
        let place = Vec2::new(102.0, 70.0);
        assert!(both.can_float(&shallow_coast(), place));
        assert!(!both.can_float(&coast_map(), place));
        // The most expensive one is in front.
        assert_eq!(info(&day, id).look.model, "medium_warship");
        day.leave_army(first, None).unwrap();
        assert_eq!(sailing(&day), large);
    }

    #[test]
    fn ships_and_land_units_stay_apart() {
        let (mut day, fleet, _) = with_fleet();
        let ship = add_ship(&mut day, Vec2::new(130.0, 70.0));
        let troop = Unit::Troop(day.troops[0].id);
        let error = day.join_army(troop, fleet, HERE).unwrap_err();
        assert!(error.ends_with("can't be a part of 1st Fleet."), "{error}");
        let army = day.form_army(troop, "Guard", None).unwrap();
        let error = day.join_army(ship, army, HERE).unwrap_err();
        assert_eq!(error, "Aurora can't be a part of Guard.");
        let error = day.form_army(ship, "guard", None).unwrap_err();
        assert_eq!(error, "There is already an army called Guard.");
        // A fleet of another country is another fleet.
        let other = Unit::Ship(day.ships[1].id);
        day.choose_country(day.countries[1].id).unwrap();
        let error = day.join_army(other, fleet, HERE).unwrap_err();
        assert!(error.contains("another country"), "{error}");
        day.assign_unit(Unit::Army(fleet), day.countries[1].id)
            .unwrap();
        let theirs = day.countries[1].id;
        assert!(day.ships.iter().take(1).all(|it| it.country == theirs));
    }

    #[test]
    fn numbers_have_endings() {
        let expected = [
            "1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "112th",
        ];
        let numbers = [1, 2, 3, 4, 11, 12, 13, 21, 112];
        assert_eq!(numbers.map(numbered), expected);
    }
}
