//! The part of a city's dialog where the player raises a militia. `production.rs` has the rules for
//! that.

use bevy::{
    prelude::*,
    ui_widgets::{Activate, SliderRange, SliderThumb, SliderValue, ValueChange},
};
use world_view_bevy::{
    cities,
    map::WorldMap,
    widgets::{Fill, INK, Look, MUTED, PAPER, bold, button, slider, text},
};

use crate::{
    camps,
    cards::{Notice, column},
    dialogs::{Close, ShowParts, grouped},
    game::Game,
    ids::CityId,
    news::people,
    radial::Selected,
    subject::Subject,
    towns::Town,
    troops::TroopKind,
    units::Unit,
};

/// From this many members on, the slider only goes in steps of ten.
const MANY: u32 = 200;

pub struct RaisingPlugin;

impl Plugin for RaisingPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(slide).add_systems(
            Update,
            (
                show_raising,
                show_members.run_if(any_match_filter::<Changed<Raising>>),
            )
                .chain()
                .in_set(ShowParts)
                .run_if(any_with_component::<Raising>)
                .run_if(resource_exists::<Game>),
        );
    }
}

/// This part of the dialog.
#[derive(Component)]
struct Raising {
    city: CityId,
    /// How many members the militia would have, and how many it can have at most.
    members: u32,
    most: u32,
}

/// Marks the slider and its parts.
#[derive(Component, Clone, Copy)]
struct Members;

/// Says how many members it is, and what they cost.
#[derive(Component)]
struct Readout;

/// Adds this part to a dialog. It is filled in the next frame, and again whenever something has
/// changed.
pub fn spawn_raising(dialog: &mut ChildSpawnerCommands, city: CityId) {
    let node = Node {
        flex_shrink: 0.0,
        margin: UiRect::top(px(22)),
        ..column(4.0)
    };
    let raising = Raising {
        city,
        members: 0,
        most: 0,
    };
    dialog.spawn((raising, node));
}

fn show_raising(game: Res<Game>, raising: Single<(Entity, &mut Raising)>, mut commands: Commands) {
    let (entity, mut raising) = raising.into_inner();
    if !raising.is_added() && !game.is_changed() {
        return;
    }
    let most = game.day().check_raising(raising.city);
    let count = most.as_ref().map_or(0, |it| *it);
    (raising.members, raising.most) = (count, count);
    let row = Node {
        justify_content: JustifyContent::SpaceBetween,
        align_items: AlignItems::Center,
        column_gap: px(16),
        ..default()
    };
    let mut part = commands.entity(entity);
    part.despawn_children().with_children(|part| {
        part.spawn(row.clone()).with_children(|row| {
            row.spawn(bold("Militia", 15.0, PAPER));
            row.spawn((Readout, text("", 14.0, PAPER)));
        });
        let words = match &most {
            Ok(_) => "People from the city who can become light troops, archers or cavalry later.",
            Err(why) => why,
        };
        part.spawn(text(words, 13.0, MUTED));
        if most.is_ok() {
            let range = SliderRange::new(1.0, count.max(2) as f32);
            let mut row = row;
            row.margin = UiRect::top(px(7));
            part.spawn(row).with_children(|row| {
                row.spawn(slider(range, 10.0, 0, Members));
                row.spawn(button(Look::Primary))
                    .with_child(bold("Raise a militia", 14.0, INK))
                    .observe(raise);
            });
        }
    });
}

fn slide(
    change: On<ValueChange<f32>>,
    sliders: Query<(), With<Members>>,
    raising: Option<Single<&mut Raising>>,
) {
    let Some(mut raising) = raising.filter(|_| sliders.contains(change.source)) else {
        return;
    };
    let step = if raising.most >= MANY { 10.0 } else { 1.0 };
    let members = (change.value / step).round() * step;
    let members = (members as u32).clamp(1, raising.most.max(1));
    if raising.members != members {
        raising.members = members;
    }
}

/// Moves the slider to where it belongs, and says what the militia costs.
fn show_members(
    raising: Single<&Raising>,
    game: Res<Game>,
    sliders: Query<Entity, (With<Members>, With<SliderValue>)>,
    mut parts: Query<(&mut Node, Has<Fill>), (With<Members>, Or<(With<Fill>, With<SliderThumb>)>)>,
    mut readout: Single<&mut Text, With<Readout>>,
    mut commands: Commands,
) {
    let Raising { members, most, .. } = **raising;
    if most == 0 {
        return;
    }
    for slider in &sliders {
        commands.entity(slider).insert(SliderValue(members as f32));
    }
    let share = (members - 1) as f32 / (most.max(2) - 1) as f32;
    for (mut node, is_fill) in &mut parts {
        match is_fill {
            true => node.width = percent(100.0 * share),
            false => node.left = percent(100.0 * share),
        }
    }
    if game.day().rules.is_testing() {
        readout.0 = people(members);
        return;
    }
    let cost = TroopKind::Militia.cost().times(members).in_words();
    let pay = grouped(TroopKind::Militia.pay() * u64::from(members));
    readout.0 = format!("{} for {cost}, then {pay} a day", people(members));
}

