//! Destroying what is on the map: roads, paths, bridges, buildings and cities. Troops are disbanded
//! in the same way, and ships are scrapped. `build_dialog.rs` begins with it. What the cursor is on
//! turns red, or gets a red ring around it, and a click destroys that. It goes on until the player
//! ends it.
//!
//! Roads and bridges are gone at once, together with the roads that need the bridge. Everything
//! else is harder to replace, so a dialog asks about it first. `day.rs` says who can destroy what,
//! and `units.rs` who can disband troops.

use bevy::{ecs::system::SystemParam, prelude::*, ui_widgets::Activate};
use world_view_bevy::{
    bridge_building::{self, BridgeTools},
    camera::Viewpoint,
    cities::City,
    controls::{Clicks, Pointer},
    map::WorldMap,
    road_building::RoadTools,
    roads::{Bridge, RoadPlans},
    widgets::{INK, Look, MUTED, PAPER, bold, button, text},
};

use crate::{
    aim::{Aiming, Ring},
    buildings,
    cards::{Arriving, Notice, column, spawn_end},
    colors::CountryColor,
    day::{self, Day, noun},
    dialogs::{Close, grouped, spawn_dialog, spawn_heading},
    founding::{Founding, Step},
    game::Game,
    ids::{BridgeId, BuildingId, CityId},
    production::Order,
    radial::Subjects,
    roads::{SavedBridge, SavedRoads},
    subject::Subject,
    towns::Town,
    units::Unit,
};

/// How far the ring around a city is from its buildings, in map pixels, and how small a ring can be
/// at least, in window pixels.
const AROUND: f32 = 0.4;
const SMALLEST: f32 = 10.0;

/// How wide the dialog is, in window pixels.
const WIDTH: f32 = 460.0;

pub struct DestroyingPlugin;

impl Plugin for DestroyingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Destroying>().add_systems(
            Update,
            (
                point.in_set(Aiming::Aim),
                use_click.in_set(Aiming::Click),
                mark.run_if(resource_changed::<Destroying>)
                    .in_set(Aiming::Show),
            ),
        );
    }
}

/// Something that can be destroyed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    City(CityId),
    Building(BuildingId),
    /// A troop or a ship.
    Unit(Unit),
    Bridge(BridgeId),
    Road(day::Road),
}

impl Target {
    fn from(subject: Subject) -> Option<Self> {
        match subject {
            Subject::City(id) => Some(Self::City(id)),
            Subject::Building(id) => Some(Self::Building(id)),
            Subject::Unit(Unit::Person(_) | Unit::Army(_)) => None,
            Subject::Unit(unit) => Some(Self::Unit(unit)),
        }
    }

    fn is_asked_about(self) -> bool {
        matches!(self, Self::City(_) | Self::Building(_) | Self::Unit(_))
    }
}

/// What a click would destroy.
#[derive(Clone, Debug, PartialEq)]
struct Doomed {
    target: Target,
    /// Its road or bridge on the map.
    entity: Option<Entity>,
    /// The roads that there is no way for without this bridge.
    lost: Vec<day::Road>,
    /// The middle of the building or the unit, and how far it reaches.
    ring: Option<(Vec2, Ring)>,
}

impl Doomed {
    fn destroy(&self, day: &mut Day) -> Result<(), String> {
        match self.target {
            Target::City(id) => day.destroy_city(id),
            Target::Building(id) => day.destroy_building(id),
            Target::Unit(unit) => day.dismiss(unit),
            Target::Bridge(id) => day.destroy_bridge(id, &self.lost),
            Target::Road(road) => day.destroy_road(road),
        }
    }

    /// Says what would be gone.
    fn note(&self, day: &Day) -> Option<String> {
        Some(match self.target {
            Target::City(id) => format!("Destroys {}", day.city(id)?.name),
            Target::Building(id) => {
                format!("Destroys this {}", day.building(id)?.kind.noun())
            }
            Target::Unit(unit) => {
                let verb = if is_ship(unit) { "Scraps" } else { "Disbands" };
                format!("{verb} {}", day.unit(unit)?.name)
            }
            Target::Road(road) => format!("Destroys this {}", noun(&[road])),
            Target::Bridge(_) => match self.lost.len() {
                0 => "Destroys this bridge".into(),
                1 => format!("Destroys this bridge and the {} to it", noun(&self.lost)),
                count => {
                    let noun = noun(&self.lost);
                    format!("Destroys this bridge and {count} {noun}s that need it")
                }
            },
        })
    }
}

