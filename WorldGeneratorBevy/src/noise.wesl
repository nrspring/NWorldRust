//! Patterns that look like chance, for details that are smaller than a map pixel.

fn random(cell: vec2<i32>) -> f32 {
    let seed = bitcast<vec2<u32>>(cell);
    var number = seed.x * 374761393u + seed.y * 668265263u;
    number = (number ^ (number >> 13u)) * 1274126177u;
    number ^= number >> 16u;
    return f32(number & 0xffffu) / 65535.0;
}

/// A random value between -1 and 1 that changes smoothly, and how steeply it does.
fn noise(position: vec2<f32>) -> vec3<f32> {
    let cell = floor(position);
    let share = position - cell;
    let blend = share * share * (3.0 - 2.0 * share);
    let slope = 6.0 * share * (1.0 - share);
    let corner = vec2<i32>(cell);
    let a = random(corner);
    let b = random(corner + vec2(1, 0));
    let c = random(corner + vec2(0, 1));
    let d = random(corner + vec2(1, 1));
    let twist = a - b - c + d;
    let value = a + (b - a) * blend.x + (c - a) * blend.y + twist * blend.x * blend.y;
    let steepness = slope * vec2(b - a + twist * blend.y, c - a + twist * blend.x);
    return vec3(2.0 * value - 1.0, 2.0 * steepness);
}

/// How much of a pattern can be seen that repeats about this many times per map pixel. It
/// fades out before it would start to flicker.
fn visible(frequency: f32, footprint: f32) -> f32 {
    return 1.0 - smoothstep(0.25, 0.7, frequency * footprint);
}

/// Noise with finer and finer details, as far as they can be seen.
fn detail(position: vec2<f32>, frequency: f32, footprint: f32) -> vec3<f32> {
    var sum = vec3(0.0);
    var scale = frequency;
    var strength = 0.5;
    for (var octave = 0; octave < 4; octave++) {
        let share = strength * visible(scale, footprint);
        if share > 0.0 {
            let layer = noise(position * scale + f32(octave) * 17.3);
            sum += vec3(layer.x, layer.yz * scale) * share;
        }
        scale *= 2.03;
        strength *= 0.5;
    }
    return sum;
}

/// The direction that is up on the water, which has small waves.
fn waves(position: vec2<f32>, footprint: f32, time: f32) -> vec3<f32> {
    let steepness = 0.05 * detail(position * 1.3 + time * vec2(0.5, 0.3), 1.0, 1.3 * footprint).yz;
    return normalize(vec3(-steepness.x, 1.0, -steepness.y));
}
