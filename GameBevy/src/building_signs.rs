//! The signs over buildings. All of them have a pin that says what kind of building that is
//! (`pins.rs`). Above that, there can be something else, as long as it isn't too far away: What is
//! offline has a spinning red triangle, and what is busy says what it is making and how long that
//! still takes. A fort says how many are inside, and also has a triangle while it can't be resupplied.
//! If nothing is left of its walls, it is breached until somebody repairs it.

use std::collections::{HashMap, HashSet};

use bevy::{ecs::system::SystemParam, prelude::*, text::LineBreak};
use world_view_bevy::{
    Step,
    camera::Viewpoint,
    map::WorldMap,
    markers::Markers,
    models::{Model, Shape},
    sight::{height_at, is_behind_land},
    widgets::{BRASS, INK, MUTED, PAPER, WARNING, WithTheMap, bold, text},
};

use crate::{
    alert::{self, Alert},
    battle::PutAway,
    buildings::{Structure, color_of},
    cards::column,
    day::{Building, BuildingKind, BuildingSize, Day},
    dialogs::grouped,
    game::Game,
    ids::BuildingId,
    people::PeopleSigns,
    pins::{self, Pin},
    progress,
    radial::Selected,
    signs::{self, Plate, Stem, free_bottom},
    subject::Subject,
    supply,
    towns::Names,
};

/// How large a map pixel is in the window at least while signs say something, in window pixels. The
/// names of people are gone from about there on too. After that, there are only the pins.
const FAR: f32 = 3.5;

/// How far above the ground a sign is until the model below it is there, in map pixels.
const TOP: f32 = 1.0;

/// How far above the model the tip of a pin is, in window pixels.
const ABOVE: f32 = 2.0;

pub struct BuildingSignsPlugin;

impl Plugin for BuildingSignsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Signs>()
            .add_observer(|_: On<PutAway>, mut signs: ResMut<Signs>| signs.0.clear())
            .add_systems(Startup, spawn_layer)
            .add_systems(
                Update,
                (
                    find_signs
                        .run_if(resource_exists_and_changed::<Game>)
                        .before(Step::Show),
                    show_signs
                        .run_if(resource_exists::<Viewpoint>)
                        .run_if(resource_exists::<WorldMap>)
                        .in_set(Names)
                        .in_set(Step::Show),
                ),
            );
    }
}

/// What there is over a building.
#[derive(Component, Clone, Debug, PartialEq)]
struct Sign {
    kind: BuildingKind,
    size: BuildingSize,
    /// The color of the country that it belongs to.
    color: Color,
    message: Option<Message>,
}

/// What a sign says.
#[derive(Clone, Debug, PartialEq)]
enum Message {
    /// Only the triangle.
    Alert,
    Garrison {
        /// How many people are in the fort.
        inside: String,
        /// Whether there is a triangle as well.
        is_alert: bool,
        is_breached: bool,
    },
    Busy {
        /// For example "Troops" and "3 days".
        what: &'static str,
        left: String,
        /// How much of it is done, from 0 to 1.
        share: f32,
    },
}

/// All of them that there are at the moment.
#[derive(Resource, Default)]
struct Signs(Vec<(BuildingId, Sign)>);

fn find_signs(game: Res<Game>, mut signs: ResMut<Signs>) {
    let day = game.day();
    let offline = supply::cut_off(day);
    let messages: Vec<_> = busy(day).chain(garrisons(day)).collect();
    let sign = |building: &Building| {
        let message = messages.iter().find(|it| it.0 == building.id);
        // What is worn out still ends what it is busy with.
        let alert = || offline.contains(&building.id).then_some(Message::Alert);
        let sign = Sign {
            kind: building.kind,
            size: building.size,
            color: color_of(day, building).0,
            message: message.map(|it| it.1.clone()).or_else(alert),
        };
        (building.id, sign)
    };
    signs.0 = day.buildings.iter().map(sign).collect();
}

