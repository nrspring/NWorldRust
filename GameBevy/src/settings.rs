//! What the game remembers from one time to the next. It is in a file outside of the data folder,
//! because it says where that is.

use std::{
    env,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::json;

/// How many data folders it remembers.
const MOST: usize = 6;

/// Where the file is, unless the system doesn't say where such files belong.
pub fn file() -> Option<PathBuf> {
    let folder = match env::var_os("APPDATA") {
        Some(folder) => PathBuf::from(folder),
        None => PathBuf::from(env::var_os("HOME")?).join(".config"),
    };
    Some(folder.join("NWorld").join("settings.json"))
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The data folders that the player has used, the most recent one first.
    pub data_folders: Vec<PathBuf>,
}

impl Settings {
    /// Without the file, or if it is damaged, there is nothing to remember.
    pub fn read(file: &Path) -> Self {
        json::read(file).ok().flatten().unwrap_or_default()
    }

    pub fn write(&self, file: &Path) -> Result<(), String> {
        json::write(file, self)
    }

    /// Puts a data folder first.
    pub fn remember(&mut self, folder: &Path) {
        self.data_folders.retain(|it| !is_same(it, folder));
        self.data_folders.insert(0, folder.into());
        self.data_folders.truncate(MOST);
    }
}

/// Whether two paths lead to the same folder. For Windows, small and capital letters are the same.
pub fn is_same(one: &Path, other: &Path) -> bool {
    let [one, other] = [one, other].map(|path| {
        // Without a slash at the end.
        let path: PathBuf = path.components().collect();
        path.to_string_lossy().into_owned()
    });
    match cfg!(windows) {
        true => one.to_lowercase() == other.to_lowercase(),
        false => one == other,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::data_folder::tests::Folder;

    #[test]
    fn remembers_the_most_recent_folders() {
        let folder = Folder::new("settings");
        let file = folder.0.join("NWorld").join("settings.json");
        let mut settings = Settings::read(&file);
        assert_eq!(settings, Settings::default());
        for number in 0..MOST + 2 {
            settings.remember(&folder.0.join(number.to_string()));
        }
        settings.remember(&folder.0.join("5"));
        settings.write(&file).unwrap();
        settings.write(&file).unwrap();

        let settings = Settings::read(&file);
        let names = settings.data_folders.iter().map(|it| it.file_name());
        let names: Vec<_> = names.map(|it| it.unwrap().to_str().unwrap()).collect();
        assert_eq!(names, ["5", "7", "6", "4", "3", "2"]);
        // It begins anew if somebody has damaged the file.
        fs::write(&file, "{\"data_folders\": 7").unwrap();
        assert_eq!(Settings::read(&file), Settings::default());
    }

    #[test]
    fn knows_a_folder_again() {
        let [one, other] = ["Games/NWorld", "Games/NWorld/"].map(Path::new);
        assert!(is_same(one, other));
        assert!(!is_same(one, Path::new("Games/NWorld 2")));
        assert_eq!(is_same(one, Path::new("games/nworld")), cfg!(windows));
    }
}
