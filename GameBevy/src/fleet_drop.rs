//! The cheat that drops a whole fleet on the sea. Like the army of `army_drop.rs`, its ships come
//! out of nowhere. From then on, it is a fleet like all others, and can be broken up.
//!
//! It is in one region of the sea, so it can meet the ships of another country there. The open sea
//! and the shallow water along a coast are different regions.

use std::f32::consts::FRAC_PI_3;

use bevy::prelude::*;
use world_view_bevy::{controls::Clicks, map::WorldMap};

use crate::{
    aim::{Aim, Aiming, Ring},
    armies::Army,
    arming::Cannons,
    camps::SHIPS_APART,
    claims::Visited,
    day::{Day, MOVES},
    founding::{ForStep, Founding, Step},
    game::Game,
    ground::{self, Water},
    ids::{ArmyId, ShipId},
    news::{Event, News, counted},
    people::{Somebody, figure_of},
    placing::Preview,
    production::name_for,
    radial::Selected,
    ships::{Ship, ShipKind},
    subject::Subject,
    units::{Look, Unit},
};

/// What is in it on the open sea, and along a coast. The first one is the largest.
const AT_SEA: &[(ShipKind, usize)] = &[(FLAGSHIP, 2), (ShipKind::MediumWarship, 4)];
const AT_COAST: &[(ShipKind, usize)] = &[
    (FLAGSHIP, 2),
    (ShipKind::MediumWarship, 2),
    (ShipKind::Frigate, 2),
];
const FLAGSHIP: ShipKind = ShipKind::LargeWarship;

/// All of them look to the east. This is an angle clockwise from north.
const HEADING: f32 = 1.57;

/// How far apart the places are where the fleet could be, and how far they can be from the cursor,
/// in map pixels.
const STEP: f32 = 1.1;
const FARTHEST: f32 = 16.0;

/// The ring around all of them, as long as nothing is in their way.
pub const RING: Ring = Ring {
    reach: 5.0,
    smallest: 16.0,
};

pub struct FleetDropPlugin;

impl Plugin for FleetDropPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                spawn_preview
                    .run_if(resource_changed::<Founding>)
                    .in_set(Aiming::Ask),
                use_click.in_set(Aiming::Click),
            ),
        );
    }
}

/// Which ships would come.
pub fn contents() -> String {
    let list = |ships: &[(ShipKind, usize)]| {
        let each = ships.iter().map(|it| counted(it.1, &it.0.noun()));
        each.collect::<Vec<_>>().join(", ")
    };
    format!("Open sea: {}\nCoast: {}", list(AT_SEA), list(AT_COAST))
}

/// Where the fleet would be: as close to the cursor as it can, but not too close to other ships.
/// All of its ships are at that one place, so it has to be good for the largest of them.
pub fn spot_at(map: &WorldMap, day: &Day, cursor: Vec2) -> Result<Vec2, String> {
    if !ground::is_on_map(map, cursor) {
        return Err("That is off the map.".into());
    }
    let water = ground::water_at(map, cursor);
    if matches!(water, Some(Water::Fresh) | None) {
        return Err("A fleet can only be dropped on the sea.".into());
    }
    let region = ground::any_region_at(map, cursor);
    let is_free = |place: &Vec2| {
        let mut ships = day.ships.iter();
        ships.all(|it| Vec2::from(it.place).distance(*place) >= SHIPS_APART)
    };
    let is_good = |place: &Vec2| {
        is_free(place)
            && ground::any_region_at(map, *place) == region
            && ground::water_at(map, *place) == water
            && FLAGSHIP.can_float(map, *place)
    };
    let place = around(cursor).into_iter().find(is_good);
    place.ok_or("There is no room for a fleet here.".into())
}

/// Which ships are in a fleet at a place.
fn ships_at(map: &WorldMap, place: Vec2) -> &'static [(ShipKind, usize)] {
    match ground::water_at(map, place) {
        Some(Water::Deep) => AT_SEA,
        _ => AT_COAST,
    }
}

/// Places in rows around another one, which is the first of them. The closest ones come first, and
/// each has six others next to it.
fn around(middle: Vec2) -> Vec<Vec2> {
    let next_row = Vec2::from_angle(FRAC_PI_3);
    let count = (FARTHEST / STEP / next_row.y) as i32;
    let steps = (-count..=count).flat_map(|y| (-count..=count).map(move |x| (x, y)));
    let ways = steps.map(|(x, y)| STEP * (x as f32 * Vec2::X + y as f32 * next_row));
    let mut ways: Vec<_> = ways.filter(|it| it.length() <= FARTHEST).collect();
    ways.sort_by(|a, b| a.length().total_cmp(&b.length()));
    let places = ways.into_iter().map(|it| ground::rounded(middle + it));
    places.collect()
}

