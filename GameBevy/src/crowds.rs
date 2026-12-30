//! What the names over units say at which distance, and which of them are one name. From close up,
//! everybody has their whole name. Further away, there is only a count or a kind of ship, and very
//! far away, only armies and fleets have anything. Units of one country whose names would crowd each
//! other share one, and a click on it opens a list of them. `people.rs` puts the names where they
//! belong.

use bevy::{
    prelude::*,
    ui_widgets::{Activate, ScrollArea},
};
use world_view_bevy::widgets::{Look, PAPER, button, text};

use crate::{
    cards::column,
    day::Day,
    dialogs::{Close, grouped, spawn_close, spawn_dialog, spawn_heading, spawn_unit_row},
    game::Game,
    ids::CountryId,
    news::counted,
    radial::Selected,
    ships::ShipKind,
    subject::Subject,
    units::{Info, Means, Unit},
};

/// From this many window pixels per map pixel on, names are whole.
const NEAR: f32 = 14.0;

/// Names that would be closer to each other than this become one, in window pixels.
const CLOSE: Vec2 = Vec2::new(120.0, 34.0);

/// How many of them the box at the cursor lists at most.
const MOST_LISTED: usize = 8;

/// How wide the dialog with the list is, in window pixels.
const WIDTH: f32 = 470.0;

/// How far away somebody is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Range {
    Near,
    Middle,
    Far,
}

impl Range {
    /// `is_far` says that the figure is too far away to be made out, and `scale` how many window
    /// pixels a map pixel has where it is.
    pub fn of(is_far: bool, scale: f32) -> Self {
        match (is_far, scale >= NEAR) {
            (true, _) => Self::Far,
            (false, true) => Self::Near,
            (false, false) => Self::Middle,
        }
    }

    /// Whether a unit has a name from there.
    pub fn shows(self, unit: Unit) -> bool {
        self != Self::Far || matches!(unit, Unit::Army(_))
    }
}

/// Somebody who could have a name.
#[derive(Clone, Copy)]
pub struct Candidate {
    pub unit: Unit,
    pub country: CountryId,
    /// Where their head is in the window.
    pub head: Vec2,
    pub range: Range,
}

/// Those who share a name. The first one is where that is.
#[derive(Clone, Debug, PartialEq)]
pub struct Crowd {
    pub units: Vec<Unit>,
    pub range: Range,
}

/// Puts them together. The nearest ones have to come first. Armies and fleets are where a name is
/// before anybody else, then individuals, troops and ships.
pub fn gather(mut candidates: Vec<Candidate>) -> Vec<Crowd> {
    candidates.sort_by_key(|it| match it.unit {
        Unit::Army(_) => 0,
        Unit::Person(_) => 1,
        Unit::Troop(_) => 2,
        Unit::Ship(_) => 3,
    });
    let mut crowds: Vec<(Candidate, Crowd)> = Vec::new();
    for it in candidates {
        let is_close = |first: &Candidate| {
            let apart = (first.head - it.head).abs();
            first.country == it.country && apart.x < CLOSE.x && apart.y < CLOSE.y
        };
        match crowds.iter_mut().find(|(first, _)| is_close(first)) {
            Some((_, crowd)) => crowd.units.push(it.unit),
            None => {
                let crowd = Crowd {
                    units: vec![it.unit],
                    range: it.range,
                };
                crowds.push((it, crowd));
            }
        }
    }
    crowds.into_iter().map(|it| it.1).collect()
}

/// The groups that have more than one in them, as they are on the map at the moment.
#[derive(Resource, Default, PartialEq)]
pub struct Crowds(pub Vec<Crowd>);

impl Crowds {
    /// The one that has its name where this unit is, if that is for more than one.
    pub fn led_by(&self, unit: Unit) -> Option<&Crowd> {
        self.0.iter().find(|it| it.units.first() == Some(&unit))
    }
}

/// What a name says instead of the whole one, from further away.
fn short(day: &Day, info: &Info) -> String {
    match info.unit {
        Unit::Army(_) if matches!(info.means, Means::Water(_)) => info.what.clone(),
        Unit::Army(_) | Unit::Troop(_) => grouped(info.people.into()),
        Unit::Ship(id) => {
            let kind = day.ships.iter().find(|it| it.id == id).map(|it| it.kind);
            let kind = match kind {
                Some(ShipKind::Frigate) => "Frigate",
                Some(ShipKind::MediumWarship | ShipKind::LargeWarship) => "Warship",
                _ => "Transport",
            };
            kind.into()
        }
        Unit::Person(_) => info.name.into(),
    }
}

