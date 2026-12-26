//! The people of the player's country, in the header. The pill says who leads it, and opens a list
//! of all of them. A click on somebody goes to where they are, and somebody who isn't on the map
//! yet can be placed. This is also where the player introduces others.

use bevy::{prelude::*, text::LineBreak, ui_widgets::Activate};
use world_view_bevy::{
    camera::{Shot, Viewpoint},
    widgets::{
        BRASS, LINE, Look, MUTED, PAPER, bold, button, chevron, popup_from_left, scroll_area, text,
    },
};

use crate::{
    aim::CLOSE,
    colors::CountryColor,
    day::Person,
    founding::{Founding, Step},
    game::Game,
    ids::PersonId,
    menus::{Menu, ShowMenus, spawn_menu},
    names::initials,
};

/// How wide the list is, and how high it is at most, in window pixels.
const WIDTH: f32 = 330.0;
const HEIGHT: f32 = 330.0;

/// How large the round pictures are.
const PICTURE: f32 = 30.0;

pub struct PeopleMenuPlugin;

impl Plugin for PeopleMenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                lock_menu
                    .run_if(resource_exists::<Founding>)
                    .before(ShowMenus),
                list_people.run_if(resource_exists_and_changed::<Game>),
            ),
        );
    }
}

#[derive(Component)]
struct PeopleMenu;

/// Who leads the country, on the pill.
#[derive(Component)]
struct Leader;

/// What has a row for everybody.
#[derive(Component)]
struct List;

/// The row for somebody.
#[derive(Component)]
struct Row(PersonId);

/// The row at the end, for somebody new.
#[derive(Component)]
struct NewRow;

pub fn spawn_people_menu(header: &mut ChildSpawnerCommands) {
    spawn_menu(
        header,
        PeopleMenu,
        popup_from_left(WIDTH),
        |pill| {
            // What doesn't fit is cut off.
            let cut = Node {
                min_width: px(0),
                overflow: Overflow::clip_x(),
                ..default()
            };
            pill.spawn(cut).with_child((
                Leader,
                text("", 13.0, PAPER.with_alpha(0.8)),
                whole_line(),
            ));
            pill.spawn(chevron());
        },
        |popup| {
            popup.spawn((List, scroll_area(HEIGHT)));
            let line = Node {
                height: px(1),
                margin: UiRect::vertical(px(5)),
                ..default()
            };
            popup.spawn((line, BackgroundColor(LINE)));
            let plus = Node {
                width: px(PICTURE),
                justify_content: JustifyContent::Center,
                ..default()
            };
            popup
                .spawn((NewRow, button(Look::Row)))
                .with_children(|row| {
                    row.spawn(plus).with_child(text("+", 18.0, BRASS));
                    row.spawn(text("Introduce somebody", 13.0, PAPER));
                })
                .observe(introduce);
        },
    );
}

/// The text of a single line, however long that is.
fn whole_line() -> impl Bundle {
    let whole = Node {
        flex_shrink: 0.0,
        ..default()
    };
    (whole, TextLayout::linebreak(LineBreak::NoWrap))
}

/// One thing at a time.
fn lock_menu(founding: Res<Founding>, mut menu: Single<&mut Menu, With<PeopleMenu>>) {
    let is_busy = founding.step.is_some();
    if menu.is_locked != is_busy {
        menu.is_locked = is_busy;
    }
}

/// The menu is hidden until somebody leads the country.
fn list_people(
    game: Res<Game>,
    mut place: Single<&mut Node, With<PeopleMenu>>,
    list: Single<Entity, With<List>>,
    mut leader: Single<&mut Text, With<Leader>>,
    mut commands: Commands,
) {
    let day = game.day();
    (place.display, leader.0) = match day.leader() {
        Some(person) => (Display::Flex, format!("{}, {}", person.name, person.title)),
        None => (Display::None, String::new()),
    };
    commands.entity(*list).despawn_related::<Children>();
    let Some(country) = day.country() else {
        return;
    };
    commands.entity(*list).with_children(|list| {
        let people = day.people.iter().filter(|it| it.country == country.id);
        for person in people {
            spawn_row(list, person, country.color);
        }
    });
}

fn spawn_row(list: &mut ChildSpawnerCommands, person: &Person, color: CountryColor) {
    let picture = Node {
        width: px(PICTURE),
        height: px(PICTURE),
        flex_shrink: 0.0,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    let words = Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(1),
        // On the left, whatever is on the right.
        flex_grow: 1.0,
        min_width: px(0),
        overflow: Overflow::clip_x(),
        ..default()
    };
    let color = Color::from(color).darker(0.08);
    list.spawn((Row(person.id), button(Look::Row)))
        .with_children(|row| {
            row.spawn((
                picture,
                BackgroundColor(color),
                BorderColor::all(BRASS.with_alpha(0.7)),
            ))
            .with_child(bold(initials(&person.name), 12.0, Color::WHITE));
            row.spawn(words).with_children(|words| {
                words.spawn((bold(person.name.clone(), 13.0, PAPER), whole_line()));
                words.spawn((text(person.title.clone(), 12.0, MUTED), whole_line()));
            });
            if person.place.is_none() {
                row.spawn((text("Place", 12.0, BRASS), whole_line()));
            }
        })
        .observe(choose);
}

