//! Building bridges with clicks. A click on a river or lake builds the best bridge there. Roads
//! use it from then on. As with roads, bridges are gone when another map is opened, and a program
//! that needs this adds the plugin.

use std::collections::HashSet;

use crate::{
    Step,
    camera::Viewpoint,
    controls::{Clicks, Pointer},
    map::{MapOpened, WorldMap},
    region::RegionId,
    roads::{Bridge, Crossing, Joint, NoBridge, RoadLook, RoadPlans},
    sight::{height_at, meet},
};
use bevy::prelude::*;

/// How far beside the water the cursor can be and still mean it, in window pixels, and at least
/// and at most in map pixels.
const NEAR_WATER: f32 = 10.0;
const LEAST: f32 = 1.5;
const MOST: f32 = 6.0;

/// How far beside a bridge it can be, in window pixels or in map pixels, whichever is more.
const NEAR_BRIDGE: f32 = 12.0;
const WIDTH: f32 = 0.6;

/// About how much higher the middle of a bridge is than its ends, in map pixels.
const HUMP: f32 = 0.5;

pub struct BridgeBuildingPlugin;

impl Plugin for BridgeBuildingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BridgeTools>()
            .add_systems(
                Update,
                (aim, use_clicks, show_plan)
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
pub struct BridgeTools {
    /// Whether they do anything at all.
    pub active: bool,
    /// Whether they remove bridges instead of building them.
    pub removes: bool,
    /// What the cursor is on.
    pub aim: Aim,
    /// The joint of the bridge that a click would remove. The roads that lead to it would go too.
    pub doomed: Option<Joint>,
    /// Regions that no new bridge can lead to.
    pub closed: HashSet<RegionId>,
    /// A bridge that the program wants to remove. It looks like the one that a click would remove,
    /// even while clicks don't do anything here, and so do the roads that would go too.
    pub marked: Option<Entity>,
}

/// What a click would be about.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Aim {
    #[default]
    Nothing,
    /// A place for a bridge.
    Place(Crossing),
    /// A place where there can't be one.
    Blocked(NoBridge),
    /// A place where one would lead to a closed region.
    Closed(RegionId),
    /// A bridge that is there already.
    Bridge(Entity),
}

/// Marks the bridges that the user has built. Those that belong to roads aren't among them.
#[derive(Component)]
pub struct Raised;

/// Marks the one that shows where the next one would be.
#[derive(Component)]
struct Plan;

pub fn remove_all(bridges: Query<Entity, With<Raised>>, mut commands: Commands) {
    for bridge in &bridges {
        commands.entity(bridge).despawn();
    }
}

/// Finds out what the cursor is on.
fn aim(
    mut tools: ResMut<BridgeTools>,
    plans: Res<RoadPlans>,
    pointer: Pointer,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    bridges: Query<(Entity, &Bridge), With<Raised>>,
) {
    let tools = tools.bypass_change_detection();
    let marked = tools.marked.and_then(|it| bridges.get(it).ok());
    tools.aim = Aim::Nothing;
    tools.doomed = marked.and_then(|(_, bridge)| plans.joint_of(&bridge.crossing));
    let cursor = pointer
        .position()
        .filter(|_| tools.active && pointer.is_on_map());
    let Some(cursor) = cursor else {
        return;
    };
    if tools.removes {
        let bridge = nearest(bridges.iter(), cursor, &viewpoint, &map);
        if let Some((entity, bridge)) = bridge {
            tools.aim = Aim::Bridge(entity);
            tools.doomed = plans.joint_of(&bridge.crossing);
        }
        return;
    }
    let place = meet(&map, viewpoint.sight(cursor)).filter(|_| plans.are_ready());
    let Some(place) = place.map(|place| place.xz()) else {
        return;
    };
    let reach = (NEAR_WATER / viewpoint.scale()).clamp(LEAST, MOST);
    tools.aim = match plans.bridge_at(place, reach) {
        Ok(crossing) => {
            let regions = crossing.ends().map(|end| plans.region_at(end));
            let mut closed = regions.into_iter().flatten();
            let closed = closed.find(|it| tools.closed.contains(it));
            closed.map_or(Aim::Place(crossing), Aim::Closed)
        }
        Err(problem) => Aim::Blocked(problem),
    };
}

