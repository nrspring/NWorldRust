//! The recording of the game: everything that has ever changed something, in order, so that all of
//! it can be played again. The newsreel only tells what is worth telling. This has the rest too.
//!
//! In the folder for saved games, there is a file for every day. Each line is a JSON object. The
//! first one has everything as it was when the recording of that day began, and each of the others
//! is one action, with what it has changed since the line before. To play them again, nobody has to
//! know the rules of the game. Those can be different by then, and new ids are random anyway.
//!
//! `game.rs` writes down every change here. If something else has changed the saved game, such as
//! a version from before there were recordings, that becomes an action too when the game goes on.
//! `replay.rs` shows all of it again.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use bevy::math::Vec2;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    battle_saves::SavedBattle,
    calendar::Date,
    day::{self, Day},
    ground,
    ids::SomeId,
    units::Unit,
};

/// The folder with the files of all days.
const FOLDER: &str = "Recordings";

const VERSION: u32 = 1;

/// The first line of a file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Start {
    version: u32,
    date: Date,
    /// When that was for the player, in milliseconds since 1970.
    time: u64,
    /// The same as in the file for a day.
    day: Value,
}

/// Any other line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Action {
    time: u64,
    /// Whether that wasn't recorded when it happened, but found when the game was opened.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    found_later: bool,
    /// The way that somebody went, if they did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    journey: Option<Journey>,
    changes: Vec<Change>,
}

/// The saved game only says where somebody has got to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Journey {
    unit: SomeId,
    /// Map positions, from where they were to where they are then.
    route: Vec<[f32; 2]>,
}

impl Journey {
    pub fn new(unit: Unit, route: &[Vec2]) -> Self {
        let route = route.iter().map(|it| ground::rounded(*it).to_array());
        Self {
            unit: unit.into(),
            route: route.collect(),
        }
    }

    pub fn is_of(&self, unit: Unit) -> bool {
        self.unit == unit.into()
    }

    pub fn route(&self) -> impl Iterator<Item = Vec2> {
        self.route.iter().copied().map(Vec2::from)
    }
}

/// The way to something in the saved game: names in objects, and numbers in lists.
type Way = Vec<Key>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum Key {
    Number(usize),
    Name(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Change {
    /// Something has this value now. It may not have been there before.
    Set { way: Way, value: Value },
    /// It is gone from its object.
    Unset { way: Way },
    /// In a list, so many are gone from a place on, and these are there instead.
    Splice {
        way: Way,
        at: usize,
        gone: usize,
        new: Vec<Value>,
    },
}

/// Finds out what is different.
fn compare(old: &Value, new: &Value, way: &mut Way, changes: &mut Vec<Change>) {
    match (old, new) {
        _ if old == new => {}
        (Value::Object(old), Value::Object(new)) => {
            for name in old.keys().filter(|it| !new.contains_key(*it)) {
                let mut way = way.clone();
                way.push(Key::Name(name.clone()));
                changes.push(Change::Unset { way });
            }
            for (name, value) in new {
                way.push(Key::Name(name.clone()));
                match old.get(name) {
                    Some(before) => compare(before, value, way, changes),
                    None => changes.push(Change::Set {
                        way: way.clone(),
                        value: value.clone(),
                    }),
                }
                way.pop();
            }
        }
        (Value::Array(old), Value::Array(new)) if old.len() == new.len() => {
            for (number, (old, new)) in old.iter().zip(new).enumerate() {
                way.push(Key::Number(number));
                compare(old, new, way, changes);
                way.pop();
            }
        }
        (Value::Array(old), Value::Array(new)) => {
            // Everything before and after that is the same.
            let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
            let (old, new) = (&old[same..], &new[same..]);
            let ends = old.iter().rev().zip(new.iter().rev());
            let same_end = ends.take_while(|(a, b)| a == b).count();
            changes.push(Change::Splice {
                way: way.clone(),
                at: same,
                gone: old.len() - same_end,
                new: new[..new.len() - same_end].to_vec(),
            });
        }
        _ => changes.push(Change::Set {
            way: way.clone(),
            value: new.clone(),
        }),
    }
}

fn find<'a>(mut value: &'a mut Value, way: &[Key]) -> Option<&'a mut Value> {
    for key in way {
        value = match key {
            Key::Number(number) => value.get_mut(*number)?,
            Key::Name(name) => value.get_mut(name)?,
        };
    }
    Some(value)
}

