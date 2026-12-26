//! How a road gets from one joint to another one. It takes the way that is the easiest to build,
//! around water, mountains and steep slopes. It only gets over water on a bridge that the program
//! has built. Without one, there may be no way at all.
//!
//! The same road always takes the same way on a map, no matter which other roads there are. Only
//! cities, bridges and large buildings make a difference: a road goes around the houses and ends at
//! one of the streets, it uses a bridge if the way over it is the better one, and it goes around
//! everything else that stands there.

use std::{
    cmp::{Ordering, Reverse},
    collections::{BinaryHeap, HashMap},
};

use bevy::prelude::*;

use crate::{
    city_plan::CityPlan,
    crossing::Crossing,
    region::RegionId,
    road_map::{Footprint, Joint, RoadMap, Segment},
};

/// How far apart the places on a road are, in map pixels.
const STEP: f32 = 0.5;

/// How far a road goes straight ahead behind an edge or a bridge, in map pixels.
const AHEAD: f32 = 0.9;

/// How much more it takes to build where a city has its houses, or will have them some day. It is
/// the same for other buildings.
const HOUSES: f32 = 12.0;

/// How much it takes to use a street of a city instead, for each map pixel. Nothing is easier.
const STREET: f32 = EASIEST;
const EASIEST: f32 = 0.5;

/// How long the straight parts of a road can be, in map pixels, and how much more they can take
/// than the easiest way.
const STRAIGHT: f32 = 14.0;
const LAZY: f32 = 1.03;

/// How often its bends are cut a little shorter, and how often they are made smoother after that.
const SHORTER: usize = 30;
const SMOOTHER: usize = 60;

/// How much more it can take to build there than usual, so that it can cut a corner.
const CORNER: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Waypoint {
    /// A map position.
    pub place: Vec2,
    /// Whether the way to the next one is on a bridge.
    pub is_bridge: bool,
}

impl Waypoint {
    pub fn on_ground(place: Vec2) -> Self {
        Self {
            place,
            is_bridge: false,
        }
    }
}

/// The way that a road takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Course {
    /// From one end to the other, in the same order as in `Segment::ends`.
    pub places: Vec<Waypoint>,
    pub bridges: Vec<Crossing>,
}

impl Course {
    /// The best way for a road. A city in its region makes a difference. There is none if there
    /// is no way at all.
    pub fn find(map: &RoadMap, segment: Segment, city: Option<&CityPlan>) -> Option<Self> {
        let region = segment.region;
        let [first, last] = segment.ends();
        let finder = Finder::new(map, region, city)?;
        // The search has to know about how far away the goals are.
        let (aim, goals) = match (first, city) {
            (Joint::Middle(_), Some(city)) => {
                // Streets lead to the middle, so no goal is any better than being there.
                (city.middle(), finder.streets(city))
            }
            _ => {
                let ends = finder.ends(first);
                let aim = ends.iter().map(|end| end.place).sum::<Vec2>() / ends.len() as f32;
                let ends = ends.into_iter();
                let goals = ends.map(|end| (end, EASIEST * end.place.distance(aim)));
                (aim, goals.collect())
            }
        };
        if goals.is_empty() {
            return None;
        }
        // A road gets to a bridge from the side that is easier to reach.
        let starts = finder.ends(last).into_iter();
        let ways = starts.filter_map(|start| Some((finder.way(&start, &goals, aim)?, start)));
        let ((_, mut goal, way), start) = ways.min_by(|(a, _), (b, _)| a.0.total_cmp(&b.0))?;
        // It can also come from the side of a street.
        if goal.bridge.is_none()
            && let Some(ahead) = goal.ahead
            && let Some(next) = way[0].0.iter().find(|it| it.distance(goal.place) > 2.0)
            && (next - goal.place).dot(ahead) < 0.0
            && city.is_some()
        {
            goal.ahead = None;
        }
        Some(finder.build(&goal, way, &start))
    }

    /// How long it is, in map pixels.
    pub fn length(&self) -> f32 {
        let ways = self.places.windows(2);
        ways.map(|ends| ends[0].place.distance(ends[1].place)).sum()
    }
}

