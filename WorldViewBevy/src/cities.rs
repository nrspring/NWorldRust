//! Cities on the map. The program says where they are and how many people live there, and this
//! draws their streets and buildings.
//!
//! What a city looks like only depends on its place, its seed and its population, and on the map.
//! So there is nothing else to save, and it looks the same every time. `city_plan.rs` says how
//! that works, `city_models.rs` where the buildings come from, and `city_ground.rs` draws what is
//! between them.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use bevy::{
    camera::{primitives::Aabb, visibility::NoAutoAabb},
    prelude::*,
};

use crate::{
    Step,
    camera::{Viewpoint, to_world},
    city_ground::{CityGroundPlugin, Streets, ground_mesh},
    city_models::{CityModels, SimpleShapes, load_city_models},
    city_plan::{Building, CityPlan},
    city_site::{Quad, Site},
    map::{Biome, Clearing, WorldMap},
    model_files::ModelFiles,
    models::{Model, ModelMaterial, Shape},
    picture::MapPictures,
    room::{Room, make_room},
    surface::MaterialFor,
};

pub use crate::{city_models::missing, city_plan::Kind};

/// Up to which distance from the camera houses are drawn as they are, in map pixels, and up to
/// which one churches and other large buildings are. Beyond that, there are only simple shapes.
const NEAR: f32 = 140.0;
const FAR: f32 = 460.0;

/// How much further away they have to get to change back, as a share of that.
const DELAY: f32 = 0.08;

/// How much time in each frame can be used for drawing cities anew. There is always at least one
/// that gets its turn.
const PATIENCE: Duration = Duration::from_millis(4);

/// How much space there is between a city and the trees around it, in map pixels.
const ROOM: f32 = 0.4;

pub struct CitiesPlugin;

impl Plugin for CitiesPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(CityGroundPlugin)
            .init_resource::<CityModels>()
            .init_resource::<CityView>()
            .add_systems(
                Update,
                (
                    find_room.before(make_room),
                    (
                        load_city_models
                            .run_if(resource_exists::<ModelFiles>)
                            .run_if(any_with_component::<City>),
                        draw_cities
                            .run_if(resource_exists::<Viewpoint>)
                            .run_if(resource_exists::<WorldMap>),
                    )
                        .chain()
                        .in_set(Step::Show),
                ),
            );
    }
}

/// How the user wants to see cities.
#[derive(Resource, Default)]
pub struct CityView {
    /// Whether they are only drawn on the ground, as on a plan. Nothing is hidden behind the houses
    /// then.
    pub is_flat: bool,
}

/// A city on the map. Only its population should change as long as it is there: it grows and
/// shrinks, but everything in it stays in its place.
#[derive(Component, Clone, Debug)]
#[require(Transform, Visibility, Room, Drawn)]
pub struct City {
    /// How many people live there.
    pub population: u32,
    plan: Arc<CityPlan>,
    biome: Biome,
}

impl City {
    /// Plans a city as close to a map position as possible. The seed makes it look different
    /// from others there. There is none if there is no room for a city.
    pub fn new(map: &WorldMap, place: Vec2, seed: u32, population: u32) -> Option<Self> {
        let plan = CityPlan::new(map, place, seed)?;
        let middle = plan.middle().as_uvec2().min(map.area().max - 1);
        Some(Self {
            population,
            biome: map.cover_at(map.index(middle.x, middle.y)).biome(),
            plan: Arc::new(plan),
        })
    }

    /// Where the middle of a new city would be. This is a lot faster than planning it, and it is
    /// very rare that there is no room for a city there after all.
    pub fn middle_near(map: &WorldMap, place: Vec2) -> Option<Vec2> {
        Site::around(map, place)?.middle_near(place)
    }

    /// The middle of the city, as a map position.
    pub fn middle(&self) -> Vec2 {
        self.plan.middle()
    }

    /// How far its buildings are from there at most, in map pixels.
    pub fn reach(&self) -> f32 {
        let corners = self.plan.yards(self.population);
        let corners = corners.iter().flat_map(|yard| yard.ground.corners());
        let distances = corners.map(|corner| corner.distance(self.middle()));
        distances.fold(0.0, f32::max)
    }

    /// How far a place is from the ground of the city, in map pixels. On it, that is 0 or below.
    pub fn distance(&self, place: Vec2) -> f32 {
        self.plan.distance(place, self.population)
    }

