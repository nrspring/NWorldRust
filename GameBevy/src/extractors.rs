//! The buildings that take resources from the land, and building more of them. There can be one of
//! each kind in a region. Everybody can build it, but it belongs to whoever owns the region, so it
//! has the color of their country.
//!
//! A sawmill can be anywhere in a region with woods. The others stand on a deposit of what they
//! take from the ground, and it is enough to point at the deposit or its marker to find a place
//! there.
//!
//! A new one is small, but it needs as much ground as a large one, because it can become one.
//! `extractor_dialog.rs` is for that.

use std::{
    collections::HashSet,
    f32::consts::{PI, TAU},
};

use bevy::{ecs::system::SystemParam, prelude::*};
use world_view_bevy::{
    Step as Phase,
    camera::Viewpoint,
    cities::City,
    controls::Clicks,
    map::{Deposit, MapOpened, Mineral, WorldMap},
    markers::Markers,
    models::{MakesRoom, Model, TeamColor},
    region::RegionId,
    roads::{Bridge, Footprint, Road, RoadPlans},
    sight::height_at,
};

use crate::{
    aim::{Aim, Aiming, Ring},
    day::{Day, Extractor, ExtractorKind, ExtractorSize},
    founding::{ForStep, Founding, Step},
    game::Game,
    ground::{self, Obstacle},
    ids::{self, ExtractorId},
    supply,
    towns::NameSign,
};

/// How close to a deposit or its marker the cursor has to be, in window pixels.
const EASY: f32 = 12.0;

/// How far the places on a deposit are from each other that a new one could have, in map pixels.
const STEP: f32 = 0.75;

/// How far it has to be from roads and from where they can meet, in map pixels.
const ROADSIDE: f32 = 0.5;
const CROSSROADS: f32 = 1.0;

/// How much higher the ground below it can be on one side than on the other, in map pixels. Those
/// that dig can also do that in a hillside.
const STEEPEST: f32 = 1.2;
const STEEPEST_TO_DIG: f32 = 2.0;

/// How far it can be turned away from where the player usually looks from, as an angle.
const TURN: f32 = 0.6;

/// The color of those that belong to nobody.
const NOBODY: Color = Color::srgb(0.78, 0.75, 0.68);

/// How far the largest one of a kind reaches from its middle, in map pixels.
pub fn reach(kind: ExtractorKind) -> f32 {
    match kind {
        ExtractorKind::Sawmill => 1.9,
        ExtractorKind::Quarry => 2.0,
        ExtractorKind::IronMine | ExtractorKind::SulphurMine => 2.3,
        ExtractorKind::OilWell => 1.8,
    }
}

/// The ring around the place for a new one.
pub fn ring(kind: ExtractorKind) -> Ring {
    Ring {
        reach: reach(kind),
        smallest: 9.0,
    }
}

pub struct ExtractorsPlugin;

impl Plugin for ExtractorsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Woods>()
            .init_resource::<Markers>()
            .add_observer(find_woods)
            .add_systems(
                Update,
                (
                    spawn_preview
                        .run_if(resource_changed::<Founding>)
                        .in_set(Aiming::Ask),
                    use_click.in_set(Aiming::Click),
                    show_preview.in_set(Aiming::Show),
                    (show_works, find_deposits_in_use)
                        .run_if(resource_exists_and_changed::<Game>)
                        .run_if(resource_exists::<WorldMap>)
                        // The one that was built just now is there already.
                        .after(Aiming::Show)
                        .before(Phase::Draw),
                ),
            );
    }
}

/// Marks one on the map that is in the saved game.
#[derive(Component)]
pub struct Industry(pub ExtractorId);

/// The one at the cursor.
#[derive(Component)]
struct Preview;

/// The regions with woods in them.
#[derive(Resource, Default)]
pub struct Woods(HashSet<u16>);

fn find_woods(_: On<MapOpened>, map: Res<WorldMap>, mut woods: ResMut<Woods>) {
    woods.0 = ground::wooded_regions(&map);
}

