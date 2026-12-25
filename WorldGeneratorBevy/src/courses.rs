//! Works out which streams are rivers, and the exact course that each of them takes.
//!
//! On the grid, a river goes from cell to cell in sharp corners. Here it becomes a smooth line
//! that winds through flat land.

use std::f32::consts::TAU;

use bevy::math::Vec2;
use world_view_bevy::{
    grid::{NOWHERE, smooth_step},
    noise::{Noise, Rng},
};

use crate::{by_hand::Wishes, flow::Stream, lakes::Lake, waterways::Site};

/// What `Site::spring` returns for the fewest and the most rivers.
const SPRINGS: (f32, f32) = (3500.0, 60.0);

/// Rivers don't begin where the ground is steeper than this. Up there are only small streams.
const TOO_STEEP: f32 = 0.55;

/// Shorter rivers are left out unless they belong to a lake, in units.
const SHORTEST: f32 = 16.0;

/// How wide a river is that drains an area of `WIDE_FROM` square units, for the narrowest and
/// the widest rivers.
const WIDTHS: (f32, f32) = (1.0, 12.0);
const WIDE_FROM: f32 = 15_000.0;

/// No river is narrower than this many pixels, or there would be gaps in it.
const NARROWEST: f32 = 1.15;

/// The steepest that the water of a river is.
const STEEPEST: f32 = 1.6;

/// The part of a river that is moved to meet the one that it flows into, in units.
const MEETING: f32 = 6.0;

/// When rivers wind, they use up this share of the room up to other rivers and the sea.
const ROOM: f32 = 0.35;

/// A river, from its mouth upwards.
pub struct Course {
    pub points: Vec<Point>,
    /// Otherwise it flows into another river.
    pub reaches_sea: bool,
}

#[derive(Clone, Copy)]
pub struct Point {
    pub place: Vec2,
    pub width: f32,
    /// How high the water is.
    pub level: f32,
}

/// The streams that a river consists of, from its mouth upwards.
struct Route {
    streams: Vec<u32>,
    /// The river that it flows into, and which of the streams there.
    into: Option<(usize, usize)>,
}

/// Returns the rivers, and the lakes on them.
pub fn lay_courses(site: &Site, wishes: &Wishes, random: &Rng) -> (Vec<Course>, Vec<Lake>) {
    let plans = &wishes.lakes;
    let routes = find_routes(site, wishes);
    // Which river there is in each cell, for keeping them apart.
    let mut river_at = vec![NOWHERE; site.grid.len()];
    for (number, route) in (0..).zip(&routes) {
        for &stream in &route.streams {
            river_at[site.cell(stream)] = number;
        }
    }

    let mut courses: Vec<Course> = Vec::new();
    let mut lakes: Vec<Lake> = Vec::new();
    for route in &routes {
        // A river stays the same when there are others that weren't there before.
        let mut random = random.fork(site.cell(route.streams[0]));
        // Every course has an additional point at the start, where the river ends.
        let (mouth, level) = match route.into {
            Some((river, stream)) => {
                let point = courses[river].points[stream + 1];
                (point.place, point.level)
            }
            None => (site.mouth(route.streams[0]), 0.0),
        };
        let widths = site.widths(route, &mut random);
        let places = site.places(route, mouth, &widths, &river_at, &mut random);
        let mut points: Vec<Point> = places
            .into_iter()
            .zip(widths)
            .map(|(place, width)| Point {
                place,
                width,
                // The ground is a little higher than the water.
                level: site.lowest_around(place, width) - 0.05 - 0.035 * width,
            })
            .collect();
        points[0].level = level;
        level_out(&mut points);

        settle_in_lakes(site, &mut points, &lakes);
        // The ones further down come first, because those further up depend on them.
        for (index, stream) in (1..).zip(&route.streams) {
            let Some(plan) = plans.iter().find(|plan| plan.outlet == *stream) else {
                continue;
            };
            let mut gone = 0.0;
            let up_the_valley = points[index..].windows(2).take_while(|pair| {
                gone += pair[0].place.distance(pair[1].place);
                gone <= plan.length
            });
            let middle = std::iter::once(points[index].place)
                .chain(up_the_valley.map(|pair| pair[1].place))
                .collect();
            // Two lakes that touch each other become one.
            let place = points[index].place;
            let lower = lakes.iter().find(|lake| lake.touches(place, plan));
            let lake = match lower {
                Some(lower) => Lake::new(site, *plan, middle, lower.level),
                None => Lake::settled(site, *plan, middle, points[index].level),
            };
            settle_in_lakes(site, &mut points, std::slice::from_ref(&lake));
            lakes.push(lake);
        }
        courses.push(Course {
            points,
            reaches_sea: route.into.is_none(),
        });
    }
    for course in &mut courses {
        course.refine(1.5 * site.pixels.cell);
    }
    (courses, lakes)
}

