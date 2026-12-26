//! Multi-resolution mip pyramid, seam-free `512x512` padded tile slicing, and decode budget (`L1`, zero GUI).

use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use image::{DynamicImage, ImageFormat, ImageReader, Limits, RgbaImage};
use photon_image_viewer_engine_core::{EngineError, Result};

use crate::exif::{apply_exif_orientation_rgba, read_exif_orientation};
use crate::icns::decode_icns_from_bytes;
use crate::jp2::{decode_jp2_from_bytes, probe_jp2_dimensions};
use crate::mime::{detect_mime_type, mime_to_image_format};
use crate::stream::stream_file_overview;

static TMP_DECODE_SEQ: AtomicU64 = AtomicU64::new(1);

pub const TILE_SIZE_PX: u32 = 512;
pub const TILE_GUARD_PX: u32 = 1;
pub const TILE_CONTENT_PX: u32 = TILE_SIZE_PX - 2 * TILE_GUARD_PX; // 510
pub const EDGE_NAV_ZONE_WIDTH: f32 = 56.0;

/// Decode & GPU single-texture thresholds for Photon Image Viewer's tiled viewport strategy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeBudget {
    /// Raw RGBA8 memory threshold (`512 MiB` default) above which supported formats use streaming overview.
    pub ram_budget_bytes: u64,
    /// Images wider/taller than this edge (`4096 px` default) switch to `TiledLod`.
    pub single_tex_max_edge: u32,
    /// Images exceeding this RGBA8 footprint (`64 MiB` default) switch to `TiledLod`.
    pub single_tex_max_bytes: u64,
    /// Base overview maximum edge (`2048 px` default) kept resident underneath detailed tiles.
    pub overview_max_edge: u32,
}

impl Default for DecodeBudget {
    fn default() -> Self {
        Self {
            ram_budget_bytes: 512 * 1024 * 1024,
            single_tex_max_edge: 4096,
            single_tex_max_bytes: 64 * 1024 * 1024,
            overview_max_edge: 2048,
        }
    }
}

/// One level in a 2x downsampled RGBA8 mip pyramid (`0` = full resolution).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MipLevel {
    pub level: u8,
    pub width: u32,
    pub height: u32,
    pub rgba8: Arc<Vec<u8>>,
}

/// Uniform `512x512` tile (`510x510` valid content + `1 px` clamped neighbor guard border).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaddedTileRgba {
    pub level: u8,
    pub tile_x: u32,
    pub tile_y: u32,
    pub content_width: u32,
    pub content_height: u32,
    pub rgba8_512: Vec<u8>,
}

/// Result of decoding an image file within [`DecodeBudget`].
pub struct DecodedImageData {
    pub name: String,
    pub mime_type: String,
    pub width: u32,
    pub height: u32,
    pub overview_width: u32,
    pub overview_height: u32,
    pub overview_rgba8: Arc<Vec<u8>>,
    pub pyramid: Option<Arc<Vec<MipLevel>>>,
}

/// Box-filter downscale RGBA8 pixels by `2x` (`ceil(w/2) x ceil(h/2)`).
pub fn downsample_2x_rgba8(width: u32, height: u32, src: &[u8]) -> (u32, u32, Vec<u8>) {
    let dst_w = width.div_ceil(2).max(1);
    let dst_h = height.div_ceil(2).max(1);
    let mut dst = vec![0; dst_w as usize * dst_h as usize * 4];
    downsample_2x_region(width, height, src, &mut dst, [0, 0, dst_w, dst_h]);
    (dst_w, dst_h, dst)
}

/// Updates a half-open rectangle in a preallocated 2× mip level.
pub fn downsample_2x_region(width: u32, height: u32, src: &[u8], dst: &mut [u8], rect: [u32; 4]) {
    if width == 0 || height == 0 {
        return;
    }
    let dst_w = width.div_ceil(2);
    let dst_h = height.div_ceil(2);
    let row_stride = width as usize * 4;
    let dst_stride = dst_w as usize * 4;
    if src.len() < row_stride * height as usize || dst.len() < dst_stride * dst_h as usize {
        return;
    }
    let [x0, y0, x1, y1] = rect;
    for dy in y0..y1.min(dst_h) {
        let sy0 = (dy * 2).min(height - 1) as usize;
        let sy1 = (dy * 2 + 1).min(height - 1) as usize;
        let row0 = &src[sy0 * row_stride..(sy0 + 1) * row_stride];
        let row1 = &src[sy1 * row_stride..(sy1 + 1) * row_stride];
        let dst_row = &mut dst[dy as usize * dst_stride..(dy as usize + 1) * dst_stride];
        for dx in x0..x1.min(dst_w) {
            let sx0 = (dx * 2).min(width - 1) as usize * 4;
            let sx1 = (dx * 2 + 1).min(width - 1) as usize * 4;
            let di = dx as usize * 4;
            for c in 0..4 {
                let sum = u32::from(row0[sx0 + c])
                    + u32::from(row0[sx1 + c])
                    + u32::from(row1[sx0 + c])
                    + u32::from(row1[sx1 + c]);
                dst_row[di + c] = ((sum + 2) >> 2) as u8;
            }
        }
    }
}

