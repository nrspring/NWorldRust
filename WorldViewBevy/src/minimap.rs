//! The small map in the lower right corner, with a red outline around the visible area. That is
//! wider at the far end while the view is tilted. It isn't there while the map is about a single
//! region, because that is small enough without it.

use bevy::{prelude::*, ui::RelativeCursorPosition};

use crate::{
    Step,
    camera::Viewpoint,
    map::WorldMap,
    picture::MapPictures,
    region_view::RegionView,
    topography::{self, Topography},
    widgets::{Footer, bar_height},
};

/// Length of the longer side of the minimap, in window pixels.
const LONG_SIDE: f32 = 220.0;

/// How thick the outline is, in window pixels.
const LINE: f32 = 2.0;

/// The visible area has four corners, and each edge of the map can cut off one of them. That
/// makes one more corner every time.
const MAX_CORNERS: usize = 8;

/// Space between the minimap and the edges of the window.
const GAP: f32 = 16.0;

pub struct MinimapPlugin;

impl Plugin for MinimapPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_minimap)
            .add_systems(Update, stay_above_footer)
            .add_systems(
                Update,
                outline_visible_area
                    .in_set(Step::Show)
                    .run_if(resource_exists::<Viewpoint>),
            )
            .add_systems(
                Update,
                show_map
                    .in_set(Step::Show)
                    .run_if(resource_exists::<WorldMap>)
                    .run_if(
                        resource_changed::<MapPictures>.or_else(resource_changed::<Topography>),
                    ),
            );
    }
}

/// The minimap with its border. It is hidden until there is a map.
#[derive(Component)]
struct Frame;

/// The minimap picture. It covers exactly the area of the map.
#[derive(Component)]
pub struct Minimap;

/// One side of the outline around the visible area.
#[derive(Component)]
struct Side(usize);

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
            Children::spawn(SpawnIter((0..MAX_CORNERS).map(|side| {
                (
                    Side(side),
                    Node::default(),
                    UiTransform::default(),
                    BackgroundColor(Color::srgb_u8(255, 0, 0)),
                )
            }))),
        )],
    ));
}

fn stay_above_footer(
    footers: Query<&Node, (With<Footer>, Without<Frame>, Changed<Node>)>,
    mut frame: Single<&mut Node, With<Frame>>,
) {
    for footer in &footers {
        frame.bottom = px(bar_height(footer) + GAP);
    }
}

fn show_map(
    map: Res<WorldMap>,
    pictures: Res<MapPictures>,
    topography: Res<Topography>,
    regions: Res<RegionView>,
    mut images: ResMut<Assets<Image>>,
    mut frame: Single<&mut Node, (With<Frame>, Without<Minimap>)>,
    minimap: Single<(&mut Node, &mut ImageNode), With<Minimap>>,
) {
    let size = size_for(map.size());
    let (mut node, mut picture) = minimap.into_inner();
    node.width = px(size.x);
    node.height = px(size.y);
    picture.image = match topography.is_shown {
        // Sharp enough for windows that have two pixels of the screen for each of theirs.
        true => images.add(topography::small_picture(&map, (2.0 * size).as_uvec2())),
        false => pictures.colors.clone(),
    };
    frame.display = match regions.only {
        None => Display::Flex,
        Some(_) => Display::None,
    };
}

/// The size of the minimap in window pixels.
fn size_for(map: Vec2) -> Vec2 {
    map * (LONG_SIDE / map.max_element())
}

fn outline_visible_area(
    viewpoint: Res<Viewpoint>,
    mut sides: Query<(&Side, &mut Node, &mut UiTransform)>,
) {
    let size = size_for(viewpoint.map());
    let corners = visible_part(&viewpoint, size);
    for (&Side(side), mut node, mut transform) in &mut sides {
        if side >= corners.len() {
            node.set_if_neq(Node {
                display: Display::None,
                ..default()
            });
            continue;
        }
        let way = corners[(side + 1) % corners.len()] - corners[side];
        let middle = corners[side] + way / 2.0;
        // As thick lines, they only meet at the corners when they are a bit longer.
        let length = way.length() + LINE;
        node.set_if_neq(Node {
            position_type: PositionType::Absolute,
            left: px(middle.x - length / 2.0),
            top: px(middle.y - LINE / 2.0),
            width: px(length),
            height: px(LINE),
            ..default()
        });
        transform.set_if_neq(UiTransform::from_rotation(Rot2::radians(way.to_angle())));
    }
}