/// Makes a river as high as the lakes that it flows through.
fn settle_in_lakes(site: &Site, points: &mut [Point], lakes: &[Lake]) {
    let mut has_changed = false;
    for point in &mut points[1..] {
        if let Some(lake) = lakes.iter().find(|lake| lake.contains(site, point.place)) {
            point.level = lake.level;
            has_changed = true;
        }
    }
    if has_changed {
        level_out(points);
    }
}

/// Water never flows up, and doesn't fall too steeply either. The mouth stays as high as it is.
fn level_out(points: &mut [Point]) {
    let mut lowest = f32::MAX;
    for point in points[1..].iter_mut().rev() {
        lowest = lowest.min(point.level);
        point.level = lowest;
    }
    for index in 1..points.len() {
        let below = points[index - 1];
        let point = &mut points[index];
        let highest = below.level + STEEPEST * below.place.distance(point.place);
        point.level = point.level.min(highest).max(below.level);
    }
}

/// Finds out which streams are rivers.
pub fn mark_rivers(site: &Site, wishes: &Wishes) -> Vec<bool> {
    let streams = &site.flow.streams;
    let spring = site.spring();
    let is_steep = |stream: &Stream| site.steepness[stream.cell as usize] > TOO_STEEP;
    let mut is_river = vec![false; streams.len()];
    if site.settings.rivers > 0.0 {
        for (number, stream) in streams.iter().enumerate().rev() {
            // What flows into this one has already been here.
            if site.water[number] >= spring && (is_river[number] || !is_steep(stream)) {
                is_river[number] = true;
                if stream.into != NOWHERE {
                    is_river[stream.into as usize] = true;
                }
            }
        }
    }
    for &spring in &wishes.springs {
        for stream in site.downstream(spring) {
            is_river[stream as usize] = true;
        }
    }
    // Every lake has a river that flows into it, and one that leaves it.
    for plan in &wishes.lakes {
        let mut gone = 0.0;
        let feeders = site.upstream(plan.outlet).take_while(|&stream| {
            let stream = &streams[stream as usize];
            gone += stream.length;
            gone < 1.1 * plan.length || (gone < 1.3 * plan.length + SHORTEST && !is_steep(stream))
        });
        for stream in site.downstream(plan.outlet).chain(feeders) {
            is_river[stream as usize] = true;
        }
    }
    is_river
}

/// Finds the rivers. Every one comes after the one that it flows into.
fn find_routes(site: &Site, wishes: &Wishes) -> Vec<Route> {
    let streams = &site.flow.streams;
    let is_river = mark_rivers(site, wishes);
    let mut feeders = vec![NOWHERE; streams.len()];
    for (number, stream) in streams.iter().enumerate() {
        if is_river[number] && stream.into != NOWHERE {
            let feeder = &mut feeders[stream.into as usize];
            if *feeder == NOWHERE || site.water[*feeder as usize] < site.water[number] {
                *feeder = number as u32;
            }
        }
    }

    // Streams are in order from the coast upwards. A river goes on with the largest one that
    // flows into it, and the others are rivers of their own.
    let mut routes: Vec<Route> = Vec::new();
    let mut part_of = vec![None; streams.len()];
    for number in 0..streams.len() {
        if !is_river[number] || part_of[number].is_some() {
            continue;
        }
        let further_up =
            |&stream: &u32| Some(feeders[stream as usize]).filter(|&feeder| feeder != NOWHERE);
        let route: Vec<u32> = std::iter::successors(Some(number as u32), further_up).collect();
        for (index, &stream) in route.iter().enumerate() {
            part_of[stream as usize] = Some((routes.len(), index));
        }
        let into = match streams[number].into {
            NOWHERE => None,
            into => part_of[into as usize],
        };
        routes.push(Route {
            streams: route,
            into,
        });
    }

    // Short ones only stay if there is something further up.
    let mut stays = vec![false; routes.len()];
    for (number, route) in routes.iter().enumerate().rev() {
        let length = |&stream: &u32| streams[stream as usize].length;
        let is_here = |stream: &u32| route.streams.contains(stream);
        let is_wanted = wishes.springs.iter().any(is_here)
            || wishes.lakes.iter().any(|plan| is_here(&plan.outlet));
        stays[number] |= is_wanted || route.streams.iter().map(length).sum::<f32>() >= SHORTEST;
        if let Some((into, _)) = route.into {
            stays[into] |= stays[number];
        }
    }
    let mut numbers = Vec::with_capacity(routes.len());
    let mut kept: Vec<Route> = Vec::new();
    for (mut route, stays) in routes.into_iter().zip(stays) {
        numbers.push(kept.len());
        if stays {
            route.into = route.into.map(|(river, stream)| (numbers[river], stream));
            kept.push(route);
        }
    }
    kept
}