/// Builds mip pyramid levels `[0..=K]` until `max(w, h) <= overview_max_edge`.
pub fn build_mip_pyramid(
    base_width: u32,
    base_height: u32,
    base_rgba8: Arc<Vec<u8>>,
    overview_max_edge: u32,
) -> Vec<MipLevel> {
    let cap = overview_max_edge.clamp(256, 4096);
    let mut levels = Vec::with_capacity(6);
    levels.push(MipLevel { level: 0, width: base_width, height: base_height, rgba8: base_rgba8 });

    let mut cur_w = base_width;
    let mut cur_h = base_height;
    let mut lvl: u8 = 1;
    while cur_w.max(cur_h) > cap && cur_w > 2 && cur_h > 2 && lvl < 10 {
        let Some(prev) = levels.last() else {
            break;
        };
        let (nw, nh, down) = downsample_2x_rgba8(cur_w, cur_h, &prev.rgba8);
        levels.push(MipLevel { level: lvl, width: nw, height: nh, rgba8: Arc::new(down) });
        cur_w = nw;
        cur_h = nh;
        lvl += 1;
    }
    levels
}

/// Extracts a uniform `512x512` tile (`510x510` content + `1 px` clamped neighbor border).
pub fn extract_padded_tile_rgba8(mip: &MipLevel, tile_x: u32, tile_y: u32) -> Option<PaddedTileRgba> {
    let start_x = tile_x.checked_mul(TILE_CONTENT_PX)?;
    let start_y = tile_y.checked_mul(TILE_CONTENT_PX)?;
    if start_x >= mip.width || start_y >= mip.height {
        return None;
    }

    let content_w = (mip.width - start_x).min(TILE_CONTENT_PX);
    let content_h = (mip.height - start_y).min(TILE_CONTENT_PX);
    let max_sx = (mip.width - 1) as i64;
    let max_sy = (mip.height - 1) as i64;
    let src_stride = (mip.width as usize) * 4;
    let tile_stride = (TILE_SIZE_PX as usize) * 4;

    let mut out = vec![0u8; (TILE_SIZE_PX as usize) * (TILE_SIZE_PX as usize) * 4];
    let sx_base = i64::from(start_x) - i64::from(TILE_GUARD_PX);
    let sy_base = i64::from(start_y) - i64::from(TILE_GUARD_PX);
    let copy_cols = (content_w + TILE_GUARD_PX * 2).min(TILE_SIZE_PX) as usize;
    let copy_rows = (content_h + TILE_GUARD_PX * 2).min(TILE_SIZE_PX);

    for dy in 0..copy_rows {
        let sy = (sy_base + i64::from(dy)).clamp(0, max_sy) as usize;
        let dst_row = &mut out[(dy as usize) * tile_stride..(dy as usize + 1) * tile_stride];
        let src_row = &mip.rgba8[sy * src_stride..(sy + 1) * src_stride];
        fill_tile_row(dst_row, src_row, sx_base, max_sx, copy_cols);
    }
    extend_bottom_rows(&mut out, tile_stride, copy_rows as usize);

    Some(PaddedTileRgba {
        level: mip.level,
        tile_x,
        tile_y,
        content_width: content_w,
        content_height: content_h,
        rgba8_512: out,
    })
}

