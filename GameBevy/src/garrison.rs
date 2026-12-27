//! The part of a fort's dialog that says who is inside and what there is for them. This is where
//! the player lets them come out again. `dragging.rs` is for how they get in, and `forts.rs` has
//! the rules for all of that.

use bevy::{input_focus::InputFocus, prelude::*, ui_widgets::Activate};
use world_view_bevy::{
    map::WorldMap,
    widgets::{LINE, Look, MUTED, PAPER, WARNING, bold, button, text},
};

use crate::{
    camps,
    cards::{Notice, column},
    dialogs::spawn_tiles,
    game::Game,
    ids::BuildingId,
    units::{Info, Unit},
};

pub struct GarrisonPlugin;

impl Plugin for GarrisonPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            show_garrison
                .run_if(any_with_component::<Garrison>)
                .run_if(resource_exists::<Game>),
        );
    }
}

/// This part of the dialog.
#[derive(Component)]
struct Garrison(BuildingId);

/// The button that lets somebody come out.
#[derive(Component)]
struct ComeOut(Unit);

/// Adds this part to a dialog. It is filled in the next frame, and again whenever something has
/// changed.
pub fn spawn_garrison(dialog: &mut ChildSpawnerCommands, fort: BuildingId) {
    let node = Node {
        flex_shrink: 0.0,
        margin: UiRect::bottom(px(18)),
        ..column(9.0)
    };
    dialog.spawn((Garrison(fort), node));
}

fn show_garrison(
    game: Res<Game>,
    garrison: Single<(Entity, Ref<Garrison>)>,
    mut commands: Commands,
) {
    let (entity, garrison) = garrison.into_inner();
    if !garrison.is_added() && !game.is_changed() {
        return;
    }
    let day = game.day();
    let mut part = commands.entity(entity);
    part.despawn_children();
    let Some(fort) = day.building(garrison.0) else {
        return;
    };
    part.with_children(|part| {
        let facts = vec![
            ("Garrison", day.garrison_in_words(fort)),
            ("Supplies", day.supplies_in_words(fort)),
        ];
        spawn_tiles(part, 150.0, facts);
        if fort.is_starved() {
            let words = "The siege has used up everything that there was for those inside.";
            part.spawn(text(words, 13.0, WARNING));
        }
        let above = Node {
            margin: UiRect::top(px(9)),
            ..default()
        };
        part.spawn((bold("Inside", 15.0, PAPER), above));
        let mut is_empty = true;
        for unit in day.garrison(fort.id) {
            is_empty = false;
            spawn_row(part, &unit, day.check_leads(&unit).is_ok());
        }
        let words = match is_empty {
            true => "Nobody. Drag troops and people in this region onto the fort to send them in.",
            false => "Whoever comes out can't go any further on that day.",
        };
        part.spawn(text(words, 13.0, MUTED));
    });
}

fn spawn_row(part: &mut ChildSpawnerCommands, unit: &Info, can_come_out: bool) {
    let row = Node {
        justify_content: JustifyContent::SpaceBetween,
        align_items: AlignItems::Center,
        column_gap: px(12),
        padding: UiRect::new(px(13), px(8), px(7), px(7)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(9)),
        ..default()
    };
    let look = (
        BackgroundColor(MUTED.with_alpha(0.08)),
        BorderColor::all(LINE),
    );
    let words = Node {
        flex_shrink: 1.0,
        min_width: px(0),
        ..column(1.0)
    };
    part.spawn((row, look)).with_children(|row| {
        row.spawn(words).with_children(|words| {
            words.spawn(bold(unit.name, 14.0, PAPER));
            words.spawn(text(unit.what.clone(), 13.0, MUTED));
        });
        if can_come_out {
            row.spawn((ComeOut(unit.unit), button(Look::Quiet)))
                .with_child(text("March out", 14.0, PAPER))
                .observe(come_out);
        }
    });
}

fn come_out(
    activate: On<Activate>,
    buttons: Query<&ComeOut>,
    garrison: Single<&Garrison>,
    map: Res<WorldMap>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
    mut focus: ResMut<InputFocus>,
) {
    let Ok(ComeOut(unit)) = buttons.get(activate.event_target()) else {
        return;
    };
    let result = game.change(|day| {
        let fort = day.building(garrison.0);
        let place = fort.and_then(|it| camps::outside_building(&map, day, it));
        day.leave_fort(*unit, place)
    });
    notice.0 = result.err().unwrap_or_default();
    // The button goes away.
    focus.clear();
}

