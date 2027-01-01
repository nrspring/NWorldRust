//! The part of a transport's or a fleet's dialog that says who and what is on board. This is where
//! the player lets units get on and land, and loads cannons. `cargo.rs` has the rules for that.

use bevy::{
    input_focus::InputFocus, math::Vec2, prelude::*, ui::InteractionDisabled, ui_widgets::Activate,
};
use world_view_bevy::{
    map::WorldMap,
    widgets::{Look, MUTED, PAPER, bold, button, text},
};

use crate::{
    arming::{Gun, is_in},
    arming_part::{Change, is_useful, spawn_row, watch},
    camps,
    cards::{Notice, column},
    cargo::REACH,
    day::Day,
    dialogs::{ShowParts, grouped, spawn_unit_row},
    game::Game,
    ground,
    units::{Info, Means, Unit},
};

pub struct CargoPartPlugin;

impl Plugin for CargoPartPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            show_part
                .in_set(ShowParts)
                .run_if(any_with_component::<Part>)
                .run_if(resource_exists::<Game>),
        );
    }
}

/// This part of the dialog, with the ship or the fleet that it is about.
#[derive(Component)]
struct Part(Unit);

/// The button that lets somebody get on.
#[derive(Component)]
struct Board(Unit);

/// The one that lets some of those on board land.
#[derive(Component)]
struct Land(Vec<Unit>);

/// Adds this part to a dialog. It is filled in the next frame, and again whenever something has
/// changed. There is nothing in it without any transports.
pub fn spawn_cargo(dialog: &mut ChildSpawnerCommands, unit: Unit) {
    let node = Node {
        flex_shrink: 0.0,
        ..column(7.0)
    };
    dialog.spawn((Part(unit), node));
}

/// Everybody of the player's country on the land around a ship.
fn close_by(day: &Day, ship: Unit) -> Vec<Info<'_>> {
    let ships = day.ships.iter().find(|it| is_in(it, ship));
    let Some(place) = ships.map(|it| Vec2::from(it.place)) else {
        return Vec::new();
    };
    let is_near = |it: &Info| it.place.is_some_and(|it| it.distance(place) <= REACH);
    let units = day.units().filter(|it| Some(it.country) == day.player);
    let units = units.filter(|it| !matches!(it.means, Means::Water(_)));
    units.filter(is_near).collect()
}

fn show_part(game: Res<Game>, part: Single<(Entity, Ref<Part>)>, mut commands: Commands) {
    let (entity, part) = part.into_inner();
    if !part.is_added() && !game.is_changed() {
        return;
    }
    let (day, unit) = (game.day(), part.0);
    let mut part = commands.entity(entity);
    part.despawn_children();
    let has_room = day.hold_in_words(unit).is_some();
    let Some(info) = day.unit(unit).filter(|_| has_room) else {
        return;
    };
    let is_ours = Some(info.country) == day.player;
    let passengers: Vec<_> = day.passengers(unit).collect();
    part.with_children(|part| {
        part.spawn(title()).with_children(|title| {
            title.spawn(bold("On board", 15.0, PAPER));
            if is_ours && passengers.len() > 1 {
                let all = passengers.iter().map(|it| it.unit).collect();
                title
                    .spawn((Land(all), button(Look::Quiet)))
                    .with_child(text("Land everybody", 13.0, PAPER))
                    .observe(land);
            }
        });
        if passengers.is_empty() {
            part.spawn(text("Nobody.", 13.0, MUTED));
        }
        for it in &passengers {
            spawn_unit_row(part, it.name, &about(day, it), |row| {
                if is_ours {
                    row.spawn((Land(vec![it.unit]), button(Look::Quiet)))
                        .with_child(text("Land", 14.0, PAPER))
                        .observe(land);
                }
            });
        }
        if !is_ours {
            return;
        }
        part.spawn(title())
            .with_child(bold("Close enough to get on", 15.0, PAPER));
        let others = close_by(day, unit);
        for it in &others {
            let trouble = day.check_boarding(it.unit, unit).err();
            let words = trouble.clone().unwrap_or_else(|| about(day, it));
            spawn_unit_row(part, it.name, &words, |row| {
                let mut button = row.spawn((Board(it.unit), button(Look::Quiet)));
                button
                    .with_child(text("Get on", 14.0, PAPER))
                    .observe(board);
                if trouble.is_some() {
                    button.insert(InteractionDisabled);
                }
            });
        }
        let words = match others.is_empty() {
            true => {
                "Nobody. Bring the ship to a shore, and troops, armies or people next to it. You \
                 can also drag them onto the ship."
            }
            false => "Whoever gets on or lands can't go any further on that day.",
        };
        part.spawn(text(words, 13.0, MUTED));
        spawn_freight(part, day, unit);
    });
}

fn title() -> Node {
    Node {
        flex_shrink: 0.0,
        margin: UiRect::top(px(18)),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::SpaceBetween,
        ..default()
    }
}

/// What somebody is, and how many places they take if that isn't clear.
fn about(day: &Day, info: &Info) -> String {
    match day.space_of(info.unit) {
        1 => info.what.clone(),
        space => format!("{}  \u{b7}  {} places", info.what, grouped(space.into())),
    }
}

