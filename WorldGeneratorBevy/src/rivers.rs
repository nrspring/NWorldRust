//! The lakes and rivers that the user wants, and the ones that are on the map. `ground.rs` keeps
//! them in step.
//!
//! They are made for the ground as the mountains leave it, so new mountains and new continents
//! need new ones. They stay as they are when the user paints land or water.

use std::sync::Arc;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    by_hand::ByHand,
    map::{Elevation, Relief},
    numbers, runs,
    waterways::{Facts, RiverSettings},
};

/// The lakes and rivers the user wants. Any change to this reaches the map by itself. The user
/// makes changes with `EditGround`.
#[derive(Resource, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rivers {
    pub settings: RiverSettings,
    /// Whether there should be any that follow from the settings.
    pub added: bool,
    /// What the user has done by hand, in that order.
    #[serde(default)]
    pub by_hand: Vec<ByHand>,
}

impl Rivers {
    /// Whether there should be any lakes and rivers at all.
    pub fn are_wanted(&self) -> bool {
        self.added || !self.by_hand.is_empty()
    }

    /// The settings to make them with.
    pub fn settings(&self) -> RiverSettings {
        if self.added {
            return self.settings.clone();
        }
        RiverSettings {
            rivers: 0.0,
            lakes: 0,
            ..self.settings.clone()
        }
    }
}

/// The lakes and rivers that are on the map now.
#[derive(Clone, Serialize, Deserialize)]
pub struct Laid {
    settings: RiverSettings,
    /// Older files only have them if they were added.
    #[serde(default = "yes")]
    added: bool,
    #[serde(default)]
    by_hand: Vec<ByHand>,
    pub facts: Facts,
    /// It is small enough to keep some older ones around.
    #[serde(with = "crate::shared")]
    changes: Arc<PackedChanges>,
}

fn yes() -> bool {
    true
}

impl Laid {
    /// `before` is how high the ground was without them.
    pub fn new(
        rivers: &Rivers,
        facts: Facts,
        before: &[Elevation],
        after: &Relief,
        width: u32,
    ) -> Self {
        Self {
            settings: rivers.settings.clone(),
            added: rivers.added,
            by_hand: rivers.by_hand.clone(),
            facts,
            changes: Arc::new(PackedChanges::new(before, after, width as usize)),
        }
    }

    /// Whether they are the ones that the user wants.
    pub fn fits(&self, rivers: &Rivers) -> bool {
        self.settings == rivers.settings
            && self.added == rivers.added
            && self.by_hand == rivers.by_hand
    }

    /// Makes the changes to the ground that they were made for. Fails if that is another one.
    pub fn apply(&self, relief: &mut Relief, size: UVec2) -> Option<()> {
        self.changes.apply(relief, size)
    }
}

/// What lakes and rivers change about a `Relief`, in short. `numbers.rs` explains the texts, and
/// `runs.rs` the list.
#[derive(Serialize, Deserialize)]
struct PackedChanges {
    /// How much higher the ground is now.
    elevations: String,
    fresh: String,
    on_paint: Vec<u32>,
}

impl PackedChanges {
    fn new(before: &[Elevation], after: &Relief, width: usize) -> Self {
        let fresh: Vec<i16> = after.fresh.iter().map(|&it| it.into()).collect();
        Self {
            elevations: numbers::pack_changes(before, &after.elevations, width),
            fresh: numbers::pack(&fresh, width),
            on_paint: runs::pack(after.on_paint.iter().copied()),
        }
    }

    fn apply(&self, relief: &mut Relief, size: UVec2) -> Option<()> {
        let pixels = size.element_product() as usize;
        let width = size.x as usize;
        numbers::apply_changes(&self.elevations, &mut relief.elevations, width)?;
        let fresh = numbers::unpack(&self.fresh, width, pixels)?;
        relief.fresh = fresh
            .into_iter()
            .map(|it| u8::try_from(it).ok())
            .collect::<Option<_>>()?;
        relief.on_paint = runs::unpack(&self.on_paint, pixels)?;
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        by_hand::What,
        ground::GroundWork,
        history::Direction,
        map::{Surface, Terrain, WorldMap},
        testing::{
            Looks, app, create_map, edit_continents, edit_mountains, edit_rivers as edit, looks,
            paint, step,
        },
    };

    const SIZE: UVec2 = UVec2::new(256, 192);

    /// An app with continents and mountains.
    fn app_with_ground() -> App {
        let mut app = app();
        create_map(&mut app, SIZE);
        edit_continents(&mut app, |continents| continents.added = true);
        edit_mountains(&mut app, None, |mountains| mountains.added = true);
        app
    }

    fn has_rivers(looks: &Looks) -> bool {
        looks.0.contains(&Terrain::FreshWater)
    }

