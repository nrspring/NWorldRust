//! What a fort has for defending itself: cannons, and a store of gunpowder, bullets and cannon
//! balls. Each size of a fort has room for so much of it.
//!
//! All of that comes from what the country has, and goes back there. It needs a way from a city to
//! the fort, and doesn't work while the fort can't be resupplied (`shortage.rs`).
//!
//! The troops inside can always take ammunition from the store, and put theirs into it. That stays
//! in the fort, so it also works when nothing gets there. What they eat is something else
//! (`forts.rs`). Artillery can leave cannons to the fort in the same way, and take others of the
//! same size, up to one for each crew. `store_part.rs` is for how the player does all of this.

use std::cmp::Ordering;

use crate::{
    arming::{Cannons, Gun},
    day::{Building, BuildingKind, BuildingSize, Day},
    dialogs::grouped,
    ids::{BuildingId, TroopId},
    news::{Event, News},
    stock::Stock,
    supply,
    units::Unit,
};

/// What can be in the store of a fort.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Good {
    Cannon(Gun),
    Gunpowder,
    Bullets,
    CannonBalls,
}

impl Good {
    pub const CANNONS: [Self; 3] = [
        Self::Cannon(Gun::Light),
        Self::Cannon(Gun::Medium),
        Self::Cannon(Gun::Heavy),
    ];
    pub const AMMUNITION: [Self; 3] = [Self::Gunpowder, Self::Bullets, Self::CannonBalls];

    pub fn name(self) -> &'static str {
        match self {
            Self::Cannon(gun) => gun.name(),
            Self::Gunpowder => "Gunpowder",
            Self::Bullets => "Bullets",
            Self::CannonBalls => "Cannon balls",
        }
    }

    /// How much of it there is.
    pub fn of(self, mut stock: Stock) -> u64 {
        *self.of_mut(&mut stock)
    }

    fn of_mut(self, stock: &mut Stock) -> &mut u64 {
        match self {
            Self::Cannon(gun) => stock.cannons_mut(gun),
            Self::Gunpowder => &mut stock.gunpowder,
            Self::Bullets => &mut stock.bullets,
            Self::CannonBalls => &mut stock.cannon_balls,
        }
    }
}

/// How much there is room for in a fort. With as many troops inside as there can be, that is enough
/// to fill up all of their ammunition once.
pub fn most(size: BuildingSize) -> Stock {
    let ([light_cannons, cannons, heavy_cannons], powder, cannon_balls) = match size {
        BuildingSize::Small => ([8, 4, 0], 2_000, 200),
        BuildingSize::Medium => ([16, 12, 4], 10_000, 1_000),
        BuildingSize::Large => ([24, 24, 12], 20_000, 2_000),
    };
    Stock {
        light_cannons,
        cannons,
        heavy_cannons,
        gunpowder: powder,
        bullets: powder,
        cannon_balls,
        ..Stock::NOTHING
    }
}

/// Whether that much ammunition fits into the store of a fort.
fn has_room(fort: &Building, store: Stock) -> bool {
    let most = most(fort.size);
    Good::AMMUNITION
        .iter()
        .all(|it| it.of(store) <= it.of(most))
}

impl Building {
    /// How often all cannons of a fort can shoot with what is in its store. There is no answer if
    /// it has no cannons.
    pub fn rounds_in_store(&self) -> Option<u64> {
        rounds_in(&self.store)
    }
}

/// The same for what is in a store.
pub fn rounds_in(store: &Stock) -> Option<u64> {
    let [light, medium, heavy] = Gun::ALL.map(|it| store.cannons_of(it) as u32);
    let round = Cannons::new(light, medium, heavy).round();
    let powder = store.gunpowder.checked_div(round.gunpowder)?;
    Some(powder.min(store.cannon_balls.checked_div(round.cannon_balls)?))
}

impl Day {
    /// Says why nothing can be brought to a fort or taken away from it, if that is so.
    pub fn check_store(&self, fort: BuildingId, good: Good) -> Result<(), String> {
        let fort = self.building(fort);
        let fort = fort.filter(|it| it.kind == BuildingKind::Fort);
        let fort = fort.ok_or("There is no such fort.")?;
        self.check_free(fort)?;
        if fort.shortage.is_some() {
            return Err("This fort can't be resupplied at the moment.".into());
        }
        let owner = self.owner_of_building(fort);
        let owner = owner.ok_or("This fort belongs to nobody.")?;
        let result = match good {
            Good::Cannon(_) => supply::check_way(self, owner, fort.region),
            _ => supply::check_delivery(self, owner, fort.region),
        };
        result.map_err(|why| format!("Nothing can get to this fort. {why}"))
    }

