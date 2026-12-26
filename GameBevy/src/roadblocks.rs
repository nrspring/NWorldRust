//! Roadblocks. As long as there is one on a piece of a road or path, that piece is of no use:
//! `supply.rs` finds no way over it or past it, and it doesn't take people further than the land
//! around it. A click on a road puts one there, and another click takes it away again.
//! `build_dialog.rs` begins with that, and it goes on until the player ends it.

use std::f32::consts::PI;

use bevy::prelude::*;
use world_view_bevy::{
    Step as Phase,
    camera::Viewpoint,
    controls::{Clicks, Pointer},
    figures::{Figure, figure_at},
    map::WorldMap,
    model_files::ModelFiles,
    models::{Model, Shape},
    road_building::RoadTools,
    roads::{Bridge, Crossing, Road, RoadPlans},
    sight::meet,
};

use crate::{
    aim::{Aiming, Ring},
    day,
    founding::{Founding, Step},
    game::Game,
    ground,
    roads::{SavedRoad, SavedRoads},
};

/// The model for all of them, which the game brings along.
const MODEL: &str = "roadblock";

/// The ring around the place where a click would put one or take one away.
pub const RING: Ring = Ring {
    reach: 0.9,
    smallest: 10.0,
};

/// How far a roadblock stays away from both ends of its piece, so that it is clear which one it is
/// for, and from bridges, in map pixels.
const FROM_ENDS: f32 = 1.5;
const FROM_BRIDGES: f32 = 0.8;

/// How far a roadblock turns away from the player at most, in radians. On a road that goes across
/// the window, it would be hard to tell from the side what it is, so it stands there at an angle.
const MOST_TURN: f32 = 0.8;

/// How far apart the places are where there can be one, in map pixels.
const STEP: f32 = 0.1;

pub struct RoadblocksPlugin;

impl Plugin for RoadblocksPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Blocking>()
            .add_systems(Startup, bring_model.run_if(resource_exists::<ModelFiles>))
            .add_systems(
                Update,
                (
                    point.in_set(Aiming::Aim),
                    use_click.in_set(Aiming::Click),
                    mark.run_if(resource_changed::<Blocking>)
                        .in_set(Aiming::Show),
                    show_roadblocks
                        .run_if(resource_exists::<Game>)
                        .run_if(resource_exists::<WorldMap>)
                        .after(Aiming::Show)
                        .before(Phase::Draw),
                ),
            );
    }
}

fn bring_model(mut files: ResMut<ModelFiles>) {
    files.bring(MODEL, include_bytes!("../assets/models/roadblock.glb"));
}

/// The road that the cursor is on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Aimed {
    /// The same road on the map.
    entity: Entity,
    road: day::Road,
    /// Where its roadblock is, or would be.
    place: Vec2,
}

/// What the player wants to do with roadblocks.
#[derive(Resource, Default, PartialEq)]
pub struct Blocking {
    aimed: Option<Aimed>,
    /// Why nothing can be done about that road.
    trouble: Option<String>,
    /// Why the last click didn't do anything. Another click tries it again.
    refusal: Option<String>,
    /// What a click would do, in words.
    pub note: Option<String>,
}

impl Blocking {
    pub fn trouble(&self) -> Option<&String> {
        self.trouble.as_ref().or(self.refusal.as_ref())
    }

    /// The road that a click would do something about.
    fn possible(&self) -> Option<Aimed> {
        self.aimed.filter(|_| self.trouble.is_none())
    }

    /// Where a click would do something, and whether it would open the road again.
    pub fn spot(&self) -> Option<(Vec2, bool)> {
        let aimed = self.possible()?;
        Some((aimed.place, aimed.road.roadblock.is_some()))
    }
}

/// A roadblock on the map, with the road that it is on.
#[derive(Component)]
struct Roadblock(Entity);

