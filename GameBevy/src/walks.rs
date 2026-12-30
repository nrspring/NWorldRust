//! Shows units on their way. In the saved game, they are at their goal at once. On the map, their
//! figure walks or sails there, over bridges as well.

use std::f32::consts::{PI, TAU};

use bevy::{prelude::*, time::Real};
use world_view_bevy::{Step, map::WorldMap, models::Model, roads::Crossing, sight::height_at};

use crate::people::ShowPeople;

/// How fast they walk, in map pixels for each second, and how many seconds they need at least and
/// at most.
const SPEED: f32 = 3.5;
const SHORTEST: f32 = 0.5;
const LONGEST: f32 = 5.0;

/// How quickly they turn to where they are going.
const TURNING: f32 = 12.0;

/// How far ahead the place is that they look at, in map pixels.
const AHEAD: f32 = 0.3;

pub struct WalksPlugin;

impl Plugin for WalksPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            walk.run_if(resource_exists::<WorldMap>)
                .in_set(Walks)
                .after(ShowPeople)
                .before(Step::Draw),
        );
    }
}

/// When those who are on their way get further.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Walks;

/// The way of a figure. It is there until they have arrived.
#[derive(Component, Debug)]
pub struct Walk {
    /// Places that are close to each other, and how far it is to each of them.
    places: Vec<(f32, Vec2)>,
    /// The bridges that could be on the way.
    bridges: Vec<Crossing>,
    /// How long they have been walking, and how long it takes in all, in seconds.
    age: f32,
    time: f32,
}

impl Walk {
    pub fn new(places: Vec<Vec2>, bridges: Vec<Crossing>) -> Self {
        let mut length = 0.0;
        let mut last = places.first().copied().unwrap_or_default();
        let places = places.into_iter().map(|place| {
            length += last.distance(place);
            last = place;
            (length, place)
        });
        let places = places.collect();
        Self {
            places,
            bridges,
            age: 0.0,
            time: (length / SPEED).clamp(SHORTEST, LONGEST),
        }
    }

    /// The same way, but they are so many times as fast.
    pub fn hurried(self, times: f32) -> Self {
        Self {
            time: self.time / times,
            ..self
        }
    }

    pub fn goal(&self) -> Option<Vec2> {
        self.places.last().map(|it| it.1)
    }

    fn length(&self) -> f32 {
        self.places.last().map_or(0.0, |it| it.0)
    }

    /// How far they have come. They begin and end slowly.
    fn gone(&self) -> f32 {
        let share = (self.age / self.time).min(1.0);
        share * share * (3.0 - 2.0 * share) * self.length()
    }

    /// The place that is this far from the beginning.
    fn at(&self, way: f32) -> Option<Vec2> {
        let next = self.places.partition_point(|it| it.0 < way);
        let Some((to, there)) = self.places.get(next) else {
            return self.goal();
        };
        let (from, here) = self.places[next.saturating_sub(1)];
        let share = (way - from) / (to - from).max(1e-6);
        Some(here.lerp(*there, share.clamp(0.0, 1.0)))
    }

    /// The part of the way that is still ahead of them.
    pub fn rest(&self) -> Vec<Vec2> {
        let gone = self.gone();
        let later = self.places.iter().filter(|it| it.0 > gone).map(|it| it.1);
        self.at(gone).into_iter().chain(later).collect()
    }
}

fn walk(
    time: Res<Time<Real>>,
    map: Res<WorldMap>,
    mut figures: Query<(Entity, &mut Walk, &mut Model)>,
    mut commands: Commands,
) {
    // Finding the way can take a moment.
    let passed = time.delta_secs().min(0.05);
    for (figure, mut walk, mut model) in &mut figures {
        walk.age += passed;
        let gone = walk.gone();
        let (Some(place), Some(next)) = (walk.at(gone), walk.at(gone + AHEAD)) else {
            commands.entity(figure).remove::<Walk>();
            continue;
        };
        let way = next - place;
        if way.length() > 0.01 {
            let wanted = way.x.atan2(-way.y);
            let turn = (wanted - model.heading + PI).rem_euclid(TAU) - PI;
            model.heading += turn * (1.0 - (-TURNING * passed).exp());
        }
        model.place = place;
        model.lift = lift_at(&walk.bridges, &map, place);
        if walk.age >= walk.time {
            // They always arrive exactly at the goal.
            model.place = walk.goal().unwrap_or(place);
            model.lift = 0.0;
            commands.entity(figure).remove::<Walk>();
        }
    }
}

