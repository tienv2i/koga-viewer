//! Pure-Rust Multi-Region Watermark Remover (`L1`, zero GUI, `unsafe_code = "forbid"`).
//!
//! Supports multiple rectangular or elliptical watermark regions with 3 reconstruction methods:
//! - `SmartInpaint`: boundary-seeded harmonic (Laplacian) diffusion
//! - `AutoDetect`: adaptive bright/dark watermark stroke detection + harmonic inpaint
//! - `ClonePatch`: feathered texture copy from the cleanest adjacent neighborhood

use image::RgbaImage;
use koga_viewer_engine_core::{EngineError, Result};

use crate::edit::{EditCropRect, clamp_crop_rect};
use crate::encode::encode_rgba_image;

/// Shape of a watermark region mask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WatermarkShape {
    #[default]
    Rectangle,
    Ellipse,
}

/// Watermark reconstruction method.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WatermarkMethod {
    /// Fully reconstructs the region via harmonic diffusion from surrounding pixels.
    #[default]
    SmartInpaint,
    /// Detects bright/dark watermark strokes inside the region and inpaints only those pixels.
    AutoDetect,
    /// Copies clean texture from an adjacent border patch with smooth feathering.
    ClonePatch,
}

/// Single watermark region in image pixel coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WatermarkRegion {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub shape: WatermarkShape,
}

/// Parameters controlling multi-region watermark removal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatermarkRemoveParams {
    pub regions: Vec<WatermarkRegion>,
    pub method: WatermarkMethod,
    /// Blending strength (`0..=100`, default `100`).
    pub strength: u8,
    /// Soft edge feather radius in pixels (`0..=24`, default `4`).
    pub feather_px: u8,
    /// Stroke detection sensitivity for [`WatermarkMethod::AutoDetect`] (`1..=100`, default `55`).
    pub sensitivity: u8,
}

impl Default for WatermarkRemoveParams {
    fn default() -> Self {
        Self {
            regions: Vec::new(),
            method: WatermarkMethod::SmartInpaint,
            strength: 100,
            feather_px: 4,
            sensitivity: 55,
        }
    }
}

/// Removes all configured watermark regions from an RGBA8 image buffer.
pub fn remove_watermarks_rgba(
    width: u32,
    height: u32,
    mut rgba: Vec<u8>,
    params: &WatermarkRemoveParams,
) -> Result<Vec<u8>> {
    let expected = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if rgba.len() != expected {
        return Err(EngineError::Failed("invalid image buffer dimensions".to_string()));
    }
    if width < 4 || height < 4 || params.strength == 0 || params.regions.is_empty() {
        return Ok(rgba);
    }

    for &region in &params.regions {
        apply_single_region(width, height, &mut rgba, region, params);
    }
    Ok(rgba)
}

