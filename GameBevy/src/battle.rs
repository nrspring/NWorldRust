//! Battles. Each has a map of its own, with nothing but the region where all sides have met, and
//! the shores around it if that is at sea (`battle_scene.rs`). While there is one, the rest of the
//! game waits: the saved game, the map of the world and everything that keeps track of them are put
//! aside, so nothing can change them. They come back when the player leaves.
//!
//! All sides take turns (`battle_turns.rs`). How far they have got is saved after every
//! order, so the player can leave and go on later. The battle is over when the player resolves it,
//! or leaves after one side has won. If somebody has fought, it gets a name then
//! (`battle_naming.rs`). `battle_replay.rs` plays
//! it again.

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
    battle_clash::BattleClashPlugin,
    battle_earthworks::BattleEarthworksPlugin,
    battle_first,
    battle_garrison::BattleGarrisonPlugin,
    battle_menu::BattleMenuPlugin,
    battle_naming,
    battle_replay::{self, BattleReplayPlugin, Film},
    battle_report::{Report, suggestions},
    battle_ruins::BattleRuinsPlugin,
    battle_saves::SavedBattle,
    battle_scene::{BattleScenePlugin, Scene, garrison, units_of},
    battle_ships::BattleShipsPlugin,
    battle_turns::{self, BattleTurnsPlugin, Turns, Warrior},
    cards::Notice,
    colors::CountryColor,
    day::Day,
    dialogs::{Dialog, DialogKeys},
    flag::small_flag,
    founding::Founding,
    game::Game,
    ground,
    ids::CountryId,
    meetings::{self, Meeting, MeetingsPlugin, meetings, spawn_swords},
    news::{counted, people, place_name},
    replay,
    units::Unit,
};

pub struct BattlePlugin;

impl Plugin for BattlePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((MeetingsPlugin, BattleScenePlugin, BattleTurnsPlugin))
            .add_plugins((BattleReplayPlugin, BattleMenuPlugin, BattleEarthworksPlugin))
            .add_plugins((BattleClashPlugin, BattleGarrisonPlugin, BattleRuinsPlugin))
            .add_plugins(BattleShipsPlugin)
            .init_resource::<Next>()
            // Nothing else looks at the map at that time.
            .add_systems(First, change)
            .add_systems(
                Last,
                save_orders
                    .run_if(resource_exists::<Battle>)
                    .run_if(resource_exists::<Turns>)
                    .run_if(not(resource_exists::<Film>)),
            )
            .add_systems(
                Update,
                (
                    use_key
                        .run_if(resource_exists::<Battle>)
                        .before(DialogKeys)
                        .before(Step::Navigate),
                    show_strengths
                        .run_if(resource_exists::<Turns>)
                        .in_set(Step::Show),
                ),
            );
    }
}

/// What the player wants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// A battle in this region, against everybody else who is there. If it has begun already, it
    /// goes on.
    Begin(RegionId),
    /// The battle that was in this region, played again. That is only possible in a replay.
    Watch(RegionId),
    /// To go back to the map of the world. The battle can go on later.
    Leave,
    /// To resolve the battle. Nobody has to fight for that.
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
#[derive(Component, Default)]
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

/// As long as a unit is selected, the Escape key is for that.
fn use_key(keys: Keys, turns: Option<Res<Turns>>, mut next: ResMut<Next>) {
    let is_busy = turns.is_some_and(|it| it.selected.is_some());
    if !is_busy && keys.just_pressed(KeyCode::Escape) {
        next.0 = Some(Change::Leave);
    }
}

fn change(world: &mut World) {
    match world.resource_mut::<Next>().0.take() {
        Some(Change::Begin(region)) => _ = begin(world, region, None),
        Some(Change::Watch(region)) => {
            let film = replay::film(world, region.raw());
            if film.and_then(|it| begin(world, region, Some(it))).is_none() {
                replay::say(world, "This battle can't be shown anymore");
            }
        }
        Some(Change::Leave) => leave(world, false),
        Some(Change::End) => leave(world, true),
        None => {}
    }
}

