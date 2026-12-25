//! The rough outline of a single continent, before noise breaks up its coast.
//!
//! An outline is assembled from tapered limbs: thick ones make the body, thin ones reach
//! out as peninsulas, others are carved out as inlets, and loose ones become islands.

use std::f32::consts::{PI, TAU};

use bevy::math::Vec2;
use world_view_bevy::noise::Rng;

use crate::continents::ContinentSettings;

/// How far, in outlines, the search for the coast reaches from the middle.
const REACH: f32 = 3.5;

/// How many steps the search for the coast takes across that distance.
const STEPS: usize = 84;

/// A straight stroke that is `start_radius` wide at one end and `end_radius` at the other.
#[derive(Clone, Copy)]
struct Limb {
    start: Vec2,
    end: Vec2,
    start_radius: f32,
    end_radius: f32,
}

impl Limb {
    /// Distance to the edge of the limb. Positive inside, negative outside.
    fn depth(&self, position: Vec2) -> f32 {
        let along = self.end - self.start;
        let share =
            ((position - self.start).dot(along) / along.length_squared().max(1e-9)).clamp(0.0, 1.0);
        let radius = self.start_radius + (self.end_radius - self.start_radius) * share;
        radius - position.distance(self.start + along * share)
    }
}

/// One continent around (0, 0). Without peninsulas and inlets it has the area of a circle
/// with a radius of 1.
#[derive(Default)]
pub struct Outline {
    body: Vec<Limb>,
    peninsulas: Vec<Limb>,
    inlets: Vec<Limb>,
    islands: Vec<Limb>,
    /// No part of the outline is farther than this from the middle.
    pub extent: f32,
}

/// A place on the coast, and the direction that leads straight out to sea.
#[derive(Clone, Copy)]
struct Shore {
    position: Vec2,
    seaward: Vec2,
}

impl Outline {
    /// `size` is the radius of this continent compared to an average one. Larger continents
    /// get more peninsulas, inlets and islands.
    pub fn new(settings: &ContinentSettings, size: f32, rng: &Rng) -> Self {
        let mut outline = Self {
            body: body(settings, &rng.fork(0)),
            ..Default::default()
        };
        outline.normalize();

        let coast = outline.coast();
        let mut used = Vec::new();
        let mut counts = rng.fork(1);
        let peninsulas = counts.round(settings.peninsulas as f32 * size);
        let inlets = counts.round(settings.inlets as f32 * size);
        let chains = counts.round(settings.islands * 5.0 * size);
        let large_islands = counts.round(settings.islands * 2.5 * size);
        // Taking turns spreads both kinds around the whole continent.
        for turn in 0..peninsulas.max(inlets) {
            if turn < peninsulas {
                let rng = &mut rng.fork(2).fork(turn);
                let shore = pick_shore(&coast, &mut used, rng);
                outline.add_peninsula(shore, settings.peninsula_length, rng);
            }
            if turn < inlets {
                let rng = &mut rng.fork(3).fork(turn);
                let shore = pick_shore(&coast, &mut used, rng);
                outline.add_inlet(shore, settings.inlet_depth, rng);
            }
        }
        for index in 0..chains {
            let rng = &mut rng.fork(4).fork(index);
            outline.add_island_chain(coast[rng.index(coast.len())], rng);
        }
        for index in 0..large_islands {
            let rng = &mut rng.fork(5).fork(index);
            outline.add_large_island(coast[rng.index(coast.len())], rng);
        }

        let limbs = [&outline.body, &outline.peninsulas, &outline.islands];
        outline.extent = limbs
            .into_iter()
            .flatten()
            .map(|limb| {
                (limb.start.length() + limb.start_radius).max(limb.end.length() + limb.end_radius)
            })
            .fold(0.0, f32::max);
        outline
    }

    /// Distance to the coast without inlets. Positive on land, negative at sea.
    pub fn mainland(&self, position: Vec2) -> f32 {
        let peninsulas = join(&self.peninsulas, position, 0.08);
        soft_max(self.body_depth(position), peninsulas, 0.14)
    }

    /// Distance to the shore of the nearest inlet. Positive in the water, negative on land.
    pub fn inlets(&self, position: Vec2) -> f32 {
        join(&self.inlets, position, 0.05)
    }

    /// Distance to the coast of the nearest island. Positive on land, negative at sea.
    pub fn islands(&self, position: Vec2) -> f32 {
        join(&self.islands, position, 0.02)
    }

    /// Circles that cover the body, as their middles and radii.
    pub fn circles(&self) -> impl Iterator<Item = (Vec2, f32)> {
        self.body
            .iter()
            .flat_map(|limb| [(limb.start, limb.start_radius), (limb.end, limb.end_radius)])
    }

    fn body_depth(&self, position: Vec2) -> f32 {
        join(&self.body, position, 0.3)
    }

