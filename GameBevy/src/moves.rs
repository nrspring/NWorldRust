//! Sending units somewhere. While one is selected that belongs to the player's country, everything
//! that it can still get to today is lit up, and a click there sends it off. `reach.rs` has the
//! rules for that, `radial.rs` the clicks, and `walks.rs` shows it on its way.

use std::f32::consts::TAU;

use bevy::{ecs::system::SystemParam, prelude::*};
use world_view_bevy::{
    Step as Phase,
    cities::City,
    map::WorldMap,
    models::{Model, Shape},
    range_view::RangeView,
    roads::{Bridge, Road, RoadLook, RoadPlans},
};

use crate::{
    aim::Ring,
    battle::PutAway,
    buildings::Structure,
    day::Day,
    game::Game,
    ground,
    people::Somebody,
    placing,
    radial::Selected,
    reach::{Goal, Reach, Traveler, Works},
    recording::Journey,
    roads::SavedRoad,
    subject::Subject,
    units::Unit,
    walks::{Walk, WalksPlugin},
};

/// The ring where a ship would go.
const SHIP_RING: Ring = Ring {
    reach: 1.2,
    smallest: 13.0,
};

pub struct MovesPlugin;

impl Plugin for MovesPlugin {
    fn build(&self, app: &mut App) {
        let is_different =
            resource_changed::<Selected>.or_eager(resource_exists_and_changed::<Game>);
        app.add_plugins(WalksPlugin)
            .init_resource::<Travel>()
            .add_observer(put_away)
            .add_systems(
                Update,
                find_reach
                    .run_if(is_different)
                    .run_if(resource_exists::<Game>)
                    .run_if(resource_exists::<WorldMap>)
                    .in_set(Travels)
                    .after(Phase::Navigate)
                    .before(Phase::Draw),
            );
    }
}

/// When it is found out how far somebody can go. Whatever selects them comes before.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Travels;

/// Where the unit that is selected can go.
#[derive(Resource, Default)]
pub struct Travel {
    /// Which one that is, and how far it gets. There is nothing if it can't go anywhere.
    pub reach: Option<(Unit, Reach)>,
    /// Where a click would send it, as a map position.
    pub goal: Option<Vec2>,
    /// Why it can't go anywhere.
    pub note: Option<String>,
    /// Why the last click didn't do anything.
    pub trouble: Option<String>,
}

impl Travel {
    /// The ring around the place where a click would send it.
    pub fn ring(&self) -> Option<(Vec2, Ring)> {
        let ring = match self.reach.as_ref()?.1.is_at_sea() {
            true => SHIP_RING,
            false => placing::RING,
        };
        Some((self.goal?, ring))
    }
}

/// What has been built on the map.
#[derive(SystemParam)]
struct Built<'w, 's> {
    plans: Res<'w, RoadPlans>,
    roads: Query<'w, 's, (&'static Road, Option<&'static SavedRoad>)>,
    bridges: Query<'w, 's, &'static Bridge>,
    cities: Query<'w, 's, &'static City>,
    structures: Query<'w, 's, (&'static Model, &'static Shape), With<Structure>>,
}

impl Built<'_, '_> {
    fn works(&self) -> Works {
        let roads = self.roads.iter();
        // A road is no better than the land around it if there is a roadblock or if it is worn out.
        let is_closed = |it: Option<&SavedRoad>| it.is_some_and(|it| it.0.is_closed());
        let roads =
            roads.filter(|(road, saved)| road.look == RoadLook::Built && !is_closed(*saved));
        let bridges = self.bridges.iter();
        let bridges = bridges.filter(|it| it.look == RoadLook::Built);
        let structures = self.structures.iter();
        Works {
            roads: roads
                .filter_map(|(it, _)| Some((it.kind, self.plans.line(it.segment)?)))
                .collect(),
            bridges: bridges.map(|it| it.crossing).collect(),
            cities: self.cities.iter().cloned().collect(),
            buildings: structures
                .map(|(model, shape)| model.circle(shape))
                .collect(),
            within: None,
        }
    }
}

fn put_away(_: On<PutAway>, mut travel: ResMut<Travel>, mut view: ResMut<RangeView>) {
    *travel = Travel::default();
    view.0 = None;
}

