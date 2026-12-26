//! Finds roads that connect all cities. No city is left out if there is a way to it over land and
//! the bridges that there are, and nobody has to go a very long way round.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap, HashMap},
};

use bevy::prelude::*;
use world_view_bevy::{
    cities::City,
    region::RegionId,
    roads::{Joint, Road, RoadKind, RoadPlans, Segment},
};

use crate::road_building::{Laid, RoadTools, lay};

/// Between two cities that both have this many people, the road is paved.
const LARGE: u32 = 3000;

/// If the way between two cities is this many times longer than it could be, they get a road of
/// their own.
const DETOUR: f32 = 1.7;

/// Connects all cities on the map.
pub fn connect_all(
    plans: Res<RoadPlans>,
    cities: Query<&City>,
    roads: Query<(Entity, &Road), With<Laid>>,
    mut tools: ResMut<RoadTools>,
    mut commands: Commands,
) {
    let mut populations: BTreeMap<u16, (RegionId, u32)> = BTreeMap::new();
    for city in &cities {
        if let Some(region) = plans.region_at(city.middle()) {
            populations.insert(region.raw(), (region, city.population));
        }
    }
    let populations: Vec<(RegionId, u32)> = populations.into_values().collect();
    let network = network(&plans, &populations);
    let has_road = |region| network.iter().any(|(segment, _)| segment.region == region);
    let connected = populations.iter().filter(|(city, _)| has_road(*city));
    tools.notice = match (populations.len(), connected.count()) {
        (0 | 1, _) => Some("There have to be at least two cities on the map for that."),
        (_, 0) => Some("There is no way between any of the cities over land and your bridges."),
        (all, some) if some < all => {
            Some("Some cities have no road, because there is no way over land and your bridges.")
        }
        _ => None,
    };
    for (segment, kind) in network {
        let roads = roads.iter().map(|(entity, road)| (entity, *road));
        lay(segment, kind, roads, &plans, &mut commands);
    }
}

/// A way between two cities through other joints.
struct Link {
    length: f32,
    cities: [usize; 2],
    /// From one city to the other.
    joints: Vec<Joint>,
}

/// The number of a joint while the network is made. All lists have the same order.
type Place = usize;

/// All joints that roads can connect.
#[derive(Default)]
struct Web {
    joints: Vec<Joint>,
    numbers: HashMap<Joint, Place>,
    /// The joints that each of them can be connected to, and how far that is.
    ways: Vec<Vec<(Place, f32)>>,
}

impl Web {
    fn new(plans: &RoadPlans) -> Self {
        let mut web = Self::default();
        for region in plans.regions() {
            for ends in plans.links(region) {
                let [Some(from), Some(to)] = ends.map(|end| plans.place(end)) else {
                    continue;
                };
                let [one, other] = ends.map(|end| web.number(end));
                let length = from.distance(to);
                web.ways[one].push((other, length));
                web.ways[other].push((one, length));
            }
        }
        web
    }

    fn number(&mut self, joint: Joint) -> Place {
        *self.numbers.entry(joint).or_insert_with(|| {
            self.joints.push(joint);
            self.ways.push(Vec::new());
            self.joints.len() - 1
        })
    }

    fn connects(&self, one: Joint, other: Joint) -> bool {
        let [one, other] = [one, other].map(|joint| self.numbers.get(&joint));
        let (Some(one), Some(other)) = (one, other) else {
            return false;
        };
        self.ways[*one].iter().any(|(there, _)| there == other)
    }
}