fn raise(
    _: On<Activate>,
    raising: Single<&Raising>,
    map: Res<WorldMap>,
    towns: Query<(&Town, &cities::City)>,
    mut game: ResMut<Game>,
    mut selected: ResMut<Selected>,
    mut notice: Single<&mut Text, With<Notice>>,
    mut commands: Commands,
) {
    let id = raising.city;
    let on_map = towns.iter().find(|it| it.0.0 == id);
    let result = game.change(|day| {
        let region = day.city(id).and_then(|it| it.region);
        let place = on_map.and_then(|it| camps::outside_city(&map, day, it.1, region));
        let place = place.ok_or("There is no room for a militia around this city.")?;
        day.raise_militia(id, raising.members, place)
    });
    match result {
        // The player sees where it is, and can send it somewhere at once.
        Ok(troop) => {
            selected.0 = Some(Subject::Unit(Unit::Troop(troop)));
            commands.trigger(Close);
        }
        Err(why) => notice.0 = why,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data_folder::tests::Folder,
        dialogs::tests::{click, find, is_open, words_in},
        founding::tests::{app, day, map},
        game::tests::founded_game,
        ground,
        people::Somebody,
        subject_dialog,
    };

    fn city_app(folder: &Folder) -> App {
        let mut game = founded_game(folder);
        game.change(|day| {
            let city = &mut day.cities[0];
            city.region = ground::region_at(&map(), city.place());
            Ok(())
        })
        .unwrap();
        drop(game);
        let mut app = app(folder);
        open_city(&mut app);
        app
    }

    fn open_city(app: &mut App) {
        let day = day(app).clone();
        let subject = Subject::City(day.cities[0].id);
        subject_dialog::open(&mut app.world_mut().commands(), &day, subject);
        for _ in 0..3 {
            app.update();
        }
    }

    fn move_slider(app: &mut App, value: f32) {
        let world = app.world_mut();
        let mut sliders = world.query_filtered::<Entity, (With<Members>, With<SliderValue>)>();
        let source = sliders.single(world).unwrap();
        world.trigger(ValueChange {
            source,
            value,
            is_final: true,
        });
        app.update();
    }

    fn words(app: &mut App) -> Vec<String> {
        let part = find::<Raising>(app);
        words_in(app, part)
    }

    #[test]
    fn the_slider_says_how_many() {
        let folder = Folder::new("raising");
        let mut app = city_app(&folder);
        // At the beginning, it is as many as possible.
        assert_eq!(
            words(&mut app)[1],
            "1,000 people for 10,000 coins, then 1,000 a day"
        );
        for (value, expected) in [
            (403.7, "400 people for 4,000 coins, then 400 a day"),
            (1.0, "1 person for 10 coins, then 1 a day"),
            (999.0, "1,000 people for 10,000 coins, then 1,000 a day"),
            (250.0, "250 people for 2,500 coins, then 250 a day"),
        ] {
            move_slider(&mut app, value);
            assert_eq!(words(&mut app)[1], expected);
        }

        let world = app.world_mut();
        let mut buttons = world.query_filtered::<(Entity, &Look), Without<Members>>();
        let button = buttons.iter(world).find(|it| *it.1 == Look::Primary);
        let button = button.unwrap().0;
        click(&mut app, button);
        let troop = day(&app).troops[0].clone();
        assert_eq!(
            (troop.members, day(&app).cities[0].population),
            (250, 9_750)
        );
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        assert!(!is_open(&mut app));
        // It stands on the map, and the city there is smaller now.
        let world = app.world_mut();
        let mut figures = world.query::<&Somebody>();
        let units: Vec<_> = figures.iter(world).map(|it| it.0).collect();
        assert!(units.contains(&Unit::Troop(troop.id)));
        let mut cities = world.query::<&cities::City>();
        let city = cities.single(world).unwrap();
        assert_eq!(city.population, 9_750);
        let camp = Vec2::from(troop.place);
        assert!((0.5..6.0).contains(&city.distance(camp)));
        let subject = Subject::Unit(Unit::Troop(troop.id));
        assert_eq!(app.world().resource::<Selected>().0, Some(subject));

        open_city(&mut app);
        let words = words(&mut app);
        assert_eq!(words[1], "");
        assert!(words[2].contains("another one tomorrow"), "{words:?}");
    }
}
