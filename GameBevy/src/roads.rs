//! The roads, paths and bridges of the saved game on the map, and building more of them. Where
//! they can go and what clicks do is the same in every program, so `world_view_bevy` has that.
//! This says when, keeps what comes out of it, and finds out why something can't be built.

use std::collections::HashSet;

use bevy::{ecs::system::SystemParam, prelude::*};
use world_view_bevy::{
    Step as Phase, bridge_building,
    bridge_building::{BridgeBuildingPlugin, BridgeTools, Raised},
    camera::Viewpoint,
    map::WorldMap,
    model_files::ModelFiles,
    region::RegionId,
    road_building,
    road_building::{Laid, RoadBuildingPlugin, RoadTools},
    roads::{Bridge, Crossing, Joint, NoBridge, Road, RoadPlans, Segment, missing_parts},
    sight::meet,
};

use crate::{
    aim::Aiming,
    day::{self, Day, RoadEnd},
    founding::{Founding, Step},
    game::Game,
    ids::BridgeId,
};

const NO_REGIONS: &str = "This map has no regions for roads to connect.";

/// How far beside a road the cursor can be, in window pixels.
const NEAR_ROAD: f32 = 11.0;

pub struct RoadsPlugin;

impl Plugin for RoadsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((RoadBuildingPlugin, BridgeBuildingPlugin))
            .init_resource::<Refusal>()
            .init_resource::<Problem>()
            .add_systems(
                Update,
                (
                    show_saved
                        .run_if(resource_exists_and_changed::<Game>)
                        .run_if(resource_exists::<WorldMap>)
                        // What is saved in this frame is on the map already.
                        .before(save_bridges)
                        .before(Phase::Draw),
                    begin
                        .run_if(resource_changed::<Founding>)
                        .in_set(Aiming::Ask),
                    // By now, the click of this frame has done what it does.
                    (save_bridges, save_roads, find_problem)
                        .chain()
                        .run_if(resource_exists::<Game>)
                        .in_set(Phase::Show),
                ),
            );
    }
}

/// Marks a bridge on the map that is in the saved game.
#[derive(Component)]
pub struct SavedBridge(pub BridgeId);

/// The same for a road, with what the saved game says about it.
#[derive(Component)]
pub struct SavedRoad(pub day::Road);

/// All roads of the saved game that are on the map.
#[derive(SystemParam)]
pub struct SavedRoads<'w, 's> {
    viewpoint: Res<'w, Viewpoint>,
    map: Res<'w, WorldMap>,
    pub all: Query<'w, 's, (Entity, &'static Road, &'static SavedRoad)>,
}

impl SavedRoads<'_, '_> {
    /// The road that the cursor is on, or close enough to it.
    pub fn at(&self, cursor: Vec2, plans: &RoadPlans) -> Option<(Entity, day::Road)> {
        let place = meet(&self.map, self.viewpoint.sight(cursor))?;
        let near = NEAR_ROAD / self.viewpoint.scale_at(place);
        let roads = self.all.iter().filter_map(|(entity, road, saved)| {
            let distance = plans.distance(road.segment, place.xz())?;
            (distance < near).then_some((distance, (entity, saved.0)))
        });
        Some(roads.min_by(|(a, _), (b, _)| a.total_cmp(b))?.1)
    }
}

/// Why the last thing that the player wanted to build isn't there.
#[derive(Resource, Default)]
struct Refusal(Option<String>);

/// Why the player can't build a road or a bridge at the moment, or not where the cursor is.
#[derive(Resource, Default, PartialEq)]
pub struct Problem(pub Option<String>);

impl day::Bridge {
    pub fn new(crossing: &Crossing, regions: [RegionId; 2]) -> Self {
        Self {
            id: BridgeId::new(),
            x: crossing.middle.x,
            y: crossing.middle.y,
            ahead: crossing.ahead.to_array(),
            width: crossing.width,
            reach: crossing.reach,
            regions: regions.map(RegionId::raw),
        }
    }

    /// The same bridge on another map, where it is this one.
    pub fn moved(&self, crossing: &Crossing) -> Self {
        Self {
            x: crossing.middle.x,
            y: crossing.middle.y,
            ahead: crossing.ahead.to_array(),
            width: crossing.width,
            reach: crossing.reach,
            ..*self
        }
    }

