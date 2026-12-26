//! Works out where the streets and buildings of a city are. Nothing in here draws anything:
//! `cities.rs` does that.
//!
//! A city has a single plan, from the first house on. It is a list of lots along the streets, in
//! the order in which they are built on. How many people live there only decides how far down
//! the list the city has got, and what the lots further up have become since. So a city of a
//! certain size always looks the same, and when it grows, everything stays where it is.

use std::f32::consts::{FRAC_PI_2, PI};

use bevy::prelude::*;

use crate::{
    city_site::{Quad, Site, direction, heading_of},
    city_streets::{MAIN, Pattern, Street, Streets, grow},
    grid::smooth_step,
    map::WorldMap,
    noise::Rng,
};

/// How wide a lot is along its street, and how deep. Three townhouses fill it from one side to
/// the other, and there is also enough room for a large house or two cottages.
pub const LOT: Vec2 = Vec2::new(1.35, 0.95);

/// How wide those are that fill the gaps. There is only room for two townhouses or a cottage.
const NARROW: f32 = 0.9;

/// The space between a street and the lots next to it, in map pixels.
pub const SIDEWALK: f32 = 0.05;

/// How far lots stay away from what can't be built on.
const MARGIN: f32 = 0.3;

/// The share of the land in its region that a city can take, and how much of that there has to be
/// for each lot, together with the streets. That leaves room for everything else.
const SHARE: f32 = 0.4;
const LAND_PER_LOT: f32 = 2.1;

/// No city has more lots than this, however large its region is.
const MOST_LOTS: f32 = 130.0;

/// The square in the middle, and the churchyard next to it.
const SQUARE: Vec2 = Vec2::new(2.1, 1.7);
const CHURCHYARD: Vec2 = Vec2::new(1.5, 2.4);

// How large a city is when it gets something, in lots. The cathedral replaces the first church.
const CHURCH: f32 = 7.0;
const MARKET_HALL: f32 = 17.0;
const TOWN_HALL: f32 = 23.0;
const CATHEDRAL: f32 = 46.0;

/// How many lots there are before one that gets another church.
const PARISHES: [f32; 3] = [27.0, 55.0, 90.0];

/// What stands in a city.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Cottage,
    Townhouse,
    /// A large house in the middle of a big city.
    Block,
    Church,
    MarketHall,
    TownHall,
    Cathedral,
}

impl Kind {
    pub const ALL: [Self; 7] = [
        Self::Cottage,
        Self::Townhouse,
        Self::Block,
        Self::Church,
        Self::MarketHall,
        Self::TownHall,
        Self::Cathedral,
    ];

    /// How wide and how deep these buildings are at most, in map pixels.
    pub const fn size(self) -> Vec2 {
        match self {
            Self::Cottage => Vec2::new(0.6, 0.5),
            Self::Townhouse => Vec2::new(0.45, 0.6),
            Self::Block => Vec2::new(1.1, 0.9),
            Self::Church => Vec2::new(0.7, 1.3),
            Self::MarketHall => Vec2::new(1.0, 0.7),
            Self::TownHall => Vec2::new(1.2, 0.85),
            Self::Cathedral => Vec2::new(1.3, 2.2),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Building {
    pub kind: Kind,
    /// The middle of the ground that it stands on, as a map position.
    pub place: Vec2,
    /// Where its front faces, as an angle clockwise from north.
    pub heading: f32,
    /// A random number, for everything about it that can vary.
    pub whim: u32,
}

/// What the ground between the buildings is like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Yard {
    pub ground: Quad,
    /// From a garden at 0 to bare earth at 0.5 and cobblestones at 1.
    pub paving: f32,
}

/// A part of a street that is straight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    pub from: Vec2,
    pub to: Vec2,
    pub half_width: f32,
    /// As for a `Yard`.
    pub paving: f32,
}

/// A place on a street where a road from outside of the city can end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    pub place: Vec2,
    /// How far it is from the middle along the streets, in map pixels.
    pub way: f32,
    /// The direction that leads out of the city.
    pub out: Option<Vec2>,
}

