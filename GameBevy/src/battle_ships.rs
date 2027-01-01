//! What ships look like in a battle, apart from their shots: they turn when they are told to, and
//! sink when nothing is left of their hull. `battle_ruins.rs` has the smoke over those that are
//! badly damaged.

use std::f32::consts::{PI, TAU};

use bevy::{prelude::*, time::Real};
use world_view_bevy::{Step, models::Model};

use crate::{
    battle_clash::Fighting,
    battle_turns::{Turns, Warrior},
    walks::{Walk, Walks},
};

/// How quickly they turn on the spot.
const TURNING: f32 = 5.0;

/// How fast they go down, in map pixels for each second, and how far.
const SINKING: f32 = 0.9;
const DEEPEST: f32 = 2.5;

pub struct BattleShipsPlugin;

impl Plugin for BattleShipsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (turn, sink)
                .after(Walks)
                .after(Step::Navigate)
                .before(Step::Draw)
                .run_if(resource_exists::<Turns>),
        );
    }
}

/// Once a ship is where it should be, its bow points to where it should too.
fn turn(time: Res<Time<Real>>, mut ships: Query<(&Warrior, &mut Model), Without<Walk>>) {
    for (warrior, mut model) in &mut ships {
        let Some(craft) = &warrior.craft else {
            continue;
        };
        let left = (craft.heading - model.heading + PI).rem_euclid(TAU) - PI;
        if left == 0.0 {
            continue;
        }
        model.heading = match left.abs() < 0.01 {
            true => craft.heading,
            false => {
                let share = 1.0 - (-TURNING * time.delta_secs().min(0.05)).exp();
                model.heading + share * left
            }
        };
    }
}

/// A ship goes down as soon as the last shots have hit it.
fn sink(
    time: Res<Time<Real>>,
    mut ships: Query<(&Warrior, &mut Model, &mut Visibility), Without<Fighting>>,
) {
    for (warrior, mut model, mut visibility) in &mut ships {
        if warrior.craft.is_none() || *visibility == Visibility::Hidden {
            continue;
        }
        if !warrior.is_out() {
            // In a replay, it can come back.
            if model.lift < 0.0 {
                model.lift = 0.0;
            }
            continue;
        }
        model.lift -= SINKING * time.delta_secs().min(0.05);
        if model.lift < -DEEPEST {
            *visibility = Visibility::Hidden;
        }
    }
}

#[cfg(test)]
pub mod tests {
    use std::f32::consts::FRAC_PI_2;

    use world_view_bevy::{map::WorldMap, mark::FiringRange, widgets::Footer};

    use super::*;
    use crate::{
        arming::Cannons,
        battle::{Change, Next},
        battle_clash::tests::wait,
        battle_naming::NameField,
        battle_turns::{
            Order,
            tests::{find, go, press_button, select},
        },
        coast::tests::{add_ship, at_sea, map, regions},
        data_folder::tests::Folder,
        day::Day,
        dialogs::{
            Close,
            tests::{find as find_one, is_open, words_in},
        },
        founding::tests::{app_on, day},
        game::tests::founded_game,
        news::Event,
        ships::ShipKind,
        units::Unit,
    };

    /// Two ships with all of their cannons, and a transport of the second country with the militia
    /// of the first one's city on board.
    pub fn fleets() -> Day {
        let mut day = at_sea();
        let [own, enemy] = [0, 1].map(|it| day.countries[it].id);
        day.choose_country(enemy).unwrap();
        add_ship(&mut day, Vec2::new(140.0, 80.0));
        day.choose_country(own).unwrap();
        let looks = [
            ("Aurora", ShipKind::MediumWarship),
            ("Comet", ShipKind::MediumWarship),
            ("Dolphin", ShipKind::MediumTransport),
        ];
        for (ship, (name, kind)) in day.ships.iter_mut().zip(looks) {
            (ship.name, ship.kind) = (name.into(), kind);
            (ship.cannons, ship.rounds) = (kind.most_cannons(), 12);
        }
        let transport = day.ships[2].id;
        day.troops[0].country = enemy;
        day.troops[0].ship = Some(transport);
        day.people[0].country = enemy;
        day.people[0].ship = Some(transport);
        day
    }

    /// A battle between them that has just begun.
    fn begun(folder: &Folder) -> App {
        let mut game = founded_game(folder);
        game.change(|it| {
            *it = fleets();
            Ok(())
        })
        .unwrap();
        drop(game);
        let mut app = app_on(folder, map);
        app.world_mut().spawn((Footer, Node::default()));
        open(&mut app);
        app.world_mut().trigger(Close);
        app.update();
        app
    }

