//! The cities of the saved game on the map, and the names over them.

use bevy::{prelude::*, time::Real};
use world_view_bevy::widgets::WithTheMap;
use world_view_bevy::{
    Step,
    camera::Viewpoint,
    cities,
    figures::{Figure, Pose},
    map::WorldMap,
    models::{Model, Shape},
    sight::{height_at, is_behind_land},
};

use crate::{
    alert::{self, Alert},
    colors::CountryColor,
    flag::Cloth,
    game::Game,
    ids::CityId,
    people::{self, PeopleSigns},
    radial::Selected,
    signs::{self, CutOffIcon, Gap, Plate, STEM, Stem, Words, free_bottom, show_cut_off},
    subject::Subject,
};

/// How quickly a name makes way for somebody. It closes about two thirds of the gap in one over
/// this many seconds.
const RISING: f32 = 12.0;

/// How high over the ground the line begins, in map pixels.
const LIFT: f32 = 0.6;

pub struct TownsPlugin;

/// When the names of cities are put where they belong.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Names;

impl Plugin for TownsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Homeless>()
            .add_systems(Startup, spawn_layer)
            .add_systems(
                Update,
                (
                    spawn_towns
                        .run_if(resource_exists_and_changed::<Game>)
                        .before(Step::Draw),
                    (show_names, make_way)
                        .chain()
                        .in_set(Names)
                        .after(people::Signs)
                        .run_if(resource_exists::<Viewpoint>)
                        .in_set(Step::Show),
                )
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

/// Marks a city on the map that is in the saved game.
#[derive(Component)]
pub struct Town(pub CityId);

/// The names of the cities that there is no room for, because the map isn't the same anymore.
#[derive(Resource, Default)]
pub struct Homeless(pub Vec<String>);

/// What it says over a city.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct NameSign {
    pub name: String,
    /// The color of its country.
    pub color: CountryColor,
    pub is_cut_off: bool,
}

fn spawn_towns(
    game: Res<Game>,
    map: Res<WorldMap>,
    mut towns: Query<(Entity, &Town, &mut cities::City, &mut NameSign)>,
    mut homeless: ResMut<Homeless>,
    mut commands: Commands,
) {
    let day = game.day();
    for (entity, Town(id), ..) in &towns {
        if day.city(*id).is_none() {
            commands.entity(entity).despawn();
        }
    }
    let mut without_room = Vec::new();
    for city in &day.cities {
        let owner = day.country_by(city.country);
        let sign = NameSign {
            name: city.name.clone(),
            color: owner.map_or(CountryColor::numbered(9), |it| it.color),
            is_cut_off: city.cut_off,
        };
        if let Some((_, _, mut on_map, mut before)) = towns.iter_mut().find(|it| it.1.0 == city.id)
        {
            before.set_if_neq(sign);
            if on_map.population != city.population {
                on_map.population = city.population;
            }
            continue;
        }
        let Some(on_map) = cities::City::new(&map, city.place(), city.seed, city.population) else {
            without_room.push(city.name.clone());
            continue;
        };
        commands.spawn((on_map, Town(city.id), sign));
    }
    if homeless.0 != without_room {
        homeless.0 = without_room;
    }
}

/// What all names of cities are in, with the way that triangles are drawn.
#[derive(Component)]
struct Layer(Handle<Alert>);

/// The place of a name in the window, with the city that it belongs to. Its children are around
/// that.
#[derive(Component)]
pub struct Anchor(pub Entity);

fn spawn_layer(alerts: Option<ResMut<Assets<Alert>>>, mut commands: Commands) {
    let layer = (Layer(alert::material(alerts)), signs::layer(1));
    commands.spawn((Name::new("City names"), WithTheMap, layer));
}

/// Where the people on the map are in the window: their feet and their heads.
fn find_people(
    viewpoint: &Viewpoint,
    map: &WorldMap,
    figures: Query<(&Model, &Shape, &Visibility), With<Figure>>,
) -> Vec<[Vec2; 2]> {
    let shown = figures.iter().filter(|it| *it.2 != Visibility::Hidden);
    let poses = shown.map(|(model, shape, _)| Pose::new(model, shape, viewpoint, map));
    poses
        .filter(|pose| viewpoint.is_ahead(pose.feet))
        .map(|pose| [pose.feet, pose.head].map(|it| viewpoint.cursor_at(it)))
        .collect()
}

/// Where these people and the names of units are in the window.
fn taken_by(people: &[[Vec2; 2]], names: &[Rect]) -> Vec<Rect> {
    let figures = people.iter().map(|[feet, head]| Rect {
        min: *head,
        max: Vec2::new(head.x, feet.y),
    });
    figures.chain(names.iter().copied()).collect()
}

