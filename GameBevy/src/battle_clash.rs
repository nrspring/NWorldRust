//! What there is to see when a unit attacks another one. Those who are close to each other clash:
//! the attackers run at the others, and there is dust where they meet. Muskets and cannons shoot,
//! with a lot of smoke. When that is over, a bubble says for a short time how it went.
//!
//! All of that is only a picture. The attack itself has already happened and is saved by then, but
//! the figures and the signs only show what came of it at the end.

use std::f32::consts::{PI, TAU};

use bevy::{prelude::*, text::LineBreak, time::Real};
use world_view_bevy::{
    Step,
    camera::{Viewpoint, to_world},
    figures::Pose,
    map::WorldMap,
    models::{Model, Shape},
    sight::height_at,
    widgets::{BRASS, INK, MUTED, PAPER, WARNING, bold, shadow, text},
};

use crate::{
    ammunition::CREW,
    battle::ForBattle,
    battle_combat::Weapon,
    battle_forts::GIRTH,
    battle_turns::{Turns, Warrior},
    cards::column,
    colors::CountryColor,
    dialogs::grouped,
    flag::small_flag,
    footer, header, ids,
    news::counted,
    signs::{self, SPACE},
    walks::{Walk, Walks},
};

/// How long a clash and a volley take, in seconds.
const CLASH: f32 = 1.9;
const VOLLEY: f32 = 1.9;

/// When they strike in a clash, in seconds after its beginning. They run there before that, and go
/// back after it.
const STRIKES: [f32; 4] = [0.45, 0.75, 1.05, 1.35];

/// How close the attackers come to the others, and how far everybody moves with each strike, in
/// map pixels.
const CLOSEST: f32 = 1.5;
const SWING: f32 = 0.4;

/// How high above the ground those on the walls of a fort are, in map pixels.
const WALL: f32 = 1.3;

/// How many muskets and cannons there are to see for a volley, from the smallest to the largest
/// unit, and how much later than the first one the last one shoots, in seconds.
const MUSKETS: [f32; 2] = [10.0, 32.0];
const CANNONS: [f32; 2] = [3.0, 12.0];
const SPREAD: f32 = 0.55;

/// How many of the cannons of a ship there are to see at most.
const BROADSIDE: f32 = 24.0;

/// How long a bullet is, in map pixels, and how thick it is compared to that.
const BULLET: f32 = 0.6;
const THICKNESS: f32 = 0.08;

/// How large a cannon ball is, in map pixels. All of this is larger than it would be.
const BALL: f32 = 0.13;

/// How long a cloud of dust or of smoke stays, in seconds, and how large one of dust gets, in map
/// pixels.
const DUST: f32 = 0.6;
const SMOKE: f32 = 1.2;
const CLOUD: f32 = 0.6;

/// How a shot looks.
struct Flight {
    /// How long it takes, in seconds.
    lasts: f32,
    /// How high it goes for each map pixel of its way.
    height: f32,
    /// How large the smoke is where it comes from, and the dust where it hits, in map pixels.
    smoke: f32,
    dust: f32,
}

fn flight(weapon: Weapon) -> Flight {
    match weapon {
        Weapon::Musket => Flight {
            lasts: 0.16,
            height: 0.0,
            smoke: 0.34,
            dust: 0.18,
        },
        Weapon::Cannon => Flight {
            lasts: 0.7,
            height: 0.1,
            smoke: 0.85,
            dust: 0.8,
        },
    }
}

/// How long the bubble stays, and how long it takes to show up and to go away, in seconds.
const STAYS: f32 = 4.5;
const POP: f32 = 0.18;

pub struct BattleClashPlugin;

impl Plugin for BattleClashPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                (play, fly, drift)
                    .chain()
                    .after(Walks)
                    .after(Step::Navigate)
                    .before(Step::Draw),
                place_bubbles.in_set(Step::Show),
            )
                .run_if(resource_exists::<Turns>)
                .run_if(resource_exists::<Viewpoint>)
                .run_if(resource_exists::<WorldMap>),
        );
    }
}

