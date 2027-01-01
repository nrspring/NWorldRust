//! Gunpowder, bullets and cannon balls. Whoever has muskets or cannons only carries enough for some
//! rounds, and every shot in a battle takes one of them. After that, they can only fight
//! hand-to-hand until they are resupplied.
//!
//! What they get comes from the stock of their country. It is there at once and takes none of their
//! moves, but only if there is a way from a city of the country to the region where they are
//! (`supply.rs`). It also has to come from a city that can be resupplied itself, and the
//! player can say that a unit can't be (`shortage.rs`). Nobody is resupplied in the middle of a
//! battle.
//!
//! Warships carry some for their cannons too. They get it near a shipyard, like the cannons
//! themselves (`arming.rs`).
//!
//! All of that is also so while the game is tried out, because it would make no difference
//! otherwise. `factories.rs` is for where a country has it from.

use std::cmp::Ordering;

use bevy::math::Vec2;

use crate::{
    arming::{Gun, is_in},
    day::Day,
    ids::SomeId,
    news::{Event, News, counted},
    stock::Stock,
    supply,
    troops::{Troop, TroopKind},
    units::{Means, Unit},
};

/// How many people a cannon needs.
pub const CREW: u32 = 10;

/// How many rounds a ship can carry for its cannons.
pub const SHIP_ROUNDS: u32 = 12;

impl TroopKind {
    pub fn is_artillery(self) -> bool {
        self.gun().is_some()
    }

    /// The size of their cannons, if they have any.
    pub fn gun(self) -> Option<Gun> {
        match self {
            Self::LightArtillery => Some(Gun::Light),
            Self::Artillery => Some(Gun::Medium),
            Self::HeavyArtillery => Some(Gun::Heavy),
            Self::Militia | Self::Troops | Self::LightCavalry | Self::HeavyCavalry => None,
        }
    }

    /// How many cannons so many of them have.
    pub fn cannons(self, members: u32) -> u32 {
        match self.is_artillery() {
            true => members.div_ceil(CREW),
            false => 0,
        }
    }

    /// How many rounds they can carry. Cavalry only has sabres.
    pub fn most_rounds(self) -> u32 {
        match self {
            Self::Militia | Self::Troops => 10,
            Self::LightArtillery | Self::Artillery | Self::HeavyArtillery => 6,
            Self::LightCavalry | Self::HeavyCavalry => 0,
        }
    }

    /// What a round takes for so many of them.
    pub fn round(self, members: u32) -> Stock {
        let each = u64::from(members);
        match self {
            Self::LightCavalry | Self::HeavyCavalry => Stock::NOTHING,
            Self::Militia | Self::Troops => Stock {
                gunpowder: each,
                bullets: each,
                ..Stock::NOTHING
            },
            Self::LightArtillery | Self::Artillery | Self::HeavyArtillery => {
                let shot = self.gun().map_or(Stock::NOTHING, Gun::shot);
                shot.times(self.cannons(members))
            }
        }
    }
}

impl Troop {
    /// How many cannons they have. They can't use more than they have people for.
    pub fn cannons_left(&self) -> u32 {
        let most = self.kind.cannons(self.members);
        self.cannons.map_or(most, |it| it.min(most))
    }

    /// Whether they have anything to shoot with.
    pub fn is_armed(&self) -> bool {
        match self.kind.is_artillery() {
            true => self.cannons_left() > 0,
            false => self.kind.most_rounds() > 0,
        }
    }

    /// What a round takes for all of them.
    pub fn round(&self) -> Stock {
        match self.kind.gun() {
            Some(gun) => gun.shot().times(self.cannons_left()),
            None => self.kind.round(self.members),
        }
    }

    /// How many rounds they have left.
    pub fn rounds_left(&self) -> u32 {
        let most = self.kind.most_rounds();
        self.rounds.map_or(most, |it| it.min(most))
    }
}

/// A troop or a ship that shoots, with what it has for that.
#[derive(Clone, Copy)]
struct Shooter {
    id: SomeId,
    /// How many muskets or people there are, or how many cannons a ship has.
    weight: u32,
    left: u32,
    most: u32,
    /// What a round takes.
    round: Stock,
}

