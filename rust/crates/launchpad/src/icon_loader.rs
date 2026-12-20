use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::{ColorImage, TextureHandle, TextureOptions};
use image::imageops::FilterType;
use image::{GenericImageView, RgbaImage};
use parking_lot::Mutex;
use xxhash_rust::xxh3::xxh3_128;

const MAX_CACHE_ENTRIES: usize = 1024;
const MAX_CUSTOM_ICON_PX: u32 = 128;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IconKey {
    pub path: String,
    pub custom_icon_path: Option<String>,
    pub size_px: u32,
}

struct IconJob {
    key: IconKey,
}

pub struct IconResult {
    pub key: IconKey,
    pub image: Option<ColorImage>,
}

struct CachedSlot {
    texture: Option<TextureHandle>,
    last_used: u64,
}

/// 2-worker asynchronous icon loader with request coalescing, 1024-entry LRU, and PNG disk cache.
pub struct IconLoader {
    job_tx: Sender<IconJob>,
    result_rx: Receiver<IconResult>,
    in_flight: Arc<Mutex<HashSet<IconKey>>>,
    pending_ui: HashSet<IconKey>,
    cache: HashMap<IconKey, CachedSlot>,
    access_seq: u64,
    capacity: usize,
}

impl IconLoader {
    pub fn new(ctx: egui::Context) -> Self {
        Self::with_cache_dir(ctx, lp_platform::paths::icon_cache_dir())
    }

    pub fn with_cache_dir(ctx: egui::Context, cache_dir: PathBuf) -> Self {
        Self::build(ctx, Some(cache_dir), MAX_CACHE_ENTRIES)
    }

    pub(crate) fn search(ctx: egui::Context) -> Self {
        Self::build(ctx, None, 512)
    }

    pub(crate) fn cancel_pending(&mut self) {
        self.in_flight.lock().clear();
        self.pending_ui.clear();
    }

    fn build(ctx: egui::Context, cache_dir: Option<PathBuf>, capacity: usize) -> Self {
        let (job_tx, job_rx) = unbounded::<IconJob>();
        let (result_tx, result_rx) = unbounded::<IconResult>();
        let in_flight = Arc::new(Mutex::new(HashSet::<IconKey>::new()));

        for idx in 0..if cache_dir.is_some() { 2 } else { 1 } {
            let rx = job_rx.clone();
            let tx = result_tx.clone();
            let flight = Arc::clone(&in_flight);
            let ctx_clone = ctx.clone();
            let dir_clone = cache_dir.clone();
            let _ = std::thread::Builder::new()
                .name(format!("lp-icon-loader-{idx}"))
                .spawn(move || {
                    while let Ok(job) = rx.recv() {
                        if !flight.lock().contains(&job.key) {
                            continue;
                        }
                        let image = if let Some(dir) = &dir_clone {
                            load_or_extract(&job.key, dir)
                        } else {
                            lp_platform::shell_icon::search_icon(&job.key.path, job.key.size_px)
                                .map(|img| rgba_to_color_image(fit_within(img, job.key.size_px)))
                        };
                        flight.lock().remove(&job.key);
                        if tx
                            .send(IconResult {
                                key: job.key,
                                image,
                            })
                            .is_ok()
                        {
                            ctx_clone.request_repaint();
                        }
                    }
                });
        }

        Self {
            job_tx,
            result_rx,
            in_flight,
            pending_ui: HashSet::new(),
            cache: HashMap::new(),
            access_seq: 0,
            capacity,
        }
    }

    /// Drains finished icon decodes and uploads GPU textures on the UI thread.
    pub fn poll(&mut self, ctx: &egui::Context) -> bool {
        let mut updated = false;
        while let Ok(res) = self.result_rx.try_recv() {
            self.pending_ui.remove(&res.key);
            let texture = res.image.map(|img| {
                let name = format!("icon:{}:{}", res.key.path, res.key.size_px);
                ctx.load_texture(name, img, TextureOptions::LINEAR)
            });
            self.insert_lru(res.key, texture);
            updated = true;
        }
        updated
    }

