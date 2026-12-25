//! Low-RAM streaming overview decoders (`Tier 3`) for oversized images (`L1`, `0%` GUI, `unsafe_code = "forbid"`).

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::process::Command;

use image::RgbaImage;
use photon_image_viewer_engine_core::{EngineError, Result};

/// Streaming box-filter accumulator projecting full-resolution rows/chunks directly
/// into an overview buffer capped at `target_max_edge` (`O(overview)` RAM).
pub struct OverviewAccumulator {
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    bins: Vec<[u64; 5]>,
}

impl OverviewAccumulator {
    /// Creates an accumulator targeting `max(dst_w, dst_h) <= target_max_edge.clamp(64, 4096)`.
    pub fn new(src_w: u32, src_h: u32, target_max_edge: u32) -> Self {
        let cap = target_max_edge.clamp(48, 4096);
        let max_side = src_w.max(src_h).max(1);
        let scale = (f64::from(cap) / f64::from(max_side)).min(1.0);
        let dst_w = (f64::from(src_w) * scale).round().max(1.0) as u32;
        let dst_h = (f64::from(src_h) * scale).round().max(1.0) as u32;
        Self { src_w, src_h, dst_w, dst_h, bins: vec![[0u64; 5]; (dst_w as usize).saturating_mul(dst_h as usize)] }
    }

    #[inline]
    fn map_y(&self, sy: u32) -> usize {
        ((u64::from(sy) * u64::from(self.dst_h)) / u64::from(self.src_h.max(1)))
            .min(u64::from(self.dst_h.saturating_sub(1))) as usize
    }

    #[inline]
    fn map_x(&self, sx: u32) -> usize {
        ((u64::from(sx) * u64::from(self.dst_w)) / u64::from(self.src_w.max(1)))
            .min(u64::from(self.dst_w.saturating_sub(1))) as usize
    }

    /// Accumulates one decoded scanline (`1..=4` channels) at source row `sy`.
    pub fn add_row_channels(&mut self, sy: u32, data: &[u8], channels: usize) {
        if sy >= self.src_h || channels == 0 {
            return;
        }
        let dy = self.map_y(sy);
        let row_off = dy.saturating_mul(self.dst_w as usize);
        let limit_x = self.src_w.min((data.len() / channels) as u32);
        for sx in 0..limit_x {
            let dx = self.map_x(sx);
            let p = (sx as usize) * channels;
            let [r, g, b, a] = match channels {
                4 => [data[p], data[p + 1], data[p + 2], data[p + 3]],
                3 => [data[p], data[p + 1], data[p + 2], 255],
                2 => [data[p], data[p], data[p], data[p + 1]],
                _ => [data[p], data[p], data[p], 255],
            };
            let cell = &mut self.bins[row_off + dx];
            cell[0] += u64::from(r);
            cell[1] += u64::from(g);
            cell[2] += u64::from(b);
            cell[3] += u64::from(a);
            cell[4] += 1;
        }
    }

    /// Accumulates a padded RGBA chunk `(origin[0], origin[1], valid_w, valid_h)` with `stride_px`.
    pub fn add_rect_rgba(&mut self, origin: [u32; 2], valid: [u32; 2], stride_px: u32, rgba: &[u8]) {
        let [x0, y0] = origin;
        let rw = valid[0].min(self.src_w.saturating_sub(x0));
        let rh = valid[1].min(self.src_h.saturating_sub(y0));
        let dst_w = self.dst_w as usize;
        for ly in 0..rh {
            let dy = self.map_y(y0 + ly);
            let dst_off = dy.saturating_mul(dst_w);
            let src_row_start = (ly as usize).saturating_mul(stride_px as usize).saturating_mul(4);
            for lx in 0..rw {
                let off = src_row_start + (lx as usize) * 4;
                if off + 4 > rgba.len() {
                    break;
                }
                let dx = self.map_x(x0 + lx);
                let cell = &mut self.bins[dst_off + dx];
                cell[0] += u64::from(rgba[off]);
                cell[1] += u64::from(rgba[off + 1]);
                cell[2] += u64::from(rgba[off + 2]);
                cell[3] += u64::from(rgba[off + 3]);
                cell[4] += 1;
            }
        }
    }