/// The model for one of this kind and size.
fn model_name(kind: ExtractorKind, size: ExtractorSize) -> String {
    let kind = match kind {
        ExtractorKind::Sawmill => "sawmill",
        ExtractorKind::Quarry => "quarry",
        ExtractorKind::IronMine => "iron_mine",
        ExtractorKind::SulphurMine => "sulphur_mine",
        ExtractorKind::OilWell => "oil_well",
    };
    let size = match size {
        ExtractorSize::Small => "small",
        ExtractorSize::Medium => "medium",
        ExtractorSize::Large => "large",
    };
    format!("{size}_{kind}")
}

fn model_of(extractor: &Extractor) -> Model {
    Model {
        name: model_name(extractor.kind, extractor.size),
        place: extractor.place(),
        heading: extractor.heading,
        size: 1.0,
        lift: 0.0,
    }
}

/// The color of whoever owns a region.
fn color_in(day: &Day, region: Option<u16>) -> TeamColor {
    let owner = region.and_then(|it| day.owner_of(it));
    TeamColor(owner.map_or(NOBODY, |it| it.color.into()))
}

/// The ground that one at a place needs, even while it isn't that large yet.
fn footprint(kind: ExtractorKind, center: Vec2) -> Footprint {
    Footprint {
        center,
        reach: reach(kind),
    }
}

/// Puts everything on the map that isn't there yet, and takes away what is different by now. A
/// model keeps its size and its color, so another one takes its place.
fn show_works(
    game: Res<Game>,
    works: Query<(Entity, &Industry, &Model, &TeamColor)>,
    mut commands: Commands,
) {
    let day = game.day();
    let mut there = Vec::new();
    for (entity, Industry(id), model, color) in &works {
        let is_same = day
            .extractor(*id)
            .is_some_and(|it| *model == model_of(it) && *color == color_in(day, Some(it.region)));
        match is_same {
            true => there.push(*id),
            false => commands.entity(entity).despawn(),
        }
    }
    let missing = day.extractors.iter().filter(|it| !there.contains(&it.id));
    for extractor in missing {
        commands.spawn((
            Industry(extractor.id),
            model_of(extractor),
            color_in(day, Some(extractor.region)),
            footprint(extractor.kind, extractor.place()),
            MakesRoom,
        ));
    }
}

/// From close by, a building says well enough what is in the ground there, so there is no need for
/// a marker.
fn find_deposits_in_use(game: Res<Game>, map: Res<WorldMap>, mut markers: ResMut<Markers>) {
    let extractors = &game.day().extractors;
    let is_used = |it: &&Deposit| extractors.iter().any(|extractor| stands_on(extractor, it));
    let in_use: Vec<_> = map.deposits().filter(is_used).copied().collect();
    if markers.in_use != in_use {
        markers.in_use = in_use;
    }
}

/// What else there is on the map that these buildings can't be on, or that they need.
#[derive(SystemParam)]
pub struct Surroundings<'w, 's> {
    woods: Res<'w, Woods>,
    markers: Res<'w, Markers>,
    plans: Res<'w, RoadPlans>,
    cities: Query<'w, 's, (&'static City, &'static NameSign)>,
    roads: Query<'w, 's, &'static Road>,
    bridges: Query<'w, 's, &'static Bridge>,
}

