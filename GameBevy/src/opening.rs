//! The opening screen. It is there each time that the game begins, and asks for the folder with its
//! data. The one from the last time is chosen already, so that a single click or the Enter key is
//! enough. Then it opens the map and the saved game that are there.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use bevy::{
    ecs::system::NonSendMarker,
    input_focus::{AcquireFocus, FocusCause, InputFocus, tab_navigation::TabGroup},
    prelude::*,
    tasks::{IoTaskPool, Task, futures::check_ready},
    text::LineBreak,
    time::common_conditions::on_real_timer,
    ui::InteractionDisabled,
    ui_widgets::Activate,
    window::{PrimaryWindow, RawHandleWrapper},
};
use rfd::AsyncFileDialog;
use world_view_bevy::{
    map::{self, WorldMap},
    model_files::ModelFiles,
    saved_map,
    sky::BACKDROP,
    widgets::{
        BRASS, INK, LINE, Lit, Look, MUTED, Modal, PAPER, WARNING, bold, button, shadow, text,
    },
};

use crate::{
    TITLE, data_folder,
    game::Game,
    settings::{Settings, is_same},
};

/// How wide the card in the middle is, in window pixels.
const WIDTH: f32 = 560.0;

/// How often it looks whether the folder still has everything that it needs.
const PAUSE: Duration = Duration::from_secs(1);

pub struct OpeningPlugin {
    /// The file with the settings, if there can be one.
    pub settings: Option<PathBuf>,
}

impl Plugin for OpeningPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Opening::new(self.settings.clone()))
            .add_message::<Browse>()
            .add_observer(on_activate)
            .add_systems(Startup, spawn_screen)
            .add_systems(
                Update,
                // The last one can end all this.
                (
                    check_folder.run_if(on_real_timer(PAUSE)),
                    show.run_if(resource_exists_and_changed::<Opening>),
                    browse,
                    finish_work,
                )
                    .chain()
                    .run_if(resource_exists::<Opening>),
            );
    }
}

/// What the player has chosen so far. It is gone as soon as the map is open.
#[derive(Resource)]
struct Opening {
    settings_file: Option<PathBuf>,
    settings: Settings,
    /// All folders that can be chosen.
    folders: Vec<PathBuf>,
    chosen: Option<PathBuf>,
    /// Why the chosen one can't be used.
    problem: Option<String>,
    /// Why it couldn't be opened the last time.
    failure: Option<String>,
    work: Option<Work>,
}

/// What the player has to wait for.
enum Work {
    /// They are looking for a folder. The answer is empty if they don't want any.
    Browsing(Task<Option<PathBuf>>),
    Reading(Task<Result<(WorldMap, Game), String>>),
}

/// Opens everything that is in a data folder. The error says what is wrong with it.
fn read(folder: &Path) -> Result<(WorldMap, Game), String> {
    let map = saved_map::read(&data_folder::map(folder))
        .map_err(|why| format!("Couldn't open the map. {why}"))?;
    let game = Game::open(folder).and_then(|mut game| {
        game.survey(&map)?;
        Ok(game)
    });
    let game = game.map_err(|why| format!("Couldn't open the saved game. {why}"))?;
    Ok((map, game))
}

impl Opening {
    fn new(settings_file: Option<PathBuf>) -> Self {
        let settings = settings_file.as_deref().map(Settings::read);
        let settings = settings.unwrap_or_default();
        let mut opening = Self {
            settings_file,
            folders: settings.data_folders.clone(),
            settings,
            chosen: None,
            problem: None,
            failure: None,
            work: None,
        };
        if let Some(latest) = opening.folders.first().cloned() {
            opening.choose(&latest);
        }
        opening
    }

    fn choose(&mut self, folder: &Path) {
        let known = self.folders.iter().find(|it| is_same(it, folder)).cloned();
        let folder = known.unwrap_or_else(|| {
            self.folders.insert(0, folder.into());
            folder.into()
        });
        self.problem = data_folder::problem(&folder);
        self.failure = None;
        self.chosen = Some(folder);
    }

