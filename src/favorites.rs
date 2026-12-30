use std::collections::BTreeSet;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub(crate) struct Favorites {
    file: Option<PathBuf>,
    entries: BTreeSet<String>,
    notice: Option<&'static str>,
}

impl Favorites {
    pub(crate) fn open() -> Self {
        let file = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| {
                env::var_os("HOME")
                    .map(PathBuf::from)
                    .filter(|path| path.is_absolute())
                    .map(|home| home.join(".local/share"))
            })
            .map(|data| data.join("deckzoid/favorites"));
        let mut favorites = Self {
            file,
            entries: BTreeSet::new(),
            notice: None,
        };
        match favorites.path().and_then(read_entries) {
            Ok(entries) => favorites.entries = entries,
            Err(error) => {
                eprintln!("deckzoid: could not read favorites: {error}");
                favorites.notice = Some("Could not load favorites");
            }
        }
        favorites
    }

    pub(crate) fn contains(&self, key: &str) -> bool {
        self.entries.contains(key)
    }

    pub(crate) fn toggle(&mut self, key: &str) {
        let selected = !self.contains(key);
        match self.path().and_then(|path| save_entry(path, key, selected)) {
            Ok(entries) => {
                self.entries = entries;
                self.notice = None;
            }
            Err(error) => {
                eprintln!("deckzoid: could not save favorites: {error}");
                self.notice = Some("Could not save favorites");
            }
        }
    }

    pub(crate) fn notice(&self) -> Option<&'static str> {
        self.notice
    }

    fn path(&self) -> io::Result<&Path> {
        self.file
            .as_deref()
            .ok_or_else(|| io::Error::other("no user data directory"))
    }

    #[cfg(test)]
    pub(crate) fn for_test(file: PathBuf) -> Self {
        Self {
            file: Some(file),
            entries: BTreeSet::new(),
            notice: None,
        }
    }
}

pub(crate) fn song_key(path: &Path) -> String {
    format!(
        "song\t{}",
        path.as_os_str().as_encoded_bytes().escape_ascii()
    )
}

fn read_entries(path: &Path) -> io::Result<BTreeSet<String>> {
    match fs::read_to_string(path) {
        Ok(contents) => Ok(contents.lines().map(str::to_owned).collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(error) => Err(error),
    }
}

fn save_entry(path: &Path, key: &str, selected: bool) -> io::Result<BTreeSet<String>> {
    fs::create_dir_all(
        path.parent()
            .expect("favorites file has a parent directory"),
    )?;
    // Lock a separate file because replacing the data file changes its underlying inode.
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))?;
    lock.lock()?;
    let mut entries = read_entries(path)?;
    if selected {
        entries.insert(key.to_owned());
    } else {
        entries.remove(key);
    }

    let pending = path.with_extension("tmp");
    let mut file = File::create(&pending)?;
    for entry in &entries {
        writeln!(file, "{entry}")?;
    }
    file.sync_all()?;
    fs::rename(pending, path)?;
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_song_and_album_independently_across_loads() -> io::Result<()> {
        let dir = env::temp_dir().join(format!("deckzoid-favorites-test-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let path = dir.join("favorites");
        let song = song_key(Path::new("/Music/Album/Song\n1.flac"));
        let album = "album\ttag\tartist\talbum";
        assert!(read_entries(&path)?.is_empty());
        save_entry(&path, album, true)?;
        save_entry(&path, &song, true)?;
        assert_eq!(
            read_entries(&path)?,
            [album.to_owned(), song.clone()].into()
        );
        save_entry(&path, &song, false)?;
        assert_eq!(read_entries(&path)?, [album.to_owned()].into());
        fs::remove_dir_all(dir)
    }
}
