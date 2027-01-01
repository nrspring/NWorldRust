//! How far somebody can go in a day, and which way they take. These are the rules of the game for
//! that, and `moves.rs` is what the player sees of them.
//!
//! Everybody gets the same number of moves for each day. Open land takes more of them than a path
//! or the streets of a city, and those take more than a road. Hills and woods slow people down,
//! unless there is a path or a road through them, and riders don't get into woods at all without
//! one. Nobody gets over water without a bridge, and nobody gets up into the mountains.
//!
//! Ships only go over water, and that takes them further than a path takes people, but not as far
//! as a road. They don't fit under bridges.

use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    f32::consts::{PI, TAU},
    iter,
};

use bevy::prelude::*;
use world_view_bevy::{
    cities::City,
    map::WorldMap,
    range_view::Range,
    region::RegionId,
    roads::{Crossing, RoadKind},
};

use crate::{ground, units::Means};

/// How many moves it takes to get one map pixel further. `ships.rs` has the same for water.
const LAND: f32 = 20.0;
const PATH: f32 = 12.0;
const ROAD: f32 = 6.0;

/// How much more it takes in hills, as a share of what open land takes. It is the same for woods,
/// and twice as much for hills with woods on them.
const ROUGH: f32 = 0.5;

/// How wide the square cells are that a way leads through, in map pixels.
const CELL: f32 = 0.25;

/// How far from the middle of a road or a bridge somebody still walks on it, in map pixels.
const ROADSIDE: f32 = 0.3;

/// How far somebody looks for a way when they stand where nobody can walk, such as next to a
/// building, in map pixels.
const STUCK: f32 = 2.5;

/// How much longer a straight line can take than the best way. It looks better than one with a lot
/// of small bends.
const STRAIGHT: f32 = 1.03;

/// How far apart the places on a way are, in map pixels, and how many of them on both sides make a
/// bend rounder.
const STEP: f32 = 0.1;
const ROUNDER: usize = 5;

/// The steps from one cell to the next. With this many directions, somebody gets about as far in
/// all of them.
const STEPS: [IVec2; 16] = [
    IVec2::new(1, 0),
    IVec2::new(0, 1),
    IVec2::new(-1, 0),
    IVec2::new(0, -1),
    IVec2::new(1, 1),
    IVec2::new(-1, 1),
    IVec2::new(-1, -1),
    IVec2::new(1, -1),
    IVec2::new(2, 1),
    IVec2::new(1, 2),
    IVec2::new(-1, 2),
    IVec2::new(-2, 1),
    IVec2::new(-2, -1),
    IVec2::new(-1, -2),
    IVec2::new(1, -2),
    IVec2::new(2, -1),
];

/// What has been built on the map, as far as it makes a difference for somebody on their way.
#[derive(Default)]
pub struct Works {
    /// The lines that roads and paths follow.
    pub roads: Vec<(RoadKind, Vec<Vec2>)>,
    pub bridges: Vec<Crossing>,
    pub cities: Vec<City>,
    /// The middles of the buildings outside of cities, and how far each of them reaches.
    pub buildings: Vec<(Vec2, f32)>,
    /// The region that nobody can leave, if there is one. In a battle, that is so.
    pub within: Option<RegionId>,
}

/// Somebody who wants to go somewhere.
#[derive(Clone, Copy, Debug)]
pub struct Traveler {
    /// Where they are, as a map position.
    pub from: Vec2,
    /// How many moves they have left, and how many they get for each day.
    pub moves: f32,
    pub all_moves: f32,
    pub means: Means,
    /// For a ship in a battle, how it turns. All others turn around at once.
    pub turning: Option<Turning>,
}

/// How a ship turns that only sails straight ahead.
#[derive(Clone, Copy, Debug)]
pub struct Turning {
    /// Where its bow points at first, as an angle clockwise from north.
    pub heading: f32,
    /// How many moves it takes to turn around by an angle of 1.
    pub price: f32,
}

/// How far it is from one heading to another, as an angle that is never more than half a turn.
pub fn turn_between(from: f32, to: f32) -> f32 {
    ((to - from + PI).rem_euclid(TAU) - PI).abs()
}

/// The heading of each of the `STEPS`.
fn headings() -> [f32; STEPS.len()] {
    STEPS.map(|it| (it.x as f32).atan2(-it.y as f32))
}

/// What is on a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Built {
    Nothing,
    Path,
    Road,
    Bridge,
    Building,
}

/// Where somebody can get to with the moves that they have left.
pub struct Reach {
    /// The north-west corner of the first cell, as a map position. The middle of the cell in the
    /// middle is where they are.
    corner: Vec2,
    /// How many cells there are along each side.
    side: i32,
    traveler: Traveler,
    /// How much each cell takes for every map pixel, or infinity where there is no way through.
    /// Only those are known that they can get close to.
    prices: Vec<Option<f32>>,
    /// How many moves it takes to get there, or infinity if they can't.
    costs: Vec<f32>,
    /// The cell that they come from. The first one comes from itself.
    before: Vec<usize>,
    /// Whether they get there and could stay. Nobody does that on a bridge.
    on_ground: Vec<bool>,
    /// The ways of a ship that has to turn.
    courses: Option<Courses>,
}

