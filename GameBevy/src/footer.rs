//! The bar along the bottom of the window. From the left, it has the frame rate, the menu for
//! overlays, the one for cheats, and the buttons for building and for the replay. That has its
//! controls there too, in place of everything that changes the game. During a battle, there is only
//! the frame rate, and whose turn it is (`battle_turns.rs`).

use bevy::prelude::*;
use world_view_bevy::{
    fps::{FpsBadgePlugin, spawn_badge},
    widgets::footer,
};

use crate::{
    battle::NotInBattle,
    build_dialog::{BuildDialogPlugin, spawn_build_button},
    cheats::{CheatsPlugin, spawn_cheat_menu},
    overlays::{OverlaysPlugin, spawn_overlay_menu},
    replay::{NotInReplay, spawn_place, spawn_replay_button},
};

/// How high it is, in window pixels.
pub const HEIGHT: f32 = 36.0;

pub struct FooterPlugin;

impl Plugin for FooterPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            FpsBadgePlugin,
            OverlaysPlugin,
            CheatsPlugin,
            BuildDialogPlugin,
        ))
        .add_systems(Startup, spawn_footer);
    }
}

fn spawn_footer(mut commands: Commands) {
    let rest = Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        min_width: px(0),
        height: percent(100),
        align_items: AlignItems::Center,
        column_gap: px(8),
        ..default()
    };
    commands.spawn(footer(HEIGHT)).with_children(|footer| {
        spawn_badge(footer);
        let live = rest.clone();
        footer.spawn((NotInBattle, rest)).with_children(|rest| {
            spawn_overlay_menu(rest);
            rest.spawn((NotInReplay, live)).with_children(|live| {
                spawn_cheat_menu(live);
                spawn_replay_button(live);
                spawn_build_button(live);
            });
            spawn_place(rest);
        });
    });
}
