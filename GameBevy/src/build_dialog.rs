//! What the player can build, with a picture of everything. A button in the footer opens this, and
//! so does the B key. After that, the player goes on where the thing is built: on the map, or on
//! the card that asks who somebody is.
//!
//! While they are busy on the map, the button says with what, and another click or the B key ends
//! that. If something can't be there, it says why next to the button.

use bevy::{
    asset::RenderAssetUsages,
    image::{CompressedImageFormats, ImageSampler, ImageType},
    input_focus::{FocusCause, InputFocus},
    prelude::*,
    text::LineBreak,
    ui::InteractionDisabled,
    ui_widgets::Activate,
};
use world_view_bevy::{
    controls::Keys,
    region_view::RegionView,
    roads::{RoadKind, RoadPlans},
    widgets::{Lit, Look, MUTED, PAPER, WARNING, bold, button, pill_button, text},
};

use crate::{
    aim::Aim,
    cards::{column, spawn_buttons},
    day::Day,
    dialogs::{Close, scrolling, spawn_close_button, spawn_dialog, spawn_heading},
    founding::{Founding, GoBack, Step},
    game::Game,
    roads::Problem,
};

/// How wide the dialog is, and how wide a tile in it at least, in window pixels.
const WIDTH: f32 = 700.0;
const NARROWEST: f32 = 180.0;

/// How wide the pictures are, compared to how high.
const SHAPE: f32 = 16.0 / 9.0;

pub struct BuildDialogPlugin;

impl Plugin for BuildDialogPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pictures>()
            .add_systems(Startup, take_key.run_if(resource_exists::<RegionView>))
            .add_systems(
                Update,
                (
                    use_key
                        .run_if(resource_exists::<Founding>)
                        .run_if(resource_exists::<Game>),
                    focus_first,
                    show_state.run_if(resource_exists::<Founding>),
                    show_problem
                        .run_if(resource_exists::<Founding>)
                        .run_if(resource_exists::<Game>),
                )
                    .chain(),
            );
    }
}

/// Something that the player can build. It is on the tile for that.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Road,
    Path,
    Bridge,
    City,
    Individual,
}

/// All of them, together with those that are like them.
const GROUPS: [(&str, &[Item]); 2] = [
    ("Transport", &[Item::Road, Item::Path, Item::Bridge]),
    ("Population", &[Item::City, Item::Individual]),
];

impl Item {
    const ALL: [Self; 5] = [
        Self::Road,
        Self::Path,
        Self::Bridge,
        Self::City,
        Self::Individual,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Road => "Road",
            Self::Path => "Path",
            Self::Bridge => "Bridge",
            Self::City => "City",
            Self::Individual => "Individual",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Self::Road => "Paved with stones, from region to region",
            Self::Path => "A dirt track that can become a road later",
            Self::Bridge => "Takes roads and paths over rivers and lakes",
            Self::City => "Claims the region around it for your country",
            Self::Individual => "Somebody with a name and a title",
        }
    }

    /// The file with its picture. All of them are from the game itself.
    fn picture(self) -> &'static [u8] {
        match self {
            Self::Road => include_bytes!("../assets/build/road.png"),
            Self::Path => include_bytes!("../assets/build/path.png"),
            Self::Bridge => include_bytes!("../assets/build/bridge.png"),
            Self::City => include_bytes!("../assets/build/city.png"),
            Self::Individual => include_bytes!("../assets/build/individual.png"),
        }
    }

    /// What the player does to build it.
    fn step(self) -> Step {
        match self {
            Self::Road => Step::Road(RoadKind::Paved),
            Self::Path => Step::Road(RoadKind::Path),
            Self::Bridge => Step::Bridge,
            Self::City => Step::Site,
            Self::Individual => Step::Person,
        }
    }
}

/// The pictures of all items, in the same order.
#[derive(Resource)]
struct Pictures([Handle<Image>; Item::ALL.len()]);

impl FromWorld for Pictures {
    fn from_world(world: &mut World) -> Self {
        // In tests, there may be no images.
        let Some(mut images) = world.get_resource_mut::<Assets<Image>>() else {
            return Self(default());
        };
        Self(Item::ALL.map(|item| images.add(read(item.picture()))))
    }
}

fn read(file: &[u8]) -> Image {
    let image = Image::from_buffer(
        file,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::linear(),
        RenderAssetUsages::RENDER_WORLD,
    );
    image.expect("the pictures are part of the program")
}

/// The button in the footer.
#[derive(Component)]
struct BuildButton;

