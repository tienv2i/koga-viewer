//! Gemini sparkle removal using Photon Painter templates and a multi-scale fallback.

mod adaptive;
mod inpaint;
mod resized;
mod templates;

use image::RgbaImage;
use photon_image_viewer_engine_core::{EngineError, Result};

use crate::edit::{EditCropRect, clamp_crop_rect};
use crate::encode::encode_rgba_image;

/// Banana 3 uses the `48×48` sparkle at ~30% peak opacity vs ~50.6% (`129/255`) in `bg_48.alpha`.
pub(crate) const BANANA3_ALPHA_SCALE: f32 = 0.595;

/// Watermark size preset for Gemini reverse alpha blending (matches Photon Painter).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GeminiSizePreset {
    #[default]
    Auto,
    /// Gemini Banana 3 (`48×48`, margin `96 px`, ~30% opacity).
    Banana3,
    /// Classic Gemini small (`48×48`, margin `32 px`, ~50% opacity).
    Small,
    /// Classic Gemini large (`96×96`, margin `64 px`, ~50% opacity).
    Large,
}

impl GeminiSizePreset {
    pub const ALL_CANDIDATES: &'static [Self] = &[Self::Banana3, Self::Large, Self::Small];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Banana3 => "banana3",
            Self::Small => "small",
            Self::Large => "large",
        }
    }

    /// Resolves `Auto` using Gemini's classic dimension rule (`> 1024` on both axes => `Large`).
    pub const fn resolve(self, width: u32, height: u32) -> Self {
        match self {
            Self::Auto => {
                if width > 1024 && height > 1024 {
                    Self::Large
                } else {
                    Self::Small
                }
            }
            concrete => concrete,
        }
    }

    /// Returns `(dimension_px, corner_margin_px)` for a concrete preset.
    pub const fn metrics(self) -> (u32, u32) {
        match self {
            Self::Banana3 => (48, 96),
            Self::Large => (96, 64),
            Self::Small | Self::Auto => (48, 32),
        }
    }

    /// Returns the baseline alpha multiplier relative to the embedded `bg_{48,96}.alpha` map.
    pub const fn default_alpha_scale(self) -> f32 {
        match self {
            Self::Banana3 => BANANA3_ALPHA_SCALE,
            Self::Small | Self::Large | Self::Auto => 1.0,
        }
    }
}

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
    /// Auto-detects the 4-point sparkle (including Banana 3 & resized images) and restores via Reverse Alpha Blending.
    #[default]
    Auto,
    /// Fully inpaints the feathered box ROI from its surrounding border ring.
    Inpaint,
}

/// Diagnostic result from Gemini watermark detection & removal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeminiDetectionReport {
    pub detected: bool,
    pub applied: bool,
    pub score: f32,
    pub resolved_size: GeminiSizePreset,
    pub rect: EditCropRect,
    pub template_corr: f32,
    pub diff_corr: f32,
    /// Baseline alpha scale relative to `0.505` (e.g. `0.595` for Banana3, `1.0` for Large/Small, or adaptive `best_k`).
    pub estimated_alpha_scale: f32,
}

/// Parameters controlling Gemini corner logo/watermark removal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GeminiWatermarkParams {
    /// Preset size (`Auto`, `Banana3`, `Small`, `Large`).
    pub size_preset: GeminiSizePreset,
    /// When `true`, only removes when watermark is detected above threshold (unless `force` is `true`).
    pub auto_detect: bool,
    /// Forces removal even if auto-detect does not trigger.
    pub force: bool,
    /// Watermark luminance value (`128..=255`, default `255`).
    pub logo_value: u8,
    /// Opacity / alpha multiplier percentage (`50..=150`, default `100`).
    pub alpha_scale_pct: u16,
    /// Horizontal pixel offset from nominal corner ROI (`-64..=64`, default `0`).
    pub offset_x: i32,
    /// Vertical pixel offset from nominal corner ROI (`-64..=64`, default `0`).
    pub offset_y: i32,
    /// Number of reverse-alpha passes (`1..=3`, default `1`).
    pub passes: u8,
    /// When `true`, uses preset/auto ROI; when `false`, uses manual `size_px`/`margin_x`/`margin_y`.
    pub auto_region: bool,
    pub corner: GeminiCorner,
    /// Manual square ROI size in pixels (used when `auto_region == false`).
    pub size_px: u32,
    /// Manual horizontal margin from corner edge in pixels.
    pub margin_x: u32,
    /// Manual vertical margin from corner edge in pixels.
    pub margin_y: u32,
    /// Optional explicit free-form image-pixel ROI (used when `auto_region == false`).
    pub custom_rect: Option<EditCropRect>,
    /// Reconstruction strength (`0..=100`, default `100`).
    pub strength: u8,
    pub mode: GeminiRemoveMode,
}

