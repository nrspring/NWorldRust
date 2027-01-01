//! Cities, troops and armies that can't be resupplied. The player says which ones, and when they can
//! be again. As long as it lasts, they get no ammunition (`ammunition.rs`), they lose some of their people whenever a day ends, and a city doesn't grow.
//! Ships can be cut off as well. They aren't damaged by that, but the troops on board lose members.
//! For the troops in a fort, that only begins when it has nothing left for them. `forts.rs` is
//! about that.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    mem,
};

use crate::{
    armies::Army,
    calendar::Date,
    day::{Building, Day},
    ids::{ArmyId, CityId, ShipId, SomeId, TroopId},
    news::{Event, News, city_of},
    ships::Ship,
    troops::Troop,
    units::Unit,
};

/// The smallest and the largest share of the people that a day without supplies takes.
const LOSS: [f64; 2] = [0.05, 0.1];

/// A city never gets smaller than this because of that.
const FEWEST: u32 = 100;

/// The share of the people that a day without supplies takes. That is a different one for each city and
/// troop, and for each day. It looks like chance, but it is the same whenever somebody asks, so
/// that the player can see before the day ends what the next one brings.
fn loss(id: impl Into<SomeId>, date: Date) -> f64 {
    let Date { year, month, day } = date;
    let mut hasher = DefaultHasher::new();
    (id.into(), year, month, day).hash(&mut hasher);
    let luck = hasher.finish() as f64 / u64::MAX as f64;
    LOSS[0] + luck * (LOSS[1] - LOSS[0])
}

/// How many people are left in a city that loses a share of them.
fn people_left(people: u32, loss: f64) -> u32 {
    let gone = (f64::from(people) * loss).round() as u32;
    people.saturating_sub(gone).max(FEWEST.min(people))
}

/// The same for the members of a troop. That is always at least one less, except for the last one.
fn members_left(members: u32, loss: f64) -> u32 {
    let gone = (f64::from(members) * loss).ceil() as u32;
    members.saturating_sub(gone).max(1.min(members))
}

/// What the newsreel says when that begins or ends.
fn news_of(name: String, what: String, is_begun: bool) -> Event {
    match is_begun {
        true => Event::SuppliesStopped { name, what },
        false => Event::SuppliesResumed { name, what },
    }
}

impl Day {
    /// Says whether a city is cut off from supplies.
    pub fn set_city_cut_off(&mut self, id: CityId, cut_off: bool) -> Result<(), String> {
        let city = self.cities.iter_mut().find(|it| it.id == id);
        let city = city.ok_or("There is no such city.")?;
        if mem::replace(&mut city.cut_off, cut_off) != cut_off {
            let event = news_of(city.name.clone(), city_of(city.population), cut_off);
            let news = News::new(Some(city.country), event);
            self.newsreel.push(news.about(id).in_region(city.region));
        }
        Ok(())
    }

    /// The same for a troop. Nobody gets to those who are inside of a building.
    pub fn set_troop_cut_off(&mut self, id: TroopId, cut_off: bool) -> Result<(), String> {
        let is_trained = self.training_of(id).is_some();
        let troop = self.troops.iter_mut().find(|it| it.id == id);
        let troop = troop.ok_or("There is no such troop.")?;
        if troop.army.is_some() {
            let name = &troop.name;
            return Err(format!(
                "{name} is in an army, so this is about the whole army."
            ));
        }
        let inside = match troop.fort {
            Some(_) => Some("in a fort"),
            None if troop.ship.is_some() => Some("on a ship"),
            None => is_trained.then_some("in training"),
        };
        if let Some(inside) = inside {
            let name = &troop.name;
            return Err(format!("{name} is {inside}, so this depends on that."));
        }
        if mem::replace(&mut troop.cut_off, cut_off) != cut_off {
            let what = format!("with {}", troop.what());
            let event = news_of(troop.name.clone(), what, cut_off);
            let news = News::new(Some(troop.country), event);
            self.newsreel.push(news.about(id));
        }
        Ok(())
    }

    /// The same for an army, with all troops in it.
    pub fn set_army_cut_off(&mut self, id: ArmyId, cut_off: bool) -> Result<(), String> {
        let army = self.army(id).ok_or("There is no such army.")?;
        if army.ship.is_some() {
            return Err(format!(
                "{} is on a ship, so this depends on that.",
                army.name
            ));
        }
        let what = format!("with {}", self.info_of_army(army).what);
        for army in self.armies.iter_mut().filter(|it| it.id == id) {
            if mem::replace(&mut army.cut_off, cut_off) != cut_off {
                let event = news_of(army.name.clone(), what.clone(), cut_off);
                let news = News::new(Some(army.country), event);
                self.newsreel.push(news.about(id));
            }
        }
        Ok(())
    }

