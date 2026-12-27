//! Roads and paths. `road_ground.rs` says how their meshes are made.

import bevy_pbr::render::mesh_functions::get_world_from_local;
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::position_world_to_clip;
import package::air::through_air;
import package::drape::{drawn_height, toward};
import package::land::{look, slope_at, cover_near, weather_in, light_on};
import package::noise::{detail, noise, visible};
import package::range::{reached_at, with_range};
import package::sunlight::sunlight_at;

/// Half of how wide paths and roads are, and how far they reach beyond their edges.
/// `road_ground.rs` has the same numbers.
const PATH: f32 = 0.15;
const ROAD: f32 = 0.24;
const SOFT: f32 = 0.16;

/// Half of how wide they are in the window at least, so that they can be seen from afar. In
/// window pixels. They also get a dark outline then.
const PATH_IN_WINDOW: f32 = 0.7;
const ROAD_IN_WINDOW: f32 = 1.2;
const OUTLINE: f32 = 0.9;

/// What a road looks like, as in `road_ground.rs`.
const PLANNED: u32 = 2u;
const CROSSED: u32 = 3u;

/// How worn a road can be at most, as in `roads.rs`.
const MOST_WORN: f32 = 10.0;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world: vec3<f32>,
    /// How far it is from the middle of the road, and how far beyond its end.
    @location(1) aside: vec2<f32>,
    /// Half of how wide it is drawn.
    @location(2) half: f32,
    @location(3) @interpolate(flat) finish: u32,
    @location(4) @interpolate(flat) is_paved: f32,
    @location(5) @interpolate(flat) is_bridge: f32,
    /// How large a pixel of the window is there, in map pixels.
    @location(6) pixel: f32,
    /// From 0 for a new road to 1 for one that is of no use anymore.
    @location(7) @interpolate(flat) wear: f32,
}

@vertex
fn vertex(
    @builtin(instance_index) instance: u32,
    @location(0) corner: vec3<f32>,
    @location(2) aside: vec2<f32>,
    @location(3) normal: vec2<f32>,
) -> VertexOutput {
    let code = u32(corner.y + 0.5);
    let is_paved = (code & 4u) != 0u;
    let half_map = look.size / 2.0;
    let place = get_world_from_local(instance)[3].xz + corner.xz;

    let away = distance(view.world_position, vec3(place.x, 0.0, place.y));
    let pixel = 2.0 * away * look.window_scale / (view.clip_from_view[1][1] * view.viewport.w);
    let half = select(PATH, ROAD, is_paved);
    let is_new = (code & 3u) >= PLANNED;
    let least = select(PATH_IN_WINDOW, ROAD_IN_WINDOW, is_paved || is_new);
    let drawn = max(half, pixel * least);
    let wider = (drawn + max(SOFT, (OUTLINE + 0.7) * pixel)) / (half + SOFT);
    let ahead = vec2(normal.y, -normal.x);
    let wide = place + (wider - 1.0) * (aside.x * normal + aside.y * ahead);

    let eye = view.world_position + vec3(half_map.x, 0.0, half_map.y);
    var out: VertexOutput;
    out.world = vec3(wide.x, drawn_height(wide + half_map, eye), wide.y);
    out.aside = wider * aside;
    out.half = drawn;
    out.finish = code & 3u;
    out.is_paved = f32(is_paved);
    out.is_bridge = f32((code & 8u) != 0u);
    out.wear = f32(code >> 4u) / MOST_WORN;
    out.pixel = pixel;
    out.position = position_world_to_clip(toward(view.world_position, out.world));
    return out;
}

