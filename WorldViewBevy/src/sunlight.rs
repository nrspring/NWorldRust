//! The sun as a light of its own, for the shadows of models, cities and bridges. Everything else
//! is lit without it, in the shaders.

use bevy::{
    light::{CascadeShadowConfig, DirectionalLight},
    prelude::*,
    shader::load_shader_library,
};

use crate::{Step, bridges::Bridge, camera::Viewpoint, cities::City, models::Model, picture::SUN};

/// From this distance on, in map pixels, the shadows would be too small to see.
const FARTHEST: f32 = 500.0;

/// There are several pictures of what the sun sees, for the ground close to the camera and for
/// what is further away. This says where each of them begins and ends, compared to how far away
/// the middle of the window is.
const NEAREST: f32 = 0.2;
const RANGES: [f32; 4] = [0.9, 1.8, 4.0, 10.0];

pub struct SunlightPlugin;

impl Plugin for SunlightPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "sunlight.wesl");
        app.add_systems(
            Update,
            shine
                .in_set(Step::Show)
                .run_if(resource_exists::<Viewpoint>),
        );
    }
}

/// The light. It is only there while something needs it, because shadows take time to draw.
#[derive(Component)]
struct Sunlight;

fn shine(
    viewpoint: Res<Viewpoint>,
    models: Query<(), Or<(With<Model>, With<City>, With<Bridge>)>>,
    light: Option<Single<(Entity, &mut CascadeShadowConfig), With<Sunlight>>>,
    mut commands: Commands,
) {
    let distance = viewpoint.distance();
    let is_needed = !models.is_empty() && distance < FARTHEST;
    let ranges = RANGES.map(|range| range * distance);
    match light {
        Some(light) if !is_needed => commands.entity(light.0).despawn(),
        Some(mut light) => {
            if light.1.bounds != ranges {
                light.1.bounds = ranges.into();
                light.1.minimum_distance = NEAREST * distance;
            }
        }
        None if is_needed => {
            commands.spawn((
                Name::new("Sunlight"),
                Sunlight,
                DirectionalLight {
                    shadow_maps_enabled: true,
                    ..default()
                },
                CascadeShadowConfig {
                    bounds: ranges.into(),
                    overlap_proportion: 0.2,
                    minimum_distance: NEAREST * distance,
                },
                Transform::default().looking_to(-SUN, Vec3::Y),
            ));
        }
        None => {}
    }
}
