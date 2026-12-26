//! The game. It begins with the opening screen, where the player says where the data of the game
//! is. Then it opens the map that is there. `world_view_bevy` shows it, and lets the player move
//! around.

mod data_folder;
mod footer;
mod opening;
mod overlays;
mod settings;

use bevy::prelude::*;
use footer::FooterPlugin;
use opening::OpeningPlugin;
use world_view_bevy::{WorldViewPlugin, model_files::ModelFilesPlugin};

/// The name of the game, as it is in the title bar.
const TITLE: &str = "NWorld";

fn main() {
    App::new()
        .add_plugins(ModelFilesPlugin)
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: TITLE.into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            WorldViewPlugin,
            FooterPlugin,
            OpeningPlugin {
                settings: settings::file(),
            },
        ))
        .run();
}
