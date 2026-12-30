//! The current day, in the middle of the header. A click on it opens a calendar of the year, and
//! that is where the player goes on to the next day. `forecast.rs` says there what that one brings.
//! No key ends a day, because there is no way back.
//!
//! While the day can't end, the button glows yellow, and says why when the cursor is on it.

use bevy::{
    input_focus::tab_navigation::TabIndex, picking::hover::Hovered, prelude::*,
    ui_widgets::Activate,
};
use world_view_bevy::widgets::{
    BRASS, INK, LINE, Look, MUTED, PAPER, WARNING, Warned, bold, button, chevron, inner_glow,
    popup_below, text,
};

use crate::{
    calendar::{DAYS_PER_MONTH, Date, MONTHS_PER_YEAR},
    day::Missing,
    forecast::spawn_forecast,
    game::Game,
    menus::{Menu, ShowMenus, spawn_menu},
};

/// How wide the calendar is, and a day in it, in window pixels.
const WIDTH: f32 = 316.0;
const CELL: f32 = 25.0;

/// How much of the height of the window it takes at most, so that the button is always in it. If
/// there is more to say about tomorrow, that part scrolls.
const HIGHEST: f32 = 86.0;

/// How many days there are in a row.
const ROW: u32 = 10;

pub struct DayMenuPlugin;

impl Plugin for DayMenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                lock_menu.run_if(resource_exists::<Game>).before(ShowMenus),
                (warn, show_reason)
                    .chain()
                    .after(ShowMenus)
                    .run_if(resource_exists::<Game>),
                show_day.run_if(resource_exists_and_changed::<Game>),
            ),
        );
    }
}

#[derive(Component)]
pub struct DayMenu;

/// What the texts in the menu are about.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Label {
    /// The whole day, on the pill.
    Day,
    Year,
    Month,
    /// What the button does.
    Next,
    /// Why the next day couldn't begin.
    Problem,
    /// The same, under the pill.
    Reason,
}

/// What is under the pill while the cursor is on it, if the day can't end.
#[derive(Component)]
struct Tip;

/// The light in the pill.
#[derive(Component)]
struct Glow;

/// A part of the calendar, with its number.
#[derive(Component, Clone, Copy)]
enum Part {
    Month(u32),
    Day(u32),
}

pub fn spawn_day_menu(header: &mut ChildSpawnerCommands) {
    spawn_menu(
        header,
        DayMenu,
        popup_below(WIDTH, vh(HIGHEST)),
        |pill| {
            pill.spawn((Glow, inner_glow()));
            pill.spawn((Label::Day, text("", 13.0, PAPER)));
            pill.spawn(chevron());
            spawn_tip(pill);
        },
        fill_calendar,
    );
}

fn spawn_tip(pill: &mut ChildSpawnerCommands) {
    // It is wider than the pill, and centered under it.
    let place = Node {
        display: Display::None,
        position_type: PositionType::Absolute,
        left: percent(50),
        top: percent(100),
        width: px(WIDTH),
        margin: UiRect {
            left: px(-WIDTH / 2.0),
            top: px(10),
            ..default()
        },
        justify_content: JustifyContent::Center,
        ..default()
    };
    let tip = Node {
        padding: UiRect::axes(px(12), px(8)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(8)),
        ..default()
    };
    let colors = (BackgroundColor(INK), BorderColor::all(BRASS));
    pill.spawn((Tip, place, Pickable::IGNORE))
        .with_children(|place| {
            place.spawn((tip, colors, Pickable::IGNORE)).with_child((
                Label::Reason,
                text("", 13.0, PAPER),
                Pickable::IGNORE,
            ));
        });
}

/// Says why the day can't end at the moment, if that is so.
fn reason(game: &Game) -> Option<String> {
    if game.is_picture() {
        return Some("This is a replay. Leave it to go on with the game.".into());
    }
    let missing = game.day().missing().map(|it| match it {
        Missing::Country => "Found a country first.",
        Missing::Person => "Your country needs a leader first.",
        Missing::City => "Your country needs a city first.",
        Missing::Place(_) => "Your leader needs a place on the map first.",
    });
    missing.map(Into::into).or_else(|| game.unfinished())
}

