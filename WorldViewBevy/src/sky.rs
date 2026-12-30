//! The open sea around the map and the sky above it. From straight above, neither shows, and
//! the map lies on a plain backdrop. A map that only shows a part of the world has mist around it
//! instead of the sea.

use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    camera::visibility::NoFrustumCulling,
    mesh::PrimitiveTopology,
    pbr::{Material, MaterialPlugin},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::{ShaderRef, load_shader_library},
};

use crate::{
    Step,
    camera::Viewpoint,
    grid::smooth_step,
    map::{Terrain, WorldMap},
    picture::{SUN, color},
    topography::Topography,
};

/// What surrounds the map, and fills the window until there is one.
pub const BACKDROP: Color = Color::srgb(0.03, 0.045, 0.07);

/// The colors of the sky, overhead and near the horizon.
const ZENITH: Color = Color::srgb(0.33, 0.52, 0.76);
const HAZE: Color = Color::srgb(0.76, 0.83, 0.89);

/// The tilts at which the sky and the haze start to show, and have come out completely.
const AIR_COMES_OUT: (f32, f32) = (0.02, 0.45);

/// How far one can see, as a share of the square root of the map's area.
const SIGHT: f32 = 0.95;

/// How bright the sea around the map is, compared to the sea on it. The difference shows where
/// the map ends.
const SEA_AROUND: f32 = 0.72;

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "air.wesl");
        load_shader_library!(app, "noise.wesl");
        embedded_asset!(app, "sky.wesl");
        app.add_plugins(MaterialPlugin::<SkyMaterial>::default())
            .add_systems(Startup, spawn_sky)
            .add_systems(
                Update,
                show_air
                    .in_set(Step::Show)
                    .run_if(resource_exists::<Viewpoint>)
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

/// The same as in `air.wesl`.
#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
pub struct Air {
    zenith: Vec3,
    amount: f32,
    haze: Vec3,
    clear: f32,
    sight: f32,
    gray: f32,
    backdrop: Vec3,
}

impl Air {
    /// The air on a map of some size that is seen at some angle and from some distance.
    pub fn new(map: Vec2, tilt: f32, distance: f32) -> Self {
        let (first, last) = AIR_COMES_OUT;
        Self {
            zenith: linear(ZENITH),
            amount: smooth_step(first, last, tilt),
            haze: linear(HAZE),
            clear: distance,
            sight: SIGHT * map.element_product().sqrt(),
            gray: 0.0,
            backdrop: linear(BACKDROP),
        }
    }

    /// The same, but everything that is seen through it is gray.
    pub fn gray(self) -> Self {
        Self { gray: 1.0, ..self }
    }
}

/// The same as `Surroundings` in `sky.wesl`.
#[derive(Clone, Copy, ShaderType)]
struct Surroundings {
    air: Air,
    sun: Vec3,
    sea: Vec3,
    mist: f32,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct SkyMaterial {
    #[uniform(0)]
    around: Surroundings,
}

impl Material for SkyMaterial {
    fn vertex_shader() -> ShaderRef {
        shader_path("sky.wesl")
    }

    fn fragment_shader() -> ShaderRef {
        shader_path("sky.wesl")
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// Where a shader is that is a part of this library.
pub fn shader_path(file: &str) -> ShaderRef {
    let path = format!("embedded://{}/{file}", env!("CARGO_CRATE_NAME"));
    ShaderRef::Path(path.into())
}

/// A color the way that shaders want it, in proportion to the light that it stands for.
pub fn linear(color: Color) -> Vec3 {
    color.to_linear().to_vec3()
}

/// The color of a terrain, for shaders.
pub fn linear_color(terrain: Terrain) -> Vec3 {
    let [red, green, blue, _] = color(terrain);
    linear(Color::srgb_u8(red, green, blue))
}

fn spawn_sky(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SkyMaterial>>,
) {
    // A single triangle that is larger than the window.
    let corners = vec![[-1.0, -1.0, 0.0], [3.0, -1.0, 0.0], [-1.0, 3.0, 0.0]];
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, corners);
    commands.spawn((
        Name::new("Sky"),
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(materials.add(SkyMaterial {
            around: Surroundings {
                air: Air::new(Vec2::ONE, 0.0, 1.0),
                sun: SUN,
                sea: linear_color(Terrain::DeepWater) * SEA_AROUND,
                mist: 0.0,
            },
        })),
        NoFrustumCulling,
    ));
}

fn show_air(
    viewpoint: Res<Viewpoint>,
    topography: Res<Topography>,
    map: Res<WorldMap>,
    mut materials: ResMut<Assets<SkyMaterial>>,
) {
    let air = topography.air(&viewpoint);
    let mist = if map.has_mist() { 1.0 } else { 0.0 };
    let outdated: Vec<_> = materials
        .iter()
        .filter(|(_, it)| (it.around.air, it.around.mist) != (air, mist))
        .map(|(id, _)| id)
        .collect();
    for id in outdated {
        if let Some(mut material) = materials.get_mut(id) {
            (material.around.air, material.around.mist) = (air, mist);
        }
    }
}