/// How a ship gets to each cell with its bow in each of the directions of `STEPS`. Such a pair has
/// the number of the cell times the number of directions, plus that of the direction.
struct Courses {
    /// The pair that it comes from. The first ones come from themselves.
    before: Vec<u32>,
    /// The direction in which it gets to each cell the soonest.
    best: Vec<u8>,
}

/// A place that somebody can go to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Goal {
    /// A map position.
    pub place: Vec2,
    /// How many moves it takes.
    pub cost: f32,
    /// Where the bow of a ship points then, if it has to turn for that.
    pub heading: Option<f32>,
    /// The cell that it is on.
    cell: usize,
}

impl Reach {
    /// Whether it is for a ship or a fleet.
    pub fn is_at_sea(&self) -> bool {
        matches!(self.traveler.means, Means::Water(_))
    }

    pub fn new(map: &WorldMap, works: &Works, traveler: Traveler) -> Self {
        let lowest = match traveler.means {
            Means::Land | Means::Horse => ROAD,
            Means::Water(sailing) => sailing.price,
        };
        // There is some space around the farthest that anybody could get.
        let around = ((traveler.moves / lowest + 1.0) / CELL).ceil() as i32;
        let side = 2 * around + 1;
        let cells = (side * side) as usize;
        let mut reach = Self {
            corner: traveler.from - CELL * side as f32 / 2.0,
            side,
            traveler,
            prices: vec![None; cells],
            costs: vec![f32::INFINITY; cells],
            before: vec![0; cells],
            on_ground: vec![false; cells],
            courses: None,
        };
        let built = reach.lay_out(works);
        let cities: Vec<_> = works.cities.iter().map(|it| (it, it.reach())).collect();
        let is_in_city = |place: Vec2| {
            cities.iter().any(|(city, reach): &(&City, f32)| {
                city.middle().distance(place) <= *reach && city.distance(place) <= 0.0
            })
        };
        // Woods that riders don't get into. The streets of a city and what has been built through
        // the woods aren't any of that.
        let is_thicket = |place: Vec2, built: Built| {
            traveler.means == Means::Horse
                && built == Built::Nothing
                && !is_in_city(place)
                && ground::is_wooded(map, place)
        };
        // Riders who are in there all the same can still get out.
        let is_inside = is_thicket(traveler.from, built[cells / 2]);
        let price = |place: Vec2, built: Built| match built {
            Built::Building => None,
            Built::Bridge => Some(ROAD),
            _ if !ground::is_on_map(map, place) || ground::is_wet(map, place) => None,
            Built::Road => Some(ROAD),
            Built::Path => Some(PATH),
            Built::Nothing if !ground::is_open(map, place) => None,
            Built::Nothing if !is_inside && is_thicket(place, built) => None,
            Built::Nothing => Some(match is_in_city(place) {
                true => PATH,
                false => LAND * (1.0 + ROUGH * ground::roughness(map, place)),
            }),
        };
        let is_outside = |place: Vec2| {
            let region = works.within;
            region.is_some() && ground::any_region_at(map, place) != region
        };
        let price = |place: Vec2, built: Built| match (traveler.means, built) {
            (_, built) if built != Built::Bridge && is_outside(place) => None,
            (Means::Land | Means::Horse, _) => price(place, built),
            (Means::Water(_), Built::Bridge | Built::Building) => None,
            (Means::Water(sailing), _) => sailing.can_float(map, place).then_some(sailing.price),
        };
        let price_of = |reach: &Self, cell: usize| {
            price(reach.middle_of(cell), built[cell]).unwrap_or(f32::INFINITY)
        };
        // Once they are out of the woods, they don't go back in.
        let is_closed = |reach: &Self, from: usize, to: usize| {
            let woods = |cell: usize| is_thicket(reach.middle_of(cell), built[cell]);
            is_inside && !woods(from) && woods(to)
        };
        match traveler.turning {
            Some(turning) => reach.search_courses(price_of, turning),
            None => reach.search(price_of, is_closed),
        }
        let on_ground = built.iter().zip(&reach.costs);
        let on_ground = on_ground.map(|(built, cost)| cost.is_finite() && *built != Built::Bridge);
        reach.on_ground = on_ground.collect();
        reach
    }

    /// Finds out what is on each cell.
    fn lay_out(&self, works: &Works) -> Vec<Built> {
        let mut built = vec![Built::Nothing; self.costs.len()];
        // A road is what counts where it meets a path.
        for (kind, wanted) in [
            (RoadKind::Path, Built::Path),
            (RoadKind::Paved, Built::Road),
        ] {
            let lines = works.roads.iter().filter(|it| it.0 == kind);
            for ends in lines.flat_map(|(_, line)| line.windows(2)) {
                let cells = self.cells_along([ends[0], ends[1]], ROADSIDE);
                cells.for_each(|cell| built[cell] = wanted);
            }
        }
        for (middle, reach) in &works.buildings {
            let cells = self.cells_along([*middle, *middle], *reach);
            cells.for_each(|cell| built[cell] = Built::Building);
        }
        for bridge in &works.bridges {
            let cells = self.cells_along(bridge.ends(), ROADSIDE);
            cells.for_each(|cell| built[cell] = Built::Bridge);
        }
        built
    }

