//! Roads and paths on the map. The program says which joints they connect, and this finds the way
//! there and draws them, with the bridges that they need.
//!
//! What a road looks like only depends on its joints and its kind, on the map, and on the city
//! in its region if there is one. So there is nothing else to save. `road_map.rs` says where the
//! joints are, `road_course.rs` how a road gets from one to the other, and `road_ground.rs` and
//! `bridges.rs` draw it.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use bevy::{
    camera::{primitives::Aabb, visibility::NoAutoAabb},
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, TaskPool, futures::check_ready},
};

use crate::{
    Step,
    bridges::{Bridges, BridgesPlugin, build_bridges},
    camera::{Viewpoint, to_world},
    cities::City,
    city_plan::CityPlan,
    map::{Clearing, MapOpened, WorldMap},
    picture::MapPictures,
    region::RegionId,
    road_course::{Course, Waypoint, without_corners},
    road_ground::{
        Finish, PATH, Paths, PavedRoads, PlannedRoads, ROAD, RoadGroundPlugin, RoadLooks, road_mesh,
    },
    road_land::RoadLand,
    road_map::RoadMap,
    room::{Room, make_room},
    surface::{LandMaterial, MaterialFor},
};

pub use crate::{
    bridges::{Bridge, missing_parts},
    road_map::{Joint, Segment},
};

/// How much time in each frame can be used for drawing roads anew. There is always at least one
/// that gets its turn.
const PATIENCE: Duration = Duration::from_millis(4);

/// How much space there is between a road and the trees next to it, in map pixels.
const SPACE: f32 = 0.45;

/// How much further from its places a road can be drawn, in map pixels. From afar, it is wider.
const MARGIN: f32 = 6.0;

pub struct RoadsPlugin;

impl Plugin for RoadsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((RoadGroundPlugin, BridgesPlugin))
            .init_resource::<RoadPlans>()
            .add_observer(|_: On<MapOpened>, mut plans: ResMut<RoadPlans>| plans.forget())
            .configure_sets(
                Update,
                RoadLooks
                    .in_set(Step::Show)
                    .run_if(any_with_component::<Road>),
            )
            .add_systems(
                Update,
                (
                    (prepare, find_towns)
                        .chain()
                        .after(Step::Navigate)
                        .before(make_room),
                    draw_roads
                        .in_set(Step::Show)
                        .after(RoadLooks)
                        .before(build_bridges)
                        .run_if(resource_exists::<Viewpoint>),
                )
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RoadKind {
    /// A narrow dirt path.
    #[default]
    Path,
    /// A wide road with stones.
    Paved,
}

/// What a road is drawn like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RoadLook {
    #[default]
    Built,
    /// It could be there.
    Planned,
    /// It could be removed.
    Marked,
}

/// A part of a road or path on the map.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[require(Transform, Visibility, Room, Drawn)]
pub struct Road {
    pub segment: Segment,
    pub kind: RoadKind,
    pub look: RoadLook,
}

impl Road {
    pub fn new(segment: Segment, kind: RoadKind) -> Self {
        Self {
            segment,
            kind,
            look: RoadLook::Built,
        }
    }
}

/// The city in a region.
struct Town {
    plan: Arc<CityPlan>,
    population: u32,
}

/// Where roads can go on the map that is open. It takes a moment to find that out, so it is only
/// there while there are roads, or while the program needs it.
#[derive(Resource, Default)]
pub struct RoadPlans {
    /// Whether the program needs them. They are there soon after that.
    pub is_needed: bool,
    map: Option<RoadMap>,
    looking: Option<Task<RoadMap>>,
    towns: HashMap<RegionId, Town>,
    /// Changes when a city does.
    version: u32,
    /// The ways that have been found so far, for the layouts of the city there. Without a city,
    /// that is 0.
    courses: HashMap<(Segment, u64), Option<Arc<Course>>>,
}

impl RoadPlans {
    /// Finds out everything about a map right away.
    pub fn on(map: &WorldMap) -> Self {
        Self {
            map: Some(look_at(map)()),
            version: 1,
            ..default()
        }
    }

    fn forget(&mut self) {
        *self = Self {
            is_needed: self.is_needed,
            version: self.version + 1,
            ..default()
        };
    }

    /// Whether they are there. Without that, nothing can be found.
    pub fn are_ready(&self) -> bool {
        self.map.is_some()
    }

    /// Whether the map has any regions that roads could connect.
    pub fn has_regions(&self) -> bool {
        self.map.as_ref().is_some_and(|map| !map.is_empty())
    }

