//! The battles of the day, as they are in the saved game. The player can leave one and go on with
//! it later, but no battle lasts longer than a day: the next day only begins when all of them are
//! resolved.
//!
//! Until then, those who take part can't do anything else. If more units come to the region in the
//! meantime, they join in. A battle is also over as soon as there are no units of two countries
//! left in it. `battle_turns.rs` has the battle itself.
//!
//! After that, the armies are on the map of the world as before, without those who were killed or
//! have surrendered. Ships that were sunk are gone with everybody on board. Until then, only the battle itself knows about them. Whoever has done something in the
//! battle has no moves left on that day, and neither has anybody else in the same army. Nobody can
//! fight in that region again until the next day.

use std::{collections::HashSet, iter, mem};

use bevy::math::Vec2;
use serde::{Deserialize, Serialize};

use crate::{
    battle_forts::SavedFort,
    battle_report::Report,
    day::{Claim, Day, Place},
    ids::{ArmyId, BuildingId, CountryId, SomeId},
    news::{Event, News},
    troops::Troop,
    units::{Info, Unit},
};

fn is_zero(count: &u32) -> bool {
    *count == 0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedBattle {
    pub region: u16,
    /// Whether it is over.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_resolved: bool,
    pub round: u32,
    /// How many attacks there were. Older files don't have that.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub attacks: u32,
    /// What the player calls it. It has no name until it is over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Who has won, if anybody. The player says that together with the name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub winner: Option<CountryId>,
    /// All countries in the order of their turns, and whose turn it is.
    pub countries: Vec<CountryId>,
    pub turn: CountryId,
    /// How many times as large the region was as on the map of the world.
    pub scale: f32,
    pub units: Vec<SavedWarrior>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedWarrior {
    pub unit: SomeId,
    /// Where they are in the battle, as a position on the map of the world.
    pub place: Place,
    /// How much movement they have left in this turn.
    pub movement: f32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_fought: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_entrenched: bool,
    /// How many of a troop are still alive. Older files don't have that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub members: Option<u32>,
    /// How many times they can still shoot. Older files don't have that either.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volleys: Option<u32>,
    /// How many cannons they have, if they don't have as many as they can use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cannons: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_surrendered: bool,
    /// The unit that they have split off from in this battle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_of: Option<SomeId>,
    /// Whether they have done anything in the whole battle.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_acted: bool,
    /// Whether they are in the fort. The fort is there too, with everybody inside as its members.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_inside: bool,
    /// Only for a fort.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fort: Option<SavedFort>,
    /// Only for a ship: where its bow points, as an angle clockwise from north. Its `members` are
    /// how much of its hull is left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<f32>,
}

impl SavedWarrior {
    /// Whether nobody of them can take part anymore.
    pub fn is_out(&self) -> bool {
        self.has_surrendered || self.members == Some(0)
    }
}

/// A position as it is in the saved game. Battles need more digits than the map of the world.
pub fn rounded(place: Vec2) -> Place {
    ((place * 10_000.0).round() / 10_000.0).into()
}

impl SavedBattle {
    pub fn warrior(&self, unit: impl Into<SomeId>) -> Option<&SavedWarrior> {
        let unit = unit.into();
        self.units.iter().find(|it| it.unit == unit)
    }

    /// Whether nobody has done anything yet, so that it doesn't matter who goes first.
    pub fn is_untouched(&self) -> bool {
        let is_first = self.countries.first() == Some(&self.turn);
        self.round == 1 && is_first && !self.units.iter().any(|it| it.has_acted)
    }

    /// How many have split off from a unit in this battle.
    pub fn parts_of(&self, unit: impl Into<SomeId>) -> usize {
        let unit = unit.into();
        let units = self.units.iter();
        units.filter(|it| it.part_of == Some(unit)).count()
    }

    /// Whether at least two countries still have somebody in it who can fight.
    fn goes_on(&self, day: &Day) -> bool {
        let is_there = |it: &Info| {
            let can_fight = matches!(it.unit, Unit::Troop(_) | Unit::Ship(_));
            can_fight && (it.place.is_some() || it.army.is_some() || it.fort.is_some())
        };
        let units = day.units().filter(is_there);
        let units = units.filter(|it| self.warrior(it.unit).is_some());
        let mut countries = units.map(|it| it.country);
        let first = countries.next();
        first.is_some_and(|first| countries.any(|it| it != first))
    }
}

impl Day {
    pub fn battle_in(&self, region: u16) -> Option<&SavedBattle> {
        self.battles.iter().find(|it| it.region == region)
    }

    /// Whether a unit takes part in a battle. For an army, that is so if any of its units does.
    pub fn is_in_battle(&self, unit: Unit) -> bool {
        let is_in = |unit: Unit| {
            let mut battles = self.battles.iter().filter(|it| !it.is_resolved);
            battles.any(|it| it.warrior(unit).is_some())
        };
        match unit {
            Unit::Army(id) => self.ranks(id).any(|it| is_in(it.unit)),
            _ => is_in(unit),
        }
    }

    /// Begins a battle, or keeps how far it has got. Those who have split off are troops of their
    /// own until it is over.
    pub fn save_battle(&mut self, battle: SavedBattle) {
        for warrior in &battle.units {
            let is_there = self.troops.iter().any(|it| warrior.unit == it.id.into());
            let (Some(whole), Some(members)) = (warrior.part_of, warrior.members) else {
                continue;
            };
            let mut troops = self.troops.iter_mut();
            let whole = troops.find(|it| whole == it.id.into());
            if let Some(whole) = whole.filter(|_| !is_there) {
                whole.members = whole.members.saturating_sub(members);
                let part = Troop {
                    id: warrior.unit.troop(),
                    members,
                    ..whole.clone()
                };
                self.troops.push(part);
            }
        }
        let mut battles = self.battles.iter_mut();
        if let Some(before) = battles.find(|it| it.region == battle.region) {
            *before = battle;
            return;
        }
        let news = News::new(None, Event::BattleBegan);
        self.newsreel.push(news.in_region(Some(battle.region)));
        self.battles.push(battle);
    }

    /// Resolves a battle. Those who have done something in it have no moves left then, and those who
    /// were killed or have surrendered are gone.
    pub fn end_battle(&mut self, region: u16) {
        let mut battles = self.battles.iter_mut();
        let Some(battle) = battles.find(|it| it.region == region && !it.is_resolved) else {
            return;
        };
        battle.is_resolved = true;
        let acted = battle.units.iter().filter(|it| it.has_acted);
        let acted: HashSet<_> = acted.map(|it| it.unit).collect();
        let battle = battle.clone();
        let report = Report::new(self, &battle);
        self.use_up_moves(&acted);
        let fallen = self.fallen_forts(&battle);
        self.leave_forts(&battle.units);
        self.count_losses(&battle.units);
        self.sink_ships(&battle);
        for side in report.sides.iter().filter(|it| it.lost() > 0) {
            let lost = Event::BattleLosses {
                people: side.lost(),
                surrendered: side.surrendered,
                name: battle.name.clone(),
            };
            let news = News::new(Some(side.country), lost);
            self.newsreel.push(news.in_region(Some(region)));
        }
        self.give_forts_away(&battle, fallen);
        self.battle_names.extend(battle.name.clone());
        let winner = match battle.name {
            Some(_) => battle.winner,
            None => report.winner.filter(|_| report.has_fights()),
        };
        let over = Event::BattleEnded {
            name: battle.name,
            rounds: battle.round,
        };
        let news = News::new(winner, over);
        self.newsreel.push(news.in_region(Some(region)));
    }

    /// Ships are as the battle has left them. Those without any hull are gone, with everybody and
    /// everything on board.
    fn sink_ships(&mut self, battle: &SavedBattle) {
        let mut sunk = Vec::new();
        for ship in &mut self.ships {
            let Some(saved) = battle.warrior(ship.id) else {
                continue;
            };
            if let Some(hull) = saved.members {
                ship.damage = ship.kind.hull().saturating_sub(hull);
            }
            ship.rounds = saved.volleys.unwrap_or(ship.rounds);
            if saved.is_out() {
                sunk.push(ship.clone());
            }
        }
        for ship in sunk {
            let on_board = self.passengers(Unit::Ship(ship.id));
            let on_board: Vec<_> = on_board.map(|it| (it.unit, it.people)).collect();
            let sinking = Event::ShipSunk {
                name: ship.name.clone(),
                kind: ship.kind,
                people: on_board.iter().map(|it| it.1).sum(),
            };
            let news = News::new(Some(ship.country), sinking).about(ship.id);
            self.newsreel.push(news.in_region(Some(battle.region)));
            let is_lost = |unit: Unit, army: Option<ArmyId>| {
                let mut lost = on_board.iter().map(|it| it.0);
                lost.any(|it| it == unit || army.is_some_and(|army| it == Unit::Army(army)))
            };
            let drowned = self
                .people
                .extract_if(.., |it| is_lost(Unit::Person(it.id), it.army));
            for person in drowned {
                let event = Event::PersonDrowned {
                    name: person.name,
                    ship: ship.name.clone(),
                };
                let news = News::new(Some(person.country), event).about(person.id);
                self.newsreel.push(news);
            }
            self.troops
                .retain(|it| !is_lost(Unit::Troop(it.id), it.army));
            self.armies.retain(|it| !is_lost(Unit::Army(it.id), None));
            self.ships.retain(|it| it.id != ship.id);
        }
    }

    /// Forts are as the battle has left them, and whoever has marched out stands where they were at
    /// the end.
    fn leave_forts(&mut self, units: &[SavedWarrior]) {
        for saved in units {
            let Some(fort) = &saved.fort else {
                continue;
            };
            let forts = self.buildings.iter_mut();
            for building in forts.filter(|it| saved.unit == it.id.into()) {
                (building.worn, building.store) = (fort.worn, fort.store);
            }
        }
        for saved in units.iter().filter(|it| !it.is_inside) {
            let mut troops = self.troops.iter();
            let troop = troops.find(|it| saved.unit == it.id.into() && it.fort.is_some());
            if let Some(unit) = troop.map(|it| Unit::Troop(it.id)) {
                self.come_out(unit, Some(saved.place.into()));
            }
        }
    }

    /// The forts whose garrison is gone, with the country that has attacked each of them last. That
    /// isn't so if everybody has marched out, as long as somebody is left of those.
    fn fallen_forts(&self, battle: &SavedBattle) -> Vec<(BuildingId, CountryId)> {
        let forts = battle.units.iter().filter(|it| it.is_out());
        let forts = forts.filter_map(|saved| {
            let attacker = saved.fort.as_ref()?.attacker?;
            let mut buildings = self.buildings.iter();
            let fort = buildings.find(|it| saved.unit == it.id.into())?.id;
            let troops = self.troops.iter().filter(|it| it.fort == Some(fort));
            let mut garrison = troops.filter_map(|it| battle.warrior(it.id));
            let has_left = |it: &SavedWarrior| !it.is_inside && !it.is_out();
            (garrison.clone().any(|it| it.is_inside) || !garrison.any(has_left))
                .then_some((fort, attacker))
        });
        forts.collect()
    }

    /// A fort that has fallen goes to the country that has attacked it last, with everything that is
    /// in its store. They need somebody who is still there for that. Individuals who were inside
    /// stand in front of it then. The region goes with it, unless there is a city, which keeps that.
    /// Ships can't take one: nobody is in it then.
    fn give_forts_away(&mut self, battle: &SavedBattle, fallen: Vec<(BuildingId, CountryId)>) {
        for (id, attacker) in fallen {
            let Some(fort) = self.building(id).copied() else {
                continue;
            };
            let region = fort.region;
            let from = self.owner_of_building(&fort).map(|it| it.id);
            let is_there = |it: &Troop| {
                it.country == attacker && battle.warrior(it.id).is_some_and(|it| !it.is_out())
            };
            let has_city = self.cities.iter().any(|it| it.region == Some(region));
            let is_taken = self.troops.iter().any(is_there);
            if is_taken {
                if !has_city {
                    self.claims.retain(|it| it.region != region);
                    self.claims.push(Claim {
                        region,
                        country: attacker,
                    });
                }
                let is_foreign = self.owner_of(region).is_none_or(|it| it.id != attacker);
                for building in self.buildings.iter_mut().filter(|it| it.id == id) {
                    building.holder = is_foreign.then_some(attacker);
                }
                let people = self.people.iter().filter(|it| it.fort == Some(id));
                let people: Vec<_> = people.map(|it| Unit::Person(it.id)).collect();
                for person in people {
                    self.come_out(person, None);
                }
            }
            let size = fort.size;
            let (country, event) = match is_taken {
                true => (Some(attacker), Event::FortTaken { size, from }),
                false => (from, Event::FortFell { size }),
            };
            let news = News::new(country, event).about(fort.id);
            self.newsreel.push(news.in_region(Some(region)));
        }
    }

    /// Says that nothing can be done with a fort while it is in a battle, if that is so.
    pub fn check_peace(&self, fort: BuildingId) -> Result<(), String> {
        let mut battles = self.battles.iter().filter(|it| !it.is_resolved);
        match battles.any(|it| it.warrior(fort).is_some()) {
            true => Err("This fort is in a battle.".into()),
            false => Ok(()),
        }
    }

    fn count_losses(&mut self, units: &[SavedWarrior]) {
        for troop in &mut self.troops {
            let Some(saved) = units.iter().find(|it| it.unit == troop.id.into()) else {
                continue;
            };
            troop.members = match saved.is_out() {
                true => 0,
                false => saved.members.unwrap_or(troop.members).min(troop.members),
            };
            troop.cannons = saved.cannons.or(troop.cannons);
            // Without a shot, nothing is different.
            if let Some(left) = saved.volleys.filter(|it| *it != troop.rounds_left()) {
                troop.rounds = Some(left);
            }
        }
        // Whoever has split off goes back to the others, even if none of those are left.
        for warrior in units {
            let part_of = |unit: SomeId| units.iter().find(|it| it.unit == unit)?.part_of;
            let whole = iter::successors(warrior.part_of, |it| part_of(*it)).last();
            let place = |unit: SomeId| self.troops.iter().position(|it| unit == it.id.into());
            if let Some(whole) = whole.and_then(place)
                && let Some(part) = place(warrior.unit)
            {
                let rounds = [whole, part].map(|it| {
                    let troop = &self.troops[it];
                    u64::from(troop.members) * u64::from(troop.rounds_left())
                });
                let pair = [whole, part].map(|it| &self.troops[it]);
                let cannons = pair.iter().any(|it| it.cannons.is_some());
                let cannons = cannons.then(|| pair.iter().map(|it| it.cannons_left()).sum());
                let members = mem::take(&mut self.troops[part].members);
                let whole = &mut self.troops[whole];
                whole.members += members;
                whole.cannons = cannons;
                // They share what they have left.
                if members > 0 {
                    let each = rounds.iter().sum::<u64>() / u64::from(whole.members);
                    whole.rounds = Some(each as u32);
                }
            }
        }
        self.troops.retain(|it| it.members > 0);
    }

    /// Takes all moves from these units, and from everybody who is in an army with one of them.
    fn use_up_moves(&mut self, units: &HashSet<SomeId>) {
        let armies = self.units().filter(|it| units.contains(&it.unit.into()));
        let armies: HashSet<_> = armies.filter_map(|it| it.army).collect();
        let is_done = |id: SomeId, army: Option<ArmyId>| {
            units.contains(&id) || army.is_some_and(|it| armies.contains(&it))
        };
        let people = self.people.iter_mut();
        for person in people.filter(|it| is_done(it.id.into(), it.army)) {
            person.moves = 0.0;
        }
        let troops = self.troops.iter_mut();
        for troop in troops.filter(|it| is_done(it.id.into(), it.army)) {
            troop.moves = 0.0;
        }
        let ships = self.ships.iter_mut();
        for ship in ships.filter(|it| is_done(it.id.into(), it.army)) {
            ship.moves = 0.0;
        }
    }

    /// Ends the battles that nobody can fight anymore.
    pub fn end_battles(&mut self) {
        let over = self.battles.iter().filter(|it| !it.is_resolved);
        let over = over.filter(|it| !it.goes_on(self));
        let over: Vec<_> = over.map(|it| it.region).collect();
        for region in over {
            self.end_battle(region);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        battle_turns::tests::besieged,
        founding::tests::map,
        ids::TroopId,
        meetings::{
            meetings,
            tests::{HERE, countries_in, met, met_with},
        },
    };

    fn battle(day: &Day) -> SavedBattle {
        let mut units = Vec::new();
        for it in day.units() {
            match it.unit {
                Unit::Army(id) => units.extend(day.ranks(id).map(|it| it.unit)),
                unit => units.push(unit),
            }
        }
        let units = units.into_iter().map(|unit| SavedWarrior {
            unit: unit.into(),
            place: Vec2::ONE.into(),
            movement: 10.0,
            has_fought: false,
            is_entrenched: false,
            members: None,
            volleys: None,
            cannons: None,
            has_surrendered: false,
            part_of: None,
            has_acted: false,
            is_inside: false,
            fort: None,
            heading: None,
        });
        let countries: Vec<_> = day.countries.iter().map(|it| it.id).collect();
        SavedBattle {
            region: HERE.unwrap(),
            is_resolved: false,
            round: 1,
            attacks: 0,
            name: None,
            winner: None,
            turn: countries[0],
            countries,
            scale: 5.0,
            units: units.collect(),
        }
    }

    #[test]
    fn nobody_can_do_anything_else_during_a_battle() {
        let (mut day, _) = met();
        let army = Unit::Army(day.armies[0].id);
        let militia = Unit::Troop(day.troops[0].id);
        let leader = Unit::Person(day.people[0].id);
        let check = |day: &Day, unit| day.check_leads(&day.unit(unit).unwrap());
        day.save_battle(battle(&day));
        for unit in [army, militia, leader] {
            assert!(check(&day, unit).unwrap_err().ends_with("is in a battle."));
        }
        assert!(day.dismiss(militia).is_err());
        day.end_battle(HERE.unwrap());
        for unit in [army, militia, leader] {
            assert_eq!(check(&day, unit), Ok(()));
        }
        // Nobody has fought, so it has no name.
        let over = Event::BattleEnded {
            name: None,
            rounds: 1,
        };
        let events: Vec<_> = day.newsreel.iter().map(|it| &it.event).collect();
        assert!(events.ends_with(&[&Event::BattleBegan, &over]));
    }

    /// A battle for the fort of the second country, in which everybody inside was killed.
    fn fallen() -> (Day, SavedBattle) {
        let day = besieged();
        let mut battle = battle(&day);
        let attacker = day.countries[0].id;
        for saved in &mut battle.units {
            let troop = day.troops.iter().find(|it| saved.unit == it.id.into());
            if troop.is_some_and(|it| it.fort.is_some()) {
                (saved.is_inside, saved.members) = (true, Some(0));
            }
        }
        let fort = SavedWarrior {
            unit: day.buildings[0].id.into(),
            members: Some(0),
            fort: Some(SavedFort {
                worn: 500,
                attacker: Some(attacker),
                ..SavedFort::default()
            }),
            ..battle.units[0].clone()
        };
        battle.units.push(fort);
        (day, battle)
    }

    fn resolve(mut day: Day, battle: SavedBattle) -> Day {
        day.save_battle(battle);
        day.end_battle(HERE.unwrap());
        day
    }

    #[test]
    fn a_fort_goes_to_those_who_take_it() {
        let (day, battle) = fallen();
        let [player, enemy] = [0, 1].map(|it| day.countries[it].id);
        let after = resolve(day.clone(), battle.clone());
        let owner = |day: &Day| day.owner_of(HERE.unwrap()).unwrap().id;
        assert_eq!(owner(&after), player);
        // Its walls stay as they are, and nothing is left in its store.
        let fort = after.buildings[0];
        assert!(fort.wear().is_out() && fort.store.is_nothing());
        // Whoever can't fight stands in front of it.
        let guest = after.people.last().unwrap();
        assert!(guest.fort.is_none() && guest.place.is_some());
        let events = after.newsreel.iter().map(|it| &it.event);
        let taken = Event::FortTaken {
            size: fort.size,
            from: Some(enemy),
        };
        assert!(events.clone().any(|it| *it == taken));

        // With a city of somebody else, only the fort changes hands.
        let mut with_city = day.clone();
        let (met, _) = met();
        with_city.cities = met.cities;
        with_city.cities[0].country = enemy;
        with_city.claims.clear();
        let mut after = resolve(with_city.clone(), battle.clone());
        assert_eq!(owner(&after), enemy);
        let fort = after.buildings[0];
        let holder = |day: &Day| day.owner_of_building(&day.buildings[0]).unwrap().id;
        assert_eq!((holder(&after), fort.holder), (player, Some(player)));
        assert!(after.people.last().unwrap().fort.is_none());
        // Those who have taken it can move in, and stay there.
        after.buildings[0].worn = 0;
        after.choose_country(player).unwrap();
        let leader = Unit::Person(after.people[0].id);
        after.people[0].place = Some(fort.place().into());
        after.enter_fort(leader, fort.id, HERE).unwrap();
        let before = after.clone();
        crate::forts::turn_out(&before, &mut after);
        assert_eq!(after.people[0].fort, Some(fort.id));
        // The others can't.
        after.choose_country(enemy).unwrap();
        let guest = Unit::Person(after.people.last().unwrap().id);
        after.people.last_mut().unwrap().place = Some(fort.place().into());
        let error = after.enter_fort(guest, fort.id, HERE).unwrap_err();
        assert!(error.starts_with("This fort belongs to"), "{error}");
        // With the city, the fort is like any other for them.
        let mut given = after.clone();
        given.assign_city(given.cities[0].id, player).unwrap();
        assert_eq!((owner(&given), given.buildings[0].holder), (player, None));
        // Without the city, the region goes to whoever holds the fort.
        let city = after.cities[0].id;
        after.destroy_city(city).unwrap();
        assert_eq!((owner(&after), after.buildings[0].holder), (player, None));
        // Taking it back makes it like any other again.
        let mut back = with_city;
        back.buildings[0].holder = Some(player);
        let mut retaken = battle.clone();
        retaken
            .units
            .last_mut()
            .unwrap()
            .fort
            .as_mut()
            .unwrap()
            .attacker = Some(enemy);
        // One of theirs is still there outside.
        let mut inside = retaken.units.iter_mut().filter(|it| it.is_inside);
        let relief = inside.next().unwrap();
        (relief.is_inside, relief.members) = (false, Some(50));
        let after = resolve(back, retaken);
        assert_eq!(after.buildings[0].holder, None);

        // Nobody takes it if they are all gone too.
        let mut nobody_left = battle.clone();
        for saved in &mut nobody_left.units {
            saved.members = Some(0);
        }
        assert_eq!(owner(&resolve(day.clone(), nobody_left)), enemy);
        // It hasn't fallen if everybody has marched out.
        let mut outside = battle;
        for saved in outside.units.iter_mut().filter(|it| it.is_inside) {
            (saved.is_inside, saved.members) = (false, Some(50));
        }
        let after = resolve(day, outside);
        assert_eq!(owner(&after), enemy);
        assert!(after.troops.iter().all(|it| it.fort.is_none()));
    }

    #[test]
    fn nobody_repairs_a_fort_during_a_battle() {
        let (mut day, battle) = fallen();
        let fort = day.buildings[0].id;
        day.buildings[0].worn = 100;
        assert_eq!(day.check_peace(fort), Ok(()));
        day.save_battle(battle);
        assert!(day.check_peace(fort).is_err());
        assert!(day.repair_building(fort).is_err());
        assert!(day.destroy_building(fort).is_err());
    }

    #[test]
    fn a_battle_is_over_when_only_one_side_is_left() {
        let (mut day, _) = met();
        day.save_battle(battle(&day));
        day.end_battles();
        assert!(!day.battles[0].is_resolved);
        day.troops.pop();
        day.end_battles();
        assert!(day.battles[0].is_resolved);
    }

    #[test]
    fn losses_count_when_a_battle_is_resolved() {
        let (mut day, [own, enemy]) = met();
        let mut battle = battle(&day);
        let ids: Vec<_> = day.troops.iter().map(|it| it.id).collect();
        let mut warrior = |number: usize| {
            let id: SomeId = ids[number].into();
            battle
                .units
                .iter_mut()
                .position(|it| it.unit == id)
                .unwrap()
        };
        let [first, second, third] = [0, 1, 2].map(&mut warrior);
        battle.units[first].members = Some(700);
        battle.units[second].members = Some(0);
        battle.units[third].members = Some(450);
        battle.units[third].has_surrendered = true;
        let before: Vec<_> = day.troops.iter().map(|it| it.members).collect();
        day.save_battle(battle);
        assert_eq!(day.troops.len(), 3);
        day.end_battle(HERE.unwrap());
        assert_eq!(day.troops.len(), 1);
        assert_eq!((day.troops[0].id, day.troops[0].members), (ids[0], 700));
        let lost = |country, people, surrendered| {
            let mut news = day.newsreel.iter();
            let event = Event::BattleLosses {
                people,
                surrendered,
                name: None,
            };
            news.any(|it| it.country == Some(country) && it.event == event)
        };
        assert!(lost(own, before[0] - 700 + before[1], 0));
        assert!(lost(enemy, before[2], 450));
    }

    #[test]
    fn they_share_their_cannons_when_they_come_back() {
        let (mut day, _) = met();
        day.troops[0].kind = crate::troops::TroopKind::Artillery;
        day.troops[0].members = 200;
        day.troops[0].cannons = Some(9);
        let id = day.troops[0].id;
        let mut battle = battle(&day);
        let number = battle.units.iter().position(|it| it.unit == id.into());
        let whole = &mut battle.units[number.unwrap()];
        (whole.members, whole.cannons) = (Some(100), Some(5));
        let mut part = whole.clone();
        (part.unit, part.part_of) = (TroopId::new().into(), Some(whole.unit));
        part.cannons = Some(4);
        battle.units.push(part);
        // Too few are left for five cannons.
        battle.units[number.unwrap()].members = Some(30);
        day.save_battle(battle);
        day.end_battle(HERE.unwrap());
        let troop = day.troop(id).unwrap();
        assert_eq!((troop.members, troop.cannons), (130, Some(7)));
    }

    #[test]
    fn those_who_have_split_off_come_back_after_the_battle() {
        let (mut day, [own, _]) = met();
        let mut battle = battle(&day);
        let first = day.troops[0].clone();
        let number = battle
            .units
            .iter()
            .position(|it| it.unit == first.id.into());
        let number = number.unwrap();
        // First some are killed, and then half of the others split off, and half of those again.
        let split = |battle: &mut SavedBattle, from: usize, members: u32| {
            let id: SomeId = TroopId::new().into();
            let mut part = battle.units[from].clone();
            (part.unit, part.part_of) = (id, Some(part.unit));
            part.members = Some(members);
            battle.units[from].members = battle.units[from].members.map(|it| it - members);
            battle.units.push(part);
            battle.units.len() - 1
        };
        battle.units[number].members = Some(800);
        let part = split(&mut battle, number, 400);
        day.save_battle(battle.clone());
        assert_eq!(day.troops.len(), 4);
        assert_eq!(day.troops[3].army, first.army);
        let smaller = split(&mut battle, part, 200);
        day.save_battle(battle.clone());
        day.save_battle(battle.clone());
        let members = day.troops.iter().map(|it| it.members).sum::<u32>();
        assert_eq!(
            members,
            met().0.troops.iter().map(|it| it.members).sum::<u32>()
        );

        // Nobody is left of the first ones.
        battle.units[number].members = Some(0);
        battle.units[smaller].members = Some(150);
        day.save_battle(battle);
        day.end_battle(HERE.unwrap());
        assert_eq!(day.troops.len(), 3);
        assert_eq!(day.troop(first.id).unwrap().members, 350);
        let mut news = day.newsreel.iter().filter(|it| it.country == Some(own));
        let lost = Event::BattleLosses {
            people: 650,
            surrendered: 0,
            name: None,
        };
        assert!(news.any(|it| it.event == lost));
    }

    #[test]
    fn whoever_does_something_in_a_battle_does_not_move_on_that_day() {
        let resolve = |acted: usize| {
            let (mut day, _) = met();
            let mut battle = battle(&day);
            battle.units[acted].has_acted = true;
            day.save_battle(battle);
            day.end_battle(HERE.unwrap());
            day
        };
        let moves = |day: &Day, unit: Unit| day.unit(unit).unwrap().moves;
        // One troop of the army is enough for all of it. It is still the same army.
        let (before, _) = met();
        let riders = battle(&before).units.iter().position(|it| {
            let troop = before.troops.iter().find(|it| it.name == "Riders");
            it.unit == troop.unwrap().id.into()
        });
        let day = resolve(riders.unwrap());
        assert!(day.troops[..2].iter().all(|it| it.moves == 0.0));
        assert!(day.troops[..2].iter().all(|it| it.army.is_some()));
        assert_eq!(moves(&day, Unit::Army(day.armies[0].id)), 0.0);
        assert!(day.troops[2].moves > 0.0 && day.people[0].moves > 0.0);
        // On the next day, they can move again.
        let next = day.next();
        assert!(next.battles.is_empty());
        assert!(next.troops[0].moves > 0.0);

        // Without that, a battle costs nothing.
        let (mut day, _) = met();
        let before = day.troops.clone();
        day.save_battle(battle(&day));
        day.end_battle(HERE.unwrap());
        assert_eq!(day.troops, before);
    }

    #[test]
    fn the_player_can_go_on_with_the_battles_of_others() {
        let map = map();
        let (mut day, countries) = met_with(2);
        day.found_country("Far Away", crate::colors::CountryColor::numbered(5))
            .unwrap();
        assert!(meetings(&day, &map).is_empty());
        day.save_battle(battle(&day));
        let found = meetings(&day, &map);
        assert!(found[0].has_begun);
        assert_eq!(countries_in(&found[0]), countries);
        // It isn't offered again after it.
        day.end_battle(HERE.unwrap());
        assert!(meetings(&day, &map).is_empty());
    }
}
