//! The flags of countries. The small ones hang still, and the large one waves in the wind.

use std::f32::consts::TAU;

use bevy::{prelude::*, time::Real};
use world_view_bevy::widgets::{BRASS, shadow};

use crate::colors::CountryColor;

/// How wide a flag is, in proportion to its height.
const SHAPE: f32 = 1.5;

/// How large the one that waves is, in window pixels. It consists of narrow strips next to each
/// other.
const LARGE: f32 = 80.0;
const STRIP: f32 = 3.0;
const STRIPS: usize = (LARGE * SHAPE / STRIP) as usize;

/// How high its pole is.
const POLE: f32 = 150.0;

/// How high the waves are at the free end, in window pixels, how many there are at a time, and
/// how many go by in a second.
const SWING: f32 = 7.0;
const WAVES: f32 = 1.25;
const PACE: f32 = 0.55;

/// How much brighter and darker the cloth gets because of them.
const SHEEN: f32 = 0.24;

pub struct FlagPlugin;

impl Plugin for FlagPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (wave, color_flags));
    }
}

/// The cloth of a flag, in the color of its country.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Cloth(pub CountryColor);

/// A part of the cloth that waves, with how far it is from the pole. That goes from 0 to 1.
#[derive(Component)]
struct Strip(f32);

/// A small flag without a pole.
pub fn small_flag(color: CountryColor, height: f32) -> impl Bundle {
    (
        Cloth(color),
        Node {
            width: px(height * SHAPE),
            height: px(height),
            flex_shrink: 0.0,
            border_radius: BorderRadius::all(px(1.5)),
            ..default()
        },
        BackgroundGradient::default(),
    )
}

/// The large flag on its pole. The `tag` is for the `Cloth`.
pub fn spawn_large_flag(
    parent: &mut ChildSpawnerCommands,
    color: CountryColor,
    tag: impl Component,
) {
    let place = Node {
        height: px(POLE),
        ..default()
    };
    let pole = Node {
        width: px(5),
        height: percent(100),
        border_radius: BorderRadius::top(px(2)),
        ..default()
    };
    let ball = Node {
        position_type: PositionType::Absolute,
        left: px(-3),
        top: px(-7),
        width: px(11),
        height: px(11),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    let cloth = Node {
        margin: UiRect::top(px(9)),
        width: px(STRIP * STRIPS as f32),
        height: px(LARGE),
        ..default()
    };
    let round = |light: f32, dark: f32| {
        let shades = [BRASS.darker(dark), BRASS.lighter(light), BRASS.darker(dark)];
        BackgroundGradient::from(LinearGradient::to_right(shades.map(ColorStop::auto).into()))
    };
    parent.spawn(place).with_children(|place| {
        place
            .spawn((pole, round(0.05, 0.25)))
            .with_child((ball, round(0.12, 0.12), shadow()));
        place
            .spawn((tag, Cloth(color), cloth))
            .with_children(|cloth| {
                for number in 0..STRIPS {
                    cloth.spawn((
                        Strip((number as f32 + 0.5) / STRIPS as f32),
                        Node {
                            position_type: PositionType::Absolute,
                            left: px(STRIP * number as f32),
                            width: px(STRIP),
                            height: percent(100),
                            ..default()
                        },
                        BackgroundColor(Color::NONE),
                    ));
                }
            });
    });
}

/// A color in some light. It is as it is at 0.
fn lit(color: CountryColor, light: f32) -> Color {
    let other = if light > 0.0 {
        Color::WHITE
    } else {
        Color::BLACK
    };
    Color::from(color).mix(&other, light.abs())
}

/// The folds of a flag that hangs still.
fn folds(color: CountryColor) -> BackgroundGradient {
    let folds = [0.0, 0.16, -0.08, 0.04];
    let stops = folds.map(|light| ColorStop::auto(lit(color, light)));
    LinearGradient::to_right(stops.into()).into()
}

fn color_flags(mut flags: Query<(&Cloth, &mut BackgroundGradient), Changed<Cloth>>) {
    for (cloth, mut gradient) in &mut flags {
        *gradient = folds(cloth.0);
    }
}

fn wave(
    time: Res<Time<Real>>,
    cloths: Query<(&Cloth, &Children)>,
    mut strips: Query<(&Strip, &mut UiTransform, &mut BackgroundColor)>,
) {
    let turn = time.elapsed_secs() * PACE;
    for (cloth, children) in &cloths {
        for child in children {
            let Ok((strip, mut transform, mut color)) = strips.get_mut(*child) else {
                continue;
            };
            // It is fixed to the pole at one end, and sags a bit at the other.
            let free = strip.0.sqrt();
            let phase = TAU * (WAVES * strip.0 - turn);
            let height = SWING * strip.0 * phase.sin() + 3.0 * strip.0 * strip.0;
            transform.translation = Val2::px(0.0, height);
            // The light comes from the upper left.
            color.0 = lit(cloth.0, SHEEN * free * -phase.cos() + 0.03);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_have_the_color_of_their_country() {
        let mut app = App::new();
        app.init_resource::<Time<Real>>().add_plugins(FlagPlugin);
        let [red, blue] = [0, 5].map(CountryColor::numbered);
        let flag = app.world_mut().spawn(small_flag(red, 10.0)).id();
        app.update();
        let gradient = |app: &App| app.world().get::<BackgroundGradient>(flag).cloned();
        assert_eq!(gradient(&app), Some(folds(red)));
        app.world_mut().entity_mut(flag).insert(Cloth(blue));
        app.update();
        assert_eq!(gradient(&app), Some(folds(blue)));
        assert_eq!(lit(blue, 0.0).to_srgba(), Color::from(blue).to_srgba());
    }
}