    /// The same for when it has grown as much as it can.
    pub fn distance_when_grown(&self, place: Vec2) -> f32 {
        self.plan.distance(place, u32::MAX)
    }

    /// How many buildings of a kind there are.
    pub fn count(&self, kind: Kind) -> usize {
        let buildings = self.plan.buildings(self.population);
        buildings.iter().filter(|it| it.kind == kind).count()
    }

    pub(crate) fn plan(&self) -> &Arc<CityPlan> {
        &self.plan
    }

    /// The places that no trees grow at.
    fn room(&self) -> Vec<Clearing> {
        let yards = self.plan.yards(self.population);
        let around = |ground: &Quad| {
            // Long ones take two circles.
            let spare = (ground.size.y - ground.size.x).max(0.0) / 2.0;
            let reach = ground.size.min_element().midpoint(ground.size.x) / 2.0 + ROOM;
            [-spare, spare].map(|back| Clearing {
                center: ground.at(Vec2::new(0.0, back)),
                reach,
            })
        };
        let mut room: Vec<Clearing> = yards
            .iter()
            .flat_map(|yard| {
                let circles = around(&yard.ground);
                let count = if circles[0] == circles[1] { 1 } else { 2 };
                circles.into_iter().take(count)
            })
            .collect();
        room.extend(
            self.plan
                .stretches(self.population)
                .iter()
                .map(|street| Clearing {
                    center: street.from.midpoint(street.to),
                    reach: street.from.distance(street.to) / 2.0 + street.half_width + ROOM / 2.0,
                }),
        );
        room
    }
}

/// How much of a city is drawn as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Detail {
    /// There is nothing but roofs on the ground.
    #[default]
    Flat,
    Shapes,
    Landmarks,
    Everything,
}

impl Detail {
    /// The detail for a city that is this far away and had some other one before.
    fn at(distance: f32, before: Self) -> Self {
        let reach = |limit: f32, detail: Self| match before >= detail {
            true => limit * (1.0 + DELAY),
            false => limit,
        };
        if distance < reach(NEAR, Self::Everything) {
            Self::Everything
        } else if distance < reach(FAR, Self::Landmarks) {
            Self::Landmarks
        } else {
            Self::Shapes
        }
    }

    fn shows(self, kind: Kind) -> bool {
        self == Self::Everything || self == Self::Landmarks && !kind.is_house()
    }
}

/// What there is of a city at the moment. All of that belongs to its children.
#[derive(Component, Default)]
struct Drawn {
    /// Whether the city has changed since then.
    is_outdated: bool,
    reach: f32,
    detail: Detail,
    /// Which version of the `CityModels` they were made with.
    version: u32,
    buildings: Vec<(Building, Vec<Entity>)>,
    shapes: Option<Entity>,
    ground: Option<Entity>,
}

fn find_room(mut cities: Query<(&City, &mut Room), Changed<City>>) {
    for (city, mut room) in &mut cities {
        room.set_if_neq(Room(city.room()));
    }
}

