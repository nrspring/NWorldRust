//! What happens when a day ends and the next one begins. In this order:
//!
//! 1. Everything is a day older, and some of it is worn out now (`wear.rs`).
//! 2. Troops are trained and ships are done (`production.rs`).
//! 3. The cities pay taxes, and the buildings in the regions deliver what they take from the land,
//!    as long as there is a way to a city (`supply.rs`). Powder mills and ironworks use that right
//!    away (`factories.rs`), and shipyards use the wood to repair ships (`mending.rs`).
//! 4. Cities and troops that can't be resupplied lose some of their people (`shortage.rs`). Those
//!    in a fort live on its supplies then (`forts.rs`).
//! 5. Troops and ships are paid. If there aren't enough coins, some of them leave. Armies that
//!    have nobody left are over (`armies.rs`).
//! 6. The other cities grow.
//! 7. Everybody has all of their moves again.
//!
//! None of that depends on chance, so the player can see before the day ends what the next one
//! brings. `forecast.rs` shows that.

use crate::{
    day::{BuildingKind, BuildingSize, Day, MOVES},
    news::{Event, News},
    production::Order,
    ships::ShipKind,
    stock::Stock,
    supply,
    troops::{Troop, TroopKind},
};

/// How many coins everybody who lives in a city pays each day.
const TAX: u64 = 1;

/// A city grows by up to this share of its people in a day. That gets less the more people there
/// are, until there is hardly any growth from this many on.
const GROWTH: f64 = 0.02;
const LARGE: f64 = 50_000.0;

/// How much there still is then.
const SLOWEST: f64 = 0.0002;

/// What a building delivers in a day.
pub fn output(kind: BuildingKind, size: BuildingSize) -> Stock {
    // There is more wood and stone than anything else, and more of it is needed.
    let amount = |amounts: [u64; 3]| match size {
        BuildingSize::Small => amounts[0],
        BuildingSize::Medium => amounts[1],
        BuildingSize::Large => amounts[2],
    };
    let (common, rare) = (amount([100, 300, 1_000]), amount([50, 100, 200]));
    let mut stock = Stock::NOTHING;
    match kind {
        BuildingKind::Sawmill => stock.wood = common,
        BuildingKind::Quarry => stock.stone = common,
        BuildingKind::IronMine => stock.iron = rare,
        BuildingKind::SulphurMine => stock.sulphur = rare,
        BuildingKind::OilWell => stock.oil = rare,
        // These make something out of what the others deliver.
        BuildingKind::PowderMill | BuildingKind::Ironworks => {}
        BuildingKind::Barracks
        | BuildingKind::ArtilleryRange
        | BuildingKind::Stable
        | BuildingKind::Shipyard
        | BuildingKind::Fort => {}
    }
    stock
}

impl TroopKind {
    /// How many coins each member gets in a day.
    pub fn pay(self) -> u64 {
        match self {
            Self::Militia => 1,
            Self::Troops | Self::LightArtillery | Self::Artillery => 3,
            Self::HeavyArtillery => 4,
            // Their horses eat too.
            Self::LightCavalry => 5,
            Self::HeavyCavalry => 7,
        }
    }
}

impl Troop {
    /// How many coins all of its members get in a day.
    pub fn pay(&self) -> u64 {
        self.kind.pay() * u64::from(self.members)
    }
}

impl ShipKind {
    /// How many coins its crew gets in a day.
    pub fn pay(self) -> u64 {
        match self {
            Self::Frigate => 50,
            Self::MediumWarship => 125,
            Self::LargeWarship => 250,
            Self::SmallTransport => 25,
            Self::MediumTransport => 75,
            Self::LargeTransport => 150,
        }
    }
}

/// How many people live in a city on the next day.
fn grown(population: u32) -> u32 {
    let people = f64::from(population);
    let share = (GROWTH * (1.0 - people / LARGE)).max(SLOWEST);
    let new = (people * share).round().max(1.0);
    population.saturating_add(new as u32)
}

fn is_routine(event: &Event) -> bool {
    matches!(
        event,
        Event::DayBegan
            | Event::IncomeCame { .. }
            | Event::FactoriesWorked { .. }
            | Event::UnitsPaid { .. }
            | Event::PopulationGrew { .. }
    )
}

