//! What the pictures of the map say about the land. Everything that is drawn on the map uses it.

import package::air::Air;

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
    /// What the weather gives to the land.
    steppe: vec3<f32>,
    desert: vec3<f32>,
    desert_hills: vec3<f32>,
    desert_rock: vec3<f32>,
    tundra: vec3<f32>,
    snowy_hills: vec3<f32>,
    forest: vec3<f32>,
    dry_forest: vec3<f32>,
    cold_forest: vec3<f32>,
    /// The colors that stand for the minerals.
    minerals: array<vec4<f32>, 4>,
    /// How many pixels of the screen there are for one pixel of the window.
    window_scale: f32,
    /// How much the lines between regions hide. That is 0 if there is nothing to see of them.
    region_borders: f32,
    /// The number of the region that stands out, or 0.
    marked_region: u32,
    /// The number of the region that somebody could get now, or 0, and their color.
    offered_region: u32,
    offer_color: vec3<f32>,
    /// The colors of the kinds of regions, and how much they hide.
    region_colors: array<vec4<f32>, 4>,
    /// How wide the regions of each kind are on average, in map pixels.
    region_widths: vec4<f32>,
    /// 1 if regions have the colors of their owners, and otherwise 0.
    region_owners: f32,
    /// How far apart the lines on a topographic map are in height, or 0 for the usual look.
    contours: f32,
    /// The part of the map that the picture of the range is for. Its size is 0 if there is nothing
    /// to show.
    range_corner: vec2<f32>,
    range_size: vec2<f32>,
    /// 1 if some of the map is in mist, and otherwise 0. The regions there have the number 0.
    has_mist: u32,
    /// From where somebody can shoot, and how far. That is 0 while there is nobody.
    shot_center: vec2<f32>,
    shot_reach: f32,
    shot_ahead: vec2<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage, read> look: Look;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var colors: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var colors_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var ground: texture_2d<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var shores: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var covers: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var regions: texture_2d<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var owners: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var range: texture_2d<f32>;

/// How many bits of a ground code are for the height. `picture.rs` has the same number.
const HEIGHT_BITS: u32 = 14u;

/// The number in the picture of the shores that stands for the shore itself, and how much higher
/// it is for every map pixel further into the water. `map.rs` has the same numbers.
const SHORE: f32 = 128.0;
const FRESH_PER_PIXEL: f32 = 16.0;

/// The number in the picture of the cover from which on there is a desert, as in `map.rs`.
const EXTREME: f32 = 128.0;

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

/// How far a map position is inside of a lake or river, in map pixels. On land, that is below 0.
fn inside_fresh(position: vec2<f32>) -> f32 {
    let value = textureSampleLevel(shores, colors_sampler, position / look.size, 0.0).r;
    return (value * 255.0 - SHORE) / FRESH_PER_PIXEL;
}

/// What the weather is like, as shares from 0 to 1. A desert is also a steppe, and where there is
/// always snow there is also tundra.
struct Weather {
    steppe: f32,
    desert: f32,
    tundra: f32,
    snow: f32,
}

/// What the picture says that `picture.rs` makes in `cover_rows`. The higher the level, the
/// wider is the area that this is the average of.
fn cover_near(position: vec2<f32>, level: f32) -> vec4<f32> {
    return textureSampleLevel(covers, colors_sampler, position / look.size, level);
}

/// `whim` moves the borders, as the noise that it is.
fn weather_in(cover: vec4<f32>, whim: f32) -> Weather {
    // The same steps as in `with_weather` in `picture.rs`. Where the weather is mild, it has to
    // stay that way.
    let bytes = cover.rg * 255.0;
    let change = whim * smoothstep(vec2(0.0), vec2(70.0), bytes);
    let first = smoothstep(vec2(0.0), vec2(115.0), bytes + change);
    // Deserts have a border line, and the sand must not get far from that.
    let last = smoothstep(vec2(108.0), vec2(148.0), bytes + change * vec2(0.25, 1.0));
    return Weather(first.x, last.x, first.y, last.y);
}

/// How far a map position is inside of a desert, in map pixels, and in y and z the direction that
/// leads further into it. Outside, the distance is below 0. It is only right close to the border.
/// `footprint` is how many map pixels there are in a pixel of the window.
fn inside_desert(position: vec2<f32>, footprint: f32) -> vec3<f32> {
    let level = max(1.5, log2(max(footprint, 1.0)) + 1.0);
    let step = exp2(level);
    let dryness = array<f32, 5>(
        cover_near(position, level).r,
        cover_near(position - vec2(step, 0.0), level).r,
        cover_near(position + vec2(step, 0.0), level).r,
        cover_near(position - vec2(0.0, step), level).r,
        cover_near(position + vec2(0.0, step), level).r,
    );
    let change = vec2(dryness[2] - dryness[1], dryness[4] - dryness[3]) / (2.0 * step);
    let steepness = max(length(change), 1e-4);
    return vec3(dryness[0] - EXTREME / 255.0, change) / steepness;
}

/// The color of a forest.
fn forest_color(weather: Weather) -> vec3<f32> {
    let color = mix(look.forest, look.dry_forest, weather.steppe);
    return mix(color, look.cold_forest, max(weather.tundra, weather.snow));
}

/// How bright something is that faces `up`, compared to flat ground in the sun. `sunlight` is how
/// much of the sun gets there.
fn light_on(up: vec3<f32>, sunlight: f32) -> f32 {
    return (look.shade + sunlight * max(dot(up, look.sun), 0.0)) / (look.shade + look.sun.y);
}

