//! Choosing a place on the map with the mouse. A ring on the ground shows where something would be,
//! and a card at the bottom says why it can't be there. `site.rs` has what is special about cities,
//! `placing.rs` what is special about people, and `buildings.rs` what is special about buildings
//! such as mines.

use bevy::prelude::*;
use world_view_bevy::{
    Step as Phase,
    camera::Viewpoint,
    controls::Pointer,
    map::{Deposit, WorldMap},
    mark::{Mark, Marked, Shape},
    widgets::{MUTED, WARNING, text},
};

use crate::{
    army_drop,
    battle::PutAway,
    buildings::{self, Surroundings},
    day::Day,
    destroying::Destroying,
    dragging::Dragging,
    fleet_drop,
    founding::{Founding, Step},
    game::Game,
    ground,
    moves::Travel,
    placing,
    roadblocks::{self, Blocking},
    site,
};

/// The colors of the ring, where something can be and where it can't.
pub const GOOD: [u8; 4] = [126, 200, 134, 255];
const BAD: [u8; 4] = [237, 128, 107, 255];

/// The ring around a place that isn't possible.
const BAD_RING: Ring = Ring {
    reach: 1.2,
    smallest: 7.0,
};

/// How much of the map is in view around something that the player wants to look at, from the upper
/// to the lower edge of the window, in map pixels.
pub const CLOSE: f32 = 18.0;

pub struct AimPlugin;

impl Plugin for AimPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Aim>()
            .add_observer(|_: On<PutAway>, mut mark: ResMut<Mark>| mark.0 = None)
            .configure_sets(
                Update,
                (Aiming::Ask, Aiming::Aim, Aiming::Click, Aiming::Show)
                    .chain()
                    .after(Phase::Navigate)
                    .before(Phase::Draw)
                    .run_if(resource_exists::<Game>)
                    .run_if(resource_exists::<Viewpoint>)
                    .run_if(resource_exists::<WorldMap>),
            )
            .add_systems(
                Update,
                (
                    take_aim.in_set(Aiming::Aim),
                    (show_ring, show_hint).in_set(Aiming::Show),
                ),
            );
    }
}

/// What happens in every frame, in this order.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Aiming {
    /// A card appears that says what to do.
    Ask,
    Aim,
    Click,
    Show,
}

/// Where the next click would put something.
#[derive(Resource, Default, Clone, Debug, PartialEq)]
pub struct Aim {
    /// The map position under the cursor. There is none if the cursor isn't on the map.
    cursor: Option<Vec2>,
    /// Where exactly it would be, or why it can't be there.
    pub place: Option<Result<Vec2, String>>,
    /// The region that the player's country would get with it.
    pub region: Option<u16>,
    /// What else there is to know about that place.
    pub note: Option<String>,
}

impl Aim {
    /// What a step has to do with a place. There may also be a deposit that the player points at.
    fn at(
        step: Step,
        cursor: Vec2,
        deposit: Option<Deposit>,
        map: &WorldMap,
        day: &Day,
        surroundings: &Surroundings,
    ) -> Self {
        let place = match step {
            Step::Site => Some(site::middle_near(map, day, cursor)),
            Step::Place(_) => Some(placing::spot_at(map, day, cursor)),
            Step::DropArmy => Some(army_drop::spot_at(map, cursor)),
            Step::DropFleet => Some(fleet_drop::spot_at(map, day, cursor)),
            Step::Building(kind) => {
                let spot = buildings::spot_at(map, day, surroundings, kind, cursor, deposit);
                Some(spot)
            }
            _ => None,
        };
        let note = match (step, &place) {
            (Step::Building(kind), Some(Ok(place))) => {
                buildings::owner_note(map, day, kind, *place)
            }
            _ => None,
        };
        let region = match &place {
            Some(Ok(middle)) if step == Step::Site => ground::region_at(map, *middle),
            _ => None,
        };
        Self {
            cursor: Some(cursor),
            place,
            region,
            note,
        }
    }
}

/// How far a ring reaches, in map pixels. From far away, it is larger than that, and always reaches
/// at least this far in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    pub reach: f32,
    pub smallest: f32,
}

/// Says what to do, or what is wrong with the place under the cursor. In here, there is what to do.
#[derive(Component)]
pub struct Hint(String);

