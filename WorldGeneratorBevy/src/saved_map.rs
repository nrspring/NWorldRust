//! The file that a map is saved in.
//!
//! It is JSON, with the settings as they are called in the program. What the pixels are made
//! of is in lists of numbers and in texts, which `packed.rs` in the library explains. Programs
//! that only show the map read it with the library, which skips the settings.

use std::{fs, path::Path};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use world_view_bevy::{
    map::{Paint, Relief, WorldMap},
    packed::PackedPaint,
    runs,
    saved_map::{DAMAGED, FORMAT, are_on_map, check_format, check_size},
};

use crate::{
    climate::{Climate, Weathered},
    deposits::{Deposits, Placed},
    generation::{Continents, Grown},
    ground::{Ground, PastGround},
    mountains::{Molded, Mountains, Raised},
    regions::{Divided, PackedRegions, Regions},
    rivers::{Laid, Rivers},
    water::Water,
};

/// A map as it is in a file. It takes up little space, so maps are also kept this way when
/// they aren't on the screen.
#[derive(Serialize, Deserialize)]
pub struct PackedMap {
    format: u32,
    width: u32,
    height: u32,
    continents: Continents,
    grown: Option<Grown>,
    generated_land: Vec<u32>,
    #[serde(flatten)]
    paint: PackedPaint,
    // Older files don't have the rest.
    #[serde(default = "Water::all_deep")]
    water: Water,
    #[serde(default)]
    mountains: Mountains,
    #[serde(default)]
    raised: Option<Raised>,
    #[serde(default)]
    rivers: Rivers,
    #[serde(default)]
    laid: Option<Laid>,
    #[serde(default)]
    molded: Option<Molded>,
    #[serde(default)]
    climate: Climate,
    #[serde(default)]
    weathered: Option<Weathered>,
    #[serde(default)]
    deposits: Deposits,
    /// The ones that were found with these settings.
    #[serde(default)]
    placed: Option<Placed>,
    #[serde(default)]
    regions: Regions,
    /// The ones that the map was divided into with these settings.
    #[serde(default)]
    divided: Option<PackedRegions>,
    /// Whether the ground doesn't have everything yet that is painted.
    #[serde(default)]
    is_unfinished: bool,
}

/// Everything there is to know about a map.
pub struct SavedMap {
    pub size: UVec2,
    /// Where land was generated.
    pub generated: Vec<bool>,
    pub paint: Vec<Paint>,
    pub continents: Continents,
    pub grown: Option<Grown>,
    pub water: Water,
    pub mountains: Mountains,
    pub rivers: Rivers,
    pub climate: Climate,
    pub deposits: Deposits,
    pub ground: PastGround,
    /// The same in full.
    pub relief: Relief,
    pub regions: Regions,
    pub divided: Option<Divided>,
}

impl PackedMap {
    pub fn new(
        map: &WorldMap,
        continents: &Continents,
        grown: Option<&Grown>,
        water: &Water,
        (mountains, rivers, climate, deposits): (&Mountains, &Rivers, &Climate, &Deposits),
        ground: PastGround,
        (regions, divided): (&Regions, Option<&Divided>),
    ) -> Self {
        let PastGround {
            ground, is_molded, ..
        } = ground;
        Self {
            format: FORMAT,
            width: map.width(),
            height: map.height(),
            continents: continents.clone(),
            grown: grown.cloned(),
            generated_land: runs::pack(map.generated().iter().copied()),
            paint: PackedPaint::new(map.paint()),
            water: water.clone(),
            mountains: mountains.clone(),
            raised: ground.raised,
            rivers: rivers.clone(),
            laid: ground.laid,
            molded: ground.molded,
            climate: climate.clone(),
            weathered: ground.weathered,
            deposits: deposits.clone(),
            placed: ground.placed,
            regions: regions.clone(),
            divided: divided.map(|divided| PackedRegions::new(divided, map.width())),
            is_unfinished: !is_molded,
        }
    }

