//! Draws the deposits close to the camera: boulders, rusty rock, pools of oil and crusts of
//! sulphur. Further away, only their markers show where they are (see `markers.rs`).
//!
//! There are a few meshes for each kind of deposit. Like for the trees, the graphics card looks
//! up how high the ground is below them. Where something else needs room, such as a mine, there
//! are no rocks, so a deposit with that on it has a mesh of its own.

use std::{collections::HashMap, f32::consts::TAU};

use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    camera::{primitives::Aabb, visibility::NoAutoAabb},
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    pbr::MaterialPlugin,
    prelude::*,
};

use crate::{
    Step,
    camera::{Viewpoint, to_world},
    map::{Amount, Clearing, Deposit, Mineral, WorldMap},
    noise::Rng,
    picture::{MapPictures, SUN},
    surface::{LandMaterial, MaterialFor, OnMap, show_look},
};

/// Beyond this distance, in map pixels, they aren't drawn. `outcrops.wesl` has the same number,
/// and lets them sink into the ground before that.
const FARTHEST: f32 = 440.0;

/// How many different ones there are of each kind and size.
const VARIANTS: u32 = 4;

/// How far the ground is colored around a deposit, compared to how far that reaches.
const STAINED: f32 = 1.35;

/// Nothing on a deposit is higher than this, in map pixels.
const TALLEST: f32 = 1.5;

/// How much further a rock can reach into a clearing than a tree, in map pixels.
const CLOSER: f32 = 0.5;

pub struct OutcropsPlugin;

impl Plugin for OutcropsPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "outcrops.wesl");
        app.add_plugins(MaterialPlugin::<LandMaterial<Rocks>>::default())
            .add_plugins(MaterialPlugin::<LandMaterial<Soil>>::default())
            .init_resource::<MaterialFor<Rocks>>()
            .init_resource::<MaterialFor<Soil>>()
            .init_resource::<Outcrops>()
            .add_systems(
                Update,
                (show_look::<Rocks>, show_look::<Soil>, show_outcrops)
                    .chain()
                    .in_set(Step::Show)
                    .run_if(resource_exists::<Viewpoint>)
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

#[derive(Clone, TypePath)]
struct Rocks;

impl OnMap for Rocks {
    const SHADER: &str = "outcrops.wesl";
}

/// The colored ground around the rocks, and the pools of oil.
#[derive(Clone, TypePath)]
struct Soil;

impl OnMap for Soil {
    const SHADER: &str = "outcrops.wesl";
    const ALPHA: AlphaMode = AlphaMode::Blend;
}

/// What a mesh is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Kind {
    mineral: Mineral,
    amount: Amount,
    variant: u32,
}

impl Kind {
    fn all() -> impl Iterator<Item = Self> {
        let sizes = Mineral::ALL
            .into_iter()
            .flat_map(|mineral| Amount::ALL.map(|amount| (mineral, amount)));
        sizes.flat_map(|(mineral, amount)| {
            (0..VARIANTS).map(move |variant| Self {
                mineral,
                amount,
                variant,
            })
        })
    }

    fn of(deposit: &Deposit) -> Self {
        let number = deposit.x.wrapping_mul(0x9E37_79B1) ^ deposit.y.wrapping_mul(0x85EB_CA77);
        Self {
            mineral: deposit.mineral,
            amount: deposit.amount,
            variant: (number >> 16) % VARIANTS,
        }
    }
}

/// The meshes, and the deposits that are drawn at the moment.
#[derive(Resource)]
struct Outcrops {
    /// The rocks and the soil.
    meshes: HashMap<Kind, [Handle<Mesh>; 2]>,
    drawn: HashMap<Deposit, Drawn>,
    /// The size and the highest place of the map that they were made for.
    map: (Vec2, f32),
}

struct Drawn {
    entity: Entity,
    /// The places on it where something else needs room.
    clearings: Vec<Clearing>,
}

impl FromWorld for Outcrops {
    fn from_world(world: &mut World) -> Self {
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        Self {
            meshes: Kind::all()
                .map(|kind| {
                    let shapes = shapes(kind, |_| true);
                    (kind, shapes.map(|shape| meshes.add(shape.into_mesh())))
                })
                .collect(),
            drawn: HashMap::new(),
            map: default(),
        }
    }
}

/// The places on a deposit where something else needs room.
fn clearings_on(map: &WorldMap, deposit: &Deposit) -> Vec<Clearing> {
    let (center, reach) = (deposit.center(), deposit.amount.reach());
    let is_on_it = |it: &&Clearing| it.center.distance(center) < it.reach + reach;
    map.clearings().iter().filter(is_on_it).copied().collect()
}

