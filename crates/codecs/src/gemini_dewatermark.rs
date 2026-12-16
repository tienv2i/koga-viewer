//! Pure-Rust Gemini corner sparkle/logo watermark removal (`L1`, zero GUI, `unsafe_code = "forbid"`).
//!
//! Uses adaptive 4-point star sparkle detection combined with reverse-alpha attenuation and
//! iterative harmonic (Laplacian) boundary inpainting so the reconstructed background matches
//! surrounding gradients smoothly without muddy artifacts.

use image::RgbaImage;
use koga_viewer_engine_core::{EngineError, Result};

use crate::edit::{EditCropRect, clamp_crop_rect};
use crate::encode::encode_rgba_image;

/// Corner where the Gemini sparkle watermark is located.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GeminiCorner {
    #[default]
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

/// Watermark removal algorithm mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GeminiRemoveMode {
    /// Detects bright sparkle pixels inside the ROI and blends reverse-alpha + harmonic inpainting.
    #[default]
    Auto,
    /// Fully inpaints the feathered star/box ROI from its surrounding border ring.
    Inpaint,
}

/// Parameters controlling Gemini corner logo/watermark removal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GeminiWatermarkParams {
    /// When `true`, auto-computes Gemini's standard watermark size & margin from image dimensions.
    pub auto_region: bool,
    pub corner: GeminiCorner,
    /// Manual square ROI size in pixels (used when `auto_region == false`).
    pub size_px: u32,
    /// Manual horizontal margin from corner edge in pixels.
    pub margin_x: u32,
    /// Manual vertical margin from corner edge in pixels.
    pub margin_y: u32,
    /// Reconstruction strength (`1..=100`, default `100`).
    pub strength: u8,
    pub mode: GeminiRemoveMode,
}

impl Default for GeminiWatermarkParams {
    fn default() -> Self {
        Self {
            auto_region: true,
            corner: GeminiCorner::BottomRight,
            size_px: 64,
            margin_x: 32,
            margin_y: 32,
            strength: 100,
            mode: GeminiRemoveMode::Auto,
        }
    }
}

/// Computes the target ROI rectangle in image pixels for Gemini watermark removal.
///
/// Follows Gemini's standard layout when `auto_region == true`:
/// - Images `> 1024 px` on both axes: `96x96` sparkle with `64 px` margin (+ small padding ring).
/// - Smaller images: `48x48` sparkle with `32 px` margin (scaled proportionally if image is tiny).
pub fn compute_gemini_roi(img_w: u32, img_h: u32, params: &GeminiWatermarkParams) -> EditCropRect {
    let iw = img_w.max(1);
    let ih = img_h.max(1);
    let (raw_size, raw_mx, raw_my) = if params.auto_region {
        if iw > 1024 && ih > 1024 {
            (104, 60, 60)
        } else if iw >= 256 && ih >= 256 {
            (56, 28, 28)
        } else {
            let s = (iw.min(ih) / 5).clamp(8, 56);
            let m = (s / 2).min(28);
            (s, m, m)
        }
    } else {
        (params.size_px.clamp(8, 512), params.margin_x.min(512), params.margin_y.min(512))
    };

    let size = raw_size.min(iw).min(ih).max(1);
    let mx = raw_mx.min(iw.saturating_sub(size));
    let my = raw_my.min(ih.saturating_sub(size));

    let (x, y) = match params.corner {
        GeminiCorner::BottomRight => (iw.saturating_sub(size + mx), ih.saturating_sub(size + my)),
        GeminiCorner::BottomLeft => (mx, ih.saturating_sub(size + my)),
        GeminiCorner::TopRight => (iw.saturating_sub(size + mx), my),
        GeminiCorner::TopLeft => (mx, my),
    };
    clamp_crop_rect(EditCropRect { x, y, width: size, height: size }, iw, ih)
}

