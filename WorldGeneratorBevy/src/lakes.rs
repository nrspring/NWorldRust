//! Finds places for lakes, and gives them their shapes.
//!
//! A lake lies on the way of a stream. Where the stream leaves it, the lake is as high as the
//! ground, and from there it reaches up the valley. It only covers ground whose water flows to
//! that place anyway, so it could never run over anywhere else.

use bevy::math::Vec2;
use world_view_bevy::{
    grid::{Grid, NOWHERE},
    noise::{Noise, Rng},
};

use crate::{flow::Stream, waterways::Site};

/// Half the width of a lake in the lowlands, in units, for the smallest and the largest size.
const HALF_WIDTHS: (f32, f32) = (4.0, 22.0);

/// How many places are looked at for each lake, and how many good ones are compared.
const TRIES: usize = 600;
const CHOICES: usize = 16;

/// More water than this many times what a lake needs doesn't make a place any better.
const MOST_WATER: f32 = 6.0;

/// If there is no room for a lake, it gets smaller in these steps before it is given up.
const SHRUNK: [f32; 6] = [1.0, 0.8, 0.64, 0.5, 0.4, 0.3];

/// How far from the middle of a lake that the user makes the stream can be that flows through it,
/// and how far from there it leaves the lake, compared to half its width.
const THROUGH: f32 = 0.6;
const OUTLET: f32 = 0.85;

/// How deep the ground is dug out for such a lake, compared to half its width. There is a least
/// and a most, in units.
const CUT_BY_HAND: f32 = 0.12;
const CUTS_BY_HAND: (f32, f32) = (1.2, 4.0);

/// How much higher such a lake can be than the ground where it ends, in units. It gets as high as
/// it takes to have room, but only if that makes it larger by at least this factor.
const RISES: [f32; 7] = [0.1, 0.2, 0.4, 0.7, 1.1, 1.6, 2.2];
const WORTH_IT: f32 = 1.05;

/// The least open land between two lakes, and between a lake and the sea, in units.
const APART: f32 = 8.0;

/// A lake is given up if it would cover fewer pixels than this.
const FEWEST_PIXELS: usize = 12;

/// Streams with less water than this can end in a lake even if they went elsewhere before. The
/// number is the area that the water comes from, in square units.
const LARGEST_TAKEN: f32 = 250.0;
const LARGEST_TAKEN_BY_HAND: f32 = 1500.0;

/// That is only so where the ground isn't lower than the lake by more than this, in units.
const LOWER: f32 = 0.5;

/// How far around a lake the ground can be changed to fit, in units.
const SHORES: f32 = 6.0;

/// A place for a lake.
#[derive(Clone, Copy)]
pub struct Plan {
    /// The stream that leaves it.
    pub outlet: u32,
    /// The middle, if the lake is round. Otherwise it follows the valley.
    center: Option<Vec2>,
    /// How far it reaches up the valley.
    pub length: f32,
    half_width: f32,
    /// How deep the ground is dug out for it at most.
    cut: f32,
    seed: u32,
}

/// Finds places for as many lakes as are asked for, as far as there are enough.
pub fn choose_lakes(site: &Site, random: &mut Rng) -> Vec<Plan> {
    let settings = site.settings;
    if site.flow.streams.is_empty() {
        return Vec::new();
    }
    let in_highlands = (settings.lakes as f32 * settings.highland_lakes).round() as u32;
    let (smallest, largest) = HALF_WIDTHS;
    let usual = smallest + (largest - smallest) * settings.lake_size.powf(1.3);

    let mut plans: Vec<Plan> = Vec::new();
    let mut taken = Vec::new();
    for number in 0..settings.lakes {
        // The first ones are the largest. High and low ones take turns, as evenly as possible.
        let rank = 1.8 * (number as f32 + 1.0).powf(-0.35);
        let size = usual * rank * random.range(0.7, 1.35);
        let high_ones = |count: u32| count * in_highlands / settings.lakes;
        let wants_high = high_ones(number + 1) > high_ones(number);
        let seed = random.seed();
        // Where there is no room for a lake, there may still be some for a smaller one.
        let choices = SHRUNK.map(|share| [(share, wants_high), (share, !wants_high)]);
        let found = choices.into_iter().flatten().find_map(|(share, is_high)| {
            let size = share * size;
            let (length, half_width, cut) = if is_high {
                (3.2 * size, 0.42 * size, 1.8)
            } else {
                (1.4 * size, size, 0.8)
            };
            let plan = Plan {
                outlet: NOWHERE,
                center: None,
                length,
                half_width: half_width.max(2.5 * site.pixels.cell),
                cut,
                seed,
            };
            plan.settle(site, is_high, &taken, random)
        });
        if let Some(plan) = found {
            taken.push(plan.surroundings(site));
            plans.push(plan);
        }
    }
    plans
}

