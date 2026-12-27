//! A bar that shows how much of something is done.

use bevy::prelude::*;
use world_view_bevy::widgets::{BRASS, MUTED};

/// Spawns a bar that is as wide as what it is in, and this high, in window pixels. `share` is how
/// much of it is full, from 0 to 1.
pub fn spawn_bar(parent: &mut ChildSpawnerCommands, share: f32, height: f32) {
    let bar = |width: Val| Node {
        width,
        height: px(height),
        flex_shrink: 0.0,
        border_radius: BorderRadius::MAX,
        ..default()
    };
    let rail = BackgroundColor(MUTED.with_alpha(0.25));
    parent
        .spawn((bar(percent(100)), rail, Pickable::IGNORE))
        .with_child((
            bar(percent(100.0 * share)),
            BackgroundColor(BRASS),
            Pickable::IGNORE,
        ));
}