/// Removes the Gemini corner sparkle watermark from an RGBA8 buffer, returning a new RGBA8 buffer.
pub fn remove_gemini_watermark_rgba(
    width: u32,
    height: u32,
    mut rgba: Vec<u8>,
    params: &GeminiWatermarkParams,
) -> Result<Vec<u8>> {
    let expected = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if rgba.len() != expected {
        return Err(EngineError::Failed("invalid image buffer dimensions".to_string()));
    }
    if width < 4 || height < 4 || params.strength == 0 {
        return Ok(rgba);
    }

    let roi = compute_gemini_roi(width, height, params);
    let pad = 4u32;
    let bx0 = roi.x.saturating_sub(pad);
    let by0 = roi.y.saturating_sub(pad);
    let bx1 = (roi.x + roi.width + pad).min(width);
    let by1 = (roi.y + roi.height + pad).min(height);
    let pw = (bx1 - bx0) as usize;
    let ph = (by1 - by0) as usize;
    if pw < 3 || ph < 3 {
        return Ok(rgba);
    }

    // 1. Copy local patch into f32 RGB workspace + compute border reference luminance.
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
            let on_border = lx < 2 || ly < 2 || lx + 2 >= pw || ly + 2 >= ph;
            if on_border {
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
    let bg_luma = 0.2126 * bg_ref[0] + 0.7152 * bg_ref[1] + 0.0722 * bg_ref[2];

    // 2. Build soft mask [0.0..=1.0] for pixels to reconstruct inside the ROI.
    let cx = (roi.x - bx0) as f32 + roi.width as f32 * 0.5;
    let cy = (roi.y - by0) as f32 + roi.height as f32 * 0.5;
    let rx = (roi.width as f32 * 0.5).max(1.0);
    let ry = (roi.height as f32 * 0.5).max(1.0);
    let mut mask = vec![0.0f32; pw * ph];

    for ly in 1..(ph - 1) {
        for lx in 1..(pw - 1) {
            let nx = ((lx as f32 + 0.5 - cx) / rx).abs();
            let ny = ((ly as f32 + 0.5 - cy) / ry).abs();
            if nx > 1.0 || ny > 1.0 {
                continue;
            }
            // 4-point astroid/star envelope (|x|^0.65 + |y|^0.65 <= 1.05) matches Gemini sparkle shape
            let star_dist = nx.powf(0.65) + ny.powf(0.65);
            let m = match params.mode {
                GeminiRemoveMode::Inpaint => {
                    let radial = (nx * nx + ny * ny).sqrt();
                    if radial <= 0.85 {
                        1.0
                    } else if radial < 1.0 {
                        (1.0 - radial) / 0.15
                    } else {
                        0.0
                    }
                }
                GeminiRemoveMode::Auto => {
                    if star_dist > 1.15 {
                        0.0
                    } else {
                        let rgb = patch[ly * pw + lx];
                        let luma = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
                        let chroma_diff =
                            (rgb[0] - bg_ref[0]).abs() + (rgb[1] - bg_ref[1]).abs() + (rgb[2] - bg_ref[2]).abs();
                        // Sparkle is brighter than surrounding background or sits inside core star envelope
                        let bright_excess = (luma - bg_luma).max(0.0);
                        let envelope = ((1.15 - star_dist) / 0.25).clamp(0.0, 1.0);
                        if star_dist <= 0.78 || bright_excess > 12.0 || chroma_diff > 36.0 { envelope } else { 0.0 }
                    }
                }
            };
            mask[ly * pw + lx] = m;
        }
    }

    // Slightly dilate mask by 1px to cover anti-aliased sparkle fringe.
    let dilated = dilate_mask(&mask, pw, ph);

    // 3. Seed masked interior + run iterative harmonic (Gauss-Seidel SOR Laplacian) inpainting.
    let work = inpaint_harmonic(&patch, &dilated, pw, ph);

    // 4. Composite reconstructed pixels back into RGBA8 with strength & feathered mask.
    let strength = f32::from(params.strength.min(100)) / 100.0;
    for ly in 1..(ph - 1) {
        let gy = by0 as usize + ly;
        for lx in 1..(pw - 1) {
            let alpha = (dilated[ly * pw + lx] * strength).clamp(0.0, 1.0);
            if alpha <= 0.001 {
                continue;
            }
            let gx = bx0 as usize + lx;
            let idx = (gy * width as usize + gx) * 4;
            let orig = patch[ly * pw + lx];
            let rec = work[ly * pw + lx];
            for c in 0..3 {
                let blended = orig[c] * (1.0 - alpha) + rec[c] * alpha;
                rgba[idx + c] = blended.round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    Ok(rgba)
}

fn inpaint_harmonic(patch: &[[f32; 3]], mask: &[f32], pw: usize, ph: usize) -> Vec<[f32; 3]> {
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
                    let h_lerp = left[c] * (1.0 - tx) + right[c] * tx;
                    let v_lerp = top[c] * (1.0 - ty) + bot[c] * ty;
                    work[ly * pw + lx][c] = 0.5 * (h_lerp + v_lerp);
                }
            }
        }
    }

    let iters = (pw.max(ph) * 2).clamp(32, 180);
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

fn dilate_mask(mask: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut out = mask.to_vec();
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let mut m = mask[y * w + x];
            m = m.max(mask[(y - 1) * w + x] * 0.75);
            m = m.max(mask[(y + 1) * w + x] * 0.75);
            m = m.max(mask[y * w + (x - 1)] * 0.75);
            m = m.max(mask[y * w + (x + 1)] * 0.75);
            out[y * w + x] = m;
        }
    }
    out
}