    /// All regions that there can be roads in, always in the same order.
    pub fn regions(&self) -> Vec<RegionId> {
        self.map.as_ref().map_or(Vec::new(), RoadMap::regions)
    }

    /// The region at a map position.
    pub fn region_at(&self, place: Vec2) -> Option<RegionId> {
        self.map.as_ref()?.region_at(place)
    }

    /// The regions that a road can get to from another one, always in the same order.
    pub fn neighbors(&self, region: RegionId) -> &[RegionId] {
        let map = self.map.as_ref();
        let district = map.and_then(|map| map.district(region));
        district.map_or(&[], |it| &it.neighbors)
    }

    /// Whether a road needs a bridge to get from one region to a neighbor.
    pub fn has_bridge(&self, region: RegionId, neighbor: RegionId) -> bool {
        let map = self.map.as_ref();
        let gate = map.and_then(|map| map.gate(Joint::edge(region, neighbor)));
        gate.is_some_and(|gate| gate.bridge.is_some())
    }

    /// The places where roads can meet in a region.
    pub fn joints(&self, region: RegionId) -> Vec<Joint> {
        let map = self.map.as_ref();
        map.map_or(Vec::new(), |map| map.joints(region))
    }

    /// The joints that a road can lead to from another one.
    pub fn joints_after(&self, joint: Joint) -> Vec<Joint> {
        let map = self.map.as_ref();
        map.map_or(Vec::new(), |map| map.joints_after(joint))
    }

    /// Where a joint is, as a map position.
    pub fn place(&self, joint: Joint) -> Option<Vec2> {
        if let Joint::Middle(region) = joint
            && let Some(town) = self.towns.get(&region)
        {
            return Some(town.plan.middle());
        }
        self.map.as_ref()?.place(joint)
    }

    /// How long a road would be, in map pixels, and how many bridges it would need. There is
    /// nothing if there is no way.
    pub fn measure(&mut self, segment: Segment) -> Option<(f32, usize)> {
        let course = self.course(segment)?;
        Some((course.length(), course.bridges.len()))
    }

    fn course(&mut self, segment: Segment) -> Option<Arc<Course>> {
        let city = self.towns.get(&segment.region).map(|town| &*town.plan);
        let layout = city.map_or(0, |city| city.layout);
        let map = self.map.as_ref()?;
        let find = || Course::find(map, segment, city).map(Arc::new);
        let known = self.courses.entry((segment, layout));
        known.or_insert_with(find).clone()
    }

    /// How far a road is from a map position. Only those that have been found before count.
    pub fn distance(&self, segment: Segment, place: Vec2) -> Option<f32> {
        let town = self.towns.get(&segment.region);
        let layout = town.map_or(0, |town| town.plan.layout);
        let course = self.courses.get(&(segment, layout))?.as_ref()?;
        let parts = course.places.windows(2).map(|ends| {
            let [from, to] = [ends[0].place, ends[1].place];
            let way = to - from;
            let share = (place - from).dot(way) / way.length_squared().max(1e-6);
            place.distance(from + share.clamp(0.0, 1.0) * way)
        });
        parts.min_by(f32::total_cmp)
    }

    /// The part of a street that a road needs, but that the city hasn't built yet. The road begins
    /// right behind it.
    fn way_in(&self, segment: Segment, course: &Course) -> Vec<Vec2> {
        if segment.other.is_some() {
            return Vec::new();
        }
        let town = self.towns.get(&segment.region);
        let way = town.and_then(|town| {
            let start = course.places.first()?.place;
            town.plan.way_in(start, town.population)
        });
        let Some(mut way) = way.filter(|way| way.len() > 1) else {
            return Vec::new();
        };
        way.reverse();
        let mut way = without_corners(&way);
        way.pop();
        way
    }
}

/// Looks for the joints of a map. The other part of that can happen at the same time as everything
/// else.
fn look_at(map: &WorldMap) -> impl FnOnce() -> RoadMap + Send + 'static {
    let (land, regions) = (RoadLand::new(map), map.regions().clone());
    move || RoadMap::new(land, regions)
}

/// Looks for the joints if they aren't known yet.
fn prepare(mut plans: ResMut<RoadPlans>, map: Res<WorldMap>, roads: Query<(), With<Road>>) {
    let is_needed = plans.is_needed || !roads.is_empty();
    if plans.map.is_none() && plans.looking.is_none() && is_needed {
        let look = look_at(&map);
        let pool = AsyncComputeTaskPool::get_or_init(TaskPool::default);
        plans.looking = Some(pool.spawn(async move { look() }));
    }
    let plans = plans.bypass_change_detection();
    if let Some(found) = plans.looking.as_mut().and_then(check_ready) {
        plans.map = Some(found);
        plans.looking = None;
        plans.version += 1;
    }
}

