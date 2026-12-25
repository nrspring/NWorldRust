//! Divides a map into regions.
//!
//! Every region is one connected piece of a single kind of ground: land, mountains, shallow water
//! or deep water. They grow from seeds that are scattered all over the map, each until it meets
//! the others. Some seeds grow faster, so regions have different sizes, and some places take
//! longer to cross than others, so borders wander. Rivers take especially long, which is why
//! many borders run along them.
//!
//! What happens by chance is always the same in the same place. So when the user paints
//! something, the regions further away stay as they are.

use std::{collections::BTreeMap, num::NonZeroU16};

use bevy::math::{IVec2, UVec2, Vec2};
use serde::{Deserialize, Serialize};

use crate::{
    grid::{Grid, pixel_size},
    landscape::Progress,
    noise::{Noise, Rng},
};

/// Everything that decides how a map is divided. Unless noted, a setting runs from 0 to 1.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RegionSettings {
    /// The same seed and settings always lead to the same regions on the same map.
    pub seed: u32,
    /// How wide regions are on average, as a share of the side of a square map with the same
    /// area. There is one for land, one for mountains, and one for water.
    pub land: f32,
    pub mountains: f32,
    pub water: f32,
    /// How much larger some regions are than others.
    pub variety: f32,
    /// How much their borders wander.
    pub winding: f32,
    /// How much borders keep to rivers and lakes.
    pub along_rivers: f32,
}

impl Default for RegionSettings {
    fn default() -> Self {
        Self {
            seed: 1,
            land: 0.1,
            mountains: 0.12,
            water: 0.16,
            variety: 0.5,
            winding: 0.5,
            along_rivers: 0.5,
        }
    }
}

/// What a region consists of. No region has more than one kind of ground.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RegionKind {
    #[default]
    DeepWater,
    ShallowWater,
    Mountains,
    /// Everything that can be crossed on foot. Lakes and rivers belong to the land around them.
    Land,
}

impl RegionKind {
    pub const ALL: [Self; 4] = [
        Self::DeepWater,
        Self::ShallowWater,
        Self::Mountains,
        Self::Land,
    ];
}

/// Which region a pixel belongs to. The two highest bits are for the kind of the region, and the
/// others for its number. The numbers start at 1, and no two regions on a map have the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RegionId(NonZeroU16);

impl RegionId {
    const NUMBER_BITS: u32 = 14;

    /// How many regions there can be on a map.
    const MOST: usize = (1 << Self::NUMBER_BITS) - 1;

    fn new(kind: RegionKind, number: usize) -> Self {
        assert!((1..=Self::MOST).contains(&number));
        let raw = (kind as u16) << Self::NUMBER_BITS | number as u16;
        Self(NonZeroU16::new(raw).expect("the number isn't 0"))
    }

    /// The region that `raw` stands for, if any does.
    pub fn from_raw(raw: u16) -> Option<Self> {
        let number = usize::from(raw) & Self::MOST;
        (number > 0).then_some(Self(NonZeroU16::new(raw)?))
    }

    pub fn raw(self) -> u16 {
        self.0.get()
    }

    pub fn kind(self) -> RegionKind {
        RegionKind::ALL[usize::from(self.raw() >> Self::NUMBER_BITS)]
    }
}

/// What a pixel means to the regions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Site {
    pub kind: RegionKind,
    /// Whether there is a lake or a river.
    pub is_wet: bool,
}

/// A number that is most likely another one for a map with anything else on it.
pub fn fingerprint(sites: &[Site]) -> u32 {
    let mut hash = 0xCBF2_9CE4_8422_2325_u64;
    for site in sites {
        hash ^= site.kind as u64 | u64::from(site.is_wet) << 2;
        hash = hash.wrapping_mul(0x0100_0000_01B3);
    }
    (hash >> 32 ^ hash) as u32
}

/// Stretches with a smaller area than this don't get a region for themselves, in square units.
/// They become a part of what is around them.
const SPECK: f32 = 60.0;

/// Regions with a smaller share than this of the average area become a part of another one.
const SLIVER: f32 = 0.18;

/// Except if they are at least this long, as a share of the average width. Regions in a narrow
/// strip are as they should be.
const LONG: f32 = 0.5;

/// Up to which distance a seed keeps others away, as a share of the average width.
const REACH: f32 = 0.68;

/// The squares in which there could be a seed are this many times smaller than that distance.
const SQUARES: f32 = 3.0;

/// There is only room for another seed if it gets at least this share of what is around it for
/// itself.
const ROOM: f32 = 0.35;