    /// The same for a ship. It is never damaged by that, but it gets no ammunition, and everybody on
    /// board is cut off too.
    pub fn set_ship_cut_off(&mut self, unit: Unit, cut_off: bool) -> Result<(), String> {
        let ship = self.ships.iter_mut().find(|it| Unit::Ship(it.id) == unit);
        let ship = ship.ok_or("There is no such ship.")?;
        if ship.army.is_some() {
            let name = &ship.name;
            return Err(format!(
                "{name} is in a fleet, so this is about the whole fleet."
            ));
        }
        if mem::replace(&mut ship.cut_off, cut_off) != cut_off {
            let what = format!("a {}", ship.kind.noun());
            let event = news_of(ship.name.clone(), what, cut_off);
            let news = News::new(Some(ship.country), event);
            self.newsreel.push(news.about(ship.id));
        }
        Ok(())
    }

    /// Whether a ship can't be resupplied. In a fleet, it is about all of its ships.
    pub fn is_ship_cut_off(&self, ship: &Ship) -> bool {
        let fleet = ship.army.and_then(|it| self.army(it));
        fleet.map_or(ship.cut_off, |it| it.cut_off)
    }

    /// The same for an army. On a ship, it is about that.
    pub fn is_army_cut_off(&self, army: &Army) -> bool {
        match army.ship {
            Some(ship) => self.is_cut_off_on(ship),
            None => army.cut_off,
        }
    }

    /// Whether those on a ship get nothing.
    fn is_cut_off_on(&self, ship: ShipId) -> bool {
        let ship = self.ships.iter().find(|it| it.id == ship);
        ship.is_some_and(|it| self.is_ship_cut_off(it))
    }

    /// Whether a troop loses members because of that. As long as it is trained, it doesn't, and
    /// neither does it in a fort that still has something for it. In an army, it is about the
    /// whole army, and on a ship about the ship.
    pub fn is_cut_off(&self, troop: &Troop) -> bool {
        match (troop.fort, troop.army) {
            (Some(fort), _) => self.building(fort).is_some_and(Building::is_starved),
            (_, Some(army)) => self.army(army).is_some_and(|it| self.is_army_cut_off(it)),
            _ if troop.ship.is_some() => troop.ship.is_some_and(|it| self.is_cut_off_on(it)),
            _ => troop.cut_off && self.training_of(troop.id).is_none(),
        }
    }

