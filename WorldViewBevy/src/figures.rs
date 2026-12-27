//! Figures of people and others who are on the map one by one, such as ships.
//!
//! From any height above a few houses, they would be too small to see. So they get somewhat larger
//! the further away they are, up to a few times their size. Those that stand upright also lean back
//! when they are seen from above.

use std::f32::consts::PI;

use bevy::prelude::*;

use crate::{
    Step,
    camera::{Viewpoint, to_world},
    map::WorldMap,
    models::{Model, Shape},
    sight::{height_at, is_behind_land},
};

/// When a figure would be lower than this in the window, in window pixels, it begins to grow.
const SMALLEST: f32 = 46.0;

/// How much of what it loses with distance a figure gets back by growing, from none at 0 to all of
/// it at 1.
const GROWTH: f32 = 0.5;

/// How many times its usual size a figure grows to at most. Further away than that, it gets smaller
/// in the window like everything else.
const LARGEST: f32 = 4.0;

/// How far beside the middle of a figure the cursor can always be and still mean it, in window
/// pixels.
const EASY: f32 = 8.0;

/// How much larger than usual a figure can be and still stand right on the ground. From there on,
/// it is closer to the camera than that.
const ON_GROUND: f32 = 2.0;

/// How far its head and the camera are apart at least, seen from its feet.
const STEEPEST: f32 = 55.0 * PI / 180.0;

/// How far a figure reaches from its middle to the sides, compared to how high it is. What is
/// longer than it is high has the other number, which is compared to how long it is.
const BREADTH: f32 = 0.3;
const HALF: f32 = 0.42;

pub struct FiguresPlugin;

impl Plugin for FiguresPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            pose_figures
                .in_set(Step::Show)
                .run_if(resource_exists::<Viewpoint>)
                .run_if(resource_exists::<WorldMap>),
        );
    }
}

/// Marks a `Model` that is somebody's figure.
#[derive(Component, Default)]
pub struct Figure;

/// How a figure stands on the map at the moment. `sight.rs` explains places.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub feet: Vec3,
    pub head: Vec3,
    /// How far it reaches from its middle to the sides, in map pixels.
    pub breadth: f32,
    /// How large it is, compared to how it was made.
    size: f32,
    /// How many times its usual size it has in the window. Others that belong to it have to be this
    /// much further away than usual, so that none of them is in front of the other.
    pub growth: f32,
    /// Whether it is so far away that it has stopped growing, and gets smaller like everything
    /// else.
    pub is_far: bool,
}

impl Pose {
    pub fn new(model: &Model, shape: &Shape, viewpoint: &Viewpoint, map: &WorldMap) -> Self {
        let feet = feet_of(model, map);
        let height = model.size * shape.max.y;
        let length = model.size * (shape.max - shape.min).xz().max_element();
        let is_long = length > height;
        let lean = match is_long {
            true => 0.0,
            false => (STEEPEST - viewpoint.tilt()).max(0.0),
        };
        let up = lean.cos() * Vec3::Y + lean.sin() * viewpoint.ahead();
        let needed = SMALLEST / viewpoint.scale_at(feet) / height;
        let larger = larger_at(needed);
        let is_far = larger >= LARGEST;

        // It comes a bit closer to the camera, without any difference in the window. Its heels are
        // on the ground then when it leans back, and if it is a lot larger than what is around it,
        // none of that reaches into it.
        let way = viewpoint.eye() - feet;
        let depth = shape.min.abs().max(shape.max.abs()).xz().max_element();
        let growth = larger;
        let nearer =
            (larger - ON_GROUND).max(0.0) * height + lean.sin() * larger * model.size * depth;
        let share = (nearer / way.length()).min(0.5);
        let larger = larger * (1.0 - share);
        let feet = feet + share * way;
        let breadth = if is_long {
            HALF * length
        } else {
            BREADTH * height
        };
        Self {
            feet,
            head: feet + larger * height * up,
            breadth: larger * breadth,
            size: larger * model.size,
            growth,
            is_far,
        }
    }

    fn transform(&self, model: &Model, map: Vec2) -> Transform {
        let up = (self.head - self.feet).normalize_or(Vec3::Y);
        Transform {
            translation: to_world(self.feet, map),
            rotation: Quat::from_rotation_arc(Vec3::Y, up) * model.rotation(),
            scale: Vec3::splat(self.size),
        }
    }
}

/// How many times its usual size a figure is, if it would have to be this many times as large to
/// stay as high as `SMALLEST` in the window.
fn larger_at(needed: f32) -> f32 {
    needed.max(1.0).powf(GROWTH).min(LARGEST)
}

fn pose_figures(
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    mut figures: Query<(&Model, Option<&Shape>, &mut Transform), With<Figure>>,
) {
    for (model, shape, mut transform) in &mut figures {
        let feet = feet_of(model, &map);
        transform.set_if_neq(match shape {
            Some(shape) if viewpoint.is_ahead(feet) => {
                Pose::new(model, shape, &viewpoint, &map).transform(model, map.size())
            }
            // It isn't loaded yet, or it is behind the camera.
            _ => Transform {
                translation: to_world(feet, map.size()),
                rotation: model.rotation(),
                scale: Vec3::splat(model.size),
            },
        });
    }
}

fn feet_of(model: &Model, map: &WorldMap) -> Vec3 {
    let height = height_at(map, model.place) + model.lift;
    model.place.extend(height).xzy()
}