    pub fn crossing(&self) -> Crossing {
        Crossing {
            middle: Vec2::new(self.x, self.y),
            ahead: Vec2::from(self.ahead),
            width: self.width,
            reach: self.reach,
        }
    }
}

/// A road on the map as it is in the saved game.
fn written(road: &Road, day: &Day) -> Option<day::Road> {
    let region = road.segment.region;
    let [from, to] = road.segment.ends().map(|joint| match joint {
        Joint::Middle(_) => Some(RoadEnd::Middle),
        Joint::Edge(one, other) => {
            let beyond = if one == region { other } else { one };
            Some(RoadEnd::Border(beyond.raw()))
        }
        Joint::Bridge(key, ..) => {
            let bridge = day.bridges.iter().find(|it| it.crossing().key() == key)?;
            Some(RoadEnd::Bridge(bridge.id))
        }
    });
    Some(day::Road::new(road.kind, region.raw(), [from?, to?]))
}

/// The opposite of that.
pub fn on_map(road: &day::Road, day: &Day) -> Option<Road> {
    let region = RegionId::from_raw(road.region)?;
    let [from, to] = road.ends.map(|end| match end {
        RoadEnd::Middle => Some(Joint::Middle(region)),
        RoadEnd::Border(beyond) => Some(Joint::edge(region, RegionId::from_raw(beyond)?)),
        RoadEnd::Bridge(id) => {
            let bridge = day.bridges.iter().find(|it| it.id == id)?;
            let [one, other] = bridge.regions.map(RegionId::from_raw);
            Some(Joint::bridge(&bridge.crossing(), one?, other?))
        }
    });
    let segment = Segment::new(region, [from?, to?]);
    Some(Road {
        wear: road.wear().look(),
        ..Road::new(segment, road.kind)
    })
}

/// Puts everything on the map that isn't there yet, and takes away what is gone.
fn show_saved(
    game: Res<Game>,
    bridges: Query<(Entity, &SavedBridge)>,
    mut roads: Query<(Entity, &SavedRoad, &mut Road)>,
    mut commands: Commands,
) {
    let day = game.day();
    for (entity, SavedBridge(id)) in &bridges {
        if !day.bridges.iter().any(|it| it.id == *id) {
            commands.entity(entity).despawn();
        }
    }
    for (entity, SavedRoad(road), mut on_map) in &mut roads {
        match day.roads.iter().find(|it| it.is_same(road)) {
            // There can be a roadblock by now, and it can be more worn.
            Some(now) if now != road => {
                commands.entity(entity).insert(SavedRoad(*now));
                let wear = now.wear().look();
                if on_map.wear != wear {
                    on_map.wear = wear;
                }
            }
            Some(_) => {}
            None => commands.entity(entity).despawn(),
        }
    }
    for bridge in &day.bridges {
        if !bridges.iter().any(|it| it.1.0 == bridge.id) {
            let on_map = Bridge::new(bridge.crossing());
            commands.spawn((Raised, on_map, SavedBridge(bridge.id)));
        }
    }
    for road in &day.roads {
        if !roads.iter().any(|it| it.1.0.is_same(road))
            && let Some(on_map) = on_map(road, day)
        {
            commands.spawn((Laid, on_map, SavedRoad(*road)));
        }
    }
}

/// Says what clicks are for.
fn begin(
    founding: Res<Founding>,
    game: Res<Game>,
    mut roads: ResMut<RoadTools>,
    mut bridges: ResMut<BridgeTools>,
    mut plans: ResMut<RoadPlans>,
    mut refusal: ResMut<Refusal>,
) {
    roads.active = matches!(founding.step, Some(Step::Road(_)));
    bridges.active = founding.step == Some(Step::Bridge);
    refusal.0 = None;
    if matches!(founding.step, Some(Step::Destroy | Step::Roadblock)) {
        plans.is_needed = true;
    }
    if !roads.active && !bridges.active {
        return;
    }
    if let Some(Step::Road(kind)) = founding.step {
        roads.kind = kind;
        roads.first = None;
        roads.region = None;
    }
    plans.is_needed = true;
    let closed = regions_of_others(game.day());
    roads.closed.clone_from(&closed);
    bridges.closed = closed;
}

