//! The sawmills of the saved game on the map, and building more of them. There can be one in each
//! region with woods. Everybody can build it, but it belongs to whoever owns the region, so it has
//! the color of their country.
//!
//! A new one is small, but it needs as much ground as a large one, because it can become one.
//! `sawmill_dialog.rs` is for that.

use std::{
    collections::HashSet,
    f32::consts::{PI, TAU},
};

use bevy::{ecs::system::SystemParam, prelude::*};
use world_view_bevy::{
    Step as Phase,
    cities::City,
    controls::Clicks,
    map::{MapOpened, Mineral, WorldMap},
    models::{MakesRoom, Model, TeamColor},
    region::RegionId,
    roads::{Bridge, Footprint, Road, RoadPlans},
    sight::height_at,
};

use crate::{
    aim::{Aim, Aiming, Ring},
    day::{Day, MillSize, Sawmill},
    founding::{ForStep, Founding, Step},
    game::Game,
    ground::{self, Obstacle},
    ids::{self, SawmillId},
    supply,
    towns::NameSign,
};

/// How far the largest one reaches from its middle, in map pixels.
pub const REACH: f32 = 1.9;

/// The ring around the place for a new one.
pub const RING: Ring = Ring {
    reach: REACH,
    smallest: 9.0,
};

/// How far it has to be from roads and from where they can meet, in map pixels.
const ROADSIDE: f32 = 0.5;
const CROSSROADS: f32 = 1.0;

/// How much higher the ground below it can be on one side than on the other, in map pixels.
const STEEPEST: f32 = 1.2;

/// How far it can be turned away from where the player usually looks from, as an angle.
const TURN: f32 = 0.6;

/// The color of those that belong to nobody.
const NOBODY: Color = Color::srgb(0.78, 0.75, 0.68);

pub struct SawmillsPlugin;

impl Plugin for SawmillsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Woods>()
            .add_observer(find_woods)
            .add_systems(
                Update,
                (
                    spawn_preview
                        .run_if(resource_changed::<Founding>)
                        .in_set(Aiming::Ask),
                    use_click.in_set(Aiming::Click),
                    show_preview.in_set(Aiming::Show),
                    show_mills
                        .run_if(resource_exists_and_changed::<Game>)
                        .run_if(resource_exists::<WorldMap>)
                        // The one that was built just now is there already.
                        .after(Aiming::Show)
                        .before(Phase::Draw),
                ),
            );
    }
}

/// Marks a sawmill on the map that is in the saved game.
#[derive(Component)]
pub struct Mill(pub SawmillId);

/// The one at the cursor.
#[derive(Component)]
struct Preview;

/// The regions with woods in them.
#[derive(Resource, Default)]
pub struct Woods(HashSet<u16>);

fn find_woods(_: On<MapOpened>, map: Res<WorldMap>, mut woods: ResMut<Woods>) {
    woods.0 = ground::wooded_regions(&map);
}

/// The model for a sawmill of this size.
fn model_name(size: MillSize) -> &'static str {
    match size {
        MillSize::Small => "small_sawmill",
        MillSize::Medium => "medium_sawmill",
        MillSize::Large => "large_sawmill",
    }
}

fn model_of(mill: &Sawmill) -> Model {
    Model {
        name: model_name(mill.size).into(),
        place: mill.place(),
        heading: mill.heading,
        size: 1.0,
        lift: 0.0,
    }
}

/// The color of whoever owns a region.
fn color_in(day: &Day, region: Option<u16>) -> TeamColor {
    let owner = region.and_then(|it| day.owner_of(it));
    TeamColor(owner.map_or(NOBODY, |it| it.color.into()))
}

/// The ground that a sawmill at a place needs, even while it isn't that large yet.
fn footprint(center: Vec2) -> Footprint {
    Footprint {
        center,
        reach: REACH,
    }
}