impl Shooter {
    /// The share of what they can carry that they still have, from 0 to 1.
    fn share(&self) -> f32 {
        self.left as f32 / self.most.max(1) as f32
    }
}

impl Day {
    /// The troops or ships that a unit consists of, as far as they need any ammunition.
    fn shooters(&self, unit: Unit) -> impl Iterator<Item = Shooter> {
        let troops = self.troops.iter().filter(move |it| match unit {
            Unit::Troop(id) => it.id == id,
            Unit::Army(id) => it.army == Some(id),
            Unit::Person(_) | Unit::Ship(_) => false,
        });
        let troops = troops.filter(|it| it.is_armed());
        let troops = troops.map(|it| Shooter {
            id: it.id.into(),
            weight: it.members,
            left: it.rounds_left(),
            most: it.kind.most_rounds(),
            round: it.round(),
        });
        let ships = self.ships.iter().filter(move |it| is_in(it, unit));
        // What transports carry isn't used by them.
        let ships = ships.filter(|it| it.kind.is_warship() && !it.cannons.is_empty());
        let ships = ships.map(|it| Shooter {
            id: it.id.into(),
            weight: it.cannons.count(),
            left: it.rounds.min(SHIP_ROUNDS),
            most: SHIP_ROUNDS,
            round: it.cannons.round(),
        });
        troops.chain(ships)
    }

    /// How much ammunition a unit has, in percent of what it can carry. There is no answer for
    /// those who don't need any.
    pub fn ammunition_of(&self, unit: Unit) -> Option<u32> {
        let sum = |of: fn(&Shooter) -> u32| {
            let each = self.shooters(unit);
            each.map(|it| u64::from(it.weight) * u64::from(of(&it)))
                .sum::<u64>()
        };
        let most = sum(|it| it.most);
        // It only says that nothing is missing if that is so.
        let left = 100 * sum(|it| it.left);
        (most > 0).then(|| (left / most) as u32)
    }

    /// What it takes until a unit has all the ammunition that it can carry.
    pub fn refill_of(&self, unit: Unit) -> Stock {
        let each = self
            .shooters(unit)
            .map(|it| it.round.times(it.most - it.left));
        each.fold(Stock::NOTHING, |all, it| all.plus(&it))
    }

    /// Says why a unit can't be resupplied where it is, if that is so. `region_at` knows which
    /// region is where.
    pub fn check_resupply(
        &self,
        unit: Unit,
        region_at: impl Fn(Vec2) -> Option<u16>,
    ) -> Result<(), String> {
        let info = self.unit(unit).ok_or("There is no such unit.")?;
        let name = info.name;
        self.check_leads(&info)?;
        if self.shooters(unit).next().is_none() {
            return Err(format!("{name} doesn't need any ammunition."));
        }
        if self.shooters(unit).all(|it| it.left == it.most) {
            return Err(format!("{name} has all the ammunition it can carry."));
        }
        if self
            .shooters(unit)
            .any(|it| self.training_of(it.id.troop()).is_some())
        {
            return Err(format!("{name} is being trained."));
        }
        if self.is_aboard(unit) {
            return Err(format!("{name} is on a ship."));
        }
        let fort = info.fort.and_then(|it| self.building(it));
        if info.is_cut_off || fort.is_some_and(|it| it.shortage.is_some()) {
            return Err(format!("{name} can't be resupplied at the moment."));
        }
        if matches!(info.means, Means::Water(_)) {
            return self.check_powder(unit);
        }
        let region = match fort {
            Some(fort) => Some(fort.region),
            None => self.place_of(unit).and_then(region_at),
        };
        let region = region.ok_or_else(|| format!("No supplies can get to {name}."))?;
        let country = self.country_by(info.country);
        let country = country.ok_or("They belong to nobody.")?;
        supply::check_delivery(self, country, region)
            .map_err(|why| format!("No supplies can get to {name}. {why}"))
    }

    /// Where the first troop of a unit is.
    fn place_of(&self, unit: Unit) -> Option<Vec2> {
        let id = self.shooters(unit).next()?.id;
        let troop = self.troops.iter().find(|it| SomeId::from(it.id) == id);
        troop.map(|it| it.place.into())
    }

