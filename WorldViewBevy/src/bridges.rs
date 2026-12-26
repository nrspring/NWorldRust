//! Stone bridges. They are put together from three models: a narrow arch, a wide one, and an end
//! that stands on the ground. That way, there is a bridge for a river of any width.
//!
//! In the files, all three are straight and flat: the water is at a height of 0, and the road is
//! a little higher. Here, they are bent, so that the road rises over the water and gets down to
//! the ground on both sides.

use std::collections::{HashMap, HashSet};

use bevy::{
    camera::{primitives::Aabb, visibility::NoAutoAabb},
    gltf::Gltf,
    prelude::*,
};

use crate::{
    Step,
    camera::{Viewpoint, to_world},
    crossing::{Arch, Crossing, END},
    map::WorldMap,
    model_files::ModelFiles,
    model_parts::{Contents, Corner, Finish, Part, Pictures, Piece, read},
    models::{ModelMaterial, Outside},
    roads::RoadLook,
    room::Room,
    sight::height_at,
};

/// The names of the models.
const NAMES: [&str; 3] = ["bridge_arch", "bridge_arch_wide", "bridge_end"];

/// How high the road is in the models, compared to the water.
const DECK: f32 = 0.5;

/// How high it has to be where the arches begin, compared to the water and to the ground, and
/// how far it is above the ground where it gets there.
const OVER_WATER: f32 = 0.4;
const OVER_GROUND: f32 = 0.06;
const STEP: f32 = 0.02;

/// How far from the middle of the road somebody can be and still stand on it, in map pixels.
const HALF_WIDTH: f32 = 0.45;

/// How much higher the middle of a bridge is, as a share of how long the arches are, and the most
/// that it can be. In map pixels.
const HUMP: f32 = 0.06;
const HIGHEST_HUMP: f32 = 0.45;

/// The colors of a bridge that could be there, and of one that could be removed.
const PLANNED: Vec3 = Vec3::new(3.2, 1.7, 0.25);
const MARKED: Vec3 = Vec3::new(2.4, 0.25, 0.15);

pub struct BridgesPlugin;

impl Plugin for BridgesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BridgeModels>()
            .init_resource::<Bridges>()
            .add_systems(
                Update,
                (
                    load_bridge_models.run_if(resource_exists::<ModelFiles>),
                    build_bridges
                        .run_if(resource_exists::<Viewpoint>)
                        .run_if(resource_exists::<WorldMap>),
                )
                    .chain()
                    .in_set(Step::Show)
                    .run_if(|bridges: Res<Bridges>| bridges.is_needed()),
            );
    }
}

/// The names of the models that are missing, so that there can't be any bridges.
pub fn missing_parts(files: &ModelFiles) -> impl Iterator<Item = &'static str> {
    let has = |name: &str| files.names().any(|it| it == name);
    NAMES.into_iter().filter(move |name| !has(name))
}

/// A bridge that the program has put on the map. Roads use it if it is on their way. Where there
/// is none, they bring their own ones along.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[require(Transform, Visibility, Room)]
pub struct Bridge {
    pub crossing: Crossing,
    pub look: RoadLook,
}

impl Bridge {
    pub fn new(crossing: Crossing) -> Self {
        Self {
            crossing,
            look: RoadLook::Built,
        }
    }
}

/// The stones of a bridge that is drawn at the moment, whoever it belongs to.
#[derive(Component)]
pub struct Span;

/// All bridges that there should be, and those that are drawn.
#[derive(Resource, Default)]
pub struct Bridges {
    pub wanted: Vec<(Crossing, RoadLook)>,
    built: HashMap<([u32; 2], RoadLook), Entity>,
    /// Which version of the models they were made with.
    version: u32,
}

impl Bridges {
    fn is_needed(&self) -> bool {
        !self.wanted.is_empty() || !self.built.is_empty()
    }
}

/// The models, once they are loaded.
#[derive(Resource, Default)]
pub struct BridgeModels {
    /// In the same order as `NAMES`.
    parts: [Option<Vec<Piece>>; NAMES.len()],
    materials: HashMap<Finish, Handle<ModelMaterial>>,
    pictures: Pictures,
    /// Changes when bridges look different from before.
    version: u32,
}

impl BridgeModels {
    fn arch(&self, arch: Arch) -> Option<&Vec<Piece>> {
        self.parts[arch as usize].as_ref()
    }

