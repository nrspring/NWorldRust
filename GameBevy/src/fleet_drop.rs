//! The cheat that drops a whole fleet on the sea. Like the army of `army_drop.rs`, its ships come
//! out of nowhere. There is nothing that keeps them together: from then on, each one is a ship like
//! all others.
//!
//! All of them are in the same region of the sea, so they can meet the ships of another country
//! there. The open sea and the shallow water along a coast are different regions.

use std::f32::consts::FRAC_PI_3;

use bevy::prelude::*;
use world_view_bevy::{controls::Clicks, map::WorldMap};

use crate::{
    aim::{Aim, Aiming, Ring},
    camps::SHIPS_APART,
    day::{Day, MOVES},
    founding::{ForStep, Founding, Step},
    game::Game,
    ground::{self, Water},
    ids::ShipId,
    news::{Event, News, counted},
    people::figure_of,
    placing::Preview,
    production::name_for,
    ships::{Ship, ShipKind},
    units::Look,
};

/// What is in it on the open sea, and along a coast. The first one is in the middle.
const AT_SEA: &[(ShipKind, usize)] = &[(FLAGSHIP, 2), (ShipKind::MediumWarship, 4)];
const AT_COAST: &[(ShipKind, usize)] = &[
    (FLAGSHIP, 2),
    (ShipKind::MediumWarship, 2),
    (ShipKind::Frigate, 2),
];
const FLAGSHIP: ShipKind = ShipKind::LargeWarship;

/// All of them look to the east. This is an angle clockwise from north.
const HEADING: f32 = 1.57;

/// How far apart the places are where a ship could be, and how far they can be from the cursor, in
/// map pixels. Three of these steps are just enough between two ships.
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

/// Where the first ship would be, or why the fleet can't be there.
pub fn spot_at(map: &WorldMap, day: &Day, cursor: Vec2) -> Result<Vec2, String> {
    Ok(berths(map, day, cursor)?[0].1)
}

