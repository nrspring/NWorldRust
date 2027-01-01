//! What there is to see in a battle: the region where it is, a lot larger than on the map of the
//! world, with everything that is built there, and the units of all sides. The units of an army
//! are there one by one, each with a figure and a name of its own.
//!
//! Those who are in a fort are there too, but nobody can see them. The fort itself is the one that
//! fights.
//!
//! If the battle is at sea, whatever stands on the shores around it is there too. A fort that
//! fights against the ships stands right at the water.
//!
//! All of that is only a picture of the saved game. Nothing in here changes anything in it.

use std::f32::consts::PI;

use bevy::prelude::*;
use world_view_bevy::{
    Step,
    camera::{FIELD_OF_VIEW, Shot, Viewpoint},
    cities,
    enlargement::Enlargement,
    figures::{Figure, Pose},
    map::{self, WorldMap},
    markers::Markers,
    models::{MakesRoom, Model, Shape, TeamColor},
    region::RegionId,
    roads::Bridge,
    sight::is_behind_land,
    widgets::WithTheMap,
};

use crate::{
    alert::{self, Alert},
    battle::ForBattle,
    battle_forts::GIRTH,
    battle_lines::{Field, Fighter, Formation, ways_out},
    battle_turns::{Warrior, garrison_of},
    buildings, coast,
    coast::Coast,
    colors::CountryColor,
    day::{Building, BuildingKind, City, Day},
    ground, header,
    ids::BuildingId,
    meetings::{self, Meeting},
    people::{self, PeopleSigns, color_of, figure_of},
    roads, shores,
    signs::{self, Plate, SPACE, SignMoves, SignParts, Stem},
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

/// How much more is in view because of what is on the shores: in steps like this, and at most so
/// many of them.
const WIDER: f32 = 1.08;
const MOST_STEPS: i32 = 8;

/// Where everybody in the battle has to be in the window then, and where what is on the shores
/// should be: how far from the middle to the sides, below it and above it at most, compared to half
/// of the height of the window. There is some space for names above that.
const FIGHTERS_IN: [f32; 3] = [1.5, 0.84, 0.7];
const OTHERS_IN: [f32; 3] = [1.4, 0.8, 0.45];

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

/// How much further away from where it should be the middle of the battlefield can be than the
/// closest place for that, if there is a fort, in map pixels.
const NEAR: f32 = 4.0;

/// How far apart the places are that are tried for a fort on a shore, in map pixels.
const SHORE_STEP: f32 = 0.5;

/// How many places are tried for a city on a shore.
const TRIES: u8 = 5;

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

/// Marks the figure of a unit that is in a battle, or that is on a shore next to it.
#[derive(Component)]
#[require(MakesRoom)]
pub struct Combatant;

/// The place of a name in the window, with the figure that has it.
#[derive(Component)]
pub struct NameOf(pub Entity);

/// What all names are in, with the way that triangles are drawn.
#[derive(Component)]
pub struct Names(Handle<Alert>);

/// Adds somebody who has split off from others. Their figure looks like the one of those.
pub fn add_part(
    commands: &mut Commands,
    (layer, Names(alert)): (Entity, &Names),
    look: (Model, TeamColor),
    color: CountryColor,
    warrior: Warrior,
) -> Entity {
    let sign = warrior.name.clone();
    let figure = commands.spawn((Combatant, Figure, look, warrior)).id();
    commands.entity(layer).with_children(|layer| {
        let marker = (NameOf(figure), ZIndex::default());
        signs::spawn_sign(layer, marker, &sign, color, false, alert.clone());
    });
    figure
}

/// What a unit is called in a battle. Nobody has given a name to most troops that says what they
/// are.
pub fn sign_of(info: &Info) -> String {
    match info.unit {
        Unit::Troop(_) => info.what.clone(),
        _ => info.name.to_owned(),
    }
}

/// A unit with its place on the map.
struct Someone {
    /// What the sign over them says.
    sign: String,
    color: CountryColor,
    is_cut_off: bool,
    look: Look,
    place: Vec2,
    /// How they take part. Those on the shores only watch.
    warrior: Option<Warrior>,
}

impl Someone {
    fn new(day: &Day, info: &Info, place: Vec2, heading: f32) -> Self {
        let size = match info.means {
            Means::Land | Means::Horse => CLOSE_UP * info.look.size,
            Means::Water(_) => info.look.size,
        };
        Self {
            sign: sign_of(info),
            color: color_of(day, info),
            is_cut_off: info.is_cut_off,
            look: Look {
                size,
                heading,
                ..info.look
            },
            place,
            warrior: None,
        }
    }
}

/// A fort that takes part, with the color of those inside.
struct Stronghold {
    id: BuildingId,
    warrior: Warrior,
    color: CountryColor,
}

/// Everything that is there when a battle begins.
pub struct Scene {
    map: WorldMap,
    /// The saved game as it is on that map. There is nothing in it that isn't on the map.
    day: Day,
    /// The colors of the buildings, in the same order. The city that makes somebody the owner of
    /// a region doesn't have to be on the map.
    colors: Vec<TeamColor>,
    everyone: Vec<Someone>,
    /// The forts with a garrison, in the battle.
    forts: Vec<Stronghold>,
    /// What the player sees first, and the direction that is up in the window then, as an angle
    /// clockwise from north.
    view: Shot,
    heading: f32,
    pub enlargement: Enlargement,
}

/// The units of one side of a battle. Those who are in an army are there instead of it.
pub fn units_of<'a>(day: &'a Day, side: &[Unit]) -> Vec<Info<'a>> {
    let units = side.iter().flat_map(|unit| match unit {
        Unit::Army(id) => day.ranks(*id).collect(),
        _ => Vec::from_iter(day.unit(*unit)),
    });
    units.collect()
}