/// Which joints of a region roads can connect through it. Water without a bridge is in the way, for
/// example.
pub fn links(map: &RoadMap, region: RegionId, city: Option<&CityPlan>) -> Vec<[Joint; 2]> {
    let Some(finder) = Finder::new(map, region, city) else {
        return Vec::new();
    };
    let parts = finder.parts();
    let joints = map.joints(region);
    // The parts of the region that each of them can be reached from.
    let reached: Vec<Vec<usize>> = joints
        .iter()
        .map(|joint| {
            let ends = match (joint, city) {
                (Joint::Middle(_), Some(city)) => {
                    let streets = finder.streets(city).into_iter();
                    streets.map(|(end, _)| end).collect()
                }
                _ => finder.ends(*joint),
            };
            let pixels = ends.iter().filter_map(|end| finder.pixel_near(end));
            pixels.map(|pixel| parts[pixel]).collect()
        })
        .collect();
    let mut links = Vec::new();
    for (number, one) in joints.iter().enumerate() {
        for (other_number, other) in joints.iter().enumerate().skip(number + 1) {
            let is_here = Segment::between(*one, *other).is_some_and(|it| it.region == region);
            let is_reached = reached[number]
                .iter()
                .any(|part| reached[other_number].contains(part));
            if is_here && is_reached {
                links.push([*one, *other]);
            }
        }
    }
    links
}

/// Where a part of a road begins or ends.
#[derive(Clone, Copy, Debug)]
struct End {
    place: Vec2,
    /// The direction that it has there, away from this end. Not all of them have one.
    ahead: Option<Vec2>,
    /// The bridge behind it, if the road goes on until the middle of one, and that middle.
    bridge: Option<(Vec2, Crossing)>,
}

impl End {
    fn open(place: Vec2) -> Self {
        Self {
            place,
            ahead: None,
            bridge: None,
        }
    }

    /// The first places of a road, all on a straight line.
    fn guide(&self) -> Vec<Vec2> {
        let steps = (AHEAD / STEP).round() as usize;
        let ahead = self.ahead.map(|ahead| {
            (1..=steps).map(move |step| self.place + AHEAD * step as f32 / steps as f32 * ahead)
        });
        let ahead = ahead.into_iter().flatten();
        std::iter::once(self.place).chain(ahead).collect()
    }

    /// Whether a road that has begun like that would have to turn around to get to a place.
    fn is_behind(&self, place: Vec2) -> bool {
        let way = place - self.place;
        match self.ahead {
            Some(ahead) => way.length() < 3.0 && way.dot(ahead) < AHEAD + 0.4,
            None => way.length() < 0.8,
        }
    }
}

/// A pixel that the search has to go on from.
struct Next {
    /// How much it would take to get to the goal this way, at least.
    toll: f32,
    pixel: usize,
}

impl PartialEq for Next {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Next {}

impl PartialOrd for Next {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Next {
    fn cmp(&self, other: &Self) -> Ordering {
        let tolls = self.toll.total_cmp(&other.toll);
        tolls.then(self.pixel.cmp(&other.pixel))
    }
}

/// The places on the way from the goal back to the start. Between two parts, there is a bridge.
type Way = Vec<(Vec<Vec2>, Option<Crossing>)>;

struct Finder<'a> {
    map: &'a RoadMap,
    region: RegionId,
    /// The part of the map that the region is on. Pixels have numbers that count from there.
    area: IRect,
    /// How much it takes to build on each of them, or 0 if that isn't possible.
    efforts: Vec<f32>,
    /// What it has to go around.
    footprints: Vec<Footprint>,
}

impl<'a> Finder<'a> {
    fn new(map: &'a RoadMap, region: RegionId, city: Option<&CityPlan>) -> Option<Self> {
        let area = map.district(region)?.area;
        let size = area.size().as_uvec2();
        let footprints = map.footprints.iter().filter(|it| it.is_near(area));
        let mut finder = Self {
            map,
            region,
            area,
            efforts: vec![0.0; size.element_product() as usize],
            footprints: footprints.copied().collect(),
        };
        for pixel in 0..finder.efforts.len() {
            let place = finder.middle_of(pixel);
            if map.is_open(region, place) {
                finder.efforts[pixel] = map.land.effort_at(place)?;
            }
        }
        for ground in city.into_iter().flat_map(CityPlan::ground) {
            let reach = ground.size.length() / 2.0 + 1.0;
            let from = (ground.middle - reach).floor().as_ivec2();
            let to = (ground.middle + reach).ceil().as_ivec2();
            for (x, y) in (from.y..to.y).flat_map(|y| (from.x..to.x).map(move |x| (x, y))) {
                let place = Vec2::new(x as f32, y as f32) + 0.5;
                if ground.distance(place) < 0.4
                    && let Some(pixel) = finder.pixel(place)
                {
                    let effort = map.land.effort_at(place)?;
                    finder.efforts[pixel] = HOUSES * effort;
                }
            }
        }
        for pixel in 0..finder.efforts.len() {
            let place = finder.middle_of(pixel);
            if finder.footprints.iter().any(|it| it.distance(place) < 0.5) {
                finder.efforts[pixel] *= HOUSES;
            }
        }
        Some(finder)
    }

