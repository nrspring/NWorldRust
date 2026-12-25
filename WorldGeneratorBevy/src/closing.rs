//! Closing the program. If that would lose changes, a question about them comes first.

use bevy::{
    input::common_conditions::input_just_pressed,
    input_focus::{AcquireFocus, AutoFocus, tab_navigation::TabGroup},
    prelude::*,
    text::LineBreak,
    ui_widgets::Activate,
    window::{PrimaryWindow, WindowCloseRequested},
};
use world_view_bevy::widgets::{INK, LINE, Look, MUTED, Modal, PAPER, bold, button, shadow, text};

use crate::{
    files::{FileAction, MapFile, Unsaved, finish_dialog},
    history::History,
};

pub struct ClosingPlugin;

impl Plugin for ClosingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                close_when_saved.run_if(resource_exists::<CloseWhenSaved>),
                close_or_ask.run_if(on_message::<WindowCloseRequested>),
            )
                .chain()
                // What has just been saved doesn't need a question.
                .after(finish_dialog),
        )
        .add_systems(Update, cancel.run_if(input_just_pressed(KeyCode::Escape)))
        .add_observer(on_answer);
    }
}

/// The question whether to save before closing. It covers the whole window, so that nothing
/// behind it can be used until it is answered.
#[derive(Component)]
#[require(Modal)]
struct Question;

/// What a button in the question does.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Save,
    DontSave,
    Cancel,
}

/// Exists from the answer to save first until that has worked, or hasn't.
#[derive(Resource)]
struct CloseWhenSaved;

fn close_or_ask(
    unsaved: Unsaved,
    file: Res<MapFile>,
    questions: Query<(), With<Question>>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    // A file dialog has to be answered first.
    if file.is_busy() {
        return;
    }
    if !unsaved.any() {
        exit.write(AppExit::Success);
        return;
    }
    // The taskbar can close a window that is minimized or behind others. Nobody would see the
    // question there.
    window.set_minimized(false);
    window.focused = true;
    if questions.is_empty() {
        spawn_question(&mut commands, file.whats_unsaved());
    }
}

fn spawn_question(commands: &mut Commands, whats_unsaved: String) {
    let everything = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    };
    let card = Node {
        width: px(360),
        flex_direction: FlexDirection::Column,
        row_gap: px(8),
        padding: UiRect::all(px(20)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(11)),
        ..default()
    };
    let buttons = Node {
        margin: UiRect::top(px(12)),
        column_gap: px(8),
        justify_content: JustifyContent::End,
        ..default()
    };
    commands
        .spawn((
            Question,
            // Keeps the Tab key inside.
            TabGroup::modal(),
            GlobalZIndex(1),
            everything,
            BackgroundColor(Color::BLACK.with_alpha(0.5)),
        ))
        // A click next to the buttons would otherwise leave the keyboard without any of them.
        .observe(|mut acquire: On<AcquireFocus>| acquire.propagate(false))
        .with_children(|question| {
            question
                .spawn((
                    card,
                    // Text from a menu behind it must not shine through.
                    BackgroundColor(INK.with_alpha(1.0)),
                    BorderColor::all(LINE),
                    shadow(),
                ))
                .with_children(|card| {
                    card.spawn(bold("Save before closing?", 17.0, PAPER));
                    card.spawn((
                        text(whats_unsaved, 14.0, MUTED),
                        // The name of a file can be one very long word.
                        TextLayout::linebreak(LineBreak::WordOrCharacter),
                    ));
                    card.spawn(buttons).with_children(|row| {
                        row.spawn((button(Look::Primary), Answer::Save, AutoFocus))
                            .with_child(bold("Save", 14.0, INK));
                        for (caption, answer) in
                            [("Don't save", Answer::DontSave), ("Cancel", Answer::Cancel)]
                        {
                            row.spawn((button(Look::Quiet), answer))
                                .with_child(text(caption, 14.0, PAPER));
                        }
                    });
                });
        });
}

fn on_answer(
    activate: On<Activate>,
    answers: Query<&Answer>,
    questions: Query<Entity, With<Question>>,
    mut commands: Commands,
    mut actions: MessageWriter<FileAction>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(answer) = answers.get(activate.event_target()) else {
        return;
    };
    match answer {
        Answer::Save => {
            actions.write(FileAction::Save);
            commands.insert_resource(CloseWhenSaved);
        }
        Answer::DontSave => _ = exit.write(AppExit::Success),
        Answer::Cancel => {}
    }
    for question in &questions {
        commands.entity(question).despawn();
    }
}

