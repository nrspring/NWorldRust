//! The look of the cards that ask the player something, and what all of them have in common.

use bevy::{
    input_focus::{AcquireFocus, FocusCause, InputFocus, tab_navigation::TabGroup},
    prelude::*,
    text::{EditableText, LineBreak, TextEditChange},
    time::Real,
    ui_widgets::TextInput,
};
use world_view_bevy::widgets::{
    BRASS, CoversMap, GAP, INK, LINE, MUTED, Modal, PAPER, WARNING, bold, filled_text_field,
    shadow, text,
};

use crate::{footer, names};

/// How long a card needs to get to its place, in seconds, and how far it comes from below, in
/// window pixels.
const ARRIVING: f32 = 0.35;
const RISE: f32 = 28.0;

/// How dark it gets around a card in the middle.
const DARKNESS: f32 = 0.55;

/// How wide such a card is, and one at the bottom, in window pixels.
const WIDTH: f32 = 640.0;
const LOW_WIDTH: f32 = 470.0;

/// How many steps there are at the beginning of a game.
const STEPS: usize = 4;

pub struct CardsPlugin;

impl Plugin for CardsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (arrive, darken, keep_focus))
            .add_observer(clear_notice);
    }
}

/// Has fields to fill in. As long as it is there, all keys are for them.
#[derive(Component)]
#[require(Modal)]
pub struct Form;

/// Says what is wrong with what the player has typed. It is empty until they want to go on.
#[derive(Component)]
pub struct Notice;

/// A card that isn't in its place yet. This goes from 0 to 1.
#[derive(Component, Default)]
pub struct Arriving(f32);

/// What is around a card in the middle, with how far it is on the way to being dark.
#[derive(Component, Default)]
struct Shade(f32);

/// Spawns a card of this size in the middle of the window. Everything else is darker as long as it
/// is there. The `tag` is for what covers the window.
pub fn spawn_middle_card(
    commands: &mut Commands,
    tag: impl Bundle,
    size: Node,
    fill: impl FnOnce(&mut ChildSpawnerCommands),
) -> Entity {
    let everything = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    };
    let card = Node {
        max_width: percent(94),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(13)),
        ..size
    };
    let mut cover = commands.spawn((
        tag,
        TabGroup::modal(),
        GlobalZIndex(1),
        everything,
        Shade::default(),
        BackgroundColor(Color::NONE),
    ));
    cover.observe(keep_inside).with_children(|everything| {
        everything
            .spawn((
                card,
                Arriving::default(),
                BackgroundColor(INK.with_alpha(0.98)),
                BorderColor::all(LINE),
                shadow(),
            ))
            .with_children(fill);
    });
    cover.id()
}

/// Spawns a form there. It has a picture on the left, and what `fill` spawns next to that.
pub fn spawn_card(
    commands: &mut Commands,
    tag: impl Component,
    spawn_picture: impl FnOnce(&mut ChildSpawnerCommands),
    fill: impl FnOnce(&mut ChildSpawnerCommands),
) -> Entity {
    let size = Node {
        width: px(WIDTH),
        ..default()
    };
    let picture = Node {
        width: px(196),
        flex_shrink: 0.0,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        border: UiRect::right(px(1)),
        border_radius: BorderRadius::left(px(12)),
        ..default()
    };
    let contents = Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        padding: UiRect::all(px(24)),
        ..column(0.0)
    };
    spawn_middle_card(commands, (tag, Form), size, |card| {
        card.spawn((
            picture,
            BackgroundColor(Color::BLACK.with_alpha(0.22)),
            BorderColor::all(LINE.with_alpha(0.07)),
        ))
        .with_children(spawn_picture);
        card.spawn(contents).with_children(fill);
    })
}

/// Spawns a card at the bottom of the window. The map stays in view behind it.
pub fn spawn_low_card(
    commands: &mut Commands,
    tag: impl Component,
    extra: impl Bundle,
    fill: impl FnOnce(&mut ChildSpawnerCommands),
) -> Entity {
    // As wide as the window, to center the card in it.
    let row = Node {
        position_type: PositionType::Absolute,
        left: px(0),
        right: px(0),
        bottom: px(footer::HEIGHT + GAP),
        justify_content: JustifyContent::Center,
        ..default()
    };
    let card = Node {
        // The map doesn't have to stay clear of it, so this isn't its `width`.
        min_width: px(LOW_WIDTH),
        max_width: px(LOW_WIDTH),
        padding: UiRect::axes(px(20), px(14)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(13)),
        ..column(0.0)
    };
    let mut place = commands.spawn((tag, row, Pickable::IGNORE));
    place.with_children(|row| {
        row.spawn((
            card,
            CoversMap,
            TabGroup::modal(),
            Arriving::default(),
            BackgroundColor(INK),
            BorderColor::all(LINE),
            shadow(),
            extra,
        ))
        .observe(keep_inside)
        .with_children(fill);
    });
    place.id()
}

