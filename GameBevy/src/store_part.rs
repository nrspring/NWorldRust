//! The part of a fort's dialog about its cannons and its ammunition, and about what those inside
//! carry. This is where the player moves all of that around. `fort_store.rs` has the rules for it.

use bevy::{prelude::*, ui_widgets::Activate};
use world_view_bevy::widgets::{MUTED, PAPER, WARNING, bold, text};

use crate::{
    arming_part::{PAIR, Step, spawn_row},
    cards::{Notice, column},
    day::{Building, Day},
    dialogs::{ShowParts, grouped},
    fort_store::{self, Good},
    game::Game,
    ids::{BuildingId, TroopId},
    news::counted,
    troops::Troop,
    units::Unit,
};

pub struct StorePartPlugin;

impl Plugin for StorePartPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            show_part
                .in_set(ShowParts)
                .run_if(any_with_component::<Part>)
                .run_if(resource_exists::<Game>),
        );
    }
}

/// This part of the dialog.
#[derive(Component)]
struct Part(BuildingId);

/// A button that changes how much there is of something.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
enum Change {
    /// In the store of the fort. The rest is with the country.
    Store(BuildingId, Good, Step),
    /// How many rounds a troop inside carries. The rest is in the store.
    Share(TroopId, Step),
    /// The same for the cannons of artillery.
    ShareCannons(TroopId, Step),
}

/// Adds this part to a dialog. It is filled in the next frame, and again whenever something has
/// changed.
pub fn spawn_store(dialog: &mut ChildSpawnerCommands, fort: BuildingId) {
    let node = Node {
        flex_shrink: 0.0,
        margin: UiRect::bottom(px(18)),
        ..column(7.0)
    };
    dialog.spawn((Part(fort), node));
}

/// How much there is after a click.
fn stored_after(fort: &Building, good: Good, step: Step) -> u64 {
    let most = good.of(fort_store::most(fort.size));
    let few = match good {
        Good::Cannon(_) => PAIR.into(),
        _ => most / 10,
    };
    step.after(good.of(fort.store), most, few)
}

/// The same for the rounds of a troop.
fn rounds_after(troop: &Troop, step: Step) -> u32 {
    let (left, most) = (troop.rounds_left(), troop.kind.most_rounds());
    step.after(left.into(), most.into(), 1) as u32
}

/// The same for the cannons of artillery.
fn cannons_after(troop: &Troop, step: Step) -> u32 {
    let most = troop.kind.cannons(troop.members);
    step.after(troop.cannons_left().into(), most.into(), PAIR.into()) as u32
}

fn show_part(game: Res<Game>, part: Single<(Entity, Ref<Part>)>, mut commands: Commands) {
    let (entity, part) = part.into_inner();
    if !part.is_added() && !game.is_changed() {
        return;
    }
    let day = game.day();
    let mut entity = commands.entity(entity);
    entity.despawn_children();
    let Some(fort) = day.building(part.0) else {
        return;
    };
    entity.with_children(|part| {
        part.spawn(bold("Cannons", 15.0, PAPER));
        spawn_goods(part, day, fort, &Good::CANNONS);
        spawn_title(part, "Ammunition");
        if let Some(rounds) = fort.rounds_in_store() {
            let rounds = counted(rounds as usize, "round");
            let words = format!("Enough for {rounds} with all cannons of the fort.");
            part.spawn(text(words, 13.0, MUTED));
        }
        spawn_goods(part, day, fort, &Good::AMMUNITION);
        spawn_garrison(part, day, fort);
    });
}

fn spawn_title(part: &mut ChildSpawnerCommands, words: &str) {
    let above = Node {
        margin: UiRect::top(px(18)),
        ..default()
    };
    part.spawn((bold(words, 15.0, PAPER), above));
}

