//! The small map in the lower right corner, with a red outline around the visible area.

use bevy::{prelude::*, ui::RelativeCursorPosition};

use crate::{
    camera::Viewpoint,
    controls::control_viewpoint,
    map::WorldMap,
    view::{MapImage, draw_map},
};

/// Length of the longer side of the minimap, in window pixels.
const LONG_SIDE: f32 = 220.0;

/// Space between the minimap and the edges of the window.
const GAP: f32 = 16.0;

pub struct MinimapPlugin;

impl Plugin for MinimapPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_minimap)
            .add_systems(
                Update,
                outline_visible_area
                    .after(control_viewpoint)
                    .run_if(resource_exists::<Viewpoint>),
            )
            .add_systems(
                Update,
                show_map
                    .after(draw_map)
                    .run_if(resource_exists::<WorldMap>)
                    .run_if(resource_changed::<MapImage>),
            );
    }
}

/// The minimap with its border. It is hidden until there is a map.
#[derive(Component)]
struct Frame;

/// The minimap picture. It covers exactly the area of the map.
#[derive(Component)]
pub struct Minimap;

#[derive(Component)]
struct VisibleArea;

fn spawn_minimap(mut commands: Commands) {
    commands.spawn((
        Name::new("Minimap frame"),
        Frame,
        Node {
            display: Display::None,
            position_type: PositionType::Absolute,
            right: px(GAP),
            bottom: px(GAP),
            border: UiRect::all(px(2)),
            ..default()
        },
        BorderColor::all(Color::srgb_u8(200, 205, 212)),
        children![(
            Minimap,
            RelativeCursorPosition::default(),
            Node::default(),
            ImageNode::default(),
            children![(
                VisibleArea,
                Node::default(),
                BorderColor::all(Color::srgb_u8(255, 0, 0)),
            )],
        )],
    ));
}

fn show_map(
    map: Res<WorldMap>,
    image: Res<MapImage>,
    mut frame: Single<&mut Node, (With<Frame>, Without<Minimap>)>,
    minimap: Single<(&mut Node, &mut ImageNode), With<Minimap>>,
) {
    let size = map.size() * (LONG_SIDE / map.size().max_element());
    let (mut node, mut picture) = minimap.into_inner();
    node.width = px(size.x);
    node.height = px(size.y);
    picture.image = image.0.clone();
    frame.display = Display::Flex;
}

fn outline_visible_area(
    viewpoint: Res<Viewpoint>,
    mut outline: Single<&mut Node, With<VisibleArea>>,
) {
    let area = visible_share(&viewpoint);
    outline.set_if_neq(Node {
        position_type: PositionType::Absolute,
        left: percent(area.min.x * 100.0),
        top: percent(area.min.y * 100.0),
        width: percent(area.width() * 100.0),
        height: percent(area.height() * 100.0),
        border: UiRect::all(px(2)),
        ..default()
    });
}

/// The visible part of the map, where (0, 0) to (1, 1) is the whole map.
fn visible_share(viewpoint: &Viewpoint) -> Rect {
    let visible = viewpoint.visible();
    let map = viewpoint.map();
    Rect::from_corners(visible.min / map, visible.max / map)
        .intersect(Rect::from_corners(Vec2::ZERO, Vec2::ONE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_outline_covers_the_visible_part_of_the_map() {
        let map = Vec2::new(1000.0, 500.0);
        let mut view = Viewpoint::new(map, map);
        assert_eq!(
            visible_share(&view),
            Rect::from_corners(Vec2::ZERO, Vec2::ONE)
        );

        view.zoom_at(map / 2.0, 4.0);
        let zoomed = visible_share(&view);
        assert!(zoomed.width() < 0.3 && zoomed.height() < 0.3);
        assert!(zoomed.center().distance(Vec2::splat(0.5)) < 0.001);

        // A little of the space around the map comes into view here, but isn't outlined.
        view.look_at(map);
        let corner = visible_share(&view);
        assert_eq!(corner.max, Vec2::ONE);
        assert!(corner.width() < zoomed.width() && corner.width() > 0.9 * zoomed.width());
    }
}
