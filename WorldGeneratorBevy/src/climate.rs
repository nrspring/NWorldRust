//! The climate and the forests that the user wants, and the ones that are on the map.
//! `ground.rs` keeps them in step.
//!
//! They are made for the ground as mountains and rivers leave it, so they come last. They stay
//! as they are when the user paints land or water.

use std::sync::Arc;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    grid::Grid,
    map::{Cover, Region, Relief, WorldMap},
    numbers, runs,
    weather::{self, ClimateSettings, Outcome, Weather},
};

/// The climate that the user wants. Any change to this reaches the map by itself. The user makes
/// changes with `EditGround`.
#[derive(Resource, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Climate {
    pub settings: ClimateSettings,
    /// Whether there should be any. All land is lush grassland otherwise.
    pub added: bool,
}

/// The climate and the forests that are on the map now.
#[derive(Clone, Serialize, Deserialize)]
pub struct Weathered {
    pub settings: ClimateSettings,
    /// It is small enough to keep some older ones around.
    #[serde(with = "crate::shared")]
    cover: Arc<PackedCover>,
}

impl Weathered {
    pub fn new(settings: ClimateSettings, outcome: &Outcome) -> Self {
        Self {
            settings,
            cover: Arc::new(PackedCover::new(outcome)),
        }
    }

    /// Covers the ground with it. Fails if that has another size.
    pub fn apply(&self, relief: &mut Relief, size: UVec2) -> Option<()> {
        relief.cover = self.cover.unpack(size)?;
        Some(())
    }
}

/// A `Cover` in short. The weather only changes slowly from place to place, so it is enough to
/// keep it for the cells of a coarse grid. `numbers.rs` explains the texts, and `runs.rs` the
/// list.
#[derive(Serialize, Deserialize)]
struct PackedCover {
    dryness: String,
    coldness: String,
    woods: Vec<u32>,
}

impl PackedCover {
    fn new(outcome: &Outcome) -> Self {
        let Weather {
            grid,
            dryness,
            coldness,
            ..
        } = &outcome.weather;
        let pack = |bytes: &[u8]| {
            let numbers: Vec<i16> = bytes.iter().map(|&byte| byte.into()).collect();
            numbers::pack(&numbers, grid.width)
        };
        Self {
            dryness: pack(dryness),
            coldness: pack(coldness),
            woods: runs::pack(outcome.woods.iter().copied()),
        }
    }