/// The cannons that aren't used by anybody on board.
fn spawn_freight(part: &mut ChildSpawnerCommands, day: &Day, unit: Unit) {
    part.spawn(title())
        .with_child(bold("Cannons to carry", 15.0, PAPER));
    let port = day.check_port(unit);
    let cannons = day.freight_of(unit).0;
    let stock = day.country().map(|it| it.stock).unwrap_or_default();
    // Far from a shipyard, it only says what there is.
    for gun in Gun::ALL {
        if port.is_err() && cannons.of(gun) == 0 {
            continue;
        }
        let mut amount = format!("{} on board", grouped(cannons.of(gun).into()));
        if port.is_ok() {
            let left = grouped(stock.cannons_of(gun));
            amount += &format!(
                "  \u{b7}  {left} in stock  \u{b7}  {} places each",
                gun.space()
            );
        }
        let change_for = |step| {
            let change = Change {
                unit,
                is_freight: true,
                gun,
                step,
            };
            port.is_ok().then(|| (change, is_useful(&change, day)))
        };
        spawn_row(part, gun.name(), amount, change_for, watch);
    }
    let words = match port {
        Ok(()) => "Warships next to this transport can take them, even far from a shipyard.".into(),
        Err(why) => why,
    };
    part.spawn(text(words, 13.0, MUTED));
}

fn board(
    activate: On<Activate>,
    buttons: Query<&Board>,
    part: Single<&Part>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
    mut focus: ResMut<InputFocus>,
) {
    let Ok(Board(unit)) = buttons.get(activate.event_target()) else {
        return;
    };
    let result = game.change(|day| day.board(*unit, part.0));
    notice.0 = result.err().unwrap_or_default();
    // The button goes away.
    focus.clear();
}

/// Lets a unit go to the closest shore.
fn land_one(day: &mut Day, map: &WorldMap, unit: Unit) -> Result<(), String> {
    let info = day.unit(unit).ok_or("There is no such unit.")?;
    let ship = day.ships.iter().find(|it| Some(it.id) == info.ship);
    let ship = ship.ok_or("They aren't on a ship.")?;
    let place = camps::ashore(map, day, ship.place.into(), info.means);
    let place = place.ok_or_else(|| {
        let (name, ship) = (info.name, &ship.name);
        format!("There is no free shore close enough to {ship} for {name}.")
    })?;
    day.land(unit, place, ground::region_at(map, place))
}

fn land(
    activate: On<Activate>,
    buttons: Query<&Land>,
    map: Res<WorldMap>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
    mut focus: ResMut<InputFocus>,
) {
    let Ok(Land(units)) = buttons.get(activate.event_target()) else {
        return;
    };
    // If there isn't enough room for all of them, the others stay on board.
    let result = game.change(|day| {
        let results = units.iter().map(|it| land_one(day, &map, *it));
        let (landed, stuck): (Vec<_>, Vec<_>) = results.partition(Result::is_ok);
        let trouble = stuck.into_iter().find_map(Result::err);
        match trouble {
            Some(why) if landed.is_empty() => Err(why),
            trouble => Ok(trouble),
        }
    });
    notice.0 = result.unwrap_or_else(Some).unwrap_or_default();
    focus.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        arming_part::Step,
        cargo::tests::with_transport,
        coast::tests::map,
        data_folder::tests::Folder,
        dialogs::tests::{click, find, words_in},
        founding::tests::{app_on, day},
        game::tests::founded_game,
        subject::Subject,
        subject_dialog,
    };

    #[test]
    fn units_and_cannons_come_and_go_in_the_dialog() {
        let folder = Folder::new("cargo-dialog");
        let (harbor, ship, [gunners, person]) = with_transport();
        let mut game = founded_game(&folder);
        game.change(|day| {
            *day = harbor.clone();
            Ok(())
        })
        .unwrap();
        drop(game);
        let mut app = app_on(&folder, map);
        let subject = Subject::Unit(ship);
        subject_dialog::open(&mut app.world_mut().commands(), &harbor, subject);
        app.update();
        app.update();
        for unit in [gunners, person] {
            let world = app.world_mut();
            let mut all = world.query::<(Entity, &Board)>();
            let button = all.iter(world).find(|it| it.1.0 == unit).unwrap().0;
            assert!(world.get::<InteractionDisabled>(button).is_none());
            click(&mut app, button);
            app.update();
        }
        assert_eq!(day(&app).passengers(ship).count(), 2);
        let world = app.world_mut();
        let mut all = world.query::<(Entity, &Change)>();
        let is_meant = |it: &Change| (it.gun, it.step) == (Gun::Medium, Step::More);
        let button = all.iter(world).find(|it| is_meant(it.1)).unwrap().0;
        click(&mut app, button);
        app.update();
        assert_eq!(day(&app).freight_of(ship).0.medium, 10);
        let part = find::<Part>(&mut app);
        let words = words_in(&mut app, part);
        assert_eq!(words[..3], ["On board", "Land everybody", "Mara Voss"]);
        assert_eq!(day(&app).hold_in_words(ship).unwrap(), "401 of 2,000");
        let world = app.world_mut();
        let mut all = world.query::<(Entity, &Land)>();
        let button = all.iter(world).find(|it| it.1.0.len() == 2).unwrap().0;
        click(&mut app, button);
        app.update();
        assert_eq!(day(&app).passengers(ship).count(), 0);
        for unit in [gunners, person] {
            assert!(day(&app).unit(unit).unwrap().place.is_some());
        }
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
    }
}
