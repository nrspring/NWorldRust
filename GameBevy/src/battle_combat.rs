//! What comes of an attack in a battle on land. Everybody in both units has one chance to kill
//! somebody. How good it is depends on what they are, and on what protects the others. Those who
//! are attacked have a slightly better one hand-to-hand.
//!
//! Cavalry that attacks people on foot in the open charges them: it kills a lot more of them, and
//! only a few get to strike back. If they attack the cavalry there, it charges back, which isn't quite
//! as bad. Behind earthworks or in the woods, they are safe from both.
//!
//! If that was all, luck would make no difference among a thousand people, and the larger unit
//! would always win. So each side also has some luck as a whole, good or bad, in every attack.
//!
//! Muskets don't shoot very far, but cannons do. Every shot takes one of the rounds that a unit has
//! brought along (`ammunition.rs`). Those who are shot at shoot back if they can, which takes one
//! too. Whoever has none left can only fight hand-to-hand.

use bevy::math::Vec2;

use crate::{ammunition::CREW, ids, troops::TroopKind, units::Means};

/// How far away an enemy can be who is attacked hand-to-hand, from middle to middle, in map pixels.
pub const ARM: f32 = 4.0;

/// How much better the chances of those are who are attacked hand-to-hand.
pub const DEFENSE: f32 = 1.2;

/// How much of the chances is left against heavy armor, against those behind earthworks, for
/// riders in front of the stakes of these, and for shots into the woods.
const ARMOR: f32 = 0.5;
const EARTHWORKS: f32 = 0.5;
const STAKES: f32 = 0.5;
const WOODS: f32 = 0.75;

/// How much better the chances of riders are who charge, and how much is left of those of the
/// others then. No more of these can strike back than there are riders.
const CHARGE: f32 = 2.0;
const RIDDEN_DOWN: f32 = 0.5;

/// The same if people on foot attack riders in the open.
const COUNTER: f32 = 1.5;
const ON_FOOT: f32 = 0.75;

/// How much better or worse all chances of a side can be, compared to how they usually are. In half
/// of all attacks, the difference is less than half of that.
pub const LUCK: f32 = 0.9;

/// What somebody shoots with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weapon {
    Musket,
    Cannon,
}

impl Weapon {
    /// Cavalry only has sabres.
    pub fn of(kind: TroopKind) -> Option<Self> {
        match kind {
            TroopKind::Militia | TroopKind::Troops => Some(Self::Musket),
            _ if kind.is_artillery() => Some(Self::Cannon),
            _ => None,
        }
    }
}

/// How far somebody can shoot, in map pixels, and how good the chance of each of them is to kill
/// somebody that way. When a battle begins, the front rows are about 48 of them apart.
fn gun(kind: TroopKind) -> Option<(f32, f32)> {
    match kind {
        TroopKind::Militia => Some((8.0, 0.07)),
        TroopKind::Troops => Some((8.0, 0.12)),
        TroopKind::LightArtillery => Some((20.0, 0.18)),
        TroopKind::Artillery => Some((30.0, 0.18)),
        TroopKind::HeavyArtillery => Some((20.0, 0.40)),
        TroopKind::LightCavalry | TroopKind::HeavyCavalry => None,
    }
}

pub fn shot(kind: TroopKind) -> Option<f32> {
    gun(kind).map(|it| it.0)
}

/// How good the chance of each of them is to kill somebody hand-to-hand.
pub fn blow(kind: TroopKind) -> f32 {
    match kind {
        TroopKind::Militia => 0.10,
        TroopKind::Troops => 0.20,
        TroopKind::LightArtillery | TroopKind::Artillery | TroopKind::HeavyArtillery => 0.06,
        TroopKind::LightCavalry => 0.25,
        TroopKind::HeavyCavalry => 0.35,
    }
}

fn is_rider(kind: TroopKind) -> bool {
    kind.means() == Means::Horse
}

/// A unit in a fight.
#[derive(Clone, Copy, Debug)]
pub struct Fighter {
    pub kind: TroopKind,
    pub members: u32,
    pub place: Vec2,
    /// How many rounds they have left.
    pub volleys: u32,
    /// How many cannons they have, if they don't have as many as they can use.
    pub cannons: Option<u32>,
    pub is_entrenched: bool,
    pub is_in_woods: bool,
}

