//! The game that is being played. It is always saved: nothing changes unless that could be
//! written down as well.
//!
//! In the folder for saved games, `game.json` says which day it is, and there is a file for every
//! day that there ever was. All are JSON files with a version, so that other programs can read
//! them too. `recording.rs` also keeps every single change.
//!
//! While the player looks at what has been (`replay.rs`), there is a picture of the game in its
//! place. It shows some earlier day like the real one, but nothing in it can change.

use std::{
    array,
    collections::{HashMap, HashSet},
    iter,
    path::{Path, PathBuf},
};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use world_view_bevy::map::WorldMap;

use crate::{
    buildings,
    calendar::Date,
    cargo, data_folder,
    day::{self, Bridge, Day, Place, RoadEnd},
    forts, ground, json,
    news::{Event, News, place_by_city, place_name},
    production::Order,
    recording::{Journey, Playback, Recording},
    supply,
    units::Means,
};

/// The file with the current day, and the folder with the files of all days.
const MAIN: &str = "game.json";
const DAYS: &str = "Days";

/// The version of the first one.
const VERSION: u32 = 1;

const ONLY_A_REPLAY: &str = "This is a replay, so nothing can change.";

/// It exists as soon as the player has chosen the data folder.
#[derive(Resource, Debug)]
pub struct Game {
    /// The folder with the files.
    folder: PathBuf,
    day: Day,
    /// A picture of the game has none.
    recording: Option<Recording>,
    /// The middle of each region on the map, which is empty until `survey` has seen that.
    middles: HashMap<u16, Vec2>,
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
        let day = match read_day(&file, date)? {
            Some(day) => day,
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
        let recording = Recording::open(&folder, &day)?;
        Ok(Self {
            folder,
            day,
            recording: Some(recording),
            middles: HashMap::new(),
        })
    }

    /// The current day.
    pub fn day(&self) -> &Day {
        &self.day
    }

    /// A picture of this game that has another day in it.
    pub fn picture(&self, day: Day) -> Self {
        Self {
            folder: self.folder.clone(),
            day,
            recording: None,
            middles: self.middles.clone(),
        }
    }

    /// Whether this is only a picture of the game, because there is a replay.
    pub fn is_picture(&self) -> bool {
        self.recording.is_none()
    }

    /// Where the middle of a region is, as a map position.
    pub fn middle_of(&self, region: u16) -> Option<Vec2> {
        self.middles.get(&region).copied()
    }

    /// All days that can be played again, the first one first. The last one is the current day.
    pub fn days(&self) -> Vec<Date> {
        let days = iter::successors(Some(Date::FIRST), |it| Some(it.next()));
        let days = days.take_while(|it| *it <= self.day.date);
        let has_file = |it: &Date| {
            Recording::file(&self.folder, *it).exists() || day_file(&self.folder, *it).exists()
        };
        days.filter(has_file).collect()
    }

    /// Everything that has happened on a day. If nobody has recorded that, it only has how the day
    /// ended.
    pub fn playback(&self, date: Date) -> Result<Playback, String> {
        let why = match Playback::open(&self.folder, date) {
            Ok(Some(playback)) => return Ok(playback),
            Ok(None) => None,
            Err(why) => Some(why),
        };
        match (read_day(&day_file(&self.folder, date), date), why) {
            (Ok(Some(day)), _) => Playback::still(&day),
            (_, Some(why)) | (Err(why), None) => Err(why),
            (Ok(None), None) => Err(format!("Nothing is left of {date}.")),
        }
    }

    /// Changes something about the current day. If that isn't possible or can't be saved,
    /// everything stays as it was, and the error says why. What `Day` writes into the newsreel gets
    /// its place here, and what follows from it is added.
    pub fn change<T>(
        &mut self,
        change: impl FnOnce(&mut Day) -> Result<T, String>,
    ) -> Result<T, String> {
        self.change_and_record(None, change)
    }

