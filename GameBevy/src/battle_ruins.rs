//! What a battle has done to a fort or a ship: there is smoke over a ship with half of its hull or
//! less. The same goes for a fort: there is smoke over one whose walls are badly damaged, and one
//! with a breach burns and has rubble in front of it. The model of the fort stays the same.

use std::f32::consts::{PI, TAU};

use bevy::{light::NotShadowCaster, prelude::*, time::Real};
use world_view_bevy::{Step, camera::to_world, map::WorldMap, models::Model, sight::height_at};

use crate::{
    battle::ForBattle,
    battle_broadside::is_crippled,
    battle_clash::Fighting,
    battle_forts::{BATTERED, GIRTH},
    battle_turns::{Turns, Warrior},
    ids,
};

/// How many clouds of smoke come up in a second, before and after a breach.
const SMOKE: [f32; 2] = [1.5, 5.0];

/// How long a cloud stays, in seconds, how high it gets and how large, in map pixels.
const LASTS: f32 = 3.6;
const RISE: f32 = 6.0;
const CLOUD: f32 = 1.0;

/// How many flames and how many stones there are after a breach.
const FLAMES: usize = 7;
const STONES: usize = 34;

/// How high above the ground the smoke and the flames begin, in map pixels.
const ROOF: f32 = 0.9;

/// How far from the middle of a ship it begins, in map pixels.
const DECK: f32 = 0.6;

pub struct BattleRuinsPlugin;

impl Plugin for BattleRuinsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (damage, smoke, rise, flicker)
                .chain()
                .in_set(Step::Show)
                .run_if(resource_exists::<Turns>)
                .run_if(resource_exists::<WorldMap>),
        );
    }
}

/// How a fort looks.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
enum Ruin {
    Battered,
    Breached,
}

/// A part of the ruins of this fort.
#[derive(Component)]
#[require(ForBattle)]
struct PartOf(Entity);

/// A flame, with how large it is and when it is highest.
#[derive(Component)]
struct Flame {
    size: f32,
    phase: f32,
}

/// A cloud of smoke.
#[derive(Component)]
struct Puff {
    from: Vec3,
    size: f32,
    age: f32,
}

type Look = (Handle<Mesh>, Handle<StandardMaterial>);

/// The meshes and materials for all of that. They are made for the first ruin.
#[derive(Clone)]
struct Looks {
    smoke: Look,
    flame: Look,
    stone: Look,
}

impl Looks {
    fn new(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) -> Self {
        let smoke = materials.add(StandardMaterial {
            base_color: Color::srgba(0.16, 0.15, 0.15, 0.3),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        });
        let flame = materials.add(StandardMaterial {
            base_color: Color::srgba(1.0, 0.5, 0.1, 0.85),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        });
        let stone = materials.add(StandardMaterial {
            base_color: Color::srgb(0.4, 0.37, 0.33),
            unlit: true,
            ..default()
        });
        Self {
            smoke: (meshes.add(Sphere::new(1.0)), smoke),
            flame: (meshes.add(Cone::new(0.35, 1.0)), flame),
            stone: (meshes.add(Cuboid::new(1.0, 0.7, 0.8)), stone),
        }
    }
}

/// From 0 to 1.
fn random() -> f32 {
    ids::random() as f32 / u32::MAX as f32
}