/// A place for houses. What it says about when something happens is how large the city is then, in
/// lots of the usual width.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lot {
    ground: Quad,
    /// The places on the street that it is next to.
    nodes: [usize; 2],
    /// When it is built on. It is as many lots down the list.
    from: f32,
    /// When there is a church instead of houses, if there ever is.
    church_from: f32,
    /// When the cottages make way for townhouses, and those for a large house.
    rows_from: f32,
    block_from: f32,
    whim: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CityPlan {
    /// A number that is different for other plans.
    pub layout: u64,
    square: Quad,
    /// Only if there is enough room.
    churchyard: Option<Quad>,
    /// Whether the square is large enough for a market hall.
    has_market: bool,
    /// The place for the town hall.
    town_hall: Option<Quad>,
    streets: Streets,
    /// How large the city is when a street gets to a place, for each place on the streets.
    reached: Vec<f32>,
    /// In the order in which they are built on.
    lots: Vec<Lot>,
}

/// How large a city is, in lots of the usual width. When there is no more room, the houses get
/// larger instead.
fn size_of(population: u32) -> f32 {
    4.0 * (population as f32 / 100.0).powf(0.425)
}

impl CityPlan {
    /// The plan for a city that should be at some place on the map. The seed makes it look
    /// different from others there. There is no plan if there is no room for a city.
    pub fn new(map: &WorldMap, place: Vec2, seed: u32) -> Option<Self> {
        let site = Site::around(map, place)?;
        let middle = site.middle_near(place)?;
        let [x, y] = place.to_array().map(|it| u64::from(it.to_bits()));
        let layout = x << 32 ^ y ^ u64::from(seed).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let random = Rng::new(layout);
        let pattern = Pattern::choose(&site, middle, &mut random.fork(0));

        // Where there is little room, there is only a small square, or not much of one.
        let share = ((site.clearance(middle) - 0.5) / 1.4).clamp(0.3, 1.0);
        let square = Quad {
            middle,
            heading: pattern.arms[0] + FRAC_PI_2,
            size: SQUARE * share,
        };
        let churchyard = churchyard(&site, &square, &pattern);
        let closed: Vec<Quad> = churchyard.into_iter().chain([square]).collect();
        let streets = grow(&site, &square, &closed, &pattern, &mut random.fork(1));

        let mut found = Found {
            site: &site,
            closed: &closed,
            streets: &streets,
            lots: Vec::new(),
        };
        found.around_square(&square);
        let at_square: Vec<Quad> = found.lots.iter().map(|lot| lot.ground).collect();
        // First rows of houses along the main streets and next to them, and then what fits in.
        let mut order: Vec<&Street> = streets.streets.iter().collect();
        order.sort_by(|a, b| {
            let rank = |street: &Street| match street.level {
                0 => 0,
                level if level % 2 == 0 => 1,
                _ => 2,
            };
            let start = |street: &Street| streets.nodes[street.nodes[0]].way;
            rank(a).cmp(&rank(b)).then(start(a).total_cmp(&start(b)))
        });
        for width in [LOT.x, NARROW] {
            for street in &order {
                found.along(street, width, &pattern);
            }
        }

        // Next to the market, and across from the church if possible.
        let has_market = share == 1.0;
        let across = churchyard.map_or(middle, |yard| 2.0 * middle - yard.middle);
        let from_there = |lot: &Quad| lot.middle.distance_squared(across);
        let town_hall = at_square
            .into_iter()
            .filter(|_| has_market)
            .min_by(|a, b| from_there(a).total_cmp(&from_there(b)));

        let room = (SHARE * site.area() as f32 / LAND_PER_LOT).min(MOST_LOTS);
        let needs_church = churchyard.is_none();
        let lots = in_order(
            found.lots,
            room,
            needs_church,
            town_hall,
            &mut random.fork(2),
        );
        (!lots.is_empty()).then(|| Self {
            layout,
            square,
            churchyard,
            has_market,
            town_hall,
            reached: reached(&streets, &lots),
            streets,
            lots,
        })
    }

    /// The middle of the city, as a map position.
    pub fn middle(&self) -> Vec2 {
        self.square.middle
    }

    /// The lots that are built on.
    fn used(&self, size: f32) -> impl Iterator<Item = &Lot> {
        self.lots.iter().take_while(move |lot| lot.from < size)
    }