/// Begins a battle. Without a result, everything stays as it is: there is nobody to fight against
/// anymore, or the player is busy with something else. A `film` comes with the day that it is about.
fn begin(world: &mut World, region: RegionId, film: Option<(Film, Day)>) -> Option<()> {
    let is_busy = world.resource::<Founding>().step.is_some();
    let mut dialogs = world.query_filtered::<(), With<Dialog>>();
    if is_busy || dialogs.iter(world).next().is_some() {
        return None;
    }
    world.get_resource::<Viewpoint>()?;
    let map = world.get_resource::<WorldMap>()?;
    let day = match &film {
        Some((_, day)) => day,
        None => world.get_resource::<Game>()?.day(),
    };
    let mut all = meetings(day, map).into_iter();
    let meeting = all.find(|it| it.region == region)?;
    let scene = Scene::new(day, map, &meeting)?;
    let mut bar = Bar::new(day, map, &meeting);
    bar.has_turns &= film.is_none();
    if let Some(name) = film.as_ref().and_then(|it| it.0.name()) {
        bar.title = name.into();
    }
    let turns = Turns::new(day, &meeting, scene.enlargement.clone());
    let saved = day.battle_in(region.raw());
    let is_new = film.is_none() && saved.is_none_or(SavedBattle::is_untouched);
    let owner = day.owner_of(region.raw()).map(|it| it.id);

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
    if let Some(turns) = turns {
        battle_turns::spawn_bar(world, &turns, film.is_some());
        if is_new {
            let day = world.resource::<Battle>().game.day().clone();
            battle_first::spawn(&mut world.commands(), &day, &turns.countries(), owner);
        }
        world.insert_resource(turns);
    }
    if let Some((film, _)) = film {
        world.insert_resource(film);
        _ = world.run_system_cached(battle_replay::begin);
    }
    world.flush();
    Some(())
}

/// Writes down how far the battle has got, if that is different by now.
fn save(battle: &mut Battle, state: SavedBattle) -> Result<(), String> {
    if battle.game.day().battle_in(state.region) == Some(&state) {
        return Ok(());
    }
    battle.game.change(|day| {
        day.save_battle(state);
        Ok(())
    })
}

/// Does that after every order. If it isn't possible, it says why, and the next order is another
/// chance.
fn save_orders(
    mut battle: ResMut<Battle>,
    mut turns: ResMut<Turns>,
    warriors: Query<&Warrior>,
    mut failed: Local<Option<SavedBattle>>,
) {
    let state = turns.saved(warriors.iter());
    if failed.as_ref() == Some(&state) {
        return;
    }
    *failed = None;
    if let Err(why) = save(&mut battle, state.clone()) {
        turns.trouble = Some(why);
        *failed = Some(state);
    }
}

/// Goes back to the map of the world if the battle can be saved, or taken out of the saved game if
/// it is over.
fn leave(world: &mut World, is_over: bool) {
    let mut warriors = world.query::<&Warrior>();
    let state = world.get_resource::<Turns>();
    // Nothing that is played again is saved.
    let state = state.filter(|_| !world.contains_resource::<Film>());
    let is_over = is_over || state.is_some_and(|it| it.outcome(warriors.iter(world)).is_some());
    let state = state.map(|it| SavedBattle {
        name: it.verdict.as_ref().map(|it| it.name.clone()),
        winner: it.verdict.as_ref().and_then(|it| it.winner),
        ..it.saved(warriors.iter(world))
    });
    if let Some(mut turns) = world.get_resource_mut::<Turns>() {
        turns.verdict = None;
    }
    if let Some(state) = state
        && let Some(mut battle) = world.get_resource_mut::<Battle>()
    {
        let has_name = state.name.is_some();
        // An order may not have been saved yet, and those who have just split off have to be there
        // to count how many were killed.
        if is_over && !has_name {
            if let Err(why) = save(&mut battle, state.clone()) {
                return say(world, why);
            }
            // If somebody has fought, the player has to give it a name first.
            let report = Report::new(battle.game.day(), &state);
            if report.has_fights() {
                return ask_for_name(world, &report, &state);
            }
        }
        let result = match is_over {
            true => battle.game.change(|day| {
                let region = state.region;
                day.save_battle(state);
                day.end_battle(region);
                Ok(())
            }),
            false => save(&mut battle, state),
        };
        if let Err(why) = result {
            return say(world, why);
        }
    }
    end(world);
}