impl Change {
    /// The list or the value of the day that it is in, such as "troops".
    fn part(&self) -> Option<&str> {
        let (Self::Set { way, .. } | Self::Unset { way } | Self::Splice { way, .. }) = self;
        match way.first()? {
            Key::Name(name) => Some(name),
            Key::Number(_) => None,
        }
    }

    /// Does it again. There is nothing if it doesn't fit.
    fn apply(&self, day: &mut Value) -> Option<()> {
        match self {
            Self::Set { way, value } => match way.split_last() {
                Some((Key::Name(name), rest)) => {
                    let object = find(day, rest)?.as_object_mut()?;
                    object.insert(name.clone(), value.clone());
                }
                _ => *find(day, way)? = value.clone(),
            },
            Self::Unset { way } => {
                let (Key::Name(name), rest) = way.split_last()? else {
                    return None;
                };
                find(day, rest)?.as_object_mut()?.remove(name)?;
            }
            Self::Splice { way, at, gone, new } => {
                let list = find(day, way)?.as_array_mut()?;
                let end = at.checked_add(*gone).filter(|it| *it <= list.len())?;
                list.splice(*at..end, new.iter().cloned());
            }
        }
        Some(())
    }
}

/// Everything that is in a file.
struct Content {
    start: Start,
    actions: Vec<Action>,
    /// How many bytes that are. If the computer went off in the middle of a line, there are more.
    length: u64,
}

impl Content {
    fn read(file: &Path) -> Result<Option<Self>, String> {
        let bytes = match fs::read(file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("{} can't be read: {error}", file.display())),
        };
        let length = bytes
            .iter()
            .rposition(|it| *it == b'\n')
            .map_or(0, |it| it + 1);
        let mut lines = bytes[..length].split_inclusive(|it| *it == b'\n');
        let damaged = |why: String| format!("{} is damaged: {why}", file.display());
        let start = lines.next().ok_or_else(|| damaged("it is empty".into()))?;
        let start: Start = serde_json::from_slice(start).map_err(|it| damaged(it.to_string()))?;
        if start.version != VERSION {
            return Err(damaged(format!("it has version {}", start.version)));
        }
        let actions = lines.map(serde_json::from_slice).collect::<Result<_, _>>();
        Ok(Some(Self {
            start,
            actions: actions.map_err(|it| damaged(it.to_string()))?,
            length: length as u64,
        }))
    }

    /// Plays it again: how everything was at first, and after each of the actions. If one of them
    /// doesn't fit, there is nothing for that one, and that is the end.
    fn play(&self) -> impl Iterator<Item = Option<Value>> {
        let first = Some(self.start.day.clone());
        let mut now = first.clone();
        let actions = self.actions.iter().map_while(move |action| {
            let mut day = now.take()?;
            let is_done = action.changes.iter().all(|it| it.apply(&mut day).is_some());
            now = is_done.then_some(day);
            Some(now.clone())
        });
        [first].into_iter().chain(actions)
    }
}

/// The recording of a day that is played again. It is between two actions, or at one of the ends.
/// Nothing in here writes anything.
pub struct Playback {
    first: Value,
    actions: Vec<Action>,
    /// Everything as it is now, after so many actions.
    now: Value,
    done: usize,
    /// How much news there was before the last one of them.
    known: usize,
    /// Which actions are about battles, and in which regions those are.
    battles: Vec<(usize, u16)>,
}

impl Action {
    /// Whether it is only an order in a battle. Nobody sees that on the map of the world. If a unit
    /// has split up in it, there is also another troop.
    fn is_quiet(&self) -> bool {
        let mut parts = self.changes.iter().map(Change::part);
        parts.clone().any(|it| it == Some("battles"))
            && parts.all(|it| matches!(it, Some("battles" | "troops")))
    }
}