/// Whether there is room for a rock of a deposit.
fn has_room(rock: &Rock, deposit: &Deposit, clearings: &[Clearing]) -> bool {
    let place = deposit.center() + rock.middle;
    let reach = rock.size.xz().max_element() - CLOSER;
    clearings
        .iter()
        .all(|it| it.center.distance(place) > it.reach + reach)
}

fn show_outcrops(
    map: Res<WorldMap>,
    viewpoint: Res<Viewpoint>,
    pictures: Res<MapPictures>,
    (rock_material, soil_material): (Res<MaterialFor<Rocks>>, Res<MaterialFor<Soil>>),
    mut outcrops: ResMut<Outcrops>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut commands: Commands,
) {
    let (size, highest) = (viewpoint.map(), pictures.highest);
    let is_new = outcrops.map != (size, highest);
    outcrops.map = (size, highest);
    let mut before = std::mem::take(&mut outcrops.drawn);
    let eye = viewpoint.eye();
    let is_near = |deposit: &&Deposit| {
        let Vec2 { x, y } = deposit.center();
        eye.distance(Vec3::new(x, 0.0, y)) < FARTHEST
    };
    for deposit in map.deposits().filter(is_near) {
        if let Some(drawn) = before.remove(deposit) {
            // Looking for clearings takes a moment, so it only happens when there can be others.
            let is_same = || !map.is_changed() || drawn.clearings == clearings_on(&map, deposit);
            if !is_new && is_same() {
                outcrops.drawn.insert(*deposit, drawn);
                continue;
            }
            commands.entity(drawn.entity).despawn();
        }
        let clearings = clearings_on(&map, deposit);
        let Vec2 { x, y } = deposit.center();
        // It stands on the ground, and that can be anywhere below the highest place.
        let reach = STAINED * deposit.amount.reach();
        let bounds = Aabb::from_min_max(
            Vec3::new(-reach, 0.0, -reach),
            Vec3::new(reach, highest + TALLEST, reach),
        );
        let kind = Kind::of(deposit);
        let [rocks, soil] = match clearings.is_empty() {
            true => outcrops.meshes[&kind].clone().map(Some),
            false => {
                let shapes = shapes(kind, |rock| has_room(rock, deposit, &clearings));
                // Maybe there isn't any rock left.
                shapes.map(|shape| {
                    let is_there = !shape.indices.is_empty();
                    is_there.then(|| meshes.add(shape.into_mesh()))
                })
            }
        };
        let place = Transform::from_translation(to_world(Vec3::new(x, 0.0, y), size));
        let entity = commands.spawn((place, Visibility::default())).id();
        let mut parts = commands.entity(entity);
        if let Some(rocks) = rocks {
            let material = MeshMaterial3d(rock_material.0.clone());
            parts.with_child((Mesh3d(rocks), material, bounds, NoAutoAabb));
        }
        if let Some(soil) = soil {
            let material = MeshMaterial3d(soil_material.0.clone());
            parts.with_child((Mesh3d(soil), material, bounds, NoAutoAabb));
        }
        outcrops.drawn.insert(*deposit, Drawn { entity, clearings });
    }
    for drawn in before.into_values() {
        commands.entity(drawn.entity).despawn();
    }
}

/// A rock, or a heap of something.
struct Rock {
    /// From the middle of the deposit.
    middle: Vec2,
    /// Half of how long, how high and how wide it is.
    size: Vec3,
    turn: f32,
    /// How rounded it is, from 0 to 1.
    roundness: f32,
}

impl Rock {
    /// Makes one that is about as wide as `size` in both directions.
    fn new(random: &mut Rng, middle: Vec2, size: f32, flatness: f32, roundness: f32) -> Self {
        let mut stretch = || random.range(0.75, 1.25);
        Self {
            middle,
            size: size * Vec3::new(stretch(), stretch() * flatness, stretch()),
            turn: random.range(0.0, TAU),
            roundness,
        }
    }
}

