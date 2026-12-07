//! The list of received files, with a small preview for pictures.

use crate::settings::write_atomic;
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{imageops::FilterType, DynamicImage, ImageDecoder, ImageReader, Limits};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

const KEEP: usize = 500;
const MAX_PREVIEW_SOURCE: u64 = 40 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone)]
pub struct Entry {
    pub id: u64,
    pub path: PathBuf,
    pub size: u64,
    pub from: String,
    /// Unix seconds.
    pub time: u64,
    /// A `data:` address with a small JPEG.
    pub thumb: Option<String>,
}

struct List {
    file: PathBuf,
    entries: Mutex<Vec<Entry>>,
}

impl List {
    fn save(&self, entries: &[Entry]) {
        if let Err(e) = serde_json::to_vec(entries).map_err(Into::into).and_then(|b| write_atomic(&self.file, &b)) {
            eprintln!("could not save the history: {e}");
        }
    }
}

pub struct History {
    list: Arc<List>,
    incoming: mpsc::Sender<(PathBuf, u64, String)>,
}

impl History {
    /// `changed` is called after new files have been recorded.
    pub fn open(file: PathBuf, changed: impl Fn() + Send + 'static) -> Self {
        let entries: Vec<Entry> =
            std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut next = entries.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        let list = Arc::new(List { file, entries: Mutex::new(entries) });
        let (incoming, queue) = mpsc::channel::<(PathBuf, u64, String)>();
        // Previews are made here so that a running transfer is never slowed down.
        let worker = list.clone();
        std::thread::spawn(move || {
            while let Ok(first) = queue.recv() {
                let mut job = Some(first);
                while let Some((path, size, from)) = job {
                    let thumb = preview(&path, size);
                    let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
                    let mut entries = worker.entries.lock().unwrap();
                    entries.push(Entry { id: next, path, size, from, time, thumb });
                    next += 1;
                    let extra = entries.len().saturating_sub(KEEP);
                    entries.drain(..extra);
                    drop(entries);
                    job = queue.try_recv().ok();
                }
                worker.save(&worker.entries.lock().unwrap());
                changed();
            }
        });
        Self { list, incoming }
    }

    pub fn add(&self, path: PathBuf, size: u64, from: String) {
        let _ = self.incoming.send((path, size, from));
    }

    /// Newest first.
    pub fn entries(&self) -> Vec<Entry> {
        self.list.entries.lock().unwrap().iter().rev().cloned().collect()
    }

    pub fn path_of(&self, id: u64) -> Option<PathBuf> {
        self.list.entries.lock().unwrap().iter().find(|e| e.id == id).map(|e| e.path.clone())
    }

    /// Removes records only; the received files stay where they are.
    pub fn remove(&self, id: Option<u64>) {
        let mut entries = self.list.entries.lock().unwrap();
        match id {
            Some(id) => entries.retain(|e| e.id != id),
            None => entries.clear(),
        }
        self.list.save(&entries);
    }
}

fn extension(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Only plain documents and media are opened with a click. Anything that could run
/// code (programs, scripts, shortcuts, web pages…) is merely shown in its folder.
pub fn safe_to_open(path: &Path) -> bool {
    const SAFE: &[&str] = &[
        "jpg", "jpeg", "png", "gif", "webp", "bmp", "heic", "heif", "avif", "tif", "tiff",
        "mp4", "m4v", "mov", "mkv", "avi", "webm", "3gp",
        "mp3", "m4a", "aac", "wav", "flac", "ogg", "opus",
        "pdf", "txt", "md", "csv", "log", "docx", "xlsx", "pptx", "odt", "ods", "odp", "epub",
        "zip", "7z", "rar", "tar", "gz",
    ];
    SAFE.contains(&extension(path).as_str())
}

fn preview(path: &Path, size: u64) -> Option<String> {
    if size > MAX_PREVIEW_SOURCE || !["jpg", "jpeg", "png", "gif", "webp", "bmp"].contains(&extension(path).as_str()) {
        return None;
    }
    // The file comes from another device: a decoder failure must not stop the list.
    std::panic::catch_unwind(|| decode(path)).ok().flatten()
}

fn decode(path: &Path) -> Option<String> {
    let mut reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(20_000);
    limits.max_image_height = Some(20_000);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    // Phone cameras store photos sideways and note how to turn them.
    let orientation = decoder.orientation().ok();
    let mut picture = DynamicImage::from_decoder(decoder).ok()?.thumbnail(320, 320);
    if let Some(o) = orientation {
        picture.apply_orientation(o);
    }
    let small = picture.resize_to_fill(96, 96, FilterType::Triangle).to_rgb8();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 75).encode_image(&small).ok()?;
    Some(format!("data:image/jpeg;base64,{}", STANDARD.encode(jpeg)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_never_opened_directly() {
        for name in ["a.exe", "a.BAT", "a.ps1", "a.lnk", "a.desktop", "a.sh", "a.apk", "a.html", "a.svg", "noext", "a.jpg.exe"] {
            assert!(!safe_to_open(Path::new(name)), "{name}");
        }
        for name in ["a.jpg", "a.PDF", "film.mp4", "a.exe.txt"] {
            assert!(safe_to_open(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn records_pictures_with_a_preview_and_survives_broken_ones() {
        let dir = std::env::temp_dir().join(format!("pairsend-history-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("good.png");
        image::RgbImage::from_pixel(400, 200, image::Rgb([10, 200, 30])).save(&good).unwrap();
        let broken = dir.join("broken.jpg");
        std::fs::write(&broken, b"not a picture").unwrap();

        let (done, wait) = mpsc::channel();
        let history = History::open(dir.join("history.json"), move || {
            let _ = done.send(());
        });
        history.add(good.clone(), 100, "Phone".into());
        history.add(broken, 13, "Phone".into());
        while history.entries().len() < 2 {
            wait.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        }
        let entries = history.entries();
        assert!(entries[0].thumb.is_none());
        assert!(entries[1].thumb.as_deref().unwrap().starts_with("data:image/jpeg;base64,"));

        history.remove(Some(entries[0].id));
        assert_eq!(history.entries().len(), 1);
        assert!(good.exists());
        assert_eq!(History::open(dir.join("history.json"), || {}).entries().len(), 1);
        history.remove(None);
        assert!(history.entries().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