/// Finds out which city is in which region.
fn find_towns(
    mut plans: ResMut<RoadPlans>,
    cities: Query<&City>,
    changed: Query<(), Changed<City>>,
    mut removed: RemovedComponents<City>,
    mut seen: Local<u32>,
) {
    let is_removed = removed.read().count() > 0;
    let is_new = *seen != plans.version;
    if plans.map.is_none() || !is_new && !is_removed && changed.is_empty() {
        return;
    }
    let mut towns: HashMap<RegionId, Town> = HashMap::new();
    for city in &cities {
        let Some(region) = plans.region_at(city.middle()) else {
            continue;
        };
        let town = Town {
            plan: city.plan().clone(),
            population: city.population,
        };
        // There shouldn't be several, but if there are, it is always the same one.
        let before = towns.get(&region);
        if before.is_none_or(|before| before.plan.layout > town.plan.layout) {
            towns.insert(region, town);
        }
    }
    plans.towns = towns;
    plans.version += 1;
    *seen = plans.version;
}

/// What a road was drawn like the last time.
#[derive(Component, Default)]
struct Drawn {
    /// The version of the plans that this is right for.
    version: u32,
    road: Option<Road>,
    course: Option<Arc<Course>>,
    way_in: Vec<Vec2>,
}

/// Keeps what is drawn of each road up to date.
fn draw_roads(
    mut plans: ResMut<RoadPlans>,
    mut roads: Query<(Entity, Ref<Road>, &mut Drawn, &mut Room)>,
    mut removed: RemovedComponents<Road>,
    map: Res<WorldMap>,
    pictures: Option<Res<MapPictures>>,
    (paths, paved, planned): (
        Res<MaterialFor<Paths>>,
        Res<MaterialFor<PavedRoads>>,
        Res<MaterialFor<PlannedRoads>>,
    ),
    mut meshes: ResMut<Assets<Mesh>>,
    mut bridges: ResMut<Bridges>,
    mut commands: Commands,
) {
    let mut has_changed = removed.read().count() > 0;
    if plans.map.is_none() {
        return;
    }
    let start = Instant::now();
    let plans = plans.bypass_change_detection();
    let highest = pictures.map_or(0.0, |pictures| pictures.highest);
    for (entity, road, mut drawn, mut room) in &mut roads {
        if !road.is_changed() && drawn.version == plans.version {
            continue;
        }
        if start.elapsed() > PATIENCE {
            // It gets its turn later.
            drawn.version = plans.version.wrapping_sub(1);
            continue;
        }
        drawn.version = plans.version;
        let course = plans.course(road.segment);
        let way_in = course.as_ref().map(|it| plans.way_in(road.segment, it));
        let way_in = way_in.unwrap_or_default();
        if drawn.road == Some(*road) && drawn.course == course && drawn.way_in == way_in {
            continue;
        }
        has_changed = true;
        let mut entity = commands.entity(entity);
        entity.remove::<(
            Mesh3d,
            MeshMaterial3d<LandMaterial<Paths>>,
            MeshMaterial3d<LandMaterial<PavedRoads>>,
            MeshMaterial3d<LandMaterial<PlannedRoads>>,
        )>();
        let is_built = road.look != RoadLook::Planned;
        let mut clearings = Vec::new();
        if let Some(course) = &course {
            let way_in_places = way_in.iter().copied().map(Waypoint::on_ground);
            let places: Vec<Waypoint> = way_in_places.chain(course.places.clone()).collect();
            let all = || places.iter().map(|it| it.place);
            let min = all().fold(Vec2::INFINITY, Vec2::min);
            let max = all().fold(Vec2::NEG_INFINITY, Vec2::max);
            let origin = min.midpoint(max);
            let reach = (max - min) / 2.0 + MARGIN;
            let bounds = Aabb::from_min_max(
                Vec3::new(-reach.x, 0.0, -reach.y),
                Vec3::new(reach.x, highest + 1.0, reach.y),
            );
            let is_paved = road.kind == RoadKind::Paved;
            let finish = match (road.look, is_paved) {
                (RoadLook::Built, true) => Finish::Paved,
                (RoadLook::Built, false) => Finish::Dirt,
                (RoadLook::Planned, _) => Finish::Planned,
                (RoadLook::Marked, _) => Finish::Crossed,
            };
            entity.insert((
                Mesh3d(meshes.add(road_mesh(&places, is_paved, finish, origin))),
                Transform::from_translation(to_world(
                    Vec3::new(origin.x, 0.0, origin.y),
                    map.size(),
                )),
                bounds,
                NoAutoAabb,
            ));
            match (road.look, is_paved) {
                (RoadLook::Built, false) => entity.insert(MeshMaterial3d(paths.0.clone())),
                (RoadLook::Built, true) => entity.insert(MeshMaterial3d(paved.0.clone())),
                _ => entity.insert(MeshMaterial3d(planned.0.clone())),
            };
            if is_built {
                let reach = SPACE + if is_paved { ROAD } else { PATH };
                clearings = clear_along(&places, reach);
            }
        }
        room.set_if_neq(Room(clearings));
        *drawn = Drawn {
            version: plans.version,
            road: Some(*road),
            course,
            way_in,
        };
    }
    if has_changed {
        let built = roads.iter().filter_map(|(_, road, drawn, _)| {
            let course = drawn.course.as_ref()?;
            (road.look != RoadLook::Planned).then_some(&course.bridges)
        });
        bridges.wanted = built.flatten().copied().collect();
    }
}