/// One of the two units.
#[derive(Clone, Debug)]
pub struct Party {
    pub figure: Entity,
    /// What it was called before the attack, for example "500 light artillery".
    pub name: String,
    pub color: CountryColor,
    pub killed: u32,
    pub left: u32,
    /// What it has shot with, if it has.
    pub shoots: Option<Weapon>,
    /// How many cannons it has, if it doesn't have as many as it can use.
    pub cannons: Option<u32>,
    /// How many cannons it has fired at somebody who doesn't shoot back at once. That is so as soon
    /// as there is a ship.
    pub fires: Option<u32>,
    /// For a ship, `killed` and `left` are about its hull.
    pub is_ship: bool,
}

/// An attack that is shown. The first one attacks the other.
#[derive(Component, Debug)]
#[require(ForBattle, Passing)]
pub struct Clash {
    pub parties: [Party; 2],
    /// 1 is the usual speed.
    pub speed: f32,
    /// What the footer says after it.
    pub report: Option<String>,
    /// Those that begin at the same place wait for each other.
    number: Option<u32>,
    age: f32,
}

impl Clash {
    pub fn new(parties: [Party; 2], speed: f32, report: Option<String>) -> Self {
        Self {
            parties,
            speed,
            report,
            number: None,
            age: 0.0,
        }
    }

    /// Shows it as soon as it can.
    pub fn begin(self, commands: &mut Commands) {
        for party in &self.parties {
            commands.entity(party.figure).insert(Fighting);
        }
        commands.spawn(self);
    }

    fn is_volley(&self) -> bool {
        self.parties.iter().any(|it| it.shoots.is_some())
    }

    fn length(&self) -> f32 {
        if self.is_volley() { VOLLEY } else { CLASH }
    }

    fn has(&self, figure: Entity) -> bool {
        self.parties.iter().any(|it| it.figure == figure)
    }
}

/// Marks the figure of somebody who is in a clash. Until that is over, they look as before it.
#[derive(Component)]
pub struct Fighting;

/// Marks everything that is only there for a moment because of an attack.
#[derive(Component, Default)]
pub struct Passing;

/// How far somebody is on their way to the others at a time in a clash, from 0 to 1.
fn advance(age: f32) -> f32 {
    let smooth = |it: f32| {
        let it = it.clamp(0.0, 1.0);
        it * it * (3.0 - 2.0 * it)
    };
    let last = STRIKES[STRIKES.len() - 1] + 0.1;
    smooth(age / STRIKES[0]) * (1.0 - smooth((age - last) / (CLASH - last)))
}

/// How far they are in the middle of a strike, from 0 to 1.
fn swing(age: f32) -> f32 {
    let strikes = STRIKES.iter().map(|it| 1.0 - (age - it).abs() / 0.12);
    strikes.fold(0.0, f32::max)
}

/// From 0 to 1.
fn random() -> f32 {
    ids::random() as f32 / u32::MAX as f32
}

/// Somewhere around the middle, up to 1 away from it.
fn somewhere() -> Vec2 {
    random().sqrt() * Vec2::from_angle(TAU * random())
}

fn on_ground(map: &WorldMap, place: Vec2) -> Vec3 {
    Vec3::new(place.x, height_at(map, place), place.y)
}

/// A bullet or a cannon ball.
#[derive(Component)]
#[require(ForBattle, Passing)]
struct Missile {
    from: Vec3,
    to: Vec3,
    /// How high it goes in the middle of its way, and how large it is.
    height: f32,
    size: f32,
    /// How long it takes. The `age` is below 0 while it still waits.
    lasts: f32,
    age: f32,
    speed: f32,
}

impl Missile {
    fn at(&self, share: f32) -> Vec3 {
        self.from.lerp(self.to, share) + 4.0 * self.height * share * (1.0 - share) * Vec3::Y
    }
}

/// A cloud of dust or smoke.
#[derive(Component)]
#[require(ForBattle, Passing)]
struct Cloud {
    place: Vec3,
    size: f32,
    /// How long it stays. The `age` is below 0 while it isn't there yet.
    lasts: f32,
    age: f32,
    speed: f32,
}

