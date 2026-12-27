//! What there is to see in a battle: the region where it is, a lot larger than on the map of the
//! world, with everything that is built there, and the units of all sides. The units of an army
//! are there one by one, each with a figure and a name of its own.
//!
//! All of that is only a picture of the saved game. Nothing in here changes anything in it.

use std::f32::consts::PI;

use bevy::prelude::*;
use world_view_bevy::{
    Step,
    camera::{Shot, Viewpoint},
    cities,
    enlargement::Enlargement,
    figures::Pose,
    map::{self, WorldMap},
    markers::Markers,
    models::{MakesRoom, Model, Shape},
    region::RegionId,
    roads::Bridge,
    sight::is_behind_land,
    widgets::WithTheMap,
};

use crate::{
    alert,
    battle::ForBattle,
    battle_lines::{Field, Fighter, Formation, ways_out},
    buildings,
    colors::CountryColor,
    day::{Building, BuildingKind, City, Day},
    ground,
    meetings::Meeting,
    people::{self, PeopleSigns, color_of, figure_of},
    roads, shores,
    signs::{self, SignParts},
    towns::NameSign,
    units::{Info, Look, Means, Unit},
};

/// How far the view is tilted at first, as an angle from straight down. The player's side is in
/// front then, and the others behind it.
const TILT: f32 = 64.0 * PI / 180.0;

/// How much of the map is in view then from the upper to the lower edge, compared to how deep and
/// how wide the space is that everybody takes up. There is some more in front of and behind that,
/// and at least this much altogether, in map pixels.
const DEEP: f32 = 0.75;
const WIDE: f32 = 0.88;
const MORE: f32 = 14.0;
const CLOSEST: f32 = 36.0;

/// How far the middle of the window is on the way from those in front to those at the back. It is
/// at least this far behind those in front, compared to how much of the map is in view. Otherwise,
/// there would be a lot of empty space below them if everybody is in long rows.
const MIDDLE: f32 = 0.42;
const BEHIND: f32 = 0.27;

/// How large people and buildings are, compared to how they are on the map of the world.
const CLOSE_UP: f32 = 2.0;

/// How far from its place a building can end up, in map pixels, because it would be in the water
/// there.
const FARTHEST: i32 = 12;

pub struct BattleScenePlugin;

impl Plugin for BattleScenePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            show_names
                .in_set(people::Signs)
                .in_set(Step::Show)
                .run_if(any_with_component::<NameOf>)
                .run_if(resource_exists::<Viewpoint>)
                .run_if(resource_exists::<WorldMap>),
        );
    }
}

/// Marks the figure of a unit that is in a battle.
#[derive(Component)]
#[require(MakesRoom)]
pub struct Combatant;

/// The place of a name in the window, with the figure that has it.
#[derive(Component)]
struct NameOf(Entity);

/// A unit with its place in the battle.
struct Someone {
    /// What the sign over them says.
    sign: String,
    color: CountryColor,
    is_besieged: bool,
    look: Look,
    place: Vec2,
}

/// Everything that is there when a battle begins.
pub struct Scene {
    map: WorldMap,
    /// The saved game as it is on that map. Only what is in the region is on it.
    day: Day,
    everyone: Vec<Someone>,
    /// What the player sees first, and the direction that is up in the window then, as an angle
    /// clockwise from north.
    view: Shot,
    heading: f32,
}

/// The units of one side of a battle. Those who are in an army are there instead of it.
pub fn units_of<'a>(day: &'a Day, side: &[Unit]) -> Vec<Info<'a>> {
    let units = side.iter().flat_map(|unit| match unit {
        Unit::Army(id) => day.ranks(*id).collect(),
        _ => Vec::from_iter(day.unit(*unit)),
    });
    units.collect()
}

/// What the player sees at first, so that all of these places are in it.
fn view_of(places: &[Vec2], ahead: Vec2) -> Shot {
    let beside = ahead.perp();
    let ends = |way: Vec2| {
        let ways = places.iter().map(|it| it.dot(way));
        ways.fold((f32::MAX, f32::MIN), |(a, b), it| (a.min(it), b.max(it)))
    };
    let ((front, back), (left, right)) = (ends(ahead), ends(beside));
    let height = (DEEP * (back - front) + MORE).max(WIDE * (right - left));
    let height = height.max(CLOSEST);
    let middle = front + (MIDDLE * (back - front)).max(BEHIND * height);
    Shot {
        center: middle * ahead + left.midpoint(right) * beside,
        height,
    }
}

