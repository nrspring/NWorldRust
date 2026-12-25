//! Shows the world, and lets the user move around in it. All programs that show a map have this
//! in common: the one that makes maps, the one to try things out on them, and later the game.
//!
//! There are three parts. The first is the map itself, which knows nothing about how it is
//! drawn: `map.rs`, the modules that it needs, and `saved_map.rs`, which reads it from a file. The
//! second draws it, with `picture.rs`, `surface.rs` and the modules around them. The third is for
//! moving around: `camera.rs` and `controls.rs`. `widgets.rs` has the look that buttons and
//! everything else over the map share.
//!
//! A program adds the `WorldViewPlugin` after Bevy's own plugins, and then calls `map::open` with
//! a map.

pub mod camera;
pub mod controls;
pub mod deeds;
pub mod distance;
pub mod fps;
pub mod grid;
pub mod map;
pub mod mark;
pub mod markers;
pub mod minimap;
pub mod noise;
pub mod numbers;
pub mod outcrops;
pub mod packed;
pub mod picture;
pub mod region;
pub mod region_view;
pub mod runs;
pub mod saved_map;
pub mod shallows;
pub mod shortcuts;
pub mod sight;
pub mod sky;
pub mod surface;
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
                sky::SkyPlugin,
                (trees::TreesPlugin, outcrops::OutcropsPlugin),
                (markers::MarkersPlugin, region_view::RegionViewPlugin),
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
