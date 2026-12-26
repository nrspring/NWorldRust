//! What there is to know about a sawmill. It shows all three sizes, and this is where the player
//! upgrades it to the next one.

use bevy::{
    input_focus::{FocusCause, InputFocus},
    prelude::*,
    ui::InteractionDisabled,
    ui_widgets::Activate,
};
use world_view_bevy::widgets::{
    BRASS, GREEN, INK, LINE, Look, MUTED, PAPER, WARNING, bold, button, text,
};

use crate::{
    cards::{Notice, column, spawn_end},
    day::{Country, MillSize},
    dialogs::{Close, scrolling, spawn_close_button, spawn_dialog, spawn_heading},
    game::Game,
    ids::SawmillId,
    supply, tiles,
};

/// How wide the dialog is, how wide a tile in it at least, and what is between them, in window
/// pixels.
const WIDTH: f32 = 640.0;
const NARROWEST: f32 = 160.0;
const GAP: f32 = 12.0;

/// How much one can see of the pictures of other sizes, from 0 to 1.
const FAINT: f32 = 0.5;

pub struct SawmillDialogPlugin;

impl Plugin for SawmillDialogPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pictures>().add_systems(
            Update,
            show_state
                .run_if(any_with_component::<SawmillDialog>)
                .run_if(resource_exists::<Game>),
        );
    }
}

/// The pictures of all sizes, in the same order.
#[derive(Resource)]
pub struct Pictures([Handle<Image>; MillSize::ALL.len()]);

impl FromWorld for Pictures {
    fn from_world(world: &mut World) -> Self {
        Self(tiles::load(world, MillSize::ALL.map(picture)))
    }
}

/// The file with the picture of a sawmill of this size. All of them are from the game itself.
pub fn picture(size: MillSize) -> &'static [u8] {
    match size {
        MillSize::Small => include_bytes!("../assets/sawmill/small.png"),
        MillSize::Medium => include_bytes!("../assets/sawmill/medium.png"),
        MillSize::Large => include_bytes!("../assets/sawmill/large.png"),
    }
}

/// The dialog, with what it is about.
#[derive(Component)]
struct SawmillDialog(SawmillId);

/// The tile for a size, its picture, and what it says about that size at the moment.
#[derive(Component)]
struct Tile(MillSize);

#[derive(Component)]
struct Picture(MillSize);

#[derive(Component)]
struct State(MillSize);

/// The button for the next size, and what it says.
#[derive(Component)]
struct UpgradeButton;

#[derive(Component)]
struct Caption;

pub fn open(
    In(id): In<SawmillId>,
    game: Res<Game>,
    pictures: Res<Pictures>,
    mut commands: Commands,
) {
    let day = game.day();
    let Some(mill) = day.sawmill(id) else {
        return;
    };
    let owner = day.owner_of(mill.region);
    let size = Node {
        width: px(WIDTH),
        max_height: percent(86),
        padding: UiRect::all(px(24)),
        ..column(0.0)
    };
    let below = Node {
        flex_shrink: 0.0,
        margin: UiRect::top(px(6)),
        ..default()
    };
    // As high as what is in it, unless there isn't enough room.
    let list = Node {
        flex_shrink: 1.0,
        min_height: px(0),
        margin: UiRect::top(px(16)),
        overflow: Overflow::scroll_y(),
        ..column(0.0)
    };
    spawn_dialog(&mut commands, SawmillDialog(id), size, |card| {
        spawn_heading(card, owner.map(|it| it.color), "Sawmill");
        card.spawn((text(whose(owner), 13.0, MUTED), below.clone()));
        let (state, color) = match supply::check(day, mill.region) {
            Ok(()) => ("Online".into(), GREEN),
            Err(why) => (format!("Offline. {why}"), WARNING),
        };
        card.spawn((text(state, 13.0, color), below));
        card.spawn(scrolling(0.0))
            .insert(list)
            .with_children(|list| {
                list.spawn(tiles::grid(NARROWEST, GAP))
                    .with_children(|grid| {
                        for (size, picture) in MillSize::ALL.into_iter().zip(&pictures.0) {
                            spawn_tile(grid, size, picture.clone());
                        }
                    });
            });
        spawn_end(card, |row| {
            spawn_close_button(row);
            row.spawn((UpgradeButton, button(Look::Primary)))
                .with_child((Caption, bold("", 14.0, INK)))
                .observe(upgrade);
        });
    });
}

/// Says why it belongs to a country, because that isn't always the one that has built it.
fn whose(owner: Option<&Country>) -> String {
    match owner {
        Some(owner) => format!("Belongs to {}, like the region around it.", owner.name),
        None => "Belongs to nobody, because nobody owns the region around it yet.".into(),
    }
}

fn spawn_tile(grid: &mut ChildSpawnerCommands, size: MillSize, picture: Handle<Image>) {
    let look = (
        BackgroundColor(MUTED.with_alpha(0.08)),
        BorderColor::all(LINE),
    );
    grid.spawn((Tile(size), tiles::tile(), look))
        .with_children(|tile| {
            let picture = (picture, Picture(size));
            tiles::fill(tile, picture, size.name(), ("", State(size)));
        });
}

fn upgrade(
    _: On<Activate>,
    dialog: Single<&SawmillDialog>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
) {
    let id = dialog.0;
    let result = game.change(|day| day.upgrade_sawmill(id));
    notice.0 = result.err().unwrap_or_default();
}