/// What the name of a crowd says. That can also be a single one.
pub fn words(day: &Day, crowd: &Crowd) -> String {
    let infos: Vec<_> = crowd.units.iter().filter_map(|it| day.unit(*it)).collect();
    let Some(first) = infos.first() else {
        return String::new();
    };
    if infos.len() == 1 {
        return match crowd.range {
            Range::Near => first.sign().into_owned(),
            Range::Middle | Range::Far => short(day, first),
        };
    }
    if infos.iter().all(|it| matches!(it.means, Means::Water(_))) {
        let ships = infos.iter().map(|it| match it.unit {
            Unit::Army(id) => day.ships_of(id).count(),
            _ => 1,
        });
        return counted(ships.sum(), "ship");
    }
    match crowd.range {
        Range::Near => format!("{} + {}", first.name, infos.len() - 1),
        Range::Middle | Range::Far => counted(infos.len(), "unit"),
    }
}

/// Everybody in a crowd, one in each line.
pub fn list(day: &Day, crowd: &Crowd) -> String {
    let infos = crowd.units.iter().filter_map(|it| day.unit(*it));
    let mut lines: Vec<_> = infos
        .take(MOST_LISTED)
        .map(|it| format!("{}  \u{b7}  {}", it.name, it.what))
        .collect();
    let more = crowd.units.len().saturating_sub(MOST_LISTED);
    if more > 0 {
        lines.push(format!("and {more} more"));
    }
    lines.join("\n")
}

/// The dialog with the list.
#[derive(Component)]
struct CrowdDialog;

/// The button that selects one of them.
#[derive(Component)]
struct Choose(Unit);

/// Opens the list of those who share a name.
pub fn open(In(crowd): In<Crowd>, game: Res<Game>, mut commands: Commands) {
    let day = game.day();
    let infos: Vec<_> = crowd.units.iter().filter_map(|it| day.unit(*it)).collect();
    let country = infos.first().and_then(|it| day.country_by(it.country));
    let title = words(day, &crowd);
    let size = Node {
        width: px(WIDTH),
        max_height: percent(90),
        padding: UiRect::all(px(24)),
        ..column(0.0)
    };
    spawn_dialog(&mut commands, CrowdDialog, size, |card| {
        spawn_heading(card, country.map(|it| it.color), &title);
        let list = Node {
            min_height: px(0),
            margin: UiRect::top(px(16)),
            overflow: Overflow::scroll_y(),
            ..column(7.0)
        };
        card.spawn((ScrollArea, list)).with_children(|list| {
            for unit in infos {
                spawn_unit_row(list, unit.name, &unit.what, |row| {
                    row.spawn((Choose(unit.unit), button(Look::Quiet)))
                        .with_child(text("Select", 14.0, PAPER))
                        .observe(choose);
                });
            }
        });
        spawn_close(card);
    });
}

fn choose(
    activate: On<Activate>,
    buttons: Query<&Choose>,
    mut selected: ResMut<Selected>,
    mut commands: Commands,
) {
    let Ok(Choose(unit)) = buttons.get(activate.event_target()) else {
        return;
    };
    selected.0 = Some(Subject::Unit(*unit));
    commands.trigger(Close);
}

#[cfg(test)]
mod tests {
    use world_view_bevy::camera::{Outlook, Shot, Viewpoint};

    use super::*;
    use crate::{
        coast::tests::{add_ship, at_sea},
        data_folder::tests::Folder,
        day::tests::SPOT,
        dialogs::tests::{click, is_open},
        founding::tests::{SIZE, app, day, map},
        game::tests::founded_game,
        ids::{ArmyId, ShipId},
        people::tests::load_figures,
    };

    fn candidate(unit: Unit, country: CountryId, x: f32, y: f32) -> Candidate {
        Candidate {
            unit,
            country,
            head: Vec2::new(x, y),
            range: Range::Near,
        }
    }

    #[test]
    fn those_who_are_close_share_a_name() {
        let [one, other] = [CountryId::new(), CountryId::new()];
        let [a, b, c, d] = [(); 4].map(|()| Unit::Ship(ShipId::new()));
        let army = Unit::Army(ArmyId::new());
        let found = gather(vec![
            candidate(a, one, 100.0, 100.0),
            candidate(b, one, 150.0, 110.0),
            candidate(c, other, 110.0, 100.0),
            candidate(d, one, 400.0, 100.0),
            candidate(army, one, 130.0, 100.0),
        ]);
        let found: Vec<_> = found.into_iter().map(|it| it.units).collect();
        // The army is where their name is, even though it came last.
        assert_eq!(found, [vec![army, a, b], vec![c], vec![d]]);
    }

