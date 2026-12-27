//! Roads, paths and bridges on the map. The program says which joints the roads connect, and this
//! finds the way there and draws them. It also says where the bridges are. Roads never add any,
//! so they only get over water where there is one.
//!
//! What a road looks like only depends on its joints and its kind, on the map, on the city in its
//! region if there is one, on those bridges, and on every `Footprint` that it has to go around. So
//! there is nothing else to save. `road_map.rs`
//! says where the joints are, `road_course.rs` how a road gets from one to the other, and
//! `road_ground.rs` and `bridges.rs` draw it.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use bevy::{
    camera::{primitives::Aabb, visibility::NoAutoAabb},
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, TaskPool, futures::check_ready},
};
use serde::{Deserialize, Serialize};

use crate::{
    Step,
    bridges::{Bridges, BridgesPlugin, build_bridges},
    camera::{Viewpoint, to_world},
    cities::City,
    city_plan::CityPlan,
    map::{Clearing, MapOpened, WorldMap},
    picture::MapPictures,
    region::RegionId,
    road_course::{Course, Waypoint, links, without_corners},
    road_ground::{
        Finish, PATH, Paths, PavedRoads, PlannedRoads, ROAD, RoadGroundPlugin, RoadLooks, Surface,
        road_mesh,
    },
    road_land::RoadLand,
    road_map::RoadMap,
    room::{Room, make_room},
    surface::{LandMaterial, MaterialFor},
};

pub use crate::{
    bridges::{Bridge, missing_parts},
    crossing::Crossing,
    road_map::{Footprint, Joint, NoBridge, Segment},
};

/// How much time in each frame can be used for drawing roads anew. There is always at least one
/// that gets its turn.
const PATIENCE: Duration = Duration::from_millis(4);

/// How much space there is between a road and the trees next to it, in map pixels.
const SPACE: f32 = 0.45;

/// How much further from its places a road can be drawn, in map pixels. From afar, it is wider.
const MARGIN: f32 = 6.0;

/// How far a bridge stays away from the ground of a city, in map pixels.
const HOUSES: f32 = 0.4;

/// How far the pavement goes on behind both ends of a bridge, in map pixels.
const APRON: f32 = 0.25;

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
                    .run_if(any_with_component::<Road>.or_else(any_with_component::<Bridge>)),
            )
            .add_systems(
                Update,
                (
                    (prepare, find_towns, find_bridges, find_footprints)
                        .chain()
                        .after(Step::Navigate)
                        .before(make_room),
                    (draw_roads, draw_bridges, gather_bridges)
                        .chain()
                        .in_set(Step::Show)
                        .after(RoadLooks)
                        .before(build_bridges)
                        .run_if(resource_exists::<Viewpoint>),
                )
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoadKind {
    /// A narrow dirt path.
    #[default]
    Path,
    /// A wide road with stones.
    Paved,
}

/// What a road or a bridge is drawn like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RoadLook {
    #[default]
    Built,
    /// It could be there.
    Planned,
    /// It could be removed.
    Marked,
}

/// How worn a road can look at most.
pub const MOST_WORN: u8 = 10;

/// A part of a road or path on the map.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[require(Transform, Visibility, Room, Drawn)]
pub struct Road {
    pub segment: Segment,
    pub kind: RoadKind,
    pub look: RoadLook,
    /// How worn it is, from 0 for a new one to `MOST_WORN` for one that is of no use anymore.
    pub wear: u8,
}

impl Road {
    pub fn new(segment: Segment, kind: RoadKind) -> Self {
        Self {
            segment,
            kind,
            look: RoadLook::Built,
            wear: 0,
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
    /// How many maps there have been.
    maps: u32,
    /// Changes when roads could take other ways, because of a city or a bridge.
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
            maps: 1,
            version: 1,
            ..default()
        }
    }

    /// Says which bridges there are. This happens by itself for those on the map.
    pub fn set_bridges(&mut self, built: Vec<Crossing>) {
        let Some(map) = &mut self.map else {
            return;
        };
        let affected = map.set_bridges(built);
        self.forget_courses(&affected);
    }

