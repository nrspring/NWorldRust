//! Works out which pixels of a map are land.
//!
//! Every continent gets a rough outline first (see `outline.rs`). The outlines are spread
//! over the map, bent out of shape and roughened with noise, and then raised or lowered
//! until they cover the area asked for.
//!
//! Everything here is measured in map lengths: the square root of the map's area. The same
//! settings therefore give the same continents on a map of any size, only in more detail.

use std::{
    f32::consts::{PI, TAU},
    thread,
};

use bevy::math::{UVec2, Vec2};
use serde::{Deserialize, Serialize};
use world_view_bevy::noise::{Noise, Rng};

use crate::outline::Outline;

/// Everything that decides what the continents look like. Unless noted, a setting runs
/// from 0 to 1.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
// Maps saved before a setting existed get its default.
#[serde(default)]
pub struct ContinentSettings {
    /// The same seed and settings always give the same continents.
    pub seed: u32,
    /// How many continents there are.
    pub count: u32,
    /// The share of the map that is land.
    pub land: f32,
    /// How much the continents differ in size.
    pub size_variety: f32,
    /// The least amount of ocean between two continents, as a share of the map's shorter side.
    pub spacing: f32,
    /// The least amount of ocean along the edges of the map, as a share of its shorter side.
    pub margin: f32,
    /// How long and narrow the continents are.
    pub elongation: f32,
    /// How far the continents are from being round.
    pub irregularity: f32,
    /// Peninsulas on a continent of average size.
    pub peninsulas: u32,
    pub peninsula_length: f32,
    /// Inlets in a continent of average size.
    pub inlets: u32,
    pub inlet_depth: f32,
    /// How ragged the coast is.
    pub roughness: f32,
    /// How many islands lie off the coasts.
    pub islands: f32,
}

impl Default for ContinentSettings {
    fn default() -> Self {
        Self {
            seed: 1,
            count: 5,
            land: 0.3,
            size_variety: 0.5,
            spacing: 0.05,
            margin: 0.04,
            elongation: 0.45,
            irregularity: 0.6,
            peninsulas: 5,
            peninsula_length: 0.45,
            inlets: 6,
            inlet_depth: 0.5,
            roughness: 0.5,
            islands: 0.4,
        }
    }
}

/// The finished continents.
pub struct Land {
    /// Whether each pixel is land, row by row from the north-west corner.
    pub pixels: Vec<bool>,
    /// The share of the map that is land.
    pub share: f32,
    /// How many separate pieces of land there are besides the continents.
    pub islands: usize,
}

pub fn generate(settings: &ContinentSettings, width: u32, height: u32) -> Land {
    let world = World::new(settings, UVec2::new(width, height));
    let levels = world.sea_levels();
    let owners = fill_grid(world.pixels, |x, y| {
        world.owner_at(world.position(x, y), &levels)
    });
    tidy(&owners, &world)
}

/// A continent in its place on the map.
struct Continent {
    outline: Outline,
    middle: Vec2,
    /// The rotation of the outline.
    turn: Vec2,
    /// One unit of the outline in map lengths.
    radius: f32,
    /// The share of the map it should cover.
    share: f32,
}

impl Continent {
    fn on_map(&self, position: Vec2) -> Vec2 {
        self.middle + position.rotate(self.turn) * self.radius
    }

    fn on_outline(&self, position: Vec2) -> Vec2 {
        let unturn = Vec2::new(self.turn.x, -self.turn.y);
        (position - self.middle).rotate(unturn) / self.radius
    }
}

/// The unbent outlines at one place. Depths are distances to the coast in map lengths,
/// positive on land and negative at sea.
#[derive(Clone, Copy, Default)]
struct Sample {
    /// The continent whose land is nearest, and how deep into it this is.
    owner: u8,
    depth: f32,
    /// The depth of the next nearest continent.
    runner_up: f32,
    /// How deep into an inlet of the owner this is. Negative outside of inlets.
    inlets: f32,
    islands: f32,
}

/// One place on the map after bending and roughening, measured like a `Sample`.
#[derive(Clone, Copy, Default)]
struct Probe {
    owner: u8,
    depth: f32,
    islands: f32,
    /// How far this is from having to be ocean, because of an inlet, another continent or
    /// the edge of the map.
    room: f32,
}

