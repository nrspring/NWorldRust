//! Lets the streets of a city grow, from its middle outward. They bend around what is in their
//! way, and side streets branch off until there are blocks for houses in between.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::prelude::*;

use crate::{
    city_plan::{LOT, SIDEWALK},
    city_site::{Quad, Site, direction, heading_of},
    noise::{Noise, Rng},
};

/// Half of how wide streets are, in map pixels.
pub const MAIN: f32 = 0.2;
const SIDE: f32 = 0.14;

/// How much they usually grow at a time, and how much at least, in map pixels.
const STEP: f32 = 0.5;
const SHORTEST: f32 = 0.05;

/// How long all of them are together at most.
const LONGEST: f32 = 190.0;

/// How far they stay away from what can't be built on.
const MARGIN: f32 = 0.3;

/// A street turns into another one that is this close ahead.
const JOIN: f32 = 1.4;

/// The least space between two streets next to each other. One row of houses fits in.
const APART: f32 = 1.75;

/// How far streets are apart that have two rows of houses between them, back to back.
const BLOCK_DEPTH: f32 = 2.0 * (LOT.y + SIDEWALK + SIDE);

/// How much a street can turn at a time.
const TURNS: [f32; 11] = [
    0.0, -0.12, 0.12, -0.25, 0.25, -0.4, 0.4, -0.6, 0.6, -0.85, 0.85,
];

/// If the middle of a city is this close to something that is in the way, such as a coast, its
/// streets follow that.
const NEAR_EDGE: f32 = 4.5;

/// What a city looks like from above.
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    /// Where the main streets lead, as angles clockwise from north.
    pub arms: Vec<f32>,
    /// How much streets wander, from 0 on.
    bends: f32,
    /// How far side streets can be from a right angle.
    skew: f32,
    /// How many lots there are up to the first side street, and from one to the next. These are
    /// the lowest and the highest numbers.
    first: (usize, usize),
    block: (usize, usize),
    /// How much further out houses along the main streets are for how early they get built. The
    /// lower it is, the longer the city.
    pub pull: f32,
}

impl Pattern {
    /// Decides what suits a place.
    pub fn choose(site: &Site, middle: Vec2, random: &mut Rng) -> Self {
        let way_out = site.way_out(middle);
        let anywhere = random.range(0.0, TAU);
        let kind = random.range(0.0, 1.0);
        let organic = Self {
            arms: Vec::new(),
            bends: 1.0,
            skew: 0.2,
            first: (1, 2),
            block: (2, 3),
            pull: 0.8,
        };
        if site.clearance(middle) < NEAR_EDGE && way_out.length() > 0.4 {
            // Along the coast or the border, with one street that leads away from it.
            let away = heading_of(way_out);
            return Self {
                arms: vec![away - FRAC_PI_2, away + FRAC_PI_2, away],
                bends: 0.6,
                skew: 0.1,
                ..organic
            };
        }
        match kind {
            // A village along a road.
            ..0.3 => Self {
                arms: vec![anywhere, anywhere + PI + random.range(-0.4, 0.4)],
                first: (2, 3),
                pull: 0.55,
                ..organic
            },
            // Roads from everywhere meet in a market place.
            0.3..0.7 => {
                let count = 3 + random.index(3);
                let arms = (0..count).map(|number| {
                    anywhere + number as f32 / count as f32 * TAU + random.range(-0.2, 0.2)
                });
                Self {
                    arms: arms.collect(),
                    ..organic
                }
            }
            // Someone has planned it.
            _ => Self {
                arms: (0..4).map(|n| anywhere + n as f32 * FRAC_PI_2).collect(),
                bends: 0.0,
                skew: 0.0,
                first: (1, 1),
                block: (2, 2),
                pull: 0.9,
            },
        }
    }
}

