//! The part of a building's dialog that is about making military units. While the building is busy,
//! it says with what. Otherwise, a shipyard shows all ships that it can build, and the others show
//! who can be trained there, and how. `production.rs` has the rules for that.

use bevy::{prelude::*, ui::InteractionDisabled, ui_widgets::Activate};
use world_view_bevy::{
    map::WorldMap,
    widgets::{INK, LINE, Lit, Look, MUTED, PAPER, WARNING, bold, button, text},
};

use crate::{
    ammunition::CREW,
    arming::Cannons,
    camps,
    cards::{Notice, column},
    day::{Building, BuildingKind, Day},
    dialogs::{Close, ShowParts, grouped},
    game::Game,
    ids::BuildingId,
    production::{Order, Work},
    progress,
    radial::Selected,
    rules::{FREE, Rules},
    ships::ShipKind,
    subject::Subject,
    tiles,
    troops::TroopKind,
    units::Unit,
};

/// How wide the tiles are at least, and what is between them, in window pixels.
const NARROWEST: f32 = 160.0;
const GAP: f32 = 12.0;

/// How much one can see of the picture of what isn't possible, from 0 to 1.
const FAINT: f32 = 0.35;

pub struct OrdersPlugin;

impl Plugin for OrdersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pictures>().add_systems(
            Update,
            (
                show_orders.run_if(resource_exists::<WorldMap>),
                show_choice.run_if(any_match_filter::<Changed<Orders>>),
            )
                .chain()
                .in_set(ShowParts)
                .run_if(any_with_component::<Orders>)
                .run_if(resource_exists::<Game>),
        );
    }
}

/// The pictures of all ships, and of all troops that have been trained.
#[derive(Resource)]
pub struct Pictures {
    ships: Vec<(ShipKind, Handle<Image>)>,
    troops: Vec<(TroopKind, Handle<Image>)>,
}

impl FromWorld for Pictures {
    fn from_world(world: &mut World) -> Self {
        let ships = ShipKind::ALL.map(|kind| (kind, tiles::load(world, picture(kind))));
        let troops = TROOPS.map(|(kind, file)| (kind, tiles::load(world, file)));
        Self {
            ships: ships.into(),
            troops: troops.into(),
        }
    }
}

impl Pictures {
    pub fn of_troops(&self, kind: TroopKind) -> Option<Handle<Image>> {
        let picture = self.troops.iter().find(|it| it.0 == kind);
        picture.map(|it| it.1.clone())
    }
}

/// The files with the pictures of troops.
const TROOPS: [(TroopKind, &[u8]); 6] = [
    (
        TroopKind::Troops,
        include_bytes!("../assets/units/troops.png"),
    ),
    (
        TroopKind::LightArtillery,
        include_bytes!("../assets/units/light_artillery.png"),
    ),
    (
        TroopKind::Artillery,
        include_bytes!("../assets/units/artillery.png"),
    ),
    (
        TroopKind::HeavyArtillery,
        include_bytes!("../assets/units/heavy_artillery.png"),
    ),
    (
        TroopKind::LightCavalry,
        include_bytes!("../assets/units/light_cavalry.png"),
    ),
    (
        TroopKind::HeavyCavalry,
        include_bytes!("../assets/units/heavy_cavalry.png"),
    ),
];

/// The file with the picture of a ship. All of them are from the game itself.
fn picture(kind: ShipKind) -> &'static [u8] {
    match kind {
        ShipKind::Frigate => include_bytes!("../assets/units/frigate.png"),
        ShipKind::MediumWarship => include_bytes!("../assets/units/medium_warship.png"),
        ShipKind::LargeWarship => include_bytes!("../assets/units/large_warship.png"),
        ShipKind::SmallTransport => include_bytes!("../assets/units/small_transport.png"),
        ShipKind::MediumTransport => include_bytes!("../assets/units/medium_transport.png"),
        ShipKind::LargeTransport => include_bytes!("../assets/units/large_transport.png"),
    }
}

/// This part of the dialog, with the ship that the player has chosen.
#[derive(Component)]
struct Orders {
    building: BuildingId,
    chosen: Option<ShipKind>,
}

