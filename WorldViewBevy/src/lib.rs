//! Shows the world, and lets the user move around in it. All programs that show a map have this
//! in common: the one that makes maps, the one to try things out on them, and the game.
//!
//! There are four parts. The first is the map itself, which knows nothing about how it is
//! drawn: `map.rs`, the modules that it needs, and `saved_map.rs`, which reads it from a file. The
//! second draws it, with `picture.rs`, `surface.rs` and the modules around them. The third is for
//! moving around: `camera.rs` and `controls.rs`. The fourth is for what a program puts on the
//! map: `models.rs`, `model_files.rs`, `figures.rs`, `sunlight.rs`, `room.rs`, `cities.rs` with the
//! modules whose names start with `city`, and `roads.rs` with those that start with `road`,
//! `crossing.rs` and `bridges.rs`. `drape.rs` lays streets and roads on the ground. `widgets.rs`
//! has the look that buttons and everything else over the map share.
//!
//! `enlargement.rs` makes another map of a single region, for programs that have more to show
//! there.
//!
//! `road_building.rs` and `bridge_building.rs` let the user build those with clicks. A program that
//! needs them adds their plugins.
//!
//! A program adds the `WorldViewPlugin` after Bevy's own plugins, and then calls `map::open` with
//! a map. To show models, cities or bridges on it, it also adds the `ModelFilesPlugin` before
//! them.

pub mod bridge_building;
mod bridges;
pub mod camera;
pub mod cities;
mod city_ground;
mod city_models;
mod city_plan;
mod city_site;
mod city_streets;
mod contours;
pub mod controls;
mod crossing;
pub mod deeds;
pub mod distance;
mod drape;
pub mod enlargement;
pub mod figures;
pub mod fps;
pub mod grid;
mod height_labels;
pub mod map;
pub mod mark;
pub mod markers;
pub mod minimap;
mod mipmaps;
pub mod model_files;
mod model_parts;
pub mod models;
pub mod noise;
pub mod numbers;
pub mod outcrops;
pub mod packed;
pub mod picture;
pub mod range_view;
pub mod region;
pub mod region_view;
pub mod road_building;
mod road_course;
mod road_ground;
mod road_land;
mod road_map;
pub mod roads;
pub mod room;
pub mod runs;
pub mod saved_map;
pub mod shallows;
mod shared;
pub mod shortcuts;
pub mod sight;
pub mod sky;
pub mod sunlight;
pub mod surface;
pub mod topography;
pub mod trees;
pub mod widgets;

use bevy::prelude::*;

/// Everything that it takes to show a map and to move around on it. The frame rate has a plugin
/// for itself, because not every program wants to show it.
pub struct WorldViewPlugin;

impl Plugin for WorldViewPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(sky::BACKDROP))
            .configure_sets(Update, (Step::Navigate, Step::Draw, Step::Show).chain())
            .add_plugins((
                map::MapPlugin,
                (camera::CameraPlugin, controls::ControlsPlugin),
                (picture::PicturePlugin, surface::SurfacePlugin),
                (sky::SkyPlugin, drape::DrapePlugin),
                (trees::TreesPlugin, outcrops::OutcropsPlugin),
                (
                    models::ModelsPlugin,
                    figures::FiguresPlugin,
                    cities::CitiesPlugin,
                    roads::RoadsPlugin,
                ),
                (room::RoomPlugin, sunlight::SunlightPlugin),
                (
                    markers::MarkersPlugin,
                    region_view::RegionViewPlugin,
                    range_view::RangeViewPlugin,
                    topography::TopographyPlugin,
                    height_labels::HeightLabelsPlugin,
                ),
                minimap::MinimapPlugin,
                widgets::WidgetsPlugin,
            ));
    }
}

/// What this does in every frame, in this order. Systems of the program go in between.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    /// The user moves around. After that, the `Viewpoint` stays the same for this frame.
    Navigate,
    /// The pictures of the map are brought up to date. Whatever changes the map comes before.
    Draw,
    /// All that is in view gets to where it belongs. Whatever changes how the map is shown, such
    /// as the `Mark`, comes before.
    Show,
}
