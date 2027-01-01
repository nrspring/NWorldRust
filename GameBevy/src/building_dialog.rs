//! What there is to know about a building that isn't in a city, such as a mine or a barracks. It
//! shows all sizes, and this is where the player upgrades it to the next one. `orders.rs` has the
//! part about the military units that some of them make, `factory_part.rs` the one about what
//! factories make, and `garrison.rs` the one about those who are in a fort.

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
    daily::output,
    day::{BuildingKind, BuildingSize, Country},
    dialogs::{
        Close, ShowDialogs, grouped, scrolling, spawn_close_button, spawn_dialog, spawn_heading,
    },
    factories::full_batch,
    factory_part::{self, FactoryPartPlugin},
    forts,
    game::Game,
    garrison::{self, GarrisonPlugin},
    ids::BuildingId,
    news::counted,
    orders::{self, OrdersPlugin},
    stock::Stock,
    store_part::{self, StorePartPlugin},
    subject::Subject,
    supply, supply_switch, tiles,
};

/// How wide a tile in the dialog is, how wide at least if there isn't enough room, what is between
/// them, and what is around them, in window pixels.
const TILE: f32 = 190.0;
const NARROWEST: f32 = 160.0;
const GAP: f32 = 12.0;
const PADDING: f32 = 24.0;

/// How much of the height of the window the dialog takes at most. The rest is for the header and
/// the footer.
const HIGHEST: f32 = 90.0;

/// How many tiles are next to each other in the dialog of a shipyard, and how wide those are.
const SHIPS: usize = 3;
const SHIP_TILE: f32 = 206.0;

/// How much one can see of the pictures of other sizes, from 0 to 1.
const FAINT: f32 = 0.5;

pub struct BuildingDialogPlugin;

