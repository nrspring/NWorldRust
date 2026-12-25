//! Creating maps, saving them, and opening them again with the file dialogs of the operating
//! system.

use std::path::PathBuf;

use bevy::{
    ecs::system::{NonSendMarker, SystemParam, SystemState},
    prelude::*,
    tasks::{IoTaskPool, Task, futures::check_ready},
    window::{PrimaryWindow, RawHandleWrapper},
};
use rfd::AsyncFileDialog;
use world_view_bevy::{
    map::{self, Layer, Paint, Relief, WorldMap},
    saved_map::{EXTENSION, name_of},
    shortcuts::Shortcuts,
};

use crate::{
    TITLE,
    climate::Climate,
    deposits::Deposits,
    generation::{Continents, Work},
    ground::{GroundWork, PastGround},
    history::{Change, History},
    mountains::Mountains,
    paint::Painting,
    regions::{self, RegionWork, Regions},
    rivers::Rivers,
    saved_map::{self, PackedMap, SavedMap},
    water::Water,
};

pub struct FilesPlugin;

impl Plugin for FilesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MapFile>()
            .add_message::<FileAction>()
            .add_systems(
                Update,
                (use_shortcuts, start_actions, finish_dialog, show_title).chain(),
            )
            .add_observer(on_save_to)
            .add_observer(create_map);
    }
}

/// Asks for a new map that is entirely deep water. It replaces the one that is open.
#[derive(Event)]
pub struct CreateMap {
    pub size: UVec2,
}

/// What the user can do with files.
#[derive(Message, Clone, Copy, PartialEq, Eq)]
pub enum FileAction {
    Open,
    /// Saves to the same file as before. The first time, that is the same as `SaveAs`.
    Save,
    /// Asks where to save.
    SaveAs,
}

/// The file that belongs to the map.
#[derive(Resource, Default)]
pub struct MapFile {
    /// Is missing until the map has been saved for the first time.
    path: Option<PathBuf>,
    /// The state in the history that the file has.
    saved: Option<u64>,
    /// Why the last action didn't work.
    problem: Option<String>,
    dialog: Option<Dialog>,
}

/// A dialog that the user hasn't answered yet, or whose file is still being read. The answer
/// is empty if the user doesn't choose a file.
enum Dialog {
    Open(Task<Option<Opened>>),
    Save(Task<Option<PathBuf>>),
}

struct Opened {
    path: PathBuf,
    map: Result<SavedMap, String>,
}

/// Saves the map to a file, and remembers the file for the next time.
#[derive(Event)]
pub struct SaveTo(pub PathBuf);

impl MapFile {
    /// The name of the file without its ending.
    pub fn name(&self) -> Option<String> {
        self.path.as_deref().map(name_of)
    }

    /// Whether the file has everything that is on the map.
    pub fn is_up_to_date(&self, history: &History) -> bool {
        self.saved == Some(history.state())
    }

    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Whether the user is choosing a file, or it is still being read.
    pub fn is_busy(&self) -> bool {
        self.dialog.is_some()
    }

    /// Says what would be lost. Only fits while the file isn't up to date.
    pub fn whats_unsaved(&self) -> String {
        match self.name() {
            Some(name) => format!("{name} has changes that aren't saved."),
            None => "This map hasn't been saved yet.".into(),
        }
    }
}

#[cfg(test)]
impl MapFile {
    /// Acts as if there were a dialog to choose where to save, with a certain answer.
    pub fn ask_where_to_save(
        &mut self,
        answer: impl Future<Output = Option<PathBuf>> + Send + 'static,
    ) {
        self.dialog = Some(Dialog::Save(IoTaskPool::get().spawn(answer)));
    }
}

/// Knows whether something would be lost if the program closed now.
#[derive(SystemParam)]
pub struct Unsaved<'w> {
    map: Option<Res<'w, WorldMap>>,
    file: Res<'w, MapFile>,
    history: Res<'w, History>,
    continents: Res<'w, Continents>,
    deposits: Res<'w, Deposits>,
    painting: Res<'w, Painting>,
}