/// What the player wants to destroy.
#[derive(Resource, Default)]
pub struct Destroying {
    /// What the cursor is on, or what the dialog asks about.
    doomed: Option<Doomed>,
    /// Why that can't be destroyed.
    trouble: Option<String>,
    /// Why it is still there after a click. Another click tries it again.
    refusal: Option<String>,
    /// What a click would destroy, in words.
    pub note: Option<String>,
}

impl Destroying {
    pub fn trouble(&self) -> Option<&String> {
        self.trouble.as_ref().or(self.refusal.as_ref())
    }

    /// What a click would destroy, if that is possible.
    fn possible(&self) -> Option<&Doomed> {
        self.doomed.as_ref().filter(|_| self.trouble.is_none())
    }

    /// The place of the building or the unit that a click would destroy.
    pub fn ring(&self) -> Option<(Vec2, Ring)> {
        self.possible()?.ring
    }
}

/// Marks the dialog that asks whether the player really wants to destroy something.
#[derive(Component)]
struct Question;

/// Everything on the map that can be destroyed.
#[derive(SystemParam)]
struct Built<'w, 's> {
    viewpoint: Res<'w, Viewpoint>,
    map: Res<'w, WorldMap>,
    subjects: Subjects<'w, 's>,
    cities: Query<'w, 's, (&'static Town, &'static City)>,
    bridges: Query<'w, 's, (Entity, &'static Bridge, &'static SavedBridge)>,
    roads: SavedRoads<'w, 's>,
}

impl Built<'_, '_> {
    /// What the cursor is on, and the road or bridge on the map for that.
    fn target_at(&self, cursor: Vec2, plans: &RoadPlans) -> Option<(Target, Option<Entity>)> {
        let unit = self.subjects.unit_at(cursor).and_then(Target::from);
        let building = || self.subjects.built_at(cursor).and_then(Target::from);
        if let Some(target) = unit.or_else(building) {
            return Some((target, None));
        }
        let bridges = self.bridges.iter().map(|it| (it.0, it.1));
        let bridge = bridge_building::nearest(bridges, cursor, &self.viewpoint, &self.map);
        // Before that, nobody knows which roads need it.
        let bridge = bridge.filter(|_| plans.are_ready());
        if let Some((entity, _)) = bridge
            && let Ok((.., saved)) = self.bridges.get(entity)
        {
            return Some((Target::Bridge(saved.0), Some(entity)));
        }
        if let Some((entity, road)) = self.roads.at(cursor, plans) {
            return Some((Target::Road(road), Some(entity)));
        }
        let nearest = self.subjects.nearest_to(cursor).and_then(Target::from);
        nearest.map(|it| (it, None))
    }

    /// The roads that would have no way without a bridge.
    fn roads_over(&self, bridge: Entity, plans: &mut RoadPlans) -> Vec<day::Road> {
        let bridge = self.bridges.get(bridge);
        let Some(joint) = bridge.ok().and_then(|it| plans.joint_of(&it.1.crossing)) else {
            return Vec::new();
        };
        let roads = self.roads.all.iter();
        let lost = roads.filter(|it| plans.depends_on(it.1.segment, joint));
        lost.map(|it| it.2.0).collect()
    }

    fn ring_around(&self, target: Target, day: &Day) -> Option<(Vec2, Ring)> {
        let ring = |reach| Ring {
            reach,
            smallest: SMALLEST,
        };
        match target {
            Target::City(id) => {
                let (_, city) = self.cities.iter().find(|it| it.0.0 == id)?;
                Some((city.middle(), ring(city.reach() + AROUND)))
            }
            Target::Building(id) => {
                let building = day.building(id)?;
                let reach = buildings::reach(building.kind);
                Some((building.place(), ring(reach)))
            }
            Target::Unit(unit) => {
                let reach = if is_ship(unit) { 1.2 } else { 0.42 };
                Some((day.unit(unit)?.place?, ring(reach)))
            }
            Target::Bridge(_) | Target::Road(_) => None,
        }
    }
}

fn is_ship(unit: Unit) -> bool {
    matches!(unit, Unit::Ship(_))
}