/// Samples per map length. Bending and noise add the detail between them.
const SAMPLES: f32 = 400.0;

/// Places per map length that are tried to find out how much of a continent is above water.
const PROBES: f32 = 450.0;

/// Bumps along the coast of an average continent, per radius.
const RAGGED_SCALE: f32 = 2.2;

/// The owner of pixels that aren't land.
const OCEAN: u8 = u8::MAX;

/// The sizes that everything on the map depends on, in map lengths.
#[derive(Clone, Copy)]
struct Scale {
    map: Vec2,
    /// The radius of an average continent.
    typical: f32,
    /// The least amount of ocean between two continents.
    spacing: f32,
    /// The least amount of ocean along the edges of the map.
    margin: f32,
}

struct World<'a> {
    settings: &'a ContinentSettings,
    pixels: UVec2,
    scale: Scale,
    continents: Vec<Continent>,
    samples: Vec<Sample>,
    samples_size: UVec2,
    /// How many layers of noise it takes to give the coast detail down to single pixels.
    layers: u32,
    bend: [Noise; 2],
    ragged: Noise,
    fjords: Noise,
    wildness: Noise,
}

impl<'a> World<'a> {
    fn new(settings: &'a ContinentSettings, pixels: UVec2) -> Self {
        let rng = Rng::new(settings.seed as u64);
        let map_length = (pixels.x as f32 * pixels.y as f32).sqrt();
        let map = pixels.as_vec2() / map_length;
        let scale = Scale {
            map,
            typical: (settings.land / settings.count as f32 / PI).sqrt(),
            spacing: settings.spacing * map.min_element(),
            margin: settings.margin * map.min_element(),
        };
        let continents = place(settings, scale, &rng);

        let samples_size = (map * SAMPLES).as_uvec2() + 2;
        let samples = fill_grid(samples_size, |x, y| {
            sample(&continents, Vec2::new(x as f32, y as f32) / SAMPLES)
        });

        let coarsest = scale.typical / RAGGED_SCALE;
        let finest = 1.5 / map_length;
        let mut seeds = rng.fork(0);
        let mut noise = || Noise::new(seeds.seed());
        Self {
            settings,
            pixels,
            scale,
            samples,
            samples_size,
            layers: (coarsest / finest).log2().ceil().clamp(1.0, 12.0) as u32,
            bend: [noise(), noise()],
            ragged: noise(),
            fjords: noise(),
            wildness: noise(),
            continents,
        }
    }

    fn position(&self, x: u32, y: u32) -> Vec2 {
        (Vec2::new(x as f32, y as f32) + 0.5) / self.pixels.as_vec2() * self.scale.map
    }

    /// The outlines at a position, blended from the nearest samples.
    fn sample_at(&self, position: Vec2) -> Sample {
        let last = self.samples_size.as_vec2() - 1.001;
        let place = (position * SAMPLES).clamp(Vec2::ZERO, last);
        let (cell, share) = (place.as_uvec2(), place.fract());
        let first = (cell.y * self.samples_size.x + cell.x) as usize;
        let below = first + self.samples_size.x as usize;
        let corners = [first, first + 1, below, below + 1].map(|index| self.samples[index]);
        let blend = |value: fn(&Sample) -> f32| {
            let [nw, ne, sw, se] = corners.each_ref().map(value);
            let top = nw + (ne - nw) * share.x;
            let bottom = sw + (se - sw) * share.x;
            top + (bottom - top) * share.y
        };
        let nearest = usize::from(share.x > 0.5) + 2 * usize::from(share.y > 0.5);
        Sample {
            owner: corners[nearest].owner,
            depth: blend(|sample| sample.depth),
            runner_up: blend(|sample| sample.runner_up),
            inlets: blend(|sample| sample.inlets),
            islands: blend(|sample| sample.islands),
        }
    }