fn fill_tile_row(dst_row: &mut [u8], src_row: &[u8], sx_base: i64, max_sx: i64, copy_cols: usize) {
    for dx in 0..copy_cols {
        let sx = (sx_base + dx as i64).clamp(0, max_sx) as usize;
        dst_row[dx * 4..dx * 4 + 4].copy_from_slice(&src_row[sx * 4..sx * 4 + 4]);
    }
    if copy_cols > 0 && copy_cols < TILE_SIZE_PX as usize {
        let edge_px = [
            dst_row[(copy_cols - 1) * 4],
            dst_row[(copy_cols - 1) * 4 + 1],
            dst_row[(copy_cols - 1) * 4 + 2],
            dst_row[(copy_cols - 1) * 4 + 3],
        ];
        for dx in copy_cols..TILE_SIZE_PX as usize {
            dst_row[dx * 4..dx * 4 + 4].copy_from_slice(&edge_px);
        }
    }
}

fn extend_bottom_rows(out: &mut [u8], tile_stride: usize, copy_rows: usize) {
    if copy_rows == 0 || copy_rows >= TILE_SIZE_PX as usize {
        return;
    }
    let last_start = (copy_rows - 1) * tile_stride;
    let last_row = out[last_start..last_start + tile_stride].to_vec();
    for dy in copy_rows..TILE_SIZE_PX as usize {
        let dst = dy * tile_stride;
        out[dst..dst + tile_stride].copy_from_slice(&last_row);
    }
}

pub(crate) fn read_header_prefix(path: &Path) -> Result<Vec<u8>> {
    let mut file =
        File::open(path).map_err(|e| EngineError::Failed(format!("failed to open `{}`: {e}", path.display())))?;
    let mut buf = vec![0u8; 4096];
    let n =
        file.read(&mut buf).map_err(|e| EngineError::Failed(format!("failed to read `{}`: {e}", path.display())))?;
    buf.truncate(n);
    Ok(buf)
}

fn relaxed_image_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(32_768);
    limits.max_image_height = Some(32_768);
    limits.max_alloc = Some(2 * 1024 * 1024 * 1024);
    limits
}

pub(crate) fn probe_dimensions_with_format(path: &Path, fmt: ImageFormat) -> Option<(u32, u32)> {
    let file = File::open(path).ok()?;
    ImageReader::with_format(BufReader::new(file), fmt).into_dimensions().ok()
}

/// Probes `(width, height)` from image file headers without decoding pixels.
pub fn probe_image_dimensions(path: &Path) -> Result<(u32, u32)> {
    if let Ok(hdr) = read_header_prefix(path)
        && let Some("image/jp2" | "image/jpx" | "image/x-jp2-codestream") = detect_mime_type(path, &hdr)
    {
        return probe_jp2_dimensions(path);
    }
    image::image_dimensions(path)
        .map_err(|e| EngineError::Failed(format!("failed reading dimensions for `{}`: {e}", path.display())))
}

fn decode_with_image_reader(path: &Path, fmt: Option<ImageFormat>) -> Result<DynamicImage> {
    let file =
        File::open(path).map_err(|e| EngineError::Failed(format!("failed to open `{}`: {e}", path.display())))?;
    let mut reader = match fmt {
        Some(f) => ImageReader::with_format(BufReader::new(file), f),
        None => ImageReader::new(BufReader::new(file))
            .with_guessed_format()
            .map_err(|e| EngineError::Failed(format!("failed sniffing `{}`: {e}", path.display())))?,
    };
    reader.limits(relaxed_image_limits());
    reader.decode().map_err(|e| EngineError::Failed(format!("failed to decode `{}`: {e}", path.display())))
}

/// Decodes an in-memory PNG byte slice directly to tightly packed RGBA8 `(width, height, rgba)`.
pub fn decode_png_rgba8(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let rgba = image::load_from_memory_with_format(bytes, ImageFormat::Png).ok()?.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some((w, h, rgba.into_raw()))
}

/// Decodes an image file from disk into a `DynamicImage`, handling `icns`, `avif`, `heic`/`heif`, and streaming `image` codecs.
pub fn decode_dynamic_image_from_path(path: &Path) -> Result<(String, DynamicImage)> {
    let hdr = read_header_prefix(path)?;
    let mime = detect_mime_type(path, &hdr)
        .ok_or_else(|| EngineError::Failed(format!("unsupported or non-image MIME type for `{}`", path.display())))?;
    let img = decode_dynamic_image_with_mime(path, mime)?;
    Ok((mime.to_string(), img))
}

