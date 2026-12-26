//! Building roads and paths with clicks. They lead from joint to joint: from the middle of a
//! region to the middle of one of its edges, or from there to another edge. The bridges that the
//! user has built are joints too, and roads only cross water on those. All of them are gone when
//! another map is opened.
//!
//! Not every program needs this, so those that do add the plugin. They say what clicks are for,
//! and save the roads if they want to keep them.

use std::collections::HashSet;

use crate::{
    Step,
    camera::Viewpoint,
    controls::{Clicks, Keys, Pointer},
    map::{MapOpened, WorldMap},
    region::RegionId,
    roads::{Bridge, Joint, Road, RoadKind, RoadLook, RoadPlans, Segment},
    sight::{height_at, meet},
    widgets::{BRASS, INK, PAPER, WARNING},
};
use bevy::{ecs::entity::EntityHashSet, prelude::*};

use crate::bridge_building::{BridgeTools, Raised, deck, nearest};

/// How far beside a marker the cursor can be and still mean it, and how far beside a road, in
/// window pixels.
const NEAR_MARKER: f32 = 16.0;
const NEAR_ROAD: f32 = 12.0;

/// How large a marker is, and how large the one is that the cursor is on, in window pixels.
const MARKER: f32 = 13.0;
const LARGE_MARKER: f32 = 18.0;

/// The color of the joint that the next road begins at.
const CHOSEN: Color = Color::srgb(0.3, 0.62, 0.95);

pub struct RoadBuildingPlugin;

impl Plugin for RoadBuildingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RoadTools>()
            .init_resource::<BridgeTools>()
            .add_systems(
                Update,
                (
                    aim,
                    use_clicks,
                    let_go,
                    follow_bridges,
                    show_plan,
                    show_markers,
                )
                    .chain()
                    .after(Step::Navigate)
                    .before(Step::Draw)
                    .run_if(resource_exists::<Viewpoint>)
                    .run_if(resource_exists::<WorldMap>),
            )
            .add_observer(|_: On<MapOpened>, mut commands: Commands| {
                commands.run_system_cached(remove_all);
            });
    }
}

/// What clicks on the map do.
#[derive(Resource, Default)]
pub struct RoadTools {
    /// Whether they do anything at all.
    pub active: bool,
    /// Whether they remove roads instead of building them.
    pub removes: bool,
    pub kind: RoadKind,
    /// Where the next road begins.
    pub first: Option<Joint>,
    /// What the cursor is on.
    pub aim: Aim,
    /// What there is to say about the last thing that the user wanted.
    pub notice: Option<&'static str>,
    /// The region that shows its joints, which is the last one that the cursor was on.
    pub region: Option<RegionId>,
    /// Regions that there can't be any new roads in. They have no joints to choose.
    pub closed: HashSet<RegionId>,
    /// A road that the program wants to remove. It looks like the one that a click would remove,
    /// even while clicks don't do anything here.
    pub marked: Option<Entity>,
}

/// What a click would be about.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Aim {
    #[default]
    Nothing,
    /// A place for the next road to begin.
    Start(Joint),
    /// A place for it to end, and how long it would be, unless there is no way.
    End(Joint, Option<f32>),
    /// A road that is there already.
    Road(Entity),
}

impl Aim {
    fn joint(self) -> Option<Joint> {
        match self {
            Self::Start(joint) | Self::End(joint, _) => Some(joint),
            Self::Nothing | Self::Road(_) => None,
        }
    }
}

/// Marks the roads that the user has built.
#[derive(Component)]
pub struct Laid;

/// Marks the one that shows where the next one would be.
#[derive(Component)]
struct Plan;

/// One of the points in the window that show where roads can begin and end.
#[derive(Component)]
struct Marker;

pub fn remove_all(
    roads: Query<Entity, With<Laid>>,
    mut tools: ResMut<RoadTools>,
    mut commands: Commands,
) {
    for road in &roads {
        commands.entity(road).despawn();
    }
    tools.first = None;
    tools.region = None;
    tools.notice = None;
}

/// Builds a road, unless there is one already that is at least as good.
pub fn lay(
    segment: Segment,
    kind: RoadKind,
    roads: impl IntoIterator<Item = (Entity, Road)>,
    plans: &RoadPlans,
    commands: &mut Commands,
) {
    let mut roads = roads.into_iter();
    match roads.find(|(_, road)| plans.are_same(road.segment, segment)) {
        Some((entity, road)) => {
            if road.kind == RoadKind::Path && kind == RoadKind::Paved {
                commands.entity(entity).insert(Road::new(segment, kind));
            }
        }
        None => {
            commands.spawn((Laid, Road::new(segment, kind)));
        }
    }
}