/// Puts everything on the map that isn't there yet, and takes away what is different by now. A
/// model keeps its size and its color, so another one takes its place.
fn show_mills(
    game: Res<Game>,
    mills: Query<(Entity, &Mill, &Model, &TeamColor)>,
    mut commands: Commands,
) {
    let day = game.day();
    let mut there = Vec::new();
    for (entity, Mill(id), model, color) in &mills {
        let is_same = day.sawmill(*id).is_some_and(|mill| {
            *model == model_of(mill) && *color == color_in(day, Some(mill.region))
        });
        match is_same {
            true => there.push(*id),
            false => commands.entity(entity).despawn(),
        }
    }
    for mill in day.sawmills.iter().filter(|it| !there.contains(&it.id)) {
        commands.spawn((
            Mill(mill.id),
            model_of(mill),
            color_in(day, Some(mill.region)),
            footprint(mill.place()),
            MakesRoom,
        ));
    }
}

/// What else there is on the map that a sawmill can't be on.
#[derive(SystemParam)]
pub struct Surroundings<'w, 's> {
    woods: Res<'w, Woods>,
    plans: Res<'w, RoadPlans>,
    cities: Query<'w, 's, (&'static City, &'static NameSign)>,
    roads: Query<'w, 's, &'static Road>,
    bridges: Query<'w, 's, &'static Bridge>,
}

impl Surroundings<'_, '_> {
    /// Says what is in the way at a place, if there is anything.
    fn check(&self, region: u16, place: Vec2) -> Result<(), String> {
        // The city needs its ground some day, and it can't grow anywhere else.
        let is_in = |city: &City| city.distance_when_grown(place) < REACH;
        if let Some((_, sign)) = self.cities.iter().find(|it| is_in(it.0)) {
            return Err(format!("{} needs this ground to grow.", sign.name));
        }
        let is_on = |road: &Road| {
            let distance = self.plans.distance(road.segment, place);
            distance.is_some_and(|it| it < REACH + ROADSIDE)
        };
        if self.roads.iter().any(is_on) {
            return Err("There is a road in the way.".into());
        }
        let is_close = |it: Vec2| it.distance(place) < REACH + CROSSROADS;
        let mut ends = self.bridges.iter().flat_map(|it| it.crossing.ends());
        if ends.any(is_close) {
            return Err("There is a bridge in the way.".into());
        }
        // Otherwise, there could never be a road there.
        let joints = RegionId::from_raw(region).map_or(Vec::new(), |it| self.plans.joints(it));
        let mut joints = joints.into_iter().filter_map(|it| self.plans.place(it));
        if joints.any(is_close) {
            return Err("The roads of this region meet here.".into());
        }
        Ok(())
    }
}

/// Where a new sawmill would stand, or why it can't be there.
pub fn spot_at(
    map: &WorldMap,
    day: &Day,
    surroundings: &Surroundings,
    place: Vec2,
) -> Result<Vec2, String> {
    ground::check(map, place).map_err(|why| match why {
        Obstacle::Edge => "That is off the map.",
        Obstacle::Water => "Sawmills can only be built on dry land.",
        Obstacle::Mountains => "That is too high in the mountains for a sawmill.",
    })?;
    let region = ground::region_at(map, place);
    let region = region.ok_or("Sawmills need a map with regions.")?;
    day.check_sawmill(region)?;
    if !surroundings.woods.0.contains(&region) {
        return Err("There are no woods in this region.".into());
    }
    check_ground(map, place)?;
    let mut others = day.sawmills.iter();
    if others.any(|it| it.place().distance(place) < 2.0 * REACH) {
        return Err("There is another sawmill in the way.".into());
    }
    surroundings.check(region, place)?;
    Ok(ground::rounded(place))
}

