use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Cursor, Seek};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use image::{ImageReader, Limits};
use lofty::config::ParseOptions;
use lofty::file::TaggedFileExt;
use lofty::picture::PictureType;
use lofty::probe::Probe;

use crate::library::Album;

const ART_FILES: &[&str] = &[
    "cover.jpg",
    "cover.jpeg",
    "cover.png",
    "folder.jpg",
    "folder.png",
    "front.jpg",
    "front.png",
];

pub(crate) struct Artwork {
    requests: Sender<(usize, Vec<PathBuf>)>,
    images: Receiver<(usize, Option<ColorImage>)>,
    textures: HashMap<usize, Option<TextureHandle>>,
}

impl Artwork {
    pub(crate) fn new(context: Context) -> Self {
        let (requests, albums) = mpsc::channel::<(usize, Vec<PathBuf>)>();
        let (results, images) = mpsc::channel();
        thread::spawn(move || {
            for (index, paths) in albums {
                if results.send((index, find_cover(&paths))).is_err() {
                    break;
                }
                context.request_repaint();
            }
        });
        Self {
            requests,
            images,
            textures: HashMap::new(),
        }
    }

    pub(crate) fn poll(&mut self, context: &Context) {
        for (index, image) in self.images.try_iter() {
            let texture = image.map(|pixels| {
                context.load_texture(
                    format!("album-cover-{index}"),
                    pixels,
                    TextureOptions::LINEAR,
                )
            });
            self.textures.insert(index, texture);
        }
    }

    pub(crate) fn texture(&mut self, index: usize, album: &Album) -> Option<&TextureHandle> {
        self.textures
            .entry(index)
            .or_insert_with(|| {
                let paths = album
                    .tracks
                    .iter()
                    .map(|track| track.path.clone())
                    .collect();
                let _ = self.requests.send((index, paths));
                None
            })
            .as_ref()
    }
}

fn find_cover(paths: &[PathBuf]) -> Option<ColorImage> {
    let mut folders = HashSet::new();
    for folder in paths.iter().filter_map(|path| path.parent()) {
        if folders.insert(folder) {
            for filename in ART_FILES {
                if let Some(cover) = file_cover(&folder.join(filename)) {
                    return Some(cover);
                }
            }
        }
    }
    paths.iter().find_map(|path| embedded_cover(path))
}

fn file_cover(path: &Path) -> Option<ColorImage> {
    decode(ImageReader::open(path).ok()?)
}

fn embedded_cover(path: &Path) -> Option<ColorImage> {
    let tagged = Probe::open(path)
        .ok()?
        .options(ParseOptions::new().read_properties(false))
        .read()
        .ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    let pictures = tag.pictures();
    let picture = pictures
        .iter()
        .find(|picture| picture.pic_type() == PictureType::CoverFront)
        .or_else(|| pictures.first())?;
    let reader = ImageReader::new(Cursor::new(picture.data()))
        .with_guessed_format()
        .ok()?;
    decode(reader)
}

fn decode<R: BufRead + Seek>(mut reader: ImageReader<R>) -> Option<ColorImage> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let pixels = reader.decode().ok()?.thumbnail(256, 256).into_rgba8();
    let size = [pixels.width() as usize, pixels.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, pixels.as_raw()))
}
