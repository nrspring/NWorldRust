//! Where a road can get to the other side of a river or a lake, and how long the bridge is there.
//! `bridges.rs` draws it.

use bevy::prelude::*;

use crate::road_land::RoadLand;

/// The widest water that there can be a bridge over, in map pixels.
pub const LONGEST: f32 = 12.0;

/// How long the parts of a bridge are, in map pixels. The ends stand on the ground.
const ARCH: f32 = 1.0;
const WIDE_ARCH: f32 = 1.5;
pub const END: f32 = 0.8;

/// How far the arches reach beyond the water, both sides together.
const SPARE: f32 = 0.1;

/// Bridges don't get closer to each other than this, in map pixels, from middle to middle.
const APART: f32 = 2.5;

/// How much higher one side of the water can be than the other, in map pixels, and how high both
/// can be over the water.
const UNEVEN: f32 = 0.7;
const HIGHEST: f32 = 1.1;

/// How far the water has to go on at both sides of a bridge, compared to how wide it is. Otherwise,
/// it is only a small bay that a road can go around.
const GOES_ON: f32 = 0.7;

/// The directions that a bridge can have. The opposite ones are the same bridges.
const DIRECTIONS: usize = 12;

/// One of the arches of a bridge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    Single,
    Wide,
}

impl Arch {
    pub fn length(self) -> f32 {
        match self {
            Self::Single => ARCH,
            Self::Wide => WIDE_ARCH,
        }
    }
}

/// A place for a bridge. It is always straight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossing {
    pub middle: Vec2,
    /// The direction from one end to the other.
    pub ahead: Vec2,
    /// How wide the water is, in map pixels.
    pub width: f32,
    /// Half of how long the arches are together.
    pub reach: f32,
}

impl Crossing {
    /// The bridge that goes in some direction over the water at a place. There is none if the
    /// water is too wide there, or if there is no solid ground behind it.
    pub fn straight(land: &RoadLand, water: Vec2, ahead: Vec2) -> Option<Self> {
        let crossing = Self::over(land, water, ahead, LONGEST)?;
        let width = crossing.width;
        let sides = [ahead.perp(), -ahead.perp()];
        let is_bay = |side: Vec2| {
            let on = shore(land, crossing.middle, side, LONGEST);
            on.is_some_and(|on| on < GOES_ON * width)
        };
        if sides.into_iter().any(is_bay) {
            return None;
        }
        let [from, to] = crossing.ends();
        for (end, back) in [(from, ahead), (to, -ahead)] {
            for place in [end, end + 0.5 * END * back] {
                let is_dry = land.inside_fresh(place) < 0.0;
                land.effort_at(place).filter(|_| is_dry)?;
            }
        }
        let water = crossing.water(land);
        let [from, to] = [from, to].map(|end| land.height_at(end));
        let is_even = (from - to).abs() < UNEVEN && from.max(to) - water < HIGHEST;
        is_even.then_some(crossing)
    }

    /// The same without asking whether anybody would build one there. The water only has to be less
    /// wide than this, in map pixels.
    pub fn over(land: &RoadLand, water: Vec2, ahead: Vec2, longest: f32) -> Option<Self> {
        let there = shore(land, water, ahead, longest)?;
        let back = shore(land, water, -ahead, longest)?;
        let width = there + back;
        let crossing = Self {
            middle: water + (there - back) / 2.0 * ahead,
            ahead,
            width,
            reach: arches_over(width).iter().map(|it| it.length()).sum::<f32>() / 2.0,
        };
        (0.1..longest).contains(&width).then_some(crossing)
    }

