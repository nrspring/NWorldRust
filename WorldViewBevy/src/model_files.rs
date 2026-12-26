//! The folder with the models that can be put on the map. Each one is a `.glb` file, which
//! Blender and other programs can export.
//!
//! What is in the folder can change at any time. New files show up by themselves, and a model
//! that is exported again changes wherever it is on the map. A program can also use a folder of
//! its own, which it may only know about later, and bring some models along that aren't in there.

use std::{
    collections::{BTreeMap, HashMap},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, PoisonError, RwLock},
    time::{Duration, SystemTime},
};

use bevy::{
    asset::{
        AssetLoadError, AssetLoadFailedEvent, AssetPath,
        io::{AssetReader, AssetReaderError, AssetSourceBuilder, PathStream, Reader, VecReader},
    },
    gltf::{GltfError, GltfLoaderSettings},
    prelude::*,
    tasks::{IoTaskPool, Task, futures::check_ready},
    time::common_conditions::on_real_timer,
};

/// What the names of the files end with.
const EXTENSION: &str = "glb";

/// What the folder is called, unless the program uses another one. It is next to the program, or
/// next to this library as long as the program is being worked on.
const FOLDER: &str = "Models";

/// What the paths of the files start with, for Bevy.
const SOURCE: &str = "models";

/// How often the program looks for changes in the folder.
const PAUSE: Duration = Duration::from_secs(1);

/// Has to be added before Bevy's own plugins. They want to know about all folders with files
/// from the start.
pub struct ModelFilesPlugin;

impl Plugin for ModelFilesPlugin {
    fn build(&self, app: &mut App) {
        let files = ModelFiles::new(folder());
        let shared = files.shared.clone();
        let reader = move || Box::new(FolderReader(shared.clone())) as Box<_>;
        app.register_asset_source(SOURCE, AssetSourceBuilder::new(reader))
            .insert_resource(files)
            .add_systems(
                Update,
                (
                    look_for_changes.run_if(on_real_timer(PAUSE)),
                    note_changes,
                    note_problems,
                )
                    .chain(),
            );
    }
}

fn folder() -> PathBuf {
    let program = std::env::current_exe().unwrap_or_default();
    let beside = program.with_file_name(FOLDER);
    if beside.is_dir() {
        return beside;
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).with_file_name(FOLDER)
}

/// What Bevy reads the files from. The folder can be another one later.
type Shared = Arc<RwLock<Source>>;

#[derive(Default)]
struct Source {
    folder: PathBuf,
    /// The files that the program brings along, for models that aren't in the folder.
    own: HashMap<PathBuf, &'static [u8]>,
}

/// Reads files for Bevy. Its own reader always stays with the same folder.
struct FolderReader(Shared);

impl AssetReader for FolderReader {
    async fn read<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        let source = self.0.read().unwrap_or_else(PoisonError::into_inner);
        let (file, own) = (source.folder.join(path), source.own.get(path).copied());
        drop(source);
        match fs::read(&file) {
            Ok(content) => Ok(VecReader::new(content)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let own = own.map(|content| VecReader::new(content.to_vec()));
                own.ok_or(AssetReaderError::NotFound(file))
            }
            Err(error) => Err(error.into()),
        }
    }

    // There is nothing but the models themselves.
    async fn read_meta<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        Err::<VecReader, _>(AssetReaderError::NotFound(path.into()))
    }

    async fn read_directory<'a>(
        &'a self,
        path: &'a Path,
    ) -> Result<Box<PathStream>, AssetReaderError> {
        Err(AssetReaderError::NotFound(path.into()))
    }

    async fn is_directory<'a>(&'a self, _: &'a Path) -> Result<bool, AssetReaderError> {
        Ok(false)
    }
}

/// When a file was last written, and how long it is.
type Version = (SystemTime, u64);

/// The models in a folder by their names, which are those of the files without the ending.
type Found = BTreeMap<String, Version>;

/// The models that there are.
#[derive(Resource)]
pub struct ModelFiles {
    folder: PathBuf,
    /// The same folder, and what the program brings along.
    shared: Shared,
    found: Found,
    /// Finds out what there is now.
    looking: Option<Task<Found>>,
    /// All that have been used so far. They stay in memory.
    loaded: HashMap<String, Handle<Gltf>>,
    /// Why some of them can't be used.
    problems: HashMap<String, String>,
}