    /// Fills up the ammunition of a unit, as far as the stock of its country lasts.
    pub fn resupply(
        &mut self,
        unit: Unit,
        region_at: impl Fn(Vec2) -> Option<u16>,
    ) -> Result<(), String> {
        self.check_resupply(unit, region_at)?;
        let name = self.unit(unit).map(|it| it.name.to_owned());
        let used = self.hand_out(&[unit])?;
        let name = name.unwrap_or_default();
        let news = News::new(self.player, Event::Resupplied { name, stock: used });
        self.newsreel.push(news.about(unit));
        Ok(())
    }

    /// Does that for all units of the player's country that supplies can get to. If some of them
    /// don't get any, it says why.
    pub fn resupply_everybody(
        &mut self,
        region_at: impl Fn(Vec2) -> Option<u16>,
    ) -> Result<Option<String>, String> {
        let units = self.units().filter(|it| {
            let has_missing = self.ammunition_of(it.unit).is_some_and(|it| it < 100);
            Some(it.country) == self.player && it.army.is_none() && it.ship.is_none() && has_missing
        });
        let units: Vec<_> = units.map(|it| it.unit).collect();
        if units.is_empty() {
            return Err("Everybody has all the ammunition they can carry.".into());
        }
        let checked = units
            .into_iter()
            .map(|it| (it, self.check_resupply(it, &region_at)));
        let (open, closed): (Vec<_>, Vec<_>) = checked.partition(|it| it.1.is_ok());
        let first = closed.iter().find_map(|it| it.1.as_ref().err()).cloned();
        let trouble = match closed.len() {
            0 | 1 => first,
            count => first.map(|it| format!("{it} That is so for {} more.", count - 1)),
        };
        let open: Vec<_> = open.into_iter().map(|it| it.0).collect();
        if open.is_empty() {
            return Err(trouble.unwrap_or_default());
        }
        let used = self.hand_out(&open)?;
        let name = counted(open.len(), "unit");
        let news = News::new(self.player, Event::Resupplied { name, stock: used });
        self.newsreel.push(news);
        Ok(trouble)
    }

    /// Gives all of these units ammunition from the stock of the player's country, and says how
    /// much that is. If there isn't enough for everybody, those who have the least get the next
    /// round.
    fn hand_out(&mut self, units: &[Unit]) -> Result<Stock, String> {
        let mut needy: Vec<_> = units.iter().flat_map(|it| self.shooters(*it)).collect();
        let mut done = Vec::new();
        let country = self
            .countries
            .iter_mut()
            .find(|it| Some(it.id) == self.player);
        let country = country.ok_or("There is no such country.")?;
        let (mut used, mut trouble) = (Stock::NOTHING, None);
        loop {
            done.extend(needy.extract_if(.., |it| it.left >= it.most));
            let by_share = |a: &(usize, f32), b: &(usize, f32)| {
                let order = a.1.partial_cmp(&b.1);
                order.unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0))
            };
            let shares = needy.iter().map(|it| it.share()).enumerate();
            let Some((next, _)) = shares.min_by(by_share) else {
                break;
            };
            let shooter = &mut needy[next];
            let round = shooter.round;
            match country.stock.pay(&round, &country.name) {
                Ok(()) => {
                    shooter.left += 1;
                    used = used.plus(&round);
                }
                Err(why) => {
                    // A smaller unit may still get something.
                    trouble.get_or_insert(why);
                    done.push(needy.remove(next));
                }
            }
        }
        for Shooter { id, left, .. } in done {
            for troop in &mut self.troops {
                if SomeId::from(troop.id) == id {
                    troop.rounds = Some(left);
                }
            }
            for ship in &mut self.ships {
                if SomeId::from(ship.id) == id {
                    ship.rounds = left;
                }
            }
        }
        match trouble {
            Some(why) if used == Stock::NOTHING => Err(why),
            _ => Ok(used),
        }
    }
}

#[cfg(test)]
mod tests {
    use world_view_bevy::roads::RoadKind;

    use super::*;
    use crate::{
        armies::tests::add_troop,
        arming::tests::harbor,
        day::{
            Road, RoadEnd,
            tests::{GROUND, SPOT, founded},
        },
        ids::BuildingId,
        production::tests::with_militia,
    };