/// Goes to where somebody is, or lets the player place them.
fn choose(
    activate: On<Activate>,
    rows: Query<&Row>,
    game: Res<Game>,
    mut menu: Single<&mut Menu, With<PeopleMenu>>,
    mut founding: ResMut<Founding>,
    mut viewpoint: ResMut<Viewpoint>,
) {
    let person = rows.get(activate.event_target()).ok();
    let Some(person) = person.and_then(|row| game.day().person(row.0)) else {
        return;
    };
    menu.is_open = false;
    match person.place {
        Some(place) => viewpoint.fly_to(Shot {
            center: place.into(),
            height: CLOSE,
        }),
        None => founding.step = Some(Step::Place(person.id)),
    }
}

fn introduce(
    _: On<Activate>,
    mut menu: Single<&mut Menu, With<PeopleMenu>>,
    mut founding: ResMut<Founding>,
) {
    menu.is_open = false;
    founding.step = Some(Step::Person);
}

#[cfg(test)]
mod tests {
    use bevy::input_focus::InputFocus;

    use super::*;
    use crate::{
        data_folder::tests::Folder,
        day::{Day, tests::SPOT},
        game::tests::founded_game,
        menus::MenusPlugin,
    };

    fn app(folder: &Folder) -> App {
        let mut game = founded_game(folder);
        let add = |day: &mut Day| day.add_person("Tom Hale", "General", "Army");
        game.change(add).unwrap();
        let mut app = App::new();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .init_resource::<Founding>()
            .insert_resource(Viewpoint::new(
                Vec2::new(200.0, 150.0),
                Vec2::new(200.0, 150.0),
            ))
            .insert_resource(game)
            .add_plugins((MenusPlugin, PeopleMenuPlugin))
            .add_systems(Startup, |mut commands: Commands| {
                commands.spawn_empty().with_children(spawn_people_menu);
            });
        app.update();
        app.update();
        app
    }

    fn step(app: &App) -> Option<Step> {
        app.world().resource::<Founding>().step
    }

    fn click(app: &mut App, entity: Entity) {
        app.world_mut().trigger(Activate { entity });
        app.update();
    }

    fn rows(app: &mut App) -> Vec<(Entity, PersonId)> {
        let world = app.world_mut();
        let mut rows = world.query::<(Entity, &Row)>();
        rows.iter(world).map(|it| (it.0, it.1.0)).collect()
    }

    #[test]
    fn a_click_goes_to_somebody_or_places_them() {
        let folder = Folder::new("people-menu");
        let mut app = app(&folder);
        let world = app.world_mut();
        let mut leader = world.query_filtered::<&Text, With<Leader>>();
        assert_eq!(leader.single(world).unwrap().0, "Mara Voss, Queen");
        let people = &app.world().resource::<Game>().day().people;
        let ids: Vec<_> = people.iter().map(|it| it.id).collect();
        let listed = rows(&mut app);
        assert_eq!(listed.iter().map(|it| it.1).collect::<Vec<_>>(), ids);

        click(&mut app, listed[0].0);
        assert_eq!(step(&app), None);
        let mut viewpoint = app.world_mut().resource_mut::<Viewpoint>();
        let map = crate::founding::tests::map();
        for _ in 0..600 {
            viewpoint.advance(1.0 / 60.0, Vec2::ZERO, &default(), &map);
        }
        assert!(viewpoint.shot().center.distance(SPOT) < 0.5);

        click(&mut app, listed[1].0);
        assert_eq!(step(&app), Some(Step::Place(ids[1])));
    }

    #[test]
    fn somebody_new_can_come() {
        let folder = Folder::new("somebody-new");
        let mut app = app(&folder);
        let world = app.world_mut();
        let mut found = world.query_filtered::<Entity, With<NewRow>>();
        let new = found.single(world).unwrap();
        click(&mut app, new);
        assert_eq!(step(&app), Some(Step::Person));
        // Until that is done, the menu stays closed.
        let world = app.world_mut();
        let mut menu = world.query_filtered::<&Menu, With<PeopleMenu>>();
        let menu = menu.single(world).unwrap();
        assert!(menu.is_locked && !menu.is_open);
    }
}