    /// The same for everything that roads have to go around.
    pub fn set_footprints(&mut self, footprints: Vec<Footprint>) {
        let Some(map) = &mut self.map else {
            return;
        };
        let affected = map.set_footprints(footprints);
        self.forget_courses(&affected);
    }

    fn forget_courses(&mut self, regions: &HashSet<RegionId>) {
        if !regions.is_empty() {
            let courses = &mut self.courses;
            courses.retain(|(segment, _), _| !regions.contains(&segment.region));
            self.version += 1;
        }
    }

    fn forget(&mut self) {
        self.set_aside();
    }

    /// Keeps them for later, because there will be another map for a while. After this, nothing is
    /// known about roads until that is open.
    pub fn set_aside(&mut self) -> Self {
        let (is_needed, maps, version) = (self.is_needed, self.maps, self.version);
        let kept = std::mem::take(self);
        *self = Self {
            is_needed,
            maps,
            version: version + 1,
            ..default()
        };
        kept
    }

    /// Goes back to those that were set aside, for when their map has just been opened again.
    pub fn go_back_to(&mut self, kept: Self) {
        // Everything that keeps track of them has to look again.
        *self = Self {
            maps: self.maps + 1,
            version: self.version + 1,
            ..kept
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
    pub fn neighbors(&self, region: RegionId) -> Vec<RegionId> {
        let map = self.map.as_ref();
        map.map_or(Vec::new(), |map| map.neighbors(region))
    }

    /// The joint of a bridge that the program has put on the map. Roads can lead to it.
    pub fn joint_of(&self, bridge: &Crossing) -> Option<Joint> {
        self.map.as_ref()?.joint_of(bridge)
    }

    /// The bridge of such a joint.
    pub fn bridge(&self, joint: Joint) -> Option<Crossing> {
        self.map.as_ref()?.bridge(joint)
    }

    /// Whether two segments are the same road. One can lead to an edge, and the other one to the
    /// bridge that is there.
    pub fn are_same(&self, one: Segment, other: Segment) -> bool {
        let ends = |segment: Segment| {
            let map = self.map.as_ref();
            let ends = segment.ends();
            ends.map(|end| map.map_or(end, |map| map.at_bridge(end)))
        };
        let [first, last] = ends(one);
        let there = ends(other);
        one.region == other.region && (there == [first, last] || there == [last, first])
    }

    /// Which joints of a region roads can connect through it.
    pub fn links(&self, region: RegionId) -> Vec<[Joint; 2]> {
        let city = self.towns.get(&region).map(|town| &*town.plan);
        let map = self.map.as_ref();
        map.map_or(Vec::new(), |map| links(map, region, city))
    }

    /// Whether a road that there is a way for now wouldn't have one without a bridge.
    pub fn depends_on(&mut self, segment: Segment, bridge: Joint) -> bool {
        let Some(crossing) = self.bridge(bridge) else {
            return false;
        };
        let is_it = |other: &Crossing| other.key() == crossing.key();
        let course = self.course(segment);
        if !course.is_some_and(|course| course.bridges.iter().any(is_it)) {
            return false;
        }
        let city = self
            .towns
            .get(&segment.region)
            .map(|town| town.plan.clone());
        let Some(map) = &mut self.map else {
            return false;
        };
        // Takes it away for a moment.
        let all = map.built().to_vec();
        map.set_bridges(all.iter().copied().filter(|it| !is_it(it)).collect());
        let is_lost = Course::find(map, segment, city.as_deref()).is_none();
        map.set_bridges(all);
        is_lost
    }

    /// The best place for a bridge close to a map position, no further away than `reach`, or why
    /// there is none. It never ends in the middle of a city, or where something else is.
    pub fn bridge_at(&self, place: Vec2, reach: f32) -> Result<Crossing, NoBridge> {
        let map = self.map.as_ref().ok_or(NoBridge::NoWater)?;
        map.bridge_at(place, reach, |end| {
            let town = map.region_at(end).and_then(|it| self.towns.get(&it));
            let is_free = map.footprints.iter().all(|it| it.distance(end) > HOUSES);
            is_free
                && town.is_none_or(|town| town.plan.ground().all(|it| it.distance(end) > HOUSES))
        })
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

    /// How long a road would be, in map pixels. There is nothing if there is no way.
    pub fn measure(&mut self, segment: Segment) -> Option<f32> {
        Some(self.course(segment)?.length())
    }

    fn course(&mut self, segment: Segment) -> Option<Arc<Course>> {
        let city = self.towns.get(&segment.region).map(|town| &*town.plan);
        let layout = city.map_or(0, |city| city.layout);
        let map = self.map.as_ref()?;
        let find = || Course::find(map, segment, city).map(Arc::new);
        let known = self.courses.entry((segment, layout));
        known.or_insert_with(find).clone()
    }

    /// The way that a road takes, if somebody has asked for it before.
    fn known_course(&self, segment: Segment) -> Option<&Course> {
        let town = self.towns.get(&segment.region);
        let layout = town.map_or(0, |town| town.plan.layout);
        self.courses.get(&(segment, layout))?.as_deref()
    }

    /// The places that a road goes through, from one end to the other. In a city, it begins at a
    /// street. Only roads that have been found before count.
    pub fn line(&self, segment: Segment) -> Option<Vec<Vec2>> {
        let course = self.known_course(segment)?;
        let mut line = self.way_in(segment, course);
        line.extend(course.places.iter().map(|it| it.place));
        Some(line)
    }

    /// How far a road is from a map position. Only those that have been found before count.
    pub fn distance(&self, segment: Segment, place: Vec2) -> Option<f32> {
        let course = self.known_course(segment)?;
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
        if !matches!(segment.ends()[0], Joint::Middle(_)) {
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
fn prepare(
    mut plans: ResMut<RoadPlans>,
    map: Res<WorldMap>,
    roads: Query<(), Or<(With<Road>, With<Bridge>)>>,
) {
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
        plans.maps += 1;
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
    let is_new = *seen != plans.maps;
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
    *seen = plans.maps;
}

/// Finds out which bridges there are already. Some roads take other ways because of them.
fn find_bridges(
    mut plans: ResMut<RoadPlans>,
    bridges: Query<&Bridge>,
    changed: Query<(), Changed<Bridge>>,
    mut removed: RemovedComponents<Bridge>,
    mut seen: Local<u32>,
) {
    let is_removed = removed.read().count() > 0;
    let is_new = *seen != plans.maps;
    if !is_new && !is_removed && changed.is_empty() {
        return;
    }
    let plans = plans.bypass_change_detection();
    if !plans.are_ready() {
        return;
    }
    let built = bridges.iter().filter(|it| it.look != RoadLook::Planned);
    plans.set_bridges(built.map(|it| it.crossing).collect());
    *seen = plans.maps;
}

/// Finds out what else is in the way of roads.
fn find_footprints(
    mut plans: ResMut<RoadPlans>,
    footprints: Query<&Footprint>,
    changed: Query<(), Changed<Footprint>>,
    mut removed: RemovedComponents<Footprint>,
    mut seen: Local<u32>,
) {
    let is_removed = removed.read().count() > 0;
    let is_new = *seen != plans.maps;
    if !is_new && !is_removed && changed.is_empty() {
        return;
    }
    let plans = plans.bypass_change_detection();
    if !plans.are_ready() {
        return;
    }
    plans.set_footprints(footprints.iter().copied().collect());
    *seen = plans.maps;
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
    map: Res<WorldMap>,
    pictures: Option<Res<MapPictures>>,
    (paths, paved, planned): (
        Res<MaterialFor<Paths>>,
        Res<MaterialFor<PavedRoads>>,
        Res<MaterialFor<PlannedRoads>>,
    ),
    mut meshes: ResMut<Assets<Mesh>>,
    mut commands: Commands,
) {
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
        let mut entity = commands.entity(entity);
        entity.remove::<(
            Mesh3d,
            MeshMaterial3d<LandMaterial<Paths>>,
            MeshMaterial3d<LandMaterial<PavedRoads>>,
            MeshMaterial3d<LandMaterial<PlannedRoads>>,
        )>();
        let mut clearings = Vec::new();
        if let Some(course) = &course {
            let way_in_places = way_in.iter().copied().map(Waypoint::on_ground);
            let places: Vec<Waypoint> = way_in_places.chain(course.places.clone()).collect();
            let is_paved = road.kind == RoadKind::Paved;
            let surface = Surface {
                is_paved,
                finish: finish(road.look, is_paved),
                wear: road.wear,
            };
            let (mesh, place, bounds) = ground(&places, surface, map.size(), highest);
            entity.insert((Mesh3d(meshes.add(mesh)), place, bounds, NoAutoAabb));
            match (road.look, is_paved) {
                (RoadLook::Built, false) => entity.insert(MeshMaterial3d(paths.0.clone())),
                (RoadLook::Built, true) => entity.insert(MeshMaterial3d(paved.0.clone())),
                _ => entity.insert(MeshMaterial3d(planned.0.clone())),
            };
            if road.look != RoadLook::Planned {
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
}

/// The ground of a road along some places, where that is in the world, and how large.
fn ground(
    places: &[Waypoint],
    surface: Surface,
    map: Vec2,
    highest: f32,
) -> (Mesh, Transform, Aabb) {
    let all = || places.iter().map(|it| it.place);
    let min = all().fold(Vec2::INFINITY, Vec2::min);
    let max = all().fold(Vec2::NEG_INFINITY, Vec2::max);
    let origin = min.midpoint(max);
    let reach = (max - min) / 2.0 + MARGIN;
    let place = to_world(Vec3::new(origin.x, 0.0, origin.y), map);
    (
        road_mesh(places, surface, origin),
        Transform::from_translation(place),
        Aabb::from_min_max(
            Vec3::new(-reach.x, 0.0, -reach.y),
            Vec3::new(reach.x, highest + 1.0, reach.y),
        ),
    )
}

fn finish(look: RoadLook, is_paved: bool) -> Finish {
    match (look, is_paved) {
        (RoadLook::Built, true) => Finish::Paved,
        (RoadLook::Built, false) => Finish::Dirt,
        (RoadLook::Planned, _) => Finish::Planned,
        (RoadLook::Marked, _) => Finish::Crossed,
    }
}

/// Draws the ground at both ends of the bridges. From afar, it is a line that shows where the
/// bridge is.
fn draw_bridges(
    mut bridges: Query<(Entity, &Bridge, &mut Room), Changed<Bridge>>,
    map: Res<WorldMap>,
    pictures: Option<Res<MapPictures>>,
    paved: Res<MaterialFor<PavedRoads>>,
    planned: Res<MaterialFor<PlannedRoads>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut commands: Commands,
) {
    let highest = pictures.map_or(0.0, |pictures| pictures.highest);
    for (entity, Bridge { crossing, look }, mut room) in &mut bridges {
        let [from, to] = crossing.ends();
        let apron = APRON * crossing.ahead;
        let places = [
            Waypoint::on_ground(from - apron),
            Waypoint {
                place: from,
                is_bridge: true,
            },
            Waypoint::on_ground(to),
            Waypoint::on_ground(to + apron),
        ];
        let surface = Surface {
            is_paved: true,
            finish: finish(*look, true),
            wear: 0,
        };
        let (mesh, place, bounds) = ground(&places, surface, map.size(), highest);
        let mut entity = commands.entity(entity);
        entity.insert((Mesh3d(meshes.add(mesh)), place, bounds, NoAutoAabb));
        if *look == RoadLook::Built {
            entity.remove::<MeshMaterial3d<LandMaterial<PlannedRoads>>>();
            entity.insert(MeshMaterial3d(paved.0.clone()));
        } else {
            entity.remove::<MeshMaterial3d<LandMaterial<PavedRoads>>>();
            entity.insert(MeshMaterial3d(planned.0.clone()));
        }
        let clearings = match look {
            RoadLook::Planned => Vec::new(),
            _ => clear_along(&places, SPACE + ROAD),
        };
        room.set_if_neq(Room(clearings));
    }
}

/// Finds out which bridges there should be, and what they look like.
fn gather_bridges(
    own: Query<&Bridge>,
    changed: Query<(), Changed<Bridge>>,
    mut removed: RemovedComponents<Bridge>,
    mut bridges: ResMut<Bridges>,
) {
    let removed = removed.read().count();
    if changed.is_empty() && removed == 0 {
        return;
    }
    let wanted: Vec<_> = own.iter().map(|it| (it.crossing, it.look)).collect();
    if bridges.wanted != wanted {
        bridges.wanted = wanted;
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
                world.register_system(find_bridges),
                world.register_system(find_footprints),
                world.register_system(draw_roads),
                world.register_system(draw_bridges),
                world.register_system(gather_bridges),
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

        /// What the bridges look like that there should be.
        fn bridges(&self) -> Vec<RoadLook> {
            let bridges = self.world.resource::<Bridges>().wanted.iter();
            bridges.map(|(_, look)| *look).collect()
        }
    }

    fn road(from: usize, to: usize) -> Road {
        Road::new(
            Segment::to_edge(region(from), region(to)),
            RoadKind::default(),
        )
    }

    /// The best bridge close to a place.
    fn bridge(stage: &mut Stage, x: f32, y: f32) -> Crossing {
        stage.plans().bridge_at(Vec2::new(x, y), 2.0).unwrap()
    }

    #[test]
    fn roads_never_add_bridges() {
        let mut stage = Stage::new();
        stage.update();
        // Nobody needs them yet.
        assert!(!stage.plans().are_ready());
        let [dry, wet] = [road(2, 5), road(2, 1)].map(|road| stage.world.spawn(road).id());
        stage.wait();
        // There is a river in the way of the second one.
        assert_eq!(stage.bridges(), []);
        assert!(stage.world.entity(dry).contains::<Mesh3d>());
        assert!(!stage.world.entity(wet).contains::<Mesh3d>());

        let crossing = bridge(&mut stage, 40.0, 20.0);
        let built = stage.world.spawn(Bridge::new(crossing)).id();
        stage.wait();
        assert_eq!(stage.bridges(), [RoadLook::Built]);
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
        // A plan for a road makes no difference to the bridge.
        let plan = Road {
            look: RoadLook::Planned,
            ..road(2, 1)
        };
        stage.world.entity_mut(wet).insert(plan);
        stage.wait();
        assert_eq!(stage.bridges(), [RoadLook::Built]);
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

        stage.world.despawn(built);
        stage.wait();
        assert_eq!(stage.bridges(), []);
        assert!(!stage.world.entity(wet).contains::<Mesh3d>());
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
    fn only_built_bridges_lead_over_water() {
        let mut stage = Stage::new();
        stage.plans().is_needed = true;
        stage.wait();
        let road = road(2, 1);
        let edge = Joint::edge(region(1), region(2));
        assert_eq!(stage.plans().place(edge), None);
        assert_eq!(stage.plans().measure(road.segment), None);

        // A bridge that is only planned makes no difference.
        let place = Vec2::new(40.0, 8.0);
        let crossing = stage.plans().bridge_at(place, 2.0).unwrap();
        assert!(crossing.middle.distance(place) < 2.5);
        let plan = Bridge {
            look: RoadLook::Planned,
            ..Bridge::new(crossing)
        };
        let bridge = stage.world.spawn(plan).id();
        stage.wait();
        assert_eq!(stage.bridges(), [RoadLook::Planned]);
        assert_eq!(stage.plans().place(edge), None);
        assert!(stage.world.get::<Room>(bridge).unwrap().0.is_empty());

        let way = stage.world.spawn(road).id();
        stage.world.entity_mut(bridge).insert(Bridge::new(crossing));
        stage.wait();
        assert_eq!(stage.plans().place(edge), Some(crossing.middle));
        assert!(stage.plans().measure(road.segment).is_some());
        assert_eq!(stage.bridges(), [RoadLook::Built]);
        let course = stage.drawn(way).course.clone().unwrap();
        let end = course.places[course.places.len() - 1].place;
        assert_eq!(end, crossing.middle);
        assert!(!stage.world.get::<Room>(bridge).unwrap().0.is_empty());
        let too_close = stage.plans().bridge_at(place + Vec2::Y, 2.0);
        assert_eq!(too_close, Err(NoBridge::TooClose));

        // Without it, there is no way again.
        let marked = Bridge {
            look: RoadLook::Marked,
            ..Bridge::new(crossing)
        };
        stage.world.entity_mut(bridge).insert(marked);
        stage.wait();
        assert_eq!(stage.bridges(), [RoadLook::Marked]);
        stage.world.despawn(bridge);
        stage.wait();
        assert_eq!(stage.plans().place(edge), None);
        assert_eq!(stage.bridges(), []);
        assert!(!stage.world.entity(way).contains::<Mesh3d>());
    }

    #[test]
    fn knows_which_bridges_a_road_depends_on() {
        let mut stage = Stage::new();
        stage.plans().is_needed = true;
        stage.wait();
        let [north, south] = [10.0, 34.0].map(|y| bridge(&mut stage, 93.0, y));
        stage.world.spawn(Bridge::new(north));
        stage.wait();
        let joint = stage.plans().joint_of(&north).unwrap();
        let [across, dry] = [road(3, 2), road(2, 5)].map(|road| road.segment);
        let length = stage.plans().measure(across);
        assert!(stage.plans().depends_on(across, joint));
        assert!(!stage.plans().depends_on(dry, joint));
        // Nothing has changed by asking that.
        assert_eq!(stage.plans().joint_of(&north), Some(joint));
        assert_eq!(stage.plans().measure(across), length);
        // With another one, there is still a way.
        stage.world.spawn(Bridge::new(south));
        stage.wait();
        assert!(!stage.plans().depends_on(across, joint));
    }

    #[test]
    fn roads_can_lead_to_a_bridge() {
        let mut stage = Stage::new();
        stage.plans().is_needed = true;
        stage.wait();
        // One in the middle of a region, and one between two of them.
        let [inside, border] = [(93.0, 30.0), (40.0, 8.0)].map(|(x, y)| {
            let crossing = stage.plans().bridge_at(Vec2::new(x, y), 2.0).unwrap();
            assert_eq!(stage.plans().joint_of(&crossing), None);
            stage.world.spawn(Bridge::new(crossing));
            crossing
        });
        stage.wait();
        let joint = stage.plans().joint_of(&inside).unwrap();
        assert_eq!(stage.plans().bridge(joint).unwrap().key(), inside.key());
        let ends = [Joint::Middle(region(3)), Joint::edge(region(2), region(3))];
        let paved = ends.map(|end| {
            let segment = Segment::between(end, joint).unwrap();
            assert!(stage.plans().measure(segment).is_some());
            let road = Road::new(segment, RoadKind::Paved);
            stage.world.spawn(road).id()
        });
        stage.wait();
        for road in paved {
            assert!(stage.world.entity(road).contains::<Mesh3d>());
            let course = stage.drawn(road).course.as_ref().unwrap();
            let mut places = course.places.iter();
            assert!(places.any(|it| it.place == inside.middle));
        }
        // There are only the two that the program has built.
        assert_eq!(stage.bridges(), [RoadLook::Built; 2]);

        let edge = road(1, 2).segment;
        let border = stage.plans().joint_of(&border).unwrap();
        let to_bridge = Segment::between(Joint::Middle(region(1)), border).unwrap();
        assert!(stage.plans().are_same(edge, to_bridge) && edge != to_bridge);
        assert!(!stage.plans().are_same(edge, road(2, 1).segment));
        assert!(!stage.plans().are_same(edge, road(2, 5).segment));
    }

    #[test]
    fn cities_leave_no_room_for_bridges() {
        let mut stage = Stage::new();
        stage.plans().is_needed = true;
        stage.wait();
        let free = stage.plans().bridge_at(Vec2::new(40.0, 62.0), 2.0).unwrap();
        let city = City::new(stage.world.resource(), Vec2::new(44.0, 62.0), 0, 5000).unwrap();
        let grounds: Vec<_> = city.plan().ground().collect();
        let is_free = |crossing: &Crossing| {
            let mut ends = crossing.ends().into_iter();
            ends.all(|end| grounds.iter().all(|it| it.distance(end) > HOUSES))
        };
        assert!(!is_free(&free));
        stage.world.spawn(city);
        stage.wait();
        let other = stage.plans().bridge_at(Vec2::new(40.0, 62.0), 2.0);
        assert!(other.is_err() || is_free(&other.unwrap()), "{other:?}");
    }

    #[test]
    fn roads_go_around_what_stands_there() {
        let mut stage = Stage::new();
        let way = stage.world.spawn(road(2, 5)).id();
        stage.wait();
        let course = stage.drawn(way).course.clone().unwrap();
        let middle = course.places[course.places.len() / 2].place;
        let nearest = |stage: &Stage| {
            let course = stage.drawn(way).course.as_ref().unwrap();
            let distances = course.places.iter().map(|it| it.place.distance(middle));
            distances.fold(f32::INFINITY, f32::min)
        };
        let footprint = Footprint {
            center: middle,
            reach: 2.0,
        };
        let mill = stage.world.spawn(footprint).id();
        stage.wait();
        assert!(nearest(&stage) > 2.0, "{}", nearest(&stage));
        // There can't be a bridge that ends there either.
        let place = Vec2::new(40.0, 8.0);
        let crossing = stage.plans().bridge_at(place, 2.0).unwrap();
        let center = crossing.ends()[0];
        let shore = stage.world.spawn(Footprint { center, reach: 1.0 }).id();
        stage.wait();
        assert_ne!(stage.plans().bridge_at(place, 2.0), Ok(crossing));

        for gone in [mill, shore] {
            stage.world.despawn(gone);
        }
        stage.wait();
        assert_eq!(stage.drawn(way).course, Some(course));
    }

    #[test]
    fn plans_are_for_a_single_map() {
        let mut stage = Stage::new();
        stage.plans().is_needed = true;
        stage.wait();
        assert!(stage.plans().has_regions());
        assert_eq!(stage.plans().regions(), [1, 2, 3, 4, 5].map(region));
        let segment = road(2, 5).segment;
        let place = Vec2::new(62.0, 30.0);
        assert_eq!(stage.plans().distance(segment, place), None);
        let length = stage.plans().measure(segment).unwrap();
        assert!((15.0..30.0).contains(&length), "{length}");
        assert!(stage.plans().distance(segment, place).unwrap() < 8.0);
        let line = stage.plans().line(segment).unwrap();
        for place in line {
            assert!(stage.plans().distance(segment, place).unwrap() < 1e-3);
        }

        stage.plans().forget();
        assert!(stage.plans().is_needed && !stage.plans().are_ready());
        assert!(stage.plans().regions().is_empty());
        assert_eq!(stage.plans().measure(segment), None);
        stage.wait();
        assert_eq!(stage.plans().measure(segment), Some(length));
        // It is the same if there is no time to wait.
        let map = stage.world.resource::<WorldMap>();
        assert_eq!(RoadPlans::on(map).measure(segment), Some(length));

        // Another map can come in between, and then nobody has to look again.
        let kept = stage.plans().set_aside();
        assert!(!stage.plans().are_ready());
        stage.wait();
        let bridge = stage.plans().bridge_at(Vec2::new(40.0, 8.0), 2.0).unwrap();
        stage.world.spawn(Bridge::new(bridge));
        stage.plans().forget();
        stage.plans().go_back_to(kept);
        assert_eq!(stage.plans().measure(segment), Some(length));
        // What has been built since then is found all the same.
        assert_eq!(stage.plans().joint_of(&bridge), None);
        stage.update();
        assert!(stage.plans().joint_of(&bridge).is_some());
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