/// The troops in the fort of a side.
pub fn garrison<'a>(day: &'a Day, side: &meetings::Side) -> Vec<Info<'a>> {
    let inside = side.fort.into_iter().flat_map(|it| day.garrison(it));
    let inside = inside.filter(|it| it.country == side.country);
    inside
        .filter(|it| matches!(it.unit, Unit::Troop(_)))
        .collect()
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

/// The same with as many of these other places as possible, as long as everybody in the battle can
/// still be seen well.
fn wider_view(places: &[Vec2], others: &[Vec2], ahead: Vec2) -> Shot {
    let first = view_of(places, ahead);
    let count = |view: Shot, places: &[Vec2], [beside, below, above]: [f32; 3]| {
        let there = places.iter().filter(|place| {
            let Vec2 { x, y } = in_window(view, **place, ahead);
            x.abs() <= beside && (-below..=above).contains(&y)
        });
        there.count()
    };
    // It is better than nothing if one of them can be seen, but there is no space for its name.
    let rate = |view: Shot| count(view, others, OTHERS_IN) + count(view, others, FIGHTERS_IN);
    let mut best = (rate(first), first);
    for step in 0..=MOST_STEPS {
        let height = first.height * WIDER.powi(step);
        // The closest ones to where it was come first.
        let shifts = [0, 1, -1, 2, -2, 3, -3, 4, -4, 5, -5].map(|it| 0.1 * it as f32 * height);
        for forward in shifts {
            for beside in shifts {
                let shift = forward * ahead + beside * ahead.perp();
                let view = Shot {
                    center: first.center + shift,
                    height,
                };
                let found = rate(view);
                if found > best.0 && count(view, places, FIGHTERS_IN) == places.len() {
                    best = (found, view);
                }
            }
        }
    }
    best.1
}

/// Turns the view around, so that whoever looks into the direction `ahead` is in front, and has
/// all of these places and as many of the others as possible in view.
pub fn look_ahead(viewpoint: &mut Viewpoint, places: &[Vec2], others: &[Vec2], ahead: Vec2) {
    let view = wider_view(places, others, ahead);
    viewpoint.fly_around_to(view, TILT, heading_to(ahead));
}

/// Where a place is in the window, going by what is in view: how far to the right of the middle and
/// above it, compared to half of the height of the window. This is for flat ground.
fn in_window(view: Shot, place: Vec2, ahead: Vec2) -> Vec2 {
    let offset = place - view.center;
    let forward = offset.dot(ahead);
    let half = (FIELD_OF_VIEW / 2.0).tan();
    let depth = view.height / 2.0 + half * forward * TILT.sin();
    Vec2::new(offset.dot(ahead.perp()), forward * TILT.cos()) / depth.max(1.0)
}