type Look = (Handle<Mesh>, Handle<StandardMaterial>);

/// The meshes and materials for all of that. They are made for the first attack.
#[derive(Clone)]
struct Looks {
    bullet: Look,
    ball: Look,
    dust: Look,
    smoke: Look,
}

impl Looks {
    fn new(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) -> Self {
        let mut material = |color: Color, alpha_mode: AlphaMode| {
            materials.add(StandardMaterial {
                base_color: color,
                alpha_mode,
                unlit: true,
                ..default()
            })
        };
        let bullet = material(Color::srgb(1.0, 0.86, 0.5), AlphaMode::Opaque);
        let ball = material(Color::srgb(0.07, 0.07, 0.08), AlphaMode::Opaque);
        let dust = material(Color::srgba(0.8, 0.7, 0.53, 0.5), AlphaMode::Blend);
        let smoke = material(Color::srgba(0.93, 0.93, 0.92, 0.34), AlphaMode::Blend);
        let sphere = meshes.add(Sphere::new(1.0));
        Self {
            bullet: (meshes.add(Cuboid::new(THICKNESS, 1.0, THICKNESS)), bullet),
            ball: (sphere.clone(), ball),
            dust: (sphere.clone(), dust),
            smoke: (sphere, smoke),
        }
    }

    fn spawn_cloud(&self, commands: &mut Commands, is_smoke: bool, cloud: Cloud) {
        let look = if is_smoke { &self.smoke } else { &self.dust };
        let (mesh, material) = look.clone();
        let hidden = Transform::from_scale(Vec3::ZERO);
        commands.spawn((cloud, Mesh3d(mesh), MeshMaterial3d(material), hidden));
    }

    /// A single shot, with the smoke where it comes from and the dust where it hits. The figures
    /// around it are so many times as large as usual.
    fn spawn_shot(
        &self,
        commands: &mut Commands,
        weapon: Weapon,
        [from, to]: [Vec3; 2],
        size: f32,
        speed: f32,
    ) {
        let Flight {
            lasts,
            height,
            smoke,
            dust,
        } = flight(weapon);
        let waits = SPREAD * random();
        let (look, own_size) = match weapon {
            Weapon::Musket => (&self.bullet, BULLET),
            Weapon::Cannon => (&self.ball, BALL),
        };
        let missile = Missile {
            from,
            to,
            height: height * from.distance(to),
            size: own_size * size,
            lasts,
            age: -waits,
            speed,
        };
        let (mesh, material) = look.clone();
        let hidden = Transform::from_scale(Vec3::ZERO);
        commands.spawn((missile, Mesh3d(mesh), MeshMaterial3d(material), hidden));
        let cloud = |place: Vec3, size: f32, lasts: f32, waits: f32| Cloud {
            place,
            size: size * (0.7 + 0.6 * random()),
            lasts,
            age: -waits,
            speed,
        };
        let ahead = (to - from).normalize_or(Vec3::X);
        let muzzle = from + 0.6 * smoke * size * ahead;
        self.spawn_cloud(commands, true, cloud(muzzle, smoke * size, SMOKE, waits));
        self.spawn_cloud(commands, false, cloud(to, dust * size, DUST, waits + lasts));
    }
}

