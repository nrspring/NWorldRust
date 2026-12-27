//! Whether what is taken from the land gets to a city. Whatever does that, such as a mine, is
//! offline unless there is a way from its region to a city of the country that owns it. Roads,
//! paths and bridges make up such a way, no matter who has built them, and it ends at a roadblock.
//! A way that gets into a region has reached everything there, so it doesn't have to go on to the
//! city itself, and in the region of a city there is no need for a road.
//!
//! Buildings for military units don't take anything from the land, so they are never offline.
//!
//! What is offline has a spinning red triangle over it, as long as it isn't too far away.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use world_view_bevy::{
    Step,
    camera::Viewpoint,
    map::WorldMap,
    models::{Model, Shape},
    sight::{height_at, is_behind_land},
    widgets::WithTheMap,
};

use crate::{
    alert::{self, Alert},
    buildings::Structure,
    day::{Building, BuildingKind, Day, Road, RoadEnd},
    game::Game,
    ids::{BridgeId, BuildingId, CountryId},
    news::{Event, News},
    people::PeopleSigns,
    radial::Selected,
    signs::{self, Plate, Stem, free_bottom},
    subject::Subject,
    towns::Names,
};

/// How large a map pixel is in the window at least while there are signs, in window pixels. The
/// names of people are gone from about there on too.
const FAR: f32 = 3.5;

/// How far above the ground a sign is until the model below it is there, in map pixels.
const TOP: f32 = 1.0;

/// How far above the model the triangle is, in window pixels.
const ABOVE: f32 = 7.0;

pub struct SupplyPlugin;

impl Plugin for SupplyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Offline>()
            .add_systems(Startup, spawn_layer)
            .add_systems(
                Update,
                (
                    find_offline
                        .run_if(resource_exists_and_changed::<Game>)
                        .before(Step::Show),
                    show_signs
                        .run_if(resource_exists::<Viewpoint>)
                        .run_if(resource_exists::<WorldMap>)
                        .in_set(Names)
                        .in_set(Step::Show),
                ),
            );
    }
}

/// A place where pieces of roads meet. `RoadEnd` has it for a single region.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Joint {
    Middle(u16),
    /// The region with the lower number is first.
    Border(u16, u16),
    Bridge(BridgeId),
}

impl Joint {
    fn ends_of(road: &Road) -> [Self; 2] {
        let region = road.region;
        road.ends.map(|end| match end {
            RoadEnd::Middle => Self::Middle(region),
            RoadEnd::Border(beyond) => Self::Border(region.min(beyond), region.max(beyond)),
            RoadEnd::Bridge(id) => Self::Bridge(id),
        })
    }
}

/// The regions that a country can get something to its cities from. `is_blocked` tells which roads
/// don't count.
fn supplied(day: &Day, country: CountryId, is_blocked: fn(&Road) -> bool) -> HashSet<u16> {
    let mut meeting_at: HashMap<Joint, Vec<&Road>> = HashMap::new();
    for road in &day.roads {
        for joint in Joint::ends_of(road) {
            meeting_at.entry(joint).or_default().push(road);
        }
    }
    // The regions that somebody gets into there. Where a road goes on that is blocked, nobody gets
    // past it.
    let entered = |joint: Joint, roads: &[&Road]| {
        let mut regions = match joint {
            // Whoever is there has been in the region before.
            Joint::Middle(_) => vec![],
            Joint::Border(one, other) => vec![one, other],
            Joint::Bridge(id) => {
                let bridge = day.bridges.iter().find(|it| it.id == id);
                bridge.map_or(vec![], |it| it.regions.to_vec())
            }
        };
        regions.retain(|region| {
            let mut roads = roads.iter();
            !roads.any(|it| it.region == *region && is_blocked(it))
        });
        regions
    };

    let cities = day.cities.iter().filter(|it| it.country == country);
    let mut found: HashSet<u16> = cities.filter_map(|it| it.region).collect();
    let mut left: Vec<Joint> = found.iter().map(|it| Joint::Middle(*it)).collect();
    left.extend(meeting_at.iter().filter_map(|(joint, roads)| {
        let mut regions = entered(*joint, roads).into_iter();
        regions.any(|it| found.contains(&it)).then_some(*joint)
    }));
    while let Some(joint) = left.pop() {
        // Once is enough for each of them.
        let Some(roads) = meeting_at.remove(&joint) else {
            continue;
        };
        found.extend(entered(joint, &roads));
        for road in roads.into_iter().filter(|it| !is_blocked(it)) {
            found.insert(road.region);
            left.extend(Joint::ends_of(road));
        }
    }
    found
}

