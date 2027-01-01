//! The cheat that drops a whole army on the map. Its people come out of nowhere: no city has raised
//! them, no country has paid for them, and they can be in any region. From then on, it is an army
//! like all others.

use bevy::prelude::*;
use world_view_bevy::{controls::Clicks, map::WorldMap};

use crate::{
    aim::{Aim, Aiming, Ring},
    armies::Army,
    claims::Visited,
    day::Day,
    dialogs::grouped,
    founding::{ForStep, Founding, Step},
    game::Game,
    ground::{self, Obstacle},
    ids::{ArmyId, TroopId},
    news::{Event, News},
    people::{Somebody, figure_of},
    placing::Preview,
    production::name_for,
    radial::Selected,
    subject::Subject,
    troops::{Troop, TroopKind},
    units::{Look, Unit},
};

/// Who is in it. They bring all the ammunition they can carry. The first ones are the most, so one of them is in front.
const TROOPS: [(TroopKind, u32); 7] = [
    (TroopKind::Troops, 1_000),
    (TroopKind::Militia, 500),
    (TroopKind::LightCavalry, 300),
    (TroopKind::HeavyCavalry, 100),
    (TroopKind::LightArtillery, 200),
    (TroopKind::Artillery, 200),
    (TroopKind::HeavyArtillery, 100),
];

/// The ring around all of its figures.
pub const RING: Ring = Ring {
    reach: 1.1,
    smallest: 16.0,
};

pub struct ArmyDropPlugin;

