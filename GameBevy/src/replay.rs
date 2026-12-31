//! The replay: the days of the game, played again on the map, one action after the other. The
//! button for it is in the footer, and so are its controls.
//!
//! As long as there is one, the real game is set aside, and a picture of it takes its place. All
//! that shows the game goes on with that as usual, so the player can look around and click on
//! things, but nothing can change. `recording.rs` knows what has happened. Units go the way that
//! they went then, and everything else is just there. A battle is only news here, but the player can
//! watch it on its own map (`battle_replay.rs`).

use std::mem;

use bevy::{
    ecs::system::SystemParam,
    input_focus::InputFocus,
    prelude::*,
    text::LineBreak,
    time::Real,
    ui_widgets::{Activate, SliderRange, SliderThumb, SliderValue, ValueChange},
};
use world_view_bevy::{
    Step as Phase,
    camera::{Shot, Viewpoint},
    controls::Keys,
    map::WorldMap,
    models::Model,
    region::RegionId,
    region_view::RegionView,
    roads::Bridge,
    sight::height_at,
    widgets::{Fill, MUTED, PAPER, bold, pill_button, slider, text},
};

use crate::{
    battle::{Change, Next, PutAway},
    battle_replay::Film,
    calendar::Date,
    day::Day,
    dialogs::{DialogKeys, Opener},
    footer,
    game::Game,
    header,
    ids::SomeId,
    menus::{Menu, ShowMenus},
    people::{ShowPeople, Somebody},
    radial::Selected,
    recording::Playback,
    walks::Walk,
};

/// How long it waits after each action, in seconds. If somebody goes somewhere, it also waits
/// until they are there.
pub const PAUSE: f32 = 1.6;

/// How many times as fast it can be.
pub const SPEEDS: [f32; 3] = [1.0, 2.0, 4.0];

/// How many pieces of news it tells about a single action.
const MOST_NEWS: usize = 3;

/// How far from the edges of the map's part of the window something has to be so that the player
/// sees it well, in window pixels.
const MARGIN: f32 = 60.0;

/// How much of the map is in view from the upper to the lower edge, in map pixels, when the first
/// action is shown. From further away, nobody would see it. After that, it is up to the player.
const CLOSE: f32 = 60.0;

/// How much more of the map than a whole way is in view, if that is too long for the window.
const ROOM: f32 = 1.6;

pub struct ReplayPlugin;

impl Plugin for ReplayPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Presses>()
            .add_systems(
                Update,
                (
                    (
                        use_keys.run_if(resource_exists::<Replay>),
                        use_presses,
                        go_on.run_if(resource_exists::<Replay>),
                    )
                        .chain()
                        .run_if(resource_exists::<Game>)
                        .run_if(resource_exists::<WorldMap>)
                        .run_if(resource_exists::<Viewpoint>)
                        // Everything else that the Escape key closes goes first.
                        .before(Phase::Navigate)
                        .before(ShowMenus)
                        .before(DialogKeys)
                        .before(ShowPeople),
                    show_controls.run_if(resource_exists_and_changed::<Replay>),
                ),
            )
            .add_observer(slide);
    }
}

/// Marks a part of the footer that isn't there during a replay. It has to be displayed as a
/// flexbox otherwise.
#[derive(Component)]
pub struct NotInReplay;

/// Where the controls are during a replay.
#[derive(Component)]
struct Place;

/// The button that begins one.
#[derive(Component)]
#[require(Opener)]
struct ReplayButton;

/// What the player can do.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
enum Press {
    Begin,
    /// Goes to how a day began. For the day before, that is only so if this one has just begun.
    DayBack,
    DayForward,
    /// Goes to the day with this number.
    Day(usize),
    /// Takes the last action back.
    Back,
    /// Shows the next one.
    Forward,
    PlayOrPause,
    Speed,
    /// Plays a battle of the day again, on its own map.
    Watch,
    Leave,
}

/// What they want to do in the next frame.
#[derive(Resource, Default)]
struct Presses(Vec<Press>);

#[derive(Resource)]
struct Replay {
    /// The real game.
    kept: Game,
    /// What the player saw before.
    shot: Shot,
    days: Vec<Date>,
    /// Which one of them it is now.
    number: usize,
    /// There is none if that day can't be shown.
    playback: Option<Playback>,
    /// What has just happened.
    caption: String,
    is_playing: bool,
    /// Which one of the speeds.
    speed: usize,
    /// Whether it has flown to an action already.
    is_close: bool,
    /// How long ago the last action was, in seconds.
    waited: f32,
}

