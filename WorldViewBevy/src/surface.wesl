//! The ground and the water of the map. The mesh is flat until it gets its heights in here.
//!
//! Far away, the colors come from the picture of the map. That has light and shade in it
//! already. From close up it would be a blur, so there the colors are worked out for each
//! pixel in the window, from what the ground around it is made of.

import bevy_pbr::render::mesh_functions::get_world_from_local;
import bevy_pbr::render::mesh_view_bindings::{view, globals};
import bevy_pbr::render::view_transformations::position_world_to_clip;
import package::air::{through_air, mirror};
import package::land::{
    look, colors, colors_sampler, HEIGHT_BITS, code_at, height_at, slope_at, inside_fresh,
    inside_desert, cover_near, weather_in, forest_color, light_on,
};
import package::noise::{noise, detail, visible, waves};
import package::range::{reached_at, with_range};
import package::regions::with_regions;
import package::sunlight::sunlight_at;
import package::topography::{is_topographic, on_topographic_map};

/// How many squares a tile has from one side to the other. `surface.rs` has the same number.
const SQUARES: f32 = 32.0;

/// How far away the smallest squares are used, in map pixels. `surface.rs` has the same number.
const NEAR: f32 = 200.0;

/// From which share of that distance on they start to turn into larger ones.
const CHANGING: f32 = 0.75;

/// How far the walls at the edges of the map go down below the sea.
const WALL: f32 = 0.2;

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

// The same as `BARE` in `picture.rs`.
const BARE_FROM: f32 = 1.2;
const BARE_TO: f32 = 2.0;

// From which distance on there are fewer and fewer trees, and where there are none left.
// `trees.wesl` has the same numbers.
const FADE_FROM: f32 = 300.0;
const FADE_TO: f32 = 440.0;

/// How far the shadows of trees reach.
const SHADOWS: f32 = 0.7;

/// How much of the ground forests hide from afar, as in `picture.rs`.
const CANOPY: f32 = 0.94;

