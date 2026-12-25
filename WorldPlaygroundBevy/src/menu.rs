//! What is at the top of the window: a button to open a map, and one for an explanation of how to
//! move around.

use bevy::{input_focus::tab_navigation::TabGroup, prelude::*, ui_widgets::Activate};
use world_view_bevy::{
    controls::explain_controls,
    map::WorldMap,
    widgets::{
        CoversMap, GAP, Lit, Look, MUTED, PAPER, WARNING, bold, button, chevron, panel, shadow,
        text,
    },
};

use crate::files::{ChooseMap, MapFile};

/// How wide the panels are, in window pixels.
const WIDTH: f32 = 330.0;

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_menus)
            .add_systems(Update, show_message);
    }
}

/// The panel with the explanation.
#[derive(Component)]
struct Controls;

/// The panel that tells the user what to do as long as there is no map, or what went wrong.
#[derive(Component)]
struct MessagePanel;

#[derive(Component)]
struct Message;

fn spawn_menus(mut commands: Commands) {
    let column = Node {
        position_type: PositionType::Absolute,
        top: px(GAP),
        left: px(GAP),
        right: px(GAP),
        bottom: px(GAP),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Start,
        row_gap: px(8),
        ..default()
    };
    let bar = Node {
        flex_shrink: 0.0,
        column_gap: px(8),
        ..default()
    };
    commands
        .spawn((Name::new("Menus"), column, Pickable::IGNORE))
        .with_children(|column| {
            column
                .spawn((CoversMap, TabGroup::new(0), bar))
                .with_children(|bar| {
                    bar.spawn((button(Look::Menu), shadow()))
                        .with_child(bold("Open map", 14.0, PAPER))
                        .observe(|_: On<Activate>, mut choices: MessageWriter<ChooseMap>| {
                            choices.write(ChooseMap);
                        });
                    bar.spawn((button(Look::Menu), shadow()))
                        .with_children(|button| {
                            button.spawn(bold("Controls", 14.0, PAPER));
                            button.spawn(chevron());
                        })
                        .observe(toggle_controls);
                });
            column.spawn((MessagePanel, panel(WIDTH))).with_child((
                Message,
                text("", 13.0, MUTED),
                // File names can be long.
                TextLayout::linebreak(LineBreak::WordOrCharacter),
            ));
            let mut controls = column.spawn((Controls, panel(WIDTH)));
            controls.with_children(explain_controls);
            controls
                .entry::<Node>()
                .and_modify(|mut node| node.display = Display::None);
        });
}

fn toggle_controls(
    activate: On<Activate>,
    mut panel: Single<&mut Node, With<Controls>>,
    mut commands: Commands,
) {
    let mut button = commands.entity(activate.event_target());
    if panel.display == Display::None {
        panel.display = Display::Flex;
        button.insert(Lit);
    } else {
        panel.display = Display::None;
        button.remove::<Lit>();
    }
}

fn show_message(
    file: Res<MapFile>,
    map: Option<Res<WorldMap>>,
    mut panel: Single<&mut Node, With<MessagePanel>>,
    mut message: Single<(&mut Text, &mut TextColor), With<Message>>,
) {
    let (content, color) = match (file.opening(), file.problem()) {
        (Some(name), _) => (format!("Opening {name}..."), MUTED),
        (None, Some(problem)) => (problem.into(), WARNING),
        (None, None) if map.is_none() => (
            "Open a map that you saved in the World Generator.".into(),
            MUTED,
        ),
        (None, None) => (String::new(), MUTED),
    };
    let display = match content.is_empty() {
        true => Display::None,
        false => Display::Flex,
    };
    if panel.display != display {
        panel.display = display;
    }
    message.0.set_if_neq(Text(content));
    message.1.set_if_neq(TextColor(color));
}
