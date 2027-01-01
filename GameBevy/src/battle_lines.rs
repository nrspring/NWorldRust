//! Where the units of all sides stand when a battle begins. Two sides are opposite each other, and
//! more of them are all around the middle of the battlefield, which everybody looks at.
//!
//! The units of an army stay together. Those who fight up close are in front, with the riders at
//! both ends of that line, then the artillery, and the individuals behind them. The armies of a
//! country are next to each other. The map gets as large as it takes for all of that.

use std::{
    collections::VecDeque,
    f32::consts::{PI, TAU},
    iter,
};

use bevy::prelude::*;
use world_view_bevy::{enlargement::Enlargement, map::WorldMap, region::RegionId};

use crate::{
    day::Day,
    ground,
    ids::ArmyId,
    troops::TroopKind,
    units::{Info, Means, Unit},
};

/// How much space there is for each of them in a row, and from one row to the next, in map pixels.
const SPACE: f32 = 8.0;
const ROWS_APART: f32 = 7.0;

/// How many there are in a row of an army at most, and how many armies are next to each other.
const LONGEST_ROW: usize = 8;
const MOST_ABREAST: usize = 4;

/// How much more space there is between two armies than between two units, in map pixels.
const GAP: f32 = 8.0;

/// How far the front rows are from the middle of the battlefield at least, in map pixels.
const NEAREST: f32 = 24.0;

/// How far they stay away from where the region ends, in map pixels.
const EDGE: f32 = 3.0;

/// The map grows by this much at once, as long as too many don't have a place on it. One of so many
/// can do without.
const GROWTH: f32 = 1.15;
const EXCEPTIONS: usize = 20;

/// How much further away than it is a place in the woods seems to be, on foot and on horseback.
/// Everybody can be seen better in the open, and riders can't get out of woods.
const WOODS: (f32, f32) = (12.0, 60.0);

/// How many map pixels everybody would move to the side so that one more of them has a place where
/// they should be.
const NOWHERE: f32 = 25.0;

/// How many places for the middle of the battlefield are looked at more closely.
const CHOICES: usize = 200;

/// How far around the place where somebody should be there could be another one, in map pixels.
const AROUND: [f32; 3] = [1.0, 8.0, 30.0];

/// How close together they stand if there isn't enough room at all, compared to the usual space.
const TIGHTEST: f32 = 0.2;

/// What there is to know about somebody who needs a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fighter {
    /// What kind of troop they are, unless they are an individual or a ship.
    pub kind: Option<TroopKind>,
    pub means: Means,
    pub army: Option<ArmyId>,
}

impl Fighter {
    pub fn new(day: &Day, info: &Info) -> Self {
        let troop = match info.unit {
            Unit::Troop(id) => day.troop(id),
            _ => None,
        };
        Self {
            kind: troop.map(|it| it.kind),
            means: info.means,
            army: info.army,
        }
    }

    /// The row that they belong in, from the front.
    fn row(self) -> usize {
        match (self.kind, self.means) {
            (Some(kind), _) if kind.is_artillery() => 1,
            (Some(_), _) | (None, Means::Water(_)) => 0,
            (None, _) => 2,
        }
    }
}

/// Where everybody would be with enough room, compared to the middle of the battlefield.
pub struct Formation {
    sides: Vec<Side>,
    /// How far the front rows are from the middle.
    pub front: f32,
}

struct Side {
    fighters: Vec<Fighter>,
    /// The number of each of them, with their place. The first ones are the most important.
    places: Vec<(usize, Vec2)>,
}

