//! The camera, and which part of the map it is looking at.
//!
//! It looks straight down while the whole map is in view. The closer it gets, the more it
//! tilts toward the horizon, so that zooming in ends with a flight over the land.

use std::f32::consts::{FRAC_PI_4, PI, TAU};

use bevy::{
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
    prelude::*,
};

use crate::{
    Step,
    controls::control_viewpoint,
    grid::smooth_step,
    map::{MapOpened, WorldMap},
    sight::{Sight, height_at},
};

/// How much larger than the map the view is when fully zoomed out.
const MARGIN: f32 = 1.05;

/// Window pixels per map pixel when fully zoomed in.
const MAX_SCALE: f32 = 32.0;

/// The angle between the upper and the lower edge of the view.
pub const FIELD_OF_VIEW: f32 = FRAC_PI_4;

/// How far the camera tilts by itself, and how far zoomed in it is when it has done so. That is
/// far enough to see the horizon.
const USUAL_TILT: f32 = 72.0 * PI / 180.0;
const TILTED_ZOOM: f32 = 10.0;

/// How far the user can tilt it.
const MAX_TILT: f32 = 83.0 * PI / 180.0;

/// How steeply the camera looks down at least, where that decides how far away something is.
/// Close to the horizon, a tiny movement of the mouse would cross the whole map otherwise.
const FLATTEST: f32 = 0.1;

/// How quickly the view gets to where it should be. Each of these closes about two thirds of
/// the gap in one over this many seconds.
const ZOOMING: f32 = 14.0;
const TURNING: f32 = 6.0;
const RISING: f32 = 3.5;
const SPEEDING_UP: f32 = 8.0;

/// How long a flight to another place takes, in seconds.
const FLIGHT: f32 = 1.8;

/// How many places between the camera and what it looks at must not be in the way.
const PLACES: usize = 24;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_camera)
            .add_systems(
                Update,
                aim_camera
                    .after(control_viewpoint)
                    .in_set(Step::Navigate)
                    .run_if(resource_exists::<Viewpoint>),
            )
            .add_observer(show_whole_map);
    }
}

/// How the user wants to look at the map.
#[derive(Resource)]
pub struct Outlook {
    /// Whether the camera tilts when it gets closer. Otherwise it always looks straight down.
    pub tilts: bool,
}

impl Default for Outlook {
    fn default() -> Self {
        Self { tilts: true }
    }
}

/// The part of the map shown in the window. It doesn't exist until there is a map.
///
/// Map positions are in map pixels from the north-west corner of the map, and `sight.rs`
/// explains places. Cursor positions are in logical window pixels from the top-left corner of
/// the window.
#[derive(Resource)]
pub struct Viewpoint {
    map: Vec2,
    window: Vec2,
    /// The map position in the middle of the window.
    center: Vec2,
    /// How high the ground is there. It can be higher than that, to see over a mountain.
    ground: f32,
    covered: Covered,
    /// 1 fits the whole map in the window, 2 shows it twice as large, and so on.
    zoom: f32,
    zooming: Option<Zooming>,
    flight: Option<Flight>,
    /// The direction that is up in the window, as an angle clockwise from north.
    heading: f32,
    /// Goes from 0 to 1 when the camera should start tilting by itself, and back.
    tilts: f32,
    /// How much the user has tilted the camera on top of that.
    extra_tilt: f32,
    /// Whether what the user has turned and tilted is going back to normal.
    settling: bool,
    /// How fast the view moves to the right and forward, in views per second.
    speed: Vec2,
}

/// A change of the zoom that isn't finished yet.
struct Zooming {
    goal: f32,
    /// This place stays under the cursor.
    held: Vec3,
    cursor: Vec2,
}

/// What a view shows, as something to go to, or to come back to later.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    /// The map position in the middle of the window.
    pub center: Vec2,
    /// How many map pixels there are from the upper to the lower edge, seen from above.
    pub height: f32,
}

