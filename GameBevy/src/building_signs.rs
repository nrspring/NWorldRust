//! The signs over buildings that there is something to say about, as long as they aren't too far
//! away. What is offline has a spinning red triangle over it, and what is busy says what it is
//! making and how long that still takes. A fort says how many are inside, and also has a triangle
//! while it is under siege.

use bevy::{prelude::*, text::LineBreak};
use world_view_bevy::{
    Step,
    camera::Viewpoint,
    map::WorldMap,
    models::{Model, Shape},
    sight::{height_at, is_behind_land},
    widgets::{BRASS, INK, MUTED, PAPER, WithTheMap, bold, text},
};

use crate::{
    alert::{self, Alert},
    buildings::Structure,
    cards::column,
    day::{BuildingKind, Day},
    dialogs::grouped,
    game::Game,
    ids::BuildingId,
    people::PeopleSigns,
    progress,
    radial::Selected,
    signs::{self, Plate, Stem, free_bottom},
    subject::Subject,
    supply,
    towns::Names,
};

/// How large a map pixel is in the window at least while there are signs, in window pixels. The
/// names of people are gone from about there on too.
const FAR: f32 = 3.5;

/// How far above the ground a sign is until the model below it is there, in map pixels.
const TOP: f32 = 1.0;

/// How far above the model a sign is, in window pixels.
const ABOVE: f32 = 7.0;

pub struct BuildingSignsPlugin;

impl Plugin for BuildingSignsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Signs>()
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

/// What a sign says.
#[derive(Component, Clone, Debug, PartialEq)]
enum Message {
    /// Only the triangle.
    Alert,
    Garrison {
        /// How many people are in the fort.
        inside: String,
        /// Whether there is a triangle as well.
        is_alert: bool,
    },
    Busy {
        /// For example "Light troops" and "3 days".
        what: &'static str,
        left: String,
        /// How much of it is done, from 0 to 1.
        share: f32,
    },
}

/// All of them that there are at the moment.
#[derive(Resource, Default)]
struct Signs(Vec<(BuildingId, Message)>);

fn find_signs(game: Res<Game>, mut signs: ResMut<Signs>) {
    let day = game.day();
    let offline = supply::cut_off(day);
    signs.0 = busy(day).chain(garrisons(day)).collect();
    // What is worn out still ends what it is busy with.
    let offline = offline.into_iter();
    let offline: Vec<_> = offline
        .filter(|id| signs.0.iter().all(|it| it.0 != *id))
        .map(|it| (it, Message::Alert))
        .collect();
    signs.0.extend(offline);
}