impl Default for GeminiWatermarkParams {
    fn default() -> Self {
        Self {
            size_preset: GeminiSizePreset::Auto,
            auto_detect: true,
            force: false,
            logo_value: 255,
            alpha_scale_pct: 100,
            offset_x: 0,
            offset_y: 0,
            passes: 1,
            auto_region: true,
            corner: GeminiCorner::BottomRight,
            size_px: 48,
            margin_x: 32,
            margin_y: 32,
            custom_rect: None,
            strength: 100,
            mode: GeminiRemoveMode::Auto,
        }
    }
}

/// Computes a corner-anchored square ROI with signed pixel offset, clamped to image bounds.
pub(crate) fn compute_corner_roi(
    img_w: u32,
    img_h: u32,
    corner: GeminiCorner,
    size: u32,
    margin_x: u32,
    margin_y: u32,
    offset: (i32, i32),
) -> EditCropRect {
    let iw = img_w.max(1);
    let ih = img_h.max(1);
    let sz = size.min(iw).min(ih).max(1);
    let max_x = iw.saturating_sub(sz) as i32;
    let max_y = ih.saturating_sub(sz) as i32;
    let mx = margin_x as i32;
    let my = margin_y as i32;

    let (base_x, base_y) = match corner {
        GeminiCorner::BottomRight => (iw as i32 - sz as i32 - mx, ih as i32 - sz as i32 - my),
        GeminiCorner::BottomLeft => (mx, ih as i32 - sz as i32 - my),
        GeminiCorner::TopRight => (iw as i32 - sz as i32 - mx, my),
        GeminiCorner::TopLeft => (mx, my),
    };
    let x = (base_x + offset.0).clamp(0, max_x) as u32;
    let y = (base_y + offset.1).clamp(0, max_y) as u32;
    clamp_crop_rect(EditCropRect { x, y, width: sz, height: sz }, iw, ih)
}

/// Computes the nominal target ROI rectangle in image pixels for Gemini watermark removal.
///
/// Follows Photon Painter's exact preset layout when `auto_region == true`:
/// - `Banana3`: `48×48` sparkle with `96 px` margin.
/// - `Large` (or `Auto` on `> 1024×1024`): `96×96` sparkle with `64 px` margin.
/// - `Small` (or `Auto` on `<= 1024`): `48×48` sparkle with `32 px` margin.
pub fn compute_gemini_roi(img_w: u32, img_h: u32, params: &GeminiWatermarkParams) -> EditCropRect {
    let iw = img_w.max(1);
    let ih = img_h.max(1);
    if !params.auto_region
        && let Some(rect) = params.custom_rect
    {
        return clamp_crop_rect(rect, iw, ih);
    }
    let (raw_size, raw_mx, raw_my) = if params.auto_region {
        let (dim, margin) = params.size_preset.resolve(iw, ih).metrics();
        (dim, margin, margin)
    } else {
        (params.size_px.clamp(8, iw.min(ih).max(8)), params.margin_x.min(iw), params.margin_y.min(ih))
    };
    compute_corner_roi(iw, ih, params.corner, raw_size, raw_mx, raw_my, (params.offset_x, params.offset_y))
}

fn shift_detected_roi(found: EditCropRect, width: u32, height: u32, params: &GeminiWatermarkParams) -> EditCropRect {
    let max_x = width.saturating_sub(found.width) as i32;
    let max_y = height.saturating_sub(found.height) as i32;
    clamp_crop_rect(
        EditCropRect {
            x: (found.x as i32 + params.offset_x).clamp(0, max_x) as u32,
            y: (found.y as i32 + params.offset_y).clamp(0, max_y) as u32,
            width: found.width,
            height: found.height,
        },
        width,
        height,
    )
}

/// Removes the Gemini corner sparkle watermark from an RGBA8 buffer, returning `(cleaned, report)`.
pub fn remove_gemini_watermark_with_report(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    params: &GeminiWatermarkParams,
) -> Result<(Vec<u8>, GeminiDetectionReport)> {
    remove_gemini_watermark_inner(width, height, rgba, params, (width.min(height) / 4).clamp(240, 460))
}

