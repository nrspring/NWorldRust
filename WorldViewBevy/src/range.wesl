//! Lights up the ground that somebody can get to, with a bright line around it. `range_view.rs`
//! says where that is.

import package::land::{look, range, colors_sampler};

/// The number that stands for the edge in the picture, and how much higher it is for each map pixel
/// further inside, as in `range_view.rs`.
const EDGE: f32 = 128.0;
const PER_PIXEL: f32 = 48.0;

/// The color where somebody has all of their moves left, where they have half of them, and where
/// they have none.
const FRESH: vec3<f32> = vec3(0.12, 0.75, 0.25);
const HALFWAY: vec3<f32> = vec3(0.85, 0.75, 0.1);
const TIRED: vec3<f32> = vec3(0.95, 0.33, 0.07);

/// How much of the ground that hides, and how much of a tree.
const TINT: f32 = 0.36;
const TREE_TINT: f32 = 0.3;

const LINE_COLOR: vec3<f32> = vec3(1.0, 0.96, 0.82);

/// Half of how wide the line is, in pixels of the window.
const LINE: f32 = 1.3;

/// How far the light next to the line reaches, in map pixels.
const GLOW: f32 = 0.5;

/// What there is to know about a place on the map.
struct Reached {
    /// How much is left there, from 0 to 1.
    left: f32,
    /// How far inside of the edge it is, in map pixels. Outside, that is below 0.
    inside: f32,
    /// How much further inside the next pixels of the window are.
    pixel: f32,
}

/// Whether there is anything to show.
fn has_range() -> bool {
    return look.range_size.x > 0.0;
}

fn reached(position: vec2<f32>) -> vec2<f32> {
    let share = (position - look.range_corner) / look.range_size;
    let found = textureSampleLevel(range, colors_sampler, share, 0.0).rg;
    return vec2(found.r, (found.g * 255.0 - EDGE) / PER_PIXEL);
}

/// This has to be found out before anything depends on what a pixel looks like.
fn reached_at(position: vec2<f32>) -> Reached {
    if !has_range() {
        return Reached(0.0, -1e6, 1.0);
    }
    let found = reached(position);
    let pixel = length(vec2(dpdx(found.y), dpdy(found.y)));
    return Reached(found.x, found.y, max(pixel, 1e-4));
}

fn tint_for(left: f32) -> vec3<f32> {
    let color = mix(TIRED, HALFWAY, smoothstep(0.0, 0.5, left));
    return mix(color, FRESH, smoothstep(0.4, 0.95, left));
}

/// The tint is as bright as what it is on, so that one still sees what the ground is like.
fn tinted(color: vec3<f32>, left: f32, share: f32) -> vec3<f32> {
    let brightness = dot(color, vec3(0.2126, 0.7152, 0.0722));
    return mix(color, tint_for(left) * min(0.12 + 2.2 * brightness, 1.1), share);
}

fn with_range(color: vec3<f32>, there: Reached) -> vec3<f32> {
    if !has_range() {
        return color;
    }
    let within = clamp(there.inside / there.pixel + 0.5, 0.0, 1.0);
    let glow = within * (1.0 - smoothstep(0.0, GLOW, there.inside));
    var lit = tinted(color, there.left, (TINT + 0.2 * glow) * within);
    // Dark next to the line, which makes it stand out from bright ground as well.
    let away = abs(there.inside) / there.pixel;
    lit *= 1.0 - 0.4 * (1.0 - smoothstep(LINE, LINE + 2.5, away));
    return mix(lit, LINE_COLOR, 0.95 * (1.0 - smoothstep(LINE - 0.6, LINE + 0.6, away)));
}

/// The same for a tree, which hides the line that it stands on.
fn tree_with_range(color: vec3<f32>, position: vec2<f32>) -> vec3<f32> {
    if !has_range() {
        return color;
    }
    let there = reached(position);
    let within = smoothstep(-0.15, 0.05, there.y);
    let on_line = 1.0 - smoothstep(0.08, 0.3, abs(there.y));
    let brightness = dot(color, vec3(0.2126, 0.7152, 0.0722));
    let bright = LINE_COLOR * min(0.2 + 5.0 * brightness, 1.0);
    return mix(tinted(color, there.x, TREE_TINT * within), bright, 0.5 * on_line);
}
