//! Makes worlds: continents, mountains, rivers, a climate, resources and regions, all of which the
//! user can also paint or place by hand. `world_view_bevy` shows them.

mod brush;
mod by_hand;
mod climate;
mod closing;
mod continents;
mod courses;
mod deposit_tools;
mod deposits;
mod division;
mod erosion;
mod files;
mod flow;
mod generation;
mod ground;
mod history;
mod lakes;
mod landforms;
mod landscape;
mod menu;
mod molding;
mod mountains;
mod outline;
mod paint;
mod passes;
mod prospect;
mod ranges;
mod regions;
mod river_tools;
mod rivers;
mod saved_map;
mod shared;
#[cfg(test)]
mod testing;
mod water;
mod waterways;
mod weather;
mod woods;

use bevy::prelude::*;
use closing::ClosingPlugin;
use deposit_tools::DepositToolsPlugin;
use deposits::DepositsPlugin;
use files::FilesPlugin;
use generation::GenerationPlugin;
use ground::GroundPlugin;
use history::HistoryPlugin;
use menu::MenuPlugin;
use paint::PaintPlugin;
use regions::RegionsPlugin;
use river_tools::RiverToolsPlugin;
use water::WaterPlugin;
use world_view_bevy::{WorldViewPlugin, fps::FpsPlugin};

/// The name of the program, as it is in the title bar.
const TITLE: &str = "World Generator";

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: TITLE.into(),
                ..default()
            }),
            // `ClosingPlugin` does that, because it may have to ask first.
            close_when_requested: false,
            ..default()
        }))
        .add_plugins((
            WorldViewPlugin,
            (GenerationPlugin, GroundPlugin, DepositsPlugin),
            (WaterPlugin, RegionsPlugin),
            (PaintPlugin, RiverToolsPlugin, DepositToolsPlugin),
            HistoryPlugin,
            (FilesPlugin, ClosingPlugin),
            (MenuPlugin, FpsPlugin),
        ))
        .run();
}
