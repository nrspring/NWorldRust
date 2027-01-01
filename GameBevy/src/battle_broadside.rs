//! What comes of it when a ship shoots at another one. The cannons of a warship are on both of its
//! sides, half of them on each, and can't shoot over the bow or the stern. So the ship has to turn
//! a side to the others first, and it hurts them most to be shot at from ahead or from behind.
//!
//! A ship shoots once in its turn. If there are enemies on both sides, both do that together. All
//! of that is one of the rounds that it has on board (`ammunition.rs`). Nobody shoots back before
//! it is their turn.
//!
//! Each cannon hits or misses, and a larger one does more damage. In addition, each volley has some
//! luck as a whole, as on land (`battle_combat.rs`). A ship with half of its hull or less only has
//! half of its cannons and half of its movement left. Without any hull, it sinks.
//!
//! Forts on the shore fight against ships too. They shoot into all directions and hit more often,
//! because they stand still. The shots of ships damage their walls as those of artillery do
//! (`battle_forts.rs`), but not as much.

use std::f32::consts::{FRAC_PI_4, FRAC_PI_6};

use bevy::math::Vec2;

use crate::{
    ammunition::CREW,
    arming::{Cannons, Gun},
    battle_combat::{Dice, Fighter, LUCK, shot},
    battle_forts::{Blows, Stronghold, gunners},
    ships::ShipKind,
};

/// How far to both sides of its beam a ship can shoot, and how close to the line from its bow to its
/// stern somebody has to be for a shot along the whole ship, as angles.
const ARC: f32 = FRAC_PI_4;
const RAKE: f32 = FRAC_PI_6;

/// How good the chance of each cannon is to hit, and how much worse such a shot is for the others.
const HIT: f32 = 0.25;

/// The same for the cannons of a fort.
const STEADY: f32 = 0.4;

const RAKED: u32 = 2;

impl Gun {
    /// How far it shoots, in map pixels. That is as far as on land.
    pub fn range(self) -> f32 {
        shot(gunners(self)).unwrap_or(0.0)
    }

    /// How much of a hull is gone after a hit.
    fn damage(self) -> u32 {
        match self {
            Self::Light => 1,
            Self::Medium => 2,
            Self::Heavy => 4,
        }
    }
}

impl ShipKind {
    /// How much of its movement a ship needs to turn around completely.
    pub fn half_turn(self) -> f32 {
        if self.is_small() { 3.0 } else { 5.0 }
    }
}

/// The direction of a heading, which is an angle clockwise from north.
pub fn ahead(heading: f32) -> Vec2 {
    Vec2::new(heading.sin(), -heading.cos())
}

/// Whether somebody who is this far away is beside a ship with this heading, and not in front of it
/// or behind it.
pub fn is_abeam(heading: f32, offset: Vec2) -> bool {
    offset.normalize_or_zero().dot(ahead(heading)).abs() <= ARC.sin() + 1e-4
}

/// One of the two sides of a ship.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Port,
    Starboard,
}

/// A ship in a battle.
#[derive(Clone, Copy, Debug)]
pub struct Vessel {
    pub kind: ShipKind,
    pub place: Vec2,
    pub heading: f32,
    /// How much of its hull is left.
    pub hull: u32,
    pub cannons: Cannons,
    pub rounds: u32,
}

/// Whether a ship is so badly damaged that only half of everything still works.
pub fn is_crippled(kind: ShipKind, hull: u32) -> bool {
    2 * hull <= kind.hull()
}

fn map(cannons: Cannons, change: impl Fn(Gun, u32) -> u32) -> Cannons {
    let [light, medium, heavy] = Gun::ALL.map(|it| change(it, cannons.of(it)));
    Cannons::new(light, medium, heavy)
}

impl Vessel {
    /// The cannons that still work.
    fn working(&self) -> Cannons {
        match is_crippled(self.kind, self.hull) {
            true => map(self.cannons, |_, count| count.div_ceil(2)),
            false => self.cannons,
        }
    }

    /// How far it can shoot with what it has.
    pub fn range(&self) -> Option<f32> {
        let cannons = self.working();
        let guns = Gun::ALL.into_iter().filter(|it| cannons.of(*it) > 0);
        let ranges = guns.map(Gun::range).filter(|_| self.rounds > 0);
        ranges.max_by(f32::total_cmp)
    }