impl Day {
    /// How the day after this one begins. The newsreel begins anew, and says what has happened
    /// overnight.
    pub fn next(&self) -> Self {
        let mut next = self.clone();
        next.date = self.date.next();
        next.newsreel = vec![News::new(None, Event::DayBegan)];
        next.battles.clear();
        next.wear_down();
        next.finish_work();
        next.collect_income();
        next.run_factories();
        next.mend_ships();
        next.suffer_shortages(self);
        next.use_supplies();
        next.pay_units();
        next.end_armies();
        next.grow_cities();
        next.rest();
        supply::report(self, &mut next);
        // What happens every day comes first, so that everything else is at the top of the
        // newsreel.
        next.newsreel.sort_by_key(|it| !is_routine(&it.event));
        next
    }

    /// Every country gets its taxes, and what its buildings deliver.
    fn collect_income(&mut self) {
        let offline = supply::cut_off(self);
        for index in 0..self.countries.len() {
            let id = self.countries[index].id;
            let mut income = Stock {
                coin: TAX * self.population_of(id),
                ..Stock::NOTHING
            };
            for building in self.buildings.iter().filter(|it| !offline.contains(&it.id)) {
                let owner = self.owner_of(building.region);
                if owner.is_some_and(|it| it.id == id) {
                    income = income.plus(&output(building.kind, building.size));
                }
            }
            if income != Stock::NOTHING {
                let stock = &mut self.countries[index].stock;
                *stock = stock.plus(&income);
                let news = News::new(Some(id), Event::IncomeCame { stock: income });
                self.newsreel.push(news.about(id));
            }
        }
    }

    /// Every country pays its troops, those that it has had the longest first, and then its ships.
    /// Whoever doesn't get anything leaves. They don't go back to their city.
    fn pay_units(&mut self) {
        let rules = self.rules;
        for country in &mut self.countries {
            let id = country.id;
            let before = country.stock.coin;
            let coins = &mut country.stock.coin;
            let mut unpaid = Vec::new();
            for troop in self.troops.iter_mut().filter(|it| it.country == id) {
                let each = rules.pay(troop.kind.pay());
                let members = u64::from(troop.members);
                let members = coins
                    .checked_div(each)
                    .map_or(members, |it| it.min(members));
                *coins -= members * each;
                let members = members as u32;
                if members < troop.members {
                    let event = Event::TroopUnpaid {
                        name: troop.name.clone(),
                        gone: troop.members - members,
                        members,
                    };
                    unpaid.push(News::new(Some(id), event).about(troop.id));
                    troop.members = members;
                }
            }
            self.ships.retain(|ship| {
                let pay = rules.pay(ship.kind.pay());
                if ship.country != id {
                    return true;
                }
                if *coins >= pay {
                    *coins -= pay;
                    return true;
                }
                let name = ship.name.clone();
                let news = News::new(Some(id), Event::ShipUnpaid { name });
                unpaid.push(news.about(ship.id));
                false
            });
            let paid = before - *coins;
            if paid > 0 {
                let news = News::new(Some(id), Event::UnitsPaid { coins: paid });
                self.newsreel.push(news.about(id));
            }
            self.newsreel.extend(unpaid);
        }
        self.troops.retain(|it| it.members > 0);
        for building in &mut self.buildings {
            building.work = building.work.filter(|work| match work.order {
                Order::Training { troop, .. } => self.troops.iter().any(|it| it.id == troop),
                Order::Ship { .. } => true,
            });
        }
    }

    fn grow_cities(&mut self) {
        for country in &self.countries {
            let mut people = 0;
            let cities = self.cities.iter_mut().filter(|it| !it.cut_off);
            for city in cities.filter(|it| it.country == country.id) {
                let before = city.population;
                city.population = grown(before);
                people += city.population - before;
            }
            if people > 0 {
                let news = News::new(Some(country.id), Event::PopulationGrew { people });
                self.newsreel.push(news.about(country.id));
            }
        }
    }