    /// Where a road can get to a joint. A bridge has two sides, and both can be in the region.
    fn ends(&self, joint: Joint) -> Vec<End> {
        let neighbor = match joint {
            Joint::Middle(_) => {
                let place = self.map.place(joint);
                return place.map(End::open).into_iter().collect();
            }
            Joint::Bridge(..) => {
                let bridge = self.map.bridge(joint).into_iter();
                let sides = bridge.flat_map(|bridge| [bridge, bridge.turned()]);
                let sides = sides.map(|bridge| End {
                    place: bridge.ends()[0],
                    ahead: Some(-bridge.ahead),
                    bridge: Some((bridge.middle, bridge)),
                });
                let is_here = |end: &End| self.map.region_at(end.place) == Some(self.region);
                return sides.filter(is_here).collect();
            }
            Joint::Edge(one, other) if one == self.region => other,
            Joint::Edge(one, _) => one,
        };
        let end = self.map.gate(joint).map(|gate| {
            let (place, out) = gate.seen_from(self.region, neighbor);
            End {
                place,
                ahead: Some(-out),
                bridge: gate.bridge.map(|bridge| (gate.place, bridge)),
            }
        });
        end.into_iter().collect()
    }

    /// Where a road can get to the streets of a city, and how much it takes to use those.
    fn streets(&self, city: &CityPlan) -> Vec<(End, f32)> {
        let stops = city.stops();
        let stops = stops.filter(|stop| self.map.is_open(self.region, stop.place));
        // Where there is something else, the city can't build its streets.
        let is_free = |place: Vec2| self.footprints.iter().all(|it| it.distance(place) > 0.0);
        let stops = stops.filter(|stop| {
            let way = city.way_in(stop.place, 0);
            self.footprints.is_empty() || way.into_iter().flatten().all(is_free)
        });
        let ends = stops.map(|stop| {
            let end = End {
                ahead: stop.out,
                ..End::open(stop.place)
            };
            (end, STREET * stop.way)
        });
        ends.collect()
    }

    /// The bridges that lead from each pixel to another one, in both directions.
    fn bridges(&self) -> HashMap<usize, Vec<(usize, Crossing)>> {
        let mut bridges: HashMap<usize, Vec<(usize, Crossing)>> = HashMap::new();
        for crossing in self.map.bridges_inside(self.region) {
            for crossing in [crossing, crossing.turned()] {
                let [from, to] = crossing.ends().map(|end| self.pixel(end));
                if let (Some(from), Some(to)) = (from, to) {
                    bridges.entry(from).or_default().push((to, crossing));
                }
            }
        }
        bridges
    }

    /// A number for each pixel. It is the same for those that a road can get to from each other.
    fn parts(&self) -> Vec<usize> {
        let bridges = self.bridges();
        let mut parts = vec![usize::MAX; self.efforts.len()];
        for first in 0..self.efforts.len() {
            if self.efforts[first] <= 0.0 || parts[first] != usize::MAX {
                continue;
            }
            parts[first] = first;
            let mut next = vec![first];
            while let Some(pixel) = next.pop() {
                let steps = self.steps(pixel).map(|(there, _)| there);
                let over = bridges.get(&pixel).into_iter().flatten();
                for there in steps.chain(over.map(|(there, _)| *there)) {
                    if parts[there] == usize::MAX {
                        parts[there] = first;
                        next.push(there);
                    }
                }
            }
        }
        parts
    }

    /// The number of an open pixel in the region.
    fn pixel(&self, place: Vec2) -> Option<usize> {
        let pixel = place.floor().as_ivec2();
        if pixel.cmplt(self.area.min).any() || pixel.cmpge(self.area.max).any() {
            return None;
        }
        let pixel = pixel - self.area.min;
        let pixel = (pixel.y * self.area.width() + pixel.x) as usize;
        (self.efforts[pixel] > 0.0).then_some(pixel)
    }