impl Plan {
    /// A lake around a place that the user chose. There can't be any right at the coast.
    pub fn around(site: &Site, center: Vec2, width: f32, seed: u32) -> Option<Self> {
        let half_width = (width / 2.0).max(2.5 * site.pixels.cell);
        let is_within = |stream: u32, reach: f32| {
            let reach = reach.max(2.0 * site.grid.cell);
            site.place(stream).distance(center) < reach && site.coast[site.cell(stream)] >= SHORES
        };
        // The bottom of a valley is where most of the water is.
        let area = |stream: u32| site.flow.streams[stream as usize].area;
        let bottom = (0..site.flow.streams.len() as u32)
            .filter(|&stream| is_within(stream, THROUGH * half_width))
            .max_by(|&a, &b| area(a).total_cmp(&area(b)))?;
        let down_the_valley = site.downstream(bottom);
        let inside = down_the_valley.take_while(|&stream| is_within(stream, OUTLET * half_width));
        let (least, most) = CUTS_BY_HAND;
        Some(Self {
            outlet: inside.last().unwrap_or(bottom),
            center: Some(center),
            length: 2.0 * OUTLET * half_width,
            half_width,
            cut: (CUT_BY_HAND * half_width).clamp(least, most),
            seed,
        })
    }

    /// Whether another lake would be about where this one is.
    pub fn is_near(&self, site: &Site, other: &Self) -> bool {
        let ((middle, reach), (other, its_reach)) =
            (self.surroundings(site), other.surroundings(site));
        middle.distance(other) < reach + its_reach
    }

    /// How far a place is from the middle of the lake, compared to how far the lake reaches.
    pub fn farness(&self, site: &Site, place: Vec2) -> f32 {
        if let Some(center) = self.center {
            return center.distance(place) / self.half_width;
        }
        let mut gone = 0.0;
        let up_the_valley = site.upstream(self.outlet).take_while(|&stream| {
            gone += site.flow.streams[stream as usize].length;
            gone <= self.length + site.grid.cell
        });
        let middle: Vec<Vec2> = up_the_valley.map(|stream| site.place(stream)).collect();
        distance_to(&middle, place) / self.half_width
    }

    /// Looks for a good place that isn't taken.
    fn settle(
        self,
        site: &Site,
        is_high: bool,
        taken: &[(Vec2, f32)],
        random: &mut Rng,
    ) -> Option<Self> {
        // The water has to come from somewhere, and there has to be room for the lake.
        let least_area = 4.0 * self.length * self.half_width;
        let mut best = None;
        let mut choices = 0;
        for _ in 0..TRIES {
            let outlet = random.index(site.flow.streams.len()) as u32;
            let cell = site.cell(outlet);
            let area = site.flow.streams[outlet as usize].area;
            if area < least_area || site.high[cell] != is_high || site.coast[cell] < APART {
                continue;
            }
            let plan = Self { outlet, ..self };
            let (middle, reach) = plan.surroundings(site);
            let is_free = |&(other, its_reach): &(Vec2, f32)| {
                other.distance(middle) > reach + its_reach + APART
            };
            if site.coast[site.grid.index_at(middle)] < plan.half_width + APART
                || !taken.iter().all(is_free)
            {
                continue;
            }
            // The flatter the valley and the more water it has, the more room there is.
            let Some(end) = plan.end(site) else {
                continue;
            };
            let climb = site.height(site.place(end)) - site.height(site.place(outlet));
            let room = (area / least_area).min(MOST_WATER).ln() - climb.max(0.0) / self.cut;
            if best.is_none_or(|(_, most)| room > most) {
                best = Some((plan, room));
            }
            choices += 1;
            if choices == CHOICES {
                break;
            }
        }
        best.map(|(plan, _)| plan)
    }

    /// The stream where the lake ends up the valley, if the valley is long enough.
    fn end(&self, site: &Site) -> Option<u32> {
        let mut gone = 0.0;
        site.upstream(self.outlet).find(|&stream| {
            gone += site.flow.streams[stream as usize].length;
            gone >= self.length
        })
    }