    /// Changes how much of something is in the store of a fort. If the country doesn't have enough,
    /// it gets what there is.
    pub fn store(&mut self, fort: BuildingId, good: Good, count: u64) -> Result<(), String> {
        self.check_store(fort, good)?;
        let Building {
            size,
            region,
            store,
            ..
        } = *self.building(fort).ok_or("There is no such fort.")?;
        let (has, room) = (good.of(store), good.of(most(size)));
        let what = good.name().to_lowercase();
        if count > room {
            return Err(match room {
                0 => format!("This fort has no room for {what}."),
                room => format!("This fort only has room for {} {what}.", grouped(room)),
            });
        }
        let player = self.player;
        let country = self.countries.iter_mut().find(|it| Some(it.id) == player);
        let country = country.ok_or("There is no such country.")?;
        let stock = good.of_mut(&mut country.stock);
        if count > has && *stock == 0 {
            return Err(format!("{} has no {what} left.", country.name));
        }
        let count = count.min(has + *stock);
        *stock = *stock + has - count;
        let mut stock = store;
        *good.of_mut(&mut stock) = count;
        self.set_store(fort, stock);
        let news = News::new(player, Event::FortStored { size, stock });
        self.replace_news(news.about(fort).in_region(Some(region)));
        Ok(())
    }

    fn set_store(&mut self, fort: BuildingId, store: Stock) {
        for fort in self.buildings.iter_mut().filter(|it| it.id == fort) {
            fort.store = store;
        }
    }

    /// Changes how many cannons artillery in a fort has. The others are in the store, and what it
    /// carries for them goes with them. If there aren't enough or there is no room, it is as many
    /// as possible.
    pub fn share_cannons(&mut self, id: TroopId, count: u32) -> Result<(), String> {
        let info = self
            .unit(Unit::Troop(id))
            .ok_or("There is no such troop.")?;
        self.check_leads(&info)?;
        let troop = self.troop(id).ok_or("There is no such troop.")?;
        let name = troop.name.clone();
        let fort = troop.fort.and_then(|it| self.building(it));
        let fort = *fort.ok_or_else(|| format!("{name} isn't in a fort."))?;
        let gun = troop.kind.gun();
        let gun = gun.ok_or_else(|| format!("{name} doesn't use any cannons."))?;
        let what = gun.name().to_lowercase();
        let good = Good::Cannon(gun);
        let (has, full) = (troop.cannons_left(), troop.kind.cannons(troop.members));
        let there = good.of(fort.store);
        let room = good.of(most(fort.size)).saturating_sub(there);
        let now = match count.min(full) {
            count if count > has => has + u64::from(count - has).min(there) as u32,
            count => has - u64::from(has - count).min(room) as u32,
        };
        if now == has {
            return match count.min(full).cmp(&has) {
                Ordering::Equal => Ok(()),
                Ordering::Greater => Err(format!("This fort has no {what} left.")),
                Ordering::Less => Err(format!("This fort has no room for more {what}.")),
            };
        }
        // All ammunition goes into the store, and they take as many rounds as before, if they can.
        let carried = troop.rounds_left();
        let mut store = fort.store.plus(&troop.round().times(carried));
        *good.of_mut(&mut store) = there + u64::from(has) - u64::from(now);
        let round = gun.shot().times(now);
        let mut rounds = 0;
        while now > 0 && rounds < carried && store.pay(&round, "The fort").is_ok() {
            rounds += 1;
        }
        if now < has && !has_room(&fort, store) {
            return Err("There is no room for their ammunition in the store of the fort.".into());
        }
        let country = info.country;
        self.set_store(fort.id, store);
        for troop in self.troops.iter_mut().filter(|it| it.id == id) {
            troop.rounds = Some(rounds);
            troop.cannons = (now < full).then_some(now);
        }
        let cannons = Cannons::only(gun, now);
        let news = News::new(Some(country), Event::CannonsShared { name, cannons });
        self.replace_news(news.about(id).in_region(Some(fort.region)));
        Ok(())
    }