/// Keeps what is drawn of each city up to date.
fn draw_cities(
    mut cities: Query<(Entity, Ref<City>, &mut Drawn)>,
    (viewpoint, view): (Res<Viewpoint>, Res<CityView>),
    map: Res<WorldMap>,
    pictures: Option<Res<MapPictures>>,
    mut models: ResMut<CityModels>,
    streets: Res<MaterialFor<Streets>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ModelMaterial>>,
    mut commands: Commands,
) {
    let start = Instant::now();
    let eye = viewpoint.eye();
    let mut waiting = Vec::new();
    for (entity, city, mut drawn) in &mut cities {
        let drawn = drawn.bypass_change_detection();
        if city.is_changed() {
            drawn.is_outdated = true;
            drawn.reach = city.reach();
        }
        let middle = city.middle();
        let distance = (eye.distance(Vec3::new(middle.x, 0.0, middle.y)) - drawn.reach).max(0.0);
        let detail = match view.is_flat {
            true => Detail::Flat,
            false => Detail::at(distance, drawn.detail),
        };
        if drawn.is_outdated || drawn.detail != detail || drawn.version != models.version {
            waiting.push((distance, detail, entity));
        }
    }
    waiting.sort_by(|(a, ..), (b, ..)| a.total_cmp(b));

    let highest = pictures.map_or(0.0, |pictures| pictures.highest);
    for (number, (_, detail, entity)) in waiting.into_iter().enumerate() {
        if number > 0 && start.elapsed() > PATIENCE {
            break;
        }
        let Ok((_, city, mut drawn)) = cities.get_mut(entity) else {
            continue;
        };
        let drawn = &mut *drawn;
        let middle = city.middle();
        let origin = to_world(Vec3::new(middle.x, 0.0, middle.y), map.size());

        let buildings = city.plan.buildings(city.population);
        let is_flat = detail == Detail::Flat;
        let has_other_roofs = is_flat && drawn.version != models.version;
        if drawn.is_outdated || is_flat != (drawn.detail == Detail::Flat) || has_other_roofs {
            let roofs = buildings.iter().filter(|_| is_flat);
            let roofs = roofs.filter_map(|building| models.roof(building, city.biome));
            let roofs: Vec<_> = roofs.collect();
            // The graphics card lifts it up to where the land is.
            let reach = drawn.reach + 1.0;
            let bounds = Aabb::from_min_max(
                Vec3::new(-reach, 0.0, -reach),
                Vec3::new(reach, highest + 1.0, reach),
            );
            let ground = commands.spawn((
                ChildOf(entity),
                Mesh3d(meshes.add(ground_mesh(&city.plan, city.population, &roofs))),
                MeshMaterial3d(streets.0.clone()),
                Transform::from_translation(origin),
                bounds,
                NoAutoAabb,
            ));
            if let Some(before) = drawn.ground.replace(ground.id()) {
                commands.entity(before).despawn();
            }
        }

        let mut before = std::mem::take(&mut drawn.buildings);
        if drawn.version != models.version {
            for part in before.drain(..).flat_map(|(_, parts)| parts) {
                commands.entity(part).despawn();
            }
        }
        let mut shapes = SimpleShapes::default();
        for building in buildings.into_iter().filter(|_| !is_flat) {
            if !detail.shows(building.kind) {
                if let Some(shape) = models.shape(&building) {
                    let place = place_of(&building, &shape, &map);
                    let place = Transform::from_translation(-origin) * place;
                    models.simplify(&building, city.biome, place.compute_affine(), &mut shapes);
                }
                continue;
            }
            if let Some(index) = before.iter().position(|(it, _)| *it == building) {
                drawn.buildings.push(before.swap_remove(index));
                continue;
            }
            let Some(shape) = models.shape(&building) else {
                continue;
            };
            let place = place_of(&building, &shape, &map);
            let dressed = models.dress(
                &building,
                city.biome,
                &viewpoint,
                &mut meshes,
                &mut materials,
            );
            let Some((bounds, dressed)) = dressed else {
                continue;
            };
            let parts = dressed.into_iter().map(|(mesh, material)| {
                let part = commands.spawn((
                    ChildOf(entity),
                    Mesh3d(mesh),
                    MeshMaterial3d(material),
                    place,
                    bounds,
                    NoAutoAabb,
                ));
                part.id()
            });
            drawn.buildings.push((building, parts.collect()));
        }
        for part in before.into_iter().flat_map(|(_, parts)| parts) {
            commands.entity(part).despawn();
        }

        if let Some(shapes) = drawn.shapes.take() {
            commands.entity(shapes).despawn();
        }
        if !shapes.is_empty() {
            let shapes = commands.spawn((
                ChildOf(entity),
                Mesh3d(meshes.add(shapes.into_mesh())),
                MeshMaterial3d(models.plain(&viewpoint, &mut materials)),
                Transform::from_translation(origin),
            ));
            drawn.shapes = Some(shapes.id());
        }
        drawn.is_outdated = false;
        drawn.detail = detail;
        drawn.version = models.version;
    }
}

