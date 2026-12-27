//! The part of an army's dialog that says who is in it, and who else is close enough. This is where
//! the player changes that. `armies.rs` has the rules for it, and `mustering.rs` is for how an army
//! begins.

use bevy::{input_focus::InputFocus, prelude::*, ui_widgets::Activate};
use world_view_bevy::{
    map::WorldMap,
    widgets::{Look, MUTED, PAPER, bold, button, text},
};

use crate::{
    camps,
    cards::{Notice, column},
    day::Day,
    dialogs::{ShowParts, spawn_unit_row},
    game::Game,
    ground,
    ids::ArmyId,
    units::{Info, Unit},
};

pub struct RanksPlugin;

impl Plugin for RanksPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            show_ranks
                .in_set(ShowParts)
                .run_if(any_with_component::<List>)
                .run_if(resource_exists::<Game>)
                .run_if(resource_exists::<WorldMap>),
        );
    }
}

/// The list of those who are in an army, or of those who could be.
#[derive(Component)]
enum List {
    Inside(ArmyId),
    Outside(ArmyId),
}

/// The button that takes somebody out of the army.
#[derive(Component)]
struct TakeOut(Unit);

/// The one that adds somebody to it.
#[derive(Component)]
struct Add(Unit, ArmyId);

/// The one that takes out everybody.
#[derive(Component)]
struct BreakUp(ArmyId);

/// Adds this part to a dialog. The lists are filled in the next frame, and again whenever something
/// has changed.
pub fn spawn_ranks(dialog: &mut ChildSpawnerCommands, army: ArmyId) {
    let part = Node {
        flex_shrink: 0.0,
        margin: UiRect::top(px(20)),
        ..column(10.0)
    };
    let both = Node {
        column_gap: px(20),
        ..default()
    };
    let side = Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        min_width: px(0),
        ..column(8.0)
    };
    // Both are as high as the one with a button in it, so that the lists begin next to each other.
    let title = Node {
        min_height: px(36),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::SpaceBetween,
        ..default()
    };
    dialog.spawn(part).with_children(|part| {
        part.spawn(both).with_children(|both| {
            both.spawn(side.clone()).with_children(|side| {
                side.spawn(title.clone()).with_children(|title| {
                    title.spawn(bold("In this army", 15.0, PAPER));
                    title
                        .spawn((BreakUp(army), button(Look::Quiet)))
                        .with_child(text("Break it up", 13.0, PAPER))
                        .observe(break_up);
                });
                spawn_list(side, List::Inside(army));
            });
            both.spawn(side).with_children(|side| {
                side.spawn(title)
                    .with_child(bold("In the same region", 15.0, PAPER));
                spawn_list(side, List::Outside(army));
            });
        });
        let words = "Nobody loses any moves by coming or going. You can also drag troops and \
                     people onto an army on the map.";
        part.spawn(text(words, 13.0, MUTED));
    });
}

fn spawn_list(side: &mut ChildSpawnerCommands, list: List) {
    side.spawn((list, column(7.0)));
}

/// Everybody who could go into an army, or why the player can't add anybody.
fn others<'a>(day: &'a Day, map: &WorldMap, army: ArmyId) -> Result<Vec<Info<'a>>, String> {
    let info = day.unit(Unit::Army(army)).ok_or("There is no such army.")?;
    day.check_leads(&info)?;
    let region = |place: Option<Vec2>| ground::region_at(map, place?);
    let there = region(info.place);
    let can_join = |it: &Info| {
        let regions = [region(it.place), there];
        day.check_joining(it.unit, army, regions).is_ok()
    };
    let others: Vec<_> = day.units().filter(can_join).collect();
    match others.is_empty() {
        true => Err("Nobody else is there at the moment.".into()),
        false => Ok(others),
    }
}

