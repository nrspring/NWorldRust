//! Forts in a battle on land. A fort with a garrison fights like a single large unit that can't
//! move: in one attack, it uses everything that reaches the target. Those are its own cannons, as
//! long as there are people to serve them and ammunition in its store, and the muskets of everybody
//! inside. Artillery can't use the cannons that it has brought along in there. Somebody has to move
//! them to the fort before the battle (`fort_store.rs`).
//!
//! Its walls protect the garrison. Only cannons damage them. That is the same as the wear of the
//! building (`wear.rs`), so an old fort is weaker, and everything stays as it is until somebody
//! repairs it. As soon as nothing is left of them, there is a breach: the garrison is as safe as behind
//! earthworks then, and only half of the fort's cannons can be used. Nobody attacks walls on
//! horseback.
//!
//! A fort on the shore fights against the ships in front of it, with nothing but cannons
//! (`battle_broadside.rs`). Nobody marches out then.
//!
//! The units inside can march out, a few in each turn (`battle_turns.rs`). If nobody inside is left,
//! or if they surrender, the fort has fallen. What comes of that is in `battle_saves.rs`.

use serde::{Deserialize, Serialize};

use crate::{
    ammunition::CREW,
    arming::{Cannons, Gun},
    battle_combat::{ARM, DEFENSE, Fighter, Weapon, blow, shot},
    day::BuildingSize,
    ids::CountryId,
    stock::Stock,
    troops::TroopKind,
    wear::Wear,
};

/// How far a fort reaches from its middle to the sides in a battle, in map pixels. Distances to it
/// are to its walls.
pub const GIRTH: f32 = 2.7;

/// How many units can march out in a turn.
pub const GATE: u32 = 2;

/// How much of the chances is left against those behind walls, and after a breach.
const WALLS: f32 = 0.25;
const BREACH: f32 = 0.5;

/// When only this much is left of the walls, in percent, everybody can see that.
pub const BATTERED: u32 = 50;

/// How a fort is in a battle.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedFort {
    /// The same as for the building.
    pub worn: u32,
    #[serde(default, skip_serializing_if = "Stock::is_nothing")]
    pub store: Stock,
    /// How many units have marched out in this turn.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub marched: u32,
    /// The country that has attacked it last. If it falls, they get it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attacker: Option<CountryId>,
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

impl SavedFort {
    /// How much is left of its walls, in percent.
    pub fn walls(&self) -> u32 {
        Wear::of_building(self.worn).condition()
    }

    pub fn is_breached(&self) -> bool {
        self.walls() == 0
    }
}

/// The troops that shoot as those with cannons of this size do.
pub fn gunners(gun: Gun) -> TroopKind {
    match gun {
        Gun::Light => TroopKind::LightArtillery,
        Gun::Medium => TroopKind::Artillery,
        Gun::Heavy => TroopKind::HeavyArtillery,
    }
}

/// So many people, and how good the chance of each of them is to kill somebody.
pub type Blows = Vec<(u32, f32)>;

/// A fort with everybody inside.
pub struct Stronghold<'a> {
    pub size: BuildingSize,
    pub state: &'a SavedFort,
    pub troops: Vec<Fighter>,
}

/// What a fort can do to somebody who is this far away.
#[derive(Default)]
pub struct Volley {
    pub blows: Blows,
    /// Which of the troops shoot, by their number.
    pub shooters: Vec<usize>,
    /// How many of the fort's own cannons shoot, and what is in the store after that.
    pub cannons: u32,
    pub store: Stock,
}

/// The cannons that a fort shoots with at a ship.
#[derive(Default)]
pub struct Barrage {
    pub guns: Cannons,
    /// What is in the store after that.
    pub store: Stock,
}

/// What somebody can do to a fort.
#[derive(Default)]
pub struct Assault {
    pub blows: Blows,
    /// What they shoot with. Otherwise, they storm it.
    pub weapon: Option<Weapon>,
    /// How much older the fort is after that.
    pub damage: u32,
}

impl Assault {
    pub fn is_possible(&self) -> bool {
        !self.blows.is_empty()
    }
}