    #[test]
    fn rivers_can_be_added_changed_and_undone() {
        let mut app = app_with_ground();
        let dry = looks(&app);
        // Without rivers on the map, sliders are no change to it.
        edit(&mut app, None, |it| it.settings.rivers = 0.6);
        assert!(looks(&app) == dry);

        edit(&mut app, None, |it| it.added = true);
        let first = looks(&app);
        assert!(has_rivers(&first));
        edit(&mut app, Entity::from_raw_u32(1), |it| {
            it.settings.width = 0.9
        });
        let second = looks(&app);
        assert!(second != first);

        step(&mut app, Direction::Undo);
        assert!(looks(&app) == first);
        step(&mut app, Direction::Undo);
        assert!(looks(&app) == dry);
        assert!(!app.world().resource::<Rivers>().added);
        step(&mut app, Direction::Redo);
        step(&mut app, Direction::Redo);
        assert!(looks(&app) == second);

        // The ones that were there before leave nothing behind.
        edit(&mut app, None, |it| it.settings.width = 0.35);
        assert!(looks(&app) == first);
    }

    #[test]
    fn new_ground_gets_new_rivers_and_undoing_brings_back_the_old_ones() {
        let mut app = app_with_ground();
        edit(&mut app, None, |it| it.added = true);
        let first = looks(&app);
        edit_mountains(&mut app, None, |mountains| mountains.settings.seed = 999);
        let second = looks(&app);
        assert!(has_rivers(&second) && second != first);
        edit_continents(&mut app, |continents| continents.settings.seed = 999);
        let third = looks(&app);
        assert!(has_rivers(&third) && third != second);

        for expected in [&second, &first] {
            step(&mut app, Direction::Undo);
            assert!(looks(&app) == *expected);
        }
        for expected in [&second, &third] {
            step(&mut app, Direction::Redo);
            assert!(looks(&app) == *expected);
        }
    }

    #[test]
    fn painted_land_covers_rivers_until_it_is_removed() {
        let mut app = app_with_ground();
        edit(&mut app, None, |it| it.added = true);
        let before = looks(&app);
        let pixels = 0..SIZE.element_product() as usize;
        for surface in [Surface::Land, Surface::Water] {
            paint(&mut app, pixels.clone(), surface);
            assert!(!has_rivers(&looks(&app)));
        }
        paint(&mut app, pixels.clone(), Surface::Generated);
        assert!(looks(&app) == before);

        // New rivers are for all land that is there.
        paint(&mut app, pixels, Surface::Land);
        edit(&mut app, None, |it| it.settings.seed += 1);
        assert!(has_rivers(&looks(&app)));
    }

    #[test]
    fn flat_land_can_have_rivers_too() {
        let mut app = app();
        create_map(&mut app, SIZE);
        // There is no land for them yet.
        edit(&mut app, None, |it| it.added = true);
        assert!(!has_rivers(&looks(&app)));
        edit_continents(&mut app, |continents| continents.added = true);
        assert!(has_rivers(&looks(&app)));

        create_map(&mut app, SIZE);
        assert!(!app.world().resource::<Rivers>().added);
        assert!(!has_rivers(&looks(&app)));
        let work = app.world().resource::<GroundWork>();
        assert!(work.river_facts().is_none());
    }

    #[test]
    fn a_river_by_hand_needs_no_others_and_goes_away_with_the_map() {
        let mut app = app_with_ground();
        let dry = looks(&app);
        let inland = {
            let map = app.world().resource::<WorldMap>();
            let pixels = 0..map.elevations().len();
            pixels.max_by_key(|&index| map.elevations()[index]).unwrap() as u32
        };
        let (x, y) = (inland % SIZE.x, inland / SIZE.x);
        let what = What::Spring;
        edit(&mut app, None, |it| it.by_hand.push(ByHand { x, y, what }));
        let alone = looks(&app);
        assert!(has_rivers(&alone));
        let facts = app.world().resource::<GroundWork>().river_facts().unwrap();
        assert_eq!((facts.rivers, facts.tributaries, facts.lakes), (1, 0, 0));

        // More rivers don't make this one go away, and the user can take each step back.
        edit(&mut app, None, |it| it.added = true);
        let all = looks(&app);
        assert!(all != alone);
        edit(&mut app, None, |it| it.by_hand.clear());
        assert!(looks(&app) != all);
        for expected in [&all, &alone, &dry] {
            step(&mut app, Direction::Undo);
            assert!(looks(&app) == *expected);
        }
        step(&mut app, Direction::Redo);
        assert!(looks(&app) == alone);

        create_map(&mut app, SIZE);
        assert!(app.world().resource::<Rivers>().by_hand.is_empty());
        step(&mut app, Direction::Undo);
        assert!(looks(&app) == alone);
    }
}
