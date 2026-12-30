//! A map of a single region, enlarged. There is room for a lot more on it than there is in the
//! region on the map that it comes from.
//!
//! Shores, woods and hills are where they were, only several times as large. Between the pixels of
//! the other map, everything changes smoothly, with some irregular bends, so that one can't see how
//! large those were. The land around the region is still there for a bit, because roads and shores
//! go on in it, but it gets lower and lower, and it is in mist. If there is something out there
//! that one should see, the map can also show what is around that.

use std::sync::Arc;

use bevy::prelude::*;

use crate::{
    crossing::{Crossing, LONGEST as LONGEST_BRIDGE},
    grid::smooth_step,
    map::{
        Cover, Deposit, Depth, ELEVATIONS_PER_PIXEL, Elevation, LOWEST_LAND, Landform, Paint,
        Relief, SHORE, Terrain, WorldMap,
    },
    noise::Noise,
    region::{RegionId, RegionKind, RegionMap},
    road_land::RoadLand,
};

/// About how wide a region is afterwards, in map pixels, and how many times as large as before at
/// least and at most. It can be larger than that if a program needs more room.
const WIDTH: f32 = 110.0;
const SCALES: (f32, f32) = (5.0, 12.0);

/// The longest side that a map gets, in map pixels.
const LONGEST: f32 = 900.0;

/// How much space there is around everything that shows, in map pixels. The mist takes less than
/// that.
const MARGIN: f32 = 14.0;

/// How far one can see around a line to another place, in pixels of the other map.
const AROUND: f32 = 6.0;

/// How far shores and other borders are from where they would be without any bends, in pixels of
/// the other map, and how many bends there are for each of those.
const BEND: f32 = 0.4;
const BENDS: f32 = 0.7;

/// How high the ground goes up and down on its own, in map pixels: on low land and in the hills.
/// Each of these waves is about this wide.
const WAVES: (f32, f32) = (0.3, 1.0);
const WAVE: f32 = 16.0;

/// Where a map of a single region comes from, and how much larger everything is on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Enlargement {
    pub region: RegionId,
    /// How many times as large as before.
    pub scale: f32,
    /// The lines that lead from the region to other places that one can see, as positions on the
    /// other map.
    ways: Vec<[Vec2; 2]>,
    /// Where all of that is on the other map.
    area: Rect,
    /// Its north-west corner, as a position on the other map. That can be outside of it.
    corner: Vec2,
    size: UVec2,
}

impl Enlargement {
    /// Finds out how large the map for a region has to be. There is none if there is no such
    /// region.
    pub fn new(map: &WorldMap, region: RegionId) -> Option<Self> {
        let width = map.width();
        let mut area = URect::EMPTY;
        let mut pixels = 0;
        for (index, _) in (0..).zip(map.regions().ids()).filter(|it| *it.1 == region) {
            let pixel = UVec2::new(index % width, index / width);
            area = area.union(URect::from_corners(pixel, pixel + 1));
            pixels += 1;
        }
        if pixels == 0 {
            return None;
        }
        let area = area.as_rect();
        let (least, most) = SCALES;
        let scale = (WIDTH / (pixels as f32).sqrt()).clamp(least, most);
        let scale = scale.min(largest_scale(area));
        Some(Self::at_scale(region, Vec::new(), area, scale))
    }

    /// A map that also shows what is around these lines. They lead from the region to other places
    /// on the other map.
    pub fn with_ways(self, ways: Vec<[Vec2; 2]>) -> Self {
        let around = |place: &Vec2| Rect::from_center_half_size(*place, Vec2::splat(AROUND));
        let areas = ways.iter().flatten().map(around);
        let area = areas.fold(self.area, |area, it| area.union(it));
        let scale = self.scale.min(largest_scale(area));
        Self::at_scale(self.region, ways, area, scale)
    }

    fn at_scale(region: RegionId, ways: Vec<[Vec2; 2]>, area: Rect, scale: f32) -> Self {
        Self {
            region,
            scale,
            ways,
            area,
            corner: area.min - MARGIN / scale,
            size: (area.size() * scale + 2.0 * MARGIN).ceil().as_uvec2(),
        }
    }

    /// The same region on a map where everything is even larger. There is none if that would be
    /// too large.
    pub fn larger(&self, times: f32) -> Option<Self> {
        let scale = self.scale * times;
        let is_possible = scale <= largest_scale(self.area);
        is_possible.then(|| Self::at_scale(self.region, self.ways.clone(), self.area, scale))
    }

