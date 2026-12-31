// The pin over a building: a disc with a sign on it, and a point below that. It looks the same as
// the pins of deposits in `markers.wesl` of the view library. `pins.rs` has the size of its node.

import bevy_ui_render::ui_vertex_output::UiVertexOutput;

struct Pin {
    color: vec4<f32>,
    sign_color: vec4<f32>,
    // The number of the sign.
    sign: u32,
}

@group(1) @binding(0) var<uniform> pin: Pin;

// How far below the middle of the disc the tip is, how far around the disc something is drawn, and
// how far below the tip. All of that is in radii of the disc. `pins.rs` has the same numbers.
const TIP: f32 = 1.9;
const REACH: f32 = 1.35;
const BELOW: f32 = 0.2;

// How large the sign is, compared to the disc.
const SIGN: f32 = 0.66;

const INK: vec3<f32> = vec3<f32>(0.012, 0.016, 0.026);
const PAPER: vec3<f32> = vec3<f32>(0.85, 0.81, 0.72);

fn box(place: vec2<f32>, middle: vec2<f32>, half: vec2<f32>) -> f32 {
    let outside = abs(place - middle) - half;
    return max(outside.x, outside.y);
}

// A triangle that stands on its long side. `half` is half of that.
fn triangle(place: vec2<f32>, top: f32, bottom: f32, half: f32) -> f32 {
    let side = normalize(vec2<f32>(top - bottom, half));
    return max(dot(vec2<f32>(abs(place.x), place.y - top), side), bottom - place.y);
}

fn boulder(place: vec2<f32>) -> f32 {
    let right = dot(place, vec2<f32>(0.74, 0.67)) - 0.68;
    let left = dot(place, vec2<f32>(-0.56, 0.83)) - 0.6;
    let sides = max(place.x - 0.86, -place.x - 0.92);
    return max(max(max(right, left), sides), -place.y - 0.6);
}

fn drop(place: vec2<f32>) -> f32 {
    let belly = length(place - vec2<f32>(0.0, -0.28)) - 0.6;
    return min(belly, max(0.86 * abs(place.x) + 0.5 * (place.y - 0.95), -0.02 - place.y));
}

fn tree(place: vec2<f32>) -> f32 {
    let top = min(triangle(place, 1.0, 0.0, 0.56), triangle(place, 0.6, -0.6, 0.82));
    return min(top, box(place, vec2<f32>(0.0, -0.75), vec2<f32>(0.15, 0.22)));
}

// It points to the upper right.
fn sword(place: vec2<f32>) -> f32 {
    let along = vec2<f32>(place.x - place.y, place.x + place.y) * sqrt(0.5);
    let across = abs(along.x);
    let blade = max(across - 0.17, max(-along.y - 0.45, along.y + across - 1.05));
    let guard = box(along, vec2<f32>(0.0, -0.42), vec2<f32>(0.46, 0.13));
    let grip = box(along, vec2<f32>(0.0, -0.7), vec2<f32>(0.13, 0.3));
    return min(blade, min(guard, grip));
}

// It points up a little, and there is a gap between its wheel and its barrel.
fn cannon(place: vec2<f32>) -> f32 {
    let far = length(place - vec2<f32>(-0.18, -0.42));
    let wheel = min(abs(far - 0.38) - 0.12, far - 0.13);
    let offset = place - vec2<f32>(-0.05, 0.22);
    let along = vec2<f32>(0.94 * offset.x + 0.34 * offset.y, 0.94 * offset.y - 0.34 * offset.x);
    let barrel = box(along, vec2<f32>(0.18, 0.0), vec2<f32>(0.78, 0.2 - 0.05 * along.x));
    let breech = length(along + vec2<f32>(0.62, 0.0)) - 0.29;
    return min(wheel, max(min(barrel, breech), 0.6 - far));
}

fn keg(place: vec2<f32>) -> f32 {
    let body = max(abs(place.y) - 0.9, abs(place.x) + 0.24 * place.y * place.y - 0.76);
    return max(body, 0.08 - abs(abs(place.y) - 0.44));
}