    fn home(_: Vec2) -> Option<u16> {
        GROUND.region
    }

    /// Adds the first troop, or another one.
    fn add(day: &mut Day, name: &str, kind: TroopKind, members: u32) -> Unit {
        if day.troops.is_empty() {
            *day = with_militia(1).0;
        }
        let unit = add_troop(day, name, kind, members);
        day.troops.retain(|it| it.members > 1);
        unit
    }

    fn empty(day: &mut Day, unit: Unit) {
        for troop in &mut day.troops {
            if unit == Unit::Troop(troop.id) {
                troop.rounds = Some(0);
            }
        }
    }

    #[test]
    fn every_kind_uses_what_it_shoots_with() {
        let words = |kind: TroopKind| kind.round(200).in_words();
        assert_eq!(words(TroopKind::Troops), "200 gunpowder, 200 bullets");
        assert_eq!(
            words(TroopKind::LightArtillery),
            "100 gunpowder, 20 cannon balls"
        );
        assert_eq!(
            words(TroopKind::HeavyArtillery),
            "400 gunpowder, 40 cannon balls"
        );
        for kind in TroopKind::ALL {
            let is_free = kind.round(1) == Stock::NOTHING;
            assert_eq!(is_free, kind.most_rounds() == 0);
        }
        // The last cannon doesn't have a whole crew.
        assert_eq!(TroopKind::Artillery.cannons(201), 21);
        assert_eq!(TroopKind::Militia.cannons(200), 0);
    }

    #[test]
    fn supplies_come_from_the_country_at_once() {
        let mut day = founded();
        let troops = add(&mut day, "First", TroopKind::Troops, 100);
        assert_eq!(day.ammunition_of(troops), Some(100));
        let error = day.resupply(troops, home).unwrap_err();
        assert_eq!(error, "First has all the ammunition it can carry.");
        empty(&mut day, troops);
        assert_eq!(day.ammunition_of(troops), Some(0));
        let before = day.countries[0].stock;
        let moves = day.troops[0].moves;
        day.resupply(troops, home).unwrap();
        assert_eq!(day.ammunition_of(troops), Some(100));
        assert_eq!(day.troops[0].moves, moves);
        let after = day.countries[0].stock;
        assert_eq!(after.bullets, before.bullets - 1_000);
        assert_eq!(after.gunpowder, before.gunpowder - 1_000);
        let news = day.newsreel.last().unwrap().headline(&day);
        assert_eq!(
            news,
            "Aldoria supplies First with 1,000 gunpowder, 1,000 bullets"
        );
        let riders = add(&mut day, "Riders", TroopKind::LightCavalry, 100);
        assert_eq!(day.ammunition_of(riders), None);
        assert!(day.resupply(riders, home).is_err());
    }

    #[test]
    fn supplies_need_a_way_to_the_unit() {
        let mut day = founded();
        let region = GROUND.region.unwrap();
        let troops = add(&mut day, "First", TroopKind::Troops, 100);
        empty(&mut day, troops);
        // Nobody owns that region, but it is enough if there is a road.
        let far = |_: Vec2| Some(5);
        let error = day.resupply(troops, far).unwrap_err();
        assert_eq!(
            error,
            "No supplies can get to First. No road or path leads from this region to a city of \
             Aldoria."
        );
        assert!(day.resupply(troops, |_| None).is_err());
        let road = Road::new(
            RoadKind::Path,
            region,
            [RoadEnd::Middle, RoadEnd::Border(5)],
        );
        day.build_road(road, None).unwrap();
        let mut blocked = day.clone();
        blocked.block_road(road, Some(SPOT)).unwrap();
        let error = blocked.resupply(troops, far).unwrap_err();
        assert!(error.contains("roadblock"), "{error}");
        let mut alone = day.clone();
        alone.troops[0].cut_off = true;
        let error = alone.resupply(troops, far).unwrap_err();
        assert!(error.contains("can't be resupplied"), "{error}");
        // The same goes for the city that everything comes from.
        let mut empty_city = day.clone();
        empty_city.cities[0].cut_off = true;
        let error = empty_city.resupply(troops, far).unwrap_err();
        assert!(error.contains("can't be resupplied either"), "{error}");
        day.resupply(troops, far).unwrap();
        // In a fort, it matters where that is.
        empty(&mut day, troops);
        let fort: BuildingId = day
            .build(crate::day::BuildingKind::Fort, SPOT, 0.0, region)
            .unwrap();
        day.troops[0].fort = Some(fort);
        day.resupply(troops, |_| None).unwrap();
    }

