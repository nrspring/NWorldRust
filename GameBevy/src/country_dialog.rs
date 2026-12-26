//! What there is to know about the countries. A click on the country in the header opens this. All
//! countries are in a list on the left. The one that the player chooses there becomes the one that
//! they lead, and what it is like is on the right. This is also where they found others.

use bevy::{
    input_focus::{FocusCause, InputFocus},
    prelude::*,
    text::LineBreak,
    ui::InteractionDisabled,
    ui_widgets::{Activate, ScrollArea},
};
use world_view_bevy::widgets::{
    BRASS, LINE, Lit, Look, MUTED, Modal, PAPER, bold, button, pill_button, text,
};

use crate::{
    cards::{Notice, column, spawn_end, spawn_middle_card},
    day::{Country, Day},
    flag::small_flag,
    founding::{Founding, Step},
    game::Game,
    ids::CountryId,
};

/// How large the dialog is, and how wide the list in it, in window pixels.
const WIDTH: f32 = 760.0;
const HEIGHT: f32 = 460.0;
const LIST_WIDTH: f32 = 236.0;

pub struct CountryDialogPlugin;

impl Plugin for CountryDialogPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(close).add_systems(
            Update,
            (
                lock_opener.run_if(resource_exists::<Founding>),
                (use_key, show_active)
                    .run_if(any_with_component::<Dialog>)
                    .run_if(resource_exists::<Game>),
            ),
        );
    }
}

/// The button in the header.
#[derive(Component)]
struct Opener;

#[derive(Component)]
#[require(Modal)]
struct Dialog;

/// The row for a country.
#[derive(Component)]
struct Row(CountryId);

/// The row at the end, for a new one.
#[derive(Component)]
struct NewRow;

/// What has everything about the country that the player leads.
#[derive(Component)]
struct Details;

/// The player has seen enough.
#[derive(Event)]
struct Close;

/// Adds the button that opens the dialog to the header. `fill` spawns what is on it.
pub fn spawn_opener(
    header: &mut ChildSpawnerCommands,
    fill: impl FnOnce(&mut ChildSpawnerCommands),
) {
    let mut opener = header.spawn((Opener, pill_button()));
    opener.with_children(fill).observe(open);
    // What is next to it gets cut off first.
    opener
        .entry::<Node>()
        .and_modify(|mut node| node.flex_shrink = 0.05);
}

/// One thing at a time.
fn lock_opener(
    founding: Res<Founding>,
    opener: Single<(Entity, Has<InteractionDisabled>), With<Opener>>,
    mut commands: Commands,
) {
    let (opener, is_locked) = *opener;
    match (founding.step.is_some(), is_locked) {
        (true, false) => _ = commands.entity(opener).insert(InteractionDisabled),
        (false, true) => _ = commands.entity(opener).remove::<InteractionDisabled>(),
        _ => {}
    }
}

fn open(
    _: On<Activate>,
    game: Res<Game>,
    dialogs: Query<(), With<Dialog>>,
    mut commands: Commands,
) {
    if !dialogs.is_empty() {
        return;
    }
    let size = Node {
        width: px(WIDTH),
        height: px(HEIGHT),
        max_height: percent(84),
        ..default()
    };
    let dialog = spawn_middle_card(&mut commands, Dialog, size, |card| {
        spawn_list(card, game.day());
        let right = Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            min_width: px(0),
            padding: UiRect::all(px(24)),
            ..column(0.0)
        };
        card.spawn(right).with_children(|right| {
            right.spawn((Details, scrolling(18.0)));
            spawn_end(right, |row| {
                row.spawn(button(Look::Quiet))
                    .with_child(text("Close", 14.0, PAPER))
                    .observe(|_: On<Activate>, mut commands: Commands| commands.trigger(Close));
            });
        });
    });
    // So does a click next to it.
    commands
        .entity(dialog)
        .observe(|click: On<PointerClick>, mut commands: Commands| {
            if click.original_event_target() == click.entity {
                commands.trigger(Close);
            }
        });
}

/// A column that takes all the space that is left, and scrolls when that isn't enough.
fn scrolling(gap: f32) -> impl Bundle {
    let node = Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        min_height: px(0),
        overflow: Overflow::scroll_y(),
        ..column(gap)
    };
    (ScrollArea, node)
}

fn spawn_list(card: &mut ChildSpawnerCommands, day: &Day) {
    let left = Node {
        width: px(LIST_WIDTH),
        flex_shrink: 0.0,
        padding: UiRect::axes(px(10), px(20)),
        border: UiRect::right(px(1)),
        border_radius: BorderRadius::left(px(12)),
        ..column(0.0)
    };
    let title = Node {
        margin: UiRect::new(px(9), px(9), px(0), px(10)),
        ..default()
    };
    let line = Node {
        height: px(1),
        flex_shrink: 0.0,
        margin: UiRect::vertical(px(6)),
        ..default()
    };
    let plus = Node {
        width: px(18),
        justify_content: JustifyContent::Center,
        ..default()
    };
    card.spawn((
        left,
        BackgroundColor(Color::BLACK.with_alpha(0.22)),
        BorderColor::all(LINE.with_alpha(0.07)),
    ))
    .with_children(|left| {
        left.spawn((bold("Countries", 16.0, PAPER), title));
        left.spawn(scrolling(3.0)).with_children(|list| {
            for country in &day.countries {
                spawn_row(list, country);
            }
        });
        left.spawn((line, BackgroundColor(LINE)));
        left.spawn((NewRow, button(Look::Row)))
            .with_children(|row| {
                row.spawn(plus).with_child(text("+", 18.0, BRASS));
                row.spawn(text("New country", 14.0, PAPER));
            })
            .observe(found_another);
    });
}