/// Shows which size it has now, and what it can become.
fn show_state(
    game: Res<Game>,
    dialog: Single<Ref<SawmillDialog>>,
    mut borders: Query<(&Tile, &mut BorderColor)>,
    mut pictures: Query<(&Picture, &mut ImageNode)>,
    mut states: Query<(&State, &mut Text, &mut TextColor)>,
    button: Single<(Entity, &mut Node), With<UpgradeButton>>,
    mut caption: Single<&mut Text, (With<Caption>, Without<State>)>,
    mut notice: Single<&mut Text, (With<Notice>, Without<State>, Without<Caption>)>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    if !dialog.is_added() && !game.is_changed() {
        return;
    }
    let day = game.day();
    let Some(mill) = day.sawmill(dialog.0) else {
        commands.trigger(Close);
        return;
    };
    let next = mill.size.next();
    for (Tile(size), mut border) in &mut borders {
        let color = if *size == mill.size { BRASS } else { LINE };
        border.set_if_neq(BorderColor::all(color));
    }
    for (Picture(size), mut picture) in &mut pictures {
        let alpha = if *size == mill.size { 1.0 } else { FAINT };
        picture.color = Color::WHITE.with_alpha(alpha);
    }
    for (State(size), mut words, mut color) in &mut states {
        let (state, wanted) = if *size == mill.size {
            ("What it is now", PAPER)
        } else if *size < mill.size {
            ("What it was before", MUTED)
        } else if Some(*size) == next {
            ("The next upgrade", MUTED)
        } else {
            ("The upgrade after that", MUTED)
        };
        words.0 = state.into();
        color.0 = wanted;
    }

    let (button, mut node) = button.into_inner();
    let Some(next) = next else {
        node.display = Display::None;
        focus.clear();
        return;
    };
    caption.0 = format!("Upgrade to {}", next.name().to_lowercase());
    if !dialog.is_added() {
        return;
    }
    match day.check_region(Some(mill.region)) {
        Ok(()) => focus.set(button, FocusCause::Navigated),
        Err(why) => {
            notice.0 = why;
            commands.entity(button).insert(InteractionDisabled);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data_folder::tests::Folder,
        day::Day,
        dialogs::tests::{click, find, is_open, words_in},
        founding::tests::{day, press_on_map},
        sawmills::tests::mill_app,
    };

    /// Opens the dialog for a new sawmill in Aldoria's region.
    fn dialog_app(folder: &Folder, prepare: impl FnOnce(&mut Day)) -> App {
        let mut app = mill_app(folder);
        let mut game = app.world_mut().resource_mut::<Game>();
        let region = game.day().cities[0].region.unwrap();
        let build = |day: &mut Day| {
            prepare(day);
            day.build_sawmill(Vec2::new(30.0, 100.0), 3.0, region)
        };
        let id = game.change(build).unwrap();
        app.world_mut().commands().run_system_cached_with(open, id);
        app.update();
        app.update();
        app
    }

    fn words(app: &mut App) -> Vec<String> {
        let dialog = find::<SawmillDialog>(app);
        words_in(app, dialog)
    }

    #[test]
    fn a_sawmill_gets_larger_step_by_step() {
        let folder = Folder::new("mill-dialog");
        let mut app = dialog_app(&folder, |day| {
            let aldoria = day.countries[0].id;
            day.choose_country(aldoria).unwrap();
        });
        let button = find::<UpgradeButton>(&mut app);
        let expected = [
            ("Small", Some("Upgrade to medium")),
            ("Medium", Some("Upgrade to large")),
            ("Large", None),
        ];
        for (size, caption) in expected {
            let words = words(&mut app);
            let now = words.iter().position(|it| it == "What it is now").unwrap();
            assert_eq!(words[now - 1], size);
            assert!(words[1].contains("Aldoria"));
            assert_eq!(words[2], "Online");
            let node = app.world().get::<Node>(button).unwrap();
            assert_eq!(node.display != Display::None, caption.is_some());
            if let Some(caption) = caption {
                assert!(words.iter().any(|it| it == caption), "{words:?}");
                assert_eq!(app.world().resource::<InputFocus>().get(), Some(button));
                click(&mut app, button);
            }
        }
        assert_eq!(day(&app).sawmills[0].size, MillSize::Large);
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        press_on_map(&mut app, KeyCode::Escape);
        assert!(!is_open(&mut app));
    }

    #[test]
    fn others_cannot_upgrade_it() {
        let folder = Folder::new("mill-of-others");
        let mut app = dialog_app(&folder, |_| {});
        let button = find::<UpgradeButton>(&mut app);
        assert!(app.world().get::<InteractionDisabled>(button).is_some());
        let words = words(&mut app);
        let why = "This region belongs to Aldoria.";
        assert!(words.iter().any(|it| it == why), "{words:?}");
    }

    #[test]
    fn everybody_can_upgrade_one_without_an_owner() {
        let folder = Folder::new("mill-of-nobody");
        let mut app = dialog_app(&folder, |day| day.cities.clear());
        let words = words(&mut app);
        assert!(words[1].contains("nobody"));
        assert_eq!(words[2], "Offline. Nobody owns this region.");
        let button = find::<UpgradeButton>(&mut app);
        click(&mut app, button);
        assert_eq!(day(&app).sawmills[0].size, MillSize::Medium);
    }

    #[test]
    fn all_pictures_have_the_same_shape() {
        for size in MillSize::ALL {
            let picture = tiles::read(picture(size));
            let shape = picture.width() as f32 / picture.height() as f32;
            assert!((shape - tiles::SHAPE).abs() < 0.01, "{size:?}");
        }
    }
}
