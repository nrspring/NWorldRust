//! What there is to know about a city or a unit. This is where the player gives them to another
//! country, says whether they can be resupplied, lets a city raise a militia, gives units ammunition, puts cannons
//! on ships, and puts units into armies and fleets.
//! `building_dialog.rs` is for buildings such as mines.

use bevy::{
    input_focus::{FocusCause, InputFocus},
    prelude::*,
    ui_widgets::{Activate, ScrollArea},
};
use world_view_bevy::widgets::{MUTED, PAPER, bold, text};

use crate::{
    arming_part::{self, ArmingPartPlugin},
    cards::{Notice, column},
    cargo_part::{self, CargoPartPlugin},
    day::Day,
    dialogs::{
        Close, CountryRow, ShowDialogs, light_row, spawn_close, spawn_country_row, spawn_dialog,
        spawn_facts, spawn_heading,
    },
    game::Game,
    mending_part::{self, MendingPartPlugin},
    mustering::{self, MusteringPlugin},
    raising::{self, RaisingPlugin},
    ranks::{self, RanksPlugin},
    resupplying::{self, ResupplyingPlugin},
    subject::Subject,
    supply_switch::{self, SupplySwitchPlugin},
    units::Unit,
};

/// How wide the dialog is, in window pixels. The one for an army has two lists next to each other.
const WIDTH: f32 = 520.0;
const ARMY_WIDTH: f32 = 860.0;

pub struct SubjectDialogPlugin;

impl Plugin for SubjectDialogPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            RaisingPlugin,
            SupplySwitchPlugin,
            MusteringPlugin,
            RanksPlugin,
            ResupplyingPlugin,
            ArmingPartPlugin,
            MendingPartPlugin,
            CargoPartPlugin,
        ))
        .add_systems(
            Update,
            show_subject
                .in_set(ShowDialogs)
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
    let is_army = matches!(subject, Subject::Unit(Unit::Army(_)));
    let size = Node {
        width: px(if is_army { ARMY_WIDTH } else { WIDTH }),
        max_height: percent(90),
        padding: UiRect::all(px(24)),
        ..column(0.0)
    };
    spawn_dialog(commands, SubjectDialog(subject), size, |card| {
        let details = Node {
            flex_shrink: 0.0,
            ..column(18.0)
        };
        card.spawn((Details, details));
        // All of this scrolls when the window is too low for it.
        let rest = Node {
            min_height: px(0),
            overflow: Overflow::scroll_y(),
            ..column(0.0)
        };
        card.spawn((ScrollArea, rest))
            .with_children(|rest| spawn_rest(rest, day, subject));
        spawn_close(card);
    });
}

/// Everything that the player can change.
fn spawn_rest(card: &mut ChildSpawnerCommands, day: &Day, subject: Subject) {
    let below = |space: f32| Node {
        flex_shrink: 0.0,
        margin: UiRect::top(px(space)),
        ..default()
    };
    let at_sea = match subject {
        Subject::Unit(Unit::Army(army)) => day.army(army).map(|it| it.at_sea),
        _ => None,
    };
    if let (Subject::Unit(Unit::Army(army)), Some(at_sea)) = (subject, at_sea) {
        ranks::spawn_ranks(card, army, at_sea);
    }
    // Each of these is empty for those who don't need it.
    if let Subject::Unit(unit @ (Unit::Ship(_) | Unit::Troop(_) | Unit::Army(_))) = subject {
        mending_part::spawn_mending(card, unit);
        arming_part::spawn_arming(card, unit);
        resupplying::spawn_resupply(card, unit);
        cargo_part::spawn_cargo(card, unit);
    }
    if subject.can_be_cut_off(day) {
        let around = Node {
            flex_direction: FlexDirection::Column,
            ..below(18.0)
        };
        card.spawn(around)
            .with_children(|part| supply_switch::spawn_supply_switch(part, day, subject));
    }
    if let Subject::City(city) = subject {
        raising::spawn_raising(card, city);
    }
    if let Subject::Unit(unit @ (Unit::Person(_) | Unit::Troop(_) | Unit::Ship(_))) = subject {
        mustering::spawn_mustering(card, unit);
    }
    card.spawn((bold("Country", 15.0, PAPER), below(22.0)));
    let words = match at_sea {
        Some(true) if day.countries.len() > 1 => "Choose who it belongs to, with all of its ships.",
        _ => hint(subject, day.countries.len()),
    };
    let hint = text(words, 13.0, MUTED);
    let mut around = below(3.0);
    around.margin.bottom = px(9);
    card.spawn((hint, around));
    for country in &day.countries {
        spawn_country_row(card, country).observe(choose);
    }
}

