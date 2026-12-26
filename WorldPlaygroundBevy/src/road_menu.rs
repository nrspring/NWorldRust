//! The panel for building roads and paths.

use bevy::{prelude::*, ui_widgets::Activate};
use world_view_bevy::{
    map::WorldMap,
    model_files::ModelFiles,
    roads::{Joint, Road, RoadKind, RoadPlans, missing_parts},
    widgets::{Lit, Look, MUTED, PAPER, WARNING, below, button, options, text},
};

use crate::{
    road_building::{Aim, Laid, RoadTools, remove_all},
    road_net::connect_all,
};

pub struct RoadMenuPlugin;

impl Plugin for RoadMenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(on_choice)
            .add_systems(Update, (show_choices, show_notes));
    }
}

/// What a button of the panel stands for.
#[derive(Component, Clone, Copy, PartialEq)]
enum Choice {
    /// Clicks build this.
    Builds(RoadKind),
    Removes,
}

/// The lines of text that say something about roads.
#[derive(Component, Clone, Copy)]
enum Note {
    /// Why there can't be any, or not all of a road.
    Problem,
    /// What the next click does.
    Help,
    /// How many there are on the map.
    Count,
}

pub fn fill(panel: &mut ChildSpawnerCommands) {
    panel.spawn(options()).with_children(|row| {
        for (choice, label) in [
            (Choice::Builds(RoadKind::Path), "Dirt path"),
            (Choice::Builds(RoadKind::Paved), "Paved road"),
            (Choice::Removes, "Remove"),
        ] {
            row.spawn((button(Look::Option), choice))
                .with_child(text(label, 13.0, PAPER));
        }
    });
    panel.spawn((Note::Problem, text("", 12.0, WARNING), below(6.0)));
    panel.spawn((Note::Help, text("", 12.0, MUTED), below(6.0)));
    panel.spawn((Note::Count, text("", 13.0, PAPER), below(6.0)));
    panel.spawn(below(4.0)).with_children(|row| {
        row.spawn(button(Look::Quiet))
            .with_child(text("Connect all cities", 14.0, PAPER))
            .observe(|_: On<Activate>, mut commands: Commands| {
                commands.run_system_cached(connect_all);
            });
        row.spawn(button(Look::Quiet))
            .with_child(text("Remove all", 14.0, PAPER))
            .observe(|_: On<Activate>, mut commands: Commands| {
                commands.run_system_cached(remove_all);
            });
    });
}

fn on_choice(activate: On<Activate>, buttons: Query<&Choice>, mut tools: ResMut<RoadTools>) {
    let choice = buttons.get(activate.event_target());
    if choice.is_ok() {
        tools.notice = None;
    }
    match choice {
        Ok(Choice::Builds(kind)) => {
            tools.removes = false;
            tools.kind = *kind;
        }
        Ok(Choice::Removes) => tools.removes = true,
        Err(_) => {}
    }
}

fn show_choices(
    tools: Res<RoadTools>,
    buttons: Query<(Entity, &Choice, Has<Lit>)>,
    mut commands: Commands,
) {
    for (button, choice, is_lit) in &buttons {
        let is_chosen = match choice {
            Choice::Builds(kind) => !tools.removes && tools.kind == *kind,
            Choice::Removes => tools.removes,
        };
        if is_chosen && !is_lit {
            commands.entity(button).insert(Lit);
        } else if !is_chosen && is_lit {
            commands.entity(button).remove::<Lit>();
        }
    }
}

fn show_notes(
    tools: Res<RoadTools>,
    plans: Res<RoadPlans>,
    files: Res<ModelFiles>,
    map: Option<Res<WorldMap>>,
    roads: Query<&Road, With<Laid>>,
    mut notes: Query<(&Note, &mut Text, &mut Node)>,
) {
    if !tools.active {
        return;
    }
    for (note, mut content, mut node) in &mut notes {
        let words = match note {
            Note::Problem => problem(&tools, &plans, &files, map.is_some()),
            Note::Help => help(&tools),
            Note::Count => count(roads.iter()),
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

fn problem(tools: &RoadTools, plans: &RoadPlans, files: &ModelFiles, has_map: bool) -> String {
    if plans.are_ready() && !plans.has_regions() {
        return "This map isn't divided into regions, and roads go from region to region. You can \
            add them in the World Generator."
            .into();
    }
    if has_map && !plans.are_ready() {
        return "Looking for places where roads can go...".into();
    }
    if let Aim::End(_, None) = tools.aim {
        return "There is no way for a road to get there.".into();
    }
    if let Some(notice) = tools.notice {
        return notice.into();
    }
    let missing: Vec<_> = missing_parts(files).collect();
    match missing.is_empty() {
        true => String::new(),
        false => format!(
            "There can't be any bridges without these models: {}",
            missing.join(", ")
        ),
    }
}

fn help(tools: &RoadTools) -> String {
    if let Aim::End(_, Some((length, bridges))) = tools.aim {
        let bridges = match bridges {
            0 => String::new(),
            1 => " and needs a bridge".into(),
            count => format!(" and needs {count} bridges"),
        };
        return format!("Click to build this. It is {length:.0} map pixels long{bridges}.");
    }
    let words = match (tools.removes, tools.first) {
        (true, _) => "Click on a road to remove it.",
        (false, None) => {
            "Click on a marker to begin: the round one is the middle of a region, and the square \
            ones are the middles of its edges."
        }
        (false, Some(Joint::Middle(_))) => {
            "Now click on one of the edges. Click anywhere else or press Esc to let go."
        }
        (false, Some(Joint::Edge(..))) => {
            "Now click on the middle of one of both regions, or on another of their edges. Click \
            anywhere else or press Esc to let go."
        }
    };
    words.into()
}

/// Every piece goes from one marker to another one.
fn count<'a>(roads: impl Iterator<Item = &'a Road>) -> String {
    let mut counts = [0, 0];
    for road in roads {
        counts[usize::from(road.kind == RoadKind::Paved)] += 1;
    }
    let pieces = |count: usize, kind: &str| match count {
        1 => format!("1 piece of {kind}"),
        count => format!("{count} pieces of {kind}"),
    };
    match counts {
        [0, 0] => "No roads on the map".into(),
        [paths, 0] => pieces(paths, "dirt path"),
        [0, paved] => pieces(paved, "paved road"),
        [paths, paved] => format!("{} and {paved} of paved road", pieces(paths, "dirt path")),
    }
}

#[cfg(test)]
mod tests {
    use world_view_bevy::{
        region::{RegionId, RegionKind},
        roads::Segment,
    };

    use super::*;

    #[test]
    fn says_how_many_there_are() {
        let [one, other] = [1, 2].map(|number| RegionId::new(RegionKind::Land, number));
        let [path, paved] = [RoadKind::Path, RoadKind::Paved]
            .map(|kind| Road::new(Segment::to_edge(one, other), kind));
        assert_eq!(count([].iter()), "No roads on the map");
        assert_eq!(count([path].iter()), "1 piece of dirt path");
        assert_eq!(count([paved, paved].iter()), "2 pieces of paved road");
        let both = "2 pieces of dirt path and 1 of paved road";
        assert_eq!(count([path, paved, path].iter()), both);
    }
}