fn show_ranks(
    game: Res<Game>,
    map: Res<WorldMap>,
    lists: Query<(Entity, Ref<List>)>,
    mut commands: Commands,
) {
    let day = game.day();
    for (entity, list) in &lists {
        if !list.is_added() && !game.is_changed() {
            continue;
        }
        let mut entity = commands.entity(entity);
        entity.despawn_children();
        match *list {
            List::Inside(army) => entity.with_children(|list| {
                for unit in day.ranks(army) {
                    let is_ours = day.check_leads(&unit).is_ok();
                    spawn_unit_row(list, unit.name, &unit.what, |row| {
                        if is_ours {
                            row.spawn((TakeOut(unit.unit), button(Look::Quiet)))
                                .with_child(text("Take out", 14.0, PAPER))
                                .observe(take_out);
                        }
                    });
                }
            }),
            List::Outside(army) => entity.with_children(|list| match others(day, &map, army) {
                Ok(others) => {
                    for unit in others {
                        spawn_unit_row(list, unit.name, &unit.what, |row| {
                            row.spawn((Add(unit.unit, army), button(Look::Quiet)))
                                .with_child(text("Add", 14.0, PAPER))
                                .observe(add);
                        });
                    }
                }
                Err(why) => _ = list.spawn(text(why, 13.0, MUTED)),
            }),
        };
    }
}

/// Where the next one stands who leaves an army.
fn place_beside(map: &WorldMap, day: &Day, army: ArmyId) -> Option<Vec2> {
    camps::beside_army(map, day, day.army(army)?.place.into())
}

fn take_out(
    activate: On<Activate>,
    buttons: Query<&TakeOut>,
    map: Res<WorldMap>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
    mut focus: ResMut<InputFocus>,
) {
    let Ok(TakeOut(unit)) = buttons.get(activate.event_target()) else {
        return;
    };
    let result = game.change(|day| {
        let army = day.unit(*unit).and_then(|it| it.army);
        let place = army.and_then(|it| place_beside(&map, day, it));
        // The last one stays where the army was.
        let is_last = army.is_some_and(|it| day.ranks(it).count() == 1);
        day.leave_army(*unit, place.filter(|_| !is_last))
    });
    notice.0 = result.err().unwrap_or_default();
    // The button goes away.
    focus.clear();
}

fn add(
    activate: On<Activate>,
    buttons: Query<&Add>,
    map: Res<WorldMap>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
    mut focus: ResMut<InputFocus>,
) {
    let Ok(Add(unit, army)) = buttons.get(activate.event_target()) else {
        return;
    };
    let result = game.change(|day| join(day, &map, *unit, *army));
    notice.0 = result.err().unwrap_or_default();
    focus.clear();
}

/// The regions where a unit and an army are.
pub fn regions(day: &Day, map: &WorldMap, unit: Unit, army: ArmyId) -> [Option<u16>; 2] {
    [unit, Unit::Army(army)].map(|it| ground::region_at(map, day.unit(it)?.place?))
}

/// Lets a unit go into an army, if it is close enough.
pub fn join(day: &mut Day, map: &WorldMap, unit: Unit, army: ArmyId) -> Result<(), String> {
    let regions = regions(day, map, unit, army);
    day.join_army(unit, army, regions)
}

