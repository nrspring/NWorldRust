//! The card at the end of a battle in which somebody has fought. It says how the battle went, and
//! asks who has won and what it should be called. The battle isn't over before that, so the player can still go
//! back to it.

use bevy::{
    input::{ButtonState, keyboard::KeyboardInput},
    input_focus::{FocusCause, FocusedInput, InputFocus},
    prelude::*,
    text::{EditableText, LineBreak, TextEdit},
    ui_widgets::{Activate, ScrollArea},
};
use world_view_bevy::widgets::{
    INK, LINE, Lit, Look, MUTED, PAPER, bold, button, options, pill_button, text,
};

use crate::{
    battle::{Change, ForBattle, Next},
    battle_report::{Report, SideReport},
    battle_turns::{Turns, Verdict},
    cards::{Form, Notice, column, spawn_end, spawn_filled_field, spawn_middle_card},
    day::Day,
    dialogs::{Close, Dialog, grouped},
    flag::small_flag,
    ids::CountryId,
    names,
    news::{counted, people},
};

/// How wide the card is, and at least the part for each side, in window pixels.
const WIDTH: f32 = 660.0;
const SIDE_WIDTH: f32 = 270.0;

/// How much of the height of the window the sides take at most, in percent. With more of them, they
/// scroll.
const HIGHEST: f32 = 42.0;

/// How long a name can be, in letters. That has to be enough for all suggestions.
const LONGEST: usize = 80;

/// The field for the name.
#[derive(Component)]
pub struct NameField;

/// The button for a country that may have won, or for nobody. The one that is lit is chosen.
#[derive(Component)]
pub struct Victor(pub Option<CountryId>);

/// Spawns the card. The first one of the `suggestions` is in the field already. If only one side is
/// left, it has won, unless the player says something else.
pub fn spawn(commands: &mut Commands, day: &Day, report: &Report, suggestions: Vec<String>) {
    let size = Node {
        width: px(WIDTH),
        padding: UiRect::all(px(24)),
        ..column(0.0)
    };
    let above = |space: f32| Node {
        margin: UiRect::top(px(space)),
        flex_shrink: 0.0,
        ..default()
    };
    let lost: u32 = report.sides.iter().map(|it| it.lost()).sum();
    let mut facts = vec![counted(report.rounds as usize, "round")];
    if report.attacks > 0 {
        facts.push(counted(report.attacks as usize, "attack"));
    }
    let sunk = report.sides.iter().map(|it| it.fleet());
    let sunk: u32 = sunk.map(|[before, left]| before - left).sum();
    let drowned: u32 = report.sides.iter().map(|it| it.drowned).sum();
    let has_ships = report.sides.iter().any(|it| !it.ships.is_empty());
    if has_ships {
        facts.push(format!("{} lost", counted(sunk as usize, "ship")));
    }
    let lost = lost + drowned;
    if !has_ships || lost > 0 {
        facts.push(format!("{} lost", people(lost)));
    }
    let tag = (Name::new("End of the battle"), Form, Dialog, ForBattle);
    let card = spawn_middle_card(commands, tag, size, |card| {
        card.spawn(bold("The battle is over", 23.0, PAPER));
        let facts = text(facts.join("  \u{b7}  "), 14.0, MUTED);
        card.spawn((facts, above(4.0)));
        let sides = Node {
            margin: UiRect::top(px(16)),
            flex_wrap: FlexWrap::Wrap,
            column_gap: px(10),
            row_gap: px(10),
            max_height: vh(HIGHEST),
            overflow: Overflow::scroll_y(),
            ..default()
        };
        card.spawn((ScrollArea, sides)).with_children(|sides| {
            for side in &report.sides {
                spawn_side(sides, day, side);
            }
        });
        card.spawn((text("Who has won?", 12.0, MUTED), above(16.0)));
        let mut victors = card.spawn(options());
        victors.entry::<Node>().and_modify(|mut node| {
            node.margin = UiRect::top(px(5));
            node.flex_wrap = FlexWrap::Wrap;
            node.flex_grow = 0.0;
        });
        victors.with_children(|victors| {
            let sides = report.sides.iter().map(|it| Some(it.country));
            for country in sides.chain([None]) {
                spawn_victor(victors, day, country, country == report.winner);
            }
        });
        let first = suggestions.first().map_or("", String::as_str);
        card.spawn(above(16.0)).with_children(|row| {
            let label = "What should it be called?";
            spawn_filled_field(row, label, first, first, LONGEST, NameField);
        });
        let pills = Node {
            flex_wrap: FlexWrap::Wrap,
            column_gap: px(8),
            row_gap: px(8),
            ..above(10.0)
        };
        card.spawn(pills).with_children(|pills| {
            for name in suggestions {
                let line = TextLayout::linebreak(LineBreak::NoWrap);
                pills
                    .spawn(pill_button())
                    .with_child((text(&name, 13.0, PAPER), line))
                    .observe(
                        move |_: On<Activate>,
                              field: Single<(Entity, &mut EditableText), With<NameField>>,
                              mut focus: ResMut<InputFocus>| {
                            let (field, mut typed) = field.into_inner();
                            typed.clear();
                            typed.queue_edit(TextEdit::Insert(name.as_str().into()));
                            focus.set(field, FocusCause::Navigated);
                        },
                    );
            }
        });
        spawn_end(card, |row| {
            row.spawn(button(Look::Quiet))
                .with_child(text("Back to the battle", 14.0, PAPER))
                .observe(|_: On<Activate>, mut commands: Commands| commands.trigger(Close));
            row.spawn(button(Look::Primary))
                .with_child(bold("End the battle", 14.0, INK))
                .observe(|_: On<Activate>, mut commands: Commands| {
                    commands.run_system_cached(submit);
                });
        });
    });
    commands.entity(card).observe(
        |input: On<FocusedInput<KeyboardInput>>, mut commands: Commands| {
            let key = &input.input;
            let is_enter = matches!(key.key_code, KeyCode::Enter | KeyCode::NumpadEnter);
            if is_enter && key.state == ButtonState::Pressed && !key.repeat {
                commands.run_system_cached(submit);
            }
        },
    );
}