impl Surroundings<'_, '_> {
    /// The deposit that the player means with a kind of building: the closest one with something
    /// for it, if the cursor is on that, on its marker, or at least almost there. `place` is what
    /// the cursor is on.
    pub fn deposit_at(
        &self,
        kind: ExtractorKind,
        cursor: Vec2,
        place: Vec3,
        viewpoint: &Viewpoint,
        map: &WorldMap,
    ) -> Option<Deposit> {
        let mineral = kind.mineral()?;
        let scale = viewpoint.scale_at(place);
        let on_ground = map.deposits().map(|it| {
            let distance = it.center().distance(place.xz()) - it.amount.reach();
            (*it, distance.max(0.0) * scale)
        });
        let discs = self.markers.discs(viewpoint, map).into_iter();
        let on_markers = discs.map(|(it, disc)| (it, disc.distance(cursor)));
        on_ground
            .chain(on_markers)
            .filter(|(it, distance)| it.mineral == mineral && *distance < EASY)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(it, _)| it)
    }

    /// Says what is in the way at a place, if there is anything.
    fn check(&self, region: u16, place: Vec2, reach: f32) -> Result<(), String> {
        // The city needs its ground some day, and it can't grow anywhere else.
        let is_in = |city: &City| city.distance_when_grown(place) < reach;
        if let Some((_, sign)) = self.cities.iter().find(|it| is_in(it.0)) {
            return Err(format!("{} needs this ground to grow.", sign.name));
        }
        let is_on = |road: &Road| {
            let distance = self.plans.distance(road.segment, place);
            distance.is_some_and(|it| it < reach + ROADSIDE)
        };
        if self.roads.iter().any(is_on) {
            return Err("There is a road in the way.".into());
        }
        let is_close = |it: Vec2| it.distance(place) < reach + CROSSROADS;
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

/// Where a new one would stand, or why there can't be any. The player points at a place, and maybe
/// at a deposit that is something for it.
pub fn spot_at(
    map: &WorldMap,
    day: &Day,
    surroundings: &Surroundings,
    kind: ExtractorKind,
    place: Vec2,
    deposit: Option<Deposit>,
) -> Result<Vec2, String> {
    let check = |place: Vec2| {
        let place = ground::rounded(place);
        check_spot(map, day, surroundings, kind, place).map(|()| place)
    };
    let Some(mineral) = kind.mineral() else {
        return check(place);
    };
    let Some(deposit) = deposit else {
        let what = name_of(mineral);
        return Err(match map.deposits().any(|it| it.mineral == mineral) {
            true => format!("There is no {what} in the ground here."),
            false => format!("There is no {what} on this map."),
        });
    };
    // As close to the cursor as possible.
    let (center, reach) = (deposit.center(), deposit.amount.reach());
    let closest = center + (place - center).clamp_length_max(reach);
    check(closest).or_else(|why| {
        let count = (reach / STEP) as i32;
        let steps = (-count..=count).flat_map(|y| (-count..=count).map(move |x| IVec2::new(x, y)));
        let steps = steps.map(|it| STEP * it.as_vec2());
        let mut spots: Vec<Vec2> = steps
            .filter(|it| it.length() <= reach)
            .map(|it| center + it)
            .collect();
        spots.sort_by(|a, b| a.distance(closest).total_cmp(&b.distance(closest)));
        spots.into_iter().find_map(|it| check(it).ok()).ok_or(why)
    })
}

/// Says why there can't be a new one right there. It doesn't find out whether it is on a deposit.
fn check_spot(
    map: &WorldMap,
    day: &Day,
    surroundings: &Surroundings,
    kind: ExtractorKind,
    place: Vec2,
) -> Result<(), String> {
    ground::check(map, place).map_err(|why| match why {
        Obstacle::Edge => "That is off the map.".into(),
        Obstacle::Water => format!("{} can only be built on dry land.", kind.many()),
        Obstacle::Mountains => {
            format!("That is too high in the mountains for {}.", kind.one())
        }
    })?;
    let region = ground::region_at(map, place);
    let region = region.ok_or_else(|| format!("{} need a map with regions.", kind.many()))?;
    day.check_extractor(kind, region)?;
    if kind == ExtractorKind::Sawmill && !surroundings.woods.0.contains(&region) {
        return Err("There are no woods in this region.".into());
    }
    check_ground(map, kind, place)?;
    let mut others = day.extractors.iter();
    let is_close = |it: &&Extractor| it.place().distance(place) < reach(it.kind) + reach(kind);
    if let Some(other) = others.find(is_close) {
        let other = match other.kind == kind {
            true => format!("another {}", kind.noun()),
            false => other.kind.one(),
        };
        return Err(format!("There is {other} in the way."));
    }
    surroundings.check(region, place, reach(kind))
}

fn name_of(mineral: Mineral) -> &'static str {
    match mineral {
        Mineral::Stone => "stone",
        Mineral::Iron => "iron",
        Mineral::Oil => "oil",
        Mineral::Sulphur => "sulphur",
    }
}