fn find_reach(
    selected: Res<Selected>,
    game: Res<Game>,
    map: Res<WorldMap>,
    built: Built,
    mut travel: ResMut<Travel>,
    mut view: ResMut<RangeView>,
) {
    let found = match selected.0 {
        Some(Subject::Unit(unit)) if !game.is_picture() => reach_of(game.day(), unit, &map, &built),
        _ => None,
    };
    let (reach, note) = match found {
        Some(Ok(reach)) => (Some(reach), None),
        Some(Err(why)) => (None, Some(why)),
        None => (None, None),
    };
    let range = reach.as_ref().map(|(_, reach)| reach.range());
    if view.0 != range {
        view.0 = range;
    }
    let trouble = travel.trouble.take().filter(|_| !selected.is_changed());
    *travel = Travel {
        reach,
        goal: None,
        note,
        trouble,
    };
}

/// How far a unit on the map can go, or why it can't.
fn reach_of(
    day: &Day,
    unit: Unit,
    map: &WorldMap,
    built: &Built,
) -> Option<Result<(Unit, Reach), String>> {
    let info = day.unit(unit)?;
    let from = info.place?;
    if let Err(why) = day.check_leads(&info) {
        return Some(Err(why));
    }
    let traveler = Traveler {
        from,
        moves: info.moves,
        all_moves: info.all_moves,
        means: info.means,
        turning: None,
    };
    let reach = Reach::new(map, &built.works(), traveler);
    Some(match reach.is_empty() {
        true => Err(format!("{} can't go any further today.", info.name)),
        false => Ok((unit, reach)),
    })
}

/// Where somebody looks at the end of a way, as an angle clockwise from north.
fn last_heading(route: &[Vec2]) -> Option<f32> {
    let steps = route.windows(2).rev().map(|it| it[1] - it[0]);
    let way = steps.into_iter().find(|it| it.length() > 1e-3)?;
    Some(way.x.atan2(-way.y).rem_euclid(TAU))
}

/// Sends the unit that is selected to a place that it can get to. The labels around it and the
/// light on the ground go away.
pub fn send(
    In(goal): In<Goal>,
    map: Res<WorldMap>,
    mut travel: ResMut<Travel>,
    mut game: ResMut<Game>,
    mut selected: ResMut<Selected>,
    bridges: Query<&Bridge>,
    figures: Query<(Entity, &Somebody, Option<&Walk>)>,
    mut commands: Commands,
) {
    let Some((id, reach)) = &travel.reach else {
        return;
    };
    let (id, route) = (*id, reach.route(&goal));
    let heading = last_heading(&route).unwrap_or_default();
    let Goal { place, cost, .. } = goal;
    let region = ground::region_at(&map, place);
    let journey = Journey::new(id, &route);
    let result = game.change_on_the_way(journey, |day| {
        day.move_unit(id, place, heading, region, cost)
    });
    if let Err(why) = result {
        travel.trouble = Some(why);
        return;
    }
    for (figure, _, walk) in figures.iter().filter(|it| it.1.0 == id) {
        // They may still be on their way to where they have to be before that.
        let before = walk.map_or(Vec::new(), Walk::rest);
        let places = before.into_iter().chain(route.iter().copied());
        let bridges = bridges.iter().map(|it| it.crossing);
        let walk = Walk::new(places.collect(), bridges.collect());
        commands.entity(figure).insert(walk);
    }
    selected.0 = None;
}

#[cfg(test)]
mod tests {
    use world_view_bevy::{
        camera::{Outlook, Shot, Viewpoint},
        mark::Mark,
    };

    use super::*;
    use crate::{
        colors::CountryColor,
        data_folder::tests::Folder,
        day::{MOVES, tests::SPOT},
        dialogs::tests::find,
        founding::tests::{SIZE, app, click_at, day, map, move_to},
        game::tests::founded_game,
        people::tests::load_figures,
    };

    /// Where somebody goes in these tests.
    const GOAL: Vec2 = Vec2::new(22.5, 63.25);

