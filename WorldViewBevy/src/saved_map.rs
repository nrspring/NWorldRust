//! Reads the file that a map is saved in.
//!
//! It is JSON, and the World Generator writes it. Next to the map, it has all settings that the
//! map was made with. Only the generator can do anything with those, so they are skipped here.
//! The generator reads the same file in full, with the same parts from `packed.rs`.

use std::{fs, path::Path, sync::Arc};

use bevy::math::UVec2;
use serde::Deserialize;

use crate::{
    deeds::{self, Deed},
    map::{Deposit, MAP_SIDE, WorldMap},
    packed::{PackedCover, PackedGround, PackedMountains, PackedPaint, PackedRivers},
    region::RegionMap,
    runs,
    shallows::Shallows,
};

/// The ending of the file name.
pub const EXTENSION: &str = "worldmap";

/// Goes up when older programs would misunderstand the file. Since 2, water can be shallow, since
/// 3, that can vary from place to place, since 4, there are mountains, since 5, there are lakes and
/// rivers, since 6, all of these can also be made by hand, since 7, there are a climate and
/// forests, since 8, there are deposits, since 9, each mineral has all settings for itself, and
/// since 10, there are regions.
pub const FORMAT: u32 = 10;

pub const DAMAGED: &str = "The file is damaged.";

/// The one part of the file that every version has.
#[derive(Deserialize)]
struct Header {
    format: u32,
}

/// The parts of the file that say what the map is like. Older files don't have all of them.
#[derive(Deserialize)]
struct SavedMap {
    width: u32,
    height: u32,
    generated_land: Vec<u32>,
    #[serde(flatten)]
    paint: PackedPaint,
    grown: Option<Grown>,
    #[serde(default)]
    water: Water,
    raised: Option<Raised>,
    molded: Option<Molded>,
    laid: Option<Laid>,
    weathered: Option<Weathered>,
    #[serde(default)]
    deposits: Deposits,
    placed: Option<Placed>,
    divided: Option<Divided>,
}

/// The continents.
#[derive(Deserialize)]
struct Grown {
    settings: Seed,
}

/// The seed also decides where shallows are wide and where they are narrow.
#[derive(Deserialize)]
struct Seed {
    seed: u32,
}

/// Without this, all water is deep.
#[derive(Default, Deserialize)]
struct Water {
    shallow_reach: u32,
    #[serde(default)]
    shallow_variability: f32,
}

#[derive(Deserialize)]
struct Raised {
    relief: PackedMountains,
}

/// The ground below painted lowlands, hills and mountains.
#[derive(Deserialize)]
struct Molded {
    elevations: String,
}

#[derive(Deserialize)]
struct Laid {
    changes: PackedRivers,
}

#[derive(Deserialize)]
struct Weathered {
    cover: PackedCover,
}

#[derive(Default, Deserialize)]
struct Deposits {
    by_hand: Vec<Deed>,
}

/// The deposits that nobody placed by hand.
#[derive(Deserialize)]
struct Placed {
    deposits: Vec<Deposit>,
}

#[derive(Deserialize)]
struct Divided {
    regions: String,
}

/// What a map is called: the name of its file without the ending.
pub fn name_of(path: &Path) -> String {
    let name = path.file_stem().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// Fails with a sentence that says why. This takes a moment for a large map.
pub fn read(path: &Path) -> Result<WorldMap, String> {
    let json = fs::read(path).map_err(|error| error.to_string())?;
    parse(&json)
}

fn parse(json: &[u8]) -> Result<WorldMap, String> {
    check_format(json)?;
    let map: SavedMap = serde_json::from_slice(json).map_err(|_| DAMAGED)?;
    map.unpack().ok_or(DAMAGED.into())
}

/// Finds out whether this is a saved map at all, and one that isn't newer than this program.
pub fn check_format(json: &[u8]) -> Result<(), String> {
    let header: Header =
        serde_json::from_slice(json).map_err(|_| "This is not a saved map, or it is damaged.")?;
    if header.format > FORMAT {
        return Err("It was saved by a newer version of the World Generator.".into());
    }
    Ok(())
}

/// The size of a map, unless there can't be such a map.
pub fn check_size(width: u32, height: u32) -> Option<UVec2> {
    let is_possible = MAP_SIDE.contains(&width) && MAP_SIDE.contains(&height);
    is_possible.then_some(UVec2::new(width, height))
}

/// Whether all of these are on a map of some size.
pub fn are_on_map<'a>(
    size: UVec2,
    by_hand: &[Deed],
    found: impl IntoIterator<Item = &'a Deposit>,
) -> bool {
    let found = found.into_iter().map(|it| UVec2::new(it.x, it.y));
    let mut pixels = by_hand.iter().map(Deed::pixel).chain(found);
    pixels.all(|pixel| pixel.cmplt(size).all())
}

