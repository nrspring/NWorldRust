//! The panel for founding cities and changing them.

use bevy::{
    prelude::*,
    ui_widgets::{Activate, SliderRange, SliderThumb, SliderValue, ValueChange},
};
use world_view_bevy::{
    cities::{City, Kind, missing},
    map::WorldMap,
    model_files::ModelFiles,
    widgets::{Fill, Look, MUTED, PAPER, WARNING, below, bold, button, row, slider, text},
};

use crate::founding::{Founded, Founding, POWERS, population_at, remove_all, vary};

pub struct CityMenuPlugin;

impl Plugin for CityMenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                show_population.run_if(resource_changed::<Founding>),
                show_notes,
            ),
        );
    }
}

/// Marks the slider for the population and its parts.
#[derive(Component, Clone, Copy)]
struct Population;

/// The number of people above the slider.
#[derive(Component)]
struct Readout;

/// The part of the panel that is only there while a city is chosen.
#[derive(Component)]
struct ForChosen;

/// The lines of text that say something about cities.
#[derive(Component, Clone, Copy)]
enum Note {
    /// Why there is no city, or not a whole one.
    Problem,
    /// The buildings of the chosen one.
    Buildings,
    /// How many cities there are on the map.
    Count,
}

pub fn fill(panel: &mut ChildSpawnerCommands) {
    panel.spawn(row(23.0)).with_children(|row| {
        let wide = Node {
            flex_grow: 1.0,
            ..default()
        };
        row.spawn((bold("POPULATION", 10.5, MUTED), wide));
        row.spawn((Readout, text("", 14.0, PAPER)));
    });
    panel.spawn(row(23.0)).with_children(|row| {
        let range = SliderRange::new(POWERS.0, POWERS.1);
        row.spawn(slider(range, 0.05, 3, Population)).observe(
            |change: On<ValueChange<f32>>, mut founding: ResMut<Founding>| {
                let population = population_at(change.value);
                if founding.population != population {
                    founding.population = population;
                }
            },
        );
    });
    panel.spawn((Note::Buildings, text("", 12.0, MUTED), below(2.0)));
    panel.spawn((ForChosen, below(6.0))).with_children(|row| {
        row.spawn(button(Look::Quiet))
            .with_child(text("Another layout", 14.0, PAPER))
            .observe(|_: On<Activate>, mut commands: Commands| {
                commands.run_system_cached(vary);
            });
        row.spawn(button(Look::Quiet))
            .with_child(text("Remove", 14.0, PAPER))
            .observe(
                |_: On<Activate>, mut founding: ResMut<Founding>, mut commands: Commands| {
                    if let Some(city) = founding.chosen.take() {
                        commands.entity(city).despawn();
                    }
                },
            );
    });
    panel.spawn((Note::Problem, text("", 12.0, WARNING), below(6.0)));
    panel.spawn((
        text(
            "Click on land to found a city, or on a region with a city to choose that one. The \
            slider says how many people live there. No city grows beyond its region.",
            12.0,
            MUTED,
        ),
        below(6.0),
    ));
    panel.spawn((Note::Count, text("", 13.0, PAPER), below(6.0)));
    panel.spawn(below(4.0)).with_children(|row| {
        row.spawn(button(Look::Quiet))
            .with_child(text("Fill the map", 14.0, PAPER))
            .observe(
                |_: On<Activate>, map: Option<Res<WorldMap>>, mut founding: ResMut<Founding>| {
                    if let Some(map) = map {
                        founding.fill(&map);
                    }
                },
            );
        row.spawn(button(Look::Quiet))
            .with_child(text("Remove all", 14.0, PAPER))
            .observe(|_: On<Activate>, mut commands: Commands| {
                commands.run_system_cached(remove_all);
            });
    });
}

/// Moves the slider to where it belongs.
fn show_population(
    founding: Res<Founding>,
    slider: Query<Entity, (With<Population>, With<SliderValue>)>,
    mut fills: Query<&mut Node, (With<Population>, With<Fill>, Without<SliderThumb>)>,
    mut thumbs: Query<&mut Node, (With<Population>, With<SliderThumb>)>,
    mut readouts: Query<&mut Text, With<Readout>>,
    mut commands: Commands,
) {
    let power = (founding.population as f32).log10();
    let position = percent(100.0 * (power - POWERS.0) / (POWERS.1 - POWERS.0));
    for slider in &slider {
        commands.entity(slider).insert(SliderValue(power));
    }
    for mut fill in &mut fills {
        fill.width = position;
    }
    for mut thumb in &mut thumbs {
        thumb.left = position;
    }
    for mut readout in &mut readouts {
        readout.0 = with_commas(founding.population);
    }
}

/// Turns 12000 into `12,000`.
fn with_commas(number: u32) -> String {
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

/// What one and what several buildings of a kind are called.
fn words(kind: Kind) -> [&'static str; 2] {
    match kind {
        Kind::Cottage => ["cottage", "cottages"],
        Kind::Townhouse => ["townhouse", "townhouses"],
        Kind::Block => ["large house", "large houses"],
        Kind::Church => ["church", "churches"],
        Kind::MarketHall => ["market hall", "market halls"],
        Kind::TownHall => ["town hall", "town halls"],
        Kind::Cathedral => ["cathedral", "cathedrals"],
    }
}

/// Says what there is in a city.
fn describe(city: &City) -> String {
    let kinds = Kind::ALL.into_iter().filter_map(|kind| {
        let [one, several] = words(kind);
        match city.count(kind) {
            0 => None,
            1 => Some(format!("1 {one}")),
            count => Some(format!("{count} {several}")),
        }
    });
    kinds.collect::<Vec<_>>().join(", ")
}

fn show_notes(
    founding: Res<Founding>,
    files: Res<ModelFiles>,
    chosen: Query<Ref<City>, With<Founded>>,
    cities: Query<(), With<Founded>>,
    mut part: Single<&mut Node, With<ForChosen>>,
    mut notes: Query<(&Note, &mut Text, &mut Node), Without<ForChosen>>,
) {
    let city = founding.chosen.and_then(|it| chosen.get(it).ok());
    let display = match city {
        Some(_) => Display::Flex,
        None => Display::None,
    };
    if part.display != display {
        part.display = display;
    }
    let has_changed = city.as_ref().is_some_and(|city| city.is_changed());
    if !has_changed && !founding.is_changed() && !files.is_changed() && !cities.is_empty() {
        return;
    }
    for (note, mut content, mut node) in &mut notes {
        let words = match note {
            Note::Problem if founding.has_no_room => "There is no room for a city there.".into(),
            Note::Problem => {
                let missing: Vec<_> = missing(&files).map(|kind| kind.name()).collect();
                match missing.is_empty() {
                    true => String::new(),
                    false => format!("There are no models for these: {}", missing.join(", ")),
                }
            }
            Note::Buildings => city.as_ref().map_or(String::new(), |city| describe(city)),
            Note::Count => match cities.count() {
                0 => "No cities on the map".into(),
                1 => "1 city on the map".into(),
                count => format!("{count} cities on the map"),
            },
        };
        // Otherwise, there would be gaps.
        node.display = match words.is_empty() {
            true => Display::None,
            false => Display::Flex,
        };
        content.set_if_neq(Text(words));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_easy_to_read() {
        assert_eq!(with_commas(100), "100");
        assert_eq!(with_commas(1000), "1,000");
        assert_eq!(with_commas(1_234_567), "1,234,567");
    }
}