/// The rows for some of what is in the store, and why the player can't change it.
fn spawn_goods(part: &mut ChildSpawnerCommands, day: &Day, fort: &Building, goods: &[Good]) {
    let most = fort_store::most(fort.size);
    let owner = day.owner_of_building(fort);
    let ours = owner.filter(|it| Some(it.id) == day.player);
    let result = day.check_store(fort.id, goods[0]);
    for good in goods.iter().copied().filter(|it| it.of(most) > 0) {
        let [now, room] = [fort.store, most].map(|it| good.of(it));
        let mut amount = format!("{} of {}", grouped(now), grouped(room));
        let left = ours.map_or(0, |it| good.of(it.stock));
        if ours.is_some() {
            amount += &format!("  \u{b7}  {} in stock", grouped(left));
        }
        let button_for = |step| {
            let after = stored_after(fort, good, step);
            let is_possible = result.is_ok() && (after < now || after > now && left > 0);
            let change = Change::Store(fort.id, good, step);
            ours.map(|_| (change, is_possible))
        };
        spawn_row(part, good.name(), amount, button_for, |button| {
            button.observe(use_button);
        });
    }
    if let (Some(_), Err(why)) = (ours, result) {
        part.spawn(text(why, 13.0, WARNING));
    }
}

/// The rows for those inside who shoot with something.
fn spawn_garrison(part: &mut ChildSpawnerCommands, day: &Day, fort: &Building) {
    let troops = day.troops.iter().filter(|it| it.fort == Some(fort.id));
    let troops: Vec<_> = troops.filter(|it| it.kind.most_rounds() > 0).collect();
    if troops.is_empty() {
        return;
    }
    spawn_title(part, "Carried by those inside");
    for troop in troops {
        let info = day.unit(Unit::Troop(troop.id));
        let is_ours = info.is_some_and(|it| day.check_leads(&it).is_ok());
        if let Some(gun) = troop.kind.gun() {
            let (now, full) = (troop.cannons_left(), troop.kind.cannons(troop.members));
            let amount = format!("{now} of {full} {}", gun.name().to_lowercase());
            let button_for = |step| {
                let after = cannons_after(troop, step);
                let result = day.clone().share_cannons(troop.id, after);
                let change = Change::ShareCannons(troop.id, step);
                is_ours.then_some((change, after != now && result.is_ok()))
            };
            spawn_row(part, &troop.name, amount, button_for, |button| {
                button.observe(use_button);
            });
        }
        if !troop.is_armed() {
            continue;
        }
        let now = troop.rounds_left();
        let amount = format!("{now} of {} rounds", troop.kind.most_rounds());
        let button_for = |step| {
            let after = rounds_after(troop, step);
            let is_possible = after != now && day.clone().share(troop.id, after).is_ok();
            is_ours.then_some((Change::Share(troop.id, step), is_possible))
        };
        spawn_row(part, &troop.name, amount, button_for, |button| {
            button.observe(use_button);
        });
    }
    let words = "They take it from the fort, and give it back to the fort. That also works while \
                 the fort can't be resupplied.";
    part.spawn(text(words, 13.0, MUTED));
}

fn use_button(
    activate: On<Activate>,
    changes: Query<&Change>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
) {
    let Ok(change) = changes.get(activate.event_target()) else {
        return;
    };
    let result = game.change(|day| match *change {
        Change::Store(id, good, step) => {
            let fort = day.building(id).ok_or("There is no such fort.")?;
            day.store(id, good, stored_after(fort, good, step))
        }
        Change::Share(id, step) => {
            let troop = day.troop(id).ok_or("There is no such troop.")?;
            day.share(id, rounds_after(troop, step))
        }
        Change::ShareCannons(id, step) => {
            let troop = day.troop(id).ok_or("There is no such troop.")?;
            day.share_cannons(id, cannons_after(troop, step))
        }
    });
    notice.0 = result.err().unwrap_or_default();
}

#[cfg(test)]
mod tests {
    use bevy::ui::InteractionDisabled;

    use super::*;
    use crate::{
        arming::Gun,
        building_dialog,
        data_folder::tests::Folder,
        dialogs::tests::{click, find, words_in},
        fort_store::tests::with_garrison,
        founding::tests::{app, day},
        game::tests::founded_game,
        troops::TroopKind,
    };