fn middle_of(places: &[Vec2]) -> Vec2 {
    let sum: Vec2 = places.iter().sum();
    sum / places.len().max(1) as f32
}

/// Those that are closest to a place. If one of them is, the others are only a bit further away.
fn near(mut places: Vec<Vec2>, wanted: Vec2) -> Vec<Vec2> {
    let distances = places.iter().map(|it| it.distance(wanted));
    let farthest = distances.fold(f32::INFINITY, f32::min) + NEAR;
    places.retain(|it| it.distance(wanted) <= farthest);
    places
}

/// The middles of what nobody can stand on, with how far each reaches from there during a battle.
fn obstacles(day: &Day, map: &WorldMap) -> Vec<(Vec2, f32)> {
    let buildings = day.buildings.iter();
    let buildings = buildings.map(|it| (it.place(), CLOSE_UP * buildings::reach(it.kind)));
    let cities = day.cities.iter().filter_map(|it| city_on(map, it));
    let cities = cities.map(|it| (it.middle(), it.reach()));
    buildings.chain(cities).collect()
}

/// The direction that somebody looks into, as an angle clockwise from north.
pub fn heading_to(way: Vec2) -> f32 {
    way.x.atan2(-way.y)
}

impl Scene {
    /// There is none if the map has no such region.
    pub fn new(day: &Day, world: &WorldMap, meeting: &Meeting) -> Option<Self> {
        let region = meeting.region;
        let places: Vec<Vec2> = meeting.sides.iter().map(|it| it.place).collect();
        let ways = ways_out(&places);
        let saved = day.battle_in(region.raw());
        // Those who have marched out of a fort are where everybody else is.
        let is_inside = |it: &Info| {
            saved
                .and_then(|saved| saved.warrior(it.unit))
                .is_none_or(|it| it.is_inside)
        };
        let sides = meeting.sides.iter().map(|it| {
            let mut units = units_of(day, &it.units);
            units.extend(garrison(day, it).into_iter().filter(|it| !is_inside(it)));
            units
        });
        let sides: Vec<_> = sides.collect();
        let fighters = sides.iter().map(|side| {
            let fighters = side.iter().map(|it| Fighter::new(day, it));
            fighters.collect()
        });
        let formation = Formation::new(ways.iter().copied().zip(fighters).collect());

        let coast = Coast::around(region, day, world);
        let there = only_there(day, region, &coast);
        let smallest = Enlargement::new(world, region)?.with_ways(coast.ways.clone());
        // If the battle goes on, the map is as large as before.
        let smallest = saved
            .and_then(|it| smallest.larger((it.scale / smallest.scale).max(1.0)))
            .unwrap_or(smallest);
        let in_the_way = obstacles(&there, world);
        let (enlargement, middles) = formation.find_room(world, smallest, &in_the_way);
        let map = enlargement.draw(world);
        let forts: Vec<_> = meeting.sides.iter().filter_map(|it| it.fort).collect();
        let field_day = day_on(there, &forts, world, &map, &enlargement);
        let in_the_way = obstacles(&field_day, &map);
        let fort_of = |side: &meetings::Side| {
            let mut buildings = field_day.buildings.iter();
            buildings.find(|it| Some(it.id) == side.fort)
        };
        // A fort can't come to the battle, so the battle has to be in front of it.
        let forts = meeting.sides.iter().zip(&ways);
        let wanted: Vec<Vec2> = forts
            .filter_map(|(side, way)| Some(fort_of(side)?.place() - formation.front * *way))
            .collect();
        let middles = match wanted.is_empty() {
            true => middles,
            false => near(middles, middle_of(&wanted)),
        };
        let field = |region| Field::new(&map, region, in_the_way.clone());
        // Those who were there before are where they were.
        let before = |info: &Info| {
            let place = saved?.warrior(info.unit)?.place;
            let place = enlargement.place(place.into());
            info.means.can_be_at(&map, place).then_some(place)
        };
        let before = sides.iter().map(|it| it.iter().map(before).collect());
        let places = field(region).line_up(&formation, &middles, before.collect());
        let ahead = -*ways.first()?;
        let all_places = places.iter().flatten().copied().flatten();
        let forts = meeting.sides.iter().filter_map(fort_of);
        let all_places: Vec<Vec2> = all_places.chain(forts.map(Building::place)).collect();

        let warrior = |info: &Info, place: Vec2, way: Vec2, number: usize| {
            let mut someone = Someone::new(day, info, place, heading_to(-way));
            let saved = saved.and_then(|it| it.warrior(info.unit));
            let kind = match info.unit {
                Unit::Troop(id) => day.troop(id).map(|it| it.kind),
                _ => None,
            };
            let mut warrior = Warrior::new(info, kind, &someone.sign, place, saved);
            warrior.number = number;
            let mut ships = day.ships.iter();
            if let Some(ship) = ships.find(|it| Unit::Ship(it.id) == info.unit) {
                warrior.launch(ship, someone.look.heading, saved);
                someone.look.heading = warrior.craft.as_ref().map_or(0.0, |it| it.heading);
            }
            Someone {
                warrior: Some(warrior),
                ..someone
            }
        };
        let mut everyone = Vec::new();
        let mut forts = Vec::new();
        for (((side, units), places), way) in
            meeting.sides.iter().zip(&sides).zip(places).zip(&ways)
        {
            for (number, (info, place)) in units.iter().zip(places).enumerate() {
                everyone.extend(place.map(|it| warrior(info, it, *way, number)));
            }
            let Some(fort) = fort_of(side) else {
                continue;
            };
            let inside = garrison(day, side).into_iter().filter(|it| is_inside(it));
            let inside = (units.len()..).zip(inside).map(|(number, info)| {
                let mut someone = warrior(&info, fort.place(), *way, number);
                if let Some(it) = &mut someone.warrior {
                    it.go_inside(true);
                }
                someone
            });
            let inside: Vec<_> = inside.collect();
            let guests = day.garrison(fort.id);
            let guests = guests.filter(|it| matches!(it.unit, Unit::Person(_)));
            let guests = guests.map(|it| it.name.to_owned()).collect();
            let saved = saved.and_then(|it| it.warrior(fort.id));
            let (country, place) = (side.country, fort.place());
            let mut stronghold = Warrior::of_fort(fort, country, place, guests, saved);
            if let Some(hold) = &mut stronghold.hold {
                hold.is_on_shore = coast::is_sea(region);
            }
            let troops = inside.iter().filter_map(|it| it.warrior.as_ref());
            stronghold.muster(garrison_of(country, troops));
            let color = day.country_by(country).map(|it| it.color);
            forts.push(Stronghold {
                id: fort.id,
                warrior: stronghold,
                color: color.unwrap_or(CountryColor::numbered(9)),
            });
            everyone.extend(inside);
        }

        // Those on the shores look at the middle of the battle, wherever they are.
        let middle = middle_of(&all_places);
        let mut taken = all_places.clone();
        let cities = field_day.cities.iter();
        let mut others: Vec<Vec2> = cities.map(City::place).collect();
        for unit in &coast.units {
            let place = day.unit(*unit).and_then(|it| it.place);
            let region = place.and_then(|it| ground::any_region_at(world, it));
            let (Some(place), Some(region)) = (place, region) else {
                continue;
            };
            let place = enlargement.place(place);
            let way = (place - middle).normalize_or(ahead);
            let units = units_of(day, &[*unit]);
            let fighters = units.iter().map(|it| Fighter::new(day, it)).collect();
            let places = field(region).stand_around(place, fighters, way, &mut taken);
            for (info, place) in units.iter().zip(places) {
                let Some(place) = place else {
                    continue;
                };
                everyone.push(Someone::new(day, info, place, heading_to(-way)));
                others.push(place);
            }
        }
        let buildings = field_day.buildings.iter();
        let colors = buildings.map(|it| buildings::color_of(day, it));
        Some(Self {
            view: wider_view(&all_places, &others, ahead),
            heading: heading_to(ahead),
            colors: colors.collect(),
            day: field_day,
            everyone,
            forts,
            map,
            enlargement,
        })
    }