/// A click next to the fields would otherwise leave the keyboard without any of them.
fn keep_inside(mut acquire: On<AcquireFocus>) {
    acquire.propagate(false);
}

/// A column of things with some space between them, in window pixels.
pub fn column(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(gap),
        ..default()
    }
}

/// Says what to do, and which of the steps at the beginning this is, if it is one of them.
pub fn spawn_title(card: &mut ChildSpawnerCommands, step: Option<usize>, title: &str) {
    if let Some(step) = step {
        let above = Node {
            margin: UiRect::bottom(px(12)),
            ..default()
        };
        card.spawn(above)
            .with_children(|above| spawn_step(above, step));
    }
    card.spawn(bold(title, 23.0, PAPER));
}

/// The same in a single line, for a card at the bottom.
pub fn spawn_low_title(card: &mut ChildSpawnerCommands, step: Option<usize>, title: &str) {
    let row = Node {
        align_items: AlignItems::Center,
        justify_content: JustifyContent::SpaceBetween,
        ..default()
    };
    card.spawn(row).with_children(|row| {
        row.spawn(bold(title, 18.0, PAPER));
        if let Some(step) = step {
            spawn_step(row, step);
        }
    });
}

fn spawn_step(parent: &mut ChildSpawnerCommands, step: usize) {
    let row = Node {
        align_items: AlignItems::Center,
        column_gap: px(5),
        ..default()
    };
    parent.spawn(row).with_children(|row| {
        for number in 1..=STEPS {
            let bar = Node {
                width: px(26),
                height: px(3),
                border_radius: BorderRadius::MAX,
                ..default()
            };
            let color = match number <= step {
                true => BRASS,
                false => MUTED.with_alpha(0.25),
            };
            row.spawn((bar, BackgroundColor(color)));
        }
        let place = Node {
            margin: UiRect::left(px(7)),
            ..default()
        };
        row.spawn((text(format!("Step {step} of {STEPS}"), 12.0, MUTED), place));
    });
}

/// Spawns a field with its label above it. In a row, all of them have the same width.
pub fn spawn_field(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    example: &str,
    most: usize,
    tag: impl Component,
) {
    spawn_filled_field(parent, label, "", example, most, tag);
}

/// The same with something in it already.
pub fn spawn_filled_field(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    content: &str,
    example: &str,
    most: usize,
    tag: impl Component,
) {
    let node = Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        ..column(5.0)
    };
    parent.spawn(node).with_children(|around| {
        around.spawn(text(label, 12.0, MUTED));
        around.spawn(filled_text_field(
            content,
            example,
            most,
            names::is_allowed,
            tag,
        ));
    });
}

/// A row for the buttons at the end of a card. What is wrong goes above it.
pub fn spawn_end(card: &mut ChildSpawnerCommands, fill: impl FnOnce(&mut ChildSpawnerCommands)) {
    let notice = Node {
        // Always as high as a line of text, so that nothing moves when there is one.
        min_height: px(20),
        margin: UiRect::vertical(px(8)),
        ..default()
    };
    card.spawn((
        Notice,
        text("", 13.0, WARNING),
        TextLayout::linebreak(LineBreak::WordOrCharacter),
        notice,
    ));
    spawn_buttons(card, 0.0, fill);
}

/// A row for buttons, with some space above it, in window pixels.
pub fn spawn_buttons(
    card: &mut ChildSpawnerCommands,
    space: f32,
    fill: impl FnOnce(&mut ChildSpawnerCommands),
) {
    let row = Node {
        margin: UiRect::top(px(space)),
        justify_content: JustifyContent::End,
        column_gap: px(8),
        ..default()
    };
    card.spawn(row).with_children(fill);
}

/// How far something is on its way in this frame, given how far it was before.
fn progress(before: f32, time: &Time<Real>) -> f32 {
    // The first frame can take long.
    (before + time.delta_secs().min(0.05) / ARRIVING).min(1.0)
}

fn arrive(
    time: Res<Time<Real>>,
    mut cards: Query<(Entity, &mut Arriving, &mut UiTransform)>,
    mut commands: Commands,
) {
    for (card, mut way, mut transform) in &mut cards {
        way.0 = progress(way.0, &time);
        transform.translation = Val2::px(0.0, RISE * (1.0 - way.0).powi(3));
        if way.0 == 1.0 {
            commands.entity(card).remove::<Arriving>();
        }
    }
}