fn network(plans: &RoadPlans, cities: &[(RegionId, u32)]) -> Vec<(Segment, RoadKind)> {
    let web = Web::new(plans);
    let ways = &web.ways;

    // The city that is the closest to each joint, how far that is, and the way there.
    let mut nearest: Vec<Option<(f32, usize, Place)>> = vec![None; ways.len()];
    let mut next = BinaryHeap::new();
    for (city, (region, _)) in cities.iter().enumerate() {
        if let Some(&place) = web.numbers.get(&Joint::Middle(*region)) {
            nearest[place] = Some((0.0, city, place));
            next.push(Reverse((0, place)));
        }
    }
    while let Some(Reverse((far, here))) = next.pop() {
        let Some((length, city, _)) = nearest[here] else {
            continue;
        };
        if far > whole(length) {
            continue;
        }
        for (there, way) in &ways[here] {
            let length = length + way;
            if nearest[*there].is_none_or(|(before, ..)| length < before) {
                nearest[*there] = Some((length, city, here));
                next.push(Reverse((whole(length), *there)));
            }
        }
    }

    // Where the surroundings of two cities meet, there could be a road between them.
    let mut links: BTreeMap<[usize; 2], (f32, [Place; 2])> = BTreeMap::new();
    for (here, ways) in ways.iter().enumerate() {
        for (there, way) in ways {
            let (Some(one), Some(other)) = (nearest[here], nearest[*there]) else {
                continue;
            };
            if one.1 >= other.1 {
                continue;
            }
            let length = one.0 + way + other.0;
            let link = links
                .entry([one.1, other.1])
                .or_insert((f32::INFINITY, [0; 2]));
            if length < link.0 {
                *link = (length, [here, *there]);
            }
        }
    }
    let way_to_city = |mut place: Place| {
        let mut way = vec![web.joints[place]];
        while let Some((_, _, before)) = nearest[place].filter(|it| it.2 != place) {
            place = before;
            way.push(web.joints[place]);
        }
        way
    };
    let mut links: Vec<Link> = links
        .into_iter()
        .map(|(cities, (length, [one, other]))| {
            let mut joints = way_to_city(one);
            joints.reverse();
            joints.extend(way_to_city(other));
            Link {
                length,
                cities,
                joints,
            }
        })
        .collect();
    links.sort_by(|a, b| a.length.total_cmp(&b.length));

    // Short ones come first, and others only if they are worth it.
    let mut chosen: Vec<Link> = Vec::new();
    for link in links {
        if way_between(&chosen, cities.len(), link.cities) > DETOUR * link.length {
            chosen.push(link);
        }
    }
    segments(&web, &chosen, cities)
}

/// Lengths that can be compared with each other.
fn whole(length: f32) -> u32 {
    (length * 64.0) as u32
}

/// How long the way is between two cities so far.
fn way_between(links: &[Link], count: usize, [from, to]: [usize; 2]) -> f32 {
    let mut ways: Vec<Vec<(usize, f32)>> = vec![Vec::new(); count];
    for link in links {
        let [one, other] = link.cities;
        ways[one].push((other, link.length));
        ways[other].push((one, link.length));
    }
    let mut lengths = vec![f32::INFINITY; count];
    lengths[from] = 0.0;
    let mut next = BinaryHeap::from([Reverse((0, from))]);
    while let Some(Reverse((far, here))) = next.pop() {
        if here == to {
            break;
        }
        if far > whole(lengths[here]) {
            continue;
        }
        for (there, way) in &ways[here] {
            let length = lengths[here] + way;
            if length < lengths[*there] {
                lengths[*there] = length;
                next.push(Reverse((whole(length), *there)));
            }
        }
    }
    lengths[to]
}

/// Paved if one of them is.
fn better(one: RoadKind, other: RoadKind) -> RoadKind {
    match one {
        RoadKind::Paved => one,
        RoadKind::Path => other,
    }
}

