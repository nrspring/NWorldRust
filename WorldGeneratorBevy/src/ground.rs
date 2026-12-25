//! Keeps the ground on the map in step with what the user wants.
//!
//! Mountains and hills come first, then what the user has painted over them, then lakes and
//! rivers, and finally the climate with its forests. Each of these is made for the ones before
//! it. So whenever something changes, that and everything after it is made again in the
//! background, and all of it reaches the map at once. The deposits in the ground come after all of
//! that (see `deposits.rs`).

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use bevy::{
    ecs::system::SystemParam,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};

use crate::{
    climate::{Climate, Weathered},
    deposits::{Deposits, Placed},
    generation::{Continents, Work, grow_continents},
    history::{Change, History},
    landscape::{self, Progress},
    map::{Deposit, Form, Layer, MapChanged, Relief, Surface, WorldMap},
    molding::{self, Style},
    mountains::{Molded, Mountains, Raised},
    paint::{Painting, paint_strokes},
    rivers::{Laid, Rivers},
    water::update_depths,
    waterways, weather,
};

/// Work that takes longer than this is worth telling the user about.
const NOTICEABLE: Duration = Duration::from_millis(300);

/// On maps with at most this many pixels, mountains are made so quickly that the user can see
/// them change while moving a slider.
pub const QUICK: usize = 1_500_000;

pub struct GroundPlugin;

impl Plugin for GroundPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Mountains>()
            .init_resource::<Rivers>()
            .init_resource::<Climate>()
            .init_resource::<GroundWork>()
            .add_systems(
                Update,
                shape_ground
                    .after(grow_continents)
                    .after(paint_strokes)
                    .before(update_depths)
                    .run_if(resource_exists::<WorldMap>),
            );
    }
}

/// What the ground on the map consists of. Any part can be missing, and flat grassland has none.
#[derive(Clone, Default)]
pub struct Ground {
    pub raised: Option<Raised>,
    pub molded: Option<Molded>,
    pub laid: Option<Laid>,
    pub weathered: Option<Weathered>,
    /// The deposits that were found when all of this was there. They don't change the ground.
    pub placed: Option<Placed>,
}

impl Ground {
    /// Puts it together. Fails if it doesn't belong to a map of this size.
    pub fn relief(&self, size: UVec2) -> Option<Relief> {
        let mut relief = match &self.raised {
            Some(raised) => raised.relief(size)?,
            None => Relief::flat(size.element_product() as usize),
        };
        if let Some(molded) = &self.molded {
            molded.apply(&mut relief, size)?;
        }
        if let Some(laid) = &self.laid {
            laid.apply(&mut relief, size)?;
        }
        if let Some(weathered) = &self.weathered {
            weathered.apply(&mut relief, size)?;
        }
        Some(relief)
    }
}

/// The ground as it was at some point.
#[derive(Clone, Default)]
pub struct PastGround {
    pub ground: Ground,
    /// Whether it already had everything that was painted at that time.
    pub is_molded: bool,
    /// As in `GroundWork`, or 0 if it was never on the map.
    pub version: u64,
}

impl PastGround {
    pub fn now(work: &GroundWork, map: &WorldMap) -> Self {
        Self {
            ground: work.ground.clone(),
            is_molded: work.is_molded(map),
            version: work.version,
        }
    }

    /// Makes it the ground of the map again. What is painted has to be the same as at that time.
    pub fn bring_back(self, world: &mut World) {
        // Often, only the deposits are different.
        if self.version != world.resource::<GroundWork>().version {
            let mut map = world.resource_mut::<WorldMap>();
            let relief = self.ground.relief(map.area().size());
            let area = map.set_relief(relief.expect(SAME_MAP));
            world.write_message(MapChanged { area });
        }
        self.resume(world);
    }