    fn middle_of(&self, pixel: usize) -> Vec2 {
        let width = self.area.width() as usize;
        let pixel = IVec2::new((pixel % width) as i32, (pixel / width) as i32);
        (self.area.min + pixel).as_vec2() + 0.5
    }

    /// The open pixel closest to an end.
    fn pixel_near(&self, end: &End) -> Option<usize> {
        let place = end.place + end.ahead.map_or(Vec2::ZERO, |ahead| 0.6 * ahead);
        let around = (-1..=1).flat_map(|y| (-1..=1).map(move |x| Vec2::new(x as f32, y as f32)));
        let pixels = around.filter_map(|step| self.pixel(place + step));
        let away = |pixel: &usize| self.middle_of(*pixel).distance(place);
        pixels.min_by(|a, b| away(a).total_cmp(&away(b)))
    }

    /// How much it takes to build on a map pixel at a place, if that is possible.
    fn effort(&self, place: Vec2) -> Option<f32> {
        Some(self.efforts[self.pixel(place)?])
    }

    /// How much it takes to build a road straight from one place to another, if that is possible.
    fn toll(&self, from: Vec2, to: Vec2) -> Option<f32> {
        let length = from.distance(to);
        let steps = (length / STEP).ceil().max(1.0) as usize;
        let place = |step: usize| from.lerp(to, step as f32 / steps as f32);
        let mut toll = 0.0;
        for step in 0..steps {
            let [here, there] = [place(step), place(step + 1)];
            let effort = f32::midpoint(self.effort(here)?, self.effort(there)?);
            toll += effort * self.map.land.climb(here, there)?;
        }
        Some(toll * length / steps as f32)
    }

    /// Finds the easiest way from one of the goals to the start, and how much it takes. The search
    /// goes the other way, from the start to the goal that takes the least, together with what the
    /// goal itself takes. It takes at least as much to get to any of them as to go straight to
    /// `aim` on easy ground.
    fn way(&self, start: &End, goals: &[(End, f32)], aim: Vec2) -> Option<(f32, End, Way)> {
        let first = self.pixel_near(start)?;
        let mut goals_at: HashMap<usize, (f32, End)> = HashMap::new();
        for (goal, toll) in goals {
            let Some(pixel) = self.pixel_near(goal) else {
                continue;
            };
            let toll = toll + self.middle_of(pixel).distance(goal.place);
            if goals_at.get(&pixel).is_none_or(|(least, _)| toll < *least) {
                goals_at.insert(pixel, (toll, *goal));
            }
        }
        let at_least = |pixel: usize| EASIEST * self.middle_of(pixel).distance(aim);

        let bridges = self.bridges();

        let mut tolls = vec![f32::INFINITY; self.efforts.len()];
        // Where it came from, and the bridges that it came over.
        let mut before = vec![first as u32; self.efforts.len()];
        let mut crossed: HashMap<usize, Crossing> = HashMap::new();
        let mut next = BinaryHeap::new();
        tolls[first] = 0.0;
        next.push(Reverse(Next {
            toll: at_least(first),
            pixel: first,
        }));
        let mut best: Option<(f32, End, usize)> = None;
        while let Some(Reverse(Next { toll, pixel })) = next.pop() {
            if best.is_some_and(|(least, ..)| toll >= least) {
                break;
            }
            let here = tolls[pixel];
            if toll > here + at_least(pixel) + 1e-3 {
                // There was a better way since.
                continue;
            }
            if let Some((last, goal)) = goals_at.get(&pixel)
                && best.is_none_or(|(least, ..)| here + last < least)
            {
                best = Some((here + last, *goal, pixel));
            }
            let mut reach = |there: usize, toll: f32, bridge: Option<Crossing>| {
                if here + toll >= tolls[there] {
                    return;
                }
                tolls[there] = here + toll;
                before[there] = pixel as u32;
                match bridge {
                    Some(bridge) => crossed.insert(there, bridge),
                    None => crossed.remove(&there),
                };
                next.push(Reverse(Next {
                    toll: here + toll + at_least(there),
                    pixel: there,
                }));
            };
            for (there, toll) in self.steps(pixel) {
                reach(there, toll, None);
            }
            for (there, bridge) in bridges.get(&pixel).into_iter().flatten() {
                reach(*there, bridge.length(), Some(*bridge));
            }
        }

        let (toll, goal, mut pixel) = best?;
        let mut way: Way = vec![(Vec::new(), None)];
        loop {
            let part = way.len() - 1;
            way[part].0.push(self.middle_of(pixel));
            if pixel == first {
                return Some((toll, goal, way));
            }
            if let Some(bridge) = crossed.get(&pixel) {
                // From there, it leads in the other direction.
                way[part].1 = Some(bridge.turned());
                way.push((Vec::new(), None));
            }
            pixel = before[pixel] as usize;
        }
    }

