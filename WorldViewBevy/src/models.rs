//! Models that stand on the map, such as buildings. `model_files.rs` finds their files.
//!
//! A program spawns a `Model`, and this does the rest: it loads the file, puts the model on the
//! ground and lights it like the land around it. In a file, one unit is as long as a map pixel is
//! wide, and the origin is on the ground in the middle of the model. In Blender, its front faces
//! -Y, and what is below the ground there fills the gaps on slopes.

use std::{collections::HashMap, f32::consts::PI};

use bevy::{
    asset::embedded_asset,
    gltf::{Gltf, GltfMaterialName},
    math::Affine3A,
    pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
    world_serialization::WorldInstanceReady,
};

use crate::{
    Step,
    camera::{Viewpoint, to_world},
    figures::Figure,
    map::{Clearing, Terrain, WorldMap},
    model_files::ModelFiles,
    picture::{SHADE, SUN},
    room::{Room, make_room},
    sight::{Sight, height_at, meet},
    sky::{Air, linear_color, shader_path},
    topography::Topography,
};

/// Up to which share of its height a model counts as standing on the ground, and up to how many
/// map pixels at most. What is further up may reach out over it.
const BASE: f32 = 0.1;
const HIGHEST_BASE: f32 = 0.2;

/// How much space there is between a model and the trees around it, in map pixels.
const ROOM: f32 = 0.6;

/// How bright the ground is where models mirror it, compared to land in the sun. Most of what
/// they mirror is close to them, where they keep some of the light away.
const GROUND: f32 = 0.55;

pub struct ModelsPlugin;

impl Plugin for ModelsPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "models.wesl");
        app.add_plugins(MaterialPlugin::<ModelMaterial>::default())
            .init_resource::<Materials>()
            .add_observer(finish_model)
            .add_systems(
                Update,
                (
                    load_models.run_if(resource_exists::<ModelFiles>),
                    find_room.before(make_room),
                    place_models
                        .in_set(Step::Show)
                        .run_if(resource_exists::<WorldMap>),
                    (follow_files, show_light)
                        .chain()
                        .in_set(Step::Show)
                        .run_if(resource_exists::<Viewpoint>),
                ),
            );
    }
}

/// A model on the map. It shows up as soon as its file is loaded.
#[derive(Component, Clone, Debug, PartialEq)]
#[require(Transform, Visibility)]
pub struct Model {
    /// One of the `ModelFiles`. This has to stay the same.
    pub name: String,
    /// Where it stands, as a map position.
    pub place: Vec2,
    /// Where its front faces, as an angle clockwise from north.
    pub heading: f32,
    /// 1 is as large as it was made.
    pub size: f32,
    /// How far it is above the ground, in map pixels. That is 0 unless it stands on something, such
    /// as a bridge.
    pub lift: f32,
}

/// Marks a model that no trees grow around, because it stays where it is. They come back while it
/// is hidden.
#[derive(Component, Default)]
#[require(Room)]
pub struct MakesRoom;

/// The color of whoever a model belongs to. The parts that get it have a material in the file with
/// the name `TeamColor`. This has to stay the same.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct TeamColor(pub Color);

/// The name of that material.
const TEAM_COLOR: &str = "TeamColor";

/// How much space a model takes that has its usual size and faces south. It is there as soon as
/// the file is loaded.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub min: Vec3,
    pub max: Vec3,
    /// The part that stands on the ground, from north-west to south-east.
    pub(crate) base: Rect,
}

impl Shape {
    /// The shape of something that has its corners at these places.
    pub fn around(corners: &[Vec3]) -> Option<Self> {
        let min = corners.iter().copied().reduce(Vec3::min)?;
        let max = corners.iter().copied().reduce(Vec3::max)?;
        let top = (BASE * max.y).min(HIGHEST_BASE);
        let at_ground = corners.iter().filter(|corner| corner.y <= top);
        let base = at_ground.fold(Rect::EMPTY, |base, corner| base.union_point(corner.xz()));
        Some(Self {
            min,
            max,
            // What floats in the air has nothing there.
            base: if base.is_empty() {
                Rect::from_corners(min.xz(), max.xz())
            } else {
                base
            },
        })
    }
}

impl Model {
    /// It is made facing south.
    pub(crate) fn rotation(&self) -> Quat {
        Quat::from_rotation_y(PI - self.heading)
    }

    /// The map position of something that is somewhere else than its origin.
    fn position_of(&self, offset: Vec2) -> Vec2 {
        let offset = self.rotation() * Vec3::new(offset.x, 0.0, offset.y);
        self.place + self.size * offset.xz()
    }