/// A place on a street.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    pub place: Vec2,
    /// The one before it on the way out from the middle.
    pub before: Option<usize>,
    /// How far it is from the middle, along the streets.
    pub way: f32,
    /// Where the street leads there.
    heading: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Street {
    /// The numbers of the places that it leads to, on the way out.
    pub nodes: Vec<usize>,
    /// How often one has to turn off to get here. The streets with an odd number lead away from
    /// a main street, and those with an even one run next to it.
    pub level: u32,
}

impl Street {
    pub fn is_main(&self) -> bool {
        self.level == 0
    }

    pub fn half_width(&self) -> f32 {
        if self.is_main() { MAIN } else { SIDE }
    }
}

/// All streets of a city. The first place is its middle.
#[derive(Clone, Debug, PartialEq)]
pub struct Streets {
    pub nodes: Vec<Node>,
    pub streets: Vec<Street>,
}

/// The end of a street that still grows.
struct Tip {
    street: usize,
    heading: f32,
    /// How far it is until the next side street.
    left: f32,
}

/// What comes next for a street.
enum Next {
    On(Vec2, f32),
    Into(usize),
    End,
}

struct Growth<'a> {
    site: &'a Site<'a>,
    /// What streets stay out of.
    closed: &'a [Quad],
    pattern: &'a Pattern,
    wind: Noise,
    streets: Streets,
    tips: Vec<Tip>,
}

/// Makes the streets around a square. They stay out of the `closed` parts of the ground.
pub fn grow(
    site: &Site,
    square: &Quad,
    closed: &[Quad],
    pattern: &Pattern,
    random: &mut Rng,
) -> Streets {
    let middle = Node {
        place: square.middle,
        before: None,
        way: 0.0,
        heading: square.heading,
    };
    let mut growth = Growth {
        site,
        closed,
        pattern,
        wind: Noise::new(random.seed()),
        streets: Streets {
            nodes: vec![middle],
            streets: Vec::new(),
        },
        tips: Vec::new(),
    };
    for &heading in &pattern.arms {
        growth.leave_square(square, heading, random);
    }
    let mut length = 0.0;
    while length < LONGEST
        && let Some(tip) = growth.nearest_tip()
    {
        length += growth.extend(tip, random);
    }
    growth
        .streets
        .streets
        .retain(|street| street.nodes.len() > 1);
    growth.streets
}