/// Makes the pill glow while the day can't end.
fn warn(
    game: Res<Game>,
    labels: Query<(&Label, &ChildOf)>,
    warned: Query<(), With<Warned>>,
    mut words: Query<(&Label, &mut Text)>,
    mut glow: Single<&mut Node, With<Glow>>,
    mut commands: Commands,
) {
    let reason = reason(&game);
    let display = match reason {
        Some(_) => Display::Flex,
        None => Display::None,
    };
    if glow.display != display {
        glow.display = display;
    }
    for (_, pill) in labels.iter().filter(|it| *it.0 == Label::Day) {
        match (reason.is_some(), warned.contains(pill.parent())) {
            (true, false) => _ = commands.entity(pill.parent()).insert(Warned),
            (false, true) => _ = commands.entity(pill.parent()).remove::<Warned>(),
            _ => {}
        }
    }
    let reason = Text(reason.unwrap_or_default());
    for (_, mut words) in words.iter_mut().filter(|it| *it.0 == Label::Reason) {
        words.set_if_neq(reason.clone());
    }
}

/// The open menu is in the same place, and it also says what is wrong.
fn show_reason(
    menu: Single<(&Menu, &Hovered), With<DayMenu>>,
    reasons: Query<(&Label, &Text)>,
    mut tip: Single<&mut Node, With<Tip>>,
) {
    let (menu, is_hovered) = *menu;
    let mut reasons = reasons.iter().filter(|it| *it.0 == Label::Reason);
    let is_shown = is_hovered.get() && !menu.is_open && reasons.any(|it| !it.1.0.is_empty());
    let display = if is_shown {
        Display::Flex
    } else {
        Display::None
    };
    if tip.display != display {
        tip.display = display;
    }
}

fn fill_calendar(popup: &mut ChildSpawnerCommands) {
    let row = |space: f32| Node {
        margin: UiRect::top(px(space)),
        justify_content: JustifyContent::SpaceBetween,
        align_items: AlignItems::Center,
        ..default()
    };
    popup.spawn(row(0.0)).with_children(|top| {
        top.spawn((Label::Year, bold("", 17.0, PAPER)));
        top.spawn((Label::Month, text("", 13.0, MUTED)));
    });
    popup.spawn(row(9.0)).with_children(|months| {
        for month in 1..=MONTHS_PER_YEAR {
            let node = Node {
                width: px(CELL),
                height: px(4),
                border_radius: BorderRadius::MAX,
                ..default()
            };
            months.spawn((Part::Month(month), node, BackgroundColor(MUTED)));
        }
    });
    for first in (1..=DAYS_PER_MONTH).step_by(ROW as usize) {
        let space = if first == 1 { 12.0 } else { 4.0 };
        popup.spawn(row(space)).with_children(|days| {
            for day in first..first + ROW {
                let node = Node {
                    width: px(CELL),
                    height: px(CELL),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(6)),
                    ..default()
                };
                days.spawn((
                    Part::Day(day),
                    node,
                    BackgroundColor(Color::NONE),
                    BorderColor::all(LINE),
                ))
                .with_child(text(day.to_string(), 12.0, MUTED));
            }
        });
    }
    spawn_forecast(popup);
    let mut next = popup.spawn(button(Look::Primary));
    // Without this, no key can get to it.
    next.remove::<TabIndex>()
        .with_child((Label::Next, bold("", 14.0, INK)))
        .observe(begin_next_day);
    next.entry::<Node>()
        .and_modify(|mut node| node.margin = UiRect::top(px(14)));
    popup.spawn((Label::Problem, text("", 13.0, WARNING), Node::default()));
}

fn begin_next_day(
    _: On<Activate>,
    mut game: ResMut<Game>,
    mut menu: Single<&mut Menu, With<DayMenu>>,
    mut labels: Query<(&Label, &mut Text)>,
) {
    let problem = match game.end_day() {
        Ok(()) => {
            menu.is_open = false;
            String::new()
        }
        Err(why) => why,
    };
    for (_, mut words) in labels.iter_mut().filter(|it| *it.0 == Label::Problem) {
        words.0.clone_from(&problem);
    }
}

/// Before the first day can end, the player needs everything to begin with. In a replay, no day
/// can.
fn lock_menu(game: Res<Game>, mut menu: Single<&mut Menu, With<DayMenu>>) {
    let is_locked = game.day().missing().is_some() || game.is_picture();
    if menu.is_locked != is_locked {
        menu.is_locked = is_locked;
    }
}