/// Adds the button for somebody who may have won.
fn spawn_victor(
    victors: &mut ChildSpawnerCommands,
    day: &Day,
    country: Option<CountryId>,
    is_chosen: bool,
) {
    let mut victor = victors.spawn((Victor(country), button(Look::Option)));
    if is_chosen {
        victor.insert(Lit);
    }
    let country = country.and_then(|it| day.country_by(it));
    victor
        .with_children(|row| {
            if let Some(country) = country {
                row.spawn(small_flag(country.color, 12.0));
            }
            let name = country.map_or("Nobody", |it| &it.name);
            row.spawn((
                text(name, 14.0, PAPER),
                TextLayout::linebreak(LineBreak::NoWrap),
            ));
        })
        .observe(choose);
}

fn choose(
    activate: On<Activate>,
    victors: Query<Entity, With<Victor>>,
    field: Single<Entity, With<NameField>>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    for victor in &victors {
        if victor == activate.event_target() {
            commands.entity(victor).insert(Lit);
        } else {
            commands.entity(victor).remove::<Lit>();
        }
    }
    // The Enter key ends the battle again.
    focus.set(*field, FocusCause::Navigated);
}

fn spawn_side(sides: &mut ChildSpawnerCommands, day: &Day, side: &SideReport) {
    let tile = Node {
        flex_grow: 1.0,
        flex_basis: px(SIDE_WIDTH),
        min_width: px(SIDE_WIDTH),
        padding: UiRect::axes(px(15), px(12)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(9)),
        ..column(5.0)
    };
    let row = |gap: f32| Node {
        align_items: AlignItems::Center,
        column_gap: px(gap),
        ..default()
    };
    let look = (
        BackgroundColor(MUTED.with_alpha(0.08)),
        BorderColor::all(LINE.with_alpha(0.08)),
    );
    sides.spawn((tile, look)).with_children(|tile| {
        if let Some(country) = day.country_by(side.country) {
            tile.spawn(row(9.0)).with_children(|row| {
                row.spawn(small_flag(country.color, 13.0));
                row.spawn(bold(&country.name, 15.0, PAPER));
            });
        }
        let (before, left) = (side.before(), side.left());
        if before > 0 || side.ships.is_empty() {
            let left = format!("{} of {} left", grouped(left.into()), people(before));
            tile.spawn(text(left, 14.0, PAPER));
            let mut lost = format!("{} killed", grouped(side.killed.into()));
            if side.surrendered > 0 {
                let surrendered = grouped(side.surrendered.into());
                lost += &format!("  \u{b7}  {surrendered} surrendered");
            }
            tile.spawn(text(lost, 13.0, MUTED));
        }
        if !side.ships.is_empty() {
            let [before, left] = side.fleet();
            let words = format!("{left} of {} left", counted(before as usize, "ship"));
            tile.spawn(text(words, 14.0, PAPER));
            let mut lost = format!("{} sunk", before - left);
            if side.drowned > 0 {
                let drowned = people(side.drowned);
                lost += &format!("  \u{b7}  {drowned} drowned");
            }
            tile.spawn(text(lost, 13.0, MUTED));
        }
        let troops = side.kinds.iter().map(|it| (it.0.name(), it.1, it.2));
        let ships = side.ships.iter().map(|it| (it.0.name(), it.1, it.2));
        for (kind, before, left) in troops.chain(ships) {
            let line = Node {
                justify_content: JustifyContent::SpaceBetween,
                ..row(10.0)
            };
            let [before, left] = [before, left].map(|it| grouped(it.into()));
            tile.spawn(line).with_children(|line| {
                line.spawn(text(kind, 13.0, MUTED));
                line.spawn(text(format!("{before} \u{2192} {left}"), 13.0, PAPER));
            });
        }
    });
}

/// Ends the battle, unless something is wrong with its name.
fn submit(
    field: Single<&EditableText, With<NameField>>,
    victor: Query<&Victor, With<Lit>>,
    mut notices: Query<&mut Text, With<Notice>>,
    mut turns: ResMut<Turns>,
    mut next: ResMut<Next>,
) {
    let typed = field.value().to_string();
    match names::tidy(&typed, LONGEST, "a name for the battle") {
        Ok(name) => {
            let winner = victor.iter().next().and_then(|it| it.0);
            turns.verdict = Some(Verdict { name, winner });
            next.0 = Some(Change::End);
        }
        Err(why) => notices.iter_mut().for_each(|mut it| it.0.clone_from(&why)),
    }
}
