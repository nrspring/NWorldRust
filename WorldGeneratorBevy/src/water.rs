//! Keeps the depth of the water on the map in step with the settings for it, and with the land.

use bevy::{ecs::system::SystemParam, prelude::*};
use serde::{Deserialize, Serialize};
use world_view_bevy::{
    Step,
    map::{MapChanged, WorldMap},
    shallows::Shallows,
};

use crate::{
    generation::{Grown, Work},
    history::{Change, History},
};

pub struct WaterPlugin;

impl Plugin for WaterPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Water>().add_systems(
            Update,
            update_depths
                .before(Step::Draw)
                .run_if(resource_exists::<WorldMap>),
        );
    }
}

/// How the user wants the water. Any change to this reaches the map by itself. The user makes
/// changes with `EditWater`.
#[derive(Resource, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Water {
    /// Water is shallow up to about this distance from land, in map pixels.
    pub shallow_reach: u32,
    /// How much that differs from place to place, from 0 for not at all to 1.
    #[serde(default)]
    pub shallow_variability: f32,
}

impl Default for Water {
    fn default() -> Self {
        Self {
            shallow_reach: 16,
            shallow_variability: 0.6,
        }
    }
}

impl Water {
    /// How all water was before it could be shallow.
    pub fn all_deep() -> Self {
        Self {
            shallow_reach: 0,
            shallow_variability: 0.0,
        }
    }

    /// Where water is shallow on a map with these continents. New continents also get other
    /// places with wide and narrow shallows.
    pub fn shallows(&self, grown: Option<&Grown>) -> Shallows {
        Shallows {
            reach: self.shallow_reach,
            variability: self.shallow_variability,
            seed: grown.map_or(0, Grown::seed),
        }
    }
}

/// Changes the water in a way that can be undone.
#[derive(SystemParam)]
pub struct EditWater<'w> {
    water: ResMut<'w, Water>,
    history: ResMut<'w, History>,
    buttons: Res<'w, ButtonInput<MouseButton>>,
}

impl EditWater<'_> {
    /// `control` is the slider that the change was made with.
    pub fn apply(&mut self, control: Entity, change: impl FnOnce(&mut Water)) {
        let mut wanted = self.water.clone();
        change(&mut wanted);
        if wanted == *self.water {
            return;
        }
        let past = std::mem::replace(&mut *self.water, wanted);
        let held = self.buttons.pressed(MouseButton::Left);
        self.history
            .record_with(Some(control), held, || Change::Water(past));
    }
}

/// Has to run after everything that changes land.
pub fn update_depths(
    water: Res<Water>,
    work: Res<Work>,
    mut map: ResMut<WorldMap>,
    mut changes: MessageWriter<MapChanged>,
) {
    let shallows = water.shallows(work.grown());
    if map.shallows() != shallows {
        map.set_shallows(shallows);
        changes.write(MapChanged { area: map.area() });
    }
    if map.is_unmeasured() {
        let area = map.measure_distances();
        changes.write(MapChanged { area });
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use world_view_bevy::map::{Surface, Terrain};

    use super::*;
    use crate::{
        history::{Direction, go},
        testing::{app, create_map, paint, terrain},
    };

    /// Changes the settings with one of the sliders.
    fn set(app: &mut App, slider: u32, change: fn(&mut Water)) {
        app.world_mut()
            .run_system_once(move |mut edit: EditWater| {
                edit.apply(Entity::from_raw_u32(slider).unwrap(), change);
            })
            .unwrap();
        app.update();
    }

    fn shallow(app: &App) -> usize {
        let terrain = terrain(app).into_iter();
        terrain.filter(|&it| it == Terrain::ShallowWater).count()
    }

    #[test]
    fn the_settings_can_be_changed_and_that_can_be_undone() {
        let mut app = app();
        create_map(&mut app, UVec2::splat(100));
        paint(&mut app, 0..1, Surface::Land);
        let usual = shallow(&app);
        set(&mut app, 1, |water| water.shallow_variability = 0.0);
        let even = shallow(&app);
        assert_ne!(even, usual);
        set(&mut app, 2, |water| water.shallow_reach = 1);
        assert_eq!(shallow(&app), 2);
        // Moving on with the slider is part of the same change.
        set(&mut app, 2, |water| water.shallow_reach = 2);
        assert_eq!(shallow(&app), 5);

        let (undo, redo) = (Direction::Undo, Direction::Redo);
        for (direction, expected) in [(undo, even), (undo, usual), (redo, even), (redo, 5)] {
            go(app.world_mut(), direction);
            app.update();
            assert_eq!(shallow(&app), expected);
        }
    }

    #[test]
    fn a_new_map_keeps_the_settings() {
        let mut app = app();
        create_map(&mut app, UVec2::splat(100));
        set(&mut app, 1, |water| {
            water.shallow_reach = 1;
            water.shallow_variability = 0.0;
        });
        create_map(&mut app, UVec2::splat(80));
        paint(&mut app, 0..1, Surface::Land);
        assert_eq!(shallow(&app), 2);
    }
}
