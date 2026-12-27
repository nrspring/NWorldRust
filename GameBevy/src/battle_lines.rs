//! Where the units of both sides stand when a battle begins. They are at opposite ends of the
//! region and look at each other: those who fight up close in front, with the riders at both ends
//! of that line, then the archers, and the individuals behind them.

use std::collections::HashSet;

use bevy::prelude::*;
use world_view_bevy::{map::WorldMap, region::RegionId};

use crate::{
    day::Day,
    ground,
    troops::TroopKind,
    units::{Info, Means, Unit},
};

/// How much space there is for each of them in a row, and from one row to the next, in map pixels.
const SPACE: f32 = 8.0;
const ROWS_APART: f32 = 7.0;

/// How many there are in a row at most.
const LONGEST_ROW: usize = 8;

/// How far the front rows are from each other at most, in map pixels.
const FARTHEST: f32 = 48.0;

/// How far they stay away from where the region ends, in map pixels, and how far behind the front
/// row there is still land in the region for the others.
const EDGE: f32 = 3.0;
const BEHIND: f32 = 10.0;

/// How much further away than it is a place in the woods seems to be, on foot and on horseback.
/// Everybody can be seen better in the open, and riders can't get out of woods.
const WOODS: (f32, f32) = (12.0, 60.0);

/// How many map pixels a row would move to the side so that one more of them has a place where they
/// should be.
const NOWHERE: f32 = 25.0;

/// What there is to know about somebody who needs a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fighter {
    /// What kind of troop they are, unless they are an individual or a ship.
    pub kind: Option<TroopKind>,
    pub means: Means,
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
        }
    }

    /// The row that they belong in, from the front.
    fn row(self) -> usize {
        match (self.kind, self.means) {
            (Some(TroopKind::Archers | TroopKind::LongArchers), _) => 1,
            (Some(_), _) | (None, Means::Water(_)) => 0,
            (None, _) => 2,
        }
    }
}

/// The ground that a battle is on.
pub struct Field<'a> {
    map: &'a WorldMap,
    /// The middles of all pixels that aren't too close to where the region ends or to something
    /// else, such as buildings.
    places: Vec<Vec2>,
}

impl<'a> Field<'a> {
    /// `obstacles` are the middles of what nobody can stand on, with how far each reaches from
    /// there.
    pub fn new(map: &'a WorldMap, region: RegionId, obstacles: &[(Vec2, f32)]) -> Self {
        let around = [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y].map(|it| EDGE * it);
        let is_inside = |place: Vec2| ground::any_region_at(map, place) == Some(region);
        let width = map.width();
        let pixels = (0..).zip(map.regions().ids());
        let places = pixels.filter(|(_, there)| **there == region);
        let places = places
            .map(|(index, _): (u32, _)| UVec2::new(index % width, index / width).as_vec2() + 0.5);
        let places = places
            .filter(|place| around.iter().all(|it| is_inside(place + it)))
            .filter(|place| {
                let mut obstacles = obstacles.iter();
                obstacles.all(|(middle, reach)| middle.distance(*place) > reach + 1.0)
            });
        Self {
            map,
            places: places.collect(),
        }
    }

    /// How much further away than it is a place seems to be for somebody. There is nothing if they
    /// can't be there.
    fn trouble(&self, place: Vec2, means: Means) -> Option<f32> {
        let can_be_there = means.can_be_at(self.map, place);
        can_be_there.then(|| match (ground::is_wooded(self.map, place), means) {
            (false, _) => 0.0,
            (true, Means::Horse) => WOODS.1,
            (true, _) => WOODS.0,
        })
    }

    /// The places of everybody on both sides, in the same order. `ahead` is the direction from the
    /// first side to the second one. Somebody only has none if there is no ground for them at all.
    pub fn line_up(&self, ahead: Vec2, sides: [&[Fighter]; 2]) -> [Vec<Option<Vec2>>; 2] {
        let lines = sides.map(arrange);
        let fronts = self.fronts(ahead, sides, &lines);
        let mut taken: Vec<Vec2> = Vec::new();
        [0, 1].map(|side| {
            let back = if side == 0 { -ahead } else { ahead };
            let mut found = vec![None; sides[side].len()];
            for (number, offset) in &lines[side] {
                let wanted = fronts[side] + offset.x * ahead.perp() + offset.y * back;
                let place = self.place_near(wanted, sides[side][*number].means, &taken);
                taken.extend(place);
                found[*number] = place;
            }
            found
        })
    }

