//! What the tests of several modules share.

use std::{
    fs,
    ops::Range,
    path::{Path, PathBuf},
    time::Duration,
};

use bevy::{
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
    closing::ClosingPlugin,
    controls::ControlsPlugin,
    files::{FilesPlugin, SaveTo},
    generation::{GenerationPlugin, Work},
    history::{Change, History, HistoryPlugin},
    map::{CreateMap, MapOpened, MapPlugin, Paint, Surface, Terrain, WorldMap},
    minimap::Minimap,
    mountains::{MountainWork, MountainsPlugin},
    paint::{PaintPlugin, Stroke},
    rivers::{RiverWork, RiversPlugin},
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
            MountainsPlugin,
            RiversPlugin,
            WaterPlugin,
            HistoryPlugin,
            FilesPlugin,
            ClosingPlugin,
            ControlsPlugin,
            PaintPlugin,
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
        if world.resource::<Work>().is_done()
            && world.resource::<MountainWork>().is_done()
            && world.resource::<RiverWork>().is_done()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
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
    let mut map = app.world_mut().resource_mut::<WorldMap>();
    let mut stroke = Stroke::new(map.area());
    for index in pixels {
        let depth = map.paint_at(index).depth;
        stroke.paint(&mut map, index, Paint { surface, depth });
    }
    let mut history = app.world_mut().resource_mut::<History>();
    history.record(Change::Paint(stroke));
    app.update();
}

pub fn save(app: &mut App, path: &Path) {
    app.world_mut().trigger(SaveTo(path.to_owned()));
    app.update();
}
