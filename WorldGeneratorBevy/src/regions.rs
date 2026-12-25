//! The regions that the user wants, and the ones that the map is divided into.
//!
//! A region has a single kind of ground, so the map is divided again whenever its land, its
//! mountains or its water change. That happens in the background. Until it is done, the regions
//! from before stay.

use std::{
    collections::HashSet,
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
    division::{self, RegionId, RegionKind, RegionSettings, Site},
    generation::{Continents, Work},
    grid::share_out,
    ground::{GroundWork, QUICK, shape_ground},
    history::{Change, History},
    landscape::Progress,
    map::{FRESH_PER_PIXEL, MapChanged, SHORE, Terrain, WorldMap},
    numbers,
    paint::Painting,
    picture::draw_map,
    water::update_depths,
};

/// Work that takes longer than this is worth telling the user about.
const NOTICEABLE: Duration = Duration::from_millis(300);

/// From which number in `Relief::fresh` on a pixel counts as wet. That is a bit outside of the
/// water, so that the narrowest rivers don't have any gaps.
const WET: u8 = SHORE - (0.7 * FRESH_PER_PIXEL) as u8;

pub struct RegionsPlugin;

impl Plugin for RegionsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Regions>()
            .init_resource::<RegionWork>()
            .add_systems(
                Update,
                divide_map
                    .after(shape_ground)
                    .after(update_depths)
                    .before(draw_map)
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

/// The regions that the user wants. Any change to this reaches the map by itself. The user makes
/// changes with `EditRegions`.
#[derive(Resource, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Regions {
    pub settings: RegionSettings,
    /// Whether there should be any.
    pub added: bool,
}

/// The regions that a map was divided into at some point.
#[derive(Clone)]
pub struct Divided {
    settings: RegionSettings,
    /// The fingerprint of the map at that time.
    made_for: u32,
    /// Which region each pixel belongs to.
    regions: Arc<Vec<RegionId>>,
    /// How many regions there are of each kind.
    counts: [usize; RegionKind::ALL.len()],
    /// How many pixels all regions of each kind have together.
    areas: [usize; RegionKind::ALL.len()],
}

impl Divided {
    fn new(settings: RegionSettings, made_for: u32, regions: Vec<RegionId>) -> Self {
        let mut counts = [0; RegionKind::ALL.len()];
        let mut areas = [0; RegionKind::ALL.len()];
        let mut found = HashSet::new();
        for row in regions.chunk_by(PartialEq::eq) {
            let kind = row[0].kind() as usize;
            areas[kind] += row.len();
            if found.insert(row[0]) {
                counts[kind] += 1;
            }
        }
        Self {
            settings,
            made_for,
            regions: Arc::new(regions),
            counts,
            areas,
        }
    }
}

/// The same as it is in a file.
#[derive(Serialize, Deserialize)]
pub struct PackedRegions {
    settings: RegionSettings,
    made_for: u32,
    /// The numbers that `RegionId` explains, written down as in `numbers.rs`.
    regions: String,
}

impl PackedRegions {
    pub fn new(divided: &Divided, width: u32) -> Self {
        let regions = divided.regions.iter();
        let regions: Vec<i16> = regions.map(|region| region.raw().cast_signed()).collect();
        Self {
            settings: divided.settings.clone(),
            made_for: divided.made_for,
            regions: numbers::pack(&regions, width as usize),
        }
    }

    /// Fails if they don't belong to a map of this size.
    pub fn unpack(self, size: UVec2) -> Option<Divided> {
        let pixels = size.element_product() as usize;
        let regions = numbers::unpack(&self.regions, size.x as usize, pixels)?.into_iter();
        let regions = regions.map(|region| RegionId::from_raw(region.cast_unsigned()));
        let regions = regions.collect::<Option<_>>()?;
        Some(Divided::new(self.settings, self.made_for, regions))
    }
}

