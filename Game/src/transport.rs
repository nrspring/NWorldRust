//! Carrying militia in transport ships. A transport (see [`ShipKind`](crate::ship::ShipKind)) takes militia of its country, of
//! any kind, that stand within [`LOAD_REACH`] of it, as many members as it has room for. A militia aboard goes where the ship
//! goes, isn't shown on the map for itself, and has no movement points and can't move. It is landed on dry ground within the
//! same reach of the ship, and can move again the next day. A transport with anyone aboard can't be scrapped or given to
//! another country, and if its crew abandons it for want of pay, those aboard are lost with it.

use macroquad::math::{vec2, Vec2};
use nworld_map::world::World;

use crate::city;
use crate::day::DaySave;
use crate::format;
use crate::ids::{MilitiaId, ShipId};
use crate::militia::Militia;
use crate::newsreel::{Event, News};

/// How far from a transport a militia can stand to board it, and how far from it one can be landed, in meters.
pub const LOAD_REACH: f32 = 60.0;
/// How many places round each ring are tried for a landing, and how close two militia may be landed, in meters.
const LANDING_TRIES: usize = 16;
const LANDING_SPACING: f32 = 22.0;

/// Where a militia can be landed from a ship at `ship`: dry ground that isn't up in the mountains, within [`LOAD_REACH`], and
/// not on top of the militia at `taken`. The nearest there is, or `None` if there is none.
pub fn landing_spot(world: &World, ship: Vec2, taken: &[Vec2]) -> Option<Vec2> {
    (1..=5).map(|ring| LOAD_REACH * ring as f32 / 5.0).find_map(|distance| {
        (0..LANDING_TRIES)
            .map(|k| {
                let angle = std::f32::consts::TAU * k as f32 / LANDING_TRIES as f32;
                // A hair inside the ring, so that rounding never puts the last one out of reach.
                ship + vec2(angle.cos(), angle.sin()) * (distance - 0.01)
            })
            .find(|at| city::site_problem(world, at.x, at.y).is_none() && taken.iter().all(|other| other.distance(*at) >= LANDING_SPACING))
    })
}

impl DaySave {
    /// The militia aboard the ship with this id.
    pub fn cargo_of(&self, ship: ShipId) -> Vec<&Militia> {
        self.militias.iter().filter(|m| m.aboard == Some(ship)).collect()
    }

    /// How many members are aboard the ship with this id, all its militia together.
    pub fn carried_members(&self, ship: ShipId) -> u32 {
        self.cargo_of(ship).iter().fold(0, |total, m| total.saturating_add(m.members))
    }

    /// Why the militia with this id can't board the ship with this id, or `None` if it can. The ship has to be a transport of the
    /// militia's country with room for all of its members, and the militia has to be near it and not aboard a ship or in a fort.
    pub fn board_problem(&self, ship: ShipId, militia: MilitiaId) -> Option<String> {
        let Some(found) = self.ship(ship) else { return Some("There is no such ship.".to_owned()) };
        let Some(unit) = self.militia(militia) else { return Some("There is no such militia.".to_owned()) };
        if !found.kind.is_transport() {
            return Some(format!("{} is a warship, and carries nobody.", found.title()));
        }
        if unit.country != found.country {
            return Some(format!("{} belongs to {}, and this ship to {}.", unit.title(), self.country_name(unit.country), self.country_name(found.country)));
        }
        if unit.aboard.is_some() {
            return Some(format!("{} is aboard a ship already.", unit.title()));
        }
        if unit.in_fort.is_some() {
            return Some(format!("{} is in a fort, and has to march out before it can board.", unit.title()));
        }
        if vec2(unit.x, unit.z).distance(vec2(found.x, found.z)) > LOAD_REACH {
            return Some(format!("{} is too far from the ship.", unit.title()));
        }
        let room = found.kind.capacity().saturating_sub(self.carried_members(ship));
        (unit.members > room).then(|| {
            format!("No room: {} has {} members, and this {} has room for {} more.", unit.title(), format::thousands(unit.members), found.kind.noun(), format::thousands(room))
        })
    }

    /// Takes the militia with this id aboard the ship with this id. It has no movement points left. This is reported in the
    /// newsreel. An error says why it can't be done, and nothing changes.
    pub fn board_ship(&mut self, ship: ShipId, militia: MilitiaId) -> Result<(), String> {
        if let Some(problem) = self.board_problem(ship, militia) {
            return Err(problem);
        }
        let found = self.ship(ship).ok_or("There is no such ship.")?;
        let (x, z, ship_name) = (found.x, found.z, found.title().to_owned());
        let unit = self.militias.iter_mut().find(|m| m.id == militia).ok_or("There is no such militia.")?;
        (unit.aboard, unit.x, unit.z, unit.points) = (Some(ship), x, z, 0);
        let (name, members) = (unit.title().to_owned(), unit.members);
        self.newsreel.push(News::about(militia, Event::MilitiaBoarded { name, members, ship: ship_name }));
        Ok(())
    }

