//! The ground of cities. `city_ground.rs` says how its mesh is made.

import bevy_pbr::render::mesh_functions::get_world_from_local;
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::position_world_to_clip;
import package::air::through_air;
import package::drape::{drawn_height, toward};
import package::land::{look, slope_at, cover_near, weather_in, light_on};
import package::noise::{noise, detail, visible};
import package::range::{reached_at, with_range};
import package::sunlight::sunlight_at;

/// How far everything reaches beyond its edges, and how far the ground around yards does.
/// `city_ground.rs` has the same numbers.
const SOFT: f32 = 0.16;
const SOFTER: f32 = 0.75;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world: vec3<f32>,
    /// From the middle of the yard or the part of a street, along its axes.
    @location(1) offset: vec2<f32>,
    /// Half of its size.
    @location(2) @interpolate(flat) half: vec2<f32>,
    /// From a garden at 0 to bare earth at 0.5 and cobblestones at 1.
    @location(3) @interpolate(flat) paving: f32,
    @location(4) @interpolate(flat) is_street: f32,
    /// Whether it is only the ground around a yard.
    @location(5) @interpolate(flat) is_around: f32,
    /// Whether it is the roof of a building in a flat city, and its color. Its paving is how much
    /// its front faces the sun.
    @location(6) @interpolate(flat) is_roof: f32,
    @location(7) @interpolate(flat) color: vec3<f32>,
}

@vertex
fn vertex(
    @builtin(instance_index) instance: u32,
    @location(0) corner: vec3<f32>,
    @location(2) offset: vec2<f32>,
    @location(3) half: vec2<f32>,
    @location(5) color: vec4<f32>,
) -> VertexOutput {
    let half_map = look.size / 2.0;
    let place = (get_world_from_local(instance)[3].xz + half_map) + corner.xz;
    let eye = view.world_position + vec3(half_map.x, 0.0, half_map.y);

    var out: VertexOutput;
    out.world = vec3(place.x - half_map.x, drawn_height(place, eye), place.y - half_map.y);
    out.offset = offset;
    out.half = abs(half);
    out.paving = corner.y;
    out.is_street = f32(half.x < 0.0 && half.y >= 0.0);
    out.is_around = f32(half.y < 0.0 && half.x >= 0.0);
    out.is_roof = f32(half.x < 0.0 && half.y < 0.0);
    out.color = color.rgb;
    out.position = position_world_to_clip(toward(view.world_position, out.world));
    return out;
}

const EARTH: vec3<f32> = vec3(0.285, 0.215, 0.135);
const DRY_EARTH: vec3<f32> = vec3(0.52, 0.39, 0.23);
const STONES: vec3<f32> = vec3(0.235, 0.215, 0.185);
const DRY_STONES: vec3<f32> = vec3(0.44, 0.36, 0.25);
const SOIL: vec3<f32> = vec3(0.13, 0.085, 0.05);
const LEAVES: vec3<f32> = vec3(0.1, 0.17, 0.045);

/// How much brighter the side of a flat roof is that faces the sun, and how much darker its edges
/// are. Those are this wide, in map pixels.
const ROOF_LIGHT: f32 = 0.3;
const ROOF_EDGE: f32 = 0.5;
const ROOF_EDGE_WIDTH: f32 = 0.035;