pub(crate) fn decode_dynamic_image_with_mime(path: &Path, mime: &str) -> Result<DynamicImage> {
    match mime {
        "image/icns" | "image/x-icns" => {
            let bytes =
                fs::read(path).map_err(|e| EngineError::Failed(format!("failed to read `{}`: {e}", path.display())))?;
            decode_icns_from_bytes(&bytes)
        }
        "image/jp2" | "image/jpx" | "image/x-jp2-codestream" => fs::read(path)
            .map_err(|e| EngineError::Failed(format!("failed to read `{}`: {e}", path.display())))
            .and_then(|bytes| decode_jp2_from_bytes(&bytes))
            .or_else(|_| decode_container_via_cli(path, mime, &["opj_decompress", "magick"])),
        "image/avif" | "image/avif-sequence" => decode_with_image_reader(path, Some(ImageFormat::Avif))
            .or_else(|_| decode_container_via_cli(path, mime, &["avifdec", "heif-convert", "ffmpeg", "magick"])),
        "image/heic" | "image/heic-sequence" | "image/heif" | "image/heif-sequence" => {
            decode_via_ffmpeg_pam(path, None)
                .or_else(|_| decode_container_via_cli(path, mime, &["heif-dec", "heif-convert", "magick"]))
                .map_err(|e| {
                    EngineError::Failed(format!(
                        "{e} (install `libheif` / `ffmpeg` / `imagemagick` to decode HEIC/HEIF)"
                    ))
                })
        }
        _ => decode_with_image_reader(path, mime_to_image_format(mime)),
    }
}

pub(crate) fn decode_via_ffmpeg_pam(path: &Path, max_edge: Option<u32>) -> Result<DynamicImage> {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-v", "error", "-y", "-i"]).arg(path).args(["-map", "0:v:0", "-frames:v", "1"]);
    if let Some(edge) = max_edge {
        let cap = edge.clamp(48, 4096);
        let filter = format!("scale='min({cap},iw)':'min({cap},ih)':force_original_aspect_ratio=decrease");
        cmd.args(["-vf", &filter]);
    }
    cmd.args(["-f", "image2pipe", "-vcodec", "pam", "-pix_fmt", "rgba", "-"]);
    let out = cmd.output().map_err(|e| EngineError::Failed(format!("ffmpeg spawn failed: {e}")))?;
    if !out.status.success() {
        return Err(EngineError::Failed(String::from_utf8_lossy(&out.stderr).trim().to_string()));
    }
    parse_pam_rgba(out.stdout)
}