fn hint(subject: Subject, countries: usize) -> &'static str {
    match subject {
        _ if countries < 2 => {
            "There is no other one yet. A click on your country in the header lets you add one."
        }
        Subject::City(_) => "Choose who it belongs to. The region around it goes with it.",
        Subject::Unit(Unit::Ship(_)) => "Choose who it belongs to, with everybody on it.",
        Subject::Unit(Unit::Army(_)) => "Choose who it belongs to, with everybody in it.",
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
    use bevy::{ui::Checked, ui_widgets::ValueChange};
    use world_view_bevy::models::TeamColor;

    use super::*;
    use crate::{
        colors::CountryColor,
        data_folder::tests::Folder,
        day::tests::SPOT,
        dialogs::tests::{click_row, find, is_open, lit_rows, words_in},
        founding::tests::{app, day, press_on_map},
        game::tests::founded_game,
        people::{Somebody, tests::load_figures},
        signs::CutOffIcon,
        supply_switch::SupplySwitch,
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

    /// Uses the switch for supplies. Returns whether it is on after that, and how many of the signs
    /// on the map show that something is wrong.
    fn supply(app: &mut App, value: bool) -> (bool, usize) {
        let source = find::<SupplySwitch>(app);
        app.world_mut().trigger(ValueChange {
            source,
            value,
            is_final: true,
        });
        for _ in 0..3 {
            app.update();
        }
        let world = app.world_mut();
        let mut icons = world.query_filtered::<&Node, With<CutOffIcon>>();
        let shown = icons.iter(world).filter(|it| it.display != Display::None);
        let shown = shown.count();
        (world.get::<Checked>(source).is_some(), shown)
    }

    #[test]
    fn a_city_and_a_troop_can_be_cut_off() {
        let folder = Folder::new("supply-dialog");
        let mut app = dialog_app(&folder, |day| Subject::City(day.cities[0].id));
        assert_eq!(supply(&mut app, false), (false, 1));
        assert!(day(&app).cities[0].cut_off);
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        assert_eq!(supply(&mut app, true), (true, 0));
        assert!(!day(&app).cities[0].cut_off);
        press_on_map(&mut app, KeyCode::Escape);

        let mut militia = None;
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            day.choose_country(day.countries[0].id)?;
            militia = Some(day.raise_militia(day.cities[0].id, 100, SPOT + Vec2::X)?);
            Ok(())
        })
        .unwrap();
        app.update();
        load_figures(&mut app);
        let subject = Subject::Unit(Unit::Troop(militia.unwrap()));
        let now = day(&app).clone();
        open(&mut app.world_mut().commands(), &now, subject);
        app.update();
        app.update();
        assert_eq!(supply(&mut app, false), (false, 1));
        assert!(day(&app).troops[0].cut_off);
        assert!(subject.about(day(&app)).unwrap().is_cut_off);
        press_on_map(&mut app, KeyCode::Escape);

        // Nobody else can.
        let person = Subject::Unit(Unit::Person(now.people[0].id));
        open(&mut app.world_mut().commands(), &now, person);
        app.update();
        let world = app.world_mut();
        assert_eq!(world.query::<&SupplySwitch>().iter(world).count(), 0);
        let mut game = world.resource_mut::<Game>();
        assert!(game.change(|day| person.set_cut_off(day, true)).is_err());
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