    /// The cells with their middles close to a straight line.
    fn cells_along(&self, line: [Vec2; 2], reach: f32) -> impl Iterator<Item = usize> {
        let [from, to] = line;
        let first = self.cell_at(from.min(to) - reach).max(IVec2::ZERO);
        let last = self.cell_at(from.max(to) + reach);
        let last = last.min(IVec2::splat(self.side - 1));
        let cells = (first.y..=last.y)
            .flat_map(move |y| (first.x..=last.x).map(move |x| IVec2::new(x, y)))
            .map(|cell| self.index(cell));
        cells.filter(move |cell| {
            let place = self.middle_of(*cell);
            let way = to - from;
            let share = (place - from).dot(way) / way.length_squared().max(1e-6);
            place.distance(from + share.clamp(0.0, 1.0) * way) <= reach
        })
    }

    /// Finds the best way to every cell. This is Dijkstra's algorithm.
    fn search(
        &mut self,
        price_of: impl Fn(&Self, usize) -> f32,
        is_closed: impl Fn(&Self, usize, usize) -> bool,
    ) {
        let mut price = |reach: &mut Self, cell: usize| {
            let known = reach.prices[cell];
            known.unwrap_or_else(|| {
                let price = price_of(reach, cell);
                reach.prices[cell] = Some(price);
                price
            })
        };
        let mut queue = BinaryHeap::new();
        if let Some((first, cost)) = self.start(&mut price) {
            self.costs[first] = cost;
            self.before[first] = first;
            queue.push(Reverse((cost.to_bits(), first)));
        }
        // Numbers above 0 are in the same order as their bits.
        while let Some(Reverse((cost, index))) = queue.pop() {
            let cost = f32::from_bits(cost);
            if cost > self.costs[index] {
                continue;
            }
            let cell = self.cell(index);
            for step in STEPS {
                let next = cell + step;
                if !self.has(next) {
                    continue;
                }
                let next = self.index(next);
                if is_closed(self, index, next) {
                    continue;
                }
                // Nobody gets around a corner of something without going around it.
                let [one, other] = between(step).map(|it| self.index(cell + it));
                let [from, one, other, to] =
                    [index, one, other, next].map(|cell| price(self, cell));
                let cost = cost + (from + one + other + to) / 4.0 * CELL * step.as_vec2().length();
                if cost <= self.traveler.moves && cost < self.costs[next] {
                    self.costs[next] = cost;
                    self.before[next] = index;
                    queue.push(Reverse((cost.to_bits(), next)));
                }
            }
        }
    }

    /// The same for a ship that only sails straight ahead. To go anywhere else, it turns first.
    fn search_courses(&mut self, price_of: impl Fn(&Self, usize) -> f32, turning: Turning) {
        const WAYS: usize = STEPS.len();
        let mut price = |reach: &mut Self, cell: usize| {
            let known = reach.prices[cell];
            known.unwrap_or_else(|| {
                let price = price_of(reach, cell);
                reach.prices[cell] = Some(price);
                price
            })
        };
        let headings = headings();
        // The directions that are next to each of them.
        let beside: [[usize; 2]; WAYS] = std::array::from_fn(|way| {
            let mut others: Vec<usize> = (0..WAYS).filter(|it| *it != way).collect();
            others.sort_by(|a, b| {
                let [a, b] = [a, b].map(|it| turn_between(headings[way], headings[*it]));
                a.total_cmp(&b)
            });
            [others[0], others[1]]
        });
        let pairs = self.costs.len() * WAYS;
        let mut costs = vec![f32::INFINITY; pairs];
        let mut before: Vec<u32> = (0..pairs as u32).collect();
        let mut best = vec![0; self.costs.len()];
        let mut queue = BinaryHeap::new();
        let first = self.start(&mut price);
        if let Some((cell, cost)) = first {
            for (way, heading) in headings.iter().enumerate() {
                let cost = cost + turning.price * turn_between(turning.heading, *heading);
                if cost <= self.traveler.moves {
                    costs[cell * WAYS + way] = cost;
                    queue.push(Reverse((cost.to_bits(), cell * WAYS + way)));
                }
            }
        }
        while let Some(Reverse((cost, pair))) = queue.pop() {
            let cost = f32::from_bits(cost);
            if cost > costs[pair] {
                continue;
            }
            let (index, way) = (pair / WAYS, pair % WAYS);
            if cost < self.costs[index] {
                (self.costs[index], best[index]) = (cost, way as u8);
            }
            let turns = beside[way].map(|other| {
                let turn = turn_between(headings[way], headings[other]);
                (index * WAYS + other, cost + turning.price * turn)
            });
            let (cell, step) = (self.cell(index), STEPS[way]);
            let ahead = self.has(cell + step).then(|| {
                let next = self.index(cell + step);
                let [one, other] = between(step).map(|it| self.index(cell + it));
                let prices = [index, one, other, next].map(|cell| price(self, cell));
                let length = CELL * step.as_vec2().length();
                let cost = cost + prices.iter().sum::<f32>() / 4.0 * length;
                (next * WAYS + way, cost)
            });
            for (next, cost) in turns.into_iter().chain(ahead) {
                if cost <= self.traveler.moves && cost < costs[next] {
                    costs[next] = cost;
                    before[next] = pair as u32;
                    queue.push(Reverse((cost.to_bits(), next)));
                }
            }
        }
        // Whoever stays there doesn't turn either.
        if let Some((cell, cost)) = first {
            self.costs[cell] = cost;
        }
        self.courses = Some(Courses { before, best });
    }