    /// Carries on with a map that has this ground already.
    pub fn resume(self, world: &mut World) {
        let version = world.resource::<WorldMap>().forms_version();
        let mut work = world.resource_mut::<GroundWork>();
        work.clear();
        work.forms = self.is_molded.then_some(version);
        work.ground = self.ground;
        if self.version != 0 {
            work.version = self.version;
        }
    }
}

pub const SAME_MAP: &str = "changes are undone on the map that they were made on";

/// The parts of the ground, in the order in which they are made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Mountains,
    Forms,
    Rivers,
    Climate,
}

#[derive(Resource, Default)]
pub struct GroundWork {
    running: Option<Job>,
    /// What the map has now.
    ground: Ground,
    /// The deposits from the ground before, until there are new ones for this one.
    former: Option<Placed>,
    /// Is another number for every ground that there was, apart from the deposits. Undoing a
    /// change brings the number from before it back.
    version: u64,
    newest_version: u64,
    /// The version of the painted forms that it was made for.
    forms: Option<u64>,
}

struct Job {
    from: Stage,
    mountains: Mountains,
    forms: u64,
    started: Instant,
    raising: Arc<Progress>,
    laying: Arc<Progress>,
    growing: Arc<Progress>,
    task: Task<Option<(Ground, Relief)>>,
}

impl Job {
    fn cancel(&self) {
        self.raising.cancel();
        self.laying.cancel();
        self.growing.cancel();
    }
}

impl GroundWork {
    /// How far the work on the mountains is, from 0 to 1. Only says something if it takes a
    /// while.
    pub fn raising(&self) -> Option<f32> {
        let job = self.noticeable()?;
        let is_first = job.from < Stage::Rivers && job.laying.share() + job.growing.share() == 0.0;
        is_first.then(|| job.raising.share())
    }

    /// The same for lakes and rivers.
    pub fn laying(&self) -> Option<f32> {
        let job = self.noticeable()?;
        let share = job.laying.share();
        (share > 0.0 && job.growing.share() == 0.0).then_some(share)
    }

    /// The same for the climate and the forests.
    pub fn growing(&self) -> Option<f32> {
        let share = self.noticeable()?.growing.share();
        (share > 0.0).then_some(share)
    }

    fn noticeable(&self) -> Option<&Job> {
        let job = self.running.as_ref();
        job.filter(|job| job.started.elapsed() > NOTICEABLE)
    }

    pub fn ground(&self) -> &Ground {
        &self.ground
    }

    /// What all land is like, if it isn't just flat.
    pub fn land_facts(&self) -> Option<landscape::Facts> {
        let Ground { raised, molded, .. } = &self.ground;
        let molded = molded.as_ref().map(|molded| molded.facts);
        molded.or(raised.as_ref().map(|raised| raised.facts))
    }

    pub fn river_facts(&self) -> Option<waterways::Facts> {
        self.ground.laid.as_ref().map(|laid| laid.facts)
    }

    /// The deposits that were found, without what the user did by hand.
    pub fn found(&self) -> &[Deposit] {
        let placed = self.ground.placed.as_ref().or(self.former.as_ref());
        placed.map_or(&[], |placed| &placed.deposits)
    }

    pub fn set_placed(&mut self, placed: Option<Placed>) {
        self.ground.placed = placed;
        self.former = None;
    }

    /// Whether there will be another ground soon.
    pub fn is_busy(&self) -> bool {
        self.running.is_some()
    }

    /// Forgets the ground. The map must not have any either.
    pub fn clear(&mut self) {
        if let Some(job) = &self.running {
            job.cancel();
        }
        *self = Self {
            newest_version: self.newest_version,
            ..default()
        };
        self.enter_new_version();
    }

    fn enter_new_version(&mut self) {
        self.newest_version += 1;
        self.version = self.newest_version;
    }

    fn is_molded(&self, map: &WorldMap) -> bool {
        // Without any paint, there is nothing to be made.
        self.forms == Some(map.forms_version())
            || self.ground.molded.is_none() && !map.is_painted(Layer::Form)
    }