/// Goes on with every attack that is shown, one after the other for each unit.
fn play(
    time: Res<Time<Real>>,
    map: Res<WorldMap>,
    viewpoint: Res<Viewpoint>,
    mut clashes: Query<(Entity, &mut Clash)>,
    mut figures: Query<(
        &Warrior,
        &mut Model,
        Option<&Shape>,
        &mut Visibility,
        Has<Walk>,
    )>,
    bubbles: Query<(Entity, &Bubble)>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    mut looks: Local<Option<Looks>>,
    mut last: Local<u32>,
    mut turns: ResMut<Turns>,
    mut commands: Commands,
) {
    if clashes.is_empty() {
        return;
    }
    if looks.is_none()
        && let (Some(mut meshes), Some(mut materials)) = (meshes, materials)
    {
        *looks = Some(Looks::new(&mut meshes, &mut materials));
    }
    for (_, mut clash) in &mut clashes {
        if clash.number.is_none() {
            *last += 1;
            clash.number = Some(*last);
        }
    }
    let mut order: Vec<_> = clashes.iter().map(|it| (it.1.number, it.0)).collect();
    order.sort();
    let mut busy: Vec<Entity> = Vec::new();
    for (index, (_, entity)) in order.iter().enumerate() {
        let Ok((_, mut clash)) = clashes.get_mut(*entity) else {
            continue;
        };
        let pair = [0, 1].map(|it| clash.parties[it].figure);
        let Ok([mut own, mut other]) = figures.get_many_mut(pair) else {
            commands.entity(*entity).despawn();
            continue;
        };
        // Riders may still be on their way.
        let has_to_wait = pair.iter().any(|it| busy.contains(it)) || own.4 || other.4;
        busy.extend(pair);
        if has_to_wait {
            continue;
        }
        let places = [own.0.place, other.0.place];
        let way = places[1] - places[0];
        let ahead = way.normalize_or(Vec2::X);
        let before = clash.age;
        clash.age += time.delta_secs().min(0.05) * clash.speed;
        let age = clash.age;
        let begins = before == 0.0 && age > 0.0;
        if begins {
            // They look at each other. Those behind earthworks can't turn these around.
            for (it, way) in [(&mut own, ahead), (&mut other, -ahead)] {
                if !it.0.is_entrenched && it.0.hold.is_none() && it.0.craft.is_none() {
                    it.1.heading = way.x.atan2(-way.y);
                }
            }
        }
        if clash.is_volley() {
            let sizes = [&own, &other].map(|it| {
                it.2.map_or(1.0, |shape| {
                    Pose::new(&it.1, shape, &viewpoint, &map).growth
                })
            });
            for (number, party) in clash.parties.iter().enumerate() {
                let looks = looks.as_ref().filter(|_| begins);
                let Some((looks, weapon)) = looks.zip(party.shoots) else {
                    continue;
                };
                let pair = [&own.0, &other.0];
                let [from, to] = [number, 1 - number].map(|it| {
                    // Everybody around the walls of a fort shoots, and those at the front are hit.
                    let side = if it == 0 { ahead } else { -ahead };
                    places[it] + 0.7 * pair[it].girth() * side
                });
                let [wide, high] = match pair[number].hold {
                    Some(_) => [GIRTH, WALL],
                    None => [0.7 * sizes[number], 0.7 * sizes[number]],
                };
                let hit = match pair[1 - number].hold {
                    Some(_) => [0.5 * GIRTH, 0.5 * WALL],
                    None => [0.9 * sizes[number], 0.14 * sizes[number]],
                };
                let people = party.left + party.killed;
                let (count, [least, most]) = match weapon {
                    Weapon::Musket => ((people as f32).sqrt(), MUSKETS),
                    Weapon::Cannon if let Some(fires) = party.fires => {
                        (fires as f32, [1.0, BROADSIDE])
                    }
                    Weapon::Cannon => {
                        let most = people as f32 / CREW as f32;
                        let count = party.cannons.map_or(most, |it| most.min(it as f32));
                        (count, CANNONS)
                    }
                };
                for _ in 0..count.clamp(least, most) as usize {
                    let size = sizes[number];
                    let way = [
                        on_ground(&map, from + wide * somewhere()) + high * Vec3::Y,
                        on_ground(&map, to + hit[0] * somewhere()) + hit[1] * Vec3::Y,
                    ];
                    looks.spawn_shot(&mut commands, weapon, way, size, clash.speed);
                }
            }
        } else {
            // They only get to the walls of a fort.
            let closest = CLOSEST + other.0.girth();
            let far = (way.length() - closest).max(0.0);
            let bump = SWING * swing(age);
            own.1.place = places[0] + (far * advance(age) + bump) * ahead;
            other.1.place = match other.0.is_entrenched || other.0.hold.is_some() {
                true => places[1],
                false => places[1] - bump * ahead,
            };
            let struck = STRIKES.iter().any(|it| before < *it && *it <= age);
            if let Some(looks) = looks.as_ref().filter(|_| struck) {
                let middle = places[1] - (closest - 0.5 * CLOSEST) * ahead;
                for _ in 0..8 {
                    let place = on_ground(&map, middle + 0.9 * somewhere());
                    let cloud = Cloud {
                        place,
                        size: CLOUD * (0.6 + 0.6 * random()),
                        lasts: DUST,
                        age: 0.0,
                        speed: clash.speed,
                    };
                    looks.spawn_cloud(&mut commands, false, cloud);
                }
            }
        }
        if age < clash.length() {
            continue;
        }

        (own.1.place, other.1.place) = (places[0], places[1]);
        for (number, it) in [&mut own, &mut other].into_iter().enumerate() {
            let figure = pair[number];
            let mut later = order[index + 1..].iter();
            if later.any(|it| clashes.get(it.1).is_ok_and(|it| it.1.has(figure))) {
                continue;
            }
            commands.entity(figure).remove::<Fighting>();
            if it.0.is_out() && it.0.hold.is_none() && it.0.craft.is_none() {
                it.3.set_if_neq(Visibility::Hidden);
            }
        }
        let Ok((_, mut clash)) = clashes.get_mut(*entity) else {
            continue;
        };
        if let Some(report) = clash.report.take() {
            turns.tell(report);
        }
        // There is only one bubble for each unit.
        for (bubble, Bubble { figures, .. }) in &bubbles {
            if figures.iter().any(|it| pair.contains(it)) {
                commands.entity(bubble).despawn();
            }
        }
        let middle = (places[0] + places[1]) / 2.0;
        spawn_bubble(&mut commands, &clash, on_ground(&map, middle));
        commands.entity(*entity).despawn();
    }
}

