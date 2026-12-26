//! Draws the ring around the place that the left mouse button would change. `mark.rs` says where
//! that is.

import package::land::look;

/// The color of the ground at a map position with the brush on it: a tint and a ring around it.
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