/// How far somebody is above the ground, because there is a bridge.
fn lift_at(bridges: &[Crossing], map: &WorldMap, place: Vec2) -> f32 {
    let mut heights = bridges.iter().filter_map(|it| it.height_at(map, place));
    let height = heights.next().unwrap_or(f32::NEG_INFINITY);
    (height - height_at(map, place)).max(0.0)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::founding::tests::map;

    const START: Vec2 = Vec2::new(20.0, 30.0);

    fn walking(places: Vec<Vec2>, bridges: Vec<Crossing>) -> (App, Entity) {
        let mut app = App::new();
        app.insert_resource(map())
            .init_resource::<Time<Real>>()
            .add_plugins(WalksPlugin);
        let model = Model {
            name: "individual".into(),
            place: START,
            heading: 0.0,
            size: 1.0,
            lift: 0.0,
        };
        let figure = app.world_mut().spawn((model, Walk::new(places, bridges)));
        let figure = figure.id();
        (app, figure)
    }

    /// Goes on for as many frames, and says where the figure is after each of them.
    fn follow(app: &mut App, figure: Entity, frames: usize) -> Vec<Model> {
        let frames = (0..frames).map(|_| {
            let mut time = app.world_mut().resource_mut::<Time<Real>>();
            time.advance_by(Duration::from_millis(20));
            app.update();
            app.world().get::<Model>(figure).unwrap().clone()
        });
        frames.collect()
    }

    #[test]
    fn figures_walk_to_their_goal() {
        let corner = START + Vec2::new(4.0, 0.0);
        let goal = corner + Vec2::new(0.0, 3.0);
        let (mut app, figure) = walking(vec![START, corner, goal], Vec::new());
        // That takes two seconds.
        let models = follow(&mut app, figure, 99);
        assert!(app.world().get::<Walk>(figure).is_some());
        let steps = models.windows(2);
        assert!(
            steps
                .into_iter()
                .all(|it| it[0].place.distance(it[1].place) < 0.12)
        );
        let on_line = |place: Vec2| (place.y - 30.0).abs() < 0.01 || (place.x - 24.0).abs() < 0.01;
        assert!(models.iter().all(|it| on_line(it.place) && it.lift == 0.0));
        // They look to the east, and then to the south.
        assert!((models[40].heading - PI / 2.0).abs() < 0.1);
        let last = follow(&mut app, figure, 3).pop().unwrap();
        assert_eq!(last.place, goal);
        assert!((last.heading - PI).abs() < 0.1);
        assert!(app.world().get::<Walk>(figure).is_none());
    }

    #[test]
    fn a_way_can_go_on() {
        let goal = START + Vec2::new(7.0, 0.0);
        let (mut app, figure) = walking(vec![START, goal], Vec::new());
        let place = follow(&mut app, figure, 50).pop().unwrap().place;
        let mut rest = app.world().get::<Walk>(figure).unwrap().rest();
        assert!(rest[0].distance(place) < 1e-3 && rest[0].x > 22.0);
        assert_eq!(rest.pop(), Some(goal));
    }

    #[test]
    fn a_bridge_carries_them() {
        let bridge = Crossing {
            middle: START + Vec2::new(5.0, 0.0),
            ahead: Vec2::X,
            width: 3.0,
            reach: 1.75,
        };
        let goal = START + Vec2::new(10.0, 0.0);
        let (mut app, figure) = walking(vec![START, goal], vec![bridge]);
        let models = follow(&mut app, figure, 160);
        for model in models {
            let is_on_it = (model.place.x - bridge.middle.x).abs() < 1.7;
            let is_off = (model.place.x - bridge.middle.x).abs() > 2.6;
            assert!(!is_on_it || model.lift > 0.2, "{model:?}");
            assert!(!is_off || model.lift == 0.0, "{model:?}");
        }
    }
}
