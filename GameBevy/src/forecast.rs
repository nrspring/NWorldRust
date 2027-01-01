//! What the next day brings, in the calendar above the button that starts it. `daily.rs` finds that
//! out in the same way as when the day really ends, so it is always right, as long as the player
//! doesn't change anything before that.
//!
//! It also says what the player could have forgotten: units that haven't moved, and what has to be
//! repaired.

use bevy::{
    prelude::*,
    text::Justify,
    ui_widgets::{Activate, ScrollArea},
};
use world_view_bevy::widgets::{LINE, Look, MUTED, PAPER, WARNING, bold, button, text};

use crate::{
    cards::column,
    day::Day,
    day_menu::DayMenu,
    dialogs::grouped,
    game::Game,
    menus::{Menu, ShowMenus},
    news::{Event, counted},
    wear::{SOON, Wear},
};

/// How many different warnings there are at most. After that, it only says how many more there are.
const MOST: usize = 4;

pub struct ForecastPlugin;

impl Plugin for ForecastPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            show_forecast
                .run_if(resource_exists::<Game>)
                .before(ShowMenus),
        );
    }
}

/// The part of the calendar for this.
#[derive(Component)]
struct Forecast;

/// Why nothing could be repaired.
#[derive(Component)]
struct Trouble;

/// A line of it.
#[derive(Clone, Debug, PartialEq)]
enum Line {
    /// What it is about, and how much there is of that.
    Fact(&'static str, String),
    Warning(String),
    Note(String),
}

pub fn spawn_forecast(calendar: &mut ChildSpawnerCommands) {
    let node = Node {
        margin: UiRect::top(px(14)),
        padding: UiRect::top(px(11)),
        border: UiRect::top(px(1)),
        min_height: px(0),
        ..column(5.0)
    };
    calendar.spawn((Forecast, node, BorderColor::all(LINE)));
}

/// Everything that there is to say today. `tomorrow` is how the next day begins.
fn lines(today: &Day, tomorrow: &Day) -> Vec<Line> {
    let mut facts = Vec::new();
    let mut ready = Vec::new();
    let mut warnings: Vec<(String, usize)> = Vec::new();
    let news = tomorrow.newsreel.iter();
    for news in news.filter(|it| it.country.is_some() && it.country == today.player) {
        match &news.event {
            Event::IncomeCame { stock } => {
                facts.push(Line::Fact("Income", format!("+{}", stock.in_words())));
            }
            Event::FactoriesWorked { made, .. } => {
                facts.push(Line::Fact("Factories", format!("+{}", made.in_words())));
            }
            Event::UnitsPaid { coins } => {
                let coins = format!("\u{2212}{} coins", grouped(*coins));
                facts.push(Line::Fact("Troops and ships", coins));
            }
            Event::PopulationGrew { people } => {
                let people = format!("+{}", grouped((*people).into()));
                facts.push(Line::Fact("Population", people));
            }
            Event::TrainingEnded { members, kind, .. } => {
                ready.push(format!("{} {}", grouped((*members).into()), kind.noun()));
            }
            Event::ShipLaunched { kind, .. } => ready.push(kind.noun()),
            Event::FortStarved { .. }
            | Event::CityShrank { .. }
            | Event::TroopShrank { .. }
            | Event::TroopUnpaid { .. }
            | Event::ShipUnpaid { .. }
            | Event::RoadWorn { .. }
            | Event::BuildingWorn { .. }
            | Event::BuildingOffline { .. } => {
                let words = news.headline(tomorrow);
                match warnings.iter_mut().find(|it| it.0 == words) {
                    Some((_, count)) => *count += 1,
                    None => warnings.push((words, 1)),
                }
            }
            _ => {}
        }
    }
    if !ready.is_empty() {
        facts.push(Line::Fact("Ready", ready.join(", ")));
    }
    let more = warnings.len().saturating_sub(MOST);
    let warnings = warnings.into_iter().take(MOST).map(|it| match it {
        (words, 1) => words,
        (words, count) => format!("{words} (×{count})"),
    });
    facts.extend(warnings.map(Line::Warning));
    if more > 0 {
        facts.push(Line::Warning(format!("And {more} more like that")));
    }

    let worn = today.count_worn(Wear::is_urgent);
    if worn.count() > 0 {
        let words = worn.in_words();
        let words = format!("To repair within {SOON} days: {words}");
        facts.push(Line::Warning(words));
    }
    let idle = today.units().filter(|it| {
        let is_ours = Some(it.country) == today.player;
        is_ours && it.place.is_some() && it.moves >= it.all_moves
    });
    match idle.count() {
        0 => {}
        1 => facts.push(Line::Note("1 unit hasn't moved today".into())),
        count => {
            let units = counted(count, "unit");
            facts.push(Line::Note(format!("{units} haven't moved today")));
        }
    }
    facts
}

/// Only while the calendar is open, because it takes a moment to find out.
fn show_forecast(
    game: Res<Game>,
    menu: Single<Ref<Menu>, With<DayMenu>>,
    forecast: Single<(Entity, &mut Node, &ComputedNode), With<Forecast>>,
    mut commands: Commands,
) {
    if !menu.is_open || !menu.is_changed() && !game.is_changed() {
        return;
    }
    let (forecast, mut node, shown) = forecast.into_inner();
    // It doesn't get smaller while the player looks at it. Otherwise the button that ends the day
    // would come up to where the one for the repairs was, and a double click would press both.
    node.min_height = if menu.is_changed() {
        px(0)
    } else {
        px(shown.size.y * shown.inverse_scale_factor)
    };
    let lines = lines(game.day(), &game.tomorrow());
    let has_worn = game.day().count_worn(Wear::is_urgent).count() > 0;
    let mut forecast = commands.entity(forecast);
    forecast.despawn_children().with_children(|forecast| {
        forecast.spawn(bold("Tomorrow", 13.0, PAPER));
        let all = Node {
            min_height: px(0),
            overflow: Overflow::scroll_y(),
            ..column(5.0)
        };
        forecast.spawn((ScrollArea, all)).with_children(|all| {
            for line in lines {
                spawn_line(all, line);
            }
        });
        if has_worn {
            let above = Node {
                margin: UiRect::top(px(4)),
                flex_shrink: 0.0,
                ..column(5.0)
            };
            forecast.spawn(above).with_children(|part| {
                part.spawn(button(Look::Quiet))
                    .with_child(text("Repair everything", 13.0, PAPER))
                    .observe(repair);
                part.spawn((Trouble, text("", 13.0, WARNING)));
            });
        }
    });
}

fn spawn_line(forecast: &mut ChildSpawnerCommands, line: Line) {
    match line {
        Line::Fact(what, value) => {
            let row = Node {
                justify_content: JustifyContent::SpaceBetween,
                column_gap: px(14),
                ..default()
            };
            let name = Node {
                flex_shrink: 0.0,
                ..default()
            };
            forecast.spawn(row).with_children(|row| {
                row.spawn((text(what, 13.0, MUTED), name));
                row.spawn((
                    text(value, 13.0, PAPER),
                    TextLayout::justify(Justify::Right),
                ));
            });
        }
        Line::Warning(words) => _ = forecast.spawn(text(words, 13.0, WARNING)),
        Line::Note(words) => _ = forecast.spawn(text(words, 13.0, MUTED)),
    }
}

fn repair(_: On<Activate>, mut game: ResMut<Game>, mut trouble: Single<&mut Text, With<Trouble>>) {
    if let Err(why) = game.change(Day::repair_everything) {
        trouble.0 = why;
    }
}

#[cfg(test)]
mod tests {
    use bevy::{input_focus::InputFocus, math::Vec2};
    use world_view_bevy::roads::RoadKind;

