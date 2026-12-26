//! The deposits around the camera. `outcrops.rs` says how their meshes are made.

import bevy_pbr::render::mesh_functions::get_world_from_local;
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::position_world_to_clip;
import package::air::{through_air, mirror};
import package::brush::under_brush;
import package::land::{
    look, HEIGHT_BITS, code_at, height_at, slope_at, cover_near, weather_in, light_on,
};
import package::noise::{noise, detail};
import package::sunlight::sunlight_at;

// The same as for the trees: from where on the rocks sink into the ground, and where they are
// gone. `outcrops.rs` has the second one.
const FADE_FROM: f32 = 300.0;
const FADE_TO: f32 = 440.0;

// The parts of a mesh are numbered like the minerals in `map.rs`. The colored ground around a
// deposit has numbers of its own after that.
const STONE: i32 = 0;
const IRON: i32 = 1;
const OIL: i32 = 2;
const SULPHUR: i32 = 3;
const GROUND: i32 = 4;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world: vec3<f32>,
    /// For the ground, the first number says how dark the shadow is.
    @location(1) up: vec3<f32>,
    /// How far above the ground it is.
    @location(2) height: f32,
    /// A random number for each rock, or how far the ground is from the middle, up to 1.
    @location(3) share: f32,
    @location(4) @interpolate(flat) part: i32,
    @location(5) @interpolate(flat) fading: f32,
}

@vertex
fn vertex(
    @builtin(instance_index) instance: u32,
    @location(0) corner: vec3<f32>,
    @location(1) up: vec3<f32>,
    @location(2) middle: vec2<f32>,
    @location(3) part: vec2<f32>,
) -> VertexOutput {
    let half_map = look.size / 2.0;
    let world_from_local = get_world_from_local(instance);
    let deposit = world_from_local[3].xz + half_map;
    let spot = deposit + middle;
    let eye = view.world_position + vec3(half_map.x, 0.0, half_map.y);
    let distance = distance(eye, vec3(deposit.x, 0.0, deposit.y));
    let fading = smoothstep(FADE_FROM, FADE_TO, distance);
    let is_ground = i32(part.x + 0.5) >= GROUND;
    let is_land = code_at(vec2<i32>(floor(spot))) >= (1u << HEIGHT_BITS);

    var out: VertexOutput;
    out.part = i32(part.x + 0.5);
    out.share = part.y;
    out.fading = fading;
    out.up = up;
    // The rocks that lie around oil can't float.
    let size = select(0.0, 1.0 - fading, is_ground || is_land);
    let offset = vec3(corner.x - middle.x, corner.y, corner.z - middle.y) * size;
    out.height = offset.y;
    out.world = vec3(
        spot.x + offset.x - half_map.x,
        height_at(spot) + offset.y,
        spot.y + offset.z - half_map.y,
    );
    // The colored ground lies on the other one, and has to win against it.
    let way = view.world_position - out.world;
    let nearer = select(0.0, min(0.15 + 0.004 * distance, 0.5 * distance), is_ground);
    out.position = position_world_to_clip(out.world + normalize(way) * nearer);
    return out;
}

fn rock_color(part: i32, share: f32, patches: f32, fine: f32, height: f32) -> vec3<f32> {
    let grain = 1.0 + 0.3 * fine + 0.25 * (share - 0.5);
    switch part {
        case STONE: {
            return mix(vec3(0.33, 0.325, 0.31), vec3(0.4, 0.37, 0.32), share) * grain;
        }
        case IRON: {
            // Dark ore with rust on it, most of it further down.
            let rust = smoothstep(-0.35, 0.45, patches + 0.5 * fine + 0.5 * share - 0.35 * height);
            return mix(vec3(0.095, 0.08, 0.08), vec3(0.34, 0.115, 0.045), rust) * grain;
        }
        case OIL: {
            return vec3(0.055, 0.047, 0.04) * grain;
        }
        default: {
            let pale = smoothstep(0.0, 0.7, patches + 0.7 * share - 0.2);
            return mix(vec3(0.78, 0.56, 0.05), vec3(0.8, 0.72, 0.36), pale) * grain;
        }
    }
}

