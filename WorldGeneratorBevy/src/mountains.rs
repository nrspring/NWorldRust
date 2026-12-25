//! The mountains and hills that the user wants, and the ones that are on the map. `ground.rs`
//! keeps them in step.
//!
//! They are made for the land as it is at that moment, including what is painted. Painting land
//! doesn't change them, because it would move mountains that have nothing to do with it. New
//! continents need new ones, though.

use std::sync::Arc;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    landscape::{Facts, MountainSettings},
    map::{Elevation, Landform, Relief},
    molding::Style,
    numbers, runs,
};

/// The mountains the user wants. Any change to this reaches the map by itself. The user makes
/// changes with `EditGround`.
#[derive(Resource, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mountains {
    pub settings: MountainSettings,
    /// Whether there should be mountains and hills at all, except for those that are painted.
    pub added: bool,
}

/// The mountains that are on the map now.
#[derive(Clone, Serialize, Deserialize)]
pub struct Raised {
    pub settings: MountainSettings,
    pub facts: Facts,
    /// What the map has in full. It is small enough to keep some older ones around.
    #[serde(with = "crate::shared")]
    relief: Arc<PackedRelief>,
}

impl Raised {
    pub fn new(settings: MountainSettings, facts: Facts, relief: &Relief, width: u32) -> Self {
        Self {
            settings,
            facts,
            relief: Arc::new(PackedRelief::new(relief, width)),
        }
    }

    /// Fails if this belongs to a map of another size.
    pub fn relief(&self, size: UVec2) -> Option<Relief> {
        self.relief.unpack(size)
    }
}

/// A `Relief` in short.
#[derive(Serialize, Deserialize)]
struct PackedRelief {
    /// `numbers.rs` explains this, and `runs.rs` the others.
    elevations: String,
    hills: Vec<u32>,
    mountains: Vec<u32>,
}

impl PackedRelief {
    fn new(relief: &Relief, width: u32) -> Self {
        let pixels_with = |wanted| {
            let landforms = relief.landforms.iter();
            runs::pack(landforms.map(|&landform| landform == wanted))
        };
        Self {
            elevations: numbers::pack(&relief.elevations, width as usize),
            hills: pixels_with(Landform::Hills),
            mountains: pixels_with(Landform::Mountains),
        }
    }

    fn unpack(&self, size: UVec2) -> Option<Relief> {
        let pixels = size.element_product() as usize;
        let hills = runs::unpack(&self.hills, pixels)?;
        let mountains = runs::unpack(&self.mountains, pixels)?;
        let landforms = hills.iter().zip(&mountains).map(|pixel| match pixel {
            (_, true) => Landform::Mountains,
            (true, _) => Landform::Hills,
            _ => Landform::Lowland,
        });
        Some(Relief {
            elevations: numbers::unpack(&self.elevations, size.x as usize, pixels)?,
            landforms: landforms.collect(),
            ..Relief::flat(pixels)
        })
    }
}

/// How the lowlands, hills, mountains and passes that the user has painted change the ground.
/// The paint itself is on the map.
#[derive(Clone, Serialize, Deserialize)]
pub struct Molded {
    pub style: Style,
    /// What all land is like with them.
    pub facts: Facts,
    /// How much higher the ground is now, as in `numbers.rs`.
    #[serde(with = "crate::shared")]
    elevations: Arc<String>,
}

impl Molded {
    pub fn new(
        style: Style,
        facts: Facts,
        before: &[Elevation],
        after: &[Elevation],
        width: u32,
    ) -> Self {
        Self {
            style,
            facts,
            elevations: Arc::new(numbers::pack_changes(before, after, width as usize)),
        }
    }