/// By which factor some seeds reach further than usual and grow faster at the highest variety,
/// as a power of 2.
const FASTEST: f32 = 0.8;

/// By which factor places can take longer or shorter to cross if borders wander as much as
/// possible, as a power of 2, and how wide such places are, as a share of the regions.
const WANDERING: f32 = 1.6;
const WANDERING_WIDTH: f32 = 0.28;

/// How long it takes to cross a usual pixel, and how much longer it takes at most if it is wet.
const USUAL_TIME: f32 = 32.0;
const WET_TIME: f32 = 450.0;

/// Finds the regions of a map. Returns nothing if the work is canceled.
pub fn divide(
    settings: &RegionSettings,
    map: UVec2,
    sites: &[Site],
    progress: &Progress,
) -> Option<Vec<RegionId>> {
    let grid = Grid::over(map, 1);
    let mut kinds: Vec<RegionKind> = sites.iter().map(|site| site.kind).collect();
    absorb_specks(&mut kinds, &grid, SPECK / pixel_size(map).powi(2));
    progress.add(0.1);

    let mut scale = 1.0;
    loop {
        let widths = Widths::new(settings, map, scale);
        let seeds = scatter(settings, &grid, &kinds, &widths);
        progress.add(0.15);
        let times = times(settings, &grid, sites, &kinds, &widths);
        progress.add(0.05);
        let owners = grow(&grid, &kinds, &times, &seeds, progress)?;
        drop(times);
        if let Some(regions) = number(&grid, &kinds, &owners, &widths) {
            return Some(regions);
        }
        // There are more than there can be.
        scale *= 1.25;
    }
}

/// How wide regions of each kind are on average, in pixels.
struct Widths([f32; RegionKind::ALL.len()]);

impl Widths {
    fn new(settings: &RegionSettings, map: UVec2, scale: f32) -> Self {
        let side = map.as_vec2().element_product().sqrt();
        Self(RegionKind::ALL.map(|kind| {
            let share = match kind {
                RegionKind::DeepWater | RegionKind::ShallowWater => settings.water,
                RegionKind::Mountains => settings.mountains,
                RegionKind::Land => settings.land,
            };
            (share * side * scale).max(3.0)
        }))
    }

    fn of(&self, kind: RegionKind) -> f32 {
        self.0[kind as usize]
    }
}

/// Connected pieces of a map. They are numbered from 0, in the order in which their first pixels
/// come, row by row.
struct Pieces {
    /// Which piece each pixel belongs to.
    of: Vec<u32>,
    count: usize,
}

impl Pieces {
    /// Finds the pieces in which neighboring pixels have the same key. Pixels that only touch at
    /// a corner aren't neighbors.
    fn new<K: PartialEq>(grid: &Grid, key: impl Fn(usize) -> K) -> Self {
        let width = grid.width;
        let mut of = vec![0; grid.len()];
        // Pieces that turn out to be connected later on. Each has one that isn't above itself.
        let mut parents: Vec<u32> = Vec::new();
        for index in 0..grid.len() {
            let own = key(index);
            let west = !index.is_multiple_of(width) && key(index - 1) == own;
            let north = index >= width && key(index - width) == own;
            of[index] = match (west, north) {
                (false, false) => {
                    parents.push(parents.len() as u32);
                    parents.len() as u32 - 1
                }
                (true, false) => of[index - 1],
                (false, true) => of[index - width],
                (true, true) => join(&mut parents, of[index - 1], of[index - width]),
            };
        }
        let mut numbers: Vec<u32> = Vec::with_capacity(parents.len());
        let mut count = 0;
        for (piece, &parent) in parents.iter().enumerate() {
            if parent as usize == piece {
                numbers.push(count);
                count += 1;
            } else {
                numbers.push(numbers[parent as usize]);
            }
        }
        for piece in &mut of {
            *piece = numbers[*piece as usize];
        }
        Self {
            of,
            count: count as usize,
        }
    }

    fn sizes(&self) -> Vec<u32> {
        let mut sizes = vec![0; self.count];
        for &piece in &self.of {
            sizes[piece as usize] += 1;
        }
        sizes
    }
}

/// Follows a piece to the one that it has become a part of.
fn root(parents: &mut [u32], mut piece: u32) -> u32 {
    while parents[piece as usize] != piece {
        let next = parents[piece as usize];
        parents[piece as usize] = parents[next as usize];
        piece = next;
    }
    piece
}