/// The sign on it, and what it says.
#[derive(Component)]
struct Sign;

#[derive(Component)]
struct Caption;

/// The text next to it that says what is wrong.
#[derive(Component)]
struct Trouble;

#[derive(Component)]
struct BuildDialog;

/// Adds the button that opens the dialog to the footer.
pub fn spawn_build_button(footer: &mut ChildSpawnerCommands) {
    footer
        .spawn((BuildButton, pill_button()))
        .with_children(|pill| {
            pill.spawn((Sign, bold("+", 13.0, PAPER)));
            pill.spawn((Caption, text("Build", 13.0, PAPER)));
        })
        .observe(|_: On<Activate>, mut commands: Commands| {
            commands.run_system_cached(open_or_stop);
        });
    // What doesn't fit is cut off.
    let cut = Node {
        min_width: px(0),
        margin: UiRect::left(px(4)),
        overflow: Overflow::clip_x(),
        ..default()
    };
    let whole = Node {
        flex_shrink: 0.0,
        ..default()
    };
    let line = TextLayout::linebreak(LineBreak::NoWrap);
    footer
        .spawn(cut)
        .with_child((Trouble, text("", 13.0, WARNING), whole, line));
}

/// What the player is building on the map, if they can stop that. At the beginning of a game, it
/// has to be done.
fn busy_with(step: Option<Step>, day: &Day) -> Option<String> {
    let step = step.filter(|_| day.missing().is_none())?;
    Some(match step {
        Step::Road(RoadKind::Paved) => "Building roads".into(),
        Step::Road(RoadKind::Path) => "Building paths".into(),
        Step::Bridge => "Building bridges".into(),
        Step::Site => "Founding a city".into(),
        Step::Place(id) => format!("Placing {}", day.person(id)?.name),
        Step::Country | Step::Person | Step::CityName => return None,
    })
}

/// Shows on the button what the player is busy with. It is locked while a card asks them for
/// something.
fn show_state(
    founding: Res<Founding>,
    game: Option<Res<Game>>,
    button: Single<(Entity, Has<Lit>, Has<InteractionDisabled>), With<BuildButton>>,
    mut sign: Single<&mut Text, With<Sign>>,
    mut caption: Single<&mut Text, (With<Caption>, Without<Sign>)>,
    mut commands: Commands,
) {
    let busy_with = game
        .as_ref()
        .and_then(|it| busy_with(founding.step, it.day()));
    let is_busy = busy_with.is_some();
    let is_locked = game.is_none() || founding.step.is_some() && !is_busy;
    let (button, was_busy, was_locked) = *button;
    let mut button = commands.entity(button);
    match (is_busy, was_busy) {
        (true, false) => _ = button.insert(Lit),
        (false, true) => _ = button.remove::<Lit>(),
        _ => {}
    }
    match (is_locked, was_locked) {
        (true, false) => _ = button.insert(InteractionDisabled),
        (false, true) => _ = button.remove::<InteractionDisabled>(),
        _ => {}
    }
    sign.set_if_neq(Text::new(if is_busy { "×" } else { "+" }));
    caption.set_if_neq(Text(busy_with.unwrap_or_else(|| "Build".into())));
}

/// Says why something can't be where the cursor is. At the beginning of a game, the card for that
/// says so.
fn show_problem(
    founding: Res<Founding>,
    game: Res<Game>,
    aim: Res<Aim>,
    problem: Res<Problem>,
    mut trouble: Single<&mut Text, With<Trouble>>,
) {
    let why = match founding.step {
        Some(Step::Site | Step::Place(_)) if game.day().missing().is_none() => {
            aim.place.as_ref().and_then(|it| it.as_ref().err())
        }
        _ => problem.0.as_ref(),
    };
    let why = why.map_or("", String::as_str);
    if trouble.0 != why {
        trouble.0 = why.into();
    }
}

/// In other programs, the B key is for the lines between regions.
fn take_key(mut view: ResMut<RegionView>) {
    view.has_key = false;
}

/// The B key does what a click on the button does. It doesn't work while a dialog is open.
fn use_key(keys: Keys, mut commands: Commands) {
    if keys.just_pressed(KeyCode::KeyB) {
        commands.run_system_cached(open_or_stop);
    }
}

fn open_or_stop(founding: Res<Founding>, game: Res<Game>, mut commands: Commands) {
    if founding.step.is_none() {
        commands.run_system_cached(open);
    } else if busy_with(founding.step, game.day()).is_some() {
        commands.trigger(GoBack);
    }
}

