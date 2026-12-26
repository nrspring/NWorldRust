// Blurs what is inside a circle on the screen.

struct FullscreenVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

struct Disc {
    // In physical pixels, as are the others.
    middle: vec2<f32>,
    radius: f32,
    spread: f32,
};

@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var screen_sampler: sampler;
@group(0) @binding(2) var<uniform> disc: Disc;

const TAPS: i32 = 48;
// Turning by this much each time spreads them out evenly.
const TURN: f32 = 2.39996323;

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let sharp = textureSampleLevel(screen, screen_sampler, in.uv, 0.0);
    let inside = disc.radius - distance(in.position.xy, disc.middle);
    if inside <= 0.0 {
        return sharp;
    }
    let pixel = 1.0 / vec2<f32>(textureDimensions(screen));
    var sum = vec4<f32>(0.0);
    var weights = 0.0;
    for (var tap = 0; tap < TAPS; tap++) {
        let out = sqrt((f32(tap) + 0.5) / f32(TAPS));
        let angle = f32(tap) * TURN;
        let offset = vec2<f32>(cos(angle), sin(angle)) * out * disc.spread;
        let weight = exp(-2.0 * out * out);
        sum += textureSampleLevel(screen, screen_sampler, in.uv + offset * pixel, 0.0) * weight;
        weights += weight;
    }
    // The edge is soft.
    return mix(sharp, sum / weights, clamp(inside / 2.0, 0.0, 1.0));
}
