//! A battle from the recording, played again. It begins from the replay of its day (`replay.rs`),
//! and goes back to that when the player leaves.
//!
//! It is on the same map as the battle was, and shows one order after the other. Units go the way
//! that they went then. Nothing can change, and nothing is saved.

use std::iter;

use bevy::{
    ecs::system::SystemParam, input_focus::InputFocus, prelude::*, time::Real, ui_widgets::Activate,
};
use world_view_bevy::{
    Step,
    controls::Keys,
    map::WorldMap,
    models::Model,
    region::RegionId,
    roads::Bridge,
    widgets::{PAPER, pill_button, text},
};

use crate::{
    battle_clash::{self, Clash, Fighting, Party, Passing},
    battle_report::in_sentence,
    battle_saves::{SavedBattle, SavedWarrior},
    battle_scene::{Combatant, sign_of},
    battle_turns::{Built, Turns, Warrior, garrison_of},
    coast,
    day::Day,
    dialogs::grouped,
    ids::{CountryId, SomeId},
    replay::{PAUSE, SPEEDS},
    units::{Info, Unit},
    walks::Walk,
};

/// How far somebody has to be from where they were before that counts as a move, on the map of the
/// world and on the one of the battle. Everything below that comes from rounding.
const MOVED: f32 = 0.002;
const MOVED_THERE: f32 = 0.05;

pub struct BattleReplayPlugin;

impl Plugin for BattleReplayPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (use_keys, go_on, show_controls)
                .chain()
                .after(Step::Navigate)
                .before(Step::Show)
                .run_if(resource_exists::<Film>)
                .run_if(resource_exists::<Turns>)
                .run_if(resource_exists::<WorldMap>),
        );
    }
}

/// Two units, with whether they have shot. The first one attacks the other. A ship can attack two at
/// once.
type Attack = [(SomeId, bool); 2];

/// The battle that is played again. It exists for as long as that is on the screen.
#[derive(Resource)]
pub struct Film {
    /// How the battle was at first and after each order, with what has just happened then, and who
    /// has attacked whom.
    steps: Vec<(SavedBattle, String, Vec<Attack>)>,
    now: usize,
    is_playing: bool,
    speed: usize,
    /// How long ago the last order was, in seconds.
    waited: f32,
}

impl Film {
    /// The `day` has everybody who was in the battle. There is no film without one.
    pub fn new(states: Vec<SavedBattle>, day: &Day) -> Option<Self> {
        let mut steps: Vec<(SavedBattle, String, Vec<Attack>)> = Vec::new();
        for state in states {
            let words = match steps.last() {
                None => "The battle begins".into(),
                Some((before, ..)) => what_happened(before, &state, day),
            };
            let attacks = steps.last().map(|it| attacks_in(&it.0, &state, day));
            match steps.last_mut() {
                // Nobody would see a difference.
                Some(last) if words.is_empty() => last.0 = state,
                _ => steps.push((state, words, attacks.unwrap_or_default())),
            }
        }
        (!steps.is_empty()).then_some(Self {
            steps,
            now: 0,
            is_playing: true,
            speed: 0,
            waited: 0.0,
        })
    }

    fn state(&self) -> &SavedBattle {
        &self.steps[self.now].0
    }

    /// What the battle is called, if it has a name.
    pub fn name(&self) -> Option<&str> {
        self.steps.last()?.0.name.as_deref()
    }

    pub fn caption(&self) -> &str {
        &self.steps[self.now].1
    }

    fn is_at_end(&self) -> bool {
        self.now + 1 == self.steps.len()
    }
}