/// Finds out what a click would do.
fn point(
    founding: Res<Founding>,
    game: Res<Game>,
    pointer: Pointer,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    plans: Res<RoadPlans>,
    roads: SavedRoads,
    bridges: Query<&Bridge>,
    roadblocks: Query<(&Roadblock, &Model, &Shape)>,
    mut blocking: ResMut<Blocking>,
) {
    let is_wanted = founding.step == Some(Step::Roadblock) && pointer.is_on_map();
    let cursor = pointer.position().filter(|_| is_wanted);
    let aimed = cursor.and_then(|cursor| {
        // From afar, a roadblock is a lot larger than the road.
        let figures = roadblocks.iter();
        let figures = figures.map(|(roadblock, model, shape)| (roadblock.0, model, shape));
        let there = figure_at(figures, cursor, &viewpoint, &map);
        let there = there.and_then(|(road, _)| roads.all.get(road).ok());
        let there = there.map(|(entity, _, saved)| (entity, saved.0));
        let (entity, road) = there.or_else(|| roads.at(cursor, &plans))?;
        let place = match road.roadblock {
            Some(place) => place.into(),
            None => {
                let line = plans.line(roads.all.get(entity).ok()?.1.segment)?;
                let bridges: Vec<_> = bridges.iter().map(|it| it.crossing).collect();
                let near = meet(&map, viewpoint.sight(cursor))?.xz();
                ground::rounded(spot_on(&line, &bridges, near)?)
            }
        };
        Some(Aimed {
            entity,
            road,
            place,
        })
    });
    let result = aimed.map_or(Ok(()), |it| game.day().check_region(Some(it.road.region)));
    let is_same = aimed.map(|it| it.entity) == blocking.aimed.map(|it| it.entity);
    let refusal = blocking.refusal.clone().filter(|_| is_same);
    let note = aimed.map(|it| {
        let noun = day::noun(&[it.road]);
        match it.road.roadblock {
            Some(_) => format!("Opens this {noun} again"),
            None => format!("Blocks this {noun}"),
        }
    });
    blocking.set_if_neq(Blocking {
        aimed,
        trouble: result.err(),
        refusal,
        note,
    });
}

/// The best place for a roadblock on a road that is close to a map position. If there isn't enough
/// room, it is in the middle.
fn spot_on(line: &[Vec2], bridges: &[Crossing], near: Vec2) -> Option<Vec2> {
    let mut places = Vec::new();
    for ends in line.windows(2) {
        let steps = (ends[0].distance(ends[1]) / STEP).ceil() as usize;
        let shares = (0..steps).map(|step| step as f32 / steps as f32);
        places.extend(shares.map(|share| ends[0].lerp(ends[1], share)));
    }
    places.extend(line.last());
    let is_free = |place: &Vec2| {
        let mut bridges = bridges.iter();
        bridges.all(|it| nearest_on(it.ends(), *place).distance(*place) > FROM_BRIDGES)
    };
    let ends = (FROM_ENDS / STEP) as usize;
    let inner = places.len().saturating_sub(2 * ends);
    let inner = places.iter().copied().skip(ends).take(inner);
    let best = inner.filter(is_free).min_by(|a, b| {
        let [a, b] = [a, b].map(|it| it.distance(near));
        a.total_cmp(&b)
    });
    best.or_else(|| places.get(places.len() / 2).copied())
}

/// The place on a straight line that is the closest to another one.
fn nearest_on([from, to]: [Vec2; 2], place: Vec2) -> Vec2 {
    let way = to - from;
    let share = (place - from).dot(way) / way.length_squared().max(1e-6);
    from + share.clamp(0.0, 1.0) * way
}

fn use_click(
    founding: Res<Founding>,
    mut clicks: Clicks,
    mut game: ResMut<Game>,
    mut blocking: ResMut<Blocking>,
) {
    let is_wanted = founding.step == Some(Step::Roadblock);
    if clicks.next(is_wanted).is_none() {
        return;
    }
    if let Some(Aimed { road, place, .. }) = blocking.possible() {
        let place = road.roadblock.is_none().then_some(place);
        blocking.refusal = game.change(|day| day.block_road(road, place)).err();
    }
}

/// Makes the road red that a click would block.
fn mark(blocking: Res<Blocking>, mut tools: ResMut<RoadTools>) {
    let aimed = blocking.possible();
    let marked = aimed.filter(|it| it.road.roadblock.is_none());
    tools.marked = marked.map(|it| it.entity);
}

/// Where a roadblock stands on a road, and where its front faces. That is along the road, as far as
/// `MOST_TURN` allows it, and more to the south than to the north.
fn stand_on(line: &[Vec2], place: Vec2) -> Option<(Vec2, f32)> {
    let parts = line.windows(2).map(|ends| [ends[0], ends[1]]);
    let spots = parts.map(|ends| (nearest_on(ends, place), ends[1] - ends[0]));
    let (spot, way) = spots.min_by(|(a, _), (b, _)| {
        let [a, b] = [a, b].map(|it| it.distance(place));
        a.total_cmp(&b)
    })?;
    let way = if way.y < 0.0 { -way } else { way };
    let turn = way.x.atan2(way.y).clamp(-MOST_TURN, MOST_TURN);
    Some((spot, PI - turn))
}