fn spawn_row(list: &mut ChildSpawnerCommands, country: &Country) {
    // What doesn't fit is cut off.
    let cut = Node {
        min_width: px(0),
        overflow: Overflow::clip_x(),
        ..default()
    };
    let whole = Node {
        flex_shrink: 0.0,
        ..default()
    };
    let line = TextLayout::linebreak(LineBreak::NoWrap);
    list.spawn((Row(country.id), button(Look::Row)))
        .with_children(|row| {
            row.spawn(small_flag(country.color, 12.0));
            let name = text(country.name.clone(), 14.0, PAPER);
            row.spawn(cut).with_child((name, whole, line));
        })
        .observe(choose);
}

/// From now on, the player leads this country.
fn choose(
    activate: On<Activate>,
    rows: Query<&Row>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
) {
    let Ok(Row(id)) = rows.get(activate.event_target()) else {
        return;
    };
    if game.day().player == Some(*id) {
        return;
    }
    if let Err(why) = game.change(|day| day.choose_country(*id)) {
        notice.0 = why;
        return;
    }
    notice.0.clear();
}

fn found_another(_: On<Activate>, mut founding: ResMut<Founding>, mut commands: Commands) {
    founding.step = Some(Step::Country);
    commands.trigger(Close);
}

fn use_key(keys: Res<ButtonInput<KeyCode>>, mut commands: Commands) {
    if keys.just_pressed(KeyCode::Escape) {
        commands.trigger(Close);
    }
}

fn close(
    _: On<Close>,
    dialogs: Query<Entity, With<Dialog>>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    for dialog in &dialogs {
        commands.entity(dialog).despawn();
        // The arrow keys are for the map again.
        focus.clear();
    }
}

/// Lights the row of the country that the player leads, and says what there is to know about it.
fn show_active(
    game: Res<Game>,
    new: Query<(), Added<Dialog>>,
    rows: Query<(Entity, &Row)>,
    details: Single<Entity, With<Details>>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    if new.is_empty() && !game.is_changed() {
        return;
    }
    let day = game.day();
    for (entity, Row(id)) in &rows {
        if day.player != Some(*id) {
            commands.entity(entity).remove::<Lit>();
            continue;
        }
        commands.entity(entity).insert(Lit);
        if !new.is_empty() {
            // The keys are for the list first.
            focus.set(entity, FocusCause::Navigated);
        }
    }
    commands.entity(*details).despawn_children();
    if let Some(country) = day.country() {
        commands
            .entity(*details)
            .with_children(|details| spawn_details(details, day, country));
    }
}

fn spawn_details(details: &mut ChildSpawnerCommands, day: &Day, country: &Country) {
    let title = Node {
        flex_shrink: 0.0,
        align_items: AlignItems::Center,
        column_gap: px(13),
        ..default()
    };
    let name = Node {
        min_width: px(0),
        ..default()
    };
    details.spawn(title).with_children(|title| {
        title.spawn(small_flag(country.color, 24.0));
        title.spawn((bold(country.name.clone(), 23.0, PAPER), name));
    });
    let grid = Node {
        flex_shrink: 0.0,
        flex_wrap: FlexWrap::Wrap,
        column_gap: px(10),
        row_gap: px(10),
        ..default()
    };
    details.spawn(grid).with_children(|grid| {
        for (what, value) in facts(day, country) {
            spawn_fact(grid, what, value);
        }
    });
}

/// What there is to know about a country, each with what it is.
fn facts(day: &Day, country: &Country) -> Vec<(&'static str, String)> {
    let population = day.population_of(country.id);
    vec![("Total population", grouped(population))]
}

fn spawn_fact(grid: &mut ChildSpawnerCommands, what: &str, value: String) {
    let tile = Node {
        min_width: px(190),
        padding: UiRect::axes(px(15), px(12)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(9)),
        ..column(3.0)
    };
    grid.spawn((
        tile,
        BackgroundColor(MUTED.with_alpha(0.08)),
        BorderColor::all(LINE.with_alpha(0.08)),
    ))
    .with_children(|tile| {
        tile.spawn(text(what, 12.0, MUTED));
        tile.spawn(bold(value, 24.0, PAPER));
    });
}

