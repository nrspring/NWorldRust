//! Opening maps, with the file dialog of the operating system or right at the start.

use std::path::PathBuf;

use bevy::{
    ecs::system::NonSendMarker,
    prelude::*,
    tasks::{IoTaskPool, Task, futures::check_ready},
    window::{PrimaryWindow, RawHandleWrapper},
};
use rfd::AsyncFileDialog;
use world_view_bevy::{
    map::{self, WorldMap},
    saved_map::{self, EXTENSION, name_of},
    shortcuts::Shortcuts,
};

use crate::TITLE;

pub struct FilesPlugin;

impl Plugin for FilesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MapFile>()
            .add_message::<ChooseMap>()
            .add_systems(Startup, open_first_map)
            .add_systems(Update, (use_shortcut, choose_map, finish_opening).chain());
    }
}

/// Lets the user choose another map.
#[derive(Message)]
pub struct ChooseMap;

/// The file that is being opened, or that couldn't be.
#[derive(Resource, Default)]
pub struct MapFile {
    opening: Option<Opening>,
    problem: Option<String>,
}

enum Opening {
    /// The user is still choosing. The answer is empty if they don't want any of the files.
    Choosing(Task<Option<PathBuf>>),
    Reading {
        /// What the map is called.
        name: String,
        map: Task<Result<WorldMap, String>>,
    },
}

impl MapFile {
    /// What the map is called that is being opened, if any is.
    pub fn opening(&self) -> Option<&str> {
        match &self.opening {
            Some(Opening::Reading { name, .. }) => Some(name),
            _ => None,
        }
    }

    /// Why the last one couldn't be opened.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    fn read(&mut self, path: PathBuf) {
        self.opening = Some(Opening::Reading {
            name: name_of(&path),
            map: IoTaskPool::get().spawn(async move { saved_map::read(&path) }),
        });
    }
}

fn open_first_map(mut file: ResMut<MapFile>) {
    if let Some(path) = std::env::args_os().nth(1) {
        file.read(path.into());
    }
}

fn use_shortcut(mut shortcuts: Shortcuts, mut choices: MessageWriter<ChooseMap>) {
    for shortcut in shortcuts.read() {
        if shortcut.letter == "o" && !shortcut.repeat {
            choices.write(ChooseMap);
        }
    }
}

fn choose_map(
    mut choices: MessageReader<ChooseMap>,
    mut file: ResMut<MapFile>,
    window: Option<Single<&RawHandleWrapper, With<PrimaryWindow>>>,
    // Windows can only be used on the main thread.
    _main_thread: NonSendMarker,
) {
    // There is one dialog at a time.
    if choices.read().count() == 0 || file.opening.is_some() {
        return;
    }
    let mut dialog = AsyncFileDialog::new()
        .set_title("Open a map")
        .add_filter("World map", &[EXTENSION]);
    if let Some(window) = &window {
        // SAFETY: this system runs on the main thread.
        dialog = dialog.set_parent(&unsafe { window.get_handle() });
    }
    let answer = dialog.pick_file();
    file.problem = None;
    file.opening = Some(Opening::Choosing(
        IoTaskPool::get().spawn(async { Some(answer.await?.path().to_owned()) }),
    ));
}

fn finish_opening(
    mut file: ResMut<MapFile>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
    mut commands: Commands,
) {
    match file.opening.take() {
        Some(Opening::Choosing(mut answer)) => match check_ready(&mut answer) {
            Some(Some(path)) => file.read(path),
            Some(None) => {}
            None => file.opening = Some(Opening::Choosing(answer)),
        },
        Some(Opening::Reading { name, mut map }) => match check_ready(&mut map) {
            Some(Ok(map)) => {
                window.title = format!("{name} - {TITLE}");
                commands.queue(|world: &mut World| map::open(world, map));
            }
            Some(Err(why)) => file.problem = Some(format!("Couldn't open {name}. {why}")),
            None => file.opening = Some(Opening::Reading { name, map }),
        },
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, thread, time::Duration};

    use world_view_bevy::map::MapPlugin;

    use super::*;

    /// A small map with nothing but water, as the first version of the generator saved it.
    const SMALL: &str = r#"{
        "format": 1, "width": 100, "height": 80,
        "generated_land": [8000], "painted_land": [8000], "painted_water": [8000]
    }"#;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((TaskPoolPlugin::default(), MapPlugin))
            .init_resource::<MapFile>()
            .add_systems(Update, finish_opening);
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app
    }

    /// Opens a file with this in it, and returns the title of the window after that.
    fn open(app: &mut App, name: &str, content: &str) -> String {
        let folder = std::env::temp_dir().join(format!("playground-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join(format!("{name}.{EXTENSION}"));
        fs::write(&path, content).unwrap();
        app.world_mut().resource_mut::<MapFile>().read(path);
        assert_eq!(file(app).opening(), Some(name));
        while file(app).opening.is_some() {
            thread::sleep(Duration::from_millis(1));
            app.update();
        }
        fs::remove_dir_all(&folder).unwrap();
        let world = app.world_mut();
        let window = world.query::<&Window>().single(world).unwrap();
        window.title.clone()
    }

    fn file(app: &App) -> &MapFile {
        app.world().resource()
    }

    #[test]
    fn a_map_stays_open_when_another_one_is_damaged() {
        let mut app = app();
        let title = format!("Small - {TITLE}");
        assert_eq!(open(&mut app, "Small", SMALL), title);
        assert_eq!(file(&app).problem(), None);

        assert_eq!(open(&mut app, "Broken", "{}"), title);
        assert!(file(&app).problem().unwrap().contains("Broken"));
        let map = app.world().resource::<WorldMap>();
        assert_eq!(map.area().size(), UVec2::new(100, 80));
    }
}
