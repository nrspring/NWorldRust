//! Lays mountain ranges over the land, and works out how fast the ground rises in and around
//! them. `erosion.rs` turns that into mountains.
//!
//! Everything is measured in units, which `grid.rs` explains.

use bevy::math::{Rect, Vec2};
use world_view_bevy::{
    grid::{Areas, Grid, NOWHERE, quantile, smooth_step},
    noise::{Noise, Rng},
};

use crate::landscape::MountainSettings;

/// How far the points of a range are apart.
pub const STEP: f32 = 3.0;

/// Continents with less land than this have no ranges.
const LEAST_LAND: f32 = 4000.0;

/// The length of the shortest range, compared to half its width.
const SHORTEST: f32 = 5.0;

/// Half the width of the narrowest range.
const NARROWEST: f32 = 6.0;

/// How much land a range covers, compared to its length and half its width.
const COVERS: f32 = 1.9;

/// How many places are looked at for a range, and how many of its possible courses. The longest
/// one is taken.
const PLACES: usize = 3000;
const COURSES: usize = 40;

/// Where mountains usually end, compared to half the width of their range.
const FOOT: f32 = 1.1;

/// How fast the ground rises in the middle of a range, in hills and in lowlands.
pub const MOUNTAINS_RISE: f32 = 6.4;
pub const HILLS_RISE: f32 = 0.65;
const LOWLANDS_RISE: f32 = 0.06;

/// The course of a range from one end to the other.
pub struct MountainRange {
    pub points: Vec<Vec2>,
    /// Half its width.
    pub width: f32,
    /// How fast it rises, compared to other ranges.
    strength: f32,
    /// How much land along the coast it leaves free.
    shore: f32,
    /// Whether the start and the end are at the coast. Otherwise the range peters out.
    at_sea: [bool; 2],
}

impl MountainRange {
    pub fn length(&self) -> f32 {
        self.points.len() as f32 * STEP
    }
}

/// The part of a range that a place belongs to.
#[derive(Clone, Copy, Default)]
pub struct Near {
    /// The number of the range, or nothing if there are no ranges.
    pub range: Option<u16>,
    /// The nearest of its points.
    pub point: u16,
    /// How far that is, compared to how far mountains reach there.
    pub distance: f32,
    /// On which side of the range this is.
    pub is_left: bool,
}

/// The land that ranges are laid over.
pub struct Site<'a> {
    pub grid: Grid,
    pub land: &'a [bool],
    pub continents: &'a Areas,
    /// How far each cell is from the sea.
    pub coast: Vec<f32>,
    /// The length of the shorter side of the map.
    pub short_side: f32,
    pub settings: &'a MountainSettings,
}