impl Playback {
    /// Reads the recording of a day, if there is one. `saves` is the folder for saved games.
    pub fn open(saves: &Path, date: Date) -> Result<Option<Self>, String> {
        let file = Recording::file(saves, date);
        let Some(Content { start, actions, .. }) = Content::read(&file)? else {
            return Ok(None);
        };
        let playback = Self::new(start.day, actions);
        match playback.day() {
            Ok(day) if day.version == day::VERSION && day.date == date => Ok(Some(playback)),
            Ok(_) => Err(format!("{} is about something else.", file.display())),
            Err(why) => Err(format!("{} is damaged: {why}", file.display())),
        }
    }

    /// A day on which nothing happens.
    pub fn still(day: &Day) -> Result<Self, String> {
        Ok(Self::new(value_of(day)?, Vec::new()))
    }

    fn new(first: Value, actions: Vec<Action>) -> Self {
        let now = first.clone();
        let known = news_in(&now);
        let battles = find_battles(&first, &actions);
        Self {
            battles,
            first,
            actions,
            now,
            done: 0,
            known,
        }
    }

    /// How everything is now.
    pub fn day(&self) -> Result<Day, String> {
        Day::deserialize(&self.now).map_err(|it| it.to_string())
    }

    /// How many actions there are, and how many of them have been done.
    pub fn count(&self) -> usize {
        self.actions.len()
    }

    pub fn done(&self) -> usize {
        self.done
    }

    /// Does the next action, together with all orders in a battle before it. The result is whether
    /// there was one.
    pub fn go_on(&mut self) -> bool {
        let before = self.done;
        while self.do_next() && self.last().is_some_and(Action::is_quiet) {}
        self.done > before
    }

    /// Does a single one. If it doesn't fit, it and all after it are left out, because nobody can
    /// say what they did.
    fn do_next(&mut self) -> bool {
        let Some(action) = self.actions.get(self.done) else {
            return false;
        };
        let mut now = self.now.clone();
        let fits = action.changes.iter().all(|it| it.apply(&mut now).is_some());
        if !fits || Day::deserialize(&now).is_err() {
            self.actions.truncate(self.done);
            return false;
        }
        self.known = news_in(&self.now);
        self.now = now;
        self.done += 1;
        true
    }

    /// Takes the last action back. The result is whether there was one.
    pub fn go_back(&mut self) -> bool {
        let Some(mut before) = self.done.checked_sub(1) else {
            return false;
        };
        while before > 0 && self.actions[before - 1].is_quiet() {
            before -= 1;
        }
        self.rewind();
        while self.done < before && self.go_on() {}
        true
    }

    /// Goes to the end of the day.
    pub fn go_to_end(&mut self) {
        while self.go_on() {}
    }

    /// Goes back to how the day began.
    pub fn rewind(&mut self) {
        self.now = self.first.clone();
        self.done = 0;
        self.known = news_in(&self.now);
    }

    fn last(&self) -> Option<&Action> {
        self.actions.get(self.done.checked_sub(1)?)
    }

    /// How many items of the newsreel were there before the last action.
    pub fn known_news(&self) -> usize {
        self.known
    }

    /// The way that somebody went in the last action.
    pub fn journey(&self) -> Option<&Journey> {
        self.last()?.journey.as_ref()
    }

    /// The region of the battle that was the last one to go on. If there was none yet, it is the
    /// next one.
    pub fn battle(&self) -> Option<u16> {
        let last = self.battles.iter().rfind(|it| it.0 <= self.done);
        last.or(self.battles.first()).map(|it| it.1)
    }

    /// Everything that has happened in the battle in a region on this day: how it was at first and
    /// after each order. There is also the day at the last one of them
    /// before the battle was over, when all units had come.
    pub fn battle_in(&self, region: u16) -> Option<(Vec<SavedBattle>, Day)> {
        let mut now = self.first.clone();
        let mut states: Vec<SavedBattle> = Vec::new();
        let mut last = None;
        for (number, action) in (1..).zip(&self.actions) {
            if !action.changes.iter().all(|it| it.apply(&mut now).is_some()) {
                break;
            }
            if !self.battles.contains(&(number, region)) {
                continue;
            }
            if let Some(state) = battle_in(&now, region) {
                states.push(SavedBattle::deserialize(state).ok()?);
                // After the battle, those who were killed are gone.
                if last.is_none() || states.last().is_some_and(|it| !it.is_resolved) {
                    last = Some(now.clone());
                }
            }
        }
        let day = Day::deserialize(&last?).ok()?;
        Some((states, day))
    }