    /// Opens the map and puts everything on it. There can't be anything from another map anymore.
    pub fn open(self, world: &mut World) {
        let Self {
            map,
            day,
            colors,
            everyone,
            mut forts,
            view,
            heading,
            ..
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
                is_cut_off: city.cut_off,
            };
            world.spawn((on_map, sign));
        }
        // The figures with what the sign over each of them says.
        let mut signs = Vec::new();
        for (building, color) in day.buildings.iter().zip(colors) {
            let standing = world.spawn(buildings::standing(building, color, CLOSE_UP));
            let figure = standing.id();
            if let Some(index) = forts.iter().position(|it| it.id == building.id) {
                let fort = forts.swap_remove(index);
                signs.push((figure, fort.warrior.name.clone(), fort.color, false));
                world.entity_mut(figure).insert((Combatant, fort.warrior));
            }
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
        let layer = (
            name,
            Names(alert.clone()),
            ForBattle,
            WithTheMap,
            signs::layer(2),
        );
        let layer = world.spawn(layer).id();
        for someone in everyone {
            let figure = figure_of(someone.look, someone.place, someone.color);
            let figure = world.spawn((Combatant, figure)).id();
            if let Some(warrior) = someone.warrior {
                if warrior.is_inside {
                    world.entity_mut(figure).insert(Visibility::Hidden);
                }
                world.entity_mut(figure).insert(warrior);
            }
            signs.push((figure, someone.sign, someone.color, someone.is_cut_off));
        }
        world.commands().entity(layer).with_children(|layer| {
            for (figure, sign, color, is_cut_off) in signs {
                let marker = (NameOf(figure), ZIndex::default());
                signs::spawn_sign(layer, marker, &sign, color, is_cut_off, alert.clone());
            }
        });
        world.flush();
    }
}

