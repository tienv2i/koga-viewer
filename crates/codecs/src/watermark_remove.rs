//! Pure-Rust Multi-Region Watermark Remover + optional native LaMa ONNX AI inpainting (`L1`, zero GUI, `unsafe_code = "forbid"`).
//!
//! Supports multiple rectangular or elliptical watermark regions with 4 reconstruction methods:
//! - `SmartInpaint`: boundary-seeded harmonic (Laplacian) diffusion
//! - `AutoDetect`: local bilinear background estimation + 2px dilated stroke detection + harmonic inpaint
//! - `ClonePatch`: 8-direction multi-offset best-border-match patch copy with color/luminance matching
//! - `AiInpaint`: native `ort` LaMa ONNX neural inpainting on context-cropped `512×512` neighborhoods

use image::RgbaImage;
use photon_image_viewer_engine_core::{EngineError, Result};

use crate::edit::{EditCropRect, clamp_crop_rect};
use crate::encode::encode_rgba_image;
use crate::watermark_onnx::inpaint_region_lama;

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
    /// Detects bright/dark watermark strokes against a local bilinear background and inpaints only those pixels.
    AutoDetect,
    /// Searches 8 adjacent directions for the best border-matching texture patch and color-matches it.
    ClonePatch,
    /// Runs native LaMa ONNX (`ort`) neural inpainting on a context crop around each region.
    AiInpaint,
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
        if params.method == WatermarkMethod::AiInpaint {
            inpaint_region_lama(width, height, &mut rgba, region, params.feather_px, params.strength)?;
        } else {
            apply_single_region(width, height, &mut rgba, region, params);
        }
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
    for ly in 0..ph {
        let gy = by0 as usize + ly;
        for lx in 0..pw {
            let gx = bx0 as usize + lx;
            let idx = (gy * width as usize + gx) * 4;
            patch[ly * pw + lx] = [f32::from(rgba[idx]), f32::from(rgba[idx + 1]), f32::from(rgba[idx + 2])];
        }
    }

    let mask = build_region_mask(pw, ph, roi, bx0, by0, region.shape, &patch, params);
    let reconstructed = match params.method {
        WatermarkMethod::ClonePatch => clone_best_neighbor_patch(width, height, rgba, &patch, roi, bx0, by0, pw, ph),
        WatermarkMethod::SmartInpaint | WatermarkMethod::AutoDetect | WatermarkMethod::AiInpaint => {
            inpaint_region_harmonic(&patch, &mask, pw, ph)
        }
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
    let det_thresh = (104.0 - f32::from(params.sensitivity.clamp(1, 100))) * 0.72;

    for ly in 1..(ph - 1) {
        let ty = ly as f32 / (ph - 1) as f32;
        let left = patch[ly * pw];
        let right = patch[ly * pw + (pw - 1)];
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
                    // Local bilinear background estimate from all 4 border edges handles gradients cleanly.
                    let tx = lx as f32 / (pw - 1) as f32;
                    let top = patch[lx];
                    let bot = patch[(ph - 1) * pw + lx];
                    let p = patch[ly * pw + lx];
                    let mut diff_sum = 0.0f32;
                    for c in 0..3 {
                        let local_bg = 0.5 * (left[c] * (1.0 - tx) + right[c] * tx + top[c] * (1.0 - ty) + bot[c] * ty);
                        diff_sum += (p[c] - local_bg).abs();
                    }
                    let diff = diff_sum / 3.0;
                    if diff >= det_thresh { geom } else { 0.0 }
                }
                WatermarkMethod::SmartInpaint | WatermarkMethod::ClonePatch | WatermarkMethod::AiInpaint => geom,
            };
        }
    }

    if params.method == WatermarkMethod::AutoDetect {
        // Dilate detected strokes by 2px so anti-aliased text/logo fringes are cleanly removed.
        let d1 = dilate_soft_mask(&mask, pw, ph, 0.85);
        return dilate_soft_mask(&d1, pw, ph, 0.65);
    }
    mask
}

fn dilate_soft_mask(mask: &[f32], w: usize, h: usize, decay: f32) -> Vec<f32> {
    let mut out = mask.to_vec();
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let mut m = mask[y * w + x];
            m = m.max(mask[(y - 1) * w + x] * decay);
            m = m.max(mask[(y + 1) * w + x] * decay);
            m = m.max(mask[y * w + (x - 1)] * decay);
            m = m.max(mask[y * w + (x + 1)] * decay);
            out[y * w + x] = m;
        }
    }
    out
}