    fn end(&self) -> Option<&Vec<Piece>> {
        self.parts[NAMES.len() - 1].as_ref()
    }
}

/// Loads the models, and follows when their files change.
fn load_bridge_models(
    mut models: ResMut<BridgeModels>,
    mut files: ResMut<ModelFiles>,
    mut events: MessageReader<AssetEvent<Gltf>>,
    mut contents: Contents,
) {
    let models = models.bypass_change_detection();
    let changed: HashSet<AssetId<Gltf>> = events
        .read()
        .filter_map(|event| match event {
            AssetEvent::LoadedWithDependencies { id } => Some(*id),
            _ => None,
        })
        .collect();
    for (number, name) in NAMES.into_iter().enumerate() {
        let is_there = files.names().any(|it| it == name);
        if !is_there {
            if models.parts[number].take().is_some() {
                models.version += 1;
            }
            continue;
        }
        let file = files.bypass_change_detection().load(name, &contents.server);
        if models.parts[number].is_some() && !changed.contains(&file.id()) {
            continue;
        }
        if contents.server.is_loaded_with_dependencies(file)
            && let Some((_, pieces)) = read(file, &mut contents, &mut models.pictures)
        {
            models.parts[number] = Some(pieces);
            models.version += 1;
        }
    }
}

/// Builds the bridges that are missing, and takes away those that nobody needs anymore.
pub fn build_bridges(
    mut bridges: ResMut<Bridges>,
    mut models: ResMut<BridgeModels>,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ModelMaterial>>,
    mut commands: Commands,
) {
    if !bridges.is_changed() && bridges.version == models.version {
        return;
    }
    let Bridges {
        wanted,
        built,
        version,
    } = bridges.bypass_change_detection();
    let key = |(crossing, look): &(Crossing, RoadLook)| (crossing.key(), *look);
    let is_new = *version != models.version;
    let keys: HashSet<_> = wanted.iter().map(key).collect();
    built.retain(|key, bridge| {
        let stays = !is_new && keys.contains(key);
        if !stays {
            commands.entity(*bridge).despawn();
        }
        stays
    });
    *version = models.version;
    for bridge in wanted {
        let key = key(bridge);
        if built.contains_key(&key) {
            continue;
        }
        let (crossing, look) = bridge;
        let tint = match look {
            RoadLook::Built => Vec3::ONE,
            RoadLook::Planned => PLANNED,
            RoadLook::Marked => MARKED,
        };
        let Some((pieces, highest)) = put_together(crossing, &models, &map) else {
            // The models aren't there yet.
            return;
        };
        let origin = Vec3::new(crossing.middle.x, 0.0, crossing.middle.y);
        let reach = crossing.reach + END + 1.0;
        let bounds = Aabb::from_min_max(
            Vec3::new(-reach, 0.0, -reach),
            Vec3::new(reach, highest, reach),
        );
        let bridge = commands.spawn((
            Name::new("Bridge"),
            Span,
            Transform::from_translation(to_world(origin, map.size())),
            Visibility::default(),
        ));
        let bridge = bridge.id();
        for piece in pieces {
            let known = models.materials.entry(piece.finish);
            let material = known.or_insert_with(|| {
                materials.add(ModelMaterial {
                    base: piece.material.clone(),
                    extension: Outside::new(&viewpoint, 0.0),
                })
            });
            commands.spawn((
                ChildOf(bridge),
                Mesh3d(meshes.add(piece.mesh(|_: Part| tint))),
                MeshMaterial3d(material.clone()),
                bounds,
                NoAutoAabb,
            ));
        }
        built.insert(key, bridge);
    }
}

impl Crossing {
    /// How high somebody stands on this bridge at a map position, if they are on it. Like all
    /// heights, that is in map pixels above the sea.
    pub fn height_at(&self, map: &WorldMap, place: Vec2) -> Option<f32> {
        let offset = place - self.middle;
        let way = offset.dot(self.ahead);
        let is_on_it =
            way.abs() <= self.reach + END && offset.dot(self.ahead.perp()).abs() <= HALF_WIDTH;
        is_on_it.then(|| Deck::new(self, map).at(way).0)
    }
}