impl Site<'_> {
    fn area(&self, cells: usize) -> f32 {
        cells as f32 * self.grid.cell * self.grid.cell
    }

    /// Places enough ranges on every continent to cover the share of it that the user wants.
    pub fn place_ranges(&self) -> Vec<MountainRange> {
        let settings = self.settings;
        let depths = self.grid.blur(&self.coast, 6.0);
        let mut boxes = vec![Rect::EMPTY; self.continents.sizes.len()];
        let mut deepest = vec![0.0_f32; boxes.len()];
        for (index, &continent) in self.continents.of.iter().enumerate() {
            if continent != NOWHERE {
                let bounds = &mut boxes[continent as usize];
                *bounds = bounds.union_point(self.grid.center(index));
                let deepest = &mut deepest[continent as usize];
                *deepest = deepest.max(depths[index]);
            }
        }
        // The largest ones first, so that a new small island doesn't change anything elsewhere.
        let mut order: Vec<usize> = (0..boxes.len()).collect();
        order.sort_by_key(|&continent| std::cmp::Reverse(self.continents.sizes[continent]));

        let mut ranges = Vec::new();
        let mut missing = 0.0;
        let random = Rng::new(settings.seed.into());
        // Mountains that don't fit on their own continent can still go to another one after all
        // of them have had their turn.
        for round in 0..2 {
            for (rank, &continent) in order.iter().enumerate() {
                let land = self.area(self.continents.sizes[continent]);
                if land < LEAST_LAND {
                    break;
                }
                let own = settings.mountains * land;
                let mut wanted = if round == 0 { own } else { own.min(missing) };
                missing -= if round == 0 { 0.0 } else { wanted };
                let mut surveyor = Surveyor {
                    site: self,
                    depths: &depths,
                    continent: continent as u32,
                    bounds: boxes[continent],
                    // On a small continent, there would be no room for anything else.
                    shore: (settings.coasts * self.short_side).min(0.55 * deepest[continent]),
                    random: random.fork(2 * rank + round),
                };
                while let Some(range) = surveyor.lay_range(land, wanted, &ranges) {
                    wanted -= COVERS * range.width * range.length();
                    ranges.push(range);
                }
                missing += wanted;
            }
        }
        ranges
    }

    /// Finds the range that every cell belongs to.
    pub fn nearest(&self, ranges: &[MountainRange]) -> Vec<Near> {
        let mut random = Rng::new(self.settings.seed.into()).fork(1000);
        let bends = [Noise::new(random.seed()), Noise::new(random.seed())];
        let variety = Noise::new(random.seed());
        // How far mountains reach differs along a range.
        let widths: Vec<Vec<f32>> = ranges
            .iter()
            .enumerate()
            .map(|(number, range)| {
                let width = |point| {
                    let place = Vec2::new(point as f32 * STEP / 70.0, 10.0 * number as f32 + 5.5);
                    let varied = 1.0 + 0.45 * variety.layered(place, 3, 0.55);
                    range.width * (0.45 + 0.55 * range.fullness(point)) * varied.max(0.4)
                };
                (0..range.points.len()).map(width).collect()
            })
            .collect();

        let mut near = self.grid.fill(|index| {
            if !self.land[index] {
                return Near::default();
            }
            let place = self.grid.center(index);
            let bend = bends.map(|noise| noise.layered(place / 38.0, 3, 0.5));
            let bent = place + 9.0 * Vec2::from(bend);
            let mut best = Near::default();
            let mut least = f32::MAX;
            for (number, range) in ranges.iter().enumerate() {
                for (point, (&at, &width)) in range.points.iter().zip(&widths[number]).enumerate() {
                    let distance = at.distance_squared(bent) / (width * width);
                    if distance < least {
                        least = distance;
                        best.range = Some(number as u16);
                        best.point = point as u16;
                    }
                }
            }
            if let Some(number) = best.range {
                let range = &ranges[usize::from(number)];
                let point = usize::from(best.point);
                best.distance = least.sqrt() + self.nearness_to_coast(range, point, index);
                let along = range.direction(point);
                best.is_left = along.perp_dot(bent - range.points[point]) > 0.0;
            }
            best
        });

        // Makes all ranges somewhat wider or narrower, until they cover what the user wants.
        let mut distances: Vec<f32> = near
            .iter()
            .filter_map(|near| near.range.map(|_| near.distance))
            .collect();
        if !distances.is_empty() {
            let edge = quantile(&mut distances, self.settings.mountains) / FOOT;
            let edge = edge.clamp(0.7, 1.5);
            near.iter_mut().for_each(|near| near.distance /= edge);
        }
        near
    }

    /// Keeps the land along the coast free, except where a range runs into the sea.
    fn nearness_to_coast(&self, range: &MountainRange, point: usize, index: usize) -> f32 {
        let free = 0.85 * range.shore;
        let from_ends = [point, range.points.len() - 1 - point];
        let ends_here = range
            .at_sea
            .iter()
            .zip(from_ends)
            .any(|(&at_sea, points)| at_sea && points as f32 * STEP < free + 2.0 * range.width);
        if ends_here {
            return 0.0;
        }
        2.0 * (free - self.coast[index]).max(0.0) / range.width
    }

    /// How fast the ground rises in every cell.
    pub fn uplift(&self, ranges: &[MountainRange], near: &[Near]) -> Vec<f32> {
        let mut random = Rng::new(self.settings.seed.into()).fork(1001);
        let mut noise = || Noise::new(random.seed());
        let (hilly, plains, peaks, variety) = (noise(), noise(), noise(), noise());

        // The land closest to ranges is hilly, and some land elsewhere.
        let hilliness = self.grid.fill(|index| {
            let place = self.grid.center(index);
            let elsewhere = 0.42 + 0.75 * hilly.layered(place / 130.0, 4, 0.5);
            let foothills = match near[index].range {
                Some(_) => (-(near[index].distance / 2.6).powi(2)).exp(),
                None => 0.0,
            };
            foothills.max(elsewhere)
        });
        let mut on_land: Vec<f32> = (0..self.grid.len())
            .filter(|&index| self.land[index])
            .map(|index| hilliness[index])
            .collect();
        let share = self.settings.mountains + self.settings.hills;
        let hills_from = if on_land.is_empty() {
            f32::MAX
        } else {
            quantile(&mut on_land, 1.0 - share)
        };

        self.grid.fill(|index| {
            if !self.land[index] {
                return 0.0;
            }
            let place = self.grid.center(index);
            let mut rise = LOWLANDS_RISE * (1.0 + 0.7 * plains.layered(place / 70.0, 3, 0.5));
            if self.settings.hills > 0.0 {
                rise +=
                    HILLS_RISE * smooth_step(hills_from - 0.02, hills_from + 0.2, hilliness[index]);
            }
            let near = near[index];
            let mut shore = 7.0;
            if let Some(number) = near.range {
                let range = &ranges[usize::from(number)];
                let point = usize::from(near.point);
                let along = Vec2::new(point as f32 * STEP / 55.0, 10.0 * f32::from(number) + 0.5);
                let varied = 0.85 + 0.45 * variety.layered(along, 3, 0.55);
                let fullness = 0.12 + 0.88 * range.fullness(point);
                let power = range.strength * fullness * varied.clamp(0.3, 1.3);
                let uneven = 2.0 * self.settings.ruggedness;
                let peak = 1.0 + 0.75 * uneven * peaks.layered(place / 24.0, 3, 0.55);
                let core = (-0.55 * near.distance.powi(4)).exp();
                rise += MOUNTAINS_RISE * power * core * peak.max(0.25);
                if range.at_sea != [false; 2] {
                    shore = 3.5;
                }
            }
            // Nothing rises right at the coast.
            rise * (self.coast[index] / shore).min(1.0).powf(0.7)
        })
    }
}