    /// Returns cached texture if loaded; otherwise queues background extraction once.
    pub fn get_or_request(&mut self, key: IconKey) -> Option<&TextureHandle> {
        if self.cache.contains_key(&key) {
            self.access_seq += 1;
            let seq = self.access_seq;
            if let Some(slot) = self.cache.get_mut(&key) {
                slot.last_used = seq;
                return slot.texture.as_ref();
            }
        }

        if !self.pending_ui.contains(&key) {
            let mut flight = self.in_flight.lock();
            if flight.insert(key.clone()) {
                drop(flight);
                self.pending_ui.insert(key.clone());
                let _ = self.job_tx.send(IconJob { key });
            }
        }
        None
    }

    /// Drops GPU `TextureHandle`s after D3D11 device recreation so icons reload from disk cache.
    pub fn clear_gpu_textures(&mut self) {
        self.cache.clear();
        self.pending_ui.clear();
    }

    fn insert_lru(&mut self, key: IconKey, texture: Option<TextureHandle>) {
        if !self.cache.contains_key(&key)
            && self.cache.len() >= self.capacity
            && let Some(oldest_key) = self
                .cache
                .iter()
                .min_by_key(|(_, slot)| slot.last_used)
                .map(|(k, _)| k.clone())
        {
            self.cache.remove(&oldest_key);
        }
        self.access_seq += 1;
        self.cache.insert(
            key,
            CachedSlot {
                texture,
                last_used: self.access_seq,
            },
        );
    }
}

fn load_or_extract(key: &IconKey, cache_dir: &Path) -> Option<ColorImage> {
    if let Some(custom_path) = key
        .custom_icon_path
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        && let Some(img) = load_custom_with_cache(custom_path, key.size_px, cache_dir)
    {
        return Some(rgba_to_color_image(img));
    }

    if key.path.trim().is_empty() {
        return None;
    }

    let disk_path = disk_cache_path(cache_dir, "shell", &key.path, key.size_px);
    if let Some(cached) = try_read_cached_png(&disk_path) {
        return Some(rgba_to_color_image(cached));
    }

    let extracted = lp_platform::shell_icon::extract(&key.path, key.size_px)?;
    let sized = fit_within(extracted, key.size_px);
    save_cached_png(&disk_path, &sized);
    Some(rgba_to_color_image(sized))
}

fn load_custom_with_cache(custom_path: &str, size_px: u32, cache_dir: &Path) -> Option<RgbaImage> {
    let target_px = size_px.min(MAX_CUSTOM_ICON_PX);
    let disk_path = disk_cache_path(cache_dir, "custom", custom_path, target_px);
    if let Some(cached) = try_read_cached_png(&disk_path) {
        return Some(cached);
    }

    let dyn_img = image::open(custom_path).ok()?;
    let (w, h) = dyn_img.dimensions();
    let max_dim = MAX_CUSTOM_ICON_PX.min(target_px.max(64));
    let rgba = if w > max_dim || h > max_dim {
        dyn_img
            .resize(max_dim, max_dim, FilterType::Triangle)
            .into_rgba8()
    } else {
        dyn_img.into_rgba8()
    };
    save_cached_png(&disk_path, &rgba);
    Some(rgba)
}

fn fit_within(img: RgbaImage, max_px: u32) -> RgbaImage {
    let max_px = max_px.clamp(16, 256);
    if img.width() <= max_px && img.height() <= max_px {
        return img;
    }
    image::DynamicImage::ImageRgba8(img)
        .resize(max_px, max_px, FilterType::Triangle)
        .into_rgba8()
}

fn disk_cache_path(cache_dir: &Path, kind: &str, path: &str, size_px: u32) -> PathBuf {
    let mtime_ns = fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let key_str = format!("{kind}|{}|{mtime_ns}|{size_px}", path.to_ascii_lowercase());
    let digest = xxh3_128(key_str.as_bytes());
    cache_dir.join(format!("{digest:032x}.png"))
}

fn try_read_cached_png(path: &Path) -> Option<RgbaImage> {
    if !path.is_file() {
        return None;
    }
    image::open(path).ok().map(|d| d.into_rgba8())
}

fn save_cached_png(path: &Path, img: &RgbaImage) {
    if let Some(parent) = path.parent()
        && fs::create_dir_all(parent).is_err()
    {
        return;
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    if img.save_with_format(&tmp, image::ImageFormat::Png).is_ok()
        && fs::rename(&tmp, path).is_err()
    {
        let _ = fs::remove_file(&tmp);
    }
}

fn rgba_to_color_image(img: RgbaImage) -> ColorImage {
    let size = [img.width() as usize, img.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, img.as_raw())
}