/// Where all of the ships would be: as close to the cursor as they can, but not too close to each
/// other. Many regions are small, so only as many come as there is room for.
fn berths(map: &WorldMap, day: &Day, cursor: Vec2) -> Result<Vec<(ShipKind, Vec2)>, String> {
    if !ground::is_on_map(map, cursor) {
        return Err("That is off the map.".into());
    }
    let water = ground::water_at(map, cursor);
    let kinds = match water {
        Some(Water::Deep) => AT_SEA,
        Some(Water::Shallow) => AT_COAST,
        Some(Water::Fresh) | None => {
            return Err("A fleet can only be dropped on the sea.".into());
        }
    };
    let region = ground::any_region_at(map, cursor);
    let places = around(cursor);
    let mut taken: Vec<Vec2> = day.ships.iter().map(|it| it.place.into()).collect();
    let mut ships = Vec::new();
    for &(kind, count) in kinds {
        for _ in 0..count {
            let place = places.iter().find(|it| {
                taken
                    .iter()
                    .all(|other| other.distance(**it) >= SHIPS_APART)
                    && ground::any_region_at(map, **it) == region
                    && ground::water_at(map, **it) == water
                    && kind.can_float(map, **it)
            });
            let Some(place) = place else {
                break;
            };
            taken.push(*place);
            ships.push((kind, *place));
        }
    }
    match ships.first() {
        Some((FLAGSHIP, _)) => Ok(ships),
        _ => Err("There is no room for a fleet here.".into()),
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
    /// Drops ships of the player's country on the sea.
    fn drop_fleet(&mut self, ships: &[(ShipKind, Vec2)]) -> Result<(), String> {
        let country = self.player.ok_or("There is no country for it.")?;
        let ships = ships.iter().map(|&(kind, place)| {
            let id = ShipId::new();
            Ship {
                id,
                name: name_for(kind.name(), id),
                kind,
                country,
                place: place.into(),
                heading: HEADING,
                moves: MOVES,
            }
        });
        let ships: Vec<_> = ships.collect();
        let first = ships.first().ok_or("There are no ships in it.")?.id;
        let event = Event::FleetDropped { ships: ships.len() };
        self.newsreel
            .push(News::new(Some(country), event).about(first));
        self.ships.extend(ships);
        Ok(())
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
) {
    let is_wanted = founding.step == Some(Step::DropFleet);
    let (Some(_), true) = (clicks.next(is_wanted), is_wanted) else {
        return;
    };
    let Some(Ok(place)) = aim.place else {
        return;
    };
    let ships = berths(&map, game.day(), place);
    match ships.and_then(|it| game.change(|day| day.drop_fleet(&it))) {
        Ok(()) => {
            founding.step = None;
            *aim = Aim::default();
        }
        Err(why) => aim.place = Some(Err(why)),
    }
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
        people::Somebody,
        shores::tests::{coast_map, shallow_coast},
        units::Unit,
    };

    const PLACE: Vec2 = Vec2::new(150.0, 70.0);

    #[test]
    fn a_fleet_has_room_around_its_flagship() {
        let day = founded();
        for (map, kinds) in [(shallow_coast(), AT_COAST), (coast_map(), AT_SEA)] {
            let ships = berths(&map, &day, PLACE).unwrap();
            assert_eq!(ships[0], (FLAGSHIP, PLACE));
            assert_eq!(ships.len(), 6);
            for &(kind, count) in kinds {
                assert_eq!(ships.iter().filter(|it| it.0 == kind).count(), count);
            }
            for (index, (kind, place)) in ships.iter().enumerate() {
                assert!(kind.can_float(&map, *place));
                assert!(place.distance(PLACE) < RING.reach);
                let mut others = ships[..index].iter();
                assert!(others.all(|it| it.1.distance(*place) >= SHIPS_APART));
            }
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
        let ships = berths(&map, &day, shore).unwrap();
        assert_eq!(ships.len(), 6);
        assert!((0.1..2.0).contains(&ships[0].1.distance(shore)));
        assert!(ships.iter().all(|it| it.1.x > 100.5));

        // The same goes for other ships.
        day.drop_fleet(&ships).unwrap();
        let others = berths(&map, &day, shore).unwrap();
        assert_eq!(others.len(), 6);
        for (_, place) in others {
            assert!(ships.iter().all(|it| it.1.distance(place) >= SHIPS_APART));
        }
    }

    #[test]
    fn only_some_ships_come_to_a_small_region() {
        // The sea is a bay with land around it.
        let mut map = WorldMap::new(60, 60);
        let is_land = |index: usize| {
            let (x, y) = (index % 60, index / 60);
            !((20..28).contains(&x) && (20..25).contains(&y))
        };
        map.set_land((0..3600).map(is_land).collect(), Relief::flat(3600));
        let (middle, mut day) = (Vec2::new(24.0, 22.5), founded());
        let ships = berths(&map, &day, middle).unwrap();
        assert!((2..5).contains(&ships.len()), "{ships:?}");
        day.drop_fleet(&ships).unwrap();
        let mut left = 0;
        while let Ok(ships) = berths(&map, &day, middle) {
            day.drop_fleet(&ships).unwrap();
            left += ships.len();
        }
        assert!(left < 3, "{left}");
        let problem = spot_at(&map, &day, middle).unwrap_err();
        assert!(problem.contains("no room"), "{problem}");
    }

    #[test]
    fn its_ships_come_out_of_nowhere() {
        let (map, mut day) = (shallow_coast(), founded());
        let before = day.clone();
        let ships = berths(&map, &day, PLACE).unwrap();
        day.drop_fleet(&ships).unwrap();
        let there = day.ships.iter().map(|it| (it.kind, Vec2::from(it.place)));
        assert_eq!(there.collect::<Vec<_>>(), ships);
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
        assert_eq!((saved.ships, saved.newsreel), (day.ships, day.newsreel));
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
            let ships = figures.filter(|it| matches!(it.0, Unit::Ship(_)));
            (previews, ships.count())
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
        assert_eq!((step(&app), figures(&mut app)), (None, (0, 6)));
        assert!(Vec2::from(day(&app).ships[0].place).distance(PLACE) < 0.1);
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
    }
}