impl Fighter {
    /// How far away somebody can be whom they can attack.
    pub fn reach(&self) -> f32 {
        let shot = shot(self.kind).filter(|_| self.volleys > 0);
        shot.map_or(ARM, |it| it.max(ARM))
    }

    /// What they shoot with if there is a fight with these others, if they do.
    pub fn shoots_at(&self, other: &Self) -> Option<Weapon> {
        let distance = self.place.distance(other.place);
        let is_far = distance > ARM && distance <= self.reach();
        Weapon::of(self.kind).filter(|_| is_far)
    }

    /// Whether they are riders who can charge these others.
    fn charges(&self, other: &Self) -> bool {
        let is_open = !other.is_entrenched && !other.is_in_woods;
        is_rider(self.kind) && !is_rider(other.kind) && is_open
    }

    /// How many of them can do something in a fight.
    fn strikers(&self, other: &Self, is_defending: bool) -> u32 {
        if self.shoots_at(other).is_some() {
            return self.shooters();
        }
        match is_defending && other.charges(self) {
            true => self.members.min(other.members),
            false => self.members,
        }
    }

    /// How good the chance of each of them is to kill somebody of the others.
    fn chance(&self, other: &Self, is_defending: bool) -> f32 {
        let distance = self.place.distance(other.place);
        if distance > self.reach() {
            return 0.0;
        }
        let is_shot = distance > ARM;
        let mut chance = match gun(self.kind) {
            Some((_, chance)) if is_shot => chance,
            _ => blow(self.kind),
        };
        // Nobody has an advantage from afar.
        if is_defending && !is_shot {
            chance *= DEFENSE;
        }
        if !is_shot {
            chance *= match is_defending {
                false if self.charges(other) => CHARGE,
                true if other.charges(self) => RIDDEN_DOWN,
                false if other.charges(self) => ON_FOOT,
                true if self.charges(other) => COUNTER,
                _ => 1.0,
            };
        }
        chance * self.against(other, is_shot)
    }

    /// How much of their chances is left because of what protects the others.
    pub fn against(&self, other: &Self, is_shot: bool) -> f32 {
        let mut share = 1.0;
        if other.kind == TroopKind::HeavyCavalry {
            share *= ARMOR;
        }
        if other.is_entrenched {
            share *= EARTHWORKS;
            if is_rider(self.kind) && !is_shot {
                share *= STAKES;
            }
        }
        if other.is_in_woods && is_shot {
            share *= WOODS;
        }
        share
    }

    pub fn is_rider(&self) -> bool {
        is_rider(self.kind)
    }

    /// How far they can shoot now, if they can.
    pub fn range(&self) -> Option<f32> {
        shot(self.kind).filter(|_| self.volleys > 0 && self.cannons != Some(0))
    }

    /// How many of them shoot. Each cannon only keeps its crew busy.
    pub fn shooters(&self) -> u32 {
        let crews = self.cannons.map(|it| it * CREW);
        crews.map_or(self.members, |it| it.min(self.members))
    }

    /// How good the chance of each of them is to kill somebody in the open with a shot, and the
    /// same for these others, however close they are.
    pub fn gun_chance(&self) -> f32 {
        gun(self.kind).map_or(0.0, |it| it.1)
    }

    pub fn shot_chance(&self, other: &Self) -> f32 {
        self.gun_chance() * self.against(other, true)
    }
}

/// How many of so many people are killed by all who have a chance to do that. Each of them comes with
/// how good it is. They share their luck.
pub fn roll(blows: &[(u32, f32)], people: u32, dice: &mut Dice) -> u32 {
    let luck = 1.0 + LUCK * (2.0 * dice.roll() - 1.0);
    let hits = blows.iter().map(|(strikers, chance)| {
        let hits = (0..*strikers).filter(|_| dice.roll() < luck * chance);
        hits.count() as u32
    });
    people.min(hits.sum())
}

/// How many that is in half of all cases, from the fewest to the most.
pub fn usually(blows: &[(u32, f32)], people: u32) -> (u32, u32) {
    let middle: f32 = blows.iter().map(|it| it.0 as f32 * it.1).sum();
    let [least, most] = [-0.5, 0.5].map(|it| {
        let hits = middle * (1.0 + it * LUCK);
        people.min(hits.round() as u32)
    });
    (least, most)
}