impl Day {
    /// Drops a fleet of the player's country on the sea.
    fn drop_fleet(&mut self, place: Vec2, ships: &[(ShipKind, usize)]) -> Result<ArmyId, String> {
        let country = self.player.ok_or("There is no country for it.")?;
        let fleet = ArmyId::new();
        let kinds = ships
            .iter()
            .flat_map(|&(kind, count)| std::iter::repeat_n(kind, count));
        let ships = kinds.map(|kind| {
            let id = ShipId::new();
            Ship {
                id,
                name: name_for(kind.name(), id),
                kind,
                country,
                place: place.into(),
                heading: HEADING,
                moves: MOVES,
                army: Some(fleet),
                cannons: Cannons::default(),
                rounds: 0,
                cut_off: false,
                damage: 0,
                is_mended: false,
            }
        });
        let ships: Vec<_> = ships.collect();
        let event = Event::FleetDropped { ships: ships.len() };
        self.armies.push(Army {
            id: fleet,
            name: self.next_fleet_name(),
            country,
            place: place.into(),
            cut_off: false,
            at_sea: true,
            ship: None,
        });
        self.newsreel
            .push(News::new(Some(country), event).about(fleet));
        self.ships.extend(ships);
        Ok(fleet)
    }
}

/// Until the click, only the first one is there.
fn spawn_preview(founding: Res<Founding>, game: Res<Game>, mut commands: Commands) {
    let country = game.day().country();
    let country = country.filter(|_| founding.step == Some(Step::DropFleet));
    if let Some(country) = country {
        let look = Look::of_ship(FLAGSHIP, HEADING);
        let figure = figure_of(look, Vec2::ZERO, country.color);
        commands.spawn((ForStep, Preview, Visibility::Hidden, figure));
    }
}

fn use_click(
    mut founding: ResMut<Founding>,
    mut clicks: Clicks,
    mut game: ResMut<Game>,
    map: Res<WorldMap>,
    mut aim: ResMut<Aim>,
    previews: Query<Entity, With<Preview>>,
    mut selected: ResMut<Selected>,
    mut commands: Commands,
) {
    let is_wanted = founding.step == Some(Step::DropFleet);
    let (Some(_), true) = (clicks.next(is_wanted), is_wanted) else {
        return;
    };
    let Some(Ok(place)) = aim.place else {
        return;
    };
    let place = spot_at(&map, game.day(), place);
    let result = place.and_then(|place| {
        let ships = ships_at(&map, place);
        game.change(|day| day.drop_fleet(place, ships))
    });
    let fleet = match result {
        Ok(fleet) => Unit::Army(fleet),
        Err(why) => {
            aim.place = Some(Err(why));
            return;
        }
    };
    // The figure at the cursor becomes the one of the fleet.
    for preview in &previews {
        commands.entity(preview).remove::<(ForStep, Preview)>();
        commands.entity(preview).insert((
            Somebody(fleet),
            Visited::default(),
            Visibility::Inherited,
        ));
    }
    founding.step = None;
    *aim = Aim::default();
    selected.0 = Some(Subject::Unit(fleet));
}

#[cfg(test)]
mod tests {
    use world_view_bevy::map::{self, Relief};

    use super::*;
    use crate::{
        data_folder::tests::Folder,
        day::tests::founded,
        founding::tests::{app_on, click_at, day, press_on_map, step},
        game::tests::founded_game,
        shores::tests::{coast_map, shallow_coast},
    };

    const PLACE: Vec2 = Vec2::new(150.0, 70.0);

    /// Drops a fleet as close to a place as it can be.
    fn drop_at(map: &WorldMap, day: &mut Day, cursor: Vec2) -> Result<ArmyId, String> {
        let place = spot_at(map, day, cursor)?;
        day.drop_fleet(place, ships_at(map, place))
    }

    #[test]
    fn a_fleet_has_its_ships_in_one_place() {
        for (map, kinds) in [(shallow_coast(), AT_COAST), (coast_map(), AT_SEA)] {
            let mut day = founded();
            let id = drop_at(&map, &mut day, PLACE).unwrap();
            assert_eq!(day.ships.len(), 6);
            for &(kind, count) in kinds {
                assert_eq!(day.ships.iter().filter(|it| it.kind == kind).count(), count);
            }
            for ship in &day.ships {
                assert_eq!((ship.army, Vec2::from(ship.place)), (Some(id), PLACE));
                assert!(ship.kind.can_float(&map, PLACE));
            }
            let fleet = day.unit(Unit::Army(id)).unwrap();
            assert_eq!((fleet.name, fleet.what.as_str()), ("1st Fleet", "6 ships"));
            assert_eq!(fleet.place, Some(PLACE));
        }
    }