    /// Fails if the parts don't fit together.
    pub fn unpack(self) -> Option<SavedMap> {
        let size = check_size(self.width, self.height)?;
        let pixels = size.element_product() as usize;
        let found = self.placed.iter().flat_map(|placed| placed.deposits.iter());
        if !are_on_map(size, &self.deposits.by_hand, found) {
            return None;
        }
        let divided = match self.divided {
            Some(divided) => Some(divided.unpack(size)?),
            None => None,
        };
        let ground = Ground {
            raised: self.raised,
            molded: self.molded,
            laid: self.laid,
            weathered: self.weathered,
            placed: self.placed,
        };
        Some(SavedMap {
            size,
            generated: runs::unpack(&self.generated_land, pixels)?,
            paint: self.paint.unpack(pixels)?,
            continents: self.continents,
            grown: self.grown,
            water: self.water,
            mountains: self.mountains,
            relief: ground.relief(size)?,
            rivers: self.rivers,
            climate: self.climate,
            deposits: self.deposits,
            regions: self.regions,
            divided,
            ground: PastGround {
                ground,
                is_molded: !self.is_unfinished,
                version: 0,
            },
        })
    }
}

/// Saves a map. If that fails, a file that was there before is left as it was.
pub fn write(path: &Path, map: &PackedMap) -> Result<(), String> {
    let json = serde_json::to_string(map).map_err(|error| error.to_string())?;

    // The old file is only replaced once the new one is complete.
    let unfinished = path.with_added_extension("tmp");
    fs::write(&unfinished, json)
        .and_then(|()| fs::rename(&unfinished, path))
        .map_err(|error| {
            // There is nothing more to do if this fails too.
            _ = fs::remove_file(&unfinished);
            error.to_string()
        })
}

pub fn read(path: &Path) -> Result<SavedMap, String> {
    let json = fs::read(path).map_err(|error| error.to_string())?;
    parse(&json)
}

fn parse(json: &[u8]) -> Result<SavedMap, String> {
    check_format(json)?;
    let map: PackedMap = serde_json::from_slice(json).map_err(|_| DAMAGED)?;
    map.unpack().ok_or(DAMAGED.into())
}

#[cfg(test)]
mod tests {
    use world_view_bevy::{
        deeds::Deed,
        map::{Depth, Form, Landform, Surface},
        numbers,
        packed::weather_grid,
    };

    use super::*;
    use crate::prospect::Each;

    fn json(change: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
        let mut file = serde_json::json!({
            "format": 1,
            "width": 64,
            "height": 100,
            "continents": { "settings": { "seed": 7 }, "added": true },
            "grown": null,
            "generated_land": [0, 6400],
            "painted_land": [6400],
            "painted_water": [1000, 5400],
        });
        change(&mut file);
        file.to_string().into_bytes()
    }

    fn problem(json: &[u8]) -> String {
        parse(json).err().expect("the file should be rejected")
    }

    #[test]
    fn settings_that_a_file_does_not_know_yet_get_their_usual_value() {
        let map = parse(&json(|_| {})).ok().unwrap();
        assert_eq!(map.size, UVec2::new(64, 100));
        let surfaces = [map.paint[999].surface, map.paint[1000].surface];
        assert_eq!(surfaces, [Surface::Generated, Surface::Water]);

        let usual = Continents::default().settings;
        assert_eq!(map.continents.settings.seed, 7);
        assert_eq!(map.continents.settings.count, usual.count);
    }

    #[test]
    fn older_maps_only_have_deep_water() {
        let map = parse(&json(|_| {})).ok().unwrap();
        assert_eq!(map.water, Water::all_deep());
        let is_unpainted = |paint: &Paint| paint.depth == Depth::ByDistance;
        assert!(map.paint.iter().all(is_unpainted));
    }

