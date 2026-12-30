//! The names of regions on the map. They lie where there is the most room for them, away from the
//! borders of the region and from cities. When a region is too small in the window for its name, it
//! isn't there, so that there are only ever a few of them. It also makes way for whatever the player
//! has written on the map (`map_labels.rs`).

use std::collections::HashMap;

use bevy::{prelude::*, text::LineBreak, time::Real};
use world_view_bevy::{
    Step as Phase,
    camera::Viewpoint,
    map::{MapChanged, WorldMap},
    region::{RegionId, RegionKind},
    sight::{height_at, is_behind_land},
    widgets::{PAPER, WithTheMap, bold},
};

use crate::{
    founding::{Founding, Step},
    game::Game,
    map_labels::{self, Shown},
    signs,
};

/// How large the letters are, in window pixels.
const FONT: f32 = 16.0;

/// The names of land and sea have different colors.
const ON_LAND: Color = PAPER;
const AT_SEA: Color = Color::srgb(0.72, 0.87, 0.97);

/// How long it takes a name to appear or to disappear, in seconds.
const FADING: f32 = 0.2;

/// Names are long and not high, so what is next to them matters less if it is above or below. This
/// is how much a distance to the side counts, compared to that.
const ASIDE: f32 = 0.5;

/// How many places in a region are tried, and how many on its border are looked at for that.
const TRIES: usize = 400;
const BORDERS: usize = 800;

pub struct RegionLabelsPlugin;

impl Plugin for RegionLabelsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RegionLabels>()
            .init_resource::<Spots>()
            .add_systems(Startup, spawn_layer)
            .add_systems(
                Update,
                (follow_naming, find_spots, show_labels)
                    .chain()
                    .in_set(Phase::Show)
                    .after(map_labels::Labels)
                    .run_if(resource_exists::<Viewpoint>)
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

/// Whether the names are on the map. They are while the player gives names to regions, and that
/// can't be changed then. After that, they are gone until the player wants to see them again.
#[derive(Resource)]
pub struct RegionLabels {
    pub are_shown: bool,
    /// Whether the player is giving names to regions.
    pub is_locked: bool,
}

impl Default for RegionLabels {
    fn default() -> Self {
        Self {
            are_shown: true,
            is_locked: false,
        }
    }
}

/// Where a name is on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    place: Vec2,
    /// How wide the room for it is, in map pixels.
    width: f32,
}

/// The places of all names, with the regions and cities that they are for.
#[derive(Resource, Default)]
struct Spots {
    regions: Vec<RegionId>,
    cities: Vec<Vec2>,
    found: HashMap<u16, Spot>,
}

/// What all names are in. It is behind everything else over the map.
#[derive(Component)]
struct Layer;

/// The name of a region, with how much of it can be seen, from 0 to 1.
#[derive(Component)]
struct Label {
    region: u16,
    strength: f32,
}

fn spawn_layer(mut commands: Commands) {
    let layer = (Layer, WithTheMap, signs::layer(-2));
    commands.spawn((Name::new("Names of regions"), layer));
}

/// Turns the names on when the player begins to give names to regions, and off at the end.
fn follow_naming(founding: Res<Founding>, mut labels: ResMut<RegionLabels>) {
    let is_naming = founding.step == Some(Step::Names);
    if labels.is_locked != is_naming {
        *labels = RegionLabels {
            are_shown: is_naming,
            is_locked: is_naming,
        };
    }
}

/// Finds the places again when there are other names, cities or borders.
fn find_spots(
    game: Option<Res<Game>>,
    map: Res<WorldMap>,
    mut changes: MessageReader<MapChanged>,
    mut spots: ResMut<Spots>,
) {
    let has_changed = changes.read().count() > 0;
    let Some(game) = game else {
        return;
    };
    if !has_changed && !game.is_changed() {
        return;
    }
    let day = game.day();
    let regions = day.region_names.iter();
    let regions: Vec<_> = regions
        .filter_map(|it| RegionId::from_raw(it.region))
        .collect();
    let cities: Vec<_> = day.cities.iter().map(|it| it.place()).collect();
    if has_changed || spots.regions != regions || spots.cities != cities {
        let found = spots_on(&map, &regions, &cities);
        *spots = Spots {
            regions,
            cities,
            found,
        };
    }
}

