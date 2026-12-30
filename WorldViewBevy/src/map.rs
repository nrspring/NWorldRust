//! The world itself. Nothing in here knows how the map is drawn, or where it comes from.

use std::{collections::HashSet, ops::Range, sync::Arc};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    distance::{self, FAR, measure},
    region::{RegionId, RegionMap},
    shallows::{self, Shallows, USUAL},
};

/// How high something is. The surface of the sea is at 0.
pub type Elevation = i16;

/// How much something rises that is as high as a map pixel is wide.
pub const ELEVATIONS_PER_PIXEL: f32 = 100.0;

pub const SEA_LEVEL: Elevation = 0;

/// The elevation of the lowest land.
pub const LOWEST_LAND: Elevation = 1;

/// How high the lowest snow usually is, as a share of the square root of the map's area. That makes
/// it the same mountains that have snow on them on small and on large maps.
const SNOW_LINE: f32 = 0.0155;

/// What `Relief::fresh` says about a pixel that is far from any lake or river.
pub const DRY: u8 = 0;

/// What it says about a pixel whose middle is exactly on the shore. From here on, it is water.
pub const SHORE: u8 = 128;

/// How much higher that number is for every pixel further into the water.
pub const FRESH_PER_PIXEL: f32 = 16.0;

/// How dry a desert is at least, and how cold it is where there is always snow, as in `Cover`.
pub const EXTREME: u8 = 128;

/// How dry a painted desert is, and how cold painted snow. That is well beyond the borders.
const PAINTED_WEATHER: u8 = 200;

/// How dry and how cold painted grassland can be.
const MILD: u8 = 40;

/// The lengths that a side of the map can have, in pixels.
pub const MAP_SIDE: std::ops::RangeInclusive<u32> = 64..=4096;

/// What a single map pixel is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Terrain {
    DeepWater,
    ShallowWater,
    Lowland,
    Hills,
    /// Too steep to cross.
    Mountains,
    /// A lake or a river. Unlike the sea, it can be at any height.
    FreshWater,
}

impl Terrain {
    pub fn is_land(self) -> bool {
        match self {
            Self::DeepWater | Self::ShallowWater | Self::FreshWater => false,
            Self::Lowland | Self::Hills | Self::Mountains => true,
        }
    }
}

/// What land is like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Landform {
    #[default]
    Lowland,
    Hills,
    Mountains,
}

/// What the user wants land to be like on a pixel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Form {
    /// Not painted. It is what was generated there.
    #[default]
    Generated,
    Lowland,
    Hills,
    Mountains,
    /// A way through the mountains. Where there aren't any, it makes no difference.
    Pass,
}

impl Form {
    /// What land is like that was generated as something else, maybe.
    pub fn over(self, generated: Landform) -> Landform {
        match (self, generated) {
            (Self::Lowland, _) => Landform::Lowland,
            (Self::Hills, _) | (Self::Pass, Landform::Mountains) => Landform::Hills,
            (Self::Mountains, _) => Landform::Mountains,
            (Self::Generated | Self::Pass, generated) => generated,
        }
    }
}

/// What the weather makes of land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Biome {
    Grassland,
    Desert,
    /// Snow lies here all year.
    Snow,
}

/// What the weather is like and where forests grow, pixel by pixel. It says so for the sea as
/// well, because there could be painted land.
#[derive(Clone, Default)]
pub struct Cover {
    /// How dry it is. Lush grassland has 0, and there is a desert from `EXTREME` on.
    pub dryness: Vec<u8>,
    /// How cold it is, in the same way. There is always snow from `EXTREME` on.
    pub coldness: Vec<u8>,
    pub woods: Vec<bool>,
}

impl Cover {
    /// Lush grassland without any forests.
    pub fn mild(pixels: usize) -> Self {
        Self {
            dryness: vec![0; pixels],
            coldness: vec![0; pixels],
            woods: vec![false; pixels],
        }
    }
}

/// What covers the land on a single pixel, with everything that is painted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Covering {
    /// As in `Cover`.
    pub dryness: u8,
    pub coldness: u8,
    pub is_wooded: bool,
}

impl Covering {
    pub fn biome(self) -> Biome {
        if self.coldness >= EXTREME {
            Biome::Snow
        } else if self.dryness >= EXTREME {
            Biome::Desert
        } else {
            Biome::Grassland
        }
    }
}

/// Something in the ground that is worth having.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Mineral {
    Stone,
    Iron,
    Oil,
    Sulphur,
}

impl Mineral {
    pub const ALL: [Self; 4] = [Self::Stone, Self::Iron, Self::Oil, Self::Sulphur];
}

/// How much of it there is in one place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Amount {
    Small,
    Medium,
    Large,
}

impl Amount {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    /// How far a deposit reaches from its middle, in map pixels.
    pub const fn reach(self) -> f32 {
        match self {
            Self::Small => 2.2,
            Self::Medium => 3.2,
            Self::Large => 4.4,
        }
    }
}

/// A place where there is something in the ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Deposit {
    pub mineral: Mineral,
    pub amount: Amount,
    /// The map pixel in its middle.
    pub x: u32,
    pub y: u32,
}

impl Deposit {
    /// Its middle, as a map position.
    pub fn center(&self) -> Vec2 {
        UVec2::new(self.x, self.y).as_vec2() + 0.5
    }

    fn clearing(&self) -> Clearing {
        Clearing {
            center: self.center(),
            reach: self.amount.reach(),
        }
    }
}

/// A round place where no trees grow, because something else stands there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clearing {
    /// A map position.
    pub center: Vec2,
    /// How far it reaches from there, in map pixels.
    pub reach: f32,
}

impl Clearing {
    /// The part of a map that it is on.
    fn area(&self, map: URect) -> URect {
        URect {
            min: (self.center - self.reach).max(Vec2::ZERO).as_uvec2(),
            max: (self.center + self.reach).ceil().as_uvec2(),
        }
        .intersect(map)
    }