/// Keeps the regions on the map in step.
#[derive(Resource, Default)]
pub struct RegionWork {
    running: Option<Job>,
    /// What the map has now.
    divided: Option<Divided>,
    /// Whether the map has changed since anybody looked if it still fits.
    is_unchecked: bool,
}

struct Job {
    settings: RegionSettings,
    started: Instant,
    progress: Arc<Progress>,
    task: Task<Option<Outcome>>,
}

enum Outcome {
    /// The regions that there are already are right.
    Same,
    New(Divided),
}

impl RegionWork {
    /// How far it is, from 0 to 1. Only says something if it takes a while.
    pub fn progress(&self) -> Option<f32> {
        let job = self.running.as_ref()?;
        (job.started.elapsed() > NOTICEABLE).then(|| job.progress.share())
    }

    /// How many regions there are of a kind.
    pub fn count(&self, kind: RegionKind) -> usize {
        let divided = self.divided.as_ref();
        divided.map_or(0, |divided| divided.counts[kind as usize])
    }

    /// How wide the regions of a kind are on average, in map pixels.
    pub fn width(&self, kind: RegionKind) -> f32 {
        let area = |divided: &Divided| divided.areas[kind as usize];
        let area = self.divided.as_ref().map_or(0, area);
        (area as f32 / self.count(kind).max(1) as f32).sqrt()
    }

    pub fn divided(&self) -> Option<&Divided> {
        self.divided.as_ref()
    }

    /// Whether there will be other regions soon.
    #[cfg(test)]
    pub fn is_busy(&self) -> bool {
        self.running.is_some()
    }
}

/// Carries on with regions that the map had at some point, or without any. Returns the ones that
/// it has had until now.
pub fn resume(world: &mut World, divided: Option<Divided>) -> Option<Divided> {
    let regions = divided.as_ref().map(|divided| divided.regions.clone());
    world
        .resource_mut::<WorldMap>()
        .set_regions(regions.unwrap_or_default());
    let mut work = world.resource_mut::<RegionWork>();
    if let Some(job) = &work.running {
        job.progress.cancel();
    }
    let new = RegionWork {
        running: None,
        divided,
        is_unchecked: true,
    };
    std::mem::replace(&mut *work, new).divided
}

/// Runs one job at a time, and only while nothing else is about to change the map.
fn divide_map(
    wanted: Res<Regions>,
    (continents, continent_work): (Res<Continents>, Res<Work>),
    ground: Res<GroundWork>,
    painting: Res<Painting>,
    mut work: ResMut<RegionWork>,
    mut map: ResMut<WorldMap>,
    mut changes: MessageReader<MapChanged>,
) {
    if changes.read().count() > 0 {
        work.is_unchecked = true;
    }
    if let Some(mut job) = work.running.take() {
        // On small maps, older ones are still worth looking at while the user moves a slider.
        let is_outdated = work.is_unchecked || job.settings != wanted.settings;
        let is_too_late = is_outdated && map.elevations().len() > QUICK;
        if is_too_late || !wanted.added {
            job.progress.cancel();
        }
        match check_ready(&mut job.task) {
            Some(Some(Outcome::New(divided))) if !job.progress.is_canceled() => {
                map.set_regions(divided.regions.clone());
                work.divided = Some(divided);
            }
            Some(_) => {}
            // This also waits for a canceled one, so that there are never two.
            None => work.running = Some(job),
        }
    }
    if !wanted.added {
        if work.divided.take().is_some() {
            map.set_regions(default());
        }
        return;
    }

    let settings = work.divided.as_ref().map(|divided| &divided.settings);
    let is_outdated = work.is_unchecked || settings != Some(&wanted.settings);
    let is_map_ready =
        !painting.is_busy() && !ground.is_busy() && !continent_work.is_behind(&continents);
    if is_outdated && is_map_ready && work.running.is_none() {
        work.is_unchecked = false;
        let (settings, size) = (wanted.settings.clone(), map.area().size());
        let sites = sites(&map);
        let former = work.divided.as_ref();
        let former = former.filter(|divided| divided.settings == settings);
        let made_for = former.map(|divided| divided.made_for);
        let progress = Arc::new(Progress::default());
        work.running = Some(Job {
            settings: settings.clone(),
            started: Instant::now(),
            progress: progress.clone(),
            task: AsyncComputeTaskPool::get().spawn(async move {
                let fingerprint = division::fingerprint(&sites);
                if made_for == Some(fingerprint) {
                    return Some(Outcome::Same);
                }
                let regions = division::divide(&settings, size, &sites, &progress)?;
                Some(Outcome::New(Divided::new(settings, fingerprint, regions)))
            }),
        });
    }
}

