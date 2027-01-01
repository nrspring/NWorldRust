//! The rules for making military units.
//!
//! A city can raise one militia each day. Its members are a tenth of the people there at most, and
//! they leave the city. A barracks, an artillery range or a stable trains them, and `troops.rs` says
//! what they become there. In an artillery range, the player chooses one of three kinds. What needs
//! the most training takes a large building. A shipyard builds ships.
//!
//! All of these buildings do one thing at a time, and that takes some days. Everything that it
//! costs is taken at the beginning. When it is done, the unit is on the map, and the building is
//! free for the next one.
//!
//! While the game is tried out, all of that is free and done at once (`rules.rs`).

use bevy::math::Vec2;
use serde::{Deserialize, Serialize};

use crate::{
    arming::Cannons,
    calendar::Date,
    day::{Building, BuildingKind, BuildingSize, Day, MOVES, Place},
    dialogs::grouped,
    ids::{BuildingId, CityId, CountryId, ShipId, SomeId, TroopId},
    news::{Event, News, counted},
    rules::Rules,
    ships::{Ship, ShipKind},
    stock::Stock,
    troops::{Troop, TroopKind},
    units::Unit,
};

/// One out of this many people in a city can be in a militia at most, and how large that can get.
const SHARE: u32 = 10;
const LARGEST: u32 = 1_000;

/// What a building is busy with.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Work {
    pub order: Order,
    /// The day when it began, and the one when it is done.
    pub began: Date,
    pub ready: Date,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Order {
    /// This troop is trained. What becomes of it depends on the building, and on what it was.
    Training {
        troop: TroopId,
        /// What they are going to be. Older files don't have that.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<TroopKind>,
    },
    Ship {
        kind: ShipKind,
        /// Who has paid for it, and gets it.
        country: CountryId,
        /// Where it will be, and where its bow points then.
        place: Place,
        heading: f32,
    },
}

impl Work {
    /// How much of it is done, from 0 to 1.
    pub fn share(&self, today: Date) -> f32 {
        let all = self.began.days_until(self.ready).max(1);
        let left = today.days_until(self.ready);
        1.0 - left as f32 / all as f32
    }

    /// How long it still takes, for example "3 days".
    pub fn time_left(&self, today: Date) -> String {
        counted(today.days_until(self.ready) as usize, "day")
    }
}

/// What it takes to train a troop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Training {
    /// What they are going to be.
    pub kind: TroopKind,
    pub cost: Stock,
    /// Without any, they are trained at once.
    pub days: u32,
}

impl Training {
    fn new(rules: Rules, kind: TroopKind, members: u32, size: BuildingSize) -> Self {
        let days = members.div_ceil(kind.trained_per_day(size)).max(1);
        Self {
            kind,
            cost: rules.cost(kind.cost_of(members)),
            days: rules.days(days),
        }
    }
}

/// What a unit is called that nobody has given a name. No two of them are called the same.
pub fn name_for(what: &str, id: impl Into<SomeId>) -> String {
    format!("{what} {}", id.into().short())
}

impl Day {
    pub fn troop(&self, id: TroopId) -> Option<&Troop> {
        self.troops.iter().find(|it| it.id == id)
    }

    /// The building where a troop is trained at the moment. It isn't on the map then.
    pub fn training_of(&self, troop: TroopId) -> Option<&Building> {
        let mut buildings = self.buildings.iter();
        buildings.find(|it| match it.work.map(|it| it.order) {
            Some(Order::Training { troop: other, .. }) => other == troop,
            _ => false,
        })
    }