/// The regions that the player's country can't build in.
fn regions_of_others(day: &Day) -> HashSet<RegionId> {
    let others = day.countries.iter().map(|it| it.id);
    let others = others.filter(|it| Some(*it) != day.player);
    let regions = others.flat_map(|it| day.regions_of(it));
    regions.filter_map(RegionId::from_raw).collect()
}

/// Keeps the bridge that the player has just built. If that isn't possible, there is none.
fn save_bridges(
    new: Query<(Entity, &Bridge), (With<Raised>, Without<SavedBridge>)>,
    plans: Res<RoadPlans>,
    mut game: ResMut<Game>,
    mut refusal: ResMut<Refusal>,
    mut commands: Commands,
) {
    for (entity, bridge) in &new {
        let crossing = &bridge.crossing;
        let [Some(one), Some(other)] = crossing.ends().map(|end| plans.region_at(end)) else {
            commands.entity(entity).despawn();
            continue;
        };
        let bridge = day::Bridge::new(crossing, [one, other]);
        let result = game.change(|day| day.build_bridge(bridge));
        match &result {
            Ok(()) => _ = commands.entity(entity).insert(SavedBridge(bridge.id)),
            Err(_) => commands.entity(entity).despawn(),
        }
        refusal.0 = result.err();
    }
}

/// Keeps the road that the player has just built, or the one that a path has become. If that isn't
/// possible, everything is as it was before.
fn save_roads(
    mut roads: Query<(Entity, &mut Road, Option<&SavedRoad>), (With<Laid>, Changed<Road>)>,
    mut game: ResMut<Game>,
    mut refusal: ResMut<Refusal>,
    mut commands: Commands,
) {
    for (entity, mut road, saved) in &mut roads {
        let before = saved.map(|it| it.0);
        let Some(mut new) = written(&road, game.day()) else {
            continue;
        };
        new.roadblock = before.and_then(|it| it.roadblock);
        // Only another kind of road is new.
        let same = before.filter(|it| it.is_same(&new));
        new.worn = same.map_or(0, |it| it.worn);
        if before == Some(new) {
            continue;
        }
        let result = game.change(|day| day.build_road(new, before));
        if result.is_ok() {
            commands.entity(entity).insert(SavedRoad(new));
        } else if let Some(before) = before.and_then(|it| on_map(&it, game.day())) {
            *road = before;
        } else {
            commands.entity(entity).despawn();
        }
        refusal.0 = result.err();
    }
}

/// Finds out what is wrong with what the player wants to build.
fn find_problem(
    founding: Res<Founding>,
    game: Res<Game>,
    roads: Res<RoadTools>,
    bridges: Res<BridgeTools>,
    plans: Res<RoadPlans>,
    refusal: Res<Refusal>,
    files: Option<Res<ModelFiles>>,
    mut problem: ResMut<Problem>,
) {
    let result = match founding.step {
        Some(Step::Road(_) | Step::Bridge) if refusal.0.is_some() => {
            refusal.0.clone().map_or(Ok(()), Err)
        }
        Some(Step::Road(_) | Step::Bridge) if plans.are_ready() && !plans.has_regions() => {
            Err(NO_REGIONS.into())
        }
        Some(Step::Road(_)) => check_road(&roads, game.day()),
        Some(Step::Bridge) => {
            let missing = files.map_or(Vec::new(), |files| missing_parts(&files).collect());
            check_bridge(bridges.aim, &missing, game.day())
        }
        _ => Ok(()),
    };
    problem.set_if_neq(Problem(result.err()));
}

fn check_road(tools: &RoadTools, day: &Day) -> Result<(), String> {
    match (tools.aim, tools.first) {
        (road_building::Aim::End(_, None), _) => {
            Err("There is no way to get there without a bridge.".into())
        }
        (_, None) => day.check_region(tools.region.map(RegionId::raw)),
        _ => Ok(()),
    }
}