fn apply_single_region(
    width: u32,
    height: u32,
    rgba: &mut [u8],
    region: WatermarkRegion,
    params: &WatermarkRemoveParams,
) {
    let roi = clamp_crop_rect(
        EditCropRect { x: region.x, y: region.y, width: region.width, height: region.height },
        width,
        height,
    );
    let pad = 4u32;
    let bx0 = roi.x.saturating_sub(pad);
    let by0 = roi.y.saturating_sub(pad);
    let bx1 = (roi.x + roi.width + pad).min(width);
    let by1 = (roi.y + roi.height + pad).min(height);
    let pw = (bx1 - bx0) as usize;
    let ph = (by1 - by0) as usize;
    if pw < 3 || ph < 3 {
        return;
    }

    let mut patch = vec![[0.0f32; 3]; pw * ph];
    let mut border_sum = [0.0f32; 3];
    let mut border_cnt = 0.0f32;
    for ly in 0..ph {
        let gy = by0 as usize + ly;
        for lx in 0..pw {
            let gx = bx0 as usize + lx;
            let idx = (gy * width as usize + gx) * 4;
            let rgb = [f32::from(rgba[idx]), f32::from(rgba[idx + 1]), f32::from(rgba[idx + 2])];
            patch[ly * pw + lx] = rgb;
            if lx < 2 || ly < 2 || lx + 2 >= pw || ly + 2 >= ph {
                border_sum[0] += rgb[0];
                border_sum[1] += rgb[1];
                border_sum[2] += rgb[2];
                border_cnt += 1.0;
            }
        }
    }
    let bg_ref = if border_cnt > 0.0 {
        [border_sum[0] / border_cnt, border_sum[1] / border_cnt, border_sum[2] / border_cnt]
    } else {
        [128.0, 128.0, 128.0]
    };

    let mask = build_region_mask(pw, ph, roi, bx0, by0, region.shape, &patch, bg_ref, params);
    let reconstructed = match params.method {
        WatermarkMethod::ClonePatch => clone_adjacent_patch(width, height, rgba, roi, bx0, by0, pw, ph),
        WatermarkMethod::SmartInpaint | WatermarkMethod::AutoDetect => inpaint_region_harmonic(&patch, &mask, pw, ph),
    };

    let strength = f32::from(params.strength.min(100)) / 100.0;
    for ly in 1..(ph - 1) {
        let gy = by0 as usize + ly;
        for lx in 1..(pw - 1) {
            let alpha = (mask[ly * pw + lx] * strength).clamp(0.0, 1.0);
            if alpha <= 0.001 {
                continue;
            }
            let gx = bx0 as usize + lx;
            let idx = (gy * width as usize + gx) * 4;
            let orig = patch[ly * pw + lx];
            let rec = reconstructed[ly * pw + lx];
            for c in 0..3 {
                let v = orig[c] * (1.0 - alpha) + rec[c] * alpha;
                rgba[idx + c] = v.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_region_mask(
    pw: usize,
    ph: usize,
    roi: EditCropRect,
    bx0: u32,
    by0: u32,
    shape: WatermarkShape,
    patch: &[[f32; 3]],
    bg_ref: [f32; 3],
    params: &WatermarkRemoveParams,
) -> Vec<f32> {
    let mut mask = vec![0.0f32; pw * ph];
    let rx0 = (roi.x - bx0) as f32;
    let ry0 = (roi.y - by0) as f32;
    let rw = roi.width.max(1) as f32;
    let rh = roi.height.max(1) as f32;
    let cx = rx0 + rw * 0.5;
    let cy = ry0 + rh * 0.5;
    let feather = f32::from(params.feather_px.min(24)).max(1.0);
    let det_thresh = (105.0 - f32::from(params.sensitivity.clamp(1, 100))) * 0.85;

    for ly in 1..(ph - 1) {
        for lx in 1..(pw - 1) {
            let x = lx as f32 + 0.5;
            let y = ly as f32 + 0.5;
            let geom = match shape {
                WatermarkShape::Rectangle => {
                    let dx = (x - rx0).min(rx0 + rw - x);
                    let dy = (y - ry0).min(ry0 + rh - y);
                    let edge_dist = dx.min(dy);
                    if edge_dist <= 0.0 { 0.0 } else { (edge_dist / feather).clamp(0.0, 1.0) }
                }
                WatermarkShape::Ellipse => {
                    let nx = (x - cx) / (rw * 0.5).max(1.0);
                    let ny = (y - cy) / (rh * 0.5).max(1.0);
                    let d = (nx * nx + ny * ny).sqrt();
                    let band = (feather / (rw.min(rh) * 0.5).max(1.0)).clamp(0.05, 0.5);
                    if d >= 1.0 { 0.0 } else { ((1.0 - d) / band).clamp(0.0, 1.0) }
                }
            };
            if geom <= 0.0 {
                continue;
            }
            mask[ly * pw + lx] = match params.method {
                WatermarkMethod::AutoDetect => {
                    let p = patch[ly * pw + lx];
                    let diff = ((p[0] - bg_ref[0]).abs() + (p[1] - bg_ref[1]).abs() + (p[2] - bg_ref[2]).abs()) / 3.0;
                    if diff >= det_thresh { geom } else { 0.0 }
                }
                WatermarkMethod::SmartInpaint | WatermarkMethod::ClonePatch => geom,
            };
        }
    }
    mask
}

#[allow(clippy::too_many_arguments)]
fn clone_adjacent_patch(
    width: u32,
    height: u32,
    rgba: &[u8],
    roi: EditCropRect,
    bx0: u32,
    by0: u32,
    pw: usize,
    ph: usize,
) -> Vec<[f32; 3]> {
    // Pick the best adjacent non-overlapping direction (above, below, left, right)
    let (off_x, off_y): (i32, i32) = if roi.y >= roi.height {
        (0, -(roi.height as i32))
    } else if roi.y + roi.height * 2 <= height {
        (0, roi.height as i32)
    } else if roi.x >= roi.width {
        (-(roi.width as i32), 0)
    } else if roi.x + roi.width * 2 <= width {
        (roi.width as i32, 0)
    } else {
        (0, -(roi.height as i32 / 2).max(1))
    };

    let mut out = vec![[0.0f32; 3]; pw * ph];
    for ly in 0..ph {
        let sy = (by0 as i32 + ly as i32 + off_y).clamp(0, height as i32 - 1) as usize;
        for lx in 0..pw {
            let sx = (bx0 as i32 + lx as i32 + off_x).clamp(0, width as i32 - 1) as usize;
            let idx = (sy * width as usize + sx) * 4;
            out[ly * pw + lx] = [f32::from(rgba[idx]), f32::from(rgba[idx + 1]), f32::from(rgba[idx + 2])];
        }
    }
    out
}

fn inpaint_region_harmonic(patch: &[[f32; 3]], mask: &[f32], pw: usize, ph: usize) -> Vec<[f32; 3]> {
    let mut work = patch.to_vec();
    for ly in 1..(ph - 1) {
        for lx in 1..(pw - 1) {
            if mask[ly * pw + lx] > 0.05 {
                let tx = lx as f32 / (pw - 1) as f32;
                let ty = ly as f32 / (ph - 1) as f32;
                let left = patch[ly * pw];
                let right = patch[ly * pw + (pw - 1)];
                let top = patch[lx];
                let bot = patch[(ph - 1) * pw + lx];
                for c in 0..3 {
                    work[ly * pw + lx][c] =
                        0.5 * (left[c] * (1.0 - tx) + right[c] * tx + top[c] * (1.0 - ty) + bot[c] * ty);
                }
            }
        }
    }

    let iters = (pw.max(ph) * 2).clamp(32, 160);
    let omega = 1.65f32;
    for _ in 0..iters {
        for ly in 1..(ph - 1) {
            for lx in 1..(pw - 1) {
                let i = ly * pw + lx;
                if mask[i] <= 0.05 {
                    continue;
                }
                let up = work[(ly - 1) * pw + lx];
                let dn = work[(ly + 1) * pw + lx];
                let lt = work[ly * pw + (lx - 1)];
                let rt = work[ly * pw + (lx + 1)];
                let cur = work[i];
                for c in 0..3 {
                    let avg = 0.25 * (up[c] + dn[c] + lt[c] + rt[c]);
                    work[i][c] = (cur[c] + omega * (avg - cur[c])).clamp(0.0, 255.0);
                }
            }
        }
    }
    work
}

/// Removes watermarks and encodes into `fmt` (`png`, `jpeg`, `webp`, `bmp`, `tiff`, `pdf`).
pub fn remove_watermarks_and_encode(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    params: &WatermarkRemoveParams,
    fmt: &str,
    quality: u8,
) -> Result<(u32, u32, Vec<u8>)> {
    let cleaned = remove_watermarks_rgba(width, height, rgba, params)?;
    let img = RgbaImage::from_raw(width, height, cleaned)
        .ok_or_else(|| EngineError::Failed("invalid image buffer dimensions".to_string()))?;
    let bytes = encode_rgba_image(&img, fmt, quality)?;
    Ok((width, height, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smart_inpaint_cleans_stamped_rectangle_watermark() -> Result<()> {
        let (w, h) = (64u32, 64u32);
        let bg = [80u8, 120, 160, 255];
        let mut rgba = bg.repeat((w * h) as usize);
        for y in 24..36 {
            for x in 20..44 {
                let i = ((y * w + x) * 4) as usize;
                rgba[i] = 250;
                rgba[i + 1] = 250;
                rgba[i + 2] = 250;
            }
        }
        let params = WatermarkRemoveParams {
            regions: vec![WatermarkRegion { x: 18, y: 22, width: 28, height: 16, shape: WatermarkShape::Rectangle }],
            method: WatermarkMethod::SmartInpaint,
            strength: 100,
            feather_px: 2,
            sensitivity: 55,
        };
        let out = remove_watermarks_rgba(w, h, rgba, &params)?;
        let c = ((30 * w + 32) * 4) as usize;
        for ch in 0..3 {
            let err = (i16::from(out[c + ch]) - i16::from(bg[ch])).abs();
            assert!(err <= 3, "channel {ch} residual too high: {err}");
        }
        Ok(())
    }
}