fn break_up(
    activate: On<Activate>,
    buttons: Query<&BreakUp>,
    map: Res<WorldMap>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
) {
    let Ok(BreakUp(army)) = buttons.get(activate.event_target()) else {
        return;
    };
    // The dialog closes on its own when there is no such army anymore.
    let result = game.change(|day| day.break_up(*army, |day| place_beside(&map, day, *army)));
    notice.0 = result.err().unwrap_or_default();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        armies::tests::add_troop,
        buildings::tests::building_app,
        data_folder::tests::Folder,
        dialogs::tests::{click, is_open, words_in},
        founding::tests::day,
        subject::Subject,
        subject_dialog,
        troops::TroopKind,
    };

    /// Where the army is in these tests.
    const CAMP: Vec2 = Vec2::new(25.0, 85.0);

    /// Opens the dialog of an army with a militia in it. Archers are in the same region.
    fn ranks_app(folder: &Folder) -> App {
        let mut app = building_app(folder);
        let mut game = app.world_mut().resource_mut::<Game>();
        let army = game.change(|day| {
            day.choose_country(day.countries[0].id)?;
            day.cities[0].population = 5_000;
            let militia = day.raise_militia(day.cities[0].id, 250, CAMP)?;
            add_troop(day, "Archers", TroopKind::Archers, 40);
            day.troops[1].place = Vec2::new(40.0, 80.0).into();
            day.form_army(Unit::Troop(militia), "Guard", day.cities[0].region)
        });
        let subject = Subject::Unit(Unit::Army(army.unwrap()));
        let opened = day(&app).clone();
        subject_dialog::open(&mut app.world_mut().commands(), &opened, subject);
        app.update();
        app.update();
        app
    }

    /// What the two lists say.
    fn lists(app: &mut App) -> [Vec<String>; 2] {
        let world = app.world_mut();
        let mut lists = world.query::<(Entity, &List)>();
        let find = |is_inside: bool| {
            let mut lists = lists.iter(world);
            let is_it = |it: &List| matches!(it, List::Inside(_)) == is_inside;
            lists.find(|it| is_it(it.1)).unwrap().0
        };
        let found = [true, false].map(find);
        found.map(|it| words_in(app, it))
    }

    fn click_first<T: Component>(app: &mut App) {
        let world = app.world_mut();
        let mut buttons = world.query_filtered::<Entity, With<T>>();
        let button = buttons.iter(world).next().unwrap();
        click(app, button);
    }

    #[test]
    fn the_player_adds_units_and_takes_them_out() {
        let folder = Folder::new("ranks");
        let mut app = ranks_app(&folder);
        let militia = day(&app).troops[0].name.clone();
        let first = [&*militia, "250 militia", "Take out"];
        let leader = ["Mara Voss", "Queen", "Add"];
        let [inside, outside] = lists(&mut app);
        assert_eq!(inside, first);
        let archers = ["Archers", "40 archers", "Add"];
        assert_eq!(outside, [leader, archers].concat());

        click_first::<Add>(&mut app);
        let [inside, outside] = lists(&mut app);
        assert_eq!(inside, [["Mara Voss", "Queen", "Take out"], first].concat());
        assert_eq!(outside, archers);
        click_first::<Add>(&mut app);
        assert_eq!(lists(&mut app)[1], ["Nobody else is there at the moment."]);
        let army = day(&app).armies[0].clone();
        let everybody = Unit::Army(army.id);
        assert_eq!(day(&app).unit(everybody).unwrap().people, 291);
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));

        // Whoever leaves stands next to it.
        click_first::<TakeOut>(&mut app);
        let place = |app: &App, index: usize| Vec2::from(day(app).troops[index].place);
        let left = Vec2::from(day(&app).people[0].place.unwrap());
        assert!((1.3..4.0).contains(&left.distance(CAMP)), "{left}");
        assert_eq!(place(&app, 1), CAMP);
        assert!(is_open(&mut app));

        click_first::<BreakUp>(&mut app);
        assert!(!is_open(&mut app));
        assert!(day(&app).armies.is_empty());
        let places = [left, place(&app, 0), place(&app, 1)];
        for (index, place) in places.iter().enumerate() {
            assert!(places[..index].iter().all(|it| it.distance(*place) >= 1.29));
        }
        assert_eq!(places[2], CAMP);
    }

    #[test]
    fn only_their_own_country_can_change_an_army() {
        let folder = Folder::new("ranks-of-others");
        let mut app = ranks_app(&folder);
        // Somebody in another region isn't close enough.
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            let archers = Unit::Troop(day.troops[1].id);
            day.move_unit(archers, Vec2::new(70.0, 80.0), 0.0, None, 1.0)
        })
        .unwrap();
        app.update();
        app.update();
        assert!(!lists(&mut app)[1].contains(&"Archers".into()));

        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| day.choose_country(day.countries[1].id))
            .unwrap();
        app.update();
        app.update();
        let [inside, outside] = lists(&mut app);
        assert_eq!(inside.last().unwrap(), "250 militia");
        assert_eq!(outside, ["Only Aldoria can send Guard somewhere."]);
        click_first::<BreakUp>(&mut app);
        assert!(is_open(&mut app));
        assert_eq!(day(&app).armies.len(), 1);
    }

    #[test]
    fn the_last_one_stays_where_the_army_was() {
        let folder = Folder::new("last-of-army");
        let mut app = ranks_app(&folder);
        click_first::<TakeOut>(&mut app);
        assert!(!is_open(&mut app));
        assert_eq!(day(&app).troops[0].place, CAMP.into());
    }
}
