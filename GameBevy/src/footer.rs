//! The bar along the bottom of the window. From the left, it has the frame rate, the menu for
//! overlays, the one for cheats, and the button for building.

use bevy::prelude::*;
use world_view_bevy::{
    fps::{FpsBadgePlugin, spawn_badge},
    widgets::footer,
};

use crate::{
    build_dialog::{BuildDialogPlugin, spawn_build_button},
    cheats::{CheatsPlugin, spawn_cheat_menu},
    overlays::{OverlaysPlugin, spawn_overlay_menu},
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
    commands.spawn(footer(HEIGHT)).with_children(|footer| {
        spawn_badge(footer);
        spawn_overlay_menu(footer);
        spawn_cheat_menu(footer);
        spawn_build_button(footer);
    });
}