    /// The first part that isn't what the user wants.
    fn outdated(
        &self,
        (mountains, rivers, climate): (&Mountains, &Rivers, &Climate),
        map: &WorldMap,
    ) -> Option<Stage> {
        let Ground {
            raised,
            molded,
            laid,
            weathered,
            ..
        } = &self.ground;
        let settings = &mountains.settings;
        let wanted = mountains.added.then_some(settings);
        let style = molded.as_ref().map(|molded| molded.style);
        let are_rivers_fine = match laid {
            Some(laid) => rivers.are_wanted() && laid.fits(rivers),
            None => !rivers.are_wanted(),
        };
        let wanted_climate = climate.added.then_some(&climate.settings);
        if raised.as_ref().map(|raised| &raised.settings) != wanted {
            Some(Stage::Mountains)
        } else if !self.is_molded(map) || style.is_some_and(|style| style != settings.into()) {
            Some(Stage::Forms)
        } else if !are_rivers_fine {
            Some(Stage::Rivers)
        } else if weathered.as_ref().map(|it| &it.settings) != wanted_climate {
            Some(Stage::Climate)
        } else {
            None
        }
    }
}

/// Runs one job at a time, and only while the land isn't about to change.
pub fn shape_ground(
    (mountains, rivers, climate): (Res<Mountains>, Res<Rivers>, Res<Climate>),
    (continents, continent_work): (Res<Continents>, Res<Work>),
    painting: Res<Painting>,
    mut work: ResMut<GroundWork>,
    mut map: ResMut<WorldMap>,
    mut changes: MessageWriter<MapChanged>,
) {
    let is_land_ready = !continent_work.is_behind(&continents);
    if let Some(mut job) = work.running.take() {
        // Older settings are still worth looking at while the user moves a slider, but not if
        // that delays the ones that are wanted now.
        let is_too_late = job.from == Stage::Mountains
            && job.mountains != *mountains
            && map.elevations().len() > QUICK;
        if !is_land_ready || is_too_late {
            job.cancel();
        }
        match check_ready(&mut job.task) {
            Some(Some((ground, relief))) if !job.raising.is_canceled() => {
                let area = map.set_relief(relief);
                changes.write(MapChanged { area });
                let before = std::mem::replace(&mut work.ground, ground);
                work.former = before.placed.or(work.former.take());
                work.enter_new_version();
                work.forms = Some(job.forms);
            }
            Some(_) => {}
            // This also waits for a canceled one, so that there are never two.
            None => work.running = Some(job),
        }
    }

    // What is being painted right now can wait until that is done.
    if !is_land_ready || work.running.is_some() || painting.is_busy() {
        return;
    }
    let wanted = (&*mountains, &*rivers, &*climate);
    if let Some(from) = work.outdated(wanted, &map) {
        let plan = Plan::new(from, &work.ground, wanted, &map);
        work.running = Some(Job {
            from,
            mountains: mountains.clone(),
            forms: map.forms_version(),
            started: Instant::now(),
            raising: plan.raising.clone(),
            laying: plan.laying.clone(),
            growing: plan.growing.clone(),
            task: AsyncComputeTaskPool::get().spawn(async move { plan.carry_out() }),
        });
    }
}

/// Everything that it takes to make new ground.
struct Plan {
    /// What comes before this stays the same.
    from: Stage,
    ground: Ground,
    mountains: Mountains,
    rivers: Rivers,
    climate: Climate,
    size: UVec2,
    land: Vec<bool>,
    /// Is empty if nothing is painted.
    forms: Vec<Form>,
    on_paint: Vec<bool>,
    raising: Arc<Progress>,
    laying: Arc<Progress>,
    growing: Arc<Progress>,
}