    /// Moves the body to the middle and scales it to the area of a circle with radius 1.
    fn normalize(&mut self) {
        // Roughly centered first, so that the whole body is within reach.
        let ends = self.body.iter().map(|limb| limb.start + limb.end);
        let middle = ends.sum::<Vec2>() / (2 * self.body.len()) as f32;
        self.transform(middle, 1.0);

        let step = 2.0 * REACH / STEPS as f32;
        let (mut count, mut sum) = (0, Vec2::ZERO);
        for position in grid() {
            if self.body_depth(position) > 0.0 {
                count += 1;
                sum += position;
            }
        }
        let middle = sum / count.max(1) as f32;
        self.transform(middle, (PI / (count.max(1) as f32 * step * step)).sqrt());
    }

    /// Moves `middle` to (0, 0) and then scales the body.
    fn transform(&mut self, middle: Vec2, scale: f32) {
        for limb in &mut self.body {
            limb.start = (limb.start - middle) * scale;
            limb.end = (limb.end - middle) * scale;
            limb.start_radius *= scale;
            limb.end_radius *= scale;
        }
    }

    /// Places all around the coast of the body.
    fn coast(&self) -> Vec<Shore> {
        let step = 2.0 * REACH / STEPS as f32;
        grid()
            .filter_map(|position| {
                let depth = self.body_depth(position);
                if !(0.0..step).contains(&depth) {
                    return None;
                }
                let slope = Vec2::new(
                    self.body_depth(position + Vec2::X * step) - depth,
                    self.body_depth(position + Vec2::Y * step) - depth,
                );
                let seaward = (-slope).try_normalize()?;
                Some(Shore {
                    position: position + seaward * depth,
                    seaward,
                })
            })
            .collect()
    }

    /// A stroke that winds out to sea and narrows, sometimes with a wider end.
    fn add_peninsula(&mut self, shore: Shore, length: f32, rng: &mut Rng) {
        let length = (0.2 + 1.1 * length) * rng.range(0.55, 1.25);
        let width = rng.range(0.1, 0.2) + 0.05 * length;
        let bulge = if rng.chance(0.35) {
            rng.range(0.7, 1.1)
        } else {
            0.3
        };
        let bend = rng.range(-1.3, 1.3);
        let heading = shore.seaward.rotate(Vec2::from_angle(rng.range(-0.8, 0.8)));

        let segments = 5;
        let mut position = shore.position - shore.seaward * 0.15;
        let mut radius = width * 1.3;
        for segment in 1..=segments {
            let share = segment as f32 / segments as f32;
            let turn = bend * share + rng.range(-0.3, 0.3);
            let next = position
                + heading.rotate(Vec2::from_angle(turn)) * (length + 0.15) / segments as f32;
            let taper = 1.0 + (0.35 - 1.0) * share;
            let next_radius = if segment == segments {
                width * bulge
            } else {
                width * taper * rng.range(0.75, 1.25)
            };
            self.peninsulas.push(Limb {
                start: position,
                end: next,
                start_radius: radius,
                end_radius: next_radius,
            });
            (position, radius) = (next, next_radius);
        }
    }

    /// A stroke that winds inland and narrows. It stops before it cuts the continent in two.
    fn add_inlet(&mut self, shore: Shore, depth: f32, rng: &mut Rng) {
        let length = (0.15 + 0.95 * depth) * rng.range(0.55, 1.25);
        let gulf = rng.chance(0.4);
        let width = if gulf {
            rng.range(0.13, 0.26) * (0.6 + 0.8 * depth)
        } else {
            rng.range(0.045, 0.1)
        };
        let bend = rng.range(-1.2, 1.2);
        let heading = -shore.seaward.rotate(Vec2::from_angle(rng.range(-0.6, 0.6)));

        let segments = 5;
        let step = length / segments as f32;
        let mut position = shore.position;
        let mut radius = width;
        let mut carved = vec![Limb {
            start: shore.position + shore.seaward * 0.3,
            end: position,
            start_radius: width * 1.5,
            end_radius: width,
        }];
        for segment in 1..=segments {
            let share = segment as f32 / segments as f32;
            let turn = bend * share + rng.range(-0.35, 0.35);
            let next = position + heading.rotate(Vec2::from_angle(turn)) * step;
            let next_radius = width * (1.0 - 0.75 * share);

            let inland = self.body_depth(next);
            let past_the_middle = segment > 1 && inland < self.body_depth(position);
            let meets_another = self
                .inlets
                .iter()
                .any(|inlet| inlet.depth(next) > -(next_radius + 0.1));
            if past_the_middle || meets_another || inland < next_radius * 1.5 && segment > 2 {
                break;
            }
            carved.push(Limb {
                start: position,
                end: next,
                start_radius: radius,
                end_radius: next_radius,
            });
            (position, radius) = (next, next_radius);
        }
        self.inlets.append(&mut carved);
    }