/// Evaluates 8 surrounding directions (plus multi-offset shifts), selects the patch with the lowest
/// outer-border MSE, and applies smooth per-channel luminance/color matching to eliminate copy seams.
#[allow(clippy::too_many_arguments)]
fn clone_best_neighbor_patch(
    width: u32,
    height: u32,
    rgba: &[u8],
    target_patch: &[[f32; 3]],
    roi: EditCropRect,
    bx0: u32,
    by0: u32,
    pw: usize,
    ph: usize,
) -> Vec<[f32; 3]> {
    let rw = roi.width.max(4) as i32;
    let rh = roi.height.max(4) as i32;
    let dirs: [(i32, i32); 8] = [(0, -1), (0, 1), (-1, 0), (1, 0), (-1, -1), (1, -1), (-1, 1), (1, 1)];

    let mut best_off = (0i32, -(rh / 2).max(1));
    let mut best_err = f32::INFINITY;
    let mut best_delta = [0.0f32; 3];

    for mult_num in [2i32, 3] {
        for &(dx, dy) in &dirs {
            let ox = dx * rw * mult_num / 2;
            let oy = dy * rh * mult_num / 2;
            let sx0 = bx0 as i32 + ox;
            let sy0 = by0 as i32 + oy;
            if sx0 < 0 || sy0 < 0 || sx0 + pw as i32 > width as i32 || sy0 + ph as i32 > height as i32 {
                continue;
            }
            let (err, delta) = score_border_match(width, rgba, target_patch, sx0 as usize, sy0 as usize, pw, ph);
            if err < best_err {
                best_err = err;
                best_off = (ox, oy);
                best_delta = delta;
            }
        }
    }

    let mut out = vec![[0.0f32; 3]; pw * ph];
    for ly in 0..ph {
        let sy = (by0 as i32 + ly as i32 + best_off.1).clamp(0, height as i32 - 1) as usize;
        for lx in 0..pw {
            let sx = (bx0 as i32 + lx as i32 + best_off.0).clamp(0, width as i32 - 1) as usize;
            let idx = (sy * width as usize + sx) * 4;
            for c in 0..3 {
                out[ly * pw + lx][c] = (f32::from(rgba[idx + c]) + best_delta[c]).clamp(0.0, 255.0);
            }
        }
    }
    out
}

fn score_border_match(
    width: u32,
    rgba: &[u8],
    target_patch: &[[f32; 3]],
    sx0: usize,
    sy0: usize,
    pw: usize,
    ph: usize,
) -> (f32, [f32; 3]) {
    let mut sum_diff = [0.0f32; 3];
    let mut mse = 0.0f32;
    let mut cnt = 0.0f32;
    for ly in 0..ph {
        let on_y = ly < 3 || ly + 3 >= ph;
        for lx in 0..pw {
            if !on_y && lx >= 3 && lx + 3 < pw {
                continue;
            }
            let t = target_patch[ly * pw + lx];
            let s_idx = ((sy0 + ly) * width as usize + (sx0 + lx)) * 4;
            for c in 0..3 {
                let d = t[c] - f32::from(rgba[s_idx + c]);
                sum_diff[c] += d;
                mse += d * d;
            }
            cnt += 1.0;
        }
    }
    if cnt <= 0.0 {
        return (f32::INFINITY, [0.0; 3]);
    }
    let delta = [
        (sum_diff[0] / cnt).clamp(-45.0, 45.0),
        (sum_diff[1] / cnt).clamp(-45.0, 45.0),
        (sum_diff[2] / cnt).clamp(-45.0, 45.0),
    ];
    (mse / (cnt * 3.0), delta)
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

    let iters = (pw.max(ph) * 2).clamp(40, 180);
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
            assert!(err <= 3, "channel {ch} residual error too high: {err}");
        }
        Ok(())
    }

    #[test]
    fn clone_patch_picks_best_matching_direction_and_color_matches() -> Result<()> {
        let (w, h) = (96u32, 96u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        // Left half bright red, right half clean blue; place watermark on right half so clone picks right/vertical blue
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let px = if x < 48 { [220u8, 40, 40, 255] } else { [50u8, 90, 180, 255] };
                rgba[i..i + 4].copy_from_slice(&px);
            }
        }
        for y in 40..56 {
            for x in 60..76 {
                let i = ((y * w + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let params = WatermarkRemoveParams {
            regions: vec![WatermarkRegion { x: 60, y: 40, width: 16, height: 16, shape: WatermarkShape::Rectangle }],
            method: WatermarkMethod::ClonePatch,
            strength: 100,
            feather_px: 2,
            sensitivity: 55,
        };
        let out = remove_watermarks_rgba(w, h, rgba, &params)?;
        let c = ((48 * w + 68) * 4) as usize;
        assert!(out[c + 2] > 160 && out[c] < 70, "expected blue clone match, got {:?}", &out[c..c + 3]);
        Ok(())
    }
}