/// The best place for a name in each of these regions, if it is on the map.
fn spots_on(map: &WorldMap, regions: &[RegionId], cities: &[Vec2]) -> HashMap<u16, Spot> {
    if regions.is_empty() {
        return HashMap::new();
    }
    // All pixels of each region, and those of them that are on its border.
    let mut pixels: HashMap<RegionId, [Vec<Vec2>; 2]> = HashMap::new();
    for region in regions {
        pixels.insert(*region, default());
    }
    let ids = map.regions().ids();
    let width = map.area().width() as usize;
    let mut start = 0;
    for run in ids.chunk_by(PartialEq::eq) {
        let region = run[0];
        if let Some([all, border]) = pixels.get_mut(&region) {
            for index in start..start + run.len() {
                let (x, y) = (index % width, index / width);
                let place = Vec2::new(x as f32, y as f32) + 0.5;
                all.push(place);
                // The edge of the map is a border too.
                let is_inside = x > 0
                    && x + 1 < width
                    && y > 0
                    && [index - 1, index + 1, index - width, index + width]
                        .into_iter()
                        .all(|it| ids.get(it) == Some(&region));
                if !is_inside {
                    border.push(place);
                }
            }
        }
        start += run.len();
    }
    let some = |places: &[Vec2], most: usize| -> Vec<Vec2> {
        let step = places.len().div_ceil(most).max(1);
        places.iter().copied().step_by(step).collect()
    };
    let spots = pixels.into_iter().filter_map(|(region, [all, border])| {
        let mut around = some(&border, BORDERS);
        around.extend(cities);
        let room = |place: Vec2| {
            let distances = around.iter().map(|it| {
                let way = *it - place;
                Vec2::new(ASIDE * way.x, way.y).length()
            });
            distances.fold(f32::INFINITY, f32::min)
        };
        let places = some(&all, TRIES).into_iter().map(|it| (it, room(it)));
        let (place, room) = places.max_by(|a, b| a.1.total_cmp(&b.1))?;
        let width = 2.0 * room / ASIDE;
        Some((region.raw(), Spot { place, width }))
    });
    spots.collect()
}

