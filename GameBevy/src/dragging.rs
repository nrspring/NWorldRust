//! Dragging a troop onto a building that can train it, troops and people into a fort or an army,
//! any of them or an army onto a transport, and ships into a fleet. On the way there, a figure of them is at the cursor. Over such a building or army, a ring
//! says whether that is possible, and a few words say what it takes, or why it isn't. Before
//! anything is paid, a dialog asks whether the player really wants that. Going into a fort or an
//! army costs nothing, so it doesn't ask.

use bevy::{
    prelude::*, text::LineBreak, ui::InteractionDisabled, ui_widgets::Activate,
    window::PrimaryWindow,
};
use world_view_bevy::{
    Step as Phase,
    camera::Viewpoint,
    controls::{Keys, LeftButton, Pointer},
    map::WorldMap,
    models::Model,
    widgets::{
        BRASS, INK, Lit, Look, MUTED, Modal, PAPER, WARNING, bold, button, pill_button, shadow,
        text,
    },
};

use crate::{
    aim::{Aiming, Ring},
    buildings, camps,
    cards::{Notice, column, spawn_end},
    day::{Building, BuildingKind, Day},
    dialogs::{Close, grouped, spawn_dialog, spawn_heading, spawn_tiles},
    founding::Founding,
    game::{Game, can_change},
    ground,
    ids::{ArmyId, BuildingId, TroopId},
    moves::Travel,
    news::counted,
    orders::Pictures,
    people::{color_of, figure_of},
    production::Training,
    radial::{Selected, Subjects},
    ranks,
    rules::FREE,
    subject::Subject,
    tiles,
    troops::TroopKind,
    units::{Info, Means, Unit},
};

/// How far the cursor has to get until something is dragged, in window pixels. Until then, it is a
/// click.
const STEADY: f32 = 5.0;

/// Where the words are, seen from the cursor, and how far they are from the edges of the window at
/// least, in window pixels.
const BESIDE: Vec2 = Vec2::new(20.0, 18.0);
const EDGE: f32 = 8.0;

/// The ring around an army.
const ARMY_RING: Ring = Ring {
    reach: 1.3,
    smallest: 24.0,
};

/// The same around a ship.
const SHIP_RING: Ring = Ring {
    reach: 1.8,
    smallest: 26.0,
};

/// How wide the dialog is, in window pixels.
const WIDTH: f32 = 470.0;

pub struct DraggingPlugin;