/// The color of the ground from close up, and how much of it is water. `footprint` is how many
/// map pixels there are in a pixel of the window, and `distance` how far the eye is away.
fn close_up(position: vec2<f32>, height: f32, footprint: f32, distance: f32) -> vec4<f32> {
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

    // What the weather is like changes slowly, but not in straight lines.
    let weather = weather_in(cover_near(position + 2.0 * bend, 1.5), 45.0 * patches + 30.0 * rough.x + 25.0 * fine.x);
    let woods = smoothstep(0.35, 0.65, cover_near(position + bend, 0.0).b);

    // Lush and dry grass, in patches of all sizes. Close to a river, it is lush.
    let damp = smoothstep(-6.0, -0.5, inside);
    let dry = 0.9 * patches + 0.5 * rough.x + 0.35 * fine.x - 0.35 * damp;
    let grass = mix(look.lowland, look.steppe, weather.steppe);
    var color = grass * (1.0 + vec3(0.42, 0.2, 0.08) * dry);
    let sand = look.desert * (1.0 + 0.1 * patches + 0.06 * rough.x + 0.05 * fine.x);
    color = mix(color, sand, weather.desert);
    let moss = look.tundra * (1.0 + 0.25 * patches + 0.3 * rough.x + 0.3 * fine.x);
    color = mix(color, moss, weather.tundra);
    var scrub = mix(look.hills, look.steppe, 0.5 * weather.steppe);
    scrub = mix(scrub, look.desert_hills, weather.desert);
    scrub = mix(scrub, look.tundra, 0.6 * weather.tundra);
    scrub *= 1.0 + 0.2 * patches + 0.25 * rough.x + 0.25 * fine.x;
    color = mix(color, scrub, hills);
    // Strips of sand along the water, as far as there is flat land.
    let beach = (1.0 - smoothstep(0.55, 0.85, cover.land)) * (1.0 - hills);
    let bank = 0.6 * smoothstep(-0.5, -0.05, inside) * (1.0 - hills);
    color = mix(color, look.hills * vec3(1.45, 1.4, 1.35), 0.7 * max(beach, bank));
    // The rock in deserts has layers.
    let layers = sin(height * 2.6 + 3.0 * rough.x + 5.0 * patches) * visible(0.8, footprint);
    var rock = mix(look.mountains, look.desert_rock * (1.0 + 0.1 * layers), weather.desert);
    rock *= 1.0 + 0.35 * rough.x + 0.12 * patches + 0.3 * fine.x;
    color = mix(color, rock, mountains);

    let bumps = rough.yz * mix(mix(0.03, 0.09, hills), 0.25, mountains)
        + fine.yz * mix(mix(0.008, 0.012, hills), 0.03, mountains);
    // The wind piles sand up into dunes.
    let dune = noise(position * vec2(0.5, 0.15) + 1.5 * patches);
    let dunes = weather.desert * (1.0 - hills) * visible(0.5, footprint);
    // Far away there are only the tops of the trees, without the trees themselves.
    let fading = smoothstep(FADE_FROM, FADE_TO, distance);
    let tops = detail(position + 5.9, 1.7, footprint);
    let slope = slope_at(position) + bumps * (1.0 - 0.6 * max(weather.snow, dunes))
        + dune.yz * vec2(0.5, 0.15) * 0.5 * dunes
        + tops.yz * 0.22 * woods;
    // There is no hold for snow where it is too steep.
    let bare = smoothstep(BARE_FROM, BARE_TO, length(slope));
    // In cold regions, the snow line is further down, and in deserts further up.
    let line = height / look.snow_line + 1.1 * weather.tundra - 0.35 * weather.desert;
    let peaks = smoothstep(0.9, 1.1, line + 0.12 * rough.x) * mountains;
    let snow = max(peaks, smoothstep(0.2, 0.8, weather.snow)) * (1.0 - bare);
    color = mix(color, mix(look.snow, look.snowy_hills, hills * (1.0 - mountains)), snow);
    // Under the trees, it is dark.
    let groups = noise(position * 0.55).x * visible(0.55, footprint);
    let canopy = 1.0 + 0.5 * tops.x + 0.35 * rough.x + 0.25 * groups;
    let trees = forest_color(weather) * mix(0.6 + 0.3 * rough.x, canopy, fading);
    color = mix(color, trees, woods * mix(0.85 - 0.45 * weather.snow, CANOPY - 0.2 * weather.snow, fading));
    let shaded = cover_near(position + SHADOWS * normalize(look.sun.xz), 0.0).b * (1.0 - woods);
    color *= 1.0 - 0.4 * shaded * (1.0 - fading);
    color *= light_on(normalize(vec3(-slope.x, 1.0, -slope.y)), 1.0);

    // Shallow water gets deeper toward the open sea.
    let shallow = smoothstep(0.15, 0.85, cover.shallow / max(1.0 - cover.land, 1e-3));
    let swell = detail(position + vec2(globals.time * 0.12, globals.time * 0.07), 0.35, footprint);
    var water = mix(look.deep, look.shallow, shallow) * (1.0 + 0.1 * swell.x);
    let mouth = smoothstep(-1.5, 0.0, inside);
    let foam = smoothstep(0.32, 0.5, cover.land + 0.1 * swell.x) * visible(1.0, footprint)
        * (1.0 - mouth);
    water = mix(water, vec3(0.75, 0.85, 0.88), 0.35 * foam);

    var fresh = mix(look.fresh, look.deep_fresh, clamp(inside / look.deep_from, 0.0, 1.0));
    fresh *= 1.0 + 0.1 * swell.x;
    // It is frozen where there is always snow.
    let ice = 0.85 * smoothstep(0.35, 0.65, weather.snow + 0.2 * rough.x);
    fresh = mix(fresh, look.snowy_hills * vec3(0.72, 0.83, 0.92) * (1.0 + 0.2 * patches), ice);
    let shore = clamp(footprint * 0.6, 0.02, 0.5);
    let fresh_share = smoothstep(-shore, shore, inside);
    let land_share = smoothstep(0.5 - edge, 0.5 + edge, cover.land);
    let dry_share = land_share * (1.0 - fresh_share * (1.0 - ice));
    return vec4(mix(water, mix(color, fresh, fresh_share), land_share), 1.0 - dry_share);
}