/// The bridge that the cursor is on.
pub fn nearest<'a>(
    bridges: impl Iterator<Item = (Entity, &'a Bridge)>,
    cursor: Vec2,
    viewpoint: &Viewpoint,
    map: &WorldMap,
) -> Option<(Entity, &'a Bridge)> {
    let distances = bridges.filter_map(|(entity, bridge)| {
        let away = distance(&bridge.crossing, cursor, viewpoint, map)?;
        (away < 1.0).then_some((away, (entity, bridge)))
    });
    let nearest = distances.min_by(|(a, _), (b, _)| a.total_cmp(b));
    nearest.map(|(_, bridge)| bridge)
}

/// About where the road on a bridge is: at one end, in the middle and at the other end. These are
/// map positions with their heights.
pub fn deck(crossing: &Crossing, map: &WorldMap) -> [Vec3; 3] {
    let [from, to] = crossing.ends();
    let ends = [from, to].map(|end| height_at(map, end));
    let deck = [
        (from, ends[0]),
        (crossing.middle, ends[0].max(ends[1]) + HUMP),
        (to, ends[1]),
    ];
    deck.map(|(place, height)| Vec3::new(place.x, height, place.y))
}

/// How far a bridge is from the cursor in the window. Everything below 1 is close enough. The
/// ground that one sees behind a bridge can be quite far away from it.
fn distance(
    crossing: &Crossing,
    cursor: Vec2,
    viewpoint: &Viewpoint,
    map: &WorldMap,
) -> Option<f32> {
    let places = deck(crossing, map);
    if !places.iter().all(|place| viewpoint.is_ahead(*place)) {
        return None;
    }
    let near = NEAR_BRIDGE.max(WIDTH * viewpoint.scale());
    let places = places.map(|place| viewpoint.cursor_at(place));
    let parts = places.windows(2).map(|ends| {
        let way = ends[1] - ends[0];
        let share = (cursor - ends[0]).dot(way) / way.length_squared().max(1e-3);
        cursor.distance(ends[0] + share.clamp(0.0, 1.0) * way) / near
    });
    parts.min_by(f32::total_cmp)
}

fn use_clicks(tools: Res<BridgeTools>, mut clicks: Clicks, mut commands: Commands) {
    if clicks.next(tools.active).is_none() {
        return;
    }
    match tools.aim {
        Aim::Place(crossing) => {
            commands.spawn((Raised, Bridge::new(crossing)));
        }
        Aim::Bridge(bridge) => commands.entity(bridge).despawn(),
        Aim::Nothing | Aim::Blocked(_) | Aim::Closed(_) => {}
    }
}