    /// All buildings of the city.
    pub fn buildings(&self, population: u32) -> Vec<Building> {
        let size = size_of(population);
        let mut buildings = Vec::new();
        if self.has_market && size >= MARKET_HALL {
            buildings.push(Building {
                kind: Kind::MarketHall,
                place: self.square.middle,
                heading: self.square.heading,
                whim: 0,
            });
        }
        if let Some(yard) = self.churchyard
            && size >= CHURCH
        {
            let kind = match size >= CATHEDRAL {
                true => Kind::Cathedral,
                false => Kind::Church,
            };
            buildings.push(at_front(&yard, kind, 0.0, 0.05, 0));
        }
        for lot in self.used(size) {
            if size >= lot.church_from {
                // Along the street, because it is too long for the lot.
                buildings.push(Building {
                    kind: Kind::Church,
                    place: lot.ground.middle,
                    heading: lot.ground.heading + FRAC_PI_2,
                    whim: lot.whim,
                });
            } else if self.town_hall == Some(lot.ground) && size >= TOWN_HALL {
                buildings.push(at_front(&lot.ground, Kind::TownHall, 0.0, 0.0, lot.whim));
            } else {
                lot.add_houses(size, &mut buildings);
            }
        }
        buildings
    }

    /// The ground between the buildings.
    pub fn yards(&self, population: u32) -> Vec<Yard> {
        let size = size_of(population);
        let churchyard = self.churchyard.filter(|_| size >= CHURCH);
        let mut yards: Vec<Yard> = churchyard
            .into_iter()
            .map(|ground| Yard {
                ground,
                paving: 0.75 * smooth_step(0.6 * CATHEDRAL, CATHEDRAL, size),
            })
            .collect();
        yards.extend(self.used(size).map(|lot| Yard {
            ground: lot.ground,
            paving: if size >= lot.block_from.min(lot.church_from) {
                0.9
            } else if size >= lot.rows_from {
                0.5
            } else {
                0.0
            },
        }));
        yards.push(Yard {
            ground: self.square,
            paving: 0.5 + 0.5 * smooth_step(0.6 * MARKET_HALL, MARKET_HALL, size),
        });
        yards
    }

    /// How far a place is from the ground and the streets of a city of this size, in map pixels. On
    /// them, that is 0 or below.
    pub fn distance(&self, place: Vec2, population: u32) -> f32 {
        let yards = self.yards(population).into_iter();
        let yards = yards.map(|yard| yard.ground.distance(place));
        let streets = self.stretches(population).into_iter();
        let streets = streets.map(
            |Stretch {
                 from,
                 to,
                 half_width,
                 ..
             }| {
                let share = (place - from).dot(to - from) / from.distance_squared(to).max(1e-6);
                place.distance(from.lerp(to, share.clamp(0.0, 1.0))) - half_width
            },
        );
        yards.chain(streets).fold(f32::INFINITY, f32::min)
    }

    /// The ground that belongs to the city, or will when it has grown as much as it can.
    pub fn ground(&self) -> impl Iterator<Item = Quad> {
        let lots = self.lots.iter().map(|lot| lot.ground);
        lots.chain(self.churchyard).chain([self.square])
    }

    /// The places on all streets that there will be when it has grown as much as it can.
    pub fn stops(&self) -> impl Iterator<Item = Stop> {
        let nodes = &self.streets.nodes;
        let built = nodes.iter().zip(&self.reached);
        let built = built.filter(|(_, reached)| reached.is_finite());
        built.map(|(node, _)| Stop {
            place: node.place,
            way: node.way,
            out: node
                .before
                .and_then(|before| (node.place - nodes[before].place).try_normalize()),
        })
    }

    /// The way from a place on one of the streets to where there is a street already. The city
    /// will build one along it when it grows. There is no way if the place isn't on a street.
    pub fn way_in(&self, place: Vec2, population: u32) -> Option<Vec<Vec2>> {
        let size = size_of(population);
        let nodes = &self.streets.nodes;
        let first = nodes.iter().position(|node| node.place == place)?;
        let mut way = vec![place];
        let mut last = first;
        while self.reached[last] >= size
            && let Some(before) = nodes[last].before
        {
            last = before;
            way.push(nodes[last].place);
        }
        Some(way)
    }

    /// The streets as far as they are needed, the main ones last.
    pub fn stretches(&self, population: u32) -> Vec<Stretch> {
        let size = size_of(population);
        let mut stretches = Vec::new();
        for is_main in [false, true] {
            for street in self
                .streets
                .streets
                .iter()
                .filter(|it| it.is_main() == is_main)
            {
                stretches.extend(street.nodes.windows(2).filter_map(|ends| {
                    let from = self.reached[ends[0]].max(self.reached[ends[1]]);
                    let [start, end] = [0, 1].map(|end| self.streets.nodes[ends[end]].place);
                    (from < size).then(|| Stretch {
                        from: start,
                        to: end,
                        half_width: street.half_width(),
                        paving: 0.5 + 0.5 * smooth_step(12.0 + 1.4 * from, 20.0 + 1.6 * from, size),
                    })
                }));
            }
        }
        stretches
    }
}

