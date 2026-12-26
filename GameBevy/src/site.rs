//! Choosing the place of the first city on the map. A flag at the cursor shows where it would be,
//! and a click puts the city there. It is only a draft until it has a name.

use bevy::prelude::*;
use world_view_bevy::{
    Step as Phase,
    camera::{Shot, Viewpoint},
    cities::City,
    controls::{Clicks, Pointer},
    map::{Landform, SHORE, WorldMap},
    mark::{Mark, Marked, Shape},
    region::RegionKind,
    sight::height_at,
    widgets::{MUTED, PAPER, WARNING, text},
};

use crate::{
    cards::{spawn_low_card, spawn_low_title},
    colors::CountryColor,
    day::{Day, Ground, SETTLERS},
    flag::small_flag,
    founding::{ForStep, Founding, Step},
    game::{Game, region_at},
    ids,
    towns::NameSign,
};

/// How large the ring is where a city can be, and where it can't, in map pixels. From far away, it
/// is larger than that, so that it always has at least this size in window pixels.
const RING: f32 = 3.0;
const SMALL_RING: f32 = 1.2;
const SMALLEST: f32 = 7.0;

/// The colors of the ring.
const GOOD: [u8; 4] = [126, 200, 134, 255];
const BAD: [u8; 4] = [237, 128, 107, 255];

/// How much of the map is in view around a new city, from the upper to the lower edge of the
/// window, in map pixels.
const CLOSE: f32 = 18.0;

/// How high the pole of the flag at the cursor is, and its cloth, in window pixels.
const POLE: f32 = 46.0;
const CLOTH: f32 = 21.0;

/// Why a city can't be somewhere.
const TOO_FAR: &str = "That is off the map.";
const TOO_WET: &str = "Cities can only be built on dry land.";
const TOO_HIGH: &str = "That is too high in the mountains to build a city.";
const TOO_TIGHT: &str = "There isn't enough room for a city.";

pub struct SitePlugin;

impl Plugin for SitePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Aim>().add_systems(
            Update,
            (
                spawn_prompt.run_if(resource_changed::<Founding>),
                take_aim,
                use_click,
                show_aim,
            )
                .chain()
                .after(Phase::Navigate)
                .before(Phase::Draw)
                .run_if(resource_exists::<Game>)
                .run_if(resource_exists::<Viewpoint>)
                .run_if(resource_exists::<WorldMap>),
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

/// Where the next click would put the city.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    /// The map position under the cursor. There is none if the cursor isn't on the map.
    cursor: Option<Vec2>,
    /// The middle of the city, or why it can't be there.
    middle: Option<Result<Vec2, &'static str>>,
    /// The region that the city would be in.
    pub region: Option<u16>,
}

impl Aim {
    fn at(cursor: Option<Vec2>, map: &WorldMap) -> Self {
        let middle = cursor.map(|place| middle_near(map, place));
        let place = middle.and_then(Result::ok);
        Self {
            cursor,
            middle,
            region: place.and_then(|it| region_at(map, it)),
        }
    }
}

/// Where the middle of a city would be that is founded at a place.
fn middle_near(map: &WorldMap, place: Vec2) -> Result<Vec2, &'static str> {
    if !Rect::from_corners(Vec2::ZERO, map.size()).contains(place) {
        return Err(TOO_FAR);
    }
    let pixel = place.as_uvec2().min(map.area().max - 1);
    let index = map.index(pixel.x, pixel.y);
    if !map.is_land(index) || map.fresh_at(index) >= SHORE {
        return Err(TOO_WET);
    }
    let kind = map.region_at(index).map(|it| it.kind());
    if map.landform(index) == Landform::Mountains || kind == Some(RegionKind::Mountains) {
        return Err(TOO_HIGH);
    }
    let middle = City::middle_near(map, place).ok_or(TOO_TIGHT)?;
    // More digits would only make the saved game hard to read.
    Ok((middle * 100.0).round() / 100.0)
}

/// What to do, or what is wrong with the place under the cursor.
#[derive(Component)]
struct Hint;