impl Replay {
    /// Goes to the beginning of a day.
    fn open(&mut self, number: usize) {
        self.number = number;
        self.playback = None;
        let Some(date) = self.days.get(number) else {
            return;
        };
        match self.kept.playback(*date) {
            Ok(playback) => self.playback = Some(playback),
            Err(why) => self.caption = why,
        }
    }

    /// Goes on by one action, or to the next day after the last one. The result is whether there
    /// was anything.
    fn step(&mut self) -> bool {
        if self.playback.as_mut().is_some_and(Playback::go_on) {
            return true;
        }
        let is_last = self.is_last_day();
        if !is_last {
            self.open(self.number + 1);
        }
        !is_last
    }

    fn step_back(&mut self) {
        if self.playback.as_mut().is_some_and(Playback::go_back) || self.number == 0 {
            return;
        }
        self.open(self.number - 1);
        if let Some(playback) = &mut self.playback {
            playback.go_to_end();
        }
    }

    fn is_last_day(&self) -> bool {
        self.number + 1 >= self.days.len()
    }

    fn is_at_end(&self) -> bool {
        let is_done = |it: &Playback| it.done() == it.count();
        self.is_last_day() && self.playback.as_ref().is_none_or(is_done)
    }

    fn speed(&self) -> f32 {
        SPEEDS[self.speed]
    }
}

/// Adds the button that begins a replay to the footer.
pub fn spawn_replay_button(footer: &mut ChildSpawnerCommands) {
    footer
        .spawn((ReplayButton, Press::Begin, pill_button()))
        .with_child(text("Replay", 13.0, PAPER))
        .observe(press);
}

/// Adds the place for the controls. It is empty until there is a replay.
pub fn spawn_place(footer: &mut ChildSpawnerCommands) {
    let place = Node {
        display: Display::None,
        flex_grow: 1.0,
        flex_basis: px(0),
        min_width: px(0),
        height: percent(100),
        align_items: AlignItems::Center,
        column_gap: px(8),
        ..default()
    };
    footer.spawn((Place, place));
}

/// Which text of the controls this is.
#[derive(Component, Clone, Copy, PartialEq)]
enum Label {
    /// What the button for playing does.
    Play,
    Speed,
    Caption,
    /// How many of the actions of the day have been done.
    Count,
}

/// Marks the slider for the days, and its parts.
#[derive(Component, Clone, Copy)]
struct DaySlider;

fn spawn_controls(place: &mut ChildSpawnerCommands, days: usize) {
    let line = || {
        let whole = Node {
            flex_shrink: 0.0,
            ..default()
        };
        (whole, TextLayout::linebreak(LineBreak::NoWrap))
    };
    let spawn_button = |place: &mut ChildSpawnerCommands, press_: Press, words: &str| {
        let mut pill = place.spawn((press_, pill_button()));
        pill.entry::<Node>()
            .and_modify(|mut node| node.flex_shrink = 0.0);
        pill.with_children(|pill| {
            let words = (text(words, 13.0, PAPER), line());
            match press_ {
                Press::PlayOrPause => _ = pill.spawn((Label::Play, words)),
                Press::Speed => _ = pill.spawn((Label::Speed, words)),
                _ => _ = pill.spawn(words),
            }
        })
        .observe(press);
    };
    if days > 1 {
        spawn_button(place, Press::DayBack, "Day back");
        let width = Node {
            width: px(130),
            flex_shrink: 1.0,
            ..default()
        };
        place.spawn(width).with_children(|it| {
            let range = SliderRange::new(1.0, days as f32);
            it.spawn(slider(range, 1.0, 0, DaySlider));
        });
        spawn_button(place, Press::DayForward, "Day forward");
    }
    spawn_button(place, Press::Back, "Back");
    spawn_button(place, Press::PlayOrPause, "Pause");
    spawn_button(place, Press::Forward, "Forward");
    spawn_button(place, Press::Speed, "1×");
    // What doesn't fit is cut off.
    let cut = Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        min_width: px(0),
        margin: UiRect::left(px(4)),
        overflow: Overflow::clip_x(),
        ..default()
    };
    place
        .spawn(cut)
        .with_child((Label::Caption, bold("", 13.0, PAPER), line()));
    place.spawn((Label::Count, text("", 13.0, MUTED), line()));
    spawn_button(place, Press::Watch, "Watch the battle");
    spawn_button(place, Press::Leave, "Leave the replay");
}