/// What is different after an order, in words.
fn what_happened(before: &SavedBattle, now: &SavedBattle, day: &Day) -> String {
    let mut words = Vec::new();
    for fort in now.units.iter().filter(|it| it.fort.is_some()) {
        if let Some(old) = before.warrior(fort.unit) {
            what_happened_to_fort(old, fort, before, now, &mut words);
        }
    }
    let is_splitting = |unit: Unit| now.parts_of(unit) > before.parts_of(unit);
    for warrior in &now.units {
        let mut units = day.units();
        let Some(info) = units.find(|it| warrior.unit == it.unit.into()) else {
            continue;
        };
        // They are called by how many of them there were before that.
        let old = before.warrior(info.unit);
        let members = old.and_then(|it| it.members);
        let name = match (info.unit, members) {
            (Unit::Troop(id), Some(members)) => day.troop(id).map(|it| it.kind.count(members)),
            _ => None,
        };
        let name = name.unwrap_or_else(|| sign_of(&info));
        let mut say = |one: &str, many: &str| {
            let does = if is_one(&info) { one } else { many };
            words.push(format!("{name} {does}"));
        };
        if let (None, Some(whole)) = (old, warrior.part_of) {
            let [before, now] = [before, now].map(|it| {
                let mut units = it.units.iter();
                units.find(|it| it.unit == whole).and_then(|it| it.members)
            });
            let kind = match info.unit {
                Unit::Troop(id) => day.troop(id).map(|it| it.kind),
                _ => None,
            };
            if let (Some(kind), Some(before), Some(now)) = (kind, before, now) {
                let parts = [now, warrior.members.unwrap_or(0)].map(|it| grouped(it.into()));
                let whole = kind.count(before);
                words.push(format!("{whole} split into {} and {}", parts[0], parts[1]));
            }
            continue;
        }
        let Some(old) = old else {
            say("joins in", "join in");
            continue;
        };
        // The fort does everything for those inside.
        if warrior.is_inside {
            continue;
        }
        if old.is_inside {
            say("marches out of the fort", "march out of the fort");
            continue;
        }
        let is_ship = warrior.heading.is_some();
        if Vec2::from(old.place).distance(warrior.place.into()) > MOVED {
            say(if is_ship { "sails" } else { "moves" }, "move");
        } else if warrior.heading != old.heading {
            say("turns", "turn");
        }
        if warrior.has_fought && !old.has_fought {
            say(if is_ship { "fires" } else { "attacks" }, "attack");
        }
        if warrior.is_entrenched && !old.is_entrenched {
            say("entrenches", "entrench");
        }
        if let (Some(old), Some(now)) = (old.members, warrior.members)
            && now < old
            && !is_splitting(info.unit)
        {
            let lost = grouped((old - now).into());
            if is_ship {
                say(
                    &match now {
                        0 => "sinks".into(),
                        _ => format!("loses {lost} of its hull"),
                    },
                    "",
                );
                continue;
            }
            say(&format!("loses {lost}"), &format!("lose {lost}"));
        }
        if warrior.has_surrendered && !old.has_surrendered {
            say("surrenders", "surrender");
        }
    }
    if (before.turn, before.round) != (now.turn, now.round)
        && let Some(country) = day.country_by(before.turn)
    {
        words.push(format!("{} ends its turn", country.name));
    }
    if now.is_resolved && !before.is_resolved {
        words.push(match &now.name {
            Some(name) => match now.winner.and_then(|it| day.country_by(it)) {
                Some(winner) => format!("{} wins {}", winner.name, in_sentence(name)),
                None => format!("Nobody wins {}", in_sentence(name)),
            },
            None => "The battle is over".into(),
        });
    }
    words.join("  \u{b7}  ")
}

/// The same for a fort.
fn what_happened_to_fort(
    old: &SavedWarrior,
    fort: &SavedWarrior,
    before: &SavedBattle,
    now: &SavedBattle,
    words: &mut Vec<String>,
) {
    let has_left = |it: &&SavedWarrior| {
        let before = before.warrior(it.unit);
        !it.is_inside && before.is_some_and(|it| it.is_inside)
    };
    if fort.has_fought && !old.has_fought {
        let is_at_sea = RegionId::from_raw(now.region).is_some_and(coast::is_sea);
        words.push(format!(
            "The fort {}",
            if is_at_sea { "fires" } else { "attacks" }
        ));
    }
    let lost = old.members.unwrap_or(0);
    let lost = lost.saturating_sub(fort.members.unwrap_or(0));
    if lost > 0 && !now.units.iter().any(|it| has_left(&it)) {
        words.push(format!("The fort loses {}", grouped(lost.into())));
    }
    if let (Some(old), Some(fort)) = (&old.fort, &fort.fort)
        && fort.walls() < old.walls()
    {
        words.push(match fort.walls() {
            0 => "There is a breach in its walls".into(),
            walls => format!("{walls}% is left of its walls"),
        });
    }
    if fort.has_surrendered && !old.has_surrendered {
        words.push("Everybody in the fort surrenders".into());
    }
}

/// The country that somebody in a battle belongs to. A fort belongs to those inside.
fn country_in(day: &Day, id: SomeId) -> Option<CountryId> {
    let unit = day.units().find(|it| id == it.unit.into());
    let inside = || {
        day.units()
            .find(|it| it.fort.is_some_and(|it| id == it.into()))
    };
    Some(unit.or_else(inside)?.country)
}

