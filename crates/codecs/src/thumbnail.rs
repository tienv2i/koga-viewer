//! Shared asynchronous thumbnail decoder, EXIF/streaming fast-paths, RAM/disk LRU, and coordinator (`L1`, zero GUI).
//!
//! Can be embedded directly in `L5` GUI shells (bypassing `Session` locks) or tested headlessly in `L1`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, UNIX_EPOCH};

use image::imageops::FilterType;

use crate::decode::{
    decode_dynamic_image_from_path, downsample_2x_rgba8, probe_dimensions_with_format, read_header_prefix,
};
use crate::exif::{
    apply_exif_orientation, apply_exif_orientation_rgba, extract_exif_thumbnail_bytes, read_exif_orientation,
};
use crate::mime::{detect_mime_type, mime_to_image_format};
use crate::stream::stream_file_overview;

const MAX_RAM_THUMB_BYTES: usize = 24 * 1024 * 1024;
const MAX_QUEUED_THUMBS: usize = 48;
const MAX_CONCURRENT_WORKERS: usize = 2;
const NEGATIVE_ERROR_TTL: Duration = Duration::from_secs(15);

/// Decoded RGBA8 thumbnail kept via `Arc` so UI texture uploads clone in O(1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedThumbnail {
    pub path: PathBuf,
    pub bucket_px: u32,
    pub width: u32,
    pub height: u32,
    pub rgba8: Arc<Vec<u8>>,
    pub generation: u64,
}

/// Completed thumbnail message sent over the local coordinator channel.
#[derive(Clone, Debug)]
pub struct ThumbEvent {
    pub epoch: u64,
    pub thumb: LoadedThumbnail,
}

#[derive(Default)]
struct ThumbInner {
    epoch: u64,
    bucket_px: u32,
    queue: VecDeque<ThumbJob>,
    inflight: HashSet<PathBuf>,
    active_workers: usize,
    ram_cache: HashMap<PathBuf, LoadedThumbnail>,
    lru_order: VecDeque<PathBuf>,
    ram_bytes: usize,
    negative_errors: HashMap<PathBuf, Instant>,
    next_gen: u64,
}

#[derive(Clone)]
struct ThumbJob {
    epoch: u64,
    path: PathBuf,
    bucket_px: u32,
}

/// Bounded asynchronous thumbnail worker coordinator with EXIF/streaming fast-paths and disk+RAM LRU cache.
pub struct ThumbnailCoordinator {
    inner: Arc<Mutex<ThumbInner>>,
    tx: mpsc::Sender<ThumbEvent>,
    rx: Mutex<mpsc::Receiver<ThumbEvent>>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Default for ThumbnailCoordinator {
    fn default() -> Self {
        Self::new(Arc::new(|| {}))
    }
}

impl ThumbnailCoordinator {
    /// Creates a coordinator that invokes `wake` whenever new decoded thumbnails are queued in `rx`.
    pub fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (tx, rx) = mpsc::channel();
        Self { inner: Arc::new(Mutex::new(ThumbInner::default())), tx, rx: Mutex::new(rx), wake }
    }

    /// Discards queued requests when the active playlist epoch changes.
    pub fn reset_epoch(&self, epoch: u64) {
        if let Ok(mut g) = self.inner.lock()
            && g.epoch != epoch
        {
            g.epoch = epoch;
            g.queue.clear();
            g.negative_errors.clear();
        }
    }

    /// Invalidates cached RAM/disk thumbnail entries for a deleted or modified file path.
    pub fn invalidate_path(&self, path: &Path) {
        if let Ok(mut g) = self.inner.lock() {
            if let Some(prev) = g.ram_cache.remove(path) {
                g.ram_bytes = g.ram_bytes.saturating_sub(prev.rgba8.len());
            }
            g.lru_order.retain(|p| p != path);
            g.negative_errors.remove(path);
        }
    }

