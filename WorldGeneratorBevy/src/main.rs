mod brush;
mod by_hand;
mod camera;
mod climate;
mod closing;
mod continents;
mod controls;
mod courses;
mod distance;
mod erosion;
mod files;
mod flow;
mod fps;
mod generation;
mod grid;
mod ground;
mod history;
mod lakes;
mod landforms;
mod landscape;
mod map;
mod menu;
mod minimap;
mod molding;
mod mountains;
mod noise;
mod numbers;
mod outline;
mod paint;
mod passes;
mod picture;
mod ranges;
mod river_tools;
mod rivers;
mod runs;
mod saved_map;
mod shallows;
mod shared;
mod shortcuts;
mod sight;
mod sky;
mod surface;
#[cfg(test)]
mod testing;
mod trees;
mod water;
mod waterways;
mod weather;
mod widgets;
mod woods;

use bevy::prelude::*;
use camera::CameraPlugin;
use closing::ClosingPlugin;
use controls::ControlsPlugin;
use files::FilesPlugin;
use fps::FpsPlugin;
use generation::GenerationPlugin;
use ground::GroundPlugin;
use history::HistoryPlugin;
use map::MapPlugin;
use menu::MenuPlugin;
use minimap::MinimapPlugin;
use paint::PaintPlugin;
use picture::PicturePlugin;
use river_tools::RiverToolsPlugin;
use sky::SkyPlugin;
use surface::SurfacePlugin;
use trees::TreesPlugin;
use water::WaterPlugin;
use widgets::WidgetsPlugin;

/// The name of the program, as it is in the title bar.
const TITLE: &str = "World Generator";

/// What surrounds the map, and fills the window until there is one.
const BACKDROP: Color = Color::srgb(0.03, 0.045, 0.07);

fn main() {
    App::new()
        .insert_resource(ClearColor(BACKDROP))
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
            MapPlugin,
            (PicturePlugin, SurfacePlugin, TreesPlugin, SkyPlugin),
            CameraPlugin,
            ControlsPlugin,
            MinimapPlugin,
            (GenerationPlugin, GroundPlugin),
            WaterPlugin,
            (PaintPlugin, RiverToolsPlugin),
            HistoryPlugin,
            FilesPlugin,
            ClosingPlugin,
            WidgetsPlugin,
            MenuPlugin,
            FpsPlugin,
        ))
        .run();
}