/// The middles of what nobody can stand on in a region, with how far each reaches from there
/// during a battle.
fn obstacles(day: &Day, map: &WorldMap, region: RegionId) -> Vec<(Vec2, f32)> {
    let region = region.raw();
    let buildings = day.buildings.iter().filter(|it| it.region == region);
    let buildings = buildings.map(|it| (it.place(), CLOSE_UP * buildings::reach(it.kind)));
    let cities = day.cities.iter().filter(|it| it.region == Some(region));
    let cities = cities.filter_map(|it| city_on(map, it));
    let cities = cities.map(|it| (it.middle(), it.reach()));
    buildings.chain(cities).collect()
}

/// The direction that somebody looks into, as an angle clockwise from north.
fn heading_to(way: Vec2) -> f32 {
    way.x.atan2(-way.y)
}

impl Scene {
    /// There is none if the map has no such region.
    pub fn new(day: &Day, world: &WorldMap, meeting: &Meeting) -> Option<Self> {
        let region = meeting.region;
        let places: Vec<Vec2> = meeting.sides.iter().map(|it| it.place).collect();
        let ways = ways_out(&places);
        let sides = meeting.sides.iter().map(|it| units_of(day, &it.units));
        let sides: Vec<_> = sides.collect();
        let fighters = sides.iter().map(|side| {
            let fighters = side.iter().map(|it| Fighter::new(day, it));
            fighters.collect()
        });
        let formation = Formation::new(ways.iter().copied().zip(fighters).collect());

        let smallest = Enlargement::new(world, region)?;
        let in_the_way = obstacles(day, world, region);
        let (enlargement, middles) = formation.find_room(world, smallest, &in_the_way);
        let map = enlargement.draw(world);
        let field_day = day_on(day, world, &map, &enlargement);
        let field = Field::new(&map, region, obstacles(&field_day, &map, region));
        let places = field.line_up(&formation, &middles);
        let ahead = -*ways.first()?;
        let all_places: Vec<Vec2> = places.iter().flatten().copied().flatten().collect();
        let view = view_of(&all_places, ahead);

        let mut everyone = Vec::new();
        for ((units, places), way) in sides.iter().zip(places).zip(&ways) {
            for (info, place) in units.iter().zip(places) {
                let Some(place) = place else {
                    continue;
                };
                // Nobody has given a name to most troops that says what they are.
                let sign = match info.unit {
                    Unit::Troop(_) => info.what.clone(),
                    _ => info.name.to_owned(),
                };
                everyone.push(Someone {
                    sign,
                    color: color_of(day, info),
                    is_besieged: info.is_besieged,
                    look: Look {
                        size: match info.means {
                            Means::Land | Means::Horse => CLOSE_UP * info.look.size,
                            Means::Water(_) => info.look.size,
                        },
                        heading: heading_to(-*way),
                        ..info.look
                    },
                    place,
                });
            }
        }
        Some(Self {
            view,
            heading: heading_to(ahead),
            day: field_day,
            everyone,
            map,
        })
    }

    /// Opens the map and puts everything on it. There can't be anything from another map anymore.
    pub fn open(self, world: &mut World) {
        let Self {
            map,
            day,
            everyone,
            view,
            heading,
        } = self;
        // A marker for a deposit would be the largest thing there.
        world.resource_mut::<Markers>().in_use = map.deposits().copied().collect();
        map::open(world, map);
        if let Some(mut viewpoint) = world.get_resource_mut::<Viewpoint>() {
            viewpoint.turn(heading, 0.0);
            viewpoint.fly_and_tilt_to(view, TILT);
        }

        for city in &day.cities {
            let map = world.resource::<WorldMap>();
            let Some(on_map) = city_on(map, city) else {
                continue;
            };
            let owner = day.country_by(city.country);
            let sign = NameSign {
                name: city.name.clone(),
                color: owner.map_or(CountryColor::numbered(9), |it| it.color),
                is_besieged: city.under_siege,
            };
            world.spawn((on_map, sign));
        }
        for building in &day.buildings {
            world.spawn(buildings::standing(building, &day, CLOSE_UP));
        }
        for bridge in &day.bridges {
            world.spawn(Bridge::new(bridge.crossing()));
        }
        for road in &day.roads {
            if let Some(on_map) = roads::on_map(road, &day) {
                world.spawn(on_map);
            }
        }

        let alert = world.run_system_cached(alert::material);
        let alert = alert.unwrap_or_default();
        let name = Name::new("Names in the battle");
        let layer = (name, ForBattle, WithTheMap, signs::layer(2));
        let layer = world.spawn(layer).id();
        for someone in everyone {
            let figure = figure_of(someone.look, someone.place, someone.color);
            let figure = world.spawn((Combatant, figure)).id();
            world.commands().entity(layer).with_children(|layer| {
                signs::spawn_sign(
                    layer,
                    (NameOf(figure), ZIndex::default()),
                    &someone.sign,
                    someone.color,
                    someone.is_besieged,
                    alert.clone(),
                );
            });
        }
        world.flush();
    }
}