fn remove_gemini_watermark_inner(
    width: u32,
    height: u32,
    mut rgba: Vec<u8>,
    params: &GeminiWatermarkParams,
    corner_limit: u32,
) -> Result<(Vec<u8>, GeminiDetectionReport)> {
    let expected = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if rgba.len() != expected {
        return Err(EngineError::Failed("invalid image buffer dimensions".to_string()));
    }
    let nominal_roi = compute_gemini_roi(width, height, params);
    let resolved = params.size_preset.resolve(width, height);
    let mut report = GeminiDetectionReport {
        detected: false,
        applied: false,
        score: 0.0,
        resolved_size: resolved,
        rect: nominal_roi,
        template_corr: 0.0,
        diff_corr: 0.0,
        estimated_alpha_scale: resolved.default_alpha_scale(),
    };
    if width < 8 || height < 8 || params.strength == 0 {
        return Ok((rgba, report));
    }

    if params.mode == GeminiRemoveMode::Auto {
        let tpl_report = templates::detect_and_remove(width, height, &mut rgba, params);
        if tpl_report.applied {
            return Ok((rgba, tpl_report));
        }
        report = tpl_report;

        // Multi-scale fallback for resized images (Auto preset) or custom non-48/96 manual ROIs.
        if params.auto_region && params.size_preset == GeminiSizePreset::Auto {
            if let Some(found) =
                resized::detect_gemini_roi_with_limit(width, height, &rgba, params.corner, corner_limit)
            {
                let shifted = shift_detected_roi(found, width, height, params);
                let solved_k = adaptive::apply_reverse_alpha(width, height, &mut rgba, shifted, params);
                report.detected = true;
                report.applied = true;
                report.rect = shifted;
                report.estimated_alpha_scale = solved_k;
            }
        } else if !params.auto_region {
            let solved_k = adaptive::apply_reverse_alpha(width, height, &mut rgba, nominal_roi, params);
            report.applied = true;
            report.rect = nominal_roi;
            report.estimated_alpha_scale = solved_k;
        }
        return Ok((rgba, report));
    }

    let inpaint_roi = if params.auto_region && params.size_preset == GeminiSizePreset::Auto {
        if let Some(found) = resized::detect_gemini_roi_with_limit(width, height, &rgba, params.corner, corner_limit) {
            report.detected = true;
            shift_detected_roi(found, width, height, params)
        } else {
            nominal_roi
        }
    } else {
        nominal_roi
    };
    inpaint::apply_harmonic_inpaint(width, height, &mut rgba, inpaint_roi, params.strength);
    report.applied = true;
    report.rect = inpaint_roi;
    Ok((rgba, report))
}

/// Fast corner-only Gemini watermark detection without cloning or modifying the full image buffer.
pub fn detect_gemini_watermark_report(
    width: u32,
    height: u32,
    rgba: &[u8],
    params: &GeminiWatermarkParams,
) -> Result<GeminiDetectionReport> {
    let expected = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if rgba.len() != expected {
        return Err(EngineError::Failed("invalid image buffer dimensions".to_string()));
    }
    let nominal = compute_gemini_roi(width, height, params);
    if !params.auto_region {
        let resolved = params.size_preset.resolve(width, height);
        return Ok(GeminiDetectionReport {
            detected: false,
            applied: true,
            score: 0.0,
            resolved_size: resolved,
            rect: nominal,
            template_corr: 0.0,
            diff_corr: 0.0,
            estimated_alpha_scale: resolved.default_alpha_scale(),
        });
    }
    let auto_win = (width.min(height) / 4).clamp(280, 460);
    let cw = width.min(auto_win);
    let ch = height.min(auto_win);
    let cx0 = match params.corner {
        GeminiCorner::BottomRight | GeminiCorner::TopRight => width.saturating_sub(cw),
        GeminiCorner::BottomLeft | GeminiCorner::TopLeft => 0,
    };
    let cy0 = match params.corner {
        GeminiCorner::BottomRight | GeminiCorner::BottomLeft => height.saturating_sub(ch),
        GeminiCorner::TopRight | GeminiCorner::TopLeft => 0,
    };
    let mut corner_rgba = vec![0u8; (cw as usize) * (ch as usize) * 4];
    for y in 0..ch as usize {
        let src_off = ((cy0 as usize + y) * width as usize + cx0 as usize) * 4;
        let dst_off = y * cw as usize * 4;
        corner_rgba[dst_off..dst_off + cw as usize * 4].copy_from_slice(&rgba[src_off..src_off + cw as usize * 4]);
    }
    let mut detect_params = *params;
    detect_params.offset_x = 0;
    detect_params.offset_y = 0;
    detect_params.strength = 100;
    detect_params.mode = GeminiRemoveMode::Auto;
    if detect_params.size_preset == GeminiSizePreset::Auto && (!detect_params.auto_detect || detect_params.force) {
        detect_params.size_preset = GeminiSizePreset::Auto.resolve(width, height);
    }
    let (_, mut report) = remove_gemini_watermark_inner(cw, ch, corner_rgba, &detect_params, auto_win)?;
    report.rect = EditCropRect {
        x: report.rect.x.saturating_add(cx0),
        y: report.rect.y.saturating_add(cy0),
        width: report.rect.width,
        height: report.rect.height,
    };
    Ok(report)
}