/// The tile for a ship.
#[derive(Component)]
struct ShipTile(ShipKind);

/// The button that begins with the ship that is chosen.
#[derive(Component)]
struct OrderButton;

/// Adds this part to a dialog. It is filled in the next frame, and again whenever something has
/// changed.
pub fn spawn_orders(dialog: &mut ChildSpawnerCommands, building: BuildingId) {
    let node = Node {
        flex_shrink: 0.0,
        margin: UiRect::bottom(px(18)),
        ..column(9.0)
    };
    let orders = Orders {
        building,
        chosen: None,
    };
    dialog.spawn((orders, node));
}

/// Adds the button to the end of the dialog of a shipyard. It is only there while a ship is chosen.
pub fn spawn_order_button(row: &mut ChildSpawnerCommands) {
    let mut button = row.spawn((OrderButton, button(Look::Primary)));
    button
        .with_child(bold("", 14.0, INK))
        .observe(order)
        .entry::<Node>()
        .and_modify(|mut node| node.display = Display::None);
}

fn show_orders(
    game: Res<Game>,
    map: Res<WorldMap>,
    pictures: Res<Pictures>,
    orders: Single<(Entity, &mut Orders)>,
    mut commands: Commands,
) {
    let (entity, mut orders) = orders.into_inner();
    if !orders.is_added() && !game.is_changed() {
        return;
    }
    orders.chosen = None;
    let day = game.day();
    let mut part = commands.entity(entity);
    part.despawn_children();
    let Some(building) = day.building(orders.building) else {
        return;
    };
    part.with_children(|part| match building.work {
        Some(work) => spawn_work(part, day, building, &work),
        None if building.kind == BuildingKind::Shipyard => {
            spawn_ships(part, day, &map, building, &pictures);
        }
        None => spawn_troops(part, day.rules, building, &pictures),
    });
}

/// Shows who can be trained in a building. The player doesn't choose one of them here, because the
/// troop that is dragged onto the building decides that.
fn spawn_troops(
    part: &mut ChildSpawnerCommands,
    rules: Rules,
    building: &Building,
    pictures: &Pictures,
) {
    let noun = building.kind.noun();
    let words = format!("Drag units in this region onto the {noun} to train them.");
    part.spawn(text(words, 14.0, MUTED));
    part.spawn(tiles::grid(NARROWEST, GAP))
        .with_children(|grid| {
            for kind in TroopKind::trained_in(building.kind) {
                let look = (
                    BackgroundColor(MUTED.with_alpha(0.08)),
                    BorderColor::all(LINE),
                );
                let picture = pictures.of_troops(kind).unwrap_or_default();
                let (picture, words) = shown(picture, about_troops(rules, building, kind));
                grid.spawn((tiles::tile(), look))
                    .with_children(|tile| tiles::fill(tile, picture, kind.name(), words));
            }
        });
}

/// What it takes to train somebody in a building, or why that isn't possible.
fn about_troops(rules: Rules, building: &Building, kind: TroopKind) -> Result<String, String> {
    let school = kind.school().ok_or("Nobody is trained for that.")?;
    if building.size < school.size {
        return Err(format!("Needs a large {}", building.kind.noun()));
    }
    let (before, count) = (school.before.noun(), kind.trained_per_day(building.size));
    if rules.is_testing() {
        return Ok(format!("From {before}\n{FREE}"));
    }
    let (cost, pay) = (kind.cost().in_words(), kind.pay());
    let cannons = match kind.gun() {
        Some(gun) => format!("\n{} for every {CREW} of them", gun.one()),
        None => String::new(),
    };
    Ok(format!(
        "From {before}, {count} a day\n{cost} each{cannons}\nThen {pay} coins a day each"
    ))
}

/// The picture and the words on a tile for something that is possible or not.
fn shown(picture: Handle<Image>, about: Result<String, String>) -> (ImageNode, impl Bundle) {
    let mut picture = ImageNode::new(picture);
    if about.is_err() {
        picture.color = Color::WHITE.with_alpha(FAINT);
    }
    let (words, color) = match about {
        Ok(words) => (words, MUTED),
        Err(why) => (why, WARNING),
    };
    (picture, text(words, 12.0, color))
}