fn city_on(map: &WorldMap, city: &City) -> Option<cities::City> {
    cities::City::new(map, city.place(), city.seed, city.population)
}

/// The saved game with only what is built in a region, where that is on the `map` of it.
fn day_on(day: &Day, world: &WorldMap, map: &WorldMap, enlargement: &Enlargement) -> Day {
    let mut day = day.clone();
    let region = enlargement.region.raw();
    day.cities.retain(|it| it.region == Some(region));
    for city in &mut day.cities {
        let place = enlargement.place(city.place());
        (city.x, city.y) = place.into();
    }
    day.buildings.retain_mut(|building| {
        let is_there = building.region == region;
        let place = is_there.then(|| building_place(building, world, map, enlargement));
        let place = place.flatten();
        if let Some(place) = place {
            (building.x, building.y) = place.into();
        }
        place.is_some()
    });
    let crossings: Vec<_> = day.bridges.iter().map(|it| it.crossing()).collect();
    let mut crossings = enlargement.bridges(map, &crossings).into_iter();
    day.bridges.retain_mut(|bridge| {
        let there = crossings.next().flatten();
        let there = there.filter(|_| bridge.regions.contains(&region));
        if let Some(crossing) = &there {
            *bridge = bridge.moved(crossing);
        }
        there.is_some()
    });
    day.roads.retain(|it| it.region == region);
    day
}

/// Where a building is on the map of its region.
fn building_place(
    building: &Building,
    world: &WorldMap,
    map: &WorldMap,
    enlargement: &Enlargement,
) -> Option<Vec2> {
    let place = enlargement.place(building.place());
    if building.kind == BuildingKind::Shipyard {
        return shores::places_near(map, place).next();
    }
    // Deposits aren't larger there than anywhere else.
    let mut deposits = world.deposits();
    let deposit = deposits.find(|it| buildings::stands_on(building, it));
    let place = deposit.map_or(place, |it| {
        let center = enlargement.place(it.center()).floor() + 0.5;
        center + building.place() - it.center()
    });
    let steps = -FARTHEST..=FARTHEST;
    let steps = steps
        .clone()
        .flat_map(|y| steps.clone().map(move |x| IVec2::new(x, y)));
    let mut places: Vec<_> = steps.map(IVec2::as_vec2).collect();
    places.sort_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
    let mut places = places.into_iter().map(|it| place + it);
    places.find(|it| ground::check(map, *it).is_ok())
}