fn city_on(map: &WorldMap, city: &City) -> Option<cities::City> {
    cities::City::new(map, city.place(), city.seed, city.population)
}

/// The saved game with only what is built in a region and on the shores around it.
fn only_there(day: &Day, region: RegionId, coast: &Coast) -> Day {
    let mut day = day.clone();
    let region = region.raw();
    day.cities
        .retain(|it| it.region == Some(region) || coast.cities.contains(&it.id));
    day.buildings
        .retain(|it| it.region == region || coast.buildings.contains(&it.id));
    day.bridges.retain(|it| it.regions.contains(&region));
    day.roads.retain(|it| it.region == region);
    day
}

/// The same day with everything where it is on the `map` of the region. These `forts` take part.
fn day_on(
    mut day: Day,
    forts: &[BuildingId],
    world: &WorldMap,
    map: &WorldMap,
    enlargement: &Enlargement,
) -> Day {
    // As long as the buildings are where they are in the world.
    let fronts = day.buildings.iter().filter(|it| forts.contains(&it.id));
    let fronts = fronts.filter_map(|it| {
        let water = coast::waterfront(world, enlargement.region, it.place())?;
        Some((it.id, enlargement.place(water)))
    });
    let fronts: Vec<_> = fronts.collect();
    day.buildings.retain_mut(|building| {
        let place = building_place(building, world, map, enlargement);
        if let Some(place) = place {
            (building.x, building.y) = place.into();
        }
        place.is_some()
    });
    for (fort, water) in fronts {
        let others = day.buildings.iter().filter(|it| it.id != fort);
        let others: Vec<_> = others.map(|it| (it.place(), it.kind)).collect();
        for building in day.buildings.iter_mut().filter(|it| it.id == fort) {
            let place = place_at_water(map, building.place(), water, &others);
            (building.x, building.y) = place.into();
        }
    }
    for city in &mut day.cities {
        let is_on_shore = city.region != Some(enlargement.region.raw());
        let place = match is_on_shore {
            true => place_on_shore(city, &day.buildings, world, map, enlargement),
            false => enlargement.place(city.place()),
        };
        (city.x, city.y) = place.into();
    }
    let crossings: Vec<_> = day.bridges.iter().map(|it| it.crossing()).collect();
    let mut crossings = enlargement.bridges(map, &crossings).into_iter();
    day.bridges.retain_mut(|bridge| {
        let there = crossings.next().flatten();
        if let Some(crossing) = &there {
            *bridge = bridge.moved(crossing);
        }
        there.is_some()
    });
    day
}