// The line around deserts: half of how wide it is at least, in map pixels and in pixels of the
// window, and how much of the ground it hides.
const BORDER: f32 = 0.22;
const BORDER_IN_WINDOW: f32 = 0.8;
const BORDER_SHARE: f32 = 0.55;

/// Makes it easier to see where deserts begin, with a thin dark line and some shade next to it.
fn with_border(color: vec3<f32>, position: vec2<f32>, footprint: f32) -> vec3<f32> {
    let desert = inside_desert(position, footprint);
    let inside = desert.x;
    // How much further inside the next pixels of the window are.
    let pixel = length(vec2(dot(desert.yz, dpdx(position)), dot(desert.yz, dpdy(position))));
    let width = max(BORDER, BORDER_IN_WINDOW * pixel);
    // From close up, a sharp line would look like a road.
    let softness = 1.0 - smoothstep(0.04, 0.3, footprint);
    let sharp = 1.0 - smoothstep(0.6 * width, 1.4 * width + 0.5 * pixel, abs(inside));
    let soft = 0.55 * (1.0 - smoothstep(0.0, 3.0 * width, abs(inside)));
    let line = mix(sharp, soft, softness);
    let shade = 0.2 * smoothstep(0.0, width, inside) * (1.0 - smoothstep(0.0, 9.0 * width, inside));
    return mix(color, look.desert_rock * vec3(0.42, 0.34, 0.3), max(BORDER_SHARE * line, shade));
}

/// How much darker the ground is in the shadows of models. Its colors are those in the sun.
fn shadow_on(in: VertexOutput, position: vec2<f32>, water: f32) -> f32 {
    let sunlight = sunlight_at(in.world, vec3(0.0, 1.0, 0.0), in.position.xy);
    if sunlight >= 1.0 {
        return 1.0;
    }
    let slope = slope_at(position);
    let up = normalize(vec3(-slope.x, 1.0, -slope.y));
    let share = light_on(up, sunlight) / light_on(up, 1.0);
    // Much of the light on water comes from below.
    return mix(share, 1.0, 0.5 * water);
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
    let steps = mat2x2(dpdx(position), dpdy(position));
    let there = reached_at(position);

    if is_topographic() {
        let ground = on_topographic_map(position, footprint, steps);
        var color = ground.rgb * shadow_on(in, position, ground.a);
        color = with_regions(color, position, footprint, steps);
        color = with_range(color, there);
        color = through_air(color, way, look.sun, look.air);
        return vec4(under_brush(color, position), 1.0);
    }

    let is_sea = code_at(vec2<i32>(floor(position))) < (1u << HEIGHT_BITS);
    // From too far away, the shores would flicker.
    let is_near = 1.0 - smoothstep(2.0, 6.0, footprint);
    let lake = clamp(inside_fresh(position) / max(footprint, 1.0) + 0.5, 0.0, 1.0) * is_near;
    let from_afar = textureSample(colors, colors_sampler, position / look.size).rgb;
    var ground_color = vec4(from_afar, select(lake, 1.0, is_sea));
    let closeness = 1.0 - smoothstep(0.8, 1.6, footprint);
    if closeness > 0.0 {
        let near = close_up(position, in.world.y, footprint, length(way));
        ground_color = mix(ground_color, near, closeness);
    }
    let bordered = with_border(ground_color.rgb, position, footprint);
    var color = mix(bordered, ground_color.rgb, ground_color.a);
    color *= shadow_on(in, position, ground_color.a);
    if ground_color.a > 0.0 {
        let up = waves(in.world.xz, footprint, globals.time);
        color = mix(color, mirror(color, way, up, look.sun, look.air), ground_color.a);
    }
    color = with_regions(color, position, footprint, steps);
    color = with_range(color, there);
    color = through_air(color, way, look.sun, look.air);
    return vec4(under_brush(color, position), 1.0);
}
