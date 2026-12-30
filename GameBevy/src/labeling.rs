//! Writing on the map, wherever the player wants: the names of peaks and roads, or anything else.
//! A click opens a card that asks what the label should say, and shows it there already. As long as
//! the card is there, a click elsewhere moves the label. A click on another label changes that one.
//! This goes on until the player ends it. `build_dialog.rs` begins with it, and so does the L key.
//! `map_labels.rs` shows the labels.

use bevy::{
    input::{ButtonState, keyboard::KeyboardInput},
    input_focus::{FocusCause, FocusedInput, InputFocus},
    prelude::*,
    text::EditableText,
    ui_widgets::Activate,
};
use world_view_bevy::{
    Step as Phase,
    camera::Viewpoint,
    controls::{Clicks, Keys, Pointer},
    map::WorldMap,
    sight::meet,
    widgets::{INK, Lit, Look, MUTED, PAPER, bold, button, filled_text_field, options, text},
};

use crate::{
    aim::Aiming,
    cards::{Form, Notice, column, spawn_end, spawn_low_card, spawn_low_title},
    day::LabelSize,
    dialogs::DialogKeys,
    founding::{Founding, GoBack, Step},
    game::{Game, can_change},
    ground,
    ids::LabelId,
    map_labels::Shown,
    names::{LONG, is_allowed_on_label},
};

pub struct LabelingPlugin;

impl Plugin for LabelingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Labeling>().add_systems(
            Update,
            (
                use_key
                    .before(Phase::Navigate)
                    .before(DialogKeys)
                    .run_if(can_change),
                point.in_set(Aiming::Aim),
                use_click
                    .in_set(Aiming::Click)
                    .run_if(resource_exists::<Game>),
                (show_card, read_card)
                    .chain()
                    .in_set(Aiming::Show)
                    .before(Phase::Show),
            ),
        );
    }
}

/// What a click would be about.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Aimed {
    Place(Vec2),
    Label(LabelId),
}

/// The label that the player is busy with.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    /// The one that it changes, if it isn't new.
    pub id: Option<LabelId>,
    pub place: Vec2,
    pub size: LabelSize,
    words: String,
}

impl Draft {
    /// There is always something to see.
    pub fn shown_words(&self) -> &str {
        match self.words.trim() {
            "" => "New label",
            words => words,
        }
    }
}

#[derive(Resource, Default, PartialEq)]
pub struct Labeling {
    aimed: Option<Aimed>,
    pub draft: Option<Draft>,
    /// The size of the last one. The next one probably has the same.
    size: LabelSize,
    /// What a click would do, in words.
    pub note: Option<String>,
}

impl Labeling {
    /// The label that a click would change.
    pub fn pointed_at(&self) -> Option<LabelId> {
        match self.aimed {
            Some(Aimed::Label(id)) => Some(id),
            _ => None,
        }
    }
}

/// The card, with the label that it is for.
#[derive(Component)]
struct Card(Option<LabelId>);

#[derive(Component)]
struct WordsField;

/// The button for a size. The one that is lit is chosen.
#[derive(Component)]
struct SizeButton(LabelSize);

/// The L key begins with this, and also ends it.
fn use_key(keys: Keys, game: Res<Game>, mut founding: ResMut<Founding>, mut commands: Commands) {
    if !keys.just_pressed(KeyCode::KeyL) || game.day().missing().is_some() {
        return;
    }
    match founding.step {
        None => founding.step = Some(Step::Labels),
        Some(Step::Labels) => commands.trigger(GoBack),
        Some(_) => {}
    }
}

/// Finds out what a click would do.
fn point(
    founding: Res<Founding>,
    pointer: Pointer,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    labels: Query<&Shown>,
    mut labeling: ResMut<Labeling>,
) {
    let size = labeling.size;
    if founding.step != Some(Step::Labels) {
        labeling.set_if_neq(Labeling { size, ..default() });
        return;
    }
    let cursor = pointer.position().filter(|_| pointer.is_on_map());
    let aimed = cursor.and_then(|cursor| {
        let mut labels = labels.iter();
        let label = labels.find_map(|it| {
            it.id
                .filter(|_| it.area.is_some_and(|it| it.contains(cursor)))
        });
        if let Some(id) = label {
            return Some(Aimed::Label(id));
        }
        let place = meet(&map, viewpoint.sight(cursor))?.xz();
        let is_good = ground::is_in_sight(&map, place);
        is_good.then_some(Aimed::Place(place))
    });
    let note = match (aimed, &labeling.draft) {
        (Some(Aimed::Label(_)), _) => "Changes this label",
        (_, Some(_)) => "Another click moves the label",
        (_, None) => "Click wherever there should be a label",
    };
    let draft = labeling.draft.clone();
    labeling.set_if_neq(Labeling {
        aimed,
        draft,
        size,
        note: Some(note.into()),
    });
}