/// Whether the ground is good enough everywhere below a sawmill.
fn check_ground(map: &WorldMap, place: Vec2) -> Result<(), String> {
    const PLACES: usize = 8;
    let around = (0..PLACES).map(|number| {
        let direction = Vec2::from_angle(TAU * number as f32 / PLACES as f32);
        place + REACH * direction
    });
    if around.clone().any(|it| ground::check(map, it).is_err()) {
        return Err("There isn't enough room for a sawmill.".into());
    }
    let heights = around.map(|it| height_at(map, it));
    let lowest = heights.clone().fold(f32::INFINITY, f32::min);
    if heights.fold(lowest, f32::max) - lowest > STEEPEST {
        return Err("The ground is too steep for a sawmill.".into());
    }
    let mut deposits = map.deposits();
    let deposit = deposits.find(|it| it.center().distance(place) < it.amount.reach() + REACH);
    if let Some(deposit) = deposit {
        let what = match deposit.mineral {
            Mineral::Stone => "stone",
            Mineral::Iron => "iron",
            Mineral::Oil => "oil",
            Mineral::Sulphur => "sulphur",
        };
        return Err(format!("There is {what} in the ground here."));
    }
    Ok(())
}

/// Says whose a sawmill at a place would be, unless it would be the player's, and otherwise whether
/// it would be offline.
pub fn owner_note(map: &WorldMap, day: &Day, place: Vec2) -> Option<String> {
    let region = ground::region_at(map, place)?;
    match day.owner_of(region) {
        Some(owner) if Some(owner.id) == day.player => {
            let why = supply::check(day, region).err()?;
            Some(format!("It will be offline. {why}"))
        }
        Some(owner) => Some(format!("It will belong to {}.", owner.name)),
        None => Some("Nobody owns this region yet.".into()),
    }
}

fn spawn_preview(founding: Res<Founding>, mut commands: Commands) {
    if founding.step != Some(Step::Sawmill) {
        return;
    }
    // Not all of them face the same way.
    let turn = TURN * (2.0 * ids::random() as f32 / u32::MAX as f32 - 1.0);
    let model = Model {
        name: model_name(MillSize::Small).into(),
        place: Vec2::ZERO,
        heading: ((PI + turn) * 100.0).round() / 100.0,
        size: 1.0,
        lift: 0.0,
    };
    commands.spawn(preview(model, TeamColor(NOBODY), Visibility::Hidden));
}

/// The trees make room for it, because nobody could see it between them.
fn preview(model: Model, color: TeamColor, visibility: Visibility) -> impl Bundle {
    (ForStep, Preview, MakesRoom, model, color, visibility)
}

fn use_click(
    mut founding: ResMut<Founding>,
    mut clicks: Clicks,
    mut game: ResMut<Game>,
    map: Res<WorldMap>,
    mut aim: ResMut<Aim>,
    previews: Query<(Entity, &Model), With<Preview>>,
    mut commands: Commands,
) {
    let is_wanted = founding.step == Some(Step::Sawmill);
    if clicks.next(is_wanted).is_none() {
        return;
    }
    let (Some(Ok(place)), Ok((preview, model))) = (aim.place.clone(), previews.single()) else {
        return;
    };
    let Some(region) = ground::region_at(&map, place) else {
        return;
    };
    match game.change(|day| day.build_sawmill(place, model.heading, region)) {
        Ok(id) => {
            // From now on, this model is the sawmill.
            commands
                .entity(preview)
                .remove::<(ForStep, Preview)>()
                .insert((Mill(id), footprint(place), Visibility::Inherited));
            founding.step = Step::after(game.day());
            *aim = Aim::default();
        }
        Err(why) => aim.place = Some(Err(why)),
    }
}

fn show_preview(
    aim: Res<Aim>,
    game: Res<Game>,
    map: Res<WorldMap>,
    mut previews: Query<(Entity, &mut Model, &TeamColor, &mut Visibility), With<Preview>>,
    mut commands: Commands,
) {
    for (entity, mut model, color, mut visibility) in &mut previews {
        let Some(Ok(place)) = aim.place else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        if model.place != place {
            model.place = place;
        }
        let wanted = color_in(game.day(), ground::region_at(&map, place));
        if *color == wanted {
            visibility.set_if_neq(Visibility::Inherited);
        } else {
            // It keeps the color that it begins with.
            commands.entity(entity).despawn();
            commands.spawn(preview(model.clone(), wanted, Visibility::Inherited));
        }
    }
}