    use super::*;
    use crate::{
        data_folder::tests::Folder,
        day::{BuildingKind, Road, RoadEnd, tests::GROUND},
        day_menu::{DayMenuPlugin, spawn_day_menu},
        dialogs::tests::{click, find, words_in},
        game::tests::founded_game,
        menus::MenusPlugin,
        production::tests::with_militia,
        ships::ShipKind,
    };

    const SPOT: Vec2 = Vec2::new(40.0, 30.0);

    fn forecast(day: &Day) -> Vec<Line> {
        lines(day, &day.next())
    }

    fn fact(what: &'static str, value: &str) -> Line {
        Line::Fact(what, value.into())
    }

    #[test]
    fn says_what_the_next_day_brings() {
        let (mut day, militia) = with_militia(100);
        let region = GROUND.region;
        let place = |day: &mut Day, kind| day.build(kind, SPOT, 0.0, region.unwrap()).unwrap();
        place(&mut day, BuildingKind::Sawmill);
        assert_eq!(
            forecast(&day),
            [
                fact("Income", "+9,900 coins, 100 wood"),
                fact("Troops and ships", "\u{2212}100 coins"),
                fact("Population", "+159"),
                Line::Note("2 units haven't moved today".into()),
            ]
        );

        let barracks = place(&mut day, BuildingKind::Barracks);
        let yard = place(&mut day, BuildingKind::Shipyard);
        day.train(militia, barracks, None, region, SPOT).unwrap();
        day.order_ship(yard, ShipKind::Frigate, SPOT, 0.0).unwrap();
        let ready = day.date.next();
        for building in day.buildings.iter_mut().filter(|it| it.id == yard) {
            building.work.as_mut().unwrap().ready = ready;
        }
        let lines = forecast(&day);
        assert_eq!(lines[1], fact("Troops and ships", "\u{2212}350 coins"));
        assert_eq!(lines[3], fact("Ready", "100 troops, frigate"));
        assert_eq!(lines[4], Line::Note("1 unit hasn't moved today".into()));
        // It is about the player's country only.
        let color = crate::colors::CountryColor::ALL[1];
        day.found_country("Borduria", color).unwrap();
        assert_eq!(forecast(&day), []);
    }