/// Shows the bridge that a click would build or remove.
fn show_plan(
    tools: Res<BridgeTools>,
    plan: Option<Single<(Entity, &mut Bridge), With<Plan>>>,
    mut bridges: Query<(Entity, &mut Bridge), (With<Raised>, Without<Plan>)>,
    mut commands: Commands,
) {
    let is_there = |crossing: &Crossing| bridges.iter().any(|(_, it)| it.crossing == *crossing);
    let wanted = match tools.aim {
        Aim::Place(crossing) if !is_there(&crossing) => Some(Bridge {
            look: RoadLook::Planned,
            ..Bridge::new(crossing)
        }),
        _ => None,
    };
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
    for (entity, mut bridge) in &mut bridges {
        let is_meant = tools.aim == Aim::Bridge(entity) || tools.marked == Some(entity);
        let look = match is_meant {
            true => RoadLook::Marked,
            false => RoadLook::Built,
        };
        if bridge.look != look {
            bridge.look = look;
        }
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

    /// Two regions with a river in between, and a wide lake in the west.
    fn map() -> WorldMap {
        let mut map = WorldMap::new(SIZE.x, SIZE.y);
        let pixels = SIZE.element_product() as usize;
        let mut relief = Relief::flat(pixels);
        let column = |index: usize| (index % SIZE.x as usize) as f32 + 0.5;
        for (index, pixel) in relief.fresh.iter_mut().enumerate() {
            let river = 2.0 - (column(index) - 100.0).abs();
            let lake = 20.0 - (column(index) - 30.0).abs();
            let fresh = f32::from(SHORE) + FRESH_PER_PIXEL * river.max(lake);
            *pixel = fresh.clamp(0.0, 255.0) as u8;
        }
        map.set_land(vec![true; pixels], relief);
        let regions = (0..pixels).map(|index| {
            let number = 1 + usize::from(column(index) > 100.0);
            RegionId::new(RegionKind::Land, number)
        });
        map.set_regions(Arc::new(RegionMap::new(regions.collect())));
        map
    }

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .init_resource::<LeftButton>()
            .insert_resource(Viewpoint::new(SIZE.as_vec2(), SIZE.as_vec2()))
            .insert_resource(RoadPlans::on(&map()))
            .add_plugins((MapPlugin, BridgeBuildingPlugin));
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app.world_mut()
            .spawn((Minimap, RelativeCursorPosition::default(), Node::default()));
        app.world_mut().spawn((CoversMap, Node::default()));
        map::open(app.world_mut(), map());
        tools(&mut app).active = true;
        app.update();
        app
    }

    fn tools(app: &mut App) -> Mut<'_, BridgeTools> {
        app.world_mut().resource_mut()
    }

    fn point_at(app: &mut App, x: f32, y: f32) -> Aim {
        let viewpoint = app.world().resource::<Viewpoint>();
        let cursor = viewpoint.cursor_at(Vec3::new(x, 0.0, y));
        let world = app.world_mut();
        let mut window = world.query::<&mut Window>().single_mut(world).unwrap();
        window.set_cursor_position(Some(cursor));
        app.update();
        app.update();
        tools(app).aim
    }

    fn click(app: &mut App, x: f32, y: f32) {
        point_at(app, x, y);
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

    /// What the bridges look like, and how many of them the user has built.
    fn bridges(app: &mut App) -> (Vec<RoadLook>, usize) {
        let world = app.world_mut();
        let mut all = world.query::<&Bridge>();
        let looks = all.iter(world).map(|bridge| bridge.look).collect();
        let mut built = world.query_filtered::<(), With<Raised>>();
        (looks, built.iter(world).count())
    }

    #[test]
    fn a_click_on_a_river_builds_a_bridge() {
        let mut app = app();
        let Aim::Place(crossing) = point_at(&mut app, 101.0, 75.0) else {
            panic!("{:?}", tools(&mut app).aim);
        };
        assert!(crossing.middle.distance(Vec2::new(100.0, 75.0)) < 2.0);
        assert!(crossing.ahead.x.abs() > 0.95);
        // It is shown before it is there.
        assert_eq!(bridges(&mut app), (vec![RoadLook::Planned], 0));
        for (x, problem) in [(150.0, NoBridge::NoWater), (30.0, NoBridge::TooWide)] {
            assert_eq!(point_at(&mut app, x, 75.0), Aim::Blocked(problem));
            assert_eq!(bridges(&mut app), (vec![], 0));
            click(&mut app, x, 75.0);
            assert_eq!(bridges(&mut app), (vec![], 0));
        }
        click(&mut app, 100.0, 75.0);
        assert_eq!(bridges(&mut app).1, 1);
        point_at(&mut app, 150.0, 75.0);
        assert_eq!(bridges(&mut app), (vec![RoadLook::Built], 1));
        // Nothing happens while the menu is closed.
        tools(&mut app).active = false;
        click(&mut app, 100.0, 30.0);
        assert_eq!(bridges(&mut app), (vec![RoadLook::Built], 1));

        map::open(app.world_mut(), map());
        app.update();
        assert_eq!(bridges(&mut app), (vec![], 0));
    }

    #[test]
    fn no_bridge_leads_to_a_closed_region() {
        let mut app = app();
        let closed = RegionId::new(RegionKind::Land, 2);
        tools(&mut app).closed.insert(closed);
        assert_eq!(point_at(&mut app, 100.0, 75.0), Aim::Closed(closed));
        click(&mut app, 100.0, 75.0);
        assert_eq!(bridges(&mut app), (vec![], 0));
    }

    #[test]
    fn clicks_can_remove_bridges() {
        let mut app = app();
        click(&mut app, 100.0, 40.0);
        click(&mut app, 100.0, 110.0);
        tools(&mut app).removes = true;
        assert_eq!(point_at(&mut app, 100.0, 75.0), Aim::Nothing);
        assert_eq!(bridges(&mut app), (vec![RoadLook::Built; 2], 2));
        assert!(matches!(point_at(&mut app, 104.0, 40.0), Aim::Bridge(_)));
        let looks = bridges(&mut app).0;
        assert_eq!(
            looks.iter().filter(|it| **it == RoadLook::Marked).count(),
            1
        );
        click(&mut app, 104.0, 40.0);
        assert_eq!(bridges(&mut app), (vec![RoadLook::Built], 1));
        click(&mut app, 100.0, 75.0);
        assert_eq!(bridges(&mut app).1, 1);
    }
}
