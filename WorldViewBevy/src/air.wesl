//! The sky, and the haze that things disappear in when they are far away.

struct Air {
    /// The color of the sky overhead.
    zenith: vec3<f32>,
    /// From 0 for a map that lies on a table to 1 for a land below a sky.
    amount: f32,
    /// The color of the sky near the horizon.
    haze: vec3<f32>,
    /// Up to where there is no haze at all.
    clear: f32,
    /// How much further away things are when about two thirds of what is seen there is haze.
    sight: f32,
    /// 1 if everything is gray, as on a topographic map, and 0 otherwise.
    gray: f32,
    /// What there is around a map that lies on a table.
    backdrop: vec3<f32>,
}

/// How bright red, green and blue are for the eye.
const BRIGHTNESS: vec3<f32> = vec3(0.2126, 0.7152, 0.0722);

/// The color as it has to be shown, which can mean without any color.
fn toned(color: vec3<f32>, air: Air) -> vec3<f32> {
    return mix(color, vec3(dot(color, BRIGHTNESS)), air.gray);
}

/// The color of the sky around the sun, and how much of it there is.
const GLOW: vec3<f32> = vec3(1.0, 0.86, 0.66);
const GLOW_SHARE: f32 = 0.45;

fn sky(direction: vec3<f32>, sun: vec3<f32>, air: Air) -> vec3<f32> {
    let height = clamp(direction.y, 0.0, 1.0);
    let glow = pow(max(dot(direction, normalize(sun)), 0.0), 6.0) * GLOW_SHARE;
    let horizon = mix(air.haze, GLOW, glow);
    return mix(horizon, air.zenith, 1.0 - pow(1.0 - height, 4.0));
}

/// What is left of a color that is seen from some way off. `way` goes from the eye to it.
fn through_air(color: vec3<f32>, way: vec3<f32>, sun: vec3<f32>, air: Air) -> vec3<f32> {
    let distance = max(length(way) - air.clear, 0.0);
    let share = 1.0 - exp(-pow(distance / air.sight, 1.5));
    let flat = normalize(vec3(way.x, 0.0, way.z) + vec3(1e-5));
    return toned(mix(color, sky(flat, sun, air), share * air.amount), air);
}

/// The color where there is nothing to see but mist. `way` goes there from the eye.
fn mist(way: vec3<f32>, sun: vec3<f32>, air: Air) -> vec3<f32> {
    let flat = normalize(vec3(way.x, 0.0, way.z) + vec3(1e-5));
    return toned(mix(air.backdrop, sky(flat, sun, air), air.amount), air);
}

/// The color of water that mirrors the sky. The flatter one looks at it, the more it does.
fn mirror(color: vec3<f32>, way: vec3<f32>, up: vec3<f32>, sun: vec3<f32>, air: Air) -> vec3<f32> {
    if air.gray > 0.0 {
        // It would be as bright as land in some places.
        return color;
    }
    let direction = normalize(way);
    let facing = max(dot(-direction, up), 0.0);
    let share = 0.02 + 0.75 * pow(1.0 - facing, 5.0);
    let mirrored = reflect(direction, up);
    let above = normalize(vec3(mirrored.x, max(mirrored.y, 0.02), mirrored.z));
    return mix(color, sky(above, sun, air), share * air.amount);
}