/// Makes one piece of two, which is the one with the lower number.
fn join(parents: &mut [u32], one: u32, other: u32) -> u32 {
    if one == other {
        return one;
    }
    let (one, other) = (root(parents, one), root(parents, other));
    let (lower, higher) = (one.min(other), one.max(other));
    parents[higher as usize] = lower;
    lower
}

/// Does something with every two pixels that are next to each other.
fn for_each_pair(grid: &Grid, mut work: impl FnMut(usize, usize)) {
    for row in 0..grid.height {
        let start = row * grid.width;
        for index in start..start + grid.width - 1 {
            work(index, index + 1);
        }
    }
    for index in 0..grid.len() - grid.width {
        work(index, index + grid.width);
    }
}

/// Turns stretches that are too small, in pixels, into the kind that most of their neighbors are.
fn absorb_specks(kinds: &mut [RegionKind], grid: &Grid, smallest: f32) {
    // Specks can be next to other specks.
    for _ in 0..3 {
        let stretches = Pieces::new(grid, |index| kinds[index]);
        let is_speck: Vec<bool> = stretches
            .sizes()
            .into_iter()
            .map(|size| (size as f32) < smallest)
            .collect();
        if !is_speck.contains(&true) {
            return;
        }
        let mut around = vec![[0_u32; RegionKind::ALL.len()]; stretches.count];
        for_each_pair(grid, |one, other| {
            if kinds[one] != kinds[other] {
                around[stretches.of[one] as usize][kinds[other] as usize] += 1;
                around[stretches.of[other] as usize][kinds[one] as usize] += 1;
            }
        });
        for (kind, &stretch) in kinds.iter_mut().zip(&stretches.of) {
            let around = around[stretch as usize];
            // A map can be so small that all of it is a speck.
            if is_speck[stretch as usize] && around != [0; RegionKind::ALL.len()] {
                let most = RegionKind::ALL.into_iter();
                *kind = most
                    .max_by_key(|kind| around[*kind as usize])
                    .expect("there are kinds");
            }
        }
    }
}

/// Where a region starts to grow.
struct Seed {
    pixel: usize,
    /// How long it takes to grow, compared to the usual time.
    slowness: f32,
}

/// The squares that a map is divided into for one kind of region. They are a bit wider or
/// higher than a square if that is what it takes to fit in.
struct Squares {
    /// Which one each column and each row of pixels belongs to.
    columns: Vec<u16>,
    rows: Vec<u16>,
    /// The size of a square in pixels.
    size: Vec2,
}

impl Squares {
    fn new(grid: &Grid, side: f32) -> Self {
        let split = |length: usize| {
            let parts = (length as f32 / side).round().clamp(1.0, length as f32);
            let part = |place| (place as f32 * parts / length as f32) as u16;
            (length as f32 / parts, (0..length).map(part).collect())
        };
        let (width, columns) = split(grid.width);
        let (height, rows) = split(grid.height);
        Self {
            columns,
            rows,
            size: Vec2::new(width, height),
        }
    }
}

/// Where a piece of the map is.
#[derive(Clone, Copy, Default)]
struct Extent {
    pixels: u32,
    first: usize,
    /// All of its pixels added up.
    sum: (u64, u64),
}

impl Extent {
    fn of_all(pieces: &Pieces, width: usize) -> Vec<Self> {
        let mut extents = vec![Self::default(); pieces.count];
        for (index, &piece) in pieces.of.iter().enumerate() {
            let extent = &mut extents[piece as usize];
            if extent.pixels == 0 {
                extent.first = index;
            }
            extent.pixels += 1;
            extent.sum.0 += (index % width) as u64;
            extent.sum.1 += (index / width) as u64;
        }
        extents
    }

    fn middle(&self) -> Vec2 {
        let (x, y) = self.sum;
        let average = |sum: u64| (sum as f64 / f64::from(self.pixels)) as f32;
        Vec2::new(average(x), average(y))
    }
}

/// For each piece with a target, its pixel that is nearest to that.
fn nearest_pixels(pieces: &Pieces, width: usize, targets: &[Option<Vec2>]) -> Vec<Option<usize>> {
    let mut nearest = vec![(f32::INFINITY, None); pieces.count];
    for (index, &piece) in pieces.of.iter().enumerate() {
        let Some(target) = targets[piece as usize] else {
            continue;
        };
        let pixel = Vec2::new((index % width) as f32, (index / width) as f32);
        let distance = pixel.distance_squared(target);
        let nearest = &mut nearest[piece as usize];
        if distance < nearest.0 {
            *nearest = (distance, Some(index));
        }
    }
    nearest.into_iter().map(|(_, pixel)| pixel).collect()
}

