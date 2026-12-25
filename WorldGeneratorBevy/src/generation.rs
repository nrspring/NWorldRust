//! Keeps the land on the map in step with the continent settings.
//!
//! The work happens in the background, so the window stays responsive on large maps.

use std::time::{Duration, Instant};

use bevy::{
    ecs::system::SystemParam,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};

use serde::{Deserialize, Serialize};

use crate::{
    continents::{ContinentSettings, Land, generate},
    history::{Change, History},
    map::{MapChanged, Relief, WorldMap},
    mountains::{MountainWork, Raised},
    rivers::{Laid, RiverWork, relief_of},
    runs,
    water::update_depths,
};

/// Work that takes longer than this is worth telling the user about.
const NOTICEABLE: Duration = Duration::from_millis(300);

pub struct GenerationPlugin;

impl Plugin for GenerationPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Continents>()
            .init_resource::<Work>()
            .add_systems(
                Update,
                grow_continents
                    .before(update_depths)
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

/// The continents the user wants. Any change to this reaches the map by itself. The user makes
/// changes with `EditContinents`.
#[derive(Resource, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Continents {
    pub settings: ContinentSettings,
    /// Whether there should be continents at all.
    pub added: bool,
}

/// What came of the continents, compared to what was asked for.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Facts {
    /// The share of the map that the continents cover.
    pub land: f32,
    pub islands: usize,
}

/// The continents that are on the map now.
#[derive(Clone, Serialize, Deserialize)]
pub struct Grown {
    settings: ContinentSettings,
    facts: Facts,
}

impl Grown {
    pub fn seed(&self) -> u32 {
        self.settings.seed
    }

    pub fn settings(&self) -> &ContinentSettings {
        &self.settings
    }
}

#[derive(Resource, Default)]
pub struct Work {
    running: Option<Job>,
    finished: Option<Grown>,
}

struct Job {
    settings: ContinentSettings,
    started: Instant,
    task: Task<Land>,
}

impl Work {
    pub fn is_slow(&self) -> bool {
        self.running
            .as_ref()
            .is_some_and(|job| job.started.elapsed() > NOTICEABLE)
    }

    pub fn facts(&self) -> Option<Facts> {
        self.finished.as_ref().map(|grown| grown.facts)
    }

    #[cfg(test)]
    pub fn is_done(&self) -> bool {
        self.running.is_none()
    }

    /// Whether the map doesn't have the continents yet that the user wants.
    pub fn is_behind(&self, continents: &Continents) -> bool {
        let finished = self.finished.as_ref();
        let up_to_date = finished.is_some_and(|grown| grown.settings == continents.settings);
        continents.added && !up_to_date
    }

    pub fn grown(&self) -> Option<&Grown> {
        self.finished.as_ref()
    }

    /// Carries on with a map that already has continents, instead of growing them again. A
    /// running job is canceled.
    pub fn resume(&mut self, grown: Option<Grown>) {
        *self = Self {
            running: None,
            finished: grown,
        };
    }
}

/// Changes the continents in a way that can be undone.
#[derive(SystemParam)]
pub struct EditContinents<'w> {
    continents: ResMut<'w, Continents>,
    work: Res<'w, Work>,
    mountains: Res<'w, MountainWork>,
    rivers: Res<'w, RiverWork>,
    map: Option<Res<'w, WorldMap>>,
    history: ResMut<'w, History>,
    buttons: Res<'w, ButtonInput<MouseButton>>,
}

impl EditContinents<'_> {
    /// `control` is the slider or field that the change was made with. Something that is
    /// done with one click doesn't have any.
    pub fn apply(&mut self, control: Option<Entity>, change: impl FnOnce(&mut Continents)) {
        let mut wanted = self.continents.clone();
        change(&mut wanted);
        if wanted == *self.continents {
            return;
        }
        // Settings don't do anything to the map as long as there are no continents.
        if let Some(map) = &self.map
            && (self.continents.added || wanted.added)
        {
            let past = || {
                Change::Continents(PastContinents::new(
                    map,
                    &self.continents,
                    &self.work,
                    &self.mountains,
                    &self.rivers,
                ))
            };
            match control {
                Some(control) => {
                    let held = self.buttons.pressed(MouseButton::Left);
                    self.history.record_adjustment(control, held, past);
                }
                None => self.history.record(past()),
            }
        }
        *self.continents = wanted;
    }
}