    /// The place of its origin. `sight.rs` explains places.
    pub(crate) fn origin(&self, shape: Option<&Shape>, map: &WorldMap) -> Vec3 {
        let middle = height_at(map, self.place);
        let height = shape.map_or(middle, |shape| {
            let base = shape.base;
            let shares = (0..9).map(|number| UVec2::new(number % 3, number / 3).as_vec2() / 2.0);
            let lowest = shares
                .map(|share| height_at(map, self.position_of(base.min + share * base.size())))
                .fold(middle, f32::min);
            // On a slope, it must not hang in the air on one side.
            middle.min(lowest - self.size * shape.min.y.min(0.0))
        });
        Vec3::new(self.place.x, height + self.lift, self.place.y)
    }

    /// The circle around the part that stands on the ground: a map position and the distance
    /// from there, in map pixels.
    pub fn circle(&self, shape: &Shape) -> (Vec2, f32) {
        let middle = self.position_of(shape.base.center());
        (middle, self.size * shape.base.half_size().length())
    }

    /// How far a line of sight goes until it gets to the box around the model, compared to how
    /// long its direction is. The box is larger by `margin`.
    fn distance(&self, shape: &Shape, sight: Sight, map: &WorldMap, margin: f32) -> Option<f32> {
        let back = self.rotation().inverse();
        let from = back * (sight.from - self.origin(Some(shape), map)) / self.size;
        let direction = back * sight.direction / self.size;
        let margin = margin / self.size;
        let ways = [shape.min - margin, shape.max + margin].map(|corner| {
            // A direction of 0 leads to an infinite distance, which is fine.
            (corner - from) / direction
        });
        let start = ways[0].min(ways[1]).max_element().max(0.0);
        let end = ways[0].max(ways[1]).min_element();
        (start <= end).then_some(start)
    }
}

/// The first model that a line of sight gets to, unless there is a mountain in front of it. The
/// sight may miss it by `margin`, in map pixels.
pub fn first_in_sight<'a, T>(
    models: impl IntoIterator<Item = (T, &'a Model, &'a Shape)>,
    sight: Sight,
    map: &WorldMap,
    margin: f32,
) -> Option<T> {
    let behind = meet(map, sight).map_or(f32::INFINITY, |place| {
        // What is on the ground there is still in front of it.
        (place.distance(sight.from) + margin) / sight.direction.length()
    });
    models
        .into_iter()
        .filter_map(|(tag, model, shape)| Some((tag, model.distance(shape, sight, map, margin)?)))
        .filter(|(_, distance)| *distance <= behind)
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(tag, _)| tag)
}

/// How a model looks in the open. The program that made it decides about the rest.
pub(crate) type ModelMaterial = ExtendedMaterial<StandardMaterial, Outside>;

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub(crate) struct Outside {
    #[uniform(100)]
    outdoors: Outdoors,
}

/// The same as in `models.wesl`.
#[derive(Clone, Copy, PartialEq, ShaderType)]
struct Outdoors {
    air: Air,
    sun: Vec3,
    shade: f32,
    ground: Vec3,
    /// How much snow lies on it, from 0 to 1.
    snow: f32,
}

impl Outdoors {
    fn new(air: Air, snow: f32) -> Self {
        Self {
            snow,
            air,
            sun: SUN,
            shade: SHADE,
            ground: GROUND * linear_color(Terrain::Lowland),
        }
    }
}

impl Outside {
    /// `show_light` keeps it up to date from then on.
    pub(crate) fn new(viewpoint: &Viewpoint, snow: f32) -> Self {
        Self {
            outdoors: Outdoors::new(Topography::default().air(viewpoint), snow),
        }
    }
}

impl MaterialExtension for Outside {
    fn fragment_shader() -> ShaderRef {
        shader_path("models.wesl")
    }

    fn enable_prepass() -> bool {
        false
    }
}

/// The materials that are used instead of those from the files. Some are there in several colors.
#[derive(Resource, Default)]
struct Materials(HashMap<(AssetId<StandardMaterial>, Option<Paint>), Handle<ModelMaterial>>);

/// The color that a material has instead of its own one.
type Paint = [u8; 4];

fn painted(original: &StandardMaterial, paint: Option<Paint>) -> StandardMaterial {
    let mut material = original.clone();
    if let Some([red, green, blue, alpha]) = paint {
        material.base_color = Color::srgba_u8(red, green, blue, alpha);
    }
    material
}

