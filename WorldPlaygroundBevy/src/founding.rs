//! Founding cities with clicks and changing them. There is at most one in each region, because
//! that is as far as it can grow. They aren't saved, and they are gone when another map is opened.

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use bevy::prelude::*;
use world_view_bevy::{
    Step,
    camera::Viewpoint,
    cities::City,
    controls::{Clicks, Pointer},
    map::{MapOpened, WorldMap},
    mark::{Mark, Marked, Shape},
    noise::Rng,
    region::{RegionId, RegionKind},
    sight::meet,
};

use crate::placing;

/// The smallest and the largest number of people in a city, as powers of 10.
pub const POWERS: (f32, f32) = (2.0, 5.0);

/// How much larger than a city the ring around it is, and how large the ring is where there
/// could be a new one. Both are in map pixels.
const RING: f32 = 0.6;
const NEW: f32 = 1.5;

/// Without regions, cities stay this far away from each other, in map pixels.
const APART: f32 = 30.0;

/// How much time in each frame can be used for founding cities in many regions.
const PATIENCE: Duration = Duration::from_millis(8);

pub struct FoundingPlugin;

impl Plugin for FoundingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Founding>()
            .add_systems(
                Update,
                (found_waiting, use_clicks, settle, show_aim)
                    .chain()
                    .after(placing::show_aim)
                    .before(Step::Draw)
                    .run_if(resource_exists::<Viewpoint>)
                    .run_if(resource_exists::<WorldMap>),
            )
            .add_observer(
                |_: On<MapOpened>, mut founding: ResMut<Founding>, mut commands: Commands| {
                    commands.run_system_cached(remove_all);
                    founding.has_no_room = false;
                },
            );
    }
}

/// What clicks on the map do, and the city that the menu is about.
#[derive(Resource)]
pub struct Founding {
    /// Whether they do anything at all.
    pub active: bool,
    /// How many people live in the chosen city, and in the next new one.
    pub population: u32,
    pub chosen: Option<Entity>,
    /// Whether there was no room for the last one.
    pub has_no_room: bool,
    /// Where there will be more of them, with their populations.
    waiting: Vec<(Vec2, u32)>,
}

impl Default for Founding {
    fn default() -> Self {
        Self {
            active: false,
            population: 1000,
            chosen: None,
            has_no_room: false,
            waiting: Vec::new(),
        }
    }
}

impl Founding {
    /// Founds cities in all regions that don't have one yet. That takes a while.
    pub fn fill(&mut self, map: &WorldMap) {
        self.waiting = places(map);
    }
}

/// Where a city was founded, and which one of all that could be there it is.
#[derive(Component, Clone, Copy)]
pub struct Founded {
    place: Vec2,
    seed: u32,
    region: Option<RegionId>,
}

pub fn remove_all(
    cities: Query<Entity, With<Founded>>,
    mut founding: ResMut<Founding>,
    mut commands: Commands,
) {
    for city in &cities {
        commands.entity(city).despawn();
    }
    founding.chosen = None;
    founding.waiting.clear();
}

/// Replaces the chosen city with a different one in the same place.
pub fn vary(
    map: Res<WorldMap>,
    mut founding: ResMut<Founding>,
    mut cities: Query<(&mut City, &mut Founded)>,
) {
    let Some((mut city, mut founded)) = founding.chosen.and_then(|it| cities.get_mut(it).ok())
    else {
        return;
    };
    let seed = founded.seed.wrapping_add(1);
    if let Some(other) = City::new(&map, founded.place, seed, city.population) {
        *city = other;
        founded.seed = seed;
        founding.has_no_room = false;
    }
}