    /// Makes the changes to the relief of the mountains. Fails if that is another one.
    pub fn apply(&self, relief: &mut Relief, size: UVec2) -> Option<()> {
        numbers::apply_changes(&self.elevations, &mut relief.elevations, size.x as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ground::GroundWork,
        history::Direction,
        map::{Surface, Terrain},
        testing::{
            app, create_map, edit_continents, edit_mountains as edit, looks, paint, step, terrain,
        },
    };

    const SIZE: UVec2 = UVec2::new(256, 192);

    fn app_with_continents() -> App {
        let mut app = app();
        create_map(&mut app, SIZE);
        edit_continents(&mut app, |continents| continents.added = true);
        app
    }

    #[test]
    fn mountains_can_be_added_changed_and_undone() {
        let mut app = app_with_continents();
        let flat = terrain(&app);
        assert!(!flat.contains(&Terrain::Mountains));
        // Without mountains on the map, sliders are no change to it.
        edit(&mut app, None, |it| it.settings.mountains = 0.2);
        assert_eq!(terrain(&app), flat);

        edit(&mut app, None, |it| it.added = true);
        let first = looks(&app);
        assert!(first.0.contains(&Terrain::Mountains) && first.0.contains(&Terrain::Hills));
        // Dragging a slider is one change.
        let slider = Entity::from_raw_u32(1);
        let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        buttons.press(MouseButton::Left);
        edit(&mut app, slider, |it| it.settings.mountains = 0.1);
        edit(&mut app, slider, |it| it.settings.mountains = 0.0);
        let second = looks(&app);
        assert!(!second.0.contains(&Terrain::Mountains));

        step(&mut app, Direction::Undo);
        assert!(looks(&app) == first);
        step(&mut app, Direction::Undo);
        assert_eq!(terrain(&app), flat);
        assert!(!app.world().resource::<Mountains>().added);
        step(&mut app, Direction::Redo);
        step(&mut app, Direction::Redo);
        assert!(looks(&app) == second);
    }

    #[test]
    fn new_continents_get_new_mountains_and_undoing_brings_back_both() {
        let mut app = app_with_continents();
        edit(&mut app, None, |it| it.added = true);
        let first = looks(&app);
        edit_continents(&mut app, |continents| continents.settings.seed = 999);
        let second = looks(&app);
        assert!(second.0.contains(&Terrain::Mountains) && second != first);

        step(&mut app, Direction::Undo);
        assert!(looks(&app) == first);
        step(&mut app, Direction::Redo);
        assert!(looks(&app) == second);
    }

    #[test]
    fn painting_leaves_the_mountains_where_they_are() {
        let mut app = app_with_continents();
        edit(&mut app, None, |it| it.added = true);
        let before = looks(&app);
        let pixels = 0..SIZE.element_product() as usize;
        paint(&mut app, pixels.clone(), Surface::Water);
        assert!(!terrain(&app).contains(&Terrain::Mountains));
        paint(&mut app, pixels.clone(), Surface::Land);
        let painted = terrain(&app);
        for (index, terrain) in painted.iter().enumerate() {
            // New land is low and flat.
            let expected = match before.0[index] {
                it if it.is_land() => it,
                _ => Terrain::Lowland,
            };
            assert_eq!(*terrain, expected);
        }
        paint(&mut app, pixels, Surface::Generated);
        assert!(looks(&app) == before);

        // From now on, they are for all land.
        paint(&mut app, 0..5000, Surface::Land);
        edit(&mut app, None, |it| it.settings.hills = 0.8);
        assert!(terrain(&app)[..5000].contains(&Terrain::Hills));
    }

    #[test]
    fn a_new_map_is_flat_and_keeps_the_settings() {
        let mut app = app_with_continents();
        edit(&mut app, None, |it| {
            it.settings.passes = 7;
            it.added = true;
        });
        create_map(&mut app, UVec2::splat(100));
        let work = app.world().resource::<GroundWork>();
        assert!(work.land_facts().is_none());
        let mountains = app.world().resource::<Mountains>();
        assert_eq!((mountains.added, mountains.settings.passes), (false, 7));
        step(&mut app, Direction::Undo);
        assert!(terrain(&app).contains(&Terrain::Mountains));
    }
}