impl Formation {
    /// Each side comes with the direction in which it is, seen from the middle.
    pub fn new(sides: Vec<(Vec2, Vec<Fighter>)>) -> Self {
        let lines: Vec<_> = sides.iter().map(|(_, it)| arrange(it)).collect();
        let ends = lines.iter().flatten().map(|(_, it)| it.x.abs());
        let half = ends.fold(0.0, f32::max) + SPACE / 2.0;
        // The more sides there are, the sooner the ends of their front rows would meet.
        let corner = PI / sides.len().max(2) as f32;
        let front = NEAREST.max((half + SPACE) / corner.tan());
        let sides = sides.into_iter().zip(lines);
        let sides = sides.map(|((way, fighters), line)| {
            let place = |it: Vec2| (front + it.y) * way - it.x * way.perp();
            let places = line.into_iter().map(|(number, it)| (number, place(it)));
            Side {
                fighters,
                places: places.collect(),
            }
        });
        Self {
            sides: sides.collect(),
            front,
        }
    }

    fn places(&self) -> impl Iterator<Item = (Fighter, Vec2)> {
        let sides = self.sides.iter();
        sides.flat_map(|side| {
            let places = side.places.iter();
            places.map(|(number, place)| (side.fighters[*number], *place))
        })
    }

    /// Finds out how large the map of a region has to be so that there is room for everybody, and
    /// where the middle of the battlefield could be on it. It isn't smaller than `smallest`.
    /// `obstacles` are the middles of what nobody can stand on, on the map of the `world`, with
    /// how far each reaches from there on the other one.
    pub fn find_room(
        &self,
        world: &WorldMap,
        smallest: Enlargement,
        obstacles: &[(Vec2, f32)],
    ) -> (Enlargement, Vec<Vec2>) {
        let width = world.width();
        let pixels = (0..).zip(world.regions().ids());
        let pixels = pixels.filter(|it| *it.1 == smallest.region);
        let corners = pixels.map(|(index, _): (u32, _)| UVec2::new(index % width, index / width));
        let middles = corners.flat_map(|it| [it.as_vec2(), it.as_vec2() + 0.5]);
        let middles: Vec<Vec2> = middles.collect();

        let most = self.places().count() / EXCEPTIONS;
        let mut best = (usize::MAX, smallest.clone(), Vec::new());
        let mut next = Some(smallest);
        while let Some(enlargement) = next.filter(|_| best.0 > most) {
            let obstacles = obstacles.iter();
            let field = Field {
                map: world,
                region: enlargement.region,
                obstacles: obstacles
                    .map(|(middle, reach)| (enlargement.place(*middle), *reach))
                    .collect(),
                enlargement: Some(&enlargement),
            };
            for middle in middles.iter().map(|it| enlargement.place(*it)) {
                let mut without = 0;
                let has_room = self.places().all(|(_, place)| {
                    without += usize::from(!field.is_free(middle + place));
                    without <= best.0
                });
                if has_room && without < best.0 {
                    best = (without, enlargement.clone(), Vec::new());
                }
                if has_room && enlargement == best.1 {
                    best.2.push(middle);
                }
            }
            next = enlargement.larger(GROWTH);
        }
        (best.1, best.2)
    }
}

/// The ground that a battle is on.
pub struct Field<'a> {
    map: &'a WorldMap,
    region: RegionId,
    /// The middles of what nobody can stand on, such as buildings, with how far each reaches from
    /// there.
    obstacles: Vec<(Vec2, f32)>,
    /// If the map is still the one of the world, this leads to it.
    enlargement: Option<&'a Enlargement>,
}

impl<'a> Field<'a> {
    pub fn new(map: &'a WorldMap, region: RegionId, obstacles: Vec<(Vec2, f32)>) -> Self {
        Self {
            map,
            region,
            obstacles,
            enlargement: None,
        }
    }

    /// Whether a place isn't too close to where the region ends or to something else.
    fn is_free(&self, place: Vec2) -> bool {
        let is_inside = |place: Vec2| {
            let place = self.enlargement.map_or(place, |it| it.origin(place));
            ground::any_region_at(self.map, place) == Some(self.region)
                && ground::is_in_sight(self.map, place)
        };
        let around = [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y];
        let mut obstacles = self.obstacles.iter();
        around.into_iter().all(|it| is_inside(place + EDGE * it))
            && obstacles.all(|(middle, reach)| middle.distance(place) > reach + 1.0)
    }