/// How many large and small rocks there are, and how far from round they are.
fn rocks(kind: Kind, random: &mut Rng) -> Vec<Rock> {
    let number = |numbers: [usize; 3]| numbers[kind.amount as usize];
    // How large they are, how high for that, how rounded, and from where to where they lie.
    let (large, small, size, flatness, roundness, ring) = match kind.mineral {
        Mineral::Stone => (
            number([4, 7, 11]),
            number([9, 16, 26]),
            0.72,
            0.95,
            0.35,
            (0.0, 0.8),
        ),
        Mineral::Iron => (
            number([4, 7, 10]),
            number([7, 12, 20]),
            0.66,
            1.15,
            0.0,
            (0.0, 0.75),
        ),
        Mineral::Oil => (0, number([5, 8, 12]), 0.55, 0.6, 0.5, (0.75, 1.0)),
        Mineral::Sulphur => (
            number([5, 8, 13]),
            number([8, 14, 22]),
            0.62,
            0.8,
            0.3,
            (0.0, 0.8),
        ),
    };
    let reach = kind.amount.reach();
    let place = |random: &mut Rng| {
        let share = random.range(ring.0, ring.1);
        Vec2::from_angle(random.range(0.0, TAU)) * reach * share
    };
    let mut rocks: Vec<Rock> = Vec::new();
    for index in 0..large + small {
        // The largest ones are in the middle, and don't stand inside of each other.
        let is_large = index < large;
        let shrinking = 1.0 - 0.55 * index as f32 / large.max(1) as f32;
        let size = match is_large {
            true => size * shrinking * (0.75 + 0.1 * reach),
            false => size * random.range(0.14, 0.4),
        };
        let mut middle = place(random);
        if index == 0 && is_large {
            middle *= 0.25;
        }
        for _ in 0..12 {
            let is_free = |rock: &Rock| rock.middle.distance(middle) > 0.75 * (rock.size.x + size);
            if rocks.iter().all(is_free) {
                break;
            }
            middle = place(random);
        }
        rocks.push(Rock::new(random, middle, size, flatness, roundness));
    }
    rocks
}

/// The rocks of a deposit that are there, and the soil.
fn shapes(kind: Kind, is_there: impl Fn(&Rock) -> bool) -> [Corners; 2] {
    let number = Kind::all().position(|other| other == kind);
    let mut random = Rng::new(2026).fork(number.unwrap_or(0));
    let mut rocks = rocks(kind, &mut random);
    let [mut above, mut below] = <[Corners; 2]>::default();
    rocks.retain(|rock| {
        // The others look the same without it.
        let mut missing = Corners::default();
        let is_there = is_there(rock);
        let corners = if is_there { &mut above } else { &mut missing };
        corners.add_rock(rock, kind.mineral, &mut random);
        is_there
    });
    below.add_ground(kind, &rocks);
    [above, below]
}