#[cfg(test)]
pub mod tests {
    use std::sync::Arc;

    use world_view_bevy::{
        map::{Amount, Cover, Deposit, Landform, Relief},
        region::{RegionKind, RegionMap},
        roads::{RoadKind, Segment},
    };

    use super::*;
    use crate::{
        colors::CountryColor,
        data_folder::tests::Folder,
        founding::tests::{SIZE, app_on, click_at, day, move_to, press_on_map, step},
        game::tests::founded_game,
    };

    /// Four regions side by side. The first two have woods in the south, and the third one has a
    /// few trees. In the fourth one, the land rises to the east, and there are mountains in the
    /// north. There is iron in the first region.
    pub fn wooded_map() -> WorldMap {
        let mut map = WorldMap::new(SIZE.x, SIZE.y);
        let pixels = SIZE.element_product() as usize;
        let at = |index: usize| (index % SIZE.x as usize, index / SIZE.x as usize);
        let is_wooded = |index: usize| match at(index) {
            (0..100, y) => y >= 60,
            (x, y) => x == 120 && y < 3,
        };
        let mut relief = Relief {
            cover: Cover {
                woods: (0..pixels).map(is_wooded).collect(),
                ..Cover::mild(pixels)
            },
            ..Relief::flat(pixels)
        };
        for index in 0..pixels {
            let (x, y) = at(index);
            if x >= 150 && y < 20 {
                relief.landforms[index] = Landform::Mountains;
            }
            relief.elevations[index] += 40 * x.saturating_sub(160) as i16;
        }
        map.set_land(vec![true; pixels], relief);
        let regions = (0..pixels).map(|index| region(1 + at(index).0 / 50));
        map.set_regions(Arc::new(RegionMap::new(regions.collect())));
        map.set_deposits(vec![Deposit {
            mineral: Mineral::Iron,
            amount: Amount::Small,
            x: 10,
            y: 130,
        }]);
        map
    }

    fn region(number: usize) -> RegionId {
        RegionId::new(RegionKind::Land, number)
    }

    /// The first region belongs to Aldoria, which has a city there. The player leads another
    /// country that has nothing yet.
    pub fn mill_app(folder: &Folder) -> App {
        let mut game = founded_game(folder);
        game.change(|day| {
            let city = &mut day.cities[0];
            (city.x, city.y, city.population) = (25.0, 30.0, 300);
            day.found_country("Borduria", CountryColor::numbered(0))
        })
        .unwrap();
        app_on(folder, wooded_map)
    }

    fn begin(app: &mut App) {
        app.world_mut().resource_mut::<Founding>().step = Some(Step::Sawmill);
        app.update();
    }

    /// The models of sawmills on the map, and whether they are only for choosing a place.
    fn models(app: &mut App) -> Vec<(Model, Color, bool)> {
        let world = app.world_mut();
        type Any = Or<(With<Mill>, With<Preview>)>;
        let mut models = world.query_filtered::<(&Model, &TeamColor, Has<Preview>), Any>();
        let models = models.iter(world);
        models.map(|it| (it.0.clone(), it.1.0, it.2)).collect()
    }