impl MountainRange {
    /// How much of the range there is at a point, from 0 at an end that peters out to 1.
    fn fullness(&self, point: usize) -> f32 {
        let from_ends = [point, self.points.len() - 1 - point];
        let ends = self.at_sea.iter().zip(from_ends);
        let least = ends
            .map(|(&at_sea, points)| match at_sea {
                true => 1.0,
                false => points as f32 * STEP / (4.0 * self.width),
            })
            .fold(1.0, f32::min);
        least * (2.0 - least)
    }

    /// The direction it runs in at a point.
    fn direction(&self, point: usize) -> Vec2 {
        let next = (point + 1).min(self.points.len() - 1);
        (self.points[next] - self.points[point.saturating_sub(1)]).normalize_or(Vec2::X)
    }
}

/// Looks for a good course for ranges on a continent.
struct Surveyor<'a> {
    site: &'a Site<'a>,
    /// How far each cell is from the sea, without the small bumps in the coast.
    depths: &'a [f32],
    continent: u32,
    /// Contains all of the continent.
    bounds: Rect,
    /// How much land along the coast should stay free.
    shore: f32,
    random: Rng,
}

/// What a range should be like.
struct Plan {
    length: f32,
    width: f32,
    /// How far from the coast it runs. Otherwise it goes straight across.
    along_coast: Option<f32>,
    /// Whether it goes on until it is at the sea.
    to_sea: bool,
}

