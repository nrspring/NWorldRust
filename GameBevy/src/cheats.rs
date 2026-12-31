//! Cheats: a menu with what the player would otherwise need many days for. That is for trying
//! things out. The menu opens above a pill in the footer, and has a button for each cheat.

use bevy::{prelude::*, text::LineBreak, ui_widgets::Activate};
use world_view_bevy::widgets::{Look, MUTED, PAPER, button, chevron_up, popup, text};

use crate::{
    army_drop,
    cards::column,
    fleet_drop,
    founding::{Founding, Step},
    game::Game,
    menus::{Menu, ShowMenus, spawn_menu},
};

pub struct CheatsPlugin;

impl Plugin for CheatsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            lock_menu
                .before(ShowMenus)
                .run_if(resource_exists::<Founding>),
        );
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum Cheat {
    DropArmy,
    DropFleet,
}

impl Cheat {
    /// In the order in which they are in the menu.
    const ALL: [Self; 2] = [Self::DropArmy, Self::DropFleet];

    fn name(self) -> &'static str {
        match self {
            Self::DropArmy => "Drop an army",
            Self::DropFleet => "Drop a fleet",
        }
    }

    /// What the player gets.
    fn what(self) -> String {
        match self {
            Self::DropArmy => army_drop::contents(),
            Self::DropFleet => fleet_drop::contents(),
        }
    }

    /// What the player does next.
    fn step(self) -> Step {
        match self {
            Self::DropArmy => Step::DropArmy,
            Self::DropFleet => Step::DropFleet,
        }
    }
}

#[derive(Component)]
struct CheatMenu;

pub fn spawn_cheat_menu(footer: &mut ChildSpawnerCommands) {
    spawn_menu(
        footer,
        CheatMenu,
        popup(),
        |pill| {
            pill.spawn(text("Cheats", 13.0, PAPER));
            pill.spawn(chevron_up());
        },
        |popup| {
            for cheat in Cheat::ALL {
                // They have their own line breaks, so the menu gets as wide as they need.
                let whole = TextLayout::linebreak(LineBreak::NoWrap);
                popup
                    .spawn((cheat, button(Look::Row)))
                    .observe(use_cheat)
                    .with_child((
                        column(2.0),
                        children![
                            text(cheat.name(), 13.0, PAPER),
                            (text(cheat.what(), 12.0, MUTED), whole),
                        ],
                    ));
            }
        },
    );
}

fn use_cheat(
    activate: On<Activate>,
    cheats: Query<&Cheat>,
    mut menu: Single<&mut Menu, With<CheatMenu>>,
    mut founding: ResMut<Founding>,
) {
    if let Ok(cheat) = cheats.get(activate.event_target()) {
        menu.is_open = false;
        founding.step = Some(cheat.step());
    }
}

/// There are no cheats before the player has everything to begin with, or while a card asks them
/// for something. What they do on the map ends when they choose one.
fn lock_menu(
    game: Option<Res<Game>>,
    founding: Res<Founding>,
    mut menu: Single<&mut Menu, With<CheatMenu>>,
) {
    let is_ready = game.is_some_and(|it| it.day().missing().is_none());
    let is_locked = !is_ready || founding.step.is_some_and(|it| !it.is_on_map());
    if menu.is_locked != is_locked {
        menu.is_locked = is_locked;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data_folder::tests::Folder,
        dialogs::tests::{find, words_in},
        founding::tests::{app, press_on_map, step},
        game::tests::founded_game,
        menus::MenusPlugin,
    };

    fn cheat_app(folder: &Folder) -> App {
        let mut app = app(folder);
        app.add_plugins((MenusPlugin, CheatsPlugin));
        let mut commands = app.world_mut().commands();
        commands.spawn_empty().with_children(spawn_cheat_menu);
        app.update();
        app
    }

    fn menu(app: &mut App) -> Mut<'_, Menu> {
        let menu = find::<CheatMenu>(app);
        app.world_mut().get_mut::<Menu>(menu).unwrap()
    }

    #[test]
    fn a_cheat_closes_the_menu() {
        let folder = Folder::new("cheats");
        drop(founded_game(&folder));
        let mut app = cheat_app(&folder);
        for (cheat, step_of_it, words) in [
            (
                Cheat::DropArmy,
                Step::DropArmy,
                [
                    "Drop an army",
                    "1,000 troops, 500 militia\n300 light cavalry, 100 heavy cavalry\n\
                     200 light artillery, 200 artillery\n100 heavy artillery",
                ],
            ),
            (
                Cheat::DropFleet,
                Step::DropFleet,
                [
                    "Drop a fleet",
                    "Open sea: 2 large warships, 4 medium warships\n\
                     Coast: 2 large warships, 2 medium warships, 2 frigates",
                ],
            ),
        ] {
            // The player can also choose the next one instead of the first.
            assert!(!menu(&mut app).is_locked);
            menu(&mut app).is_open = true;
            app.update();
            let world = app.world_mut();
            let mut cheats = world.query::<(Entity, &Cheat)>();
            let (entity, _) = cheats.iter(world).find(|it| *it.1 == cheat).unwrap();
            assert_eq!(words_in(&mut app, entity), words);
            app.world_mut().trigger(Activate { entity });
            app.update();
            assert_eq!(step(&app), Some(step_of_it));
            assert!(!menu(&mut app).is_open);
        }
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(step(&app), None);

        app.world_mut().resource_mut::<Founding>().step = Some(Step::Person);
        app.update();
        assert!(menu(&mut app).is_locked);
    }

    #[test]
    fn a_new_game_begins_without_cheats() {
        let folder = Folder::new("no-cheats");
        let mut app = cheat_app(&folder);
        assert!(step(&app).is_some());
        assert!(menu(&mut app).is_locked);
    }
}