    fn probe(&self, position: Vec2) -> Probe {
        let settings = self.settings;
        let Scale {
            map,
            typical,
            spacing,
            margin,
        } = self.scale;

        // Bending the map bends the outlines on it.
        let bend = |scale: f32| {
            let place = position * scale / typical;
            Vec2::new(
                self.bend[0].layered(place, 2, 0.5),
                self.bend[1].layered(place, 2, 0.5),
            )
        };
        let bent = position
            + bend(0.9) * typical * (0.08 + 0.2 * settings.irregularity)
            + bend(4.0) * typical * 0.07 * settings.roughness;
        let sample = self.sample_at(bent);

        // Some coasts are wilder than others.
        let wildness = self.wildness.at(position * 0.8 / typical);
        let wildness = settings.roughness * (0.45 + 1.2 * smooth_step(-0.45, 0.5, wildness));
        let place = position * RAGGED_SCALE / typical;
        let ragged = self
            .ragged
            .layered(place, self.layers, 0.56 + 0.08 * wildness);
        // Long narrow valleys, which flood where they reach the coast.
        let crooked = place * 1.4 + Vec2::new(ragged, -ragged) * 0.12;
        let valley = 1.0 - self.fjords.layered(crooked, 3, 0.5).abs();
        let valley = valley.max(0.0).powi(9);

        let radius = self.continents[sample.owner as usize].radius;
        let noise = (0.13 * ragged - 0.2 * valley * wildness) * wildness;

        let to_edge = |position: Vec2| position.min(map - position).min_element();
        let strait = (sample.depth - sample.runner_up - spacing) / 2.0;
        let mut room = strait.min(0.7 * noise * radius - sample.inlets);
        let mut depth = sample.depth + noise * radius;
        if margin > 0.0 {
            // Bent like the coasts, but never closer to the edge than half the margin.
            let edge = to_edge(bent) - margin;
            room = room.min(edge).min(to_edge(position) - margin * 0.5);
            // Coasts turn away before they reach the margin, or it would cut them straight.
            let near = (1.0 - edge / (0.7 * typical)).max(0.0);
            depth -= 0.45 * typical * near * near;
        }
        Probe {
            owner: sample.owner,
            depth,
            islands: sample.islands + ragged * (0.01 + 0.04 * wildness) * radius,
            room,
        }
    }

    /// For each continent, the depth its coast has to be at to cover the area it should.
    fn sea_levels(&self) -> Vec<f32> {
        let size = (self.scale.map * PROBES).as_uvec2().max(UVec2::ONE);
        let probes = fill_grid(size, |x, y| {
            self.probe((Vec2::new(x as f32, y as f32) + 0.5) / size.as_vec2() * self.scale.map)
        });
        let mut depths = vec![Vec::new(); self.continents.len()];
        for probe in probes.iter().filter(|probe| probe.room > 0.0) {
            depths[probe.owner as usize].push(probe.depth);
        }
        self.continents
            .iter()
            .zip(depths)
            .map(|(continent, mut depths)| {
                depths.sort_unstable_by(|a, b| b.total_cmp(a));
                let wanted = (continent.share * probes.len() as f32) as usize;
                let level = depths.get(wanted).copied().unwrap_or(f32::MIN);
                // Going further would turn a continent into a blob or into crumbs.
                level.clamp(-0.6 * continent.radius, 0.3 * continent.radius)
            })
            .collect()
    }

    /// The continent that a position belongs to, or `OCEAN`.
    fn owner_at(&self, position: Vec2, levels: &[f32]) -> u8 {
        let probe = self.probe(position);
        let above = probe.depth > levels[probe.owner as usize] || probe.islands > 0.0;
        if above && probe.room > 0.0 {
            probe.owner
        } else {
            OCEAN
        }
    }
}

fn sample(continents: &[Continent], position: Vec2) -> Sample {
    let mut sample = Sample {
        owner: 0,
        depth: -1e3,
        runner_up: -1e3,
        inlets: -1e3,
        islands: -1e3,
    };
    for (index, continent) in continents.iter().enumerate() {
        let local = continent.on_outline(position);
        let beyond = local.length() - continent.outline.extent;
        // Far away, the exact distances don't matter.
        let (depth, inlets, islands) = if beyond > 1.0 {
            (-beyond, -1.0, -beyond)
        } else {
            (
                continent.outline.mainland(local),
                continent.outline.inlets(local),
                continent.outline.islands(local),
            )
        };
        let depth = depth * continent.radius;
        sample.islands = sample.islands.max(islands * continent.radius);
        if depth > sample.depth {
            sample.runner_up = sample.depth;
            sample.depth = depth;
            sample.inlets = inlets * continent.radius;
            sample.owner = index as u8;
        } else {
            sample.runner_up = sample.runner_up.max(depth);
        }
    }
    sample
}