/// What all pixels of a map mean to the regions.
fn sites(map: &WorldMap) -> Vec<Site> {
    const ROWS_PER_TASK: usize = 64;
    let width = map.width() as usize;
    let mut sites = vec![Site::default(); map.elevations().len()];
    let part = ROWS_PER_TASK * width;
    share_out(sites.chunks_mut(part).enumerate(), |(task, sites)| {
        let top = (task * ROWS_PER_TASK) as u32;
        let rows = URect::new(0, top, map.width(), top + (sites.len() / width) as u32);
        let pixels = (task * part..).zip(sites).zip(map.terrain(rows));
        for ((index, site), terrain) in pixels {
            let kind = match terrain {
                Terrain::DeepWater => RegionKind::DeepWater,
                Terrain::ShallowWater => RegionKind::ShallowWater,
                Terrain::Mountains => RegionKind::Mountains,
                Terrain::Lowland | Terrain::Hills | Terrain::FreshWater => RegionKind::Land,
            };
            *site = Site {
                kind,
                is_wet: map.is_land(index) && map.fresh_at(index) >= WET,
            };
        }
    });
    sites
}

/// Changes the regions in a way that can be undone.
#[derive(SystemParam)]
pub struct EditRegions<'w> {
    regions: ResMut<'w, Regions>,
    work: Res<'w, RegionWork>,
    history: ResMut<'w, History>,
    buttons: Res<'w, ButtonInput<MouseButton>>,
}

impl EditRegions<'_> {
    /// `control` is the slider that the change was made with. Something that is done with one
    /// click doesn't have any.
    pub fn apply(&mut self, control: Option<Entity>, change: impl FnOnce(&mut Regions)) {
        let mut wanted = self.regions.clone();
        change(&mut wanted);
        if wanted == *self.regions {
            return;
        }
        let past = std::mem::replace(&mut *self.regions, wanted);
        if past.added || self.regions.added {
            let held = self.buttons.pressed(MouseButton::Left);
            self.history.record_with(control, held, || {
                Change::Regions(PastRegions {
                    wanted: past,
                    divided: self.work.divided.clone(),
                })
            });
        }
    }
}

/// The regions as they were at some point.
pub struct PastRegions {
    wanted: Regions,
    divided: Option<Divided>,
}

