//! Labels around a city, a unit or a building that the player has clicked on. They say what
//! matters most about it, and one of them opens a dialog with the rest. A click elsewhere on the
//! map closes them, and so does the Escape key. When somebody can go to where that click is, it
//! sends them there.
//!
//! During a battle, `battle_menu.rs` puts its own labels around whoever is selected.

use std::f32::consts::TAU;

use bevy::{
    ecs::system::SystemParam, prelude::*, text::LineBreak, time::Real, ui_widgets::Activate,
    window::PrimaryWindow,
};
use world_view_bevy::{
    Step,
    camera::Viewpoint,
    cities::City,
    controls::{Clicks, Keys, Pointer},
    figures::Pose,
    map::WorldMap,
    models::{Model, Shape, first_in_sight},
    roads::Footprint,
    sight::{height_at, is_behind_land, meet},
    widgets::{BRASS, CoversMap, INK, LINE, MUTED, PAPER, WARNING, bold, pill_button, text},
};

use crate::{
    aim::Aiming,
    battle::PutAway,
    blur::Disc,
    building_dialog::{self, BuildingDialogPlugin},
    building_signs,
    buildings::Structure,
    crowds::{self, Crowds},
    dialogs::DialogKeys,
    flag::small_flag,
    footer,
    founding::Founding,
    game::Game,
    header,
    moves::{self, MovesPlugin, Travel, Travels},
    people::{self, Figures},
    reach::Goal,
    resupplying,
    signs::{self, Plate},
    subject::{About, Subject},
    subject_dialog::{self, SubjectDialogPlugin},
    towns::{self, Town},
    units::Unit,
};

/// How far it is at least from the middle of something to its edge, and at most, in window pixels.
/// The labels are further out than that by a gap. The most is not much, so that the ring stays
/// small. Part of a large city is behind the labels then.
const NEAREST: Vec2 = Vec2::new(20.0, 22.0);
const FARTHEST: Vec2 = Vec2::new(45.0, 35.0);
const GAP: f32 = 20.0;

/// How far they stay from the edges of the free part of the window.
const EDGE: f32 = 8.0;

/// How wide the soft band of the ring around them is.
const BAND: f32 = 9.0;

/// How long they need to get to their places, in seconds, and how far out they begin, compared to
/// that.
const OPENING: f32 = 0.16;
const FROM: f32 = 0.4;

/// How far next to the buildings of a city a click can be and still mean it, in map pixels, and
/// how far from its middle in any case, in window pixels.
const BESIDE: f32 = 0.8;
const EASY: f32 = 12.0;

/// How far a click can be from where somebody can go and still send them there, in map pixels and
/// in window pixels. The larger one counts.
const CLOSE: f32 = 0.8;
const CLOSE_IN_WINDOW: f32 = 6.0;

pub struct RadialPlugin;

impl Plugin for RadialPlugin {
    fn build(&self, app: &mut App) {
        let is_different =
            resource_changed::<Selected>.or_eager(resource_exists_and_changed::<Game>);
        app.init_resource::<Selected>()
            .init_resource::<Taken>()
            .init_resource::<Disc>()
            .add_plugins((SubjectDialogPlugin, BuildingDialogPlugin, MovesPlugin))
            .add_observer(put_away)
            .add_systems(Startup, spawn_layer)
            .add_systems(
                Update,
                (
                    (use_key, use_click, forget)
                        .chain()
                        .after(Step::Navigate)
                        .before(DialogKeys)
                        .before(Travels),
                    find_goal.after(Travels).before(Aiming::Show),
                    (spawn_labels.run_if(is_different), place_labels)
                        .chain()
                        .before(people::Signs)
                        .in_set(Step::Show),
                )
                    .run_if(resource_exists::<Game>)
                    .run_if(resource_exists::<Viewpoint>)
                    .run_if(resource_exists::<WorldMap>),
            )
            .add_systems(
                Update,
                hide_names
                    .after(towns::Names)
                    .after(people::Signs)
                    .in_set(Step::Show),
            );
    }
}

/// What the labels are about, if there are any.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq)]
pub struct Selected(pub Option<Subject>);

/// Where the labels are in the window, or will be in a moment. Names make way for them.
#[derive(Resource, Default, Debug, PartialEq)]
pub struct Taken(pub Vec<Rect>);

/// What the labels are in, with how long ago they appeared, in seconds. It is in front of all names
/// on the map.
#[derive(Component, Default)]
pub struct Fan {
    pub age: f32,
}

/// One of the labels. They have numbers, clockwise from the one at the top.
#[derive(Component)]
struct Label(usize);

/// The ring that the labels sit on.
#[derive(Component)]
struct Ring;