/// Draws the outlines, largest first, and spreads them over the map.
fn place(settings: &ContinentSettings, scale: Scale, rng: &Rng) -> Vec<Continent> {
    let count = settings.count;
    let mut sizes = rng.fork(1);
    let weights: Vec<f32> = (0..count)
        .map(|index| {
            let rank = (index as f32 + sizes.range(0.0, 1.0)) / count as f32;
            (settings.size_variety * 2.2 * (1.0 - 2.0 * rank)).exp()
        })
        .collect();
    let total: f32 = weights.iter().sum();
    let mut continents: Vec<Continent> = weights
        .iter()
        .enumerate()
        .map(|(index, weight)| {
            let share = settings.land * weight / total;
            let radius = (share / PI).sqrt();
            Continent {
                outline: Outline::new(settings, radius / scale.typical, &rng.fork(2).fork(index)),
                middle: Vec2::ZERO,
                turn: Vec2::X,
                radius,
                share,
            }
        })
        .collect();

    // Tries whole arrangements, and keeps the one with the most room to spare.
    let rng = &mut rng.fork(3);
    let mut best = (f32::MIN, Vec::new());
    for _ in 0..24 {
        let mut circles: Vec<(Vec2, f32)> = Vec::new();
        let mut places = Vec::new();
        let mut score = 0.0;
        for continent in &mut continents {
            let mut chosen = (f32::MIN, Vec2::ZERO, Vec2::X);
            for _ in 0..32 {
                continent.middle =
                    Vec2::new(rng.range(0.0, scale.map.x), rng.range(0.0, scale.map.y));
                continent.turn = Vec2::from_angle(rng.range(0.0, TAU));
                let room = room_for(continent, &circles, scale);
                if room > chosen.0 {
                    chosen = (room, continent.middle, continent.turn);
                }
            }
            (continent.middle, continent.turn) = (chosen.1, chosen.2);
            circles.extend(placed_circles(continent));
            places.push((continent.middle, continent.turn));
            score += chosen.0;
        }
        if score > best.0 {
            best = (score, places);
        }
    }
    for (continent, (middle, turn)) in continents.iter_mut().zip(best.1) {
        (continent.middle, continent.turn) = (middle, turn);
    }
    continents
}

fn placed_circles(continent: &Continent) -> impl Iterator<Item = (Vec2, f32)> {
    continent
        .outline
        .circles()
        .map(|(middle, radius)| (continent.on_map(middle), radius * continent.radius))
}

/// How much space there is between a continent and everything around it. More than enough
/// space counts as enough, so that continents also end up close together or off to a side.
fn room_for(continent: &Continent, others: &[(Vec2, f32)], scale: Scale) -> f32 {
    let mut room = 0.5 * scale.typical;
    for (middle, radius) in placed_circles(continent) {
        let edge = middle.min(scale.map - middle).min_element() - radius - scale.margin;
        room = room.min(edge * 1.5);
        for (other, other_radius) in others {
            let gap = middle.distance(*other) - radius - other_radius - scale.spacing;
            room = room.min(gap);
        }
    }
    room
}