/// Finds out what the cursor is on. While the dialog asks about something, that stays the same.
fn point(
    founding: Res<Founding>,
    game: Res<Game>,
    pointer: Pointer,
    built: Built,
    questions: Query<(), With<Question>>,
    mut plans: ResMut<RoadPlans>,
    mut destroying: ResMut<Destroying>,
) {
    if founding.step != Some(Step::Destroy) {
        if destroying.doomed.is_some() {
            *destroying = Destroying::default();
        }
        return;
    }
    if !questions.is_empty() {
        return;
    }
    let plans = plans.bypass_change_detection();
    let cursor = pointer.position().filter(|_| pointer.is_on_map());
    let found = cursor.and_then(|cursor| built.target_at(cursor, plans));
    // The rest takes a moment, so it only happens when something is different.
    let before = destroying.doomed.as_ref().map(|it| it.target);
    let is_same = found.map(|it| it.0) == before;
    if is_same && !game.is_changed() {
        return;
    }
    let day = game.day();
    let doomed = found.map(|(target, entity)| Doomed {
        target,
        entity,
        lost: match (target, entity) {
            (Target::Bridge(_), Some(entity)) => built.roads_over(entity, plans),
            _ => Vec::new(),
        },
        ring: built.ring_around(target, day),
    });
    let trouble = doomed
        .as_ref()
        .and_then(|it| it.destroy(&mut day.clone()).err());
    *destroying = Destroying {
        note: doomed.as_ref().and_then(|it| it.note(day)),
        doomed,
        trouble,
        refusal: destroying.refusal.take().filter(|_| is_same),
    };
}

fn use_click(
    founding: Res<Founding>,
    mut clicks: Clicks,
    mut game: ResMut<Game>,
    mut destroying: ResMut<Destroying>,
    mut commands: Commands,
) {
    let is_wanted = founding.step == Some(Step::Destroy);
    if clicks.next(is_wanted).is_none() {
        return;
    }
    let Some(doomed) = destroying.possible().cloned() else {
        return;
    };
    if doomed.target.is_asked_about() {
        ask(&mut commands, doomed.target, game.day());
        return;
    }
    destroying.refusal = game.change(|day| doomed.destroy(day)).err();
}

/// Makes the road or the bridge red that a click would destroy.
fn mark(
    destroying: Res<Destroying>,
    mut roads: ResMut<RoadTools>,
    mut bridges: ResMut<BridgeTools>,
) {
    let marked = destroying
        .possible()
        .and_then(|it| Some((it.target, it.entity?)));
    let [road, bridge] = match marked {
        Some((Target::Road(_), entity)) => [Some(entity), None],
        Some((Target::Bridge(_), entity)) => [None, Some(entity)],
        _ => [None, None],
    };
    if roads.marked != road {
        roads.marked = road;
    }
    if bridges.marked != bridge {
        bridges.marked = bridge;
    }
}

/// What the dialog asks about something, what there is to know before that, and the color of the
/// flag on it.
fn question_about(target: Target, day: &Day) -> Option<(String, String, Option<CountryColor>)> {
    match target {
        Target::City(id) => {
            let city = day.city(id)?;
            let country = day.country_by(city.country)?;
            let people = grouped(city.population.into());
            let words = format!(
                "The {people} people who live there will be gone. The region stays with {}. There \
                 is no way to undo this.",
                country.name
            );
            Some((
                format!("Destroy {}?", city.name),
                words,
                Some(country.color),
            ))
        }
        Target::Building(id) => {
            let building = day.building(id)?;
            let [now, first] = [building.size, building.kind.sizes()[0]];
            let words = match now == first {
                true => "You can build another one in this region later.".into(),
                false => {
                    let [now, first] = [now, first].map(|it| it.name().to_lowercase());
                    format!("It is a {now} one. Another one would be {first} again.")
                }
            };
            let words = match building.work.map(|it| it.order) {
                Some(Order::Training { .. }) => {
                    format!("The militia in it won't get any further training. {words}")
                }
                Some(Order::Ship { kind, .. }) => {
                    format!("The {} in it will be lost. {words}", kind.noun())
                }
                None => words,
            };
            let owner = day.owner_of_building(building);
            let color = owner.map(|it| it.color);
            let question = format!("Destroy this {}?", building.kind.noun());
            Some((question, words, color))
        }
        Target::Unit(unit) => {
            let info = day.unit(unit)?;
            let color = day.country_by(info.country).map(|it| it.color);
            let (name, what) = (info.name, &info.what);
            Some(match is_ship(unit) {
                true => (
                    format!("Scrap {name}?"),
                    format!("This {} will be gone.", what.to_lowercase()),
                    color,
                ),
                false => (
                    format!("Disband {name}?"),
                    format!("Its {what} will be gone. They don't go back to their city."),
                    color,
                ),
            })
        }
        Target::Bridge(_) | Target::Road(_) => None,
    }
}

