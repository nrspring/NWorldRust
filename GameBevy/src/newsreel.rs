//! The newsreel of the current day, at the right end of the header. It hangs below a pill that
//! hides it and brings it back. The latest news is at the top. `news.rs` has the words, and the
//! saved days have the news.

use bevy::{input_focus::InputFocus, prelude::*, ui_widgets::Activate};
use world_view_bevy::widgets::{
    BRASS, Lit, MUTED, PAPER, chevron, light, pill_button, popup_below_end, text,
};

use crate::{day::Day, game::Game, news::Event};

/// How wide it is, in window pixels.
const WIDTH: f32 = 320.0;

/// How much of the height of the window it takes at most. If there is more news, it scrolls.
const HIGHEST: f32 = 38.0;

/// The light on the pill, because this is live.
const LIVE: Color = Color::srgb(0.93, 0.27, 0.27);

pub struct NewsreelPlugin;

impl Plugin for NewsreelPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                show_news.run_if(resource_exists_and_changed::<Game>),
                show_newsreel.run_if(resource_exists::<Game>),
            ),
        );
    }
}

/// What the pill and the news are in.
#[derive(Component)]
struct Newsreel {
    is_open: bool,
}

#[derive(Component)]
struct Pill;

/// The news, the latest first.
#[derive(Component, Default)]
struct Reel {
    /// What there is, the oldest first.
    rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq)]
struct Row {
    words: String,
    /// How many times in a row that has happened.
    count: u32,
    /// The color of the country that it is about. If there is no news, there is no dot either.
    dot: Option<Color>,
}

/// Adds it to the header. It is hidden until there is a game.
pub fn spawn_newsreel(header: &mut ChildSpawnerCommands) {
    let place = Node {
        display: Display::None,
        height: percent(100),
        flex_shrink: 0.0,
        align_items: AlignItems::Center,
        ..default()
    };
    header
        .spawn((Newsreel { is_open: true }, place))
        .with_children(|place| {
            place
                .spawn((Pill, pill_button()))
                .with_children(|pill| {
                    pill.spawn(light()).insert(BackgroundColor(LIVE));
                    pill.spawn(text("Newsreel", 13.0, PAPER));
                    pill.spawn(chevron());
                })
                .observe(open_or_close);
            place.spawn((Reel::default(), popup_below_end(WIDTH, vh(HIGHEST))));
        });
}

fn open_or_close(
    _: On<Activate>,
    mut newsreel: Single<&mut Newsreel>,
    mut focus: ResMut<InputFocus>,
) {
    newsreel.is_open = !newsreel.is_open;
    // The arrow keys are for the map again.
    focus.clear();
}

fn show_newsreel(
    newsreel: Single<(&Newsreel, &mut Node), (Changed<Newsreel>, Without<Reel>)>,
    pill: Single<Entity, With<Pill>>,
    reel: Single<(&mut Node, &mut Visibility), With<Reel>>,
    mut commands: Commands,
) {
    let (newsreel, mut place) = newsreel.into_inner();
    let (mut node, mut visibility) = reel.into_inner();
    place.display = Display::Flex;
    match newsreel.is_open {
        true => {
            (node.display, *visibility) = (Display::Flex, Visibility::Inherited);
            commands.entity(*pill).insert(Lit);
        }
        false => {
            (node.display, *visibility) = (Display::None, Visibility::Hidden);
            commands.entity(*pill).remove::<Lit>();
        }
    }
}

/// All news of a day, the oldest first. What happens several times in a row is there once.
fn rows_of(day: &Day) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for news in &day.newsreel {
        let words = news.headline(day);
        if let Some(last) = rows.last_mut().filter(|it| it.words == words) {
            last.count += 1;
            continue;
        }
        let country = news.country.and_then(|it| day.country_by(it));
        let dot = match (&news.event, country) {
            (Event::DayBegan, _) => BRASS,
            (_, Some(country)) => country.color.into(),
            (_, None) => MUTED,
        };
        rows.push(Row {
            words,
            count: 1,
            dot: Some(dot),
        });
    }
    if rows.is_empty() {
        rows.push(Row {
            words: "Nothing has happened today yet.".into(),
            count: 1,
            dot: None,
        });
    }
    rows
}

/// Only what is different is made again, because a day can have a lot of news.
fn show_news(
    game: Res<Game>,
    reel: Single<(Entity, &mut Reel, &mut ScrollPosition, Option<&Children>)>,
    mut commands: Commands,
) {
    let (entity, mut reel, mut scroll, children) = reel.into_inner();
    let rows = rows_of(game.day());
    let pairs = rows.iter().zip(&reel.rows);
    let same = pairs.take_while(|(now, before)| now == before).count();
    if same == rows.len() && same == reel.rows.len() {
        return;
    }
    let gone = reel.rows.len() - same;
    for row in children.into_iter().flatten().take(gone) {
        commands.entity(*row).despawn();
    }
    for row in &rows[same..] {
        let row = spawn_row(&mut commands, row);
        commands.entity(entity).insert_child(0, row);
    }
    reel.rows = rows;
    // The latest is what the player wants to see.
    scroll.0 = Vec2::ZERO;
}

fn spawn_row(commands: &mut Commands, row: &Row) -> Entity {
    let node = Node {
        flex_shrink: 0.0,
        padding: UiRect::vertical(px(3)),
        column_gap: px(9),
        ..default()
    };
    let mut line = commands.spawn(node);
    line.with_children(|line| {
        let Some(dot) = row.dot else {
            line.spawn(text(&row.words, 13.0, MUTED));
            return;
        };
        let node = Node {
            width: px(7),
            height: px(7),
            // Next to the first line of the text.
            margin: UiRect::top(px(5)),
            flex_shrink: 0.0,
            border_radius: BorderRadius::MAX,
            ..default()
        };
        line.spawn((node, BackgroundColor(dot)));
        // It takes the rest of the width, and has several lines if that is necessary.
        let room = Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            ..default()
        };
        let mut words = line.spawn((text(&row.words, 13.0, PAPER), room));
        if row.count > 1 {
            let count = format!("  ×{}", row.count);
            words.with_child((
                TextSpan::new(count),
                TextFont::from_font_size(13.0),
                TextColor(MUTED),
            ));
        }
    });
    line.id()
}