    /// Where the bow of a ship points when it gets to a cell.
    fn heading_at(&self, cell: usize) -> Option<f32> {
        let (courses, turning) = (self.courses.as_ref()?, self.traveler.turning?);
        Some(match self.costs[cell] > 0.0 {
            true => headings()[usize::from(courses.best[cell])],
            false => turning.heading,
        })
    }

    /// The corners of the course to a cell, as cells. The cell itself is the last one.
    fn course(&self, courses: &Courses, goal: usize) -> Vec<usize> {
        let ways = STEPS.len();
        let mut corners = vec![goal];
        let mut last = goal * ways + usize::from(courses.best[goal]);
        loop {
            let before = courses.before[last] as usize;
            if before == last {
                break;
            }
            // It has turned there.
            if before / ways == last / ways && corners.last() != Some(&(last / ways)) {
                corners.push(last / ways);
            }
            last = before;
        }
        if corners.last() != Some(&(last / ways)) {
            corners.push(last / ways);
        }
        corners.reverse();
        corners
    }

    /// The cell that they begin with, and what it takes to get there. That is where they are,
    /// unless nobody can walk there.
    fn start(&mut self, price: &mut impl FnMut(&mut Self, usize) -> f32) -> Option<(usize, f32)> {
        let here = self.costs.len() / 2;
        if price(self, here).is_finite() {
            return Some((here, 0.0));
        }
        let place = self.middle_of(here);
        let near: Vec<_> = self.cells_along([place, place], STUCK).collect();
        let open = near.into_iter().filter(|it| price(self, *it).is_finite());
        let open: Vec<_> = open.collect();
        let ways = open.into_iter().map(|cell| {
            let way = self.middle_of(cell).distance(place);
            (cell, LAND * way)
        });
        let nearest = ways.min_by(|a, b| a.1.total_cmp(&b.1));
        nearest.filter(|(_, cost)| *cost <= self.traveler.moves)
    }

    /// Whether they can't go anywhere.
    pub fn is_empty(&self) -> bool {
        let mut cells = self.on_ground.iter().zip(&self.costs);
        !cells.any(|(is_there, cost)| *is_there && *cost > 0.0)
    }

    /// The same as it is shown on the map.
    pub fn range(&self) -> Range {
        let left = self.on_ground.iter().zip(&self.costs);
        let Traveler {
            moves, all_moves, ..
        } = self.traveler;
        Range {
            corner: self.corner,
            cell: CELL,
            columns: self.side as usize,
            left: left
                .map(|(is_there, cost)| is_there.then(|| (moves - cost) / all_moves))
                .collect(),
        }
    }

    /// Where they get to if they want to go to a map position. If they can't go exactly there, it
    /// is the nearest place that isn't further away from it than `tolerance`.
    pub fn goal_near(&self, map: &WorldMap, place: Vec2, tolerance: f32) -> Option<Goal> {
        let goal = |cell: usize, place: Vec2| {
            let place = ground::rounded(place);
            // Right next to the water, the pixel can be one of those that belong to it.
            let is_fine = self.on_ground[cell] && self.traveler.means.can_be_at(map, place);
            is_fine.then(|| Goal {
                place,
                cost: self.costs[cell],
                heading: self.heading_at(cell),
                cell,
            })
        };
        let there = self.cell_at(place);
        let exact = Some(there).filter(|it| self.has(*it));
        if let Some(goal) = exact.and_then(|it| goal(self.index(it), place)) {
            return Some(goal);
        }
        let near = self.cells_along([place, place], tolerance);
        let near = near.filter_map(|cell| goal(cell, self.middle_of(cell)));
        near.min_by(|a, b| {
            let [a, b] = [a, b].map(|it| it.place.distance(place));
            a.total_cmp(&b)
        })
    }

