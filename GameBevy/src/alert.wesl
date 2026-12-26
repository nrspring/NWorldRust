// A red triangle with an exclamation mark that spins around its upright axis. It is a solid thing,
// and every pixel follows a line of sight until it gets there.
//
// Its middle is the origin, and lengths are such that it reaches about 1 up from there.

import bevy_render::globals::Globals;
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

@group(0) @binding(1) var<uniform> globals: Globals;
@group(1) @binding(0) var<uniform> color: vec4<f32>;

const TAU: f32 = 6.2831853;

// How long a full turn takes, in seconds. The time starts again every hour, so this has to be a
// part of that. Both sides look the same.
const PERIOD: f32 = 3.0;

// How far above it the player seems to be, as an angle.
const ABOVE: f32 = 0.2;

// How much of it there is to see to each side, and how far up the middle of that is.
const REACH: f32 = 1.2;
const MIDDLE: f32 = 0.2;

// Half of a side of the triangle between the round corners, and how round those are.
const HALF_SIDE: f32 = 0.7;
const ROUND: f32 = 0.18;
// Half of how thick it is, and how round its edges are.
const HALF_DEPTH: f32 = 0.13;
const EDGE: f32 = 0.06;

const STEPS: i32 = 40;
const FAR: f32 = 3.0;
// There are this many lines of sight next to each other for each pixel, and as many below that.
const SAMPLES: i32 = 3;

// To the light, from the upper left in front of it.
const LIGHT: vec3<f32> = vec3<f32>(-0.36, 0.56, 0.75);

fn triangle(place: vec2<f32>) -> f32 {
    let root = sqrt(3.0);
    var at = vec2<f32>(abs(place.x) - HALF_SIDE, place.y + HALF_SIDE / root);
    if at.x + root * at.y > 0.0 {
        at = vec2<f32>(at.x - root * at.y, -root * at.x - at.y) / 2.0;
    }
    at.x -= clamp(at.x, -2.0 * HALF_SIDE, 0.0);
    return -length(at) * sign(at.y) - ROUND;
}

// How far it is to the surface.
fn solid(place: vec3<f32>) -> f32 {
    let out = vec2<f32>(triangle(place.xy), abs(place.z) - HALF_DEPTH) + EDGE;
    return min(max(out.x, out.y), 0.0) + length(max(out, vec2<f32>(0.0))) - EDGE;
}

// The exclamation mark: a bar that is wider at the top, and a dot.
fn mark(place: vec2<f32>) -> f32 {
    let dot_below = length(place - vec2<f32>(0.0, -0.3)) - 0.115;
    let share = clamp((place.y - 0.03) / 0.42, 0.0, 1.0);
    let bar = length(place - vec2<f32>(0.0, 0.03 + share * 0.42)) - mix(0.075, 0.12, share);
    return min(dot_below, bar);
}

fn facing(place: vec3<f32>) -> vec3<f32> {
    let step = vec2<f32>(0.004, -0.004);
    return normalize(
        step.xyy * solid(place + step.xyy) + step.yyx * solid(place + step.yyx)
            + step.yxy * solid(place + step.yxy) + step.xxx * solid(place + step.xxx)
    );
}

fn lit(place: vec3<f32>, light: vec3<f32>, eye: vec3<f32>) -> vec3<f32> {
    let front = facing(place);
    let is_marked = abs(front.z) > 0.8 && mark(place.xy) < 0.0;
    let own = select(color.rgb, vec3<f32>(1.0), is_marked);
    let shine = pow(max(dot(front, normalize(light + eye)), 0.0), 30.0);
    return own * (0.42 + 0.68 * max(dot(front, light), 0.0)) + 0.25 * shine;
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    // From how the player sees it to how it was made.
    let turn = fract(globals.time / PERIOD) * TAU;
    let spin = mat3x3<f32>(
        cos(turn), 0.0, sin(turn),
        0.0, 1.0, 0.0,
        -sin(turn), 0.0, cos(turn),
    );
    let lean = mat3x3<f32>(
        1.0, 0.0, 0.0,
        0.0, cos(ABOVE), -sin(ABOVE),
        0.0, sin(ABOVE), cos(ABOVE),
    );
    let back = spin * lean;
    let eye = back * vec3<f32>(0.0, 0.0, 1.0);
    let light = back * normalize(LIGHT);

    let pixel = 1.0 / in.size;
    var sum = vec3<f32>(0.0);
    var hits = 0.0;
    var nearest = FAR;
    for (var sample = 0; sample < SAMPLES * SAMPLES; sample++) {
        let part = vec2<f32>(f32(sample % SAMPLES), f32(sample / SAMPLES)) + 0.5;
        let uv = in.uv + (part / f32(SAMPLES) - 0.5) * pixel;
        let seen = (2.0 * uv - 1.0) * vec2<f32>(REACH, -REACH) + vec2<f32>(0.0, MIDDLE);
        let start = back * vec3<f32>(seen, FAR / 2.0);
        var way = 0.0;
        for (var step = 0; step < STEPS && way < FAR; step++) {
            let place = start - way * eye;
            let distance = solid(place);
            nearest = min(nearest, distance);
            if distance < 0.002 {
                sum += lit(place, light, eye);
                hits += 1.0;
                break;
            }
            way += distance;
        }
    }

    // Around it, there is a shadow, so that it stands out from what is behind it.
    let covered = hits / f32(SAMPLES * SAMPLES);
    let shadow = 0.45 * exp(-9.0 * max(nearest, 0.0));
    let alpha = covered + (1.0 - covered) * shadow;
    return vec4<f32>(sum / f32(SAMPLES * SAMPLES) / max(alpha, 0.001), alpha);
}