impl Plugin for DraggingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Dragging>()
            .init_resource::<Pictures>()
            .add_systems(Startup, spawn_words)
            .add_systems(
                Update,
                (
                    grab.before(Phase::Navigate),
                    (follow, (show_figure, show_words))
                        .chain()
                        .after(Phase::Navigate)
                        .before(Aiming::Show),
                )
                    .run_if(can_change)
                    .run_if(resource_exists::<Viewpoint>)
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

/// Who the mouse holds on to at the moment, if there is somebody.
#[derive(Resource, Default)]
pub struct Dragging {
    held: Option<Held>,
    /// The building or the army under the cursor.
    target: Option<Target>,
}

struct Held {
    unit: Unit,
    /// Where the button went down in the window.
    start: Vec2,
    is_moving: bool,
}

struct Target {
    /// There is none if it is an army.
    building: Option<BuildingId>,
    /// Where its middle is, as a map position.
    place: Vec2,
    ring: Ring,
    /// What they would do there, or why that isn't possible.
    plan: Result<Plan, String>,
}

/// What somebody does in the building or the army that they are dragged onto.
#[derive(Clone, Copy)]
enum Plan {
    Train(TroopId, BuildingId, Training),
    /// This is for a fort.
    Stay(BuildingId),
    Join(ArmyId),
    /// The ship is a transport, or a fleet with some.
    Board(Unit),
}

impl Dragging {
    /// The ring around what is under the cursor, and whether they can do something there.
    pub fn ring(&self) -> Option<(Vec2, Ring, bool)> {
        let target = self.target.as_ref()?;
        Some((target.place, target.ring, target.plan.is_ok()))
    }

    /// Who it is, once they are on their way.
    fn moving(&self) -> Option<Unit> {
        let held = self.held.as_ref().filter(|it| it.is_moving);
        held.map(|it| it.unit)
    }
}

/// The region where a unit is.
fn region_of(day: &Day, unit: Unit, map: &WorldMap) -> Option<u16> {
    ground::region_at(map, day.unit(unit)?.place?)
}

/// Whether there could be a building or an army somewhere for a unit of the player's country.
fn has_use(day: &Day, unit: Unit) -> bool {
    let is_ours = day
        .unit(unit)
        .is_some_and(|it| Some(it.country) == day.player);
    let can_learn = match unit {
        Unit::Troop(id) => day.troop(id).is_some_and(|it| it.kind.can_be_trained()),
        Unit::Person(_) => false,
        Unit::Ship(_) => false,
        Unit::Army(_) => false,
    };
    let at_sea = matches!(unit, Unit::Ship(_));
    let has_army = day
        .armies
        .iter()
        .any(|it| it.at_sea == at_sea && Some(it.country) == day.player);
    // Ships only have a use for fleets.
    if at_sea {
        return is_ours && has_army;
    }
    let has_transport = day
        .ships
        .iter()
        .any(|it| it.kind.hold() > 0 && Some(it.country) == day.player);
    // For an army, there is nothing else.
    if let Unit::Army(id) = unit {
        return is_ours && has_transport && day.army(id).is_some_and(|it| !it.at_sea);
    }
    let is_our_fort = |it: &Building| {
        it.kind == BuildingKind::Fort && day.owner_of_building(it).map(|it| it.id) == day.player
    };
    is_ours && (can_learn || has_army || has_transport || day.buildings.iter().any(is_our_fort))
}

/// Finds out whether the mouse holds on to somebody who has a use for something like that. The map
/// stays where it is then.
fn grab(
    buttons: Res<ButtonInput<MouseButton>>,
    founding: Res<Founding>,
    pointer: Pointer,
    subjects: Subjects,
    modals: Query<(), With<Modal>>,
    game: Res<Game>,
    mut dragging: ResMut<Dragging>,
    mut left_button: ResMut<LeftButton>,
) {
    let is_free = founding.step.is_none() && modals.is_empty() && pointer.is_on_map();
    if buttons.just_pressed(MouseButton::Left) && is_free {
        dragging.held = pointer.position().and_then(|start| {
            let Some(Subject::Unit(unit)) = subjects.unit_at(start) else {
                return None;
            };
            has_use(game.day(), unit).then_some(Held {
                unit,
                start,
                is_moving: false,
            })
        });
    }
    let is_dragging = dragging.held.is_some();
    if left_button.is_dragging != is_dragging {
        left_button.is_dragging = is_dragging;
    }
}

/// The building under the cursor that a unit could go into: a fort, or for troops also one that
/// trains somebody.
fn building_at<'a>(
    day: &'a Day,
    unit: Unit,
    cursor: Vec2,
    place: Option<Vec2>,
    subjects: &Subjects,
) -> Option<&'a Building> {
    if matches!(unit, Unit::Ship(_) | Unit::Army(_)) {
        return None;
    }
    let is_troop = matches!(unit, Unit::Troop(_));
    let is_open = |it: &&Building| {
        let trains = TroopKind::trained_in(it.kind).next().is_some();
        it.kind == BuildingKind::Fort || is_troop && trains
    };
    if let Some(Subject::Building(id)) = subjects.building_at(cursor) {
        return day.building(id).filter(is_open);
    }
    // The ground around it is good enough.
    let is_near = |it: &&Building| {
        let reach = buildings::reach(it.kind);
        place.is_some_and(|place| it.place().distance(place) < reach)
    };
    day.buildings.iter().filter(is_open).find(is_near)
}

/// What a unit would do in such a building, or why that isn't possible.
fn plan(day: &Day, map: &WorldMap, unit: Unit, building: &Building) -> Result<Plan, String> {
    let region = region_of(day, unit, map);
    match unit {
        Unit::Troop(troop) if building.kind != BuildingKind::Fort => {
            let training = day.check_training(troop, building.id, None, region)?;
            Ok(Plan::Train(troop, building.id, training))
        }
        _ => {
            day.check_entering(unit, building.id, region)?;
            Ok(Plan::Stay(building.id))
        }
    }
}

/// The ship or the fleet under the cursor, for somebody who comes from the land. There are often
/// others very close to it, so the water around it is good enough too. That is `place`.
fn ship_at(day: &Day, unit: Unit, found: Option<Subject>, place: Option<Vec2>) -> Option<Target> {
    let is_at_sea = |unit| {
        let info = day.unit(unit);
        info.is_some_and(|it| matches!(it.means, Means::Water(_)))
    };
    let found = match found {
        Some(Subject::Unit(unit)) if is_at_sea(unit) => Some(unit),
        _ => None,
    };
    let distance = |it: &Info| Some(it.place?.distance(place?));
    let around = || {
        let ships = day.units().filter(|it| is_at_sea(it.unit));
        let ships = ships.filter_map(|it| Some((it.unit, distance(&it)?)));
        let ships = ships.filter(|it| it.1 < SHIP_RING.reach);
        ships.min_by(|a, b| a.1.total_cmp(&b.1)).map(|it| it.0)
    };
    let ship = found.or_else(around)?;
    if is_at_sea(unit) {
        return None;
    }
    let plan = day.check_boarding(unit, ship);
    Some(Target {
        building: None,
        place: day.unit(ship)?.place?,
        ring: SHIP_RING,
        plan: plan.map(|_| Plan::Board(ship)),
    })
}

