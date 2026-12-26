//! The panel for building bridges.

use bevy::{prelude::*, ui_widgets::Activate};
use world_view_bevy::{
    map::WorldMap,
    model_files::ModelFiles,
    roads::{NoBridge, RoadPlans, missing_parts},
    widgets::{Lit, Look, MUTED, PAPER, WARNING, below, button, options, text},
};

use crate::bridge_building::{Aim, BridgeTools, Raised, remove_all};

pub struct BridgeMenuPlugin;

impl Plugin for BridgeMenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(on_choice)
            .add_systems(Update, (show_choices, show_notes));
    }
}

/// What a button of the panel stands for.
#[derive(Component, Clone, Copy, PartialEq)]
enum Choice {
    Builds,
    Removes,
}

/// The lines of text that say something about bridges.
#[derive(Component, Clone, Copy)]
enum Note {
    /// Why there can't be any, or not at this place.
    Problem,
    /// What the next click does.
    Help,
    /// How many there are on the map.
    Count,
}

pub fn fill(panel: &mut ChildSpawnerCommands) {
    panel.spawn(options()).with_children(|row| {
        for (choice, label) in [(Choice::Builds, "Build"), (Choice::Removes, "Remove")] {
            row.spawn((button(Look::Option), choice))
                .with_child(text(label, 13.0, PAPER));
        }
    });
    panel.spawn((Note::Problem, text("", 12.0, WARNING), below(6.0)));
    panel.spawn((Note::Help, text("", 12.0, MUTED), below(6.0)));
    panel.spawn((Note::Count, text("", 13.0, PAPER), below(6.0)));
    panel.spawn(below(4.0)).with_children(|row| {
        row.spawn(button(Look::Quiet))
            .with_child(text("Remove all", 14.0, PAPER))
            .observe(|_: On<Activate>, mut commands: Commands| {
                commands.run_system_cached(remove_all);
            });
    });
}

fn on_choice(activate: On<Activate>, buttons: Query<&Choice>, mut tools: ResMut<BridgeTools>) {
    if let Ok(choice) = buttons.get(activate.event_target()) {
        tools.removes = *choice == Choice::Removes;
    }
}

fn show_choices(
    tools: Res<BridgeTools>,
    buttons: Query<(Entity, &Choice, Has<Lit>)>,
    mut commands: Commands,
) {
    for (button, choice, is_lit) in &buttons {
        let is_chosen = tools.removes == (*choice == Choice::Removes);
        if is_chosen && !is_lit {
            commands.entity(button).insert(Lit);
        } else if !is_chosen && is_lit {
            commands.entity(button).remove::<Lit>();
        }
    }
}

fn show_notes(
    tools: Res<BridgeTools>,
    plans: Res<RoadPlans>,
    files: Res<ModelFiles>,
    map: Option<Res<WorldMap>>,
    bridges: Query<(), With<Raised>>,
    mut notes: Query<(&Note, &mut Text, &mut Node)>,
) {
    if !tools.active {
        return;
    }
    for (note, mut content, mut node) in &mut notes {
        let words = match note {
            Note::Problem => problem(&tools, &plans, &files, map.is_some()),
            Note::Help => help(&tools, &plans),
            Note::Count => match bridges.iter().count() {
                0 => "You haven't built any bridges yet".into(),
                1 => "You have built 1 bridge".into(),
                count => format!("You have built {count} bridges"),
            },
        };
        // Otherwise, there would be gaps.
        let display = match words.is_empty() {
            true => Display::None,
            false => Display::Flex,
        };
        if node.display != display {
            node.display = display;
        }
        content.set_if_neq(Text(words));
    }
}

fn problem(tools: &BridgeTools, plans: &RoadPlans, files: &ModelFiles, has_map: bool) -> String {
    let missing: Vec<_> = missing_parts(files).collect();
    if !missing.is_empty() {
        let missing = missing.join(", ");
        return format!("There can't be any bridges without these models: {missing}");
    }
    if plans.are_ready() && !plans.has_regions() {
        return "This map isn't divided into regions, and bridges connect them. You can add them \
            in the World Generator."
            .into();
    }
    if has_map && !plans.are_ready() {
        return "Looking for places where bridges can go...".into();
    }
    match tools.aim {
        Aim::Blocked(problem) => why(problem).into(),
        _ => String::new(),
    }
}

/// Why there can't be a bridge. It is no problem if the cursor isn't on any water.
fn why(problem: NoBridge) -> &'static str {
    match problem {
        NoBridge::NoWater => "",
        NoBridge::TooWide => "The water is too wide here.",
        NoBridge::NoGround => {
            "A bridge can't stand here. It needs solid, even ground on both sides, and a road \
            could simply go around the end of the water."
        }
        NoBridge::TooClose => "There is a bridge here already.",
    }
}

fn help(tools: &BridgeTools, plans: &RoadPlans) -> String {
    let words = match tools.aim {
        Aim::Place(crossing) => {
            let [one, other] = crossing.ends().map(|end| plans.region_at(end));
            let use_of_it = match one == other {
                true => "Roads can lead to it, and those through this region can use it.",
                false => "Roads can lead over it from one of these regions to the other.",
            };
            let length = crossing.length();
            return format!("Click to build this. It is {length:.0} map pixels long. {use_of_it}");
        }
        Aim::Bridge(_) => {
            "Click to remove this bridge. Roads that can't get anywhere without it go away with it."
        }
        _ if tools.removes => "Click on a bridge to remove it.",
        _ => {
            "Point at a river or a lake to see the best bridge there. Roads and paths only cross \
            water on bridges that you have built."
        }
    };
    words.into()
}