fn check_bridge(aim: bridge_building::Aim, missing: &[&str], day: &Day) -> Result<(), String> {
    if !missing.is_empty() {
        let missing = missing.join(", ");
        return Err(format!("Bridges need these models: {missing}"));
    }
    match aim {
        bridge_building::Aim::Blocked(NoBridge::TooWide) => {
            Err("The water is too wide here.".into())
        }
        bridge_building::Aim::Blocked(NoBridge::NoGround) => {
            Err("The ground isn't good enough for a bridge here.".into())
        }
        bridge_building::Aim::Closed(region) => day.check_region(Some(region.raw())),
        _ => Ok(()),
    }
}

#[cfg(test)]
pub mod tests {
    use std::{fs, sync::Arc};

    use world_view_bevy::{
        map::{FRESH_PER_PIXEL, Relief, SHORE},
        region::{RegionKind, RegionMap},
        roads::RoadKind,
    };

    use super::*;
    use crate::{
        colors::CountryColor,
        data_folder::{self, tests::Folder},
        day::{Ground, tests::SPOT},
        founding::tests::{SIZE, app_on, click_at, day, move_to, press_on_map, step},
        game::tests::founded_game,
    };

    const PAVED: Step = Step::Road(RoadKind::Paved);

    /// Four regions side by side, with a river between the first two.
    pub fn map() -> WorldMap {
        let mut map = WorldMap::new(SIZE.x, SIZE.y);
        let pixels = SIZE.element_product() as usize;
        let column = |index: usize| index % SIZE.x as usize;
        let mut relief = Relief::flat(pixels);
        for (index, pixel) in relief.fresh.iter_mut().enumerate() {
            let river = 2.0 - (column(index) as f32 + 0.5 - 50.0).abs();
            let fresh = f32::from(SHORE) + FRESH_PER_PIXEL * river;
            *pixel = fresh.clamp(0.0, 255.0) as u8;
        }
        map.set_land(vec![true; pixels], relief);
        let regions = (0..pixels).map(|index| region(1 + column(index) / 50));
        map.set_regions(Arc::new(RegionMap::new(regions.collect())));
        map
    }

    pub fn region(number: usize) -> RegionId {
        RegionId::new(RegionKind::Land, number)
    }

    fn middle(number: usize) -> Joint {
        Joint::Middle(region(number))
    }

    fn edge(one: usize, other: usize) -> Joint {
        Joint::edge(region(one), region(other))
    }

    /// The player's city is in the first region, and the one of somebody else in the last one.
    pub fn game(folder: &Folder) -> Game {
        let mut game = founded_game(folder);
        game.change(|day| {
            let first = day.player.unwrap();
            day.cities[0].x = 25.0;
            day.found_country("Borduria", CountryColor::numbered(0))?;
            let ground = Ground {
                place: Vec2::new(175.0, 75.0),
                region: Some(region(4).raw()),
                seed: 1,
            };
            day.found_city("Szohod", ground)?;
            day.people[0].place = Some(SPOT.into());
            day.choose_country(first)
        })
        .unwrap();
        game.survey(&map()).unwrap();
        assert_eq!(regions_of_others(game.day()), HashSet::from([region(4)]));
        game
    }

    fn begin(app: &mut App, what: Step) {
        app.world_mut().resource_mut::<Founding>().step = Some(what);
        app.update();
        app.update();
    }

    fn click(app: &mut App, joint: Joint) {
        let place = app.world().resource::<RoadPlans>().place(joint).unwrap();
        click_at(app, place);
    }

    /// What is wrong at the moment, or nothing.
    fn problem(app: &App) -> &str {
        let problem = &app.world().resource::<Problem>().0;
        problem.as_deref().unwrap_or_default()
    }

    /// The roads and bridges on the map, always in the same order.
    fn built(app: &mut App) -> (Vec<Road>, Vec<Bridge>) {
        let world = app.world_mut();
        let mut roads = world.query_filtered::<&Road, With<Laid>>();
        let mut roads: Vec<_> = roads.iter(world).copied().collect();
        roads.sort_by_key(|it| (it.segment.region.raw(), it.segment.ends() != [middle(3); 2]));
        let mut bridges = world.query_filtered::<&Bridge, With<Raised>>();
        (roads, bridges.iter(world).copied().collect())
    }

