//! The bar along the bottom of the window. From the left, it has the frame rate and the menu for
//! overlays.

use bevy::prelude::*;
use world_view_bevy::{
    fps::{FpsBadgePlugin, spawn_badge},
    widgets::footer,
};

use crate::overlays::{OverlaysPlugin, spawn_overlay_menu};

/// How high it is, in window pixels.
pub const HEIGHT: f32 = 36.0;

pub struct FooterPlugin;

impl Plugin for FooterPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((FpsBadgePlugin, OverlaysPlugin))
            .add_systems(Startup, spawn_footer);
    }
}

fn spawn_footer(mut commands: Commands) {
    commands.spawn(footer(HEIGHT)).with_children(|footer| {
        spawn_badge(footer);
        spawn_overlay_menu(footer);
    });
}
