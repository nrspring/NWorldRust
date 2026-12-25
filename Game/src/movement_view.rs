//! Showing where the militia that was clicked can go: every cell of ground it can still get to is tinted over the map,
//! green where it would have most of its movement points left and amber where it would have the least, and a panel says
//! what it is and how many points it has. This is the game's own drawing, and not part of drawing the map.

use macroquad::models::{draw_mesh, Mesh};
use macroquad::prelude::*;
use nworld_map::world::World;

use crate::calendar::Date;
use crate::day::DaySave;
use crate::failure::Thing;
use crate::ids::{Guid, MilitiaId, PersonId, ShipId};
use crate::movement::{self, Network, Reach};
use crate::movement_mesh;
use crate::path::{Kind, PathPiece};
use crate::path_view::PathRenderer;

/// What the overlay was made for, to know when to make it again.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    id: Guid,
    at: (u32, u32),
    points: u32,
    date: Date,
    /// How many paths, roads, bridges, links and failures there were, which is what changes where it can go.
    counts: [usize; 6],
}

/// The overlay for the militia that is selected, made again when it, or the ground it goes over, changes.
#[derive(Default)]
pub struct MovementView {
    key: Option<Key>,
    reach: Option<Reach>,
    meshes: Vec<Mesh>,
}

impl MovementView {
    /// Makes sure the overlay is for `selected`, which is nothing at all if it is `None` or not in `day`. The renderers
    /// must have drawn the paths and roads of `day`, which is where they are found.
    pub fn update(&mut self, world: &World, day: &DaySave, paths: &PathRenderer, roads: &PathRenderer, selected: Option<MilitiaId>) {
        let Some(militia) = selected.and_then(|id| day.militia(id)) else {
            *self = Self::default();
            return;
        };
        self.update_on_land(world, day, paths, roads, (militia.id.into(), vec2(militia.x, militia.z), day.marching_points(militia.id)));
    }

    /// Makes sure the overlay is for the person `selected`, which is nothing at all if it is `None`, or not in `day`, or not on the map. A
    /// person goes where a militia goes.
    pub fn update_person(&mut self, world: &World, day: &DaySave, paths: &PathRenderer, roads: &PathRenderer, selected: Option<PersonId>) {
        let Some(person) = selected.and_then(|id| day.person(id)).filter(|p| p.at.is_some()) else {
            *self = Self::default();
            return;
        };
        let at = person.position().unwrap_or_default();
        self.update_on_land(world, day, paths, roads, (person.id.into(), at, person.points));
    }

    /// Makes the overlay for the unit with this id, standing at this place with this many movement points, who walks over land.
    fn update_on_land(&mut self, world: &World, day: &DaySave, paths: &PathRenderer, roads: &PathRenderer, (id, at, points): (Guid, Vec2, u32)) {
        let counts = [day.paths.len(), day.roads.len(), day.bridges.len(), day.bridge_links.len() + day.road_links.len(), day.failed.len(), 0];
        let key = Key { id, at: (at.x.to_bits(), at.y.to_bits()), points, date: day.date, counts };
        if self.key.as_ref() == Some(&key) {
            return;
        }
        let reach = movement::reach(world, &network_of(day, paths, roads), at, points as f32);
        self.meshes = movement_mesh::build(world, &reach);
        self.reach = Some(reach);
        self.key = Some(key);
    }

    /// Makes sure the overlay is for the ship `selected`, which is nothing at all if it is `None` or not in `day`. A ship can get to the
    /// water its size sails, and nowhere else, so the paths and roads are nothing to it.
    pub fn update_ship(&mut self, world: &World, day: &DaySave, selected: Option<ShipId>) {
        let Some(ship) = selected.and_then(|id| day.ship(id)) else {
            *self = Self::default();
            return;
        };
        let key = Key { id: ship.id.into(), at: (ship.x.to_bits(), ship.z.to_bits()), points: ship.points, date: day.date, counts: [0; 6] };
        if self.key.as_ref() == Some(&key) {
            return;
        }
        let kind = ship.kind;
        let reach = movement::reach_by_water(world, &|water| kind.can_sail(water), kind.water_cost(), vec2(ship.x, ship.z), ship.points as f32);
        self.meshes = movement_mesh::build(world, &reach);
        self.reach = Some(reach);
        self.key = Some(key);
    }

    /// Where the selected militia or ship can get to, if one is selected.
    pub fn reach(&self) -> Option<&Reach> {
        self.reach.as_ref()
    }

    /// Draws the overlay, as seen by the camera that is set, which should be after everything else on the map.
    pub fn draw(&self) {
        for mesh in &self.meshes {
            draw_mesh(mesh);
        }
    }
}

/// The paths, roads and bridges of `day` that stand, along the lines the renderers have drawn them on.
pub(crate) fn network_of(day: &DaySave, paths: &PathRenderer, roads: &PathRenderer) -> Network {
    let lines = |kind: Kind, renderer: &PathRenderer| -> Vec<Vec<Vec2>> {
        let pieces = day.segments(kind).iter().map(|s| PathPiece::Segment(*s)).chain(day.links(kind).iter().map(|l| PathPiece::Link(*l)));
        pieces.filter(|piece| !day.is_failed(Thing::of(kind, *piece))).flat_map(|piece| renderer.route_of(piece).to_vec()).collect()
    };
    Network {
        paths: lines(Kind::Path, paths),
        roads: lines(Kind::Road, roads),
        bridges: day.bridges.iter().filter(|b| !day.is_failed(Thing::Bridge(b.id))).map(|b| (b.first.into(), b.second.into())).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_shown_until_a_militia_is_selected() {
        let view = MovementView::default();
        assert!(view.reach().is_none() && view.meshes.is_empty());
    }
}
