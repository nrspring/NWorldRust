//! Opens maps that were made with the World Generator, to try things out on them.
//! `world_view_bevy` shows them, and lets the user move around.
//!
//! A map can also be opened right at the start, by giving its file as an argument.

mod files;
mod menu;

use bevy::prelude::*;
use files::FilesPlugin;
use menu::MenuPlugin;
use world_view_bevy::{WorldViewPlugin, fps::FpsPlugin};

/// The name of the program, as it is in the title bar.
const TITLE: &str = "World Playground";

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: TITLE.into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((WorldViewPlugin, FilesPlugin, MenuPlugin, FpsPlugin))
        .run();
}