    /// The pixels around one, and how much it takes to get there.
    fn steps(&self, pixel: usize) -> impl Iterator<Item = (usize, f32)> {
        const AROUND: [(i32, i32); 8] = [
            (-1, 0),
            (1, 0),
            (0, -1),
            (0, 1),
            (-1, -1),
            (1, -1),
            (-1, 1),
            (1, 1),
        ];
        let from = self.middle_of(pixel);
        let here = self.efforts[pixel];
        AROUND.into_iter().filter_map(move |(x, y)| {
            let step = Vec2::new(x as f32, y as f32);
            let to = from + step;
            let there = self.pixel(to)?;
            // There could be a river between two pixels that only touch at a corner.
            let sides = [Vec2::new(step.x, 0.0), Vec2::new(0.0, step.y)];
            let land = &self.map.land;
            if x != 0 && y != 0 && sides.iter().any(|it| land.inside_fresh(from + it) >= 0.0) {
                return None;
            }
            let effort = f32::midpoint(here, self.efforts[there]);
            Some((there, effort * step.length() * land.climb(from, to)?))
        })
    }

    /// Turns the pixels into a road that one would like to use.
    fn build(&self, goal: &End, way: Way, start: &End) -> Course {
        let mut places = Vec::new();
        let mut bridges = Vec::new();
        if let Some((middle, bridge)) = goal.bridge {
            bridges.push(bridge);
            places.push(Waypoint {
                place: middle,
                is_bridge: true,
            });
        }
        let mut from = *goal;
        for (pixels, bridge) in way {
            let to = bridge.map_or(*start, |bridge| End {
                place: bridge.ends()[0],
                ahead: Some(-bridge.ahead),
                bridge: None,
            });
            let part = self.smooth(&from, &pixels, &to);
            places.extend(part.into_iter().map(Waypoint::on_ground));
            if let Some(bridge) = bridge {
                if let Some(last) = places.last_mut() {
                    last.is_bridge = true;
                }
                bridges.push(bridge);
                from = End {
                    place: bridge.ends()[1],
                    ahead: Some(bridge.ahead),
                    bridge: None,
                };
            }
        }
        if let Some((middle, bridge)) = start.bridge {
            bridges.push(bridge);
            if let Some(last) = places.last_mut() {
                last.is_bridge = true;
            }
            places.push(Waypoint::on_ground(middle));
        }
        Course { places, bridges }
    }

    /// The part of a road from one end to another one, along some pixels.
    fn smooth(&self, from: &End, pixels: &[Vec2], to: &End) -> Vec<Vec2> {
        let mut first = from.guide();
        let mut last = to.guide();
        last.reverse();
        let room = from.place.distance(to.place);
        if room < 2.0 * AHEAD {
            // Both ends are too close to each other for that.
            first.truncate(1);
            last.drain(..last.len() - 1);
        }
        let start = pixels.iter().take_while(|it| from.is_behind(**it)).count();
        let pixels = &pixels[start..];
        let end = pixels.iter().rev().take_while(|it| to.is_behind(**it));
        let pixels = &pixels[..pixels.len() - end.count()];

        let mut rough = vec![first[first.len() - 1]];
        rough.extend(pixels);
        rough.push(last[0]);
        let straight = self.straighten(&rough);
        // The first and the last step stay the way they are.
        let [start, end] = [first.len().min(2), last.len().min(2)];
        let mut places = first;
        places.extend(even(&straight).into_iter().skip(1));
        places.extend(last.into_iter().skip(1));
        let loose = start..places.len() - end;
        self.round_off(&mut places, loose);
        places
    }