fn darken(
    time: Res<Time<Real>>,
    mut shades: Query<(Entity, &mut Shade, &mut BackgroundColor)>,
    mut commands: Commands,
) {
    for (shade, mut way, mut color) in &mut shades {
        way.0 = progress(way.0, &time);
        color.0 = Color::BLACK.with_alpha(DARKNESS * way.0);
        if way.0 == 1.0 {
            commands.entity(shade).remove::<Shade>();
        }
    }
}

/// Puts the focus on the first field that is still empty when it isn't in the form.
fn keep_focus(
    forms: Query<Entity, With<Form>>,
    children: Query<&Children>,
    fields: Query<&EditableText, With<TextInput>>,
    mut focus: ResMut<InputFocus>,
) {
    let Some(form) = forms.iter().next() else {
        return;
    };
    let parts = || children.iter_descendants_depth_first(form);
    if focus.get().is_some_and(|it| parts().any(|part| part == it)) {
        return;
    }
    let is_empty = |part: &Entity| {
        let field = fields.get(*part);
        field.is_ok_and(|it| it.value().to_string().is_empty())
    };
    let first = parts().find(is_empty);
    let first = first.or_else(|| parts().find(|it| fields.contains(*it)));
    if let Some(field) = first {
        focus.set(field, FocusCause::Navigated);
    }
}

/// What was wrong may not be wrong anymore.
fn clear_notice(_: On<TextEditChange>, mut notices: Query<&mut Text, With<Notice>>) {
    for mut notice in &mut notices {
        notice.set_if_neq(Text::default());
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[derive(Component)]
    struct First;

    #[derive(Component)]
    struct Second;

    /// A card with two fields.
    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .init_resource::<InputFocus>()
            .add_plugins(CardsPlugin)
            .add_systems(Startup, |mut commands: Commands| {
                spawn_card(
                    &mut commands,
                    Name::new("Card"),
                    |_| {},
                    |card| {
                        spawn_field(card, "One", "1", 5, First);
                        spawn_field(card, "Two", "2", 5, Second);
                        spawn_end(card, |_| {});
                    },
                );
            });
        app.update();
        app
    }

    fn find<T: Component>(app: &mut App) -> Entity {
        let world = app.world_mut();
        let mut found = world.query_filtered::<Entity, With<T>>();
        found.single(world).unwrap()
    }

    #[test]
    fn the_keyboard_is_always_for_a_field() {
        let mut app = app();
        let [first, second] = [find::<First>(&mut app), find::<Second>(&mut app)];
        let focus = |app: &App| app.world().resource::<InputFocus>().get();
        assert_eq!(focus(&app), Some(first));

        // It doesn't go back while the player is busy with another one.
        app.insert_resource(InputFocus::from_entity(second));
        app.update();
        assert_eq!(focus(&app), Some(second));

        app.world_mut()
            .entity_mut(first)
            .insert(EditableText::new("x"));
        let elsewhere = app.world_mut().spawn_empty().id();
        app.insert_resource(InputFocus::from_entity(elsewhere));
        app.update();
        assert_eq!(focus(&app), Some(second));
        app.world_mut()
            .entity_mut(second)
            .insert(EditableText::new("y"));
        app.insert_resource(InputFocus::default());
        app.update();
        assert_eq!(focus(&app), Some(first));

        let card = find::<Form>(&mut app);
        app.world_mut().entity_mut(card).despawn();
        app.insert_resource(InputFocus::default());
        app.update();
        assert_eq!(focus(&app), None);
    }

    #[test]
    fn cards_come_from_below() {
        let mut app = app();
        let form = find::<Form>(&mut app);
        let card = app.world().get::<Children>(form).unwrap()[0];
        let shown = |app: &App| {
            let Val::Px(height) = app.world().get::<UiTransform>(card).unwrap().translation.y
            else {
                panic!("it is somewhere else");
            };
            let darkness = app.world().get::<BackgroundColor>(form).unwrap().0.alpha();
            (height, darkness)
        };
        let mut before = shown(&app);
        assert_eq!(before, (RISE, 0.0));
        while app.world().get::<Arriving>(card).is_some() {
            app.world_mut()
                .resource_mut::<Time<Real>>()
                .advance_by(Duration::from_millis(16));
            app.update();
            let now = shown(&app);
            assert!(now.0 < before.0 && now.1 > before.1);
            before = now;
        }
        assert_eq!(before, (0.0, DARKNESS));
    }
}
