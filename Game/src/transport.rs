//! Carrying militia and people in transport ships. A transport (see [`ShipKind`](crate::ship::ShipKind)) takes militia of its
//! country, of any kind, and its people, who stand within [`LOAD_REACH`] of it, as many members as it has room for, a person
//! counting as one. Whoever is aboard goes where the ship
//! goes, isn't shown on the map for itself, and has no movement points and can't move. It is landed on dry ground within the
//! same reach of the ship, and can move again the next day. A transport with anyone aboard can't be scrapped or given to
//! another country, and if its crew abandons it for want of pay, those aboard are lost with it.

use macroquad::math::{vec2, Vec2};
use nworld_map::world::World;

use crate::city;
use crate::day::DaySave;
use crate::format;
use crate::ids::ShipId;
use crate::occupant::{Occupant, Standing};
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
    /// The militia and people aboard the ship with this id.
    pub fn cargo_of(&self, ship: ShipId) -> Vec<Standing> {
        self.everyone().into_iter().filter(|s| s.aboard == Some(ship)).collect()
    }

    /// How many members are aboard the ship with this id, all of them together, a person counting as one.
    pub fn carried_members(&self, ship: ShipId) -> u32 {
        self.cargo_of(ship).iter().fold(0, |total, s| total.saturating_add(s.members))
    }

    /// Why `who`, a militia or a person, can't board the ship with this id, or `None` if they can. The ship has to be a transport
    /// of their country with room for all of them, and they have to be near it and not aboard a ship or in a fort.
    pub fn board_problem(&self, ship: ShipId, who: impl Into<Occupant>) -> Option<String> {
        let who = who.into();
        let Some(found) = self.ship(ship) else { return Some("There is no such ship.".to_owned()) };
        let Some(unit) = self.standing(who) else { return Some("There is no such militia or person.".to_owned()) };
        let name = &unit.name;
        if !found.kind.is_transport() {
            return Some(format!("{} is a warship, and carries nobody.", found.title()));
        }
        if unit.country != Some(found.country) {
            let theirs = unit.country.map_or_else(|| "is a nomad".to_owned(), |c| format!("belongs to {}", self.country_name(c)));
            return Some(format!("{name} {theirs}, and this ship belongs to {}.", self.country_name(found.country)));
        }
        if unit.aboard.is_some() {
            return Some(format!("{name} is aboard a ship already."));
        }
        if unit.in_fort.is_some() {
            return Some(format!("{name} is in a fort, and has to come out before boarding."));
        }
        let Some(at) = unit.at else { return Some(format!("{name} is not on the map yet.")) };
        if at.distance(vec2(found.x, found.z)) > LOAD_REACH {
            return Some(format!("{name} is too far from the ship."));
        }
        let room = found.kind.capacity().saturating_sub(self.carried_members(ship));
        (unit.members > room).then(|| match who {
            Occupant::Militia(_) => format!("No room: {name} has {} members, and this {} has room for {} more.", format::thousands(unit.members), found.kind.noun(), format::thousands(room)),
            Occupant::Person(_) => format!("No room: this {} is full.", found.kind.noun()),
        })
    }

    /// Takes `who` aboard the ship with this id. They have no movement points left. This is reported in the newsreel. An error says
    /// why it can't be done, and nothing changes.
    pub fn board_ship(&mut self, ship: ShipId, who: impl Into<Occupant>) -> Result<(), String> {
        let who = who.into();
        if let Some(problem) = self.board_problem(ship, who) {
            return Err(problem);
        }
        let found = self.ship(ship).ok_or("There is no such ship.")?;
        let (at, ship_name) = (vec2(found.x, found.z), found.title().to_owned());
        let unit = self.standing(who).ok_or("There is no such militia or person.")?;
        self.put_occupant(who, at, None, Some(ship), true);
        let (name, members) = (unit.name, unit.members);
        let event = match who {
            Occupant::Militia(_) => Event::MilitiaBoarded { name, members, ship: ship_name },
            Occupant::Person(_) => Event::PersonBoarded { name, ship: ship_name },
        };
        self.newsreel.push(News::about(who, event));
        Ok(())
    }

    /// Lands `who` from the ship they are aboard at `at`, which has to be near the ship; whether the ground there is fit to stand
    /// on is for the caller to say (see [`landing_spot`]). `region` is the number of the map region they are landed in, if the map
    /// has them. They have no movement points until the next day. This is reported in the newsreel. An error says why it can't be
    /// done.
    pub fn land(&mut self, who: impl Into<Occupant>, at: Vec2, region: Option<u16>) -> Result<(), String> {
        let who = who.into();
        let unit = self.standing(who).ok_or("There is no such militia or person.")?;
        let ship = unit.aboard.ok_or_else(|| format!("{} is not aboard a ship.", unit.name))?;
        let found = self.ship(ship).ok_or("There is no such ship.")?;
        if !at.x.is_finite() || !at.y.is_finite() || at.distance(vec2(found.x, found.z)) > LOAD_REACH {
            return Err("That is too far from the ship to land.".to_owned());
        }
        let ship_name = found.title().to_owned();
        self.put_occupant(who, at, None, None, false);
        let name = unit.name;
        let event = match who {
            Occupant::Militia(_) => Event::MilitiaLanded { name, ship: ship_name, region },
            Occupant::Person(_) => Event::PersonLanded { name, ship: ship_name, region },
        };
        self.newsreel.push(News::about(who, event));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::Date;
    use crate::ids::{CountryId, MilitiaId};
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
        assert!(day.land(id, vec2(30.0, 0.0), None).unwrap_err().contains("too far"));
        day.land(id, vec2(340.0, 100.0), None).unwrap();
        assert_eq!(day.militia(id).map(|m| (m.x, m.points, m.aboard)), Some((340.0, 0, None)));
        assert!(day.newsreel.last().unwrap().headline(&day).ends_with("lands from Mule"));
        assert!(day.land(id, vec2(340.0, 100.0), None).is_err());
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
    fn a_person_can_board_sails_with_the_ship_lands_and_is_lost_with_an_abandoned_one() {
        let (mut day, ship, _) = day(ShipKind::SmallTransport, &[]);
        day.found_person("Mara Voss", "President", "Head of State").unwrap();
        let person = day.people[0].id;
        assert!(day.board_ship(ship, person).unwrap_err().contains("not on the map"));
        day.people[0].at = Some((30.0, 0.0));
        day.board_ship(ship, person).unwrap();
        assert_eq!((day.people[0].at, day.people[0].points, day.carried_members(ship)), (Some((0.0, 0.0)), 0, 1));
        assert_eq!(day.newsreel.last().unwrap().headline(&day), "Mara Voss boards Mule");
        day.rest_people();
        assert_eq!(day.people[0].points, 0);
        assert!(day.move_person(person, vec2(5.0, 0.0), 0, None).is_err());
        assert!(day.set_person_country(person, None).unwrap_err().contains("aboard"));
        assert!(day.scrap_ship(ship).unwrap_err().contains("aboard"));
        day.move_ship(ship, vec2(300.0, 0.0), 100, None).unwrap();
        assert_eq!(day.people[0].at, Some((300.0, 0.0)));
        day.land(person, vec2(330.0, 0.0), None).unwrap();
        assert_eq!((day.people[0].at, day.people[0].aboard), (Some((330.0, 0.0)), None));
        assert_eq!(day.newsreel.last().unwrap().headline(&day), "Mara Voss lands from Mule");

        day.board_ship(ship, person).unwrap();
        let aldoria = day.countries[0].id;
        day.add_money(aldoria, -day.countries[0].money).unwrap();
        day.pay_ships();
        assert!(day.people.is_empty() && day.ships.is_empty());
        assert_eq!(day.newsreel.last().unwrap().headline(&day), "Mara Voss is lost with Mule");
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