/// The places along a road that no trees grow at.
fn clear_along(places: &[Waypoint], reach: f32) -> Vec<Clearing> {
    let mut clearings: Vec<Clearing> = Vec::new();
    for ends in places.windows(2) {
        let [from, to] = [ends[0].place, ends[1].place];
        let steps = (from.distance(to) / (1.2 * reach)).ceil().max(1.0) as usize;
        for step in 0..=steps {
            let center = from.lerp(to, step as f32 / steps as f32);
            // They overlap enough as it is.
            let last = clearings.last();
            if last.is_none_or(|last| last.center.distance(center) > 0.6 * reach) {
                clearings.push(Clearing { center, reach });
            }
        }
    }
    clearings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::road_land::tests::{five_regions, region};

    /// Shows roads on a map with five regions.
    struct Stage {
        world: World,
        systems: Vec<bevy::ecs::system::SystemId>,
    }

    impl Stage {
        fn new() -> Self {
            let mut world = World::new();
            world.insert_resource(five_regions());
            world.init_resource::<RoadPlans>();
            world.init_resource::<Bridges>();
            world.init_resource::<Assets<Mesh>>();
            world.init_resource::<MaterialFor<Paths>>();
            world.init_resource::<MaterialFor<PavedRoads>>();
            world.init_resource::<MaterialFor<PlannedRoads>>();
            let systems = vec![
                world.register_system(prepare),
                world.register_system(find_towns),
                world.register_system(draw_roads),
            ];
            Self { world, systems }
        }

        fn update(&mut self) {
            for system in &self.systems {
                self.world.run_system(*system).unwrap();
            }
        }

        /// Waits until everything is drawn.
        fn wait(&mut self) {
            for _ in 0..1000 {
                self.update();
                let version = self.plans().version;
                let mut roads = self.world.query::<&Drawn>();
                let is_done = roads.iter(&self.world).all(|it| it.version == version);
                if self.plans().are_ready() && is_done {
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("it takes too long");
        }

        fn plans(&mut self) -> Mut<'_, RoadPlans> {
            self.world.resource_mut()
        }

        fn drawn(&self, road: Entity) -> &Drawn {
            self.world.get(road).unwrap()
        }

        fn bridges(&self) -> usize {
            self.world.resource::<Bridges>().wanted.len()
        }
    }

    fn road(from: usize, to: usize) -> Road {
        Road::new(
            Segment::to_edge(region(from), region(to)),
            RoadKind::default(),
        )
    }

    #[test]
    fn roads_bring_their_bridges_along() {
        let mut stage = Stage::new();
        stage.update();
        // Nobody needs them yet.
        assert!(!stage.plans().are_ready());
        let [dry, wet] = [road(2, 5), road(2, 1)].map(|road| stage.world.spawn(road).id());
        stage.wait();
        assert_eq!(stage.bridges(), 1);
        for road in [dry, wet] {
            let road = stage.world.entity(road);
            assert!(road.contains::<Mesh3d>());
            assert!(road.contains::<MeshMaterial3d<LandMaterial<Paths>>>());
            assert!(road.get::<Room>().unwrap().0.len() > 10);
        }

        let paved = Road {
            kind: RoadKind::Paved,
            ..road(2, 5)
        };
        stage.world.entity_mut(dry).insert(paved);
        // The bridge isn't there yet if the road is only a plan.
        let plan = Road {
            look: RoadLook::Planned,
            ..road(2, 1)
        };
        stage.world.entity_mut(wet).insert(plan);
        stage.wait();
        assert_eq!(stage.bridges(), 0);
        let world = &stage.world;
        assert!(
            world
                .entity(dry)
                .contains::<MeshMaterial3d<LandMaterial<PavedRoads>>>()
        );
        assert!(
            !world
                .entity(dry)
                .contains::<MeshMaterial3d<LandMaterial<Paths>>>()
        );
        assert!(
            world
                .entity(wet)
                .contains::<MeshMaterial3d<LandMaterial<PlannedRoads>>>()
        );
        assert!(world.get::<Room>(wet).unwrap().0.is_empty());

        stage.world.entity_mut(wet).insert(road(2, 1));
        stage.wait();
        assert_eq!(stage.bridges(), 1);
        stage.world.despawn(wet);
        stage.wait();
        assert_eq!(stage.bridges(), 0);
        // There is no way there.
        let nowhere = stage.world.spawn(road(1, 4)).id();
        stage.wait();
        assert!(!stage.world.entity(nowhere).contains::<Mesh3d>());
    }

    #[test]
    fn roads_lead_to_the_streets_of_a_city() {
        let mut stage = Stage::new();
        let way = stage.world.spawn(road(5, 2)).id();
        stage.wait();
        let middle = Joint::Middle(region(5));
        let start = |stage: &Stage| stage.drawn(way).course.as_ref().unwrap().places[0].place;
        let without = start(&stage);
        assert_eq!(stage.plans().place(middle), Some(without));

        let place = Vec2::new(60.0, 60.0);
        let city = City::new(stage.world.resource(), place, 0, 100).unwrap();
        let plan = city.plan().clone();
        let city = stage.world.spawn(city).id();
        stage.wait();
        assert_eq!(stage.plans().place(middle), Some(plan.middle()));
        assert!(plan.stops().any(|stop| stop.place == start(&stage)));
        // A small city doesn't have a street there yet. When it grows, the road stays the same.
        let small = stage.drawn(way).way_in.len();
        assert!(small > 2);
        let course = stage.drawn(way).course.clone();
        stage.world.get_mut::<City>(city).unwrap().population = 1_000_000;
        stage.wait();
        assert!(stage.drawn(way).way_in.is_empty());
        assert_eq!(stage.drawn(way).course, course);

        stage.world.despawn(city);
        stage.wait();
        assert_eq!(start(&stage), without);
    }

    #[test]
    fn plans_are_for_a_single_map() {
        let mut stage = Stage::new();
        stage.plans().is_needed = true;
        stage.wait();
        assert!(stage.plans().has_regions());
        assert_eq!(stage.plans().regions(), [1, 2, 3, 4, 5].map(region));
        let segment = road(2, 1).segment;
        let place = Vec2::new(50.0, 20.0);
        assert_eq!(stage.plans().distance(segment, place), None);
        let (length, bridges) = stage.plans().measure(segment).unwrap();
        assert!((19.0..30.0).contains(&length) && bridges == 1);
        assert!(stage.plans().distance(segment, place).unwrap() < 8.0);
        assert!(stage.plans().has_bridge(region(1), region(2)));
        assert!(!stage.plans().has_bridge(region(2), region(3)));

        stage.plans().forget();
        assert!(stage.plans().is_needed && !stage.plans().are_ready());
        assert!(stage.plans().regions().is_empty());
        assert_eq!(stage.plans().measure(segment), None);
        stage.wait();
        assert_eq!(stage.plans().measure(segment), Some((length, bridges)));
        // It is the same if there is no time to wait.
        let map = stage.world.resource::<WorldMap>();
        assert_eq!(RoadPlans::on(map).measure(segment), Some((length, bridges)));
    }

    #[test]
    fn no_tree_is_in_the_way() {
        let places = [Vec2::ZERO, Vec2::new(0.1, 0.0), Vec2::new(5.0, 0.0)];
        let clearings = clear_along(&places.map(Waypoint::on_ground), 0.6);
        assert!((7..=14).contains(&clearings.len()), "{}", clearings.len());
        for step in 0..=50 {
            let place = Vec2::new(0.1 * step as f32, 0.2);
            assert!(clearings.iter().any(|it| it.center.distance(place) < 0.6));
        }
    }
}