    #[test]
    fn says_why_a_sawmill_cannot_be_somewhere() {
        let folder = Folder::new("mill-spots");
        let mut app = mill_app(&folder);
        let segment = Segment::to_edge(region(2), region(3));
        let road = Road::new(segment, RoadKind::Paved);
        app.world_mut().spawn(road);
        let mut plans = app.world_mut().resource_mut::<RoadPlans>();
        plans.measure(segment).unwrap();
        let crossroads = plans.place(segment.ends()[1]).unwrap();
        begin(&mut app);
        let mut why = |place: Vec2| {
            move_to(&mut app, place);
            let aim = app.world().resource::<Aim>();
            match aim.place.clone().unwrap() {
                Ok(spot) => format!("fine {}", spot.distance(place) < 0.1),
                Err(why) => why,
            }
        };
        let expected = [
            ([30.0, 100.0], "fine true"),
            // The woods only have to be somewhere in the region.
            ([80.0, 20.0], "fine true"),
            ([25.0, 33.0], "Port Aldor needs"),
            ([13.0, 129.0], "iron"),
            ([1.0, 100.0], "enough room"),
            ([120.0, 100.0], "no woods"),
            ([170.0, 100.0], "no woods"),
            ([155.0, 10.0], "mountains"),
        ];
        for (place, expected) in expected {
            let why = why(place.into());
            assert!(why.contains(expected), "{place:?}: {why}");
        }
        // It would be in the way of roads that are there already, and of all others.
        let on_road = why(crossroads - Vec2::new(8.0, 0.0));
        assert!(on_road.contains("a road in the way"), "{on_road}");

        let map = wooded_map();
        assert_eq!(check_ground(&map, Vec2::new(120.0, 100.0)), Ok(()));
        let slope = check_ground(&map, Vec2::new(175.0, 100.0)).unwrap_err();
        assert!(slope.contains("steep"));
    }

    #[test]
    fn a_click_builds_one_that_belongs_to_the_region() {
        let folder = Folder::new("mill-click");
        let mut app = mill_app(&folder);
        let [blue, red] = [5, 0].map(|it| Color::from(CountryColor::numbered(it)));
        begin(&mut app);
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!((step(&app), models(&mut app)), (None, vec![]));

        // Nothing happens where it can't be.
        begin(&mut app);
        click_at(&mut app, Vec2::new(120.0, 100.0));
        assert_eq!(step(&app), Some(Step::Sawmill));
        assert!(day(&app).sawmills.is_empty());

        // The player leads Borduria, but this is Aldoria's region.
        let place = Vec2::new(30.0, 100.0);
        move_to(&mut app, place);
        app.update();
        let shown = models(&mut app);
        assert_eq!(shown.len(), 1);
        assert_eq!((shown[0].1, shown[0].2), (blue, true));
        let note = app.world().resource::<Aim>().note.clone();
        assert_eq!(note.unwrap(), "It will belong to Aldoria.");
        click_at(&mut app, place);
        assert_eq!(step(&app), None);
        let mill = day(&app).sawmills[0];
        assert!(mill.place().distance(place) < 0.1);
        assert_eq!((mill.size, mill.region), (MillSize::Small, region(1).raw()));
        assert_eq!(models(&mut app), [(model_of(&mill), blue, false)]);
        assert_eq!(shown[0].0, model_of(&mill));

        // There is only one in each region. The next one is nobody's.
        begin(&mut app);
        click_at(&mut app, Vec2::new(30.0, 70.0));
        assert_eq!(day(&app).sawmills.len(), 1);
        click_at(&mut app, Vec2::new(70.0, 90.0));
        let colors: Vec<_> = models(&mut app).into_iter().map(|it| it.1).collect();
        assert_eq!(colors.len(), 2);
        assert!(colors.contains(&blue) && colors.contains(&NOBODY));

        // They always have the color of whoever owns the region now, and the size that they have.
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            let borduria = day.player.unwrap();
            day.assign_city(day.cities[0].id, borduria)?;
            day.upgrade_sawmill(mill.id)
        })
        .unwrap();
        app.update();
        let shown = models(&mut app);
        let upgraded = shown.iter().find(|it| it.0.place == mill.place());
        let (model, color, _) = upgraded.unwrap();
        assert_eq!(model.name, "medium_sawmill");
        assert_eq!((shown.len(), *color), (2, red));

        // They are all there the next time.
        let saved = day(&app).clone();
        let mut app = app_on(&folder, wooded_map);
        assert_eq!(*day(&app), saved);
        assert_eq!(models(&mut app).len(), 2);
    }
}
