//! What there is to know about the countries. A click on the country in the header opens this. All
//! countries are in a list on the left. The one that the player chooses there becomes the one that
//! they lead, and what it is like is on the right. They can give it another color there, and
//! ammunition to all of its units, or trade with the others. This is also where they found more.

use bevy::{
    input_focus::{FocusCause, InputFocus},
    prelude::*,
    ui_widgets::Activate,
};
use world_view_bevy::{
    controls::Keys,
    widgets::{BRASS, LINE, Look, PAPER, bold, button, pill_button, text},
};

use crate::{
    cards::{Notice, column, spawn_end},
    day::{Country, Day},
    dialogs::{
        Close, CountryRow, Fact, Opener, ShowDialogs, grouped, light_row, scrolling,
        spawn_close_button, spawn_country_row, spawn_dialog, spawn_facts, spawn_heading,
        spawn_tiles,
    },
    flag::Cloth,
    founding::{Founding, Step},
    game::Game,
    palette::{Palette, spawn_palette},
    resupplying,
    trade_dialog::spawn_trade_button,
};

/// How large the dialog is, and how wide the list in it, in window pixels.
const WIDTH: f32 = 760.0;
const HEIGHT: f32 = 700.0;
const LIST_WIDTH: f32 = 236.0;

pub struct CountryDialogPlugin;

impl Plugin for CountryDialogPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                use_key
                    .run_if(resource_exists::<Founding>)
                    .run_if(resource_exists::<Game>),
                (recolor, show_active)
                    .chain()
                    .in_set(ShowDialogs)
                    .run_if(any_with_component::<CountryDialog>)
                    .run_if(resource_exists::<Game>),
            ),
        );
    }
}

/// The button in the header.
#[derive(Component)]
#[require(Opener)]
struct CountryButton;

#[derive(Component)]
struct CountryDialog;

/// The row at the end, for a new one.
#[derive(Component)]
struct NewRow;

/// What has everything about the country that the player leads.
#[derive(Component)]
struct Details;

/// The colors that it can have.
#[derive(Component)]
struct CountryPalette;

/// Adds the button that opens the dialog to the header. `fill` spawns what is on it.
pub fn spawn_opener(
    header: &mut ChildSpawnerCommands,
    fill: impl FnOnce(&mut ChildSpawnerCommands),
) {
    let mut opener = header.spawn((CountryButton, pill_button()));
    opener.with_children(fill).observe(open);
    // What is next to it gets cut off first.
    opener
        .entry::<Node>()
        .and_modify(|mut node| node.flex_shrink = 0.05);
}

fn open(
    _: On<Activate>,
    game: Res<Game>,
    dialogs: Query<(), With<CountryDialog>>,
    mut commands: Commands,
) {
    if dialogs.is_empty() {
        spawn_country_dialog(&mut commands, game.day());
    }
}

/// The C key does what a click on the button does. It doesn't work while a dialog is open.
fn use_key(keys: Keys, founding: Res<Founding>, game: Res<Game>, mut commands: Commands) {
    let day = game.day();
    if keys.just_pressed(KeyCode::KeyC) && founding.step.is_none() && day.country().is_some() {
        spawn_country_dialog(&mut commands, day);
    }
}

fn spawn_country_dialog(commands: &mut Commands, day: &Day) {
    let size = Node {
        width: px(WIDTH),
        height: px(HEIGHT),
        max_height: percent(90),
        ..default()
    };
    spawn_dialog(commands, CountryDialog, size, |card| {
        spawn_list(card, day);
        let right = Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            min_width: px(0),
            padding: UiRect::all(px(24)),
            ..column(0.0)
        };
        card.spawn(right).with_children(|right| {
            right.spawn((Details, scrolling(18.0)));
            if let Some(country) = day.country() {
                let below = Node {
                    flex_shrink: 0.0,
                    margin: UiRect::top(px(16)),
                    ..default()
                };
                right.spawn(below).with_children(|below| {
                    spawn_palette(below, "Color", country.color, CountryPalette);
                });
            }
            spawn_end(right, |row| {
                if day.country().is_some() {
                    spawn_trade_button(row, day);
                    resupplying::spawn_button_for_everybody(row);
                }
                spawn_close_button(row);
            });
        });
    });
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
                spawn_country_row(list, country).observe(choose);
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