#[cfg(test)]
mod tests {
    use bevy::{ui::Checked, ui_widgets::ValueChange};

    use super::*;
    use crate::{
        building_dialog,
        buildings::tests::building_app,
        data_folder::tests::Folder,
        day::{BuildingKind, Day},
        dialogs::tests::{click, find, is_open, words_in},
        founding::tests::day,
        siege_switch::SiegeSwitch,
    };

    const FORT: Vec2 = Vec2::new(30.0, 100.0);

    /// Opens the dialog of a fort with a militia and the leader of the country in it.
    fn fort_app(folder: &Folder) -> App {
        let mut app = building_app(folder);
        let mut game = app.world_mut().resource_mut::<Game>();
        let fort = game.change(|day| {
            day.choose_country(day.countries[0].id)?;
            day.cities[0].population = 5_000;
            let region = day.cities[0].region;
            let fort = day.build(BuildingKind::Fort, FORT, 3.0, region.unwrap())?;
            let militia = day.raise_militia(day.cities[0].id, 250, Vec2::new(40.0, 80.0))?;
            day.enter_fort(Unit::Troop(militia), fort, region)?;
            day.enter_fort(Unit::Person(day.people[0].id), fort, region)?;
            Ok(fort)
        });
        let mut commands = app.world_mut().commands();
        commands.run_system_cached_with(building_dialog::open, fort.unwrap());
        app.update();
        app.update();
        app
    }

    fn words(app: &mut App) -> Vec<String> {
        let part = find::<Garrison>(app);
        words_in(app, part)
    }

    fn change(app: &mut App, change: impl FnOnce(&mut Day) -> Result<(), String>) {
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(change).unwrap();
        app.update();
        app.update();
    }

    #[test]
    fn the_player_lets_them_come_out() {
        let folder = Folder::new("garrison");
        let mut app = fort_app(&folder);
        let name = day(&app).troops[0].name.clone();
        let expected = [
            "Garrison",
            "251 of 1,000",
            "Supplies",
            "100%, 32 days",
            "Inside",
            "Mara Voss",
            "Queen",
            "March out",
            &name,
            "250 militia",
            "March out",
            "Whoever comes out can't go any further on that day.",
        ];
        assert_eq!(words(&mut app), expected);

        for left in [1, 0] {
            let world = app.world_mut();
            let mut buttons = world.query::<(Entity, &ComeOut)>();
            let (button, ComeOut(unit)) = buttons.iter(world).last().unwrap();
            let unit = *unit;
            click(&mut app, button);
            assert!(is_open(&mut app));
            let info = day(&app).unit(unit).unwrap();
            // They stand in front of it.
            let distance = info.place.unwrap().distance(FORT);
            assert!((2.7..5.0).contains(&distance), "{distance}");
            let world = app.world_mut();
            assert_eq!(world.query::<&ComeOut>().iter(world).count(), left);
        }
        assert_eq!(words(&mut app)[1..4], ["0 of 1,000", "Supplies", "100%"]);
        assert!(words(&mut app)[5].starts_with("Nobody."));
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
    }

    #[test]
    fn a_fort_can_be_under_siege() {
        let folder = Folder::new("fort-siege");
        let mut app = fort_app(&folder);
        let switch = find::<SiegeSwitch>(&mut app);
        for value in [true, false, true] {
            app.world_mut().trigger(ValueChange {
                source: switch,
                value,
                is_final: true,
            });
            app.update();
            app.update();
            assert_eq!(app.world().get::<Checked>(switch).is_some(), value);
            assert_eq!(day(&app).buildings[0].siege.is_some(), value);
        }
        change(&mut app, |day| {
            day.buildings[0].siege.as_mut().unwrap().eaten = 7_498;
            Ok(())
        });
        assert_eq!(words(&mut app)[3], "7%, 2 days");
        change(&mut app, |day| {
            day.buildings[0].siege.as_mut().unwrap().eaten = 8_000;
            Ok(())
        });
        assert_eq!(words(&mut app)[3], "None left");
        assert!(words(&mut app)[4].starts_with("The siege has used up"));
    }

    #[test]
    fn others_cannot_let_them_come_out() {
        let folder = Folder::new("garrison-of-others");
        let mut app = fort_app(&folder);
        change(&mut app, |day| day.choose_country(day.countries[1].id));
        let world = app.world_mut();
        assert_eq!(world.query::<&ComeOut>().iter(world).count(), 0);
        assert!(words(&mut app).contains(&"Mara Voss".into()));
    }
}