fn fly(
    time: Res<Time<Real>>,
    map: Res<WorldMap>,
    mut missiles: Query<(Entity, &mut Missile, &mut Transform)>,
    mut commands: Commands,
) {
    for (entity, mut missile, mut transform) in &mut missiles {
        missile.age += time.delta_secs().min(0.05) * missile.speed;
        if missile.age < 0.0 {
            continue;
        }
        let share = missile.age / missile.lasts;
        if share > 1.0 {
            commands.entity(entity).despawn();
            continue;
        }
        let way = missile.at(share) - missile.at(share - 0.02);
        *transform = Transform {
            translation: to_world(missile.at(share), map.size()),
            rotation: Quat::from_rotation_arc(Vec3::Y, way.normalize_or(Vec3::Y)),
            scale: Vec3::splat(missile.size),
        };
    }
}

fn drift(
    time: Res<Time<Real>>,
    map: Res<WorldMap>,
    mut clouds: Query<(Entity, &mut Cloud, &mut Transform)>,
    mut commands: Commands,
) {
    for (entity, mut cloud, mut transform) in &mut clouds {
        cloud.age += time.delta_secs().min(0.05) * cloud.speed;
        let share = cloud.age / cloud.lasts;
        if share < 0.0 {
            continue;
        }
        if share >= 1.0 {
            commands.entity(entity).despawn();
            continue;
        }
        let place = cloud.place + (0.2 + 0.7 * share) * cloud.size * Vec3::Y;
        transform.translation = to_world(place, map.size());
        transform.scale = Vec3::splat(cloud.size * (PI * share.sqrt()).sin().max(0.0));
    }
}

/// Says how an attack went.
#[derive(Component)]
#[require(ForBattle, Passing)]
struct Bubble {
    place: Vec3,
    figures: [Entity; 2],
    age: f32,
    stays: f32,
}

/// The box in it.
#[derive(Component)]
struct Plate;