/// A piece of the ground in a square, where there could be a seed.
struct Spot {
    /// What decides who gets the first seeds.
    rank: f32,
    middle: Vec2,
    /// Where the seed would be.
    target: Vec2,
    /// How much further it reaches than usual, and how much faster it grows.
    speed: f32,
    reach: f32,
}

/// Scatters the seeds, so that every stretch of ground has at least one. Each keeps others away
/// from the ground around it.
fn scatter(
    settings: &RegionSettings,
    grid: &Grid,
    kinds: &[RegionKind],
    widths: &Widths,
) -> Vec<Seed> {
    let reach_of = |kind| REACH * widths.of(kind);
    let squares = RegionKind::ALL.map(|kind| Squares::new(grid, reach_of(kind) / SQUARES));
    let pieces = Pieces::new(grid, |index| {
        let kind = kinds[index];
        let squares = &squares[kind as usize];
        let (x, y) = (index % grid.width, index / grid.width);
        (kind, squares.columns[x], squares.rows[y])
    });
    let mut neighbors: Vec<Vec<u32>> = vec![Vec::new(); pieces.count];
    for_each_pair(grid, |one, other| {
        let (a, b) = (pieces.of[one], pieces.of[other]);
        if a != b && kinds[one] == kinds[other] && neighbors[a as usize].last() != Some(&b) {
            neighbors[a as usize].push(b);
            neighbors[b as usize].push(a);
        }
    });

    let chances = Rng::new(settings.seed.into());
    let extents = Extent::of_all(&pieces, grid.width);
    let spots: Vec<Spot> = extents
        .iter()
        .map(|extent| {
            let kind = kinds[extent.first];
            let size = squares[kind as usize].size;
            let mut rng = chances.fork(extent.first);
            let speed = (rng.range(-1.0, 1.0) * FASTEST * settings.variety).exp2();
            let offset = Vec2::new(rng.range(-0.5, 0.5), rng.range(-0.5, 0.5));
            Spot {
                // Those at the edges of a stretch come last, because they have less around them.
                rank: extent.pixels as f32 / size.element_product() + rng.range(0.0, 0.7),
                middle: extent.middle(),
                target: extent.middle() + offset * size,
                speed,
                reach: reach_of(kind) * speed,
            }
        })
        .collect();
    let mut order: Vec<usize> = (0..spots.len()).collect();
    order.sort_by(|&a, &b| spots[b].rank.total_cmp(&spots[a].rank));

    let mut is_taken = vec![false; spots.len()];
    let mut targets = vec![None; spots.len()];
    let mut around = Vec::new();
    let mut is_around = vec![false; spots.len()];
    for spot in order {
        if is_taken[spot] {
            continue;
        }
        // Finds everything around it. What is on the other side of a bay doesn't belong to that.
        let Spot { middle, reach, .. } = spots[spot];
        around.clear();
        around.push(spot);
        is_around[spot] = true;
        let mut next = 0;
        while let Some(&piece) = around.get(next) {
            next += 1;
            for &neighbor in &neighbors[piece] {
                let neighbor = neighbor as usize;
                let distance = spots[neighbor].middle.distance(middle);
                if !is_around[neighbor] && distance < reach {
                    is_around[neighbor] = true;
                    around.push(neighbor);
                }
            }
        }
        let pixels = |piece: &usize| extents[*piece].pixels as f32;
        let all: f32 = around.iter().map(pixels).sum();
        let free = around.iter().filter(|piece| !is_taken[**piece]);
        if free.map(pixels).sum::<f32>() >= ROOM * all {
            targets[spot] = Some(spots[spot].target);
            for &piece in &around {
                is_taken[piece] = true;
            }
        }
        for &piece in &around {
            is_around[piece] = false;
        }
    }
    let pixels = nearest_pixels(&pieces, grid.width, &targets).into_iter();
    pixels
        .zip(&spots)
        .filter_map(|(pixel, spot)| {
            pixel.map(|pixel| Seed {
                pixel,
                slowness: 1.0 / spot.speed,
            })
        })
        .collect()
}