/// Keeps the roadblocks on the map as the saved game has them.
fn show_roadblocks(
    plans: Res<RoadPlans>,
    roads: Query<(Entity, &Road, &SavedRoad)>,
    mut roadblocks: Query<(Entity, &Roadblock, &mut Model)>,
    mut commands: Commands,
) {
    // It takes a moment until it is known where a road goes.
    let stand = |road: &Road, place: Vec2| {
        let line = plans.line(road.segment);
        line.and_then(|line| stand_on(&line, place))
    };
    for (entity, Roadblock(road), mut model) in &mut roadblocks {
        let road = roads.get(*road).ok();
        let blocked = road.and_then(|(_, road, saved)| Some((road, saved.0.roadblock?)));
        let Some((road, place)) = blocked else {
            commands.entity(entity).despawn();
            continue;
        };
        if let Some((place, heading)) = stand(road, place.into())
            && (model.place, model.heading) != (place, heading)
        {
            (model.place, model.heading) = (place, heading);
        }
    }
    for (entity, road, saved) in &roads {
        let Some(place) = saved.0.roadblock.map(Vec2::from) else {
            continue;
        };
        if roadblocks.iter().any(|it| it.1.0 == entity) {
            continue;
        }
        let (place, heading) = stand(road, place).unwrap_or((place, PI));
        let model = Model {
            name: MODEL.into(),
            place,
            heading,
            size: 1.0,
            lift: 0.0,
        };
        commands.spawn((Roadblock(entity), Figure, model));
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use world_view_bevy::roads::{RoadKind, RoadLook};

    use super::*;
    use crate::{
        data_folder::{self, tests::Folder},
        day::RoadEnd,
        founding::tests::{app_on, click_at, day, move_to, press_on_map, step},
        roads::tests::{game, map, region},
    };

    /// On the first path below.
    const ON_PATH: Vec2 = Vec2::new(87.0, 75.0);
    const ELSEWHERE: Vec2 = Vec2::new(75.0, 120.0);

    /// A path from the middle of the second region to the third one, and one in the last region,
    /// which belongs to somebody else.
    fn block_app(folder: &Folder) -> App {
        let mut game = game(folder);
        game.change(|day| {
            for number in [2, 4] {
                let ends = [RoadEnd::Middle, RoadEnd::Border(region(3).raw())];
                let road = day::Road::new(RoadKind::Path, region(number).raw(), ends);
                // The player couldn't build the second one.
                day.roads.push(road);
            }
            Ok(())
        })
        .unwrap();
        drop(game);
        let mut app = app_on(folder, map);
        // Nothing else asks the plans for the ways here.
        let world = app.world_mut();
        let mut roads = world.query::<&Road>();
        let roads: Vec<_> = roads.iter(world).map(|it| it.segment).collect();
        let mut plans = world.resource_mut::<RoadPlans>();
        for road in roads {
            plans.measure(road).unwrap();
        }
        world.resource_mut::<Founding>().step = Some(Step::Roadblock);
        for _ in 0..3 {
            app.update();
        }
        app
    }

    /// Clicks, and waits until everything shows it.
    fn click(app: &mut App, place: Vec2) {
        click_at(app, place);
        app.update();
        app.update();
    }

    /// What it says about the road under the cursor: what a click does, and what is wrong.
    fn said(app: &App) -> (String, String) {
        let blocking = app.world().resource::<Blocking>();
        let words = |it: Option<&String>| it.cloned().unwrap_or_default();
        (words(blocking.note.as_ref()), words(blocking.trouble()))
    }

    fn roadblocks(app: &mut App) -> Vec<Vec2> {
        let world = app.world_mut();
        let mut found = world.query::<(&Roadblock, &Model)>();
        found.iter(world).map(|it| it.1.place).collect()
    }

    /// How many roads are red.
    fn marked(app: &mut App) -> usize {
        let world = app.world_mut();
        let mut roads = world.query::<&Road>();
        let roads = roads.iter(world);
        roads.filter(|it| it.look == RoadLook::Marked).count()
    }

    #[test]
    fn clicks_block_a_road_and_open_it_again() {
        let folder = Folder::new("roadblock");
        let mut app = block_app(&folder);
        move_to(&mut app, ON_PATH);
        app.update();
        assert_eq!(said(&app), ("Blocks this path".into(), String::new()));
        assert_eq!(marked(&mut app), 1);
        assert_eq!(roadblocks(&mut app), []);

        let before = day(&app).roads[0];
        click(&mut app, ON_PATH);
        let road = day(&app).roads[0];
        let place = Vec2::from(road.roadblock.unwrap());
        assert!(place.distance(ON_PATH) < 1.0, "{place}");
        assert!(roadblocks(&mut app)[0].distance(place) < 0.1);
        assert!(road.is_same(&before));
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        assert_eq!(marked(&mut app), 0);
        assert_eq!(said(&app).0, "Opens this path again");

        // There is only one on each piece, wherever the cursor is on it.
        click(&mut app, ON_PATH - Vec2::new(5.0, 0.0));
        assert_eq!(day(&app).roads[0], before);
        assert_eq!(roadblocks(&mut app), []);

        click(&mut app, ELSEWHERE);
        assert_eq!(said(&app), (String::new(), String::new()));
        assert_eq!(day(&app).roads[0], before);
        assert_eq!(step(&app), Some(Step::Roadblock));
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(step(&app), None);
    }

    #[test]
    fn roads_of_others_stay_open() {
        let folder = Folder::new("roadblock-others");
        let mut app = block_app(&folder);
        click(&mut app, Vec2::new(162.0, 75.0));
        assert_eq!(said(&app).1, "This region belongs to Borduria.");
        assert_eq!(marked(&mut app), 0);
        assert_eq!(day(&app).roads[1].roadblock, None);
    }

    #[test]
    fn a_roadblock_stays_when_a_path_becomes_a_road() {
        let folder = Folder::new("roadblock-paved");
        let mut app = block_app(&folder);
        click(&mut app, ON_PATH);
        let world = app.world_mut();
        let mut roads = world.query::<(&mut Road, &SavedRoad)>();
        let mut roads = roads.iter_mut(world);
        let blocked = roads.find(|it| it.1.0.roadblock.is_some());
        blocked.unwrap().0.kind = RoadKind::Paved;
        app.update();
        app.update();
        let roads = &day(&app).roads;
        assert_eq!(roads.len(), 2);
        let paved = roads.iter().find(|it| it.kind == RoadKind::Paved);
        assert!(paved.unwrap().roadblock.is_some());
        assert_eq!(roadblocks(&mut app).len(), 1);
    }

    #[test]
    fn nothing_changes_if_it_cannot_be_saved() {
        let folder = Folder::new("roadblock-unsaved");
        let mut app = block_app(&folder);
        // There is a file where the folder should be.
        let saves = data_folder::saves(&folder.0);
        fs::remove_dir_all(&saves).unwrap();
        fs::write(&saves, "").unwrap();
        click(&mut app, ON_PATH);
        assert!(said(&app).1.contains("couldn't be saved"));
        assert_eq!(roadblocks(&mut app), []);
        move_to(&mut app, ELSEWHERE);
        assert_eq!(said(&app).1, "");
    }

    #[test]
    fn roadblocks_stay_away_from_ends_and_bridges() {
        let line = [Vec2::ZERO, Vec2::new(10.0, 0.0)];
        let is_at = |bridges: &[Crossing], near: f32, expected: f32| {
            let spot = spot_on(&line, bridges, Vec2::new(near, 1.0)).unwrap();
            (spot.x - expected).abs() < 0.15
        };
        assert!(is_at(&[], 4.0, 4.0));
        assert!(is_at(&[], 0.0, FROM_ENDS));
        assert!(is_at(&[], 12.0, 10.0 - FROM_ENDS));
        let bridge = Crossing {
            middle: Vec2::new(5.0, 0.0),
            ahead: Vec2::X,
            width: 1.0,
            reach: 0.75,
        };
        let [from, to] = bridge.ends().map(|it| it.x);
        assert!(is_at(&[bridge], 4.6, from - FROM_BRIDGES));
        assert!(is_at(&[bridge], 5.4, to + FROM_BRIDGES));
        // This one is too short for that.
        let short = [Vec2::ZERO, Vec2::new(2.0, 0.0)];
        let spot = spot_on(&short, &[], Vec2::ZERO).unwrap();
        assert!((spot.x - 1.0).abs() < 0.15);
    }

    #[test]
    fn roadblocks_stand_across_the_road() {
        let to_the_east = [Vec2::ZERO, Vec2::new(10.0, 0.0)];
        let (place, heading) = stand_on(&to_the_east, Vec2::new(4.0, 0.3)).unwrap();
        assert_eq!(place, Vec2::new(4.0, 0.0));
        assert!((heading - (PI - MOST_TURN)).abs() < 1e-4);
        // They face the player, no matter which way the road goes.
        for (way, turn) in [(Vec2::Y, 0.0), (Vec2::new(-1.0, 2.0), -0.4636)] {
            for line in [[Vec2::ZERO, way], [way, Vec2::ZERO]] {
                let (_, heading) = stand_on(&line, Vec2::ZERO).unwrap();
                assert!((heading - (PI - turn)).abs() < 1e-3);
            }
        }
    }
}
