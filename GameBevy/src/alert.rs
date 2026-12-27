//! A red triangle with an exclamation mark on both sides that spins, for whatever needs the
//! player's attention. It is flat like everything else in front of the map, but its shader draws it
//! as a solid thing in the light, so that it is sharp in any size.

use bevy::{
    asset::{AssetPath, embedded_asset, embedded_path},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};

/// The color of the triangle.
pub const RED: Color = Color::srgb(0.93, 0.11, 0.1);

/// How wide and high the icon is, in window pixels. There is some space around the triangle in it,
/// for its shadow.
pub const SIZE: f32 = 46.0;

/// How wide and high the triangle in the middle of that is when it faces the player, and how much
/// is below it, in window pixels.
pub const TRIANGLE: Vec2 = Vec2::new(0.74 * SIZE, 0.66 * SIZE);
pub const BELOW: f32 = 0.17 * SIZE;

pub struct AlertPlugin;

impl Plugin for AlertPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "alert.wesl");
        app.add_plugins(UiMaterialPlugin::<Alert>::default());
    }
}

/// How the icon is drawn. One of them is enough for all icons, and they all spin together.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct Alert {
    #[uniform(0)]
    color: LinearRgba,
}

impl Default for Alert {
    fn default() -> Self {
        Self { color: RED.into() }
    }
}

impl UiMaterial for Alert {
    fn fragment_shader() -> ShaderRef {
        let path = AssetPath::from_path_buf(embedded_path!("alert.wesl"));
        path.with_source("embedded").into()
    }
}

/// How all icons in a layer are drawn. In tests, nothing is.
pub fn material(alerts: Option<ResMut<Assets<Alert>>>) -> Handle<Alert> {
    let alert = alerts.map(|mut it| it.add(Alert::default()));
    alert.unwrap_or_default()
}

/// The icon itself.
pub fn icon(material: Handle<Alert>) -> impl Bundle {
    let size = Node {
        flex_shrink: 0.0,
        width: px(SIZE),
        height: px(SIZE),
        ..default()
    };
    (size, MaterialNode(material), Pickable::IGNORE)
}
