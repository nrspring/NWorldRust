//! The units of the saved game on the map: individuals, troops, armies and ships. Their names are
//! over them, as far as `crowds.rs` has something to say about them from where the player looks.
//! When the cursor is on one of the figures, it says who that is and what they are. On a name that
//! several of them share, it lists them. `formations.rs` has the other figures of an army.

use std::collections::{HashMap, HashSet};

use bevy::{ecs::system::SystemParam, prelude::*, text::LineBreak};
use world_view_bevy::widgets::WithTheMap;
use world_view_bevy::{
    Step,
    camera::Viewpoint,
    controls::{LeftButton, Pointer},
    figures::{Figure, Pose, figure_at},
    map::WorldMap,
    model_files::ModelFiles,
    models::{MakesRoom, Model, Shape, TeamColor},
    sight::is_behind_land,
    widgets::{BRASS, INK, MUTED, PAPER, WARNING, bold, text},
};

use crate::{
    aim::Aiming,
    alert::{self, Alert},
    battle::PutAway,
    buildings,
    colors::CountryColor,
    crowds::{self, Candidate, Crowd, Crowds, Range},
    day::Day,
    flag::{Cloth, small_flag},
    formations::{Companion, FormationsPlugin},
    game::Game,
    ids::CountryId,
    radial::{Selected, Taken},
    signs::{self, CutOffIcon, Plate, STEM, Stem, Words, free_bottom, show_cut_off},
    subject::Subject,
    troops,
    units::{Info, Look, Unit},
    walks::Walk,
};

/// How far the box with somebody's name is from their head, and from the edges of the window at
/// least, in window pixels.
const ABOVE: f32 = 8.0;
const EDGE: f32 = 6.0;

pub struct PeoplePlugin;

/// When the names over people are put where they belong.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Signs;

/// When everybody's figure gets to where the saved game says. Whoever sends somebody off does that
/// before.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ShowPeople;