/// How long it takes to cross each pixel.
fn times(
    settings: &RegionSettings,
    grid: &Grid,
    sites: &[Site],
    kinds: &[RegionKind],
    widths: &Widths,
) -> Vec<u16> {
    let noise = Noise::new(settings.seed);
    // Anything smaller would only make the borders rough.
    let scales = RegionKind::ALL.map(|kind| 1.0 / (WANDERING_WIDTH * widths.of(kind)).max(5.0));
    let strength = WANDERING * settings.winding;
    grid.fill(|index| {
        let pixel = Vec2::new((index % grid.width) as f32, (index / grid.width) as f32);
        let place = pixel * scales[kinds[index] as usize];
        let factor = (strength * noise.layered(place, 3, 0.5)).exp2();
        let wet_time = if sites[index].is_wet {
            WET_TIME * settings.along_rivers
        } else {
            0.0
        };
        ((USUAL_TIME * factor).clamp(4.0, 300.0) + wet_time) as u16
    })
}

/// Lets all seeds grow over the ground of their kind. Returns for each pixel which of them got
/// there first. Returns nothing if the work is canceled.
fn grow(
    grid: &Grid,
    kinds: &[RegionKind],
    times: &[u16],
    seeds: &[Seed],
    progress: &Progress,
) -> Option<Vec<u32>> {
    /// Slownesses are in this many parts of the usual one.
    const PARTS: f32 = 256.0;
    /// How often something happens that also counts for the progress.
    const PER_REPORT: usize = 1 << 18;

    let slownesses: Vec<u32> = seeds
        .iter()
        .map(|seed| (seed.slowness * PARTS) as u32)
        .collect();
    let time_for = |pixel: usize, owner: u32| {
        (u32::from(times[pixel]) * slownesses[owner as usize] / PARTS as u32).max(1)
    };
    // It takes longer to get to the next pixel at a corner.
    let to_corner = |time: u32| time * 181 / 128;

    let slowest = slownesses.iter().max().copied().unwrap_or_default();
    let longest = u32::from(times.iter().max().copied().unwrap_or_default());
    let longest = to_corner(longest * slowest / PARTS as u32) + 1;

    // The pixels that somebody gets to at a certain time. The lists are used again and again, as
    // nobody plans further ahead than there are lists.
    let mut arrivals: Vec<Vec<u32>> = vec![Vec::new(); (longest + 1) as usize];
    let mut earliest = vec![u32::MAX; grid.len()];
    let mut owners = vec![0; grid.len()];
    for (owner, seed) in (0..).zip(seeds) {
        earliest[seed.pixel] = 0;
        owners[seed.pixel] = owner;
        arrivals[0].push(seed.pixel as u32);
    }
    let mut waiting = seeds.len();
    let mut done = 0;
    let mut now = 0;
    let (width, height) = (grid.width, grid.height);
    while waiting > 0 {
        let list = now as usize % arrivals.len();
        let mut arriving = std::mem::take(&mut arrivals[list]);
        waiting -= arriving.len();
        for pixel in arriving.drain(..) {
            let pixel = pixel as usize;
            // Somebody else may have been there first.
            if earliest[pixel] != now {
                continue;
            }
            let owner = owners[pixel];
            let kind = kinds[pixel];
            let mut go_to = |next: usize, is_at_corner: bool| {
                let time = time_for(next, owner);
                let arrival = now + if is_at_corner { to_corner(time) } else { time };
                if arrival < earliest[next] {
                    earliest[next] = arrival;
                    owners[next] = owner;
                    arrivals[arrival as usize % (longest + 1) as usize].push(next as u32);
                    waiting += 1;
                }
            };
            let (x, y) = (pixel % width, pixel / width);
            let west = x > 0 && kinds[pixel - 1] == kind;
            let east = x + 1 < width && kinds[pixel + 1] == kind;
            let north = y > 0 && kinds[pixel - width] == kind;
            let south = y + 1 < height && kinds[pixel + width] == kind;
            for (is_open, next) in [
                (west, pixel.wrapping_sub(1)),
                (east, pixel + 1),
                (north, pixel.wrapping_sub(width)),
                (south, pixel + width),
            ] {
                if is_open {
                    go_to(next, false);
                }
            }
            // Nobody squeezes through where two stretches of ground only touch at a corner.
            for (is_open, next) in [
                (north && west, pixel.wrapping_sub(width + 1)),
                (north && east, pixel.wrapping_sub(width).wrapping_add(1)),
                (south && west, (pixel + width).wrapping_sub(1)),
                (south && east, pixel + width + 1),
            ] {
                if is_open && kinds[next] == kind {
                    go_to(next, true);
                }
            }
            done += 1;
            if done % PER_REPORT == 0 {
                progress.add(0.55 * PER_REPORT as f32 / grid.len() as f32);
                if progress.is_canceled() {
                    return None;
                }
            }
        }
        arrivals[list] = arriving;
        now += 1;
    }
    Some(owners)
}