    /// Clicks on a button, unless it is locked. Returns whether it has done that.
    fn press(app: &mut App, change: Change) -> bool {
        let world = app.world_mut();
        let mut all = world.query::<(Entity, &Change)>();
        let button = all.iter(world).find(|it| *it.1 == change).unwrap().0;
        let is_locked = world.get::<InteractionDisabled>(button).is_some();
        if !is_locked {
            click(app, button);
            app.update();
        }
        !is_locked
    }

    fn change(app: &mut App, change: impl FnOnce(&mut Day) -> Result<(), String>) {
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(change).unwrap();
        app.update();
        app.update();
    }

    #[test]
    fn the_player_fills_the_store_and_shares_it() {
        let folder = Folder::new("fort-store");
        let (start, fort, troop) = with_garrison(TroopKind::Artillery);
        drop(founded_game(&folder));
        let mut app = app(&folder);
        change(&mut app, |day| {
            *day = start.clone();
            Ok(())
        });
        let mut commands = app.world_mut().commands();
        commands.run_system_cached_with(building_dialog::open, fort);
        app.update();
        app.update();

        let light = Good::Cannon(Gun::Light);
        assert!(!press(&mut app, Change::Store(fort, light, Step::None)));
        assert!(press(&mut app, Change::Store(fort, light, Step::Fill)));
        assert!(!press(&mut app, Change::Store(fort, light, Step::More)));
        assert!(press(&mut app, Change::Store(fort, light, Step::Less)));
        // There is nothing to share yet.
        assert!(!press(&mut app, Change::Share(troop, Step::Fill)));
        for good in [Good::Gunpowder, Good::CannonBalls] {
            assert!(press(&mut app, Change::Store(fort, good, Step::More)));
        }
        let store = day(&app).buildings[0].store;
        assert_eq!(
            (store.light_cannons, store.gunpowder, store.cannon_balls),
            (14, 1_000, 100)
        );
        let part = find::<Part>(&mut app);
        let words = words_in(&mut app, part);
        assert_eq!(
            words[..3],
            ["Cannons", "Light cannons", "14 of 16  \u{b7}  186 in stock"]
        );
        let expected = "Enough for 7 rounds with all cannons of the fort.";
        assert!(words.contains(&expected.into()), "{words:?}");

        // Without supplies, they still share what there is.
        change(&mut app, |day| day.set_fort_cut_off(fort, true));
        assert!(!press(&mut app, Change::Store(fort, light, Step::Less)));
        assert!(press(&mut app, Change::Share(troop, Step::Fill)));
        // That is 20 cannons, and there are balls for five rounds.
        assert_eq!(day(&app).troops[0].rounds, Some(5));
        assert!(press(&mut app, Change::Share(troop, Step::Less)));
        let words = words_in(&mut app, part);
        assert!(words.contains(&"4 of 6 rounds".into()), "{words:?}");
        let expected = "This fort can't be resupplied at the moment.";
        assert!(words.contains(&expected.into()));
        assert!(press(&mut app, Change::Share(troop, Step::None)));
        assert_eq!(day(&app).buildings[0].store, store);
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));

        // The fort only has room for 12 medium cannons, and they have 20.
        assert!(!press(&mut app, Change::ShareCannons(troop, Step::More)));
        assert!(press(&mut app, Change::ShareCannons(troop, Step::None)));
        assert!(press(&mut app, Change::ShareCannons(troop, Step::More)));
        assert_eq!(day(&app).troops[0].cannons, Some(10));
        let words = words_in(&mut app, part);
        assert!(
            words.contains(&"10 of 20 medium cannons".into()),
            "{words:?}"
        );

        // Others only see what there is.
        change(&mut app, |day| day.set_fort_cut_off(fort, false));
        change(&mut app, |day| {
            let color = crate::colors::CountryColor::ALL[1];
            day.found_country("Borduria", color).map(|_| ())
        });
        let world = app.world_mut();
        assert_eq!(world.query::<&Change>().iter(world).count(), 0);
        assert_eq!(words_in(&mut app, part)[2], "14 of 16");
    }
}