impl ModelFiles {
    /// Looks into a folder.
    pub fn new(folder: PathBuf) -> Self {
        Self {
            found: look_into(&folder).unwrap_or_default(),
            shared: Arc::new(RwLock::new(Source {
                folder: folder.clone(),
                ..default()
            })),
            folder,
            looking: None,
            loaded: HashMap::new(),
            problems: HashMap::new(),
        }
    }

    /// Uses the models in another folder from now on. That is only possible until the first one of
    /// them is shown.
    pub fn use_folder(&mut self, folder: PathBuf) {
        let mut shared = self.shared.write().unwrap_or_else(PoisonError::into_inner);
        shared.folder.clone_from(&folder);
        drop(shared);
        let shared = self.shared.clone();
        *self = Self {
            shared,
            ..Self::new(folder)
        };
    }

    /// Brings a model along, with what would be in its file. If there is one with this name in the
    /// folder, that one counts.
    pub fn bring(&mut self, name: &str, content: &'static [u8]) {
        let mut shared = self.shared.write().unwrap_or_else(PoisonError::into_inner);
        shared.own.insert(file_of(name), content);
    }

    /// Where the files are.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The names of all models, in alphabetical order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.found.keys().map(String::as_str)
    }

    /// Why a model can't be shown, if it can't.
    pub fn problem(&self, name: &str) -> Option<&str> {
        self.problems.get(name).map(String::as_str)
    }

    /// Reads the file of a model, unless that has been done before.
    pub(crate) fn load(&mut self, name: &str, assets: &AssetServer) -> &Handle<Gltf> {
        self.loaded.entry(name.into()).or_insert_with(|| {
            assets
                .load_builder()
                .with_settings(|settings: &mut GltfLoaderSettings| {
                    // The world has its own.
                    settings.load_cameras = false;
                    settings.load_lights = false;
                })
                .load(path_of(name))
        })
    }
}

fn file_of(name: &str) -> PathBuf {
    format!("{name}.{EXTENSION}").into()
}

fn path_of(name: &str) -> AssetPath<'static> {
    AssetPath::from_path_buf(file_of(name)).with_source(SOURCE)
}

/// Finds the models in a folder. There are none if there is no such folder.
fn look_into(folder: &Path) -> io::Result<Found> {
    let mut found = Found::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let is_model = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION));
        // It can be gone already, or still be locked by the program that writes it.
        if is_model
            && let Some(name) = path.file_stem().and_then(|name| name.to_str())
            && let Ok(about) = fs::metadata(&path)
            && about.is_file()
        {
            let written = about.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            found.insert(name.into(), (written, about.len()));
        }
    }
    Ok(found)
}

fn look_for_changes(mut files: ResMut<ModelFiles>) {
    let files = files.bypass_change_detection();
    if files.looking.is_none() {
        let folder = files.folder.clone();
        let look = async move { look_into(&folder).unwrap_or_default() };
        files.looking = Some(IoTaskPool::get().spawn(look));
    }
}

fn note_changes(mut files: ResMut<ModelFiles>, assets: Res<AssetServer>) {
    let looking = &mut files.bypass_change_detection().looking;
    let Some(found) = looking.as_mut().and_then(check_ready) else {
        return;
    };
    *looking = None;
    if found == files.found {
        return;
    }
    let files = &mut *files;
    for (name, version) in &found {
        if files.found.get(name).is_some_and(|it| it != version) && files.loaded.contains_key(name)
        {
            // If it is only half written, there will soon be another change.
            assets.reload(path_of(name));
        }
    }
    files.found = found;
}

