//! The part of a unit's dialog where it forms an army, or a ship a fleet. `armies.rs` has the rules for that, and
//! `ranks.rs` is for how others join it.

use bevy::{
    input::{ButtonState, keyboard::KeyboardInput},
    input_focus::FocusedInput,
    prelude::*,
    text::EditableText,
    ui_widgets::Activate,
};
use world_view_bevy::{
    map::WorldMap,
    widgets::{INK, Look, MUTED, PAPER, bold, button, text, text_field},
};

use crate::{
    cards::{Notice, column},
    dialogs::{Close, ShowParts},
    game::Game,
    ground,
    names::{self, SHORT},
    radial::Selected,
    subject::Subject,
    subject_dialog,
    units::Unit,
};

pub struct MusteringPlugin;

impl Plugin for MusteringPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(muster).add_systems(
            Update,
            show_mustering
                .in_set(ShowParts)
                .run_if(any_with_component::<Mustering>)
                .run_if(resource_exists::<Game>),
        );
    }
}

/// This part of the dialog, with who would be the first one in the army.
#[derive(Component)]
struct Mustering(Unit);

/// The field for the name of the army.
#[derive(Component)]
struct ArmyName;

/// The player wants to have the army.
#[derive(Event)]
struct Muster;

/// Adds this part to a dialog. It is filled in the next frame, and again whenever something has
/// changed. There is nothing in it for somebody who can't be in an army.
pub fn spawn_mustering(dialog: &mut ChildSpawnerCommands, unit: Unit) {
    let node = Node {
        flex_shrink: 0.0,
        ..column(3.0)
    };
    dialog.spawn((Mustering(unit), node)).observe(use_keys);
}

fn show_mustering(game: Res<Game>, part: Single<(Entity, Ref<Mustering>)>, mut commands: Commands) {
    let (entity, mustering) = part.into_inner();
    if !mustering.is_added() && !game.is_changed() {
        return;
    }
    let day = game.day();
    let at_sea = matches!(mustering.0, Unit::Ship(_));
    let mut part = commands.entity(entity);
    part.despawn_children();
    if day.check_enlisting(mustering.0).is_err() {
        return;
    }
    let above = Node {
        margin: UiRect::top(px(20)),
        ..default()
    };
    let row = Node {
        align_items: AlignItems::Center,
        column_gap: px(12),
        margin: UiRect::top(px(7)),
        ..default()
    };
    let around = Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        ..column(0.0)
    };
    part.with_children(|part| {
        let (title, words, button_words) = match at_sea {
            true => (
                "Fleet",
                "Other ships in the same region can join it, and then they all sail together.",
                "Form a fleet",
            ),
            false => (
                "Army",
                "Others in the same region can join it, and then they all travel together.",
                "Form an army",
            ),
        };
        part.spawn((bold(title, 15.0, PAPER), above));
        part.spawn(text(words, 13.0, MUTED));
        part.spawn(row).with_children(|row| {
            // Without any other name, it gets this one.
            let name = day.next_name_for(mustering.0);
            let field = text_field(name, SHORT, names::is_allowed, ArmyName);
            row.spawn(around).with_child(field);
            row.spawn(button(Look::Primary))
                .with_child(bold(button_words, 14.0, INK))
                .observe(|_: On<Activate>, mut commands: Commands| commands.trigger(Muster));
        });
    });
}

/// The Enter key does the same as the button.
fn use_keys(input: On<FocusedInput<KeyboardInput>>, mut commands: Commands) {
    let key = &input.input;
    let is_enter = matches!(key.key_code, KeyCode::Enter | KeyCode::NumpadEnter);
    if is_enter && key.state == ButtonState::Pressed && !key.repeat {
        commands.trigger(Muster);
    }
}

fn muster(
    _: On<Muster>,
    part: Single<&Mustering>,
    field: Single<&EditableText, With<ArmyName>>,
    map: Res<WorldMap>,
    mut game: ResMut<Game>,
    mut selected: ResMut<Selected>,
    mut notice: Single<&mut Text, With<Notice>>,
    mut commands: Commands,
) {
    let unit = part.0;
    let typed = field.value().to_string();
    let result = game.change(|day| {
        let name = match typed.trim() {
            "" => day.next_name_for(unit),
            name => name.into(),
        };
        let place = day.unit(unit).and_then(|it| it.place);
        let region = place.and_then(|it| ground::region_at(&map, it));
        day.form_army(unit, &name, region)
    });
    match result {
        // The next thing to do is to add somebody.
        Ok(army) => {
            let subject = Subject::Unit(Unit::Army(army));
            selected.0 = Some(subject);
            commands.trigger(Close);
            subject_dialog::open(&mut commands, game.day(), subject);
        }
        Err(why) => notice.0 = why,
    }
}