    #[test]
    fn older_shallows_are_the_same_everywhere() {
        let older = json(|file| {
            file["format"] = 2.into();
            file["water"] = serde_json::json!({ "shallow_reach": 53 });
        });
        let water = parse(&older).ok().unwrap().water;
        assert_eq!((water.shallow_reach, water.shallow_variability), (53, 0.0));
    }

    #[test]
    fn older_maps_are_flat() {
        let map = parse(&json(|file| file["format"] = 3.into())).ok().unwrap();
        assert!(!map.mountains.added && map.ground.ground.raised.is_none());
        assert_eq!(map.relief.elevations, [0; 6400]);
    }

    #[test]
    fn mountains_have_to_fit_the_map() {
        let with_mountains = |elevations: &[i16]| {
            json(|file| {
                file["format"] = 4.into();
                file["mountains"] = serde_json::json!({ "settings": {}, "added": true });
                file["raised"] = serde_json::json!({
                    "settings": { "seed": 5 },
                    "continents": null,
                    "facts": { "lowlands": 1.0, "hills": 0.0, "mountains": 0.0, "passes": 0 },
                    "relief": {
                        "elevations": numbers::pack(elevations, 64),
                        "hills": [6400],
                        "mountains": [6300, 100],
                    },
                });
            })
        };
        let map = parse(&with_mountains(&[70; 6400])).ok().unwrap();
        assert!(map.mountains.added);
        assert_eq!(map.relief.elevations, [70; 6400]);
        assert_eq!(map.relief.landforms[6300], Landform::Mountains);
        assert_eq!(problem(&with_mountains(&[70; 6399])), DAMAGED);
    }

    #[test]
    fn older_rivers_were_all_generated() {
        let relief = Relief::flat(6400);
        let older = json(|file| {
            file["format"] = 5.into();
            file["rivers"] = serde_json::json!({ "settings": { "seed": 5 }, "added": true });
            file["laid"] = serde_json::json!({
                "settings": { "seed": 5 },
                "raised": null,
                "facts": { "rivers": 3, "tributaries": 1, "lakes": 0 },
                "changes": {
                    "elevations": numbers::pack(&relief.elevations, 64),
                    "fresh": numbers::pack(&relief.elevations, 64),
                    "on_paint": [6400],
                },
            });
        });
        let map = parse(&older).ok().unwrap();
        // There is nothing that has to be made again.
        assert!(map.ground.is_molded && map.ground.ground.laid.unwrap().fits(&map.rivers));
        assert!(map.paint.iter().all(|paint| paint.form == Form::Generated));
    }

    #[test]
    fn older_maps_have_no_climate() {
        let map = parse(&json(|file| file["format"] = 6.into())).ok().unwrap();
        assert!(!map.climate.added && map.ground.ground.weathered.is_none());
        assert!(map.relief.cover.woods.iter().all(|is_wooded| !is_wooded));
        let is_unpainted = |paint: &Paint| paint.biome.is_none() && paint.woods.is_none();
        assert!(map.paint.iter().all(is_unpainted));
    }

    #[test]
    fn a_climate_has_to_fit_the_map() {
        let grid = weather_grid(UVec2::new(64, 100));
        let with_climate = |dryness: i16, woods: &[u32]| {
            json(|file| {
                let weather = |byte| numbers::pack(&vec![byte; grid.len()], grid.width);
                file["format"] = 7.into();
                file["climate"] = serde_json::json!({ "settings": {}, "added": true });
                file["weathered"] = serde_json::json!({
                    "settings": { "seed": 5 },
                    "cover": {
                        "dryness": weather(dryness),
                        "coldness": weather(0),
                        "woods": woods,
                    },
                });
            })
        };
        let map = parse(&with_climate(200, &[6300, 100])).ok().unwrap();
        assert!(map.climate.added);
        assert_eq!(map.relief.cover.dryness, [200; 6400]);
        let woods = &map.relief.cover.woods;
        assert_eq!((woods[6299], woods[6300]), (false, true));
        assert_eq!(problem(&with_climate(256, &[6400])), DAMAGED);
        assert_eq!(problem(&with_climate(-1, &[6400])), DAMAGED);
        assert_eq!(problem(&with_climate(200, &[6399])), DAMAGED);
    }