    /// Changes how many rounds a troop in a fort carries. What it takes comes from the store, and
    /// what it gives away goes there. If there isn't enough or no room, it is as many as possible.
    pub fn share(&mut self, id: TroopId, rounds: u32) -> Result<(), String> {
        let info = self
            .unit(Unit::Troop(id))
            .ok_or("There is no such troop.")?;
        self.check_leads(&info)?;
        let troop = self.troop(id).ok_or("There is no such troop.")?;
        let name = troop.name.clone();
        let fort = troop.fort.and_then(|it| self.building(it));
        let fort = *fort.ok_or_else(|| format!("{name} isn't in a fort."))?;
        let most = troop.kind.most_rounds();
        if !troop.is_armed() {
            return Err(format!("{name} has nothing to shoot with."));
        }
        let (has, rounds) = (troop.rounds_left(), rounds.min(most));
        let round = troop.round();
        let (mut now, mut store) = (has, fort.store);
        while now < rounds {
            match store.pay(&round, "The fort") {
                Ok(()) => now += 1,
                Err(why) if now == has => return Err(why),
                Err(_) => break,
            }
        }
        while now > rounds {
            let more = store.plus(&round);
            if !has_room(&fort, more) {
                if now == has {
                    return Err("There is no room for that in the store of the fort.".into());
                }
                break;
            }
            (now, store) = (now - 1, more);
        }
        if now == has {
            return Ok(());
        }
        let country = info.country;
        self.set_store(fort.id, store);
        for troop in self.troops.iter_mut().filter(|it| it.id == id) {
            troop.rounds = Some(now);
        }
        let news = News::new(Some(country), Event::RoundsShared { name, rounds: now });
        self.replace_news(news.about(id).in_region(Some(fort.region)));
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{
        colors::CountryColor,
        day::{
            Claim,
            tests::{GROUND, SPOT},
        },
        forts::tests::with_fort,
        troops::TroopKind,
    };

    /// A day with a medium fort, and 200 of these in it, who have no ammunition.
    pub fn with_garrison(kind: TroopKind) -> (Day, BuildingId, TroopId) {
        let (mut day, fort, troop) = with_fort(200);
        day.enter_fort(Unit::Troop(troop), fort, GROUND.region)
            .unwrap();
        day.troops[0].kind = kind;
        day.troops[0].rounds = Some(0);
        (day, fort, troop)
    }

    fn store_of(day: &Day) -> Stock {
        day.buildings[0].store
    }

    fn last(day: &Day) -> String {
        day.newsreel.last().unwrap().headline(day)
    }

    #[test]
    fn larger_forts_have_room_for_more() {
        let all = [
            BuildingSize::Small,
            BuildingSize::Medium,
            BuildingSize::Large,
        ];
        let all = all.map(|it| (it, most(it)));
        for good in Good::CANNONS.into_iter().chain(Good::AMMUNITION) {
            assert!(all.is_sorted_by(|a, b| good.of(a.1) < good.of(b.1)));
        }
        for (size, most) in all {
            // That is enough for as many troops as can be inside.
            let needs = TroopKind::Troops.round(crate::forts::room(size)).times(10);
            assert_eq!(
                (needs.gunpowder, needs.bullets),
                (most.gunpowder, most.bullets)
            );
        }
    }

    #[test]
    fn cannons_and_ammunition_go_to_a_fort_and_back() {
        let (mut day, fort, _) = with_fort(200);
        let before = day.country().unwrap().stock;
        assert_eq!(day.buildings[0].rounds_in_store(), None);
        day.store(fort, Good::Cannon(Gun::Light), 16).unwrap();
        day.store(fort, Good::Cannon(Gun::Heavy), 4).unwrap();
        assert_eq!(day.buildings[0].rounds_in_store(), Some(0));
        day.store(fort, Good::Gunpowder, 1_600).unwrap();
        day.store(fort, Good::CannonBalls, 1_000).unwrap();
        // A round takes 160 gunpowder and 24 balls.
        assert_eq!(day.buildings[0].rounds_in_store(), Some(10));
        let stock = day.country().unwrap().stock;
        assert_eq!(stock.plus(&store_of(&day)), before);
        // There is only one line for all of that.
        let expected = "Aldoria equips the medium fort with 1,600 gunpowder, 1,000 cannon balls, \
                        16 light cannons, 4 heavy cannons";
        assert_eq!(last(&day), expected);
        let is_about = |it: &&News| matches!(it.event, Event::FortStored { .. });
        assert_eq!(day.newsreel.iter().filter(is_about).count(), 1);
        let saved = serde_json::to_string(&day).unwrap();
        assert_eq!(serde_json::from_str::<Day>(&saved).unwrap(), day);

        let error = day.store(fort, Good::Cannon(Gun::Heavy), 5).unwrap_err();
        assert_eq!(error, "This fort only has room for 4 heavy cannons.");
        for good in Good::CANNONS.into_iter().chain(Good::AMMUNITION) {
            day.store(fort, good, 0).unwrap();
        }
        assert_eq!(day.country().unwrap().stock, before);
        assert_eq!(last(&day), "Aldoria empties the store of the medium fort");
        assert!(
            !serde_json::to_string(&day.buildings)
                .unwrap()
                .contains("store")
        );

        // It gets what there is.
        day.countries[0].stock.bullets = 30;
        day.store(fort, Good::Bullets, 1_000).unwrap();
        assert_eq!(store_of(&day).bullets, 30);
        let error = day.store(fort, Good::Bullets, 1_000).unwrap_err();
        assert_eq!(error, "Aldoria has no bullets left.");
        // It stays there when the fort gets larger.
        day.upgrade(fort).unwrap();
        assert_eq!(store_of(&day).bullets, 30);
    }

    #[test]
    fn says_why_nothing_gets_to_a_fort() {
        let (day, fort, _) = with_fort(200);
        let light = Good::Cannon(Gun::Light);
        for good in [light, Good::Gunpowder] {
            assert_eq!(day.check_store(fort, good), Ok(()));
        }
        let why = |good, change: &dyn Fn(&mut Day)| {
            let mut day = day.clone();
            change(&mut day);
            assert!(day.clone().store(fort, good, 1).is_err());
            day.check_store(fort, good).unwrap_err()
        };
        for good in [light, Good::Gunpowder] {
            let error = why(good, &|day| day.set_fort_cut_off(fort, true).unwrap());
            assert_eq!(error, "This fort can't be resupplied at the moment.");
            let error = why(good, &|day| day.buildings[0].worn = 200);
            assert_eq!(error, "This fort is worn out, and has to be repaired.");
            let error = why(good, &|day| {
                let (region, country) = (day.buildings[0].region, day.cities[0].country);
                day.claims.push(Claim { region, country });
                day.cities[0].region = Some(5);
            });
            assert!(
                error.starts_with("Nothing can get to this fort."),
                "{error}"
            );
            let error = why(good, &|day| {
                day.found_country("Borduria", CountryColor::ALL[1]).unwrap();
            });
            assert_eq!(error, "This region belongs to Aldoria.");
        }
        // Cannons can still come from a city that has no ammunition.
        let mut closed = day.clone();
        closed.cities[0].cut_off = true;
        closed.store(fort, light, 1).unwrap();
        assert!(closed.store(fort, Good::Bullets, 1).is_err());
        let mut day = day.clone();
        let barracks = day.build(BuildingKind::Barracks, SPOT, 0.0, GROUND.region.unwrap());
        let error = day.store(barracks.unwrap(), light, 1).unwrap_err();
        assert_eq!(error, "There is no such fort.");
    }

    #[test]
    fn those_inside_share_with_the_fort_even_if_nothing_gets_there() {
        let (mut day, fort, troop) = with_garrison(TroopKind::Troops);
        let name = day.troops[0].name.clone();
        let error = day.share(troop, 10).unwrap_err();
        assert!(error.starts_with("The fort doesn't have enough gunpowder."));
        day.store(fort, Good::Gunpowder, 1_000).unwrap();
        day.store(fort, Good::Bullets, 900).unwrap();
        day.set_fort_cut_off(fort, true).unwrap();
        // There are bullets for four rounds.
        day.share(troop, 10).unwrap();
        assert_eq!(day.troops[0].rounds, Some(4));
        let left = |day: &Day| (store_of(day).gunpowder, store_of(day).bullets);
        assert_eq!(left(&day), (200, 100));
        assert_eq!(
            last(&day),
            format!("{name} now has 4 rounds, with the store of the fort")
        );
        day.share(troop, 3).unwrap();
        assert_eq!(left(&day), (400, 300));
        day.share(troop, 0).unwrap();
        assert_eq!(left(&day), (1_000, 900));
        let expected = format!("{name} gives all of its ammunition to the fort");
        assert_eq!(last(&day), expected);

        // As many as there is room for.
        day.troops[0].rounds = Some(10);
        day.buildings[0].store.bullets = 9_500;
        day.share(troop, 0).unwrap();
        assert_eq!(day.troops[0].rounds, Some(8));
        let error = day.share(troop, 0).unwrap_err();
        assert_eq!(error, "There is no room for that in the store of the fort.");

        day.leave_fort(Unit::Troop(troop), None).unwrap();
        assert!(
            day.share(troop, 10)
                .unwrap_err()
                .ends_with("isn't in a fort.")
        );
    }

    #[test]
    fn artillery_shares_balls_and_cavalry_nothing() {
        let (mut day, fort, troop) = with_garrison(TroopKind::HeavyArtillery);
        day.store(fort, Good::Gunpowder, 10_000).unwrap();
        day.store(fort, Good::CannonBalls, 1_000).unwrap();
        day.share(troop, 6).unwrap();
        // 20 cannons with two balls each.
        assert_eq!(store_of(&day).cannon_balls, 1_000 - 6 * 40);
        assert_eq!(store_of(&day).gunpowder, 10_000 - 6 * 400);
        let mut others = day.clone();
        others
            .found_country("Borduria", CountryColor::ALL[1])
            .unwrap();
        assert!(others.share(troop, 0).is_err());
        day.troops[0].kind = TroopKind::LightCavalry;
        let error = day.share(troop, 1).unwrap_err();
        assert!(error.ends_with("has nothing to shoot with."));
    }

    #[test]
    fn artillery_exchanges_cannons_with_the_fort() {
        let (mut day, fort, troop) = with_garrison(TroopKind::Artillery);
        let unit = Unit::Troop(troop);
        let name = day.troops[0].name.clone();
        assert_eq!(day.troops[0].cannons_left(), 20);
        // It has all that it can use already.
        assert_eq!(day.share_cannons(troop, 30), Ok(()));
        day.troops[0].rounds = Some(6);
        let all = |day: &Day| {
            let mut all =
                store_of(day).plus(&day.troops[0].round().times(day.troops[0].rounds_left()));
            all.cannons += u64::from(day.troops[0].cannons_left());
            (all.cannons, all.gunpowder, all.cannon_balls)
        };
        let before = all(&day);
        day.set_fort_cut_off(fort, true).unwrap();

        // What they have for a cannon goes with it.
        day.share_cannons(troop, 15).unwrap();
        assert_eq!(
            (day.troops[0].cannons, day.troops[0].rounds),
            (Some(15), Some(6))
        );
        let store = store_of(&day);
        assert_eq!(
            (store.cannons, store.gunpowder, store.cannon_balls),
            (5, 300, 30)
        );
        let expected = format!("{name} now has 15 medium cannons, after an exchange with the fort");
        assert_eq!(last(&day), expected);
        // There is only room for 12 of them.
        day.share_cannons(troop, 0).unwrap();
        assert_eq!(day.troops[0].cannons, Some(8));
        let error = day.share_cannons(troop, 0).unwrap_err();
        assert_eq!(error, "This fort has no room for more medium cannons.");
        assert_eq!(all(&day), before);

        // Without ammunition for the cannons that come back, there are fewer rounds.
        day.buildings[0].store.gunpowder = 0;
        day.share_cannons(troop, 20).unwrap();
        assert_eq!(
            (day.troops[0].cannons, day.troops[0].rounds),
            (None, Some(2))
        );
        let error = day.clone();
        assert!(
            !serde_json::to_string(&error.troops)
                .unwrap()
                .contains("cannons")
        );

        // Without any cannons, they have no ammunition either.
        day.troops[0].members = 50;
        day.share_cannons(troop, 0).unwrap();
        assert_eq!(day.troops[0].cannons, Some(0));
        assert_eq!(day.ammunition_of(unit), None);
        assert!(day.share(troop, 1).is_err());
        assert_eq!(
            last(&day),
            format!("{name} leaves all of its cannons to the fort")
        );
        day.buildings[0].store.cannons = 0;
        let error = day.share_cannons(troop, 1).unwrap_err();
        assert_eq!(error, "This fort has no medium cannons left.");
        day.troops[0].kind = TroopKind::Troops;
        assert!(day.share_cannons(troop, 1).is_err());
    }
}