impl Stronghold<'_> {
    pub fn people(&self) -> u32 {
        self.troops.iter().map(|it| it.members).sum()
    }

    /// The cannons of the fort that somebody can serve, the largest ones first.
    pub fn manned(&self) -> impl Iterator<Item = (Gun, u32)> {
        let mut crews = self.people() / CREW;
        Gun::ALL.into_iter().rev().map(move |gun| {
            let all = self.state.store.cannons_of(gun) as u32;
            let all = match self.state.is_breached() {
                true => all.div_ceil(2),
                false => all,
            };
            let manned = all.min(crews);
            crews -= manned;
            (gun, manned)
        })
    }

    /// How far it can shoot, from its walls.
    pub fn reach(&self) -> Option<f32> {
        let store = self.state.store;
        let cannons = self.manned().filter(|(gun, count)| {
            let shot = gun.shot();
            let has_enough =
                store.gunpowder >= shot.gunpowder && store.cannon_balls >= shot.cannon_balls;
            *count > 0 && has_enough
        });
        let cannons = cannons.filter_map(|(gun, _)| shot(gunners(gun)));
        let troops = self.troops.iter().filter(|it| !it.kind.is_artillery());
        let troops = troops.filter_map(Fighter::range);
        cannons.chain(troops).reduce(f32::max)
    }

    /// The same for what it has against ships, where muskets are of no use.
    pub fn gun_reach(&self) -> Option<f32> {
        let guns = self.barrage(0.0).guns;
        let guns = Gun::ALL.into_iter().filter(|it| guns.of(*it) > 0);
        guns.map(Gun::range).reduce(f32::max)
    }

    /// All cannons shoot at a ship that is this far from the walls.
    pub fn barrage(&self, distance: f32) -> Barrage {
        let mut barrage = Barrage {
            store: self.state.store,
            ..Barrage::default()
        };
        let guns = self.manned().filter(|it| it.0.range() >= distance);
        for (gun, count) in guns {
            let paid = pay(&mut barrage.store, gun, count);
            barrage.guns = barrage.guns.plus(Cannons::only(gun, paid));
        }
        barrage
    }

    /// Everything shoots at somebody who is this far from the walls.
    pub fn volley(&self, target: &Fighter, distance: f32) -> Volley {
        let mut volley = Volley {
            store: self.state.store,
            ..Volley::default()
        };
        for (gun, count) in self.manned() {
            let crew = Fighter {
                kind: gunners(gun),
                ..*target
            };
            if shot(crew.kind).is_none_or(|it| it < distance) {
                continue;
            }
            let paid = pay(&mut volley.store, gun, count);
            if paid > 0 {
                volley.cannons += paid;
                volley.blows.push((paid * CREW, crew.shot_chance(target)));
            }
        }
        for (number, troop) in self.troops.iter().enumerate() {
            let has_muskets = !troop.kind.is_artillery() && troop.members > 0;
            if has_muskets && troop.range().is_some_and(|it| it >= distance) {
                volley.shooters.push(number);
                let blow = (troop.shooters(), troop.shot_chance(target));
                volley.blows.push(blow);
            }
        }
        volley
    }

    /// What those inside do to somebody who storms the fort.
    pub fn defend(&self, attacker: &Fighter) -> Blows {
        let troops = self.troops.iter().filter(|it| it.members > 0);
        let chance = |it: &Fighter| DEFENSE * blow(it.kind) * it.against(attacker, false);
        troops.map(|it| (it.members, chance(it))).collect()
    }

    /// What somebody who is this far from the walls can do to the fort. Cannons never storm it as
    /// long as they can shoot.
    pub fn assault(&self, own: &Fighter, distance: f32) -> Assault {
        let weapon = Weapon::of(own.kind);
        let can_shoot = own.range().is_some_and(|it| it >= distance);
        let weapon = weapon.filter(|it| can_shoot && (distance > ARM || *it == Weapon::Cannon));
        if own.is_rider() || weapon.is_none() && distance > ARM {
            return Assault::default();
        }
        let cover = match self.state.is_breached() {
            true => BREACH,
            false => WALLS,
        };
        let blow = match weapon {
            Some(_) => (own.shooters(), cover * own.gun_chance()),
            None => (own.members, cover * blow(own.kind)),
        };
        let each = match own.kind.gun() {
            Some(Gun::Light) => 1,
            Some(Gun::Medium) => 2,
            Some(Gun::Heavy) => 6,
            None => 0,
        };
        let damage = match weapon {
            Some(Weapon::Cannon) => each * own.shooters().div_ceil(CREW),
            _ => 0,
        };
        Assault {
            blows: vec![blow],
            weapon,
            damage: match self.size {
                BuildingSize::Large => damage.div_ceil(2),
                BuildingSize::Small | BuildingSize::Medium => damage,
            },
        }
    }
}

