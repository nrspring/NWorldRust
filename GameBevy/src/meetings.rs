//! Where units of the player's country have met those of another one. A sign there offers a battle.
//! `battle.rs` begins it when the player clicks on that.
//!
//! Both sides need somebody who can fight: a troop, an army with one, or a ship. Everybody else in
//! the region comes along. Those who are in a fort or in training stay there.

use std::collections::BTreeMap;

use bevy::{prelude::*, text::LineBreak, ui_widgets::Activate};
use world_view_bevy::{
    Step,
    camera::Viewpoint,
    map::WorldMap,
    region::RegionId,
    sight::{height_at, is_behind_land},
    widgets::{BRASS, CoversMap, PAPER, bold, pill_button},
};

use crate::{
    battle::{Change, Next, PutAway},
    colors::CountryColor,
    day::Day,
    flag::small_flag,
    founding::Founding,
    game::Game,
    ground,
    ids::CountryId,
    people::{PeopleSigns, Somebody},
    signs::{self, Plate, STEM, SignParts, Stem},
    towns::Names,
    units::{Info, Unit},
    walks::Walk,
};

/// How large a map pixel is in the window at least while there are words on the signs, in window
/// pixels. After that, there are only the swords, because the names of the units are gone too.
const FAR: f32 = 3.5;

pub struct MeetingsPlugin;

impl Plugin for MeetingsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Meetings>()
            .add_observer(|_: On<PutAway>, mut all: ResMut<Meetings>| all.0.clear())
            .add_systems(Startup, spawn_layer)
            .add_systems(
                Update,
                (
                    find_meetings
                        .run_if(resource_exists_and_changed::<Game>)
                        .run_if(resource_exists::<WorldMap>)
                        .before(Step::Show),
                    (
                        spawn_signs.run_if(resource_changed::<Meetings>),
                        place_signs
                            .run_if(resource_exists::<Founding>)
                            .run_if(resource_exists::<Viewpoint>)
                            .run_if(resource_exists::<WorldMap>),
                    )
                        .chain()
                        .in_set(Names)
                        .in_set(Step::Show),
                ),
            );
    }
}

/// The units of two countries that are in the same region.
#[derive(Clone, Debug, PartialEq)]
pub struct Meeting {
    pub region: RegionId,
    /// The player's country, and the other one.
    pub countries: [CountryId; 2],
    /// All units of both that are on the map there.
    pub units: [Vec<Unit>; 2],
    /// Where those are on average, as a map position.
    pub places: [Vec2; 2],
}

impl Info<'_> {
    /// Whether that is somebody who could begin a battle.
    fn can_fight(&self, day: &Day) -> bool {
        match self.unit {
            Unit::Person(_) => false,
            Unit::Troop(_) | Unit::Ship(_) => true,
            Unit::Army(id) => day.troops.iter().any(|it| it.army == Some(id)),
        }
    }
}

/// Everywhere that the player's country could fight a battle now.
pub fn meetings(day: &Day, map: &WorldMap) -> Vec<Meeting> {
    let Some(player) = day.player else {
        return Vec::new();
    };
    let mut regions: BTreeMap<u16, Vec<(Info, Vec2)>> = BTreeMap::new();
    for unit in day.units() {
        if let Some(place) = unit.place
            && let Some(region) = ground::any_region_at(map, place)
        {
            regions.entry(region.raw()).or_default().push((unit, place));
        }
    }
    let mut found = Vec::new();
    for (region, there) in &regions {
        let side = |country: CountryId| there.iter().filter(move |it| it.0.country == country);
        let can_fight = |country| side(country).any(|it| it.0.can_fight(day));
        let Some(region) = RegionId::from_raw(*region).filter(|_| can_fight(player)) else {
            continue;
        };
        let others = day.countries.iter().map(|it| it.id);
        for enemy in others.filter(|it| *it != player && can_fight(*it)) {
            let countries = [player, enemy];
            found.push(Meeting {
                region,
                countries,
                units: countries.map(|it| side(it).map(|it| it.0.unit).collect()),
                places: countries.map(|it| {
                    let sum: Vec2 = side(it).map(|it| it.1).sum();
                    sum / side(it).count().max(1) as f32
                }),
            });
        }
    }
    found
}

/// All of them that there are at the moment, with the colors of the countries.
#[derive(Resource, Default, PartialEq)]
struct Meetings(Vec<(Meeting, [CountryColor; 2])>);

fn find_meetings(game: Res<Game>, map: Res<WorldMap>, mut all: ResMut<Meetings>) {
    let day = game.day();
    let color = |id: CountryId| {
        let country = day.country_by(id);
        country.map_or(CountryColor::numbered(9), |it| it.color)
    };
    let found = meetings(day, &map).into_iter();
    let found = found.map(|it| (it.countries.map(color), it));
    all.set_if_neq(Meetings(found.map(|(colors, it)| (it, colors)).collect()));
}

/// What all of these signs are in. The names on the map are never at the same place.
#[derive(Component)]
struct Layer;