fn anvil(place: vec2<f32>) -> f32 {
    let top = box(place, vec2<f32>(0.24, 0.38), vec2<f32>(0.64, 0.24));
    let horn = max(max(place.y - 0.62, place.x + 0.35),
        0.8 * (0.62 - place.y) - 0.6 * (place.x + 1.0));
    let waist = box(place, vec2<f32>(0.14, -0.1), vec2<f32>(0.3, 0.4));
    let foot = box(place, vec2<f32>(0.14, -0.6), vec2<f32>(0.64, 0.2));
    return min(min(top, horn), min(waist, foot));
}

fn horseshoe(place: vec2<f32>) -> f32 {
    let x = abs(place.x);
    let y = place.y - 0.18;
    // The two ends come closer together again.
    let end = max(abs(x - 0.58 - 0.18 * y) - 0.21, -y - 1.0);
    return select(end, abs(length(vec2<f32>(x, y)) - 0.58) - 0.21, y > 0.0);
}

fn anchor(place: vec2<f32>) -> f32 {
    let ring = abs(length(place - vec2<f32>(0.0, 0.72)) - 0.19) - 0.09;
    let shaft = box(place, vec2<f32>(0.0, -0.15), vec2<f32>(0.11, 0.7));
    let bar = box(place, vec2<f32>(0.0, 0.28), vec2<f32>(0.45, 0.1));
    let arms = max(abs(length(place - vec2<f32>(0.0, -0.18)) - 0.66) - 0.12, place.y + 0.3);
    let ends = triangle(vec2<f32>(abs(place.x) - 0.68, place.y), 0.12, -0.32, 0.3);
    return min(min(ring, shaft), min(min(bar, arms), ends));
}

fn tower(place: vec2<f32>) -> f32 {
    let gaps = max(abs(abs(place.x) - 0.3) - 0.13, 0.5 - place.y);
    let top = max(box(place, vec2<f32>(0.0, 0.52), vec2<f32>(0.74, 0.34)), -gaps);
    let middle = box(place, vec2<f32>(0.0, -0.2), vec2<f32>(0.5, 0.5));
    return min(min(top, middle), box(place, vec2<f32>(0.0, -0.72), vec2<f32>(0.74, 0.17)));
}

// How far a place is outside of the sign. All signs fit in a circle with a radius of about 1.
fn sign_at(place: vec2<f32>) -> f32 {
    switch pin.sign {
        case 0u: { return tree(place); }
        case 1u: { return boulder(place); }
        // An ingot.
        case 2u: { return max(abs(place.y) - 0.45, 0.9 * abs(place.x) + 0.43 * place.y - 0.66); }
        // A crystal.
        case 3u: { return 0.78 * abs(place.x) + 0.62 * abs(place.y) - 0.58; }
        case 4u: { return drop(place); }
        case 5u: { return sword(place); }
        case 6u: { return cannon(place); }
        case 7u: { return horseshoe(place); }
        case 8u: { return anchor(place); }
        case 10u: { return keg(place); }
        case 11u: { return anvil(place); }
        default: { return tower(place); }
    }
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    // From the middle of the disc, in radii of it, and up.
    let place = vec2<f32>(2.0 * in.uv.x - 1.0, 1.0) * REACH
        - vec2<f32>(0.0, in.uv.y * (REACH + TIP + BELOW));
    let pixel = 2.0 * REACH / max(in.size.x, 1.0);
    let disc = length(place) - 1.0;
    let point = max(0.9 * abs(place.x) - 0.42 * (place.y + TIP), place.y + 0.4);
    let outside = min(disc, point);

    let sign_share = clamp(0.5 - SIGN * sign_at(place / SIGN) / pixel, 0.0, 1.0);
    var color = mix(pin.color.rgb, pin.sign_color.rgb, sign_share);
    // A bright edge, and a dark one around that. One of them stands out from any ground.
    color = mix(color, PAPER, clamp(0.5 + (outside + 0.17) / pixel, 0.0, 1.0));
    color = mix(color, INK, clamp(0.5 + (outside + 0.02) / pixel, 0.0, 1.0));
    let body = clamp(0.5 - (outside - 0.06) / pixel, 0.0, 1.0);
    let shadow = 0.35 * (1.0 - smoothstep(0.0, 0.3, outside));
    return vec4<f32>(color, max(body, shadow));
}
