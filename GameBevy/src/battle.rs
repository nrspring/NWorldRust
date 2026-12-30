//! Battles. Each has a map of its own, with nothing but the region where all sides have met, and
//! the shores around it if that is at sea (`battle_scene.rs`). While there is one, the rest of the
//! game waits: the saved game, the map of the world and everything that keeps track of them are put
//! aside, so nothing can change them. They come back when the player leaves.
//!
//! Nothing is decided in a battle yet. All sides only stand there and look at each other.

use std::mem;

use bevy::{input_focus::InputFocus, prelude::*, text::LineBreak, ui_widgets::Activate};
use world_view_bevy::{
    Step,
    camera::Viewpoint,
    cities::City,
    controls::Keys,
    map::{self, WorldMap},
    models::Model,
    region::RegionId,
    region_view::RegionView,
    roads::{Bridge, Road, RoadPlans},
    widgets::{Header, MUTED, PAPER, bold, pill_button, text},
};

use crate::{
    battle_scene::{BattleScenePlugin, Scene, units_of},
    colors::CountryColor,
    day::Day,
    dialogs::Dialog,
    flag::small_flag,
    founding::Founding,
    game::Game,
    ground,
    meetings::{self, Meeting, MeetingsPlugin, meetings, spawn_swords},
    news::{counted, people, place_name},
    units::Unit,
};

pub struct BattlePlugin;

impl Plugin for BattlePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((MeetingsPlugin, BattleScenePlugin))
            .init_resource::<Next>()
            // Nothing else looks at the map at that time.
            .add_systems(First, change)
            .add_systems(
                Update,
                use_key
                    .run_if(resource_exists::<Battle>)
                    .before(Step::Navigate),
            );
    }
}

/// What the player wants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// A battle in this region, against everybody else who is there.
    Begin(RegionId),
    /// To go back to the map of the world.
    End,
}

/// What happens before the next frame, if anything.
#[derive(Resource, Default)]
pub struct Next(pub Option<Change>);

/// The map of the world goes away for a while, and the saved game with it. Whatever still shows
/// something about them has to stop that right now. The same goes for the beginning and the end of a
/// replay, although only the saved game is another one then.
#[derive(Event)]
pub struct PutAway;

/// Marks a part of the UI that isn't there during a battle. It has to be displayed as a flexbox
/// otherwise.
#[derive(Component)]
pub struct NotInBattle;

/// Marks what is only there during a battle, apart from what is on the map.
#[derive(Component)]
pub struct ForBattle;

/// Everything that waits until the battle is over.
#[derive(Resource)]
struct Battle {
    game: Game,
    map: WorldMap,
    viewpoint: Viewpoint,
    plans: RoadPlans,
    regions: RegionView,
}

fn use_key(keys: Keys, mut next: ResMut<Next>) {
    if keys.just_pressed(KeyCode::Escape) {
        next.0 = Some(Change::End);
    }
}

fn change(world: &mut World) {
    match world.resource_mut::<Next>().0.take() {
        Some(Change::Begin(region)) => _ = begin(world, region),
        Some(Change::End) => _ = end(world),
        None => {}
    }
}

/// Begins a battle. Without a result, everything stays as it is: there is nobody to fight against
/// anymore, or the player is busy with something else.
fn begin(world: &mut World, region: RegionId) -> Option<()> {
    let is_busy = world.resource::<Founding>().step.is_some();
    let mut dialogs = world.query_filtered::<(), With<Dialog>>();
    if is_busy || dialogs.iter(world).next().is_some() {
        return None;
    }
    world.get_resource::<Viewpoint>()?;
    let map = world.get_resource::<WorldMap>()?;
    let day = world.get_resource::<Game>()?.day();
    let mut all = meetings(day, map).into_iter();
    let meeting = all.find(|it| it.region == region)?;
    let scene = Scene::new(day, map, &meeting)?;
    let bar = Bar::new(day, map, &meeting);

    world.trigger(PutAway);
    world.resource_mut::<InputFocus>().clear();
    clear_map(world);
    let regions = RegionView {
        has_borders: false,
        shows_owners: false,
        has_key: false,
        ..default()
    };
    let battle = Battle {
        game: world.remove_resource()?,
        map: world.remove_resource()?,
        viewpoint: world.remove_resource()?,
        plans: world.resource_mut::<RoadPlans>().set_aside(),
        regions: mem::replace(&mut world.resource_mut::<RegionView>(), regions),
    };
    world.insert_resource(battle);
    scene.open(world);
    show_world_ui(world, false);
    bar.spawn(world);
    world.flush();
    Some(())
}

