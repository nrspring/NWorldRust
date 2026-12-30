//! Claiming regions. When somebody of the player's country comes to a region that belongs to
//! nobody, a card asks whether their country should have it, and the map shows which one that is.
//! There is no hurry: until the player answers, everything else goes on.

use bevy::{prelude::*, ui_widgets::Activate};
use world_view_bevy::{
    Step,
    controls::Keys,
    map::WorldMap,
    models::Model,
    region::RegionId,
    region_view::RegionView,
    widgets::{INK, Look, MUTED, PAPER, WARNING, bold, button, text},
};

use crate::{
    battle::PutAway,
    battle_report::in_sentence,
    cards::{spawn_buttons, spawn_low_card, spawn_low_title},
    colors::CountryColor,
    day::{Country, Day},
    dialogs::DialogKeys,
    flag::small_flag,
    founding::{self, Founding},
    game::{Game, can_change},
    ground,
    menus::{Menu, ShowMenus},
    people::{ShowPeople, Somebody},
    radial::Selected,
    units::Unit,
    walks::Walk,
};

/// How far somebody has to get into a region on their way through it, in map pixels. Those that
/// they only touch don't count, unless they stay there.
const DEEP: f32 = 0.5;

pub struct ClaimsPlugin;

impl Plugin for ClaimsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Questions>()
            .add_systems(
                Update,
                (
                    // Everything else that this key closes goes first.
                    use_key
                        .before(Step::Navigate)
                        .before(ShowMenus)
                        .before(DialogKeys),
                    (notice, ask)
                        .chain()
                        .after(Step::Navigate)
                        .after(ShowPeople)
                        .before(Step::Draw),
                )
                    .run_if(can_change)
                    .run_if(resource_exists::<WorldMap>),
            )
            .add_observer(answer)
            .add_observer(put_away);
    }
}

/// The regions where somebody has been since they last stood still. The last one is where they are.
/// It is empty for somebody who has just come to the map.
#[derive(Component, Default)]
pub struct Visited(Vec<u16>);

/// Somebody has come to a region that belongs to nobody.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Question {
    region: u16,
    who: Unit,
}

impl Question {
    /// Whether it still makes sense to ask that. Somebody else can have the region now, and the
    /// player can lead another country.
    fn is_open(&self, day: &Day) -> bool {
        let country = day.unit(self.who).map(|it| it.country);
        country.is_some() && country == day.player && day.owner_of(self.region).is_none()
    }
}

/// What the player still has to answer. The first one is on the card.
#[derive(Resource, Default)]
struct Questions(Vec<Question>);

/// The card with a question, and the color of the flag on it.
#[derive(Component, PartialEq)]
struct Card(Question, CountryColor);

/// What it says on the card.
#[derive(Component)]
struct Words;

/// Whether the player wants to have the region that the card is about.
#[derive(Event)]
struct Answer(bool);

/// Finds out who has come to another region.
fn notice(
    map: Res<WorldMap>,
    mut figures: Query<(Entity, &Somebody, &Model, Has<Walk>, Option<&mut Visited>)>,
    mut questions: ResMut<Questions>,
    mut commands: Commands,
) {
    for (figure, who, model, is_walking, visited) in &mut figures {
        let region = match is_walking {
            true => region_around(&map, model.place),
            false => ground::region_at(&map, model.place),
        };
        let Some(mut visited) = visited else {
            // They have been here since before the game was opened.
            let visited = Visited(region.into_iter().collect());
            commands.entity(figure).insert(visited);
            continue;
        };
        let Some(region) = region else {
            continue;
        };
        let question = Question { region, who: who.0 };
        let is_new = !visited.0.contains(&region);
        if is_new && questions.0.iter().all(|it| it.region != region) {
            questions.0.push(question);
        }
        if !is_walking && *visited.0 != [region] {
            visited.0 = vec![region];
        } else if is_new {
            visited.0.push(region);
        }
    }
}

/// The region at a place, if that is also the one everywhere close to it.
fn region_around(map: &WorldMap, place: Vec2) -> Option<u16> {
    let region = ground::region_at(map, place);
    let sides = [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y];
    let is_same = |side| ground::region_at(map, place + DEEP * side) == region;
    region.filter(|_| sides.into_iter().all(is_same))
}