    /// Averages bin totals into the final downsampled [`RgbaImage`].
    pub fn finish(self) -> Result<RgbaImage> {
        let mut rgba = Vec::with_capacity((self.dst_w as usize).saturating_mul(self.dst_h as usize).saturating_mul(4));
        for cell in self.bins {
            let cnt = cell[4].max(1);
            rgba.push((cell[0] / cnt) as u8);
            rgba.push((cell[1] / cnt) as u8);
            rgba.push((cell[2] / cnt) as u8);
            rgba.push((cell[3] / cnt) as u8);
        }
        RgbaImage::from_raw(self.dst_w, self.dst_h, rgba)
            .ok_or_else(|| EngineError::Failed("streamed overview buffer size mismatch".to_string()))
    }
}

/// Attempts low-RAM streaming overview decoding for oversized PNG, TIFF, and JPEG files.
pub fn stream_file_overview(path: &Path, mime: &str, target_max_edge: u32) -> Result<Option<(u32, u32, RgbaImage)>> {
    match mime {
        "image/png" => stream_png_overview(path, target_max_edge),
        "image/tiff" => stream_tiff_overview(path, target_max_edge),
        "image/jpeg" => Ok(stream_jpeg_scaled_overview(path, target_max_edge)),
        "image/jp2" | "image/jpx" | "image/x-jp2-codestream" => {
            crate::jp2::decode_jp2_overview_from_path(path, target_max_edge)
        }
        _ => Ok(None),
    }
}

fn stream_jpeg_scaled_overview(path: &Path, target_max_edge: u32) -> Option<(u32, u32, RgbaImage)> {
    let (orig_w, orig_h) = image::image_dimensions(path).ok()?;
    let max_side = orig_w.max(orig_h);
    let cap = target_max_edge.clamp(48, 4096);
    if max_side <= cap {
        return None;
    }
    let lowres = if max_side / 8 >= cap {
        "3"
    } else if max_side / 4 >= cap {
        "2"
    } else {
        "1"
    };
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-lowres", lowres, "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-f", "image2pipe", "-vcodec", "pam", "-pix_fmt", "rgba", "-"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let img = crate::decode::parse_pam_rgba(out.stdout).ok()?.into_rgba8();
    let (sw, sh) = img.dimensions();
    if sw.max(sh) <= cap {
        return Some((orig_w, orig_h, img));
    }
    let mut acc = OverviewAccumulator::new(sw, sh, cap);
    let raw = img.as_raw();
    let stride = (sw as usize).saturating_mul(4);
    for sy in 0..sh {
        let start = (sy as usize).saturating_mul(stride);
        acc.add_row_channels(sy, &raw[start..start + stride], 4);
    }
    acc.finish().ok().map(|ov| (orig_w, orig_h, ov))
}

fn stream_png_overview(path: &Path, target_max_edge: u32) -> Result<Option<(u32, u32, RgbaImage)>> {
    let file =
        File::open(path).map_err(|e| EngineError::Failed(format!("failed to open `{}`: {e}", path.display())))?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| EngineError::Failed(format!("failed reading PNG header `{}`: {e}", path.display())))?;

    let (src_w, src_h, interlaced, out_ct, out_bd) = {
        let info = reader.info();
        let (ct, bd) = reader.output_color_type();
        (info.width, info.height, info.interlaced, ct, bd)
    };
    if interlaced || out_bd != png::BitDepth::Eight || src_w == 0 || src_h == 0 {
        return Ok(None);
    }

    let channels = match out_ct {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb | png::ColorType::Indexed => 3,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Grayscale => 1,
    };
    let mut acc = OverviewAccumulator::new(src_w, src_h, target_max_edge);
    let min_len = (src_w as usize).saturating_mul(channels);
    let mut row_idx: u32 = 0;

    while let Some(row) = reader
        .next_row()
        .map_err(|e| EngineError::Failed(format!("failed streaming PNG row `{}`: {e}", path.display())))?
    {
        if row_idx >= src_h || row.data().len() < min_len {
            break;
        }
        acc.add_row_channels(row_idx, row.data(), channels);
        row_idx += 1;
    }

    Ok(Some((src_w, src_h, acc.finish()?)))
}