/// Takes what so many cannons need for a shot out of the store. The result is for how many of them
/// there is enough.
fn pay(store: &mut Stock, gun: Gun, count: u32) -> u32 {
    let once = gun.shot();
    let paid = (0..count).take_while(|_| store.pay(&once, "The fort").is_ok());
    paid.count() as u32
}

/// Shares so many killed among the units inside, by how many people each of them has.
pub fn share_losses(killed: u32, members: &[u32]) -> Vec<u32> {
    let all: u64 = members.iter().map(|it| u64::from(*it)).sum();
    let killed = u64::from(killed).min(all);
    let (mut before, mut done) = (0, 0);
    let each = members.iter().map(|it| {
        before += u64::from(*it);
        let until = killed * before / all.max(1);
        let lost = until - done;
        done = until;
        lost as u32
    });
    each.collect()
}

#[cfg(test)]
mod tests {
    use bevy::math::Vec2;

    use super::*;
    use crate::fort_store::most;

    fn fighter(kind: TroopKind, members: u32) -> Fighter {
        Fighter {
            kind,
            members,
            place: Vec2::ZERO,
            volleys: 6,
            cannons: None,
            is_entrenched: false,
            is_in_woods: false,
        }
    }

    fn expected(blows: &Blows) -> f32 {
        blows.iter().map(|it| it.0 as f32 * it.1).sum()
    }

    fn full(size: BuildingSize) -> SavedFort {
        SavedFort {
            store: most(size),
            ..SavedFort::default()
        }
    }

    #[test]
    fn its_cannons_need_people_and_ammunition() {
        let target = fighter(TroopKind::Troops, 1_000);
        let kills = |size, people, change: fn(&mut SavedFort)| {
            let mut state = full(size);
            change(&mut state);
            let fort = Stronghold {
                size,
                state: &state,
                // Without any ammunition, only the cannons of the fort shoot.
                troops: vec![Fighter {
                    volleys: 0,
                    ..fighter(TroopKind::Troops, people)
                }],
            };
            let volley = fort.volley(&target, 15.0);
            (volley.cannons, expected(&volley.blows).round())
        };
        let same = |_: &mut SavedFort| {};
        assert_eq!(kills(BuildingSize::Medium, 1_000, same), (32, 66.0));
        assert_eq!(kills(BuildingSize::Large, 1_000, same), (60, 134.0));
        // The largest ones come first.
        assert_eq!(kills(BuildingSize::Medium, 45, same), (4, 16.0));
        assert_eq!(kills(BuildingSize::Medium, 9, same), (0, 0.0));
        let no_powder = |it: &mut SavedFort| it.store.gunpowder = 0;
        assert_eq!(kills(BuildingSize::Medium, 1_000, no_powder), (0, 0.0));
        let few_balls = |it: &mut SavedFort| it.store.cannon_balls = 9;
        assert_eq!(kills(BuildingSize::Medium, 1_000, few_balls).0, 5);
        // After a breach, half of them are left.
        let breached = |it: &mut SavedFort| it.worn = 200;
        assert_eq!(kills(BuildingSize::Medium, 1_000, breached).0, 16);
    }