    fn can_start(&self) -> bool {
        self.chosen.is_some() && self.problem.is_none() && self.work.is_none()
    }

    fn start(&mut self) {
        if let Some(folder) = self.chosen.as_ref().filter(|_| self.can_start()) {
            let folder = folder.clone();
            let read = async move { read(&folder) };
            self.failure = None;
            self.work = Some(Work::Reading(IoTaskPool::get().spawn(read)));
        }
    }

    /// Keeps the chosen folder for the next time.
    fn remember(&mut self) {
        let Some(folder) = &self.chosen else {
            return;
        };
        self.settings.remember(folder);
        if let Some(file) = &self.settings_file
            && let Err(error) = self.settings.write(file)
        {
            warn!("{error}");
        }
    }

    /// What there is to say at the moment.
    fn message(&self) -> (String, Color) {
        if let Some(Work::Reading(_)) = self.work {
            return ("Opening the map...".into(), MUTED);
        }
        if let Some(problem) = self.problem.as_ref().or(self.failure.as_ref()) {
            return (problem.clone(), WARNING);
        }
        match self.chosen {
            Some(_) => (String::new(), MUTED),
            None => (
                format!(
                    "Choose the folder with the game's data. {}",
                    data_folder::contents()
                ),
                MUTED,
            ),
        }
    }
}

/// Lets the player look for another folder.
#[derive(Message)]
struct Browse;

/// Covers everything else.
#[derive(Component)]
#[require(Modal)]
struct Screen;

/// Where the folders are listed.
#[derive(Component)]
struct List;

#[derive(Component)]
struct Notice;

/// What a button does.
#[derive(Component, Clone, Debug, PartialEq)]
enum Action {
    Choose(PathBuf),
    Browse,
    Start,
}

#[derive(Component)]
struct BrowseCaption;

fn spawn_screen(mut commands: Commands) {
    let everything = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        row_gap: px(22),
        ..default()
    };
    let card = Node {
        width: px(WIDTH),
        max_width: percent(94),
        flex_direction: FlexDirection::Column,
        row_gap: px(10),
        padding: UiRect::all(px(20)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(11)),
        ..default()
    };
    let list = Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(4),
        ..default()
    };
    let buttons = Node {
        margin: UiRect::top(px(8)),
        justify_content: JustifyContent::SpaceBetween,
        ..default()
    };
    commands
        .spawn((
            Screen,
            // Keeps the Tab key inside.
            TabGroup::modal(),
            GlobalZIndex(1),
            everything,
            BackgroundColor(BACKDROP),
        ))
        // A click next to the buttons would otherwise leave the keyboard without any of them.
        .observe(|mut acquire: On<AcquireFocus>| acquire.propagate(false))
        .with_children(|screen| {
            screen.spawn(bold(TITLE, 52.0, BRASS));
            screen
                .spawn((
                    card,
                    BackgroundColor(INK.with_alpha(1.0)),
                    BorderColor::all(LINE),
                    shadow(),
                ))
                .with_children(|card| {
                    card.spawn(bold("Data folder", 16.0, PAPER));
                    card.spawn((List, list));
                    card.spawn((
                        Notice,
                        text("", 14.0, MUTED),
                        TextLayout::linebreak(LineBreak::WordOrCharacter),
                    ));
                    card.spawn(buttons).with_children(|row| {
                        row.spawn((button(Look::Quiet), Action::Browse))
                            .with_child((BrowseCaption, text("", 14.0, PAPER)));
                        row.spawn((button(Look::Primary), Action::Start))
                            .with_child(bold("Start", 14.0, INK));
                    });
                });
        });
}

/// Spawns the button for a folder. Its path can be long.
fn spawn_choice(list: &mut ChildSpawnerCommands, folder: &Path) {
    let mut choice = list.spawn((button(Look::Option), Action::Choose(folder.into())));
    choice.insert(Node {
        padding: UiRect::axes(px(11), px(8)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(6)),
        ..default()
    });
    choice.with_child((
        text(folder.display().to_string(), 14.0, MUTED),
        TextLayout::linebreak(LineBreak::WordOrCharacter),
    ));
}

