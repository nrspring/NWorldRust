//! Keeps the lakes and rivers on the map in step with the settings for them.
//!
//! They are made for the ground as the mountains leave it, so new mountains and new continents
//! need new ones. Like mountains, they stay as they are when the user paints.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use bevy::{
    ecs::system::SystemParam,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use serde::{Deserialize, Serialize};

use crate::{
    continents::ContinentSettings,
    generation::{Continents, Grown, Work},
    history::{Change, History},
    landscape::{MountainSettings, Progress},
    map::{Elevation, MapChanged, Relief, Surface, WorldMap},
    mountains::{self, MountainWork, Mountains, Raised, raise_mountains},
    numbers, runs,
    water::update_depths,
    waterways::{Facts, RiverSettings, generate},
};

/// Work that takes longer than this is worth telling the user about.
const NOTICEABLE: Duration = Duration::from_millis(300);

pub struct RiversPlugin;

impl Plugin for RiversPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Rivers>()
            .init_resource::<RiverWork>()
            .add_systems(
                Update,
                lay_rivers
                    .after(raise_mountains)
                    .before(update_depths)
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

/// The lakes and rivers the user wants. Any change to this reaches the map by itself. The user
/// makes changes with `EditRivers`.
#[derive(Resource, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rivers {
    pub settings: RiverSettings,
    /// Whether there should be lakes and rivers at all.
    pub added: bool,
}

/// The lakes and rivers that are on the map now.
#[derive(Clone, Serialize, Deserialize)]
pub struct Laid {
    settings: RiverSettings,
    /// What they were made for, as far as that was there.
    continents: Option<ContinentSettings>,
    mountains: Option<MountainSettings>,
    facts: Facts,
    /// It is small enough to keep some older ones around.
    #[serde(with = "shared")]
    changes: Arc<PackedChanges>,
}

/// Reads and writes something shared as if it weren't.
mod shared {
    use std::sync::Arc;

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<T: Serialize, S: Serializer>(
        value: &Arc<T>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value.as_ref().serialize(serializer)
    }

    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Arc<T>, D::Error> {
        T::deserialize(deserializer).map(Arc::new)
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
    fn new(before: &[Elevation], after: &Relief, width: u32) -> Self {
        let pairs = before.iter().zip(&after.elevations);
        let changes: Vec<i16> = pairs.map(|(before, after)| after - before).collect();
        let fresh: Vec<i16> = after.fresh.iter().map(|&it| it.into()).collect();
        Self {
            elevations: numbers::pack(&changes, width as usize),
            fresh: numbers::pack(&fresh, width as usize),
            on_paint: runs::pack(after.on_paint.iter().copied()),
        }
    }

    /// Makes the changes to a relief. Fails if they belong to another one.
    fn apply(&self, mut relief: Relief, size: UVec2) -> Option<Relief> {
        let pixels = size.element_product() as usize;
        let changes = numbers::unpack(&self.elevations, size.x as usize, pixels)?;
        for (elevation, change) in relief.elevations.iter_mut().zip(changes) {
            *elevation = elevation.checked_add(change)?;
        }
        let fresh = numbers::unpack(&self.fresh, size.x as usize, pixels)?;
        relief.fresh = fresh
            .into_iter()
            .map(|it| u8::try_from(it).ok())
            .collect::<Option<_>>()?;
        relief.on_paint = runs::unpack(&self.on_paint, pixels)?;
        Some(relief)
    }
}

/// The relief of a map where these mountains, lakes and rivers are. All of them can be missing.
/// Fails if they don't belong to a map of this size.
pub fn relief_of(raised: Option<&Raised>, laid: Option<&Laid>, size: UVec2) -> Option<Relief> {
    let relief = mountains::relief_of(raised, size)?;
    match laid {
        Some(laid) => laid.changes.apply(relief, size),
        None => Some(relief),
    }
}

#[derive(Resource, Default)]
pub struct RiverWork {
    running: Option<Job>,
    finished: Option<Laid>,
}

struct Job {
    settings: RiverSettings,
    continents: Option<ContinentSettings>,
    mountains: Option<MountainSettings>,
    started: Instant,
    progress: Arc<Progress>,
    task: Task<Option<Product>>,
}

struct Product {
    relief: Relief,
    packed: PackedChanges,
    facts: Facts,
}

impl RiverWork {
    /// How far the work is, from 0 to 1. Only says something if it takes a while.
    pub fn progress(&self) -> Option<f32> {
        let job = self.running.as_ref();
        job.filter(|job| job.started.elapsed() > NOTICEABLE)
            .map(|job| job.progress.share())
    }

