//! The figures of an army. Its largest unit is in front, like any other unit on the map, and
//! `people.rs` shows that one. A few others stand around it and go wherever it goes. Where there is
//! no room for one of them, such as on a bridge or in the water, it isn't there. A fleet only has
//! the one in front, which is its largest ship.

use std::collections::HashMap;

use bevy::prelude::*;
use world_view_bevy::{
    Step,
    camera::Viewpoint,
    figures::Pose,
    map::{Clearing, WorldMap},
    models::{Model, Shape, TeamColor},
    room::Room,
};

use crate::{
    armies::MOST_FIGURES,
    game::Game,
    ground,
    ids::ArmyId,
    people::{ShowPeople, Somebody, color_of, figure_of},
    units::Unit,
    walks::Walks,
};

/// Where the others are, seen from the one in front: how far to the right and how far ahead, in map
/// pixels. The first two are at its sides, and the next ones behind it.
const PLACES: [Vec2; MOST_FIGURES - 1] = [
    Vec2::new(-0.62, -0.3),
    Vec2::new(0.62, -0.3),
    Vec2::new(-0.32, -1.05),
    Vec2::new(0.32, -1.05),
];

/// How far around each of them no trees grow, in map pixels.
const CLEAR: f32 = 0.85;

pub struct FormationsPlugin;

impl Plugin for FormationsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                line_up
                    .run_if(resource_exists_and_changed::<Game>)
                    .after(ShowPeople),
                follow
                    .after(Walks)
                    .after(Step::Navigate)
                    .run_if(any_with_component::<Companion>)
                    .run_if(resource_exists::<Viewpoint>),
            )
                .chain()
                .before(Step::Draw)
                .run_if(resource_exists::<WorldMap>),
        );
    }
}

/// Marks a figure of an army that isn't the one in front.
#[derive(Component)]
#[require(Room)]
pub struct Companion {
    pub army: ArmyId,
    /// Which of the `PLACES` it has.
    number: usize,
    /// Whether there is room for it at the moment. Otherwise, it can't be seen.
    pub has_room: bool,
}

/// Brings the figures up to date with who is in the armies.
fn line_up(
    game: Res<Game>,
    figures: Query<(Entity, &Companion, &Model, &TeamColor)>,
    mut commands: Commands,
) {
    let day = game.day();
    let mut wanted = Vec::new();
    for army in day.armies.iter().filter(|it| !it.at_sea) {
        let color = color_of(day, &day.info_of_army(army));
        let looks = day.looks_of(army.id).into_iter().skip(1).enumerate();
        wanted.extend(looks.map(|(number, look)| (army, number, look, color)));
    }
    for (figure, who, model, color) in &figures {
        // Like all figures, they keep the model and the color that they begin with.
        let place = wanted.iter().position(|(army, number, look, wanted)| {
            (army.id, *number) == (who.army, who.number)
                && look.model == model.name
                && color.0 == (*wanted).into()
        });
        match place {
            Some(place) => _ = wanted.swap_remove(place),
            None => commands.entity(figure).despawn(),
        }
    }
    for (army, number, look, color) in wanted {
        let companion = Companion {
            army: army.id,
            number,
            has_room: false,
        };
        let figure = figure_of(look, army.place.into(), color);
        // It is shown as soon as it is known where it belongs.
        commands.spawn((companion, figure, Visibility::Hidden));
    }
}

/// A place next to somebody who looks into this direction. That is an angle clockwise from north.
fn turned(place: Vec2, heading: f32) -> Vec2 {
    let ahead = Vec2::new(heading.sin(), -heading.cos());
    place.x * ahead.perp() + place.y * ahead
}

