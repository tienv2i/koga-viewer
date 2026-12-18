//! Gemini sparkle removal using Photon Painter templates and a multi-scale fallback.
mod adaptive;
mod inpaint;
mod resized;
mod templates;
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
    /// Auto-detects the 4-point sparkle (including resized images) and restores pixels via Reverse Alpha Blending.
    #[default]
    Auto,
    /// Fully inpaints the feathered box ROI from its surrounding border ring.
    Inpaint,
}

/// Parameters controlling Gemini corner logo/watermark removal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GeminiWatermarkParams {
    /// When `true`, auto-detects Gemini's sparkle size & position in the selected corner.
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

/// Computes the nominal target ROI rectangle in image pixels for Gemini watermark removal.
///
/// Follows Gemini's standard layout when `auto_region == true`:
/// - Images `> 1024 px` on both axes: `96x96` sparkle with `64 px` margin (`104x104` padded overlay).
/// - Smaller images: `48x48` sparkle with `32 px` margin (`56x56` padded overlay).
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
    if width < 8 || height < 8 || params.strength == 0 {
        return Ok(rgba);
    }

    if params.mode == GeminiRemoveMode::Auto {
        if templates::remove(width, height, &mut rgba, params) {
            return Ok(rgba);
        }
        let roi = if params.auto_region {
            let Some(found) = resized::detect_gemini_roi(width, height, &rgba, params.corner) else {
                return Ok(rgba);
            };
            found
        } else {
            compute_gemini_roi(width, height, params)
        };
        adaptive::apply_reverse_alpha(width, height, &mut rgba, roi, params.strength);
        return Ok(rgba);
    }
    let roi = compute_gemini_roi(width, height, params);
    inpaint::apply_harmonic_inpaint(width, height, &mut rgba, roi, params.strength);
    Ok(rgba)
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
        // Stamp an alpha-blended 4-point Gemini star at a non-standard resized position (36x36, margin 66x66)
        let sz = 36usize;
        let ox = w as usize - sz - 66;
        let oy = h as usize - sz - 66;
        let alpha = resized::build_gemini_star_alpha(sz);
        for y in 0..sz {
            for x in 0..sz {
                let a = alpha[y * sz + x] * 0.7;
                if a > 0.001 {
                    let idx = ((oy + y) * w as usize + (ox + x)) * 4;
                    for c in 0..3 {
                        rgba[idx + c] = (f32::from(bg[c]) * (1.0 - a) + 255.0 * a).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }

        let params = GeminiWatermarkParams::default();
        let cleaned = remove_gemini_watermark_rgba(w, h, rgba, &params)?;
        let center_idx = ((oy + sz / 2) * w as usize + (ox + sz / 2)) * 4;
        for c in 0..3 {
            let err = (i16::from(cleaned[center_idx + c]) - i16::from(bg[c])).abs();
            assert!(err <= 4, "channel {c} residual error too high: {err}");
        }
        Ok(())
    }
}