    pub fn facts(&self) -> Option<Facts> {
        self.finished.as_ref().map(|laid| laid.facts)
    }

    #[cfg(test)]
    pub fn is_done(&self) -> bool {
        self.running.is_none()
    }

    pub fn laid(&self) -> Option<&Laid> {
        self.finished.as_ref()
    }

    /// Carries on with a map that has certain lakes and rivers already. A running job is
    /// canceled.
    pub fn resume(&mut self, laid: Option<Laid>) {
        if let Some(job) = &self.running {
            job.progress.cancel();
        }
        *self = Self {
            running: None,
            finished: laid,
        };
    }
}

/// Changes the lakes and rivers in a way that can be undone.
#[derive(SystemParam)]
pub struct EditRivers<'w> {
    rivers: ResMut<'w, Rivers>,
    work: Res<'w, RiverWork>,
    map: Option<Res<'w, WorldMap>>,
    history: ResMut<'w, History>,
    buttons: Res<'w, ButtonInput<MouseButton>>,
}

impl EditRivers<'_> {
    /// `control` is the slider that the change was made with. Something that is done with one
    /// click doesn't have any.
    pub fn apply(&mut self, control: Option<Entity>, change: impl FnOnce(&mut Rivers)) {
        let mut wanted = self.rivers.clone();
        change(&mut wanted);
        if wanted == *self.rivers {
            return;
        }
        // Settings don't do anything to the map as long as there are no rivers.
        if self.map.is_some() && (self.rivers.added || wanted.added) {
            let past = || {
                Change::Rivers(PastRivers {
                    rivers: self.rivers.clone(),
                    laid: self.work.finished.clone(),
                })
            };
            match control {
                Some(control) => {
                    let held = self.buttons.pressed(MouseButton::Left);
                    self.history.record_adjustment(control, held, past);
                }
                None => self.history.record(past()),
            }
        }
        *self.rivers = wanted;
    }
}

/// The lakes and rivers as they were at some point.
pub struct PastRivers {
    rivers: Rivers,
    laid: Option<Laid>,
}

impl PastRivers {
    /// Makes them the lakes and rivers of the map again, and returns the ones that were there.
    pub fn bring_back(self, world: &mut World) -> Self {
        let latest = Self {
            rivers: world.resource::<Rivers>().clone(),
            laid: world.resource::<RiverWork>().finished.clone(),
        };
        let raised = world.resource::<MountainWork>().raised();
        let size = world.resource::<WorldMap>().area().size();
        let relief = relief_of(raised, self.laid.as_ref(), size)
            .expect("changes are undone on the map that they were made on");
        let mut map = world.resource_mut::<WorldMap>();
        map.set_relief(relief);
        let area = map.area();
        world.write_message(MapChanged { area });
        world.insert_resource(self.rivers);
        world.resource_mut::<RiverWork>().resume(self.laid);
        latest
    }
}

