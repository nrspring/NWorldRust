//! The file that a map is saved in.
//!
//! It is JSON, with the settings as they are called in the program. What the pixels are made
//! of is in lists of numbers, which `runs.rs` explains.

use std::{fs, path::Path};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    generation::{Continents, Grown},
    map::{Depth, MAP_SIDE, Paint, Relief, Surface, WorldMap},
    mountains::{Mountains, Raised},
    rivers::{Laid, Rivers, relief_of},
    runs,
    water::Water,
};

/// The ending of the file name.
pub const EXTENSION: &str = "worldmap";

/// Goes up when older versions of this program would misunderstand the file. Since 2, water can
/// be shallow, since 3, that can vary from place to place, since 4, there are mountains, and
/// since 5, there are lakes and rivers.
const FORMAT: u32 = 5;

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
    painted_land: Vec<u32>,
    painted_water: Vec<u32>,
    // Older files don't have the rest.
    #[serde(default = "Water::all_deep")]
    water: Water,
    #[serde(default)]
    painted_shallow: Vec<u32>,
    #[serde(default)]
    painted_deep: Vec<u32>,
    #[serde(default)]
    mountains: Mountains,
    #[serde(default)]
    raised: Option<Raised>,
    #[serde(default)]
    rivers: Rivers,
    #[serde(default)]
    laid: Option<Laid>,
}

/// The one part of the file that every version has.
#[derive(Deserialize)]
struct Header {
    format: u32,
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
    pub raised: Option<Raised>,
    pub rivers: Rivers,
    pub laid: Option<Laid>,
    /// What the ground is like because of the mountains, lakes and rivers.
    pub relief: Relief,
}

impl PackedMap {
    pub fn new(
        map: &WorldMap,
        continents: &Continents,
        grown: Option<&Grown>,
        water: &Water,
        mountains: &Mountains,
        raised: Option<&Raised>,
        rivers: &Rivers,
        laid: Option<&Laid>,
    ) -> Self {
        let paint = || map.paint().iter();
        Self {
            format: FORMAT,
            width: map.width(),
            height: map.height(),
            continents: continents.clone(),
            grown: grown.cloned(),
            generated_land: runs::pack(map.generated().iter().copied()),
            painted_land: runs::pack(paint().map(|paint| paint.surface == Surface::Land)),
            painted_water: runs::pack(paint().map(|paint| paint.surface == Surface::Water)),
            water: water.clone(),
            painted_shallow: runs::pack(paint().map(|paint| paint.depth == Depth::Shallow)),
            painted_deep: runs::pack(paint().map(|paint| paint.depth == Depth::Deep)),
            mountains: mountains.clone(),
            raised: raised.cloned(),
            rivers: rivers.clone(),
            laid: laid.cloned(),
        }
    }

    /// Fails if the parts don't fit together.
    pub fn unpack(self) -> Option<SavedMap> {
        if !MAP_SIDE.contains(&self.width) || !MAP_SIDE.contains(&self.height) {
            return None;
        }
        let pixels = self.width as usize * self.height as usize;
        let land = runs::unpack(&self.painted_land, pixels)?;
        let water = runs::unpack(&self.painted_water, pixels)?;
        let surfaces = land.iter().zip(&water).map(|pixel| match pixel {
            (true, _) => Surface::Land,
            (_, true) => Surface::Water,
            _ => Surface::Generated,
        });
        let depth = |lengths: &[u32]| match lengths {
            // Comes from an older file.
            [] => Some(vec![false; pixels]),
            _ => runs::unpack(lengths, pixels),
        };
        let shallow = depth(&self.painted_shallow)?;
        let deep = depth(&self.painted_deep)?;
        let depths = shallow.iter().zip(&deep).map(|pixel| match pixel {
            (true, _) => Depth::Shallow,
            (_, true) => Depth::Deep,
            _ => Depth::ByDistance,
        });
        let paint = surfaces
            .zip(depths)
            .map(|(surface, depth)| Paint { surface, depth });
        let size = UVec2::new(self.width, self.height);
        Some(SavedMap {
            size,
            generated: runs::unpack(&self.generated_land, pixels)?,
            paint: paint.collect(),
            continents: self.continents,
            grown: self.grown,
            water: self.water,
            mountains: self.mountains,
            relief: relief_of(self.raised.as_ref(), self.laid.as_ref(), size)?,
            raised: self.raised,
            rivers: self.rivers,
            laid: self.laid,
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
    let header: Header =
        serde_json::from_slice(json).map_err(|_| "This is not a saved map, or it is damaged.")?;
    if header.format > FORMAT {
        return Err("It was saved by a newer version of this program.".into());
    }
    let map: PackedMap = serde_json::from_slice(json).map_err(|_| DAMAGED)?;
    map.unpack().ok_or(DAMAGED.into())
}

const DAMAGED: &str = "The file is damaged.";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{map::Landform, numbers};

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
        assert!(!map.mountains.added && map.raised.is_none());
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
    fn files_that_make_no_sense_are_rejected() {
        assert!(problem(b"").contains("not a saved map"));
        assert!(problem(b"{\"name\": \"something else\"}").contains("not a saved map"));
        assert!(problem(b"{\"format\": 99}").contains("newer"));
        let cut_off = json(|_| {});
        assert!(problem(&cut_off[..cut_off.len() - 20]).contains("damaged"));

        let damaged: [fn(&mut serde_json::Value); 5] = [
            |file| file["width"] = 0.into(),
            |file| file["height"] = 4_000_000_000_u32.into(),
            |file| file["generated_land"] = vec![6399].into(),
            |file| file["painted_land"] = vec![4_000_000_000_u32; 9].into(),
            |file| file["painted_deep"] = vec![12].into(),
        ];
        for damage in damaged {
            assert_eq!(problem(&json(damage)), DAMAGED);
        }
    }
}