/// Says what a building is busy with, and how far it has got.
fn spawn_work(part: &mut ChildSpawnerCommands, day: &Day, building: &Building, work: &Work) {
    let what = match work.order {
        Order::Training { troop, .. } => {
            let members = day.troop(troop).map_or(0, |it| it.members);
            let noun = day.product_of(building).unwrap_or_default().to_lowercase();
            format!("Training {} {noun}", grouped(members.into()))
        }
        Order::Ship { kind, .. } => format!("Building a {}", kind.noun()),
    };
    let row = Node {
        justify_content: JustifyContent::SpaceBetween,
        align_items: AlignItems::Center,
        column_gap: px(12),
        ..default()
    };
    part.spawn(row).with_children(|row| {
        row.spawn(bold(what, 15.0, PAPER));
        let left = format!("Ready in {}", work.time_left(day.date));
        row.spawn(text(left, 14.0, MUTED));
    });
    progress::spawn_bar(part, work.share(day.date), 6.0);
}

fn spawn_ships(
    part: &mut ChildSpawnerCommands,
    day: &Day,
    map: &WorldMap,
    yard: &Building,
    pictures: &Pictures,
) {
    part.spawn(bold("Ships", 15.0, PAPER));
    if let Err(why) = day.check_free(yard) {
        part.spawn(text(why, 14.0, MUTED));
        return;
    }
    part.spawn(tiles::grid(NARROWEST, GAP))
        .with_children(|grid| {
            for (kind, picture) in &pictures.ships {
                let about = about(day, map, yard, *kind);
                spawn_ship(grid, *kind, picture.clone(), about);
            }
        });
}

/// What it takes to build a ship, or why that isn't possible.
fn about(day: &Day, map: &WorldMap, yard: &Building, kind: ShipKind) -> Result<String, String> {
    let Some(days) = kind.days(yard.size) else {
        return Err("Needs a large shipyard".into());
    };
    if camps::berth(map, day, yard, kind).is_none() {
        return Err(no_water(kind));
    }
    let guns = guns(kind);
    if day.rules.is_testing() {
        return Ok(format!("{}\n{FREE}{guns}", kind.waters()));
    }
    // Each amount stays in one piece.
    let cost = kind.cost().in_words().replace(' ', "\u{a0}");
    let cost = cost.replace(",\u{a0}", ", ");
    let pay = format!("Then {} coins a day", kind.pay());
    let words = format!(
        "{days} days  \u{b7}  {}\n{cost}\n{pay}{guns}",
        kind.waters()
    );
    match day.check_ship(yard.id, kind) {
        Ok(_) => Ok(words),
        Err(_) => Err(format!("Too expensive: {cost}")),
    }
}

/// How many cannons the player can put on a ship later, or what a transport carries, on a line of
/// its own.
fn guns(kind: ShipKind) -> String {
    let Cannons {
        light,
        medium,
        heavy,
    } = kind.most_cannons();
    match (light, medium, heavy) {
        (0, 0, 0) => format!(
            "\n{} places for people and cannons",
            grouped(kind.hold().into())
        ),
        (_, _, 0) => format!("\nRoom for {light} light and {medium} medium cannons"),
        _ => format!("\nRoom for {light} light, {medium} medium and {heavy} heavy cannons"),
    }
}

fn no_water(kind: ShipKind) -> String {
    let noun = kind.noun();
    format!("There is no room in the water here for a {noun}.")
}

fn spawn_ship(
    grid: &mut ChildSpawnerCommands,
    kind: ShipKind,
    picture: Handle<Image>,
    about: Result<String, String>,
) {
    let is_possible = about.is_ok();
    let (picture, words) = shown(picture, about);
    let mut tile = grid.spawn((ShipTile(kind), button(Look::Quiet)));
    tile.insert(tiles::tile())
        .with_children(|tile| tiles::fill(tile, picture, kind.name(), words))
        .observe(choose);
    if !is_possible {
        tile.insert(InteractionDisabled);
    }
}