fn on_activate(
    activate: On<Activate>,
    actions: Query<&Action>,
    opening: Option<ResMut<Opening>>,
    mut browse: MessageWriter<Browse>,
) {
    let (Ok(action), Some(mut opening)) = (actions.get(activate.event_target()), opening) else {
        return;
    };
    if opening.work.is_some() {
        return;
    }
    match action {
        Action::Choose(folder) => opening.choose(folder),
        Action::Browse => _ = browse.write(Browse),
        Action::Start => opening.start(),
    }
}

fn browse(
    mut requests: MessageReader<Browse>,
    mut opening: ResMut<Opening>,
    window: Option<Single<&RawHandleWrapper, With<PrimaryWindow>>>,
    // Windows can only be used on the main thread.
    _main_thread: NonSendMarker,
) {
    // There is one dialog at a time.
    if requests.read().count() == 0 || opening.work.is_some() {
        return;
    }
    let mut dialog = AsyncFileDialog::new().set_title("Choose the data folder");
    if let Some(folder) = opening.chosen.as_ref().filter(|it| it.is_dir()) {
        dialog = dialog.set_directory(folder);
    }
    if let Some(window) = &window {
        // SAFETY: this system runs on the main thread.
        dialog = dialog.set_parent(&unsafe { window.get_handle() });
    }
    let answer = dialog.pick_folder();
    let answer = async { Some(answer.await?.path().to_owned()) };
    opening.work = Some(Work::Browsing(IoTaskPool::get().spawn(answer)));
}

fn finish_work(
    mut opening: ResMut<Opening>,
    mut models: ResMut<ModelFiles>,
    screen: Single<Entity, With<Screen>>,
    mut commands: Commands,
) {
    match &mut opening.bypass_change_detection().work {
        None => {}
        Some(Work::Browsing(answer)) => {
            let Some(answer) = check_ready(answer) else {
                return;
            };
            opening.work = None;
            if let Some(folder) = answer {
                opening.choose(&folder);
            }
        }
        Some(Work::Reading(data)) => {
            let Some(data) = check_ready(data) else {
                return;
            };
            opening.work = None;
            match data {
                Ok((map, game)) => {
                    opening.remember();
                    if let Some(folder) = &opening.chosen {
                        models.use_folder(data_folder::models(folder));
                    }
                    commands.insert_resource(game);
                    commands.queue(|world: &mut World| map::open(world, map));
                    commands.entity(*screen).despawn();
                    commands.remove_resource::<Opening>();
                }
                Err(why) => opening.failure = Some(why),
            }
        }
    }
}

/// The player can put things into the folder in the meantime.
fn check_folder(mut opening: ResMut<Opening>) {
    let Some(folder) = &opening.chosen else {
        return;
    };
    let problem = data_folder::problem(folder);
    if opening.problem != problem {
        opening.problem = problem;
    }
}

fn show(
    opening: Res<Opening>,
    list: Single<Entity, With<List>>,
    buttons: Query<(Entity, &Action)>,
    notice: Single<(&mut Text, &mut TextColor, &mut Node), With<Notice>>,
    mut caption: Single<&mut Text, (With<BrowseCaption>, Without<Notice>)>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    let choices = buttons
        .iter()
        .filter(|(_, action)| matches!(action, Action::Choose(_)));
    if choices.count() != opening.folders.len() {
        commands
            .entity(*list)
            .despawn_children()
            .with_children(|list| {
                for folder in &opening.folders {
                    spawn_choice(list, folder);
                }
            });
        // The rest has to wait until they are there.
        commands.queue(|world: &mut World| {
            world.resource_mut::<Opening>().set_changed();
        });
        return;
    }

    let next = match opening.can_start() {
        true => Action::Start,
        false => Action::Browse,
    };
    for (entity, action) in &buttons {
        let mut button = commands.entity(entity);
        let is_possible = match action {
            Action::Choose(folder) => {
                if opening.chosen.as_ref() == Some(folder) {
                    button.insert(Lit);
                } else {
                    button.remove::<Lit>();
                }
                true
            }
            Action::Browse => opening.work.is_none(),
            Action::Start => opening.can_start(),
        };
        if is_possible {
            button.remove::<InteractionDisabled>();
        } else {
            button.insert(InteractionDisabled);
        }
        // The Enter key does what is most likely next.
        if *action == next {
            focus.set(entity, FocusCause::Navigated);
        }
    }

    let (content, color) = opening.message();
    let (mut words, mut words_color, mut node) = notice.into_inner();
    // Otherwise, there would be a gap.
    node.display = match content.is_empty() {
        true => Display::None,
        false => Display::Flex,
    };
    words.0 = content;
    words_color.0 = color;
    caption.0 = match opening.folders.is_empty() {
        true => "Choose a folder...".into(),
        false => "Choose another folder...".into(),
    };
}