/// How high the road on a bridge is from one end to the other.
struct Deck {
    /// Half of how long the arches are together.
    reach: f32,
    /// On both sides, how high it is where the arches begin and where it gets to the ground.
    arches: [f32; 2],
    ground: [f32; 2],
    hump: f32,
}

impl Deck {
    fn new(crossing: &Crossing, map: &WorldMap) -> Self {
        let reach = crossing.reach;
        let height = |way: f32| height_at(map, crossing.middle + way * crossing.ahead);
        let over_water = [-0.4, 0.0, 0.4].map(|share| height(share * crossing.width));
        let water = over_water.into_iter().fold(f32::INFINITY, f32::min);
        let ground = [-1.0, 1.0].map(|side| height(side * (reach + END)) + STEP);
        // No ground may come through the road.
        let highest = [-1.0, 1.0].map(|side| {
            let ways = (0..=6).map(|step| reach + END * (step as f32 / 6.0 * 0.7 - 0.2));
            let heights = ways.map(|way| height(side * way) + OVER_GROUND);
            heights.fold(water + OVER_WATER, f32::max)
        });
        Self {
            reach,
            arches: highest,
            ground,
            hump: (2.0 * HUMP * reach + 0.03).min(HIGHEST_HUMP),
        }
    }

    /// How high it is somewhere along the bridge, compared to the middle, and how steep.
    fn at(&self, way: f32) -> (f32, f32) {
        let share = way / self.reach;
        let rise = (self.arches[1] - self.arches[0]) / 2.0;
        if share.abs() <= 1.0 {
            let height = f32::midpoint(self.arches[0], self.arches[1]);
            return (
                height + rise * share + self.hump * (1.0 - share * share),
                (rise - 2.0 * self.hump * share) / self.reach,
            );
        }
        // From the last arch to the ground, without a bend at the beginning.
        let side = usize::from(way > 0.0);
        let sign = way.signum();
        let [from, to] = [self.arches[side], self.ground[side]];
        let start = sign * (sign * rise - 2.0 * self.hump) / self.reach;
        let share = ((way.abs() - self.reach) / END).min(1.0);
        let slope = sign * start * END;
        let end = 0.6 * (to - from);
        let (square, cube) = (share * share, share * share * share);
        let height = from * (2.0 * cube - 3.0 * square + 1.0)
            + slope * (cube - 2.0 * square + share)
            + to * (3.0 * square - 2.0 * cube)
            + end * (cube - square);
        let steep = from * (6.0 * square - 6.0 * share)
            + slope * (3.0 * square - 4.0 * share + 1.0)
            + to * (6.0 * share - 6.0 * square)
            + end * (3.0 * square - 2.0 * share);
        (height, sign * steep / END)
    }
}

/// The parts of a whole bridge, compared to its middle at sea level, and how high it is.
fn put_together(
    crossing: &Crossing,
    models: &BridgeModels,
    map: &WorldMap,
) -> Option<(Vec<Piece>, f32)> {
    let deck = Deck::new(crossing, map);
    let end = models.end()?;
    let mut whole: Vec<Piece> = Vec::new();
    let mut add = |pieces: &[Piece], middle: f32, is_turned: bool| {
        let sign = if is_turned { -1.0 } else { 1.0 };
        for piece in pieces {
            let same = whole.iter().position(|it| it.finish == piece.finish);
            let same = same.unwrap_or_else(|| {
                whole.push(Piece {
                    material: piece.material.clone(),
                    finish: piece.finish,
                    corners: Vec::new(),
                    indices: Vec::new(),
                });
                whole.len() - 1
            });
            let same = &mut whole[same];
            let first = same.corners.len() as u32;
            same.indices
                .extend(piece.indices.iter().map(|index| first + index));
            let turn = Vec3::new(sign, 1.0, sign);
            same.corners.extend(piece.corners.iter().map(|corner| {
                let position = turn * corner.position + middle * Vec3::X;
                bend(corner, position, turn * corner.up, crossing.ahead, &deck)
            }));
        }
    };
    // In the file, an end leads to the arch at its east side.
    add(end, -(crossing.reach + END / 2.0), false);
    let mut way = -crossing.reach;
    for arch in crossing.arches() {
        add(models.arch(arch)?, way + arch.length() / 2.0, false);
        way += arch.length();
    }
    add(end, crossing.reach + END / 2.0, true);
    let corners = whole.iter().flat_map(|piece| &piece.corners);
    let highest = corners.map(|it| it.position.y).fold(0.0, f32::max);
    Some((whole, highest))
}