    /// Requests thumbnails for `paths`, immediately returning RAM-cached hits and spawning up to 2 workers for missing items.
    pub fn request_visible(&self, epoch: u64, bucket_px: u32, paths: &[PathBuf]) -> Vec<LoadedThumbnail> {
        let bucket_px = bucket_px.clamp(48, 256);
        let mut hits = Vec::new();
        let mut to_spawn = 0usize;

        if let Ok(mut g) = self.inner.lock() {
            if g.epoch != epoch || g.bucket_px != bucket_px {
                g.epoch = epoch;
                g.bucket_px = bucket_px;
                g.queue.clear();
            }
            let now = Instant::now();
            g.negative_errors.retain(|_, ts| now.saturating_duration_since(*ts) < NEGATIVE_ERROR_TTL);

            for path in paths {
                if let Some(cached) = g.ram_cache.get(path).filter(|t| t.bucket_px == bucket_px) {
                    hits.push(cached.clone());
                    continue;
                }
                if g.queue.len() >= MAX_QUEUED_THUMBS
                    || g.inflight.contains(path)
                    || g.negative_errors.contains_key(path)
                    || g.queue.iter().any(|j| &j.path == path)
                {
                    continue;
                }
                g.queue.push_back(ThumbJob { epoch, path: path.clone(), bucket_px });
            }

            while g.active_workers < MAX_CONCURRENT_WORKERS && !g.queue.is_empty() {
                g.active_workers += 1;
                to_spawn += 1;
            }
        }

        for _ in 0..to_spawn {
            spawn_thumb_worker(Arc::clone(&self.inner), self.tx.clone(), Arc::clone(&self.wake));
        }
        hits
    }

    /// Drains all completed thumbnail events ready for non-blocking GPU upload.
    pub fn poll_completed(&self) -> Vec<ThumbEvent> {
        let mut out = Vec::new();
        if let Ok(rx) = self.rx.lock() {
            while let Ok(ev) = rx.try_recv() {
                out.push(ev);
            }
        }
        out
    }
}

fn spawn_thumb_worker(inner: Arc<Mutex<ThumbInner>>, tx: mpsc::Sender<ThumbEvent>, wake: Arc<dyn Fn() + Send + Sync>) {
    std::thread::spawn(move || {
        loop {
            let job = {
                let Ok(mut g) = inner.lock() else {
                    return;
                };
                let Some(job) = g.queue.pop_front() else {
                    g.active_workers = g.active_workers.saturating_sub(1);
                    return;
                };
                if job.epoch != g.epoch {
                    continue;
                }
                g.inflight.insert(job.path.clone());
                job
            };

            let decoded = decode_thumbnail_rgba8(&job.path, job.bucket_px);
            let mut completed: Option<LoadedThumbnail> = None;

            if let Ok(mut g) = inner.lock() {
                g.inflight.remove(&job.path);
                if job.epoch == g.epoch {
                    match decoded {
                        Ok((w, h, rgba)) => {
                            g.next_gen = g.next_gen.saturating_add(1);
                            let thumb = LoadedThumbnail {
                                path: job.path.clone(),
                                bucket_px: job.bucket_px,
                                width: w,
                                height: h,
                                rgba8: Arc::new(rgba),
                                generation: g.next_gen,
                            };
                            insert_lru(&mut g, thumb.clone());
                            completed = Some(thumb);
                        }
                        Err(_) => {
                            g.negative_errors.insert(job.path.clone(), Instant::now());
                        }
                    }
                }
            }

            if let Some(thumb) = completed {
                let _ = tx.send(ThumbEvent { epoch: job.epoch, thumb });
                (wake)();
            }
        }
    });
}