    /// The best bridge in about this direction and close to a place. `is_fine` says whether there
    /// can be one.
    pub fn near(
        land: &RoadLand,
        place: Vec2,
        ahead: Vec2,
        is_fine: impl Fn(&Self) -> bool,
    ) -> Option<Self> {
        let mut best: Option<(f32, Self)> = None;
        for aside in -3..=3 {
            let aside = 0.5 * aside as f32;
            let place = place + aside * ahead.perp();
            let steps = [0.0, 0.5, -0.5, 1.0, -1.0].map(|step| place + step * ahead);
            let Some(water) = steps.into_iter().find(|it| land.inside_fresh(*it) > 0.0) else {
                continue;
            };
            for turn in -4..=4 {
                let turn = 0.17 * turn as f32;
                let Some(crossing) =
                    Self::straight(land, water, ahead.rotate(Vec2::from_angle(turn)))
                else {
                    continue;
                };
                let toll = crossing.toll(land) + 0.2 * aside.abs() + 0.4 * turn.abs();
                if best.is_none_or(|(least, _)| toll < least) && is_fine(&crossing) {
                    best = Some((toll, crossing));
                }
            }
        }
        best.map(|(_, crossing)| crossing)
    }

    /// The best places for bridges in a part of the map, far enough away from each other and from
    /// those that are there already.
    pub fn all(
        land: &RoadLand,
        shores: impl Iterator<Item = Vec2>,
        there: &[Self],
        is_fine: impl Fn(&Self) -> bool,
    ) -> Vec<Self> {
        let mut found = Vec::new();
        for shore in shores {
            let directions = (0..DIRECTIONS).map(direction);
            let crossings = directions.filter_map(|ahead| Self::straight(land, shore, ahead));
            let rated = crossings
                .filter(&is_fine)
                .map(|crossing| (crossing.toll(land), crossing));
            found.extend(rated.min_by(|(a, _), (b, _)| a.total_cmp(b)));
        }
        found.sort_by(|(a, one), (b, other)| {
            let place = |it: &Self| (it.middle.x, it.middle.y);
            let [one, other] = [place(one), place(other)];
            a.total_cmp(b)
                .then(one.0.total_cmp(&other.0))
                .then(one.1.total_cmp(&other.1))
        });
        let mut chosen: Vec<Self> = Vec::new();
        for (_, rough) in found {
            let has_room = |it: &Self, chosen: &[Self]| {
                let mut others = there.iter().chain(chosen);
                others.all(|other| !other.is_close(it))
            };
            if has_room(&rough, &chosen) {
                // So far, there were only a few directions.
                let finer = Self::near(land, rough.middle, rough.ahead, |it| {
                    is_fine(it) && has_room(it, &chosen)
                });
                chosen.push(finer.unwrap_or(rough));
            }
        }
        chosen
    }

    /// How much it takes to build the bridge, compared to a map pixel of a road.
    pub fn toll(&self, land: &RoadLand) -> f32 {
        let [from, to] = self.ends();
        let [rise, fall] = [from, to].map(|end| land.height_at(end) - self.water(land));
        6.0 + 3.0 * self.width + 1.5 * (rise.max(fall) + (rise - fall).abs())
    }

    /// How long the bridge is from one end to the other, in map pixels.
    pub fn length(&self) -> f32 {
        2.0 * (self.reach + END)
    }

    /// What tells it apart from all others on the map. It is the same from both sides.
    pub fn key(&self) -> [u32; 2] {
        self.middle.to_array().map(f32::to_bits)
    }

    /// How high the water is, in map pixels.
    pub fn water(&self, land: &RoadLand) -> f32 {
        let places = [-0.4, 0.0, 0.4].map(|share| self.middle + share * self.width * self.ahead);
        let heights = places.map(|place| land.height_at(place));
        heights.into_iter().fold(f32::INFINITY, f32::min)
    }

    /// The arches from one side to the other.
    pub fn arches(&self) -> Vec<Arch> {
        arches_over(self.width)
    }

    /// Where a road gets to the bridge on one side, and where it leaves it on the other.
    pub fn ends(&self) -> [Vec2; 2] {
        let reach = (self.reach + END) * self.ahead;
        [self.middle - reach, self.middle + reach]
    }