    #[test]
    fn a_fleet_only_comes_to_the_sea() {
        let (map, mut day) = (shallow_coast(), founded());
        for (place, why) in [
            (Vec2::new(-5.0, 70.0), "off the map"),
            (Vec2::new(60.0, 70.0), "only be dropped on the sea"),
            // That is the river.
            (Vec2::new(16.5, 70.0), "only be dropped on the sea"),
        ] {
            let problem = spot_at(&map, &day, place).unwrap_err();
            assert!(problem.contains(why), "{place}: {problem}");
        }
        // It keeps away from the shore.
        let shore = Vec2::new(100.3, 70.0);
        let first = spot_at(&map, &day, shore).unwrap();
        assert!((0.1..2.0).contains(&first.distance(shore)));
        assert!(first.x > 100.5);

        // The same goes for other ships.
        drop_at(&map, &mut day, shore).unwrap();
        let next = spot_at(&map, &day, shore).unwrap();
        assert!(next.distance(first) >= SHIPS_APART);
    }

    #[test]
    fn there_is_only_so_much_room_in_a_small_region() {
        // The sea is a bay with land around it.
        let mut map = WorldMap::new(60, 60);
        let is_land = |index: usize| {
            let (x, y) = (index % 60, index / 60);
            !((20..28).contains(&x) && (20..25).contains(&y))
        };
        map.set_land((0..3600).map(is_land).collect(), Relief::flat(3600));
        let (middle, mut day) = (Vec2::new(24.0, 22.5), founded());
        let mut count = 0;
        while drop_at(&map, &mut day, middle).is_ok() {
            count += 1;
            assert!(count < 10);
        }
        assert!(count > 0);
        let problem = spot_at(&map, &day, middle).unwrap_err();
        assert!(problem.contains("no room"), "{problem}");
    }

    #[test]
    fn its_ships_come_out_of_nowhere() {
        let (map, mut day) = (shallow_coast(), founded());
        let before = day.clone();
        drop_at(&map, &mut day, PLACE).unwrap();
        for ship in &day.ships {
            assert_eq!((Some(ship.country), ship.moves), (day.player, MOVES));
            assert!(ship.name.starts_with(ship.kind.name()));
        }
        let headline = day.newsreel.last().unwrap().headline(&day);
        let country = &day.country().unwrap().name;
        assert_eq!(
            headline,
            format!("A fleet of {country}, 6 ships, appears out of nowhere")
        );
        // It takes nothing from anybody, and is the same in the saved game.
        assert_eq!(day.countries, before.countries);
        let json = serde_json::to_string(&day).unwrap();
        let saved: Day = serde_json::from_str(&json).unwrap();
        assert_eq!(
            (saved.ships, saved.armies, saved.newsreel),
            (day.ships, day.armies, day.newsreel)
        );
    }

    #[test]
    fn a_click_drops_it() {
        let folder = Folder::new("fleet-drop");
        drop(founded_game(&folder));
        let mut app = app_on(&folder, shallow_coast);
        map::open(app.world_mut(), shallow_coast());
        // The ones at the cursor, and those in the game.
        let figures = |app: &mut App| {
            let world = app.world_mut();
            let mut previews = world.query::<&Preview>();
            let previews = previews.iter(world).count();
            let mut figures = world.query::<&Somebody>();
            let figures = figures.iter(world);
            let fleets = figures.filter(|it| matches!(it.0, Unit::Army(_)));
            (previews, fleets.count())
        };
        let begin = |app: &mut App| {
            app.world_mut().resource_mut::<Founding>().step = Some(Step::DropFleet);
            app.update();
            app.update();
            assert_eq!(figures(app), (1, 0));
        };
        begin(&mut app);
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!((step(&app), figures(&mut app)), (None, (0, 0)));

        begin(&mut app);
        click_at(&mut app, Vec2::new(60.0, 70.0));
        let place = app.world().resource::<Aim>().place.clone();
        assert!(place.unwrap().unwrap_err().contains("on the sea"));
        assert_eq!(step(&app), Some(Step::DropFleet));
        assert!(day(&app).ships.is_empty());

        click_at(&mut app, PLACE);
        app.update();
        assert_eq!((step(&app), figures(&mut app)), (None, (0, 1)));
        assert_eq!(day(&app).ships.len(), 6);
        assert!(Vec2::from(day(&app).ships[0].place).distance(PLACE) < 0.1);
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
    }
}