    /// The first thing that the last action has changed, such as "troops". That is for when there
    /// is no news about it.
    pub fn changed_part(&self) -> Option<&str> {
        let mut parts = self.last()?.changes.iter().filter_map(Change::part);
        parts.next()
    }
}

fn battle_in(day: &Value, region: u16) -> Option<&Value> {
    let mut battles = day.get("battles")?.as_array()?.iter();
    battles.find(|it| it.get("region").and_then(Value::as_u64) == Some(region.into()))
}

/// The numbers of all actions that change something about a battle, with its region. The first
/// action has the number 1.
fn find_battles(first: &Value, actions: &[Action]) -> Vec<(usize, u16)> {
    let battles = |day: &Value| -> Vec<Value> {
        let battles = day.get("battles").and_then(Value::as_array);
        battles.cloned().unwrap_or_default()
    };
    let mut found = Vec::new();
    let mut now = first.clone();
    for (number, action) in (1..).zip(actions) {
        let is_about = |it: &Change| it.part() == Some("battles");
        let before = action.changes.iter().any(is_about).then(|| battles(&now));
        if !action.changes.iter().all(|it| it.apply(&mut now).is_some()) {
            break;
        }
        let Some(before) = before else {
            continue;
        };
        let changed = battles(&now).into_iter().filter(|it| !before.contains(it));
        let regions = changed.filter_map(|it| it.get("region")?.as_u64()?.try_into().ok());
        found.extend(regions.map(|it| (number, it)));
    }
    found
}

fn news_in(day: &Value) -> usize {
    let news = day.get("newsreel").and_then(Value::as_array);
    news.map_or(0, Vec::len)
}

/// The recording of the current day, which goes on.
#[derive(Debug)]
pub struct Recording {
    file: PathBuf,
    /// Everything as it is after the last line.
    day: Value,
    /// How long the file is.
    length: u64,
}

/// As it is in a file. Going through the text keeps numbers as short as they are there.
fn value_of(day: &Day) -> Result<Value, String> {
    let text = serde_json::to_vec(day).map_err(|it| it.to_string())?;
    serde_json::from_slice(&text).map_err(|it| it.to_string())
}

fn now() -> u64 {
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    time.map_or(0, |it| it.as_millis() as u64)
}

fn line_of(content: &impl Serialize) -> io::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(content)?;
    line.push(b'\n');
    Ok(line)
}

/// Gives a file another name, so that a new one can take its place and nothing is lost.
fn set_aside(file: &Path) -> Result<(), String> {
    let names = (1..).map(|it| file.with_extension(format!("old-{it}.jsonl")));
    let free = names.into_iter().find(|it| !it.exists());
    let Some(free) = free else {
        return Ok(());
    };
    fs::rename(file, free).map_err(|error| cannot_write(file, error))
}

fn cannot_write(file: &Path, error: io::Error) -> String {
    format!("{} can't be written: {error}", file.display())
}

impl Recording {
    pub fn file(saves: &Path, date: Date) -> PathBuf {
        let name = Path::new(&date.file_name()).with_extension("jsonl");
        saves.join(FOLDER).join(name)
    }

    /// Goes on with the recording of a day, or begins it if there is none. `saves` is the folder
    /// for saved games. A file that can't be used is still there after that, with another name.
    pub fn open(saves: &Path, day: &Day) -> Result<Self, String> {
        let file = Self::file(saves, day.date);
        let content = match Content::read(&file) {
            Ok(Some(content)) if content.start.date == day.date => content,
            _ => return Self::begin(saves, day),
        };
        let Some(Some(last)) = content.play().last() else {
            return Self::begin(saves, day);
        };
        let mut recording = Self {
            file,
            day: last,
            length: content.length,
        };
        recording.cut()?;
        recording.write(day, None, true)?;
        Ok(recording)
    }

