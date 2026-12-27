//! What there is to know about a building that isn't in a city, such as a mine or a barracks. It
//! shows all sizes, and this is where the player upgrades it to the next one. `orders.rs` has the
//! part about the military units that some of them make.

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
    day::{BuildingKind, BuildingSize, Country},
    dialogs::{Close, scrolling, spawn_close_button, spawn_dialog, spawn_heading},
    game::Game,
    ids::BuildingId,
    orders::{self, OrdersPlugin},
    supply, tiles,
};

/// How wide a tile in the dialog is, how wide at least if there isn't enough room, what is between
/// them, and what is around them, in window pixels.
const TILE: f32 = 190.0;
const NARROWEST: f32 = 160.0;
const GAP: f32 = 12.0;
const PADDING: f32 = 24.0;

/// How many tiles are next to each other in the dialog of a shipyard, and how wide those are.
const SHIPS: usize = 3;
const SHIP_TILE: f32 = 206.0;

/// How much one can see of the pictures of other sizes, from 0 to 1.
const FAINT: f32 = 0.5;

pub struct BuildingDialogPlugin;

impl Plugin for BuildingDialogPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pictures>()
            .add_plugins(OrdersPlugin)
            .add_systems(
                Update,
                show_state
                    .run_if(any_with_component::<BuildingDialog>)
                    .run_if(resource_exists::<Game>),
            );
    }
}

/// The pictures of all kinds in all of their sizes.
#[derive(Resource)]
pub struct Pictures(Vec<(BuildingKind, BuildingSize, Handle<Image>)>);

impl FromWorld for Pictures {
    fn from_world(world: &mut World) -> Self {
        let all = BuildingKind::ALL.into_iter().flat_map(|kind| {
            let sizes = kind.sizes().iter().zip(pictures(kind));
            sizes.map(move |(size, file)| (kind, *size, file))
        });
        let load = |(kind, size, file)| (kind, size, tiles::load(world, file));
        Self(all.map(load).collect())
    }
}

/// The files with the pictures of a kind in all of its sizes, in the same order. All of them are
/// from the game itself.
pub fn pictures(kind: BuildingKind) -> Vec<&'static [u8]> {
    macro_rules! files {
        ($name:literal: $($size:literal)*) => {
            vec![$(include_bytes!(concat!("../assets/buildings/", $size, "_", $name, ".png"))),*]
        };
    }
    match kind {
        BuildingKind::Sawmill => files!("sawmill": "small" "medium" "large"),
        BuildingKind::Quarry => files!("quarry": "small" "medium" "large"),
        BuildingKind::IronMine => files!("iron_mine": "small" "medium" "large"),
        BuildingKind::SulphurMine => files!("sulphur_mine": "small" "medium" "large"),
        BuildingKind::OilWell => files!("oil_well": "small" "medium" "large"),
        BuildingKind::Barracks => files!("barracks": "medium" "large"),
        BuildingKind::ArcheryRange => files!("archery_range": "medium" "large"),
        BuildingKind::Stable => files!("stables": "medium" "large"),
        BuildingKind::Shipyard => files!("shipyard": "medium" "large"),
    }
}

/// The dialog, with what it is about.
#[derive(Component)]
struct BuildingDialog(BuildingId);

/// The tile for a size, its picture, and what it says about that size at the moment.
#[derive(Component)]
struct Tile(BuildingSize);

#[derive(Component)]
struct Picture(BuildingSize);

#[derive(Component)]
struct State(BuildingSize);

/// The button for the next size, and what it says.
#[derive(Component)]
struct UpgradeButton;

#[derive(Component)]
struct Caption;