/// The forts that somebody is in, or that can't be resupplied.
fn garrisons(day: &Day) -> impl Iterator<Item = (BuildingId, Message)> {
    let buildings = day.buildings.iter();
    let forts = buildings.filter(|it| it.kind == BuildingKind::Fort);
    forts.filter_map(|fort| {
        let is_breached = fort.wear().is_out();
        let is_alert = fort.shortage.is_some() || is_breached;
        let message = match day.count_garrison(fort.id) {
            0 if !is_breached => is_alert.then_some(Message::Alert)?,
            inside => Message::Garrison {
                inside: grouped(inside.into()),
                is_alert,
                is_breached,
            },
        };
        Some((fort.id, message))
    })
}

fn busy(day: &Day) -> impl Iterator<Item = (BuildingId, Message)> {
    day.buildings.iter().filter_map(|building| {
        let work = building.work?;
        let message = Message::Busy {
            what: day.product_of(building)?,
            left: work.time_left(day.date),
            share: work.share(day.date),
        };
        Some((building.id, message))
    })
}

/// What all of these signs are in, with the way that triangles are drawn.
#[derive(Component)]
struct Layer(Handle<Alert>);

/// The place of a sign in the window, with the building that it is for.
#[derive(Component)]
pub struct Anchor(pub BuildingId);

/// The part of a sign above the pin.
#[derive(Component)]
struct Above;

fn spawn_layer(alerts: Option<ResMut<Assets<Alert>>>, mut commands: Commands) {
    let layer = Layer(alert::material(alerts));
    let name = Name::new("Signs over buildings");
    // The names of cities are in front of them.
    commands.spawn((name, layer, WithTheMap, signs::layer(0)));
}

fn spawn_sign(
    layer: &mut ChildSpawnerCommands,
    id: BuildingId,
    sign: &Sign,
    pin: Handle<Pin>,
    alert: Handle<Alert>,
) {
    let stem = Node {
        flex_shrink: 0.0,
        width: px(1.5),
        ..default()
    };
    let color = BackgroundColor(BRASS.with_alpha(0.7));
    let anchor = (Anchor(id), sign.clone(), signs::anchor());
    layer.spawn(anchor).with_children(|anchor| {
        if let Some(message) = &sign.message {
            spawn_message(anchor, message, alert);
        }
        // It gets its size as soon as it is shown.
        let node = Node {
            flex_shrink: 0.0,
            ..default()
        };
        anchor.spawn((Plate, node, MaterialNode(pin), Pickable::IGNORE));
        anchor.spawn((Stem, stem, color, Pickable::IGNORE));
    });
}

fn spawn_message(anchor: &mut ChildSpawnerCommands, message: &Message, alert: Handle<Alert>) {
    // The icon has some space below the triangle.
    let space = match message {
        Message::Alert => alert::BELOW,
        Message::Garrison { .. } | Message::Busy { .. } => 0.0,
    };
    let node = Node {
        flex_shrink: 0.0,
        align_items: AlignItems::Center,
        margin: UiRect::bottom(px(signs::ABOVE - space)),
        ..column(signs::ABOVE - alert::BELOW)
    };
    let above = (Above, Plate, node, Pickable::IGNORE);
    anchor.spawn(above).with_children(|above| match message {
        Message::Alert => _ = above.spawn(alert::icon(alert)),
        Message::Garrison {
            inside,
            is_alert,
            is_breached,
        } => {
            if *is_alert {
                above.spawn(alert::icon(alert));
            }
            above.spawn(plate()).with_children(|plate| {
                if *is_breached {
                    plate.spawn((bold("Breached", 12.0, WARNING), Pickable::IGNORE));
                }
                if inside != "0" {
                    spawn_words(plate, ("Garrison", inside));
                }
            });
        }
        Message::Busy { what, left, share } => {
            above.spawn(plate()).with_children(|plate| {
                spawn_words(plate, (what, left));
                progress::spawn_bar(plate, *share, 3.0);
            });
        }
    });
}

