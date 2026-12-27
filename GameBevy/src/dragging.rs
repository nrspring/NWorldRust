//! Dragging a troop onto a building that can train it. On its way, a figure of it is at the cursor.
//! Over such a building, a ring says whether it can be trained there, and a few words say what that
//! takes, or why it isn't possible. Before anything is paid, a dialog asks whether the player
//! really wants that.

use bevy::{prelude::*, text::LineBreak, ui_widgets::Activate, window::PrimaryWindow};
use world_view_bevy::{
    Step as Phase,
    camera::Viewpoint,
    controls::{Keys, LeftButton, Pointer},
    map::WorldMap,
    models::Model,
    widgets::{BRASS, INK, Look, MUTED, Modal, PAPER, WARNING, bold, button, shadow, text},
};

use crate::{
    aim::{Aiming, Ring},
    buildings, camps,
    cards::{Notice, column, spawn_end},
    day::{Building, Day},
    dialogs::{Close, grouped, spawn_dialog, spawn_heading, spawn_tiles},
    founding::Founding,
    game::Game,
    ground,
    ids::{BuildingId, TroopId},
    news::counted,
    orders::Pictures,
    people::{color_of, figure_of},
    production::Training,
    radial::{Selected, Subjects},
    subject::Subject,
    tiles,
    troops::TroopKind,
    units::Unit,
};

/// How far the cursor has to get until something is dragged, in window pixels. Until then, it is a
/// click.
const STEADY: f32 = 5.0;

/// Where the words are, seen from the cursor, and how far they are from the edges of the window at
/// least, in window pixels.
const BESIDE: Vec2 = Vec2::new(20.0, 18.0);
const EDGE: f32 = 8.0;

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
                    .run_if(resource_exists::<Game>)
                    .run_if(resource_exists::<Viewpoint>)
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

/// The troop that the mouse holds on to at the moment, if there is one.
#[derive(Resource, Default)]
pub struct Dragging {
    held: Option<Held>,
    /// The building under the cursor.
    target: Option<Target>,
}

struct Held {
    troop: TroopId,
    /// Where the button went down in the window.
    start: Vec2,
    is_moving: bool,
}

struct Target {
    building: BuildingId,
    /// Where its middle is, as a map position.
    place: Vec2,
    ring: Ring,
    /// What it takes to train the troop there, or why that isn't possible.
    training: Result<Training, String>,
}

impl Dragging {
    /// The ring around the building under the cursor, and whether the troop can be trained there.
    pub fn ring(&self) -> Option<(Vec2, Ring, bool)> {
        let target = self.target.as_ref()?;
        Some((target.place, target.ring, target.training.is_ok()))
    }

    /// The troop, once it is on its way.
    fn moving(&self) -> Option<TroopId> {
        let held = self.held.as_ref().filter(|it| it.is_moving);
        held.map(|it| it.troop)
    }
}

/// The region where a troop is.
fn region_of(day: &Day, troop: TroopId, map: &WorldMap) -> Option<u16> {
    ground::region_at(map, day.unit(Unit::Troop(troop))?.place?)
}