fn use_click(
    founding: Res<Founding>,
    game: Res<Game>,
    mut clicks: Clicks,
    mut labeling: ResMut<Labeling>,
) {
    let is_wanted = founding.step == Some(Step::Labels);
    if clicks.next(is_wanted).is_none() {
        return;
    }
    let size = labeling.size;
    match labeling.aimed {
        Some(Aimed::Label(id)) => {
            let label = game.day().labels.iter().find(|it| it.id == id);
            labeling.draft = label.map(|it| Draft {
                id: Some(id),
                place: it.place.into(),
                size: it.size,
                words: it.words.clone(),
            });
        }
        Some(Aimed::Place(place)) => match &mut labeling.draft {
            Some(draft) => draft.place = place,
            None => {
                labeling.draft = Some(Draft {
                    id: None,
                    place,
                    size,
                    words: String::new(),
                });
            }
        },
        None => {}
    }
}

fn show_card(
    labeling: Res<Labeling>,
    cards: Query<(Entity, &Card)>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    let draft = labeling.draft.as_ref();
    let mut is_there = false;
    for (entity, card) in &cards {
        if draft.is_some_and(|it| it.id == card.0) {
            is_there = true;
        } else {
            commands.entity(entity).despawn();
            focus.clear();
        }
    }
    if let Some(draft) = draft.filter(|_| !is_there) {
        spawn_label_card(&mut commands, draft);
    }
}

/// Shows on the map what the player is typing.
fn read_card(
    cards: Query<&Card>,
    field: Option<Single<&EditableText, With<WordsField>>>,
    mut labeling: ResMut<Labeling>,
) {
    let (Some(field), Ok(card)) = (field, cards.single()) else {
        return;
    };
    let draft = labeling.draft.as_ref().filter(|it| it.id == card.0);
    let typed = field.value().to_string();
    if draft.is_some_and(|it| it.words != typed)
        && let Some(draft) = &mut labeling.draft
    {
        draft.words = typed;
    }
}

fn spawn_label_card(commands: &mut Commands, draft: &Draft) {
    let row = Node {
        margin: UiRect::top(px(12)),
        column_gap: px(12),
        ..default()
    };
    let part = |grow: f32| Node {
        flex_grow: grow,
        ..column(5.0)
    };
    let is_new = draft.id.is_none();
    let card = spawn_low_card(commands, Card(draft.id), Form, |card| {
        let title = match is_new {
            true => "Write on the map",
            false => "Change this label",
        };
        spawn_low_title(card, None, title);
        card.spawn(row).with_children(|row| {
            let words = Node {
                flex_basis: px(0),
                min_width: px(0),
                ..part(1.0)
            };
            row.spawn(words).with_children(|part| {
                part.spawn(text("What it says", 12.0, MUTED));
                part.spawn(filled_text_field(
                    &draft.words,
                    "Eagle Peak",
                    LONG,
                    is_allowed_on_label,
                    WordsField,
                ));
            });
            row.spawn(part(0.0)).with_children(|part| {
                part.spawn(text("Size", 12.0, MUTED));
                part.spawn(options()).with_children(|sizes| {
                    for size in LabelSize::ALL {
                        let mut choice = sizes.spawn((SizeButton(size), button(Look::Option)));
                        if size == draft.size {
                            choice.insert(Lit);
                        }
                        choice
                            .with_child(text(size.name(), 13.0, PAPER))
                            .observe(choose_size);
                    }
                });
            });
        });
        spawn_end(card, |row| {
            row.spawn(button(Look::Quiet))
                .with_child(text("Cancel", 14.0, PAPER))
                .observe(|_: On<Activate>, mut labeling: ResMut<Labeling>| labeling.draft = None);
            if !is_new {
                row.spawn(button(Look::Quiet))
                    .with_child(text("Remove", 14.0, PAPER))
                    .observe(remove);
            }
            row.spawn(button(Look::Primary))
                .with_child(bold("Save", 14.0, INK))
                .observe(|_: On<Activate>, mut commands: Commands| {
                    commands.run_system_cached(save);
                });
        });
    });
    commands.entity(card).observe(use_card_keys);
}

fn choose_size(
    activate: On<Activate>,
    buttons: Query<(Entity, &SizeButton)>,
    field: Single<Entity, With<WordsField>>,
    mut labeling: ResMut<Labeling>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    for (entity, SizeButton(size)) in &buttons {
        if entity == activate.event_target() {
            commands.entity(entity).insert(Lit);
            labeling.size = *size;
            if let Some(draft) = &mut labeling.draft {
                draft.size = *size;
            }
        } else {
            commands.entity(entity).remove::<Lit>();
        }
    }
    // The Enter key saves the label again.
    focus.set(*field, FocusCause::Navigated);
}

/// The Enter key does the same as the button, and the Escape key goes back to the map.
fn use_card_keys(
    input: On<FocusedInput<KeyboardInput>>,
    mut labeling: ResMut<Labeling>,
    mut commands: Commands,
) {
    let key = &input.input;
    if key.state != ButtonState::Pressed || key.repeat {
        return;
    }
    match key.key_code {
        KeyCode::Enter | KeyCode::NumpadEnter => commands.run_system_cached(save),
        // The card is still there in this frame, so the key does nothing else.
        KeyCode::Escape => labeling.draft = None,
        _ => {}
    }
}