/// How high a name is above a city that is at `foot` in the window, so that it isn't in front of
/// anything that is `taken`. `size` is how large the name is.
fn height_over(taken: &[Rect], foot: Vec2, size: Vec2) -> f32 {
    foot.y - free_bottom(taken, foot.x, foot.y - STEM, size)
}

/// How high the head of somebody is who stands right in front of the city, or 0 for nobody. The
/// line begins there, instead of going through them.
fn head_over(people: &[[Vec2; 2]], foot: Vec2) -> f32 {
    let in_front = people.iter().filter(|[feet, head]| {
        let is_beside = (head.x - foot.x).abs() > 0.3 * feet.distance(*head);
        !is_beside && feet.y > foot.y - STEM
    });
    in_front
        .map(|[_, head]| foot.y - head.y)
        .fold(0.0, f32::max)
}

/// Moves names up while somebody stands in front of their cities, and down again.
fn make_way(
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    time: Res<Time<Real>>,
    names: Res<PeopleSigns>,
    figures: Query<(&Model, &Shape, &Visibility), With<Figure>>,
    anchors: Query<(&Anchor, &Children)>,
    cities: Query<&cities::City>,
    plates: Query<&ComputedNode, With<Plate>>,
    mut stems: Query<&mut Node, With<Stem>>,
    mut gaps: Query<&mut Node, (With<Gap>, Without<Stem>)>,
) {
    let people = find_people(&viewpoint, &map, figures);
    let taken = taken_by(&people, &names.0);
    let share = 1.0 - (-RISING * time.delta_secs()).exp();
    for (Anchor(city), children) in &anchors {
        let part = |has: &dyn Fn(Entity) -> bool| children.iter().find(|it| has(*it));
        let plate = part(&|it| plates.contains(it)).and_then(|it| plates.get(it).ok());
        let stem = part(&|it| stems.contains(it));
        let gap = part(&|it| gaps.contains(it));
        let (Some(plate), Some(stem), Some(gap)) = (plate, stem, gap) else {
            continue;
        };
        let (Ok(mut stem), Ok(mut gap)) = (stems.get_mut(stem), gaps.get_mut(gap)) else {
            continue;
        };
        let (Val::Px(line), Val::Px(space), Ok(city)) =
            (stem.height, gap.height, cities.get(*city))
        else {
            continue;
        };
        let foot = viewpoint.cursor_at(foot_over(city, &map));
        let size = plate.size() * plate.inverse_scale_factor();
        let goal = height_over(&taken, foot, size);
        let height = line + space;
        let height = match (goal - height).abs() < 0.5 {
            true => goal,
            false => height.lerp(goal, share),
        };
        let head = head_over(&people, foot).min(height);
        for (node, wanted) in [(&mut stem, height - head), (&mut gap, head)] {
            if node.height != px(wanted) {
                node.height = px(wanted);
            }
        }
    }
}

/// The place that the line below a name begins at.
fn foot_over(city: &cities::City, map: &WorldMap) -> Vec3 {
    let middle = city.middle();
    middle.extend(height_at(map, middle) + LIFT).xzy()
}