/// The region of a map position, if there are regions, unless there can't be a city.
fn region_for_city(map: &WorldMap, place: Vec2) -> Option<Option<RegionId>> {
    if !Rect::from_corners(Vec2::ZERO, map.size()).contains(place) {
        return None;
    }
    let pixel = place.as_uvec2().min(map.area().max - 1);
    let index = map.index(pixel.x, pixel.y);
    let region = map.region_at(index);
    let has_land = region.map_or(map.is_land(index), |it| it.kind() == RegionKind::Land);
    has_land.then_some(region)
}

/// The city that is there already, so that there can't be another one.
fn city_at<'a>(
    cities: impl IntoIterator<Item = (Entity, &'a City, &'a Founded)>,
    place: Vec2,
    region: Option<RegionId>,
) -> Option<(Entity, &'a City)> {
    let is_there = |city: &City, founded: &Founded| match region {
        Some(_) => founded.region == region,
        None => city.middle().distance(place) < APART,
    };
    let mut cities = cities.into_iter();
    cities.find_map(|(entity, city, founded)| is_there(city, founded).then_some((entity, city)))
}

/// Chooses the city in a region, or founds one there.
fn use_clicks(
    mut founding: ResMut<Founding>,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    cities: Query<(Entity, &City, &Founded)>,
    mut clicks: Clicks,
    mut commands: Commands,
) {
    let Some(cursor) = clicks.next(founding.active) else {
        return;
    };
    let place = meet(&map, viewpoint.sight(cursor)).map(|place| place.xz());
    let Some((place, region)) = place.and_then(|it| Some((it, region_for_city(&map, it)?))) else {
        return;
    };
    founding.has_no_room = false;
    if let Some((entity, city)) = city_at(cities, place, region) {
        founding.chosen = Some(entity);
        founding.population = city.population;
    } else if let Some(city) = City::new(&map, place, 0, founding.population) {
        let founded = Founded {
            place,
            seed: 0,
            region,
        };
        founding.chosen = Some(commands.spawn((city, founded)).id());
    } else {
        founding.has_no_room = true;
    }
}

/// Lets as many people live in the chosen city as the menu says.
fn settle(founding: Res<Founding>, mut cities: Query<&mut City>) {
    if let Some(mut city) = founding.chosen.and_then(|it| cities.get_mut(it).ok())
        && city.population != founding.population
    {
        city.population = founding.population;
    }
}

/// The middle of each region that a city can be in, or of large squares if there are no regions,
/// and how many people could live there. Most cities are small.
fn places(map: &WorldMap) -> Vec<(Vec2, u32)> {
    let width = map.width() as usize;
    let pixel = |index: usize| Vec2::new((index % width) as f32, (index / width) as f32) + 0.5;
    let mut areas: HashMap<_, Vec<Vec2>> = HashMap::new();
    for index in 0..map.elevations().len() {
        let place = pixel(index);
        match region_for_city(map, place) {
            Some(Some(region)) => areas
                .entry(u32::from(region.raw()))
                .or_default()
                .push(place),
            Some(None) => {
                let square = (place / APART).as_uvec2();
                let number = square.y << 16 | square.x;
                areas.entry(number).or_default().push(place);
            }
            None => {}
        }
    }
    let mut areas: Vec<_> = areas.into_iter().collect();
    areas.sort_by_key(|(number, _)| *number);
    let places = areas.into_iter().filter_map(|(number, pixels)| {
        let middle = pixels.iter().sum::<Vec2>() / pixels.len() as f32;
        let from_middle = |place: &Vec2| place.distance_squared(middle);
        let nearest = |a: &Vec2, b: &Vec2| from_middle(a).total_cmp(&from_middle(b));
        let place = pixels.iter().copied().min_by(nearest)?;
        let share = Rng::new(number.into()).range(0.0, 1.0).powf(1.8);
        Some((place, population_at(POWERS.0.lerp(POWERS.1, share))))
    });
    places.collect()
}

/// A power of 10 as a number of people that is easy to read.
pub fn population_at(power: f32) -> u32 {
    let step = 10.0_f32.powf(power.floor() - 1.0);
    ((10.0_f32.powf(power) / step).round() * step) as u32
}