/// The box that words are in.
fn plate() -> impl Bundle {
    let node = Node {
        flex_shrink: 0.0,
        flex_direction: FlexDirection::Column,
        row_gap: px(4),
        padding: UiRect::axes(px(9), px(5)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(8)),
        ..default()
    };
    (
        node,
        BackgroundColor(INK.with_alpha(0.9)),
        BorderColor::all(BRASS.with_alpha(0.45)),
        BoxShadow::new(Color::BLACK.with_alpha(0.35), px(0), px(2), px(0), px(7)),
        Pickable::IGNORE,
    )
}

/// What it is about, and next to that how much or how long.
fn spawn_words(plate: &mut ChildSpawnerCommands, (what, value): (&str, &str)) {
    let row = Node {
        column_gap: px(7),
        align_items: AlignItems::Center,
        ..default()
    };
    let line = TextLayout::linebreak(LineBreak::NoWrap);
    plate.spawn((row, Pickable::IGNORE)).with_children(|row| {
        row.spawn((text(what, 12.0, MUTED), line, Pickable::IGNORE));
        row.spawn((bold(value, 12.0, PAPER), line, Pickable::IGNORE));
    });
}

/// Everything that a sign consists of.
#[derive(SystemParam)]
struct Parts<'w, 's> {
    nodes: Query<'w, 's, &'static mut Node, Without<Stem>>,
    computed: Query<'w, 's, (&'static ComputedNode, Has<Above>), With<Plate>>,
    stems: Query<'w, 's, (&'static mut Node, &'static mut Visibility), With<Stem>>,
}

impl Parts<'_, '_> {
    /// Changes the size of the pin, and shows or hides what is above it. The result is how much
    /// space all of that takes, without the stem.
    fn arrange(&mut self, parts: &Children, pin: Vec2, is_close: bool) -> Vec2 {
        let mut size = pin;
        for part in parts {
            let Ok((computed, is_above)) = self.computed.get(*part) else {
                continue;
            };
            let Ok(mut node) = self.nodes.get_mut(*part) else {
                continue;
            };
            if !is_above {
                if (node.width, node.height) != (px(pin.x), px(pin.y)) {
                    (node.width, node.height) = (px(pin.x), px(pin.y));
                }
                continue;
            }
            let display = match is_close {
                true => Display::Flex,
                false => Display::None,
            };
            if node.display != display {
                node.display = display;
            }
            let above = computed.size() * computed.inverse_scale_factor();
            size = Vec2::new(size.x.max(above.x), size.y + above.y);
        }
        size
    }

