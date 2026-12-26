//! The frame rate, in a small badge. It is at the bottom of the window, or where the program puts
//! it.

use std::{collections::VecDeque, time::Duration};

use bevy::{
    prelude::*,
    text::{FontFeatureTag, FontFeatures},
    time::Real,
};

use crate::widgets::{GAP, INK, LINE, MUTED, PAPER, text};

/// How often the badge changes. Any faster and the number is hard to read.
const REFRESH: Duration = Duration::from_millis(250);

/// How many past values the graph shows, one per refresh.
const BARS: usize = 20;

/// Height of the graph in window pixels.
const GRAPH_HEIGHT: f32 = 12.0;

/// Shows the badge at the bottom of the window.
pub struct FpsPlugin;

impl Plugin for FpsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FpsBadgePlugin)
            .add_systems(Startup, spawn_floating_badge);
    }
}

/// Only keeps the badge up to date. The program calls `spawn_badge` itself.
pub struct FpsBadgePlugin;

impl Plugin for FpsBadgePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, refresh_badge);
    }
}

#[derive(Component)]
struct Light;

#[derive(Component)]
struct Number;

/// A bar of the graph. The oldest value is at 0.
#[derive(Component)]
struct Bar(usize);

fn spawn_floating_badge(mut commands: Commands) {
    // As wide as the window, to center the badge in it.
    let row = Node {
        position_type: PositionType::Absolute,
        left: px(0),
        right: px(0),
        bottom: px(GAP),
        justify_content: JustifyContent::Center,
        ..default()
    };
    commands
        .spawn((Name::new("FPS"), row, Pickable::IGNORE))
        .with_children(spawn_badge);
}

/// There can only be one.
pub fn spawn_badge(parent: &mut ChildSpawnerCommands) {
    let badge = (
        Node {
            align_items: AlignItems::Center,
            column_gap: px(7),
            padding: UiRect::axes(px(11), px(5)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BackgroundColor(INK),
        BorderColor::all(LINE),
        Pickable::IGNORE,
    );
    let light = (
        Light,
        Node {
            width: px(6),
            height: px(6),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BackgroundColor(MUTED),
    );
    let mut number = text("--", 13.0, PAPER);
    // Digits of equal width keep the number from shaking.
    number.1.font_features = FontFeatures::from([FontFeatureTag::TABULAR_FIGURES]);
    let graph = Node {
        height: px(GRAPH_HEIGHT),
        margin: UiRect::left(px(3)),
        column_gap: px(1),
        align_items: AlignItems::End,
        ..default()
    };

    parent.spawn(badge).with_children(|badge| {
        badge.spawn(light);
        badge.spawn((Number, number));
        badge.spawn(text("FPS", 10.0, MUTED));
        badge.spawn(graph).with_children(|graph| {
            for index in 0..BARS {
                graph.spawn((
                    Bar(index),
                    Node {
                        width: px(2),
                        height: px(1),
                        ..default()
                    },
                    BackgroundColor(MUTED),
                ));
            }
        });
    });
}

fn refresh_badge(
    time: Res<Time<Real>>,
    mut frames: Local<u32>,
    mut elapsed: Local<Duration>,
    mut history: Local<VecDeque<f32>>,
    mut light: Single<&mut BackgroundColor, (With<Light>, Without<Bar>)>,
    mut number: Single<&mut Text, With<Number>>,
    mut bars: Query<(&Bar, &mut Node, &mut BackgroundColor)>,
) {
    *frames += 1;
    *elapsed += time.delta();
    if *elapsed < REFRESH {
        return;
    }
    let fps = *frames as f32 / elapsed.as_secs_f32();
    (*frames, *elapsed) = (0, Duration::ZERO);

    history.push_back(fps);
    if history.len() > BARS {
        history.pop_front();
    }

    number.0 = format!("{fps:.0}");
    light.0 = rating(fps);
    let highest = history.iter().copied().fold(1.0, f32::max);
    // The newest value is always on the right.
    let missing = BARS - history.len();
    for (bar, mut node, mut color) in &mut bars {
        if let Some(fps) = bar.0.checked_sub(missing).map(|index| history[index]) {
            node.height = px((GRAPH_HEIGHT * fps / highest).max(1.0));
            color.0 = rating(fps).with_alpha(0.65);
        }
    }
}

/// Green when motion is smooth, amber when it is noticeably not, and red when it stutters.
fn rating(fps: f32) -> Color {
    if fps >= 50.0 {
        Color::srgb_u8(126, 200, 134)
    } else if fps >= 28.0 {
        Color::srgb_u8(227, 181, 103)
    } else {
        Color::srgb_u8(226, 106, 92)
    }
}