fn save(
    field: Single<&EditableText, With<WordsField>>,
    mut labeling: ResMut<Labeling>,
    mut game: ResMut<Game>,
    mut notices: Query<&mut Text, With<Notice>>,
) {
    let Some(Draft {
        id, place, size, ..
    }) = labeling.draft
    else {
        return;
    };
    let typed = field.value().to_string();
    let place = ground::rounded(place).into();
    match game.change(|day| day.write_label(id, &typed, place, size)) {
        Ok(()) => labeling.draft = None,
        Err(why) => notices.iter_mut().for_each(|mut it| it.0.clone_from(&why)),
    }
}

fn remove(
    _: On<Activate>,
    mut labeling: ResMut<Labeling>,
    mut game: ResMut<Game>,
    mut notices: Query<&mut Text, With<Notice>>,
) {
    let Some(id) = labeling.draft.as_ref().and_then(|it| it.id) else {
        return;
    };
    match game.change(|day| day.remove_label(id)) {
        Ok(()) => labeling.draft = None,
        Err(why) => notices.iter_mut().for_each(|mut it| it.0.clone_from(&why)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data_folder::tests::Folder,
        dialogs::tests::{click, find},
        founding::tests::{app, click_at, day, move_to, press_on_map, step},
        game::tests::founded_game,
        map_labels::tests::add_labels,
    };

    fn press_button(app: &mut App, caption: &str) {
        let world = app.world_mut();
        let mut buttons = world.query_filtered::<(Entity, &Children), With<Look>>();
        let button = buttons.iter(world).find(|(_, children)| {
            let mut words = children.iter().filter_map(|it| world.get::<Text>(it));
            words.any(|it| it.0 == caption)
        });
        let button = button.unwrap().0;
        click(app, button);
        app.update();
    }

    fn write(app: &mut App, words: &str) {
        let field = find::<WordsField>(app);
        let world = app.world_mut();
        world.entity_mut(field).insert(EditableText::new(words));
        app.update();
    }

    fn on_map(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let mut labels = world.query_filtered::<&Text, With<Shown>>();
        labels.iter(world).map(|it| it.0.clone()).collect()
    }

    #[test]
    fn the_player_writes_on_the_map() {
        let folder = Folder::new("labeling");
        drop(founded_game(&folder));
        let mut app = app(&folder);
        add_labels(&mut app);
        press_on_map(&mut app, KeyCode::KeyL);
        assert_eq!(step(&app), Some(Step::Labels));

        // It is there as soon as the player types it. Another click moves it.
        click_at(&mut app, Vec2::new(120.0, 20.0));
        assert_eq!(on_map(&mut app), ["New label"]);
        write(&mut app, "Eagle Peak");
        app.update();
        assert_eq!(on_map(&mut app), ["Eagle Peak"]);
        press_button(&mut app, "Large");
        let place = Vec2::new(130.0, 30.0);
        click_at(&mut app, place);
        assert!(day(&app).labels.is_empty());
        press_button(&mut app, "Save");
        let label = day(&app).labels[0].clone();
        assert_eq!(
            (&*label.words, label.size),
            ("Eagle Peak", LabelSize::Large)
        );
        assert!(Vec2::from(label.place).distance(place) < 0.1);
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));

        // The next one has the same size. It has to say something.
        click_at(&mut app, Vec2::new(60.0, 100.0));
        press_button(&mut app, "Save");
        assert_eq!(day(&app).labels.len(), 1);
        write(&mut app, "King's Road (north)");
        press_button(&mut app, "Save");
        assert_eq!(day(&app).labels[1].size, LabelSize::Large);
        app.update();
        assert_eq!(on_map(&mut app).len(), 2);

        // A click on a label changes that one. Nothing has a size in tests.
        let world = app.world_mut();
        let mut nodes = world.query_filtered::<&mut ComputedNode, With<Shown>>();
        for mut node in nodes.iter_mut(world) {
            node.size = Vec2::new(20.0, 10.0);
        }
        app.update();
        move_to(&mut app, place);
        assert_eq!(
            app.world().resource::<Labeling>().pointed_at(),
            Some(label.id)
        );
        click_at(&mut app, place);
        write(&mut app, "Hawk Peak");
        press_button(&mut app, "Save");
        let words = |app: &App| -> Vec<_> {
            let labels = day(app).labels.iter();
            labels.map(|it| it.words.clone()).collect()
        };
        assert_eq!(words(&app), ["Hawk Peak", "King's Road (north)"]);
        app.world_mut().resource_mut::<Labeling>().draft = Some(Draft {
            id: Some(label.id),
            place,
            size: LabelSize::Small,
            words: "Hawk Peak".into(),
        });
        app.update();
        app.update();
        press_button(&mut app, "Remove");
        assert_eq!(words(&app), ["King's Road (north)"]);

        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(step(&app), None);
    }
}