/// Where a fort is that fights against ships. While the way to the water gets a lot longer, its
/// cannons don't shoot any further than before. So it stands right at the shore, unless there is
/// something else.
fn place_at_water(
    map: &WorldMap,
    place: Vec2,
    water: Vec2,
    others: &[(Vec2, BuildingKind)],
) -> Vec2 {
    let is_free = |it: &Vec2| {
        let around = (0..8).map(|turn| *it + GIRTH * Vec2::from_angle(turn as f32 * PI / 4.0));
        let reach = |kind| CLOSE_UP * buildings::reach(kind);
        ground::check(map, *it).is_ok()
            && around.into_iter().all(|it| ground::check(map, it).is_ok())
            && others
                .iter()
                .all(|(other, kind)| other.distance(*it) > reach(BuildingKind::Fort) + reach(*kind))
    };
    let steps = (water.distance(place) / SHORE_STEP).ceil() as usize;
    let mut places = (0..steps).map(|it| water.move_towards(place, it as f32 * SHORE_STEP));
    places.find(is_free).unwrap_or(place)
}

/// Where a city is that stands on a shore. While the way to the water gets a lot longer, the city
/// is as large as before. So that it is still at the water then, it moves closer to that, unless
/// there is something else.
fn place_on_shore(
    city: &City,
    buildings: &[Building],
    world: &WorldMap,
    map: &WorldMap,
    enlargement: &Enlargement,
) -> Vec2 {
    let place = enlargement.place(city.place());
    let reach = city_on(world, city).map_or(0.0, |it| it.reach());
    let water = coast::closest(world, city.place(), 2.0 * coast::FARTHEST, |it| {
        !world.is_land(it)
    });
    let Some(water) = water else {
        return place;
    };
    let beyond = (water.distance(city.place()) - reach).max(0.0);
    let water = enlargement.place(water);
    let share = (reach + beyond * enlargement.scale) / water.distance(place).max(1.0);
    let closest = water.lerp(place, share.min(1.0));
    let tries = (0..TRIES).map(|it| closest.lerp(place, f32::from(it) / f32::from(TRIES)));
    let mut tries = tries.filter(|it| {
        let there = cities::City::new(map, *it, city.seed, city.population);
        let is_free = |city: &cities::City| {
            let mut others = buildings.iter();
            others.all(|it| city.distance(it.place()) > CLOSE_UP * buildings::reach(it.kind))
        };
        there.as_ref().is_some_and(is_free)
    });
    tries.next().unwrap_or(place)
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
        // The shore is a lot further away from there than before.
        let there = building.place();
        let water = coast::closest(world, there, coast::FARTHEST, |it| !world.is_land(it));
        // It begins at the edge of that pixel.
        let shore = water.map_or(there, |it| it.move_towards(there, 0.5));
        let mut places = shores::places_near(map, enlargement.place(shore));
        if let Some(place) = places.next() {
            return Some(place);
        }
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
    let found = places.find(|it| ground::check(map, *it).is_ok());
    // Nobody in a fort could fight without it.
    found.or((building.kind == BuildingKind::Fort).then_some(place))
}