fn spawn_bubble(commands: &mut Commands, clash: &Clash, place: Vec3) {
    let bubble = Bubble {
        place,
        figures: [0, 1].map(|it| clash.parties[it].figure),
        age: 0.0,
        stays: STAYS / clash.speed,
    };
    let plate = Node {
        position_type: PositionType::Absolute,
        padding: UiRect::axes(px(14), px(9)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(12)),
        ..column(5.0)
    };
    let look = (
        BackgroundColor(INK.with_alpha(0.96)),
        BorderColor::all(BRASS),
        shadow(),
        UiTransform::from_scale(Vec2::ZERO),
        Pickable::IGNORE,
    );
    let row = Node {
        align_items: AlignItems::Center,
        column_gap: px(8),
        ..default()
    };
    let line = || (TextLayout::linebreak(LineBreak::NoWrap), Pickable::IGNORE);
    commands
        .spawn((bubble, signs::layer(5)))
        .with_children(|layer| {
            layer.spawn((Plate, plate, look)).with_children(|plate| {
                for party in &clash.parties {
                    plate
                        .spawn((row.clone(), Pickable::IGNORE))
                        .with_children(|row| {
                            row.spawn((small_flag(party.color, 12.0), Pickable::IGNORE));
                            row.spawn((bold(&party.name, 14.0, PAPER), line()));
                            let [killed, left] = result_of(party);
                            let color = if party.killed > 0 { WARNING } else { MUTED };
                            row.spawn((bold(killed, 14.0, color), line()));
                            row.spawn((text(left, 13.0, MUTED), line()));
                        });
                }
            });
        });
}

/// How many a unit has lost, and how many are left, in words.
fn result_of(party: &Party) -> [String; 2] {
    if let Some(cannons) = party.fires {
        let fires = format!("fires {}", counted(cannons as usize, "cannon"));
        return [String::new(), fires];
    }
    if party.is_ship {
        let damage = match party.killed {
            0 => "no damage".into(),
            damage => format!("\u{2212}{damage}"),
        };
        let left = match party.left {
            0 => "sinks".into(),
            left => format!("{left} of its hull left"),
        };
        return [damage, left];
    }
    let killed = match party.killed {
        0 => "no losses".into(),
        killed => format!("\u{2212}{}", grouped(killed.into())),
    };
    let left = match party.left {
        0 => "nobody left".into(),
        left => format!("{} left", grouped(left.into())),
    };
    [killed, left]
}

/// Keeps the bubbles where the attack was, and takes them away after a while.
fn place_bubbles(
    time: Res<Time<Real>>,
    viewpoint: Res<Viewpoint>,
    mut bubbles: Query<(Entity, &mut Bubble, &ComputedNode, &Children)>,
    mut plates: Query<(&ComputedNode, &mut UiTransform), With<Plate>>,
    mut commands: Commands,
) {
    for (entity, mut bubble, layer, children) in &mut bubbles {
        bubble.age += time.delta_secs().min(0.05);
        if bubble.age > bubble.stays {
            commands.entity(entity).despawn();
            continue;
        }
        let Some(Ok((node, mut transform))) = children.first().map(|it| plates.get_mut(*it)) else {
            continue;
        };
        let size = node.size() * node.inverse_scale_factor();
        let window = layer.size() * layer.inverse_scale_factor();
        // In the first frame, nobody knows how large it is.
        if size.min_element() <= 0.0 || !viewpoint.is_ahead(bubble.place) {
            transform.set_if_neq(UiTransform::from_scale(Vec2::ZERO));
            continue;
        }
        // It is below their feet, because their names are above them.
        let feet = viewpoint.cursor_at(bubble.place);
        let corner = feet + Vec2::new(-size.x / 2.0, 22.0);
        let least = Vec2::new(SPACE, header::HEIGHT + SPACE);
        let most = window - size - Vec2::new(SPACE, footer::HEIGHT + SPACE);
        let corner = corner.min(most).max(least);
        let time_left = bubble.stays - bubble.age;
        let scale = (bubble.age.min(time_left) / POP).clamp(0.0, 1.0);
        transform.set_if_neq(UiTransform {
            translation: Val2::px(corner.x, corner.y),
            scale: Vec2::splat(scale),
            ..default()
        });
    }
}