/// A roof as on a plan of the city. `pixel` is how much of it a pixel covers along its axes.
fn roof(in: VertexOutput, pixel: vec2<f32>) -> vec4<f32> {
    // From the side, a pixel can be a lot longer than it is wide.
    let soft = 0.6 * pixel;
    let inside = in.half - abs(in.offset);
    let side = smoothstep(-soft.y - 0.005, soft.y + 0.005, in.offset.y) * 2.0 - 1.0;
    var color = in.color * (1.0 + ROOF_LIGHT * side * in.paving);
    let edges = 1.0 - smoothstep(-soft, soft, inside - ROOF_EDGE_WIDTH);
    let edge = max(edges.x * visible(8.0, pixel.x), edges.y * visible(8.0, pixel.y));
    color *= 1.0 - ROOF_EDGE * edge;
    let slope = slope_at(in.world.xz + look.size / 2.0);
    let up = normalize(vec3(-slope.x, 1.0, -slope.y));
    color *= light_on(up, sunlight_at(in.world, vec3(0.0, 1.0, 0.0), in.position.xy));
    color = through_air(color, in.world - view.world_position, look.sun, look.air);
    let covered = smoothstep(-soft, soft, inside);
    return vec4(color, covered.x * covered.y);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let position = in.world.xz + look.size / 2.0;
    let footprint = max(length(dpdx(position)), length(dpdy(position)));
    let pixel = sqrt(dpdx(in.offset) * dpdx(in.offset) + dpdy(in.offset) * dpdy(in.offset));
    let there = reached_at(position);
    if in.is_roof > 0.5 {
        return roof(in, pixel);
    }
    let way = in.world - view.world_position;
    let weather = weather_in(cover_near(position, 1.5), 0.0);
    let wide = detail(position + 41.3, 0.8, footprint);
    let fine = detail(position + 7.7, 5.0, footprint);

    // In the yards, there are lawns, and beds with rows of plants behind the houses.
    var garden = mix(look.lowland, look.steppe, weather.steppe) * vec3(0.95, 0.92, 0.85);
    garden = mix(garden, look.tundra, weather.tundra) * (1.0 + 0.3 * fine.x + 0.25 * wide.x);
    let back = min(0.02 - in.offset.y, in.offset.y + in.half.y - 0.06);
    let inside_bed = min(back, in.half.x - 0.1 - abs(in.offset.x));
    let soft = max(0.03, 0.7 * footprint);
    let in_bed = smoothstep(-soft, soft, inside_bed) * smoothstep(-0.35, -0.2, wide.x);
    let rows = 0.5 + 0.5 * sin(in.offset.x * 48.0) * visible(8.0, footprint);
    let plants = mix(SOIL, mix(LEAVES, LEAVES * vec3(1.8, 1.4, 1.0), step(0.0, wide.y)), rows);
    garden = mix(garden, plants * (1.0 + 0.4 * fine.x), 0.8 * in_bed);

    let earth = mix(EARTH, DRY_EARTH, weather.desert) * (1.0 + 0.35 * fine.x + 0.25 * wide.x);
    let stones = mix(STONES, DRY_STONES, weather.desert) * (1.0 + 0.5 * fine.x + 0.12 * wide.x);
    // A street gets its stones bit by bit.
    let patches = 0.5 + 0.5 * wide.x + 0.2 * fine.x;
    let paved = smoothstep(patches - 0.2, patches + 0.2, 2.8 * in.paving - 1.6)
        * (1.0 - 0.5 * in.is_around);
    let trodden = max(smoothstep(0.05, 0.4, in.paving), 0.75 * in.is_around);
    var color = mix(mix(garden, earth, trodden), stones, paved);
    // The wheels of carts leave darker tracks.
    let track = 1.0 - smoothstep(0.0, 0.05, abs(abs(in.offset.x) - 0.075));
    color *= 1.0 - 0.18 * in.is_street * track * visible(5.0, footprint);
    // Where people walk, there is less snow.
    let snow = weather.snow * mix(0.85, 0.35, in.is_street);
    color = mix(color, look.snow * (1.0 + 0.1 * fine.x), snow);

    let slope = slope_at(position);
    let up = normalize(vec3(-slope.x, 1.0, -slope.y) - 0.02 * vec3(fine.y, 0.0, fine.z));
    color *= light_on(up, sunlight_at(in.world, vec3(0.0, 1.0, 0.0), in.position.xy));
    color = through_air(with_range(color, there), way, look.sun, look.air);

    let beyond = abs(in.offset) - in.half;
    let outside = length(max(beyond, vec2(0.0))) + min(max(beyond.x, beyond.y), 0.0);
    let ragged = outside + 0.09 * wide.x + 0.05 * fine.x;
    let edge = clamp(footprint, mix(0.09, 0.03, in.is_street), SOFT);
    if in.is_around > 0.5 {
        // It gets patchy toward its edge, and more so where there are only a few houses.
        let share = mix(0.4, 0.85, smoothstep(0.0, 0.9, in.paving));
        let left = 1.0 - max(outside, 0.0) / SOFTER;
        let patchy = smoothstep(0.1, 0.9, left + 0.45 * wide.x + 0.25 * fine.x);
        return vec4(color, share * patchy * smoothstep(0.0, 0.35, left));
    }
    let end = 1.0 - smoothstep(0.6 * SOFT, SOFT, outside);
    let amount = (1.0 - smoothstep(-edge, edge, ragged)) * end;
    return vec4(color, amount * mix(0.75, 0.96, max(trodden, in.is_street)));
}