impl Unsaved<'_> {
    /// A new map with nothing on it doesn't count, because it is quickly made again.
    pub fn any(&self) -> bool {
        let Some(map) = &self.map else {
            return false;
        };
        let is_blank = self.file.path.is_none()
            && !self.continents.added
            && self.deposits.by_hand.is_empty()
            && !Layer::ALL.iter().any(|&layer| map.is_painted(layer));
        // The history only gets to know about a stroke when it is finished.
        let is_changed = self.painting.is_busy() || !self.file.is_up_to_date(&self.history);
        is_changed && !is_blank
    }
}

fn use_shortcuts(mut shortcuts: Shortcuts, mut actions: MessageWriter<FileAction>) {
    for shortcut in shortcuts.read().filter(|shortcut| !shortcut.repeat) {
        match shortcut.letter.as_str() {
            "o" => _ = actions.write(FileAction::Open),
            "s" if shortcut.shift => _ = actions.write(FileAction::SaveAs),
            "s" => _ = actions.write(FileAction::Save),
            _ => {}
        }
    }
}

fn start_actions(
    mut actions: MessageReader<FileAction>,
    mut file: ResMut<MapFile>,
    map: Option<Res<WorldMap>>,
    window: Option<Single<&RawHandleWrapper, With<PrimaryWindow>>>,
    mut commands: Commands,
    // Windows can only be used on the main thread.
    _main_thread: NonSendMarker,
) {
    for &action in actions.read() {
        // There is one dialog at a time, and nothing to save without a map.
        if file.is_busy() || (action != FileAction::Open && map.is_none()) {
            continue;
        }
        file.problem = None;
        if action == FileAction::Save
            && let Some(path) = &file.path
        {
            commands.trigger(SaveTo(path.clone()));
            continue;
        }

        let mut dialog = AsyncFileDialog::new().add_filter("World map", &[EXTENSION]);
        if let Some(window) = &window {
            // SAFETY: this system runs on the main thread.
            dialog = dialog.set_parent(&unsafe { window.get_handle() });
        }
        file.dialog = Some(if action == FileAction::Open {
            let answer = dialog.set_title("Open a map").pick_file();
            Dialog::Open(IoTaskPool::get().spawn(async move {
                let path = answer.await?.path().to_owned();
                let map = saved_map::read(&path);
                Some(Opened { path, map })
            }))
        } else {
            let name = file.name().unwrap_or("My map".into());
            let answer = dialog
                .set_title("Save the map")
                .set_file_name(format!("{name}.{EXTENSION}"))
                .save_file();
            Dialog::Save(IoTaskPool::get().spawn(async move {
                let path = answer.await?.path().to_owned();
                Some(path)
            }))
        });
    }
}

pub fn finish_dialog(mut file: ResMut<MapFile>, mut commands: Commands) {
    if !file.is_busy() {
        return;
    }
    match file.dialog.take() {
        Some(Dialog::Open(mut task)) => match check_ready(&mut task) {
            Some(Some(Opened { path, map: Ok(map) })) => {
                commands.queue(move |world: &mut World| open_map(world, map, Some(path)));
            }
            Some(Some(Opened {
                path,
                map: Err(why),
            })) => {
                file.problem = Some(format!("Couldn't open {}. {why}", name_of(&path)));
            }
            Some(None) => {}
            None => file.dialog = Some(Dialog::Open(task)),
        },
        Some(Dialog::Save(mut task)) => match check_ready(&mut task) {
            Some(Some(path)) => commands.trigger(SaveTo(path)),
            Some(None) => {}
            None => file.dialog = Some(Dialog::Save(task)),
        },
        None => {}
    }
}

/// Everything that belongs to the map on the screen.
#[derive(SystemParam)]
struct Mapped<'w> {
    map: Res<'w, WorldMap>,
    continents: Res<'w, Continents>,
    work: Res<'w, Work>,
    water: Res<'w, Water>,
    mountains: Res<'w, Mountains>,
    rivers: Res<'w, Rivers>,
    climate: Res<'w, Climate>,
    deposits: Res<'w, Deposits>,
    ground: Res<'w, GroundWork>,
    regions: Res<'w, Regions>,
    region_work: Res<'w, RegionWork>,
}