impl Growth<'_> {
    /// Starts a main street at the edge of the square.
    fn leave_square(&mut self, square: &Quad, heading: f32, random: &mut Rng) {
        let ahead = direction(heading);
        let mut place = square.middle;
        while square.distance(place) < 0.0 {
            place += 0.05 * ahead;
        }
        self.streets.nodes.push(Node {
            place,
            before: Some(0),
            way: square.middle.distance(place),
            heading,
        });
        self.streets.streets.push(Street {
            nodes: vec![0, self.streets.nodes.len() - 1],
            level: 0,
        });
        self.tips.push(Tip {
            street: self.streets.streets.len() - 1,
            heading,
            left: self.length_of(self.pattern.first, random),
        });
    }

    /// The end of a street that is closest to the middle, so that all sides grow equally fast.
    fn nearest_tip(&mut self) -> Option<Tip> {
        let way = |tip: &Tip| self.streets.nodes[self.last(tip)].way;
        let (nearest, _) = self
            .tips
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| way(a).total_cmp(&way(b)))?;
        Some(self.tips.swap_remove(nearest))
    }

    fn last(&self, tip: &Tip) -> usize {
        let nodes = &self.streets.streets[tip.street].nodes;
        nodes[nodes.len() - 1]
    }

    /// Returns by how much the street has grown.
    fn extend(&mut self, mut tip: Tip, random: &mut Rng) -> f32 {
        let last = self.last(&tip);
        let from = self.streets.nodes[last];
        match self.next(&tip, from) {
            Next::End => 0.0,
            Next::Into(other) => {
                self.streets.streets[tip.street].nodes.push(other);
                from.place.distance(self.streets.nodes[other].place)
            }
            Next::On(place, heading) => {
                let length = from.place.distance(place);
                let node = self.streets.nodes.len();
                self.streets.nodes.push(Node {
                    place,
                    before: Some(last),
                    way: from.way + length,
                    heading,
                });
                self.streets.streets[tip.street].nodes.push(node);
                tip.heading = heading;
                tip.left -= length;
                if tip.left < SHORTEST {
                    self.branch(&tip, node, random);
                    tip.left += self.gap(self.streets.streets[tip.street].level, random);
                }
                self.tips.push(tip);
                length
            }
        }
    }

    /// How far it is from one side street to the next.
    fn gap(&self, level: u32, random: &mut Rng) -> f32 {
        match level % 2 {
            0 => self.length_of(self.pattern.block, random) + 2.0 * SIDE,
            _ => BLOCK_DEPTH,
        }
    }

    /// How long a row with some number of lots is.
    fn length_of(&self, lots: (usize, usize), random: &mut Rng) -> f32 {
        const SPARE: f32 = 0.15;
        let count = lots.0 + random.index(lots.1 - lots.0 + 1);
        count as f32 * LOT.x + SPARE
    }

    /// Starts side streets to the left and to the right.
    fn branch(&mut self, tip: &Tip, node: usize, random: &mut Rng) {
        let level = self.streets.streets[tip.street].level + 1;
        for side in [-1.0, 1.0] {
            let skew = random.range(-self.pattern.skew, self.pattern.skew);
            let left = self.gap(level, random);
            self.streets.streets.push(Street {
                nodes: vec![node],
                level,
            });
            self.tips.push(Tip {
                street: self.streets.streets.len() - 1,
                heading: tip.heading + side * FRAC_PI_2 + skew,
                left,
            });
        }
    }

    fn next(&self, tip: &Tip, from: Node) -> Next {
        let street = &self.streets.streets[tip.street];
        let half_width = street.half_width();
        let others = || {
            let nodes = self.streets.nodes.iter().enumerate();
            nodes.filter(|(number, _)| !street.nodes.contains(number))
        };

        let ahead = direction(tip.heading);
        let joined = others()
            .filter(|(_, node)| {
                let way = node.place - from.place;
                let distance = way.length();
                distance < JOIN && way.dot(ahead) > 0.85 * distance
            })
            .min_by(|(_, a), (_, b)| {
                let distance = |node: &Node| node.place.distance_squared(from.place);
                distance(a).total_cmp(&distance(b))
            });
        if let Some((number, node)) = joined {
            let halfway = from.place.midpoint(node.place);
            return match self.is_free(halfway, half_width) {
                true => Next::Into(number),
                false => Next::End,
            };
        }

        // Side streets branch off exactly where they should.
        let step = if tip.left < STEP + SHORTEST {
            tip.left
        } else {
            STEP
        };
        let height = self.site.height(from.place);
        let wish = 0.3 * self.pattern.bends * self.wind.at(from.place * 0.3);
        let ways = TURNS.into_iter().filter_map(|turn| {
            let heading = tip.heading + turn + wish;
            let way = direction(heading);
            let place = from.place + step * way;
            let is_beside_another = others().any(|(_, node)| {
                let offset = node.place - place;
                let distance = offset.length();
                distance < APART
                    && offset.perp_dot(way).abs() > 0.7 * distance
                    && direction(node.heading).dot(way).abs() > 0.75
            });
            if is_beside_another || !self.is_free(place, half_width) {
                return None;
            }
            let rise = (self.site.height(place) - height).abs() / step;
            let narrow = (1.2 - self.site.clearance(place)).max(0.0);
            Some((turn.abs() + 2.0 * rise + 0.6 * narrow, place, heading))
        });
        match ways.min_by(|(a, ..), (b, ..)| a.total_cmp(b)) {
            Some((_, place, heading)) => Next::On(place, heading),
            None => Next::End,
        }
    }

    fn is_free(&self, place: Vec2, half_width: f32) -> bool {
        self.site.clearance(place) >= half_width + MARGIN
            && self
                .closed
                .iter()
                .all(|quad| quad.distance(place) >= half_width)
    }
}