fn insert_lru(g: &mut ThumbInner, thumb: LoadedThumbnail) {
    let bytes = thumb.rgba8.len();
    if let Some(prev) = g.ram_cache.remove(&thumb.path) {
        g.ram_bytes = g.ram_bytes.saturating_sub(prev.rgba8.len());
    }
    g.lru_order.retain(|p| p != &thumb.path);

    while g.ram_bytes + bytes > MAX_RAM_THUMB_BYTES {
        let Some(oldest) = g.lru_order.pop_front() else {
            break;
        };
        if let Some(evicted) = g.ram_cache.remove(&oldest) {
            g.ram_bytes = g.ram_bytes.saturating_sub(evicted.rgba8.len());
        }
    }

    g.ram_bytes += bytes;
    g.lru_order.push_back(thumb.path.clone());
    g.ram_cache.insert(thumb.path.clone(), thumb);
}

/// Decodes a thumbnail into RGBA8 using disk cache, EXIF embedded JPEG thumbnail, streaming overview, or full-decode fallback.
pub fn decode_thumbnail_rgba8(path: &Path, max_edge: u32) -> std::result::Result<(u32, u32, Vec<u8>), String> {
    let bucket = max_edge.clamp(48, 256);
    if let Some(cached) = read_disk_thumb_cache(path, bucket) {
        return Ok(cached);
    }

    let hdr = read_header_prefix(path).map_err(|e| e.to_string())?;
    let mime = detect_mime_type(path, &hdr).ok_or_else(|| "unsupported MIME type".to_string())?;
    let orient = if matches!(mime, "image/jpeg" | "image/png" | "image/tiff" | "image/webp") {
        read_exif_orientation(path)
    } else {
        1
    };

    if matches!(mime, "image/jpeg" | "image/tiff")
        && let Some(raw_thumb) = extract_exif_thumbnail_bytes(path)
        && let Ok(dyn_thumb) = image::load_from_memory(&raw_thumb)
    {
        let oriented = apply_exif_orientation(dyn_thumb, orient);
        let out = shrink_rgba_to_bucket(oriented, bucket)?;
        write_disk_thumb_cache(path, bucket, out.0, out.1, &out.2);
        return Ok(out);
    }

    if matches!(mime, "image/heic" | "image/heic-sequence" | "image/heif" | "image/heif-sequence")
        && let Ok(dyn_thumb) = crate::decode::decode_via_ffmpeg_pam(path, Some(bucket))
    {
        let out = shrink_rgba_to_bucket(dyn_thumb.into_rgba8(), bucket)?;
        write_disk_thumb_cache(path, bucket, out.0, out.1, &out.2);
        return Ok(out);
    }

    if matches!(mime, "image/jp2" | "image/jpx" | "image/x-jp2-codestream")
        && let Ok(Some((_, _, ov))) = crate::jp2::decode_jp2_overview_from_path(path, bucket)
    {
        let out = shrink_rgba_to_bucket(ov, bucket)?;
        write_disk_thumb_cache(path, bucket, out.0, out.1, &out.2);
        return Ok(out);
    }

    if matches!(mime, "image/png" | "image/tiff" | "image/jpeg")
        && let Some(fmt) = mime_to_image_format(mime)
        && let Some((src_w, src_h)) = probe_dimensions_with_format(path, fmt)
        && src_w.max(src_h) > bucket * 2
        && let Ok(Some((_, _, ov))) = stream_file_overview(path, mime, bucket)
    {
        let oriented = apply_exif_orientation_rgba(ov, orient);
        let out = shrink_rgba_to_bucket(oriented, bucket)?;
        write_disk_thumb_cache(path, bucket, out.0, out.1, &out.2);
        return Ok(out);
    }

    let (_, dyn_img) = decode_dynamic_image_from_path(path).map_err(|e| e.to_string())?;
    let oriented = apply_exif_orientation(dyn_img, orient);
    let out = shrink_rgba_to_bucket(oriented, bucket)?;
    write_disk_thumb_cache(path, bucket, out.0, out.1, &out.2);
    Ok(out)
}

