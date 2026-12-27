//! Choosing the place of a city on the map. A flag at the cursor shows where it would be, and a
//! click puts the city there. It is only a draft until it has a name. For the first one, a card
//! says what to do.

use std::iter;

use bevy::prelude::*;
use world_view_bevy::{
    camera::{Shot, Viewpoint},
    cities::City,
    controls::Clicks,
    map::WorldMap,
    sight::height_at,
    widgets::PAPER,
};

use crate::{
    aim::{Aim, Aiming, CLOSE, Ring, spawn_hint},
    buildings,
    cards::{spawn_low_card, spawn_low_title},
    colors::CountryColor,
    day::{Building, Day, Ground, SETTLERS},
    dialogs::grouped,
    flag::small_flag,
    founding::{ForStep, Founding, Step},
    game::Game,
    ground::{self, Obstacle},
    ids,
    towns::NameSign,
};

/// The ring around the place for a city.
pub const RING: Ring = Ring {
    reach: 3.0,
    smallest: 7.0,
};

/// How high the pole of the flag at the cursor is, and its cloth, in window pixels.
const POLE: f32 = 46.0;
const CLOTH: f32 = 21.0;

const TOO_TIGHT: &str = "There isn't enough room for a city.";

/// How many plans there are for a city until one of them leaves enough room for mines and the like.
const PLANS: usize = 12;

pub struct SitePlugin;

impl Plugin for SitePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                spawn_prompt
                    .run_if(resource_changed::<Founding>)
                    .in_set(Aiming::Ask),
                use_click.in_set(Aiming::Click),
                show_pole.in_set(Aiming::Show),
            ),
        );
    }
}

/// A city on the map that has no name yet, so it isn't in the saved game.
#[derive(Component)]
pub struct Draft {
    pub ground: Ground,
    /// What the player was looking at when they chose the place.
    pub before: Shot,
}

/// Where the middle of a city would be that is founded at a place, or why it can't be there.
pub fn middle_near(map: &WorldMap, day: &Day, place: Vec2) -> Result<Vec2, String> {
    ground::check(map, place).map_err(|why| match why {
        Obstacle::Edge => "That is off the map.",
        Obstacle::Water => "Cities can only be built on dry land.",
        Obstacle::Mountains => "That is too high in the mountains to build a city.",
    })?;
    day.check_site(ground::region_at(map, place))?;
    let middle = City::middle_near(map, place).ok_or(TOO_TIGHT)?;
    let is_in_the_way =
        |it: &&Building| it.place().distance(middle) < RING.reach + buildings::reach(it.kind);
    if let Some(building) = day.buildings.iter().find(is_in_the_way) {
        return Err(format!("There is {} in the way.", building.kind.one()));
    }
    Ok(ground::rounded(middle))
}

fn what_to_do(day: &Day) -> String {
    let country = day.country().map_or("you", |it| &it.name);
    let settlers = grouped(u64::from(SETTLERS));
    format!(
        "Click on dry land to place it. It starts with {settlers} people, and the region around it \
         will belong to {country}."
    )
}

/// The flag that shows where the city would be. It has no size, and the foot of its pole is there.
#[derive(Component)]
struct Pole;

fn spawn_prompt(founding: Res<Founding>, game: Res<Game>, mut commands: Commands) {
    if founding.step != Some(Step::Site) {
        return;
    }
    if game.day().missing().is_some() {
        spawn_low_card(&mut commands, ForStep, (), |card| {
            spawn_low_title(card, Some(3), "Found your first city");
            spawn_hint(card, what_to_do(game.day()));
        });
    }

    let country = game.day().country();
    let color = country.map_or(CountryColor::numbered(0), |it| it.color);
    let anchor = Node {
        position_type: PositionType::Absolute,
        width: px(0),
        height: px(0),
        ..default()
    };
    let pole = Node {
        position_type: PositionType::Absolute,
        left: px(-1),
        bottom: px(0),
        width: px(2.5),
        height: px(POLE),
        border_radius: BorderRadius::top(px(1)),
        ..default()
    };
    let cloth = Node {
        position_type: PositionType::Absolute,
        left: px(1.5),
        bottom: px(POLE - CLOTH - 2.0),
        ..default()
    };
    commands
        .spawn((
            ForStep,
            Pole,
            anchor,
            Visibility::Hidden,
            GlobalZIndex(-1),
            ZIndex(2),
            Pickable::IGNORE,
        ))
        .with_children(|anchor| {
            anchor.spawn((pole, BackgroundColor(PAPER), Pickable::IGNORE));
            anchor
                .spawn((cloth, Pickable::IGNORE))
                .with_child((small_flag(color, CLOTH), Pickable::IGNORE));
        });
}

