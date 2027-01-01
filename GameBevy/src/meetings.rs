//! Where units of the player's country have met those of others. A sign there offers a battle, but
//! there is none until the player clicks on that. Then, `battle.rs` begins it.
//!
//! All countries in the region take part, each on a side of its own. They need somebody who can
//! fight for that: a troop, an army with one, or a ship. Everybody else whom they have in the
//! region comes along. A fort fights too if there is a troop in it (`battle_forts.rs`). Those who
//! are in training stay there.
//!
//! A fort also fights against the ships of others in the water right in front of it, if any of them
//! has cannons. It can't be in two battles at once, so it only joins another one after the first.

use std::{collections::BTreeMap, iter};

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
    arming::Gun,
    battle::{Change, Next, PutAway},
    coast,
    colors::CountryColor,
    day::{Building, Day},
    flag::small_flag,
    founding::Founding,
    game::Game,
    ground,
    ids::{BuildingId, CountryId},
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

/// The units of two or more countries that are in the same region.
#[derive(Clone, Debug, PartialEq)]
pub struct Meeting {
    pub region: RegionId,
    /// The first one is the player's country, if that is there.
    pub sides: Vec<Side>,
    /// Whether the battle has begun already.
    pub has_begun: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Side {
    pub country: CountryId,
    /// All of its units that are on the map there.
    pub units: Vec<Unit>,
    /// The fort there, if somebody in it can fight for them.
    pub fort: Option<BuildingId>,
    /// Where all of that is on average, as a map position.
    pub place: Vec2,
}

impl Meeting {
    /// The middle between all sides.
    pub fn middle(&self) -> Vec2 {
        let sum: Vec2 = self.sides.iter().map(|it| it.place).sum();
        sum / self.sides.len() as f32
    }
}

impl Info<'_> {
    /// Whether that is somebody who could begin a battle.
    fn can_fight(&self, day: &Day) -> bool {
        match self.unit {
            Unit::Person(_) => false,
            Unit::Troop(_) | Unit::Ship(_) => true,
            Unit::Army(id) => {
                day.troops.iter().any(|it| it.army == Some(id)) || day.ships_of(id).next().is_some()
            }
        }
    }
}

/// Everywhere that the player's country could begin a battle now, and all battles that go on. The
/// player can also go on with those of others, because the day doesn't end before that. Where a
/// battle is resolved, there isn't another one on that day.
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
    let troops = day.troops.iter();
    let garrisons = troops.filter_map(|it| {
        let fort = day.building(it.fort?)?;
        Some((fort.region, it.country, fort))
    });
    let garrisons: Vec<_> = garrisons.collect();
    for (region, ..) in &garrisons {
        regions.entry(*region).or_default();
    }
    let mut garrisons = garrisons;
    garrisons.extend(on_guard(day, map, &garrisons, &regions));
    garrisons.retain(|(region, _, fort)| {
        let battles = day.battles.iter().filter(|it| !it.is_resolved);
        let mut others = battles.filter(|it| it.region != *region);
        !others.any(|it| it.warrior(fort.id).is_some())
    });
    let mut found = Vec::new();
    for (region, there) in &regions {
        let fort_of = |country: CountryId| {
            let mut forts = garrisons.iter();
            let fort = forts.find(|it| (it.0, it.1) == (*region, country));
            fort.map(|it| it.2)
        };
        let side = |country: CountryId| there.iter().filter(move |it| it.0.country == country);
        let can_fight =
            |country| fort_of(country).is_some() || side(country).any(|it| it.0.can_fight(day));
        let battle = day.battle_in(*region);
        let is_resolved = battle.is_some_and(|it| it.is_resolved);
        let Some(region) = RegionId::from_raw(*region).filter(|_| !is_resolved) else {
            continue;
        };
        if battle.is_none() && !can_fight(player) {
            continue;
        }
        let others = day.countries.iter().map(|it| it.id);
        let others = others.filter(|it| *it != player && can_fight(*it));
        let player = iter::once(player).filter(|it| can_fight(*it));
        let sides = player.chain(others).map(|country| {
            let fort = fort_of(country);
            let places = side(country).map(|it| it.1);
            let places: Vec<Vec2> = places.chain(fort.map(Building::place)).collect();
            Side {
                country,
                units: side(country).map(|it| it.0.unit).collect(),
                fort: fort.map(|it| it.id),
                place: places.iter().sum::<Vec2>() / places.len() as f32,
            }
        });
        let sides: Vec<_> = sides.collect();
        if sides.len() > 1 {
            found.push(Meeting {
                region,
                sides,
                has_begun: battle.is_some(),
            });
        }
    }
    found
}