/// The joints that can be chosen at the moment.
fn choices(tools: &RoadTools, plans: &RoadPlans) -> Vec<Joint> {
    if !tools.active || tools.removes {
        return Vec::new();
    }
    let is_open = |region: &RegionId| !tools.closed.contains(region);
    match (tools.first, tools.region.filter(is_open)) {
        (Some(first), _) => {
            let mut joints = plans.joints_after(first);
            joints.retain(|joint| {
                let segment = Segment::between(first, *joint);
                segment.is_some_and(|it| is_open(&it.region))
            });
            joints
        }
        (None, Some(region)) => plans.joints(region),
        (None, None) => Vec::new(),
    }
}

/// Where a joint is in the window.
fn in_window(
    joint: Joint,
    plans: &RoadPlans,
    viewpoint: &Viewpoint,
    map: &WorldMap,
) -> Option<Vec2> {
    let place = match plans.bridge(joint) {
        Some(bridge) => deck(&bridge, map)[1],
        None => {
            let place = plans.place(joint)?;
            Vec3::new(place.x, height_at(map, place), place.y)
        }
    };
    viewpoint
        .is_ahead(place)
        .then(|| viewpoint.cursor_at(place))
}

/// Finds out what the cursor is on.
fn aim(
    mut tools: ResMut<RoadTools>,
    mut plans: ResMut<RoadPlans>,
    pointer: Pointer,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    roads: Query<(Entity, &Road), With<Laid>>,
    bridges: Query<(Entity, &Bridge), With<Raised>>,
) {
    let tools = tools.bypass_change_detection();
    let cursor = pointer
        .position()
        .filter(|_| tools.active && pointer.is_on_map());
    let place = cursor.and_then(|cursor| meet(&map, viewpoint.sight(cursor)));
    let place = place.map(|place| place.xz());
    let plans = plans.bypass_change_detection();
    // All of a bridge counts as its joint, not only the marker. What is behind it doesn't matter.
    let bridge = cursor.and_then(|cursor| nearest(bridges.iter(), cursor, &viewpoint, &map));
    let bridge = bridge.and_then(|(_, bridge)| plans.joint_of(&bridge.crossing));
    let region = match bridge.map(Joint::regions) {
        Some(sides) => tools
            .region
            .filter(|it| sides.contains(it))
            .or(Some(sides[0])),
        None => place.and_then(|place| plans.region_at(place)),
    };
    if let Some(region) = region.filter(|it| !plans.joints(*it).is_empty()) {
        // Over the sea, the last one keeps its markers.
        tools.region = Some(region);
    }

    tools.aim = Aim::Nothing;
    if tools.removes {
        let Some(place) = place else {
            return;
        };
        let distances = roads
            .iter()
            .filter_map(|(entity, road)| Some((plans.distance(road.segment, place)?, entity)));
        let nearest = distances.min_by(|(a, _), (b, _)| a.total_cmp(b));
        if let Some((_, road)) = nearest.filter(|(away, _)| away * viewpoint.scale() < NEAR_ROAD) {
            tools.aim = Aim::Road(road);
        }
        return;
    }
    let Some(cursor) = cursor else {
        return;
    };
    let choices = choices(tools, plans);
    let distances = choices.iter().filter_map(|joint| {
        let there = in_window(*joint, plans, &viewpoint, &map)?;
        Some((there.distance(cursor), *joint))
    });
    let nearest = distances.min_by(|(a, _), (b, _)| a.total_cmp(b));
    let nearest = nearest.filter(|(away, _)| *away < NEAR_MARKER);
    let bridge = bridge.filter(|bridge| choices.contains(bridge));
    let Some(joint) = nearest.map(|(_, joint)| joint).or(bridge) else {
        return;
    };
    tools.aim = match tools.first {
        None => Aim::Start(joint),
        Some(first) => {
            let segment = Segment::between(first, joint);
            Aim::End(joint, segment.and_then(|segment| plans.measure(segment)))
        }
    };
}