/// The same angle, from -180 to 180 degrees.
fn wrapped(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

/// A flight to another place that isn't over yet.
struct Flight {
    from: Shot,
    to: Shot,
    /// How far the view is tilted at both ends of the flight, if that changes on the way.
    tilts: Option<(f32, f32)>,
    /// The heading at the beginning, and how far the view turns from there, if it does.
    turns: Option<(f32, f32)>,
    /// Goes from 0 to 1, always at the same speed.
    way: f32,
}

impl Flight {
    /// How much of it is over, from 0 to 1. It begins and ends slowly.
    fn share(&self) -> f32 {
        smooth_step(0.0, 1.0, self.way)
    }

    /// How far the view is tilted at the moment, if that has something to do with the flight.
    fn tilt(&self) -> Option<f32> {
        let (from, to) = self.tilts?;
        Some(from.lerp(to, self.share()))
    }

    fn heading(&self) -> Option<f32> {
        let (from, turn) = self.turns?;
        Some(wrapped(from + turn * self.share()))
    }

    /// What the view shows at the moment.
    fn shot(&self) -> Shot {
        let Self { from, to, .. } = self;
        let share = self.share();
        // Seen in the window, it gets closer at a speed that has nothing to do with the zoom.
        let height = from.height * (to.height / from.height).powf(share);
        let center = if to.height < from.height {
            to.center + (from.center - to.center) * (1.0 - share) * height / from.height
        } else {
            from.center + (to.center - from.center) * share * height / to.height
        };
        Shot { center, height }
    }
}

/// How far things that lie over the map reach into the window, in window pixels. The map can be
/// moved out from under those at the sides. What is at the top and at the bottom is always there,
/// so the whole map fits between them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Covered {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

/// Where the camera is, and the directions that are forward, right and up from there.
struct Eye {
    place: Vec3,
    forward: Vec3,
    right: Vec3,
    up: Vec3,
}

impl Viewpoint {
    /// Shows the whole map.
    pub fn new(map: Vec2, window: Vec2) -> Self {
        Self {
            map,
            window,
            center: map / 2.0,
            ground: 0.0,
            covered: Covered::default(),
            zoom: 1.0,
            zooming: None,
            flight: None,
            heading: 0.0,
            tilts: 1.0,
            extra_tilt: 0.0,
            settling: false,
            speed: Vec2::ZERO,
        }
    }

    pub fn resize(&mut self, window: Vec2, covered: Covered) {
        self.window = window;
        self.covered = covered;
        self.zoom = self.zoom.min(self.max_zoom());
        self.look_at(self.center);
    }

    pub fn map(&self) -> Vec2 {
        self.map
    }

    /// Where the camera is.
    pub fn eye(&self) -> Vec3 {
        self.camera().place
    }

    /// The line of sight through a cursor position.
    pub fn sight(&self, cursor: Vec2) -> Sight {
        let eye = self.camera();
        let half_height = self.window.y / 2.0;
        let offset = (cursor - self.window / 2.0) / half_height * (FIELD_OF_VIEW / 2.0).tan();
        Sight {
            from: eye.place,
            direction: eye.forward + eye.right * offset.x - eye.up * offset.y,
        }
    }

    /// Something to hold on to at a cursor position, given the place on the ground that is seen
    /// there, if any.
    pub fn hold(&self, cursor: Vec2, seen: Option<Vec3>) -> Vec3 {
        // Mountains can be higher than the camera, and can't be held from below.
        let eye = self.eye().y;
        let height = seen.map_or(0.0, |place| place.y);
        let height = if height < self.ground.lerp(eye, 0.75) {
            height
        } else {
            self.ground
        };
        let position = self.position_at(cursor, height);
        Vec3::new(position.x, height, position.y)
    }

    /// The map position under the cursor for ground of a certain height. Toward the horizon,
    /// this stays closer than it should. See `FLATTEST`.
    fn position_at(&self, cursor: Vec2, height: f32) -> Vec2 {
        let Sight { from, direction } = self.sight(cursor);
        let direction = direction.normalize();
        let distance = (from.y - height) / (-direction.y).max(FLATTEST);
        (from + direction * distance).xz()
    }

    /// Centers the view on a map position, or gets as close to that as the edges of the map
    /// allow.
    pub fn look_at(&mut self, position: Vec2) {
        let (first, last) = self.centers();
        self.center = position.clamp(first, last);
    }

    /// Pans so that a place ends up under the cursor.
    pub fn drag_to(&mut self, held: Vec3, cursor: Vec2) {
        self.look_at(self.center + held.xz() - self.position_at(cursor, held.y));
    }

    /// Starts to zoom while holding a place under the cursor still. Zooming all the way out
    /// brings the usual view of the whole map back.
    pub fn zoom_by(&mut self, factor: f32, held: Vec3, cursor: Vec2) {
        let zoom = self.zooming.as_ref().map_or(self.zoom, |it| it.goal);
        let goal = (zoom * factor).clamp(1.0, self.max_zoom());
        if goal == 1.0 {
            self.settle();
        }
        self.stop_flying();
        self.zooming = Some(Zooming { goal, held, cursor });
    }

    /// What the view shows now.
    pub fn shot(&self) -> Shot {
        Shot {
            center: self.center,
            height: self.window.y / self.scale(),
        }
    }

    /// Starts to fly somewhere else. The user can end that by moving around.
    pub fn fly_to(&mut self, shot: Shot) {
        self.zooming = None;
        self.flight = Some(Flight {
            from: self.shot(),
            to: shot,
            tilts: None,
            turns: None,
            way: 0.0,
        });
    }

    /// The same, but the view has this tilt when it gets there, as an angle from straight down.
    pub fn fly_and_tilt_to(&mut self, shot: Shot, tilt: f32) {
        self.fly_to(shot);
        self.settling = false;
        let tilts = (self.tilt(), tilt);
        if let Some(flight) = &mut self.flight {
            flight.tilts = Some(tilts);
        }
    }

    /// The same, but the view also turns on the way, until this direction is up in the window. That
    /// is an angle clockwise from north.
    pub fn fly_around_to(&mut self, shot: Shot, tilt: f32, heading: f32) {
        self.fly_and_tilt_to(shot, tilt);
        let turns = (self.heading, wrapped(heading - self.heading));
        if let Some(flight) = &mut self.flight {
            flight.turns = Some(turns);
        }
    }

    pub fn stop_flying(&mut self) {
        self.flight = None;
    }

    /// Turns the view clockwise and tilts it toward the horizon.
    pub fn turn(&mut self, heading: f32, tilt: f32) {
        self.settling = false;
        self.heading = wrapped(self.heading + heading);
        // The user decides about that from now on.
        if let Some(flight) = &mut self.flight {
            flight.turns = None;
        }
        if tilt != 0.0 {
            let tilt = (self.tilt() + tilt).clamp(0.0, MAX_TILT);
            self.extra_tilt = tilt - self.tilts * self.usual_tilt();
        }
    }

    /// Starts to turn north again and to tilt as usual.
    pub fn settle(&mut self) {
        self.settling = true;
        if let Some(flight) = &mut self.flight {
            flight.turns = None;
        }
    }

    /// Lets the view go on for a moment. `flight` is where the user wants to move, to the right
    /// and forward, in views per second.
    pub fn advance(&mut self, seconds: f32, flight: Vec2, outlook: &Outlook, map: &WorldMap) {
        let share = |quickness: f32| 1.0 - (-quickness * seconds).exp();

        let tilts = if outlook.tilts { 1.0 } else { 0.0 };
        self.tilts += (tilts - self.tilts) * share(TURNING);
        if self.settling {
            self.heading *= 1.0 - share(TURNING);
            self.extra_tilt *= 1.0 - share(TURNING);
            if self.heading.abs().max(self.extra_tilt.abs()) < 1e-3 {
                (self.heading, self.extra_tilt) = (0.0, 0.0);
                self.settling = false;
            }
        }

        self.speed += (flight - self.speed) * share(SPEEDING_UP);
        if self.speed.length() < 1e-3 {
            self.speed = Vec2::ZERO;
        }
        let forward = Vec2::from_angle(self.heading - PI / 2.0);
        let velocity = self.speed.x * forward.perp() + self.speed.y * forward;
        let step = velocity * self.window.y / self.scale() * seconds;
        self.look_at(self.center + step);

        if let Some(flight) = &mut self.flight {
            flight.way = (flight.way + seconds / FLIGHT).min(1.0);
            let (shot, tilt) = (flight.shot(), flight.tilt());
            if let Some(heading) = flight.heading() {
                self.heading = heading;
            }
            if flight.way == 1.0 {
                self.flight = None;
            }
            let zoom = self.window.y / shot.height / self.fit_scale();
            self.zoom = zoom.clamp(1.0, self.max_zoom());
            if let Some(tilt) = tilt {
                self.extra_tilt = tilt - self.tilts * self.usual_tilt();
            }
            self.look_at(shot.center);
        }

        if let Some(zooming) = &mut self.zooming {
            zooming.held += Vec3::new(step.x, 0.0, step.y);
            let share = share(ZOOMING);
            let left = (zooming.goal / self.zoom).ln();
            let is_done = left.abs() < 2e-3;
            self.zoom = if is_done {
                zooming.goal
            } else {
                self.zoom * (left * share).exp()
            };
            if zooming.goal == 1.0 {
                let middle = self.middle();
                let share = if is_done { 1.0 } else { share };
                self.look_at(self.center.lerp(middle, share));
            } else {
                let (held, cursor) = (zooming.held, zooming.cursor);
                self.drag_to(held, cursor);
            }
            if is_done {
                self.zooming = None;
            }
        }

        self.ground += (self.clear_ground(map) - self.ground) * share(RISING);
        let eye = self.eye();
        let depth = height_at(map, eye.xz()) + 0.02 * self.distance() - eye.y;
        self.ground += depth.max(0.0);
        if let Some(Zooming { held, cursor, goal }) = self.zooming
            && goal != 1.0
        {
            self.drag_to(held, cursor);
        }
    }

    /// How high the ground in the middle of the window has to be taken to be, so that nothing
    /// is between it and the camera.
    fn clear_ground(&self, map: &WorldMap) -> f32 {
        let eye = self.eye();
        let height = eye.y - self.ground;
        let highest = (0..=PLACES)
            .map(|number| {
                let way = number as f32 / PLACES as f32;
                let position = self.center.lerp(eye.xz(), way);
                // The line of sight has some room below it.
                height_at(map, position) - 0.75 * height * way
            })
            .fold(0.0, f32::max);
        // It doesn't matter from far away, where the whole map should stay in place.
        highest * (1.0 - 1.0 / self.zoom)
    }

    /// The corners of the area that is in view, clockwise from the upper left one. They can be
    /// outside of the map. Where the view goes on to the horizon, the area ends before that.
    pub fn outline(&self) -> [Vec2; 4] {
        let Vec2 { x, y } = self.window;
        [
            Vec2::ZERO,
            Vec2::new(x, 0.0),
            self.window,
            Vec2::new(0.0, y),
        ]
        .map(|corner| self.position_at(corner, self.ground))
    }

    /// Window pixels per map pixel, in the middle of the window.
    pub fn scale(&self) -> f32 {
        self.fit_scale() * self.zoom
    }

    /// Window pixels per map pixel for something that is somewhere else. The place has to be ahead.
    pub fn scale_at(&self, place: Vec3) -> f32 {
        let eye = self.camera();
        let depth = (place - eye.place).dot(eye.forward) * (FIELD_OF_VIEW / 2.0).tan();
        self.window.y / 2.0 / depth
    }

    /// The direction along the ground that is up in the window.
    pub(crate) fn ahead(&self) -> Vec3 {
        let (east, north) = self.heading.sin_cos();
        Vec3::new(east, 0.0, -north)
    }

    /// The angle between the direction of the camera and straight down.
    pub fn tilt(&self) -> f32 {
        (self.tilts * self.usual_tilt() + self.extra_tilt).clamp(0.0, MAX_TILT)
    }

    fn usual_tilt(&self) -> f32 {
        let closest = self.max_zoom().min(TILTED_ZOOM);
        if closest <= 1.0 {
            return 0.0;
        }
        USUAL_TILT * smooth_step(0.0, 1.0, self.zoom.ln() / closest.ln())
    }

    /// The size of the part of the window that isn't covered at the top or at the bottom.
    fn free(&self) -> Vec2 {
        self.window - Vec2::new(0.0, self.covered.top + self.covered.bottom)
    }

    /// The map position to center the view on, so that the map is in the middle of that part.
    fn middle(&self) -> Vec2 {
        let lower = Vec2::new(0.0, self.covered.bottom - self.covered.top);
        self.map / 2.0 + lower / 2.0 / self.scale()
    }

    /// The first and last map position that the view can be centered on.
    ///
    /// Seen from above, they keep the space around the map out of the window. The map can't be
    /// moved away from the edges of the window, and where it is too small to reach them it
    /// stays in the middle. A view that is tilted or turned can be centered on the whole map.
    fn centers(&self) -> (Vec2, Vec2) {
        // A map edge stops this far inside the window, so that it can be seen. That is as
        // much space as there is around the whole map.
        let edge = (self.free() - self.map * self.fit_scale()).min_element() / 2.0;
        let edges_before = Vec2::new(self.covered.left.max(edge), edge);
        let edges_after = Vec2::new(self.covered.right.max(edge), edge);

        // Where the north-west corner of the map can be in the free part of the window.
        let room = self.free() - self.map * self.scale();
        let last_corner = (room / 2.0).max(edges_before);
        let first_corner = (room / 2.0).min(room - edges_after);

        let above = Vec2::new(0.0, self.covered.top);
        let center = |corner: Vec2| (self.window / 2.0 - above - corner) / self.scale();
        let turned = (self.heading.abs() / 0.5).min(1.0);
        let freedom = smooth_step(0.0, 0.4, self.tilt()).max(turned);
        (
            center(last_corner).lerp(Vec2::ZERO, freedom),
            center(first_corner).lerp(self.map, freedom),
        )
    }

    fn fit_scale(&self) -> f32 {
        (self.free() / self.map).min_element() / MARGIN
    }

    fn max_zoom(&self) -> f32 {
        (MAX_SCALE / self.fit_scale()).max(1.0)
    }

    /// How far the camera is from what is in the middle of the window.
    pub fn distance(&self) -> f32 {
        self.window.y / self.scale() / 2.0 / (FIELD_OF_VIEW / 2.0).tan()
    }

    fn camera(&self) -> Eye {
        let (east, north) = self.heading.sin_cos();
        let (flat, down) = self.tilt().sin_cos();
        let forward = Vec3::new(flat * east, -down, -flat * north);
        let right = Vec3::new(north, 0.0, east);
        let middle = Vec3::new(self.center.x, self.ground, self.center.y);
        Eye {
            place: middle - forward * self.distance(),
            forward,
            right,
            up: right.cross(forward),
        }
    }

    fn camera_transform(&self) -> Transform {
        let eye = self.camera();
        Transform::from_translation(to_world(eye.place, self.map)).looking_to(eye.forward, eye.up)
    }

    /// Where a place is in the window. The opposite of `sight`.
    pub fn cursor_at(&self, place: Vec3) -> Vec2 {
        let eye = self.camera();
        let offset = place - eye.place;
        let sideways = Vec2::new(offset.dot(eye.right), -offset.dot(eye.up));
        let depth = offset.dot(eye.forward) * (FIELD_OF_VIEW / 2.0).tan();
        self.window / 2.0 + sideways / depth * self.window.y / 2.0
    }

    /// Whether a place is in front of the camera, and not behind it.
    pub fn is_ahead(&self, place: Vec3) -> bool {
        let eye = self.camera();
        (place - eye.place).dot(eye.forward) > 0.0
    }

    #[cfg(test)]
    pub fn center(&self) -> Vec2 {
        self.center
    }

    /// Lets enough time pass for everything to get to where it should be.
    #[cfg(test)]
    pub fn finish(&mut self, outlook: &Outlook, map: &WorldMap) {
        for _ in 0..600 {
            self.advance(1.0 / 60.0, Vec2::ZERO, outlook, map);
        }
    }
}

/// The center of the map is the origin of the world.
pub fn to_world(place: Vec3, map: Vec2) -> Vec3 {
    place - Vec3::new(map.x / 2.0, 0.0, map.y / 2.0)
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        // Show the terrain colors exactly as they are defined.
        Tonemapping::None,
        DebandDither::Disabled,
        Projection::Perspective(PerspectiveProjection {
            fov: FIELD_OF_VIEW,
            ..default()
        }),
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

fn aim_camera(viewpoint: Res<Viewpoint>, mut camera: Single<&mut Transform, With<Camera3d>>) {
    camera.set_if_neq(viewpoint.camera_transform());
}

#[cfg(test)]
mod tests {
    use bevy::camera::CameraProjection;

    use super::*;
    use crate::map::Relief;

    const MAP: Vec2 = Vec2::new(1024.0, 768.0);
    const WINDOW: Vec2 = Vec2::new(1280.0, 720.0);

    const FROM_ABOVE: Outlook = Outlook { tilts: false };
    const TILTED: Outlook = Outlook { tilts: true };

    fn assert_near(a: Vec2, b: Vec2) {
        assert!(a.distance(b) < 0.05, "{a} is not close to {b}");
    }

    fn sea() -> WorldMap {
        WorldMap::new(MAP.x as u32, MAP.y as u32)
    }

    /// Zooms at a cursor position, on a map that is all sea.
    fn zoom(view: &mut Viewpoint, factor: f32, cursor: Vec2, outlook: &Outlook) {
        let held = view.hold(cursor, None);
        view.zoom_by(factor, held, cursor);
        view.finish(outlook, &sea());
    }

    /// The map positions in the upper left and the lower right corner of the window.
    fn corners(view: &Viewpoint) -> Rect {
        let [first, _, last, _] = view.outline();
        Rect::from_corners(first, last)
    }

    fn seen_at(view: &Viewpoint, position: Vec2) -> Vec2 {
        view.cursor_at(Vec3::new(position.x, 0.0, position.y))
    }

    #[test]
    fn starts_with_the_whole_map_in_view() {
        for map in [MAP, Vec2::new(8000.0, 10.0), Vec2::new(10.0, 8000.0)] {
            for window in [WINDOW, Vec2::new(500.0, 1400.0), Vec2::splat(300.0)] {
                let view = Viewpoint::new(map, window);
                let visible = corners(&view);
                assert!(visible.contains(Vec2::ZERO) && visible.contains(map));
                assert!(visible.center().distance(map / 2.0) < 0.001 * map.max_element());
                assert_eq!(view.tilt(), 0.0);
            }
        }
    }

    #[test]
    fn zooming_holds_the_place_under_the_cursor() {
        for outlook in [FROM_ABOVE, TILTED] {
            let mut view = Viewpoint::new(MAP, WINDOW);
            view.finish(&outlook, &sea());
            let cursor = Vec2::new(500.0, 500.0);
            let held = view.hold(cursor, None);
            view.zoom_by(3.0, held, cursor);
            view.finish(&outlook, &sea());
            assert_near(view.cursor_at(held), cursor);
            assert!((view.zoom - 3.0).abs() < 1e-3);

            // The edges of the map aren't in the way any more now.
            view.zoom_by(3.0, held, cursor);
            for _ in 0..60 {
                view.advance(0.01, Vec2::ZERO, &outlook, &sea());
                assert_near(view.cursor_at(held), cursor);
            }
        }
    }

    #[test]
    fn zoom_has_limits_and_brings_the_whole_map_back() {
        let mut view = Viewpoint::new(MAP, WINDOW);
        zoom(&mut view, 1e6, Vec2::new(900.0, 400.0), &TILTED);
        assert!((view.scale() - MAX_SCALE).abs() < 0.01);
        view.turn(2.0, 0.1);

        zoom(&mut view, 1e-6, Vec2::new(900.0, 100.0), &TILTED);
        assert_eq!((view.zoom, view.heading, view.tilt()), (1.0, 0.0, 0.0));
        assert_near(view.center, MAP / 2.0);
    }

    #[test]
    fn tilts_toward_the_horizon_when_it_gets_closer() {
        let mut view = Viewpoint::new(MAP, WINDOW);
        let mut before = view.tilt();
        for _ in 0..5 {
            zoom(&mut view, 1.6, WINDOW / 2.0, &TILTED);
            assert!(view.tilt() > before);
            before = view.tilt();
        }
        assert!((view.tilt() - USUAL_TILT).abs() < 1e-3);
        // The sky is at the top of the window, and the ground is everywhere else.
        assert!(view.sight(Vec2::new(640.0, 0.0)).direction.y > 0.0);
        assert!(view.sight(Vec2::new(640.0, 200.0)).direction.y < 0.0);

        view.finish(&FROM_ABOVE, &sea());
        assert!(view.tilt() < 1e-3);
    }

    #[test]
    fn the_space_around_the_map_stays_out_of_view_from_above() {
        let mut view = Viewpoint::new(MAP, WINDOW);
        zoom(&mut view, 4.0, WINDOW / 2.0, &FROM_ABOVE);
        for direction in [Vec2::ONE, Vec2::NEG_ONE, Vec2::new(1.0, -1.0)] {
            view.look_at(MAP / 2.0 + direction * 1e6);
            // The same narrow strip as around the whole map.
            let strip = (WINDOW.y - WINDOW.y / MARGIN) / 2.0 / view.scale();
            let corner = |rect: Rect| rect.center() + direction * rect.half_size();
            let map = Rect::from_corners(Vec2::ZERO, MAP);
            assert_near(corner(corners(&view)), corner(map) + direction * strip);
        }
    }

    #[test]
    fn a_map_that_is_narrower_than_the_window_stays_in_the_middle() {
        let window = Vec2::new(1644.0, 579.0);
        let mut view = Viewpoint::new(MAP, window);
        view.look_at(Vec2::ZERO);
        assert_near(view.center, MAP / 2.0);

        // Now it is too high for the window, but still not wide enough.
        zoom(&mut view, 1.5, window / 2.0, &FROM_ABOVE);
        view.look_at(Vec2::ZERO);
        assert!((view.center.x - MAP.x / 2.0).abs() < 0.05);
        assert!(seen_at(&view, Vec2::ZERO).y < 15.0);
    }

    #[test]
    fn the_map_can_be_moved_out_from_under_a_menu() {
        let mut view = Viewpoint::new(MAP, WINDOW);
        let covered = Covered {
            left: 350.0,
            right: 250.0,
            ..default()
        };
        for factor in [1.0, 1.3, 5.0] {
            zoom(&mut view, factor, WINDOW / 2.0, &FROM_ABOVE);
            view.resize(WINDOW, covered);
            view.look_at(Vec2::ZERO);
            assert!((seen_at(&view, Vec2::ZERO).x - covered.left).abs() < 0.05);
            view.look_at(MAP);
            assert!((seen_at(&view, MAP).x - (WINDOW.x - covered.right)).abs() < 0.05);

            // It goes back when the menu closes.
            view.look_at(Vec2::ZERO);
            view.resize(WINDOW, Covered::default());
            assert!(seen_at(&view, Vec2::ZERO).x < covered.left / 1.5);
        }
    }

    #[test]
    fn flights_get_where_they_should_and_back() {
        let mut view = Viewpoint::new(MAP, WINDOW);
        view.finish(&TILTED, &sea());
        let start = view.shot();
        let place = Vec2::new(300.0, 500.0);
        let close = Shot {
            center: place,
            height: 40.0,
        };
        let mut last = f32::MAX;
        view.fly_to(close);
        for _ in 0..200 {
            view.advance(1.0 / 60.0, Vec2::ZERO, &FROM_ABOVE, &sea());
            // Its goal is always closer to the middle of the window than before, once the edges
            // of the map aren't in the way any more.
            let distance = seen_at(&view, place).distance(WINDOW / 2.0);
            assert!(
                distance <= last + 0.01 || view.zoom < 1.5,
                "{distance} after {last}"
            );
            last = distance;
        }
        assert_near(view.center, place);
        assert!((view.shot().height - 40.0).abs() < 0.1);

        view.fly_to(start);
        view.finish(&TILTED, &sea());
        assert_near(view.center, start.center);
        assert!((view.shot().height - start.height).abs() < 0.1);
        assert_eq!(view.zoom, 1.0);
    }

    #[test]
    fn flights_can_tilt_the_view() {
        let mut view = Viewpoint::new(MAP, WINDOW);
        let shot = Shot {
            center: Vec2::new(300.0, 500.0),
            height: 200.0,
        };
        view.turn(0.5, 0.0);
        view.fly_and_tilt_to(shot, 1.1);
        view.finish(&TILTED, &sea());
        assert!((view.tilt() - 1.1).abs() < 1e-3);
        assert!((view.heading - 0.5).abs() < 1e-3);
        assert!((view.shot().height - 200.0).abs() < 0.1);
        // Without that, it tilts as usual.
        view.fly_to(Shot {
            height: 40.0,
            ..shot
        });
        view.finish(&TILTED, &sea());
        assert!(view.tilt() > 1.2);
    }

    #[test]
    fn nothing_is_hidden_at_the_top_or_at_the_bottom() {
        let covered = Covered {
            top: 40.0,
            bottom: 60.0,
            ..default()
        };
        let bottom = WINDOW.y - covered.bottom;
        let mut view = Viewpoint::new(MAP, WINDOW);
        view.resize(WINDOW, covered);
        let is_in_the_middle = |view: &Viewpoint| {
            let [north, south] = [Vec2::ZERO, MAP].map(|corner| seen_at(view, corner));
            let above = north.y - covered.top;
            assert!(above > 5.0 && (above - (bottom - south.y)).abs() < 0.05);
            assert!((north.x - (WINDOW.x - south.x)).abs() < 0.05);
        };
        is_in_the_middle(&view);

        zoom(&mut view, 5.0, WINDOW / 2.0, &FROM_ABOVE);
        view.look_at(MAP);
        let edge = bottom - seen_at(&view, MAP).y;
        assert!((5.0..20.0).contains(&edge), "{edge}");
        view.look_at(Vec2::ZERO);
        let edge = seen_at(&view, Vec2::ZERO).y - covered.top;
        assert!((5.0..20.0).contains(&edge), "{edge}");
        // Zoomed out, the map comes back to the same place, even from a view that is tilted.
        zoom(&mut view, 3.0, WINDOW / 2.0, &TILTED);
        zoom(&mut view, 1e-6, WINDOW / 2.0, &TILTED);
        is_in_the_middle(&view);
    }

    #[test]
    fn flies_to_where_the_view_is_turned() {
        let mut view = Viewpoint::new(MAP, WINDOW);
        zoom(&mut view, 8.0, WINDOW / 2.0, &TILTED);
        for (heading, expected) in [(0.0, Vec2::NEG_Y), (PI / 2.0, Vec2::X), (PI, Vec2::Y)] {
            view.look_at(MAP / 2.0);
            view.turn(heading - view.heading, 0.0);
            for _ in 0..30 {
                view.advance(0.02, Vec2::Y, &TILTED, &sea());
            }
            let way = view.center - MAP / 2.0;
            assert!(way.length() > 20.0 && way.normalize().dot(expected) > 0.999);
            // What lies ahead is further up in the window.
            let ahead = seen_at(&view, view.center + 10.0 * expected);
            assert!(ahead.y < WINDOW.y / 2.0 - 10.0 && (ahead.x - WINDOW.x / 2.0).abs() < 0.1);
            view.speed = Vec2::ZERO;
        }
    }

    #[test]
    fn rises_over_mountains() {
        let mut map = sea();
        let mut relief = Relief::flat(map.elevations().len());
        // A steep wall from west to east.
        for y in 380..400 {
            let row = map.index(0, y)..map.index(0, y + 1);
            relief.elevations[row].fill(3000);
        }
        map.set_land(vec![true; map.elevations().len()], relief);

        let mut view = Viewpoint::new(MAP, WINDOW);
        view.look_at(Vec2::new(512.0, 420.0));
        view.zoom_by(1e6, Vec3::new(512.0, 0.0, 420.0), WINDOW / 2.0);
        for frame in 0..1000 {
            let flight = Vec2::new(0.0, if frame < 100 { 0.0 } else { 0.5 });
            view.advance(1.0 / 60.0, flight, &TILTED, &map);
            let eye = view.eye();
            assert!(eye.y > height_at(&map, eye.xz()), "{eye} in frame {frame}");
        }
        // It has got to the other side.
        assert!(view.center.y < 360.0, "{}", view.center);
    }

    #[test]
    fn holds_on_to_what_is_under_the_cursor() {
        let mut view = Viewpoint::new(MAP, WINDOW);
        zoom(&mut view, 6.0, WINDOW / 2.0, &TILTED);
        view.turn(0.7, 0.0);
        let held = view.hold(Vec2::new(300.0, 600.0), None);
        for cursor in [Vec2::new(500.0, 300.0), Vec2::new(900.0, 650.0)] {
            view.drag_to(held, cursor);
            assert_near(view.cursor_at(held), cursor);
        }

        // Dragging the sky doesn't throw the view across the map.
        let before = view.center;
        let held = view.hold(Vec2::new(640.0, 5.0), None);
        view.drag_to(held, Vec2::new(650.0, 1.0));
        assert!(view.center.distance(before) < 100.0);
    }

    /// The controls work out places on their own, so they must agree with the camera.
    #[test]
    fn the_camera_draws_places_where_the_controls_expect_them() {
        for (factor, heading) in [(1.0, 0.0), (2.5, 0.0), (9.0, 0.8), (20.0, -2.5)] {
            let mut view = Viewpoint::new(MAP, WINDOW);
            zoom(&mut view, factor, Vec2::new(500.0, 300.0), &TILTED);
            view.turn(heading, 0.0);

            let lens = PerspectiveProjection {
                fov: FIELD_OF_VIEW,
                aspect_ratio: WINDOW.x / WINDOW.y,
                ..default()
            };
            let clip_from_world =
                lens.get_clip_from_view() * view.camera_transform().to_matrix().inverse();
            for cursor in [Vec2::new(0.0, 250.0), WINDOW, Vec2::new(200.0, 650.0)] {
                let place = view.hold(cursor, Some(Vec3::Y));
                let ndc = clip_from_world.project_point3(to_world(place, MAP));
                let drawn_at = (ndc.truncate() * Vec2::new(0.5, -0.5) + 0.5) * WINDOW;
                assert_near(drawn_at, cursor);
                assert_near(view.cursor_at(place), cursor);
            }
        }
    }

    #[test]
    fn a_flight_can_turn_the_view() {
        let map = WorldMap::new(200, 150);
        let start = || {
            let mut view = Viewpoint::new(Vec2::new(200.0, 150.0), Vec2::new(1000.0, 750.0));
            view.turn(3.0, 0.0);
            let center = Vec2::new(100.0, 75.0);
            let shot = Shot {
                center,
                height: 40.0,
            };
            view.fly_around_to(shot, 1.0, -3.0);
            view
        };
        let go_on = |view: &mut Viewpoint, seconds: f32| {
            view.advance(seconds, Vec2::ZERO, &Outlook::default(), &map);
        };
        // It takes the shorter way, over the south.
        let mut view = start();
        go_on(&mut view, FLIGHT / 2.0);
        assert!(view.heading.abs() > 3.1, "{}", view.heading);
        go_on(&mut view, FLIGHT);
        assert!((view.heading + 3.0).abs() < 1e-3, "{}", view.heading);
        assert!((view.tilt() - 1.0).abs() < 0.01);

        // The user can turn it on the way.
        let mut view = start();
        view.turn(1.0, 0.0);
        let heading = view.heading;
        go_on(&mut view, FLIGHT);
        assert_eq!(view.heading, heading);
    }
}