    fn open(app: &mut App) {
        app.world_mut().resource_mut::<Next>().0 = Some(Change::Begin(regions()[2]));
        app.update();
        let size = app.world().resource::<WorldMap>().size();
        app.insert_resource(world_view_bevy::camera::Viewpoint::new(size, size));
        app.update();
        app.update();
    }

    fn change(app: &mut App, name: &str, change: impl FnOnce(&mut Warrior)) {
        let figure = find(app, name).0;
        change(&mut app.world_mut().get_mut::<Warrior>(figure).unwrap());
        app.update();
    }

    fn hull(app: &mut App, name: &str) -> u32 {
        find(app, name).1.members.unwrap()
    }

    /// Puts both ships next to each other.
    fn meet(app: &mut App) {
        let place = find(app, "Aurora").1.place;
        change(app, "Aurora", |it| it.craft.as_mut().unwrap().heading = 0.0);
        change(app, "Comet", |it| {
            it.place = place + 12.0 * Vec2::X;
            it.craft.as_mut().unwrap().heading = 0.0;
        });
    }

    fn order(app: &mut App, name: &str, order: Order) {
        select(app, name);
        press_button(app, order);
        app.update();
    }

    fn attacks(app: &App) -> u32 {
        let turns = app.world().resource::<Turns>();
        turns.saved(std::iter::empty()).attacks
    }

    #[test]
    fn ships_sail_ahead_and_turn_for_some_movement() {
        let folder = Folder::new("sea-moves");
        let mut app = begun(&folder);
        let before = find(&mut app, "Aurora").1;
        assert_eq!((before.left, before.all), (7.0, 7.0));
        let heading = before.craft.unwrap().heading;
        // The enemy is in the east, and far ahead.
        assert!((heading - FRAC_PI_2).abs() < 0.3, "{heading}");
        order(&mut app, "Aurora", Order::TurnRight);
        let turned = find(&mut app, "Aurora").1;
        assert_eq!((turned.left, turned.place), (5.7, before.place));
        let now = turned.craft.as_ref().unwrap().heading;
        assert!((now - heading - FRAC_PI_2 / 2.0).abs() < 0.01, "{now}");
        order(&mut app, "Aurora", Order::TurnLeft);

        // Sailing ahead is a lot cheaper than back to where it came from.
        let sail = |app: &mut App, way: Vec2| {
            let before = find(app, "Aurora").1;
            change(app, "Aurora", |it| it.left = it.all);
            select(app, "Aurora");
            let place = go(app, way, 3.0);
            let after = find(app, "Aurora").1;
            assert!(place.distance(before.place) > 2.0);
            (after.left, after.craft.unwrap().heading)
        };
        let (left, now) = sail(&mut app, Vec2::from_angle(heading - FRAC_PI_2));
        assert!(left > 4.0, "{left}");
        assert!((now - heading).abs() < 0.3);
        let (left, _) = sail(&mut app, -Vec2::from_angle(now - FRAC_PI_2));
        assert!(left < 2.0, "{left}");
    }

    #[test]
    fn ships_shoot_to_their_sides_after_they_have_moved() {
        let folder = Folder::new("sea-shots");
        let mut app = begun(&folder);
        meet(&mut app);
        change(&mut app, "Aurora", |it| it.left = 1.0);
        // The enemy is ahead of it, and then beside it.
        change(&mut app, "Aurora", |it| {
            it.craft.as_mut().unwrap().heading = FRAC_PI_2
        });
        order(&mut app, "Aurora", Order::Fight);
        assert_eq!(find(&mut app, "Aurora").1.volleys, 12);
        change(&mut app, "Aurora", |it| {
            it.craft.as_mut().unwrap().heading = 0.0
        });
        select(&mut app, "Aurora");
        let firing = *app.world().resource::<FiringRange>();
        assert_eq!(firing.0.unwrap().1, 30.0);
        assert!(firing.1.unwrap().distance(Vec2::NEG_Y) < 0.01);
        press_button(&mut app, Order::Fight);
        app.update();
        let own = find(&mut app, "Aurora").1;
        assert_eq!((own.volleys, own.left), (11, 0.0));
        // Nobody has shot back.
        assert_eq!(hull(&mut app, "Aurora"), 90);
        assert_eq!(find(&mut app, "Comet").1.volleys, 12);
        assert_eq!(attacks(&app), 1);
        // That was all for this turn.
        order(&mut app, "Aurora", Order::Fight);
        assert_eq!(find(&mut app, "Aurora").1.volleys, 11);
        // Transports have no cannons.
        press_button(&mut app, Order::EndTurn);
        order(&mut app, "Dolphin", Order::Fight);
        assert_eq!(attacks(&app), 1);
    }