/// The corners of a mesh. `outcrops.wesl` knows what they mean.
#[derive(Default)]
struct Corners {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    /// The middle of the rock that a corner belongs to.
    middles: Vec<[f32; 2]>,
    /// What it belongs to, and a number that depends on that.
    parts: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl Corners {
    fn into_mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.middles)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.parts)
        .with_inserted_indices(Indices::U32(self.indices))
    }

    /// A ball with flat faces cut into it. Each triangle has corners of its own, so that the
    /// edges stay sharp.
    fn add_rock(&mut self, rock: &Rock, mineral: Mineral, random: &mut Rng) {
        const CUTS: usize = 11;

        let details = if rock.size.max_element() > 0.3 { 3 } else { 1 };
        let ball = Sphere::new(1.0).mesh().ico(details);
        let ball = ball.expect("this is far from too many triangles");
        let Some(VertexAttributeValues::Float32x3(points)) =
            ball.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            unreachable!("every mesh has positions");
        };
        let cuts: Vec<(Vec3, f32)> = (0..CUTS)
            .map(|_| {
                let up = random.range(-0.5, 1.0);
                let around = Vec2::from_angle(random.range(0.0, TAU)) * (1.0 - up * up).sqrt();
                let depth = random.range(0.6, 0.9);
                (
                    Vec3::new(around.x, up, around.y),
                    depth.lerp(1.0, 0.8 * rock.roundness),
                )
            })
            .collect();
        let turn = Quat::from_rotation_y(rock.turn);
        let points: Vec<Vec3> = points
            .iter()
            .map(|point| {
                let mut point = Vec3::from(*point);
                for &(direction, depth) in &cuts {
                    point -= direction * (point.dot(direction) - depth).max(0.0);
                }
                // A part of it is in the ground.
                let point = turn * (point * rock.size) + Vec3::Y * 0.3 * rock.size.y;
                point + Vec3::new(rock.middle.x, 0.0, rock.middle.y)
            })
            .collect();
        let shade = random.range(0.0, 1.0);
        let indices: Vec<usize> = ball.indices().into_iter().flat_map(Indices::iter).collect();
        for triangle in indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|corner| points[triangle[corner]]);
            let flat = (b - a).cross(c - a).normalize_or(Vec3::Y);
            for point in [a, b, c] {
                let rounded = point - Vec3::new(rock.middle.x, 0.0, rock.middle.y);
                let rounded = (rounded / rock.size).normalize_or(Vec3::Y);
                let normal = flat
                    .lerp(rounded, 0.8 * rock.roundness)
                    .normalize_or(Vec3::Y);
                self.indices.push(self.positions.len() as u32);
                self.positions.push(point.into());
                self.normals.push(normal.into());
                self.middles.push(rock.middle.into());
                self.parts.push([f32::from(mineral as u8), shade]);
            }
        }
    }

    /// The ground around the rocks, with their shadows. The number says how far it is from the
    /// middle, and the normal how dark the shadow is.
    fn add_ground(&mut self, kind: Kind, rocks: &[Rock]) {
        const RINGS: u32 = 16;
        const AROUND: u32 = 36;

        let reach = STAINED * kind.amount.reach();
        let away = -SUN.xz().normalize();
        let shadow = |place: Vec2| {
            let light = rocks.iter().map(|rock| {
                let wide = rock.size.x.max(rock.size.z);
                let middle = rock.middle + away * 0.8 * rock.size.y;
                let distance = place.distance(middle) / (1.35 * wide + 0.05);
                1.0 - 0.75 * (1.0 - distance * distance).max(0.0)
            });
            1.0 - light.product::<f32>()
        };
        let part = f32::from((Mineral::ALL.len() + kind.mineral as usize) as u8);
        for (ring, corner) in (0..=RINGS).flat_map(|ring| (0..AROUND).map(move |it| (ring, it))) {
            let share = ring as f32 / RINGS as f32;
            let angle = corner as f32 / AROUND as f32 * TAU;
            let place = Vec2::from_angle(angle) * share * reach;
            self.positions.push([place.x, 0.0, place.y]);
            self.normals.push([shadow(place), 1.0, 0.0]);
            self.middles.push(place.into());
            self.parts.push([part, share]);
            if ring < RINGS {
                let next = (corner + 1) % AROUND;
                let inner = ring * AROUND;
                let outer = inner + AROUND;
                self.indices
                    .extend([inner + corner, inner + next, outer + corner]);
                self.indices
                    .extend([inner + next, outer + next, outer + corner]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rocks_and_soil_can_be_seen_from_outside() {
        for kind in Kind::all() {
            let reach = kind.amount.reach();
            let [rocks, soil] = shapes(kind, |_| true);
            for (corners, is_soil) in [(&rocks, false), (&soil, true)] {
                assert!(!corners.indices.is_empty());
                assert_eq!(corners.indices.len() % 3, 0);
                for triangle in corners.indices.chunks(3) {
                    let at = [0, 1, 2].map(|it| triangle[it] as usize);
                    let [a, b, c] = at.map(|it| Vec3::from(corners.positions[it]));
                    let front = (b - a).cross(c - a);
                    // Its innermost triangles have no size.
                    if is_soil {
                        assert!(front.y >= 0.0);
                    } else {
                        let normals = at.map(|it| Vec3::from(corners.normals[it]));
                        let outward: Vec3 = normals.into_iter().sum();
                        assert!(front.dot(outward) >= 0.0);
                    }
                }
            }
            let is_near = |position: &[f32; 3]| {
                let [x, height, y] = *position;
                Vec2::new(x, y).length() <= STAINED * reach + 1e-3 && height <= TALLEST
            };
            assert!(soil.positions.iter().all(is_near), "{kind:?}");
            assert!(rocks.positions.iter().all(is_near), "{kind:?}");
        }
    }

    #[test]
    fn there_are_no_rocks_where_something_needs_room() {
        let deposit = Deposit {
            mineral: Mineral::Stone,
            amount: Amount::Large,
            x: 20,
            y: 30,
        };
        let kind = Kind::of(&deposit);
        let clearing = Clearing {
            center: deposit.center() + Vec2::new(1.5, 0.0),
            reach: 2.0,
        };
        let [all, _] = shapes(kind, |_| true);
        let [rocks, soil] = shapes(kind, |rock| has_room(rock, &deposit, &[clearing]));
        assert!(!rocks.positions.is_empty() && !soil.positions.is_empty());
        let distance = |corner: &[f32; 3]| {
            let place = deposit.center() + Vec2::new(corner[0], corner[2]);
            place.distance(clearing.center)
        };
        let is_free = |corner: &[f32; 3]| distance(corner) > clearing.reach - 2.0 * CLOSER;
        assert!(!all.positions.iter().all(is_free));
        assert!(rocks.positions.iter().all(is_free));
        // Those that are left look the same as before.
        assert!(rocks.positions.iter().all(|it| all.positions.contains(it)));
    }
}