    /// The same for somebody who goes somewhere. The recording has their way too.
    pub fn change_on_the_way<T>(
        &mut self,
        journey: Journey,
        change: impl FnOnce(&mut Day) -> Result<T, String>,
    ) -> Result<T, String> {
        self.change_and_record(Some(journey), change)
    }

    fn change_and_record<T>(
        &mut self,
        journey: Option<Journey>,
        change: impl FnOnce(&mut Day) -> Result<T, String>,
    ) -> Result<T, String> {
        let Some(recording) = &mut self.recording else {
            return Err(ONLY_A_REPLAY.into());
        };
        let mut day = self.day.clone();
        let result = change(&mut day)?;
        forts::turn_out(&self.day, &mut day);
        cargo::go_ashore(&mut day);
        day.end_armies();
        day.end_battles();
        supply::report(&self.day, &mut day);
        name_places(&self.middles, &mut day, self.day.newsreel.len());
        let undo = recording.add(&day, journey).map_err(not_saved)?;
        if let Err(why) = json::write(&day_file(&self.folder, day.date), &day) {
            recording.take_back(undo);
            return Err(not_saved(why));
        }
        self.day = day;
        Ok(result)
    }

    /// Finds out which regions the cities and other buildings are in on this map. Somebody may have
    /// replaced it since the last time, and regions have other numbers on every map. Those who
    /// would be in the sea now have to be placed again, and nobody can say anymore where the roads
    /// were, or which regions somebody has claimed. Buildings such as mines are gone where there
    /// can't be any now, and so are troops in the water and ships on land.
    pub fn survey(&mut self, map: &WorldMap) -> Result<(), String> {
        self.middles = ground::middles(map);
        let division = Some(ground::division(map));
        let mut day = self.day.clone();
        find_places(&mut day, map, division);
        if day == self.day {
            return Ok(());
        }
        self.change(|day| {
            find_places(day, map, division);
            Ok(())
        })
    }

    /// Does the same for a day from before, if that was on another map. The game has to know this
    /// one already. Nobody has to know what is gone.
    pub fn fit(&self, day: &mut Day, map: &WorldMap) {
        if day.division.is_some() && day.division != self.day.division {
            let count = day.newsreel.len();
            find_places(day, map, self.day.division);
            day.newsreel.truncate(count);
        }
    }

    /// How the next day would begin if this one ended now.
    pub fn tomorrow(&self) -> Day {
        let mut next = self.day.next();
        name_places(&self.middles, &mut next, 0);
        next
    }

    /// Says which battle has to be resolved before the day can end, if there is one. Only those that
    /// the player has begun count. Units of two countries can also just be in the same region.
    pub fn unfinished(&self) -> Option<String> {
        let mut battles = self.day.battles.iter();
        let region = battles.find(|it| !it.is_resolved)?.region;
        let middle = self.middle_of(region);
        let place = middle.and_then(|it| place_name(&self.day, region, it));
        let place = place.map_or(String::new(), |it| format!(" {it}"));
        Some(format!("The battle{place} has to be resolved first."))
    }

    /// Goes on to the next day, unless there is still a battle. The file of this one stays as it is
    /// from now on.
    pub fn end_day(&mut self) -> Result<(), String> {
        if self.is_picture() {
            return Err(ONLY_A_REPLAY.into());
        }
        if let Some(why) = self.unfinished() {
            return Err(why);
        }
        let next = self.tomorrow();
        // In this order, the game can always go on, wherever this ends.
        json::write(&day_file(&self.folder, self.day.date), &self.day)
            .and_then(|()| json::write(&day_file(&self.folder, next.date), &next))
            .map_err(not_saved)?;
        let recording = Recording::begin(&self.folder, &next).map_err(not_saved)?;
        json::write(&self.folder.join(MAIN), &Main::new(next.date)).map_err(not_saved)?;
        self.recording = Some(recording);
        self.day = next;
        Ok(())
    }
}