/// Founds some of the cities that should be everywhere.
fn found_waiting(
    mut founding: ResMut<Founding>,
    map: Res<WorldMap>,
    cities: Query<(Entity, &City, &Founded)>,
    mut commands: Commands,
) {
    if founding.waiting.is_empty() {
        return;
    }
    let start = Instant::now();
    let taken: HashSet<_> = cities
        .iter()
        .filter_map(|(.., founded)| founded.region)
        .collect();
    while start.elapsed() < PATIENCE
        && let Some((place, population)) = founding.waiting.pop()
    {
        let region = region_for_city(&map, place).flatten();
        let is_free = match region {
            Some(region) => !taken.contains(&region),
            None => city_at(cities, place, None).is_none(),
        };
        if is_free && let Some(city) = City::new(&map, place, 0, population) {
            let seed = 0;
            commands.spawn((
                city,
                Founded {
                    place,
                    seed,
                    region,
                },
            ));
        }
    }
}

/// Shows what a click would do with a ring around a city or where there would be one. As long as
/// the cursor is somewhere else, the ring is around the chosen city.
fn show_aim(
    founding: Res<Founding>,
    pointer: Pointer,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    cities: Query<(Entity, &City, &Founded)>,
    mut mark: ResMut<Mark>,
) {
    if !founding.active {
        return;
    }
    let around = |city: &City| (city.middle(), city.reach() + RING);
    let cursor = pointer.position().filter(|_| pointer.is_on_map());
    let ring = if let Some(cursor) = cursor {
        let place = meet(&map, viewpoint.sight(cursor)).map(|place| place.xz());
        place.and_then(|place| {
            let region = region_for_city(&map, place)?;
            let there = city_at(cities, place, region);
            Some(there.map_or((place, NEW), |(_, city)| around(city)))
        })
    } else {
        let chosen = founding.chosen.and_then(|it| cities.get(it).ok());
        chosen.map(|(_, city, _)| around(city))
    };
    mark.set_if_neq(Mark(ring.map(|(center, reach)| Marked {
        center,
        reach,
        shape: Shape::Round,
        color: None,
    })));
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bevy::{
        ecs::system::RunSystemOnce, input_focus::InputFocus, ui::RelativeCursorPosition,
        window::PrimaryWindow,
    };
    use world_view_bevy::{
        controls::LeftButton,
        map::{self, MapPlugin, Relief},
        minimap::Minimap,
        region::RegionMap,
        widgets::CoversMap,
    };

    use super::*;

    const SIZE: UVec2 = UVec2::new(200, 150);

    /// Three regions side by side: two with land, and the sea.
    fn map() -> WorldMap {
        let mut map = WorldMap::new(SIZE.x, SIZE.y);
        let pixels = SIZE.element_product() as usize;
        let column = |index: usize| index % SIZE.x as usize / 70;
        let land = (0..pixels).map(|index| column(index) < 2).collect();
        map.set_land(land, Relief::flat(pixels));
        let regions = (0..pixels).map(|index| {
            let kind = match column(index) {
                2 => RegionKind::DeepWater,
                _ => RegionKind::Land,
            };
            RegionId::new(kind, 1 + column(index))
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
            .init_resource::<Mark>()
            .insert_resource(Viewpoint::new(SIZE.as_vec2(), SIZE.as_vec2()))
            .add_plugins((MapPlugin, FoundingPlugin));
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app.world_mut()
            .spawn((Minimap, RelativeCursorPosition::default(), Node::default()));
        app.world_mut().spawn((CoversMap, Node::default()));
        map::open(app.world_mut(), map());
        founding(&mut app).active = true;
        app.update();
        app
    }

    fn founding(app: &mut App) -> Mut<'_, Founding> {
        app.world_mut().resource_mut()
    }

    fn click(app: &mut App, place: Vec2) {
        let viewpoint = app.world().resource::<Viewpoint>();
        let cursor = viewpoint.cursor_at(Vec3::new(place.x, 0.0, place.y));
        let world = app.world_mut();
        let mut window = world.query::<&mut Window>().single_mut(world).unwrap();
        window.set_cursor_position(Some(cursor));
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

    /// The middle and the population of each city, from west to east.
    fn cities(app: &mut App) -> Vec<(Vec2, u32)> {
        let world = app.world_mut();
        let mut cities: Vec<_> = world
            .query::<&City>()
            .iter(world)
            .map(|city| (city.middle(), city.population))
            .collect();
        cities.sort_by(|(a, _), (b, _)| a.x.total_cmp(&b.x));
        cities
    }

    #[test]
    fn there_is_one_city_in_each_region() {
        let mut app = app();
        founding(&mut app).population = 300;
        click(&mut app, Vec2::new(30.0, 60.0));
        assert_eq!(cities(&mut app).len(), 1);
        assert!(cities(&mut app)[0].0.distance(Vec2::new(30.0, 60.0)) < 0.5);
        let first = founding(&mut app).chosen;
        assert!(first.is_some());

        // The slider is for the chosen city.
        founding(&mut app).population = 5000;
        app.update();
        assert_eq!(cities(&mut app)[0].1, 5000);
        founding(&mut app).population = 700;
        founding(&mut app).chosen = None;
        click(&mut app, Vec2::new(100.0, 60.0));
        assert_eq!(cities(&mut app).len(), 2);
        assert_eq!(cities(&mut app)[1].1, 700);

        // Another click in the same region only chooses the city.
        click(&mut app, Vec2::new(10.0, 100.0));
        assert_eq!(cities(&mut app).len(), 2);
        assert_eq!(founding(&mut app).chosen, first);
        assert_eq!(founding(&mut app).population, 5000);
        // The sea isn't for cities.
        click(&mut app, Vec2::new(170.0, 60.0));
        assert_eq!(cities(&mut app).len(), 2);
        // Nothing happens while the menu is closed.
        founding(&mut app).active = false;
        click(&mut app, Vec2::new(100.0, 20.0));
        assert_eq!(founding(&mut app).chosen, first);

        map::open(app.world_mut(), map());
        app.update();
        assert!(cities(&mut app).is_empty());
        assert_eq!(founding(&mut app).chosen, None);
    }

    #[test]
    fn the_same_place_can_have_other_cities() {
        let mut app = app();
        click(&mut app, Vec2::new(30.0, 60.0));
        let city = founding(&mut app).chosen.unwrap();
        let look = |app: &App| {
            let city = app.world().get::<City>(city).unwrap();
            (city.population, city.reach())
        };
        let before = look(&app);
        app.world_mut().run_system_once(vary).unwrap();
        let after = look(&app);
        assert_eq!(before.0, after.0);
        assert_ne!(before.1, after.1);
        assert_eq!(cities(&mut app).len(), 1);
    }

    #[test]
    fn fills_the_regions_without_a_city() {
        let mut app = app();
        click(&mut app, Vec2::new(20.0, 30.0));
        let first = cities(&mut app)[0];
        let map = map();
        founding(&mut app).fill(&map);
        for _ in 0..20 {
            app.update();
        }
        let all = cities(&mut app);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0], first);
        assert!(all[1].0.distance(Vec2::new(105.0, 75.0)) < 2.0);
        assert!((100..=100_000).contains(&all[1].1));
        app.world_mut().run_system_once(remove_all).unwrap();
        assert!(cities(&mut app).is_empty());
    }

    #[test]
    fn populations_are_round_numbers() {
        assert_eq!(population_at(2.0), 100);
        assert_eq!(population_at(3.0), 1000);
        assert_eq!(population_at(3.35), 2200);
        assert_eq!(population_at(5.0), 100_000);
    }
}