    /// The same bridge, seen from the other side.
    pub fn turned(&self) -> Self {
        Self {
            ahead: -self.ahead,
            ..*self
        }
    }

    /// Whether there is not enough room for both.
    pub fn is_close(&self, other: &Self) -> bool {
        let far = self.reach + other.reach + 2.0 * END + APART;
        if self.middle.distance(other.middle) > far {
            return false;
        }
        let places = |it: &Self| {
            let [from, to] = it.ends();
            (0..=8).map(move |step| from.lerp(to, step as f32 / 8.0))
        };
        self.middle.distance(other.middle) < APART
            || places(self).any(|one| places(other).any(|it| it.distance(one) < 0.5 * APART))
    }
}

/// The arches that it takes to get over water of some width. There are never many more than
/// necessary, and the wide ones are in the middle.
fn arches_over(width: f32) -> Vec<Arch> {
    let halves = |length: f32| (2.0 * length).round() as usize;
    let needed = (2.0 * (width + SPARE)).ceil() as usize;
    if needed <= halves(ARCH) {
        return vec![Arch::Single];
    }
    let (wide, pair) = (halves(WIDE_ARCH), halves(2.0 * ARCH));
    let choices = (0..=2).map(|pairs: usize| {
        let count = needed.saturating_sub(pairs * pair).div_ceil(wide);
        (count * wide + pairs * pair, pairs, count)
    });
    let (_, pairs, count) = choices.min().unwrap_or_default();
    let side = || std::iter::repeat_n(Arch::Single, pairs);
    let middle = std::iter::repeat_n(Arch::Wide, count);
    side().chain(middle).chain(side()).collect()
}

/// Whether the water at a place is too wide for a bridge in all directions.
pub fn is_too_wide(land: &RoadLand, water: Vec2) -> bool {
    let mut directions = (0..DIRECTIONS).map(direction);
    directions.all(|ahead| {
        let ways = [ahead, -ahead].map(|ahead| shore(land, water, ahead, LONGEST));
        let [Some(there), Some(back)] = ways else {
            return true;
        };
        there + back >= LONGEST
    })
}

fn direction(number: usize) -> Vec2 {
    Vec2::from_angle(number as f32 / DIRECTIONS as f32 * std::f32::consts::PI)
}

