//! The game that is being played. It is always saved: nothing changes unless that could be
//! written down as well.
//!
//! In the folder for saved games, `game.json` says which day it is, and there is a file for every
//! day that there ever was. All are JSON files with a version, so that other programs can read
//! them too.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use world_view_bevy::map::WorldMap;

use crate::{
    calendar::Date,
    data_folder,
    day::{self, Bridge, Day, RoadEnd},
    extractors, ground, json,
};

/// The file with the current day, and the folder with the files of all days.
const MAIN: &str = "game.json";
const DAYS: &str = "Days";

/// The version of the first one.
const VERSION: u32 = 1;

/// It exists as soon as the player has chosen the data folder.
#[derive(Resource, Debug)]
pub struct Game {
    /// The folder with the files.
    folder: PathBuf,
    day: Day,
}

/// What is in the main file.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Main {
    version: u32,
    /// The current day.
    date: Date,
}

impl Main {
    fn new(date: Date) -> Self {
        Self {
            version: VERSION,
            date,
        }
    }
}

impl Game {
    /// Goes on with the game in a data folder, or begins a new one if there is none. Files that
    /// are there but can't be used stay as they are, and the error says what is wrong with them.
    pub fn open(data_folder: &Path) -> Result<Self, String> {
        let folder = data_folder::saves(data_folder);
        let main = json::read::<Main>(&folder.join(MAIN))?;
        let date = match &main {
            Some(main) => {
                check(&folder.join(MAIN), main.version, VERSION)?;
                main.date
            }
            None => Date::FIRST,
        };
        if !date.is_valid() {
            let file = folder.join(MAIN);
            return Err(format!(
                "{} is damaged: there is no {date}.",
                file.display()
            ));
        }

        let file = day_file(&folder, date);
        // In files of another version, everything else can be different too.
        #[derive(Deserialize)]
        struct Version {
            version: u32,
        }
        if let Some(Version { version }) = json::read(&file)? {
            check(&file, version, day::VERSION)?;
        }
        let day = match json::read::<Day>(&file)? {
            Some(day) if day.date == date => day,
            Some(day) => {
                return Err(format!(
                    "{} is damaged: it is about {}.",
                    file.display(),
                    day.date
                ));
            }
            None if main.is_some() => {
                // An empty world would hide that everything is gone.
                return Err(format!("{} is missing.", file.display()));
            }
            None => {
                let day = Day::new(date);
                json::write(&file, &day)?;
                day
            }
        };
        if main.is_none() {
            // This comes last, so that there is always a day to go on with.
            json::write(&folder.join(MAIN), &Main::new(date))?;
        }
        Ok(Self { folder, day })
    }

    /// The current day.
    pub fn day(&self) -> &Day {
        &self.day
    }

    /// Changes something about the current day. If that isn't possible or can't be saved,
    /// everything stays as it was, and the error says why.
    pub fn change<T>(
        &mut self,
        change: impl FnOnce(&mut Day) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut day = self.day.clone();
        let result = change(&mut day)?;
        json::write(&day_file(&self.folder, day.date), &day).map_err(not_saved)?;
        self.day = day;
        Ok(result)
    }

    /// Finds out which regions the cities and mines are in on this map. Somebody may have
    /// replaced it since the last time, and regions have other numbers on every map. Those who
    /// would be in the sea now have to be placed again, and nobody can say anymore where the roads
    /// were, or which regions somebody has claimed. Buildings such as mines are gone where there
    /// can't be any now.
    pub fn survey(&mut self, map: &WorldMap) -> Result<(), String> {
        let division = Some(ground::division(map));
        let find_places = |day: &mut Day| {
            for city in &mut day.cities {
                city.region = ground::region_at(map, city.place());
            }
            for person in &mut day.people {
                let can_stand = |place| ground::check(map, place).is_ok();
                person.place = person.place.filter(|it| can_stand((*it).into()));
            }
            let mut taken = HashSet::new();
            day.extractors.retain_mut(|extractor| {
                let (kind, place) = (extractor.kind, extractor.place());
                let is_good =
                    ground::check(map, place).is_ok() && extractors::has_supply(map, extractor);
                let region = ground::region_at(map, place).filter(|_| is_good);
                extractor.region = region.unwrap_or(extractor.region);
                region.is_some_and(|region| taken.insert((kind, region)))
            });
            if day.division != division {
                day.bridges.clear();
                day.roads.clear();
                day.claims.clear();
                day.division = division;
            }
            // Its river can be gone on its own.
            let is_needed = |it: &Bridge| ground::is_fresh_water(map, Vec2::new(it.x, it.y));
            day.bridges.retain(is_needed);
            let has_bridge = |end: &RoadEnd| match end {
                RoadEnd::Bridge(id) => day.bridges.iter().any(|it| it.id == *id),
                RoadEnd::Middle | RoadEnd::Border(_) => true,
            };
            day.roads.retain(|road| road.ends.iter().all(has_bridge));
        };
        let mut day = self.day.clone();
        find_places(&mut day);
        if day == self.day {
            return Ok(());
        }
        self.change(|day| {
            find_places(day);
            Ok(())
        })
    }

