//! The ground of cities. `city_ground.rs` says how its mesh is made.

import bevy_pbr::render::mesh_functions::get_world_from_local;
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::position_world_to_clip;
import package::air::through_air;
import package::land::{look, height_at, slope_at, cover_near, weather_in, light_on};
import package::noise::{noise, detail, visible};
import package::sunlight::sunlight_at;

/// How far everything reaches beyond its edges, and how far the ground around yards does.
/// `city_ground.rs` has the same numbers.
const SOFT: f32 = 0.16;
const SOFTER: f32 = 0.75;

// The same as in `surface.wesl`: how many squares a tile of the land has from one side to the
// other, how far away the smallest ones are used, and from where on they turn into larger ones.
const SQUARES: f32 = 32.0;
const NEAR: f32 = 200.0;
const CHANGING: f32 = 0.75;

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
}

/// The height of the land's mesh with squares of some size. It is flat within each triangle.
fn mesh_height(position: vec2<f32>, square: f32) -> f32 {
    let place = position / square;
    let first = floor(place);
    let share = place - first;
    let north_west = height_at(first * square);
    let south_east = height_at((first + 1.0) * square);
    let north_east = height_at((first + vec2(1.0, 0.0)) * square);
    let south_west = height_at((first + vec2(0.0, 1.0)) * square);
    // The squares are cut in turns along one diagonal and the other.
    if fract((first.x + first.y) / 2.0) < 0.25 {
        if share.x > share.y {
            return north_west + share.x * (north_east - north_west)
                + share.y * (south_east - north_east);
        }
        return north_west + share.y * (south_west - north_west)
            + share.x * (south_east - south_west);
    }
    if share.x + share.y < 1.0 {
        return north_west + share.x * (north_east - north_west)
            + share.y * (south_west - north_west);
    }
    return south_east + (1.0 - share.x) * (south_west - south_east)
        + (1.0 - share.y) * (north_east - south_east);
}

/// The height of the land as it is drawn at the moment. `surface.rs` decides how large the
/// squares are, and `surface.wesl` turns them into larger ones.
fn drawn_height(position: vec2<f32>, eye: vec3<f32>) -> f32 {
    var level = ceil(log2((max(look.size.x, look.size.y) + 1.0) / SQUARES));
    var square = 1.0;
    while level > 0.0 {
        square = exp2(level);
        let width = SQUARES * square;
        let corner = floor(position / width) * width;
        let nearest = clamp(eye.xz, corner, corner + width);
        if distance(eye, vec3(nearest.x, 0.0, nearest.y)) >= 0.5 * NEAR * square {
            break;
        }
        level -= 1.0;
        square = 1.0;
    }
    let near = NEAR * square;
    let distance = distance(eye, vec3(position.x, 0.0, position.y));
    let change = smoothstep(CHANGING * near, near, distance);
    let height = mesh_height(position, square);
    if change <= 0.0 {
        return height;
    }
    return mix(height, mesh_height(position, 2.0 * square), change);
}

@vertex
fn vertex(
    @builtin(instance_index) instance: u32,
    @location(0) corner: vec3<f32>,
    @location(2) offset: vec2<f32>,
    @location(3) half: vec2<f32>,
) -> VertexOutput {
    let half_map = look.size / 2.0;
    let place = (get_world_from_local(instance)[3].xz + half_map) + corner.xz;
    let eye = view.world_position + vec3(half_map.x, 0.0, half_map.y);

    var out: VertexOutput;
    out.world = vec3(place.x - half_map.x, drawn_height(place, eye), place.y - half_map.y);
    out.offset = offset;
    out.half = abs(half);
    out.paving = corner.y;
    out.is_street = f32(half.x < 0.0);
    out.is_around = f32(half.y < 0.0);
    // It lies on the land, and has to win against it.
    let way = view.world_position - out.world;
    let nearer = 0.01 + 0.001 * length(way) + 0.00001 * dot(way, way);
    out.position = position_world_to_clip(out.world + normalize(way) * nearer);
    return out;
}

const EARTH: vec3<f32> = vec3(0.285, 0.215, 0.135);
const DRY_EARTH: vec3<f32> = vec3(0.52, 0.39, 0.23);
const STONES: vec3<f32> = vec3(0.235, 0.215, 0.185);
const DRY_STONES: vec3<f32> = vec3(0.44, 0.36, 0.25);
const SOIL: vec3<f32> = vec3(0.13, 0.085, 0.05);
const LEAVES: vec3<f32> = vec3(0.1, 0.17, 0.045);

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let position = in.world.xz + look.size / 2.0;
    let footprint = max(length(dpdx(position)), length(dpdy(position)));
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
    color = through_air(color, way, look.sun, look.air);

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