/// The continents as they were at some point, with the land that was on the map and everything
/// on it.
pub struct PastContinents {
    continents: Continents,
    grown: Option<Grown>,
    land: Vec<u32>,
    raised: Option<Raised>,
    laid: Option<Laid>,
}

impl PastContinents {
    fn new(
        map: &WorldMap,
        continents: &Continents,
        work: &Work,
        mountains: &MountainWork,
        rivers: &RiverWork,
    ) -> Self {
        Self {
            continents: continents.clone(),
            grown: work.finished.clone(),
            land: runs::pack(map.generated().iter().copied()),
            raised: mountains.raised().cloned(),
            laid: rivers.laid().cloned(),
        }
    }

    /// Makes them the continents of the map again, and returns the ones that were there.
    pub fn bring_back(self, world: &mut World) -> Self {
        let map = world.resource::<WorldMap>();
        let latest = Self::new(
            map,
            world.resource::<Continents>(),
            world.resource::<Work>(),
            world.resource::<MountainWork>(),
            world.resource::<RiverWork>(),
        );
        let same_map = "changes are undone on the map that they were made on";
        let land = runs::unpack(&self.land, map.generated().len()).expect(same_map);
        let size = map.area().size();
        let relief = relief_of(self.raised.as_ref(), self.laid.as_ref(), size).expect(same_map);

        let mut map = world.resource_mut::<WorldMap>();
        map.set_land(land, relief);
        let area = map.area();
        world.write_message(MapChanged { area });
        world.insert_resource(self.continents);
        world.resource_mut::<Work>().resume(self.grown);
        world.resource_mut::<MountainWork>().resume(self.raised);
        world.resource_mut::<RiverWork>().resume(self.laid);
        latest
    }
}

/// Runs one job at a time. Changes made in the meantime are picked up by the next one.
pub fn grow_continents(
    continents: Res<Continents>,
    mut work: ResMut<Work>,
    mut mountains: ResMut<MountainWork>,
    mut rivers: ResMut<RiverWork>,
    mut map: ResMut<WorldMap>,
    mut changes: MessageWriter<MapChanged>,
) {
    if let Some(mut job) = work.running.take() {
        match check_ready(&mut job.task) {
            Some(land) => {
                // The old mountains and rivers don't fit on the new land.
                mountains.resume(None);
                rivers.resume(None);
                let relief = Relief::flat(land.pixels.len());
                map.set_land(land.pixels, relief);
                changes.write(MapChanged { area: map.area() });
                let facts = Facts {
                    land: land.share,
                    islands: land.islands,
                };
                work.finished = Some(Grown {
                    settings: job.settings,
                    facts,
                });
            }
            None => work.running = Some(job),
        }
    }

    if work.is_behind(&continents) && work.running.is_none() {
        let settings = continents.settings.clone();
        let (width, height) = (map.width(), map.height());
        work.running = Some(Job {
            settings: settings.clone(),
            started: Instant::now(),
            task: AsyncComputeTaskPool::get()
                .spawn(async move { generate(&settings, width, height) }),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        map::Terrain,
        testing::{app, create_map, settle, terrain},
    };

    const SIZE: UVec2 = UVec2::new(96, 64);

    #[test]
    fn land_appears_when_added_and_follows_the_settings() {
        let mut app = app();
        create_map(&mut app, SIZE);
        assert!(!terrain(&app).contains(&Terrain::Lowland));

        app.world_mut().resource_mut::<Continents>().added = true;
        settle(&mut app);
        let first = terrain(&app);
        assert!(first.contains(&Terrain::Lowland));

        app.world_mut().resource_mut::<Continents>().settings.seed += 1;
        settle(&mut app);
        assert_ne!(terrain(&app), first);
    }

    #[test]
    fn a_new_map_has_no_continents() {
        let mut app = app();
        create_map(&mut app, SIZE);
        app.world_mut().resource_mut::<Continents>().added = true;
        // Still working when the map is replaced.
        app.update();
        create_map(&mut app, SIZE);

        assert!(!terrain(&app).contains(&Terrain::Lowland));
        assert!(app.world().resource::<Work>().facts().is_none());
    }
}