    #[test]
    fn everything_that_is_built_is_there_the_next_time() {
        let folder = Folder::new("roads");
        drop(game(&folder));
        let mut app = app_on(&folder, map);
        assert_eq!(built(&mut app), (vec![], vec![]));
        begin(&mut app, Step::Bridge);
        move_to(&mut app, Vec2::new(25.0, 40.0));
        assert_eq!(problem(&app), "");
        click_at(&mut app, Vec2::new(50.0, 40.0));
        // There is still time for others.
        assert_eq!(step(&app), Some(Step::Bridge));
        let bridge = day(&app).bridges[0];
        assert_eq!(bridge.regions, [region(1), region(2)].map(RegionId::raw));
        assert!((bridge.x - 50.0).abs() < 1.0);
        let crossing = bridge.crossing();
        assert_eq!(built(&mut app).1, [Bridge::new(crossing)]);
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(step(&app), None);

        // Here, nothing else tells the plans about it.
        let mut plans = app.world_mut().resource_mut::<RoadPlans>();
        plans.set_bridges(vec![crossing]);
        let joint = plans.joint_of(&crossing).unwrap();
        begin(&mut app, PAVED);
        for joint in [middle(1), joint, middle(2), edge(2, 3)] {
            click(&mut app, joint);
        }
        let ends = |app: &App| {
            let roads = day(app).roads.iter();
            roads.map(|it| it.ends).collect::<Vec<_>>()
        };
        let over = RoadEnd::Bridge(bridge.id);
        let border = RoadEnd::Border(region(3).raw());
        let expected = [
            [RoadEnd::Middle, over],
            [RoadEnd::Middle, over],
            [RoadEnd::Middle, border],
        ];
        assert_eq!(ends(&app), expected);
        assert_eq!(day(&app).roads[1].region, region(2).raw());

        let before = built(&mut app);
        assert_eq!((before.0.len(), before.1.len()), (3, 1));
        let saved = day(&app).clone();
        drop(app);
        let mut app = app_on(&folder, map);
        assert_eq!(*day(&app), saved);
        assert_eq!(built(&mut app), before);
        // It isn't there twice when something else changes.
        let mut game = app.world_mut().resource_mut::<Game>();
        game.end_day().unwrap();
        app.update();
        assert_eq!(built(&mut app), before);
        let mut roads = day(&app).roads.iter().zip(&saved.roads);
        assert!(roads.all(|(now, before)| now.is_same(before) && now.worn == 1));

        // The map shows how worn it is.
        let mut game = app.world_mut().resource_mut::<Game>();
        let wear = |day: &mut Day| {
            day.roads[0].worn = 200;
            Ok(())
        };
        game.change(wear).unwrap();
        app.update();
        let look = |app: &mut App| {
            let roads = built(app).0;
            roads.iter().map(|it| it.wear).max().unwrap()
        };
        assert_eq!(look(&mut app), 5);
        app.update();
        assert_eq!(day(&app).roads[0].worn, 200);
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(Day::repair_everything).unwrap();
        app.update();
        assert_eq!(built(&mut app), before);
    }

    #[test]
    fn a_path_can_become_a_road() {
        let folder = Folder::new("better-road");
        drop(game(&folder));
        let mut app = app_on(&folder, map);
        for kind in [RoadKind::Path, RoadKind::Paved, RoadKind::Path] {
            begin(&mut app, Step::Road(kind));
            click(&mut app, middle(2));
            click(&mut app, edge(2, 3));
            let kinds: Vec<_> = day(&app).roads.iter().map(|it| it.kind).collect();
            let expected = match day(&app).roads[0].kind {
                RoadKind::Path => [kind],
                RoadKind::Paved => [RoadKind::Paved],
            };
            assert_eq!(kinds, expected);
        }
        assert_eq!(day(&app).roads[0].kind, RoadKind::Paved);
    }

