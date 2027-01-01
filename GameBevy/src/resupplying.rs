//! Where the player gives ammunition to units: in the dialog of a troop or an army, with a button
//! around it on the map, and for everybody at once in the dialog of the countries. `ammunition.rs`
//! has the rules for that.

use bevy::{prelude::*, ui::InteractionDisabled, ui_widgets::Activate};
use world_view_bevy::{
    map::WorldMap,
    widgets::{Look, MUTED, PAPER, bold, button, text},
};

use crate::{
    cards::{Notice, column},
    day::Day,
    dialogs::ShowParts,
    game::Game,
    ground,
    moves::Travel,
    units::{Means, Unit},
};

pub struct ResupplyingPlugin;

impl Plugin for ResupplyingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            show_resupply
                .in_set(ShowParts)
                .run_if(any_with_component::<Resupply>)
                .run_if(resource_exists::<Game>)
                .run_if(resource_exists::<WorldMap>),
        );
    }
}

/// This part of the dialog, with who it is about.
#[derive(Component)]
struct Resupply(Unit);

/// The button in it.
#[derive(Component)]
struct ResupplyButton;

/// Adds this part to a dialog. It is filled in the next frame, and again whenever something has
/// changed. There is nothing in it for those who don't need any ammunition.
pub fn spawn_resupply(dialog: &mut ChildSpawnerCommands, unit: Unit) {
    let node = Node {
        flex_shrink: 0.0,
        ..column(3.0)
    };
    dialog.spawn((Resupply(unit), node));
}

fn show_resupply(
    game: Res<Game>,
    map: Res<WorldMap>,
    part: Single<(Entity, Ref<Resupply>)>,
    mut commands: Commands,
) {
    let (entity, part) = part.into_inner();
    if !part.is_added() && !game.is_changed() {
        return;
    }
    let (day, unit) = (game.day(), part.0);
    let mut part = commands.entity(entity);
    part.despawn_children();
    let Some(left) = day.ammunition_of(unit) else {
        return;
    };
    let country = day.unit(unit).map(|it| it.country);
    let is_ours = country == day.player;
    let result = day.check_resupply(unit, |it| ground::region_at(&map, it));
    let at_sea = day
        .unit(unit)
        .is_some_and(|it| matches!(it.means, Means::Water(_)));
    let (they, has) = match at_sea {
        true => ("It", "It has"),
        false => ("They", "They have"),
    };
    let words = match &result {
        _ if left == 100 => format!(
            "{has} all the ammunition that {} can carry.",
            they.to_lowercase()
        ),
        _ if !is_ours => format!("{has} {left}% of what {} can carry.", they.to_lowercase()),
        Ok(()) => {
            let refill = day.refill_of(unit).in_words();
            format!(
                "{has} {left}% of what {} can carry. The rest is {refill}.",
                they.to_lowercase()
            )
        }
        Err(why) => format!(
            "{has} {left}% of what {} can carry. {why}",
            they.to_lowercase()
        ),
    };
    part.with_children(|part| {
        let above = Node {
            margin: UiRect::top(px(18)),
            ..default()
        };
        part.spawn((bold("Ammunition", 15.0, PAPER), above));
        part.spawn(text(words, 13.0, MUTED));
        if left == 100 || !is_ours {
            return;
        }
        let mut pill = part.spawn((ResupplyButton, button(Look::Quiet)));
        pill.with_child(text("Resupply", 14.0, PAPER))
            .observe(use_button)
            .entry::<Node>()
            .and_modify(|mut node| {
                node.margin = UiRect::top(px(7));
                node.align_self = AlignSelf::Start;
            });
        if result.is_err() {
            pill.insert(InteractionDisabled);
        }
    });
}

fn use_button(
    _: On<Activate>,
    part: Single<&Resupply>,
    map: Res<WorldMap>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
) {
    let result = game.change(|day| resupply(day, &map, part.0));
    notice.0 = result.err().unwrap_or_default();
}

fn resupply(day: &mut Day, map: &WorldMap, unit: Unit) -> Result<(), String> {
    day.resupply(unit, |it| ground::region_at(map, it))
}

/// Does it without a dialog. If it isn't possible, it says so where it also says why somebody can't
/// go anywhere.
pub fn resupply_on_map(
    In(unit): In<Unit>,
    map: Res<WorldMap>,
    mut game: ResMut<Game>,
    mut travel: ResMut<Travel>,
) {
    let result = game.change(|day| resupply(day, &map, unit));
    travel.trouble = result.err();
}

/// The button for all units of a country.
#[derive(Component)]
struct EverybodyButton;

pub fn spawn_button_for_everybody(row: &mut ChildSpawnerCommands) {
    row.spawn((EverybodyButton, button(Look::Quiet)))
        .with_child(text("Resupply all units", 14.0, PAPER))
        .observe(resupply_everybody);
}

fn resupply_everybody(
    _: On<Activate>,
    map: Res<WorldMap>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
) {
    let result = game.change(|day| day.resupply_everybody(|it| ground::region_at(&map, it)));
    // Those who are left out are no reason not to resupply the others.
    notice.0 = result.unwrap_or_else(Some).unwrap_or_default();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data_folder::tests::Folder,
        day::tests::SPOT,
        dialogs::tests::{click, find, words_in},
        founding::tests::{app, day, press_on_map},
        game::tests::founded_game,
        subject::Subject,
        subject_dialog,
    };

    #[test]
    fn a_new_militia_gets_its_ammunition_in_the_dialog() {
        let folder = Folder::new("resupply-dialog");
        drop(founded_game(&folder));
        let mut app = app(&folder);
        let region = ground::region_at(app.world().resource::<WorldMap>(), SPOT);
        let mut game = app.world_mut().resource_mut::<Game>();
        game.change(|day| {
            day.choose_country(day.countries[0].id)?;
            day.cities[0].region = region;
            day.raise_militia(day.cities[0].id, 100, SPOT)
        })
        .unwrap();
        let now = day(&app).clone();
        let unit = Unit::Troop(now.troops[0].id);
        subject_dialog::open(&mut app.world_mut().commands(), &now, Subject::Unit(unit));
        app.update();
        app.update();
        let words = |app: &mut App| {
            let part = find::<Resupply>(app);
            words_in(app, part)
        };
        let expected = "They have 0% of what they can carry. The rest is 1,000 gunpowder, 1,000 \
                        bullets.";
        assert_eq!(words(&mut app), ["Ammunition", expected, "Resupply"]);
        let button = find::<ResupplyButton>(&mut app);
        click(&mut app, button);
        app.update();
        let expected = "They have all the ammunition that they can carry.";
        assert_eq!(words(&mut app), ["Ammunition", expected]);
        assert_eq!(day(&app).ammunition_of(unit), Some(100));
        let used = now.countries[0].stock.bullets - day(&app).countries[0].stock.bullets;
        assert_eq!(used, 1_000);
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        press_on_map(&mut app, KeyCode::Escape);

        // On the map, it says what is wrong.
        app.world_mut()
            .run_system_cached_with(resupply_on_map, unit)
            .unwrap();
        let trouble = app.world().resource::<Travel>().trouble.clone();
        assert!(
            trouble
                .unwrap()
                .ends_with("has all the ammunition it can carry.")
        );
    }
}