impl Mapped<'_> {
    fn pack(&self) -> PackedMap {
        PackedMap::new(
            &self.map,
            &self.continents,
            self.work.grown(),
            &self.water,
            (&self.mountains, &self.rivers, &self.climate, &self.deposits),
            PastGround::now(&self.ground, &self.map),
            (&self.regions, self.region_work.divided()),
        )
    }
}

fn on_save_to(save: On<SaveTo>, world: Mapped, history: Res<History>, mut file: ResMut<MapFile>) {
    let path = &save.0;
    let map = world.pack();
    match saved_map::write(path, &map) {
        Ok(()) => {
            file.path = Some(path.clone());
            file.saved = Some(history.state());
            file.problem = None;
        }
        Err(why) => file.problem = Some(format!("Couldn't save {}. {why}", name_of(path))),
    }
}

fn create_map(
    create: On<CreateMap>,
    continents: Res<Continents>,
    (mountains, rivers): (Res<Mountains>, Res<Rivers>),
    (climate, deposits): (Res<Climate>, Res<Deposits>),
    (water, regions): (Res<Water>, Res<Regions>),
    mut commands: Commands,
) {
    let pixels = create.size.element_product() as usize;
    let map = SavedMap {
        size: create.size,
        generated: vec![false; pixels],
        paint: vec![Paint::default(); pixels],
        // The settings stay as the user left them.
        continents: Continents {
            added: false,
            ..continents.clone()
        },
        grown: None,
        water: water.clone(),
        mountains: Mountains {
            added: false,
            ..mountains.clone()
        },
        rivers: Rivers {
            settings: rivers.settings.clone(),
            ..default()
        },
        climate: Climate {
            added: false,
            ..climate.clone()
        },
        deposits: Deposits {
            settings: deposits.settings.clone(),
            ..default()
        },
        ground: PastGround::default(),
        relief: Relief::flat(pixels),
        regions: Regions {
            added: false,
            ..regions.clone()
        },
        divided: None,
    };
    commands.queue(|world: &mut World| open_map(world, map, None));
}

/// Shows a new map, or one from a file. The user can go back to the one from before.
fn open_map(world: &mut World, map: SavedMap, path: Option<PathBuf>) {
    let is_saved = path.is_some();
    let previous = replace_map(world, map, path, None);

    let mut history = world.resource_mut::<History>();
    if let Some(previous) = previous {
        history.record(Change::Map(previous));
    }
    let state = history.state();
    if is_saved {
        world.resource_mut::<MapFile>().saved = Some(state);
    }
}

/// A map that isn't on the screen anymore, and the file that belongs to it.
pub struct ClosedMap {
    map: PackedMap,
    path: Option<PathBuf>,
    saved: Option<u64>,
}

impl ClosedMap {
    /// Shows this map again, and returns the one that was there instead.
    pub fn reopen(self, world: &mut World) -> Self {
        let map = self
            .map
            .unpack()
            .expect("it was a map before it was packed");
        replace_map(world, map, self.path, self.saved).expect("there is always a map to undo")
    }
}

/// Puts another map on the screen, and returns the one that was there, if any.
fn replace_map(
    world: &mut World,
    next: SavedMap,
    path: Option<PathBuf>,
    saved: Option<u64>,
) -> Option<ClosedMap> {
    // There is nothing to pack until the first map has been opened.
    let previous = SystemState::<Mapped>::new(world).get(world).ok();
    let previous = previous.map(|previous| previous.pack());

    let size = next.size;
    let mut map = WorldMap::new(size.x, size.y);
    map.set_layers(next.generated, next.relief, next.paint);
    map.set_shallows(next.water.shallows(next.grown.as_ref()));
    map.measure_distances();
    map::open(world, map);
    world.insert_resource(next.continents);
    world.insert_resource(next.water);
    world.insert_resource(next.mountains);
    world.insert_resource(next.rivers);
    world.insert_resource(next.climate);
    world.insert_resource(next.deposits);
    world.insert_resource(next.regions);
    world.resource_mut::<Work>().resume(next.grown);
    next.ground.resume(world);
    regions::resume(world, next.divided);

    let mut file = world.resource_mut::<MapFile>();
    file.problem = None;
    let path = std::mem::replace(&mut file.path, path);
    let saved = std::mem::replace(&mut file.saved, saved);
    previous.map(|map| ClosedMap { map, path, saved })
}

