//! Where roads can go. They lead from the middle of a region to the middle of one of its edges,
//! or from one of its edges to another one. The bridges that the program has built are such
//! places too. All of them are called joints. Where two roads have the same joint, they are
//! connected.
//!
//! Roads never build bridges. An edge that runs along a river, with no dry way across it, only
//! has a joint once there is a bridge over it.
//!
//! So a road is nothing but the numbers of a few regions. `road_course.rs` finds out how it gets
//! from one joint to the other.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use bevy::{math::DVec2, prelude::*};

use crate::{
    crossing::{Crossing, is_too_wide},
    region::{RegionId, RegionKind, RegionMap},
    road_land::RoadLand,
};

/// How much further from the middle of an edge a joint can be for ground that is this much
/// easier to build on. In map pixels, for each unit of effort.
const WORTH: f32 = 1.2;

/// How much further it can be if a road can go straight on from there.
const BLOCKED: f32 = 3.0;

/// Ground that is surrounded by water or mountains is of no use if it has fewer map pixels, and
/// it only becomes a joint if there is nothing within this distance.
const POCKET: usize = 60;
const BEYOND_POCKET: f32 = 40.0;

/// How far around a bridge others can depend on it, in map pixels.
const NEARBY: f32 = 20.0;

/// How far around a joint the direction of an edge depends on, in map pixels.
const AROUND: f32 = 3.5;

/// A place where roads can meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Joint {
    /// The middle of a region. If there is a city, that is where the city is.
    Middle(RegionId),
    /// The middle of the edge between two regions, the one with the lower number first.
    Edge(RegionId, RegionId),
    /// A bridge that is there already: what tells it apart from the others, and the regions at its
    /// ends, the one with the lower number first. Both can be the same.
    Bridge([u32; 2], RegionId, RegionId),
}

impl Joint {
    pub fn edge(one: RegionId, other: RegionId) -> Self {
        match one.raw() < other.raw() {
            true => Self::Edge(one, other),
            false => Self::Edge(other, one),
        }
    }

    /// The one of a bridge with its ends in these regions.
    pub fn bridge(bridge: &Crossing, one: RegionId, other: RegionId) -> Self {
        match one.raw() < other.raw() {
            true => Self::Bridge(bridge.key(), one, other),
            false => Self::Bridge(bridge.key(), other, one),
        }
    }

    /// The regions that one can get to from there. If it is only one, it is there twice.
    pub fn regions(self) -> [RegionId; 2] {
        match self {
            Self::Middle(region) => [region; 2],
            Self::Edge(one, other) | Self::Bridge(_, one, other) => [one, other],
        }
    }

    /// The region on the other side of an edge.
    fn beyond(self, region: RegionId) -> Option<RegionId> {
        match self {
            Self::Edge(one, other) if one == region => Some(other),
            Self::Edge(one, other) if other == region => Some(one),
            _ => None,
        }
    }

    /// Roads in a region begin at the joint for which this is lower.
    fn order(self, region: RegionId) -> (u8, u32, u32) {
        match self {
            Self::Middle(_) => (0, 0, 0),
            Self::Bridge([x, y], ..) => (1, x, y),
            Self::Edge(..) => {
                let beyond = self.beyond(region).map_or(0, |it| it.raw());
                (2, u32::from(u16::MAX - beyond), 0)
            }
        }
    }
}

/// A part of a road. It is in a single region and leads from one joint there to another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Segment {
    pub region: RegionId,
    /// It is the same road from both sides, so they are always in the same order.
    ends: [Joint; 2],
}

impl Segment {
    /// The one that connects two joints of a region.
    pub fn new(region: RegionId, mut ends: [Joint; 2]) -> Self {
        ends.sort_by_key(|joint| joint.order(region));
        Self { region, ends }
    }

    pub fn to_edge(region: RegionId, neighbor: RegionId) -> Self {
        let edge = Joint::edge(region, neighbor);
        Self::new(region, [Joint::Middle(region), edge])
    }

    pub fn across(region: RegionId, one: RegionId, other: RegionId) -> Self {
        Self::new(region, [one, other].map(|it| Joint::edge(region, it)))
    }

    /// The one that connects two joints, if they belong to the same region.
    pub fn between(one: Joint, other: Joint) -> Option<Self> {
        let mut regions = one.regions().into_iter();
        let region = regions.find(|it| other.regions().contains(it))?;
        (one != other).then(|| Self::new(region, [one, other]))
    }

    /// Where it begins and where it ends.
    pub fn ends(&self) -> [Joint; 2] {
        self.ends
    }
}