/// Removes the Gemini corner sparkle watermark from an RGBA8 buffer, returning a new RGBA8 buffer.
pub fn remove_gemini_watermark_rgba(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    params: &GeminiWatermarkParams,
) -> Result<Vec<u8>> {
    let (cleaned, _) = remove_gemini_watermark_with_report(width, height, rgba, params)?;
    Ok(cleaned)
}

/// Runs Gemini watermark removal on the full-resolution corner (without cloning the full buffer)
/// and blits only the cleaned ROI onto the downscaled overview buffer for 1:1-accurate live preview.
pub fn remove_gemini_watermark_for_preview(
    full: (u32, u32, &[u8]),
    overview: (u32, u32, Vec<u8>),
    params: &GeminiWatermarkParams,
) -> Result<(Vec<u8>, GeminiDetectionReport)> {
    let (fw, fh, full_rgba) = full;
    let (ov_w, ov_h, mut ov_rgba) = overview;
    if fw == ov_w && fh == ov_h {
        return remove_gemini_watermark_with_report(ov_w, ov_h, ov_rgba, params);
    }
    let full_expected = (fw as usize).saturating_mul(fh as usize).saturating_mul(4);
    let ov_expected = (ov_w as usize).saturating_mul(ov_h as usize).saturating_mul(4);
    if full_rgba.len() != full_expected || ov_rgba.len() != ov_expected {
        return Err(EngineError::Failed("invalid image buffer dimensions".to_string()));
    }

    let nominal = compute_gemini_roi(fw, fh, params);
    let (cx0, cy0, cw, ch, mut corner_params) = if !params.auto_region {
        let pad = 24u32;
        let x0 = nominal.x.saturating_sub(pad);
        let y0 = nominal.y.saturating_sub(pad);
        let x1 = nominal.x.saturating_add(nominal.width).saturating_add(pad).min(fw);
        let y1 = nominal.y.saturating_add(nominal.height).saturating_add(pad).min(fh);
        let w = x1.saturating_sub(x0).max(1);
        let h = y1.saturating_sub(y0).max(1);
        let mut p = *params;
        p.custom_rect = Some(EditCropRect {
            x: nominal.x.saturating_sub(x0),
            y: nominal.y.saturating_sub(y0),
            width: nominal.width,
            height: nominal.height,
        });
        (x0, y0, w, h, p)
    } else {
        let auto_win = (fw.min(fh) / 4).clamp(280, 460);
        let need_w = nominal
            .width
            .saturating_add(params.margin_x)
            .saturating_add(params.offset_x.unsigned_abs())
            .saturating_add(64)
            .max(auto_win);
        let need_h = nominal
            .height
            .saturating_add(params.margin_y)
            .saturating_add(params.offset_y.unsigned_abs())
            .saturating_add(64)
            .max(auto_win);
        let w = fw.min(need_w);
        let h = fh.min(need_h);
        let x0 = match params.corner {
            GeminiCorner::BottomRight | GeminiCorner::TopRight => fw.saturating_sub(w),
            GeminiCorner::BottomLeft | GeminiCorner::TopLeft => 0,
        };
        let y0 = match params.corner {
            GeminiCorner::BottomRight | GeminiCorner::BottomLeft => fh.saturating_sub(h),
            GeminiCorner::TopRight | GeminiCorner::TopLeft => 0,
        };
        (x0, y0, w, h, *params)
    };

    let mut corner_rgba = vec![0u8; (cw as usize) * (ch as usize) * 4];
    for y in 0..ch as usize {
        let src_off = ((cy0 as usize + y) * fw as usize + cx0 as usize) * 4;
        let dst_off = y * cw as usize * 4;
        corner_rgba[dst_off..dst_off + cw as usize * 4].copy_from_slice(&full_rgba[src_off..src_off + cw as usize * 4]);
    }

    if corner_params.size_preset == GeminiSizePreset::Auto && (!corner_params.auto_detect || corner_params.force) {
        corner_params.size_preset = GeminiSizePreset::Auto.resolve(fw, fh);
    }

    let (cleaned_corner, mut report) = remove_gemini_watermark_inner(cw, ch, corner_rgba, &corner_params, cw.max(ch))?;
    let local_rect = report.rect;
    report.rect = EditCropRect {
        x: local_rect.x.saturating_add(cx0),
        y: local_rect.y.saturating_add(cy0),
        width: local_rect.width,
        height: local_rect.height,
    };

    if report.applied && local_rect.width > 0 && local_rect.height > 0 {
        let sx = f64::from(ov_w) / f64::from(fw.max(1));
        let sy = f64::from(ov_h) / f64::from(fh.max(1));
        let pad = 6u32;
        let ox0 = ((f64::from(report.rect.x.saturating_sub(pad)) * sx).floor() as u32).min(ov_w);
        let oy0 = ((f64::from(report.rect.y.saturating_sub(pad)) * sy).floor() as u32).min(ov_h);
        let ox1 = ((f64::from(report.rect.x.saturating_add(report.rect.width).saturating_add(pad)) * sx).ceil() as u32)
            .min(ov_w);
        let oy1 = ((f64::from(report.rect.y.saturating_add(report.rect.height).saturating_add(pad)) * sy).ceil()
            as u32)
            .min(ov_h);
        for oy in oy0..oy1 {
            let fy = (((f64::from(oy) + 0.5) / sy).floor() as u32).clamp(cy0, cy0 + ch - 1) - cy0;
            for ox in ox0..ox1 {
                let fx = (((f64::from(ox) + 0.5) / sx).floor() as u32).clamp(cx0, cx0 + cw - 1) - cx0;
                let src = (fy as usize * cw as usize + fx as usize) * 4;
                let dst = (oy as usize * ov_w as usize + ox as usize) * 4;
                ov_rgba[dst..dst + 4].copy_from_slice(&cleaned_corner[src..src + 4]);
            }
        }
    }

    Ok((ov_rgba, report))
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
    fn auto_roi_matches_photon_painter_presets_and_offsets() {
        let params = GeminiWatermarkParams::default();
        let small = compute_gemini_roi(1024, 1024, &params);
        assert_eq!((small.width, small.height), (48, 48));
        assert_eq!((small.x, small.y), (1024 - 48 - 32, 1024 - 48 - 32));

        let large = compute_gemini_roi(2048, 2048, &params);
        assert_eq!((large.width, large.height), (96, 96));
        assert_eq!((large.x, large.y), (2048 - 96 - 64, 2048 - 96 - 64));

        let b3 = GeminiWatermarkParams {
            size_preset: GeminiSizePreset::Banana3,
            offset_x: -6,
            offset_y: 4,
            ..Default::default()
        };
        let b3_roi = compute_gemini_roi(1200, 1200, &b3);
        assert_eq!((b3_roi.width, b3_roi.height), (48, 48));
        assert_eq!((b3_roi.x, b3_roi.y), (1200 - 48 - 96 - 6, 1200 - 48 - 96 + 4));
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
        let (cleaned, report) = remove_gemini_watermark_with_report(w, h, rgba, &params)?;
        assert!(report.detected && report.applied);
        let center_idx = ((oy + sz / 2) * w as usize + (ox + sz / 2)) * 4;
        for c in 0..3 {
            let err = (i16::from(cleaned[center_idx + c]) - i16::from(bg[c])).abs();
            assert!(err <= 4, "channel {c} residual error too high: {err}");
        }
        Ok(())
    }

    #[test]
    fn detects_resized_sparkle_overlapping_high_contrast_line_art() -> Result<()> {
        let (w, h) = (300u32, 300u32);
        let bg = [225u8, 220, 212, 255];
        let mut rgba = bg.repeat((w * h) as usize);
        // Draw a strong high-contrast white shape with thick black outline overlapping left side of star
        for y in 0..h {
            for x in 0..w {
                let idx = ((y * w + x) as usize) * 4;
                if x < 185 && y > 160 && y < 245 {
                    let on_border = x >= 182 || y <= 163 || y >= 242;
                    let col = if on_border { [20u8, 20, 25, 255] } else { [248u8, 248, 250, 255] };
                    rgba[idx..idx + 4].copy_from_slice(&col);
                }
            }
        }
        // Stamp an 80x80 resized Gemini sparkle at margin (52, 52) -> (168, 168)
        let sz = 80usize;
        let ox = w as usize - sz - 52;
        let oy = h as usize - sz - 52;
        let alpha = resized::build_gemini_star_alpha(sz);
        for y in 0..sz {
            for x in 0..sz {
                let a = alpha[y * sz + x] * 0.85;
                if a > 0.001 {
                    let idx = ((oy + y) * w as usize + (ox + x)) * 4;
                    for c in 0..3 {
                        rgba[idx + c] =
                            (f32::from(rgba[idx + c]) * (1.0 - a) + 255.0 * a).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }

        let (cleaned, report) = remove_gemini_watermark_with_report(w, h, rgba, &GeminiWatermarkParams::default())?;
        assert!(report.detected && report.applied, "expected resized sparkle detection over line art");
        assert!(report.rect.width.abs_diff(80) <= 4, "got width {}", report.rect.width);
        // Check a point in the clean right half of the star recovered back to beige background
        let check_idx = ((oy + 40) * w as usize + (ox + 58)) * 4;
        for c in 0..3 {
            let err = (i16::from(cleaned[check_idx + c]) - i16::from(bg[c])).abs();
            assert!(err <= 6, "channel {c} residual error too high: {err}");
        }
        Ok(())
    }

    #[test]
    fn inpaint_mode_auto_detects_resized_sparkle() -> Result<()> {
        let (w, h) = (300u32, 300u32);
        let bg = [160u8, 112, 80, 255];
        let mut rgba = bg.repeat((w * h) as usize);
        let sz = 41usize;
        let ox = w as usize - sz - 28;
        let oy = h as usize - sz - 28;
        let alpha = resized::build_gemini_star_alpha(sz);
        for y in 0..sz {
            for x in 0..sz {
                let a = alpha[y * sz + x];
                if a > 0.001 {
                    let idx = ((oy + y) * w as usize + (ox + x)) * 4;
                    for c in 0..3 {
                        rgba[idx + c] = (f32::from(bg[c]) * (1.0 - a) + 255.0 * a).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }

        let params = GeminiWatermarkParams { mode: GeminiRemoveMode::Inpaint, ..Default::default() };
        let (cleaned, report) = remove_gemini_watermark_with_report(w, h, rgba, &params)?;
        assert!(report.detected && report.applied);
        assert!(report.rect.width.abs_diff(41) <= 3, "got width {}", report.rect.width);
        let center_idx = ((oy + sz / 2) * w as usize + (ox + sz / 2)) * 4;
        for c in 0..3 {
            let err = (i16::from(cleaned[center_idx + c]) - i16::from(bg[c])).abs();
            assert!(err <= 4, "channel {c} residual error too high: {err}");
        }
        Ok(())
    }

    #[test]
    fn adaptive_reverse_alpha_erases_resized_perimeter_halo() -> Result<()> {
        let (w, h) = (300u32, 300u32);
        let bg = [160u8, 112, 80, 255];
        let mut rgba = bg.repeat((w * h) as usize);
        // Stamp a 41x41 sparkle at margin 28 and perturb the 1px outer border to simulate JPEG halo
        let sz = 41usize;
        let ox = w as usize - sz - 28;
        let oy = h as usize - sz - 28;
        let alpha = resized::build_gemini_star_alpha(sz);
        for y in 0..sz {
            for x in 0..sz {
                let a = alpha[y * sz + x];
                let idx = ((oy + y) * w as usize + (ox + x)) * 4;
                if a > 0.001 {
                    let halo = if a < 0.35 { 18.0 } else { 0.0 };
                    for c in 0..3 {
                        rgba[idx + c] =
                            (f32::from(bg[c]) * (1.0 - a) + 255.0 * a + halo).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }

        let (cleaned, report) = remove_gemini_watermark_with_report(w, h, rgba, &GeminiWatermarkParams::default())?;
        assert!(report.detected && report.applied);
        let mut max_err = 0i16;
        for y in (oy - 3)..(oy + sz + 3) {
            for x in (ox - 3)..(ox + sz + 3) {
                let idx = (y * w as usize + x) * 4;
                for c in 0..3 {
                    max_err = max_err.max((i16::from(cleaned[idx + c]) - i16::from(bg[c])).abs());
                }
            }
        }
        assert!(max_err <= 8, "perimeter halo residual error too high: {max_err}");
        Ok(())
    }

    #[test]
    fn detects_upscaled_banana3_sparkle_at_large_margin() -> Result<()> {
        // Simulates an upscaled ~2.4x Banana 3 image (e.g. 1752x2336 with ~116x116 sparkle at margin ~232)
        let (w, h) = (1760u32, 1760u32);
        let bg = [52u8, 60, 74, 255];
        let mut rgba = bg.repeat((w * h) as usize);
        let sz = 116usize;
        let ox = w as usize - sz - 232;
        let oy = h as usize - sz - 232;
        let alpha = resized::build_gemini_star_alpha(sz);
        for y in 0..sz {
            for x in 0..sz {
                let a = alpha[y * sz + x] * 0.6;
                if a > 0.001 {
                    let idx = ((oy + y) * w as usize + (ox + x)) * 4;
                    for c in 0..3 {
                        rgba[idx + c] = (f32::from(bg[c]) * (1.0 - a) + 255.0 * a).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }

        let (cleaned, report) = remove_gemini_watermark_with_report(w, h, rgba, &GeminiWatermarkParams::default())?;
        assert!(report.detected && report.applied, "expected upscaled Banana 3 detection");
        assert!(report.rect.width.abs_diff(116) <= 4, "got width {}", report.rect.width);
        assert!(report.rect.x.abs_diff(ox as u32) <= 4, "got x {}", report.rect.x);
        assert!(report.rect.y.abs_diff(oy as u32) <= 4, "got y {}", report.rect.y);
        let center_idx = ((oy + sz / 2) * w as usize + (ox + sz / 2)) * 4;
        for c in 0..3 {
            let err = (i16::from(cleaned[center_idx + c]) - i16::from(bg[c])).abs();
            assert!(err <= 6, "channel {c} residual error too high: {err}");
        }
        Ok(())
    }

    #[test]
    fn custom_non_square_rect_works_anywhere_in_full_and_preview() -> Result<()> {
        let (w, h) = (400u32, 320u32);
        let bg = [70u8, 95, 130, 255];
        let mut rgba = bg.repeat((w * h) as usize);
        let rect = EditCropRect { x: 110, y: 80, width: 72, height: 54 };
        let alpha = resized::build_gemini_star_alpha_rect(rect.width as usize, rect.height as usize);
        for y in 0..rect.height as usize {
            for x in 0..rect.width as usize {
                let a = alpha[y * rect.width as usize + x] * 0.75;
                if a > 0.001 {
                    let idx = ((rect.y as usize + y) * w as usize + (rect.x as usize + x)) * 4;
                    for c in 0..3 {
                        rgba[idx + c] = (f32::from(bg[c]) * (1.0 - a) + 255.0 * a).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
        let params = GeminiWatermarkParams { auto_region: false, custom_rect: Some(rect), ..Default::default() };
        let (cleaned, report) = remove_gemini_watermark_with_report(w, h, rgba.clone(), &params)?;
        assert!(report.applied);
        assert_eq!(report.rect, rect);
        let center_idx = ((rect.y + rect.height / 2) as usize * w as usize + (rect.x + rect.width / 2) as usize) * 4;
        for c in 0..3 {
            let err = (i16::from(cleaned[center_idx + c]) - i16::from(bg[c])).abs();
            assert!(err <= 5, "full-res channel {c} residual error too high: {err}");
        }

        // Also verify preview path (200x160 overview) blits the arbitrary non-corner custom_rect cleanly
        let (ov_w, ov_h) = (200u32, 160u32);
        let ov_rgba = bg.repeat((ov_w * ov_h) as usize);
        let (_, prev_report) = remove_gemini_watermark_for_preview((w, h, &rgba), (ov_w, ov_h, ov_rgba), &params)?;
        assert!(prev_report.applied);
        assert_eq!(prev_report.rect, rect);
        Ok(())
    }
}