impl Plugin for PeoplePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PeopleSigns>()
            .init_resource::<Pointed>()
            .init_resource::<Crowds>()
            .add_plugins(FormationsPlugin)
            .add_observer(put_away)
            .add_systems(Startup, (spawn_label, spawn_layer))
            .add_systems(Startup, bring_models.run_if(resource_exists::<ModelFiles>))
            .add_systems(
                Update,
                (
                    show_people
                        .in_set(ShowPeople)
                        .run_if(resource_exists_and_changed::<Game>)
                        // Whoever was placed just now has a figure already.
                        .after(Aiming::Show)
                        .before(Step::Draw),
                    (show_label, show_label_cut_off, show_signs.in_set(Signs))
                        .chain()
                        .run_if(resource_exists::<Game>)
                        .run_if(resource_exists::<Viewpoint>)
                        .in_set(Step::Show),
                )
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

/// Marks the figure of a unit that is in the saved game. For an army, it is the one of its largest
/// unit.
#[derive(Component)]
#[require(MakesRoom)]
pub struct Somebody(pub Unit);

/// All figures of the units on the map.
#[derive(SystemParam)]
pub struct Figures<'w, 's> {
    first: Query<'w, 's, (&'static Somebody, &'static Model, &'static Shape)>,
    companions: Query<'w, 's, (&'static Companion, &'static Model, &'static Shape)>,
}

impl Figures<'_, '_> {
    /// The one that a unit always has.
    pub fn first_of(&self, unit: Unit) -> Option<(&Model, &Shape)> {
        let (_, model, shape) = self.first.iter().find(|it| it.0.0 == unit)?;
        Some((model, shape))
    }

    /// The others that an army has too, as long as they are there.
    fn companions(&self) -> impl Iterator<Item = (Unit, &Model, &Shape)> {
        let shown = self.companions.iter().filter(|it| it.0.has_room);
        shown.map(|(who, model, shape)| (Unit::Army(who.army), model, shape))
    }

    /// Whose figure is under the cursor, with how that stands there.
    pub fn at(&self, cursor: Vec2, viewpoint: &Viewpoint, map: &WorldMap) -> Option<(Unit, Pose)> {
        let first = self
            .first
            .iter()
            .map(|(who, model, shape)| (who.0, model, shape));
        figure_at(first.chain(self.companions()), cursor, viewpoint, map)
    }
}

/// The figure of a unit, in the color of its country.
pub fn figure_of(look: Look, place: Vec2, color: CountryColor) -> impl Bundle {
    let model = Model {
        name: look.model.into(),
        place,
        heading: look.heading,
        size: look.size,
        lift: 0.0,
    };
    (Figure, model, TeamColor(color.into()))
}

/// The color of a unit's country.
pub fn color_of(day: &Day, unit: &Info) -> CountryColor {
    let country = day.country_by(unit.country);
    country.map_or(CountryColor::numbered(9), |it| it.color)
}

fn bring_models(mut files: ResMut<ModelFiles>) {
    for (name, content) in troops::MODELS.into_iter().chain(buildings::MODELS) {
        files.bring(name, content);
    }
}

fn show_people(
    game: Res<Game>,
    mut figures: Query<(Entity, &Somebody, &mut Model, &TeamColor, Option<&Walk>)>,
    mut commands: Commands,
) {
    let day = game.day();
    let mut there = Vec::new();
    for (figure, Somebody(id), mut model, color, walk) in &mut figures {
        let unit = day.unit(*id);
        let place = unit.as_ref().and_then(|it| it.place);
        // A figure keeps the model and the color that it begins with, so there has to be another
        // one when a troop becomes something else, or gets another country.
        let is_same = unit
            .is_some_and(|it| model.name == it.look.model && color.0 == color_of(day, &it).into());
        let Some(place) = place.filter(|_| is_same) else {
            commands.entity(figure).despawn();
            continue;
        };
        there.push(*id);
        // Those who are on their way there get there by themselves.
        if walk.is_some_and(|it| it.goal() == Some(place)) {
            continue;
        }
        if walk.is_some() {
            commands.entity(figure).remove::<Walk>();
        }
        if model.place != place {
            (model.place, model.lift) = (place, 0.0);
        }
    }
    for unit in day.units().filter(|it| !there.contains(&it.unit)) {
        if let Some(place) = unit.place {
            let figure = figure_of(unit.look, place, color_of(day, &unit));
            commands.spawn((Somebody(unit.unit), figure));
        }
    }
}

/// Where the names over units are in the window, and the labels around whatever is selected.
#[derive(Resource, Default)]
pub struct PeopleSigns(pub Vec<Rect>);

/// Who the box that says what somebody is, is about at the moment.
#[derive(Resource, Default)]
struct Pointed(Option<Unit>);

/// What all names of units are in, with the way that triangles are drawn. They are in front of the
/// names of cities.
#[derive(Component)]
struct Layer(Handle<Alert>);

/// The place of a name in the window, with whose it is.
#[derive(Component)]
pub struct Anchor(pub Unit);

/// The place in the window over somebody's head. What it says about them is centered above it.
#[derive(Component)]
struct Label;

/// The box that has that in it.
#[derive(Component)]
struct LabelPlate;

#[derive(Component)]
struct LabelName;

#[derive(Component)]
struct LabelFlag;

#[derive(Component)]
struct LabelTitle;

/// Says that they can't be resupplied. Otherwise, it isn't there.
#[derive(Component)]
struct LabelCutOff;

fn spawn_label(mut commands: Commands) {
    let anchor = Node {
        position_type: PositionType::Absolute,
        width: px(0),
        height: px(0),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::End,
        ..default()
    };
    let plate = Node {
        flex_shrink: 0.0,
        flex_direction: FlexDirection::Column,
        row_gap: px(2),
        padding: UiRect::axes(px(12), px(7)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(9)),
        ..default()
    };
    let row = Node {
        align_items: AlignItems::Center,
        column_gap: px(7),
        ..default()
    };
    let line = TextLayout::linebreak(LineBreak::NoWrap);
    commands
        .spawn((
            Name::new("Who somebody is"),
            Label,
            anchor,
            UiTransform::default(),
            Visibility::Hidden,
            GlobalZIndex(-1),
            ZIndex(3),
            Pickable::IGNORE,
        ))
        .with_children(|anchor| {
            anchor
                .spawn((
                    LabelPlate,
                    plate,
                    // The name of a city can be right behind it.
                    BackgroundColor(INK.with_alpha(1.0)),
                    BorderColor::all(BRASS.with_alpha(0.45)),
                    BoxShadow::new(Color::BLACK.with_alpha(0.35), px(0), px(2), px(0), px(7)),
                    Pickable::IGNORE,
                ))
                .with_children(|plate| {
                    plate.spawn((LabelName, bold("", 14.0, PAPER), line, Pickable::IGNORE));
                    plate.spawn((row, Pickable::IGNORE)).with_children(|row| {
                        let flag = small_flag(CountryColor::numbered(0), 10.0);
                        row.spawn((LabelFlag, flag, Pickable::IGNORE));
                        row.spawn((LabelTitle, text("", 12.0, MUTED), line, Pickable::IGNORE));
                    });
                    let words = bold("Can't be resupplied", 12.0, WARNING);
                    plate.spawn((LabelCutOff, words, line, Pickable::IGNORE));
                });
        });
}

fn show_label(
    game: Res<Game>,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    pointer: Pointer,
    left_button: Res<LeftButton>,
    figures: Figures,
    label: Single<(&mut UiTransform, &mut Visibility), With<Label>>,
    plate: Single<&ComputedNode, With<LabelPlate>>,
    selected: Res<Selected>,
    mut pointed: ResMut<Pointed>,
    mut name: Single<&mut Text, With<LabelName>>,
    mut title: Single<&mut Text, (With<LabelTitle>, Without<LabelName>)>,
    mut flag: Single<&mut Cloth, With<LabelFlag>>,
    (crowds, anchors, plates): (
        Res<Crowds>,
        Query<&Anchor>,
        Query<
            (
                &ComputedNode,
                &UiGlobalTransform,
                &InheritedVisibility,
                &ChildOf,
            ),
            With<Plate>,
        >,
    ),
) {
    let (mut transform, mut visibility) = label.into_inner();
    // Whoever drags somebody there wants to know something else.
    let is_free = pointer.is_on_map() && !left_button.is_dragging;
    let cursor = pointer.position().filter(|_| is_free);
    let found = cursor.and_then(|cursor| {
        let (id, pose) = figures.at(cursor, &viewpoint, &map)?;
        // Those with labels around them don't need it.
        let is_selected = selected.0 == Some(Subject::Unit(id));
        let unit = game.day().unit(id).filter(|_| !is_selected)?;
        Some((unit, pose))
    });
    // A name that several share says who they are.
    let crowd = cursor.and_then(|cursor| {
        plates
            .iter()
            .find_map(|(node, transform, is_shown, parent)| {
                let scale = node.inverse_scale_factor();
                if !is_shown.get() || !node.contains_point(*transform, cursor / scale) {
                    return None;
                }
                let Anchor(leader) = anchors.get(parent.parent()).ok()?;
                let top = transform.translation.y - node.size().y / 2.0;
                Some((crowds.led_by(*leader)?, top * scale))
            })
    });
    let id = found.as_ref().map(|it| it.0.unit);
    let id = id.filter(|_| crowd.is_none());
    if pointed.0 != id {
        pointed.0 = id;
    }
    let day = game.day();
    let (country, head) = if let Some((crowd, top)) = crowd {
        let leader = crowd.units.first().and_then(|it| day.unit(*it));
        let country = leader.and_then(|it| day.country_by(it.country));
        name.set_if_neq(Text(crowds::words(day, crowd)));
        title.set_if_neq(Text(crowds::list(day, crowd)));
        let x = cursor.map_or(0.0, |it| it.x);
        (country, Vec2::new(x, top))
    } else if let Some((unit, pose)) = found {
        let country = day.country_by(unit.country);
        name.set_if_neq(Text(unit.name.into()));
        title.set_if_neq(Text(match country {
            Some(country) => format!("{}  \u{b7}  {}", unit.what, country.name),
            None => unit.what,
        }));
        (country, viewpoint.cursor_at(pose.head))
    } else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    if let Some(country) = country {
        flag.set_if_neq(Cloth(country.color));
    }

    let half = plate.size().x * plate.inverse_scale_factor() / 2.0;
    let farthest = pointer.window_size().x - EDGE - half;
    let x = head.x.min(farthest).max(EDGE + half);
    transform.set_if_neq(UiTransform::from_translation(Val2::px(x, head.y - ABOVE)));
    visibility.set_if_neq(Visibility::Inherited);
}

fn show_label_cut_off(
    game: Res<Game>,
    pointed: Res<Pointed>,
    mut label: Single<&mut Node, With<LabelCutOff>>,
) {
    let unit = pointed.0.and_then(|it| game.day().unit(it));
    show_cut_off(&mut label, unit.is_some_and(|it| it.is_cut_off));
}

fn spawn_layer(alerts: Option<ResMut<Assets<Alert>>>, mut commands: Commands) {
    let layer = (Layer(alert::material(alerts)), signs::layer(2));
    commands.spawn((Name::new("Names of units"), WithTheMap, layer));
}

/// Takes all names away, and the box that says who somebody is.
fn put_away(
    _: On<PutAway>,
    anchors: Query<Entity, With<Anchor>>,
    mut label: Single<&mut Visibility, With<Label>>,
    mut pointed: ResMut<Pointed>,
    mut taken: ResMut<PeopleSigns>,
    mut crowds: ResMut<Crowds>,
    mut commands: Commands,
) {
    crowds.0.clear();
    for anchor in &anchors {
        commands.entity(anchor).despawn();
    }
    label.set_if_neq(Visibility::Hidden);
    pointed.0 = None;
    taken.0.clear();
}

/// What the names over units are made of. Finding that out takes a while when there are a lot of
/// them, so it only happens again when something is different.
#[derive(Default)]
struct Known {
    /// The country of every unit.
    countries: HashMap<Unit, CountryId>,
    /// The crowds that there were in the last frame, by the unit that leads each of them.
    crowds: HashMap<Unit, Crowd>,
}

/// Puts everybody's name over their head, those of the ones behind above those in front, so that
/// all can be read.
fn show_signs(
    game: Res<Game>,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    pointed: Res<Pointed>,
    (selected, labels): (Res<Selected>, Res<Taken>),
    figures: Figures,
    layer: Single<(Entity, &Layer)>,
    mut anchors: Query<(
        Entity,
        Ref<Anchor>,
        &Children,
        &mut UiTransform,
        &mut Visibility,
    )>,
    children: Query<&Children>,
    plates: Query<&ComputedNode, With<Plate>>,
    mut stems: Query<&mut Node, With<Stem>>,
    mut icons: Query<&mut Node, (With<CutOffIcon>, Without<Stem>)>,
    mut words: Query<&mut Text, With<Words>>,
    mut cloths: Query<&mut Cloth>,
    (mut taken, mut crowds, mut known): (ResMut<PeopleSigns>, ResMut<Crowds>, Local<Known>),
    mut commands: Commands,
) {
    let day = game.day();
    if game.is_changed() {
        known.countries = day.units().map(|it| (it.unit, it.country)).collect();
    }
    let eye = viewpoint.eye();
    let place = |(who, model, shape): (Unit, &Model, &Shape)| {
        let pose = Pose::new(model, shape, &viewpoint, &map);
        // Where the figure is too small to be made out, only some have a name.
        let range = match viewpoint.is_ahead(pose.feet) {
            true => Range::of(pose.is_far, viewpoint.scale_at(pose.feet)),
            false => Range::Far,
        };
        let is_seen = range.shows(who)
            && viewpoint.is_ahead(pose.feet)
            && !is_behind_land(&map, eye, pose.head);
        let ends = [pose.feet, pose.head].map(|it| viewpoint.cursor_at(it));
        let breadth = pose.breadth * viewpoint.scale_at(pose.feet);
        is_seen.then_some((who, ends, breadth, range))
    };
    // Everybody who can be seen and can have a name, the nearest first.
    let first = figures.first.iter();
    let first = first.map(|(who, model, shape)| (who.0, model, shape));
    let mut seen: Vec<(Unit, [Vec2; 2], f32, Range)> = first.filter_map(place).collect();
    seen.sort_by(|(_, [a, _], ..), (_, [b, _], ..)| b.y.total_cmp(&a.y));
    // No name is in front of anybody.
    let others = figures.companions().filter_map(place);
    let figures_covered = seen.iter().copied().chain(others);
    let figures_covered = figures_covered.map(|(_, [feet, head], breadth, _)| {
        let half = 0.7 * breadth;
        Rect::new(head.x - half, head.y, head.x + half, feet.y)
    });
    let mut covered: Vec<Rect> = figures_covered.collect();
    let figures_covered = covered.len();
    covered.extend(&labels.0);
    // The one that is selected has its name in the labels around it.
    let candidates = seen.iter().filter_map(|&(unit, [_, head], _, range)| {
        let country = *known.countries.get(&unit)?;
        let is_selected = selected.0 == Some(Subject::Unit(unit));
        (!is_selected).then_some(Candidate {
            unit,
            country,
            head,
            range,
        })
    });
    let all: Vec<Crowd> = crowds::gather(candidates.collect());
    let shared = all.iter().filter(|it| it.units.len() > 1).cloned();
    crowds.set_if_neq(Crowds(shared.collect()));
    let all = all
        .into_iter()
        .filter_map(|it| Some((*it.units.first()?, it)));
    let all: HashMap<Unit, Crowd> = all.collect();
    let on_map: HashSet<Unit> = figures.first.iter().map(|it| it.0.0).collect();
    let mut names = HashMap::new();

    for (anchor, who, parts, _, mut visibility) in &mut anchors {
        let id = who.0;
        if !known.countries.contains_key(&id) || !on_map.contains(&id) {
            commands.entity(anchor).despawn();
            continue;
        }
        let crowd = all.get(&id);
        // Those without a crowd of their own are in another one, or have no name from there.
        if crowd.is_none() {
            visibility.set_if_neq(Visibility::Hidden);
        }
        let plate = parts.iter().find_map(|it| plates.get(it).ok());
        let size = plate.map(|it| it.size() * it.inverse_scale_factor());
        names.insert(id, (anchor, size));
        let is_same = crowd == known.crowds.get(&id);
        if is_same && !who.is_added() && !game.is_changed() {
            continue;
        }
        let Some(unit) = day.unit(id) else {
            continue;
        };
        let color = color_of(day, &unit);
        // Without a name of their own at the moment, it is kept as it would be.
        let says = match crowd {
            Some(crowd) => crowds::words(day, crowd),
            None => unit.sign().into_owned(),
        };
        let is_cut_off = crowd.map_or(unit.is_cut_off, |crowd| {
            let mut units = crowd.units.iter().filter_map(|it| day.unit(*it));
            units.any(|it| it.is_cut_off)
        });
        for part in children.iter_descendants(anchor) {
            if let Ok(mut words) = words.get_mut(part)
                && words.0 != says
            {
                words.0.clone_from(&says);
            }
            if let Ok(mut cloth) = cloths.get_mut(part) {
                cloth.set_if_neq(Cloth(color));
            }
            if let Ok(mut icon) = icons.get_mut(part) {
                show_cut_off(&mut icon, is_cut_off);
            }
        }
    }

    for (id, [_, head], ..) in &seen {
        if !all.contains_key(id) && selected.0 != Some(Subject::Unit(*id)) {
            continue;
        }
        let Some((anchor, Some(size))) = names.get(id) else {
            continue;
        };
        let Ok((_, _, parts, mut transform, mut visibility)) = anchors.get_mut(*anchor) else {
            continue;
        };
        // The labels around them have their name too.
        if selected.0 == Some(Subject::Unit(*id)) {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        let bottom = free_bottom(&covered, head.x, head.y - STEM, *size);
        let corner = Vec2::new(head.x - size.x / 2.0, bottom - size.y);
        covered.push(Rect {
            min: corner,
            max: corner + *size,
        });
        for part in parts {
            if let Ok(mut stem) = stems.get_mut(*part)
                && stem.height != px(head.y - bottom)
            {
                stem.height = px(head.y - bottom);
            }
        }
        transform.set_if_neq(UiTransform::from_translation(Val2::px(head.x, head.y)));
        // The box that says more about them has their name in it.
        visibility.set_if_neq(match pointed.0 == Some(*id) {
            true => Visibility::Hidden,
            false => Visibility::Inherited,
        });
    }
    covered.drain(..figures_covered);
    if taken.0 != covered {
        taken.0 = covered;
    }

    let (layer, Layer(alert)) = *layer;
    for (who, ..) in &figures.first {
        if names.contains_key(&who.0) {
            continue;
        }
        let Some(unit) = day.unit(who.0) else {
            continue;
        };
        let color = color_of(day, &unit);
        commands.entity(layer).with_children(|layer| {
            let anchor = Anchor(unit.unit);
            signs::spawn_sign(
                layer,
                anchor,
                &unit.sign(),
                color,
                unit.is_cut_off,
                alert.clone(),
            );
        });
    }
    known.crowds = all;
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{
        data_folder::tests::Folder,
        day::{Day, tests::SPOT},
        founding::tests::{app, move_to},
        game::tests::founded_game,
    };

    /// Gives all figures the shape that they have in the file, which nothing loads in tests.
    pub fn load_figures(app: &mut App) {
        let corners = [Vec3::new(-0.2, 0.0, -0.2), Vec3::new(0.2, 0.8, 0.2)];
        let shape = Shape::around(&corners).unwrap();
        let world = app.world_mut();
        let mut figures = world.query_filtered::<Entity, With<Somebody>>();
        let figures: Vec<_> = figures.iter(world).collect();
        for figure in figures {
            world.entity_mut(figure).insert(shape);
        }
    }

    #[test]
    fn people_are_where_the_saved_game_says() {
        let folder = Folder::new("people");
        let mut game = founded_game(&folder);
        // This one isn't on the map.
        let add = |day: &mut Day| day.add_person("Tom Hale", "General", "Army");
        game.change(add).unwrap();
        let mut app = app(&folder);
        let places = |app: &mut App| {
            let world = app.world_mut();
            let mut figures = world.query::<(&Somebody, &Model, &TeamColor)>();
            let blue = CountryColor::numbered(5).into();
            assert!(figures.iter(world).all(|it| it.2.0 == blue));
            let places = figures.iter(world).map(|it| it.1.place);
            places.collect::<Vec<_>>()
        };
        assert_eq!(places(&mut app), [SPOT]);

        let move_leader = |app: &mut App, place: Option<Vec2>| {
            let mut game = app.world_mut().resource_mut::<Game>();
            game.change(|day| {
                day.people[0].place = place.map(Into::into);
                Ok(())
            })
            .unwrap();
            app.update();
        };
        move_leader(&mut app, Some(Vec2::new(30.0, 40.0)));
        assert_eq!(places(&mut app), [Vec2::new(30.0, 40.0)]);
        move_leader(&mut app, None);
        assert_eq!(places(&mut app), []);
    }

    #[test]
    fn says_who_is_under_the_cursor() {
        let folder = Folder::new("who");
        drop(founded_game(&folder));
        let mut app = app(&folder);
        load_figures(&mut app);
        let shown = |app: &mut App, place: Vec2| {
            move_to(app, place);
            let world = app.world_mut();
            let mut label = world.query_filtered::<&Visibility, With<Label>>();
            let is_shown = *label.single(world).unwrap() != Visibility::Hidden;
            type Words = Or<(With<LabelName>, With<LabelTitle>)>;
            let mut words = world.query_filtered::<&Text, Words>();
            let mut words: Vec<_> = words.iter(world).map(|it| it.0.clone()).collect();
            words.sort();
            is_shown.then_some(words)
        };
        assert_eq!(shown(&mut app, Vec2::new(80.0, 20.0)), None);
        let words = shown(&mut app, SPOT).unwrap();
        assert_eq!(words, ["Mara Voss", "Queen  \u{b7}  Aldoria"]);
        // The box takes the place of the sign.
        let sign = |app: &mut App| {
            let world = app.world_mut();
            let mut signs = world.query::<(&Anchor, &Visibility)>();
            *signs.single(world).unwrap().1
        };
        assert_eq!(sign(&mut app), Visibility::Hidden);
        assert_eq!(shown(&mut app, Vec2::new(80.0, 20.0)), None);
    }
}