/// The figure under the cursor, with how it stands there. If there are several, it is the one in
/// front. Mountains can hide them.
pub fn figure_at<'a, T>(
    figures: impl IntoIterator<Item = (T, &'a Model, &'a Shape)>,
    cursor: Vec2,
    viewpoint: &Viewpoint,
    map: &WorldMap,
) -> Option<(T, Pose)> {
    let eye = viewpoint.eye();
    figures
        .into_iter()
        .filter(|(_, model, _)| viewpoint.is_ahead(feet_of(model, map)))
        .map(|(tag, model, shape)| (tag, Pose::new(model, shape, viewpoint, map)))
        .filter(|(_, pose)| {
            let [feet, head] = [pose.feet, pose.head].map(|it| viewpoint.cursor_at(it));
            let up = head - feet;
            // From straight above, both can be in the same place.
            let share = (cursor - feet).dot(up) / up.length_squared().max(1e-3);
            let nearest = feet + share.clamp(0.0, 1.0) * up;
            let beside = (pose.breadth * viewpoint.scale_at(pose.feet)).max(EASY);
            nearest.distance(cursor) < beside && !is_behind_land(map, eye, pose.head)
        })
        .min_by(|(_, a), (_, b)| eye.distance(a.feet).total_cmp(&eye.distance(b.feet)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        camera::{Outlook, Shot},
        map::Relief,
    };

    const SIZE: Vec2 = Vec2::new(200.0, 150.0);

    fn flat() -> WorldMap {
        let mut map = WorldMap::new(200, 150);
        let pixels = 200 * 150;
        map.set_land(vec![true; pixels], Relief::flat(pixels));
        map
    }

    /// Looks at a place from as close up as this many map pixels in the window are.
    fn viewpoint(map: &WorldMap, center: Vec2, height: f32) -> Viewpoint {
        let mut viewpoint = Viewpoint::new(SIZE, 5.0 * SIZE);
        viewpoint.fly_to(Shot { center, height });
        viewpoint.finish(&Outlook::default(), map);
        viewpoint
    }

    fn person(x: f32, y: f32) -> Model {
        Model {
            name: "individual".into(),
            place: Vec2::new(x, y),
            heading: PI,
            size: 1.0,
            lift: 0.0,
        }
    }

    fn shape() -> Shape {
        let corners = [Vec3::new(-0.2, 0.0, -0.2), Vec3::new(0.2, 0.8, 0.2)];
        Shape::around(&corners).unwrap()
    }

    #[test]
    fn figures_grow_a_little_and_then_stop() {
        assert_eq!(larger_at(0.5), 1.0);
        assert_eq!(larger_at(4.0), 2.0);
        assert_eq!(larger_at(16.0), LARGEST);
        assert_eq!(larger_at(400.0), LARGEST);

        let map = flat();
        let model = person(100.0, 70.0);
        let height = |pose: Pose, viewpoint: &Viewpoint| {
            let [feet, head] = [pose.feet, pose.head].map(|it| viewpoint.cursor_at(it));
            assert!(head.y < feet.y && (head.x - feet.x).abs() < 1.0);
            feet.y - head.y
        };
        for (view, leans) in [(150.0, true), (60.0, true), (10.0, false)] {
            let viewpoint = viewpoint(&map, model.place, view);
            let pose = Pose::new(&model, &shape(), &viewpoint, &map);
            // Its feet are where they should be, seen from there.
            let feet = viewpoint.cursor_at(Vec3::new(100.0, pose.feet.y.min(0.0), 70.0));
            let height = height(pose, &viewpoint);
            assert!(viewpoint.cursor_at(pose.feet).distance(feet) < 1.0);
            assert!(height < 1.1 * SMALLEST, "{height}");
            let up = (pose.head - pose.feet).normalize();
            assert_eq!(up.y < 0.999, leans, "{up}");
            assert!((1.0..=LARGEST).contains(&pose.size));
            assert!((pose.size..=LARGEST).contains(&pose.growth));
            assert!(!pose.is_far);
        }
        // A small one is soon too far away to grow any more.
        let small = Model { size: 0.2, ..model };
        let viewpoint = viewpoint(&map, small.place, 2000.0);
        assert!(Pose::new(&small, &shape(), &viewpoint, &map).is_far);
    }

    #[test]
    fn finds_the_figure_under_the_cursor() {
        let map = flat();
        let viewpoint = viewpoint(&map, Vec2::new(100.0, 70.0), 40.0);
        let models = [
            person(100.0, 70.0),
            person(100.0, 71.0),
            person(110.0, 70.0),
        ];
        let shape = shape();
        let find = |cursor: Vec2| {
            let figures = models.iter().enumerate();
            let figures = figures.map(|(number, model)| (number, model, &shape));
            figure_at(figures, cursor, &viewpoint, &map).map(|it| it.0)
        };
        let middle = |number: usize| {
            let pose = Pose::new(&models[number], &shape, &viewpoint, &map);
            viewpoint.cursor_at(pose.feet.midpoint(pose.head))
        };
        assert_eq!(find(middle(2)), Some(2));
        assert_eq!(find(middle(2) + Vec2::new(30.0, 0.0)), None);
        assert_eq!(find(middle(2) - Vec2::new(0.0, 60.0)), None);
        // One is in front of the other.
        assert_eq!(find(middle(0)), Some(1));
        assert_eq!(find(middle(1)), Some(1));
    }
}