#[cfg(test)]
mod tests {
    use bevy::math::Vec2;
    use world_view_bevy::roads::RoadKind;

    use super::*;
    use crate::{
        colors::CountryColor,
        data_folder::tests::Folder,
        day::{Road, RoadEnd},
        dialogs::tests::{click, find},
        game::tests::founded_game,
    };

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<InputFocus>()
            .add_plugins(NewsreelPlugin)
            .add_systems(Startup, |mut commands: Commands| {
                commands.spawn_empty().with_children(spawn_newsreel);
            });
        app.update();
        app
    }

    /// The rows from top to bottom, as they are on the screen.
    fn lines(app: &mut App) -> Vec<String> {
        let reel = find::<Reel>(app);
        let world = app.world();
        let mut lines = Vec::new();
        for row in world.get::<Children>(reel).unwrap() {
            let mut line = String::new();
            for part in world.get::<Children>(*row).unwrap() {
                let words = world.get::<Text>(*part);
                line += words.map_or("", |it| &it.0);
                for span in world.get::<Children>(*part).into_iter().flatten() {
                    line += &world.get::<TextSpan>(*span).unwrap().0;
                }
            }
            lines.push(line);
        }
        lines
    }

    fn change(app: &mut App, change: impl FnOnce(&mut Day)) {
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            change(day);
            Ok(())
        })
        .unwrap();
        app.update();
    }

    #[test]
    fn the_latest_news_is_at_the_top() {
        let folder = Folder::new("newsreel");
        let mut app = app();
        app.insert_resource(founded_game(&folder));
        app.update();
        let first = lines(&mut app);
        assert_eq!(
            first,
            [
                "Mara Voss arrives",
                "Aldoria founds Port Aldor, a city of 10,000 people",
                "Queen Mara Voss joins Aldoria",
                "Monarch is a new type of title",
                "The nation of Aldoria is founded",
            ]
        );

        // What is there already stays, and what happens again is only counted.
        let reel = find::<Reel>(&mut app);
        let row = |app: &App, index: usize| app.world().get::<Children>(reel).unwrap()[index];
        let last = row(&app, 0);
        app.world_mut().get_mut::<ScrollPosition>(reel).unwrap().0 = Vec2::Y;
        for (region, expected) in [
            (1, "Aldoria builds a path"),
            (2, "Aldoria builds a path  ×2"),
            (3, "Aldoria builds a path  ×3"),
        ] {
            let ends = [RoadEnd::Middle, RoadEnd::Border(9)];
            let path = Road::new(RoadKind::Path, region, ends);
            change(&mut app, |day| day.build_road(path, None).unwrap());
            let lines = lines(&mut app);
            assert_eq!((lines[0].as_str(), &lines[1..]), (expected, &first[..]));
        }
        assert_eq!(row(&app, 1), last);
        let scroll = app.world().get::<ScrollPosition>(reel).unwrap().0;
        assert_eq!(scroll, Vec2::ZERO);

        // Every day has its own.
        app.world_mut().resource_mut::<Game>().end_day().unwrap();
        app.update();
        let expected = [
            "The population of Aldoria grows by 160",
            "Aldoria takes in 10,000 coins",
            "Day 2 begins",
        ];
        assert_eq!(lines(&mut app), expected);
        change(&mut app, |day| day.newsreel.clear());
        assert_eq!(lines(&mut app), ["Nothing has happened today yet."]);
        change(&mut app, |day| day.claim_region(5).unwrap());
        assert_eq!(lines(&mut app), ["Aldoria claims a region"]);
    }

    #[test]
    fn dots_have_the_colors_of_the_countries() {
        let folder = Folder::new("newsreel-colors");
        let mut game = founded_game(&folder);
        game.end_day().unwrap();
        game.change(|day| {
            day.newsreel.truncate(1);
            Ok(())
        })
        .unwrap();
        let color = CountryColor::ALL[1];
        game.change(|day| day.found_country("Borduria", color))
            .unwrap();
        let dots = rows_of(game.day()).into_iter().map(|it| it.dot.unwrap());
        // Its founding, and that the player leads it now.
        let color = Color::from(color);
        assert_eq!(dots.collect::<Vec<_>>(), [BRASS, color, color]);
    }

    #[test]
    fn the_pill_hides_the_news() {
        let folder = Folder::new("newsreel-pill");
        let mut app = app();
        let [pill, reel, place] = [
            find::<Pill>(&mut app),
            find::<Reel>(&mut app),
            find::<Newsreel>(&mut app),
        ];
        let display = |app: &App, it| app.world().get::<Node>(it).unwrap().display;
        assert_eq!(display(&app, place), Display::None);
        assert_eq!(display(&app, reel), Display::None);

        app.insert_resource(founded_game(&folder));
        app.update();
        assert_eq!(display(&app, place), Display::Flex);
        for is_open in [true, false, true] {
            let expected = if is_open {
                Display::Flex
            } else {
                Display::None
            };
            assert_eq!(display(&app, reel), expected);
            assert_eq!(app.world().get::<Lit>(pill).is_some(), is_open);
            app.insert_resource(InputFocus::from_entity(pill));
            click(&mut app, pill);
            assert_eq!(app.world().resource::<InputFocus>().get(), None);
        }
    }
}
