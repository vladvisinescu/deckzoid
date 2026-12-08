use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use lofty::config::ParseOptions;
use lofty::file::TaggedFileExt;
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey};
use walkdir::WalkDir;

pub(crate) struct Track {
    pub title: String,
    pub artist: String,
    pub path: PathBuf,
    pub favorite_key: String,
    disc: Option<u32>,
    number: Option<u32>,
}

pub(crate) struct Album {
    pub title: String,
    pub artist: String,
    pub favorite_key: String,
    pub tracks: Vec<Track>,
}

pub(crate) struct Artist {
    pub name: String,
    pub albums: Vec<usize>,
    pub track_count: usize,
}

pub(crate) struct Library {
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
    pub unreadable_entries: usize,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum AlbumSource {
    Tag(String),
    Folder(PathBuf),
}

impl Library {
    pub(crate) fn scan(root: &Path) -> io::Result<Self> {
        let root = fs::canonicalize(root)?;
        fs::read_dir(&root)?;
        let mut albums = BTreeMap::<(String, AlbumSource), Album>::new();
        let mut unreadable_entries = 0;

        for entry in WalkDir::new(&root).into_iter().filter_entry(|entry| {
            entry.depth() == 0 || !entry.file_name().to_string_lossy().starts_with('.')
        }) {
            let Ok(entry) = entry else {
                unreadable_entries += 1;
                continue;
            };
            if !entry.file_type().is_file() || !supported(entry.path()) {
                continue;
            }

            let path = entry.into_path();
            let tags = Probe::open(&path)
                .and_then(|probe| {
                    probe
                        .options(ParseOptions::new().read_cover_art(false))
                        .read()
                })
                .ok();
            let tag = tags
                .as_ref()
                .and_then(|file| file.primary_tag().or_else(|| file.first_tag()));
            let title = tag
                .and_then(|tag| trimmed(tag.title().as_deref()))
                .unwrap_or_else(|| name_of(path.file_stem(), "Untitled"));
            let tagged_artist = tag.and_then(|tag| trimmed(tag.artist().as_deref()));
            let album_artist = tag
                .and_then(|tag| trimmed(tag.get_string(&ItemKey::AlbumArtist)))
                .or_else(|| tagged_artist.clone())
                .unwrap_or_else(|| "Unknown artist".into());
            let artist = tagged_artist.unwrap_or_else(|| album_artist.clone());
            let folder = path.parent().unwrap_or(&root);
            let tagged_album = tag.and_then(|tag| trimmed(tag.album().as_deref()));
            let album_title = tagged_album.clone().unwrap_or_else(|| {
                if folder == root {
                    "Loose tracks".into()
                } else {
                    name_of(folder.file_name(), "Loose tracks")
                }
            });
            let source = if tagged_album.is_some() {
                AlbumSource::Tag(album_title.to_lowercase())
            } else {
                AlbumSource::Folder(folder.to_owned())
            };

            let album = albums
                .entry((album_artist.to_lowercase(), source))
                .or_insert_with_key(|(artist, source)| {
                    let artist = artist.as_bytes().escape_ascii();
                    let favorite_key = match source {
                        AlbumSource::Tag(title) => {
                            format!("album\ttag\t{artist}\t{}", title.as_bytes().escape_ascii())
                        }
                        AlbumSource::Folder(folder) => format!(
                            "album\tfolder\t{artist}\t{}",
                            folder.as_os_str().as_encoded_bytes().escape_ascii()
                        ),
                    };
                    Album {
                        title: album_title,
                        artist: album_artist,
                        favorite_key,
                        tracks: Vec::new(),
                    }
                });
            album.tracks.push(Track {
                title,
                artist,
                favorite_key: crate::favorites::song_key(&path),
                path,
                disc: tag.and_then(Accessor::disk),
                number: tag.and_then(Accessor::track),
            });
        }

        let mut albums = albums.into_values().collect::<Vec<_>>();
        for album in &mut albums {
            album.tracks.sort_by(|left, right| {
                (
                    left.disc.unwrap_or(1),
                    left.number.unwrap_or(u32::MAX),
                    &left.title,
                    &left.path,
                )
                    .cmp(&(
                        right.disc.unwrap_or(1),
                        right.number.unwrap_or(u32::MAX),
                        &right.title,
                        &right.path,
                    ))
            });
        }
        albums
            .sort_by_cached_key(|album| (album.title.to_lowercase(), album.artist.to_lowercase()));
        let mut artists = BTreeMap::<String, Artist>::new();
        for (index, album) in albums.iter().enumerate() {
            let artist = artists
                .entry(album.artist.to_lowercase())
                .or_insert_with(|| Artist {
                    name: album.artist.clone(),
                    albums: Vec::new(),
                    track_count: 0,
                });
            artist.albums.push(index);
            artist.track_count += album.tracks.len();
        }
        // The stable sort keeps the map's alphabetical order for equal counts.
        let mut artists = artists.into_values().collect::<Vec<_>>();
        artists.sort_by_key(|artist| Reverse(artist.track_count));
        Ok(Self {
            albums,
            artists,
            unreadable_entries,
        })
    }

    pub(crate) fn track_count(&self) -> usize {
        self.albums.iter().map(|album| album.tracks.len()).sum()
    }
}

pub(crate) fn default_root() -> PathBuf {
    if let Some(user) = env::var_os("USER")
        && let Ok(mounts) = fs::read_dir(Path::new("/run/media").join(user))
        && let Some(music) = mounts
            .flatten()
            .map(|entry| entry.path().join("Music"))
            .filter(|path| path.is_dir())
            .min()
    {
        return music;
    }
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Music")
}

fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["mp3", "flac", "m4a", "aac", "ogg", "wav", "aiff", "aif"]
                .iter()
                .any(|supported| ext.eq_ignore_ascii_case(supported))
        })
}

fn trimmed(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn name_of(value: Option<&std::ffi::OsStr>, fallback: &str) -> String {
    value
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| fallback.into())
}
