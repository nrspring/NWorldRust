//! The cities of the saved game on the map, and the names over them.

use bevy::{prelude::*, text::LineBreak};
use world_view_bevy::{
    Step,
    camera::Viewpoint,
    cities,
    map::WorldMap,
    sight::{Sight, height_at, meet_between},
    widgets::{BRASS, INK, PAPER, bold},
};

use crate::{
    colors::CountryColor,
    flag::{Cloth, small_flag},
    game::Game,
    ids::CityId,
};

/// How far the line below a name goes up from the city, in window pixels.
const STEM: f32 = 22.0;

/// How high over the ground the line begins, in map pixels.
const LIFT: f32 = 0.6;

pub struct TownsPlugin;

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
                    show_names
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
}

fn spawn_towns(
    game: Res<Game>,
    map: Res<WorldMap>,
    towns: Query<&Town>,
    mut homeless: ResMut<Homeless>,
    mut commands: Commands,
) {
    let day = game.day();
    let mut without_room = Vec::new();
    for city in &day.cities {
        if towns.iter().any(|town| town.0 == city.id) {
            continue;
        }
        let owner = day.countries.iter().find(|it| it.id == city.country);
        let Some(on_map) = cities::City::new(&map, city.place(), city.seed, city.population) else {
            without_room.push(city.name.clone());
            continue;
        };
        let sign = NameSign {
            name: city.name.clone(),
            color: owner.map_or(CountryColor::numbered(9), |it| it.color),
        };
        commands.spawn((on_map, Town(city.id), sign));
    }
    if homeless.0 != without_room {
        homeless.0 = without_room;
    }
}

/// What all names are in. It fills the window, and is behind everything else that floats over the
/// map, but in front of the heights on the topographic map.
#[derive(Component)]
struct Layer;

/// The place of a name in the window, with the city that it belongs to. Its children are around
/// that.
#[derive(Component)]
struct Anchor(Entity);

#[derive(Component)]
struct Words;

fn spawn_layer(mut commands: Commands) {
    commands.spawn((
        Name::new("City names"),
        Layer,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            overflow: Overflow::clip(),
            ..default()
        },
        GlobalZIndex(-1),
        ZIndex(1),
        Pickable::IGNORE,
    ));
}

fn spawn_name(layer: &mut ChildSpawnerCommands, city: Entity, sign: &NameSign) {
    // It has no size, and what is in it is centered above it.
    let anchor = Node {
        position_type: PositionType::Absolute,
        width: px(0),
        height: px(0),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::End,
        ..default()
    };
    let plate = Node {
        flex_shrink: 0.0,
        align_items: AlignItems::Center,
        column_gap: px(7),
        padding: UiRect::axes(px(9), px(4)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    let stem = Node {
        flex_shrink: 0.0,
        width: px(1.5),
        height: px(STEM),
        ..default()
    };
    layer
        .spawn((
            Anchor(city),
            anchor,
            UiTransform::default(),
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .with_children(|anchor| {
            anchor
                .spawn((
                    plate,
                    BackgroundColor(INK.with_alpha(0.86)),
                    BorderColor::all(BRASS.with_alpha(0.45)),
                    BoxShadow::new(Color::BLACK.with_alpha(0.35), px(0), px(2), px(0), px(7)),
                    Pickable::IGNORE,
                ))
                .with_children(|plate| {
                    plate.spawn((small_flag(sign.color, 11.0), Pickable::IGNORE));
                    plate.spawn((
                        Words,
                        bold(sign.name.clone(), 13.0, PAPER),
                        TextLayout::linebreak(LineBreak::NoWrap),
                        Pickable::IGNORE,
                    ));
                });
            anchor.spawn((
                stem,
                BackgroundColor(BRASS.with_alpha(0.7)),
                Pickable::IGNORE,
            ));
        });
}

/// Puts the names where the cities are in the window.
fn show_names(
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    cities: Query<(Entity, &cities::City, &NameSign)>,
    signs: Query<&NameSign, Changed<NameSign>>,
    layer: Single<Entity, With<Layer>>,
    mut anchors: Query<(Entity, &Anchor, &mut UiTransform, &mut Visibility)>,
    children: Query<&Children>,
    mut words: Query<&mut Text, With<Words>>,
    mut cloths: Query<&mut Cloth>,
    mut commands: Commands,
) {
    let eye = viewpoint.eye();
    for (anchor, Anchor(city), mut transform, mut visibility) in &mut anchors {
        let Ok((_, on_map, _)) = cities.get(*city) else {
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
            }
        }
        let middle = on_map.middle();
        let place = middle.extend(height_at(&map, middle) + LIFT).xzy();
        let is_seen = viewpoint.is_ahead(place) && !is_hidden(&map, eye, place);
        visibility.set_if_neq(match is_seen {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
        if is_seen {
            let cursor = viewpoint.cursor_at(place);
            transform.set_if_neq(UiTransform::from_translation(Val2::px(cursor.x, cursor.y)));
        }
    }
    for (city, _, sign) in &cities {
        if !anchors.iter().any(|(_, anchor, ..)| anchor.0 == city) {
            commands
                .entity(*layer)
                .with_children(|layer| spawn_name(layer, city, sign));
        }
    }
}

/// Whether there is a mountain in front of a place.
fn is_hidden(map: &WorldMap, eye: Vec3, place: Vec3) -> bool {
    let sight = Sight {
        from: eye,
        direction: place - eye,
    };
    // One step for each map pixel is enough for mountains.
    let steps = sight.direction.xz().length().ceil().max(1.0);
    // The last bit of the way is over the roofs of the city.
    let end = 1.0 - (2.0 / sight.direction.length()).min(1.0);
    meet_between(map, sight, (0.0, end), steps as usize).is_some()
}

#[cfg(test)]
mod tests {
    use world_view_bevy::map::Relief;

    use super::*;
    use crate::{
        data_folder::tests::Folder,
        founding::tests::{app, map},
        game::tests::founded_game,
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
        assert_eq!(on_map.population, 100);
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

    #[test]
    fn mountains_hide_names() {
        let mut map = map();
        let pixels = map.elevations().len();
        let mut relief = Relief::flat(pixels);
        for (index, elevation) in relief.elevations.iter_mut().enumerate() {
            let from_ridge = (index as i32 % 200 - 50).abs();
            *elevation = (2000 - 200 * from_ridge).max(0) as i16;
        }
        map.set_land(vec![true; pixels], relief);
        let place = Vec3::new(20.0, LIFT, 70.0);
        assert!(is_hidden(&map, Vec3::new(80.0, 10.0, 70.0), place));
        assert!(!is_hidden(&map, Vec3::new(80.0, 60.0, 70.0), place));
        assert!(!is_hidden(&map, Vec3::new(22.0, 10.0, 70.0), place));
    }
}