/// How far it is from a place in the water to the shore, unless that is too far.
fn shore(land: &RoadLand, water: Vec2, ahead: Vec2, longest: f32) -> Option<f32> {
    let mut way = 0.0;
    while way < longest {
        // The shore can't be closer than that in any direction, or not by much.
        let inside = land.inside_fresh(water + way * ahead);
        if inside < 0.02 {
            return Some(way);
        }
        way += (0.8 * inside).max(0.05);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::road_land::tests::flat_map;

    /// A river that flows to the south in the middle of the map.
    fn river(width: f32) -> RoadLand {
        let fresh = |place: Vec2| width / 2.0 - (place.x - 30.0).abs();
        let map = flat_map(UVec2::new(60, 60), fresh, |_| false, |_| 1);
        RoadLand::new(&map)
    }

    const MIDDLE: Vec2 = Vec2::splat(30.0);

    #[test]
    fn has_as_many_arches_as_it_needs() {
        assert_eq!(arches_over(0.5), [Arch::Single]);
        assert_eq!(arches_over(1.4), [Arch::Wide]);
        let [narrow, wide] = [Arch::Single, Arch::Wide];
        assert_eq!(arches_over(3.2), [narrow, wide, narrow]);
        for width in 1..120 {
            let width = 0.1 * width as f32;
            let arches = arches_over(width);
            let length: f32 = arches.iter().map(|it| it.length()).sum();
            assert!(length >= width + SPARE - 1e-4, "{width}: {length}");
            assert!(length <= width + SPARE + 1.01, "{width}: {length}");
            let mut turned = arches.clone();
            turned.reverse();
            assert_eq!(arches, turned);
        }
    }

    #[test]
    fn stands_on_both_sides_of_the_water() {
        let land = river(3.0);
        let crossing = Crossing::straight(&land, MIDDLE + Vec2::X, Vec2::X).unwrap();
        assert!(crossing.middle.distance(MIDDLE) < 0.1, "{crossing:?}");
        assert!((crossing.width - 3.0).abs() < 0.2, "{crossing:?}");
        let [from, to] = crossing.ends();
        assert!(from.x < 28.5 - 0.5 * END && to.x > 31.5 + 0.5 * END);
        let [there, back] = [to, from].map(|end| land.inside_fresh(end));
        assert!(there < 0.0 && back < 0.0);
        assert_eq!(crossing.turned().ends(), [to, from]);
        assert_eq!(crossing.turned().turned(), crossing);
        // One that goes straight to the other side takes less.
        let aslant = Vec2::from_angle(0.5);
        let aslant = Crossing::straight(&land, MIDDLE, aslant).unwrap();
        assert!(aslant.width > crossing.width);
        assert!(aslant.toll(&land) > crossing.toll(&land));
        let near = |_: &Crossing| true;
        let best = Crossing::near(&land, MIDDLE, Vec2::from_angle(0.5), near).unwrap();
        assert!(best.ahead.dot(Vec2::X) > 0.98, "{best:?}");
        assert_eq!(
            Crossing::near(&land, MIDDLE, Vec2::X, |it| it.ahead.x < 0.0),
            None
        );
    }

    #[test]
    fn not_all_water_can_have_a_bridge() {
        let straight = |land: &RoadLand| Crossing::straight(land, MIDDLE, Vec2::X);
        assert!(straight(&river(LONGEST - 1.0)).is_some());
        assert_eq!(straight(&river(LONGEST + 1.0)), None);
        // A road can simply go around a pond.
        let pond = |place: Vec2| 1.5 - place.distance(MIDDLE);
        let size = UVec2::new(60, 60);
        let pond = flat_map(size, pond, |_| false, |_| 1);
        assert_eq!(straight(&RoadLand::new(&pond)), None);
        // There has to be some ground behind the river.
        let river = |place: Vec2| 1.5 - (place.x - 30.0).abs();
        let mountains = flat_map(size, river, |place| place.x > 32.0, |_| 1);
        assert_eq!(straight(&RoadLand::new(&mountains)), None);
        // One side is much higher than the other.
        let mut cliff = flat_map(size, river, |_| false, |_| 1);
        let mut relief = crate::map::Relief::flat(60 * 60);
        for index in 0..60 * 60 {
            relief.fresh[index] = cliff.fresh_at(index);
            relief.elevations[index] = if index % 60 > 31 { 200 } else { 60 };
        }
        cliff.set_relief(relief);
        assert_eq!(straight(&RoadLand::new(&cliff)), None);
    }

    #[test]
    fn bridges_leave_each_other_room() {
        let land = river(3.0);
        let shores = || (5..55).map(|y| Vec2::new(29.5, y as f32 + 0.5));
        let bridges = Crossing::all(&land, shores(), &[], |_| true);
        assert!((5..=20).contains(&bridges.len()), "{}", bridges.len());
        for (number, bridge) in bridges.iter().enumerate() {
            assert!(bridge.ahead.x.abs() > 0.95, "{bridge:?}");
            let others = &bridges[number + 1..];
            assert!(!others.iter().any(|other| other.is_close(bridge)));
        }
        assert_eq!(Crossing::all(&land, shores(), &[], |_| true), bridges);
        // All of them are too close to those that are there already.
        let more = Crossing::all(&land, shores(), &bridges, |it| it.middle.y < 20.0);
        assert!(more.iter().all(|it| !bridges.contains(it)));
        assert!(more.len() <= 2, "{more:?}");
    }
}