    #[test]
    fn nobody_builds_in_the_regions_of_others() {
        let folder = Folder::new("others");
        drop(game(&folder));
        let mut app = app_on(&folder, map);
        begin(&mut app, PAVED);
        let say = |app: &mut App, number: usize| {
            let place = app.world().resource::<RoadPlans>().place(middle(number));
            move_to(app, place.unwrap());
            app.update();
            problem(app).to_string()
        };
        assert_eq!(say(&mut app, 4), "This region belongs to Borduria.");
        assert_eq!(say(&mut app, 1), "");
        // Up to their border, but not further.
        for joint in [middle(3), edge(3, 4), middle(4)] {
            click(&mut app, joint);
        }
        assert_eq!(day(&app).roads.len(), 1);
    }

    #[test]
    fn the_escape_key_lets_go_first() {
        let folder = Folder::new("let-go");
        drop(game(&folder));
        let mut app = app_on(&folder, map);
        begin(&mut app, PAVED);
        click(&mut app, middle(2));
        let first = |app: &App| app.world().resource::<RoadTools>().first;
        assert_eq!(first(&app), Some(middle(2)));
        let mut press = || {
            let world = app.world_mut();
            let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::Escape);
            app.update();
            let world = app.world_mut();
            world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
            app.update();
            (step(&app), first(&app))
        };
        assert_eq!(press(), (Some(PAVED), None));
        assert_eq!(press(), (None, None));
        assert!(!app.world().resource::<RoadTools>().active);
    }

    #[test]
    fn nothing_is_there_that_could_not_be_saved() {
        let folder = Folder::new("unsaved-road");
        drop(game(&folder));
        let mut app = app_on(&folder, map);
        begin(&mut app, Step::Road(RoadKind::Path));
        click(&mut app, middle(2));
        click(&mut app, edge(2, 3));
        let before = built(&mut app);
        assert_eq!(before.0.len(), 1);

        let saves = data_folder::saves(&folder.0);
        fs::remove_dir_all(&saves).unwrap();
        fs::write(&saves, "").unwrap();
        // Neither a new one, nor a better one.
        for (kind, joint) in [(RoadKind::Path, middle(3)), (RoadKind::Paved, middle(2))] {
            begin(&mut app, Step::Road(kind));
            click(&mut app, edge(2, 3));
            click(&mut app, joint);
            assert!(problem(&app).contains("couldn't be saved"));
            assert_eq!(built(&mut app), before);
        }
        begin(&mut app, Step::Bridge);
        click_at(&mut app, Vec2::new(50.0, 40.0));
        assert!(problem(&app).contains("couldn't be saved"));
        assert_eq!(built(&mut app), before);
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(problem(&app), "");
    }

    #[test]
    fn roads_are_gone_when_the_map_is_divided_in_another_way() {
        let folder = Folder::new("another-map");
        let mut game = game(&folder);
        let crossing = Crossing {
            middle: Vec2::new(50.0, 40.0),
            ahead: Vec2::X,
            width: 4.0,
            reach: 2.5,
        };
        let bridge = day::Bridge::new(&crossing, [region(1), region(2)]);
        let road = |end| {
            let ends = [RoadEnd::Middle, end];
            day::Road::new(RoadKind::Path, region(2).raw(), ends)
        };
        let roads = [RoadEnd::Bridge(bridge.id), RoadEnd::Border(region(3).raw())].map(road);
        let count = |game: &Game| (game.day().bridges.len(), game.day().roads.len());
        let mut survey = |change: &dyn Fn(&mut WorldMap)| {
            game.change(|day| {
                day.bridges = vec![bridge];
                day.roads = roads.to_vec();
                Ok(())
            })
            .unwrap();
            let mut map = map();
            change(&mut map);
            game.survey(&map).unwrap();
            count(&game)
        };
        assert_eq!(survey(&|_| {}), (1, 2));
        // Without the river, there is no bridge, and no road to it.
        let pixels = SIZE.element_product() as usize;
        let dry = |map: &mut WorldMap| {
            let regions = map.regions().clone();
            map.set_land(vec![true; pixels], Relief::flat(pixels));
            map.set_regions(regions);
        };
        assert_eq!(survey(&dry), (0, 1));
        let other = |map: &mut WorldMap| {
            let regions = (0..pixels).map(|index| region(1 + index / (pixels / 4)));
            map.set_regions(Arc::new(RegionMap::new(regions.collect())));
        };
        assert_eq!(survey(&other), (0, 0));
    }
}
