//! Draws the ring around the place that the left mouse button would change, and the line that shows
//! how far somebody can shoot. `mark.rs` says where those are.

import package::land::look;

/// The line around the ground that somebody can shoot at, and about how long one of its parts is
/// with the gap after it, in map pixels.
const SHOT_COLOR: vec3<f32> = vec3(1.0, 0.16, 0.1);
const SHOT_PART: f32 = 1.8;

/// From 0 to 1, whether there is a part of the line in this direction, and not a gap.
fn shot_part(offset: vec2<f32>, softness: f32) -> f32 {
    let turn = 6.2831853;
    // All of them are equally long.
    let count = max(round(turn * look.shot_reach / SHOT_PART), 1.0);
    let place = fract(atan2(offset.y, offset.x) / turn * count);
    let away = abs(place - 0.5);
    return 1.0 - smoothstep(0.32 - softness, 0.32 + softness, away);
}

/// From 0 to 1, whether shots can go in this direction. Those of ships only go to both sides, up to
/// an eighth of a turn away from the beam. `battle_broadside.rs` of the game has the same.
fn shot_side(offset: vec2<f32>) -> f32 {
    let along = abs(dot(normalize(offset + vec2(1e-5, 0.0)), look.shot_ahead));
    return 1.0 - smoothstep(0.697, 0.717, along);
}

/// Shows how far somebody can shoot: a broken line, and a little of its color inside.
fn with_shot(color: vec3<f32>, position: vec2<f32>) -> vec3<f32> {
    let offset = position - look.shot_center;
    let outside = length(offset) - look.shot_reach;
    let pixel = max(length(vec2(dpdx(outside), dpdy(outside))), 1e-4);
    if look.shot_reach <= 0.0 {
        return color;
    }
    let side = shot_side(offset);
    let inside = clamp(0.5 - outside / pixel, 0.0, 1.0) * side;
    // Half of a circle is harder to see.
    let strength = select(0.07, 0.16, dot(look.shot_ahead, look.shot_ahead) > 0.0);
    let tinted = mix(color, SHOT_COLOR, strength * inside);
    let part = shot_part(offset, clamp(pixel / SHOT_PART, 0.02, 0.3)) * side;
    let dark = clamp(3.2 - abs(outside / pixel), 0.0, 1.0);
    let bright = clamp(2.0 - abs(outside / pixel), 0.0, 1.0);
    return mix(mix(tinted, vec3(0.0), 0.45 * dark * part), SHOT_COLOR, bright * part);
}

/// The same for a tree, which hides the line that it stands on.
fn tree_with_shot(color: vec3<f32>, position: vec2<f32>) -> vec3<f32> {
    if look.shot_reach <= 0.0 {
        return color;
    }
    let offset = position - look.shot_center;
    let away = abs(length(offset) - look.shot_reach);
    let on_line = (1.0 - smoothstep(0.1, 0.35, away)) * shot_part(offset, 0.1) * shot_side(offset);
    return mix(color, SHOT_COLOR * 0.6, 0.7 * on_line);
}

/// The color of the ground at a map position with the brush on it: a tint and a ring around it.
fn under_brush(ground: vec3<f32>, position: vec2<f32>) -> vec3<f32> {
    let color = with_shot(ground, position);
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