    /// Goes on to the next day. The file of this one stays as it is from now on.
    pub fn end_day(&mut self) -> Result<(), String> {
        let next = self.day.next();
        // In this order, the game can always go on, wherever this ends.
        json::write(&day_file(&self.folder, self.day.date), &self.day)
            .and_then(|()| json::write(&day_file(&self.folder, next.date), &next))
            .and_then(|()| json::write(&self.folder.join(MAIN), &Main::new(next.date)))
            .map_err(not_saved)?;
        self.day = next;
        Ok(())
    }
}

fn day_file(folder: &Path, date: Date) -> PathBuf {
    folder.join(DAYS).join(date.file_name())
}

fn check(file: &Path, version: u32, expected: u32) -> Result<(), String> {
    if version == expected {
        return Ok(());
    }
    Err(format!(
        "{} is from another version of the game: it has version {version} instead of {expected}.",
        file.display()
    ))
}

fn not_saved(why: String) -> String {
    format!("This couldn't be saved. {why}")
}

#[cfg(test)]
pub mod tests {
    use std::fs;

    use world_view_bevy::region::RegionKind;

    use super::*;
    use crate::{
        data_folder::tests::Folder,
        day::{ExtractorKind, tests::founded},
        founding::tests::map,
    };

    /// A game that is saved in a folder, with everything that the player has to begin with.
    pub fn founded_game(folder: &Folder) -> Game {
        let mut game = Game::open(&folder.0).unwrap();
        let day = founded();
        game.change(|it| {
            *it = day;
            Ok(())
        })
        .unwrap();
        game
    }

    fn main_file(folder: &Folder) -> PathBuf {
        data_folder::saves(&folder.0).join(MAIN)
    }

    fn file_of(folder: &Folder, date: Date) -> PathBuf {
        day_file(&data_folder::saves(&folder.0), date)
    }

    #[test]
    fn a_new_game_begins_with_the_first_day() {
        let folder = Folder::new("new-game");
        let game = Game::open(&folder.0).unwrap();
        assert_eq!(game.day, Day::new(Date::FIRST));

        let main = folder.0.join("Saves").join("game.json");
        assert_eq!(json::read(&main), Ok(Some(Main::new(Date::FIRST))));
        let first = "year-0001_month-01_day-01.json";
        let first = folder.0.join("Saves").join("Days").join(first);
        assert_eq!(json::read(&first), Ok(Some(game.day)));
    }

    #[test]
    fn every_change_is_saved() {
        let folder = Folder::new("changes");
        let mut game = founded_game(&folder);
        let before = game.day.clone();
        assert_eq!(Game::open(&folder.0).unwrap().day, before);

        // What isn't possible changes nothing.
        let result = game.change(|day| {
            day.cities.clear();
            Err::<(), _>("No.".into())
        });
        assert_eq!(result, Err("No.".into()));
        assert_eq!(game.day, before);
        // Neither does what can't be saved.
        let days = file_of(&folder, Date::FIRST);
        let days = days.parent().unwrap();
        fs::remove_dir_all(days).unwrap();
        fs::write(days, "").unwrap();
        let result = game.change(|day| {
            day.cities.clear();
            Ok(())
        });
        assert!(result.unwrap_err().contains("couldn't be saved"));
        assert!(game.end_day().is_err());
        assert_eq!(game.day, before);
    }