/// Where the edge between two regions can be crossed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gate {
    pub place: Vec2,
    /// The direction from the region with the lower number to the other one.
    pub ahead: Vec2,
    /// If the edge runs along a river, the bridge that leads over it.
    pub bridge: Option<Crossing>,
}

impl Gate {
    /// Where a road through a region gets to it, and the direction that it has there.
    pub fn seen_from(&self, region: RegionId, neighbor: RegionId) -> (Vec2, Vec2) {
        let is_first = region.raw() < neighbor.raw();
        let ahead = if is_first { self.ahead } else { -self.ahead };
        let place = self.bridge.map_or(self.place, |bridge| {
            let [first, second] = bridge.ends();
            if is_first { first } else { second }
        });
        (place, ahead)
    }
}

/// Why there can't be a bridge at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoBridge {
    /// There is no lake or river.
    NoWater,
    TooWide,
    /// There has to be solid and even ground on both sides, and the water has to go on.
    NoGround,
    /// There is another one already.
    TooClose,
}

/// The ground that something on the map needs for itself, such as a large building. Roads go around
/// it.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Footprint {
    /// A map position.
    pub center: Vec2,
    /// How far it reaches from there, in map pixels.
    pub reach: f32,
}

impl Footprint {
    /// How far outside of it a place is. Inside, that is below 0.
    pub fn distance(&self, place: Vec2) -> f32 {
        self.center.distance(place) - self.reach
    }

    /// Whether it can make a difference for roads in this part of the map.
    pub fn is_near(&self, area: IRect) -> bool {
        let area = Rect::from_corners(area.min.as_vec2(), area.max.as_vec2());
        area.inflate(self.reach + 1.0).contains(self.center)
    }
}

/// What there is to know about a region.
#[derive(Debug, Default)]
pub struct District {
    /// The part of the map that it is on.
    pub area: IRect,
    /// Its middle, unless there is no ground for a road anywhere.
    pub middle: Option<Vec2>,
    /// The regions that one can get to from here, not counting the bridges that are there already.
    neighbors: Vec<RegionId>,
}

/// All joints on a map. They only depend on the map, and on the bridges that have been built. It
/// also knows what else roads have to go around.
pub struct RoadMap {
    pub land: RoadLand,
    regions: Arc<RegionMap>,
    districts: HashMap<RegionId, District>,
    gates: HashMap<Joint, Gate>,
    /// The place that is halfway along each edge.
    halfways: HashMap<Joint, Vec2>,
    /// Those bridges, and the edges that only they lead over.
    built: Vec<Crossing>,
    built_gates: HashMap<Joint, Gate>,
    pub footprints: Vec<Footprint>,
}

/// The pixels of a region: how many there are, all of them added up, and their area.
type Extent = (f64, DVec2, IRect);

/// The place between two neighboring pixels, and the direction from the one that belongs to the
/// region with the lower number to the other one.
type Border = (Vec2, Vec2);

impl RoadMap {
    /// This takes a moment for a large map.
    pub fn new(land: RoadLand, regions: Arc<RegionMap>) -> Self {
        let ids = regions.ids();
        let width = land.size().x as usize;
        let is_land = |region: RegionId| region.kind() == RegionKind::Land;

        let mut extents: HashMap<RegionId, Extent> = HashMap::new();
        let mut borders: HashMap<Joint, Vec<Border>> = HashMap::new();
        for (y, row) in ids.chunks(width).enumerate() {
            let mut x = 0;
            for part in row.chunk_by(PartialEq::eq) {
                let from = IVec2::new(x as i32, y as i32);
                x += part.len();
                if !is_land(part[0]) {
                    continue;
                }
                let to = IVec2::new(x as i32, y as i32 + 1);
                let count = part.len() as f64;
                let new = (0.0, DVec2::ZERO, IRect::EMPTY);
                let (pixels, sum, area) = extents.entry(part[0]).or_insert(new);
                *pixels += count;
                *sum += count * (from + to).as_dvec2() / 2.0;
                *area = area.union(IRect::from_corners(from, to));
            }
        }
        for (index, &region) in ids.iter().enumerate() {
            let is_last = (index + 1) % width == 0;
            for (is_there, step, way) in [(!is_last, 1, Vec2::X), (true, width, Vec2::Y)] {
                let Some(&next) = ids.get(index + step).filter(|_| is_there) else {
                    continue;
                };
                if next == region || !is_land(region) || !is_land(next) {
                    continue;
                }
                let ahead = if region.raw() < next.raw() { way } else { -way };
                let border = borders.entry(Joint::edge(region, next)).or_default();
                border.push((land.middle_of(index) + 0.5 * way, ahead));
            }
        }

        let finder = Finder {
            land: &land,
            region_at: &|place| Some(ids[land.pixel_at(place)?]),
        };
        let halfways: HashMap<Joint, Vec2> = borders
            .iter()
            .map(|(edge, border)| (*edge, halfway(border)))
            .collect();
        let gates: HashMap<Joint, Gate> = borders
            .iter()
            .filter_map(|(edge, border)| Some((*edge, finder.gate(border, halfways[edge])?)))
            .collect();
        let mut districts: HashMap<RegionId, District> = extents
            .into_iter()
            .map(|(region, (count, sum, area))| {
                let middle = finder.middle(region, (sum / count).as_vec2(), area);
                let district = District {
                    area,
                    middle,
                    ..default()
                };
                (region, district)
            })
            .collect();
        for edge in gates.keys() {
            if let Joint::Edge(one, other) = *edge {
                for (region, neighbor) in [(one, other), (other, one)] {
                    if let Some(district) = districts.get_mut(&region) {
                        district.neighbors.push(neighbor);
                    }
                }
            }
        }
        for district in districts.values_mut() {
            district.neighbors.sort_unstable_by_key(|it| it.raw());
        }
        Self {
            land,
            regions,
            districts,
            gates,
            halfways,
            built: Vec::new(),
            built_gates: HashMap::new(),
            footprints: Vec::new(),
        }
    }