    /// Whether one can see what is on a pixel of the other map.
    fn shows(&self, map: &WorldMap, pixel: UVec2) -> bool {
        let place = pixel.as_vec2() + 0.5;
        let is_near = |[from, to]: &[Vec2; 2]| {
            let way = to - from;
            let share = (place - from).dot(way) / way.length_squared().max(1e-6);
            (from + share.clamp(0.0, 1.0) * way).distance(place) <= AROUND
        };
        map.region_at(map.index(pixel.x, pixel.y)) == Some(self.region)
            || self.ways.iter().any(is_near)
    }

    /// Where a position on the other map is on this one.
    pub fn place(&self, place: Vec2) -> Vec2 {
        (place - self.corner) * self.scale
    }

    /// Where a position on this map is on the other one.
    pub fn origin(&self, place: Vec2) -> Vec2 {
        self.corner + place / self.scale
    }

    /// Makes the new map from the other one, whose distances have to be up to date (see
    /// `WorldMap::measure_distances`).
    pub fn draw(&self, map: &WorldMap) -> WorldMap {
        let source = Source::new(map, self);
        let seed = u32::from(self.region.raw());
        let [east, south, waves] = [1, 2, 3].map(|it| Noise::new(seed.wrapping_mul(31) + it));

        let UVec2 {
            x: width,
            y: height,
        } = self.size;
        let count = (width * height) as usize;
        let mut land = Vec::with_capacity(count);
        let mut relief = Relief::flat(count);
        relief.cover = Cover::mild(count);
        let mut paint = vec![Paint::default(); count];
        let mut ids = Vec::with_capacity(count);
        let mut shown = Vec::with_capacity(count);
        let pixels = (0..height).flat_map(|y| (0..width).map(move |x| UVec2::new(x, y)));
        for (index, pixel) in pixels.enumerate() {
            let place = self.origin(pixel.as_vec2() + 0.5);
            let bend = [east, south].map(|it| it.layered(BENDS * place, 3, 0.5));
            let bent = place + BEND * Vec2::from(bend);
            let near = source.near(bent);
            let is_land = near.share(|it| it.is_land) >= 0.5;
            let region = near.region(is_land);
            land.push(is_land);
            ids.push(region);
            let share_shown = near.share(|it| it.is_shown);
            let is_shown = region == self.region || share_shown >= 0.5;
            shown.push(is_shown);

            // In the mist, it goes down to the sea.
            let clear = smooth_step(0.0, 0.45, share_shown);
            if !is_land {
                paint[index].depth =
                    match near.share(|it| it.is_shallow) >= near.share(|it| it.is_deep) {
                        true => Depth::Shallow,
                        false => Depth::Deep,
                    };
                continue;
            }
            let landform = near.landform(region);
            let fresh = source.fresh(bent);
            let shore = f32::from(SHORE);
            let fresh = (shore + (fresh - shore) * self.scale).clamp(0.0, 255.0);
            // Water stays flat, and so does the land right next to it.
            let dry = 1.0 - smooth_step(0.3, 0.95, fresh / shore);
            let wave = match landform {
                Landform::Lowland => WAVES.0,
                Landform::Hills | Landform::Mountains => WAVES.1,
            };
            let wave = wave * dry * waves.layered(pixel.as_vec2() / WAVE, 3, 0.45);
            let height = source.near(place).sum(|it| it.elevation) - source.lowest;
            let height = clear * (height.max(0.0) * self.scale + wave * ELEVATIONS_PER_PIXEL);
            let height = height.clamp(LOWEST_LAND.into(), Elevation::MAX.into());

            relief.elevations[index] = height as Elevation;
            relief.landforms[index] = landform;
            relief.fresh[index] = fresh as u8;
            relief.cover.dryness[index] = near.sum(|it| it.dryness) as u8;
            relief.cover.coldness[index] = near.sum(|it| it.coldness) as u8;
            relief.cover.woods[index] = is_shown && near.share(|it| it.is_wooded) >= 0.5;
        }

        let mut new = WorldMap::new(width, height);
        new.set_layers(land, relief, paint);
        new.set_regions(Arc::new(RegionMap::new(ids)));
        new.show_only(shown);
        let deposits = map
            .deposits()
            .filter(|it| self.shows(map, UVec2::new(it.x, it.y)));
        let moved = deposits.map(|it| {
            let UVec2 { x, y } = self.place(it.center()).as_uvec2();
            Deposit { x, y, ..*it }
        });
        new.set_deposits(moved.collect());
        // The mountains are as high above the sea as before, and this is lower than that.
        let below = source.lowest / ELEVATIONS_PER_PIXEL;
        new.set_snow_line((map.snow_line() - below).max(1.0) * self.scale);
        new
    }