/// Puts everybody next to the one in front.
fn follow(
    map: Res<WorldMap>,
    viewpoint: Res<Viewpoint>,
    leaders: Query<(&Somebody, &Model, &Shape), Without<Companion>>,
    mut companions: Query<(&mut Companion, &mut Model, &mut Visibility, &mut Room)>,
) {
    let leaders: HashMap<_, _> = leaders
        .iter()
        .filter_map(|(who, model, shape)| match who.0 {
            Unit::Army(army) => Some((army, (model, shape))),
            _ => None,
        })
        .collect();
    for (mut who, mut model, mut visibility, mut room) in &mut companions {
        let Some(&(leader, shape)) = leaders.get(&who.army) else {
            who.has_room = false;
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        // Seen from far away, all of them are larger, and need more space.
        let growth = Pose::new(leader, shape, &viewpoint, &map).growth;
        let beside = turned(PLACES[who.number], leader.heading);
        let place = leader.place + growth * beside;
        let has_room = leader.lift == 0.0 && ground::check(&map, place).is_ok();
        who.has_room = has_room;
        visibility.set_if_neq(match has_room {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
        // The trees stay the same while the player only gets closer.
        let clearing = Clearing {
            center: leader.place + beside,
            reach: CLEAR,
        };
        room.set_if_neq(Room(has_room.then_some(clearing).into_iter().collect()));
        if (model.place, model.heading) != (place, leader.heading) {
            (model.place, model.heading) = (place, leader.heading);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, PI};

    use world_view_bevy::camera::{Outlook, Shot};

    use super::*;
    use crate::{
        armies::tests::add_troop,
        coast::tests::add_ship,
        data_folder::tests::Folder,
        day::{Day, tests::SPOT},
        founding::tests::{SIZE, app, click_at, map},
        game::tests::founded_game,
        people::tests::load_figures,
        radial::Selected,
        subject::Subject,
        troops::TroopKind,
    };

    /// An army of three units where the leader of the country is, seen from close to it.
    fn army_app(folder: &Folder) -> (App, ArmyId) {
        let mut game = founded_game(folder);
        let army = game.change(|day| {
            let militia = day.raise_militia(day.cities[0].id, 500, SPOT)?;
            let gunners = add_troop(day, "Gunners", TroopKind::LightArtillery, 200);
            let army = day.form_army(Unit::Troop(militia), "Guard", None)?;
            for unit in [gunners, Unit::Person(day.people[0].id)] {
                day.join_army(unit, army, [Some(1); 2])?;
            }
            Ok(army)
        });
        drop(game);
        let mut app = app(folder);
        load_figures(&mut app);
        look_from(&mut app, 20.0);
        (app, army.unwrap())
    }

    fn look_from(app: &mut App, height: f32) {
        let mut viewpoint = Viewpoint::new(SIZE.as_vec2(), Vec2::new(1280.0, 720.0));
        let shot = Shot {
            center: SPOT,
            height,
        };
        viewpoint.fly_to(shot);
        for _ in 0..100 {
            viewpoint.advance(0.1, Vec2::ZERO, &Outlook::default(), &map());
        }
        app.insert_resource(viewpoint);
        app.update();
        app.update();
    }

    /// The models of those around the one in front, with where they are.
    fn around(app: &mut App) -> Vec<(String, Vec2)> {
        let world = app.world_mut();
        let mut figures = world.query::<(&Companion, &Model, &Visibility)>();
        let shown = figures.iter(world).filter(|it| *it.2 != Visibility::Hidden);
        let mut shown: Vec<_> = shown
            .map(|(who, model, _)| (who.number, model.name.clone(), model.place))
            .collect();
        shown.sort_by_key(|it| it.0);
        shown.into_iter().map(|it| (it.1, it.2)).collect()
    }

    #[test]
    fn places_turn_with_the_army() {
        let place = Vec2::new(1.0, 3.0);
        for (heading, expected) in [
            (0.0, Vec2::new(1.0, -3.0)),
            (FRAC_PI_2, Vec2::new(3.0, 1.0)),
            (PI, Vec2::new(-1.0, 3.0)),
        ] {
            assert!(turned(place, heading).distance(expected) < 1e-5);
        }
    }

    #[test]
    fn a_fleet_is_a_single_ship_on_the_map() {
        let folder = Folder::new("fleet-figure");
        let mut game = founded_game(&folder);
        game.change(|day| {
            let first = add_ship(day, Vec2::new(170.0, 70.0));
            let second = add_ship(day, Vec2::new(180.0, 70.0));
            let fleet = day.form_army(first, "1st Fleet", None)?;
            day.join_army(second, fleet, [Some(1); 2])
        })
        .unwrap();
        drop(game);
        let mut app = app(&folder);
        app.update();
        let world = app.world_mut();
        let mut companions = world.query::<&Companion>();
        assert_eq!(companions.iter(world).count(), 0);
        let mut leaders = world.query::<&Somebody>();
        let fleets = leaders.iter(world);
        let fleets = fleets.filter(|it| matches!(it.0, Unit::Army(_)));
        assert_eq!(fleets.count(), 1);
    }

    #[test]
    fn a_few_figures_are_around_the_first_one() {
        let folder = Folder::new("formation");
        let (mut app, army) = army_app(&folder);
        let shown = around(&mut app);
        let models: Vec<_> = shown.iter().map(|it| &*it.0).collect();
        assert_eq!(models, ["light_artillery_unit", "individual"]);
        assert!(shown.iter().all(|it| it.1.distance(SPOT) < 1.5));
        // From further away, they are larger and further apart.
        look_from(&mut app, 90.0);
        let apart = |shown: &[(String, Vec2)]| shown[0].1.distance(SPOT);
        let further = around(&mut app);
        assert!(apart(&further) > 1.3 * apart(&shown));

        // A click on any of them means the army.
        look_from(&mut app, 20.0);
        for (_, place) in shown {
            let mut selected = app.world_mut().resource_mut::<Selected>();
            selected.0 = None;
            app.update();
            load_companions(&mut app);
            click_at(&mut app, place);
            let selected = app.world().resource::<Selected>().0;
            assert_eq!(selected, Some(Subject::Unit(Unit::Army(army))));
        }

        // On a bridge, there is only room for the first one.
        for (lift, count) in [(0.3, 0), (0.0, 2)] {
            let world = app.world_mut();
            let mut leaders = world.query::<(&Somebody, &mut Model)>();
            let mut leaders = leaders.iter_mut(world);
            let leader = leaders.find(|it| it.0.0 == Unit::Army(army));
            leader.unwrap().1.lift = lift;
            app.update();
            assert_eq!(around(&mut app).len(), count);
        }

        // They leave with their units.
        let change = |app: &mut App, change: &dyn Fn(&mut Day) -> Result<(), String>| {
            let mut game = app.world_mut().resource_mut::<Game>();
            game.change(|day| change(day)).unwrap();
            app.update();
            load_figures(app);
            app.update();
            around(app).into_iter().map(|it| it.0).collect::<Vec<_>>()
        };
        let gunners = |day: &Day| Unit::Troop(day.troops[1].id);
        let left = change(&mut app, &|day| day.leave_army(gunners(day), None));
        assert_eq!(left, ["individual"]);
        assert!(change(&mut app, &|day| day.break_up(army, |_, _| None)).is_empty());
    }

    /// Like `load_figures`, for the others.
    fn load_companions(app: &mut App) {
        let corners = [Vec3::new(-0.2, 0.0, -0.2), Vec3::new(0.2, 0.8, 0.2)];
        let shape = Shape::around(&corners).unwrap();
        let world = app.world_mut();
        let mut figures = world.query_filtered::<Entity, With<Companion>>();
        let figures: Vec<_> = figures.iter(world).collect();
        for figure in figures {
            world.entity_mut(figure).insert(shape);
        }
    }
}