fn shrink_rgba_to_bucket(img: image::RgbaImage, max_edge: u32) -> std::result::Result<(u32, u32, Vec<u8>), String> {
    let (mut w, mut h) = img.dimensions();
    let mut rgba = img.into_raw();
    if w == 0 || h == 0 {
        return Err("empty thumbnail".to_string());
    }

    while w > max_edge * 2 || h > max_edge * 2 {
        let (nw, nh, next) = downsample_2x_rgba8(w, h, &rgba);
        w = nw;
        h = nh;
        rgba = next;
    }

    if w > max_edge || h > max_edge {
        let scale = (max_edge as f32 / w as f32).min(max_edge as f32 / h as f32);
        let tw = ((w as f32 * scale).round() as u32).max(1);
        let th = ((h as f32 * scale).round() as u32).max(1);
        let src_img = image::RgbaImage::from_raw(w, h, rgba).ok_or_else(|| "invalid rgba".to_string())?;
        let resized = image::imageops::resize(&src_img, tw, th, FilterType::Triangle);
        return Ok((tw, th, resized.into_raw()));
    }

    Ok((w, h, rgba))
}

fn disk_cache_path(path: &Path, bucket_px: u32) -> Option<PathBuf> {
    let meta = fs::metadata(path).ok()?;
    let mtime_ns = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
    let len = meta.len();
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    let key_str = format!("{}|{}|{}|{}", path.to_string_lossy(), len, mtime_ns, bucket_px);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key_str.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    Some(base.join("photon-image-viewer/thumbs").join(format!("{hash:016x}_{bucket_px}.raw")))
}

fn read_disk_thumb_cache(path: &Path, bucket_px: u32) -> Option<(u32, u32, Vec<u8>)> {
    let cp = disk_cache_path(path, bucket_px)?;
    let bytes = fs::read(cp).ok()?;
    if bytes.len() < 8 {
        return None;
    }
    let w = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let h = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    let expected = 8usize.checked_add((w as usize).checked_mul(h as usize)?.checked_mul(4)?)?;
    if bytes.len() != expected || w == 0 || h == 0 {
        return None;
    }
    Some((w, h, bytes[8..].to_vec()))
}

fn write_disk_thumb_cache(path: &Path, bucket_px: u32, w: u32, h: u32, rgba: &[u8]) {
    let Some(cp) = disk_cache_path(path, bucket_px) else {
        return;
    };
    if let Some(dir) = cp.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let mut out = Vec::with_capacity(8 + rgba.len());
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.extend_from_slice(rgba);
    let _ = fs::write(cp, out);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use super::{ThumbnailCoordinator, decode_thumbnail_rgba8};

    #[test]
    fn thumbnail_decoder_preserves_aspect_and_bounds_longest_edge() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("photon_image_viewer_thumb_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        let img_path = dir.join("wide.png");
        let img = image::RgbaImage::from_pixel(400, 100, image::Rgba([20, 120, 220, 255]));
        img.save(&img_path)?;

        let (tw, th, rgba) = decode_thumbnail_rgba8(&img_path, 80)?;
        assert_eq!((tw, th), (80, 20));
        assert_eq!(rgba.len(), 80 * 20 * 4);

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn coordinator_decodes_async_via_channel_without_session_locks() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("photon_image_viewer_coord_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        let img_path = dir.join("tile.png");
        let img = image::RgbaImage::from_pixel(128, 64, image::Rgba([10, 180, 90, 255]));
        img.save(&img_path)?;

        let coord = ThumbnailCoordinator::new(Arc::new(|| {}));
        let hits = coord.request_visible(1, 64, std::slice::from_ref(&img_path));
        assert!(hits.is_empty());

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut received = None;
        while Instant::now() < deadline {
            if let Some(ev) = coord.poll_completed().into_iter().next() {
                received = Some(ev);
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        let ev = received.ok_or("timed out waiting for thumbnail coordinator")?;
        assert_eq!(ev.epoch, 1);
        assert_eq!((ev.thumb.width, ev.thumb.height), (64, 32));
        assert_eq!(coord.request_visible(1, 64, std::slice::from_ref(&img_path)).len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