    /// Lifts a sign up to this far above its place.
    fn lift(&mut self, parts: &Children, height: f32, below_tip: f32, is_lifted: bool) {
        for part in parts {
            let Ok((mut stem, mut visibility)) = self.stems.get_mut(*part) else {
                continue;
            };
            // It begins right at the tip.
            let (height, margin) = (px(height + below_tip), UiRect::top(px(-below_tip)));
            if (stem.height, stem.margin) != (height, margin) {
                (stem.height, stem.margin) = (height, margin);
            }
            // Right above the model, it is clear enough what it is for.
            visibility.set_if_neq(match is_lifted {
                true => Visibility::Inherited,
                false => Visibility::Hidden,
            });
        }
    }
}

/// Puts the signs over their buildings, and takes away those that aren't right anymore.
fn show_signs(
    signs: Res<Signs>,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    (selected, markers): (Res<Selected>, Res<Markers>),
    people: Res<PeopleSigns>,
    structures: Query<(&Structure, &Model, Option<&Shape>)>,
    layer: Single<(Entity, &Layer)>,
    mut anchors: Query<
        (
            Entity,
            &Anchor,
            &Sign,
            &Children,
            &mut UiTransform,
            &mut Visibility,
        ),
        Without<Stem>,
    >,
    mut parts: Parts,
    mut pins: Option<ResMut<Assets<Pin>>>,
    mut commands: Commands,
) {
    let wanted: HashMap<_, _> = signs.0.iter().map(|(id, sign)| (*id, sign)).collect();
    let models: HashMap<_, _> = structures
        .iter()
        .map(|(it, model, shape)| (it.0, (model, shape)))
        .collect();
    let mut there = HashSet::new();
    for (anchor, Anchor(id), sign, children, mut transform, mut visibility) in &mut anchors {
        if wanted.get(id) != Some(&sign) {
            commands.entity(anchor).despawn();
            continue;
        }
        there.insert(*id);
        // The labels around it say so too.
        let is_selected = selected.0 == Some(Subject::Building(*id));
        let model = models.get(id).filter(|_| !is_selected);
        let top = model.map(|(model, shape)| {
            let top = shape.map_or(TOP, |it| model.size * it.max.y);
            let height = height_at(&map, model.place) + top;
            model.place.extend(height).xzy()
        });
        let Some(top) = top.filter(|it| can_be_seen(&viewpoint, &map, *it)) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let place = viewpoint.cursor_at(top);
        let scale = match markers.are_shown {
            true => pins::scale_at(&viewpoint, sign.kind, top),
            false => 0.0,
        };
        let pin = pins::size_of(sign.size, scale);
        let is_close = viewpoint.scale_at(top) > FAR;
        if pin.y == 0.0 && !(is_close && sign.message.is_some()) {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        let size = parts.arrange(children, pin, is_close);
        let below_tip = pins::below_tip(pin.y);
        let lowest = place.y - ABOVE;
        let bottom = free_bottom(&people.0, place.x, lowest, size);
        parts.lift(children, place.y - bottom, below_tip, bottom < lowest);
        transform.set_if_neq(UiTransform::from_translation(Val2::px(place.x, place.y)));
        visibility.set_if_neq(Visibility::Inherited);
    }
    let (layer, Layer(alert)) = *layer;
    for (id, sign) in &signs.0 {
        if !there.contains(id) {
            let pin = Pin::new(sign.kind, sign.color);
            // In tests, nothing is drawn.
            let pin = pins.as_mut().map(|it| it.add(pin)).unwrap_or_default();
            let mut layer = commands.entity(layer);
            layer.with_children(|layer| spawn_sign(layer, *id, sign, pin, alert.clone()));
        }
    }
}

fn can_be_seen(viewpoint: &Viewpoint, map: &WorldMap, place: Vec3) -> bool {
    viewpoint.is_ahead(place) && !is_behind_land(map, viewpoint.eye(), place)
}

#[cfg(test)]
mod tests {
    use world_view_bevy::roads::RoadKind;

    use super::*;
    use crate::{
        buildings::tests::building_app,
        data_folder::tests::Folder,
        day::{Road, RoadEnd, tests::SPOT},
        dialogs::tests::words_in,
        founding::tests::day,
        units::Unit,
    };

    fn change(app: &mut App, change: &dyn Fn(&mut Day) -> Result<(), String>) {
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(change).unwrap();
        for _ in 0..3 {
            app.update();
        }
    }

    /// The buildings with something to say over them, and what that is.
    fn signs(app: &mut App) -> Vec<(BuildingId, Vec<String>)> {
        let world = app.world_mut();
        let mut anchors = world.query::<(Entity, &Anchor, &Sign)>();
        let signs = anchors.iter(world).filter(|it| it.2.message.is_some());
        let signs: Vec<_> = signs.map(|it| (it.1.0, it.0)).collect();
        let signs = signs.into_iter();
        signs.map(|(id, sign)| (id, words_in(app, sign))).collect()
    }

    #[test]
    fn every_building_has_a_pin() {
        let folder = Folder::new("pins");
        let mut app = building_app(&folder);
        change(&mut app, &|day| {
            let home = day.cities[0].region.unwrap();
            day.build(BuildingKind::Sawmill, Vec2::new(30.0, 100.0), 3.0, home)?;
            day.build(BuildingKind::Quarry, Vec2::new(75.0, 100.0), 3.0, home + 1)?;
            Ok(())
        });
        let pins = |app: &mut App| -> Vec<(BuildingKind, BuildingSize, Color)> {
            let world = app.world_mut();
            let mut signs = world.query::<&Sign>();
            let signs = signs.iter(world);
            signs.map(|it| (it.kind, it.size, it.color)).collect()
        };
        let owned = |app: &App, index: usize| Color::from(day(app).countries[index].color);
        let nobody = crate::buildings::color_in(day(&app), None).0;
        let small = BuildingSize::Small;
        let expected = [
            (BuildingKind::Sawmill, small, owned(&app, 0)),
            (BuildingKind::Quarry, small, nobody),
        ];
        assert_eq!(pins(&mut app), expected);
        // They have the size and the color that the building has now.
        change(&mut app, &|day| {
            day.claim_region(day.buildings[1].region)?;
            day.buildings.remove(0);
            day.upgrade(day.buildings[0].id)
        });
        let medium = BuildingSize::Medium;
        let expected = [(BuildingKind::Quarry, medium, owned(&app, 1))];
        assert_eq!(pins(&mut app), expected);

        // The pin and the stem below it are in the window, but not while the labels are there.
        let shown = |app: &mut App| {
            let world = app.world_mut();
            let mut anchors = world.query_filtered::<(&Visibility, &Children), With<Sign>>();
            let (visibility, parts) = anchors.single(world).unwrap();
            let nodes = parts.iter().map(|it| world.get::<Node>(it).unwrap());
            let heights: Vec<_> = nodes.map(|it| it.height).collect();
            (*visibility != Visibility::Hidden, heights)
        };
        let pin = pins::size_of(medium, 1.0).y;
        let stem = ABOVE + pins::below_tip(pin);
        // There is no way to a city, so there is a triangle above them.
        let (is_shown, heights) = shown(&mut app);
        assert!(is_shown);
        assert_eq!(heights[1..], [px(pin), px(stem)]);
        // They are hidden together with the markers of the deposits.
        app.world_mut().resource_mut::<Markers>().are_shown = false;
        app.update();
        assert!(!shown(&mut app).0);
        app.world_mut().resource_mut::<Markers>().are_shown = true;
        let id = day(&app).buildings[0].id;
        app.world_mut().resource_mut::<Selected>().0 = Some(Subject::Building(id));
        app.update();
        assert!(!shown(&mut app).0);
    }

    #[test]
    fn signs_say_what_is_offline() {
        let folder = Folder::new("offline");
        let mut app = building_app(&folder);
        let home = day(&app).cities[0].region.unwrap();
        let there = home + 1;
        let build = |day: &mut Day, region: u16, beyond: u16| {
            let ends = [RoadEnd::Middle, RoadEnd::Border(beyond)];
            day.build_road(Road::new(RoadKind::Path, region, ends), None)
        };
        let mut signs_after = |wanted: &dyn Fn(&mut Day) -> Result<(), String>| -> Vec<u16> {
            change(&mut app, wanted);
            let signs = signs(&mut app).into_iter();
            let day = day(&app);
            let regions = signs.filter_map(|it| day.building(it.0));
            regions.map(|it| it.region).collect()
        };
        let signs = signs_after(&|day| {
            // The player leads another country.
            day.choose_country(day.countries[0].id)?;
            day.build(BuildingKind::Sawmill, Vec2::new(30.0, 100.0), 3.0, home)?;
            day.build(BuildingKind::Quarry, Vec2::new(75.0, 100.0), 3.0, there)?;
            Ok(())
        });
        assert_eq!(signs, [there]);
        let signs = signs_after(&|day| {
            day.claim_region(there)?;
            build(day, home, there)?;
            build(day, there, home)?;
            // This one doesn't need any of that.
            day.build(BuildingKind::Barracks, Vec2::new(75.0, 40.0), 3.0, there)?;
            Ok(())
        });
        assert!(signs.is_empty());
        let signs = signs_after(&|day| day.block_road(day.roads[0], Some(SPOT)));
        assert_eq!(signs, [there]);
        let signs = signs_after(&|day| {
            let mut buildings = day.buildings.iter();
            let quarry = buildings.find(|it| it.kind == BuildingKind::Quarry);
            day.destroy_building(quarry.unwrap().id)
        });
        assert!(signs.is_empty());
    }

    #[test]
    fn signs_say_how_long_something_takes() {
        let folder = Folder::new("busy-signs");
        let mut app = building_app(&folder);
        change(&mut app, &|day| {
            day.choose_country(day.countries[0].id)?;
            day.cities[0].population = 10_000;
            let region = day.cities[0].region;
            let place = Vec2::new(30.0, 100.0);
            let barracks = day.build(BuildingKind::Barracks, place, 3.0, region.unwrap())?;
            let militia = day.raise_militia(day.cities[0].id, 150, SPOT)?;
            day.train(militia, barracks, None, region, SPOT)
        });
        let id = day(&app).buildings[0].id;
        let words = |left: &str| vec![(id, vec!["Troops".to_owned(), left.into()])];
        assert_eq!(signs(&mut app), words("2 days"));
        let next = |app: &mut App| {
            app.world_mut().resource_mut::<Game>().end_day().unwrap();
            for _ in 0..3 {
                app.update();
            }
        };
        next(&mut app);
        assert_eq!(signs(&mut app), words("1 day"));
        // It is still going to be done, even if the building is worn out by then.
        change(&mut app, &|day| {
            day.buildings[0].worn = 200;
            Ok(())
        });
        assert_eq!(signs(&mut app), words("1 day"));
        next(&mut app);
        assert_eq!(signs(&mut app), [(id, vec![])]);
        change(&mut app, &Day::repair_everything);
        assert!(signs(&mut app).is_empty());
    }

    #[test]
    fn forts_say_how_many_are_inside() {
        let folder = Folder::new("fort-signs");
        let mut app = building_app(&folder);
        change(&mut app, &|day| {
            day.choose_country(day.countries[0].id)?;
            day.cities[0].population = 10_000;
            let region = day.cities[0].region.unwrap();
            day.build(BuildingKind::Fort, Vec2::new(30.0, 100.0), 3.0, region)?;
            day.raise_militia(day.cities[0].id, 1_000, SPOT).map(|_| ())
        });
        let id = day(&app).buildings[0].id;
        let alerts = |app: &mut App| {
            let world = app.world_mut();
            let mut icons = world.query::<&MaterialNode<Alert>>();
            icons.iter(world).count()
        };
        // An empty one is just there, like other buildings.
        assert!(signs(&mut app).is_empty());
        let before = alerts(&mut app);
        change(&mut app, &|day| day.set_fort_cut_off(id, true));
        assert_eq!(signs(&mut app), [(id, vec![])]);
        assert_eq!(alerts(&mut app), before + 1);
        let militia = Unit::Troop(day(&app).troops[0].id);
        change(&mut app, &|day| {
            day.enter_fort(militia, id, day.cities[0].region)
        });
        let words = vec![(id, vec!["Garrison".to_owned(), "1,000".into()])];
        assert_eq!(signs(&mut app), words);
        change(&mut app, &|day| day.set_fort_cut_off(id, false));
        assert_eq!(signs(&mut app), words);
        assert!(alerts(&mut app) <= before);
        // Everybody can see when there is nothing left of its walls.
        change(&mut app, &|day| {
            day.buildings[0].worn = 10_000;
            Ok(())
        });
        let words = ["Breached", "Garrison", "1,000"].map(str::to_owned);
        assert_eq!(signs(&mut app), [(id, words.to_vec())]);
    }
}
