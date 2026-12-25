//! Keeps the trees away from what stands on the map.

use std::collections::HashMap;

use bevy::prelude::*;

use crate::{
    Step,
    map::{Clearing, MapChanged, WorldMap},
};

/// Where changes are this close together, in map pixels, the trees there are drawn anew only once.
const TOGETHER: u32 = 32;

pub struct RoomPlugin;

impl Plugin for RoomPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            make_room
                .after(Step::Navigate)
                .before(Step::Draw)
                .run_if(resource_exists::<WorldMap>),
        );
    }
}

/// The places that something needs for itself. No trees grow there.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct Room(pub Vec<Clearing>);

/// Whatever changes the `Room` that something needs comes before this.
pub(crate) fn make_room(
    mut map: ResMut<WorldMap>,
    rooms: Query<&Room>,
    changed: Query<(), Changed<Room>>,
    mut removed: RemovedComponents<Room>,
    mut changes: MessageWriter<MapChanged>,
) {
    let is_removed = removed.read().count() > 0;
    // There is still a forest everywhere on a map that has just been opened.
    let is_new = map.clearings().is_empty() && rooms.iter().any(|room| !room.0.is_empty());
    if changed.is_empty() && !is_removed && !is_new {
        return;
    }
    let clearings = rooms.iter().flat_map(|room| &room.0).copied();
    let mut areas: HashMap<UVec2, URect> = HashMap::new();
    for area in map.set_clearings(clearings.collect()) {
        let all = areas.entry(area.min / TOGETHER).or_insert(area);
        *all = all.union(area);
    }
    for area in areas.into_values() {
        changes.write(MapChanged { area });
    }
}