impl Lot {
    fn add_houses(&self, size: f32, buildings: &mut Vec<Building>) {
        let random = Rng::new(self.whim.into());
        if size >= self.block_from {
            buildings.push(at_front(&self.ground, Kind::Block, 0.0, 0.0, self.whim));
        } else if size >= self.rows_from {
            let mut random = random.fork(1);
            // Now and then, there is a way into the yards between them.
            let gap = random.index(12);
            let width = Kind::Townhouse.size().x;
            let count = (self.ground.size.x / width).round() as usize;
            for number in (0..count).filter(|number| *number != gap) {
                let aside = (number as f32 - (count - 1) as f32 / 2.0) * width;
                let whim = random.seed();
                buildings.push(at_front(&self.ground, Kind::Townhouse, aside, 0.0, whim));
            }
        } else {
            let mut random = random.fork(2);
            let is_wide = self.ground.size.x > NARROW;
            let is_pair = is_wide && random.chance(0.7);
            for side in [-1.0, 1.0].into_iter().take(if is_pair { 2 } else { 1 }) {
                let aside = match is_pair {
                    true => side * random.range(0.32, 0.36),
                    false if is_wide => random.range(-0.3, 0.3),
                    false => random.range(-0.1, 0.1),
                };
                let back = random.range(0.02, 0.2);
                let whim = random.seed();
                let mut cottage = at_front(&self.ground, Kind::Cottage, aside, back, whim);
                cottage.heading += random.range(-0.07, 0.07);
                buildings.push(cottage);
            }
        }
    }
}

/// A building at the front of a piece of ground, `aside` from its middle and `back` from its edge.
fn at_front(ground: &Quad, kind: Kind, aside: f32, back: f32, whim: u32) -> Building {
    let front = (ground.size.y - kind.size().y) / 2.0 - back;
    Building {
        kind,
        place: ground.at(Vec2::new(aside, front)),
        heading: ground.heading,
        whim,
    }
}

/// Finds a place for the church on one side of the square, or at a corner next to a main street.
fn churchyard(site: &Site, square: &Quad, pattern: &Pattern) -> Option<Quad> {
    const NEAR_STREET: f32 = MAIN + SIDEWALK;
    let corner = CHURCHYARD.x / 2.0 + NEAR_STREET;
    let sides = (0..4).flat_map(|number| [0.0, corner, -corner].map(|aside| (number, aside)));
    let yards = sides.filter_map(|(number, aside)| {
        let heading = square.heading + number as f32 * FRAC_PI_2;
        let out = direction(heading);
        let depth = if number % 2 == 0 {
            square.size.y
        } else {
            square.size.x
        };
        let yard = Quad {
            middle: square.middle + (depth + CHURCHYARD.y) / 2.0 * out + aside * out.perp(),
            // The church faces the square.
            heading: heading + PI,
            size: CHURCHYARD,
        };
        let on_streets = pattern.arms.iter().flat_map(|arm| {
            let ahead = direction(*arm);
            (0..20).map(move |step| square.middle + 0.25 * step as f32 * ahead)
        });
        let nearest = on_streets
            .map(|place| yard.distance(place))
            .fold(f32::INFINITY, f32::min);
        // The middle of a side is the best place.
        let worth = nearest.min(0.8) - aside.abs();
        (nearest > NEAR_STREET - 0.01 && fits(site, &yard)).then_some((worth, yard))
    });
    let best = yards.max_by(|(a, _), (b, _)| a.total_cmp(b));
    best.map(|(_, yard)| yard)
}

/// Whether all of a piece of ground can be built on.
fn fits(site: &Site, ground: &Quad) -> bool {
    let corners = ground.corners();
    let sides = (0..4).map(|number| corners[number].midpoint(corners[(number + 1) % 4]));
    sides
        .chain(corners)
        .chain([ground.middle])
        .all(|place| site.clearance(place) >= MARGIN)
}

/// Ground that could become a lot.
struct Candidate {
    ground: Quad,
    /// The places on the street that it is next to.
    nodes: [usize; 2],
    /// The higher this is, the later it is built on.
    way: f32,
}