/// The battle that was in a region on the day of the replay, with everybody who was in it.
pub fn film(world: &World, region: u16) -> Option<(Film, Day)> {
    let replay = world.get_resource::<Replay>()?;
    let (states, mut day) = replay.playback.as_ref()?.battle_in(region)?;
    replay.kept.fit(&mut day, world.get_resource::<WorldMap>()?);
    let mut battles = day.battles.iter_mut();
    // It wouldn't be on the map otherwise.
    battles.find(|it| it.region == region)?.is_resolved = false;
    Some((Film::new(states, &day)?, day))
}

/// Says something in place of what has just happened.
pub fn say(world: &mut World, words: &str) {
    if let Some(mut replay) = world.get_resource_mut::<Replay>() {
        replay.caption = words.into();
    }
}

fn press(
    activate: On<Activate>,
    buttons: Query<&Press>,
    mut presses: ResMut<Presses>,
    mut focus: ResMut<InputFocus>,
) {
    if let Ok(press) = buttons.get(activate.event_target()) {
        presses.0.push(*press);
        // The keys are for the map and for the replay again.
        focus.clear();
    }
}

fn slide(
    change: On<ValueChange<f32>>,
    sliders: Query<(), With<DaySlider>>,
    replay: Option<Res<Replay>>,
    mut presses: ResMut<Presses>,
) {
    let Some(replay) = replay.filter(|_| sliders.contains(change.source)) else {
        return;
    };
    let number = (change.value.round() as usize).clamp(1, replay.days.len()) - 1;
    if number != replay.number {
        presses.0.push(Press::Day(number));
    }
}

/// The space bar plays and pauses, the keys with the comma and the period go back and forward, and
/// the Escape key leaves, unless there is something else that it closes.
fn use_keys(
    keys: Keys,
    focus: Res<InputFocus>,
    selected: Res<Selected>,
    menus: Query<&Menu>,
    mut presses: ResMut<Presses>,
) {
    // A button with the focus uses the space bar itself.
    if keys.just_pressed(KeyCode::Space) && focus.get().is_none() {
        presses.0.push(Press::PlayOrPause);
    }
    if keys.just_pressed(KeyCode::Comma) {
        presses.0.push(Press::Back);
    }
    if keys.just_pressed(KeyCode::Period) {
        presses.0.push(Press::Forward);
    }
    let is_busy = selected.0.is_some() || menus.iter().any(|it| it.is_open);
    if keys.just_pressed(KeyCode::Escape) && !is_busy {
        presses.0.push(Press::Leave);
    }
}

/// What shows the game.
#[derive(SystemParam)]
struct Stage<'w, 's> {
    game: ResMut<'w, Game>,
    map: Res<'w, WorldMap>,
    viewpoint: ResMut<'w, Viewpoint>,
    window: Option<Single<'w, 's, &'static Window>>,
    figures: Query<
        'w,
        's,
        (
            Entity,
            &'static Somebody,
            &'static Model,
            Option<&'static Walk>,
        ),
    >,
    bridges: Query<'w, 's, &'static Bridge>,
    commands: Commands<'w, 's>,
}

impl Stage<'_, '_> {
    /// Shows everything as it is in the replay now. If that is because an action has just
    /// happened, it is brought into view, and whoever went somewhere does that again.
    fn show(&mut self, replay: &mut Replay, has_happened: bool) {
        replay.waited = 0.0;
        let Some(playback) = &replay.playback else {
            // The caption says why.
            return;
        };
        let mut day = match playback.day() {
            Ok(day) => day,
            Err(why) => {
                replay.caption = why;
                return;
            }
        };
        replay.caption = caption(playback, &day);
        if has_happened {
            let places = self.places(playback, &day);
            self.look_at(&places, !replay.is_close);
            replay.is_close |= !places.is_empty();
            self.send(playback, &day, replay.speed());
        }
        replay.kept.fit(&mut day, &self.map);
        *self.game = replay.kept.picture(day);
    }

    /// Where the last action was, as map positions.
    fn places(&self, playback: &Playback, day: &Day) -> Vec<Vec2> {
        if let Some(journey) = playback.journey() {
            let route: Vec<_> = journey.route().collect();
            return route
                .first()
                .into_iter()
                .chain(route.last())
                .copied()
                .collect();
        }
        if playback.done() == 0 {
            return Vec::new();
        }
        let news = day.newsreel.iter().skip(playback.known_news());
        let mut places = news.filter_map(|news| {
            let subject = news.subject.and_then(|it| place_of(day, it));
            subject.or_else(|| self.game.middle_of(news.region?))
        });
        places.next().into_iter().collect()
    }