/// Says why a building of a kind is offline in a region, or would be, if that is so.
pub fn check_building(day: &Day, kind: BuildingKind, region: u16) -> Result<(), String> {
    match kind.is_military() {
        true => Ok(()),
        false => check(day, region),
    }
}

/// Says why nothing gets from a region to a city of the country that owns it, if that is so.
fn check(day: &Day, region: u16) -> Result<(), String> {
    let Some(owner) = day.owner_of(region) else {
        return Err("Nobody owns this region.".into());
    };
    if supplied(day, owner.id, |it| it.roadblock.is_some()).contains(&region) {
        return Ok(());
    }
    let name = &owner.name;
    Err(match supplied(day, owner.id, |_| false).contains(&region) {
        true => format!("A roadblock is on the way to the cities of {name}."),
        false => format!("No road or path leads from this region to a city of {name}."),
    })
}

/// All buildings that are offline.
fn cut_off(day: &Day) -> Vec<BuildingId> {
    let buildings = day.buildings.iter();
    let cut_off = buildings.filter(|it| check_building(day, it.kind, it.region).is_err());
    cut_off.map(|it| it.id).collect()
}

/// Adds to the news of a day which buildings have gone offline or come back. `before` is how
/// everything was until the player changed something.
pub fn report(before: &Day, day: &mut Day) {
    let [were_offline, are_offline] = [cut_off(before), cut_off(day)];
    for building in day.buildings.clone() {
        let Building {
            id, kind, region, ..
        } = building;
        let is_offline = are_offline.contains(&id);
        // It isn't news that a new one is offline. The dialog has said so.
        let is_new = before.building(id).is_none();
        if is_new || is_offline == were_offline.contains(&id) {
            continue;
        }
        let event = match is_offline {
            true => Event::BuildingOffline { kind },
            false => Event::BuildingOnline { kind },
        };
        let owner = day.owner_of(region).map(|it| it.id);
        let news = News::new(owner, event).about(id);
        day.newsreel.push(news.in_region(Some(region)));
    }
}

/// The buildings that are offline at the moment.
#[derive(Resource, Default)]
struct Offline(Vec<BuildingId>);

fn find_offline(game: Res<Game>, mut offline: ResMut<Offline>) {
    offline.0 = cut_off(game.day());
}

/// What all of these signs are in, with the way that they are drawn.
#[derive(Component)]
struct Layer(Handle<Alert>);

/// The place of a sign in the window, with the building that it is for.
#[derive(Component)]
pub struct Anchor(pub BuildingId);

/// In tests, nothing is drawn.
fn spawn_layer(alerts: Option<ResMut<Assets<Alert>>>, mut commands: Commands) {
    let alert = alerts.map(|mut it| it.add(Alert::default()));
    let layer = Layer(alert.unwrap_or_default());
    let name = Name::new("What is offline");
    commands.spawn((name, layer, WithTheMap, signs::layer(1)));
}

fn spawn_sign(layer: &mut ChildSpawnerCommands, id: BuildingId, alert: Handle<Alert>) {
    let stem = Node {
        flex_shrink: 0.0,
        width: px(1.5),
        // Up to the triangle itself.
        margin: UiRect::top(px(-alert::BELOW)),
        ..default()
    };
    let color = BackgroundColor(alert::RED.with_alpha(0.7));
    let anchor = (Anchor(id), signs::anchor());
    layer.spawn(anchor).with_children(|anchor| {
        anchor.spawn((Plate, alert::icon(alert)));
        anchor.spawn((Stem, stem, color, Pickable::IGNORE));
    });
}

/// Puts the signs over what is offline, and takes away the others.
fn show_signs(
    offline: Res<Offline>,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    selected: Res<Selected>,
    people: Res<PeopleSigns>,
    structures: Query<(&Structure, &Model, Option<&Shape>)>,
    layer: Single<(Entity, &Layer)>,
    mut anchors: Query<
        (
            Entity,
            &Anchor,
            &Children,
            &mut UiTransform,
            &mut Visibility,
        ),
        Without<Stem>,
    >,
    mut stems: Query<(&mut Node, &mut Visibility), With<Stem>>,
    mut commands: Commands,
) {
    for (anchor, Anchor(id), parts, mut transform, mut visibility) in &mut anchors {
        if !offline.0.contains(id) {
            commands.entity(anchor).despawn();
            continue;
        }
        // The labels around it say so too.
        let is_selected = selected.0 == Some(Subject::Building(*id));
        let model = structures.iter().find(|it| it.0.0 == *id && !is_selected);
        let place = model.and_then(|(_, model, shape)| {
            let top = shape.map_or(TOP, |it| it.max.y);
            let height = height_at(&map, model.place) + top;
            place_in_window(&viewpoint, &map, model.place.extend(height).xzy())
        });
        let Some(place) = place else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let lowest = place.y - ABOVE;
        let bottom = free_bottom(&people.0, place.x, lowest, alert::TRIANGLE);
        for part in parts {
            if let Ok((mut stem, mut visibility)) = stems.get_mut(*part) {
                if stem.height != px(place.y - bottom) {
                    stem.height = px(place.y - bottom);
                }
                // Right above the model, it is clear enough what it is for.
                visibility.set_if_neq(match bottom < lowest {
                    true => Visibility::Inherited,
                    false => Visibility::Hidden,
                });
            }
        }
        transform.set_if_neq(UiTransform::from_translation(Val2::px(place.x, place.y)));
        visibility.set_if_neq(Visibility::Inherited);
    }
    let (layer, Layer(alert)) = *layer;
    for id in &offline.0 {
        if !anchors.iter().any(|it| it.1.0 == *id) {
            let mut layer = commands.entity(layer);
            layer.with_children(|layer| spawn_sign(layer, *id, alert.clone()));
        }
    }
}