/// Says what is wrong, also on the card that asks for a name if that is there.
fn say(world: &mut World, why: String) {
    let mut notices = world.query_filtered::<&mut Text, With<Notice>>();
    for mut notice in notices.iter_mut(world) {
        notice.0.clone_from(&why);
    }
    world.resource_mut::<Turns>().trouble = Some(why);
}

/// Shows how the battle went, and asks what it should be called.
fn ask_for_name(world: &mut World, report: &Report, state: &SavedBattle) {
    let battle = world.resource::<Battle>();
    let day = battle.game.day().clone();
    let middle = ground::middles(&battle.map).get(&state.region).copied();
    let middle = middle.unwrap_or(state.units.first().map_or(Vec2::ZERO, |it| it.place.into()));
    let names = suggestions(&day, state.region, middle);
    battle_naming::spawn(&mut world.commands(), &day, report, names);
    world.flush();
}

/// Goes back to the map of the world. Everything that belongs to it appears again, because the
/// saved game is new to all systems that show it.
fn end(world: &mut World) -> Option<()> {
    let battle: Battle = world.remove_resource()?;
    battle_turns::end(world);
    world.remove_resource::<Film>();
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

/// The text that says how strong a side is.
#[derive(Component)]
struct StrengthOf(CountryId);

/// Keeps that up to date while people are killed.
fn show_strengths(warriors: Query<&Warrior>, mut texts: Query<(&StrengthOf, &mut Text)>) {
    for (StrengthOf(country), mut text) in &mut texts {
        // The fort counts everybody inside.
        let own = warriors.iter().filter(|it| it.country == *country);
        let own = own.filter(|it| !it.is_inside);
        let (ships, others): (Vec<_>, Vec<_>) = own
            .filter(|it| !it.is_out())
            .partition(|it| it.craft.is_some());
        let count = others.iter().map(|it| it.members.unwrap_or(1)).sum();
        text.set_if_neq(Text(strength(count, ships.len())));
    }
}

/// What the header says during a battle.
struct Bar {
    title: String,
    sides: Vec<Side>,
    /// Whether it can be resolved. A replay changes nothing.
    has_turns: bool,
}

struct Side {
    country: CountryId,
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
        let place = place_name(day, region, middle);
        let side = |side: &meetings::Side| {
            let country = day.country_by(side.country);
            let mut units = units_of(day, &side.units);
            units.extend(garrison(day, side));
            Side {
                country: side.country,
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
            has_turns: true,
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
                                let strength = text(it.strength, 13.0, MUTED);
                                side.spawn((StrengthOf(it.country), strength, line()));
                            }
                        });
                    }
                });
                bar.spawn(outer(JustifyContent::End)).with_children(|end| {
                    let end_it = self
                        .has_turns
                        .then_some(("Resolve the battle", Change::End));
                    let leave = ("Leave the battle", Change::Leave);
                    for (words, change) in end_it.into_iter().chain([leave]) {
                        end.spawn(pill_button())
                            .with_child((text(words, 13.0, PAPER), line()))
                            .observe(move |_: On<Activate>, mut next: ResMut<Next>| {
                                next.0 = Some(change);
                            });
                    }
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
        battle_first::WhoIsFirst,
        battle_scene::Combatant,
        data_folder::tests::Folder,
        dialogs::{Close, tests::words_in},
        founding::{
            Step as Doing,
            tests::{app, day, map, press_on_map},
        },
        game::tests::founded_game,
        meetings::tests::{met, met_with},
        news::{Event, News},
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
        // The owner of the region goes first.
        if count::<WhoIsFirst>(app) > 0 {
            app.world_mut().trigger(Close);
            app.update();
        }
    }

    fn count<T: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query::<&T>().iter(world).count()
    }

    #[test]
    fn a_battle_has_its_own_map() {
        let folder = Folder::new("battle");
        let (mut app, begin) = ready(&folder);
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
        // Apart from the battle, nothing is different.
        assert_eq!(day(&app).battles.len(), 1);
        assert_eq!(without_battles(&app), before);
        assert!(!app.world().resource::<WorldMap>().has_mist());
        assert_eq!(app.world().resource::<WorldMap>().size(), size);
        let now = app.world().resource::<Viewpoint>().shot().center;
        assert_eq!(now, center);
        assert_eq!(count::<Combatant>(&mut app), 0);
        assert_eq!(count::<ForBattle>(&mut app), 0);
        assert_eq!(count::<Somebody>(&mut app), figures);
        assert_eq!(count::<Model>(&mut app), models);
        assert_eq!(count::<City>(&mut app), 1);

        // It can go on right after that.
        go(&mut app, begin);
        assert_eq!(count::<Combatant>(&mut app), 4);
        go(&mut app, Change::End);
        assert!(day(&app).battles[0].is_resolved);
        assert_eq!(without_battles(&app), before);
    }

    /// The day as if nobody had ever fought.
    fn without_battles(app: &App) -> Day {
        let mut day = day(app).clone();
        day.battles.clear();
        let is_other =
            |it: &News| !matches!(it.event, Event::BattleBegan | Event::BattleEnded { .. });
        day.newsreel.retain(is_other);
        day
    }

    #[test]
    fn a_battle_is_saved_until_it_ends() {
        let folder = Folder::new("saved-battle");
        let (mut app, begin) = ready(&folder);
        let opened = |folder: &Folder| Game::open(&folder.0).unwrap().day().clone();
        let game = app.world().resource::<Game>();
        // Units of two countries are in the same region, but that alone isn't a battle.
        assert_eq!(game.unfinished(), None);

        // It is there from the beginning, even if the player just closes the game.
        go(&mut app, begin);
        assert_eq!(opened(&folder).battles.len(), 1);
        press_on_map(&mut app, KeyCode::Escape);
        // This game doesn't know the regions, or it would say where that is.
        let why = "The battle has to be resolved first.";
        let date = day(&app).date;
        let mut game = app.world_mut().resource_mut::<Game>();
        assert_eq!(game.end_day(), Err(why.into()));
        assert_eq!(game.day().date, date);

        go(&mut app, begin);
        go(&mut app, Change::End);
        assert!(app.world().contains_resource::<Game>());
        assert!(opened(&folder).battles[0].is_resolved);
        // There isn't another one on the same day.
        go(&mut app, begin);
        assert!(app.world().contains_resource::<Game>());
        let mut game = app.world_mut().resource_mut::<Game>();
        game.end_day().unwrap();
        assert_ne!(game.day().date, date);
        // They are still there, but nobody has to do anything about that.
        game.end_day().unwrap();
        go(&mut app, begin);
        assert!(!app.world().contains_resource::<Game>());
    }

    #[test]
    fn the_player_stays_in_a_battle_that_cannot_be_saved() {
        let folder = Folder::new("battle-full");
        let (mut app, begin) = ready(&folder);
        let saves = crate::data_folder::saves(&folder.0);
        let aside = folder.0.join("Aside");
        fs::rename(&saves, &aside).unwrap();
        fs::write(&saves, "").unwrap();
        go(&mut app, begin);
        press_on_map(&mut app, KeyCode::Escape);
        assert!(!app.world().contains_resource::<Game>());
        let trouble = app.world().resource::<Turns>().trouble.clone();
        assert!(trouble.unwrap().contains("couldn't be saved"));
        fs::remove_file(&saves).unwrap();
        fs::rename(&aside, &saves).unwrap();
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(day(&app).battles.len(), 1);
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