    /// Leaves out places where the straight way between others isn't any worse.
    fn straighten(&self, places: &[Vec2]) -> Vec<Vec2> {
        // Where a road doesn't belong, it doesn't stay if there is another way.
        const NEVER: f32 = 100.0;
        let mut tolls = vec![0.0];
        for ends in places.windows(2) {
            let toll = self.toll(ends[0], ends[1]).unwrap_or(NEVER);
            tolls.push(tolls[tolls.len() - 1] + toll);
        }
        let mut straight = vec![places[0]];
        let mut here = 0;
        while here + 1 < places.len() {
            let near = (here + 1..places.len())
                .take_while(|there| places[*there].distance(places[here]) < STRAIGHT);
            let is_good = |there: &usize| {
                let toll = self.toll(places[here], places[*there]);
                toll.is_some_and(|toll| toll <= LAZY * (tolls[*there] - tolls[here]) + 0.05)
            };
            let near: Vec<usize> = near.collect();
            here = near.into_iter().rev().find(is_good).unwrap_or(here + 1);
            straight.push(places[here]);
        }
        straight
    }

    /// Moves places to where the bends between them are smaller, as long as a road can be there.
    fn round_off(&self, places: &mut [Vec2], loose: std::ops::Range<usize>) {
        for round in 0..SHORTER + SMOOTHER {
            for index in loose.clone() {
                let here = places[index];
                let near = places[index - 1] + places[index + 1];
                let is_inside = index >= 2 && index + 2 < places.len();
                let best = if round >= SHORTER && is_inside {
                    // Where the road turns as evenly as possible.
                    (4.0 * near - places[index - 2] - places[index + 2]) / 6.0
                } else {
                    near / 2.0
                };
                let there = here.lerp(best, 0.5);
                let is_worse = match (self.effort(here), self.effort(there)) {
                    (Some(before), Some(effort)) => effort > (2.0 * before).max(CORNER),
                    (None, _) => false,
                    (_, None) => true,
                };
                if !is_worse {
                    places[index] = there;
                }
            }
        }
    }
}

/// The same way without any sharp corners. It hardly gets any shorter by that.
pub fn without_corners(places: &[Vec2]) -> Vec<Vec2> {
    let mut places = even(places);
    for _ in 0..4 {
        for index in 1..places.len().saturating_sub(1) {
            let between = places[index - 1].midpoint(places[index + 1]);
            places[index] = places[index].midpoint(between);
        }
    }
    places
}

/// Places on the same way that are about as far apart from each other as they should be.
fn even(places: &[Vec2]) -> Vec<Vec2> {
    let length: f32 = places.windows(2).map(|it| it[0].distance(it[1])).sum();
    let steps = (length / STEP).round().max(1.0) as usize;
    let mut found = vec![places[0]];
    let mut passed = 0.0;
    for ends in places.windows(2) {
        let part = ends[0].distance(ends[1]);
        while found.len() < steps {
            let way = length * found.len() as f32 / steps as f32 - passed;
            if way > part {
                break;
            }
            found.push(ends[0].lerp(ends[1], way / part.max(1e-6)));
        }
        passed += part;
    }
    found.push(places[places.len() - 1]);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::road_land::{
        RoadLand,
        tests::{five_regions, region},
    };

    fn bare_map() -> RoadMap {
        let map = five_regions();
        RoadMap::new(RoadLand::new(&map), map.regions().clone())
    }

    /// With bridges between the first two regions and the last two, and one in the third.
    fn road_map() -> RoadMap {
        let mut map = bare_map();
        let places = [[40.0, 20.0], [40.0, 60.0], [93.0, 20.0]].map(Vec2::from);
        let bridges = places.map(|place| map.bridge_at(place, 2.0, |_| true).unwrap());
        map.set_bridges(bridges.to_vec());
        map
    }

    fn segments(map: &RoadMap) -> Vec<Segment> {
        let mut segments = Vec::new();
        for region in map.regions() {
            let joints = map.joints(region);
            for (number, one) in joints.iter().enumerate() {
                let others = &joints[number + 1..];
                segments.extend(others.iter().filter_map(|it| Segment::between(*one, *it)));
            }
        }
        segments
    }

    #[test]
    fn gets_from_one_joint_to_the_other() {
        let map = road_map();
        let segments = segments(&map);
        // In each region, one for every two of its joints.
        assert_eq!(segments.len(), 1 + 6 + 3 + 1 + 3);
        for segment in segments {
            let course = Course::find(&map, segment, None).unwrap();
            assert_eq!(Course::find(&map, segment, None), Some(course.clone()));
            let places = &course.places;
            let ends = [places[0], places[places.len() - 1]].map(|it| it.place);
            let joints = segment.ends().map(|it| map.place(it).unwrap());
            assert_eq!(ends, joints);

            let bridges = places.iter().filter(|it| it.is_bridge).count();
            assert_eq!(bridges, course.bridges.len());
            for step in places.windows(2) {
                let length = step[0].place.distance(step[1].place);
                assert!(step[0].is_bridge || length < 1.5 * STEP, "{length}");
            }
            // Both joints can be right at the edge.
            for place in places[1..places.len() - 1].iter().map(|it| it.place) {
                assert!(map.is_open(segment.region, place), "{segment:?}: {place}");
            }
            // Nobody has to turn sharply.
            for step in places.windows(3) {
                let [before, after] = [0, 1].map(|it| step[it + 1].place - step[it].place);
                assert!(before.angle_to(after).abs() < 0.6, "{segment:?}: {step:?}");
            }
            assert!(course.length() < 1.6 * ends[0].distance(ends[1]));
        }
    }

    #[test]
    fn goes_around_mountains_and_over_rivers() {
        let map = road_map();
        let find = |from, to| {
            let segment = Segment::to_edge(region(from), region(to));
            Course::find(&map, segment, None).unwrap()
        };
        let around = find(2, 3);
        assert!(around.bridges.is_empty());
        let places = around.places.iter().map(|it| it.place.y);
        let [north, south] = [f32::min, f32::max].map(|most| places.clone().reduce(most).unwrap());
        assert!(north < 10.0 || south > 30.0);

        // The bridge at the edge ends in the middle, and the road on the other side goes on there.
        let [one, other] = [find(1, 2), find(2, 1)];
        assert_eq!(one.bridges, other.bridges);
        assert_eq!(one.places.last(), other.places.last());

        let over = find(3, 2);
        let [bridge] = over.bridges[..] else {
            panic!("{:?}", over.bridges);
        };
        let index = over.places.iter().position(|it| it.is_bridge).unwrap();
        let ends = [over.places[index], over.places[index + 1]].map(|it| it.place);
        assert_eq!(ends, bridge.ends());
        assert!(ends[0].x > 93.0 && ends[1].x < 93.0);

        // Without bridges, there is no way over the rivers.
        let map = bare_map();
        for (from, to) in [(1, 2), (2, 1), (3, 2)] {
            let segment = Segment::to_edge(region(from), region(to));
            assert_eq!(Course::find(&map, segment, None), None);
        }
    }

    #[test]
    fn only_connects_what_it_can_get_to() {
        let mut map = bare_map();
        let [two, three] = [2, 3].map(region);
        let edge = Joint::edge(two, three);
        // The river is between the middle of the region and its only edge.
        assert!(links(&map, three, None).is_empty());
        let bridge = map.bridge_at(Vec2::new(93.0, 20.0), 2.0, |_| true).unwrap();
        map.set_bridges(vec![bridge]);
        let bridge = map.joint_of(&bridge).unwrap();
        let middle = Joint::Middle(three);
        let all = [[middle, edge], [middle, bridge], [edge, bridge]];
        assert_eq!(links(&map, three, None), all);
        for [one, other] in links(&map, two, None) {
            let segment = Segment::between(one, other).unwrap();
            assert_eq!(segment.region, two);
            assert!(Course::find(&map, segment, None).is_some());
        }
        assert_eq!(links(&map, two, None).len(), 3);
    }

    #[test]
    fn gets_to_a_bridge_from_the_side_that_is_closer() {
        let mut map = bare_map();
        let at = |x, y| map.bridge_at(Vec2::new(x, y), 2.0, |_| true).unwrap();
        // Two in the river of region 3, and two over the same edge.
        let bridges = [(93.0, 10.0), (93.0, 34.0), (40.0, 5.0), (40.0, 14.0)];
        let bridges = bridges.map(|(x, y)| at(x, y));
        map.set_bridges(bridges.to_vec());
        let [north, south, far, near] = bridges.map(|it| map.joint_of(&it).unwrap());
        let find = |one, other| {
            let segment = Segment::between(one, other).unwrap();
            let course = Course::find(&map, segment, None).unwrap();
            // It ends in the middle of the bridge, so there are no gaps.
            let ends = [&course.places[0], course.places.last().unwrap()];
            let ends = ends.map(|it| it.place);
            assert_eq!(ends, segment.ends().map(|it| map.place(it).unwrap()));
            for joint in segment.ends() {
                let bridge = map.bridge(joint);
                assert!(bridge.is_none_or(|it| {
                    let mut keys = course.bridges.iter().map(Crossing::key);
                    keys.any(|key| key == it.key())
                }));
            }
            course
        };
        // The middle of the region is in the east of the river, and the edge in the west.
        let [middle, edge] = [Joint::Middle(region(3)), Joint::edge(region(2), region(3))];
        assert!(map.place(middle).unwrap().x > 95.0);
        let sides = |course: &Course| {
            let places = course.places.iter().filter(|it| !it.is_bridge);
            let places = places.filter(|it| (it.place.x - 93.0).abs() > 1.0);
            let [mut west, mut east] = [false; 2];
            for it in places {
                west |= it.place.x < 93.0;
                east |= it.place.x > 93.0;
            }
            [west, east]
        };
        for bridge in [north, south] {
            let [to_middle, to_edge] = [middle, edge].map(|it| find(bridge, it));
            assert_eq!(
                (sides(&to_middle), to_middle.bridges.len()),
                ([false, true], 1)
            );
            assert_eq!((sides(&to_edge), to_edge.bridges.len()), ([true, false], 1));
        }
        // From one to the other, it stays on one side.
        let between = find(north, south);
        assert_eq!(between.bridges.len(), 2);
        assert_ne!(sides(&between), [true, true]);

        // One that isn't the closest to the middle of the edge can be used as well.
        for number in [1, 2].map(region) {
            let [far, near] = [far, near].map(|it| find(Joint::Middle(number), it));
            assert_ne!(far.places.last(), near.places.last());
            // Roads that lead over the edge take the same way as those to the bridge there.
            let edge = find(Joint::Middle(number), Joint::edge(region(1), region(2)));
            assert_eq!(edge.places, near.places);
        }
    }

    #[test]
    fn ends_at_a_street_of_a_city() {
        let map = road_map();
        let place = Vec2::new(60.0, 60.0);
        let city = CityPlan::new(&five_regions(), place, 0).unwrap();
        for neighbor in [2, 4].map(region) {
            let segment = Segment::to_edge(region(5), neighbor);
            let course = Course::find(&map, segment, Some(&city)).unwrap();
            let start = course.places[0].place;
            assert!(city.stops().any(|stop| stop.place == start));
            let there = map.place(segment.ends()[1]).unwrap();
            assert_eq!(course.places[course.places.len() - 1].place, there);
            // It is outside of the city from there on.
            for place in course.places.iter().map(|it| it.place) {
                let to_houses = city.ground().map(|it| it.distance(place));
                let to_houses = to_houses.fold(f32::INFINITY, f32::min);
                let is_start = place.distance(start) < 2.0;
                assert!(is_start || to_houses > 0.0, "{place}: {to_houses}");
            }
            let without = Course::find(&map, segment, None).unwrap();
            assert!(without.places[0].place.distance(place) < 2.0);
        }
        // Those that only pass through go around it.
        let across = Segment::across(region(5), region(2), region(4));
        let across = Course::find(&map, across, Some(&city)).unwrap();
        for place in across.places.iter().map(|it| it.place) {
            assert!(city.ground().all(|it| it.distance(place) > 0.0), "{place}");
        }
    }

    #[test]
    fn places_are_evenly_apart() {
        let places = [Vec2::ZERO, Vec2::new(0.2, 0.0), Vec2::new(3.0, 0.0)];
        let places = even(&places);
        assert_eq!(places.len(), 7);
        for (index, place) in places.iter().enumerate() {
            assert!(place.distance(Vec2::new(STEP * index as f32, 0.0)) < 1e-5);
        }
        let corner = [Vec2::ZERO, Vec2::X * 5.0, Vec2::splat(5.0)];
        let round = without_corners(&corner);
        assert_eq!([round[0], round[round.len() - 1]], [corner[0], corner[2]]);
        assert!(round.iter().all(|it| it.distance(corner[1]) > 0.1));
    }
}
