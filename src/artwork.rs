use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Cursor, Seek};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use eframe::egui::ecolor::HsvaGamma;
use eframe::egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use image::{ImageReader, Limits, RgbaImage};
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
    images: Receiver<(usize, Option<DecodedCover>)>,
    covers: HashMap<usize, Option<AlbumCover>>,
}

struct DecodedCover {
    pixels: ColorImage,
    colors: Option<[Color32; 2]>,
}

pub(crate) struct AlbumCover {
    pub(crate) texture: TextureHandle,
    pub(crate) colors: Option<[Color32; 2]>,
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
            covers: HashMap::new(),
        }
    }

    pub(crate) fn poll(&mut self, context: &Context) {
        for (index, cover) in self.images.try_iter() {
            let cover = cover.map(|cover| AlbumCover {
                texture: context.load_texture(
                    format!("album-cover-{index}"),
                    cover.pixels,
                    TextureOptions::LINEAR,
                ),
                colors: cover.colors,
            });
            self.covers.insert(index, cover);
        }
    }

    pub(crate) fn texture(&mut self, index: usize, album: &Album) -> Option<&TextureHandle> {
        self.cover(index, album).map(|cover| &cover.texture)
    }

    pub(crate) fn cover(&mut self, index: usize, album: &Album) -> Option<&AlbumCover> {
        self.covers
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

fn find_cover(paths: &[PathBuf]) -> Option<DecodedCover> {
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

fn file_cover(path: &Path) -> Option<DecodedCover> {
    decode(ImageReader::open(path).ok()?)
}

fn embedded_cover(path: &Path) -> Option<DecodedCover> {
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

fn decode<R: BufRead + Seek>(mut reader: ImageReader<R>) -> Option<DecodedCover> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let pixels = reader.decode().ok()?.thumbnail(256, 256).into_rgba8();
    let size = [pixels.width() as usize, pixels.height() as usize];
    Some(DecodedCover {
        colors: wash_colors(&pixels),
        pixels: ColorImage::from_rgba_unmultiplied(size, pixels.as_raw()),
    })
}

#[derive(Clone, Copy, Default)]
struct ColorBucket {
    weight: f32,
    rgb: [f32; 3],
}

impl ColorBucket {
    fn color(self) -> Color32 {
        let [red, green, blue] = self.rgb.map(|channel| (channel / self.weight).round() as u8);
        Color32::from_rgb(red, green, blue)
    }
}

fn wash_colors(pixels: &RgbaImage) -> Option<[Color32; 2]> {
    const HUE_BUCKETS: usize = 12;
    let mut buckets = [ColorBucket::default(); HUE_BUCKETS + 1];
    for pixel in pixels.pixels().step_by(13) {
        let [red, green, blue, alpha] = pixel.0;
        if alpha < 32 || red.max(green).max(blue) < 24 {
            continue;
        }
        let hsv = HsvaGamma::from(Color32::from_rgb(red, green, blue));
        let index = if hsv.s < 0.12 {
            HUE_BUCKETS
        } else {
            (hsv.h * HUE_BUCKETS as f32).round() as usize % HUE_BUCKETS
        };
        // Favor real hues over white margins and black shadows in the cover.
        let weight = f32::from(alpha) / 255.0 * hsv.v * (0.10 + hsv.s);
        let bucket = &mut buckets[index];
        bucket.weight += weight;
        for (sum, channel) in bucket.rgb.iter_mut().zip([red, green, blue]) {
            *sum += f32::from(channel) * weight;
        }
    }
    buckets.sort_unstable_by(|a, b| b.weight.total_cmp(&a.weight));
    let [primary, secondary, ..] = buckets;
    if primary.weight == 0.0 {
        return None;
    }
    let first = primary.color();
    let second = if secondary.weight >= primary.weight * 0.12 {
        secondary.color()
    } else {
        first
    };
    Some([first, second])
}