    /// The way to a goal, as places that are close to each other.
    pub fn route(&self, goal: &Goal) -> Vec<Vec2> {
        if let Some(courses) = &self.courses {
            let cells = self.course(courses, goal.cell);
            let corners = cells.into_iter().map(|it| self.middle_of(it));
            let mut corners: Vec<_> = iter::once(self.traveler.from).chain(corners).collect();
            if let Some(last) = corners.last_mut() {
                *last = goal.place;
            }
            return rounded(&corners);
        }
        let mut cells = vec![goal.cell];
        let mut last = goal.cell;
        while self.before[last] != last {
            last = self.before[last];
            cells.push(last);
        }
        cells.reverse();
        let mut corners = vec![self.middle_of(self.costs.len() / 2)];
        let mut first = 0;
        corners.push(self.middle_of(cells[0]));
        while first + 1 < cells.len() {
            let later = (first + 2..cells.len()).rev();
            let straight = later
                .into_iter()
                .find(|it| self.is_good(cells[first], cells[*it]));
            first = straight.unwrap_or(first + 1);
            corners.push(self.middle_of(cells[first]));
        }
        if let Some(last) = corners.last_mut() {
            *last = goal.place;
        }
        rounded(&corners)
    }

    /// Whether the straight line from one cell to a later one is about as good as the best way.
    fn is_good(&self, from: usize, to: usize) -> bool {
        let [start, end] = [from, to].map(|cell| self.middle_of(cell));
        let length = start.distance(end);
        let steps = (2.0 * length / CELL).ceil();
        let prices = (0..=steps as usize).map(|step| {
            let place = start.lerp(end, step as f32 / steps);
            let price = self.prices[self.index(self.cell_at(place))];
            price.unwrap_or(f32::INFINITY)
        });
        let cost = prices.sum::<f32>() / (steps + 1.0) * length;
        cost <= STRAIGHT * (self.costs[to] - self.costs[from])
    }

    fn cell_at(&self, place: Vec2) -> IVec2 {
        ((place - self.corner) / CELL).floor().as_ivec2()
    }

    fn has(&self, cell: IVec2) -> bool {
        cell.cmpge(IVec2::ZERO).all() && cell.cmplt(IVec2::splat(self.side)).all()
    }

    fn index(&self, cell: IVec2) -> usize {
        (cell.y * self.side + cell.x) as usize
    }

    fn cell(&self, index: usize) -> IVec2 {
        let index = index as i32;
        IVec2::new(index % self.side, index / self.side)
    }

    /// A map position.
    fn middle_of(&self, index: usize) -> Vec2 {
        self.corner + CELL * (self.cell(index).as_vec2() + 0.5)
    }
}

/// The two cells that a step goes between, compared to where it begins. A step to a cell right next
/// to that doesn't go between any others.
fn between(step: IVec2) -> [IVec2; 2] {
    let IVec2 { x, y } = step;
    match (x.abs(), y.abs()) {
        (2, _) => [IVec2::new(x / 2, 0), IVec2::new(x / 2, y)],
        (_, 2) => [IVec2::new(0, y / 2), IVec2::new(x, y / 2)],
        (1, 1) => [IVec2::new(x, 0), IVec2::new(0, y)],
        _ => [IVec2::ZERO, step],
    }
}

/// The same way with round bends. Both ends stay where they are.
fn rounded(corners: &[Vec2]) -> Vec<Vec2> {
    let mut places = Vec::new();
    for ends in corners.windows(2) {
        let steps = (ends[0].distance(ends[1]) / STEP).ceil() as usize;
        let ways = (0..steps).map(|step| step as f32 / steps as f32);
        places.extend(ways.map(|share| ends[0].lerp(ends[1], share)));
    }
    places.extend(corners.last());
    let last = places.len().saturating_sub(1);
    let mixed = (0..places.len()).map(|index| {
        let around = ROUNDER.min(index).min(last - index);
        let near = &places[index - around..=index + around];
        near.iter().sum::<Vec2>() / near.len() as f32
    });
    mixed.collect()
}

#[cfg(test)]
mod tests {
    use world_view_bevy::map::{Cover, Depth, FRESH_PER_PIXEL, Landform, Paint, Relief, SHORE};

    use super::*;
    use crate::{day::MOVES, ships::ShipKind};

    const SIZE: UVec2 = UVec2::new(80, 60);
    const START: Vec2 = Vec2::new(40.3, 30.2);
    /// How many moves somebody has left in most of these tests.
    const MANY: f32 = 100.0;

    /// How far somebody gets on foot who has this many moves left.
    fn walk(map: &WorldMap, works: &Works, from: Vec2, moves: f32) -> Reach {
        let traveler = Traveler {
            from,
            moves,
            all_moves: MOVES,
            means: Means::Land,
            turning: None,
        };
        Reach::new(map, works, traveler)
    }