fn choose(activate: On<Activate>, tiles: Query<&ShipTile>, mut orders: Single<&mut Orders>) {
    if let Ok(ShipTile(kind)) = tiles.get(activate.event_target()) {
        orders.chosen = Some(*kind);
    }
}

/// Lights the tile of the ship that is chosen, and shows the button for it.
fn show_choice(
    orders: Single<&Orders>,
    tiles: Query<(Entity, &ShipTile)>,
    button: Option<Single<(&mut Node, &Children), With<OrderButton>>>,
    mut captions: Query<&mut Text>,
    mut commands: Commands,
) {
    for (tile, ShipTile(kind)) in &tiles {
        match orders.chosen == Some(*kind) {
            true => _ = commands.entity(tile).insert(Lit),
            false => _ = commands.entity(tile).remove::<Lit>(),
        }
    }
    let Some(button) = button else {
        return;
    };
    let (mut node, children) = button.into_inner();
    let Some(kind) = orders.chosen else {
        node.display = Display::None;
        return;
    };
    node.display = Display::Flex;
    for child in children {
        if let Ok(mut caption) = captions.get_mut(*child) {
            caption.0 = format!("Build a {}", kind.noun());
        }
    }
}

fn order(
    _: On<Activate>,
    orders: Single<&Orders>,
    map: Res<WorldMap>,
    mut game: ResMut<Game>,
    mut selected: ResMut<Selected>,
    mut notice: Single<&mut Text, With<Notice>>,
    mut commands: Commands,
) {
    let Some(kind) = orders.chosen else {
        return;
    };
    let result = game.change(|day| {
        let yard = *day
            .building(orders.building)
            .ok_or("There is no such shipyard.")?;
        let berth = camps::berth(&map, day, &yard, kind).ok_or_else(|| no_water(kind))?;
        day.order_ship(yard.id, kind, berth, yard.heading)?;
        let is_done = day.building(yard.id).is_some_and(|it| it.work.is_none());
        Ok(day.ships.last().filter(|_| is_done).map(|it| it.id))
    });
    match result {
        // It is on the water already, and the player can send it somewhere.
        Ok(Some(ship)) => {
            selected.0 = Some(Subject::Unit(Unit::Ship(ship)));
            commands.trigger(Close);
        }
        // The dialog says how long it takes.
        Ok(None) => notice.0 = String::new(),
        Err(why) => notice.0 = why,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        building_dialog,
        data_folder::tests::Folder,
        day::BuildingSize,
        dialogs::tests::{click, find, is_open, words_in},
        founding::tests::{app_on, day},
        game::tests::founded_game,
        shores::{self, tests::shallow_coast},
    };

    /// The dialog of a new shipyard on the coast.
    fn yard_app(folder: &Folder) -> App {
        let map = shallow_coast;
        let mut game = founded_game(folder);
        game.change(|day| {
            let place = shores::places_near(&map(), Vec2::new(98.0, 50.0)).next();
            let place = place.unwrap();
            let heading = shores::heading_at(&map(), place).unwrap();
            let region = day.cities[0].region.unwrap();
            day.build(BuildingKind::Shipyard, place, heading, region)
        })
        .unwrap();
        drop(game);
        let mut app = app_on(folder, map);
        let id = day(&app).buildings[0].id;
        let mut commands = app.world_mut().commands();
        commands.run_system_cached_with(building_dialog::open, id);
        for _ in 0..3 {
            app.update();
        }
        app
    }

    fn tile(app: &mut App, kind: ShipKind) -> Entity {
        let world = app.world_mut();
        let mut tiles = world.query::<(Entity, &ShipTile)>();
        let tile = tiles.iter(world).find(|it| it.1.0 == kind);
        tile.unwrap().0
    }

    fn is_locked(app: &mut App, kind: ShipKind) -> bool {
        let tile = tile(app, kind);
        app.world().get::<InteractionDisabled>(tile).is_some()
    }

    fn button_says(app: &mut App) -> Option<String> {
        let button = find::<OrderButton>(app);
        let is_there = app.world().get::<Node>(button).unwrap().display != Display::None;
        is_there.then(|| words_in(app, button).remove(0))
    }

    #[test]
    fn a_shipyard_builds_what_the_player_chooses() {
        let folder = Folder::new("orders");
        let mut app = yard_app(&folder);
        // A new one is too small for most of them.
        let possible = |app: &mut App| {
            let kinds = ShipKind::ALL.into_iter();
            kinds.filter(|it| !is_locked(app, *it)).collect::<Vec<_>>()
        };
        let small = [ShipKind::Frigate, ShipKind::SmallTransport];
        assert_eq!(possible(&mut app), small);
        let world = app.world_mut();
        let mut game = world.resource_mut::<Game>();
        let id = game.day().buildings[0].id;
        game.change(|day| day.upgrade(id)).unwrap();
        app.update();
        assert_eq!(possible(&mut app), ShipKind::ALL);
        assert_eq!(button_says(&mut app), None);

        for kind in [ShipKind::Frigate, ShipKind::LargeTransport] {
            let tile = tile(&mut app, kind);
            click(&mut app, tile);
            assert!(app.world().get::<Lit>(tile).is_some());
        }
        assert_eq!(button_says(&mut app).unwrap(), "Build a large transport");
        assert_eq!(day(&app).buildings[0].work, None);
        let button = find::<OrderButton>(&mut app);
        click(&mut app, button);
        let work = day(&app).buildings[0].work.unwrap();
        assert_eq!(work.time_left(day(&app).date), "10 days");
        assert_eq!(day(&app).countries[0].stock.coin, 94_000);
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        assert_eq!(button_says(&mut app), None);
        let part = find::<Orders>(&mut app);
        let expected = ["Building a large transport", "Ready in 10 days"];
        assert_eq!(words_in(&mut app, part), expected);

        for _ in 0..10 {
            app.world_mut().resource_mut::<Game>().end_day().unwrap();
        }
        app.update();
        assert_eq!(day(&app).ships.len(), 1);
        assert_eq!(possible(&mut app), ShipKind::ALL);

        // While testing, it is there at once, and the player can send it somewhere.
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            day.rules = Rules::Testing;
            Ok(())
        })
        .unwrap();
        app.update();
        let tile = tile(&mut app, ShipKind::Frigate);
        assert!(words_in(&mut app, tile).contains(&format!(
            "Rivers and coasts\n{FREE}\nRoom for 16 light and 8 medium cannons"
        )));
        click(&mut app, tile);
        click(&mut app, button);
        assert!(!is_open(&mut app));
        let ship = day(&app).ships[1].id;
        let selected = app.world().resource::<Selected>().0;
        assert!(selected == Some(Subject::Unit(Unit::Ship(ship))));
    }

    #[test]
    fn says_what_is_missing() {
        let folder = Folder::new("no-orders");
        let mut app = yard_app(&folder);
        let mut change = |change: &dyn Fn(&mut Day)| {
            let mut game = app.world_mut().resource_mut::<Game>();
            game.change(|day| {
                change(day);
                Ok(())
            })
            .unwrap();
            app.update();
            let part = find::<Orders>(&mut app);
            words_in(&mut app, part).join("|")
        };
        let words = change(&|day| day.buildings[0].size = BuildingSize::Medium);
        assert!(words.contains("Large warship|Needs a large shipyard"));
        let words = change(&|day| day.countries[0].stock.iron = 60);
        assert!(words.contains("Frigate|Too expensive: 2,000\u{a0}coins, 400"));
        assert!(
            words.contains("Small transport|5 days  \u{b7}  Rivers and coasts\n1,000\u{a0}coins")
        );
        let red = crate::colors::CountryColor::numbered(0);
        let words = change(&|day| day.found_country("Borduria", red).unwrap());
        assert_eq!(words, "Ships|This region belongs to Aldoria.");
    }

    #[test]
    fn all_pictures_have_the_same_shape() {
        let ships = ShipKind::ALL.map(picture).into_iter();
        for picture in ships.chain(TROOPS.map(|it| it.1)).map(tiles::read) {
            let shape = picture.width() as f32 / picture.height() as f32;
            assert!((shape - tiles::SHAPE).abs() < 0.01);
        }
    }
}