/// The line from what the labels are about to the one with this number.
#[derive(Component)]
struct Spoke(usize);

fn spawn_layer(mut commands: Commands) {
    commands.spawn((Name::new("Labels"), Fan::default(), signs::layer(4)));
}

/// Everything that the player can click on.
#[derive(SystemParam)]
pub struct Subjects<'w, 's> {
    viewpoint: Res<'w, Viewpoint>,
    map: Res<'w, WorldMap>,
    figures: Figures<'w, 's>,
    cities: Query<'w, 's, (&'static Town, &'static City)>,
    structures: Query<
        'w,
        's,
        (
            &'static Structure,
            &'static Model,
            &'static Footprint,
            Option<&'static Shape>,
        ),
    >,
    /// The names over them.
    plates: Query<
        'w,
        's,
        (
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static InheritedVisibility,
            &'static ChildOf,
        ),
        With<Plate>,
    >,
    unit_names: Query<'w, 's, &'static people::Anchor>,
    city_names: Query<'w, 's, &'static towns::Anchor>,
    building_signs: Query<'w, 's, &'static building_signs::Anchor>,
}

impl Subjects<'_, '_> {
    /// A unit, a building, or whatever has its name there.
    fn right_at(&self, cursor: Vec2) -> Option<Subject> {
        self.figure_at(cursor)
            .map(Subject::Unit)
            .or_else(|| self.named_at(cursor))
            .or_else(|| self.building_at(cursor))
    }

    /// The unit whose figure is under the cursor.
    pub fn figure_at(&self, cursor: Vec2) -> Option<Unit> {
        let figure = self.figures.at(cursor, &self.viewpoint, &self.map);
        figure.map(|it| it.0)
    }

    /// The same, or the unit that has its name there.
    pub fn unit_at(&self, cursor: Vec2) -> Option<Subject> {
        let named = || self.named_at(cursor);
        let named = || named().filter(|it| matches!(it, Subject::Unit(_)));
        self.figure_at(cursor).map(Subject::Unit).or_else(named)
    }

    /// A city or a building such as a mine, if the cursor is on it or on the sign over it.
    pub fn built_at(&self, cursor: Vec2) -> Option<Subject> {
        let named = self.named_at(cursor);
        let named = named.filter(|it| !matches!(it, Subject::Unit(_)));
        named.or_else(|| self.building_at(cursor)).or_else(|| {
            let place = meet(&self.map, self.viewpoint.sight(cursor))?.xz();
            let mut cities = self.cities.iter();
            let city = cities.find(|(_, city)| city.distance(place) <= 0.0)?;
            Some(Subject::City(city.0.0))
        })
    }

    /// Where a click would send whoever is selected, if they can get there.
    fn goal_at(&self, cursor: Vec2, travel: &Travel) -> Option<Goal> {
        let (_, reach) = travel.reach.as_ref()?;
        let place = meet(&self.map, self.viewpoint.sight(cursor))?;
        let close = CLOSE.max(CLOSE_IN_WINDOW / self.viewpoint.scale_at(place));
        reach.goal_near(&self.map, place.xz(), close)
    }

    /// The building outside of a city that is right under the cursor.
    pub fn building_at(&self, cursor: Vec2) -> Option<Subject> {
        let structures = self.structures.iter();
        let models = structures.filter_map(|(it, model, _, shape)| Some((it.0, model, shape?)));
        let sight = self.viewpoint.sight(cursor);
        first_in_sight(models, sight, &self.map, 0.0).map(Subject::Building)
    }

    fn named_at(&self, cursor: Vec2) -> Option<Subject> {
        let mut anchors = Vec::new();
        for (node, transform, is_shown, parent) in &self.plates {
            let cursor = cursor / node.inverse_scale_factor();
            if is_shown.get() && node.contains_point(*transform, cursor) {
                anchors.push(parent.parent());
            }
        }
        // The names of units are in front.
        let mut anchors = anchors.iter();
        let unit = anchors.clone().find_map(|it| self.unit_names.get(*it).ok());
        if let Some(unit) = unit {
            return Some(Subject::Unit(unit.0));
        }
        let city = anchors.clone().find_map(|it| self.city_names.get(*it).ok());
        if let Some((town, _)) = city.and_then(|it| self.cities.get(it.0).ok()) {
            return Some(Subject::City(town.0));
        }
        let sign = anchors.find_map(|it| self.building_signs.get(*it).ok())?;
        Some(Subject::Building(sign.0))
    }