    #[test]
    fn warns_of_what_goes_wrong() {
        let (mut day, _) = with_militia(100);
        for member in &mut day.people {
            member.moves = 0.0;
        }
        day.troops[0].moves = 0.0;
        day.cities[0].population = 60;
        day.countries[0].stock.coin = 0;
        for region in 1..=6 {
            let ends = [RoadEnd::Middle, RoadEnd::Border(9)];
            day.claim_region(region).unwrap();
            day.build_road(Road::new(RoadKind::Path, region, ends), None)
                .unwrap();
        }
        for road in &mut day.roads {
            road.worn = 99;
        }
        let name = &day.troops[0].name;
        assert_eq!(
            forecast(&day)[3..],
            [
                Line::Warning("A path is worn out (×6)".into()),
                Line::Warning(format!(
                    "{name} loses 40 of its members, because there is no pay"
                )),
                Line::Warning("To repair within 10 days: 6 paths".into()),
            ]
        );
    }

    #[test]
    fn warns_of_shortages() {
        let (mut day, militia) = with_militia(100);
        day.set_city_cut_off(day.cities[0].id, true).unwrap();
        day.set_troop_cut_off(militia, true).unwrap();
        let next = day.next();
        let left = [next.cities[0].population, next.troops[0].members];
        let [people, members] = left.map(|it| grouped(it.into()));
        let lines = forecast(&day);
        // Nobody grows, and only those who are left are paid.
        assert_eq!(lines[0], fact("Income", "+9,900 coins"));
        let pay = format!("\u{2212}{members} coins");
        assert_eq!(lines[1], fact("Troops and ships", &pay));
        for (line, end) in lines[2..4].iter().zip([people, members]) {
            let Line::Warning(words) = line else {
                panic!("{line:?}");
            };
            assert!(words.contains("without supplies, loses"), "{words}");
            assert!(words.ends_with(&format!("falls to {end}")), "{words}");
        }
    }

    #[test]
    fn the_calendar_shows_it_and_repairs_things() {
        let folder = Folder::new("forecast");
        let mut game = founded_game(&folder);
        let build = |day: &mut Day| {
            let region = GROUND.region.unwrap();
            day.build(BuildingKind::Quarry, SPOT, 0.0, region)?;
            day.buildings[0].worn = 195;
            Ok(())
        };
        game.change(build).unwrap();
        let mut app = App::new();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .insert_resource(game)
            .add_plugins((MenusPlugin, DayMenuPlugin, ForecastPlugin))
            .add_systems(Startup, |mut commands: Commands| {
                commands.spawn_empty().with_children(spawn_day_menu);
            });
        app.update();
        app.update();
        let part = find::<Forecast>(&mut app);
        assert!(words_in(&mut app, part).is_empty());

        let menu = find::<DayMenu>(&mut app);
        app.world_mut().get_mut::<Menu>(menu).unwrap().is_open = true;
        app.update();
        let words = words_in(&mut app, part);
        assert_eq!(
            words[..3],
            ["Tomorrow", "Income", "+10,000 coins, 100 stone"]
        );
        assert!(words.contains(&"To repair within 10 days: 1 building".into()));
        let trouble = find::<Trouble>(&mut app);
        let above = app.world().get::<ChildOf>(trouble).unwrap().parent();
        let button = app.world().get::<Children>(above).unwrap()[0];
        let least = |app: &App| app.world().get::<Node>(part).unwrap().min_height;
        assert_eq!(least(&app), px(0));
        app.world_mut().get_mut::<ComputedNode>(part).unwrap().size = Vec2::new(286.0, 180.0);
        click(&mut app, button);
        app.update();
        // The button that ends the day stays where it is.
        assert_eq!(least(&app), px(180));
        let words = words_in(&mut app, part);
        assert!(!words.iter().any(|it| it.contains("epair")), "{words:?}");
        assert_eq!(app.world().resource::<Game>().day().buildings[0].worn, 0);
    }
}