    /// The middle of the lake, and how far it reaches from there.
    fn surroundings(&self, site: &Site) -> (Vec2, f32) {
        if let Some(center) = self.center {
            return (center, self.half_width);
        }
        let outlet = site.place(self.outlet);
        let end = self.end(site).map_or(outlet, |end| site.place(end));
        let reach = outlet.distance(end) / 2.0 + self.half_width;
        (outlet.midpoint(end), reach)
    }
}

/// A lake in its place.
pub struct Lake {
    /// How high the water is.
    pub level: f32,
    plan: Plan,
    /// The middle of the lake, which is a line if it follows a valley.
    middle: Vec<Vec2>,
    /// The part of the coarse grid around the lake, as a grid of its own.
    around: Grid,
    /// Where its north-west corner is.
    corner: Vec2,
    /// How much the ground there belongs to the lake. It is 1 where all water flows into it.
    own: Vec<f32>,
    bays: Noise,
}

impl Lake {
    /// A lake whose water can leave it at some level. If the user made it, it can be higher than
    /// that, because the wide lake that the user asked for may not fit into the valley otherwise.
    pub fn settled(site: &Site, plan: Plan, valley: Vec<Vec2>, level: f32) -> Self {
        let mut lake = Self::new(site, plan, valley, level);
        if let Some(center) = plan.center {
            let mut size = lake.size(site, center);
            for rise in RISES {
                let higher = Self::new(site, plan, Vec::new(), level + rise);
                let its_size = higher.size(site, center);
                if its_size > WORTH_IT * size {
                    (lake, size) = (higher, its_size);
                }
            }
        }
        lake
    }

    /// `valley` is where the stream runs that the lake is on, from the outlet upwards.
    pub fn new(site: &Site, plan: Plan, valley: Vec<Vec2>, level: f32) -> Self {
        let middle = plan.center.map_or(valley, |center| vec![center]);
        let cells = &site.grid;
        let reach = 1.8 * plan.half_width + SHORES;
        let low = middle.iter().copied().reduce(Vec2::min).unwrap_or_default();
        let high = middle.iter().copied().reduce(Vec2::max).unwrap_or_default();
        let last = Vec2::new((cells.width - 1) as f32, (cells.height - 1) as f32);
        let first = ((low - reach) / cells.cell).clamp(Vec2::ZERO, last).floor();
        let end = ((high + reach) / cells.cell).clamp(first, last).floor();
        let (left, top) = (first.x as usize, first.y as usize);
        let around = Grid {
            width: end.x as usize - left + 1,
            height: end.y as usize - top + 1,
            cell: cells.cell,
        };

        // Streams come after the ones that they flow into. One that leaves these surroundings
        // and comes back would be missed, but that isn't close to the lake.
        let mut streams: Vec<(u32, usize)> = (0..around.len())
            .map(|index| {
                let (x, y) = (index % around.width + left, index / around.width + top);
                (site.numbers[y * cells.width + x], index)
            })
            .filter(|(stream, _)| *stream != NOWHERE)
            .collect();
        streams.sort_unstable();
        let small = match plan.center {
            Some(_) => LARGEST_TAKEN_BY_HAND,
            None => LARGEST_TAKEN.min(site.spring()),
        };
        let mut own = vec![0.0; around.len()];
        for (stream, index) in streams {
            let Stream { into, area, .. } = site.flow.streams[stream as usize];
            let is_free = || {
                area < small
                    && site.coast[site.cell(stream)] > APART
                    && site.height(site.place(stream)) > level - LOWER
            };
            let flows_in = || {
                let cell = site.cell(into);
                let x = (cell % cells.width).checked_sub(left)?;
                let y = (cell / cells.width).checked_sub(top)?;
                (x < around.width && y < around.height).then(|| own[y * around.width + x])
            };
            let is_own =
                stream == plan.outlet || is_free() || (into != NOWHERE && flows_in() == Some(1.0));
            own[index] = if is_own { 1.0 } else { 0.0 };
        }
        Self {
            level,
            plan,
            middle,
            corner: first * cells.cell,
            own: around.blur(&own, cells.cell.max(2.0)),
            around,
            bays: Noise::new(plan.seed),
        }
    }

