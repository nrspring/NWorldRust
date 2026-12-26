//! Opens maps that were made with the World Generator, to try things out on them.
//! `world_view_bevy` shows them, and lets the user move around.
//!
//! A map can also be opened right at the start, by giving its file as an argument.

mod bridge_building;
mod bridge_menu;
mod city_menu;
mod files;
mod founding;
mod menu;
mod model_menu;
mod placing;
mod road_building;
mod road_menu;
mod road_net;

use bevy::prelude::*;
use bridge_building::BridgeBuildingPlugin;
use bridge_menu::BridgeMenuPlugin;
use city_menu::CityMenuPlugin;
use files::FilesPlugin;
use founding::FoundingPlugin;
use menu::MenuPlugin;
use model_menu::ModelMenuPlugin;
use placing::PlacingPlugin;
use road_building::RoadBuildingPlugin;
use road_menu::RoadMenuPlugin;
use world_view_bevy::{WorldViewPlugin, fps::FpsPlugin, model_files::ModelFilesPlugin};

/// The name of the program, as it is in the title bar.
const TITLE: &str = "World Playground";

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
            (
                FilesPlugin,
                PlacingPlugin,
                FoundingPlugin,
                RoadBuildingPlugin,
                BridgeBuildingPlugin,
            ),
            MenuPlugin,
            (ModelMenuPlugin, CityMenuPlugin),
            (RoadMenuPlugin, BridgeMenuPlugin),
            FpsPlugin,
        ))
        .run();
}