    fn has(&self, pixel: UVec2) -> bool {
        (pixel.as_vec2() + 0.5).distance(self.center) < self.reach
    }

    /// Equal for clearings that are equal.
    fn key(&self) -> [u32; 3] {
        [self.center.x, self.center.y, self.reach].map(f32::to_bits)
    }
}

/// What the ground is like and what grows on it, pixel by pixel.
#[derive(Default)]
pub struct Relief {
    /// How high land is. Where this is 0, land is as low as it can be. On lakes and rivers, it
    /// is the height of the water.
    pub elevations: Vec<Elevation>,
    /// What land is like, or would be like if a lake or river there dried up.
    pub landforms: Vec<Landform>,
    /// How far a pixel is from the shore of the nearest lake or river. It is above `SHORE` in
    /// the water and below it on land, and only matters where there isn't sea. That is a lot
    /// more exact than whole pixels, which matters for narrow rivers.
    pub fresh: Vec<u8>,
    /// Where the user had already painted land when the lakes and rivers were made. Land that is
    /// painted after that covers them.
    pub on_paint: Vec<bool>,
    pub cover: Cover,
}

impl Relief {
    pub fn flat(pixels: usize) -> Self {
        Self {
            elevations: vec![0; pixels],
            landforms: vec![Landform::Lowland; pixels],
            fresh: vec![DRY; pixels],
            on_paint: vec![false; pixels],
            cover: Cover::mild(pixels),
        }
    }
}

/// What the user has painted on a pixel. All parts are there at the same time, but the depth only
/// shows where there is water, and what comes after it where there is land.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Paint {
    pub surface: Surface,
    pub depth: Depth,
    pub form: Form,
    /// What the weather makes of the land there, if that is painted.
    pub biome: Option<Biome>,
    /// Whether there is a forest, if that is painted.
    pub woods: Option<bool>,
}

/// Whether a pixel is land or water.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Surface {
    /// Not painted. What was generated there shows.
    #[default]
    Generated,
    Land,
    Water,
}

/// How deep the water on a pixel is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Depth {
    /// Not painted. Water is shallow if land is near enough.
    #[default]
    ByDistance,
    Shallow,
    Deep,
}

/// One of the parts of `Paint`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Surface,
    Depth,
    Form,
    /// The biome and the woods.
    Cover,
}

impl Layer {
    pub const ALL: [Self; 4] = [Self::Surface, Self::Depth, Self::Form, Self::Cover];
}

impl Paint {
    pub fn has(self, layer: Layer) -> bool {
        match layer {
            Layer::Surface => self.surface != Surface::Generated,
            Layer::Depth => self.depth != Depth::ByDistance,
            Layer::Form => self.form != Form::Generated,
            Layer::Cover => self.biome.is_some() || self.woods.is_some(),
        }
    }

    pub fn without(self, layer: Layer) -> Self {
        match layer {
            Layer::Surface => Self {
                surface: Surface::Generated,
                ..self
            },
            Layer::Depth => Self {
                depth: Depth::ByDistance,
                ..self
            },
            Layer::Form => Self {
                form: Form::Generated,
                ..self
            },
            Layer::Cover => Self {
                biome: None,
                woods: None,
                ..self
            },
        }
    }
}

/// Tells that there is another map now, wherever it came from.
#[derive(Event)]
pub struct MapOpened {
    pub size: UVec2,
}

/// Has to be sent after every change to the map, so that the change gets drawn.
#[derive(Message)]
pub struct MapChanged {
    /// Contains every pixel that is different now.
    pub area: URect,
}

/// Shows a map, instead of the one that was there before.
pub fn open(world: &mut World, map: WorldMap) {
    let area = map.area();
    world.insert_resource(map);
    world.write_message(MapChanged { area });
    world.trigger(MapOpened { size: area.size() });
    world.flush();
}

pub struct MapPlugin;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<MapChanged>();
    }
}

/// A `width` x `height` grid of pixels, stored row by row from the north-west corner.
/// It doesn't exist until there is a map to show (see `open`).
///
/// `width` runs west to east and `height` runs north to south. Neither is elevation.
#[derive(Resource)]
pub struct WorldMap {
    width: u32,
    height: u32,
    /// Where land was generated.
    generated: Vec<bool>,
    /// What the user has painted over that.
    paint: Vec<Paint>,
    /// How many pixels are painted in each layer.
    painted: [usize; Layer::ALL.len()],
    /// Goes up whenever another form is painted anywhere.
    forms_version: u64,
    /// What the ground is like where there is land. Its landforms are the generated ones.
    relief: Relief,
    /// In the order in which they were found. Some may be where there can't be any now.
    deposits: Vec<Deposit>,
    /// What the program has cleared of trees on top of that. It isn't a part of the world, so it
    /// doesn't get saved.
    clearings: Vec<Clearing>,
    /// Where nothing grows because of both.
    cleared: Vec<bool>,
    /// What comes of all of these together.
    elevations: Vec<Elevation>,
    /// How far land is from each pixel. `distance.rs` explains the numbers.
    distances: Vec<u16>,
    /// Up to where the distances are known.
    farthest: u16,
    /// Contains every pixel that has become land or water since the distances were measured.
    unmeasured: URect,
    shallows: Shallows,
    /// How wide shallows are around each pixel. `shallows.rs` explains the numbers.
    widths: Vec<u8>,
    /// What the widths were made with. Until there is a use for them, they are all the same.
    widths_seed: Option<u32>,
    /// Up to which distance from land water is shallow, for each width.
    reaches: [u16; 256],
    regions: Arc<RegionMap>,
    /// Which pixels one can see, unless that is all of them. The rest is in mist.
    shown: Option<Vec<bool>>,
    /// From which height on there is snow, in map pixels.
    snow_line: f32,
}