    fn unpack(&self, size: UVec2) -> Option<Cover> {
        let grid = weather::grid(size);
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

/// What all land is like, as shares of it. Forests can be in all regions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shares {
    pub grassland: f32,
    pub deserts: f32,
    pub snow: f32,
    pub forests: f32,
}

/// Looking at this many pixels is enough to find the shares out, and takes no time.
const SAMPLES: usize = 80_000;

impl Shares {
    /// Returns nothing if there is no land.
    pub fn of(map: &WorldMap) -> Option<Self> {
        let pixels = map.elevations().len();
        // An even step could stay in the same columns all the way down the map.
        let step = (pixels / SAMPLES).max(1) | 1;
        let mut regions = [0_usize; 3];
        let mut forests = 0;
        for index in (0..pixels).step_by(step).filter(|&it| map.is_land(it)) {
            let cover = map.cover_at(index);
            regions[cover.region() as usize] += 1;
            forests += usize::from(cover.is_wooded);
        }
        let all: usize = regions.iter().sum();
        let share = |count: usize| count as f32 / all as f32;
        (all > 0).then(|| Self {
            grassland: share(regions[Region::Grassland as usize]),
            deserts: share(regions[Region::Desert as usize]),
            snow: share(regions[Region::Snow as usize]),
            forests: share(forests),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        history::Direction,
        map::{Covering, Paint, Surface},
        testing::{
            app, create_map, edit_climate as edit, edit_continents, edit_mountains, edit_rivers,
            paint, paint_cover, step,
        },
    };

    const SIZE: UVec2 = UVec2::new(256, 192);

    fn app_with_ground() -> App {
        let mut app = app();
        create_map(&mut app, SIZE);
        edit_continents(&mut app, |continents| continents.added = true);
        edit_mountains(&mut app, None, |mountains| mountains.added = true);
        app
    }

    fn cover(app: &App) -> Vec<Covering> {
        let map = app.world().resource::<WorldMap>();
        let pixels = 0..map.elevations().len();
        pixels.map(|index| map.cover_at(index)).collect()
    }

    fn shares(app: &App) -> Shares {
        Shares::of(app.world().resource()).unwrap()
    }

    #[test]
    fn a_climate_can_be_added_changed_and_undone() {
        let mut app = app_with_ground();
        let mild = cover(&app);
        assert_eq!((shares(&app).grassland, shares(&app).forests), (1.0, 0.0));
        // Without one on the map, sliders are no change to it.
        edit(&mut app, None, |it| it.settings.forests = 0.4);
        assert!(cover(&app) == mild);

        edit(&mut app, None, |it| it.added = true);
        let first = cover(&app);
        let found = shares(&app);
        assert!((found.forests - 0.4).abs() < 0.03, "{found:?}");
        assert!((found.deserts - 0.12).abs() < 0.03 && (found.snow - 0.1).abs() < 0.03);
        edit(&mut app, Entity::from_raw_u32(1), |it| {
            it.settings.forests = 0.1;
        });
        let second = cover(&app);
        assert!(second != first && shares(&app).forests < 0.15);

        step(&mut app, Direction::Undo);
        assert!(cover(&app) == first);
        step(&mut app, Direction::Undo);
        assert!(cover(&app) == mild && !app.world().resource::<Climate>().added);
        step(&mut app, Direction::Redo);
        step(&mut app, Direction::Redo);
        assert!(cover(&app) == second);

        // The one that was there before leaves nothing behind.
        edit(&mut app, None, |it| it.settings.forests = 0.4);
        assert!(cover(&app) == first);
        create_map(&mut app, SIZE);
        assert!(!app.world().resource::<Climate>().added);
        assert!(cover(&app) == vec![Covering::default(); mild.len()]);
    }

    #[test]
    fn new_ground_gets_a_new_climate_and_undoing_brings_back_the_old_one() {
        let mut app = app_with_ground();
        edit(&mut app, None, |it| it.added = true);
        let mut before = vec![cover(&app)];
        edit_mountains(&mut app, None, |mountains| mountains.settings.seed = 999);
        before.push(cover(&app));
        // Forests make room for rivers.
        edit_rivers(&mut app, None, |rivers| rivers.added = true);
        before.push(cover(&app));
        edit_continents(&mut app, |continents| continents.settings.seed = 999);
        before.push(cover(&app));
        assert!(before.windows(2).all(|pair| pair[0] != pair[1]));

        for expected in before.iter().rev().skip(1) {
            step(&mut app, Direction::Undo);
            assert!(cover(&app) == *expected);
        }
        for expected in &before[1..] {
            step(&mut app, Direction::Redo);
            assert!(cover(&app) == *expected);
        }
    }

    #[test]
    fn paint_covers_the_climate_until_it_is_removed() {
        let mut app = app_with_ground();
        edit(&mut app, None, |it| it.added = true);
        let generated = cover(&app);
        let pixels = 0..SIZE.element_product() as usize;
        let desert = |paint| Paint {
            region: Some(Region::Desert),
            ..paint
        };
        paint_cover(&mut app, pixels.clone(), desert);
        assert_eq!((shares(&app).deserts, shares(&app).forests), (1.0, 0.0));
        let with_forest = |paint| Paint {
            woods: Some(true),
            ..paint
        };
        paint_cover(&mut app, pixels.clone(), with_forest);
        assert!(shares(&app).forests > 0.99);

        // Another climate stays below the paint.
        edit(&mut app, None, |it| it.settings.seed += 1);
        assert_eq!(shares(&app).deserts, 1.0);
        for _ in 0..3 {
            step(&mut app, Direction::Undo);
        }
        assert!(cover(&app) == generated);

        // Painted land has the climate of the place that it is in.
        paint(&mut app, pixels, Surface::Land);
        let found = shares(&app);
        assert!(found.snow > 0.02 && found.deserts > 0.02 && found.forests > 0.1);
    }

    #[test]
    fn a_cover_survives_being_packed() {
        let app = {
            let mut app = app_with_ground();
            edit(&mut app, None, |it| it.added = true);
            app
        };
        let work = app.world().resource::<crate::ground::GroundWork>();
        let weathered = work.ground().weathered.as_ref().unwrap();
        let text = serde_json::to_string(weathered).unwrap();
        let read: Weathered = serde_json::from_str(&text).unwrap();
        let pixels = SIZE.element_product() as usize;
        let [mut before, mut after] = [(); 2].map(|()| Relief::flat(pixels));
        weathered.apply(&mut before, SIZE).unwrap();
        read.apply(&mut after, SIZE).unwrap();
        assert!(before.cover.dryness == after.cover.dryness);
        assert!(before.cover.coldness == after.cover.coldness);
        assert!(before.cover.woods == after.cover.woods);
        assert!(read.apply(&mut after, SIZE + 9).is_none());
    }
}