    #[test]
    fn both_sides_of_a_ship_shoot_together() {
        let folder = Folder::new("sea-sides");
        let mut app = begun(&folder);
        meet(&mut app);
        let place = find(&mut app, "Aurora").1.place;
        change(&mut app, "Dolphin", |it| it.place = place - 8.0 * Vec2::X);
        let comet = find(&mut app, "Comet").0;
        // With so many cannons, one of them hits even without any luck.
        change(&mut app, "Aurora", |it| {
            it.craft.as_mut().unwrap().cannons = Cannons::new(12_000, 0, 0);
        });
        select(&mut app, "Aurora");
        let figure = find(&mut app, "Aurora").0;
        app.world_mut()
            .commands()
            .run_system_cached_with(crate::battle_turns::attack, [figure, comet]);
        app.update();
        assert_eq!((hull(&mut app, "Comet"), hull(&mut app, "Dolphin")), (0, 0));
        assert_eq!(find(&mut app, "Aurora").1.volleys, 11);
        assert_eq!(attacks(&app), 1);
        // They are there until the shots have hit, and then go down.
        let is_hidden = |app: &App| {
            let visibility = app.world().get::<Visibility>(comet);
            visibility == Some(&Visibility::Hidden)
        };
        wait(&mut app, 1.0);
        assert!(!is_hidden(&app));
        wait(&mut app, 8.0);
        assert!(is_hidden(&app));
    }

    #[test]
    fn a_ship_that_is_sunk_takes_everybody_with_it() {
        let folder = Folder::new("sea-sinking");
        let mut app = begun(&folder);
        meet(&mut app);
        order(&mut app, "Aurora", Order::Fight);
        for (name, hull) in [("Aurora", 40), ("Comet", 0), ("Dolphin", 0)] {
            change(&mut app, name, |it| it.lose(it.members.unwrap() - hull));
        }
        // Half of the movement is gone with more than half of the hull.
        assert_eq!(find(&mut app, "Aurora").1.all, 3.5);
        app.world_mut().resource_mut::<Next>().0 = Some(Change::End);
        app.update();
        app.update();
        assert!(is_open(&mut app));
        let card = find_one::<crate::dialogs::Dialog>(&mut app);
        let words = words_in(&mut app, card).join(" ");
        for expected in ["2 ships lost", "0 of 2 ships left", "1,001 people drowned"] {
            assert!(words.contains(expected), "{words}");
        }
        assert!(
            app.world_mut()
                .query::<&NameField>()
                .iter(app.world())
                .count()
                == 1
        );
        let turns = &mut app.world_mut().resource_mut::<Turns>();
        turns.verdict = Some(crate::battle_turns::Verdict {
            name: "Battle of the Cape".into(),
            winner: None,
        });
        app.world_mut().resource_mut::<Next>().0 = Some(Change::End);
        app.update();
        let day = day(&app);
        let [ship] = &day.ships[..] else {
            panic!("{:?}", day.ships);
        };
        assert_eq!((ship.damage, ship.rounds), (50, 11));
        assert!(day.troops.is_empty() && day.people.is_empty());
        let sunk = |it: &&crate::news::News| matches!(it.event, Event::ShipSunk { .. });
        assert_eq!(day.newsreel.iter().filter(sunk).count(), 2);
        // The damage is still there in the next battle, and nobody else is there for that.
        assert!(day.unit(Unit::Ship(ship.id)).is_some());
    }

    #[test]
    fn a_battle_at_sea_goes_on_as_it_was() {
        let folder = Folder::new("sea-again");
        let mut app = begun(&folder);
        meet(&mut app);
        order(&mut app, "Aurora", Order::Fight);
        change(&mut app, "Comet", |it| it.lose(7));
        let before = ["Aurora", "Comet"].map(|it| find(&mut app, it).1);
        app.world_mut().resource_mut::<Next>().0 = Some(Change::Leave);
        app.update();
        app.update();
        open(&mut app);
        for old in before {
            let now = find(&mut app, &old.name).1;
            let [old, now] = [old, now].map(|it| {
                let heading = it.craft.as_ref().unwrap().heading;
                ((it.members, it.volleys, it.left, heading), it.place)
            });
            assert_eq!(now.0, old.0);
            assert!(now.1.distance(old.1) < 0.01);
        }
    }
}