/// Puts everybody's name over their head, those of the ones behind above those in front.
fn show_names(
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    figures: Query<(Entity, &Model, &Shape), With<Combatant>>,
    mut names: Query<(
        &NameOf,
        &Children,
        &mut UiTransform,
        &mut ZIndex,
        &mut Visibility,
    )>,
    mut parts: SignParts,
    mut taken: ResMut<PeopleSigns>,
) {
    let eye = viewpoint.eye();
    let mut seen = Vec::new();
    for (figure, model, shape) in &figures {
        let pose = Pose::new(model, shape, &viewpoint, &map);
        if viewpoint.is_ahead(pose.feet) && !is_behind_land(&map, eye, pose.head) {
            let [feet, head] = [pose.feet, pose.head].map(|it| viewpoint.cursor_at(it));
            let half = 0.7 * pose.breadth * viewpoint.scale_at(pose.feet);
            seen.push((figure, feet, head, half));
        }
    }
    seen.sort_by(|a, b| b.1.y.total_cmp(&a.1.y));
    // No name is in front of anybody.
    let covered = seen
        .iter()
        .map(|(_, feet, head, half)| Rect::new(head.x - half, head.y, head.x + half, feet.y));
    let mut covered: Vec<Rect> = covered.collect();
    let figures = covered.len();
    for (NameOf(figure), .., mut visibility) in &mut names {
        if !seen.iter().any(|it| it.0 == *figure) {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
    for (order, (figure, _, head, _)) in (0..).zip(&seen) {
        let name = names.iter_mut().find(|it| it.0.0 == *figure);
        if let Some((_, children, mut transform, mut depth, mut visibility)) = name
            && let Some(size) = parts.size(children)
        {
            // The lines of those further back don't go through the names of the others.
            depth.set_if_neq(ZIndex(-order));
            covered.push(parts.stand(children, *head, size, &covered));
            transform.set_if_neq(signs::at(*head));
            visibility.set_if_neq(Visibility::Inherited);
        }
    }
    covered.drain(..figures);
    if taken.0 != covered {
        taken.0 = covered;
    }
}

#[cfg(test)]
mod tests {
    use world_view_bevy::roads::{RoadKind, RoadPlans};

    use super::*;
    use crate::{
        day::{self, RoadEnd, tests::GROUND},
        founding::tests::map,
        ids::BuildingId,
        meetings::{
            meetings,
            tests::{HERE, met, met_with},
        },
        roads::tests as rivers,
    };

    #[test]
    fn armies_are_broken_up_into_their_units() {
        let (day, _) = met();
        let map = map();
        let meeting = &meetings(&day, &map)[0];
        let scene = Scene::new(&day, &map, meeting).unwrap();
        let signs: Vec<_> = scene.everyone.iter().map(|it| it.sign.as_str()).collect();
        let expected = [
            "Mara Voss",
            "1,000 militia",
            "100 light cavalry",
            "500 archers",
        ];
        assert_eq!(signs, expected);

        // The others are in the east, so everybody looks there, and they look back.
        let east = scene.everyone[3].place;
        for someone in &scene.everyone[..3] {
            assert!(someone.place.x < east.x);
            let way = Vec2::from_angle(someone.look.heading - PI / 2.0);
            assert!(way.x > 0.9, "{way}");
        }
        let way = Vec2::from_angle(scene.everyone[3].look.heading - PI / 2.0);
        assert!(way.x < -0.9, "{way}");
        for someone in &scene.everyone {
            let region = ground::any_region_at(&scene.map, someone.place);
            assert_eq!(region, Some(meeting.region));
        }
        // Everybody is in view.
        let farthest = scene
            .everyone
            .iter()
            .map(|it| it.place.distance(scene.view.center));
        assert!(farthest.fold(0.0, f32::max) < scene.view.height);
    }

    #[test]
    fn everybody_looks_at_the_middle_between_all_sides() {
        let (day, countries) = met_with(3);
        let map = map();
        let meeting = &meetings(&day, &map)[0];
        let scene = Scene::new(&day, &map, meeting).unwrap();
        // The leader and the two units of their army, and one from each of the others.
        let mut colors: Vec<_> = scene.everyone.iter().map(|it| it.color).collect();
        assert_eq!(colors.len(), 6);
        colors.dedup();
        assert_eq!(colors.len(), countries.len());
        let around = [1, 3, 4, 5].map(|it| &scene.everyone[it]);
        let middle = around.iter().map(|it| it.place).sum::<Vec2>() / 4.0;
        for someone in around {
            let way = Vec2::from_angle(someone.look.heading - PI / 2.0);
            let ahead = (middle - someone.place).normalize();
            assert!(way.dot(ahead) > 0.8, "{way} {ahead}");
        }
        for someone in &scene.everyone {
            assert!(someone.place.distance(scene.view.center) < scene.view.height);
        }
    }

    #[test]
    fn what_is_in_the_region_is_there_too() {
        let (mut day, _) = met();
        let region = HERE.unwrap();
        let spot = Vec2::new(60.0, 40.0);
        day.build(BuildingKind::Fort, spot, 1.0, region).unwrap();
        // That is somewhere else.
        let mut other = day.buildings[0];
        (other.id, other.region) = (BuildingId::new(), region + 1);
        day.buildings.push(other);

        let world = map();
        let enlargement = Enlargement::new(&world, RegionId::from_raw(region).unwrap()).unwrap();
        let map = enlargement.draw(&world);
        let there = day_on(&day, &world, &map, &enlargement);
        assert_eq!((there.cities.len(), there.buildings.len()), (1, 1));
        let place = enlargement.place(GROUND.place);
        assert!(there.cities[0].place().distance(place) < 0.1);
        let place = enlargement.place(spot);
        assert!(there.buildings[0].place().distance(place) < 0.1);
        assert!(city_on(&map, &there.cities[0]).is_some());
    }

    #[test]
    fn roads_still_lead_over_the_bridges() {
        let world = rivers::map();
        let (mut day, _) = met();
        // From north to south, there is a river between the first two regions.
        let crossing = RoadPlans::on(&world)
            .bridge_at(Vec2::new(50.0, 75.0), 3.0)
            .unwrap();
        let regions = [rivers::region(1), rivers::region(2)];
        let bridge = day::Bridge::new(&crossing, regions);
        let end = RoadEnd::Bridge(bridge.id);
        day.bridges.push(bridge);
        let ends = [RoadEnd::Middle, end];
        for region in regions {
            let road = day::Road::new(RoadKind::Path, region.raw(), ends);
            day.roads.push(road);
        }

        let enlargement = Enlargement::new(&world, regions[0]).unwrap();
        let map = enlargement.draw(&world);
        let there = day_on(&day, &world, &map, &enlargement);
        assert_eq!((there.bridges.len(), there.roads.len()), (1, 1));
        let bridge = &there.bridges[0];
        assert!(bridge.width > 4.0 * crossing.width);
        let place = enlargement.place(crossing.middle);
        assert!(bridge.crossing().middle.distance(place) < 3.0);
        assert!(roads::on_map(&there.roads[0], &there).is_some());
    }
}
