//! Repairing the hulls of ships that were damaged in a battle (`battle_broadside.rs`). The player
//! begins that near a shipyard, in the same way as with cannons (`arming.rs`). It takes some days
//! and some wood, and ends early if the ship isn't there anymore when a day ends. Without any wood,
//! it waits for more. `mending_part.rs` is what the player sees of that.

use crate::{
    arming::is_in,
    day::Day,
    news::{Event, News},
    ships::Ship,
    stock::Stock,
    supply,
    units::Unit,
};

/// How many days it takes to repair a ship that is about to sink. With less damage, it is faster.
const DAYS: u32 = 4;

/// How much wood that takes, compared to a new ship.
const WOOD: f64 = 0.5;

/// What it costs to repair so much damage.
fn price(ship: &Ship, damage: u32) -> Stock {
    let share = f64::from(damage) / f64::from(ship.kind.hull());
    Stock {
        wood: (WOOD * ship.kind.cost().wood as f64 * share).ceil() as u64,
        ..Stock::NOTHING
    }
}

/// How many days it still takes.
fn days_for(ship: &Ship) -> u32 {
    ship.damage.div_ceil(ship.kind.hull().div_ceil(DAYS))
}

impl Day {
    /// The ships of a fleet that are damaged, or a single ship if that is.
    pub fn damaged(&self, unit: Unit) -> impl Iterator<Item = &Ship> {
        let ships = self.ships.iter();
        ships.filter(move |it| is_in(it, unit) && it.damage > 0)
    }

    /// How many days it takes to repair a ship or a fleet, and how much wood.
    pub fn mending_costs(&self, unit: Unit) -> (u32, u64) {
        let costs = self.damaged(unit).map(|it| {
            let wood = self.rules.cost(price(it, it.damage)).wood;
            (self.rules.days(days_for(it)), wood)
        });
        costs.fold((0, 0), |all, it| (all.0.max(it.0), all.1 + it.1))
    }

    /// Says why a ship or a fleet can't be repaired now, if that is so.
    pub fn check_mending(&self, unit: Unit) -> Result<(), String> {
        let info = self.unit(unit).ok_or("There is no such ship.")?;
        if self.damaged(unit).next().is_none() {
            return Err(format!("{} isn't damaged.", info.name));
        }
        if self.damaged(unit).all(|it| it.is_mended) {
            return Err(format!("{} is being repaired already.", info.name));
        }
        self.check_port(unit)
    }

    /// Begins to repair a ship, or all ships of a fleet.
    pub fn mend(&mut self, unit: Unit) -> Result<(), String> {
        self.check_mending(unit)?;
        let is_done = self.rules.days(DAYS) == 0;
        let ships = self.ships.iter_mut();
        for ship in ships.filter(|it| is_in(it, unit) && it.damage > 0 && !it.is_mended) {
            let name = ship.name.clone();
            let event = match is_done {
                true => {
                    ship.damage = 0;
                    Event::ShipMended { name }
                }
                false => {
                    ship.is_mended = true;
                    Event::MendingBegan { name }
                }
            };
            let news = News::new(Some(ship.country), event);
            self.newsreel.push(news.about(ship.id));
        }
        Ok(())
    }

    /// What the shipyards have done by the end of a day.
    pub fn mend_ships(&mut self) {
        let has_yard = |ship: &Ship| {
            let check = |owner: &_, region| supply::check_way(self, owner, region);
            self.find_yard(Unit::Ship(ship.id), check).is_ok()
        };
        let mended = self.ships.iter().filter(|it| it.is_mended);
        let mended: Vec<_> = mended.map(|it| (it.id, has_yard(it))).collect();
        for (id, has_yard) in mended {
            let Some(ship) = self.ships.iter_mut().find(|it| it.id == id) else {
                continue;
            };
            let name = ship.name.clone();
            let event = if has_yard {
                let damage = ship.damage.min(ship.kind.hull().div_ceil(DAYS));
                let wood = self.rules.cost(price(ship, damage)).wood;
                let mut countries = self.countries.iter_mut();
                let country = countries.find(|it| it.id == ship.country);
                let Some(country) = country.filter(|it| it.stock.wood >= wood) else {
                    continue;
                };
                country.stock.wood -= wood;
                ship.damage -= damage;
                if ship.damage > 0 {
                    continue;
                }
                Event::ShipMended { name }
            } else {
                Event::MendingStopped { name }
            };
            ship.is_mended = false;
            let news = News::new(Some(ship.country), event);
            self.newsreel.push(news.about(id));
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::Vec2;

    use super::*;
    use crate::{arming::tests::harbor, rules::Rules};

    fn damaged(damage: u32) -> (Day, Unit) {
        let (mut day, ship) = harbor();
        day.ships.last_mut().unwrap().damage = damage;
        day.countries[0].stock.wood = 1_000;
        (day, ship)
    }

    #[test]
    fn a_shipyard_repairs_a_ship_for_wood() {
        let (mut day, ship) = damaged(0);
        assert!(
            day.check_mending(ship)
                .unwrap_err()
                .ends_with("isn't damaged.")
        );
        // Half of the hull of a medium warship, which costs 800 wood.
        day.ships.last_mut().unwrap().damage = 45;
        assert_eq!(day.mending_costs(ship), (2, 200));
        let damage = |day: &Day| day.ships.last().unwrap().damage;
        // Nothing happens without an order.
        assert_eq!(damage(&day.next()), 45);
        day.mend(ship).unwrap();
        assert!(day.mend(ship).is_err());
        let first = day.next();
        assert_eq!(damage(&first), 22);
        assert!(first.countries[0].stock.wood < day.countries[0].stock.wood);
        let second = first.next();
        let now = second.ships.last().unwrap();
        assert!(now.damage == 0 && !now.is_mended);
        let event = Event::ShipMended {
            name: now.name.clone(),
        };
        assert!(second.newsreel.iter().any(|it| it.event == event));

        // Without wood, it waits.
        let mut poor = day.clone();
        poor.countries[0].stock.wood = 0;
        let later = poor.next();
        assert!(later.ships.last().unwrap().is_mended);
        assert_eq!(damage(&later), 45);
    }

    #[test]
    fn a_ship_has_to_stay_near_the_shipyard() {
        let (mut day, ship) = damaged(45);
        day.mend(ship).unwrap();
        day.ships.last_mut().unwrap().place = Vec2::new(125.0, 70.0).into();
        let later = day.next();
        let now = later.ships.last().unwrap();
        assert!(now.damage == 45 && !now.is_mended);
        assert!(later.check_mending(ship).is_err());
    }

    #[test]
    fn it_is_done_at_once_while_the_game_is_tried_out() {
        let (mut day, ship) = damaged(45);
        day.rules = Rules::Testing;
        let before = day.countries[0].stock;
        assert_eq!(day.mending_costs(ship), (0, 0));
        day.mend(ship).unwrap();
        assert_eq!(day.ships.last().unwrap().damage, 0);
        assert_eq!(day.countries[0].stock, before);
    }
}