/// From now on, the player leads this country.
fn choose(
    activate: On<Activate>,
    rows: Query<&CountryRow>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
) {
    let Ok(CountryRow(id)) = rows.get(activate.event_target()) else {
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

/// Gives the country that the player leads the color that they have chosen.
fn recolor(
    palette: Query<&mut Palette, (With<CountryPalette>, Changed<Palette>)>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
) {
    let Some((id, color)) = game.day().country().map(|it| (it.id, it.color)) else {
        return;
    };
    for mut palette in palette {
        let chosen = palette.0;
        if chosen == color {
            continue;
        }
        notice.0.clear();
        if let Err(why) = game.change(|day| day.recolor(id, chosen)) {
            notice.0 = why;
            *palette = Palette(color);
        }
    }
}

fn found_another(_: On<Activate>, mut founding: ResMut<Founding>, mut commands: Commands) {
    founding.step = Some(Step::Country);
    commands.trigger(Close);
}

/// Lights the row of the country that the player leads, and says what there is to know about it.
fn show_active(
    game: Res<Game>,
    new: Query<(), Added<CountryDialog>>,
    rows: Query<(Entity, &CountryRow)>,
    details: Single<Entity, With<Details>>,
    mut palette: Query<&mut Palette, With<CountryPalette>>,
    children: Query<&Children>,
    mut flags: Query<&mut Cloth>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    if new.is_empty() && !game.is_changed() {
        return;
    }
    let day = game.day();
    let row = light_row(&rows, day.player, &mut commands);
    if let Some(row) = row.filter(|_| !new.is_empty()) {
        // The keys are for the list first.
        focus.set(row, FocusCause::Navigated);
    }
    for (row, CountryRow(id)) in &rows {
        let country = day.country_by(*id);
        for part in children.iter_descendants(row) {
            if let (Ok(mut flag), Some(country)) = (flags.get_mut(part), country) {
                flag.set_if_neq(Cloth(country.color));
            }
        }
    }
    commands.entity(*details).despawn_children();
    if let Some(country) = day.country() {
        for mut palette in &mut palette {
            palette.set_if_neq(Palette(country.color));
        }
        commands.entity(*details).with_children(|details| {
            spawn_heading(details, Some(country.color), &country.name);
            spawn_facts(details, facts(day, country));
            details.spawn(bold("Resources", 15.0, PAPER));
            let amounts = country.stock.amounts().into_iter();
            let amounts = amounts.map(|(what, amount)| (what, grouped(amount)));
            // Three in a row.
            spawn_tiles(details, 130.0, amounts.collect());
        });
    }
}

fn facts(day: &Day, country: &Country) -> Vec<Fact> {
    let population = day.population_of(country.id);
    vec![("Total population", grouped(population))]
}

#[cfg(test)]
mod tests {
    use std::fs;

    use world_view_bevy::models::TeamColor;

    use super::*;
    use crate::{
        colors::CountryColor,
        data_folder::{self, tests::Folder},
        day::{Ground, tests::SPOT},
        dialogs::tests::{click, click_row, find, is_open, lit_rows, words_in},
        founding::tests::{app, day, press_on_map, step},
        game::tests::founded_game,
        ids::CountryId,
        palette::tests::click_color,
        towns::NameSign,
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

    fn click_opener(app: &mut App) {
        let opener = find::<CountryButton>(app);
        click(app, opener);
    }

    /// The countries whose rows are lit, and what it says on the right about the country, without
    /// its resources.
    fn shown(app: &mut App) -> (Vec<CountryId>, Vec<String>) {
        let details = find::<Details>(app);
        let mut words = words_in(app, details);
        let resources = words.iter().position(|it| it == "Resources").unwrap();
        words.truncate(resources);
        (lit_rows(app), words)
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
        let expected = words(["Aldoria", "Total population", "10,000"]);
        assert_eq!(shown(&mut app), (vec![ids[0]], expected));

        click_row(&mut app, ids[1]);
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
        let syldavia = day(&app).countries[2].id;
        click_row(&mut app, syldavia);
        assert!(is_open(&mut app));
        assert_eq!(step(&app), None);
        assert_eq!(shown(&mut app).1, ["Syldavia", "Total population", "0"]);
    }

    #[test]
    fn says_what_a_country_has() {
        let folder = Folder::new("stock");
        let mut app = dialog_app(&folder);
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            day.countries[0].stock.wood = 2_500;
            day.countries[0].stock.sulphur = 7;
            Ok(())
        })
        .unwrap();
        click_opener(&mut app);
        let details = find::<Details>(&mut app);
        let words = words_in(&mut app, details);
        let expected = [
            "Resources",
            "Coin",
            "100,000",
            "Wood",
            "2,500",
            "Stone",
            "100,000",
            "Iron",
            "100,000",
            "Oil",
            "100,000",
            "Sulphur",
            "7",
            "Gunpowder",
            "100,000",
            "Bullets",
            "100,000",
            "Cannon balls",
            "10,000",
            "Light cannons",
            "200",
            "Medium cannons",
            "200",
            "Heavy cannons",
            "200",
        ];
        assert_eq!(words[3..], expected);
    }

    #[test]
    fn the_c_key_opens_the_dialog() {
        let folder = Folder::new("country-key");
        let mut app = dialog_app(&folder);
        press_on_map(&mut app, KeyCode::KeyC);
        assert!(is_open(&mut app));
        // There is only ever one.
        press_on_map(&mut app, KeyCode::KeyC);
        find::<CountryDialog>(&mut app);
        press_on_map(&mut app, KeyCode::Escape);
        assert!(!is_open(&mut app));

        // Not while something else is being done.
        app.world_mut().resource_mut::<Founding>().step = Some(Step::Country);
        app.update();
        press_on_map(&mut app, KeyCode::KeyC);
        assert!(!is_open(&mut app));
    }

    #[test]
    fn a_country_can_get_another_color() {
        let folder = Folder::new("recolor");
        let mut app = dialog_app(&folder);
        let before: Vec<_> = day(&app)
            .countries
            .iter()
            .map(|it| (it.id, it.color))
            .collect();
        let colors = |app: &App| {
            let countries = day(app).countries.iter();
            countries.map(|it| it.color).collect::<Vec<_>>()
        };
        click_opener(&mut app);
        let new = CountryColor::numbered(7);
        click_color(&mut app, new);
        let expected = [new, before[1].1, before[2].1];
        assert_eq!(colors(&app), expected);
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));

        // The flags in the list, the name of the city and the figure on the map follow.
        app.update();
        let world = app.world_mut();
        let mut rows = world.query::<(&CountryRow, &Children)>();
        for (CountryRow(id), parts) in rows.iter(world) {
            let mut flags = parts.iter().filter_map(|it| world.get::<Cloth>(it));
            let index = before.iter().position(|it| it.0 == *id).unwrap();
            assert_eq!(flags.next().unwrap().0, expected[index]);
        }
        let mut signs = world.query::<&NameSign>();
        let sign = signs.iter(world).find(|it| it.name == "Port Aldor");
        assert_eq!(sign.unwrap().color, new);
        let mut figures = world.query::<&TeamColor>();
        assert!(figures.iter(world).any(|it| it.0 == Color::from(new)));

        // Another country keeps its own color when the player chooses that country.
        click_row(&mut app, before[1].0);
        assert_eq!(colors(&app), expected);
        let world = app.world_mut();
        let palette = world.query::<&Palette>().single(world).unwrap();
        assert_eq!(palette.0, before[1].1);
    }

    #[test]
    fn a_color_that_cannot_be_saved_is_not_there() {
        let folder = Folder::new("unsaved-color");
        let mut app = dialog_app(&folder);
        click_opener(&mut app);
        let before = day(&app).clone();
        let saves = data_folder::saves(&folder.0);
        fs::remove_dir_all(&saves).unwrap();
        fs::write(&saves, "").unwrap();
        click_color(&mut app, CountryColor::numbered(7));
        assert_eq!(*day(&app), before);
        let world = app.world_mut();
        let palette = world.query::<&Palette>().single(world).unwrap();
        assert_eq!(palette.0, before.countries[0].color);
        let mut notices = world.query_filtered::<&Text, With<Notice>>();
        assert!(notices.single(world).unwrap().contains("couldn't be saved"));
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
}