/// Shows the first question, one after the other. They wait while the player builds something,
/// because there can be another card for that.
fn ask(
    game: Res<Game>,
    founding: Res<Founding>,
    cards: Query<(Entity, &Card)>,
    mut questions: ResMut<Questions>,
    mut view: ResMut<RegionView>,
    mut commands: Commands,
) {
    let day = game.day();
    if questions.0.iter().any(|it| !it.is_open(day)) {
        questions.0.retain(|it| it.is_open(day));
    }
    let question = questions.0.first().filter(|_| founding.step.is_none());
    let wanted = question.and_then(|it| Some((*it, day.unit(it.who)?, day.country()?)));

    let offered = wanted.as_ref().and_then(|(question, _, country)| {
        let region = RegionId::from_raw(question.region)?;
        Some((region, country.color.into()))
    });
    // While the player gives names to regions, this is for the one that they point at.
    if view.offered != offered && founding.step != Some(founding::Step::Names) {
        view.offered = offered;
    }

    let card = wanted.as_ref();
    let card = card.map(|(question, _, country)| Card(*question, country.color));
    let mut is_there = false;
    for (entity, shown) in &cards {
        if Some(shown) == card.as_ref() {
            is_there = true;
        } else {
            commands.entity(entity).despawn();
        }
    }
    if let (Some(card), Some((_, unit, country))) = (card.filter(|_| !is_there), wanted) {
        let region = day.region_name(card.0.region);
        spawn_question(&mut commands, card, unit.name, region, country);
    }
}

/// The questions are asked again after the battle or the replay.
fn put_away(_: On<PutAway>, cards: Query<Entity, With<Card>>, mut commands: Commands) {
    for card in &cards {
        commands.entity(card).despawn();
    }
}

fn spawn_question(
    commands: &mut Commands,
    card: Card,
    unit: &str,
    region: Option<&str>,
    country: &Country,
) {
    let row = Node {
        margin: UiRect::top(px(7)),
        align_items: AlignItems::Center,
        column_gap: px(11),
        ..default()
    };
    // It takes all of the room next to the flag, and goes on in the next line.
    let words = Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        min_width: px(0),
        ..default()
    };
    let place = match region {
        Some(name) => format!("{}, which belongs to nobody", in_sentence(name)),
        None => "a region that belongs to nobody".into(),
    };
    let question = format!(
        "{unit} has come to {place}. Should it belong to {}?",
        country.name
    );
    spawn_low_card(commands, card, (), |card| {
        spawn_low_title(card, None, "Claim this region?");
        card.spawn(row).with_children(|row| {
            row.spawn(small_flag(country.color, 19.0));
            row.spawn((Words, text(question, 14.0, MUTED), words));
        });
        spawn_buttons(card, 12.0, |row| {
            row.spawn(button(Look::Quiet))
                .with_child(text("Not now", 14.0, PAPER))
                .observe(|_: On<Activate>, mut commands: Commands| commands.trigger(Answer(false)));
            row.spawn(button(Look::Primary))
                .with_child(bold("Claim it", 14.0, INK))
                .observe(|_: On<Activate>, mut commands: Commands| commands.trigger(Answer(true)));
        });
    });
}

/// The Escape key says no, unless there is something else that it closes.
fn use_key(
    keys: Keys,
    cards: Query<(), With<Card>>,
    selected: Res<Selected>,
    menus: Query<&Menu>,
    mut commands: Commands,
) {
    let is_busy = selected.0.is_some() || menus.iter().any(|it| it.is_open);
    if !cards.is_empty() && !is_busy && keys.just_pressed(KeyCode::Escape) {
        commands.trigger(Answer(false));
    }
}