    /// Says which bridges there are. Returns the regions where roads could take another way
    /// because of that.
    pub fn set_bridges(&mut self, mut built: Vec<Crossing>) -> HashSet<RegionId> {
        built.sort_by(|a, b| {
            let [a, b] = [a, b].map(|it| it.middle);
            a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y))
        });
        let new = built.iter().filter(|it| !self.built.contains(it));
        let gone = self.built.iter().filter(|it| !built.contains(it));
        let changed: Vec<Vec2> = new.chain(gone).map(|it| it.middle).collect();
        let is_near = |district: &District| {
            let IRect { min, max } = district.area;
            let area = Rect::from_corners(min.as_vec2(), max.as_vec2()).inflate(NEARBY);
            changed.iter().any(|it| area.contains(*it))
        };
        let affected = self.districts.iter().filter(|(_, it)| is_near(it));
        let affected = affected.map(|(region, _)| *region).collect();

        self.built = built;
        let mut gates: HashMap<Joint, Gate> = HashMap::new();
        for joint in self.built.iter().filter_map(|it| self.joint_of(it)) {
            let [one, other] = joint.regions();
            let Some(bridge) = self.bridge(joint).filter(|_| one != other) else {
                continue;
            };
            let gate = Gate {
                place: bridge.middle,
                ahead: bridge.ahead,
                bridge: Some(bridge),
            };
            // A bridge never takes a dry way away. Of several bridges, the one that is the closest
            // to the middle of the edge counts.
            let edge = Joint::edge(one, other);
            if self.gates.contains_key(&edge) {
                continue;
            }
            let middle = self.halfways.get(&edge);
            let away = |gate: &Gate| middle.map_or(0.0, |middle| gate.place.distance(*middle));
            let before = gates.get(&edge);
            if before.is_none_or(|before| away(&gate) < away(before)) {
                gates.insert(edge, gate);
            }
        }
        self.built_gates = gates;
        affected
    }

    /// Says what stands on the map. Returns the same as `set_bridges`.
    pub fn set_footprints(&mut self, footprints: Vec<Footprint>) -> HashSet<RegionId> {
        let new = footprints.iter().filter(|it| !self.footprints.contains(it));
        let gone = self.footprints.iter().filter(|it| !footprints.contains(it));
        let changed: Vec<&Footprint> = new.chain(gone).collect();
        let is_near = |district: &District| changed.iter().any(|it| it.is_near(district.area));
        let affected = self.districts.iter().filter(|(_, it)| is_near(it));
        let affected = affected.map(|(region, _)| *region).collect();
        self.footprints = footprints;
        affected
    }

    /// The joint of a bridge that is there already, as long as roads can get to both of its ends.
    pub fn joint_of(&self, bridge: &Crossing) -> Option<Joint> {
        let [one, other] = bridge.ends().map(|end| {
            let region = self.region_at(end)?;
            self.districts.contains_key(&region).then_some(region)
        });
        let joint = Joint::bridge(bridge, one?, other?);
        self.is_built(bridge).then_some(joint)
    }

    /// The bridge of a joint. It leads from the region with the lower number to the other one.
    pub fn bridge(&self, joint: Joint) -> Option<Crossing> {
        let Joint::Bridge(key, first, _) = joint else {
            return None;
        };
        let bridge = self.built.iter().find(|it| it.key() == key)?;
        let [start, _] = bridge.ends();
        Some(match self.region_at(start) == Some(first) {
            true => *bridge,
            false => bridge.turned(),
        })
    }

    /// The joint that a road really leads to: at some edges, that is a bridge.
    pub fn at_bridge(&self, joint: Joint) -> Joint {
        let bridge = self.built_gates.get(&joint).and_then(|gate| gate.bridge);
        let bridge = bridge.and_then(|bridge| self.joint_of(&bridge));
        bridge.unwrap_or(joint)
    }

    /// The bridges that there are.
    pub fn built(&self) -> &[Crossing] {
        &self.built
    }

    /// Whether a bridge is one of those that are there already.
    pub fn is_built(&self, bridge: &Crossing) -> bool {
        self.built.iter().any(|it| it.key() == bridge.key())
    }

    /// The best bridge close to a place, no further away than `reach`. Nothing can be built where
    /// it isn't free.
    pub fn bridge_at(
        &self,
        place: Vec2,
        reach: f32,
        is_free: impl Fn(Vec2) -> bool,
    ) -> Result<Crossing, NoBridge> {
        let steps = (2.0 * reach).ceil() as i32;
        let around = (-steps..=steps).flat_map(|y| (-steps..=steps).map(move |x| (x, y)));
        let water = around
            .map(|(x, y)| Vec2::new(x as f32, y as f32) / 2.0)
            .filter(|step| step.length() <= reach && self.land.inside_fresh(place + step) > 0.05)
            .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
        let water = place + water.ok_or(NoBridge::NoWater)?;

        let is_solid = |end: &Vec2| {
            let region = self.region_at(*end);
            region.is_some_and(|it| self.districts.contains_key(&it) && self.is_open(it, *end))
                && is_free(*end)
        };
        let can_stand = |it: &Crossing| it.ends().iter().all(is_solid);
        let has_room = |it: &Crossing| !self.built.iter().any(|other| other.is_close(it));
        let best = |is_fine: &dyn Fn(&Crossing) -> bool| {
            Crossing::all(&self.land, std::iter::once(water), &[], is_fine).pop()
        };
        best(&|it| can_stand(it) && has_room(it)).ok_or_else(|| {
            if best(&can_stand).is_some() {
                NoBridge::TooClose
            } else if is_too_wide(&self.land, water) {
                NoBridge::TooWide
            } else {
                NoBridge::NoGround
            }
        })
    }

    /// Whether there are any regions that roads could connect.
    pub fn is_empty(&self) -> bool {
        self.districts.is_empty()
    }

    /// All regions that there can be roads in, in the order of their numbers.
    pub fn regions(&self) -> Vec<RegionId> {
        let mut regions: Vec<RegionId> = self.districts.keys().copied().collect();
        regions.sort_unstable_by_key(|it| it.raw());
        regions
    }

    pub fn district(&self, region: RegionId) -> Option<&District> {
        self.districts.get(&region)
    }

    pub fn region_at(&self, place: Vec2) -> Option<RegionId> {
        self.regions.ids().get(self.land.pixel_at(place)?).copied()
    }

    pub fn gate(&self, edge: Joint) -> Option<&Gate> {
        self.built_gates
            .get(&edge)
            .or_else(|| self.gates.get(&edge))
    }

    /// The regions that one can get to from another one, in the order of their numbers.
    pub fn neighbors(&self, region: RegionId) -> Vec<RegionId> {
        let district = self.district(region);
        let mut neighbors = district.map_or(Vec::new(), |it| it.neighbors.clone());
        for neighbor in self.built_gates.keys().filter_map(|it| it.beyond(region)) {
            if !neighbors.contains(&neighbor) {
                neighbors.push(neighbor);
            }
        }
        neighbors.sort_unstable_by_key(|it| it.raw());
        neighbors
    }

    /// Whether a road through a region can be at a place.
    pub fn is_open(&self, region: RegionId, place: Vec2) -> bool {
        let pixel = self.land.pixel_at(place);
        pixel.is_some_and(|it| self.regions.ids()[it] == region && self.land.effort(it).is_some())
    }

    /// The bridges that lead from one part of a region to another one.
    pub fn bridges_inside(&self, region: RegionId) -> impl Iterator<Item = Crossing> {
        let is_inside = move |it: &Crossing| {
            let ends = it.ends().map(|end| self.region_at(end));
            ends == [Some(region); 2]
        };
        self.built.iter().copied().filter(is_inside)
    }

    /// All joints of a region.
    pub fn joints(&self, region: RegionId) -> Vec<Joint> {
        let Some(district) = self.district(region) else {
            return Vec::new();
        };
        let middle = district.middle.map(|_| Joint::Middle(region));
        let neighbors = self.neighbors(region).into_iter();
        let edges = neighbors.map(|it| Joint::edge(region, it));
        // Where a road over an edge would use a bridge, there is only the joint of the bridge.
        let edges = edges.filter(|edge| !self.built_gates.contains_key(edge));
        let bridges = self.built.iter().filter_map(|it| self.joint_of(it));
        let bridges = bridges.filter(|bridge| bridge.regions().contains(&region));
        middle.into_iter().chain(edges).chain(bridges).collect()
    }

    /// The joints that a segment can lead to from another one.
    pub fn joints_after(&self, joint: Joint) -> Vec<Joint> {
        let regions = joint.regions().into_iter();
        let all = regions.flat_map(|region| self.joints(region));
        let mut found = HashSet::new();
        all.filter(|it| Segment::between(joint, *it).is_some() && found.insert(*it))
            .collect()
    }

    /// Where a joint is, as long as there is no city there.
    pub fn place(&self, joint: Joint) -> Option<Vec2> {
        match joint {
            Joint::Middle(region) => self.district(region)?.middle,
            Joint::Edge(..) => Some(self.gate(joint)?.place),
            Joint::Bridge(..) => Some(self.bridge(joint)?.middle),
        }
    }
}