    /// The city or the building that is on the ground there, or close enough to it.
    pub fn nearest_to(&self, cursor: Vec2) -> Option<Subject> {
        let place = meet(&self.map, self.viewpoint.sight(cursor))?;
        let easy = EASY / self.viewpoint.scale_at(place);
        let cities = self.cities.iter().map(|(town, city)| {
            let reach = city.reach() + BESIDE;
            (Subject::City(town.0), city.middle(), reach)
        });
        let structures = self.structures.iter().map(|(it, _, ground, _)| {
            let subject = Subject::Building(it.0);
            (subject, ground.center, ground.reach)
        });
        let near = cities
            .chain(structures)
            .filter_map(|(subject, middle, reach)| {
                let distance = middle.distance(place.xz());
                let is_near = distance < easy.max(reach);
                is_near.then_some((subject, distance - reach))
            });
        Some(near.min_by(|a, b| a.1.total_cmp(&b.1))?.0)
    }

    /// Where something is in the window, if it can be seen.
    fn outline(&self, subject: Subject) -> Option<Outline> {
        let Self { viewpoint, map, .. } = self;
        let is_seen = |place: &Vec3| {
            viewpoint.is_ahead(*place) && !is_behind_land(map, viewpoint.eye(), *place)
        };
        let around = |middle: Vec2, reach: f32| {
            let place = middle.extend(height_at(map, middle)).xzy();
            let place = Some(place).filter(is_seen)?;
            let reach = reach * viewpoint.scale_at(place);
            Some(Outline {
                middle: viewpoint.cursor_at(place),
                // Seen from the side, it is flat.
                reach: Vec2::new(reach, reach * viewpoint.tilt().cos()),
            })
        };
        match subject {
            Subject::City(id) => {
                let (_, city) = self.cities.iter().find(|it| it.0.0 == id)?;
                around(city.middle(), city.reach())
            }
            Subject::Building(id) => {
                let (_, _, ground, _) = self.structures.iter().find(|it| it.0.0 == id)?;
                around(ground.center, ground.reach)
            }
            Subject::Unit(id) => {
                let (model, shape) = self.figures.first_of(id)?;
                outline_of(model, shape, viewpoint, map)
            }
        }
    }
}

/// Where a figure is in the window, if it can be seen.
pub fn outline_of(
    model: &Model,
    shape: &Shape,
    viewpoint: &Viewpoint,
    map: &WorldMap,
) -> Option<Outline> {
    let pose = Pose::new(model, shape, viewpoint, map);
    let is_seen = viewpoint.is_ahead(pose.head) && !is_behind_land(map, viewpoint.eye(), pose.head);
    let [feet, head] = [pose.feet, pose.head].map(|it| viewpoint.cursor_at(it));
    let breadth = pose.breadth * viewpoint.scale_at(pose.feet);
    is_seen.then(|| Outline {
        middle: feet.midpoint(head),
        reach: Vec2::new(0.8 * breadth, 0.5 * feet.distance(head)),
    })
}

/// The labels go away together with what they are about.
fn put_away(_: On<PutAway>, mut commands: Commands) {
    commands.run_system_cached(clear);
}

/// Takes all labels away.
pub fn clear(
    mut selected: ResMut<Selected>,
    mut taken: ResMut<Taken>,
    mut disc: ResMut<Disc>,
    layer: Single<Entity, With<Fan>>,
    mut commands: Commands,
) {
    selected.0 = None;
    taken.0.clear();
    *disc = Disc::default();
    commands.entity(*layer).despawn_children();
}

fn use_key(keys: Keys, mut selected: ResMut<Selected>) {
    if selected.0.is_some() && keys.just_pressed(KeyCode::Escape) {
        selected.0 = None;
    }
}

fn use_click(
    founding: Res<Founding>,
    mut clicks: Clicks,
    subjects: Subjects,
    (travel, crowds): (Res<Travel>, Res<Crowds>),
    mut selected: ResMut<Selected>,
    mut commands: Commands,
) {
    let Some(cursor) = clicks.next(founding.step.is_none()) else {
        return;
    };
    // A name that several share opens a list of them.
    if subjects.figure_at(cursor).is_none()
        && let Some(Subject::Unit(unit)) = subjects.unit_at(cursor)
        && let Some(crowd) = crowds.led_by(unit)
    {
        commands.run_system_cached_with(crowds::open, crowd.clone());
        return;
    }
    let there = subjects.right_at(cursor);
    let goal = there.is_none().then(|| subjects.goal_at(cursor, &travel));
    if let Some(goal) = goal.flatten() {
        commands.run_system_cached_with(moves::send, goal);
        return;
    }
    let there = there.or_else(|| subjects.nearest_to(cursor));
    selected.set_if_neq(Selected(there));
}