/// Finds out how every fort should look. While there is a clash, nothing changes, because the
/// shots haven't hit yet.
fn damage(
    forts: Query<(Entity, &Warrior, &Model, Option<&Ruin>), Without<Fighting>>,
    parts: Query<(Entity, &PartOf)>,
    map: Res<WorldMap>,
    mut assets: Assets3d,
    mut commands: Commands,
) {
    for (fort, warrior, model, before) in &forts {
        let now = match (&warrior.hold, &warrior.craft) {
            (Some(hold), _) => match hold.state.walls() {
                0 => Some(Ruin::Breached),
                walls if walls <= BATTERED => Some(Ruin::Battered),
                _ => None,
            },
            (None, Some(craft)) => {
                let hull = warrior.members.unwrap_or(0);
                let is_afloat = hull > 0 && is_crippled(craft.kind, hull);
                is_afloat.then_some(Ruin::Battered)
            }
            (None, None) => continue,
        };
        if now == before.copied() {
            continue;
        }
        for (part, _) in parts.iter().filter(|it| it.1.0 == fort) {
            commands.entity(part).despawn();
        }
        match now {
            Some(ruin) => _ = commands.entity(fort).insert(ruin),
            None => _ = commands.entity(fort).remove::<Ruin>(),
        }
        if now != Some(Ruin::Breached) {
            continue;
        }
        let Some(looks) = assets.looks() else {
            continue;
        };
        let at = |place: Vec2, height: f32| {
            let height = height_at(&map, place) + height;
            to_world(Vec3::new(place.x, height, place.y), map.size())
        };
        for number in 0..FLAMES {
            let way = Vec2::from_angle(TAU * (number as f32 + random()) / FLAMES as f32);
            let place = model.place + GIRTH * (0.25 + 0.4 * random()) * way;
            let flame = Flame {
                size: 0.7 + 0.6 * random(),
                phase: TAU * random(),
            };
            let (mesh, material) = looks.flame.clone();
            let transform = Transform::from_translation(at(place, ROOF));
            let look = (Mesh3d(mesh), MeshMaterial3d(material), transform);
            commands.spawn((PartOf(fort), flame, look, NotShadowCaster));
        }
        for _ in 0..STONES {
            let way = Vec2::from_angle(TAU * random());
            let place = model.place + GIRTH * (0.85 + 0.35 * random()) * way;
            let size = 0.12 + 0.24 * random();
            let turn = [0, 1, 2].map(|_| TAU * random());
            let transform = Transform {
                translation: at(place, 0.25 * size),
                rotation: Quat::from_euler(EulerRot::XYZ, turn[0], turn[1], turn[2]),
                scale: Vec3::splat(size),
            };
            let (mesh, material) = looks.stone.clone();
            let look = (Mesh3d(mesh), MeshMaterial3d(material), transform);
            commands.spawn((PartOf(fort), look));
        }
    }
}

/// Where all meshes and materials are. In tests, there are none.
#[derive(bevy::ecs::system::SystemParam)]
struct Assets3d<'w, 's> {
    meshes: Option<ResMut<'w, Assets<Mesh>>>,
    materials: Option<ResMut<'w, Assets<StandardMaterial>>>,
    looks: Local<'s, Option<Looks>>,
}

impl Assets3d<'_, '_> {
    fn looks(&mut self) -> Option<Looks> {
        if self.looks.is_none()
            && let (Some(meshes), Some(materials)) = (&mut self.meshes, &mut self.materials)
        {
            *self.looks = Some(Looks::new(meshes, materials));
        }
        self.looks.clone()
    }
}

fn smoke(
    time: Res<Time<Real>>,
    forts: Query<(Entity, &Ruin, &Model, &Warrior)>,
    map: Res<WorldMap>,
    mut assets: Assets3d,
    mut commands: Commands,
) {
    for (fort, ruin, model, warrior) in &forts {
        let rate = SMOKE[usize::from(*ruin == Ruin::Breached)];
        if random() > rate * time.delta_secs() {
            continue;
        }
        let Some(looks) = assets.looks() else {
            return;
        };
        let way = Vec2::from_angle(TAU * random());
        let reach = if warrior.craft.is_some() {
            DECK
        } else {
            0.6 * GIRTH
        };
        let place = model.place + reach * random().sqrt() * way;
        let puff = Puff {
            from: Vec3::new(place.x, height_at(&map, place) + ROOF, place.y),
            size: CLOUD * (0.6 + 0.6 * random()),
            age: 0.0,
        };
        let (mesh, material) = looks.smoke;
        let hidden = Transform::from_scale(Vec3::ZERO);
        commands.spawn((
            PartOf(fort),
            puff,
            Mesh3d(mesh),
            MeshMaterial3d(material),
            hidden,
            NotShadowCaster,
        ));
    }
}

fn rise(
    time: Res<Time<Real>>,
    map: Res<WorldMap>,
    mut puffs: Query<(Entity, &mut Puff, &mut Transform)>,
    mut commands: Commands,
) {
    for (entity, mut puff, mut transform) in &mut puffs {
        puff.age += time.delta_secs().min(0.05);
        let share = puff.age / LASTS;
        if share >= 1.0 {
            commands.entity(entity).despawn();
            continue;
        }
        // There is some wind.
        let way = Vec3::new(0.35, 1.0, -0.15);
        transform.translation = to_world(puff.from + share * RISE * way, map.size());
        transform.scale = Vec3::splat(puff.size * (PI * share.sqrt()).sin().max(0.0));
    }
}

fn flicker(time: Res<Time<Real>>, mut flames: Query<(&Flame, &mut Transform)>) {
    for (flame, mut transform) in &mut flames {
        let now = 9.0 * time.elapsed_secs() + flame.phase;
        let height = flame.size * (1.0 + 0.25 * now.sin() + 0.12 * (2.3 * now).sin());
        transform.scale = Vec3::new(flame.size, height, flame.size);
    }
}