/// The parts of the roads in each region.
fn segments(web: &Web, links: &[Link], cities: &[(RegionId, u32)]) -> Vec<(Segment, RoadKind)> {
    type Parts = Vec<(Segment, RoadKind)>;
    let mut used: BTreeMap<u16, (RegionId, Parts)> = BTreeMap::new();
    for link in links {
        let is_large = link.cities.iter().all(|city| cities[*city].1 >= LARGE);
        let kind = if is_large {
            RoadKind::Paved
        } else {
            RoadKind::Path
        };
        for ends in link.joints.windows(2) {
            let Some(segment) = Segment::between(ends[0], ends[1]) else {
                continue;
            };
            let region = segment.region;
            let (_, parts) = used.entry(region.raw()).or_insert((region, Vec::new()));
            match parts.iter_mut().find(|(it, _)| *it == segment) {
                Some((_, before)) => *before = better(*before, kind),
                None => parts.push((segment, kind)),
            }
        }
    }
    let mut found = Vec::new();
    for (region, parts) in used.into_values() {
        let middle = Joint::Middle(region);
        // Where its roads lead to, apart from the middle.
        let mut ends: Vec<(Joint, RoadKind)> = Vec::new();
        for (segment, kind) in &parts {
            for joint in segment.ends().into_iter().filter(|it| *it != middle) {
                match ends.iter_mut().find(|(it, _)| *it == joint) {
                    Some((_, before)) => *before = better(*before, *kind),
                    None => ends.push((joint, *kind)),
                }
            }
        }
        // In a city, and where roads branch, they all meet in the middle if that can be reached.
        let has_city = cities.iter().any(|(city, _)| *city == region);
        let meet = (has_city || ends.len() > 2)
            && ends.iter().all(|(joint, _)| web.connects(middle, *joint));
        if meet {
            let spokes = ends
                .into_iter()
                .filter_map(|(joint, kind)| Some((Segment::between(middle, joint)?, kind)));
            found.extend(spokes);
        } else {
            found.extend(parts);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use std::{collections::HashSet, sync::Arc};

    use bevy::ecs::system::RunSystemOnce;
    use world_view_bevy::{
        map::{FRESH_PER_PIXEL, Relief, SHORE, WorldMap},
        region::{RegionKind, RegionMap},
        roads::Bridge,
    };

    use super::*;

    const SIZE: UVec2 = UVec2::new(280, 160);

    /// How large the regions are.
    const REGION: u32 = 40;

    fn region(column: usize, row: usize) -> RegionId {
        RegionId::new(RegionKind::Land, 1 + 10 * row + column)
    }

    /// Four rows of regions, and an island in the east.
    fn map() -> WorldMap {
        map_with_river(-100.0)
    }

    /// The same with a river that flows from the north to the south.
    fn map_with_river(x: f32) -> WorldMap {
        let mut map = WorldMap::new(SIZE.x, SIZE.y);
        let pixels = SIZE.element_product();
        let place = |index: u32| UVec2::new(index % SIZE.x, index / SIZE.x) / REGION;
        let is_land = |index: u32| place(index).x != 5;
        let mut relief = Relief::flat(pixels as usize);
        for (index, pixel) in relief.fresh.iter_mut().enumerate() {
            let place = (index % SIZE.x as usize) as f32 + 0.5;
            let fresh = f32::from(SHORE) + FRESH_PER_PIXEL * (2.0 - (place - x).abs());
            *pixel = fresh.clamp(0.0, 255.0) as u8;
        }
        map.set_land((0..pixels).map(is_land).collect(), relief);
        let regions = (0..pixels).map(|index| match is_land(index) {
            true => region(place(index).x as usize, place(index).y as usize),
            false => RegionId::new(RegionKind::DeepWater, 1),
        });
        map.set_regions(Arc::new(RegionMap::new(regions.collect())));
        map
    }

    /// Connects cities, and says which roads there are and what there is to say.
    fn connect(cities: &[(usize, usize, u32)]) -> (Vec<Road>, Option<&'static str>) {
        let map = map();
        let mut world = World::new();
        world.insert_resource(RoadPlans::on(&map));
        world.init_resource::<RoadTools>();
        for (column, row, population) in cities {
            let place = (UVec2::new(*column as u32, *row as u32) * REGION).as_vec2();
            let city = City::new(&map, place + REGION as f32 / 2.0, 0, *population);
            world.spawn(city.unwrap());
        }
        // The second time, there is nothing left to do.
        for _ in 0..2 {
            world.run_system_once(connect_all).unwrap();
        }
        let mut roads = world.query_filtered::<&Road, With<Laid>>();
        let roads = roads.iter(&world).copied().collect();
        (roads, world.resource::<RoadTools>().notice)
    }

    /// All joints that one can get to on some roads.
    fn joints_from(joint: Joint, roads: &[Road]) -> HashSet<Joint> {
        let mut found = HashSet::from([joint]);
        loop {
            let before = found.len();
            for road in roads {
                let ends = road.segment.ends();
                if ends.iter().any(|end| found.contains(end)) {
                    found.extend(ends);
                }
            }
            if found.len() == before {
                return found;
            }
        }
    }

    #[test]
    fn all_cities_on_the_same_land_are_connected() {
        let cities = [
            (0, 0, 5000),
            (4, 0, 8000),
            (0, 3, 300),
            (4, 3, 900),
            (6, 1, 2000),
        ];
        let (roads, notice) = connect(&cities);
        assert!(notice.unwrap().contains("Some cities have no road"));
        let middles = cities.map(|(column, row, _)| Joint::Middle(region(column, row)));
        let there = joints_from(middles[0], &roads);
        assert!(middles[..4].iter().all(|middle| there.contains(middle)));
        // Nothing goes to the island, and every road is a part of that.
        assert!(!there.contains(&middles[4]));
        let segments: HashSet<Segment> = roads.iter().map(|road| road.segment).collect();
        assert_eq!(segments.len(), roads.len());
        let mut uses: HashMap<Joint, usize> = HashMap::new();
        for end in roads.iter().flat_map(|road| road.segment.ends()) {
            assert!(there.contains(&end));
            *uses.entry(end).or_default() += 1;
        }
        // They only end in cities.
        for (joint, count) in uses {
            assert!(count > 1 || middles.contains(&joint), "{joint:?}");
        }

        // Only the two large ones have a paved road between them.
        let paved: Vec<Road> = roads
            .iter()
            .filter(|road| road.kind == RoadKind::Paved)
            .copied()
            .collect();
        let on_paved = joints_from(middles[0], &paved);
        assert!(on_paved.contains(&middles[1]));
        assert!(!on_paved.contains(&middles[2]) && !on_paved.contains(&middles[3]));
        assert!(paved.len() < roads.len());
    }

    #[test]
    fn says_why_there_are_no_roads() {
        for cities in [&[][..], &[(1, 1, 500)]] {
            let (roads, notice) = connect(cities);
            assert!(roads.is_empty() && notice.unwrap().contains("two cities"));
        }
        let (roads, notice) = connect(&[(1, 1, 500), (6, 1, 500)]);
        assert!(roads.is_empty() && notice.unwrap().contains("no way"));
        // Neighbors only need two parts.
        let (roads, notice) = connect(&[(1, 1, 500), (2, 1, 500)]);
        assert_eq!((roads.len(), notice), (2, None));
    }

    #[test]
    fn water_is_only_crossed_on_bridges() {
        // There is a river between the second and the third column of regions.
        let map = map_with_river(80.0);
        let mut world = World::new();
        world.insert_resource(RoadPlans::on(&map));
        world.init_resource::<RoadTools>();
        for place in [Vec2::new(60.0, 60.0), Vec2::new(100.0, 60.0)] {
            world.spawn(City::new(&map, place, 0, 500).unwrap());
        }
        let connect = |world: &mut World| {
            world.run_system_once(connect_all).unwrap();
            let mut roads = world.query_filtered::<&Road, With<Laid>>();
            roads.iter(world).copied().collect::<Vec<_>>()
        };
        assert_eq!(connect(&mut world), []);
        let notice = world.resource::<RoadTools>().notice.unwrap();
        assert!(notice.contains("your bridges"), "{notice}");

        let mut plans = world.resource_mut::<RoadPlans>();
        let bridge = plans.bridge_at(Vec2::new(80.0, 60.0), 2.0).unwrap();
        plans.set_bridges(vec![bridge]);
        let joint = plans.joint_of(&bridge).unwrap();
        world.spawn(Bridge::new(bridge));
        let roads = connect(&mut world);
        assert_eq!(roads.len(), 2);
        assert!(roads.iter().all(|it| it.segment.ends().contains(&joint)));
    }

    #[test]
    fn nobody_has_to_go_a_long_way_round() {
        let link = |length: f32, cities: [usize; 2]| Link {
            length,
            cities,
            joints: Vec::new(),
        };
        let links = [link(2.0, [0, 1]), link(3.0, [1, 2]), link(9.0, [0, 2])];
        assert_eq!(way_between(&links, 4, [0, 2]), 5.0);
        assert_eq!(way_between(&links, 4, [2, 0]), 5.0);
        assert_eq!(way_between(&links, 4, [1, 1]), 0.0);
        assert_eq!(way_between(&links, 4, [0, 3]), f32::INFINITY);
    }
}