    /// Roughly how large the lake is. It counts more if it reaches the place where it should be.
    fn size(&self, site: &Site, center: Vec2) -> f32 {
        let depths = self.around.fill(|index| {
            let place = self.corner + self.around.center(index);
            self.depth(place, site.height(place))
        });
        let waters = self.around.areas(|index| depths[index] > 0.0, true);
        let largest = waters.sizes.iter().max().map_or(0, |size| *size);
        let there = waters.size_at(self.around.index_at(center - self.corner));
        largest as f32 + 2.0 * there as f32
    }

    /// Whether another lake whose water would leave it at a place comes so close that there is
    /// no land in between.
    pub fn touches(&self, outlet: Vec2, other: &Plan) -> bool {
        distance_to(&self.middle, outlet) < self.plan.half_width + other.half_width
    }

    /// Whether the lake is at a place.
    pub fn contains(&self, site: &Site, place: Vec2) -> bool {
        self.around.contains(place - self.corner) && self.depth(place, site.height(place)) > 0.0
    }

    /// Is above 0 in the lake and below it elsewhere, and at most 1. The height is that of the
    /// ground without the lake.
    fn depth(&self, place: Vec2, height: f32) -> f32 {
        let distance = distance_to(&self.middle, place) / self.plan.half_width;
        let dug = (height - self.level).max(0.0) / self.plan.cut;
        let bays = self
            .bays
            .layered(place / (0.9 * self.plan.half_width), 4, 0.5);
        let strange = 1.0 - self.around.sample(&self.own, place - self.corner);
        1.0 - distance - dug - 0.35 * bays - 1.5 * strange
    }

    /// The pixels in the lake and those around it, with how far they are inside of it in units.
    /// Returns nothing if there isn't much of a lake.
    pub fn fill(&self, site: &Site) -> Option<Vec<(usize, f32)>> {
        let pixels = &site.pixels;
        let size = Vec2::new(self.around.width as f32, self.around.height as f32);
        let first = (self.corner / pixels.cell).round();
        let end = ((self.corner + size * self.around.cell) / pixels.cell).round();
        let (left, top) = (first.x as usize, first.y as usize);
        let grid = Grid {
            width: (end.x as usize).min(pixels.width) - left,
            height: (end.y as usize).min(pixels.height) - top,
            cell: pixels.cell,
        };
        let on_map =
            |index: usize| (index / grid.width + top) * pixels.width + index % grid.width + left;
        let depths = grid.fill(|index| {
            let index = on_map(index);
            self.depth(pixels.center(index), site.ground[index])
        });

        // Ponds next to the lake aren't part of it.
        let waters = grid.areas(|index| depths[index] > 0.0, true);
        let (largest, &count) = (0..).zip(&waters.sizes).max_by_key(|(_, count)| **count)?;
        if count < FEWEST_PIXELS {
            return None;
        }
        let is_lake = grid.fill(|index| waters.of[index] == largest);
        let is_ground = grid.fill(|index| !is_lake[index]);
        let (to_lake, to_ground) = (grid.distances(&is_lake), grid.distances(&is_ground));

        // Counting pixels only gives a rough distance to the shore. The depth says where exactly
        // the shore is between them, but it can't be trusted further away.
        let slopes = grid.steepness(&depths);
        let inside = |index: usize| {
            let exact = (depths[index] / slopes[index].max(1e-6)).abs();
            let rough = f32::from(to_lake[index].max(to_ground[index])) * grid.cell;
            let distance = exact.clamp((rough - 1.5 * grid.cell).max(0.0), rough);
            if is_lake[index] { distance } else { -distance }
        };
        let is_other = |index: usize| depths[index] > 0.0 && !is_lake[index];
        let around = (0..grid.len())
            .filter(|&index| !is_other(index))
            .map(|index| (on_map(index), inside(index)))
            .filter(|(_, inside)| *inside > -SHORES);
        Some(around.collect())
    }
}

/// How far a place is from a line.
fn distance_to(line: &[Vec2], place: Vec2) -> f32 {
    let Some(start) = line.first() else {
        return f32::INFINITY;
    };
    let mut nearest = start.distance_squared(place);
    for pair in line.windows(2) {
        let way = pair[1] - pair[0];
        let offset = place - pair[0];
        let share = (offset.dot(way) / way.length_squared().max(1e-9)).clamp(0.0, 1.0);
        nearest = nearest.min(offset.distance_squared(way * share));
    }
    nearest.sqrt()
}