/// Turns specks of land into ocean, and all water that has no way to the sea into land.
fn tidy(owners: &[u8], world: &World) -> Land {
    let width = world.pixels.x as usize;
    let smallest_island = if world.settings.islands > 0.0 {
        6
    } else {
        usize::MAX
    };

    let (patch_of, patches) = find_patches(owners, width);
    let mut mainlands: Vec<Option<usize>> = vec![None; world.continents.len()];
    for (index, patch) in patches.iter().enumerate() {
        if patch.owner != OCEAN {
            let mainland = &mut mainlands[patch.owner as usize];
            if mainland.is_none_or(|other| patches[other].size < patch.size) {
                *mainland = Some(index);
            }
        }
    }
    let is_land: Vec<bool> = patches
        .iter()
        .enumerate()
        .map(|(index, patch)| {
            patch.owner != OCEAN
                && (mainlands[patch.owner as usize] == Some(index) || patch.size >= smallest_island)
        })
        .collect();
    let mut pixels: Vec<bool> = patch_of
        .iter()
        .map(|&patch| is_land[patch as usize])
        .collect();
    fill_lakes(&mut pixels, width);

    // A piece of land is an island if no continent is part of it.
    let (piece_of, pieces) = find_patches(&as_owners(&pixels), width);
    let mut is_island: Vec<bool> = pieces.iter().map(|piece| piece.owner != OCEAN).collect();
    for (pixel, &patch) in patch_of.iter().enumerate() {
        if mainlands.contains(&Some(patch as usize)) {
            is_island[piece_of[pixel] as usize] = false;
        }
    }
    let land = pixels.iter().filter(|&&land| land).count();
    Land {
        share: land as f32 / pixels.len() as f32,
        islands: is_island.into_iter().filter(|&is_island| is_island).count(),
        pixels,
    }
}

/// Turns water that is cut off from the edge of the map into land. Water only gets through
/// where pixels share a side, not just a corner.
fn fill_lakes(pixels: &mut [bool], width: usize) {
    let (patch_of, patches) = find_patches(&as_owners(pixels), width);
    for (pixel, patch) in pixels.iter_mut().zip(patch_of) {
        *pixel |= !patches[patch as usize].at_edge;
    }
}

/// All land with the same owner, for finding connected pieces of land and water.
fn as_owners(pixels: &[bool]) -> Vec<u8> {
    pixels
        .iter()
        .map(|&land| if land { 0 } else { OCEAN })
        .collect()
}

/// Connected pixels with the same owner.
struct Patch {
    owner: u8,
    size: usize,
    /// Whether it touches the edge of the map.
    at_edge: bool,
}

/// Finds all patches, and the number of the patch that each pixel belongs to.
fn find_patches(owners: &[u8], width: usize) -> (Vec<u32>, Vec<Patch>) {
    const NONE: u32 = u32::MAX;
    let mut patches = Vec::new();
    let mut patch_of = vec![NONE; owners.len()];
    let mut open = Vec::new();
    for start in 0..owners.len() {
        if patch_of[start] != NONE {
            continue;
        }
        let number = patches.len() as u32;
        let mut patch = Patch {
            owner: owners[start],
            size: 0,
            at_edge: false,
        };
        patch_of[start] = number;
        open.push(start);
        while let Some(pixel) = open.pop() {
            patch.size += 1;
            let column = pixel % width;
            let neighbors = [
                (column > 0).then(|| pixel - 1),
                (column + 1 < width).then(|| pixel + 1),
                pixel.checked_sub(width),
                Some(pixel + width).filter(|&below| below < owners.len()),
            ];
            for neighbor in neighbors {
                match neighbor {
                    None => patch.at_edge = true,
                    Some(next) if patch_of[next] == NONE && owners[next] == patch.owner => {
                        patch_of[next] = number;
                        open.push(next);
                    }
                    Some(_) => {}
                }
            }
        }
        patches.push(patch);
    }
    (patch_of, patches)
}

/// Works out every cell of a grid, row by row, using all processor cores.
fn fill_grid<T: Clone + Default + Send>(
    size: UVec2,
    cell: impl Fn(u32, u32) -> T + Sync,
) -> Vec<T> {
    let width = size.x as usize;
    let mut cells = vec![T::default(); width * size.y as usize];
    let cores = thread::available_parallelism().map_or(1, |cores| cores.get());
    let rows = (size.y as usize).div_ceil(cores);
    thread::scope(|scope| {
        for (index, part) in cells.chunks_mut(rows * width).enumerate() {
            let cell = &cell;
            scope.spawn(move || {
                for (offset, target) in part.iter_mut().enumerate() {
                    let y = index * rows + offset / width;
                    *target = cell((offset % width) as u32, y as u32);
                }
            });
        }
    });
    cells
}

