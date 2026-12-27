//! What there is to know about a city or a unit. This is where the player gives them to another
//! country, and a city raises a militia. `building_dialog.rs` is for buildings such as mines.

use bevy::{
    input_focus::{FocusCause, InputFocus},
    prelude::*,
    ui_widgets::Activate,
};
use world_view_bevy::widgets::{MUTED, PAPER, bold, scroll_area, text};

use crate::{
    cards::{Notice, column},
    day::Day,
    dialogs::{
        Close, CountryRow, light_row, spawn_close, spawn_country_row, spawn_dialog, spawn_facts,
        spawn_heading,
    },
    game::Game,
    raising::{self, RaisingPlugin},
    subject::Subject,
    units::Unit,
};

/// How wide the dialog is, and how high the list of countries is at most, in window pixels.
const WIDTH: f32 = 520.0;
const LIST_HEIGHT: f32 = 200.0;

pub struct SubjectDialogPlugin;

impl Plugin for SubjectDialogPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(RaisingPlugin).add_systems(
            Update,
            show_subject
                .run_if(any_with_component::<SubjectDialog>)
                .run_if(resource_exists::<Game>),
        );
    }
}

/// The dialog, with what it is about.
#[derive(Component)]
pub struct SubjectDialog(Subject);

/// What has everything that can be different after a change.
#[derive(Component)]
struct Details;

pub fn open(commands: &mut Commands, day: &Day, subject: Subject) {
    let size = Node {
        width: px(WIDTH),
        max_height: percent(84),
        padding: UiRect::all(px(24)),
        ..column(0.0)
    };
    let below = |space: f32| Node {
        flex_shrink: 0.0,
        margin: UiRect::top(px(space)),
        ..default()
    };
    spawn_dialog(commands, SubjectDialog(subject), size, |card| {
        let details = Node {
            flex_shrink: 0.0,
            ..column(18.0)
        };
        card.spawn((Details, details));
        if let Subject::City(city) = subject {
            raising::spawn_raising(card, city);
        }
        card.spawn((bold("Country", 15.0, PAPER), below(22.0)));
        let hint = text(hint(subject, day.countries.len()), 13.0, MUTED);
        let mut around = below(3.0);
        around.margin.bottom = px(9);
        card.spawn((hint, around));
        // It gets lower when the window is too low for all of it.
        card.spawn(scroll_area(LIST_HEIGHT)).with_children(|list| {
            for country in &day.countries {
                spawn_country_row(list, country).observe(choose);
            }
        });
        spawn_close(card);
    });
}

fn hint(subject: Subject, countries: usize) -> &'static str {
    match subject {
        _ if countries < 2 => {
            "There is no other one yet. A click on your country in the header lets you add one."
        }
        Subject::City(_) => "Choose who it belongs to. The region around it goes with it.",
        Subject::Unit(Unit::Ship(_)) => "Choose who it belongs to.",
        Subject::Unit(_) => "Choose who they belong to.",
        Subject::Building(_) => "It belongs to whoever owns the region around it.",
    }
}

fn choose(
    activate: On<Activate>,
    rows: Query<&CountryRow>,
    dialog: Single<&SubjectDialog>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
) {
    let Ok(CountryRow(id)) = rows.get(activate.event_target()) else {
        return;
    };
    let SubjectDialog(subject) = **dialog;
    let about = subject.about(game.day());
    if about.is_some_and(|it| it.country.is_some_and(|it| it.id == *id)) {
        return;
    }
    let result = game.change(|day| subject.assign(day, *id));
    notice.0 = result.err().unwrap_or_default();
}

fn show_subject(
    game: Res<Game>,
    dialog: Single<Ref<SubjectDialog>>,
    rows: Query<(Entity, &CountryRow)>,
    details: Single<Entity, With<Details>>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    if !dialog.is_added() && !game.is_changed() {
        return;
    }
    let Some(about) = dialog.0.about(game.day()) else {
        commands.trigger(Close);
        return;
    };
    let row = light_row(&rows, about.country.map(|it| it.id), &mut commands);
    if let Some(row) = row.filter(|_| dialog.is_added()) {
        focus.set(row, FocusCause::Navigated);
    }
    commands
        .entity(*details)
        .despawn_children()
        .with_children(|details| {
            spawn_heading(details, about.country.map(|it| it.color), about.name);
            spawn_facts(details, about.facts);
        });
}

#[cfg(test)]
mod tests {
    use world_view_bevy::models::TeamColor;

    use super::*;
    use crate::{
        colors::CountryColor,
        data_folder::tests::Folder,
        dialogs::tests::{click_row, find, is_open, lit_rows, words_in},
        founding::tests::{app, day, press_on_map},
        game::tests::founded_game,
        people::Somebody,
        towns::NameSign,
    };

    /// A game with a second country that has nothing yet. The player leads that one.
    fn dialog_app(folder: &Folder, subject: impl FnOnce(&Day) -> Subject) -> App {
        let mut game = founded_game(folder);
        let red = CountryColor::numbered(0);
        game.change(|day| day.found_country("Borduria", red))
            .unwrap();
        drop(game);
        let mut app = app(folder);
        let subject = subject(day(&app));
        let opened = day(&app).clone();
        open(&mut app.world_mut().commands(), &opened, subject);
        app.update();
        app.update();
        app
    }

    fn shown(app: &mut App) -> Vec<String> {
        let details = find::<Details>(app);
        words_in(app, details)
    }

    #[test]
    fn a_city_can_get_another_country() {
        let folder = Folder::new("city-dialog");
        let mut app = dialog_app(&folder, |day| Subject::City(day.cities[0].id));
        let ids: Vec<_> = day(&app).countries.iter().map(|it| it.id).collect();
        assert_eq!(shown(&mut app), ["Port Aldor", "Population", "10,000"]);
        assert_eq!(lit_rows(&mut app), [ids[0]]);

        click_row(&mut app, ids[1]);
        assert_eq!(lit_rows(&mut app), [ids[1]]);
        assert_eq!(day(&app).cities[0].country, ids[1]);
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        let world = app.world_mut();
        let sign = world.query::<&NameSign>().single(world).unwrap();
        assert_eq!(sign.color, CountryColor::numbered(0));

        press_on_map(&mut app, KeyCode::Escape);
        assert!(!is_open(&mut app));
    }

    #[test]
    fn a_person_can_get_another_country() {
        let folder = Folder::new("person-dialog");
        let mut app = dialog_app(&folder, |day| Subject::Unit(Unit::Person(day.people[0].id)));
        let expected = [
            "Mara Voss",
            "Title",
            "Queen",
            "Type of title",
            "Monarch",
            "Moves left today",
            "150 of 150",
        ];
        assert_eq!(shown(&mut app), expected);
        let borduria = day(&app).player.unwrap();
        assert!(day(&app).leader().is_none());
        click_row(&mut app, borduria);
        assert_eq!(lit_rows(&mut app), [borduria]);
        assert_eq!(day(&app).leader().unwrap().name, "Mara Voss");
        let world = app.world_mut();
        let mut figures = world.query_filtered::<&TeamColor, With<Somebody>>();
        let red = CountryColor::numbered(0).into();
        assert_eq!(figures.single(world).unwrap().0, red);
    }
}
