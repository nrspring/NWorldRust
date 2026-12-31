//! The part of a building's dialog that says what a powder mill or an ironworks uses and makes. The
//! player chooses here what an ironworks makes. `factories.rs` has the rules for that.

use bevy::{prelude::*, ui_widgets::Activate};
use world_view_bevy::widgets::{Lit, MUTED, PAPER, WARNING, bold, pill_button, text};

use crate::{
    cards::{Notice, column},
    day::BuildingKind,
    dialogs::ShowParts,
    factories::{Batch, Making, full_batch},
    game::Game,
    ids::BuildingId,
};

pub struct FactoryPartPlugin;

impl Plugin for FactoryPartPlugin {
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

/// The button for one of the things that an ironworks can make.
#[derive(Component)]
struct Choice(Making);

/// Adds this part to a dialog. It is filled in the next frame, and again whenever something has
/// changed.
pub fn spawn_part(dialog: &mut ChildSpawnerCommands, id: BuildingId) {
    let node = Node {
        flex_shrink: 0.0,
        margin: UiRect::bottom(px(9)),
        ..column(8.0)
    };
    dialog.spawn((Part(id), node));
}

fn show_part(game: Res<Game>, part: Single<(Entity, Ref<Part>)>, mut commands: Commands) {
    let (entity, part) = part.into_inner();
    if !part.is_added() && !game.is_changed() {
        return;
    }
    let day = game.day();
    let mut entity = commands.entity(entity);
    entity.despawn_children();
    let Some(building) = day.building(part.0) else {
        return;
    };
    let Batch { used, made } = full_batch(building.kind, building.size, building.making);
    let words = format!(
        "Each day, it turns {} into {}. That goes to the country, which can resupply its units \
         with it.",
        used.in_words(),
        made.in_words()
    );
    let stock = day.owner_of(building.region).map(|it| it.stock);
    let is_short = stock.is_some_and(|it| building.batch(&it).made != made);
    entity.with_children(|part| {
        part.spawn(bold("What it makes", 15.0, PAPER));
        if building.kind == BuildingKind::Ironworks {
            let row = Node {
                flex_wrap: FlexWrap::Wrap,
                column_gap: px(8),
                row_gap: px(8),
                ..default()
            };
            part.spawn(row).with_children(|row| {
                for making in Making::ALL {
                    let mut pill = row.spawn((Choice(making), pill_button()));
                    pill.with_child(text(making.name(), 13.0, PAPER))
                        .observe(choose);
                    if making == building.making {
                        pill.insert(Lit);
                    }
                }
            });
        }
        part.spawn(text(words, 13.0, MUTED));
        if is_short {
            let words = "The country doesn't have enough for that at the moment.";
            part.spawn(text(words, 13.0, WARNING));
        }
    });
}

fn choose(
    activate: On<Activate>,
    choices: Query<&Choice>,
    part: Single<&Part>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
) {
    if let Ok(Choice(making)) = choices.get(activate.event_target()) {
        let result = game.change(|day| day.choose_making(part.0, *making));
        notice.0 = result.err().unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        building_dialog::tests::dialog_app,
        data_folder::tests::Folder,
        dialogs::tests::{click, find, words_in},
        founding::tests::day,
    };

    #[test]
    fn the_player_chooses_what_an_ironworks_makes() {
        let folder = Folder::new("ironworks-dialog");
        let mut app = dialog_app(&folder, BuildingKind::Ironworks, |day| {
            let aldoria = day.countries[0].id;
            day.choose_country(aldoria).unwrap();
        });
        let words = |app: &mut App| {
            let part = find::<Part>(app);
            words_in(app, part)
        };
        let shown = words(&mut app);
        assert_eq!(shown[1..7], Making::ALL.map(Making::name));
        assert!(shown[7].starts_with("Each day, it turns 60 iron into 800 bullets, 80"));
        let world = app.world_mut();
        let mut choices = world.query::<(Entity, &Choice)>();
        let choice = choices.iter(world).find(|it| it.1.0 == Making::Cannons);
        let choice = choice.unwrap().0;
        click(&mut app, choice);
        app.update();
        assert_eq!(day(&app).buildings[0].making, Making::Cannons);
        assert!(
            words(&mut app)[7].starts_with("Each day, it turns 60 iron into 3 medium cannons.")
        );
        let world = app.world_mut();
        let mut lit = world.query_filtered::<&Choice, With<Lit>>();
        assert_eq!(lit.single(world).unwrap().0, Making::Cannons);
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
    }
}
