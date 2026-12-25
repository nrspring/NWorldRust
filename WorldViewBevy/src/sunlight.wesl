//! The shadows of models. `sunlight.rs` makes the light that casts them.

import bevy_pbr::render::mesh_view_bindings::{view, lights};
import bevy_pbr::render::mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT;
import bevy_pbr::render::shadows::fetch_directional_shadow;

/// How much of the sun gets to a place in the world, from 0 in the shadow of a model to 1.
/// `up` is where the surface there faces, and `pixel` where it is seen in the window.
fn sunlight_at(place: vec3<f32>, up: vec3<f32>, pixel: vec2<f32>) -> f32 {
    // Without models, there is no light that could cast shadows.
    let has_shadows = lights.n_directional_lights > 0u
        && (lights.directional_lights[0].flags & DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u;
    if !has_shadows {
        return 1.0;
    }
    let depth = (view.view_from_world * vec4(place, 1.0)).z;
    return fetch_directional_shadow(0u, vec4(place, 1.0), up, depth, pixel);
}