pub(crate) fn parse_pam_rgba(mut buf: Vec<u8>) -> Result<DynamicImage> {
    let marker = b"ENDHDR\n";
    let hdr_end = buf
        .windows(marker.len())
        .position(|w| w == marker)
        .map(|pos| pos + marker.len())
        .ok_or_else(|| EngineError::Failed("invalid PAM header from ffmpeg".to_string()))?;
    let hdr =
        std::str::from_utf8(&buf[..hdr_end]).map_err(|_| EngineError::Failed("non-UTF8 PAM header".to_string()))?;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut depth = 0u32;
    for line in hdr.lines() {
        if let Some(v) = line.strip_prefix("WIDTH ") {
            width = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("HEIGHT ") {
            height = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("DEPTH ") {
            depth = v.trim().parse().unwrap_or(0);
        }
    }
    if width == 0 || height == 0 || depth != 4 {
        return Err(EngineError::Failed(format!("unsupported PAM RGBA geometry {width}x{height}x{depth}")));
    }
    buf.drain(..hdr_end);
    let expected = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if buf.len() < expected {
        return Err(EngineError::Failed("truncated PAM RGBA payload".to_string()));
    }
    buf.truncate(expected);
    RgbaImage::from_raw(width, height, buf)
        .map(DynamicImage::ImageRgba8)
        .ok_or_else(|| EngineError::Failed("PAM RGBA dimension mismatch".to_string()))
}

fn decode_container_via_cli(path: &Path, mime: &str, tools: &[&str]) -> Result<DynamicImage> {
    let seq = TMP_DECODE_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let stem = format!("photon_image_viewer_dec_{pid}_{seq}");
    let out_png = std::env::temp_dir().join(format!("{stem}.png"));
    let out_first = std::env::temp_dir().join(format!("{stem}-1.png"));
    let mut last_err = String::new();

    for &tool in tools {
        let _ = fs::remove_file(&out_png);
        let _ = fs::remove_file(&out_first);
        let status = run_decoder_tool(tool, path, &out_png);
        let produced = if out_png.is_file() {
            Some(out_png.as_path())
        } else if out_first.is_file() {
            Some(out_first.as_path())
        } else {
            None
        };
        if status.as_ref().is_ok_and(|ok| *ok)
            && let Some(produced_path) = produced
        {
            let res = fs::read(produced_path)
                .map_err(|e| EngineError::Failed(format!("failed reading decoded output: {e}")))
                .and_then(|png_bytes| {
                    image::load_from_memory(&png_bytes)
                        .map_err(|e| EngineError::Failed(format!("failed loading decoded PNG ({mime}): {e}")))
                });
            let _ = fs::remove_file(&out_png);
            let _ = fs::remove_file(&out_first);
            return res;
        }
        if let Err(e) = status {
            last_err = e;
        } else {
            last_err = format!("{tool} exited without writing PNG");
        }
    }
    let _ = fs::remove_file(&out_png);
    let _ = fs::remove_file(&out_first);
    Err(EngineError::Failed(format!("failed to decode `{}` ({mime}): {last_err}", path.display())))
}

fn run_decoder_tool(tool: &str, input: &Path, out_png: &Path) -> std::result::Result<bool, String> {
    let mut cmd = Command::new(tool);
    match tool {
        "avifdec" => {
            cmd.args(["-j", "all", "--png-compress", "1"]).arg(input).arg(out_png);
        }
        "ffmpeg" => {
            cmd.args(["-v", "error", "-y", "-i"]).arg(input).args(["-map", "0:v:0", "-frames:v", "1"]).arg(out_png);
        }
        "opj_decompress" => {
            cmd.arg("-i").arg(input).arg("-o").arg(out_png);
        }
        _ => {
            cmd.arg(input).arg(out_png);
        }
    }
    match cmd.output() {
        Ok(out) => {
            if out.status.success() {
                Ok(true)
            } else {
                Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
            }
        }
        Err(e) => Err(e.to_string()),
    }
}

fn supports_exif_orient(mime: &str) -> bool {
    matches!(mime, "image/jpeg" | "image/png" | "image/tiff" | "image/webp")
}

/// Decodes `path` to RGBA8 (applying EXIF orientation) and selects single-texture, `TiledLod` pyramid, or `Tier 3` streaming overview.
pub fn decode_file_with_budget(path: &Path, budget: &DecodeBudget) -> Result<DecodedImageData> {
    let hdr = read_header_prefix(path)?;
    let mime = detect_mime_type(path, &hdr)
        .ok_or_else(|| EngineError::Failed(format!("unsupported or non-image MIME type for `{}`", path.display())))?;
    let name =
        path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
    let orient = if supports_exif_orient(mime) { read_exif_orientation(path) } else { 1 };

    if matches!(mime, "image/jp2" | "image/jpx" | "image/x-jp2-codestream")
        && let Ok((src_w, src_h)) = probe_jp2_dimensions(path)
    {
        let est_bytes = u64::from(src_w).saturating_mul(u64::from(src_h)).saturating_mul(4);
        if est_bytes > budget.ram_budget_bytes
            && let Some((raw_w, raw_h, ov)) = stream_file_overview(path, mime, budget.overview_max_edge)?
        {
            let (ov_w, ov_h) = ov.dimensions();
            return Ok(DecodedImageData {
                name,
                mime_type: mime.to_string(),
                width: raw_w,
                height: raw_h,
                overview_width: ov_w,
                overview_height: ov_h,
                overview_rgba8: Arc::new(ov.into_raw()),
                pyramid: None,
            });
        }
    }

    if matches!(mime, "image/png" | "image/tiff" | "image/jpeg")
        && let Some(fmt) = mime_to_image_format(mime)
        && let Some((src_w, src_h)) = probe_dimensions_with_format(path, fmt)
    {
        let est_bytes = u64::from(src_w).saturating_mul(u64::from(src_h)).saturating_mul(4);
        if est_bytes > budget.ram_budget_bytes
            && let Some((raw_w, raw_h, ov)) = stream_file_overview(path, mime, budget.overview_max_edge)?
        {
            let ov = apply_exif_orientation_rgba(ov, orient);
            let (w, h) = if (5..=8).contains(&orient) { (raw_h, raw_w) } else { (raw_w, raw_h) };
            let (ov_w, ov_h) = ov.dimensions();
            return Ok(DecodedImageData {
                name,
                mime_type: mime.to_string(),
                width: w,
                height: h,
                overview_width: ov_w,
                overview_height: ov_h,
                overview_rgba8: Arc::new(ov.into_raw()),
                pyramid: None,
            });
        }
    }

    let decoded = decode_dynamic_image_with_mime(path, mime)?;
    let rgba = apply_exif_orientation_rgba(decoded.into_rgba8(), orient);
    let (width, height) = rgba.dimensions();
    let base_rgba = Arc::new(rgba.into_raw());
    let raw_bytes = u64::from(width).saturating_mul(u64::from(height)).saturating_mul(4);

    let needs_tiled = width > budget.single_tex_max_edge
        || height > budget.single_tex_max_edge
        || raw_bytes > budget.single_tex_max_bytes;

    if !needs_tiled {
        return Ok(DecodedImageData {
            name,
            mime_type: mime.to_string(),
            width,
            height,
            overview_width: width,
            overview_height: height,
            overview_rgba8: base_rgba,
            pyramid: None,
        });
    }

    let levels = build_mip_pyramid(width, height, base_rgba, budget.overview_max_edge);
    let (overview_width, overview_height, overview_rgba8) = match levels.last() {
        Some(ov) => (ov.width, ov.height, Arc::clone(&ov.rgba8)),
        None => (width, height, Arc::new(Vec::new())),
    };
    Ok(DecodedImageData {
        name,
        mime_type: mime.to_string(),
        width,
        height,
        overview_width,
        overview_height,
        overview_rgba8,
        pyramid: Some(Arc::new(levels)),
    })
}

/// Selects the ideal pyramid LOD (`0` = 1:1 full resolution) for a given physical pixel scale.
pub fn choose_lod(effective_pixel_scale: f32, level_count: usize) -> u8 {
    if level_count <= 1 || !effective_pixel_scale.is_finite() || effective_pixel_scale <= 0.0 {
        return 0;
    }
    let max_lod = (level_count - 1) as u8;
    if effective_pixel_scale >= 1.0 {
        return 0;
    }
    let raw_lod = (1.0 / effective_pixel_scale).log2().floor().max(0.0);
    (raw_lod as u32).min(u32::from(max_lod)) as u8
}

/// Returns `(left_overlaps, right_overlaps)` comparing `image_bounds = [min_x, min_y, max_x, max_y]`
/// against `canvas_bounds = [min_x, min_y, max_x, max_y]` for edge navigation auto-hide.
pub fn compute_edge_nav_overlap(canvas_bounds: [f32; 4], image_bounds: [f32; 4], zone_w: f32) -> (bool, bool) {
    let zw = zone_w.max(0.0);
    let left_overlaps = image_bounds[0] < canvas_bounds[0] + zw && image_bounds[2] > canvas_bounds[0];
    let right_overlaps = image_bounds[2] > canvas_bounds[2] - zw && image_bounds[0] < canvas_bounds[2];
    (left_overlaps, right_overlaps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padded_tile_has_exact_512x512_dimensions() {
        let mip = MipLevel { level: 0, width: 1000, height: 800, rgba8: Arc::new(vec![128u8; 1000 * 800 * 4]) };
        let tile0 = extract_padded_tile_rgba8(&mip, 0, 0);
        assert!(tile0.is_some());
        if let Some(t) = tile0 {
            assert_eq!(t.content_width, TILE_CONTENT_PX);
            assert_eq!(t.content_height, TILE_CONTENT_PX);
            assert_eq!(t.rgba8_512.len(), (TILE_SIZE_PX as usize) * (TILE_SIZE_PX as usize) * 4);
        }
        let tile_edge = extract_padded_tile_rgba8(&mip, 1, 1);
        assert!(tile_edge.is_some());
        if let Some(t) = tile_edge {
            assert_eq!(t.content_width, 1000 - TILE_CONTENT_PX);
            assert_eq!(t.content_height, 800 - TILE_CONTENT_PX);
        }
    }

    #[test]
    fn edge_nav_overlap_detects_empty_margins_vs_overflow() {
        let canvas = [0.0, 0.0, 1000.0, 700.0];
        let centered_small = [150.0, 50.0, 850.0, 650.0];
        assert_eq!(compute_edge_nav_overlap(canvas, centered_small, EDGE_NAV_ZONE_WIDTH), (false, false));

        let zoomed_wide = [-100.0, 50.0, 1100.0, 650.0];
        assert_eq!(compute_edge_nav_overlap(canvas, zoomed_wide, EDGE_NAV_ZONE_WIDTH), (true, true));
    }
}