/// Finds out where a click would send whoever is selected.
fn find_goal(pointer: Pointer, subjects: Subjects, mut travel: ResMut<Travel>) {
    let cursor = pointer.position().filter(|_| pointer.is_on_map());
    let cursor = cursor.filter(|_| travel.reach.is_some());
    let cursor = cursor.filter(|it| subjects.right_at(*it).is_none());
    let goal = cursor.and_then(|it| subjects.goal_at(it, &travel));
    let goal = goal.map(|it| it.place);
    if travel.goal != goal {
        travel.goal = goal;
    }
}

/// While the player does something else, there are no labels. The same is so when what they are
/// about is gone.
fn forget(game: Res<Game>, founding: Res<Founding>, mut selected: ResMut<Selected>) {
    let is_there = |it: Subject| founding.step.is_none() && it.has_place(game.day());
    if selected.0.is_some_and(|it| !is_there(it)) {
        selected.0 = None;
    }
}

fn spawn_labels(
    game: Res<Game>,
    selected: Res<Selected>,
    fan: Single<(Entity, &mut Fan)>,
    mut commands: Commands,
) {
    let (layer, mut fan) = fan.into_inner();
    let mut layer = commands.entity(layer);
    layer.despawn_children();
    if selected.is_changed() {
        fan.age = 0.0;
    }
    if let Some(about) = selected.0.and_then(|it| it.about(game.day())) {
        layer.with_children(|layer| fill_layer(layer, about));
    }
}

fn fill_layer(layer: &mut ChildSpawnerCommands, about: About) {
    let extra = [about.country.is_some(), about.short_of.is_some()];
    let count = 3 + extra.into_iter().filter(|it| *it).count();
    spawn_ring(layer, count);
    spawn_label(layer, 0, BRASS, |label| {
        label.spawn((bold(about.name, 15.0, PAPER), single_line()));
    });
    let edge = if about.trouble.is_some() || about.is_cut_off {
        WARNING
    } else {
        LINE
    };
    spawn_label(layer, 1, edge, |label| {
        if let Some(trouble) = about.trouble {
            label.spawn((bold(trouble, 13.0, WARNING), single_line()));
            return;
        }
        if about.is_cut_off {
            label.spawn((bold("Can't be resupplied", 13.0, WARNING), single_line()));
        }
        if let Some((what, value)) = about.facts.first() {
            label.spawn((text(*what, 12.0, MUTED), single_line()));
            label.spawn((bold(value, 13.0, PAPER), single_line()));
        }
    });
    spawn_button(layer, 2, "More ...").observe(open_dialog);
    if let Some(country) = about.country {
        spawn_label(layer, 3, LINE, |label| {
            label.spawn(small_flag(country.color, 11.0));
            label.spawn((bold(country.name.clone(), 13.0, PAPER), single_line()));
        });
    }
    // It is only there for units, and all of them belong to a country.
    if let Some(left) = about.short_of {
        let words = format!("Resupply  \u{b7}  {left}%");
        spawn_button(layer, count - 1, &words).observe(resupply);
    }
}