    /// Flies there, unless the player sees all of it already. The first time, it also goes closer.
    fn look_at(&mut self, places: &[Vec2], is_first: bool) {
        let (Some(first), Some(last)) = (places.first(), places.last()) else {
            return;
        };
        let Some(size) = self.window.as_ref().map(|it| it.size()) else {
            return;
        };
        let free = Rect {
            min: Vec2::new(MARGIN, header::HEIGHT + MARGIN),
            max: size - Vec2::new(MARGIN, footer::HEIGHT + MARGIN),
        };
        let is_seen = |place: &Vec2| {
            let place = place.extend(height_at(&self.map, *place)).xzy();
            self.viewpoint.is_ahead(place) && free.contains(self.viewpoint.cursor_at(place))
        };
        let height = self.viewpoint.shot().height;
        let is_far = is_first && height > CLOSE;
        if places.iter().all(is_seen) && !is_far {
            return;
        }
        let height = if is_far { CLOSE } else { height };
        self.viewpoint.fly_to(Shot {
            center: first.midpoint(*last),
            height: height.max(ROOM * first.distance(*last)),
        });
    }

    /// Sends the figure of whoever went somewhere on the same way.
    fn send(&mut self, playback: &Playback, day: &Day, speed: f32) {
        let Some(journey) = playback.journey() else {
            return;
        };
        let figure = self.figures.iter().find(|it| journey.is_of(it.1.0));
        let Some((figure, Somebody(unit), model, walk)) = figure else {
            return;
        };
        let Some(goal) = day.unit(*unit).and_then(|it| it.place) else {
            return;
        };
        // They may still be on their way to where they have to be before that.
        let mut places = walk.map_or(vec![model.place], Walk::rest);
        places.extend(journey.route());
        places.push(goal);
        let bridges = self.bridges.iter().map(|it| it.crossing).collect();
        let walk = Walk::new(places, bridges).hurried(speed);
        self.commands.entity(figure).insert(walk);
    }
}

/// Where something is, as a map position.
fn place_of(day: &Day, id: SomeId) -> Option<Vec2> {
    let mut units = day.units().filter(|it| SomeId::from(it.unit) == id);
    if let Some(unit) = units.next() {
        return unit.place;
    }
    let cities = day.cities.iter().map(|it| (it.id.into(), it.place()));
    let buildings = day.buildings.iter().map(|it| (it.id.into(), it.place()));
    let mut all = cities.chain(buildings);
    all.find(|it: &(SomeId, Vec2)| it.0 == id).map(|it| it.1)
}

/// What the last action was. The news about it says that, if there is any.
fn caption(playback: &Playback, day: &Day) -> String {
    if playback.done() == 0 {
        return match playback.count() {
            0 => "Nothing is recorded for this day".into(),
            _ => "The day begins".into(),
        };
    }
    let news = day.newsreel.iter().skip(playback.known_news());
    let news: Vec<_> = news.map(|it| it.headline(day)).collect();
    if !news.is_empty() {
        let mut words = news[..news.len().min(MOST_NEWS)].join("  \u{b7}  ");
        if news.len() > MOST_NEWS {
            words += &format!("  \u{b7}  {} more", news.len() - MOST_NEWS);
        }
        return words;
    }
    let what = match playback.changed_part() {
        Some("battles") => return "A battle goes on".into(),
        Some("countries" | "player") => "A country",
        Some("people") => "Somebody",
        Some("cities") => "A city",
        Some("troops") => "A troop",
        Some("ships") => "A ship",
        Some("armies") => "An army",
        Some("buildings") => "A building",
        Some("roads" | "bridges") => "A road",
        _ => "Something",
    };
    format!("{what} changes")
}

