//! What the dialogs that say more about something have in common. They are in the middle of the
//! window, and close with the Escape key or a click next to them.

use bevy::{
    input_focus::InputFocus,
    prelude::*,
    text::LineBreak,
    ui::InteractionDisabled,
    ui_widgets::{Activate, ScrollArea},
};
use world_view_bevy::widgets::{LINE, Lit, Look, MUTED, Modal, PAPER, bold, button, text};

use crate::{
    cards::{Arriving, column, spawn_end, spawn_middle_card},
    colors::CountryColor,
    day::Country,
    flag::small_flag,
    founding::Founding,
    game::Game,
    ids::CountryId,
};

pub struct DialogsPlugin;

impl Plugin for DialogsPlugin {
    fn build(&self, app: &mut App) {
        let order = (DialogKeys, ShowDialogs, ShowParts).chain();
        app.configure_sets(Update, order);
        app.add_observer(close).add_systems(
            Update,
            (
                use_key
                    .in_set(DialogKeys)
                    .run_if(any_with_component::<Dialog>),
                lock_openers.run_if(resource_exists::<Founding>),
            ),
        );
    }
}

/// When dialogs use the Escape key. Whatever else does that comes before, and leaves it to them as
/// long as there is one.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DialogKeys;

/// When dialogs show what there is to know about something, or close if that is gone.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShowDialogs;

/// The same for the parts of a dialog that are in modules of their own. By then, it is clear that
/// the dialog stays open, so nobody fills in something that isn't there anymore.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShowParts;

/// Marks what covers the window as long as there is a dialog.
#[derive(Component)]
#[require(Modal)]
pub struct Dialog;

/// Marks a button that opens one. It is locked while the player does something else.
#[derive(Component, Default)]
pub struct Opener;

/// The player has seen enough.
#[derive(Event)]
pub struct Close;

/// The row for a country in a list.
#[derive(Component)]
pub struct CountryRow(pub CountryId);

/// Spawns a dialog of this size. The `tag` says which one it is.
pub fn spawn_dialog(
    commands: &mut Commands,
    tag: impl Component,
    size: Node,
    fill: impl FnOnce(&mut ChildSpawnerCommands),
) {
    let dialog = spawn_middle_card(commands, (tag, Dialog), size, fill);
    commands.entity(dialog).observe(
        |click: On<PointerClick>, new: Query<(), With<Arriving>>, mut commands: Commands| {
            // The second half of a double click isn't about a dialog that has just opened.
            if click.original_event_target() == click.entity && new.is_empty() {
                commands.trigger(Close);
            }
        },
    );
}

/// The end of a dialog. There is room for what is wrong, and a button that closes it.
pub fn spawn_close(dialog: &mut ChildSpawnerCommands) {
    spawn_end(dialog, spawn_close_button);
}

/// Only that button.
pub fn spawn_close_button(row: &mut ChildSpawnerCommands) {
    row.spawn(button(Look::Quiet))
        .with_child(text("Close", 14.0, PAPER))
        .observe(|_: On<Activate>, mut commands: Commands| commands.trigger(Close));
}

fn use_key(keys: Res<ButtonInput<KeyCode>>, mut commands: Commands) {
    if keys.just_pressed(KeyCode::Escape) {
        commands.trigger(Close);
    }
}

/// One thing at a time.
fn lock_openers(
    founding: Res<Founding>,
    game: Option<Res<Game>>,
    openers: Query<(Entity, Has<InteractionDisabled>), With<Opener>>,
    mut commands: Commands,
) {
    let is_busy = founding.step.is_some() || game.is_none();
    for (opener, is_locked) in &openers {
        match (is_busy, is_locked) {
            (true, false) => _ = commands.entity(opener).insert(InteractionDisabled),
            (false, true) => _ = commands.entity(opener).remove::<InteractionDisabled>(),
            _ => {}
        }
    }
}

fn close(
    _: On<Close>,
    dialogs: Query<Entity, With<Dialog>>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    for dialog in &dialogs {
        commands.entity(dialog).despawn();
        // The arrow keys are for the map again.
        focus.clear();
    }
}

/// A column that takes all the space that is left, and scrolls when that isn't enough.
pub fn scrolling(gap: f32) -> impl Bundle {
    let node = Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        min_height: px(0),
        overflow: Overflow::scroll_y(),
        ..column(gap)
    };
    (ScrollArea, node)
}

/// Adds a row to a list of countries. What a click on it does is up to the dialog.
pub fn spawn_country_row<'a>(
    list: &'a mut ChildSpawnerCommands,
    country: &Country,
) -> EntityCommands<'a> {
    // What doesn't fit is cut off.
    let cut = Node {
        min_width: px(0),
        overflow: Overflow::clip_x(),
        ..default()
    };
    let whole = Node {
        flex_shrink: 0.0,
        ..default()
    };
    let line = TextLayout::linebreak(LineBreak::NoWrap);
    let mut row = list.spawn((CountryRow(country.id), button(Look::Row)));
    row.with_children(|row| {
        row.spawn(small_flag(country.color, 12.0));
        let name = text(country.name.clone(), 14.0, PAPER);
        row.spawn(cut).with_child((name, whole, line));
    });
    row
}