/// Collects lots that don't get in the way of each other.
struct Found<'a> {
    site: &'a Site<'a>,
    closed: &'a [Quad],
    streets: &'a Streets,
    lots: Vec<Candidate>,
}

impl Found<'_> {
    fn is_free(&self, lot: &Quad) -> bool {
        // They can touch the edges of a street.
        const TOUCHING: f32 = 0.02;
        fits(self.site, lot)
            && !self.closed.iter().any(|closed| closed.overlaps(lot))
            && !self.lots.iter().any(|other| other.ground.overlaps(lot))
            && self.streets.streets.iter().all(|street| {
                let gap = street.half_width() - TOUCHING;
                street.nodes.windows(2).all(|ends| {
                    let [from, to] = [0, 1].map(|end| self.streets.nodes[ends[end]].place);
                    let reach = (LOT.length() + from.distance(to)) / 2.0 + gap;
                    from.midpoint(to).distance_squared(lot.middle) > reach * reach
                        || (0..=6).all(|step| lot.distance(from.lerp(to, step as f32 / 6.0)) >= gap)
                })
            })
    }

    /// Lots on all four sides of the square, as far as there is nothing else.
    fn around_square(&mut self, square: &Quad) {
        for number in 0..4 {
            let heading = square.heading + number as f32 * FRAC_PI_2;
            let (length, depth) = match number % 2 {
                0 => (square.size.x, square.size.y),
                _ => (square.size.y, square.size.x),
            };
            let out = direction(heading);
            let along = Vec2::new(out.y, -out.x);
            let row = square.middle + ((depth + LOT.y) / 2.0 + SIDEWALK) * out;
            // From the middle to both ends.
            for step in [0.0, 0.25, -0.25, 0.5, -0.5, 0.75, -0.75, 1.0, -1.0] {
                let aside = step * (length / 2.0 + LOT.x / 4.0);
                let ground = Quad {
                    middle: row + aside * along,
                    heading: heading + PI,
                    size: LOT,
                };
                if self.is_free(&ground) {
                    self.lots.push(Candidate {
                        ground,
                        nodes: [0, 0],
                        way: 1.0 + aside.abs(),
                    });
                }
            }
        }
    }

    /// Lots of a certain width on both sides of a street.
    fn along(&mut self, street: &Street, width: f32, pattern: &Pattern) {
        const SEARCH: f32 = 0.15;
        let places: Vec<Vec2> = street
            .nodes
            .iter()
            .map(|node| self.streets.nodes[*node].place)
            .collect();
        let mut ways = vec![0.0];
        for ends in places.windows(2) {
            ways.push(ways[ways.len() - 1] + ends[0].distance(ends[1]));
        }
        let length = ways[ways.len() - 1];
        // The place that is some way along the street, and the next one of its nodes.
        let at = |way: f32| {
            let next = ways
                .iter()
                .position(|it| *it >= way)
                .unwrap_or(ways.len() - 1)
                .max(1);
            let share = (way - ways[next - 1]) / (ways[next] - ways[next - 1]);
            (places[next - 1].lerp(places[next], share), next)
        };
        for side in [-1.0, 1.0] {
            let mut way = 0.0;
            while way + width <= length + 0.3 {
                let middle = way + width / 2.0;
                let ends = [middle - width / 3.0, middle + width / 3.0]
                    .map(|way| at(way.clamp(0.0, length)).0);
                let ahead = (ends[1] - ends[0]).normalize_or(Vec2::X);
                let out = side * ahead.perp();
                let (place, next) = at(middle);
                let ground = Quad {
                    middle: place + (street.half_width() + SIDEWALK + LOT.y / 2.0) * out,
                    heading: heading_of(-out),
                    size: Vec2::new(width, LOT.y),
                };
                if self.is_free(&ground) {
                    let last = at((way + width).min(length)).1.max(next);
                    let pull = if street.is_main() { pattern.pull } else { 1.0 };
                    let from_middle = self.streets.nodes[street.nodes[next]].way;
                    self.lots.push(Candidate {
                        ground,
                        nodes: [street.nodes[last - 1], street.nodes[last]],
                        way: 1.0 + pull * from_middle,
                    });
                    way += width;
                } else {
                    way += SEARCH;
                }
            }
        }
    }
}