/// A piece of the map that becomes a region, or a part of one.
#[derive(Clone)]
struct Part {
    kind: RegionKind,
    pixels: u32,
    /// The corners of the box around it.
    first: IVec2,
    last: IVec2,
    /// How many pixels it has next to those of others that are of the same kind.
    neighbors: BTreeMap<u32, u32>,
}

/// Makes regions of what the seeds have got. Whatever is too small becomes a part of the neighbor
/// that it has the longest border with. Returns nothing if there are too many of them.
fn number(
    grid: &Grid,
    kinds: &[RegionKind],
    owners: &[u32],
    widths: &Widths,
) -> Option<Vec<RegionId>> {
    let pieces = Pieces::new(grid, |index| owners[index]);
    let mut parts = vec![
        Part {
            kind: RegionKind::default(),
            pixels: 0,
            first: IVec2::MAX,
            last: IVec2::MIN,
            neighbors: BTreeMap::new(),
        };
        pieces.count
    ];
    for (index, &piece) in pieces.of.iter().enumerate() {
        let part = &mut parts[piece as usize];
        let pixel = IVec2::new((index % grid.width) as i32, (index / grid.width) as i32);
        part.kind = kinds[index];
        part.pixels += 1;
        part.first = part.first.min(pixel);
        part.last = part.last.max(pixel);
    }
    for_each_pair(grid, |one, other| {
        let (a, b) = (pieces.of[one], pieces.of[other]);
        if a != b && kinds[one] == kinds[other] {
            *parts[a as usize].neighbors.entry(b).or_default() += 1;
            *parts[b as usize].neighbors.entry(a).or_default() += 1;
        }
    });

    // The smallest ones come first, because they can still be large enough together.
    let mut order: Vec<u32> = (0..pieces.count as u32).collect();
    order.sort_by_key(|&piece| parts[piece as usize].pixels);
    let mut into: Vec<u32> = (0..pieces.count as u32).collect();
    for piece in order {
        let part = &parts[piece as usize];
        let width = widths.of(part.kind);
        let length = (part.last - part.first).max_element() + 1;
        let is_sliver =
            (part.pixels as f32) < SLIVER * width * width && (length as f32) < LONG * width;
        // From those with the same border, it takes the first one.
        let longest = |(piece, border): &(&u32, &u32)| (**border, std::cmp::Reverse(**piece));
        let best = part.neighbors.iter().max_by_key(longest);
        let Some((&best, _)) = best.filter(|_| is_sliver) else {
            continue;
        };
        into[piece as usize] = best;
        let neighbors = std::mem::take(&mut parts[piece as usize].neighbors);
        for (neighbor, border) in neighbors {
            parts[neighbor as usize].neighbors.remove(&piece);
            if neighbor != best {
                let of_neighbor = &mut parts[neighbor as usize].neighbors;
                *of_neighbor.entry(best).or_default() += border;
                let of_best = &mut parts[best as usize].neighbors;
                *of_best.entry(neighbor).or_default() += border;
            }
        }
        let part = parts[piece as usize].clone();
        let larger = &mut parts[best as usize];
        larger.pixels += part.pixels;
        larger.first = larger.first.min(part.first);
        larger.last = larger.last.max(part.last);
    }

    let mut regions: Vec<Option<RegionId>> = vec![None; pieces.count];
    let mut count = 0;
    for piece in 0..pieces.count as u32 {
        let whole = root(&mut into, piece);
        let kind = parts[whole as usize].kind;
        if regions[whole as usize].is_none() {
            count += 1;
            if count > RegionId::MOST {
                return None;
            }
            regions[whole as usize] = Some(RegionId::new(kind, count));
        }
        regions[piece as usize] = regions[whole as usize];
    }
    let region_of = |&piece: &u32| regions[piece as usize].expect("every piece has one now");
    Some(pieces.of.iter().map(region_of).collect())
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use super::*;

    const SIZE: UVec2 = UVec2::new(300, 200);

    fn site(kind: RegionKind) -> Site {
        Site {
            kind,
            is_wet: false,
        }
    }

    /// Deep water in the west, then a strip of shallow water, then land with mountains on it.
    fn sites() -> Vec<Site> {
        let kind = |index: u32| match (index % SIZE.x, index / SIZE.x) {
            (0..100, _) => RegionKind::DeepWater,
            (100..115, _) => RegionKind::ShallowWater,
            (200..260, 50..150) => RegionKind::Mountains,
            _ => RegionKind::Land,
        };
        (0..SIZE.element_product())
            .map(|index| site(kind(index)))
            .collect()
    }

    fn settings() -> RegionSettings {
        RegionSettings {
            land: 0.12,
            mountains: 0.12,
            water: 0.12,
            ..RegionSettings::default()
        }
    }

    fn regions(settings: &RegionSettings, map: UVec2, sites: &[Site]) -> Vec<RegionId> {
        divide(settings, map, sites, &Progress::default()).unwrap()
    }

    /// How many pixels each region has.
    fn sizes(regions: &[RegionId]) -> HashMap<RegionId, usize> {
        let mut sizes = HashMap::new();
        for &region in regions {
            *sizes.entry(region).or_default() += 1;
        }
        sizes
    }

    /// Checks that no region is in several places, and that each has a single kind of ground.
    fn check(map: UVec2, sites: &[Site], regions: &[RegionId]) {
        let pieces = Pieces::new(&Grid::over(map, 1), |index| regions[index]);
        assert_eq!(pieces.count, sizes(regions).len());
        for (region, site) in regions.iter().zip(sites) {
            assert_eq!(region.kind(), site.kind);
        }
    }

    #[test]
    fn ids_say_what_kind_a_region_is() {
        for kind in RegionKind::ALL {
            let id = RegionId::new(kind, 123);
            assert_eq!((id.kind(), id.raw() & 0x3FFF), (kind, 123));
            assert_eq!(RegionId::from_raw(id.raw()), Some(id));
        }
        // The number is missing in these.
        assert_eq!(RegionId::from_raw(0), None);
        assert_eq!(RegionId::from_raw(3 << 14), None);
    }

    #[test]
    fn regions_are_connected_and_have_one_kind_of_ground() {
        for (seed, variety) in [(1, 0.0), (2, 0.5), (3, 1.0)] {
            let settings = RegionSettings {
                seed,
                variety,
                winding: variety,
                ..settings()
            };
            let regions = regions(&settings, SIZE, &sites());
            check(SIZE, &sites(), &regions);
        }
    }

    #[test]
    fn regions_are_about_as_large_as_the_user_wants() {
        let land = vec![site(RegionKind::Land); 800 * 800];
        // Chance matters more when there are only a few regions, so those are divided more often.
        for (land_width, times) in [(0.01_f32, 1), (0.03, 1), (0.1, 3), (0.25, 10)] {
            for variety in [0.0, 0.5, 1.0] {
                let count = |seed| {
                    let settings = RegionSettings {
                        seed,
                        land: land_width,
                        variety,
                        ..RegionSettings::default()
                    };
                    sizes(&regions(&settings, UVec2::splat(800), &land)).len() as f32
                };
                let average = (0..times).map(count).sum::<f32>() / times as f32;
                let wanted = land_width.powi(-2);
                assert!(
                    (0.85 * wanted..1.2 * wanted).contains(&average),
                    "{average} instead of {wanted} for a variety of {variety}",
                );
            }
        }
    }

    #[test]
    fn variety_makes_the_sizes_differ() {
        let land = vec![site(RegionKind::Land); 400 * 400];
        let difference = |variety| {
            let settings = RegionSettings {
                variety,
                ..RegionSettings::default()
            };
            let regions = regions(&settings, UVec2::splat(400), &land);
            let sizes: Vec<f32> = sizes(&regions).into_values().map(|it| it as f32).collect();
            let average = sizes.iter().sum::<f32>() / sizes.len() as f32;
            let squares = sizes.iter().map(|size| (size - average).powi(2));
            (squares.sum::<f32>() / sizes.len() as f32).sqrt() / average
        };
        let (little, much) = (difference(0.0), difference(1.0));
        assert!(much > 1.5 * little, "{much} after {little}");
    }

    #[test]
    fn a_narrow_strip_is_cut_into_pieces() {
        let map = UVec2::new(600, 100);
        let strip = |index: usize| match index / 600 {
            45..55 => site(RegionKind::ShallowWater),
            _ => site(RegionKind::DeepWater),
        };
        let sites: Vec<Site> = (0..60_000).map(strip).collect();
        let settings = RegionSettings {
            water: 0.25,
            ..RegionSettings::default()
        };
        let regions = regions(&settings, map, &sites);
        let strips: HashSet<RegionId> = regions[50 * 600..51 * 600].iter().copied().collect();
        // Regions are 61 pixels wide on average.
        assert!((7..=14).contains(&strips.len()), "{}", strips.len());
    }

    #[test]
    fn specks_belong_to_what_is_around_them() {
        let map = UVec2::splat(887);
        let mut sites = vec![site(RegionKind::DeepWater); 887 * 887];
        let mut add_island = |corner: UVec2, side: u32| {
            for (x, y) in (0..side).flat_map(|y| (0..side).map(move |x| (x, y))) {
                sites[((corner.y + y) * 887 + corner.x + x) as usize] = site(RegionKind::Land);
            }
        };
        add_island(UVec2::splat(100), 7);
        add_island(UVec2::splat(500), 9);
        let regions = regions(&settings(), map, &sites);
        assert_eq!(regions[103 * 887 + 103].kind(), RegionKind::DeepWater);
        assert_eq!(regions[103 * 887 + 103], regions[98 * 887 + 103]);
        let island = regions[503 * 887 + 503];
        assert_eq!(
            (island.kind(), sizes(&regions)[&island]),
            (RegionKind::Land, 81)
        );
    }

    #[test]
    fn borders_keep_to_rivers() {
        let map = UVec2::splat(300);
        let river = |index: usize| {
            let (x, y) = ((index % 300) as f32, (index / 300) as f32);
            (x - 150.0 - 40.0 * (y / 40.0).sin()).abs() < 2.0
        };
        let land: Vec<Site> = (0..90_000)
            .map(|index| Site {
                is_wet: river(index),
                ..site(RegionKind::Land)
            })
            .collect();
        // In which share of the rows both banks belong to different regions.
        let share = |along_rivers| {
            let settings = RegionSettings {
                along_rivers,
                land: 0.2,
                ..RegionSettings::default()
            };
            let regions = regions(&settings, map, &land);
            check(map, &land, &regions);
            let rows = regions.chunks(300).zip(land.chunks(300));
            let divided = rows.filter(|(regions, land)| {
                let first = land.iter().position(|site| site.is_wet).unwrap();
                regions[first - 3] != regions[first + 8]
            });
            divided.count() as f32 / 300.0
        };
        let (never, often) = (share(0.0), share(1.0));
        assert!(never < 0.4 && often > 0.8, "{never} and {often}");
    }

    #[test]
    fn the_same_seed_gives_the_same_regions_and_others_do_not() {
        let first = regions(&settings(), SIZE, &sites());
        assert_eq!(first, regions(&settings(), SIZE, &sites()));
        let other = RegionSettings {
            seed: 2,
            ..settings()
        };
        assert_ne!(first, regions(&other, SIZE, &sites()));
    }

    #[test]
    fn changes_only_matter_to_what_is_around_them() {
        let map = UVec2::splat(500);
        let before = vec![site(RegionKind::Land); 250_000];
        let mut after = before.clone();
        for (x, y) in (60..90).flat_map(|y| (60..90).map(move |x| (x, y))) {
            after[y * 500 + x] = site(RegionKind::Mountains);
        }
        let [before, after] = [before, after].map(|sites| regions(&settings(), map, &sites));
        // The numbers can be different.
        let mut same = HashMap::new();
        for index in (0..250_000).filter(|index| index % 500 > 300 || index / 500 > 300) {
            let number = same.entry(before[index]).or_insert(after[index]);
            assert_eq!(*number, after[index]);
        }
    }

    #[test]
    fn every_map_can_be_divided() {
        let settings = RegionSettings {
            land: 0.01,
            mountains: 0.01,
            water: 0.01,
            ..RegionSettings::default()
        };
        for map in [UVec2::splat(64), UVec2::new(64, 4096), UVec2::new(4096, 64)] {
            let sites: Vec<Site> = (0..map.element_product())
                .map(
                    |index| match (index % map.x / 20 + index / map.x / 20) % 2 {
                        0 => site(RegionKind::Land),
                        _ => site(RegionKind::ShallowWater),
                    },
                )
                .collect();
            for settings in [settings.clone(), RegionSettings::default()] {
                check(map, &sites, &regions(&settings, map, &sites));
            }
        }
    }

    #[test]
    fn work_can_be_canceled() {
        let progress = Progress::default();
        progress.cancel();
        let land = vec![site(RegionKind::Land); 1000 * 1000];
        assert!(divide(&settings(), UVec2::splat(1000), &land, &progress).is_none());
    }
}