    /// Small islands strung along a curve off the coast.
    fn add_island_chain(&mut self, shore: Shore, rng: &mut Rng) {
        let mut position = shore.position + shore.seaward * rng.range(0.15, 0.5);
        let side = if rng.chance(0.5) { 1.0 } else { -1.0 };
        let mut heading = shore
            .seaward
            .rotate(Vec2::from_angle(side * rng.range(0.4, 1.5)));
        let bend = side * rng.range(-0.1, 0.35);
        for _ in 0..3 + rng.index(7) {
            // Squaring makes small islands more common than larger ones.
            let radius = 0.025 + 0.085 * rng.range(0.0, 1.0).powi(2);
            let half = heading.rotate(Vec2::from_angle(rng.range(-0.5, 0.5))) * radius * 1.1;
            self.islands.push(Limb {
                start: position - half,
                end: position + half,
                start_radius: radius,
                end_radius: radius * rng.range(0.5, 1.0),
            });
            heading = heading.rotate(Vec2::from_angle(bend + rng.range(-0.15, 0.15)));
            position += heading * rng.range(0.13, 0.27);
        }
    }

    /// A long island, broken off along the coast.
    fn add_large_island(&mut self, shore: Shore, rng: &mut Rng) {
        let radius = rng.range(0.07, 0.16);
        let middle = shore.position + shore.seaward * (radius + rng.range(0.15, 0.55));
        let along = shore
            .seaward
            .perp()
            .rotate(Vec2::from_angle(rng.range(-0.6, 0.6)));
        let bend = Vec2::from_angle(rng.range(-0.7, 0.7));
        let half = along * radius * rng.range(0.8, 1.9);
        for (end, end_radius) in [
            (middle - half, radius * rng.range(0.35, 0.8)),
            (middle + half.rotate(bend), radius * rng.range(0.35, 0.8)),
        ] {
            self.islands.push(Limb {
                start: middle,
                end,
                start_radius: radius,
                end_radius,
            });
        }
    }
}

/// A winding backbone of thick lobes, with smaller lobes attached to its sides.
fn body(settings: &ContinentSettings, rng: &Rng) -> Vec<Limb> {
    let irregularity = settings.irregularity;
    let stride = 0.15 + 0.95 * settings.elongation;
    let mut limbs: Vec<Limb> = Vec::new();

    let mut counts = rng.fork(0);
    let segments = 2 + counts.round(irregularity * 2.0);
    let side_lobes = counts.round(irregularity * 4.0);

    let rng = &mut rng.fork(1);
    let lobe = |rng: &mut Rng| 0.6 * (1.0 + irregularity * rng.range(-0.5, 0.35));
    let mut heading = rng.range(0.0, TAU);
    let mut position = Vec2::ZERO;
    let mut radius = lobe(rng);
    let bend = rng.range(-0.7, 0.7) * irregularity;
    for _ in 0..segments {
        heading += bend + rng.range(-0.8, 0.8) * irregularity;
        let next = position + Vec2::from_angle(heading) * stride * rng.range(0.7, 1.3);
        let next_radius = lobe(rng);
        limbs.push(Limb {
            start: position,
            end: next,
            start_radius: radius,
            end_radius: next_radius,
        });
        (position, radius) = (next, next_radius);
    }

    for index in 0..side_lobes {
        let rng = &mut rng.fork(index);
        let from = limbs[rng.index(limbs.len())];
        let direction = Vec2::from_angle(rng.range(0.0, TAU));
        let radius = rng.range(0.2, 0.45);
        limbs.push(Limb {
            start: from.start,
            end: from.start + direction * (from.start_radius + rng.range(0.1, 0.55)),
            start_radius: radius * rng.range(0.5, 1.0),
            end_radius: radius,
        });
    }
    limbs
}

/// Picks a place on the coast that is well away from those already used.
fn pick_shore(coast: &[Shore], used: &mut Vec<Vec2>, rng: &mut Rng) -> Shore {
    let shore = (0..10)
        .map(|_| coast[rng.index(coast.len())])
        .map(|shore| {
            let nearest = used
                .iter()
                .map(|other| other.distance_squared(shore.position))
                .fold(f32::MAX, f32::min);
            (shore, nearest)
        })
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(shore, _)| shore)
        .expect("there is at least one candidate");
    used.push(shore.position);
    shore
}

fn grid() -> impl Iterator<Item = Vec2> {
    let step = 2.0 * REACH / STEPS as f32;
    (0..STEPS * STEPS).map(move |index| {
        Vec2::new((index % STEPS) as f32, (index / STEPS) as f32) * step - REACH + step / 2.0
    })
}

/// All limbs as one shape, with rounded corners where they meet.
fn join(limbs: &[Limb], position: Vec2, rounding: f32) -> f32 {
    limbs.iter().fold(-1e6, |depth, limb| {
        soft_max(depth, limb.depth(position), rounding)
    })
}

/// The larger of two depths, blended where they are within `rounding` of each other.
fn soft_max(a: f32, b: f32, rounding: f32) -> f32 {
    let blend = (rounding - (a - b).abs()).max(0.0);
    a.max(b) + blend * blend / (4.0 * rounding)
}