/// The forts of `garrisons` that fight against ships in the water in front of them, with the region
/// where those are. A country only has one of them in each battle: the closest one to the others.
fn on_guard<'a>(
    day: &Day,
    map: &WorldMap,
    garrisons: &[(u16, CountryId, &'a Building)],
    regions: &BTreeMap<u16, Vec<(Info, Vec2)>>,
) -> Vec<(u16, CountryId, &'a Building)> {
    // There can be several troops in each.
    let mut forts = Vec::new();
    for garrison in garrisons {
        if !forts.contains(garrison) {
            forts.push(*garrison);
        }
    }
    let mut found = Vec::new();
    for (number, there) in regions {
        let region = RegionId::from_raw(*number).filter(|it| coast::is_sea(*it));
        let Some(region) = region else {
            continue;
        };
        let mut close = Vec::new();
        for (_, country, fort) in &forts {
            let enemies = there.iter().filter(|it| it.0.country != *country);
            let enemies: Vec<_> = enemies.filter(|it| it.0.can_fight(day)).collect();
            let has_cannons = has_cannons(fort)
                || enemies.iter().any(|it| {
                    let ships = day.ships.iter().filter(|ship| match it.0.unit {
                        Unit::Army(id) => ship.army == Some(id),
                        unit => unit == Unit::Ship(ship.id),
                    });
                    let mut ships = ships.filter(|it| it.kind.is_warship());
                    ships.any(|it| !it.cannons.is_empty())
                });
            let distances = enemies.iter().map(|it| it.1.distance(fort.place()));
            let distance = distances.fold(f32::INFINITY, f32::min);
            let is_close = || coast::waterfront(map, region, fort.place()).is_some();
            if !enemies.is_empty() && has_cannons && is_close() {
                // If the battle has begun, it is still the same one.
                let battle = day.battle_in(*number);
                let is_new = battle.is_none_or(|it| it.warrior(fort.id).is_none());
                close.push((is_new, distance, (*number, *country, *fort)));
            }
        }
        close.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        found.extend(close.into_iter().map(|it| it.2));
    }
    found
}

/// Whether a fort has anything that can hit a ship. Nobody can use the cannons of the artillery
/// inside.
fn has_cannons(fort: &Building) -> bool {
    Gun::ALL.iter().any(|it| fort.store.cannons_of(*it) > 0)
}

/// All of them that there are at the moment, with the colors of the countries.
#[derive(Resource, Default, PartialEq)]
struct Meetings(Vec<(Meeting, Vec<CountryColor>)>);

fn find_meetings(game: Res<Game>, map: Res<WorldMap>, mut all: ResMut<Meetings>) {
    let day = game.day();
    let color = |side: &Side| {
        let country = day.country_by(side.country);
        country.map_or(CountryColor::numbered(9), |it| it.color)
    };
    // There are no battles in a replay.
    let found = match game.is_picture() {
        true => Vec::new(),
        false => meetings(day, &map),
    };
    let found = found.into_iter();
    let found = found.map(|it| (it.sides.iter().map(color).collect(), it));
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
                spawn_sign(layer, meeting, colors);
            }
        });
}