    /// The middles of both front rows. There is room for more rows behind them.
    fn fronts(
        &self,
        ahead: Vec2,
        sides: [&[Fighter]; 2],
        lines: &[Vec<(usize, Vec2)>; 2],
    ) -> [Vec2; 2] {
        // The land where everybody could be, if there is any.
        let is_open = |place: &&Vec2| {
            let mut means = sides.into_iter().flatten().map(|it| it.means);
            means.all(|it| it.can_be_at(self.map, **place))
        };
        let open: Vec<Vec2> = self.places.iter().filter(is_open).copied().collect();
        let open = if open.is_empty() { &self.places } else { &open };
        let mut ways: Vec<f32> = open.iter().map(|it| it.dot(ahead)).collect();
        ways.sort_by(f32::total_cmp);
        let (Some(first), Some(last)) = (ways.first(), ways.last()) else {
            return [self.map.size() / 2.0; 2];
        };
        // In a small region, they are at least somewhat apart.
        let room = BEHIND.min(0.25 * (last - first));
        // A narrow corner is no place for a row.
        let share = |share: f32| ways[(share * (ways.len() - 1) as f32) as usize];
        let ends = [
            (first + room).max(share(0.06)),
            (last - room).min(share(0.94)),
        ];
        let middle = f32::midpoint(ends[0], ends[1]);
        let half = ((ends[1] - ends[0]) / 2.0).min(FARTHEST / 2.0);

        let pixels: HashSet<IVec2> = open.iter().map(|it| it.as_ivec2()).collect();
        [(0, middle - half), (1, middle + half)].map(|(side, way)| {
            let near = open.iter().filter(|it| (it.dot(ahead) - way).abs() < 1.0);
            let mut besides: Vec<f32> = near.map(|it| it.dot(ahead.perp())).collect();
            besides.sort_by(f32::total_cmp);
            let middle = besides.get(besides.len() / 2).copied().unwrap_or_default();
            let front = |beside: f32| way * ahead + beside * ahead.perp();
            let back = if side == 0 { -ahead } else { ahead };
            // In the middle of the land there, unless there is a better place for most of them.
            let trouble = |beside: f32| {
                let each = lines[side].iter().map(|(number, offset)| {
                    let place = front(beside + offset.x) + offset.y * back;
                    let trouble = self.trouble(place, sides[side][*number].means);
                    let trouble = trouble.filter(|_| pixels.contains(&place.as_ivec2()));
                    trouble.map_or(NOWHERE, |it| it.min(NOWHERE))
                });
                each.sum::<f32>() + (beside - middle).abs()
            };
            let rated = besides.iter().map(|it| (trouble(*it), *it));
            let best = rated.min_by(|a, b| a.0.total_cmp(&b.0));
            front(best.map_or(middle, |it| it.1))
        })
    }

    /// The best place around the one where somebody should be, with enough space around it.
    fn place_near(&self, wanted: Vec2, means: Means, taken: &[Vec2]) -> Option<Vec2> {
        // If there isn't enough room for all, they stand closer together.
        [0.8, 0.45, 0.2, 0.0].into_iter().find_map(|share| {
            let is_free = |place: &&Vec2| {
                let mut taken = taken.iter();
                taken.all(|it| it.distance(**place) >= share * SPACE)
            };
            let free = self.places.iter().filter(is_free);
            let rated = free.filter_map(|it| {
                let trouble = self.trouble(*it, means)?;
                Some((it.distance(wanted) + trouble, *it))
            });
            Some(rated.min_by(|a, b| a.0.total_cmp(&b.0))?.1)
        })
    }
}