fn load_models(
    models: Query<(Entity, &Model), Without<WorldAssetRoot>>,
    mut files: ResMut<ModelFiles>,
    assets: Res<AssetServer>,
    contents: Res<Assets<Gltf>>,
    mut commands: Commands,
) {
    for (entity, model) in &models {
        let file = files.bypass_change_detection().load(&model.name, &assets);
        let Some(content) = contents.get(file) else {
            continue;
        };
        let scene = content.default_scene.as_ref().or(content.scenes.first());
        if let Some(scene) = scene {
            commands
                .entity(entity)
                .insert(WorldAssetRoot(scene.clone()));
        }
    }
}

/// Gives a model its materials when all its parts have been spawned, and finds out how large it
/// is. That also happens again when its file has changed.
fn finish_model(
    ready: On<WorldInstanceReady>,
    models: Query<Option<&TeamColor>, With<Model>>,
    viewpoint: Option<Res<Viewpoint>>,
    parts: Query<(
        &Transform,
        Option<&Children>,
        Option<&Mesh3d>,
        Option<&MeshMaterial3d<StandardMaterial>>,
        Option<&GltfMaterialName>,
    )>,
    meshes: Res<Assets<Mesh>>,
    originals: Res<Assets<StandardMaterial>>,
    mut replacements: ResMut<Assets<ModelMaterial>>,
    mut materials: ResMut<Materials>,
    mut commands: Commands,
) {
    let (Some(viewpoint), Ok(team)) = (viewpoint, models.get(ready.entity)) else {
        return;
    };
    let team = team.map(|it| Srgba::from(it.0).to_u8_array());
    let children_of = |part: Entity| parts.get(part).ok().and_then(|(_, children, ..)| children);
    let mut corners = Vec::new();
    let mut left: Vec<(Entity, Affine3A)> = children_of(ready.entity)
        .into_iter()
        .flatten()
        .map(|part| (*part, Affine3A::IDENTITY))
        .collect();
    while let Some((part, place)) = left.pop() {
        let Ok((transform, children, mesh, material, name)) = parts.get(part) else {
            continue;
        };
        let place = place * transform.compute_affine();
        left.extend(children.into_iter().flatten().map(|part| (*part, place)));
        let positions = mesh
            .and_then(|mesh| meshes.get(mesh))
            .and_then(|mesh| mesh.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3());
        for position in positions.into_iter().flatten() {
            corners.push(place.transform_point3(Vec3::from(*position)));
        }
        if let Some(MeshMaterial3d(material)) = material
            && let Some(original) = originals.get(material)
        {
            let paint = team.filter(|_| name.is_some_and(|it| it.0 == TEAM_COLOR));
            let replacement = materials.0.entry((material.id(), paint));
            let replacement = replacement.or_insert_with(|| {
                replacements.add(ModelMaterial {
                    base: painted(original, paint),
                    extension: Outside::new(&viewpoint, 0.0),
                })
            });
            commands
                .entity(part)
                .remove::<MeshMaterial3d<StandardMaterial>>()
                .insert(MeshMaterial3d(replacement.clone()));
        }
    }
    if let Some(shape) = Shape::around(&corners) {
        commands.entity(ready.entity).insert(shape);
    }
}

/// Changes the materials when their files have changed.
fn follow_files(
    mut events: MessageReader<AssetEvent<StandardMaterial>>,
    originals: Res<Assets<StandardMaterial>>,
    materials: Res<Materials>,
    mut replacements: ResMut<Assets<ModelMaterial>>,
) {
    for event in events.read() {
        let AssetEvent::Modified { id } = event else {
            continue;
        };
        let Some(original) = originals.get(*id) else {
            continue;
        };
        for ((_, paint), replacement) in materials.0.iter().filter(|(it, _)| it.0 == *id) {
            if let Some(mut replacement) = replacements.get_mut(replacement) {
                replacement.base = painted(original, *paint);
            }
        }
    }
}

/// Everything that is lit like models disappears in the same haze as the land.
fn show_light(
    viewpoint: Res<Viewpoint>,
    topography: Res<Topography>,
    mut materials: ResMut<Assets<ModelMaterial>>,
) {
    let outdoors = Outdoors::new(topography.air(&viewpoint), 0.0);
    let outdated: Vec<_> = materials
        .iter()
        .map(|(id, material)| {
            let before = material.extension.outdoors;
            let snow = before.snow;
            (id, before, Outdoors { snow, ..outdoors })
        })
        .filter(|(_, before, after)| before != after)
        .collect();
    for (id, _, outdoors) in outdated {
        if let Some(mut material) = materials.get_mut(id) {
            material.extension.outdoors = outdoors;
        }
    }
}