#[derive(Component)]
struct Sign(Meeting);

/// What isn't on a sign that is far away.
#[derive(Component)]
struct Detail;

fn spawn_layer(mut commands: Commands) {
    commands.spawn((Name::new("Battle signs"), Layer, signs::layer(2)));
}

fn spawn_signs(all: Res<Meetings>, layer: Single<Entity, With<Layer>>, mut commands: Commands) {
    commands
        .entity(*layer)
        .despawn_children()
        .with_children(|layer| {
            for (meeting, colors) in &all.0 {
                spawn_sign(layer, meeting, *colors);
            }
        });
}

fn spawn_sign(
    layer: &mut ChildSpawnerCommands,
    meeting: &Meeting,
    [own, other]: [CountryColor; 2],
) {
    let stem = Node {
        flex_shrink: 0.0,
        width: px(1.5),
        height: px(STEM),
        ..default()
    };
    let change = Change::Begin(meeting.region, meeting.countries[1]);
    layer
        .spawn((Sign(meeting.clone()), signs::anchor()))
        .with_children(|anchor| {
            let mut pill = anchor.spawn((Plate, CoversMap, pill_button()));
            pill.insert(BorderColor::all(BRASS))
                .entry::<Node>()
                .and_modify(|mut node| node.flex_shrink = 0.0);
            pill.with_children(|pill| {
                let line = TextLayout::linebreak(LineBreak::NoWrap);
                pill.spawn((Detail, small_flag(own, 11.0)));
                spawn_swords(pill, 15.0);
                pill.spawn((Detail, bold("Battle", 13.0, PAPER), line));
                pill.spawn((Detail, small_flag(other, 11.0)));
            })
            .observe(move |_: On<Activate>, mut next: ResMut<Next>| next.0 = Some(change));
            anchor.spawn((
                Stem,
                stem,
                BackgroundColor(BRASS.with_alpha(0.7)),
                Pickable::IGNORE,
            ));
        });
}

/// Two crossed swords, in a square with this side.
pub fn spawn_swords(parent: &mut ChildSpawnerCommands, side: f32) {
    let square = Node {
        flex_shrink: 0.0,
        width: px(side),
        height: px(side),
        ..default()
    };
    // All of that is centered in the square, before it is turned.
    let part = |width: f32, height: f32, top: f32| Node {
        position_type: PositionType::Absolute,
        left: px((side - width) / 2.0),
        top: px(top),
        width: px(width),
        height: px(height),
        border_radius: BorderRadius::all(px(width.min(height) / 2.0)),
        ..default()
    };
    let color = BackgroundColor(BRASS);
    parent
        .spawn((square, Pickable::IGNORE))
        .with_children(|it| {
            for turn in [-45.0_f32, 45.0] {
                let sword = Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    height: percent(100),
                    ..default()
                };
                let turned = UiTransform::from_rotation(Rot2::degrees(turn));
                it.spawn((sword, turned, Pickable::IGNORE))
                    .with_children(|sword| {
                        let long = 1.2 * side;
                        let blade = part(0.13 * side, long, (side - long) / 2.0);
                        let guard = part(0.42 * side, 0.12 * side, 0.74 * side);
                        sword.spawn((blade, color, Pickable::IGNORE));
                        sword.spawn((guard, color, Pickable::IGNORE));
                    });
            }
        });
}

