//! The land as on a topographic map: in shades of gray, with lines along which the ground has the
//! same height.
//!
//! `contours.rs` finds the same lines, to put numbers on them. Whatever changes about where they
//! are has to change there as well.

import package::land::{look, HEIGHT_BITS, code_at, height_in, inside_fresh, light_on};

/// How bright land is by the sea, and from the snow line on. `topography.rs` has the same numbers.
/// Water is darker than any land.
const LOW: f32 = 0.42;
const HIGH: f32 = 0.9;

/// How much light and shade there is on slopes, compared to the usual look. `topography.rs` has the
/// same number.
const RELIEF: f32 = 0.45;

/// Every fifth line is a thick one. From close up, there are four thin ones between two others.
const GROUP: f32 = 5.0;

/// How many pixels of the window apart lines have to be in some area to show at all, and to be as
/// strong as they get. From afar, there would be nothing but lines otherwise.
const HIDDEN: f32 = 2.0;
const CLEAR: f32 = 5.0;

/// How far such an area reaches, in map pixels, and how far away the places are that say how steep
/// it is there.
const AREA: i32 = 12;
const NEXT: i32 = 2;

/// How many pixels of the window the smallest hills measure that lines go around. With all of them,
/// there would be more specks than lines from afar.
const SMALLEST: f32 = 2.0;

/// Whether this is what the land has to look like.
fn is_topographic() -> bool {
    return look.contours > 0.0;
}

/// How much three places in a row count, so that the average of them changes smoothly. `share` is
/// how far it is from the one in the middle, from -0.5 to 0.5.
fn weights_at(share: vec2<f32>) -> array<vec2<f32>, 3> {
    return array<vec2<f32>, 3>(
        0.5 * (0.5 - share) * (0.5 - share),
        0.75 - share * share,
        0.5 * (0.5 + share) * (0.5 + share),
    );
}

/// The height around a map position, how steeply it rises to the east and to the south, and how
/// much of what is there is land. All of this changes smoothly. It is made from pixels that are
/// `cell` map pixels apart.
fn ground_in(position: vec2<f32>, cell: i32) -> vec4<f32> {
    let place = position / f32(cell);
    let share = fract(place) - 0.5;
    let first = (vec2<i32>(floor(place)) - 1) * cell + cell / 2;
    let weights = weights_at(share);
    let changes = array<vec2<f32>, 3>(share - 0.5, -2.0 * share, share + 0.5);
    var sum = vec4(0.0);
    for (var y = 0; y < 3; y++) {
        for (var x = 0; x < 3; x++) {
            let code = code_at(first + vec2(x, y) * cell);
            let height = height_in(code);
            let weight = weights[x].x * weights[y].y;
            sum += vec4(
                height * weight,
                height * changes[x].x * weights[y].y / f32(cell),
                height * weights[x].x * changes[y].y / f32(cell),
                select(0.0, weight, code >= (1u << HEIGHT_BITS)),
            );
        }
    }
    return sum;
}

/// The same, without anything that is smaller than some number of map pixels.
fn ground_at(position: vec2<f32>, size: f32) -> vec4<f32> {
    let level = clamp(log2(max(size, 1.0)), 0.0, 6.0);
    let cell = 1 << u32(level);
    let ground = ground_in(position, cell);
    if fract(level) <= 0.0 {
        return ground;
    }
    return mix(ground, ground_in(position, 2 * cell), fract(level));
}

/// How steep the ground is on average in the area around a map position.
fn steepness_around(position: vec2<f32>) -> f32 {
    let place = position / f32(AREA);
    let share = fract(place) - 0.5;
    let first = (vec2<i32>(floor(place)) - 1) * AREA + AREA / 2;
    let weights = weights_at(share);
    var sum = 0.0;
    for (var y = 0; y < 3; y++) {
        for (var x = 0; x < 3; x++) {
            let pixel = first + vec2(x, y) * AREA;
            let height = height_in(code_at(pixel));
            let east = height_in(code_at(pixel + vec2(NEXT, 0))) - height;
            let south = height_in(code_at(pixel + vec2(0, NEXT))) - height;
            sum += length(vec2(east, south)) / f32(NEXT) * weights[x].x * weights[y].y;
        }
    }
    return sum;
}

/// How much of what a pixel of the window covers is a lake or river. `steps` says how the position
/// changes to the next pixels.
fn fresh_share(position: vec2<f32>, footprint: f32, steps: mat2x2<f32>) -> f32 {
    let count = i32(clamp(ceil(footprint), 1.0, 4.0));
    let size = max(footprint / f32(count), 0.03);
    var sum = 0.0;
    for (var index = 0; index < count * count; index++) {
        let offset = (vec2(f32(index % count), f32(index / count)) + 0.5) / f32(count) - 0.5;
        sum += clamp(inside_fresh(position + steps * offset) / size + 0.5, 0.0, 1.0);
    }
    return sum / f32(count * count);
}

/// How much of a line there is where the height is a multiple of `interval`, up to 1. `rise` is
/// how much higher or lower the next pixel of the window is, and `usual_rise` the same for the area
/// around it. `half` is half of how wide the line is, in pixels of the window.
fn line_at(height: f32, interval: f32, rise: f32, usual_rise: f32, half: f32) -> f32 {
    let away = abs(fract(height / interval + 0.5) - 0.5) * interval / rise;
    let line = 1.0 - smoothstep(half - 0.5, half + 0.5, away);
    let apart = interval / vec2(usual_rise, rise) / look.window_scale;
    // On cliffs, one can't tell them apart.
    return line * smoothstep(HIDDEN, CLEAR, apart.x) * smoothstep(0.5, 2.0, apart.y);
}

/// The color of a place, and how much of it is water. That isn't gray yet, but `through_air` turns
/// everything gray. `footprint` is how many map pixels there are in a pixel of the window.
fn on_topographic_map(position: vec2<f32>, footprint: f32, steps: mat2x2<f32>) -> vec4<f32> {
    let ground = ground_at(position, SMALLEST * footprint);
    let slope = ground.yz;
    let share = clamp(ground.x / look.snow_line, 0.0, 1.0);
    let light = light_on(normalize(vec3(-slope.x, 1.0, -slope.y)), 1.0);
    var land = mix(LOW, HIGH, pow(share, 0.6)) * mix(1.0, light, RELIEF);

    // Heights only come in steps, and flat land mustn't be exactly as high as a line.
    let height = ground.x + 0.5 * look.step_height;
    let rise = max(length(slope * steps), 1e-6);
    let usual_rise = max(steepness_around(position) * footprint, 1e-6);
    let wide = 0.5 * look.window_scale;
    let thin = 0.5 * line_at(height, look.contours / GROUP, rise, usual_rise, wide);
    let usual = 0.75 * line_at(height, look.contours, rise, usual_rise, 1.2 * wide);
    let thick = 0.92 * line_at(height, look.contours * GROUP, rise, usual_rise, 2.0 * wide);
    land *= 1.0 - max(max(thin, usual), thick);

    let edge = clamp(0.6 * footprint, 0.01, 0.5);
    let is_land = smoothstep(0.5 - edge, 0.5 + edge, ground_at(position, footprint).w);
    let water = 1.0 - is_land * (1.0 - fresh_share(position, footprint, steps));
    return vec4(mix(vec3(land), look.deep, water), water);
}