/// Does everything that the player wants. The keys and buttons only say what that is.
fn use_presses(
    mut presses: ResMut<Presses>,
    mut replay: Option<ResMut<Replay>>,
    mut stage: Stage,
    mut next: ResMut<Next>,
    mut view: Option<ResMut<RegionView>>,
    place: Option<Single<(Entity, &mut Node, &mut Visibility), With<Place>>>,
    mut others: Query<(&mut Node, &mut Visibility), (With<NotInReplay>, Without<Place>)>,
) {
    if presses.0.is_empty() {
        return;
    }
    let mut has_replay = replay.is_some();
    let mut place = place.map(Single::into_inner);
    let mut show_place = |commands: &mut Commands, days: Option<usize>| {
        let look = |is_shown| match is_shown {
            true => (Display::Flex, Visibility::Inherited),
            false => (Display::None, Visibility::Hidden),
        };
        if let Some((place, node, visibility)) = &mut place {
            (node.display, **visibility) = look(days.is_some());
            let mut place = commands.entity(*place);
            place.despawn_children();
            if let Some(days) = days {
                place.with_children(|place| spawn_controls(place, days));
            }
        }
        for (mut node, mut visibility) in &mut others {
            (node.display, *visibility) = look(days.is_none());
        }
    };
    for press in mem::take(&mut presses.0) {
        if press == Press::Begin {
            if has_replay || stage.game.day().missing().is_some() {
                continue;
            }
            has_replay = true;
            // Whatever is about the real game goes away.
            stage.commands.trigger(PutAway);
            if let Some(view) = &mut view {
                view.offered = None;
            }
            let picture = stage.game.picture(stage.game.day().clone());
            let mut new = Replay {
                days: stage.game.days(),
                kept: mem::replace(&mut *stage.game, picture),
                shot: stage.viewpoint.shot(),
                number: 0,
                playback: None,
                caption: String::new(),
                is_playing: true,
                speed: 0,
                is_close: false,
                waited: 0.0,
            };
            new.open(0);
            stage.show(&mut new, false);
            show_place(&mut stage.commands, Some(new.days.len()));
            stage.commands.insert_resource(new);
            continue;
        }
        let Some(replay) = replay.as_deref_mut().filter(|_| has_replay) else {
            continue;
        };
        match press {
            Press::Begin => {}
            Press::DayBack => {
                let has_begun = replay.playback.as_ref().is_some_and(|it| it.done() > 0);
                let number = match has_begun {
                    true => replay.number,
                    false => replay.number.saturating_sub(1),
                };
                replay.open(number);
                stage.show(replay, false);
            }
            Press::DayForward => {
                if !replay.is_last_day() {
                    replay.open(replay.number + 1);
                } else if let Some(playback) = &mut replay.playback {
                    playback.go_to_end();
                }
                stage.show(replay, false);
            }
            Press::Day(number) => {
                replay.open(number);
                stage.show(replay, false);
            }
            Press::Back => {
                replay.is_playing = false;
                replay.step_back();
                stage.show(replay, false);
            }
            Press::Forward => {
                replay.is_playing = false;
                if replay.step() {
                    stage.show(replay, true);
                }
            }
            Press::PlayOrPause => {
                replay.is_playing = !replay.is_playing;
                if replay.is_playing && replay.is_at_end() {
                    replay.open(0);
                    stage.show(replay, false);
                }
            }
            Press::Watch => {
                let region = replay.playback.as_ref().and_then(Playback::battle);
                if let Some(region) = region.and_then(RegionId::from_raw) {
                    replay.is_playing = false;
                    next.0 = Some(Change::Watch(region));
                }
            }
            Press::Speed => replay.speed = (replay.speed + 1) % SPEEDS.len(),
            Press::Leave => {
                has_replay = false;
                stage.commands.trigger(PutAway);
                let picture = stage.game.picture(replay.kept.day().clone());
                *stage.game = mem::replace(&mut replay.kept, picture);
                stage.viewpoint.fly_to(replay.shot);
                show_place(&mut stage.commands, None);
                stage.commands.remove_resource::<Replay>();
            }
        }
    }
}

/// Goes on with the next action when it is time for that.
fn go_on(time: Res<Time<Real>>, mut replay: ResMut<Replay>, mut stage: Stage) {
    // Without this, the controls would look different in every frame.
    let quiet = replay.bypass_change_detection();
    if !quiet.is_playing || !stage.game.is_picture() {
        return;
    }
    quiet.waited += time.delta_secs() * quiet.speed();
    if quiet.waited < PAUSE || stage.figures.iter().any(|it| it.3.is_some()) {
        return;
    }
    let replay = &mut *replay;
    if replay.step() {
        stage.show(replay, true);
    }
    // At the end, everything stays as it is.
    replay.is_playing = !replay.is_at_end();
}

