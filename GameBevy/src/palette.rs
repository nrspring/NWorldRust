//! The colors that a country can have, as a row of round buttons. A click chooses one of them.

use bevy::{
    input_focus::{InputFocus, InputFocusVisible, tab_navigation::TabIndex},
    picking::hover::Hovered,
    prelude::*,
    ui_widgets::{Activate, Button},
};
use world_view_bevy::widgets::{MUTED, PAPER, focus_ring, text};

use crate::{cards::column, colors::CountryColor};

pub struct PalettePlugin;

impl Plugin for PalettePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, show_chosen);
    }
}

/// The row, with the color that is chosen. Whoever has one follows when that changes.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Palette(pub CountryColor);

/// A button that chooses a color.
#[derive(Component)]
struct Swatch(CountryColor);

/// Adds the row with a label above it. The `tag` says what it is for.
pub fn spawn_palette(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    chosen: CountryColor,
    tag: impl Bundle,
) {
    parent.spawn(column(6.0)).with_children(|around| {
        around.spawn(text(label, 12.0, MUTED));
        // The first one is in line with everything else, and not the ring around it.
        let row = Node {
            margin: UiRect::left(px(-6)),
            ..default()
        };
        let mut row = around.spawn((Palette(chosen), row, tag));
        row.with_children(|colors| {
            for color in CountryColor::ALL {
                spawn_swatch(colors, color);
            }
        });
    });
}

fn spawn_swatch(colors: &mut ChildSpawnerCommands, color: CountryColor) {
    let around = Node {
        width: px(34),
        height: px(34),
        padding: UiRect::all(px(4)),
        border: UiRect::all(px(2)),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    let dot = Node {
        width: percent(100),
        height: percent(100),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    colors
        .spawn((
            Swatch(color),
            Button,
            Hovered::default(),
            TabIndex(0),
            around,
            BorderColor::all(Color::NONE),
            focus_ring(),
        ))
        .with_child((
            dot,
            BackgroundColor(color.into()),
            BorderColor::all(Color::WHITE.with_alpha(0.2)),
            Pickable::IGNORE,
        ))
        .observe(choose);
}

fn choose(
    activate: On<Activate>,
    swatches: Query<(&Swatch, &ChildOf)>,
    mut palettes: Query<&mut Palette>,
    is_visible: Res<InputFocusVisible>,
    mut focus: ResMut<InputFocus>,
) {
    if let Ok((Swatch(color), row)) = swatches.get(activate.event_target())
        && let Ok(mut palette) = palettes.get_mut(row.parent())
    {
        palette.set_if_neq(Palette(*color));
    }
    // After a click, the keyboard is for what it was for before.
    if !is_visible.0 {
        focus.clear();
    }
}

/// There is a ring around the one that is chosen.
fn show_chosen(
    palettes: Query<&Palette>,
    mut swatches: Query<(&Swatch, &ChildOf, &Hovered, &mut BorderColor)>,
) {
    for (swatch, row, is_hovered, mut border) in &mut swatches {
        let is_chosen = palettes.get(row.parent()).is_ok_and(|it| it.0 == swatch.0);
        let color = if is_chosen {
            PAPER
        } else if is_hovered.get() {
            MUTED.with_alpha(0.5)
        } else {
            Color::NONE
        };
        border.set_if_neq(BorderColor::all(color));
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Clicks on a color. There has to be a single palette.
    pub fn click_color(app: &mut App, color: CountryColor) {
        let world = app.world_mut();
        let mut swatches = world.query::<(Entity, &Swatch)>();
        let found = swatches.iter(world).filter(|(_, it)| it.0 == color);
        let [entity] = found.map(|it| it.0).collect::<Vec<_>>()[..] else {
            panic!("there is another number of them");
        };
        world.trigger(Activate { entity });
        app.update();
        app.update();
    }

    #[test]
    fn a_click_chooses_a_color() {
        let [first, second] = [0, 1].map(CountryColor::numbered);
        let mut app = App::new();
        app.init_resource::<InputFocus>()
            .init_resource::<InputFocusVisible>()
            .add_plugins(PalettePlugin)
            .add_systems(Startup, move |mut commands: Commands| {
                commands
                    .spawn_empty()
                    .with_children(|parent| spawn_palette(parent, "Color", first, ()));
            });
        app.update();
        let state = |app: &mut App| {
            let world = app.world_mut();
            let mut swatches = world.query::<(&Swatch, &BorderColor)>();
            let ring = BorderColor::all(PAPER);
            let lit = swatches.iter(world).filter(|(_, it)| **it == ring);
            let lit: Vec<_> = lit.map(|(it, _)| it.0).collect();
            let palette = world.query::<&Palette>().single(world).unwrap();
            assert_eq!(lit, [palette.0]);
            palette.0
        };
        assert_eq!(state(&mut app), first);
        click_color(&mut app, second);
        assert_eq!(state(&mut app), second);
    }
}
