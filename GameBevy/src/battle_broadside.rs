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

use std::f32::consts::{FRAC_PI_4, FRAC_PI_6};

use bevy::math::Vec2;

use crate::{
    arming::{Cannons, Gun},
    battle_combat::{Dice, LUCK, shot},
    battle_forts::gunners,
    ships::ShipKind,
};

/// How far to both sides of its beam a ship can shoot, and how close to the line from its bow to its
/// stern somebody has to be for a shot along the whole ship, as angles.
const ARC: f32 = FRAC_PI_4;
const RAKE: f32 = FRAC_PI_6;

/// How good the chance of each cannon is to hit, and how much worse such a shot is for the others.
const HIT: f32 = 0.25;
const RAKED: u32 = 2;

impl Gun {
    /// How far it shoots, in map pixels. That is as far as on land.
    fn range(self) -> f32 {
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

    /// The side on which another ship is, if it isn't ahead or behind.
    pub fn side_of(&self, other: &Self) -> Option<Side> {
        let offset = other.place - self.place;
        let side = match ahead(self.heading).perp_dot(offset) >= 0.0 {
            true => Side::Starboard,
            false => Side::Port,
        };
        is_abeam(self.heading, offset).then_some(side)
    }

    /// The cannons that can hit another ship. If their number is odd, the side that shoots second
    /// has one less than the other.
    pub fn guns_for(&self, other: &Self, is_second: bool) -> Cannons {
        let distance = self.place.distance(other.place);
        if self.rounds == 0 || self.side_of(other).is_none() {
            return Cannons::default();
        }
        map(self.working(), |gun, count| match distance <= gun.range() {
            true if is_second => count / 2,
            true => count.div_ceil(2),
            false => 0,
        })
    }

    pub fn can_hit(&self, other: &Self) -> bool {
        !self.guns_for(other, false).is_empty()
    }

    /// Whether the shots go through the whole length of another ship.
    pub fn rakes(&self, other: &Self) -> bool {
        let way = (self.place - other.place).normalize_or_zero();
        way.dot(ahead(other.heading)).abs() >= RAKE.cos()
    }

    fn times(&self, other: &Self) -> u32 {
        if self.rakes(other) { RAKED } else { 1 }
    }

    /// How much damage these cannons do to another ship.
    pub fn shoot(&self, other: &Self, guns: Cannons, dice: &mut Dice) -> u32 {
        let luck = 1.0 + LUCK * (2.0 * dice.roll() - 1.0);
        let damage = Gun::ALL.map(|gun| {
            let hits = (0..guns.of(gun)).filter(|_| dice.roll() < luck * HIT);
            hits.count() as u32 * gun.damage()
        });
        other
            .hull
            .min(self.times(other) * damage.iter().sum::<u32>())
    }

    /// How much that is in half of all cases, from the least to the most.
    pub fn usually(&self, other: &Self, guns: Cannons) -> (u32, u32) {
        let damage = Gun::ALL.map(|it| guns.of(it) * it.damage());
        let middle = HIT * (self.times(other) * damage.iter().sum::<u32>()) as f32;
        let [least, most] = [-0.5, 0.5].map(|it| {
            let damage = middle * (1.0 + it * LUCK);
            other.hull.min(damage.round() as u32)
        });
        (least, most)
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;

    const EAST: f32 = PI / 2.0;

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
        assert_eq!(own.side_of(&at(0.0, 10.0)), Some(Side::Starboard));
        assert_eq!(own.side_of(&at(0.0, -10.0)), Some(Side::Port));
        assert_eq!(own.side_of(&at(9.0, 10.0)), Some(Side::Starboard));
        for other in [at(10.0, 0.0), at(-10.0, 0.0), at(11.0, 9.0)] {
            assert_eq!(own.side_of(&other), None);
            assert!(!own.can_hit(&other));
        }
    }

    #[test]
    fn half_of_the_cannons_are_on_each_side() {
        let own = ship(ShipKind::LargeWarship, Vec2::ZERO, EAST);
        let at = |y: f32| ship(ShipKind::Frigate, Vec2::new(0.0, y), 0.0);
        assert_eq!(own.guns_for(&at(20.0), false), Cannons::new(15, 20, 10));
        // Only medium cannons shoot that far.
        assert_eq!(own.guns_for(&at(25.0), false), Cannons::new(0, 20, 0));
        assert!(own.guns_for(&at(31.0), false).is_empty());
        let odd = Vessel {
            cannons: Cannons::new(3, 0, 0),
            ..own
        };
        assert_eq!(odd.guns_for(&at(5.0), false).light, 2);
        assert_eq!(odd.guns_for(&at(-5.0), true).light, 1);
        assert_eq!((own.range(), odd.range()), (Some(30.0), Some(20.0)));
        // Nothing is left for them.
        let empty = Vessel { rounds: 0, ..own };
        assert!(empty.range().is_none() && !empty.can_hit(&at(5.0)));
    }

    #[test]
    fn half_a_hull_is_half_a_ship() {
        let other = ship(ShipKind::Frigate, Vec2::new(0.0, 10.0), 0.0);
        let own = |hull| Vessel {
            hull,
            ..ship(ShipKind::MediumWarship, Vec2::ZERO, EAST)
        };
        assert_eq!(own(46).guns_for(&other, false), Cannons::new(10, 10, 4));
        assert_eq!(own(45).guns_for(&other, false), Cannons::new(5, 5, 2));
    }

    #[test]
    fn shots_along_the_whole_ship_are_twice_as_bad() {
        let own = ship(ShipKind::MediumWarship, Vec2::ZERO, EAST);
        let place = Vec2::new(0.0, 15.0);
        let [beside, ahead] = [EAST, 0.0].map(|it| ship(ShipKind::LargeWarship, place, it));
        assert!(!own.rakes(&beside) && own.rakes(&ahead));
        let guns = own.guns_for(&beside, false);
        // 10 light, 10 medium and 4 heavy cannons, and a quarter of them hits.
        assert_eq!(own.usually(&beside, guns), (6, 17));
        assert_eq!(own.usually(&ahead, guns), (13, 33));
        let mean = |other: &Vessel| {
            let mut dice = Dice::new();
            let all = (0..4_000).map(|_| own.shoot(other, guns, &mut dice));
            all.sum::<u32>() as f32 / 4_000.0
        };
        let [side, bow] = [mean(&beside), mean(&ahead)];
        assert!((10.5..12.5).contains(&side), "{side}");
        assert!((21.0..25.0).contains(&bow), "{bow}");
        // Nobody loses more than there is.
        let wreck = Vessel { hull: 1, ..ahead };
        assert_eq!(own.usually(&wreck, guns), (1, 1));
        assert!(own.shoot(&wreck, guns, &mut Dice::new()) <= 1);
    }
}