impl WorldMap {
    /// Creates a map that is entirely deep water.
    pub fn new(width: u32, height: u32) -> Self {
        assert!(
            width > 0 && height > 0,
            "the map must be at least 1 x 1 pixels, got {width} x {height}"
        );
        let pixels = width as usize * height as usize;
        Self {
            width,
            height,
            generated: vec![false; pixels],
            paint: vec![Paint::default(); pixels],
            painted: [0; Layer::ALL.len()],
            forms_version: 0,
            relief: Relief::flat(pixels),
            deposits: Vec::new(),
            clearings: Vec::new(),
            cleared: vec![false; pixels],
            elevations: vec![SEA_LEVEL; pixels],
            distances: vec![FAR; pixels],
            farthest: 0,
            unmeasured: URect::EMPTY,
            shallows: Shallows::default(),
            widths: vec![USUAL; pixels],
            widths_seed: None,
            reaches: [0; 256],
            regions: Arc::default(),
            shown: None,
            snow_line: SNOW_LINE * (pixels as f32).sqrt(),
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Width and height together, for working out positions.
    pub fn size(&self) -> Vec2 {
        Vec2::new(self.width as f32, self.height as f32)
    }

    /// Every pixel of the map.
    pub fn area(&self) -> URect {
        URect::new(0, 0, self.width, self.height)
    }

    /// What the pixels in an area are made of, row by row from its north-west corner. The
    /// distances have to be up to date for that. See `measure_distances`.
    pub fn terrain(&self, area: URect) -> impl Iterator<Item = Terrain> {
        (area.min.y..area.max.y).flat_map(move |y| {
            let row = self.index(area.min.x, y)..self.index(area.max.x, y);
            let elevations = &self.elevations[row.clone()];
            let landforms = &self.relief.landforms[row.clone()];
            let fresh = row.clone().map(|index| self.fresh_at(index));
            let paint = &self.paint[row.clone()];
            let near = self.distances[row.clone()]
                .iter()
                .zip(&self.widths[row])
                .map(|(&distance, &width)| distance <= self.reaches[usize::from(width)]);
            let land = elevations.iter().zip(landforms.iter().zip(fresh));
            let pixels = land.zip(paint.iter().zip(near));
            pixels.map(|((&elevation, (landform, fresh)), (paint, is_near))| {
                if is_land(elevation) {
                    if fresh >= SHORE {
                        return Terrain::FreshWater;
                    }
                    return match paint.form.over(*landform) {
                        Landform::Lowland => Terrain::Lowland,
                        Landform::Hills => Terrain::Hills,
                        Landform::Mountains => Terrain::Mountains,
                    };
                }
                match paint.depth {
                    Depth::Shallow => Terrain::ShallowWater,
                    Depth::ByDistance if is_near => Terrain::ShallowWater,
                    Depth::ByDistance | Depth::Deep => Terrain::DeepWater,
                }
            })
        })
    }

    /// How high every pixel is, row by row from the north-west corner.
    pub fn elevations(&self) -> &[Elevation] {
        &self.elevations
    }

    /// How far a pixel is from the shore of a lake or river, as in `Relief::fresh`, unless there
    /// is painted land on top.
    pub fn fresh_at(&self, index: usize) -> u8 {
        let is_covered = self.paint[index].surface == Surface::Land && !self.relief.on_paint[index];
        if is_covered {
            DRY
        } else {
            self.relief.fresh[index]
        }
    }

    /// What land is like on a pixel, or would be like if there were any.
    pub fn landform(&self, index: usize) -> Landform {
        self.paint[index].form.over(self.relief.landforms[index])
    }

    /// What covers the land on a pixel, or would cover it if there were any. Forests only count
    /// where they can be, which isn't in the water.
    pub fn cover_at(&self, index: usize) -> Covering {
        let cover = self.cover_without_deposits(index);
        Covering {
            is_wooded: cover.is_wooded && !self.cleared[index],
            ..cover
        }
    }

    /// What it would be if nothing had been cleared of trees.
    pub fn cover_without_deposits(&self, index: usize) -> Covering {
        let Cover {
            dryness,
            coldness,
            woods,
        } = &self.relief.cover;
        let paint = self.paint[index];
        let (dryness, coldness) = (dryness[index], coldness[index]);
        let (dryness, coldness) = match paint.biome {
            None => (dryness, coldness),
            Some(Biome::Grassland) => (dryness.min(MILD), coldness.min(MILD)),
            Some(Biome::Desert) => (dryness.max(PAINTED_WEATHER), 0),
            Some(Biome::Snow) => (0, coldness.max(PAINTED_WEATHER)),
        };
        // Forests don't turn into deserts, unless that is what the user wants.
        let grows = woods[index] && paint.biome != Some(Biome::Desert);
        Covering {
            dryness,
            coldness,
            is_wooded: paint.woods.unwrap_or(grows)
                && self.is_land(index)
                && self.fresh_at(index) < SHORE,
        }
    }

    /// Whether there is anything but mild grassland on the land in an area.
    pub fn has_cover(&self, area: URect) -> bool {
        (area.min.y..area.max.y).any(|y| {
            let pixels = self.index(area.min.x, y)..self.index(area.max.x, y);
            let cover = &self.relief.cover;
            cover.dryness[pixels.clone()].iter().any(|&it| it > 0)
                || cover.coldness[pixels.clone()].iter().any(|&it| it > 0)
                || cover.woods[pixels.clone()].contains(&true)
                || self.is_painted(Layer::Cover)
                    && self.paint[pixels]
                        .iter()
                        .any(|paint| paint.has(Layer::Cover))
        })
    }

    /// The deposits on the map. When the user paints water over one, it is gone until there is
    /// land again.
    pub fn deposits(&self) -> impl Iterator<Item = &Deposit> {
        self.deposits.iter().filter(|deposit| {
            let index = self.index(deposit.x, deposit.y);
            self.can_hold(deposit.mineral, index)
        })
    }

    /// Whether there could be a deposit of something on a pixel. Only oil is also found below
    /// the sea.
    pub fn can_hold(&self, mineral: Mineral, index: usize) -> bool {
        match self.is_land(index) {
            true => self.fresh_at(index) < SHORE,
            false => mineral == Mineral::Oil,
        }
    }

    /// Whether these are all deposits, even those that are gone for now.
    pub fn has_deposits(&self, deposits: &[Deposit]) -> bool {
        self.deposits == deposits
    }

    /// Replaces all deposits, which have to be on the map. Returns the areas in which trees had
    /// to make room for them, or can grow again.
    pub fn set_deposits(&mut self, deposits: Vec<Deposit>) -> Vec<URect> {
        let before = self.all_clearings();
        self.deposits = deposits;
        self.clear_since(&before)
    }

    /// The places that have been cleared of trees with `set_clearings`.
    pub fn clearings(&self) -> &[Clearing] {
        &self.clearings
    }

    /// Replaces the places where no trees grow, apart from the deposits. Returns the areas in
    /// which this makes a difference.
    pub fn set_clearings(&mut self, clearings: Vec<Clearing>) -> Vec<URect> {
        let before = self.all_clearings();
        self.clearings = clearings;
        self.clear_since(&before)
    }

    fn all_clearings(&self) -> Vec<Clearing> {
        let deposits = self.deposits.iter().map(Deposit::clearing);
        deposits.chain(self.clearings.iter().copied()).collect()
    }

    /// Brings `cleared` up to date, given all clearings that it was made with. Returns the
    /// areas in which there are woods that had to go, or can come back.
    fn clear_since(&mut self, before: &[Clearing]) -> Vec<URect> {
        let after = self.all_clearings();
        let missing_in = |others: &[Clearing]| {
            let others: HashSet<_> = others.iter().map(Clearing::key).collect();
            move |it: &&Clearing| !others.contains(&it.key())
        };
        let gone: Vec<Clearing> = before.iter().filter(missing_in(&after)).copied().collect();
        let new = after.iter().filter(missing_in(before));
        let changed: Vec<URect> = new.chain(&gone).map(|it| it.area(self.area())).collect();

        // Those that stay can be next to the ones that go.
        for (clearings, is_cleared) in [(gone, false), (after, true)] {
            for clearing in clearings {
                self.clear(clearing, is_cleared);
            }
        }
        let has_woods = |area: &URect| {
            (area.min.y..area.max.y).any(|y| {
                let pixels = self.index(area.min.x, y)..self.index(area.max.x, y);
                self.relief.cover.woods[pixels.clone()].contains(&true)
                    || self.paint[pixels]
                        .iter()
                        .any(|paint| paint.woods == Some(true))
            })
        };
        changed.into_iter().filter(has_woods).collect()
    }

    /// Says for all pixels of a clearing whether trees have to stay away from there.
    fn clear(&mut self, clearing: Clearing, is_cleared: bool) {
        let area = clearing.area(self.area());
        for (x, y) in
            (area.min.y..area.max.y).flat_map(|y| (area.min.x..area.max.x).map(move |x| (x, y)))
        {
            if clearing.has(UVec2::new(x, y)) {
                let index = self.index(x, y);
                self.cleared[index] = is_cleared;
            }
        }
    }

    /// The regions that the map is divided into, if there are any. They don't change by
    /// themselves when the map does.
    pub fn regions(&self) -> &Arc<RegionMap> {
        &self.regions
    }

    pub fn region_at(&self, index: usize) -> Option<RegionId> {
        self.regions.ids().get(index).copied()
    }

    pub fn set_regions(&mut self, regions: Arc<RegionMap>) {
        assert!(regions.is_empty() || regions.ids().len() == self.elevations.len());
        self.regions = regions;
    }

    /// Hides everything in mist, except for these pixels. There is nothing but mist around the map
    /// then, and no minimap. This takes a map with regions, because it is drawn along with them.
    pub fn show_only(&mut self, shown: Vec<bool>) {
        assert_eq!(shown.len(), self.regions.ids().len());
        self.shown = Some(shown);
    }

    pub fn has_mist(&self) -> bool {
        self.shown.is_some()
    }

    pub fn is_shown(&self, index: usize) -> bool {
        self.shown.as_ref().is_none_or(|it| it[index])
    }

    /// From which height on there is snow in the mountains, in map pixels.
    pub fn snow_line(&self) -> f32 {
        self.snow_line
    }

    /// Changes that for a map whose land isn't as high as usual for its size.
    pub fn set_snow_line(&mut self, height: f32) {
        self.snow_line = height;
    }

    /// Whether there is land on a pixel, generated or painted. Lakes and rivers are on land.
    pub fn is_land(&self, index: usize) -> bool {
        is_land(self.elevations[index])
    }

    pub fn shallows(&self) -> Shallows {
        self.shallows
    }

    /// Changes where water is shallow. The distances may have to be measured after that.
    pub fn set_shallows(&mut self, shallows: Shallows) {
        self.shallows = shallows;
        self.reaches = shallows.reaches();
        if shallows.variability > 0.0 && self.widths_seed != Some(shallows.seed) {
            self.widths = shallows::widths(self.area().size(), shallows.seed);
            self.widths_seed = Some(shallows.seed);
        }
        let farthest = self.farthest_shallows();
        if farthest > self.farthest {
            // With some room to spare, so that moving a slider doesn't lead here every time.
            self.farthest = farthest.next_power_of_two();
            self.unmeasured = self.area();
        }
    }

    /// How far from land there can be shallow water.
    fn farthest_shallows(&self) -> u16 {
        self.reaches[self.reaches.len() - 1]
    }

    /// Whether the distances have to be measured again.
    pub fn is_unmeasured(&self) -> bool {
        !self.unmeasured.is_empty()
    }

    /// Finds out how far all water is from land now. Returns the area that has every pixel in
    /// it whose depth may be different because of that.
    pub fn measure_distances(&mut self) -> URect {
        let changed = std::mem::replace(&mut self.unmeasured, URect::EMPTY);
        measure(
            &self.elevations,
            is_land,
            self.width,
            changed,
            self.farthest,
            &mut self.distances,
        );
        distance::inflate(changed, self.farthest_shallows().into()).intersect(self.area())
    }

    /// Where a pixel is in the lists.
    pub fn index(&self, x: u32, y: u32) -> usize {
        y as usize * self.width as usize + x as usize
    }

    /// Replaces all generated land and what it is like. Whatever the user has painted stays on
    /// top of it.
    pub fn set_land(&mut self, land: Vec<bool>, relief: Relief) {
        let paint = std::mem::take(&mut self.paint);
        self.set_layers(land, relief, paint);
    }

    /// Replaces what the ground is like. Land stays where it is. Returns the area that has every
    /// pixel in it that is different now.
    pub fn set_relief(&mut self, relief: Relief) -> URect {
        assert_eq!(relief.elevations.len(), self.elevations.len());
        assert_eq!(relief.landforms.len(), self.elevations.len());
        assert_eq!(relief.fresh.len(), self.elevations.len());
        assert_eq!(relief.on_paint.len(), self.elevations.len());
        assert_eq!(relief.cover.dryness.len(), self.elevations.len());
        assert_eq!(relief.cover.coldness.len(), self.elevations.len());
        assert_eq!(relief.cover.woods.len(), self.elevations.len());
        let before = std::mem::replace(&mut self.relief, relief);
        self.combine_layers();
        self.differences(&before)
    }

    /// The area in which the ground or what grows on it isn't what it was before.
    fn differences(&self, before: &Relief) -> URect {
        let after = &self.relief;
        let is_same = |y: u32, columns: Range<u32>| {
            let pixels = || self.index(columns.start, y)..self.index(columns.end, y);
            before.elevations[pixels()] == after.elevations[pixels()]
                && before.landforms[pixels()] == after.landforms[pixels()]
                && before.fresh[pixels()] == after.fresh[pixels()]
                && before.on_paint[pixels()] == after.on_paint[pixels()]
                && before.cover.dryness[pixels()] == after.cover.dryness[pixels()]
                && before.cover.coldness[pixels()] == after.cover.coldness[pixels()]
                && before.cover.woods[pixels()] == after.cover.woods[pixels()]
        };
        let width = self.width;
        let mut rows = (0..self.height).filter(|&y| !is_same(y, 0..width));
        let Some(top) = rows.next() else {
            return URect::EMPTY;
        };
        let bottom = rows.next_back().unwrap_or(top) + 1;
        let (mut left, mut right) = (width, 0);
        for y in top..bottom {
            // Only what is further out than in the rows before matters. Whether there is
            // anything is quick to find out.
            let differs = |x: &u32| !is_same(y, *x..x + 1);
            if !is_same(y, 0..left) {
                left = (0..left).find(differs).unwrap_or(left);
            }
            if !is_same(y, right..width) {
                right = (right..width).rfind(differs).map_or(right, |x| x + 1);
            }
        }
        URect::new(left, top, right, bottom)
    }

    /// Replaces everything that is generated and all paint.
    pub fn set_layers(&mut self, generated: Vec<bool>, relief: Relief, paint: Vec<Paint>) {
        assert_eq!(generated.len(), self.elevations.len());
        assert_eq!(paint.len(), self.elevations.len());
        self.painted =
            Layer::ALL.map(|layer| paint.iter().filter(|paint| paint.has(layer)).count());
        self.forms_version += 1;
        self.generated = generated;
        self.paint = paint;
        self.set_relief(relief);
        self.unmeasured = self.area();
    }

    fn combine_layers(&mut self) {
        let layers = self.generated.iter().zip(&self.paint);
        let pixels = layers.zip(&self.relief.elevations);
        let elevations = self.elevations.iter_mut();
        for (elevation, ((&generated, paint), &height)) in elevations.zip(pixels) {
            *elevation = combine(generated, paint.surface, height);
        }
    }

    /// Where land was generated, pixel by pixel.
    pub fn generated(&self) -> &[bool] {
        &self.generated
    }

    /// What has been painted, pixel by pixel.
    pub fn paint(&self) -> &[Paint] {
        &self.paint
    }

    pub fn paint_at(&self, index: usize) -> Paint {
        self.paint[index]
    }

    /// Paints a single pixel, or removes its paint.
    pub fn set_paint(&mut self, index: usize, paint: Paint) {
        let before = std::mem::replace(&mut self.paint[index], paint);
        for (layer, painted) in Layer::ALL.into_iter().zip(&mut self.painted) {
            *painted = *painted + usize::from(paint.has(layer)) - usize::from(before.has(layer));
        }
        if paint.form != before.form {
            self.forms_version += 1;
        }

        let was_land = self.is_land(index);
        let height = self.relief.elevations[index];
        self.elevations[index] = combine(self.generated[index], paint.surface, height);
        if self.is_land(index) != was_land {
            let width = self.width as usize;
            let pixel = UVec2::new((index % width) as u32, (index / width) as u32);
            self.unmeasured = self.unmeasured.union(URect {
                min: pixel,
                max: pixel + 1,
            });
        }
    }

    /// Is a different number after every change to the forms that are painted.
    pub fn forms_version(&self) -> u64 {
        self.forms_version
    }

    /// Whether there is paint in a layer anywhere.
    pub fn is_painted(&self, layer: Layer) -> bool {
        self.painted[layer as usize] > 0
    }
}

fn is_land(elevation: Elevation) -> bool {
    elevation > SEA_LEVEL
}

/// How high a pixel is. The height only counts if there is land.
fn combine(generated: bool, painted: Surface, height: Elevation) -> Elevation {
    match painted {
        Surface::Land => height.max(LOWEST_LAND),
        Surface::Generated if generated => height.max(LOWEST_LAND),
        Surface::Generated | Surface::Water => SEA_LEVEL,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNPAINTED: Paint = Paint {
        surface: Surface::Generated,
        depth: Depth::ByDistance,
        form: Form::Generated,
        biome: None,
        woods: None,
    };
    const LAND: Paint = Paint {
        surface: Surface::Land,
        ..UNPAINTED
    };
    const WATER: Paint = Paint {
        surface: Surface::Water,
        ..UNPAINTED
    };

    fn set_reach(map: &mut WorldMap, reach: u32) {
        map.set_shallows(Shallows { reach, ..default() });
    }

    fn set_land(map: &mut WorldMap, land: &[bool]) {
        map.set_land(land.to_vec(), Relief::flat(land.len()));
    }

    /// The whole map with a letter for each pixel.
    fn picture(map: &WorldMap) -> String {
        let letters = map.terrain(map.area()).map(|terrain| match terrain {
            Terrain::DeepWater => 'd',
            Terrain::ShallowWater => 's',
            Terrain::Lowland => 'L',
            Terrain::Hills => 'H',
            Terrain::Mountains => 'M',
            Terrain::FreshWater => 'f',
        });
        letters.collect()
    }

    #[test]
    fn a_new_map_is_all_deep_water() {
        let map = WorldMap::new(7, 3);

        assert_eq!((map.width(), map.height()), (7, 3));
        let terrain: Vec<_> = map.terrain(map.area()).collect();
        assert_eq!(terrain, [Terrain::DeepWater; 21]);
    }

    #[test]
    #[should_panic(expected = "at least 1 x 1")]
    fn an_empty_map_is_rejected() {
        WorldMap::new(0, 3);
    }

    #[test]
    fn new_land_is_one_above_the_sea_and_replaces_the_old() {
        let mut map = WorldMap::new(3, 1);
        set_land(&mut map, &[true, false, false]);
        set_land(&mut map, &[false, true, false]);

        assert_eq!(map.elevations, [0, 1, 0]);
        assert_eq!(picture(&map), "dLd");
    }

    #[test]
    fn relief_shows_wherever_there_is_land() {
        let mut map = WorldMap::new(5, 1);
        set_land(&mut map, &[true, true, true, true, false]);
        map.set_relief(Relief {
            elevations: vec![0, 30, 200, 900, 700],
            landforms: vec![
                Landform::Lowland,
                Landform::Lowland,
                Landform::Hills,
                Landform::Mountains,
                Landform::Mountains,
            ],
            ..Relief::flat(5)
        });
        assert_eq!(map.elevations, [1, 30, 200, 900, 0]);
        assert_eq!(picture(&map), "LLHMd");

        // Paint only decides where land is.
        map.set_paint(3, WATER);
        map.set_paint(4, LAND);
        assert_eq!(map.elevations, [1, 30, 200, 0, 700]);
        assert_eq!(picture(&map), "LLHdM");
        map.set_paint(3, UNPAINTED);
        map.set_paint(4, UNPAINTED);
        assert_eq!(picture(&map), "LLHMd");

        // New land has a new relief.
        set_land(&mut map, &[true; 5]);
        assert_eq!(map.elevations, [1; 5]);
        assert_eq!(picture(&map), "LLLLL");
    }

    #[test]
    fn rivers_and_lakes_are_where_land_would_be() {
        let mut map = WorldMap::new(6, 1);
        set_land(&mut map, &[true, true, true, true, false, false]);
        map.set_paint(1, LAND);
        map.set_paint(4, LAND);
        // The pixel at 1 was painted after the water was added, and the one at 4 before.
        map.set_relief(Relief {
            elevations: vec![20; 6],
            fresh: vec![SHORE, 255, SHORE - 1, DRY, SHORE, SHORE],
            on_paint: vec![false, false, false, false, true, false],
            ..Relief::flat(6)
        });
        assert_eq!(picture(&map), "fLLLfd");
        // It has the height of its surface, and is no land.
        assert_eq!(map.elevations, [20, 20, 20, 20, 20, 0]);
        assert!(!Terrain::FreshWater.is_land());

        // Without the paint, the water is back.
        map.set_paint(1, UNPAINTED);
        map.set_paint(4, UNPAINTED);
        assert_eq!(picture(&map), "ffLLdd");
        map.set_paint(0, WATER);
        assert_eq!(picture(&map), "dfLLdd");
    }

    #[test]
    fn paint_hides_what_is_generated_until_it_is_removed() {
        let mut map = WorldMap::new(4, 1);
        set_land(&mut map, &[true, true, false, false]);
        map.set_paint(1, WATER);
        map.set_paint(2, LAND);
        assert_eq!(map.elevations, [1, 0, 1, 0]);
        assert!(map.is_painted(Layer::Surface));

        set_land(&mut map, &[false, true, false, true]);
        assert_eq!(map.elevations, [0, 0, 1, 1]);

        map.set_paint(1, UNPAINTED);
        map.set_paint(2, UNPAINTED);
        assert_eq!(map.elevations, [0, 1, 0, 1]);
        assert!(!map.is_painted(Layer::Surface));
    }

    #[test]
    fn water_is_shallow_up_to_the_distance_from_land() {
        let mut map = WorldMap::new(9, 1);
        set_reach(&mut map, 2);
        map.measure_distances();
        assert_eq!(picture(&map), "ddddddddd");
        map.set_paint(3, LAND);
        assert!(map.is_unmeasured());
        assert_eq!(map.measure_distances(), URect::new(1, 0, 6, 1));
        assert!(!map.is_unmeasured());
        assert_eq!(picture(&map), "dssLssddd");

        // Only a larger reach needs measuring.
        set_reach(&mut map, 4);
        assert_eq!(map.measure_distances(), map.area());
        assert_eq!(picture(&map), "sssLssssd");
        for (reach, expected) in [(0, "dddLddddd"), (3, "sssLsssdd"), (1, "ddsLsdddd")] {
            set_reach(&mut map, reach);
            assert!(!map.is_unmeasured());
            assert_eq!(picture(&map), expected);
        }

        let land = [true, false, false, false, false, false, false, false, true];
        set_land(&mut map, &land);
        map.set_paint(3, UNPAINTED);
        assert_eq!(map.measure_distances(), map.area());
        assert_eq!(picture(&map), "LsdddddsL");
    }

    #[test]
    fn variability_changes_the_reach_from_place_to_place() {
        let mut map = WorldMap::new(400, 300);
        // A straight coast in the south.
        let coast = map.index(0, 299);
        for index in coast..coast + 400 {
            map.set_paint(index, LAND);
        }
        // The number of shallow pixels in each column.
        let reaches = |map: &mut WorldMap, variability, seed| {
            map.set_shallows(Shallows {
                reach: 20,
                variability,
                seed,
            });
            map.measure_distances();
            let columns = (0..400).map(|x| {
                let column = map.terrain(URect::new(x, 0, x + 1, 300));
                column.filter(|&it| it == Terrain::ShallowWater).count()
            });
            columns.collect::<Vec<_>>()
        };

        assert_eq!(reaches(&mut map, 0.0, 1), [20; 400]);
        let varied = reaches(&mut map, 1.0, 1);
        assert!(varied.iter().any(|&reach| reach < 14));
        assert!(varied.iter().any(|&reach| reach > 28));
        assert!(varied.iter().all(|reach| (5..=80).contains(reach)));
        assert_ne!(reaches(&mut map, 1.0, 2), varied);
        assert_eq!(reaches(&mut map, 1.0, 1), varied);
    }

    #[test]
    fn a_painted_depth_counts_more_than_the_distance_but_only_in_water() {
        let mut map = WorldMap::new(6, 1);
        set_reach(&mut map, 2);
        map.measure_distances();
        map.set_paint(0, LAND);
        let with_depth = |depth| Paint { depth, ..UNPAINTED };
        map.set_paint(1, with_depth(Depth::Deep));
        map.set_paint(5, with_depth(Depth::Shallow));
        // Depth doesn't change where land is.
        assert_eq!(map.measure_distances(), URect::new(0, 0, 3, 1));
        assert_eq!(picture(&map), "Ldsdds");
        assert!(map.is_painted(Layer::Depth));

        // Land hides the depth until it is gone again.
        map.set_paint(
            1,
            Paint {
                surface: Surface::Land,
                depth: Depth::Deep,
                ..UNPAINTED
            },
        );
        map.measure_distances();
        assert_eq!(picture(&map), "LLssds");
        let paint = map.paint_at(1).without(Layer::Surface);
        map.set_paint(1, paint);
        map.measure_distances();
        assert_eq!(picture(&map), "Ldsdds");

        for index in [1, 5] {
            map.set_paint(index, UNPAINTED);
        }
        assert_eq!(picture(&map), "Lssddd");
        assert!(!map.is_painted(Layer::Depth));
        assert!(map.is_painted(Layer::Surface));
    }

    #[test]
    fn a_painted_form_counts_more_than_the_generated_one_but_only_on_land() {
        let mut map = WorldMap::new(6, 1);
        set_land(&mut map, &[true, true, true, true, true, false]);
        let landforms = [
            Landform::Lowland,
            Landform::Hills,
            Landform::Mountains,
            Landform::Mountains,
            Landform::Hills,
            Landform::Mountains,
        ];
        let relief = Relief {
            landforms: landforms.to_vec(),
            ..Relief::flat(6)
        };
        map.set_relief(relief);
        assert_eq!(picture(&map), "LHMMHd");

        let version = map.forms_version();
        for (form, expected) in [
            (Form::Lowland, "LLLLLd"),
            (Form::Hills, "HHHHHd"),
            (Form::Mountains, "MMMMMd"),
            // This only leads through mountains.
            (Form::Pass, "LHHHHd"),
        ] {
            for index in 0..6 {
                map.set_paint(index, Paint { form, ..UNPAINTED });
            }
            assert_eq!(picture(&map), expected);
        }
        assert!(map.is_painted(Layer::Form) && !map.is_painted(Layer::Surface));
        assert_ne!(map.forms_version(), version);
        // The generated ones are still there.
        assert_eq!(map.landform(2), Landform::Hills);
        for index in 0..6 {
            map.set_paint(index, UNPAINTED);
        }
        assert_eq!(picture(&map), "LHMMHd");
        assert!(!map.is_painted(Layer::Form));

        // Other paint has nothing to do with it.
        let version = map.forms_version();
        map.set_paint(0, WATER);
        assert_eq!(map.forms_version(), version);
    }

    #[test]
    fn paint_decides_what_covers_the_land() {
        let mut map = WorldMap::new(6, 1);
        set_land(&mut map, &[true, true, true, true, true, false]);
        map.set_relief(Relief {
            fresh: vec![DRY, DRY, DRY, DRY, SHORE, DRY],
            cover: Cover {
                dryness: vec![0, 90, EXTREME, 0, 0, 0],
                coldness: vec![0, 0, 0, EXTREME, 0, 0],
                woods: vec![true, false, false, true, true, true],
            },
            ..Relief::flat(6)
        });
        let biomes = |map: &WorldMap| [0, 1, 2, 3].map(|index| map.cover_at(index).biome());
        let woods = |map: &WorldMap| [0, 1, 2, 3, 4, 5].map(|it| map.cover_at(it).is_wooded);
        let (grassland, desert, snow) = (Biome::Grassland, Biome::Desert, Biome::Snow);
        assert_eq!(biomes(&map), [grassland, grassland, desert, snow]);
        // There are none in lakes and in the sea.
        assert_eq!(woods(&map), [true, false, false, true, false, false]);

        for biome in [grassland, desert, snow] {
            for index in 0..6 {
                let biome = Some(biome);
                map.set_paint(index, Paint { biome, ..UNPAINTED });
            }
            assert_eq!(biomes(&map), [biome; 4]);
            let grows = biome != desert;
            assert_eq!(woods(&map), [grows, false, false, grows, false, false]);
        }
        for wanted in [true, false] {
            for index in 0..6 {
                let paint = Paint {
                    biome: Some(desert),
                    woods: Some(wanted),
                    ..UNPAINTED
                };
                map.set_paint(index, paint);
            }
            let [first, second, third, fourth, rest @ ..] = woods(&map);
            assert_eq!([first, second, third, fourth], [wanted; 4]);
            assert_eq!(rest, [false; 2]);
        }
        assert!(map.is_painted(Layer::Cover) && !map.is_painted(Layer::Form));
        for index in 0..6 {
            map.set_paint(index, map.paint_at(index).without(Layer::Cover));
        }
        assert!(!map.is_painted(Layer::Cover));
        assert_eq!(biomes(&map), [grassland, grassland, desert, snow]);
    }

    #[test]
    fn nothing_grows_on_deposits() {
        let mut map = WorldMap::new(40, 30);
        set_land(&mut map, &[true; 40 * 30]);
        map.set_relief(Relief {
            cover: Cover {
                dryness: vec![0; 40 * 30],
                coldness: vec![0; 40 * 30],
                // Only in the west.
                woods: (0..40 * 30).map(|index| index % 40 < 20).collect(),
            },
            ..Relief::flat(40 * 30)
        });
        let deposit = |x, y| Deposit {
            mineral: Mineral::Iron,
            amount: Amount::Medium,
            x,
            y,
        };
        let trees = |map: &WorldMap| {
            let pixels = 0..40 * 30;
            pixels
                .filter(|&index| map.cover_at(index).is_wooded)
                .count()
        };
        let all = trees(&map);
        let areas = map.set_deposits(vec![deposit(8, 9), deposit(30, 9)]);
        // The one in the open has no trees to clear.
        assert_eq!(areas, [URect::new(5, 6, 12, 13)]);
        assert!(!map.cover_at(map.index(10, 9)).is_wooded);
        assert!(map.cover_without_deposits(map.index(10, 9)).is_wooded);
        let one = all - trees(&map);
        assert!((25..=37).contains(&one));

        // They can overlap, and the trees between them only come back with the last one.
        map.set_deposits(vec![deposit(8, 9), deposit(11, 9)]);
        assert!(all - trees(&map) > one);
        let areas = map.set_deposits(vec![deposit(8, 9)]);
        assert_eq!(areas, [URect::new(8, 6, 15, 13)]);
        assert_eq!(all - trees(&map), one);
        assert!(map.set_deposits(vec![deposit(8, 9)]).is_empty());
        map.set_deposits(Vec::new());
        assert_eq!(trees(&map), all);

        // The program can clear more, also where there are deposits or the map ends.
        let clearing = |x, y| Clearing {
            center: Vec2::new(x, y),
            reach: 2.0,
        };
        let areas = map.set_clearings(vec![clearing(10.0, 10.0), clearing(0.5, 29.5)]);
        assert_eq!(areas, [URect::new(8, 8, 12, 12), URect::new(0, 27, 3, 30)]);
        assert_eq!(all - trees(&map), 12 + 4);
        map.set_deposits(vec![deposit(10, 10)]);
        map.set_clearings(vec![clearing(0.5, 29.5)]);
        assert_eq!(all - trees(&map), one + 4);
        map.set_deposits(Vec::new());
        assert_eq!(all - trees(&map), 4);
        map.set_clearings(Vec::new());
        assert_eq!(trees(&map), all);
    }

    #[test]
    fn deposits_are_gone_while_there_is_water_on_top() {
        let mut map = WorldMap::new(20, 1);
        set_land(&mut map, &[true; 20]);
        let deposits = [Mineral::Stone, Mineral::Oil].map(|mineral| Deposit {
            mineral,
            amount: Amount::Small,
            x: 4,
            y: 0,
        });
        map.set_deposits(deposits.to_vec());
        assert_eq!(map.deposits().count(), 2);
        map.set_paint(4, WATER);
        // Oil can also be below the sea.
        assert_eq!(map.deposits().copied().collect::<Vec<_>>(), deposits[1..]);
        assert!(map.has_deposits(&deposits));
        map.set_paint(4, UNPAINTED);
        assert_eq!(map.deposits().count(), 2);

        // It can't be below lakes and rivers.
        map.set_relief(Relief {
            fresh: vec![SHORE; 20],
            ..Relief::flat(20)
        });
        assert_eq!(map.deposits().count(), 0);
    }

    #[test]
    fn a_new_relief_only_changes_what_is_different() {
        let mut map = WorldMap::new(64, 64);
        set_land(&mut map, &[true; 64 * 64]);
        let relief = |changed: &[(u32, u32)]| {
            let mut relief = Relief::flat(64 * 64);
            for (x, y) in changed {
                relief.elevations[(y * 64 + x) as usize] = 50;
            }
            relief
        };
        assert!(map.set_relief(relief(&[])).is_empty());
        let area = map.set_relief(relief(&[(5, 7), (20, 40)]));
        assert_eq!(area, URect::new(5, 7, 21, 41));
        let area = map.set_relief(relief(&[(5, 7)]));
        assert_eq!(area, URect::new(20, 40, 21, 41));
    }

    #[test]
    fn terrain_can_be_read_from_a_part_of_the_map() {
        let mut map = WorldMap::new(4, 3);
        map.set_paint(map.index(2, 1), LAND);

        let area = URect::new(1, 1, 3, 3);
        let expected = [
            [Terrain::DeepWater, Terrain::Lowland],
            [Terrain::DeepWater, Terrain::DeepWater],
        ];
        assert_eq!(map.terrain(area).collect::<Vec<_>>(), expected.concat());
    }
}