fn open(
    game: Res<Game>,
    pictures: Res<Pictures>,
    dialogs: Query<(), With<BuildDialog>>,
    mut plans: ResMut<RoadPlans>,
    mut commands: Commands,
) {
    let Some(country) = game.day().country().filter(|_| dialogs.is_empty()) else {
        return;
    };
    // That takes a moment, so it is better to begin before the player wants to build a road.
    plans.is_needed = true;

    let size = Node {
        width: px(WIDTH),
        max_height: percent(86),
        padding: UiRect::all(px(24)),
        ..column(16.0)
    };
    spawn_dialog(&mut commands, BuildDialog, size, |card| {
        spawn_heading(
            card,
            Some(country.color),
            &format!("Build for {}", country.name),
        );
        // As high as what is in it, unless there isn't enough room.
        let list = Node {
            flex_shrink: 1.0,
            min_height: px(0),
            overflow: Overflow::scroll_y(),
            ..column(16.0)
        };
        card.spawn(scrolling(0.0))
            .insert(list)
            .with_children(|list| {
                for (name, items) in GROUPS {
                    spawn_group(list, name, items, &pictures);
                }
            });
        spawn_buttons(card, 0.0, spawn_close_button);
    });
}

fn spawn_group(
    list: &mut ChildSpawnerCommands,
    name: &str,
    items: &[Item],
    Pictures(pictures): &Pictures,
) {
    let group = Node {
        flex_shrink: 0.0,
        ..column(8.0)
    };
    // The tiles of all groups are below each other.
    let tiles = Node {
        display: Display::Grid,
        grid_template_columns: vec![RepeatedGridTrack::minmax(
            GridTrackRepetition::AutoFill,
            MinTrackSizingFunction::Px(NARROWEST),
            MaxTrackSizingFunction::Fraction(1.0),
        )],
        column_gap: px(12),
        row_gap: px(12),
        ..default()
    };
    list.spawn(group).with_children(|group| {
        group.spawn(bold(name, 15.0, PAPER));
        group.spawn(tiles).with_children(|tiles| {
            for item in items {
                spawn_tile(tiles, *item, pictures[*item as usize].clone());
            }
        });
    });
}

fn spawn_tile(tiles: &mut ChildSpawnerCommands, item: Item, picture: Handle<Image>) {
    let tile = Node {
        min_width: px(0),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(9)),
        ..column(0.0)
    };
    let image = Node {
        width: percent(100),
        aspect_ratio: Some(SHAPE),
        border_radius: BorderRadius::top(px(8)),
        ..default()
    };
    let words = Node {
        padding: UiRect::axes(px(11), px(9)),
        ..column(2.0)
    };
    tiles
        .spawn((item, button(Look::Quiet)))
        .insert(tile)
        .with_children(|tile| {
            tile.spawn((ImageNode::new(picture), image));
            tile.spawn(words).with_children(|words| {
                words.spawn(bold(item.name(), 15.0, PAPER));
                words.spawn(text(item.about(), 12.0, MUTED));
            });
        })
        .observe(choose);
}

/// The keyboard is for the first tile at the beginning.
fn focus_first(tiles: Query<(Entity, &Item), Added<Item>>, mut focus: ResMut<InputFocus>) {
    if let Some((tile, _)) = tiles.iter().find(|it| *it.1 == GROUPS[0].1[0]) {
        focus.set(tile, FocusCause::Navigated);
    }
}

