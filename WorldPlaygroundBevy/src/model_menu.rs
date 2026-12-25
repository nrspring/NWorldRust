//! The panel for placing models on the map.

use std::{fs, path::Path, process::Command};

use bevy::{
    prelude::*,
    ui_widgets::{Activate, SliderRange, SliderThumb, SliderValue, ValueChange},
};
use world_view_bevy::{
    model_files::ModelFiles,
    models::Shape,
    widgets::{
        Fill, Lit, Look, MUTED, PAPER, WARNING, below, bold, button, options, row, slider, text,
    },
};

use crate::placing::{Placed, Preview, Tools, remove_all};

/// The program that shows a folder.
const FILE_MANAGER: &str = if cfg!(windows) {
    "explorer"
} else if cfg!(target_os = "macos") {
    "open"
} else {
    "xdg-open"
};

pub struct ModelMenuPlugin;

impl Plugin for ModelMenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(on_choice).add_systems(
            Update,
            (
                list_models.run_if(resource_changed::<ModelFiles>),
                show_choices,
                show_settings.run_if(resource_changed::<Tools>),
                show_notes,
            )
                .chain(),
        );
    }
}

/// What a button of the panel stands for.
#[derive(Component, Clone, PartialEq)]
enum Choice {
    /// Whether clicks remove models.
    Removes(bool),
    /// The model that they place.
    Model(String),
}

/// The part of the panel that is only there for placing models.
#[derive(Component)]
struct ForPlacing;

/// The box with a button for each model.
#[derive(Component)]
struct ModelList;

/// What a slider changes.
#[derive(Component, Clone, Copy, PartialEq)]
enum Setting {
    Heading,
    Size,
}

impl Setting {
    /// The first and the last value.
    fn range(self) -> (f32, f32) {
        match self {
            Self::Heading => (0.0, 345.0),
            Self::Size => (0.1, 3.0),
        }
    }

    fn step(self) -> f32 {
        match self {
            Self::Heading => 15.0,
            Self::Size => 0.05,
        }
    }

    fn of(self, tools: &Tools) -> f32 {
        match self {
            Self::Heading => tools.heading,
            Self::Size => tools.size,
        }
    }
}

/// The number next to a slider.
#[derive(Component)]
struct Readout;

/// The lines of text that say something about the models.
#[derive(Component, Clone, Copy)]
enum Note {
    /// How large the chosen one is, or why it can't be shown.
    Chosen,
    /// How many there are on the map.
    Count,
    Help,
}

pub fn fill(panel: &mut ChildSpawnerCommands) {
    panel.spawn(options()).with_children(|row| {
        for (removes, label) in [(false, "Place"), (true, "Remove")] {
            row.spawn((button(Look::Option), Choice::Removes(removes)))
                .with_child(text(label, 13.0, PAPER));
        }
    });
    let part = Node {
        flex_shrink: 0.0,
        flex_direction: FlexDirection::Column,
        row_gap: px(4),
        ..default()
    };
    panel.spawn((ForPlacing, part)).with_children(|part| {
        part.spawn((bold("MODEL", 10.5, MUTED), below(8.0)));
        part.spawn((ModelList, options()))
            .entry::<Node>()
            .and_modify(|mut node| {
                node.flex_wrap = FlexWrap::Wrap;
                node.row_gap = px(3);
            });
        part.spawn((Note::Chosen, text("", 12.0, MUTED), below(2.0)));
        for (setting, label) in [(Setting::Heading, "Direction"), (Setting::Size, "Size")] {
            part.spawn(row(23.0))
                .with_children(|row| spawn_setting(row, setting, label));
        }
    });
    panel.spawn((
        Note::Help,
        text("", 12.0, MUTED),
        below(6.0),
        // Folders can have long names.
        TextLayout::linebreak(LineBreak::WordOrCharacter),
    ));
    panel.spawn((Note::Count, text("", 13.0, PAPER), below(6.0)));
    panel.spawn(below(4.0)).with_children(|row| {
        row.spawn(button(Look::Quiet))
            .with_child(text("Remove all", 14.0, PAPER))
            .observe(
                |_: On<Activate>, placed: Query<Entity, With<Placed>>, mut commands: Commands| {
                    remove_all(placed.iter(), &mut commands);
                },
            );
        row.spawn(button(Look::Quiet))
            .with_child(text("Open folder", 14.0, PAPER))
            .observe(|_: On<Activate>, files: Res<ModelFiles>| open_folder(files.folder()));
    });
}

fn spawn_setting(row: &mut ChildSpawnerCommands, setting: Setting, label: &str) {
    let wide = |width: f32| Node {
        width: px(width),
        flex_shrink: 0.0,
        ..default()
    };
    let (first, last) = setting.range();
    row.spawn((text(label, 13.0, PAPER), wide(70.0)));
    let range = SliderRange::new(first, last);
    row.spawn(slider(range, setting.step(), 2, setting))
        .observe(on_slider_moved);
    row.spawn((
        Readout,
        setting,
        text("", 13.0, MUTED),
        TextLayout::justify(Justify::Right),
        wide(42.0),
    ));
}

/// Shows the folder in a window of the operating system.
fn open_folder(folder: &Path) {
    let opened =
        fs::create_dir_all(folder).and_then(|()| Command::new(FILE_MANAGER).arg(folder).spawn());
    if let Err(why) = opened {
        warn!("couldn't show {}: {why}", folder.display());
    }
}