/// The title bar says which map this is, with a star if something in it isn't saved.
fn show_title(
    file: Res<MapFile>,
    unsaved: Unsaved,
    map: Option<Res<WorldMap>>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
) {
    let title = if map.is_some() {
        let name = file.name().unwrap_or("New map".into());
        let star = if unsaved.any() { "*" } else { "" };
        format!("{name}{star} - {TITLE}")
    } else {
        TITLE.into()
    };
    if window.title != title {
        window.title = title;
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path, sync::Arc};

    use bevy::ecs::system::RunSystemOnce;

    use world_view_bevy::{
        deeds::Deed,
        map::{Amount, Biome, Covering, Deposit, Depth, Form, Mineral, Surface, Terrain},
        saved_map::read,
    };

    use super::*;
    use crate::{
        by_hand::{ByHand, What},
        generation::EditContinents,
        ground::EditGround,
        history::{Direction, go},
        testing::{
            self, Folder, app, deposits, edit_climate, edit_deposits, edit_regions, paint,
            paint_cover, paint_form, save, settle, terrain,
        },
    };

    const WATER: Water = Water {
        shallow_reach: 3,
        shallow_variability: 0.8,
    };

    /// Creates a map with continents and some paint.
    fn fill(app: &mut App) {
        testing::create_map(app, UVec2::new(120, 80));
        app.world_mut()
            .run_system_once(|mut edit: EditContinents| {
                edit.apply(None, |continents| {
                    continents.added = true;
                    continents.settings.seed = 1234;
                    continents.settings.land = 0.37;
                });
            })
            .unwrap();
        app.world_mut()
            .run_system_once(|mut edit: EditGround| {
                edit.mountains(None, |mountains| {
                    mountains.added = true;
                    mountains.settings.seed = 77;
                    mountains.settings.mountains = 0.3;
                });
            })
            .unwrap();
        app.world_mut()
            .run_system_once(|mut edit: EditGround| {
                edit.rivers(None, |rivers| {
                    rivers.added = true;
                    rivers.settings.seed = 99;
                    rivers.settings.lakes = 20;
                    rivers.by_hand.push(ByHand {
                        x: 60,
                        y: 40,
                        what: What::Lake { width: 12 },
                    });
                });
            })
            .unwrap();
        settle(app);
        edit_climate(app, None, |climate| {
            climate.added = true;
            climate.settings.seed = 55;
            climate.settings.forests = 0.45;
        });
        paint(app, 4800..4830, Surface::Land);
        paint(app, 4830..4850, Surface::Water);
        let map = app.world().resource::<WorldMap>();
        let land: Vec<usize> = (0..9600).filter(|&index| map.is_land(index)).collect();
        for (part, form) in land.chunks(land.len() / 9).zip([
            Form::Mountains,
            Form::Lowland,
            Form::Hills,
            Form::Pass,
        ]) {
            paint_form(app, part.iter().copied(), form);
        }
        let covers: [fn(Paint) -> Paint; 5] = [
            |paint| with_biome(paint, Biome::Grassland),
            |paint| with_biome(paint, Biome::Desert),
            |paint| with_biome(paint, Biome::Snow),
            |paint| with_woods(paint, true),
            |paint| with_woods(paint, false),
        ];
        for (part, change) in land.chunks(land.len() / 12).zip(covers) {
            paint_cover(app, part.iter().copied(), change);
        }
        edit_deposits(app, None, |deposits| {
            deposits.added = true;
            deposits.settings.seed = 33;
            deposits.settings.richness.iron = 0.8;
            deposits.by_hand.push(Deed::Place(Deposit {
                mineral: Mineral::Oil,
                amount: Amount::Large,
                x: 5,
                y: 5,
            }));
        });
        *app.world_mut().resource_mut::<Water>() = WATER;
        let mut map = app.world_mut().resource_mut::<WorldMap>();
        for (pixels, depth) in [(100..160, Depth::Shallow), (4830..4840, Depth::Deep)] {
            for index in pixels {
                let paint = map.paint_at(index);
                map.set_paint(index, Paint { depth, ..paint });
            }
        }
        app.update();
        edit_regions(app, None, |regions| {
            regions.added = true;
            regions.settings.seed = 44;
            regions.settings.land = 0.2;
        });
    }

    fn with_biome(paint: Paint, biome: Biome) -> Paint {
        Paint {
            biome: Some(biome),
            ..paint
        }
    }

    fn with_woods(paint: Paint, is_there: bool) -> Paint {
        Paint {
            woods: Some(is_there),
            ..paint
        }
    }

    fn covers(app: &App) -> Vec<Covering> {
        let map = app.world().resource::<WorldMap>();
        let pixels = 0..map.elevations().len();
        pixels.map(|index| map.cover_at(index)).collect()
    }

    fn open(app: &mut App, path: &Path) {
        let map = saved_map::read(path).unwrap();
        open_map(app.world_mut(), map, Some(path.to_owned()));
        app.update();
    }

    fn title(app: &mut App) -> String {
        let world = app.world_mut();
        let window = world.query::<&Window>().single(world).unwrap();
        window.title.clone()
    }

    /// Checks that programs that only show maps, which skip the settings, see the same map.
    fn check_other_programs(path: &Path, original: &WorldMap) {
        let map = read(path).unwrap();
        assert_eq!(map.area(), original.area());
        assert!(map.terrain(map.area()).eq(original.terrain(map.area())));
        assert!(map.elevations() == original.elevations());
        let looks = |map: &WorldMap, index| (map.cover_at(index), map.fresh_at(index));
        let mut pixels = 0..map.elevations().len();
        assert!(pixels.all(|index| looks(&map, index) == looks(original, index)));
        assert!(map.generated() == original.generated() && map.paint() == original.paint());
        assert!(map.deposits().eq(original.deposits()));
        assert!(map.shallows() == original.shallows());
        assert!(map.regions() == original.regions());
    }

    #[test]
    fn a_map_comes_back_exactly_as_it_was() {
        let folder = Folder::new("round-trip");
        let path = folder.0.join("Old world.worldmap");
        let mut first = app();
        fill(&mut first);
        save(&mut first, &path);
        assert_eq!(first.world().resource::<MapFile>().problem(), None);
        check_other_programs(&path, first.world().resource());

        let mut second = app();
        open(&mut second, &path);
        let regions = |app: &App| app.world().resource::<WorldMap>().regions().clone();
        let opened = regions(&second);
        settle(&mut second);
        // They are as they were, instead of having been made again.
        assert!(Arc::ptr_eq(&opened, &regions(&second)));
        assert!(!opened.is_empty() && opened == regions(&first));
        let wanted = |app: &App| app.world().resource::<Regions>().clone();
        assert!(wanted(&second).added);
        assert_eq!(wanted(&second), wanted(&first));
        let settings = |app: &App| app.world().resource::<Continents>().settings.clone();
        let elevations = |app: &App| app.world().resource::<WorldMap>().elevations().to_vec();
        assert_eq!(terrain(&second), terrain(&first));
        assert!(terrain(&second).contains(&Terrain::ShallowWater));
        assert!(terrain(&second).contains(&Terrain::Mountains));
        assert_eq!(elevations(&second), elevations(&first));
        let mountains = |app: &App| app.world().resource::<Mountains>().clone();
        assert_eq!(mountains(&second), mountains(&first));
        let ground = second.world().resource::<GroundWork>().ground();
        assert!(ground.raised.is_some() && ground.molded.is_some() && ground.laid.is_some());
        assert!(terrain(&second).contains(&Terrain::FreshWater));
        let rivers = |app: &App| app.world().resource::<Rivers>().clone();
        assert_eq!(rivers(&second), rivers(&first));
        let shores = |app: &App| {
            let map = app.world().resource::<WorldMap>();
            let pixels = 0..map.elevations().len();
            pixels.map(|index| map.fresh_at(index)).collect::<Vec<_>>()
        };
        assert_eq!(shores(&second), shores(&first));
        let climate = |app: &App| app.world().resource::<Climate>().clone();
        assert!(climate(&second).added);
        assert_eq!(climate(&second), climate(&first));
        assert!(covers(&second) == covers(&first));
        assert!(covers(&second).iter().any(|cover| cover.is_wooded));
        let wanted = |app: &App| app.world().resource::<Deposits>().clone();
        assert!(wanted(&second).added);
        assert_eq!(wanted(&second), wanted(&first));
        assert!(deposits(&second).len() > 3);
        assert_eq!(deposits(&second), deposits(&first));
        assert_eq!(*second.world().resource::<Water>(), WATER);
        assert_eq!(settings(&second), settings(&first));
        assert!(second.world().resource::<Work>().grown().is_some());

        // The paint is still on top of the land instead of having become part of it.
        for app in [&mut first, &mut second] {
            let mut map = app.world_mut().resource_mut::<WorldMap>();
            for index in 0..map.index(0, map.height()) {
                map.set_paint(index, Paint::default());
            }
            settle(app);
        }
        assert_eq!(terrain(&second), terrain(&first));
        assert!(covers(&second) == covers(&first));
        assert!(covers(&second).iter().any(|cover| cover.is_wooded));

        // The same settings still make the same continents.
        second.world_mut().resource_mut::<Work>().resume(None);
        settle(&mut second);
        assert_eq!(terrain(&second), terrain(&first));
    }

    #[test]
    fn the_title_says_whether_everything_is_saved() {
        let folder = Folder::new("title");
        let path = folder.0.join("Old world.worldmap");
        let (saved, changed) = (
            format!("Old world - {TITLE}"),
            format!("Old world* - {TITLE}"),
        );
        let blank = format!("New map - {TITLE}");
        let mut app = app();
        assert_eq!(title(&mut app), TITLE);
        testing::create_map(&mut app, UVec2::splat(100));
        assert_eq!(title(&mut app), blank);
        fill(&mut app);
        assert_eq!(title(&mut app), format!("New map* - {TITLE}"));

        save(&mut app, &path);
        assert_eq!(title(&mut app), saved);
        paint(&mut app, 0..5, Surface::Land);
        assert_eq!(title(&mut app), changed);

        // Undoing that leads back to what was saved, and undoing more leads away from it.
        for expected in [&saved, &changed] {
            go(app.world_mut(), Direction::Undo);
            app.update();
            assert_eq!(&title(&mut app), expected);
        }
        // This is another change than the one that was saved.
        paint(&mut app, 10..15, Surface::Land);
        assert_eq!(title(&mut app), changed);

        open(&mut app, &path);
        settle(&mut app);
        assert_eq!(title(&mut app), saved);

        // A new map must not end up in the old file.
        testing::create_map(&mut app, UVec2::splat(100));
        assert_eq!(title(&mut app), blank);
        assert_eq!(app.world().resource::<MapFile>().name(), None);
        for expected in [&saved, &changed] {
            go(app.world_mut(), Direction::Undo);
            app.update();
            assert_eq!(&title(&mut app), expected);
        }
    }

    #[test]
    fn saving_again_goes_to_the_same_file() {
        let folder = Folder::new("again");
        let path = folder.0.join("Old world.worldmap");
        let mut app = app();
        fill(&mut app);
        save(&mut app, &path);
        let before = fs::read(&path).unwrap();

        paint(&mut app, 0..5, Surface::Land);
        app.world_mut().write_message(FileAction::Save);
        app.update();
        assert_ne!(fs::read(&path).unwrap(), before);
        assert!(app.world().resource::<MapFile>().dialog.is_none());
        // Nothing else is left behind.
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 1);
    }

    #[test]
    fn a_map_that_cannot_be_saved_still_counts_as_unsaved() {
        let folder = Folder::new("failure");
        let mut app = app();
        fill(&mut app);
        save(&mut app, &folder.0.join("missing folder/map.worldmap"));

        let file = app.world().resource::<MapFile>();
        assert!(file.problem().unwrap().starts_with("Couldn't save map."));
        assert!(!file.is_up_to_date(app.world().resource::<History>()));
        assert_eq!(file.name(), None);
    }

    #[test]
    fn there_is_nothing_to_save_without_a_map() {
        let mut app = app();
        app.world_mut().write_message(FileAction::Save);
        app.world_mut().write_message(FileAction::SaveAs);
        app.update();
        assert!(app.world().resource::<MapFile>().dialog.is_none());
    }
}