/// The army under the cursor, or the one that has its name there.
fn army_at(day: &Day, map: &WorldMap, unit: Unit, found: Option<Subject>) -> Option<Target> {
    let Some(Subject::Unit(Unit::Army(id))) = found else {
        return None;
    };
    // An army doesn't go into another one.
    if let Unit::Army(_) = unit {
        return None;
    }
    let regions = ranks::regions(day, map, unit, id);
    let plan = day.check_joining(unit, id, regions);
    Some(Target {
        building: None,
        place: day.army(id)?.place.into(),
        ring: ARMY_RING,
        plan: plan.map(|()| Plan::Join(id)),
    })
}

fn follow(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Keys,
    pointer: Pointer,
    subjects: Subjects,
    (viewpoint, map): (Res<Viewpoint>, Res<WorldMap>),
    game: Res<Game>,
    mut selected: ResMut<Selected>,
    mut dragging: ResMut<Dragging>,
    mut commands: Commands,
) {
    let day = game.day();
    let Some(held) = &mut dragging.held else {
        return;
    };
    let unit = held.unit;
    let is_there = day.unit(unit).is_some_and(|it| it.place.is_some());
    if !is_there || keys.just_pressed(KeyCode::Escape) {
        *dragging = Dragging::default();
        return;
    }
    let cursor = pointer.position();
    if !held.is_moving && cursor.is_some_and(|it| it.distance(held.start) >= STEADY) {
        held.is_moving = true;
        // The labels would only be in the way.
        selected.set_if_neq(Selected::default());
    }
    let is_moving = held.is_moving;
    let cursor = cursor.filter(|_| is_moving && pointer.is_on_map());
    let found = cursor.and_then(|it| subjects.unit_at(it));
    let place = cursor.and_then(|_| pointer.place(&viewpoint, &map).map(Vec3::xz));
    let ship = ship_at(day, unit, found, place);
    let other = ship.or_else(|| army_at(day, &map, unit, found));
    dragging.target = other.or_else(|| {
        let building = building_at(day, unit, cursor?, place, &subjects)?;
        Some(Target {
            building: Some(building.id),
            place: building.place(),
            ring: buildings::ring(building.kind),
            plan: plan(day, &map, unit, building),
        })
    });
    if buttons.pressed(MouseButton::Left) {
        return;
    }
    if let Some(target) = &dragging.target {
        match target.plan {
            Ok(Plan::Train(troop, building, _)) => {
                commands.run_system_cached_with(ask, (troop, building, None));
            }
            Ok(Plan::Stay(fort)) => commands.run_system_cached_with(enter, (unit, fort)),
            Ok(Plan::Join(army)) => commands.run_system_cached_with(join, (unit, army)),
            Ok(Plan::Board(ship)) => commands.run_system_cached_with(board, (unit, ship)),
            Err(_) => {}
        }
    }
    *dragging = Dragging::default();
}

/// Lets somebody go into a fort. If that can't be saved, it says so where it also says why somebody
/// can't go anywhere.
fn enter(
    In((unit, fort)): In<(Unit, BuildingId)>,
    map: Res<WorldMap>,
    mut game: ResMut<Game>,
    mut travel: ResMut<Travel>,
) {
    let result = game.change(|day| day.enter_fort(unit, fort, region_of(day, unit, &map)));
    travel.trouble = result.err();
}

/// The same for an army.
fn join(
    In((unit, army)): In<(Unit, ArmyId)>,
    map: Res<WorldMap>,
    mut game: ResMut<Game>,
    mut travel: ResMut<Travel>,
) {
    let result = game.change(|day| ranks::join(day, &map, unit, army));
    travel.trouble = result.err();
}

/// The same for a transport.
fn board(In((unit, ship)): In<(Unit, Unit)>, mut game: ResMut<Game>, mut travel: ResMut<Travel>) {
    let result = game.change(|day| day.board(unit, ship));
    travel.trouble = result.err();
}

/// The figure at the cursor.
#[derive(Component)]
struct Dragged;

fn show_figure(
    dragging: Res<Dragging>,
    game: Res<Game>,
    pointer: Pointer,
    (viewpoint, map): (Res<Viewpoint>, Res<WorldMap>),
    mut figures: Query<(Entity, &mut Model), With<Dragged>>,
    mut commands: Commands,
) {
    let day = game.day();
    let unit = dragging.moving().and_then(|it| day.unit(it));
    // At a building, it is already where it would come out. Nobody could see it behind that.
    let target = dragging.target.as_ref();
    let target = target.and_then(|it| day.building(it.building?));
    let outside = target.and_then(|it| camps::outside_building(&map, day, it));
    let place = outside.or_else(|| pointer.place(&viewpoint, &map).map(Vec3::xz));
    let (Some(unit), Some(place)) = (unit, place) else {
        for (figure, _) in &figures {
            commands.entity(figure).despawn();
        }
        return;
    };
    if figures.is_empty() {
        let figure = figure_of(unit.look, place, color_of(day, &unit));
        commands.spawn((Dragged, figure));
    }
    for (_, mut model) in &mut figures {
        if model.place != place {
            model.place = place;
        }
    }
}