fn answer(
    answer: On<Answer>,
    mut questions: ResMut<Questions>,
    mut game: ResMut<Game>,
    mut words: Query<(&mut Text, &mut TextColor), With<Words>>,
) {
    let Some(Question { region, .. }) = questions.0.first().copied() else {
        return;
    };
    if answer.0
        && let Err(why) = game.change(|day| day.claim_region(region))
    {
        for (mut words, mut color) in &mut words {
            words.0.clone_from(&why);
            color.0 = WARNING;
        }
        return;
    }
    questions.0.remove(0);
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::{input_focus::InputFocus, time::Real};
    use world_view_bevy::region::RegionKind;

    use super::*;
    use crate::{
        buildings::tests::wooded_map,
        data_folder::tests::Folder,
        dialogs::tests::{click, find, words_in},
        founding::{
            self,
            tests::{app_on, click_at, day, press_on_map},
        },
        game::tests::founded_game,
    };

    /// The regions in these tests are next to each other, from west to east, and this wide.
    const WIDTH: f32 = 50.0;

    fn region(number: usize) -> u16 {
        RegionId::new(RegionKind::Land, number).raw()
    }

    /// The middle of a region.
    fn middle(number: usize) -> Vec2 {
        Vec2::new(WIDTH * (number as f32 - 0.5), 40.0)
    }

    /// The first region belongs to Aldoria because of its city. Its leader is there.
    fn claims_app(folder: &Folder) -> App {
        let mut game = founded_game(folder);
        game.change(|day| {
            day.cities[0].region = Some(region(1));
            day.people[0].place = Some(middle(1).into());
            Ok(())
        })
        .unwrap();
        app_on(folder, wooded_map)
    }

    fn change(app: &mut App, change: impl FnOnce(&mut Day)) {
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            change(day);
            Ok(())
        })
        .unwrap();
        app.update();
        app.update();
    }

    /// Lets the leader walk through these places, until they are there.
    fn walk(app: &mut App, places: &[Vec2]) {
        let goal = *places.last().unwrap();
        let figure = find::<Somebody>(app);
        let from = app.world().get::<Model>(figure).unwrap().place;
        let places = [from].iter().chain(places).copied().collect();
        let mut figure = app.world_mut().entity_mut(figure);
        figure.insert(Walk::new(places, Vec::new()));
        change(app, |day| day.people[0].place = Some(goal.into()));
        for _ in 0..300 {
            let mut time = app.world_mut().resource_mut::<Time<Real>>();
            time.advance_by(Duration::from_millis(20));
            app.update();
        }
        let figure = find::<Somebody>(app);
        assert!(app.world().get::<Walk>(figure).is_none());
    }

    /// The region that the card and the map ask about.
    fn asked(app: &mut App) -> Option<u16> {
        let world = app.world_mut();
        let mut cards = world.query::<&Card>();
        assert!(cards.iter(world).count() <= 1);
        let region = cards.iter(world).next().map(|it| it.0.region);
        let offered = world.resource::<RegionView>().offered;
        assert_eq!(offered.map(|it| it.0.raw()), region);
        region
    }

    /// Clicks on a button of the card.
    fn press(app: &mut App, caption: &str) {
        let world = app.world_mut();
        let mut captions = world.query::<(&Text, &ChildOf)>();
        let found = captions.iter(world).find(|it| it.0.0 == caption);
        let button = found.unwrap().1.parent();
        click(app, button);
    }

    #[test]
    fn asks_about_regions_that_nobody_has() {
        let folder = Folder::new("claims");
        let mut app = claims_app(&folder);
        assert_eq!(asked(&mut app), None);
        // Nobody has to be asked about their own region.
        walk(&mut app, &[middle(1) + 5.0]);
        assert_eq!(asked(&mut app), None);

        walk(&mut app, &[middle(2)]);
        assert_eq!(asked(&mut app), Some(region(2)));
        let card = find::<Card>(&mut app);
        let words = words_in(&mut app, card);
        assert!(words[1].contains("Mara Voss") && words[1].contains("Aldoria"));
        assert_eq!(day(&app).owner_of(region(2)), None);
        press(&mut app, "Claim it");
        assert_eq!(asked(&mut app), None);
        let aldoria = day(&app).player;
        let owner = |app: &App| day(app).owner_of(region(2)).map(|it| it.id);
        assert_eq!(owner(&app), aldoria);
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        walk(&mut app, &[middle(1)]);
        walk(&mut app, &[middle(2)]);
        assert_eq!(asked(&mut app), None);
        // The arrow keys are still for the map.
        assert_eq!(app.world().resource::<InputFocus>().get(), None);
    }

    #[test]
    fn the_player_can_say_no() {
        let folder = Folder::new("no-claims");
        let mut app = claims_app(&folder);
        let before = day(&app).claims.clone();
        walk(&mut app, &[middle(2)]);
        press(&mut app, "Not now");
        assert_eq!(asked(&mut app), None);
        // It doesn't ask again until somebody comes there again.
        walk(&mut app, &[middle(2) + 5.0]);
        assert_eq!(asked(&mut app), None);
        walk(&mut app, &[middle(1)]);
        walk(&mut app, &[middle(2)]);
        assert_eq!(asked(&mut app), Some(region(2)));

        // The key closes the labels first.
        let mara = day(&app).people[0].id;
        let labels = Some(crate::subject::Subject::Unit(Unit::Person(mara)));
        app.world_mut().resource_mut::<Selected>().0 = labels;
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(app.world().resource::<Selected>().0, None);
        assert_eq!(asked(&mut app), Some(region(2)));
        press_on_map(&mut app, KeyCode::Escape);
        assert_eq!(asked(&mut app), None);
        assert_eq!(day(&app).claims, before);
    }

    #[test]
    fn asks_about_every_region_on_the_way() {
        let folder = Folder::new("claims-on-the-way");
        let mut app = claims_app(&folder);
        // This only touches the second region.
        let border = Vec2::new(WIDTH, 40.0);
        walk(&mut app, &[border + Vec2::new(0.3, 0.0), middle(1)]);
        assert_eq!(asked(&mut app), None);
        // Whoever stays there is in it.
        walk(&mut app, &[border + Vec2::new(0.3, 0.0)]);
        assert_eq!(asked(&mut app), Some(region(2)));
        press(&mut app, "Not now");

        walk(&mut app, &[middle(1)]);
        // Going back and forth is only one visit.
        walk(&mut app, &[middle(2), middle(1), middle(2), middle(3)]);
        for number in [2, 3] {
            assert_eq!(asked(&mut app), Some(region(number)));
            press(&mut app, "Claim it");
        }
        assert_eq!(asked(&mut app), None);
        assert_eq!(day(&app).claims.len(), 2);
    }

    #[test]
    fn some_questions_go_away() {
        let folder = Folder::new("claims-gone");
        let mut app = claims_app(&folder);
        walk(&mut app, &[middle(2)]);
        assert_eq!(asked(&mut app), Some(region(2)));
        // It waits while the player builds something.
        let build = |app: &mut App, step| {
            app.world_mut().resource_mut::<Founding>().step = step;
            app.update();
            app.update();
        };
        build(&mut app, Some(founding::Step::Site));
        assert_eq!(asked(&mut app), None);
        build(&mut app, None);
        assert_eq!(asked(&mut app), Some(region(2)));

        let red = CountryColor::numbered(0);
        change(&mut app, |day| day.found_country("Borduria", red).unwrap());
        assert_eq!(asked(&mut app), None);
        // Somebody of another country doesn't claim anything for this one.
        walk(&mut app, &[middle(1)]);
        walk(&mut app, &[middle(2)]);
        assert_eq!(asked(&mut app), None);
        change(&mut app, |day| {
            day.claim_region(region(3)).unwrap();
            day.choose_country(day.countries[0].id).unwrap();
        });
        walk(&mut app, &[middle(3)]);
        assert_eq!(asked(&mut app), None);
    }

    #[test]
    fn asks_about_where_somebody_is_placed() {
        let folder = Folder::new("claims-placing");
        let mut app = claims_app(&folder);
        let mut tom = None;
        change(&mut app, |day| {
            let id = day.add_person("Tom Hale", "General", "Army");
            tom = Some(founding::Step::Place(id.unwrap()));
        });
        app.world_mut().resource_mut::<Founding>().step = tom;
        app.update();
        app.update();
        click_at(&mut app, middle(3));
        assert_eq!(app.world().resource::<Founding>().step, None);
        assert_eq!(asked(&mut app), Some(region(3)));
        let card = find::<Card>(&mut app);
        assert!(words_in(&mut app, card)[1].contains("Tom Hale"));
    }
}
