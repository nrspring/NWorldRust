//! What there is to know about a building that takes something from the land, such as a mine. It
//! shows all three sizes, and this is where the player upgrades it to the next one.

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
    day::{Country, ExtractorKind, ExtractorSize},
    dialogs::{Close, scrolling, spawn_close_button, spawn_dialog, spawn_heading},
    game::Game,
    ids::ExtractorId,
    supply, tiles,
};

/// How wide the dialog is, how wide a tile in it at least, and what is between them, in window
/// pixels.
const WIDTH: f32 = 640.0;
const NARROWEST: f32 = 160.0;
const GAP: f32 = 12.0;

/// How much one can see of the pictures of other sizes, from 0 to 1.
const FAINT: f32 = 0.5;

pub struct ExtractorDialogPlugin;

impl Plugin for ExtractorDialogPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pictures>().add_systems(
            Update,
            show_state
                .run_if(any_with_component::<ExtractorDialog>)
                .run_if(resource_exists::<Game>),
        );
    }
}

const KINDS: usize = ExtractorKind::ALL.len();
const SIZES: usize = ExtractorSize::ALL.len();

/// The pictures of all sizes of all kinds, in the same order.
#[derive(Resource)]
pub struct Pictures([[Handle<Image>; SIZES]; KINDS]);

impl FromWorld for Pictures {
    fn from_world(world: &mut World) -> Self {
        Self(ExtractorKind::ALL.map(|kind| tiles::load(world, pictures(kind))))
    }
}

/// The files with the pictures of all sizes of a kind, in the same order. All of them are from the
/// game itself.
pub fn pictures(kind: ExtractorKind) -> [&'static [u8]; SIZES] {
    macro_rules! files {
        ($name:literal) => {
            [
                include_bytes!(concat!("../assets/extractors/small_", $name, ".png")),
                include_bytes!(concat!("../assets/extractors/medium_", $name, ".png")),
                include_bytes!(concat!("../assets/extractors/large_", $name, ".png")),
            ]
        };
    }
    match kind {
        ExtractorKind::Sawmill => files!("sawmill"),
        ExtractorKind::Quarry => files!("quarry"),
        ExtractorKind::IronMine => files!("iron_mine"),
        ExtractorKind::SulphurMine => files!("sulphur_mine"),
        ExtractorKind::OilWell => files!("oil_well"),
    }
}

/// The dialog, with what it is about.
#[derive(Component)]
struct ExtractorDialog(ExtractorId);

/// The tile for a size, its picture, and what it says about that size at the moment.
#[derive(Component)]
struct Tile(ExtractorSize);

#[derive(Component)]
struct Picture(ExtractorSize);

#[derive(Component)]
struct State(ExtractorSize);

/// The button for the next size, and what it says.
#[derive(Component)]
struct UpgradeButton;

#[derive(Component)]
struct Caption;