    #[test]
    fn deposits_have_to_be_on_the_map() {
        let older = parse(&json(|file| file["format"] = 7.into())).ok().unwrap();
        assert_eq!(older.deposits, Deposits::default());
        assert!(older.ground.ground.placed.is_none());

        let with_deposits = |found: [u32; 2], removed: [u32; 2]| {
            json(|file| {
                file["format"] = 8.into();
                file["deposits"] = serde_json::json!({
                    "settings": { "seed": 5, "richness": 0.8 },
                    "added": true,
                    "by_hand": [{ "Remove": { "x": removed[0], "y": removed[1] } }],
                });
                file["placed"] = serde_json::json!({
                    "settings": { "seed": 5, "richness": 0.8 },
                    "deposits": [
                        { "mineral": "Oil", "amount": "Small", "x": found[0], "y": found[1] },
                    ],
                });
            })
        };
        let map = parse(&with_deposits([63, 99], [0, 0])).ok().unwrap();
        assert_eq!(map.deposits.by_hand, [Deed::Remove { x: 0, y: 0 }]);
        let placed = map.ground.ground.placed.unwrap();
        // They don't have to be found again.
        assert_eq!(placed.settings, map.deposits.settings);
        assert_eq!(placed.settings.richness, Each::all(0.8));
        assert_eq!((placed.deposits[0].x, placed.deposits[0].y), (63, 99));
        assert_eq!(problem(&with_deposits([64, 99], [0, 0])), DAMAGED);
        assert_eq!(problem(&with_deposits([63, 99], [0, 100])), DAMAGED);
    }

    #[test]
    fn regions_have_to_fit_the_map() {
        let older = parse(&json(|file| file["format"] = 9.into())).ok().unwrap();
        assert!(older.regions == Regions::default() && older.divided.is_none());

        let with_regions = |regions: &[i16]| {
            json(|file| {
                file["format"] = 10.into();
                file["regions"] = serde_json::json!({ "settings": {}, "added": true });
                file["divided"] = serde_json::json!({
                    "settings": { "seed": 5 },
                    "made_for": 77,
                    "regions": numbers::pack(regions, 64),
                });
            })
        };
        // The two highest bits are for the kind of region.
        let mut regions = [1; 6400];
        regions[6399] = 2 - (1 << 14);
        let map = parse(&with_regions(&regions)).ok().unwrap();
        assert!(map.regions.added && map.divided.is_some());
        assert_eq!(problem(&with_regions(&regions[1..])), DAMAGED);
        // There is no region with the number 0.
        regions[6399] = 0;
        assert_eq!(problem(&with_regions(&regions)), DAMAGED);
    }

    #[test]
    fn files_that_make_no_sense_are_rejected() {
        assert!(problem(b"").contains("not a saved map"));
        assert!(problem(b"{\"name\": \"something else\"}").contains("not a saved map"));
        assert!(problem(b"{\"format\": 99}").contains("newer"));
        let cut_off = json(|_| {});
        assert!(problem(&cut_off[..cut_off.len() - 20]).contains("damaged"));

        let damaged: [fn(&mut serde_json::Value); 8] = [
            |file| file["width"] = 0.into(),
            |file| file["height"] = 4_000_000_000_u32.into(),
            |file| file["generated_land"] = vec![6399].into(),
            |file| file["painted_land"] = vec![4_000_000_000_u32; 9].into(),
            |file| file["painted_deep"] = vec![12].into(),
            |file| file["painted_passes"] = vec![6401].into(),
            |file| file["painted_snow"] = vec![1].into(),
            |file| file["painted_forests"] = vec![6401].into(),
        ];
        for damage in damaged {
            assert_eq!(problem(&json(damage)), DAMAGED);
        }
    }
}