impl Site<'_> {
    /// The area that has to drain into a stream before it is a river, in square units.
    pub fn spring(&self) -> f32 {
        let (most, least) = SPRINGS;
        most * (least / most).powf(self.settings.rivers)
    }

    /// Where a stream ends that reaches the coast, a little way out in the sea.
    fn mouth(&self, stream: u32) -> Vec2 {
        let (cell, place) = (self.cell(stream), self.place(stream));
        let mut around = self.grid.around(cell);
        let sea = around.find(|&(cell, _)| !self.land[cell]);
        let sea = sea.map_or(place, |(cell, _)| self.grid.center(cell));
        place + 2.5 * (sea - place)
    }

    /// How wide a river is, at its end and at each of its streams.
    fn widths(&self, route: &Route, random: &mut Rng) -> Vec<f32> {
        let (narrow, wide) = WIDTHS;
        let widest = narrow + (wide - narrow) * self.settings.width;
        let uneven = Noise::new(random.seed());
        let streams = route.streams.iter().map(|&stream| stream as usize);
        let length_of = |stream: usize| self.flow.streams[stream].length;
        let length: f32 = streams.clone().map(length_of).sum();
        let mut gone = 0.0;
        let mut widths: Vec<f32> = streams
            .map(|stream| {
                gone += length_of(stream);
                let usual = widest * (self.water[stream] / WIDE_FROM).powf(0.42);
                let varied = 1.0 + 0.3 * uneven.layered(Vec2::new(gone / 14.0, 0.5), 2, 0.5);
                // Narrow at the spring, and wide where it meets the sea.
                let grown = 0.1 + 0.9 * smooth_step(-2.0, 22.0, length - gone);
                let open = match route.into {
                    Some(_) => 1.0,
                    None => 1.0 + 0.9 * (-gone / (2.0 * usual + 1.0)).exp(),
                };
                (usual * varied * grown * open).max(NARROWEST * self.pixels.cell)
            })
            .collect();
        widths.insert(0, widths[0]);
        widths
    }

    /// Where a river ends, and where each of its streams is then.
    fn places(
        &self,
        route: &Route,
        mouth: Vec2,
        widths: &[f32],
        river_at: &[u32],
        random: &mut Rng,
    ) -> Vec<Vec2> {
        let mut places = vec![mouth];
        places.extend(route.streams.iter().map(|&stream| self.place(stream)));
        if route.into.is_some() {
            // The river that it flows into doesn't run through the middle of its cells anymore.
            let last = &self.flow.streams[route.streams[0] as usize];
            let shift = mouth - self.place(last.into);
            let mut gone = 0.0;
            for (place, &stream) in places[1..].iter_mut().zip(&route.streams) {
                gone += self.flow.streams[stream as usize].length;
                *place += shift * (-gone / MEETING).exp();
            }
        }
        smooth(&mut places, 14);

        let uneven = Noise::new(random.seed());
        let mut phase = random.range(0.0, TAU);
        let straight = places.clone();
        for (index, around) in (1..).zip(straight.windows(3)) {
            let &[before, place, after] = around else {
                unreachable!("windows are as wide as asked for");
            };
            // The curves of a river are about ten times as long as it is wide.
            let curve = 9.0 * widths[index] + 9.0;
            let along = Vec2::new(index as f32 * self.grid.cell / curve, 0.5);
            phase += TAU * place.distance(before) / curve * (1.0 + 0.6 * uneven.at(along));
            let cell = self.cell(route.streams[index - 1]);
            let flat = 1.0 - smooth_step(0.03, 0.22, self.steepness[cell]);
            let strength = 1.0 + 0.6 * uneven.at(along + 7.0);
            let wanted = self.settings.winding * flat * strength * (2.0 + 2.2 * widths[index]);
            let sideways = wanted.min(ROOM * self.room(cell, wanted / ROOM, river_at));
            let across = (after - before).normalize_or_zero().perp();
            places[index] = place + across * phase.sin() * sideways;
        }
        smooth(&mut places, 3);
        places
    }

    /// The farthest that the water of a river can be from one of its streams.
    pub fn farthest_off(&self, stream: u32) -> f32 {
        let (narrow, wide) = WIDTHS;
        let widest = narrow + (wide - narrow) * self.settings.width;
        let width = 1.3 * widest * (self.water[stream as usize] / WIDE_FROM).powf(0.42);
        let sideways = 1.6 * self.settings.winding * (2.0 + 2.2 * width);
        width / 2.0 + sideways.min(ROOM * self.coast[self.cell(stream)])
    }

    /// How far it is from a cell with a river to another river or to the sea, if that is less
    /// than `most`.
    fn room(&self, cell: usize, most: f32, river_at: &[u32]) -> f32 {
        let grid = &self.grid;
        let mut room = most.min(self.coast[cell]);
        let reach = (room / grid.cell) as usize;
        let (x, y) = (cell % grid.width, cell / grid.width);
        for row in y.saturating_sub(reach)..=(y + reach).min(grid.height - 1) {
            for column in x.saturating_sub(reach)..=(x + reach).min(grid.width - 1) {
                let river = river_at[row * grid.width + column];
                if river != NOWHERE && river != river_at[cell] {
                    let away = Vec2::new(column.abs_diff(x) as f32, row.abs_diff(y) as f32);
                    room = room.min(away.length() * grid.cell);
                }
            }
        }
        room
    }

    /// The height of the lowest ground around some place on a river.
    fn lowest_around(&self, place: Vec2, width: f32) -> f32 {
        let reach = width / 2.0 + self.grid.cell;
        (0..8)
            .map(|direction| TAU * direction as f32 / 8.0)
            .map(|angle| self.height(place + reach * Vec2::from_angle(angle)))
            .fold(self.height(place), f32::min)
    }
}

