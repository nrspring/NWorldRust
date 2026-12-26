//! What is at the top of the window: a button to open a map, others for putting models, cities,
//! roads and bridges on it, and one for an explanation of how to move around.

use bevy::{input_focus::tab_navigation::TabGroup, prelude::*, ui_widgets::Activate};
use world_view_bevy::{
    controls::explain_controls,
    map::WorldMap,
    roads::RoadPlans,
    widgets::{
        CoversMap, GAP, Lit, Look, MUTED, PAPER, WARNING, bold, button, chevron, panel, shadow,
        text,
    },
};

use crate::{
    bridge_building::BridgeTools,
    bridge_menu, city_menu,
    files::{ChooseMap, MapFile},
    founding::Founding,
    model_menu,
    placing::Tools,
    road_building::RoadTools,
    road_menu,
};

/// How wide the panels are, in window pixels.
const WIDTH: f32 = 330.0;

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OpenMenu>()
            .add_systems(Startup, spawn_menus)
            .add_systems(
                Update,
                (
                    show_menus.run_if(resource_changed::<OpenMenu>),
                    show_message,
                ),
            );
    }
}

/// What can be opened with the buttons.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Models,
    Cities,
    Roads,
    Bridges,
    Controls,
}

/// The menu that is open.
#[derive(Resource, Default)]
struct OpenMenu(Option<Menu>);

#[derive(Component)]
struct MenuButton(Menu);

#[derive(Component)]
struct MenuPanel(Menu);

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
                    for (menu, label) in [
                        (Menu::Models, "Models"),
                        (Menu::Cities, "Cities"),
                        (Menu::Roads, "Roads"),
                        (Menu::Bridges, "Bridges"),
                        (Menu::Controls, "Controls"),
                    ] {
                        bar.spawn((button(Look::Menu), shadow(), MenuButton(menu)))
                            .with_children(|button| {
                                button.spawn(bold(label, 14.0, PAPER));
                                button.spawn(chevron());
                            })
                            .observe(move |_: On<Activate>, mut open: ResMut<OpenMenu>| {
                                open.0 = (open.0 != Some(menu)).then_some(menu);
                            });
                    }
                });
            column.spawn((MessagePanel, panel(WIDTH))).with_child((
                Message,
                text("", 13.0, MUTED),
                // File names can be long.
                TextLayout::linebreak(LineBreak::WordOrCharacter),
            ));
            column
                .spawn((MenuPanel(Menu::Models), panel(WIDTH)))
                .with_children(model_menu::fill);
            column
                .spawn((MenuPanel(Menu::Cities), panel(WIDTH)))
                .with_children(city_menu::fill);
            column
                .spawn((MenuPanel(Menu::Roads), panel(WIDTH)))
                .with_children(road_menu::fill);
            column
                .spawn((MenuPanel(Menu::Bridges), panel(WIDTH)))
                .with_children(bridge_menu::fill);
            column
                .spawn((MenuPanel(Menu::Controls), panel(WIDTH)))
                .with_children(explain_controls);
        });
}

fn show_menus(
    open: Res<OpenMenu>,
    buttons: Query<(Entity, &MenuButton)>,
    mut panels: Query<(&MenuPanel, &mut Node)>,
    mut tools: ResMut<Tools>,
    mut founding: ResMut<Founding>,
    mut roads: ResMut<RoadTools>,
    mut bridges: ResMut<BridgeTools>,
    mut plans: ResMut<RoadPlans>,
    mut commands: Commands,
) {
    for (button, MenuButton(menu)) in &buttons {
        if open.0 == Some(*menu) {
            commands.entity(button).insert(Lit);
        } else {
            commands.entity(button).remove::<Lit>();
        }
    }
    for (MenuPanel(menu), mut panel) in &mut panels {
        panel.display = match open.0 == Some(*menu) {
            true => Display::Flex,
            false => Display::None,
        };
    }
    // Otherwise, a click on the map could do something that nobody expects.
    tools.active = open.0 == Some(Menu::Models);
    founding.active = open.0 == Some(Menu::Cities);
    roads.active = open.0 == Some(Menu::Roads);
    bridges.active = open.0 == Some(Menu::Bridges);
    plans.is_needed = roads.active || bridges.active;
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