    /// The bridges on the `new` map for some that are on the other one, in the same order. They are
    /// as long as the water is wide now. Where the water has moved away too far, there is none.
    pub fn bridges(&self, new: &WorldMap, others: &[Crossing]) -> Vec<Option<Crossing>> {
        let land = RoadLand::new(new);
        let bridge = |other: &Crossing| {
            let middle = self.place(other.middle);
            let steps = (0..=4).flat_map(|it| [it as f32, -it as f32]);
            let places = steps.map(|step| middle + step * other.ahead);
            let water = places.into_iter().find(|it| land.inside_fresh(*it) > 0.1)?;
            let longest = 1.5 * LONGEST_BRIDGE * self.scale;
            Crossing::over(&land, water, other.ahead, longest)
        };
        others.iter().map(bridge).collect()
    }
}

/// How many times as large a region can get before its map would be too large.
fn largest_scale(area: Rect) -> f32 {
    (LONGEST - 2.0 * MARGIN) / area.size().max_element()
}

/// What there is on a pixel of the other map.
#[derive(Clone, Copy)]
struct Pixel {
    region: RegionId,
    is_shown: bool,
    landform: Landform,
    is_land: bool,
    is_shallow: bool,
    is_deep: bool,
    is_wooded: bool,
    elevation: f32,
    fresh: f32,
    dryness: f32,
    coldness: f32,
}

/// The part of the other map that the new one shows.
struct Source {
    /// All of its pixels, row by row.
    pixels: Vec<Pixel>,
    /// Where it is. The pixels outside of the map are like the closest ones on it, but they aren't
    /// in the same region.
    first: IVec2,
    size: IVec2,
    /// How high the lowest land of the region is. The new map begins there.
    lowest: f32,
}

impl Source {
    fn new(map: &WorldMap, enlargement: &Enlargement) -> Self {
        // Bends can lead out of it a bit, and all of its places need neighbors.
        const SPARE: i32 = 3;

        let Enlargement { region, corner, .. } = enlargement;
        let first = corner.floor().as_ivec2() - SPARE;
        let last = enlargement
            .origin(enlargement.size.as_vec2())
            .ceil()
            .as_ivec2()
            + SPARE;
        let on_map = map.area().max.as_ivec2() - 1;
        // No other region has this number, as long as there aren't as many as there can be.
        let outside = |is_land: bool| match is_land {
            true => RegionId::new(RegionKind::Mountains, RegionId::MOST),
            false => RegionId::new(RegionKind::DeepWater, RegionId::MOST),
        };
        let places =
            (first.y..last.y).flat_map(|y| (first.x..last.x).map(move |x| IVec2::new(x, y)));
        let mut lowest = f32::INFINITY;
        let pixels: Vec<Pixel> = places
            .map(|place| {
                let nearest = place.clamp(IVec2::ZERO, on_map);
                let pixel = nearest.as_uvec2();
                let index = map.index(pixel.x, pixel.y);
                let terrain = map.terrain(URect::from_corners(pixel, pixel + 1)).next();
                let cover = map.cover_without_deposits(index);
                let is_land = map.is_land(index);
                let there = map.region_at(index).filter(|_| nearest == place);
                let elevation = f32::from(map.elevations()[index]);
                if there == Some(*region) {
                    lowest = lowest.min(elevation);
                }
                Pixel {
                    region: there.unwrap_or(outside(is_land)),
                    is_shown: there.is_some() && enlargement.shows(map, pixel),
                    landform: map.landform(index),
                    is_land,
                    is_shallow: terrain == Some(Terrain::ShallowWater),
                    is_deep: terrain == Some(Terrain::DeepWater),
                    is_wooded: cover.is_wooded,
                    elevation,
                    fresh: map.fresh_at(index).into(),
                    dryness: cover.dryness.into(),
                    coldness: cover.coldness.into(),
                }
            })
            .collect();
        Self {
            pixels,
            first,
            size: last - first,
            lowest,
        }
    }