fn spawn_sign(layer: &mut ChildSpawnerCommands, meeting: &Meeting, colors: &[CountryColor]) {
    let stem = Node {
        flex_shrink: 0.0,
        width: px(1.5),
        height: px(STEM),
        ..default()
    };
    let change = Change::Begin(meeting.region);
    layer
        .spawn((Sign(meeting.clone()), signs::anchor()))
        .with_children(|anchor| {
            let mut pill = anchor.spawn((Plate, CoversMap, pill_button()));
            pill.insert(BorderColor::all(BRASS))
                .entry::<Node>()
                .and_modify(|mut node| node.flex_shrink = 0.0);
            pill.with_children(|pill| {
                let line = TextLayout::linebreak(LineBreak::NoWrap);
                // If the player's country is there, its flag is on the left.
                for (number, color) in colors.iter().enumerate() {
                    if number == 1 {
                        spawn_swords(pill, 15.0);
                        let words = if meeting.has_begun { "Go on" } else { "Battle" };
                        pill.spawn((Detail, bold(words, 13.0, PAPER), line));
                    }
                    pill.spawn((Detail, small_flag(*color, 11.0)));
                }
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

/// Puts the signs between all sides, above all names. While somebody is still on their way, or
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
        let middle = meeting.middle();
        let place = middle.extend(height_at(&map, middle)).xzy();
        let is_there = |it: &Somebody| meeting.sides.iter().any(|side| side.units.contains(&it.0));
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
    /// have 500 light artillery further east.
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
        let gunners = add_troop(&mut day, "Gunners", TroopKind::LightArtillery, 500);
        for troop in &mut day.troops {
            // Everybody has all of their ammunition.
            troop.rounds = None;
            if Unit::Troop(troop.id) == gunners {
                (troop.country, troop.place) = (enemy, Vec2::new(80.0, 60.0).into());
            }
        }
        day.choose_country(player).unwrap();
        (day, [player, enemy])
    }

    /// The same with this many other countries. The second one has 200 troops in the south.
    pub fn met_with(others: u32) -> (Day, Vec<CountryId>) {
        let (mut day, countries) = met();
        let mut countries = countries.to_vec();
        for number in 1..others {
            let name = format!("Country {number}");
            day.found_country(&name, CountryColor::numbered(1 + number))
                .unwrap();
            let country = day.player.unwrap();
            add_troop(&mut day, "Guards", TroopKind::Troops, 200);
            let place = Vec2::new(95.0 - 25.0 * number as f32, 90.0);
            if let Some(troop) = day.troops.last_mut() {
                (troop.country, troop.place) = (country, place.into());
            }
            countries.push(country);
        }
        day.choose_country(countries[0]).unwrap();
        (day, countries)
    }

    pub fn countries_in(meeting: &Meeting) -> Vec<CountryId> {
        meeting.sides.iter().map(|it| it.country).collect()
    }

    #[test]
    fn units_of_two_countries_can_fight_where_they_have_met() {
        let map = map();
        let (day, countries) = met();
        let found = meetings(&day, &map);
        assert_eq!(found.len(), 1);
        let found = &found[0];
        assert_eq!(Some(found.region.raw()), HERE);
        assert_eq!(countries_in(found), countries);
        let army = Unit::Army(day.armies[0].id);
        let leader = Unit::Person(day.people[0].id);
        let [own, other] = &found.sides[..] else {
            panic!("{found:?}");
        };
        assert_eq!(own.units, [leader, army]);
        assert_eq!(other.units, [Unit::Troop(day.troops[2].id)]);
        assert!(own.place.x < 40.0 && other.place.x == 80.0);

        // It is the same battle for the others.
        let mut others = day.clone();
        others.choose_country(countries[1]).unwrap();
        let found = &meetings(&others, &map)[0];
        assert_eq!(countries_in(found), [countries[1], countries[0]]);
    }

    #[test]
    fn everybody_in_the_region_fights_in_the_same_battle() {
        let map = map();
        let (day, countries) = met_with(2);
        let found = meetings(&day, &map);
        assert_eq!(found.len(), 1);
        assert_eq!(countries_in(&found[0]), countries);
        // They are at 80, 60 and at 70, 90.
        let own = found[0].sides[0].place;
        let middle = (own + Vec2::new(150.0, 150.0)) / 3.0;
        assert!(found[0].middle().distance(middle) < 0.01);
        // Those who aren't there or can't fight don't take part.
        let mut fewer = day.clone();
        fewer.troops.pop();
        assert_eq!(countries_in(&meetings(&fewer, &map)[0]), countries[..2]);
        // Others can also fight without the player's country, but not on their screen.
        let mut without = day.clone();
        without.troops.retain(|it| it.country != countries[0]);
        assert!(meetings(&without, &map).is_empty());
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
        let without_guns = |day: &mut Day| {
            day.people[0].country = enemy;
            day.troops.pop();
        };
        assert_eq!(count(&without_guns), 0);
        // Those in a fort fight from there.
        let in_fort = |day: &mut Day| {
            let place = Vec2::new(70.0, 70.0);
            let fort = day.build(BuildingKind::Fort, place, 0.0, HERE.unwrap());
            day.troops[2].fort = Some(fort.unwrap());
        };
        assert_eq!(count(&in_fort), 1);
        let mut day = met().0;
        in_fort(&mut day);
        let meeting = &meetings(&day, &map)[0];
        assert!(meeting.sides[1].units.is_empty());
        assert_eq!(meeting.sides[1].fort, Some(day.buildings[0].id));
        assert_eq!(meeting.sides[1].place, Vec2::new(70.0, 70.0));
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
        assert_eq!(countries_in(meeting), countries);
        // The player is busy with something else when it is clicked on, so nothing happens.
        app.world_mut().resource_mut::<Founding>().step = Some(Doing::DropArmy);
        app.world_mut().trigger(Activate { entity: *button });
        let next = app.world().resource::<Next>().0;
        assert_eq!(next, Some(Change::Begin(meeting.region)));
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