/// What it says next to the cursor.
#[derive(Component)]
struct Words;

/// Its two lines.
#[derive(Component)]
struct First;

#[derive(Component)]
struct Second;

fn spawn_words(mut commands: Commands) {
    let node = Node {
        position_type: PositionType::Absolute,
        padding: UiRect::axes(px(12), px(8)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(9)),
        ..column(3.0)
    };
    let line = TextLayout::linebreak(LineBreak::NoWrap);
    commands
        .spawn((
            Name::new("What they can do there"),
            Words,
            node,
            BackgroundColor(INK),
            BorderColor::all(BRASS.with_alpha(0.45)),
            shadow(),
            UiTransform::default(),
            Visibility::Hidden,
            GlobalZIndex(1),
            Pickable::IGNORE,
        ))
        .with_children(|words| {
            words.spawn((First, bold("", 14.0, PAPER), line, Pickable::IGNORE));
            words.spawn((
                Second,
                text("", 12.0, MUTED),
                line,
                Node::default(),
                Pickable::IGNORE,
            ));
        });
}

/// What it takes to train somebody, in words.
fn terms(day: &Day, training: &Training) -> String {
    if day.rules.is_testing() {
        return FREE.into();
    }
    let days = counted(training.days as usize, "day");
    format!("{}  \u{b7}  {days}", training.cost.in_words())
}

fn show_words(
    dragging: Res<Dragging>,
    game: Res<Game>,
    window: Single<&Window, With<PrimaryWindow>>,
    words: Single<(&ComputedNode, &mut UiTransform, &mut Visibility), With<Words>>,
    first: Single<(&mut Text, &mut TextColor), With<First>>,
    second: Single<(&mut Text, &mut Node), (With<Second>, Without<First>)>,
) {
    let (node, mut transform, mut visibility) = words.into_inner();
    let (Some(target), Some(cursor)) = (&dragging.target, window.cursor_position()) else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    let day = game.day();
    let (title, color, more) = match &target.plan {
        Ok(Plan::Train(troop, _, training)) => {
            let members = day.troop(*troop).map_or(0, |it| it.members);
            let members = grouped(members.into());
            // For those with cannons, the dialog asks which ones.
            match training.kind.is_artillery() {
                true => (
                    format!("Train {members} gunners"),
                    PAPER,
                    "Then choose their cannons".into(),
                ),
                false => (
                    format!("Train {members} {}", training.kind.noun()),
                    PAPER,
                    terms(day, training),
                ),
            }
        }
        Ok(Plan::Stay(fort)) => {
            let fort = day.building(*fort);
            let inside = fort.map_or(String::new(), |it| day.garrison_in_words(it));
            let title = "Go into this fort".into();
            (title, PAPER, format!("{inside} inside"))
        }
        Ok(Plan::Join(army)) => {
            let army = day.unit(Unit::Army(*army));
            let (name, what) = army.map_or(("", String::new()), |it| (it.name, it.what));
            (format!("Join {name}"), PAPER, what)
        }
        Ok(Plan::Board(ship)) => {
            let name = day.unit(*ship).map_or("", |it| it.name);
            let places = day.hold_in_words(*ship).unwrap_or_default();
            let words = format!("{places} places are taken");
            (format!("Get on {name}"), PAPER, words)
        }
        Err(why) => (why.clone(), WARNING, String::new()),
    };
    let (mut first, mut first_color) = first.into_inner();
    let (mut second, mut line) = second.into_inner();
    line.display = if more.is_empty() {
        Display::None
    } else {
        Display::Flex
    };
    first.set_if_neq(Text(title));
    first_color.set_if_neq(TextColor(color));
    second.set_if_neq(Text(more));
    let size = node.size() * node.inverse_scale_factor();
    let last = window.size() - size - EDGE;
    let place = (cursor + BESIDE).min(last).max(Vec2::splat(EDGE));
    transform.set_if_neq(UiTransform::from_translation(Val2::px(place.x, place.y)));
    visibility.set_if_neq(Visibility::Inherited);
}

/// The dialog that asks whether a troop should be trained in a building.
#[derive(Component)]
struct Question {
    troop: TroopId,
    building: BuildingId,
    /// What they are going to be.
    kind: TroopKind,
}

/// The button for something else that they could become there.
#[derive(Component)]
struct Choice(TroopKind);