fn on_choice(activate: On<Activate>, buttons: Query<&Choice>, mut tools: ResMut<Tools>) {
    match buttons.get(activate.event_target()) {
        Ok(Choice::Removes(removes)) => tools.removes = *removes,
        Ok(Choice::Model(name)) => tools.model = Some(name.clone()),
        Err(_) => {}
    }
}

fn on_slider_moved(
    change: On<ValueChange<f32>>,
    sliders: Query<&Setting>,
    mut tools: ResMut<Tools>,
) {
    let Ok(setting) = sliders.get(change.source) else {
        return;
    };
    let value = (change.value / setting.step()).round() * setting.step();
    if value != setting.of(&tools) {
        match setting {
            Setting::Heading => tools.heading = value,
            Setting::Size => tools.size = value,
        }
    }
}

/// Makes a button for each model, whenever there are other ones than before.
fn list_models(
    files: Res<ModelFiles>,
    list: Single<Entity, With<ModelList>>,
    mut listed: Local<Vec<String>>,
    mut commands: Commands,
) {
    let names: Vec<String> = files.names().map(Into::into).collect();
    if *listed == names {
        return;
    }
    commands
        .entity(*list)
        .despawn_children()
        .with_children(|list| {
            for name in &names {
                list.spawn((button(Look::Option), Choice::Model(name.clone())))
                    .with_child(text(in_words(name), 13.0, PAPER))
                    .entry::<Node>()
                    // As wide as the name.
                    .and_modify(|mut node| {
                        node.flex_grow = 0.0;
                        node.flex_basis = auto();
                    });
            }
        });
    *listed = names;
}

/// Turns `oil_derrick` into `Oil derrick`.
fn in_words(name: &str) -> String {
    let words = name.replace('_', " ");
    let mut letters = words.chars();
    letters.next().map_or(String::new(), |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

fn show_choices(
    tools: Res<Tools>,
    buttons: Query<(Entity, &Choice, Has<Lit>)>,
    mut part: Single<&mut Node, With<ForPlacing>>,
    mut commands: Commands,
) {
    for (button, choice, is_lit) in &buttons {
        let is_chosen = match choice {
            Choice::Removes(removes) => tools.removes == *removes,
            Choice::Model(name) => tools.model.as_ref() == Some(name),
        };
        if is_chosen && !is_lit {
            commands.entity(button).insert(Lit);
        } else if !is_chosen && is_lit {
            commands.entity(button).remove::<Lit>();
        }
    }
    let display = match tools.removes {
        true => Display::None,
        false => Display::Flex,
    };
    if part.display != display {
        part.display = display;
    }
}

/// Moves the sliders to where the settings are.
fn show_settings(
    tools: Res<Tools>,
    sliders: Query<(Entity, &Setting), With<SliderValue>>,
    mut fills: Query<(&Setting, &mut Node), (With<Fill>, Without<SliderThumb>)>,
    mut thumbs: Query<(&Setting, &mut Node), With<SliderThumb>>,
    mut readouts: Query<(&Setting, &mut Text), With<Readout>>,
    mut commands: Commands,
) {
    let position = |setting: &Setting| {
        let (first, last) = setting.range();
        percent(100.0 * (setting.of(&tools) - first) / (last - first))
    };
    for (slider, setting) in &sliders {
        commands
            .entity(slider)
            .insert(SliderValue(setting.of(&tools)));
    }
    for (setting, mut fill) in &mut fills {
        fill.width = position(setting);
    }
    for (setting, mut thumb) in &mut thumbs {
        thumb.left = position(setting);
    }
    for (setting, mut readout) in &mut readouts {
        readout.0 = match setting {
            Setting::Heading => format!("{:.0}°", tools.heading),
            Setting::Size => format!("{:.0}%", 100.0 * tools.size),
        };
    }
}

fn show_notes(
    tools: Res<Tools>,
    files: Res<ModelFiles>,
    placed: Query<(), With<Placed>>,
    preview: Query<&Shape, With<Preview>>,
    mut notes: Query<(&Note, &mut Text, &mut TextColor)>,
) {
    let problem = tools.model.as_deref().and_then(|name| files.problem(name));
    let chosen = match (problem, preview.single()) {
        (Some(problem), _) => problem.into(),
        (None, Ok(shape)) => {
            let [wide, deep, _] = (tools.size * (shape.max - shape.min).xzy()).to_array();
            let high = tools.size * shape.max.y;
            format!("{wide:.1} wide, {deep:.1} deep and {high:.1} high, in map pixels")
        }
        (None, Err(_)) => String::new(),
    };
    let count = match placed.count() {
        0 => "No models on the map".into(),
        1 => "1 model on the map".into(),
        count => format!("{count} models on the map"),
    };
    let help = if files.names().next().is_none() {
        format!(
            "Export models from Blender as .glb files into this folder: {}",
            files.folder().display()
        )
    } else if tools.removes {
        "Click on a model to remove it, drag to move the map.".into()
    } else {
        "Click to place a model, drag to move the map. R turns it. New and changed .glb files in \
        the folder show up by themselves."
            .into()
    };
    for (note, mut content, mut color) in &mut notes {
        let (words, shade) = match note {
            Note::Chosen if problem.is_some() => (&chosen, WARNING),
            Note::Chosen => (&chosen, MUTED),
            Note::Count => (&count, PAPER),
            Note::Help => (&help, MUTED),
        };
        if content.0 != *words {
            content.0.clone_from(words);
        }
        color.set_if_neq(TextColor(shade));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_easy_to_read() {
        assert_eq!(in_words("oil_derrick"), "Oil derrick");
        assert_eq!(in_words("Öltank 2"), "Öltank 2");
        assert_eq!(in_words(""), "");
    }
}