/// Puts the signs between the two sides, above all names. While somebody is still on their way, or
/// the player is busy with something else, there is none.
fn place_signs(
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    founding: Res<Founding>,
    names: Res<PeopleSigns>,
    walking: Query<&Somebody, With<Walk>>,
    mut signs: Query<(&Sign, &Children, &mut UiTransform, &mut Visibility)>,
    mut sign_parts: SignParts,
    mut details: Query<&mut Node, (With<Detail>, Without<Stem>)>,
) {
    let display = match viewpoint.scale() >= FAR {
        true => Display::Flex,
        false => Display::None,
    };
    for mut detail in &mut details {
        if detail.display != display {
            detail.display = display;
        }
    }
    let mut taken = names.0.clone();
    for (Sign(meeting), parts, mut transform, mut visibility) in &mut signs {
        let middle = meeting.places[0].midpoint(meeting.places[1]);
        let place = middle.extend(height_at(&map, middle)).xzy();
        let is_there = |it: &Somebody| meeting.units.iter().any(|side| side.contains(&it.0));
        let is_hidden = founding.step.is_some()
            || walking.iter().any(is_there)
            || !viewpoint.is_ahead(place)
            || is_behind_land(&map, viewpoint.eye(), place + 0.5 * Vec3::Y);
        let Some(size) = sign_parts.size(parts).filter(|_| !is_hidden) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let foot = viewpoint.cursor_at(place);
        taken.push(sign_parts.stand(parts, foot, size, &taken));
        transform.set_if_neq(signs::at(foot));
        visibility.set_if_neq(Visibility::Inherited);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{
        armies::tests::add_troop,
        data_folder::tests::Folder,
        day::BuildingKind,
        founding::{
            Step as Doing,
            tests::{app, map},
        },
        game::tests::founded_game,
        production::tests::with_militia,
        troops::TroopKind,
    };

    /// The region in the west of the map that these tests are on.
    pub const HERE: Option<u16> = Some(49156);

    /// A day on which two countries have met in the region of the player's city. The player has an
    /// army of 1,000 militia and 100 light cavalry there, and the leader is there too. The others
    /// have 500 archers further east.
    pub fn met() -> (Day, [CountryId; 2]) {
        let (mut day, militia) = with_militia(1_000);
        day.cities[0].region = HERE;
        let player = day.player.unwrap();
        let riders = add_troop(&mut day, "Riders", TroopKind::LightCavalry, 100);
        let army = day.form_army(Unit::Troop(militia), "1st Army", HERE);
        day.join_army(riders, army.unwrap(), [HERE; 2]).unwrap();

        day.found_country("Borduria", CountryColor::numbered(0))
            .unwrap();
        let enemy = day.player.unwrap();
        let archers = add_troop(&mut day, "Archers", TroopKind::Archers, 500);
        for troop in &mut day.troops {
            if Unit::Troop(troop.id) == archers {
                (troop.country, troop.place) = (enemy, Vec2::new(80.0, 60.0).into());
            }
        }
        day.choose_country(player).unwrap();
        (day, [player, enemy])
    }

    #[test]
    fn units_of_two_countries_can_fight_where_they_have_met() {
        let map = map();
        let (day, countries) = met();
        let found = meetings(&day, &map);
        assert_eq!(found.len(), 1);
        let found = &found[0];
        assert_eq!(Some(found.region.raw()), HERE);
        assert_eq!(found.countries, countries);
        let army = Unit::Army(day.armies[0].id);
        let leader = Unit::Person(day.people[0].id);
        assert_eq!(found.units[0], [leader, army]);
        assert_eq!(found.units[1], [Unit::Troop(day.troops[2].id)]);
        assert!(found.places[0].x < 40.0 && found.places[1].x == 80.0);

        // It is the same battle for the others.
        let mut others = day.clone();
        others.choose_country(countries[1]).unwrap();
        let found = &meetings(&others, &map)[0];
        assert_eq!(found.countries, [countries[1], countries[0]]);
    }

    #[test]
    fn it_takes_two_sides_that_can_fight() {
        let map = map();
        let (day, [player, enemy]) = met();
        let count = |change: &dyn Fn(&mut Day)| {
            let mut day = day.clone();
            change(&mut day);
            meetings(&day, &map).len()
        };
        assert_eq!(count(&|_| {}), 1);
        // Somewhere else.
        assert_eq!(
            count(&|day| day.troops[2].place = Vec2::new(125.0, 60.0).into()),
            0
        );
        assert_eq!(count(&|day| day.troops[2].country = player), 0);
        assert_eq!(count(&|day| day.player = None), 0);
        // An individual can't fight an army.
        assert_eq!(count(&|day| day.people[0].country = enemy), 1);
        let without_archers = |day: &mut Day| {
            day.people[0].country = enemy;
            day.troops.pop();
        };
        assert_eq!(count(&without_archers), 0);
        // Those in a fort stay there.
        let in_fort = |day: &mut Day| {
            let place = Vec2::new(70.0, 70.0);
            let fort = day.build(BuildingKind::Fort, place, 0.0, HERE.unwrap());
            day.troops[2].fort = Some(fort.unwrap());
        };
        assert_eq!(count(&in_fort), 0);
    }

    #[test]
    fn there_is_a_sign_for_every_battle() {
        let folder = Folder::new("battle-signs");
        let (day, countries) = met();
        founded_game(&folder)
            .change(|it| {
                *it = day;
                Ok(())
            })
            .unwrap();
        let mut app = app(&folder);
        let signs = |app: &mut App| {
            let world = app.world_mut();
            let mut signs = world.query::<(&Sign, &Children)>();
            let signs = signs
                .iter(world)
                .map(|(it, parts)| (it.0.clone(), parts[0]));
            signs.collect::<Vec<_>>()
        };
        let there = signs(&mut app);
        assert_eq!(there.len(), 1);
        let (meeting, button) = &there[0];
        assert_eq!(meeting.countries, countries);
        // The player is busy with something else when it is clicked on, so nothing happens.
        app.world_mut().resource_mut::<Founding>().step = Some(Doing::DropArmy);
        app.world_mut().trigger(Activate { entity: *button });
        let next = app.world().resource::<Next>().0;
        assert_eq!(next, Some(Change::Begin(meeting.region, countries[1])));
        app.update();
        assert!(app.world().contains_resource::<Game>());
        assert!(app.world().resource::<Next>().0.is_none());

        // The others go away.
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            day.troops.pop();
            Ok(())
        })
        .unwrap();
        app.update();
        assert_eq!(signs(&mut app).len(), 0);
    }
}