    fn at(&self, place: IVec2) -> &Pixel {
        let IVec2 { x, y } = (place - self.first).clamp(IVec2::ZERO, self.size - 1);
        &self.pixels[(y * self.size.x + x) as usize]
    }

    /// The pixels around a place. How much each of them counts changes smoothly from place to
    /// place.
    fn near(&self, place: Vec2) -> Near<'_> {
        let pixel = place.floor();
        let share = place - pixel - 0.5;
        let weights = [
            0.5 * (0.5 - share) * (0.5 - share),
            0.75 - share * share,
            0.5 * (0.5 + share) * (0.5 + share),
        ];
        Near(std::array::from_fn(|index| {
            let (x, y) = (index % 3, index / 3);
            let there = pixel.as_ivec2() + IVec2::new(x as i32, y as i32) - 1;
            (weights[x].x * weights[y].y, self.at(there))
        }))
    }

    /// What `Relief::fresh` says about a place. This only depends on the four pixels around it, so
    /// that narrow rivers don't get lost.
    fn fresh(&self, place: Vec2) -> f32 {
        let place = place - 0.5;
        let pixel = place.floor();
        let share = place - pixel;
        let at = |x: i32, y: i32| self.at(pixel.as_ivec2() + IVec2::new(x, y)).fresh;
        let north = at(0, 0).lerp(at(1, 0), share.x);
        let south = at(0, 1).lerp(at(1, 1), share.x);
        north.lerp(south, share.y)
    }
}

/// The nine pixels around a place, with how much each of them counts. That is 1 together.
struct Near<'a>([(f32, &'a Pixel); 9]);