    /// How much further away than it is a place seems to be for somebody. There is nothing if they
    /// can't be there.
    fn trouble(&self, place: Vec2, means: Means) -> Option<f32> {
        let can_be_there = self.is_free(place) && means.can_be_at(self.map, place);
        can_be_there.then(|| match (ground::is_wooded(self.map, place), means) {
            (false, _) => 0.0,
            (true, Means::Horse) => WOODS.1,
            (true, _) => WOODS.0,
        })
    }

    /// The places of everybody on all sides, in the same order. The middle of the battlefield is
    /// the best one of the `middles`. Somebody only has no place if there is no ground for them at
    /// all. Those who have a place `before` that keep it.
    pub fn line_up(
        &self,
        formation: &Formation,
        middles: &[Vec2],
        before: Vec<Vec<Option<Vec2>>>,
    ) -> Vec<Vec<Option<Vec2>>> {
        let middle = self.best_middle(formation, middles);
        let mut taken = before.iter().flatten().copied().flatten().collect();
        let sides = formation.sides.iter().zip(before);
        sides
            .map(|(it, before)| self.places_for(it, middle, before, &mut taken))
            .collect()
    }

    /// The places of everybody on one side, apart from those that are `taken` already.
    fn places_for(
        &self,
        side: &Side,
        middle: Vec2,
        mut found: Vec<Option<Vec2>>,
        taken: &mut Vec<Vec2>,
    ) -> Vec<Option<Vec2>> {
        for (number, place) in &side.places {
            if found[*number].is_some() {
                continue;
            }
            let means = side.fighters[*number].means;
            let place = self.place_near(middle + place, means, taken);
            taken.extend(place);
            found[*number] = place;
        }
        found
    }

    /// The same for some who aren't in the battle and stand around a place of their own. Their
    /// front row looks at the battle, and `way` is the direction that leads away from that. If
    /// possible, they stay together and don't mix with those whose places are `taken` already.
    pub fn stand_around(
        &self,
        place: Vec2,
        fighters: Vec<Fighter>,
        way: Vec2,
        taken: &mut Vec<Vec2>,
    ) -> Vec<Option<Vec2>> {
        let formation = Formation::new(vec![(way, fighters)]);
        let steps = || (-4..=4).map(|it| 5.0 * it as f32);
        let steps = steps().flat_map(|y| steps().map(move |x| Vec2::new(x, y)));
        let middles: Vec<Vec2> = steps.map(|it| place - NEAREST * way + it).collect();
        let others = taken.iter().map(|it| (*it, SPACE / 2.0));
        let with_others = Self {
            obstacles: self.obstacles.iter().copied().chain(others).collect(),
            ..*self
        };
        let middle = with_others.best_middle(&formation, &middles);
        let side = &formation.sides[0];
        self.places_for(side, middle, vec![None; side.fighters.len()], taken)
    }

    /// The one where most have a good place. If there is none, it is the middle of the map.
    fn best_middle(&self, formation: &Formation, middles: &[Vec2]) -> Vec2 {
        let sum: Vec2 = middles.iter().sum();
        let center = sum / middles.len().max(1) as f32;
        let mut best = (f32::INFINITY, self.map.size() / 2.0);
        for middle in middles
            .iter()
            .step_by(middles.len().div_ceil(CHOICES).max(1))
        {
            let mut trouble = middle.distance(center);
            let is_better = formation.places().all(|(fighter, place)| {
                let there = self.trouble(middle + place, fighter.means);
                trouble += there.map_or(NOWHERE, |it| it.min(NOWHERE));
                trouble < best.0
            });
            if is_better && trouble < best.0 {
                best = (trouble, *middle);
            }
        }
        best.1
    }