fn show_controls(
    replay: Res<Replay>,
    mut labels: Query<(&Label, &mut Text)>,
    mut buttons: Query<(&Press, &mut Node), Without<DaySlider>>,
    sliders: Query<Entity, (With<DaySlider>, With<SliderValue>)>,
    mut parts: Query<
        (&mut Node, Has<Fill>),
        (With<DaySlider>, Or<(With<Fill>, With<SliderThumb>)>),
    >,
    mut commands: Commands,
) {
    for (label, mut words) in &mut labels {
        let now = match label {
            Label::Play if replay.is_playing => "Pause".into(),
            Label::Play => "Play".into(),
            Label::Speed => format!("{}×", replay.speed()),
            Label::Caption => replay.caption.clone(),
            Label::Count => match &replay.playback {
                Some(it) if it.count() > 0 => format!("{} of {}", it.done(), it.count()),
                _ => String::new(),
            },
        };
        words.set_if_neq(Text(now));
    }
    // On most days, there is no battle.
    let battle = replay.playback.as_ref().and_then(Playback::battle);
    for (_, mut node) in buttons.iter_mut().filter(|it| *it.0 == Press::Watch) {
        node.display = match battle {
            Some(_) => Display::Flex,
            None => Display::None,
        };
    }
    for slider in &sliders {
        let value = SliderValue((replay.number + 1) as f32);
        commands.entity(slider).insert(value);
    }
    let last = replay.days.len().saturating_sub(1).max(1);
    let share = percent(100.0 * replay.number as f32 / last as f32);
    for (mut node, is_fill) in &mut parts {
        match is_fill {
            true => node.width = share,
            false => node.left = share,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf, time::Duration};

    use super::*;
    use crate::{
        data_folder::{self, tests::Folder},
        day::tests::SPOT,
        dialogs::tests::{click, find, words_in},
        founding::tests::{app, day, press_on_map, step},
        game::{can_change, tests::founded_game},
        units::Unit,
    };

    const GOAL: Vec2 = Vec2::new(24.0, 64.0);

    /// Two days. On the first one, the leader goes somewhere and somebody else joins the country.
    /// On the second one, somebody else does.
    fn play_two_days(folder: &Folder) -> Vec<Day> {
        let mut game = founded_game(folder);
        let mut days = vec![Day::new(Date::FIRST), game.day().clone()];
        let leader = Unit::Person(game.day().people[0].id);
        let journey = crate::recording::Journey::new(leader, &[SPOT, GOAL]);
        game.change_on_the_way(journey, |day| day.move_unit(leader, GOAL, 0.0, None, 31.0))
            .unwrap();
        days.push(game.day().clone());
        let join = |game: &mut Game, name: &str| {
            game.change(|day| day.add_person(name, "General", "Army"))
                .unwrap();
        };
        join(&mut game, "Tom Hale");
        days.push(game.day().clone());
        game.end_day().unwrap();
        days.push(game.day().clone());
        join(&mut game, "Ann Reed");
        days.push(game.day().clone());
        days
    }

    fn ready(folder: &Folder) -> App {
        with_replay(app(folder))
    }

    fn with_replay(mut app: App) -> App {
        app.add_plugins(ReplayPlugin);
        app.world_mut()
            .commands()
            .spawn(Node::default())
            .with_children(|footer| {
                footer
                    .spawn((NotInReplay, Node::default()))
                    .with_children(spawn_replay_button);
                spawn_place(footer);
            });
        app.update();
        app
    }

    fn button(app: &mut App, press: Press) -> Entity {
        let world = app.world_mut();
        let mut buttons = world.query::<(Entity, &Press)>();
        let found = buttons.iter(world).find(|it| *it.1 == press);
        found.unwrap().0
    }

    fn click_on(app: &mut App, press: Press) {
        let button = button(app, press);
        click(app, button);
    }

    fn label(app: &mut App, label: Label) -> String {
        let world = app.world_mut();
        let mut labels = world.query::<(&Label, &Text)>();
        let found = labels.iter(world).find(|it| *it.0 == label);
        found.unwrap().1.0.clone()
    }

    fn is_live(app: &mut App) -> bool {
        app.world_mut().run_system_cached(can_change).unwrap()
    }

    fn is_playing(app: &App) -> bool {
        app.world().resource::<Replay>().is_playing
    }

    fn wait(app: &mut App, seconds: f32) {
        for _ in 0..(seconds * 20.0) as usize {
            let mut time = app.world_mut().resource_mut::<Time<Real>>();
            time.advance_by(Duration::from_millis(50));
            app.update();
        }
    }

    /// Everything that is saved, so that nothing gets lost unnoticed.
    fn files(folder: &Folder) -> Vec<(PathBuf, Vec<u8>)> {
        let saves = data_folder::saves(&folder.0);
        let folders = [saves.clone(), saves.join("Days"), saves.join("Recordings")];
        let entries = folders.iter().flat_map(|it| fs::read_dir(it).unwrap());
        let files = entries
            .map(|it| it.unwrap().path())
            .filter(|it| it.is_file());
        let files = files.map(|it| (it.clone(), fs::read(it).unwrap()));
        let mut files: Vec<_> = files.collect();
        files.sort();
        files
    }

    #[test]
    fn steps_go_through_all_days() {
        let folder = Folder::new("replay-steps");
        let days = play_two_days(&folder);
        let mut app = ready(&folder);
        let saved = files(&folder);
        assert!(is_live(&mut app));
        click_on(&mut app, Press::Begin);
        assert_eq!(day(&app), &days[0]);
        // It doesn't ask for a country, although there is none yet.
        assert_eq!(step(&app), None);
        assert!(!is_live(&mut app));
        for expected in &days[1..] {
            click_on(&mut app, Press::Forward);
            assert_eq!(day(&app), expected);
        }
        assert!(!is_playing(&app));
        assert!(label(&mut app, Label::Caption).contains("Ann Reed"));
        assert_eq!(label(&mut app, Label::Count), "1 of 1");
        click_on(&mut app, Press::Forward);
        assert_eq!(Some(day(&app)), days.last());
        for expected in days.iter().rev().skip(1) {
            press_on_map(&mut app, KeyCode::Comma);
            assert_eq!(day(&app), expected);
        }
        press_on_map(&mut app, KeyCode::Comma);
        assert_eq!(day(&app), &days[0]);

        click_on(&mut app, Press::DayForward);
        assert_eq!(day(&app), &days[4]);
        click_on(&mut app, Press::DayForward);
        assert_eq!(day(&app), &days[5]);
        click_on(&mut app, Press::DayBack);
        assert_eq!(day(&app), &days[4]);
        click_on(&mut app, Press::DayBack);
        assert_eq!(day(&app), &days[0]);
        let world = app.world_mut();
        let mut sliders = world.query_filtered::<Entity, (With<DaySlider>, With<SliderValue>)>();
        let source = sliders.single(world).unwrap();
        world.trigger(ValueChange {
            source,
            value: 2.0_f32,
            is_final: true,
        });
        app.update();
        assert_eq!(day(&app), &days[4]);
        assert_eq!(files(&folder), saved);
    }

    #[test]
    fn a_battle_can_be_watched_again() {
        use crate::battle_turns::{
            Order, Warrior,
            tests::{begun, find, go, press_button, select},
        };

        let folder = Folder::new("replay-battle");
        let mut app = begun(&folder);
        let militia = |app: &mut App| find(app, "1,000 militia");
        let start = militia(&mut app).1.place;
        select(&mut app, "1,000 militia");
        let goal = go(&mut app, Vec2::X, 4.0);
        press_button(&mut app, Order::EndTurn);
        select(&mut app, "500 light artillery");
        press_button(&mut app, Order::Entrench);
        app.world_mut().resource_mut::<Next>().0 = Some(Change::End);
        app.update();
        let moves = day(&app).troops.iter().map(|it| it.moves);
        // The others in the army of the militia haven't done anything, but they are done too.
        assert_eq!(moves.collect::<Vec<_>>(), [0.0; 3]);

        let mut app = with_replay(app);
        let saved = files(&folder);
        click_on(&mut app, Press::Begin);
        click_on(&mut app, Press::Forward);
        let shown = day(&app).clone();
        click_on(&mut app, Press::Watch);
        app.update();
        assert!(!app.world().contains_resource::<Game>());
        let size = app.world().resource::<WorldMap>().size();
        app.insert_resource(Viewpoint::new(size, size));
        let caption = |app: &App| app.world().resource::<Film>().caption().to_owned();
        assert_eq!(caption(&app), "The battle begins");
        assert!(militia(&mut app).1.place.distance(start) < 0.01);

        press_on_map(&mut app, KeyCode::Period);
        assert_eq!(caption(&app), "1,000 militia move");
        let (figure, warrior): (Entity, Warrior) = militia(&mut app);
        assert!(warrior.place.distance(goal) < 0.01);
        assert!(app.world().get::<Walk>(figure).is_some());
        let expected = [
            "Aldoria ends its turn",
            "500 light artillery entrench",
            "The battle is over",
            "The battle is over",
        ];
        for expected in expected {
            press_on_map(&mut app, KeyCode::Period);
            assert_eq!(caption(&app), expected);
        }
        for _ in 0..4 {
            press_on_map(&mut app, KeyCode::Comma);
        }
        assert_eq!(caption(&app), "The battle begins");
        let place = app.world().get::<Model>(figure).unwrap().place;
        assert!(place.distance(start) < 0.01);
        assert!(app.world().get::<Walk>(figure).is_none());

        // Orders are only for real battles.
        press_on_map(&mut app, KeyCode::Enter);
        assert_eq!(caption(&app), "The battle begins");
        // By itself, it gets to the end.
        press_on_map(&mut app, KeyCode::Space);
        wait(&mut app, 15.0);
        assert_eq!(caption(&app), "The battle is over");

        // After that, the replay of the day is where it was.
        press_on_map(&mut app, KeyCode::Escape);
        app.update();
        assert!(!app.world().contains_resource::<Film>());
        assert_eq!(day(&app), &shown);
        assert!(!is_live(&mut app));
        assert_eq!(files(&folder), saved);
        click_on(&mut app, Press::Leave);
        assert!(is_live(&mut app));
    }

    #[test]
    fn it_plays_by_itself() {
        let folder = Folder::new("replay-plays");
        let days = play_two_days(&folder);
        let mut app = ready(&folder);
        click_on(&mut app, Press::Begin);
        assert!(is_playing(&app));
        assert_eq!(label(&mut app, Label::Play), "Pause");
        wait(&mut app, 1.7);
        assert_eq!(day(&app), &days[1]);
        let leader = |app: &mut App| {
            let figure = find::<Somebody>(app);
            app.world().get::<Model>(figure).unwrap().place
        };
        assert_eq!(leader(&mut app), SPOT);
        // The next action is a way, and the figure goes along it.
        wait(&mut app, 1.7);
        assert_eq!(day(&app), &days[2]);
        let place = leader(&mut app);
        assert!(place != SPOT && place != GOAL, "{place}");
        press_on_map(&mut app, KeyCode::Space);
        wait(&mut app, 8.0);
        assert_eq!(leader(&mut app), GOAL);
        assert_eq!(day(&app), &days[2]);
        press_on_map(&mut app, KeyCode::Space);
        click_on(&mut app, Press::Speed);
        assert_eq!(label(&mut app, Label::Speed), "2×");
        wait(&mut app, 4.0);
        assert_eq!(Some(day(&app)), days.last());
        assert!(!is_playing(&app));
        // After the end, it begins again.
        click_on(&mut app, Press::PlayOrPause);
        assert_eq!(day(&app), &days[0]);
        assert!(is_playing(&app));
    }

    #[test]
    fn the_real_game_stays_as_it_is() {
        let folder = Folder::new("replay-leaves");
        let days = play_two_days(&folder);
        let mut app = ready(&folder);
        let saved = files(&folder);
        let last = days.last().unwrap();
        let place = find::<Place>(&mut app);
        let display = |app: &App| app.world().get::<Node>(place).unwrap().display;
        assert_eq!(display(&app), Display::None);
        for leave in [KeyCode::Escape, KeyCode::F1] {
            click_on(&mut app, Press::Begin);
            assert_eq!(display(&app), Display::Flex);
            click_on(&mut app, Press::Forward);
            let mut game = app.world_mut().resource_mut::<Game>();
            assert!(game.is_picture());
            assert!(game.change(|day| day.claim_region(7)).is_err());
            assert!(game.end_day().is_err());
            press_on_map(&mut app, KeyCode::KeyB);
            assert!(!crate::dialogs::tests::is_open(&mut app));
            match leave {
                KeyCode::Escape => press_on_map(&mut app, leave),
                _ => click_on(&mut app, Press::Leave),
            }
            assert!(!app.world().contains_resource::<Replay>());
            assert_eq!(display(&app), Display::None);
            assert!(words_in(&mut app, place).is_empty());
            assert_eq!(day(&app), last);
            assert_eq!(files(&folder), saved);
        }
        // It goes on like before.
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| day.add_person("Kim Lind", "General", "Army"))
            .unwrap();
        assert_ne!(files(&folder), saved);
        let after = day(&app).clone();
        assert_eq!(Game::open(&folder.0).unwrap().day(), &after);
    }

    #[test]
    fn days_without_a_recording_are_there_too() {
        let folder = Folder::new("replay-old");
        let days = play_two_days(&folder);
        let first = Date::FIRST.file_name();
        let recordings = data_folder::saves(&folder.0).join("Recordings");
        let first = recordings.join(first).with_extension("jsonl");
        for damage in [None, Some("damaged\n")] {
            match damage {
                Some(damage) => fs::write(&first, damage).unwrap(),
                None => fs::remove_file(&first).unwrap(),
            }
            let mut app = ready(&folder);
            click_on(&mut app, Press::Begin);
            // Only how it ended is known.
            assert_eq!(day(&app), &days[3]);
            assert!(label(&mut app, Label::Caption).contains("Nothing is recorded"));
            click_on(&mut app, Press::Forward);
            assert_eq!(day(&app), &days[4]);
        }
        // If nothing can be read, it says why, and goes on after that.
        let saved = data_folder::saves(&folder.0).join("Days");
        fs::write(saved.join(Date::FIRST.file_name()), "damaged").unwrap();
        let mut app = ready(&folder);
        click_on(&mut app, Press::Begin);
        assert!(label(&mut app, Label::Caption).contains("is damaged"));
        click_on(&mut app, Press::Forward);
        assert_eq!(day(&app), &days[4]);
    }
}