impl PastRegions {
    /// Makes them the ones that the user wants again, and returns the ones from now.
    pub fn bring_back(self, world: &mut World) -> Self {
        Self {
            wanted: std::mem::replace(&mut *world.resource_mut(), self.wanted),
            divided: resume(world, self.divided),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        division::fingerprint,
        history::Direction,
        map::{Biome, Form, Paint, Surface},
        testing::{
            app, create_map, edit_continents, edit_mountains, edit_regions as edit, paint,
            paint_cover, paint_form, settle, step,
        },
    };

    const SIZE: UVec2 = UVec2::new(256, 192);

    /// A map with continents and mountains, and with regions.
    fn app_with_regions() -> App {
        let mut app = app();
        create_map(&mut app, SIZE);
        edit_continents(&mut app, |continents| continents.added = true);
        edit_mountains(&mut app, None, |mountains| mountains.added = true);
        assert!(regions(&app).is_empty());
        edit(&mut app, None, |regions| regions.added = true);
        app
    }

    fn map(app: &App) -> &WorldMap {
        app.world().resource()
    }

    fn regions(app: &App) -> Arc<Vec<RegionId>> {
        map(app).regions().clone()
    }

    /// Checks that all regions have the right ground. Some specks can be something else.
    fn check(app: &App) {
        let regions = regions(app);
        let sites = sites(map(app));
        assert_eq!(regions.len(), sites.len());
        let pairs = regions.iter().zip(&sites);
        let wrong = pairs.filter(|(region, site)| region.kind() != site.kind);
        assert!(wrong.count() < sites.len() / 100);
        let work = app.world().resource::<RegionWork>();
        assert_eq!(work.divided().unwrap().made_for, fingerprint(&sites));
    }

    #[test]
    fn regions_can_be_added_changed_and_undone() {
        let mut app = app_with_regions();
        check(&app);
        let first = regions(&app);
        let count = |app: &App, kind| app.world().resource::<RegionWork>().count(kind);
        assert!(RegionKind::ALL.iter().all(|&kind| count(&app, kind) > 0));
        let land = count(&app, RegionKind::Land);

        edit(&mut app, Entity::from_raw_u32(1), |regions| {
            regions.settings.land = 0.3;
        });
        check(&app);
        let second = regions(&app);
        assert!(count(&app, RegionKind::Land) < land);
        let width = |kind| app.world().resource::<RegionWork>().width(kind);
        let area = RegionKind::ALL.map(|kind| width(kind).powi(2) * count(&app, kind) as f32);
        let all = SIZE.element_product() as f32;
        assert!((area.iter().sum::<f32>() - all).abs() < 0.001 * all);

        edit(&mut app, None, |regions| regions.added = false);
        assert!(regions(&app).is_empty() && count(&app, RegionKind::Land) == 0);
        for expected in [&second, &first] {
            step(&mut app, Direction::Undo);
            assert_eq!(&regions(&app), expected);
        }
        assert_eq!(count(&app, RegionKind::Land), land);
        step(&mut app, Direction::Undo);
        assert!(regions(&app).is_empty() && !app.world().resource::<Regions>().added);
        step(&mut app, Direction::Redo);
        assert_eq!(regions(&app), first);
    }

    #[test]
    fn regions_change_with_the_map() {
        let mut app = app_with_regions();
        let before = regions(&app);
        let rows = |rows: std::ops::Range<usize>| rows.start * 256..rows.end * 256;
        paint(&mut app, rows(100..130), Surface::Land);
        settle(&mut app);
        check(&app);
        let with_land = regions(&app);
        assert_eq!(with_land[115 * 256].kind(), RegionKind::Land);

        paint_form(&mut app, rows(105..125), Form::Mountains);
        check(&app);
        assert_eq!(regions(&app)[115 * 256].kind(), RegionKind::Mountains);

        for expected in [&with_land, &before] {
            step(&mut app, Direction::Undo);
            assert_eq!(&regions(&app), expected);
        }
        edit_mountains(&mut app, None, |mountains| mountains.settings.seed = 9);
        check(&app);
        assert_ne!(regions(&app), before);
    }

    #[test]
    fn what_grows_on_the_land_does_not_matter() {
        let mut app = app_with_regions();
        let before = regions(&app);
        paint_cover(&mut app, 0..256 * 192, |paint| Paint {
            biome: Some(Biome::Desert),
            ..paint
        });
        assert!(Arc::ptr_eq(&before, &regions(&app)));
    }

    #[test]
    fn a_new_map_has_no_regions_but_keeps_the_settings() {
        let mut app = app_with_regions();
        edit(&mut app, None, |regions| regions.settings.water = 0.3);
        let before = regions(&app);
        create_map(&mut app, UVec2::new(90, 100));
        assert!(regions(&app).is_empty());
        let wanted = app.world().resource::<Regions>();
        assert!(!wanted.added && wanted.settings.water == 0.3);

        step(&mut app, Direction::Undo);
        assert_eq!(regions(&app), before);
    }
}