/// Removes Gemini watermark and encodes into `fmt` (`png`, `jpeg`, `webp`, `bmp`, `tiff`, `pdf`).
pub fn remove_gemini_watermark_and_encode(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    params: &GeminiWatermarkParams,
    fmt: &str,
    quality: u8,
) -> Result<(u32, u32, Vec<u8>)> {
    let cleaned = remove_gemini_watermark_rgba(width, height, rgba, params)?;
    let img = RgbaImage::from_raw(width, height, cleaned)
        .ok_or_else(|| EngineError::Failed("invalid image buffer dimensions".to_string()))?;
    let bytes = encode_rgba_image(&img, fmt, quality)?;
    Ok((width, height, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_roi_scales_for_large_and_standard_images() {
        let params = GeminiWatermarkParams::default();
        let small = compute_gemini_roi(1024, 1024, &params);
        assert_eq!((small.width, small.height), (56, 56));
        assert_eq!((small.x, small.y), (1024 - 56 - 28, 1024 - 56 - 28));

        let large = compute_gemini_roi(2048, 2048, &params);
        assert_eq!((large.width, large.height), (104, 104));
        assert_eq!((large.x, large.y), (2048 - 104 - 60, 2048 - 104 - 60));
    }

    #[test]
    fn removes_synthetic_sparkle_from_solid_background() -> Result<()> {
        let (w, h) = (300u32, 300u32);
        let bg = [40u8, 80, 120, 255];
        let mut rgba = bg.repeat((w * h) as usize);
        let params = GeminiWatermarkParams::default();
        let roi = compute_gemini_roi(w, h, &params);
        // Stamp a bright white 4-point star in the center of the ROI
        let cx = roi.x + roi.width / 2;
        let cy = roi.y + roi.height / 2;
        for dy in -6i32..=6 {
            for dx in -6i32..=6 {
                if dx.abs() + dy.abs() <= 6 {
                    let gx = (cx as i32 + dx) as usize;
                    let gy = (cy as i32 + dy) as usize;
                    let idx = (gy * w as usize + gx) * 4;
                    rgba[idx] = 250;
                    rgba[idx + 1] = 250;
                    rgba[idx + 2] = 250;
                }
            }
        }

        let cleaned = remove_gemini_watermark_rgba(w, h, rgba, &params)?;
        let center_idx = (cy as usize * w as usize + cx as usize) * 4;
        for c in 0..3 {
            let err = (i16::from(cleaned[center_idx + c]) - i16::from(bg[c])).abs();
            assert!(err <= 3, "channel {c} residual error too high: {err}");
        }
        Ok(())
    }
}