impl SavedMap {
    /// Fails if the parts don't fit together.
    fn unpack(self) -> Option<WorldMap> {
        let size = check_size(self.width, self.height)?;
        let pixels = size.element_product() as usize;
        let ground = PackedGround {
            mountains: self.raised.as_ref().map(|it| &it.relief),
            forms: self.molded.as_ref().map(|it| it.elevations.as_str()),
            rivers: self.laid.as_ref().map(|it| &it.changes),
            cover: self.weathered.as_ref().map(|it| &it.cover),
        };
        let found = self.placed.map_or(Vec::new(), |placed| placed.deposits);
        let by_hand = self.deposits.by_hand;
        if !are_on_map(size, &by_hand, &found) {
            return None;
        }

        let mut map = WorldMap::new(size.x, size.y);
        map.set_layers(
            runs::unpack(&self.generated_land, pixels)?,
            ground.unpack(size)?,
            self.paint.unpack(pixels)?,
        );
        map.set_shallows(Shallows {
            reach: self.water.shallow_reach,
            variability: self.water.shallow_variability,
            seed: self.grown.map_or(0, |grown| grown.settings.seed),
        });
        map.measure_distances();
        map.set_deposits(deeds::follow(&by_hand, &found));
        if let Some(divided) = self.divided {
            map.set_regions(Arc::new(RegionMap::unpack(&divided.regions, size)?));
        }
        Some(map)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::map::{Amount, Mineral, Terrain};

    /// The oldest kind of file, with land in the north, after some changes.
    fn file(change: impl FnOnce(&mut Value)) -> Vec<u8> {
        let mut file = json!({
            "format": 1,
            "width": 64,
            "height": 100,
            "continents": { "settings": { "seed": 7 }, "added": true },
            "grown": null,
            "generated_land": [0, 640, 5760],
            "painted_land": [6400],
            "painted_water": [6400],
        });
        change(&mut file);
        file.to_string().into_bytes()
    }

    fn terrain(map: &WorldMap, row: u32) -> Terrain {
        let index = map.index(0, row);
        map.terrain(map.area()).nth(index).unwrap()
    }

    fn problem(json: &[u8]) -> String {
        parse(json).err().expect("the file should be rejected")
    }

    #[test]
    fn older_maps_have_land_and_deep_water() {
        let map = parse(&file(|_| {})).ok().unwrap();
        assert_eq!(map.area().size(), UVec2::new(64, 100));
        assert_eq!(terrain(&map, 9), Terrain::Lowland);
        assert_eq!(terrain(&map, 10), Terrain::DeepWater);
        assert!(map.regions().is_empty() && map.deposits().next().is_none());
    }

    #[test]
    fn water_is_as_shallow_as_the_settings_say() {
        let map = parse(&file(|file| {
            file["format"] = 2.into();
            file["water"] = json!({ "shallow_reach": 5 });
        }));
        let map = map.ok().unwrap();
        let depths = [10, 14, 15].map(|row| terrain(&map, row));
        let [near, last, far] = depths;
        assert_eq!([near, last], [Terrain::ShallowWater; 2]);
        assert_eq!(far, Terrain::DeepWater);
    }

    #[test]
    fn deposits_are_there_unless_somebody_removed_them() {
        let with_deposits = |x: u32, y: u32| {
            file(|file| {
                let found = |x, y| json!({ "mineral": "Iron", "amount": "Small", "x": x, "y": y });
                file["format"] = 8.into();
                file["deposits"] = json!({
                    "settings": {},
                    "added": true,
                    "by_hand": [{ "Remove": { "x": 50, "y": 5 } }],
                });
                file["placed"] = json!({
                    "settings": {},
                    "deposits": [found(x, y), found(50, 5)],
                });
            })
        };
        let map = parse(&with_deposits(10, 5)).ok().unwrap();
        let expected = Deposit {
            mineral: Mineral::Iron,
            amount: Amount::Small,
            x: 10,
            y: 5,
        };
        assert!(map.deposits().eq([&expected]));
        assert_eq!(problem(&with_deposits(64, 5)), DAMAGED);
    }

    #[test]
    fn files_that_do_not_fit_together_are_rejected() {
        let ways: [fn(&mut Value); 6] = [
            |file| file["width"] = 65.into(),
            |file| file["width"] = 0.into(),
            |file| file["height"] = 1_000_000.into(),
            |file| file["painted_land"] = json!([6401]),
            |file| file["painted_water"] = Value::Null,
            |file| file["divided"] = json!({ "regions": "" }),
        ];
        for change in ways {
            assert_eq!(problem(&file(change)), DAMAGED);
        }
    }

    #[test]
    fn other_files_and_newer_maps_are_told_apart() {
        for other in [&b""[..], b"{}", b"PNG", b"[1, 2]"] {
            assert!(problem(other).contains("not a saved map"));
        }
        let newer = file(|file| file["format"] = (FORMAT + 1).into());
        assert!(problem(&newer).contains("newer version"));
    }

    #[test]
    fn a_map_is_called_like_its_file() {
        let name = |path| name_of(Path::new(path));
        assert_eq!(name("some folder/Old world.worldmap"), "Old world");
        assert_eq!(name("Old.world.worldmap"), "Old.world");
    }
}