fn choose(
    activate: On<Activate>,
    tiles: Query<&Item>,
    mut founding: ResMut<Founding>,
    mut commands: Commands,
) {
    if let Ok(item) = tiles.get(activate.event_target()) {
        founding.step = Some(item.step());
        commands.trigger(Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data_folder::tests::Folder,
        dialogs::tests::{click, find, is_open, words_in},
        founding::{
            ForStep,
            tests::{app, move_to, press_on_map, step},
        },
        game::tests::founded_game,
    };

    fn build_app(folder: &Folder) -> App {
        let mut app = app(folder);
        app.add_plugins(BuildDialogPlugin);
        let mut commands = app.world_mut().commands();
        commands.spawn_empty().with_children(spawn_build_button);
        app.update();
        app
    }

    fn click_button(app: &mut App) {
        let button = find::<BuildButton>(app);
        click(app, button);
    }

    #[test]
    fn every_item_is_in_the_dialog_with_a_picture() {
        let folder = Folder::new("build-dialog");
        drop(founded_game(&folder));
        let mut app = build_app(&folder);
        click_button(&mut app);
        // There is only ever one.
        click_button(&mut app);
        let dialog = find::<BuildDialog>(&mut app);
        let words = words_in(&mut app, dialog);
        assert_eq!(words[0], "Build for Aldoria");
        let has = |word: &str| words.iter().any(|it| it == word);
        for item in Item::ALL {
            assert!(has(item.name()), "{words:?}");
            let picture = read(item.picture());
            let shape = picture.width() as f32 / picture.height() as f32;
            assert!((shape - SHAPE).abs() < 0.01, "{item:?}");
        }
        let grouped: Vec<_> = GROUPS.iter().flat_map(|it| it.1).copied().collect();
        assert_eq!(grouped, Item::ALL);

        press_on_map(&mut app, KeyCode::Escape);
        assert!(!is_open(&mut app));
        assert_eq!(step(&app), None);
    }

    #[test]
    fn a_click_on_a_tile_begins_with_it() {
        let folder = Folder::new("build-tiles");
        drop(founded_game(&folder));
        let mut app = build_app(&folder);
        for item in Item::ALL {
            // The B key does the same as the button.
            press_on_map(&mut app, KeyCode::KeyB);
            let world = app.world_mut();
            let mut tiles = world.query::<(Entity, &Item)>();
            let tile = tiles.iter(world).find(|it| *it.1 == item).unwrap().0;
            click(&mut app, tile);
            assert!(!is_open(&mut app));
            assert_eq!(step(&app), Some(item.step()));
            // On the map, the same key ends it. The card for somebody new has buttons for that.
            press_on_map(&mut app, KeyCode::KeyB);
            assert!(!is_open(&mut app));
            let is_on_map = item.step().is_on_map();
            assert_eq!(step(&app).is_none(), is_on_map, "{item:?}");
            app.world_mut().resource_mut::<Founding>().step = None;
            app.update();
        }
    }

    /// What it says on the button and next to it, and whether that is lit or locked.
    fn footer(app: &mut App) -> (String, String, bool, bool) {
        let [caption, trouble] = [find::<Caption>(app), find::<Trouble>(app)];
        let button = find::<BuildButton>(app);
        let world = app.world();
        let words = |entity| world.get::<Text>(entity).unwrap().0.clone();
        let is_lit = world.get::<Lit>(button).is_some();
        let is_locked = world.get::<InteractionDisabled>(button).is_some();
        (words(caption), words(trouble), is_lit, is_locked)
    }

    #[test]
    fn the_button_says_what_the_player_does() {
        let folder = Folder::new("build-state");
        drop(founded_game(&folder));
        let mut app = build_app(&folder);
        let mut begin = |what: Option<Step>, place: Vec2| {
            app.world_mut().resource_mut::<Founding>().step = what;
            app.update();
            move_to(&mut app, place);
            app.update();
            let cards = app
                .world_mut()
                .query::<&ForStep>()
                .iter(app.world())
                .count();
            (footer(&mut app), cards)
        };
        let [land, sea] = [50.0, 170.0].map(|x| Vec2::new(x, 70.0));
        let state = |caption: &str, trouble: &str, is_lit, is_locked| {
            (caption.to_string(), trouble.to_string(), is_lit, is_locked)
        };
        assert_eq!(begin(None, sea), (state("Build", "", false, false), 0));
        let roads = Some(Step::Road(RoadKind::Paved));
        assert_eq!(
            begin(roads, land),
            (state("Building roads", "", true, false), 0)
        );
        // There is only the flag at the cursor.
        let site = Some(Step::Site);
        assert_eq!(
            begin(site, land),
            (state("Founding a city", "", true, false), 1)
        );
        let dry = "Cities can only be built on dry land.";
        assert_eq!(
            begin(site, sea),
            (state("Founding a city", dry, true, false), 1)
        );
        assert_eq!(
            begin(Some(Step::Person), sea).0,
            state("Build", "", false, true)
        );
        assert_eq!(begin(None, sea), (state("Build", "", false, false), 0));
    }

    #[test]
    fn the_b_key_is_only_for_this() {
        let mut app = App::new();
        app.init_resource::<InputFocus>()
            .init_resource::<RegionView>()
            .add_plugins(BuildDialogPlugin);
        assert!(app.world().resource::<RegionView>().has_key);
        app.update();
        assert!(!app.world().resource::<RegionView>().has_key);
    }
}