/// Puts everybody's name over their head, those of the ones behind above those in front.
fn show_names(
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    figures: Query<(Entity, &Model, &Shape, &Visibility), With<Combatant>>,
    mut names: Query<
        (
            &NameOf,
            &Children,
            &mut UiTransform,
            &mut ZIndex,
            &mut Visibility,
        ),
        (Without<Combatant>, Without<Plate>, Without<Stem>),
    >,
    mut parts: SignParts,
    mut moves: SignMoves,
    layer: Single<&ComputedNode, With<Names>>,
    mut taken: ResMut<PeopleSigns>,
) {
    let eye = viewpoint.eye();
    let mut seen = Vec::new();
    let figures = figures.iter().filter(|it| *it.3 != Visibility::Hidden);
    for (figure, model, shape, _) in figures {
        let pose = Pose::new(model, shape, &viewpoint, &map);
        if viewpoint.is_ahead(pose.feet) && !is_behind_land(&map, eye, pose.head) {
            let [feet, head] = [pose.feet, pose.head].map(|it| viewpoint.cursor_at(it));
            let half = 0.7 * pose.breadth * viewpoint.scale_at(pose.feet);
            seen.push((figure, feet, head, half));
        }
    }
    seen.sort_by(|a, b| b.1.y.total_cmp(&a.1.y));
    // They have to be below the header.
    let window = layer.size() * layer.inverse_scale_factor();
    let room = Rect::from_corners(Vec2::new(SPACE, header::HEIGHT + SPACE), window - SPACE);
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
            let place = signs::place_in(room, *head, size, &covered);
            let [side, up] = [place.center().x - head.x, head.y - place.max.y];
            let length = moves.lean(children, side, up);
            parts.set_stem(children, length);
            covered.push(place);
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
    use world_view_bevy::{
        camera::Outlook,
        roads::{RoadKind, RoadPlans},
    };

    use super::*;
    use crate::{
        armies::tests::add_troop,
        coast::tests::{at_sea, map as shores_map, regions},
        day::{self, RoadEnd, tests::GROUND},
        founding::tests::map,
        meetings::{
            meetings,
            tests::{HERE, met, met_with},
        },
        roads::tests as rivers,
        troops::TroopKind,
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
            "500 light artillery",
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
        let there = only_there(&day, enlargement.region, &Coast::default());
        let there = day_on(there, &[], &world, &map, &enlargement);
        assert_eq!((there.cities.len(), there.buildings.len()), (1, 1));
        let place = enlargement.place(GROUND.place);
        assert!(there.cities[0].place().distance(place) < 0.1);
        let place = enlargement.place(spot);
        assert!(there.buildings[0].place().distance(place) < 0.1);
        assert!(city_on(&map, &there.cities[0]).is_some());
    }

    #[test]
    fn what_is_on_the_shores_is_on_the_map_of_a_battle_at_sea() {
        let world = shores_map();
        let [land, _, sea] = regions();
        let mut day = at_sea();
        let gunners = add_troop(&mut day, "Gunners", TroopKind::LightArtillery, 100);
        let militia = Unit::Troop(day.troops[0].id);
        let army = day.form_army(militia, "1st Army", Some(land.raw()));
        let here = [Some(land.raw()); 2];
        day.join_army(gunners, army.unwrap(), here).unwrap();
        let before = Scene::new(&day, &world, &meetings(&day, &world)[0]).unwrap();
        assert_eq!(before.everyone.len(), 2);
        assert!(before.day.cities.is_empty());

        day.armies[0].place = Vec2::new(97.0, 50.0).into();
        day.cities[0].x = 95.0;
        let fort = Vec2::new(98.0, 100.0);
        day.build(BuildingKind::Fort, fort, 0.0, land.raw())
            .unwrap();
        let found = &meetings(&day, &world)[0];
        assert_eq!((found.region, found.sides.len()), (sea, 2));
        let scene = Scene::new(&day, &world, found).unwrap();
        assert!(scene.map.width() > before.map.width());
        // Both ships are first, and then the two units of the army. They look at the ships.
        let signs: Vec<_> = scene.everyone.iter().map(|it| it.sign.as_str()).collect();
        assert_eq!(
            signs,
            ["Aurora", "Aurora", "1,000 militia", "100 light artillery"]
        );
        let region_at = |place: Vec2| {
            assert!(ground::is_in_sight(&scene.map, place), "{place}");
            ground::any_region_at(&scene.map, place)
        };
        let middle = middle_of(&[scene.everyone[0].place, scene.everyone[1].place]);
        for ship in &scene.everyone[..2] {
            assert_eq!(region_at(ship.place), Some(sea));
        }
        for someone in &scene.everyone[2..] {
            assert_eq!(region_at(someone.place), Some(land));
            let way = Vec2::from_angle(someone.look.heading - PI / 2.0);
            let ahead = (middle - someone.place).normalize();
            assert!(way.dot(ahead) > 0.8, "{way} {ahead}");
        }

        // The city is still at the water.
        let city = city_on(&scene.map, &scene.day.cities[0]).unwrap();
        assert_eq!(region_at(city.middle()), Some(land));
        let is_water = |index| !scene.map.is_land(index);
        let water = coast::closest(&scene.map, city.middle(), 100.0, is_water).unwrap();
        assert!(water.distance(city.middle()) < city.reach() + 5.0);
        // The fort has the color of its owner.
        assert_eq!(region_at(scene.day.buildings[0].place()), Some(land));
        let color = day.country_by(day.cities[0].country).unwrap().color;
        assert_eq!(scene.colors, [TeamColor(color.into())]);
    }

    #[test]
    fn shipyards_are_still_at_the_water() {
        let world = shores_map();
        let [land, sea, _] = regions();
        let mut day = at_sea();
        // The second one is as far from the shore as in older files.
        for (x, y) in [(99.15, 40.0), (98.0, 80.0)] {
            let place = Vec2::new(x, y);
            let shipyard = day.build(BuildingKind::Shipyard, place, 0.0, land.raw());
            shipyard.unwrap();
            // There can only be one in a region.
            day.buildings.last_mut().unwrap().kind = BuildingKind::Fort;
        }
        for building in &mut day.buildings {
            building.kind = BuildingKind::Shipyard;
        }
        let coast = Coast::around(sea, &day, &world);
        assert_eq!(coast.buildings.len(), 2);
        let enlargement = Enlargement::new(&world, sea)
            .unwrap()
            .with_ways(coast.ways.clone());
        for enlargement in [enlargement.clone(), enlargement.larger(1.15).unwrap()] {
            let map = enlargement.draw(&world);
            let there = only_there(&day, sea, &coast);
            let there = day_on(there, &[], &world, &map, &enlargement);
            assert_eq!(there.buildings.len(), 2);
            for (building, before) in there.buildings.iter().zip(&day.buildings) {
                assert!(shores::is_at_sea(&map, building.place()));
                let before = enlargement.place(before.place());
                assert!((building.place().y - before.y).abs() < 8.0);
            }
        }
    }

    #[test]
    fn more_is_in_view_as_long_as_it_is_not_too_far_away() {
        let places = [Vec2::new(50.0, 50.0), Vec2::new(90.0, 50.0)];
        let view = |others: &[Vec2]| wider_view(&places, others, Vec2::X);
        let first = view(&[]);
        assert_eq!(first, view_of(&places, Vec2::X));
        // It only has to move a bit to the side for this one, and to be larger for both.
        let near = Vec2::new(70.0, 85.0);
        let moved = view(&[Vec2::new(900.0, 50.0), near]);
        assert!(moved.center.y > first.center.y);
        assert_eq!(moved, view(&[near]));
        let wider = view(&[Vec2::new(70.0, 98.0), Vec2::new(70.0, 2.0)]);
        assert!(wider.height > moved.height && wider.height < 2.0 * first.height);
    }

    #[test]
    fn places_are_in_the_window_where_they_should_be() {
        let view = Shot {
            center: Vec2::new(50.0, 50.0),
            height: 60.0,
        };
        let mut viewpoint = Viewpoint::new(Vec2::splat(100.0), Vec2::new(1500.0, 900.0));
        let ahead = Vec2::new(0.6, -0.8);
        viewpoint.turn(heading_to(ahead), 0.0);
        viewpoint.fly_and_tilt_to(view, TILT);
        let map = WorldMap::new(100, 100);
        for _ in 0..600 {
            viewpoint.advance(1.0 / 60.0, Vec2::ZERO, &Outlook::default(), &map);
        }
        for place in [
            Vec2::new(50.0, 50.0),
            Vec2::new(70.0, 40.0),
            Vec2::new(40.0, 55.0),
        ] {
            let Vec2 { x, y } = in_window(view, place, ahead);
            let there = viewpoint.cursor_at(place.extend(0.0).xzy());
            let expected = Vec2::new(750.0 + 450.0 * x, 450.0 - 450.0 * y);
            assert!(there.distance(expected) < 2.0, "{there} {expected}");
        }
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
        let there = only_there(&day, regions[0], &Coast::default());
        let there = day_on(there, &[], &world, &map, &enlargement);
        assert_eq!((there.bridges.len(), there.roads.len()), (1, 1));
        let bridge = &there.bridges[0];
        assert!(bridge.width > 4.0 * crossing.width);
        let place = enlargement.place(crossing.middle);
        assert!(bridge.crossing().middle.distance(place) < 3.0);
        assert!(roads::on_map(&there.roads[0], &there).is_some());
    }
}
