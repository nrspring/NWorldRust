//! The part of a ship's or a fleet's dialog about its cannons. This is where the player gives them
//! to it, and takes them off again. `arming.rs` has the rules for that.

use bevy::{prelude::*, ui::InteractionDisabled, ui_widgets::Activate};
use world_view_bevy::widgets::{MUTED, PAPER, WARNING, bold, pill_button, text};

use crate::{
    arming::Gun,
    cards::{Notice, column},
    dialogs::{ShowParts, grouped},
    game::Game,
    units::Unit,
};

/// How many cannons come or go with a click: one for each side of the ship.
const PAIR: u32 = 2;

pub struct ArmingPartPlugin;

impl Plugin for ArmingPartPlugin {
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

/// A button that changes how many cannons of a size there are.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
struct Change(Gun, Step);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    None,
    Less,
    More,
    Fill,
}

impl Step {
    const ALL: [Self; 4] = [Self::None, Self::Less, Self::More, Self::Fill];

    fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Less => "\u{2212}",
            Self::More => "+",
            Self::Fill => "Fill",
        }
    }

    /// How many there are after it.
    fn from(self, count: u32, most: u32) -> u32 {
        match self {
            Self::None => 0,
            Self::Less => count.saturating_sub(PAIR),
            Self::More => (count + PAIR).min(most),
            Self::Fill => most,
        }
    }
}

/// Adds this part to a dialog. It is filled in the next frame, and again whenever something has
/// changed. There is nothing in it for ships without any room for cannons.
pub fn spawn_arming(dialog: &mut ChildSpawnerCommands, unit: Unit) {
    let node = Node {
        flex_shrink: 0.0,
        ..column(7.0)
    };
    dialog.spawn((Part(unit), node));
}

fn show_part(game: Res<Game>, part: Single<(Entity, Ref<Part>)>, mut commands: Commands) {
    let (entity, part) = part.into_inner();
    if !part.is_added() && !game.is_changed() {
        return;
    }
    let (day, unit) = (game.day(), part.0);
    let mut part = commands.entity(entity);
    part.despawn_children();
    let (cannons, most) = day.cannons_of(unit);
    let Some(info) = day.unit(unit).filter(|_| !most.is_empty()) else {
        return;
    };
    let is_ours = Some(info.country) == day.player;
    let stock = day.country_by(info.country).map(|it| it.stock);
    let stock = stock.unwrap_or_default();
    let trouble = day.check_arming(unit).err();
    part.with_children(|part| {
        let above = Node {
            margin: UiRect::top(px(18)),
            ..default()
        };
        part.spawn((bold("Cannons", 15.0, PAPER), above));
        for gun in Gun::ALL.into_iter().filter(|it| most.of(*it) > 0) {
            let (count, most, left) = (cannons.of(gun), most.of(gun), stock.cannons_of(gun));
            let row = Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: px(12),
                min_height: px(32),
                ..default()
            };
            part.spawn(row).with_children(|row| {
                row.spawn(column(1.0)).with_children(|words| {
                    words.spawn(text(gun.name(), 14.0, PAPER));
                    let mut amount = format!("{count} of {most}");
                    if is_ours {
                        amount += &format!("  \u{b7}  {} in stock", grouped(left));
                    }
                    words.spawn(text(amount, 13.0, MUTED));
                });
                if !is_ours {
                    return;
                }
                let buttons = Node {
                    column_gap: px(6),
                    ..default()
                };
                row.spawn(buttons).with_children(|buttons| {
                    for step in Step::ALL {
                        let after = step.from(count, most);
                        let mut pill = buttons.spawn((Change(gun, step), pill_button()));
                        pill.with_child(text(step.name(), 13.0, PAPER))
                            .observe(change);
                        if trouble.is_some() || after == count || after > count && left == 0 {
                            pill.insert(InteractionDisabled);
                        }
                    }
                });
            });
        }
        match trouble {
            _ if !is_ours => {}
            Some(why) => _ = part.spawn(text(why, 13.0, WARNING)),
            None => {
                let words = "They come from what your country has, and go back there. An ironworks \
                             makes them.";
                part.spawn(text(words, 13.0, MUTED));
            }
        }
    });
}

fn change(
    activate: On<Activate>,
    changes: Query<&Change>,
    part: Single<&Part>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
) {
    let Ok(Change(gun, step)) = changes.get(activate.event_target()) else {
        return;
    };
    let (cannons, most) = game.day().cannons_of(part.0);
    let count = step.from(cannons.of(*gun), most.of(*gun));
    let result = game.change(|day| day.arm(part.0, *gun, count));
    notice.0 = result.err().unwrap_or_default();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        arming::{Cannons, tests::harbor},
        coast::tests::map,
        data_folder::tests::Folder,
        dialogs::tests::{click, find, words_in},
        founding::tests::{app_on, day},
        game::tests::founded_game,
        subject::Subject,
        subject_dialog,
    };

    #[test]
    fn the_player_puts_cannons_on_a_ship() {
        let folder = Folder::new("arming-dialog");
        let (harbor, ship) = harbor();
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
        let press = |app: &mut App, gun, step| {
            let world = app.world_mut();
            let mut all = world.query::<(Entity, &Change)>();
            let button = all.iter(world).find(|it| *it.1 == Change(gun, step));
            let button = button.unwrap().0;
            let is_locked = world.get::<InteractionDisabled>(button).is_some();
            if !is_locked {
                click(app, button);
                app.update();
            }
            !is_locked
        };
        assert!(!press(&mut app, Gun::Light, Step::None));
        assert!(press(&mut app, Gun::Light, Step::Fill));
        assert!(!press(&mut app, Gun::Light, Step::More));
        assert!(press(&mut app, Gun::Light, Step::Less));
        assert!(press(&mut app, Gun::Heavy, Step::More));
        assert_eq!(day(&app).cannons_of(ship).0, Cannons::new(18, 0, 2));
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        let part = find::<Part>(&mut app);
        let words = words_in(&mut app, part);
        assert_eq!(
            words[..3],
            ["Cannons", "Light cannons", "18 of 20  \u{b7}  182 in stock"]
        );

        // Far from a shipyard, it says so.
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            day.ships.last_mut().unwrap().place = Vec2::new(125.0, 70.0).into();
            Ok(())
        })
        .unwrap();
        app.update();
        assert!(!press(&mut app, Gun::Light, Step::More));
        let words = words_in(&mut app, part);
        let expected = "Aurora has to be near one of your shipyards for that.";
        assert_eq!(words.last().unwrap(), expected);
    }
}
