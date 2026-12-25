//! The parts of a map in short, as they are in a file. `numbers.rs` explains the texts, and
//! `runs.rs` the lists.
//!
//! Unpacking always fails if something belongs to a map of another size.

use bevy::math::UVec2;
use serde::{Deserialize, Serialize};

use crate::{
    grid::Grid,
    map::{Biome, Cover, Depth, Elevation, Form, Landform, Paint, Relief, Surface},
    numbers, runs,
};

/// What is painted on a map.
#[derive(Serialize, Deserialize)]
pub struct PackedPaint {
    painted_land: Vec<u32>,
    painted_water: Vec<u32>,
    // Older files don't have the rest.
    #[serde(default)]
    painted_shallow: Vec<u32>,
    #[serde(default)]
    painted_deep: Vec<u32>,
    #[serde(default)]
    painted_lowlands: Vec<u32>,
    #[serde(default)]
    painted_hills: Vec<u32>,
    #[serde(default)]
    painted_mountains: Vec<u32>,
    #[serde(default)]
    painted_passes: Vec<u32>,
    #[serde(default)]
    painted_grassland: Vec<u32>,
    #[serde(default)]
    painted_deserts: Vec<u32>,
    #[serde(default)]
    painted_snow: Vec<u32>,
    #[serde(default)]
    painted_forests: Vec<u32>,
    #[serde(default)]
    painted_clearings: Vec<u32>,
}

impl PackedPaint {
    pub fn new(paint: &[Paint]) -> Self {
        let paint = || paint.iter();
        let painted_as = |form| runs::pack(paint().map(|paint| paint.form == form));
        let covered_as = |biome| runs::pack(paint().map(|paint| paint.biome == Some(biome)));
        let wooded_as = |is_there| runs::pack(paint().map(|paint| paint.woods == Some(is_there)));
        Self {
            painted_land: runs::pack(paint().map(|paint| paint.surface == Surface::Land)),
            painted_water: runs::pack(paint().map(|paint| paint.surface == Surface::Water)),
            painted_shallow: runs::pack(paint().map(|paint| paint.depth == Depth::Shallow)),
            painted_deep: runs::pack(paint().map(|paint| paint.depth == Depth::Deep)),
            painted_lowlands: painted_as(Form::Lowland),
            painted_hills: painted_as(Form::Hills),
            painted_mountains: painted_as(Form::Mountains),
            painted_passes: painted_as(Form::Pass),
            painted_grassland: covered_as(Biome::Grassland),
            painted_deserts: covered_as(Biome::Desert),
            painted_snow: covered_as(Biome::Snow),
            painted_forests: wooded_as(true),
            painted_clearings: wooded_as(false),
        }
    }

    pub fn unpack(&self, pixels: usize) -> Option<Vec<Paint>> {
        type Change<'a> = &'a dyn Fn(&mut Paint);

        let mut paint = vec![Paint::default(); pixels];
        let mut apply = |lengths: &[u32], change: Change| {
            let is_painted = runs::unpack(lengths, pixels)?;
            let targets = paint.iter_mut().zip(is_painted);
            for (target, _) in targets.filter(|(_, is_painted)| *is_painted) {
                change(target);
            }
            Some(())
        };
        apply(&self.painted_water, &|it| it.surface = Surface::Water)?;
        apply(&self.painted_land, &|it| it.surface = Surface::Land)?;

        let layers: [(&[u32], Change); 11] = [
            (&self.painted_deep, &|it| it.depth = Depth::Deep),
            (&self.painted_shallow, &|it| it.depth = Depth::Shallow),
            (&self.painted_lowlands, &|it| it.form = Form::Lowland),
            (&self.painted_hills, &|it| it.form = Form::Hills),
            (&self.painted_mountains, &|it| it.form = Form::Mountains),
            (&self.painted_passes, &|it| it.form = Form::Pass),
            (&self.painted_grassland, &|it| {
                it.biome = Some(Biome::Grassland)
            }),
            (&self.painted_deserts, &|it| it.biome = Some(Biome::Desert)),
            (&self.painted_snow, &|it| it.biome = Some(Biome::Snow)),
            (&self.painted_forests, &|it| it.woods = Some(true)),
            (&self.painted_clearings, &|it| it.woods = Some(false)),
        ];
        // An empty one comes from an older file.
        for (lengths, change) in layers
            .into_iter()
            .filter(|(lengths, _)| !lengths.is_empty())
        {
            apply(lengths, change)?;
        }
        Some(paint)
    }
}