impl Surveyor<'_> {
    /// Finds a course for another range that covers up to a certain area, if there is room.
    fn lay_range(
        &mut self,
        land: f32,
        wanted: f32,
        others: &[MountainRange],
    ) -> Option<MountainRange> {
        let settings = self.site.settings;
        let usual = settings.width * self.site.short_side / 2.0;
        let mut width = usual * self.random.range(0.8, 1.2);
        let mut length = (0.35 + 1.85 * settings.length) * land.sqrt();
        length *= self.random.range(0.8, 1.2);
        // Little land for mountains makes ranges narrower first, and then shorter as well.
        width *= (wanted / (COVERS * width * length)).sqrt().clamp(0.65, 1.0);
        length = length.min(wanted / (COVERS * width)).max(SHORTEST * width);
        width = width.min((wanted / (COVERS * SHORTEST)).sqrt());
        if width < NARROWEST.max(1.5 * self.site.grid.cell) {
            return None;
        }

        let mut best: Option<MountainRange> = None;
        let mut courses = 0;
        for _ in 0..PLACES {
            let plan = Plan {
                length,
                width,
                along_coast: self
                    .random
                    .chance(0.9 - 0.6 * settings.length)
                    .then(|| self.shore + self.random.range(1.25, 2.2) * width),
                to_sea: self.random.chance(1.2 * settings.length - 0.1),
            };
            let Some(start) = self.find_start(&plan, others) else {
                continue;
            };
            let range = self.follow_course(&plan, start, others);
            if range.length() > 0.8 * length {
                return Some(range);
            }
            if range.length() >= SHORTEST * width
                && best
                    .as_ref()
                    .is_none_or(|best| best.length() < range.length())
            {
                best = Some(range);
            }
            courses += 1;
            if courses == COURSES {
                break;
            }
        }
        best
    }

    fn depth(&self, place: Vec2) -> f32 {
        self.site.grid.sample(self.depths, place)
    }

    /// The way inland. It is shorter where that isn't clear.
    fn inland(&self, place: Vec2) -> Vec2 {
        let step = 4.0_f32.max(self.site.grid.cell);
        let difference = |by| self.depth(place + by) - self.depth(place - by);
        Vec2::new(difference(Vec2::X * step), difference(Vec2::Y * step)) / (2.0 * step)
    }

    /// A random place that fits the plan, if the first one does.
    fn find_start(&mut self, plan: &Plan, others: &[MountainRange]) -> Option<Vec2> {
        let start = Vec2::new(
            self.random.range(self.bounds.min.x, self.bounds.max.x),
            self.random.range(self.bounds.min.y, self.bounds.max.y),
        );
        let index = self.site.grid.index_at(start);
        if self.site.continents.of[index] != self.continent {
            return None;
        }
        let depth = self.depth(start);
        let fits = match plan.along_coast {
            Some(wanted) => (depth - wanted).abs() < 0.3 * plan.width,
            None => depth > self.shore + 1.1 * plan.width,
        };
        (fits && self.is_free(start, plan.width, others)).then_some(start)
    }

    fn follow_course(
        &mut self,
        plan: &Plan,
        start: Vec2,
        others: &[MountainRange],
    ) -> MountainRange {
        let turn = Vec2::from_angle(self.random.range(-0.4, 0.4));
        let direction = match plan.along_coast {
            Some(_) => turn.rotate(self.inland(start).normalize_or(Vec2::X).perp()),
            None => Vec2::from_angle(self.random.range(0.0, std::f32::consts::TAU)),
        };
        let wind = Noise::new(self.random.seed());
        let strength = self.random.range(0.8, 1.15);

        let mut points = vec![start];
        let mut at_sea = [false; 2];
        // First from the start in one direction, and then in the other.
        for (end, direction) in [(1, direction), (0, -direction)] {
            at_sea[end] = self.follow(plan, direction, &wind, others, &mut points);
            points.reverse();
        }
        MountainRange {
            points,
            width: plan.width,
            strength,
            shore: self.shore,
            at_sea,
        }
    }

    /// Adds half of a range to the end of its points. Returns whether it ends at the sea.
    fn follow(
        &self,
        plan: &Plan,
        mut direction: Vec2,
        wind: &Noise,
        others: &[MountainRange],
        points: &mut Vec<Vec2>,
    ) -> bool {
        let grid = &self.site.grid;
        let side = if points.len() == 1 { 0.5 } else { 20.5 };
        let mut place = *points.last().expect("a range has a start");
        let mut gone = 0.0;
        let mut is_ending = false;
        while gone < plan.length / 2.0 || is_ending {
            let depth = self.depth(place);
            let inland = self.inland(place);
            // Goes straight on once the coast is ahead.
            is_ending |= plan.to_sea
                && depth < self.shore + 1.3 * plan.width
                && gone > 0.25 * plan.length
                && inland.normalize_or_zero().dot(direction) < -0.45;
            if !is_ending {
                let mut wanted = direction;
                let up = inland.normalize_or_zero();
                if let Some(distance) = plan.along_coast {
                    let along = if up.perp().dot(direction) > 0.0 {
                        up.perp()
                    } else {
                        -up.perp()
                    };
                    let off = ((distance - depth) / plan.width).clamp(-1.0, 1.0);
                    wanted += 0.1 * along + 0.1 * off * up;
                } else {
                    let near = (self.shore + 1.25 * plan.width - depth) / plan.width;
                    wanted += 0.12 * near.max(0.0) * up;
                }
                let turn = 0.09 * wind.layered(Vec2::new(gone / 45.0, side), 2, 0.5);
                direction = Vec2::from_angle(turn).rotate(wanted.normalize_or(direction));
            }
            place += STEP * direction;
            gone += STEP;
            if !grid.contains(place) || self.site.coast[grid.index_at(place)] <= 0.0 {
                return is_ending;
            }
            let too_close = !is_ending && self.depth(place) < 0.55 * (self.shore + plan.width);
            // It shouldn't curl up either, which would leave a block without a way through.
            let behind = (3.5 * plan.width + self.gap()) / STEP;
            let own = &points[..points.len().saturating_sub(behind as usize)];
            let apart = 2.4 * plan.width + self.gap();
            let curls = own.iter().any(|point| point.distance(place) < apart);
            if too_close || curls || !self.is_free(place, plan.width, others) {
                return false;
            }
            points.push(place);
        }
        false
    }

    /// The least amount of open land between ranges.
    fn gap(&self) -> f32 {
        self.site.settings.spacing * self.site.short_side
    }

    fn is_free(&self, place: Vec2, width: f32, others: &[MountainRange]) -> bool {
        others.iter().all(|other| {
            let apart = 1.2 * (width + other.width) + self.gap();
            let mut points = other.points.iter();
            points.all(|point| point.distance_squared(place) > apart * apart)
        })
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::UVec2;

    use world_view_bevy::grid::pixel_size;

    use super::*;
    const MAP: UVec2 = UVec2::new(400, 300);

    /// Lays ranges over a map that is all land except for its edges.
    fn lay(settings: MountainSettings) -> (Grid, Vec<MountainRange>, Vec<Near>) {
        let grid = Grid::over(MAP, 1);
        let land = grid.fill(|index| {
            let (x, y) = (index % 400, index / 400);
            (20..380).contains(&x) && (20..280).contains(&y)
        });
        let sea: Vec<bool> = land.iter().map(|land| !land).collect();
        let continents = grid.areas(|index| land[index], false);
        let distances = grid.distances(&sea);
        let site = Site {
            grid,
            land: &land,
            continents: &continents,
            coast: distances
                .iter()
                .map(|&cells| f32::from(cells) * grid.cell)
                .collect(),
            short_side: 300.0 * pixel_size(MAP),
            settings: &settings,
        };
        let ranges = site.place_ranges();
        let near = site.nearest(&ranges);
        (grid, ranges, near)
    }

    /// The share of the land that is in a range.
    fn covered(near: &[Near]) -> f32 {
        let mountains = near
            .iter()
            .filter(|it| it.range.is_some() && it.distance < FOOT);
        mountains.count() as f32 / (360.0 * 260.0)
    }

    #[test]
    fn ranges_cover_the_share_that_is_asked_for() {
        for seed in 0..4 {
            for mountains in [0.05, 0.12, 0.25] {
                let settings = MountainSettings {
                    seed,
                    mountains,
                    ..Default::default()
                };
                let covered = covered(&lay(settings).2);
                let difference = (covered / mountains - 1.0).abs();
                assert!(difference < 0.1, "{covered} instead of {mountains}");
            }
        }
        let flat = MountainSettings {
            mountains: 0.0,
            ..Default::default()
        };
        assert!(lay(flat).1.is_empty());
    }

    #[test]
    fn there_is_open_land_between_ranges() {
        for seed in 0..4 {
            let settings = MountainSettings {
                seed,
                mountains: 0.25,
                spacing: 0.1,
                ..Default::default()
            };
            let gap = settings.spacing * 300.0 * pixel_size(MAP);
            let ranges = lay(settings).1;
            for (number, range) in ranges.iter().enumerate() {
                for other in &ranges[..number] {
                    let apart = gap + 1.2 * (range.width + other.width);
                    let mut pairs = range
                        .points
                        .iter()
                        .flat_map(|a| other.points.iter().map(move |b| a.distance(*b)));
                    assert!(pairs.all(|distance| distance > apart));
                }
            }
        }
    }

    #[test]
    fn the_length_of_ranges_can_be_chosen() {
        let average = |length| {
            let mut sum = 0.0;
            let mut count = 0;
            for seed in 0..6 {
                let settings = MountainSettings {
                    seed,
                    length,
                    mountains: 0.2,
                    ..Default::default()
                };
                let ranges = lay(settings).1;
                sum += ranges.iter().map(MountainRange::length).sum::<f32>();
                count += ranges.len();
            }
            sum / count as f32
        };
        assert!(average(1.0) > 1.5 * average(0.0));
    }
}
