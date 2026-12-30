//! The trees around the camera. `trees.rs` says how their mesh is made.

import bevy_pbr::render::mesh_functions::get_world_from_local;
import bevy_pbr::render::mesh_view_bindings::{view, globals};
import bevy_pbr::render::view_transformations::position_world_to_clip;
import package::air::through_air;
import package::brush::tree_with_shot;
import package::land::{
    look, HEIGHT_BITS, code_at, height_at, inside_fresh, cover_near, weather_in, forest_color,
    light_on,
};
import package::noise::{random, noise};
import package::range::tree_with_range;
import package::regions::{region_at, owner_of, with_region_color, with_owner, with_glow};
import package::sunlight::sunlight_at;
import package::topography::is_topographic;

/// How many places for a tree there are along one side of a map pixel. `trees.rs` has the same
/// number.
const PER_PIXEL: f32 = 2.0;

// From which distance on most trees vanish while the others grow, and where that is done.
// `trees.rs` has the second one.
const THINNING: f32 = 110.0;
const SPARSE: f32 = 165.0;

/// The same for all trees, which sink into the ground. `surface.wesl` has the same numbers.
const FADE_FROM: f32 = 300.0;
const FADE_TO: f32 = 440.0;

/// How high and how wide the rings of a tree are, from the foot of the trunk to the tip: for
/// round trees, and for pointed ones as they grow where it is cold.
const ROUND = array<vec2<f32>, 6>(
    vec2(0.0, 0.16),
    vec2(0.24, 0.14),
    vec2(0.28, 0.8),
    vec2(0.55, 1.0),
    vec2(0.84, 0.62),
    vec2(1.0, 0.0),
);
const POINTED = array<vec2<f32>, 6>(
    vec2(0.0, 0.14),
    vec2(0.12, 0.12),
    vec2(0.14, 1.0),
    vec2(0.42, 0.66),
    vec2(0.72, 0.34),
    vec2(1.0, 0.0),
);

const TRUNK: vec3<f32> = vec3(0.09, 0.06, 0.04);

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) up: vec3<f32>,
    @location(2) color: vec3<f32>,
}

@vertex
fn vertex(
    @builtin(instance_index) instance: u32,
    @location(0) place: vec3<f32>,
    @location(1) direction: vec3<f32>,
) -> VertexOutput {
    // Where nothing is drawn.
    var out: VertexOutput;
    out.position = vec4(2.0, 2.0, 2.0, 1.0);
    out.world = vec3(0.0);
    out.up = vec3(0.0, 1.0, 0.0);
    out.color = vec3(0.0);
    if is_topographic() {
        // They would hide the lines.
        return out;
    }

    // Every place on the map has its own numbers, whichever tile it is on.
    let half_map = look.size / 2.0;
    let corner = (get_world_from_local(instance) * vec4(place.x, 0.0, place.z, 1.0)).xz + half_map;
    let number = vec2<i32>(round(corner * PER_PIXEL));
    let chances = vec4(
        random(number),
        random(number + vec2(7919, 104)),
        random(number + vec2(31, 6151)),
        random(number + vec2(4027, 2903)),
    );
    let spot = (vec2<f32>(number) + 0.5 + 0.8 * (chances.xy - 0.5)) / PER_PIXEL;
    if any(spot >= look.size) {
        return out;
    }

    let eye = view.world_position + vec3(half_map.x, 0.0, half_map.y);
    let distance = distance(eye, vec3(spot.x, 0.0, spot.y));
    let thinning = smoothstep(THINNING, SPARSE, distance);
    let stays = (number.x & 1) == 0 && (number.y & 1) == 0;
    var size = select(1.0 - thinning, 1.0 + 0.75 * thinning, stays);

    // Trees get smaller toward the edge of the forest, which isn't as straight as the pixels.
    let cover = cover_near(spot, 0.0);
    size *= smoothstep(0.0, 0.35, cover.b - 0.25 - 0.35 * chances.z);
    let is_land = code_at(vec2<i32>(floor(spot))) >= (1u << HEIGHT_BITS);
    if size <= 0.0 || !is_land || inside_fresh(spot) > -0.4 || distance > FADE_TO {
        return out;
    }

    let weather = weather_in(cover_near(spot, 1.5), 60.0 * (chances.w - 0.5));
    let is_pointed = chances.w < 0.22 + 0.9 * weather.tundra - 0.2 * weather.steppe;
    let ring = i32(place.y);
    let profile = select(ROUND[ring], POINTED[ring], is_pointed);
    // Height and width.
    var shape = select(vec2(0.72, 0.36), vec2(1.05, 0.27), is_pointed);
    shape *= mix(vec2(1.0), vec2(0.62, 0.85), weather.steppe);
    shape *= size * (0.72 + 0.56 * chances.z);
    shape.x *= 1.0 - smoothstep(FADE_FROM, FADE_TO, distance);

    // The wind moves the tops a little.
    let sway = 0.03 * profile.x * profile.x
        * sin(globals.time * vec2(1.1, 0.9) + 0.4 * spot.x + 6.0 * chances.xy);
    let around = direction.xz * profile.y * shape.y + sway * shape.x;
    let height = height_at(spot) + profile.x * shape.x - 0.02;
    out.world = vec3(spot.x + around.x - half_map.x, height, spot.y + around.y - half_map.y);
    out.position = position_world_to_clip(out.world);

    let round_up = vec3(direction.x * profile.y, 1.9 * (profile.x - 0.5), direction.z * profile.y);
    let pointed_up = vec3(direction.x, 0.55, direction.z);
    out.up = normalize(select(round_up, pointed_up, is_pointed) + vec3(0.0, 0.15, 0.0));

    // No two trees have exactly the same color, and neither have groups of them.
    let group = noise(spot * 0.13).x;
    // From afar, that is also what is in the shade between them, so they are lighter themselves.
    var color = 1.85 * forest_color(weather);
    color *= 1.0 + 0.5 * (chances.x - 0.5) + 0.15 * group;
    color *= mix(vec3(1.0), vec3(1.25, 1.08, 0.75), 0.6 * chances.y * (1.0 - weather.tundra));
    color *= select(1.0, 0.8, is_pointed);
    // Little light gets down between the trees.
    color *= mix(0.5, 1.12, profile.x);
    let snow = weather.snow * mix(0.1, 0.85, smoothstep(0.15, 0.9, profile.x)) * (0.7 + 0.5 * chances.z);
    color = mix(color, look.snow, min(snow, 0.9));
    let region = region_at(spot);
    color = with_region_color(select(color, TRUNK, ring < 2), region);
    // From afar, they get as much of the color of their owner as the ground. From close up it is
    // less, so that they stay green.
    let footprint = 2.0 * distance / (view.clip_from_view[1][1] * view.viewport.w);
    let owned = with_owner(color, spot, owner_of(region), footprint);
    color = mix(color, owned, mix(0.4, 1.0, smoothstep(THINNING, FADE_FROM, distance)));
    out.color = tree_with_shot(tree_with_range(with_glow(color, spot), spot), spot);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let way = in.world - view.world_position;
    let up = normalize(in.up);
    let color = in.color * light_on(up, sunlight_at(in.world, up, in.position.xy));
    return vec4(through_air(color, way, look.sun, look.air), 1.0);
}