    #[test]
    fn what_there_is_goes_to_those_who_have_the_least() {
        let mut day = founded();
        let first = add(&mut day, "First", TroopKind::Troops, 100);
        let second = add(&mut day, "Second", TroopKind::Troops, 100);
        let army = day.form_army(first, "Guard", GROUND.region).unwrap();
        day.join_army(second, army, [GROUND.region; 2]).unwrap();
        (day.troops[0].rounds, day.troops[1].rounds) = (Some(4), Some(0));
        assert_eq!(day.ammunition_of(Unit::Army(army)), Some(20));
        day.countries[0].stock.bullets = 650;
        day.resupply(Unit::Army(army), home).unwrap();
        let rounds: Vec<_> = day.troops.iter().map(Troop::rounds_left).collect();
        assert_eq!(rounds, [5, 5]);
        assert_eq!(day.countries[0].stock.bullets, 50);
        let error = day.resupply(Unit::Army(army), home).unwrap_err();
        assert!(error.contains("enough bullets"), "{error}");
    }

    #[test]
    fn everybody_can_be_resupplied_together() {
        let mut day = founded();
        assert!(day.resupply_everybody(home).is_err());
        let near = add(&mut day, "Near", TroopKind::Artillery, 100);
        let far = add(&mut day, "Far", TroopKind::Militia, 100);
        for unit in [near, far] {
            empty(&mut day, unit);
        }
        day.troops[1].place = Vec2::new(1.0, 1.0).into();
        let region_at = |it: Vec2| if it.x < 2.0 { Some(5) } else { GROUND.region };
        let trouble = day.resupply_everybody(region_at).unwrap().unwrap();
        assert!(trouble.starts_with("No supplies can get to Far."));
        let ammunition = [near, far].map(|it| day.ammunition_of(it));
        assert_eq!(ammunition, [Some(100), Some(0)]);
        let news = day.newsreel.last().unwrap().headline(&day);
        assert_eq!(
            news,
            "Aldoria supplies 1 unit with 600 gunpowder, 60 cannon balls"
        );
        assert!(day.resupply_everybody(region_at).is_err());
        assert_eq!(day.resupply_everybody(home), Ok(None));
    }

    #[test]
    fn warships_get_ammunition_near_a_shipyard() {
        let (mut day, ship) = harbor();
        // Without any cannons, it doesn't need any.
        assert_eq!(day.ammunition_of(ship), None);
        day.arm(ship, Gun::Light, 20).unwrap();
        assert_eq!(day.ammunition_of(ship), Some(0));
        let before = day.country().unwrap().stock;
        day.set_ship_cut_off(ship, true).unwrap();
        let error = day.resupply(ship, |_| None).unwrap_err();
        assert_eq!(error, "Aurora can't be resupplied at the moment.");
        day.set_ship_cut_off(ship, false).unwrap();
        // The city has to have some.
        let mut poor = day.clone();
        poor.cities[0].cut_off = true;
        assert!(poor.resupply(ship, |_| None).is_err());
        poor.arm(ship, Gun::Light, 18).unwrap();
        day.resupply(ship, |_| None).unwrap();
        let after = day.country().unwrap().stock;
        assert_eq!(before.gunpowder - after.gunpowder, 12 * 20 * 5);
        assert_eq!(before.cannon_balls - after.cannon_balls, 12 * 20);
        assert_eq!(day.ammunition_of(ship), Some(100));
        // It has to be enough for all cannons.
        day.arm(ship, Gun::Medium, 10).unwrap();
        assert_eq!(day.ships.last().unwrap().rounds, 6);
        day.ships.last_mut().unwrap().place = Vec2::new(125.0, 70.0).into();
        let error = day.resupply(ship, |_| None).unwrap_err();
        assert!(error.contains("near one of your shipyards"), "{error}");
    }
}