    /// The side on which a place is, if it isn't ahead or behind.
    pub fn side_to(&self, place: Vec2) -> Option<Side> {
        let offset = place - self.place;
        let side = match ahead(self.heading).perp_dot(offset) >= 0.0 {
            true => Side::Starboard,
            false => Side::Port,
        };
        is_abeam(self.heading, offset).then_some(side)
    }

    /// The cannons that can hit somebody at a place who is this far away. If their number is odd,
    /// the side that shoots second has one less than the other.
    pub fn guns_to(&self, place: Vec2, distance: f32, is_second: bool) -> Cannons {
        if self.rounds == 0 || self.side_to(place).is_none() {
            return Cannons::default();
        }
        map(self.working(), |gun, count| match distance <= gun.range() {
            true if is_second => count / 2,
            true => count.div_ceil(2),
            false => 0,
        })
    }
}

/// Cannons that shoot at a ship.
#[derive(Clone, Copy, Debug)]
pub struct Salvo {
    pub guns: Cannons,
    /// Where they are.
    pub from: Vec2,
    /// Whether they are in a fort, and not on another ship.
    pub is_on_land: bool,
}

impl Salvo {
    fn hit(&self) -> f32 {
        if self.is_on_land { STEADY } else { HIT }
    }

    /// Whether the shots go through the whole length of the ship.
    pub fn rakes(&self, other: &Vessel) -> bool {
        let way = (self.from - other.place).normalize_or_zero();
        way.dot(ahead(other.heading)).abs() >= RAKE.cos()
    }

    fn times(&self, other: &Vessel) -> u32 {
        if self.rakes(other) { RAKED } else { 1 }
    }

    /// How much damage they do to the ship.
    pub fn shoot(&self, other: &Vessel, dice: &mut Dice) -> u32 {
        let luck = 1.0 + LUCK * (2.0 * dice.roll() - 1.0);
        let damage = Gun::ALL.map(|gun| {
            let hits = (0..self.guns.of(gun)).filter(|_| dice.roll() < luck * self.hit());
            hits.count() as u32 * gun.damage()
        });
        other
            .hull
            .min(self.times(other) * damage.iter().sum::<u32>())
    }

    /// How much that is in half of all cases, from the least to the most.
    pub fn usually(&self, other: &Vessel) -> (u32, u32) {
        let damage = Gun::ALL.map(|it| self.guns.of(it) * it.damage());
        let middle = self.hit() * (self.times(other) * damage.iter().sum::<u32>()) as f32;
        let [least, most] = [-0.5, 0.5].map(|it| {
            let damage = middle * (1.0 + it * LUCK);
            other.hull.min(damage.round() as u32)
        });
        (least, most)
    }
}