/// Where a building is in the world.
fn place_of(building: &Building, shape: &Shape, map: &WorldMap) -> Transform {
    let model = Model {
        name: String::new(),
        place: building.place,
        heading: building.heading,
        size: 1.0,
        lift: 0.0,
    };
    Transform {
        translation: to_world(model.origin(Some(shape), map), map.size()),
        rotation: model.rotation(),
        scale: Vec3::ONE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{Cover, MapChanged, Relief};

    /// Flat land that is one large forest.
    fn forest() -> WorldMap {
        let mut map = WorldMap::new(100, 80);
        let pixels = 100 * 80;
        let relief = Relief {
            cover: Cover {
                woods: vec![true; pixels],
                ..Cover::mild(pixels)
            },
            ..Relief::flat(pixels)
        };
        map.set_land(vec![true; pixels], relief);
        map
    }

    #[test]
    fn details_depend_on_the_distance() {
        let (none, some, all) = (Detail::Shapes, Detail::Landmarks, Detail::Everything);
        assert_eq!(Detail::at(NEAR - 1.0, Detail::Flat), all);
        assert_eq!(Detail::at(NEAR + 1.0, Detail::Flat), some);
        assert_eq!(Detail::at(0.0, none), all);
        assert_eq!(Detail::at(NEAR + 1.0, none), some);
        assert_eq!(Detail::at(FAR + 1.0, none), none);
        // They don't come and go when the camera only moves a little.
        assert_eq!(Detail::at(NEAR + 1.0, all), all);
        assert_eq!(Detail::at(FAR + 1.0, some), some);
        assert_eq!(Detail::at(1.1 * NEAR, all), some);
        assert_eq!(Detail::at(1.1 * FAR, all), none);
        assert!(some.shows(Kind::Church) && !some.shows(Kind::Block));
        assert!(all.shows(Kind::Cottage) && !none.shows(Kind::Cathedral));
    }

    #[test]
    fn cities_clear_the_woods_as_they_grow() {
        let mut world = World::new();
        let map = forest();
        let city = City::new(&map, Vec2::new(50.0, 40.0), 0, 300).unwrap();
        world.insert_resource(map);
        world.init_resource::<Messages<MapChanged>>();
        let systems = [
            world.register_system(find_room),
            world.register_system(make_room),
        ];
        let trees_in_the_way = |world: &mut World, city: Entity| {
            for system in systems {
                world.run_system(system).unwrap();
            }
            let map = world.resource::<WorldMap>();
            let city = world.get::<City>(city).unwrap();
            let has_tree = |place: Vec2| {
                let pixel = place.as_uvec2();
                map.cover_at(map.index(pixel.x, pixel.y)).is_wooded
            };
            let buildings = city.plan.buildings(city.population);
            let in_the_way = buildings.iter().filter(|it| has_tree(it.place)).count();
            let cleared = (0..100 * 80).filter(|index| !map.cover_at(*index).is_wooded);
            (in_the_way, cleared.count())
        };
        let reach = city.reach();
        let city = world.spawn(city).id();
        let (in_the_way, small) = trees_in_the_way(&mut world, city);
        assert_eq!(in_the_way, 0);
        // The forest begins right behind the houses.
        assert!((10..200).contains(&small), "{small}");

        world.get_mut::<City>(city).unwrap().population = 50_000;
        assert!(world.get::<City>(city).unwrap().reach() > 1.5 * reach);
        let (in_the_way, large) = trees_in_the_way(&mut world, city);
        assert_eq!(in_the_way, 0);
        assert!(large > 3 * small, "{large}");
        world.despawn(city);
        for system in systems {
            world.run_system(system).unwrap();
        }
        assert!((0..100 * 80).all(|it| world.resource::<WorldMap>().cover_at(it).is_wooded));
    }

    #[test]
    fn says_what_there_is() {
        let map = forest();
        let mut city = City::new(&map, Vec2::new(50.0, 40.0), 0, 100).unwrap();
        assert_eq!(city.count(Kind::Church), 0);
        assert!(city.count(Kind::Cottage) > 3);
        assert!(city.middle().distance(Vec2::new(50.0, 40.0)) < 6.0);
        let expected = City::middle_near(&map, Vec2::new(50.0, 40.0));
        assert_eq!(expected, Some(city.middle()));
        let edge = city.middle() + (city.reach() + 1.0) * Vec2::X;
        assert!(city.distance(city.middle()) < 0.0 && city.distance(edge) > 0.0);
        assert!(city.distance(edge) > city.distance_when_grown(edge));
        city.population = 100_000;
        assert_eq!(city.count(Kind::Cathedral), 1);
        assert!(city.distance(edge) < 0.0);
        assert!(City::new(&map, Vec2::new(-5.0, 0.0), 0, 100).is_none());
    }
}