/// The ground in the layers that it is made of, each on top of the ones before. Any of them can
/// be missing, and flat grassland has none.
#[derive(Default)]
pub struct PackedGround<'a> {
    pub mountains: Option<&'a PackedMountains>,
    /// By how much painted lowlands, hills and mountains change the elevations.
    pub forms: Option<&'a str>,
    pub rivers: Option<&'a PackedRivers>,
    pub cover: Option<&'a PackedCover>,
}

impl PackedGround<'_> {
    pub fn unpack(&self, size: UVec2) -> Option<Relief> {
        let mut relief = match self.mountains {
            Some(mountains) => mountains.unpack(size)?,
            None => Relief::flat(size.element_product() as usize),
        };
        if let Some(forms) = self.forms {
            numbers::apply_changes(forms, &mut relief.elevations, size.x as usize)?;
        }
        if let Some(rivers) = self.rivers {
            rivers.apply(&mut relief, size)?;
        }
        if let Some(cover) = self.cover {
            relief.cover = cover.unpack(size)?;
        }
        Some(relief)
    }
}

/// How high the ground is, and where hills and mountains are.
#[derive(Serialize, Deserialize)]
pub struct PackedMountains {
    elevations: String,
    hills: Vec<u32>,
    mountains: Vec<u32>,
}

impl PackedMountains {
    pub fn new(relief: &Relief, width: u32) -> Self {
        let pixels_with = |wanted| {
            let landforms = relief.landforms.iter();
            runs::pack(landforms.map(|&landform| landform == wanted))
        };
        Self {
            elevations: numbers::pack(&relief.elevations, width as usize),
            hills: pixels_with(Landform::Hills),
            mountains: pixels_with(Landform::Mountains),
        }
    }

    fn unpack(&self, size: UVec2) -> Option<Relief> {
        let pixels = size.element_product() as usize;
        let hills = runs::unpack(&self.hills, pixels)?;
        let mountains = runs::unpack(&self.mountains, pixels)?;
        let landforms = hills.iter().zip(&mountains).map(|pixel| match pixel {
            (_, true) => Landform::Mountains,
            (true, _) => Landform::Hills,
            _ => Landform::Lowland,
        });
        Some(Relief {
            elevations: numbers::unpack(&self.elevations, size.x as usize, pixels)?,
            landforms: landforms.collect(),
            ..Relief::flat(pixels)
        })
    }
}

/// What lakes and rivers change about the ground.
#[derive(Serialize, Deserialize)]
pub struct PackedRivers {
    /// How much higher the ground is now.
    elevations: String,
    fresh: String,
    on_paint: Vec<u32>,
}

impl PackedRivers {
    /// `before` is how high the ground was without them.
    pub fn new(before: &[Elevation], after: &Relief, width: u32) -> Self {
        let width = width as usize;
        let fresh: Vec<i16> = after.fresh.iter().map(|&it| it.into()).collect();
        Self {
            elevations: numbers::pack_changes(before, &after.elevations, width),
            fresh: numbers::pack(&fresh, width),
            on_paint: runs::pack(after.on_paint.iter().copied()),
        }
    }

    fn apply(&self, relief: &mut Relief, size: UVec2) -> Option<()> {
        let pixels = size.element_product() as usize;
        let width = size.x as usize;
        numbers::apply_changes(&self.elevations, &mut relief.elevations, width)?;
        let fresh = numbers::unpack(&self.fresh, width, pixels)?;
        relief.fresh = fresh
            .into_iter()
            .map(|it| u8::try_from(it).ok())
            .collect::<Option<_>>()?;
        relief.on_paint = runs::unpack(&self.on_paint, pixels)?;
        Some(())
    }
}