/// Where everybody would be with enough room, compared to the middle of the front row: how far to
/// the side, and how far behind it. The first ones are the most important.
fn arrange(fighters: &[Fighter]) -> Vec<(usize, Vec2)> {
    let mut found = Vec::new();
    let mut depth = 0;
    for row in 0..3 {
        let numbers = (0..fighters.len()).filter(|it| fighters[*it].row() == row);
        // Riders are at the ends, so they come last.
        let mut numbers: Vec<usize> = numbers.collect();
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

    fn region(number: usize) -> RegionId {
        RegionId::new(RegionKind::Land, number)
    }

    /// A map whose middle is one region, and its margin another one. Woods are only where
    /// `is_wooded` says so.
    fn map(is_wooded: impl Fn(UVec2) -> bool) -> WorldMap {
        let mut map = WorldMap::new(SIDE, SIDE);
        let pixels = (SIDE * SIDE) as usize;
        let places = || (0..SIDE * SIDE).map(|index| UVec2::new(index % SIDE, index / SIDE));
        let mut relief = Relief::flat(pixels);
        relief.cover.woods = places().map(is_wooded).collect();
        map.set_land(vec![true; pixels], relief);
        let is_inside = |it: UVec2| it.min_element() >= 10 && it.max_element() < SIDE - 10;
        let regions = places().map(|it| region(if is_inside(it) { 1 } else { 2 }));
        map.set_regions(Arc::new(RegionMap::new(regions.collect())));
        map
    }

    fn fighter(kind: Option<TroopKind>) -> Fighter {
        Fighter {
            kind,
            means: kind.map_or(Means::Land, TroopKind::means),
        }
    }

    /// What a dropped army has, and somebody who leads it.
    fn army() -> Vec<Fighter> {
        let kinds = [
            None,
            Some(TroopKind::LightCavalry),
            Some(TroopKind::LightTroops),
            Some(TroopKind::HeavyTroops),
            Some(TroopKind::Archers),
            Some(TroopKind::HeavyCavalry),
            Some(TroopKind::LongArchers),
        ];
        kinds.map(fighter).to_vec()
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

    #[test]
    fn both_sides_face_each_other() {
        let map = map(|_| false);
        let field = Field::new(&map, region(1), &[]);
        let army = army();
        for ahead in [Vec2::X, Vec2::NEG_Y, Vec2::new(0.6, 0.8)] {
            let [own, other] = field.line_up(ahead, [&army, &army]).map(|it| all(&it));
            // How far everybody is from the middle of the front row, towards the others.
            let ways = |places: &[Vec2], ahead: Vec2| {
                places.iter().map(|it| it.dot(ahead)).collect::<Vec<_>>()
            };
            let [ours, theirs] = [ways(&own, ahead), ways(&other, ahead)];
            let front = ours[2];
            assert!((theirs[2] - front - FARTHEST).abs() < 2.0);
            for ways in [ours, ways(&other, -ahead)] {
                let front = ways[2];
                for foot_or_horse in [1, 3, 5] {
                    assert!((ways[foot_or_horse] - front).abs() < 1.5);
                }
                for archers in [4, 6] {
                    assert!((ways[archers] - front + ROWS_APART).abs() < 1.5);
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
        let is_wooded = |it: UVec2| it.y >= 40;
        let map = map(is_wooded);
        let building = (Vec2::new(36.0, 30.0), 5.0);
        let field = Field::new(&map, region(1), &[building]);
        let army = army();
        let places = field.line_up(Vec2::X, [&army, &army]).map(|it| all(&it));
        for place in places.concat() {
            assert!(!ground::is_wooded(&map, place), "{place}");
            assert!(place.distance(building.0) > building.1);
            assert!(place.min_element() > 10.0);
        }
    }

    #[test]
    fn there_is_a_place_for_large_armies_too() {
        let map = map(|_| false);
        // Most of the region is built up.
        let field = Field::new(&map, region(1), &[(Vec2::new(70.0, 60.0), 42.0)]);
        let army = army().repeat(6);
        let places = field.line_up(Vec2::Y, [&army, &army]).map(|it| all(&it));
        assert_apart(&places.concat(), 0.1);

        // Nobody can walk where ships are, and the other way around.
        let ship = Fighter {
            kind: None,
            means: Means::Water(ShipKind::Frigate),
        };
        let field = Field::new(&map, region(1), &[]);
        assert_eq!(field.line_up(Vec2::Y, [&[ship], &[]]), [vec![None], vec![]]);
    }
}