/// Puts the names where they belong in the window.
fn show_labels(
    game: Option<Res<Game>>,
    view: Res<RegionLabels>,
    (viewpoint, map): (Res<Viewpoint>, Res<WorldMap>),
    spots: Res<Spots>,
    time: Res<Time<Real>>,
    layer: Single<Entity, With<Layer>>,
    others: Query<&Shown>,
    mut labels: Query<(
        Entity,
        &mut Label,
        &mut Text,
        &mut TextColor,
        &mut TextShadow,
        &mut UiTransform,
        &mut Visibility,
        &ComputedNode,
    )>,
    mut commands: Commands,
) {
    let day = game.as_ref().map(|it| it.day());
    let is_wanted = view.are_shown;
    let change = time.delta_secs() / FADING;
    for (
        entity,
        mut label,
        mut words,
        mut color,
        mut shadow,
        mut transform,
        mut visibility,
        node,
    ) in &mut labels
    {
        let name = day.and_then(|it| it.region_name(label.region));
        let spot = spots.found.get(&label.region);
        let (Some(name), Some(spot)) = (name, spot) else {
            commands.entity(entity).despawn();
            continue;
        };
        if words.0 != name {
            words.0 = name.into();
        }
        let place = spot.place.extend(height_at(&map, spot.place)).xzy();
        let is_seen = viewpoint.is_ahead(place) && !is_behind_land(&map, viewpoint.eye(), place);
        let size = node.size() * node.inverse_scale_factor();
        let length = size.x;
        // In the first frame, it isn't known yet how long it is.
        let has_room = is_seen && length > 0.0 && length <= spot.width * viewpoint.scale_at(place);
        let corner = is_seen.then(|| (viewpoint.cursor_at(place) - size / 2.0).round());
        let is_free = corner.is_some_and(|corner| {
            let area = Rect::from_corners(corner, corner + size);
            let mut taken = others.iter().filter_map(|it| it.area);
            taken.all(|it| it.intersect(area).is_empty())
        });
        let change = if is_wanted && has_room && is_free {
            change
        } else {
            -change
        };
        label.strength = match is_seen {
            true => (label.strength + change).clamp(0.0, 1.0),
            false => 0.0,
        };
        visibility.set_if_neq(match label.strength > 0.0 {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
        if let Some(corner) = corner {
            let around = Val2::px(corner.x, corner.y);
            transform.set_if_neq(UiTransform::from_translation(around));
        }
        color.set_if_neq(TextColor(color_of(label.region).with_alpha(label.strength)));
        let dark = Color::BLACK.with_alpha(0.8 * label.strength);
        if shadow.color != dark {
            shadow.color = dark;
        }
    }
    for region in spots.found.keys() {
        let name = day.and_then(|it| it.region_name(*region));
        let is_there = labels.iter().any(|it| it.1.region == *region);
        if let Some(name) = name.filter(|_| !is_there) {
            commands.entity(*layer).with_children(|layer| {
                spawn_label(layer, *region, name);
            });
        }
    }
}

fn color_of(region: u16) -> Color {
    let kind = RegionId::from_raw(region).map(|it| it.kind());
    match kind {
        Some(RegionKind::DeepWater | RegionKind::ShallowWater) => AT_SEA,
        _ => ON_LAND,
    }
}

fn spawn_label(layer: &mut ChildSpawnerCommands, region: u16, name: &str) {
    let label = Label {
        region,
        strength: 0.0,
    };
    layer.spawn((
        label,
        bold(name, FONT, color_of(region).with_alpha(0.0)),
        TextLayout::linebreak(LineBreak::NoWrap),
        TextShadow {
            offset: Vec2::splat(1.5),
            color: Color::NONE,
        },
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        UiTransform::default(),
        Visibility::Hidden,
        Pickable::IGNORE,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data_folder::tests::Folder,
        day::LabelSize,
        founding::tests::{app, map},
        game::tests::founded_game,
        ground,
        map_labels::tests::add_labels,
    };

    #[test]
    fn names_are_where_there_is_room() {
        let map = map();
        // The land goes from 0 to 100, and from 0 to 150.
        let region = ground::any_region_at(&map, Vec2::new(50.0, 70.0)).unwrap();
        let spot = |cities: &[Vec2]| spots_on(&map, &[region], cities)[&region.raw()];
        let free = spot(&[]);
        assert!((free.place.x - 50.0).abs() < 15.0, "{free:?}");
        assert!(free.width > 80.0 && free.width <= 101.0, "{free:?}");
        let city = free.place;
        let other = spot(&[city]);
        assert!(other.place.distance(city) > 20.0, "{other:?}");
        assert_eq!(ground::any_region_at(&map, other.place), Some(region));
        // It could be from another map.
        let unknown = RegionId::new(RegionKind::Land, 999);
        assert!(spots_on(&map, &[unknown], &[]).is_empty());
    }

    #[test]
    fn the_player_can_hide_names() {
        let folder = Folder::new("hidden-region-labels");
        drop(founded_game(&folder));
        let mut app = app(&folder);
        app.add_plugins(RegionLabelsPlugin);
        app.world_mut().run_system_cached(spawn_layer).unwrap();
        let region = ground::any_region_at(&map(), Vec2::new(50.0, 70.0)).unwrap();
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| day.name_region(region.raw(), "Tux"))
            .unwrap();
        app.update();
        app.update();
        let mut is_visible = |are_shown: Option<bool>, step: Option<Step>| {
            let world = app.world_mut();
            if let Some(are_shown) = are_shown {
                world.resource_mut::<RegionLabels>().are_shown = are_shown;
            }
            world.resource_mut::<Founding>().step = step;
            // Nothing has a size in tests, and time stands still.
            let mut nodes = world.query_filtered::<&mut ComputedNode, With<Label>>();
            nodes.single_mut(world).unwrap().size = Vec2::new(20.0, 10.0);
            let mut time = world.resource_mut::<Time<Real>>();
            time.advance_by(std::time::Duration::from_secs(1));
            app.update();
            let world = app.world_mut();
            let mut labels = world.query_filtered::<&Visibility, With<Label>>();
            *labels.single(world).unwrap() != Visibility::Hidden
        };
        assert!(is_visible(Some(true), None));
        assert!(!is_visible(Some(false), None));
        // They are there while the player gives names to regions, and gone after that.
        assert!(is_visible(None, Some(Step::Names)));
        assert!(is_visible(None, Some(Step::Names)));
        assert!(!is_visible(None, None));
        assert!(is_visible(Some(true), None));
    }

    #[test]
    fn names_make_way_for_labels() {
        let folder = Folder::new("region-labels-make-way");
        drop(founded_game(&folder));
        let mut app = app(&folder);
        app.add_plugins(RegionLabelsPlugin);
        app.world_mut().run_system_cached(spawn_layer).unwrap();
        add_labels(&mut app);
        let region = ground::any_region_at(&map(), Vec2::new(50.0, 70.0)).unwrap();
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| day.name_region(region.raw(), "Tux"))
            .unwrap();
        app.update();
        let place = app.world().resource::<Spots>().found[&region.raw()].place;
        for (way, expected) in [(40.0, true), (0.0, false)] {
            let mut game = app.world_mut().resource_mut::<Game>();
            game.change(|day| {
                day.labels.clear();
                let place = place + way * Vec2::Y;
                day.write_label(None, "Road", place.into(), LabelSize::Large)
            })
            .unwrap();
            for _ in 0..4 {
                app.update();
                // Nothing has a size in tests, and time stands still.
                let world = app.world_mut();
                let mut nodes =
                    world.query_filtered::<&mut ComputedNode, Or<(With<Label>, With<Shown>)>>();
                for mut node in nodes.iter_mut(world) {
                    node.size = Vec2::new(20.0, 10.0);
                }
                let mut time = world.resource_mut::<Time<Real>>();
                time.advance_by(std::time::Duration::from_secs(1));
            }
            app.update();
            let world = app.world_mut();
            let mut names = world.query_filtered::<&Visibility, With<Label>>();
            let is_visible = *names.single(world).unwrap() != Visibility::Hidden;
            assert_eq!(is_visible, expected);
        }
    }

    #[test]
    fn names_come_and_go_with_the_saved_game() {
        let folder = Folder::new("region-labels");
        drop(founded_game(&folder));
        let mut app = app(&folder);
        app.add_plugins(RegionLabelsPlugin);
        // It is too late for what happens at the start.
        app.world_mut().run_system_cached(spawn_layer).unwrap();
        app.update();
        let region = ground::any_region_at(&map(), Vec2::new(50.0, 70.0)).unwrap();
        let mut names = |name: &str| {
            let mut game = app.world_mut().resource_mut::<Game>();
            game.change(|day| day.name_region(region.raw(), name))
                .unwrap();
            app.update();
            app.update();
            let world = app.world_mut();
            let mut labels = world.query_filtered::<&Text, With<Label>>();
            let labels = labels.iter(world).map(|it| it.0.clone());
            labels.collect::<Vec<_>>()
        };
        assert_eq!(names("Tux Valley"), ["Tux Valley"]);
        assert_eq!(names("Fox Valley"), ["Fox Valley"]);
        assert!(names("").is_empty());
    }
}