/// Moves a corner of a straight bridge to where it belongs.
fn bend(corner: &Corner, position: Vec3, up: Vec3, ahead: Vec2, deck: &Deck) -> Corner {
    let (height, steep) = deck.at(position.x);
    let up = Vec3::new(up.x - steep * up.y, up.y, up.z).normalize_or(Vec3::Y);
    let turn = |it: Vec3| {
        let flat = it.x * ahead + it.z * ahead.perp();
        Vec3::new(flat.x, it.y, flat.y)
    };
    Corner {
        position: turn(Vec3::new(
            position.x,
            position.y + height - DECK,
            position.z,
        )),
        up: turn(up),
        ..*corner
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        map::{ELEVATIONS_PER_PIXEL, Relief},
        road_land::{RoadLand, tests::flat_map},
    };

    /// A river in the middle, and land that rises to both sides.
    fn valley(width: f32, slopes: [f32; 2]) -> WorldMap {
        let size = UVec2::new(60, 40);
        let fresh = |place: Vec2| width / 2.0 - (place.x - 30.0).abs();
        let mut map = flat_map(size, fresh, |_| false, |_| 1);
        let mut relief = Relief::flat(size.element_product() as usize);
        for index in 0..relief.elevations.len() {
            relief.fresh[index] = map.fresh_at(index);
            let x = (index as u32 % size.x) as f32 + 0.5 - 30.0;
            let rise = slopes[usize::from(x > 0.0)] * (x.abs() - width / 2.0).max(0.0);
            relief.elevations[index] = (ELEVATIONS_PER_PIXEL * (1.0 + rise)) as i16;
        }
        map.set_relief(relief);
        map
    }

    fn crossing(map: &WorldMap) -> Crossing {
        let land = RoadLand::new(map);
        Crossing::straight(&land, Vec2::new(30.0, 20.0), Vec2::X).unwrap()
    }

    #[test]
    fn the_road_leads_over_the_water_and_back_to_the_ground() {
        for (width, slopes) in [
            (1.6, [0.0, 0.0]),
            (3.0, [0.1, 0.4]),
            (4.0, [0.4, 0.0]),
            (9.0, [0.0, 0.3]),
        ] {
            let map = valley(width, slopes);
            let crossing = crossing(&map);
            let deck = Deck::new(&crossing, &map);
            let ground = |way: f32| height_at(&map, crossing.middle + way * crossing.ahead);
            let end = crossing.reach + END;
            for way in [-end, end] {
                let (height, _) = deck.at(way);
                assert!((height - ground(way) - super::STEP).abs() < 1e-4);
            }
            let steps = (4.0 * end / 0.02) as usize;
            let way = |step: usize| end * (step as f32 / steps as f32 * 2.0 - 1.0);
            for step in 0..steps {
                let [here, there] = [way(step), way(step + 1)];
                let [(from, slope), (to, _)] = [deck.at(here), deck.at(there)];
                // It has no steps, and it isn't too steep for a cart.
                let rise = (to - from) / (there - here);
                assert!((rise - slope).abs() < 0.1, "{here}: {rise}, {slope}");
                assert!(slope.abs() < 1.3, "{width}, {here}: {slope}");
                assert!(from > ground(here), "{width}, {here}");
                if here.abs() < crossing.width / 2.0 {
                    assert!(from >= ground(0.0) + OVER_WATER - 1e-4);
                }
            }
            assert!(deck.at(0.0).0 > deck.at(-crossing.reach).0.min(deck.at(crossing.reach).0));
        }
    }

    #[test]
    fn people_on_it_are_above_the_water() {
        let map = valley(4.0, [0.0, 0.0]);
        let crossing = crossing(&map);
        let at = |way: f32, aside: f32| {
            let offset = way * crossing.ahead + aside * crossing.ahead.perp();
            let place = crossing.middle + offset;
            Some(crossing.height_at(&map, place)? - height_at(&map, place))
        };
        assert!(at(0.0, 0.0).unwrap() > OVER_WATER);
        assert_eq!(at(0.0, 0.3), at(0.0, 0.0));
        let end = crossing.reach + END;
        assert!(at(0.999 * end, 0.0).unwrap() < 0.05);
        assert_eq!((at(1.01 * end, 0.0), at(0.0, 0.6)), (None, None));
    }

    /// Models that are nothing but a flat road.
    fn models() -> BridgeModels {
        let part = |length: f32| {
            let corner = |x: f32, z: f32| Corner {
                position: Vec3::new(x * length / 2.0, DECK, 0.3 * z),
                up: Vec3::Y,
                uv: Vec2::ZERO,
                color: Vec3::ONE,
                part: Part::Other,
            };
            Some(vec![Piece {
                material: StandardMaterial::default(),
                finish: Finish::default(),
                corners: vec![
                    corner(-1.0, -1.0),
                    corner(-1.0, 1.0),
                    corner(1.0, 1.0),
                    corner(1.0, -1.0),
                ],
                indices: vec![0, 1, 2, 0, 2, 3],
            }])
        };
        BridgeModels {
            parts: [Arch::Single.length(), Arch::Wide.length(), END].map(part),
            version: 1,
            ..default()
        }
    }

    #[test]
    fn all_parts_fit_together() {
        let map = valley(3.4, [0.1, 0.4]);
        for turn in [0.0, 0.3, 2.0] {
            let crossing = Crossing {
                ahead: Vec2::from_angle(turn),
                ..crossing(&map)
            };
            let (pieces, highest) = put_together(&crossing, &models(), &map).unwrap();
            let [whole] = &pieces[..] else {
                panic!("all of it has the same material");
            };
            let count = crossing.arches().len() + 2;
            assert_eq!(whole.corners.len(), 4 * count);
            assert_eq!(whole.indices.len(), 6 * count);
            let places: Vec<Vec3> = whole.corners.iter().map(|it| it.position).collect();
            let alone = places.iter().filter(|place| {
                let same = places.iter().filter(|it| it.distance(**place) < 1e-3);
                same.count() == 1
            });
            let alone: Vec<Vec2> = alone.map(|it| it.xz() + crossing.middle).collect();
            // Only the ends don't lead to another part.
            assert_eq!(alone.len(), 4);
            for end in crossing.ends() {
                let near = alone.iter().filter(|it| it.distance(end) < 0.31);
                assert_eq!(near.count(), 2);
            }
            assert!(places.iter().all(|it| it.y <= highest));
            assert!(whole.corners.iter().all(|it| it.up.y > 0.6));
        }
    }

    #[test]
    fn bridges_come_and_go_with_the_roads() {
        let map = valley(3.0, [0.0, 0.0]);
        let one = crossing(&map);
        let other = Crossing {
            middle: one.middle + 8.0 * Vec2::Y,
            ..one
        };
        let look = RoadLook::Built;
        let mut world = World::new();
        world.insert_resource(Viewpoint::new(map.size(), map.size()));
        world.insert_resource(map);
        world.init_resource::<BridgeModels>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<ModelMaterial>>();
        world.insert_resource(Bridges {
            // Two roads can share one.
            wanted: vec![(one, look), (other, look), (one.turned(), look)],
            ..default()
        });
        let build = world.register_system(build_bridges);
        let count = |world: &mut World| {
            world.run_system(build).unwrap();
            let mut bridges = world.query_filtered::<Entity, With<Span>>();
            let bridges: Vec<Entity> = bridges.iter(world).collect();
            bridges
        };
        // The models aren't there yet.
        assert!(count(&mut world).is_empty());
        world.insert_resource(models());
        let both = count(&mut world);
        assert_eq!(both.len(), 2);
        world.resource_mut::<Bridges>().wanted = vec![(other, look)];
        let left = count(&mut world);
        assert!(left.len() == 1 && both.contains(&left[0]));
        // It gets another color before it goes.
        world.resource_mut::<Bridges>().wanted = vec![(other, RoadLook::Marked)];
        let marked = count(&mut world);
        assert!(marked.len() == 1 && marked != left);
        // A model has changed.
        world.resource_mut::<BridgeModels>().version += 1;
        let new = count(&mut world);
        assert!(new.len() == 1 && new != marked);
        world.resource_mut::<Bridges>().wanted.clear();
        assert!(count(&mut world).is_empty());
        assert!(!world.resource::<Bridges>().is_needed());
    }
}