/// 0 below `low`, 1 above `high`, and a smooth curve in between.
fn smooth_step(low: f32, high: f32, value: f32) -> f32 {
    let share = ((value - low) / (high - low)).clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: u32 = 256;
    const HEIGHT: u32 = 192;

    fn with_seed(seed: u32) -> ContinentSettings {
        ContinentSettings {
            seed,
            ..Default::default()
        }
    }

    #[test]
    fn only_the_seed_and_settings_decide_the_land() {
        let land = |seed| generate(&with_seed(seed), WIDTH, HEIGHT).pixels;

        assert_eq!(land(7), land(7));
        assert_ne!(land(7), land(8));
    }

    #[test]
    fn about_as_much_of_the_map_is_land_as_asked_for() {
        for seed in 0..8 {
            for wanted in [0.1, 0.3] {
                let settings = ContinentSettings {
                    land: wanted,
                    ..with_seed(seed)
                };
                let land = generate(&settings, WIDTH, HEIGHT);
                let counted = land.pixels.iter().filter(|&&land| land).count();

                assert_eq!(land.share, counted as f32 / land.pixels.len() as f32);
                assert!(
                    (land.share - wanted).abs() < 0.05,
                    "{} instead of {wanted} with seed {seed}",
                    land.share
                );
            }
        }
    }

    #[test]
    fn without_islands_every_piece_of_land_is_a_continent() {
        for count in [1, 4, 9] {
            let settings = ContinentSettings {
                count,
                islands: 0.0,
                ..with_seed(count)
            };
            let land = generate(&settings, WIDTH, HEIGHT);
            let (_, patches) = find_patches(&as_owners(&land.pixels), WIDTH as usize);

            assert_eq!(land.islands, 0);
            assert_eq!(
                patches.iter().filter(|patch| patch.owner == 0).count(),
                count as usize
            );
        }
    }

    #[test]
    fn all_water_reaches_the_edge_of_the_map() {
        let rough = |seed| ContinentSettings {
            count: 9,
            land: 0.5,
            spacing: 0.0,
            inlets: 12,
            roughness: 1.0,
            islands: 1.0,
            ..with_seed(seed)
        };
        for seed in 0..8 {
            for settings in [with_seed(seed), rough(seed)] {
                let land = generate(&settings, 512, 384);
                let (_, patches) = find_patches(&as_owners(&land.pixels), 512);
                let lakes = patches
                    .iter()
                    .filter(|patch| patch.owner == OCEAN && !patch.at_edge)
                    .count();

                assert_eq!(lakes, 0, "with seed {seed} and {settings:?}");
            }
        }
    }

    #[test]
    fn a_margin_keeps_land_off_the_edges() {
        for seed in 0..8 {
            let land = generate(&with_seed(seed), WIDTH, HEIGHT).pixels;
            let row = WIDTH as usize;

            assert!(!land[..row].contains(&true) && !land[land.len() - row..].contains(&true));
            assert!(land.chunks(row).all(|row| !row[0] && !row[row.len() - 1]));
        }
    }

    #[test]
    fn extreme_settings_and_sizes_work() {
        let least = ContinentSettings {
            seed: u32::MAX,
            count: 1,
            land: 0.05,
            size_variety: 0.0,
            spacing: 0.0,
            margin: 0.0,
            elongation: 0.0,
            irregularity: 0.0,
            peninsulas: 0,
            peninsula_length: 0.0,
            inlets: 0,
            inlet_depth: 0.0,
            roughness: 0.0,
            islands: 0.0,
        };
        let most = ContinentSettings {
            seed: 0,
            count: 12,
            land: 0.5,
            size_variety: 1.0,
            spacing: 0.15,
            margin: 0.15,
            elongation: 1.0,
            irregularity: 1.0,
            peninsulas: 12,
            peninsula_length: 1.0,
            inlets: 12,
            inlet_depth: 1.0,
            roughness: 1.0,
            islands: 1.0,
        };
        for settings in [least, most] {
            for (width, height) in [(64, 64), (2048, 64), (64, 2048)] {
                let land = generate(&settings, width, height);
                assert!(land.pixels.contains(&true));
            }
        }
    }
}