/// Opens the dialog. If `wanted` is nothing, the first thing that they can become is chosen.
fn ask(
    In((troop, building, wanted)): In<(TroopId, BuildingId, Option<TroopKind>)>,
    game: Res<Game>,
    map: Res<WorldMap>,
    pictures: Res<Pictures>,
    mut commands: Commands,
) {
    let day = game.day();
    let region = region_of(day, Unit::Troop(troop), &map);
    let check = |kind| day.check_training(troop, building, kind, region);
    let training = check(wanted);
    let (Ok(training), Some(trained)) = (training, day.troop(troop)) else {
        return;
    };
    let place = day.building(building).map(|it| it.kind);
    let choices = place.into_iter().flat_map(|it| trained.kind.choices(it));
    let choices: Vec<_> = choices.map(|it| (it, check(Some(it)).err())).collect();
    let color = day.country_by(trained.country).map(|it| it.color);
    let picture = pictures.of_troops(training.kind);
    let size = Node {
        width: px(WIDTH),
        padding: UiRect::all(px(24)),
        ..column(0.0)
    };
    let below = |space: f32| Node {
        flex_shrink: 0.0,
        margin: UiRect::top(px(space)),
        ..default()
    };
    let image = Node {
        width: percent(100),
        aspect_ratio: Some(tiles::SHAPE),
        border_radius: BorderRadius::all(px(9)),
        ..below(16.0)
    };
    let question = Question {
        troop,
        building,
        kind: training.kind,
    };
    spawn_dialog(&mut commands, question, size, |card| {
        let kind = training.kind.noun();
        spawn_heading(card, color, &format!("Train {} as {kind}?", trained.name));
        if let Some(picture) = picture {
            card.spawn((ImageNode::new(picture), image));
        }
        if choices.len() > 1 {
            let row = Node {
                column_gap: px(8),
                ..below(14.0)
            };
            card.spawn(row).with_children(|row| {
                for (kind, trouble) in &choices {
                    let mut pill = row.spawn((Choice(*kind), pill_button()));
                    pill.with_child(text(kind.name(), 13.0, PAPER))
                        .observe(choose);
                    if *kind == training.kind {
                        pill.insert(Lit);
                    } else if trouble.is_some() {
                        pill.insert(InteractionDisabled);
                    }
                }
            });
            for why in choices.iter().filter_map(|it| it.1.as_ref()) {
                card.spawn((text(why, 13.0, MUTED), below(8.0)));
            }
        }
        card.spawn(below(16.0)).with_children(|facts| {
            let members = grouped(trained.members.into());
            let mut facts_shown = vec![("Members", members)];
            if training.days > 0 {
                let days = counted(training.days as usize, "day");
                facts_shown.push(("Ready in", days));
            }
            spawn_tiles(facts, 160.0, facts_shown);
        });
        let cost = training.cost.in_words();
        let pay = grouped(training.kind.pay() * u64::from(trained.members));
        let words = match day.rules.is_testing() {
            true => format!("{FREE}."),
            false => format!(
                "This costs {cost}. All of it is paid now. After that, they get {pay} coins a day."
            ),
        };
        card.spawn((text(words, 14.0, MUTED), below(14.0)));
        spawn_end(card, |row| {
            row.spawn(button(Look::Quiet))
                .with_child(text("Not now", 14.0, PAPER))
                .observe(|_: On<Activate>, mut commands: Commands| commands.trigger(Close));
            row.spawn(button(Look::Primary))
                .with_child(bold("Train them", 14.0, INK))
                .observe(train);
        });
    });
}

/// Asks the same about something else.
fn choose(
    activate: On<Activate>,
    choices: Query<&Choice>,
    question: Single<&Question>,
    mut commands: Commands,
) {
    let Ok(Choice(kind)) = choices.get(activate.event_target()) else {
        return;
    };
    let Question {
        troop, building, ..
    } = **question;
    commands.trigger(Close);
    commands.run_system_cached_with(ask, (troop, building, Some(*kind)));
}

fn train(
    _: On<Activate>,
    question: Single<&Question>,
    map: Res<WorldMap>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
    mut commands: Commands,
) {
    let Question {
        troop,
        building,
        kind,
    } = **question;
    let result = game.change(|day| {
        let region = region_of(day, Unit::Troop(troop), &map);
        let trainer = day.building(building).ok_or("There is no such building.")?;
        let place = camps::outside_building(&map, day, trainer);
        // They can also come out where they have gone in.
        let place = place.or_else(|| day.unit(Unit::Troop(troop))?.place);
        let place = place.ok_or("There is no such troop.")?;
        day.train(troop, building, Some(kind), region, place)
    });
    match result {
        Ok(()) => commands.trigger(Close),
        Err(why) => notice.0 = why,
    }
}

#[cfg(test)]
mod tests {
    use world_view_bevy::mark::Mark;

    use super::*;
    use crate::{
        armies::tests::add_troop,
        buildings::tests::building_app,
        cargo::tests::with_transport,
        coast::tests::{add_ship, map},
        data_folder::tests::Folder,
        day::BuildingSize,
        dialogs::tests::{click, is_open, words_in},
        founding::tests::app_on,
        founding::tests::{day, move_to, press_on_map},
        game::tests::founded_game,
        people::tests::load_figures,
    };

