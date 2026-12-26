//! Putting somebody on the map. Their figure stands at the cursor until a click leaves it there.
//! The player can also do that later, unless this is about who leads their country.

use bevy::{prelude::*, ui_widgets::Activate};
use world_view_bevy::{
    controls::{Clicks, Keys},
    figures::Figure,
    map::WorldMap,
    models::Model,
    widgets::{Look, PAPER, button, text},
};

use crate::{
    aim::{Aim, Aiming, Ring, spawn_hint},
    cards::{spawn_buttons, spawn_low_card, spawn_low_title},
    day::Day,
    founding::{ForStep, Founding, Step},
    game::Game,
    ground::{self, Obstacle},
    people::{Somebody, figure_of},
};

/// The ring around somebody's feet.
pub const RING: Ring = Ring {
    reach: 0.42,
    smallest: 13.0,
};

pub struct PlacingPlugin;

impl Plugin for PlacingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                spawn_prompt
                    .run_if(resource_changed::<Founding>)
                    .in_set(Aiming::Ask),
                (use_click, use_key).in_set(Aiming::Click),
                show_preview.in_set(Aiming::Show),
            ),
        );
    }
}

/// The figure at the cursor.
#[derive(Component)]
struct Preview;

/// Where somebody would stand, or why they can't be there.
pub fn spot_at(map: &WorldMap, day: &Day, place: Vec2) -> Result<Vec2, String> {
    ground::check(map, place).map_err(|why| match why {
        Obstacle::Edge => "That is off the map.",
        Obstacle::Water => "People can only be placed on dry land.",
        Obstacle::Mountains => "That is too high in the mountains to place them.",
    })?;
    day.check_region(ground::region_at(map, place))?;
    Ok(ground::rounded(place))
}

fn spawn_prompt(founding: Res<Founding>, game: Res<Game>, mut commands: Commands) {
    let Some(Step::Place(id)) = founding.step else {
        return;
    };
    let day = game.day();
    let (Some(person), Some(country)) = (day.person(id), day.country()) else {
        return;
    };
    let is_leader = day.missing().is_some();
    let name = &person.name;
    spawn_low_card(&mut commands, ForStep, (), |card| {
        let title = match is_leader {
            true => "Place your leader",
            false => "Place them on the map",
        };
        spawn_low_title(card, is_leader.then_some(4), title);
        spawn_hint(card, format!("Click on dry land where {name} should be."));
        if !is_leader {
            spawn_buttons(card, 12.0, |row| {
                row.spawn(button(Look::Quiet))
                    .with_child(text("Later", 14.0, PAPER))
                    .observe(|_: On<Activate>, mut founding: ResMut<Founding>| {
                        founding.step = None;
                    });
            });
        }
    });
    commands.spawn((
        ForStep,
        Preview,
        Visibility::Hidden,
        figure_of(Vec2::ZERO, country.color),
    ));
}

fn use_click(
    mut founding: ResMut<Founding>,
    mut clicks: Clicks,
    mut game: ResMut<Game>,
    map: Res<WorldMap>,
    mut aim: ResMut<Aim>,
    previews: Query<Entity, With<Preview>>,
    mut commands: Commands,
) {
    let who = match founding.step {
        Some(Step::Place(id)) => Some(id),
        _ => None,
    };
    let (Some(_), Some(id)) = (clicks.next(who.is_some()), who) else {
        return;
    };
    let Some(Ok(place)) = aim.place else {
        return;
    };
    let region = ground::region_at(&map, place);
    if let Err(why) = game.change(|day| day.place_person(id, place, region)) {
        aim.place = Some(Err(why));
        return;
    }
    // From now on, this figure is them.
    for preview in &previews {
        commands
            .entity(preview)
            .remove::<(ForStep, Preview)>()
            .insert((Somebody(id), Visibility::Inherited));
    }
    founding.step = Step::after(game.day());
    *aim = Aim::default();
}

/// The Escape key leaves it for later.
fn use_key(keys: Keys, game: Res<Game>, mut founding: ResMut<Founding>) {
    if matches!(founding.step, Some(Step::Place(_)))
        && keys.just_pressed(KeyCode::Escape)
        && game.day().missing().is_none()
    {
        founding.step = None;
    }
}

fn show_preview(
    aim: Res<Aim>,
    mut previews: Query<(&mut Model, &mut Visibility), (With<Preview>, With<Figure>)>,
) {
    for (mut model, mut visibility) in &mut previews {
        let Some(Ok(place)) = aim.place else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        if model.place != place {
            model.place = place;
        }
        visibility.set_if_neq(Visibility::Inherited);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        aim::tests::shown,
        data_folder::tests::Folder,
        day::{Person, tests::founded},
        founding::tests::{app, click_at, day, press_on_map, step},
        game::tests::founded_game,
    };

    /// The figures on the map, and whether they are only for choosing a place.
    fn figures(app: &mut App) -> Vec<(Vec2, bool)> {
        let world = app.world_mut();
        let mut figures = world.query_filtered::<(&Model, Has<Preview>), With<Figure>>();
        let found = figures.iter(world).map(|it| (it.0.place, it.1));
        found.collect()
    }

    #[test]
    fn the_leader_has_to_be_somewhere() {
        let folder = Folder::new("placing");
        let mut game = Game::open(&folder.0).unwrap();
        game.change(|day| {
            *day = founded();
            // As it was saved before people had places.
            day.people[0].place = None;
            Ok(())
        })
        .unwrap();
        let mut app = app(&folder);
        let leader = day(&app).people[0].id;
        assert_eq!(step(&app), Some(Step::Place(leader)));
        assert!(shown(&mut app).0.contains("Mara Voss"));
        // There is no way around it.
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(step(&app), Some(Step::Place(leader)));

        for (x, why) in [(170.0, "dry land"), (125.0, "mountains")] {
            click_at(&mut app, Vec2::new(x, 70.0));
            let (hint, ring) = shown(&mut app);
            assert!(hint.contains(why), "{hint}");
            assert_eq!(ring, Some(false));
            assert_eq!(step(&app), Some(Step::Place(leader)));
        }
        let goal = Vec2::new(50.0, 70.0);
        click_at(&mut app, goal);
        assert_eq!(step(&app), None);
        let place = Vec2::from(day(&app).people[0].place.unwrap());
        assert!(place.distance(goal) < 0.1);
        assert_eq!(figures(&mut app), [(place, false)]);
    }

    #[test]
    fn others_can_wait() {
        let folder = Folder::new("later-on");
        let mut game = founded_game(&folder);
        let id = game.change(|day| day.add_person("Tom Hale", "General", "Army"));
        let id = id.unwrap();
        let mut app = app(&folder);
        assert_eq!(step(&app), None);
        assert_eq!(figures(&mut app).len(), 1);
        let begin = |app: &mut App| {
            app.world_mut().resource_mut::<Founding>().step = Some(Step::Place(id));
            app.update();
            app.update();
            assert_eq!(figures(app).len(), 2);
        };
        begin(&mut app);
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!((step(&app), figures(&mut app).len()), (None, 1));

        begin(&mut app);
        click_at(&mut app, Vec2::new(60.0, 70.0));
        assert_eq!((step(&app), figures(&mut app).len()), (None, 2));
        let is_placed = |it: &Person| it.place.is_some();
        assert!(day(&app).people.iter().all(is_placed));
        assert!(figures(&mut app).iter().all(|(_, is_preview)| !is_preview));
    }
}