pub fn open(
    In(id): In<BuildingId>,
    game: Res<Game>,
    pictures: Res<Pictures>,
    mut commands: Commands,
) {
    let day = game.day();
    let Some(building) = day.building(id) else {
        return;
    };
    let owner = day.owner_of(building.region);
    let pictures = pictures.0.iter().filter(|it| it.0 == building.kind);
    let is_yard = building.kind == BuildingKind::Shipyard;
    let sizes = building.kind.sizes().len();
    // There are a lot of ships.
    let (count, tile) = match is_yard {
        true => (SHIPS, SHIP_TILE),
        false => (sizes, TILE),
    };
    let size = Node {
        width: px(2.0 * PADDING + count as f32 * (tile + GAP) - GAP),
        max_height: percent(86),
        padding: UiRect::all(px(PADDING)),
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
    spawn_dialog(&mut commands, BuildingDialog(id), size, |card| {
        spawn_heading(card, owner.map(|it| it.color), building.kind.name());
        card.spawn((text(whose(owner), 13.0, MUTED), below.clone()));
        if !building.kind.is_military() {
            let (state, color) = match supply::check_building(day, building.kind, building.region) {
                Ok(()) => ("Online".into(), GREEN),
                Err(why) => (format!("Offline. {why}"), WARNING),
            };
            card.spawn((text(state, 13.0, color), below));
        }
        card.spawn(scrolling(0.0))
            .insert(list)
            .with_children(|list| {
                if building.kind.is_military() {
                    orders::spawn_orders(list, id);
                    let below = Node {
                        flex_shrink: 0.0,
                        margin: UiRect::bottom(px(9)),
                        ..default()
                    };
                    list.spawn((bold("Size", 15.0, PAPER), below));
                }
                list.spawn(tiles::grid(NARROWEST, GAP))
                    .with_children(|grid| {
                        for (_, size, picture) in pictures {
                            spawn_tile(grid, *size, picture.clone());
                        }
                    });
            });
        spawn_end(card, |row| {
            spawn_close_button(row);
            // In a shipyard, building a ship is what matters most.
            let (look, color) = match is_yard {
                true => (Look::Quiet, PAPER),
                false => (Look::Primary, INK),
            };
            row.spawn((UpgradeButton, button(look)))
                .with_child((Caption, bold("", 14.0, color)))
                .observe(upgrade);
            if is_yard {
                orders::spawn_order_button(row);
            }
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

fn spawn_tile(grid: &mut ChildSpawnerCommands, size: BuildingSize, picture: Handle<Image>) {
    let look = (
        BackgroundColor(MUTED.with_alpha(0.08)),
        BorderColor::all(LINE),
    );
    grid.spawn((Tile(size), tiles::tile(), look))
        .with_children(|tile| {
            let picture = (ImageNode::new(picture), Picture(size));
            let about = (tiles::about(""), State(size));
            tiles::fill(tile, picture, size.name(), about);
        });
}

fn upgrade(
    _: On<Activate>,
    dialog: Single<&BuildingDialog>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
) {
    let id = dialog.0;
    let result = game.change(|day| day.upgrade(id));
    notice.0 = result.err().unwrap_or_default();
}

/// Shows which size it has now, and what it can become.
fn show_state(
    game: Res<Game>,
    dialog: Single<Ref<BuildingDialog>>,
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
    let Some(building) = day.building(dialog.0) else {
        commands.trigger(Close);
        return;
    };
    let now = building.size;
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
    match day.check_region(Some(building.region)) {
        Ok(()) if building.kind == BuildingKind::Shipyard => {}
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
        buildings::tests::building_app,
        data_folder::tests::Folder,
        day::Day,
        dialogs::tests::{click, find, is_open, words_in},
        founding::tests::{day, press_on_map},
    };

    /// Opens the dialog for a new one in Aldoria's region.
    fn dialog_app(folder: &Folder, kind: BuildingKind, prepare: impl FnOnce(&mut Day)) -> App {
        let mut app = building_app(folder);
        let mut game = app.world_mut().resource_mut::<Game>();
        let region = game.day().cities[0].region.unwrap();
        let build = |day: &mut Day| {
            prepare(day);
            day.build(kind, Vec2::new(30.0, 100.0), 3.0, region)
        };
        let id = game.change(build).unwrap();
        app.world_mut().commands().run_system_cached_with(open, id);
        app.update();
        app.update();
        app
    }

    fn words(app: &mut App) -> Vec<String> {
        let dialog = find::<BuildingDialog>(app);
        words_in(app, dialog)
    }

    #[test]
    fn a_mine_gets_larger_step_by_step() {
        let folder = Folder::new("mine-dialog");
        let mut app = dialog_app(&folder, BuildingKind::IronMine, |day| {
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
        assert_eq!(day(&app).buildings[0].size, BuildingSize::Large);
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        press_on_map(&mut app, KeyCode::Escape);
        assert!(!is_open(&mut app));
    }

    #[test]
    fn a_barracks_is_never_small_or_offline() {
        let folder = Folder::new("barracks-dialog");
        let mut app = dialog_app(&folder, BuildingKind::Barracks, |day| {
            let aldoria = day.countries[0].id;
            day.choose_country(aldoria).unwrap();
        });
        let button = find::<UpgradeButton>(&mut app);
        let sizes = 3..8;
        assert!(words(&mut app)[2].starts_with("Drag a militia in this region onto the barracks"));
        assert_eq!(
            words(&mut app)[sizes.clone()],
            [
                "Size",
                "Medium",
                "What it is now",
                "Large",
                "The next upgrade"
            ]
        );
        click(&mut app, button);
        assert_eq!(
            words(&mut app)[sizes],
            [
                "Size",
                "Medium",
                "What it was before",
                "Large",
                "What it is now"
            ]
        );
        let node = app.world().get::<Node>(button).unwrap();
        assert_eq!(node.display, Display::None);
    }

    #[test]
    fn others_cannot_upgrade_it() {
        let folder = Folder::new("mine-of-others");
        let mut app = dialog_app(&folder, BuildingKind::Quarry, |_| {});
        let button = find::<UpgradeButton>(&mut app);
        assert!(app.world().get::<InteractionDisabled>(button).is_some());
        let words = words(&mut app);
        let why = "This region belongs to Aldoria.";
        assert!(words.iter().any(|it| it == why), "{words:?}");
    }

    #[test]
    fn everybody_can_upgrade_one_without_an_owner() {
        let folder = Folder::new("mine-of-nobody");
        let kind = BuildingKind::Sawmill;
        let mut app = dialog_app(&folder, kind, |day| day.cities.clear());
        let words = words(&mut app);
        assert!(words[1].contains("nobody"));
        assert_eq!(words[2], "Offline. Nobody owns this region.");
        let button = find::<UpgradeButton>(&mut app);
        click(&mut app, button);
        assert_eq!(day(&app).buildings[0].size, BuildingSize::Medium);
    }

    #[test]
    fn all_pictures_have_the_same_shape() {
        for kind in BuildingKind::ALL {
            let pictures = pictures(kind);
            assert_eq!(pictures.len(), kind.sizes().len());
            for picture in pictures.into_iter().map(tiles::read) {
                let shape = picture.width() as f32 / picture.height() as f32;
                assert!((shape - tiles::SHAPE).abs() < 0.01, "{kind:?}");
            }
        }
    }
}