/// Sorts lots by when they are built on, up to as many as there is room for. If there is no
/// churchyard, the first church stands on one of them, but not on the one for the town hall.
fn in_order(
    mut found: Vec<Candidate>,
    room: f32,
    needs_church: bool,
    town_hall: Option<Quad>,
    random: &mut Rng,
) -> Vec<Lot> {
    for lot in &mut found {
        lot.way *= random.range(0.85, 1.15);
    }
    found.sort_by(|a, b| a.way.total_cmp(&b.way));
    // After how many lots there is one for a church, and when that gets built.
    let mut churches = PARISHES.map(|after| (after, after + 3.0)).to_vec();
    if needs_church {
        churches.insert(0, (3.0, CHURCH));
    }
    let mut churches = churches.into_iter().peekable();
    let mut lots = Vec::new();
    let mut from = 0.0;
    for Candidate { ground, nodes, .. } in found {
        let share = ground.size.x / LOT.x;
        // Even on the smallest island, there is room for a house.
        if from + share > room.max(1.0) {
            break;
        }
        let is_wide = share == 1.0;
        let is_taken = town_hall == Some(ground);
        let church = churches.next_if(|(after, _)| is_wide && !is_taken && from >= *after);
        let rows_from = 7.0 + 1.7 * from * random.range(0.75, 1.25);
        let block_from = 20.0 + 3.0 * from * random.range(0.75, 1.25);
        lots.push(Lot {
            ground,
            nodes,
            from,
            church_from: church.map_or(f32::INFINITY, |(_, church_from)| church_from),
            rows_from,
            block_from: if is_wide { block_from } else { f32::INFINITY },
            whim: random.seed(),
        });
        from += share;
    }
    lots
}