    /// Begins the recording of a day.
    pub fn begin(saves: &Path, day: &Day) -> Result<Self, String> {
        let file = Self::file(saves, day.date);
        // There can be one from before if somebody has gone back to an earlier day.
        if file.exists() {
            set_aside(&file)?;
        }
        let start = Start {
            version: VERSION,
            date: day.date,
            time: now(),
            day: value_of(day)?,
        };
        let write = || -> io::Result<u64> {
            fs::create_dir_all(saves.join(FOLDER))?;
            let line = line_of(&start)?;
            fs::write(&file, &line)?;
            Ok(line.len() as u64)
        };
        let length = write().map_err(|error| cannot_write(&file, error))?;
        Ok(Self {
            file,
            day: start.day,
            length,
        })
    }

    /// Writes down that everything is like this now. The result takes that back, in case the
    /// change doesn't happen after all.
    pub fn add(&mut self, day: &Day, journey: Option<Journey>) -> Result<Undo, String> {
        let undo = Undo {
            day: self.day.clone(),
            length: self.length,
        };
        self.write(day, journey, false)?;
        Ok(undo)
    }

    pub fn take_back(&mut self, undo: Undo) {
        (self.day, self.length) = (undo.day, undo.length);
        // If that isn't possible now, it is before the next line.
        _ = self.cut();
    }

    fn write(
        &mut self,
        day: &Day,
        journey: Option<Journey>,
        found_later: bool,
    ) -> Result<(), String> {
        let day = value_of(day)?;
        let mut changes = Vec::new();
        compare(&self.day, &day, &mut Vec::new(), &mut changes);
        if changes.is_empty() {
            return Ok(());
        }
        let action = Action {
            time: now(),
            found_later,
            journey,
            changes,
        };
        // There can be a part of a line that couldn't be written.
        self.cut()?;
        let write = || -> io::Result<u64> {
            let line = line_of(&action)?;
            let mut file = OpenOptions::new().append(true).open(&self.file)?;
            file.write_all(&line)?;
            Ok(line.len() as u64)
        };
        self.length += write().map_err(|error| cannot_write(&self.file, error))?;
        self.day = day;
        Ok(())
    }

    /// Takes everything away that comes after the last line.
    fn cut(&self) -> Result<(), String> {
        let cut = || -> io::Result<()> {
            let file: File = OpenOptions::new().write(true).open(&self.file)?;
            if file.metadata()?.len() > self.length {
                file.set_len(self.length)?;
            }
            Ok(())
        };
        cut().map_err(|error| cannot_write(&self.file, error))
    }
}

/// How a recording was before the last action.
pub struct Undo {
    day: Value,
    length: u64,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{
        battle_saves::SavedWarrior,
        data_folder::{self, tests::Folder},
        day::tests::SPOT,
        game::{Game, tests::founded_game},
        meetings::tests::{HERE, met},
    };

    fn file(folder: &Folder, date: Date) -> PathBuf {
        Recording::file(&data_folder::saves(&folder.0), date)
    }

    fn content(folder: &Folder) -> Content {
        Content::read(&file(folder, Date::FIRST)).unwrap().unwrap()
    }

    fn days(content: &Content) -> Vec<Day> {
        let days = content.play().map(|it| serde_json::from_value(it.unwrap()));
        days.collect::<Result<_, _>>().unwrap()
    }

    /// Somebody else joins the country, which is possible as often as one likes.
    fn add_person(game: &mut Game) {
        game.change(|day| day.add_person("Tom Hale", "General", "Army"))
            .unwrap();
    }