/// Finds out whether the mouse holds on to a troop of the player's country that can learn
/// something. The map stays where it is then.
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
        let day = game.day();
        let can_be_trained = |id: &TroopId| {
            let troop = day.troop(*id);
            troop.is_some_and(|it| it.kind.can_be_trained() && Some(it.country) == day.player)
        };
        dragging.held = pointer.position().and_then(|start| {
            let Some(Subject::Unit(Unit::Troop(troop))) = subjects.unit_at(start) else {
                return None;
            };
            Some(troop).filter(can_be_trained).map(|troop| Held {
                troop,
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

/// The building under the cursor that trains somebody.
fn building_at<'a>(
    day: &'a Day,
    cursor: Vec2,
    place: Option<Vec2>,
    subjects: &Subjects,
) -> Option<&'a Building> {
    let trains = |it: &&Building| TroopKind::trained_in(it.kind).next().is_some();
    if let Some(Subject::Building(id)) = subjects.building_at(cursor) {
        return day.building(id).filter(trains);
    }
    // The ground around it is good enough.
    let is_near = |it: &&Building| {
        let reach = buildings::reach(it.kind);
        place.is_some_and(|place| it.place().distance(place) < reach)
    };
    day.buildings.iter().filter(trains).find(is_near)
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
    let troop = held.troop;
    let is_there = day
        .unit(Unit::Troop(troop))
        .is_some_and(|it| it.place.is_some());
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
    let building = cursor.and_then(|cursor| {
        let place = pointer.place(&viewpoint, &map).map(Vec3::xz);
        building_at(day, cursor, place, &subjects)
    });
    dragging.target = building.map(|it| Target {
        building: it.id,
        place: it.place(),
        ring: buildings::ring(it.kind),
        training: day.check_training(troop, it.id, region_of(day, troop, &map)),
    });
    if buttons.pressed(MouseButton::Left) {
        return;
    }
    if let Some(target) = &dragging.target
        && target.training.is_ok()
    {
        commands.run_system_cached_with(ask, (troop, target.building));
    }
    *dragging = Dragging::default();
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
    let unit = dragging.moving().and_then(|it| day.unit(Unit::Troop(it)));
    // At a building, it is already where it would come out. Nobody could see it behind that.
    let target = dragging.target.as_ref();
    let target = target.and_then(|it| day.building(it.building));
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
            Name::new("What a troop can become"),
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
fn terms(training: &Training) -> String {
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
    let target = dragging.target.as_ref();
    let troop = dragging.moving().and_then(|it| game.day().troop(it));
    let (Some(target), Some(troop), Some(cursor)) = (target, troop, window.cursor_position())
    else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    let (title, color, more) = match &target.training {
        Ok(training) => {
            let members = grouped(troop.members.into());
            let title = format!("Train {members} {}", training.kind.noun());
            (title, PAPER, terms(training))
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
}

fn ask(
    In((troop, building)): In<(TroopId, BuildingId)>,
    game: Res<Game>,
    map: Res<WorldMap>,
    pictures: Res<Pictures>,
    mut commands: Commands,
) {
    let day = game.day();
    let training = day.check_training(troop, building, region_of(day, troop, &map));
    let (Ok(training), Some(trained)) = (training, day.troop(troop)) else {
        return;
    };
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
    let question = Question { troop, building };
    spawn_dialog(&mut commands, question, size, |card| {
        let kind = training.kind.noun();
        spawn_heading(card, color, &format!("Train {} as {kind}?", trained.name));
        if let Some(picture) = picture {
            card.spawn((ImageNode::new(picture), image));
        }
        card.spawn(below(16.0)).with_children(|facts| {
            let members = grouped(trained.members.into());
            let days = counted(training.days as usize, "day");
            let facts_shown = vec![("Members", members), ("Ready in", days)];
            spawn_tiles(facts, 160.0, facts_shown);
        });
        let cost = training.cost.in_words();
        let pay = grouped(training.kind.pay() * u64::from(trained.members));
        let words = format!(
            "This costs {cost}. All of it is paid now. After that, they get {pay} coins a day."
        );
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

fn train(
    _: On<Activate>,
    question: Single<&Question>,
    map: Res<WorldMap>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
    mut commands: Commands,
) {
    let Question { troop, building } = **question;
    let result = game.change(|day| {
        let region = region_of(day, troop, &map);
        let trainer = day.building(building).ok_or("There is no such building.")?;
        let place = camps::outside_building(&map, day, trainer);
        // They can also come out where they have gone in.
        let place = place.or_else(|| day.unit(Unit::Troop(troop))?.place);
        let place = place.ok_or("There is no such troop.")?;
        day.train(troop, building, region, place)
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
        buildings::tests::building_app,
        data_folder::tests::Folder,
        day::{BuildingKind, BuildingSize},
        dialogs::tests::{click, is_open, words_in},
        founding::tests::{day, move_to, press_on_map},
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
        let expected = "Train 250 light troops|5,000 coins, 250 iron  \u{b7}  3 days";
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
        let light = TroopKind::LightTroops;
        assert_eq!(
            drag_as(&mut app, light, BuildingSize::Medium).unwrap(),
            "Only a large barracks can train heavy troops.|"
        );
        assert_eq!(
            drag_as(&mut app, light, BuildingSize::Large).unwrap(),
            "Train 250 heavy troops|15,000 coins, 750 iron  \u{b7}  5 days"
        );
        assert_eq!(
            drag_as(&mut app, TroopKind::Archers, BuildingSize::Large).unwrap(),
            "Archers can't be trained in this barracks.|"
        );
        for kind in [
            TroopKind::HeavyTroops,
            TroopKind::LongArchers,
            TroopKind::HeavyCavalry,
        ] {
            assert_eq!(drag_as(&mut app, kind, BuildingSize::Large), None);
        }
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
}