fn use_clicks(
    mut tools: ResMut<RoadTools>,
    plans: Res<RoadPlans>,
    roads: Query<(Entity, &Road), With<Laid>>,
    mut clicks: Clicks,
    mut commands: Commands,
) {
    if clicks.next(tools.active).is_none() {
        return;
    }
    tools.notice = None;
    match tools.aim {
        Aim::Road(road) => commands.entity(road).despawn(),
        // The next road can go on from there.
        Aim::Start(joint) => tools.first = Some(joint),
        Aim::End(joint, Some(_)) => {
            let segment = tools.first.and_then(|first| Segment::between(first, joint));
            if let Some(segment) = segment {
                let roads = roads.iter().map(|(entity, road)| (entity, *road));
                lay(segment, tools.kind, roads, &plans, &mut commands);
            }
            tools.first = Some(joint);
        }
        Aim::End(_, None) => {}
        Aim::Nothing => tools.first = None,
    }
}

fn let_go(keys: Keys, mut tools: ResMut<RoadTools>) {
    let is_over = !tools.active || tools.removes || keys.just_pressed(KeyCode::Escape);
    if is_over && tools.first.is_some() {
        tools.first = None;
    }
}

/// When a bridge is removed, the roads that there is no way for without it go away too.
fn follow_bridges(
    mut removed: RemovedComponents<Raised>,
    bridges: Query<&Bridge, With<Raised>>,
    roads: Query<(Entity, &Road), With<Laid>>,
    mut plans: ResMut<RoadPlans>,
    mut tools: ResMut<RoadTools>,
    mut commands: Commands,
) {
    if removed.read().count() == 0 {
        return;
    }
    // It may not know about it yet.
    plans.set_bridges(bridges.iter().map(|it| it.crossing).collect());
    for (entity, road) in &roads {
        if plans.measure(road.segment).is_none() {
            commands.entity(entity).despawn();
        }
    }
    if tools
        .first
        .is_some_and(|joint| plans.place(joint).is_none())
    {
        tools.first = None;
    }
}

/// Shows the road that a click would build or remove.
fn show_plan(
    tools: Res<RoadTools>,
    bridges: Res<BridgeTools>,
    mut plans: ResMut<RoadPlans>,
    plan: Option<Single<(Entity, &mut Road), With<Plan>>>,
    mut roads: Query<(Entity, &mut Road), (With<Laid>, Without<Plan>)>,
    // The bridge that could be removed, and the roads that would go with it.
    mut doomed: Local<(Option<Joint>, EntityHashSet)>,
    mut commands: Commands,
) {
    let wanted = match (tools.aim, tools.first) {
        (Aim::End(joint, Some(_)), Some(first)) => Segment::between(first, joint),
        _ => None,
    };
    let wanted = wanted.map(|segment| Road {
        look: RoadLook::Planned,
        ..Road::new(segment, tools.kind)
    });
    match (plan, wanted) {
        (Some(mut plan), Some(wanted)) => {
            plan.1.set_if_neq(wanted);
        }
        (Some(plan), None) => commands.entity(plan.0).despawn(),
        (None, Some(wanted)) => {
            commands.spawn((Plan, wanted));
        }
        (None, None) => {}
    }
    if doomed.0 != bridges.doomed {
        let plans = plans.bypass_change_detection();
        let lost = bridges.doomed.map(|bridge| {
            let roads = roads.iter();
            let lost = roads.filter(|(_, road)| plans.depends_on(road.segment, bridge));
            lost.map(|(entity, _)| entity).collect()
        });
        *doomed = (bridges.doomed, lost.unwrap_or_default());
    }
    for (entity, mut road) in &mut roads {
        let is_meant = tools.aim == Aim::Road(entity) || tools.marked == Some(entity);
        let look = match is_meant || doomed.1.contains(&entity) {
            true => RoadLook::Marked,
            false => RoadLook::Built,
        };
        if road.look != look {
            road.look = look;
        }
    }
}