/// Where something is in the window, if it can be seen and isn't too far away for a sign.
fn place_in_window(viewpoint: &Viewpoint, map: &WorldMap, place: Vec3) -> Option<Vec2> {
    let is_seen = viewpoint.is_ahead(place)
        && viewpoint.scale_at(place) > FAR
        && !is_behind_land(map, viewpoint.eye(), place);
    is_seen.then(|| viewpoint.cursor_at(place))
}

#[cfg(test)]
mod tests {
    use world_view_bevy::roads::RoadKind;

    use super::*;
    use crate::{
        buildings::tests::building_app,
        colors::CountryColor,
        data_folder::tests::Folder,
        day::{
            Bridge, BuildingKind, Ground,
            tests::{GROUND, SPOT, founded},
        },
        founding::tests::day,
    };

    const NO_WAY: &str = "No road or path leads from this region to a city of Aldoria.";
    const BLOCKED: &str = "A roadblock is on the way to the cities of Aldoria.";

    fn build(day: &mut Day, region: u16, ends: [RoadEnd; 2]) -> Road {
        let road = Road::new(RoadKind::Path, region, ends);
        day.build_road(road, None).unwrap();
        road
    }

    /// Aldoria's city is in its own region, and region 5 is theirs too.
    fn claimed() -> (Day, u16) {
        let mut day = founded();
        day.claim_region(5).unwrap();
        (day, GROUND.region.unwrap())
    }

    #[test]
    fn a_road_has_to_lead_to_the_region_of_a_city() {
        let (mut day, home) = claimed();
        assert_eq!(check(&day, home), Ok(()));
        assert_eq!(check(&day, 5).unwrap_err(), NO_WAY);
        assert_eq!(check(&day, 8).unwrap_err(), "Nobody owns this region.");

        // It goes through a region that is nobody's.
        let [five, six] = [5, 6].map(RoadEnd::Border);
        build(&mut day, 5, [RoadEnd::Middle, six]);
        assert_eq!(check(&day, 5).unwrap_err(), NO_WAY);
        // This gets there, but there is a gap in between.
        let last = build(&mut day, 6, [RoadEnd::Middle, RoadEnd::Border(home)]);
        assert_eq!(check(&day, 5).unwrap_err(), NO_WAY);
        build(&mut day, 6, [RoadEnd::Middle, five]);
        assert_eq!(check(&day, 5), Ok(()));
        day.destroy_road(last).unwrap();
        assert_eq!(check(&day, 5).unwrap_err(), NO_WAY);
    }

    #[test]
    fn a_road_reaches_a_region_at_its_border() {
        // From either side, no matter whether it goes on there.
        let (day, home) = claimed();
        for (region, beyond) in [(5, home), (home, 5)] {
            let mut day = day.clone();
            let road = build(&mut day, region, [RoadEnd::Middle, RoadEnd::Border(beyond)]);
            assert_eq!(check(&day, 5), Ok(()));
            day.block_road(road, Some(SPOT)).unwrap();
            assert_eq!(check(&day, 5).unwrap_err(), BLOCKED);
        }
    }

    #[test]
    fn a_roadblock_closes_the_way() {
        let (mut day, home) = claimed();
        let roads = [(5, home), (home, 5)].map(|(region, beyond)| {
            let ends = [RoadEnd::Middle, RoadEnd::Border(beyond)];
            build(&mut day, region, ends)
        });
        assert_eq!(check(&day, 5), Ok(()));
        // It doesn't matter on which side of the border it is.
        for road in roads {
            let mut day = day.clone();
            day.block_road(road, Some(SPOT)).unwrap();
            assert_eq!(check(&day, 5).unwrap_err(), BLOCKED);
            let blocked = *day.roads.iter().find(|it| it.is_same(&road)).unwrap();
            day.block_road(blocked, None).unwrap();
            assert_eq!(check(&day, 5), Ok(()));
        }
        // Another road out of the region is as good.
        day.block_road(roads[0], Some(SPOT)).unwrap();
        build(&mut day, 5, [RoadEnd::Border(home), RoadEnd::Border(6)]);
        assert_eq!(check(&day, 5), Ok(()));
    }