/// Lights the row of a country and no other. Returns that row.
pub fn light_row(
    rows: &Query<(Entity, &CountryRow)>,
    country: Option<CountryId>,
    commands: &mut Commands,
) -> Option<Entity> {
    let mut lit = None;
    for (row, CountryRow(id)) in rows {
        if country == Some(*id) {
            commands.entity(row).insert(Lit);
            lit = Some(row);
        } else {
            commands.entity(row).remove::<Lit>();
        }
    }
    lit
}

/// What a dialog is about, with the flag of its country.
pub fn spawn_heading(dialog: &mut ChildSpawnerCommands, color: Option<CountryColor>, name: &str) {
    let row = Node {
        flex_shrink: 0.0,
        align_items: AlignItems::Center,
        column_gap: px(13),
        ..default()
    };
    // It takes all of the room next to the flag, and a long name goes on in the next line.
    let words = Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        min_width: px(0),
        ..default()
    };
    dialog.spawn(row).with_children(|row| {
        if let Some(color) = color {
            row.spawn(small_flag(color, 24.0));
        }
        row.spawn((bold(name, 23.0, PAPER), words));
    });
}

/// Something to know, with what it is called.
pub type Fact = (&'static str, String);

/// Tiles with facts, next to each other as long as there is room.
pub fn spawn_facts(dialog: &mut ChildSpawnerCommands, facts: Vec<Fact>) {
    spawn_tiles(dialog, 190.0, facts);
}

/// The same, with tiles that are at least this wide, and share what is left.
pub fn spawn_tiles(dialog: &mut ChildSpawnerCommands, narrowest: f32, facts: Vec<Fact>) {
    let grid = Node {
        flex_shrink: 0.0,
        flex_wrap: FlexWrap::Wrap,
        column_gap: px(10),
        row_gap: px(10),
        ..default()
    };
    let shares = narrowest < 190.0;
    let tile = Node {
        min_width: px(narrowest),
        // Those in a row are as wide as each other, whatever is in them.
        flex_basis: if shares { px(narrowest) } else { auto() },
        flex_grow: if shares { 1.0 } else { 0.0 },
        padding: UiRect::axes(px(15), px(12)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(9)),
        ..column(3.0)
    };
    dialog.spawn(grid).with_children(|grid| {
        for (what, value) in facts {
            grid.spawn((
                tile.clone(),
                BackgroundColor(MUTED.with_alpha(0.08)),
                BorderColor::all(LINE.with_alpha(0.08)),
            ))
            .with_children(|tile| {
                tile.spawn(text(what, 12.0, MUTED));
                tile.spawn(bold(value, 22.0, PAPER));
            });
        }
    });
}

/// Adds a row about a unit to a list, with `what` it is below its name. `fill` adds what comes
/// after that, such as a button.
pub fn spawn_unit_row(
    list: &mut ChildSpawnerCommands,
    name: &str,
    what: &str,
    fill: impl FnOnce(&mut ChildSpawnerCommands),
) {
    let row = Node {
        flex_shrink: 0.0,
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
    list.spawn((row, look)).with_children(|row| {
        row.spawn(words).with_children(|words| {
            words.spawn(bold(name, 14.0, PAPER));
            words.spawn(text(what, 13.0, MUTED));
        });
        fill(row);
    });
}

/// A number with commas, such as 1,234,567.
pub fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut words = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            words.push(',');
        }
        words.push(digit);
    }
    words
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Does what a click on a button does.
    pub fn click(app: &mut App, entity: Entity) {
        app.world_mut().trigger(Activate { entity });
        app.update();
        app.update();
    }

    /// Clicks on the row of a country.
    pub fn click_row(app: &mut App, country: CountryId) {
        let world = app.world_mut();
        let mut rows = world.query::<(Entity, &CountryRow)>();
        let row = rows.iter(world).find(|it| it.1.0 == country).unwrap().0;
        click(app, row);
    }

    pub fn is_open(app: &mut App) -> bool {
        let world = app.world_mut();
        world.query::<&Dialog>().iter(world).count() > 0
    }

    /// The countries whose rows are lit.
    pub fn lit_rows(app: &mut App) -> Vec<CountryId> {
        let world = app.world_mut();
        let mut rows = world.query_filtered::<&CountryRow, With<Lit>>();
        rows.iter(world).map(|it| it.0).collect()
    }

    /// All texts inside of something.
    pub fn words_in(app: &mut App, place: Entity) -> Vec<String> {
        let world = app.world_mut();
        let mut children = world.query::<&Children>();
        let children = children.query(world);
        let parts = children.iter_descendants_depth_first(place);
        let words = parts.filter_map(|it| Some(world.get::<Text>(it)?.0.clone()));
        words.collect()
    }

    pub fn find<T: Component>(app: &mut App) -> Entity {
        let world = app.world_mut();
        let mut found = world.query_filtered::<Entity, With<T>>();
        found.single(world).unwrap()
    }

    #[test]
    fn large_numbers_have_commas() {
        let expected = [
            (0, "0"),
            (999, "999"),
            (1_000, "1,000"),
            (45_678, "45,678"),
            (1_234_567, "1,234,567"),
        ];
        for (number, words) in expected {
            assert_eq!(grouped(number), words);
        }
    }
}