/// The forts that somebody is in, or that are under siege.
fn garrisons(day: &Day) -> impl Iterator<Item = (BuildingId, Message)> {
    let buildings = day.buildings.iter();
    let forts = buildings.filter(|it| it.kind == BuildingKind::Fort);
    forts.filter_map(|fort| {
        let is_alert = fort.siege.is_some() || fort.wear().is_out();
        let message = match day.count_garrison(fort.id) {
            0 => is_alert.then_some(Message::Alert)?,
            inside => Message::Garrison {
                inside: grouped(inside.into()),
                is_alert,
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

fn spawn_layer(alerts: Option<ResMut<Assets<Alert>>>, mut commands: Commands) {
    let layer = Layer(alert::material(alerts));
    let name = Name::new("Signs over buildings");
    commands.spawn((name, layer, WithTheMap, signs::layer(1)));
}

fn spawn_sign(
    layer: &mut ChildSpawnerCommands,
    id: BuildingId,
    message: &Message,
    alert: Handle<Alert>,
) {
    // The icon has some space below the triangle.
    let (color, space) = match message {
        Message::Alert => (alert::RED, alert::BELOW),
        Message::Garrison { .. } | Message::Busy { .. } => (BRASS, 0.0),
    };
    let stem = Node {
        flex_shrink: 0.0,
        width: px(1.5),
        margin: UiRect::top(px(-space)),
        ..default()
    };
    let color = BackgroundColor(color.with_alpha(0.7));
    let anchor = (Anchor(id), message.clone(), signs::anchor());
    layer.spawn(anchor).with_children(|anchor| {
        match message {
            Message::Alert => _ = anchor.spawn((Plate, alert::icon(alert))),
            Message::Garrison { inside, is_alert } => {
                let whole = Node {
                    flex_shrink: 0.0,
                    align_items: AlignItems::Center,
                    ..column(signs::ABOVE - alert::BELOW)
                };
                let whole = (Plate, whole, Pickable::IGNORE);
                anchor.spawn(whole).with_children(|whole| {
                    if *is_alert {
                        whole.spawn(alert::icon(alert));
                    }
                    let words = ("Garrison", inside.as_str());
                    whole
                        .spawn(plate())
                        .with_children(|it| spawn_words(it, words));
                });
            }
            Message::Busy { what, left, share } => {
                anchor.spawn((Plate, plate())).with_children(|plate| {
                    spawn_words(plate, (what, left));
                    progress::spawn_bar(plate, *share, 3.0);
                });
            }
        }
        anchor.spawn((Stem, stem, color, Pickable::IGNORE));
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

/// Puts the signs over their buildings, and takes away those that aren't right anymore.
fn show_signs(
    signs: Res<Signs>,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    selected: Res<Selected>,
    people: Res<PeopleSigns>,
    structures: Query<(&Structure, &Model, Option<&Shape>)>,
    layer: Single<(Entity, &Layer)>,
    mut anchors: Query<
        (
            Entity,
            &Anchor,
            &Message,
            &Children,
            &mut UiTransform,
            &mut Visibility,
        ),
        Without<Stem>,
    >,
    plates: Query<&ComputedNode, With<Plate>>,
    mut stems: Query<(&mut Node, &mut Visibility), With<Stem>>,
    mut commands: Commands,
) {
    let is_right = |id: BuildingId, message: &Message| {
        let mut signs = signs.0.iter();
        signs.any(|it| it.0 == id && it.1 == *message)
    };
    for (anchor, Anchor(id), message, parts, mut transform, mut visibility) in &mut anchors {
        if !is_right(*id, message) {
            commands.entity(anchor).despawn();
            continue;
        }
        // The labels around it say so too.
        let is_selected = selected.0 == Some(Subject::Building(*id));
        let model = structures.iter().find(|it| it.0.0 == *id && !is_selected);
        let place = model.and_then(|(_, model, shape)| {
            let top = shape.map_or(TOP, |it| model.size * it.max.y);
            let height = height_at(&map, model.place) + top;
            place_in_window(&viewpoint, &map, model.place.extend(height).xzy())
        });
        let Some(place) = place else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let size = match message {
            Message::Alert => alert::TRIANGLE,
            Message::Garrison { .. } | Message::Busy { .. } => {
                let mut plates = parts.iter().filter_map(|it| plates.get(it).ok());
                let plate = plates.next();
                plate.map_or(Vec2::ZERO, |it| it.size() * it.inverse_scale_factor())
            }
        };
        let lowest = place.y - ABOVE;
        let bottom = free_bottom(&people.0, place.x, lowest, size);
        for part in parts {
            if let Ok((mut stem, mut visibility)) = stems.get_mut(*part) {
                if stem.height != px(place.y - bottom) {
                    stem.height = px(place.y - bottom);
                }
                // Right above the model, it is clear enough what it is for.
                visibility.set_if_neq(match bottom < lowest {
                    true => Visibility::Inherited,
                    false => Visibility::Hidden,
                });
            }
        }
        transform.set_if_neq(UiTransform::from_translation(Val2::px(place.x, place.y)));
        visibility.set_if_neq(Visibility::Inherited);
    }
    let (layer, Layer(alert)) = *layer;
    for (id, message) in &signs.0 {
        let is_there = anchors.iter().any(|it| it.1.0 == *id && it.2 == message);
        if !is_there {
            let mut layer = commands.entity(layer);
            layer.with_children(|layer| spawn_sign(layer, *id, message, alert.clone()));
        }
    }
}

/// Where something is in the window, if it can be seen and isn't too far away for a sign.
fn place_in_window(viewpoint: &Viewpoint, map: &WorldMap, place: Vec3) -> Option<Vec2> {
    let is_seen = viewpoint.is_ahead(place)
        && viewpoint.scale_at(place) > FAR
        && !is_behind_land(map, viewpoint.eye(), place);
    is_seen.then(|| viewpoint.cursor_at(place))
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

    /// The buildings with signs over them, and what those say.
    fn signs(app: &mut App) -> Vec<(BuildingId, Vec<String>)> {
        let world = app.world_mut();
        let mut anchors = world.query::<(Entity, &Anchor)>();
        let signs: Vec<_> = anchors.iter(world).map(|it| (it.1.0, it.0)).collect();
        let signs = signs.into_iter();
        signs.map(|(id, sign)| (id, words_in(app, sign))).collect()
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
            day.train(militia, barracks, region, SPOT)
        });
        let id = day(&app).buildings[0].id;
        let words = |left: &str| vec![(id, vec!["Light troops".to_owned(), left.into()])];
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
        change(&mut app, &|day| day.set_fort_siege(id, true));
        assert_eq!(signs(&mut app), [(id, vec![])]);
        assert_eq!(alerts(&mut app), before + 1);
        let militia = Unit::Troop(day(&app).troops[0].id);
        change(&mut app, &|day| {
            day.enter_fort(militia, id, day.cities[0].region)
        });
        let words = vec![(id, vec!["Garrison".to_owned(), "1,000".into()])];
        assert_eq!(signs(&mut app), words);
        change(&mut app, &|day| day.set_fort_siege(id, false));
        assert_eq!(signs(&mut app), words);
        assert!(alerts(&mut app) <= before);
    }
}