    /// The best place around the one where somebody should be, with enough space around it.
    fn place_near(&self, wanted: Vec2, means: Means, taken: &[Vec2]) -> Option<Vec2> {
        let best = |space: f32, reach: f32| {
            let steps = reach.ceil() as i32;
            let steps = (-steps..=steps).flat_map(|y| (-steps..=steps).map(move |x| (x, y)));
            let places = steps.map(|(x, y)| wanted.floor() + 0.5 + IVec2::new(x, y).as_vec2());
            let free = places.filter(|place| taken.iter().all(|it| it.distance(*place) >= space));
            let rated =
                free.filter_map(|it| Some((it.distance(wanted) + self.trouble(it, means)?, it)));
            rated.min_by(|a, b| a.0.total_cmp(&b.0))
        };
        // If there isn't enough room for all, they stand closer together.
        let farthest = AROUND[AROUND.len() - 1];
        let near = [0.8, 0.45, TIGHTEST].into_iter().find_map(|share| {
            // Everything that is further away than that is worse.
            let mut found = AROUND.into_iter().map(|it| (it, best(share * SPACE, it)));
            let found = found.find_map(|(reach, it)| {
                it.filter(|(trouble, _)| *trouble <= reach || reach == farthest)
            });
            Some(found?.1)
        });
        near.or_else(|| {
            // It takes long to look at the whole map, so that comes last.
            let whole = self.map.size().max_element();
            let reaches = iter::successors(Some(2.0 * farthest), |it| Some(2.0 * it));
            let mut reaches = reaches.take_while(|it| *it < whole);
            let found = reaches.find_map(|it| best(TIGHTEST * SPACE, it));
            Some(found.or_else(|| best(0.0, whole))?.1)
        })
    }
}

/// Where everybody of one side would be with enough room, compared to the middle of its front row:
/// how far to the side, and how far behind it. The first ones are the most important.
fn arrange(fighters: &[Fighter]) -> Vec<(usize, Vec2)> {
    let mut groups: Vec<(Option<ArmyId>, Vec<usize>)> = Vec::new();
    let mut alone = Vec::new();
    for (number, fighter) in fighters.iter().enumerate() {
        if fighter.army.is_none() && fighter.row() == 2 {
            alone.push(number);
            continue;
        }
        match groups.iter_mut().find(|it| it.0 == fighter.army) {
            Some((_, group)) => group.push(number),
            None => groups.push((fighter.army, vec![number])),
        }
    }
    // The largest one is in the middle, and individuals who are on their own go there too.
    groups.sort_by_key(|it| usize::MAX - it.1.len());
    match groups.first_mut() {
        Some((_, group)) => group.extend(alone),
        None => groups.push((None, alone)),
    }

    let mut found = Vec::new();
    let mut depth = 0.0;
    for groups in groups.chunks(MOST_ABREAST) {
        let mut abreast = VecDeque::new();
        for (index, (_, group)) in groups.iter().enumerate() {
            let rows = rows_of(fighters, group);
            let half = rows.iter().map(|it| it.1.x.abs()).fold(0.0, f32::max) + SPACE / 2.0;
            match index % 2 {
                0 => abreast.push_back((half, rows)),
                _ => abreast.push_front((half, rows)),
            }
        }
        let width: f32 = abreast.iter().map(|it| 2.0 * it.0 + GAP).sum();
        let mut left = (GAP - width) / 2.0;
        let mut deepest = 0.0_f32;
        for (half, rows) in abreast {
            for (number, place) in rows {
                deepest = deepest.max(place.y);
                found.push((number, place + Vec2::new(left + half, depth)));
            }
            left += 2.0 * half + GAP;
        }
        depth += deepest + 2.0 * ROWS_APART;
    }
    found
}