pub fn spawn_hint(card: &mut ChildSpawnerCommands, what_to_do: String) {
    let below = Node {
        margin: UiRect::top(px(4)),
        ..default()
    };
    card.spawn((
        text(what_to_do.clone(), 14.0, MUTED),
        Hint(what_to_do),
        below,
    ));
}

fn take_aim(
    founding: Res<Founding>,
    game: Res<Game>,
    pointer: Pointer,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    surroundings: Surroundings,
    mut aim: ResMut<Aim>,
) {
    let is_wanted = founding.step.is_some_and(Step::has_aim) && pointer.is_on_map();
    let place = is_wanted.then(|| pointer.place(&viewpoint, &map)).flatten();
    let cursor = place.map(Vec3::xz);
    // This takes a moment, so it only happens when something is different.
    if aim.cursor == cursor && !founding.is_changed() {
        return;
    }
    let deposit = match (founding.step, pointer.position(), place) {
        (Some(Step::Building(kind)), Some(in_window), Some(place)) => {
            surroundings.deposit_at(kind, in_window, place, &viewpoint, &map)
        }
        _ => None,
    };
    aim.set_if_neq(match (founding.step, cursor) {
        (Some(step), Some(cursor)) => {
            Aim::at(step, cursor, deposit, &map, game.day(), &surroundings)
        }
        _ => Aim::default(),
    });
}

fn show_ring(
    founding: Res<Founding>,
    aim: Res<Aim>,
    viewpoint: Res<Viewpoint>,
    map: Res<WorldMap>,
    travel: Res<Travel>,
    (destroying, blocking): (Res<Destroying>, Res<Blocking>),
    dragging: Res<Dragging>,
    mut mark: ResMut<Mark>,
) {
    let ring = |center: Vec2, Ring { reach, smallest }, color| Marked {
        center,
        reach: reach.max(smallest / viewpoint.scale()),
        shape: Shape::Round,
        color: Some(color),
    };
    let good_ring = match founding.step {
        Some(Step::Site) => site::RING,
        Some(Step::Building(kind)) => buildings::ring(kind),
        Some(Step::DropArmy) => army_drop::RING,
        Some(Step::DropFleet) => fleet_drop::RING,
        _ => placing::RING,
    };
    mark.set_if_neq(Mark(match (&aim.place, aim.cursor) {
        (Some(Ok(place)), _) => Some(ring(*place, good_ring, GOOD)),
        (Some(Err(_)), Some(cursor)) if ground::is_on_map(&map, cursor) => {
            Some(ring(cursor, BAD_RING, BAD))
        }
        // What the next click destroys, where it puts a roadblock or takes one away, the building
        // that somebody is dragged onto, or where the next click sends somebody.
        _ => match (destroying.ring(), blocking.spot()) {
            (Some((center, reach)), _) => Some(ring(center, reach, BAD)),
            (_, Some((place, false))) => Some(ring(place, roadblocks::RING, BAD)),
            (_, Some((place, true))) => Some(ring(place, roadblocks::RING, GOOD)),
            _ => match dragging.ring() {
                Some((place, reach, is_good)) => {
                    let color = if is_good { GOOD } else { BAD };
                    Some(ring(place, reach, color))
                }
                None => travel.ring().map(|(goal, reach)| ring(goal, reach, GOOD)),
            },
        },
    }));
}

fn show_hint(aim: Res<Aim>, mut hints: Query<(&Hint, &mut Text, &mut TextColor)>) {
    for (Hint(what_to_do), mut words, mut color) in &mut hints {
        let (content, wanted) = match &aim.place {
            Some(Err(why)) => (why, WARNING),
            _ => (what_to_do, MUTED),
        };
        if words.0 != *content {
            words.0.clone_from(content);
        }
        color.set_if_neq(TextColor(wanted));
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// What it says on the card, and whether the ring has the color for a good place, if there is
    /// one.
    pub fn shown(app: &mut App) -> (String, Option<bool>) {
        let world = app.world_mut();
        let mut hints = world.query_filtered::<&Text, With<Hint>>();
        let hint = hints.single(world).unwrap().0.clone();
        let ring = world.resource::<Mark>().0;
        (hint, ring.map(|it| it.color == Some(GOOD)))
    }
}