/// Goes back to the map of the world. Everything that belongs to it appears again, because the
/// saved game is new to all systems that show it.
fn end(world: &mut World) -> Option<()> {
    let battle: Battle = world.remove_resource()?;
    clear_map(world);
    let mut parts = world.query_filtered::<Entity, With<ForBattle>>();
    let parts = parts.iter(world).collect();
    despawn_all(world, parts);
    world.resource_mut::<InputFocus>().clear();
    world.insert_resource(battle.regions);
    map::open(world, battle.map);
    world.resource_mut::<RoadPlans>().go_back_to(battle.plans);
    world.insert_resource(battle.viewpoint);
    world.insert_resource(battle.game);
    show_world_ui(world, true);
    Some(())
}

/// Takes everything off the map that stands on it.
fn clear_map(world: &mut World) {
    type OnMap = Or<(With<Model>, With<City>, With<Road>, With<Bridge>)>;
    let mut there = world.query_filtered::<Entity, OnMap>();
    let there = there.iter(world).collect();
    despawn_all(world, there);
}

fn despawn_all(world: &mut World, entities: Vec<Entity>) {
    for entity in entities {
        // It can be gone already if it was a part of another one.
        if let Ok(entity) = world.get_entity_mut(entity) {
            entity.despawn();
        }
    }
}

fn show_world_ui(world: &mut World, is_shown: bool) {
    let mut parts = world.query_filtered::<(&mut Node, &mut Visibility), With<NotInBattle>>();
    for (mut node, mut visibility) in parts.iter_mut(world) {
        // The Tab key only skips what is invisible.
        (node.display, *visibility) = match is_shown {
            true => (Display::Flex, Visibility::Inherited),
            false => (Display::None, Visibility::Hidden),
        };
    }
}

/// If there are more sides than this, there is no room in the header for how strong each is.
const MOST_STRENGTHS: usize = 4;

/// What the header says during a battle.
struct Bar {
    title: String,
    sides: Vec<Side>,
}

struct Side {
    name: String,
    color: CountryColor,
    /// How many there are, for example "2,600 people" or "3 ships".
    strength: String,
}

impl Bar {
    fn new(day: &Day, map: &WorldMap, meeting: &Meeting) -> Self {
        let region = meeting.region.raw();
        let middle = ground::middles(map).get(&region).copied();
        let middle = middle.unwrap_or(meeting.middle());
        let place = place_name(&day.cities, region, middle);
        let side = |side: &meetings::Side| {
            let country = day.country_by(side.country);
            let units = units_of(day, &side.units);
            Side {
                name: country.map_or(String::new(), |it| it.name.clone()),
                color: country.map_or(CountryColor::numbered(9), |it| it.color),
                strength: strength(
                    units.iter().map(|it| it.people).sum(),
                    units
                        .iter()
                        .filter(|it| matches!(it.unit, Unit::Ship(_)))
                        .count(),
                ),
            }
        };
        Self {
            title: place.map_or("Battle".into(), |it| format!("Battle {it}")),
            sides: meeting.sides.iter().map(side).collect(),
        }
    }