#[cfg(test)]
mod tests {
    use std::{fs, thread, time::Instant};

    use bevy::time::TimePlugin;
    use world_view_bevy::map::MapPlugin;

    use super::*;
    use crate::data_folder::tests::Folder;

    /// A small map with nothing but water, as the first version of the generator saved it.
    const SMALL: &str = r#"{
        "format": 1, "width": 100, "height": 80,
        "generated_land": [8000], "painted_land": [8000], "painted_water": [8000]
    }"#;

    /// The game as it begins, with its settings in a folder.
    fn app(folder: &Folder) -> App {
        let mut app = App::new();
        app.add_plugins((TaskPoolPlugin::default(), TimePlugin, MapPlugin))
            .init_resource::<InputFocus>()
            .insert_resource(ModelFiles::new(folder.0.clone()))
            .add_plugins(OpeningPlugin {
                settings: Some(folder.0.join("settings.json")),
            });
        settle(&mut app);
        app
    }

    /// Lets everything show up. The list comes first, and then what is chosen in it.
    fn settle(app: &mut App) {
        for _ in 0..3 {
            app.update();
        }
    }

    fn opening(app: &App) -> &Opening {
        app.world().resource()
    }

    fn button(app: &mut App, action: &Action) -> Entity {
        let world = app.world_mut();
        let mut buttons = world.query::<(Entity, &Action)>();
        let found = buttons.iter(world).find(|(_, it)| *it == action);
        found.unwrap().0
    }

    fn click(app: &mut App, action: Action) {
        let entity = button(app, &action);
        app.world_mut().trigger(Activate { entity });
        settle(app);
    }

    /// The folders in the list, and the one that is lit.
    fn listed(app: &mut App) -> (Vec<PathBuf>, Option<PathBuf>) {
        let world = app.world_mut();
        let list = world.query_filtered::<&Children, With<List>>();
        let list: Vec<Entity> = { list }
            .iter(world)
            .flat_map(|children| children.iter())
            .collect();
        let mut lit = None;
        let folders = list.into_iter().map(|entity| {
            let Some(Action::Choose(folder)) = world.get(entity) else {
                panic!("there is something else in the list");
            };
            if world.get::<Lit>(entity).is_some() {
                lit = Some(folder.clone());
            }
            folder.clone()
        });
        (folders.collect(), lit)
    }

    /// As if the player had found a folder with the dialog.
    fn find(app: &mut App, folder: Option<&Path>) {
        let folder = folder.map(Path::to_owned);
        let answer = IoTaskPool::get().spawn(async { folder });
        app.world_mut().resource_mut::<Opening>().work = Some(Work::Browsing(answer));
        wait(app);
    }

    fn wait(app: &mut App) {
        let start = Instant::now();
        let is_busy = |app: &App| {
            let opening = app.world().get_resource::<Opening>();
            opening.is_some_and(|it| it.work.is_some())
        };
        while is_busy(app) {
            assert!(start.elapsed() < Duration::from_secs(20));
            thread::sleep(Duration::from_millis(1));
            app.update();
        }
        settle(app);
    }

    fn is_open(app: &mut App) -> bool {
        let has_map = app.world().contains_resource::<WorldMap>();
        let world = app.world_mut();
        let has_screen = world.query::<&Screen>().iter(world).count() > 0;
        assert_ne!(has_map, has_screen);
        assert_eq!(has_map, world.contains_resource::<Game>());
        has_map
    }

    #[test]
    fn begins_with_the_most_recent_folder() {
        let folder = Folder::new("recent");
        let [one, other] = ["one", "other"].map(|name| folder.with_data(name, SMALL));

        // The first time, there is nothing to choose from.
        let mut game = app(&folder);
        assert_eq!(listed(&mut game), (vec![], None));
        assert!(!opening(&game).can_start());
        let browse = button(&mut game, &Action::Browse);
        assert_eq!(game.world().resource::<InputFocus>().get(), Some(browse));
        find(&mut game, None);
        assert_eq!(listed(&mut game), (vec![], None));
        find(&mut game, Some(&one));
        assert_eq!(listed(&mut game), (vec![one.clone()], Some(one.clone())));
        let start = button(&mut game, &Action::Start);
        assert_eq!(game.world().resource::<InputFocus>().get(), Some(start));
        assert!(game.world().get::<InteractionDisabled>(start).is_none());
        assert!(!is_open(&mut game));
        assert!(!data_folder::saves(&one).exists());
        click(&mut game, Action::Start);
        wait(&mut game);
        assert!(is_open(&mut game));
        let models = game.world().resource::<ModelFiles>();
        assert_eq!(models.folder(), data_folder::models(&one));
        assert!(data_folder::saves(&one).is_dir());

        // The next time, that one is chosen already.
        let mut game = app(&folder);
        assert_eq!(listed(&mut game), (vec![one.clone()], Some(one.clone())));
        find(&mut game, Some(&other));
        let both = vec![other.clone(), one.clone()];
        assert_eq!(listed(&mut game), (both.clone(), Some(other.clone())));
        click(&mut game, Action::Start);
        wait(&mut game);
        assert!(is_open(&mut game));

        let mut game = app(&folder);
        assert_eq!(listed(&mut game), (both.clone(), Some(other.clone())));
        click(&mut game, Action::Choose(one.clone()));
        assert_eq!(listed(&mut game), (both, Some(one.clone())));
        click(&mut game, Action::Start);
        wait(&mut game);
        let mut game = app(&folder);
        assert_eq!(listed(&mut game), (vec![one.clone(), other], Some(one)));
    }

    #[test]
    fn does_not_start_without_data() {
        let folder = Folder::new("without");
        let data = folder.with_data("data", "{}");
        fs::remove_file(data_folder::map(&data)).unwrap();
        let mut game = app(&folder);
        find(&mut game, Some(&data));
        let start = button(&mut game, &Action::Start);
        assert!(game.world().get::<InteractionDisabled>(start).is_some());
        assert!(opening(&game).message().0.contains("no map"));
        click(&mut game, Action::Start);
        assert!(opening(&game).work.is_none());

        // The map is damaged at first.
        fs::write(data_folder::map(&data), "{}").unwrap();
        click(&mut game, Action::Choose(data.clone()));
        click(&mut game, Action::Start);
        wait(&mut game);
        assert!(!is_open(&mut game));
        assert!(opening(&game).message().0.contains("open the map"));
        // Without a map, there is no game yet.
        let saves = data_folder::saves(&data);
        assert!(!saves.exists());
        // Only folders that the game could use are remembered.
        assert!(
            app(&folder)
                .world()
                .resource::<Opening>()
                .folders
                .is_empty()
        );
        fs::write(data_folder::map(&data), SMALL).unwrap();
        // Now something is wrong with the saved game.
        fs::create_dir_all(&saves).unwrap();
        fs::write(saves.join("game.json"), "{").unwrap();
        click(&mut game, Action::Start);
        wait(&mut game);
        assert!(!is_open(&mut game));
        assert!(opening(&game).message().0.contains("open the saved game"));
        fs::remove_dir_all(&saves).unwrap();
        click(&mut game, Action::Start);
        wait(&mut game);
        assert!(is_open(&mut game));
    }
}