/// A soft dark band with a bright line in the middle of it, so that it shows on any ground. There is
/// also a line to each of the labels, which come next.
pub fn spawn_ring(layer: &mut ChildSpawnerCommands, labels: usize) {
    let circle = |width: f32| Node {
        position_type: PositionType::Absolute,
        border: UiRect::all(px(width)),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    let mut line = circle(1.5);
    // In the middle of the band.
    let inset = px((BAND - 1.5) / 2.0 - BAND);
    (line.left, line.right, line.top, line.bottom) = (inset, inset, inset, inset);
    layer
        .spawn((
            Ring,
            circle(BAND),
            BorderColor::all(INK.with_alpha(0.35)),
            UiTransform::default(),
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .with_child((
            line,
            BorderColor::all(BRASS.with_alpha(0.85)),
            Pickable::IGNORE,
        ));
    for number in 0..labels {
        let line = Node {
            position_type: PositionType::Absolute,
            width: px(1),
            height: px(1.5),
            ..default()
        };
        layer.spawn((
            Spoke(number),
            line,
            BackgroundColor(BRASS.with_alpha(0.7)),
            UiTransform::default(),
            Visibility::Hidden,
            Pickable::IGNORE,
        ));
    }
}

/// A label that the player can click on.
pub fn spawn_button<'a>(
    layer: &'a mut ChildSpawnerCommands,
    number: usize,
    words: &str,
) -> EntityCommands<'a> {
    let mut pill = layer.spawn((
        Label(number),
        CoversMap,
        pill_button(),
        UiTransform::default(),
        Visibility::Hidden,
    ));
    pill.entry::<Node>()
        .and_modify(|mut node| node.position_type = PositionType::Absolute);
    pill.with_child((text(words, 13.0, PAPER), single_line()));
    pill
}

pub fn single_line() -> TextLayout {
    TextLayout::linebreak(LineBreak::NoWrap)
}

pub fn spawn_label(
    layer: &mut ChildSpawnerCommands,
    number: usize,
    edge: Color,
    fill: impl FnOnce(&mut ChildSpawnerCommands),
) {
    let node = Node {
        position_type: PositionType::Absolute,
        align_items: AlignItems::Center,
        column_gap: px(7),
        padding: UiRect::axes(px(11), px(5)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    layer
        .spawn((
            Label(number),
            CoversMap,
            node,
            BackgroundColor(INK),
            BorderColor::all(edge),
            BoxShadow::new(Color::BLACK.with_alpha(0.35), px(0), px(2), px(0), px(7)),
            UiTransform::default(),
            Visibility::Hidden,
        ))
        .with_children(fill);
}

fn resupply(_: On<Activate>, selected: Res<Selected>, mut commands: Commands) {
    if let Some(Subject::Unit(unit)) = selected.0 {
        commands.run_system_cached_with(resupplying::resupply_on_map, unit);
    }
}

fn open_dialog(_: On<Activate>, game: Res<Game>, selected: Res<Selected>, mut commands: Commands) {
    match selected.0 {
        Some(Subject::Building(id)) => commands.run_system_cached_with(building_dialog::open, id),
        Some(subject) => subject_dialog::open(&mut commands, game.day(), subject),
        None => {}
    }
}

/// Where something is in the window, and how far it reaches from its middle to the sides, and up
/// and down.
#[derive(Clone, Copy, Debug)]
pub struct Outline {
    middle: Vec2,
    reach: Vec2,
}

fn place_labels(
    selected: Res<Selected>,
    subjects: Subjects,
    travel: Res<Travel>,
    mut labels: Labels,
) {
    let outline = selected.0.and_then(|it| subjects.outline(it));
    labels.place(outline, travel.reach.is_some());
}

/// Everything that is around whatever is selected.
#[derive(SystemParam)]
pub struct Labels<'w, 's> {
    time: Res<'w, Time<Real>>,
    window: Single<'w, 's, &'static Window, With<PrimaryWindow>>,
    taken: ResMut<'w, Taken>,
    disc: ResMut<'w, Disc>,
    fan: Single<'w, 's, &'static mut Fan>,
    labels: Query<
        'w,
        's,
        (
            &'static Label,
            &'static ComputedNode,
            &'static mut UiTransform,
            &'static mut Visibility,
        ),
        (Without<Spoke>, Without<Ring>),
    >,
    spokes: Query<
        'w,
        's,
        (
            &'static Spoke,
            &'static mut UiTransform,
            &'static mut Visibility,
        ),
        (Without<Label>, Without<Ring>),
    >,
    ring: Option<
        Single<
            'w,
            's,
            (
                &'static mut Node,
                &'static mut UiTransform,
                &'static mut Visibility,
            ),
            (With<Ring>, Without<Label>, Without<Spoke>),
        >,
    >,
}

impl Labels<'_, '_> {
    /// Puts them around something, or hides them if that can't be seen. `is_clear` is whether the
    /// ground there has to stay sharp.
    pub fn place(&mut self, outline: Option<Outline>, is_clear: bool) {
        let Self {
            time,
            window,
            taken,
            disc,
            fan,
            labels,
            spokes,
            ring,
        } = self;
        let free = Rect {
            min: Vec2::new(0.0, header::HEIGHT),
            max: window.size() - Vec2::new(0.0, footer::HEIGHT),
        };
        let outline = outline.filter(|it| free.contains(it.middle));
        let mut sizes = vec![Vec2::ZERO; labels.iter().count()];
        for (Label(number), node, ..) in labels.iter() {
            sizes[*number] = node.size() * node.inverse_scale_factor();
        }
        // In the first frame, nobody knows how large they are.
        let is_ready = sizes.iter().all(|it| it.min_element() > 0.0);
        let Some(outline) = outline.filter(|_| is_ready) else {
            let labels = labels.iter_mut().map(|it| it.3);
            for mut visibility in labels.chain(spokes.iter_mut().map(|it| it.2)) {
                visibility.set_if_neq(Visibility::Hidden);
            }
            if let Some(ring) = ring {
                ring.2.set_if_neq(Visibility::Hidden);
            }
            taken.set_if_neq(Taken::default());
            disc.set_if_neq(Disc::default());
            return;
        };

        // The first frame can take long.
        fan.age += time.delta_secs().min(0.05);
        let way = (fan.age / OPENING).min(1.0);
        let share = FROM.lerp(1.0, 1.0 - (1.0 - way).powi(3));
        let free = free.inflate(-EDGE);
        let Fanned {
            middle,
            radius,
            places,
        } = arrange(outline, share, &sizes, free);
        taken.set_if_neq(Taken(arrange(outline, 1.0, &sizes, free).places));
        // Up to the ring, which covers the edge. The ground that somebody can go to has to stay sharp.
        disc.set_if_neq(Disc {
            middle,
            radius: share * radius,
            is_clear,
        });
        if let Some(ring) = ring {
            let (node, transform, visibility) = &mut **ring;
            // The band is around the circle that the middles of the labels are on.
            let across = px(2.0 * radius + BAND);
            if node.width != across {
                (node.width, node.height) = (across, across);
            }
            let corner = middle - Vec2::splat(radius + BAND / 2.0);
            transform.set_if_neq(UiTransform {
                translation: Val2::px(corner.x, corner.y),
                scale: Vec2::splat(share),
                ..default()
            });
            visibility.set_if_neq(Visibility::Inherited);
        }
        for (Label(number), _, mut transform, mut visibility) in labels.iter_mut() {
            let Vec2 { x, y } = places[*number].min;
            transform.set_if_neq(UiTransform {
                translation: Val2::px(x, y),
                scale: Vec2::splat(share),
                ..default()
            });
            visibility.set_if_neq(Visibility::Inherited);
        }
        for (Spoke(number), mut transform, mut visibility) in spokes.iter_mut() {
            let Some([start, end]) = spoke(outline, places[*number]) else {
                visibility.set_if_neq(Visibility::Hidden);
                continue;
            };
            // It is a dot in the upper left corner that gets as long as it has to be.
            let middle = start.midpoint(end) - Vec2::new(0.5, 0.75);
            transform.set_if_neq(UiTransform {
                translation: Val2::px(middle.x, middle.y),
                scale: Vec2::new(start.distance(end), 1.0),
                rotation: Rot2::radians((end - start).to_angle()),
            });
            visibility.set_if_neq(Visibility::Inherited);
        }
    }
}

/// Hides the names on the map that would make it hard to read the labels in front of them.
fn hide_names(
    disc: Res<Disc>,
    plates: Query<(&ComputedNode, &UiGlobalTransform, &ChildOf), With<Plate>>,
    mut anchors: Query<&mut Visibility>,
) {
    for (node, transform, parent) in &plates {
        let scale = node.inverse_scale_factor();
        let place = Rect::from_center_size(scale * transform.translation, scale * node.size());
        if disc.hides(place)
            && let Ok(mut visibility) = anchors.get_mut(parent.parent())
        {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

/// The circle that the labels are on, and where each of them is.
struct Fanned {
    middle: Vec2,
    radius: f32,
    places: Vec<Rect>,
}

/// Where labels of these sizes go around something, clockwise from the top, with their middles on a
/// circle. If one of them would be outside of the free part of the window, all of them move.
/// `share` is how far out they are at the moment, from 0 to 1.
fn arrange(outline: Outline, share: f32, sizes: &[Vec2], free: Rect) -> Fanned {
    let ring = outline.reach.clamp(NEAREST, FARTHEST) + GAP;
    let way = |number: usize| {
        let (east, north) = (TAU * number as f32 / sizes.len() as f32).sin_cos();
        Vec2::new(east, -north)
    };
    // Large enough that none of them covers what they are about, but not larger than the window
    // has room for.
    let needed = sizes.iter().enumerate();
    let needed = needed.map(|(number, size)| (way(number) * (ring + size / 2.0)).length());
    let largest = sizes.iter().fold(Vec2::ZERO, |all, size| all.max(*size));
    let room = ((free.size() - largest) / 2.0).min_element();
    let radius = needed.fold(0.0, f32::max).min(room.max(NEAREST.y + GAP));

    let around = |share: f32| {
        sizes.iter().enumerate().map(move |(number, size)| {
            let middle = outline.middle + share * radius * way(number);
            Rect::from_center_size(middle, *size)
        })
    };
    let circle = Rect::from_center_size(outline.middle, Vec2::splat(2.0 * radius + BAND));
    let all = around(1.0).fold(circle, |a, b| a.union(b));
    // If there isn't enough room, the upper left corner matters more.
    let shift = (free.max - all.max).min(Vec2::ZERO);
    let shift = shift.max(free.min - all.min);
    let shifted = around(share).map(|it| Rect {
        min: it.min + shift,
        max: it.max + shift,
    });
    Fanned {
        middle: outline.middle + shift,
        radius,
        places: shifted.collect(),
    }
}

/// The two ends of the line from the edge of something to a label, unless that is right there.
fn spoke(outline: Outline, label: Rect) -> Option<[Vec2; 2]> {
    let Outline { middle, reach } = outline;
    let end = middle.clamp(label.min, label.max);
    let way = end - middle;
    // How much of that is inside.
    let inside = (way / reach.clamp(NEAREST, FARTHEST)).length().recip();
    (inside < 1.0).then(|| [middle + inside * way, end])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        buildings::tests::building_app,
        data_folder::tests::Folder,
        day::{
            BuildingKind, Day,
            tests::{GROUND, SPOT},
        },
        dialogs::tests::{click, find, is_open, words_in},
        founding::{
            self,
            tests::{app, click_at, day, press_on_map},
        },
        game::tests::founded_game,
        people::tests::load_figures,
    };

    fn radial_app(folder: &Folder) -> App {
        drop(founded_game(folder));
        let mut app = app(folder);
        load_figures(&mut app);
        app
    }

    fn selected(app: &App) -> Option<Subject> {
        app.world().resource::<Selected>().0
    }

    /// What the labels say, clockwise from the top.
    fn shown(app: &mut App) -> Vec<Vec<String>> {
        let world = app.world_mut();
        let mut labels = world.query::<(Entity, &Label)>();
        let mut labels: Vec<_> = labels.iter(world).map(|it| (it.1.0, it.0)).collect();
        labels.sort();
        let words = labels.into_iter().map(|(_, label)| words_in(app, label));
        words.collect()
    }

    #[test]
    fn a_click_says_what_something_is() {
        let folder = Folder::new("radial");
        let mut app = radial_app(&folder);
        assert!(shown(&mut app).is_empty());

        click_at(&mut app, SPOT);
        let leader = Subject::Unit(Unit::Person(day(&app).people[0].id));
        assert_eq!(selected(&app), Some(leader));
        let expected = [
            vec!["Mara Voss"],
            vec!["Title", "Queen"],
            vec!["More ..."],
            vec!["Aldoria"],
        ];
        assert_eq!(shown(&mut app), expected);

        // From far away, the figure is in front of the city.
        let mut game = app.world_mut().resource_mut::<Game>();
        let aside = SPOT + Vec2::new(0.0, 25.0);
        let walk = |day: &mut Day| day.place_person(day.people[0].id, aside, GROUND.region);
        game.change(walk).unwrap();
        app.update();
        let city = find::<Town>(&mut app);
        let middle = app.world().get::<City>(city).unwrap().middle();
        click_at(&mut app, middle);
        let city = Subject::City(day(&app).cities[0].id);
        assert_eq!(selected(&app), Some(city));
        let expected = [
            vec!["Port Aldor"],
            vec!["Population", "10,000"],
            vec!["More ..."],
            vec!["Aldoria"],
        ];
        assert_eq!(shown(&mut app), expected);

        // A click elsewhere closes them.
        click_at(&mut app, Vec2::new(80.0, 120.0));
        assert_eq!(selected(&app), None);
        assert!(shown(&mut app).is_empty());
    }

    #[test]
    fn there_is_more_to_know() {
        let folder = Folder::new("more");
        let mut app = radial_app(&folder);
        click_at(&mut app, SPOT);
        let world = app.world_mut();
        let mut labels = world.query::<(Entity, &Label)>();
        let more = labels.iter(world).find(|it| it.1.0 == 2).unwrap().0;
        click(&mut app, more);
        assert!(is_open(&mut app));
        // The Escape key closes one after the other.
        press_on_map(&mut app, KeyCode::Escape);
        assert!(!is_open(&mut app) && selected(&app).is_some());
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(selected(&app), None);
    }

    #[test]
    fn a_mine_has_labels_too() {
        let folder = Folder::new("radial-mine");
        let mut app = building_app(&folder);
        let place = Vec2::new(30.0, 100.0);
        let mut game = app.world_mut().resource_mut::<Game>();
        let region = game.day().cities[0].region.unwrap();
        let build = |day: &mut Day| day.build(BuildingKind::IronMine, place, 3.0, region);
        let id = game.change(build).unwrap();
        app.update();
        // A click next to it is good enough.
        click_at(&mut app, place + Vec2::new(1.5, 0.0));
        assert_eq!(selected(&app), Some(Subject::Building(id)));
        let expected = [
            vec!["Iron mine"],
            vec!["Size", "Small"],
            vec!["More ..."],
            vec!["Aldoria"],
        ];
        assert_eq!(shown(&mut app), expected);

        let world = app.world_mut();
        let mut labels = world.query::<(Entity, &Label)>();
        let more = labels.iter(world).find(|it| it.1.0 == 2).unwrap().0;
        click(&mut app, more);
        assert!(is_open(&mut app));
        // The labels say what it is now.
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            day.choose_country(day.countries[0].id)?;
            day.upgrade(id)
        })
        .unwrap();
        app.update();
        assert_eq!(shown(&mut app)[1], ["Size", "Medium"]);

        // It is offline when the city isn't there anymore.
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            day.cities.clear();
            Ok(())
        })
        .unwrap();
        app.update();
        assert_eq!(shown(&mut app)[1], ["Offline"]);
    }

    #[test]
    fn labels_go_away_with_what_they_are_about() {
        let folder = Folder::new("gone");
        let mut app = radial_app(&folder);
        click_at(&mut app, SPOT);
        assert!(selected(&app).is_some());
        // The player introduces somebody else.
        app.world_mut().resource_mut::<Founding>().step = Some(founding::Step::Person);
        app.update();
        assert_eq!(selected(&app), None);
        app.world_mut().resource_mut::<Founding>().step = None;
        app.update();

        click_at(&mut app, SPOT);
        assert!(selected(&app).is_some());
        let take_away = |day: &mut Day| {
            day.people[0].place = None;
            Ok(())
        };
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(take_away).unwrap();
        app.update();
        assert_eq!(selected(&app), None);
    }

    #[test]
    fn names_know_where_the_labels_are() {
        let folder = Folder::new("taken");
        let mut app = radial_app(&folder);
        let taken = |app: &App| app.world().resource::<Taken>().0.clone();
        click_at(&mut app, SPOT);
        // Nothing lays them out here, so they stay hidden.
        assert_eq!(taken(&app), []);
        let world = app.world_mut();
        let mut labels = world.query_filtered::<&mut ComputedNode, With<Label>>();
        for mut node in labels.iter_mut(world) {
            node.size = Vec2::new(90.0, 28.0);
            node.inverse_scale_factor = 1.0;
        }
        app.update();
        assert_eq!(taken(&app).len(), 4);
        assert!(taken(&app).iter().all(|it| it.min.y >= header::HEIGHT));
        let world = app.world_mut();
        let mut labels = world.query_filtered::<&Visibility, With<Label>>();
        assert!(labels.iter(world).all(|it| *it == Visibility::Inherited));

        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(taken(&app), []);
    }

    #[test]
    fn names_behind_the_labels_are_hidden_where_the_ground_stays_sharp() {
        let mut app = App::new();
        app.init_resource::<Disc>().add_systems(Update, hide_names);
        let mut spawn = |x: f32| {
            let node = ComputedNode {
                size: Vec2::new(80.0, 24.0),
                inverse_scale_factor: 1.0,
                ..default()
            };
            let place = UiGlobalTransform::from_xy(x, 300.0);
            let anchor = app.world_mut().spawn(Visibility::Inherited).id();
            app.world_mut().spawn((Plate, node, place, ChildOf(anchor)));
            anchor
        };
        let [near, far] = [450.0, 600.0].map(&mut spawn);
        for is_clear in [false, true] {
            app.insert_resource(Disc {
                middle: Vec2::new(400.0, 300.0),
                radius: 90.0,
                is_clear,
            });
            app.update();
            let is_hidden = |anchor| {
                let visibility = app.world().get::<Visibility>(anchor).unwrap();
                *visibility == Visibility::Hidden
            };
            // The others are blurred.
            assert_eq!([near, far].map(is_hidden), [is_clear, false]);
        }
    }

    #[test]
    fn labels_are_next_to_each_other_and_in_the_window() {
        let free = Rect::new(8.0, 44.0, 1272.0, 676.0);
        let sizes = [220.0, 130.0, 70.0, 240.0].map(|width| Vec2::new(width, 28.0));
        let reaches = [Vec2::splat(3.0), Vec2::new(60.0, 30.0), Vec2::splat(900.0)];
        let middles = [[640.0, 360.0], [0.0, 36.0], [1279.0, 683.0]].map(Vec2::from);
        for (reach, middle) in reaches
            .iter()
            .flat_map(|it| middles.map(|middle| (*it, middle)))
        {
            let outline = Outline { middle, reach };
            let Fanned {
                middle: center,
                radius,
                places,
            } = arrange(outline, 1.0, &sizes, free);
            for place in &places {
                assert!((place.center().distance(center) - radius).abs() < 0.1);
            }
            let window = free.inflate(0.1);
            for (index, place) in places.iter().enumerate() {
                assert_eq!(window.union(*place), window, "{outline:?}");
                for other in &places[..index] {
                    assert!(place.intersect(*other).is_empty(), "{place:?} {other:?}");
                }
            }
            if middle != middles[0] {
                continue;
            }
            assert!(places[0].max.y < middle.y && places[2].min.y > middle.y);
            assert!(places[3].max.x < middle.x && places[1].min.x > middle.x);
            for place in places {
                let [start, end] = spoke(outline, place).unwrap();
                assert!(start.distance(end) > GAP - 0.1);
            }
        }
    }
}