/// Runs one job at a time, and only while the ground isn't about to change.
fn lay_rivers(
    rivers: Res<Rivers>,
    mut work: ResMut<RiverWork>,
    (continents, continent_work): (Res<Continents>, Res<Work>),
    (mountains, mountain_work): (Res<Mountains>, Res<MountainWork>),
    mut map: ResMut<WorldMap>,
    mut changes: MessageWriter<MapChanged>,
) {
    let grown = continent_work.grown().map(Grown::settings);
    let raised = mountain_work.raised().map(Raised::settings);
    let is_ground_ready =
        !continent_work.is_behind(&continents) && !mountain_work.is_behind(&mountains, grown);
    if let Some(mut job) = work.running.take() {
        let fits = job.continents.as_ref() == grown && job.mountains.as_ref() == raised;
        if !is_ground_ready || !fits {
            job.progress.cancel();
        }
        match check_ready(&mut job.task) {
            Some(Some(product)) if !job.progress.is_canceled() => {
                map.set_relief(product.relief);
                changes.write(MapChanged { area: map.area() });
                work.finished = Some(Laid {
                    settings: job.settings,
                    continents: job.continents,
                    mountains: job.mountains,
                    facts: product.facts,
                    changes: Arc::new(product.packed),
                });
            }
            Some(_) => {}
            // This also waits for a canceled one, so that there are never two.
            None => work.running = Some(job),
        }
    }

    let up_to_date = work.finished.as_ref().is_some_and(|laid| {
        laid.settings == rivers.settings
            && laid.continents.as_ref() == grown
            && laid.mountains.as_ref() == raised
    });
    if rivers.added && is_ground_ready && !up_to_date && work.running.is_none() {
        let settings = rivers.settings.clone();
        let size = map.area().size();
        let land: Vec<bool> = (0..map.elevations().len())
            .map(|index| map.is_land(index))
            .collect();
        let paint = map.paint().iter();
        let on_paint = paint.map(|paint| paint.surface == Surface::Land).collect();
        // The ground on the map may have other rivers in it already.
        let source = mountain_work.raised().cloned();
        let progress = Arc::new(Progress::default());
        work.running = Some(Job {
            settings: settings.clone(),
            continents: grown.cloned(),
            mountains: raised.cloned(),
            started: Instant::now(),
            progress: progress.clone(),
            task: AsyncComputeTaskPool::get().spawn(async move {
                let ground = Relief {
                    on_paint,
                    ..mountains::relief_of(source.as_ref(), size)
                        .expect("the mountains are from the same map")
                };
                let before = ground.elevations.clone();
                let waterways = generate(&settings, size, &land, ground, &progress)?;
                Some(Product {
                    packed: PackedChanges::new(&before, &waterways.relief, size.x),
                    relief: waterways.relief,
                    facts: waterways.facts,
                })
            }),
        });
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::{
        generation::EditContinents,
        history::{Direction, go},
        map::{Surface, Terrain},
        mountains::EditMountains,
        testing::{app, create_map, paint, settle, terrain},
    };

    const SIZE: UVec2 = UVec2::new(256, 192);

    fn edit(app: &mut App, slider: Option<Entity>, change: fn(&mut Rivers)) {
        app.world_mut()
            .run_system_once(move |mut edit: EditRivers| edit.apply(slider, change))
            .unwrap();
        settle(app);
    }

    fn edit_mountains(app: &mut App, change: fn(&mut Mountains)) {
        app.world_mut()
            .run_system_once(move |mut edit: EditMountains| edit.apply(None, change))
            .unwrap();
        settle(app);
    }

    fn edit_continents(app: &mut App, change: fn(&mut Continents)) {
        app.world_mut()
            .run_system_once(move |mut edit: EditContinents| edit.apply(None, change))
            .unwrap();
        settle(app);
    }

    /// An app with continents and mountains.
    fn app_with_ground() -> App {
        let mut app = app();
        create_map(&mut app, SIZE);
        edit_continents(&mut app, |continents| continents.added = true);
        edit_mountains(&mut app, |mountains| mountains.added = true);
        app
    }

    type Looks = (Vec<Terrain>, Vec<Elevation>);

    fn looks(app: &App) -> Looks {
        let elevations = app.world().resource::<WorldMap>().elevations().to_vec();
        (terrain(app), elevations)
    }

    fn has_rivers(looks: &Looks) -> bool {
        looks.0.contains(&Terrain::FreshWater)
    }

    fn step(app: &mut App, direction: Direction) {
        go(app.world_mut(), direction);
        settle(app);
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
        edit_mountains(&mut app, |mountains| mountains.settings.seed = 999);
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
        assert!(app.world().resource::<RiverWork>().facts().is_none());
    }
}