/// How large the city is when a street gets to a place, for all places. That is when there is the
/// first lot that one can only get to that way.
fn reached(streets: &Streets, lots: &[Lot]) -> Vec<f32> {
    let mut reached = vec![f32::INFINITY; streets.nodes.len()];
    for (lot, node) in lots
        .iter()
        .flat_map(|lot| lot.nodes.map(|node| (lot, node)))
    {
        let mut next = Some(node);
        while let Some(node) = next.filter(|node| reached[*node].is_infinite()) {
            reached[node] = lot.from;
            next = streets.nodes[node].before;
        }
    }
    reached
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{
        map::{Amount, Deposit, Landform, Mineral, Relief, SHORE},
        region::{RegionId, RegionKind, RegionMap},
        sight::height_at,
    };

    const SIZE: u32 = 120;

    /// Land with some of everything that can be in the way: regions of different sizes, the sea
    /// in the north, a river, hills in the south, mountains and deposits.
    fn map() -> WorldMap {
        let mut map = WorldMap::new(SIZE, SIZE);
        let pixels = (SIZE * SIZE) as usize;
        let place = |index: usize| UVec2::new(index as u32 % SIZE, index as u32 / SIZE).as_vec2();
        let mut relief = Relief::flat(pixels);
        for index in 0..pixels {
            let Vec2 { x, y } = place(index);
            let hills = (y - 60.0).clamp(0.0, 20.0) / 20.0 * ((0.25 * x).sin() + 1.2);
            relief.elevations[index] = 20 + (150.0 * hills) as i16;
            let from_river = (x - 45.0 - 4.0 * (0.15 * y).sin()).abs();
            relief.fresh[index] = (128.0 + 16.0 * (1.2 - from_river)).clamp(0.0, 255.0) as u8;
            if x > 105.0 {
                relief.landforms[index] = Landform::Mountains;
            }
        }
        map.set_land(
            (0..pixels).map(|index| place(index).y > 8.0).collect(),
            relief,
        );
        map.set_deposits(vec![Deposit {
            mineral: Mineral::Stone,
            amount: Amount::Medium,
            x: 80,
            y: 40,
        }]);
        let regions = (0..pixels).map(|index| {
            let Vec2 { x, y } = place(index);
            let kind = match y > 8.0 {
                true => RegionKind::Land,
                false => RegionKind::ShallowWater,
            };
            // The ones in the west are smaller.
            let column = [0.0, 12.0, 26.0, 60.0]
                .iter()
                .filter(|start| x >= **start)
                .count();
            RegionId::new(kind, 10 * column + (y / 40.0) as usize)
        });
        map.set_regions(Arc::new(RegionMap::new(regions.collect())));
        map
    }

    /// Cities in all regions of the map, and one with another seed.
    fn plans(map: &WorldMap) -> Vec<CityPlan> {
        let mut plans = Vec::new();
        for (x, seed) in [(6.0, 0), (19.0, 0), (36.0, 0), (75.0, 0), (75.0, 1)] {
            for y in [25.0, 60.0, 100.0] {
                plans.extend(CityPlan::new(map, Vec2::new(x, y), seed));
            }
        }
        plans
    }

    const POPULATIONS: [u32; 8] = [100, 300, 1000, 4000, 10_000, 30_000, 100_000, 1_000_000];

    #[test]
    fn the_same_city_always_looks_the_same() {
        let (map, place) = (map(), Vec2::new(75.0, 60.0));
        let plan = CityPlan::new(&map, place, 7).unwrap();
        assert_eq!(CityPlan::new(&map, place, 7), Some(plan.clone()));
        assert_eq!(plan.buildings(5000), plan.buildings(5000));
        assert_ne!(CityPlan::new(&map, place, 8), Some(plan.clone()));
        let next = CityPlan::new(&map, place + 1.0, 7);
        assert_ne!(next, Some(plan));
    }

    #[test]
    fn growing_never_moves_anything() {
        let map = map();
        for plan in plans(&map) {
            for sizes in POPULATIONS.windows(2) {
                let [before, after] = [0, 1].map(|number| plan.yards(sizes[number]));
                let grounds: Vec<Quad> = after.iter().map(|yard| yard.ground).collect();
                assert!(before.iter().all(|yard| grounds.contains(&yard.ground)));
                let ways = |population| -> Vec<_> {
                    let stretches = plan.stretches(population).into_iter();
                    stretches.map(|it| (it.from, it.to)).collect()
                };
                let [before, after] = [0, 1].map(|number| ways(sizes[number]));
                assert!(before.iter().all(|way| after.contains(way)));

                // A house that is still of the same kind hasn't changed at all.
                let [before, after] = [0, 1].map(|number| plan.buildings(sizes[number]));
                for house in &before {
                    let same = after
                        .iter()
                        .find(|it| it.place == house.place && it.kind == house.kind);
                    assert!(same.is_none_or(|it| it == house));
                }
            }
        }
    }

    #[test]
    fn more_people_need_more_room() {
        let map = map();
        for plan in plans(&map) {
            let space = |population| -> f32 {
                let buildings = plan.buildings(population).into_iter();
                // Those with more floors count more.
                buildings
                    .map(|it| {
                        let floors = match it.kind {
                            Kind::Cottage => 1.0,
                            Kind::Townhouse => 2.0,
                            _ => 4.0,
                        };
                        floors * it.kind.size().element_product()
                    })
                    .sum()
            };
            let spaces = POPULATIONS.map(space);
            assert!(spaces[0] > 0.0);
            assert!(spaces.is_sorted(), "{spaces:?}");
        }
    }

    #[test]
    fn there_is_a_way_in_from_every_street() {
        let map = map();
        let plan = CityPlan::new(&map, Vec2::new(25.0, 60.0), 0).unwrap();
        let (small, large) = (300, 100_000);
        let is_on_street = |place: Vec2, population| {
            let mut stretches = plan.stretches(population).into_iter();
            stretches.any(|it| it.from == place || it.to == place)
        };
        let mut longest = 0;
        for Stop { place, .. } in plan.stops() {
            let way = plan.way_in(place, small).unwrap();
            assert_eq!(way[0], place);
            longest = longest.max(way.len());
            let end = way[way.len() - 1];
            assert!(is_on_street(end, small) || end == plan.middle());
            let is_step = |ends: &[Vec2]| ends[0].distance(ends[1]) < 1.5;
            assert!(way.windows(2).all(is_step));
            // A large city already has a street there.
            assert_eq!(plan.way_in(place, large).unwrap(), [place]);
        }
        assert!(longest > 5);
        assert_eq!(plan.way_in(Vec2::new(1.0, 1.0), small), None);
    }

    #[test]
    fn a_large_city_has_everything() {
        let mut map = WorldMap::new(SIZE, SIZE);
        let pixels = (SIZE * SIZE) as usize;
        map.set_land(vec![true; pixels], Relief::flat(pixels));
        for seed in 0..40 {
            let plan = CityPlan::new(&map, Vec2::splat(60.0), seed).unwrap();
            let count = |kind, population| {
                let buildings = plan.buildings(population).into_iter();
                buildings.filter(|it| it.kind == kind).count()
            };
            assert!((4..=9).contains(&plan.buildings(100).len()));
            assert_eq!(count(Kind::Church, 100), 0);
            assert_eq!(count(Kind::Church, 1000), 1);
            assert_eq!(count(Kind::MarketHall, 10_000), 1);
            assert_eq!(count(Kind::TownHall, 10_000), 1);
            assert_eq!(count(Kind::Cathedral, 10_000), 0);
            assert_eq!(count(Kind::Cathedral, 50_000), 1);
            assert!(count(Kind::Block, 50_000) > count(Kind::Block, 10_000));
        }
    }

    #[test]
    fn stays_where_it_can_build() {
        let map = map();
        for plan in plans(&map) {
            let index_of = |place: Vec2| {
                let pixel = place.floor().as_uvec2();
                map.index(pixel.x, pixel.y)
            };
            let region = map.region_at(index_of(plan.middle()));
            let has_space = |place: Vec2| {
                let index = index_of(place);
                let deposit = Vec2::new(80.5, 40.5).distance(place);
                map.region_at(index) == region
                    && map.is_land(index)
                    && map.fresh_at(index) < SHORE
                    && map.landform(index) != Landform::Mountains
                    && deposit > Amount::Medium.reach() - 0.7
            };
            for yard in plan.yards(1_000_000) {
                assert!(yard.ground.corners().into_iter().all(has_space), "{yard:?}");
            }
            for street in plan.stretches(1_000_000) {
                assert!([street.from, street.to].into_iter().all(has_space));
                let rise = height_at(&map, street.from) - height_at(&map, street.to);
                assert!(rise.abs() < 0.6 * street.from.distance(street.to) + 0.05);
            }
        }
    }

    #[test]
    fn nothing_is_in_the_way_of_anything_else() {
        let map = map();
        for plan in plans(&map) {
            for population in [1000, 30_000, 1_000_000] {
                let yards = plan.yards(population);
                for (number, yard) in yards.iter().enumerate() {
                    let others = &yards[number + 1..];
                    assert!(
                        !others
                            .iter()
                            .any(|other| other.ground.overlaps(&yard.ground))
                    );
                }
                let square = plan.middle();
                for street in plan.stretches(population) {
                    let middle = street.from.midpoint(street.to);
                    let distances = yards
                        .iter()
                        .map(|yard| (yard, yard.ground.distance(middle)));
                    for (yard, distance) in distances {
                        // Only the main streets begin in the square.
                        let is_square = yard.ground.middle == square;
                        assert!(
                            is_square || distance > street.half_width - 0.05,
                            "{distance}"
                        );
                    }
                }
                // Buildings stay on their lots, apart from the churches along a street.
                for building in plan.buildings(population) {
                    let on = |yard: &&Yard| yard.ground.distance(building.place) < 0.0;
                    assert_eq!(yards.iter().filter(on).count(), 1, "{building:?}");
                }
            }
        }
    }

    #[test]
    fn small_regions_get_dense_instead_of_wide() {
        let map = map();
        let [small, large] =
            [6.0, 75.0].map(|x| CityPlan::new(&map, Vec2::new(x, 60.0), 0).unwrap());
        let lots = [&small, &large].map(|plan| plan.lots.len());
        assert!(lots[0] < lots[1], "{lots:?}");
        let is_large = |it: &Building| it.kind == Kind::Block;
        let share = |plan: &CityPlan| {
            let buildings = plan.buildings(30_000);
            buildings.iter().filter(|it| is_large(it)).count() as f32 / buildings.len() as f32
        };
        assert!(share(&small) > share(&large));
        // Most of the region is still free.
        let taken: f32 = small
            .lots
            .iter()
            .map(|lot| lot.ground.size.element_product())
            .sum();
        assert!(taken < SHARE * 12.0 * 40.0);
    }

    #[test]
    fn there_are_places_without_any_room() {
        let map = map();
        let is_possible = |x, y| CityPlan::new(&map, Vec2::new(x, y), 0).is_some();
        // In the sea, in the mountains, and outside of the map.
        assert!(!is_possible(75.0, 3.0));
        assert!(!is_possible(116.0, 60.0));
        assert!(!is_possible(75.0, -4.0));
        assert!(!is_possible(121.0, 60.0));
        assert!(is_possible(75.0, 12.0));
    }

    #[test]
    fn works_without_regions() {
        let mut map = map();
        map.set_regions(Arc::default());
        let plan = CityPlan::new(&map, Vec2::new(75.0, 60.0), 0).unwrap();
        assert!(plan.lots.len() > 60);
    }
}