/// Who has attacked whom when a battle went from one state to the next, and which of them have
/// shot.
fn attacks_in(before: &SavedBattle, now: &SavedBattle, day: &Day) -> Vec<Attack> {
    let Some(first) = attack_in(before, now, day) else {
        return Vec::new();
    };
    let [own, target] = first;
    let is_ship = now.warrior(own.0).is_some_and(|it| it.heading.is_some());
    let others = now.units.iter().filter(|it| {
        let harm = before.warrior(it.unit).map_or(0, |before| harm(before, it));
        is_ship && it.unit != target.0 && !it.is_inside && harm > 0
    });
    let others = others.map(|it| [own, (it.unit, false)]);
    iter::once(first).chain(others).collect()
}

/// How many of them were killed in the meantime, or how much was damaged.
fn harm(before: &SavedWarrior, now: &SavedWarrior) -> u32 {
    let [old, left] = [before, now].map(|it| it.members.unwrap_or(0));
    let [new, worn] = [before, now].map(|it| it.fort.as_ref().map_or(0, |it| it.worn));
    old.saturating_sub(left) + worn.saturating_sub(new)
}

/// The attack in which the most were killed.
fn attack_in(before: &SavedBattle, now: &SavedBattle, day: &Day) -> Option<Attack> {
    let pairs = now.units.iter().filter_map(|now| {
        let before = before.units.iter().find(|it| it.unit == now.unit)?;
        Some((before, now))
    });
    let country = |id: SomeId| country_in(day, id);
    // Ships only fight with other ships and with forts.
    let can_meet =
        |a: &SavedWarrior, b: &SavedWarrior| match a.heading.is_some() == b.heading.is_some() {
            true => a.fort.is_none() || b.fort.is_none(),
            false => a.fort.is_some() || b.fort.is_some(),
        };
    let (_, own) = pairs
        .clone()
        .find(|it| it.1.has_fought && !it.0.has_fought)?;
    let gone = |before: Option<u32>, now: Option<u32>| {
        before.unwrap_or(0).saturating_sub(now.unwrap_or(0))
    };
    let place = Vec2::from(own.place);
    let enemies = pairs.clone().filter(|(before, now)| {
        !before.is_out()
            && !before.is_inside
            && now.members.is_some()
            && can_meet(now, own)
            && country(now.unit) != country(own.unit)
    });
    // If nobody was killed there, and nobody has shot back, it was probably the closest one.
    let (_, other) = enemies.max_by(|a, b| {
        let key = |(before, now): &(&SavedWarrior, &SavedWarrior)| {
            let shots = gone(before.volleys, now.volleys);
            (harm(before, now), shots)
        };
        let distance = |it: &SavedWarrior| place.distance(it.place.into());
        let closer = distance(b.1).total_cmp(&distance(a.1));
        key(a).cmp(&key(b)).then(closer)
    })?;
    let party = |unit: SomeId| {
        let mut pairs = pairs.clone();
        let shoots =
            pairs.any(|(before, now)| now.unit == unit && gone(before.volleys, now.volleys) > 0);
        (unit, shoots)
    };
    Some([party(own.unit), party(other.unit)])
}

/// Whether that is a single person or ship, and not a troop with a lot of people.
fn is_one(info: &Info) -> bool {
    !matches!(info.unit, Unit::Troop(_))
}

/// What the player can do.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
enum Control {
    Back,
    PlayOrPause,
    Forward,
    Speed,
}

/// Which text of the controls this is.
#[derive(Component, Clone, Copy, PartialEq)]
enum Label {
    /// What the button for playing does.
    Play,
    Speed,
    /// How many of the steps have been shown.
    Count,
}

/// Adds the controls to the bar in the footer.
pub fn spawn_controls(row: &mut ChildSpawnerCommands) {
    row.spawn((Label::Count, text("", 13.0, PAPER)));
    for control in [
        Control::Back,
        Control::PlayOrPause,
        Control::Forward,
        Control::Speed,
    ] {
        let mut pill = row.spawn((control, pill_button()));
        pill.entry::<Node>()
            .and_modify(|mut node| node.flex_shrink = 0.0);
        pill.with_children(|pill| match control {
            Control::Back => _ = pill.spawn(text("Back", 13.0, PAPER)),
            Control::Forward => _ = pill.spawn(text("Forward", 13.0, PAPER)),
            Control::PlayOrPause => _ = pill.spawn((Label::Play, text("", 13.0, PAPER))),
            Control::Speed => _ = pill.spawn((Label::Speed, text("", 13.0, PAPER))),
        })
        .observe(press);
    }
}