/// What the cannons of a ship do to a fort: the chances to kill those inside, and how much older
/// the walls are after that. On the waves, they only do half as much to the walls as on land.
pub fn bombard(fort: &Stronghold, guns: Cannons) -> (Blows, u32) {
    let (mut blows, mut damage) = (Blows::new(), 0);
    for gun in Gun::ALL.into_iter().filter(|it| guns.of(*it) > 0) {
        let crew = Fighter {
            kind: gunners(gun),
            members: guns.of(gun) * CREW,
            place: Vec2::ZERO,
            volleys: 1,
            cannons: Some(guns.of(gun)),
            is_entrenched: false,
            is_in_woods: false,
        };
        // Only those that reach it are there.
        let assault = fort.assault(&crew, 0.0);
        blows.extend(assault.blows);
        damage += assault.damage;
    }
    (blows, damage.div_ceil(2))
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;
    use crate::{battle_forts::SavedFort, day::BuildingSize};

    const EAST: f32 = PI / 2.0;

    fn guns(own: &Vessel, other: &Vessel, is_second: bool) -> Cannons {
        own.guns_to(other.place, own.place.distance(other.place), is_second)
    }

    /// A ship with all of its cannons.
    fn ship(kind: ShipKind, place: Vec2, heading: f32) -> Vessel {
        Vessel {
            kind,
            place,
            heading,
            hull: kind.hull(),
            cannons: kind.most_cannons(),
            rounds: 12,
        }
    }

    #[test]
    fn ships_only_shoot_to_their_sides() {
        let own = ship(ShipKind::LargeWarship, Vec2::ZERO, EAST);
        let at = |x: f32, y: f32| ship(ShipKind::Frigate, Vec2::new(x, y), 0.0);
        assert_eq!(own.side_to(at(0.0, 10.0).place), Some(Side::Starboard));
        assert_eq!(own.side_to(at(0.0, -10.0).place), Some(Side::Port));
        assert_eq!(own.side_to(at(9.0, 10.0).place), Some(Side::Starboard));
        for other in [at(10.0, 0.0), at(-10.0, 0.0), at(11.0, 9.0)] {
            assert_eq!(own.side_to(other.place), None);
            assert!(guns(&own, &other, false).is_empty());
        }
    }

    #[test]
    fn half_of_the_cannons_are_on_each_side() {
        let own = ship(ShipKind::LargeWarship, Vec2::ZERO, EAST);
        let at = |y: f32| ship(ShipKind::Frigate, Vec2::new(0.0, y), 0.0);
        assert_eq!(guns(&own, &at(20.0), false), Cannons::new(15, 20, 10));
        // Only medium cannons shoot that far.
        assert_eq!(guns(&own, &at(25.0), false), Cannons::new(0, 20, 0));
        assert!(guns(&own, &at(31.0), false).is_empty());
        let odd = Vessel {
            cannons: Cannons::new(3, 0, 0),
            ..own
        };
        assert_eq!(guns(&odd, &at(5.0), false).light, 2);
        assert_eq!(guns(&odd, &at(-5.0), true).light, 1);
        assert_eq!((own.range(), odd.range()), (Some(30.0), Some(20.0)));
        // Nothing is left for them.
        let empty = Vessel { rounds: 0, ..own };
        assert!(empty.range().is_none() && guns(&empty, &at(5.0), false).is_empty());
    }

    #[test]
    fn half_a_hull_is_half_a_ship() {
        let other = ship(ShipKind::Frigate, Vec2::new(0.0, 10.0), 0.0);
        let own = |hull| Vessel {
            hull,
            ..ship(ShipKind::MediumWarship, Vec2::ZERO, EAST)
        };
        assert_eq!(guns(&own(46), &other, false), Cannons::new(10, 10, 4));
        assert_eq!(guns(&own(45), &other, false), Cannons::new(5, 5, 2));
    }

    #[test]
    fn shots_along_the_whole_ship_are_twice_as_bad() {
        let own = ship(ShipKind::MediumWarship, Vec2::ZERO, EAST);
        let place = Vec2::new(0.0, 15.0);
        let [beside, ahead] = [EAST, 0.0].map(|it| ship(ShipKind::LargeWarship, place, it));
        let salvo = Salvo {
            guns: guns(&own, &beside, false),
            from: own.place,
            is_on_land: false,
        };
        assert!(!salvo.rakes(&beside) && salvo.rakes(&ahead));
        // 10 light, 10 medium and 4 heavy cannons, and a quarter of them hits.
        assert_eq!(salvo.usually(&beside), (6, 17));
        assert_eq!(salvo.usually(&ahead), (13, 33));
        let mean = |other: &Vessel| {
            let mut dice = Dice::new();
            let all = (0..4_000).map(|_| salvo.shoot(other, &mut dice));
            all.sum::<u32>() as f32 / 4_000.0
        };
        let [side, bow] = [mean(&beside), mean(&ahead)];
        assert!((10.5..12.5).contains(&side), "{side}");
        assert!((21.0..25.0).contains(&bow), "{bow}");
        // Nobody loses more than there is.
        let wreck = Vessel { hull: 1, ..ahead };
        assert_eq!(salvo.usually(&wreck), (1, 1));
        assert!(salvo.shoot(&wreck, &mut Dice::new()) <= 1);
    }

    #[test]
    fn forts_hit_more_often() {
        let other = ship(ShipKind::LargeWarship, Vec2::new(0.0, 15.0), EAST);
        let usually = |is_on_land| {
            let salvo = Salvo {
                guns: Cannons::new(16, 12, 4),
                from: Vec2::ZERO,
                is_on_land,
            };
            salvo.usually(&other)
        };
        assert_eq!((usually(false), usually(true)), ((8, 20), (12, 32)));
    }

    #[test]
    fn ships_damage_walls_half_as_much_as_artillery() {
        let state = SavedFort::default();
        let fort = |size| Stronghold {
            size,
            state: &state,
            troops: Vec::new(),
        };
        // One side of a large warship.
        let guns = Cannons::new(15, 20, 10);
        let (blows, damage) = bombard(&fort(BuildingSize::Medium), guns);
        assert_eq!((blows.len(), damage), (3, 58));
        assert_eq!(blows.iter().map(|it| it.0).sum::<u32>(), 450);
        assert!(bombard(&fort(BuildingSize::Large), guns).1 < 32);
        assert_eq!(bombard(&fort(BuildingSize::Small), Cannons::default()).1, 0);
    }
}