/// The corners of the visible part of the map on a minimap of some size. The outline fits onto
/// the minimap together with its lines.
fn visible_part(viewpoint: &Viewpoint, size: Vec2) -> Vec<Vec2> {
    let scale = size / viewpoint.map();
    let mut corners = viewpoint.outline().map(|corner| corner * scale).to_vec();
    let first = Vec2::splat(LINE / 2.0);
    let last = size - LINE / 2.0;
    for (direction, limit) in [
        (Vec2::X, last.x),
        (Vec2::NEG_X, -first.x),
        (Vec2::Y, last.y),
        (Vec2::NEG_Y, -first.y),
    ] {
        corners = cut_off(&corners, direction, limit);
    }
    corners
}

/// Removes everything from a shape that is further in some direction than the limit.
fn cut_off(corners: &[Vec2], direction: Vec2, limit: f32) -> Vec<Vec2> {
    let mut left = Vec::with_capacity(corners.len() + 1);
    for (index, &corner) in corners.iter().enumerate() {
        let next = corners[(index + 1) % corners.len()];
        let [excess, next_excess] = [corner, next].map(|it| it.dot(direction) - limit);
        if excess <= 0.0 {
            left.push(corner);
        }
        if (excess < 0.0 && next_excess > 0.0) || (excess > 0.0 && next_excess < 0.0) {
            left.push(corner.lerp(next, excess / (excess - next_excess)));
        }
    }
    left
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Outlook;

    const MAP: Vec2 = Vec2::new(1000.0, 500.0);

    /// The smallest box around the outline on a minimap that is as large as the map.
    fn bounds(view: &Viewpoint) -> Rect {
        let corners = visible_part(view, MAP);
        assert!((3..=MAX_CORNERS).contains(&corners.len()));
        Rect {
            min: corners.iter().copied().reduce(Vec2::min).unwrap(),
            max: corners.iter().copied().reduce(Vec2::max).unwrap(),
        }
    }

    fn zoom_in(view: &mut Viewpoint, tilts: bool) {
        let middle = view.hold(MAP / 2.0, None);
        view.zoom_by(4.0, middle, MAP / 2.0);
        view.finish(&Outlook { tilts }, &WorldMap::new(1000, 500));
    }

    #[test]
    fn the_outline_covers_the_visible_part_of_the_map() {
        let mut view = Viewpoint::new(MAP, MAP);
        let whole = Rect::from_corners(Vec2::ONE, MAP - 1.0);
        assert!(bounds(&view).min.distance(whole.min) < 0.01);
        assert!(bounds(&view).max.distance(whole.max) < 0.01);

        zoom_in(&mut view, false);
        let zoomed = bounds(&view);
        assert!(zoomed.width() < 300.0 && zoomed.height() < 150.0);
        assert!(zoomed.center().distance(MAP / 2.0) < 0.1);

        // A little of the space around the map comes into view here, but isn't outlined.
        view.look_at(MAP);
        let corner = bounds(&view);
        assert_eq!(corner.max, whole.max);
        assert!(corner.width() < zoomed.width() && corner.width() > 0.9 * zoomed.width());
    }

    #[test]
    fn the_outline_is_wider_at_the_far_end_of_a_tilted_view() {
        let mut view = Viewpoint::new(MAP, MAP);
        zoom_in(&mut view, true);
        let [far_left, far_right, right, left] = view.outline();
        assert!(far_left.y < left.y - 50.0);
        assert!(far_left.distance(far_right) > 1.5 * left.distance(right));

        // However the view is turned, the outline stays on the minimap.
        for _ in 0..40 {
            view.turn(0.17, 0.0);
            view.look_at(Vec2::new(60.0, 40.0));
            let bounds = bounds(&view);
            assert!(bounds.min.cmpge(Vec2::splat(0.99)).all());
            assert!(bounds.max.cmple(MAP - 0.99).all());
        }
    }
}
