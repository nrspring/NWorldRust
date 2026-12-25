//! What the tests of several modules share.

use std::{
    fs,
    ops::Range,
    path::{Path, PathBuf},
    time::Duration,
};

use bevy::{
    ecs::system::RunSystemOnce,
    input::{
        keyboard::KeyboardInput,
        mouse::{AccumulatedMouseScroll, MouseScrollPixelsPerLine},
    },
    prelude::*,
    tasks::{AsyncComputeTaskPool, IoTaskPool, TaskPool},
    ui::RelativeCursorPosition,
    window::{PrimaryWindow, WindowCloseRequested},
};

use crate::{
    camera::Viewpoint,
    climate::Climate,
    closing::ClosingPlugin,
    controls::ControlsPlugin,
    files::{FilesPlugin, SaveTo},
    generation::{Continents, EditContinents, GenerationPlugin, Work},
    ground::{EditGround, GroundPlugin, GroundWork},
    history::{Change, Direction, History, HistoryPlugin, go},
    map::{
        CreateMap, Elevation, Form, Layer, MapChanged, MapOpened, MapPlugin, Paint, Surface,
        Terrain, WorldMap,
    },
    minimap::Minimap,
    mountains::Mountains,
    paint::{PaintPlugin, Stroke},
    river_tools::RiverToolsPlugin,
    rivers::Rivers,
    water::WaterPlugin,
    widgets::CoversMap,
};

/// Everything except for what is drawn, with a window but without a map.
pub fn app() -> App {
    AsyncComputeTaskPool::get_or_init(TaskPool::new);
    IoTaskPool::get_or_init(TaskPool::new);
    let mut app = App::new();
    app.init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<AccumulatedMouseScroll>()
        .init_resource::<MouseScrollPixelsPerLine>()
        .init_resource::<Time>()
        .add_message::<KeyboardInput>()
        .add_message::<WindowCloseRequested>()
        .add_plugins((
            MapPlugin,
            GenerationPlugin,
            GroundPlugin,
            WaterPlugin,
            HistoryPlugin,
            FilesPlugin,
            ClosingPlugin,
            ControlsPlugin,
            PaintPlugin,
            RiverToolsPlugin,
        ))
        // The camera does this otherwise.
        .add_observer(|opened: On<MapOpened>, mut commands: Commands| {
            let size = opened.size.as_vec2();
            commands.insert_resource(Viewpoint::new(size, size));
        });
    app.world_mut().spawn((Window::default(), PrimaryWindow));
    app.world_mut()
        .spawn((Minimap, RelativeCursorPosition::default(), Node::default()));
    app.world_mut().spawn((CoversMap, Node::default()));
    app.update();
    app
}

pub fn create_map(app: &mut App, size: UVec2) {
    app.world_mut().trigger(CreateMap { size });
    settle(app);
}

/// Runs frames until the continents and everything on them are as they should be.
pub fn settle(app: &mut App) {
    loop {
        app.update();
        let world = app.world();
        if world.resource::<Work>().is_done() && world.resource::<GroundWork>().is_done() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Changes the continents, and waits until they are there.
pub fn edit_continents(app: &mut App, change: fn(&mut Continents)) {
    app.world_mut()
        .run_system_once(move |mut edit: EditContinents| edit.apply(None, change))
        .unwrap();
    settle(app);
}

/// The same for mountains. The change can be made with a slider.
pub fn edit_mountains(app: &mut App, slider: Option<Entity>, change: fn(&mut Mountains)) {
    app.world_mut()
        .run_system_once(move |mut edit: EditGround| edit.mountains(slider, change))
        .unwrap();
    settle(app);
}

/// The same for lakes and rivers.
pub fn edit_rivers(app: &mut App, slider: Option<Entity>, change: impl FnOnce(&mut Rivers)) {
    let mut wanted = app.world().resource::<Rivers>().clone();
    change(&mut wanted);
    app.world_mut()
        .run_system_once(move |mut edit: EditGround| {
            edit.rivers(slider, |rivers| rivers.clone_from(&wanted));
        })
        .unwrap();
    settle(app);
}

/// The same for the climate and the forests.
pub fn edit_climate(app: &mut App, slider: Option<Entity>, change: fn(&mut Climate)) {
    app.world_mut()
        .run_system_once(move |mut edit: EditGround| edit.climate(slider, change))
        .unwrap();
    settle(app);
}

/// Undoes or redoes a change, and waits for whatever is still missing then.
pub fn step(app: &mut App, direction: Direction) {
    go(app.world_mut(), direction);
    settle(app);
}

/// What the whole map is made of and how high it is.
pub type Looks = (Vec<Terrain>, Vec<Elevation>);

pub fn looks(app: &App) -> Looks {
    let elevations = app.world().resource::<WorldMap>().elevations().to_vec();
    (terrain(app), elevations)
}

/// What the whole map is made of.
pub fn terrain(app: &App) -> Vec<Terrain> {
    let map = app.world().resource::<WorldMap>();
    map.terrain(map.area()).collect()
}

/// A folder that is removed with everything in it when a test is done.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(test: &str) -> Self {
        let name = format!("world-generator-{test}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
    }
}

/// Paints some pixels as one stroke.
pub fn paint(app: &mut App, pixels: Range<usize>, surface: Surface) {
    let change = |before| Paint { surface, ..before };
    paint_layer(app, Layer::Surface, pixels, change);
    app.update();
}

/// The same for what the land is like. Waits until the ground is, too.
pub fn paint_form(app: &mut App, pixels: impl IntoIterator<Item = usize>, form: Form) {
    let change = |before| Paint { form, ..before };
    paint_layer(app, Layer::Form, pixels, change);
    settle(app);
}

/// The same for what covers the land.
pub fn paint_cover(
    app: &mut App,
    pixels: impl IntoIterator<Item = usize>,
    change: fn(Paint) -> Paint,
) {
    paint_layer(app, Layer::Cover, pixels, change);
    settle(app);
}

fn paint_layer(
    app: &mut App,
    layer: Layer,
    pixels: impl IntoIterator<Item = usize>,
    change: impl Fn(Paint) -> Paint,
) {
    let (map, work) = (app.world().resource(), app.world().resource());
    let area = WorldMap::area(map);
    let mut stroke = Stroke::start(area, layer, work, map);
    let mut map = app.world_mut().resource_mut::<WorldMap>();
    for index in pixels {
        let paint = change(map.paint_at(index));
        stroke.paint(&mut map, index, paint);
    }
    let mut history = app.world_mut().resource_mut::<History>();
    history.record(Change::Paint(stroke));
    app.world_mut().write_message(MapChanged { area });
}

pub fn save(app: &mut App, path: &Path) {
    app.world_mut().trigger(SaveTo(path.to_owned()));
    app.update();
}