#[cfg(test)]
mod tests {
    use world_view_bevy::widgets::Look;

    use super::*;
    use crate::{
        coast::tests::add_ship,
        data_folder::tests::Folder,
        day::tests::SPOT,
        dialogs::tests::{click, find, is_open, words_in},
        founding::tests::{app, day},
        game::tests::founded_game,
        subject_dialog::SubjectDialog,
    };

    /// Opens the dialog of the first troop, or of the leader.
    fn unit_app(folder: &Folder, is_troop: bool) -> App {
        let mut game = founded_game(folder);
        game.change(|day| day.raise_militia(day.cities[0].id, 100, SPOT + 2.0 * Vec2::X))
            .unwrap();
        drop(game);
        let mut app = app(folder);
        open(&mut app, is_troop);
        app
    }

    fn open(app: &mut App, is_troop: bool) {
        let day = day(app).clone();
        let unit = match is_troop {
            true => Unit::Troop(day.troops[0].id),
            false => Unit::Person(day.people[0].id),
        };
        subject_dialog::open(&mut app.world_mut().commands(), &day, Subject::Unit(unit));
        app.update();
        app.update();
    }

    fn form(app: &mut App, name: &str) {
        let field = find::<ArmyName>(app);
        let world = app.world_mut();
        world.entity_mut(field).insert(EditableText::new(name));
        let mut buttons = world.query::<(Entity, &Look)>();
        let button = buttons.iter(world).find(|it| *it.1 == Look::Primary);
        let button = button.unwrap().0;
        click(app, button);
    }

    fn words(app: &mut App) -> Vec<String> {
        let dialog = find::<SubjectDialog>(app);
        words_in(app, dialog)
    }

    #[test]
    fn a_unit_forms_an_army() {
        let folder = Folder::new("mustering");
        let mut app = unit_app(&folder, true);
        assert!(words(&mut app).contains(&"1st Army".into()));
        form(&mut app, "  ");
        // Now it is about the army.
        let words = words(&mut app);
        assert_eq!(words[..3], ["1st Army", "People", "100"]);
        assert!(words.contains(&"In this army".into()));
        assert!(!words.contains(&"Form an army".into()));
        let army = day(&app).armies[0].id;
        assert_eq!(day(&app).troops[0].army, Some(army));
        let selected = app.world().resource::<Selected>().0;
        assert_eq!(selected, Some(Subject::Unit(Unit::Army(army))));
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
    }

    #[test]
    fn a_ship_forms_a_fleet() {
        let folder = Folder::new("mustering-fleet");
        let mut game = founded_game(&folder);
        let ship = game.change(|day| Ok(add_ship(day, Vec2::new(170.0, 70.0))));
        drop(game);
        let mut app = app(&folder);
        let subject = Subject::Unit(ship.unwrap());
        let day_then = day(&app).clone();
        subject_dialog::open(&mut app.world_mut().commands(), &day_then, subject);
        app.update();
        app.update();
        assert!(words(&mut app).contains(&"1st Fleet".into()));
        assert!(words(&mut app).contains(&"Form a fleet".into()));
        form(&mut app, "  ");
        let fleet = day(&app).armies[0].clone();
        assert!(fleet.at_sea);
        let words = words(&mut app);
        assert!(words.contains(&"In this fleet".into()), "{words:?}");
        assert!(!words.contains(&"Can't be resupplied".into()));
    }

    #[test]
    fn every_army_has_another_name() {
        let folder = Folder::new("army-names");
        let mut app = unit_app(&folder, true);
        form(&mut app, "Old Guard");
        app.world_mut().trigger(Close);
        app.update();
        assert!(!is_open(&mut app));

        open(&mut app, false);
        assert!(words(&mut app).contains(&"1st Army".into()));
        form(&mut app, "old guard");
        let notice = find::<Notice>(&mut app);
        let notice = app.world().get::<Text>(notice).unwrap().0.clone();
        assert_eq!(notice, "There is already an army called Old Guard.");
        assert_eq!(day(&app).armies.len(), 1);
        form(&mut app, "New Guard");
        assert_eq!(day(&app).armies[1].name, "New Guard");
    }

    #[test]
    fn units_of_others_cannot_form_one() {
        let folder = Folder::new("army-of-others");
        let mut app = unit_app(&folder, false);
        let is_there = |app: &mut App| words(app).contains(&"Form an army".into());
        assert!(is_there(&mut app));
        let mut game = app.world_mut().resource_mut::<Game>();
        let red = crate::colors::CountryColor::numbered(0);
        game.change(|day| day.found_country("Borduria", red))
            .unwrap();
        app.update();
        app.update();
        assert!(!is_there(&mut app));
    }
}