impl Plan {
    fn new(
        from: Stage,
        ground: &Ground,
        (mountains, rivers, climate): (&Mountains, &Rivers, &Climate),
        map: &WorldMap,
    ) -> Self {
        let pixels = 0..map.elevations().len();
        let paint = map.paint().iter();
        Self {
            from,
            ground: ground.clone(),
            mountains: mountains.clone(),
            rivers: rivers.clone(),
            climate: climate.clone(),
            size: map.area().size(),
            land: pixels.map(|index| map.is_land(index)).collect(),
            forms: match map.is_painted(Layer::Form) {
                true => paint.clone().map(|paint| paint.form).collect(),
                false => Vec::new(),
            },
            on_paint: paint.map(|it| it.surface == Surface::Land).collect(),
            raising: default(),
            laying: default(),
            growing: default(),
        }
    }

    /// Returns nothing if the work is canceled.
    fn carry_out(self) -> Option<(Ground, Relief)> {
        let Self { from, size, .. } = self;
        let is_kept = |stage: Stage| stage < from;
        let mut ground = Ground {
            raised: self.ground.raised.filter(|_| is_kept(Stage::Mountains)),
            molded: self.ground.molded.filter(|_| is_kept(Stage::Forms)),
            laid: self.ground.laid.filter(|_| is_kept(Stage::Rivers)),
            weathered: None,
            placed: None,
        };
        let mut relief = ground.relief(size).expect(SAME_MAP);

        let settings = &self.mountains.settings;
        if !is_kept(Stage::Mountains) && self.mountains.added {
            let made = landscape::generate(settings, size, &self.land, &self.raising)?;
            relief = made.relief;
            let raised = Raised::new(settings.clone(), made.facts, &relief, size.x);
            ground.raised = Some(raised);
        }

        let has_forms = !self.forms.is_empty();
        if !is_kept(Stage::Forms) && has_forms {
            let before = relief.elevations.clone();
            let style = Style::from(settings);
            relief = molding::mold(&style, size, &self.land, &self.forms, relief, &self.raising)?;
            let passes = ground
                .raised
                .as_ref()
                .map_or(0, |raised| raised.facts.passes);
            let landforms = relief.landforms.iter().zip(&self.forms);
            let landforms = landforms.map(|(landform, form)| form.over(*landform));
            let facts = landscape::Facts::new(&self.land, landforms, passes);
            let molded = Molded::new(style, facts, &before, &relief.elevations, size.x);
            ground.molded = Some(molded);
        }

        // What comes now doesn't care whether hills and mountains are painted.
        let generated = has_forms.then(|| relief.landforms.clone());
        for (landform, form) in relief.landforms.iter_mut().zip(&self.forms) {
            *landform = form.over(*landform);
        }
        if !is_kept(Stage::Rivers) && self.rivers.are_wanted() {
            // From now on, the user can see that this is about the rivers.
            self.laying.add(0.01);
            let before = relief.elevations.clone();
            relief.on_paint = self.on_paint;
            let (settings, by_hand) = (self.rivers.settings(), &self.rivers.by_hand);
            let made =
                waterways::generate(&settings, by_hand, size, &self.land, relief, &self.laying)?;
            relief = made.relief;
            let laid = Laid::new(&self.rivers, made.facts, &before, &relief, size.x);
            ground.laid = Some(laid);
        }

        if self.climate.added {
            self.growing.add(0.01);
            let settings = &self.climate.settings;
            let outcome = weather::generate(settings, size, &self.land, &relief, &self.growing)?;
            let weathered = Weathered::new(settings.clone(), &outcome);
            // The map gets it the same way as when it is opened later.
            weathered.apply(&mut relief, size).expect(SAME_MAP);
            ground.weathered = Some(weathered);
        }
        if let Some(landforms) = generated {
            relief.landforms = landforms;
        }
        Some((ground, relief))
    }
}

/// Changes the mountains, the rivers, the climate or the deposits in a way that can be undone.
#[derive(SystemParam)]
pub struct EditGround<'w> {
    mountains: ResMut<'w, Mountains>,
    rivers: ResMut<'w, Rivers>,
    climate: ResMut<'w, Climate>,
    deposits: ResMut<'w, Deposits>,
    work: Res<'w, GroundWork>,
    map: Option<Res<'w, WorldMap>>,
    history: ResMut<'w, History>,
    buttons: Res<'w, ButtonInput<MouseButton>>,
}