    /// Lands the militia with this id from the ship it is aboard at `at`, which has to be near the ship; whether the ground there is
    /// fit to stand on is for the caller to say (see [`landing_spot`]). `region` is the number of the map region it is landed in, if
    /// the map has them. It has no movement points until the next day. This is reported in the newsreel. An error says why it can't
    /// be done.
    pub fn land_militia(&mut self, militia: MilitiaId, at: Vec2, region: Option<u16>) -> Result<(), String> {
        let unit = self.militia(militia).ok_or("There is no such militia.")?;
        let ship = unit.aboard.ok_or_else(|| format!("{} is not aboard a ship.", unit.title()))?;
        let found = self.ship(ship).ok_or("There is no such ship.")?;
        if !at.x.is_finite() || !at.y.is_finite() || at.distance(vec2(found.x, found.z)) > LOAD_REACH {
            return Err("That is too far from the ship to land.".to_owned());
        }
        let ship_name = found.title().to_owned();
        let unit = self.militias.iter_mut().find(|m| m.id == militia).ok_or("There is no such militia.")?;
        (unit.aboard, unit.x, unit.z) = (None, at.x, at.y);
        let name = unit.title().to_owned();
        self.newsreel.push(News::about(militia, Event::MilitiaLanded { name, ship: ship_name, region }));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::Date;
    use crate::ids::CountryId;
    use crate::ship::{Ship, ShipKind};
    use crate::test_support;
    use nworld_map::world::WaterClass;

    /// A day with Aldoria and Brevon, a transport of `kind` of Aldoria's at the origin, and a militia of Aldoria's of each of `sizes`
    /// members, standing 30 m off it.
    fn day(kind: ShipKind, sizes: &[u32]) -> (DaySave, ShipId, Vec<MilitiaId>) {
        let mut day = DaySave::new(Date::FIRST, "Assets/map.nworld");
        day.found_country("Aldoria").unwrap();
        day.found_country("Brevon").unwrap();
        let aldoria = day.countries[0].id;
        day.add_money(aldoria, 100_000).unwrap();
        day.found_city("Port Aldor", 500.0, 0.0, None).unwrap();
        day.cities[0].population = 100_000;
        for &members in sizes {
            day.raise_militia(day.cities[0].id, members, vec2(30.0, 0.0)).unwrap();
            day.militias.last_mut().unwrap().raised = Date { year: 1, month: 1, day: 9 };
        }
        let id = ShipId::new();
        day.ships.push(Ship { id, name: "Mule".to_owned(), kind, country: aldoria, built: Date::FIRST, x: 0.0, z: 0.0, points: 200, pay_first: false, garrison: false });
        let ids = day.militias.iter().map(|m| m.id).collect();
        (day, id, ids)
    }

    #[test]
    fn the_three_transports_carry_100_500_and_1000_and_warships_nobody() {
        assert_eq!(ShipKind::ALL.map(ShipKind::capacity), [0, 0, 100, 500, 1_000]);
        let (mut day, ship, ids) = day(ShipKind::SmallTransport, &[60, 40, 1]);
        day.board_ship(ship, ids[0]).unwrap();
        day.board_ship(ship, ids[1]).unwrap();
        assert_eq!((day.carried_members(ship), day.cargo_of(ship).len()), (100, 2));
        let before = day.clone();
        let err = day.board_ship(ship, ids[2]).unwrap_err();
        assert!(err.starts_with("No room") && err.contains("room for 0 more"), "{err}");
        assert_eq!(day, before);
        day.ships[0].kind = ShipKind::Large;
        assert!(day.board_ship(ship, ids[2]).unwrap_err().contains("warship"));
    }

    #[test]
    fn a_militia_boards_sails_with_the_ship_and_lands_where_it_gets_to() {
        let (mut day, ship, ids) = day(ShipKind::MediumTransport, &[50]);
        let id = ids[0];
        day.board_ship(ship, id).unwrap();
        assert_eq!(day.militia(id).map(|m| (m.x, m.z, m.points, m.aboard)), Some((0.0, 0.0, 0, Some(ship))));
        assert!(day.newsreel.last().unwrap().headline(&day).ends_with("a militia of 50, boards Mule"));
        assert!(day.board_ship(ship, id).unwrap_err().contains("aboard a ship already"));
        assert!(day.move_militia(id, vec2(5.0, 0.0), 0, None).unwrap_err().contains("aboard"));
        day.rest_militia();
        assert_eq!(day.militia(id).unwrap().points, 0);

        day.move_ship(ship, vec2(300.0, 100.0), 100, None).unwrap();
        assert_eq!(day.militia(id).map(|m| (m.x, m.z)), Some((300.0, 100.0)), "it goes with the ship");
        assert!(day.land_militia(id, vec2(30.0, 0.0), None).unwrap_err().contains("too far"));
        day.land_militia(id, vec2(340.0, 100.0), None).unwrap();
        assert_eq!(day.militia(id).map(|m| (m.x, m.points, m.aboard)), Some((340.0, 0, None)));
        assert!(day.newsreel.last().unwrap().headline(&day).ends_with("lands from Mule"));
        assert!(day.land_militia(id, vec2(340.0, 100.0), None).is_err());
        day.rest_militia();
        assert!(day.militia(id).unwrap().points > 0);
    }

    #[test]
    fn only_a_militia_of_its_country_near_it_can_board() {
        let (mut day, ship, ids) = day(ShipKind::SmallTransport, &[50]);
        day.militias[0].x = LOAD_REACH + 1.0;
        assert!(day.board_ship(ship, ids[0]).unwrap_err().contains("too far"));
        day.militias[0].x = LOAD_REACH;
        assert_eq!(day.board_problem(ship, ids[0]), None);
        day.militias[0].country = day.countries[1].id;
        assert!(day.board_ship(ship, ids[0]).unwrap_err().contains("belongs to Brevon"));
        assert!(day.board_ship(ShipId::new(), ids[0]).is_err() && day.board_ship(ship, MilitiaId::new()).is_err());
    }

    #[test]
    fn a_loaded_transport_is_not_scrapped_or_given_away_and_nor_are_those_aboard() {
        let (mut day, ship, ids) = day(ShipKind::SmallTransport, &[50]);
        day.board_ship(ship, ids[0]).unwrap();
        let brevon: CountryId = day.countries[1].id;
        let before = day.clone();
        assert!(day.scrap_ship(ship).unwrap_err().contains("aboard"));
        assert!(day.set_ship_country(ship, brevon).unwrap_err().contains("aboard"));
        assert!(day.set_militia_country(ids[0], brevon).unwrap_err().contains("aboard"));
        assert!(day.set_militia_under_siege(ids[0], true).unwrap_err().contains("aboard"));
        assert_eq!(day, before);
        assert!(!day.is_besieged(day.militia(ids[0]).unwrap()));
    }

    #[test]
    fn those_aboard_a_ship_that_is_abandoned_are_lost_with_it() {
        let (mut day, ship, ids) = day(ShipKind::SmallTransport, &[50, 20]);
        day.board_ship(ship, ids[0]).unwrap();
        let aldoria = day.countries[0].id;
        day.add_money(aldoria, -day.countries[0].money).unwrap();
        day.pay_ships();
        assert!(day.ships.is_empty());
        assert_eq!(day.militias.iter().map(|m| m.id).collect::<Vec<_>>(), [ids[1]], "only the one aboard");
        assert!(day.newsreel.last().unwrap().headline(&day).ends_with("50 members, is lost with Mule"));
    }

    #[test]
    fn a_group_split_off_aboard_stays_aboard_and_those_together_can_be_combined() {
        let (mut day, ship, ids) = day(ShipKind::MediumTransport, &[50, 40]);
        day.board_ship(ship, ids[0]).unwrap();
        assert!(day.merge_militia(ids[0], ids[1], (Some(1), Some(1))).is_err(), "one is ashore");
        day.split_militia(ids[0], 20, vec2(900.0, 900.0)).unwrap();
        let new = day.militias.last().unwrap().clone();
        assert_eq!((new.x, new.z, new.aboard), (0.0, 0.0, Some(ship)));
        // At sea there is no region, and they can be combined all the same.
        assert_eq!(day.merge_partners(ids[0], &|_| None).len(), 1);
        day.merge_militia(ids[0], new.id, (None, None)).unwrap();
        assert_eq!(day.carried_members(ship), 50);
    }

    #[test]
    fn what_is_aboard_is_saved() {
        let (mut day, ship, ids) = day(ShipKind::LargeTransport, &[50]);
        day.board_ship(ship, ids[0]).unwrap();
        let json = serde_json::to_value(&day).unwrap();
        assert_eq!(json["ships"][0]["kind"], "large_transport");
        assert_eq!(serde_json::from_value::<DaySave>(json).unwrap(), day);
    }

    #[test]
    fn a_landing_is_on_dry_ground_within_reach_and_there_is_none_out_at_sea() {
        let world = test_support::small_continent();
        let (land, sea) = test_support::land_and_sea(&world);
        let steps = 2_000;
        let shore = (0..=steps).map(|k| sea.lerp(land, k as f32 / steps as f32)).find(|p| world.water_class(p.x, p.y) == WaterClass::Dry).expect("land at the end of the walk");
        let off = shore + (sea - shore).normalize() * 10.0;
        if let Some(at) = landing_spot(&world, off, &[]) {
            assert!(at.distance(off) <= LOAD_REACH && world.water_class(at.x, at.y) == WaterClass::Dry);
        }
        if (0..64).all(|k| (1..=5).all(|ring| {
            let angle = std::f32::consts::TAU * k as f32 / 64.0;
            let at = sea + vec2(angle.cos(), angle.sin()) * (ring as f32 * 12.0);
            world.water_class(at.x, at.y) != WaterClass::Dry
        })) {
            assert_eq!(landing_spot(&world, sea, &[]), None);
        }
    }
}