impl Plugin for ArmyDropPlugin {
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

/// Who would come, with two of them on each line.
pub fn contents() -> String {
    let each = |(kind, members): &(TroopKind, u32)| {
        let members = grouped((*members).into());
        format!("{members} {}", kind.noun())
    };
    let lines = TROOPS.chunks(2).map(|both| {
        let both: Vec<_> = both.iter().map(each).collect();
        both.join(", ")
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Where the army would stand, or why it can't be there.
pub fn spot_at(map: &WorldMap, place: Vec2) -> Result<Vec2, String> {
    ground::check(map, place).map_err(|why| match why {
        Obstacle::Edge => "That is off the map.",
        Obstacle::Water => "An army can only be dropped on dry land.",
        Obstacle::Mountains => "That is too high in the mountains for an army.",
    })?;
    Ok(ground::rounded(place))
}

impl Day {
    /// Drops an army of the player's country on the map. `region` is where that is.
    pub fn drop_army(&mut self, place: Vec2, region: Option<u16>) -> Result<ArmyId, String> {
        let country = self.country().ok_or("There is no country for it.")?;
        let (country, country_name) = (country.id, country.name.clone());
        let id = ArmyId::new();
        for (kind, members) in TROOPS {
            let id_of_troop = TroopId::new();
            self.troops.push(Troop {
                id: id_of_troop,
                name: name_for(&country_name, id_of_troop),
                kind,
                members,
                country,
                city: None,
                raised: self.date,
                place: place.into(),
                moves: kind.moves(),
                cut_off: false,
                fort: None,
                army: Some(id),
                ship: None,
                rounds: None,
                cannons: None,
            });
        }
        let army = Army {
            id,
            name: self.next_army_name(),
            country,
            place: place.into(),
            cut_off: false,
            at_sea: false,
            ship: None,
        };
        let event = Event::ArmyDropped {
            name: army.name.clone(),
            what: self.info_of_army(&army).what,
        };
        let news = News::new(Some(country), event);
        self.newsreel.push(news.about(id).in_region(region));
        self.armies.push(army);
        Ok(id)
    }
}

/// Until the click, only the one in front is there.
fn spawn_preview(founding: Res<Founding>, game: Res<Game>, mut commands: Commands) {
    let country = game.day().country();
    let country = country.filter(|_| founding.step == Some(Step::DropArmy));
    if let Some(country) = country {
        let figure = figure_of(Look::of_troop(TROOPS[0].0), Vec2::ZERO, country.color);
        commands.spawn((ForStep, Preview, Visibility::Hidden, figure));
    }
}

fn use_click(
    mut founding: ResMut<Founding>,
    mut clicks: Clicks,
    mut game: ResMut<Game>,
    map: Res<WorldMap>,
    mut aim: ResMut<Aim>,
    mut selected: ResMut<Selected>,
    previews: Query<Entity, With<Preview>>,
    mut commands: Commands,
) {
    let is_wanted = founding.step == Some(Step::DropArmy);
    let (Some(_), true) = (clicks.next(is_wanted), is_wanted) else {
        return;
    };
    let Some(Ok(place)) = aim.place else {
        return;
    };
    let region = ground::region_at(&map, place);
    let army = match game.change(|day| day.drop_army(place, region)) {
        Ok(army) => Unit::Army(army),
        Err(why) => {
            aim.place = Some(Err(why));
            return;
        }
    };
    // From now on, this figure is the one in front.
    for preview in &previews {
        commands
            .entity(preview)
            .remove::<(ForStep, Preview)>()
            .insert((Somebody(army), Visited::default(), Visibility::Inherited));
    }
    // The player can send it somewhere at once.
    selected.0 = Some(Subject::Unit(army));
    founding.step = None;
    *aim = Aim::default();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        colors::CountryColor,
        data_folder::tests::Folder,
        day::tests::{GROUND, founded},
        founding::tests::{app, click_at, day, move_to, press_on_map, step},
        game::tests::founded_game,
    };

    const PLACE: Vec2 = Vec2::new(60.0, 70.0);

    #[test]
    fn an_army_comes_out_of_nowhere() {
        let mut day = founded();
        let before = day.clone();
        let id = day.drop_army(PLACE, GROUND.region).unwrap();
        let kinds = day.troops.iter().map(|it| (it.kind, it.members));
        assert_eq!(
            kinds.collect::<Vec<_>>(),
            [
                (TroopKind::Troops, 1_000),
                (TroopKind::Militia, 500),
                (TroopKind::LightCavalry, 300),
                (TroopKind::HeavyCavalry, 100),
                (TroopKind::LightArtillery, 200),
                (TroopKind::Artillery, 200),
                (TroopKind::HeavyArtillery, 100),
            ]
        );
        let army = day.unit(Unit::Army(id)).unwrap();
        assert_eq!(army.name, "1st Army");
        assert_eq!(army.what, "2,400 people in 7 units");
        assert_eq!((army.place, army.moves), (Some(PLACE), army.all_moves));
        assert_eq!(Some(army.country), day.player);
        // The figure in front is the one that was at the cursor.
        assert_eq!(army.look, Look::of_troop(TROOPS[0].0));
        let headline = day.newsreel.last().unwrap().headline(&day);
        assert_eq!(
            headline,
            "1st Army, 2,400 people in 7 units, appears out of nowhere"
        );

        // It takes nothing from anybody, and the city can still raise a militia.
        assert_eq!(day.cities, before.cities);
        assert_eq!(day.countries, before.countries);
        assert!(day.check_raising(day.cities[0].id).is_ok());
        // There can be more of them, and they are the same in the saved game.
        let other = day.drop_army(PLACE, GROUND.region).unwrap();
        assert_eq!(day.army(other).unwrap().name, "2nd Army");
        let json = serde_json::to_string(&day).unwrap();
        let saved: Day = serde_json::from_str(&json).unwrap();
        assert_eq!((saved.troops, saved.armies), (day.troops, day.armies));
    }

    /// The figures at the cursor, and those of the armies in the game.
    fn figures(app: &mut App) -> (usize, usize) {
        let world = app.world_mut();
        let mut previews = world.query::<&Preview>();
        let previews = previews.iter(world).count();
        let mut figures = world.query::<&Somebody>();
        let armies = figures
            .iter(world)
            .filter(|it| matches!(it.0, Unit::Army(_)));
        (previews, armies.count())
    }

    #[test]
    fn a_click_drops_it() {
        let folder = Folder::new("army-drop");
        drop(founded_game(&folder));
        let mut app = app(&folder);
        let begin = |app: &mut App| {
            app.world_mut().resource_mut::<Founding>().step = Some(Step::DropArmy);
            app.update();
            app.update();
            assert_eq!(figures(app).0, 1);
        };
        begin(&mut app);
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!((step(&app), figures(&mut app)), (None, (0, 0)));

        begin(&mut app);
        for (x, why) in [(170.0, "dry land"), (125.0, "mountains")] {
            click_at(&mut app, Vec2::new(x, 70.0));
            let place = app.world().resource::<Aim>().place.clone();
            let problem = place.unwrap().unwrap_err();
            assert!(problem.contains(why), "{problem}");
            assert_eq!(step(&app), Some(Step::DropArmy));
        }
        assert!(day(&app).armies.is_empty());

        click_at(&mut app, PLACE);
        assert_eq!((step(&app), figures(&mut app)), (None, (0, 1)));
        let army = day(&app).armies[0].clone();
        assert!(Vec2::from(army.place).distance(PLACE) < 0.1);
        let subject = Subject::Unit(Unit::Army(army.id));
        assert_eq!(app.world().resource::<Selected>().0, Some(subject));
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
    }

    #[test]
    fn it_can_also_be_in_the_region_of_somebody_else() {
        let folder = Folder::new("army-drop-abroad");
        let mut game = founded_game(&folder);
        game.change(|day| day.found_country("Borduria", CountryColor::ALL[1]))
            .unwrap();
        let mut app = app(&folder);
        let city = day(&app).cities[0].clone();
        let place = city.place() + Vec2::new(4.0, 0.0);
        assert!(day(&app).check_region(city.region).is_err());
        app.world_mut().resource_mut::<Founding>().step = Some(Step::DropArmy);
        app.update();
        move_to(&mut app, place);
        click_at(&mut app, place);
        let country = day(&app).player;
        let countries = day(&app).armies.iter().map(|it| Some(it.country));
        assert_eq!(countries.collect::<Vec<_>>(), [country]);
        assert_ne!(country, Some(city.country));
    }
}
