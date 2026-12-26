//! The markers of the deposits: a disc with a sign on it, which turns into a pin when the view
//! tilts. `markers.rs` says how their mesh is made.

import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::position_world_to_clip;
import package::air::toned;
import package::land::{look, height_at};

/// How large the discs are for small, medium and large deposits, as a radius in window pixels.
const SIZES = array<f32, 3>(8.0, 9.5, 11.5);

/// How far the tip of a pin is below the middle of its disc, in radii of that.
const PIN: f32 = 1.9;

/// How far above the ground that is in a tilted view, in map pixels. Rocks are lower, and oil is
/// flat.
const ABOVE: f32 = 1.5;
const ABOVE_OIL: f32 = 0.4;

/// How far around a disc something is drawn, in radii.
const REACH: f32 = 1.35;

/// No marker is shown that is further away than this, in map pixels, or than several times the
/// distance to the middle of the view.
const FARTHEST: f32 = 500.0;
const FARTHEST_IN_VIEW: f32 = 5.0;

/// From how close by there are no markers for deposits that are in use, as window pixels per map
/// pixel. `markers.rs` has the second number too.
const CLOSE_FROM: f32 = 3.0;
const CLOSE: f32 = 3.5;

const INK: vec3<f32> = vec3(0.012, 0.016, 0.026);
const PAPER: vec3<f32> = vec3(0.85, 0.81, 0.72);

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    /// From the middle of the disc, in radii of it.
    @location(0) offset: vec2<f32>,
    /// How far below that the tip is. It is 0 seen from above.
    @location(1) @interpolate(flat) pin: f32,
    @location(2) @interpolate(flat) mineral: u32,
}

@vertex
fn vertex(
    @location(0) place: vec3<f32>,
    @location(1) corner: vec3<f32>,
) -> VertexOutput {
    let half_map = look.size / 2.0;
    let flat = sqrt(max(1.0 - view.world_from_view[2].y * view.world_from_view[2].y, 0.0));
    let tilted = smoothstep(0.1, 0.6, flat);
    let above = select(ABOVE, ABOVE_OIL, u32(corner.z + 0.5) == 2u);
    let height = height_at(place.xz) + above * tilted;
    let tip = vec3(place.x - half_map.x, height, place.z - half_map.y);
    let way = tip - view.world_position;
    let distance = length(way);
    let farthest = max(FARTHEST, FARTHEST_IN_VIEW * look.air.clear);

    // Those that are in use come after all others.
    let amount = i32(place.y + 0.5);
    var size = SIZES[amount % 3] * look.window_scale;
    size *= clamp(1.1 * look.air.clear / max(distance, 1e-3), 0.55, 1.0);
    size *= 1.0 - smoothstep(0.7 * farthest, farthest, distance);
    let pin = PIN * tilted;
    let below = max(REACH, pin + 0.2);
    let offset = vec2(corner.x * REACH, select(-below, REACH, corner.y > 0.0));

    var out: VertexOutput;
    out.position = position_world_to_clip(tip);
    if amount >= 3 {
        let half_window = view.viewport.w / 2.0 / look.window_scale;
        let scale = half_window * view.clip_from_view[1][1] / max(out.position.w, 1e-3);
        size *= 1.0 - smoothstep(CLOSE_FROM, CLOSE, scale);
    }
    let in_pixels = (offset + vec2(0.0, pin)) * size;
    out.position += vec4(2.0 * in_pixels / view.viewport.zw * out.position.w, 0.0, 0.0);
    // Mountains hide what is behind them, but the ground around a deposit doesn't.
    let nearer = position_world_to_clip(tip - way * min(0.5, 0.02 + 2.0 / distance));
    out.position.z = nearer.z / nearer.w * out.position.w;
    out.offset = offset;
    out.pin = pin;
    out.mineral = u32(corner.z + 0.5);
    return out;
}

/// How far a place is outside of the sign for a mineral. All signs fit in a circle with a radius
/// of 1.
fn sign_at(place: vec2<f32>, mineral: u32) -> f32 {
    let x = abs(place.x);
    let y = place.y;
    switch mineral {
        // A boulder.
        case 0u: {
            let right = dot(place, vec2(0.74, 0.67)) - 0.68;
            let left = dot(place, vec2(-0.56, 0.83)) - 0.6;
            let sides = max(place.x - 0.86, -place.x - 0.92);
            return max(max(max(right, left), sides), -y - 0.6);
        }
        // An ingot.
        case 1u: {
            return max(abs(y) - 0.45, 0.9 * x + 0.43 * y - 0.66);
        }
        // A drop.
        case 2u: {
            let belly = length(place - vec2(0.0, -0.28)) - 0.6;
            return min(belly, max(0.86 * x + 0.5 * (y - 0.95), -0.02 - y));
        }
        // A crystal.
        default: {
            return 0.78 * x + 0.62 * y * sign(y) - 0.58;
        }
    }
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let place = in.offset;
    let pixel = max(length(vec2(dpdx(place.x), dpdy(place.x))), 1e-4);
    let disc = length(place) - 1.0;
    let point = max(0.9 * abs(place.x) - 0.42 * (place.y + in.pin), place.y + 0.4);
    let outside = select(disc, min(disc, point), in.pin > 1.0);

    let fill = look.minerals[in.mineral].rgb;
    let sign_color = select(PAPER, INK, in.mineral == 3u);
    let sign_share = clamp(0.5 - 0.62 * sign_at(place / 0.62, in.mineral) / pixel, 0.0, 1.0);
    var color = mix(fill, sign_color, sign_share);
    // A bright edge, and a dark one around that. One of them stands out from any ground.
    color = mix(color, PAPER, clamp(0.5 + (outside + 0.17) / pixel, 0.0, 1.0));
    color = mix(color, INK, clamp(0.5 + (outside + 0.02) / pixel, 0.0, 1.0));
    let body = clamp(0.5 - (outside - 0.06) / pixel, 0.0, 1.0);
    let shadow = 0.35 * (1.0 - smoothstep(0.0, 0.3, outside));
    return vec4(toned(color, look.air), max(body, shadow));
}