    fn spawn(self, world: &mut World) {
        let mut header = world.query_filtered::<Entity, With<Header>>();
        // In tests, there may be none.
        let Some(header) = header.iter(world).next() else {
            return;
        };
        let bar = Node {
            position_type: PositionType::Absolute,
            left: px(0),
            right: px(0),
            height: percent(100),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            padding: UiRect::horizontal(px(6)),
            ..default()
        };
        let row = |gap: f32| Node {
            align_items: AlignItems::Center,
            column_gap: px(gap),
            ..default()
        };
        // The outer ones share what is left, so that this is in the middle of the bar.
        let outer = |justify_content| Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            min_width: px(0),
            align_items: AlignItems::Center,
            justify_content,
            column_gap: px(8),
            overflow: Overflow::clip_x(),
            ..default()
        };
        let line = || TextLayout::linebreak(LineBreak::NoWrap);
        world.commands().entity(header).with_children(|header| {
            header.spawn((ForBattle, bar)).with_children(|bar| {
                let title = Node {
                    padding: UiRect::left(px(8)),
                    ..outer(JustifyContent::Start)
                };
                bar.spawn(title)
                    .with_child((text(self.title, 13.0, MUTED), line()));
                bar.spawn(row(14.0)).with_children(|middle| {
                    let count = self.sides.len();
                    for (number, it) in self.sides.into_iter().enumerate() {
                        if number > 0 {
                            spawn_swords(middle, 17.0);
                        }
                        // If there are two, the flags are at both ends.
                        let direction = match (count, number) {
                            (2, 1) => FlexDirection::RowReverse,
                            _ => FlexDirection::Row,
                        };
                        let row = Node {
                            flex_direction: direction,
                            ..row(8.0)
                        };
                        middle.spawn(row).with_children(|side| {
                            side.spawn(small_flag(it.color, 13.0));
                            side.spawn((bold(it.name, 13.0, PAPER), line()));
                            if count <= MOST_STRENGTHS {
                                side.spawn((text(it.strength, 13.0, MUTED), line()));
                            }
                        });
                    }
                });
                bar.spawn(outer(JustifyContent::End)).with_children(|end| {
                    end.spawn(pill_button())
                        .with_child((text("Leave the battle", 13.0, PAPER), line()))
                        .observe(|_: On<Activate>, mut next: ResMut<Next>| {
                            next.0 = Some(Change::End);
                        });
                });
            });
        });
    }
}