/// The same for some of them who stay together.
fn rows_of(fighters: &[Fighter], group: &[usize]) -> Vec<(usize, Vec2)> {
    let mut found = Vec::new();
    let mut depth = 0;
    for row in 0..3 {
        let numbers = group.iter().copied();
        // Riders are at the ends, so they come last.
        let mut numbers: Vec<usize> = numbers.filter(|it| fighters[*it].row() == row).collect();
        numbers.sort_by_key(|it| fighters[*it].means == Means::Horse);
        for numbers in numbers.chunks(LONGEST_ROW) {
            // From the middle to both sides in turns.
            let beside = (0..numbers.len()).map(|it| {
                let steps = it.div_ceil(2) as f32;
                let side = if it % 2 == 0 { -1.0 } else { 1.0 };
                let shift = if numbers.len() % 2 == 0 { -0.5 } else { 0.0 };
                (side * steps + shift) * SPACE
            });
            let behind = depth as f32 * ROWS_APART;
            let places = beside.map(|it| Vec2::new(it, behind));
            found.extend(numbers.iter().copied().zip(places));
            depth += 1;
        }
    }
    found
}

/// The direction in which each side stands, seen from the middle of the battlefield. They are
/// spread evenly around it, in the same order as on the map of the world, where they are at these
/// `places`. The first side is as far from the others as it can be.
pub fn ways_out(places: &[Vec2]) -> Vec<Vec2> {
    let Some((own, others)) = places.split_first() else {
        return Vec::new();
    };
    let middle_of = |places: &[Vec2]| {
        let sum: Vec2 = places.iter().sum();
        sum / places.len().max(1) as f32
    };
    let first = (own - middle_of(others)).try_normalize();
    let first = first.unwrap_or(Vec2::NEG_X);
    let middle = middle_of(places);
    let turn = |number: usize| (places[number] - middle).to_angle() - first.to_angle();
    let mut order: Vec<_> = (1..places.len())
        .map(|it| (turn(it).rem_euclid(TAU), it))
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut ways = vec![first; places.len()];
    for (step, (_, number)) in (1..).zip(order) {
        let turn = TAU * step as f32 / places.len() as f32;
        ways[number] = Vec2::from_angle(turn).rotate(first);
    }
    ways
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use world_view_bevy::{
        map::Relief,
        region::{RegionKind, RegionMap},
    };

    use super::*;
    use crate::ships::ShipKind;

    const SIDE: u32 = 120;
    const MIDDLE: Vec2 = Vec2::splat(60.0);

    fn region(number: usize) -> RegionId {
        RegionId::new(RegionKind::Land, number)
    }

    /// A map whose middle is one region, and its margin another one. Woods are only where
    /// `is_wooded` says so.
    fn map(margin: u32, is_wooded: impl Fn(UVec2) -> bool) -> WorldMap {
        let mut map = WorldMap::new(SIDE, SIDE);
        let pixels = (SIDE * SIDE) as usize;
        let places = || (0..SIDE * SIDE).map(|index| UVec2::new(index % SIDE, index / SIDE));
        let mut relief = Relief::flat(pixels);
        relief.cover.woods = places().map(is_wooded).collect();
        map.set_land(vec![true; pixels], relief);
        let is_inside = |it: UVec2| it.min_element() >= margin && it.max_element() < SIDE - margin;
        let regions = places().map(|it| region(if is_inside(it) { 1 } else { 2 }));
        map.set_regions(Arc::new(RegionMap::new(regions.collect())));
        map
    }

    /// All places on a map that aren't too close to its edge, some pixels apart.
    fn middles() -> Vec<Vec2> {
        let steps = || (4..SIDE / 5 - 4).map(|it| 5.0 * it as f32);
        let places = steps().flat_map(|y| steps().map(move |x| Vec2::new(x, y)));
        places.collect()
    }

    fn fighter(kind: Option<TroopKind>) -> Fighter {
        Fighter {
            kind,
            means: kind.map_or(Means::Land, TroopKind::means),
            army: None,
        }
    }

    /// What a dropped army has, and somebody who leads it.
    fn army() -> Vec<Fighter> {
        let kinds = [
            None,
            Some(TroopKind::LightCavalry),
            Some(TroopKind::Troops),
            Some(TroopKind::Militia),
            Some(TroopKind::LightArtillery),
            Some(TroopKind::HeavyCavalry),
            Some(TroopKind::Artillery),
        ];
        let army = Some(ArmyId::new());
        let fighters = kinds.map(|it| Fighter {
            army,
            ..fighter(it)
        });
        fighters.to_vec()
    }

    fn armies(count: usize) -> Vec<Fighter> {
        (0..count).flat_map(|_| army()).collect()
    }

    /// Two sides that look at each other.
    fn opposite(ahead: Vec2, own: Vec<Fighter>, others: Vec<Fighter>) -> Formation {
        Formation::new(vec![(-ahead, own), (ahead, others)])
    }

    fn all(places: &[Option<Vec2>]) -> Vec<Vec2> {
        places.iter().map(|it| it.unwrap()).collect()
    }

    fn assert_apart(places: &[Vec2], distance: f32) {
        for (index, one) in places.iter().enumerate() {
            for other in &places[..index] {
                assert!(one.distance(*other) >= distance, "{one} and {other}");
            }
        }
    }

    fn middle_of(places: &[Vec2]) -> Vec2 {
        places.iter().sum::<Vec2>() / places.len() as f32
    }

    /// Nobody has been in the battle before.
    fn line_up(field: &Field, formation: &Formation, middles: &[Vec2]) -> Vec<Vec<Option<Vec2>>> {
        let sides = formation.sides.iter();
        let before = sides.map(|it| vec![None; it.fighters.len()]).collect();
        field.line_up(formation, middles, before)
    }

    #[test]
    fn both_sides_face_each_other() {
        let map = map(10, |_| false);
        let field = Field::new(&map, region(1), Vec::new());
        for ahead in [Vec2::X, Vec2::NEG_Y, Vec2::new(0.6, 0.8)] {
            let formation = opposite(ahead, army(), army());
            let sides = line_up(&field, &formation, &[MIDDLE]);
            let [own, other] = [all(&sides[0]), all(&sides[1])];
            // How far everybody is from the middle of the front row, towards the others.
            let ways = |places: &[Vec2], ahead: Vec2| {
                places.iter().map(|it| it.dot(ahead)).collect::<Vec<_>>()
            };
            let [ours, theirs] = [ways(&own, ahead), ways(&other, ahead)];
            let front = ours[2];
            assert!((theirs[2] - front - 2.0 * NEAREST).abs() < 2.0);
            for ways in [ours, ways(&other, -ahead)] {
                let front = ways[2];
                for foot_or_horse in [1, 3, 5] {
                    assert!((ways[foot_or_horse] - front).abs() < 1.5);
                }
                for cannons in [4, 6] {
                    assert!((ways[cannons] - front + ROWS_APART).abs() < 1.5);
                }
                assert!((ways[0] - front + 2.0 * ROWS_APART).abs() < 1.5);
            }
            // The riders are at both ends of the row.
            let beside = ways(&own, ahead.perp());
            let ends = [beside[1], beside[5]];
            let [first, last] = [ends[0].min(ends[1]), ends[0].max(ends[1])];
            assert!([2, 3].iter().all(|it| (first..last).contains(&beside[*it])));
            assert_apart(&[own, other].concat(), 0.7 * SPACE);
        }
    }

    #[test]
    fn everybody_stands_in_the_open_if_there_is_room() {
        // There is a wood in the way, and something that is built.
        let map = map(10, |it| it.y >= 62);
        let building = (Vec2::new(16.0, 16.0), 5.0);
        let field = Field::new(&map, region(1), vec![building]);
        let formation = opposite(Vec2::X, army(), army());
        let places = line_up(&field, &formation, &middles());
        for place in places.iter().flat_map(|it| all(it)) {
            assert!(!ground::is_wooded(&map, place), "{place}");
            assert!(place.distance(building.0) > building.1);
            assert!(place.min_element() > 10.0);
        }
    }

    #[test]
    fn the_armies_of_a_country_are_next_to_each_other() {
        // Somebody without an army, and a troop on its own.
        let mut fighters = vec![fighter(None), fighter(Some(TroopKind::Militia))];
        fighters.extend(armies(3));
        let places = arrange(&fighters);
        assert_eq!(places.len(), fighters.len());
        let place = |number: usize| places.iter().find(|it| it.0 == number).unwrap().1;
        let blocks = [2..9, 9..16, 16..23, 1..2].map(|numbers| {
            let ways: Vec<f32> = numbers.map(|it| place(it).x).collect();
            (
                ways.iter().copied().fold(f32::MAX, f32::min),
                ways.iter().copied().fold(f32::MIN, f32::max),
            )
        });
        for (index, one) in blocks.iter().enumerate() {
            for other in &blocks[..index] {
                let gap = (one.0 - other.1).max(other.0 - one.1);
                assert!(gap >= SPACE + GAP - 0.01, "{one:?} and {other:?}");
            }
        }
        // All of them are around the middle, and the one on their own isn't in front.
        let [left, right] = [blocks.map(|it| it.0), blocks.map(|it| it.1)];
        let ends =
            left.into_iter().fold(f32::MAX, f32::min) + right.into_iter().fold(f32::MIN, f32::max);
        assert!(ends.abs() < 0.01, "{ends}");
        assert_eq!(place(0).y, 2.0 * ROWS_APART);
        // More of them are further back.
        let places = arrange(&armies(5));
        let front = places.iter().filter(|it| it.1.y == 0.0).count();
        assert_eq!(front, 4 * MOST_ABREAST);
    }

    #[test]
    fn more_sides_are_all_around_the_middle() {
        let map = map(2, |_| false);
        let field = Field::new(&map, region(1), Vec::new());
        for count in [3, 4, 5] {
            let ways = (0..count).map(|it| Vec2::from_angle(TAU * it as f32 / count as f32));
            let ways: Vec<Vec2> = ways.collect();
            let sides = ways.iter().map(|it| (*it, army())).collect();
            let places = line_up(&field, &Formation::new(sides), &[MIDDLE]);
            for (places, way) in places.iter().zip(&ways) {
                let middle = middle_of(&all(places)) - MIDDLE;
                assert!(middle.normalize().dot(*way) > 0.99, "{middle} {way}");
                assert!(middle.length() > NEAREST);
            }
            let everybody: Vec<Vec2> = places.iter().flat_map(|it| all(it)).collect();
            assert_apart(&everybody, 0.7 * SPACE);
        }
    }

    #[test]
    fn others_stand_around_a_place_of_their_own() {
        let map = map(10, |_| false);
        let field = Field::new(&map, region(1), Vec::new());
        let place = Vec2::new(80.0, 60.0);
        let mut taken = Vec::new();
        let places = all(&field.stand_around(place, army(), Vec2::X, &mut taken));
        // The front row is there, and the cannons are behind that.
        assert!(places[2].distance(place) < SPACE);
        assert!((places[4].x - places[2].x - ROWS_APART).abs() < 1.5);
        // The next ones stand next to them, and all of them are together.
        let more = all(&field.stand_around(place, army(), Vec2::X, &mut taken));
        assert_eq!(taken.len(), 14);
        assert_apart(&taken, 0.45 * SPACE);
        assert!(middle_of(&more).distance(middle_of(&places)) > 1.5 * SPACE);

        // A single one is right there, unless there is something in the way.
        let single = |field: &Field| {
            let single = vec![fighter(None)];
            let found = field.stand_around(place, single, Vec2::X, &mut Vec::new());
            found[0].unwrap().distance(place)
        };
        assert!(single(&field) < 1.0);
        let field = Field::new(&map, region(1), vec![(place, 5.0)]);
        assert!((6.0..12.0).contains(&single(&field)));
    }

    #[test]
    fn even_a_crowd_has_places_on_a_small_island() {
        // The region has 10 x 10 pixels.
        let map = map(55, |_| false);
        let field = Field::new(&map, region(1), Vec::new());
        let mut taken = Vec::new();
        for _ in 0..3 {
            field.stand_around(MIDDLE, army(), Vec2::Y, &mut taken);
        }
        assert_eq!(taken.len(), 21);
        assert!(taken.iter().all(|it| field.is_free(*it)));
    }

    #[test]
    fn everybody_has_the_same_neighbors_as_before() {
        let [north, east, south, west] = [
            Vec2::new(50.0, 40.0),
            Vec2::new(54.0, 51.0),
            Vec2::new(49.0, 60.0),
            Vec2::new(41.0, 48.0),
        ];
        let ways = ways_out(&[south, north, east, west]);
        for (way, expected) in ways
            .iter()
            .zip([Vec2::Y, Vec2::NEG_Y, Vec2::X, Vec2::NEG_X])
        {
            assert!(way.dot(expected) > 0.9, "{way} {expected}");
        }
        // Two are always opposite each other, even if they are at the same place.
        for places in [[north, south], [north, north]] {
            let ways = ways_out(&places);
            assert!((ways[0] + ways[1]).length() < 1e-3);
        }
    }

    #[test]
    fn the_map_gets_as_large_as_it_has_to_be() {
        // This region has 20 x 20 pixels.
        let world = map(50, |_| false);
        let smallest = Enlargement::new(&world, region(1)).unwrap();
        let mut last = 0.0;
        for count in [1, 4, 12] {
            let formation = opposite(Vec2::X, armies(count), armies(count));
            let (enlargement, middles) = formation.find_room(&world, smallest.clone(), &[]);
            match count {
                1 => assert_eq!(enlargement, smallest),
                _ => assert!(enlargement.scale > last, "{count}"),
            }
            last = enlargement.scale;
            let new = enlargement.draw(&world);
            let field = Field::new(&new, region(1), Vec::new());
            let places = line_up(&field, &formation, &middles);
            let everybody: Vec<Vec2> = places.iter().flat_map(|it| all(it)).collect();
            assert_eq!(everybody.len(), 14 * count);
            assert_apart(&everybody, 0.7 * SPACE);
        }
        // It also grows if a city takes up most of the region.
        let formation = opposite(Vec2::X, army(), army());
        let city = (MIDDLE, 45.0);
        let (enlargement, _) = formation.find_room(&world, smallest.clone(), &[city]);
        assert!(enlargement.scale > smallest.scale);
    }

    #[test]
    fn there_is_a_place_for_everybody_even_without_enough_room() {
        let map = map(10, |_| false);
        // Most of the region is built up.
        let obstacles = vec![(Vec2::new(70.0, 60.0), 42.0)];
        let field = Field::new(&map, region(1), obstacles);
        let formation = opposite(Vec2::Y, armies(6), armies(6));
        let places = line_up(&field, &formation, &middles());
        let everybody: Vec<Vec2> = places.iter().flat_map(|it| all(it)).collect();
        assert!(everybody.iter().all(|it| field.is_free(*it)));

        // Nobody can walk where ships are, and the other way around.
        let ship = Fighter {
            means: Means::Water(ShipKind::Frigate.into()),
            ..fighter(None)
        };
        let field = Field::new(&map, region(1), Vec::new());
        let formation = opposite(Vec2::Y, vec![ship], Vec::new());
        assert_eq!(line_up(&field, &formation, &[MIDDLE]), [vec![None], vec![]]);
    }
}