/// Takes away everything that is still shown about attacks. Whoever was in one is where they
/// belong again as soon as somebody puts them there.
pub fn stop(commands: &mut Commands, passing: &Query<Entity, With<Passing>>) {
    for entity in passing {
        commands.entity(entity).despawn();
    }
}

#[cfg(test)]
pub mod tests {
    use std::time::Duration;

    use super::*;
    use crate::{
        battle_turns::tests::{begun, fight_at, find},
        data_folder::tests::Folder,
        dialogs::tests::words_in,
    };

    /// Lets this much time pass, in seconds.
    pub fn wait(app: &mut App, seconds: f32) {
        for _ in 0..(seconds / 0.04).ceil() as usize {
            let mut time = app.world_mut().resource_mut::<Time<Real>>();
            time.advance_by(Duration::from_millis(40));
            app.update();
        }
        let mut time = app.world_mut().resource_mut::<Time<Real>>();
        time.advance_by(Duration::ZERO);
    }

    fn count<T: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query::<&T>().iter(world).count()
    }

    #[test]
    fn a_clash_ends_with_a_bubble_that_goes_away() {
        let folder = Folder::new("battle-clash");
        let mut app = begun(&folder);
        let [militia, gunners] =
            ["1,000 militia", "500 light artillery"].map(|it| find(&mut app, it).0);
        fight_at(&mut app, ["1,000 militia", "500 light artillery"], 3.0);
        assert_eq!(
            (count::<Clash>(&mut app), count::<Fighting>(&mut app)),
            (1, 2)
        );
        let place = |app: &App, it: Entity| app.world().get::<Model>(it).unwrap().place;
        let from = place(&app, militia);
        wait(&mut app, 0.6);
        let there = place(&app, gunners);
        assert!(place(&app, militia).distance(there) < from.distance(there) - 0.8);
        assert_eq!(count::<Bubble>(&mut app), 0);

        wait(&mut app, CLASH - 0.4);
        assert_eq!(
            (count::<Clash>(&mut app), count::<Fighting>(&mut app)),
            (0, 0)
        );
        assert_eq!(place(&app, militia), from);
        let world = app.world_mut();
        let mut bubbles = world.query_filtered::<Entity, With<Bubble>>();
        let bubble = bubbles.single(world).unwrap();
        let words = words_in(&mut app, bubble);
        // Their names are those from before it.
        assert!(words.iter().any(|it| it == "1,000 militia"), "{words:?}");
        assert!(words.iter().any(|it| it.ends_with("left")), "{words:?}");
        wait(&mut app, STAYS);
        assert_eq!(count::<Bubble>(&mut app), 0);
    }

    #[test]
    fn it_says_how_many_are_left() {
        let party = |killed, left| Party {
            cannons: None,
            fires: None,
            is_ship: false,
            figure: Entity::PLACEHOLDER,
            name: "500 light artillery".into(),
            color: CountryColor::numbered(0),
            killed,
            left,
            shoots: None,
        };
        assert_eq!(result_of(&party(1_200, 300)), ["\u{2212}1,200", "300 left"]);
        assert_eq!(result_of(&party(0, 500)), ["no losses", "500 left"]);
        assert_eq!(result_of(&party(500, 0)), ["\u{2212}500", "nobody left"]);
    }

    #[test]
    fn cannon_balls_come_down_on_the_others() {
        let missile = |weapon| Missile {
            from: Vec3::ZERO,
            to: 10.0 * Vec3::X,
            height: 10.0 * flight(weapon).height,
            size: 1.0,
            lasts: 1.0,
            age: 0.0,
            speed: 1.0,
        };
        let ball = missile(Weapon::Cannon);
        assert_eq!((ball.at(0.0), ball.at(1.0)), (ball.from, ball.to));
        assert_eq!(ball.at(0.5).y, 1.0);
        // Bullets fly straight.
        assert_eq!(missile(Weapon::Musket).at(0.5).y, 0.0);
        for weapon in [Weapon::Musket, Weapon::Cannon] {
            // The last ones hit before the bubble is there.
            assert!(SPREAD + flight(weapon).lasts < VOLLEY);
        }
    }
}