fn note_problems(
    mut files: ResMut<ModelFiles>,
    mut failures: MessageReader<AssetLoadFailedEvent<Gltf>>,
    mut events: MessageReader<AssetEvent<Gltf>>,
    contents: Res<Assets<Gltf>>,
) {
    if failures.is_empty() && events.is_empty() {
        return;
    }
    let files = &mut *files;
    let name_of = |id: AssetId<Gltf>| {
        let mut loaded = files.loaded.iter();
        loaded.find_map(|(name, handle)| (handle.id() == id).then(|| name.clone()))
    };
    for event in events.read() {
        if let AssetEvent::Added { id } | AssetEvent::Modified { id } = *event
            && let Some(name) = name_of(id)
        {
            if contents.get(id).is_some_and(|it| it.meshes.is_empty()) {
                let problem = "There is nothing to see in its file.";
                files.problems.insert(name, problem.into());
            } else {
                files.problems.remove(&name);
            }
        }
    }
    for failure in failures.read() {
        if let Some(name) = name_of(failure.id) {
            files.problems.insert(name, explain(&failure.error));
        }
    }
}

/// What the user can do about a file that can't be used.
fn explain(error: &AssetLoadError) -> String {
    let AssetLoadError::AssetLoaderError(error) = error else {
        return "Its file can't be read.".into();
    };
    let error = error.error();
    let words = error.to_string();
    let is_about_pictures = matches!(
        error.downcast_ref(),
        Some(GltfError::ImageError(_) | GltfError::InvalidImageMimeType(_))
    );
    if is_about_pictures || words.contains("EXT_texture") {
        "Its pictures have to be PNG files. Save them as PNG in Blender, and export the model \
        again with Material > Images > Automatic."
            .into()
    } else if words.contains("Unsupported extension") {
        "It uses something that isn't supported. Export it from Blender again, without compression."
            .into()
    } else {
        // There can be a lot of details after the first line.
        let why = words.lines().next().unwrap_or_default();
        let why = why.trim_start_matches("invalid glTF file: ");
        format!("Its file is damaged, or isn't a .glb file: {why}.")
    }
}

#[cfg(test)]
mod tests {
    use bevy::tasks::block_on;

    use super::*;

    #[test]
    fn only_finds_models() {
        let folder = std::env::temp_dir().join(format!("models-{}", std::process::id()));
        assert!(look_into(&folder).is_err());
        fs::create_dir_all(folder.join("folder.glb")).unwrap();
        for (file, length) in [
            ("oil_derrick.glb", 3),
            ("House.GLB", 5),
            ("house.blend", 7),
            ("notes", 1),
        ] {
            fs::write(folder.join(file), vec![0; length]).unwrap();
        }
        let files = ModelFiles::new(folder.clone());
        assert_eq!(files.names().collect::<Vec<_>>(), ["House", "oil_derrick"]);
        assert_eq!(files.found["House"].1, 5);

        let before = look_into(&folder).unwrap();
        assert_eq!(before, files.found);
        fs::write(folder.join("House.GLB"), "changed").unwrap();
        let after = look_into(&folder).unwrap();
        assert_ne!(before["House"], after["House"]);
        assert_eq!(before["oil_derrick"], after["oil_derrick"]);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn reads_from_the_folder_that_is_in_use() {
        let folder = std::env::temp_dir().join(format!("other-models-{}", std::process::id()));
        let folders = ["one", "other"].map(|name| folder.join(name));
        for (folder, name) in folders.iter().zip(["house", "mill"]) {
            fs::create_dir_all(folder).unwrap();
            fs::write(folder.join(format!("{name}.glb")), name).unwrap();
        }
        let [one, other] = folders;
        let mut files = ModelFiles::new(one);
        // Bevy got its reader long before.
        let reader = FolderReader(files.shared.clone());
        let read = |name: &str| {
            block_on(async {
                let mut content = Vec::new();
                let mut file = reader.read(Path::new(name)).await?;
                file.read_to_end(&mut content).await?;
                Ok::<_, AssetReaderError>(String::from_utf8(content).unwrap())
            })
        };
        assert_eq!(read("house.glb").unwrap(), "house");
        files.use_folder(other.clone());
        assert_eq!(files.folder(), other);
        assert_eq!(files.names().collect::<Vec<_>>(), ["mill"]);
        assert_eq!(read("mill.glb").unwrap(), "mill");
        assert!(matches!(
            read("house.glb"),
            Err(AssetReaderError::NotFound(_))
        ));
        fs::remove_dir_all(&folder).unwrap();
    }
}
