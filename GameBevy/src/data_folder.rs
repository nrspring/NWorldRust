//! What is in the folder with the data of the game. It is separate from the program, and the player
//! can have several of them.

use std::path::{Path, PathBuf};

/// Where the map is, from the data folder.
const MAP: [&str; 3] = ["Assets", "Map", "map.worldmap"];

/// Where the models are.
const MODELS: [&str; 2] = ["Assets", "Models"];

/// Where the game saves what happens in it. This doesn't have to be there.
const SAVES: &str = "Saves";

pub fn map(folder: &Path) -> PathBuf {
    folder.join(PathBuf::from_iter(MAP))
}

pub fn models(folder: &Path) -> PathBuf {
    folder.join(PathBuf::from_iter(MODELS))
}

pub fn saves(folder: &Path) -> PathBuf {
    folder.join(SAVES)
}

/// What has to be in it, in words.
pub fn contents() -> String {
    let [map, models] = [PathBuf::from_iter(MAP), PathBuf::from_iter(MODELS)];
    format!(
        "It has the map in {} and the models in {}.",
        map.display(),
        models.display()
    )
}

/// Why the game can't use a folder, if it can't.
pub fn problem(folder: &Path) -> Option<String> {
    if !folder.is_dir() {
        return Some("This folder can't be found.".into());
    }
    if !map(folder).is_file() {
        let map = PathBuf::from_iter(MAP);
        return Some(format!(
            "There is no map in this folder. It has to be {}.",
            map.display()
        ));
    }
    if !models(folder).is_dir() {
        let models = PathBuf::from_iter(MODELS);
        return Some(format!(
            "There are no models in this folder. They have to be in {}.",
            models.display()
        ));
    }
    None
}

#[cfg(test)]
pub mod tests {
    use std::fs;

    use super::*;

    /// A folder that is removed when this is dropped.
    pub struct Folder(pub PathBuf);

    impl Folder {
        pub fn new(name: &str) -> Self {
            let name = format!("nworld-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        /// Another one in it that has everything that the game needs, with this as the map.
        pub fn with_data(&self, name: &str, content: &str) -> PathBuf {
            let folder = self.0.join(name);
            fs::create_dir_all(map(&folder).parent().unwrap()).unwrap();
            fs::create_dir_all(models(&folder)).unwrap();
            fs::write(map(&folder), content).unwrap();
            folder
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn says_what_is_missing() {
        let folder = Folder::new("missing");
        let data = folder.with_data("data", "");
        assert_eq!(problem(&data), None);
        fs::remove_dir(models(&data)).unwrap();
        assert!(problem(&data).unwrap().contains("no models"));
        fs::remove_file(map(&data)).unwrap();
        assert!(problem(&data).unwrap().contains("no map"));
        fs::remove_dir_all(&data).unwrap();
        assert!(problem(&data).unwrap().contains("can't be found"));
    }
}
