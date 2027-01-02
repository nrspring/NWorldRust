//! Models from other programs, in the same light and the same air as the land around them.

import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::alpha_discard;
import package::air::{Air, sky, through_air};
import package::sunlight::sunlight_at;

/// The same as in `models.rs`.
struct Outdoors {
    air: Air,
    sun: vec3<f32>,
    /// How much light there is where the sun doesn't shine.
    shade: f32,
    /// What shows of the ground in things that mirror it.
    ground: vec3<f32>,
}

/// How much snow lies on it.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> snow_on_it: f32;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<storage, read> outdoors: Outdoors;

/// How much light from the sky gets to what faces down, compared to what faces up.
const BELOW: f32 = 0.55;

/// How much more of it gets to what faces east and south. Those sides are both in the shade, and
/// one couldn't see the edges between them if they were equally bright.
const SIDES: vec3<f32> = vec3(0.14, 0.0, -0.06);

const SNOW: vec3<f32> = vec3(0.8, 0.85, 0.9);

/// How bright the sun is in a mirror, compared to white things that it shines on.
const SUN: f32 = 3.0;

/// The colors that something mirrors. The rougher it is, the more of them get mixed.
fn mirrored(direction: vec3<f32>, roughness: f32) -> vec3<f32> {
    let upward = vec3(direction.x, max(direction.y, 0.0), direction.z);
    let above = sky(upward, outdoors.sun, outdoors.air);
    let edge = 0.04 + 0.9 * roughness;
    let sharp = mix(outdoors.ground, above, smoothstep(-edge, edge, direction.y));
    let average = 0.5 * (outdoors.air.haze + outdoors.ground);
    return mix(sharp, average, 0.6 * roughness * roughness);
}

/// How brightly the sun shows in something that isn't perfectly smooth, as a share of its light.
fn glint(up: vec3<f32>, to_eye: vec3<f32>, roughness: f32) -> f32 {
    let sun = normalize(outdoors.sun);
    let halfway = max(dot(up, normalize(sun + to_eye)), 0.0);
    let square = max(roughness * roughness, 0.01);
    let spread = halfway * halfway * (square * square - 1.0) + 1.0;
    return min(square * square / (4.0 * spread * spread), 4.0) * max(dot(up, sun), 0.0);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let input = pbr_input_from_standard_material(in, is_front);
    let material = input.material;
    var base = alpha_discard(material.flags, material.alpha_cutoff, material.base_color);
    let up = normalize(input.N);
    // Snow doesn't stay on what is too steep.
    let snow = snow_on_it * smoothstep(0.35, 0.65, up.y);
    base = vec4(mix(base.rgb, SNOW, 0.92 * snow), base.a);
    let place = in.world_position.xyz;
    let way = place - view.world_position;
    let to_eye = -normalize(way);
    let sunlight = sunlight_at(place, normalize(input.world_normal), in.position.xy);

    let roughness = clamp(material.perceptual_roughness, 0.05, 1.0);
    let metallic = clamp(material.metallic, 0.0, 1.0) * (1.0 - snow);
    // As bright as the land would be, which `light_on` in `land.wesl` decides.
    let from_sky = mix(BELOW, 1.0, 0.5 + 0.5 * up.y) + dot(up, SIDES);
    let shade = outdoors.shade * from_sky * input.diffuse_occlusion;
    let light = shade + sunlight * max(dot(up, outdoors.sun), 0.0);
    let matte = base.rgb * (1.0 - metallic) * light / (outdoors.shade + outdoors.sun.y);

    // Metals color what they mirror, and everything mirrors more toward its edges.
    let facing = max(dot(up, to_eye), 0.0);
    let straight = mix(vec3(0.04), base.rgb, metallic);
    let edges = max(vec3(1.0 - roughness), straight) - straight;
    let share = straight + edges * pow(1.0 - facing, 5.0);
    let around = mirrored(reflect(-to_eye, up), roughness) * mix(0.45, 1.0, sunlight);
    let sun = SUN * sunlight * glint(up, to_eye, roughness);
    let shine = share * (around * input.diffuse_occlusion + sun);

    let color = matte + shine + material.emissive.rgb;
    var out: FragmentOutput;
    out.color = vec4(through_air(color, way, outdoors.sun, outdoors.air), base.a);
    return out;
}