    /// What comes out of a building when its work is done, for example "Artillery".
    pub fn product_of(&self, building: &Building) -> Option<&'static str> {
        match building.work?.order {
            Order::Training { troop, kind } => {
                let kind = kind.or_else(|| self.troop(troop)?.kind.after(building.kind));
                Some(kind?.name())
            }
            Order::Ship { kind, .. } => Some(kind.name()),
        }
    }

    fn pay(&mut self, country: CountryId, cost: &Stock) -> Result<(), String> {
        let country = self.countries.iter_mut().find(|it| it.id == country);
        let country = country.ok_or("There is no such country.")?;
        country.stock.pay(cost, &country.name)
    }

    /// How many members the next militia of a city can have, or why there can't be any.
    pub fn check_raising(&self, id: CityId) -> Result<u32, String> {
        let city = self.city(id).ok_or("There is no such city.")?;
        let name = &city.name;
        let country = self.country_by(city.country);
        let country = country.ok_or("This city belongs to nobody.")?;
        if Some(country.id) != self.player {
            return Err(format!("Only {} can raise a militia here.", country.name));
        }
        let is_from_today = |it: &Troop| it.city == Some(id) && it.raised == self.date;
        if self.troops.iter().any(is_from_today) {
            return Err(format!(
                "{name} has raised a militia today. It can raise another one tomorrow."
            ));
        }
        let most = (city.population / SHARE).min(LARGEST);
        if most == 0 {
            return Err(format!("Too few people live in {name}."));
        }
        let each = self.rules.cost(TroopKind::Militia.cost());
        let paid = country.stock.coin.checked_div(each.coin);
        let paid = paid.unwrap_or(u64::MAX);
        if paid == 0 {
            let (name, each) = (&country.name, each.in_words());
            return Err(format!(
                "{name} can't pay for a militia. Each member costs {each}."
            ));
        }
        Ok(most.min(paid.try_into().unwrap_or(u32::MAX)))
    }

    /// Raises a militia in a city of the player's country. It stands at a place in the region of
    /// the city.
    pub fn raise_militia(
        &mut self,
        id: CityId,
        members: u32,
        place: Vec2,
    ) -> Result<TroopId, String> {
        let most = self.check_raising(id)?;
        if members == 0 || members > most {
            let most = grouped(most.into());
            return Err(format!(
                "A militia from here can have up to {most} members today."
            ));
        }
        let city = self.city(id).ok_or("There is no such city.")?;
        let (name, country, region) = (city.name.clone(), city.country, city.region);
        let kind = TroopKind::Militia;
        let cost = self.rules.cost(kind.cost().times(members));
        self.pay(country, &cost)?;
        for city in self.cities.iter_mut().filter(|it| it.id == id) {
            city.population -= members;
        }
        let id_of_troop = TroopId::new();
        self.troops.push(Troop {
            id: id_of_troop,
            name: name_for(&name, id_of_troop),
            kind,
            members,
            country,
            city: Some(id),
            raised: self.date,
            place: place.into(),
            moves: kind.moves(),
            cut_off: false,
            fort: None,
            army: None,
            ship: None,
            // They have muskets, but nothing to shoot with.
            rounds: Some(0),
            cannons: None,
        });
        let event = Event::MilitiaRaised {
            city: name,
            members,
        };
        let news = News::new(Some(country), event);
        self.newsreel
            .push(news.about(id_of_troop).in_region(region));
        Ok(id_of_troop)
    }

    /// Says why the player can't have anything done in a building, if that is so.
    pub fn check_free(&self, building: &Building) -> Result<(), String> {
        self.check_owner(building)?;
        self.check_peace(building.id)?;
        let noun = building.kind.noun();
        if self.owner_of_building(building).is_none() {
            return Err(format!("This {noun} belongs to nobody."));
        }
        if building.wear().is_out() {
            return Err(format!("This {noun} is worn out, and has to be repaired."));
        }
        match building.work {
            Some(work) => {
                let left = work.time_left(self.date);
                Err(format!("This {noun} is busy. That takes {left} more."))
            }
            None => Ok(()),
        }
    }

    /// What it takes to train a troop in a building, or why that isn't possible. `wanted` is what the
    /// player has chosen for them, if there was a choice. `region` is where the troop is.
    pub fn check_training(
        &self,
        id: TroopId,
        building: BuildingId,
        wanted: Option<TroopKind>,
        region: Option<u16>,
    ) -> Result<Training, String> {
        let building = self
            .building(building)
            .ok_or("There is no such building.")?;
        let noun = building.kind.noun();
        if TroopKind::trained_in(building.kind).next().is_none() {
            return Err(format!("Nobody can be trained in this {noun}."));
        }
        let troop = self.troop(id).ok_or("There is no such troop.")?;
        let name = &troop.name;
        if let Some(info) = self.unit(Unit::Troop(id)) {
            self.check_leads(&info)?;
        }
        if self.training_of(id).is_some() {
            return Err(format!("{name} is trained somewhere already."));
        }
        if troop.army.is_some() {
            return Err(format!("{name} has to leave its army first."));
        }
        if !troop.kind.can_be_trained() {
            return Err(format!("{} can't be trained again.", troop.kind.name()));
        }
        let mut choices = troop.kind.choices(building.kind);
        let kind = choices.find(|it| wanted.is_none_or(|wanted| wanted == *it));
        let kind = kind.ok_or_else(|| {
            let who = troop.kind.name();
            format!("{who} can't be trained in this {noun}.")
        })?;
        if kind.school().is_some_and(|it| it.size > building.size) {
            return Err(format!("Only a large {noun} can train {}.", kind.noun()));
        }
        self.check_free(building)?;
        if region != Some(building.region) {
            return Err(format!("{name} has to be in the region of this {noun}."));
        }
        let training = Training::new(self.rules, kind, troop.members, building.size);
        let country = self.country_by(troop.country);
        let country = country.ok_or("They belong to nobody.")?;
        let mut stock = country.stock;
        stock.pay(&training.cost, &country.name)?;
        Ok(training)
    }

    /// Begins to train a troop. It goes into the building, and comes out of it at `place`. If that
    /// doesn't take any time, it is there already.
    pub fn train(
        &mut self,
        id: TroopId,
        building: BuildingId,
        wanted: Option<TroopKind>,
        region: Option<u16>,
        place: Vec2,
    ) -> Result<(), String> {
        let Training { kind, cost, days } = self.check_training(id, building, wanted, region)?;
        let country = self.troop(id).ok_or("There is no such troop.")?.country;
        self.pay(country, &cost)?;
        let work = Work {
            order: Order::Training {
                troop: id,
                kind: Some(kind),
            },
            began: self.date,
            ready: self.date.later(days),
        };
        for building in self.buildings.iter_mut().filter(|it| it.id == building) {
            building.work = Some(work);
        }
        for troop in self.troops.iter_mut().filter(|it| it.id == id) {
            troop.place = place.into();
            if days == 0 {
                continue;
            }
            let event = Event::TrainingBegan {
                name: troop.name.clone(),
                members: troop.members,
                kind,
                days,
            };
            let news = News::new(Some(country), event);
            self.newsreel.push(news.about(id).in_region(region));
        }
        if days == 0 {
            self.finish_work();
        }
        Ok(())
    }

    /// How many days it takes to build a ship in a shipyard, or why that isn't possible.
    pub fn check_ship(&self, yard: BuildingId, kind: ShipKind) -> Result<u32, String> {
        let yard = self.building(yard).ok_or("There is no such shipyard.")?;
        if yard.kind != BuildingKind::Shipyard {
            return Err("Only shipyards can build ships.".into());
        }
        self.check_free(yard)?;
        let days = kind.days(yard.size);
        let days = days.ok_or("Only a large shipyard can build this.")?;
        let country = self.country().ok_or("There is no such country.")?;
        let mut stock = country.stock;
        stock.pay(&self.rules.cost(kind.cost()), &country.name)?;
        Ok(self.rules.days(days))
    }

    /// Begins to build a ship for the player's country. It is going to be at `place`, or is there
    /// already if that doesn't take any time.
    pub fn order_ship(
        &mut self,
        yard: BuildingId,
        kind: ShipKind,
        place: Vec2,
        heading: f32,
    ) -> Result<(), String> {
        let days = self.check_ship(yard, kind)?;
        let country = self.player.ok_or("There is no such country.")?;
        self.pay(country, &self.rules.cost(kind.cost()))?;
        let work = Work {
            order: Order::Ship {
                kind,
                country,
                place: place.into(),
                heading,
            },
            began: self.date,
            ready: self.date.later(days),
        };
        for building in self.buildings.iter_mut().filter(|it| it.id == yard) {
            building.work = Some(work);
            if days == 0 {
                continue;
            }
            let news = News::new(Some(country), Event::ShipBegan { kind, days });
            let news = news.about(yard).in_region(Some(building.region));
            self.newsreel.push(news);
        }
        if days == 0 {
            self.finish_work();
        }
        Ok(())
    }

    /// Puts everything on the map that is done by today. While the game is tried out, that is all
    /// of it, also what has begun before that.
    pub fn finish_work(&mut self) {
        let (today, is_testing) = (self.date, self.rules.is_testing());
        let mut done = Vec::new();
        for building in &mut self.buildings {
            let work = &mut building.work;
            let work = work.take_if(|it| is_testing || it.ready <= today);
            done.extend(work.map(|it| (it.order, building.kind, building.region)));
        }
        for (order, building, region) in done {
            let (news, id) = match order {
                Order::Training { troop, kind } => {
                    let troop = self.troops.iter_mut().find(|it| it.id == troop);
                    let Some((troop, kind)) = troop.and_then(|troop| {
                        let kind = kind.or_else(|| troop.kind.after(building))?;
                        Some((troop, kind))
                    }) else {
                        continue;
                    };
                    // Nobody can shoot cannon balls with a musket.
                    if troop.kind.is_artillery() != kind.is_artillery() {
                        troop.rounds = Some(0);
                    }
                    troop.kind = kind;
                    troop.moves = kind.moves();
                    let event = Event::TrainingEnded {
                        name: troop.name.clone(),
                        members: troop.members,
                        kind,
                    };
                    (News::new(Some(troop.country), event), troop.id.into())
                }
                Order::Ship {
                    kind,
                    country,
                    place,
                    heading,
                } => {
                    let id = ShipId::new();
                    let name = name_for(kind.name(), id);
                    let event = Event::ShipLaunched {
                        name: name.clone(),
                        kind,
                    };
                    self.ships.push(Ship {
                        id,
                        name,
                        kind,
                        country,
                        place,
                        heading,
                        moves: MOVES,
                        army: None,
                        cannons: Cannons::default(),
                        rounds: 0,
                        cut_off: false,
                        damage: 0,
                        is_mended: false,
                    });
                    (News::new(Some(country), event), SomeId::from(id))
                }
            };
            self.newsreel.push(news.about(id).in_region(Some(region)));
        }
    }

    /// Says in the newsreel what is lost because a building is gone. A troop that was trained there
    /// is on the map again, and is still what it was before.
    pub fn report_unfinished(&mut self, building: &Building) {
        let Some(work) = building.work else {
            return;
        };
        let news = match work.order {
            Order::Training { troop, .. } => self.troop(troop).map(|it| {
                let name = it.name.clone();
                let news = News::new(Some(it.country), Event::TrainingStopped { name });
                news.about(it.id)
            }),
            Order::Ship { kind, country, .. } => {
                let news = News::new(Some(country), Event::ShipLost { kind });
                Some(news.about(building.id))
            }
        };
        let news = news.map(|it| it.in_region(Some(building.region)));
        self.newsreel.extend(news);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{
        colors::CountryColor,
        day::{
            BuildingSize,
            tests::{GROUND, SPOT, founded},
        },
    };

    const CAMP: Vec2 = Vec2::new(18.5, 57.25);

    /// A day with a militia of this size in the region of the city.
    pub fn with_militia(members: u32) -> (Day, TroopId) {
        let mut day = founded();
        let id = day.raise_militia(day.cities[0].id, members, CAMP).unwrap();
        (day, id)
    }

    fn build(day: &mut Day, kind: BuildingKind) -> BuildingId {
        day.build(kind, SPOT, 0.0, GROUND.region.unwrap()).unwrap()
    }

    fn headlines(day: &Day, last: usize) -> Vec<String> {
        let news = &day.newsreel[day.newsreel.len() - last..];
        news.iter().map(|it| it.headline(day)).collect()
    }

    fn skip(day: &Day, days: usize) -> Day {
        (0..days).fold(day.clone(), |day, _| day.next())
    }

    #[test]
    fn a_city_raises_one_militia_a_day() {
        let mut day = founded();
        let city = day.cities[0].id;
        assert_eq!(day.check_raising(city), Ok(1_000));
        assert!(day.raise_militia(city, 1_001, CAMP).is_err());
        assert!(day.raise_militia(city, 0, CAMP).is_err());
        let id = day.raise_militia(city, 400, CAMP).unwrap();
        let troop = day.troop(id).unwrap();
        assert_eq!((troop.members, troop.kind), (400, TroopKind::Militia));
        assert_eq!((troop.moves, troop.city), (MOVES, Some(city)));
        let short = troop.name.strip_prefix("Port Aldor ").unwrap();
        assert_eq!(short.len(), 8);
        assert_eq!(Vec2::from(troop.place), CAMP);
        // They came from the city, and cost 10 coins each.
        assert_eq!(day.cities[0].population, 9_600);
        assert_eq!(day.country().unwrap().stock.coin, 96_000);
        assert_eq!(
            headlines(&day, 1),
            ["Aldoria raises a militia of 400 people in Port Aldor"]
        );

        let error = day.raise_militia(city, 1, CAMP).unwrap_err();
        assert!(error.contains("another one tomorrow"), "{error}");
        let mut next = day.next();
        assert_eq!(next.cities[0].population, 9_755);
        assert_eq!(next.check_raising(city), Ok(975));
        next.cities[0].population = 50_000;
        assert_eq!(next.check_raising(city), Ok(1_000));
        next.countries[0].stock.coin = 125;
        assert_eq!(next.check_raising(city), Ok(12));
        next.countries[0].stock.coin = 9;
        let error = next.check_raising(city).unwrap_err();
        assert!(error.contains("Each member costs 10 coins"), "{error}");
        next.cities[0].population = 9;
        let error = next.check_raising(city).unwrap_err();
        assert_eq!(error, "Too few people live in Port Aldor.");
        next.found_country("Borduria", CountryColor::ALL[1])
            .unwrap();
        let error = next.check_raising(city).unwrap_err();
        assert_eq!(error, "Only Aldoria can raise a militia here.");
    }

    #[test]
    fn training_takes_a_day_for_each_hundred() {
        for (members, days, more, fewer) in
            [(1, 1, 1, 1), (100, 1, 2, 1), (101, 2, 3, 1), (250, 3, 5, 2)]
        {
            let days_of = |kind, size| Training::new(Rules::Real, kind, members, size).days;
            let [medium, large] = [BuildingSize::Medium, BuildingSize::Large];
            assert_eq!(days_of(TroopKind::Artillery, medium), days);
            assert_eq!(days_of(TroopKind::HeavyArtillery, large), more);
            assert_eq!(days_of(TroopKind::Artillery, large), fewer);
        }
        let kinds = [
            (BuildingKind::Barracks, TroopKind::Troops, 5_000, 0, 250),
            (
                BuildingKind::ArtilleryRange,
                TroopKind::LightArtillery,
                5_000,
                250,
                0,
            ),
            (
                BuildingKind::Stable,
                TroopKind::LightCavalry,
                10_000,
                0,
                500,
            ),
        ];
        for (building, kind, coin, wood, iron) in kinds {
            let (mut day, id) = with_militia(250);
            let mut expected = day.country().unwrap().stock;
            let building = build(&mut day, building);
            let region = GROUND.region;
            day.train(id, building, None, region, SPOT).unwrap();
            // Everything is paid at the beginning.
            let cost = Stock {
                coin,
                wood,
                iron,
                light_cannons: if kind.is_artillery() { 25 } else { 0 },
                ..Stock::NOTHING
            };
            expected.pay(&cost, "Aldoria").unwrap();
            assert_eq!(day.country().unwrap().stock, expected);
            // They are in there until it is done, and the building is busy.
            assert_eq!(day.unit(Unit::Troop(id)).unwrap().place, None);
            assert_eq!(day.training_of(id).unwrap().id, building);
            assert_eq!(day.product_of(&day.buildings[0]), Some(kind.name()));
            let error = day.move_unit(Unit::Troop(id), CAMP, 0.0, region, 1.0);
            assert!(error.is_err());

            let almost = skip(&day, 2);
            assert_eq!(almost.troop(id).unwrap().kind, TroopKind::Militia);
            let work = almost.buildings[0].work.unwrap();
            assert_eq!(work.time_left(almost.date), "1 day");
            assert!((work.share(almost.date) - 2.0 / 3.0).abs() < 1e-3);
            let done = almost.next();
            let troop = done.troop(id).unwrap();
            assert_eq!((troop.kind, troop.members), (kind, 250));
            assert_eq!(troop.moves, kind.moves());
            assert_eq!(done.unit(Unit::Troop(id)).unwrap().place, Some(SPOT));
            // There is no pause.
            assert_eq!(done.buildings[0].work, None);
            // Nothing else is taken later, except for their pay.
            let after = Stock {
                coin: expected.coin,
                ..done.countries[0].stock
            };
            assert_eq!(after, expected);
        }
        assert_eq!(TroopKind::LightCavalry.moves(), 2.0 * MOVES);
    }

    #[test]
    fn large_stables_train_riders_once_more() {
        let region = GROUND.region;
        let (first, second) = (TroopKind::LightCavalry, TroopKind::HeavyCavalry);
        let (mut day, id) = with_militia(250);
        let stable = build(&mut day, BuildingKind::Stable);
        day.train(id, stable, None, region, SPOT).unwrap();
        let mut day = skip(&day, 3);
        assert_eq!(day.troop(id).unwrap().kind, first);
        let error = day.train(id, stable, None, region, SPOT).unwrap_err();
        assert_eq!(error, "Only a large stable can train heavy cavalry.");

        day.upgrade(stable).unwrap();
        let training = day.check_training(id, stable, None, region).unwrap();
        assert_eq!((training.kind, training.days), (second, 5));
        assert_eq!(training.cost.in_words(), "30,000 coins, 1,500 iron");
        day.train(id, stable, None, region, SPOT).unwrap();
        assert_eq!(day.product_of(&day.buildings[0]), Some(second.name()));
        let almost = skip(&day, 4);
        assert_eq!(almost.troop(id).unwrap().kind, first);
        let mut done = almost.next();
        let troop = done.troop(id).unwrap();
        assert_eq!((troop.kind, troop.members), (second, 250));
        assert_eq!(done.buildings[0].work, None);
        // There is nothing more to learn, but others can still begin there.
        let error = done.train(id, stable, None, region, SPOT).unwrap_err();
        assert_eq!(error, "Heavy cavalry can't be trained again.");
        let city = done.cities[0].id;
        let next = done.raise_militia(city, 10, CAMP).unwrap();
        let training = done.check_training(next, stable, None, region).unwrap();
        assert_eq!(training.kind, first);
    }

    #[test]
    fn an_artillery_range_has_three_kinds_of_cannons() {
        let region = GROUND.region;
        let (mut day, id) = with_militia(250);
        day.troops[0].rounds = Some(10);
        let range = build(&mut day, BuildingKind::ArtilleryRange);
        let check = |day: &Day, kind| day.check_training(id, range, Some(kind), region);
        let error = check(&day, TroopKind::HeavyArtillery).unwrap_err();
        assert_eq!(
            error,
            "Only a large artillery range can train heavy artillery."
        );
        assert!(check(&day, TroopKind::Troops).is_err());
        day.upgrade(range).unwrap();
        for (kind, days, cost) in [
            (
                TroopKind::LightArtillery,
                2,
                "5,000 coins, 250 wood, 25 light cannons",
            ),
            (
                TroopKind::Artillery,
                2,
                "7,500 coins, 250 wood, 25 medium cannons",
            ),
            (
                TroopKind::HeavyArtillery,
                5,
                "15,000 coins, 500 wood, 25 heavy cannons",
            ),
        ] {
            let training = check(&day, kind).unwrap();
            assert_eq!((training.kind, training.days), (kind, days));
            assert_eq!(training.cost.in_words(), cost);
            let mut day = day.clone();
            day.train(id, range, Some(kind), region, SPOT).unwrap();
            assert_eq!(day.product_of(&day.buildings[0]), Some(kind.name()));
            let done = skip(&day, days as usize);
            let troop = done.troop(id).unwrap();
            // Their bullets are no good for that.
            assert_eq!((troop.kind, troop.rounds_left()), (kind, 0));
        }
        let mut poor = day.clone();
        poor.countries[0].stock.cannons = 24;
        let error = check(&poor, TroopKind::Artillery).unwrap_err();
        assert!(error.contains("enough medium cannons"), "{error}");
    }

    #[test]
    fn says_why_somebody_cannot_be_trained() {
        let (mut day, id) = with_militia(300);
        let region = GROUND.region;
        let barracks = build(&mut day, BuildingKind::Barracks);
        let sawmill = build(&mut day, BuildingKind::Sawmill);
        let why = |day: &Day, id, building, region| {
            let training = day.check_training(id, building, None, region);
            training.unwrap_err()
        };
        assert_eq!(
            why(&day, id, sawmill, region),
            "Nobody can be trained in this sawmill."
        );
        for elsewhere in [None, Some(5)] {
            assert!(why(&day, id, barracks, elsewhere).contains("in the region of this barracks"));
        }
        let mut poor = day.clone();
        poor.countries[0].stock.iron = 299;
        let error = poor.train(id, barracks, None, region, SPOT).unwrap_err();
        assert!(error.contains("enough iron"), "{error}");
        let mut other = day.clone();
        other
            .found_country("Borduria", CountryColor::ALL[1])
            .unwrap();
        assert!(why(&other, id, barracks, region).contains("Only Aldoria can send"));
        // Their own militia can't use it either.
        let borduria = other.player.unwrap();
        other.assign_unit(Unit::Troop(id), borduria).unwrap();
        assert_eq!(
            why(&other, id, barracks, region),
            "This region belongs to Aldoria."
        );

        day.train(id, barracks, None, region, SPOT).unwrap();
        assert!(why(&day, id, barracks, region).contains("is trained somewhere already"));
        let mut next = day.next();
        let second = next.raise_militia(next.cities[0].id, 5, CAMP).unwrap();
        assert_eq!(
            why(&next, second, barracks, region),
            "This barracks is busy. That takes 2 days more."
        );
        let mut done = skip(&next, 2);
        assert_eq!(
            why(&done, id, barracks, region),
            "Troops can't be trained again."
        );
        assert!(done.check_training(second, barracks, None, region).is_ok());
        let range = build(&mut done, BuildingKind::ArtilleryRange);
        assert_eq!(
            why(&done, id, range, region),
            "Troops can't be trained again."
        );
    }

    #[test]
    fn ships_are_on_the_water_when_they_are_done() {
        let mut day = founded();
        let yard = build(&mut day, BuildingKind::Shipyard);
        let error = day.check_ship(yard, ShipKind::LargeWarship).unwrap_err();
        assert_eq!(error, "Only a large shipyard can build this.");
        assert_eq!(day.check_ship(yard, ShipKind::Frigate), Ok(5));
        day.upgrade(yard).unwrap();
        assert_eq!(day.buildings[0].size, BuildingSize::Large);
        assert_eq!(day.check_ship(yard, ShipKind::Frigate), Ok(3));
        let berth = Vec2::new(30.0, 60.0);
        day.order_ship(yard, ShipKind::LargeWarship, berth, 1.5)
            .unwrap();
        let stock = day.country().unwrap().stock;
        assert_eq!((stock.coin, stock.wood), (90_000, 98_500));
        assert_eq!((stock.iron, stock.sulphur), (99_400, 99_800));
        let error = day.check_ship(yard, ShipKind::Frigate).unwrap_err();
        assert!(error.contains("busy. That takes 10 days more"), "{error}");
        // It doesn't matter who the player leads by then.
        day.found_country("Borduria", CountryColor::ALL[1]).unwrap();

        assert!(skip(&day, 9).ships.is_empty());
        let done = skip(&day, 10);
        let ship = &done.ships[0];
        assert_eq!((ship.kind, ship.moves), (ShipKind::LargeWarship, MOVES));
        assert_eq!(ship.country, done.countries[0].id);
        assert_eq!((Vec2::from(ship.place), ship.heading), (berth, 1.5));
        assert!(ship.name.starts_with("Large warship "));
        assert_eq!(done.buildings[0].work, None);
        let expected = ["Aldoria launches a large warship"];
        assert_eq!(headlines(&done, 1), expected);
        assert_eq!(done.newsreel.last().unwrap().subject, Some(ship.id.into()));
    }

    #[test]
    fn everything_is_free_and_done_at_once_while_testing() {
        let mut day = founded();
        let barracks = build(&mut day, BuildingKind::Barracks);
        let yard = build(&mut day, BuildingKind::Shipyard);
        let city = day.cities[0].id;
        let region = GROUND.region;
        // These two have begun with the real rules.
        let early = day.raise_militia(city, 500, CAMP).unwrap();
        day.train(early, barracks, None, region, SPOT).unwrap();
        day.order_ship(yard, ShipKind::Frigate, SPOT, 0.0).unwrap();
        day.rules = Rules::Testing;
        let mut day = day.next();
        assert_eq!(day.troop(early).unwrap().kind, TroopKind::Troops);
        assert_eq!(day.ships.len(), 1);
        day.countries[0].stock = Stock::NOTHING;
        day.cities[0].population = 20_000;

        assert_eq!(day.check_raising(city), Ok(1_000));
        let id = day.raise_militia(city, 1_000, CAMP).unwrap();
        assert_eq!(day.check_ship(yard, ShipKind::Frigate), Ok(0));
        let stable = build(&mut day, BuildingKind::Stable);
        day.upgrade(stable).unwrap();
        for kind in [TroopKind::LightCavalry, TroopKind::HeavyCavalry] {
            let training = day.check_training(id, stable, None, region).unwrap();
            assert_eq!((training.cost, training.days), (Stock::NOTHING, 0));
            day.train(id, stable, None, region, SPOT).unwrap();
            let troop = day.troop(id).unwrap();
            assert_eq!((troop.kind, troop.moves), (kind, kind.moves()));
            assert_eq!(day.unit(Unit::Troop(id)).unwrap().place, Some(SPOT));
        }
        for count in 2..=3 {
            day.order_ship(yard, ShipKind::SmallTransport, CAMP, 0.0)
                .unwrap();
            assert_eq!(day.ships.len(), count);
        }
        assert!(day.buildings.iter().all(|it| it.work.is_none()));
        assert_eq!(day.countries[0].stock, Stock::NOTHING);
        // Nobody says that something begins which is over already.
        let name = &day.troop(id).unwrap().name;
        let expected = [
            format!("The training of {name} is over: 1,000 heavy cavalry are ready"),
            "Aldoria launches a small transport".to_owned(),
            "Aldoria launches a small transport".to_owned(),
        ];
        assert_eq!(headlines(&day, 3), expected);

        // Nobody wants to be paid either, and that is so on all days.
        let next = day.next();
        let income = u64::from(day.cities[0].population);
        assert_eq!(next.countries[0].stock.coin, income);
        assert_eq!(next.troop(id).unwrap().members, 1_000);
        assert_eq!(next.ships.len(), 3);
        assert_eq!(next.rules, Rules::Testing);
    }

    #[test]
    fn what_a_building_was_busy_with_is_lost_with_it() {
        let (mut day, id) = with_militia(300);
        let barracks = build(&mut day, BuildingKind::Barracks);
        let yard = build(&mut day, BuildingKind::Shipyard);
        day.train(id, barracks, None, GROUND.region, SPOT).unwrap();
        day.order_ship(yard, ShipKind::Frigate, SPOT, 0.0).unwrap();
        let stock = day.country().unwrap().stock;
        day.destroy_building(barracks).unwrap();
        day.destroy_building(yard).unwrap();
        let name = &day.troop(id).unwrap().name;
        let expected = [
            "Aldoria destroys the medium barracks".to_owned(),
            format!("The training of {name} ends early"),
            "Aldoria destroys the medium shipyard".to_owned(),
            "An unfinished frigate is lost".to_owned(),
        ];
        assert_eq!(headlines(&day, 4), expected);
        // The militia is on the map again.
        assert_eq!(day.unit(Unit::Troop(id)).unwrap().place, Some(SPOT));
        let later = skip(&day, 6);
        assert_eq!(later.troop(id).unwrap().kind, TroopKind::Militia);
        assert!(later.ships.is_empty());
        let after = later.country().unwrap().stock;
        assert_eq!((after.wood, after.iron), (stock.wood, stock.iron));
    }

    #[test]
    fn units_can_be_sent_and_given_away_and_dismissed() {
        let (mut day, id) = with_militia(300);
        day.ships.push(Ship {
            id: ShipId::new(),
            name: "Sea Cat".into(),
            kind: ShipKind::Frigate,
            country: day.player.unwrap(),
            place: SPOT.into(),
            heading: 0.0,
            moves: 20.0,
            army: None,
            cannons: Cannons::default(),
            rounds: 0,
            cut_off: false,
            damage: 0,
            is_mended: false,
        });
        let [troop, ship] = [Unit::Troop(id), Unit::Ship(day.ships[0].id)];
        assert_eq!(day.units().count(), 3);
        day.move_unit(troop, SPOT, 2.0, Some(5), 30.04).unwrap();
        day.move_unit(ship, CAMP, 1.234, None, 12.0).unwrap();
        assert_eq!(day.unit(troop).unwrap().moves_left(), "120 of 150");
        let info = day.unit(ship).unwrap();
        assert_eq!((info.moves, info.place), (8.0, Some(CAMP)));
        assert_eq!(info.look.heading, 1.23);
        let error = day.move_unit(ship, SPOT, 0.0, None, 8.1).unwrap_err();
        assert_eq!(error, "Sea Cat can't get that far today.");
        let expected = ["Sea Cat sails, using 12 moves"];
        assert_eq!(headlines(&day, 1), expected);
        let next = day.next();
        assert!(next.units().all(|it| it.moves == MOVES));

        day.found_country("Borduria", CountryColor::ALL[1]).unwrap();
        let [aldoria, borduria] = [0, 1].map(|it| day.countries[it].id);
        let error = day.dismiss(ship).unwrap_err();
        assert_eq!(error, "Sea Cat belongs to Aldoria.");
        day.assign_unit(ship, borduria).unwrap();
        let before = day.newsreel.len();
        day.assign_unit(ship, borduria).unwrap();
        assert_eq!(day.newsreel.len(), before);
        let expected = ["Sea Cat passes from Aldoria to Borduria"];
        assert_eq!(headlines(&day, 1), expected);
        day.dismiss(ship).unwrap();
        assert!(day.ships.is_empty() && day.troops.len() == 1);
        assert_eq!(headlines(&day, 1), ["Borduria scraps Sea Cat"]);
        day.choose_country(aldoria).unwrap();
        assert!(day.dismiss(Unit::Person(day.people[0].id)).is_err());
        day.dismiss(troop).unwrap();
        assert_eq!(day.units().count(), 1);
        assert!(headlines(&day, 1)[0].ends_with("with 300 militia"));
        // Nobody goes back to the city.
        assert_eq!(day.cities[0].population, 9_700);
    }

    #[test]
    fn the_file_says_what_a_building_is_busy_with() {
        let (mut day, id) = with_militia(300);
        let barracks = build(&mut day, BuildingKind::Barracks);
        day.train(id, barracks, None, GROUND.region, SPOT).unwrap();
        let json = serde_json::to_value(&day).unwrap();
        let work = &json["buildings"][0]["work"];
        assert_eq!(work["order"]["type"], "training");
        assert_eq!(work["order"]["troop"], json["troops"][0]["id"]);
        assert_eq!(work["ready"]["day"], 4);
        assert_eq!(json["troops"][0]["kind"], "militia");
        assert_eq!(serde_json::from_value::<Day>(json).unwrap(), day);
    }
}