    /// The game, seen from close to where the leader is.
    fn close_app(folder: &Folder) -> App {
        let mut app = app(folder);
        load_figures(&mut app);
        let mut viewpoint = Viewpoint::new(SIZE.as_vec2(), Vec2::new(1280.0, 720.0));
        viewpoint.fly_to(Shot {
            center: SPOT,
            height: 30.0,
        });
        for _ in 0..100 {
            viewpoint.advance(0.1, Vec2::ZERO, &Outlook::default(), &map());
        }
        app.insert_resource(viewpoint);
        app
    }

    fn place(app: &App) -> Vec2 {
        day(app).people[0].place.unwrap().into()
    }

    fn has_range(app: &App) -> bool {
        app.world().resource::<RangeView>().0.is_some()
    }

    #[test]
    fn a_click_sends_somebody_off() {
        let folder = Folder::new("moves");
        drop(founded_game(&folder));
        let mut app = close_app(&folder);
        // Without anybody, it only closes what is there.
        click_at(&mut app, GOAL);
        assert_eq!(place(&app), SPOT);
        assert!(!has_range(&app));

        click_at(&mut app, SPOT);
        assert!(has_range(&app));
        assert_eq!(place(&app), SPOT);
        // A ring shows where they would go.
        let ring = |app: &App| app.world().resource::<Mark>().0.map(|it| it.center);
        move_to(&mut app, GOAL);
        assert!(ring(&app).unwrap().distance(GOAL) < 0.1);
        move_to(&mut app, Vec2::new(30.0, 60.0));
        assert_eq!(ring(&app), None);

        click_at(&mut app, GOAL);
        assert!(place(&app).distance(GOAL) < 0.1);
        assert_eq!(app.world().resource::<Selected>().0, None);
        assert!(!has_range(&app));
        assert_eq!(ring(&app), None);
        // Part of the way is in the city.
        let cost = (MOVES - day(&app).people[0].moves) / SPOT.distance(GOAL);
        assert!((12.0..21.0).contains(&cost), "{cost}");
        // That is saved at once, while the figure is still on its way.
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        let figure = find::<Somebody>(&mut app);
        let model = app.world().get::<Model>(figure).unwrap();
        assert!(model.place.distance(SPOT) < 0.5);
        assert!(app.world().get::<Walk>(figure).is_some());
    }

    #[test]
    fn nobody_gets_too_far() {
        let folder = Folder::new("too-far");
        let mut game = founded_game(&folder);
        game.change(|day| {
            day.people[0].moves = 30.0;
            Ok(())
        })
        .unwrap();
        drop(game);
        let mut app = close_app(&folder);
        for goal in [GOAL, Vec2::new(30.0, 60.0)] {
            click_at(&mut app, SPOT);
            assert!(has_range(&app));
            // This closes the labels.
            click_at(&mut app, goal);
            assert_eq!(place(&app), SPOT);
            assert!(!has_range(&app));
        }

        let mut change = |moves: f32| {
            let mut game = app.world_mut().resource_mut::<Game>();
            game.change(|day| {
                day.people[0].moves = moves;
                Ok(())
            })
            .unwrap();
            click_at(&mut app, SPOT);
            app.world().resource::<Travel>().note.clone()
        };
        assert_eq!(change(50.0), None);
        let note = change(1.0).unwrap();
        assert_eq!(note, "Mara Voss can't go any further today.");
        // The next day, they can.
        app.world_mut().resource_mut::<Game>().end_day().unwrap();
        app.update();
        assert!(has_range(&app));
        assert_eq!(app.world().resource::<Travel>().note, None);
    }

    #[test]
    fn only_their_own_country_can_send_somebody() {
        let folder = Folder::new("others-moves");
        let mut game = founded_game(&folder);
        let red = CountryColor::numbered(0);
        game.change(|day| day.found_country("Borduria", red))
            .unwrap();
        drop(game);
        let mut app = close_app(&folder);
        click_at(&mut app, SPOT);
        assert!(app.world().resource::<Selected>().0.is_some());
        assert!(!has_range(&app));
        let note = app.world().resource::<Travel>().note.clone();
        assert_eq!(note.unwrap(), "Only Aldoria can send Mara Voss somewhere.");
        click_at(&mut app, GOAL);
        assert_eq!(place(&app), SPOT);
    }
}