    #[test]
    fn bridges_are_part_of_the_way() {
        let (mut day, home) = claimed();
        let bridge = Bridge {
            id: BridgeId::new(),
            x: 50.0,
            y: 40.0,
            ahead: [1.0, 0.0],
            width: 4.0,
            reach: 2.5,
            regions: [home, 5],
        };
        day.build_bridge(bridge).unwrap();
        // Without any road to it, it doesn't lead anywhere.
        assert_eq!(check(&day, 5).unwrap_err(), NO_WAY);
        let over = RoadEnd::Bridge(bridge.id);
        let road = build(&mut day, 5, [RoadEnd::Middle, over]);
        assert_eq!(check(&day, 5), Ok(()));
        let beyond = build(&mut day, home, [RoadEnd::Middle, over]);
        assert_eq!(check(&day, 5), Ok(()));
        for road in [road, beyond] {
            let mut day = day.clone();
            day.block_road(road, Some(SPOT)).unwrap();
            assert_eq!(check(&day, 5).unwrap_err(), BLOCKED);
        }
        day.destroy_bridge(bridge.id, &[]).unwrap();
        assert_eq!(check(&day, 5).unwrap_err(), NO_WAY);
    }

    #[test]
    fn only_cities_of_the_same_country_count() {
        let (mut day, home) = claimed();
        build(&mut day, 5, [RoadEnd::Middle, RoadEnd::Border(home)]);
        build(&mut day, home, [RoadEnd::Middle, RoadEnd::Border(5)]);
        // The region stays Aldoria's, but the city doesn't.
        day.found_country("Borduria", CountryColor::ALL[1]).unwrap();
        let (city, country) = (day.cities[0].id, day.player.unwrap());
        day.assign_city(city, country).unwrap();
        assert_eq!(check(&day, 5).unwrap_err(), NO_WAY);
        assert_eq!(check(&day, home), Ok(()));
        // With a city of their own there, they don't need a road.
        day.choose_country(day.countries[0].id).unwrap();
        let ground = Ground {
            region: Some(5),
            ..GROUND
        };
        day.found_city("Aldhaven", ground).unwrap();
        assert_eq!(check(&day, 5), Ok(()));
    }

    #[test]
    fn signs_say_what_is_offline() {
        let folder = Folder::new("offline");
        let mut app = building_app(&folder);
        let home = day(&app).cities[0].region.unwrap();
        let there = home + 1;
        let mut signs_after = |change: &dyn Fn(&mut Day) -> Result<(), String>| -> Vec<u16> {
            app.world_mut()
                .resource_mut::<Game>()
                .change(change)
                .unwrap();
            for _ in 0..3 {
                app.update();
            }
            let world = app.world_mut();
            let mut anchors = world.query::<&Anchor>();
            let signs: Vec<_> = anchors.iter(world).map(|it| it.0).collect();
            let day = world.resource::<Game>().day();
            let regions = signs.into_iter().filter_map(|it| day.building(it));
            regions.map(|it| it.region).collect()
        };
        let signs = signs_after(&|day| {
            // The player leads another country.
            day.choose_country(day.countries[0].id)?;
            day.build(BuildingKind::Sawmill, Vec2::new(30.0, 100.0), 3.0, home)?;
            day.build(BuildingKind::Quarry, Vec2::new(75.0, 100.0), 3.0, there)?;
            Ok(())
        });
        assert_eq!(signs, [there]);
        let signs = signs_after(&|day| {
            day.claim_region(there)?;
            build(day, home, [RoadEnd::Middle, RoadEnd::Border(there)]);
            build(day, there, [RoadEnd::Middle, RoadEnd::Border(home)]);
            // This one doesn't need any of that.
            day.build(BuildingKind::Barracks, Vec2::new(75.0, 40.0), 3.0, there)?;
            Ok(())
        });
        assert!(signs.is_empty());
        let signs = signs_after(&|day| day.block_road(day.roads[0], Some(SPOT)));
        assert_eq!(signs, [there]);
        let signs = signs_after(&|day| {
            let mut buildings = day.buildings.iter();
            let quarry = buildings.find(|it| it.kind == BuildingKind::Quarry);
            day.destroy_building(quarry.unwrap().id)
        });
        assert!(signs.is_empty());
    }
}