const EARTH: vec3<f32> = vec3(0.39, 0.285, 0.165);
const STEPPE_EARTH: vec3<f32> = vec3(0.27, 0.18, 0.095);
const DRY_EARTH: vec3<f32> = vec3(0.42, 0.275, 0.14);
const STONES: vec3<f32> = vec3(0.265, 0.24, 0.205);
const DRY_STONES: vec3<f32> = vec3(0.43, 0.34, 0.23);
const FAR_PATH: vec3<f32> = vec3(0.6, 0.41, 0.2);
const FAR_ROAD: vec3<f32> = vec3(0.86, 0.8, 0.68);
const FAR_EDGE: vec3<f32> = vec3(0.07, 0.045, 0.025);
const FAR_WORN: vec3<f32> = vec3(0.3, 0.27, 0.2);
const NEW: vec3<f32> = vec3(1.0, 0.66, 0.12);
const WRONG: vec3<f32> = vec3(0.8, 0.07, 0.04);

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let position = in.world.xz + look.size / 2.0;
    let footprint = max(length(dpdx(position)), length(dpdy(position)));
    let there = reached_at(position);
    let way = in.world - view.world_position;
    let weather = weather_in(cover_near(position, 1.5), 0.0);
    let wide = detail(position + 23.9, 0.7, footprint);
    let fine = detail(position + 3.1, 6.0, footprint);

    let away = length(in.aside);
    let beyond = away - in.half;
    let is_new = in.finish >= PLANNED;
    // From close up, the edge of a path is ragged, and that of a road has a border of stones.
    let ragged = beyond + mix(0.075, 0.03, in.is_paved) * wide.x + 0.04 * fine.x;
    let edge = max(mix(0.06, 0.025, in.is_paved), 0.6 * footprint);
    let shape = 1.0 - smoothstep(-edge, edge, select(ragged, beyond, is_new));
    // The bridge itself is too small to be seen from afar.
    let seen = mix(1.0, smoothstep(0.22, 0.4, footprint), in.is_bridge);
    if is_new {
        let color = select(NEW, WRONG, in.finish == CROSSED);
        return vec4(through_air(color, way, look.sun, look.air), 0.85 * shape * seen);
    }

    let near = visible(5.0, footprint);
    var path = mix(mix(EARTH, STEPPE_EARTH, weather.steppe), DRY_EARTH, weather.desert);
    path *= 1.0 + 0.35 * fine.x + 0.25 * wide.x;
    // The wheels of carts keep the grass away, but it grows between them.
    let track = 1.0 - smoothstep(0.012, 0.045, abs(away - 0.07));
    path *= 1.0 - 0.22 * track * near;
    var grass = mix(look.lowland, look.steppe, weather.steppe);
    grass = mix(grass, look.tundra, weather.tundra) * (0.85 + 0.3 * fine.x);
    let strip = (1.0 - smoothstep(0.01, 0.045, away + 0.05 * wide.x)) * near;
    path = mix(path, grass, 0.55 * strip * (1.0 - weather.desert));

    var road = mix(STONES, DRY_STONES, weather.desert) * (1.0 + 0.45 * fine.x + 0.14 * wide.x);
    let worn = 1.0 - smoothstep(0.015, 0.05, abs(away - 0.08));
    road *= 1.0 - 0.12 * worn * near;
    let border = smoothstep(0.045, 0.03, abs(beyond + 0.035)) * near;
    road *= 1.0 + 0.3 * border;

    // When it gets old, grass grows on it, and at last the land comes through.
    path = mix(path, grass, 0.6 * in.wear);
    road = mix(road, grass, 0.45 * in.wear);
    let patches = 0.5 + detail(position + 71.7, 1.6, footprint).x + 0.25 * fine.x;
    let lost = smoothstep(-0.12, 0.12, 0.62 * in.wear * in.wear - patches);

    var color = mix(path, road, in.is_paved);
    let snow = weather.snow * mix(0.5, 0.3, in.is_paved);
    color = mix(color, look.snow * (1.0 + 0.1 * fine.x), snow);

    let slope = slope_at(position);
    let up = normalize(vec3(-slope.x, 1.0, -slope.y) - 0.02 * vec3(fine.y, 0.0, fine.z));
    color *= light_on(up, sunlight_at(in.world, vec3(0.0, 1.0, 0.0), in.position.xy));

    // From afar, it is only a line, as on a map.
    let far = smoothstep(0.07, 0.22, in.pixel);
    let inside = 1.0 - smoothstep(-0.5, 0.5, beyond / in.pixel);
    let outline = 1.0 - smoothstep(-0.5, 0.5, beyond / in.pixel - OUTLINE);
    // Its color fades, and there are gaps in it once nobody can use it anymore.
    let fresh = mix(FAR_PATH, FAR_ROAD, in.is_paved);
    let line = mix(FAR_EDGE, mix(fresh, FAR_WORN, 0.8 * in.wear), inside);
    let gaps = smoothstep(-0.1, 0.1, noise(position * 0.9 + 5.3).x) * step(1.0, in.wear);
    color = with_range(mix(color, line, far), there);
    color = through_air(color, way, look.sun, look.air);
    let near_amount = shape * mix(0.88, 0.96, in.is_paved) * (1.0 - 0.9 * lost);
    let far_amount = max(inside, 0.6 * outline) * (1.0 - 0.35 * in.wear) * (1.0 - 0.9 * gaps);
    return vec4(color, mix(near_amount, far_amount, far) * seen);
}