    /// A map with a kind of land for each place, a river where that is above 0, and woods.
    fn map(
        form: impl Fn(Vec2) -> Landform,
        river: impl Fn(Vec2) -> f32,
        woods: impl Fn(Vec2) -> bool,
    ) -> WorldMap {
        let pixels = SIZE.element_product() as usize;
        let at = |index: usize| {
            let index = index as u32;
            UVec2::new(index % SIZE.x, index / SIZE.x).as_vec2() + 0.5
        };
        let fresh = |index: usize| {
            let fresh = f32::from(SHORE) + FRESH_PER_PIXEL * river(at(index));
            fresh.clamp(0.0, 255.0) as u8
        };
        let relief = Relief {
            landforms: (0..pixels).map(|index| form(at(index))).collect(),
            fresh: (0..pixels).map(fresh).collect(),
            cover: Cover {
                woods: (0..pixels).map(|index| woods(at(index))).collect(),
                ..Cover::mild(pixels)
            },
            ..Relief::flat(pixels)
        };
        let mut map = WorldMap::new(SIZE.x, SIZE.y);
        // The sea is in the south.
        let land = (0..pixels).map(|index| at(index).y < 50.0);
        map.set_land(land.collect(), relief);
        map
    }

    fn plain() -> WorldMap {
        map(|_| Landform::Lowland, |_| -9.0, |_| false)
    }

    /// How far somebody gets in a direction.
    fn farthest(reach: &Reach, map: &WorldMap, ahead: Vec2) -> f32 {
        let steps = (1..400).map(|step| 0.05 * step as f32);
        let reached = steps.filter(|way| {
            let place = START + *way * ahead;
            reach.goal_near(map, place, 0.0).is_some()
        });
        reached.fold(0.0, f32::max)
    }

    fn ride(map: &WorldMap, works: &Works, from: Vec2) -> Reach {
        let traveler = Traveler {
            from,
            moves: MANY,
            all_moves: MOVES,
            means: Means::Horse,
            turning: None,
        };
        Reach::new(map, works, traveler)
    }

    #[test]
    fn riders_only_get_through_woods_on_a_path_or_a_road() {
        // Woods just east of where they are.
        let map = map(
            |_| Landform::Lowland,
            |_| -9.0,
            |at| at.x > 42.0 && at.x < 44.0,
        );
        let beyond = START + 4.5 * Vec2::X;
        let inside = Vec2::new(43.0, START.y);

        let open = Works::default();
        let reach = ride(&map, &open, START);
        assert!(reach.goal_near(&map, inside, 0.0).is_none());
        assert!(reach.goal_near(&map, beyond, 0.0).is_none());
        // On foot, people do get in.
        let on_foot = walk(&map, &open, START, MANY);
        assert!(on_foot.goal_near(&map, inside, 0.0).is_some());

        for kind in [RoadKind::Path, RoadKind::Paved] {
            // Also one that goes through the woods at a slant.
            for end in [beyond, beyond + Vec2::Y] {
                let works = Works {
                    roads: vec![(kind, vec![START, end])],
                    ..default()
                };
                let reach = ride(&map, &works, START);
                assert!(reach.goal_near(&map, end, 0.0).is_some(), "{kind:?} {end}");
            }
        }

        // Somebody who is in the woods can get out, to either side.
        let reach = ride(&map, &open, inside);
        for out in [41.0, 45.0] {
            let out = Vec2::new(out, START.y);
            assert!(reach.goal_near(&map, out, 0.0).is_some(), "{out}");
        }
    }

    #[test]
    fn everybody_gets_as_far_in_all_directions() {
        let map = plain();
        for (moves, expected) in [(MANY, 5.0), (0.5 * MANY, 2.5)] {
            let reach = walk(&map, &Works::default(), START, moves);
            assert!(!reach.is_empty());
            for number in 0..24 {
                let ahead = Vec2::from_angle(TAU * number as f32 / 24.0);
                let farthest = farthest(&reach, &map, ahead);
                assert!((farthest - expected).abs() < 0.3, "{ahead}: {farthest}");
            }
        }
        assert!(walk(&map, &Works::default(), START, 0.0).is_empty());
        assert!(walk(&map, &Works::default(), START, 3.0).is_empty());

        let reach = walk(&map, &Works::default(), START, MANY);
        let goal = reach.goal_near(&map, START + 2.0 * Vec2::X, 0.0).unwrap();
        assert!(goal.place.distance(START + 2.0 * Vec2::X) < 0.01);
        assert!((goal.cost - 40.0).abs() < 3.0, "{}", goal.cost);
        // A bit too far is still fine, but no more than that.
        let far = START + 5.4 * Vec2::X;
        assert_eq!(reach.goal_near(&map, far, 0.2), None);
        let goal = reach.goal_near(&map, far, 0.7).unwrap();
        assert!((goal.place.distance(START) - 4.9).abs() < 0.3);
    }

    #[test]
    fn hills_and_woods_slow_people_down() {
        let is_east = |place: Vec2| place.x > 38.0;
        let hills = map(
            |place| match is_east(place) {
                true => Landform::Hills,
                false => Landform::Lowland,
            },
            |_| -9.0,
            |_| false,
        );
        let woods = map(|_| Landform::Lowland, |_| -9.0, is_east);
        let both = map(|_| Landform::Hills, |_| -9.0, |_| true);
        for (map, expected) in [(&hills, 3.33), (&woods, 3.33), (&both, 2.5)] {
            let reach = walk(map, &Works::default(), START, MANY);
            let there = farthest(&reach, map, Vec2::X);
            assert!(
                (there - expected).abs() < 0.3,
                "{there} instead of {expected}"
            );
        }
        // The ground is better in the west.
        let reach = walk(&hills, &Works::default(), START, MANY);
        assert!(farthest(&reach, &hills, Vec2::NEG_X) > 3.8);
    }

