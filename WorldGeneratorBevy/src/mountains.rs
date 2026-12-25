//! Keeps the mountains and hills on the map in step with the settings for them.
//!
//! They are made for the land as it is at that moment, including what is painted. Painting
//! doesn't change them, because it would move mountains that have nothing to do with it. New
//! continents need new ones, though.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use bevy::{
    ecs::system::SystemParam,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{
    continents::ContinentSettings,
    generation::{Continents, Grown, Work, grow_continents},
    history::{Change, History},
    landscape::{Facts, MountainSettings, Progress, generate},
    map::{Landform, MapChanged, Relief, WorldMap},
    numbers,
    rivers::{self, Laid, RiverWork},
    runs,
    water::update_depths,
};

/// Work that takes longer than this is worth telling the user about.
const NOTICEABLE: Duration = Duration::from_millis(300);

/// On maps with at most this many pixels, mountains are made so quickly that the user can see
/// them change while moving a slider.
const QUICK: usize = 1_500_000;

pub struct MountainsPlugin;

impl Plugin for MountainsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Mountains>()
            .init_resource::<MountainWork>()
            .add_systems(
                Update,
                raise_mountains
                    .after(grow_continents)
                    .before(update_depths)
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

/// The mountains the user wants. Any change to this reaches the map by itself. The user makes
/// changes with `EditMountains`.
#[derive(Resource, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mountains {
    pub settings: MountainSettings,
    /// Whether there should be mountains and hills at all.
    pub added: bool,
}

/// The mountains that are on the map now.
#[derive(Clone, Serialize, Deserialize)]
pub struct Raised {
    settings: MountainSettings,
    /// The continents they were made for, if there were any.
    continents: Option<ContinentSettings>,
    facts: Facts,
    /// What the map has in full. It is small enough to keep some older ones around.
    #[serde(serialize_with = "write_shared", deserialize_with = "read_shared")]
    relief: Arc<PackedRelief>,
}

fn write_shared<S: Serializer>(
    relief: &Arc<PackedRelief>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    relief.as_ref().serialize(serializer)
}

fn read_shared<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Arc<PackedRelief>, D::Error> {
    PackedRelief::deserialize(deserializer).map(Arc::new)
}