/// Does for a day what `Game::survey` says.
fn find_places(day: &mut Day, map: &WorldMap, division: Option<u32>) {
    let count = |day: &Day| {
        let [buildings, bridges] = [day.buildings.len(), day.bridges.len()];
        let units = day.troops.len() + day.ships.len();
        let names = day.region_names.len();
        [
            buildings,
            bridges,
            day.roads.len(),
            day.claims.len(),
            names,
            units,
        ]
    };
    let before = count(day);
    for city in &mut day.cities {
        city.region = ground::region_at(map, city.place());
    }
    for person in &mut day.people {
        let can_stand = |place| ground::check(map, place).is_ok();
        person.place = person.place.filter(|it| can_stand((*it).into()));
    }
    let can_be = |means: Means, place: Place| means.can_be_at(map, place.into());
    day.troops.retain(|it| can_be(Means::Land, it.place));
    day.ships
        .retain(|it| can_be(Means::Water(it.kind.into()), it.place));
    cargo::go_ashore(day);
    let troops: HashSet<_> = day.troops.iter().map(|it| it.id).collect();
    for building in &mut day.buildings {
        building.work = building.work.filter(|work| match work.order {
            Order::Training { troop, .. } => troops.contains(&troop),
            Order::Ship { kind, place, .. } => can_be(Means::Water(kind.into()), place),
        });
    }
    let mut taken = HashSet::new();
    day.buildings.retain_mut(|building| {
        let (kind, place) = (building.kind, building.place());
        let is_good = ground::check(map, place).is_ok() && buildings::can_stay(map, building);
        let region = ground::region_at(map, place).filter(|_| is_good);
        building.region = region.unwrap_or(building.region);
        region.is_some_and(|region| taken.insert((kind, region)))
    });
    if day.division != division {
        day.bridges.clear();
        day.roads.clear();
        day.claims.clear();
        day.region_names.clear();
        day.battles.clear();
        day.division = division;
        for news in &mut day.newsreel {
            news.region = None;
        }
    }
    // Its river can be gone on its own.
    let is_needed = |it: &Bridge| ground::is_fresh_water(map, Vec2::new(it.x, it.y));
    day.bridges.retain(is_needed);
    let has_bridge = |end: &RoadEnd| match end {
        RoadEnd::Bridge(id) => day.bridges.iter().any(|it| it.id == *id),
        RoadEnd::Middle | RoadEnd::Border(_) => true,
    };
    day.roads.retain(|road| road.ends.iter().all(has_bridge));
    let after = count(day);
    let [buildings, bridges, roads, claims, names, units] =
        array::from_fn(|it| before[it] - after[it]);
    if before != after {
        let event = Event::LandChanged {
            buildings,
            bridges,
            roads,
            claims,
            names,
            units,
        };
        day.newsreel.push(News::new(None, event));
    }
}

/// Whether there is a game that the player can change. That is a condition for systems.
pub fn can_change(game: Option<Res<Game>>) -> bool {
    game.is_some_and(|it| !it.is_picture())
}

/// Says in the newsreel where things have happened. The first items know that already.
fn name_places(middles: &HashMap<u16, Vec2>, day: &mut Day, known: usize) {
    let place_of = |news: &News| {
        let region = news.region?;
        let middle = *middles.get(&region)?;
        match news.event {
            // Its new name would say nothing about where it is.
            Event::RegionNamed { .. } => place_by_city(&day.cities, region, middle),
            _ => place_name(day, region, middle),
        }
    };
    let places: Vec<_> = day.newsreel.iter().skip(known).map(place_of).collect();
    for (news, place) in day.newsreel.iter_mut().skip(known).zip(places) {
        news.place = place;
    }
}