fn strength(count: u32, ships: usize) -> String {
    match (count, ships) {
        (_, 0) => people(count),
        (0, _) => counted(ships, "ship"),
        _ => format!("{} and {}", people(count), counted(ships, "ship")),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use world_view_bevy::models::TeamColor;

    use super::*;
    use crate::{
        battle_scene::Combatant,
        data_folder::tests::Folder,
        dialogs::tests::words_in,
        founding::{
            Step as Doing,
            tests::{app, day, map, press_on_map},
        },
        game::tests::founded_game,
        meetings::tests::{met, met_with},
        people::Somebody,
        radial::Selected,
        subject::Subject,
    };

    /// The game on a day on which there could be a battle, with what begins that.
    fn ready(folder: &Folder) -> (App, Change) {
        ready_on(folder, met().0)
    }

    fn ready_on(folder: &Folder, day: Day) -> (App, Change) {
        let mut game = founded_game(folder);
        game.change(|it| {
            *it = day;
            Ok(())
        })
        .unwrap();
        let app = app(folder);
        let map = app.world().resource::<WorldMap>();
        let region = meetings(app.world().resource::<Game>().day(), map)[0].region;
        (app, Change::Begin(region))
    }

    fn go(app: &mut App, change: Change) {
        app.world_mut().resource_mut::<Next>().0 = Some(change);
        app.update();
        app.update();
    }

    fn count<T: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query::<&T>().iter(world).count()
    }

    #[test]
    fn a_battle_has_its_own_map() {
        let folder = Folder::new("battle");
        let (mut app, begin) = ready(&folder);
        let mut files = fs::read_dir(folder.0.join("Saves/Days")).unwrap();
        let file = files.next().unwrap().unwrap().path();
        let saved = fs::read(&file).unwrap();
        let before = day(&app).clone();
        let (figures, models) = (count::<Somebody>(&mut app), count::<Model>(&mut app));
        let size = app.world().resource::<WorldMap>().size();
        let leader = Subject::Unit(Unit::Person(before.people[0].id));
        app.world_mut().resource_mut::<Selected>().0 = Some(leader);
        app.update();
        let middle = Vec2::new(40.0, 50.0);
        app.world_mut().resource_mut::<Viewpoint>().look_at(middle);
        let center = app.world().resource::<Viewpoint>().shot().center;

        go(&mut app, begin);
        assert!(!app.world().contains_resource::<Game>());
        assert!(app.world().resource::<WorldMap>().has_mist());
        assert_ne!(app.world().resource::<WorldMap>().size(), size);
        assert_eq!(app.world().resource::<Selected>().0, None);
        // Two units from the army, the leader, and those from the other country.
        assert_eq!(count::<Combatant>(&mut app), 4);
        assert_eq!(count::<Somebody>(&mut app), 0);
        let world = app.world_mut();
        let mut colors = world.query_filtered::<&TeamColor, With<Combatant>>();
        let red = Color::from(CountryColor::numbered(0));
        let enemies = colors.iter(world).filter(|it| it.0 == red).count();
        assert_eq!(enemies, 1);
        assert_eq!(count::<City>(&mut app), 1);
        assert!(count::<ForBattle>(&mut app) > 0);

        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(day(&app), &before);
        assert_eq!(fs::read(&file).unwrap(), saved);
        assert!(!app.world().resource::<WorldMap>().has_mist());
        assert_eq!(app.world().resource::<WorldMap>().size(), size);
        let now = app.world().resource::<Viewpoint>().shot().center;
        assert_eq!(now, center);
        assert_eq!(count::<Combatant>(&mut app), 0);
        assert_eq!(count::<ForBattle>(&mut app), 0);
        assert_eq!(count::<Somebody>(&mut app), figures);
        assert_eq!(count::<Model>(&mut app), models);
        assert_eq!(count::<City>(&mut app), 1);

        // Another one can begin right after that.
        go(&mut app, begin);
        assert_eq!(count::<Combatant>(&mut app), 4);
        go(&mut app, Change::End);
        assert_eq!(day(&app), &before);
    }

    #[test]
    fn a_battle_can_have_more_than_two_sides() {
        let folder = Folder::new("battle-of-four");
        let (mut app, begin) = ready_on(&folder, met_with(3).0);
        app.world_mut().spawn((Header, Node::default()));
        go(&mut app, begin);
        assert!(!app.world().contains_resource::<Game>());
        assert_eq!(count::<Combatant>(&mut app), 6);
        let world = app.world_mut();
        let mut bars = world.query_filtered::<Entity, With<Header>>();
        let bar = bars.single(world).unwrap();
        let words = words_in(&mut app, bar);
        for name in ["Aldoria", "Borduria", "Country 1", "Country 2"] {
            assert!(words.iter().any(|it| it == name), "{words:?}");
        }
        press_on_map(&mut app, KeyCode::Escape);
        assert!(app.world().contains_resource::<Game>());
    }

    #[test]
    fn a_battle_only_begins_when_it_can() {
        let folder = Folder::new("no-battle");
        let (mut app, begin) = ready(&folder);
        // There is nothing to go back from.
        go(&mut app, Change::End);
        assert!(app.world().contains_resource::<Game>());

        app.world_mut().resource_mut::<Founding>().step = Some(Doing::Roadblock);
        go(&mut app, begin);
        assert!(app.world().contains_resource::<Game>());
        app.world_mut().resource_mut::<Founding>().step = None;
        let dialog = app.world_mut().spawn(Dialog).id();
        go(&mut app, begin);
        assert!(app.world().contains_resource::<Game>());
        app.world_mut().entity_mut(dialog).despawn();

        // The others are gone by now.
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            day.troops.pop();
            Ok(())
        })
        .unwrap();
        go(&mut app, begin);
        assert!(app.world().contains_resource::<Game>());
    }

    #[test]
    fn says_how_strong_both_sides_are() {
        let (day, _) = met();
        let map = map();
        let bar = Bar::new(&day, &map, &meetings(&day, &map)[0]);
        assert_eq!(bar.title, "Battle near Port Aldor");
        let [own, other] = &bar.sides[..] else {
            panic!("There are two sides.");
        };
        assert_eq!((&*own.name, &*own.strength), ("Aldoria", "1,101 people"));
        assert_eq!((&*other.name, &*other.strength), ("Borduria", "500 people"));
        assert_eq!(strength(0, 1), "1 ship");
        assert_eq!(strength(20, 3), "20 people and 3 ships");
    }
}