fn stream_tiff_overview(path: &Path, target_max_edge: u32) -> Result<Option<(u32, u32, RgbaImage)>> {
    let file =
        File::open(path).map_err(|e| EngineError::Failed(format!("failed to open `{}`: {e}", path.display())))?;
    let mut limits = tiff::decoder::Limits::default();
    limits.decoding_buffer_size = 512 * 1024 * 1024;
    limits.intermediate_buffer_size = 512 * 1024 * 1024;

    let mut dec = tiff::decoder::Decoder::new(BufReader::new(file))
        .map_err(|e| EngineError::Failed(format!("failed opening TIFF `{}`: {e}", path.display())))?
        .with_limits(limits);
    let (src_w, src_h) = dec.dimensions().map_err(|e| EngineError::Failed(format!("invalid TIFF dimensions: {e}")))?;
    let Ok(color_type) = dec.colortype() else {
        return Ok(None);
    };
    let chunk_type = dec.get_chunk_type();
    let (chunk_w, chunk_h) = dec.chunk_dimensions();
    if chunk_w == 0 || chunk_h == 0 || src_w == 0 || src_h == 0 {
        return Ok(None);
    }

    let chunk_count = match chunk_type {
        tiff::decoder::ChunkType::Strip => dec.strip_count().ok(),
        tiff::decoder::ChunkType::Tile => dec.tile_count().ok(),
    }
    .unwrap_or(0);
    if chunk_count == 0 {
        return Ok(None);
    }

    let tiles_across = match chunk_type {
        tiff::decoder::ChunkType::Strip => 1,
        tiff::decoder::ChunkType::Tile => src_w.div_ceil(chunk_w).max(1),
    };
    let mut acc = OverviewAccumulator::new(src_w, src_h, target_max_edge);
    let mut chunk_rgba = Vec::<u8>::new();

    for c_idx in 0..chunk_count {
        let origin = chunk_origin(chunk_type, c_idx, chunk_w, chunk_h, tiles_across);
        if origin[0] >= src_w || origin[1] >= src_h {
            continue;
        }
        let (data_w, data_h) = dec.chunk_data_dimensions(c_idx);
        let Ok(decoded) = dec.read_chunk(c_idx) else {
            return Ok(None);
        };
        if !tiff_chunk_to_rgba(color_type, &decoded, &mut chunk_rgba) {
            return Ok(None);
        }
        let stride_px = match chunk_type {
            tiff::decoder::ChunkType::Tile => chunk_w,
            tiff::decoder::ChunkType::Strip => data_w.max(1),
        };
        acc.add_rect_rgba(origin, [data_w, data_h], stride_px, &chunk_rgba);
    }

    Ok(Some((src_w, src_h, acc.finish()?)))
}

fn chunk_origin(ct: tiff::decoder::ChunkType, c_idx: u32, cw: u32, ch: u32, tiles_across: u32) -> [u32; 2] {
    match ct {
        tiff::decoder::ChunkType::Strip => [0, c_idx.saturating_mul(ch)],
        tiff::decoder::ChunkType::Tile => {
            [(c_idx % tiles_across).saturating_mul(cw), (c_idx / tiles_across).saturating_mul(ch)]
        }
    }
}

fn tiff_chunk_to_rgba(ct: tiff::ColorType, res: &tiff::decoder::DecodingResult, out: &mut Vec<u8>) -> bool {
    out.clear();
    match (ct, res) {
        (tiff::ColorType::RGBA(8), tiff::decoder::DecodingResult::U8(buf)) => {
            out.extend_from_slice(buf);
            true
        }
        (tiff::ColorType::RGB(8), tiff::decoder::DecodingResult::U8(buf)) => {
            out.reserve((buf.len() / 3) * 4);
            for rgb in buf.as_chunks::<3>().0 {
                out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
            true
        }
        (tiff::ColorType::Gray(8), tiff::decoder::DecodingResult::U8(buf)) => {
            out.reserve(buf.len() * 4);
            for &g in buf {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            true
        }
        (tiff::ColorType::GrayA(8), tiff::decoder::DecodingResult::U8(buf)) => {
            out.reserve((buf.len() / 2) * 4);
            for ga in buf.as_chunks::<2>().0 {
                out.extend_from_slice(&[ga[0], ga[0], ga[0], ga[1]]);
            }
            true
        }
        (tiff::ColorType::RGBA(16), tiff::decoder::DecodingResult::U16(buf)) => {
            out.reserve(buf.len());
            for px in buf.as_chunks::<4>().0 {
                out.extend_from_slice(&[
                    (px[0] >> 8) as u8,
                    (px[1] >> 8) as u8,
                    (px[2] >> 8) as u8,
                    (px[3] >> 8) as u8,
                ]);
            }
            true
        }
        (tiff::ColorType::RGB(16), tiff::decoder::DecodingResult::U16(buf)) => {
            out.reserve((buf.len() / 3) * 4);
            for px in buf.as_chunks::<3>().0 {
                out.extend_from_slice(&[(px[0] >> 8) as u8, (px[1] >> 8) as u8, (px[2] >> 8) as u8, 255]);
            }
            true
        }
        _ => false,
    }
}