    fn rest(&mut self) {
        for person in &mut self.people {
            person.moves = MOVES;
        }
        for troop in &mut self.troops {
            troop.moves = troop.kind.moves();
        }
        for ship in &mut self.ships {
            ship.moves = MOVES;
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::Vec2;
    use world_view_bevy::roads::RoadKind;

    use super::*;
    use crate::{
        colors::CountryColor,
        day::{
            Road, RoadEnd,
            tests::{GROUND, founded},
        },
        ids::{ShipId, TroopId},
        ships::Ship,
        units::Unit,
    };

    const SPOT: Vec2 = Vec2::new(40.0, 30.0);

    fn headlines(day: &Day) -> Vec<String> {
        day.newsreel.iter().map(|it| it.headline(day)).collect()
    }

    /// Adds a troop of the player's country.
    fn add_troop(day: &mut Day, name: &str, kind: TroopKind, members: u32) -> TroopId {
        let id = TroopId::new();
        day.troops.push(Troop {
            id,
            name: name.into(),
            kind,
            members,
            country: day.player.unwrap(),
            city: Some(day.cities[0].id),
            raised: day.date,
            place: SPOT.into(),
            moves: 0.0,
            cut_off: false,
            fort: None,
            army: None,
            ship: None,
            rounds: None,
            cannons: None,
        });
        id
    }

    fn add_ship(day: &mut Day, name: &str, kind: ShipKind) {
        day.ships.push(Ship {
            id: ShipId::new(),
            name: name.into(),
            kind,
            country: day.player.unwrap(),
            place: SPOT.into(),
            heading: 0.0,
            moves: 0.0,
            army: None,
            cannons: Default::default(),
            rounds: 0,
            cut_off: false,
            damage: 0,
            is_mended: false,
        });
    }

    fn coins(day: &mut Day) -> &mut u64 {
        &mut day.countries[0].stock.coin
    }

    #[test]
    fn cities_and_buildings_bring_something_in() {
        let mut day = founded();
        let region = GROUND.region.unwrap();
        day.build(BuildingKind::Sawmill, SPOT, 0.0, region).unwrap();
        day.build(BuildingKind::Barracks, SPOT, 0.0, region)
            .unwrap();
        // This one is too far away for now.
        day.claim_region(5).unwrap();
        let mine = day.build(BuildingKind::IronMine, SPOT, 0.0, 5).unwrap();
        day.upgrade(mine).unwrap();
        // Everything there belongs to somebody else.
        day.found_country("Brell", CountryColor::numbered(3))
            .unwrap();
        day.claim_region(9).unwrap();
        day.build(BuildingKind::OilWell, SPOT, 0.0, 9).unwrap();

        let before = day.countries[0].stock;
        let next = day.next();
        let income = Stock {
            coin: 10_000,
            wood: 100,
            ..Stock::NOTHING
        };
        assert_eq!(next.countries[0].stock, before.plus(&income));
        assert_eq!(next.countries[1], day.countries[1]);
        assert_eq!(
            headlines(&next),
            [
                "Day 2 begins",
                "Aldoria takes in 10,000 coins, 100 wood",
                "The population of Aldoria grows by 160"
            ]
        );
        // The people who are new pay as well.
        let then = next.next();
        assert_eq!(then.countries[0].stock.coin, before.coin + 20_160);

        for (region, ends) in [
            (region, [RoadEnd::Middle, RoadEnd::Border(5)]),
            (5, [RoadEnd::Border(region), RoadEnd::Middle]),
        ] {
            let owner = day.countries[0].id;
            day.choose_country(owner).unwrap();
            let path = Road::new(RoadKind::Path, region, ends);
            day.build_road(path, None).unwrap();
        }
        assert_eq!(day.next().countries[0].stock.iron, before.iron + 100);
        // On the day when a path is worn out, nothing gets through anymore.
        for road in &mut day.roads {
            road.worn = 98;
        }
        let last = day.next();
        assert_eq!(last.countries[0].stock.iron, before.iron + 100);
        let out = last.next();
        assert_eq!(out.countries[0].stock.iron, before.iron + 100);
        let news = headlines(&out);
        assert!(news.contains(&"A path is worn out".into()), "{news:?}");
        assert!(news.contains(&"The iron mine goes offline".into()));
        let mut out = out;
        out.repair_everything().unwrap();
        assert_eq!(out.next().countries[0].stock.iron, before.iron + 200);
    }

    #[test]
    fn larger_buildings_deliver_more() {
        let delivers = |kind: BuildingKind| !kind.is_military() && !kind.is_factory();
        for kind in BuildingKind::ALL {
            let amounts = kind.sizes().iter().map(|size| {
                let stock = output(kind, *size);
                stock.amounts().iter().map(|it| it.1).sum::<u64>()
            });
            let amounts: Vec<_> = amounts.collect();
            assert!(!delivers(kind) || amounts.is_sorted_by(|a, b| a < b));
            assert_eq!(amounts[0] == 0, !delivers(kind));
        }
        let large = output(BuildingKind::Quarry, BuildingSize::Large);
        assert_eq!(large.in_words(), "1,000 stone");
    }

    #[test]
    fn units_get_their_pay() {
        let mut day = founded();
        add_troop(&mut day, "One", TroopKind::Militia, 100);
        add_troop(&mut day, "Two", TroopKind::LightCavalry, 40);
        add_ship(&mut day, "Swan", ShipKind::Frigate);
        let next = day.next();
        assert_eq!(*coins(&mut next.clone()), 110_000 - 350);
        assert_eq!(next.troops[1].moves, 300.0);
        let news = headlines(&next);
        let expected = "Aldoria pays 350 coins for its troops and ships";
        assert!(news.contains(&expected.into()), "{news:?}");
        assert_eq!(next.troops.len() + next.ships.len(), 3);
    }

    #[test]
    fn who_gets_no_pay_leaves() {
        let mut day = founded();
        day.cities[0].population = 1_000;
        *coins(&mut day) = 0;
        let first = add_troop(&mut day, "One", TroopKind::Militia, 700);
        let second = add_troop(&mut day, "Two", TroopKind::Troops, 200);
        let third = add_troop(&mut day, "Three", TroopKind::LightCavalry, 10);
        add_ship(&mut day, "Swan", ShipKind::Frigate);
        let region = GROUND.region.unwrap();
        let barracks = day.build(BuildingKind::Barracks, SPOT, 0.0, region);
        let barracks = barracks.unwrap();

        // 700 are for the first ones, and 300 are enough for 100 troops.
        let next = day.next();
        assert_eq!(*coins(&mut next.clone()), 0);
        assert_eq!(next.troop(first).unwrap().members, 700);
        assert_eq!(next.troop(second).unwrap().members, 100);
        assert!(next.troop(third).is_none() && next.ships.is_empty());
        let news = headlines(&next);
        let expected = [
            "The population of Aldoria grows by 20",
            "Two loses 100 of its members, because there is no pay",
            "Three leaves Aldoria, because there is no pay",
            "Aldoria loses Swan, because there is no pay for its crew",
        ];
        assert_eq!(news[3..], expected);

        // A building doesn't go on with a militia that has left.
        day.countries[0].stock = Stock::START;
        let place = SPOT + 1.0;
        day.train(first, barracks, None, Some(region), place)
            .unwrap();
        assert!(day.next().building(barracks).unwrap().work.is_some());
        day.cities[0].population = 1;
        *coins(&mut day) = 0;
        let next = day.next();
        assert_eq!(next.troop(first).unwrap().members, 1);
        assert!(next.building(barracks).unwrap().work.is_some());
        let next = {
            let mut next = next;
            next.cities.clear();
            next.next()
        };
        assert!(next.troops.is_empty());
        assert_eq!(next.building(barracks).unwrap().work, None);
        assert!(next.unit(Unit::Troop(first)).is_none());
    }

    #[test]
    fn cities_grow_fast_until_they_are_large() {
        assert_eq!(grown(10_000), 10_160);
        assert_eq!(grown(25_000), 25_250);
        assert_eq!(grown(45_000), 45_090);
        assert_eq!(grown(50_000), 50_010);
        assert_eq!(grown(80_000), 80_016);
        // A small one grows by at least somebody.
        assert_eq!(grown(1), 2);
        assert_eq!(grown(u32::MAX), u32::MAX);

        let mut people = 10_000;
        let days = (1..).find(|_| {
            people = grown(people);
            people >= 45_000
        });
        // That is a bit less than a year.
        assert_eq!(days, Some(179));
        for _ in 0..200 {
            people = grown(people);
        }
        assert!((49_000..51_000).contains(&people), "{people}");
    }
}