fn hint(day: &Day) -> String {
    let country = day.country().map_or("you", |it| &it.name);
    format!(
        "Click on dry land to place it. It starts with {SETTLERS} people, and the region around it \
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
    let below = Node {
        margin: UiRect::top(px(4)),
        ..default()
    };
    spawn_low_card(&mut commands, ForStep, (), |card| {
        spawn_low_title(card, 3, "Found your first city");
        card.spawn((Hint, text(hint(game.day()), 14.0, MUTED), below));
    });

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

fn take_aim(
    founding: Res<Founding>,
    pointer: Pointer,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    mut aim: ResMut<Aim>,
) {
    let is_wanted = founding.step == Some(Step::Site) && pointer.is_on_map();
    let place = is_wanted.then(|| pointer.place(&viewpoint, &map)).flatten();
    let cursor = place.map(Vec3::xz);
    // This takes a moment, so it only happens when the cursor has moved.
    if aim.cursor != cursor {
        *aim = Aim::at(cursor, &map);
    }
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
    let (Some(Ok(place)), Some(country)) = (aim.middle, game.day().country()) else {
        return;
    };
    let seed = ids::random();
    let Some(city) = City::new(&map, place, seed, SETTLERS) else {
        aim.middle = Some(Err(TOO_TIGHT));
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
    };
    commands.spawn((city, draft, sign));
    founding.step = Some(Step::CityName);
}

fn show_aim(
    founding: Res<Founding>,
    game: Res<Game>,
    aim: Res<Aim>,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    mut mark: ResMut<Mark>,
    hint: Option<Single<(&mut Text, &mut TextColor), With<Hint>>>,
    pole: Option<Single<(&mut UiTransform, &mut Visibility), With<Pole>>>,
) {
    let aim = match founding.step {
        Some(Step::Site) => *aim,
        _ => Aim::default(),
    };
    let ring = |center: Vec2, reach: f32, color: [u8; 4]| Marked {
        center,
        reach: reach.max(SMALLEST / viewpoint.scale()),
        shape: Shape::Round,
        color: Some(color),
    };
    mark.set_if_neq(Mark(match (aim.middle, aim.cursor) {
        (Some(Ok(middle)), _) => Some(ring(middle, RING, GOOD)),
        (Some(Err(why)), Some(place)) if why != TOO_FAR => Some(ring(place, SMALL_RING, BAD)),
        _ => None,
    }));

    if let Some(hint) = hint {
        let (mut words, mut color) = hint.into_inner();
        let (content, wanted) = match aim.middle {
            Some(Err(why)) => (why.into(), WARNING),
            _ => (self::hint(game.day()), MUTED),
        };
        words.set_if_neq(Text(content));
        color.set_if_neq(TextColor(wanted));
    }

    if let Some(pole) = pole {
        let (mut transform, mut visibility) = pole.into_inner();
        let Some(Ok(middle)) = aim.middle else {
            visibility.set_if_neq(Visibility::Hidden);
            return;
        };
        let foot = middle.extend(height_at(&map, middle)).xzy();
        let foot = viewpoint.cursor_at(foot);
        transform.set_if_neq(UiTransform::from_translation(Val2::px(foot.x, foot.y)));
        visibility.set_if_neq(Visibility::Inherited);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data_folder::tests::Folder,
        day::tests::founded,
        founding::tests::{app, click_at, day, map, step},
    };

    #[test]
    fn says_why_a_city_cannot_be_somewhere() {
        let map = map();
        let at = |x: f32| middle_near(&map, Vec2::new(x, 70.0));
        assert_eq!(at(-1.0), Err(TOO_FAR));
        assert_eq!(at(125.0), Err(TOO_HIGH));
        assert_eq!(at(170.0), Err(TOO_WET));
        let middle = at(50.123).unwrap();
        assert!(middle.distance(Vec2::new(50.0, 70.0)) < 1.0);
        assert_eq!((middle * 100.0).round() / 100.0, middle);
        // Next to the mountains, it moves aside.
        assert!(at(99.5).unwrap().x < 98.0);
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
        let hint = |app: &mut App| {
            let world = app.world_mut();
            let mut hints = world.query_filtered::<&Text, With<Hint>>();
            hints.single(world).unwrap().0.clone()
        };
        for (x, why) in [(170.0, TOO_WET), (125.0, TOO_HIGH)] {
            click_at(&mut app, Vec2::new(x, 70.0));
            assert_eq!(hint(&mut app), why);
            assert_eq!(app.world().resource::<Mark>().0.unwrap().color, Some(BAD));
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
}