impl Near<'_> {
    fn sum(&self, number: impl Fn(&Pixel) -> f32) -> f32 {
        self.0.iter().map(|(weight, it)| weight * number(it)).sum()
    }

    fn share(&self, is_so: impl Fn(&Pixel) -> bool) -> f32 {
        self.sum(|it| if is_so(it) { 1.0 } else { 0.0 })
    }

    /// The region that there is the most of. A region on land only has land in it, and one in the
    /// sea only has water.
    fn region(&self, is_land: bool) -> RegionId {
        let fitting = self.0.iter().filter(|(_, it)| it.is_land == is_land);
        let share =
            |region: RegionId| self.share(|it| it.region == region && it.is_land == is_land);
        let most = fitting.max_by(|(_, a), (_, b)| share(a.region).total_cmp(&share(b.region)));
        most.map_or(self.0[4].1.region, |(_, it)| it.region)
    }

    /// What the land of a region is mostly like there.
    fn landform(&self, region: RegionId) -> Landform {
        let share =
            |landform: Landform| self.share(|it| it.region == region && it.landform == landform);
        let all = [Landform::Lowland, Landform::Hills, Landform::Mountains];
        let most = all
            .into_iter()
            .max_by(|a, b| share(*a).total_cmp(&share(*b)));
        most.unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{Amount, Mineral};

    const SIDE: u32 = 60;

    /// From west to east, there are the sea, a region with a river in it and woods in the north,
    /// and another region behind that. All of the land is high up.
    fn world() -> (WorldMap, [RegionId; 3]) {
        let sea = RegionId::new(RegionKind::DeepWater, 1);
        let [coast, inland] = [2, 3].map(|it| RegionId::new(RegionKind::Land, it));
        let mut map = WorldMap::new(SIDE, SIDE);
        let pixels = (SIDE * SIDE) as usize;
        let places = || (0..SIDE * SIDE).map(|index| UVec2::new(index % SIDE, index / SIDE));
        let region = |place: UVec2| match place.x {
            0..20 => sea,
            20..36 if (20..36).contains(&place.y) => coast,
            _ => inland,
        };
        let mut relief = Relief::flat(pixels);
        relief.elevations = places().map(|it| 500 + 10 * it.y as i16).collect();
        relief.cover.woods = places().map(|it| it.y < 25).collect();
        relief.fresh = places()
            .map(|it| (136.0 - 16.0 * it.x.abs_diff(30) as f32).max(0.0) as u8)
            .collect();
        map.set_land(places().map(|it| it.x >= 20).collect(), relief);
        map.set_regions(Arc::new(RegionMap::new(places().map(region).collect())));
        let deposit = |x, y| Deposit {
            mineral: Mineral::Stone,
            amount: Amount::Small,
            x,
            y,
        };
        map.set_deposits(vec![deposit(25, 30), deposit(50, 50)]);
        (map, [sea, coast, inland])
    }

    fn index_at(map: &WorldMap, place: Vec2) -> usize {
        let pixel = place.as_uvec2();
        map.index(pixel.x, pixel.y)
    }

    #[test]
    fn everything_is_where_it_was_but_larger() {
        let (map, [sea, coast, inland]) = world();
        let enlargement = Enlargement::new(&map, coast).unwrap();
        // It has 16 x 16 pixels.
        assert!((enlargement.scale - 110.0 / 16.0).abs() < 1e-3);
        let new = enlargement.draw(&map);
        assert_eq!(new.width(), new.height());
        assert_eq!(new.width(), 110 + 2 * MARGIN as u32);

        let at = |x: f32, y: f32| index_at(&new, enlargement.place(Vec2::new(x, y)));
        assert_eq!(new.region_at(at(28.0, 28.0)), Some(coast));
        assert_eq!(new.region_at(at(18.7, 28.0)), Some(sea));
        assert_eq!(new.region_at(at(37.3, 28.0)), Some(inland));
        for (index, region) in new.regions().ids().iter().enumerate() {
            assert_eq!(new.is_land(index), *region != sea);
        }
        let count = |map: &WorldMap| {
            let ids = map.regions().ids().iter();
            ids.filter(|it| **it == coast).count() as f32
        };
        let growth = count(&new) / count(&map) / enlargement.scale.powi(2);
        assert!((growth - 1.0).abs() < 0.08, "{growth}");

        assert!(new.fresh_at(at(30.5, 28.0)) > SHORE);
        assert!(new.fresh_at(at(26.0, 28.0)) < SHORE);
        assert!(new.cover_at(at(23.0, 22.0)).is_wooded);
        assert!(!new.cover_at(at(23.0, 30.0)).is_wooded);
        let deposits: Vec<_> = new.deposits().collect();
        assert_eq!(deposits.len(), 1);
        let place = enlargement.place(Vec2::new(25.5, 30.5));
        assert!(deposits[0].center().distance(place) < 1.0);
    }

    #[test]
    fn the_land_begins_at_the_sea_and_ends_with_the_region() {
        let (map, [_, coast, _]) = world();
        let enlargement = Enlargement::new(&map, coast).unwrap();
        let new = enlargement.draw(&map);
        let height = |x: f32, y: f32| {
            let index = index_at(&new, enlargement.place(Vec2::new(x, y)));
            f32::from(new.elevations()[index]) / ELEVATIONS_PER_PIXEL
        };
        // The slope from north to south is the same as before, except for small waves.
        let rise = (height(24.0, 34.0) - height(24.0, 22.0)) / (12.0 * enlargement.scale);
        assert!((rise - 0.1).abs() < 0.02, "{rise}");
        assert!(height(24.0, 21.0) < 2.0);
        // Nobody can see it out there.
        assert!(height(37.6, 34.0) <= 0.01);
        let is_wooded_outside = (0..new.regions().ids().len())
            .any(|it| new.region_at(it) != Some(coast) && new.cover_at(it).is_wooded);
        assert!(!is_wooded_outside);
        // All of this land is above the snow line, and it stays that way.
        assert!(map.snow_line() < 5.0);
        assert_eq!(new.snow_line(), enlargement.scale);
    }

    #[test]
    fn bridges_get_as_long_as_the_river_is_wide() {
        let (map, [_, coast, _]) = world();
        let enlargement = Enlargement::new(&map, coast).unwrap();
        let new = enlargement.draw(&map);
        let land = RoadLand::new(&map);
        let bridge = Crossing::over(&land, Vec2::new(30.5, 28.0), Vec2::X, 12.0).unwrap();
        // There is no river that far in the west.
        let nowhere = Crossing {
            middle: Vec2::new(23.0, 28.0),
            ..bridge
        };
        let bridges = enlargement.bridges(&new, &[nowhere, bridge]);
        assert_eq!(bridges[0], None);
        let long = bridges[1].unwrap();
        let growth = long.width / bridge.width / enlargement.scale;
        assert!((growth - 1.0).abs() < 0.25, "{growth}");
        assert!(long.middle.distance(enlargement.place(bridge.middle)) < 4.0);
        for end in long.ends() {
            assert!(new.fresh_at(index_at(&new, end)) < SHORE);
        }
    }

    #[test]
    fn regions_at_the_edge_and_tiny_ones_have_maps_too() {
        let (map, [sea, _, inland]) = world();
        for region in [sea, inland] {
            let enlargement = Enlargement::new(&map, region).unwrap();
            assert_eq!(enlargement.scale, SCALES.0);
            let new = enlargement.draw(&map);
            // It ends where the other map does.
            assert_ne!(new.region_at(0), Some(region));
            let middle = enlargement.place(Vec2::new(10.0, 50.0));
            if region == sea {
                assert_eq!(new.region_at(index_at(&new, middle)), Some(sea));
            }
        }
        let missing = RegionId::new(RegionKind::Land, 9);
        assert!(Enlargement::new(&map, missing).is_none());

        let mut ids = map.regions().ids().to_vec();
        ids[(40 * SIDE + 40) as usize] = missing;
        let mut map = map;
        map.set_regions(Arc::new(RegionMap::new(ids)));
        let enlargement = Enlargement::new(&map, missing).unwrap();
        assert_eq!(enlargement.scale, SCALES.1);
        let new = enlargement.draw(&map);
        assert!(new.regions().ids().contains(&missing));
    }

    #[test]
    fn a_map_can_get_larger_up_to_a_limit() {
        let (map, [_, coast, _]) = world();
        let first = Enlargement::new(&map, coast).unwrap();
        let larger = first.larger(2.0).unwrap();
        assert_eq!(larger.scale, 2.0 * first.scale);
        let place = Vec2::new(25.0, 31.0);
        assert!(larger.origin(larger.place(place)).distance(place) < 1e-3);
        let new = larger.draw(&map);
        assert_eq!(new.width(), 220 + 2 * MARGIN as u32);
        let index = index_at(&new, larger.place(place));
        assert_eq!(new.region_at(index), Some(coast));
        assert!(first.larger(9.0).is_none());
    }

    #[test]
    fn a_map_can_show_more_than_the_region() {
        let (map, [sea, coast, inland]) = world();
        let small = Enlargement::new(&map, sea).unwrap();
        let is_shown = |enlargement: &Enlargement, new: &WorldMap, x: f32, y: f32| {
            new.is_shown(index_at(new, enlargement.place(Vec2::new(x, y))))
        };
        let new = small.draw(&map);
        assert!(new.has_mist() && !map.has_mist());
        assert!(is_shown(&small, &new, 10.0, 28.0));
        assert!(!is_shown(&small, &new, 22.0, 28.0));

        // Somebody is a bit inland.
        let place = Vec2::new(26.0, 28.0);
        let ways = vec![[Vec2::new(19.5, 28.0), place]];
        let large = small.clone().with_ways(ways);
        assert_eq!(large.region, sea);
        let new = large.draw(&map);
        for x in [10.0, 22.0, 26.0, 30.0] {
            assert!(is_shown(&large, &new, x, 28.0), "{x}");
        }
        // The rest of the land is as it was before.
        assert!(!is_shown(&large, &new, 34.0, 28.0));
        assert!(!is_shown(&large, &new, 22.0, 45.0));
        let at = |x: f32, y: f32| index_at(&new, large.place(Vec2::new(x, y)));
        assert_eq!(new.region_at(at(26.0, 28.0)), Some(coast));
        assert_eq!(new.region_at(at(26.0, 18.0)), Some(inland));
        assert!(new.cover_at(at(23.0, 23.0)).is_wooded);
        assert!(!new.cover_at(at(23.0, 10.0)).is_wooded);
        // It is as high above the sea as it should be, and the deposit there shows too.
        let height = f32::from(new.elevations()[at(24.0, 28.0)]) / ELEVATIONS_PER_PIXEL;
        assert!((height / large.scale - 7.8).abs() < 0.3, "{height}");
        assert_eq!(new.deposits().count(), 1);
    }

    #[test]
    fn a_region_always_has_the_same_map() {
        let (map, [_, coast, _]) = world();
        let enlargement = Enlargement::new(&map, coast).unwrap();
        let [one, other] = [enlargement.draw(&map), enlargement.draw(&map)];
        assert_eq!(one.elevations(), other.elevations());
        assert_eq!(one.regions(), other.regions());
    }
}
