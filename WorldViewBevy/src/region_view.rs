//! Decides how the regions show on the map. `regions.wesl` draws them.

use bevy::prelude::*;

use crate::{
    Step,
    camera::Viewpoint,
    controls::{Keys, Pointer},
    map::WorldMap,
    region::RegionId,
};

pub struct RegionViewPlugin;

impl Plugin for RegionViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RegionView>().add_systems(
            Update,
            (use_key, mark_region)
                .after(Step::Navigate)
                .before(Step::Show)
                .run_if(resource_exists::<WorldMap>),
        );
    }
}

/// How the user wants to see regions.
#[derive(Resource)]
pub struct RegionView {
    /// Whether there are lines between them. With colors, there always are.
    pub has_borders: bool,
    /// Whether each has the color of its kind as well. That is only for the time in which the
    /// user is busy with them, because it hides what the land looks like.
    pub has_colors: bool,
    /// The one under the cursor, which stands out as long as there are colors.
    pub marked: Option<RegionId>,
}

impl Default for RegionView {
    fn default() -> Self {
        Self {
            has_borders: true,
            has_colors: false,
            marked: None,
        }
    }
}

fn use_key(keys: Keys, mut view: ResMut<RegionView>) {
    if keys.just_pressed(KeyCode::KeyB) {
        view.has_borders = !view.has_borders;
    }
}

fn mark_region(
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    pointer: Pointer,
    mut view: ResMut<RegionView>,
) {
    let is_wanted = view.has_colors && !map.regions().is_empty() && pointer.is_on_map();
    let place = is_wanted.then(|| pointer.place(&viewpoint, &map)).flatten();
    let is_on_map = |place: &Vec2| Rect::from_corners(Vec2::ZERO, map.size()).contains(*place);
    let marked = place.map(Vec3::xz).filter(is_on_map).and_then(|place| {
        let pixel = place.as_uvec2().min(map.area().max - 1);
        map.region_at(map.index(pixel.x, pixel.y))
    });
    if view.marked != marked {
        view.marked = marked;
    }
}