/// Asks whether the player really wants that. Nothing else goes on until they answer.
fn ask(commands: &mut Commands, target: Target, day: &Day) {
    let Some((title, words, color)) = question_about(target, day) else {
        return;
    };
    let size = Node {
        width: px(WIDTH),
        padding: UiRect::all(px(24)),
        ..column(0.0)
    };
    let below = Node {
        margin: UiRect::top(px(12)),
        ..default()
    };
    spawn_dialog(commands, Question, size, |card| {
        spawn_heading(card, color, &title);
        card.spawn((text(words, 14.0, MUTED), below));
        spawn_end(card, |row| {
            row.spawn(button(Look::Quiet))
                .with_child(text("Keep it", 14.0, PAPER))
                .observe(|_: On<Activate>, mut commands: Commands| commands.trigger(Close));
            let caption = match target {
                Target::Unit(unit) if is_ship(unit) => "Scrap it",
                Target::Unit(_) => "Disband it",
                _ => "Destroy it",
            };
            row.spawn(button(Look::Danger))
                .with_child(bold(caption, 14.0, INK))
                .observe(destroy);
        });
    });
}

/// The player really wants it.
fn destroy(
    _: On<Activate>,
    arriving: Query<(), With<Arriving>>,
    destroying: Res<Destroying>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
    mut commands: Commands,
) {
    // Nobody can have read it yet. This is the second half of a double click on the map.
    let Some(doomed) = destroying.possible().filter(|_| arriving.is_empty()) else {
        return;
    };
    match game.change(|day| doomed.destroy(day)) {
        Ok(()) => commands.trigger(Close),
        Err(why) => notice.0 = why,
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, time::Duration};

    use bevy::time::Real;
    use world_view_bevy::{
        mark::Mark,
        road_building::Laid,
        roads::{Crossing, Road, RoadKind, RoadLook},
    };

    use super::*;
    use crate::{
        buildings::tests::building_app,
        data_folder::{self, tests::Folder},
        day::{BuildingKind, RoadEnd},
        dialogs::tests::{click, find, words_in},
        founding::tests::{app_on, click_at, day, move_to, press_on_map, step},
        roads::{
            SavedRoad,
            tests::{game, map, region},
        },
    };

    const CROSSING: Crossing = Crossing {
        middle: Vec2::new(50.0, 40.0),
        ahead: Vec2::X,
        width: 4.0,
        reach: 2.5,
    };

    fn begin(app: &mut App) {
        app.world_mut().resource_mut::<Founding>().step = Some(Step::Destroy);
        for _ in 0..3 {
            app.update();
        }
    }

    /// Waits until a dialog is in its place.
    fn arrive(app: &mut App) {
        for _ in 0..12 {
            let mut time = app.world_mut().resource_mut::<Time<Real>>();
            time.update_with_duration(Duration::from_millis(50));
            app.update();
        }
    }

    /// Clicks on a button of the dialog.
    fn press(app: &mut App, caption: &str) {
        let world = app.world_mut();
        let mut captions = world.query::<(&Text, &ChildOf)>();
        let found = captions.iter(world).find(|it| it.0.0 == caption);
        let button = found.unwrap().1.parent();
        click(app, button);
    }

    /// What it says about the thing under the cursor: what it is, and what is wrong with it.
    fn said(app: &App) -> (String, String) {
        let destroying = app.world().resource::<Destroying>();
        let words = |it: Option<&String>| it.cloned().unwrap_or_default();
        (words(destroying.note.as_ref()), words(destroying.trouble()))
    }

    fn has_ring(app: &App) -> bool {
        app.world().resource::<Mark>().0.is_some()
    }

    fn is_asking(app: &mut App) -> bool {
        let world = app.world_mut();
        world.query::<&Question>().iter(world).count() > 0
    }

    /// A bridge from the first region to the second one, with a path on each side, and a road from
    /// there to the third region.
    fn road_app(folder: &Folder) -> App {
        let mut game = game(folder);
        let bridge = day::Bridge::new(&CROSSING, [region(1), region(2)]);
        let road = |kind, number, end| {
            let ends = [RoadEnd::Middle, end];
            day::Road::new(kind, region(number).raw(), ends)
        };
        let over = RoadEnd::Bridge(bridge.id);
        game.change(|day| {
            day.build_bridge(bridge)?;
            day.build_road(road(RoadKind::Path, 1, over), None)?;
            day.build_road(road(RoadKind::Path, 2, over), None)?;
            let border = RoadEnd::Border(region(3).raw());
            day.build_road(road(RoadKind::Paved, 2, border), None)
        })
        .unwrap();
        drop(game);
        let mut app = app_on(folder, map);
        // Nothing else tells the plans about it here, or asks them for the ways.
        let world = app.world_mut();
        let mut roads = world.query::<&Road>();
        let roads: Vec<_> = roads.iter(world).map(|it| it.segment).collect();
        let mut plans = world.resource_mut::<RoadPlans>();
        plans.set_bridges(vec![CROSSING]);
        for road in roads {
            plans.measure(road).unwrap();
        }
        begin(&mut app);
        app
    }

    /// The looks of all roads on the map, those of the bridges, and how many are saved.
    fn roads(app: &mut App) -> (Vec<RoadLook>, Vec<RoadLook>, [usize; 2]) {
        let world = app.world_mut();
        let mut roads = world.query_filtered::<(&Road, &SavedRoad), With<Laid>>();
        let mut roads: Vec<_> = roads.iter(world).collect();
        roads.sort_by_key(|it| (it.1.0.region, it.0.kind == RoadKind::Paved));
        let roads = roads.iter().map(|it| it.0.look).collect();
        let mut bridges = world.query::<&Bridge>();
        let bridges = bridges.iter(world).map(|it| it.look).collect();
        let day = day(app);
        (roads, bridges, [day.roads.len(), day.bridges.len()])
    }

    /// A place on the only paved road.
    fn on_road(app: &App) -> Vec2 {
        let plans = app.world().resource::<RoadPlans>();
        let [from, to] = [100.0, 75.0].map(|x| Vec2::new(x, 75.0));
        let near = plans.region_at(from.midpoint(to));
        assert_eq!(near, Some(region(2)));
        from.midpoint(to)
    }

    #[test]
    fn a_click_destroys_a_road() {
        let folder = Folder::new("destroy-road");
        let mut app = road_app(&folder);
        let [built, marked] = [RoadLook::Built, RoadLook::Marked];
        assert_eq!(roads(&mut app), (vec![built; 3], vec![built], [3, 1]));
        move_to(&mut app, Vec2::new(75.0, 120.0));
        assert_eq!(said(&app), (String::new(), String::new()));
        click_at(&mut app, Vec2::new(75.0, 120.0));
        assert_eq!(roads(&mut app).2, [3, 1]);

        let place = on_road(&app);
        move_to(&mut app, place);
        app.update();
        assert_eq!(said(&app), ("Destroys this road".into(), String::new()));
        assert_eq!(roads(&mut app).0, [built, built, marked]);
        click_at(&mut app, place);
        assert_eq!(roads(&mut app), (vec![built; 2], vec![built], [2, 1]));
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        // There is still time for others.
        assert_eq!(step(&app), Some(Step::Destroy));
        assert_eq!(said(&app).0, "");
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(step(&app), None);
    }

    #[test]
    fn a_bridge_takes_its_roads_with_it() {
        let folder = Folder::new("destroy-bridge");
        let mut app = road_app(&folder);
        let [built, marked] = [RoadLook::Built, RoadLook::Marked];
        move_to(&mut app, CROSSING.middle);
        app.update();
        app.update();
        let note = "Destroys this bridge and 2 paths that need it";
        assert_eq!(said(&app), (note.into(), String::new()));
        let looks = vec![marked, marked, built];
        assert_eq!(roads(&mut app), (looks, vec![marked], [3, 1]));
        // Nothing is red anymore when the cursor is somewhere else.
        move_to(&mut app, Vec2::new(75.0, 120.0));
        app.update();
        app.update();
        assert_eq!(roads(&mut app), (vec![built; 3], vec![built], [3, 1]));

        click_at(&mut app, CROSSING.middle);
        assert_eq!(roads(&mut app), (vec![built], vec![], [1, 0]));
        assert!(!is_asking(&mut app));
    }

    #[test]
    fn a_dialog_asks_about_cities() {
        let folder = Folder::new("destroy-city");
        let mut app = road_app(&folder);
        let [ours, theirs] = [0, 1].map(|it| day(&app).cities[it].place());
        // Somebody else's isn't the player's to destroy.
        click_at(&mut app, theirs);
        assert_eq!(said(&app).1, "Szohod belongs to Borduria.");
        assert!(!has_ring(&app));
        assert!(!is_asking(&mut app));

        for is_key in [false, true] {
            click_at(&mut app, ours);
            assert!(has_ring(&app));
            let dialog = find::<Question>(&mut app);
            let words = words_in(&mut app, dialog);
            assert_eq!(words[0], "Destroy Port Aldor?");
            assert!(words[1].contains("10,000") && words[1].contains("Aldoria"));
            // The map has to wait for the answer.
            click_at(&mut app, theirs);
            assert_eq!(said(&app), ("Destroys Port Aldor".into(), String::new()));
            match is_key {
                true => press_on_map(&mut app, KeyCode::Escape),
                false => press(&mut app, "Keep it"),
            }
            assert!(!is_asking(&mut app));
            assert_eq!(step(&app), Some(Step::Destroy));
            assert_eq!(day(&app).cities.len(), 2);
        }

        click_at(&mut app, ours);
        // This is too fast to be an answer.
        press(&mut app, "Destroy it");
        assert!(is_asking(&mut app));
        assert_eq!(day(&app).cities.len(), 2);
        arrive(&mut app);
        press(&mut app, "Destroy it");
        app.update();
        assert!(!is_asking(&mut app) && !has_ring(&app));
        assert_eq!(day(&app).cities.len(), 1);
        let world = app.world_mut();
        assert_eq!(world.query::<&Town>().iter(world).count(), 1);
        let owner = day(&app).owner_of(region(1).raw());
        assert_eq!(owner.map(|it| it.id), day(&app).player);
        // The roads are still there.
        assert_eq!(roads(&mut app).2, [3, 1]);
    }

    #[test]
    fn a_dialog_asks_about_mines() {
        const KIND: BuildingKind = BuildingKind::SulphurMine;

        let folder = Folder::new("destroy-mine");
        let mut app = building_app(&folder);
        let place = Vec2::new(75.0, 100.0);
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            let mine = day.build(KIND, place, 3.0, region(2).raw())?;
            day.upgrade(mine)
        })
        .unwrap();
        begin(&mut app);
        click_at(&mut app, place);
        assert_eq!(said(&app).0, "Destroys this sulphur mine");
        let dialog = find::<Question>(&mut app);
        assert!(words_in(&mut app, dialog)[1].contains("medium"));
        arrive(&mut app);
        press(&mut app, "Destroy it");
        app.update();
        assert!(day(&app).buildings.is_empty());
        let world = app.world_mut();
        let mut structures = world.query::<&buildings::Structure>();
        assert_eq!(structures.iter(world).count(), 0);
        // There can be another one.
        let mut game = app.world_mut().resource_mut::<Game>();
        let again = game.change(|day| day.build(KIND, place, 3.0, region(2).raw()));
        assert!(again.is_ok());
    }

    #[test]
    fn everything_stays_if_it_cannot_be_saved() {
        let folder = Folder::new("destroy-unsaved");
        let mut app = road_app(&folder);
        // There is a file where the folder should be.
        let saves = data_folder::saves(&folder.0);
        fs::remove_dir_all(&saves).unwrap();
        fs::write(&saves, "").unwrap();

        let place = on_road(&app);
        click_at(&mut app, place);
        for _ in 0..3 {
            assert!(said(&app).1.contains("couldn't be saved"));
            app.update();
        }
        assert_eq!(roads(&mut app).2, [3, 1]);
        move_to(&mut app, Vec2::new(75.0, 120.0));
        assert_eq!(said(&app).1, "");

        let city = day(&app).cities[0].place();
        click_at(&mut app, city);
        arrive(&mut app);
        press(&mut app, "Destroy it");
        let dialog = find::<Question>(&mut app);
        assert!(words_in(&mut app, dialog)[2].contains("couldn't be saved"));
        assert_eq!(day(&app).cities.len(), 2);
        press(&mut app, "Keep it");
        assert!(!is_asking(&mut app));
    }

    #[test]
    fn people_are_not_buildings() {
        let folder = Folder::new("destroy-nobody");
        let mut app = road_app(&folder);
        let place = Vec2::new(125.0, 120.0);
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            day.people[0].place = Some(place.into());
            Ok(())
        })
        .unwrap();
        app.update();
        click_at(&mut app, place);
        assert_eq!(said(&app), (String::new(), String::new()));
        assert_eq!(
            Target::from(Subject::Unit(Unit::Person(day(&app).people[0].id))),
            None
        );
    }
}