/// How many are killed on each side if the first one attacks the other. Both strike at the same
/// time.
pub fn fight([own, other]: [&Fighter; 2], dice: &mut Dice) -> [u32; 2] {
    let mut kills = |from: &Fighter, to: &Fighter, is_defending: bool| {
        let blow = (
            from.strikers(to, is_defending),
            from.chance(to, is_defending),
        );
        roll(&[blow], to.members, dice)
    };
    let killed = kills(own, other, false);
    [kills(other, own, true), killed]
}

/// How many that is in half of all fights, from the fewest to the most.
pub fn forecast([own, other]: [&Fighter; 2]) -> [(u32, u32); 2] {
    let usual = |from: &Fighter, to: &Fighter, is_defending: bool| {
        let blow = (
            from.strikers(to, is_defending),
            from.chance(to, is_defending),
        );
        usually(&[blow], to.members)
    };
    [usual(other, own, true), usual(own, other, false)]
}

/// Random numbers. This is SplitMix64.
pub struct Dice(u64);

impl Dice {
    pub fn new() -> Self {
        Self(u64::from(ids::random()) << 32 | u64::from(ids::random()))
    }

    /// From 0 to 1, but never 1.
    pub fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut it = self.0;
        it = (it ^ (it >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        it = (it ^ (it >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        it ^= it >> 31;
        (it >> 40) as f32 / (1 << 24) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fighter(kind: TroopKind, members: u32, x: f32) -> Fighter {
        Fighter {
            kind,
            members,
            place: Vec2::new(x, 0.0),
            volleys: 6,
            cannons: None,
            is_entrenched: false,
            is_in_woods: false,
        }
    }

    #[test]
    fn a_larger_unit_usually_wins_but_not_always() {
        let mut dice = Dice(1);
        let mut wins = 0;
        for _ in 0..1_000 {
            let mut large = fighter(TroopKind::Troops, 1_000, 0.0);
            let mut small = fighter(TroopKind::Troops, 800, 2.0);
            // They attack in turns until nobody is left on one side.
            while large.members > 0 && small.members > 0 {
                let [a, b] = fight([&large, &small], &mut dice);
                (large.members, small.members) = (large.members - a, small.members - b);
                let [b, a] = fight([&small, &large], &mut dice);
                (large.members, small.members) = (large.members - a, small.members - b);
            }
            wins += u32::from(large.members > 0);
        }
        println!("{wins}");
        assert!((750..950).contains(&wins), "{wins}");
    }

    #[test]
    fn those_who_are_attacked_have_a_small_advantage() {
        let [own, other] = [0.0, 2.0].map(|it| fighter(TroopKind::Militia, 1_000, it));
        let mut dice = Dice(2);
        let mut lost = [0, 0];
        for _ in 0..500 {
            let now = fight([&own, &other], &mut dice);
            lost = [lost[0] + now[0], lost[1] + now[1]];
        }
        let share = lost[0] as f32 / lost[1] as f32;
        assert!((1.1..1.3).contains(&share), "{share}");
    }

    #[test]
    fn what_protects_somebody_makes_a_difference() {
        let chance = |from: &Fighter, to: &Fighter| from.chance(to, false);
        let cannons = fighter(TroopKind::LightArtillery, 100, 0.0);
        let mut target = fighter(TroopKind::Militia, 100, 15.0);
        let open = chance(&cannons, &target);
        target.is_in_woods = true;
        assert_eq!(chance(&cannons, &target), WOODS * open);
        target.is_entrenched = true;
        assert_eq!(chance(&cannons, &target), WOODS * EARTHWORKS * open);

        // Hand-to-hand, woods don't help. The stakes are only for riders.
        target.place.x = 2.0;
        target.is_in_woods = false;
        let share = |kind: TroopKind| {
            let own = fighter(kind, 100, 0.0);
            chance(&own, &target) / blow(kind)
        };
        assert_eq!(share(TroopKind::Troops), EARTHWORKS);
        assert_eq!(share(TroopKind::LightCavalry), EARTHWORKS * STAKES);
        let riders = fighter(TroopKind::LightCavalry, 100, 0.0);
        let heavy = fighter(TroopKind::HeavyCavalry, 100, 2.0);
        assert_eq!(
            chance(&riders, &heavy),
            ARMOR * blow(TroopKind::LightCavalry)
        );
    }

    #[test]
    fn cavalry_rides_down_people_in_the_open() {
        // How many are usually lost: those who attack, and the others.
        let usual = |own: &Fighter, other: &Fighter| {
            forecast([own, other]).map(|(least, most)| (least + most) / 2)
        };
        let riders = fighter(TroopKind::LightCavalry, 300, 0.0);
        let mut troops = fighter(TroopKind::Troops, 1_000, 2.0);
        assert_eq!(usual(&riders, &troops), [36, 150]);
        // Heavy cavalry is even worse.
        let half = |kind| fighter(kind, 500, 0.0);
        let [own, others] = [TroopKind::HeavyCavalry, TroopKind::Troops].map(half);
        let [lost, killed] = usual(&own, &others);
        assert!(killed > 4 * lost, "{killed} {lost}");

        // On foot, it is no good idea to attack them there, but not as bad as being attacked.
        let equal = [TroopKind::Troops, TroopKind::LightCavalry].map(half);
        assert_eq!(usual(&equal[0], &equal[1]), [225, 75]);
        assert_eq!(usual(&equal[1], &equal[0]), [60, 250]);
        let from_cover = Fighter {
            is_in_woods: true,
            ..equal[0]
        };
        assert_eq!(usual(&from_cover, &equal[1]), [150, 100]);
        // Shots have nothing to do with that.
        let mut cannons = half(TroopKind::LightArtillery);
        cannons.place.x = 15.0;
        assert_eq!(usual(&cannons, &equal[1]), [0, 90]);
        // Neither earthworks nor woods are good for a charge.
        troops.is_in_woods = true;
        let [lost, killed] = usual(&riders, &troops);
        assert!(lost > 2 * killed, "{lost} {killed}");
        (troops.is_in_woods, troops.is_entrenched) = (false, true);
        let [lost, killed] = usual(&riders, &troops);
        assert!(lost > 10 * killed, "{lost} {killed}");
    }

    #[test]
    fn cannons_shoot_farther_than_muskets() {
        let mut dice = Dice(3);
        let cannons = fighter(TroopKind::Artillery, 1_000, 0.0);
        let troops = fighter(TroopKind::Troops, 1_000, 25.0);
        let [own, others] = fight([&cannons, &troops], &mut dice);
        assert!(own == 0 && others > 0);
        assert_eq!(fight([&troops, &cannons], &mut dice)[1], 0);
        // Others who can shoot as far shoot back.
        let others = fighter(TroopKind::Artillery, 1_000, 25.0);
        assert!(fight([&cannons, &others], &mut dice)[0] > 0);
        let [own, killed] = forecast([&cannons, &others]);
        assert_eq!(own, killed);
        let short = fighter(TroopKind::LightArtillery, 1_000, 25.0);
        assert_eq!(fight([&cannons, &short], &mut dice)[0], 0);
        // Without ammunition, they can do nothing.
        let empty = Fighter {
            volleys: 0,
            ..cannons
        };
        assert_eq!(forecast([&empty, &troops]), [(0, 0); 2]);
        // With half of the cannons, they kill half as many, but not hand-to-hand.
        let half = Fighter {
            cannons: Some(50),
            ..cannons
        };
        let killed = |own: &Fighter, x: f32| {
            let others = fighter(TroopKind::Troops, 1_000, x);
            forecast([own, &others])[1].1
        };
        assert!(killed(&cannons, 25.0).abs_diff(2 * killed(&half, 25.0)) <= 1);
        assert_eq!(killed(&cannons, 2.0), killed(&half, 2.0));
        // Muskets are only good for a short distance, but heavy cannons are worse for the others
        // than all of them.
        let near = |kind| fighter(kind, 100, 32.0);
        let killed = |kind| forecast([&near(kind), &troops])[1].0;
        assert_eq!(
            near(TroopKind::Militia).shoots_at(&troops),
            Some(Weapon::Musket)
        );
        assert_eq!(near(TroopKind::HeavyCavalry).shoots_at(&troops), None);
        assert!(killed(TroopKind::Militia) < killed(TroopKind::Troops));
        assert!(killed(TroopKind::Troops) < killed(TroopKind::LightArtillery));
        assert!(2 * killed(TroopKind::LightArtillery) < killed(TroopKind::HeavyArtillery));
        // Nobody kills more than there are.
        let few = fighter(TroopKind::Militia, 3, 2.0);
        assert!(fight([&cannons, &few], &mut dice)[1] <= 3);
        assert!(forecast([&cannons, &few])[1].1 <= 3);
    }
}
