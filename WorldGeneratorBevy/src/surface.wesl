//! The ground and the water of the map. The mesh is flat until it gets its heights in here.
//!
//! Far away, the colors come from the picture of the map. That has light and shade in it
//! already. From close up it would be a blur, so there the colors are worked out for each
//! pixel in the window, from what the ground around it is made of.

import bevy_pbr::render::mesh_functions::get_world_from_local;
import bevy_pbr::render::mesh_view_bindings::{view, globals};
import bevy_pbr::render::view_transformations::position_world_to_clip;
import package::air::{Air, through_air, mirror};
import package::noise::{detail, visible, waves};

struct Look {
    air: Air,
    sun: vec3<f32>,
    /// How much light there is where the sun doesn't shine.
    shade: f32,
    /// The size of the map in map pixels.
    size: vec2<f32>,
    /// How high one step in a ground code is.
    step_height: f32,
    snow_line: f32,
    /// Where the brush is, and how far it reaches. That is 0 while there is none.
    brush_center: vec2<f32>,
    brush_reach: f32,
    /// 1 for a square brush, and 0 for a round one.
    brush_square: f32,
    /// What the brush paints, and how much of that color shows under it.
    brush_color: vec4<f32>,
    deep: vec3<f32>,
    shallow: vec3<f32>,
    lowland: vec3<f32>,
    hills: vec3<f32>,
    mountains: vec3<f32>,
    snow: vec3<f32>,
    /// How far from the shore lakes and rivers are deep, and what they look like.
    deep_from: f32,
    fresh: vec3<f32>,
    deep_fresh: vec3<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> look: Look;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var colors: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var colors_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var ground: texture_2d<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var shores: texture_2d<f32>;

/// How many squares a tile has from one side to the other. `surface.rs` has the same number.
const SQUARES: f32 = 32.0;

/// How far away the smallest squares are used, in map pixels. `surface.rs` has the same number.
const NEAR: f32 = 200.0;

/// From which share of that distance on they start to turn into larger ones.
const CHANGING: f32 = 0.75;

/// How far the walls at the edges of the map go down below the sea.
const WALL: f32 = 0.2;

/// How many bits of a ground code are for the height. `picture.rs` has the same number.
const HEIGHT_BITS: u32 = 14u;

/// The number in the picture of the shores that stands for the shore itself, and how much higher
/// it is for every map pixel further into the water. `map.rs` has the same numbers.
const SHORE: f32 = 128.0;
const FRESH_PER_PIXEL: f32 = 16.0;

fn code_at(pixel: vec2<i32>) -> u32 {
    return textureLoad(ground, clamp(pixel, vec2(0), vec2<i32>(look.size) - 1), 0).r;
}

fn height_in(code: u32) -> f32 {
    let height = f32(code & ((1u << HEIGHT_BITS) - 1u)) * look.step_height;
    // Without a terrain, the number is a kind of water.
    return select(0.0, height, code >= (1u << HEIGHT_BITS));
}

/// The height at a map position. It rises evenly from the middle of one pixel to the next.
fn height_at(position: vec2<f32>) -> f32 {
    let place = position - 0.5;
    let pixel = vec2<i32>(floor(place));
    let share = fract(place);
    let north = mix(
        height_in(code_at(pixel)),
        height_in(code_at(pixel + vec2(1, 0))),
        share.x,
    );
    let south = mix(
        height_in(code_at(pixel + vec2(0, 1))),
        height_in(code_at(pixel + vec2(1, 1))),
        share.x,
    );
    return mix(north, south, share.y);
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world: vec3<f32>,
}

@vertex
fn vertex(
    @builtin(instance_index) instance: u32,
    @location(0) corner: vec3<f32>,
) -> VertexOutput {
    let world_from_local = get_world_from_local(instance);
    let square = world_from_local[0][0] / SQUARES;
    let half_map = look.size / 2.0;
    var place = (world_from_local * vec4(corner, 1.0)).xz + half_map;

    // Every other corner moves over to the one before it with distance. When the tiles get
    // twice as large, all their corners are in the right places already.
    let eye = view.world_position + vec3(half_map.x, 0.0, half_map.y);
    let near = NEAR * square;
    let distance = distance(eye, vec3(place.x, 0.0, place.y));
    let change = smoothstep(CHANGING * near, near, distance);
    let odd = fract(corner.xz * SQUARES / 2.0) * 2.0;
    place -= round(odd) * square * change;

    // Tiles reach past the edges of the map. What is out there becomes the walls of the map.
    let inside = clamp(place, vec2(0.0), look.size);
    let height = select(-WALL, height_at(inside), all(inside == place));

    var out: VertexOutput;
    out.world = vec3(inside.x - half_map.x, height, inside.y - half_map.y);
    out.position = position_world_to_clip(out.world);
    return out;
}

/// How steeply the ground rises to the east and to the south. This changes smoothly, which
/// the triangles of the mesh don't.
fn slope_at(position: vec2<f32>) -> vec2<f32> {
    let pixel = vec2<i32>(floor(position));
    let share = fract(position) - 0.5;
    let weights = array<vec2<f32>, 3>(
        0.5 * (0.5 - share) * (0.5 - share),
        0.75 - share * share,
        0.5 * (0.5 + share) * (0.5 + share),
    );
    let changes = array<vec2<f32>, 3>(share - 0.5, -2.0 * share, share + 0.5);
    var slope = vec2(0.0);
    for (var y = 0; y < 3; y++) {
        for (var x = 0; x < 3; x++) {
            let height = height_in(code_at(pixel + vec2(x, y) - 1));
            slope += height * vec2(changes[x].x * weights[y].y, weights[x].x * changes[y].y);
        }
    }
    return slope;
}

/// What the ground is made of around a map position, as shares.
struct Cover {
    land: f32,
    shallow: f32,
    hills: f32,
    mountains: f32,
}

fn cover_at(position: vec2<f32>) -> Cover {
    let place = position - 0.5;
    let pixel = vec2<i32>(floor(place));
    let share = fract(place);
    var cover = Cover(0.0, 0.0, 0.0, 0.0);
    for (var y = 0; y < 2; y++) {
        for (var x = 0; x < 2; x++) {
            let code = code_at(pixel + vec2(x, y));
            let near = mix(1.0 - share, share, vec2(f32(x), f32(y)));
            let weight = near.x * near.y;
            let terrain = code >> HEIGHT_BITS;
            cover.land += select(0.0, weight, terrain > 0u);
            cover.shallow += select(0.0, weight, code == 1u);
            cover.hills += select(0.0, weight, terrain == 2u);
            cover.mountains += select(0.0, weight, terrain == 3u);
        }
    }
    return cover;
}

/// How far a map position is inside of a lake or river, in map pixels. On land, that is below 0.
fn inside_fresh(position: vec2<f32>) -> f32 {
    let value = textureSampleLevel(shores, colors_sampler, position / look.size, 0.0).r;
    return (value * 255.0 - SHORE) / FRESH_PER_PIXEL;
}

// The same as `BARE` in `picture.rs`.
const BARE_FROM: f32 = 1.2;
const BARE_TO: f32 = 2.0;

fn light_on(up: vec3<f32>) -> f32 {
    return (look.shade + max(dot(up, look.sun), 0.0)) / (look.shade + look.sun.y);
}

/// The color of the ground from close up, and how much of it is water. `footprint` is how many
/// map pixels there are in a pixel of the window.
fn close_up(position: vec2<f32>, height: f32, footprint: f32) -> vec4<f32> {
    // Coasts and other borders would follow the square pixels of the map without this.
    let bend = detail(position, 0.9, footprint).x * 0.3 * vec2(1.0, -1.0)
        + detail(position.yx + 91.7, 0.7, footprint).x * 0.3;
    let cover = cover_at(position + bend);
    let inside = inside_fresh(position + 0.7 * bend);
    let land = max(cover.land, 1e-3);
    let edge = clamp(footprint * 0.6, 0.01, 0.5);

    let patches = detail(position + 37.1, 0.12, footprint).x;
    let rough = detail(position, 0.8, footprint);
    let fine = detail(position + 11.3, 4.1, footprint);
    let hills = smoothstep(0.3, 0.7, (cover.hills + cover.mountains) / land + patches * 0.25);
    let mountains = smoothstep(0.35, 0.65, cover.mountains / land + rough.x * 0.3);

    // Lush and dry grass, in patches of all sizes. Close to a river, it is lush.
    let damp = smoothstep(-6.0, -0.5, inside);
    let dry = 0.9 * patches + 0.5 * rough.x + 0.35 * fine.x - 0.35 * damp;
    let grass = look.lowland * (1.0 + vec3(0.42, 0.2, 0.08) * dry);
    var color = grass;
    let scrub = look.hills * (1.0 + 0.2 * patches + 0.25 * rough.x + 0.25 * fine.x);
    color = mix(color, scrub, hills);
    // Strips of sand along the water, as far as there is flat land.
    let beach = (1.0 - smoothstep(0.55, 0.85, cover.land)) * (1.0 - hills);
    let bank = 0.6 * smoothstep(-0.5, -0.05, inside) * (1.0 - hills);
    color = mix(color, look.hills * vec3(1.45, 1.4, 1.35), 0.7 * max(beach, bank));
    let rock = look.mountains * (1.0 + 0.35 * rough.x + 0.12 * patches + 0.3 * fine.x);
    color = mix(color, rock, mountains);

    let bumps = rough.yz * mix(mix(0.03, 0.09, hills), 0.25, mountains)
        + fine.yz * mix(mix(0.008, 0.012, hills), 0.03, mountains);
    let slope = slope_at(position) + bumps;
    // There is no hold for snow where it is too steep.
    let bare = smoothstep(BARE_FROM, BARE_TO, length(slope));
    let snow = smoothstep(0.9, 1.1, height / look.snow_line + 0.12 * rough.x) * (1.0 - bare);
    color = mix(color, look.snow, snow * mountains);
    color *= light_on(normalize(vec3(-slope.x, 1.0, -slope.y)));

    // Shallow water gets deeper toward the open sea.
    let shallow = smoothstep(0.15, 0.85, cover.shallow / max(1.0 - cover.land, 1e-3));
    let swell = detail(position + vec2(globals.time * 0.12, globals.time * 0.07), 0.35, footprint);
    var water = mix(look.deep, look.shallow, shallow) * (1.0 + 0.1 * swell.x);
    let foam = smoothstep(0.32, 0.5, cover.land + 0.1 * swell.x) * visible(1.0, footprint);
    water = mix(water, vec3(0.75, 0.85, 0.88), 0.35 * foam);

    var fresh = mix(look.fresh, look.deep_fresh, clamp(inside / look.deep_from, 0.0, 1.0));
    fresh *= 1.0 + 0.1 * swell.x;
    let shore = clamp(footprint * 0.6, 0.02, 0.5);
    let fresh_share = smoothstep(-shore, shore, inside);
    let land_share = smoothstep(0.5 - edge, 0.5 + edge, cover.land);
    let dry_share = land_share * (1.0 - fresh_share);
    return vec4(mix(water, mix(color, fresh, fresh_share), land_share), 1.0 - dry_share);
}

/// The brush, drawn onto the ground: a tint and a ring around it.
fn under_brush(color: vec3<f32>, position: vec2<f32>) -> vec3<f32> {
    let offset = abs(position - look.brush_center);
    let distance = mix(length(offset), max(offset.x, offset.y), look.brush_square);
    let outside = distance - look.brush_reach;
    let pixel = max(length(vec2(dpdx(outside), dpdy(outside))), 1e-4);
    if look.brush_reach <= 0.0 {
        return color;
    }
    let inside = clamp(0.5 - outside / pixel, 0.0, 1.0);
    let tinted = mix(color, look.brush_color.rgb, look.brush_color.a * inside);
    // Bright, with dark lines on both sides that make it stand out from bright land as well.
    let dark = clamp(2.6 - abs(outside / pixel + 0.75), 0.0, 1.0);
    let bright = clamp(1.3 - abs(outside / pixel + 0.75), 0.0, 1.0);
    return mix(mix(tinted, vec3(0.0), 0.45 * dark), vec3(0.85, 0.81, 0.71), bright);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let position = in.world.xz + look.size / 2.0;
    let footprint = max(length(dpdx(position)), length(dpdy(position)));
    let way = in.world - view.world_position;

    let is_sea = code_at(vec2<i32>(floor(position))) < (1u << HEIGHT_BITS);
    // From too far away, the shores would flicker.
    let is_near = 1.0 - smoothstep(2.0, 6.0, footprint);
    let lake = clamp(inside_fresh(position) / max(footprint, 1.0) + 0.5, 0.0, 1.0) * is_near;
    let from_afar = textureSample(colors, colors_sampler, position / look.size).rgb;
    var ground_color = vec4(from_afar, select(lake, 1.0, is_sea));
    let closeness = 1.0 - smoothstep(0.8, 1.6, footprint);
    if closeness > 0.0 {
        ground_color = mix(ground_color, close_up(position, in.world.y, footprint), closeness);
    }
    var color = ground_color.rgb;
    if ground_color.a > 0.0 {
        let up = waves(in.world.xz, footprint, globals.time);
        color = mix(color, mirror(color, way, up, look.sun, look.air), ground_color.a);
    }
    color = through_air(color, way, look.sun, look.air);
    return vec4(under_brush(color, position), 1.0);
}