    /// What a day takes from all who are cut off. `before` is how that day has ended: nobody gets to
    /// those who have been inside of a building until then.
    pub fn suffer_shortages(&mut self, before: &Self) {
        let date = self.date;
        for city in self.cities.iter_mut().filter(|it| it.cut_off) {
            let people = city.population;
            city.population = people_left(people, loss(city.id, date));
            if city.population < people {
                let event = Event::CityShrank {
                    name: city.name.clone(),
                    gone: people - city.population,
                    population: city.population,
                };
                let news = News::new(Some(city.country), event);
                self.newsreel
                    .push(news.about(city.id).in_region(city.region));
            }
        }
        let is_cut_off = |id| before.troop(id).is_some_and(|it| before.is_cut_off(it));
        for troop in self.troops.iter_mut().filter(|it| is_cut_off(it.id)) {
            let members = troop.members;
            troop.members = members_left(members, loss(troop.id, date));
            if troop.members < members {
                let event = Event::TroopShrank {
                    name: troop.name.clone(),
                    gone: members - troop.members,
                    members: troop.members,
                };
                let news = News::new(Some(troop.country), event);
                self.newsreel.push(news.about(troop.id));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::Vec2;

    use super::*;
    use crate::{
        day::{
            BuildingKind,
            tests::{GROUND, founded},
        },
        dialogs::grouped,
        production::tests::with_militia,
    };

    fn headlines(day: &Day) -> Vec<String> {
        day.newsreel.iter().map(|it| it.headline(day)).collect()
    }

    #[test]
    fn a_shortage_takes_five_to_ten_percent() {
        assert_eq!(LOSS.map(|it| people_left(1_000, it)), [950, 900]);
        // A small city keeps its last people, and one that is even smaller doesn't get more.
        assert_eq!(
            [104, 100, 60].map(|it| people_left(it, 0.1)),
            [100, 100, 60]
        );
        assert_eq!(people_left(0, 0.1), 0);

        assert_eq!(LOSS.map(|it| members_left(1_000, it)), [950, 900]);
        // At least one of them, and never the last one.
        assert_eq!(
            [101, 10, 2, 1, 0].map(|it| members_left(it, 0.05)),
            [95, 9, 1, 1, 0]
        );

        // Each day is different, but it is always the same for that day.
        let id = CityId::new();
        let days = 400;
        let dates = std::iter::successors(Some(Date::FIRST), |it| Some(it.next())).take(days);
        let all: Vec<f64> = dates.map(|it| loss(id, it)).collect();
        assert!(all.iter().all(|it| (LOSS[0]..=LOSS[1]).contains(it)));
        let middle = all.iter().sum::<f64>() / days as f64;
        assert!((middle - 0.075).abs() < 0.005, "{middle}");
        assert_eq!(loss(id, Date::FIRST), all[0]);
        assert_ne!(all[0], all[1]);
        assert_ne!(loss(CityId::new(), Date::FIRST), all[0]);
    }

    #[test]
    fn a_city_without_supplies_shrinks() {
        let mut day = founded();
        let city = day.cities[0].id;
        assert!(day.set_city_cut_off(CityId::new(), true).is_err());
        let before = day.newsreel.len();
        for cut_off in [false, true, true] {
            day.set_city_cut_off(city, cut_off).unwrap();
        }
        let begun = "Port Aldor, a city of 10,000 people, can't be resupplied anymore";
        assert_eq!(headlines(&day)[before..], [begun]);

        let next = day.next();
        assert_eq!(next, day.next());
        let left = next.cities[0].population;
        assert!((9_000..=9_500).contains(&left), "{left}");
        // It still pays its taxes, for those who were there until the end of the day.
        let [coins, earned] = [&day, &next].map(|it| it.countries[0].stock.coin);
        assert_eq!(earned - coins, 10_000);
        let (gone, left) = (grouped((10_000 - left).into()), grouped(left.into()));
        assert_eq!(
            headlines(&next),
            [
                "Day 2 begins",
                "Aldoria takes in 10,000 coins",
                &format!("Port Aldor, without supplies, loses {gone} people and falls to {left}"),
            ]
        );

        // It goes on until somebody ends it.
        let mut then = next.next();
        assert!(then.cities[0].cut_off);
        assert!(then.cities[0].population < next.cities[0].population);
        then.set_city_cut_off(city, false).unwrap();
        let people = grouped(then.cities[0].population.into());
        let lifted = format!("Port Aldor, a city of {people} people, can be resupplied again");
        assert_eq!(headlines(&then).last(), Some(&lifted));
        assert!(then.next().cities[0].population > then.cities[0].population);

        // As small as it can get, there is nothing to say about it.
        day.cities[0].population = FEWEST;
        let next = day.next();
        assert_eq!(next.cities[0].population, FEWEST);
        assert_eq!(next.newsreel.len(), 2);
    }

    #[test]
    fn a_troop_without_supplies_loses_members() {
        let (mut day, id) = with_militia(200);
        let other = day.troops[0].clone();
        day.troops.push(Troop {
            id: TroopId::new(),
            ..other
        });
        assert!(day.set_troop_cut_off(TroopId::new(), true).is_err());
        day.set_troop_cut_off(id, true).unwrap();
        let name = day.troops[0].name.clone();
        let begun = format!("{name}, with 200 militia, can't be resupplied anymore");
        assert_eq!(headlines(&day).last(), Some(&begun));

        let next = day.next();
        let left = next.troop(id).unwrap().members;
        assert!((180..=190).contains(&left), "{left}");
        assert_eq!(next.troops[1].members, 200);
        let words = headlines(&next);
        let gone = 200 - left;
        let shrank = format!("{name}, without supplies, loses {gone} members and falls to {left}");
        assert!(words.contains(&shrank), "{words:?}");
        // Only those who are left are paid.
        let paid = format!("Aldoria pays {} coins for its troops and ships", 200 + left);
        assert!(words.contains(&paid), "{words:?}");

        // Inside of a building, nobody gets to them.
        let region = GROUND.region;
        let spot = Vec2::new(40.0, 30.0);
        let barracks = day.build(BuildingKind::Barracks, spot, 0.0, region.unwrap());
        day.train(id, barracks.unwrap(), None, region, spot)
            .unwrap();
        assert!(!day.is_cut_off(day.troop(id).unwrap()));
        assert!(day.set_troop_cut_off(id, false).is_err());
        assert_eq!(day.next().troop(id).unwrap().members, 200);
        let mut done = day.next().next();
        assert_eq!(done.troop(id).unwrap().members, 200);
        assert!(done.next().troop(id).unwrap().members < 200);
        assert!(done.is_cut_off(done.troop(id).unwrap()));
        done.set_troop_cut_off(id, false).unwrap();
        let lifted = format!("{name}, with 200 troops, can be resupplied again");
        assert_eq!(headlines(&done).last(), Some(&lifted));
    }

    #[test]
    fn older_files_have_no_shortages() {
        let (mut day, id) = with_militia(200);
        day.set_city_cut_off(day.cities[0].id, true).unwrap();
        day.set_troop_cut_off(id, true).unwrap();
        let mut json = serde_json::to_value(&day).unwrap();
        assert_eq!(serde_json::from_value::<Day>(json.clone()).unwrap(), day);
        for part in ["cities", "troops"] {
            let part = json[part][0].as_object_mut().unwrap();
            assert_eq!(part.remove("under_siege"), Some(true.into()));
        }
        let old: Day = serde_json::from_value(json).unwrap();
        assert!(!old.cities[0].cut_off && !old.troops[0].cut_off);
    }
}
