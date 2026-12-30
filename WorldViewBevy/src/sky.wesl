//! Everything around the map: the open sea and the sky above it. It fills the whole window,
//! behind the map. Around a part of the world, there is mist instead of the sea.

import bevy_pbr::render::mesh_view_bindings::{view, globals};
import bevy_pbr::render::view_transformations::position_ndc_to_world;
import package::air::{Air, sky, through_air, mirror, mist, toned};
import package::noise::waves;

struct Surroundings {
    air: Air,
    sun: vec3<f32>,
    sea: vec3<f32>,
    /// 1 if there is mist instead of the sea, and 0 otherwise.
    mist: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> around: Surroundings;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) corner: vec2<f32>,
}

@vertex
fn vertex(@location(0) corner: vec3<f32>) -> VertexOutput {
    var out: VertexOutput;
    // As far away as possible.
    out.position = vec4(corner.xy, 0.0, 1.0);
    out.corner = corner.xy;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let direction = normalize(position_ndc_to_world(vec3(in.corner, 1.0)) - view.world_position);
    let way = direction * max(view.world_position.y, 0.0) / max(-direction.y, 1e-6);
    let position = (view.world_position + way).xz;
    let footprint = max(length(dpdx(position)), length(dpdy(position)));
    var color = sky(direction, around.sun, around.air);
    if direction.y < 0.0 && around.mist > 0.0 {
        return vec4(mist(direction, around.sun, around.air), 1.0);
    }
    if direction.y < 0.0 {
        let up = waves(position, footprint, globals.time);
        let sea = mirror(around.sea, way, up, around.sun, around.air);
        color = through_air(sea, way, around.sun, around.air);
    }
    let shown = mix(around.air.backdrop, color, around.air.amount);
    return vec4(toned(shown, around.air), 1.0);
}