impl Plugin for BuildingDialogPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pictures>()
            .add_plugins((
                OrdersPlugin,
                GarrisonPlugin,
                StorePartPlugin,
                FactoryPartPlugin,
            ))
            .add_systems(
                Update,
                (show_state, show_condition)
                    .in_set(ShowDialogs)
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
        BuildingKind::PowderMill => files!("powder_mill": "medium" "large"),
        BuildingKind::Ironworks => files!("ironworks": "medium" "large"),
        BuildingKind::Barracks => files!("barracks": "medium" "large"),
        BuildingKind::ArtilleryRange => files!("artillery_range": "medium" "large"),
        BuildingKind::Stable => files!("stables": "medium" "large"),
        BuildingKind::Shipyard => files!("shipyard": "medium" "large"),
        BuildingKind::Fort => files!("fort": "medium" "large"),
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

/// A line that says how it is doing.
#[derive(Component, Clone, Copy, PartialEq)]
enum Line {
    /// Whether it is online.
    Online,
    /// How long it lasts.
    Condition,
}

/// The button that makes it as good as new. It is only there if that makes a difference.
#[derive(Component)]
struct RepairButton;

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
    let owner = day.owner_of_building(building);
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
        max_height: percent(HIGHEST),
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
        card.spawn((text(whose(building, owner), 13.0, MUTED), below.clone()));
        for line in [Line::Online, Line::Condition] {
            card.spawn((line, text("", 13.0, MUTED), below.clone()));
        }
        card.spawn(scrolling(0.0))
            .insert(list)
            .with_children(|list| {
                if building.kind == BuildingKind::Fort {
                    garrison::spawn_garrison(list, id);
                    store_part::spawn_store(list, id);
                    supply_switch::spawn_supply_switch(list, day, Subject::Building(id));
                } else if building.kind.is_military() {
                    orders::spawn_orders(list, id);
                } else if building.kind.is_factory() {
                    factory_part::spawn_part(list, id);
                }
                if building.kind.is_military() || building.kind.is_factory() {
                    let above = if building.kind == BuildingKind::Fort {
                        18.0
                    } else {
                        0.0
                    };
                    let around = Node {
                        flex_shrink: 0.0,
                        margin: UiRect::vertical(px(9)).with_top(px(above)),
                        ..default()
                    };
                    list.spawn((bold("Size", 15.0, PAPER), around));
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
            row.spawn((RepairButton, button(Look::Quiet)))
                .with_child(text("Repair", 14.0, PAPER))
                .observe(repair);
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
fn whose(building: &crate::day::Building, owner: Option<&Country>) -> String {
    match owner {
        Some(owner) if building.holder.is_some() => {
            format!(
                "Belongs to {}, who holds it. The region doesn't.",
                owner.name
            )
        }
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

fn repair(
    _: On<Activate>,
    dialog: Single<&BuildingDialog>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
    mut focus: ResMut<InputFocus>,
) {
    let id = dialog.0;
    let result = game.change(|day| day.repair_building(id));
    notice.0 = result.err().unwrap_or_default();
    // The button goes away.
    focus.clear();
}

/// Says whether it is online and how long it lasts.
fn show_condition(
    game: Res<Game>,
    dialog: Single<Ref<BuildingDialog>>,
    lines: Query<(&Line, &mut Text, &mut TextColor, &mut Node), Without<RepairButton>>,
    mut button: Single<&mut Node, With<RepairButton>>,
) {
    if !dialog.is_added() && !game.is_changed() {
        return;
    }
    let day = game.day();
    let Some(building) = day.building(dialog.0) else {
        return;
    };
    let wear = building.wear();
    for (line, mut words, mut color, mut node) in lines {
        let shown = match (line, supply::check_building(day, building)) {
            (Line::Online, Err(why)) => Some((format!("Offline. {why}"), WARNING)),
            (Line::Online, Ok(())) if building.kind.is_military() => None,
            (Line::Online, Ok(())) => Some(("Online".into(), GREEN)),
            (Line::Condition, _) if wear.is_out() => None,
            (Line::Condition, _) => {
                let days = counted(wear.left() as usize, "day");
                let words = format!("Condition: {}%. It lasts for {days}.", wear.condition());
                Some((words, if wear.is_urgent() { WARNING } else { MUTED }))
            }
        };
        node.display = match &shown {
            Some(_) => Display::Flex,
            None => Display::None,
        };
        (words.0, color.0) = shown.unwrap_or((String::new(), MUTED));
    }
    let can_repair = wear.is_worn() && day.check_owner(building).is_ok();
    button.display = match can_repair {
        true => Display::Flex,
        false => Display::None,
    };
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
        let made = match building.kind.is_factory() {
            true => full_batch(building.kind, *size, building.making).made,
            false => output(building.kind, *size),
        };
        words.0 = match made {
            _ if building.kind == BuildingKind::Fort => {
                let room = grouped(forts::room(*size).into());
                format!("{state}\nRoom for {room}")
            }
            Stock::NOTHING => state.into(),
            stock => format!("{state}\n{} a day", stock.in_words()),
        };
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
    match day.check_owner(building) {
        Ok(()) if building.kind == BuildingKind::Shipyard => {}
        Ok(()) => focus.set(button, FocusCause::Navigated),
        Err(why) => {
            notice.0 = why;
            commands.entity(button).insert(InteractionDisabled);
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{
        buildings::tests::building_app,
        data_folder::tests::Folder,
        day::Day,
        dialogs::tests::{click, find, is_open, words_in},
        founding::tests::{day, press_on_map},
    };

    /// Opens the dialog for a new one in Aldoria's region.
    pub fn dialog_app(folder: &Folder, kind: BuildingKind, prepare: impl FnOnce(&mut Day)) -> App {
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

    /// What it says about a new building.
    const CONDITION: &str = "Condition: 100%. It lasts for 200 days.";

    /// Changes something about the building while its dialog is open.
    fn wear_down(app: &mut App, worn: u32) {
        let mut game = app.world_mut().resource_mut::<Game>();
        let wear = |day: &mut Day| {
            day.buildings[0].worn = worn;
            Ok(())
        };
        game.change(wear).unwrap();
        app.update();
    }

    #[test]
    fn repairs_make_it_as_good_as_new() {
        let folder = Folder::new("repair-dialog");
        let mut app = dialog_app(&folder, BuildingKind::Barracks, |day| {
            let aldoria = day.countries[0].id;
            day.choose_country(aldoria).unwrap();
        });
        let button = find::<RepairButton>(&mut app);
        let is_shown = |app: &App| {
            let node = app.world().get::<Node>(button).unwrap();
            node.display != Display::None
        };
        assert!(!is_shown(&app));
        wear_down(&mut app, 199);
        assert_eq!(words(&mut app)[3], "Condition: 1%. It lasts for 1 day.");
        assert!(is_shown(&app));
        wear_down(&mut app, 200);
        let expected = "Offline. It is worn out, and has to be repaired.";
        assert_eq!(words(&mut app)[2..4], [expected, ""]);
        click(&mut app, button);
        assert_eq!(words(&mut app)[2..4], ["", CONDITION]);
        assert!(!is_shown(&app) && is_open(&mut app));
        assert_eq!(day(&app).buildings[0].worn, 0);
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
            ("Small", 50, Some("Upgrade to medium")),
            ("Medium", 100, Some("Upgrade to large")),
            ("Large", 200, None),
        ];
        for (size, iron, caption) in expected {
            let words = words(&mut app);
            let is_now = |it: &String| it.starts_with("What it is now\n");
            let now = words.iter().position(is_now).unwrap();
            assert_eq!(words[now - 1], size);
            assert_eq!(words[now], format!("What it is now\n{iron} iron a day"));
            assert_eq!(words[0], "Iron mine");
            assert!(words[1].contains("Aldoria"));
            assert_eq!(words[2..4], ["Online", CONDITION]);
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
        let sizes = 7..12;
        assert_eq!(words(&mut app)[2..4], ["", CONDITION]);
        assert_eq!(
            words(&mut app)[4..7],
            [
                "Drag units in this region onto the barracks to train them.",
                "Troops",
                "From militia, 100 a day\n20 coins, 1 iron each\nThen 3 coins a day each",
            ]
        );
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
        // Now it is larger than it has to be.
        assert!(words(&mut app)[6].starts_with("From militia, 200 a day"));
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