    /// Where the militia and the barracks are in these tests. There is nothing else around.
    const CAMP: Vec2 = Vec2::new(25.0, 85.0);
    const BARRACKS: Vec2 = Vec2::new(30.0, 110.0);

    fn drag_app(folder: &Folder) -> App {
        let mut app = building_app(folder);
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            day.choose_country(day.countries[0].id)?;
            day.cities[0].population = 5_000;
            let region = day.cities[0].region.unwrap();
            day.build(BuildingKind::Barracks, BARRACKS, 0.0, region)?;
            day.raise_militia(day.cities[0].id, 250, CAMP)
        })
        .unwrap();
        app.update();
        load_figures(&mut app);
        app.update();
        app
    }

    fn button(app: &mut App, is_down: bool) {
        let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        match is_down {
            true => buttons.press(MouseButton::Left),
            false => buttons.release(MouseButton::Left),
        }
        app.update();
        let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        buttons.clear();
        app.update();
    }

    fn drag(app: &mut App, from: Vec2, to: Vec2) {
        move_to(app, from);
        button(app, true);
        move_to(app, to);
        app.update();
    }

    /// What it says next to the cursor.
    fn says(app: &mut App) -> Option<String> {
        let world = app.world_mut();
        let mut words = world.query_filtered::<(Entity, &Visibility), With<Words>>();
        let (words, visibility) = words.single(world).unwrap();
        let is_shown = *visibility != Visibility::Hidden;
        is_shown.then(|| words_in(app, words).join("|"))
    }

    fn figures(app: &mut App) -> Vec<Vec2> {
        let world = app.world_mut();
        let mut figures = world.query_filtered::<&Model, With<Dragged>>();
        figures.iter(world).map(|it| it.place).collect()
    }

    #[test]
    fn a_militia_is_trained_where_the_player_drops_it() {
        let folder = Folder::new("dragging");
        let mut app = drag_app(&folder);
        drag(&mut app, CAMP, Vec2::new(40.0, 90.0));
        assert!(app.world().resource::<LeftButton>().is_dragging);
        assert_eq!(says(&mut app), None);
        assert!(figures(&mut app)[0].distance(Vec2::new(40.0, 90.0)) < 0.1);
        move_to(&mut app, BARRACKS + Vec2::X);
        let expected = "Train 250 troops|5,000 coins, 250 iron  \u{b7}  3 days";
        assert_eq!(says(&mut app).unwrap(), expected);
        let mark = app.world().resource::<Mark>().0.unwrap();
        assert!(mark.center.distance(BARRACKS) < 0.1);
        assert_eq!(figures(&mut app).len(), 1);

        button(&mut app, false);
        assert!(!app.world().resource::<LeftButton>().is_dragging);
        assert!(figures(&mut app).is_empty() && says(&mut app).is_none());
        assert!(app.world().resource::<Mark>().0.is_none());
        assert!(is_open(&mut app));
        assert_eq!(day(&app).buildings[0].work, None);
        let world = app.world_mut();
        let mut buttons = world.query::<(Entity, &Look)>();
        let button = buttons.iter(world).find(|it| *it.1 == Look::Primary);
        let button = button.unwrap().0;
        click(&mut app, button);
        assert!(!is_open(&mut app));
        assert!(day(&app).buildings[0].work.is_some());
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        let place = Vec2::from(day(&app).troops[0].place);
        assert!(place.distance(BARRACKS) < 4.0);
        // Nobody can grab it anymore.
        drag(&mut app, CAMP, BARRACKS);
        assert!(!app.world().resource::<LeftButton>().is_dragging);
    }

    #[test]
    fn only_those_who_can_learn_something_are_dragged() {
        let folder = Folder::new("dragging-again");
        let mut app = drag_app(&folder);
        let drag_as = |app: &mut App, kind: TroopKind, size: BuildingSize| {
            let mut game = app.world_mut().resource_mut::<Game>();
            game.change(|day| {
                day.troops[0].kind = kind;
                day.buildings[0].size = size;
                Ok(())
            })
            .unwrap();
            app.update();
            load_figures(app);
            app.update();
            drag(app, CAMP, BARRACKS);
            let is_dragging = app.world().resource::<LeftButton>().is_dragging;
            let words = says(app);
            press_on_map(app, KeyCode::Escape);
            button(app, false);
            assert!(!is_open(app));
            is_dragging.then(|| words.unwrap())
        };
        // A larger one is faster than it has to be.
        assert_eq!(
            drag_as(&mut app, TroopKind::Militia, BuildingSize::Large).unwrap(),
            "Train 250 troops|5,000 coins, 250 iron  \u{b7}  2 days"
        );
        assert_eq!(
            drag_as(&mut app, TroopKind::LightCavalry, BuildingSize::Large).unwrap(),
            "Light cavalry can't be trained in this barracks.|"
        );
        for kind in [
            TroopKind::Troops,
            TroopKind::Artillery,
            TroopKind::HeavyCavalry,
        ] {
            assert_eq!(drag_as(&mut app, kind, BuildingSize::Large), None);
        }
    }

    #[test]
    fn the_player_chooses_the_cannons() {
        let folder = Folder::new("dragging-cannons");
        let mut app = drag_app(&folder);
        let set_up = |app: &mut App, size: BuildingSize| {
            let mut game = app.world_mut().resource_mut::<Game>();
            game.change(|day| {
                day.buildings[0].kind = BuildingKind::ArtilleryRange;
                day.buildings[0].size = size;
                Ok(())
            })
            .unwrap();
            app.update();
            drag(app, CAMP, BARRACKS);
            let expected = "Train 250 gunners|Then choose their cannons";
            assert_eq!(says(app).unwrap(), expected);
            button(app, false);
            assert!(is_open(app));
        };
        // Which ones there are, and whether they are possible.
        let choices = |app: &mut App| {
            let world = app.world_mut();
            let mut choices = world.query::<(Entity, &Choice, Has<InteractionDisabled>)>();
            let choices = choices.iter(world).map(|it| (it.0, it.1.0, !it.2));
            let mut choices: Vec<_> = choices.collect();
            let place = |kind| TroopKind::ALL.iter().position(|it| *it == kind);
            choices.sort_by_key(|it| place(it.1));
            choices
        };
        set_up(&mut app, BuildingSize::Medium);
        let possible: Vec<_> = choices(&mut app).iter().map(|it| it.2).collect();
        assert_eq!(possible, [true, true, false]);
        press_on_map(&mut app, KeyCode::Escape);

        set_up(&mut app, BuildingSize::Large);
        let heavy = choices(&mut app)[2];
        assert_eq!((heavy.1, heavy.2), (TroopKind::HeavyArtillery, true));
        click(&mut app, heavy.0);
        app.update();
        assert!(is_open(&mut app));
        let world = app.world_mut();
        let mut buttons = world.query::<(Entity, &Look)>();
        let button = buttons.iter(world).find(|it| *it.1 == Look::Primary);
        let button = button.unwrap().0;
        let cannons = day(&app).countries[0].stock.heavy_cannons;
        click(&mut app, button);
        assert_eq!(day(&app).countries[0].stock.heavy_cannons, cannons - 25);
        let day = day(&app);
        let product = day.product_of(&day.buildings[0]);
        assert_eq!(product, Some("Heavy artillery"));
    }

    #[test]
    fn everybody_can_be_dragged_into_a_fort() {
        const FORT: Vec2 = Vec2::new(45.0, 110.0);

        let folder = Folder::new("dragging-in");
        let mut app = drag_app(&folder);
        let leader = day(&app).unit(Unit::Person(day(&app).people[0].id));
        let home = leader.unwrap().place.unwrap();
        // As long as there is no fort, there is nothing for people and those who know everything.
        drag(&mut app, home, FORT);
        assert!(!app.world().resource::<LeftButton>().is_dragging);
        button(&mut app, false);
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            day.troops[0].kind = TroopKind::Artillery;
            let region = day.cities[0].region.unwrap();
            day.build(BuildingKind::Fort, FORT, 0.0, region)
        })
        .unwrap();
        app.update();
        load_figures(&mut app);
        app.update();

        for (from, before, after) in [(CAMP, "0", 250), (home, "250", 251)] {
            drag(&mut app, from, FORT);
            let expected = format!("Go into this fort|{before} of 1,000 inside");
            assert_eq!(says(&mut app).unwrap(), expected);
            assert!(app.world().resource::<Mark>().0.is_some());
            button(&mut app, false);
            assert!(!is_open(&mut app));
            assert!(figures(&mut app).is_empty() && says(&mut app).is_none());
            let fort = day(&app).buildings[1].id;
            assert_eq!(day(&app).count_garrison(fort), after);
        }
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        // Nobody is left on the map.
        load_figures(&mut app);
        drag(&mut app, CAMP, FORT);
        assert!(!app.world().resource::<LeftButton>().is_dragging);
    }

    #[test]
    fn units_can_be_dragged_into_an_army() {
        const ARMY: Vec2 = Vec2::new(40.0, 100.0);

        let folder = Folder::new("dragging-into-army");
        let mut app = drag_app(&folder);
        let mut game = app.world_mut().resource_mut::<Game>();
        let army = game.change(|day| {
            let gunners = add_troop(day, "Gunners", TroopKind::Artillery, 40);
            day.troops[1].place = ARMY.into();
            day.form_army(gunners, "Guard", None)
        });
        let army = army.unwrap();
        app.update();
        load_figures(&mut app);
        app.update();

        drag(&mut app, CAMP, ARMY);
        assert_eq!(says(&mut app).unwrap(), "Join Guard|40 people in 1 unit");
        let mark = app.world().resource::<Mark>().0.unwrap();
        assert!(mark.center.distance(ARMY) < 0.1);
        button(&mut app, false);
        assert!(!is_open(&mut app) && figures(&mut app).is_empty());
        assert_eq!(day(&app).troops[0].army, Some(army));
        assert_eq!(day(&app).unit(Unit::Army(army)).unwrap().people, 290);
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        // Armies themselves stay where they are.
        load_figures(&mut app);
        drag(&mut app, ARMY, BARRACKS);
        assert!(!app.world().resource::<LeftButton>().is_dragging);
        button(&mut app, false);

        // The leader of the country is somewhere else.
        let far = Vec2::new(70.0, 100.0);
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            day.people[0].place = Some(far.into());
            Ok(())
        })
        .unwrap();
        app.update();
        app.update();
        drag(&mut app, far, ARMY);
        let expected = "Mara Voss has to be in the same region as Guard.|";
        assert_eq!(says(&mut app).unwrap(), expected);
        button(&mut app, false);
        assert_eq!(day(&app).people[0].army, None);
    }

    #[test]
    fn ships_can_be_dragged_into_a_fleet() {
        const FLEET: Vec2 = Vec2::new(160.0, 70.0);
        const SHIP: Vec2 = Vec2::new(175.0, 70.0);

        let folder = Folder::new("dragging-into-fleet");
        drop(founded_game(&folder));
        let mut app = app_on(&folder, map);
        let mut game = app.world_mut().resource_mut::<Game>();
        let fleet = game.change(|day| {
            let first = add_ship(day, FLEET);
            add_ship(day, SHIP);
            day.form_army(first, "1st Fleet", None)
        });
        let fleet = fleet.unwrap();
        app.update();
        load_figures(&mut app);
        app.update();

        drag(&mut app, SHIP, FLEET);
        assert_eq!(says(&mut app).unwrap(), "Join 1st Fleet|1 ship");
        button(&mut app, false);
        assert_eq!(day(&app).ships[1].army, Some(fleet));
        assert_eq!(Vec2::from(day(&app).ships[1].place), FLEET);
    }

    #[test]
    fn nothing_happens_anywhere_else() {
        let folder = Folder::new("not-dragging");
        let mut app = drag_app(&folder);
        let before = day(&app).clone();
        drag(&mut app, CAMP, Vec2::new(40.0, 90.0));
        button(&mut app, false);
        assert!(!is_open(&mut app));
        // The Escape key lets go of it.
        drag(&mut app, CAMP, BARRACKS);
        press_on_map(&mut app, KeyCode::Escape);
        assert!(says(&mut app).is_none() && figures(&mut app).is_empty());
        button(&mut app, false);
        assert!(!is_open(&mut app));
        assert_eq!(*day(&app), before);

        // Here, it isn't possible.
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            day.countries[0].stock.iron = 3;
            Ok(())
        })
        .unwrap();
        app.update();
        drag(&mut app, CAMP, BARRACKS);
        assert!(says(&mut app).unwrap().contains("enough iron"));
        button(&mut app, false);
        assert!(!is_open(&mut app));
        // Another country's militia stays where it is.
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| day.choose_country(day.countries[1].id))
            .unwrap();
        app.update();
        drag(&mut app, CAMP, BARRACKS);
        assert!(!app.world().resource::<LeftButton>().is_dragging);
    }

    #[test]
    fn troops_and_armies_get_on_a_transport() {
        let folder = Folder::new("dragging-ship");
        let (harbor, ship, [gunners, person]) = with_transport();
        let mut game = founded_game(&folder);
        game.change(|day| {
            *day = harbor;
            day.form_army(person, "1st Army", Some(1))
        })
        .unwrap();
        drop(game);
        let mut app = app_on(&folder, map);
        app.update();
        load_figures(&mut app);
        app.update();
        let place_of = |app: &App, unit| day(app).unit(unit).unwrap().place.unwrap();
        let army = Unit::Army(day(&app).armies[0].id);
        let to = place_of(&app, ship);
        for (unit, taken) in [(gunners, "0"), (army, "300")] {
            let from = place_of(&app, unit);
            // So close to the ship, it would only be a click.
            drag(&mut app, from, from - 20.0 * Vec2::X);
            move_to(&mut app, to);
            app.update();
            let expected = format!("Get on Aurora|{taken} of 2,000 places are taken");
            assert_eq!(says(&mut app).unwrap(), expected);
            button(&mut app, false);
            assert!(day(&app).is_aboard(unit));
        }
        assert_eq!(day(&app).passengers(ship).count(), 2);
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
    }
}
