//! The part of a ship's or a fleet's dialog about its hull, with the button that repairs it.
//! `mending.rs` has the rules for that.

use bevy::{prelude::*, ui::InteractionDisabled, ui_widgets::Activate};
use world_view_bevy::widgets::{Look, MUTED, PAPER, bold, button, text};

use crate::{
    arming::is_in,
    cards::{Notice, column},
    day::Day,
    dialogs::{ShowParts, grouped},
    game::Game,
    news::counted,
    rules::FREE,
    units::Unit,
};

pub struct MendingPartPlugin;

impl Plugin for MendingPartPlugin {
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

/// The button in it.
#[derive(Component)]
struct Mend;

/// Adds this part to a dialog. It is filled in the next frame, and again whenever something has
/// changed. There is nothing in it for anybody else than ships.
pub fn spawn_mending(dialog: &mut ChildSpawnerCommands, unit: Unit) {
    let node = Node {
        flex_shrink: 0.0,
        ..column(3.0)
    };
    dialog.spawn((Part(unit), node));
}

/// How much is left of each hull, in words. In a fleet, that is only about those that are damaged.
fn hulls(day: &Day, unit: Unit) -> Vec<String> {
    let ships = day.ships.iter().filter(|it| is_in(it, unit));
    let is_fleet = matches!(unit, Unit::Army(_));
    let ships = ships.filter(|it| !is_fleet || it.damage > 0);
    let words = ships.map(|it| {
        let mut words = format!("{} of {} left", it.hull(), it.kind.hull());
        if is_fleet {
            words = format!("{}: {words}", it.name);
        }
        if it.is_mended {
            words += "  \u{b7}  Under repair";
        }
        words
    });
    words.collect()
}

fn show_part(game: Res<Game>, part: Single<(Entity, Ref<Part>)>, mut commands: Commands) {
    let (entity, part) = part.into_inner();
    if !part.is_added() && !game.is_changed() {
        return;
    }
    let (day, unit) = (game.day(), part.0);
    let mut part = commands.entity(entity);
    part.despawn_children();
    let hulls = hulls(day, unit);
    if hulls.is_empty() {
        return;
    }
    let is_ours = day.unit(unit).map(|it| it.country) == day.player;
    let needs_it = day.damaged(unit).any(|it| !it.is_mended);
    part.with_children(|part| {
        let above = Node {
            margin: UiRect::top(px(18)),
            ..default()
        };
        part.spawn((bold("Hull", 15.0, PAPER), above));
        for hull in hulls {
            part.spawn(text(hull, 14.0, PAPER));
        }
        if !is_ours || !needs_it {
            return;
        }
        let result = day.check_mending(unit);
        let words = match &result {
            Err(why) => why.clone(),
            Ok(()) => match day.mending_costs(unit) {
                (0, 0) => FREE.into(),
                (days, wood) => {
                    let days = counted(days as usize, "day");
                    format!("Takes {days} and {} wood near a shipyard.", grouped(wood))
                }
            },
        };
        part.spawn(text(words, 13.0, MUTED));
        let mut pill = part.spawn((Mend, button(Look::Quiet)));
        pill.entry::<Node>().and_modify(|mut node| {
            node.margin = UiRect::top(px(6));
            node.align_self = AlignSelf::Start;
        });
        pill.with_child(text("Repair", 14.0, PAPER)).observe(mend);
        if result.is_err() {
            pill.insert(InteractionDisabled);
        }
    });
}

fn mend(
    _: On<Activate>,
    part: Single<&Part>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
) {
    let unit = part.0;
    notice.0 = game.change(|day| day.mend(unit)).err().unwrap_or_default();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        arming::tests::harbor,
        coast::tests::map,
        data_folder::tests::Folder,
        dialogs::tests::{click, find, words_in},
        founding::tests::{app_on, day},
        game::tests::founded_game,
        subject::Subject,
        subject_dialog,
    };

    #[test]
    fn the_player_lets_a_ship_be_repaired() {
        let folder = Folder::new("mending-dialog");
        let (mut harbor, ship) = harbor();
        harbor.ships.last_mut().unwrap().damage = 45;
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
        let part = find::<Part>(&mut app);
        let words = words_in(&mut app, part);
        let expected = [
            "Hull",
            "45 of 90 left",
            "Takes 2 days and 200 wood near a shipyard.",
            "Repair",
        ];
        assert_eq!(words, expected);
        let button = find::<Mend>(&mut app);
        click(&mut app, button);
        app.update();
        assert!(day(&app).ships.last().unwrap().is_mended);
        let words = words_in(&mut app, part);
        assert_eq!(words, ["Hull", "45 of 90 left  \u{b7}  Under repair"]);
    }
}