fn soil_color(part: i32) -> vec3<f32> {
    switch part - GROUND {
        case STONE: {
            return vec3(0.27, 0.255, 0.23);
        }
        case IRON: {
            return vec3(0.27, 0.115, 0.06);
        }
        case OIL: {
            return vec3(0.05, 0.042, 0.034);
        }
        default: {
            return vec3(0.62, 0.5, 0.13);
        }
    }
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let position = in.world.xz + look.size / 2.0;
    let footprint = max(length(dpdx(position)), length(dpdy(position)));
    let way = in.world - view.world_position;
    let weather = weather_in(cover_near(position, 1.5), 0.0);

    if in.part < GROUND {
        // Rocks are steep, so the pattern also has to change with the height.
        let place = position + in.world.y * vec2(0.83, -0.71);
        let patches = detail(place + 7.0 * in.share, 1.3, footprint).x;
        let fine = detail(place + 3.1, 5.0, footprint);
        let up = normalize(normalize(in.up) + 0.05 * vec3(fine.y, 0.0, fine.z));
        var color = rock_color(in.part, in.share, patches, fine.x, in.height);
        let snow = weather.snow * smoothstep(0.35, 0.75, up.y + 0.15 * patches);
        color = mix(color, look.snow, 0.92 * snow);
        // Little light gets to where it meets the ground.
        color *= mix(0.55, 1.0, smoothstep(0.0, 0.35, in.height));
        color *= light_on(up, sunlight_at(in.world, normalize(in.up), in.position.xy));
        return vec4(through_air(color, way, look.sun, look.air), 1.0);
    }

    let is_oil = in.part - GROUND == OIL;
    let is_land = code_at(vec2<i32>(floor(position))) >= (1u << HEIGHT_BITS);
    let wide = noise(position * 0.45 + 13.7).x + 0.5 * noise(position * 1.1 + 5.3).x;
    let rough = detail(position + 21.0, 2.3, footprint);
    let slope = slope_at(position);
    var ground_up = normalize(vec3(-slope.x, 1.0, -slope.y));

    var color = soil_color(in.part) * (1.0 + 0.45 * rough.x);
    color = mix(color, look.snow, 0.75 * weather.snow * f32(!is_oil));
    let sunlight = sunlight_at(in.world, ground_up, in.position.xy);
    color *= light_on(normalize(ground_up + 0.12 * vec3(-rough.y, 0.0, -rough.z)), sunlight);
    // It gets patchy toward the edge.
    var amount = smoothstep(0.0, 0.3, 0.9 - in.share + 0.28 * wide + 0.55 * rough.x);
    amount *= 1.0 - smoothstep(0.8, 1.0, in.share);
    if is_oil {
        let edge = clamp(footprint, 0.02, 0.3);
        let pool = smoothstep(-edge, edge, 0.62 - in.share + 0.16 * wide);
        let swell = normalize(ground_up + 0.02 * vec3(rough.y, 0.0, rough.z));
        // A thin film has all colors, a little.
        let film = 0.5 + 0.5 * cos(9.0 * wide + 14.0 * in.share + vec3(0.0, 2.1, 4.2));
        let thin = select(0.012, 0.035, is_land);
        let black = vec3(0.006, 0.006, 0.008) + thin * film * smoothstep(0.25, 0.75, in.share);
        // It mirrors less than water does, so that it stays dark.
        let oil = mix(black, mirror(black, way, swell, look.sun, look.air), vec3(0.5, 0.44, 0.38));
        color = mix(color, oil, pool);
        // At sea, it is only a thin layer that some of the water shows through.
        amount = select(0.8 * pool, max(pool, 0.9 * amount), is_land);
    }
    color = under_brush(through_air(color, way, look.sun, look.air), position);
    // The shadows of the rocks also fall on the bare ground between the patches.
    let shadow = 0.7 * in.up.x * f32(!is_oil);
    let hidden = 1.0 - (1.0 - amount) * (1.0 - shadow);
    color *= amount * (1.0 - shadow) / max(hidden, 1e-3);
    return vec4(color, hidden * (1.0 - in.fading));
}