    #[test]
    fn roads_and_paths_take_people_further() {
        let woods = map(|_| Landform::Hills, |_| -9.0, |_| true);
        let line = vec![START - 30.0 * Vec2::X, START + 30.0 * Vec2::X];
        for (kind, expected) in [(RoadKind::Path, 8.33), (RoadKind::Paved, 16.67)] {
            let works = Works {
                roads: vec![(kind, line.clone())],
                ..default()
            };
            let reach = walk(&woods, &works, START, MANY);
            let farthest = farthest(&reach, &woods, Vec2::X);
            assert!((farthest - expected).abs() < 0.4, "{farthest}");
            // Next to it, they can go on through the woods.
            let aside = START + Vec2::new(0.6 * expected, 0.8);
            assert!(reach.goal_near(&woods, aside, 0.0).is_some());
            // They stay on the road as long as they can.
            let route = reach.route(&reach.goal_near(&woods, aside, 0.0).unwrap());
            let away = route.iter().map(|it| (it.y - START.y).abs());
            assert!(away.filter(|it| *it < 0.35).count() > route.len() / 2);
        }
    }

    #[test]
    fn water_and_mountains_are_in_the_way() {
        let map = map(
            |place| match place.x < 36.0 {
                true => Landform::Mountains,
                false => Landform::Lowland,
            },
            |place| 1.5 - (place.x - 44.0).abs(),
            |_| false,
        );
        let start = Vec2::new(41.0, 48.0);
        let reach = walk(&map, &Works::default(), start, MANY);
        let can_go = |reach: &Reach, x: f32, y: f32| {
            let goal = reach.goal_near(&map, Vec2::new(x, y), 0.0);
            goal.is_some()
        };
        assert!(can_go(&reach, 41.9, 47.0) && can_go(&reach, 37.0, 47.0));
        // In the river, behind it, in the mountains, and in the sea.
        for (x, y) in [(43.0, 47.0), (45.7, 48.0), (35.5, 47.5), (41.0, 50.3)] {
            assert!(!can_go(&reach, x, y), "{x}, {y}");
        }

        let bridge = Crossing {
            middle: Vec2::new(44.0, 47.0),
            ahead: Vec2::X,
            width: 3.0,
            reach: 1.75,
        };
        let works = Works {
            bridges: vec![bridge],
            ..default()
        };
        let reach = walk(&map, &works, start, MANY);
        assert!(can_go(&reach, 46.9, 47.0));
        // Nobody stays on it.
        assert!(!can_go(&reach, 44.0, 47.0));
        let goal = reach.goal_near(&map, Vec2::new(46.9, 47.3), 0.0).unwrap();
        for place in reach.route(&goal) {
            let is_dry = (place.x - 44.0).abs() > 1.45;
            assert!(is_dry || (place.y - 47.0).abs() < 0.45, "{place}");
        }
    }

    #[test]
    fn ways_are_smooth_and_go_around_buildings() {
        let map = plain();
        let works = Works {
            buildings: vec![(START + 2.0 * Vec2::X, 0.8)],
            ..default()
        };
        let reach = walk(&map, &works, START, MANY);
        let open = Works::default();
        let open = walk(&map, &open, START, MANY);
        let place = START + 4.0 * Vec2::X;
        let [around, straight] = [&reach, &open].map(|reach| {
            let goal = reach.goal_near(&map, place, 0.0).unwrap();
            let route = reach.route(&goal);
            assert_eq!((route[0], route[route.len() - 1]), (START, goal.place));
            let steps = route.windows(2);
            let length: f32 = steps.clone().map(|it| it[0].distance(it[1])).sum();
            assert!(steps.clone().all(|it| it[0].distance(it[1]) < 1.5 * STEP));
            // There are no sharp corners.
            for places in route.windows(3) {
                let ways = [places[1] - places[0], places[2] - places[1]];
                let turn = ways[0].angle_to(ways[1]).abs();
                assert!(turn < 0.4, "{turn}");
            }
            (route, length)
        });
        assert!((straight.1 - 4.0).abs() < 0.05, "{}", straight.1);
        assert!(around.1 > 4.1 && around.1 < 4.8, "{}", around.1);
        let building = START + 2.0 * Vec2::X;
        assert!(around.0.iter().all(|it| it.distance(building) > 0.7));
        assert_eq!(reach.goal_near(&map, building, 0.2), None);
        // Somebody who is in there gets out.
        let inside = walk(&map, &works, building, MANY);
        assert!(!inside.is_empty());
        let goal = inside.goal_near(&map, place, 0.0).unwrap();
        assert_eq!(inside.route(&goal)[0], building);
    }