fn press(
    activate: On<Activate>,
    buttons: Query<&Control>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    if let Ok(control) = buttons.get(activate.event_target()) {
        commands.run_system_cached_with(steer, *control);
        focus.clear();
    }
}

/// They are the same as in the replay of a day.
fn use_keys(keys: Keys, focus: Res<InputFocus>, mut commands: Commands) {
    let controls = [
        (KeyCode::Space, Control::PlayOrPause),
        (KeyCode::Comma, Control::Back),
        (KeyCode::Period, Control::Forward),
    ];
    for (key, control) in controls {
        // A button with the focus uses the space bar itself.
        if keys.just_pressed(key) && (key != KeyCode::Space || focus.get().is_none()) {
            commands.run_system_cached_with(steer, control);
        }
    }
}

/// Everybody on the battlefield.
#[derive(SystemParam)]
pub struct Stage<'w, 's> {
    turns: ResMut<'w, Turns>,
    map: Res<'w, WorldMap>,
    warriors: Query<
        'w,
        's,
        (
            Entity,
            &'static mut Warrior,
            &'static mut Model,
            &'static mut Visibility,
            Option<&'static Walk>,
        ),
        With<Combatant>,
    >,
    built: Built<'w, 's>,
    bridges: Query<'w, 's, &'static Bridge>,
    passing: Query<'w, 's, Entity, With<Passing>>,
    clashes: Query<'w, 's, (), With<Clash>>,
    commands: Commands<'w, 's>,
}

impl Stage<'_, '_> {
    /// Shows everything as it is in the film now. If that is because an order has just happened,
    /// whoever went somewhere does that again.
    fn show(&mut self, film: &Film, has_happened: bool) {
        let state = film.state();
        battle_clash::stop(&mut self.commands, &self.passing);
        let attacks = film.steps[film.now].2.iter().filter(|_| has_happened);
        let attacks: Vec<_> = attacks.copied().collect();
        let mut parties: Vec<(SomeId, Party, Warrior)> = Vec::new();
        for (figure, warrior, mut model, _, walk) in &mut self.warriors {
            self.commands.entity(figure).remove::<Fighting>();
            if walk.is_none() && model.place != warrior.place {
                model.place = warrior.place;
            }
            let mut sides = attacks.iter().flatten();
            let side = sides.find(|it| it.0 == warrior.unit);
            let saved = state.warrior(warrior.unit);
            if let (Some((_, shoots)), Some(saved)) = (side, saved) {
                let [before, left] = [warrior.members, saved.members].map(|it| it.unwrap_or(0));
                let party = Party {
                    cannons: saved.cannons,
                    figure,
                    name: warrior.name.clone(),
                    color: self.turns.color_of(warrior.country),
                    killed: before.saturating_sub(left),
                    left,
                    shoots: warrior.weapon().filter(|_| *shoots),
                    fires: None,
                    is_ship: warrior.craft.is_some(),
                };
                parties.push((warrior.unit, party, warrior.clone()));
            }
        }
        let garrisons: Vec<_> = parties
            .iter()
            .map(|(.., it)| {
                let warriors = self.warriors.iter().map(|it| it.1);
                garrison_of(it.country, warriors)
            })
            .collect();
        let fighting: Vec<_> = parties.iter().map(|it| it.1.figure).collect();
        let there = self.warriors.iter();
        let there = there.filter(|it| *it.3 != Visibility::Hidden);
        let there: Vec<_> = there.map(|it| (it.0, it.1.place)).collect();
        for (figure, mut warrior, mut model, mut visibility, walk) in &mut self.warriors {
            if warrior.hold.is_some() {
                // It always stays there, even if nobody is left in it.
                if let Some(saved) = state.warrior(warrior.unit) {
                    let place = warrior.place;
                    warrior.become_like(saved, place, 0);
                }
                continue;
            }
            let Some(saved) = state.warrior(warrior.unit) else {
                // They only come later.
                visibility.set_if_neq(Visibility::Hidden);
                continue;
            };
            if saved.is_out() || saved.is_inside {
                // Those who were just killed are still in the clash.
                if !fighting.contains(&figure) {
                    visibility.set_if_neq(Visibility::Hidden);
                }
                let parts = state.parts_of(warrior.unit);
                warrior.become_like(saved, self.turns.place(saved), parts);
                continue;
            }
            let (was_there, was_inside) = (*visibility != Visibility::Hidden, warrior.is_inside);
            visibility.set_if_neq(Visibility::Inherited);
            let goal = self.turns.place(saved);
            let has_moved = goal.distance(warrior.place) > MOVED_THERE;
            if has_happened && was_inside {
                // They come out of the fort.
                let walk = Walk::new(vec![warrior.place, goal], Vec::new());
                let walk = walk.hurried(SPEEDS[film.speed]);
                model.place = warrior.place;
                self.commands.entity(figure).insert(walk);
            } else if !has_happened || !was_there {
                (model.place, model.lift) = (goal, 0.0);
                self.commands.entity(figure).remove::<Walk>();
            } else if has_moved {
                let others = there.iter().filter(|it| it.0 != figure).map(|it| it.1);
                let reach = self
                    .turns
                    .reach_of(&warrior, others, &self.map, &self.built);
                let found = reach.goal_near(&self.map, goal, 1.0);
                // They may still be on their way to where they have to be before that.
                let mut places = walk.map_or(vec![model.place], Walk::rest);
                places.extend(found.into_iter().flat_map(|it| reach.route(&it)));
                places.push(goal);
                let bridges = self.bridges.iter().map(|it| it.crossing).collect();
                let walk = Walk::new(places, bridges).hurried(SPEEDS[film.speed]);
                self.commands.entity(figure).insert(walk);
            }
            let parts = state.parts_of(warrior.unit);
            warrior.become_like(saved, goal, parts);
        }
        self.turns.show(state);
        for (number, pair) in attacks.iter().enumerate() {
            let pair = pair.map(|(unit, _)| {
                let mut all = parties.iter().zip(&garrisons);
                all.find(|it| it.0.0 == unit)
            });
            let [
                Some(((_, own, warrior), troops)),
                Some(((_, other, target), _)),
            ] = pair
            else {
                continue;
            };
            let mut own = own.clone();
            if warrior.craft.is_some() || target.craft.is_some() {
                own.fires = Some(warrior.guns_at(target, troops, number > 0).count());
            }
            let clash = Clash::new([own, other.clone()], SPEEDS[film.speed], None);
            clash.begin(&mut self.commands);
        }
    }
}