fn use_click(
    mut founding: ResMut<Founding>,
    mut clicks: Clicks,
    game: Res<Game>,
    map: Res<WorldMap>,
    mut viewpoint: ResMut<Viewpoint>,
    mut aim: ResMut<Aim>,
    mut commands: Commands,
) {
    if clicks.next(founding.step == Some(Step::Site)).is_none() {
        return;
    }
    let (Some(Ok(place)), Some(country)) = (&aim.place, game.day().country()) else {
        return;
    };
    let place = *place;
    let mut plans = iter::repeat_with(ids::random)
        .take(PLANS)
        .filter_map(|seed| {
            let city = City::new(&map, place, seed, SETTLERS)?;
            Some((seed, city))
        });
    let has_room = |city: &City| {
        let mut buildings = game.day().buildings.iter();
        buildings.all(|it| city.distance(it.place()) > buildings::reach(it.kind))
    };
    let Some((seed, city)) = plans.find(|it| has_room(&it.1)) else {
        aim.place = Some(Err(TOO_TIGHT.into()));
        aim.region = None;
        return;
    };
    let draft = Draft {
        ground: Ground {
            place,
            region: aim.region,
            seed,
        },
        before: viewpoint.shot(),
    };
    viewpoint.fly_to(Shot {
        center: city.middle(),
        height: CLOSE,
    });
    let sign = NameSign {
        name: String::new(),
        color: country.color,
        is_besieged: false,
    };
    commands.spawn((city, draft, sign));
    founding.step = Some(Step::CityName);
    *aim = Aim::default();
}

fn show_pole(
    aim: Res<Aim>,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    pole: Option<Single<(&mut UiTransform, &mut Visibility), With<Pole>>>,
) {
    let Some(pole) = pole else {
        return;
    };
    let (mut transform, mut visibility) = pole.into_inner();
    let Some(Ok(middle)) = aim.place else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    let foot = middle.extend(height_at(&map, middle)).xzy();
    let foot = viewpoint.cursor_at(foot);
    transform.set_if_neq(UiTransform::from_translation(Val2::px(foot.x, foot.y)));
    visibility.set_if_neq(Visibility::Inherited);
}

#[cfg(test)]
mod tests {
    use world_view_bevy::mark::Mark;

    use super::*;
    use crate::{
        aim::tests::shown,
        buildings::tests::building_app,
        data_folder::tests::Folder,
        day::{BuildingKind, tests::founded},
        founding::tests::{app, click_at, day, map, step},
    };

    #[test]
    fn says_why_a_city_cannot_be_somewhere() {
        let (map, mut day) = (map(), founded());
        let at = |day: &Day, x: f32| middle_near(&map, day, Vec2::new(x, 70.0));
        for (x, why) in [(-1.0, "off"), (125.0, "mountains"), (170.0, "dry land")] {
            assert!(at(&day, x).unwrap_err().contains(why));
        }
        let middle = at(&day, 50.123).unwrap();
        assert!(middle.distance(Vec2::new(50.0, 70.0)) < 1.0);
        assert_eq!(ground::rounded(middle), middle);
        // Next to the mountains, it moves aside.
        assert!(at(&day, 99.5).unwrap().x < 98.0);

        // There is only one in each region, and others can't build there at all.
        day.cities[0].region = ground::region_at(&map, Vec2::new(50.0, 70.0));
        assert!(at(&day, 50.0).unwrap_err().contains("Port Aldor"));
        day.found_country("Borduria", CountryColor::ALL[1]).unwrap();
        assert!(at(&day, 50.0).unwrap_err().contains("Aldoria"));
    }

    #[test]
    fn only_a_click_on_dry_land_founds_a_city() {
        let folder = Folder::new("site");
        let mut game = Game::open(&folder.0).unwrap();
        game.change(|day| {
            *day = founded();
            day.cities.clear();
            Ok(())
        })
        .unwrap();
        let mut app = app(&folder);
        for (x, why) in [(170.0, "dry land"), (125.0, "mountains")] {
            click_at(&mut app, Vec2::new(x, 70.0));
            let (hint, ring) = shown(&mut app);
            assert!(hint.contains(why), "{hint}");
            assert_eq!(ring, Some(false));
            assert_eq!(step(&app), Some(Step::Site));
        }
        click_at(&mut app, Vec2::new(50.0, 70.0));
        assert_eq!(step(&app), Some(Step::CityName));
        assert!(app.world().resource::<Mark>().0.is_none());
        assert!(day(&app).cities.is_empty());
        let world = app.world_mut();
        let (city, draft) = world.query::<(&City, &Draft)>().single(world).unwrap();
        // The saved game has everything that it takes to make the same city again.
        let Ground { place, seed, .. } = draft.ground;
        let same = City::new(&map(), place, seed, SETTLERS).unwrap();
        assert_eq!(same.middle(), city.middle());
        assert_eq!(city.population, SETTLERS);
    }

    #[test]
    fn a_city_leaves_room_for_an_oil_well() {
        const KIND: BuildingKind = BuildingKind::OilWell;

        let folder = Folder::new("site-well");
        let mut app = building_app(&folder);
        let well = Vec2::new(75.0, 75.0);
        let mut game = app.world_mut().resource_mut::<Game>();
        let build = |day: &mut Day| day.build(KIND, well, 3.0, 2);
        game.change(build).unwrap();
        app.world_mut().resource_mut::<Founding>().step = Some(Step::Site);
        app.update();
        click_at(&mut app, well + Vec2::new(3.0, 0.0));
        assert_eq!(step(&app), Some(Step::Site));
        let why = app.world().resource::<Aim>().place.clone().unwrap();
        assert!(why.unwrap_err().contains("an oil well"));

        click_at(&mut app, well + Vec2::new(8.0, 0.0));
        assert_eq!(step(&app), Some(Step::CityName));
        let world = app.world_mut();
        let mut drafts = world.query_filtered::<&City, With<Draft>>();
        let city = drafts.single(world).unwrap();
        assert!(city.distance(well) > buildings::reach(KIND));
    }
}