struct Finder<'a> {
    land: &'a RoadLand,
    region_at: &'a dyn Fn(Vec2) -> Option<RegionId>,
}

impl Finder<'_> {
    /// The best place for a road close to the middle of a region.
    fn middle(&self, region: RegionId, middle: Vec2, area: IRect) -> Option<Vec2> {
        let pixels =
            (area.min.y..area.max.y).flat_map(|y| (area.min.x..area.max.x).map(move |x| (x, y)));
        let places = pixels.map(|(x, y)| Vec2::new(x as f32, y as f32) + 0.5);
        let places = places.filter(|place| (self.region_at)(*place) == Some(region));
        let rated = places.filter_map(|place| {
            let effort = self.land.effort_at(place)?;
            Some((place.distance(middle) + WORTH * effort, place))
        });
        let mut rated: Vec<(f32, Vec2)> = rated.collect();
        let best = rated.iter().min_by(|(a, _), (b, _)| a.total_cmp(b))?.1;
        if !self.is_pocket(best) {
            return Some(best);
        }
        rated.sort_unstable_by(|(a, _), (b, _)| a.total_cmp(b));
        let other = rated.iter().find(|(_, place)| !self.is_pocket(*place));
        Some(other.map_or(best, |(_, place)| *place))
    }

    /// Whether there is only a little ground around a place, with no way out of there.
    fn is_pocket(&self, place: Vec2) -> bool {
        let region = (self.region_at)(place);
        let mut found = vec![place.floor() + 0.5];
        let mut next = 0;
        while next < found.len() && found.len() < POCKET {
            let here = found[next];
            next += 1;
            for step in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
                let there = here + step;
                if (self.region_at)(there) == region
                    && self.land.effort_at(there).is_some()
                    && self.land.climb(here, there).is_some()
                    && !found.contains(&there)
                {
                    found.push(there);
                }
            }
        }
        found.len() < POCKET
    }

    /// How much worse a joint is if there are pockets at its sides.
    fn blocked(&self, sides: [Vec2; 2]) -> f32 {
        let pockets = sides.into_iter().filter(|side| self.is_pocket(*side));
        BEYOND_POCKET * pockets.count() as f32
    }

    /// The best place to get from one region to the other on dry land, close to the middle of
    /// the edge.
    fn gate(&self, border: &[Border], halfway: Vec2) -> Option<Gate> {
        let rated = border.iter().filter_map(|(place, ahead)| {
            let sides = [-0.5, 0.5].map(|side| *place + side * *ahead);
            let [one, other] = sides.map(|side| self.land.effort_at(side));
            let (one, other) = (one?, other?);
            self.land.climb(sides[0], sides[1])?;
            let gate = Gate {
                place: *place,
                ahead: direction_at(border, *place),
                bridge: None,
            };
            // A road goes straight ahead for a while.
            let ahead = [-1.0, 1.0].map(|side| *place + side * gate.ahead);
            let blocked = ahead
                .iter()
                .filter(|it| self.land.effort_at(**it).is_none());
            let away = place.distance(halfway)
                + WORTH * (one + other) / 2.0
                + BLOCKED * blocked.count() as f32
                + self.blocked(sides);
            Some((away, gate))
        });
        let best = rated.min_by(|(a, _), (b, _)| a.total_cmp(b));
        best.map(|(_, gate)| gate)
    }
}