/// Whether the ground is good enough everywhere below one.
fn check_ground(map: &WorldMap, kind: ExtractorKind, place: Vec2) -> Result<(), String> {
    const PLACES: usize = 8;
    let around = (0..PLACES).map(|number| {
        let direction = Vec2::from_angle(TAU * number as f32 / PLACES as f32);
        place + reach(kind) * direction
    });
    if around.clone().any(|it| ground::check(map, it).is_err()) {
        return Err(format!("There isn't enough room for {}.", kind.one()));
    }
    let heights = around.map(|it| height_at(map, it));
    let lowest = heights.clone().fold(f32::INFINITY, f32::min);
    let steepest = match kind.mineral() {
        Some(_) => STEEPEST_TO_DIG,
        None => STEEPEST,
    };
    if heights.fold(lowest, f32::max) - lowest > steepest {
        return Err(format!("The ground is too steep for {}.", kind.one()));
    }
    // Deposits are for those who can do something with them.
    let mut others = map
        .deposits()
        .filter(|it| Some(it.mineral) != kind.mineral());
    let is_close = |it: &&Deposit| it.center().distance(place) < it.amount.reach() + reach(kind);
    match others.find(is_close) {
        Some(deposit) => {
            let what = name_of(deposit.mineral);
            Err(format!("There is {what} in the ground here."))
        }
        None => Ok(()),
    }
}

/// Whether there is still something for one of them where it stands.
pub fn has_supply(map: &WorldMap, extractor: &Extractor) -> bool {
    let needs_deposit = extractor.kind.mineral().is_some();
    !needs_deposit || map.deposits().any(|it| stands_on(extractor, it))
}

/// Whether one takes something from a deposit.
fn stands_on(extractor: &Extractor, deposit: &Deposit) -> bool {
    // Places are rounded.
    const TOLERANCE: f32 = 0.1;

    let distance = deposit.center().distance(extractor.place());
    extractor.kind.mineral() == Some(deposit.mineral)
        && distance < deposit.amount.reach() + TOLERANCE
}