/// Puts the names where the cities are in the window.
fn show_names(
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    selected: Res<Selected>,
    cities: Query<(Entity, &cities::City, &NameSign, Option<&Town>)>,
    signs: Query<&NameSign, Changed<NameSign>>,
    layer: Single<(Entity, &Layer)>,
    mut anchors: Query<(Entity, &Anchor, &mut UiTransform, &mut Visibility)>,
    children: Query<&Children>,
    mut words: Query<&mut Text, With<Words>>,
    mut cloths: Query<&mut Cloth>,
    mut icons: Query<&mut Node, With<CutOffIcon>>,
    mut commands: Commands,
) {
    let eye = viewpoint.eye();
    for (anchor, Anchor(city), mut transform, mut visibility) in &mut anchors {
        let Ok((_, on_map, _, town)) = cities.get(*city) else {
            commands.entity(anchor).despawn();
            continue;
        };
        if let Ok(sign) = signs.get(*city) {
            for part in children.iter_descendants(anchor) {
                if let Ok(mut words) = words.get_mut(part) {
                    words.0.clone_from(&sign.name);
                }
                if let Ok(mut cloth) = cloths.get_mut(part) {
                    cloth.set_if_neq(Cloth(sign.color));
                }
                if let Ok(mut icon) = icons.get_mut(part) {
                    show_cut_off(&mut icon, sign.is_cut_off);
                }
            }
        }
        let place = foot_over(on_map, &map);
        let is_seen = viewpoint.is_ahead(place) && !is_behind_land(&map, eye, place);
        // The labels around a city have its name too.
        let subject = town.map(|it| Subject::City(it.0));
        let is_selected = subject.is_some() && selected.0 == subject;
        visibility.set_if_neq(match is_seen && !is_selected {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
        if is_seen {
            let cursor = viewpoint.cursor_at(place);
            transform.set_if_neq(UiTransform::from_translation(Val2::px(cursor.x, cursor.y)));
        }
    }
    let (layer, Layer(alert)) = *layer;
    for (city, _, sign, _) in &cities {
        if !anchors.iter().any(|(_, anchor, ..)| anchor.0 == city) {
            commands.entity(layer).with_children(|layer| {
                let NameSign {
                    name,
                    color,
                    is_cut_off,
                } = sign;
                let anchor = Anchor(city);
                signs::spawn_sign(layer, anchor, name, *color, *is_cut_off, alert.clone());
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data_folder::tests::Folder,
        founding::tests::{app, map},
        game::tests::founded_game,
        signs::SPACE,
    };

    #[test]
    fn saved_cities_are_on_the_map_with_their_names() {
        let folder = Folder::new("towns");
        let game = founded_game(&folder);
        let mut app = app(&folder);
        let world = app.world_mut();
        let mut towns = world.query::<(Entity, &Town, &cities::City, &NameSign)>();
        let (city, town, on_map, sign) = towns.single(world).unwrap();
        assert_eq!(town.0, game.day().cities[0].id);
        assert_eq!(on_map.population, 10_000);
        assert_eq!(sign.name, "Port Aldor");
        assert!(world.resource::<Homeless>().0.is_empty());

        let middle = on_map.middle();
        let mut anchors = world.query::<(&UiTransform, &Visibility)>();
        let mut anchors = anchors
            .iter(world)
            .filter(|(it, _)| it.translation != Val2::ZERO);
        let (transform, visibility) = anchors.next().unwrap();
        let viewpoint = world.resource::<Viewpoint>();
        let height = height_at(&map(), middle) + LIFT;
        let expected = viewpoint.cursor_at(middle.extend(height).xzy());
        assert_eq!(transform.translation, Val2::px(expected.x, expected.y));
        assert_eq!(*visibility, Visibility::Inherited);

        // The name goes with the city.
        world.entity_mut(city).despawn();
        app.update();
        app.update();
        let world = app.world_mut();
        assert_eq!(world.query::<&Anchor>().iter(world).count(), 0);
    }

    #[test]
    fn names_make_way_for_people() {
        let foot = Vec2::new(100.0, 200.0);
        let name = Vec2::new(80.0, 24.0);
        let heights = |x: f32, feet: f32| {
            let person = [Vec2::new(x, feet), Vec2::new(x, feet - 46.0)];
            (
                height_over(&taken_by(&[person], &[]), foot, name),
                head_over(&[person], foot),
            )
        };
        assert_eq!(height_over(&[], foot, name), STEM);
        // Somebody's name is where the city's would be.
        let taken = Rect::new(80.0, 150.0, 150.0, 175.0);
        assert_eq!(
            height_over(&taken_by(&[], &[taken]), foot, name),
            50.0 + SPACE
        );
        assert_eq!(head_over(&[], foot), 0.0);
        // In the city, a bit in front of it, and only in front of the name.
        assert_eq!(heights(105.0, 200.0), (46.0 + SPACE, 46.0));
        assert_eq!(heights(105.0, 215.0), (31.0 + SPACE, 31.0));
        assert_eq!(heights(130.0, 200.0), (46.0 + SPACE, 0.0));
        // Next to it, below it and behind it.
        for (x, feet) in [(170.0, 200.0), (100.0, 250.0), (100.0, 150.0)] {
            assert_eq!(heights(x, feet), (STEM, 0.0));
        }
    }

    #[test]
    fn says_which_cities_have_no_room() {
        let folder = Folder::new("homeless");
        let mut game = founded_game(&folder);
        game.change(|day| {
            // Somebody has replaced the map, and now there is sea.
            day.cities[0].x = 180.0;
            Ok(())
        })
        .unwrap();
        let mut app = app(&folder);
        assert_eq!(app.world().resource::<Homeless>().0, ["Port Aldor"]);
        let world = app.world_mut();
        assert_eq!(world.query::<&Town>().iter(world).count(), 0);
    }
}