/// The place that is halfway along a border.
fn halfway(border: &[Border]) -> Vec2 {
    let places = || border.iter().map(|(place, _)| *place);
    let farthest_from = |from: Vec2| {
        let farther = |a: &Vec2, b: &Vec2| a.distance(from).total_cmp(&b.distance(from));
        places().max_by(farther).unwrap_or(from)
    };
    let middle = places().sum::<Vec2>() / border.len() as f32;
    let one = farthest_from(middle);
    let along = farthest_from(one) - one;
    let mut places: Vec<Vec2> = places().collect();
    places.sort_by(|a, b| a.dot(along).total_cmp(&b.dot(along)));
    places[places.len() / 2]
}

/// The direction that leads straight across a border at one of its places.
fn direction_at(border: &[Border], place: Vec2) -> Vec2 {
    let near = border.iter().filter(|(it, _)| it.distance(place) < AROUND);
    let sum: Vec2 = near.map(|(_, ahead)| *ahead).sum();
    let own = border.iter().find(|(it, _)| *it == place);
    sum.normalize_or(own.map_or(Vec2::X, |(_, ahead)| *ahead))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        map::WorldMap,
        road_land::tests::{five_regions, flat_map, region},
    };

    fn road_map(map: &WorldMap) -> RoadMap {
        RoadMap::new(RoadLand::new(map), map.regions().clone())
    }

    fn edge(one: usize, other: usize) -> Joint {
        Joint::edge(region(one), region(other))
    }

    #[test]
    fn joints_are_in_the_middle() {
        let map = road_map(&five_regions());
        assert_eq!(map.regions(), [1, 2, 3, 4, 5].map(region));
        for (number, x, y) in [(1, 20.0, 20.0), (2, 60.0, 20.0), (3, 100.0, 20.0)] {
            let middle = map.place(Joint::Middle(region(number))).unwrap();
            assert!(middle.distance(Vec2::new(x, y)) < 2.0, "{middle}");
            assert_eq!(map.region_at(middle), Some(region(number)));
            assert!(map.is_open(region(number), middle));
        }
        let gate = map.gate(edge(3, 2)).unwrap();
        assert!(gate.place.distance(Vec2::new(80.0, 20.0)) < 3.0);
        assert!(gate.ahead.x > 0.95 && gate.bridge.is_none());
        // There is only one way through the mountains.
        let pass = map.gate(edge(2, 5)).unwrap();
        assert!(pass.place.distance(Vec2::new(64.0, 40.0)) < 2.0);

        let neighbors = |number| map.neighbors(region(number));
        // There is a river in between, and no bridge.
        assert_eq!(neighbors(1), []);
        assert_eq!(neighbors(2), [3, 5].map(region));
        assert_eq!(neighbors(3), [region(2)]);
        assert_eq!(neighbors(4), []);
        assert_eq!(
            map.joints(region(3)),
            [Joint::Middle(region(3)), edge(2, 3)]
        );
        let sea = map.region_at(Vec2::new(100.0, 60.0)).unwrap();
        assert!(map.joints(sea).is_empty() && map.bridges_inside(sea).next().is_none());
    }

    #[test]
    fn a_river_between_two_regions_needs_a_bridge() {
        let mut map = road_map(&five_regions());
        assert_eq!(map.gate(edge(1, 2)), None);
        assert_eq!(map.place(edge(1, 2)), None);
        let bridge = map.bridge_at(Vec2::new(40.0, 20.0), 2.0, |_| true);
        map.set_bridges(vec![bridge.unwrap()]);
        let gate = map.gate(edge(1, 2)).unwrap();
        assert!(gate.place.distance(Vec2::new(40.0, 20.0)) < 3.0);
        let bridge = gate.bridge.unwrap();
        assert!((2.5..4.0).contains(&bridge.width));
        for (here, there, sign) in [(1, 2, 1.0), (2, 1, -1.0)] {
            let (place, ahead) = gate.seen_from(region(here), region(there));
            assert!(map.is_open(region(here), place));
            assert!(sign * ahead.x > 0.9);
            // From there, it leads to the bridge.
            assert!((gate.place - place).normalize().dot(ahead) > 0.99);
        }
    }

    #[test]
    fn a_river_in_a_region_needs_a_bridge() {
        let mut map = road_map(&five_regions());
        let inside = |map: &RoadMap, number| {
            let bridges = map.bridges_inside(region(number));
            bridges.collect::<Vec<_>>()
        };
        assert_eq!(inside(&map, 3), []);
        let bridge = map.bridge_at(Vec2::new(93.0, 20.0), 2.0, |_| true);
        let bridge = bridge.unwrap();
        assert!((bridge.middle.x - 93.0).abs() < 0.5);
        let ends = bridge.ends();
        assert!(ends.iter().all(|end| map.is_open(region(3), *end)));
        map.set_bridges(vec![bridge]);
        assert_eq!(inside(&map, 3), [bridge]);
        assert_eq!(inside(&map, 2), []);
    }

    #[test]
    fn says_why_there_is_no_bridge() {
        let map = road_map(&five_regions());
        let at = |x, y| map.bridge_at(Vec2::new(x, y), 2.0, |_| true);
        let bridge = at(94.0, 20.0).unwrap();
        assert!(bridge.middle.distance(Vec2::new(93.0, 20.0)) < 2.0);
        assert_eq!(at(20.0, 15.0), Err(NoBridge::NoWater));
        assert_eq!(at(20.0, 40.0), Err(NoBridge::TooWide));
        // The mountains are too close to the river there.
        let is_high = |place: Vec2| place.x > 32.0;
        let river = |place: Vec2| 1.5 - (place.x - 30.0).abs();
        let gorge = flat_map(UVec2::new(60, 60), river, is_high, |_| 1);
        let gorge = road_map(&gorge).bridge_at(Vec2::splat(30.0), 2.0, |_| true);
        assert_eq!(gorge, Err(NoBridge::NoGround));
        let nowhere = map.bridge_at(Vec2::new(94.0, 20.0), 2.0, |_| false);
        assert_eq!(nowhere, Err(NoBridge::NoGround));
    }

    #[test]
    fn bridges_move_the_joints() {
        let mut map = road_map(&five_regions());
        let at = |map: &RoadMap, x, y| map.bridge_at(Vec2::new(x, y), 2.0, |_| true).unwrap();
        let [far, near, inside] = [(40.0, 5.0), (40.0, 14.0), (93.0, 30.0)];
        let [far, near, inside] = [far, near, inside].map(|(x, y)| at(&map, x, y));
        let affected = map.set_bridges(vec![inside, near.turned(), far]);
        assert!([1, 2, 3].map(region).iter().all(|it| affected.contains(it)));
        assert!(affected.len() < 5);
        assert!([far, near, inside].iter().all(|it| map.is_built(it)));

        // The one closer to the middle counts, whichever way it was built.
        let gate = *map.gate(edge(1, 2)).unwrap();
        assert_eq!(gate.place, near.middle);
        for (here, there) in [(1, 2), (2, 1)] {
            let (place, _) = gate.seen_from(region(here), region(there));
            assert_eq!(map.region_at(place), Some(region(here)));
        }
        let crossings: Vec<_> = map.bridges_inside(region(3)).collect();
        assert_eq!(crossings, [inside]);

        // All three are joints now, instead of the edge.
        let [far, near, inside] = [far, near, inside].map(|it| map.joint_of(&it).unwrap());
        assert_eq!(far.regions(), [1, 2].map(region));
        assert_eq!(inside.regions(), [region(3); 2]);
        assert_eq!(map.at_bridge(edge(1, 2)), near);
        assert_eq!(map.at_bridge(edge(2, 3)), edge(2, 3));
        let middle = |number| Joint::Middle(region(number));
        assert_eq!(map.joints(region(1)), [middle(1), far, near]);
        assert_eq!(map.joints(region(3)), [middle(3), edge(2, 3), inside]);
        let after = [middle(1), near, middle(2), edge(2, 3), edge(2, 5)];
        assert_eq!(map.joints_after(far), after);
        assert_eq!(map.joints_after(inside), [middle(3), edge(2, 3)]);
        for joint in [far, near, inside] {
            let bridge = map.bridge(joint).unwrap();
            assert_eq!(map.place(joint), Some(bridge.middle));
            let ends = bridge.ends().map(|end| map.region_at(end).unwrap());
            assert_eq!(ends, joint.regions());
        }
        let built = [far, near, inside].map(|it| map.bridge(it).unwrap());

        let [far, near, there] = built;
        assert!(map.set_bridges(vec![far, there, near]).contains(&region(1)));
        assert!(map.set_bridges(vec![there, near, far]).is_empty());
        assert!(!map.set_bridges(Vec::new()).is_empty());
        assert_eq!(map.gate(edge(1, 2)), None);
        // Without the bridges, their joints lead nowhere.
        assert_eq!(map.joint_of(&far), None);
        assert_eq!(map.place(inside), None);
        assert_eq!(map.joints(region(1)), [middle(1)]);
    }

    #[test]
    fn a_bridge_can_open_a_new_way() {
        // There are mountains along the river, except in the far north.
        let fresh = |place: Vec2| 1.5 - (place.x - 100.0).abs();
        let is_high = |place: Vec2| place.y > 10.0 && (place.x - 100.0).abs() < 5.0;
        let number = |place: Vec2| 1 + usize::from(place.x > 100.0);
        let map = flat_map(UVec2::new(200, 200), fresh, is_high, number);
        let mut map = road_map(&map);
        assert!(map.neighbors(region(1)).is_empty());
        let bridge = map.bridge_at(Vec2::new(100.0, 5.0), 2.0, |_| true).unwrap();
        map.set_bridges(vec![bridge]);
        assert_eq!(map.neighbors(region(1)), [region(2)]);
        let joints = [Joint::Middle(region(2)), map.joint_of(&bridge).unwrap()];
        assert_eq!(map.joints(region(2)), joints);
        assert_eq!(map.place(edge(1, 2)), Some(bridge.middle));
    }

    #[test]
    fn a_bridge_takes_no_dry_way_away() {
        // The river between the two regions ends halfway.
        let fresh = |place: Vec2| {
            let river = 1.5 - (place.x - 100.0).abs();
            river.min(100.0 - place.y)
        };
        let number = |place: Vec2| 1 + usize::from(place.x > 100.0);
        let map = flat_map(UVec2::new(200, 200), fresh, |_| false, number);
        let mut map = road_map(&map);
        let dry = *map.gate(edge(1, 2)).unwrap();
        assert!(dry.bridge.is_none());
        let bridge = map
            .bridge_at(Vec2::new(100.0, 40.0), 2.0, |_| true)
            .unwrap();
        map.set_bridges(vec![bridge]);
        assert_eq!(map.gate(edge(1, 2)), Some(&dry));
        // Both can be used.
        let joint = map.joint_of(&bridge).unwrap();
        let joints = [Joint::Middle(region(1)), edge(1, 2), joint];
        assert_eq!(map.joints(region(1)), joints);
        assert_eq!(map.at_bridge(edge(1, 2)), edge(1, 2));
    }

    #[test]
    fn segments_connect_the_joints_of_a_region() {
        let [one, two, three, five] = [1, 2, 3, 5].map(region);
        let middle = Joint::Middle(two);
        assert_eq!(
            Segment::between(middle, edge(1, 2)),
            Some(Segment::to_edge(two, one))
        );
        let across = Segment::across(two, three, one);
        assert_eq!(across, Segment::across(two, one, three));
        assert_eq!(Segment::between(edge(1, 2), edge(3, 2)), Some(across));
        assert_eq!(Segment::between(edge(3, 2), edge(1, 2)), Some(across));
        for (from, to) in [
            (middle, middle),
            (middle, Joint::Middle(three)),
            (middle, edge(1, 4)),
            (edge(1, 2), edge(1, 2)),
            (edge(1, 2), edge(3, 5)),
        ] {
            assert_eq!(Segment::between(from, to), None);
        }
        let bridge = Joint::Bridge([7, 7], two, three);
        for (from, region) in [(middle, two), (edge(1, 2), two), (edge(3, 5), three)] {
            let segment = Segment::between(from, bridge).unwrap();
            assert_eq!(segment.region, region);
            assert_eq!(Segment::between(bridge, from), Some(segment));
        }
        assert_eq!(Segment::between(Joint::Middle(one), bridge), None);

        let map = road_map(&five_regions());
        for joint in map.regions().into_iter().flat_map(|it| map.joints(it)) {
            for other in map.joints_after(joint) {
                let segment = Segment::between(joint, other).unwrap();
                let ends = segment.ends();
                assert!(ends == [joint, other] || ends == [other, joint]);
                assert!(map.joints_after(other).contains(&joint));
            }
        }
        let after = map.joints_after(edge(1, 2));
        let expected = [
            Joint::Middle(one),
            middle,
            edge(2, 3),
            Joint::edge(two, five),
        ];
        assert_eq!(after, expected);
    }

    #[test]
    fn nobody_builds_a_road_into_a_hollow() {
        // The middle is surrounded by mountains.
        let middle = Vec2::splat(30.0);
        let is_high = |place: Vec2| (3.0..5.0).contains(&place.distance(middle));
        let map = flat_map(UVec2::new(60, 60), |_| -9.0, is_high, |_| 1);
        let place = road_map(&map).place(Joint::Middle(region(1))).unwrap();
        assert!((5.0..9.0).contains(&place.distance(middle)), "{place}");
        let map = flat_map(UVec2::new(60, 60), |_| -9.0, |_| false, |_| 1);
        let place = road_map(&map).place(Joint::Middle(region(1))).unwrap();
        assert!(place.distance(middle) < 2.0, "{place}");
        // There is nothing to connect on a map without regions.
        let sea = flat_map(UVec2::new(60, 60), |_| -9.0, |_| false, |_| 0);
        assert!(road_map(&sea).is_empty());
    }
}