/// Shows how the battle began.
pub fn begin(film: Res<Film>, mut stage: Stage) {
    stage.show(&film, false);
}

fn steer(In(control): In<Control>, mut film: ResMut<Film>, mut stage: Stage) {
    film.waited = 0.0;
    match control {
        Control::Back => {
            film.is_playing = false;
            film.now = film.now.saturating_sub(1);
            stage.show(&film, false);
        }
        Control::Forward => {
            film.is_playing = false;
            if !film.is_at_end() {
                film.now += 1;
                stage.show(&film, true);
            }
        }
        Control::PlayOrPause => {
            film.is_playing = !film.is_playing;
            if film.is_playing && film.is_at_end() {
                film.now = 0;
                stage.show(&film, false);
            }
        }
        Control::Speed => film.speed = (film.speed + 1) % SPEEDS.len(),
    }
}

/// Shows the next order when it is time for that.
fn go_on(time: Res<Time<Real>>, mut film: ResMut<Film>, mut stage: Stage) {
    // Without this, the controls would look different in every frame.
    let quiet = film.bypass_change_detection();
    if !quiet.is_playing {
        return;
    }
    quiet.waited += time.delta_secs() * SPEEDS[quiet.speed];
    if !stage.clashes.is_empty() {
        // There is some time to read the result.
        quiet.waited = quiet.waited.min(0.4 * PAUSE);
        return;
    }
    if quiet.waited < PAUSE || stage.warriors.iter().any(|it| it.4.is_some()) {
        return;
    }
    film.waited = 0.0;
    if !film.is_at_end() {
        film.now += 1;
        stage.show(&film, true);
    }
    film.is_playing = !film.is_at_end();
}