pub fn open(
    In(id): In<ExtractorId>,
    game: Res<Game>,
    pictures: Res<Pictures>,
    mut commands: Commands,
) {
    let day = game.day();
    let Some(extractor) = day.extractor(id) else {
        return;
    };
    let owner = day.owner_of(extractor.region);
    let kinds = ExtractorKind::ALL.into_iter().zip(&pictures.0);
    let pictures = kinds.filter(|it| it.0 == extractor.kind);
    let pictures = pictures.flat_map(|it| it.1.clone());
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
    spawn_dialog(&mut commands, ExtractorDialog(id), size, |card| {
        spawn_heading(card, owner.map(|it| it.color), extractor.kind.name());
        card.spawn((text(whose(owner), 13.0, MUTED), below.clone()));
        let (state, color) = match supply::check(day, extractor.region) {
            Ok(()) => ("Online".into(), GREEN),
            Err(why) => (format!("Offline. {why}"), WARNING),
        };
        card.spawn((text(state, 13.0, color), below));
        card.spawn(scrolling(0.0))
            .insert(list)
            .with_children(|list| {
                list.spawn(tiles::grid(NARROWEST, GAP))
                    .with_children(|grid| {
                        for (size, picture) in ExtractorSize::ALL.into_iter().zip(pictures) {
                            spawn_tile(grid, size, picture);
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

fn spawn_tile(grid: &mut ChildSpawnerCommands, size: ExtractorSize, picture: Handle<Image>) {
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
    dialog: Single<&ExtractorDialog>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
) {
    let id = dialog.0;
    let result = game.change(|day| day.upgrade_extractor(id));
    notice.0 = result.err().unwrap_or_default();
}

/// Shows which size it has now, and what it can become.
fn show_state(
    game: Res<Game>,
    dialog: Single<Ref<ExtractorDialog>>,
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
    let Some(extractor) = day.extractor(dialog.0) else {
        commands.trigger(Close);
        return;
    };
    let now = extractor.size;
    let next = now.next();
    for (Tile(size), mut border) in &mut borders {
        let color = if *size == now { BRASS } else { LINE };
        border.set_if_neq(BorderColor::all(color));
    }
    for (Picture(size), mut picture) in &mut pictures {
        let alpha = if *size == now { 1.0 } else { FAINT };
        picture.color = Color::WHITE.with_alpha(alpha);
    }
    for (State(size), mut words, mut color) in &mut states {
        let (state, wanted) = if *size == now {
            ("What it is now", PAPER)
        } else if *size < now {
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
    match day.check_region(Some(extractor.region)) {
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
        extractors::tests::industry_app,
        founding::tests::{day, press_on_map},
    };

    /// Opens the dialog for a new one in Aldoria's region.
    fn dialog_app(folder: &Folder, kind: ExtractorKind, prepare: impl FnOnce(&mut Day)) -> App {
        let mut app = industry_app(folder);
        let mut game = app.world_mut().resource_mut::<Game>();
        let region = game.day().cities[0].region.unwrap();
        let build = |day: &mut Day| {
            prepare(day);
            day.build_extractor(kind, Vec2::new(30.0, 100.0), 3.0, region)
        };
        let id = game.change(build).unwrap();
        app.world_mut().commands().run_system_cached_with(open, id);
        app.update();
        app.update();
        app
    }

    fn words(app: &mut App) -> Vec<String> {
        let dialog = find::<ExtractorDialog>(app);
        words_in(app, dialog)
    }

    #[test]
    fn a_mine_gets_larger_step_by_step() {
        let folder = Folder::new("mine-dialog");
        let mut app = dialog_app(&folder, ExtractorKind::IronMine, |day| {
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
            assert_eq!(words[0], "Iron mine");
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
        assert_eq!(day(&app).extractors[0].size, ExtractorSize::Large);
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        press_on_map(&mut app, KeyCode::Escape);
        assert!(!is_open(&mut app));
    }

    #[test]
    fn others_cannot_upgrade_it() {
        let folder = Folder::new("mine-of-others");
        let mut app = dialog_app(&folder, ExtractorKind::Quarry, |_| {});
        let button = find::<UpgradeButton>(&mut app);
        assert!(app.world().get::<InteractionDisabled>(button).is_some());
        let words = words(&mut app);
        let why = "This region belongs to Aldoria.";
        assert!(words.iter().any(|it| it == why), "{words:?}");
    }

    #[test]
    fn everybody_can_upgrade_one_without_an_owner() {
        let folder = Folder::new("mine-of-nobody");
        let kind = ExtractorKind::Sawmill;
        let mut app = dialog_app(&folder, kind, |day| day.cities.clear());
        let words = words(&mut app);
        assert!(words[1].contains("nobody"));
        assert_eq!(words[2], "Offline. Nobody owns this region.");
        let button = find::<UpgradeButton>(&mut app);
        click(&mut app, button);
        assert_eq!(day(&app).extractors[0].size, ExtractorSize::Medium);
    }

    #[test]
    fn all_pictures_have_the_same_shape() {
        for kind in ExtractorKind::ALL {
            for picture in pictures(kind).map(tiles::read) {
                let shape = picture.width() as f32 / picture.height() as f32;
                assert!((shape - tiles::SHAPE).abs() < 0.01, "{kind:?}");
            }
        }
    }
}