/// A `Cover` in short. The weather only changes slowly from place to place, so it is enough to
/// keep it for the cells of a coarse grid.
#[derive(Serialize, Deserialize)]
pub struct PackedCover {
    dryness: String,
    coldness: String,
    woods: Vec<u32>,
}

/// How wide the cells for the weather can be, in units.
const WEATHER_CELL: f32 = 2.5;

/// The grid that says what the weather is like on a map.
pub fn weather_grid(map: UVec2) -> Grid {
    Grid::with_cells(map, WEATHER_CELL)
}

impl PackedCover {
    /// The weather is for the cells of `weather_grid`, and the woods are for all pixels.
    pub fn new(grid: &Grid, dryness: &[u8], coldness: &[u8], woods: &[bool]) -> Self {
        let pack = |bytes: &[u8]| {
            let numbers: Vec<i16> = bytes.iter().map(|&byte| byte.into()).collect();
            numbers::pack(&numbers, grid.width)
        };
        Self {
            dryness: pack(dryness),
            coldness: pack(coldness),
            woods: runs::pack(woods.iter().copied()),
        }
    }

    pub fn unpack(&self, size: UVec2) -> Option<Cover> {
        let grid = weather_grid(size);
        let pixels = Grid::over(size, 1);
        let unpack = |text: &str| {
            let numbers = numbers::unpack(text, grid.width, grid.len())?;
            let bytes = numbers.into_iter().map(|number| u8::try_from(number).ok());
            let values: Vec<f32> = bytes
                .map(|byte| byte.map(f32::from))
                .collect::<Option<_>>()?;
            Some(pixels.fill(|index| grid.sample(&values, pixels.center(index)).round() as u8))
        };
        Some(Cover {
            dryness: unpack(&self.dryness)?,
            coldness: unpack(&self.coldness)?,
            woods: runs::unpack(&self.woods, pixels.len())?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: UVec2 = UVec2::new(70, 90);
    const PIXELS: usize = 70 * 90;

    #[test]
    fn paint_survives_being_packed() {
        let mut paint = vec![Paint::default(); PIXELS];
        paint[3].surface = Surface::Land;
        paint[4].surface = Surface::Water;
        paint[5].depth = Depth::Shallow;
        paint[600].depth = Depth::Deep;
        paint[7] = Paint {
            form: Form::Pass,
            biome: Some(Biome::Snow),
            woods: Some(false),
            ..paint[3]
        };
        paint[PIXELS - 1].woods = Some(true);
        let packed = PackedPaint::new(&paint);
        assert!(packed.unpack(PIXELS).unwrap() == paint);
        assert!(packed.unpack(PIXELS + 1).is_none());
    }

    #[test]
    fn ground_survives_being_packed() {
        let [mut dry, mut wet] = [(); 2].map(|()| {
            let mut relief = Relief::flat(PIXELS);
            relief.elevations[100] = 70;
            relief.landforms[100] = Landform::Mountains;
            relief.landforms[101] = Landform::Hills;
            relief
        });
        dry.elevations[200] = 3;
        wet.elevations[200] = -4;
        wet.fresh[200] = 200;
        wet.on_paint[200] = true;

        let mountains = PackedMountains::new(&dry, SIZE.x);
        let rivers = PackedRivers::new(&dry.elevations, &wet, SIZE.x);
        let unpack = |rivers, size| {
            let ground = PackedGround {
                mountains: Some(&mountains),
                rivers,
                ..Default::default()
            };
            ground.unpack(size)
        };
        for (rivers, expected) in [(None, &dry), (Some(&rivers), &wet)] {
            let relief = unpack(rivers, SIZE).unwrap();
            assert!(relief.elevations == expected.elevations);
            assert!(relief.landforms == expected.landforms);
            assert!(relief.fresh == expected.fresh && relief.on_paint == expected.on_paint);
        }
        assert!(unpack(None, SIZE + 1).is_none());
    }
}