impl EditGround<'_> {
    /// `control` is the slider that the change was made with. Something that is done with one
    /// click doesn't have any.
    pub fn mountains(&mut self, control: Option<Entity>, change: impl FnOnce(&mut Mountains)) {
        let mut wanted = self.mountains.clone();
        change(&mut wanted);
        if wanted == *self.mountains {
            return;
        }
        // Most settings don't do anything to the map as long as there are only painted mountains,
        // and none do without any.
        let has_forms = self
            .map
            .as_ref()
            .is_some_and(|map| map.is_painted(Layer::Form));
        let has_new_style = Style::from(&wanted.settings) != Style::from(&self.mountains.settings);
        if self.mountains.added || wanted.added || has_forms && has_new_style {
            self.record(control, Settings::Mountains(self.mountains.clone()));
        }
        *self.mountains = wanted;
    }

    /// The same for lakes and rivers.
    pub fn rivers(&mut self, control: Option<Entity>, change: impl FnOnce(&mut Rivers)) {
        let mut wanted = self.rivers.clone();
        change(&mut wanted);
        if wanted == *self.rivers {
            return;
        }
        if self.rivers.are_wanted() || wanted.are_wanted() {
            self.record(control, Settings::Rivers(self.rivers.clone()));
        }
        *self.rivers = wanted;
    }

    /// The same for the climate and the forests.
    pub fn climate(&mut self, control: Option<Entity>, change: impl FnOnce(&mut Climate)) {
        let mut wanted = self.climate.clone();
        change(&mut wanted);
        if wanted == *self.climate {
            return;
        }
        if self.climate.added || wanted.added {
            self.record(control, Settings::Climate(self.climate.clone()));
        }
        *self.climate = wanted;
    }

    /// The same for the deposits.
    pub fn deposits(&mut self, control: Option<Entity>, change: impl FnOnce(&mut Deposits)) {
        let mut wanted = self.deposits.clone();
        change(&mut wanted);
        if wanted == *self.deposits {
            return;
        }
        let has_changed = wanted.by_hand != self.deposits.by_hand;
        if self.deposits.added || wanted.added || has_changed {
            self.record(control, Settings::Deposits(self.deposits.clone()));
        }
        *self.deposits = wanted;
    }

    fn record(&mut self, control: Option<Entity>, settings: Settings) {
        if let Some(map) = &self.map {
            let held = self.buttons.pressed(MouseButton::Left);
            self.history.record_with(control, held, || {
                Change::Ground(PastSettings {
                    settings,
                    ground: PastGround::now(&self.work, map),
                })
            });
        }
    }
}

/// The mountains, the rivers, the climate or the deposits as they were at some point.
pub struct PastSettings {
    settings: Settings,
    ground: PastGround,
}

enum Settings {
    Mountains(Mountains),
    Rivers(Rivers),
    Climate(Climate),
    Deposits(Deposits),
}

impl PastSettings {
    /// Makes them the ones that the user wants again, and returns the ones from now.
    pub fn bring_back(self, world: &mut World) -> Self {
        let latest = PastGround::now(world.resource(), world.resource());
        let settings = match self.settings {
            Settings::Mountains(past) => {
                Settings::Mountains(std::mem::replace(&mut *world.resource_mut(), past))
            }
            Settings::Rivers(past) => {
                Settings::Rivers(std::mem::replace(&mut *world.resource_mut(), past))
            }
            Settings::Climate(past) => {
                Settings::Climate(std::mem::replace(&mut *world.resource_mut(), past))
            }
            Settings::Deposits(past) => {
                Settings::Deposits(std::mem::replace(&mut *world.resource_mut(), past))
            }
        };
        self.ground.bring_back(world);
        Self {
            settings,
            ground: latest,
        }
    }
}