/// Says whose a new one at a place would be, unless it would be the player's, and otherwise whether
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
    let Some(Step::Extractor(kind)) = founding.step else {
        return;
    };
    // Not all of them face the same way.
    let turn = TURN * (2.0 * ids::random() as f32 / u32::MAX as f32 - 1.0);
    let model = Model {
        name: model_name(kind, ExtractorSize::Small),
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
    let kind = match founding.step {
        Some(Step::Extractor(kind)) => Some(kind),
        _ => None,
    };
    let is_click = clicks.next(kind.is_some()).is_some();
    let Some(kind) = kind.filter(|_| is_click) else {
        return;
    };
    let (Some(Ok(place)), Ok((preview, model))) = (aim.place.clone(), previews.single()) else {
        return;
    };
    let Some(region) = ground::region_at(&map, place) else {
        return;
    };
    match game.change(|day| day.build_extractor(kind, place, model.heading, region)) {
        Ok(id) => {
            // From now on, this model is that building.
            commands
                .entity(preview)
                .remove::<(ForStep, Preview)>()
                .insert((Industry(id), footprint(kind, place), Visibility::Inherited));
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
    pub fn industry_app(folder: &Folder) -> App {
        let mut game = founded_game(folder);
        game.change(|day| {
            let city = &mut day.cities[0];
            (city.x, city.y, city.population) = (25.0, 30.0, 300);
            day.found_country("Borduria", CountryColor::numbered(0))
        })
        .unwrap();
        app_on(folder, wooded_map)
    }

    fn begin(app: &mut App, kind: ExtractorKind) {
        app.world_mut().resource_mut::<Founding>().step = Some(Step::Extractor(kind));
        app.update();
    }

    /// Where one would be if the player pointed there, or why that isn't possible.
    fn spot(app: &mut App, place: impl Into<Vec2>) -> Result<Vec2, String> {
        move_to(app, place.into());
        app.world().resource::<Aim>().place.clone().unwrap()
    }

    /// The models on the map, and whether they are only for choosing a place.
    fn models(app: &mut App) -> Vec<(Model, Color, bool)> {
        let world = app.world_mut();
        type Any = Or<(With<Industry>, With<Preview>)>;
        let mut models = world.query_filtered::<(&Model, &TeamColor, Has<Preview>), Any>();
        let models = models.iter(world);
        models.map(|it| (it.0.clone(), it.1.0, it.2)).collect()
    }

    #[test]
    fn says_why_a_sawmill_cannot_be_somewhere() {
        let folder = Folder::new("mill-spots");
        let mut app = industry_app(&folder);
        let segment = Segment::to_edge(region(2), region(3));
        let road = Road::new(segment, RoadKind::Paved);
        app.world_mut().spawn(road);
        let mut plans = app.world_mut().resource_mut::<RoadPlans>();
        plans.measure(segment).unwrap();
        let crossroads = plans.place(segment.ends()[1]).unwrap();
        begin(&mut app, ExtractorKind::Sawmill);
        let mut why = |place: Vec2| match spot(&mut app, place) {
            Ok(spot) => format!("fine {}", spot.distance(place) < 0.1),
            Err(why) => why,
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
        let check = |place: Vec2| check_ground(&map, ExtractorKind::Sawmill, place);
        assert_eq!(check(Vec2::new(120.0, 100.0)), Ok(()));
        assert!(
            check(Vec2::new(175.0, 100.0))
                .unwrap_err()
                .contains("steep")
        );
    }

    #[test]
    fn a_click_builds_one_that_belongs_to_the_region() {
        let folder = Folder::new("mill-click");
        let mut app = industry_app(&folder);
        let [blue, red] = [5, 0].map(|it| Color::from(CountryColor::numbered(it)));
        begin(&mut app, ExtractorKind::Sawmill);
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!((step(&app), models(&mut app)), (None, vec![]));

        // Nothing happens where it can't be.
        begin(&mut app, ExtractorKind::Sawmill);
        click_at(&mut app, Vec2::new(120.0, 100.0));
        assert_eq!(step(&app), Some(Step::Extractor(ExtractorKind::Sawmill)));
        assert!(day(&app).extractors.is_empty());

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
        let mill = day(&app).extractors[0];
        assert!(mill.place().distance(place) < 0.1);
        assert_eq!(
            (mill.kind, mill.size, mill.region),
            (
                ExtractorKind::Sawmill,
                ExtractorSize::Small,
                region(1).raw()
            )
        );
        assert_eq!(models(&mut app), [(model_of(&mill), blue, false)]);
        assert_eq!(shown[0].0, model_of(&mill));

        // There is only one in each region. The next one is nobody's.
        begin(&mut app, ExtractorKind::Sawmill);
        click_at(&mut app, Vec2::new(30.0, 70.0));
        assert_eq!(day(&app).extractors.len(), 1);
        click_at(&mut app, Vec2::new(70.0, 90.0));
        let colors: Vec<_> = models(&mut app).into_iter().map(|it| it.1).collect();
        assert_eq!(colors.len(), 2);
        assert!(colors.contains(&blue) && colors.contains(&NOBODY));

        // They always have the color of whoever owns the region now, and the size that they have.
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            let borduria = day.player.unwrap();
            day.assign_city(day.cities[0].id, borduria)?;
            day.upgrade_extractor(mill.id)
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

    /// The same regions, but with more in the ground. One deposit is at the edge of the map, and
    /// one is at the border between two regions.
    fn rich_map() -> WorldMap {
        let mut map = wooded_map();
        let deposits = [
            (Mineral::Iron, Amount::Small, [10, 130]),
            (Mineral::Iron, Amount::Medium, [99, 60]),
            (Mineral::Stone, Amount::Medium, [75, 100]),
            (Mineral::Oil, Amount::Small, [0, 90]),
        ];
        let deposits = deposits.map(|(mineral, amount, [x, y])| Deposit {
            mineral,
            amount,
            x,
            y,
        });
        map.set_deposits(deposits.into());
        map
    }

    #[test]
    fn mines_stand_on_deposits() {
        let folder = Folder::new("mine-spots");
        drop(industry_app(&folder));
        let mut app = app_on(&folder, rich_map);
        begin(&mut app, ExtractorKind::IronMine);
        // It is enough to point at the marker, and then it is on the side of the cursor.
        let place = spot(&mut app, [16.0, 130.0]).unwrap();
        assert!(place.distance(Vec2::new(12.7, 130.3)) < 0.1, "{place}");
        // On the deposit, it is where the cursor is.
        let place = spot(&mut app, [10.0, 129.0]).unwrap();
        assert!(place.distance(Vec2::new(10.0, 129.0)) < 0.1);
        for (kind, place, expected) in [
            (ExtractorKind::IronMine, [30.0, 100.0], "no iron in the"),
            (ExtractorKind::IronMine, [75.0, 100.0], "no iron in the"),
            (ExtractorKind::SulphurMine, [75.0, 100.0], "on this map"),
        ] {
            begin(&mut app, kind);
            let result = spot(&mut app, place);
            let is_expected = matches!(&result, Err(why) if why.contains(expected));
            assert!(is_expected, "{kind:?}: {result:?}");
        }
        // There isn't enough room at the edge of the map, but there is right beside that.
        begin(&mut app, ExtractorKind::OilWell);
        let place = spot(&mut app, [0.5, 90.0]).unwrap();
        let reach = reach(ExtractorKind::OilWell);
        assert!((reach..reach + 1.0).contains(&place.x), "{place}");
        // Those at a border are for both regions, but there is only one mine in each.
        for number in [2, 3] {
            begin(&mut app, ExtractorKind::IronMine);
            click_at(&mut app, Vec2::new(98.0, 60.0));
            let mine = day(&app).extractors.last();
            assert_eq!(mine.map(|it| it.region), Some(region(number).raw()));
        }
        begin(&mut app, ExtractorKind::IronMine);
        let why = spot(&mut app, [98.0, 60.0]).unwrap_err();
        assert!(why.contains("an iron mine in this region"), "{why}");
    }

    #[test]
    fn there_can_be_one_of_each_kind_in_a_region() {
        let folder = Folder::new("mine-click");
        drop(industry_app(&folder));
        let mut app = app_on(&folder, rich_map);
        let kinds = [
            (ExtractorKind::Quarry, [75.0, 100.0], "small_quarry"),
            (ExtractorKind::IronMine, [97.0, 60.0], "small_iron_mine"),
            (ExtractorKind::Sawmill, [70.0, 80.0], "small_sawmill"),
            (ExtractorKind::OilWell, [2.0, 90.0], "small_oil_well"),
        ];
        for (index, (kind, place, model)) in kinds.into_iter().enumerate() {
            begin(&mut app, kind);
            click_at(&mut app, place.into());
            assert_eq!(step(&app), None);
            let built = day(&app).extractors[index];
            assert_eq!(built.kind, kind);
            assert!(models(&mut app).iter().any(|it| it.0.name == model));
        }
        let in_use = &app.world().resource::<Markers>().in_use;
        let in_use: Vec<_> = in_use.iter().map(|it| it.mineral).collect();
        assert_eq!(in_use, [Mineral::Iron, Mineral::Stone, Mineral::Oil]);
        let regions = day(&app).extractors.iter().map(|it| it.region);
        let regions: Vec<_> = regions.collect();
        assert_eq!(regions, [2, 2, 2, 1].map(|it| region(it).raw()));

        // They are still there the next time, unless there is nothing for them anymore.
        let saved = day(&app).clone();
        let app = app_on(&folder, rich_map);
        assert_eq!(*day(&app), saved);
        let mut game = Game::open(&folder.0).unwrap();
        game.survey(&rich_map()).unwrap();
        assert_eq!(game.day().extractors, saved.extractors);
        game.survey(&wooded_map()).unwrap();
        assert_eq!(game.day().extractors, saved.extractors[2..3]);
    }

    #[test]
    fn every_kind_has_models_with_these_names() {
        let names = ExtractorKind::ALL
            .into_iter()
            .flat_map(|kind| ExtractorSize::ALL.map(|size| model_name(kind, size)));
        let names: Vec<_> = names.collect();
        assert_eq!(names[0], "small_sawmill");
        assert_eq!(names[4], "medium_quarry");
        assert_eq!(names[14], "large_oil_well");
        let count = names.iter().collect::<HashSet<_>>().len();
        assert_eq!(count, names.len());
    }
}