fn place_models(
    map: Res<WorldMap>,
    mut models: Query<(&Model, Option<&Shape>, &mut Transform), Without<Figure>>,
) {
    for (model, shape, mut transform) in &mut models {
        transform.set_if_neq(Transform {
            translation: to_world(model.origin(shape, &map), map.size()),
            rotation: model.rotation(),
            scale: Vec3::splat(model.size),
        });
    }
}

/// Keeps the ground around models free of trees.
fn find_room(
    mut models: Query<
        (&Model, &Shape, &Visibility, &mut Room),
        (
            With<MakesRoom>,
            Or<(
                Changed<Model>,
                Changed<Shape>,
                Changed<Visibility>,
                Added<MakesRoom>,
            )>,
        ),
    >,
) {
    for (model, shape, visibility, mut room) in &mut models {
        let (center, reach) = model.circle(shape);
        let reach = reach + ROOM;
        room.set_if_neq(Room(match *visibility {
            Visibility::Hidden => Vec::new(),
            _ => vec![Clearing { center, reach }],
        }));
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::map::{Cover, MapChanged, Relief};

    /// A map where land rises to the east, by half of a map pixel for each one, and is flat in
    /// the west.
    fn slope() -> WorldMap {
        let (width, height) = (60, 40);
        let mut map = WorldMap::new(width, height);
        let pixels = (width * height) as usize;
        let elevation = |index: usize| 100 + 50 * (index as i16 % 60 - 30).max(0);
        let relief = Relief {
            elevations: (0..pixels).map(elevation).collect(),
            cover: Cover {
                woods: vec![true; pixels],
                ..Cover::mild(pixels)
            },
            ..Relief::flat(pixels)
        };
        map.set_land(vec![true; pixels], relief);
        map
    }

    /// A house that is 2 wide, 1 deep and 3 high, with a foundation that goes down by `depth`
    /// and a roof that reaches out over it.
    fn house(depth: f32) -> Shape {
        let corners = [
            Vec3::new(-1.0, -depth, -0.5),
            Vec3::new(1.0, 0.0, 0.5),
            Vec3::new(-2.0, 2.0, -2.0),
            Vec3::new(2.0, 3.0, 2.0),
        ];
        Shape::around(&corners).unwrap()
    }

    fn model(x: f32, y: f32) -> Model {
        Model {
            name: "house".into(),
            place: Vec2::new(x, y),
            heading: PI,
            size: 1.0,
            lift: 0.0,
        }
    }

    #[test]
    fn the_base_is_what_touches_the_ground() {
        let shape = house(0.3);
        assert_eq!(shape.min, Vec3::new(-2.0, -0.3, -2.0));
        assert_eq!(shape.max, Vec3::new(2.0, 3.0, 2.0));
        assert_eq!(shape.base, Rect::new(-1.0, -0.5, 1.0, 0.5));
        assert_eq!(Shape::around(&[]), None);
        // An airplane has nothing on the ground.
        let above = [Vec3::new(-1.0, 5.0, -2.0), Vec3::new(1.0, 6.0, 2.0)];
        let shape = Shape::around(&above).unwrap();
        assert_eq!(shape.base, Rect::new(-1.0, -2.0, 1.0, 2.0));
    }

    #[test]
    fn the_front_faces_where_it_should() {
        let front = Vec3::Z;
        for (heading, direction) in [
            (0.0, Vec3::NEG_Z),
            (FRAC_PI_2, Vec3::X),
            (PI, Vec3::Z),
            (1.5 * PI, Vec3::NEG_X),
        ] {
            let model = Model {
                heading,
                ..model(0.0, 0.0)
            };
            assert!((model.rotation() * front).distance(direction) < 1e-5);
        }
        // The front is to the south, which is further down on the map.
        assert!(
            model(5.0, 5.0)
                .position_of(Vec2::Y)
                .distance(Vec2::new(5.0, 6.0))
                < 1e-5
        );
    }

    #[test]
    fn only_the_team_color_changes() {
        let original = StandardMaterial {
            base_color: Color::srgb(0.2, 0.4, 0.6),
            perceptual_roughness: 0.3,
            ..default()
        };
        assert_eq!(painted(&original, None).base_color, original.base_color);
        let red = painted(&original, Some([229, 72, 77, 255]));
        assert_eq!(red.base_color, Color::srgb_u8(229, 72, 77));
        assert_eq!(red.perceptual_roughness, 0.3);
    }

    #[test]
    fn nothing_hangs_in_the_air() {
        let map = slope();
        let height = |model: &Model, depth| model.origin(Some(&house(depth)), &map).y;
        assert_eq!(height(&model(10.0, 20.0), 0.3), 1.0);
        // It is 0.5 lower on one side, and as much higher on the other.
        let on_slope = model(45.0, 20.0);
        let ground = height_at(&map, on_slope.place);
        assert!((height(&on_slope, 0.0) - (ground - 0.5)).abs() < 1e-4);
        assert!((height(&on_slope, 0.3) - (ground - 0.2)).abs() < 1e-4);
        assert!((height(&on_slope, 0.8) - ground).abs() < 1e-4);
        // Turned to the side, it isn't as long in this direction, but it can also be larger.
        let turned = Model {
            heading: FRAC_PI_2,
            size: 2.0,
            ..on_slope
        };
        assert!((height(&turned, 0.0) - (ground - 0.5)).abs() < 1e-4);
        assert_eq!(turned.origin(None, &map).y, ground);
    }

    #[test]
    fn finds_the_first_model_in_sight() {
        let map = slope();
        let shape = house(0.3);
        let models = [model(12.0, 10.0), model(12.0, 25.0), model(50.0, 20.0)];
        let look = |from: Vec3, to: Vec3, margin| {
            let sight = Sight {
                from,
                direction: 0.1 * (to - from),
            };
            let models = models.iter().map(|model| (model.place, model, &shape));
            first_in_sight(models, sight, &map, margin)
        };
        // One is behind the other.
        let south = Vec3::new(12.0, 2.5, 39.0);
        let north = Vec3::new(12.0, 2.5, 0.0);
        assert_eq!(look(south, north, 0.0), Some(models[1].place));
        assert_eq!(look(north, south, 0.0), Some(models[0].place));
        // Just beside it, and past it.
        let beside = Vec3::new(15.0, 0.0, 0.0);
        let (from, to) = (north.with_x(beside.x), south.with_x(beside.x));
        assert_eq!(look(from, to, 0.5), None);
        assert_eq!(look(from, to, 1.5), Some(models[0].place));
        // The ground is in the way of the last one from below.
        let above = Vec3::new(50.0, 40.0, 20.0);
        assert_eq!(
            look(above, Vec3::new(50.0, 0.0, 20.0), 0.0),
            Some(models[2].place)
        );
        let below = Vec3::new(30.0, 1.1, 20.0);
        assert_eq!(look(below, Vec3::new(50.0, 10.0, 20.0), 0.0), None);
    }

    #[test]
    fn trees_make_room() {
        let mut world = World::new();
        world.insert_resource(slope());
        world.init_resource::<Messages<MapChanged>>();
        let systems = [
            world.register_system(find_room),
            world.register_system(make_room),
        ];
        let trees = |world: &mut World| {
            for system in systems {
                world.run_system(system).unwrap();
            }
            let map = world.resource::<WorldMap>();
            let cleared = (0..60 * 40).filter(|index| !map.cover_at(*index).is_wooded);
            let cleared = cleared.count();
            let changes = world.resource_mut::<Messages<MapChanged>>().drain().count();
            (cleared, changes)
        };
        assert_eq!(trees(&mut world), (0, 0));
        // Not everything makes room.
        world.spawn((model(20.0, 20.0), house(0.3)));
        assert_eq!(trees(&mut world), (0, 0));
        let house = world.spawn((model(10.0, 10.0), house(0.3), MakesRoom)).id();
        let (cleared, changes) = trees(&mut world);
        assert!((6..=12).contains(&cleared), "{cleared}");
        assert_eq!(changes, 1);
        assert_eq!(trees(&mut world), (cleared, 0));
        // They are back while nobody can see it.
        for (visibility, expected) in [(Visibility::Hidden, 0), (Visibility::Inherited, cleared)] {
            world.entity_mut(house).insert(visibility);
            assert_eq!(trees(&mut world), (expected, 1));
        }

        // The one that it leaves is far away from the new one.
        world.get_mut::<Model>(house).unwrap().place = Vec2::new(50.0, 10.0);
        assert_eq!(trees(&mut world), (cleared, 2));
        // Another map has trees everywhere again.
        world.insert_resource(slope());
        assert_eq!(trees(&mut world), (cleared, 1));
        world.despawn(house);
        assert_eq!(trees(&mut world), (0, 1));
    }

    #[test]
    fn models_stand_where_they_should() {
        let mut world = World::new();
        world.insert_resource(slope());
        let house = world.spawn((model(10.0, 15.0), house(0.3))).id();
        world.run_system_once(place_models).unwrap();
        let transform = world.get::<Transform>(house).unwrap();
        // The middle of the map is the origin.
        assert_eq!(transform.translation, Vec3::new(-20.0, 1.0, -5.0));
        assert!(transform.rotation.angle_between(Quat::IDENTITY) < 1e-3);
    }
}