    #[test]
    fn everybody_can_leave_the_place_where_they_are() {
        // The pixel has the sea next to it, and they are right in the corner.
        let map = plain();
        for place in [Vec2::new(40.02, 49.98), Vec2::new(0.02, 0.02)] {
            assert!(ground::check(&map, place).is_ok());
            assert!(!walk(&map, &Works::default(), place, MANY).is_empty());
        }
    }

    /// The sea is in the south, and gets deep there. A river comes from the north, with a bridge
    /// over it.
    fn coast() -> WorldMap {
        let mut map = map(
            |_| Landform::Lowland,
            |place| 2.0 - (place.x - 40.0).abs(),
            |_| false,
        );
        for index in 0..map.elevations().len() {
            let depth = match index as u32 / SIZE.x < 57 {
                true => Depth::Shallow,
                false => Depth::Deep,
            };
            map.set_paint(index, Paint { depth, ..default() });
        }
        map
    }

    #[test]
    fn ships_go_where_the_water_is_right_for_them() {
        let map = coast();
        let bridge = Crossing {
            middle: Vec2::new(40.0, 44.0),
            ahead: Vec2::X,
            width: 4.0,
            reach: 2.25,
        };
        let works = Works {
            bridges: vec![bridge],
            ..default()
        };
        let sail = |ship: ShipKind, from: Vec2, works| {
            let traveler = Traveler {
                from,
                moves: MANY,
                all_moves: MOVES,
                means: Means::Water(ship.into()),
                turning: None,
            };
            Reach::new(&map, works, traveler)
        };
        let can_go = |reach: &Reach, x: f32, y: f32| {
            let goal = reach.goal_near(&map, Vec2::new(x, y), 0.0);
            goal.is_some()
        };
        let start = Vec2::new(40.0, 53.0);
        let small = sail(ShipKind::Frigate, start, &works);
        assert!(can_go(&small, 48.0, 53.0) && can_go(&small, 40.0, 46.0));
        // Under the bridge, on land, right at the shore, on the open sea, and too far away.
        for (x, y) in [
            (40.0, 42.0),
            (45.0, 47.0),
            (45.0, 50.1),
            (40.0, 58.5),
            (52.0, 53.0),
        ] {
            assert!(!can_go(&small, x, y), "{x}, {y}");
        }
        let open = Works::default();
        let small = sail(ShipKind::Frigate, start, &open);
        assert!(can_go(&small, 40.0, 44.0));
        let large = sail(ShipKind::LargeWarship, start, &works);
        assert!(can_go(&large, 40.0, 58.5) && can_go(&large, 52.0, 53.0));
        assert!(!can_go(&large, 40.0, 46.0));
        // It takes a lot less than on land.
        let goal = |reach: &Reach| {
            let place = start + 6.0 * Vec2::X;
            reach.goal_near(&map, place, 0.0).unwrap().cost
        };
        assert!((goal(&small) - 60.0).abs() < 3.0);
        assert!((goal(&large) - 48.0).abs() < 3.0);
    }

    #[test]
    fn ships_in_a_battle_have_to_turn() {
        let map = coast();
        let from = Vec2::new(30.0, 53.0);
        let traveler = |turning| Traveler {
            from,
            moves: 60.0,
            all_moves: 60.0,
            means: Means::Water(ShipKind::Frigate.into()),
            turning,
        };
        let east = Turning {
            heading: PI / 2.0,
            price: 10.0,
        };
        let reach = Reach::new(&map, &Works::default(), traveler(Some(east)));
        let free = Reach::new(&map, &Works::default(), traveler(None));
        let goal = |reach: &Reach, x: f32| reach.goal_near(&map, from + x * Vec2::X, 0.3);
        // Nothing is different ahead, but it takes half a turn to go back.
        let ahead = goal(&reach, 3.0).unwrap();
        let there = goal(&free, 3.0).unwrap();
        assert!((ahead.cost - there.cost).abs() < 0.1);
        assert!((ahead.heading.unwrap() - PI / 2.0).abs() < 0.01);
        assert_eq!(there.heading, None);
        let back = goal(&reach, -2.0).unwrap();
        let there = goal(&free, -2.0).unwrap();
        assert!((back.cost - there.cost - 10.0 * PI).abs() < 0.5);
        assert!(turn_between(back.heading.unwrap(), -PI / 2.0) < 0.01);
        assert!(goal(&reach, -4.0).is_none() && goal(&free, -4.0).is_some());
        // It gets there, and with a goal on its side, its way bends.
        let goal = reach
            .goal_near(&map, from + Vec2::new(3.0, 1.5), 0.3)
            .unwrap();
        let route = reach.route(&goal);
        assert!(route[0].distance(from) < 0.01);
        assert_eq!(route.last(), Some(&goal.place));
        let steps = route.windows(2);
        assert!(steps.into_iter().all(|it| it[0].distance(it[1]) < 0.2));
    }
}