    #[test]
    fn finds_every_change() {
        let values = [
            json!({"a": 1, "list": [1, 2, 3, 4], "in": {"x": 0.1, "y": null}}),
            json!({"a": 1, "list": [1, 4], "in": {"x": 0.2}}),
            json!({"b": [], "list": [1, 5, {"c": 1}, 4], "in": {"x": 0.2, "y": 2}}),
            json!({"b": [1], "list": [1, 5, {"c": 2}, 4], "in": [3]}),
            json!([1, 2]),
            json!([2]),
            json!([]),
        ];
        for old in &values {
            for new in &values {
                let mut changes = Vec::new();
                compare(old, new, &mut Vec::new(), &mut changes);
                let mut now = old.clone();
                let text = serde_json::to_string(&changes).unwrap();
                let changes: Vec<Change> = serde_json::from_str(&text).unwrap();
                assert!(changes.iter().all(|it| it.apply(&mut now).is_some()));
                assert_eq!(now, *new);
            }
        }
        // It only has what is different.
        let mut changes = Vec::new();
        compare(&values[0], &values[1], &mut Vec::new(), &mut changes);
        assert_eq!(changes.len(), 3);
        let misfit = Change::Splice {
            way: Vec::new(),
            at: 1,
            gone: 5,
            new: Vec::new(),
        };
        assert_eq!(misfit.apply(&mut json!([1, 2])), None);
    }

    #[test]
    fn every_action_can_be_played_again() {
        let folder = Folder::new("recording");
        let mut game = founded_game(&folder);
        let mut expected = vec![Day::new(Date::FIRST), game.day().clone()];
        game.change(|day| day.raise_militia(day.cities[0].id, 100, SPOT))
            .unwrap();
        expected.push(game.day().clone());
        let unit = Unit::Troop(game.day().troops[0].id);
        let route = [SPOT, SPOT + Vec2::X, SPOT + Vec2::new(1.0, 2.123)];
        let journey = Journey::new(unit, &route);
        game.change_on_the_way(journey.clone(), |day| {
            day.move_unit(unit, route[2], 0.0, None, 31.7)
        })
        .unwrap();
        expected.push(game.day().clone());
        game.change(|day| day.dismiss(unit)).unwrap();
        expected.push(game.day().clone());
        // What isn't possible isn't an action, and neither is what changes nothing.
        assert!(game.change(|day| day.dismiss(unit)).is_err());
        game.change(|_| Ok(())).unwrap();

        let recorded = content(&folder);
        assert_eq!(days(&recorded), expected);
        let journeys: Vec<_> = recorded
            .actions
            .iter()
            .map(|it| it.journey.clone())
            .collect();
        assert_eq!(journeys, [None, None, Some(journey), None]);

        // The next day has a file of its own, which begins with how it began.
        game.end_day().unwrap();
        let start = game.day().clone();
        add_person(&mut game);
        let next = Content::read(&file(&folder, start.date)).unwrap().unwrap();
        assert_eq!(days(&next), [start, game.day().clone()]);
        assert_eq!(days(&content(&folder)), expected);
    }

    #[test]
    fn orders_in_a_battle_are_played_together() {
        let folder = Folder::new("recording-battle");
        let mut game = founded_game(&folder);
        game.change(|day| {
            *day = met().0;
            Ok(())
        })
        .unwrap();
        let order = |game: &mut Game, round: u32| {
            let battle = SavedBattle {
                region: HERE.unwrap(),
                round,
                attacks: 0,
                name: None,
                winner: None,
                is_resolved: false,
                countries: game.day().countries.iter().map(|it| it.id).collect(),
                turn: game.day().countries[0].id,
                scale: 5.0,
                units: [0, 2]
                    .map(|it| SavedWarrior {
                        unit: Unit::Troop(game.day().troops[it].id).into(),
                        place: SPOT.into(),
                        movement: 10.0,
                        has_fought: false,
                        is_entrenched: false,
                        members: None,
                        volleys: None,
                        cannons: None,
                        has_surrendered: false,
                        part_of: None,
                        has_acted: false,
                        is_inside: false,
                        fort: None,
                        heading: None,
                    })
                    .to_vec(),
            };
            game.change(|day| {
                day.save_battle(battle);
                Ok(())
            })
            .unwrap();
        };
        for round in 1..=4 {
            order(&mut game, round);
        }
        let before = game.day().clone();
        game.change(|day| {
            day.end_battle(HERE.unwrap());
            Ok(())
        })
        .unwrap();
        let saves = data_folder::saves(&folder.0);
        let mut playback = Playback::open(&saves, Date::FIRST).unwrap().unwrap();
        let mut done = Vec::new();
        while playback.go_on() {
            done.push(playback.done());
        }
        let count = playback.count();
        // The beginning and the end of the battle are actions of their own.
        assert_eq!(done[done.len() - 2..], [count - 4, count]);
        assert_eq!(playback.day().unwrap(), *game.day());
        assert!(playback.go_back());
        assert_eq!(playback.done(), count - 4);
        assert_eq!(playback.day().unwrap().battles[0].round, 1);

        // The battle itself has all of them.
        assert_eq!(playback.battle(), HERE);
        playback.rewind();
        assert_eq!(playback.battle(), HERE);
        let (states, day) = playback.battle_in(HERE.unwrap()).unwrap();
        let rounds: Vec<_> = states.iter().map(|it| (it.round, it.is_resolved)).collect();
        let expected = [(1, false), (2, false), (3, false), (4, false), (4, true)];
        assert_eq!(rounds, expected);
        // It has everybody who was killed in it.
        assert_eq!(day, before);
        assert!(playback.battle_in(1).is_none());
    }

