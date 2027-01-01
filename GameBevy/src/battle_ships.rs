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

    use world_view_bevy::{map::WorldMap, mark::FiringRange, region::RegionId, widgets::Footer};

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
        day::{BuildingKind, BuildingSize, Day},
        dialogs::{
            Close,
            tests::{find as find_one, is_open, words_in},
        },
        fort_store::most,
        founding::tests::{app_on, day},
        game::tests::founded_game,
        meetings::{meetings, tests::countries_in},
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

    /// The militia of the player is in a fort at the shore, and a warship of the others is in the
    /// shallow water in front of it.
    pub fn guarded() -> Day {
        let mut day = at_sea();
        let land = regions()[0].raw();
        let place = Vec2::new(97.0, 70.0);
        let fort = day.build(BuildingKind::Fort, place, 0.0, land).unwrap();
        let building = day.buildings.last_mut().unwrap();
        building.size = BuildingSize::Medium;
        building.store = most(BuildingSize::Medium);
        day.troops[0].fort = Some(fort);
        let ship = &mut day.ships[1];
        (ship.name, ship.place) = ("Comet".into(), Vec2::new(103.0, 72.0).into());
        (ship.cannons, ship.rounds) = (ship.kind.most_cannons(), 12);
        day
    }

    /// A battle between two fleets that has just begun.
    fn begun(folder: &Folder) -> App {
        begun_on(folder, fleets(), regions()[2])
    }

    fn begun_on(folder: &Folder, day: Day, region: RegionId) -> App {
        let mut game = founded_game(folder);
        game.change(|it| {
            *it = day;
            Ok(())
        })
        .unwrap();
        drop(game);
        let mut app = app_on(folder, map);
        app.world_mut().spawn((Footer, Node::default()));
        open(&mut app, region);
        app.world_mut().trigger(Close);
        app.update();
        app
    }

    fn open(app: &mut App, region: RegionId) {
        app.world_mut().resource_mut::<Next>().0 = Some(Change::Begin(region));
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
    fn forts_guard_the_water_in_front_of_them() {
        let map = map();
        let [land, shallow, deep] = regions();
        let day = guarded();
        let [own, enemy] = [0, 1].map(|it| day.countries[it].id);
        let found = meetings(&day, &map);
        let [meeting] = &found[..] else {
            panic!("{found:?}");
        };
        assert_eq!(meeting.region, shallow);
        assert_eq!(countries_in(meeting), [own, enemy]);
        assert_eq!(meeting.sides[0].fort, Some(day.buildings[0].id));
        let count = |change: &dyn Fn(&mut Day)| {
            let mut day = guarded();
            change(&mut day);
            meetings(&day, &map).len()
        };
        // Nobody there has any cannons, or only one of them.
        let disarm = |day: &mut Day| day.buildings[0].store = Default::default();
        let unload = |day: &mut Day| day.ships[1].cannons = Cannons::default();
        assert_eq!((count(&disarm), count(&unload)), (1, 1));
        let both = |day: &mut Day| {
            disarm(day);
            unload(day);
        };
        assert_eq!(count(&both), 0);
        // Nobody is in it, it is their own ship, or it is too far out.
        assert_eq!(count(&|it| it.troops[0].fort = None), 0);
        assert_eq!(count(&|it| it.ships[1].country = it.countries[0].id), 0);
        let sail = |day: &mut Day| {
            day.ships[1].place = Vec2::new(107.0, 72.0).into();
            day.ships.remove(0);
        };
        assert_eq!(count(&sail), 0);
        assert!(crate::coast::waterfront(&map, deep, Vec2::new(97.0, 70.0)).is_none());
        // It is in another battle already.
        let fight = |day: &mut Day| {
            let fort = day.buildings[0].id;
            let warrior = serde_json::json!({
                "unit": fort, "place": {"x": 97.0, "y": 70.0}, "movement": 0.0,
            });
            let country = day.countries[0].id;
            let battle = serde_json::json!({
                "region": land.raw(), "round": 1, "countries": [country], "turn": country,
                "scale": 5.0, "units": [warrior],
            });
            day.battles.push(serde_json::from_value(battle).unwrap());
        };
        let mut day = guarded();
        fight(&mut day);
        let is_there = |day: &Day| meetings(day, &map).iter().any(|it| it.region == shallow);
        assert!(!is_there(&day));
        day.battles[0].is_resolved = true;
        assert!(is_there(&day));
    }

    /// Puts the ship in front of the fort, with its side to it.
    fn come_close(app: &mut App) {
        let place = find(app, "Medium fort").1.place;
        change(app, "Comet", |it| {
            it.place = place + 15.0 * Vec2::X;
            it.craft.as_mut().unwrap().heading = 0.0;
        });
    }

    #[test]
    fn forts_and_ships_shoot_at_each_other() {
        let folder = Folder::new("sea-fort");
        let mut day = guarded();
        // So many that it always hits.
        day.buildings[0].store.light_cannons = 100;
        let mut app = begun_on(&folder, day, regions()[1]);
        let map = app.world().resource::<WorldMap>();
        let water = |place: Vec2| {
            crate::coast::closest(map, place, 9.0, |it| !map.is_land(it))
                .map(|it| it.distance(place))
        };
        let place = {
            let mut all = app.world().try_query::<&Warrior>().unwrap();
            let fort = all.iter(app.world()).find(|it| it.hold.is_some());
            fort.unwrap().place
        };
        // It stands right at the shore.
        let distance = water(place).unwrap();
        assert!((2.0..5.0).contains(&distance), "{distance}");
        // The ship is too far away at first.
        change(&mut app, "Comet", |it| it.place = place + 40.0 * Vec2::X);
        order(&mut app, "Medium fort", Order::Fight);
        assert_eq!(attacks(&app), 0);
        come_close(&mut app);
        let before = find(&mut app, "Medium fort").1.hold.unwrap();
        // Its muskets don't count, and nobody can surrender to a ship.
        select(&mut app, "Medium fort");
        assert_eq!(find(&mut app, "Medium fort").1.shot, Some(30.0));
        let mut buttons = app.world_mut().query::<&Order>();
        let mut buttons = buttons.iter(app.world());
        assert!(!buttons.any(|it| *it == Order::Surrender));
        order(&mut app, "Medium fort", Order::Fight);
        let fort = find(&mut app, "Medium fort").1;
        let hold = fort.hold.unwrap();
        assert!(hull(&mut app, "Comet") < 90);
        assert!(hold.state.store.gunpowder < before.state.store.gunpowder);
        assert_eq!((fort.members, hold.state.worn), (Some(1_000), 0));
        assert_eq!(find(&mut app, "Comet").1.volleys, 12);
        assert_eq!(attacks(&app), 1);

        // With some luck, it has sunk. Now it has enough cannons to be sure that somebody is hit.
        change(&mut app, "Comet", |it| {
            it.members = Some(90);
            it.craft.as_mut().unwrap().cannons = Cannons::new(200, 0, 0);
        });
        press_button(&mut app, Order::EndTurn);
        order(&mut app, "Comet", Order::Fight);
        let fort = find(&mut app, "Medium fort").1;
        let hold = fort.hold.unwrap();
        assert!(fort.members < Some(1_000) && hold.state.worn > 0);
        assert!(hold.state.attacker.is_some());
        assert_eq!(attacks(&app), 2);
        let report = app.world().resource::<Turns>();
        assert!(report.outcome(std::iter::empty()).is_some());
    }

    #[test]
    fn a_fort_that_falls_to_ships_stays_empty() {
        let folder = Folder::new("sea-fort-falls");
        let mut app = begun_on(&folder, guarded(), regions()[1]);
        come_close(&mut app);
        press_button(&mut app, Order::EndTurn);
        change(&mut app, "Comet", |it| {
            it.craft.as_mut().unwrap().cannons = Cannons::new(120_000, 0, 0);
        });
        order(&mut app, "Comet", Order::Fight);
        assert_eq!(find(&mut app, "Medium fort").1.members, Some(0));
        let mut all = app.world_mut().query::<&Warrior>();
        let turns = app.world().resource::<Turns>();
        let outcome = turns.outcome(all.iter(app.world()));
        assert_eq!(outcome.as_deref(), Some("Borduria has won the battle"));
        app.world_mut().resource_mut::<Turns>().verdict = Some(crate::battle_turns::Verdict {
            name: "Battle of the Cape".into(),
            winner: None,
        });
        app.world_mut().resource_mut::<Next>().0 = Some(Change::End);
        app.update();
        let day = day(&app);
        let fort = &day.buildings[0];
        assert!(day.troops.is_empty() && fort.holder.is_none() && fort.worn > 200);
        assert_eq!(
            day.owner_of_building(fort).map(|it| it.id),
            Some(day.countries[0].id)
        );
        let fell = |it: &&crate::news::News| matches!(it.event, Event::FortFell { .. });
        assert_eq!(day.newsreel.iter().filter(fell).count(), 1);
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
        open(&mut app, regions()[2]);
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
