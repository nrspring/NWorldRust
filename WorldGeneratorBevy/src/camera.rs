//! The top-down camera, and which part of the map it is looking at.

use bevy::{
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
    prelude::*,
};

use crate::{controls::control_viewpoint, map::MapOpened};

/// How much larger than the map the view is when fully zoomed out.
const MARGIN: f32 = 1.05;

/// Window pixels per map pixel when fully zoomed in.
const MAX_SCALE: f32 = 32.0;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_camera)
            .add_systems(
                Update,
                aim_camera
                    .after(control_viewpoint)
                    .run_if(resource_exists::<Viewpoint>),
            )
            .add_observer(show_whole_map);
    }
}

/// The part of the map shown in the window. It doesn't exist until there is a map.
///
/// Map positions are in map pixels from the north-west corner of the map. Cursor
/// positions are in logical window pixels from the top-left corner of the window.
#[derive(Resource)]
pub struct Viewpoint {
    map: Vec2,
    window: Vec2,
    center: Vec2,
    covered: Covered,
    /// 1 fits the whole map in the window, 2 shows it twice as large, and so on.
    zoom: f32,
}

/// How far things that float over the map reach into the window, in window pixels. The map
/// can be moved out from under them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Covered {
    pub left: f32,
    pub right: f32,
}

impl Viewpoint {
    /// Shows the whole map.
    pub fn new(map: Vec2, window: Vec2) -> Self {
        Self {
            map,
            window,
            center: map / 2.0,
            covered: Covered::default(),
            zoom: 1.0,
        }
    }

    pub fn resize(&mut self, window: Vec2, covered: Covered) {
        self.window = window;
        self.covered = covered;
        self.zoom = self.zoom.min(self.max_zoom());
        self.look_at(self.center);
    }

    /// The map position under the cursor.
    pub fn position_at(&self, cursor: Vec2) -> Vec2 {
        self.center + (cursor - self.window / 2.0) / self.scale()
    }

    /// Where a map position is in the window. The opposite of `position_at`.
    pub fn cursor_at(&self, position: Vec2) -> Vec2 {
        self.window / 2.0 + (position - self.center) * self.scale()
    }

    /// Centers the view on a map position, or gets as close to that as the edges of the map
    /// allow.
    pub fn look_at(&mut self, position: Vec2) {
        let (first, last) = self.centers();
        self.center = position.clamp(first, last);
    }

    /// Pans so that a map position ends up under the cursor.
    pub fn drag_to(&mut self, position: Vec2, cursor: Vec2) {
        self.look_at(position - (cursor - self.window / 2.0) / self.scale());
    }

    /// Zooms while holding the map position under the cursor still.
    /// Zooming all the way out centers the map again.
    pub fn zoom_at(&mut self, cursor: Vec2, factor: f32) {
        let position = self.position_at(cursor);
        self.zoom = (self.zoom * factor).clamp(1.0, self.max_zoom());
        if self.zoom == 1.0 {
            self.look_at(self.map / 2.0);
        } else {
            self.drag_to(position, cursor);
        }
    }

    /// The visible area in map pixels. It can reach past the edges of the map.
    pub fn visible(&self) -> Rect {
        Rect::from_center_size(self.center, self.window / self.scale())
    }

    pub fn map(&self) -> Vec2 {
        self.map
    }

    /// Window pixels per map pixel.
    pub fn scale(&self) -> f32 {
        self.fit_scale() * self.zoom
    }

    /// The first and last map position that the view can be centered on.
    ///
    /// They keep the space around the map out of the window. The map can't be moved away
    /// from the edges of the window, and where it is too small to reach them it stays in the
    /// middle.
    fn centers(&self) -> (Vec2, Vec2) {
        // A map edge stops this far inside the window, so that it can be seen. That is as
        // much space as there is around the whole map.
        let edge = (self.window - self.map * self.fit_scale()).min_element() / 2.0;
        let edges_before = Vec2::new(self.covered.left.max(edge), edge);
        let edges_after = Vec2::new(self.covered.right.max(edge), edge);

        // Where the north-west corner of the map can be in the window.
        let room = self.window - self.map * self.scale();
        let last_corner = (room / 2.0).max(edges_before);
        let first_corner = (room / 2.0).min(room - edges_after);

        let center = |corner: Vec2| (self.window / 2.0 - corner) / self.scale();
        (center(last_corner), center(first_corner))
    }

    fn fit_scale(&self) -> f32 {
        (self.window / self.map).min_element() / MARGIN
    }

    fn max_zoom(&self) -> f32 {
        (MAX_SCALE / self.fit_scale()).max(1.0)
    }

    /// Where a camera pointing straight down, north up, sees exactly the visible area.
    fn camera_transform(&self, fov: f32) -> Transform {
        let visible = self.visible();
        let distance = visible.height() / 2.0 / (fov / 2.0).tan();
        let ground = visible.center() - self.map / 2.0;
        Transform::from_xyz(ground.x, distance, ground.y).looking_to(Vec3::NEG_Y, Vec3::NEG_Z)
    }
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        // Show the terrain colors exactly as they are defined.
        Tonemapping::None,
        DebandDither::Disabled,
        Projection::Perspective(PerspectiveProjection::default()),
    ));
}

fn show_whole_map(
    opened: On<MapOpened>,
    mut projection: Single<&mut Projection, With<Camera3d>>,
    mut commands: Commands,
) {
    let size = opened.size.as_vec2();
    // The controls replace the window size before the next frame is drawn.
    commands.insert_resource(Viewpoint::new(size, size));
    if let Projection::Perspective(lens) = &mut **projection {
        // The default of 1000 would hide larger maps.
        lens.far = 10.0 * (size.x + size.y);
    }
}