    #[test]
    fn everything_but_the_cannons_of_the_artillery_shoots() {
        let state = full(BuildingSize::Medium);
        let fort = Stronghold {
            size: BuildingSize::Medium,
            state: &state,
            troops: vec![
                fighter(TroopKind::Troops, 500),
                fighter(TroopKind::Artillery, 200),
                fighter(TroopKind::LightCavalry, 100),
            ],
        };
        let target = fighter(TroopKind::Troops, 1_000);
        let at = |distance| {
            let volley = fort.volley(&target, distance);
            (volley.cannons, volley.shooters)
        };
        assert_eq!(at(3.0), (32, vec![0]));
        assert_eq!(at(15.0), (32, vec![]));
        assert_eq!(at(28.0), (12, vec![]));
        assert_eq!(at(31.0), (0, vec![]));
        assert_eq!(fort.reach(), Some(30.0));
        assert_eq!(fort.barrage(15.0).guns, Cannons::new(16, 12, 4));
        // The artillery only serves those of the fort.
        let empty = SavedFort::default();
        let only = |kind| Stronghold {
            size: BuildingSize::Medium,
            state: &empty,
            troops: vec![fighter(kind, 200)],
        };
        let artillery = only(TroopKind::Artillery);
        assert!(artillery.volley(&target, 3.0).blows.is_empty());
        assert!(artillery.barrage(3.0).guns.is_empty());
        assert_eq!((artillery.reach(), artillery.gun_reach()), (None, None));
        assert_eq!(only(TroopKind::Troops).reach(), Some(8.0));
        // Earthworks help against it.
        let behind = Fighter {
            is_entrenched: true,
            ..target
        };
        let kills = |it: &Fighter| expected(&fort.volley(it, 15.0).blows);
        assert!((kills(&behind) - kills(&target) / 2.0).abs() < 0.01);
    }

    #[test]
    fn walls_protect_the_garrison_until_there_is_a_breach() {
        let kills = |kind, distance, worn| {
            let state = SavedFort {
                worn,
                ..full(BuildingSize::Medium)
            };
            let fort = Stronghold {
                size: BuildingSize::Medium,
                state: &state,
                troops: vec![fighter(TroopKind::Troops, 500)],
            };
            let assault = fort.assault(&fighter(kind, 200), distance);
            (expected(&assault.blows).round(), assault.weapon)
        };
        let troops = TroopKind::Troops;
        assert_eq!(kills(troops, 2.0, 0), (10.0, None));
        assert_eq!(kills(troops, 2.0, 200), (20.0, None));
        assert_eq!(kills(troops, 6.0, 0), (6.0, Some(Weapon::Musket)));
        assert_eq!(kills(troops, 9.0, 0), (0.0, None));
        let heavy = TroopKind::HeavyArtillery;
        assert_eq!(kills(heavy, 2.0, 0), (20.0, Some(Weapon::Cannon)));
        // Nobody rides over a wall, not even after a breach.
        for worn in [0, 200] {
            assert_eq!(kills(TroopKind::HeavyCavalry, 1.0, worn), (0.0, None));
        }
    }

    #[test]
    fn only_cannons_damage_the_walls() {
        let left = |kind, size| {
            let mut state = full(size);
            let fort = Stronghold {
                size,
                state: &state,
                troops: vec![fighter(TroopKind::Troops, 500)],
            };
            let damage = fort.assault(&fighter(kind, 200), 5.0).damage;
            state.worn += damage;
            state.walls()
        };
        let both = |kind| [BuildingSize::Medium, BuildingSize::Large].map(|it| left(kind, it));
        assert_eq!(both(TroopKind::LightArtillery), [90, 95]);
        assert_eq!(both(TroopKind::Artillery), [80, 90]);
        assert_eq!(both(TroopKind::HeavyArtillery), [40, 70]);
        assert_eq!(both(TroopKind::Troops), [100, 100]);
    }

    #[test]
    fn everybody_inside_shares_the_losses() {
        assert_eq!(share_losses(100, &[300, 100, 600]), [30, 10, 60]);
        assert_eq!(share_losses(1, &[10, 10]).iter().sum::<u32>(), 1);
        assert_eq!(share_losses(50, &[10, 0, 20]), [10, 0, 20]);
        assert_eq!(share_losses(7, &[]), [0; 0]);
    }
}