fn cancel(questions: Query<Entity, With<Question>>, mut commands: Commands) {
    for question in &questions {
        commands.entity(question).despawn();
    }
}

/// Closes the program once everything is saved. It stays open if the user doesn't choose a
/// file after all, or if saving didn't work.
fn close_when_saved(
    file: Res<MapFile>,
    history: Res<History>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    if file.is_up_to_date(&history) {
        exit.write(AppExit::Success);
    } else if !file.is_busy() {
        commands.remove_resource::<CloseWhenSaved>();
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, future, path::Path};

    use bevy::input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    };

    use world_view_bevy::map::{Layer, Surface, WorldMap};

    use super::*;
    use crate::{
        brush::Brush,
        paint::Painting,
        saved_map,
        testing::{Folder, app, create_map, paint, save},
    };

    const SIZE: UVec2 = UVec2::new(120, 80);

    /// Creates a map, saves it, and then changes it.
    fn change_saved_map(app: &mut App, path: &Path) {
        create_map(app, SIZE);
        paint(app, 0..5, Surface::Land);
        save(app, path);
        paint(app, 5..10, Surface::Land);
    }

    fn window(app: &mut App) -> Entity {
        let world = app.world_mut();
        let mut windows = world.query_filtered::<Entity, With<PrimaryWindow>>();
        windows.single(world).unwrap()
    }

    fn close(app: &mut App) {
        let window = window(app);
        app.world_mut()
            .write_message(WindowCloseRequested { window });
        app.update();
    }

    fn questions(app: &mut App) -> usize {
        let world = app.world_mut();
        let mut questions = world.query_filtered::<(), With<Question>>();
        questions.iter(world).count()
    }

    fn click(app: &mut App, wanted: Answer) {
        let world = app.world_mut();
        let mut buttons = world.query::<(Entity, &Answer)>();
        let mut buttons = buttons.iter(world);
        let (entity, _) = buttons.find(|(_, answer)| **answer == wanted).unwrap();
        world.trigger(Activate { entity });
        app.update();
    }

    fn is_closing(app: &App) -> bool {
        app.should_exit().is_some()
    }

    fn painted_pixels(path: &Path) -> usize {
        let map = saved_map::read(path).unwrap();
        map.paint.iter().filter(|it| it.has(Layer::Surface)).count()
    }

    #[test]
    fn closes_at_once_if_nothing_would_be_lost() {
        let mut without_map = app();

        let mut blank = app();
        create_map(&mut blank, SIZE);

        let folder = Folder::new("closing-saved");
        let mut saved = app();
        create_map(&mut saved, SIZE);
        paint(&mut saved, 0..5, Surface::Land);
        save(&mut saved, &folder.0.join("map.worldmap"));

        for app in [&mut without_map, &mut blank, &mut saved] {
            assert!(!is_closing(app));
            close(app);
            assert!(is_closing(app));
            assert_eq!(questions(app), 0);
        }
    }

    #[test]
    fn asks_once_about_changes() {
        let mut app = app();
        create_map(&mut app, SIZE);
        paint(&mut app, 0..5, Surface::Land);
        for _ in 0..2 {
            close(&mut app);
            assert!(!is_closing(&app));
            assert_eq!(questions(&mut app), 1);
        }
    }

    #[test]
    fn asks_about_a_stroke_that_is_not_finished() {
        let folder = Folder::new("closing-stroke");
        let mut app = app();
        create_map(&mut app, SIZE);
        save(&mut app, &folder.0.join("map.worldmap"));

        app.world_mut().resource_mut::<Brush>().active = true;
        let window = window(&mut app);
        let mut window = app.world_mut().get_mut::<Window>(window).unwrap();
        window.set_cursor_position(Some(Vec2::splat(40.0)));
        let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        buttons.press(MouseButton::Left);
        app.update();
        assert!(app.world().resource::<Painting>().is_busy());

        close(&mut app);
        assert!(!is_closing(&app));
        assert_eq!(questions(&mut app), 1);
    }

    #[test]
    fn saves_and_closes() {
        let folder = Folder::new("closing-save");
        let path = folder.0.join("map.worldmap");
        let mut app = app();
        change_saved_map(&mut app, &path);
        close(&mut app);
        assert_eq!(painted_pixels(&path), 5);
        click(&mut app, Answer::Save);
        assert!(is_closing(&app));
        assert_eq!(painted_pixels(&path), 10);
    }

    #[test]
    fn closes_without_saving() {
        let folder = Folder::new("closing-lose");
        let path = folder.0.join("map.worldmap");
        let mut app = app();
        change_saved_map(&mut app, &path);
        close(&mut app);
        click(&mut app, Answer::DontSave);
        assert!(is_closing(&app));
        assert_eq!(painted_pixels(&path), 5);
    }

    #[test]
    fn goes_on_after_canceling() {
        let mut app = app();
        create_map(&mut app, SIZE);
        paint(&mut app, 0..5, Surface::Land);
        let cancel: fn(&mut App) = |app| click(app, Answer::Cancel);
        let escape: fn(&mut App) = |app| {
            let mut keys = ButtonInput::default();
            keys.press(KeyCode::Escape);
            app.insert_resource::<ButtonInput<KeyCode>>(keys);
            app.update();
            app.insert_resource(ButtonInput::<KeyCode>::default());
        };
        for go_on in [cancel, escape] {
            close(&mut app);
            assert_eq!(questions(&mut app), 1);
            go_on(&mut app);
            assert_eq!(questions(&mut app), 0);
            assert!(!is_closing(&app));
        }
    }

    #[test]
    fn a_map_without_a_file_needs_one_first() {
        let folder = Folder::new("closing-first");
        let path = folder.0.join("map.worldmap");
        let mut app = app();
        create_map(&mut app, SIZE);
        paint(&mut app, 0..5, Surface::Land);
        fn dialog(app: &mut App) -> Mut<'_, MapFile> {
            app.world_mut().resource_mut::<MapFile>()
        }

        // The dialog is there before the click, because the real one must not open.
        close(&mut app);
        dialog(&mut app).ask_where_to_save(future::pending());
        click(&mut app, Answer::Save);
        assert_eq!(questions(&mut app), 0);
        close(&mut app);
        assert!(!is_closing(&app) && questions(&mut app) == 0);

        // Without a file, the program stays open, also when the map is saved later.
        dialog(&mut app).ask_where_to_save(future::ready(None));
        while app.world().resource::<MapFile>().is_busy() {
            app.update();
        }
        app.update();
        save(&mut app, &path);
        assert!(!is_closing(&app));

        paint(&mut app, 5..10, Surface::Land);
        close(&mut app);
        dialog(&mut app).ask_where_to_save(future::ready(Some(path.clone())));
        click(&mut app, Answer::Save);
        while app.world().resource::<MapFile>().is_busy() {
            app.update();
        }
        assert!(is_closing(&app));
        assert_eq!(painted_pixels(&path), 10);
    }

    #[test]
    fn stays_open_if_saving_fails() {
        let folder = Folder::new("closing-failure");
        let inner = folder.0.join("inner");
        fs::create_dir(&inner).unwrap();
        let mut app = app();
        change_saved_map(&mut app, &inner.join("map.worldmap"));
        fs::remove_dir_all(&inner).unwrap();

        close(&mut app);
        click(&mut app, Answer::Save);
        app.update();
        assert!(!is_closing(&app));
        assert_eq!(questions(&mut app), 0);
        assert!(app.world().resource::<MapFile>().problem().is_some());
        // The next try starts over.
        close(&mut app);
        assert_eq!(questions(&mut app), 1);
    }

    #[test]
    fn shortcuts_wait_for_the_answer() {
        let mut app = app();
        create_map(&mut app, SIZE);
        paint(&mut app, 0..5, Surface::Land);
        let window = window(&mut app);
        let undo = |app: &mut App| {
            let mut keys = ButtonInput::default();
            keys.press(KeyCode::ControlLeft);
            app.insert_resource::<ButtonInput<KeyCode>>(keys);
            app.world_mut().write_message(KeyboardInput {
                key_code: KeyCode::KeyZ,
                logical_key: Key::Character("z".into()),
                state: ButtonState::Pressed,
                text: None,
                repeat: false,
                window,
            });
            app.update();
            app.world()
                .resource::<WorldMap>()
                .is_painted(Layer::Surface)
        };

        close(&mut app);
        assert!(undo(&mut app));
        click(&mut app, Answer::Cancel);
        assert!(
            app.world()
                .resource::<WorldMap>()
                .is_painted(Layer::Surface)
        );
        assert!(!undo(&mut app));
    }
}