/// Reads the file of a day, if there is one.
fn read_day(file: &Path, date: Date) -> Result<Option<Day>, String> {
    // In files of another version, everything else can be different too.
    #[derive(Deserialize)]
    struct Version {
        version: u32,
    }
    if let Some(Version { version }) = json::read(file)? {
        check(file, version, day::VERSION)?;
    }
    match json::read::<Day>(file)? {
        Some(day) if day.date != date => Err(format!(
            "{} is damaged: it is about {}.",
            file.display(),
            day.date
        )),
        day => Ok(day),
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
    use std::{fs, sync::Arc};

    use world_view_bevy::{
        region::{RegionId, RegionKind, RegionMap},
        roads::RoadKind,
    };

    use super::*;
    use crate::{
        data_folder::tests::Folder,
        day::{BuildingKind, Road, tests::founded},
        founding::tests::{SIZE, map},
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
                day.build(BuildingKind::Sawmill, place, 3.0, region as u16)?;
                day.build(BuildingKind::IronMine, place, 3.0, region as u16)?;
            }
            Ok(())
        })
        .unwrap();
        game.survey(&map()).unwrap();
        let left = game.day.buildings.iter();
        let left = left.map(|it| (it.kind, it.x, it.region));
        let sawmill = (BuildingKind::Sawmill, 20.0, land.raw());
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

    /// The land of `map` in two halves, and the region of the eastern one.
    fn divided_map() -> (WorldMap, u16) {
        let mut map = map();
        let east = RegionId::new(RegionKind::Land, 9);
        let ids = map.regions().ids().iter().enumerate();
        let ids = ids.map(|(index, id)| match index % SIZE.x as usize {
            50..100 => east,
            _ => *id,
        });
        let regions = RegionMap::new(ids.collect());
        map.set_regions(Arc::new(regions));
        (map, east.raw())
    }

    #[test]
    fn the_news_says_where_it_was() {
        let folder = Folder::new("news-places");
        let mut game = founded_game(&folder);
        let (divided, east) = divided_map();
        let before = game.day.newsreel.clone();
        game.survey(&divided).unwrap();
        let home = game.day.cities[0].region.unwrap();
        assert!(home != east);
        let latest = |game: &Game, count: usize| {
            let news = &game.day.newsreel;
            let news = news[news.len() - count..].iter();
            news.map(|it| it.headline(&game.day)).collect::<Vec<_>>()
        };
        // Nothing has got lost.
        assert_eq!(game.day.newsreel.len(), before.len());

        let place = Vec2::new(70.0, 60.0);
        game.change(|day| {
            day.claim_region(east)?;
            day.build(BuildingKind::Sawmill, place, 0.0, east)
        })
        .unwrap();
        let expected = [
            "Aldoria claims a region east of Port Aldor",
            "Aldoria builds a sawmill east of Port Aldor",
        ];
        assert_eq!(latest(&game, 2), expected);
        let person = game.day.people[0].id;
        game.change(|day| day.place_person(person, place, Some(home)))
            .unwrap();
        assert_eq!(latest(&game, 1), ["Mara Voss arrives near Port Aldor"]);

        // It also says what follows from something.
        let ends = [RoadEnd::Middle, RoadEnd::Border(home)];
        let road = Road::new(RoadKind::Path, east, ends);
        game.change(|day| day.build_road(road, None)).unwrap();
        let expected = [
            "Aldoria builds a path east of Port Aldor",
            "The sawmill east of Port Aldor is online",
        ];
        assert_eq!(latest(&game, 2), expected);
        game.change(|day| day.block_road(road, Some(place)))
            .unwrap();
        let expected = [
            "Aldoria blocks a path east of Port Aldor",
            "The sawmill east of Port Aldor goes offline",
        ];
        assert_eq!(latest(&game, 2), expected);
        let sawmill = game.day.buildings[0].id;
        game.change(|day| day.destroy_building(sawmill)).unwrap();
        let expected = "Aldoria destroys the small sawmill east of Port Aldor";
        assert_eq!(latest(&game, 2)[1], expected);

        // On another map, there are other regions, but the news stays right.
        let count = game.day.newsreel.len();
        game.survey(&map()).unwrap();
        assert_eq!(game.day.newsreel.len(), count + 1);
        let lost = "The land isn't the same anymore. Lost: 1 road, 1 claimed region";
        assert_eq!(latest(&game, 2), [expected, lost]);
        assert!(game.day.newsreel.iter().all(|it| it.region.is_none()));
        assert_eq!(Game::open(&folder.0).unwrap().day, game.day);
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
        assert_eq!(game.day.cities[0].id, first.cities[0].id);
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
