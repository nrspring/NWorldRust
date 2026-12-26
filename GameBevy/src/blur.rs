//! Blurs the map and the names on it inside a circle, so that what is shown on top of that can be
//! read. There are two cameras for this. The one for the map also draws the names, and the blur
//! comes after that. The other one draws everything else on top, which stays sharp.

use bevy::{
    asset::{AssetPath, embedded_asset, embedded_path},
    camera::ClearColorConfig,
    core_pipeline::{
        fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin},
        tonemapping::{DebandDither, Tonemapping},
        upscaling::upscaling,
    },
    ecs::{schedule::ScheduleConfigs, system::BoxedSystem},
    prelude::*,
    render::{RenderApp, extract_component::ExtractComponent, render_resource::ShaderType},
    shader::ShaderRef,
    ui_render::ui_pass,
    window::PrimaryWindow,
};
use world_view_bevy::widgets::WithTheMap;

/// How far the blur reaches, in window pixels.
const SPREAD: f32 = 4.0;

pub struct BlurPlugin;

impl Plugin for BlurPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "blur.wgsl");
        app.add_plugins(FullscreenMaterialPlugin::<Blur>::default())
            .init_resource::<Disc>()
            .add_systems(PostStartup, spawn_front_camera)
            // Before the UI finds out which camera draws what.
            .add_systems(Update, keep_with_the_map)
            .add_systems(PostUpdate, show_disc);
    }
}

/// The circle that is blurred, in window pixels. There is none while the radius is 0.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq)]
pub struct Disc {
    pub middle: Vec2,
    pub radius: f32,
    /// Whether the ground in it has to stay sharp. Then nothing is blurred, and names that would be
    /// in the circle are hidden instead.
    pub is_clear: bool,
}

impl Disc {
    /// Whether a name can't be at a place in the window.
    pub fn hides(&self, name: Rect) -> bool {
        let nearest = self.middle.clamp(name.min, name.max);
        self.is_clear && nearest.distance(self.middle) < self.radius
    }
}

/// What the shader needs to know, in physical pixels. It is on the camera for the map.
#[derive(Component, Default, Clone, Copy, ExtractComponent, ShaderType)]
#[extract_app(RenderApp)]
struct Blur {
    middle: Vec2,
    radius: f32,
    spread: f32,
}

impl FullscreenMaterial for Blur {
    fn fragment_shader() -> ShaderRef {
        let path = AssetPath::from_path_buf(embedded_path!("blur.wgsl"));
        path.with_source("embedded").into()
    }

    /// After the names, which are drawn with the map.
    fn schedule_configs(system: ScheduleConfigs<BoxedSystem>) -> ScheduleConfigs<BoxedSystem> {
        system.after(ui_pass).before(upscaling)
    }
}

/// Adds the camera that draws what stays sharp. Everything in the window is drawn by it, except
/// for what says otherwise.
fn spawn_front_camera(map: Single<Entity, With<Camera3d>>, mut commands: Commands) {
    commands.entity(*map).insert(Blur::default());
    let camera = Camera {
        order: 1,
        // What the other one has drawn stays.
        clear_color: ClearColorConfig::None,
        ..default()
    };
    commands.spawn((
        Camera2d,
        camera,
        Tonemapping::None,
        DebandDither::Disabled,
        IsDefaultUiCamera,
    ));
}

fn keep_with_the_map(
    layers: Query<Entity, (With<WithTheMap>, Without<UiTargetCamera>)>,
    map: Query<Entity, With<Camera3d>>,
    mut commands: Commands,
) {
    if let Ok(map) = map.single() {
        for layer in &layers {
            commands.entity(layer).insert(UiTargetCamera(map));
        }
    }
}

fn show_disc(
    disc: Res<Disc>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut blur: Single<&mut Blur>,
) {
    let scale = window.scale_factor();
    blur.middle = disc.middle * scale;
    blur.radius = if disc.is_clear {
        0.0
    } else {
        disc.radius * scale
    };
    blur.spread = SPREAD * scale;
}