/// What the button for the next day says.
fn next_caption(today: Date) -> String {
    let next = today.next();
    if next.year != today.year {
        format!("Start year {}", next.year)
    } else if next.month != today.month {
        format!("Start month {}", next.month)
    } else {
        format!("Start day {}", next.day)
    }
}

fn show_day(
    game: Res<Game>,
    mut labels: Query<(&Label, &mut Text)>,
    mut parts: Query<(
        &Part,
        &mut BackgroundColor,
        Option<&mut BorderColor>,
        Option<&Children>,
    )>,
    mut numbers: Query<&mut TextColor>,
    mut was_unfinished: Local<bool>,
) {
    let today = game.day().date;
    let unfinished = game.unfinished();
    let Date { year, month, day } = today;
    for (label, mut words) in &mut labels {
        words.0 = match label {
            Label::Day => format!("Year {year}  \u{b7}  Month {month}  \u{b7}  Day {day}"),
            Label::Year => format!("Year {year}"),
            Label::Month => format!("Month {month} of {MONTHS_PER_YEAR}"),
            Label::Next => next_caption(today),
            Label::Reason => continue,
            Label::Problem => {
                match (&unfinished, *was_unfinished) {
                    (Some(why), _) => words.0.clone_from(why),
                    (None, true) => words.0.clear(),
                    // It can still be about something else.
                    (None, false) => {}
                }
                continue;
            }
        };
    }
    *was_unfinished = unfinished.is_some();
    for (part, mut fill, edge, children) in &mut parts {
        let (color, line, number) = match *part {
            Part::Month(it) if it == month => (BRASS, BRASS, BRASS),
            Part::Month(it) if it < month => (BRASS.with_alpha(0.4), LINE, MUTED),
            Part::Month(_) => (MUTED.with_alpha(0.2), LINE, MUTED),
            Part::Day(it) if it == day => (BRASS, BRASS, INK),
            Part::Day(it) if it < day => {
                let faint = MUTED.with_alpha(0.55);
                (BRASS.with_alpha(0.1), Color::NONE, faint)
            }
            Part::Day(_) => (Color::NONE, LINE, PAPER),
        };
        fill.0 = color;
        if let Some(mut edge) = edge {
            *edge = BorderColor::all(line);
        }
        for child in children.into_iter().flatten() {
            if let Ok(mut color) = numbers.get_mut(*child) {
                color.0 = number;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::{input_focus::InputFocus, ui::InteractionDisabled};

    use super::*;
    use crate::{
        battle_saves::SavedBattle, data_folder::tests::Folder, game::tests::founded_game,
        menus::MenusPlugin,
    };

    fn app(game: Game) -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .insert_resource(game)
            .add_plugins((MenusPlugin, DayMenuPlugin))
            .add_systems(Startup, |mut commands: Commands| {
                commands.spawn_empty().with_children(spawn_day_menu);
            });
        app.update();
        app.update();
        app
    }

    fn label(app: &mut App, label: Label) -> (Entity, String) {
        let world = app.world_mut();
        let mut labels = world.query::<(&Label, &Text, &ChildOf)>();
        let found = labels.iter(world).find(|it| *it.0 == label);
        let (_, words, parent) = found.unwrap();
        (parent.parent(), words.0.clone())
    }

    /// Clicks on the button with this label.
    fn click(app: &mut App, on: Label) {
        let entity = label(app, on).0;
        app.world_mut().trigger(Activate { entity });
        app.update();
    }

    fn is_open(app: &mut App) -> bool {
        let world = app.world_mut();
        let mut menus = world.query_filtered::<&Menu, With<DayMenu>>();
        menus.single(world).unwrap().is_open
    }

    #[test]
    fn a_click_starts_the_next_day() {
        let folder = Folder::new("day-menu");
        let mut app = app(founded_game(&folder));
        let shown = |app: &mut App| label(app, Label::Day).1.replace("  \u{b7}  ", ", ");
        assert_eq!(shown(&mut app), "Year 1, Month 1, Day 1");
        for day in 2..=20 {
            click(&mut app, Label::Day);
            assert!(is_open(&mut app));
            assert_eq!(label(&mut app, Label::Next).1, format!("Start day {day}"));
            click(&mut app, Label::Next);
            assert!(!is_open(&mut app));
        }
        assert_eq!(shown(&mut app), "Year 1, Month 1, Day 20");
        assert_eq!(label(&mut app, Label::Next).1, "Start month 2");
        click(&mut app, Label::Next);
        assert_eq!(shown(&mut app), "Year 1, Month 2, Day 1");
        let day = Game::open(&folder.0).unwrap().day().date;
        assert_eq!(day.to_string(), "year 1, month 2, day 1");

        let last = Date {
            year: 3,
            month: 10,
            day: 20,
        };
        assert_eq!(next_caption(last), "Start year 4");
        // The Tab key doesn't get to the button.
        let next = label(&mut app, Label::Next).0;
        assert!(app.world().get::<TabIndex>(next).is_none());
    }

    #[test]
    fn it_says_why_a_day_cannot_end() {
        let folder = Folder::new("day-warned");
        let mut app = app(Game::open(&folder.0).unwrap());
        let state = |app: &mut App, is_hovered: bool| {
            let pill = label(app, Label::Day).0;
            let world = app.world_mut();
            let mut menus = world.query_filtered::<Entity, With<DayMenu>>();
            let menu = menus.single(world).unwrap();
            world.entity_mut(menu).insert(Hovered(is_hovered));
            app.update();
            let world = app.world_mut();
            let mut tips = world.query_filtered::<&Node, With<Tip>>();
            let is_shown = tips.single(world).unwrap().display == Display::Flex;
            let is_warned = world.get::<Warned>(pill).is_some();
            let mut glows = world.query_filtered::<&Node, With<Glow>>();
            let glows = glows.single(world).unwrap().display == Display::Flex;
            assert_eq!(glows, is_warned);
            (is_warned, is_shown.then(|| label(app, Label::Reason).1))
        };
        let expected = "Found a country first.".to_owned();
        assert_eq!(state(&mut app, false), (true, None));
        assert_eq!(state(&mut app, true), (true, Some(expected)));

        let mut game = founded_game(&folder);
        let picture = game.picture(game.day().clone());
        app.insert_resource(picture);
        app.update();
        assert!(state(&mut app, true).1.unwrap().contains("replay"));

        let battle = |is_resolved| SavedBattle {
            region: 5,
            is_resolved,
            round: 1,
            attacks: 0,
            name: None,
            winner: None,
            countries: Vec::new(),
            turn: game.day().player.unwrap(),
            scale: 5.0,
            units: Vec::new(),
        };
        let [open, resolved] = [false, true].map(battle);
        let mut day = game.day().clone();
        day.battles.push(open);
        // Only a picture can have a battle without units, so this is about what the game says.
        assert!(game.picture(day.clone()).unfinished().is_some());
        day.battles = vec![resolved];
        assert_eq!(game.picture(day).unfinished(), None);

        // On all other days, there is nothing to say.
        game.change(|_| Ok(())).unwrap();
        app.insert_resource(game);
        app.update();
        assert_eq!(state(&mut app, true), (false, None));
    }

    #[test]
    fn days_wait_for_the_beginning() {
        let folder = Folder::new("early");
        let mut app = app(Game::open(&folder.0).unwrap());
        let pill = label(&mut app, Label::Day).0;
        let is_disabled = |app: &App| app.world().get::<InteractionDisabled>(pill).is_some();
        assert!(is_disabled(&app));
        app.insert_resource(founded_game(&folder));
        app.update();
        assert!(!is_disabled(&app));
    }

    #[test]
    fn the_day_stays_if_it_cannot_be_saved() {
        let folder = Folder::new("full");
        let mut app = app(founded_game(&folder));
        let saves = crate::data_folder::saves(&folder.0);
        std::fs::remove_dir_all(&saves).unwrap();
        std::fs::write(&saves, "").unwrap();
        click(&mut app, Label::Day);
        click(&mut app, Label::Next);
        assert!(is_open(&mut app));
        let problem = label(&mut app, Label::Problem).1;
        assert!(problem.contains("couldn't be saved"), "{problem}");
        assert_eq!(app.world().resource::<Game>().day().date, Date::FIRST);
    }
}