fn show_controls(film: Res<Film>, mut labels: Query<(&Label, &mut Text)>) {
    for (label, mut words) in &mut labels {
        let now = match label {
            Label::Play if film.is_playing => "Pause".into(),
            Label::Play => "Play".into(),
            Label::Speed => format!("{}×", SPEEDS[film.speed]),
            Label::Count => format!("{} of {}", film.now + 1, film.steps.len()),
        };
        words.set_if_neq(Text(now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        battle_forts::SavedFort,
        battle_turns::tests::besieged,
        day::tests::SPOT,
        ids::TroopId,
        meetings::tests::{HERE, met},
    };

    #[test]
    fn it_says_what_happens_to_a_fort() {
        let day = besieged();
        let warrior = |unit: SomeId, members: u32| SavedWarrior {
            unit,
            place: SPOT.into(),
            movement: 10.0,
            has_fought: false,
            is_entrenched: false,
            members: Some(members),
            volleys: Some(6),
            cannons: None,
            has_surrendered: false,
            part_of: None,
            has_acted: false,
            is_inside: false,
            fort: None,
            heading: None,
        };
        let units = day.troops.iter().map(|it| SavedWarrior {
            is_inside: it.fort.is_some(),
            ..warrior(it.id.into(), it.members)
        });
        let fort = SavedWarrior {
            fort: Some(SavedFort::default()),
            ..warrior(day.buildings[0].id.into(), 1_400)
        };
        let countries: Vec<_> = day.countries.iter().map(|it| it.id).collect();
        let first = SavedBattle {
            region: HERE.unwrap(),
            is_resolved: false,
            round: 1,
            attacks: 0,
            name: None,
            winner: None,
            turn: countries[0],
            countries,
            scale: 5.0,
            units: units.chain([fort]).collect(),
        };
        // The militia attacks and breaches the walls, then the guards march out, and the others
        // surrender.
        let mut second = first.clone();
        second.units[0].has_fought = true;
        second.units[3].members = Some(700);
        second.units[5].members = Some(1_300);
        second.units[5].fort.as_mut().unwrap().worn = 1_000;
        let mut third = second.clone();
        third.units[3].is_inside = false;
        third.units[5].members = Some(600);
        let mut fourth = third.clone();
        for index in [2, 4, 5] {
            fourth.units[index].has_surrendered = true;
        }
        let film = Film::new(vec![first, second, third, fourth], &day).unwrap();
        let captions: Vec<_> = film.steps[1..].iter().map(|it| it.1.as_str()).collect();
        let expected = [
            "The fort loses 100  \u{b7}  There is a breach in its walls  \u{b7}  1,000 militia attack",
            "700 troops march out of the fort",
            "Everybody in the fort surrenders",
        ];
        assert_eq!(captions, expected);
        let pair = film.steps[1].2[0].map(|it| it.0);
        assert_eq!(pair, [day.troops[0].id.into(), day.buildings[0].id.into()]);
    }

    #[test]
    fn it_says_how_many_were_lost() {
        let (day, _) = met();
        let units = day.troops.iter().map(|it| SavedWarrior {
            unit: it.id.into(),
            place: SPOT.into(),
            movement: 10.0,
            has_fought: false,
            is_entrenched: false,
            members: Some(it.members),
            volleys: None,
            cannons: None,
            has_surrendered: false,
            part_of: None,
            has_acted: false,
            is_inside: false,
            fort: None,
            heading: None,
        });
        let countries: Vec<_> = day.countries.iter().map(|it| it.id).collect();
        let first = SavedBattle {
            region: HERE.unwrap(),
            is_resolved: false,
            round: 1,
            attacks: 0,
            name: None,
            winner: None,
            turn: countries[0],
            countries,
            scale: 5.0,
            units: units.collect(),
        };
        let mut second = first.clone();
        second.units[0].has_fought = true;
        second.units[0].members = Some(900);
        second.units[2].members = Some(450);
        let mut third = second.clone();
        third.units[2].has_surrendered = true;
        // Nobody is killed when a unit splits up.
        let mut fourth = third.clone();
        let mut part = fourth.units[0].clone();
        (part.unit, part.part_of) = (TroopId::new().into(), Some(part.unit));
        part.members = Some(400);
        fourth.units[0].members = Some(500);
        fourth.units.push(part);
        let mut day = day;
        day.save_battle(fourth.clone());
        let film = Film::new(vec![first, second, third, fourth], &day).unwrap();
        // Nobody has shot anything, so they were close to each other.
        let [own, other] = [0, 2].map(|it| SomeId::from(day.troops[it].id));
        assert_eq!(film.steps[1].2, [[(own, false), (other, false)]]);
        assert!(film.steps[2].2.is_empty() && film.steps[3].2.is_empty());
        let captions: Vec<_> = film.steps.iter().map(|it| it.1.as_str()).collect();
        let expected = [
            "The battle begins",
            "1,000 militia attack  \u{b7}  1,000 militia lose 100  \u{b7}  500 light artillery lose 50",
            "450 light artillery surrender",
            "900 militia split into 500 and 400",
        ];
        assert_eq!(captions, expected);
    }
}
