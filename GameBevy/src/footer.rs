//! The bar along the bottom of the window. It has the frame rate on the left.

use bevy::prelude::*;
use world_view_bevy::{
    fps::{FpsBadgePlugin, spawn_badge},
    widgets::footer,
};

/// How high it is, in window pixels.
const HEIGHT: f32 = 36.0;

pub struct FooterPlugin;

impl Plugin for FooterPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FpsBadgePlugin)
            .add_systems(Startup, spawn_footer);
    }
}

fn spawn_footer(mut commands: Commands) {
    commands.spawn(footer(HEIGHT)).with_children(spawn_badge);
}