/// Puts the markers where they belong: round ones for the middles of regions, and square ones for
/// edges and bridges.
fn show_markers(
    tools: Res<RoadTools>,
    plans: Res<RoadPlans>,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    mut markers: Query<(Entity, &mut Node, &mut BackgroundColor, &mut BorderColor), With<Marker>>,
    mut commands: Commands,
) {
    let chosen = tools.first.filter(|_| tools.active);
    let wanted = choices(&tools, &plans).into_iter().chain(chosen);
    let mut wanted = wanted.filter_map(|joint| {
        let place = in_window(joint, &plans, &viewpoint, &map)?;
        let is_meant = tools.aim.joint() == Some(joint);
        let color = match tools.aim {
            _ if chosen == Some(joint) => CHOSEN,
            Aim::End(_, None) if is_meant => WARNING,
            _ if is_meant => BRASS,
            _ => PAPER,
        };
        let size = if is_meant { LARGE_MARKER } else { MARKER };
        let node = Node {
            position_type: PositionType::Absolute,
            left: px(place.x - size / 2.0),
            top: px(place.y - size / 2.0),
            width: px(size),
            height: px(size),
            border: UiRect::all(px(2)),
            border_radius: match joint {
                Joint::Middle(_) => BorderRadius::MAX,
                Joint::Edge(..) | Joint::Bridge(..) => BorderRadius::all(px(3)),
            },
            ..default()
        };
        Some((node, BackgroundColor(color), BorderColor::all(INK)))
    });
    for (entity, mut node, mut color, mut border) in &mut markers {
        let Some(marker) = wanted.next() else {
            commands.entity(entity).despawn();
            continue;
        };
        node.set_if_neq(marker.0);
        color.set_if_neq(marker.1);
        border.set_if_neq(marker.2);
    }
    for marker in wanted {
        // The menus are above them, and they are no obstacle for the mouse.
        commands.spawn((Marker, marker, GlobalZIndex(-1), Pickable::IGNORE));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::{
        controls::LeftButton,
        map::{self, FRESH_PER_PIXEL, MapPlugin, Relief, SHORE},
        minimap::Minimap,
        region::{RegionKind, RegionMap},
        widgets::CoversMap,
    };
    use bevy::{input_focus::InputFocus, ui::RelativeCursorPosition, window::PrimaryWindow};

    use super::*;

    const SIZE: UVec2 = UVec2::new(200, 150);

    /// Four regions side by side: three with land, and the sea.
    fn map() -> WorldMap {
        map_with_river(-100.0)
    }

    /// The same with a river that flows from the north to the south.
    fn map_with_river(x: f32) -> WorldMap {
        let mut map = WorldMap::new(SIZE.x, SIZE.y);
        let pixels = SIZE.element_product() as usize;
        let column = |index: usize| index % SIZE.x as usize / 50;
        let land = (0..pixels).map(|index| column(index) < 3).collect();
        let mut relief = Relief::flat(pixels);
        for (index, pixel) in relief.fresh.iter_mut().enumerate() {
            let place = (index % SIZE.x as usize) as f32 + 0.5;
            let fresh = f32::from(SHORE) + FRESH_PER_PIXEL * (2.0 - (place - x).abs());
            *pixel = fresh.clamp(0.0, 255.0) as u8;
        }
        map.set_land(land, relief);
        let regions = (0..pixels).map(|index| match column(index) {
            3 => RegionId::new(RegionKind::DeepWater, 1),
            column => region(1 + column),
        });
        map.set_regions(Arc::new(RegionMap::new(regions.collect())));
        map
    }

    fn region(number: usize) -> RegionId {
        RegionId::new(RegionKind::Land, number)
    }

    fn middle(number: usize) -> Joint {
        Joint::Middle(region(number))
    }

    fn edge(one: usize, other: usize) -> Joint {
        Joint::edge(region(one), region(other))
    }

    fn app() -> App {
        app_with(map)
    }

    fn app_with(map: impl Fn() -> WorldMap) -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .init_resource::<LeftButton>()
            .insert_resource(Viewpoint::new(SIZE.as_vec2(), SIZE.as_vec2()))
            .insert_resource(RoadPlans::on(&map()))
            .add_plugins((MapPlugin, RoadBuildingPlugin));
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app.world_mut()
            .spawn((Minimap, RelativeCursorPosition::default(), Node::default()));
        app.world_mut().spawn((CoversMap, Node::default()));
        map::open(app.world_mut(), map());
        tools(&mut app).active = true;
        app.update();
        app
    }

    fn tools(app: &mut App) -> Mut<'_, RoadTools> {
        app.world_mut().resource_mut()
    }

    fn point_at(app: &mut App, place: Vec2) {
        let viewpoint = app.world().resource::<Viewpoint>();
        let cursor = viewpoint.cursor_at(Vec3::new(place.x, 0.0, place.y));
        let world = app.world_mut();
        let mut window = world.query::<&mut Window>().single_mut(world).unwrap();
        window.set_cursor_position(Some(cursor));
        app.update();
    }

    fn place(app: &App, joint: Joint) -> Vec2 {
        app.world().resource::<RoadPlans>().place(joint).unwrap()
    }

    fn click_on(app: &mut App, place: Vec2) {
        point_at(app, place);
        for is_down in [true, false] {
            let world = app.world_mut();
            let mut buttons = world.resource_mut::<ButtonInput<MouseButton>>();
            match is_down {
                true => buttons.press(MouseButton::Left),
                false => buttons.release(MouseButton::Left),
            }
            app.update();
            let world = app.world_mut();
            world.resource_mut::<ButtonInput<MouseButton>>().clear();
        }
        app.update();
    }

    fn click(app: &mut App, joint: Joint) {
        let place = place(app, joint);
        click_on(app, place);
    }

    /// All roads, and the one that would be the next.
    fn roads(app: &mut App) -> (Vec<Road>, Option<Road>) {
        let world = app.world_mut();
        let mut built: Vec<Road> = world
            .query_filtered::<&Road, With<Laid>>()
            .iter(world)
            .copied()
            .collect();
        built.sort_by_key(|road| road.segment.region.raw());
        let mut plan = world.query_filtered::<&Road, With<Plan>>();
        (built, plan.iter(world).next().copied())
    }

    fn markers(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query::<&Marker>().iter(world).count()
    }

    #[test]
    fn clicks_connect_the_markers() {
        let mut app = app();
        let start = place(&app, middle(1));
        point_at(&mut app, start);
        app.update();
        // The middle of the first region, and its only edge.
        assert_eq!(markers(&mut app), 2);
        assert_eq!(tools(&mut app).aim, Aim::Start(middle(1)));
        click(&mut app, middle(1));
        assert_eq!(tools(&mut app).first, Some(middle(1)));
        assert_eq!(roads(&mut app), (vec![], None));

        // The next one is shown before it is there.
        let first = Road::new(Segment::to_edge(region(1), region(2)), RoadKind::Path);
        let end = place(&app, edge(1, 2));
        point_at(&mut app, end);
        app.update();
        let Aim::End(joint, Some(length)) = tools(&mut app).aim else {
            panic!("{:?}", tools(&mut app).aim);
        };
        assert!(joint == edge(1, 2) && (20.0..35.0).contains(&length));
        let plan = Road {
            look: RoadLook::Planned,
            ..first
        };
        assert_eq!(roads(&mut app), (vec![], Some(plan)));
        click(&mut app, edge(1, 2));
        assert_eq!(roads(&mut app).0, [first]);

        // It goes on from there, straight through the second region.
        assert_eq!(tools(&mut app).first, Some(edge(1, 2)));
        tools(&mut app).kind = RoadKind::Paved;
        click(&mut app, edge(2, 3));
        let across = Segment::across(region(2), region(1), region(3));
        let across = Road::new(across, RoadKind::Paved);
        assert_eq!(roads(&mut app).0, [first, across]);
        // Clicks beside the markers let go.
        click_on(&mut app, Vec2::new(120.0, 20.0));
        assert_eq!(tools(&mut app).first, None);
        click_on(&mut app, Vec2::new(120.0, 20.0));
        assert_eq!(roads(&mut app).0.len(), 2);

        click(&mut app, middle(3));
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::Escape);
        app.update();
        assert_eq!(tools(&mut app).first, None);
        // Nothing happens while the menu is closed.
        tools(&mut app).active = false;
        click(&mut app, middle(3));
        assert_eq!(tools(&mut app).first, None);
        assert_eq!(markers(&mut app), 0);

        map::open(app.world_mut(), map());
        app.update();
        assert!(roads(&mut app).0.is_empty());
    }

    #[test]
    fn there_are_no_roads_in_closed_regions() {
        let mut app = app();
        tools(&mut app).closed.insert(region(2));
        for (number, count) in [(2, 0), (1, 2)] {
            let there = place(&app, middle(number));
            point_at(&mut app, there);
            app.update();
            assert_eq!(markers(&mut app), count);
            assert_eq!(tools(&mut app).region, Some(region(number)));
        }
        // Up to the edge, but not further.
        click(&mut app, middle(1));
        click(&mut app, edge(1, 2));
        assert_eq!(roads(&mut app).0.len(), 1);
        click(&mut app, middle(2));
        assert_eq!(roads(&mut app).0.len(), 1);
    }

    #[test]
    fn a_path_can_become_a_road() {
        let mut app = app();
        let mut build = |kind| {
            tools(&mut app).kind = kind;
            tools(&mut app).first = None;
            click(&mut app, middle(1));
            click(&mut app, edge(1, 2));
            let kinds = roads(&mut app).0.into_iter().map(|road| road.kind);
            kinds.collect::<Vec<_>>()
        };
        assert_eq!(build(RoadKind::Path), [RoadKind::Path]);
        assert_eq!(build(RoadKind::Paved), [RoadKind::Paved]);
        assert_eq!(build(RoadKind::Path), [RoadKind::Paved]);
    }

    #[test]
    fn clicks_connect_roads_to_bridges() {
        let mut app = app_with(|| map_with_river(65.0));
        // In the west of the second region, which has its middle on the other side of the river.
        let mut plans = app.world_mut().resource_mut::<RoadPlans>();
        let west = Segment::to_edge(region(2), region(1));
        assert_eq!(plans.measure(west), None);
        let crossing = plans.bridge_at(Vec2::new(65.0, 40.0), 2.0).unwrap();
        plans.set_bridges(vec![crossing]);
        let bridge = plans.joint_of(&crossing).unwrap();
        let raised = app.world_mut().spawn((Raised, Bridge::new(crossing))).id();
        tools(&mut app).kind = RoadKind::Paved;

        click(&mut app, middle(2));
        // Not only the marker counts, but all of the bridge.
        let [_, end] = crossing.ends();
        point_at(&mut app, end);
        app.update();
        let aim = tools(&mut app).aim;
        assert!(
            matches!(aim, Aim::End(it, Some(_)) if it == bridge),
            "{aim:?}"
        );
        click_on(&mut app, end);
        // The road goes on from there to the other side.
        assert_eq!(tools(&mut app).first, Some(bridge));
        click(&mut app, edge(1, 2));
        click(&mut app, middle(1));
        let ways = [
            (middle(1), edge(1, 2)),
            (middle(2), bridge),
            (bridge, edge(1, 2)),
        ];
        let ways =
            ways.map(|(from, to)| Road::new(Segment::between(from, to).unwrap(), RoadKind::Paved));
        assert_eq!(roads(&mut app).0, ways);
        // One that goes over the bridge on its way.
        tools(&mut app).first = None;
        click(&mut app, middle(2));
        click(&mut app, edge(1, 2));
        let over = Road::new(west, RoadKind::Paved);
        assert_eq!(roads(&mut app).0.last(), Some(&over));

        // Without the bridge, there is only one way left.
        app.world_mut().resource_mut::<BridgeTools>().doomed = Some(bridge);
        app.update();
        let looks: Vec<_> = roads(&mut app).0.iter().map(|road| road.look).collect();
        let [built, marked] = [RoadLook::Built, RoadLook::Marked];
        assert_eq!(looks, [built, marked, marked, marked]);
        app.world_mut().resource_mut::<BridgeTools>().doomed = None;
        tools(&mut app).first = Some(bridge);
        app.world_mut().despawn(raised);
        app.update();
        app.update();
        assert_eq!(roads(&mut app).0, ways[..1]);
        assert_eq!(tools(&mut app).first, None);
    }

    #[test]
    fn clicks_can_remove_roads() {
        let mut app = app();
        for joint in [middle(1), edge(1, 2), middle(2)] {
            click(&mut app, joint);
        }
        assert_eq!(roads(&mut app).0.len(), 2);
        tools(&mut app).removes = true;
        point_at(&mut app, Vec2::new(30.0, 20.0));
        app.update();
        let looks = |app: &mut App| {
            let roads = roads(app).0.into_iter();
            roads.map(|road| road.look).collect::<Vec<_>>()
        };
        assert_eq!(looks(&mut app), [RoadLook::Built; 2]);
        let [from, to] = [middle(1), edge(1, 2)].map(|joint| place(&app, joint));
        point_at(&mut app, from.midpoint(to));
        app.update();
        assert_eq!(looks(&mut app), [RoadLook::Marked, RoadLook::Built]);
        click_on(&mut app, from.midpoint(to));
        let left = roads(&mut app).0;
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].segment.region, region(2));
        // The other one is too far away from there.
        click_on(&mut app, from);
        assert_eq!(roads(&mut app).0.len(), 1);
    }
}