fn aim_camera(
    viewpoint: Res<Viewpoint>,
    mut camera: Single<(&Projection, &mut Transform), With<Camera3d>>,
) {
    let (projection, transform) = &mut *camera;
    if let Projection::Perspective(lens) = projection {
        **transform = viewpoint.camera_transform(lens.fov);
    }
}

#[cfg(test)]
mod tests {
    use bevy::camera::CameraProjection;

    use super::*;

    const MAP: Vec2 = Vec2::new(1024.0, 768.0);
    const WINDOW: Vec2 = Vec2::new(1280.0, 720.0);

    fn assert_near(a: Vec2, b: Vec2) {
        assert!(a.distance(b) < 0.05, "{a} is not close to {b}");
    }

    #[test]
    fn starts_with_the_whole_map_in_view() {
        for map in [MAP, Vec2::new(8000.0, 10.0), Vec2::new(10.0, 8000.0)] {
            for window in [WINDOW, Vec2::new(500.0, 1400.0), Vec2::splat(300.0)] {
                let visible = Viewpoint::new(map, window).visible();
                assert!(visible.contains(Vec2::ZERO) && visible.contains(map));
                assert_near(visible.center(), map / 2.0);
            }
        }
    }

    #[test]
    fn zooming_holds_the_position_under_the_cursor() {
        let mut view = Viewpoint::new(MAP, WINDOW);
        let cursor = Vec2::new(400.0, 500.0);
        let position = view.position_at(cursor);

        view.zoom_at(cursor, 3.0);

        assert_near(view.position_at(cursor), position);
        assert!(view.visible().width() < Viewpoint::new(MAP, WINDOW).visible().width());
    }

    #[test]
    fn zoom_has_limits_and_recenters_when_fully_out() {
        let mut view = Viewpoint::new(MAP, WINDOW);
        view.zoom_at(Vec2::new(900.0, 100.0), 1e6);
        assert!((view.scale() - MAX_SCALE).abs() < 0.01);

        view.zoom_at(Vec2::new(900.0, 100.0), 1e-6);
        assert_eq!(view.zoom, 1.0);
        assert_near(view.center, MAP / 2.0);
    }

    #[test]
    fn the_space_around_the_map_stays_out_of_view() {
        let mut view = Viewpoint::new(MAP, WINDOW);
        view.zoom_at(WINDOW / 2.0, 4.0);
        for direction in [Vec2::ONE, Vec2::NEG_ONE, Vec2::new(1.0, -1.0)] {
            view.look_at(MAP / 2.0 + direction * 1e6);
            // The same narrow strip as around the whole map.
            let strip = (WINDOW.y - WINDOW.y / MARGIN) / 2.0 / view.scale();
            let visible = view.visible();
            let corner = |rect: Rect| rect.center() + direction * rect.half_size();
            let map = Rect::from_corners(Vec2::ZERO, MAP);
            assert_near(corner(visible), corner(map) + direction * strip);
        }
    }

    #[test]
    fn a_map_that_is_narrower_than_the_window_stays_in_the_middle() {
        let window = Vec2::new(1644.0, 579.0);
        let mut view = Viewpoint::new(MAP, window);
        view.look_at(Vec2::ZERO);
        assert_near(view.center, MAP / 2.0);

        // Now it is too high for the window, but still not wide enough.
        view.zoom_at(window / 2.0, 1.5);
        view.look_at(Vec2::ZERO);
        assert_near(Vec2::new(view.center.x, 0.0), Vec2::new(MAP.x / 2.0, 0.0));
        assert!(view.cursor_at(Vec2::ZERO).y < 15.0);
    }

    #[test]
    fn the_map_can_be_moved_out_from_under_a_menu() {
        let mut view = Viewpoint::new(MAP, WINDOW);
        let covered = Covered {
            left: 350.0,
            right: 250.0,
        };
        for zoom in [1.0, 1.3, 5.0] {
            view.zoom_at(WINDOW / 2.0, zoom);
            view.resize(WINDOW, covered);
            view.look_at(Vec2::ZERO);
            assert!((view.cursor_at(Vec2::ZERO).x - covered.left).abs() < 0.05);
            view.look_at(MAP);
            assert!((view.cursor_at(MAP).x - (WINDOW.x - covered.right)).abs() < 0.05);

            // It goes back when the menu closes.
            view.look_at(Vec2::ZERO);
            view.resize(WINDOW, Covered::default());
            assert!(view.cursor_at(Vec2::ZERO).x < covered.left / 1.5);
        }
    }

    /// The controls work out positions on their own, so they must agree with the camera.
    #[test]
    fn the_camera_draws_positions_where_the_controls_expect_them() {
        let mut view = Viewpoint::new(MAP, WINDOW);
        view.zoom_at(Vec2::new(300.0, 200.0), 2.5);

        let lens = PerspectiveProjection {
            aspect_ratio: WINDOW.x / WINDOW.y,
            ..default()
        };
        let clip_from_world =
            lens.get_clip_from_view() * view.camera_transform(lens.fov).to_matrix().inverse();

        for cursor in [Vec2::ZERO, WINDOW, Vec2::new(200.0, 650.0)] {
            let ground = view.position_at(cursor) - MAP / 2.0;
            let ndc = clip_from_world.project_point3(Vec3::new(ground.x, 0.0, ground.y));
            let drawn_at = (ndc.truncate() * Vec2::new(0.5, -0.5) + 0.5) * WINDOW;
            assert_near(drawn_at, cursor);
            assert_near(view.cursor_at(view.position_at(cursor)), cursor);
        }
    }
}
