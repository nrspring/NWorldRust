//! Reading and writing files that are easy to read for people and for other programs.

use std::{fs, io, path::Path, thread, time::Duration};

use serde::{Serialize, de::DeserializeOwned};

/// How often it tries to replace a file, and how long it waits in between. Something else could
/// be reading it at that moment, such as a program that makes backups.
const TRIES: usize = 10;
const PAUSE: Duration = Duration::from_millis(20);

/// Reads a file, if it is there. Otherwise, it says in words what is wrong with it.
pub fn read<T: DeserializeOwned>(file: &Path) -> Result<Option<T>, String> {
    let content = match fs::read(file) {
        Ok(content) => content,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{} can't be read: {error}", file.display())),
    };
    serde_json::from_slice(&content)
        .map(Some)
        .map_err(|error| format!("{} is damaged: {error}", file.display()))
}

/// Writes a file, and the folders that it is in. If something goes wrong, the old one is still
/// there.
pub fn write(file: &Path, content: &impl Serialize) -> Result<(), String> {
    let write = || -> io::Result<()> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut text = serde_json::to_vec_pretty(content)?;
        text.push(b'\n');
        let new = file.with_extension("new");
        fs::write(&new, text)?;
        replace(&new, file)
    };
    write().map_err(|error| format!("{} can't be written: {error}", file.display()))
}

fn replace(new: &Path, file: &Path) -> io::Result<()> {
    for _ in 1..TRIES {
        match fs::rename(new, file) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => thread::sleep(PAUSE),
            done => return done,
        }
    }
    fs::rename(new, file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_folder::tests::Folder;

    #[test]
    fn files_are_replaced_as_a_whole() {
        let folder = Folder::new("json");
        let file = folder.0.join("some").join("where").join("numbers.json");
        assert_eq!(read::<Vec<u32>>(&file), Ok(None));
        for numbers in [vec![1, 2, 3], vec![4]] {
            write(&file, &numbers).unwrap();
            assert_eq!(read(&file), Ok(Some(numbers)));
        }
        let files = fs::read_dir(file.parent().unwrap()).unwrap();
        assert_eq!(files.count(), 1, "there is nothing else");
        fs::write(&file, "[1, 2").unwrap();
        assert!(read::<Vec<u32>>(&file).unwrap_err().contains("damaged"));
        // There can't be a file with the name of a folder.
        assert!(write(file.parent().unwrap(), &1).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"[1, 2");
    }
}