impl Course {
    /// Adds points in between until none are further apart than this.
    fn refine(&mut self, most: f32) {
        let points = &self.points;
        let mut refined = Vec::with_capacity(2 * points.len());
        for index in 0..points.len() - 1 {
            let (from, to) = (points[index], points[index + 1]);
            let before = points[index.saturating_sub(1)].place;
            let after = points[(index + 2).min(points.len() - 1)].place;
            let steps = (from.place.distance(to.place) / most).ceil().max(1.0);
            for step in 0..steps as usize {
                let share = step as f32 / steps;
                refined.push(Point {
                    place: curve([before, from.place, to.place, after], share),
                    width: from.width + (to.width - from.width) * share,
                    level: from.level + (to.level - from.level) * share,
                });
            }
        }
        refined.extend(points.last());
        self.points = refined;
    }
}

/// A place between the second and the third of four places, on a curve through all of them.
fn curve([a, b, c, d]: [Vec2; 4], share: f32) -> Vec2 {
    let (first, last) = (0.5 * (c - a), 0.5 * (d - b));
    let squared = share * share;
    let cubed = squared * share;
    b * (2.0 * cubed - 3.0 * squared + 1.0)
        + c * (3.0 * squared - 2.0 * cubed)
        + first * (cubed - 2.0 * squared + share)
        + last * (cubed - squared)
}

/// Rounds off the corners of a line. Its ends stay where they are.
fn smooth(places: &mut [Vec2], times: usize) {
    for _ in 0..times {
        let mut before = places[0];
        for index in 1..places.len() - 1 {
            let place = places[index];
            places[index] = 0.25 * before + 0.5 * place + 0.25 * places[index + 1];
            before = place;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(levels: &[f32]) -> Vec<Point> {
        let point = |(index, &level): (usize, &f32)| Point {
            place: Vec2::new(index as f32, 0.0),
            width: 1.0,
            level,
        };
        levels.iter().enumerate().map(point).collect()
    }

    #[test]
    fn water_never_flows_up_and_ends_where_it_should() {
        // From the mouth up to the spring, with a hollow, a ridge and a cliff.
        let mut river = points(&[1.0, 2.0, 1.5, 3.0, 2.5, 9.0]);
        level_out(&mut river);
        let levels: Vec<f32> = river.iter().map(|point| point.level).collect();
        assert_eq!(levels, [1.0, 1.5, 1.5, 2.5, 2.5, 2.5 + STEEPEST]);

        // The river that this one flows into is higher than its ground.
        let mut river = points(&[4.0, 2.0, 3.0]);
        level_out(&mut river);
        assert!(river.iter().all(|point| point.level == 4.0));
    }

    #[test]
    fn refining_a_course_keeps_its_points() {
        let mut course = Course {
            points: points(&[0.0, 1.0, 3.0]),
            reaches_sea: true,
        };
        course.points[1].place.y = 2.0;
        let before = course.points.clone();
        course.refine(0.5);
        let refined = &course.points;
        assert!(refined.len() > 2 * before.len());
        for point in &before {
            assert!(
                refined
                    .iter()
                    .any(|it| it.place.distance(point.place) < 1e-4)
            );
        }
        for pair in refined.windows(2) {
            assert!(pair[0].place.distance(pair[1].place) < 0.8);
            assert!(pair[0].level <= pair[1].level);
        }
    }
}