/// A number with commas, such as 1,234,567.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut words = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            words.push(',');
        }
        words.push(digit);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        colors::CountryColor,
        data_folder::tests::Folder,
        day::{Ground, tests::SPOT},
        founding::tests::{app, day, press_on_map, step},
        game::tests::founded_game,
    };

    /// The game with a second country, which has people and cities, and a third one without any.
    /// The player leads the first.
    fn dialog_app(folder: &Folder) -> App {
        let mut game = founded_game(folder);
        game.change(|day| {
            let first = day.player.unwrap();
            day.found_country("Borduria", CountryColor::numbered(0))?;
            let leader = day.add_person("Tom Hale", "King", "Monarch")?;
            for (number, population) in [1_200, 34].into_iter().enumerate() {
                let ground = Ground {
                    place: Vec2::new(60.0, 60.0 + number as f32),
                    region: None,
                    seed: 1,
                };
                day.found_city(&format!("Szohod {number}"), ground)?;
                day.cities.last_mut().unwrap().population = population;
            }
            day.place_person(leader, SPOT, None)?;
            day.found_country("Syldavia", CountryColor::numbered(1))?;
            day.choose_country(first)
        })
        .unwrap();
        drop(game);
        let mut app = app(folder);
        app.add_plugins(CountryDialogPlugin);
        let mut commands = app.world_mut().commands();
        let mut header = commands.spawn_empty();
        header.with_children(|header| spawn_opener(header, |_| {}));
        app.update();
        app
    }

    fn find<T: Component>(app: &mut App) -> Entity {
        let world = app.world_mut();
        let mut found = world.query_filtered::<Entity, With<T>>();
        found.single(world).unwrap()
    }

    fn click(app: &mut App, entity: Entity) {
        app.world_mut().trigger(Activate { entity });
        app.update();
        app.update();
    }

    fn click_opener(app: &mut App) {
        let opener = find::<Opener>(app);
        click(app, opener);
    }

    fn click_row(app: &mut App, number: usize) {
        let id = day(app).countries[number].id;
        let world = app.world_mut();
        let mut rows = world.query::<(Entity, &Row)>();
        let row = rows.iter(world).find(|it| it.1.0 == id).unwrap().0;
        click(app, row);
    }

    fn is_open(app: &mut App) -> bool {
        let world = app.world_mut();
        world.query::<&Dialog>().iter(world).count() > 0
    }

    /// The countries whose rows are lit, and all that it says on the right.
    fn shown(app: &mut App) -> (Vec<CountryId>, Vec<String>) {
        let details = find::<Details>(app);
        let world = app.world_mut();
        let mut rows = world.query_filtered::<&Row, With<Lit>>();
        let lit = rows.iter(world).map(|it| it.0).collect();
        let mut children = world.query::<&Children>();
        let children = children.query(world);
        let parts = children.iter_descendants_depth_first(details);
        let words = parts.filter_map(|it| Some(world.get::<Text>(it)?.0.clone()));
        (lit, words.collect())
    }

    #[test]
    fn the_player_can_lead_another_country() {
        let folder = Folder::new("country-dialog");
        let mut app = dialog_app(&folder);
        assert!(!is_open(&mut app));
        click_opener(&mut app);
        // There is only ever one.
        click_opener(&mut app);
        let ids: Vec<_> = day(&app).countries.iter().map(|it| it.id).collect();
        let words = |words: [&str; 3]| words.map(String::from).to_vec();
        let expected = words(["Aldoria", "Total population", "100"]);
        assert_eq!(shown(&mut app), (vec![ids[0]], expected));

        click_row(&mut app, 1);
        let expected = words(["Borduria", "Total population", "1,234"]);
        assert_eq!(shown(&mut app), (vec![ids[1]], expected));
        assert_eq!(day(&app).leader().unwrap().name, "Tom Hale");
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        assert_eq!(step(&app), None);

        press_on_map(&mut app, KeyCode::Escape);
        assert!(!is_open(&mut app));
        assert_eq!(app.world().resource::<InputFocus>().get(), None);
        assert_eq!(day(&app).player, Some(ids[1]));
    }

    #[test]
    fn a_country_can_be_empty() {
        let folder = Folder::new("empty-country");
        let mut app = dialog_app(&folder);
        click_opener(&mut app);
        click_row(&mut app, 2);
        assert!(is_open(&mut app));
        assert_eq!(step(&app), None);
        assert_eq!(shown(&mut app).1, ["Syldavia", "Total population", "0"]);
    }

    #[test]
    fn the_player_can_found_another_country() {
        let folder = Folder::new("another-country");
        let mut app = dialog_app(&folder);
        click_opener(&mut app);
        let new = find::<NewRow>(&mut app);
        click(&mut app, new);
        assert!(!is_open(&mut app));
        assert_eq!(step(&app), Some(Step::Country));
    }

    #[test]
    fn large_numbers_have_commas() {
        let expected = [
            (0, "0"),
            (999, "999"),
            (1_000, "1,000"),
            (45_678, "45,678"),
            (1_234_567, "1,234,567"),
        ];
        for (number, words) in expected {
            assert_eq!(grouped(number), words);
        }
    }
}