    #[test]
    fn it_goes_on_when_the_game_does() {
        let folder = Folder::new("recording-goes-on");
        let game = founded_game(&folder);
        let count = |folder: &Folder| content(folder).actions.len();
        assert_eq!(count(&folder), 1);
        drop(game);
        let mut game = Game::open(&folder.0).unwrap();
        assert_eq!(count(&folder), 1);
        add_person(&mut game);
        assert_eq!(count(&folder), 2);

        // The computer went off in the middle of a line.
        let first = file(&folder, Date::FIRST);
        let whole = fs::read(&first).unwrap();
        fs::write(&first, [&whole, &b"{\"time\": 1"[..]].concat()).unwrap();
        let mut game = Game::open(&folder.0).unwrap();
        assert_eq!(fs::read(&first).unwrap(), whole);
        add_person(&mut game);

        // Without the last action, it finds out what is missing.
        let last = game.day().clone();
        fs::write(&first, whole).unwrap();
        let game = Game::open(&folder.0).unwrap();
        let recorded = content(&folder);
        assert!(recorded.actions[2].found_later && !recorded.actions[1].found_later);
        assert_eq!(days(&recorded).last(), Some(&last));
        drop(game);

        // Older games have none, and a damaged one is kept.
        for damage in [None, Some("damaged\n")] {
            match damage {
                Some(damage) => fs::write(&first, damage).unwrap(),
                None => fs::remove_file(&first).unwrap(),
            }
            drop(Game::open(&folder.0).unwrap());
            assert_eq!(days(&content(&folder)), std::slice::from_ref(&last));
        }
        let old = first.with_extension("old-1.jsonl");
        assert_eq!(fs::read_to_string(old).unwrap(), "damaged\n");
    }

    #[test]
    fn what_could_not_be_saved_is_not_in_it() {
        let folder = Folder::new("recording-undone");
        let mut game = founded_game(&folder);
        let saved = data_folder::saves(&folder.0).join("Days");
        let away = folder.0.join("away");
        fs::rename(&saved, &away).unwrap();
        fs::write(&saved, "").unwrap();
        let result = game.change(|day| day.add_person("Tom Hale", "General", "Army"));
        assert!(result.is_err());
        assert_eq!(content(&folder).actions.len(), 1);
        fs::remove_file(&saved).unwrap();
        fs::rename(&away, &saved).unwrap();
        add_person(&mut game);
        assert_eq!(days(&content(&folder)).last(), Some(game.day()));

        // Nothing changes that can't be recorded.
        let first = file(&folder, Date::FIRST);
        fs::remove_file(&first).unwrap();
        fs::create_dir(&first).unwrap();
        let before = game.day().clone();
        let result = game.change(|day| day.add_person("Tom Hale", "General", "Army"));
        assert!(result.unwrap_err().contains("couldn't be saved"));
        assert_eq!(*game.day(), before);
    }
}
