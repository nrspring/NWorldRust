//! The card at the beginning of a battle that asks which side goes first. If the player closes it,
//! that is the owner of the region. As long as nobody has done anything, it comes again when they
//! go back to the battle.

use bevy::{prelude::*, ui_widgets::Activate};
use world_view_bevy::widgets::{MUTED, PAPER, bold, text};

use crate::{
    battle::ForBattle,
    battle_turns::Turns,
    cards::column,
    day::Day,
    dialogs::{Close, CountryRow, spawn_country_row, spawn_dialog},
    ids::CountryId,
};

/// How wide the card is, in window pixels.
const WIDTH: f32 = 420.0;

/// Marks the card.
#[derive(Component)]
#[require(ForBattle)]
pub struct WhoIsFirst;

/// Spawns it for the `countries` that take part.
pub fn spawn(
    commands: &mut Commands,
    day: &Day,
    countries: &[CountryId],
    owner: Option<CountryId>,
) {
    let size = Node {
        width: px(WIDTH),
        padding: UiRect::all(px(24)),
        ..column(6.0)
    };
    spawn_dialog(commands, WhoIsFirst, size, |card| {
        card.spawn(bold("Who goes first?", 23.0, PAPER));
        let words = Node {
            margin: UiRect::bottom(px(10)),
            ..default()
        };
        let why = "The others take their turns after that.";
        card.spawn((text(why, 14.0, MUTED), words));
        for country in countries.iter().filter_map(|it| day.country_by(*it)) {
            let mut row = spawn_country_row(card, country);
            if owner == Some(country.id) {
                row.with_child(text("Owns the region", 13.0, MUTED));
            }
            row.observe(choose);
        }
    });
}

fn choose(
    activate: On<Activate>,
    rows: Query<&CountryRow>,
    mut turns: ResMut<Turns>,
    mut commands: Commands,
) {
    if let Ok(CountryRow(country)) = rows.get(activate.event_target()) {
        turns.let_begin(*country);
        commands.trigger(Close);
    }
}