impl Raised {
    pub fn settings(&self) -> &MountainSettings {
        &self.settings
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

/// The relief of a map where these mountains are, which can be none at all.
pub fn relief_of(raised: Option<&Raised>, size: UVec2) -> Option<Relief> {
    match raised {
        Some(raised) => raised.relief(size),
        None => Some(Relief::flat(size.element_product() as usize)),
    }
}

#[derive(Resource, Default)]
pub struct MountainWork {
    running: Option<Job>,
    finished: Option<Raised>,
}

struct Job {
    settings: MountainSettings,
    continents: Option<ContinentSettings>,
    started: Instant,
    progress: Arc<Progress>,
    task: Task<Option<Product>>,
}

struct Product {
    relief: Relief,
    packed: PackedRelief,
    facts: Facts,
}

impl MountainWork {
    /// How far the work is, from 0 to 1. Only says something if it takes a while.
    pub fn progress(&self) -> Option<f32> {
        let job = self.running.as_ref();
        job.filter(|job| job.started.elapsed() > NOTICEABLE)
            .map(|job| job.progress.share())
    }

    pub fn facts(&self) -> Option<Facts> {
        self.finished.as_ref().map(|raised| raised.facts)
    }

    #[cfg(test)]
    pub fn is_done(&self) -> bool {
        self.running.is_none()
    }

    /// Whether the map doesn't have the mountains yet that the user wants on its continents.
    pub fn is_behind(&self, mountains: &Mountains, grown: Option<&ContinentSettings>) -> bool {
        let up_to_date = self.finished.as_ref().is_some_and(|raised| {
            raised.settings == mountains.settings && raised.continents.as_ref() == grown
        });
        mountains.added && !up_to_date
    }

    pub fn raised(&self) -> Option<&Raised> {
        self.finished.as_ref()
    }

    /// Carries on with a map that has certain mountains already. A running job is canceled.
    pub fn resume(&mut self, raised: Option<Raised>) {
        if let Some(job) = &self.running {
            job.progress.cancel();
        }
        *self = Self {
            running: None,
            finished: raised,
        };
    }
}

/// Changes the mountains in a way that can be undone.
#[derive(SystemParam)]
pub struct EditMountains<'w> {
    mountains: ResMut<'w, Mountains>,
    work: Res<'w, MountainWork>,
    rivers: Res<'w, RiverWork>,
    map: Option<Res<'w, WorldMap>>,
    history: ResMut<'w, History>,
    buttons: Res<'w, ButtonInput<MouseButton>>,
}

impl EditMountains<'_> {
    /// `control` is the slider that the change was made with. Something that is done with one
    /// click doesn't have any.
    pub fn apply(&mut self, control: Option<Entity>, change: impl FnOnce(&mut Mountains)) {
        let mut wanted = self.mountains.clone();
        change(&mut wanted);
        if wanted == *self.mountains {
            return;
        }
        // Settings don't do anything to the map as long as there are no mountains.
        if self.map.is_some() && (self.mountains.added || wanted.added) {
            let past = || {
                Change::Mountains(PastMountains {
                    mountains: self.mountains.clone(),
                    raised: self.work.finished.clone(),
                    laid: self.rivers.laid().cloned(),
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
        *self.mountains = wanted;
    }
}

/// The mountains as they were at some point, with the lakes and rivers on them.
pub struct PastMountains {
    mountains: Mountains,
    raised: Option<Raised>,
    laid: Option<Laid>,
}

impl PastMountains {
    /// Makes them the mountains of the map again, and returns the ones that were there.
    pub fn bring_back(self, world: &mut World) -> Self {
        let latest = Self {
            mountains: world.resource::<Mountains>().clone(),
            raised: world.resource::<MountainWork>().finished.clone(),
            laid: world.resource::<RiverWork>().laid().cloned(),
        };
        let mut map = world.resource_mut::<WorldMap>();
        let area = map.area();
        let relief = rivers::relief_of(self.raised.as_ref(), self.laid.as_ref(), area.size())
            .expect("changes are undone on the map that they were made on");
        map.set_relief(relief);
        world.write_message(MapChanged { area });
        world.insert_resource(self.mountains);
        world.resource_mut::<MountainWork>().resume(self.raised);
        world.resource_mut::<RiverWork>().resume(self.laid);
        latest
    }
}

/// Runs one job at a time, and only while the continents aren't about to change.
pub fn raise_mountains(
    mountains: Res<Mountains>,
    mut work: ResMut<MountainWork>,
    mut rivers: ResMut<RiverWork>,
    continents: Res<Continents>,
    continent_work: Res<Work>,
    mut map: ResMut<WorldMap>,
    mut changes: MessageWriter<MapChanged>,
) {
    let grown = continent_work.grown().map(Grown::settings);
    let is_land_ready = !continent_work.is_behind(&continents);
    if let Some(mut job) = work.running.take() {
        // Older settings are still worth looking at while the user moves a slider, but not if
        // that delays the ones that are wanted now.
        let is_too_late = job.settings != mountains.settings && map.elevations().len() > QUICK;
        if !is_land_ready || job.continents.as_ref() != grown || is_too_late {
            job.progress.cancel();
        }
        match check_ready(&mut job.task) {
            Some(Some(product)) if !job.progress.is_canceled() => {
                // The old rivers don't fit on the new ground.
                rivers.resume(None);
                map.set_relief(product.relief);
                changes.write(MapChanged { area: map.area() });
                work.finished = Some(Raised {
                    settings: job.settings,
                    continents: job.continents,
                    facts: product.facts,
                    relief: Arc::new(product.packed),
                });
            }
            Some(_) => {}
            // This also waits for a canceled one, so that there are never two.
            None => work.running = Some(job),
        }
    }

    if is_land_ready && work.is_behind(&mountains, grown) && work.running.is_none() {
        let settings = mountains.settings.clone();
        let size = map.area().size();
        let land: Vec<bool> = (0..map.elevations().len())
            .map(|index| map.is_land(index))
            .collect();
        let progress = Arc::new(Progress::default());
        work.running = Some(Job {
            settings: settings.clone(),
            continents: grown.cloned(),
            started: Instant::now(),
            progress: progress.clone(),
            task: AsyncComputeTaskPool::get().spawn(async move {
                let landscape = generate(&settings, size, &land, &progress)?;
                Some(Product {
                    packed: PackedRelief::new(&landscape.relief, size.x),
                    relief: landscape.relief,
                    facts: landscape.facts,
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
        testing::{app, create_map, paint, settle, terrain},
    };

    const SIZE: UVec2 = UVec2::new(256, 192);

    fn edit(app: &mut App, slider: Option<Entity>, change: fn(&mut Mountains)) {
        app.world_mut()
            .run_system_once(move |mut edit: EditMountains| edit.apply(slider, change))
            .unwrap();
        settle(app);
    }

    fn edit_continents(app: &mut App, change: fn(&mut Continents)) {
        app.world_mut()
            .run_system_once(move |mut edit: EditContinents| edit.apply(None, change))
            .unwrap();
        settle(app);
    }

    fn app_with_continents() -> App {
        let mut app = app();
        create_map(&mut app, SIZE);
        edit_continents(&mut app, |continents| continents.added = true);
        app
    }

    fn elevations(app: &App) -> Vec<i16> {
        app.world().resource::<WorldMap>().elevations().to_vec()
    }

    fn step(app: &mut App, direction: Direction) {
        go(app.world_mut(), direction);
        settle(app);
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
        let first = (terrain(&app), elevations(&app));
        assert!(first.0.contains(&Terrain::Mountains) && first.0.contains(&Terrain::Hills));
        // Dragging a slider is one change.
        let slider = Entity::from_raw_u32(1);
        let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        buttons.press(MouseButton::Left);
        edit(&mut app, slider, |it| it.settings.mountains = 0.1);
        edit(&mut app, slider, |it| it.settings.mountains = 0.0);
        let second = (terrain(&app), elevations(&app));
        assert!(!second.0.contains(&Terrain::Mountains));

        step(&mut app, Direction::Undo);
        assert!((terrain(&app), elevations(&app)) == first);
        step(&mut app, Direction::Undo);
        assert_eq!(terrain(&app), flat);
        assert!(!app.world().resource::<Mountains>().added);
        step(&mut app, Direction::Redo);
        step(&mut app, Direction::Redo);
        assert!((terrain(&app), elevations(&app)) == second);
    }

    #[test]
    fn new_continents_get_new_mountains_and_undoing_brings_back_both() {
        let mut app = app_with_continents();
        edit(&mut app, None, |it| it.added = true);
        let first = (terrain(&app), elevations(&app));
        edit_continents(&mut app, |continents| continents.settings.seed = 999);
        let second = (terrain(&app), elevations(&app));
        assert!(second.0.contains(&Terrain::Mountains) && second != first);

        step(&mut app, Direction::Undo);
        assert!((terrain(&app), elevations(&app)) == first);
        step(&mut app, Direction::Redo);
        assert!((terrain(&app), elevations(&app)) == second);
    }

    #[test]
    fn painting_leaves_the_mountains_where_they_are() {
        let mut app = app_with_continents();
        edit(&mut app, None, |it| it.added = true);
        let before = (terrain(&app), elevations(&app));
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
        assert!((terrain(&app), elevations(&app)) == before);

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
        assert!(app.world().resource::<MountainWork>().facts().is_none());
        let mountains = app.world().resource::<Mountains>();
        assert_eq!((mountains.added, mountains.settings.passes), (false, 7));
        step(&mut app, Direction::Undo);
        assert!(terrain(&app).contains(&Terrain::Mountains));
    }
}