    #[test]
    fn only_armies_and_fleets_have_a_name_from_very_far() {
        let ship = Unit::Ship(ShipId::new());
        assert_eq!(Range::of(false, 20.0), Range::Near);
        assert_eq!(Range::of(false, 5.0), Range::Middle);
        assert_eq!(Range::of(true, 2.0), Range::Far);
        assert!(Range::Middle.shows(ship) && !Range::Far.shows(ship));
        assert!(Range::Far.shows(Unit::Army(ArmyId::new())));
    }

    #[test]
    fn names_say_less_from_further_away() {
        let mut day = at_sea();
        let first = Unit::Ship(day.ships[0].id);
        let second = add_ship(&mut day, Vec2::new(125.0, 70.0));
        let says = |day: &Day, units: &[Unit], range| {
            let units = units.to_vec();
            words(day, &Crowd { units, range })
        };
        assert_eq!(says(&day, &[first], Range::Near), "Aurora");
        assert_eq!(says(&day, &[first], Range::Middle), "Warship");
        assert_eq!(says(&day, &[first, second], Range::Near), "2 ships");

        let troop = Unit::Troop(day.troops[0].id);
        let leader = Unit::Person(day.people[0].id);
        assert_eq!(says(&day, &[troop], Range::Middle), "1,000");
        assert_eq!(says(&day, &[leader, troop], Range::Near), "Mara Voss + 1");
        assert_eq!(says(&day, &[leader, troop], Range::Middle), "2 units");

        // A fleet counts as many ships as it has.
        let fleet = day.form_army(first, "1st Fleet", None).unwrap();
        day.join_army(second, fleet, [Some(1); 2]).unwrap();
        let third = add_ship(&mut day, Vec2::new(130.0, 70.0));
        let both = [Unit::Army(fleet), third];
        assert_eq!(says(&day, &both, Range::Far), "3 ships");
        let crowd = Crowd {
            units: both.to_vec(),
            range: Range::Near,
        };
        let expected = "1st Fleet  \u{b7}  2 ships\nAurora  \u{b7}  Medium warship";
        assert_eq!(list(&day, &crowd), expected);
    }

    #[test]
    fn one_of_a_crowd_can_be_chosen_from_the_list() {
        let folder = Folder::new("crowd");
        let mut game = founded_game(&folder);
        game.change(|day| day.raise_militia(day.cities[0].id, 100, SPOT + Vec2::X))
            .unwrap();
        drop(game);
        let mut app = app(&folder);
        load_figures(&mut app);
        // From far away, neither of them would have a name.
        app.update();
        assert_eq!(app.world().resource::<Crowds>().0, []);
        let mut viewpoint = Viewpoint::new(SIZE.as_vec2(), Vec2::new(1280.0, 720.0));
        viewpoint.fly_to(Shot {
            center: SPOT,
            height: 40.0,
        });
        for _ in 0..100 {
            viewpoint.advance(0.1, Vec2::ZERO, &Outlook::default(), &map());
        }
        app.insert_resource(viewpoint);
        app.update();
        app.update();

        let everybody = day(&app).clone();
        let leader = Unit::Person(everybody.people[0].id);
        let militia = Unit::Troop(everybody.troops[0].id);
        let crowd = app.world().resource::<Crowds>().led_by(leader).cloned();
        let crowd = crowd.unwrap();
        assert_eq!(crowd.units, [leader, militia]);

        app.world_mut().run_system_cached_with(open, crowd).unwrap();
        app.update();
        assert!(is_open(&mut app));
        let world = app.world_mut();
        let mut buttons = world.query::<(Entity, &Choose)>();
        let found = buttons.iter(world).find(|it| it.1.0 == militia);
        let button = found.unwrap().0;
        click(&mut app, button);
        assert!(!is_open(&mut app));
        let selected = app.world().resource::<Selected>().0;
        assert_eq!(selected, Some(Subject::Unit(militia)));
        // Whoever is selected isn't part of a crowd.
        app.update();
        assert_eq!(app.world().resource::<Crowds>().led_by(leader), None);
    }
}