    #[test]
    fn cities_are_in_the_regions_of_the_map() {
        let folder = Folder::new("survey");
        let mut game = founded_game(&folder);
        let file = file_of(&folder, Date::FIRST);
        let place = |game: &mut Game, x: f32| {
            game.change(|day| {
                day.cities[0].x = x;
                Ok(())
            })
            .unwrap();
            game.survey(&map()).unwrap();
            assert_eq!(json::read(&file), Ok(Some(game.day.clone())));
            game.day.cities[0].region
        };
        let land = map().region_at(0).unwrap();
        assert_eq!(land.kind(), RegionKind::Land);
        assert_eq!(place(&mut game, 12.34), Some(land.raw()));
        // Where there is sea now, or nothing at all, it can't have any.
        assert_eq!(place(&mut game, 180.0), None);
        assert_eq!(place(&mut game, 1000.0), None);

        // Nobody can stand there either.
        for (x, stays) in [(20.0, true), (125.0, false), (20.0, true), (180.0, false)] {
            game.change(|day| {
                day.people[0].place = Some(Vec2::new(x, 60.0).into());
                Ok(())
            })
            .unwrap();
            game.survey(&map()).unwrap();
            assert_eq!(game.day.people[0].place.is_some(), stays);
        }

        // Neither can a sawmill, and there is only one in each region. A mine needs a deposit.
        game.change(|day| {
            for (region, x) in [20.0, 180.0, 40.0].into_iter().enumerate() {
                let place = Vec2::new(x, 60.0);
                day.build_extractor(ExtractorKind::Sawmill, place, 3.0, region as u16)?;
                day.build_extractor(ExtractorKind::IronMine, place, 3.0, region as u16)?;
            }
            Ok(())
        })
        .unwrap();
        game.survey(&map()).unwrap();
        let left = game.day.extractors.iter();
        let left = left.map(|it| (it.kind, it.x, it.region));
        let sawmill = (ExtractorKind::Sawmill, 20.0, land.raw());
        assert_eq!(left.collect::<Vec<_>>(), [sawmill]);

        // Claims are only for the regions of the same map.
        game.change(|day| day.claim_region(5)).unwrap();
        game.survey(&map()).unwrap();
        assert_eq!(game.day.claims.len(), 1);
        game.change(|day| {
            day.division = Some(1);
            Ok(())
        })
        .unwrap();
        game.survey(&map()).unwrap();
        assert!(game.day.claims.is_empty());

        // It doesn't write anything if nothing is different.
        fs::remove_file(&file).unwrap();
        game.survey(&map()).unwrap();
        assert!(!file.exists());
    }

    #[test]
    fn every_day_keeps_its_file() {
        let folder = Folder::new("days");
        let mut game = founded_game(&folder);
        let first = game.day.clone();
        for _ in 0..25 {
            game.end_day().unwrap();
        }
        assert_eq!(game.day.date.to_string(), "year 1, month 2, day 6");
        assert_eq!(game.day.cities, first.cities);
        assert_eq!(Game::open(&folder.0).unwrap().day, game.day);
        let file = file_of(&folder, Date::FIRST);
        assert_eq!(json::read(&file), Ok(Some(first)));
        let files = fs::read_dir(file.parent().unwrap()).unwrap();
        assert_eq!(files.count(), 26);
    }

    #[test]
    fn a_new_game_goes_on_where_it_was_interrupted() {
        let folder = Folder::new("interrupted");
        let day = founded_game(&folder).day;
        fs::remove_file(main_file(&folder)).unwrap();
        assert_eq!(Game::open(&folder.0).unwrap().day, day);
        assert!(main_file(&folder).is_file());
    }

    #[test]
    fn files_that_cannot_be_used_stay_as_they_are() {
        let folder = Folder::new("damaged");
        drop(founded_game(&folder));
        let [main, first] = [main_file(&folder), file_of(&folder, Date::FIRST)];
        let refuses = |file: &Path, content: &str, why: &str| {
            let before = fs::read(file).unwrap();
            fs::write(file, content).unwrap();
            let error = Game::open(&folder.0).unwrap_err();
            assert!(error.contains(why), "{error}");
            assert_eq!(fs::read(file).unwrap(), content.as_bytes());
            fs::write(file, before).unwrap();
        };
        refuses(&main, "not json", "damaged");
        let date = r#"{"year": 1, "month": 11, "day": 1}"#;
        let content = format!(r#"{{"version": 1, "date": {date}}}"#);
        refuses(&main, &content, "month 11");
        refuses(&main, &content.replace("1,", "2,"), "another version");
        refuses(&first, "{", "damaged");
        // As the game before this one saved it.
        refuses(&first, r#"{"version": 2}"#, "another version");
        let other = Day::new(Date::FIRST.next());
        refuses(&first, &serde_json::to_string(&other).unwrap(), "day 2");

        fs::remove_file(&first).unwrap();
        let error = Game::open(&folder.0).unwrap_err();
        assert!(error.contains("missing"), "{error}");
        assert!(!first.exists());
    }
}
